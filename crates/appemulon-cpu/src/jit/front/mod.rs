mod flags;
mod lower;
mod regalloc;

pub use regalloc::{allocate, Alloc};

use super::ir::{Block, Body, Insn};
use crate::arm::decode::{decode, thumb_is_32bit, DecodeCtx};
use crate::arm::ir::{Cond, Op};
use crate::arm::mem::{GuestMem, MemFault};
use crate::PAGE_SHIFT;

fn fetch(mem: &GuestMem, pc: u32, thumb: bool) -> Result<u32, MemFault> {
    if thumb {
        let hw1 = mem.fetch16(pc)?;
        if thumb_is_32bit(hw1) {
            Ok(hw1 << 16 | mem.fetch16(pc.wrapping_add(2))?)
        } else {
            Ok(hw1)
        }
    } else {
        mem.fetch32(pc)
    }
}

pub fn advance_it(it: u8) -> u8 {
    if it & 7 == 0 {
        0
    } else {
        (it & 0xe0) | ((it << 1) & 0x1f)
    }
}

pub fn build(mem: &GuestMem, pc: u32, thumb: bool, it: u8, limit: usize) -> Result<Block, MemFault> {
    let page = pc >> PAGE_SHIFT;
    let mut b = Block { pc, thumb, it, insns: Vec::new(), end: pc, pages: vec![page] };
    let mut at = pc;
    let mut state = it;
    loop {
        let word = match fetch(mem, at, thumb) {
            Ok(w) => w,
            Err(f) if b.insns.is_empty() => return Err(f),
            Err(_) => break,
        };
        let ctx = DecodeCtx { pc: at, thumb, in_it: state & 0xf != 0, last_in_it: state & 0xf == 8 };
        let instr = decode(word, &ctx);
        let in_it = thumb && state & 0xf != 0 && !matches!(instr.op, Op::It { .. });
        let cond = if in_it && !matches!(instr.op, Op::Bkpt { .. }) { Cond::from_bits((state >> 4) as u32).unwrap_or(Cond::Al) } else { instr.cond };
        let it_after = match instr.op {
            Op::It { firstcond, mask } => firstcond << 4 | mask,
            _ if in_it => advance_it(state),
            _ => state,
        };
        let body = lower::lower(&instr, at, thumb);
        let last_byte = at.wrapping_add(instr.len as u32 - 1);
        if last_byte >> PAGE_SHIFT != page && !b.pages.contains(&(last_byte >> PAGE_SHIFT)) {
            b.pages.push(last_byte >> PAGE_SHIFT);
        }
        let stops = match &body {
            Body::Native(u) => u.iter().any(|u| matches!(u, super::ir::Uop::Exit(_) | super::ir::Uop::CondExit { .. })),
            Body::Helper => matches!(instr.op, Op::Undefined | Op::Unsupported | Op::Bkpt { .. }),
        };
        b.insns.push(Insn { pc: at, instr, cond, it_before: state, it_after, body, flags: Vec::new() });
        at = at.wrapping_add(instr.len as u32);
        state = it_after;
        if stops || b.insns.len() >= limit || at >> PAGE_SHIFT != page {
            break;
        }
    }
    b.end = at;
    flags::store_masks(&mut b);
    Ok(b)
}

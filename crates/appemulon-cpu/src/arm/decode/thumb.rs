mod control;
mod coproc;
mod data;
mod memory;
mod narrow;

use super::DecodeCtx;
use crate::arm::ir::{Cond, Instr, Op, Reg};

#[inline]
fn bit(w: u32, n: u32) -> bool {
    w & (1 << n) != 0
}

#[inline]
fn field(w: u32, lo: u32, len: u32) -> u32 {
    (w >> lo) & ((1 << len) - 1)
}

#[inline]
fn reg(w: u32, lo: u32) -> Reg {
    ((w >> lo) & 15) as Reg
}

#[inline]
fn low(w: u32, lo: u32) -> Reg {
    ((w >> lo) & 7) as Reg
}

#[inline]
fn sign_extend(v: u32, bits: u32) -> u32 {
    ((v << (32 - bits)) as i32 >> (32 - bits)) as u32
}

pub fn decode_thumb(word: u32, ctx: &DecodeCtx) -> Instr {
    if word >> 16 == 0 {
        let (op, cond) = narrow::decode(word, ctx);
        Instr { op, cond, len: 2 }
    } else {
        let (op, cond) = wide(word, ctx);
        Instr { op, cond, len: 4 }
    }
}

fn wide(w: u32, ctx: &DecodeCtx) -> (Op, Cond) {
    let op = match field(w, 27, 2) {
        0b01 => match field(w, 25, 2) {
            0 if bit(w, 22) => memory::dual_exclusive(w),
            0 => memory::block(w),
            1 => data::shifted_register(w),
            _ => coproc::coprocessor(w, ctx),
        },
        0b10 if bit(w, 15) => return control::branch_misc(w, ctx),
        0b10 if bit(w, 25) => data::plain_immediate(w, ctx),
        0b10 => data::modified_immediate(w),
        _ => match field(w, 24, 3) {
            0 => memory::single(w),
            1 if bit(w, 20) => memory::single(w),
            1 => coproc::element_load_store(w, ctx),
            2 => data::register(w),
            3 => data::multiply(w),
            _ => coproc::coprocessor(w, ctx),
        },
    };
    (op, Cond::Al)
}

mod alu;
mod exec;
mod neon;
mod softfloat;
pub(crate) mod vfp;

use super::decode::{decode, thumb_is_32bit, DecodeCtx};
use super::ir::{Instr, Op};
use super::mem::{GuestMem, MemFault};
use super::state::ArmState;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const CACHE_BITS: u32 = 14;
const CACHE_MASK: usize = (1 << CACHE_BITS) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Svc(u32),
    Exception(u32),
    Undefined,
    Fault(MemFault),
    Yield,
}

pub(crate) enum Flow {
    Next,
    Jump,
    Exit(Stop),
}

#[derive(Clone, Copy)]
struct Entry {
    addr: u32,
    word: u32,
    key: u8,
    instr: Instr,
}

const EMPTY: Entry = Entry { addr: 1, word: 0, key: 0, instr: Instr { op: Op::Undefined, cond: super::ir::Cond::Al, len: 4 } };

#[derive(Default)]
struct Profile {
    blocks: HashMap<u32, u64>,
    start: u32,
    bytes: u64,
}

pub struct Interp {
    pub st: ArmState,
    pub mem: GuestMem,
    cache: Box<[Entry]>,
    profile: Option<Profile>,
    jumped: bool,
}

impl Interp {
    pub fn new(mem: GuestMem) -> Self {
        Interp { st: ArmState::default(), mem, cache: vec![EMPTY; 1 << CACHE_BITS].into_boxed_slice(), profile: None, jumped: false }
    }

    pub fn invalidate(&mut self, addr: u32, len: u32) {
        let end = addr as u64 + len.max(1) as u64;
        if len as usize / 2 >= self.cache.len() {
            self.cache.fill(EMPTY);
            return;
        }
        for e in self.cache.iter_mut() {
            if (e.addr as u64) < end && e.addr as u64 + 4 > addr as u64 {
                *e = EMPTY;
            }
        }
    }

    pub fn flush(&mut self) {
        self.cache.fill(EMPTY);
    }

    pub fn enable_profile(&mut self) {
        self.profile = Some(Profile::default());
    }

    pub fn profile_top(&self, n: usize) -> Vec<(u32, u64)> {
        let Some(p) = &self.profile else { return Vec::new() };
        let mut v: Vec<(u32, u64)> = p.blocks.iter().map(|(a, c)| (*a, *c)).collect();
        if p.bytes != 0 {
            match v.iter_mut().find(|(a, _)| *a == p.start) {
                Some(e) => e.1 += p.bytes,
                None => v.push((p.start, p.bytes)),
            }
        }
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }

    pub fn ctx(&self) -> DecodeCtx {
        let it = self.st.it;
        DecodeCtx { pc: self.st.r[15], thumb: self.st.thumb, in_it: it & 0xf != 0, last_in_it: it & 0xf == 8 }
    }

    pub fn fetch(&mut self) -> Result<Instr, MemFault> {
        let pc = self.st.r[15];
        let word = if self.st.thumb {
            let hw1 = self.mem.fetch16(pc)?;
            if thumb_is_32bit(hw1) {
                hw1 << 16 | self.mem.fetch16(pc.wrapping_add(2))?
            } else {
                hw1
            }
        } else {
            self.mem.fetch32(pc)?
        };
        let ctx = self.ctx();
        let key = ctx.key();
        let e = &mut self.cache[(pc >> 1) as usize & CACHE_MASK];
        if e.addr == pc && e.word == word && e.key == key {
            return Ok(e.instr);
        }
        let instr = decode(word, &ctx);
        *e = Entry { addr: pc, word, key, instr };
        Ok(instr)
    }

    pub fn word_at_pc(&self) -> Option<u32> {
        let pc = self.st.r[15];
        let byte = |a: u32| self.mem.peek(a).map(|b| b as u32);
        let half = |a: u32| Some(byte(a)? | byte(a.wrapping_add(1))? << 8);
        if self.st.thumb {
            let hw1 = half(pc)?;
            if thumb_is_32bit(hw1) {
                Some(hw1 << 16 | half(pc.wrapping_add(2))?)
            } else {
                Some(hw1)
            }
        } else {
            Some(half(pc)? | half(pc.wrapping_add(2))? << 16)
        }
    }

    #[inline(always)]
    pub fn step(&mut self) -> Flow {
        let instr = match self.fetch() {
            Ok(i) => i,
            Err(f) => return Flow::Exit(Stop::Fault(f)),
        };
        self.execute(&instr)
    }

    #[inline(always)]
    pub fn execute(&mut self, instr: &Instr) -> Flow {
        let pc = self.st.r[15];
        let in_it = self.st.thumb && self.st.in_it_block() && !matches!(instr.op, Op::It { .. });
        let cond = if in_it && !matches!(instr.op, Op::Bkpt { .. }) { super::ir::Cond::from_bits((self.st.it >> 4) as u32).unwrap_or(super::ir::Cond::Al) } else { instr.cond };
        let mut flow = if self.st.passes(cond) {
            self.exec(instr)
        } else if instr.is_branch() {
            self.st.r[15] = pc.wrapping_add(instr.len as u32);
            Flow::Jump
        } else {
            Flow::Next
        };
        if self.jumped {
            self.jumped = false;
            if let Flow::Next = flow {
                flow = Flow::Jump;
            }
        }
        if in_it && !matches!(flow, Flow::Exit(Stop::Fault(_) | Stop::Exception(_) | Stop::Undefined)) {
            self.st.advance_it();
        }
        if let Flow::Next = flow {
            self.st.r[15] = pc.wrapping_add(instr.len as u32);
        }
        if let Some(p) = &mut self.profile {
            p.bytes += instr.len as u64;
            if !matches!(flow, Flow::Next) {
                *p.blocks.entry(p.start).or_insert(0) += p.bytes;
                p.bytes = 0;
                p.start = self.st.r[15];
            }
        }
        flow
    }

    pub fn begin_block(&mut self) {
        if let Some(p) = &mut self.profile {
            if p.bytes != 0 {
                *p.blocks.entry(p.start).or_insert(0) += p.bytes;
                p.bytes = 0;
            }
            p.start = self.st.r[15];
        }
    }

    pub fn run(&mut self, mut budget: u64, stop: &AtomicBool) -> Option<Stop> {
        self.begin_block();
        loop {
            if budget == 0 {
                return None;
            }
            budget -= 1;
            match self.step() {
                Flow::Next => {}
                Flow::Jump => {
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                }
                Flow::Exit(s) => return Some(s),
            }
        }
    }
}

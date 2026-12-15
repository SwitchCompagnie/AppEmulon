use super::asm::*;
use super::state::HostFlags;
use super::{cond_reads, Emitter, FLAGS, STATE, WORK};
use crate::arm::ir::Cond;
use crate::jit::layout::OFF_FPSCR;

pub const N: u8 = 8;
pub const Z: u8 = 4;
pub const C: u8 = 2;
pub const ALL: u8 = 15;
pub const CARRY: u8 = 29;

fn inverse(c: Cond) -> Cond {
    Cond::from_bits(c as u32 ^ 1).expect("a conditional code")
}

impl Emitter<'_> {
    pub(super) fn flags_to_host(&mut self, need: u8) {
        if !self.now.flags.covers(need) {
            self.a.msr(Sys::Nzcv, FLAGS);
            self.now.flags = HostFlags::Guest(ALL);
        }
    }

    pub(super) fn keep_nzcv(&mut self, mask: u8) {
        self.now.flags = HostFlags::Guest(ALL);
        if mask != 0 {
            self.a.mrs(FLAGS, Sys::Nzcv);
        }
    }

    pub(super) fn keep_nz(&mut self, mask: u8) {
        self.now.flags = HostFlags::Guest(N | Z);
        if mask & (N | Z) != 0 {
            self.a.mrs(WORK, Sys::Nzcv);
            self.a.shift_i(Shift::Lsr, W::W, WORK, WORK, 30);
            self.a.bfi(W::W, FLAGS, WORK, 30, 2);
        }
    }

    pub(super) fn keep_carry(&mut self, from: Gp, bit: u8) {
        let s = if bit == 0 {
            from
        } else {
            self.a.extract(false, W::W, WORK, from, bit, 1);
            WORK
        };
        self.a.bfi(W::W, FLAGS, s, CARRY, 1);
        self.drop_host(C);
    }

    pub(super) fn set_carry(&mut self, on: bool) {
        if on {
            self.a.orr_i(W::W, FLAGS, FLAGS, 1 << CARRY);
        } else {
            self.a.and_i(W::W, FLAGS, FLAGS, !(1u32 << CARRY) as u64);
        }
        self.drop_host(C);
    }

    fn drop_host(&mut self, f: u8) {
        if let HostFlags::Guest(have) = self.now.flags {
            self.now.flags = if have & !f == 0 { HostFlags::Stale } else { HostFlags::Guest(have & !f) };
        }
    }

    pub(super) fn fpscr_flags(&mut self, mask: u8) {
        if mask == 0 {
            return;
        }
        if self.now.flags == HostFlags::Compare {
            self.keep_nzcv(mask);
            return;
        }
        self.a.ldr(Width::W, FLAGS, STATE, OFF_FPSCR as u32);
        self.a.and_i(W::W, FLAGS, FLAGS, 0xf000_0000);
        self.now.flags = HostFlags::Stale;
    }

    pub(super) fn cond_skip(&mut self, c: Cond, skip: Label) {
        let need = cond_reads(c);
        if !self.now.flags.covers(need) {
            let single = match c {
                Cond::Mi | Cond::Pl => Some(31),
                Cond::Eq | Cond::Ne => Some(30),
                Cond::Cs | Cond::Cc => Some(CARRY),
                Cond::Vs | Cond::Vc => Some(28),
                _ => None,
            };
            if let Some(bit) = single {
                let wants_clear = matches!(c, Cond::Pl | Cond::Ne | Cond::Cc | Cond::Vc);
                self.a.tb(wants_clear, FLAGS, bit, skip);
                return;
            }
            self.flags_to_host(need);
        }
        self.a.b_if(inverse(c), skip);
    }
}

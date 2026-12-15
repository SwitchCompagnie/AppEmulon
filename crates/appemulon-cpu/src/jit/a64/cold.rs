use super::asm::*;
use super::context::*;
use super::state::{FpMode, HostFlags, Slot};
use super::{Emitter, ADDR, CTX, FLAGS, MODE, STATE, WORK, WORK2};
use crate::jit::layout::*;

pub enum Cold {
    Slow { at: Label, insn: usize, resume: Label, flags: HostFlags, fp: FpMode, slots: Vec<Slot> },
    Split { at: Label, addr: Gp, len: u32, back: Label, slow: Label },
    Link { at: Label, site: usize, pc: u32, thumb: bool, it: u8 },
    Miss { at: Label },
    Stop { at: Label },
}

impl Emitter<'_> {
    pub(super) fn set_pc(&mut self, pc: u32, thumb: bool, it: u8) {
        self.a.mov_i(ADDR, pc);
        self.a.movz(W::W, WORK2, 0, (it as u32) << 8 | thumb as u32);
    }

    pub(super) fn helper_call(&mut self, insn: usize) {
        let i = &self.b.insns[insn];
        let idx = match self.helper_ids[insn] {
            Some(idx) => idx,
            None => (self.arena)(i.instr),
        };
        self.helper_ids[insn] = Some(idx);
        self.set_pc(i.pc, self.b.thumb, i.it_before);
        self.a.mov_i(WORK, idx);
        self.a.bl_abs(self.env.stubs.helper);
    }

    pub(super) fn fp_mode(&mut self, want: FpMode) {
        if self.now.fp == want {
            return;
        }
        self.now.fp = want;
        let same = self.a.label();
        self.a.tb(false, MODE, MODE_SWITCH, same);
        match want {
            FpMode::Neon => self.a.movz(W::W, WORK, 1, FPCR_NEON >> 16),
            FpMode::Vfp => self.a.ldr(Width::X, WORK, CTX, CTX_FPCR),
        }
        self.a.msr(Sys::Fpcr, WORK);
        self.a.bind(same);
    }

    fn restore(&mut self, flags: HostFlags, fp: FpMode, slots: &[Slot]) {
        match flags {
            HostFlags::Stale => {}
            HostFlags::Guest(_) => self.a.msr(Sys::Nzcv, FLAGS),
            HostFlags::Compare => {
                self.a.ldr(Width::W, WORK, STATE, OFF_FPSCR as u32);
                self.a.and_i(W::W, WORK, WORK, 0xf000_0000);
                self.a.msr(Sys::Nzcv, WORK);
            }
        }
        self.now.fp = FpMode::Vfp;
        self.fp_mode(fp);
        for s in slots {
            self.a.v_mem(s.len as u32, true, s.reg, STATE, OFF_D as u32 + s.off as u32);
        }
    }

    pub(super) fn cold_code(&mut self) -> usize {
        for c in std::mem::take(&mut self.cold) {
            match c {
                Cold::Slow { at, insn, resume, flags, fp, slots } => {
                    self.a.bind(at);
                    self.helper_call(insn);
                    self.restore(flags, fp, &slots);
                    self.a.b(resume);
                }
                Cold::Split { at, addr, len, back, slow } => {
                    self.a.bind(at);
                    self.a.add_i(W::W, WORK2, addr, len - 1);
                    self.a.eor(W::W, WORK2, WORK2, addr);
                    self.a.tb(false, WORK2, 12, back);
                    self.a.b(slow);
                }
                Cold::Link { at, site, pc, thumb, it } => {
                    self.a.bind(at);
                    self.sites.push((site, self.a.pos()));
                    self.set_pc(pc, thumb, it);
                    let from = self.a.label();
                    self.a.bind_at(from, site);
                    self.a.adr(WORK, from);
                    self.a.b_abs(self.env.stubs.leave(ST_LINK));
                }
                Cold::Miss { at } => {
                    self.a.bind(at);
                    self.a.b_abs(self.env.stubs.miss);
                }
                Cold::Stop { at } => {
                    self.a.bind(at);
                    self.set_pc(self.b.pc, self.b.thumb, self.b.it);
                    self.a.b_abs(self.env.stubs.leave(ST_STOP));
                }
            }
        }
        let dispatch = self.a.pos();
        self.set_pc(self.b.pc, self.b.thumb, self.b.it);
        self.a.b_abs(self.env.stubs.leave(ST_DISPATCH));
        dispatch
    }
}

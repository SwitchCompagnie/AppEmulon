use super::asm::*;
use super::vec::bytes;
use super::{Emitter, STATE, WORK, WORK2};
use crate::arm::ir::{NeonOp, PC};
use crate::jit::layout::*;

const HOST: Gp = WORK;
const V0: Vr = Vr(0);

pub fn takes(op: &NeonOp) -> bool {
    match *op {
        NeonOp::Elements { size, regs, interleave, spacing, vd, rn, .. } => {
            rn != PC && size < 3 && matches!(interleave, 2..=4) && matches!(regs, 1 | 2) && vd + regs - 1 + spacing * (interleave - 1) < 32
        }
        NeonOp::AllLanes { size, count, step, wide, vd, rn, .. } => {
            let last = vd + step * (count - 1) + wide as u8;
            rn != PC && size < 3 && count >= 1 && last < 32 && !(wide && (vd % 2 == 1 || count != 1))
        }
        NeonOp::Lane { size, count, step, index, vd, rn, .. } => rn != PC && size < 3 && count >= 1 && (index as u32) << size < 8 && vd + step * (count - 1) < 32,
        _ => false,
    }
}

fn at(r: u8) -> u16 {
    r as u16 * 8
}

impl Emitter<'_> {
    fn gather(&mut self, to: Vr, off: u16, len: u16) {
        match self.now.cache.find(off, len) {
            Some(r) => self.a.same(Same::ORR, Arr { q: true, size: 0 }, to, r, r),
            None => self.a.v_mem(len as u32, true, to, STATE, OFF_D as u32 + off as u32),
        }
    }

    fn elements(&mut self, load: bool, size: u8, regs: u8, interleave: u8, spacing: u8, vd: u8) {
        let wide = regs == 2 && spacing == 2 && vd.is_multiple_of(2);
        let (rounds, len) = if wide { (1, bytes(true)) } else { (regs, bytes(false)) };
        let arr = Arr { q: wide, size };
        for round in 0..rounds {
            if round != 0 {
                self.a.add_i(W::X, HOST, HOST, interleave as u32 * 8);
            }
            let slot = |k: u8| at(vd + round + spacing * k);
            if load {
                let first = self.now.cache.run(interleave);
                self.a.structures(true, interleave, arr, first, HOST);
                for k in 0..interleave {
                    self.fput(slot(k), len, Vr(first.0 + k));
                }
            } else {
                for k in 0..interleave {
                    self.gather(Vr(V0.0 + k), slot(k), len);
                }
                self.a.structures(false, interleave, arr, V0, HOST);
            }
        }
    }

    pub(super) fn structure(&mut self, op: &NeonOp) {
        match *op {
            NeonOp::Elements { load, size, regs, interleave, spacing, vd, rn, .. } => {
                let p = self.translate(super::guest(rn), !load, regs as u32 * interleave as u32 * 8);
                self.point(p);
                self.elements(load, size, regs, interleave, spacing, vd);
            }
            NeonOp::AllLanes { size, count, step, wide, vd, rn, .. } => {
                let p = self.translate(super::guest(rn), false, (count as u32) << size);
                self.point(p);
                for k in 0..count {
                    if k != 0 {
                        self.a.add_i(W::X, HOST, HOST, 1 << size);
                    }
                    let r = self.now.cache.fresh();
                    self.a.ld1_dup(Arr { q: wide, size }, r, HOST);
                    self.fput(at(vd + k * step), bytes(wide), r);
                }
            }
            NeonOp::Lane { load, size, count, step, index, vd, rn, .. } => {
                let p = self.translate(super::guest(rn), !load, (count as u32) << size);
                if count != 1 {
                    self.point(p);
                }
                let w = [Width::B, Width::H, Width::W][size as usize];
                for k in 0..count {
                    let f = at(vd + k * step);
                    let off = (k as u32) << size;
                    if load {
                        match count {
                            1 => self.vector_core(p, 1 << size, true, V0),
                            _ => self.a.v_mem(1 << size, true, V0, HOST, off),
                        }
                        let old = self.fget(f, 8);
                        let r = self.copy(old);
                        self.a.ins_lane(size, r, index, V0, 0);
                        self.fput(f, 8, r);
                    } else {
                        self.a.ldr(w, WORK2, STATE, OFF_D as u32 + f as u32 + ((index as u32) << size));
                        match count {
                            1 => self.core(p, w, false, false, WORK2),
                            _ => self.a.str(w, WORK2, HOST, off),
                        }
                    }
                }
            }
            _ => unreachable!("not a structure access: {op:?}"),
        }
    }
}

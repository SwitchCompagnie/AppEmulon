use super::{Flow, Interp, Stop};
use crate::arm::ir::{VfpOp, PC};
use crate::arm::state::{CPSR_N, CPSR_Z, CPSR_C, CPSR_V, FPSCR_MASK};

macro_rules! mem {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Flow::Exit(Stop::Fault(f)),
        }
    };
}

impl Interp {
    pub(crate) fn exec_vfp(&mut self, op: VfpOp) -> Flow {
        match op {
            VfpOp::Transfer { load, double, vd, rn, offset } => {
                let a = self.base(rn).wrapping_add(offset as u32);
                let vd = vd as usize;
                match (load, double) {
                    (true, true) => self.st.d[vd] = mem!(self.mem.read64(a)),
                    (true, false) => {
                        let v = mem!(self.mem.read32(a));
                        self.st.set_s(vd, v);
                    }
                    (false, true) => mem!(self.mem.write64(a, self.st.d[vd])),
                    (false, false) => mem!(self.mem.write32(a, self.st.s(vd))),
                }
                Flow::Next
            }
            VfpOp::Multiple { load, double, vd, count, rn, decrement, writeback, words } => {
                let base = self.base(rn);
                let bytes = words as u32 * 4;
                let start = if decrement { base.wrapping_sub(bytes) } else { base };
                let step = if double { 8 } else { 4 };
                if load {
                    let mut vals = [0u64; 32];
                    for (i, v) in vals.iter_mut().take(count as usize).enumerate() {
                        let at = start.wrapping_add(i as u32 * step);
                        *v = mem!(if double { self.mem.read64(at) } else { self.mem.read32(at).map(|w| w as u64) });
                    }
                    for (i, v) in vals.iter().take(count as usize).enumerate() {
                        let r = vd as usize + i;
                        if double {
                            self.st.d[r] = *v;
                        } else {
                            self.st.set_s(r, *v as u32);
                        }
                    }
                } else {
                    for i in 0..count as u32 {
                        mem!(self.mem.check_write(start.wrapping_add(i * step), step));
                    }
                    for i in 0..count as usize {
                        let at = start.wrapping_add(i as u32 * step);
                        let r = vd as usize + i;
                        mem!(if double { self.mem.write64(at, self.st.d[r]) } else { self.mem.write32(at, self.st.s(r)) });
                    }
                }
                if writeback {
                    let v = if decrement { base.wrapping_sub(bytes) } else { base.wrapping_add(bytes) };
                    self.st.r[rn as usize] = v;
                }
                Flow::Next
            }
            VfpOp::ReadStatus { rt } => {
                let v = self.st.fpscr;
                if rt == PC {
                    self.st.set_nzcv(v & (CPSR_N | CPSR_Z | CPSR_C | CPSR_V));
                } else {
                    self.st.r[rt as usize] = v;
                }
                Flow::Next
            }
            VfpOp::WriteStatus { rt } => {
                self.st.fpscr = self.rv(rt) & FPSCR_MASK;
                Flow::Next
            }
        }
    }
}

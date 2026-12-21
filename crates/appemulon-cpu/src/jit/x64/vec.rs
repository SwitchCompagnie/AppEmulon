use super::asm::*;
use super::context::*;
use super::{fmem, st, Emitter, Hf, Loc, CTX};
use crate::arm::ir::neon::{FloatOp, MiscOp};
use crate::arm::ir::NeonOp;
use crate::jit::ir::{Uop, VImm, VMisc, VOp, V};
use crate::jit::layout::*;

const IXC: u32 = 0x10;
const IDC: i32 = 0x80;
const X0: Xmm = Xmm(0);
const X1: Xmm = Xmm(1);
const X2: Xmm = Xmm(2);
const X3: Xmm = Xmm(3);
const X4: Xmm = Xmm(4);
const X5: Xmm = Xmm(5);
const X6: Xmm = Xmm(6);
const X7: Xmm = Xmm(7);

#[derive(Clone, Copy)]
struct In {
    scalar: bool,
    off: u16,
}

const IOC: i32 = 0x1;
const QC: i32 = 1 << 27;

fn float(op: VOp) -> bool {
    matches!(op, VOp::FAdd | VOp::FSub | VOp::FMul | VOp::FMla | VOp::FMls | VOp::FPadd)
}

fn by_size(size: u8, ops: [Sse; 3]) -> Sse {
    ops[size as usize]
}

fn sign_const(size: u8) -> i32 {
    [CTX_SIGN8, CTX_SIGN16, CTX_SIGNX4][size as usize]
}

fn c(off: i32) -> Xm {
    Xm::M(Mem::at(CTX, off))
}

fn dreg(r: u8) -> u16 {
    r as u16 * 8
}

pub(super) fn takes_float(op: &NeonOp) -> bool {
    match *op {
        NeonOp::Float { op: FloatOp::Recps | FloatOp::Rsqrts, vd, vn, vm, .. } => vd < 32 && vn < 32 && vm < 32,
        NeonOp::Misc { op: MiscOp::Ceq0f | MiscOp::Cge0f | MiscOp::Cgt0f | MiscOp::Cle0f | MiscOp::Clt0f, size: 2, vd, vm, .. } => vd < 32 && vm < 32,
        _ => false,
    }
}

impl Emitter<'_> {
    pub(super) fn vload(&mut self, q: bool, x: Xmm, off: u16) {
        if q {
            self.a.movdqu_load(x, fmem(off));
        } else {
            self.a.movq_load(x, fmem(off));
        }
    }

    pub(super) fn vstore(&mut self, q: bool, off: u16, x: Xmm) {
        if q {
            self.a.movdqu_store(fmem(off), x);
        } else {
            self.a.movq_store(fmem(off), x);
        }
    }

    fn check_range(&mut self, r: Xmm, slow: Label) {
        self.a.sse_op(Sse::Movaps, X3, Xm::X(r));
        self.a.sse_op(Sse::Pand, X3, Xm::M(Mem::at(CTX, CTX_ABS32)));
        self.a.sse_op(Sse::Movaps, X4, Xm::X(X3));
        self.a.sse_op(Sse::Pcmpgtd, X4, Xm::M(Mem::at(CTX, CTX_NORM32)));
        self.a.sse_op(Sse::Pxor, X5, Xm::X(X5));
        self.a.sse_op(Sse::Pcmpeqd, X5, Xm::X(X3));
        self.a.sse_op(Sse::Por, X4, Xm::X(X5));
        self.a.movmskps(RAX, X4);
        self.a.alu_i(Alu::Cmp, W::D, RAX, 15);
        self.a.jcc(Cc::Ne, slow);
    }

    fn denormal_inputs(&mut self, q: bool, ins: &[In], slow: Label) {
        for i in ins {
            if i.scalar {
                self.a.movd_to_xmm(W::D, X6, fmem(i.off));
            } else {
                self.vload(q, X6, i.off);
            }
            self.a.sse_op(Sse::Pand, X6, Xm::M(Mem::at(CTX, CTX_ABS32)));
            self.a.sse_op(Sse::Movaps, X7, Xm::X(X6));
            self.a.sse_op(Sse::Pcmpgtd, X7, Xm::M(Mem::at(CTX, CTX_NORM32)));
            self.a.sse_op(Sse::Pxor, X5, Xm::X(X5));
            self.a.sse_op(Sse::Pcmpgtd, X6, Xm::X(X5));
            self.a.sse_op(Sse::Pandn, X7, Xm::X(X6));
            self.a.movmskps(RAX, X7);
            self.a.test(W::D, RAX, RAX);
            self.a.jcc(Cc::Ne, slow);
        }
    }

    fn check_floats(&mut self, r: Xmm, slow: Label, q: bool, ins: &[In]) -> Xmm {
        self.a.stmxcsr(Mem::at(CTX, CTX_SCRATCH));
        self.a.test_i(W::D, Mem::at(CTX, CTX_SCRATCH), 0x1f);
        self.a.jcc(Cc::Ne, slow);
        self.check_range(r, slow);
        self.a.sse_op(Sse::Pcmpgtd, X3, Xm::M(Mem::at(CTX, CTX_INF32)));
        self.a.movmskps(RAX, X3);
        let done = self.a.label();
        self.a.test(W::D, RAX, RAX);
        self.a.jcc(Cc::E, done);
        self.a.test_i(W::D, st(OFF_FPSCR), IDC);
        self.a.jcc(Cc::Ne, done);
        self.denormal_inputs(q, ins, slow);
        self.a.bind(done);
        self.a.sse_op(Sse::Movaps, X4, Xm::X(X3));
        self.a.sse_op(Sse::Pandn, X4, Xm::X(r));
        self.a.sse_op(Sse::Pand, X3, Xm::M(Mem::at(CTX, CTX_DNAN32)));
        self.a.sse_op(Sse::Por, X4, Xm::X(X3));
        X4
    }

    fn nan_lanes(&mut self, mask: Xmm, slow: Label) -> Label {
        let done = self.a.label();
        self.a.movmskps(RAX, mask);
        self.a.test(W::D, RAX, RAX);
        self.a.jcc(Cc::E, done);
        self.a.test_i(W::D, st(OFF_FPSCR), IOC);
        self.a.jcc(Cc::E, slow);
        self.a.ldmxcsr(Mem::at(CTX, CTX_MXCSR));
        done
    }

    fn compare(&mut self, op: VOp, q: bool, d: u16, ins: [In; 2], slow: Label) {
        if matches!(op, VOp::FMax | VOp::FMin | VOp::FCeq | VOp::FCge | VOp::FCgt | VOp::FAcge | VOp::FAcgt) {
            self.denormal_inputs(q, &ins, slow);
        }
        match op {
            VOp::Cgt(s, u) | VOp::Cge(s, u) => {
                if u {
                    self.a.sse_op(Sse::Pxor, X0, c(sign_const(s)));
                    self.a.sse_op(Sse::Pxor, X1, c(sign_const(s)));
                }
                let gt = by_size(s, [Sse::Pcmpgtb, Sse::Pcmpgtw, Sse::Pcmpgtd]);
                if let VOp::Cgt(..) = op {
                    self.a.sse_op(gt, X0, Xm::X(X1));
                    self.vstore(q, d, X0);
                } else {
                    self.a.sse_op(gt, X1, Xm::X(X0));
                    self.a.sse_op(Sse::Pcmpeqd, X2, Xm::X(X2));
                    self.a.sse_op(Sse::Pxor, X1, Xm::X(X2));
                    self.vstore(q, d, X1);
                }
            }
            VOp::Ceq(s) => {
                self.a.sse_op(by_size(s, [Sse::Pcmpeqb, Sse::Pcmpeqw, Sse::Pcmpeqd]), X0, Xm::X(X1));
                self.vstore(q, d, X0);
            }
            VOp::Tst(s) => {
                self.a.sse_op(Sse::Pand, X0, Xm::X(X1));
                self.a.sse_op(Sse::Pxor, X2, Xm::X(X2));
                self.a.sse_op(by_size(s, [Sse::Pcmpeqb, Sse::Pcmpeqw, Sse::Pcmpeqd]), X0, Xm::X(X2));
                self.a.sse_op(Sse::Pcmpeqd, X2, Xm::X(X2));
                self.a.sse_op(Sse::Pxor, X0, Xm::X(X2));
                self.vstore(q, d, X0);
            }
            VOp::Max(s, u) | VOp::Min(s, u) => {
                self.a.sse_op(Sse::Movaps, X2, Xm::X(X0));
                self.a.sse_op(Sse::Movaps, X3, Xm::X(X1));
                if u {
                    self.a.sse_op(Sse::Pxor, X2, c(sign_const(s)));
                    self.a.sse_op(Sse::Pxor, X3, c(sign_const(s)));
                }
                self.a.sse_op(by_size(s, [Sse::Pcmpgtb, Sse::Pcmpgtw, Sse::Pcmpgtd]), X2, Xm::X(X3));
                let (pick, other) = if let VOp::Max(..) = op { (X0, X1) } else { (X1, X0) };
                self.a.sse_op(Sse::Movaps, X4, Xm::X(X2));
                self.a.sse_op(Sse::Pand, X4, Xm::X(pick));
                self.a.sse_op(Sse::Pandn, X2, Xm::X(other));
                self.a.sse_op(Sse::Por, X2, Xm::X(X4));
                self.vstore(q, d, X2);
            }
            VOp::Qadd(s, u) | VOp::Qsub(s, u) => {
                let add = matches!(op, VOp::Qadd(..));
                let wrap = match (add, s) {
                    (true, 0) => Sse::Paddb,
                    (true, _) => Sse::Paddw,
                    (false, 0) => Sse::Psubb,
                    (false, _) => Sse::Psubw,
                };
                let sat = match (add, u, s) {
                    (true, false, 0) => Sse::Paddsb,
                    (true, false, _) => Sse::Paddsw,
                    (true, true, 0) => Sse::Paddusb,
                    (true, true, _) => Sse::Paddusw,
                    (false, false, 0) => Sse::Psubsb,
                    (false, false, _) => Sse::Psubsw,
                    (false, true, 0) => Sse::Psubusb,
                    (false, true, _) => Sse::Psubusw,
                };
                self.a.sse_op(Sse::Movaps, X2, Xm::X(X0));
                self.a.sse_op(wrap, X2, Xm::X(X1));
                self.a.sse_op(sat, X0, Xm::X(X1));
                self.a.sse_op(Sse::Pcmpeqb, X2, Xm::X(X0));
                self.a.pmovmskb(RAX, X2);
                let same = self.a.label();
                self.a.alu_i(Alu::Cmp, W::D, RAX, 0xffff);
                self.a.jcc(Cc::E, same);
                self.a.alu_i(Alu::Or, W::D, st(OFF_FPSCR), QC);
                self.a.bind(same);
                self.vstore(q, d, X0);
            }
            VOp::FMax | VOp::FMin => {
                self.a.sse_op(Sse::Movaps, X3, Xm::X(X0));
                self.a.sse_op_i(Sse::Cmpps, X3, Xm::X(X1), 3);
                let (sse, join) = if op == VOp::FMax { (Sse::Maxps, Sse::Pand) } else { (Sse::Minps, Sse::Por) };
                self.a.sse_op(Sse::Movaps, X2, Xm::X(X0));
                self.a.sse_op(sse, X2, Xm::X(X1));
                self.a.sse_op(sse, X1, Xm::X(X0));
                self.a.sse_op(join, X2, Xm::X(X1));
                let done = self.nan_lanes(X3, slow);
                self.a.bind(done);
                self.a.sse_op(Sse::Movaps, X4, Xm::X(X3));
                self.a.sse_op(Sse::Pandn, X4, Xm::X(X2));
                self.a.sse_op(Sse::Pand, X3, c(CTX_DNAN32));
                self.a.sse_op(Sse::Por, X4, Xm::X(X3));
                self.vstore(q, d, X4);
            }
            _ => {
                if matches!(op, VOp::FAcge | VOp::FAcgt) {
                    self.a.sse_op(Sse::Pand, X0, c(CTX_ABS32));
                    self.a.sse_op(Sse::Pand, X1, c(CTX_ABS32));
                }
                self.a.sse_op(Sse::Movaps, X3, Xm::X(X0));
                self.a.sse_op_i(Sse::Cmpps, X3, Xm::X(X1), 3);
                let r = match op {
                    VOp::FCeq => {
                        self.a.sse_op_i(Sse::Cmpps, X0, Xm::X(X1), 0);
                        X0
                    }
                    VOp::FCge | VOp::FAcge => {
                        self.a.sse_op_i(Sse::Cmpps, X1, Xm::X(X0), 2);
                        X1
                    }
                    _ => {
                        self.a.sse_op_i(Sse::Cmpps, X1, Xm::X(X0), 1);
                        X1
                    }
                };
                let done = self.nan_lanes(X3, slow);
                self.a.bind(done);
                self.vstore(q, d, r);
            }
        }
    }

    pub(super) fn float_neon(&mut self, op: NeonOp) {
        let slow = self.slow();
        match op {
            NeonOp::Float { op, q, vd, vn, vm } => {
                self.guard_fpscr(IXC, IXC, slow);
                let ins = [In { scalar: false, off: dreg(vn) }, In { scalar: false, off: dreg(vm) }];
                self.vload(q, X0, dreg(vn));
                self.vload(q, X1, dreg(vm));
                self.a.sse_op(Sse::Mulps, X0, Xm::X(X1));
                self.check_range(X0, slow);
                let base = if op == FloatOp::Recps { CTX_F2X4 } else { CTX_F3X4 };
                self.a.movdqu_load(X2, Mem::at(CTX, base));
                self.a.sse_op(Sse::Subps, X2, Xm::X(X0));
                if op == FloatOp::Rsqrts {
                    self.a.sse_op(Sse::Mulps, X2, c(CTX_HALFX4));
                }
                let r = self.check_floats(X2, slow, q, &ins);
                self.vstore(q, dreg(vd), r);
            }
            NeonOp::Misc { op, q, vd, vm, .. } => {
                self.denormal_inputs(q, &[In { scalar: false, off: dreg(vm) }], slow);
                self.vload(q, X0, dreg(vm));
                self.a.sse_op(Sse::Movaps, X3, Xm::X(X0));
                self.a.sse_op_i(Sse::Cmpps, X3, Xm::X(X0), 3);
                self.a.sse_op(Sse::Pxor, X1, Xm::X(X1));
                let r = match op {
                    MiscOp::Ceq0f => {
                        self.a.sse_op_i(Sse::Cmpps, X0, Xm::X(X1), 0);
                        X0
                    }
                    MiscOp::Clt0f => {
                        self.a.sse_op_i(Sse::Cmpps, X0, Xm::X(X1), 1);
                        X0
                    }
                    MiscOp::Cle0f => {
                        self.a.sse_op_i(Sse::Cmpps, X0, Xm::X(X1), 2);
                        X0
                    }
                    MiscOp::Cgt0f => {
                        self.a.sse_op_i(Sse::Cmpps, X1, Xm::X(X0), 1);
                        X1
                    }
                    _ => {
                        self.a.sse_op_i(Sse::Cmpps, X1, Xm::X(X0), 2);
                        X1
                    }
                };
                let done = self.nan_lanes(X3, slow);
                self.a.bind(done);
                self.vstore(q, dreg(vd), r);
            }
            _ => unreachable!("not a float operation taken whole"),
        }
    }

    fn trn(&mut self, size: u8, q: bool, d: u16, m: u16) {
        let e = 8u8 << size;
        let low = [CTX_LO8, CTX_LO16, CTX_LO32][size as usize];
        self.vload(q, X0, d);
        self.vload(q, X1, m);
        self.a.sse_op(Sse::Movaps, X2, Xm::X(X0));
        self.a.sse_op(Sse::Pand, X2, c(low));
        self.a.sse_op(Sse::Movaps, X3, Xm::X(X1));
        self.a.pshift_i(X3, size + 1, true, e);
        self.a.sse_op(Sse::Por, X2, Xm::X(X3));
        self.a.sse_op(Sse::Movaps, X4, Xm::X(X0));
        self.a.pshift_i(X4, size + 1, false, e);
        self.a.movdqu_load(X5, Mem::at(CTX, low));
        self.a.sse_op(Sse::Pandn, X5, Xm::X(X1));
        self.a.sse_op(Sse::Por, X4, Xm::X(X5));
        self.vstore(q, m, X4);
        self.vstore(q, d, X2);
    }

    fn int_op(&mut self, op: VOp, dst: Xmm, src: Xmm, slow: Label) {
        let sse = match op {
            VOp::Add(0) => Sse::Paddb,
            VOp::Add(1) => Sse::Paddw,
            VOp::Add(2) => Sse::Paddd,
            VOp::Add(_) => Sse::Paddq,
            VOp::Sub(0) => Sse::Psubb,
            VOp::Sub(1) => Sse::Psubw,
            VOp::Sub(2) => Sse::Psubd,
            VOp::Sub(_) => Sse::Psubq,
            VOp::Mul(1) | VOp::Mla(1) | VOp::Mls(1) => Sse::Pmullw,
            VOp::Mul(_) | VOp::Mla(_) | VOp::Mls(_) => {
                if !self.sse41 {
                    self.a.jmp(slow);
                }
                Sse::Pmulld
            }
            _ => unreachable!("not an integer vector op"),
        };
        self.a.sse_op(sse, dst, Xm::X(src));
    }

    fn arith(&mut self, op: VOp, q: bool, d: u16, slow: Label, ins: [In; 2]) {
        let all = [ins[0], ins[1], In { scalar: false, off: d }];
        match op {
            VOp::Add(_) | VOp::Sub(_) | VOp::Mul(_) => {
                self.int_op(op, X0, X1, slow);
                self.vstore(q, d, X0);
            }
            VOp::Mla(s) | VOp::Mls(s) => {
                self.int_op(VOp::Mul(s), X0, X1, slow);
                self.vload(q, X2, d);
                let add = if matches!(op, VOp::Mla(_)) { VOp::Add(s) } else { VOp::Sub(s) };
                self.int_op(add, X2, X0, slow);
                self.vstore(q, d, X2);
            }
            VOp::FAdd | VOp::FSub | VOp::FMul => {
                let sse = match op {
                    VOp::FAdd => Sse::Addps,
                    VOp::FSub => Sse::Subps,
                    _ => Sse::Mulps,
                };
                self.a.sse_op(sse, X0, Xm::X(X1));
                let r = self.check_floats(X0, slow, q, &ins);
                self.vstore(q, d, r);
            }
            VOp::FMla | VOp::FMls => {
                self.a.sse_op(Sse::Mulps, X0, Xm::X(X1));
                self.check_range(X0, slow);
                self.vload(q, X2, d);
                if op == VOp::FMla {
                    self.a.sse_op(Sse::Addps, X0, Xm::X(X2));
                    let r = self.check_floats(X0, slow, q, &all);
                    self.vstore(q, d, r);
                } else {
                    self.a.sse_op(Sse::Subps, X2, Xm::X(X0));
                    let r = self.check_floats(X2, slow, q, &all);
                    self.vstore(q, d, r);
                }
            }
            _ => unreachable!("not an arithmetic vector op"),
        }
    }

    fn replicate(&mut self, size: u8) {
        if size == 0 {
            self.a.movzx(W::B, RAX, RAX);
            self.a.load(W::D, RCX, RAX);
            self.a.shift_i(Shf::Shl, W::D, RCX, 8);
            self.a.alu(Alu::Or, W::D, RAX, RCX);
        }
        if size <= 1 {
            self.a.movzx(W::H, RAX, RAX);
            self.a.load(W::D, RCX, RAX);
            self.a.shift_i(Shf::Shl, W::D, RCX, 16);
            self.a.alu(Alu::Or, W::D, RAX, RCX);
        }
        self.a.load(W::D, RCX, RAX);
        self.a.shift_i(Shf::Shl, W::Q, RAX, 32);
        self.a.alu(Alu::Or, W::Q, RAX, RCX);
    }

    fn halves(&mut self, q: bool, d: u16, f: impl Fn(&mut Asm, Mem)) {
        f(&mut self.a, fmem(d));
        if q {
            f(&mut self.a, fmem(d + 8));
        }
    }

    pub(super) fn vector(&mut self, u: &Uop) {
        match *u {
            Uop::Vec { op, q, d, n, m } => {
                let slow = self.slow();
                if float(op) {
                    self.guard_fpscr(IXC, IXC, slow);
                }
                self.vload(q, X0, n);
                self.vload(q, X1, m);
                match op {
                    VOp::And | VOp::Orr | VOp::Eor => {
                        let sse = match op {
                            VOp::And => Sse::Pand,
                            VOp::Orr => Sse::Por,
                            _ => Sse::Pxor,
                        };
                        self.a.sse_op(sse, X0, Xm::X(X1));
                        self.vstore(q, d, X0);
                    }
                    VOp::Bic => {
                        self.a.sse_op(Sse::Pandn, X1, Xm::X(X0));
                        self.vstore(q, d, X1);
                    }
                    VOp::Orn => {
                        self.a.sse_op(Sse::Pcmpeqd, X2, Xm::X(X2));
                        self.a.sse_op(Sse::Pxor, X1, Xm::X(X2));
                        self.a.sse_op(Sse::Por, X0, Xm::X(X1));
                        self.vstore(q, d, X0);
                    }
                    VOp::Bsl | VOp::Bit | VOp::Bif => {
                        self.vload(q, X2, d);
                        let (mask, a, b) = match op {
                            VOp::Bsl => (X2, X0, X1),
                            VOp::Bit => (X1, X0, X2),
                            _ => (X1, X2, X0),
                        };
                        self.a.sse_op(Sse::Movaps, X3, Xm::X(mask));
                        self.a.sse_op(Sse::Pand, a, Xm::X(X3));
                        self.a.sse_op(Sse::Pandn, X3, Xm::X(b));
                        self.a.sse_op(Sse::Por, a, Xm::X(X3));
                        self.vstore(q, d, a);
                    }
                    VOp::FPadd => {
                        self.a.sse_op(Sse::Punpcklqdq, X0, Xm::X(X1));
                        self.a.sse_op(Sse::Movaps, X1, Xm::X(X0));
                        self.a.sse_op_i(Sse::Shufps, X0, Xm::X(X0), 0x88);
                        self.a.sse_op_i(Sse::Shufps, X1, Xm::X(X1), 0xdd);
                        self.a.sse_op(Sse::Addps, X0, Xm::X(X1));
                        let r = self.check_floats(X0, slow, false, &[In { scalar: false, off: n }, In { scalar: false, off: m }]);
                        self.vstore(false, d, r);
                    }
                    VOp::Add(_) | VOp::Sub(_) | VOp::Mul(_) | VOp::Mla(_) | VOp::Mls(_) | VOp::FAdd | VOp::FSub | VOp::FMul | VOp::FMla | VOp::FMls => {
                        self.arith(op, q, d, slow, [In { scalar: false, off: n }, In { scalar: false, off: m }])
                    }
                    _ => self.compare(op, q, d, [In { scalar: false, off: n }, In { scalar: false, off: m }], slow),
                }
            }
            Uop::VecScalar { op, q, d, n, m } => {
                let slow = self.slow();
                self.vload(q, X0, n);
                match op {
                    VOp::FMul | VOp::FMla | VOp::FMls => {
                        self.guard_fpscr(IXC, IXC, slow);
                        self.a.sse_op(Sse::Movss, X1, Xm::M(fmem(m)));
                        self.a.sse_op_i(Sse::Shufps, X1, Xm::X(X1), 0);
                    }
                    VOp::Mul(1) | VOp::Mla(1) | VOp::Mls(1) => {
                        self.a.movzx(W::H, RAX, fmem(m));
                        self.a.load(W::D, RCX, RAX);
                        self.a.shift_i(Shf::Shl, W::D, RCX, 16);
                        self.a.alu(Alu::Or, W::D, RAX, RCX);
                        self.a.movd_to_xmm(W::D, X1, RAX);
                        self.a.sse_op_i(Sse::Pshufd, X1, Xm::X(X1), 0);
                    }
                    _ => {
                        self.a.movd_to_xmm(W::D, X1, fmem(m));
                        self.a.sse_op_i(Sse::Pshufd, X1, Xm::X(X1), 0);
                    }
                }
                self.arith(op, q, d, slow, [In { scalar: false, off: n }, In { scalar: true, off: m }]);
            }
            Uop::VecMisc { op, q, d, m } => {
                let slow = self.slow();
                self.vload(q, X0, m);
                let c = |off: i32| Xm::M(Mem::at(CTX, off));
                match op {
                    VMisc::Negf => self.a.sse_op(Sse::Pxor, X0, c(CTX_SIGNX4)),
                    VMisc::Absf => self.a.sse_op(Sse::Pand, X0, c(CTX_ABS32)),
                    VMisc::Mvn => {
                        self.a.sse_op(Sse::Pcmpeqd, X1, Xm::X(X1));
                        self.a.sse_op(Sse::Pxor, X0, Xm::X(X1));
                    }
                    VMisc::FromSigned => {
                        self.guard_fpscr(IXC, IXC, slow);
                        self.a.sse_op(Sse::Cvtdq2ps, X0, Xm::X(X0));
                    }
                    VMisc::FromUnsigned => {
                        self.guard_fpscr(IXC, IXC, slow);
                        self.a.sse_op(Sse::Movaps, X1, Xm::X(X0));
                        self.a.psrld_i(X1, 16);
                        self.a.sse_op(Sse::Cvtdq2ps, X1, Xm::X(X1));
                        self.a.sse_op(Sse::Mulps, X1, c(CTX_F65536));
                        self.a.sse_op(Sse::Pand, X0, c(CTX_LO16));
                        self.a.sse_op(Sse::Cvtdq2ps, X0, Xm::X(X0));
                        self.a.sse_op(Sse::Addps, X0, Xm::X(X1));
                    }
                    VMisc::ToSigned => {
                        self.guard_fpscr(IXC, IXC, slow);
                        self.check_range(X0, slow);
                        let exact = self.a.label();
                        let done = self.a.label();
                        self.a.test_i(W::D, st(OFF_FPSCR), IOC);
                        self.a.jcc(Cc::E, exact);
                        self.saturating_to_signed();
                        self.a.jmp(done);
                        self.a.bind(exact);
                        self.exact_to_int(slow);
                        self.a.bind(done);
                    }
                    VMisc::ToUnsigned => {
                        self.guard_fpscr(IXC, IXC, slow);
                        self.a.movmskps(RAX, X0);
                        self.a.test(W::D, RAX, RAX);
                        self.a.jcc(Cc::Ne, slow);
                        self.check_range(X0, slow);
                        self.exact_to_int(slow);
                    }
                }
                self.vstore(q, d, X0);
            }
            Uop::VecTrn { size, q, d, m } => self.trn(size, q, d, m),
            Uop::VecImm { op, q, d, imm } => {
                self.a.mov_imm64(RAX, imm);
                self.halves(q, d, |a, m| match op {
                    VImm::Mov => a.mov(W::Q, m, RAX),
                    VImm::Orr => a.alu(Alu::Or, W::Q, m, RAX),
                    VImm::And => a.alu(Alu::And, W::Q, m, RAX),
                });
                self.hf = Hf::No;
            }
            Uop::VecDup { size, q, d, s } => {
                match self.loc(s) {
                    Loc::I(x) => self.a.mov_i(W::D, RAX, x as i32),
                    _ => self.get(s, RAX),
                }
                self.replicate(size);
                self.halves(q, d, |a, m| a.mov(W::Q, m, RAX));
                self.hf = Hf::No;
            }
            Uop::VecDupLane { size, q, d, m } => {
                match size {
                    0 => self.a.movzx(W::B, RAX, fmem(m)),
                    1 => self.a.movzx(W::H, RAX, fmem(m)),
                    _ => self.a.load(W::D, RAX, fmem(m)),
                }
                self.replicate(size);
                self.halves(q, d, |a, m| a.mov(W::Q, m, RAX));
                self.hf = Hf::No;
            }
            _ => unreachable!("not a vector uop: {u:?}"),
        }
    }

    fn exact_to_int(&mut self, slow: Label) {
        self.a.stmxcsr(Mem::at(CTX, CTX_SCRATCH));
        self.a.test_i(W::D, Mem::at(CTX, CTX_SCRATCH), 1);
        self.a.jcc(Cc::Ne, slow);
        self.a.sse_op(Sse::Cvttps2dq, X0, Xm::X(X0));
        self.a.stmxcsr(Mem::at(CTX, CTX_SCRATCH));
        self.a.test_i(W::D, Mem::at(CTX, CTX_SCRATCH), 1);
        self.a.jcc(Cc::Ne, slow);
    }

    fn saturating_to_signed(&mut self) {
        self.a.sse_op(Sse::Movaps, X1, Xm::X(X0));
        self.a.sse_op(Sse::Cvttps2dq, X1, Xm::X(X1));
        self.a.sse_op(Sse::Movaps, X2, Xm::X(X0));
        self.a.sse_op_i(Sse::Cmpps, X2, Xm::X(X2), 3);
        self.a.sse_op(Sse::Pxor, X5, Xm::X(X5));
        self.a.sse_op(Sse::Pcmpgtd, X5, Xm::X(X0));
        self.a.sse_op(Sse::Movaps, X3, Xm::X(X1));
        self.a.sse_op(Sse::Pcmpeqd, X3, Xm::M(Mem::at(CTX, CTX_SIGNX4)));
        self.a.sse_op(Sse::Pandn, X5, Xm::X(X3));
        self.a.sse_op(Sse::Pxor, X1, Xm::X(X5));
        self.a.sse_op(Sse::Pandn, X2, Xm::X(X1));
        self.a.sse_op(Sse::Movaps, X0, Xm::X(X2));
        self.a.ldmxcsr(Mem::at(CTX, CTX_MXCSR));
    }

    pub(super) fn mul_most(&mut self, u: &Uop) {
        let Uop::MulMost { sub, round, d, a, b, acc } = *u else { unreachable!("not a most-significant multiply") };
        self.sext(a, RAX);
        self.sext(b, RCX);
        self.a.imul(W::Q, RAX, RCX);
        match acc {
            Some(acc) => {
                self.get(acc, RDX);
                self.a.shift_i(Shf::Shl, W::Q, RDX, 32);
                if sub {
                    self.a.alu(Alu::Sub, W::Q, RDX, RAX);
                    self.a.load(W::Q, RAX, RDX);
                } else {
                    self.a.alu(Alu::Add, W::Q, RAX, RDX);
                }
            }
            None if sub => self.a.neg(W::Q, RAX),
            None => {}
        }
        if round {
            self.a.mov_i(W::D, RCX, i32::MIN);
            self.a.alu(Alu::Add, W::Q, RAX, RCX);
        }
        self.a.shift_i(Shf::Shr, W::Q, RAX, 32);
        self.put(d, RAX);
        self.hf = Hf::No;
    }

    pub(super) fn sext(&mut self, v: V, r: Gp) {
        match self.loc(v) {
            Loc::I(x) => self.a.mov_i(W::Q, r, x as i32),
            Loc::G(g) => self.a.movsx(W::D, W::Q, r, g),
            Loc::M(m) => self.a.movsx(W::D, W::Q, r, m),
        }
    }
}

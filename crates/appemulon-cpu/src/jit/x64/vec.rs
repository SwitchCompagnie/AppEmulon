use super::asm::*;
use super::{fmem, st, Emitter, Hf, Loc, CTX};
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

fn float(op: VOp) -> bool {
    matches!(op, VOp::FAdd | VOp::FSub | VOp::FMul | VOp::FMla | VOp::FMls)
}

impl Emitter<'_> {
    fn vload(&mut self, q: bool, x: Xmm, off: u16) {
        if q {
            self.a.movdqu_load(x, fmem(off));
        } else {
            self.a.movq_load(x, fmem(off));
        }
    }

    fn vstore(&mut self, q: bool, off: u16, x: Xmm) {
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

    fn check_floats(&mut self, r: Xmm, slow: Label) -> Xmm {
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
        self.a.jcc(Cc::E, slow);
        self.a.bind(done);
        self.a.sse_op(Sse::Movaps, X4, Xm::X(X3));
        self.a.sse_op(Sse::Pandn, X4, Xm::X(r));
        self.a.sse_op(Sse::Pand, X3, Xm::M(Mem::at(CTX, CTX_DNAN32)));
        self.a.sse_op(Sse::Por, X4, Xm::X(X3));
        X4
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
                if !self.env.sse41 {
                    self.a.jmp(slow);
                }
                Sse::Pmulld
            }
            _ => unreachable!("not an integer vector op"),
        };
        self.a.sse_op(sse, dst, Xm::X(src));
    }

    fn arith(&mut self, op: VOp, q: bool, d: u16, slow: Label) {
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
                let r = self.check_floats(X0, slow);
                self.vstore(q, d, r);
            }
            VOp::FMla | VOp::FMls => {
                self.a.sse_op(Sse::Mulps, X0, Xm::X(X1));
                self.check_range(X0, slow);
                self.vload(q, X2, d);
                if op == VOp::FMla {
                    self.a.sse_op(Sse::Addps, X0, Xm::X(X2));
                    let r = self.check_floats(X0, slow);
                    self.vstore(q, d, r);
                } else {
                    self.a.sse_op(Sse::Subps, X2, Xm::X(X0));
                    let r = self.check_floats(X2, slow);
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
                    _ => self.arith(op, q, d, slow),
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
                self.arith(op, q, d, slow);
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
                    VMisc::ToSigned | VMisc::ToUnsigned => {
                        self.guard_fpscr(IXC, IXC, slow);
                        if op == VMisc::ToUnsigned {
                            self.a.movmskps(RAX, X0);
                            self.a.test(W::D, RAX, RAX);
                            self.a.jcc(Cc::Ne, slow);
                        }
                        self.check_range(X0, slow);
                        self.a.stmxcsr(Mem::at(CTX, CTX_SCRATCH));
                        self.a.test_i(W::D, Mem::at(CTX, CTX_SCRATCH), 1);
                        self.a.jcc(Cc::Ne, slow);
                        self.a.sse_op(Sse::Cvttps2dq, X0, Xm::X(X0));
                        self.a.stmxcsr(Mem::at(CTX, CTX_SCRATCH));
                        self.a.test_i(W::D, Mem::at(CTX, CTX_SCRATCH), 1);
                        self.a.jcc(Cc::Ne, slow);
                    }
                }
                self.vstore(q, d, X0);
            }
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

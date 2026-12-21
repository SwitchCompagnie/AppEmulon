use super::asm::*;
use super::context::*;
use super::{fmem, st, Emitter, Hf, Loc, CTX};
use crate::arm::ir::vfp::VfpArith;
use crate::jit::ir::{FUn, Uop, V};
use crate::jit::layout::*;

const LEN: u32 = 0x0007_0000;
const RMODE: u32 = 0x00c0_0000;
const FZ: u32 = 0x0100_0000;
const IXC: u32 = 0x10;
const ARITH: u32 = LEN | RMODE | FZ | IXC;

const X0: Xmm = Xmm(0);
const X1: Xmm = Xmm(1);

fn sse(double: bool, single: Sse, dbl: Sse) -> Sse {
    if double {
        dbl
    } else {
        single
    }
}

#[derive(Clone, Copy)]
enum Zero {
    Slow,
    Ok,
    Inputs(u16, u16),
    Double(u16),
}

impl Emitter<'_> {
    pub(super) fn guard_fpscr(&mut self, mask: u32, want: u32, slow: Label) {
        self.guard(mask, want, slow);
    }

    fn guard(&mut self, mask: u32, want: u32, slow: Label) {
        self.a.load(W::D, RCX, st(OFF_FPSCR));
        self.a.alu_i(Alu::And, W::D, RCX, mask as i32);
        self.a.alu_i(Alu::Cmp, W::D, RCX, want as i32);
        self.a.jcc(Cc::Ne, slow);
    }

    fn fload(&mut self, double: bool, x: Xmm, f: u16) {
        self.a.sse_op(sse(double, Sse::Movss, Sse::Movsd), x, Xm::M(fmem(f)));
    }

    fn fstore(&mut self, double: bool, f: u16, x: Xmm) {
        if double {
            self.a.movsd_store(fmem(f), x);
        } else {
            self.a.movss_store(fmem(f), x);
        }
    }

    fn negate(&mut self, double: bool, x: Xmm) {
        self.a.sse_op(Sse::Xorps, x, Xm::M(Mem::at(CTX, if double { CTX_SIGN64 } else { CTX_SIGN32 })));
    }

    fn range(&mut self, double: bool, x: Xmm, zero_ok: bool, slow: Label) {
        self.range_with(double, x, if zero_ok { Zero::Ok } else { Zero::Slow }, slow);
    }

    fn range_with(&mut self, double: bool, x: Xmm, zero: Zero, slow: Label) {
        let ok = self.a.label();
        let w = if double { W::Q } else { W::D };
        self.a.movd_from_xmm(w, RCX, x);
        self.a.load(w, RDX, RCX);
        self.a.shift_i(Shf::Shl, w, RDX, 1);
        match zero {
            Zero::Slow => {}
            Zero::Ok => self.a.jcc(Cc::E, ok),
            Zero::Inputs(a, b) => {
                let nonzero = self.a.label();
                self.a.jcc(Cc::Ne, nonzero);
                for f in [a, b] {
                    self.a.load(w, RDX, fmem(f));
                    self.a.shift_i(Shf::Shl, w, RDX, 1);
                    self.a.jcc(Cc::E, ok);
                }
                self.a.jmp(slow);
                self.a.bind(nonzero);
            }
            Zero::Double(f) => {
                let nonzero = self.a.label();
                self.a.jcc(Cc::Ne, nonzero);
                self.a.load(W::Q, RDX, fmem(f));
                self.a.shift_i(Shf::Shl, W::Q, RDX, 1);
                self.a.jcc(Cc::E, ok);
                self.a.jmp(slow);
                self.a.bind(nonzero);
            }
        }
        self.a.shift_i(Shf::Shr, w, RDX, if double { 53 } else { 24 });
        self.a.alu_i(Alu::Sub, W::D, RDX, 2);
        self.a.alu_i(Alu::Cmp, W::D, RDX, if double { 2043 } else { 251 });
        self.a.jcc(Cc::A, slow);
        self.a.bind(ok);
    }

    fn mul(&mut self, double: bool, x: Xmm, n: u16, m: u16) {
        self.fload(double, x, n);
        self.a.sse_op(sse(double, Sse::Mulss, Sse::Mulsd), x, Xm::M(fmem(m)));
    }

    pub(super) fn float(&mut self, u: &Uop, _mask: u8) {
        match *u {
            Uop::GetS { d, f } => {
                let r = self.host(d).unwrap_or(RAX);
                self.a.load(W::D, r, fmem(f));
                self.put(d, r);
            }
            Uop::SetS { f, s } => self.set_lane(f, s, 2),
            Uop::GetLane { d, f, size, signed } => {
                let r = self.host(d).unwrap_or(RAX);
                match (size, signed) {
                    (0, false) => self.a.movzx(W::B, r, fmem(f)),
                    (0, true) => self.a.movsx(W::B, W::D, r, fmem(f)),
                    (1, false) => self.a.movzx(W::H, r, fmem(f)),
                    (1, true) => self.a.movsx(W::H, W::D, r, fmem(f)),
                    _ => self.a.load(W::D, r, fmem(f)),
                }
                self.put(d, r);
            }
            Uop::SetLane { f, s, size } => self.set_lane(f, s, size),
            Uop::FpscrFlags => {
                self.a.load(W::D, RAX, st(OFF_FPSCR));
                for (bit, flag) in [(31, 8), (30, 4), (29, 2), (28, 1)] {
                    self.a.bt_op(4, W::D, RAX, bit);
                    self.a.setcc(Cc::B, Self::flag_mem(flag));
                }
                self.hf = Hf::No;
            }
            Uop::FMov { double, d, m } => {
                let slow = self.slow();
                self.guard(LEN, 0, slow);
                let w = if double { W::Q } else { W::D };
                self.a.load(w, RAX, fmem(m));
                self.a.mov(w, fmem(d), RAX);
            }
            Uop::FImm { double, d, imm } => {
                let slow = self.slow();
                self.guard(LEN, 0, slow);
                if double {
                    self.a.mov_imm64(RAX, imm);
                    self.a.mov(W::Q, fmem(d), RAX);
                } else {
                    self.a.mov_i(W::D, fmem(d), imm as u32 as i32);
                }
            }
            Uop::FUnary { op, double, d, m } => {
                let slow = self.slow();
                match op {
                    FUn::Neg | FUn::Abs => {
                        self.guard(LEN, 0, slow);
                        let w = if double { W::Q } else { W::D };
                        self.a.load(w, RAX, fmem(m));
                        self.a.bt_op(if op == FUn::Neg { 7 } else { 6 }, w, RAX, if double { 63 } else { 31 });
                        self.a.mov(w, fmem(d), RAX);
                    }
                    FUn::Sqrt => {
                        self.guard(ARITH, IXC, slow);
                        self.a.sse_op(sse(double, Sse::Sqrtss, Sse::Sqrtsd), X0, Xm::M(fmem(m)));
                        self.range(double, X0, true, slow);
                        self.fstore(double, d, X0);
                    }
                }
            }
            Uop::FArith { op, double, d, n, m } => {
                let slow = self.slow();
                self.guard(ARITH, IXC, slow);
                let (add, sub, div) = (sse(double, Sse::Addss, Sse::Addsd), sse(double, Sse::Subss, Sse::Subsd), sse(double, Sse::Divss, Sse::Divsd));
                let zero_ok = match op {
                    VfpArith::Add | VfpArith::Sub => {
                        self.fload(double, X0, n);
                        self.a.sse_op(if op == VfpArith::Add { add } else { sub }, X0, Xm::M(fmem(m)));
                        Zero::Ok
                    }
                    VfpArith::Mul | VfpArith::Nmul => {
                        self.mul(double, X0, n, m);
                        Zero::Inputs(n, m)
                    }
                    VfpArith::Div => {
                        self.fload(double, X0, n);
                        self.a.sse_op(div, X0, Xm::M(fmem(m)));
                        Zero::Inputs(n, n)
                    }
                    VfpArith::Mla | VfpArith::Mls | VfpArith::Nmls | VfpArith::Nmla => {
                        self.mul(double, X1, n, m);
                        self.range_with(double, X1, Zero::Inputs(n, m), slow);
                        match op {
                            VfpArith::Mla => {
                                self.fload(double, X0, d);
                                self.a.sse_op(add, X0, Xm::X(X1));
                            }
                            VfpArith::Mls => {
                                self.fload(double, X0, d);
                                self.a.sse_op(sub, X0, Xm::X(X1));
                            }
                            VfpArith::Nmls => {
                                self.a.sse_op(Sse::Movaps, X0, Xm::X(X1));
                                self.a.sse_op(sub, X0, Xm::M(fmem(d)));
                            }
                            _ => {
                                self.fload(double, X0, d);
                                self.negate(double, X0);
                                self.negate(double, X1);
                                self.a.sse_op(add, X0, Xm::X(X1));
                            }
                        }
                        Zero::Ok
                    }
                };
                self.range_with(double, X0, zero_ok, slow);
                if op == VfpArith::Nmul {
                    self.negate(double, X0);
                }
                self.fstore(double, d, X0);
            }
            Uop::FCmp { double, d, m, .. } => {
                let slow = self.slow();
                self.guard(FZ, 0, slow);
                self.fload(double, X0, d);
                let ucomi = sse(double, Sse::Ucomiss, Sse::Ucomisd);
                match m {
                    Some(m) => self.a.sse_op(ucomi, X0, Xm::M(fmem(m))),
                    None => {
                        self.a.sse_op(Sse::Xorps, X1, Xm::X(X1));
                        self.a.sse_op(ucomi, X0, Xm::X(X1));
                    }
                }
                self.a.jcc(Cc::P, slow);
                self.a.setcc(Cc::Ae, RAX);
                self.a.setcc(Cc::E, RCX);
                self.a.setcc(Cc::B, RDX);
                self.a.movzx(W::B, RAX, RAX);
                self.a.shift_i(Shf::Shl, W::D, RAX, 29);
                self.a.movzx(W::B, RCX, RCX);
                self.a.shift_i(Shf::Shl, W::D, RCX, 30);
                self.a.alu(Alu::Or, W::D, RAX, RCX);
                self.a.movzx(W::B, RDX, RDX);
                self.a.shift_i(Shf::Shl, W::D, RDX, 31);
                self.a.alu(Alu::Or, W::D, RAX, RDX);
                self.a.load(W::D, RCX, st(OFF_FPSCR));
                self.a.alu_i(Alu::And, W::D, RCX, 0x0fff_ffff);
                self.a.alu(Alu::Or, W::D, RCX, RAX);
                self.a.mov(W::D, st(OFF_FPSCR), RCX);
            }
            Uop::FCvt { to_double, d, m } => {
                let slow = self.slow();
                if to_double {
                    self.guard(FZ, 0, slow);
                    self.a.sse_op(Sse::Cvtss2sd, X0, Xm::M(fmem(m)));
                    self.a.sse_op(Sse::Ucomisd, X0, Xm::X(X0));
                    self.a.jcc(Cc::P, slow);
                    self.fstore(true, d, X0);
                } else {
                    self.guard(RMODE | FZ | IXC, IXC, slow);
                    self.a.sse_op(Sse::Cvtsd2ss, X0, Xm::M(fmem(m)));
                    self.range_with(false, X0, Zero::Double(m), slow);
                    self.fstore(false, d, X0);
                }
            }
            Uop::FFromInt { double, signed, d, m } => {
                let slow = self.slow();
                if !double {
                    self.guard(RMODE | IXC, IXC, slow);
                }
                if signed {
                    self.a.movsx(W::D, W::Q, RAX, fmem(m));
                } else {
                    self.a.load(W::D, RAX, fmem(m));
                }
                self.a.cvtsi2s(double, W::Q, X0, RAX);
                self.fstore(double, d, X0);
            }
            Uop::FToInt { double, signed, round_zero, d, m } => {
                let slow = self.slow();
                let mask = FZ | IXC | if round_zero { 0 } else { RMODE };
                self.guard(mask, IXC, slow);
                if signed {
                    self.a.cvts2si(double, round_zero, W::D, RAX, Xm::M(fmem(m)));
                    self.a.alu_i(Alu::Cmp, W::D, RAX, i32::MIN);
                    self.a.jcc(Cc::E, slow);
                } else {
                    self.a.cvts2si(double, round_zero, W::Q, RAX, Xm::M(fmem(m)));
                    self.a.load(W::Q, RCX, RAX);
                    self.a.shift_i(Shf::Shr, W::Q, RCX, 32);
                    self.a.jcc(Cc::Ne, slow);
                }
                self.a.mov(W::D, fmem(d), RAX);
            }
            _ => unreachable!("not a float uop: {u:?}"),
        }
    }

    fn set_lane(&mut self, f: u16, s: V, size: u8) {
        let w = match size {
            0 => W::B,
            1 => W::H,
            _ => W::D,
        };
        match self.loc(s) {
            Loc::I(x) => self.a.mov_i(w, fmem(f), x as i32),
            Loc::G(g) => self.a.mov(w, fmem(f), g),
            Loc::M(m) => {
                self.a.load(W::D, RAX, m);
                self.a.mov(w, fmem(f), RAX);
            }
        }
    }
}

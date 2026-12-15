use super::asm::*;
use super::context::MODE_EXACT;
use super::state::FpMode;
use super::{Emitter, STATE, WORK};
use crate::jit::ir::{Uop, VImm, VMisc, VOp};
use crate::jit::layout::*;

const V0: Vr = Vr(0);
const V1: Vr = Vr(1);
const PRODUCT_BY_ELEMENT: u32 = 9;

enum Shape {
    Plain(Same),
    Destructive(Same),
    Select(Same),
    Float(Same),
    Product(Option<Same>),
}

fn shape(op: VOp) -> (Shape, u8) {
    let int = |u: bool, code: u32| Shape::Plain(Same::int(u, code));
    match op {
        VOp::Add(s) => (Shape::Plain(Same::ADD), s),
        VOp::Sub(s) => (Shape::Plain(Same::SUB), s),
        VOp::Mul(s) => (Shape::Plain(Same::MUL), s),
        VOp::Mla(s) => (Shape::Destructive(Same::MLA), s),
        VOp::Mls(s) => (Shape::Destructive(Same::MLS), s),
        VOp::And => (Shape::Plain(Same::AND), 0),
        VOp::Bic => (Shape::Plain(Same::BIC), 0),
        VOp::Orr => (Shape::Plain(Same::ORR), 0),
        VOp::Orn => (Shape::Plain(Same::ORN), 0),
        VOp::Eor => (Shape::Plain(Same::EOR), 0),
        VOp::Bsl => (Shape::Select(Same::BSL), 0),
        VOp::Bit => (Shape::Select(Same::BIT), 0),
        VOp::Bif => (Shape::Select(Same::BIF), 0),
        VOp::Cgt(s, u) => (int(u, 6), s),
        VOp::Cge(s, u) => (int(u, 7), s),
        VOp::Ceq(s) => (Shape::Plain(Same::CMEQ), s),
        VOp::Tst(s) => (Shape::Plain(Same::TST), s),
        VOp::Max(s, u) => (int(u, 12), s),
        VOp::Min(s, u) => (int(u, 13), s),
        VOp::Qadd(s, u) => (int(u, 1), s),
        VOp::Qsub(s, u) => (int(u, 5), s),
        VOp::FAdd => (Shape::Float(Same::FADD), 2),
        VOp::FSub => (Shape::Float(Same::FSUB), 2),
        VOp::FMul => (Shape::Product(None), 2),
        VOp::FMla => (Shape::Product(Some(Same::FADD)), 2),
        VOp::FMls => (Shape::Product(Some(Same::FSUB)), 2),
        VOp::FMax => (Shape::Float(Same::FMAX), 2),
        VOp::FMin => (Shape::Float(Same::FMIN), 2),
        VOp::FPadd => (Shape::Float(Same::FADDP), 2),
        VOp::FCeq => (Shape::Float(Same::FCMEQ), 2),
        VOp::FCge => (Shape::Float(Same::FCMGE), 2),
        VOp::FCgt => (Shape::Float(Same::FCMGT), 2),
        VOp::FAcge => (Shape::Float(Same::FACGE), 2),
        VOp::FAcgt => (Shape::Float(Same::FACGT), 2),
    }
}

pub(super) fn bytes(q: bool) -> u16 {
    if q {
        16
    } else {
        8
    }
}

impl Emitter<'_> {
    pub(super) fn copy(&mut self, r: Vr) -> Vr {
        let d = self.now.cache.fresh();
        self.a.same(Same::ORR, Arr { q: true, size: 0 }, d, r, r);
        d
    }

    fn three(&mut self, op: VOp, q: bool, d: u16, n: u16, m: u16) {
        let len = bytes(q);
        let (shape, size) = shape(op);
        let arr = Arr { q, size };
        if let Shape::Product(_) = shape {
            self.guard(MODE_EXACT);
        }
        if let Shape::Product(_) | Shape::Float(_) = shape {
            self.fp_mode(FpMode::Neon);
        }
        let (x, y) = (self.fget(n, len), self.fget(m, len));
        let r = match shape {
            Shape::Plain(op) | Shape::Float(op) => {
                let r = self.now.cache.fresh();
                self.a.same(op, arr, r, x, y);
                r
            }
            Shape::Destructive(op) | Shape::Select(op) => {
                let old = self.fget(d, len);
                let r = self.copy(old);
                self.a.same(op, arr, r, x, y);
                r
            }
            Shape::Product(None) => {
                let r = self.now.cache.fresh();
                self.a.same(Same::FMUL, arr, r, x, y);
                r
            }
            Shape::Product(Some(op)) => {
                self.a.same(Same::FMUL, arr, V0, x, y);
                self.accumulate(op, arr, d, len)
            }
        };
        self.fput(d, len, r);
    }

    fn accumulate(&mut self, op: Same, arr: Arr, d: u16, len: u16) -> Vr {
        let old = self.fget(d, len);
        let r = self.now.cache.fresh();
        self.a.same(op, arr, r, old, V0);
        r
    }

    fn scalar(&mut self, op: VOp, q: bool, d: u16, n: u16, m: u16) {
        let len = bytes(q);
        let (shape, size) = shape(op);
        let arr = Arr { q, size };
        let Shape::Product(acc) = shape else {
            let x = self.fget(n, len);
            self.lanes(arr, V1, m);
            let r = match shape {
                Shape::Plain(op) => {
                    let r = self.now.cache.fresh();
                    self.a.same(op, arr, r, x, V1);
                    r
                }
                Shape::Destructive(op) => {
                    let old = self.fget(d, len);
                    let r = self.copy(old);
                    self.a.same(op, arr, r, x, V1);
                    r
                }
                _ => unreachable!("no scalar form of {op:?}"),
            };
            self.fput(d, len, r);
            return;
        };
        self.guard(MODE_EXACT);
        self.fp_mode(FpMode::Neon);
        let x = self.fget(n, len);
        let y = self.fget(m, 4);
        let r = match acc {
            None => {
                let r = self.now.cache.fresh();
                self.a.by_element(false, PRODUCT_BY_ELEMENT, arr, r, x, y);
                r
            }
            Some(op) => {
                self.a.by_element(false, PRODUCT_BY_ELEMENT, arr, V0, x, y);
                self.accumulate(op, arr, d, len)
            }
        };
        self.fput(d, len, r);
    }

    pub(super) fn lanes(&mut self, arr: Arr, to: Vr, m: u16) {
        let whole = m & !7;
        match self.now.cache.find(whole, 8) {
            Some(r) => self.a.dup_lane(arr, to, r, ((m - whole) >> arr.size) as u8),
            None => {
                self.a.add_i(W::X, WORK, STATE, OFF_D as u32 + m as u32);
                self.a.ld1_dup(arr, to, WORK);
            }
        }
    }

    pub(super) fn constant(&mut self, to: Vr, imm: u64) {
        if imm == 0 {
            self.a.zero(to);
        } else if imm >> 32 == imm & 0xffff_ffff {
            self.a.mov_i(WORK, imm as u32);
            self.a.dup_core(Arr { q: true, size: 2 }, to, WORK);
        } else {
            self.a.mov_i64(WORK, imm);
            self.a.dup_core(Arr { q: true, size: 3 }, to, WORK);
        }
    }

    fn immediate(&mut self, op: VImm, q: bool, d: u16, imm: u64) {
        let len = bytes(q);
        let op = match op {
            VImm::Mov => {
                let r = self.now.cache.fresh();
                self.constant(r, imm);
                self.fput(d, len, r);
                return;
            }
            VImm::Orr => Same::ORR,
            VImm::And => Same::AND,
        };
        self.constant(V0, imm);
        let old = self.fget(d, len);
        let r = self.now.cache.fresh();
        self.a.same(op, Arr { q, size: 0 }, r, old, V0);
        self.fput(d, len, r);
    }

    fn misc(&mut self, op: VMisc, q: bool, d: u16, m: u16) {
        let op = match op {
            VMisc::FromSigned => Misc::from_int(false),
            VMisc::FromUnsigned => Misc::from_int(true),
            VMisc::ToSigned => Misc::to_int(false),
            VMisc::ToUnsigned => Misc::to_int(true),
            VMisc::Negf => Misc::FNEG,
            VMisc::Absf => Misc::FABS,
            VMisc::Mvn => Misc::NOT,
        };
        if !matches!(op, Misc::FNEG | Misc::FABS | Misc::NOT) {
            self.fp_mode(FpMode::Neon);
        }
        let x = self.fget(m, bytes(q));
        let r = self.now.cache.fresh();
        self.a.misc(op, Arr { q, size: 2 }, r, x);
        self.fput(d, bytes(q), r);
    }

    pub(super) fn vector(&mut self, u: &Uop) {
        match *u {
            Uop::Vec { op, q, d, n, m } => self.three(op, q, d, n, m),
            Uop::VecScalar { op, q, d, n, m } => self.scalar(op, q, d, n, m),
            Uop::VecImm { op, q, d, imm } => self.immediate(op, q, d, imm),
            Uop::VecMisc { op, q, d, m } => self.misc(op, q, d, m),
            Uop::VecTrn { size, q, d, m } => {
                let (x, y) = (self.fget(d, bytes(q)), self.fget(m, bytes(q)));
                let arr = Arr { q, size };
                let (a, b) = (self.now.cache.fresh(), self.now.cache.fresh());
                self.a.permute(Perm::Trn1, arr, a, x, y);
                self.a.permute(Perm::Trn2, arr, b, x, y);
                self.fput(d, bytes(q), a);
                self.fput(m, bytes(q), b);
            }
            Uop::VecDup { size, q, d, s } => {
                let s = self.reg(s, WORK);
                let r = self.now.cache.fresh();
                self.a.dup_core(Arr { q, size }, r, s);
                self.fput(d, bytes(q), r);
            }
            Uop::VecDupLane { size, q, d, m } => {
                let r = self.now.cache.fresh();
                self.lanes(Arr { q, size }, r, m);
                self.fput(d, bytes(q), r);
            }
            _ => unreachable!("not a vector uop: {u:?}"),
        }
    }
}

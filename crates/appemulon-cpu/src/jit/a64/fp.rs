use super::asm::*;
use super::context::*;
use super::state::{FpMode, HostFlags};
use super::{Emitter, MODE, STATE, WORK, WORK2};
use crate::arm::ir::vfp::VfpArith;
use crate::jit::ir::{FUn, Uop};
use crate::jit::layout::*;

const V0: Vr = Vr(0);
const V1: Vr = Vr(1);

fn bytes(double: bool) -> u16 {
    if double {
        8
    } else {
        4
    }
}

impl Emitter<'_> {
    pub(super) fn fget(&mut self, f: u16, len: u16) -> Vr {
        if let Some(r) = self.now.cache.find(f, len) {
            return r;
        }
        let r = self.now.cache.fresh();
        self.a.v_mem(len as u32, true, r, STATE, OFF_D as u32 + f as u32);
        self.now.cache.hold(f, len, r);
        r
    }

    pub(super) fn fput(&mut self, f: u16, len: u16, r: Vr) {
        self.a.v_mem(len as u32, false, r, STATE, OFF_D as u32 + f as u32);
        self.now.cache.hold(f, len, r);
    }

    pub(super) fn guard(&mut self, bit: u8) {
        let slow = self.slow();
        self.a.tb(true, MODE, bit, slow);
    }

    fn arith(&mut self, op: VfpArith, double: bool, d: u16, n: u16, m: u16) {
        let len = bytes(double);
        self.guard(if matches!(op, VfpArith::Add | VfpArith::Sub) { MODE_VECTORS } else { MODE_VFP_PRODUCT });
        self.fp_mode(FpMode::Vfp);
        let (x, y) = (self.fget(n, len), self.fget(m, len));
        let plain = match op {
            VfpArith::Add => Some(FpBin::ADD),
            VfpArith::Sub => Some(FpBin::SUB),
            VfpArith::Mul => Some(FpBin::MUL),
            VfpArith::Nmul => Some(FpBin::NMUL),
            VfpArith::Div => Some(FpBin::DIV),
            _ => None,
        };
        if let Some(op) = plain {
            let r = self.now.cache.fresh();
            self.a.fp_bin(op, double, r, x, y);
            self.fput(d, len, r);
            return;
        }
        let negated = matches!(op, VfpArith::Mls | VfpArith::Nmla);
        self.a.fp_bin(if negated { FpBin::NMUL } else { FpBin::MUL }, double, V0, x, y);
        let mut acc = self.fget(d, len);
        if matches!(op, VfpArith::Nmla | VfpArith::Nmls) {
            self.a.fp_un(FpUn::NEG, double, V1, acc);
            acc = V1;
        }
        let r = self.now.cache.fresh();
        self.a.fp_bin(FpBin::ADD, double, r, acc, V0);
        self.fput(d, len, r);
    }

    fn compare(&mut self, double: bool, d: u16, m: Option<u16>, signaling: bool) {
        let len = bytes(double);
        self.fp_mode(FpMode::Vfp);
        let x = self.fget(d, len);
        let y = m.map(|m| self.fget(m, len));
        self.a.fcmp(signaling, double, x, y);
        self.a.mrs(WORK, Sys::Nzcv);
        self.a.ldr(Width::W, WORK2, STATE, OFF_FPSCR as u32);
        self.a.shift_i(Shift::Lsr, W::W, WORK, WORK, 28);
        self.a.bfi(W::W, WORK2, WORK, 28, 4);
        self.a.str(Width::W, WORK2, STATE, OFF_FPSCR as u32);
        self.now.flags = HostFlags::Compare;
    }

    fn convert_from_int(&mut self, double: bool, signed: bool, d: u16, m: u16) {
        if !double {
            self.fp_mode(FpMode::Vfp);
            let x = self.fget(m, 4);
            let r = self.now.cache.fresh();
            self.a.single_from_int(!signed, r, x);
            self.fput(d, 4, r);
            return;
        }
        match self.now.cache.find(m, 4) {
            Some(x) => self.a.fmov_to_core(W::W, WORK, x),
            None => self.a.ldr(Width::W, WORK, STATE, OFF_D as u32 + m as u32),
        }
        let r = self.now.cache.fresh();
        self.a.double_from_int(!signed, r, WORK);
        self.fput(d, 8, r);
    }

    fn convert_to_int(&mut self, double: bool, signed: bool, round_zero: bool, d: u16, m: u16) {
        if !round_zero {
            self.guard(MODE_EXACT);
        }
        self.fp_mode(FpMode::Vfp);
        let mut x = self.fget(m, bytes(double));
        if !round_zero {
            self.a.fp_un(FpUn::ROUND_CURRENT, double, V0, x);
            x = V0;
        }
        let r = self.now.cache.fresh();
        if double {
            self.a.double_to_int(!signed, WORK, x);
            self.a.fmov_from_core(W::W, r, WORK);
        } else {
            self.a.single_to_int(!signed, r, x);
        }
        self.fput(d, 4, r);
    }

    pub(super) fn float(&mut self, u: &Uop) {
        match *u {
            Uop::GetS { d, f } => {
                let d = self.dst(d);
                match self.now.cache.find(f, 4) {
                    Some(x) => self.a.fmov_to_core(W::W, d, x),
                    None => self.a.ldr(Width::W, d, STATE, OFF_D as u32 + f as u32),
                }
            }
            Uop::SetS { f, s } => self.set_lane(f, s, 2),
            Uop::GetLane { d, f, size, signed } => {
                let d = self.dst(d);
                let w = [Width::B, Width::H, Width::W][size as usize];
                self.a.mem(w, true, signed && size < 2, d, STATE, OFF_D as u32 + f as u32);
            }
            Uop::SetLane { f, s, size } => self.set_lane(f, s, size),
            Uop::FMov { double, d, m } => {
                self.guard(MODE_VECTORS);
                let len = bytes(double);
                let x = self.fget(m, len);
                if d != m {
                    let r = self.now.cache.fresh();
                    self.a.fp_un(FpUn::MOV, double, r, x);
                    self.fput(d, len, r);
                }
            }
            Uop::FImm { double, d, imm } => {
                self.guard(MODE_VECTORS);
                let r = self.now.cache.fresh();
                self.a.mov_i64(WORK, imm);
                self.a.fmov_from_core(if double { W::X } else { W::W }, r, WORK);
                self.fput(d, bytes(double), r);
            }
            Uop::FUnary { op, double, d, m } => {
                self.guard(MODE_VECTORS);
                let op = match op {
                    FUn::Neg => FpUn::NEG,
                    FUn::Abs => FpUn::ABS,
                    FUn::Sqrt => {
                        self.fp_mode(FpMode::Vfp);
                        FpUn::SQRT
                    }
                };
                let len = bytes(double);
                let x = self.fget(m, len);
                let r = self.now.cache.fresh();
                self.a.fp_un(op, double, r, x);
                self.fput(d, len, r);
            }
            Uop::FArith { op, double, d, n, m } => self.arith(op, double, d, n, m),
            Uop::FCmp { double, d, m, signaling } => self.compare(double, d, m, signaling),
            Uop::FCvt { to_double, d, m } => {
                self.fp_mode(FpMode::Vfp);
                let x = self.fget(m, bytes(!to_double));
                let r = self.now.cache.fresh();
                self.a.fcvt(to_double, r, x);
                self.fput(d, bytes(to_double), r);
            }
            Uop::FFromInt { double, signed, d, m } => self.convert_from_int(double, signed, d, m),
            Uop::FToInt { double, signed, round_zero, d, m } => self.convert_to_int(double, signed, round_zero, d, m),
            _ => unreachable!("not a float uop: {u:?}"),
        }
    }

    fn set_lane(&mut self, f: u16, s: crate::jit::ir::V, size: u8) {
        let w = [Width::B, Width::H, Width::W][size as usize];
        let s = self.reg(s, WORK);
        self.a.str(w, s, STATE, OFF_D as u32 + f as u32);
        self.now.cache.forget(f, 1 << size);
    }
}

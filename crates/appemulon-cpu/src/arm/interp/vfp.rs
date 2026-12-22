use super::softfloat::{Fmt, Fp, Relation, Round, F32, F64, IOC};
use super::{Flow, Interp, Stop};
use crate::arm::ir::vfp::{FpSysReg, VfpArith, VfpUnary};
use crate::arm::ir::{VfpOp, PC};
use crate::arm::state::FPSCR_MASK;

pub const FPSID: u32 = 0x4103_30c0;
pub const MVFR0: u32 = 0x1111_0222;
pub const MVFR1: u32 = 0x0001_1111;
pub const FPEXC_EN: u32 = 0x4000_0000;

macro_rules! mem {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(f) => return Flow::Exit(Stop::Fault(f)),
        }
    };
}

fn fmt(double: bool) -> &'static Fmt {
    if double {
        &F64
    } else {
        &F32
    }
}

fn is_scalar(r: u8, double: bool) -> bool {
    if double {
        r & 0xc == 0
    } else {
        r & 0x18 == 0
    }
}

fn advance(r: u8, delta: u8, double: bool) -> u8 {
    let mask = if double { 3 } else { 7 };
    (r.wrapping_add(delta) & mask) | (r & !mask)
}

fn arith(fp: &mut Fp, op: VfpArith, d: u64, n: u64, m: u64, f: &Fmt) -> u64 {
    let neg = |x: u64| x ^ f.sign();
    match op {
        VfpArith::Mla => {
            let p = fp.mul(n, m, f);
            fp.add(d, p, f)
        }
        VfpArith::Mls => {
            let p = fp.mul(n, m, f);
            fp.add(d, neg(p), f)
        }
        VfpArith::Nmls => {
            let p = fp.mul(n, m, f);
            fp.add(neg(d), p, f)
        }
        VfpArith::Nmla => {
            let p = fp.mul(n, m, f);
            fp.add(neg(d), neg(p), f)
        }
        VfpArith::Mul => fp.mul(n, m, f),
        VfpArith::Nmul => neg(fp.mul(n, m, f)),
        VfpArith::Add => fp.add(n, m, f),
        VfpArith::Sub => fp.sub(n, m, f),
        VfpArith::Div => fp.div(n, m, f),
    }
}

fn unary(fp: &mut Fp, op: VfpUnary, m: u64, f: &Fmt) -> u64 {
    match op {
        VfpUnary::Mov => m,
        VfpUnary::Abs => m & f.abs_mask(),
        VfpUnary::Neg => m ^ f.sign(),
        VfpUnary::Sqrt => fp.sqrt(m, f),
    }
}

fn compare_flags(r: Relation) -> u32 {
    match r {
        Relation::Equal => 0x6,
        Relation::Less => 0x8,
        Relation::Greater => 0x2,
        Relation::Unordered => 0x3,
    }
}

pub fn to_int(fp: &mut Fp, x: u64, f: &Fmt, round: Round, scale: i32, signed: bool, bits: u32) -> u64 {
    if f.is_nan(x) {
        fp.flags |= IOC;
        return 0;
    }
    if signed {
        let max = (1i64 << (bits - 1)) - 1;
        fp.float_to_int(x, f, round, scale, -max - 1, max) as u64
    } else {
        fp.float_to_uint(x, f, round, scale, (1u64 << bits) - 1)
    }
}

impl Interp {
    fn fpreg(&self, double: bool, r: u8) -> u64 {
        if double {
            self.st.d[r as usize]
        } else {
            self.st.s(r as usize) as u64
        }
    }

    fn set_fpreg(&mut self, double: bool, r: u8, v: u64) {
        if double {
            self.st.d[r as usize] = v;
        } else {
            self.st.set_s(r as usize, v as u32);
        }
    }

    fn vector_shape(&self, double: bool, vd: u8, vm: u8) -> (u32, u8, u8) {
        let len = (self.st.fpscr >> 16) & 7;
        if len == 0 || is_scalar(vd, double) {
            return (0, 0, 0);
        }
        let stride = ((self.st.fpscr >> 20) & 3) as u8;
        let delta_d = if double { (stride >> 1) + 1 } else { stride + 1 };
        let delta_m = if is_scalar(vm, double) { 0 } else { delta_d };
        (len, delta_d, delta_m)
    }

    fn vfp_arith(&mut self, op: VfpArith, double: bool, mut vd: u8, mut vn: u8, mut vm: u8) {
        let f = fmt(double);
        let mut fp = Fp::from_fpscr(self.st.fpscr);
        let (mut len, delta_d, delta_m) = self.vector_shape(double, vd, vm);
        let mut f0 = self.fpreg(double, vn);
        let mut f1 = self.fpreg(double, vm);
        loop {
            let d = self.fpreg(double, vd);
            let r = arith(&mut fp, op, d, f0, f1, f);
            self.set_fpreg(double, vd, r);
            if len == 0 {
                break;
            }
            len -= 1;
            vd = advance(vd, delta_d, double);
            vn = advance(vn, delta_d, double);
            f0 = self.fpreg(double, vn);
            if delta_m != 0 {
                vm = advance(vm, delta_m, double);
                f1 = self.fpreg(double, vm);
            }
        }
        self.st.fpscr |= fp.flags;
    }

    fn vfp_unary(&mut self, op: VfpUnary, double: bool, mut vd: u8, mut vm: u8) {
        let f = fmt(double);
        let mut fp = Fp::from_fpscr(self.st.fpscr);
        let (mut len, delta_d, delta_m) = self.vector_shape(double, vd, vm);
        let mut f0 = self.fpreg(double, vm);
        loop {
            let r = unary(&mut fp, op, f0, f);
            self.set_fpreg(double, vd, r);
            if len == 0 {
                break;
            }
            if delta_m == 0 {
                for _ in 0..len {
                    vd = advance(vd, delta_d, double);
                    self.set_fpreg(double, vd, r);
                }
                break;
            }
            len -= 1;
            if double {
                vd = advance(vm, delta_m, double);
            } else {
                vd = advance(vd, delta_d, double);
                vm = advance(vm, delta_m, double);
            }
            f0 = self.fpreg(double, vm);
        }
        self.st.fpscr |= fp.flags;
    }

    fn vfp_mov_imm(&mut self, double: bool, mut vd: u8, imm: u64) {
        let (mut len, delta_d, _) = self.vector_shape(double, vd, 0);
        loop {
            self.set_fpreg(double, vd, imm);
            if len == 0 {
                break;
            }
            len -= 1;
            vd = advance(vd, delta_d, double);
        }
    }

    fn read_sys(&self, reg: FpSysReg) -> u32 {
        match reg {
            FpSysReg::Fpsid => FPSID,
            FpSysReg::Fpscr => self.st.fpscr,
            FpSysReg::Mvfr0 => MVFR0,
            FpSysReg::Mvfr1 => MVFR1,
            FpSysReg::Fpexc => FPEXC_EN,
        }
    }

    pub(crate) fn exec_vfp(&mut self, op: VfpOp) -> Flow {
        match op {
            VfpOp::Transfer { load, double, vd, rn, offset } => {
                let a = self.base(rn).wrapping_add(offset as u32);
                if load {
                    let v = mem!(if double { self.mem.read64(a) } else { self.mem.read32(a).map(u64::from) });
                    self.set_fpreg(double, vd, v);
                } else {
                    let v = self.fpreg(double, vd);
                    mem!(if double { self.mem.write64(a, v) } else { self.mem.write32(a, v as u32) });
                }
            }
            VfpOp::Multiple { load, double, vd, count, rn, decrement, writeback, words } => {
                let base = self.base(rn);
                let bytes = words as u32 * 4;
                let mut at = if decrement { base.wrapping_sub(bytes) } else { base };
                let step = if double { 8 } else { 4 };
                for i in 0..count {
                    let r = vd + i;
                    if load {
                        let v = mem!(if double { self.mem.read64(at) } else { self.mem.read32(at).map(u64::from) });
                        self.set_fpreg(double, r, v);
                    } else {
                        let v = self.fpreg(double, r);
                        mem!(if double { self.mem.write64(at, v) } else { self.mem.write32(at, v as u32) });
                    }
                    at = at.wrapping_add(step);
                }
                if writeback {
                    let v = if decrement { base.wrapping_sub(bytes) } else { base.wrapping_add(bytes) };
                    self.set(rn, v);
                }
            }
            VfpOp::ReadSys { reg, rt } => {
                let v = self.read_sys(reg);
                if rt == PC {
                    self.st.set_nzcv(v & 0xf000_0000);
                } else {
                    self.st.r[rt as usize] = v;
                }
            }
            VfpOp::WriteSys { reg, rt } => match reg {
                FpSysReg::Fpscr => self.st.fpscr = self.rv(rt) & FPSCR_MASK,
                FpSysReg::Fpexc if self.rv(rt) & FPEXC_EN == 0 => return Flow::Exit(Stop::Undefined),
                _ => {}
            },
            VfpOp::Arith { op, double, vd, vn, vm } => self.vfp_arith(op, double, vd, vn, vm),
            VfpOp::Unary { op, double, vd, vm } => self.vfp_unary(op, double, vd, vm),
            VfpOp::MovImm { double, vd, imm } => self.vfp_mov_imm(double, vd, imm),
            VfpOp::Compare { double, vd, vm, zero, signaling } => {
                let f = fmt(double);
                let mut fp = Fp::from_fpscr(self.st.fpscr);
                let a = self.fpreg(double, vd);
                let b = if zero { 0 } else { self.fpreg(double, vm) };
                let r = fp.compare(a, b, f, !signaling);
                self.st.fpscr = (self.st.fpscr & 0x0fff_ffff) | compare_flags(r) << 28 | fp.flags;
            }
            VfpOp::Precision { to_double, vd, vm } => {
                let mut fp = Fp::from_fpscr(self.st.fpscr);
                let (from, to) = if to_double { (&F32, &F64) } else { (&F64, &F32) };
                let v = fp.convert(self.fpreg(!to_double, vm), from, to);
                self.set_fpreg(to_double, vd, v);
                self.st.fpscr |= fp.flags;
            }
            VfpOp::FromInt { double, signed, vd, vm } => {
                let mut fp = Fp::from_fpscr(self.st.fpscr);
                let x = self.st.s(vm as usize);
                let v = if signed { fp.int_to_float(x as i32 as i64, 0, fmt(double)) } else { fp.uint_to_float(x as u64, 0, fmt(double)) };
                self.set_fpreg(double, vd, v);
                self.st.fpscr |= fp.flags;
            }
            VfpOp::ToInt { double, signed, round_zero, vd, vm } => {
                let mut fp = Fp::from_fpscr(self.st.fpscr);
                let round = if round_zero { Round::Zero } else { fp.round };
                let v = to_int(&mut fp, self.fpreg(double, vm), fmt(double), round, 0, signed, 32);
                self.st.set_s(vd as usize, v as u32);
                self.st.fpscr |= fp.flags;
            }
            VfpOp::FromFixed { double, signed, half, vd, frac } => {
                let mut fp = Fp::from_fpscr(self.st.fpscr);
                let raw = self.fpreg(double, vd);
                let f = fmt(double);
                let scale = -(frac as i32);
                let v = match (half, signed) {
                    (true, true) => fp.int_to_float(raw as u16 as i16 as i64, scale, f),
                    (true, false) => fp.uint_to_float(raw as u16 as u64, scale, f),
                    (false, true) => fp.int_to_float(raw as u32 as i32 as i64, scale, f),
                    (false, false) => fp.uint_to_float(raw as u32 as u64, scale, f),
                };
                self.set_fpreg(double, vd, v);
                self.st.fpscr |= fp.flags;
            }
            VfpOp::ToFixed { double, signed, half, vd, frac } => {
                let mut fp = Fp::from_fpscr(self.st.fpscr);
                let bits = if half { 16 } else { 32 };
                let v = to_int(&mut fp, self.fpreg(double, vd), fmt(double), Round::Zero, frac as i32, signed, bits);
                let v = match (half, signed) {
                    (true, true) => v as u16 as i16 as i64 as u64,
                    (false, true) => v as u32 as i32 as i64 as u64,
                    _ => v,
                };
                self.set_fpreg(double, vd, v);
                self.st.fpscr |= fp.flags;
            }
            VfpOp::ToCore { rt, sn } => {
                let v = self.st.s(sn as usize);
                if rt == PC {
                    self.st.set_nzcv(v);
                } else {
                    self.st.r[rt as usize] = v;
                }
            }
            VfpOp::FromCore { sn, rt } => {
                let v = self.rv(rt);
                self.st.set_s(sn as usize, v);
            }
            VfpOp::PairToCore { rt, rt2, sm } => {
                let (a, b) = (self.st.s(sm as usize), self.st.s(sm as usize + 1));
                self.set(rt, a);
                self.set(rt2, b);
            }
            VfpOp::PairFromCore { sm, rt, rt2 } => {
                let (a, b) = (self.rv(rt), self.rv(rt2));
                self.st.set_s(sm as usize, a);
                self.st.set_s(sm as usize + 1, b);
            }
            VfpOp::ScalarToCore { rt, dn, size, index, signed } => {
                let bits = 8u32 << size;
                let raw = self.st.d[dn as usize] >> ((index as u32) * bits);
                let v = match (size, signed) {
                    (0, true) => raw as u8 as i8 as u32,
                    (0, false) => raw as u8 as u32,
                    (1, true) => raw as u16 as i16 as u32,
                    (1, false) => raw as u16 as u32,
                    _ => raw as u32,
                };
                self.set(rt, v);
            }
            VfpOp::ScalarFromCore { dn, rt, size, index } => {
                let bits = 8u32 << size;
                let shift = index as u32 * bits;
                let mask = (u64::MAX >> (64 - bits)) << shift;
                let v = (self.rv(rt) as u64) << shift & mask;
                let d = &mut self.st.d[dn as usize];
                *d = (*d & !mask) | v;
            }
        }
        Flow::Next
    }
}

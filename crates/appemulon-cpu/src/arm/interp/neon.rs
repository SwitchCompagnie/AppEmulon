mod lanes;
mod ldst;
mod misc;

use self::lanes::*;
use super::softfloat::{Fp, Relation, Round, F32};
use super::vfp::to_int;
use super::{Flow, Interp};
use crate::arm::ir::neon::{FloatOp, ImmOp, IntOp, LogicOp, LongOp, NarrowOp, ScalarOp, ShiftOp};
use crate::arm::ir::NeonOp;

const QC: u32 = 1 << 27;
const SIGN: u64 = 0x8000_0000;

fn int_lane(op: IntOp, size: u8, unsigned: bool, d: u64, n: u64, m: u64, qc: &mut bool) -> u64 {
    let (a, b) = (value(n, size, unsigned), value(m, size, unsigned));
    let ones = mask(size);
    let flag = |c: bool| if c { ones } else { 0 };
    match op {
        IntOp::Hadd => trunc((a + b) >> 1, size),
        IntOp::Rhadd => trunc((a + b + 1) >> 1, size),
        IntOp::Hsub => trunc((a - b) >> 1, size),
        IntOp::Qadd => sat(a + b, size, unsigned, qc),
        IntOp::Qsub => sat(a - b, size, unsigned, qc),
        IntOp::Cgt => flag(a > b),
        IntOp::Cge => flag(a >= b),
        IntOp::Shl => trunc(shift_plain(b, shift_amount(n), size, unsigned), size),
        IntOp::Qshl => shift_sat(b, shift_amount(n), size, unsigned, false, qc),
        IntOp::Rshl => trunc(shift_round(b, shift_amount(n), size), size),
        IntOp::Qrshl => shift_sat(b, shift_amount(n), size, unsigned, true, qc),
        IntOp::Max | IntOp::Pmax => trunc(a.max(b), size),
        IntOp::Min | IntOp::Pmin => trunc(a.min(b), size),
        IntOp::Abd => trunc((a - b).abs(), size),
        IntOp::Aba => trunc(d as i128 + (a - b).abs(), size),
        IntOp::Add | IntOp::Padd => n.wrapping_add(m) & ones,
        IntOp::Sub => n.wrapping_sub(m) & ones,
        IntOp::Tst => flag(n & m != 0),
        IntOp::Ceq => flag(n == m),
        IntOp::Mla => d.wrapping_add(n.wrapping_mul(m)) & ones,
        IntOp::Mls => d.wrapping_sub(n.wrapping_mul(m)) & ones,
        IntOp::Mul => n.wrapping_mul(m) & ones,
        IntOp::Pmul => poly_mul(n, m, 8) & ones,
        IntOp::Qdmulh => doubling_high(n, m, size, false, qc),
        IntOp::Qrdmulh => doubling_high(n, m, size, true, qc),
    }
}

fn lt(fp: &mut Fp, a: u64, b: u64) -> bool {
    fp.compare(a, b, &F32, false) == Relation::Less
}

fn le(fp: &mut Fp, a: u64, b: u64) -> bool {
    matches!(fp.compare(a, b, &F32, false), Relation::Less | Relation::Equal)
}

fn eq(fp: &mut Fp, a: u64, b: u64) -> bool {
    fp.compare(a, b, &F32, true) == Relation::Equal
}

fn all(c: bool) -> u64 {
    if c {
        0xffff_ffff
    } else {
        0
    }
}

fn float_lane(fp: &mut Fp, op: FloatOp, d: u64, n: u64, m: u64) -> u64 {
    let f = &F32;
    let abs = |x: u64| x & !SIGN;
    match op {
        FloatOp::Add | FloatOp::Padd => fp.add(n, m, f),
        FloatOp::Sub => fp.sub(n, m, f),
        FloatOp::Abd => abs(fp.sub(n, m, f)),
        FloatOp::Mla => {
            let p = fp.mul(n, m, f);
            fp.add(p, d, f)
        }
        FloatOp::Mls => {
            let p = fp.mul(n, m, f);
            fp.sub(d, p, f)
        }
        FloatOp::Mul => fp.mul(n, m, f),
        FloatOp::Ceq => all(eq(fp, n, m)),
        FloatOp::Cge => all(le(fp, m, n)),
        FloatOp::Cgt => all(lt(fp, m, n)),
        FloatOp::Acge => all(le(fp, abs(m), abs(n))),
        FloatOp::Acgt => all(lt(fp, abs(m), abs(n))),
        FloatOp::Max | FloatOp::Pmax => fp.max(n, m, f),
        FloatOp::Min | FloatOp::Pmin => fp.min(n, m, f),
        FloatOp::Recps => fp.recps(n as u32, m as u32) as u64,
        FloatOp::Rsqrts => fp.rsqrts(n as u32, m as u32) as u64,
    }
}

fn long_lane(op: LongOp, size: u8, unsigned: bool, d: u64, a: u64, b: u64, qc: &mut bool) -> u64 {
    let ws = size + 1;
    let (x, y) = (value(a, size, unsigned), value(b, size, unsigned));
    let doubled = |qc: &mut bool| {
        let p = sext(trunc(x * y, ws), ws) as i128;
        sext(sat(2 * p, ws, false, qc), ws) as i128
    };
    match op {
        LongOp::Addl => trunc(x + y, ws),
        LongOp::Addw => trunc(a as i128 + y, ws),
        LongOp::Subl => trunc(x - y, ws),
        LongOp::Subw => trunc(a as i128 - y, ws),
        LongOp::Abal => trunc(d as i128 + (x - y).abs(), ws),
        LongOp::Abdl => trunc((x - y).abs(), ws),
        LongOp::Mlal => trunc(d as i128 + x * y, ws),
        LongOp::Mlsl => trunc(d as i128 - x * y, ws),
        LongOp::Mull => trunc(x * y, ws),
        LongOp::Qdmlal => {
            let p = doubled(qc);
            sat(sext(d, ws) as i128 + p, ws, false, qc)
        }
        LongOp::Qdmlsl => {
            let p = doubled(qc);
            sat(sext(d, ws) as i128 - p, ws, false, qc)
        }
        LongOp::Qdmull => trunc(doubled(qc), ws),
        LongOp::Pmull => poly_mul(a, b, 8) & 0xffff,
    }
}

fn shift_lane(op: ShiftOp, size: u8, unsigned: bool, d: u64, x: u64, shift: u8, qc: &mut bool) -> u64 {
    let v = value(x, size, unsigned);
    let s = shift as i32;
    let e = bits(size);
    let ones = mask(size);
    match op {
        ShiftOp::Shr => trunc(shift_plain(v, -s, size, unsigned), size),
        ShiftOp::Sra => d.wrapping_add(trunc(shift_plain(v, -s, size, unsigned), size)) & ones,
        ShiftOp::Rshr => trunc(shift_round(v, -s, size), size),
        ShiftOp::Rsra => d.wrapping_add(trunc(shift_round(v, -s, size), size)) & ones,
        ShiftOp::Sri => {
            if shift as u32 >= e {
                d
            } else {
                (d & !(ones >> s)) | (x >> s)
            }
        }
        ShiftOp::Shl => (x << s) & ones,
        ShiftOp::Sli => (d & ((1u64 << s) - 1)) | ((x << s) & ones),
        ShiftOp::Qshlu => {
            if sext(x, size) < 0 {
                *qc = true;
                0
            } else {
                shift_sat(x as i128, s, size, true, false, qc)
            }
        }
        ShiftOp::Qshl => shift_sat(v, s, size, unsigned, false, qc),
    }
}

fn narrow_lane(op: NarrowOp, round: bool, size: u8, x: u64, shift: u8, qc: &mut bool) -> u64 {
    let mut v = value(x, size + 1, !op.signed_input());
    if shift > 0 {
        v = if round { (v + (1i128 << (shift - 1))) >> shift } else { v >> shift };
    }
    match op {
        NarrowOp::Plain => trunc(v, size),
        NarrowOp::SignedSat => sat(v, size, false, qc),
        NarrowOp::UnsignedSat | NarrowOp::SignedToUnsigned => sat(v, size, true, qc),
    }
}

impl Interp {
    fn vec(&self, r: u8, q: bool) -> Vec2 {
        let r = r as usize;
        [self.st.d[r], if q { self.st.d[r + 1] } else { 0 }]
    }

    fn set_vec(&mut self, r: u8, q: bool, v: Vec2) {
        let r = r as usize;
        self.st.d[r] = v[0];
        if q {
            self.st.d[r + 1] = v[1];
        }
    }

    fn scalar(&self, dm: u8, size: u8, index: u8) -> u64 {
        get(&[self.st.d[dm as usize], 0], size, index as usize)
    }

    pub(crate) fn exec_neon(&mut self, op: NeonOp) -> Flow {
        let mut qc = false;
        let mut fp = Fp::standard();
        match op {
            NeonOp::Elements { load, size, regs, interleave, spacing, vd, rn, rm } => {
                return self.neon_elements(load, size, regs, interleave, spacing, vd, rn, rm)
            }
            NeonOp::AllLanes { size, count, step, wide, vd, rn, rm } => return self.neon_all_lanes(size, count, step, wide, vd, rn, rm),
            NeonOp::Lane { load, size, count, step, index, vd, rn, rm } => return self.neon_lane(load, size, count, step, index, vd, rn, rm),
            NeonOp::Int { op, size, unsigned, q, vd, vn, vm } => {
                let (d, n, m) = (self.vec(vd, q), self.vec(vn, q), self.vec(vm, q));
                let c = count(size, q);
                let mut r = [0; 2];
                if op.pairwise() {
                    let half = c / 2;
                    for i in 0..c {
                        let (src, j) = if i < half { (&n, 2 * i) } else { (&m, 2 * (i - half)) };
                        let x = int_lane(op, size, unsigned, 0, get(src, size, j), get(src, size, j + 1), &mut qc);
                        put(&mut r, size, i, x);
                    }
                } else {
                    for i in 0..c {
                        let x = int_lane(op, size, unsigned, get(&d, size, i), get(&n, size, i), get(&m, size, i), &mut qc);
                        put(&mut r, size, i, x);
                    }
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::Logic { op, q, vd, vn, vm } => {
                let (d, n, m) = (self.vec(vd, q), self.vec(vn, q), self.vec(vm, q));
                let mut r = [0; 2];
                for i in 0..2 {
                    let (d, n, m) = (d[i], n[i], m[i]);
                    r[i] = match op {
                        LogicOp::And => n & m,
                        LogicOp::Bic => n & !m,
                        LogicOp::Orr => n | m,
                        LogicOp::Orn => n | !m,
                        LogicOp::Eor => n ^ m,
                        LogicOp::Bsl => (n & d) | (m & !d),
                        LogicOp::Bit => (n & m) | (d & !m),
                        LogicOp::Bif => (d & m) | (n & !m),
                    };
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::Float { op, q, vd, vn, vm } => {
                let (d, n, m) = (self.vec(vd, q), self.vec(vn, q), self.vec(vm, q));
                let c = count(2, q);
                let mut r = [0; 2];
                for i in 0..c {
                    let x = if op.pairwise() {
                        let src = if i == 0 { &n } else { &m };
                        float_lane(&mut fp, op, 0, get(src, 2, 0), get(src, 2, 1))
                    } else {
                        float_lane(&mut fp, op, get(&d, 2, i), get(&n, 2, i), get(&m, 2, i))
                    };
                    put(&mut r, 2, i, x);
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::Long { op, size, unsigned, vd, vn, vm } => {
                let ws = size + 1;
                let wide = op.wide_first();
                let (d, n, m) = (self.vec(vd, true), self.vec(vn, wide), self.vec(vm, false));
                let mut r = [0; 2];
                for i in 0..count(size, false) {
                    let a = get(&n, if wide { ws } else { size }, i);
                    let x = long_lane(op, size, unsigned, get(&d, ws, i), a, get(&m, size, i), &mut qc);
                    put(&mut r, ws, i, x);
                }
                self.set_vec(vd, true, r);
            }
            NeonOp::NarrowHigh { sub, round, size, vd, vn, vm } => {
                let ws = size + 1;
                let (n, m) = (self.vec(vn, true), self.vec(vm, true));
                let mut r = [0; 2];
                let e = bits(size);
                for i in 0..count(size, false) {
                    let (a, b) = (get(&n, ws, i), get(&m, ws, i));
                    let mut v = if sub { a.wrapping_sub(b) } else { a.wrapping_add(b) };
                    if round {
                        v = v.wrapping_add(1 << (e - 1));
                    }
                    put(&mut r, size, i, (v & mask(ws)) >> e);
                }
                self.set_vec(vd, false, r);
            }
            NeonOp::ByScalar { op, size, q, vd, vn, dm, index } => {
                let s = self.scalar(dm, size, index);
                let (d, n) = (self.vec(vd, q), self.vec(vn, q));
                let ones = mask(size);
                let mut r = [0; 2];
                for i in 0..count(size, q) {
                    let (dl, x) = (get(&d, size, i), get(&n, size, i));
                    let v = match op {
                        ScalarOp::Mla => dl.wrapping_add(x.wrapping_mul(s)) & ones,
                        ScalarOp::Mls => dl.wrapping_sub(x.wrapping_mul(s)) & ones,
                        ScalarOp::Mul => x.wrapping_mul(s) & ones,
                        ScalarOp::Mulf => fp.mul(s, x, &F32),
                        ScalarOp::Mlaf => {
                            let p = fp.mul(s, x, &F32);
                            fp.add(p, dl, &F32)
                        }
                        ScalarOp::Mlsf => {
                            let p = fp.mul(s, x, &F32);
                            fp.sub(dl, p, &F32)
                        }
                        ScalarOp::Qdmulh => doubling_high(s, x, size, false, &mut qc),
                        ScalarOp::Qrdmulh => doubling_high(s, x, size, true, &mut qc),
                    };
                    put(&mut r, size, i, v);
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::LongByScalar { op, size, unsigned, vd, vn, dm, index } => {
                let ws = size + 1;
                let s = self.scalar(dm, size, index);
                let (d, n) = (self.vec(vd, true), self.vec(vn, false));
                let mut r = [0; 2];
                for i in 0..count(size, false) {
                    let x = long_lane(op, size, unsigned, get(&d, ws, i), get(&n, size, i), s, &mut qc);
                    put(&mut r, ws, i, x);
                }
                self.set_vec(vd, true, r);
            }
            NeonOp::Shift { op, size, unsigned, q, vd, vm, shift } => {
                let (d, m) = (self.vec(vd, q), self.vec(vm, q));
                let mut r = [0; 2];
                for i in 0..count(size, q) {
                    let x = shift_lane(op, size, unsigned, get(&d, size, i), get(&m, size, i), shift, &mut qc);
                    put(&mut r, size, i, x);
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::Narrow { op, round, size, vd, vm, shift } => {
                let m = self.vec(vm, true);
                let mut r = [0; 2];
                for i in 0..count(size, false) {
                    let x = narrow_lane(op, round, size, get(&m, size + 1, i), shift, &mut qc);
                    put(&mut r, size, i, x);
                }
                self.set_vec(vd, false, r);
            }
            NeonOp::Widen { size, unsigned, vd, vm, shift } => {
                let m = self.vec(vm, false);
                let mut r = [0; 2];
                for i in 0..count(size, false) {
                    let v = value(get(&m, size, i), size, unsigned);
                    put(&mut r, size + 1, i, trunc(v << shift, size + 1));
                }
                self.set_vec(vd, true, r);
            }
            NeonOp::Fixed { to_fixed, unsigned, q, vd, vm, frac } => {
                let m = self.vec(vm, q);
                let mut r = [0; 2];
                let frac = frac as i32;
                for i in 0..count(2, q) {
                    let x = get(&m, 2, i);
                    let v = match (to_fixed, unsigned) {
                        (true, _) => to_int(&mut fp, x, &F32, Round::Zero, frac, !unsigned, 32),
                        (false, true) => fp.uint_to_float(x, -frac, &F32),
                        (false, false) => fp.int_to_float(x as u32 as i32 as i64, -frac, &F32),
                    };
                    put(&mut r, 2, i, v);
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::Imm { op, q, vd, imm } => {
                let d = self.vec(vd, q);
                let f = |x: u64| match op {
                    ImmOp::Mov => imm,
                    ImmOp::Orr => x | imm,
                    ImmOp::And => x & imm,
                };
                self.set_vec(vd, q, [f(d[0]), f(d[1])]);
            }
            NeonOp::Misc { op, size, q, vd, vm } => self.neon_misc(op, size, q, (vd, vm), &mut fp, &mut qc),
            NeonOp::Ext { q, vd, vn, vm, imm } => {
                let (n, m) = (self.vec(vn, q), self.vec(vm, q));
                let len = if q { 16 } else { 8 };
                let byte = |i: usize| {
                    let (src, j) = if i < len { (&n, i) } else { (&m, i - len) };
                    get(src, 0, j)
                };
                let mut r = [0; 2];
                for i in 0..len {
                    put(&mut r, 0, i, byte(i + imm as usize));
                }
                self.set_vec(vd, q, r);
            }
            NeonOp::Table { extend, len, vd, vn, vm } => {
                let regs = len as usize + 1;
                let m = self.st.d[vm as usize];
                let d = self.st.d[vd as usize];
                let mut r = 0u64;
                for i in 0..8 {
                    let idx = ((m >> (i * 8)) & 0xff) as usize;
                    let b = if idx < regs * 8 {
                        (self.st.d[vn as usize + idx / 8] >> ((idx % 8) * 8)) & 0xff
                    } else if extend {
                        (d >> (i * 8)) & 0xff
                    } else {
                        0
                    };
                    r |= b << (i * 8);
                }
                self.st.d[vd as usize] = r;
            }
            NeonOp::DupScalar { size, q, vd, dm, index } => {
                let x = self.scalar(dm, size, index);
                self.neon_dup(size, q, vd, x);
            }
            NeonOp::DupCore { size, q, vd, rt } => {
                let x = self.rv(rt) as u64 & mask(size);
                self.neon_dup(size, q, vd, x);
            }
        }
        if qc {
            self.st.fpscr |= QC;
        }
        self.st.fpscr |= fp.flags;
        Flow::Next
    }

    fn neon_dup(&mut self, size: u8, q: bool, vd: u8, x: u64) {
        let mut v = [0u64; 2];
        for i in 0..count(size, false) {
            put(&mut v, size, i, x);
        }
        self.set_vec(vd, q, [v[0], v[0]]);
    }
}

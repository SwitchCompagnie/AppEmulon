use super::asm::*;
use super::context::MODE_EXACT;
use super::state::FpMode;
use super::vec::bytes;
use super::{Emitter, STATE, WORK};
use crate::arm::ir::neon::{FloatOp, IntOp, LongOp, MiscOp, NarrowOp, NeonOp, ScalarOp, ShiftOp};
use crate::jit::layout::*;

const V0: Vr = Vr(0);
const V1: Vr = Vr(1);
const V2: Vr = Vr(2);
const V3: Vr = Vr(3);

const ADD_HIGH: u32 = 4;
const SUB_HIGH: u32 = 6;
const SHIFT_LONG: u32 = 20;
const FROM_FIXED: u32 = 28;
const TO_FIXED: u32 = 31;
const TWO: u64 = 0x4000_0000_4000_0000;
const THREE: u64 = 0x4040_0000_4040_0000;
const HALF: u64 = 0x3f00_0000_3f00_0000;

struct Three {
    op: Same,
    accumulate: bool,
    swap: bool,
}

fn three(op: IntOp, unsigned: bool, size: u8, q: bool) -> Option<Three> {
    let (op, sizes) = match op {
        IntOp::Hadd => (Same::int(unsigned, 0), 0..=2),
        IntOp::Qadd => (Same::int(unsigned, 1), 0..=3),
        IntOp::Rhadd => (Same::int(unsigned, 2), 0..=2),
        IntOp::Hsub => (Same::int(unsigned, 4), 0..=2),
        IntOp::Qsub => (Same::int(unsigned, 5), 0..=3),
        IntOp::Shl => return shift_by_register(8, unsigned),
        IntOp::Qshl => return shift_by_register(9, unsigned),
        IntOp::Rshl => return shift_by_register(10, unsigned),
        IntOp::Qrshl => return shift_by_register(11, unsigned),
        IntOp::Abd => (Same::int(unsigned, 14), 0..=2),
        IntOp::Aba => return (size < 3).then_some(Three { op: Same::int(unsigned, 15), accumulate: true, swap: false }),
        IntOp::Mla => return (size < 3).then_some(Three { op: Same::MLA, accumulate: true, swap: false }),
        IntOp::Mls => return (size < 3).then_some(Three { op: Same::MLS, accumulate: true, swap: false }),
        IntOp::Mul => (Same::MUL, 0..=2),
        IntOp::Pmul => (Same::PMUL, 0..=0),
        IntOp::Pmax if !q => (Same::int(unsigned, 20), 0..=2),
        IntOp::Pmin if !q => (Same::int(unsigned, 21), 0..=2),
        IntOp::Padd if !q => (Same::ADDP, 0..=2),
        IntOp::Qdmulh => (Same::int(false, 22), 1..=2),
        IntOp::Qrdmulh => (Same::int(true, 22), 1..=2),
        _ => return None,
    };
    sizes.contains(&size).then_some(Three { op, accumulate: false, swap: false })
}

fn shift_by_register(code: u32, unsigned: bool) -> Option<Three> {
    Some(Three { op: Same::int(unsigned, code), accumulate: false, swap: true })
}

struct Long {
    unsigned: bool,
    code: u32,
    accumulate: bool,
}

fn long(op: LongOp, unsigned: bool, size: u8) -> Option<Long> {
    let (code, accumulate) = match op {
        LongOp::Addl => (0, false),
        LongOp::Addw => (1, false),
        LongOp::Subl => (2, false),
        LongOp::Subw => (3, false),
        LongOp::Abal => (5, true),
        LongOp::Abdl => (7, false),
        LongOp::Mlal => (8, true),
        LongOp::Mlsl => (10, true),
        LongOp::Mull => (12, false),
        LongOp::Qdmlal => (9, true),
        LongOp::Qdmlsl => (11, true),
        LongOp::Qdmull => (13, false),
        LongOp::Pmull => (14, false),
    };
    let (unsigned, valid) = match op {
        LongOp::Qdmlal | LongOp::Qdmlsl | LongOp::Qdmull => (false, !unsigned && matches!(size, 1 | 2)),
        LongOp::Pmull => (false, size == 0),
        _ => (unsigned, size < 3),
    };
    valid.then_some(Long { unsigned, code, accumulate })
}

enum ByAmount {
    Right { unsigned: bool, code: u32, accumulate: bool },
    Left { unsigned: bool, code: u32, accumulate: bool },
}

fn shift(op: ShiftOp, unsigned: bool) -> ByAmount {
    match op {
        ShiftOp::Shr => ByAmount::Right { unsigned, code: 0, accumulate: false },
        ShiftOp::Sra => ByAmount::Right { unsigned, code: 2, accumulate: true },
        ShiftOp::Rshr => ByAmount::Right { unsigned, code: 4, accumulate: false },
        ShiftOp::Rsra => ByAmount::Right { unsigned, code: 6, accumulate: true },
        ShiftOp::Sri => ByAmount::Right { unsigned: true, code: 8, accumulate: true },
        ShiftOp::Shl => ByAmount::Left { unsigned: false, code: 10, accumulate: false },
        ShiftOp::Sli => ByAmount::Left { unsigned: true, code: 10, accumulate: true },
        ShiftOp::Qshlu => ByAmount::Left { unsigned: true, code: 12, accumulate: false },
        ShiftOp::Qshl => ByAmount::Left { unsigned, code: 14, accumulate: false },
    }
}

fn narrow(op: NarrowOp, round: bool) -> (Misc, bool, u32) {
    let (plain, unsigned, code) = match op {
        NarrowOp::Plain => (Misc::XTN, false, 16),
        NarrowOp::SignedSat => (Misc::narrow_sat(false), false, 18),
        NarrowOp::UnsignedSat => (Misc::narrow_sat(true), true, 18),
        NarrowOp::SignedToUnsigned => (Misc::SQXTUN, true, 16),
    };
    (plain, unsigned, code + round as u32)
}

fn single(op: MiscOp, size: u8) -> Option<Misc> {
    let (op, valid) = match op {
        MiscOp::Rev64 => (Misc::REV64, size < 3),
        MiscOp::Rev32 => (Misc::REV32, size < 2),
        MiscOp::Rev16 => (Misc::REV16, size == 0),
        MiscOp::PaddlS => (Misc::pair_long(false, false), size < 3),
        MiscOp::PaddlU => (Misc::pair_long(true, false), size < 3),
        MiscOp::PadalS => (Misc::pair_long(false, true), size < 3),
        MiscOp::PadalU => (Misc::pair_long(true, true), size < 3),
        MiscOp::Cls => (Misc::CLS, size < 3),
        MiscOp::Clz => (Misc::CLZ, size < 3),
        MiscOp::Cnt => (Misc::CNT, size == 0),
        MiscOp::Qabs => (Misc::SQABS, size < 3),
        MiscOp::Qneg => (Misc::SQNEG, size < 3),
        MiscOp::Cgt0 => (Misc::CMGT0, size < 3),
        MiscOp::Cge0 => (Misc::CMGE0, size < 3),
        MiscOp::Ceq0 => (Misc::CMEQ0, size < 3),
        MiscOp::Cle0 => (Misc::CMLE0, size < 3),
        MiscOp::Clt0 => (Misc::CMLT0, size < 3),
        MiscOp::Abs => (Misc::ABS, size < 3),
        MiscOp::Neg => (Misc::NEG, size < 3),
        MiscOp::Cgt0f => (Misc::FCMGT0, size == 2),
        MiscOp::Cge0f => (Misc::FCMGE0, size == 2),
        MiscOp::Ceq0f => (Misc::FCMEQ0, size == 2),
        MiscOp::Cle0f => (Misc::FCMLE0, size == 2),
        MiscOp::Clt0f => (Misc::FCMLT0, size == 2),
        MiscOp::Recpe => (Misc::URECPE, size == 2),
        MiscOp::Rsqrte => (Misc::URSQRTE, size == 2),
        MiscOp::Recpef => (Misc::FRECPE, size == 2),
        MiscOp::Rsqrtef => (Misc::FRSQRTE, size == 2),
        _ => return None,
    };
    valid.then_some(op)
}

fn float_misc(op: MiscOp) -> bool {
    matches!(op, MiscOp::Cgt0f | MiscOp::Cge0f | MiscOp::Ceq0f | MiscOp::Cle0f | MiscOp::Clt0f | MiscOp::Recpef | MiscOp::Rsqrtef)
}

pub fn takes(op: &NeonOp) -> bool {
    match *op {
        NeonOp::Int { op, size, unsigned, q, .. } => three(op, unsigned, size, q).is_some(),
        NeonOp::Float { op, q, .. } => match op {
            FloatOp::Abd | FloatOp::Recps | FloatOp::Rsqrts => true,
            FloatOp::Pmax | FloatOp::Pmin => !q,
            _ => false,
        },
        NeonOp::Long { op, size, unsigned, .. } => long(op, unsigned, size).is_some(),
        NeonOp::LongByScalar { op, size, unsigned, index, .. } => {
            matches!(size, 1 | 2) && (index as u32) << size < 8 && !op.wide_first() && long(op, unsigned, size).is_some()
        }
        NeonOp::NarrowHigh { size, .. } => size < 3,
        NeonOp::ByScalar { op, size, index, .. } => matches!(op, ScalarOp::Qdmulh | ScalarOp::Qrdmulh) && matches!(size, 1 | 2) && (index as u32) << size < 8,
        NeonOp::Shift { op, size, shift: n, unsigned, .. } => {
            let e = 8u8 << size;
            match shift(op, unsigned) {
                ByAmount::Right { .. } => n >= 1 && n <= e,
                ByAmount::Left { .. } => n < e,
            }
        }
        NeonOp::Narrow { size, shift, .. } => size < 3 && shift <= 8 << size,
        NeonOp::Widen { size, shift, .. } => size < 3 && shift <= 8 << size,
        NeonOp::Fixed { frac, .. } => (1..=32).contains(&frac),
        NeonOp::Misc { op: MiscOp::Swp, .. } => true,
        NeonOp::Misc { op: MiscOp::Uzp | MiscOp::Zip, size, vd, vm, .. } => size < 3 && vd != vm,
        NeonOp::Misc { op, size, .. } => single(op, size).is_some(),
        NeonOp::Ext { q, imm, .. } => (imm as u16) < bytes(q),
        NeonOp::Table { len, vn, .. } => vn + len < 32,
        NeonOp::Elements { .. } | NeonOp::AllLanes { .. } | NeonOp::Lane { .. } => super::lanes::takes(op),
        _ => false,
    }
}

fn at(r: u8) -> u16 {
    r as u16 * 8
}

impl Emitter<'_> {
    fn target(&mut self, accumulate: bool, d: u8, len: u16) -> Vr {
        if accumulate {
            let old = self.fget(at(d), len);
            self.copy(old)
        } else {
            self.now.cache.fresh()
        }
    }

    fn step_estimate(&mut self, op: FloatOp, q: bool, d: u8, n: u8, m: u8) {
        let (len, arr) = (bytes(q), Arr { q, size: 2 });
        self.guard(MODE_EXACT);
        let slow = self.slow();
        self.fp_mode(FpMode::Neon);
        let (x, y) = (self.fget(at(n), len), self.fget(at(m), len));
        self.a.misc(Misc::FABS, arr, V0, x);
        self.a.misc(Misc::FABS, arr, V1, y);
        self.a.same(Same::UMAX, arr, V0, V0, V1);
        self.a.same(Same::UMAXP, arr, V0, V0, V0);
        if q {
            self.a.same(Same::UMAXP, arr, V0, V0, V0);
        }
        self.a.fmov_to_core(W::W, WORK, V0);
        self.a.shift_i(Shift::Lsr, W::W, WORK, WORK, 23);
        self.a.eor_i(W::W, WORK, WORK, 0xff);
        self.a.cb(false, W::W, WORK, slow);
        self.a.same(Same::FMUL, arr, V0, x, y);
        let r = self.now.cache.fresh();
        if op == FloatOp::Recps {
            self.constant(V1, TWO);
            self.a.same(Same::FSUB, arr, r, V1, V0);
        } else {
            self.constant(V1, THREE);
            self.a.same(Same::FSUB, arr, V0, V1, V0);
            self.constant(V1, HALF);
            self.a.same(Same::FMUL, arr, r, V0, V1);
        }
        self.fput(at(d), len, r);
    }

    fn shift_immediate(&mut self, op: ShiftOp, arr: Arr, unsigned: bool, d: u8, m: u8, amount: u8) {
        let len = bytes(arr.q);
        let x = self.fget(at(m), len);
        let r = match shift(op, unsigned) {
            ByAmount::Right { unsigned, code, accumulate } => {
                let r = self.target(accumulate, d, len);
                self.a.shift_right(unsigned, code, arr, r, x, amount);
                r
            }
            ByAmount::Left { unsigned, code, accumulate } => {
                let r = self.target(accumulate, d, len);
                self.a.shift_left(unsigned, code, arr, r, x, amount);
                r
            }
        };
        self.fput(at(d), len, r);
    }

    fn table(&mut self, extend: bool, len: u8, d: u8, n: u8, m: u8) {
        let regs = len as u32 + 1;
        self.a.add_i(W::X, WORK, STATE, OFF_D as u32 + at(n) as u32);
        match regs {
            1 => self.a.v_mem(8, true, V0, WORK, 0),
            2 => self.a.v_mem(16, true, V0, WORK, 0),
            3 => {
                self.a.v_mem(16, true, V0, WORK, 0);
                self.a.v_mem(8, true, V1, WORK, 16);
            }
            _ => self.a.v_pair(16, true, V0, V1, WORK, 0),
        }
        let mut index = self.fget(at(m), 8);
        let r = self.target(extend, d, 8);
        if extend && regs % 2 == 1 {
            let arr = Arr { q: false, size: 0 };
            self.constant(V2, (regs as u64 * 8 - 1) * 0x0101_0101_0101_0101);
            self.a.same(Same::int(true, 6), arr, V3, index, V2);
            self.a.same(Same::ORR, arr, V3, V3, index);
            index = V3;
        }
        self.a.table(extend, regs.div_ceil(2) as u8, r, V0, index);
        self.fput(at(d), 8, r);
    }

    fn rearrange(&mut self, op: MiscOp, size: u8, q: bool, d: u8, m: u8) {
        let len = bytes(q);
        let (x, y) = (self.fget(at(d), len), self.fget(at(m), len));
        let (first, second) = match op {
            MiscOp::Uzp => (Perm::Uzp1, Perm::Uzp2),
            MiscOp::Zip => (Perm::Zip1, Perm::Zip2),
            _ => {
                self.fput(at(d), len, y);
                self.fput(at(m), len, x);
                return;
            }
        };
        let (a, b) = (self.now.cache.fresh(), self.now.cache.fresh());
        self.a.permute(first, Arr { q, size }, a, x, y);
        self.a.permute(second, Arr { q, size }, b, x, y);
        self.fput(at(d), len, a);
        self.fput(at(m), len, b);
    }

    fn lengthen(&mut self, l: Long, size: u8, wide: bool, d: u8, n: u8, y: Vr) {
        let x = self.fget(at(n), bytes(wide));
        let r = self.target(l.accumulate, d, 16);
        self.a.long(l.unsigned, l.code, size, r, x, y);
        self.fput(at(d), 16, r);
    }

    pub(super) fn neon(&mut self, op: &NeonOp) {
        match *op {
            NeonOp::Int { op, size, unsigned, q, vd, vn, vm } => {
                let t = three(op, unsigned, size, q).expect("a native operation");
                let len = bytes(q);
                let (x, y) = (self.fget(at(vn), len), self.fget(at(vm), len));
                let r = self.target(t.accumulate, vd, len);
                let (x, y) = if t.swap { (y, x) } else { (x, y) };
                self.a.same(t.op, Arr { q, size }, r, x, y);
                self.fput(at(vd), len, r);
            }
            NeonOp::Float { op, q, vd, vn, vm } => {
                let same = match op {
                    FloatOp::Abd => Same::FABD,
                    FloatOp::Pmax => Same::FMAXP,
                    FloatOp::Pmin => Same::FMINP,
                    _ => return self.step_estimate(op, q, vd, vn, vm),
                };
                self.fp_mode(FpMode::Neon);
                let (x, y) = (self.fget(at(vn), bytes(q)), self.fget(at(vm), bytes(q)));
                let r = self.now.cache.fresh();
                self.a.same(same, Arr { q, size: 2 }, r, x, y);
                self.fput(at(vd), bytes(q), r);
            }
            NeonOp::Long { op, size, unsigned, vd, vn, vm } => {
                let l = long(op, unsigned, size).expect("a native operation");
                let y = self.fget(at(vm), 8);
                self.lengthen(l, size, op.wide_first(), vd, vn, y);
            }
            NeonOp::LongByScalar { op, size, unsigned, vd, vn, dm, index } => {
                let l = long(op, unsigned, size).expect("a native operation");
                self.lanes(Arr { q: false, size }, V1, at(dm) + ((index as u16) << size));
                self.lengthen(l, size, false, vd, vn, V1);
            }
            NeonOp::ByScalar { op, size, q, vd, vn, dm, index } => {
                let (len, arr) = (bytes(q), Arr { q, size });
                self.lanes(arr, V1, at(dm) + ((index as u16) << size));
                let x = self.fget(at(vn), len);
                let r = self.now.cache.fresh();
                self.a.same(Same::int(op == ScalarOp::Qrdmulh, 22), arr, r, x, V1);
                self.fput(at(vd), len, r);
            }
            NeonOp::NarrowHigh { sub, round, size, vd, vn, vm } => {
                let (x, y) = (self.fget(at(vn), 16), self.fget(at(vm), 16));
                let r = self.now.cache.fresh();
                self.a.long(round, if sub { SUB_HIGH } else { ADD_HIGH }, size, r, x, y);
                self.fput(at(vd), 8, r);
            }
            NeonOp::Shift { op, size, unsigned, q, vd, vm, shift } => self.shift_immediate(op, Arr { q, size }, unsigned, vd, vm, shift),
            NeonOp::Narrow { op, round, size, vd, vm, shift } => {
                let arr = Arr { q: false, size };
                let (plain, unsigned, code) = narrow(op, round);
                let x = self.fget(at(vm), 16);
                let r = self.now.cache.fresh();
                if shift == 0 {
                    self.a.misc(plain, arr, r, x);
                } else {
                    self.a.shift_right(unsigned, code, arr, r, x, shift);
                }
                self.fput(at(vd), 8, r);
            }
            NeonOp::Widen { size, unsigned, vd, vm, shift } => {
                let arr = Arr { q: false, size };
                let x = self.fget(at(vm), 8);
                let r = self.now.cache.fresh();
                if shift == 8 << size {
                    self.a.misc(Misc::SHLL, arr, r, x);
                } else {
                    self.a.shift_left(unsigned, SHIFT_LONG, arr, r, x, shift);
                }
                self.fput(at(vd), 16, r);
            }
            NeonOp::Fixed { to_fixed, unsigned, q, vd, vm, frac } => {
                self.fp_mode(FpMode::Neon);
                let x = self.fget(at(vm), bytes(q));
                let r = self.now.cache.fresh();
                self.a.shift_right(unsigned, if to_fixed { TO_FIXED } else { FROM_FIXED }, Arr { q, size: 2 }, r, x, frac);
                self.fput(at(vd), bytes(q), r);
            }
            NeonOp::Misc { op: op @ (MiscOp::Swp | MiscOp::Uzp | MiscOp::Zip), size, q, vd, vm } => self.rearrange(op, size, q, vd, vm),
            NeonOp::Misc { op, size, q, vd, vm } => {
                let misc = single(op, size).expect("a native operation");
                if float_misc(op) {
                    self.fp_mode(FpMode::Neon);
                }
                let x = self.fget(at(vm), bytes(q));
                let r = self.target(matches!(op, MiscOp::PadalS | MiscOp::PadalU), vd, bytes(q));
                self.a.misc(misc, Arr { q, size }, r, x);
                self.fput(at(vd), bytes(q), r);
            }
            NeonOp::Ext { q, vd, vn, vm, imm } => {
                let (x, y) = (self.fget(at(vn), bytes(q)), self.fget(at(vm), bytes(q)));
                let r = self.now.cache.fresh();
                self.a.ext(q, r, x, y, imm);
                self.fput(at(vd), bytes(q), r);
            }
            NeonOp::Table { extend, len, vd, vn, vm } => self.table(extend, len, vd, vn, vm),
            NeonOp::Elements { .. } | NeonOp::AllLanes { .. } | NeonOp::Lane { .. } => self.structure(op),
            _ => unreachable!("no native form of {op:?}"),
        }
    }
}

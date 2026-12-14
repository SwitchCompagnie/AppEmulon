use crate::arm::ir::neon::{FloatOp, ImmOp, IntOp, LogicOp, LongOp, MiscOp, NarrowOp, ScalarOp, ShiftOp};
use crate::arm::ir::{NeonOp, Op};

fn bit(w: u32, n: u32) -> bool {
    (w >> n) & 1 != 0
}

fn field(w: u32, lo: u32, len: u32) -> u32 {
    (w >> lo) & ((1 << len) - 1)
}

struct Regs {
    q: bool,
    u: bool,
    size: u8,
    vd: u8,
    vn: u8,
    vm: u8,
}

impl Regs {
    fn new(w: u32) -> Regs {
        Regs {
            q: bit(w, 6),
            u: bit(w, 24),
            size: field(w, 20, 2) as u8,
            vd: (field(w, 12, 4) | field(w, 22, 1) << 4) as u8,
            vn: (field(w, 16, 4) | field(w, 7, 1) << 4) as u8,
            vm: (field(w, 0, 4) | field(w, 5, 1) << 4) as u8,
        }
    }

    fn odd(&self, regs: &[u8]) -> bool {
        self.q && regs.iter().any(|r| r & 1 != 0)
    }
}

fn neon(op: NeonOp) -> Op {
    Op::Neon(op)
}

pub fn decode_neon_data(w: u32) -> Op {
    let r = Regs::new(w);
    if !bit(w, 23) {
        return three_same(w, &r);
    }
    if bit(w, 4) {
        if w & 0x0038_0080 != 0 {
            return shift_imm(w, &r);
        }
        return one_reg_imm(w, &r);
    }
    if r.size != 3 {
        if !bit(w, 6) {
            return three_different(w, &r);
        }
        return by_scalar(w, &r);
    }
    if !r.u {
        return ext(w, &r);
    }
    if !bit(w, 11) {
        return two_misc(w, &r);
    }
    if !bit(w, 10) {
        let len = field(w, 8, 2) as u8;
        if r.vn as u32 + len as u32 + 1 > 32 {
            return Op::Undefined;
        }
        return neon(NeonOp::Table { extend: bit(w, 6), len, vd: r.vd, vn: r.vn, vm: r.vm });
    }
    if w & 0x380 != 0 || w & (7 << 16) == 0 || (r.q && r.vd & 1 != 0) {
        return Op::Undefined;
    }
    let (size, index) = if bit(w, 16) {
        (0, field(w, 17, 3))
    } else if bit(w, 17) {
        (1, field(w, 18, 2))
    } else {
        (2, field(w, 19, 1))
    };
    neon(NeonOp::DupScalar { size, q: r.q, vd: r.vd, dm: r.vm, index: index as u8 })
}

fn three_same(w: u32, r: &Regs) -> Op {
    let op = field(w, 7, 5) & 0x1e | field(w, 4, 1);
    let sizes: u8 = match op {
        1 | 3 | 5 | 8..=11 | 16 | 24 => 0xf,
        22 => 0x6,
        26..=31 => 0x5,
        _ => 0x7,
    };
    if sizes & (1 << r.size) == 0 || r.odd(&[r.vd, r.vn, r.vm]) {
        return Op::Undefined;
    }
    let (size, u, q) = (r.size, r.u, r.q);
    let int = |op: IntOp| {
        if op.pairwise() && q {
            return Op::Undefined;
        }
        neon(NeonOp::Int { op, size, unsigned: u, q, vd: r.vd, vn: r.vn, vm: r.vm })
    };
    let float = |op: FloatOp| {
        if op.pairwise() && q {
            return Op::Undefined;
        }
        neon(NeonOp::Float { op, q, vd: r.vd, vn: r.vn, vm: r.vm })
    };
    match op {
        0 => int(IntOp::Hadd),
        1 => int(IntOp::Qadd),
        2 => int(IntOp::Rhadd),
        3 => {
            let op = match (u as u8) << 2 | size {
                0 => LogicOp::And,
                1 => LogicOp::Bic,
                2 => LogicOp::Orr,
                3 => LogicOp::Orn,
                4 => LogicOp::Eor,
                5 => LogicOp::Bsl,
                6 => LogicOp::Bit,
                _ => LogicOp::Bif,
            };
            neon(NeonOp::Logic { op, q, vd: r.vd, vn: r.vn, vm: r.vm })
        }
        4 => int(IntOp::Hsub),
        5 => int(IntOp::Qsub),
        6 => int(IntOp::Cgt),
        7 => int(IntOp::Cge),
        8 => int(IntOp::Shl),
        9 => int(IntOp::Qshl),
        10 => int(IntOp::Rshl),
        11 => int(IntOp::Qrshl),
        12 => int(IntOp::Max),
        13 => int(IntOp::Min),
        14 => int(IntOp::Abd),
        15 => int(IntOp::Aba),
        16 if u => int(IntOp::Sub),
        16 => int(IntOp::Add),
        17 if u => int(IntOp::Ceq),
        17 => int(IntOp::Tst),
        18 if u => int(IntOp::Mls),
        18 => int(IntOp::Mla),
        19 if u && size == 0 => int(IntOp::Pmul),
        19 if u => Op::Undefined,
        19 => int(IntOp::Mul),
        20 => int(IntOp::Pmax),
        21 => int(IntOp::Pmin),
        22 if u => int(IntOp::Qrdmulh),
        22 => int(IntOp::Qdmulh),
        23 if !u => int(IntOp::Padd),
        26 => match (u as u8) << 2 | size {
            0 => float(FloatOp::Add),
            2 => float(FloatOp::Sub),
            4 => float(FloatOp::Padd),
            _ => float(FloatOp::Abd),
        },
        27 if u => float(FloatOp::Mul),
        27 if size == 0 => float(FloatOp::Mla),
        27 => float(FloatOp::Mls),
        28 if !u && size != 0 => Op::Undefined,
        28 if !u => float(FloatOp::Ceq),
        28 if size == 0 => float(FloatOp::Cge),
        28 => float(FloatOp::Cgt),
        29 if !u => Op::Undefined,
        29 if size == 0 => float(FloatOp::Acge),
        29 => float(FloatOp::Acgt),
        30 => float(match (u, size) {
            (false, 0) => FloatOp::Max,
            (false, _) => FloatOp::Min,
            (true, 0) => FloatOp::Pmax,
            (true, _) => FloatOp::Pmin,
        }),
        31 if u => Op::Undefined,
        31 if size == 0 => float(FloatOp::Recps),
        31 => float(FloatOp::Rsqrts),
        _ => Op::Undefined,
    }
}

fn shift_imm(w: u32, r: &Regs) -> Op {
    let op = field(w, 8, 4);
    let size: u8 = if bit(w, 7) {
        if op > 7 {
            return Op::Undefined;
        }
        3
    } else if bit(w, 21) {
        2
    } else if bit(w, 20) {
        1
    } else {
        0
    };
    let esize = 8u32 << size;
    let imm = field(w, 16, 6) & (esize - 1);
    let (u, q) = (r.u, r.q);
    if op < 8 {
        if r.odd(&[r.vd, r.vm]) || (!u && (op == 4 || op == 6)) {
            return Op::Undefined;
        }
        let (op, shift) = match op {
            0 => (ShiftOp::Shr, esize - imm),
            1 => (ShiftOp::Sra, esize - imm),
            2 => (ShiftOp::Rshr, esize - imm),
            3 => (ShiftOp::Rsra, esize - imm),
            4 => (ShiftOp::Sri, esize - imm),
            5 if u => (ShiftOp::Sli, imm),
            5 => (ShiftOp::Shl, imm),
            6 => (ShiftOp::Qshlu, imm),
            _ => (ShiftOp::Qshl, imm),
        };
        return neon(NeonOp::Shift { op, size, unsigned: u, q, vd: r.vd, vm: r.vm, shift: shift as u8 });
    }
    if op < 10 {
        if r.vm & 1 != 0 || size == 3 {
            return Op::Undefined;
        }
        let narrow = match (op, u) {
            (8, false) => NarrowOp::Plain,
            (8, true) => NarrowOp::SignedToUnsigned,
            (_, false) => NarrowOp::SignedSat,
            (_, true) => NarrowOp::UnsignedSat,
        };
        return neon(NeonOp::Narrow { op: narrow, round: q, size, vd: r.vd, vm: r.vm, shift: (esize - imm) as u8 });
    }
    if op == 10 {
        if q || r.vd & 1 != 0 || size == 3 {
            return Op::Undefined;
        }
        return neon(NeonOp::Widen { size, unsigned: u, vd: r.vd, vm: r.vm, shift: imm as u8 });
    }
    if op >= 14 {
        if !bit(w, 21) || r.odd(&[r.vd, r.vm]) {
            return Op::Undefined;
        }
        let frac = 32 - field(w, 16, 5);
        return neon(NeonOp::Fixed { to_fixed: op & 1 != 0, unsigned: u, q, vd: r.vd, vm: r.vm, frac: frac as u8 });
    }
    Op::Undefined
}

fn one_reg_imm(w: u32, r: &Regs) -> Op {
    if r.q && r.vd & 1 != 0 {
        return Op::Undefined;
    }
    let cmode = field(w, 8, 4);
    let imm8 = (r.u as u32) << 7 | field(w, 16, 3) << 4 | field(w, 0, 4);
    let invert = bit(w, 5);
    let mut imm = match cmode {
        0 | 1 => imm8,
        2 | 3 => imm8 << 8,
        4 | 5 => imm8 << 16,
        6 | 7 => imm8 << 24,
        8 | 9 => imm8 | imm8 << 16,
        10 | 11 => imm8 << 8 | imm8 << 24,
        12 => imm8 << 8 | 0xff,
        13 => imm8 << 16 | 0xffff,
        14 => imm8 * 0x0101_0101,
        _ => {
            if invert {
                return Op::Undefined;
            }
            (imm8 & 0x80) << 24 | (imm8 & 0x3f) << 19 | if imm8 & 0x40 != 0 { 0x1f << 25 } else { 1 << 30 }
        }
    };
    if invert && cmode != 14 {
        imm = !imm;
    }
    let wide = imm as u64 | (imm as u64) << 32;
    let (op, value) = if cmode & 1 != 0 && cmode < 12 {
        (if invert { ImmOp::And } else { ImmOp::Orr }, wide)
    } else if cmode == 14 && invert {
        let mask = (0..8).filter(|n| imm8 & (1 << n) != 0).fold(0u64, |m, n| m | 0xff << (n * 8));
        (ImmOp::Mov, mask)
    } else {
        (ImmOp::Mov, wide)
    };
    neon(NeonOp::Imm { op, q: r.q, vd: r.vd, imm: value })
}

fn three_different(w: u32, r: &Regs) -> Op {
    let op = field(w, 8, 4);
    let (src1_wide, src2_wide, undefreq) = match op {
        1 | 3 => (true, false, 0),
        4 | 6 => (true, true, 0),
        9 | 11 => (false, false, 9),
        13 => (false, false, 1),
        14 => (false, false, 0xa),
        15 => (false, false, 7),
        _ => (false, false, 0),
    };
    let (size, u) = (r.size, r.u);
    if undefreq & (1 << size) != 0 || (undefreq & 8 != 0 && u) {
        return Op::Undefined;
    }
    if (src1_wide && r.vn & 1 != 0) || (src2_wide && r.vm & 1 != 0) || (!src2_wide && r.vd & 1 != 0) {
        return Op::Undefined;
    }
    if op == 14 && size != 0 {
        return Op::Undefined;
    }
    if op == 4 || op == 6 {
        return neon(NeonOp::NarrowHigh { sub: op == 6, round: u, size, vd: r.vd, vn: r.vn, vm: r.vm });
    }
    let long = match op {
        0 => LongOp::Addl,
        1 => LongOp::Addw,
        2 => LongOp::Subl,
        3 => LongOp::Subw,
        5 => LongOp::Abal,
        7 => LongOp::Abdl,
        8 => LongOp::Mlal,
        9 => LongOp::Qdmlal,
        10 => LongOp::Mlsl,
        11 => LongOp::Qdmlsl,
        12 => LongOp::Mull,
        13 => LongOp::Qdmull,
        _ => LongOp::Pmull,
    };
    neon(NeonOp::Long { op: long, size, unsigned: u, vd: r.vd, vn: r.vn, vm: r.vm })
}

fn by_scalar(w: u32, r: &Regs) -> Op {
    let op = field(w, 8, 4);
    let (size, u) = (r.size, r.u);
    if size == 0 {
        return Op::Undefined;
    }
    let (dm, index) = if size == 1 { (r.vm & 7, (r.vm >> 4) << 1 | (r.vm >> 3) & 1) } else { (r.vm & 15, r.vm >> 4) };
    match op {
        0 | 1 | 4 | 5 | 8 | 9 | 12 | 13 => {
            if op & 1 != 0 && op < 12 && size == 1 {
                return Op::Undefined;
            }
            if u && (r.vd | r.vn) & 1 != 0 {
                return Op::Undefined;
            }
            let sop = match op {
                0 => ScalarOp::Mla,
                1 => ScalarOp::Mlaf,
                4 => ScalarOp::Mls,
                5 => ScalarOp::Mlsf,
                8 => ScalarOp::Mul,
                9 => ScalarOp::Mulf,
                12 => ScalarOp::Qdmulh,
                _ => ScalarOp::Qrdmulh,
            };
            neon(NeonOp::ByScalar { op: sop, size, q: u, vd: r.vd, vn: r.vn, dm, index })
        }
        2 | 3 | 6 | 7 | 10 | 11 => {
            if (op & 1 != 0 && u) || r.vd & 1 != 0 {
                return Op::Undefined;
            }
            let lop = match op {
                2 => LongOp::Mlal,
                3 => LongOp::Qdmlal,
                6 => LongOp::Mlsl,
                7 => LongOp::Qdmlsl,
                10 => LongOp::Mull,
                _ => LongOp::Qdmull,
            };
            neon(NeonOp::LongByScalar { op: lop, size, unsigned: u, vd: r.vd, vn: r.vn, dm, index })
        }
        _ => Op::Undefined,
    }
}

fn ext(w: u32, r: &Regs) -> Op {
    let imm = field(w, 8, 4) as u8;
    if (imm > 7 && !r.q) || r.odd(&[r.vd, r.vn, r.vm]) {
        return Op::Undefined;
    }
    neon(NeonOp::Ext { q: r.q, vd: r.vd, vn: r.vn, vm: r.vm, imm })
}

fn two_misc(w: u32, r: &Regs) -> Op {
    let op = field(w, 16, 2) << 4 | field(w, 7, 4);
    let size = field(w, 18, 2) as u8;
    let sizes: u8 = match op {
        0 | 4 | 5 | 8 | 9 | 12..=20 | 22 | 23 | 33..=38 => 0x7,
        1 => 0x3,
        2 | 6 | 7 | 10 | 11 | 32 => 0x1,
        21 | 24..=28 | 30 | 31 | 39..=43 | 45 | 47..=63 => 0x4,
        44 | 46 => 0x2,
        _ => 0,
    };
    if sizes & (1 << size) == 0 {
        return Op::Undefined;
    }
    let q = r.q;
    if op != 36 && op != 37 && r.odd(&[r.vd, r.vm]) {
        return Op::Undefined;
    }
    let misc = |op: MiscOp| neon(NeonOp::Misc { op, size, q, vd: r.vd, vm: r.vm });
    match op {
        0 => misc(MiscOp::Rev64),
        1 => misc(MiscOp::Rev32),
        2 => misc(MiscOp::Rev16),
        4 => misc(MiscOp::PaddlS),
        5 => misc(MiscOp::PaddlU),
        8 => misc(MiscOp::Cls),
        9 => misc(MiscOp::Clz),
        10 => misc(MiscOp::Cnt),
        11 => misc(MiscOp::Mvn),
        12 => misc(MiscOp::PadalS),
        13 => misc(MiscOp::PadalU),
        14 => misc(MiscOp::Qabs),
        15 => misc(MiscOp::Qneg),
        16 => misc(MiscOp::Cgt0),
        17 => misc(MiscOp::Cge0),
        18 => misc(MiscOp::Ceq0),
        19 => misc(MiscOp::Cle0),
        20 => misc(MiscOp::Clt0),
        22 => misc(MiscOp::Abs),
        23 => misc(MiscOp::Neg),
        24 => misc(MiscOp::Cgt0f),
        25 => misc(MiscOp::Cge0f),
        26 => misc(MiscOp::Ceq0f),
        27 => misc(MiscOp::Cle0f),
        28 => misc(MiscOp::Clt0f),
        30 => misc(MiscOp::Absf),
        31 => misc(MiscOp::Negf),
        32 => misc(MiscOp::Swp),
        33 => misc(MiscOp::Trn),
        34 | 35 if !q && size == 2 => Op::Undefined,
        34 => misc(MiscOp::Uzp),
        35 => misc(MiscOp::Zip),
        36 | 37 => {
            if r.vm & 1 != 0 {
                return Op::Undefined;
            }
            let narrow = match (op, q) {
                (36, false) => NarrowOp::Plain,
                (36, true) => NarrowOp::SignedToUnsigned,
                (_, false) => NarrowOp::SignedSat,
                (_, true) => NarrowOp::UnsignedSat,
            };
            neon(NeonOp::Narrow { op: narrow, round: false, size, vd: r.vd, vm: r.vm, shift: 0 })
        }
        38 => {
            if q || r.vd & 1 != 0 {
                return Op::Undefined;
            }
            neon(NeonOp::Widen { size, unsigned: true, vd: r.vd, vm: r.vm, shift: 8 << size })
        }
        56 => misc(MiscOp::Recpe),
        57 => misc(MiscOp::Rsqrte),
        58 => misc(MiscOp::Recpef),
        59 => misc(MiscOp::Rsqrtef),
        60 => misc(MiscOp::FromSigned),
        61 => misc(MiscOp::FromUnsigned),
        62 => misc(MiscOp::ToSigned),
        63 => misc(MiscOp::ToUnsigned),
        _ => Op::Undefined,
    }
}

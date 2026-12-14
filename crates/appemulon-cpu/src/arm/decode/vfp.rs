use super::DecodeCtx;
use crate::arm::ir::vfp::{FpSysReg, VfpArith, VfpUnary};
use crate::arm::ir::{NeonOp, Op, VfpOp, PC};

pub fn decode_vfp_neon(word: u32, _ctx: &DecodeCtx) -> Op {
    if word >> 28 == 0xf {
        if (word >> 25) & 7 == 1 {
            return super::neon::decode_neon_data(word);
        }
        if word & 0x0f10_0000 == 0x0400_0000 {
            return super::neon_ldst::decode_neon_load_store(word);
        }
        return Op::Undefined;
    }
    let double = word & 0x100 != 0;
    match (word >> 24) & 0xf {
        0xc | 0xd => extension_load_store(word, double),
        0xe if double => cp11(word),
        0xe => cp10(word),
        _ => Op::Undefined,
    }
}

fn bit(w: u32, n: u32) -> bool {
    (w >> n) & 1 != 0
}

fn field(w: u32, lo: u32, len: u32) -> u32 {
    (w >> lo) & ((1 << len) - 1)
}

fn sd(w: u32) -> u8 {
    (field(w, 12, 4) << 1 | field(w, 22, 1)) as u8
}

fn sn(w: u32) -> u8 {
    (field(w, 16, 4) << 1 | field(w, 7, 1)) as u8
}

fn sm(w: u32) -> u8 {
    (field(w, 0, 4) << 1 | field(w, 5, 1)) as u8
}

fn dd(w: u32) -> u8 {
    (field(w, 12, 4) | field(w, 22, 1) << 4) as u8
}

fn dn(w: u32) -> u8 {
    (field(w, 16, 4) | field(w, 7, 1) << 4) as u8
}

fn dm(w: u32) -> u8 {
    (field(w, 0, 4) | field(w, 5, 1) << 4) as u8
}

fn rt(w: u32) -> u8 {
    field(w, 12, 4) as u8
}

fn vfp(op: VfpOp) -> Op {
    Op::Vfp(op)
}

pub fn expand_imm(imm: u32, double: bool) -> u64 {
    let sign = imm & 0x80 != 0;
    let b6 = imm & 0x40 != 0;
    if double {
        let hi = if sign { 0x8000 } else { 0 } | if b6 { 0x3fc0 } else { 0x4000 } | (imm & 0x3f) as u64;
        hi << 48
    } else {
        let hi = if sign { 0x8000 } else { 0 } | if b6 { 0x3e00 } else { 0x4000 } | ((imm & 0x3f) << 3) as u64;
        hi << 16
    }
}

fn extension_load_store(w: u32, double: bool) -> Op {
    let rn = field(w, 16, 4) as u8;
    let load = bit(w, 20);
    let vd = if double { dd(w) } else { sd(w) };
    let imm8 = field(w, 0, 8);
    let (p, u, wb) = (bit(w, 24), bit(w, 23), bit(w, 21));
    if !p && !u {
        if w & 0x0060_00d0 != 0x0040_0010 {
            return Op::Undefined;
        }
        let (rt, rt2) = (rt(w), field(w, 16, 4) as u8);
        let sm = if double { dm(w) * 2 } else { sm(w) };
        return vfp(if bit(w, 20) { VfpOp::PairToCore { rt, rt2, sm } } else { VfpOp::PairFromCore { sm, rt, rt2 } });
    }
    if p && !wb {
        let offset = (imm8 << 2) as i32;
        return vfp(VfpOp::Transfer { load, double, vd, rn, offset: if u { offset } else { -offset } });
    }
    if p && u {
        return Op::Undefined;
    }
    let count = if double { imm8 >> 1 } else { imm8 };
    if count == 0 || vd as u32 + count > 32 || (double && count > 16) || (rn == PC && wb) {
        return Op::Undefined;
    }
    vfp(VfpOp::Multiple { load, double, vd, count: count as u8, rn, decrement: p, writeback: wb, words: imm8 as u8 })
}

fn arith(op: VfpArith, w: u32, double: bool) -> Op {
    if double {
        vfp(VfpOp::Arith { op, double, vd: dd(w), vn: dn(w), vm: dm(w) })
    } else {
        vfp(VfpOp::Arith { op, double, vd: sd(w), vn: sn(w), vm: sm(w) })
    }
}

fn arith_op(w: u32) -> Option<VfpArith> {
    Some(match w & 0x00b0_0040 {
        0x0000_0000 => VfpArith::Mla,
        0x0000_0040 => VfpArith::Mls,
        0x0010_0000 => VfpArith::Nmls,
        0x0010_0040 => VfpArith::Nmla,
        0x0020_0000 => VfpArith::Mul,
        0x0020_0040 => VfpArith::Nmul,
        0x0030_0000 => VfpArith::Add,
        0x0030_0040 => VfpArith::Sub,
        0x0080_0000 => VfpArith::Div,
        _ => return None,
    })
}

fn cp10(w: u32) -> Op {
    if bit(w, 4) {
        return transfer(w, false);
    }
    if let Some(op) = arith_op(w) {
        return arith(op, w, false);
    }
    data_extension(w, false)
}

fn cp11(w: u32) -> Op {
    if bit(w, 4) {
        return transfer(w, true);
    }
    if let Some(op) = arith_op(w) {
        return arith(op, w, true);
    }
    data_extension(w, true)
}

fn data_extension(w: u32, double: bool) -> Op {
    if w & 0x00b0_0000 != 0x00b0_0000 {
        return Op::Undefined;
    }
    let (vd, vm) = if double { (dd(w), dm(w)) } else { (sd(w), sm(w)) };
    if !bit(w, 6) {
        if w & 0xa0 != 0 {
            return Op::Undefined;
        }
        let imm = field(w, 16, 4) << 4 | field(w, 0, 4);
        return vfp(VfpOp::MovImm { double, vd, imm: expand_imm(imm, double) });
    }
    let opc2 = field(w, 16, 4);
    let unary = |op| vfp(VfpOp::Unary { op, double, vd, vm });
    match opc2 {
        0 if bit(w, 7) => unary(VfpUnary::Abs),
        0 => unary(VfpUnary::Mov),
        1 if bit(w, 7) => unary(VfpUnary::Sqrt),
        1 => unary(VfpUnary::Neg),
        4 | 5 => {
            let zero = opc2 == 5;
            if zero && field(w, 0, 4) | field(w, 5, 1) != 0 {
                return Op::Undefined;
            }
            vfp(VfpOp::Compare { double, vd, vm, zero, signaling: bit(w, 7) })
        }
        7 if bit(w, 7) => {
            if double {
                vfp(VfpOp::Precision { to_double: false, vd: sd(w), vm: dm(w) })
            } else {
                vfp(VfpOp::Precision { to_double: true, vd: dd(w), vm: sm(w) })
            }
        }
        8 => vfp(VfpOp::FromInt { double, signed: bit(w, 7), vd, vm: sm(w) }),
        12 | 13 => vfp(VfpOp::ToInt { double, signed: bit(w, 16), round_zero: bit(w, 7), vd: sd(w), vm }),
        10 | 11 | 14 | 15 => {
            let imm = (field(w, 0, 4) << 1 | field(w, 5, 1)) as i32;
            let half = !bit(w, 7);
            let frac = if half { 16 - imm } else { 32 - imm } as i8;
            let signed = !bit(w, 16);
            if bit(w, 18) {
                vfp(VfpOp::ToFixed { double, signed, half, vd, frac })
            } else {
                vfp(VfpOp::FromFixed { double, signed, half, vd, frac })
            }
        }
        _ => Op::Undefined,
    }
}

fn sys_reg(n: u32) -> Option<FpSysReg> {
    Some(match n {
        0 => FpSysReg::Fpsid,
        1 => FpSysReg::Fpscr,
        6 => FpSysReg::Mvfr1,
        7 => FpSysReg::Mvfr0,
        8 => FpSysReg::Fpexc,
        _ => return None,
    })
}

fn transfer(w: u32, double: bool) -> Op {
    let rt = rt(w);
    let load = bit(w, 20);
    if !double {
        match field(w, 21, 3) {
            0 if w & 0x6f == 0 => {
                let sn = sn(w);
                return vfp(if load { VfpOp::ToCore { rt, sn } } else { VfpOp::FromCore { sn, rt } });
            }
            7 if w & 0xef == 0 => {
                return match sys_reg(field(w, 16, 4)) {
                    Some(reg) if load => vfp(VfpOp::ReadSys { reg, rt }),
                    Some(reg) => vfp(VfpOp::WriteSys { reg, rt }),
                    None => Op::Undefined,
                };
            }
            _ => return Op::Undefined,
        }
    }
    if w & 0xf != 0 {
        return Op::Undefined;
    }
    let dn = dn(w);
    if load {
        let (size, index, signed) = if bit(w, 22) {
            (0, field(w, 5, 2) | field(w, 21, 1) << 2, !bit(w, 23))
        } else if bit(w, 5) {
            (1, field(w, 6, 1) | field(w, 21, 1) << 1, !bit(w, 23))
        } else if w & 0x0080_0040 == 0 {
            (2, field(w, 21, 1), false)
        } else {
            return Op::Undefined;
        };
        return vfp(VfpOp::ScalarToCore { rt, dn, size, index: index as u8, signed });
    }
    if bit(w, 23) {
        if bit(w, 6) || (bit(w, 22) && bit(w, 5)) || (bit(w, 21) && dn & 1 != 0) {
            return Op::Undefined;
        }
        let size = if bit(w, 22) {
            0
        } else if bit(w, 5) {
            1
        } else {
            2
        };
        return Op::Neon(NeonOp::DupCore { size, q: bit(w, 21), vd: dn, rt });
    }
    let (size, index) = if bit(w, 22) {
        (0, field(w, 5, 2) | field(w, 21, 1) << 2)
    } else if bit(w, 5) {
        (1, field(w, 6, 1) | field(w, 21, 1) << 1)
    } else if !bit(w, 6) {
        (2, field(w, 21, 1))
    } else {
        return Op::Undefined;
    };
    vfp(VfpOp::ScalarFromCore { dn, rt, size, index: index as u8 })
}

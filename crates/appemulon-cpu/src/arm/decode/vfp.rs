use super::DecodeCtx;
use crate::arm::ir::{Op, VfpOp, PC};

pub fn decode_vfp_neon(word: u32, _ctx: &DecodeCtx) -> Op {
    if word >> 28 == 0xf {
        return Op::Unsupported;
    }
    match (word >> 24) & 0xf {
        0xc | 0xd => extension_load_store(word),
        0xe if word & 0x10 != 0 => register_transfer(word),
        _ => Op::Unsupported,
    }
}

fn extension_load_store(w: u32) -> Op {
    let double = w & 0x100 != 0;
    let rn = ((w >> 16) & 15) as u8;
    let (p, u, wb, load) = (w & (1 << 24) != 0, w & (1 << 23) != 0, w & (1 << 21) != 0, w & (1 << 20) != 0);
    let vd = if double { ((w >> 18) & 0x10) | ((w >> 12) & 0xf) } else { ((w >> 11) & 0x1e) | ((w >> 22) & 1) } as u8;
    let imm8 = w & 0xff;
    match (p, u, wb) {
        (false, false, false) => Op::Unsupported,
        (true, _, false) => {
            let offset = (imm8 << 2) as i32;
            Op::Vfp(VfpOp::Transfer { load, double, vd, rn, offset: if u { offset } else { -offset } })
        }
        (false, true, _) | (true, false, true) => {
            let count = if double { imm8 >> 1 } else { imm8 };
            let limit = if double { 16 } else { 32 };
            if count == 0 || count > limit || vd as u32 + count > 32 || (rn == PC && wb) {
                return Op::Undefined;
            }
            Op::Vfp(VfpOp::Multiple { load, double, vd, count: count as u8, rn, decrement: p, writeback: wb, words: imm8 as u8 })
        }
        _ => Op::Undefined,
    }
}

fn register_transfer(w: u32) -> Op {
    let load = w & (1 << 20) != 0;
    let rt = ((w >> 12) & 15) as u8;
    if w & 0x100 != 0 || (w >> 21) & 7 != 7 {
        return Op::Unsupported;
    }
    if (w >> 16) & 15 != 1 || w & 0xef != 0 {
        return Op::Undefined;
    }
    if load {
        Op::Vfp(VfpOp::ReadStatus { rt })
    } else {
        Op::Vfp(VfpOp::WriteStatus { rt })
    }
}

use super::{bit, field, reg, sign_extend};
use crate::arm::decode::DecodeCtx;
use crate::arm::ir::*;

pub(super) fn branch_misc(w: u32, ctx: &DecodeCtx) -> (Op, Cond) {
    let next = ctx.pc.wrapping_add(4);
    let op = match (bit(w, 14), bit(w, 12)) {
        (false, false) if field(w, 23, 3) == 0b111 => misc_control(w),
        (false, false) if ctx.in_it => Op::Undefined,
        (false, false) => {
            let imm = field(w, 26, 1) << 20 | field(w, 11, 1) << 19 | field(w, 13, 1) << 18 | field(w, 16, 6) << 12 | field(w, 0, 11) << 1;
            let target = next.wrapping_add(sign_extend(imm, 21));
            let cond = Cond::from_bits(field(w, 22, 4)).unwrap_or(Cond::Al);
            return (Op::Branch { target, link: false }, cond);
        }
        (false, true) => Op::Branch { target: next.wrapping_add(branch24(w)), link: false },
        (true, false) if bit(w, 0) => Op::Undefined,
        (true, false) => Op::BranchLinkExchange { target: (next & !3).wrapping_add(branch24(w)) },
        (true, true) => Op::Branch { target: next.wrapping_add(branch24(w)), link: true },
    };
    (op, Cond::Al)
}

fn branch24(w: u32) -> u32 {
    let s = field(w, 26, 1);
    let i1 = !(field(w, 13, 1) ^ s) & 1;
    let i2 = !(field(w, 11, 1) ^ s) & 1;
    sign_extend(s << 24 | i1 << 23 | i2 << 22 | field(w, 16, 10) << 12 | field(w, 0, 11) << 1, 25)
}

fn misc_control(w: u32) -> Op {
    if bit(w, 26) || bit(w, 13) {
        return Op::Undefined;
    }
    let rn = reg(w, 16);
    match field(w, 20, 3) {
        0b000 | 0b001 if w & 0xff == 0 && !bit(w, 20) => Op::Msr { nzcvq: bit(w, 11), ge: bit(w, 10), src: MsrSource::Reg(rn) },
        0b010 if rn == PC && field(w, 8, 4) == 0 => Op::Hint(match w & 0xff {
            1 => Hint::Yield,
            2 => Hint::Wfe,
            3 => Hint::Wfi,
            4 => Hint::Sev,
            _ => Hint::Nop,
        }),
        0b010 if rn == PC && !bit(w, 11) => Op::Hint(Hint::Nop),
        0b011 if rn == PC && field(w, 7, 5) == 0b11110 => match field(w, 4, 3) {
            2 if w & 15 == 15 => Op::ClearExclusive,
            4..=6 => Op::Hint(Hint::Barrier),
            _ => Op::Undefined,
        },
        0b100 if w & 0xfff == 0xf00 => Op::Bx { rm: rn, link: false },
        0b110 if rn == PC && w & 0xff == 0 => Op::Mrs { rd: reg(w, 8) },
        _ => Op::Undefined,
    }
}

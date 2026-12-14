use super::{bit, field, reg};
use crate::arm::decode::DecodeCtx;
use crate::arm::ir::*;

fn expand_imm(imm12: u32) -> Operand {
    let imm8 = imm12 & 0xff;
    let value = match imm12 >> 8 {
        0 => imm8,
        1 => imm8 * 0x0001_0001,
        2 => imm8 * 0x0100_0100,
        3 => imm8 * 0x0101_0101,
        _ => {
            let value = (0x80 | (imm12 & 0x7f)).rotate_right(imm12 >> 7);
            return Operand::Imm { value, carry: Some(value >> 31 != 0) };
        }
    };
    Operand::Imm { value, carry: None }
}

fn imm12(w: u32) -> u32 {
    field(w, 26, 1) << 11 | field(w, 12, 3) << 8 | (w & 0xff)
}

fn shift_amount(w: u32) -> u32 {
    field(w, 12, 3) << 2 | field(w, 6, 2)
}

fn move_op(op: AluOp, s: bool, rd: Reg, operand: Operand) -> Op {
    if s && rd == PC && op == AluOp::Mov {
        return Op::Undefined;
    }
    Op::Alu { op, s, rd, rn: 0, operand }
}

fn logical_arith(w: u32, operand: Operand) -> Op {
    let (s, rn, rd) = (bit(w, 20), reg(w, 16), reg(w, 8));
    let test = s && rd == PC;
    let alu = |op| Op::Alu { op, s, rd, rn, operand };
    let cmp = |op| Op::Alu { op, s: true, rd: 0, rn, operand };
    match field(w, 21, 4) {
        0 if test => cmp(AluOp::Tst),
        0 => alu(AluOp::And),
        1 => alu(AluOp::Bic),
        2 if rn == PC => move_op(AluOp::Mov, s, rd, operand),
        2 => alu(AluOp::Orr),
        3 if rn == PC => move_op(AluOp::Mvn, s, rd, operand),
        3 => alu(AluOp::Orn),
        4 if test => cmp(AluOp::Teq),
        4 => alu(AluOp::Eor),
        8 if test => cmp(AluOp::Cmn),
        8 => alu(AluOp::Add),
        10 => alu(AluOp::Adc),
        11 => alu(AluOp::Sbc),
        13 if test => cmp(AluOp::Cmp),
        13 => alu(AluOp::Sub),
        14 => alu(AluOp::Rsb),
        _ => Op::Undefined,
    }
}

pub(super) fn shifted_register(w: u32) -> Op {
    if bit(w, 15) {
        return Op::Undefined;
    }
    let (rn, rd, rm) = (reg(w, 16), reg(w, 8), reg(w, 0));
    let amount = shift_amount(w);
    if field(w, 21, 4) == 6 {
        if bit(w, 20) || bit(w, 4) {
            return Op::Undefined;
        }
        let top = bit(w, 5);
        return Op::Pkh { top, rd, rn, rm, amount: if top && amount == 0 { 32 } else { amount as u8 } };
    }
    let (shift, amount) = Shift::decode_imm(field(w, 4, 2), amount);
    logical_arith(w, Operand::Reg { rm, shift, amount })
}

pub(super) fn modified_immediate(w: u32) -> Op {
    logical_arith(w, expand_imm(imm12(w)))
}

fn adr(rd: Reg, ctx: &DecodeCtx, offset: u32, add: bool) -> Op {
    let base = ctx.pc.wrapping_add(4) & !3;
    let value = if add { base.wrapping_add(offset) } else { base.wrapping_sub(offset) };
    if rd == PC {
        Op::BranchExchange { target: value }
    } else {
        Op::Alu { op: AluOp::Mov, s: false, rd, rn: 0, operand: Operand::Imm { value, carry: None } }
    }
}

pub(super) fn plain_immediate(w: u32, ctx: &DecodeCtx) -> Op {
    let (rn, rd) = (reg(w, 16), reg(w, 8));
    let imm = imm12(w);
    let op = field(w, 20, 5);
    if op >= 0b10000 && (bit(w, 26) || bit(w, 5)) {
        return Op::Undefined;
    }
    let lsb = shift_amount(w);
    let sat = field(w, 0, 5);
    match op {
        0b00000 if rn == PC => adr(rd, ctx, imm, true),
        0b00000 => Op::Alu { op: AluOp::Add, s: false, rd, rn, operand: Operand::Imm { value: imm, carry: None } },
        0b00100 => Op::Movw { rd, imm: (field(w, 16, 4) << 12 | imm) as u16 },
        0b01010 if rn == PC => adr(rd, ctx, imm, false),
        0b01010 => Op::Alu { op: AluOp::Sub, s: false, rd, rn, operand: Operand::Imm { value: imm, carry: None } },
        0b01100 => Op::Movt { rd, imm: (field(w, 16, 4) << 12 | imm) as u16 },
        0b10000 | 0b10010 | 0b11000 | 0b11010 => {
            let signed = op < 0b11000;
            let bits = (sat + signed as u32) as u8;
            if bit(w, 21) && lsb == 0 {
                Op::Sat16 { signed, rd, bits, rn }
            } else {
                let shift = if bit(w, 21) { Shift::Asr } else { Shift::Lsl };
                Op::SatImm { signed, rd, bits, rn, shift, amount: lsb as u8 }
            }
        }
        0b10100 | 0b11100 => {
            let width = sat + 1;
            if lsb + width > 32 {
                return Op::Undefined;
            }
            Op::Bfx { signed: op == 0b10100, rd, rn, lsb: lsb as u8, width: width as u8 }
        }
        0b10110 => {
            if sat < lsb {
                return Op::Undefined;
            }
            Op::Bfi { rd, rn: (rn != PC).then_some(rn), lsb: lsb as u8, msb: sat as u8 }
        }
        _ => Op::Undefined,
    }
}

pub(super) fn register(w: u32) -> Op {
    if field(w, 12, 4) != 15 {
        return Op::Undefined;
    }
    let (rn, rd, rm) = (reg(w, 16), reg(w, 8), reg(w, 0));
    let op1 = field(w, 20, 3);
    let op2 = field(w, 4, 4);
    if !bit(w, 23) {
        return match op2 {
            0 => move_op(AluOp::Mov, bit(w, 20), rd, Operand::RegShift { rm: rn, shift: Shift::from_type(field(w, 21, 2)), rs: rm }),
            8..=11 => {
                let op = match op1 {
                    0 => ExtendOp::Sxth,
                    1 => ExtendOp::Uxth,
                    2 => ExtendOp::Sxtb16,
                    3 => ExtendOp::Uxtb16,
                    4 => ExtendOp::Sxtb,
                    5 => ExtendOp::Uxtb,
                    _ => return Op::Undefined,
                };
                Op::Extend { op, rd, rn: (rn != PC).then_some(rn), rm, rotate: (field(w, 4, 2) * 8) as u8 }
            }
            _ => Op::Undefined,
        };
    }
    match op2 >> 2 {
        0 | 1 => {
            let kind = match (op2 >> 2, op2 & 3) {
                (0, 0) => ParKind::S,
                (0, 1) => ParKind::Q,
                (0, 2) => ParKind::Sh,
                (1, 0) => ParKind::U,
                (1, 1) => ParKind::Uq,
                (1, 2) => ParKind::Uh,
                _ => return Op::Undefined,
            };
            let op = match op1 {
                0 => ParOp::Add8,
                1 => ParOp::Add16,
                2 => ParOp::Asx,
                4 => ParOp::Sub8,
                5 => ParOp::Sub16,
                6 => ParOp::Sax,
                _ => return Op::Undefined,
            };
            Op::Parallel { op, kind, rd, rn, rm }
        }
        2 => match (op1, op2 & 3) {
            (0, x) => Op::Sat { op: [SatOp::Qadd, SatOp::Qdadd, SatOp::Qsub, SatOp::Qdsub][x as usize], rd, rn, rm },
            (1, x) => Op::Rev { op: [RevOp::Rev, RevOp::Rev16, RevOp::Rbit, RevOp::Revsh][x as usize], rd, rm },
            (2, 0) => Op::Sel { rd, rn, rm },
            (3, 0) => Op::Clz { rd, rm },
            _ => Op::Undefined,
        },
        _ => Op::Undefined,
    }
}

pub(super) fn multiply(w: u32) -> Op {
    let (rn, ra, rd, rm) = (reg(w, 16), reg(w, 12), reg(w, 8), reg(w, 0));
    let op1 = field(w, 20, 3);
    let op2 = field(w, 4, 4);
    let acc = (ra != PC).then_some(ra);
    let (n_top, m_top) = (bit(w, 5), bit(w, 4));
    if !bit(w, 23) {
        return match (op1, op2) {
            (0, 0) if ra == PC => Op::Mul { op: MulOp::Mul, s: false, rd, rn, rm, ra: 0 },
            (0, 0) => Op::Mul { op: MulOp::Mla, s: false, rd, rn, rm, ra },
            (0, 1) => Op::Mul { op: MulOp::Mls, s: false, rd, rn, rm, ra },
            (1, 0..=3) => Op::MulHalf { op: if acc.is_some() { HalfMulOp::Smla } else { HalfMulOp::Smul }, rd, rn, rm, ra, n_top, m_top },
            (2, 0 | 1) => Op::MulDual { sub: false, swap: m_top, rd, rn, rm, ra: acc },
            (3, 0 | 1) => Op::MulHalf { op: if acc.is_some() { HalfMulOp::Smlaw } else { HalfMulOp::Smulw }, rd, rn, rm, ra, n_top: false, m_top },
            (4, 0 | 1) => Op::MulDual { sub: true, swap: m_top, rd, rn, rm, ra: acc },
            (5, 0 | 1) => Op::MulMost { sub: false, round: m_top, rd, rn, rm, ra: acc },
            (6, 0 | 1) => Op::MulMost { sub: acc.is_some(), round: m_top, rd, rn, rm, ra: acc },
            (7, 0) => Op::Usad8 { rd, rn, rm, ra: acc },
            _ => Op::Undefined,
        };
    }
    let long = |op| Op::MulLong { op, s: false, rdlo: ra, rdhi: rd, rn, rm };
    match (op1, op2) {
        (0, 0) => long(MulLongOp::Smull),
        (1, 15) if ra == PC => Op::Div { signed: true, rd, rn, rm },
        (2, 0) => long(MulLongOp::Umull),
        (3, 15) if ra == PC => Op::Div { signed: false, rd, rn, rm },
        (4, 0) => long(MulLongOp::Smlal),
        (4, 8..=11) => Op::MulHalf { op: HalfMulOp::Smlal, rd, rn, rm, ra, n_top, m_top },
        (4, 12 | 13) => Op::MulDualLong { sub: false, swap: m_top, rdlo: ra, rdhi: rd, rn, rm },
        (5, 12 | 13) => Op::MulDualLong { sub: true, swap: m_top, rdlo: ra, rdhi: rd, rn, rm },
        (6, 0) => long(MulLongOp::Umlal),
        (6, 6) => long(MulLongOp::Umaal),
        _ => Op::Undefined,
    }
}

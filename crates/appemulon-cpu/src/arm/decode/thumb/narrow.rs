use super::{bit, field, low, reg, sign_extend};
use crate::arm::decode::DecodeCtx;
use crate::arm::ir::*;

const LOAD_STORE_REG: [LoadStoreOp; 8] =
    [LoadStoreOp::Str, LoadStoreOp::Strh, LoadStoreOp::Strb, LoadStoreOp::Ldrsb, LoadStoreOp::Ldr, LoadStoreOp::Ldrh, LoadStoreOp::Ldrb, LoadStoreOp::Ldrsh];

fn plain(rm: Reg) -> Operand {
    Operand::Reg { rm, shift: Shift::Lsl, amount: 0 }
}

fn imm(value: u32) -> Operand {
    Operand::Imm { value, carry: None }
}

fn offset(rn: Reg, offset: Offset) -> Addressing {
    Addressing { rn, offset, add: true, index: true, writeback: false }
}

fn single(op: LoadStoreOp, rt: Reg, addr: Addressing) -> Op {
    Op::LoadStore { op, rt, addr, user: false }
}

pub(super) fn decode(w: u32, ctx: &DecodeCtx) -> (Op, Cond) {
    let s = !ctx.in_it;
    let next = ctx.pc.wrapping_add(4);
    let op = match field(w, 12, 4) {
        0b0000 | 0b0001 if field(w, 11, 2) == 3 => add_sub(w, s),
        0b0000 | 0b0001 => {
            let (shift, amount) = Shift::decode_imm(field(w, 11, 2), field(w, 6, 5));
            Op::Alu { op: AluOp::Mov, s, rd: low(w, 0), rn: 0, operand: Operand::Reg { rm: low(w, 3), shift, amount } }
        }
        0b0010 | 0b0011 => immediate(w, s),
        0b0100 if !bit(w, 11) && !bit(w, 10) => data_processing(w, s),
        0b0100 if !bit(w, 11) => high_registers(w),
        0b0100 => single(LoadStoreOp::Ldr, low(w, 8), offset(PC, Offset::Imm((w & 0xff) << 2))),
        0b0101 => single(LOAD_STORE_REG[field(w, 9, 3) as usize], low(w, 0), offset(low(w, 3), Offset::Reg { rm: low(w, 6), shift: Shift::Lsl, amount: 0 })),
        0b0110 | 0b0111 => {
            let byte = bit(w, 12);
            let op = match (byte, bit(w, 11)) {
                (false, false) => LoadStoreOp::Str,
                (false, true) => LoadStoreOp::Ldr,
                (true, false) => LoadStoreOp::Strb,
                (true, true) => LoadStoreOp::Ldrb,
            };
            let scale = if byte { 0 } else { 2 };
            single(op, low(w, 0), offset(low(w, 3), Offset::Imm(field(w, 6, 5) << scale)))
        }
        0b1000 => {
            let op = if bit(w, 11) { LoadStoreOp::Ldrh } else { LoadStoreOp::Strh };
            single(op, low(w, 0), offset(low(w, 3), Offset::Imm(field(w, 6, 5) << 1)))
        }
        0b1001 => {
            let op = if bit(w, 11) { LoadStoreOp::Ldr } else { LoadStoreOp::Str };
            single(op, low(w, 8), offset(SP, Offset::Imm((w & 0xff) << 2)))
        }
        0b1010 if bit(w, 11) => Op::Alu { op: AluOp::Add, s: false, rd: low(w, 8), rn: SP, operand: imm((w & 0xff) << 2) },
        0b1010 => Op::Alu { op: AluOp::Mov, s: false, rd: low(w, 8), rn: 0, operand: imm((next & !3).wrapping_add((w & 0xff) << 2)) },
        0b1011 => misc(w, next),
        0b1100 => {
            let (rn, list) = (low(w, 8), w & 0xff);
            if list == 0 {
                Op::Undefined
            } else {
                let load = bit(w, 11);
                Op::Block { load, rn, list: list as u16, mode: BlockMode::Ia, writeback: !load || list & (1 << rn) == 0 }
            }
        }
        0b1101 => match field(w, 8, 4) {
            0b1110 => Op::Undefined,
            0b1111 => Op::Svc { imm: w & 0xff },
            _ if ctx.in_it => Op::Undefined,
            cond => {
                let target = next.wrapping_add(sign_extend((w & 0xff) << 1, 9));
                return (Op::Branch { target, link: false }, Cond::from_bits(cond).unwrap_or(Cond::Al));
            }
        },
        _ => Op::Branch { target: next.wrapping_add(sign_extend((w & 0x7ff) << 1, 12)), link: false },
    };
    (op, Cond::Al)
}

fn add_sub(w: u32, s: bool) -> Op {
    let operand = if bit(w, 10) { imm(field(w, 6, 3)) } else { plain(low(w, 6)) };
    let op = if bit(w, 9) { AluOp::Sub } else { AluOp::Add };
    Op::Alu { op, s, rd: low(w, 0), rn: low(w, 3), operand }
}

fn immediate(w: u32, s: bool) -> Op {
    let rdn = low(w, 8);
    let operand = imm(w & 0xff);
    match field(w, 11, 2) {
        0 => Op::Alu { op: AluOp::Mov, s, rd: rdn, rn: 0, operand },
        1 => Op::Alu { op: AluOp::Cmp, s: true, rd: 0, rn: rdn, operand },
        2 => Op::Alu { op: AluOp::Add, s, rd: rdn, rn: rdn, operand },
        _ => Op::Alu { op: AluOp::Sub, s, rd: rdn, rn: rdn, operand },
    }
}

fn data_processing(w: u32, s: bool) -> Op {
    let (rdn, rm) = (low(w, 0), low(w, 3));
    let alu = |op| Op::Alu { op, s, rd: rdn, rn: rdn, operand: plain(rm) };
    let test = |op| Op::Alu { op, s: true, rd: 0, rn: rdn, operand: plain(rm) };
    let shift = |shift| Op::Alu { op: AluOp::Mov, s, rd: rdn, rn: 0, operand: Operand::RegShift { rm: rdn, shift, rs: rm } };
    match field(w, 6, 4) {
        0 => alu(AluOp::And),
        1 => alu(AluOp::Eor),
        2 => shift(Shift::Lsl),
        3 => shift(Shift::Lsr),
        4 => shift(Shift::Asr),
        5 => alu(AluOp::Adc),
        6 => alu(AluOp::Sbc),
        7 => shift(Shift::Ror),
        8 => test(AluOp::Tst),
        9 => Op::Alu { op: AluOp::Rsb, s, rd: rdn, rn: rm, operand: imm(0) },
        10 => test(AluOp::Cmp),
        11 => test(AluOp::Cmn),
        12 => alu(AluOp::Orr),
        13 => Op::Mul { op: MulOp::Mul, s, rd: rdn, rn: rm, rm: rdn, ra: 0 },
        14 => alu(AluOp::Bic),
        _ => Op::Alu { op: AluOp::Mvn, s, rd: rdn, rn: 0, operand: plain(rm) },
    }
}

fn high_registers(w: u32) -> Op {
    let rdn = low(w, 0) | (bit(w, 7) as Reg) << 3;
    let rm = reg(w, 3);
    match field(w, 8, 2) {
        0 => Op::Alu { op: AluOp::Add, s: false, rd: rdn, rn: rdn, operand: plain(rm) },
        1 => Op::Alu { op: AluOp::Cmp, s: true, rd: 0, rn: rdn, operand: plain(rm) },
        2 => Op::Alu { op: AluOp::Mov, s: false, rd: rdn, rn: 0, operand: plain(rm) },
        _ if w & 7 == 0 => Op::Bx { rm, link: bit(w, 7) },
        _ => Op::Undefined,
    }
}

fn misc(w: u32, next: u32) -> Op {
    match field(w, 8, 4) {
        0b0000 => {
            let op = if bit(w, 7) { AluOp::Sub } else { AluOp::Add };
            Op::Alu { op, s: false, rd: SP, rn: SP, operand: imm((w & 0x7f) << 2) }
        }
        0b0001 | 0b0011 | 0b1001 | 0b1011 => {
            let target = next.wrapping_add(field(w, 9, 1) << 6 | field(w, 3, 5) << 1);
            Op::CompareBranch { nonzero: bit(w, 11), rn: low(w, 0), target }
        }
        0b0010 => {
            let op = [ExtendOp::Sxth, ExtendOp::Sxtb, ExtendOp::Uxth, ExtendOp::Uxtb][field(w, 6, 2) as usize];
            Op::Extend { op, rd: low(w, 0), rn: None, rm: low(w, 3), rotate: 0 }
        }
        0b0100 | 0b0101 => {
            let list = (w & 0xff) | field(w, 8, 1) << 14;
            if list == 0 {
                Op::Undefined
            } else {
                Op::Block { load: false, rn: SP, list: list as u16, mode: BlockMode::Db, writeback: true }
            }
        }
        0b0110 => match field(w, 5, 3) {
            0b010 if w & 0x17 == 0x10 => Op::SetEnd { big: bit(w, 3) },
            0b011 if !bit(w, 3) => Op::Hint(Hint::Nop),
            _ => Op::Undefined,
        },
        0b1010 => match field(w, 6, 2) {
            0 => Op::Rev { op: RevOp::Rev, rd: low(w, 0), rm: low(w, 3) },
            1 => Op::Rev { op: RevOp::Rev16, rd: low(w, 0), rm: low(w, 3) },
            3 => Op::Rev { op: RevOp::Revsh, rd: low(w, 0), rm: low(w, 3) },
            _ => Op::Undefined,
        },
        0b1100 | 0b1101 => {
            let list = (w & 0xff) | field(w, 8, 1) << 15;
            if list == 0 {
                Op::Undefined
            } else {
                Op::Block { load: true, rn: SP, list: list as u16, mode: BlockMode::Ia, writeback: true }
            }
        }
        0b1110 => Op::Bkpt { imm: (w & 0xff) as u16 },
        0b1111 if w & 0xf != 0 => Op::It { firstcond: field(w, 4, 4) as u8, mask: (w & 0xf) as u8 },
        0b1111 => Op::Hint(match field(w, 4, 4) {
            1 => Hint::Yield,
            2 => Hint::Wfe,
            3 => Hint::Wfi,
            4 => Hint::Sev,
            _ => Hint::Nop,
        }),
        _ => Op::Undefined,
    }
}

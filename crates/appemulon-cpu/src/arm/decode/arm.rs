use super::vfp::decode_vfp_neon;
use super::DecodeCtx;
use crate::arm::ir::*;

#[inline]
fn bit(w: u32, n: u32) -> bool {
    w & (1 << n) != 0
}

#[inline]
fn field(w: u32, lo: u32, len: u32) -> u32 {
    (w >> lo) & ((1 << len) - 1)
}

#[inline]
fn reg(w: u32, lo: u32) -> Reg {
    ((w >> lo) & 15) as Reg
}

pub fn decode_arm(word: u32, ctx: &DecodeCtx) -> Instr {
    let Some(cond) = Cond::from_bits(word >> 28) else {
        return Instr::arm(unconditional(word, ctx), Cond::Al);
    };
    let op = match field(word, 25, 3) {
        0 | 1 => data_misc(word),
        2 => load_store(word),
        3 if !bit(word, 4) => load_store(word),
        3 => media(word),
        4 => block(word),
        5 => Op::Branch { target: branch_target(word, ctx), link: bit(word, 24) },
        _ => coprocessor(word, ctx),
    };
    Instr::arm(op, cond)
}

fn branch_target(w: u32, ctx: &DecodeCtx) -> u32 {
    let offset = ((w << 8) as i32 >> 6) as u32;
    ctx.pc.wrapping_add(8).wrapping_add(offset)
}

fn modified_imm(w: u32) -> Operand {
    let rot = field(w, 8, 4) * 2;
    let value = (w & 0xff).rotate_right(rot);
    Operand::Imm { value, carry: (rot != 0).then_some(value >> 31 != 0) }
}

fn alu(w: u32, operand: Operand) -> Op {
    let op = AluOp::from_arm(field(w, 21, 4));
    let s = bit(w, 20);
    let (rd, rn) = (reg(w, 12), reg(w, 16));
    if (op.is_test() && rd != 0) || (matches!(op, AluOp::Mov | AluOp::Mvn) && rn != 0) {
        return Op::Undefined;
    }
    if s && rd == PC && !op.is_test() {
        return Op::Undefined;
    }
    Op::Alu { op, s, rd, rn, operand }
}

fn data_misc(w: u32) -> Op {
    let op1 = field(w, 20, 5);
    if bit(w, 25) {
        return match op1 {
            0x10 => Op::Movw { rd: reg(w, 12), imm: (field(w, 16, 4) << 12 | (w & 0xfff)) as u16 },
            0x14 => Op::Movt { rd: reg(w, 12), imm: (field(w, 16, 4) << 12 | (w & 0xfff)) as u16 },
            0x12 | 0x16 => msr_imm_hint(w),
            _ => alu(w, modified_imm(w)),
        };
    }
    let op2 = field(w, 4, 4);
    if op2 == 0b1001 {
        return if op1 & 0x10 == 0 { multiply(w) } else { synchronization(w) };
    }
    if op2 & 0b1001 == 0b1001 {
        return extra_load_store(w);
    }
    if op1 & 0x19 == 0x10 {
        return if op2 & 0b1000 == 0 { misc(w) } else { half_multiply(w) };
    }
    let rm = reg(w, 0);
    let operand = if bit(w, 4) {
        Operand::RegShift { rm, shift: Shift::from_type(field(w, 5, 2)), rs: reg(w, 8) }
    } else {
        let (shift, amount) = Shift::decode_imm(field(w, 5, 2), field(w, 7, 5));
        Operand::Reg { rm, shift, amount }
    };
    alu(w, operand)
}

fn msr_imm_hint(w: u32) -> Op {
    if field(w, 12, 4) != 15 {
        return Op::Undefined;
    }
    let mask = field(w, 16, 4);
    if bit(w, 22) {
        return Op::Undefined;
    }
    if mask != 0 {
        let rot = field(w, 8, 4) * 2;
        return Op::Msr { nzcvq: mask & 8 != 0, ge: mask & 4 != 0, src: MsrSource::Imm((w & 0xff).rotate_right(rot)) };
    }
    Op::Hint(match w & 0xff {
        1 => Hint::Yield,
        2 => Hint::Wfe,
        3 => Hint::Wfi,
        4 => Hint::Sev,
        _ => Hint::Nop,
    })
}

fn multiply(w: u32) -> Op {
    let s = bit(w, 20);
    let (hi, lo, rm, rn) = (reg(w, 16), reg(w, 12), reg(w, 8), reg(w, 0));
    let long = |op| Op::MulLong { op, s, rdlo: lo, rdhi: hi, rn, rm };
    match field(w, 21, 3) {
        0 if lo == 0 => Op::Mul { op: MulOp::Mul, s, rd: hi, rn, rm, ra: 0 },
        1 => Op::Mul { op: MulOp::Mla, s, rd: hi, rn, rm, ra: lo },
        2 if !s => long(MulLongOp::Umaal),
        3 if !s => Op::Mul { op: MulOp::Mls, s: false, rd: hi, rn, rm, ra: lo },
        4 => long(MulLongOp::Umull),
        5 => long(MulLongOp::Umlal),
        6 => long(MulLongOp::Smull),
        7 => long(MulLongOp::Smlal),
        _ => Op::Undefined,
    }
}

fn synchronization(w: u32) -> Op {
    let (rn, rt, low) = (reg(w, 16), reg(w, 12), reg(w, 0));
    let op = field(w, 20, 4);
    if op & 0b1011 == 0 {
        return if field(w, 8, 4) == 0 { Op::Swap { byte: bit(w, 22), rt, rt2: low, rn } } else { Op::Undefined };
    }
    if op & 8 == 0 || field(w, 8, 4) != 15 {
        return Op::Undefined;
    }
    let size = match op >> 1 & 3 {
        0 => MemSize::Word,
        1 => MemSize::Double,
        2 => MemSize::Byte,
        _ => MemSize::Half,
    };
    let double = size == MemSize::Double;
    if op & 1 == 1 {
        if low != 15 || rn == PC || rt == PC || (double && (rt & 1 == 1 || rt + 1 == PC)) {
            return Op::Undefined;
        }
        Op::LoadExclusive { size, rt, rt2: rt + 1, rn, imm: 0 }
    } else {
        let rd = rt;
        if rd == PC || rn == PC || low == PC || rd == rn || rd == low || (double && (low & 1 == 1 || low + 1 == PC || rd == low + 1)) {
            return Op::Undefined;
        }
        Op::StoreExclusive { size, rd, rt: low, rt2: low + 1, rn, imm: 0 }
    }
}

fn extra_load_store(w: u32) -> Op {
    let (index, add, wbit, load) = (bit(w, 24), bit(w, 23), bit(w, 21), bit(w, 20));
    let offset = if bit(w, 22) {
        Offset::Imm(field(w, 8, 4) << 4 | (w & 15))
    } else if field(w, 8, 4) == 0 {
        Offset::Reg { rm: reg(w, 0), shift: Shift::Lsl, amount: 0 }
    } else {
        return Op::Undefined;
    };
    let addr = Addressing { rn: reg(w, 16), offset, add, index, writeback: !index || wbit };
    let user = !index && wbit;
    let rt = reg(w, 12);
    let single = |op| Op::LoadStore { op, rt, addr, user };
    match (field(w, 5, 2), load) {
        (1, false) => single(LoadStoreOp::Strh),
        (1, true) => single(LoadStoreOp::Ldrh),
        (2, true) => single(LoadStoreOp::Ldrsb),
        (3, true) => single(LoadStoreOp::Ldrsh),
        (op, false) if !user && rt & 1 == 0 => Op::LoadStoreDual { load: op == 2, rt, rt2: rt + 1, addr },
        _ => Op::Undefined,
    }
}

fn misc(w: u32) -> Op {
    let op = field(w, 21, 2);
    let (rn, rd, rm) = (reg(w, 16), reg(w, 12), reg(w, 0));
    match field(w, 4, 3) {
        0 if bit(w, 9) => Op::Undefined,
        0 if op == 0 && rn == 15 && w & 0xfff == 0 => Op::Mrs { rd },
        0 if op == 1 && rd == 15 && field(w, 4, 8) == 0 => {
            let mask = field(w, 16, 4);
            Op::Msr { nzcvq: mask & 8 != 0, ge: mask & 4 != 0, src: MsrSource::Reg(rm) }
        }
        1 if op == 1 && field(w, 8, 12) == 0xfff => Op::Bx { rm, link: false },
        1 if op == 3 && rn == 15 && field(w, 8, 4) == 15 => Op::Clz { rd, rm },
        2 if op == 1 && field(w, 8, 12) == 0xfff => Op::Bx { rm, link: false },
        3 if op == 1 && field(w, 8, 12) == 0xfff => Op::Bx { rm, link: true },
        5 if field(w, 8, 4) == 0 => {
            let op = [SatOp::Qadd, SatOp::Qsub, SatOp::Qdadd, SatOp::Qdsub][op as usize];
            Op::Sat { op, rd, rn, rm }
        }
        7 if op == 1 => Op::Bkpt { imm: (field(w, 8, 12) << 4 | (w & 15)) as u16 },
        _ => Op::Undefined,
    }
}

fn half_multiply(w: u32) -> Op {
    let (rd, ra, rm, rn) = (reg(w, 16), reg(w, 12), reg(w, 8), reg(w, 0));
    let (n_top, m_top) = (bit(w, 5), bit(w, 6));
    let op = match (field(w, 21, 2), n_top) {
        (0, _) => HalfMulOp::Smla,
        (1, false) => HalfMulOp::Smlaw,
        (1, true) if ra == 0 => HalfMulOp::Smulw,
        (2, _) => HalfMulOp::Smlal,
        (3, _) if ra == 0 => HalfMulOp::Smul,
        _ => return Op::Undefined,
    };
    Op::MulHalf { op, rd, rn, rm, ra, n_top, m_top }
}

fn load_store(w: u32) -> Op {
    let (index, add, byte, wbit, load) = (bit(w, 24), bit(w, 23), bit(w, 22), bit(w, 21), bit(w, 20));
    let offset = if bit(w, 25) {
        let (shift, amount) = Shift::decode_imm(field(w, 5, 2), field(w, 7, 5));
        Offset::Reg { rm: reg(w, 0), shift, amount }
    } else {
        Offset::Imm(w & 0xfff)
    };
    let op = match (load, byte) {
        (false, false) => LoadStoreOp::Str,
        (false, true) => LoadStoreOp::Strb,
        (true, false) => LoadStoreOp::Ldr,
        (true, true) => LoadStoreOp::Ldrb,
    };
    let addr = Addressing { rn: reg(w, 16), offset, add, index, writeback: !index || wbit };
    Op::LoadStore { op, rt: reg(w, 12), addr, user: !index && wbit }
}

fn media(w: u32) -> Op {
    let op1 = field(w, 20, 5);
    let op2 = field(w, 5, 3);
    let (rn, rd, rs, rm) = (reg(w, 16), reg(w, 12), reg(w, 8), reg(w, 0));
    match op1 >> 3 {
        0 => parallel(w),
        1 => pack_saturate_reverse(w),
        2 => signed_multiply(w),
        _ => match (op1, op2) {
            (0x18, 0) => Op::Usad8 { rd: rn, rn: rm, rm: rs, ra: (rd != 15).then_some(rd) },
            (0x1a | 0x1b | 0x1e | 0x1f, 2 | 6) => {
                let lsb = field(w, 7, 5);
                let width = field(w, 16, 5) + 1;
                if lsb + width > 32 {
                    return Op::Undefined;
                }
                Op::Bfx { signed: op1 < 0x1e, rd, rn: rm, lsb: lsb as u8, width: width as u8 }
            }
            (0x1c | 0x1d, 0 | 4) => {
                let (lsb, msb) = (field(w, 7, 5), field(w, 16, 5));
                if msb < lsb {
                    return Op::Undefined;
                }
                Op::Bfi { rd, rn: (rm != 15).then_some(rm), lsb: lsb as u8, msb: msb as u8 }
            }
            _ => Op::Undefined,
        },
    }
}

fn parallel(w: u32) -> Op {
    if field(w, 8, 4) != 15 {
        return Op::Undefined;
    }
    let kind = match field(w, 20, 3) {
        1 => ParKind::S,
        2 => ParKind::Q,
        3 => ParKind::Sh,
        5 => ParKind::U,
        6 => ParKind::Uq,
        7 => ParKind::Uh,
        _ => return Op::Undefined,
    };
    let op = match field(w, 5, 3) {
        0 => ParOp::Add16,
        1 => ParOp::Asx,
        2 => ParOp::Sax,
        3 => ParOp::Sub16,
        4 => ParOp::Add8,
        7 => ParOp::Sub8,
        _ => return Op::Undefined,
    };
    Op::Parallel { op, kind, rd: reg(w, 12), rn: reg(w, 16), rm: reg(w, 0) }
}

fn pack_saturate_reverse(w: u32) -> Op {
    let op1 = field(w, 20, 3);
    let op2 = field(w, 5, 3);
    let (rn, rd, rm) = (reg(w, 16), reg(w, 12), reg(w, 0));
    let fixed = field(w, 8, 4) == 15;
    let extend = |op| {
        if field(w, 8, 2) != 0 {
            return Op::Undefined;
        }
        Op::Extend { op, rd, rn: (rn != 15).then_some(rn), rm, rotate: (field(w, 10, 2) * 8) as u8 }
    };
    let reverse = |op| if fixed && rn == 15 { Op::Rev { op, rd, rm } } else { Op::Undefined };
    match (op1, op2) {
        (0, 0 | 2 | 4 | 6) => {
            let top = bit(w, 6);
            let amount = field(w, 7, 5);
            Op::Pkh { top, rd, rn, rm, amount: if top && amount == 0 { 32 } else { amount as u8 } }
        }
        (0, 3) => extend(ExtendOp::Sxtb16),
        (0, 5) if fixed => Op::Sel { rd, rn, rm },
        (2 | 3, 0 | 2 | 4 | 6) | (6 | 7, 0 | 2 | 4 | 6) => {
            let signed = op1 < 4;
            let sat = field(w, 16, 5) + signed as u32;
            let shift = if bit(w, 6) { Shift::Asr } else { Shift::Lsl };
            let amount = field(w, 7, 5);
            let (shift, amount) = if shift == Shift::Asr && amount == 0 { (Shift::Asr, 32) } else { (shift, amount) };
            Op::SatImm { signed, rd, bits: sat as u8, rn: rm, shift, amount: amount as u8 }
        }
        (2, 1) | (6, 1) if fixed => {
            let signed = op1 == 2;
            Op::Sat16 { signed, rd, bits: (field(w, 16, 4) + signed as u32) as u8, rn: rm }
        }
        (2, 3) => extend(ExtendOp::Sxtb),
        (3, 1) => reverse(RevOp::Rev),
        (3, 3) => extend(ExtendOp::Sxth),
        (3, 5) => reverse(RevOp::Rev16),
        (4, 3) => extend(ExtendOp::Uxtb16),
        (6, 3) => extend(ExtendOp::Uxtb),
        (7, 1) => reverse(RevOp::Rbit),
        (7, 3) => extend(ExtendOp::Uxth),
        (7, 5) => reverse(RevOp::Revsh),
        _ => Op::Undefined,
    }
}

fn signed_multiply(w: u32) -> Op {
    let op1 = field(w, 20, 3);
    let op2 = field(w, 5, 3);
    let (rd, ra, rm, rn) = (reg(w, 16), reg(w, 12), reg(w, 8), reg(w, 0));
    let swap = bit(w, 5);
    match (op1, op2 >> 1) {
        (0, 0 | 1) => Op::MulDual { sub: op2 >> 1 == 1, swap, rd, rn, rm, ra: (ra != 15).then_some(ra) },
        (1 | 3, 0) if op2 == 0 && ra == 15 => Op::Div { signed: op1 == 1, rd, rn, rm },
        (4, 0 | 1) => Op::MulDualLong { sub: op2 >> 1 == 1, swap, rdlo: ra, rdhi: rd, rn, rm },
        (5, 0) => Op::MulMost { sub: false, round: swap, rd, rn, rm, ra: (ra != 15).then_some(ra) },
        (5, 3) if ra == 15 => Op::MulMost { sub: false, round: swap, rd, rn, rm, ra: None },
        (5, 3) => Op::MulMost { sub: true, round: swap, rd, rn, rm, ra: Some(ra) },
        _ => Op::Undefined,
    }
}

fn block(w: u32) -> Op {
    let list = (w & 0xffff) as u16;
    let rn = reg(w, 16);
    let load = bit(w, 20);
    let writeback = bit(w, 21);
    if bit(w, 22) || list == 0 || rn == PC || (load && writeback && list & (1 << rn) != 0) {
        return Op::Undefined;
    }
    let mode = match (bit(w, 24), bit(w, 23)) {
        (false, true) => BlockMode::Ia,
        (true, true) => BlockMode::Ib,
        (false, false) => BlockMode::Da,
        (true, false) => BlockMode::Db,
    };
    Op::Block { load, rn, list, mode, writeback }
}

fn coprocessor(w: u32, ctx: &DecodeCtx) -> Op {
    if field(w, 24, 4) == 15 {
        return Op::Svc { imm: w & 0x00ff_ffff };
    }
    let cp = field(w, 8, 4);
    if cp & 0xe == 0xa {
        return decode_vfp_neon(w, ctx);
    }
    if cp != 15 || field(w, 24, 4) != 0xe || !bit(w, 4) {
        return Op::Undefined;
    }
    let rt = reg(w, 12);
    if rt == PC {
        return Op::Undefined;
    }
    let read = bit(w, 20);
    match (field(w, 21, 3), field(w, 16, 4), w & 15, field(w, 5, 3), read) {
        (0, 13, 0, 3, true) => Op::Mrc { rt, reg: SysReg::Tpidruro },
        (0, 13, 0, 2, true) => Op::Mrc { rt, reg: SysReg::Tpidrurw },
        (0, 13, 0, 2, false) => Op::Mcr { rt, reg: SysReg::Tpidrurw },
        (0, 7, 10, 4 | 5, false) | (0, 7, 5, 4, false) => Op::Mcr { rt, reg: SysReg::Barrier },
        _ => Op::Undefined,
    }
}

fn unconditional(w: u32, ctx: &DecodeCtx) -> Op {
    let op1 = field(w, 20, 8);
    if op1 >> 5 == 0b101 {
        let target = branch_target(w, ctx).wrapping_add((bit(w, 24) as u32) << 1);
        return Op::BranchLinkExchange { target };
    }
    if op1 >> 5 == 0b001 || (op1 >> 4 == 0b0100 && op1 & 1 == 0) {
        return decode_vfp_neon(w, ctx);
    }
    match op1 {
        0x10 if bit(w, 16) && field(w, 4, 4) == 0 && w & 0x000e_fd0f == 0 => Op::SetEnd { big: bit(w, 9) },
        0x57 if field(w, 8, 12) == 0xff0 => match field(w, 4, 4) {
            1 if w & 15 == 15 => Op::ClearExclusive,
            4..=6 => Op::Hint(Hint::Barrier),
            _ => Op::Undefined,
        },
        _ if op1 >> 5 == 0b010 || op1 >> 5 == 0b011 => preload(w, op1),
        _ => Op::Undefined,
    }
}

fn preload(w: u32, op1: u32) -> Op {
    let register = op1 & 0x20 != 0;
    if register && bit(w, 4) {
        return Op::Undefined;
    }
    match op1 & 0x17 {
        0x05 | 0x15 if field(w, 12, 4) == 15 => Op::Hint(Hint::Preload),
        _ => Op::Undefined,
    }
}

use super::{bit, field, reg};
use crate::arm::ir::*;

pub(super) fn block(w: u32) -> Op {
    let (rn, list) = (reg(w, 16), (w & 0xffff) as u16);
    let mode = match field(w, 23, 2) {
        1 => BlockMode::Ia,
        2 => BlockMode::Db,
        _ => return Op::Undefined,
    };
    let writeback = bit(w, 21);
    if list.count_ones() < 2 || rn == PC || (writeback && list & (1 << rn) != 0) {
        return Op::Undefined;
    }
    Op::Block { load: bit(w, 20), rn, list, mode, writeback }
}

pub(super) fn dual_exclusive(w: u32) -> Op {
    let (index, add, writeback, load) = (bit(w, 24), bit(w, 23), bit(w, 21), bit(w, 20));
    let (rn, rt, rt2) = (reg(w, 16), reg(w, 12), reg(w, 8));
    if index || writeback {
        let addr = Addressing { rn, offset: Offset::Imm((w & 0xff) << 2), add, index, writeback };
        return Op::LoadStoreDual { load, rt, rt2, addr };
    }
    if !add {
        return if load {
            exclusive_load(MemSize::Word, rt, 15, rn, (w & 0xff) << 2, rt2 == PC)
        } else {
            exclusive_store(MemSize::Word, rt2, rt, 15, rn, (w & 0xff) << 2)
        };
    }
    let low = reg(w, 0);
    match (load, field(w, 4, 4)) {
        (true, 0 | 1) if field(w, 8, 8) == 0xf0 => Op::TableBranch { half: bit(w, 4), rn, rm: low },
        (true, 4) => exclusive_load(MemSize::Byte, rt, 15, rn, 0, rt2 == PC && low == PC),
        (true, 5) => exclusive_load(MemSize::Half, rt, 15, rn, 0, rt2 == PC && low == PC),
        (true, 7) => exclusive_load(MemSize::Double, rt, rt2, rn, 0, low == PC),
        (false, 4) if rt2 == PC => exclusive_store(MemSize::Byte, low, rt, 15, rn, 0),
        (false, 5) if rt2 == PC => exclusive_store(MemSize::Half, low, rt, 15, rn, 0),
        (false, 7) => exclusive_store(MemSize::Double, low, rt, rt2, rn, 0),
        _ => Op::Undefined,
    }
}

fn exclusive_load(size: MemSize, rt: Reg, rt2: Reg, rn: Reg, imm: u32, fixed: bool) -> Op {
    let double = size == MemSize::Double;
    if !fixed || rn == PC || rt == PC || rt == SP || (double && (rt2 == PC || rt2 == SP || rt == rt2)) {
        return Op::Undefined;
    }
    Op::LoadExclusive { size, rt, rt2, rn, imm }
}

fn exclusive_store(size: MemSize, rd: Reg, rt: Reg, rt2: Reg, rn: Reg, imm: u32) -> Op {
    let double = size == MemSize::Double;
    if rd == PC || rn == PC || rt == PC || rd == rn || rd == rt || rd == SP || rt == SP || (double && (rt2 == PC || rd == rt2 || rt2 == SP)) {
        return Op::Undefined;
    }
    Op::StoreExclusive { size, rd, rt, rt2, rn, imm }
}

pub(super) fn single(w: u32) -> Op {
    let (signed, add, load) = (bit(w, 24), bit(w, 23), bit(w, 20));
    let (rn, rt) = (reg(w, 16), reg(w, 12));
    let op = match (load, signed, field(w, 21, 2)) {
        (false, false, 0) => LoadStoreOp::Strb,
        (false, false, 1) => LoadStoreOp::Strh,
        (false, false, 2) => LoadStoreOp::Str,
        (true, false, 0) => LoadStoreOp::Ldrb,
        (true, false, 1) => LoadStoreOp::Ldrh,
        (true, false, 2) => LoadStoreOp::Ldr,
        (true, true, 0) => LoadStoreOp::Ldrsb,
        (true, true, 1) => LoadStoreOp::Ldrsh,
        _ => return Op::Undefined,
    };
    let preload = load && rt == PC && op != LoadStoreOp::Ldr;
    let access = |addr: Addressing, user: bool, hint: bool| {
        if hint && preload {
            Op::Hint(Hint::Preload)
        } else {
            Op::LoadStore { op, rt, addr, user }
        }
    };
    let imm = |offset: u32, add: bool, index: bool, writeback: bool| Addressing { rn, offset: Offset::Imm(offset), add, index, writeback };
    if load && rn == PC {
        return access(imm(w & 0xfff, add, true, false), false, true);
    }
    if add {
        return access(imm(w & 0xfff, true, true, false), false, true);
    }
    let imm8 = w & 0xff;
    match field(w, 6, 6) {
        0 => access(Addressing { rn, offset: Offset::Reg { rm: reg(w, 0), shift: Shift::Lsl, amount: field(w, 4, 2) as u8 }, add: true, index: true, writeback: false }, false, true),
        0b110000..=0b110011 => access(imm(imm8, false, true, false), false, true),
        0b111000..=0b111011 => access(imm(imm8, true, true, false), true, false),
        x if x & 0b100100 == 0b100100 => access(imm(imm8, bit(w, 9), bit(w, 10), true), false, false),
        _ => Op::Undefined,
    }
}

use crate::arm::ir::{NeonOp, Op};

const ELEMENT_TYPES: [(u8, u8, u8); 11] =
    [(1, 4, 1), (1, 4, 2), (4, 1, 1), (2, 2, 2), (1, 3, 1), (1, 3, 2), (3, 1, 1), (1, 1, 1), (1, 2, 1), (1, 2, 2), (2, 1, 1)];

fn field(w: u32, lo: u32, len: u32) -> u32 {
    (w >> lo) & ((1 << len) - 1)
}

fn bit(w: u32, n: u32) -> bool {
    (w >> n) & 1 != 0
}

pub fn decode_neon_load_store(w: u32) -> Op {
    let vd = (field(w, 12, 4) | field(w, 22, 1) << 4) as u8;
    let rn = field(w, 16, 4) as u8;
    let rm = field(w, 0, 4) as u8;
    let load = bit(w, 21);
    if !bit(w, 23) {
        return multiple(w, vd, rn, rm, load);
    }
    let size = field(w, 10, 2) as u8;
    if size == 3 {
        return all_lanes(w, vd, rn, rm, load);
    }
    let idx = field(w, 4, 4);
    let (index, step) = match size {
        0 => (field(w, 5, 3), 1),
        1 => (field(w, 6, 2), if bit(w, 5) { 2 } else { 1 }),
        _ => (field(w, 7, 1), if bit(w, 6) { 2 } else { 1 }),
    };
    let count = field(w, 8, 2) as u8 + 1;
    let undef = match count {
        1 => idx & (1 << size) != 0 || (size == 2 && (idx & 3 == 1 || idx & 3 == 2)),
        2 => size == 2 && idx & 2 != 0,
        3 => idx & 1 != 0 || (size == 2 && idx & 2 != 0),
        _ => size == 2 && idx & 3 == 3,
    };
    if undef || vd as u32 + step * (count as u32 - 1) > 31 {
        return Op::Undefined;
    }
    Op::Neon(NeonOp::Lane { load, size, count, step: step as u8, index: index as u8, vd, rn, rm })
}

fn multiple(w: u32, vd: u8, rn: u8, rm: u8, load: bool) -> Op {
    let op = field(w, 8, 4) as usize;
    let mut size = field(w, 6, 2) as u8;
    if op > 10 || (op & 0xc == 4 && bit(w, 5)) || (op & 0xc == 8 && field(w, 4, 2) == 3) {
        return Op::Undefined;
    }
    let (regs, interleave, spacing) = ELEMENT_TYPES[op];
    if size == 3 && (interleave | spacing) != 1 {
        return Op::Undefined;
    }
    if interleave == 1 {
        size = 3;
    }
    if vd as u32 + regs as u32 - 1 + spacing as u32 * (interleave as u32 - 1) > 31 {
        return Op::Unsupported;
    }
    Op::Neon(NeonOp::Elements { load, size, regs, interleave, spacing, vd, rn, rm })
}

fn all_lanes(w: u32, vd: u8, rn: u8, rm: u8, load: bool) -> Op {
    let a = bit(w, 4);
    if !load {
        return Op::Undefined;
    }
    let mut size = field(w, 6, 2) as u8;
    let count = field(w, 8, 2) as u8 + 1;
    if size == 3 {
        if count != 4 || !a {
            return Op::Undefined;
        }
        size = 2;
    }
    if (count == 1 && a && size == 0) || (count == 3 && a) {
        return Op::Undefined;
    }
    let step = if bit(w, 5) { 2 } else { 1 };
    let wide = count == 1 && step == 2;
    let last = vd as u32 + step as u32 * (count as u32 - 1) + wide as u32;
    if last > 31 {
        return Op::Unsupported;
    }
    Op::Neon(NeonOp::AllLanes { size, count, step, wide, vd, rn, rm })
}

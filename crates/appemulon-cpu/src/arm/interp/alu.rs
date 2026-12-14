use crate::arm::ir::{ParKind, ParOp, Shift};

#[inline]
pub fn shift_c(v: u32, shift: Shift, n: u32, carry: bool) -> (u32, bool) {
    if n == 0 && shift != Shift::Rrx {
        return (v, carry);
    }
    match shift {
        Shift::Lsl => match n {
            1..=31 => (v << n, (v >> (32 - n)) & 1 != 0),
            32 => (0, v & 1 != 0),
            _ => (0, false),
        },
        Shift::Lsr => match n {
            1..=31 => (v >> n, (v >> (n - 1)) & 1 != 0),
            32 => (0, v >> 31 != 0),
            _ => (0, false),
        },
        Shift::Asr => match n {
            1..=31 => (((v as i32) >> n) as u32, (v >> (n - 1)) & 1 != 0),
            _ => (((v as i32) >> 31) as u32, v >> 31 != 0),
        },
        Shift::Ror => {
            let r = v.rotate_right(n & 31);
            (r, r >> 31 != 0)
        }
        Shift::Rrx => ((carry as u32) << 31 | v >> 1, v & 1 != 0),
    }
}

#[inline]
pub fn add_with_carry(x: u32, y: u32, carry: bool) -> (u32, bool, bool) {
    let sum = x as u64 + y as u64 + carry as u64;
    let r = sum as u32;
    (r, sum >> 32 != 0, ((x ^ r) & (y ^ r)) >> 31 != 0)
}

pub fn signed_sat(v: i64, bits: u32) -> (u32, bool) {
    let max = (1i64 << (bits - 1)) - 1;
    let min = -(1i64 << (bits - 1));
    if v > max {
        (max as u32, true)
    } else if v < min {
        (min as u32, true)
    } else {
        (v as u32, false)
    }
}

pub fn unsigned_sat(v: i64, bits: u32) -> (u32, bool) {
    let max = (1i64 << bits) - 1;
    if v > max {
        (max as u32, true)
    } else if v < 0 {
        (0, true)
    } else {
        (v as u32, false)
    }
}

pub fn parallel(op: ParOp, kind: ParKind, a: u32, b: u32, ge: u8) -> (u32, u8) {
    let signed = matches!(kind, ParKind::S | ParKind::Q | ParKind::Sh);
    let (width, lanes) = if matches!(op, ParOp::Add8 | ParOp::Sub8) { (8, 4) } else { (16, 2) };
    let mask = (1u32 << width) - 1;
    let lane = |v: u32, i: u32| -> i64 {
        let x = (v >> (i * width)) & mask;
        if signed {
            (((x << (32 - width)) as i32) >> (32 - width)) as i64
        } else {
            x as i64
        }
    };
    let mut result = 0u32;
    let mut flags = 0u8;
    let ge_bits = 4 / lanes;
    for i in 0..lanes {
        let (x, y, sub) = match op {
            ParOp::Add16 | ParOp::Add8 => (lane(a, i), lane(b, i), false),
            ParOp::Sub16 | ParOp::Sub8 => (lane(a, i), lane(b, i), true),
            ParOp::Asx => (lane(a, i), lane(b, 1 - i), i == 0),
            ParOp::Sax => (lane(a, i), lane(b, 1 - i), i == 1),
        };
        let exact = if sub { x - y } else { x + y };
        let v = match kind {
            ParKind::S | ParKind::U => exact as u32,
            ParKind::Q => signed_sat(exact, width).0,
            ParKind::Uq => unsigned_sat(exact, width).0,
            ParKind::Sh | ParKind::Uh => (exact >> 1) as u32,
        };
        result |= (v & mask) << (i * width);
        let set = match kind {
            ParKind::S => exact >= 0,
            ParKind::U if sub => exact >= 0,
            ParKind::U => exact >= 1 << width,
            _ => false,
        };
        if set {
            flags |= ((1u8 << ge_bits) - 1) << (i * ge_bits);
        }
    }
    let ge = if matches!(kind, ParKind::S | ParKind::U) { flags } else { ge };
    (result, ge)
}

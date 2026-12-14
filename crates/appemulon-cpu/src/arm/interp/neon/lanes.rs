pub type Vec2 = [u64; 2];

#[inline(always)]
pub fn bits(size: u8) -> u32 {
    8 << size
}

#[inline(always)]
pub fn mask(size: u8) -> u64 {
    u64::MAX >> (64 - bits(size))
}

#[inline(always)]
pub fn count(size: u8, q: bool) -> usize {
    (if q { 16 } else { 8 }) >> size
}

#[inline(always)]
pub fn get(v: &Vec2, size: u8, i: usize) -> u64 {
    let per = 8 >> size;
    let w = v[i / per];
    if size == 3 {
        w
    } else {
        (w >> ((i % per) as u32 * bits(size))) & mask(size)
    }
}

#[inline(always)]
pub fn put(v: &mut Vec2, size: u8, i: usize, x: u64) {
    let per = 8 >> size;
    let w = &mut v[i / per];
    if size == 3 {
        *w = x;
    } else {
        let shift = (i % per) as u32 * bits(size);
        *w = (*w & !(mask(size) << shift)) | (x & mask(size)) << shift;
    }
}

#[inline(always)]
pub fn sext(x: u64, size: u8) -> i64 {
    let sh = 64 - bits(size);
    ((x << sh) as i64) >> sh
}

#[inline(always)]
pub fn value(x: u64, size: u8, unsigned: bool) -> i128 {
    if unsigned {
        x as i128
    } else {
        sext(x, size) as i128
    }
}

#[inline(always)]
pub fn trunc(v: i128, size: u8) -> u64 {
    v as u64 & mask(size)
}

#[inline(always)]
pub fn sat(v: i128, size: u8, unsigned: bool, qc: &mut bool) -> u64 {
    let e = bits(size);
    let (lo, hi) = if unsigned { (0, (1i128 << e) - 1) } else { (-(1i128 << (e - 1)), (1i128 << (e - 1)) - 1) };
    if v < lo {
        *qc = true;
        trunc(lo, size)
    } else if v > hi {
        *qc = true;
        trunc(hi, size)
    } else {
        trunc(v, size)
    }
}

#[inline(always)]
pub fn shift_amount(x: u64) -> i32 {
    x as u8 as i8 as i32
}

pub fn shift_plain(v: i128, s: i32, size: u8, unsigned: bool) -> i128 {
    let e = bits(size) as i32;
    if s >= 0 {
        if s < e {
            v << s
        } else {
            0
        }
    } else if unsigned {
        if -s < e {
            v >> -s
        } else {
            0
        }
    } else {
        v >> (-s).min(e - 1)
    }
}

pub fn shift_round(v: i128, s: i32, size: u8) -> i128 {
    let e = bits(size) as i32;
    if s >= 0 {
        if s < e {
            v << s
        } else {
            0
        }
    } else {
        let n = (-s).min(e + 1);
        (v + (1i128 << (n - 1))) >> n
    }
}

pub fn shift_sat(v: i128, s: i32, size: u8, unsigned: bool, round: bool, qc: &mut bool) -> u64 {
    let e = bits(size) as i32;
    if s >= e {
        sat(v.signum() << e, size, unsigned, qc)
    } else if s >= 0 {
        sat(v << s, size, unsigned, qc)
    } else if round {
        trunc(shift_round(v, s, size), size)
    } else {
        trunc(v >> (-s).min(e), size)
    }
}

pub fn doubling_high(a: u64, b: u64, size: u8, round: bool, qc: &mut bool) -> u64 {
    let e = bits(size);
    let p = 2 * sext(a, size) as i128 * sext(b, size) as i128 + if round { 1i128 << (e - 1) } else { 0 };
    sat(p >> e, size, false, qc)
}

pub fn poly_mul(a: u64, b: u64, width: u32) -> u64 {
    let mut r = 0u64;
    for i in 0..width {
        if (a >> i) & 1 != 0 {
            r ^= b << i;
        }
    }
    r
}

pub fn clz(x: u64, size: u8) -> u64 {
    (x.leading_zeros() - (64 - bits(size))) as u64
}

pub fn cls(x: u64, size: u8) -> u64 {
    let y = if sext(x, size) < 0 { !x & mask(size) } else { x };
    clz(y, size) - 1
}

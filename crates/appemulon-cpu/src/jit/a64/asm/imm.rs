pub fn bitmask(value: u64, wide: bool) -> Option<u32> {
    let v = if wide { value } else { (value & 0xffff_ffff) | value << 32 };
    if v == 0 || v == u64::MAX {
        return None;
    }
    let mut size = 64;
    while size > 2 {
        let half = size / 2;
        let mask = (1u64 << half) - 1;
        if v & mask != (v >> half) & mask {
            break;
        }
        size = half;
    }
    let mask = u64::MAX >> (64 - size);
    let element = v & mask;
    let ones = element.count_ones();
    let start = if element & 1 == 0 { element.trailing_zeros() } else { (64 - (!element & mask).leading_zeros()) % size };
    let run = u64::MAX >> (64 - ones);
    let rotated = if start == 0 { run } else { (run << start | run >> (size - start)) & mask };
    if rotated != element {
        return None;
    }
    let immr = (size - start) % size;
    let imms = (!(2 * size - 1) & 0x3f) | (ones - 1);
    let n = (size == 64) as u32;
    Some(n << 22 | immr << 16 | imms << 10)
}

pub fn add_sub(value: u32) -> Option<u32> {
    if value < 0x1000 {
        Some(value << 10)
    } else if value & 0xff00_0fff == 0 {
        Some(1 << 22 | (value >> 12) << 10)
    } else {
        None
    }
}

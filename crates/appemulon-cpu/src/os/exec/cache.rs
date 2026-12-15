use std::arch::asm;

fn line_sizes() -> (usize, usize) {
    let ctr: u64;
    unsafe { asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack, preserves_flags)) };
    decode_ctr(ctr)
}

fn decode_ctr(ctr: u64) -> (usize, usize) {
    (4 << ((ctr >> 16) & 15), 4 << (ctr & 15))
}

fn lines(start: usize, len: usize, line: usize) -> impl Iterator<Item = usize> {
    (start & !(line - 1)..start + len).step_by(line)
}

pub fn sync(at: *const u8, len: usize) {
    let (data, instruction) = line_sizes();
    unsafe {
        for a in lines(at as usize, len, data) {
            asm!("dc cvau, {}", in(reg) a, options(nostack, preserves_flags));
        }
        asm!("dsb ish", options(nostack, preserves_flags));
        for a in lines(at as usize, len, instruction) {
            asm!("ic ivau, {}", in(reg) a, options(nostack, preserves_flags));
        }
        asm!("dsb ish", "isb", options(nostack, preserves_flags));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_sizes_come_from_the_cache_type_register() {
        assert_eq!(decode_ctr(0x8444_c004), (64, 64));
        assert_eq!(decode_ctr(0x9444_c004), (64, 64));
        assert_eq!(decode_ctr(0x8445_8003), (128, 32));
        let (d, i) = line_sizes();
        assert!(d.is_power_of_two() && i.is_power_of_two() && d >= 16 && i >= 16);
    }

    #[test]
    fn every_touched_line_is_visited_once() {
        let visit = |s, l, n| lines(s, l, n).collect::<Vec<_>>();
        assert_eq!(visit(0x1000, 4, 64), [0x1000]);
        assert_eq!(visit(0x103c, 4, 64), [0x1000]);
        assert_eq!(visit(0x103c, 5, 64), [0x1000, 0x1040]);
        assert_eq!(visit(0x1040, 128, 64), [0x1040, 0x1080]);
        assert_eq!(visit(0x107f, 66, 64), [0x1040, 0x1080, 0x10c0]);
    }
}

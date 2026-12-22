use super::estimate::{recpe_u32, rsqrte_u32};
use super::*;

fn vfp(fpscr: u32) -> Fp {
    Fp::from_fpscr(fpscr)
}

#[test]
fn nan_operand_priority_follows_arm_rules() {
    let mut s = vfp(0);
    assert_eq!(s.add(0x7fc0_0001, 0x7f80_0002, &F32), 0x7fc0_0002);
    assert_eq!(s.flags, IOC);
    let mut s = vfp(0);
    assert_eq!(s.mul(0xffc0_0003, 0x7fc0_0004, &F32), 0xffc0_0003);
    assert_eq!(s.flags, 0);
    let mut s = vfp(0);
    assert_eq!(s.sub(0x3f80_0000, 0x7f80_0001, &F32), 0x7fc0_0001);
    assert_eq!(s.flags, IOC);
    let mut s = vfp(1 << 25);
    assert_eq!(s.div(0x7ff0_0000_0000_0001, 0x3ff0_0000_0000_0000, &F64), 0x7ff8_0000_0000_0000);
    assert_eq!(s.flags, IOC);
}

#[test]
fn flush_to_zero_raises_input_and_output_denormal_flags() {
    let mut s = vfp(1 << 24);
    assert_eq!(s.add(0x0000_0001, 0x3f80_0000, &F32), 0x3f80_0000);
    assert_eq!(s.flags, IDC);
    let mut s = vfp(1 << 24);
    assert_eq!(s.mul(0x0080_0000, 0x3f00_0000, &F32), 0);
    assert_eq!(s.flags, UFC);
    let mut s = vfp(0);
    assert_eq!(s.mul(0x0080_0000, 0x3f00_0000, &F32), 0x0040_0000);
    assert_eq!(s.flags, 0);
    let mut s = vfp(0);
    assert_eq!(s.mul(0x0080_0001, 0x3f00_0000, &F32), 0x0040_0000);
    assert_eq!(s.flags, UFC | IXC);
}

#[test]
fn conversions_saturate_and_flag_invalid() {
    let mut s = vfp(0);
    assert_eq!(s.float_to_int(0x5020_0000, &F32, Round::Zero, 0, i32::MIN as i64, i32::MAX as i64), i32::MAX as i64);
    assert_eq!(s.flags, IOC);
    let mut s = vfp(0);
    assert_eq!(s.float_to_uint(0xbf00_0000, &F32, Round::Zero, 0, u32::MAX as u64), 0);
    assert_eq!(s.flags, IXC);
    let mut s = vfp(0);
    assert_eq!(s.float_to_uint(0xbfc0_0000, &F32, Round::Zero, 0, u32::MAX as u64), 0);
    assert_eq!(s.flags, IOC);
    let mut s = vfp(0);
    assert_eq!(s.float_to_int(0x3fc0_0000, &F32, Round::Even, 0, i32::MIN as i64, i32::MAX as i64), 2);
    assert_eq!(s.flags, IXC);
    let mut s = vfp(0);
    assert_eq!(s.int_to_float(i32::MAX as i64, 0, &F32), 0x4f00_0000);
    assert_eq!(s.flags, IXC);
}

#[test]
fn reciprocal_estimates_match_the_architecture_tables() {
    let mut s = Fp::standard();
    assert_eq!(s.recpe(0x3f80_0000), 0x3f7f_8000);
    assert_eq!(s.recpe(0x4000_0000), 0x3eff_8000);
    assert_eq!(s.rsqrte(0x3f80_0000), 0x3f7f_8000);
    assert_eq!(s.rsqrte(0x4080_0000), 0x3eff_8000);
    assert_eq!(s.flags, 0);
    assert_eq!(s.recpe(0x8000_0000), 0xff80_0000);
    assert_eq!(s.flags, DZC);
    assert_eq!(recpe_u32(0x8000_0000), 0xff80_0000);
    assert_eq!(recpe_u32(0x7fff_ffff), 0xffff_ffff);
    assert_eq!(rsqrte_u32(0x4000_0000), 0xff80_0000);
    let mut s = Fp::standard();
    assert_eq!(s.recps(0x7f80_0000, 0x0000_0001), 0x4000_0000);
    assert_eq!(s.flags, IDC);
}

#[test]
fn rounding_modes_pick_the_right_neighbour() {
    let third = 0x3eaa_aaab;
    let one = 0x3f80_0000;
    let three = 0x4040_0000;
    for (mode, expected) in [(0, third), (1, third), (2, 0x3eaa_aaaa), (3, 0x3eaa_aaaa)] {
        let mut s = vfp(mode << 22);
        assert_eq!(s.div(one, three, &F32), expected, "mode {mode}");
        assert_eq!(s.flags, IXC);
    }
    let mut s = vfp(3 << 22);
    assert_eq!(s.mul(0x7f7f_ffff, 0x4000_0000, &F32), 0x7f7f_ffff);
    assert_eq!(s.flags, OFC | IXC);
    let mut s = vfp(2 << 22);
    assert_eq!(s.sub(one, one, &F32), 0x8000_0000);
}

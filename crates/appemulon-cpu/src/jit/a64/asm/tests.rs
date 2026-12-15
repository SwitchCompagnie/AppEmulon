use super::*;

type Case = (fn(&mut Asm), u32);

fn check(cases: &[Case]) {
    for (k, (emit, want)) in cases.iter().enumerate() {
        let mut a = Asm::new(0, false);
        emit(&mut a);
        assert_eq!(a.code.len(), 1, "case {k}");
        assert_eq!(a.code[0], *want, "case {k}: emitted {:08x}, assembler {want:08x}", a.code[0]);
    }
}

fn decode_bitmask(fields: u32, wide: bool) -> u64 {
    let (n, immr, imms) = ((fields >> 22) & 1, (fields >> 16) & 0x3f, (fields >> 10) & 0x3f);
    let size = 1u32 << (31 - (n << 6 | (!imms & 0x3f)).leading_zeros());
    let (r, s) = (immr & (size - 1), imms & (size - 1));
    let run = u64::MAX >> (63 - s);
    let element = if r == 0 { run } else { (run >> r | run << (size - r)) & u64::MAX >> (64 - size) };
    let whole = (0..64 / size).fold(0, |v, k| v | element << (k * size));
    if wide {
        whole
    } else {
        whole & 0xffff_ffff
    }
}

#[test]
fn every_bitmask_immediate_round_trips() {
    let mut wide = 0;
    let mut narrow = 0;
    for size in [2u32, 4, 8, 16, 32, 64] {
        for ones in 1..size {
            for r in 0..size {
                let mask = u64::MAX >> (64 - size);
                let run = u64::MAX >> (64 - ones);
                let element = if r == 0 { run } else { (run << r | run >> (size - r)) & mask };
                let v = (0..64 / size).fold(0, |v, k| v | element << (k * size));
                let fields = imm::bitmask(v, true).unwrap_or_else(|| panic!("{v:#x} is encodable"));
                assert_eq!(decode_bitmask(fields, true), v);
                wide += 1;
                if size <= 32 {
                    let fields = imm::bitmask(v & 0xffff_ffff, false).unwrap_or_else(|| panic!("{v:#x} is encodable"));
                    assert_eq!(fields >> 22 & 1, 0);
                    assert_eq!(decode_bitmask(fields, false), v & 0xffff_ffff);
                    narrow += 1;
                }
            }
        }
    }
    assert_eq!((wide, narrow), (5334, 1302));
}

#[test]
fn other_bitmasks_are_refused() {
    for v in [0, 0xffff_ffff, 5, 0x1234_5678, 0x8000_0005, 0x0101_0100] {
        assert_eq!(imm::bitmask(v, false), None, "{v:#x}");
    }
    for v in [0, u64::MAX, 0xffff_ffff_0000_0005, 0x1_0000_0002_0000] {
        assert_eq!(imm::bitmask(v, true), None, "{v:#x}");
    }
    let mut x = 0x9e37_79b9u32;
    for _ in 0..200_000 {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        if let Some(f) = imm::bitmask(x as u64, false) {
            assert_eq!(decode_bitmask(f, false), x as u64);
        }
    }
}

#[test]
fn addition_immediates_cover_both_shifts() {
    assert_eq!(imm::add_sub(0), Some(0));
    assert_eq!(imm::add_sub(0xfff), Some(0xfff << 10));
    assert_eq!(imm::add_sub(0x1000), Some(1 << 22 | 1 << 10));
    assert_eq!(imm::add_sub(0xfff000), Some(1 << 22 | 0xfff << 10));
    for v in [0x1001, 0x0100_0000, 0xffff_ffff] {
        assert_eq!(imm::add_sub(v), None);
    }
}

fn run_moves(code: &[u32]) -> u64 {
    let mut v = 0u64;
    for w in code {
        let wide = w >> 31 != 0;
        let (part, imm16) = ((w >> 21) & 3, (w >> 5 & 0xffff) as u64);
        match w >> 23 & 0x3f {
            0x25 if w >> 29 & 3 == 0 => v = !(imm16 << (16 * part)),
            0x25 if w >> 29 & 3 == 2 => v = imm16 << (16 * part),
            0x25 => v = v & !(0xffff << (16 * part)) | imm16 << (16 * part),
            _ => v = decode_bitmask(*w & 0x7f_fc00, wide),
        }
        if !wide {
            v &= 0xffff_ffff;
        }
    }
    v
}

#[test]
fn constants_take_the_shortest_sequence() {
    for (v, n) in [(0, 1), (0xffff, 1), (0x1_0000, 1), (0xffff_ffff, 1), (0xffff_1234, 1), (0x1234_ffff, 1), (0x00ff_ff00, 1), (0x1234_5678, 2)] {
        let mut a = Asm::new(0, false);
        a.mov_i(Gp(0), v);
        assert_eq!((run_moves(&a.code), a.code.len()), (v as u64, n), "{v:#x}");
    }
    for v in [1u64 << 40, 0x1234_5678_9abc_def0, 0xffff_0000_0000_ffff, 0x1234_0000_0000_5678, u64::MAX, 7] {
        let mut a = Asm::new(0, false);
        a.mov_i64(Gp(0), v);
        assert_eq!(run_moves(&a.code), v, "{v:#x}");
    }
}

fn words(code: Vec<u8>) -> Vec<u32> {
    code.chunks(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

#[test]
fn branches_reach_labels_in_both_directions() {
    let mut a = Asm::new(0x1000, false);
    let (back, ahead) = (a.label(), a.label());
    a.bind(back);
    a.b(ahead);
    a.b_if(Cond::Ne, back);
    a.cb(true, W::X, Gp(3), ahead);
    a.tb(true, Gp(4), 33, back);
    a.tb(false, Gp(4), 5, ahead);
    a.adr(Gp(16), back);
    a.b_abs(0x1000);
    a.bl_abs(0x2000);
    a.bind(ahead);
    a.cb(false, W::W, Gp(3), back);
    let want = [
        0x1400_0008, 0x54ff_ffe1, 0xb500_00c3, 0xb70f_ffa4, 0x3628_0084, 0x10ff_ff70, 0x17ff_fffa, 0x9400_03f9, 0x34ff_ff03,
    ];
    assert_eq!(words(a.finish().unwrap()), want);
}

#[test]
fn long_conditional_branches_go_through_an_unconditional_one() {
    let mut a = Asm::new(0, true);
    let l = a.label();
    a.b_if(Cond::Eq, l);
    a.cb(false, W::W, Gp(1), l);
    a.tb(true, Gp(1), 12, l);
    a.bind(l);
    assert_eq!(words(a.finish().unwrap()), [0x5400_0041, 0x1400_0005, 0x3500_0041, 0x1400_0003, 0x3660_0041, 0x1400_0001]);
}

#[test]
fn unreachable_labels_are_reported() {
    for (distance, emit, fits) in [
        (0x7ffc, (|a, l| a.tb(false, Gp(0), 0, l)) as fn(&mut Asm, Label), true),
        (0x8000, |a, l| a.tb(false, Gp(0), 0, l), false),
        (0xf_fffc, |a, l| a.b_if(Cond::Eq, l), true),
        (0x10_0000, |a, l| a.b_if(Cond::Eq, l), false),
        (0x10_0000, |a, l| a.b(l), true),
    ] {
        let mut a = Asm::new(0, false);
        let l = a.label();
        emit(&mut a, l);
        a.code.resize(distance / 4, 0xd503_201f);
        a.bind(l);
        assert_eq!(a.finish().is_ok(), fits, "{distance:#x}");
    }
}

#[test]
#[should_panic(expected = "out of range")]
fn patched_branches_never_wrap() {
    branch(0, 1 << 27);
}

#[test]
#[should_panic(expected = "stack pointer")]
fn immediate_additions_refuse_the_zero_register() {
    Asm::new(0, false).add_i(W::W, Gp(0), ZR, 1);
}

#[test]
fn data_processing_match_the_assembler() {
    check(&[
        (|a| a.add(W::W, Gp(1), Gp(2), Gp(3)), 0x0b03_0041),
        (|a| a.add(W::X, Gp(30), Gp(29), Operand(Gp(28), Shift::Lsl, 63)), 0x8b1c_ffbe),
        (|a| a.add(W::W, Gp(4), ZR, Gp(5)), 0x0b05_03e4),
        (|a| a.add_sub(Sum::Sub, W::W, Gp(7), ZR, Operand(Gp(8), Shift::Asr, 31)), 0x4b88_7fe7),
        (|a| a.add_sub(Sum::Adds, W::W, Gp(0), Gp(1), Operand(Gp(2), Shift::Lsr, 1)), 0x2b42_0420),
        (|a| a.add_sub(Sum::Subs, W::X, ZR, Gp(9), Gp(10)), 0xeb0a_013f),
        (|a| a.add_i(W::W, Gp(15), Gp(13), 0xfff), 0x113f_fdaf),
        (|a| a.add_i(W::X, Gp(27), Gp(24), 0xfff000), 0x917f_ff1b),
        (|a| a.sub_i(W::W, Gp(17), Gp(17), 1), 0x5100_0631),
        (|a| a.cmp_i(W::W, Gp(3), 0x1000), 0x7140_047f),
        (|a| a.mov_from_sp(Gp(29)), 0x9100_03fd),
        (|a| a.adc_sbc(false, false, Gp(1), Gp(2), Gp(3)), 0x1a03_0041),
        (|a| a.adc_sbc(true, true, Gp(1), ZR, Gp(3)), 0x7a03_03e1),
        (|a| a.logic(Logic::And, W::W, Gp(1), Gp(2), Operand(Gp(3), Shift::Ror, 5)), 0x0ac3_1441),
        (|a| a.logic(Logic::Bic, W::X, Gp(1), Gp(2), Gp(3)), 0x8a23_0041),
        (|a| a.logic(Logic::Orn, W::W, Gp(1), ZR, Gp(3)), 0x2a23_03e1),
        (|a| a.logic(Logic::Ands, W::W, ZR, Gp(2), Gp(3)), 0x6a03_005f),
        (|a| a.logic(Logic::Bics, W::W, Gp(14), Gp(2), Operand(Gp(3), Shift::Lsr, 31)), 0x6a63_7c4e),
        (|a| a.orr(W::X, Gp(15), Gp(1), Operand(Gp(2), Shift::Lsl, 32)), 0xaa02_802f),
        (|a| a.eor(W::W, Gp(17), Gp(17), Gp(15)), 0x4a0f_0231),
        (|a| a.mov(W::W, Gp(5), Gp(6)), 0x2a06_03e5),
        (|a| a.mov(W::X, Gp(5), ZR), 0xaa1f_03e5),
        (|a| a.and_i(W::W, Gp(1), Gp(2), 0xffff_0000), 0x1210_3c41),
        (|a| a.and_i(W::X, Gp(1), Gp(2), 0xffff_fffe), 0x927f_7841),
        (|a| a.orr_i(W::X, Gp(1), Gp(1), 1 << 32), 0xb260_0021),
        (|a| a.orr_i(W::W, Gp(1), ZR, 0x5555_5555), 0x3200_f3e1),
        (|a| a.and_i(W::W, Gp(9), Gp(10), 0x8000_0001), 0x1201_0549),
        (|a| a.and_i(W::X, Gp(9), Gp(10), 0xe0e0_e0e0_e0e0_e0e0), 0x9203_c949),
        (|a| a.movz(W::W, Gp(16), 1, 0x300), 0x52a0_6010),
        (|a| a.movk(W::X, Gp(22), 2, 8), 0xf2c0_0116),
        (|a| a.extract(false, W::W, Gp(1), Gp(2), 3, 7), 0x5303_2441),
        (|a| a.extract(true, W::W, Gp(1), Gp(2), 0, 16), 0x1300_3c41),
        (|a| a.extract(true, W::X, Gp(1), Gp(2), 0, 32), 0x9340_7c41),
        (|a| a.bfi(W::W, Gp(26), Gp(16), 30, 2), 0x3302_061a),
        (|a| a.bfi(W::X, Gp(16), Gp(2), 32, 1), 0xb360_0050),
        (|a| a.bfi(W::W, Gp(1), ZR, 4, 8), 0x331c_1fe1),
        (|a| a.bfi(W::W, Gp(1), Gp(2), 0, 32), 0x3300_7c41),
        (|a| a.shift_i(Shift::Lsl, W::W, Gp(1), Gp(2), 31), 0x5301_0041),
        (|a| a.shift_i(Shift::Lsl, W::X, Gp(1), Gp(2), 1), 0xd37f_f841),
        (|a| a.shift_i(Shift::Lsr, W::X, Gp(1), Gp(2), 32), 0xd360_fc41),
        (|a| a.shift_i(Shift::Asr, W::W, Gp(1), Gp(2), 31), 0x131f_7c41),
        (|a| a.shift_i(Shift::Ror, W::W, Gp(1), Gp(2), 8), 0x1382_2041),
        (|a| a.extr(W::W, Gp(1), Gp(2), Gp(3), 1), 0x1383_0441),
        (|a| a.extr(W::X, Gp(1), Gp(2), Gp(3), 63), 0x93c3_fc41),
        (|a| a.shift_r(Shift::Lsl, W::X, Gp(1), Gp(2), Gp(3)), 0x9ac3_2041),
        (|a| a.shift_r(Shift::Lsr, W::W, Gp(1), Gp(2), Gp(3)), 0x1ac3_2441),
        (|a| a.shift_r(Shift::Asr, W::X, Gp(1), Gp(2), Gp(3)), 0x9ac3_2841),
        (|a| a.shift_r(Shift::Ror, W::W, Gp(1), Gp(2), Gp(3)), 0x1ac3_2c41),
        (|a| a.div(true, Gp(1), Gp(2), Gp(3)), 0x1ac3_0c41),
        (|a| a.div(false, Gp(1), Gp(2), Gp(3)), 0x1ac3_0841),
        (|a| a.csel(Cond::Ls, W::W, Gp(17), Gp(17), Gp(15)), 0x1a8f_9231),
        (|a| a.cset(Cond::Ne, Gp(30)), 0x1a9f_07fe),
        (|a| a.rev(Gp(1), Gp(2)), 0x5ac0_0841),
        (|a| a.rev16(Gp(1), Gp(2)), 0x5ac0_0441),
        (|a| a.clz(Gp(1), Gp(2)), 0x5ac0_1041),
        (|a| a.madd(false, Gp(1), Gp(2), Gp(3), ZR), 0x1b03_7c41),
        (|a| a.madd(true, Gp(1), Gp(2), Gp(3), Gp(4)), 0x1b03_9041),
        (|a| a.madd_long(true, false, Gp(1), Gp(2), Gp(3), ZR), 0x9b23_7c41),
        (|a| a.madd_long(false, false, Gp(1), Gp(2), Gp(3), Gp(4)), 0x9ba3_1041),
        (|a| a.madd_long(true, true, Gp(1), Gp(2), Gp(3), Gp(4)), 0x9b23_9041),
        (|a| a.mrs(Gp(26), Sys::Nzcv), 0xd53b_421a),
        (|a| a.msr(Sys::Nzcv, Gp(26)), 0xd51b_421a),
        (|a| a.mrs(Gp(17), Sys::Fpcr), 0xd53b_4411),
        (|a| a.msr(Sys::Fpcr, Gp(16)), 0xd51b_4410),
        (|a| a.mrs(Gp(16), Sys::Fpsr), 0xd53b_4430),
        (|a| a.msr(Sys::Fpsr, ZR), 0xd51b_443f),
        (|a| a.br(Gp(17)), 0xd61f_0220),
        (|a| a.blr(Gp(16)), 0xd63f_0200),
        (|a| a.ret(Gp(30)), 0xd65f_03c0),
        (|a| a.ret(Gp(17)), 0xd65f_0220),
    ]);
}

#[test]
fn memory_match_the_assembler() {
    check(&[
        (|a| a.ldr(Width::B, Gp(16), Gp(25), 0), 0x3940_0330),
        (|a| a.ldr(Width::H, Gp(1), Gp(23), 8190), 0x797f_fee1),
        (|a| a.ldr(Width::W, Gp(1), Gp(23), 16380), 0xb97f_fee1),
        (|a| a.ldr(Width::X, Gp(1), Gp(24), 32760), 0xf97f_ff01),
        (|a| a.str(Width::B, Gp(1), Gp(23), 4095), 0x393f_fee1),
        (|a| a.str(Width::X, ZR, Gp(23), 8), 0xf900_06ff),
        (|a| a.mem(Width::B, true, true, Gp(1), Gp(2), 3), 0x39c0_0c41),
        (|a| a.mem(Width::H, true, true, Gp(1), Gp(2), 6), 0x79c0_0c41),
        (|a| a.mem_idx(Width::W, true, false, Gp(1), Gp(16), Gp(13)), 0xb86d_4a01),
        (|a| a.mem_idx(Width::B, false, false, Gp(1), Gp(16), Gp(13)), 0x382d_4a01),
        (|a| a.mem_idx(Width::H, true, true, Gp(1), Gp(16), Gp(13)), 0x78ed_4a01),
        (|a| a.ldr_table(Gp(16), Gp(27), Gp(16)), 0xf870_5b70),
        (|a| a.pair(W::W, true, Gp(1), Gp(2), Gp(16), 252), 0x295f_8a01),
        (|a| a.pair(W::W, false, Gp(1), ZR, Gp(16), -256), 0x2920_7e01),
        (|a| a.pair(W::X, true, Gp(1), Gp(2), Gp(16), 504), 0xa95f_8a01),
        (|a| a.sp_pair(false, Gp(19), Gp(20), 16), 0xa901_53f3),
        (|a| a.sp_pair(true, Gp(27), Gp(28), 80), 0xa945_73fb),
        (|a| a.push_frame(Gp(29), LR, 112), 0xa9b9_7bfd),
        (|a| a.pop_frame(Gp(29), LR, 112), 0xa8c7_7bfd),
        (|a| a.sp_mem(false, LR, 96), 0xf900_33fe),
        (|a| a.sp_mem(true, Gp(17), 96), 0xf940_33f1),
        (|a| a.v_mem(4, true, Vr(16), Gp(23), 204), 0xbd40_cef0),
        (|a| a.v_mem(8, false, Vr(16), Gp(23), 328), 0xfd00_a6f0),
        (|a| a.v_mem(16, true, Vr(31), Gp(23), 320), 0x3dc0_52ff),
        (|a| a.v_mem(16, false, Vr(31), Gp(16), 8), 0x3c80_821f),
        (|a| a.v_mem(8, true, Vr(31), Gp(16), 124), 0xfc47_c21f),
        (|a| a.v_mem_idx(4, true, Vr(16), Gp(16), Gp(1)), 0xbc61_4a10),
        (|a| a.v_mem_idx(8, false, Vr(16), Gp(16), Gp(1)), 0xfc21_4a10),
        (|a| a.v_pair(4, true, Vr(16), Vr(17), Gp(16), 60), 0x2d47_c610),
        (|a| a.v_pair(8, false, Vr(16), Vr(17), Gp(23), 312), 0x6d13_c6f0),
        (|a| a.v_pair(16, true, Vr(16), Vr(17), Gp(16), 96), 0xad43_4610),
        (|a| a.ld1_dup(Arr { q: true, size: 1 }, Vr(1), Gp(16)), 0x4d40_c601),
        (|a| a.ld1_dup(Arr { q: false, size: 2 }, Vr(1), Gp(16)), 0x0d40_ca01),
    ]);
}

#[test]
fn scalar_floats_match_the_assembler() {
    check(&[
        (|a| a.fp_bin(FpBin::ADD, false, Vr(16), Vr(17), Vr(18)), 0x1e32_2a30),
        (|a| a.fp_bin(FpBin::SUB, true, Vr(16), Vr(17), Vr(18)), 0x1e72_3a30),
        (|a| a.fp_bin(FpBin::MUL, false, Vr(16), Vr(17), Vr(18)), 0x1e32_0a30),
        (|a| a.fp_bin(FpBin::NMUL, true, Vr(16), Vr(17), Vr(18)), 0x1e72_8a30),
        (|a| a.fp_bin(FpBin::DIV, false, Vr(16), Vr(17), Vr(18)), 0x1e32_1a30),
        (|a| a.fp_un(FpUn::MOV, true, Vr(1), Vr(31)), 0x1e60_43e1),
        (|a| a.fp_un(FpUn::ABS, false, Vr(1), Vr(31)), 0x1e20_c3e1),
        (|a| a.fp_un(FpUn::NEG, true, Vr(1), Vr(31)), 0x1e61_43e1),
        (|a| a.fp_un(FpUn::SQRT, false, Vr(1), Vr(31)), 0x1e21_c3e1),
        (|a| a.fp_un(FpUn::ROUND_CURRENT, true, Vr(1), Vr(31)), 0x1e67_c3e1),
        (|a| a.fcvt(true, Vr(1), Vr(31)), 0x1e22_c3e1),
        (|a| a.fcvt(false, Vr(1), Vr(31)), 0x1e62_43e1),
        (|a| a.fcmp(false, false, Vr(1), Some(Vr(2))), 0x1e22_2020),
        (|a| a.fcmp(true, true, Vr(1), Some(Vr(2))), 0x1e62_2030),
        (|a| a.fcmp(false, true, Vr(1), None), 0x1e60_2028),
        (|a| a.fcmp(true, false, Vr(1), None), 0x1e20_2038),
        (|a| a.single_from_int(false, Vr(1), Vr(2)), 0x5e21_d841),
        (|a| a.single_from_int(true, Vr(1), Vr(2)), 0x7e21_d841),
        (|a| a.single_to_int(false, Vr(1), Vr(2)), 0x5ea1_b841),
        (|a| a.single_to_int(true, Vr(1), Vr(2)), 0x7ea1_b841),
        (|a| a.double_from_int(false, Vr(1), Gp(16)), 0x1e62_0201),
        (|a| a.double_from_int(true, Vr(1), Gp(16)), 0x1e63_0201),
        (|a| a.double_to_int(false, Gp(16), Vr(1)), 0x1e78_0030),
        (|a| a.double_to_int(true, Gp(16), Vr(1)), 0x1e79_0030),
        (|a| a.fmov_to_core(W::W, Gp(3), Vr(17)), 0x1e26_0223),
        (|a| a.fmov_to_core(W::X, Gp(3), Vr(17)), 0x9e66_0223),
        (|a| a.fmov_from_core(W::W, Vr(17), ZR), 0x1e27_03f1),
        (|a| a.fmov_from_core(W::X, Vr(17), Gp(3)), 0x9e67_0071),
    ]);
}

#[test]
fn vectors_match_the_assembler() {
    check(&[
        (|a| a.same(Same::ADD, Arr { q: true, size: 3 }, Vr(16), Vr(17), Vr(31)), 0x4eff_8630),
        (|a| a.same(Same::ADD, Arr { q: false, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x0e3f_8630),
        (|a| a.same(Same::SUB, Arr { q: true, size: 1 }, Vr(16), Vr(17), Vr(31)), 0x6e7f_8630),
        (|a| a.same(Same::TST, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x0ebf_8e30),
        (|a| a.same(Same::CMEQ, Arr { q: true, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_8e30),
        (|a| a.same(Same::MLA, Arr { q: true, size: 1 }, Vr(16), Vr(17), Vr(31)), 0x4e7f_9630),
        (|a| a.same(Same::MLS, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x2ebf_9630),
        (|a| a.same(Same::MUL, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x4ebf_9e30),
        (|a| a.same(Same::PMUL, Arr { q: true, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_9e30),
        (|a| a.same(Same::ADDP, Arr { q: false, size: 1 }, Vr(16), Vr(17), Vr(31)), 0x0e7f_be30),
        (|a| a.same(Same::AND, Arr { q: true, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x4e3f_1e30),
        (|a| a.same(Same::BIC, Arr { q: false, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x0e7f_1e30),
        (|a| a.same(Same::ORR, Arr { q: true, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x4ebf_1e30),
        (|a| a.same(Same::ORN, Arr { q: false, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x0eff_1e30),
        (|a| a.same(Same::EOR, Arr { q: true, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_1e30),
        (|a| a.same(Same::BSL, Arr { q: false, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x2e7f_1e30),
        (|a| a.same(Same::BIT, Arr { q: true, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x6ebf_1e30),
        (|a| a.same(Same::BIF, Arr { q: false, size: 0 }, Vr(16), Vr(17), Vr(31)), 0x2eff_1e30),
        (|a| a.same(Same::FADD, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x4e3f_d630),
        (|a| a.same(Same::FSUB, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x0ebf_d630),
        (|a| a.same(Same::FADDP, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_d630),
        (|a| a.same(Same::FABD, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x2ebf_d630),
        (|a| a.same(Same::FMUL, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_de30),
        (|a| a.same(Same::FCMEQ, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x0e3f_e630),
        (|a| a.same(Same::FCMGE, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_e630),
        (|a| a.same(Same::FCMGT, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x2ebf_e630),
        (|a| a.same(Same::FACGE, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_ee30),
        (|a| a.same(Same::FACGT, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x2ebf_ee30),
        (|a| a.same(Same::FMAX, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x4e3f_f630),
        (|a| a.same(Same::FMIN, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x0ebf_f630),
        (|a| a.same(Same::FMAXP, Arr { q: true, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x6e3f_f630),
        (|a| a.same(Same::FMINP, Arr { q: false, size: 2 }, Vr(16), Vr(17), Vr(31)), 0x2ebf_f630),
        (|a| a.same(Same::int(false, 6), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_3441),
        (|a| a.same(Same::int(true, 6), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_3441),
        (|a| a.same(Same::int(false, 7), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_3c41),
        (|a| a.same(Same::int(true, 7), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_3c41),
        (|a| a.same(Same::int(false, 12), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_6441),
        (|a| a.same(Same::int(true, 12), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_6441),
        (|a| a.same(Same::int(false, 13), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_6c41),
        (|a| a.same(Same::int(true, 13), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_6c41),
        (|a| a.same(Same::int(false, 1), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_0c41),
        (|a| a.same(Same::int(true, 1), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_0c41),
        (|a| a.same(Same::int(false, 5), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_2c41),
        (|a| a.same(Same::int(true, 5), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_2c41),
        (|a| a.same(Same::int(false, 0), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_0441),
        (|a| a.same(Same::int(true, 2), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_1441),
        (|a| a.same(Same::int(true, 4), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_2441),
        (|a| a.same(Same::int(false, 8), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_4441),
        (|a| a.same(Same::int(true, 9), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_4c41),
        (|a| a.same(Same::int(false, 10), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_5441),
        (|a| a.same(Same::int(true, 11), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_5c41),
        (|a| a.same(Same::int(false, 14), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_7441),
        (|a| a.same(Same::int(true, 15), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_7c41),
        (|a| a.same(Same::int(false, 20), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x4e63_a441),
        (|a| a.same(Same::int(true, 21), Arr { q: true, size: 1 }, Vr(1), Vr(2), Vr(3)), 0x6e63_ac41),
        (|a| a.misc(Misc::REV64, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_0be1),
        (|a| a.misc(Misc::REV32, Arr { q: false, size: 1 }, Vr(1), Vr(31)), 0x2e60_0be1),
        (|a| a.misc(Misc::REV16, Arr { q: true, size: 0 }, Vr(1), Vr(31)), 0x4e20_1be1),
        (|a| a.misc(Misc::CLS, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_4be1),
        (|a| a.misc(Misc::CLZ, Arr { q: false, size: 0 }, Vr(1), Vr(31)), 0x2e20_4be1),
        (|a| a.misc(Misc::CNT, Arr { q: true, size: 0 }, Vr(1), Vr(31)), 0x4e20_5be1),
        (|a| a.misc(Misc::NOT, Arr { q: true, size: 0 }, Vr(1), Vr(31)), 0x6e20_5be1),
        (|a| a.misc(Misc::SQABS, Arr { q: true, size: 1 }, Vr(1), Vr(31)), 0x4e60_7be1),
        (|a| a.misc(Misc::SQNEG, Arr { q: true, size: 1 }, Vr(1), Vr(31)), 0x6e60_7be1),
        (|a| a.misc(Misc::CMGT0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_8be1),
        (|a| a.misc(Misc::CMGE0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x6ea0_8be1),
        (|a| a.misc(Misc::CMEQ0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_9be1),
        (|a| a.misc(Misc::CMLE0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x6ea0_9be1),
        (|a| a.misc(Misc::CMLT0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_abe1),
        (|a| a.misc(Misc::ABS, Arr { q: true, size: 0 }, Vr(1), Vr(31)), 0x4e20_bbe1),
        (|a| a.misc(Misc::NEG, Arr { q: false, size: 1 }, Vr(1), Vr(31)), 0x2e60_bbe1),
        (|a| a.misc(Misc::FCMGT0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_cbe1),
        (|a| a.misc(Misc::FCMGE0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x6ea0_cbe1),
        (|a| a.misc(Misc::FCMEQ0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_dbe1),
        (|a| a.misc(Misc::FCMLE0, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x6ea0_dbe1),
        (|a| a.misc(Misc::FCMLT0, Arr { q: false, size: 2 }, Vr(1), Vr(31)), 0x0ea0_ebe1),
        (|a| a.misc(Misc::FABS, Arr { q: true, size: 2 }, Vr(1), Vr(31)), 0x4ea0_fbe1),
        (|a| a.misc(Misc::FNEG, Arr { q: false, size: 2 }, Vr(1), Vr(31)), 0x2ea0_fbe1),
        (|a| a.misc(Misc::to_int(false), Arr { q: true, size: 2 }, Vr(1), Vr(2)), 0x4ea1_b841),
        (|a| a.misc(Misc::to_int(true), Arr { q: false, size: 2 }, Vr(1), Vr(2)), 0x2ea1_b841),
        (|a| a.misc(Misc::from_int(false), Arr { q: false, size: 2 }, Vr(1), Vr(2)), 0x0e21_d841),
        (|a| a.misc(Misc::from_int(true), Arr { q: true, size: 2 }, Vr(1), Vr(2)), 0x6e21_d841),
        (|a| a.by_element(false, 9, Arr { q: true, size: 2 }, Vr(1), Vr(2), Vr(31)), 0x4f9f_9041),
        (|a| a.permute(Perm::Trn1, Arr { q: false, size: 2 }, Vr(1), Vr(2), Vr(3)), 0x0e83_2841),
        (|a| a.permute(Perm::Trn2, Arr { q: true, size: 0 }, Vr(1), Vr(2), Vr(3)), 0x4e03_6841),
        (|a| a.dup_core(Arr { q: true, size: 3 }, Vr(1), Gp(16)), 0x4e08_0e01),
        (|a| a.dup_core(Arr { q: false, size: 0 }, Vr(1), ZR), 0x0e01_0fe1),
        (|a| a.dup_lane(Arr { q: true, size: 0 }, Vr(1), Vr(2), 7), 0x4e0f_0441),
        (|a| a.dup_lane(Arr { q: false, size: 2 }, Vr(1), Vr(2), 1), 0x0e0c_0441),
        (|a| a.zero(Vr(5)), 0x6f00_e405),
    ]);
}

#[test]
fn vector_arithmetic_match_the_assembler() {
    check(&[
        (|a| a.same(Same::PMUL, Arr { q: true, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x6e3f_9e41),
        (|a| a.same(Same::ADDP, Arr { q: true, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x4e3f_be41),
        (|a| a.same(Same::ADDP, Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x4e7f_be41),
        (|a| a.same(Same::ADDP, Arr { q: true, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x4ebf_be41),
        (|a| a.same(Same::UMAX, Arr { q: true, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x6e3f_6641),
        (|a| a.same(Same::UMAX, Arr { q: true, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x6ebf_6641),
        (|a| a.same(Same::UMAXP, Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x6e7f_a641),
        (|a| a.same(Same::UMAXP, Arr { q: true, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x6ebf_a641),
        (|a| a.same(Same::FABD, Arr { q: false, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x2ebf_d641),
        (|a| a.same(Same::FABD, Arr { q: true, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x6ebf_d641),
        (|a| a.same(Same::FMAXP, Arr { q: false, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x2e3f_f641),
        (|a| a.same(Same::FMAXP, Arr { q: true, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x6e3f_f641),
        (|a| a.same(Same::FMINP, Arr { q: false, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x2ebf_f641),
        (|a| a.same(Same::FMINP, Arr { q: true, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x6ebf_f641),
        (|a| a.same(Same::int(false, 0), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_0641),
        (|a| a.same(Same::int(true, 0), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_0641),
        (|a| a.same(Same::int(false, 2), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_1641),
        (|a| a.same(Same::int(true, 2), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_1641),
        (|a| a.same(Same::int(false, 4), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_2641),
        (|a| a.same(Same::int(true, 4), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_2641),
        (|a| a.same(Same::int(false, 8), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_4641),
        (|a| a.same(Same::int(true, 8), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_4641),
        (|a| a.same(Same::int(false, 9), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_4e41),
        (|a| a.same(Same::int(true, 9), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_4e41),
        (|a| a.same(Same::int(false, 10), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_5641),
        (|a| a.same(Same::int(true, 10), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_5641),
        (|a| a.same(Same::int(false, 11), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_5e41),
        (|a| a.same(Same::int(true, 11), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_5e41),
        (|a| a.same(Same::int(false, 14), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_7641),
        (|a| a.same(Same::int(true, 14), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_7641),
        (|a| a.same(Same::int(false, 15), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_7e41),
        (|a| a.same(Same::int(true, 15), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_7e41),
        (|a| a.same(Same::int(false, 20), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_a641),
        (|a| a.same(Same::int(true, 20), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_a641),
        (|a| a.same(Same::int(false, 21), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x0e7f_ae41),
        (|a| a.same(Same::int(true, 21), Arr { q: false, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x2e7f_ae41),
        (|a| a.same(Same::int(false, 22), Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x4e7f_b641),
        (|a| a.same(Same::int(true, 22), Arr { q: false, size: 2 }, Vr(1), Vr(18), Vr(31)), 0x2ebf_b641),
        (|a| a.same(Same::int(false, 1), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_0e41),
        (|a| a.same(Same::int(true, 1), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_0e41),
        (|a| a.same(Same::int(false, 5), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_2e41),
        (|a| a.same(Same::int(true, 5), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_2e41),
        (|a| a.same(Same::int(false, 8), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_4641),
        (|a| a.same(Same::int(true, 8), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_4641),
        (|a| a.same(Same::int(false, 9), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_4e41),
        (|a| a.same(Same::int(true, 9), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_4e41),
        (|a| a.same(Same::int(false, 10), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_5641),
        (|a| a.same(Same::int(true, 10), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_5641),
        (|a| a.same(Same::int(false, 11), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_5e41),
        (|a| a.same(Same::int(true, 11), Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_5e41),
        (|a| a.same(Same::ADD, Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x5eff_8641),
        (|a| a.same(Same::SUB, Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x7eff_8641),
        (|a| a.same(Same::AND, Arr { q: false, size: 3 }, Vr(1), Vr(18), Vr(31)), 0x0e3f_1e41),
    ]);
}

#[test]
fn long_and_narrowing_match_the_assembler() {
    check(&[
        (|a| a.long(false, 0, 0, Vr(1), Vr(18), Vr(31)), 0x0e3f_0241),
        (|a| a.long(true, 0, 1, Vr(1), Vr(18), Vr(31)), 0x2e7f_0241),
        (|a| a.long(false, 2, 2, Vr(1), Vr(18), Vr(31)), 0x0ebf_2241),
        (|a| a.long(true, 2, 0, Vr(1), Vr(18), Vr(31)), 0x2e3f_2241),
        (|a| a.long(false, 5, 2, Vr(1), Vr(18), Vr(31)), 0x0ebf_5241),
        (|a| a.long(true, 5, 0, Vr(1), Vr(18), Vr(31)), 0x2e3f_5241),
        (|a| a.long(false, 7, 1, Vr(1), Vr(18), Vr(31)), 0x0e7f_7241),
        (|a| a.long(true, 7, 2, Vr(1), Vr(18), Vr(31)), 0x2ebf_7241),
        (|a| a.long(false, 8, 2, Vr(1), Vr(18), Vr(31)), 0x0ebf_8241),
        (|a| a.long(true, 8, 0, Vr(1), Vr(18), Vr(31)), 0x2e3f_8241),
        (|a| a.long(false, 10, 1, Vr(1), Vr(18), Vr(31)), 0x0e7f_a241),
        (|a| a.long(true, 10, 2, Vr(1), Vr(18), Vr(31)), 0x2ebf_a241),
        (|a| a.long(false, 12, 0, Vr(1), Vr(18), Vr(31)), 0x0e3f_c241),
        (|a| a.long(true, 12, 1, Vr(1), Vr(18), Vr(31)), 0x2e7f_c241),
        (|a| a.long(false, 1, 1, Vr(1), Vr(18), Vr(31)), 0x0e7f_1241),
        (|a| a.long(true, 1, 1, Vr(1), Vr(18), Vr(31)), 0x2e7f_1241),
        (|a| a.long(false, 3, 1, Vr(1), Vr(18), Vr(31)), 0x0e7f_3241),
        (|a| a.long(true, 3, 1, Vr(1), Vr(18), Vr(31)), 0x2e7f_3241),
        (|a| a.long(false, 9, 2, Vr(1), Vr(18), Vr(31)), 0x0ebf_9241),
        (|a| a.long(false, 11, 2, Vr(1), Vr(18), Vr(31)), 0x0ebf_b241),
        (|a| a.long(false, 13, 2, Vr(1), Vr(18), Vr(31)), 0x0ebf_d241),
        (|a| a.long(false, 14, 0, Vr(1), Vr(18), Vr(31)), 0x0e3f_e241),
        (|a| a.long(false, 4, 1, Vr(1), Vr(18), Vr(31)), 0x0e7f_4241),
        (|a| a.long(true, 4, 1, Vr(1), Vr(18), Vr(31)), 0x2e7f_4241),
        (|a| a.long(false, 6, 1, Vr(1), Vr(18), Vr(31)), 0x0e7f_6241),
        (|a| a.long(true, 6, 1, Vr(1), Vr(18), Vr(31)), 0x2e7f_6241),
    ]);
}

#[test]
fn vector_shifts_match_the_assembler() {
    check(&[
        (|a| a.shift_right(false, 0, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x4f0f_0641),
        (|a| a.shift_right(false, 0, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x5f40_0641),
        (|a| a.shift_right(false, 0, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x4f5f_0641),
        (|a| a.shift_right(true, 0, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x6f0f_0641),
        (|a| a.shift_right(true, 0, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x7f40_0641),
        (|a| a.shift_right(true, 0, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x6f5f_0641),
        (|a| a.shift_right(false, 2, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x4f0f_1641),
        (|a| a.shift_right(false, 2, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x5f40_1641),
        (|a| a.shift_right(false, 2, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x4f5f_1641),
        (|a| a.shift_right(true, 2, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x6f0f_1641),
        (|a| a.shift_right(true, 2, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x7f40_1641),
        (|a| a.shift_right(true, 2, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x6f5f_1641),
        (|a| a.shift_right(false, 4, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x4f0f_2641),
        (|a| a.shift_right(false, 4, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x5f40_2641),
        (|a| a.shift_right(false, 4, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x4f5f_2641),
        (|a| a.shift_right(true, 4, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x6f0f_2641),
        (|a| a.shift_right(true, 4, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x7f40_2641),
        (|a| a.shift_right(true, 4, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x6f5f_2641),
        (|a| a.shift_right(false, 6, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x4f0f_3641),
        (|a| a.shift_right(false, 6, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x5f40_3641),
        (|a| a.shift_right(false, 6, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x4f5f_3641),
        (|a| a.shift_right(true, 6, Arr { q: true, size: 0 }, Vr(1), Vr(18), 1), 0x6f0f_3641),
        (|a| a.shift_right(true, 6, Arr { q: false, size: 3 }, Vr(1), Vr(18), 64), 0x7f40_3641),
        (|a| a.shift_right(true, 6, Arr { q: true, size: 3 }, Vr(1), Vr(18), 33), 0x6f5f_3641),
        (|a| a.shift_right(true, 8, Arr { q: false, size: 2 }, Vr(1), Vr(18), 32), 0x2f20_4641),
        (|a| a.shift_right(true, 8, Arr { q: false, size: 3 }, Vr(1), Vr(18), 1), 0x7f7f_4641),
        (|a| a.shift_left(false, 10, Arr { q: true, size: 1 }, Vr(1), Vr(18), 15), 0x4f1f_5641),
        (|a| a.shift_left(false, 10, Arr { q: false, size: 3 }, Vr(1), Vr(18), 63), 0x5f7f_5641),
        (|a| a.shift_left(true, 10, Arr { q: true, size: 2 }, Vr(1), Vr(18), 0), 0x6f20_5641),
        (|a| a.shift_left(true, 12, Arr { q: false, size: 0 }, Vr(1), Vr(18), 7), 0x2f0f_6641),
        (|a| a.shift_left(false, 14, Arr { q: true, size: 3 }, Vr(1), Vr(18), 5), 0x4f45_7641),
        (|a| a.shift_left(true, 14, Arr { q: false, size: 3 }, Vr(1), Vr(18), 5), 0x7f45_7641),
        (|a| a.shift_right(false, 16, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x0f10_8641),
        (|a| a.shift_right(false, 16, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x0f3f_8641),
        (|a| a.shift_right(false, 17, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x0f10_8e41),
        (|a| a.shift_right(false, 17, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x0f3f_8e41),
        (|a| a.shift_right(false, 18, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x0f10_9641),
        (|a| a.shift_right(false, 18, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x0f3f_9641),
        (|a| a.shift_right(false, 19, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x0f10_9e41),
        (|a| a.shift_right(false, 19, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x0f3f_9e41),
        (|a| a.shift_right(true, 18, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x2f10_9641),
        (|a| a.shift_right(true, 18, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x2f3f_9641),
        (|a| a.shift_right(true, 19, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x2f10_9e41),
        (|a| a.shift_right(true, 19, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x2f3f_9e41),
        (|a| a.shift_right(true, 16, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x2f10_8641),
        (|a| a.shift_right(true, 16, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x2f3f_8641),
        (|a| a.shift_right(true, 17, Arr { q: false, size: 1 }, Vr(1), Vr(18), 16), 0x2f10_8e41),
        (|a| a.shift_right(true, 17, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x2f3f_8e41),
        (|a| a.shift_left(false, 20, Arr { q: false, size: 0 }, Vr(1), Vr(18), 7), 0x0f0f_a641),
        (|a| a.shift_left(true, 20, Arr { q: false, size: 2 }, Vr(1), Vr(18), 0), 0x2f20_a641),
        (|a| a.shift_right(false, 28, Arr { q: true, size: 2 }, Vr(1), Vr(18), 32), 0x4f20_e641),
        (|a| a.shift_right(true, 28, Arr { q: false, size: 2 }, Vr(1), Vr(18), 1), 0x2f3f_e641),
        (|a| a.shift_right(false, 31, Arr { q: false, size: 2 }, Vr(1), Vr(18), 16), 0x0f30_fe41),
        (|a| a.shift_right(true, 31, Arr { q: true, size: 2 }, Vr(1), Vr(18), 32), 0x6f20_fe41),
    ]);
}

#[test]
fn vector_unary_match_the_assembler() {
    check(&[
        (|a| a.misc(Misc::REV64, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea0_0a41),
        (|a| a.misc(Misc::REV64, Arr { q: false, size: 0 }, Vr(1), Vr(18)), 0x0e20_0a41),
        (|a| a.misc(Misc::REV32, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x6e60_0a41),
        (|a| a.misc(Misc::REV16, Arr { q: false, size: 0 }, Vr(1), Vr(18)), 0x0e20_1a41),
        (|a| a.misc(Misc::CLS, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea0_4a41),
        (|a| a.misc(Misc::CLZ, Arr { q: false, size: 1 }, Vr(1), Vr(18)), 0x2e60_4a41),
        (|a| a.misc(Misc::CNT, Arr { q: true, size: 0 }, Vr(1), Vr(18)), 0x4e20_5a41),
        (|a| a.misc(Misc::SQABS, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x0ea0_7a41),
        (|a| a.misc(Misc::SQNEG, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x6e60_7a41),
        (|a| a.misc(Misc::ABS, Arr { q: true, size: 0 }, Vr(1), Vr(18)), 0x4e20_ba41),
        (|a| a.misc(Misc::NEG, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x2ea0_ba41),
        (|a| a.misc(Misc::CMGT0, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x4e60_8a41),
        (|a| a.misc(Misc::CMGE0, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x6e60_8a41),
        (|a| a.misc(Misc::CMEQ0, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x4e60_9a41),
        (|a| a.misc(Misc::CMLE0, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x6e60_9a41),
        (|a| a.misc(Misc::CMLT0, Arr { q: true, size: 1 }, Vr(1), Vr(18)), 0x4e60_aa41),
        (|a| a.misc(Misc::FCMGT0, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea0_ca41),
        (|a| a.misc(Misc::FCMGE0, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x6ea0_ca41),
        (|a| a.misc(Misc::FCMEQ0, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea0_da41),
        (|a| a.misc(Misc::FCMLE0, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x6ea0_da41),
        (|a| a.misc(Misc::FCMLT0, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea0_ea41),
        (|a| a.misc(Misc::URECPE, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x0ea1_ca41),
        (|a| a.misc(Misc::URECPE, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea1_ca41),
        (|a| a.misc(Misc::URSQRTE, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x2ea1_ca41),
        (|a| a.misc(Misc::URSQRTE, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x6ea1_ca41),
        (|a| a.misc(Misc::FRECPE, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x0ea1_da41),
        (|a| a.misc(Misc::FRECPE, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x4ea1_da41),
        (|a| a.misc(Misc::FRSQRTE, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x2ea1_da41),
        (|a| a.misc(Misc::FRSQRTE, Arr { q: true, size: 2 }, Vr(1), Vr(18)), 0x6ea1_da41),
        (|a| a.misc(Misc::pair_long(false, false), Arr { q: true, size: 0 }, Vr(1), Vr(18)), 0x4e20_2a41),
        (|a| a.misc(Misc::pair_long(false, true), Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x0ea0_6a41),
        (|a| a.misc(Misc::narrow_sat(false), Arr { q: false, size: 0 }, Vr(1), Vr(18)), 0x0e21_4a41),
        (|a| a.misc(Misc::pair_long(true, false), Arr { q: true, size: 0 }, Vr(1), Vr(18)), 0x6e20_2a41),
        (|a| a.misc(Misc::pair_long(true, true), Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x2ea0_6a41),
        (|a| a.misc(Misc::narrow_sat(true), Arr { q: false, size: 1 }, Vr(1), Vr(18)), 0x2e61_4a41),
        (|a| a.misc(Misc::XTN, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x0ea1_2a41),
        (|a| a.misc(Misc::SQXTUN, Arr { q: false, size: 1 }, Vr(1), Vr(18)), 0x2e61_2a41),
        (|a| a.misc(Misc::SHLL, Arr { q: false, size: 0 }, Vr(1), Vr(18)), 0x2e21_3a41),
        (|a| a.misc(Misc::SHLL, Arr { q: false, size: 1 }, Vr(1), Vr(18)), 0x2e61_3a41),
        (|a| a.misc(Misc::SHLL, Arr { q: false, size: 2 }, Vr(1), Vr(18)), 0x2ea1_3a41),
    ]);
}

#[test]
fn rearrangements_and_structures_match_the_assembler() {
    check(&[
        (|a| a.permute(Perm::Uzp1, Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x4e5f_1a41),
        (|a| a.permute(Perm::Uzp1, Arr { q: false, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x0e1f_1a41),
        (|a| a.permute(Perm::Uzp2, Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x4e5f_5a41),
        (|a| a.permute(Perm::Uzp2, Arr { q: false, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x0e1f_5a41),
        (|a| a.permute(Perm::Zip1, Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x4e5f_3a41),
        (|a| a.permute(Perm::Zip1, Arr { q: false, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x0e1f_3a41),
        (|a| a.permute(Perm::Zip2, Arr { q: true, size: 1 }, Vr(1), Vr(18), Vr(31)), 0x4e5f_7a41),
        (|a| a.permute(Perm::Zip2, Arr { q: false, size: 0 }, Vr(1), Vr(18), Vr(31)), 0x0e1f_7a41),
        (|a| a.ext(false, Vr(1), Vr(18), Vr(31), 7), 0x2e1f_3a41),
        (|a| a.ext(true, Vr(1), Vr(18), Vr(31), 15), 0x6e1f_7a41),
        (|a| a.table(false, 1, Vr(1), Vr(0), Vr(31)), 0x0e1f_0001),
        (|a| a.table(true, 2, Vr(1), Vr(0), Vr(31)), 0x0e1f_3001),
        (|a| a.ins_lane(0, Vr(1), 7, Vr(18), 0), 0x6e0f_0641),
        (|a| a.ins_lane(1, Vr(1), 3, Vr(18), 0), 0x6e0e_0641),
        (|a| a.ins_lane(2, Vr(1), 1, Vr(18), 3), 0x6e0c_6641),
        (|a| a.eor_i(W::W, Gp(16), Gp(16), 0xff), 0x5200_1e10),
        (|a| a.structures(false, 2, Arr { q: true, size: 0 }, Vr(16), Gp(17)), 0x4c00_8230),
        (|a| a.structures(true, 2, Arr { q: true, size: 0 }, Vr(16), Gp(17)), 0x4c40_8230),
        (|a| a.structures(false, 2, Arr { q: false, size: 1 }, Vr(16), Gp(17)), 0x0c00_8630),
        (|a| a.structures(true, 2, Arr { q: false, size: 1 }, Vr(16), Gp(17)), 0x0c40_8630),
        (|a| a.structures(false, 2, Arr { q: true, size: 2 }, Vr(16), Gp(17)), 0x4c00_8a30),
        (|a| a.structures(true, 2, Arr { q: true, size: 2 }, Vr(16), Gp(17)), 0x4c40_8a30),
        (|a| a.structures(false, 3, Arr { q: true, size: 0 }, Vr(16), Gp(17)), 0x4c00_4230),
        (|a| a.structures(true, 3, Arr { q: true, size: 0 }, Vr(16), Gp(17)), 0x4c40_4230),
        (|a| a.structures(false, 3, Arr { q: false, size: 1 }, Vr(16), Gp(17)), 0x0c00_4630),
        (|a| a.structures(true, 3, Arr { q: false, size: 1 }, Vr(16), Gp(17)), 0x0c40_4630),
        (|a| a.structures(false, 3, Arr { q: true, size: 2 }, Vr(16), Gp(17)), 0x4c00_4a30),
        (|a| a.structures(true, 3, Arr { q: true, size: 2 }, Vr(16), Gp(17)), 0x4c40_4a30),
        (|a| a.structures(false, 4, Arr { q: true, size: 0 }, Vr(16), Gp(17)), 0x4c00_0230),
        (|a| a.structures(true, 4, Arr { q: true, size: 0 }, Vr(16), Gp(17)), 0x4c40_0230),
        (|a| a.structures(false, 4, Arr { q: false, size: 1 }, Vr(16), Gp(17)), 0x0c00_0630),
        (|a| a.structures(true, 4, Arr { q: false, size: 1 }, Vr(16), Gp(17)), 0x0c40_0630),
        (|a| a.structures(false, 4, Arr { q: true, size: 2 }, Vr(16), Gp(17)), 0x4c00_0a30),
        (|a| a.structures(true, 4, Arr { q: true, size: 2 }, Vr(16), Gp(17)), 0x4c40_0a30),
    ]);
}

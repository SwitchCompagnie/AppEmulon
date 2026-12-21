use super::*;

#[test]
fn vector_float_to_int_matches_the_interpreter_on_invalid_lanes() {
    let lanes: [[u32; 4]; 3] = [
        [0x7fc0_0000, 0x4f32_d05e, 0xcf32_d05e, 0xbfc0_0000],
        [0x7f80_0000, 0xff80_0000, 0x4f00_0000, 0xcf00_0000],
        [0x3fc0_0000, 0xbf40_0000, 0xffc0_0000, 0x42c8_8000],
    ];
    let run = |backend: Backend, word: u32, lanes: [u32; 4], fpscr: u32| {
        let mut cpu = Cpu::with_backend(backend).unwrap();
        put(&mut cpu, CODE, &[word, SVC0]);
        cpu.invalidate_code(CODE, 8);
        let mut s = cpu.save();
        s.d[2] = lanes[0] as u64 | (lanes[1] as u64) << 32;
        s.d[3] = lanes[2] as u64 | (lanes[3] as u64) << 32;
        s.fpscr = fpscr;
        cpu.restore(&s);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run(), RunExit::Svc(0));
        let s = cpu.save();
        (s.d[0], s.d[1], s.fpscr)
    };
    for word in [0xF3BB_0702, 0xF3BB_0742] {
        for fpscr in [0, 0x10, 0x11, 0x0300_0011] {
            for l in lanes {
                assert_eq!(run(Backend::Jit, word, l, fpscr), run(Backend::Interp, word, l, fpscr), "{word:#x} fpscr {fpscr:#x} lanes {l:x?}");
            }
        }
    }
}

#[test]
fn exclusive_sequences_match_the_interpreter() {
    let (ldrex, strex, add, str5, clrex) = (0xE190_1F9F, 0xE180_2F91, 0xE281_1001, 0xE580_5000, 0xF57F_F01F);
    let programs: [&[u32]; 9] = [
        &[ldrex, add, strex],
        &[strex],
        &[ldrex, add, str5, strex],
        &[ldrex, add, clrex, strex],
        &[ldrex, add, 0xE183_2F91],
        &[0xE1B0_4F9F, 0xE1A0_2F96],
        &[0xE1D0_1F9F, add, 0xE1C0_2F91],
        &[0xE1F0_1F9F, add, 0xE1E0_2F91],
        &[ldrex, add, strex, strex],
    ];
    let run = |backend: Backend, program: &[u32]| {
        let mut cpu = Cpu::with_backend(backend).unwrap();
        let mut code = program.to_vec();
        code.push(SVC0);
        put(&mut cpu, CODE, &code);
        cpu.invalidate_code(CODE, 4 * code.len() as u32);
        put(&mut cpu, DATA, &[0x1234_56ff, 0x89ab_cdef, 7]);
        for (r, v) in [(0, DATA), (1, 0), (2, 0x55), (3, DATA + 8), (5, 0x1234_5700), (6, 0xdead_beef), (7, 0x0bad_f00d)] {
            cpu.set_reg(r, v);
        }
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run(), RunExit::Svc(0));
        ((0..8).map(|r| cpu.reg(r)).collect::<Vec<_>>(), words(&cpu, DATA, 3))
    };
    for program in programs {
        assert_eq!(run(Backend::Jit, program), run(Backend::Interp, program), "{program:x?}");
    }
}

#[test]
fn vector_permutations_match_the_interpreter() {
    let mut words = Vec::new();
    for q in [0, 0x40] {
        for op in 0..3u32 {
            for size in 0..3 - op {
                words.push(0xF3B0_0002 | size << 18 | op << 7 | q);
            }
        }
        for imm in 0..if q == 0 { 8 } else { 16 } {
            words.push(0xF2B2_0004 | imm << 8 | q);
        }
        for op in [0x100, 0x180] {
            for size in 0..if q == 0 { 2 } else { 3 } {
                words.push(0xF3B2_0002 | op | size << 18 | q);
            }
        }
    }
    for unsigned in 0..2u32 {
        for size in 0..3u32 {
            for min in 0..2u32 {
                words.push(0xF202_0A04 | unsigned << 24 | size << 20 | min << 4);
            }
        }
    }
    let run = |backend: Backend, word: u32| {
        let mut cpu = Cpu::with_backend(backend).unwrap();
        put(&mut cpu, CODE, &[word, SVC0]);
        cpu.invalidate_code(CODE, 8);
        let mut s = cpu.save();
        s.d[..6].copy_from_slice(&[0x7f80_0001_ff7f_8000, 0x0102_8384_7f7e_fffe, 0x8000_7fff_0000_ffff, 0x1234_5678_9abc_def0, 0xfedc_ba98_7654_3210, 0x0080_ff01_7f00_80ff]);
        cpu.restore(&s);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run(), RunExit::Svc(0));
        cpu.save().d
    };
    for word in words {
        assert_eq!(run(Backend::Jit, word), run(Backend::Interp, word), "{word:#x}");
    }
}

#[test]
fn halfword_multiplies_extends_and_narrowing_match_the_interpreter() {
    let mut words = Vec::new();
    for xy in 0..4u32 {
        words.push(0xE100_3281 | xy << 5);
        words.push(0xE160_0281 | xy << 5);
    }
    for rot in 0..4u32 {
        words.push(0xE6CF_0071 | rot << 10);
    }
    let regs = [(0x8000_8000u32, 0x8000_8000u32, 0x7fff_ffffu32), (0x7fff_0003, 0xfffe_7fff, 0x8000_0000), (0x1234_5678, 0x9abc_def0, 5)];
    let doubles = [0u64, 0x8000_0000_0000_0000, 1, 0x3ff8_0000_0000_0000, 0x3690_0000_0000_0000, 0x47f0_0000_0000_0000];
    let run = |backend: Backend, word: u32, r: (u32, u32, u32), d: u64, fpscr: u32| {
        let mut cpu = Cpu::with_backend(backend).unwrap();
        put(&mut cpu, CODE, &[word, SVC0]);
        cpu.invalidate_code(CODE, 8);
        let mut s = cpu.save();
        (s.regs[1], s.regs[2], s.regs[3]) = r;
        s.d[1] = d;
        s.fpscr = fpscr;
        cpu.restore(&s);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run(), RunExit::Svc(0));
        let s = cpu.save();
        (s.regs[0], s.cpsr, s.d[0], s.fpscr)
    };
    let narrow = 0xEEB7_0BC1;
    for word in words {
        for r in regs {
            assert_eq!(run(Backend::Jit, word, r, 0, 0), run(Backend::Interp, word, r, 0, 0), "{word:#x} {r:x?}");
        }
    }
    for d in doubles {
        for fpscr in [0, 0x10, 0x0100_0010] {
            assert_eq!(run(Backend::Jit, narrow, regs[0], d, fpscr), run(Backend::Interp, narrow, regs[0], d, fpscr), "{d:#x} {fpscr:#x}");
        }
    }
}

#[test]
fn vector_reciprocal_steps_and_zero_compares_match_the_interpreter() {
    let values: [u32; 12] = [0x3fc0_0000, 0xbf80_0000, 0x0000_0000, 0x8000_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 0x7fa0_0000, 0x0000_0123, 0x8040_0000, 0x7f7f_ffff, 0x4040_0000];
    let lanes: Vec<[u32; 8]> = (0..values.len())
        .map(|i| std::array::from_fn(|k| values[(i + k * 5) % values.len()]))
        .chain([[0x3fc0_0000, 0x4000_0000, 0xc0a0_0000, 0x3e80_0000, 0x4040_0000, 0x3f00_0000, 0xbf40_0000, 0x4120_0000]])
        .collect();
    let mut words = Vec::new();
    for q in [0, 0x40] {
        for base in [0xF200_0F10u32, 0xF220_0F10] {
            words.push(base | 2 << 16 | 4 | q);
        }
        for op in 0..5u32 {
            words.push(0xF3B9_0402 | op << 7 | q);
        }
    }
    let run = |backend: Backend, word: u32, lanes: [u32; 8], fpscr: u32| {
        let mut cpu = Cpu::with_backend(backend).unwrap();
        put(&mut cpu, CODE, &[word, SVC0]);
        cpu.invalidate_code(CODE, 8);
        let mut s = cpu.save();
        for k in 0..4 {
            s.d[2 + k] = lanes[2 * k] as u64 | (lanes[2 * k + 1] as u64) << 32;
        }
        s.fpscr = fpscr;
        cpu.restore(&s);
        cpu.set_pc_with_thumb(CODE);
        assert_eq!(cpu.run(), RunExit::Svc(0));
        let s = cpu.save();
        (s.d[0], s.d[1], s.fpscr)
    };
    for word in words {
        for fpscr in [0, 0x10, 0x11, 0x91, 0x0300_0011] {
            for &l in &lanes {
                assert_eq!(run(Backend::Jit, word, l, fpscr), run(Backend::Interp, word, l, fpscr), "{word:#x} fpscr {fpscr:#x} lanes {l:x?}");
            }
        }
    }
}

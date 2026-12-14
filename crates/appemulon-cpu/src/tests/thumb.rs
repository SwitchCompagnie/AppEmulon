use super::*;

const B_NEXT: u16 = 0xe7ff;
const BX_PC: u16 = 0x4778;
const NOP: u16 = 0xbf00;

backends! {
    thumb_multi_access_instructions_never_replay_after_a_stop: Unicorn, Interp, Jit;
    thumb_exclusive_increments_stay_exact_across_stops: Unicorn, Interp, Jit;
    thumb_instruction_count_stops_before_the_next_instruction: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    it_block_steps_resume_with_the_right_state: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    stops_inside_an_it_block_keep_its_state: Interp, Jit;
    thumb_exits_match_unicorn: Unicorn, Interp, Lockstep, Jit, LockstepJit;
}

fn halfwords(cpu: &mut Cpu, at: u32, code: &[u16]) {
    for (i, h) in code.iter().enumerate() {
        cpu.mem_mut().write_u16(at + i as u32 * 2, *h);
    }
}

fn thumb_program(cpu: &mut Cpu, body: &[u16]) -> u32 {
    let mut code = body.to_vec();
    code.push(B_NEXT);
    let after_branch = CODE + code.len() as u32 * 2;
    if code.len() % 2 == 1 {
        code.push(NOP);
    }
    code.extend([BX_PC, NOP, SVC0 as u16, (SVC0 >> 16) as u16]);
    halfwords(cpu, CODE, &code);
    cpu.invalidate_code(CODE, code.len() as u32 * 2).unwrap();
    after_branch
}

fn wide(w: u32) -> [u16; 2] {
    [(w >> 16) as u16, w as u16]
}

fn start(cpu: &mut Cpu) {
    let mut s = cpu.save();
    s.regs[15] = CODE;
    s.cpsr = (s.cpsr & !crate::arm::state::CPSR_IT) | CPSR_THUMB;
    cpu.restore(&s);
}

fn itstate(cpsr: u32) -> u32 {
    ((cpsr >> 25) & 3) | ((cpsr >> 10) & 0x3f) << 2
}

impl Probe {
    fn thumb_stop_inside(&mut self, body: &[u16], setup: &dyn Fn(&mut Cpu), other_thread: &dyn Fn(&mut Cpu), check: &dyn Fn(&Cpu)) -> u64 {
        let stop_pc = thumb_program(&mut self.cpu, body);
        setup(&mut self.cpu);
        start(&mut self.cpu);
        self.stop_at.set(0);
        self.count.set(0);
        let exit = self.go();
        assert_eq!(exit, RunExit::Svc(0), "{body:x?} at {:#x}", self.cpu.pc());
        let n = self.count.get();
        assert!(n > 0);
        for k in 1..=n {
            setup(&mut self.cpu);
            start(&mut self.cpu);
            self.count.set(0);
            self.stop_at.set(k);
            assert!(matches!(self.go(), RunExit::Timeout), "{body:x?} access {k}");
            assert_eq!(self.cpu.pc(), stop_pc, "{body:x?} stopped elsewhere at access {k}");
            assert!(self.cpu.thumb());
            self.stop_at.set(0);
            other_thread(&mut self.cpu);
            assert!(matches!(self.go(), RunExit::Svc(0)));
            check(&self.cpu);
        }
        n
    }
}

fn thumb_multi_access_instructions_never_replay_after_a_stop(backend: Backend) {
    let mut p = Probe::new(backend);
    for stm in [&wide(0xe8a0_001e)[..], &[0xc01e]] {
        let n = p.thumb_stop_inside(
            stm,
            &|c| {
                put(c, DATA, &[0; 4]);
                c.set_reg(0, DATA);
                for r in 1..5 {
                    c.set_reg(r, r as u32);
                }
            },
            &|c| put(c, DATA, &[0xB0, 0xB1, 0xB2, 0xB3]),
            &|c| {
                assert_eq!(words(c, DATA, 4), [0xB0, 0xB1, 0xB2, 0xB3], "stmia replayed its stores");
                assert_eq!(c.reg(0), DATA + 16);
            },
        );
        assert_eq!(n, 4);
    }
    p.thumb_stop_inside(
        &wide(0xe8b6_0780),
        &|c| {
            put(c, DATA, &[10, 11, 12, 13]);
            c.set_reg(6, DATA);
            for r in 7..11 {
                c.set_reg(r, 0);
            }
        },
        &|c| put(c, DATA, &[20, 21, 22, 23]),
        &|c| {
            assert_eq!((7..11).map(|r| c.reg(r)).collect::<Vec<_>>(), [10, 11, 12, 13], "ldmia reloaded after a stop");
            assert_eq!(c.reg(6), DATA + 16);
        },
    );
    p.thumb_stop_inside(
        &[0xb4f0],
        &|c| {
            put(c, DATA + 0xF0, &[0; 4]);
            c.set_reg(13, DATA + 0x100);
            for r in 4..8 {
                c.set_reg(r, r as u32);
            }
        },
        &|c| put(c, DATA + 0xF0, &[0xC0, 0xC1, 0xC2, 0xC3]),
        &|c| {
            assert_eq!(words(c, DATA + 0xF0, 4), [0xC0, 0xC1, 0xC2, 0xC3], "push replayed its stores");
            assert_eq!(c.sp(), DATA + 0xF0);
        },
    );
    p.thumb_stop_inside(
        &wide(0xe9c0_2300),
        &|c| {
            put(c, DATA, &[0; 2]);
            c.set_reg(0, DATA);
            c.set_reg(2, 0x22);
            c.set_reg(3, 0x33);
        },
        &|c| put(c, DATA, &[0xD0, 0xD1]),
        &|c| assert_eq!(words(c, DATA, 2), [0xD0, 0xD1], "strd replayed its stores"),
    );
}

fn thumb_exclusive_increments_stay_exact_across_stops(backend: Backend) {
    const PER_THREAD: u32 = 300;
    let mut p = Probe::new(backend);
    let mut body = wide(0xe850_1f00).to_vec();
    body.push(0x3101);
    body.extend(wide(0xe840_1200));
    body.extend([0x2a00, 0xd1f8, 0x3c01, 0xd1f6]);
    thumb_program(&mut p.cpu, &body);
    put(&mut p.cpu, DATA, &[0]);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut states: Vec<CpuState> = (0..2)
        .map(|_| {
            p.cpu.set_reg(0, DATA);
            p.cpu.set_reg(4, PER_THREAD);
            start(&mut p.cpu);
            p.cpu.save()
        })
        .collect();
    let mut done = [false; 2];
    let mut t = 0usize;
    let mut stops = 0u32;
    while !done.iter().all(|d| *d) {
        if done[t] {
            t ^= 1;
        }
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        p.cpu.restore(&states[t]);
        p.count.set(0);
        p.stop_at.set(1 + seed % 9);
        match p.go() {
            RunExit::Timeout => stops += 1,
            RunExit::Svc(0) => done[t] = true,
            e => panic!("{e:?}"),
        }
        states[t] = p.cpu.save();
        t ^= 1;
    }
    assert!(stops > 100);
    assert_eq!(p.cpu.mem().read_u32(DATA), 2 * PER_THREAD, "an exclusive increment was applied twice or lost");
}

fn thumb_instruction_count_stops_before_the_next_instruction(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    let mut body = vec![0x3001u16; 48];
    for _ in 0..8 {
        body.extend(wide(0xf100_0001));
    }
    thumb_program(&mut cpu, &body);
    for n in [1usize, 5, 37, 48, 50, 56] {
        cpu.set_reg(0, 0);
        start(&mut cpu);
        assert!(matches!(cpu.run_steps(n), RunExit::Timeout));
        assert_eq!(cpu.reg(0), n as u32);
        let pc = CODE + n.min(48) as u32 * 2 + n.saturating_sub(48) as u32 * 4;
        assert_eq!(cpu.pc(), pc);
        assert!(cpu.thumb());
    }
}

const IT_BODY: [u16; 6] = [0x2000, 0xbf0b, 0x3001, 0x3002, 0x3004, 0x3008];

fn it_block_steps_resume_with_the_right_state(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    thumb_program(&mut cpu, &IT_BODY);
    let expected_it = [0, 0, 0x0b, 0x16, 0x0c, 0x18, 0];
    let expected_r0 = [0, 0, 0, 1, 1, 5, 5];
    for n in 1..=6usize {
        cpu.set_reg(0, 99);
        start(&mut cpu);
        assert!(matches!(cpu.run_steps(n), RunExit::Timeout));
        let s = cpu.save();
        let at = (s.regs[15].wrapping_sub(CODE) / 2) as usize;
        if matches!(backend, Backend::Interp | Backend::Jit | Backend::LockstepJit) {
            assert_eq!(at, n, "run_steps({n}) is exact on the interpreter");
        }
        if s.cpsr & CPSR_THUMB != 0 && at <= 6 {
            assert!(at >= n, "run_steps({n}) ended at {:#x}", s.regs[15]);
            assert_eq!(itstate(s.cpsr), expected_it[at], "itstate after run_steps({n}) at {:#x}", s.regs[15]);
            assert_eq!(s.regs[0], expected_r0[at], "r0 after run_steps({n})");
        }
        let mut fresh = Cpu::with_backend(backend).unwrap();
        thumb_program(&mut fresh, &IT_BODY);
        fresh.restore(&s);
        assert_eq!(fresh.run(), RunExit::Svc(0));
        assert_eq!(fresh.reg(0), 5, "resumed after run_steps({n})");
        assert_eq!(itstate(fresh.cpsr()), 0);
    }
}

fn stops_inside_an_it_block_keep_its_state(backend: Backend) {
    let mut p = Probe::new(backend);
    let body = [0x2500, 0xbf0b, 0x6001, 0x6042, 0x6083, 0x60c4, 0x3501];
    let n = p.thumb_stop_inside(
        &body,
        &|c| {
            put(c, DATA, &[0; 4]);
            c.set_reg(0, DATA);
            for r in 1..5 {
                c.set_reg(r, 0x10 * r as u32);
            }
        },
        &|c| {
            let at = c.mem().read_u32(DATA + 4);
            put(c, DATA + 4, &[at | 0xB00]);
        },
        &|c| {
            assert_eq!(words(c, DATA, 4), [0x10, 0xB00, 0x30, 0], "the IT block conditions were lost across a stop");
            assert_eq!(c.reg(5), 1);
            assert_eq!(itstate(c.cpsr()), 0);
        },
    );
    assert_eq!(n, 2);
}

fn thumb_exits_match_unicorn(backend: Backend) {
    let _serial = serial();
    let in_it_fault: &[u16] = &[0x2800, 0xbf1c, 0x6001, 0x3001];
    let cases: &[(&[u16], u32, RunExit, u32, Option<(bool, u64)>)] = &[
        (&[0xde00], DATA, RunExit::Fault(format!("INSN_INVALID at pc {CODE:#x}")), CODE, None),
        (&[0xbe00], DATA, RunExit::Fault(format!("unexpected cpu exception 7 at pc {CODE:#x}")), CODE, None),
        (&[0xdf12], DATA, RunExit::Fault(format!("thumb svc #18 at pc {CODE:#x}")), CODE + 2, None),
        (&[0x2800, 0xbf08, 0xdf12], DATA, RunExit::Svc(0), CODE + 16, None),
        (&[0x2800, 0xbf18, 0xdf34], DATA, RunExit::Fault(format!("thumb svc #52 at pc {:#x}", CODE + 4)), CODE + 6, None),
        (&[0x2800, 0xbf14, 0xde00, 0x3001], DATA, RunExit::Fault(format!("INSN_INVALID at pc {:#x}", CODE + 4)), CODE + 4, None),
        (&[0x2800, 0xbf08, 0xbe00], DATA, RunExit::Fault(format!("unexpected cpu exception 7 at pc {:#x}", CODE + 4)), CODE + 4, None),
        (&[0x6801], 0, RunExit::Fault(format!("READ_UNMAPPED at pc {CODE:#x}: read of 4 bytes at 0x0")), CODE, Some((false, 0))),
        (in_it_fault, 4, RunExit::Fault(format!("WRITE_UNMAPPED at pc {:#x}: write of 4 bytes at 0x4", CODE + 4)), CODE + 4, Some((true, 4))),
        (&wide(0xee1d_0f70), DATA, RunExit::Svc(0), CODE + 16, None),
        (&[0x4700], 0x7000_0001, RunExit::Fault("FETCH_UNMAPPED at pc 0x70000000: read of 2 bytes at 0x70000000".into()), 0x7000_0000, Some((false, 0x7000_0000))),
    ];
    for (body, r0, want, pc, fault) in cases {
        if *body == in_it_fault && !matches!(backend, Backend::Interp | Backend::Jit | Backend::LockstepJit) {
            continue;
        }
        let mut cpu = Cpu::with_backend(backend).unwrap();
        thumb_program(&mut cpu, body);
        put(&mut cpu, DATA, &[0x0001_0011, 0x2222_3333]);
        cpu.set_thread_register(0x5555);
        cpu.set_reg(0, *r0);
        start(&mut cpu);
        let exit = cpu.run_for(200_000);
        assert_eq!((&exit, cpu.pc(), cpu.take_fault()), (want, *pc, *fault), "{body:x?} on {}", backend.name());
        if **body == wide(0xee1d_0f70) {
            assert_eq!(cpu.reg(0), 0x5555);
        }
    }
}


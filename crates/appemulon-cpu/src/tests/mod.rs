mod fuzz;
mod fuzz_jit;
mod fuzz_linked;
mod fuzz_neon;
mod fuzz_thumb;
mod fuzz_vfp;
mod gen;
mod gen_thumb;

use super::*;
use crate::watchdog::Handle;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Instant;
use unicorn_engine::unicorn_const::HookType;

const CODE: u32 = 0x1_0000;
const DATA: u32 = 0x2_0000;
const SVC0: u32 = 0xEF00_0000;
const NEXT_BLOCK: u32 = 0xEAFF_FFFF;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

macro_rules! backends {
    ($($name:ident: $($backend:ident),+;)*) => {
        $(
            mod $name {
                $(
                    #[test]
                    #[allow(non_snake_case)]
                    fn $backend() {
                        super::$name(super::Backend::$backend)
                    }
                )+
            }
        )*
    };
}

backends! {
    shared_pages_alias_for_the_cpu_and_the_host: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    a_protected_page_faults_again_after_a_fault: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    batched_save_restore_round_trips_every_register: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    host_call_round_trip_cost: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    multi_access_instructions_never_replay_after_a_stop: Unicorn, Interp, Jit;
    swap_and_vector_stores_never_replay_after_a_stop: Unicorn, Interp, Jit;
    interleaved_stores_land_exactly_once: Unicorn, Interp, Jit;
    exclusive_increments_stay_exact_across_stops: Unicorn, Interp, Jit;
    instruction_count_stops_before_the_next_instruction: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    faulting_store_stops_before_later_stores: Unicorn, Interp, Jit;
    watchdog_stops_a_tight_loop: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    exits_match_unicorn: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    self_modifying_code_is_seen: Unicorn, Interp, Lockstep, Jit, LockstepJit;
    host_floats_ignore_the_guest_mode: Interp, Jit, LockstepJit;
}

mod thumb;

struct Probe {
    cpu: Cpu,
    count: Rc<Cell<u64>>,
    stop_at: Rc<Cell<u64>>,
    _serial: std::sync::MutexGuard<'static, ()>,
}

impl Probe {
    fn new(backend: Backend) -> Self {
        let serial = serial();
        let mut cpu = Cpu::with_backend(backend).unwrap();
        let count = Rc::new(Cell::new(0u64));
        let stop_at = Rc::new(Cell::new(0u64));
        let (c, s) = (count.clone(), stop_at.clone());
        let flag = cpu.stop.clone();
        match &mut cpu.engine {
            Engine::Unicorn(u) => {
                u.uc.add_mem_hook(HookType::MEM_READ | HookType::MEM_WRITE, 1, 0, move |uc, _kind, _addr, _size, _value| {
                    c.set(c.get() + 1);
                    if s.get() != 0 && c.get() == s.get() {
                        let h = Handle(uc.get_handle());
                        std::thread::scope(|scope| {
                            scope.spawn(move || {
                                let h = h;
                                unsafe {
                                    unicorn_engine_sys::uc_emu_stop(h.0);
                                }
                            });
                        });
                    }
                    true
                })
                .unwrap();
            }
            Engine::Interp(i) => {
                i.interp.mem.on_access = Some(Box::new(move || {
                    c.set(c.get() + 1);
                    if s.get() != 0 && c.get() == s.get() {
                        let f = flag.clone();
                        std::thread::scope(|scope| {
                            scope.spawn(move || f.store(true, std::sync::atomic::Ordering::Release));
                        });
                    }
                }));
            }
            Engine::Jit(j) => {
                j.jit.interp.mem.on_access = Some(Box::new(move || {
                    c.set(c.get() + 1);
                    if s.get() != 0 && c.get() == s.get() {
                        let f = flag.clone();
                        std::thread::scope(|scope| {
                            scope.spawn(move || f.store(true, std::sync::atomic::Ordering::Release));
                        });
                    }
                }));
            }
            Engine::Lockstep(_) => panic!("the probe needs direct access to one backend"),
        }
        Probe { cpu, count, stop_at, _serial: serial }
    }

    fn load(&mut self, at: u32, words: &[u32]) {
        for (i, w) in words.iter().enumerate() {
            self.cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
        }
        self.cpu.invalidate_code(at, words.len() as u32 * 4).unwrap();
    }

    fn go(&mut self) -> RunExit {
        self.cpu.stop.store(false, std::sync::atomic::Ordering::Relaxed);
        match &mut self.cpu.engine {
            Engine::Unicorn(u) => {
                u.begin_run();
                let res = u.emu(0);
                u.exit_of(&self.cpu.mem, res, true)
            }
            Engine::Interp(i) => i.run(u64::MAX, &self.cpu.stop),
            Engine::Jit(j) => j.run(&self.cpu.stop),
            Engine::Lockstep(_) => panic!("the probe needs direct access to one backend"),
        }
    }

    fn accesses(&mut self, setup: &dyn Fn(&mut Cpu)) -> u64 {
        setup(&mut self.cpu);
        self.cpu.set_pc_with_thumb(CODE);
        self.stop_at.set(0);
        self.count.set(0);
        assert!(matches!(self.go(), RunExit::Svc(0)));
        self.count.get()
    }

    fn stop_inside(&mut self, insn: u32, setup: &dyn Fn(&mut Cpu), other_thread: &dyn Fn(&mut Cpu), check: &dyn Fn(&Cpu)) -> u64 {
        self.load(CODE, &[insn, NEXT_BLOCK, SVC0]);
        let n = self.accesses(setup);
        assert!(n > 0);
        for k in 1..=n {
            setup(&mut self.cpu);
            self.cpu.set_pc_with_thumb(CODE);
            self.count.set(0);
            self.stop_at.set(k);
            assert!(matches!(self.go(), RunExit::Timeout), "{insn:#x} access {k}");
            assert_eq!(self.cpu.pc(), CODE + 8, "{insn:#x} stopped inside the instruction at access {k}");
            self.stop_at.set(0);
            other_thread(&mut self.cpu);
            assert!(matches!(self.go(), RunExit::Svc(0)));
            check(&self.cpu);
        }
        n
    }
}

fn jit_cpu() -> Cpu {
    let mut cpu = Cpu::with_backend(Backend::Interp).unwrap();
    cpu.engine = Engine::Jit(Box::new(crate::jit::JitCpu::single(&mut cpu.mem)));
    cpu
}

fn jit_step(cpu: &mut Cpu, state: &CpuState) -> Result<RunExit, String> {
    cpu.restore(state);
    match &mut cpu.engine {
        Engine::Jit(j) => j.check_one(&cpu.stop),
        _ => unreachable!(),
    }
}

fn words(cpu: &Cpu, at: u32, n: u32) -> Vec<u32> {
    (0..n).map(|i| cpu.mem().read_u32(at + i * 4)).collect()
}

fn put(cpu: &mut Cpu, at: u32, v: &[u32]) {
    for (i, w) in v.iter().enumerate() {
        cpu.mem_mut().write_u32(at + i as u32 * 4, *w);
    }
}

fn round_trip_ns(cpu: &mut Cpu, n: u32, run: &dyn Fn(&mut Cpu) -> RunExit) -> f64 {
    let t0 = Instant::now();
    for i in 0..n {
        let exit = loop {
            match run(cpu) {
                RunExit::Timeout => continue,
                exit => break exit,
            }
        };
        assert_eq!(exit, RunExit::Svc(1));
        let args = cpu.args4();
        cpu.set_reg(0, args[0].wrapping_add(i));
    }
    t0.elapsed().as_nanos() as f64 / n as f64
}

fn shared_pages_alias_for_the_cpu_and_the_host(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    let src = 0x30000;
    let dst = src + 2 * PAGE_SIZE;
    cpu.share_pages(dst, src, 2 * PAGE_SIZE).unwrap();
    assert_eq!(cpu.shared_pages(), vec![(dst >> PAGE_SHIFT, src >> PAGE_SHIFT), ((dst >> PAGE_SHIFT) + 1, (src >> PAGE_SHIFT) + 1)]);
    put(&mut cpu, CODE, &[0xE580_1000, 0xE593_2000, SVC0]);
    cpu.invalidate_code(CODE, 12).unwrap();
    cpu.mem_mut().write_u32(dst + 8, 0x1234);
    cpu.set_reg(0, dst + 4);
    cpu.set_reg(1, 0xabcd);
    cpu.set_reg(3, src + 8);
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run_for(0), RunExit::Svc(0));
    assert_eq!(cpu.mem().read_u32(src + 4), 0xabcd);
    assert_eq!(cpu.reg(2), 0x1234);
    cpu.mem_mut().write_bytes(dst - 4, &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(cpu.mem().bytes(src, 4), [5, 6, 7, 8]);
    assert_eq!(cpu.mem().bytes(dst - 4, 8), [1, 2, 3, 4, 5, 6, 7, 8]);
    cpu.mem_mut().write_bytes(src, b"ab\0");
    cpu.mem_mut().write_bytes(dst - 2, b"xy");
    assert_eq!(cpu.mem().cstr(dst - 2), "xyab");
    cpu.mem_mut().copy_within(dst - 2, 0x40000, 4);
    assert_eq!(cpu.mem().bytes(0x40000, 4), b"xyab");
    cpu.mem_mut().bytes_mut(dst + PAGE_SIZE - 2, 4).copy_from_slice(&[9, 9, 9, 9]);
    assert_eq!(cpu.mem().bytes(src + PAGE_SIZE - 2, 4), [9, 9, 9, 9]);
    assert!(cpu.protect(dst, PAGE_SIZE, 1));
    cpu.set_reg(0, dst);
    cpu.set_pc_with_thumb(CODE);
    assert!(matches!(cpu.run_for(0), RunExit::Fault(_)));
    assert_eq!(cpu.take_fault(), Some((true, dst as u64)));
    cpu.set_reg(0, src);
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run_for(0), RunExit::Svc(0));
    cpu.mem_mut().write_u32(src + 16, 77);
    cpu.release_pages(src, PAGE_SIZE).unwrap();
    assert_eq!(cpu.mem().read_u32(dst + 16), 77);
    cpu.mem_mut().write_u32(src + 16, 78);
    assert_eq!(cpu.mem().read_u32(dst + 16), 77);
    assert!(cpu.protect(dst, PAGE_SIZE, 7));
    cpu.set_reg(0, dst + 16);
    cpu.set_reg(1, 79);
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run_for(0), RunExit::Svc(0));
    assert_eq!((cpu.mem().read_u32(dst + 16), cpu.mem().read_u32(src + 16)), (79, 78));
    cpu.release_pages(dst, 2 * PAGE_SIZE).unwrap();
    assert!(cpu.shared_pages().is_empty());
    cpu.mem_mut().write_u32(src + PAGE_SIZE, 5);
    assert_ne!(cpu.mem().read_u32(dst + PAGE_SIZE), 5);
}

fn a_protected_page_faults_again_after_a_fault(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    put(&mut cpu, CODE, &[0xE590_1000, 0xE590_2004, SVC0]);
    cpu.invalidate_code(CODE, 12).unwrap();
    cpu.set_reg(0, DATA);
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run_for(0), RunExit::Svc(0));
    assert!(cpu.protect(DATA, 0x1000, 0));
    cpu.set_reg(0, DATA);
    cpu.set_pc_with_thumb(CODE);
    assert!(matches!(cpu.run_for(0), RunExit::Fault(_)));
    assert_eq!(cpu.take_fault(), Some((false, DATA as u64)));
    cpu.set_pc_with_thumb(CODE + 4);
    assert!(matches!(cpu.run_for(0), RunExit::Fault(_)));
    assert_eq!(cpu.take_fault(), Some((false, DATA as u64 + 4)));
    assert!(cpu.protect(DATA, 0x1000, 7));
    put(&mut cpu, DATA, &[5, 6]);
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run_for(0), RunExit::Svc(0));
    assert_eq!((cpu.reg(1), cpu.reg(2)), (5, 6));
}

fn batched_save_restore_round_trips_every_register(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    let mut s = cpu.save();
    for (i, r) in s.regs.iter_mut().enumerate() {
        *r = 0x1000_0000 + i as u32 * 0x111;
    }
    s.regs[15] = CODE + 0x40;
    s.cpsr = (s.cpsr & !0xf000_0000) | 0x6000_0000 | CPSR_THUMB;
    s.fpscr = 0x0300_0000;
    for (i, d) in s.d.iter_mut().enumerate() {
        *d = 0x0123_4567_89ab_cdef ^ ((i as u64) << 40);
    }
    cpu.restore(&s);
    let back = cpu.save();
    assert_eq!(back.regs, s.regs);
    assert_eq!(back.cpsr, s.cpsr);
    assert_eq!(back.fpscr, s.fpscr);
    assert_eq!(back.d, s.d);
    assert_eq!(cpu.reg(5), s.regs[5]);
    assert_eq!(cpu.d_reg(31), s.d[31]);
    assert!(cpu.thumb());
}

fn host_call_round_trip_cost(backend: Backend) {
    const N: u32 = 20_000;
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    for (i, w) in [0xEF00_0001u32, 0xEAFF_FFFD].iter().enumerate() {
        cpu.mem_mut().write_u32(CODE + i as u32 * 4, *w);
    }
    cpu.invalidate_code(CODE, 8).unwrap();
    cpu.set_pc_with_thumb(CODE);
    let untimed = round_trip_ns(&mut cpu, N, &|c| c.run());
    let sliced = round_trip_ns(&mut cpu, N, &|c| c.run_for(10_000));
    cpu.set_tick(Some(Duration::from_millis(16)));
    let ticking = round_trip_ns(&mut cpu, N, &|c| c.run());
    cpu.set_tick(None);
    let t0 = Instant::now();
    for _ in 0..N {
        let s = cpu.save();
        cpu.restore(&s);
    }
    let save_restore = t0.elapsed().as_nanos() as f64 / N as f64;
    assert_eq!(cpu.pc(), CODE + 4);
    eprintln!("{} host call round trip: untimed {untimed:.0} ns, sliced {sliced:.0} ns, ticking {ticking:.0} ns, save+restore {save_restore:.0} ns", backend.name());
    assert!(untimed > 0.0 && sliced > 0.0 && ticking > 0.0);
}

fn multi_access_instructions_never_replay_after_a_stop(backend: Backend) {
    let mut p = Probe::new(backend);
    let n = p.stop_inside(
        0xE8A0_001E,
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
    p.stop_inside(
        0xE8B6_0780,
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
    p.stop_inside(
        0xE92D_00F0,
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
    p.stop_inside(
        0xE1C0_20F0,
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

fn swap_and_vector_stores_never_replay_after_a_stop(backend: Backend) {
    let mut p = Probe::new(backend);
    p.stop_inside(
        0xE100_1092,
        &|c| {
            put(c, DATA, &[5]);
            c.set_reg(0, DATA);
            c.set_reg(1, 0);
            c.set_reg(2, 7);
        },
        &|c| put(c, DATA, &[9]),
        &|c| {
            assert_eq!(c.reg(1), 5, "swp loaded twice");
            assert_eq!(words(c, DATA, 1), [9], "swp stored twice");
        },
    );
    let n = p.stop_inside(
        0xECA0_0B04,
        &|c| {
            put(c, DATA, &[0; 4]);
            let mut s = c.save();
            s.d[0] = 0x1111_1111_2222_2222;
            s.d[1] = 0x3333_3333_4444_4444;
            s.regs[0] = DATA;
            c.restore(&s);
        },
        &|c| put(c, DATA, &[0xE0, 0xE1, 0xE2, 0xE3]),
        &|c| {
            assert_eq!(words(c, DATA, 4), [0xE0, 0xE1, 0xE2, 0xE3], "vstmia replayed its stores");
            assert_eq!(c.reg(0), DATA + 16);
        },
    );
    assert!(n >= 2);
}

fn interleaved_stores_land_exactly_once(backend: Backend) {
    let mut p = Probe::new(backend);
    p.load(CODE, &[0xE480_5004, 0xE254_4001, 0x1AFF_FFFC, SVC0]);
    for k in (1..=64u32).step_by(3) {
        put(&mut p.cpu, DATA, &[0; 64]);
        p.cpu.set_reg(0, DATA);
        p.cpu.set_reg(4, 64);
        p.cpu.set_reg(5, 0xA);
        p.cpu.set_pc_with_thumb(CODE);
        p.count.set(0);
        p.stop_at.set(k as u64);
        assert!(matches!(p.go(), RunExit::Timeout));
        p.stop_at.set(0);
        put(&mut p.cpu, DATA, &[0xB; 64]);
        assert!(matches!(p.go(), RunExit::Svc(0)));
        let want: Vec<u32> = (0..64).map(|i| if i < k { 0xB } else { 0xA }).collect();
        assert_eq!(words(&p.cpu, DATA, 64), want, "stop after store {k}");
        assert_eq!(p.cpu.reg(0), DATA + 256);
    }
}

fn exclusive_increments_stay_exact_across_stops(backend: Backend) {
    const PER_THREAD: u32 = 300;
    let mut p = Probe::new(backend);
    p.load(CODE, &[0xE190_1F9F, 0xE281_1001, 0xE180_2F91, 0xE352_0000, 0x1AFF_FFFA, 0xE254_4001, 0x1AFF_FFF8, SVC0]);
    put(&mut p.cpu, DATA, &[0]);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut states: Vec<CpuState> = (0..2)
        .map(|_| {
            p.cpu.set_reg(0, DATA);
            p.cpu.set_reg(4, PER_THREAD);
            p.cpu.set_pc_with_thumb(CODE);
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

fn instruction_count_stops_before_the_next_instruction(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    let mut code = vec![0xE280_0001u32; 64];
    code.push(SVC0);
    put(&mut cpu, CODE, &code);
    cpu.invalidate_code(CODE, code.len() as u32 * 4).unwrap();
    for n in [1usize, 5, 37, 63] {
        cpu.set_reg(0, 0);
        cpu.set_pc_with_thumb(CODE);
        assert!(matches!(cpu.run_steps(n), RunExit::Timeout));
        assert_eq!(cpu.reg(0), n as u32);
        assert_eq!(cpu.pc(), CODE + n as u32 * 4);
    }
}

fn faulting_store_stops_before_later_stores(backend: Backend) {
    let mut p = Probe::new(backend);
    p.load(CODE, &[0xE582_1000, 0xE584_3000, SVC0]);
    assert!(p.cpu.protect(DATA + 0x1000, 0x1000, 1));
    for bad in [DATA + 0x1000, 0x5000_0000] {
        put(&mut p.cpu, DATA, &[0x77]);
        p.cpu.set_reg(1, 0x11);
        p.cpu.set_reg(2, bad);
        p.cpu.set_reg(3, 0x33);
        p.cpu.set_reg(4, DATA);
        p.cpu.set_pc_with_thumb(CODE);
        assert!(matches!(p.go(), RunExit::Fault(_)), "store to {bad:#x}");
        assert_eq!(p.cpu.pc(), CODE);
        assert_eq!(words(&p.cpu, DATA, 1), [0x77], "a store after the fault ran");
    }
}

fn watchdog_stops_a_tight_loop(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    put(&mut cpu, CODE, &[0xE280_0001, 0xEAFF_FFFD]);
    cpu.invalidate_code(CODE, 8).unwrap();
    cpu.set_reg(0, 0);
    cpu.set_pc_with_thumb(CODE);
    let t0 = Instant::now();
    assert_eq!(cpu.run_for(20_000), RunExit::Timeout);
    assert!(t0.elapsed() < Duration::from_secs(2));
    assert!(cpu.reg(0) > 0);
    assert!(cpu.pc() == CODE || cpu.pc() == CODE + 4);
    cpu.set_tick(Some(Duration::from_millis(5)));
    assert_eq!(cpu.run(), RunExit::Timeout);
    assert!(cpu.take_tick());
    cpu.set_tick(None);
}

fn exits_match_unicorn(backend: Backend) {
    let _serial = serial();
    let cases: &[(u32, u32, RunExit, u32, Option<(bool, u64)>)] = &[
        (0xE7F0_00F0, DATA, RunExit::Fault(format!("INSN_INVALID at pc {CODE:#x}")), CODE, None),
        (0xE120_0070, DATA, RunExit::Fault(format!("unexpected cpu exception 7 at pc {CODE:#x}")), CODE, None),
        (0xE320_F001, DATA, RunExit::Timeout, CODE + 4, None),
        (0xE320_F004, DATA, RunExit::Svc(0), CODE + 8, None),
        (0xE190_1F9F, DATA + 1, RunExit::Fault(format!("unexpected cpu exception 4 at pc {CODE:#x}")), CODE, None),
        (0xE100_1092, DATA + 1, RunExit::Fault(format!("unexpected cpu exception 4 at pc {CODE:#x}")), CODE, None),
        (0xEE1D_0F70, DATA, RunExit::Svc(0), CODE + 8, None),
        (0xEF00_0012, DATA, RunExit::Svc(0x12), CODE + 4, None),
        (0xE590_1000, 0, RunExit::Fault(format!("READ_UNMAPPED at pc {CODE:#x}: read of 4 bytes at 0x0")), CODE, Some((false, 0))),
        (0xE580_1000, 4, RunExit::Fault(format!("WRITE_UNMAPPED at pc {CODE:#x}: write of 4 bytes at 0x4")), CODE, Some((true, 4))),
        (0xE590_1000, 0x3fff_fffe, RunExit::Fault(format!("READ_UNMAPPED at pc {CODE:#x}: read of 4 bytes at 0x40000000")), CODE, Some((false, 0x4000_0000))),
        (0xE12F_FF10, 0x7000_0000, RunExit::Fault("FETCH_UNMAPPED at pc 0x70000000: read of 4 bytes at 0x70000000".into()), 0x7000_0000, Some((false, 0x7000_0000))),
        (0xE8B0_0006, DATA + 1, RunExit::Svc(0), CODE + 8, None),
    ];
    for (insn, r0, want, pc, fault) in cases {
        let mut cpu = Cpu::with_backend(backend).unwrap();
        put(&mut cpu, CODE, &[*insn, SVC0]);
        put(&mut cpu, DATA, &[0x0001_0011, 0x2222_3333]);
        cpu.set_thread_register(0x5555);
        cpu.set_reg(0, *r0);
        cpu.set_pc_with_thumb(CODE);
        let exit = cpu.run_for(200_000);
        assert_eq!((&exit, cpu.pc(), cpu.take_fault()), (want, *pc, *fault), "{insn:#010x} on {}", backend.name());
        if *insn == 0xEE1D_0F70 {
            assert_eq!(cpu.reg(0), 0x5555);
        }
    }
}

fn self_modifying_code_is_seen(backend: Backend) {
    let _serial = serial();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    put(&mut cpu, CODE, &[0xE3A0_0001, SVC0, 0xE581_2000, SVC0]);
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run(), RunExit::Svc(0));
    assert_eq!(cpu.reg(0), 1);
    cpu.set_reg(1, CODE);
    cpu.set_reg(2, 0xE3A0_0002);
    cpu.set_pc_with_thumb(CODE + 8);
    assert_eq!(cpu.run(), RunExit::Svc(0));
    cpu.set_pc_with_thumb(CODE);
    assert_eq!(cpu.run(), RunExit::Svc(0));
    assert_eq!(cpu.reg(0), 2);
}

fn host_floats() -> [u32; 4] {
    let (one, three, tiny) = std::hint::black_box((1.0f32, 3.0f32, f32::from_bits(0x0020_0000)));
    [one / three, -one / three, tiny * three, tiny / three].map(f32::to_bits)
}

fn host_floats_ignore_the_guest_mode(backend: Backend) {
    let _serial = serial();
    let expected = host_floats();
    let mut cpu = Cpu::with_backend(backend).unwrap();
    for (i, w) in [0xeec0_0a81, 0xe594_1000, 0xeec0_1a81, SVC0].into_iter().enumerate() {
        cpu.mem_mut().write_u32(CODE + 4 * i as u32, w);
    }
    cpu.invalidate_code(CODE, 16).unwrap();
    for mode in [0x0040_0000, 0x0080_0000, 0x00c0_0000, 0x0100_0000, 0x03c0_0000] {
        for base in [DATA, DATA + PAGE_SIZE - 2] {
            cpu.set_fpscr(mode);
            cpu.set_reg(4, base);
            cpu.set_pc_with_thumb(CODE);
            assert!(matches!(cpu.run(), RunExit::Svc(0)));
            assert_eq!(host_floats(), expected, "guest mode {mode:#x}");
        }
    }
}

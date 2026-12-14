use super::super::gen::Rng;
use super::super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::vfp::FpSysReg;
use crate::arm::ir::{Instr, Op, VfpOp};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

pub const SLOT: u32 = CODE + 0x800;
const DATA_BASE: u32 = 0x20000;
const DATA_SIZE: u32 = 0x8000;
pub const DATA_MID: u32 = DATA_BASE + DATA_SIZE / 2;
const STATE_CPSR: u32 = 0xf80f_0000;
const MAX_REPORTED: usize = 40;
const READ_ONLY_PAGE: u32 = DATA_MID + 0x1000;
const NO_ACCESS_PAGE: u32 = DATA_MID - 0x2000;
const FPSCR_BITS: u32 = 0xfff7_009f;

pub struct Case {
    pub class: &'static str,
    pub word: u32,
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

pub fn address(rng: &mut Rng) -> u32 {
    let v = DATA_MID.wrapping_add(rng.below(0x3000)).wrapping_sub(0x1800);
    match rng.below(4) {
        0 | 1 => v & !7,
        2 => v & !3,
        _ => v,
    }
}

fn register_value(rng: &mut Rng) -> u32 {
    match rng.below(10) {
        0..=4 => address(rng),
        5 => rng.below(64).wrapping_sub(16),
        6 => rng.pick(&[0, 1, 0xffff_ffff, 0x8000_0000, 0x7fff_ffff, 0xffff, 0x8000, 0x7f, 0x80, 0xff, 32, 31, 0xfffe, 0x8001]),
        7 => rng.below(0x40) * 8,
        _ => rng.u32(),
    }
}

pub fn f32_value(rng: &mut Rng) -> u32 {
    let sign = if rng.chance(1, 2) { 0x8000_0000 } else { 0 };
    let frac = rng.u32() & 0x007f_ffff;
    sign | match rng.below(16) {
        0 => 0,
        1 => 0x7f80_0000,
        2 => 0x7fc0_0000 | (frac & 0x003f_ffff) * rng.below(2),
        3 => 0x7f80_0000 | (frac & 0x003f_ffff).max(1),
        4 => frac.max(1) >> rng.below(23),
        5 => rng.pick(&[0x0080_0000, 0x7f7f_ffff, 0x007f_ffff, 0x0000_0001, 0x0080_0001, 0x00ff_ffff]),
        6 => ((rng.below(64) as f32) * if rng.chance(1, 2) { 1.0 } else { 0.25 }).to_bits(),
        7 => rng.pick(&[0x4f00_0000, 0x4eff_ffff, 0x4f80_0000, 0x4f7f_ffff, 0x46ff_fe00, 0x4700_0000, 0x477f_ff00, 0x4780_0000, 0x5f00_0000, 0x5f80_0000]),
        8 => (rng.below(1000) as f32 + 0.5).to_bits(),
        9 => rng.pick(&[0x3f80_0000, 0x4000_0000, 0x3f00_0000, 0x4040_0000, 0x3fc0_0000, 0x3f7f_ffff, 0x3f80_0001]),
        10 => (rng.pick(&[0xfd, 0xfe, 0x7f, 0x80]) << 23) | frac,
        11 => (rng.pick(&[1, 2, 3]) << 23) | frac,
        12 => (rng.below(48) + 0x60) << 23 | frac,
        _ => rng.u32() & 0x7fff_ffff,
    }
}

pub fn f64_value(rng: &mut Rng) -> u64 {
    let sign = if rng.chance(1, 2) { 1u64 << 63 } else { 0 };
    let frac = rng.next() & 0x000f_ffff_ffff_ffff;
    sign | match rng.below(16) {
        0 => 0,
        1 => 0x7ff0_0000_0000_0000,
        2 => 0x7ff8_0000_0000_0000 | (frac & 0x0007_ffff_ffff_ffff) * rng.below(2) as u64,
        3 => 0x7ff0_0000_0000_0000 | (frac & 0x0007_ffff_ffff_ffff).max(1),
        4 => frac.max(1) >> rng.below(52),
        5 => rng.pick(&[0x0010_0000_0000_0000, 0x7fef_ffff_ffff_ffff, 0x000f_ffff_ffff_ffff, 1, 0x380f_ffff_e000_0000, 0x3690_0000_0000_0000, 0x47ef_ffff_e000_0000]),
        6 => ((rng.below(64) as f64) * if rng.chance(1, 2) { 1.0 } else { 0.25 }).to_bits(),
        7 => rng.pick(&[0x41e0_0000_0000_0000, 0x41df_ffff_ffc0_0000, 0x41f0_0000_0000_0000, 0x41ef_ffff_ffe0_0000, 0x40df_ffc0_0000_0000, 0x40e0_0000_0000_0000, 0x41ef_ffff_ffff_ffff, 0x41e0_0000_0000_0001]),
        8 => (rng.below(1000) as f64 + 0.5).to_bits(),
        9 => (f32::from_bits(f32_value(rng)) as f64).to_bits() & !(1 << 63),
        10 => (rng.pick(&[0x7fd, 0x7fe, 0x3ff, 0x47f, 0x480, 0x380, 0x36a]) << 52) | frac,
        11 => (rng.pick(&[1, 2, 3]) << 52) | frac,
        12 => (rng.next() & 0x000f_ffff_e000_0000) | (rng.pick(&[0x47e, 0x47f, 0x380, 0x381, 0x36a, 0x369]) << 52),
        _ => rng.next() & 0x7fff_ffff_ffff_ffff,
    }
}

pub fn int_lanes(rng: &mut Rng) -> u64 {
    let mut v = 0u64;
    let size = rng.below(4);
    let bits = 8u32 << size;
    for i in 0..(64 / bits) {
        let x: u64 = match rng.below(6) {
            0 => 0,
            1 => u64::MAX,
            2 => 1u64 << (bits - 1),
            3 => (1u64 << (bits - 1)) - 1,
            4 => rng.below(8) as u64,
            _ => rng.next(),
        };
        let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
        v |= (x & mask) << (i * bits);
    }
    v
}

pub fn d_value(rng: &mut Rng) -> u64 {
    match rng.below(8) {
        0..=2 => f64_value(rng),
        3..=5 => f32_value(rng) as u64 | (f32_value(rng) as u64) << 32,
        6 => int_lanes(rng),
        _ => rng.next(),
    }
}

pub fn fpscr_value(rng: &mut Rng, vectors: bool) -> u32 {
    let mut v = rng.u32() & 0xf000_0000;
    v |= rng.below(4) << 22;
    if rng.chance(1, 2) {
        v |= 1 << 24;
    }
    if rng.chance(1, 2) {
        v |= 1 << 25;
    }
    if rng.chance(1, 4) {
        v |= rng.u32() & 0x9f;
    }
    if vectors && rng.chance(1, 3) {
        v |= rng.below(8) << 16 | rng.below(4) << 20;
    } else if rng.chance(1, 8) {
        v |= rng.u32() & 0x0037_0000;
    }
    v & FPSCR_BITS
}

fn skipped(instr: &Instr) -> bool {
    matches!(instr.op, Op::Unsupported | Op::Vfp(VfpOp::WriteSys { reg: FpSysReg::Fpexc, .. }))
}

struct Side {
    cpu: Cpu,
    writes: Rc<RefCell<Vec<(u32, u32)>>>,
}

fn setup(cpu: &mut Cpu, word: u32, state: &CpuState) {
    cpu.mem_mut().write_u32(SLOT, word);
    cpu.invalidate_code(SLOT & !0xfff, 0x1000).unwrap();
    cpu.restore(state);
}

fn describe(s: &CpuState, regs: &[usize]) -> String {
    let mut out = String::new();
    for (i, r) in s.regs.iter().enumerate() {
        let _ = write!(out, "r{i}={r:#x} ");
    }
    let _ = write!(out, "cpsr={:#010x} fpscr={:#010x}", s.cpsr, s.fpscr);
    for &d in regs {
        let _ = write!(out, " d{d}={:#018x}", s.d[d]);
    }
    out
}

fn normalise(exit: RunExit, fault: Option<(bool, u64)>, pc: u32) -> (RunExit, Option<(bool, u64)>) {
    match &exit {
        RunExit::Fault(m) if m.starts_with("FETCH_") && m.contains(&format!("at pc {pc:#x}:")) => (RunExit::Timeout, None),
        _ => (exit, fault),
    }
}

pub fn run(name: &str, default_seed: u64, classes: &[&'static str], vectors: bool, mut generate: impl FnMut(&mut Rng) -> Case) {
    let _serial = serial();
    let cases = env_u64("APPEMULON_FUZZ_CASES", 300_000);
    let seed = env_u64("APPEMULON_FUZZ_SEED", default_seed);
    let mut rng = Rng::new(seed);
    let mut unicorn = Side { cpu: Cpu::with_backend(Backend::Unicorn).unwrap(), writes: Rc::new(RefCell::new(Vec::new())) };
    let log = unicorn.writes.clone();
    match &mut unicorn.cpu.engine {
        Engine::Unicorn(u) => {
            u.uc.add_mem_hook(HookType::MEM_WRITE, 1, 0, move |_uc, _kind, addr, size, _value| {
                log.borrow_mut().push((addr as u32, size as u32));
                true
            })
            .unwrap();
        }
        _ => unreachable!(),
    }
    let mut interp = Cpu::with_backend(Backend::Interp).unwrap();
    let mut jit = jit_cpu();
    let mut jit_failures: Vec<String> = Vec::new();
    let fill: Vec<u32> = (0..0x400).map(|i| 0xEF00_0000 | (0x100 + i)).collect();
    for cpu in [&mut unicorn.cpu, &mut interp, &mut jit] {
        put(cpu, CODE, &fill);
        assert!(cpu.protect(READ_ONLY_PAGE, PAGE_SIZE, 1));
        assert!(cpu.protect(NO_ACCESS_PAGE, PAGE_SIZE, 0));
    }
    let mut ran: HashMap<&'static str, (u64, u64, u64)> = HashMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0u64;
    let mut diverged = 0u64;
    let mut undefined = 0u64;
    let mut data = vec![0u8; DATA_SIZE as usize];
    for case in 0..cases {
        if case % 512 == 0 {
            for chunk in data.chunks_mut(8) {
                let v = if rng.chance(1, 2) { d_value(&mut rng) } else { rng.next() };
                chunk.copy_from_slice(&v.to_le_bytes());
            }
            unicorn.cpu.mem_mut().write_bytes(DATA_BASE, &data);
            interp.mem_mut().write_bytes(DATA_BASE, &data);
            jit.mem_mut().write_bytes(DATA_BASE, &data);
        }
        let Case { class, word } = generate(&mut rng);
        let instr = decode(word, &DecodeCtx { pc: SLOT, thumb: false, in_it: false, last_in_it: false });
        let entry = ran.entry(class).or_default();
        if skipped(&instr) {
            entry.1 += 1;
            continue;
        }
        entry.0 += 1;
        if matches!(instr.op, Op::Undefined) {
            undefined += 1;
            entry.2 += 1;
        }
        let mut state = unicorn.cpu.save();
        for r in 0..15 {
            state.regs[r] = register_value(&mut rng);
        }
        state.regs[15] = SLOT;
        state.cpsr = (0x4000_01d3 & !STATE_CPSR) | (rng.u32() & STATE_CPSR);
        state.fpscr = fpscr_value(&mut rng, vectors);
        for d in state.d.iter_mut() {
            *d = d_value(&mut rng);
        }
        setup(&mut unicorn.cpu, word, &state);
        setup(&mut interp, word, &state);
        setup(&mut jit, word, &state);
        if let Err(e) = jit_step(&mut jit, &state) {
            if jit_failures.len() < MAX_REPORTED {
                jit_failures.push(format!("case {case} {word:#010x} `{instr}`: {e}"));
            }
        }
        unicorn.writes.borrow_mut().clear();
        let uexit = unicorn.cpu.run_steps(1);
        let ufault = unicorn.cpu.take_fault();
        let mut old: BTreeMap<u32, u8> = BTreeMap::new();
        for &(addr, size) in unicorn.writes.borrow().iter() {
            for i in 0..size {
                let a = addr.wrapping_add(i);
                if interp.mem().is_valid(a, 1) {
                    old.entry(a).or_insert(interp.mem().read_u8(a));
                }
            }
        }
        if let Engine::Interp(i) = &mut interp.engine {
            i.interp.mem.start_journal();
        }
        let iexit = interp.run_steps(1);
        let ifault = interp.take_fault();
        if let Engine::Interp(i) = &mut interp.engine {
            for &(a, b) in i.interp.mem.journal() {
                old.entry(a).or_insert(b);
            }
            i.interp.mem.stop_journal();
        }
        let (u, i) = (unicorn.cpu.save(), interp.save());
        let mut diff = String::new();
        let (uexit, ufault) = normalise(uexit, ufault, u.regs[15]);
        let split = matches!((ufault, ifault), (Some((true, ua)), Some((true, ia))) if ua >> 12 == ia >> 12);
        let same_fault = ufault.is_some() && ((uexit == iexit && ufault == ifault) || split);
        if (uexit != iexit || ufault != ifault) && !split {
            let _ = write!(diff, "exit: unicorn {uexit:?} {ufault:?}, interp {iexit:?} {ifault:?}; ");
        }
        for r in 0..16 {
            if u.regs[r] != i.regs[r] {
                let _ = write!(diff, "r{r}: unicorn {:#x} interp {:#x}; ", u.regs[r], i.regs[r]);
            }
        }
        if u.cpsr != i.cpsr {
            let _ = write!(diff, "cpsr: unicorn {:#010x} interp {:#010x}; ", u.cpsr, i.cpsr);
        }
        if u.fpscr != i.fpscr {
            let _ = write!(diff, "fpscr: unicorn {:#010x} interp {:#010x}; ", u.fpscr, i.fpscr);
        }
        let mut touched = Vec::new();
        for d in 0..32 {
            if u.d[d] != i.d[d] {
                touched.push(d);
                let _ = write!(diff, "d{d}: unicorn {:#x} interp {:#x}; ", u.d[d], i.d[d]);
            }
        }
        for (&a, &b) in &old {
            let (x, y) = (unicorn.cpu.mem().read_u8(a), interp.mem().read_u8(a));
            if x != y && !same_fault {
                let _ = write!(diff, "mem {a:#x}: unicorn {x:#04x} interp {y:#04x}; ");
            }
            unicorn.cpu.mem_mut().write_u8(a, b);
            interp.mem_mut().write_u8(a, b);
            jit.mem_mut().write_u8(a, b);
        }
        checked += 1;
        if !diff.is_empty() {
            diverged += 1;
        }
        if !diff.is_empty() && failures.len() < MAX_REPORTED {
            let mut regs: Vec<usize> = touched.clone();
            for r in [(word >> 12) & 0xf | (word >> 18) & 0x10, (word >> 16) & 0xf | (word >> 3) & 0x10, word & 0xf | (word >> 1) & 0x10] {
                for k in 0..4 {
                    let d = (r + k) as usize;
                    if d < 32 && !regs.contains(&d) {
                        regs.push(d);
                    }
                }
            }
            failures.push(format!("case {case} [{class}] {word:#010x} `{instr}`: {}\n    before: {}", diff.trim_end_matches("; "), describe(&state, &regs)));
        }
    }
    let mut cover: Vec<String> = classes.iter().map(|c| ran.get(c).map_or((0, 0, 0), |e| *e)).zip(classes).map(|((run, skip, undef), c)| format!("{c} {}/{}/{}", run - undef, run, run + skip)).collect();
    cover.sort();
    eprintln!("{name}: {checked} of {cases} cases compared ({undefined} undefined, seed {seed:#x}); per class defined/run/generated: {}", cover.join(", "));
    assert!(jit_failures.is_empty(), "{} jit divergences from the interpreter:\n{}", jit_failures.len(), jit_failures.join("\n"));
    assert!(failures.is_empty(), "{diverged} divergences from unicorn:\n{}", failures.join("\n"));
}

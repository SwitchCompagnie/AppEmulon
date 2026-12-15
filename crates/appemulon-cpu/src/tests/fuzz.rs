use super::gen::{instruction, Rng, CLASSES};
use super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::{Hint, Op, SysReg};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

const SLOT: u32 = CODE + 0x800;
pub(super) const DATA_BASE: u32 = 0x20000;
pub(super) const DATA_SIZE: u32 = 0x8000;
const DATA_MID: u32 = DATA_BASE + DATA_SIZE / 2;
pub(super) const STATE_CPSR: u32 = 0xf80f_0000;
pub(super) const MAX_REPORTED: usize = 40;
pub(super) const READ_ONLY_PAGE: u32 = DATA_MID + 0x1000;
pub(super) const NO_ACCESS_PAGE: u32 = DATA_MID - 0x2000;

pub(super) fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

pub(super) fn register_value(rng: &mut Rng) -> u32 {
    match rng.below(8) {
        0..=3 => {
            let v = DATA_MID.wrapping_add(rng.below(0x1000)).wrapping_sub(0x800);
            if rng.chance(3, 4) {
                v & !3
            } else {
                v
            }
        }
        4 => rng.below(40),
        5 => rng.pick(&[0, 1, 0xffff_ffff, 0x8000_0000, 0x7fff_ffff, 0xffff, 0x8000, 0x7f, 0x80, 0xff, 32, 31]),
        6 => CODE + rng.below(0x1000) & !3,
        _ => rng.u32(),
    }
}

fn privileged(w: u32, op: &Op) -> bool {
    let cond = w >> 28;
    let alu = (w >> 21) & 15;
    let data_processing = w & 0x0c00_0000 == 0 && !(w & 0x0200_0000 == 0 && w & 0x90 == 0x90) && !(w & 0x0190_0000 == 0x0100_0000);
    let misc = w & 0x0f90_0000 == 0x0100_0000 && w & 0x0200_0000 == 0;
    let msr_imm = w & 0x0fb0_0000 == 0x0320_0000;
    let coproc = (w >> 8) & 15;
    if cond == 0xf {
        return w & 0x0e00_0000 == 0x0800_0000 || w & 0x0ff1_0020 == 0x0100_0000 || w & 0x0ff1_0000 == 0x0101_0000 && w & 0x0000_0200 != 0;
    }
    (data_processing && w & 0x0010_0000 != 0 && (w >> 12) & 15 == 15 && !(8..=11).contains(&alu))
        || (misc && (w & 0x70) == 0 && (w & 0x0040_0000 != 0 || w & 0x0003_0000 != 0 && w & 0x0020_0000 != 0 || w & 0x200 != 0))
        || (msr_imm && (w & 0x0040_0000 != 0 || w & 0x0003_0000 != 0))
        || (w & 0x0e40_0000 == 0x0840_0000)
        || (w & 0x0c00_0000 == 0x0c00_0000 && w & 0x0f00_0000 != 0x0f00_0000 && coproc != 10 && coproc != 11 && !user_coprocessor(op))
}

pub(super) fn user_coprocessor(op: &Op) -> bool {
    matches!(op, Op::Mrc { reg: SysReg::Tpidruro | SysReg::Tpidrurw, .. } | Op::Mcr { reg: SysReg::Tpidrurw | SysReg::Barrier, .. })
}

fn skipped(w: u32, op: &Op) -> bool {
    matches!(op, Op::Unsupported | Op::Hint(Hint::Wfe) | Op::Hint(Hint::Wfi) | Op::SetEnd { big: true }) || privileged(w, op)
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

pub(super) fn describe(s: &CpuState) -> String {
    let mut out = String::new();
    for (i, r) in s.regs.iter().enumerate() {
        let _ = write!(out, "r{i}={r:#x} ");
    }
    let _ = write!(out, "cpsr={:#010x}", s.cpsr);
    out
}

pub(super) fn normalise(exit: RunExit, fault: Option<(bool, u64)>, pc: u32) -> (RunExit, Option<(bool, u64)>) {
    match &exit {
        RunExit::Fault(m) if m.starts_with("FETCH_") && m.contains(&format!("at pc {pc:#x}:")) => (RunExit::Timeout, None),
        _ => (exit, fault),
    }
}

#[test]
#[cfg_attr(target_arch = "aarch64", ignore = "Unicorn emits an undefined vector instruction on ARM64 hosts")]
fn random_arm_instructions_match_unicorn() {
    let _serial = serial();
    let cases = env_u64("APPEMULON_FUZZ_CASES", 300_000);
    let seed = env_u64("APPEMULON_FUZZ_SEED", 0x00c0_ffee_1234_5678);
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
        cpu.set_thread_register(0x1234_5678);
        assert!(cpu.protect(READ_ONLY_PAGE, PAGE_SIZE, 1));
        assert!(cpu.protect(NO_ACCESS_PAGE, PAGE_SIZE, 0));
    }
    let mut ran: HashMap<&'static str, (u64, u64)> = HashMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut checked = 0u64;
    let mut diverged = 0u64;
    let mut data = vec![0u8; DATA_SIZE as usize];
    for case in 0..cases {
        if case % 512 == 0 {
            for b in data.iter_mut() {
                *b = rng.u32() as u8;
            }
            unicorn.cpu.mem_mut().write_bytes(DATA_BASE, &data);
            interp.mem_mut().write_bytes(DATA_BASE, &data);
            jit.mem_mut().write_bytes(DATA_BASE, &data);
        }
        let (class, word) = instruction(&mut rng);
        let instr = decode(word, &DecodeCtx { pc: SLOT, thumb: false, in_it: false, last_in_it: false });
        let entry = ran.entry(class.name).or_default();
        if skipped(word, &instr.op) {
            entry.1 += 1;
            continue;
        }
        entry.0 += 1;
        let mut state = unicorn.cpu.save();
        for r in 0..15 {
            state.regs[r] = register_value(&mut rng);
        }
        state.regs[15] = SLOT;
        state.cpsr = (0x4000_01d3 & !STATE_CPSR) | (rng.u32() & STATE_CPSR);
        state.fpscr = rng.u32() & 0xf000_0000;
        for d in state.d.iter_mut() {
            *d = rng.next();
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
        let same_fault = ufault.is_some() && uexit == iexit && ufault == ifault;
        if uexit != iexit || ufault != ifault {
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
        for d in 0..32 {
            if u.d[d] != i.d[d] {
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
            failures.push(format!("case {case} [{}] {word:#010x} `{instr}`: {}\n    before: {}", class.name, diff.trim_end_matches("; "), describe(&state)));
        }
    }
    let mut cover: Vec<String> = CLASSES.iter().map(|c| format!("{} {}/{}", c.name, ran.get(c.name).map_or(0, |e| e.0), ran.get(c.name).map_or(0, |e| e.0 + e.1))).collect();
    cover.sort();
    eprintln!("fuzz: {checked} of {cases} cases compared (seed {seed:#x}); per class run/generated: {}", cover.join(", "));
    assert!(jit_failures.is_empty(), "{} jit divergences from the interpreter:\n{}", jit_failures.len(), jit_failures.join("\n"));
    assert!(failures.is_empty(), "{diverged} divergences from unicorn:\n{}", failures.join("\n"));
}

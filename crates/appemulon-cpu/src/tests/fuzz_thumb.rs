use super::fuzz::{
    describe, env_u64, normalise, register_value, user_coprocessor, DATA_BASE, DATA_SIZE, MAX_REPORTED, NO_ACCESS_PAGE, READ_ONLY_PAGE, STATE_CPSR,
};
use super::fuzz_vfp::harness::{d_value, fpscr_value};
use super::gen::Rng;
use super::gen_thumb::{pick_class, thumb_instruction, ThumbClass, IT_BLOCK, THUMB_CLASSES};
use super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::vfp::FpSysReg;
use crate::arm::ir::{Encoding, Hint, Instr, ItState, Op, VfpOp};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use crate::arm::state::CPSR_IT;
use std::fmt::Write;
use unicorn_engine::RegisterARM;

const SLOT: u32 = CODE + 0x800;
const MAX_SEQUENCE: usize = 12;

fn privileged(w: u32, op: &Op) -> bool {
    if w <= 0xffff {
        return w & 0xffe8 == 0xb660;
    }
    let bit = |n: u32| w & (1 << n) != 0;
    if w & 0xf800_d000 == 0xf000_8000 && (w >> 23) & 7 == 7 {
        let op = (w >> 20) & 7;
        if bit(26) {
            return !bit(13) && op >= 6;
        }
        return match op {
            0 | 1 => bit(20) || w & 0x320 != 0,
            2 => (w >> 16) & 15 == 15 && !bit(11) && w & 0x700 != 0,
            5 => true,
            6 | 7 => bit(20) || bit(5),
            _ => false,
        };
    }
    let exception_return = w & 0xffff_8f00 == 0xea5f_0f00 || w & 0xfbff_8f00 == 0xf05f_0f00 || w & 0xff90_f0f0 == 0xfa10_f000 && (w >> 8) & 15 == 15;
    let srs_rfe = w & 0xfe40_0000 == 0xe800_0000 && matches!((w >> 23) & 3, 0 | 3);
    let cp = (w >> 8) & 15;
    let coprocessor = w & 0xec00_0000 == 0xec00_0000 && (w >> 24) & 3 != 3 && cp != 10 && cp != 11 && !user_coprocessor(op);
    exception_return || srs_rfe || coprocessor
}

fn skipped(w: u32, op: &Op) -> bool {
    matches!(op, Op::Unsupported | Op::Hint(Hint::Wfe) | Op::Hint(Hint::Wfi) | Op::SetEnd { big: true } | Op::Vfp(VfpOp::WriteSys { reg: FpSysReg::Fpexc, .. })) || privileged(w, op)
}

fn advance(it: u8) -> u8 {
    if it & 7 == 0 {
        0
    } else {
        (it & 0xe0) | ((it << 1) & 0x1f)
    }
}

fn ctx(pc: u32, it: u8) -> DecodeCtx {
    DecodeCtx { pc, thumb: true, in_it: it & 0xf != 0, last_in_it: it & 0xf == 8 }
}

struct Slot {
    addr: u32,
    word: u32,
    instr: Instr,
    class: &'static str,
}

fn sequence(rng: &mut Rng, ran: &mut HashMap<&'static str, (u64, u64)>) -> Vec<Slot> {
    let mut slots: Vec<Slot> = Vec::new();
    let mut addr = SLOT;
    let mut it = 0u8;
    loop {
        let mut class: &'static ThumbClass = if slots.is_empty() && rng.chance(1, 4) { &IT_BLOCK } else { pick_class(rng) };
        let mut attempts = 0;
        let (word, instr) = loop {
            let word = thumb_instruction(rng, class);
            let instr = decode(word, &ctx(addr, it));
            if !skipped(word, &instr.op) && !(instr.len == 4 && word & 0xffff == 0xbf10) {
                break (word, instr);
            }
            ran.entry(class.name).or_default().1 += 1;
            attempts += 1;
            if attempts % 16 == 0 {
                class = pick_class(rng);
            }
        };
        ran.entry(class.name).or_default().1 += 1;
        it = match instr.op {
            Op::It { firstcond, mask } => firstcond << 4 | mask,
            _ => advance(it),
        };
        slots.push(Slot { addr, word, instr, class: class.name });
        addr += instr.len as u32;
        if it & 0xf == 0 || slots.len() >= MAX_SEQUENCE {
            return slots;
        }
    }
}

fn write_sequence(cpu: &mut Cpu, slots: &[Slot]) {
    for s in slots {
        if s.instr.len == 4 {
            cpu.mem_mut().write_u16(s.addr, (s.word >> 16) as u16);
            cpu.mem_mut().write_u16(s.addr + 2, s.word as u16);
        } else {
            cpu.mem_mut().write_u16(s.addr, s.word as u16);
        }
    }
    cpu.invalidate_code(SLOT & !0xfff, 0x1000).unwrap();
}

fn unicorn_step(cpu: &mut Cpu, until: u32) -> RunExit {
    match &mut cpu.engine {
        Engine::Unicorn(u) => {
            u.begin_run();
            let res = u.emu_until(until as u64, 1);
            u.exit_of(&cpu.mem, res, true)
        }
        _ => unreachable!(),
    }
}

fn set_itstate(cpu: &mut Cpu, it: u8) {
    if let Engine::Unicorn(u) = &mut cpu.engine {
        let cpsr = u.uc.reg_read(RegisterARM::CPSR).unwrap() as u32;
        let cpsr = (cpsr & !CPSR_IT) | (it as u32 & 3) << 25 | (it as u32 >> 2) << 10;
        u.uc.reg_write(RegisterARM::CPSR, cpsr as u64).unwrap();
    }
}

fn itstate(cpsr: u32) -> u8 {
    (((cpsr >> 25) & 3) | ((cpsr >> 10) & 0x3f) << 2) as u8
}

fn listing(slots: &[Slot]) -> String {
    slots.iter().map(|s| format!("{:#x}: {} `{}`", s.addr, Encoding { word: s.word, thumb: true }, s.instr)).collect::<Vec<_>>().join("; ")
}

#[test]
#[cfg_attr(target_arch = "aarch64", ignore = "Unicorn emits an undefined vector instruction on ARM64 hosts")]
fn random_thumb_instructions_match_unicorn() {
    let _serial = serial();
    let cases = env_u64("APPEMULON_FUZZ_CASES", 300_000);
    let seed = env_u64("APPEMULON_FUZZ_SEED", 0x7468_756d_6232_3021);
    let mut rng = Rng::new(seed);
    let mut unicorn = Cpu::with_backend(Backend::Unicorn).unwrap();
    let writes: Rc<RefCell<Vec<(u32, u32)>>> = Rc::new(RefCell::new(Vec::new()));
    let log = writes.clone();
    match &mut unicorn.engine {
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
    let fill: Vec<u32> = (0..0x400u32).map(|i| 0xdf00_df00 | (i & 0xff) << 16 | ((i + 1) & 0xff)).collect();
    for cpu in [&mut unicorn, &mut interp, &mut jit] {
        put(cpu, CODE, &fill);
        cpu.set_thread_register(0x1234_5678);
        assert!(cpu.protect(READ_ONLY_PAGE, PAGE_SIZE, 1));
        assert!(cpu.protect(NO_ACCESS_PAGE, PAGE_SIZE, 0));
    }
    let mut ran: HashMap<&'static str, (u64, u64)> = HashMap::new();
    let mut failures: Vec<String> = Vec::new();
    let (mut checked, mut steps, mut in_block, mut diverged, mut unpredictable, mut imprecise, mut uncheckable) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut data = vec![0u8; DATA_SIZE as usize];
    let mut case = 0u64;
    while checked < cases {
        if case % 512 == 0 {
            for b in data.iter_mut() {
                *b = rng.u32() as u8;
            }
            unicorn.mem_mut().write_bytes(DATA_BASE, &data);
            interp.mem_mut().write_bytes(DATA_BASE, &data);
            jit.mem_mut().write_bytes(DATA_BASE, &data);
        }
        case += 1;
        let slots = sequence(&mut rng, &mut ran);
        let mut state = unicorn.save();
        for r in 0..15 {
            state.regs[r] = register_value(&mut rng);
        }
        state.regs[15] = SLOT;
        state.cpsr = (0x4000_01d3 & !STATE_CPSR) | (rng.u32() & STATE_CPSR) | CPSR_THUMB;
        state.fpscr = fpscr_value(&mut rng, true);
        for d in state.d.iter_mut() {
            *d = d_value(&mut rng);
        }
        for cpu in [&mut unicorn, &mut interp, &mut jit] {
            write_sequence(cpu, &slots);
            cpu.restore(&state);
        }
        let mut old: BTreeMap<u32, u8> = BTreeMap::new();
        let mut diff = String::new();
        let mut failed_at = 0;
        let mut model = 0u8;
        for (n, slot) in slots.iter().enumerate() {
            let before = interp.save();
            let until = slot.addr + slot.instr.len as u32;
            if let Engine::Interp(i) = &mut interp.engine {
                i.interp.mem.start_journal();
            }
            let iexit = interp.run_steps(1);
            if let Err(e) = jit_step(&mut jit, &before) {
                if jit_failures.len() < MAX_REPORTED {
                    jit_failures.push(format!("case {case} step {n} [{}] {}\n    {e}", slot.class, listing(&slots)));
                }
            }
            let ifault = interp.take_fault();
            if let Engine::Interp(i) = &mut interp.engine {
                for &(a, b) in i.interp.mem.journal() {
                    old.entry(a).or_insert(b);
                }
                i.interp.mem.stop_journal();
            }
            let i = interp.save();
            let jumped = i.regs[15] != until && iexit == RunExit::Timeout;
            if jumped && itstate(i.cpsr) & 0xf != 0 {
                unpredictable += 1;
                break;
            }
            let completed = iexit == RunExit::Timeout || matches!(slot.instr.op, Op::Svc { .. });
            let expected = match slot.instr.op {
                Op::It { firstcond, mask } if completed => firstcond << 4 | mask,
                _ if completed => advance(model),
                _ => model,
            };
            if jumped && i.regs[15] == slot.addr {
                uncheckable += 1;
                break;
            }
            set_itstate(&mut unicorn, model);
            let stop = if jumped {
                unicorn.invalidate_code(i.regs[15], 4).unwrap();
                i.regs[15]
            } else {
                until
            };
            writes.borrow_mut().clear();
            let uexit = unicorn_step(&mut unicorn, stop);
            let ufault = unicorn.take_fault();
            for &(addr, size) in writes.borrow().iter() {
                for k in 0..size {
                    let a = addr.wrapping_add(k);
                    if interp.mem().is_valid(a, 1) {
                        old.entry(a).or_insert(interp.mem().read_u8(a));
                    }
                }
            }
            let u = unicorn.save();
            steps += 1;
            if itstate(before.cpsr) & 0xf != 0 {
                in_block += 1;
            }
            let entry = ran.entry(slot.class).or_default();
            entry.0 += 1;
            let (uexit, ufault) = normalise(uexit, ufault, u.regs[15]);
            if jumped && i.cpsr & CPSR_THUMB == 0 && u.regs[15] != i.regs[15] {
                uncheckable += 1;
                break;
            }
            if model & 0xf != 0 && (ufault.is_some() || ifault.is_some()) {
                imprecise += 1;
                break;
            }
            let same_fault = ufault.is_some() && ufault == ifault;
            if (uexit != iexit && !same_fault) || ufault != ifault {
                let _ = write!(diff, "exit: unicorn {uexit:?} {ufault:?}, interp {iexit:?} {ifault:?}; ");
            }
            for r in 0..16 {
                if u.regs[r] != i.regs[r] {
                    let _ = write!(diff, "r{r}: unicorn {:#x} interp {:#x}; ", u.regs[r], i.regs[r]);
                }
            }
            if (u.cpsr ^ i.cpsr) & !CPSR_IT != 0 {
                let _ = write!(diff, "cpsr: unicorn {:#010x} interp {:#010x}; ", u.cpsr, i.cpsr);
            }
            if itstate(i.cpsr) != expected {
                let _ = write!(diff, "itstate: interp {:#04x} expected {expected:#04x}; ", itstate(i.cpsr));
            }
            if iexit != RunExit::Timeout && itstate(u.cpsr) != expected {
                let _ = write!(diff, "itstate: unicorn {:#04x} expected {expected:#04x}; ", itstate(u.cpsr));
            }
            if u.fpscr != i.fpscr {
                let _ = write!(diff, "fpscr: unicorn {:#010x} interp {:#010x}; ", u.fpscr, i.fpscr);
            }
            for d in 0..32 {
                if u.d[d] != i.d[d] {
                    let _ = write!(diff, "d{d}: unicorn {:#x} interp {:#x}; ", u.d[d], i.d[d]);
                }
            }
            for &a in old.keys() {
                let (x, y) = (unicorn.mem().read_u8(a), interp.mem().read_u8(a));
                if x != y && !same_fault {
                    let _ = write!(diff, "mem {a:#x}: unicorn {x:#04x} interp {y:#04x}; ");
                }
            }
            if !diff.is_empty() {
                failed_at = n;
                let it = itstate(before.cpsr);
                let block = if it & 0xf != 0 { format!(" ({})", ItState(it)) } else { String::new() };
                diff = format!("step {n} at {:#x}{block}: {}\n    before: {}", slot.addr, diff.trim_end_matches("; "), describe(&before));
                break;
            }
            let code = SLOT..slots.last().map_or(SLOT, |s| s.addr + s.instr.len as u32);
            if old.keys().any(|a| code.contains(a)) {
                uncheckable += 1;
                break;
            }
            if iexit != RunExit::Timeout || jumped || slot.instr.op == Op::Hint(Hint::Yield) {
                break;
            }
            model = expected;
            if rng.chance(1, 8) {
                let s = interp.save();
                interp.restore(&s);
            }
        }
        for (&a, &b) in &old {
            unicorn.mem_mut().write_u8(a, b);
            interp.mem_mut().write_u8(a, b);
            jit.mem_mut().write_u8(a, b);
        }
        checked += 1;
        if !diff.is_empty() {
            diverged += 1;
            if failures.len() < MAX_REPORTED {
                failures.push(format!("case {case} [{}] {}\n    {diff}\n    initial: {}", slots[failed_at].class, listing(&slots), describe(&state)));
            }
        }
    }
    let mut cover: Vec<String> = THUMB_CLASSES.iter().map(|c| format!("{} {}/{}", c.name, ran.get(c.name).map_or(0, |e| e.0), ran.get(c.name).map_or(0, |e| e.1))).collect();
    cover.sort();
    eprintln!(
        "thumb fuzz: {checked} sequences, {steps} instructions compared ({in_block} inside IT blocks, {unpredictable} sequences cut at an unpredictable branch inside an IT block, {imprecise} at a memory fault inside an IT block that unicorn does not stop at, {uncheckable} at a branch to itself, an interworking branch unicorn overshoots or a store into the sequence), seed {seed:#x}; per class run/generated: {}",
        cover.join(", ")
    );
    assert!(jit_failures.is_empty(), "{} jit divergences from the interpreter:\n{}", jit_failures.len(), jit_failures.join("\n"));
    assert!(failures.is_empty(), "{diverged} divergences from unicorn:\n{}", failures.join("\n"));
}

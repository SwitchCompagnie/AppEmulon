use super::fuzz::{env_u64, register_value, DATA_BASE, DATA_SIZE, MAX_REPORTED, NO_ACCESS_PAGE, READ_ONLY_PAGE, STATE_CPSR};
use super::fuzz_vfp::harness::{address, d_value, fpscr_value, SLOT};
use super::gen::Rng;
use super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::{Hint, Instr, Op, PC};

const CPSR_THUMB: u32 = 1 << 5;
const LONGEST: u32 = 14;

struct Family {
    name: &'static str,
    seed: u64,
    thumb: bool,
    vectors: bool,
    generate: fn(&mut Rng) -> u32,
}

fn flag_chain(rng: &mut Rng) -> u32 {
    let op = rng.pick(&[0, 2, 5, 5, 6, 6, 7, 8, 9, 10, 13, 13, 15]);
    let s = (matches!(op, 8..=10) || rng.chance(3, 4)) as u32;
    let cond = if rng.chance(1, 4) { rng.below(14) } else { 14 };
    let (rd, rn) = (if matches!(op, 8..=10) { 0 } else { rng.below(13) }, if matches!(op, 13 | 15) { 0 } else { rng.below(13) });
    let shift = if rng.chance(1, 2) { rng.below(128) << 5 } else { 0 };
    cond << 28 | op << 21 | s << 20 | rn << 16 | rd << 12 | shift | rng.below(13)
}

fn arm(rng: &mut Rng) -> u32 {
    if rng.chance(1, 4) {
        flag_chain(rng)
    } else {
        super::gen::instruction(rng).1
    }
}

fn vfp(rng: &mut Rng) -> u32 {
    if rng.chance(1, 6) {
        arm(rng)
    } else {
        super::fuzz_vfp::generate(rng).word
    }
}

fn neon(rng: &mut Rng) -> u32 {
    match rng.below(8) {
        0 => arm(rng),
        1 | 2 => super::fuzz_vfp::generate(rng).word,
        _ => super::fuzz_neon::generate(rng).word,
    }
}

fn thumb(rng: &mut Rng) -> u32 {
    let class = super::gen_thumb::pick_class(rng);
    super::gen_thumb::thumb_instruction(rng, class)
}

const ARM: Family = Family { name: "arm", seed: 0x0a12_b10c_5eed_0001, thumb: false, vectors: true, generate: arm };
const VFP: Family = Family { name: "vfp", seed: 0x0f1b_b10c_5eed_0002, thumb: false, vectors: true, generate: vfp };
const NEON: Family = Family { name: "neon", seed: 0x0e0b_b10c_5eed_0003, thumb: false, vectors: false, generate: neon };
const THUMB: Family = Family { name: "thumb", seed: 0x07bb_b10c_5eed_0004, thumb: true, vectors: true, generate: thumb };

fn leaves(i: &Instr) -> bool {
    match i.op {
        Op::Undefined | Op::Svc { .. } | Op::Bkpt { .. } | Op::Hint(Hint::Yield | Hint::Wfe | Hint::Wfi) => true,
        Op::Alu { rd, .. } | Op::LoadStore { rt: rd, .. } => rd == PC,
        Op::Block { load, list, .. } => load && list & 0x8000 != 0,
        _ => i.is_branch(),
    }
}

fn write_block(cpu: &mut Cpu, rng: &mut Rng, f: &Family) -> Vec<Instr> {
    let ctx = DecodeCtx { pc: SLOT, thumb: f.thumb, in_it: false, last_in_it: false };
    let n = if rng.chance(1, 4) { 1 } else { 1 + rng.below(LONGEST) };
    let mut at = SLOT;
    let mut out = Vec::new();
    while (out.len() as u32) < n {
        let word = (f.generate)(rng);
        let instr = decode(word, &DecodeCtx { pc: at, ..ctx });
        if matches!(instr.op, Op::Unsupported | Op::SetEnd { big: true }) {
            continue;
        }
        if leaves(&instr) && rng.chance(15, 16) {
            continue;
        }
        match (f.thumb, instr.len) {
            (true, 4) => {
                cpu.mem_mut().write_u16(at, (word >> 16) as u16);
                cpu.mem_mut().write_u16(at + 2, word as u16);
            }
            (true, _) => cpu.mem_mut().write_u16(at, word as u16),
            _ => cpu.mem_mut().write_u32(at, word),
        }
        at += instr.len as u32;
        out.push(instr);
    }
    let end = if f.thumb { 0xdf00_df00 } else { SVC0 };
    cpu.mem_mut().write_u32(at, end);
    cpu.invalidate_code(SLOT & !0xfff, 0x1000).unwrap();
    out
}

fn page_edge(rng: &mut Rng) -> u32 {
    let page = rng.pick(&[READ_ONLY_PAGE, NO_ACCESS_PAGE]) + rng.pick(&[0, PAGE_SIZE]);
    page.wrapping_sub(rng.pick(&[1, 1, 2, 3, 4, 7, 8, 12]))
}

fn random_state(rng: &mut Rng, f: &Family, state: &mut CpuState) {
    let calm = rng.chance(3, 4);
    for r in &mut state.regs[..15] {
        *r = match rng.below(16) {
            0 => page_edge(rng),
            1..=14 if calm => address(rng) & !7,
            _ => register_value(rng),
        };
    }
    state.regs[15] = SLOT;
    state.cpsr = 0x1d3 | (rng.u32() & STATE_CPSR) | if f.thumb { CPSR_THUMB } else { 0 };
    let vectors = f.vectors && rng.chance(1, 4);
    state.fpscr = fpscr_value(rng, vectors);
    for d in &mut state.d {
        *d = d_value(rng);
    }
}

fn run(f: &Family) {
    let _serial = serial();
    let cases = env_u64("APPEMULON_FUZZ_CASES", 300_000);
    let seed = env_u64("APPEMULON_FUZZ_SEED", 0) ^ f.seed;
    let mut rng = Rng::new(seed);
    let mut cpu = Cpu::with_backend(Backend::LockstepJit).unwrap();
    cpu.set_thread_register(0x1234_5678);
    assert!(cpu.protect(READ_ONLY_PAGE, PAGE_SIZE, 1));
    assert!(cpu.protect(NO_ACCESS_PAGE, PAGE_SIZE, 0));
    let mut failures = Vec::new();
    let mut data = vec![0u8; DATA_SIZE as usize];
    let mut block = 0u64;
    while checked(&cpu).1 < cases && failures.len() < MAX_REPORTED {
        if block.is_multiple_of(128) {
            for chunk in data.chunks_mut(8) {
                let v = if rng.chance(1, 2) { d_value(&mut rng) } else { rng.next() };
                chunk.copy_from_slice(&v.to_le_bytes());
            }
            cpu.mem_mut().write_bytes(DATA_BASE, &data);
        }
        block += 1;
        let code = write_block(&mut cpu, &mut rng, f);
        let mut state = cpu.save();
        random_state(&mut rng, f, &mut state);
        if let Err(e) = jit_step(&mut cpu, &state) {
            failures.push(format!("block {block} of {} instructions: {e}", code.len()));
        }
    }
    let (blocks, insns) = checked(&cpu);
    eprintln!("fuzz_jit {}: {blocks} blocks, {insns} instructions compared (seed {seed:#x})", f.name);
    assert!(failures.is_empty(), "{} divergences from the interpreter:\n{}", failures.len(), failures.join("\n"));
}

fn checked(cpu: &Cpu) -> (u64, u64) {
    match &cpu.engine {
        Engine::Jit(j) => j.checked(),
        _ => unreachable!(),
    }
}

#[test]
fn random_arm_blocks_match_the_interpreter() {
    run(&ARM);
}

#[test]
fn random_vfp_blocks_match_the_interpreter() {
    run(&VFP);
}

#[test]
fn random_neon_blocks_match_the_interpreter() {
    run(&NEON);
}

#[test]
fn random_thumb_blocks_match_the_interpreter() {
    run(&THUMB);
}

use super::fuzz::{describe, env_u64, DATA_BASE, DATA_SIZE, MAX_REPORTED, NO_ACCESS_PAGE, READ_ONLY_PAGE, STATE_CPSR};
use super::fuzz_vfp::harness::{address, d_value, fpscr_value};
use super::gen::Rng;
use super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::{Addressing, Offset, Op};

const SEGMENTS: u32 = 12;
const COUNTER: u32 = 11;
const LINK: u32 = 14;
const ROUNDS: u32 = 60;
const ALWAYS: u32 = 14;
const VERSIONS: u64 = 3;

struct Program {
    words: Vec<u32>,
    heads: Vec<u32>,
    fixes: Vec<(usize, Target)>,
    bodies: Vec<usize>,
}

#[derive(Clone, Copy)]
enum Target {
    Segment(u32),
    End,
    Subroutine,
}

fn plain(w: u32) -> bool {
    let fields = [w & 15, w >> 8 & 15, w >> 12 & 15, w >> 16 & 15];
    let listed = matches!(decode(w, &at(0)).op, Op::Block { list, .. } if list & (1 << COUNTER | 1 << LINK | 1 << 15) != 0);
    fields.iter().all(|f| !matches!(f, 10 | 11 | 14 | 15)) && !listed
}

fn at(pc: u32) -> DecodeCtx {
    DecodeCtx { pc, thumb: false, in_it: false, last_in_it: false }
}

fn constant(words: &mut Vec<u32>, r: u32, v: u32) {
    words.push(0xe300_0000 | (v & 0xf000) << 4 | r << 12 | v & 0xfff);
    words.push(0xe340_0000 | (v >> 28) << 16 | r << 12 | v >> 16 & 0xfff);
}

impl Program {
    fn random(rng: &mut Rng) -> Program {
        let mut p = Program { words: Vec::new(), heads: Vec::new(), fixes: Vec::new(), bodies: Vec::new() };
        for k in 0..SEGMENTS {
            p.heads.push(p.words.len() as u32);
            p.segment(rng, k);
        }
        let end = p.words.len() as u32;
        p.words.push(SVC0);
        let subroutine = p.words.len() as u32;
        p.body(rng, 3);
        p.words.push(0xe12f_ff1e);
        for (i, target) in std::mem::take(&mut p.fixes) {
            let to = match target {
                Target::Segment(k) => p.heads[k as usize],
                Target::End => end,
                Target::Subroutine => subroutine,
            };
            p.words[i] |= to.wrapping_sub(i as u32 + 2) & 0xff_ffff;
        }
        p
    }

    fn branch(&mut self, cond: u32, link: bool, to: Target) {
        self.fixes.push((self.words.len(), to));
        self.words.push(cond << 28 | 0x0a00_0000 | (link as u32) << 24);
    }

    fn body(&mut self, rng: &mut Rng, longest: u32) {
        let mut left = 1 + rng.below(longest);
        while left > 0 {
            let w = match rng.below(3) {
                0 => super::gen::instruction(rng).1,
                1 => super::fuzz_vfp::generate(rng).word,
                _ => super::fuzz_neon::generate(rng).word,
            };
            let i = decode(w, &at(0));
            let refused = matches!(i.op, Op::Undefined | Op::Unsupported | Op::Svc { .. } | Op::Bkpt { .. } | Op::SetEnd { .. } | Op::Mrs { .. });
            if refused || i.is_branch() || !plain(w) {
                continue;
            }
            let touches_memory = matches!(w >> 25 & 7, 2..=4 | 6) || w >> 24 == 0xf4 || matches!(i.op, Op::LoadStoreDual { .. } | Op::Swap { .. });
            if touches_memory || matches!(i.op, Op::LoadStore { .. }) {
                constant(&mut self.words, w >> 16 & 15, address(rng) & !7);
                if let Op::LoadStore { addr: Addressing { offset: Offset::Reg { rm, .. }, .. }, .. } = i.op {
                    constant(&mut self.words, rm as u32, rng.below(16) * 4);
                }
            }
            self.bodies.push(self.words.len());
            self.words.push(w);
            left -= 1;
        }
    }

    fn segment(&mut self, rng: &mut Rng, k: u32) {
        self.words.push(0xe250_0001 | COUNTER << 16 | COUNTER << 12);
        self.branch(0, false, Target::End);
        self.body(rng, 6);
        if rng.chance(1, 3) {
            self.branch(rng.below(15), true, Target::Subroutine);
        }
        if rng.chance(1, 2) {
            self.body(rng, 3);
        }
        self.branch(rng.below(14), false, Target::Segment(rng.below(SEGMENTS)));
        if k + 1 == SEGMENTS || rng.chance(1, 4) {
            self.branch(ALWAYS, false, Target::Segment(rng.below(SEGMENTS)));
        }
    }
}

struct Outcome {
    exit: RunExit,
    fault: Option<(bool, u64)>,
    state: CpuState,
    data: Vec<u8>,
}

fn write_code(cpu: &mut Cpu, first: usize, words: &[u32]) {
    let at = CODE + 4 * first as u32;
    for (i, w) in words.iter().enumerate() {
        cpu.mem_mut().write_u32(at + 4 * i as u32, *w);
    }
    cpu.invalidate_code(at, 4 * words.len() as u32).unwrap();
}

fn execute(cpu: &mut Cpu, data: &[u8], state: &CpuState) -> Outcome {
    cpu.mem_mut().write_bytes(DATA_BASE, data);
    cpu.take_fault();
    cpu.restore(state);
    let exit = cpu.run();
    let mut after = vec![0; data.len()];
    for (i, b) in after.iter_mut().enumerate() {
        *b = cpu.mem().read_u8(DATA_BASE + i as u32);
    }
    Outcome { exit, fault: cpu.take_fault(), state: cpu.save(), data: after }
}

fn prepared(backend: Backend) -> Cpu {
    let mut cpu = Cpu::with_backend(backend).unwrap();
    cpu.set_thread_register(0x1234_5678);
    assert!(cpu.protect(READ_ONLY_PAGE, PAGE_SIZE, 1));
    assert!(cpu.protect(NO_ACCESS_PAGE, PAGE_SIZE, 0));
    cpu
}

fn run(seed: u64, programs: u64) {
    let seed = env_u64("APPEMULON_FUZZ_SEED", 0) ^ seed;
    let mut rng = Rng::new(seed);
    let (mut jit, mut interp) = (prepared(Backend::Jit), prepared(Backend::Interp));
    let mut data = vec![0u8; DATA_SIZE as usize];
    let mut failures = Vec::new();
    let mut completed = 0;
    for program in 0..programs {
        for chunk in data.chunks_mut(8) {
            chunk.copy_from_slice(&d_value(&mut rng).to_le_bytes());
        }
        let code = Program::random(&mut rng);
        write_code(&mut jit, 0, &code.words);
        write_code(&mut interp, 0, &code.words);
        let mut state = jit.save();
        for r in &mut state.regs[..15] {
            *r = address(&mut rng) & !7;
        }
        state.regs[COUNTER as usize] = ROUNDS;
        state.regs[15] = CODE;
        state.cpsr = 0x1d3 | rng.u32() & STATE_CPSR;
        state.fpscr = fpscr_value(&mut rng, program.is_multiple_of(8));
        for d in &mut state.d {
            *d = d_value(&mut rng);
        }
        for version in 0..VERSIONS {
            if version != 0 {
                let (at, word) = (rng.pick(&code.bodies), 0xe280_0001 | rng.below(10) << 16 | rng.below(10) << 12);
                write_code(&mut jit, at, &[word]);
                write_code(&mut interp, at, &[word]);
            }
            let (a, b) = (execute(&mut jit, &data, &state), execute(&mut interp, &data, &state));
            completed += (b.exit == RunExit::Svc(0)) as u64;
            let (x, y) = (describe(&a.state), describe(&b.state));
            if a.exit != b.exit || a.fault != b.fault || x != y || a.state.d != b.state.d || a.state.fpscr != b.state.fpscr || a.data != b.data {
                failures.push(format!("program {program} version {version}: jit {:?} {:x?}\n  {x}\n  interp {:?} {:x?}\n  {y}", a.exit, a.fault, b.exit, b.fault));
            }
        }
        if failures.len() >= MAX_REPORTED {
            break;
        }
    }
    eprintln!("fuzz_linked: {programs} programs in {VERSIONS} versions, {completed} ran to their end (seed {seed:#x})");
    assert!(failures.is_empty(), "{} divergences from the interpreter:\n{}", failures.len(), failures.join("\n"));
    assert!(completed * 4 > programs * VERSIONS, "too few programs reach their end");
}

#[test]
fn linked_programs_match_the_interpreter() {
    let _serial = serial();
    run(0x011c_ed00_5eed_0005, env_u64("APPEMULON_FUZZ_PROGRAMS", 1_500));
}

#[cfg(target_arch = "aarch64")]
#[test]
fn linked_programs_survive_long_branches() {
    let _serial = serial();
    crate::jit::force_long_branches(true);
    run(0x0fa2_b2a0_5eed_0006, env_u64("APPEMULON_FUZZ_PROGRAMS", 1_500) / 4);
    crate::jit::force_long_branches(false);
}

use super::gen::{instruction, Rng};
use super::recorded::{Record, Recorder};
use super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::{Hint, Op, SysReg};
use std::fmt::Write;

const SLOT: u32 = CODE + 0x800;
pub(super) const DATA_BASE: u32 = 0x20000;
pub(super) const DATA_SIZE: u32 = 0x8000;
pub(super) const DATA_MID: u32 = DATA_BASE + DATA_SIZE / 2;
pub(super) const STATE_CPSR: u32 = 0xf80f_0000;
pub(super) const MAX_REPORTED: usize = 40;
pub(super) const CASES: u64 = 300_000;
pub(super) const READ_ONLY_PAGE: u32 = DATA_MID + 0x1000;
pub(super) const NO_ACCESS_PAGE: u32 = DATA_MID - 0x2000;

const RECORDED: &[Record] = &[
    ("alu-imm", 5611, 0x477cb0262afacc40),
    ("alu-reg", 5800, 0x902a247cd9f3222b),
    ("alu-reg-shift", 6001, 0x4667cbf818e5d56d),
    ("barriers", 5912, 0x9a6e0edbf6b68c86),
    ("bfi-bfc", 6194, 0x65194601e91b5901),
    ("bitfield", 6252, 0xff15ca15fa0398f8),
    ("block", 3025, 0x495b2b333472de52),
    ("block-plain", 6087, 0x1215f8b1061c32fe),
    ("blx-imm", 6250, 0x92734dcad17888e3),
    ("branch", 6227, 0x2adb6482ae1b0c7c),
    ("bx-clz", 6144, 0x183a40c7f7721653),
    ("clrex", 6127, 0xaeceead43103141b),
    ("coprocessor", 866, 0xe37c3de5da4ee92c),
    ("coprocessor-reg", 795, 0x7e9720e90947d23c),
    ("cp15-barrier", 1466, 0x482708a8b1f97c45),
    ("divide", 6096, 0x2cc401ab4e218fe1),
    ("dual", 6182, 0xafb19070fcbab0e5),
    ("exclusive", 6206, 0xa29ffe3dd0da9d78),
    ("exclusive-loose", 6229, 0x977dfb0f9b78a43f),
    ("extend", 6096, 0x4623125c9c998754),
    ("extra-load-store", 5998, 0x992e99f69b917e14),
    ("half-multiply", 4777, 0x24b98da92d709098),
    ("halfword", 6140, 0xec1dbac10fa91110),
    ("hint", 6022, 0x58dd097c207d4517),
    ("load-store-imm", 6061, 0x822de54f89ff3a98),
    ("load-store-reg", 6208, 0x992808a5a74c087f),
    ("misc", 5440, 0x2ac795deccdcc36f),
    ("misc-uncond", 6117, 0xd4c04ff48fca0f63),
    ("movw-movt", 6158, 0x705e119ee116d78f),
    ("mrs", 3108, 0x0f1f59e8aa7143b7),
    ("msr-imm-hint", 787, 0x8eb1a35ab2ac373d),
    ("msr-reg", 775, 0x99cfbda866bd6187),
    ("multiply", 6061, 0x914e7bd72fdce89c),
    ("multiply-long", 6170, 0x21c299a7f39c74c0),
    ("pack-saturate-reverse", 6147, 0x63ac0042a1183035),
    ("parallel", 6134, 0x569273c9953fee2d),
    ("preload", 6048, 0x73fc99c0e8242a97),
    ("random", 4761, 0x3fd3c1331072b3fa),
    ("random-uncond", 5293, 0xab97802f49ac845c),
    ("saturating-add", 6076, 0x7b863957abe9c3ab),
    ("signed-multiply", 6082, 0x07c9fe30c9232685),
    ("svc", 6112, 0x9746334055b33acf),
    ("swap", 6160, 0xf9b2f25d341110f2),
    ("tls", 5804, 0x6f160553509c9fb1),
    ("tls-rw", 5884, 0xf0a915363fa764fb),
    ("udf", 6150, 0x5ad3bba5d80507ef),
    ("usad8", 5972, 0xd3610702b5903000),
    ("vfp-load-store", 6049, 0x2f9ff7c6dc265e36),
    ("vfp-status", 6113, 0xfb6585d5a5364a34),
];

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

pub(super) fn describe(s: &CpuState) -> String {
    let mut out = String::new();
    for (i, r) in s.regs.iter().enumerate() {
        let _ = write!(out, "r{i}={r:#x} ");
    }
    let _ = write!(out, "cpsr={:#010x}", s.cpsr);
    out
}

#[test]
fn random_arm_instructions_keep_their_recorded_results() {
    let _serial = serial();
    let mut rng = Rng::new(0x00c0_ffee_1234_5678);
    let fill: Vec<u32> = (0..0x400).map(|i| SVC0 | (0x100 + i)).collect();
    let mut rec = Recorder::new(&fill);
    rec.each(|cpu| cpu.set_thread_register(0x1234_5678));
    let mut data = vec![0u8; DATA_SIZE as usize];
    for case in 0..CASES {
        if case % 512 == 0 {
            for b in data.iter_mut() {
                *b = rng.u32() as u8;
            }
            rec.fill(&data);
        }
        let (class, word) = instruction(&mut rng);
        let instr = decode(word, &DecodeCtx { pc: SLOT, thumb: false, in_it: false, last_in_it: false });
        if skipped(word, &instr.op) {
            continue;
        }
        let mut state = rec.state();
        for r in 0..15 {
            state.regs[r] = register_value(&mut rng);
        }
        state.regs[15] = SLOT;
        state.cpsr = (0x4000_01d3 & !STATE_CPSR) | (rng.u32() & STATE_CPSR);
        state.fpscr = rng.u32() & 0xf000_0000;
        for d in state.d.iter_mut() {
            *d = rng.next();
        }
        rec.each(|cpu| {
            cpu.mem_mut().write_u32(SLOT, word);
            cpu.invalidate_code(SLOT & !0xfff, 0x1000);
        });
        rec.restore(&state);
        let step = rec.step(|| format!("case {case} [{}] {word:#010x} `{instr}`", class.name));
        rec.record(class.name, &step);
        rec.rewind();
    }
    rec.finish(RECORDED);
}

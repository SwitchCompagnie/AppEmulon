use super::super::fuzz::{CASES, DATA_MID, DATA_SIZE, STATE_CPSR};
use super::super::gen::Rng;
use super::super::recorded::{Record, Recorder};
use super::super::*;
use crate::arm::decode::{decode, DecodeCtx};
use crate::arm::ir::vfp::FpSysReg;
use crate::arm::ir::{Instr, Op, VfpOp};

pub const SLOT: u32 = CODE + 0x800;
const FPSCR_BITS: u32 = 0xfff7_009f;

pub struct Case {
    pub class: &'static str,
    pub word: u32,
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

pub fn run(seed: u64, vectors: bool, generate: impl Fn(&mut Rng) -> Case, recorded: &[Record]) {
    let _serial = serial();
    let mut rng = Rng::new(seed);
    let fill: Vec<u32> = (0..0x400).map(|i| SVC0 | (0x100 + i)).collect();
    let mut rec = Recorder::new(&fill);
    let mut data = vec![0u8; DATA_SIZE as usize];
    for case in 0..CASES {
        if case % 512 == 0 {
            for chunk in data.chunks_mut(8) {
                let v = if rng.chance(1, 2) { d_value(&mut rng) } else { rng.next() };
                chunk.copy_from_slice(&v.to_le_bytes());
            }
            rec.fill(&data);
        }
        let Case { class, word } = generate(&mut rng);
        let instr = decode(word, &DecodeCtx { pc: SLOT, thumb: false, in_it: false, last_in_it: false });
        if skipped(&instr) {
            continue;
        }
        let mut state = rec.state();
        for r in 0..15 {
            state.regs[r] = register_value(&mut rng);
        }
        state.regs[15] = SLOT;
        state.cpsr = (0x4000_01d3 & !STATE_CPSR) | (rng.u32() & STATE_CPSR);
        state.fpscr = fpscr_value(&mut rng, vectors);
        for d in state.d.iter_mut() {
            *d = d_value(&mut rng);
        }
        rec.each(|cpu| {
            cpu.mem_mut().write_u32(SLOT, word);
            cpu.invalidate_code(SLOT & !0xfff, 0x1000);
        });
        rec.restore(&state);
        let step = rec.step(|| format!("case {case} [{class}] {word:#010x} `{instr}`"));
        rec.record(class, &step);
        rec.rewind();
    }
    rec.finish(recorded);
}

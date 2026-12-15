use super::fuzz_vfp::harness::{run, Case};
use super::gen::Rng;
use super::recorded::Record;

const CLASSES: &[&str] = &[
    "neon-3same",
    "neon-3same-float",
    "neon-shift",
    "neon-imm",
    "neon-3diff",
    "neon-scalar",
    "neon-ext",
    "neon-2misc",
    "neon-table-dup",
    "neon-elements",
    "neon-lanes",
    "neon-dup-core",
    "neon-random",
];

const RECORDED: &[Record] = &[
    ("neon-2misc", 22776, 0x77e7f40cc29c4333),
    ("neon-3diff", 22983, 0x3274e749dcc4dc78),
    ("neon-3same", 23043, 0x9458a193f1bbce85),
    ("neon-3same-float", 23312, 0x946ce2fbbc5762be),
    ("neon-dup-core", 23113, 0x40214489c3dd2453),
    ("neon-elements", 22163, 0xb4f57bdb72ebbffd),
    ("neon-ext", 23310, 0xab07946d749f1537),
    ("neon-imm", 22880, 0x1188420513a9d122),
    ("neon-lanes", 22742, 0xc925398793fe4ee6),
    ("neon-random", 22723, 0x7ed80494611160a4),
    ("neon-scalar", 23259, 0x4aa962e409524a3c),
    ("neon-shift", 23204, 0xb719869a154734c1),
    ("neon-table-dup", 23089, 0x385cdd034a15127d),
];

fn registers(rng: &mut Rng, w: u32, with_n: bool) -> u32 {
    let mut w = w;
    let fields: &[(u32, u32)] = if with_n { &[(12, 22), (16, 7), (0, 5)] } else { &[(12, 22), (0, 5)] };
    let narrow = rng.chance(1, 2);
    let even = rng.chance(2, 3);
    let base = rng.below(8) * 4;
    for &(lo, hi) in fields {
        let mut r = if narrow { (base + rng.below(4) * if rng.chance(1, 2) { 2 } else { 1 }) & 31 } else { (w >> lo) & 15 | ((w >> hi) & 1) << 4 };
        if even {
            r &= !1;
        }
        w = (w & !(0xf << lo) & !(1 << hi)) | (r & 15) << lo | (r >> 4) << hi;
    }
    w
}

fn core(rng: &mut Rng, w: u32, shift: u32, special: &[u32]) -> u32 {
    let r = if rng.chance(1, 4) { rng.pick(special) } else { rng.below(13) };
    (w & !(0xf << shift)) | r << shift
}

fn data(rng: &mut Rng, base: u32) -> u32 {
    let x = rng.u32();
    registers(rng, base | (x & 0x00ff_ffff & !0x0080_0000 | base & 0x0080_0000), true)
}

fn two_misc(rng: &mut Rng, r: u32) -> u32 {
    let op = rng.pick(&[0, 1, 2, 4, 5, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 23, 24, 25, 26, 27, 28, 30, 31, 32, 33, 34, 35, 36, 37, 38, 56, 57, 58, 59, 60, 61, 62, 63, 3, 6, 21, 29, 40, 44, 48]);
    let sizes: u32 = match op {
        1 => 0x3,
        2 | 10 | 11 | 32 => 0x1,
        24..=31 | 56..=63 => 0x4,
        _ => 0x7,
    };
    let mut size = rng.below(4);
    if rng.chance(3, 4) {
        while sizes & (1 << size) == 0 {
            size = rng.below(3);
        }
    }
    0xf3b0_0000 | (r & 0x0040_f060) | size << 18 | (op >> 4) << 16 | (op & 15) << 7 | (r & 0xf)
}

pub(super) fn generate(rng: &mut Rng) -> Case {
    let class = CLASSES[rng.below(CLASSES.len() as u32) as usize];
    let r = rng.u32();
    let u = r & 0x0100_0000;
    let k = rng.below(3);
    let word = match class {
        "neon-3same" => registers(rng, 0xf200_0000 | u | (r & 0x007f_ffff), true),
        "neon-3same-float" => registers(rng, 0xf200_0000 | u | (r & 0x007f_f0ff) | (0xd + k) << 8, true),
        "neon-shift" => {
            let imm6 = rng.below(63) + 1;
            registers(rng, 0xf280_0010 | u | (r & 0x0040_ffef) | imm6 << 16, false)
        }
        "neon-imm" => registers(rng, 0xf280_0010 | u | (r & 0x0047_ff6f), false),
        "neon-3diff" => {
            let size = rng.below(3) << 20;
            registers(rng, 0xf280_0000 | u | (r & 0x004f_ffaf) | size, true)
        }
        "neon-scalar" => {
            let size = rng.below(3) << 20;
            registers(rng, 0xf280_0040 | u | (r & 0x004f_ffaf) | size, true)
        }
        "neon-ext" => registers(rng, 0xf2b0_0000 | (r & 0x004f_ffef), true),
        "neon-2misc" => {
            let w = two_misc(rng, r);
            registers(rng, w, false)
        }
        "neon-table-dup" => registers(rng, 0xf3b0_0800 | (r & 0x004f_f7ef), false),
        "neon-elements" => {
            let w = 0xf400_0000 | (r & 0x0060_f0ff) | rng.below(12) << 8;
            let w = core(rng, w, 16, &[15]);
            core(rng, w, 0, &[15, 15, 13, 13, 15])
        }
        "neon-lanes" => {
            let w = 0xf480_0000 | (r & 0x0060_ffff);
            let w = core(rng, w, 16, &[15]);
            core(rng, w, 0, &[15, 15, 13, 13, 15])
        }
        "neon-dup-core" => {
            let w = 0xee80_0b10 | (r & 0x006f_f0a0);
            core(rng, w, 12, &[15])
        }
        _ => {
            if rng.chance(1, 2) {
                data(rng, 0xf200_0000 | (r & 0x0180_0000))
            } else {
                let w = 0xf400_0000 | (r & 0x00ef_ffff);
                core(rng, w, 16, &[15])
            }
        }
    };
    Case { class, word }
}

#[test]
fn random_neon_instructions_keep_their_recorded_results() {
    run(0x0e0a_51d0_5eed_0002, false, generate, RECORDED);
}

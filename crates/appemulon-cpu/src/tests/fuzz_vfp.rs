pub(super) mod harness;

use super::gen::Rng;
use super::recorded::Record;
use harness::{run, Case};

const CLASSES: &[&str] = &["vfp-arith", "vfp-extension", "vfp-transfer", "vfp-system", "vfp-scalar", "vfp-load-store", "vfp-multiple", "vfp-pair", "vfp-random"];

const RECORDED: &[Record] = &[
    ("vfp-arith", 33251, 0xaab5a00102de047a),
    ("vfp-extension", 33358, 0x01cd80aae31d0430),
    ("vfp-load-store", 33519, 0xd757ced12492281d),
    ("vfp-multiple", 33458, 0x149b2e005d866f26),
    ("vfp-pair", 33366, 0x6cca4e470a0cae68),
    ("vfp-random", 33372, 0x66357ffffdce00af),
    ("vfp-scalar", 33285, 0x672d75f0c95ffa56),
    ("vfp-system", 31958, 0xc820549fdb402725),
    ("vfp-transfer", 33329, 0x27fcb49abf58dd96),
];

fn cond(rng: &mut Rng) -> u32 {
    if rng.chance(3, 4) {
        0xe
    } else {
        rng.below(15)
    }
}

fn registers(rng: &mut Rng, w: u32) -> u32 {
    let mut w = w;
    if rng.chance(1, 3) {
        let base = rng.below(4) * 4;
        for shift in [0, 12, 16] {
            w = (w & !(0xf << shift)) | (base + rng.below(4)) << shift;
        }
        w &= !(1 << 22 | 1 << 7 | 1 << 5);
    }
    w
}

fn core(rng: &mut Rng, w: u32, shift: u32) -> u32 {
    let r = if rng.chance(1, 16) { 15 } else { rng.below(13) };
    (w & !(0xf << shift)) | r << shift
}

pub(super) fn generate(rng: &mut Rng) -> Case {
    let class = CLASSES[rng.below(CLASSES.len() as u32) as usize];
    let r = rng.u32();
    let word = match class {
        "vfp-arith" => {
            let opc = rng.pick(&[0x0000_0000, 0x0000_0040, 0x0010_0000, 0x0010_0040, 0x0020_0000, 0x0020_0040, 0x0030_0000, 0x0030_0040, 0x0080_0000, 0x0080_0040, 0x00a0_0000, 0x0090_0000]);
            registers(rng, (r & 0x004f_f0af) | opc | 0x0e00_0a00 | (r & 0x100))
        }
        "vfp-extension" => {
            let opc2 = rng.pick(&[0, 0, 1, 1, 4, 5, 7, 8, 10, 11, 12, 13, 14, 15, 2, 3, 6, 9]);
            let w = (r & 0x0040_f1ef & !0x10) | 0x0eb0_0a00 | opc2 << 16;
            let w = if rng.chance(1, 8) { w & !0x40 } else { w | 0x40 };
            let w = if opc2 == 5 && rng.chance(3, 4) { w & !0x2f } else { w };
            registers(rng, w)
        }
        "vfp-transfer" => {
            let w = (r & 0x00f0_f1ef & !0x0f) | 0x0e00_0a10;
            let w = if rng.chance(1, 2) { (w & !0x00e0_006f) | (r & 0x0010_0000) } else { w };
            core(rng, w, 12)
        }
        "vfp-system" => {
            let reg = rng.pick(&[0, 1, 1, 1, 1, 5, 6, 7, 8, 9, 10, 2, 15]);
            let w = 0x0ee0_0a10 | (r & 0x0010_0000) | reg << 16 | if rng.chance(1, 8) { r & 0xef } else { 0 };
            core(rng, w, 12)
        }
        "vfp-scalar" => {
            let w = (r & 0x00ff_f06f & !0x0f) | 0x0e00_0b10;
            let w = if rng.chance(3, 4) { w & !0xf } else { w };
            core(rng, w, 12)
        }
        "vfp-load-store" => {
            let w = (r & 0x00ff_f1ff) | 0x0d00_0a00;
            let w = (w & !0xf0) | rng.below(16) << 4;
            core(rng, w, 16)
        }
        "vfp-multiple" => {
            let w = (r & 0x01ff_f100) | 0x0c00_0a00 | rng.below(34);
            let w = if rng.chance(1, 2) { w & !(1 << 21) | (1 << 21) } else { w };
            core(rng, w, 16)
        }
        "vfp-pair" => {
            let w = (r & 0x0010_f13f) | 0x0c40_0a10;
            let w = core(rng, w, 16);
            core(rng, w, 12)
        }
        _ => (r & 0x01ff_f1ff | 0x0c00_0a00) | rng.pick(&[0, 0x0200_0000]),
    };
    Case { class, word: (word & 0x0fff_ffff) | cond(rng) << 28 }
}

#[test]
fn random_vfp_instructions_keep_their_recorded_results() {
    run(0x0f10_a7f0_5eed_0001, true, generate, RECORDED);
}

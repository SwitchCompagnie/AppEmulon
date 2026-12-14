use super::gen::Rng;

pub struct ThumbClass {
    pub name: &'static str,
    pub wide: bool,
    pub mask: u32,
    pub value: u32,
}

const fn narrow(name: &'static str, mask: u32, value: u32) -> ThumbClass {
    ThumbClass { name, wide: false, mask, value }
}

const fn wide(name: &'static str, mask: u32, value: u32) -> ThumbClass {
    ThumbClass { name, wide: true, mask, value }
}

pub const IT_BLOCK: ThumbClass = narrow("it-block", 0xff00, 0xbf00);

pub const THUMB_CLASSES: &[ThumbClass] = &[
    narrow("t16-shift-imm", 0xe000, 0x0000),
    narrow("t16-add-sub", 0xf800, 0x1800),
    narrow("t16-imm8", 0xe000, 0x2000),
    narrow("t16-data", 0xfc00, 0x4000),
    narrow("t16-high-reg", 0xfc00, 0x4400),
    narrow("t16-bx-blx", 0xff07, 0x4700),
    narrow("t16-ldr-literal", 0xf800, 0x4800),
    narrow("t16-ldst-reg", 0xf000, 0x5000),
    narrow("t16-ldst-imm", 0xe000, 0x6000),
    narrow("t16-ldst-half", 0xf000, 0x8000),
    narrow("t16-ldst-sp", 0xf000, 0x9000),
    narrow("t16-adr-add-sp", 0xf000, 0xa000),
    narrow("t16-misc", 0xf000, 0xb000),
    narrow("t16-cbz", 0xf500, 0xb100),
    narrow("t16-push-pop", 0xf600, 0xb400),
    narrow("t16-hint", 0xff0f, 0xbf00),
    narrow("t16-ldm-stm", 0xf000, 0xc000),
    narrow("t16-bcond-svc", 0xf000, 0xd000),
    narrow("t16-b", 0xf800, 0xe000),
    narrow("t16-random", 0, 0),
    wide("t32-ldm-stm", 0xfe40_0000, 0xe800_0000),
    wide("t32-ldm-stm-plain", 0xfe50_0000, 0xe810_0000),
    wide("t32-dual-exclusive", 0xfe40_0000, 0xe840_0000),
    wide("t32-ldrd-strd", 0xfe40_0000, 0xe940_0000),
    wide("t32-ldrex-strex", 0xffe0_0000, 0xe840_0000),
    wide("t32-ldrex", 0xfff0_0f00, 0xe850_0f00),
    wide("t32-exclusive-bhd", 0xffe0_00c0, 0xe8c0_0040),
    wide("t32-tbb-tbh", 0xfff0_ffe0, 0xe8d0_f000),
    wide("t32-shifted-reg", 0xfe00_8000, 0xea00_0000),
    wide("t32-modified-imm", 0xfa00_8000, 0xf000_0000),
    wide("t32-plain-imm", 0xfa00_8000, 0xf200_0000),
    wide("t32-bitfield-sat", 0xfb00_8020, 0xf300_0000),
    wide("t32-branch", 0xf800_8000, 0xf000_8000),
    wide("t32-bl-blx", 0xf800_c000, 0xf000_c000),
    wide("t32-misc-control", 0xfb80_d000, 0xf380_8000),
    wide("t32-hint", 0xffff_ff00, 0xf3af_8000),
    wide("t32-barrier", 0xffff_ff80, 0xf3bf_8f00),
    wide("t32-mrs", 0xffff_f0ff, 0xf3ef_8000),
    wide("t32-msr", 0xfff0_f3ff, 0xf380_8000),
    wide("t32-ldst-single", 0xfe00_0000, 0xf800_0000),
    wide("t32-ldst-imm12", 0xfe80_0000, 0xf880_0000),
    wide("t32-ldst-imm8", 0xfe80_0800, 0xf800_0800),
    wide("t32-ldst-reg", 0xfe80_0fc0, 0xf800_0000),
    wide("t32-load-literal", 0xfe1f_0000, 0xf81f_0000),
    wide("t32-data-reg", 0xff00_f000, 0xfa00_f000),
    wide("t32-multiply", 0xff80_0000, 0xfb00_0000),
    wide("t32-multiply-long", 0xff80_0000, 0xfb80_0000),
    wide("t32-coprocessor", 0xec00_0000, 0xec00_0000),
    wide("t32-tls", 0xffff_0fff, 0xee1d_0f70),
    wide("t32-tls-rw", 0xffef_0fff, 0xee0d_0f50),
    wide("t32-cp15-barrier", 0xffff_0f1f, 0xee07_0f1a),
    wide("t32-vfp", 0xef00_0e00, 0xee00_0a00),
    wide("t32-vfp-load-store", 0xee00_0e00, 0xec00_0a00),
    wide("t32-neon-data", 0xef00_0000, 0xef00_0000),
    wide("t32-neon-load-store", 0xff10_0000, 0xf900_0000),
    wide("t32-random", 0, 0),
    IT_BLOCK,
];

pub fn thumb_instruction(rng: &mut Rng, class: &ThumbClass) -> u32 {
    let mut w = rng.u32();
    if class.wide {
        if rng.chance(1, 3) {
            w = narrow_registers(rng, w);
        }
        w = (w & !class.mask) | class.value;
        if w >> 27 < 0b11101 {
            w = (w & 0x07ff_ffff) | (0b11101 + rng.below(3)) << 27;
        }
        w
    } else {
        w &= 0xffff;
        w = (w & !class.mask) | class.value;
        if w >= 0xe800 {
            w %= 0xe800;
        }
        if class.name == IT_BLOCK.name && w & 0xf == 0 {
            w |= 1 << rng.below(4);
        }
        w
    }
}

pub fn pick_class(rng: &mut Rng) -> &'static ThumbClass {
    &THUMB_CLASSES[rng.below(THUMB_CLASSES.len() as u32) as usize]
}

fn narrow_registers(rng: &mut Rng, w: u32) -> u32 {
    let mut w = w;
    for shift in [0, 8, 12, 16] {
        if rng.chance(3, 4) {
            let r = rng.below(13);
            w = (w & !(0xf << shift)) | r << shift;
        }
    }
    w
}

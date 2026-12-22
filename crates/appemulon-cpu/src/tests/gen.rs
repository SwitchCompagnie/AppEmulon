pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn u32(&mut self) -> u32 {
        (self.next() >> 32) as u32
    }

    pub fn below(&mut self, n: u32) -> u32 {
        (((self.next() >> 32) * n as u64) >> 32) as u32
    }

    pub fn chance(&mut self, num: u32, den: u32) -> bool {
        self.below(den) < num
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }
}

pub struct Class {
    pub name: &'static str,
    pub mask: u32,
    pub value: u32,
    pub unconditional: bool,
}

const fn class(name: &'static str, mask: u32, value: u32) -> Class {
    Class { name, mask, value, unconditional: false }
}

const fn uncond(name: &'static str, mask: u32, value: u32) -> Class {
    Class { name, mask, value, unconditional: true }
}

pub const CLASSES: &[Class] = &[
    class("alu-imm", 0x0e00_0000, 0x0200_0000),
    class("alu-reg", 0x0e00_0010, 0x0000_0000),
    class("alu-reg-shift", 0x0e00_0090, 0x0000_0010),
    class("movw-movt", 0x0fb0_0000, 0x0300_0000),
    class("msr-imm-hint", 0x0fb0_0000, 0x0320_0000),
    class("hint", 0x0fff_ff00, 0x0320_f000),
    class("multiply", 0x0f80_00f0, 0x0000_0090),
    class("multiply-long", 0x0f80_00f0, 0x0080_0090),
    class("half-multiply", 0x0f90_0090, 0x0100_0080),
    class("swap", 0x0fb0_0ff0, 0x0100_0090),
    class("exclusive", 0x0f80_0ff0, 0x0180_0f90),
    class("exclusive-loose", 0x0f80_00f0, 0x0180_0090),
    class("extra-load-store", 0x0e00_0090, 0x0000_0090),
    class("halfword", 0x0e00_00f0, 0x0000_00b0),
    class("dual", 0x0e10_00d0, 0x0000_00d0),
    class("misc", 0x0f90_0080, 0x0100_0000),
    class("bx-clz", 0x0f90_00f0, 0x0100_0010),
    class("saturating-add", 0x0f90_00f0, 0x0100_0050),
    class("mrs", 0x0fbf_0fff, 0x010f_0000),
    class("msr-reg", 0x0fb0_fff0, 0x0120_f000),
    class("load-store-imm", 0x0e00_0000, 0x0400_0000),
    class("load-store-reg", 0x0e00_0010, 0x0600_0000),
    class("parallel", 0x0f80_0010, 0x0600_0010),
    class("pack-saturate-reverse", 0x0f80_0010, 0x0680_0010),
    class("extend", 0x0f80_03f0, 0x0680_0070),
    class("signed-multiply", 0x0f80_0010, 0x0700_0010),
    class("divide", 0x0fd0_f0f0, 0x0710_f010),
    class("usad8", 0x0ff0_00f0, 0x0780_0010),
    class("bitfield", 0x0fa0_0070, 0x07a0_0050),
    class("bfi-bfc", 0x0fe0_0070, 0x07c0_0010),
    class("udf", 0x0ff0_00f0, 0x07f0_00f0),
    class("block", 0x0e00_0000, 0x0800_0000),
    class("block-plain", 0x0e40_0000, 0x0800_0000),
    class("branch", 0x0e00_0000, 0x0a00_0000),
    class("svc", 0x0f00_0000, 0x0f00_0000),
    class("coprocessor", 0x0e00_0000, 0x0c00_0000),
    class("coprocessor-reg", 0x0f00_0000, 0x0e00_0000),
    class("tls", 0x0fff_0fff, 0x0e1d_0f70),
    class("tls-rw", 0x0fef_0fff, 0x0e0d_0f50),
    class("cp15-barrier", 0x0fff_0f1f, 0x0e07_0f1a),
    class("vfp-load-store", 0x0e00_0e00, 0x0c00_0a00),
    class("vfp-status", 0x0fef_0fff, 0x0ee1_0a10),
    uncond("blx-imm", 0x0e00_0000, 0x0a00_0000),
    uncond("barriers", 0x0fff_fff0, 0x057f_f040),
    uncond("clrex", 0x0fff_ffff, 0x057f_f01f),
    uncond("preload", 0x0c00_0000, 0x0400_0000),
    uncond("misc-uncond", 0x0e00_0000, 0x0000_0000),
    uncond("random-uncond", 0, 0),
    class("random", 0, 0),
];

pub fn instruction(rng: &mut Rng) -> (&'static Class, u32) {
    let c = &CLASSES[rng.below(CLASSES.len() as u32) as usize];
    let mut w = rng.u32();
    if rng.chance(1, 3) {
        w = narrow_registers(rng, w);
    }
    w = (w & !c.mask) | c.value;
    let cond = if c.unconditional {
        0xf
    } else if rng.chance(1, 2) {
        0xe
    } else {
        rng.below(15)
    };
    (c, (w & 0x0fff_ffff) | cond << 28)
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

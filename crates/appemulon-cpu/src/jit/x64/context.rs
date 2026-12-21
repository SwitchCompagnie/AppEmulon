use crate::jit::layout::CTX_HOST;

pub const CTX_SIGN32: i32 = CTX_HOST;
pub const CTX_SIGN64: i32 = CTX_HOST + 16;
pub const CTX_MXCSR: i32 = CTX_HOST + 32;
pub const CTX_SCRATCH: i32 = CTX_HOST + 36;
pub const CTX_ABS32: i32 = CTX_HOST + 48;
pub const CTX_NORM32: i32 = CTX_HOST + 64;
pub const CTX_INF32: i32 = CTX_HOST + 80;
pub const CTX_DNAN32: i32 = CTX_HOST + 96;
pub const CTX_F65536: i32 = CTX_HOST + 112;
pub const CTX_LO16: i32 = CTX_HOST + 128;
pub const CTX_SIGNX4: i32 = CTX_HOST + 144;
pub const CTX_SIGN8: i32 = CTX_HOST + 160;
pub const CTX_SIGN16: i32 = CTX_HOST + 176;
pub const CTX_LO8: i32 = CTX_HOST + 192;
pub const CTX_LO32: i32 = CTX_HOST + 208;
pub const CTX_F2X4: i32 = CTX_HOST + 224;
pub const CTX_F3X4: i32 = CTX_HOST + 240;
pub const CTX_HALFX4: i32 = CTX_HOST + 256;
const MXCSR: u32 = 0x1f80;

pub fn init(ctx: *mut u8) {
    let word = |off: i32, v: u32| unsafe { ctx.add(off as usize).cast::<u32>().write(v) };
    word(CTX_SIGN32, 0x8000_0000);
    word(CTX_SIGN64 + 4, 0x8000_0000);
    word(CTX_MXCSR, MXCSR);
    for i in 0..4 {
        word(CTX_ABS32 + 4 * i, 0x7fff_ffff);
        word(CTX_NORM32 + 4 * i, 0x007f_ffff);
        word(CTX_INF32 + 4 * i, 0x7f80_0000);
        word(CTX_DNAN32 + 4 * i, 0x7fc0_0000);
        word(CTX_F65536 + 4 * i, 0x4780_0000);
        word(CTX_LO16 + 4 * i, 0xffff);
        word(CTX_SIGNX4 + 4 * i, 0x8000_0000);
        word(CTX_SIGN8 + 4 * i, 0x8080_8080);
        word(CTX_SIGN16 + 4 * i, 0x8000_8000);
        word(CTX_LO8 + 4 * i, 0x00ff_00ff);
        word(CTX_LO32 + 4 * i, if i % 2 == 0 { 0xffff_ffff } else { 0 });
        word(CTX_F2X4 + 4 * i, 0x4000_0000);
        word(CTX_F3X4 + 4 * i, 0x4040_0000);
        word(CTX_HALFX4 + 4 * i, 0x3f00_0000);
    }
}

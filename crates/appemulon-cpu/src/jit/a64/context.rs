use crate::jit::layout::CTX_HOST;

pub const CTX_HELPER: u32 = CTX_HOST as u32;
pub const CTX_HOST_FPCR: u32 = CTX_HELPER + 8;
pub const CTX_HOST_FPSR: u32 = CTX_HELPER + 16;
pub const CTX_FPCR: u32 = CTX_HELPER + 24;

pub const MODE_VECTORS: u8 = 0;
pub const MODE_EXACT: u8 = 1;
pub const MODE_VFP_PRODUCT: u8 = 2;
pub const MODE_SWITCH: u8 = 3;
pub const FPCR_NEON: u32 = 0x0300_0000;

pub fn init(ctx: *mut u8, helper: u64) {
    unsafe { ctx.add(CTX_HELPER as usize).cast::<u64>().write(helper) };
}

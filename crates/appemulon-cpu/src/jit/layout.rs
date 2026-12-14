use crate::arm::state::ArmState;
use std::mem::offset_of;

pub const OFF_R: usize = offset_of!(ArmState, r);
pub const OFF_N: usize = offset_of!(ArmState, n);
pub const OFF_Z: usize = offset_of!(ArmState, z);
pub const OFF_C: usize = offset_of!(ArmState, c);
pub const OFF_V: usize = offset_of!(ArmState, v);
pub const OFF_IT: usize = offset_of!(ArmState, it);
pub const OFF_THUMB: usize = offset_of!(ArmState, thumb);
pub const OFF_FPSCR: usize = offset_of!(ArmState, fpscr);
pub const OFF_D: usize = offset_of!(ArmState, d);
pub const OFF_TPIDRURO: usize = offset_of!(ArmState, tpidruro);
pub const OFF_TPIDRURW: usize = offset_of!(ArmState, tpidrurw);

pub const CTX_STOP: i32 = 0;
pub const CTX_ICOUNT: i32 = 8;
pub const CTX_LINK: i32 = 16;
pub const CTX_SVC: i32 = 24;
pub const CTX_RT: i32 = 32;
pub const CTX_LOG: i32 = 40;
pub const CTX_SIGN32: i32 = 64;
pub const CTX_SIGN64: i32 = 80;
pub const CTX_LUT: i32 = 0x1000;
pub const LUT_BITS: u32 = 14;
pub const LUT_MASK: u32 = (1 << LUT_BITS) - 1;
pub const CTX_READ: i32 = CTX_LUT + (16 << LUT_BITS);
pub const TLB_ENTRIES: usize = 1 << 20;
pub const CTX_WRITE: i32 = CTX_READ + 8 * TLB_ENTRIES as i32;
pub const CTX_SIZE: usize = CTX_WRITE as usize + 8 * TLB_ENTRIES;

pub const ST_DISPATCH: u32 = 1;
pub const ST_LINK: u32 = 2;
pub const ST_STOP: u32 = 3;
pub const ST_SVC: u32 = 4;
pub const ST_PENDING: u32 = 5;
pub const ST_YIELD: u32 = 6;

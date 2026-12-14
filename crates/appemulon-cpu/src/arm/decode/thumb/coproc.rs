use super::field;
use crate::arm::decode::arm::decode_arm;
use crate::arm::decode::vfp::decode_vfp_neon;
use crate::arm::decode::DecodeCtx;
use crate::arm::ir::Op;

pub(super) fn coprocessor(w: u32, ctx: &DecodeCtx) -> Op {
    if field(w, 24, 2) == 3 {
        return decode_vfp_neon((w & 0xe2ff_ffff) | (w & (1 << 28)) >> 4 | 1 << 28, ctx);
    }
    if w >> 28 == 0xf {
        return Op::Undefined;
    }
    if field(w, 9, 3) == 0b101 {
        return decode_vfp_neon(w, ctx);
    }
    decode_arm(w, ctx).op
}

pub(super) fn element_load_store(w: u32, ctx: &DecodeCtx) -> Op {
    decode_vfp_neon((w & 0x00ff_ffff) | 0xf400_0000, ctx)
}

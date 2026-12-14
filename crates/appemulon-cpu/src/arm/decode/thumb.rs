use super::DecodeCtx;
use crate::arm::ir::{Cond, Instr, Op};

pub fn decode_thumb(word: u32, _ctx: &DecodeCtx) -> Instr {
    Instr { op: Op::Unsupported, cond: Cond::Al, len: if word > 0xffff { 4 } else { 2 } }
}

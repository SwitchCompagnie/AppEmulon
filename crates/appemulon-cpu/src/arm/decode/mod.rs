pub mod arm;
pub mod neon;
pub mod neon_ldst;
pub mod thumb;
pub mod vfp;

use super::ir::Instr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeCtx {
    pub pc: u32,
    pub thumb: bool,
    pub in_it: bool,
    pub last_in_it: bool,
}

impl DecodeCtx {
    pub fn key(&self) -> u8 {
        self.thumb as u8 | (self.in_it as u8) << 1 | (self.last_in_it as u8) << 2
    }
}

pub fn thumb_is_32bit(hw1: u32) -> bool {
    hw1 >> 11 >= 0b11101
}

pub fn decode(word: u32, ctx: &DecodeCtx) -> Instr {
    if ctx.thumb {
        thumb::decode_thumb(word, ctx)
    } else {
        arm::decode_arm(word, ctx)
    }
}

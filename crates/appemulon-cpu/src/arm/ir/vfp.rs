use super::Reg;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfpOp {
    Transfer { load: bool, double: bool, vd: u8, rn: Reg, offset: i32 },
    Multiple { load: bool, double: bool, vd: u8, count: u8, rn: Reg, decrement: bool, writeback: bool, words: u8 },
    ReadStatus { rt: Reg },
    WriteStatus { rt: Reg },
}

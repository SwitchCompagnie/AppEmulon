use super::Reg;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FpSysReg {
    Fpsid,
    Fpscr,
    Mvfr1,
    Mvfr0,
    Fpexc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfpArith {
    Mla,
    Mls,
    Nmls,
    Nmla,
    Mul,
    Nmul,
    Add,
    Sub,
    Div,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfpUnary {
    Mov,
    Abs,
    Neg,
    Sqrt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfpOp {
    Transfer { load: bool, double: bool, vd: u8, rn: Reg, offset: i32 },
    Multiple { load: bool, double: bool, vd: u8, count: u8, rn: Reg, decrement: bool, writeback: bool, words: u8 },
    ReadSys { reg: FpSysReg, rt: Reg },
    WriteSys { reg: FpSysReg, rt: Reg },
    Arith { op: VfpArith, double: bool, vd: u8, vn: u8, vm: u8 },
    Unary { op: VfpUnary, double: bool, vd: u8, vm: u8 },
    MovImm { double: bool, vd: u8, imm: u64 },
    Compare { double: bool, vd: u8, vm: u8, zero: bool, signaling: bool },
    Precision { to_double: bool, vd: u8, vm: u8 },
    FromInt { double: bool, signed: bool, vd: u8, vm: u8 },
    ToInt { double: bool, signed: bool, round_zero: bool, vd: u8, vm: u8 },
    FromFixed { double: bool, signed: bool, half: bool, vd: u8, frac: i8 },
    ToFixed { double: bool, signed: bool, half: bool, vd: u8, frac: i8 },
    ToCore { rt: Reg, sn: u8 },
    FromCore { sn: u8, rt: Reg },
    PairToCore { rt: Reg, rt2: Reg, sm: u8 },
    PairFromCore { sm: u8, rt: Reg, rt2: Reg },
    ScalarToCore { rt: Reg, dn: u8, size: u8, index: u8, signed: bool },
    ScalarFromCore { dn: u8, rt: Reg, size: u8, index: u8 },
}

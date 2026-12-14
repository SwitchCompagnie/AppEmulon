use super::Reg;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntOp {
    Hadd,
    Qadd,
    Rhadd,
    Hsub,
    Qsub,
    Cgt,
    Cge,
    Shl,
    Qshl,
    Rshl,
    Qrshl,
    Max,
    Min,
    Abd,
    Aba,
    Add,
    Sub,
    Tst,
    Ceq,
    Mla,
    Mls,
    Mul,
    Pmul,
    Pmax,
    Pmin,
    Qdmulh,
    Qrdmulh,
    Padd,
}

impl IntOp {
    pub fn pairwise(self) -> bool {
        matches!(self, IntOp::Pmax | IntOp::Pmin | IntOp::Padd)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicOp {
    And,
    Bic,
    Orr,
    Orn,
    Eor,
    Bsl,
    Bit,
    Bif,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatOp {
    Add,
    Sub,
    Padd,
    Abd,
    Mla,
    Mls,
    Mul,
    Ceq,
    Cge,
    Cgt,
    Acge,
    Acgt,
    Max,
    Min,
    Pmax,
    Pmin,
    Recps,
    Rsqrts,
}

impl FloatOp {
    pub fn pairwise(self) -> bool {
        matches!(self, FloatOp::Padd | FloatOp::Pmax | FloatOp::Pmin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LongOp {
    Addl,
    Addw,
    Subl,
    Subw,
    Abal,
    Abdl,
    Mlal,
    Mlsl,
    Mull,
    Qdmlal,
    Qdmlsl,
    Qdmull,
    Pmull,
}

impl LongOp {
    pub fn wide_first(self) -> bool {
        matches!(self, LongOp::Addw | LongOp::Subw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarOp {
    Mla,
    Mls,
    Mul,
    Mlaf,
    Mlsf,
    Mulf,
    Qdmulh,
    Qrdmulh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftOp {
    Shr,
    Sra,
    Rshr,
    Rsra,
    Sri,
    Shl,
    Sli,
    Qshlu,
    Qshl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NarrowOp {
    Plain,
    SignedSat,
    UnsignedSat,
    SignedToUnsigned,
}

impl NarrowOp {
    pub fn signed_input(self) -> bool {
        matches!(self, NarrowOp::SignedSat | NarrowOp::SignedToUnsigned)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmOp {
    Mov,
    Orr,
    And,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiscOp {
    Rev64,
    Rev32,
    Rev16,
    PaddlS,
    PaddlU,
    PadalS,
    PadalU,
    Cls,
    Clz,
    Cnt,
    Mvn,
    Qabs,
    Qneg,
    Cgt0,
    Cge0,
    Ceq0,
    Cle0,
    Clt0,
    Abs,
    Neg,
    Cgt0f,
    Cge0f,
    Ceq0f,
    Cle0f,
    Clt0f,
    Absf,
    Negf,
    Swp,
    Trn,
    Uzp,
    Zip,
    Recpe,
    Rsqrte,
    Recpef,
    Rsqrtef,
    FromSigned,
    FromUnsigned,
    ToSigned,
    ToUnsigned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeonOp {
    Int { op: IntOp, size: u8, unsigned: bool, q: bool, vd: u8, vn: u8, vm: u8 },
    Logic { op: LogicOp, q: bool, vd: u8, vn: u8, vm: u8 },
    Float { op: FloatOp, q: bool, vd: u8, vn: u8, vm: u8 },
    Long { op: LongOp, size: u8, unsigned: bool, vd: u8, vn: u8, vm: u8 },
    NarrowHigh { sub: bool, round: bool, size: u8, vd: u8, vn: u8, vm: u8 },
    ByScalar { op: ScalarOp, size: u8, q: bool, vd: u8, vn: u8, dm: u8, index: u8 },
    LongByScalar { op: LongOp, size: u8, unsigned: bool, vd: u8, vn: u8, dm: u8, index: u8 },
    Shift { op: ShiftOp, size: u8, unsigned: bool, q: bool, vd: u8, vm: u8, shift: u8 },
    Narrow { op: NarrowOp, round: bool, size: u8, vd: u8, vm: u8, shift: u8 },
    Widen { size: u8, unsigned: bool, vd: u8, vm: u8, shift: u8 },
    Fixed { to_fixed: bool, unsigned: bool, q: bool, vd: u8, vm: u8, frac: u8 },
    Imm { op: ImmOp, q: bool, vd: u8, imm: u64 },
    Misc { op: MiscOp, size: u8, q: bool, vd: u8, vm: u8 },
    Ext { q: bool, vd: u8, vn: u8, vm: u8, imm: u8 },
    Table { extend: bool, len: u8, vd: u8, vn: u8, vm: u8 },
    DupScalar { size: u8, q: bool, vd: u8, dm: u8, index: u8 },
    DupCore { size: u8, q: bool, vd: u8, rt: Reg },
    Elements { load: bool, size: u8, regs: u8, interleave: u8, spacing: u8, vd: u8, rn: Reg, rm: Reg },
    AllLanes { size: u8, count: u8, step: u8, wide: bool, vd: u8, rn: Reg, rm: Reg },
    Lane { load: bool, size: u8, count: u8, step: u8, index: u8, vd: u8, rn: Reg, rm: Reg },
}

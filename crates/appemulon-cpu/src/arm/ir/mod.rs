mod display;
pub mod neon;
pub mod vfp;

pub use display::{Encoding, ItState};
pub use neon::NeonOp;
pub use vfp::VfpOp;

pub type Reg = u8;

pub const SP: Reg = 13;
pub const LR: Reg = 14;
pub const PC: Reg = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Cond {
    Eq,
    Ne,
    Cs,
    Cc,
    Mi,
    Pl,
    Vs,
    Vc,
    Hi,
    Ls,
    Ge,
    Lt,
    Gt,
    Le,
    Al,
}

impl Cond {
    pub fn from_bits(bits: u32) -> Option<Cond> {
        const ALL: [Cond; 15] = [
            Cond::Eq,
            Cond::Ne,
            Cond::Cs,
            Cond::Cc,
            Cond::Mi,
            Cond::Pl,
            Cond::Vs,
            Cond::Vc,
            Cond::Hi,
            Cond::Ls,
            Cond::Ge,
            Cond::Lt,
            Cond::Gt,
            Cond::Le,
            Cond::Al,
        ];
        ALL.get(bits as usize).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Lsl,
    Lsr,
    Asr,
    Ror,
    Rrx,
}

impl Shift {
    pub fn from_type(bits: u32) -> Shift {
        match bits & 3 {
            0 => Shift::Lsl,
            1 => Shift::Lsr,
            2 => Shift::Asr,
            _ => Shift::Ror,
        }
    }

    pub fn decode_imm(bits: u32, imm5: u32) -> (Shift, u8) {
        match (Shift::from_type(bits), imm5) {
            (Shift::Lsr, 0) => (Shift::Lsr, 32),
            (Shift::Asr, 0) => (Shift::Asr, 32),
            (Shift::Ror, 0) => (Shift::Rrx, 1),
            (s, n) => (s, n as u8),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    Imm { value: u32, carry: Option<bool> },
    Reg { rm: Reg, shift: Shift, amount: u8 },
    RegShift { rm: Reg, shift: Shift, rs: Reg },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AluOp {
    And,
    Eor,
    Sub,
    Rsb,
    Add,
    Adc,
    Sbc,
    Rsc,
    Tst,
    Teq,
    Cmp,
    Cmn,
    Orr,
    Mov,
    Bic,
    Mvn,
    Orn,
}

impl AluOp {
    pub fn from_arm(opcode: u32) -> AluOp {
        const ALL: [AluOp; 16] = [
            AluOp::And,
            AluOp::Eor,
            AluOp::Sub,
            AluOp::Rsb,
            AluOp::Add,
            AluOp::Adc,
            AluOp::Sbc,
            AluOp::Rsc,
            AluOp::Tst,
            AluOp::Teq,
            AluOp::Cmp,
            AluOp::Cmn,
            AluOp::Orr,
            AluOp::Mov,
            AluOp::Bic,
            AluOp::Mvn,
        ];
        ALL[(opcode & 15) as usize]
    }

    pub fn is_test(self) -> bool {
        matches!(self, AluOp::Tst | AluOp::Teq | AluOp::Cmp | AluOp::Cmn)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MulOp {
    Mul,
    Mla,
    Mls,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MulLongOp {
    Umull,
    Umlal,
    Smull,
    Smlal,
    Umaal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HalfMulOp {
    Smla,
    Smul,
    Smlaw,
    Smulw,
    Smlal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SatOp {
    Qadd,
    Qsub,
    Qdadd,
    Qdsub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParOp {
    Add16,
    Asx,
    Sax,
    Sub16,
    Add8,
    Sub8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParKind {
    S,
    Q,
    Sh,
    U,
    Uq,
    Uh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendOp {
    Sxtb,
    Sxth,
    Sxtb16,
    Uxtb,
    Uxth,
    Uxtb16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevOp {
    Rev,
    Rev16,
    Revsh,
    Rbit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemSize {
    Byte,
    Half,
    Word,
    Double,
}

impl MemSize {
    pub fn bytes(self) -> u32 {
        match self {
            MemSize::Byte => 1,
            MemSize::Half => 2,
            MemSize::Word => 4,
            MemSize::Double => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadStoreOp {
    Ldr,
    Ldrb,
    Ldrh,
    Ldrsb,
    Ldrsh,
    Str,
    Strb,
    Strh,
}

impl LoadStoreOp {
    pub fn is_load(self) -> bool {
        !matches!(self, LoadStoreOp::Str | LoadStoreOp::Strb | LoadStoreOp::Strh)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offset {
    Imm(u32),
    Reg { rm: Reg, shift: Shift, amount: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Addressing {
    pub rn: Reg,
    pub offset: Offset,
    pub add: bool,
    pub index: bool,
    pub writeback: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockMode {
    Ia,
    Ib,
    Da,
    Db,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    Nop,
    Yield,
    Wfe,
    Wfi,
    Sev,
    Barrier,
    Preload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SysReg {
    Tpidruro,
    Tpidrurw,
    Barrier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsrSource {
    Imm(u32),
    Reg(Reg),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Alu { op: AluOp, s: bool, rd: Reg, rn: Reg, operand: Operand },
    Movw { rd: Reg, imm: u16 },
    Movt { rd: Reg, imm: u16 },
    Mul { op: MulOp, s: bool, rd: Reg, rn: Reg, rm: Reg, ra: Reg },
    MulLong { op: MulLongOp, s: bool, rdlo: Reg, rdhi: Reg, rn: Reg, rm: Reg },
    MulHalf { op: HalfMulOp, rd: Reg, rn: Reg, rm: Reg, ra: Reg, n_top: bool, m_top: bool },
    MulDual { sub: bool, swap: bool, rd: Reg, rn: Reg, rm: Reg, ra: Option<Reg> },
    MulDualLong { sub: bool, swap: bool, rdlo: Reg, rdhi: Reg, rn: Reg, rm: Reg },
    MulMost { sub: bool, round: bool, rd: Reg, rn: Reg, rm: Reg, ra: Option<Reg> },
    Div { signed: bool, rd: Reg, rn: Reg, rm: Reg },
    Sat { op: SatOp, rd: Reg, rn: Reg, rm: Reg },
    SatImm { signed: bool, rd: Reg, bits: u8, rn: Reg, shift: Shift, amount: u8 },
    Sat16 { signed: bool, rd: Reg, bits: u8, rn: Reg },
    Parallel { op: ParOp, kind: ParKind, rd: Reg, rn: Reg, rm: Reg },
    Extend { op: ExtendOp, rd: Reg, rn: Option<Reg>, rm: Reg, rotate: u8 },
    Pkh { top: bool, rd: Reg, rn: Reg, rm: Reg, amount: u8 },
    Sel { rd: Reg, rn: Reg, rm: Reg },
    Rev { op: RevOp, rd: Reg, rm: Reg },
    Clz { rd: Reg, rm: Reg },
    Usad8 { rd: Reg, rn: Reg, rm: Reg, ra: Option<Reg> },
    Bfi { rd: Reg, rn: Option<Reg>, lsb: u8, msb: u8 },
    Bfx { signed: bool, rd: Reg, rn: Reg, lsb: u8, width: u8 },
    LoadStore { op: LoadStoreOp, rt: Reg, addr: Addressing, user: bool },
    LoadStoreDual { load: bool, rt: Reg, rt2: Reg, addr: Addressing },
    Block { load: bool, rn: Reg, list: u16, mode: BlockMode, writeback: bool },
    Swap { byte: bool, rt: Reg, rt2: Reg, rn: Reg },
    LoadExclusive { size: MemSize, rt: Reg, rt2: Reg, rn: Reg, imm: u32 },
    StoreExclusive { size: MemSize, rd: Reg, rt: Reg, rt2: Reg, rn: Reg, imm: u32 },
    ClearExclusive,
    Branch { target: u32, link: bool },
    BranchLinkExchange { target: u32 },
    BranchExchange { target: u32 },
    Bx { rm: Reg, link: bool },
    CompareBranch { nonzero: bool, rn: Reg, target: u32 },
    TableBranch { half: bool, rn: Reg, rm: Reg },
    It { firstcond: u8, mask: u8 },
    Mrs { rd: Reg },
    Msr { nzcvq: bool, ge: bool, src: MsrSource },
    SetEnd { big: bool },
    Hint(Hint),
    Svc { imm: u32 },
    Bkpt { imm: u16 },
    Mrc { rt: Reg, reg: SysReg },
    Mcr { rt: Reg, reg: SysReg },
    Vfp(VfpOp),
    Neon(NeonOp),
    Undefined,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instr {
    pub op: Op,
    pub cond: Cond,
    pub len: u8,
}

impl Instr {
    pub const fn arm(op: Op, cond: Cond) -> Instr {
        Instr { op, cond, len: 4 }
    }

    pub fn is_unsupported(&self) -> bool {
        matches!(self.op, Op::Unsupported)
    }

    pub fn is_branch(&self) -> bool {
        matches!(self.op, Op::Branch { .. } | Op::BranchLinkExchange { .. } | Op::BranchExchange { .. } | Op::Bx { .. } | Op::CompareBranch { .. } | Op::TableBranch { .. })
    }
}

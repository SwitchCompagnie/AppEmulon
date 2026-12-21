use crate::arm::ir::vfp::VfpArith;
use crate::arm::ir::{Cond, Instr, NeonOp, Reg};

pub type Tmp = u8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum V {
    R(Reg),
    T(Tmp),
    I(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum D {
    R(Reg),
    T(Tmp),
}

impl D {
    pub fn v(self) -> V {
        match self {
            D::R(r) => V::R(r),
            D::T(t) => V::T(t),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bin {
    Add,
    Adc,
    Sub,
    Sbc,
    And,
    Orr,
    Eor,
    Bic,
    Orn,
    Mul,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fl {
    No,
    Nz,
    Nzcv,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sh {
    Lsl,
    Lsr,
    Asr,
    Ror,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    B,
    H,
    W,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RevK {
    Rev,
    Rev16,
    Revsh,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Tpidruro,
    Tpidrurw,
    Fpscr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    G(Reg),
    T(Tmp),
    I(u32),
    S(u16),
    Dd(u16),
}

impl Item {
    pub fn bytes(self) -> u32 {
        if matches!(self, Item::Dd(_)) {
            8
        } else {
            4
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ind {
    Bx,
    Thumb,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Exit {
    Jump { pc: u32, thumb: bool },
    Indirect { v: V, kind: Ind },
    Svc(u32),
    Yield,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FUn {
    Neg,
    Abs,
    Sqrt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VOp {
    Add(u8),
    Sub(u8),
    Mul(u8),
    Mla(u8),
    Mls(u8),
    And,
    Bic,
    Orr,
    Orn,
    Eor,
    Bsl,
    Bit,
    Bif,
    FAdd,
    FSub,
    FMul,
    FMla,
    FMls,
    Cgt(u8, bool),
    Cge(u8, bool),
    Ceq(u8),
    Tst(u8),
    Max(u8, bool),
    Min(u8, bool),
    Qadd(u8, bool),
    Qsub(u8, bool),
    FMax,
    FMin,
    FPadd,
    FCeq,
    FCge,
    FCgt,
    FAcge,
    FAcgt,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VMisc {
    FromSigned,
    FromUnsigned,
    ToSigned,
    ToUnsigned,
    Negf,
    Absf,
    Mvn,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VImm {
    Mov,
    Orr,
    And,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Uop {
    Mov { d: D, s: V },
    Bin { op: Bin, d: Option<D>, a: V, b: V, f: Fl },
    Nz { s: V },
    Not { d: D, s: V },
    ShiftImm { op: Sh, d: D, a: V, n: u8, carry: bool },
    Rrx { d: D, a: V, carry: bool },
    ShiftReg { op: Sh, d: D, a: V, n: V, carry: bool },
    SetC { c: bool },
    MulLong { signed: bool, lo: D, hi: D, a: V, b: V, acc: bool },
    Div { signed: bool, d: D, a: V, b: V },
    AddQ { d: D, a: V, b: V },
    Ext { signed: bool, half: bool, d: D, s: V, rot: u8 },
    Rev { op: RevK, d: D, s: V },
    Clz { d: D, s: V },
    MovTop { d: Reg, imm: u16 },
    Bfi { d: Reg, s: V, lsb: u8, width: u8 },
    Bfx { signed: bool, d: D, s: V, lsb: u8, width: u8 },
    Load { size: Size, signed: bool, d: D, a: V, off: i32 },
    Store { size: Size, s: V, a: V, off: i32 },
    Load64 { lo: D, hi: D, a: V, off: i32 },
    Store64 { lo: V, hi: V, a: V, off: i32 },
    Multi { load: bool, a: V, off: i32, n: u8, items: [Item; 16] },
    LoadF { double: bool, f: u16, a: V, off: i32 },
    StoreF { double: bool, f: u16, a: V, off: i32 },
    LoadEx { bytes: u8, lo: D, hi: D, a: V, off: i32 },
    StoreEx { bytes: u8, status: D, lo: V, hi: V, a: V, off: i32 },
    ClearEx,
    GetField { d: D, field: Field },
    SetField { field: Field, s: V },
    GetS { d: D, f: u16 },
    SetS { f: u16, s: V },
    GetLane { d: D, f: u16, size: u8, signed: bool },
    SetLane { f: u16, s: V, size: u8 },
    FpscrFlags,
    FArith { op: VfpArith, double: bool, d: u16, n: u16, m: u16 },
    FUnary { op: FUn, double: bool, d: u16, m: u16 },
    FMov { double: bool, d: u16, m: u16 },
    FImm { double: bool, d: u16, imm: u64 },
    FCmp { double: bool, d: u16, m: Option<u16>, signaling: bool },
    FCvt { to_double: bool, d: u16, m: u16 },
    FFromInt { double: bool, signed: bool, d: u16, m: u16 },
    FToInt { double: bool, signed: bool, round_zero: bool, d: u16, m: u16 },
    MulMost { sub: bool, round: bool, d: D, a: V, b: V, acc: Option<V> },
    Vec { op: VOp, q: bool, d: u16, n: u16, m: u16 },
    VecScalar { op: VOp, q: bool, d: u16, n: u16, m: u16 },
    VecImm { op: VImm, q: bool, d: u16, imm: u64 },
    VecMisc { op: VMisc, q: bool, d: u16, m: u16 },
    VecTrn { size: u8, q: bool, d: u16, m: u16 },
    VecDup { size: u8, q: bool, d: u16, s: V },
    VecDupLane { size: u8, q: bool, d: u16, m: u16 },
    Neon(NeonOp),
    Exit(Exit),
    CondExit { s: V, nonzero: bool, exit: Exit },
}

impl Uop {
    pub fn guarded(&self) -> bool {
        matches!(
            self,
            Uop::Load { .. }
                | Uop::Store { .. }
                | Uop::Load64 { .. }
                | Uop::Store64 { .. }
                | Uop::Multi { .. }
                | Uop::LoadF { .. }
                | Uop::StoreF { .. }
                | Uop::LoadEx { .. }
                | Uop::StoreEx { .. }
                | Uop::FArith { .. }
                | Uop::FUnary { .. }
                | Uop::FMov { .. }
                | Uop::FImm { .. }
                | Uop::FCmp { .. }
                | Uop::FCvt { .. }
                | Uop::FFromInt { .. }
                | Uop::FToInt { .. }
                | Uop::Vec { .. }
                | Uop::VecScalar { .. }
                | Uop::VecMisc { .. }
                | Uop::VecTrn { .. }
                | Uop::Neon(_)
        )
    }
}

#[derive(Clone, Debug)]
pub enum Body {
    Native(Vec<Uop>),
    Helper,
}

#[derive(Clone, Debug)]
pub struct Insn {
    pub pc: u32,
    pub instr: Instr,
    pub cond: Cond,
    pub it_before: u8,
    pub it_after: u8,
    pub body: Body,
    pub flags: Vec<u8>,
}

impl Insn {
    pub fn next(&self) -> u32 {
        self.pc.wrapping_add(self.instr.len as u32)
    }

    pub fn uops(&self) -> &[Uop] {
        match &self.body {
            Body::Native(u) => u,
            Body::Helper => &[],
        }
    }

    pub fn exits_always(&self) -> bool {
        self.cond == Cond::Al && self.uops().iter().any(|u| matches!(u, Uop::Exit(_)))
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub pc: u32,
    pub thumb: bool,
    pub it: u8,
    pub insns: Vec<Insn>,
    pub end: u32,
}

impl Block {
    pub fn fallthrough(&self) -> Option<(u32, u8)> {
        let last = self.insns.last()?;
        (!last.exits_always()).then(|| (last.next(), last.it_after))
    }
}

#[cfg(target_arch = "x86_64")]
pub fn visit_regs(u: &Uop, f: &mut impl FnMut(Reg, bool)) {
    visit_values(u, &mut |v, write| {
        if let V::R(r) = v {
            f(r, write)
        }
    });
}

pub fn visit_values(u: &Uop, f: &mut impl FnMut(V, bool)) {
    let r = |v: V, f: &mut dyn FnMut(V, bool)| f(v, false);
    let w = |d: D, f: &mut dyn FnMut(V, bool)| f(d.v(), true);
    match *u {
        Uop::Mov { d, s } | Uop::Not { d, s } | Uop::Rev { d, s, .. } | Uop::Clz { d, s } | Uop::Ext { d, s, .. } | Uop::Bfx { d, s, .. } => {
            r(s, f);
            w(d, f);
        }
        Uop::Bin { d, a, b, .. } => {
            r(a, f);
            r(b, f);
            if let Some(d) = d {
                w(d, f);
            }
        }
        Uop::Nz { s } => r(s, f),
        Uop::ShiftImm { d, a, .. } | Uop::Rrx { d, a, .. } => {
            r(a, f);
            w(d, f);
        }
        Uop::ShiftReg { d, a, n, .. } => {
            r(a, f);
            r(n, f);
            w(d, f);
        }
        Uop::MulLong { lo, hi, a, b, acc, .. } => {
            r(a, f);
            r(b, f);
            if acc {
                r(lo.v(), f);
                r(hi.v(), f);
            }
            w(lo, f);
            w(hi, f);
        }
        Uop::MulMost { d, a, b, acc, .. } => {
            r(a, f);
            r(b, f);
            if let Some(acc) = acc {
                r(acc, f);
            }
            w(d, f);
        }
        Uop::VecDup { s, .. } => r(s, f),
        Uop::Div { d, a, b, .. } | Uop::AddQ { d, a, b } => {
            r(a, f);
            r(b, f);
            w(d, f);
        }
        Uop::Bfi { d, s, .. } => {
            r(s, f);
            f(V::R(d), false);
            f(V::R(d), true);
        }
        Uop::MovTop { d, .. } => {
            f(V::R(d), false);
            f(V::R(d), true);
        }
        Uop::Load { d, a, .. } => {
            r(a, f);
            w(d, f);
        }
        Uop::Store { s, a, .. } => {
            r(s, f);
            r(a, f);
        }
        Uop::Load64 { lo, hi, a, .. } => {
            r(a, f);
            w(lo, f);
            w(hi, f);
        }
        Uop::Store64 { lo, hi, a, .. } => {
            r(lo, f);
            r(hi, f);
            r(a, f);
        }
        Uop::Multi { load, a, n, items, .. } => {
            r(a, f);
            for it in &items[..n as usize] {
                match *it {
                    Item::G(x) => f(V::R(x), load),
                    Item::T(t) => f(V::T(t), load),
                    _ => {}
                }
            }
        }
        Uop::LoadF { a, .. } | Uop::StoreF { a, .. } => r(a, f),
        Uop::LoadEx { bytes, lo, hi, a, .. } => {
            r(a, f);
            w(lo, f);
            if bytes == 8 {
                w(hi, f);
            }
        }
        Uop::StoreEx { bytes, status, lo, hi, a, .. } => {
            r(lo, f);
            if bytes == 8 {
                r(hi, f);
            }
            r(a, f);
            w(status, f);
        }
        Uop::Neon(NeonOp::Elements { rn, .. } | NeonOp::AllLanes { rn, .. } | NeonOp::Lane { rn, .. }) => f(V::R(rn), false),
        Uop::GetField { d, .. } | Uop::GetS { d, .. } | Uop::GetLane { d, .. } => w(d, f),
        Uop::SetField { s, .. } | Uop::SetS { s, .. } | Uop::SetLane { s, .. } => r(s, f),
        Uop::Exit(Exit::Indirect { v, .. }) => r(v, f),
        Uop::CondExit { s, exit, .. } => {
            r(s, f);
            if let Exit::Indirect { v, .. } = exit {
                r(v, f);
            }
        }
        Uop::SetC { .. }
        | Uop::ClearEx
        | Uop::FpscrFlags
        | Uop::FArith { .. }
        | Uop::FUnary { .. }
        | Uop::FMov { .. }
        | Uop::FImm { .. }
        | Uop::FCmp { .. }
        | Uop::FCvt { .. }
        | Uop::FFromInt { .. }
        | Uop::FToInt { .. }
        | Uop::Vec { .. }
        | Uop::VecScalar { .. }
        | Uop::VecImm { .. }
        | Uop::VecMisc { .. }
        | Uop::VecTrn { .. }
        | Uop::VecDupLane { .. }
        | Uop::Neon(_)
        | Uop::Exit(_) => {}
    }
}

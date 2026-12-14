use super::*;
use std::fmt::{self, Display, Formatter, Write};

mod neon;
mod vfp;

const COND: [&str; 15] = ["eq", "ne", "cs", "cc", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le", ""];

struct R(Reg);

impl Display for R {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match self.0 {
            13 => f.write_str("sp"),
            14 => f.write_str("lr"),
            15 => f.write_str("pc"),
            n => write!(f, "r{n}"),
        }
    }
}

fn lower<T: fmt::Debug>(v: T) -> String {
    format!("{v:?}").to_lowercase()
}

fn shifted(rm: Reg, shift: Shift, amount: u8) -> String {
    match (shift, amount) {
        (Shift::Lsl, 0) => format!("{}", R(rm)),
        (Shift::Rrx, _) => format!("{}, rrx", R(rm)),
        (s, n) => format!("{}, {} #{n}", R(rm), lower(s)),
    }
}

fn operand(o: &Operand) -> String {
    match *o {
        Operand::Imm { value, .. } => format!("#{value:#x}"),
        Operand::Reg { rm, shift, amount } => shifted(rm, shift, amount),
        Operand::RegShift { rm, shift, rs } => format!("{}, {} {}", R(rm), lower(shift), R(rs)),
    }
}

fn address(a: &Addressing) -> String {
    let sign = if a.add { "" } else { "-" };
    let off = match a.offset {
        Offset::Imm(0) => String::new(),
        Offset::Imm(v) => format!(", #{sign}{v:#x}"),
        Offset::Reg { rm, shift, amount } => format!(", {sign}{}", shifted(rm, shift, amount)),
    };
    match (a.index, a.writeback) {
        (true, false) => format!("[{}{off}]", R(a.rn)),
        (true, true) => format!("[{}{off}]!", R(a.rn)),
        (false, _) => format!("[{}]{off}", R(a.rn)),
    }
}

fn list(l: u16) -> String {
    let regs: Vec<String> = (0..16u8).filter(|r| l & (1 << r) != 0).map(|r| R(r).to_string()).collect();
    format!("{{{}}}", regs.join(", "))
}

impl Display for Instr {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let c = COND[self.cond as usize];
        let mut s = String::new();
        let o = &mut s;
        let _ = match self.op {
            Op::Alu { op, s: set, rd, rn, operand: ref opd } => {
                let name = format!("{}{}{c}", lower(op), if set && !op.is_test() { "s" } else { "" });
                match op {
                    AluOp::Mov | AluOp::Mvn => write!(o, "{name} {}, {}", R(rd), operand(opd)),
                    _ if op.is_test() => write!(o, "{name} {}, {}", R(rn), operand(opd)),
                    _ => write!(o, "{name} {}, {}, {}", R(rd), R(rn), operand(opd)),
                }
            }
            Op::Movw { rd, imm } => write!(o, "movw{c} {}, #{imm:#x}", R(rd)),
            Op::Movt { rd, imm } => write!(o, "movt{c} {}, #{imm:#x}", R(rd)),
            Op::Mul { op, s: set, rd, rn, rm, ra } => match op {
                MulOp::Mul => write!(o, "mul{}{c} {}, {}, {}", if set { "s" } else { "" }, R(rd), R(rn), R(rm)),
                _ => write!(o, "{}{}{c} {}, {}, {}, {}", lower(op), if set { "s" } else { "" }, R(rd), R(rn), R(rm), R(ra)),
            },
            Op::MulLong { op, s: set, rdlo, rdhi, rn, rm } => write!(o, "{}{}{c} {}, {}, {}, {}", lower(op), if set { "s" } else { "" }, R(rdlo), R(rdhi), R(rn), R(rm)),
            Op::MulHalf { op, rd, rn, rm, ra, n_top, m_top } => {
                let x = if n_top { "t" } else { "b" };
                let y = if m_top { "t" } else { "b" };
                match op {
                    HalfMulOp::Smla => write!(o, "smla{x}{y}{c} {}, {}, {}, {}", R(rd), R(rn), R(rm), R(ra)),
                    HalfMulOp::Smul => write!(o, "smul{x}{y}{c} {}, {}, {}", R(rd), R(rn), R(rm)),
                    HalfMulOp::Smlaw => write!(o, "smlaw{y}{c} {}, {}, {}, {}", R(rd), R(rn), R(rm), R(ra)),
                    HalfMulOp::Smulw => write!(o, "smulw{y}{c} {}, {}, {}", R(rd), R(rn), R(rm)),
                    HalfMulOp::Smlal => write!(o, "smlal{x}{y}{c} {}, {}, {}, {}", R(ra), R(rd), R(rn), R(rm)),
                }
            }
            Op::MulDual { sub, swap, rd, rn, rm, ra } => {
                let x = if swap { "x" } else { "" };
                match ra {
                    Some(ra) => write!(o, "sml{}d{x}{c} {}, {}, {}, {}", if sub { "s" } else { "a" }, R(rd), R(rn), R(rm), R(ra)),
                    None => write!(o, "smu{}d{x}{c} {}, {}, {}", if sub { "s" } else { "a" }, R(rd), R(rn), R(rm)),
                }
            }
            Op::MulDualLong { sub, swap, rdlo, rdhi, rn, rm } => {
                write!(o, "sml{}ld{}{c} {}, {}, {}, {}", if sub { "s" } else { "a" }, if swap { "x" } else { "" }, R(rdlo), R(rdhi), R(rn), R(rm))
            }
            Op::MulMost { sub, round, rd, rn, rm, ra } => {
                let r = if round { "r" } else { "" };
                match ra {
                    Some(ra) => write!(o, "smml{}{r}{c} {}, {}, {}, {}", if sub { "s" } else { "a" }, R(rd), R(rn), R(rm), R(ra)),
                    None => write!(o, "smmul{r}{c} {}, {}, {}", R(rd), R(rn), R(rm)),
                }
            }
            Op::Div { signed, rd, rn, rm } => write!(o, "{}div{c} {}, {}, {}", if signed { "s" } else { "u" }, R(rd), R(rn), R(rm)),
            Op::Sat { op, rd, rn, rm } => write!(o, "{}{c} {}, {}, {}", lower(op), R(rd), R(rm), R(rn)),
            Op::SatImm { signed, rd, bits, rn, shift, amount } => write!(o, "{}sat{c} {}, #{bits}, {}", if signed { "s" } else { "u" }, R(rd), shifted(rn, shift, amount)),
            Op::Sat16 { signed, rd, bits, rn } => write!(o, "{}sat16{c} {}, #{bits}, {}", if signed { "s" } else { "u" }, R(rd), R(rn)),
            Op::Parallel { op, kind, rd, rn, rm } => write!(o, "{}{}{c} {}, {}, {}", lower(kind), lower(op), R(rd), R(rn), R(rm)),
            Op::Extend { op, rd, rn, rm, rotate } => {
                let name = lower(op);
                let rot = if rotate != 0 { format!(", ror #{rotate}") } else { String::new() };
                match rn {
                    Some(rn) => write!(o, "{}a{}{c} {}, {}, {}{rot}", &name[..3], &name[3..], R(rd), R(rn), R(rm)),
                    None => write!(o, "{name}{c} {}, {}{rot}", R(rd), R(rm)),
                }
            }
            Op::Pkh { top, rd, rn, rm, amount } => {
                write!(o, "pkh{}{c} {}, {}, {}", if top { "tb" } else { "bt" }, R(rd), R(rn), shifted(rm, if top { Shift::Asr } else { Shift::Lsl }, amount))
            }
            Op::Sel { rd, rn, rm } => write!(o, "sel{c} {}, {}, {}", R(rd), R(rn), R(rm)),
            Op::Rev { op, rd, rm } => write!(o, "{}{c} {}, {}", lower(op), R(rd), R(rm)),
            Op::Clz { rd, rm } => write!(o, "clz{c} {}, {}", R(rd), R(rm)),
            Op::Usad8 { rd, rn, rm, ra } => match ra {
                Some(ra) => write!(o, "usada8{c} {}, {}, {}, {}", R(rd), R(rn), R(rm), R(ra)),
                None => write!(o, "usad8{c} {}, {}, {}", R(rd), R(rn), R(rm)),
            },
            Op::Bfi { rd, rn, lsb, msb } => match rn {
                Some(rn) => write!(o, "bfi{c} {}, {}, #{lsb}, #{}", R(rd), R(rn), msb - lsb + 1),
                None => write!(o, "bfc{c} {}, #{lsb}, #{}", R(rd), msb - lsb + 1),
            },
            Op::Bfx { signed, rd, rn, lsb, width } => write!(o, "{}bfx{c} {}, {}, #{lsb}, #{width}", if signed { "s" } else { "u" }, R(rd), R(rn)),
            Op::LoadStore { op, rt, ref addr, user } => write!(o, "{}{}{c} {}, {}", lower(op), if user { "t" } else { "" }, R(rt), address(addr)),
            Op::LoadStoreDual { load, rt, rt2, ref addr } => write!(o, "{}d{c} {}, {}, {}", if load { "ldr" } else { "str" }, R(rt), R(rt2), address(addr)),
            Op::Block { load, rn, list: l, mode, writeback } => {
                write!(o, "{}{}{c} {}{}, {}", if load { "ldm" } else { "stm" }, lower(mode), R(rn), if writeback { "!" } else { "" }, list(l))
            }
            Op::Swap { byte, rt, rt2, rn } => write!(o, "swp{}{c} {}, {}, [{}]", if byte { "b" } else { "" }, R(rt), R(rt2), R(rn)),
            Op::LoadExclusive { size, rt, rt2, rn, imm } => {
                let sfx = ["b", "h", "", "d"][size as usize];
                match size {
                    MemSize::Double => write!(o, "ldrexd{c} {}, {}, [{}]", R(rt), R(rt2), R(rn)),
                    _ => write!(o, "ldrex{sfx}{c} {}, [{}, #{imm:#x}]", R(rt), R(rn)),
                }
            }
            Op::StoreExclusive { size, rd, rt, rt2, rn, imm } => {
                let sfx = ["b", "h", "", "d"][size as usize];
                match size {
                    MemSize::Double => write!(o, "strexd{c} {}, {}, {}, [{}]", R(rd), R(rt), R(rt2), R(rn)),
                    _ => write!(o, "strex{sfx}{c} {}, {}, [{}, #{imm:#x}]", R(rd), R(rt), R(rn)),
                }
            }
            Op::ClearExclusive => write!(o, "clrex"),
            Op::Branch { target, link } => write!(o, "b{}{c} {target:#x}", if link { "l" } else { "" }),
            Op::BranchLinkExchange { target } => write!(o, "blx {target:#x}"),
            Op::BranchExchange { target } => write!(o, "bx {target:#x}"),
            Op::Bx { rm, link } => write!(o, "b{}x{c} {}", if link { "l" } else { "" }, R(rm)),
            Op::CompareBranch { nonzero, rn, target } => write!(o, "cb{}z {}, {target:#x}", if nonzero { "n" } else { "" }, R(rn)),
            Op::TableBranch { half, rn, rm } => write!(o, "tb{} [{}, {}]", if half { "h" } else { "b" }, R(rn), R(rm)),
            Op::It { firstcond, mask } => write!(o, "it {} mask {mask:#x}", COND.get(firstcond as usize).copied().unwrap_or("al")),
            Op::Mrs { rd } => write!(o, "mrs{c} {}, apsr", R(rd)),
            Op::Msr { nzcvq, ge, src } => {
                let fields = format!("{}{}", if nzcvq { "nzcvq" } else { "" }, if ge { "g" } else { "" });
                match src {
                    MsrSource::Imm(v) => write!(o, "msr{c} apsr_{fields}, #{v:#x}"),
                    MsrSource::Reg(r) => write!(o, "msr{c} apsr_{fields}, {}", R(r)),
                }
            }
            Op::SetEnd { big } => write!(o, "setend {}", if big { "be" } else { "le" }),
            Op::Hint(h) => write!(o, "{}{c}", lower(h)),
            Op::Svc { imm } => write!(o, "svc{c} #{imm:#x}"),
            Op::Bkpt { imm } => write!(o, "bkpt #{imm:#x}"),
            Op::Mrc { rt, reg } => write!(o, "mrc{c} {}, {}", R(rt), lower(reg)),
            Op::Mcr { rt, reg } => write!(o, "mcr{c} {}, {}", R(rt), lower(reg)),
            Op::Vfp(ref v) => write!(o, "{}", vfp::text(v, c)),
            Op::Neon(ref n) => write!(o, "{}", neon::text(n)),
            Op::Undefined => write!(o, "undefined"),
            Op::Unsupported => write!(o, "unsupported"),
        };
        f.write_str(&s)
    }
}

pub struct Encoding {
    pub word: u32,
    pub thumb: bool,
}

impl Display for Encoding {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        match (self.thumb, self.word > 0xffff) {
            (true, true) => write!(f, "{:04x} {:04x}", self.word >> 16, self.word & 0xffff),
            (true, false) => write!(f, "{:04x}", self.word),
            (false, _) => write!(f, "{:08x}", self.word),
        }
    }
}

pub struct ItState(pub u8);

impl Display for ItState {
    fn fmt(&self, f: &mut Formatter) -> fmt::Result {
        let cond = COND.get((self.0 >> 4) as usize).copied().filter(|c| !c.is_empty()).unwrap_or("al");
        write!(f, "itstate {:#04x}, executes if {cond}, {} left", self.0, 4 - (self.0 & 0xf).trailing_zeros().min(4))
    }
}

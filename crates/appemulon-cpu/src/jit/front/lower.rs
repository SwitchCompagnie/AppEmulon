use crate::arm::interp::vfp::{FPEXC_EN, FPSID, MVFR0, MVFR1};
use crate::arm::ir::neon::{FloatOp, ImmOp, IntOp, LogicOp, MiscOp, ScalarOp};
use crate::arm::ir::vfp::{FpSysReg, VfpUnary};
use crate::arm::ir::*;
use crate::jit::ir::*;

struct Lw {
    pc: u32,
    thumb: bool,
    len: u8,
    u: Vec<Uop>,
    takes: fn(&Op) -> bool,
}

pub fn lower(i: &Instr, pc: u32, thumb: bool, takes: fn(&Op) -> bool) -> Body {
    let mut l = Lw { pc, thumb, len: i.len, u: Vec::new(), takes };
    match l.op(&i.op) {
        Some(()) => Body::Native(l.u),
        None => Body::Helper,
    }
}

fn sh(s: Shift) -> Sh {
    match s {
        Shift::Lsl => Sh::Lsl,
        Shift::Lsr => Sh::Lsr,
        Shift::Asr => Sh::Asr,
        Shift::Ror | Shift::Rrx => Sh::Ror,
    }
}

fn dreg(r: u8) -> Option<u16> {
    (r < 32).then_some(r as u16 * 8)
}

fn sreg(r: u8) -> Option<u16> {
    (r < 64).then_some(r as u16 * 4)
}

fn freg(double: bool, r: u8) -> Option<u16> {
    if double {
        dreg(r)
    } else {
        sreg(r)
    }
}

impl Lw {
    fn push(&mut self, u: Uop) {
        self.u.push(u);
    }

    fn pcv(&self) -> u32 {
        self.pc.wrapping_add(if self.thumb { 4 } else { 8 })
    }

    fn rv(&self, r: Reg) -> V {
        if r == PC {
            V::I(self.pcv())
        } else {
            V::R(r)
        }
    }

    fn base(&self, r: Reg) -> V {
        if r == PC {
            V::I(self.pcv() & !3)
        } else {
            V::R(r)
        }
    }

    fn next(&self) -> u32 {
        self.pc.wrapping_add(self.len as u32)
    }

    fn link(&self) -> u32 {
        self.next() | self.thumb as u32
    }

    fn op(&mut self, op: &Op) -> Option<()> {
        match *op {
            Op::Alu { op, s, rd, rn, operand } => self.alu(op, s, rd, rn, operand),
            Op::Movw { rd, imm } if rd != PC => {
                self.push(Uop::Mov { d: D::R(rd), s: V::I(imm as u32) });
                Some(())
            }
            Op::Movt { rd, imm } if rd != PC => {
                self.push(Uop::MovTop { d: rd, imm });
                Some(())
            }
            Op::Mul { op, s, rd, rn, rm, ra } if rd != PC => {
                let (a, b) = (self.rv(rn), self.rv(rm));
                match op {
                    MulOp::Mul => self.push(Uop::Bin { op: Bin::Mul, d: Some(D::R(rd)), a, b, f: Fl::No }),
                    MulOp::Mla => {
                        self.push(Uop::Bin { op: Bin::Mul, d: Some(D::T(0)), a, b, f: Fl::No });
                        self.push(Uop::Bin { op: Bin::Add, d: Some(D::R(rd)), a: V::T(0), b: self.rv(ra), f: Fl::No });
                    }
                    MulOp::Mls => {
                        self.push(Uop::Bin { op: Bin::Mul, d: Some(D::T(0)), a, b, f: Fl::No });
                        self.push(Uop::Bin { op: Bin::Sub, d: Some(D::R(rd)), a: self.rv(ra), b: V::T(0), f: Fl::No });
                    }
                }
                if s {
                    self.push(Uop::Nz { s: V::R(rd) });
                }
                Some(())
            }
            Op::MulLong { op, s: false, rdlo, rdhi, rn, rm } if rdlo != PC && rdhi != PC && rdlo != rdhi && op != MulLongOp::Umaal => {
                let signed = matches!(op, MulLongOp::Smull | MulLongOp::Smlal);
                let acc = matches!(op, MulLongOp::Umlal | MulLongOp::Smlal);
                self.push(Uop::MulLong { signed, lo: D::R(rdlo), hi: D::R(rdhi), a: self.rv(rn), b: self.rv(rm), acc });
                Some(())
            }
            Op::MulMost { sub, round, rd, rn, rm, ra } if rd != PC => {
                let acc = ra.map(|r| self.rv(r));
                self.push(Uop::MulMost { sub, round, d: D::R(rd), a: self.rv(rn), b: self.rv(rm), acc });
                Some(())
            }
            Op::Neon(n) => self.neon(n).or_else(|| self.host_neon(n)),
            Op::LoadExclusive { .. } | Op::StoreExclusive { .. } | Op::ClearExclusive if (self.takes)(op) => self.exclusive(op),
            Op::Div { signed, rd, rn, rm } if rd != PC => {
                self.push(Uop::Div { signed, d: D::R(rd), a: self.rv(rn), b: self.rv(rm) });
                Some(())
            }
            Op::Extend { op: ExtendOp::Uxtb16, rd, rn: None, rm, rotate } if rd != PC => {
                let mut s = self.rv(rm);
                if rotate != 0 {
                    self.push(Uop::ShiftImm { op: Sh::Ror, d: D::T(0), a: s, n: rotate, carry: false });
                    s = V::T(0);
                }
                self.push(Uop::Bin { op: Bin::And, d: Some(D::R(rd)), a: s, b: V::I(0x00ff_00ff), f: Fl::No });
                Some(())
            }
            Op::MulHalf { op: half @ (HalfMulOp::Smul | HalfMulOp::Smla), rd, rn, rm, ra, n_top, m_top } if rd != PC && (half == HalfMulOp::Smul || (self.takes)(op)) => {
                self.half(rn, n_top, 0);
                self.half(rm, m_top, 1);
                if half == HalfMulOp::Smla {
                    self.push(Uop::Bin { op: Bin::Mul, d: Some(D::T(0)), a: V::T(0), b: V::T(1), f: Fl::No });
                    self.push(Uop::AddQ { d: D::R(rd), a: V::T(0), b: self.rv(ra) });
                } else {
                    self.push(Uop::Bin { op: Bin::Mul, d: Some(D::R(rd)), a: V::T(0), b: V::T(1), f: Fl::No });
                }
                Some(())
            }
            Op::Extend { op, rd, rn, rm, rotate } if rd != PC => {
                let (signed, half) = match op {
                    ExtendOp::Sxtb => (true, false),
                    ExtendOp::Sxth => (true, true),
                    ExtendOp::Uxtb => (false, false),
                    ExtendOp::Uxth => (false, true),
                    ExtendOp::Sxtb16 | ExtendOp::Uxtb16 => return None,
                };
                let s = self.rv(rm);
                match rn {
                    Some(n) => {
                        self.push(Uop::Ext { signed, half, d: D::T(0), s, rot: rotate });
                        self.push(Uop::Bin { op: Bin::Add, d: Some(D::R(rd)), a: V::T(0), b: self.rv(n), f: Fl::No });
                    }
                    None => self.push(Uop::Ext { signed, half, d: D::R(rd), s, rot: rotate }),
                }
                Some(())
            }
            Op::Pkh { top, rd, rn, rm, amount } if rd != PC && amount < 32 => {
                let b = if amount == 0 {
                    self.rv(rm)
                } else {
                    self.push(Uop::ShiftImm { op: if top { Sh::Asr } else { Sh::Lsl }, d: D::T(0), a: self.rv(rm), n: amount, carry: false });
                    V::T(0)
                };
                let (ma, mb) = if top { (0xffff_0000, 0xffff) } else { (0xffff, 0xffff_0000) };
                self.push(Uop::Bin { op: Bin::And, d: Some(D::T(0)), a: b, b: V::I(mb), f: Fl::No });
                self.push(Uop::Bin { op: Bin::And, d: Some(D::T(1)), a: self.rv(rn), b: V::I(ma), f: Fl::No });
                self.push(Uop::Bin { op: Bin::Orr, d: Some(D::R(rd)), a: V::T(0), b: V::T(1), f: Fl::No });
                Some(())
            }
            Op::Rev { op, rd, rm } if rd != PC => {
                let op = match op {
                    RevOp::Rev => RevK::Rev,
                    RevOp::Rev16 => RevK::Rev16,
                    RevOp::Revsh => RevK::Revsh,
                    RevOp::Rbit => return None,
                };
                self.push(Uop::Rev { op, d: D::R(rd), s: self.rv(rm) });
                Some(())
            }
            Op::Clz { rd, rm } if rd != PC => {
                self.push(Uop::Clz { d: D::R(rd), s: self.rv(rm) });
                Some(())
            }
            Op::Bfi { rd, rn, lsb, msb } if rd != PC && msb >= lsb && msb < 32 => {
                let s = rn.map_or(V::I(0), |r| self.rv(r));
                self.push(Uop::Bfi { d: rd, s, lsb, width: msb - lsb + 1 });
                Some(())
            }
            Op::Bfx { signed, rd, rn, lsb, width } if rd != PC && width >= 1 && lsb as u32 + width as u32 <= 32 => {
                self.push(Uop::Bfx { signed, d: D::R(rd), s: self.rv(rn), lsb, width });
                Some(())
            }
            Op::LoadStore { op, rt, addr, user: false } => self.load_store(op, rt, &addr),
            Op::LoadStoreDual { load, rt, rt2, addr } => self.dual(load, rt, rt2, &addr),
            Op::Block { load, rn, list, mode, writeback } => self.block(load, rn, list, mode, writeback),
            Op::Branch { target, link } => {
                if link {
                    self.push(Uop::Mov { d: D::R(LR), s: V::I(self.link()) });
                }
                self.push(Uop::Exit(Exit::Jump { pc: target, thumb: self.thumb }));
                Some(())
            }
            Op::BranchLinkExchange { target } => {
                self.push(Uop::Mov { d: D::R(LR), s: V::I(self.link()) });
                self.push(Uop::Exit(Exit::Jump { pc: target, thumb: !self.thumb }));
                Some(())
            }
            Op::BranchExchange { target } => {
                self.push(Uop::Exit(Exit::Jump { pc: target & !1, thumb: target & 1 != 0 }));
                Some(())
            }
            Op::Bx { rm, link } => {
                let mut v = self.rv(rm);
                if link {
                    if let V::R(r) = v {
                        self.push(Uop::Mov { d: D::T(0), s: V::R(r) });
                        v = V::T(0);
                    }
                    self.push(Uop::Mov { d: D::R(LR), s: V::I(self.link()) });
                }
                self.push(Uop::Exit(Exit::Indirect { v, kind: Ind::Bx }));
                Some(())
            }
            Op::CompareBranch { nonzero, rn, target } => {
                self.push(Uop::CondExit { s: self.rv(rn), nonzero, exit: Exit::Jump { pc: target, thumb: self.thumb } });
                Some(())
            }
            Op::TableBranch { half, rn, rm } => {
                let (base, index) = (self.rv(rn), self.rv(rm));
                let size = if half {
                    self.push(Uop::ShiftImm { op: Sh::Lsl, d: D::T(0), a: index, n: 1, carry: false });
                    self.push(Uop::Bin { op: Bin::Add, d: Some(D::T(1)), a: base, b: V::T(0), f: Fl::No });
                    Size::H
                } else {
                    self.push(Uop::Bin { op: Bin::Add, d: Some(D::T(1)), a: base, b: index, f: Fl::No });
                    Size::B
                };
                self.push(Uop::Load { size, signed: false, d: D::T(2), a: V::T(1), off: 0 });
                self.push(Uop::ShiftImm { op: Sh::Lsl, d: D::T(3), a: V::T(2), n: 1, carry: false });
                self.push(Uop::Bin { op: Bin::Add, d: Some(D::T(3)), a: V::T(3), b: V::I(self.pcv()), f: Fl::No });
                self.push(Uop::Exit(Exit::Indirect { v: V::T(3), kind: Ind::Thumb }));
                Some(())
            }
            Op::It { .. } => Some(()),
            Op::Hint(h) => {
                if matches!(h, Hint::Yield | Hint::Wfe | Hint::Wfi) {
                    self.push(Uop::Exit(Exit::Yield));
                }
                Some(())
            }
            Op::Svc { imm } => {
                let code = if self.thumb { (imm & 0xff) | 0x0100_0000 } else { imm };
                self.push(Uop::Exit(Exit::Svc(code)));
                Some(())
            }
            Op::SetEnd { big: false } => Some(()),
            Op::Mrc { rt, reg: SysReg::Tpidruro } if rt != PC => {
                self.push(Uop::GetField { d: D::R(rt), field: Field::Tpidruro });
                Some(())
            }
            Op::Mrc { rt, reg: SysReg::Tpidrurw } if rt != PC => {
                self.push(Uop::GetField { d: D::R(rt), field: Field::Tpidrurw });
                Some(())
            }
            Op::Mcr { rt, reg: SysReg::Tpidrurw } => {
                self.push(Uop::SetField { field: Field::Tpidrurw, s: self.rv(rt) });
                Some(())
            }
            Op::Mcr { reg: SysReg::Barrier, .. } => Some(()),
            Op::Vfp(v) => self.vfp(v),
            _ => None,
        }
    }

    fn operand(&mut self, o: Operand, carry: bool) -> V {
        match o {
            Operand::Imm { value, carry: c } => {
                if let (true, Some(c)) = (carry, c) {
                    self.push(Uop::SetC { c });
                }
                V::I(value)
            }
            Operand::Reg { rm, shift: Shift::Lsl, amount: 0 } => self.rv(rm),
            Operand::Reg { rm, shift: Shift::Rrx, .. } => {
                self.push(Uop::Rrx { d: D::T(0), a: self.rv(rm), carry });
                V::T(0)
            }
            Operand::Reg { rm, shift, amount } => {
                self.push(Uop::ShiftImm { op: sh(shift), d: D::T(0), a: self.rv(rm), n: amount, carry });
                V::T(0)
            }
            Operand::RegShift { rm, shift, rs } => {
                self.push(Uop::ShiftReg { op: sh(shift), d: D::T(0), a: self.rv(rm), n: self.rv(rs), carry });
                V::T(0)
            }
        }
    }

    fn alu(&mut self, op: AluOp, s: bool, rd: Reg, rn: Reg, operand: Operand) -> Option<()> {
        if s && rd == PC && !op.is_test() {
            return None;
        }
        let logical = matches!(op, AluOp::And | AluOp::Eor | AluOp::Orr | AluOp::Orn | AluOp::Bic | AluOp::Mov | AluOp::Mvn | AluOp::Tst | AluOp::Teq);
        let b = self.operand(operand, s && logical);
        let a = self.rv(rn);
        let f = match (s, logical) {
            (false, _) => Fl::No,
            (true, true) => Fl::Nz,
            (true, false) => Fl::Nzcv,
        };
        let to_pc = rd == PC && !op.is_test();
        let d = if op.is_test() {
            None
        } else if to_pc {
            Some(D::T(1))
        } else {
            Some(D::R(rd))
        };
        let bin = |op: Bin, a: V, b: V| Uop::Bin { op, d, a, b, f };
        match op {
            AluOp::Mov | AluOp::Mvn => {
                let d = d.expect("mov has a destination");
                if op == AluOp::Mov {
                    self.push(Uop::Mov { d, s: b });
                } else {
                    self.push(Uop::Not { d, s: b });
                }
                if s {
                    self.push(Uop::Nz { s: d.v() });
                }
            }
            AluOp::And | AluOp::Tst => self.push(bin(Bin::And, a, b)),
            AluOp::Eor | AluOp::Teq => self.push(bin(Bin::Eor, a, b)),
            AluOp::Orr => self.push(bin(Bin::Orr, a, b)),
            AluOp::Orn => self.push(bin(Bin::Orn, a, b)),
            AluOp::Bic => self.push(bin(Bin::Bic, a, b)),
            AluOp::Add | AluOp::Cmn => self.push(bin(Bin::Add, a, b)),
            AluOp::Adc => self.push(bin(Bin::Adc, a, b)),
            AluOp::Sub | AluOp::Cmp => self.push(bin(Bin::Sub, a, b)),
            AluOp::Sbc => self.push(bin(Bin::Sbc, a, b)),
            AluOp::Rsb => self.push(bin(Bin::Sub, b, a)),
            AluOp::Rsc => self.push(bin(Bin::Sbc, b, a)),
        }
        if to_pc {
            let kind = if self.thumb { Ind::Thumb } else { Ind::Bx };
            self.push(Uop::Exit(Exit::Indirect { v: V::T(1), kind }));
        }
        Some(())
    }

    fn address(&mut self, a: &Addressing) -> (V, i32, Option<V>) {
        match a.offset {
            Offset::Imm(v) => {
                let off = if a.add { v as i32 } else { (v as i32).wrapping_neg() };
                let base = self.base(a.rn);
                if let V::I(b) = base {
                    let target = b.wrapping_add(off as u32);
                    return (V::I(if a.index { target } else { b }), 0, None);
                }
                (base, if a.index { off } else { 0 }, Some(V::I(off as u32)))
            }
            Offset::Reg { rm, shift, amount } => {
                let base = self.rv(a.rn);
                let off = match (shift, amount) {
                    (Shift::Lsl, 0) => self.rv(rm),
                    (Shift::Rrx, _) => {
                        self.push(Uop::Rrx { d: D::T(0), a: self.rv(rm), carry: false });
                        V::T(0)
                    }
                    _ => {
                        self.push(Uop::ShiftImm { op: sh(shift), d: D::T(0), a: self.rv(rm), n: amount, carry: false });
                        V::T(0)
                    }
                };
                self.push(Uop::Bin { op: if a.add { Bin::Add } else { Bin::Sub }, d: Some(D::T(1)), a: base, b: off, f: Fl::No });
                (if a.index { V::T(1) } else { base }, 0, Some(V::T(1)))
            }
        }
    }

    fn writeback(&mut self, rn: Reg, wb: Option<V>) {
        match wb {
            Some(V::T(t)) => self.push(Uop::Mov { d: D::R(rn), s: V::T(t) }),
            Some(off) => self.push(Uop::Bin { op: Bin::Add, d: Some(D::R(rn)), a: V::R(rn), b: off, f: Fl::No }),
            None => {}
        }
    }

    fn load_store(&mut self, op: LoadStoreOp, rt: Reg, a: &Addressing) -> Option<()> {
        if a.writeback && a.rn == PC {
            return None;
        }
        let (size, signed) = match op {
            LoadStoreOp::Ldr | LoadStoreOp::Str => (Size::W, false),
            LoadStoreOp::Ldrb | LoadStoreOp::Strb => (Size::B, false),
            LoadStoreOp::Ldrh | LoadStoreOp::Strh => (Size::H, false),
            LoadStoreOp::Ldrsb => (Size::B, true),
            LoadStoreOp::Ldrsh => (Size::H, true),
        };
        let (addr, off, wb) = self.address(a);
        let wb = if a.writeback { wb } else { None };
        if op.is_load() {
            let direct = wb.is_none() && rt != PC;
            let d = if direct { D::R(rt) } else { D::T(2) };
            self.push(Uop::Load { size, signed, d, a: addr, off });
            self.writeback(a.rn, wb);
            if rt == PC {
                self.push(Uop::Exit(Exit::Indirect { v: V::T(2), kind: Ind::Bx }));
            } else if !direct {
                self.push(Uop::Mov { d: D::R(rt), s: V::T(2) });
            }
        } else {
            self.push(Uop::Store { size, s: self.rv(rt), a: addr, off });
            self.writeback(a.rn, wb);
        }
        Some(())
    }

    fn half(&mut self, r: Reg, top: bool, t: u8) {
        let s = self.rv(r);
        if top {
            self.push(Uop::ShiftImm { op: Sh::Asr, d: D::T(t), a: s, n: 16, carry: false });
        } else {
            self.push(Uop::Ext { signed: true, half: true, d: D::T(t), s, rot: 0 });
        }
    }

    fn exclusive(&mut self, op: &Op) -> Option<()> {
        match *op {
            Op::LoadExclusive { size, rt, rt2, rn, imm } => {
                let double = size == MemSize::Double;
                if rt == PC || (double && rt2 == PC) {
                    return None;
                }
                self.push(Uop::LoadEx { bytes: size.bytes() as u8, lo: D::T(2), hi: D::T(3), a: self.base(rn), off: imm as i32 });
                if double {
                    self.push(Uop::Mov { d: D::R(rt2), s: V::T(3) });
                }
                self.push(Uop::Mov { d: D::R(rt), s: V::T(2) });
            }
            Op::StoreExclusive { size, rd, rt, rt2, rn, imm } => {
                if rd == PC {
                    return None;
                }
                let hi = if size == MemSize::Double { self.rv(rt2) } else { V::I(0) };
                self.push(Uop::StoreEx { bytes: size.bytes() as u8, status: D::T(2), lo: self.rv(rt), hi, a: self.base(rn), off: imm as i32 });
                self.push(Uop::Mov { d: D::R(rd), s: V::T(2) });
            }
            _ => self.push(Uop::ClearEx),
        }
        Some(())
    }

    fn dual(&mut self, load: bool, rt: Reg, rt2: Reg, a: &Addressing) -> Option<()> {
        if rt == PC || rt2 == PC || (a.writeback && (a.rn == PC || (load && (a.rn == rt || a.rn == rt2)))) {
            return None;
        }
        if load && a.writeback && matches!(a.offset, Offset::Reg { rm, .. } if rm == rt || rm == rt2) {
            return None;
        }
        let (addr, off, wb) = self.address(a);
        let wb = if a.writeback { wb } else { None };
        if load {
            self.push(Uop::Load64 { lo: D::T(2), hi: D::T(3), a: addr, off });
            self.push(Uop::Mov { d: D::R(rt), s: V::T(2) });
            self.push(Uop::Mov { d: D::R(rt2), s: V::T(3) });
        } else {
            self.push(Uop::Store64 { lo: self.rv(rt), hi: self.rv(rt2), a: addr, off });
        }
        self.writeback(a.rn, wb);
        Some(())
    }

    fn block(&mut self, load: bool, rn: Reg, list: u16, mode: BlockMode, writeback: bool) -> Option<()> {
        if rn == PC || list == 0 {
            return None;
        }
        let n = list.count_ones() as i32;
        let size = 4 * n;
        let off = match mode {
            BlockMode::Ia => 0,
            BlockMode::Ib => 4,
            BlockMode::Da => 4 - size,
            BlockMode::Db => -size,
        };
        let step = if matches!(mode, BlockMode::Ia | BlockMode::Ib) { size } else { -size };
        let mut items = [Item::I(0); 16];
        let mut k = 0;
        for r in 0..16u8 {
            if list & (1 << r) == 0 {
                continue;
            }
            items[k] = match (load, r) {
                (true, r) if r == rn => Item::T(0),
                (true, PC) => Item::T(1),
                (false, PC) => Item::I(self.pcv()),
                (_, r) => Item::G(r),
            };
            k += 1;
        }
        self.push(Uop::Multi { load, a: V::R(rn), off, n: n as u8, items });
        if writeback {
            self.push(Uop::Bin { op: Bin::Add, d: Some(D::R(rn)), a: V::R(rn), b: V::I(step as u32), f: Fl::No });
        }
        if load && list & (1 << rn) != 0 {
            self.push(Uop::Mov { d: D::R(rn), s: V::T(0) });
        }
        if load && list & 0x8000 != 0 {
            self.push(Uop::Exit(Exit::Indirect { v: V::T(1), kind: Ind::Bx }));
        }
        Some(())
    }

    fn stride(&mut self, rn: Reg, rm: Reg, bytes: u32) {
        let b = match rm {
            PC => return,
            13 => V::I(bytes),
            _ => self.rv(rm),
        };
        self.push(Uop::Bin { op: Bin::Add, d: Some(D::R(rn)), a: V::R(rn), b, f: Fl::No });
    }

    fn host_neon(&mut self, op: NeonOp) -> Option<()> {
        if !(self.takes)(&Op::Neon(op)) {
            return None;
        }
        self.push(Uop::Neon(op));
        match op {
            NeonOp::Elements { regs, interleave, rn, rm, .. } => self.stride(rn, rm, regs as u32 * interleave as u32 * 8),
            NeonOp::AllLanes { size, count, rn, rm, .. } | NeonOp::Lane { size, count, rn, rm, .. } => self.stride(rn, rm, (count as u32) << size),
            _ => {}
        }
        Some(())
    }

    fn neon(&mut self, op: NeonOp) -> Option<()> {
        let r = |x: u8| dreg(x);
        let u = match op {
            NeonOp::Int { op, size, unsigned, q, vd, vn, vm } => {
                let op = match (op, size) {
                    (IntOp::Add, s) => VOp::Add(s),
                    (IntOp::Sub, s) => VOp::Sub(s),
                    (IntOp::Mul, 1 | 2) => VOp::Mul(size),
                    (IntOp::Mla, 1 | 2) => VOp::Mla(size),
                    (IntOp::Mls, 1 | 2) => VOp::Mls(size),
                    (IntOp::Cgt, 0..=2) => VOp::Cgt(size, unsigned),
                    (IntOp::Cge, 0..=2) => VOp::Cge(size, unsigned),
                    (IntOp::Ceq, 0..=2) => VOp::Ceq(size),
                    (IntOp::Tst, 0..=2) => VOp::Tst(size),
                    (IntOp::Max, 0..=2) => VOp::Max(size, unsigned),
                    (IntOp::Min, 0..=2) => VOp::Min(size, unsigned),
                    (IntOp::Qadd, 0 | 1) => VOp::Qadd(size, unsigned),
                    (IntOp::Qsub, 0 | 1) => VOp::Qsub(size, unsigned),
                    _ => return None,
                };
                Uop::Vec { op, q, d: r(vd)?, n: r(vn)?, m: r(vm)? }
            }
            NeonOp::Logic { op, q, vd, vn, vm } => {
                let op = match op {
                    LogicOp::And => VOp::And,
                    LogicOp::Bic => VOp::Bic,
                    LogicOp::Orr => VOp::Orr,
                    LogicOp::Orn => VOp::Orn,
                    LogicOp::Eor => VOp::Eor,
                    LogicOp::Bsl => VOp::Bsl,
                    LogicOp::Bit => VOp::Bit,
                    LogicOp::Bif => VOp::Bif,
                };
                Uop::Vec { op, q, d: r(vd)?, n: r(vn)?, m: r(vm)? }
            }
            NeonOp::Float { op, q, vd, vn, vm } => {
                let op = match op {
                    FloatOp::Add => VOp::FAdd,
                    FloatOp::Sub => VOp::FSub,
                    FloatOp::Mul => VOp::FMul,
                    FloatOp::Mla => VOp::FMla,
                    FloatOp::Mls => VOp::FMls,
                    FloatOp::Max => VOp::FMax,
                    FloatOp::Min => VOp::FMin,
                    FloatOp::Padd if !q => VOp::FPadd,
                    FloatOp::Ceq => VOp::FCeq,
                    FloatOp::Cge => VOp::FCge,
                    FloatOp::Cgt => VOp::FCgt,
                    FloatOp::Acge => VOp::FAcge,
                    FloatOp::Acgt => VOp::FAcgt,
                    _ => return None,
                };
                Uop::Vec { op, q, d: r(vd)?, n: r(vn)?, m: r(vm)? }
            }
            NeonOp::ByScalar { op, size, q, vd, vn, dm, index } => {
                let op = match (op, size) {
                    (ScalarOp::Mulf, 2) => VOp::FMul,
                    (ScalarOp::Mlaf, 2) => VOp::FMla,
                    (ScalarOp::Mlsf, 2) => VOp::FMls,
                    (ScalarOp::Mul, 1 | 2) => VOp::Mul(size),
                    (ScalarOp::Mla, 1 | 2) => VOp::Mla(size),
                    (ScalarOp::Mls, 1 | 2) => VOp::Mls(size),
                    _ => return None,
                };
                if (index as u16) << size >= 8 {
                    return None;
                }
                Uop::VecScalar { op, q, d: r(vd)?, n: r(vn)?, m: r(dm)? + ((index as u16) << size) }
            }
            NeonOp::Imm { op, q, vd, imm } => {
                let op = match op {
                    ImmOp::Mov => VImm::Mov,
                    ImmOp::Orr => VImm::Orr,
                    ImmOp::And => VImm::And,
                };
                Uop::VecImm { op, q, d: r(vd)?, imm }
            }
            NeonOp::Misc { op: MiscOp::Trn, size, q, vd, vm } if size <= 2 && vd != vm => Uop::VecTrn { size, q, d: r(vd)?, m: r(vm)? },
            NeonOp::Misc { op, size, q, vd, vm } => {
                let op = match (op, size) {
                    (MiscOp::FromSigned, 2) => VMisc::FromSigned,
                    (MiscOp::FromUnsigned, 2) => VMisc::FromUnsigned,
                    (MiscOp::ToSigned, 2) => VMisc::ToSigned,
                    (MiscOp::ToUnsigned, 2) => VMisc::ToUnsigned,
                    (MiscOp::Negf, 2) => VMisc::Negf,
                    (MiscOp::Absf, 2) => VMisc::Absf,
                    (MiscOp::Mvn, 0) => VMisc::Mvn,
                    _ => return None,
                };
                Uop::VecMisc { op, q, d: r(vd)?, m: r(vm)? }
            }
            NeonOp::DupCore { size, q, vd, rt } if size <= 2 => Uop::VecDup { size, q, d: r(vd)?, s: self.rv(rt) },
            NeonOp::DupScalar { size, q, vd, dm, index } if size <= 2 && (index as u16) << size < 8 => {
                Uop::VecDupLane { size, q, d: r(vd)?, m: r(dm)? + ((index as u16) << size) }
            }
            NeonOp::Elements { load, regs, interleave: 1, vd, rn, rm, .. } if rn != PC && regs >= 1 && vd as u32 + regs as u32 <= 32 => {
                let mut items = [Item::I(0); 16];
                for (i, it) in items.iter_mut().enumerate().take(regs as usize) {
                    *it = Item::Dd(r(vd + i as u8)?);
                }
                self.push(Uop::Multi { load, a: V::R(rn), off: 0, n: regs, items });
                self.stride(rn, rm, regs as u32 * 8);
                return Some(());
            }
            _ => return None,
        };
        let top = match u {
            Uop::Vec { q: true, d, n, m, .. } => d.max(n).max(m),
            Uop::VecScalar { q: true, d, n, .. } => d.max(n),
            Uop::VecMisc { q: true, d, m, .. } | Uop::VecTrn { q: true, d, m, .. } => d.max(m),
            Uop::VecImm { q: true, d, .. } | Uop::VecDup { q: true, d, .. } | Uop::VecDupLane { q: true, d, .. } => d,
            _ => 0,
        };
        if top >= 31 * 8 {
            return None;
        }
        self.push(u);
        Some(())
    }

    fn vfp(&mut self, op: VfpOp) -> Option<()> {
        match op {
            VfpOp::Transfer { load, double, vd, rn, offset } => {
                let f = freg(double, vd)?;
                let (a, off) = match self.base(rn) {
                    V::I(b) => (V::I(b.wrapping_add(offset as u32)), 0),
                    v => (v, offset),
                };
                self.push(if load { Uop::LoadF { double, f, a, off } } else { Uop::StoreF { double, f, a, off } });
            }
            VfpOp::Multiple { load, double, vd, count, rn, decrement, writeback, words } => {
                if (writeback && rn == PC) || count == 0 || count > 16 || vd as u32 + count as u32 > 32 {
                    return None;
                }
                let bytes = words as i32 * 4;
                let mut items = [Item::I(0); 16];
                for (i, it) in items.iter_mut().enumerate().take(count as usize) {
                    let r = vd + i as u8;
                    *it = if double { Item::Dd(dreg(r)?) } else { Item::S(sreg(r)?) };
                }
                let (a, off) = match self.base(rn) {
                    V::I(b) => (V::I(if decrement { b.wrapping_sub(bytes as u32) } else { b }), 0),
                    v => (v, if decrement { -bytes } else { 0 }),
                };
                self.push(Uop::Multi { load, a, off, n: count, items });
                if writeback {
                    self.push(Uop::Bin { op: Bin::Add, d: Some(D::R(rn)), a: V::R(rn), b: V::I(if decrement { bytes.wrapping_neg() as u32 } else { bytes as u32 }), f: Fl::No });
                }
            }
            VfpOp::ReadSys { reg, rt } => match (reg, rt) {
                (FpSysReg::Fpscr, PC) => self.push(Uop::FpscrFlags),
                (_, PC) => return None,
                (FpSysReg::Fpscr, rt) => self.push(Uop::GetField { d: D::R(rt), field: Field::Fpscr }),
                (r, rt) => {
                    let v = match r {
                        FpSysReg::Fpsid => FPSID,
                        FpSysReg::Mvfr0 => MVFR0,
                        FpSysReg::Mvfr1 => MVFR1,
                        _ => FPEXC_EN,
                    };
                    self.push(Uop::Mov { d: D::R(rt), s: V::I(v) });
                }
            },
            VfpOp::Arith { op, double, vd, vn, vm } => {
                let (d, n, m) = (freg(double, vd)?, freg(double, vn)?, freg(double, vm)?);
                self.push(Uop::FArith { op, double, d, n, m });
            }
            VfpOp::Unary { op, double, vd, vm } => {
                let (d, m) = (freg(double, vd)?, freg(double, vm)?);
                self.push(match op {
                    VfpUnary::Mov => Uop::FMov { double, d, m },
                    VfpUnary::Abs => Uop::FUnary { op: FUn::Abs, double, d, m },
                    VfpUnary::Neg => Uop::FUnary { op: FUn::Neg, double, d, m },
                    VfpUnary::Sqrt => Uop::FUnary { op: FUn::Sqrt, double, d, m },
                });
            }
            VfpOp::MovImm { double, vd, imm } => {
                let d = freg(double, vd)?;
                self.push(Uop::FImm { double, d, imm });
            }
            VfpOp::Compare { double, vd, vm, zero, signaling } => {
                let d = freg(double, vd)?;
                let m = if zero { None } else { Some(freg(double, vm)?) };
                self.push(Uop::FCmp { double, d, m, signaling });
            }
            VfpOp::Precision { to_double, vd, vm } => {
                let (d, m) = (freg(to_double, vd)?, freg(!to_double, vm)?);
                self.push(Uop::FCvt { to_double, d, m });
            }
            VfpOp::FromInt { double, signed, vd, vm } => {
                let (d, m) = (freg(double, vd)?, sreg(vm)?);
                self.push(Uop::FFromInt { double, signed, d, m });
            }
            VfpOp::ToInt { double, signed, round_zero, vd, vm } => {
                let (d, m) = (sreg(vd)?, freg(double, vm)?);
                self.push(Uop::FToInt { double, signed, round_zero, d, m });
            }
            VfpOp::ToCore { rt, sn } if rt != PC => {
                let f = sreg(sn)?;
                self.push(Uop::GetS { d: D::R(rt), f });
            }
            VfpOp::FromCore { sn, rt } => {
                let f = sreg(sn)?;
                self.push(Uop::SetS { f, s: self.rv(rt) });
            }
            VfpOp::PairToCore { rt, rt2, sm } if rt != PC && rt2 != PC => {
                let (a, b) = (sreg(sm)?, sreg(sm + 1)?);
                self.push(Uop::GetS { d: D::T(0), f: a });
                self.push(Uop::GetS { d: D::T(1), f: b });
                self.push(Uop::Mov { d: D::R(rt), s: V::T(0) });
                self.push(Uop::Mov { d: D::R(rt2), s: V::T(1) });
            }
            VfpOp::PairFromCore { sm, rt, rt2 } => {
                let (a, b) = (sreg(sm)?, sreg(sm + 1)?);
                self.push(Uop::SetS { f: a, s: self.rv(rt) });
                self.push(Uop::SetS { f: b, s: self.rv(rt2) });
            }
            VfpOp::ScalarToCore { rt, dn, size, index, signed } if rt != PC && size <= 2 => {
                let f = dreg(dn)? + ((index as u16) << size);
                self.push(Uop::GetLane { d: D::R(rt), f, size, signed });
            }
            VfpOp::ScalarFromCore { dn, rt, size, index } if size <= 2 => {
                let f = dreg(dn)? + ((index as u16) << size);
                self.push(Uop::SetLane { f, s: self.rv(rt), size });
            }
            _ => return None,
        }
        Some(())
    }
}

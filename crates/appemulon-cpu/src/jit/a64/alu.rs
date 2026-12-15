use super::asm::*;
use super::flags::{C, CARRY};
use super::state::HostFlags;
use super::{Emitter, ADDR, FLAGS, STATE, WORK, WORK2};
use crate::arm::ir::Cond;
use crate::jit::ir::{visit_values, Bin, Field, Fl, RevK, Sh, Uop, D, V};
use crate::jit::layout::*;

fn shift_of(op: Sh) -> Shift {
    match op {
        Sh::Lsl => Shift::Lsl,
        Sh::Lsr => Shift::Lsr,
        Sh::Asr => Shift::Asr,
        Sh::Ror => Shift::Ror,
    }
}

fn logic_of(op: Bin) -> Option<Logic> {
    Some(match op {
        Bin::And => Logic::And,
        Bin::Bic => Logic::Bic,
        Bin::Orr => Logic::Orr,
        Bin::Orn => Logic::Orn,
        Bin::Eor => Logic::Eor,
        _ => return None,
    })
}

fn field_offset(f: Field) -> u32 {
    (match f {
        Field::Tpidruro => OFF_TPIDRURO,
        Field::Tpidrurw => OFF_TPIDRURW,
        Field::Fpscr => OFF_FPSCR,
    }) as u32
}

fn dead(t: V, rest: &[Uop]) -> bool {
    let mut used = false;
    for u in rest {
        visit_values(u, &mut |v, write| used |= v == t && !write);
    }
    !used
}

#[derive(Clone, Copy)]
enum Src {
    Reg(Operand),
    Imm(u32),
}

impl Emitter<'_> {
    pub(super) fn fuse(&mut self, uops: &[Uop], masks: &[u8]) -> Option<usize> {
        let [first, second, rest @ ..] = uops else { return None };
        let temp = match *first {
            Uop::ShiftImm { d: D::T(t), .. } | Uop::Bin { op: Bin::Mul, d: Some(D::T(t)), .. } => V::T(t),
            _ => return None,
        };
        if !dead(temp, rest) {
            return None;
        }
        match (*first, *second) {
            (Uop::ShiftImm { op, a, n, carry, .. }, Uop::Mov { d, s }) if s == temp => {
                self.shift_imm(op, d, a, n, carry && masks[0] & C != 0);
            }
            (Uop::ShiftImm { op, a, n: n @ 1..=31, carry, .. }, _) if !(carry && masks[0] & C != 0) && !matches!(a, V::I(_)) => match *second {
                Uop::Not { d, s } if s == temp => {
                    let m = Operand(self.reg(a, WORK), shift_of(op), n);
                    let d = self.dst(d);
                    self.a.logic(Logic::Orn, W::W, d, ZR, m);
                }
                Uop::Bin { op: bin, d, a: x, b, f } if (x == temp) != (b == temp) => {
                    let swapped = x == temp;
                    let rotated = op == Sh::Ror && logic_of(bin).is_none();
                    let fixed = swapped && !matches!(bin, Bin::Add | Bin::And | Bin::Orr | Bin::Eor);
                    if rotated || fixed || matches!(bin, Bin::Adc | Bin::Sbc | Bin::Mul) {
                        return None;
                    }
                    let m = Operand(self.reg(a, WORK), shift_of(op), n);
                    self.bin(bin, d, if swapped { b } else { x }, Src::Reg(m), f, masks[1]);
                }
                _ => return None,
            },
            (Uop::Bin { a, b, .. }, Uop::Bin { op: bin @ (Bin::Add | Bin::Sub), d: Some(d), a: x, b: y, f: Fl::No }) => {
                let other = match bin {
                    Bin::Add if x == temp && y != temp => y,
                    _ if y == temp && x != temp => x,
                    _ => return None,
                };
                let (n, m) = (self.reg(a, WORK), self.reg(b, WORK2));
                let acc = self.reg(other, ADDR);
                let d = self.dst(d);
                self.a.madd(bin == Bin::Sub, d, n, m, acc);
            }
            _ => return None,
        }
        Some(2)
    }

    pub(super) fn integer(&mut self, u: &Uop, mask: u8) {
        match *u {
            Uop::Mov { d, s } => {
                let d = self.dst(d);
                match s {
                    V::I(x) => self.a.mov_i(d, x),
                    _ => {
                        let s = self.reg(s, d);
                        if s != d {
                            self.a.mov(W::W, d, s);
                        }
                    }
                }
            }
            Uop::Bin { op, d, a, b, f } => {
                let src = match b {
                    V::I(x) => Src::Imm(x),
                    _ => Src::Reg(self.reg(b, WORK2).into()),
                };
                self.bin(op, d, a, src, f, mask);
            }
            Uop::Nz { s } => {
                if mask != 0 {
                    let r = self.reg(s, WORK);
                    self.a.tst(W::W, r, r);
                    self.keep_nz(mask);
                }
            }
            Uop::Not { d, s } => {
                let d = self.dst(d);
                let s = self.reg(s, WORK);
                self.a.logic(Logic::Orn, W::W, d, ZR, s);
            }
            Uop::SetC { c } => {
                if mask & C != 0 {
                    self.set_carry(c);
                }
            }
            Uop::ShiftImm { op, d, a, n, carry } => self.shift_imm(op, d, a, n, carry && mask & C != 0),
            Uop::Rrx { d, a, carry } => {
                let s = self.reg(a, WORK2);
                self.a.shift_i(Shift::Lsr, W::W, ADDR, FLAGS, CARRY);
                if carry && mask & C != 0 {
                    self.keep_carry(s, 0);
                }
                let d = self.dst(d);
                self.a.extr(W::W, d, ADDR, s, 1);
            }
            Uop::ShiftReg { op, d, a, n, carry } => {
                if carry && mask & C != 0 {
                    self.shift_reg_carry(op, d, a, n);
                } else {
                    self.shift_reg(op, d, a, n);
                }
            }
            Uop::Div { signed, d, a, b } => {
                let (n, m) = (self.reg(a, WORK), self.reg(b, WORK2));
                let d = self.dst(d);
                self.a.div(signed, d, n, m);
            }
            Uop::MulLong { .. } | Uop::MulMost { .. } => self.mul_long(u),
            Uop::Ext { .. } | Uop::Rev { .. } | Uop::Clz { .. } | Uop::MovTop { .. } | Uop::Bfi { .. } | Uop::Bfx { .. } => self.bits(u),
            Uop::GetField { d, field: Field::Fpscr } => {
                let d = self.dst(d);
                self.a.mrs(WORK, Sys::Fpsr);
                self.a.ldr(Width::W, WORK2, STATE, OFF_FPSCR as u32);
                self.a.orr(W::W, d, WORK, WORK2);
            }
            Uop::GetField { d, field } => {
                let d = self.dst(d);
                self.a.ldr(Width::W, d, STATE, field_offset(field));
            }
            Uop::SetField { field, s } => {
                assert!(field != Field::Fpscr, "the interpreter writes fpscr");
                let s = self.reg(s, WORK);
                self.a.str(Width::W, s, STATE, field_offset(field));
            }
            Uop::FpscrFlags => self.fpscr_flags(mask),
            _ => unreachable!("not an integer uop: {u:?}"),
        }
    }

    fn mul_long(&mut self, u: &Uop) {
        match *u {
            Uop::MulLong { signed, lo, hi, a, b, acc } => {
                let (n, m) = (self.reg(a, WORK), self.reg(b, WORK2));
                let (lo, hi) = (self.dst(lo), self.dst(hi));
                let base = if acc {
                    self.a.orr(W::X, ADDR, lo, Operand(hi, Shift::Lsl, 32));
                    ADDR
                } else {
                    ZR
                };
                self.a.madd_long(signed, false, WORK, n, m, base);
                self.a.mov(W::W, lo, WORK);
                self.a.shift_i(Shift::Lsr, W::X, hi, WORK, 32);
            }
            Uop::MulMost { sub, round, d, a, b, acc } => {
                let (n, m) = (self.reg(a, WORK), self.reg(b, WORK2));
                let base = match acc {
                    Some(v) => {
                        let r = self.reg(v, ADDR);
                        self.a.shift_i(Shift::Lsl, W::X, ADDR, r, 32);
                        ADDR
                    }
                    None => ZR,
                };
                self.a.madd_long(true, sub, WORK, n, m, base);
                if round {
                    self.a.movz(W::W, WORK2, 1, 0x8000);
                    self.a.add(W::X, WORK, WORK, WORK2);
                }
                let d = self.dst(d);
                self.a.shift_i(Shift::Lsr, W::X, d, WORK, 32);
            }
            _ => unreachable!("not a long multiply: {u:?}"),
        }
    }

    fn bits(&mut self, u: &Uop) {
        match *u {
            Uop::Ext { signed, half, d, s, rot } => {
                let mut r = self.reg(s, WORK);
                let width = if half { 16 } else { 8 };
                let mut lsb = rot;
                if rot + width > 32 {
                    self.a.shift_i(Shift::Ror, W::W, WORK, r, rot);
                    (r, lsb) = (WORK, 0);
                }
                let d = self.dst(d);
                self.a.extract(signed, W::W, d, r, lsb, width);
            }
            Uop::Rev { op, d, s } => {
                let s = self.reg(s, WORK);
                let d = self.dst(d);
                if op == RevK::Rev {
                    self.a.rev(d, s);
                } else {
                    self.a.rev16(d, s);
                }
                if op == RevK::Revsh {
                    self.a.extract(true, W::W, d, d, 0, 16);
                }
            }
            Uop::Clz { d, s } => {
                let s = self.reg(s, WORK);
                let d = self.dst(d);
                self.a.clz(d, s);
            }
            Uop::MovTop { d, imm } => {
                let d = self.dst(D::R(d));
                self.a.movk(W::W, d, 1, imm as u32);
            }
            Uop::Bfi { d, s, lsb, width } => {
                let s = self.reg(s, WORK);
                let d = self.dst(D::R(d));
                self.a.bfi(W::W, d, s, lsb, width);
            }
            Uop::Bfx { signed, d, s, lsb, width } => {
                let s = self.reg(s, WORK);
                let d = self.dst(d);
                self.a.extract(signed, W::W, d, s, lsb, width);
            }
            _ => unreachable!("not a bit field uop: {u:?}"),
        }
    }

    fn bin(&mut self, op: Bin, d: Option<D>, a: V, b: Src, f: Fl, mask: u8) {
        let flags = f != Fl::No && mask != 0;
        if d.is_none() && !flags {
            return;
        }
        let out = d.map(|d| self.dst(d));
        match op {
            Bin::Add | Bin::Sub => self.add_sub(op == Bin::Sub, flags, out, a, b),
            Bin::Adc | Bin::Sbc => {
                let m = self.plain(b);
                self.flags_to_host(C);
                let n = self.reg(a, WORK);
                self.a.adc_sbc(op == Bin::Sbc, flags, out.unwrap_or(ZR), n, m);
            }
            Bin::Mul => {
                let m = self.plain(b);
                let n = self.reg(a, WORK);
                self.a.madd(false, out.unwrap_or(ZR), n, m, ZR);
            }
            _ => self.logic(op, flags, out, a, b),
        }
        if flags {
            if f == Fl::Nz {
                self.keep_nz(mask);
            } else {
                self.keep_nzcv(mask);
            }
        }
    }

    fn plain(&mut self, b: Src) -> Gp {
        match b {
            Src::Imm(x) => self.reg(V::I(x), WORK2),
            Src::Reg(Operand(r, _, amount)) => {
                assert!(amount == 0, "no shifted form");
                r
            }
        }
    }

    fn add_sub(&mut self, sub: bool, flags: bool, d: Option<Gp>, a: V, b: Src) {
        let d = d.unwrap_or(ZR);
        let n = self.reg(a, WORK);
        let m = match b {
            Src::Reg(m) => m,
            Src::Imm(x) => {
                let direct = imm::add_sub(x).map(|v| (sub, v));
                let negated = imm::add_sub(x.wrapping_neg()).map(|v| (!sub, v));
                if let (Some((sub, field)), true) = (direct.or(negated), n != ZR) {
                    if x != 0 || flags || n != d {
                        self.a.add_sub_i(Sum::new(sub, flags), W::W, d, n, field);
                    }
                    return;
                }
                self.reg(V::I(x), WORK2).into()
            }
        };
        self.a.add_sub(Sum::new(sub, flags), W::W, d, n, m);
    }

    fn logic(&mut self, op: Bin, flags: bool, d: Option<Gp>, a: V, b: Src) {
        let direct = matches!(op, Bin::And | Bin::Bic);
        let d = d.unwrap_or(if direct { ZR } else { WORK });
        let n = self.reg(a, WORK);
        let (op, m) = match b {
            Src::Reg(m) => (op, Ok(m)),
            Src::Imm(x) => {
                let (op, x) = match op {
                    Bin::Bic => (Bin::And, !x),
                    Bin::Orn => (Bin::Orr, !x),
                    op => (op, x),
                };
                let field = imm::bitmask(x as u64, false);
                (op, field.ok_or(x).map_or_else(|x| Ok(self.reg(V::I(x), WORK2).into()), Err))
            }
        };
        let kind = match logic_of(op).expect("a logical operation") {
            Logic::And if flags => Logic::Ands,
            Logic::Bic if flags => Logic::Bics,
            k => k,
        };
        match m {
            Ok(m) => self.a.logic(kind, W::W, d, n, m),
            Err(field) => self.a.logic_i(kind, W::W, d, n, field),
        }
        if flags && !direct {
            self.a.tst(W::W, d, d);
        }
    }

    fn shift_imm(&mut self, op: Sh, d: D, a: V, n: u8, carry: bool) {
        let s = self.reg(a, WORK2);
        let d = self.dst(d);
        if n == 0 {
            if s != d {
                self.a.mov(W::W, d, s);
            }
            return;
        }
        if carry {
            let bit = if op == Sh::Lsl { 32u8.saturating_sub(n) } else { (n - 1) & 31 };
            self.keep_carry(s, bit);
        }
        match (op, n) {
            (Sh::Lsl | Sh::Lsr, 32..) => self.a.movz(W::W, d, 0, 0),
            (Sh::Asr, 32..) => self.a.shift_i(Shift::Asr, W::W, d, s, 31),
            _ => self.a.shift_i(shift_of(op), W::W, d, s, n & 31),
        }
    }

    fn shift_reg(&mut self, op: Sh, d: D, a: V, n: V) {
        let (s, by) = (self.reg(a, WORK), self.reg(n, WORK2));
        let d = self.dst(d);
        let far = match op {
            Sh::Ror => {
                self.a.shift_r(Shift::Ror, W::W, d, s, by);
                return;
            }
            Sh::Asr => {
                self.a.shift_i(Shift::Asr, W::W, ADDR, s, 31);
                self.a.extract(true, W::X, WORK, s, 0, 32);
                self.a.shift_r(Shift::Asr, W::X, WORK, WORK, by);
                ADDR
            }
            _ => {
                self.a.shift_r(shift_of(op), W::X, WORK, s, by);
                ZR
            }
        };
        let field = imm::bitmask(0xc0, false).expect("an encodable mask");
        self.a.logic_i(Logic::Ands, W::W, ZR, by, field);
        self.a.csel(Cond::Eq, W::W, d, WORK, far);
        self.now.flags = HostFlags::Stale;
    }

    fn shift_reg_carry(&mut self, op: Sh, d: D, a: V, n: V) {
        let (s, by) = (self.reg(a, WORK), self.reg(n, WORK2));
        let done = self.a.label();
        if op == Sh::Asr {
            self.a.extract(true, W::X, WORK, s, 0, 32);
        } else if s != WORK {
            self.a.mov(W::W, WORK, s);
        }
        self.a.extract(false, W::W, WORK2, by, 0, 8);
        self.a.cb(false, W::W, WORK2, done);
        if op != Sh::Ror {
            self.a.movz(W::W, ADDR, 0, 40);
            self.a.cmp_i(W::W, WORK2, 40);
            self.a.csel(Cond::Ls, W::W, WORK2, WORK2, ADDR);
        }
        match op {
            Sh::Lsl => {
                self.a.shift_r(Shift::Lsl, W::X, WORK, WORK, WORK2);
                self.a.shift_i(Shift::Lsr, W::X, ADDR, WORK, 32);
            }
            Sh::Lsr | Sh::Asr => {
                self.a.sub_i(W::W, WORK2, WORK2, 1);
                self.a.shift_r(shift_of(op), W::X, ADDR, WORK, WORK2);
                self.a.shift_i(shift_of(op), W::X, WORK, ADDR, 1);
            }
            Sh::Ror => {
                self.a.shift_r(Shift::Ror, W::W, WORK, WORK, WORK2);
                self.a.shift_i(Shift::Lsr, W::W, ADDR, WORK, 31);
            }
        }
        self.a.bfi(W::W, FLAGS, ADDR, CARRY, 1);
        self.a.bind(done);
        let d = self.dst(d);
        self.a.mov(W::W, d, WORK);
        self.now.flags = HostFlags::Stale;
    }
}

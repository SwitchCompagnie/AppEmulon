use super::asm::*;
use super::{st, Emitter, Hf, Loc};
use crate::jit::ir::{Bin, Field, Fl, RevK, Sh, Uop, D, V};
use crate::arm::state::ArmState;
use crate::jit::layout::*;
use std::mem::offset_of;

const OFF_Q: usize = offset_of!(ArmState, q);

impl Emitter<'_> {
    fn alu_v(&mut self, op: Alu, dst: Gp, b: V) {
        match self.loc(b) {
            Loc::G(g) => self.a.alu_r(op, W::D, dst, g),
            Loc::M(m) => self.a.alu_r(op, W::D, dst, m),
            Loc::I(x) => self.a.alu_i(op, W::D, dst, x as i32),
        }
    }

    fn reg_of(&self, v: V) -> Option<Gp> {
        match self.loc(v) {
            Loc::G(g) => Some(g),
            _ => None,
        }
    }

    fn carry_in(&mut self, invert: bool) {
        self.a.alu_i(Alu::Cmp, W::B, Self::flag_mem(2), 1);
        if !invert {
            self.a.cmc();
        }
    }

    pub(super) fn integer(&mut self, u: &Uop, mask: u8) {
        match *u {
            Uop::Mov { d, s } => self.mov(d, s),
            Uop::Bin { op, d, a, b, f } => self.bin(op, d, a, b, f, mask),
            Uop::Nz { s } => {
                match self.loc(s) {
                    Loc::G(g) => self.a.test(W::D, g, g),
                    Loc::M(m) => self.a.alu_i(Alu::Cmp, W::D, m, 0),
                    Loc::I(x) => {
                        self.a.mov_i(W::D, RAX, x as i32);
                        self.a.test(W::D, RAX, RAX);
                    }
                }
                self.store_flags(mask & 12, Hf::Logic);
                self.hf = Hf::Logic;
            }
            Uop::AddQ { d, a, b } => {
                let fits = self.a.label();
                self.get(a, RAX);
                match self.loc(b) {
                    Loc::I(x) => self.a.alu_i(Alu::Add, W::D, RAX, x as i32),
                    Loc::G(g) => self.a.alu(Alu::Add, W::D, RAX, g),
                    Loc::M(m) => self.a.alu_r(Alu::Add, W::D, RAX, m),
                }
                self.a.jcc(Cc::No, fits);
                self.a.mov_i(W::B, st(OFF_Q), 1);
                self.a.bind(fits);
                self.put(d, RAX);
                self.hf = Hf::No;
            }
            Uop::Not { d, s } => {
                let r = self.work(d, None);
                self.get(s, r);
                self.a.not(W::D, r);
                self.put(d, r);
            }
            Uop::SetC { c } => {
                if mask & 2 != 0 {
                    self.a.mov_i(W::B, Self::flag_mem(2), c as i32);
                }
            }
            Uop::ShiftImm { op, d, a, n, carry } => self.shift_imm(op, d, a, n, carry && mask & 2 != 0),
            Uop::Rrx { d, a, carry } => {
                self.get(a, RAX);
                self.carry_in(false);
                self.a.shift_i(Shf::Rcr, W::D, RAX, 1);
                if carry && mask & 2 != 0 {
                    self.a.setcc(Cc::B, Self::flag_mem(2));
                }
                self.put(d, RAX);
                self.hf = Hf::No;
            }
            Uop::ShiftReg { op, d, a, n, carry } => self.shift_reg(op, d, a, n, carry && mask & 2 != 0),
            Uop::MulLong { signed, lo, hi, a, b, acc } => {
                for (v, r) in [(a, RAX), (b, RCX)] {
                    match (self.loc(v), signed) {
                        (Loc::I(x), true) => self.a.mov_i(W::Q, r, x as i32),
                        (Loc::I(x), false) => self.a.mov_i(W::D, r, x as i32),
                        (Loc::G(g), true) => self.a.movsx(W::D, W::Q, r, g),
                        (Loc::M(m), true) => self.a.movsx(W::D, W::Q, r, m),
                        (_, false) => self.get(v, r),
                    }
                }
                self.a.imul(W::Q, RAX, RCX);
                if acc {
                    self.get(hi.v(), RDX);
                    self.a.shift_i(Shf::Shl, W::Q, RDX, 32);
                    self.get(lo.v(), RCX);
                    self.a.alu(Alu::Or, W::Q, RDX, RCX);
                    self.a.alu(Alu::Add, W::Q, RAX, RDX);
                }
                self.put(lo, RAX);
                self.a.shift_i(Shf::Shr, W::Q, RAX, 32);
                self.put(hi, RAX);
                self.hf = Hf::No;
            }
            Uop::Div { signed, d, a, b } => {
                self.get(b, RCX);
                self.get(a, RAX);
                let (zero, done) = (self.a.label(), self.a.label());
                self.a.test(W::D, RCX, RCX);
                self.a.jcc_short(Cc::E, zero);
                if signed {
                    let normal = self.a.label();
                    self.a.alu_i(Alu::Cmp, W::D, RCX, -1);
                    self.a.jcc_short(Cc::Ne, normal);
                    self.a.neg(W::D, RAX);
                    self.a.jmp_short(done);
                    self.a.bind(normal);
                    self.a.cdq();
                    self.a.idiv(W::D, RCX);
                } else {
                    self.a.mov_i(W::D, RDX, 0);
                    self.a.div(W::D, RCX);
                }
                self.a.jmp_short(done);
                self.a.bind(zero);
                self.a.mov_i(W::D, RAX, 0);
                self.a.bind(done);
                self.put(d, RAX);
                self.hf = Hf::No;
            }
            Uop::Ext { signed, half, d, s, rot } => {
                let r = self.work(d, None);
                self.get(s, r);
                if rot != 0 {
                    self.a.shift_i(Shf::Ror, W::D, r, rot);
                    self.hf = Hf::No;
                }
                let from = if half { W::H } else { W::B };
                if signed {
                    self.a.movsx(from, W::D, r, r);
                } else {
                    self.a.movzx(from, r, r);
                }
                self.put(d, r);
            }
            Uop::Rev { op, d, s } => {
                self.get(s, RAX);
                match op {
                    RevK::Rev => self.a.bswap(W::D, RAX),
                    RevK::Rev16 => {
                        self.a.shift_i(Shf::Ror, W::H, RAX, 8);
                        self.a.shift_i(Shf::Ror, W::D, RAX, 16);
                        self.a.shift_i(Shf::Ror, W::H, RAX, 8);
                        self.a.shift_i(Shf::Ror, W::D, RAX, 16);
                        self.hf = Hf::No;
                    }
                    RevK::Revsh => {
                        self.a.shift_i(Shf::Ror, W::H, RAX, 8);
                        self.a.movsx(W::H, W::D, RAX, RAX);
                        self.hf = Hf::No;
                    }
                }
                self.put(d, RAX);
            }
            Uop::Clz { d, s } => {
                self.get(s, RCX);
                self.a.mov_i(W::D, RDX, -1);
                self.a.bsr(W::D, RCX, RCX);
                self.a.cmov(Cc::E, W::D, RCX, RDX);
                self.a.mov_i(W::D, RAX, 31);
                self.a.alu(Alu::Sub, W::D, RAX, RCX);
                self.put(d, RAX);
                self.hf = Hf::No;
            }
            Uop::MovTop { d, imm } => {
                let r = self.work(D::R(d), None);
                self.get(V::R(d), r);
                self.a.alu_i(Alu::And, W::D, r, 0xffff);
                self.a.alu_i(Alu::Or, W::D, r, ((imm as u32) << 16) as i32);
                self.put(D::R(d), r);
                self.hf = Hf::No;
            }
            Uop::Bfi { d, s, lsb, width } => {
                let mask = if width >= 32 { u32::MAX } else { ((1u32 << width) - 1) << lsb };
                self.get(s, RCX);
                if lsb != 0 {
                    self.a.shift_i(Shf::Shl, W::D, RCX, lsb);
                }
                self.a.alu_i(Alu::And, W::D, RCX, mask as i32);
                let r = self.work(D::R(d), None);
                self.get(V::R(d), r);
                self.a.alu_i(Alu::And, W::D, r, !mask as i32);
                self.a.alu(Alu::Or, W::D, r, RCX);
                self.put(D::R(d), r);
                self.hf = Hf::No;
            }
            Uop::Bfx { signed, d, s, lsb, width } => {
                let r = self.work(d, None);
                self.get(s, r);
                let left = 32 - lsb as u32 - width as u32;
                let right = 32 - width as u32;
                if left > 0 {
                    self.a.shift_i(Shf::Shl, W::D, r, left as u8);
                }
                if right > 0 {
                    self.a.shift_i(if signed { Shf::Sar } else { Shf::Shr }, W::D, r, right as u8);
                }
                self.put(d, r);
                if left > 0 || right > 0 {
                    self.hf = Hf::No;
                }
            }
            Uop::GetField { d, field } => {
                let r = self.work(d, None);
                self.a.load(W::D, r, st(field_offset(field)));
                self.put(d, r);
            }
            Uop::SetField { field, s } => {
                match self.loc(s) {
                    Loc::I(x) => self.a.mov_i(W::D, st(field_offset(field)), x as i32),
                    _ => {
                        self.get(s, RAX);
                        self.a.mov(W::D, st(field_offset(field)), RAX);
                    }
                }
            }
            _ => unreachable!("not an integer uop: {u:?}"),
        }
    }

    fn work(&self, d: D, avoid: Option<V>) -> Gp {
        match self.host(d) {
            Some(h) if avoid.and_then(|v| self.reg_of(v)) != Some(h) => h,
            _ => RAX,
        }
    }

    fn mov(&mut self, d: D, s: V) {
        match (self.loc(d.v()), self.loc(s)) {
            (Loc::M(m), Loc::I(x)) => {
                self.a.mov_i(W::D, m, x as i32);
                self.put_mark(d);
            }
            (Loc::M(m), Loc::G(g)) => {
                self.a.mov(W::D, m, g);
                self.put_mark(d);
            }
            (Loc::G(g), _) => {
                self.get(s, g);
                self.put_mark(d);
            }
            _ => {
                self.get(s, RAX);
                self.put(d, RAX);
            }
        }
    }

    fn put_mark(&mut self, d: D) {
        if let D::R(x) = d {
            if self.alloc.slot[x as usize].is_some() {
                self.dirty |= 1 << x;
            }
        }
    }

    fn bin(&mut self, op: Bin, d: Option<D>, a: V, b: V, f: Fl, mask: u8) {
        let mode = match (op, f) {
            (_, Fl::No) => Hf::No,
            (Bin::Add | Bin::Adc, _) => Hf::Add,
            (Bin::Sub | Bin::Sbc, _) => Hf::Sub,
            _ => Hf::Logic,
        };
        if d.is_none() && matches!(op, Bin::Sub | Bin::And) {
            let x86 = if op == Bin::Sub { Alu::Cmp } else { Alu::And };
            match (self.loc(a), self.loc(b)) {
                (Loc::G(g), lb) => {
                    match (op, lb) {
                        (Bin::And, Loc::G(h)) => self.a.test(W::D, g, h),
                        (Bin::And, Loc::I(x)) => self.a.test_i(W::D, g, x as i32),
                        (Bin::And, Loc::M(m)) => self.a.test(W::D, m, g),
                        (_, Loc::G(h)) => self.a.alu_r(x86, W::D, g, h),
                        (_, Loc::M(m)) => self.a.alu_r(x86, W::D, g, m),
                        (_, Loc::I(x)) => self.a.alu_i(x86, W::D, g, x as i32),
                    }
                }
                (Loc::M(m), Loc::G(h)) => {
                    if op == Bin::And {
                        self.a.test(W::D, m, h);
                    } else {
                        self.a.alu(Alu::Cmp, W::D, m, h);
                    }
                }
                (Loc::M(m), Loc::I(x)) => {
                    if op == Bin::And {
                        self.a.test_i(W::D, m, x as i32);
                    } else {
                        self.a.alu_i(Alu::Cmp, W::D, m, x as i32);
                    }
                }
                _ => {
                    self.get(a, RAX);
                    if op == Bin::And {
                        self.get(b, RCX);
                        self.a.test(W::D, RAX, RCX);
                    } else {
                        self.alu_v(Alu::Cmp, RAX, b);
                    }
                }
            }
            self.store_flags(mask, mode);
            self.hf = if f == Fl::No { Hf::No } else { mode };
            return;
        }
        let r = match d {
            Some(d) => self.work(d, Some(b)),
            None => RAX,
        };
        self.get(a, r);
        match op {
            Bin::Add => self.alu_v(Alu::Add, r, b),
            Bin::Sub => self.alu_v(Alu::Sub, r, b),
            Bin::And => self.alu_v(Alu::And, r, b),
            Bin::Orr => self.alu_v(Alu::Or, r, b),
            Bin::Eor => self.alu_v(Alu::Xor, r, b),
            Bin::Adc => {
                self.carry_in(false);
                self.alu_v(Alu::Adc, r, b);
            }
            Bin::Sbc => {
                self.carry_in(true);
                self.alu_v(Alu::Sbb, r, b);
            }
            Bin::Bic | Bin::Orn => {
                self.get(b, RCX);
                self.a.not(W::D, RCX);
                self.a.alu(if op == Bin::Bic { Alu::And } else { Alu::Or }, W::D, r, RCX);
            }
            Bin::Mul => match self.loc(b) {
                Loc::G(g) => self.a.imul(W::D, r, g),
                Loc::M(m) => self.a.imul(W::D, r, m),
                Loc::I(x) => {
                    self.a.mov_i(W::D, RCX, x as i32);
                    self.a.imul(W::D, r, RCX);
                }
            },
        }
        self.store_flags(mask, mode);
        self.hf = if f == Fl::No { Hf::No } else { mode };
        if let Some(d) = d {
            self.put(d, r);
        }
    }

    fn shift_imm(&mut self, op: Sh, d: D, a: V, n: u8, carry: bool) {
        let r = if carry { RAX } else { self.work(d, None) };
        self.get(a, r);
        match (op, n) {
            (_, 0) => {}
            (Sh::Lsl, 1..=31) => self.a.shift_i(Shf::Shl, W::D, r, n),
            (Sh::Lsr, 1..=31) => self.a.shift_i(Shf::Shr, W::D, r, n),
            (Sh::Asr, 1..=31) => self.a.shift_i(Shf::Sar, W::D, r, n),
            (Sh::Ror, _) => self.a.shift_i(Shf::Ror, W::D, r, n & 31),
            (Sh::Lsl, _) => {
                self.a.shift_i(Shf::Shr, W::D, r, 1);
                self.a.mov_i(W::D, r, 0);
            }
            (Sh::Lsr, _) => {
                self.a.shift_i(Shf::Shl, W::D, r, 1);
                self.a.mov_i(W::D, r, 0);
            }
            (Sh::Asr, _) => {
                self.a.shift_i(Shf::Shl, W::D, r, 1);
                self.a.alu(Alu::Sbb, W::D, r, r);
            }
        }
        if carry && n != 0 {
            self.a.setcc(Cc::B, Self::flag_mem(2));
        }
        self.put(d, r);
        if n != 0 {
            self.hf = Hf::No;
        }
    }

    fn shift_reg(&mut self, op: Sh, d: D, a: V, n: V, carry: bool) {
        self.get(n, RCX);
        self.a.movzx(W::B, RCX, RCX);
        self.get(a, RAX);
        let done = self.a.label();
        self.a.test(W::D, RCX, RCX);
        self.a.jcc(Cc::E, done);
        if op != Sh::Ror {
            self.a.mov_i(W::D, RDX, 40);
            self.a.alu_i(Alu::Cmp, W::D, RCX, 40);
            self.a.cmov(Cc::A, W::D, RCX, RDX);
        }
        match op {
            Sh::Lsl => {
                self.a.shift_cl(Shf::Shl, W::Q, RAX);
                if carry {
                    self.a.bt_op(4, W::Q, RAX, 32);
                }
            }
            Sh::Lsr => {
                self.a.alu_i(Alu::Sub, W::D, RCX, 1);
                self.a.shift_cl(Shf::Shr, W::Q, RAX);
                self.a.shift_i(Shf::Shr, W::Q, RAX, 1);
            }
            Sh::Asr => {
                self.a.movsx(W::D, W::Q, RAX, RAX);
                self.a.alu_i(Alu::Sub, W::D, RCX, 1);
                self.a.shift_cl(Shf::Sar, W::Q, RAX);
                self.a.shift_i(Shf::Sar, W::Q, RAX, 1);
            }
            Sh::Ror => {
                self.a.shift_cl(Shf::Ror, W::D, RAX);
                if carry {
                    self.a.bt_op(4, W::D, RAX, 31);
                }
            }
        }
        if carry {
            self.a.setcc(Cc::B, Self::flag_mem(2));
        }
        self.a.bind(done);
        self.put(d, RAX);
        self.hf = Hf::No;
    }
}

pub fn field_offset(f: Field) -> usize {
    match f {
        Field::Tpidruro => OFF_TPIDRURO,
        Field::Tpidrurw => OFF_TPIDRURW,
        Field::Fpscr => OFF_FPSCR,
    }
}

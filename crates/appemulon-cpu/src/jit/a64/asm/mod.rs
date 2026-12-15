pub mod imm;
mod vector;

pub use vector::*;

use crate::arm::ir::Cond;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Gp(pub u8);

pub const ZR: Gp = Gp(31);
pub const LR: Gp = Gp(30);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    W,
    X,
}

impl W {
    fn sf(self) -> u32 {
        (self == W::X) as u32
    }

    fn bits(self) -> u32 {
        32 << self.sf()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shift {
    Lsl,
    Lsr,
    Asr,
    Ror,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Operand(pub Gp, pub Shift, pub u8);

impl From<Gp> for Operand {
    fn from(r: Gp) -> Operand {
        Operand(r, Shift::Lsl, 0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sum {
    Add,
    Adds,
    Sub,
    Subs,
}

impl Sum {
    pub fn new(sub: bool, flags: bool) -> Sum {
        match (sub, flags) {
            (false, false) => Sum::Add,
            (false, true) => Sum::Adds,
            (true, false) => Sum::Sub,
            (true, true) => Sum::Subs,
        }
    }

    pub fn flags(self) -> bool {
        matches!(self, Sum::Adds | Sum::Subs)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Logic {
    And,
    Bic,
    Orr,
    Orn,
    Eor,
    Ands,
    Bics,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Signed,
    Insert,
    Unsigned,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Width {
    B,
    H,
    W,
    X,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sys {
    Nzcv,
    Fpcr,
    Fpsr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Label(usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reach {
    Imm26,
    Imm19,
    Imm14,
    Adr,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OutOfRange;

pub struct Asm {
    code: Vec<u32>,
    base: u64,
    far: bool,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, Label, Reach)>,
}

fn signed_field(value: i64, bits: u32) -> Option<u32> {
    let limit = 1i64 << (bits - 1);
    (-limit..limit).contains(&value).then_some(value as u32 & ((1u32 << bits) - 1))
}

pub fn branch(from: u64, to: u64) -> u32 {
    let delta = (to as i64).wrapping_sub(from as i64);
    assert!(delta & 3 == 0, "misaligned branch target");
    0x1400_0000 | signed_field(delta >> 2, 26).expect("branch target out of range")
}

impl Asm {
    pub fn new(base: u64, far: bool) -> Asm {
        Asm { code: Vec::new(), base, far, labels: Vec::new(), fixups: Vec::new() }
    }

    pub fn pos(&self) -> usize {
        self.code.len() * 4
    }

    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    pub fn bind(&mut self, l: Label) {
        self.bind_at(l, self.pos());
    }

    pub fn bind_at(&mut self, l: Label, pos: usize) {
        assert!(self.labels[l.0].is_none(), "label bound twice");
        self.labels[l.0] = Some(pos);
    }

    pub fn finish(mut self) -> Result<Vec<u8>, OutOfRange> {
        for (at, l, reach) in std::mem::take(&mut self.fixups) {
            let to = self.labels[l.0].expect("unbound label");
            let delta = to as i64 - at as i64 * 4;
            let field = match reach {
                Reach::Imm26 => signed_field(delta >> 2, 26),
                Reach::Imm19 => signed_field(delta >> 2, 19).map(|v| v << 5),
                Reach::Imm14 => signed_field(delta >> 2, 14).map(|v| v << 5),
                Reach::Adr => signed_field(delta, 21).map(|v| (v & 3) << 29 | (v >> 2) << 5),
            };
            self.code[at] |= field.ok_or(OutOfRange)?;
        }
        Ok(self.code.iter().flat_map(|w| w.to_le_bytes()).collect())
    }

    pub(super) fn emit(&mut self, w: u32) {
        self.code.push(w);
    }

    fn reference(&mut self, w: u32, l: Label, reach: Reach) {
        self.fixups.push((self.code.len(), l, reach));
        self.emit(w);
    }

    pub fn b(&mut self, l: Label) {
        self.reference(0x1400_0000, l, Reach::Imm26);
    }

    fn conditional(&mut self, w: u32, inverted: u32, l: Label, reach: Reach) {
        if self.far {
            self.emit(inverted | 2 << 5);
            self.b(l);
        } else {
            self.reference(w, l, reach);
        }
    }

    pub fn b_if(&mut self, c: Cond, l: Label) {
        assert!(c != Cond::Al, "a conditional branch needs a condition");
        let w = 0x5400_0000 | c as u32;
        self.conditional(w, w ^ 1, l, Reach::Imm19);
    }

    pub fn cb(&mut self, nonzero: bool, w: W, r: Gp, l: Label) {
        let w = 0x3400_0000 | w.sf() << 31 | (nonzero as u32) << 24 | r.0 as u32;
        self.conditional(w, w ^ 1 << 24, l, Reach::Imm19);
    }

    pub fn tb(&mut self, set: bool, r: Gp, bit: u8, l: Label) {
        assert!(bit < 64);
        let w = 0x3600_0000 | (bit as u32 >> 5) << 31 | (set as u32) << 24 | (bit as u32 & 31) << 19 | r.0 as u32;
        self.conditional(w, w ^ 1 << 24, l, Reach::Imm14);
    }

    pub fn adr(&mut self, d: Gp, l: Label) {
        self.reference(0x1000_0000 | d.0 as u32, l, Reach::Adr);
    }

    pub fn b_abs(&mut self, to: u64) {
        let from = self.base + self.pos() as u64;
        self.emit(branch(from, to));
    }

    pub fn bl_abs(&mut self, to: u64) {
        let from = self.base + self.pos() as u64;
        self.emit(branch(from, to) | 1 << 31);
    }

    pub fn br(&mut self, r: Gp) {
        self.emit(0xd61f_0000 | (r.0 as u32) << 5);
    }

    pub fn blr(&mut self, r: Gp) {
        self.emit(0xd63f_0000 | (r.0 as u32) << 5);
    }

    pub fn ret(&mut self, r: Gp) {
        self.emit(0xd65f_0000 | (r.0 as u32) << 5);
    }

    pub fn mrs(&mut self, d: Gp, s: Sys) {
        self.emit(0xd530_0000 | Self::sysreg(s) | d.0 as u32);
    }

    pub fn msr(&mut self, s: Sys, r: Gp) {
        self.emit(0xd510_0000 | Self::sysreg(s) | r.0 as u32);
    }

    fn sysreg(s: Sys) -> u32 {
        match s {
            Sys::Nzcv => 0xb_4200,
            Sys::Fpcr => 0xb_4400,
            Sys::Fpsr => 0xb_4420,
        }
    }

    fn rrr(&mut self, w: u32, d: Gp, n: Gp, m: Gp) {
        self.emit(w | (m.0 as u32) << 16 | (n.0 as u32) << 5 | d.0 as u32);
    }

    pub fn add_sub(&mut self, op: Sum, w: W, d: Gp, n: Gp, m: impl Into<Operand>) {
        let Operand(m, shift, amount) = m.into();
        assert!(shift != Shift::Ror && (amount as u32) < w.bits());
        self.rrr(0x0b00_0000 | w.sf() << 31 | (op as u32) << 29 | (shift as u32) << 22 | (amount as u32) << 10, d, n, m);
    }

    pub fn add_sub_i(&mut self, op: Sum, w: W, d: Gp, n: Gp, field: u32) {
        assert!(n != ZR && (op.flags() || d != ZR), "register 31 is the stack pointer here");
        self.emit(0x1100_0000 | w.sf() << 31 | (op as u32) << 29 | field | (n.0 as u32) << 5 | d.0 as u32);
    }

    pub fn add(&mut self, w: W, d: Gp, n: Gp, m: impl Into<Operand>) {
        self.add_sub(Sum::Add, w, d, n, m);
    }

    pub fn add_i(&mut self, w: W, d: Gp, n: Gp, value: u32) {
        let field = imm::add_sub(value).expect("an encodable addition");
        self.add_sub_i(Sum::Add, w, d, n, field);
    }

    pub fn sub_i(&mut self, w: W, d: Gp, n: Gp, value: u32) {
        let field = imm::add_sub(value).expect("an encodable subtraction");
        self.add_sub_i(Sum::Sub, w, d, n, field);
    }

    pub fn cmp_i(&mut self, w: W, n: Gp, value: u32) {
        let field = imm::add_sub(value).expect("an encodable comparison");
        self.add_sub_i(Sum::Subs, w, ZR, n, field);
    }

    pub fn mov_from_sp(&mut self, d: Gp) {
        assert!(d != ZR);
        self.emit(0x9100_0000 | 31 << 5 | d.0 as u32);
    }

    pub fn adc_sbc(&mut self, sub: bool, flags: bool, d: Gp, n: Gp, m: Gp) {
        self.rrr(0x1a00_0000 | (sub as u32) << 30 | (flags as u32) << 29, d, n, m);
    }

    pub fn logic(&mut self, op: Logic, w: W, d: Gp, n: Gp, m: impl Into<Operand>) {
        let Operand(m, shift, amount) = m.into();
        assert!((amount as u32) < w.bits());
        let (opc, invert) = match op {
            Logic::And => (0, 0),
            Logic::Bic => (0, 1),
            Logic::Orr => (1, 0),
            Logic::Orn => (1, 1),
            Logic::Eor => (2, 0),
            Logic::Ands => (3, 0),
            Logic::Bics => (3, 1),
        };
        self.rrr(0x0a00_0000 | w.sf() << 31 | opc << 29 | (shift as u32) << 22 | invert << 21 | (amount as u32) << 10, d, n, m);
    }

    pub fn logic_i(&mut self, op: Logic, w: W, d: Gp, n: Gp, field: u32) {
        let opc = match op {
            Logic::And => 0,
            Logic::Orr => 1,
            Logic::Eor => 2,
            Logic::Ands => 3,
            _ => unreachable!("no immediate form for {op:?}"),
        };
        assert!(op == Logic::Ands || d != ZR, "register 31 is the stack pointer here");
        self.emit(0x1200_0000 | w.sf() << 31 | opc << 29 | field | (n.0 as u32) << 5 | d.0 as u32);
    }

    pub fn and_i(&mut self, w: W, d: Gp, n: Gp, value: u64) {
        let field = imm::bitmask(value, w == W::X).expect("an encodable mask");
        self.logic_i(Logic::And, w, d, n, field);
    }

    pub fn eor_i(&mut self, w: W, d: Gp, n: Gp, value: u64) {
        let field = imm::bitmask(value, w == W::X).expect("an encodable mask");
        self.logic_i(Logic::Eor, w, d, n, field);
    }

    pub fn orr_i(&mut self, w: W, d: Gp, n: Gp, value: u64) {
        let field = imm::bitmask(value, w == W::X).expect("an encodable mask");
        self.logic_i(Logic::Orr, w, d, n, field);
    }

    pub fn orr(&mut self, w: W, d: Gp, n: Gp, m: impl Into<Operand>) {
        self.logic(Logic::Orr, w, d, n, m);
    }

    pub fn eor(&mut self, w: W, d: Gp, n: Gp, m: impl Into<Operand>) {
        self.logic(Logic::Eor, w, d, n, m);
    }

    pub fn tst(&mut self, w: W, n: Gp, m: Gp) {
        self.logic(Logic::Ands, w, ZR, n, m);
    }

    pub fn mov(&mut self, w: W, d: Gp, s: Gp) {
        self.orr(w, d, ZR, s);
    }

    fn wide_move(&mut self, opc: u32, w: W, d: Gp, part: u32, imm16: u32) {
        self.emit(0x1280_0000 | w.sf() << 31 | opc << 29 | part << 21 | (imm16 & 0xffff) << 5 | d.0 as u32);
    }

    pub fn movz(&mut self, w: W, d: Gp, part: u32, imm16: u32) {
        self.wide_move(2, w, d, part, imm16);
    }

    pub fn movk(&mut self, w: W, d: Gp, part: u32, imm16: u32) {
        self.wide_move(3, w, d, part, imm16);
    }

    pub fn mov_i(&mut self, d: Gp, v: u32) {
        let (lo, hi) = (v & 0xffff, v >> 16);
        if hi == 0 {
            self.movz(W::W, d, 0, lo);
        } else if lo == 0 {
            self.movz(W::W, d, 1, hi);
        } else if hi == 0xffff {
            self.wide_move(0, W::W, d, 0, !lo);
        } else if lo == 0xffff {
            self.wide_move(0, W::W, d, 1, !hi);
        } else if let Some(field) = imm::bitmask(v as u64, false) {
            self.logic_i(Logic::Orr, W::W, d, ZR, field);
        } else {
            self.movz(W::W, d, 0, lo);
            self.movk(W::W, d, 1, hi);
        }
    }

    pub fn mov_i64(&mut self, d: Gp, v: u64) {
        if v >> 32 == 0 {
            return self.mov_i(d, v as u32);
        }
        if let Some(field) = imm::bitmask(v, true) {
            return self.logic_i(Logic::Orr, W::X, d, ZR, field);
        }
        let mut first = true;
        for part in 0..4 {
            let bits = (v >> (16 * part)) as u32 & 0xffff;
            if bits == 0 {
                continue;
            }
            if first {
                self.movz(W::X, d, part, bits);
            } else {
                self.movk(W::X, d, part, bits);
            }
            first = false;
        }
    }

    fn bitfield(&mut self, kind: Field, w: W, d: Gp, n: Gp, immr: u32, imms: u32) {
        assert!(immr < w.bits() && imms < w.bits());
        self.emit(0x1300_0000 | w.sf() << 31 | (kind as u32) << 29 | w.sf() << 22 | immr << 16 | imms << 10 | (n.0 as u32) << 5 | d.0 as u32);
    }

    pub fn extract(&mut self, signed: bool, w: W, d: Gp, n: Gp, lsb: u8, width: u8) {
        assert!(width >= 1);
        self.bitfield(if signed { Field::Signed } else { Field::Unsigned }, w, d, n, lsb as u32, lsb as u32 + width as u32 - 1);
    }

    pub fn bfi(&mut self, w: W, d: Gp, n: Gp, lsb: u8, width: u8) {
        assert!(width >= 1 && lsb as u32 + width as u32 <= w.bits());
        self.bitfield(Field::Insert, w, d, n, (w.bits() - lsb as u32) % w.bits(), width as u32 - 1);
    }

    pub fn shift_i(&mut self, op: Shift, w: W, d: Gp, n: Gp, amount: u8) {
        let (bits, k) = (w.bits(), amount as u32);
        assert!(k < bits);
        match op {
            Shift::Lsl => self.bitfield(Field::Unsigned, w, d, n, (bits - k) % bits, bits - 1 - k),
            Shift::Lsr => self.bitfield(Field::Unsigned, w, d, n, k, bits - 1),
            Shift::Asr => self.bitfield(Field::Signed, w, d, n, k, bits - 1),
            Shift::Ror => self.extr(w, d, n, n, amount),
        }
    }

    pub fn extr(&mut self, w: W, d: Gp, n: Gp, m: Gp, lsb: u8) {
        assert!((lsb as u32) < w.bits());
        self.rrr(0x1380_0000 | w.sf() << 31 | w.sf() << 22 | (lsb as u32) << 10, d, n, m);
    }

    pub fn shift_r(&mut self, op: Shift, w: W, d: Gp, n: Gp, m: Gp) {
        self.rrr(0x1ac0_2000 | w.sf() << 31 | (op as u32) << 10, d, n, m);
    }

    pub fn div(&mut self, signed: bool, d: Gp, n: Gp, m: Gp) {
        self.rrr(0x1ac0_0800 | (signed as u32) << 10, d, n, m);
    }

    pub fn csel(&mut self, c: Cond, w: W, d: Gp, n: Gp, m: Gp) {
        self.rrr(0x1a80_0000 | w.sf() << 31 | (c as u32) << 12, d, n, m);
    }

    pub fn cset(&mut self, c: Cond, d: Gp) {
        assert!(c != Cond::Al);
        self.rrr(0x1a80_0400 | (c as u32 ^ 1) << 12, d, ZR, ZR);
    }

    pub fn rev(&mut self, d: Gp, n: Gp) {
        self.rrr(0x5ac0_0800, d, n, Gp(0));
    }

    pub fn rev16(&mut self, d: Gp, n: Gp) {
        self.rrr(0x5ac0_0400, d, n, Gp(0));
    }

    pub fn clz(&mut self, d: Gp, n: Gp) {
        self.rrr(0x5ac0_1000, d, n, Gp(0));
    }

    pub fn madd(&mut self, sub: bool, d: Gp, n: Gp, m: Gp, a: Gp) {
        self.rrr(0x1b00_0000 | (sub as u32) << 15 | (a.0 as u32) << 10, d, n, m);
    }

    pub fn madd_long(&mut self, signed: bool, sub: bool, d: Gp, n: Gp, m: Gp, a: Gp) {
        self.rrr(0x9b20_0000 | (!signed as u32) << 23 | (sub as u32) << 15 | (a.0 as u32) << 10, d, n, m);
    }

    fn mem_parts(width: Width, load: bool, signed: bool) -> u32 {
        assert!(!signed || load && matches!(width, Width::B | Width::H));
        let opc = if signed { 3 } else { load as u32 };
        (width as u32) << 30 | opc << 22
    }

    pub fn mem(&mut self, width: Width, load: bool, signed: bool, t: Gp, n: Gp, off: u32) {
        let scale = width as u32;
        assert!(n != ZR && off & ((1 << scale) - 1) == 0 && off >> scale < 0x1000, "unencodable offset {off:#x}");
        self.emit(0x3900_0000 | Self::mem_parts(width, load, signed) | (off >> scale) << 10 | (n.0 as u32) << 5 | t.0 as u32);
    }

    pub fn ldr(&mut self, w: Width, t: Gp, n: Gp, off: u32) {
        self.mem(w, true, false, t, n, off);
    }

    pub fn str(&mut self, w: Width, t: Gp, n: Gp, off: u32) {
        self.mem(w, false, false, t, n, off);
    }

    pub fn mem_idx(&mut self, width: Width, load: bool, signed: bool, t: Gp, n: Gp, index: Gp) {
        assert!(n != ZR);
        self.rrr(0x3820_4800 | Self::mem_parts(width, load, signed), t, n, index);
    }

    pub fn ldr_table(&mut self, t: Gp, n: Gp, index: Gp) {
        assert!(n != ZR);
        self.rrr(0xf860_5800, t, n, index);
    }

    fn pair_imm(off: i32, scale: u32) -> u32 {
        assert!(off & ((1 << scale) - 1) == 0);
        signed_field((off >> scale) as i64, 7).expect("an encodable pair offset") << 15
    }

    pub(super) fn pair_fields(t: u8, t2: u8, n: u8, off: i32, scale: u32) -> u32 {
        Self::pair_imm(off, scale) | (t2 as u32) << 10 | (n as u32) << 5 | t as u32
    }

    pub fn pair(&mut self, w: W, load: bool, t: Gp, t2: Gp, n: Gp, off: i32) {
        assert!(n != ZR && !(load && t == t2));
        let fields = Self::pair_fields(t.0, t2.0, n.0, off, 2 + w.sf());
        self.emit(0x2900_0000 | w.sf() << 31 | (load as u32) << 22 | fields);
    }

    pub fn sp_pair(&mut self, load: bool, t: Gp, t2: Gp, off: i32) {
        self.emit(0xa900_0000 | (load as u32) << 22 | Self::pair_fields(t.0, t2.0, 31, off, 3));
    }

    pub fn push_frame(&mut self, t: Gp, t2: Gp, size: i32) {
        self.emit(0xa980_0000 | Self::pair_fields(t.0, t2.0, 31, -size, 3));
    }

    pub fn pop_frame(&mut self, t: Gp, t2: Gp, size: i32) {
        self.emit(0xa8c0_0000 | Self::pair_fields(t.0, t2.0, 31, size, 3));
    }

    pub fn sp_mem(&mut self, load: bool, t: Gp, off: u32) {
        assert!(off & 7 == 0 && off >> 3 < 0x1000);
        self.emit(0xf900_0000 | (load as u32) << 22 | (off >> 3) << 10 | 31 << 5 | t.0 as u32);
    }
}

#[cfg(test)]
mod tests;

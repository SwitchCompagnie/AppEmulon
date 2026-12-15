use super::{Asm, Gp, W};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Vr(pub u8);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Arr {
    pub q: bool,
    pub size: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FpBin(u32);

impl FpBin {
    pub const MUL: FpBin = FpBin(0);
    pub const DIV: FpBin = FpBin(1);
    pub const ADD: FpBin = FpBin(2);
    pub const SUB: FpBin = FpBin(3);
    pub const NMUL: FpBin = FpBin(8);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FpUn(u32);

impl FpUn {
    pub const MOV: FpUn = FpUn(0);
    pub const ABS: FpUn = FpUn(1);
    pub const NEG: FpUn = FpUn(2);
    pub const SQRT: FpUn = FpUn(3);
    pub const ROUND_CURRENT: FpUn = FpUn(15);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Same {
    u: bool,
    code: u32,
    size: Option<u8>,
}

impl Same {
    pub const fn int(u: bool, code: u32) -> Same {
        Same { u, code, size: None }
    }

    const fn fixed(u: bool, size: u8, code: u32) -> Same {
        Same { u, code, size: Some(size) }
    }

    pub const ADD: Same = Same::int(false, 16);
    pub const SUB: Same = Same::int(true, 16);
    pub const TST: Same = Same::int(false, 17);
    pub const CMEQ: Same = Same::int(true, 17);
    pub const MLA: Same = Same::int(false, 18);
    pub const MLS: Same = Same::int(true, 18);
    pub const MUL: Same = Same::int(false, 19);
    pub const PMUL: Same = Same::int(true, 19);
    pub const UMAX: Same = Same::int(true, 12);
    pub const UMAXP: Same = Same::int(true, 20);
    pub const ADDP: Same = Same::int(false, 23);
    pub const AND: Same = Same::fixed(false, 0, 3);
    pub const BIC: Same = Same::fixed(false, 1, 3);
    pub const ORR: Same = Same::fixed(false, 2, 3);
    pub const ORN: Same = Same::fixed(false, 3, 3);
    pub const EOR: Same = Same::fixed(true, 0, 3);
    pub const BSL: Same = Same::fixed(true, 1, 3);
    pub const BIT: Same = Same::fixed(true, 2, 3);
    pub const BIF: Same = Same::fixed(true, 3, 3);
    pub const FADD: Same = Same::fixed(false, 0, 26);
    pub const FSUB: Same = Same::fixed(false, 2, 26);
    pub const FADDP: Same = Same::fixed(true, 0, 26);
    pub const FABD: Same = Same::fixed(true, 2, 26);
    pub const FMUL: Same = Same::fixed(true, 0, 27);
    pub const FCMEQ: Same = Same::fixed(false, 0, 28);
    pub const FCMGE: Same = Same::fixed(true, 0, 28);
    pub const FCMGT: Same = Same::fixed(true, 2, 28);
    pub const FACGE: Same = Same::fixed(true, 0, 29);
    pub const FACGT: Same = Same::fixed(true, 2, 29);
    pub const FMAX: Same = Same::fixed(false, 0, 30);
    pub const FMIN: Same = Same::fixed(false, 2, 30);
    pub const FMAXP: Same = Same::fixed(true, 0, 30);
    pub const FMINP: Same = Same::fixed(true, 2, 30);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Misc {
    u: bool,
    code: u32,
    size: Option<u8>,
}

impl Misc {
    pub const fn int(u: bool, code: u32) -> Misc {
        Misc { u, code, size: None }
    }

    const fn fixed(u: bool, size: u8, code: u32) -> Misc {
        Misc { u, code, size: Some(size) }
    }

    pub const REV64: Misc = Misc::int(false, 0);
    pub const REV32: Misc = Misc::int(true, 0);
    pub const REV16: Misc = Misc::int(false, 1);
    pub const CLS: Misc = Misc::int(false, 4);
    pub const CLZ: Misc = Misc::int(true, 4);
    pub const CNT: Misc = Misc::int(false, 5);
    pub const NOT: Misc = Misc::fixed(true, 0, 5);
    pub const SQABS: Misc = Misc::int(false, 7);
    pub const SQNEG: Misc = Misc::int(true, 7);
    pub const CMGT0: Misc = Misc::int(false, 8);
    pub const CMGE0: Misc = Misc::int(true, 8);
    pub const CMEQ0: Misc = Misc::int(false, 9);
    pub const CMLE0: Misc = Misc::int(true, 9);
    pub const CMLT0: Misc = Misc::int(false, 10);
    pub const ABS: Misc = Misc::int(false, 11);
    pub const NEG: Misc = Misc::int(true, 11);
    pub const XTN: Misc = Misc::int(false, 18);
    pub const SQXTUN: Misc = Misc::int(true, 18);
    pub const SHLL: Misc = Misc::int(true, 19);
    pub const URECPE: Misc = Misc::fixed(false, 2, 28);
    pub const URSQRTE: Misc = Misc::fixed(true, 2, 28);
    pub const FRECPE: Misc = Misc::fixed(false, 2, 29);
    pub const FRSQRTE: Misc = Misc::fixed(true, 2, 29);
    pub const FCMGT0: Misc = Misc::fixed(false, 2, 12);
    pub const FCMGE0: Misc = Misc::fixed(true, 2, 12);
    pub const FCMEQ0: Misc = Misc::fixed(false, 2, 13);
    pub const FCMLE0: Misc = Misc::fixed(true, 2, 13);
    pub const FCMLT0: Misc = Misc::fixed(false, 2, 14);
    pub const FABS: Misc = Misc::fixed(false, 2, 15);
    pub const FNEG: Misc = Misc::fixed(true, 2, 15);

    pub const fn pair_long(unsigned: bool, accumulate: bool) -> Misc {
        Misc::int(unsigned, if accumulate { 6 } else { 2 })
    }

    pub const fn narrow_sat(unsigned: bool) -> Misc {
        Misc::int(unsigned, 20)
    }

    pub const fn to_int(unsigned: bool) -> Misc {
        Misc::fixed(unsigned, 2, 27)
    }

    pub const fn from_int(unsigned: bool) -> Misc {
        Misc::fixed(unsigned, 0, 29)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Perm {
    Uzp1 = 1,
    Trn1 = 2,
    Zip1 = 3,
    Uzp2 = 5,
    Trn2 = 6,
    Zip2 = 7,
}

fn q(on: bool) -> u32 {
    (on as u32) << 30
}

fn u(on: bool) -> u32 {
    (on as u32) << 29
}

fn lanes(a: Arr) -> u32 {
    if a.size == 3 && !a.q {
        0x5000_0000
    } else {
        q(a.q)
    }
}

fn ftype(double: bool) -> u32 {
    (double as u32) << 22
}

impl Asm {
    fn vvv(&mut self, w: u32, d: Vr, n: Vr, m: Vr) {
        self.emit(w | (m.0 as u32) << 16 | (n.0 as u32) << 5 | d.0 as u32);
    }

    fn vv(&mut self, w: u32, d: Vr, n: Vr) {
        self.emit(w | (n.0 as u32) << 5 | d.0 as u32);
    }

    pub fn same(&mut self, op: Same, a: Arr, d: Vr, n: Vr, m: Vr) {
        let size = op.size.unwrap_or(a.size) as u32;
        self.vvv(0x0e20_0400 | if op.size.is_some() { q(a.q) } else { lanes(a) } | u(op.u) | size << 22 | op.code << 11, d, n, m);
    }

    pub fn misc(&mut self, op: Misc, a: Arr, d: Vr, n: Vr) {
        let size = op.size.unwrap_or(a.size) as u32;
        self.vv(0x0e20_0800 | q(a.q) | u(op.u) | size << 22 | op.code << 12, d, n);
    }

    pub fn long(&mut self, unsigned: bool, code: u32, size: u8, d: Vr, n: Vr, m: Vr) {
        self.vvv(0x0e20_0000 | u(unsigned) | (size as u32) << 22 | code << 12, d, n, m);
    }

    pub fn by_element(&mut self, unsigned: bool, code: u32, a: Arr, d: Vr, n: Vr, m: Vr) {
        assert!(matches!(a.size, 1 | 2) && (a.size == 2 || m.0 < 16));
        self.vvv(0x0f00_0000 | q(a.q) | u(unsigned) | (a.size as u32) << 22 | code << 12, d, n, m);
    }

    pub fn shift_right(&mut self, unsigned: bool, code: u32, a: Arr, d: Vr, n: Vr, amount: u8) {
        let e = 8u32 << a.size;
        assert!(amount >= 1 && amount as u32 <= e);
        self.vv(0x0f00_0400 | lanes(a) | u(unsigned) | (2 * e - amount as u32) << 16 | code << 11, d, n);
    }

    pub fn shift_left(&mut self, unsigned: bool, code: u32, a: Arr, d: Vr, n: Vr, amount: u8) {
        let e = 8u32 << a.size;
        assert!((amount as u32) < e);
        self.vv(0x0f00_0400 | lanes(a) | u(unsigned) | (e + amount as u32) << 16 | code << 11, d, n);
    }

    pub fn permute(&mut self, op: Perm, a: Arr, d: Vr, n: Vr, m: Vr) {
        assert!(a.q || a.size < 3);
        self.vvv(0x0e00_0800 | q(a.q) | (a.size as u32) << 22 | (op as u32) << 12, d, n, m);
    }

    pub fn ext(&mut self, wide: bool, d: Vr, n: Vr, m: Vr, byte: u8) {
        assert!((byte as u32) < 8 << wide as u32);
        self.vvv(0x2e00_0000 | q(wide) | (byte as u32) << 11, d, n, m);
    }

    pub fn table(&mut self, keep: bool, regs: u8, d: Vr, first: Vr, index: Vr) {
        assert!((1..=4).contains(&regs));
        self.vvv(0x0e00_0000 | (regs as u32 - 1) << 13 | (keep as u32) << 12, d, first, index);
    }

    pub fn dup_core(&mut self, a: Arr, d: Vr, s: Gp) {
        self.emit(0x0e00_0c00 | q(a.q) | 1 << (16 + a.size) | (s.0 as u32) << 5 | d.0 as u32);
    }

    pub fn dup_lane(&mut self, a: Arr, d: Vr, s: Vr, lane: u8) {
        self.vv(0x0e00_0400 | q(a.q) | ((lane as u32) << 1 | 1) << (16 + a.size), d, s);
    }

    pub fn ins_lane(&mut self, size: u8, d: Vr, to: u8, s: Vr, from: u8) {
        self.vv(0x6e00_0400 | ((to as u32) << 1 | 1) << (16 + size) | (from as u32) << (11 + size), d, s);
    }

    pub fn zero(&mut self, d: Vr) {
        self.emit(0x6f00_e400 | d.0 as u32);
    }

    pub fn fp_bin(&mut self, op: FpBin, double: bool, d: Vr, n: Vr, m: Vr) {
        self.vvv(0x1e20_0800 | ftype(double) | op.0 << 12, d, n, m);
    }

    pub fn fp_un(&mut self, op: FpUn, double: bool, d: Vr, n: Vr) {
        self.vv(0x1e20_4000 | ftype(double) | op.0 << 15, d, n);
    }

    pub fn fcvt(&mut self, to_double: bool, d: Vr, n: Vr) {
        self.vv(if to_double { 0x1e22_c000 } else { 0x1e62_4000 }, d, n);
    }

    pub fn fcmp(&mut self, signaling: bool, double: bool, n: Vr, m: Option<Vr>) {
        let zero = (m.is_none() as u32) << 3;
        self.vvv(0x1e20_2000 | ftype(double) | (signaling as u32) << 4 | zero, Vr(0), n, m.unwrap_or(Vr(0)));
    }

    pub fn single_from_int(&mut self, unsigned: bool, d: Vr, n: Vr) {
        self.vv(0x5e21_d800 | u(unsigned), d, n);
    }

    pub fn single_to_int(&mut self, unsigned: bool, d: Vr, n: Vr) {
        self.vv(0x5ea1_b800 | u(unsigned), d, n);
    }

    pub fn double_from_int(&mut self, unsigned: bool, d: Vr, s: Gp) {
        self.emit(0x1e62_0000 | (unsigned as u32) << 16 | (s.0 as u32) << 5 | d.0 as u32);
    }

    pub fn double_to_int(&mut self, unsigned: bool, d: Gp, s: Vr) {
        self.emit(0x1e78_0000 | (unsigned as u32) << 16 | (s.0 as u32) << 5 | d.0 as u32);
    }

    pub fn fmov_to_core(&mut self, w: W, d: Gp, s: Vr) {
        self.emit(if w == W::X { 0x9e66_0000 } else { 0x1e26_0000 } | (s.0 as u32) << 5 | d.0 as u32);
    }

    pub fn fmov_from_core(&mut self, w: W, d: Vr, s: Gp) {
        self.emit(if w == W::X { 0x9e67_0000 } else { 0x1e27_0000 } | (s.0 as u32) << 5 | d.0 as u32);
    }

    fn v_mem_parts(len: u32, load: bool) -> u32 {
        let scale = len.trailing_zeros();
        assert!(len.is_power_of_two() && scale <= 4);
        (scale & 3) << 30 | (scale >> 2) << 23 | (load as u32) << 22
    }

    pub fn v_mem(&mut self, len: u32, load: bool, t: Vr, n: Gp, off: u32) {
        assert!(n.0 != 31);
        let parts = Self::v_mem_parts(len, load) | (n.0 as u32) << 5 | t.0 as u32;
        if off & (len - 1) == 0 && off / len < 0x1000 {
            self.emit(0x3d00_0000 | parts | (off / len) << 10);
        } else {
            assert!(off < 256, "unencodable vector offset {off:#x}");
            self.emit(0x3c00_0000 | parts | off << 12);
        }
    }

    pub fn v_mem_idx(&mut self, len: u32, load: bool, t: Vr, n: Gp, index: Gp) {
        assert!(n.0 != 31);
        self.emit(0x3c20_4800 | Self::v_mem_parts(len, load) | (index.0 as u32) << 16 | (n.0 as u32) << 5 | t.0 as u32);
    }

    pub fn v_pair(&mut self, len: u32, load: bool, t: Vr, t2: Vr, n: Gp, off: i32) {
        assert!(matches!(len, 4 | 8 | 16) && n.0 != 31 && !(load && t == t2));
        let scale = len.trailing_zeros();
        self.emit(0x2d00_0000 | (scale - 2) << 30 | (load as u32) << 22 | Self::pair_fields(t.0, t2.0, n.0, off, scale));
    }

    pub fn structures(&mut self, load: bool, parts: u8, a: Arr, t: Vr, n: Gp) {
        assert!(n.0 != 31 && a.size < 3);
        let code = match parts {
            2 => 8,
            3 => 4,
            4 => 0,
            _ => unreachable!("no structure of {parts} parts"),
        };
        self.emit(0x0c00_0000 | q(a.q) | (load as u32) << 22 | code << 12 | (a.size as u32) << 10 | (n.0 as u32) << 5 | t.0 as u32);
    }

    pub fn ld1_dup(&mut self, a: Arr, t: Vr, n: Gp) {
        assert!(n.0 != 31);
        self.emit(0x0d40_c000 | q(a.q) | (a.size as u32) << 10 | (n.0 as u32) << 5 | t.0 as u32);
    }
}

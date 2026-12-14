mod arith;
mod convert;
pub mod estimate;

pub const IOC: u32 = 0x01;
pub const DZC: u32 = 0x02;
pub const OFC: u32 = 0x04;
pub const UFC: u32 = 0x08;
pub const IXC: u32 = 0x10;
pub const IDC: u32 = 0x80;

const POINT: u32 = 62;
const IMPLICIT: u64 = 1 << POINT;
const OVERFLOW: u64 = 1 << 63;
const QUIET: u64 = 1 << (POINT - 1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Even,
    Up,
    Down,
    Zero,
}

impl Round {
    pub fn from_fpscr(fpscr: u32) -> Round {
        match (fpscr >> 22) & 3 {
            0 => Round::Even,
            1 => Round::Up,
            2 => Round::Down,
            _ => Round::Zero,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Less,
    Equal,
    Greater,
    Unordered,
}

pub struct Fmt {
    bits: u32,
    bias: i32,
    exp_max: i32,
    frac_size: u32,
    frac_shift: u32,
}

pub const F32: Fmt = Fmt { bits: 32, bias: 127, exp_max: 255, frac_size: 23, frac_shift: POINT - 23 };
pub const F64: Fmt = Fmt { bits: 64, bias: 1023, exp_max: 2047, frac_size: 52, frac_shift: POINT - 52 };

impl Fmt {
    pub fn sign(&self) -> u64 {
        1 << (self.bits - 1)
    }

    pub fn abs_mask(&self) -> u64 {
        self.sign() - 1
    }

    fn frac_mask(&self) -> u64 {
        (1 << self.frac_size) - 1
    }

    pub fn inf(&self) -> u64 {
        (self.exp_max as u64) << self.frac_size
    }

    pub fn max_normal(&self) -> u64 {
        self.inf() - 1
    }

    pub fn exponent(&self, a: u64) -> i32 {
        ((a >> self.frac_size) & self.exp_max as u64) as i32
    }

    pub fn fraction(&self, a: u64) -> u64 {
        a & self.frac_mask()
    }

    pub fn is_nan(&self, a: u64) -> bool {
        a & self.abs_mask() > self.inf()
    }

    pub fn is_signaling(&self, a: u64) -> bool {
        self.is_nan(a) && a & (1 << (self.frac_size - 1)) == 0
    }

    pub fn is_inf(&self, a: u64) -> bool {
        a & self.abs_mask() == self.inf()
    }

    pub fn is_zero(&self, a: u64) -> bool {
        a & self.abs_mask() == 0
    }

    pub fn is_zero_or_denormal(&self, a: u64) -> bool {
        self.exponent(a) == 0
    }

    pub fn is_negative(&self, a: u64) -> bool {
        a & self.sign() != 0
    }

    pub fn default_nan(&self) -> u64 {
        self.inf() | 1 << (self.frac_size - 1)
    }

    pub fn silence(&self, a: u64) -> u64 {
        a | 1 << (self.frac_size - 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Zero,
    Normal,
    Inf,
    Quiet,
    Signaling,
}

impl Class {
    fn is_nan(self) -> bool {
        matches!(self, Class::Quiet | Class::Signaling)
    }
}

#[derive(Clone, Copy, Debug)]
struct Parts {
    frac: u64,
    exp: i32,
    class: Class,
    sign: bool,
}

impl Parts {
    fn zero(sign: bool) -> Parts {
        Parts { frac: 0, exp: 0, class: Class::Zero, sign }
    }

    fn default_nan() -> Parts {
        Parts { frac: QUIET, exp: i32::MAX, class: Class::Quiet, sign: false }
    }

    fn silenced(mut self) -> Parts {
        self.frac |= QUIET;
        self.class = Class::Quiet;
        self
    }
}

fn jam(a: u64, count: i64) -> u64 {
    if count <= 0 {
        a
    } else if count < 64 {
        a >> count | (a << (64 - count) != 0) as u64
    } else {
        (a != 0) as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fp {
    pub round: Round,
    pub flush: bool,
    pub default_nan: bool,
    pub flags: u32,
}

impl Fp {
    pub fn from_fpscr(fpscr: u32) -> Fp {
        Fp { round: Round::from_fpscr(fpscr), flush: fpscr & (1 << 24) != 0, default_nan: fpscr & (1 << 25) != 0, flags: 0 }
    }

    pub fn standard() -> Fp {
        Fp { round: Round::Even, flush: true, default_nan: true, flags: 0 }
    }

    fn unpack(&mut self, a: u64, f: &Fmt) -> Parts {
        let sign = f.is_negative(a);
        let exp = f.exponent(a);
        let frac = f.fraction(a);
        if exp == f.exp_max {
            if frac == 0 {
                Parts { frac, exp, class: Class::Inf, sign }
            } else {
                let frac = frac << f.frac_shift;
                let class = if frac & QUIET == 0 { Class::Signaling } else { Class::Quiet };
                Parts { frac, exp, class, sign }
            }
        } else if exp == 0 {
            if frac == 0 {
                Parts::zero(sign)
            } else if self.flush {
                self.flags |= IDC;
                Parts::zero(sign)
            } else {
                let shift = frac.leading_zeros() as i32 - 1;
                Parts { frac: frac << shift, exp: f.frac_shift as i32 - f.bias - shift + 1, class: Class::Normal, sign }
            }
        } else {
            Parts { frac: IMPLICIT + (frac << f.frac_shift), exp: exp - f.bias, class: Class::Normal, sign }
        }
    }

    fn pack(&mut self, p: Parts, f: &Fmt) -> u64 {
        let lsb = 1u64 << f.frac_shift;
        let half = lsb >> 1;
        let round_mask = lsb - 1;
        let even_mask = (lsb << 1) - 1;
        let mut flags = 0;
        let (exp, frac) = match p.class {
            Class::Normal => {
                let mut frac = p.frac;
                let mut exp = p.exp.saturating_add(f.bias);
                let (mut inc, overflow_norm) = match self.round {
                    Round::Even => (if frac & even_mask != half { half } else { 0 }, false),
                    Round::Zero => (0, true),
                    Round::Up => (if p.sign { 0 } else { round_mask }, p.sign),
                    Round::Down => (if p.sign { round_mask } else { 0 }, !p.sign),
                };
                if exp > 0 {
                    if frac & round_mask != 0 {
                        flags |= IXC;
                        frac += inc;
                        if frac & OVERFLOW != 0 {
                            frac >>= 1;
                            exp += 1;
                        }
                    }
                    frac >>= f.frac_shift;
                    if exp >= f.exp_max {
                        flags |= OFC | IXC;
                        if overflow_norm {
                            (f.exp_max - 1, u64::MAX)
                        } else {
                            (f.exp_max, 0)
                        }
                    } else {
                        (exp, frac)
                    }
                } else if self.flush {
                    flags |= UFC;
                    (0, 0)
                } else {
                    frac = jam(frac, 1 - exp as i64);
                    if frac & round_mask != 0 {
                        if self.round == Round::Even {
                            inc = if frac & even_mask != half { half } else { 0 };
                        }
                        flags |= IXC;
                        frac += inc;
                    }
                    let exp = (frac & IMPLICIT != 0) as i32;
                    if flags & IXC != 0 {
                        flags |= UFC;
                    }
                    (exp, frac >> f.frac_shift)
                }
            }
            Class::Zero => (0, 0),
            Class::Inf => (f.exp_max, 0),
            Class::Quiet | Class::Signaling => (f.exp_max, p.frac >> f.frac_shift),
        };
        self.flags |= flags;
        (p.sign as u64) << (f.bits - 1) | ((exp as u64) & f.exp_max as u64) << f.frac_size | (frac & f.frac_mask())
    }

    fn return_nan(&mut self, a: Parts) -> Parts {
        let a = if a.class == Class::Signaling {
            self.flags |= IOC;
            a.silenced()
        } else {
            a
        };
        if self.default_nan {
            Parts::default_nan()
        } else {
            a
        }
    }

    fn pick_nan(&mut self, a: Parts, b: Parts) -> Parts {
        if a.class == Class::Signaling || b.class == Class::Signaling {
            self.flags |= IOC;
        }
        if self.default_nan {
            return Parts::default_nan();
        }
        let pick_b = if a.class == Class::Signaling {
            false
        } else if b.class == Class::Signaling {
            true
        } else {
            a.class != Class::Quiet
        };
        let p = if pick_b { b } else { a };
        if p.class == Class::Signaling {
            p.silenced()
        } else {
            p
        }
    }

    pub fn squash(&mut self, a: u64, f: &Fmt) -> u64 {
        if self.flush && f.exponent(a) == 0 && f.fraction(a) != 0 {
            self.flags |= IDC;
            a & f.sign()
        } else {
            a
        }
    }

    pub fn round_to_inf(&self, sign: bool) -> bool {
        match self.round {
            Round::Even => true,
            Round::Up => !sign,
            Round::Down => sign,
            Round::Zero => false,
        }
    }
}

#[cfg(test)]
mod tests;

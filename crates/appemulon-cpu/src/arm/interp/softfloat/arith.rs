use super::{jam, Class, Fmt, Fp, Parts, Relation, Round, DZC, IMPLICIT, IOC, IXC, OVERFLOW, POINT};

impl Fp {
    fn addsub_parts(&mut self, mut a: Parts, mut b: Parts, subtract: bool) -> Parts {
        let a_sign = a.sign;
        let b_sign = b.sign ^ subtract;
        if a_sign != b_sign {
            if a.class == Class::Normal && b.class == Class::Normal {
                let mut sign = a_sign;
                if a.exp > b.exp || (a.exp == b.exp && a.frac >= b.frac) {
                    b.frac = jam(b.frac, (a.exp - b.exp) as i64);
                    a.frac -= b.frac;
                } else {
                    a.frac = b.frac - jam(a.frac, (b.exp - a.exp) as i64);
                    a.exp = b.exp;
                    sign = !sign;
                }
                if a.frac == 0 {
                    return Parts::zero(self.round == Round::Down);
                }
                let shift = a.frac.leading_zeros() as i32 - 1;
                a.frac <<= shift;
                a.exp -= shift;
                a.sign = sign;
                return a;
            }
            if a.class.is_nan() || b.class.is_nan() {
                return self.pick_nan(a, b);
            }
            if a.class == Class::Inf {
                if b.class == Class::Inf {
                    self.flags |= IOC;
                    return Parts::default_nan();
                }
                return a;
            }
            if a.class == Class::Zero && b.class == Class::Zero {
                return Parts::zero(self.round == Round::Down);
            }
            if a.class == Class::Zero || b.class == Class::Inf {
                b.sign = !a_sign;
                return b;
            }
            a
        } else {
            if a.class == Class::Normal && b.class == Class::Normal {
                if a.exp > b.exp {
                    b.frac = jam(b.frac, (a.exp - b.exp) as i64);
                } else if a.exp < b.exp {
                    a.frac = jam(a.frac, (b.exp - a.exp) as i64);
                    a.exp = b.exp;
                }
                a.frac += b.frac;
                if a.frac & OVERFLOW != 0 {
                    a.frac = jam(a.frac, 1);
                    a.exp += 1;
                }
                return a;
            }
            if a.class.is_nan() || b.class.is_nan() {
                return self.pick_nan(a, b);
            }
            if a.class == Class::Inf || b.class == Class::Zero {
                return a;
            }
            b.sign = b_sign;
            b
        }
    }

    fn mul_parts(&mut self, mut a: Parts, mut b: Parts) -> Parts {
        let sign = a.sign ^ b.sign;
        if a.class == Class::Normal && b.class == Class::Normal {
            let p = a.frac as u128 * b.frac as u128;
            let mut lo = (p >> POINT) as u64 | (p & ((1u128 << POINT) - 1) != 0) as u64;
            let mut exp = a.exp + b.exp;
            if lo & OVERFLOW != 0 {
                lo = jam(lo, 1);
                exp += 1;
            }
            return Parts { frac: lo, exp, class: Class::Normal, sign };
        }
        if a.class.is_nan() || b.class.is_nan() {
            return self.pick_nan(a, b);
        }
        if (a.class == Class::Inf && b.class == Class::Zero) || (a.class == Class::Zero && b.class == Class::Inf) {
            self.flags |= IOC;
            return Parts::default_nan();
        }
        if a.class == Class::Inf || a.class == Class::Zero {
            a.sign = sign;
            return a;
        }
        b.sign = sign;
        b
    }

    fn div_parts(&mut self, mut a: Parts, b: Parts) -> Parts {
        let sign = a.sign ^ b.sign;
        if a.class == Class::Normal && b.class == Class::Normal {
            let mut exp = a.exp - b.exp;
            let n = if a.frac < b.frac {
                exp -= 1;
                (a.frac as u128) << (POINT + 2)
            } else {
                (a.frac as u128) << (POINT + 1)
            };
            let d = (b.frac as u128) << 1;
            let q = (n / d) as u64;
            let r = n % d;
            return Parts { frac: q | (r != 0) as u64, exp, class: Class::Normal, sign };
        }
        if a.class.is_nan() || b.class.is_nan() {
            return self.pick_nan(a, b);
        }
        if a.class == b.class && (a.class == Class::Inf || a.class == Class::Zero) {
            self.flags |= IOC;
            return Parts::default_nan();
        }
        if a.class == Class::Inf || a.class == Class::Zero {
            a.sign = sign;
            return a;
        }
        if b.class == Class::Zero {
            self.flags |= DZC;
            return Parts { frac: a.frac, exp: a.exp, class: Class::Inf, sign };
        }
        Parts { frac: a.frac, exp: a.exp, class: Class::Zero, sign }
    }

    fn sqrt_parts(&mut self, mut a: Parts, f: &Fmt) -> Parts {
        if a.class.is_nan() {
            return self.return_nan(a);
        }
        if a.class == Class::Zero {
            return a;
        }
        if a.sign {
            self.flags |= IOC;
            return Parts::default_nan();
        }
        if a.class == Class::Inf {
            return a;
        }
        let mut a_frac = a.frac;
        if a.exp & 1 == 0 {
            a_frac >>= 1;
        }
        a.exp >>= 1;
        let mut r_frac = 0u64;
        let mut s_frac = 0u64;
        let last_bit = (f.frac_shift as i32 - 4).max(0);
        let mut bit = POINT as i32 - 1;
        loop {
            let q = 1u64 << bit;
            let t_frac = s_frac + q;
            if t_frac <= a_frac {
                s_frac = t_frac + q;
                a_frac -= t_frac;
                r_frac += q;
            }
            a_frac <<= 1;
            bit -= 1;
            if bit < last_bit {
                break;
            }
        }
        a.frac = (r_frac << 1) + (a_frac != 0) as u64;
        a
    }

    fn minmax_parts(&mut self, a: Parts, b: Parts, min: bool) -> Parts {
        if a.class.is_nan() || b.class.is_nan() {
            return self.pick_nan(a, b);
        }
        let key = |p: &Parts| match p.class {
            Class::Normal => p.exp,
            Class::Inf => i32::MAX,
            _ => i32::MIN,
        };
        let (a_exp, b_exp) = (key(&a), key(&b));
        if a.sign == b.sign {
            let a_less = if a_exp == b_exp { a.frac < b.frac } else { a_exp < b_exp };
            if a.sign ^ a_less ^ min {
                b
            } else {
                a
            }
        } else if a.sign ^ min {
            b
        } else {
            a
        }
    }

    fn compare_parts(&mut self, a: Parts, b: Parts, quiet: bool) -> Relation {
        if a.class.is_nan() || b.class.is_nan() {
            if !quiet || a.class == Class::Signaling || b.class == Class::Signaling {
                self.flags |= IOC;
            }
            return Relation::Unordered;
        }
        let order = |a_less: bool| if a_less { Relation::Less } else { Relation::Greater };
        if a.class == Class::Zero {
            if b.class == Class::Zero {
                return Relation::Equal;
            }
            return order(!b.sign);
        }
        if b.class == Class::Zero {
            return order(a.sign);
        }
        if a.class == Class::Inf {
            if b.class == Class::Inf && a.sign == b.sign {
                return Relation::Equal;
            }
            return order(a.sign);
        }
        if b.class == Class::Inf {
            return order(!b.sign);
        }
        if a.sign != b.sign {
            return order(a.sign);
        }
        if a.exp == b.exp {
            if a.frac == b.frac {
                return Relation::Equal;
            }
            return order((a.frac > b.frac) == a.sign);
        }
        order((a.exp > b.exp) == a.sign)
    }

    fn host_inexact(&mut self, p: &Parts, f: &Fmt) {
        if !self.flush || self.round != Round::Even || p.class != Class::Normal {
            return;
        }
        let e = p.exp.saturating_add(f.bias);
        if e > 1 {
            return;
        }
        let lsb = 1u64 << f.frac_shift;
        let half = lsb >> 1;
        let frac = if e < 1 { jam(p.frac, 1 - e as i64) } else { p.frac };
        if frac & (lsb - 1) == 0 {
            return;
        }
        let inc = if frac & ((lsb << 1) - 1) != half { half } else { 0 };
        let rounded = (frac + inc) >> f.frac_shift;
        let min = IMPLICIT >> f.frac_shift;
        if rounded == min || (f.bits == 64 && rounded < min) {
            self.flags |= IXC;
        }
    }

    pub fn add(&mut self, a: u64, b: u64, f: &Fmt) -> u64 {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        let r = self.addsub_parts(pa, pb, false);
        self.pack(r, f)
    }

    pub fn sub(&mut self, a: u64, b: u64, f: &Fmt) -> u64 {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        let r = self.addsub_parts(pa, pb, true);
        self.pack(r, f)
    }

    pub fn mul(&mut self, a: u64, b: u64, f: &Fmt) -> u64 {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        let r = self.mul_parts(pa, pb);
        self.host_inexact(&r, f);
        self.pack(r, f)
    }

    pub fn div(&mut self, a: u64, b: u64, f: &Fmt) -> u64 {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        let r = self.div_parts(pa, pb);
        self.host_inexact(&r, f);
        self.pack(r, f)
    }

    pub fn sqrt(&mut self, a: u64, f: &Fmt) -> u64 {
        let pa = self.unpack(a, f);
        let r = self.sqrt_parts(pa, f);
        self.pack(r, f)
    }

    pub fn min(&mut self, a: u64, b: u64, f: &Fmt) -> u64 {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        let r = self.minmax_parts(pa, pb, true);
        self.pack(r, f)
    }

    pub fn max(&mut self, a: u64, b: u64, f: &Fmt) -> u64 {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        let r = self.minmax_parts(pa, pb, false);
        self.pack(r, f)
    }

    pub fn compare(&mut self, a: u64, b: u64, f: &Fmt, quiet: bool) -> Relation {
        let (pa, pb) = (self.unpack(a, f), self.unpack(b, f));
        self.compare_parts(pa, pb, quiet)
    }
}


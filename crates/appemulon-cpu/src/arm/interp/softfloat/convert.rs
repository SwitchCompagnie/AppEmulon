use super::{jam, Class, Fmt, Fp, Parts, Round, IMPLICIT, IOC, IXC, OVERFLOW, POINT};

const SCALE_LIMIT: i32 = 0x10000;

impl Fp {
    fn round_to_int(&mut self, mut a: Parts, round: Round, scale: i32) -> Parts {
        match a.class {
            Class::Quiet | Class::Signaling => return self.return_nan(a),
            Class::Zero | Class::Inf => return a,
            Class::Normal => {}
        }
        a.exp += scale.clamp(-SCALE_LIMIT, SCALE_LIMIT);
        if a.exp >= POINT as i32 {
            return a;
        }
        if a.exp < 0 {
            self.flags |= IXC;
            let one = match round {
                Round::Even => a.exp == -1 && a.frac > IMPLICIT,
                Round::Zero => false,
                Round::Up => !a.sign,
                Round::Down => a.sign,
            };
            if one {
                a.frac = IMPLICIT;
                a.exp = 0;
            } else {
                a.class = Class::Zero;
            }
            return a;
        }
        let lsb = IMPLICIT >> a.exp;
        let half = lsb >> 1;
        let even_mask = (lsb - 1) | lsb;
        let round_mask = even_mask >> 1;
        let inc = match round {
            Round::Even => {
                if a.frac & even_mask != half {
                    half
                } else {
                    0
                }
            }
            Round::Zero => 0,
            Round::Up => {
                if a.sign {
                    0
                } else {
                    round_mask
                }
            }
            Round::Down => {
                if a.sign {
                    round_mask
                } else {
                    0
                }
            }
        };
        if a.frac & round_mask != 0 {
            self.flags |= IXC;
            a.frac += inc;
            a.frac &= !round_mask;
            if a.frac & OVERFLOW != 0 {
                a.frac >>= 1;
                a.exp += 1;
            }
        }
        a
    }

    fn magnitude(p: &Parts) -> Option<u64> {
        if p.exp < POINT as i32 {
            Some(p.frac >> (POINT as i32 - p.exp))
        } else if p.exp - (POINT as i32) < 2 {
            Some(p.frac << (p.exp - POINT as i32))
        } else {
            None
        }
    }

    pub fn float_to_int(&mut self, a: u64, f: &Fmt, round: Round, scale: i32, min: i64, max: i64) -> i64 {
        let pa = self.unpack(a, f);
        let orig = self.flags;
        let p = self.round_to_int(pa, round, scale);
        match p.class {
            Class::Quiet | Class::Signaling => {
                self.flags = orig | IOC;
                max
            }
            Class::Inf => {
                self.flags = orig | IOC;
                if p.sign {
                    min
                } else {
                    max
                }
            }
            Class::Zero => 0,
            Class::Normal => {
                let r = Self::magnitude(&p).unwrap_or(u64::MAX);
                if p.sign {
                    if r <= (min as u64).wrapping_neg() {
                        r.wrapping_neg() as i64
                    } else {
                        self.flags = orig | IOC;
                        min
                    }
                } else if r <= max as u64 {
                    r as i64
                } else {
                    self.flags = orig | IOC;
                    max
                }
            }
        }
    }

    pub fn float_to_uint(&mut self, a: u64, f: &Fmt, round: Round, scale: i32, max: u64) -> u64 {
        let pa = self.unpack(a, f);
        let orig = self.flags;
        let p = self.round_to_int(pa, round, scale);
        match p.class {
            Class::Quiet | Class::Signaling => {
                self.flags = orig | IOC;
                max
            }
            Class::Inf => {
                self.flags = orig | IOC;
                if p.sign {
                    0
                } else {
                    max
                }
            }
            Class::Zero => 0,
            Class::Normal => {
                if p.sign {
                    self.flags = orig | IOC;
                    return 0;
                }
                match Self::magnitude(&p) {
                    Some(r) if r <= max => r,
                    _ => {
                        self.flags = orig | IOC;
                        max
                    }
                }
            }
        }
    }

    pub fn int_to_float(&mut self, a: i64, scale: i32, f: &Fmt) -> u64 {
        let p = if a == 0 {
            Parts::zero(false)
        } else {
            let mag = a.unsigned_abs();
            let shift = mag.leading_zeros() as i32 - 1;
            let scale = scale.clamp(-SCALE_LIMIT, SCALE_LIMIT);
            let frac = if shift < 0 { IMPLICIT } else { mag << shift };
            Parts { frac, exp: POINT as i32 - shift + scale, class: Class::Normal, sign: a < 0 }
        };
        self.pack(p, f)
    }

    pub fn uint_to_float(&mut self, a: u64, scale: i32, f: &Fmt) -> u64 {
        let p = if a == 0 {
            Parts::zero(false)
        } else {
            let scale = scale.clamp(-SCALE_LIMIT, SCALE_LIMIT);
            if (a as i64) < 0 {
                Parts { frac: jam(a, 1), exp: POINT as i32 + 1 + scale, class: Class::Normal, sign: false }
            } else {
                let shift = a.leading_zeros() as i32 - 1;
                Parts { frac: a << shift, exp: POINT as i32 - shift + scale, class: Class::Normal, sign: false }
            }
        };
        self.pack(p, f)
    }

    pub fn convert(&mut self, a: u64, from: &Fmt, to: &Fmt) -> u64 {
        let mut p = self.unpack(a, from);
        if p.class.is_nan() {
            if p.class == Class::Signaling {
                self.flags |= IOC;
                p = p.silenced();
            }
            if self.default_nan {
                p = Parts::default_nan();
            }
        }
        self.pack(p, to)
    }
}

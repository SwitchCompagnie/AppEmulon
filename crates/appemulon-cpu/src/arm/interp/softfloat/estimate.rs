use super::{Fp, DZC, F32, IDC, IOC, IXC, OFC, UFC};

const TWO: u64 = 0x4000_0000;
const THREE: u64 = 0x4040_0000;
const ONE_POINT_FIVE: u64 = 0x3fc0_0000;

fn recip_estimate(input: u32) -> u32 {
    let a = input * 2 + 1;
    let b = (1 << 19) / a;
    (b + 1) >> 1
}

fn recip_sqrt_estimate_core(a: u32) -> u32 {
    let a = if a < 256 { a * 2 + 1 } else { ((a >> 1) << 1) * 2 + 2 };
    let mut b: u64 = 512;
    while (a as u64) * (b + 1) * (b + 1) < (1 << 28) {
        b += 1;
    }
    b.div_ceil(2) as u32
}

impl Fp {
    fn nan_result(&mut self, a: u64) -> u64 {
        let mut nan = a;
        if F32.is_signaling(a) {
            self.flags |= IOC;
            nan = F32.silence(a);
        }
        if self.default_nan {
            F32.default_nan()
        } else {
            nan
        }
    }

    pub fn recpe(&mut self, input: u32) -> u32 {
        let f = self.squash(input as u64, &F32);
        let sign = F32.is_negative(f);
        let sign_bits = f & F32.sign();
        if F32.is_nan(f) {
            return self.nan_result(f) as u32;
        }
        if F32.is_inf(f) {
            return sign_bits as u32;
        }
        if F32.is_zero(f) {
            self.flags |= DZC;
            return (sign_bits | F32.inf()) as u32;
        }
        let mut exp = F32.exponent(f);
        if f & F32.abs_mask() < 1 << 21 {
            self.flags |= OFC | IXC;
            return (sign_bits | if self.round_to_inf(sign) { F32.inf() } else { F32.max_normal() }) as u32;
        }
        if exp >= 253 && self.flush {
            self.flags |= UFC;
            return sign_bits as u32;
        }
        let mut frac = F32.fraction(f) << 29;
        if exp == 0 {
            if (frac >> 51) & 1 == 0 {
                exp = -1;
                frac <<= 2;
            } else {
                frac <<= 1;
            }
        }
        let scaled = 0x100 | ((frac >> 44) & 0xff) as u32;
        let estimate = recip_estimate(scaled);
        let mut result_exp = 253 - exp;
        let mut result_frac = ((estimate & 0xff) as u64) << 44;
        if result_exp == 0 {
            result_frac = (result_frac >> 1) | 1 << 51;
        } else if result_exp == -1 {
            result_frac = (result_frac >> 2) & !(3 << 50) | 1 << 50;
            result_exp = 0;
        }
        (sign_bits as u32) | ((result_exp as u32) & 0xff) << 23 | ((result_frac >> 29) as u32 & 0x7f_ffff)
    }

    pub fn rsqrte(&mut self, input: u32) -> u32 {
        let f = self.squash(input as u64, &F32);
        if F32.is_nan(f) {
            return self.nan_result(f) as u32;
        }
        if F32.is_zero(f) {
            self.flags |= DZC;
            return ((f & F32.sign()) | F32.inf()) as u32;
        }
        if F32.is_negative(f) {
            self.flags |= IOC;
            return F32.default_nan() as u32;
        }
        if F32.is_inf(f) {
            return 0;
        }
        let mut exp = F32.exponent(f);
        let mut frac = F32.fraction(f) << 29;
        if exp == 0 {
            while (frac >> 51) & 1 == 0 {
                frac <<= 1;
                exp -= 1;
            }
            frac = (frac & ((1 << 51) - 1)) << 1;
        }
        let scaled = if exp & 1 != 0 { 0x80 | ((frac >> 45) & 0x7f) as u32 } else { 0x100 | ((frac >> 44) & 0xff) as u32 };
        let estimate = recip_sqrt_estimate_core(scaled);
        let result_exp = (380 - exp) / 2;
        ((result_exp as u32) & 0xff) << 23 | (estimate & 0xff) << 15
    }

    pub fn recps(&mut self, a: u32, b: u32) -> u32 {
        let (a, b) = (a as u64, b as u64);
        if (F32.is_inf(a) && F32.is_zero_or_denormal(b)) || (F32.is_inf(b) && F32.is_zero_or_denormal(a)) {
            if !(F32.is_zero(a) || F32.is_zero(b)) {
                self.flags |= IDC;
            }
            return TWO as u32;
        }
        let p = self.mul(a, b, &F32);
        self.sub(TWO, p, &F32) as u32
    }

    pub fn rsqrts(&mut self, a: u32, b: u32) -> u32 {
        let (a, b) = (a as u64, b as u64);
        if (F32.is_inf(a) && F32.is_zero_or_denormal(b)) || (F32.is_inf(b) && F32.is_zero_or_denormal(a)) {
            if !(F32.is_zero(a) || F32.is_zero(b)) {
                self.flags |= IDC;
            }
            return ONE_POINT_FIVE as u32;
        }
        let p = self.mul(a, b, &F32);
        let d = self.sub(THREE, p, &F32);
        self.div(d, TWO, &F32) as u32
    }
}

pub fn recpe_u32(a: u32) -> u32 {
    if a & 0x8000_0000 == 0 {
        return 0xffff_ffff;
    }
    recip_estimate((a >> 23) & 0x1ff) << 23
}

pub fn rsqrte_u32(a: u32) -> u32 {
    if a & 0xc000_0000 == 0 {
        return 0xffff_ffff;
    }
    recip_sqrt_estimate_core((a >> 23) & 0x1ff) << 23
}

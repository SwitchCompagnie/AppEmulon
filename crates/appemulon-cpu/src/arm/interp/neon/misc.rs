use super::lanes::*;
use super::{all, eq, le, lt, SIGN};
use crate::arm::interp::softfloat::estimate::{recpe_u32, rsqrte_u32};
use crate::arm::interp::softfloat::{Fp, Round, F32};
use crate::arm::interp::vfp::to_int;
use crate::arm::interp::Interp;
use crate::arm::ir::neon::MiscOp;

fn reverse(v: &Vec2, size: u8, group: u8, q: bool) -> Vec2 {
    let per = 1usize << (group - size);
    let mut r = [0; 2];
    for i in 0..count(size, q) {
        let base = i - i % per;
        put(&mut r, size, i, get(v, size, base + per - 1 - i % per));
    }
    r
}

fn elementwise(fp: &mut Fp, op: MiscOp, size: u8, x: u64, qc: &mut bool) -> u64 {
    let v = sext(x, size) as i128;
    let ones = mask(size);
    let flag = |c: bool| if c { ones } else { 0 };
    match op {
        MiscOp::Cls => cls(x, size),
        MiscOp::Clz => clz(x, size),
        MiscOp::Cnt => x.count_ones() as u64,
        MiscOp::Mvn => !x & ones,
        MiscOp::Qabs => sat(v.abs(), size, false, qc),
        MiscOp::Qneg => sat(-v, size, false, qc),
        MiscOp::Cgt0 => flag(v > 0),
        MiscOp::Cge0 => flag(v >= 0),
        MiscOp::Ceq0 => flag(v == 0),
        MiscOp::Cle0 => flag(v <= 0),
        MiscOp::Clt0 => flag(v < 0),
        MiscOp::Abs => trunc(v.abs(), size),
        MiscOp::Neg => trunc(-v, size),
        MiscOp::Cgt0f => all(lt(fp, 0, x)),
        MiscOp::Cge0f => all(le(fp, 0, x)),
        MiscOp::Ceq0f => all(eq(fp, x, 0)),
        MiscOp::Cle0f => all(le(fp, x, 0)),
        MiscOp::Clt0f => all(lt(fp, x, 0)),
        MiscOp::Absf => x & !SIGN,
        MiscOp::Negf => x ^ SIGN,
        MiscOp::Recpe => recpe_u32(x as u32) as u64,
        MiscOp::Rsqrte => rsqrte_u32(x as u32) as u64,
        MiscOp::Recpef => fp.recpe(x as u32) as u64,
        MiscOp::Rsqrtef => fp.rsqrte(x as u32) as u64,
        MiscOp::FromSigned => fp.int_to_float(x as u32 as i32 as i64, 0, &F32),
        MiscOp::FromUnsigned => fp.uint_to_float(x, 0, &F32),
        MiscOp::ToSigned => to_int(fp, x, &F32, Round::Zero, 0, true, 32),
        _ => to_int(fp, x, &F32, Round::Zero, 0, false, 32),
    }
}

impl Interp {
    fn set_word(&mut self, r: u8, i: usize, w: u32) {
        let d = &mut self.st.d[r as usize + i / 2];
        let shift = (i % 2) * 32;
        *d = (*d & !(0xffff_ffffu64 << shift)) | (w as u64) << shift;
    }

    fn word(&self, r: u8, i: usize) -> u32 {
        (self.st.d[r as usize + i / 2] >> ((i % 2) * 32)) as u32
    }

    fn pair_write(&mut self, q: bool, vd: u8, vm: u8, d: Vec2, m: Vec2) {
        self.set_vec(vm, q, m);
        self.set_vec(vd, q, d);
    }

    pub(super) fn neon_misc(&mut self, op: MiscOp, size: u8, q: bool, (vd, vm): (u8, u8), fp: &mut Fp, qc: &mut bool) {
        let m = self.vec(vm, q);
        let c = count(size, q);
        match op {
            MiscOp::Rev64 => self.set_vec(vd, q, reverse(&m, size, 3, q)),
            MiscOp::Rev32 => self.set_vec(vd, q, reverse(&m, size, 2, q)),
            MiscOp::Rev16 => self.set_vec(vd, q, reverse(&m, size, 1, q)),
            MiscOp::PaddlS | MiscOp::PaddlU | MiscOp::PadalS | MiscOp::PadalU => {
                let unsigned = matches!(op, MiscOp::PaddlU | MiscOp::PadalU);
                let acc = matches!(op, MiscOp::PadalS | MiscOp::PadalU);
                let d = self.vec(vd, q);
                let ws = size + 1;
                let mut r = [0; 2];
                for i in 0..c / 2 {
                    let s = value(get(&m, size, 2 * i), size, unsigned) + value(get(&m, size, 2 * i + 1), size, unsigned);
                    let base = if acc { get(&d, ws, i) as i128 } else { 0 };
                    put(&mut r, ws, i, trunc(base + s, ws));
                }
                self.set_vec(vd, q, r);
            }
            MiscOp::Swp => {
                let d = self.vec(vd, q);
                self.pair_write(q, vd, vm, m, d);
            }
            MiscOp::Trn if size == 2 => {
                for n in (0..if q { 4 } else { 2 }).step_by(2) {
                    let a = self.word(vm, n);
                    let b = self.word(vd, n + 1);
                    self.set_word(vm, n, b);
                    self.set_word(vd, n + 1, a);
                }
            }
            MiscOp::Trn => {
                let d = self.vec(vd, q);
                let (mut nd, mut nm) = (d, m);
                for i in (0..c).step_by(2) {
                    put(&mut nd, size, i + 1, get(&m, size, i));
                    put(&mut nm, size, i, get(&d, size, i + 1));
                }
                self.pair_write(q, vd, vm, nd, nm);
            }
            MiscOp::Uzp | MiscOp::Zip => {
                let d = self.vec(vd, q);
                let at = |i: usize| if i < c { get(&d, size, i) } else { get(&m, size, i - c) };
                let (mut nd, mut nm) = ([0; 2], [0; 2]);
                for i in 0..2 * c {
                    let v = if op == MiscOp::Uzp {
                        let j = if i < c { 2 * i } else { 2 * (i - c) + 1 };
                        at(j)
                    } else if i % 2 == 0 {
                        at(i / 2)
                    } else {
                        at(c + i / 2)
                    };
                    if i < c {
                        put(&mut nd, size, i, v);
                    } else {
                        put(&mut nm, size, i - c, v);
                    }
                }
                self.pair_write(q, vd, vm, nd, nm);
            }
            _ => {
                let mut r = [0; 2];
                for i in 0..c {
                    put(&mut r, size, i, elementwise(fp, op, size, get(&m, size, i), qc));
                }
                self.set_vec(vd, q, r);
            }
        }
    }
}

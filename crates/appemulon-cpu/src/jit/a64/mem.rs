use super::asm::*;
use super::cold::Cold;
use super::{guest, Emitter, ADDR, CTX, READ, STATE, TEMP, WORK, WORK2, WRITE};
use crate::jit::ir::{Item, Size, Uop, V};
use crate::jit::layout::*;

const HOST: Gp = WORK;
const LOG: Gp = TEMP[2];
const ENTRY: Gp = TEMP[3];

#[derive(Clone, Copy)]
pub(super) enum Place {
    Indexed(Gp),
    Direct,
}

#[derive(Clone, Copy)]
struct Run {
    len: u32,
    first: Vr,
    second: Option<Vr>,
}

fn width(s: Size) -> Width {
    match s {
        Size::B => Width::B,
        Size::H => Width::H,
        Size::W => Width::W,
    }
}

fn state_at(f: u16) -> u32 {
    OFF_D as u32 + f as u32
}

impl Emitter<'_> {
    fn address(&mut self, a: V, off: i32) -> Gp {
        if let V::I(x) = a {
            self.a.mov_i(ADDR, x.wrapping_add(off as u32));
            return ADDR;
        }
        let base = self.reg(a, ADDR);
        if off == 0 {
            return base;
        }
        let field = imm::add_sub(off.unsigned_abs()).expect("an encodable displacement");
        self.a.add_sub_i(if off < 0 { Sum::Sub } else { Sum::Add }, W::W, ADDR, base, field);
        ADDR
    }

    pub(super) fn translate(&mut self, at: Gp, write: bool, len: u32) -> Place {
        let slow = self.slow();
        self.a.shift_i(Shift::Lsr, W::W, HOST, at, 12);
        self.a.ldr_table(HOST, if write { WRITE } else { READ }, HOST);
        self.a.cb(false, W::X, HOST, slow);
        match len {
            1 => {}
            2 | 4 => {
                let (split, back) = (self.a.label(), self.a.label());
                if len == 2 {
                    self.a.tb(true, at, 0, split);
                } else {
                    self.a.and_i(W::W, WORK2, at, 3);
                    self.a.cb(true, W::W, WORK2, split);
                }
                self.a.bind(back);
                self.cold.push(Cold::Split { at: split, addr: at, len, back, slow });
            }
            _ => {
                self.a.add_i(W::W, WORK2, at, len - 1);
                self.a.eor(W::W, WORK2, WORK2, at);
                self.a.tb(true, WORK2, 12, slow);
            }
        }
        if write && self.env.log_stores {
            self.log(at, len);
            return Place::Direct;
        }
        Place::Indexed(at)
    }

    fn log(&mut self, at: Gp, len: u32) {
        self.a.add(W::X, HOST, HOST, at);
        self.a.ldr(Width::X, LOG, CTX, CTX_LOG as u32);
        let (mut off, mut entries) = (0, 0);
        while off < len {
            let (piece, w) = match len - off {
                8.. => (8, Width::X),
                4.. => (4, Width::W),
                2.. => (2, Width::H),
                _ => (1, Width::B),
            };
            self.a.add_i(W::W, ENTRY, at, off);
            self.a.movk(W::X, ENTRY, 2, piece);
            self.a.ldr(w, WORK2, HOST, off);
            self.a.str(Width::X, ENTRY, LOG, 16 * entries);
            self.a.str(Width::X, WORK2, LOG, 16 * entries + 8);
            off += piece;
            entries += 1;
        }
        self.a.add_i(W::X, LOG, LOG, 16 * entries);
        self.a.str(Width::X, LOG, CTX, CTX_LOG as u32);
    }

    pub(super) fn point(&mut self, p: Place) {
        if let Place::Indexed(at) = p {
            self.a.add(W::X, HOST, HOST, at);
        }
    }

    pub(super) fn core(&mut self, p: Place, w: Width, load: bool, signed: bool, t: Gp) {
        match p {
            Place::Indexed(at) => self.a.mem_idx(w, load, signed, t, HOST, at),
            Place::Direct => self.a.mem(w, load, signed, t, HOST, 0),
        }
    }

    pub(super) fn vector_core(&mut self, p: Place, len: u32, load: bool, t: Vr) {
        match p {
            Place::Indexed(at) => self.a.v_mem_idx(len, load, t, HOST, at),
            Place::Direct => self.a.v_mem(len, load, t, HOST, 0),
        }
    }

    pub(super) fn memory(&mut self, u: &Uop) {
        match *u {
            Uop::Load { size, signed, d, a, off } => {
                let at = self.address(a, off);
                let w = width(size);
                let p = self.translate(at, false, 1 << w as u32);
                let d = self.dst(d);
                self.core(p, w, true, signed && size != Size::W, d);
            }
            Uop::Store { size, s, a, off } => {
                let at = self.address(a, off);
                let w = width(size);
                let p = self.translate(at, true, 1 << w as u32);
                let s = self.reg(s, WORK2);
                self.core(p, w, false, false, s);
            }
            Uop::Load64 { lo, hi, a, off } => {
                let at = self.address(a, off);
                let p = self.translate(at, false, 8);
                self.point(p);
                let (lo, hi) = (self.dst(lo), self.dst(hi));
                self.a.pair(W::W, true, lo, hi, HOST, 0);
            }
            Uop::Store64 { lo, hi, a, off } => {
                let at = self.address(a, off);
                let p = self.translate(at, true, 8);
                self.point(p);
                let (lo, hi) = (self.reg(lo, WORK2), self.reg(hi, ADDR));
                self.a.pair(W::W, false, lo, hi, HOST, 0);
            }
            Uop::LoadF { double, f, a, off } => {
                let len = if double { 8 } else { 4 };
                let at = self.address(a, off);
                let p = self.translate(at, false, len);
                let t = self.now.cache.fresh();
                self.vector_core(p, len, true, t);
                self.fput(f, len as u16, t);
            }
            Uop::StoreF { double, f, a, off } => {
                let len = if double { 8 } else { 4 };
                let at = self.address(a, off);
                let p = self.translate(at, true, len);
                let t = self.fget(f, len as u16);
                self.vector_core(p, len, false, t);
            }
            Uop::Multi { load, a, off, n, items } => {
                let items = &items[..n as usize];
                let total: u32 = items.iter().map(|i| i.bytes()).sum();
                let at = self.address(a, off);
                let p = self.translate(at, !load, total);
                self.point(p);
                match items[0] {
                    Item::S(f) | Item::Dd(f) => self.floats(load, f, total),
                    _ => self.cores(load, items),
                }
            }
            _ => unreachable!("not a memory uop: {u:?}"),
        }
    }

    fn item(&mut self, it: Item, scratch: Gp) -> Gp {
        match it {
            Item::G(r) => guest(r),
            Item::T(t) => TEMP[t as usize],
            Item::I(x) => self.reg(V::I(x), scratch),
            _ => unreachable!("not a core register"),
        }
    }

    fn cores(&mut self, load: bool, items: &[Item]) {
        for (k, two) in items.chunks(2).enumerate() {
            let off = 8 * k as u32;
            let first = self.item(two[0], WORK2);
            match two.get(1) {
                Some(&second) => {
                    let second = self.item(second, ADDR);
                    self.a.pair(W::W, load, first, second, HOST, off as i32);
                }
                None => self.a.mem(Width::W, load, false, first, HOST, off),
            }
        }
    }

    fn runs(&mut self, load: bool, f: u16, total: u32) -> Vec<(u16, Run)> {
        let end = f + total as u16;
        let mut pieces: Vec<(u16, u32)> = Vec::new();
        let mut at = f;
        while at < end {
            let left = end - at;
            let len = if at.is_multiple_of(16) && left >= 16 {
                16
            } else if at.is_multiple_of(8) && left >= 8 {
                8
            } else {
                4
            };
            pieces.push((at, len as u32));
            at += len;
        }
        let mut out = Vec::new();
        let mut k = 0;
        while k < pieces.len() {
            let (at, len) = pieces[k];
            let paired = pieces.get(k + 1).is_some_and(|p| p.1 == len);
            let mut take = |off: u16| if load { self.now.cache.fresh() } else { self.fget(off, len as u16) };
            let first = take(at);
            let second = paired.then(|| take(at + len as u16));
            out.push((at, Run { len, first, second }));
            k += 1 + paired as usize;
        }
        out
    }

    fn transfer(&mut self, load: bool, r: Run, base: Gp, off: u32) {
        match r.second {
            Some(second) if off.is_multiple_of(r.len) => self.a.v_pair(r.len, load, r.first, second, base, off as i32),
            Some(second) => {
                self.a.v_mem(r.len, load, r.first, base, off);
                self.a.v_mem(r.len, load, second, base, off + r.len);
            }
            None => self.a.v_mem(r.len, load, r.first, base, off),
        }
    }

    fn floats(&mut self, load: bool, f: u16, total: u32) {
        for (at, run) in self.runs(load, f, total) {
            self.transfer(load, run, HOST, (at - f) as u32);
            if load {
                self.transfer(false, run, STATE, state_at(at));
                let len = run.len as u16;
                self.now.cache.hold(at, len, run.first);
                if let Some(second) = run.second {
                    self.now.cache.hold(at + len, len, second);
                }
            }
        }
    }
}

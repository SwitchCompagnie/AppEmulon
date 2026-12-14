use super::asm::*;
use super::{fmem, st, Emitter, Loc, CTX, TEMP};
use crate::jit::ir::{Item, Size, Uop, D, V};
use crate::jit::layout::*;

const LOG_ENTRY: i32 = 16;

impl Emitter<'_> {
    fn address(&mut self, a: V, off: i32) {
        match self.loc(a) {
            Loc::I(x) => self.a.mov_i(W::D, RAX, x.wrapping_add(off as u32) as i32),
            _ => {
                self.get(a, RAX);
                if off != 0 {
                    self.a.lea(W::D, RAX, Mem::at(RAX, off));
                }
            }
        }
    }

    fn tlb(&mut self, write: bool, len: u32, slow: Label) {
        self.a.load(W::D, RCX, RAX);
        self.a.shift_i(Shf::Shr, W::D, RCX, 12);
        self.a.load(W::Q, RDX, Mem::idx(CTX, RCX, 3, if write { CTX_WRITE } else { CTX_READ }));
        self.a.test(W::Q, RDX, RDX);
        self.a.jcc(Cc::E, slow);
        if len > 1 {
            self.a.load(W::D, RCX, RAX);
            self.a.alu_i(Alu::And, W::D, RCX, 0xfff);
            self.a.alu_i(Alu::Cmp, W::D, RCX, 0x1000 - len as i32);
            self.a.jcc(Cc::A, slow);
        }
        if write && self.env.log_stores {
            self.log(len);
        }
    }

    fn log(&mut self, len: u32) {
        let mut off = 0;
        while off < len {
            let w = if len - off >= 8 { 8 } else { 4.min(len - off) };
            self.a.load(W::Q, RCX, Mem::at(CTX, CTX_LOG));
            self.a.mov(W::D, Mem::at(RCX, 0), RAX);
            if off != 0 {
                self.a.alu_i(Alu::Add, W::D, Mem::at(RCX, 0), off as i32);
            }
            self.a.mov_i(W::D, Mem::at(RCX, 4), w as i32);
            self.a.alu_i(Alu::Add, W::Q, Mem::at(CTX, CTX_LOG), LOG_ENTRY);
            self.a.push(RAX);
            let host = Mem::idx(RDX, RAX, 0, off as i32);
            match w {
                8 => self.a.load(W::Q, RAX, host),
                4 => self.a.load(W::D, RAX, host),
                2 => self.a.movzx(W::H, RAX, host),
                _ => self.a.movzx(W::B, RAX, host),
            }
            self.a.mov(W::Q, Mem::at(RCX, 8), RAX);
            self.a.pop(RAX);
            off += w;
        }
    }

    fn host_mem(off: i32) -> Mem {
        Mem::idx(RDX, RAX, 0, off)
    }

    pub(super) fn memory(&mut self, u: &Uop) {
        let slow = self.slow();
        match *u {
            Uop::Load { size, signed, d, a, off } => {
                self.address(a, off);
                self.tlb(false, size_len(size), slow);
                let r = self.host(d).unwrap_or(RCX);
                let m = Self::host_mem(0);
                match (size, signed) {
                    (Size::W, _) => self.a.load(W::D, r, m),
                    (Size::H, false) => self.a.movzx(W::H, r, m),
                    (Size::B, false) => self.a.movzx(W::B, r, m),
                    (Size::H, true) => self.a.movsx(W::H, W::D, r, m),
                    (Size::B, true) => self.a.movsx(W::B, W::D, r, m),
                }
                self.put(d, r);
            }
            Uop::Store { size, s, a, off } => {
                self.address(a, off);
                self.tlb(true, size_len(size), slow);
                let m = Self::host_mem(0);
                let w = match size {
                    Size::W => W::D,
                    Size::H => W::H,
                    Size::B => W::B,
                };
                match self.loc(s) {
                    Loc::I(x) => self.a.mov_i(w, m, x as i32),
                    Loc::G(g) => self.a.mov(w, m, g),
                    Loc::M(_) => {
                        self.get(s, RCX);
                        self.a.mov(w, m, RCX);
                    }
                }
            }
            Uop::Load64 { lo, hi, a, off } => {
                self.address(a, off);
                self.tlb(false, 8, slow);
                self.a.load(W::D, RCX, Self::host_mem(0));
                self.a.load(W::D, RDX, Self::host_mem(4));
                self.put(lo, RCX);
                self.put(hi, RDX);
            }
            Uop::Store64 { lo, hi, a, off } => {
                self.address(a, off);
                self.tlb(true, 8, slow);
                for (v, o) in [(lo, 0), (hi, 4)] {
                    match self.loc(v) {
                        Loc::I(x) => self.a.mov_i(W::D, Self::host_mem(o), x as i32),
                        Loc::G(g) => self.a.mov(W::D, Self::host_mem(o), g),
                        Loc::M(m) => {
                            self.a.load(W::D, RCX, m);
                            self.a.mov(W::D, Self::host_mem(o), RCX);
                        }
                    }
                }
            }
            Uop::Multi { load, a, off, n, items } => {
                let items = &items[..n as usize];
                let total: u32 = items.iter().map(|i| i.bytes()).sum();
                self.address(a, off);
                self.tlb(!load, total, slow);
                self.a.lea(W::Q, RDX, Self::host_mem(0));
                let mut at = 0i32;
                for &it in items {
                    let m = Mem::at(RDX, at);
                    match (load, it) {
                        (true, Item::G(r)) => {
                            let h = self.host(D::R(r)).unwrap_or(RCX);
                            self.a.load(W::D, h, m);
                            self.put(D::R(r), h);
                        }
                        (true, Item::T(t)) => self.a.load(W::D, TEMP[t as usize], m),
                        (true, Item::S(f)) => {
                            self.a.load(W::D, RCX, m);
                            self.a.mov(W::D, fmem(f), RCX);
                        }
                        (true, Item::Dd(f)) => {
                            self.a.load(W::Q, RCX, m);
                            self.a.mov(W::Q, fmem(f), RCX);
                        }
                        (true, Item::I(_)) => unreachable!("load into an immediate"),
                        (false, Item::G(r)) => match self.loc(V::R(r)) {
                            Loc::G(g) => self.a.mov(W::D, m, g),
                            _ => {
                                self.a.load(W::D, RCX, st(OFF_R + 4 * r as usize));
                                self.a.mov(W::D, m, RCX);
                            }
                        },
                        (false, Item::T(t)) => self.a.mov(W::D, m, TEMP[t as usize]),
                        (false, Item::I(x)) => self.a.mov_i(W::D, m, x as i32),
                        (false, Item::S(f)) => {
                            self.a.load(W::D, RCX, fmem(f));
                            self.a.mov(W::D, m, RCX);
                        }
                        (false, Item::Dd(f)) => {
                            self.a.load(W::Q, RCX, fmem(f));
                            self.a.mov(W::Q, m, RCX);
                        }
                    }
                    at += it.bytes() as i32;
                }
            }
            Uop::LoadF { double, f, a, off } => {
                self.address(a, off);
                let w = if double { W::Q } else { W::D };
                self.tlb(false, if double { 8 } else { 4 }, slow);
                self.a.load(w, RCX, Self::host_mem(0));
                self.a.mov(w, fmem(f), RCX);
            }
            Uop::StoreF { double, f, a, off } => {
                self.address(a, off);
                let w = if double { W::Q } else { W::D };
                self.tlb(true, if double { 8 } else { 4 }, slow);
                self.a.load(w, RCX, fmem(f));
                self.a.mov(w, Self::host_mem(0), RCX);
            }
            _ => unreachable!("not a memory uop: {u:?}"),
        }
    }
}

fn size_len(s: Size) -> u32 {
    match s {
        Size::B => 1,
        Size::H => 2,
        Size::W => 4,
    }
}

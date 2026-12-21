#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Gp(pub u8);

pub const RAX: Gp = Gp(0);
pub const RCX: Gp = Gp(1);
pub const RDX: Gp = Gp(2);
pub const RBX: Gp = Gp(3);
pub const RSP: Gp = Gp(4);
pub const RBP: Gp = Gp(5);
pub const RSI: Gp = Gp(6);
pub const RDI: Gp = Gp(7);
pub const R8: Gp = Gp(8);
pub const R9: Gp = Gp(9);
pub const R10: Gp = Gp(10);
pub const R11: Gp = Gp(11);
pub const R12: Gp = Gp(12);
pub const R13: Gp = Gp(13);
pub const R14: Gp = Gp(14);
pub const R15: Gp = Gp(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Xmm(pub u8);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mem {
    pub base: Gp,
    pub index: Option<(Gp, u8)>,
    pub disp: i32,
}

impl Mem {
    pub fn at(base: Gp, disp: i32) -> Mem {
        Mem { base, index: None, disp }
    }

    pub fn idx(base: Gp, index: Gp, shift: u8, disp: i32) -> Mem {
        Mem { base, index: Some((index, shift)), disp }
    }

    pub fn off(self, d: i32) -> Mem {
        Mem { disp: self.disp + d, ..self }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rm {
    R(Gp),
    M(Mem),
}

impl From<Gp> for Rm {
    fn from(r: Gp) -> Rm {
        Rm::R(r)
    }
}

impl From<Mem> for Rm {
    fn from(m: Mem) -> Rm {
        Rm::M(m)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    B,
    H,
    D,
    Q,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Cc {
    O,
    No,
    B,
    Ae,
    E,
    Ne,
    Be,
    A,
    S,
    Ns,
    P,
    Np,
    L,
    Ge,
    Le,
    G,
}

impl Cc {
    pub fn not(self) -> Cc {
        const ALL: [Cc; 16] = [Cc::O, Cc::No, Cc::B, Cc::Ae, Cc::E, Cc::Ne, Cc::Be, Cc::A, Cc::S, Cc::Ns, Cc::P, Cc::Np, Cc::L, Cc::Ge, Cc::Le, Cc::G];
        ALL[(self as usize) ^ 1]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Alu {
    Add,
    Or,
    Adc,
    Sbb,
    And,
    Sub,
    Xor,
    Cmp,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Shf {
    Ror = 1,
    Rcr = 3,
    Shl = 4,
    Shr = 5,
    Sar = 7,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Label(pub u32);

struct Fixup {
    at: usize,
    label: Label,
    short: bool,
}

pub struct Asm {
    pub buf: Vec<u8>,
    base: u64,
    labels: Vec<Option<usize>>,
    fixups: Vec<Fixup>,
    absolute: Vec<(usize, u64)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sse {
    Movss,
    Movsd,
    Addss,
    Addsd,
    Subss,
    Subsd,
    Mulss,
    Mulsd,
    Divss,
    Divsd,
    Sqrtss,
    Sqrtsd,
    Cvtss2sd,
    Cvtsd2ss,
    Ucomiss,
    Ucomisd,
    Movaps,
    Xorps,
    Paddb,
    Paddw,
    Paddd,
    Paddq,
    Psubb,
    Psubw,
    Psubd,
    Psubq,
    Pmullw,
    Pmulld,
    Pand,
    Pandn,
    Por,
    Pxor,
    Pcmpeqd,
    Pcmpgtd,
    Pcmpeqb,
    Pcmpeqw,
    Pcmpgtb,
    Pcmpgtw,
    Paddsb,
    Paddsw,
    Psubsb,
    Psubsw,
    Paddusb,
    Paddusw,
    Psubusb,
    Psubusw,
    Maxps,
    Minps,
    Cmpps,
    Punpcklqdq,
    Cvtdq2ps,
    Cvttps2dq,
    Addps,
    Subps,
    Mulps,
    Shufps,
    Pshufd,
    Pshuflw,
    Pshufhw,
    Pminsw,
    Pmaxsw,
    Packssdw,
    Packsswb,
    Packuswb,
    Punpcklbw,
    Punpcklwd,
    Punpckldq,
    Punpckhbw,
    Punpckhwd,
    Punpckhdq,
}

impl Sse {
    fn encoding(self) -> (Option<u8>, &'static [u8]) {
        match self {
            Sse::Movss => (Some(0xf3), &[0x10]),
            Sse::Movsd => (Some(0xf2), &[0x10]),
            Sse::Addss => (Some(0xf3), &[0x58]),
            Sse::Addsd => (Some(0xf2), &[0x58]),
            Sse::Subss => (Some(0xf3), &[0x5c]),
            Sse::Subsd => (Some(0xf2), &[0x5c]),
            Sse::Mulss => (Some(0xf3), &[0x59]),
            Sse::Mulsd => (Some(0xf2), &[0x59]),
            Sse::Divss => (Some(0xf3), &[0x5e]),
            Sse::Divsd => (Some(0xf2), &[0x5e]),
            Sse::Sqrtss => (Some(0xf3), &[0x51]),
            Sse::Sqrtsd => (Some(0xf2), &[0x51]),
            Sse::Cvtss2sd => (Some(0xf3), &[0x5a]),
            Sse::Cvtsd2ss => (Some(0xf2), &[0x5a]),
            Sse::Ucomiss => (None, &[0x2e]),
            Sse::Ucomisd => (Some(0x66), &[0x2e]),
            Sse::Movaps => (None, &[0x28]),
            Sse::Xorps => (None, &[0x57]),
            Sse::Paddb => (Some(0x66), &[0xfc]),
            Sse::Paddw => (Some(0x66), &[0xfd]),
            Sse::Paddd => (Some(0x66), &[0xfe]),
            Sse::Paddq => (Some(0x66), &[0xd4]),
            Sse::Psubb => (Some(0x66), &[0xf8]),
            Sse::Psubw => (Some(0x66), &[0xf9]),
            Sse::Psubd => (Some(0x66), &[0xfa]),
            Sse::Psubq => (Some(0x66), &[0xfb]),
            Sse::Pmullw => (Some(0x66), &[0xd5]),
            Sse::Pmulld => (Some(0x66), &[0x38, 0x40]),
            Sse::Pand => (Some(0x66), &[0xdb]),
            Sse::Pandn => (Some(0x66), &[0xdf]),
            Sse::Por => (Some(0x66), &[0xeb]),
            Sse::Pxor => (Some(0x66), &[0xef]),
            Sse::Pcmpeqd => (Some(0x66), &[0x76]),
            Sse::Pcmpgtd => (Some(0x66), &[0x66]),
            Sse::Pcmpeqb => (Some(0x66), &[0x74]),
            Sse::Pcmpeqw => (Some(0x66), &[0x75]),
            Sse::Pcmpgtb => (Some(0x66), &[0x64]),
            Sse::Pcmpgtw => (Some(0x66), &[0x65]),
            Sse::Paddsb => (Some(0x66), &[0xec]),
            Sse::Paddsw => (Some(0x66), &[0xed]),
            Sse::Psubsb => (Some(0x66), &[0xe8]),
            Sse::Psubsw => (Some(0x66), &[0xe9]),
            Sse::Paddusb => (Some(0x66), &[0xdc]),
            Sse::Paddusw => (Some(0x66), &[0xdd]),
            Sse::Psubusb => (Some(0x66), &[0xd8]),
            Sse::Psubusw => (Some(0x66), &[0xd9]),
            Sse::Maxps => (None, &[0x5f]),
            Sse::Minps => (None, &[0x5d]),
            Sse::Cmpps => (None, &[0xc2]),
            Sse::Punpcklqdq => (Some(0x66), &[0x6c]),
            Sse::Cvtdq2ps => (None, &[0x5b]),
            Sse::Cvttps2dq => (Some(0xf3), &[0x5b]),
            Sse::Addps => (None, &[0x58]),
            Sse::Subps => (None, &[0x5c]),
            Sse::Mulps => (None, &[0x59]),
            Sse::Shufps => (None, &[0xc6]),
            Sse::Pshufd => (Some(0x66), &[0x70]),
            Sse::Pshuflw => (Some(0xf2), &[0x70]),
            Sse::Pshufhw => (Some(0xf3), &[0x70]),
            Sse::Pminsw => (Some(0x66), &[0xea]),
            Sse::Pmaxsw => (Some(0x66), &[0xee]),
            Sse::Packssdw => (Some(0x66), &[0x6b]),
            Sse::Packsswb => (Some(0x66), &[0x63]),
            Sse::Packuswb => (Some(0x66), &[0x67]),
            Sse::Punpcklbw => (Some(0x66), &[0x60]),
            Sse::Punpcklwd => (Some(0x66), &[0x61]),
            Sse::Punpckldq => (Some(0x66), &[0x62]),
            Sse::Punpckhbw => (Some(0x66), &[0x68]),
            Sse::Punpckhwd => (Some(0x66), &[0x69]),
            Sse::Punpckhdq => (Some(0x66), &[0x6a]),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Xm {
    X(Xmm),
    M(Mem),
}

impl Asm {
    pub fn new(base: u64) -> Asm {
        Asm { buf: Vec::with_capacity(1024), base, labels: Vec::new(), fixups: Vec::new(), absolute: Vec::new() }
    }

    pub fn pos(&self) -> usize {
        self.buf.len()
    }

    pub fn base(&self) -> u64 {
        self.base
    }

    pub fn byte(&mut self, b: u8) {
        self.buf.push(b);
    }

    pub fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() as u32 - 1)
    }

    pub fn bind(&mut self, l: Label) {
        self.labels[l.0 as usize] = Some(self.buf.len());
    }

    pub fn finish(mut self) -> Vec<u8> {
        for f in std::mem::take(&mut self.fixups) {
            let target = self.labels[f.label.0 as usize].expect("unbound label");
            if f.short {
                let rel = target as i64 - (f.at as i64 + 1);
                assert!((-128..128).contains(&rel), "short jump out of range");
                self.buf[f.at] = rel as i8 as u8;
            } else {
                let rel = target as i64 - (f.at as i64 + 4);
                self.buf[f.at..f.at + 4].copy_from_slice(&(rel as i32).to_le_bytes());
            }
        }
        for (at, target) in std::mem::take(&mut self.absolute) {
            let rel = target as i64 - (self.base as i64 + at as i64 + 4);
            assert!(rel == rel as i32 as i64, "code cache jump out of range");
            self.buf[at..at + 4].copy_from_slice(&(rel as i32).to_le_bytes());
        }
        self.buf
    }

    fn rex(&mut self, w: bool, r: u8, x: u8, b: u8, force: bool) {
        let v = 0x40 | (w as u8) << 3 | ((r >> 3) & 1) << 2 | ((x >> 3) & 1) << 1 | ((b >> 3) & 1);
        if v != 0x40 || force {
            self.byte(v);
        }
    }

    fn modrm(&mut self, reg: u8, rm: Rm) {
        let reg = (reg & 7) << 3;
        match rm {
            Rm::R(r) => self.byte(0xc0 | reg | (r.0 & 7)),
            Rm::M(m) => {
                let base = m.base.0 & 7;
                let (md, disp8) = if m.disp == 0 && base != 5 {
                    (0x00, false)
                } else if m.disp == m.disp as i8 as i32 {
                    (0x40, true)
                } else {
                    (0x80, false)
                };
                let wide = md == 0x80;
                match m.index {
                    Some((ix, scale)) => {
                        assert!(ix != RSP, "rsp cannot be an index");
                        self.byte(md | reg | 4);
                        self.byte(scale << 6 | (ix.0 & 7) << 3 | base);
                    }
                    None if base == 4 => {
                        self.byte(md | reg | 4);
                        self.byte(0x24);
                    }
                    None => self.byte(md | reg | base),
                }
                if disp8 {
                    self.byte(m.disp as i8 as u8);
                } else if wide {
                    self.u32(m.disp as u32);
                }
            }
        }
    }

    fn rm_ext(rm: Rm) -> (u8, u8) {
        match rm {
            Rm::R(r) => (0, r.0),
            Rm::M(m) => (m.index.map_or(0, |(i, _)| i.0), m.base.0),
        }
    }

    fn op(&mut self, w: W, opcode: &[u8], reg: u8, rm: Rm) {
        if w == W::H {
            self.byte(0x66);
        }
        let (x, b) = Self::rm_ext(rm);
        let force = w == W::B && (matches!(rm, Rm::R(r) if (4..8).contains(&r.0)) || (4..8).contains(&reg));
        self.rex(w == W::Q, reg, x, b, force);
        self.bytes(opcode);
        self.modrm(reg, rm);
    }

    fn op_byte_rm(&mut self, w: W, opcode: &[u8], reg: u8, rm: Rm) {
        let (x, b) = Self::rm_ext(rm);
        let force = matches!(rm, Rm::R(r) if (4..8).contains(&r.0));
        self.rex(w == W::Q, reg, x, b, force);
        self.bytes(opcode);
        self.modrm(reg, rm);
    }

    pub fn mov(&mut self, w: W, dst: impl Into<Rm>, src: Gp) {
        self.op(w, &[if w == W::B { 0x88 } else { 0x89 }], src.0, dst.into());
    }

    pub fn load(&mut self, w: W, dst: Gp, src: impl Into<Rm>) {
        self.op(w, &[if w == W::B { 0x8a } else { 0x8b }], dst.0, src.into());
    }

    pub fn mov_i(&mut self, w: W, dst: impl Into<Rm>, imm: i32) {
        let dst = dst.into();
        match (w, dst) {
            (W::D, Rm::R(r)) => {
                self.rex(false, 0, 0, r.0, false);
                self.byte(0xb8 + (r.0 & 7));
                self.u32(imm as u32);
            }
            (W::B, _) => {
                self.op(W::B, &[0xc6], 0, dst);
                self.byte(imm as u8);
            }
            (W::H, _) => {
                self.op(W::H, &[0xc7], 0, dst);
                self.buf.extend_from_slice(&(imm as u16).to_le_bytes());
            }
            _ => {
                self.op(w, &[0xc7], 0, dst);
                self.u32(imm as u32);
            }
        }
    }

    pub fn mov_imm64(&mut self, dst: Gp, imm: u64) {
        if imm <= u32::MAX as u64 {
            self.mov_i(W::D, dst, imm as u32 as i32);
        } else if imm as i64 == imm as i32 as i64 {
            self.mov_i(W::Q, dst, imm as i32);
        } else {
            self.rex(true, 0, 0, dst.0, false);
            self.byte(0xb8 + (dst.0 & 7));
            self.buf.extend_from_slice(&imm.to_le_bytes());
        }
    }

    pub fn movzx(&mut self, from: W, dst: Gp, src: impl Into<Rm>) {
        let op: &[u8] = if from == W::B { &[0x0f, 0xb6] } else { &[0x0f, 0xb7] };
        self.op_byte_rm(W::D, op, dst.0, src.into());
    }

    pub fn movsx(&mut self, from: W, to: W, dst: Gp, src: impl Into<Rm>) {
        let op: &[u8] = match from {
            W::B => &[0x0f, 0xbe],
            W::H => &[0x0f, 0xbf],
            _ => &[0x63],
        };
        self.op_byte_rm(to, op, dst.0, src.into());
    }

    pub fn lea(&mut self, w: W, dst: Gp, m: Mem) {
        self.op(w, &[0x8d], dst.0, Rm::M(m));
    }

    pub fn alu(&mut self, op: Alu, w: W, dst: impl Into<Rm>, src: Gp) {
        let base = (op as u8) << 3;
        self.op(w, &[if w == W::B { base } else { base | 1 }], src.0, dst.into());
    }

    pub fn alu_r(&mut self, op: Alu, w: W, dst: Gp, src: impl Into<Rm>) {
        let base = (op as u8) << 3;
        self.op(w, &[if w == W::B { base | 2 } else { base | 3 }], dst.0, src.into());
    }

    pub fn alu_i(&mut self, op: Alu, w: W, dst: impl Into<Rm>, imm: i32) {
        let dst = dst.into();
        if w == W::B {
            self.op(W::B, &[0x80], op as u8, dst);
            self.byte(imm as u8);
        } else if imm == imm as i8 as i32 {
            self.op(w, &[0x83], op as u8, dst);
            self.byte(imm as i8 as u8);
        } else {
            self.op(w, &[0x81], op as u8, dst);
            if w == W::H {
                self.buf.extend_from_slice(&(imm as u16).to_le_bytes());
            } else {
                self.u32(imm as u32);
            }
        }
    }

    pub fn test(&mut self, w: W, a: impl Into<Rm>, b: Gp) {
        self.op(w, &[if w == W::B { 0x84 } else { 0x85 }], b.0, a.into());
    }

    pub fn test_i(&mut self, w: W, a: impl Into<Rm>, imm: i32) {
        let a = a.into();
        if w == W::B {
            self.op(W::B, &[0xf6], 0, a);
            self.byte(imm as u8);
        } else {
            self.op(w, &[0xf7], 0, a);
            self.u32(imm as u32);
        }
    }

    pub fn shift_i(&mut self, op: Shf, w: W, dst: impl Into<Rm>, n: u8) {
        let dst = dst.into();
        if n == 1 {
            self.op(w, &[if w == W::B { 0xd0 } else { 0xd1 }], op as u8, dst);
        } else {
            self.op(w, &[if w == W::B { 0xc0 } else { 0xc1 }], op as u8, dst);
            self.byte(n);
        }
    }

    pub fn shift_cl(&mut self, op: Shf, w: W, dst: impl Into<Rm>) {
        self.op(w, &[if w == W::B { 0xd2 } else { 0xd3 }], op as u8, dst.into());
    }

    pub fn not(&mut self, w: W, dst: impl Into<Rm>) {
        self.op(w, &[0xf7], 2, dst.into());
    }

    pub fn neg(&mut self, w: W, dst: impl Into<Rm>) {
        self.op(w, &[0xf7], 3, dst.into());
    }

    pub fn div(&mut self, w: W, src: impl Into<Rm>) {
        self.op(w, &[0xf7], 6, src.into());
    }

    pub fn idiv(&mut self, w: W, src: impl Into<Rm>) {
        self.op(w, &[0xf7], 7, src.into());
    }

    pub fn imul(&mut self, w: W, dst: Gp, src: impl Into<Rm>) {
        self.op(w, &[0x0f, 0xaf], dst.0, src.into());
    }

    pub fn bswap(&mut self, w: W, r: Gp) {
        self.rex(w == W::Q, 0, 0, r.0, false);
        self.byte(0x0f);
        self.byte(0xc8 + (r.0 & 7));
    }

    pub fn bsr(&mut self, w: W, dst: Gp, src: impl Into<Rm>) {
        self.op(w, &[0x0f, 0xbd], dst.0, src.into());
    }

    pub fn bt_op(&mut self, ext: u8, w: W, a: impl Into<Rm>, bit: u8) {
        self.op(w, &[0x0f, 0xba], ext, a.into());
        self.byte(bit);
    }

    pub fn setcc(&mut self, cc: Cc, dst: impl Into<Rm>) {
        self.op_byte_rm(W::D, &[0x0f, 0x90 | cc as u8], 0, dst.into());
    }

    pub fn cmov(&mut self, cc: Cc, w: W, dst: Gp, src: impl Into<Rm>) {
        self.op(w, &[0x0f, 0x40 | cc as u8], dst.0, src.into());
    }

    pub fn cmc(&mut self) {
        self.byte(0xf5);
    }

    pub fn cdq(&mut self) {
        self.byte(0x99);
    }

    pub fn ret(&mut self) {
        self.byte(0xc3);
    }

    pub fn push(&mut self, r: Gp) {
        self.rex(false, 0, 0, r.0, false);
        self.byte(0x50 + (r.0 & 7));
    }

    pub fn pop(&mut self, r: Gp) {
        self.rex(false, 0, 0, r.0, false);
        self.byte(0x58 + (r.0 & 7));
    }

    pub fn jcc(&mut self, cc: Cc, l: Label) {
        self.byte(0x0f);
        self.byte(0x80 | cc as u8);
        self.fixups.push(Fixup { at: self.buf.len(), label: l, short: false });
        self.u32(0);
    }

    pub fn jcc_short(&mut self, cc: Cc, l: Label) {
        self.byte(0x70 | cc as u8);
        self.fixups.push(Fixup { at: self.buf.len(), label: l, short: true });
        self.byte(0);
    }

    pub fn jmp(&mut self, l: Label) {
        self.byte(0xe9);
        self.fixups.push(Fixup { at: self.buf.len(), label: l, short: false });
        self.u32(0);
    }

    pub fn jmp_short(&mut self, l: Label) {
        self.byte(0xeb);
        self.fixups.push(Fixup { at: self.buf.len(), label: l, short: true });
        self.byte(0);
    }

    pub fn jmp_abs(&mut self, target: u64) -> usize {
        self.byte(0xe9);
        let at = self.buf.len();
        self.absolute.push((at, target));
        self.u32(0);
        at
    }

    pub fn jcc_abs(&mut self, cc: Cc, target: u64) -> usize {
        self.byte(0x0f);
        self.byte(0x80 | cc as u8);
        let at = self.buf.len();
        self.absolute.push((at, target));
        self.u32(0);
        at
    }

    pub fn jmp_rm(&mut self, target: impl Into<Rm>) {
        self.op(W::D, &[0xff], 4, target.into());
    }

    pub fn call_rm(&mut self, target: impl Into<Rm>) {
        self.op(W::D, &[0xff], 2, target.into());
    }

    pub fn call_far(&mut self, f: u64) {
        self.mov_imm64(RAX, f);
        self.call_rm(RAX);
    }

    fn sse(&mut self, prefix: Option<u8>, w64: bool, opcode: &[u8], reg: u8, rm: Rm) {
        if let Some(p) = prefix {
            self.byte(p);
        }
        let (x, b) = Self::rm_ext(rm);
        self.rex(w64, reg, x, b, false);
        self.byte(0x0f);
        self.bytes(opcode);
        self.modrm(reg, rm);
    }

    fn xm(src: Xm) -> Rm {
        match src {
            Xm::X(x) => Rm::R(Gp(x.0)),
            Xm::M(m) => Rm::M(m),
        }
    }

    pub fn sse_op(&mut self, op: Sse, dst: Xmm, src: Xm) {
        let (prefix, code) = op.encoding();
        self.sse(prefix, false, code, dst.0, Self::xm(src));
    }

    pub fn sse_op_i(&mut self, op: Sse, dst: Xmm, src: Xm, imm: u8) {
        self.sse_op(op, dst, src);
        self.byte(imm);
    }

    pub fn psrld_i(&mut self, x: Xmm, imm: u8) {
        self.pshift_i(x, 2, false, imm);
    }

    pub fn pshift_i(&mut self, x: Xmm, size: u8, left: bool, imm: u8) {
        self.sse(Some(0x66), false, &[0x70 + size], if left { 6 } else { 2 }, Rm::R(Gp(x.0)));
        self.byte(imm);
    }

    pub fn psra_i(&mut self, x: Xmm, size: u8, imm: u8) {
        self.sse(Some(0x66), false, &[0x70 + size], 4, Rm::R(Gp(x.0)));
        self.byte(imm);
    }

    pub fn pbyteshift_i(&mut self, x: Xmm, left: bool, imm: u8) {
        self.sse(Some(0x66), false, &[0x73], if left { 7 } else { 3 }, Rm::R(Gp(x.0)));
        self.byte(imm);
    }

    pub fn pmovmskb(&mut self, dst: Gp, src: Xmm) {
        self.sse(Some(0x66), false, &[0xd7], dst.0, Rm::R(Gp(src.0)));
    }

    pub fn movq_load(&mut self, dst: Xmm, src: Mem) {
        self.sse(Some(0xf3), false, &[0x7e], dst.0, Rm::M(src));
    }

    pub fn movq_store(&mut self, dst: Mem, src: Xmm) {
        self.sse(Some(0x66), false, &[0xd6], src.0, Rm::M(dst));
    }

    pub fn movdqu_load(&mut self, dst: Xmm, src: Mem) {
        self.sse(Some(0xf3), false, &[0x6f], dst.0, Rm::M(src));
    }

    pub fn movdqu_store(&mut self, dst: Mem, src: Xmm) {
        self.sse(Some(0xf3), false, &[0x7f], src.0, Rm::M(dst));
    }

    pub fn movd_to_xmm(&mut self, w: W, dst: Xmm, src: impl Into<Rm>) {
        self.sse(Some(0x66), w == W::Q, &[0x6e], dst.0, src.into());
    }

    pub fn movmskps(&mut self, dst: Gp, src: Xmm) {
        self.sse(None, false, &[0x50], dst.0, Rm::R(Gp(src.0)));
    }

    pub fn stmxcsr(&mut self, dst: Mem) {
        self.sse(None, false, &[0xae], 3, Rm::M(dst));
    }

    pub fn ldmxcsr(&mut self, src: Mem) {
        self.sse(None, false, &[0xae], 2, Rm::M(src));
    }

    pub fn movss_store(&mut self, dst: Mem, src: Xmm) {
        self.sse(Some(0xf3), false, &[0x11], src.0, Rm::M(dst));
    }

    pub fn movsd_store(&mut self, dst: Mem, src: Xmm) {
        self.sse(Some(0xf2), false, &[0x11], src.0, Rm::M(dst));
    }

    pub fn movd_from_xmm(&mut self, w: W, dst: impl Into<Rm>, src: Xmm) {
        self.sse(Some(0x66), w == W::Q, &[0x7e], src.0, dst.into());
    }

    pub fn cvtsi2s(&mut self, double: bool, w: W, dst: Xmm, src: impl Into<Rm>) {
        self.sse(Some(if double { 0xf2 } else { 0xf3 }), w == W::Q, &[0x2a], dst.0, src.into());
    }

    pub fn cvts2si(&mut self, double: bool, truncate: bool, w: W, dst: Gp, src: Xm) {
        let code = if truncate { 0x2c } else { 0x2d };
        self.sse(Some(if double { 0xf2 } else { 0xf3 }), w == W::Q, &[code], dst.0, Self::xm(src));
    }

}

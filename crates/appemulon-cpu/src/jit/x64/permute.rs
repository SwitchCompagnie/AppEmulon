use super::asm::*;
use super::context::{CTX_LO8, CTX_SIGN16, CTX_SIGN8, CTX_SIGNX4};
use super::{Emitter, CTX};
use crate::arm::ir::neon::{IntOp, MiscOp};
use crate::arm::ir::NeonOp;

const X0: Xmm = Xmm(0);
const X1: Xmm = Xmm(1);
const X2: Xmm = Xmm(2);
const X3: Xmm = Xmm(3);
const X4: Xmm = Xmm(4);
const X5: Xmm = Xmm(5);

fn group(op: MiscOp) -> Option<u8> {
    match op {
        MiscOp::Rev64 => Some(3),
        MiscOp::Rev32 => Some(2),
        MiscOp::Rev16 => Some(1),
        _ => None,
    }
}

fn dreg(r: u8) -> u16 {
    r as u16 * 8
}

pub fn takes(op: &NeonOp) -> bool {
    match *op {
        NeonOp::Misc { op: MiscOp::Uzp | MiscOp::Zip, size, q, vd, vm } => size < if q { 3 } else { 2 } && vd < 32 && vm < 32,
        NeonOp::Misc { op, size, vd, vm, .. } => group(op).is_some_and(|g| size < g) && vd < 32 && vm < 32,
        NeonOp::Ext { q, vd, vn, vm, imm } => imm < if q { 16 } else { 8 } && vd < 32 && vn < 32 && vm < 32,
        NeonOp::Int { op: IntOp::Pmin | IntOp::Pmax, size, q: false, vd, vn, vm, .. } => size <= 2 && vd < 32 && vn < 32 && vm < 32,
        _ => false,
    }
}

impl Emitter<'_> {
    fn reverse(&mut self, group: u8, size: u8) {
        if size == 2 {
            self.a.sse_op_i(Sse::Pshufd, X0, Xm::X(X0), 0xb1);
        } else if group >= 2 {
            let order = if group == 3 { 0x1b } else { 0xb1 };
            self.a.sse_op_i(Sse::Pshuflw, X0, Xm::X(X0), order);
            self.a.sse_op_i(Sse::Pshufhw, X0, Xm::X(X0), order);
        }
        if size == 0 {
            self.a.sse_op(Sse::Movaps, X1, Xm::X(X0));
            self.a.pshift_i(X0, 1, true, 8);
            self.a.pshift_i(X1, 1, false, 8);
            self.a.sse_op(Sse::Por, X0, Xm::X(X1));
        }
    }

    fn pairwise(&mut self, max: bool, size: u8, unsigned: bool, vn: u8, vm: u8) {
        let bias = Xm::M(Mem::at(CTX, [CTX_SIGN8, CTX_SIGN16, CTX_SIGNX4][size as usize]));
        self.vload(false, X0, dreg(vn));
        self.vload(false, X1, dreg(vm));
        self.a.sse_op(Sse::Punpcklqdq, X0, Xm::X(X1));
        if unsigned {
            self.a.sse_op(Sse::Pxor, X0, bias);
        }
        if size == 2 {
            self.a.sse_op_i(Sse::Pshufd, X1, Xm::X(X0), 0x88);
            self.a.sse_op_i(Sse::Pshufd, X2, Xm::X(X0), 0xdd);
            self.a.sse_op(Sse::Movaps, X3, Xm::X(X1));
            self.a.sse_op(Sse::Pcmpgtd, X3, Xm::X(X2));
            let (keep, other) = if max { (X1, X2) } else { (X2, X1) };
            self.a.sse_op(Sse::Movaps, X0, Xm::X(X3));
            self.a.sse_op(Sse::Pand, X0, Xm::X(keep));
            self.a.sse_op(Sse::Pandn, X3, Xm::X(other));
            self.a.sse_op(Sse::Por, X0, Xm::X(X3));
        } else {
            let bits = 8 << size;
            self.a.sse_op(Sse::Movaps, X1, Xm::X(X0));
            self.a.pshift_i(X1, size + 1, true, bits);
            self.a.psra_i(X1, size + 1, bits);
            self.a.psra_i(X0, size + 1, bits);
            self.a.sse_op(if max { Sse::Pmaxsw } else { Sse::Pminsw }, X0, Xm::X(X1));
            self.a.sse_op(if size == 0 { Sse::Packsswb } else { Sse::Packssdw }, X0, Xm::X(X0));
        }
        if unsigned {
            self.a.sse_op(Sse::Pxor, X0, bias);
        }
    }

    fn lanes_of(&mut self, size: u8, odd: bool, dst: Xmm, a: Xmm, b: Xmm) {
        self.a.sse_op(Sse::Movaps, dst, Xm::X(a));
        self.a.sse_op(Sse::Movaps, X5, Xm::X(b));
        if size == 2 {
            self.a.sse_op_i(Sse::Shufps, dst, Xm::X(X5), if odd { 0xdd } else { 0x88 });
            return;
        }
        for x in [dst, X5] {
            match (size, odd) {
                (0, false) => self.a.sse_op(Sse::Pand, x, Xm::M(Mem::at(CTX, CTX_LO8))),
                (0, true) => self.a.pshift_i(x, 1, false, 8),
                (_, false) => {
                    self.a.pshift_i(x, 2, true, 16);
                    self.a.psra_i(x, 2, 16);
                }
                _ => self.a.psra_i(x, 2, 16),
            }
        }
        self.a.sse_op(if size == 0 { Sse::Packuswb } else { Sse::Packssdw }, dst, Xm::X(X5));
    }

    fn unzip(&mut self, size: u8, q: bool, vd: u8, vm: u8) {
        self.vload(q, X0, dreg(vd));
        self.vload(q, X1, dreg(vm));
        if !q {
            self.a.sse_op(Sse::Punpcklqdq, X0, Xm::X(X1));
            self.a.sse_op(Sse::Movaps, X1, Xm::X(X0));
        }
        self.lanes_of(size, false, X2, X0, X1);
        self.lanes_of(size, true, X4, X0, X1);
        self.vstore(q, dreg(vm), X4);
        self.vstore(q, dreg(vd), X2);
    }

    fn zip(&mut self, size: u8, q: bool, vd: u8, vm: u8) {
        let [lo, hi] = [[Sse::Punpcklbw, Sse::Punpckhbw], [Sse::Punpcklwd, Sse::Punpckhwd], [Sse::Punpckldq, Sse::Punpckhdq]][size as usize];
        self.vload(q, X0, dreg(vd));
        self.vload(q, X1, dreg(vm));
        self.a.sse_op(Sse::Movaps, X2, Xm::X(X0));
        self.a.sse_op(lo, X2, Xm::X(X1));
        if q {
            self.a.sse_op(Sse::Movaps, X3, Xm::X(X0));
            self.a.sse_op(hi, X3, Xm::X(X1));
        } else {
            self.a.sse_op(Sse::Movaps, X3, Xm::X(X2));
            self.a.pbyteshift_i(X3, false, 8);
        }
        self.vstore(q, dreg(vm), X3);
        self.vstore(q, dreg(vd), X2);
    }

    pub(super) fn permute(&mut self, op: NeonOp) {
        match op {
            NeonOp::Misc { op: MiscOp::Uzp, size, q, vd, vm } => self.unzip(size, q, vd, vm),
            NeonOp::Misc { op: MiscOp::Zip, size, q, vd, vm } => self.zip(size, q, vd, vm),
            NeonOp::Misc { op, size, q, vd, vm } => {
                let group = group(op).expect("a reversal");
                self.vload(q, X0, dreg(vm));
                self.reverse(group, size);
                self.vstore(q, dreg(vd), X0);
            }
            NeonOp::Ext { q, vd, vn, vm, imm } => {
                self.vload(q, X0, dreg(vn));
                self.vload(q, X1, dreg(vm));
                if q {
                    self.a.pbyteshift_i(X0, false, imm);
                    self.a.pbyteshift_i(X1, true, 16 - imm);
                    self.a.sse_op(Sse::Por, X0, Xm::X(X1));
                } else {
                    self.a.pbyteshift_i(X1, true, 8);
                    self.a.sse_op(Sse::Por, X0, Xm::X(X1));
                    self.a.pbyteshift_i(X0, false, imm);
                }
                self.vstore(q, dreg(vd), X0);
            }
            NeonOp::Int { op, size, unsigned, vd, vn, vm, .. } => {
                self.pairwise(op == IntOp::Pmax, size, unsigned, vn, vm);
                self.vstore(false, dreg(vd), X0);
            }
            _ => unreachable!("not a permutation: {op:?}"),
        }
    }
}

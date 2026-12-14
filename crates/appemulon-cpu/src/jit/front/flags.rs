use crate::arm::ir::Cond;
use crate::jit::ir::{Bin, Block, Body, Fl, Uop};

pub const N: u8 = 8;
pub const Z: u8 = 4;
pub const C: u8 = 2;
pub const V: u8 = 1;
pub const ALL: u8 = 15;

pub fn cond_reads(c: Cond) -> u8 {
    match c {
        Cond::Al => 0,
        Cond::Eq | Cond::Ne => Z,
        Cond::Cs | Cond::Cc => C,
        Cond::Mi | Cond::Pl => N,
        Cond::Vs | Cond::Vc => V,
        Cond::Hi | Cond::Ls => C | Z,
        Cond::Ge | Cond::Lt => N | V,
        Cond::Gt | Cond::Le => N | Z | V,
    }
}

fn writes(u: &Uop) -> (u8, bool) {
    match *u {
        Uop::Bin { f: Fl::Nzcv, .. } => (ALL, true),
        Uop::Bin { f: Fl::Nz, .. } | Uop::Nz { .. } => (N | Z, true),
        Uop::ShiftImm { carry: true, .. } | Uop::Rrx { carry: true, .. } | Uop::SetC { .. } => (C, true),
        Uop::ShiftReg { carry: true, .. } => (C, false),
        Uop::FpscrFlags => (ALL, true),
        _ => (0, true),
    }
}

fn reads(u: &Uop) -> u8 {
    match *u {
        Uop::Bin { op: Bin::Adc | Bin::Sbc, .. } | Uop::Rrx { .. } => C,
        Uop::ShiftReg { carry: true, .. } => C,
        _ => 0,
    }
}

fn exit_point(u: &Uop) -> bool {
    u.guarded() || matches!(u, Uop::Exit(_) | Uop::CondExit { .. })
}

pub fn store_masks(b: &mut Block) {
    let mut live = ALL;
    for insn in b.insns.iter_mut().rev() {
        let uops = match &insn.body {
            Body::Native(u) => u,
            Body::Helper => {
                insn.flags.clear();
                live = ALL;
                continue;
            }
        };
        let conditional = insn.cond != Cond::Al;
        let mut masks = vec![0u8; uops.len()];
        for (k, u) in uops.iter().enumerate().rev() {
            let (w, definite) = writes(u);
            masks[k] = w & live;
            if !conditional && definite {
                live &= !w;
            }
            live |= reads(u);
            if exit_point(u) {
                live = ALL;
            }
        }
        live |= cond_reads(insn.cond);
        insn.flags = masks;
    }
}

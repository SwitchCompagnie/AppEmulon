use crate::arm::ir::Cond;
use crate::jit::ir::{visit_regs, Block, Body};

#[derive(Clone, Copy, Debug, Default)]
pub struct Alloc {
    pub slot: [Option<u8>; 16],
    pub load: u16,
}

impl Alloc {
    pub fn regs(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.slot.iter().enumerate().filter_map(|(r, s)| s.map(|s| (r as u8, s)))
    }
}

pub fn allocate(b: &Block, slots: usize) -> Alloc {
    let mut uses = [0u32; 16];
    for insn in &b.insns {
        for u in insn.uops() {
            visit_regs(u, &mut |r, _| uses[r as usize] += 1);
        }
    }
    let mut order: Vec<usize> = (0..15).filter(|&r| uses[r] >= 2).collect();
    order.sort_by(|a, b| uses[*b].cmp(&uses[*a]).then(a.cmp(b)));
    order.truncate(slots);
    let mut alloc = Alloc::default();
    for (s, &r) in order.iter().enumerate() {
        alloc.slot[r] = Some(s as u8);
    }
    let mut decided = 0u16;
    for insn in &b.insns {
        let uops = match &insn.body {
            Body::Native(u) => u,
            Body::Helper => break,
        };
        let conditional = insn.cond != Cond::Al;
        for u in uops {
            visit_regs(u, &mut |r, write| {
                let bit = 1u16 << r;
                if alloc.slot[r as usize].is_none() || decided & bit != 0 {
                    return;
                }
                decided |= bit;
                if !write || conditional {
                    alloc.load |= bit;
                }
            });
        }
    }
    let all: u16 = alloc.regs().fold(0, |m, (r, _)| m | 1 << r);
    alloc.load |= all & !decided;
    alloc
}

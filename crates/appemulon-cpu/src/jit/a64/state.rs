use super::asm::Vr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostFlags {
    Stale,
    Guest(u8),
    Compare,
}

impl HostFlags {
    pub fn covers(self, need: u8) -> bool {
        matches!(self, HostFlags::Guest(have) if have & need == need)
    }

    pub fn join(self, other: HostFlags) -> HostFlags {
        match (self, other) {
            (HostFlags::Guest(a), HostFlags::Guest(b)) if a & b != 0 => HostFlags::Guest(a & b),
            (HostFlags::Compare, HostFlags::Compare) => HostFlags::Compare,
            _ => HostFlags::Stale,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FpMode {
    Vfp,
    Neon,
}

#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub off: u16,
    pub len: u16,
    pub reg: Vr,
    id: u32,
}

const FIRST: u8 = 16;
const COUNT: usize = 16;

#[derive(Clone, Default)]
pub struct FpCache {
    slots: Vec<Slot>,
    used: [u32; COUNT],
    clock: u32,
}

impl FpCache {
    fn touch(&mut self, r: Vr) {
        self.clock += 1;
        self.used[(r.0 - FIRST) as usize] = self.clock;
    }

    pub fn find(&mut self, off: u16, len: u16) -> Option<Vr> {
        let r = self.slots.iter().find(|s| s.off == off && s.len >= len)?.reg;
        self.touch(r);
        Some(r)
    }

    pub fn fresh(&mut self) -> Vr {
        let oldest = (0..COUNT).min_by_key(|&i| self.used[i]).expect("a vector register");
        let r = Vr(FIRST + oldest as u8);
        self.slots.retain(|s| s.reg != r);
        self.touch(r);
        r
    }

    pub fn run(&mut self, n: u8) -> Vr {
        let n = n as usize;
        let start = (0..=COUNT - n).min_by_key(|&i| self.used[i..i + n].iter().max().copied()).expect("a run of vector registers");
        for i in start..start + n {
            let r = Vr(FIRST + i as u8);
            self.slots.retain(|s| s.reg != r);
            self.touch(r);
        }
        Vr(FIRST + start as u8)
    }

    pub fn forget(&mut self, off: u16, len: u16) {
        self.slots.retain(|s| s.off + s.len <= off || off + len <= s.off);
    }

    pub fn hold(&mut self, off: u16, len: u16, reg: Vr) {
        self.forget(off, len);
        self.touch(reg);
        self.slots.push(Slot { off, len, reg, id: self.clock });
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub fn keep_common(&mut self, before: &[Slot]) {
        self.slots.retain(|s| before.iter().any(|b| b.id == s.id));
    }
}

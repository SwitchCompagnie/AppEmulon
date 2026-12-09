use appemulon_cpu::{GuestPtr, Memory, Window};
use std::collections::{BTreeMap, HashMap};

const ALIGN: u32 = 16;
const SMALL_CLASSES: usize = 13;
const PAGE: u32 = 0x1000;
pub const GUEST_CLASSES: usize = 9;
pub const STACK_SHIFT: u32 = 17;
const STACK_CAP: u32 = 1 << (STACK_SHIFT - 2);
const LARGE_MARK: u8 = 0x3f;
const PROTECTED: u8 = 0x40;

fn class_of(size: u32) -> Option<usize> {
    let mut c = 0usize;
    let mut cap = ALIGN;
    while c < SMALL_CLASSES {
        if size <= cap {
            return Some(c);
        }
        cap <<= 1;
        c += 1;
    }
    None
}

fn class_size(c: usize) -> u32 {
    ALIGN << c
}

fn page_round(n: u32) -> u32 {
    (n + PAGE - 1) & !(PAGE - 1)
}

#[derive(Clone, Copy)]
pub struct GuestHeap {
    pub base: GuestPtr,
    pub span: u32,
    pub pages: GuestPtr,
    pub bits: GuestPtr,
    pub stacks: GuestPtr,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct AllocImage {
    base: GuestPtr,
    end: GuestPtr,
    first: GuestPtr,
    bump: GuestPtr,
    pages: u32,
    bits: u32,
    stacks: u32,
    runs: [(GuestPtr, GuestPtr); SMALL_CLASSES],
    spill: [Vec<GuestPtr>; SMALL_CLASSES],
    carved: [u64; SMALL_CLASSES],
    large_free: BTreeMap<GuestPtr, u32>,
    large_live: HashMap<GuestPtr, u32>,
    protected: Vec<u32>,
}

pub struct Allocator {
    base: GuestPtr,
    end: GuestPtr,
    first: GuestPtr,
    bump: GuestPtr,
    meta: Window,
    pages: u32,
    bits: u32,
    stacks: u32,
    runs: [(GuestPtr, GuestPtr); SMALL_CLASSES],
    spill: [Vec<GuestPtr>; SMALL_CLASSES],
    carved: [u64; SMALL_CLASSES],
    large_free: BTreeMap<GuestPtr, u32>,
    large_live: HashMap<GuestPtr, u32>,
    protected: Vec<u32>,
}

impl AllocImage {
    pub fn high_water(&self) -> GuestPtr {
        self.bump
    }
}

impl Allocator {
    pub fn new(base: GuestPtr, end: GuestPtr, mem: &mut Memory) -> Self {
        let span = end - base;
        let pages = PAGE;
        let bits = pages + page_round(span / PAGE);
        let stacks = bits + page_round(span / ALIGN / 8);
        let first = base + stacks + page_round(GUEST_CLASSES as u32 * (STACK_CAP * 4));
        let meta = mem.window(base, first - base);
        Self {
            base,
            end,
            first,
            bump: first,
            meta,
            pages,
            bits,
            stacks,
            runs: [(0, 0); SMALL_CLASSES],
            spill: Default::default(),
            carved: [0; SMALL_CLASSES],
            large_free: BTreeMap::new(),
            large_live: HashMap::new(),
            protected: Vec::new(),
        }
    }

    pub fn image(&self) -> AllocImage {
        AllocImage {
            base: self.base,
            end: self.end,
            first: self.first,
            bump: self.bump,
            pages: self.pages,
            bits: self.bits,
            stacks: self.stacks,
            runs: self.runs,
            spill: self.spill.clone(),
            carved: self.carved,
            large_free: self.large_free.clone(),
            large_live: self.large_live.clone(),
            protected: self.protected.clone(),
        }
    }

    pub fn from_image(i: AllocImage, mem: &mut Memory) -> Self {
        let meta = mem.window(i.base, i.first - i.base);
        Self {
            base: i.base,
            end: i.end,
            first: i.first,
            bump: i.bump,
            meta,
            pages: i.pages,
            bits: i.bits,
            stacks: i.stacks,
            runs: i.runs,
            spill: i.spill,
            carved: i.carved,
            large_free: i.large_free,
            large_live: i.large_live,
            protected: i.protected,
        }
    }

    pub fn base(&self) -> GuestPtr {
        self.base
    }

    pub fn high_water(&self) -> GuestPtr {
        self.bump
    }

    pub fn guest_heap(&self) -> GuestHeap {
        GuestHeap {
            base: self.base,
            span: self.end - self.base,
            pages: self.base + self.pages,
            bits: self.base + self.bits,
            stacks: self.base + self.stacks,
        }
    }

    pub fn contains(&self, p: GuestPtr) -> bool {
        p >= self.base && p < self.end
    }

    fn mark(&self, p: GuestPtr) -> u8 {
        self.meta.read_u8(self.pages + ((p - self.base) >> 12))
    }

    fn set_mark(&mut self, p: GuestPtr, v: u8) {
        let at = self.pages + ((p - self.base) >> 12);
        let old = self.meta.read_u8(at);
        self.meta.write_u8(at, (old & PROTECTED) | v);
    }

    fn live_slot(&self, p: GuestPtr) -> (u32, u32) {
        let g = (p - self.base) >> 4;
        (self.bits + (g >> 5) * 4, 1 << (g & 31))
    }

    fn live(&self, p: GuestPtr) -> bool {
        let (at, bit) = self.live_slot(p);
        self.meta.read_u32(at) & bit != 0
    }

    fn set_live(&mut self, p: GuestPtr, on: bool) {
        let (at, bit) = self.live_slot(p);
        let w = self.meta.read_u32(at);
        self.meta.write_u32(at, if on { w | bit } else { w & !bit });
    }

    fn count(&self, c: usize) -> u32 {
        self.meta.read_u32(c as u32 * 4)
    }

    fn set_count(&mut self, c: usize, n: u32) {
        self.meta.write_u32(c as u32 * 4, n);
    }

    fn slot(&self, c: usize, i: u32) -> u32 {
        self.stacks + ((c as u32) << STACK_SHIFT) + i * 4
    }

    fn bump_alloc(&mut self, size: u32) -> GuestPtr {
        let p = self.bump;
        let next = p
            .checked_add(size)
            .filter(|n| *n <= self.end)
            .unwrap_or_else(|| panic!("guest heap exhausted allocating {size:#x} bytes"));
        self.bump = next;
        p
    }

    fn carve(&mut self, c: usize) -> GuestPtr {
        let cs = class_size(c);
        self.carved[c] += 1;
        if cs >= PAGE {
            let p = self.bump_alloc(cs);
            self.set_mark(p, c as u8 + 1);
            return p;
        }
        if self.runs[c].0 == self.runs[c].1 {
            let page = self.bump_alloc(PAGE);
            self.set_mark(page, c as u8 + 1);
            self.runs[c] = (page, page + PAGE);
        }
        let p = self.runs[c].0;
        self.runs[c].0 = p + cs;
        p
    }

    fn take_small(&mut self, c: usize) -> GuestPtr {
        if c < GUEST_CLASSES {
            let n = self.count(c);
            if n > 0 {
                let p = self.meta.read_u32(self.slot(c, n - 1));
                self.set_count(c, n - 1);
                return p;
            }
        }
        match self.spill[c].pop() {
            Some(p) => p,
            None => self.carve(c),
        }
    }

    fn give_back(&mut self, c: usize, p: GuestPtr) {
        if c < GUEST_CLASSES {
            let n = self.count(c);
            if n < STACK_CAP {
                let at = self.slot(c, n);
                self.meta.write_u32(at, p);
                self.set_count(c, n + 1);
                return;
            }
        }
        self.spill[c].push(p);
    }

    fn small_class(&self, p: GuestPtr) -> Option<usize> {
        if p < self.first || p >= self.bump {
            return None;
        }
        let v = self.mark(p) & !PROTECTED;
        if v == 0 || v as usize > SMALL_CLASSES {
            return None;
        }
        let c = v as usize - 1;
        if (p - self.base) & (class_size(c).min(PAGE) - 1) != 0 || !self.live(p) {
            return None;
        }
        Some(c)
    }

    pub fn alloc(&mut self, size: u32) -> GuestPtr {
        let req = size.max(1);
        if let Some(c) = class_of(req) {
            let p = self.take_small(c);
            self.set_live(p, true);
            return p;
        }
        let cs = page_round(req);
        let found = self.large_free.iter().find(|(_, s)| **s >= cs).map(|(p, s)| (*p, *s));
        let p = match found {
            Some((p, s)) => {
                self.large_free.remove(&p);
                if s > cs {
                    self.large_free.insert(p + cs, s - cs);
                }
                p
            }
            None => self.bump_alloc(cs),
        };
        self.large_live.insert(p, cs);
        self.set_mark(p, LARGE_MARK);
        p
    }

    pub fn free(&mut self, p: GuestPtr) -> bool {
        if let Some(c) = self.small_class(p) {
            self.set_live(p, false);
            self.give_back(c, p);
            return true;
        }
        let Some(cs) = self.large_live.remove(&p) else {
            return false;
        };
        self.set_mark(p, 0);
        let mut start = p;
        let mut size = cs;
        if let Some((&prev, &ps)) = self.large_free.range(..p).next_back() {
            if prev + ps == p {
                self.large_free.remove(&prev);
                start = prev;
                size += ps;
            }
        }
        if let Some(&ns) = self.large_free.get(&(start + size)) {
            self.large_free.remove(&(start + size));
            size += ns;
        }
        self.large_free.insert(start, size);
        true
    }

    pub fn capacity_of(&self, p: GuestPtr) -> Option<u32> {
        match self.small_class(p) {
            Some(c) => Some(class_size(c)),
            None => self.large_live.get(&p).copied(),
        }
    }

    pub fn size_of(&self, p: GuestPtr) -> Option<u32> {
        self.capacity_of(p)
    }

    pub fn used_bytes(&self) -> u64 {
        let small: u64 = (0..SMALL_CLASSES)
            .map(|c| {
                let idle = self.spill[c].len() as u64 + if c < GUEST_CLASSES { self.count(c) as u64 } else { 0 };
                (self.carved[c] - idle) * class_size(c) as u64
            })
            .sum();
        small + self.large_live.values().map(|v| *v as u64).sum::<u64>()
    }

    pub fn used_blocks(&self) -> u64 {
        let small: u64 = (0..SMALL_CLASSES)
            .map(|c| {
                let idle = self.spill[c].len() as u64 + if c < GUEST_CLASSES { self.count(c) as u64 } else { 0 };
                self.carved[c] - idle
            })
            .sum();
        small + self.large_live.len() as u64
    }

    pub fn issued_bytes(&self) -> u64 {
        (self.bump - self.first) as u64
    }

    pub fn was_issued(&self, p: GuestPtr) -> bool {
        p >= self.first && p < self.bump
    }

    pub fn is_live(&self, p: GuestPtr) -> bool {
        self.capacity_of(p).is_some()
    }

    pub fn set_protected(&mut self, ranges: &[(GuestPtr, GuestPtr)]) {
        for i in std::mem::take(&mut self.protected) {
            let at = self.pages + i;
            let v = self.meta.read_u8(at);
            self.meta.write_u8(at, v & !PROTECTED);
        }
        for &(s, e) in ranges {
            let s = s.max(self.base);
            let e = e.min(self.end);
            let mut p = s & !(PAGE - 1);
            while p < e {
                let i = (p - self.base) >> 12;
                let at = self.pages + i;
                let v = self.meta.read_u8(at);
                if v & PROTECTED == 0 {
                    self.meta.write_u8(at, v | PROTECTED);
                    self.protected.push(i);
                }
                p += PAGE;
            }
        }
    }
}

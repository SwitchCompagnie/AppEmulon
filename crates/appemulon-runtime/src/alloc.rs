use appemulon_cpu::GuestPtr;
use std::collections::{BTreeMap, HashMap};

const ALIGN: u32 = 16;
const SMALL_CLASSES: usize = 13;

pub struct Allocator {
    base: GuestPtr,
    end: GuestPtr,
    bump: GuestPtr,
    small_free: [Vec<GuestPtr>; SMALL_CLASSES],
    large_free: BTreeMap<GuestPtr, u32>,
    live: HashMap<GuestPtr, u32>,
    requested: HashMap<GuestPtr, u32>,
}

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

impl Allocator {
    pub fn new(base: GuestPtr, end: GuestPtr) -> Self {
        Self {
            base,
            end,
            bump: base,
            small_free: Default::default(),
            large_free: BTreeMap::new(),
            live: HashMap::new(),
            requested: HashMap::new(),
        }
    }

    pub fn contains(&self, p: GuestPtr) -> bool {
        p >= self.base && p < self.end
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

    pub fn alloc(&mut self, size: u32) -> GuestPtr {
        let req = size.max(1);
        let p = match class_of(req) {
            Some(c) => {
                let cs = class_size(c);
                let p = self.small_free[c].pop().unwrap_or_else(|| self.bump_alloc(cs));
                self.live.insert(p, cs);
                p
            }
            None => {
                let cs = (req + 0xfff) & !0xfff;
                let found = self
                    .large_free
                    .iter()
                    .find(|(_, s)| **s >= cs)
                    .map(|(p, s)| (*p, *s));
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
                self.live.insert(p, cs);
                p
            }
        };
        self.requested.insert(p, req);
        p
    }

    pub fn free(&mut self, p: GuestPtr) -> bool {
        let Some(cs) = self.live.remove(&p) else {
            return false;
        };
        self.requested.remove(&p);
        match class_of(cs) {
            Some(c) if class_size(c) == cs => self.small_free[c].push(p),
            _ => {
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
            }
        }
        true
    }

    pub fn capacity_of(&self, p: GuestPtr) -> Option<u32> {
        self.live.get(&p).copied()
    }

    pub fn size_of(&self, p: GuestPtr) -> Option<u32> {
        self.requested.get(&p).copied()
    }

    pub fn used_bytes(&self) -> u64 {
        self.live.values().map(|v| *v as u64).sum()
    }

    pub fn was_issued(&self, p: GuestPtr) -> bool {
        p >= self.base && p < self.bump
    }

    pub fn is_live(&self, p: GuestPtr) -> bool {
        self.live.contains_key(&p)
    }

    pub fn set_requested(&mut self, p: GuestPtr, size: u32) {
        self.requested.insert(p, size);
    }
}

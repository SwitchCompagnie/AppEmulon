use crate::memory::{Memory, PAGE_SHIFT, PAGE_SIZE};
use crate::NULL_PAGE_SIZE;

pub const PERM_READ: u32 = 1;
pub const PERM_WRITE: u32 = 2;
pub const PERM_EXEC: u32 = 4;
const PERMS: u32 = PERM_READ | PERM_WRITE | PERM_EXEC;
pub const MAPPED: u32 = 8;
pub const WATCH: u32 = 16;
const OFFSET_MASK: u32 = PAGE_SIZE - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Fetch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemFault {
    pub addr: u32,
    pub size: u8,
    pub access: Access,
    pub unmapped: bool,
}

impl MemFault {
    pub fn kind(&self) -> &'static str {
        match (self.access, self.unmapped) {
            (Access::Read, true) => "READ_UNMAPPED",
            (Access::Write, true) => "WRITE_UNMAPPED",
            (Access::Fetch, true) => "FETCH_UNMAPPED",
            (Access::Read, false) => "READ_PROT",
            (Access::Write, false) => "WRITE_PROT",
            (Access::Fetch, false) => "FETCH_PROT",
        }
    }

    pub fn is_write(&self) -> bool {
        self.access == Access::Write
    }
}

pub struct GuestMem {
    base: *mut u8,
    pages: Box<[u32]>,
    journal: Option<Vec<(u32, u8)>>,
    pub watch_hits: Vec<(u32, u32)>,
    #[cfg(test)]
    pub on_access: Option<Box<dyn FnMut()>>,
}

impl GuestMem {
    pub fn new(mem: &mut Memory) -> Self {
        let count = (mem.size() >> PAGE_SHIFT) as usize;
        let first = (NULL_PAGE_SIZE >> PAGE_SHIFT) as usize;
        let pages = (0..count)
            .map(|p| if p < first { 0 } else { ((mem.physical_page(p as u32)) << PAGE_SHIFT) | MAPPED | PERMS })
            .collect();
        GuestMem {
            base: mem.host_ptr_mut(0),
            pages,
            journal: None,
            watch_hits: Vec::new(),
            #[cfg(test)]
            on_access: None,
        }
    }

    pub fn remap(&mut self, mem: &Memory, pages: &[u32]) {
        for &p in pages {
            if let Some(e) = self.pages.get_mut(p as usize) {
                if *e & MAPPED != 0 {
                    *e = (mem.physical_page(p) << PAGE_SHIFT) | (*e & OFFSET_MASK);
                }
            }
        }
    }

    pub fn protect(&mut self, addr: u32, size: u32, prot: u32) -> bool {
        if size == 0 {
            return true;
        }
        if addr & OFFSET_MASK != 0 || size & OFFSET_MASK != 0 || prot & !PERMS != 0 {
            return false;
        }
        let first = (addr >> PAGE_SHIFT) as usize;
        let last = first + (size >> PAGE_SHIFT) as usize;
        if last > self.pages.len() || self.pages[first..last].iter().any(|e| e & MAPPED == 0) {
            return false;
        }
        for e in &mut self.pages[first..last] {
            *e = (*e & !PERMS) | prot;
        }
        true
    }

    #[cfg(target_arch = "x86_64")]
    pub fn host_base(&self) -> *mut u8 {
        self.base
    }

    #[cfg(target_arch = "x86_64")]
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn entry(&self, page: u32) -> u32 {
        self.pages.get(page as usize).copied().unwrap_or(0)
    }

    #[cfg(target_arch = "x86_64")]
    pub fn poke(&mut self, addr: u32, v: u8) {
        if let Some(p) = self.host(addr) {
            unsafe { p.write(v) };
        }
    }

    #[cfg(target_arch = "x86_64")]
    pub fn journaling(&self) -> bool {
        self.journal.is_some()
    }

    #[cfg(target_arch = "x86_64")]
    #[cfg(test)]
    pub fn probed(&self) -> bool {
        self.on_access.is_some()
    }

    #[cfg(target_arch = "x86_64")]
    #[cfg(not(test))]
    pub fn probed(&self) -> bool {
        false
    }

    #[cfg(target_arch = "x86_64")]
    pub fn set_watch(&mut self, page: u32, on: bool) {
        if let Some(e) = self.pages.get_mut(page as usize) {
            if *e & MAPPED != 0 {
                *e = if on { *e | WATCH } else { *e & !WATCH };
            }
        }
    }

    #[inline(always)]
    fn fast(&self, addr: u32, len: u32, need: u32) -> Option<*mut u8> {
        let e = *self.pages.get((addr >> PAGE_SHIFT) as usize)?;
        let deny = if need == PERM_WRITE { WATCH } else { 0 };
        if e & (need | deny) == need && (addr & OFFSET_MASK) + len <= PAGE_SIZE {
            Some(unsafe { self.base.add(((e & !OFFSET_MASK) | (addr & OFFSET_MASK)) as usize) })
        } else {
            None
        }
    }

    fn host(&self, addr: u32) -> Option<*mut u8> {
        let e = *self.pages.get((addr >> PAGE_SHIFT) as usize)?;
        (e & MAPPED != 0).then(|| unsafe { self.base.add(((e & !OFFSET_MASK) | (addr & OFFSET_MASK)) as usize) })
    }

    fn check(&self, addr: u32, len: u32, need: u32, access: Access) -> Result<(), MemFault> {
        let fault = |at: u32, e: u32| MemFault { addr: at, size: len as u8, access, unmapped: e & MAPPED == 0 };
        let first = self.pages.get((addr >> PAGE_SHIFT) as usize).copied().unwrap_or(0);
        if first & need != need {
            return Err(fault(addr, first));
        }
        if (addr & OFFSET_MASK) + len > PAGE_SIZE {
            let next = (addr | OFFSET_MASK).wrapping_add(1);
            let second = self.pages.get((next >> PAGE_SHIFT) as usize).copied().unwrap_or(0);
            if second & need != need {
                return Err(fault(next, second));
            }
        }
        Ok(())
    }

    pub fn check_write(&self, addr: u32, len: u32) -> Result<(), MemFault> {
        self.check(addr, len, PERM_WRITE, Access::Write)
    }

    #[inline(always)]
    fn touched(&mut self) {
        #[cfg(test)]
        if let Some(f) = &mut self.on_access {
            f();
        }
    }

    fn read_slow(&self, addr: u32, len: u32, need: u32, access: Access) -> Result<u64, MemFault> {
        self.check(addr, len, need, access)?;
        let mut v = 0u64;
        for i in 0..len {
            let p = self.host(addr.wrapping_add(i)).expect("checked guest page");
            v |= (unsafe { p.read() } as u64) << (8 * i);
        }
        Ok(v)
    }

    #[inline(always)]
    fn read(&mut self, addr: u32, len: u32) -> Result<u64, MemFault> {
        self.touched();
        match self.fast(addr, len, PERM_READ) {
            Some(p) => Ok(unsafe {
                match len {
                    1 => p.read() as u64,
                    2 => u16::from_le(p.cast::<u16>().read_unaligned()) as u64,
                    4 => u32::from_le(p.cast::<u32>().read_unaligned()) as u64,
                    _ => u64::from_le(p.cast::<u64>().read_unaligned()),
                }
            }),
            None => self.read_slow(addr, len, PERM_READ, Access::Read),
        }
    }

    #[inline(always)]
    fn write(&mut self, addr: u32, len: u32, v: u64) -> Result<(), MemFault> {
        self.touched();
        if self.journal.is_some() {
            return self.write_slow(addr, len, v);
        }
        match self.fast(addr, len, PERM_WRITE) {
            Some(p) => unsafe {
                match len {
                    1 => p.write(v as u8),
                    2 => p.cast::<u16>().write_unaligned((v as u16).to_le()),
                    4 => p.cast::<u32>().write_unaligned((v as u32).to_le()),
                    _ => p.cast::<u64>().write_unaligned(v.to_le()),
                }
                Ok(())
            },
            None => self.write_slow(addr, len, v),
        }
    }

    fn write_slow(&mut self, addr: u32, len: u32, v: u64) -> Result<(), MemFault> {
        self.check(addr, len, PERM_WRITE, Access::Write)?;
        let last = addr.wrapping_add(len - 1);
        if (self.entry(addr >> PAGE_SHIFT) | self.entry(last >> PAGE_SHIFT)) & WATCH != 0 {
            self.watch_hits.push((addr, len));
        }
        for i in 0..len {
            let at = addr.wrapping_add(i);
            let p = self.host(at).expect("checked guest page");
            unsafe {
                if let Some(j) = &mut self.journal {
                    j.push((at, p.read()));
                }
                p.write((v >> (8 * i)) as u8);
            }
        }
        Ok(())
    }

    pub fn read8(&mut self, addr: u32) -> Result<u32, MemFault> {
        self.read(addr, 1).map(|v| v as u32)
    }

    pub fn read16(&mut self, addr: u32) -> Result<u32, MemFault> {
        self.read(addr, 2).map(|v| v as u32)
    }

    pub fn read32(&mut self, addr: u32) -> Result<u32, MemFault> {
        self.read(addr, 4).map(|v| v as u32)
    }

    pub fn read64(&mut self, addr: u32) -> Result<u64, MemFault> {
        self.read(addr, 8)
    }

    pub fn write8(&mut self, addr: u32, v: u32) -> Result<(), MemFault> {
        self.write(addr, 1, v as u64)
    }

    pub fn write16(&mut self, addr: u32, v: u32) -> Result<(), MemFault> {
        self.write(addr, 2, v as u64)
    }

    pub fn write32(&mut self, addr: u32, v: u32) -> Result<(), MemFault> {
        self.write(addr, 4, v as u64)
    }

    pub fn write64(&mut self, addr: u32, v: u64) -> Result<(), MemFault> {
        self.write(addr, 8, v)
    }

    #[inline(always)]
    pub fn fetch32(&self, addr: u32) -> Result<u32, MemFault> {
        match self.fast(addr, 4, PERM_EXEC) {
            Some(p) => Ok(u32::from_le(unsafe { p.cast::<u32>().read_unaligned() })),
            None => self.read_slow(addr, 4, PERM_EXEC, Access::Fetch).map(|v| v as u32),
        }
    }

    #[inline(always)]
    pub fn fetch16(&self, addr: u32) -> Result<u32, MemFault> {
        match self.fast(addr, 2, PERM_EXEC) {
            Some(p) => Ok(u16::from_le(unsafe { p.cast::<u16>().read_unaligned() }) as u32),
            None => self.read_slow(addr, 2, PERM_EXEC, Access::Fetch).map(|v| v as u32),
        }
    }

    pub fn peek(&self, addr: u32) -> Option<u8> {
        self.host(addr).map(|p| unsafe { p.read() })
    }

    pub fn start_journal(&mut self) {
        match &mut self.journal {
            Some(j) => j.clear(),
            None => self.journal = Some(Vec::new()),
        }
    }

    pub fn journal(&self) -> &[(u32, u8)] {
        self.journal.as_deref().unwrap_or(&[])
    }

    pub fn undo_journal(&mut self) {
        if let Some(j) = self.journal.take() {
            for &(at, old) in j.iter().rev() {
                if let Some(p) = self.host(at) {
                    unsafe { p.write(old) };
                }
            }
            self.journal = Some(j);
        }
    }

    pub fn stop_journal(&mut self) {
        self.journal = None;
    }
}

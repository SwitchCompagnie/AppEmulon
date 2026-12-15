#[cfg(jit)]
mod exec;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
use windows as sys;

#[cfg(jit)]
pub use exec::ExecMem;

use std::sync::atomic::{AtomicU64, Ordering};

pub const CHUNK_SHIFT: u32 = 16;
pub const CHUNK: usize = 1 << CHUNK_SHIFT;

pub struct Region {
    ptr: *mut u8,
    len: usize,
    committed: Box<[AtomicU64]>,
    slot: Option<usize>,
}

unsafe impl Send for Region {}
unsafe impl Sync for Region {}

impl Region {
    pub fn reserve(len: usize) -> Region {
        let len = len.div_ceil(CHUNK) * CHUNK;
        let chunks = len / CHUNK;
        let committed: Box<[AtomicU64]> = (0..chunks.div_ceil(64)).map(|_| AtomicU64::new(0)).collect();
        let (ptr, lazy) = sys::reserve(len);
        let mut region = Region { ptr, len, committed, slot: None };
        if lazy {
            region.slot = sys::register(ptr, len, region.committed.as_ptr());
            if region.slot.is_none() {
                region.commit_all();
            }
        }
        region
    }

    fn commit_all(&self) {
        sys::commit(self.ptr, self.len);
        for w in self.committed.iter() {
            w.store(u64::MAX, Ordering::Relaxed);
        }
    }

    pub fn ptr(&self) -> *mut u8 {
        self.ptr
    }

    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn ensure(&self, offset: usize, len: usize) {
        if len == 0 || !sys::LAZY {
            return;
        }
        let first = offset >> CHUNK_SHIFT;
        let last = (offset + len - 1) >> CHUNK_SHIFT;
        for c in first..=last {
            if self.committed[c / 64].load(Ordering::Relaxed) & (1 << (c % 64)) == 0 {
                self.commit_chunk(c);
            }
        }
    }

    #[cold]
    fn commit_chunk(&self, c: usize) {
        sys::commit(unsafe { self.ptr.add(c * CHUNK) }, CHUNK);
        self.committed[c / 64].fetch_or(1 << (c % 64), Ordering::Relaxed);
    }

    pub fn committed_bytes(&self) -> usize {
        if !sys::LAZY {
            return self.len;
        }
        self.committed.iter().map(|w| w.load(Ordering::Relaxed).count_ones() as usize).sum::<usize>() * CHUNK
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        if let Some(slot) = self.slot.take() {
            sys::unregister(slot);
        }
        sys::release(self.ptr, self.len);
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod apple;
#[cfg(all(unix, not(target_os = "macos"), target_arch = "aarch64"))]
mod cache;
#[cfg(all(unix, not(all(target_os = "macos", target_arch = "aarch64"))))]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use apple::Map;
#[cfg(all(unix, not(all(target_os = "macos", target_arch = "aarch64"))))]
use unix::Map;
#[cfg(windows)]
use windows::Map;

const COMMIT_STEP: usize = 1 << 20;

pub struct ExecMem {
    map: Map,
    len: usize,
    committed: usize,
}

unsafe impl Send for ExecMem {}

impl ExecMem {
    pub fn new(len: usize) -> Option<ExecMem> {
        Some(ExecMem { map: Map::new(len)?, len, committed: 0 })
    }

    pub fn rx(&self) -> *const u8 {
        self.map.rx()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn committed(&self) -> usize {
        self.committed
    }

    pub fn write(&mut self, offset: usize, bytes: &[u8]) {
        let end = offset + bytes.len();
        assert!(end <= self.len, "code cache write past its end");
        if end > self.committed {
            let upto = end.next_multiple_of(COMMIT_STEP).min(self.len);
            self.map.commit(self.committed, upto - self.committed);
            self.committed = upto;
        }
        self.map.begin_write(offset, bytes.len());
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.map.rw().add(offset), bytes.len()) };
        self.map.end_write(offset, bytes.len());
    }
}

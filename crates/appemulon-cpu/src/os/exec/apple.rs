use crate::os::sys::{mmap, munmap, MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_EXEC, PROT_READ, PROT_WRITE};
use std::ffi::{c_int, c_void};

const MAP_JIT: i32 = 0x800;

extern "C" {
    fn pthread_jit_write_protect_np(enabled: c_int);
    fn sys_icache_invalidate(start: *mut c_void, len: usize);
}

pub struct Map {
    base: *mut u8,
    len: usize,
}

impl Map {
    pub fn new(len: usize) -> Option<Map> {
        let p = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS | MAP_JIT, -1, 0) };
        (p != MAP_FAILED).then(|| Map { base: p.cast(), len })
    }

    pub fn rw(&self) -> *mut u8 {
        self.base
    }

    pub fn rx(&self) -> *const u8 {
        self.base
    }

    pub fn commit(&self, _offset: usize, _len: usize) {}

    pub fn begin_write(&self, _offset: usize, _len: usize) {
        unsafe { pthread_jit_write_protect_np(0) };
    }

    pub fn end_write(&self, offset: usize, len: usize) {
        unsafe {
            pthread_jit_write_protect_np(1);
            sys_icache_invalidate(self.base.add(offset).cast(), len);
        }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        unsafe {
            munmap(self.base.cast(), self.len);
        }
    }
}

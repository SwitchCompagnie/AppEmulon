use std::ffi::c_void;
use std::sync::atomic::AtomicU64;

pub const LAZY: bool = false;

pub const PROT_READ: i32 = 1;
pub const PROT_WRITE: i32 = 2;
#[cfg(jit)]
pub const PROT_EXEC: i32 = 4;
pub const MAP_PRIVATE: i32 = 0x02;
#[cfg(target_os = "macos")]
pub const MAP_ANONYMOUS: i32 = 0x1000;
#[cfg(not(target_os = "macos"))]
pub const MAP_ANONYMOUS: i32 = 0x20;
#[cfg(target_os = "macos")]
const MAP_NORESERVE: i32 = 0x40;
#[cfg(not(target_os = "macos"))]
const MAP_NORESERVE: i32 = 0x4000;
pub const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

extern "C" {
    pub fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: isize) -> *mut c_void;
    pub fn munmap(addr: *mut c_void, len: usize) -> i32;
}

pub fn reserve(len: usize) -> (*mut u8, bool) {
    let p = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0) };
    assert!(p != MAP_FAILED, "cannot reserve {len:#x} bytes of address space");
    (p.cast(), false)
}

pub fn register(_ptr: *mut u8, _len: usize, _bits: *const AtomicU64) -> Option<usize> {
    None
}

pub fn unregister(_slot: usize) {}

pub fn commit(_ptr: *mut u8, _len: usize) {}

pub fn release(ptr: *mut u8, len: usize) {
    unsafe {
        munmap(ptr.cast(), len);
    }
}

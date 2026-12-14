use std::ffi::c_void;
use std::sync::atomic::AtomicU64;

pub const LAZY: bool = false;

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const PROT_EXEC: i32 = 4;
const MAP_SHARED: i32 = 0x01;
const MAP_PRIVATE: i32 = 0x02;
#[cfg(target_os = "macos")]
const MAP_ANONYMOUS: i32 = 0x1000;
#[cfg(not(target_os = "macos"))]
const MAP_ANONYMOUS: i32 = 0x20;
#[cfg(target_os = "macos")]
const MAP_NORESERVE: i32 = 0x40;
#[cfg(not(target_os = "macos"))]
const MAP_NORESERVE: i32 = 0x4000;
#[cfg(any(target_os = "linux", target_os = "android"))]
const SYS_MEMFD_CREATE: i64 = 319;
const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
    fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    fn ftruncate(fd: i32, len: i64) -> i32;
    fn close(fd: i32) -> i32;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn syscall(number: i64, ...) -> i64;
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

pub struct ExecHandle {
    dual: bool,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn shared_file(len: usize) -> Option<i32> {
    let name = b"appemulon-jit\0";
    let fd = unsafe { syscall(SYS_MEMFD_CREATE, name.as_ptr(), 1u32) } as i32;
    if fd < 0 {
        return None;
    }
    if unsafe { ftruncate(fd, len as i64) } != 0 {
        unsafe { close(fd) };
        return None;
    }
    Some(fd)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn shared_file(_len: usize) -> Option<i32> {
    None
}

pub fn exec_map(len: usize) -> Option<(*mut u8, *mut u8, ExecHandle)> {
    unsafe {
        if let Some(fd) = shared_file(len) {
            let rw = mmap(std::ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
            let rx = mmap(std::ptr::null_mut(), len, PROT_READ | PROT_EXEC, MAP_SHARED, fd, 0);
            close(fd);
            if rw != MAP_FAILED && rx != MAP_FAILED {
                return Some((rw.cast(), rx.cast(), ExecHandle { dual: true }));
            }
            if rw != MAP_FAILED {
                munmap(rw, len);
            }
            if rx != MAP_FAILED {
                munmap(rx, len);
            }
        }
        let p = mmap(std::ptr::null_mut(), len, PROT_READ | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if p == MAP_FAILED {
            return None;
        }
        Some((p.cast(), p.cast(), ExecHandle { dual: false }))
    }
}

pub fn exec_commit(_h: &ExecHandle, _rw: *mut u8, _offset: usize, _len: usize) {}

fn page_span(rx: *mut u8, offset: usize, len: usize) -> (*mut c_void, usize) {
    let start = (rx as usize + offset) & !0xfff;
    let end = (rx as usize + offset + len + 0xfff) & !0xfff;
    (start as *mut c_void, end - start)
}

pub fn exec_begin_write(h: &ExecHandle, rx: *mut u8, offset: usize, len: usize) {
    if !h.dual {
        let (p, n) = page_span(rx, offset, len);
        let ok = unsafe { mprotect(p, n, PROT_READ | PROT_WRITE) } == 0;
        assert!(ok, "cannot make the code cache writable");
    }
}

pub fn exec_end_write(h: &ExecHandle, rx: *mut u8, offset: usize, len: usize) {
    if !h.dual {
        let (p, n) = page_span(rx, offset, len);
        let ok = unsafe { mprotect(p, n, PROT_READ | PROT_EXEC) } == 0;
        assert!(ok, "cannot make the code cache executable");
    }
}

pub fn exec_unmap(h: &ExecHandle, rw: *mut u8, rx: *mut u8, len: usize) {
    unsafe {
        munmap(rx.cast(), len);
        if h.dual {
            munmap(rw.cast(), len);
        }
    }
}

use crate::os::sys::{mmap, munmap, MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_EXEC, PROT_READ, PROT_WRITE};
use std::ffi::c_void;

extern "C" {
    fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    fn getpagesize() -> i32;
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod shared {
    use super::*;

    const MAP_SHARED: i32 = 0x01;
    const MFD_CLOEXEC: u32 = 1;
    #[cfg(target_arch = "x86_64")]
    const SYS_MEMFD_CREATE: isize = 319;
    #[cfg(target_arch = "aarch64")]
    const SYS_MEMFD_CREATE: isize = 279;

    extern "C" {
        fn ftruncate(fd: i32, len: isize) -> i32;
        fn close(fd: i32) -> i32;
        fn syscall(number: isize, ...) -> isize;
    }

    fn view(fd: i32, len: usize, prot: i32) -> Option<*mut u8> {
        let p = unsafe { mmap(std::ptr::null_mut(), len, prot, MAP_SHARED, fd, 0) };
        (p != MAP_FAILED).then_some(p.cast())
    }

    pub fn views(len: usize) -> Option<(*mut u8, *mut u8)> {
        let fd = unsafe { syscall(SYS_MEMFD_CREATE, c"appemulon-jit".as_ptr(), MFD_CLOEXEC) } as i32;
        if fd < 0 {
            return None;
        }
        let sized = unsafe { ftruncate(fd, len as isize) } == 0;
        let rw = if sized { view(fd, len, PROT_READ | PROT_WRITE) } else { None };
        let rx = rw.and_then(|_| view(fd, len, PROT_READ | PROT_EXEC));
        unsafe { close(fd) };
        match (rw, rx) {
            (Some(rw), Some(rx)) => Some((rw, rx)),
            (Some(rw), None) => {
                unsafe { munmap(rw.cast(), len) };
                None
            }
            _ => None,
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod shared {
    pub fn views(_len: usize) -> Option<(*mut u8, *mut u8)> {
        None
    }
}

pub struct Map {
    rw: *mut u8,
    rx: *mut u8,
    len: usize,
    page: usize,
}

fn page_span(start: usize, len: usize, page: usize) -> (usize, usize) {
    let first = start & !(page - 1);
    (first, (start + len).next_multiple_of(page) - first)
}

impl Map {
    pub fn new(len: usize) -> Option<Map> {
        Map::dual(len).or_else(|| Map::single(len))
    }

    fn dual(len: usize) -> Option<Map> {
        let (rw, rx) = shared::views(len)?;
        Some(Map { rw, rx, len, page: 0 })
    }

    fn single(len: usize) -> Option<Map> {
        let p = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) };
        (p != MAP_FAILED).then(|| Map { rw: p.cast(), rx: p.cast(), len, page: unsafe { getpagesize() } as usize })
    }

    pub fn rw(&self) -> *mut u8 {
        self.rw
    }

    pub fn rx(&self) -> *const u8 {
        self.rx
    }

    pub fn commit(&self, _offset: usize, _len: usize) {}

    fn protect(&self, offset: usize, len: usize, prot: i32) {
        if self.rw == self.rx {
            let (at, n) = page_span(self.rx as usize + offset, len, self.page);
            let ok = unsafe { mprotect(at as *mut c_void, n, PROT_READ | prot) } == 0;
            assert!(ok, "cannot change the protection of the code cache");
        }
    }

    pub fn begin_write(&self, offset: usize, len: usize) {
        self.protect(offset, len, PROT_WRITE);
    }

    pub fn end_write(&self, offset: usize, len: usize) {
        self.protect(offset, len, PROT_EXEC);
        #[cfg(target_arch = "aarch64")]
        super::cache::sync(unsafe { self.rx.add(offset) }, len);
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        unsafe {
            munmap(self.rx.cast(), self.len);
            if self.rw != self.rx {
                munmap(self.rw.cast(), self.len);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_changes_cover_whole_host_pages() {
        for page in [0x1000, 0x4000, 0x10000] {
            let base = page * 7;
            assert_eq!(page_span(base, 4, page), (base, page));
            assert_eq!(page_span(base + page - 4, 4, page), (base, page));
            assert_eq!(page_span(base + page - 4, 5, page), (base, 2 * page));
            assert_eq!(page_span(base + 8, 2 * page, page), (base, 3 * page));
        }
        assert_eq!(page_span(0x5000, 0x1000, 0x4000), (0x4000, 0x4000));
    }

    #[cfg(target_arch = "x86_64")]
    const RETURNS: [&[u8]; 2] = [&[0xb8, 1, 0, 0, 0, 0xc3], &[0xb8, 2, 0, 0, 0, 0xc3]];
    #[cfg(target_arch = "aarch64")]
    const RETURNS: [&[u8]; 2] = [&[0x20, 0, 0x80, 0x52, 0xc0, 0x03, 0x5f, 0xd6], &[0x40, 0, 0x80, 0x52, 0xc0, 0x03, 0x5f, 0xd6]];

    #[test]
    fn rewritten_code_runs_from_every_kind_of_mapping() {
        let len = 1 << 20;
        let offset = 0x3ffc;
        let single = Map::single(len).unwrap();
        for map in [Some(single), Map::dual(len)].into_iter().flatten() {
            for (k, code) in RETURNS.iter().cycle().take(6).enumerate() {
                map.begin_write(offset, code.len());
                unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), map.rw().add(offset), code.len()) };
                map.end_write(offset, code.len());
                let f: extern "C" fn() -> i32 = unsafe { std::mem::transmute(map.rx().add(offset)) };
                assert_eq!(f(), 1 + k as i32 % 2);
            }
        }
    }
}

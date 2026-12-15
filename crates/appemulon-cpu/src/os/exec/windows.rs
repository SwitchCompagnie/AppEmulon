use crate::os::sys::{VirtualAlloc, MEM_COMMIT, PAGE_READWRITE};
use std::ffi::c_void;

const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const SEC_RESERVE: u32 = 0x0400_0000;
const FILE_MAP_WRITE: u32 = 0x02;
const FILE_MAP_READ: u32 = 0x04;
const FILE_MAP_EXECUTE: u32 = 0x20;

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileMappingW(file: *mut c_void, attributes: *mut c_void, protect: u32, high: u32, low: u32, name: *const u16) -> *mut c_void;
    fn MapViewOfFile(mapping: *mut c_void, access: u32, high: u32, low: u32, size: usize) -> *mut c_void;
    fn UnmapViewOfFile(addr: *const c_void) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn FlushInstructionCache(process: *mut c_void, addr: *const c_void, size: usize) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
}

pub struct Map {
    rw: *mut u8,
    rx: *mut u8,
    handle: *mut c_void,
}

impl Map {
    pub fn new(len: usize) -> Option<Map> {
        unsafe {
            let invalid = usize::MAX as *mut c_void;
            let handle = CreateFileMappingW(invalid, std::ptr::null_mut(), PAGE_EXECUTE_READWRITE | SEC_RESERVE, (len as u64 >> 32) as u32, len as u32, std::ptr::null());
            if handle.is_null() {
                return None;
            }
            let rw = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, len);
            let rx = MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0, len);
            let map = Map { rw: rw.cast(), rx: rx.cast(), handle };
            (!rw.is_null() && !rx.is_null()).then_some(map)
        }
    }

    pub fn rw(&self) -> *mut u8 {
        self.rw
    }

    pub fn rx(&self) -> *const u8 {
        self.rx
    }

    pub fn commit(&self, offset: usize, len: usize) {
        let p = unsafe { VirtualAlloc(self.rw.add(offset).cast(), len, MEM_COMMIT, PAGE_READWRITE) };
        assert!(!p.is_null(), "cannot commit {len:#x} bytes of code cache");
    }

    pub fn begin_write(&self, _offset: usize, _len: usize) {}

    pub fn end_write(&self, offset: usize, len: usize) {
        unsafe {
            FlushInstructionCache(GetCurrentProcess(), self.rx.add(offset).cast(), len);
        }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        unsafe {
            for view in [self.rw, self.rx] {
                if !view.is_null() {
                    UnmapViewOfFile(view.cast());
                }
            }
            CloseHandle(self.handle);
        }
    }
}

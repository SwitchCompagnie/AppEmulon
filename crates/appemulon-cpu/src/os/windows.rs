use super::{CHUNK, CHUNK_SHIFT};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use std::sync::Once;

pub const LAZY: bool = true;

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
#[cfg(target_arch = "x86_64")]
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
#[cfg(target_arch = "x86_64")]
const SEC_RESERVE: u32 = 0x0400_0000;
#[cfg(target_arch = "x86_64")]
const FILE_MAP_WRITE: u32 = 0x02;
#[cfg(target_arch = "x86_64")]
const FILE_MAP_READ: u32 = 0x04;
#[cfg(target_arch = "x86_64")]
const FILE_MAP_EXECUTE: u32 = 0x20;
const ACCESS_VIOLATION: u32 = 0xC000_0005;
const CONTINUE_EXECUTION: i32 = -1;
const CONTINUE_SEARCH: i32 = 0;
const SLOTS: usize = 1024;

#[repr(C)]
struct ExceptionRecord {
    code: u32,
    flags: u32,
    record: *mut ExceptionRecord,
    address: *mut c_void,
    parameters: u32,
    information: [usize; 15],
}

#[repr(C)]
struct ExceptionPointers {
    record: *mut ExceptionRecord,
    context: *mut c_void,
}

type Handler = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;

#[link(name = "kernel32")]
extern "system" {
    fn VirtualAlloc(addr: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualFree(addr: *mut c_void, size: usize, kind: u32) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn CreateFileMappingW(file: *mut c_void, attributes: *mut c_void, protect: u32, high: u32, low: u32, name: *const u16) -> *mut c_void;
    #[cfg(target_arch = "x86_64")]
    fn MapViewOfFile(mapping: *mut c_void, access: u32, high: u32, low: u32, size: usize) -> *mut c_void;
    #[cfg(target_arch = "x86_64")]
    fn UnmapViewOfFile(addr: *const c_void) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn CloseHandle(handle: *mut c_void) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn FlushInstructionCache(process: *mut c_void, addr: *const c_void, size: usize) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn GetCurrentProcess() -> *mut c_void;
    fn AddVectoredExceptionHandler(first: u32, handler: Handler) -> *mut c_void;
}

struct Slot {
    base: AtomicUsize,
    len: AtomicUsize,
    bits: AtomicPtr<AtomicU64>,
}

const FREE: Slot = Slot { base: AtomicUsize::new(0), len: AtomicUsize::new(0), bits: AtomicPtr::new(std::ptr::null_mut()) };
static REGIONS: [Slot; SLOTS] = [FREE; SLOTS];
static INSTALL: Once = Once::new();

unsafe extern "system" fn on_fault(info: *mut ExceptionPointers) -> i32 {
    let rec = &*(*info).record;
    if rec.code != ACCESS_VIOLATION || rec.parameters < 2 {
        return CONTINUE_SEARCH;
    }
    let addr = rec.information[1];
    for slot in REGIONS.iter() {
        let base = slot.base.load(Ordering::Acquire);
        if base == 0 || addr < base || addr >= base + slot.len.load(Ordering::Acquire) {
            continue;
        }
        let chunk = (addr - base) >> CHUNK_SHIFT;
        let at = (base + (chunk << CHUNK_SHIFT)) as *mut c_void;
        if VirtualAlloc(at, CHUNK, MEM_COMMIT, PAGE_READWRITE).is_null() {
            return CONTINUE_SEARCH;
        }
        let bits = slot.bits.load(Ordering::Acquire);
        if !bits.is_null() {
            (*bits.add(chunk / 64)).fetch_or(1 << (chunk % 64), Ordering::Relaxed);
        }
        return CONTINUE_EXECUTION;
    }
    CONTINUE_SEARCH
}

pub fn reserve(len: usize) -> (*mut u8, bool) {
    let p = unsafe { VirtualAlloc(std::ptr::null_mut(), len, MEM_RESERVE, PAGE_NOACCESS) };
    assert!(!p.is_null(), "cannot reserve {len:#x} bytes of address space");
    (p.cast(), true)
}

pub fn register(ptr: *mut u8, len: usize, bits: *const AtomicU64) -> Option<usize> {
    INSTALL.call_once(|| unsafe {
        AddVectoredExceptionHandler(1, on_fault);
    });
    for (i, slot) in REGIONS.iter().enumerate() {
        if slot.base.load(Ordering::Acquire) == 0 && slot.len.compare_exchange(0, len, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            slot.bits.store(bits as *mut AtomicU64, Ordering::Release);
            slot.base.store(ptr as usize, Ordering::Release);
            return Some(i);
        }
    }
    None
}

pub fn unregister(slot: usize) {
    let s = &REGIONS[slot];
    s.base.store(0, Ordering::Release);
    s.bits.store(std::ptr::null_mut(), Ordering::Release);
    s.len.store(0, Ordering::Release);
}

pub fn commit(ptr: *mut u8, len: usize) {
    let p = unsafe { VirtualAlloc(ptr.cast(), len, MEM_COMMIT, PAGE_READWRITE) };
    assert!(!p.is_null(), "cannot commit {len:#x} bytes at {ptr:p}");
}

pub fn release(ptr: *mut u8, _len: usize) {
    unsafe {
        VirtualFree(ptr.cast(), 0, MEM_RELEASE);
    }
}

#[cfg(target_arch = "x86_64")]
pub struct ExecHandle(*mut c_void);

#[cfg(target_arch = "x86_64")]
pub fn exec_map(len: usize) -> Option<(*mut u8, *mut u8, ExecHandle)> {
    unsafe {
        let invalid = usize::MAX as *mut c_void;
        let h = CreateFileMappingW(invalid, std::ptr::null_mut(), PAGE_EXECUTE_READWRITE | SEC_RESERVE, (len as u64 >> 32) as u32, len as u32, std::ptr::null());
        if h.is_null() {
            return None;
        }
        let rw = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, len);
        let rx = MapViewOfFile(h, FILE_MAP_READ | FILE_MAP_EXECUTE, 0, 0, len);
        if rw.is_null() || rx.is_null() {
            if !rw.is_null() {
                UnmapViewOfFile(rw);
            }
            if !rx.is_null() {
                UnmapViewOfFile(rx);
            }
            CloseHandle(h);
            return None;
        }
        Some((rw.cast(), rx.cast(), ExecHandle(h)))
    }
}

#[cfg(target_arch = "x86_64")]
pub fn exec_commit(_h: &ExecHandle, rw: *mut u8, offset: usize, len: usize) {
    let p = unsafe { VirtualAlloc(rw.add(offset).cast(), len, MEM_COMMIT, PAGE_READWRITE) };
    assert!(!p.is_null(), "cannot commit {len:#x} bytes of code cache");
}

#[cfg(target_arch = "x86_64")]
pub fn exec_begin_write(_h: &ExecHandle, _rx: *mut u8, _offset: usize, _len: usize) {}

#[cfg(target_arch = "x86_64")]
pub fn exec_end_write(_h: &ExecHandle, rx: *mut u8, offset: usize, len: usize) {
    unsafe {
        FlushInstructionCache(GetCurrentProcess(), rx.add(offset).cast(), len);
    }
}

#[cfg(target_arch = "x86_64")]
pub fn exec_unmap(h: &ExecHandle, rw: *mut u8, rx: *mut u8, _len: usize) {
    unsafe {
        UnmapViewOfFile(rw.cast());
        UnmapViewOfFile(rx.cast());
        CloseHandle(h.0);
    }
}

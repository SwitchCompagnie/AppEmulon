use super::{CHUNK, CHUNK_SHIFT};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use std::sync::Once;

pub const LAZY: bool = true;

pub const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READWRITE: u32 = 0x04;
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
    pub fn VirtualAlloc(addr: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualFree(addr: *mut c_void, size: usize, kind: u32) -> i32;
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

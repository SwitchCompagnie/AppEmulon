use crate::abi::VaList;
use crate::libc::printf;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use libsqlite3_sys as ffi;
use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicU32, Ordering};

thread_local! {
    static ACTIVE: Cell<*mut Machine> = const { Cell::new(std::ptr::null_mut()) };
}

static NEXT_NAME: AtomicU32 = AtomicU32::new(0);

pub struct Active {
    prev: *mut Machine,
}

impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.with(|a| a.set(self.prev));
    }
}

pub fn enter(m: &mut Machine) -> Active {
    Active { prev: ACTIVE.with(|a| a.replace(m as *mut Machine)) }
}

pub fn machine<'a>() -> Option<&'a mut Machine> {
    let p = ACTIVE.with(|a| a.get());
    if p.is_null() {
        None
    } else {
        Some(unsafe { &mut *p })
    }
}

pub struct HostVfs {
    pub raw: Box<ffi::sqlite3_vfs>,
    pub name: CString,
}

#[repr(C)]
struct BridgeFile {
    base: ffi::sqlite3_file,
    file: GuestPtr,
    name: GuestPtr,
    busy: GuestPtr,
}

const VFS_OPEN: u32 = 24;
const VFS_DELETE: u32 = 28;
const VFS_ACCESS: u32 = 32;
const VFS_FULL_PATHNAME: u32 = 36;
const VFS_RANDOMNESS: u32 = 56;
const VFS_SLEEP: u32 = 60;
const VFS_CURRENT_TIME: u32 = 64;
const VFS_GET_LAST_ERROR: u32 = 68;
const VFS_CURRENT_TIME_INT64: u32 = 72;

static IO_METHODS: ffi::sqlite3_io_methods = ffi::sqlite3_io_methods {
    iVersion: 1,
    xClose: Some(x_close),
    xRead: Some(x_read),
    xWrite: Some(x_write),
    xTruncate: Some(x_truncate),
    xSync: Some(x_sync),
    xFileSize: Some(x_file_size),
    xLock: Some(x_lock),
    xUnlock: Some(x_unlock),
    xCheckReservedLock: Some(x_check_reserved_lock),
    xFileControl: Some(x_file_control),
    xSectorSize: Some(x_sector_size),
    xDeviceCharacteristics: Some(x_device_characteristics),
    xShmMap: None,
    xShmLock: None,
    xShmBarrier: None,
    xShmUnmap: None,
    xFetch: None,
    xUnfetch: None,
};

pub fn guest_name(m: &Machine, guest: GuestPtr) -> String {
    let p = m.mem().read_u32(guest + 16);
    if p == 0 {
        String::new()
    } else {
        m.mem().cstr(p)
    }
}

pub fn lookup(m: &Machine, name: &str) -> Option<GuestPtr> {
    m.fw.sqlite.vfs.iter().copied().find(|g| guest_name(m, *g) == name)
}

pub fn host_name(m: &Machine, guest: GuestPtr) -> Option<CString> {
    m.fw.sqlite.host_vfs.get(&guest).map(|h| h.name.clone())
}

fn guest_fn(m: &Machine, guest: GuestPtr, slot: u32) -> GuestPtr {
    m.mem().read_u32(guest + slot)
}

pub fn install_host(m: &mut Machine, guest: GuestPtr) {
    let version = m.mem().read_i32(guest);
    let max_path = m.mem().read_i32(guest + 8);
    let name = CString::new(format!("appemulon-{}-{}", NEXT_NAME.fetch_add(1, Ordering::Relaxed), guest_name(m, guest))).unwrap_or_default();
    let last_error = guest_fn(m, guest, VFS_GET_LAST_ERROR) != 0;
    let time64 = version >= 2 && guest_fn(m, guest, VFS_CURRENT_TIME_INT64) != 0;
    let mut raw = Box::new(ffi::sqlite3_vfs {
        iVersion: if time64 { 2 } else { 1 },
        szOsFile: std::mem::size_of::<BridgeFile>() as c_int,
        mxPathname: max_path,
        pNext: std::ptr::null_mut(),
        zName: name.as_ptr(),
        pAppData: guest as usize as *mut c_void,
        xOpen: Some(x_open),
        xDelete: Some(x_delete),
        xAccess: Some(x_access),
        xFullPathname: Some(x_full_pathname),
        xDlOpen: None,
        xDlError: None,
        xDlSym: None,
        xDlClose: None,
        xRandomness: Some(x_randomness),
        xSleep: Some(x_sleep),
        xCurrentTime: Some(x_current_time),
        xGetLastError: if last_error { Some(x_get_last_error) } else { None },
        xCurrentTimeInt64: if time64 { Some(x_current_time_int64) } else { None },
        xSetSystemCall: None,
        xGetSystemCall: None,
        xNextSystemCall: None,
    });
    unsafe { ffi::sqlite3_vfs_register(&mut *raw, 0) };
    m.fw.sqlite.host_vfs.insert(guest, HostVfs { raw, name });
}

pub fn remove_host(m: &mut Machine, guest: GuestPtr) {
    if let Some(mut h) = m.fw.sqlite.host_vfs.remove(&guest) {
        unsafe { ffi::sqlite3_vfs_unregister(&mut *h.raw) };
    }
}

pub fn unregister_all(host: &mut std::collections::HashMap<GuestPtr, HostVfs>) {
    for h in host.values_mut() {
        unsafe { ffi::sqlite3_vfs_unregister(&mut *h.raw) };
    }
}

pub fn after_load(m: &mut Machine) {
    let list = m.fw.sqlite.vfs.clone();
    for g in list {
        if !m.fw.sqlite.host_vfs.contains_key(&g) {
            install_host(m, g);
        }
    }
}

fn guest_vfs(vfs: *mut ffi::sqlite3_vfs) -> GuestPtr {
    unsafe { (*vfs).pAppData as usize as GuestPtr }
}

fn guest_cstr(m: &mut Machine, s: *const c_char, extra: usize) -> GuestPtr {
    if s.is_null() {
        return 0;
    }
    let b = unsafe { CStr::from_ptr(s) }.to_bytes().to_vec();
    let p = m.heap.alloc((b.len() + 1 + extra) as u32);
    m.mem_mut().write_bytes(p, &b);
    m.mem_mut().write_bytes(p + b.len() as u32, &vec![0; 1 + extra]);
    p
}

fn zeroed(m: &mut Machine, size: u32) -> GuestPtr {
    let p = m.heap.alloc(size.max(4));
    m.mem_mut().write_bytes(p, &vec![0; size.max(4) as usize]);
    p
}

fn call_vfs(m: &mut Machine, vfs: GuestPtr, slot: u32, args: &[u32]) -> c_int {
    let f = guest_fn(m, vfs, slot);
    let mut all = vec![vfs];
    all.extend_from_slice(args);
    m.call_guest(f, &all).0 as c_int
}

unsafe extern "C" fn x_open(vfs: *mut ffi::sqlite3_vfs, name: *const c_char, file: *mut ffi::sqlite3_file, flags: c_int, out_flags: *mut c_int) -> c_int {
    let bf = file as *mut BridgeFile;
    (*bf).base.pMethods = std::ptr::null();
    (*bf).file = 0;
    (*bf).name = 0;
    (*bf).busy = 0;
    let Some(m) = machine() else { return ffi::SQLITE_CANTOPEN };
    let g = guest_vfs(vfs);
    let size = m.mem().read_i32(g + 4).max(0) as u32;
    let gfile = zeroed(m, size);
    let gname = guest_cstr(m, name, 1);
    let gout = zeroed(m, 4);
    let rc = call_vfs(m, g, VFS_OPEN, &[gname, gfile, flags as u32, gout]);
    if !out_flags.is_null() {
        *out_flags = m.mem().read_i32(gout);
    }
    m.heap.free(gout);
    if m.mem().read_u32(gfile) != 0 {
        (*bf).base.pMethods = &IO_METHODS;
        (*bf).file = gfile;
        (*bf).name = gname;
    } else {
        m.heap.free(gfile);
        if gname != 0 {
            m.heap.free(gname);
        }
    }
    rc
}

unsafe extern "C" fn x_delete(vfs: *mut ffi::sqlite3_vfs, name: *const c_char, sync_dir: c_int) -> c_int {
    let Some(m) = machine() else { return ffi::SQLITE_IOERR_DELETE };
    let gname = guest_cstr(m, name, 0);
    let rc = call_vfs(m, guest_vfs(vfs), VFS_DELETE, &[gname, sync_dir as u32]);
    if gname != 0 {
        m.heap.free(gname);
    }
    rc
}

unsafe extern "C" fn x_access(vfs: *mut ffi::sqlite3_vfs, name: *const c_char, flags: c_int, out: *mut c_int) -> c_int {
    let Some(m) = machine() else { return ffi::SQLITE_IOERR_ACCESS };
    let gname = guest_cstr(m, name, 0);
    let gout = zeroed(m, 4);
    let rc = call_vfs(m, guest_vfs(vfs), VFS_ACCESS, &[gname, flags as u32, gout]);
    *out = m.mem().read_i32(gout);
    m.heap.free(gout);
    if gname != 0 {
        m.heap.free(gname);
    }
    rc
}

fn copy_out(m: &mut Machine, g: GuestPtr, out: *mut c_char, n: c_int) {
    if out.is_null() || n <= 0 {
        return;
    }
    let bytes = m.mem().bytes(g, n as u32).to_vec();
    let len = bytes.iter().position(|b| *b == 0).unwrap_or(n as usize - 1).min(n as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, len);
        *out.add(len) = 0;
    }
}

unsafe extern "C" fn x_full_pathname(vfs: *mut ffi::sqlite3_vfs, name: *const c_char, n: c_int, out: *mut c_char) -> c_int {
    let Some(m) = machine() else { return ffi::SQLITE_CANTOPEN };
    let gname = guest_cstr(m, name, 0);
    let gout = zeroed(m, n.max(1) as u32);
    let rc = call_vfs(m, guest_vfs(vfs), VFS_FULL_PATHNAME, &[gname, n as u32, gout]);
    copy_out(m, gout, out, n);
    m.heap.free(gout);
    if gname != 0 {
        m.heap.free(gname);
    }
    rc
}

unsafe extern "C" fn x_randomness(vfs: *mut ffi::sqlite3_vfs, n: c_int, out: *mut c_char) -> c_int {
    let Some(m) = machine() else { return 0 };
    let len = n.max(0) as u32;
    let gout = zeroed(m, len);
    let r = call_vfs(m, guest_vfs(vfs), VFS_RANDOMNESS, &[n as u32, gout]);
    let bytes = m.mem().bytes(gout, len).to_vec();
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, len as usize);
    m.heap.free(gout);
    r
}

unsafe extern "C" fn x_sleep(vfs: *mut ffi::sqlite3_vfs, micros: c_int) -> c_int {
    let Some(m) = machine() else { return 0 };
    call_vfs(m, guest_vfs(vfs), VFS_SLEEP, &[micros as u32])
}

unsafe extern "C" fn x_current_time(vfs: *mut ffi::sqlite3_vfs, out: *mut f64) -> c_int {
    let Some(m) = machine() else { return ffi::SQLITE_ERROR };
    let gout = zeroed(m, 8);
    let rc = call_vfs(m, guest_vfs(vfs), VFS_CURRENT_TIME, &[gout]);
    *out = m.mem().read_f64(gout);
    m.heap.free(gout);
    rc
}

unsafe extern "C" fn x_current_time_int64(vfs: *mut ffi::sqlite3_vfs, out: *mut ffi::sqlite3_int64) -> c_int {
    let Some(m) = machine() else { return ffi::SQLITE_ERROR };
    let gout = zeroed(m, 8);
    let rc = call_vfs(m, guest_vfs(vfs), VFS_CURRENT_TIME_INT64, &[gout]);
    *out = m.mem().read_u64(gout) as i64;
    m.heap.free(gout);
    rc
}

unsafe extern "C" fn x_get_last_error(vfs: *mut ffi::sqlite3_vfs, n: c_int, out: *mut c_char) -> c_int {
    let Some(m) = machine() else { return 0 };
    let gout = if out.is_null() || n <= 0 { 0 } else { zeroed(m, n as u32) };
    let r = call_vfs(m, guest_vfs(vfs), VFS_GET_LAST_ERROR, &[n.max(0) as u32, gout]);
    if gout != 0 {
        copy_out(m, gout, out, n);
        m.heap.free(gout);
    }
    r
}

fn call_io(m: &mut Machine, file: GuestPtr, slot: u32, args: &[u32]) -> c_int {
    let methods = m.mem().read_u32(file);
    let f = m.mem().read_u32(methods + slot * 4);
    let mut all = vec![file];
    all.extend_from_slice(args);
    m.call_guest(f, &all).0 as c_int
}

fn split(v: i64) -> [u32; 2] {
    [v as u64 as u32, (v as u64 >> 32) as u32]
}

unsafe fn with_file(file: *mut ffi::sqlite3_file, none: c_int, f: impl FnOnce(&mut Machine, GuestPtr) -> c_int) -> c_int {
    let g = (*(file as *mut BridgeFile)).file;
    match machine() {
        Some(m) if g != 0 => f(m, g),
        _ => none,
    }
}

unsafe extern "C" fn x_close(file: *mut ffi::sqlite3_file) -> c_int {
    let bf = file as *mut BridgeFile;
    let Some(m) = machine() else { return ffi::SQLITE_OK };
    let g = (*bf).file;
    if g == 0 {
        return ffi::SQLITE_OK;
    }
    let rc = call_io(m, g, 1, &[]);
    m.heap.free(g);
    if (*bf).name != 0 {
        m.heap.free((*bf).name);
    }
    if (*bf).busy != 0 {
        let cookie = m.mem().read_u32((*bf).busy + 4);
        m.fw.sqlite.busy.remove(&cookie);
        m.heap.free((*bf).busy);
    }
    (*bf).file = 0;
    (*bf).name = 0;
    (*bf).busy = 0;
    rc
}

unsafe extern "C" fn x_read(file: *mut ffi::sqlite3_file, buf: *mut c_void, amt: c_int, off: ffi::sqlite3_int64) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_READ, |m, g| {
        let len = amt.max(0) as u32;
        let gbuf = zeroed(m, len);
        let [lo, hi] = split(off);
        let rc = call_io(m, g, 2, &[gbuf, amt as u32, lo, hi]);
        let bytes = m.mem().bytes(gbuf, len).to_vec();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf as *mut u8, len as usize);
        m.heap.free(gbuf);
        rc
    })
}

unsafe extern "C" fn x_write(file: *mut ffi::sqlite3_file, buf: *const c_void, amt: c_int, off: ffi::sqlite3_int64) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_WRITE, |m, g| {
        let len = amt.max(0) as usize;
        let data = std::slice::from_raw_parts(buf as *const u8, len).to_vec();
        let gbuf = m.heap.alloc(len.max(1) as u32);
        m.mem_mut().write_bytes(gbuf, &data);
        let [lo, hi] = split(off);
        let rc = call_io(m, g, 3, &[gbuf, amt as u32, lo, hi]);
        m.heap.free(gbuf);
        rc
    })
}

unsafe extern "C" fn x_truncate(file: *mut ffi::sqlite3_file, size: ffi::sqlite3_int64) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_TRUNCATE, |m, g| {
        let [lo, hi] = split(size);
        call_io(m, g, 4, &[lo, hi])
    })
}

unsafe extern "C" fn x_sync(file: *mut ffi::sqlite3_file, flags: c_int) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_FSYNC, |m, g| call_io(m, g, 5, &[flags as u32]))
}

unsafe extern "C" fn x_file_size(file: *mut ffi::sqlite3_file, out: *mut ffi::sqlite3_int64) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_FSTAT, |m, g| {
        let gout = zeroed(m, 8);
        let rc = call_io(m, g, 6, &[gout]);
        *out = m.mem().read_u64(gout) as i64;
        m.heap.free(gout);
        rc
    })
}

unsafe extern "C" fn x_lock(file: *mut ffi::sqlite3_file, level: c_int) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_LOCK, |m, g| call_io(m, g, 7, &[level as u32]))
}

unsafe extern "C" fn x_unlock(file: *mut ffi::sqlite3_file, level: c_int) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_UNLOCK, |m, g| call_io(m, g, 8, &[level as u32]))
}

unsafe extern "C" fn x_check_reserved_lock(file: *mut ffi::sqlite3_file, out: *mut c_int) -> c_int {
    with_file(file, ffi::SQLITE_IOERR_CHECKRESERVEDLOCK, |m, g| {
        let gout = zeroed(m, 4);
        let rc = call_io(m, g, 9, &[gout]);
        *out = m.mem().read_i32(gout);
        m.heap.free(gout);
        rc
    })
}

unsafe extern "C" fn x_sector_size(file: *mut ffi::sqlite3_file) -> c_int {
    with_file(file, 0, |m, g| call_io(m, g, 11, &[]))
}

unsafe extern "C" fn x_device_characteristics(file: *mut ffi::sqlite3_file) -> c_int {
    with_file(file, 0, |m, g| call_io(m, g, 12, &[]))
}

const FCNTL_NO_ARG: &[c_int] = &[8, 22, 24, 31, 32, 33, 37, 39, 42];
const FCNTL_INT: &[c_int] = &[1, 6, 10, 13, 20, 34, 35, 38, 40];
const FCNTL_I64: &[c_int] = &[5, 11, 18, 36];
const FCNTL_STR_IN: &[c_int] = &[19, 21];
const FCNTL_STR_OUT: &[c_int] = &[12, 16];
const FCNTL_PRAGMA: c_int = 14;
const FCNTL_BUSYHANDLER: c_int = 15;
const FCNTL_PDB: c_int = 30;

fn host_string(m: &mut Machine, g: GuestPtr) -> *mut c_char {
    let s = CString::new(m.mem().cstr_bytes(g).to_vec()).unwrap_or_default();
    m.heap.free(g);
    unsafe { ffi::sqlite3_mprintf(c"%s".as_ptr(), s.as_ptr()) }
}

unsafe extern "C" fn x_file_control(file: *mut ffi::sqlite3_file, op: c_int, arg: *mut c_void) -> c_int {
    let bf = file as *mut BridgeFile;
    with_file(file, ffi::SQLITE_NOTFOUND, |m, g| {
        if arg.is_null() || FCNTL_NO_ARG.contains(&op) {
            return call_io(m, g, 10, &[op as u32, 0]);
        }
        if FCNTL_INT.contains(&op) || FCNTL_I64.contains(&op) {
            let wide = FCNTL_I64.contains(&op);
            let gv = zeroed(m, 8);
            if wide {
                m.mem_mut().write_u64(gv, *(arg as *const i64) as u64);
            } else {
                m.mem_mut().write_u32(gv, *(arg as *const i32) as u32);
            }
            let rc = call_io(m, g, 10, &[op as u32, gv]);
            if wide {
                let v = m.mem().read_u64(gv) as i64;
                if v != *(arg as *const i64) {
                    *(arg as *mut i64) = v;
                }
            } else {
                let v = m.mem().read_i32(gv);
                if v != *(arg as *const i32) {
                    *(arg as *mut i32) = v;
                }
            }
            m.heap.free(gv);
            return rc;
        }
        if FCNTL_STR_IN.contains(&op) {
            let gs = guest_cstr(m, arg as *const c_char, 0);
            let rc = call_io(m, g, 10, &[op as u32, gs]);
            m.heap.free(gs);
            return rc;
        }
        if FCNTL_STR_OUT.contains(&op) {
            let gv = zeroed(m, 4);
            let rc = call_io(m, g, 10, &[op as u32, gv]);
            let s = m.mem().read_u32(gv);
            m.heap.free(gv);
            if s != 0 {
                *(arg as *mut *mut c_char) = host_string(m, s);
            }
            return rc;
        }
        match op {
            FCNTL_PRAGMA => {
                let a = arg as *mut *mut c_char;
                let gname = guest_cstr(m, *a.add(1), 0);
                let gvalue = guest_cstr(m, *a.add(2), 0);
                let ga = zeroed(m, 12);
                m.mem_mut().write_u32(ga + 4, gname);
                m.mem_mut().write_u32(ga + 8, gvalue);
                let rc = call_io(m, g, 10, &[op as u32, ga]);
                let s = m.mem().read_u32(ga);
                m.heap.free(ga);
                for p in [gname, gvalue] {
                    if p != 0 {
                        m.heap.free(p);
                    }
                }
                if s != 0 {
                    *a = host_string(m, s);
                }
                rc
            }
            FCNTL_BUSYHANDLER => {
                let a = arg as *const usize;
                let ga = if (*bf).busy != 0 { (*bf).busy } else { zeroed(m, 8) };
                (*bf).busy = ga;
                let cookie = m.fw.sqlite.next_busy;
                m.fw.sqlite.next_busy += 1;
                let old = m.mem().read_u32(ga + 4);
                m.fw.sqlite.busy.remove(&old);
                m.fw.sqlite.busy.insert(cookie, (*a, *a.add(1)));
                let tramp = busy_trampoline(m);
                m.mem_mut().write_u32(ga, tramp);
                m.mem_mut().write_u32(ga + 4, cookie);
                call_io(m, g, 10, &[op as u32, ga])
            }
            FCNTL_PDB => {
                let raw = *(arg as *const *mut ffi::sqlite3);
                let h = m.fw.sqlite.dbs.iter().find(|(_, d)| d.raw == raw).map(|(h, _)| *h).unwrap_or(m.fw.sqlite.opening);
                let gv = zeroed(m, 4);
                m.mem_mut().write_u32(gv, h);
                let rc = call_io(m, g, 10, &[op as u32, gv]);
                m.heap.free(gv);
                rc
            }
            _ => m.crash(&format!("SQLite file control {op} cannot be passed to an app VFS")),
        }
    })
}

fn busy_trampoline(m: &mut Machine) -> GuestPtr {
    if m.fw.sqlite.busy_trampoline == 0 {
        m.fw.sqlite.busy_trampoline = crate::dyld::host_fn_trampoline(m, "<sqlite busy handler>", busy_handler);
    }
    m.fw.sqlite.busy_trampoline
}

fn busy_handler(m: &mut Machine) {
    let (cookie,): (u32,) = m.args();
    let Some((f, arg)) = m.fw.sqlite.busy.get(&cookie).copied() else {
        m.crash("SQLite busy handler called after its file was closed");
    };
    let r = if f == 0 {
        0
    } else {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int = unsafe { std::mem::transmute(f) };
        let _a = enter(m);
        unsafe { f(arg as *mut c_void) }
    };
    m.ret_i32(r);
}

fn sqlite3_vfs_register(m: &mut Machine) {
    let (guest, make_default): (GuestPtr, i32) = m.args();
    if guest == 0 {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    }
    remove_host(m, guest);
    m.fw.sqlite.vfs.retain(|g| *g != guest);
    m.fw.sqlite.vfs.push(guest);
    install_host(m, guest);
    if make_default != 0 {
        m.fw.sqlite.default_vfs = Some(guest);
    }
    m.ret_i32(ffi::SQLITE_OK);
}

fn sqlite3_vfs_unregister(m: &mut Machine) {
    let (guest,): (GuestPtr,) = m.args();
    remove_host(m, guest);
    m.fw.sqlite.vfs.retain(|g| *g != guest);
    if m.fw.sqlite.default_vfs == Some(guest) {
        m.fw.sqlite.default_vfs = None;
    }
    m.ret_i32(ffi::SQLITE_OK);
}

const SYSTEM_VFS: &[&str] = &["unix", "unix-none", "unix-dotfile", "unix-excl", "unix-afp", "unix-flock", "unix-posix", "unix-proxy"];

fn sqlite3_vfs_find(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    if name == 0 {
        match m.fw.sqlite.default_vfs {
            Some(g) => m.ret_u32(g),
            None => m.crash("sqlite3_vfs_find(NULL): the system SQLite VFS is not exposed to app code"),
        }
        return;
    }
    let n = m.mem().cstr(name);
    if let Some(g) = lookup(m, &n) {
        m.ret_u32(g);
        return;
    }
    if SYSTEM_VFS.contains(&n.as_str()) {
        m.crash(&format!("sqlite3_vfs_find({n:?}): the system SQLite VFS is not exposed to app code"));
    }
    m.ret_u32(0);
}

fn sqlite3_malloc(m: &mut Machine) {
    let (n,): (i32,) = m.args();
    let p = if n <= 0 { 0 } else { m.heap.alloc(n as u32) };
    m.ret_u32(p);
}

fn sqlite3_realloc(m: &mut Machine) {
    let (p, n): (GuestPtr, i32) = m.args();
    if p == 0 {
        let r = if n <= 0 { 0 } else { m.heap.alloc(n as u32) };
        m.ret_u32(r);
        return;
    }
    if n <= 0 {
        m.heap.free(p);
        m.ret_u32(0);
        return;
    }
    let old = m.heap.size_of(p).unwrap_or(0);
    let q = m.heap.alloc(n as u32);
    let keep = old.min(n as u32);
    if keep > 0 {
        m.mem_mut().copy_within(p, q, keep);
    }
    m.heap.free(p);
    m.ret_u32(q);
}

fn quote(out: &mut Vec<u8>, s: &[u8], q: u8, wrap: bool) {
    if wrap {
        out.push(q);
    }
    for &c in s {
        out.push(c);
        if c == q {
            out.push(c);
        }
    }
    if wrap {
        out.push(q);
    }
}

pub fn format(m: &mut Machine, fmt: &[u8], va: &mut VaList) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < fmt.len() {
        if fmt[i] != b'%' {
            out.push(fmt[i]);
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < fmt.len() && b"-+ #0!,".contains(&fmt[i]) {
            i += 1;
        }
        while i < fmt.len() && (fmt[i].is_ascii_digit() || fmt[i] == b'*' || fmt[i] == b'.') {
            i += 1;
        }
        while i < fmt.len() && fmt[i] == b'l' {
            i += 1;
        }
        if i >= fmt.len() {
            break;
        }
        let conv = fmt[i];
        i += 1;
        let spec: Vec<u8> = fmt[start + 1..i - 1].iter().copied().filter(|c| *c != b'!' && *c != b',').collect();
        let precision = spec.iter().position(|c| *c == b'.').map(|p| spec[p + 1..].iter().take_while(|c| c.is_ascii_digit()).fold(0usize, |a, c| a * 10 + (c - b'0') as usize));
        match conv {
            b'q' | b'Q' | b'w' => {
                let p: u32 = va.next(m);
                if p == 0 {
                    out.extend_from_slice(if conv == b'Q' { b"NULL" } else { b"(NULL)" });
                    continue;
                }
                let mut s = m.mem().cstr_bytes(p).to_vec();
                if let Some(n) = precision {
                    s.truncate(n);
                }
                quote(&mut out, &s, if conv == b'w' { b'"' } else { b'\'' }, conv == b'Q');
            }
            b'z' => {
                let p: u32 = va.next(m);
                if p != 0 {
                    let mut s = m.mem().cstr_bytes(p).to_vec();
                    if let Some(n) = precision {
                        s.truncate(n);
                    }
                    out.extend_from_slice(&s);
                    m.heap.free(p);
                }
            }
            b'%' => out.push(b'%'),
            _ => {
                let mut one = vec![b'%'];
                one.extend_from_slice(&spec);
                one.push(conv);
                out.extend(printf::format(m, &one, va, false));
            }
        }
    }
    out
}

fn sqlite3_snprintf(m: &mut Machine) {
    let (n, buf, fmt, mut va): (i32, GuestPtr, GuestPtr, VaList) = m.args();
    if n <= 0 {
        m.ret_u32(buf);
        return;
    }
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let out = format(m, &f, &mut va);
    let len = out.len().min(n as usize - 1);
    m.mem_mut().write_cstr(buf, &out[..len]);
    m.ret_u32(buf);
}

fn sqlite3_mprintf(m: &mut Machine) {
    let (fmt, mut va): (GuestPtr, VaList) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let out = format(m, &f, &mut va);
    let p = m.heap.alloc(out.len() as u32 + 1);
    m.mem_mut().write_cstr(p, &out);
    m.ret_u32(p);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_sqlite3_vfs_register", sqlite3_vfs_register),
    ("_sqlite3_vfs_unregister", sqlite3_vfs_unregister),
    ("_sqlite3_vfs_find", sqlite3_vfs_find),
    ("_sqlite3_malloc", sqlite3_malloc),
    ("_sqlite3_realloc", sqlite3_realloc),
    ("_sqlite3_snprintf", sqlite3_snprintf),
    ("_sqlite3_mprintf", sqlite3_mprintf),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;
    use crate::Machine;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;

    static STORE: Mutex<BTreeMap<String, Vec<u8>>> = Mutex::new(BTreeMap::new());
    static OPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static METHODS: AtomicU32 = AtomicU32::new(0);

    fn file_name(m: &Machine, file: u32) -> String {
        OPEN.lock().unwrap()[m.mem().read_u32(file + 4) as usize].clone()
    }

    fn t_open(m: &mut Machine) {
        let (_vfs, name, file, _flags, out): (u32, u32, u32, i32, u32) = m.args();
        let n = if name == 0 { format!("temp-{file:x}") } else { m.mem().cstr(name) };
        STORE.lock().unwrap().entry(n.clone()).or_default();
        let mut open = OPEN.lock().unwrap();
        open.push(n);
        let id = open.len() as u32 - 1;
        m.mem_mut().write_u32(file, METHODS.load(Ordering::Relaxed));
        m.mem_mut().write_u32(file + 4, id);
        if out != 0 {
            m.mem_mut().write_u32(out, 0);
        }
        m.ret_i32(0);
    }

    fn t_delete(m: &mut Machine) {
        let (_vfs, name, _sync): (u32, u32, i32) = m.args();
        let n = m.mem().cstr(name);
        STORE.lock().unwrap().remove(&n);
        m.ret_i32(0);
    }

    fn t_access(m: &mut Machine) {
        let (_vfs, name, _flags, out): (u32, u32, i32, u32) = m.args();
        let n = m.mem().cstr(name);
        let exists = STORE.lock().unwrap().contains_key(&n);
        m.mem_mut().write_u32(out, exists as u32);
        m.ret_i32(0);
    }

    fn t_full_pathname(m: &mut Machine) {
        let (_vfs, name, _n, out): (u32, u32, i32, u32) = m.args();
        let n = m.mem().cstr_bytes(name).to_vec();
        m.mem_mut().write_cstr(out, &n);
        m.ret_i32(0);
    }

    fn t_randomness(m: &mut Machine) {
        let (_vfs, n, out): (u32, i32, u32) = m.args();
        m.mem_mut().write_bytes(out, &vec![7; n as usize]);
        m.ret_i32(n);
    }

    fn t_sleep(m: &mut Machine) {
        let (_vfs, us): (u32, i32) = m.args();
        m.ret_i32(us);
    }

    fn t_current_time(m: &mut Machine) {
        let (_vfs, out): (u32, u32) = m.args();
        m.mem_mut().write_f64(out, 2460000.5);
        m.ret_i32(0);
    }

    fn t_ok(m: &mut Machine) {
        m.ret_i32(0);
    }

    fn t_read(m: &mut Machine) {
        let (file, buf, amt, off): (u32, u32, i32, i64) = m.args();
        let n = file_name(m, file);
        let data = STORE.lock().unwrap().get(&n).cloned().unwrap_or_default();
        let mut out = vec![0u8; amt as usize];
        let start = (off as usize).min(data.len());
        let end = (off as usize + amt as usize).min(data.len());
        out[..end - start].copy_from_slice(&data[start..end]);
        m.mem_mut().write_bytes(buf, &out);
        m.ret_i32(if end - start < amt as usize { 522 } else { 0 });
    }

    fn t_write(m: &mut Machine) {
        let (file, buf, amt, off): (u32, u32, i32, i64) = m.args();
        let n = file_name(m, file);
        let bytes = m.mem().bytes(buf, amt as u32).to_vec();
        let mut store = STORE.lock().unwrap();
        let data = store.entry(n).or_default();
        let end = off as usize + bytes.len();
        if data.len() < end {
            data.resize(end, 0);
        }
        data[off as usize..end].copy_from_slice(&bytes);
        m.ret_i32(0);
    }

    fn t_truncate(m: &mut Machine) {
        let (file, size): (u32, i64) = m.args();
        let n = file_name(m, file);
        STORE.lock().unwrap().entry(n).or_default().truncate(size as usize);
        m.ret_i32(0);
    }

    fn t_file_size(m: &mut Machine) {
        let (file, out): (u32, u32) = m.args();
        let n = file_name(m, file);
        let len = STORE.lock().unwrap().get(&n).map(|d| d.len()).unwrap_or(0);
        m.mem_mut().write_u64(out, len as u64);
        m.ret_i32(0);
    }

    fn t_check_reserved(m: &mut Machine) {
        let (_file, out): (u32, u32) = m.args();
        m.mem_mut().write_u32(out, 0);
        m.ret_i32(0);
    }

    fn t_file_control(m: &mut Machine) {
        m.ret_i32(12);
    }

    fn t_sector_size(m: &mut Machine) {
        m.ret_i32(512);
    }

    fn words(b: &mut Bench, w: &[u32]) -> u32 {
        let bytes: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes()).collect();
        b.bytes(&bytes)
    }

    fn select_one(b: &mut Bench, db: u32) -> String {
        let sql = b.cstr("SELECT a FROM t");
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_sqlite3_prepare_v2", &[db, sql, u32::MAX, out, 0]), 0);
        let st = b.read_u32(out);
        assert_eq!(b.call_u32("_sqlite3_step", &[st]), 100);
        let t = b.call_u32("_sqlite3_column_text", &[st, 0]);
        let s = b.read_cstr(t);
        assert_eq!(b.call_u32("_sqlite3_finalize", &[st]), 0);
        s
    }

    #[test]
    fn app_vfs_stores_the_database_through_guest_callbacks() {
        STORE.lock().unwrap().clear();
        OPEN.lock().unwrap().clear();
        let mut b = Bench::new();
        let mut t = |name: &str, f: crate::HostFn| crate::dyld::host_fn_trampoline(&mut b.m, name, f);
        let io = [1, t("close", t_ok), t("read", t_read), t("write", t_write), t("truncate", t_truncate), t("sync", t_ok), t("size", t_file_size), t("lock", t_ok), t("unlock", t_ok), t("reserved", t_check_reserved), t("fcntl", t_file_control), t("sector", t_sector_size), t("device", t_ok)];
        let fns = [t("open", t_open), t("delete", t_delete), t("access", t_access), t("fullpath", t_full_pathname), t("rand", t_randomness), t("sleep", t_sleep), t("time", t_current_time)];
        let methods = words(&mut b, &io);
        METHODS.store(methods, Ordering::Relaxed);
        let name = b.cstr("benchvfs");
        let vfs = words(&mut b, &[1, 8, 256, 0, name, 0, fns[0], fns[1], fns[2], fns[3], 0, 0, 0, 0, fns[4], fns[5], fns[6], 0]);
        assert_eq!(b.call_u32("_sqlite3_vfs_register", &[vfs, 0]), 0);
        assert_eq!(b.call_u32("_sqlite3_vfs_find", &[name]), vfs);
        let path = b.cstr("bench.db");
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_sqlite3_open_v2", &[path, out, 6, name]), 0);
        let db = b.read_u32(out);
        let sql = b.cstr("CREATE TABLE t(a TEXT); INSERT INTO t VALUES('hello');");
        assert_eq!(b.call_u32("_sqlite3_exec", &[db, sql, 0, 0, 0]), 0);
        assert_eq!(select_one(&mut b, db), "hello");
        assert_eq!(b.call_u32("_sqlite3_close", &[db]), 0);
        let stored = STORE.lock().unwrap().get("bench.db").cloned().unwrap_or_default();
        assert!(stored.starts_with(b"SQLite format 3\0"));
        assert!(!STORE.lock().unwrap().contains_key("bench.db-journal"));
        assert_eq!(b.call_u32("_sqlite3_open_v2", &[path, out, 2, name]), 0);
        let db = b.read_u32(out);
        assert_eq!(select_one(&mut b, db), "hello");
        assert_eq!(b.call_u32("_sqlite3_close", &[db]), 0);
        assert_eq!(b.call_u32("_sqlite3_vfs_unregister", &[vfs]), 0);
        assert_eq!(b.call_u32("_sqlite3_vfs_find", &[name]), 0);
    }

    #[test]
    fn sqlite_snprintf_quotes_sql_text() {
        let mut b = Bench::new();
        let buf = b.alloc(64);
        let fmt = b.cstr("%s-%q-%Q-%Q-%d-%lld");
        let a = b.cstr("a");
        let q = b.cstr("it's");
        let r = b.call_u32("_sqlite3_snprintf", &[64, buf, fmt, a, q, q, 0, 5, 9, 0]);
        assert_eq!(r, buf);
        assert_eq!(b.read_cstr(buf), "a-it''s-'it''s'-NULL-5-9");
        let p = b.call_u32("_sqlite3_malloc", &[16]);
        assert_ne!(p, 0);
        b.call_u32("_sqlite3_free", &[p]);
    }
}
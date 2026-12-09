use crate::frameworks::DataFn;
use crate::objc::ClassTemplate;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use libsqlite3_sys as ffi;
use std::collections::HashMap;
use std::ffi::{CStr, CString};

pub mod vfs;

pub struct Db {
    pub raw: *mut ffi::sqlite3,
    pub errmsg: GuestPtr,
    pub guest_vfs: bool,
}

pub struct Stmt {
    pub raw: *mut ffi::sqlite3_stmt,
    pub db: GuestPtr,
    pub column_text: Vec<GuestPtr>,
    pub needs_reset: bool,
    pub column_names: Vec<GuestPtr>,
    pub restored_sql: Option<String>,
}

impl serde::Serialize for Db {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let name = unsafe { ffi::sqlite3_db_filename(self.raw, c"main".as_ptr()) };
        let path = if name.is_null() { String::new() } else { unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned() };
        if path.is_empty() {
            return crate::savestate::refuse::<S>("an in-memory SQLite database is open");
        }
        if self.guest_vfs {
            return crate::savestate::refuse::<S>("an SQLite database opened through an app VFS is open");
        }
        (path, self.errmsg).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Db {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (path, errmsg): (String, GuestPtr) = serde::Deserialize::deserialize(d)?;
        let c = CString::new(path.clone()).map_err(<D::Error as serde::de::Error>::custom)?;
        let mut raw: *mut ffi::sqlite3 = std::ptr::null_mut();
        let rc = unsafe { ffi::sqlite3_open_v2(c.as_ptr(), &mut raw, ffi::SQLITE_OPEN_READWRITE | ffi::SQLITE_OPEN_CREATE, std::ptr::null()) };
        if rc != ffi::SQLITE_OK {
            return Err(<D::Error as serde::de::Error>::custom(format!("cannot reopen the SQLite database {path} (error {rc})")));
        }
        Ok(Db { raw, errmsg, guest_vfs: false })
    }
}

impl serde::Serialize for Stmt {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if unsafe { ffi::sqlite3_stmt_busy(self.raw) } != 0 {
            return crate::savestate::refuse::<S>("an SQLite query is being read");
        }
        let text = unsafe { ffi::sqlite3_sql(self.raw) };
        let sql = if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() };
        (sql, self.db, &self.column_text, self.needs_reset, &self.column_names).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Stmt {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (sql, db, column_text, needs_reset, column_names): (String, GuestPtr, Vec<GuestPtr>, bool, Vec<GuestPtr>) = serde::Deserialize::deserialize(d)?;
        Ok(Stmt { raw: std::ptr::null_mut(), db, column_text, needs_reset, column_names, restored_sql: Some(sql) })
    }
}

impl Drop for State {
    fn drop(&mut self) {
        for st in self.stmts.values() {
            if !st.raw.is_null() {
                unsafe { ffi::sqlite3_finalize(st.raw) };
            }
        }
        for db in self.dbs.values() {
            if !db.raw.is_null() {
                unsafe { ffi::sqlite3_close(db.raw) };
            }
        }
        vfs::unregister_all(&mut self.host_vfs);
    }
}

pub fn after_load(m: &mut Machine) -> Result<(), String> {
    vfs::after_load(m);
    for i in 0..m.fw.sqlite.functions.len() {
        let f = m.fw.sqlite.functions[i].clone();
        if !f.live {
            continue;
        }
        let Some(raw) = db_raw(m, f.db) else {
            return Err(format!("the SQLite function {} belongs to a closed database", f.name));
        };
        let rc = register_function(raw, &f, i);
        if rc != ffi::SQLITE_OK {
            return Err(format!("cannot register the SQLite function {} again (error {rc})", f.name));
        }
    }
    let handles: Vec<GuestPtr> = m.fw.sqlite.stmts.keys().copied().collect();
    for h in handles {
        let Some(st) = m.fw.sqlite.stmts.get_mut(&h) else { continue };
        let Some(sql) = st.restored_sql.take() else { continue };
        let db = st.db;
        let Some(raw_db) = m.fw.sqlite.dbs.get(&db).map(|d| d.raw) else {
            return Err("a saved SQLite statement belongs to a closed database".to_string());
        };
        let c = CString::new(sql.clone()).map_err(|e| e.to_string())?;
        let mut stmt: *mut ffi::sqlite3_stmt = std::ptr::null_mut();
        let rc = unsafe { ffi::sqlite3_prepare_v2(raw_db, c.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) };
        if rc != ffi::SQLITE_OK || stmt.is_null() {
            return Err(format!("cannot prepare the saved SQLite statement {sql:?} again (error {rc})"));
        }
        if let Some(st) = m.fw.sqlite.stmts.get_mut(&h) {
            st.raw = stmt;
        }
    }
    Ok(())
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub dbs: HashMap<GuestPtr, Db>,
    pub stmts: HashMap<GuestPtr, Stmt>,
    pub sql_text: HashMap<GuestPtr, GuestPtr>,
    #[serde(default)]
    pub vfs: Vec<GuestPtr>,
    #[serde(default)]
    pub default_vfs: Option<GuestPtr>,
    #[serde(skip)]
    pub host_vfs: HashMap<GuestPtr, vfs::HostVfs>,
    #[serde(skip)]
    pub busy: HashMap<u32, (usize, usize)>,
    #[serde(skip)]
    pub next_busy: u32,
    #[serde(skip)]
    pub busy_trampoline: GuestPtr,
    #[serde(skip)]
    pub opening: GuestPtr,
    #[serde(default)]
    pub functions: Vec<GuestFunction>,
    #[serde(skip)]
    pub contexts: HashMap<GuestPtr, (*mut ffi::sqlite3_context, GuestPtr)>,
    #[serde(skip)]
    pub values: HashMap<GuestPtr, *mut ffi::sqlite3_value>,
    #[serde(skip)]
    pub value_bufs: Vec<Vec<GuestPtr>>,
    #[serde(default)]
    pub traces: HashMap<GuestPtr, (GuestPtr, GuestPtr)>,
    #[serde(skip)]
    pub traced: std::collections::HashSet<GuestPtr>,
    #[serde(default)]
    pub busy_handlers: HashMap<GuestPtr, (GuestPtr, GuestPtr)>,
    #[serde(skip)]
    pub busy_armed: std::collections::HashSet<GuestPtr>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct GuestFunction {
    pub db: GuestPtr,
    pub name: String,
    pub nargs: i32,
    pub encoding: i32,
    pub user_data: GuestPtr,
    pub func: GuestPtr,
    pub live: bool,
}

fn host_path(m: &Machine, path: &str) -> Option<String> {
    if path == ":memory:" || path.is_empty() {
        return Some(path.to_string());
    }
    let hp = m.fs.resolve(path)?;
    Some(hp.host.to_string_lossy().into_owned())
}

fn free_column_text(m: &mut Machine, h: GuestPtr) {
    let bufs = m.fw.sqlite.stmts.get_mut(&h).map(|s| std::mem::take(&mut s.column_text)).unwrap_or_default();
    for b in bufs {
        m.heap.free(b);
    }
}

fn set_db_errmsg(m: &mut Machine, h: GuestPtr) {
    let Some(raw) = m.fw.sqlite.dbs.get(&h).map(|d| d.raw) else {
        return;
    };
    let msg = unsafe { CStr::from_ptr(ffi::sqlite3_errmsg(raw)) }.to_bytes().to_vec();
    let old = m.fw.sqlite.dbs.get(&h).map(|d| d.errmsg).unwrap_or(0);
    if old != 0 {
        m.heap.free(old);
    }
    let p = m.heap.alloc(msg.len() as u32 + 1);
    m.mem_mut().write_cstr(p, &msg);
    if let Some(d) = m.fw.sqlite.dbs.get_mut(&h) {
        d.errmsg = p;
    }
}

fn open_with(m: &mut Machine, filename: GuestPtr, out: GuestPtr, flags: i32, vfs_name: GuestPtr) {
    let path = m.mem().cstr(filename);
    let guest = if vfs_name != 0 { vfs::lookup(m, &m.mem().cstr(vfs_name)) } else { m.fw.sqlite.default_vfs };
    let host_vfs = guest.and_then(|g| vfs::host_name(m, g));
    let target = if host_vfs.is_some() { Some(path) } else { host_path(m, &path) };
    let Some(target) = target else {
        m.mem_mut().write_u32(out, 0);
        m.ret_i32(ffi::SQLITE_CANTOPEN);
        return;
    };
    let c = CString::new(target).unwrap_or_default();
    let mut raw: *mut ffi::sqlite3 = std::ptr::null_mut();
    let h = m.alloc_static(16);
    m.fw.sqlite.opening = h;
    let rc = {
        let _active = vfs::enter(m);
        let name = host_vfs.as_ref().map(|n| n.as_ptr()).unwrap_or(std::ptr::null());
        unsafe { ffi::sqlite3_open_v2(c.as_ptr(), &mut raw, flags, name) }
    };
    m.fw.sqlite.opening = 0;
    m.fw.sqlite.dbs.insert(h, Db { raw, errmsg: 0, guest_vfs: host_vfs.is_some() });
    m.mem_mut().write_u32(out, h);
    if rc != 0 {
        set_db_errmsg(m, h);
    }
    m.ret_i32(rc);
}

fn sqlite3_open_v2(m: &mut Machine) {
    let (filename, out, flags, vfs_name): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    open_with(m, filename, out, flags, vfs_name);
}

fn sqlite3_thread_cleanup(_m: &mut Machine) {}

fn sqlite3_threadsafe(m: &mut Machine) {
    let r = unsafe { ffi::sqlite3_threadsafe() };
    m.ret_i32(r);
}

fn sqlite3_open(m: &mut Machine) {
    let (filename, out): (GuestPtr, GuestPtr) = m.args();
    open_with(m, filename, out, ffi::SQLITE_OPEN_READWRITE | ffi::SQLITE_OPEN_CREATE, 0);
}

fn sqlite3_last_insert_rowid(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = match m.fw.sqlite.dbs.get(&h).map(|d| d.raw) {
        Some(raw) => unsafe { ffi::sqlite3_last_insert_rowid(raw) },
        None => 0,
    };
    m.ret_u64(r as u64);
}

fn sqlite3_bind_blob(m: &mut Machine) {
    let (h, i, data, n, destructor): (GuestPtr, i32, GuestPtr, i32, GuestPtr) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let rc = if data == 0 {
        unsafe { ffi::sqlite3_bind_null(raw, i) }
    } else {
        let bytes = m.mem().bytes(data, n.max(0) as u32).to_vec();
        unsafe { ffi::sqlite3_bind_blob(raw, i, bytes.as_ptr().cast(), bytes.len() as i32, ffi::SQLITE_TRANSIENT()) }
    };
    if destructor != 0 && destructor != u32::MAX && data != 0 {
        m.call_guest(destructor, &[data]);
    }
    m.ret_i32(rc);
}

fn sqlite3_column_bytes(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let r = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_column_bytes(raw, i) },
        None => 0,
    };
    m.ret_i32(r);
}

fn sqlite3_column_blob(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_u32(0);
        return;
    };
    let p = unsafe { ffi::sqlite3_column_blob(raw, i) };
    if p.is_null() {
        m.ret_u32(0);
        return;
    }
    let n = unsafe { ffi::sqlite3_column_bytes(raw, i) } as usize;
    let bytes = unsafe { std::slice::from_raw_parts(p as *const u8, n) }.to_vec();
    let g = m.heap.alloc((n as u32).max(1));
    m.mem_mut().write_bytes(g, &bytes);
    if let Some(s) = m.fw.sqlite.stmts.get_mut(&h) {
        s.column_text.push(g);
    }
    m.ret_u32(g);
}

fn sqlite3_busy_timeout(m: &mut Machine) {
    let (h, ms): (GuestPtr, i32) = m.args();
    let Some(raw) = m.fw.sqlite.dbs.get(&h).map(|d| d.raw) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    m.fw.sqlite.busy_handlers.remove(&h);
    m.fw.sqlite.busy_armed.remove(&h);
    let rc = unsafe { ffi::sqlite3_busy_timeout(raw, ms) };
    m.ret_i32(rc);
}

fn sqlite3_close(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(db) = m.fw.sqlite.dbs.remove(&h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    m.fw.sqlite.traces.remove(&h);
    m.fw.sqlite.traced.remove(&h);
    m.fw.sqlite.busy_handlers.remove(&h);
    m.fw.sqlite.busy_armed.remove(&h);
    let rc = {
        let _active = vfs::enter(m);
        unsafe { ffi::sqlite3_close(db.raw) }
    };
    if db.errmsg != 0 {
        m.heap.free(db.errmsg);
    }
    m.ret_i32(rc);
}

fn sqlite3_errmsg(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    set_db_errmsg(m, h);
    let r = m.fw.sqlite.dbs.get(&h).map(|d| d.errmsg).unwrap_or(0);
    m.ret_u32(r);
}

extern "C" {
    #[link_name = "sqlite3_prepare"]
    fn legacy_prepare(db: *mut ffi::sqlite3, sql: *const std::os::raw::c_char, n: i32, stmt: *mut *mut ffi::sqlite3_stmt, tail: *mut *const std::os::raw::c_char) -> i32;
}

fn sqlite3_prepare_v2(m: &mut Machine) {
    prepare_with(m, false)
}

fn sqlite3_prepare(m: &mut Machine) {
    prepare_with(m, true)
}

fn sqlite3_clear_bindings(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let rc = unsafe { ffi::sqlite3_clear_bindings(raw) };
    m.ret_i32(rc);
}

fn prepare_with(m: &mut Machine, legacy: bool) {
    let (h, sql, n, out, tail): (GuestPtr, GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    let Some(raw) = m.fw.sqlite.dbs.get(&h).map(|d| d.raw) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let len = if n < 0 { m.mem().cstr_len(sql) } else { n as u32 };
    let mut bytes = m.mem().bytes(sql, len).to_vec();
    bytes.push(0);
    let mut stmt: *mut ffi::sqlite3_stmt = std::ptr::null_mut();
    let mut t: *const std::os::raw::c_char = std::ptr::null();
    let _active = vfs::enter(m);
    let rc = unsafe {
        if legacy {
            legacy_prepare(raw, bytes.as_ptr().cast(), bytes.len() as i32, &mut stmt, &mut t)
        } else {
            ffi::sqlite3_prepare_v2(raw, bytes.as_ptr().cast(), bytes.len() as i32, &mut stmt, &mut t)
        }
    };
    if tail != 0 {
        let consumed = if t.is_null() { len } else { (t as usize - bytes.as_ptr() as usize) as u32 };
        m.mem_mut().write_u32(tail, sql + consumed.min(len));
    }
    if stmt.is_null() {
        m.mem_mut().write_u32(out, 0);
    } else {
        let g = m.alloc_static(16);
        m.fw.sqlite.stmts.insert(g, Stmt { raw: stmt, db: h, column_text: Vec::new(), needs_reset: false, column_names: Vec::new(), restored_sql: None });
        m.mem_mut().write_u32(out, g);
    }
    if rc != 0 {
        set_db_errmsg(m, h);
    }
    m.ret_i32(rc);
}

fn stmt_raw(m: &Machine, h: GuestPtr) -> Option<*mut ffi::sqlite3_stmt> {
    m.fw.sqlite.stmts.get(&h).map(|s| s.raw)
}

fn sqlite3_step(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    free_column_text(m, h);
    if m.fw.sqlite.stmts.get(&h).is_some_and(|s| s.needs_reset) {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    }
    if let Some(db) = m.fw.sqlite.stmts.get(&h).map(|s| s.db) {
        arm_hooks(m, db);
    }
    let rc = {
        let _active = vfs::enter(m);
        unsafe { ffi::sqlite3_step(raw) }
    };
    if let Some(s) = m.fw.sqlite.stmts.get_mut(&h) {
        s.needs_reset = rc != ffi::SQLITE_ROW;
    }
    m.ret_i32(rc);
}

fn sqlite3_reset(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    free_column_text(m, h);
    if let Some(s) = m.fw.sqlite.stmts.get_mut(&h) {
        s.needs_reset = false;
    }
    let rc = {
        let _active = vfs::enter(m);
        unsafe { ffi::sqlite3_reset(raw) }
    };
    m.ret_i32(rc);
}

fn sqlite3_finalize(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    if h == 0 {
        m.ret_i32(0);
        return;
    }
    free_column_text(m, h);
    let Some(st) = m.fw.sqlite.stmts.remove(&h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let rc = {
        let _active = vfs::enter(m);
        unsafe { ffi::sqlite3_finalize(st.raw) }
    };
    for p in st.column_names {
        m.heap.free(p);
    }
    if let Some(p) = m.fw.sqlite.sql_text.remove(&h) {
        m.heap.free(p);
    }
    m.ret_i32(rc);
}

fn sqlite3_next_stmt(m: &mut Machine) {
    let (db, after): (GuestPtr, GuestPtr) = m.args();
    let Some(raw_db) = db_raw(m, db) else {
        m.ret_u32(0);
        return;
    };
    let raw_after = if after == 0 { std::ptr::null_mut() } else { m.fw.sqlite.stmts.get(&after).map(|s| s.raw).unwrap_or(std::ptr::null_mut()) };
    if after != 0 && raw_after.is_null() {
        m.ret_u32(0);
        return;
    }
    let next = unsafe { ffi::sqlite3_next_stmt(raw_db, raw_after) };
    let r = if next.is_null() { 0 } else { m.fw.sqlite.stmts.iter().find(|(_, s)| s.raw == next).map(|(h, _)| *h).unwrap_or(0) };
    m.ret_u32(r);
}

fn sqlite3_sql(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    if let Some(p) = m.fw.sqlite.sql_text.get(&h) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let Some(raw) = m.fw.sqlite.stmts.get(&h).map(|s| s.raw) else {
        m.ret_u32(0);
        return;
    };
    let text = unsafe { ffi::sqlite3_sql(raw) };
    if text.is_null() {
        m.ret_u32(0);
        return;
    }
    let bytes = unsafe { CStr::from_ptr(text) }.to_bytes().to_vec();
    let p = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_cstr(p, &bytes);
    m.fw.sqlite.sql_text.insert(h, p);
    m.ret_u32(p);
}

fn db_raw(m: &Machine, h: GuestPtr) -> Option<*mut ffi::sqlite3> {
    m.fw.sqlite.dbs.get(&h).map(|d| d.raw)
}

unsafe extern "C" fn trace_trampoline(arg: *mut std::os::raw::c_void, sql: *const std::os::raw::c_char) {
    let Some(m) = vfs::machine() else { return };
    let db = arg as usize as GuestPtr;
    let Some(&(callback, user)) = m.fw.sqlite.traces.get(&db) else { return };
    let text = if sql.is_null() { Vec::new() } else { CStr::from_ptr(sql).to_bytes().to_vec() };
    let buf = m.heap.alloc(text.len() as u32 + 1);
    m.mem_mut().write_cstr(buf, &text);
    m.call_guest(callback, &[user, buf]);
    m.heap.free(buf);
}

fn arm_trace(m: &mut Machine, h: GuestPtr) {
    if !m.fw.sqlite.traces.contains_key(&h) || m.fw.sqlite.traced.contains(&h) {
        return;
    }
    if let Some(raw) = db_raw(m, h) {
        unsafe { ffi::sqlite3_trace(raw, Some(trace_trampoline), h as usize as *mut std::os::raw::c_void) };
        m.fw.sqlite.traced.insert(h);
    }
}

unsafe extern "C" fn busy_handler_trampoline(arg: *mut std::os::raw::c_void, count: std::os::raw::c_int) -> std::os::raw::c_int {
    let Some(m) = vfs::machine() else { return 0 };
    let db = arg as usize as GuestPtr;
    let Some(&(callback, user)) = m.fw.sqlite.busy_handlers.get(&db) else { return 0 };
    m.call_guest(callback, &[user, count as u32]).0 as i32
}

fn arm_busy(m: &mut Machine, h: GuestPtr) {
    if !m.fw.sqlite.busy_handlers.contains_key(&h) || m.fw.sqlite.busy_armed.contains(&h) {
        return;
    }
    if let Some(raw) = db_raw(m, h) {
        unsafe { ffi::sqlite3_busy_handler(raw, Some(busy_handler_trampoline), h as usize as *mut std::os::raw::c_void) };
        m.fw.sqlite.busy_armed.insert(h);
    }
}

fn arm_hooks(m: &mut Machine, h: GuestPtr) {
    arm_trace(m, h);
    arm_busy(m, h);
}

fn sqlite3_busy_handler(m: &mut Machine) {
    let (h, callback, user): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(raw) = db_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    m.fw.sqlite.busy_armed.remove(&h);
    if callback == 0 {
        m.fw.sqlite.busy_handlers.remove(&h);
        let rc = unsafe { ffi::sqlite3_busy_handler(raw, None, std::ptr::null_mut()) };
        m.ret_i32(rc);
        return;
    }
    m.fw.sqlite.busy_handlers.insert(h, (callback, user));
    arm_busy(m, h);
    m.ret_i32(ffi::SQLITE_OK);
}

fn sqlite3_sleep(m: &mut Machine) {
    let (ms,): (i32,) = m.args();
    let ms = ms.max(0);
    crate::libc::time::sleep_for(m, std::time::Duration::from_millis(ms as u64));
    m.ret_i32(ms);
}

fn sqlite3_trace(m: &mut Machine) {
    let (h, callback, user): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(raw) = db_raw(m, h) else {
        m.ret_u32(0);
        return;
    };
    let previous = if callback == 0 { m.fw.sqlite.traces.remove(&h) } else { m.fw.sqlite.traces.insert(h, (callback, user)) };
    if callback == 0 {
        unsafe { ffi::sqlite3_trace(raw, None, std::ptr::null_mut()) };
        m.fw.sqlite.traced.remove(&h);
    } else {
        m.fw.sqlite.traced.remove(&h);
        arm_trace(m, h);
    }
    m.ret_u32(previous.map(|p| p.1).unwrap_or(0));
}

fn sqlite3_bind_int64(m: &mut Machine) {
    let (h, i, v): (GuestPtr, i32, i64) = m.args();
    let rc = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_bind_int64(raw, i, v) },
        None => ffi::SQLITE_MISUSE,
    };
    m.ret_i32(rc);
}

fn sqlite3_bind_null(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let rc = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_bind_null(raw, i) },
        None => ffi::SQLITE_MISUSE,
    };
    m.ret_i32(rc);
}

fn sqlite3_bind_parameter_count(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = stmt_raw(m, h).map(|raw| unsafe { ffi::sqlite3_bind_parameter_count(raw) }).unwrap_or(0);
    m.ret_i32(r);
}

fn sqlite3_changes(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = db_raw(m, h).map(|raw| unsafe { ffi::sqlite3_changes(raw) }).unwrap_or(0);
    m.ret_i32(r);
}

fn sqlite3_errcode(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = db_raw(m, h).map(|raw| unsafe { ffi::sqlite3_errcode(raw) }).unwrap_or(ffi::SQLITE_MISUSE);
    m.ret_i32(r);
}

fn sqlite3_column_count(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = stmt_raw(m, h).map(|raw| unsafe { ffi::sqlite3_column_count(raw) }).unwrap_or(0);
    m.ret_i32(r);
}

fn sqlite3_data_count(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = stmt_raw(m, h).map(|raw| unsafe { ffi::sqlite3_data_count(raw) }).unwrap_or(0);
    m.ret_i32(r);
}

fn sqlite3_column_type(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let r = stmt_raw(m, h).map(|raw| unsafe { ffi::sqlite3_column_type(raw, i) }).unwrap_or(ffi::SQLITE_NULL);
    m.ret_i32(r);
}

fn sqlite3_column_int64(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let r = stmt_raw(m, h).map(|raw| unsafe { ffi::sqlite3_column_int64(raw, i) }).unwrap_or(0);
    m.ret_u64(r as u64);
}

fn sqlite3_column_name(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_u32(0);
        return;
    };
    let p = unsafe { ffi::sqlite3_column_name(raw, i) };
    column_string(m, h, p);
}

fn sqlite3_column_decltype(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_u32(0);
        return;
    };
    let p = unsafe { ffi::sqlite3_column_decltype(raw, i) };
    column_string(m, h, p);
}

fn column_string(m: &mut Machine, h: GuestPtr, p: *const std::os::raw::c_char) {
    if p.is_null() {
        m.ret_u32(0);
        return;
    }
    let bytes = unsafe { CStr::from_ptr(p) }.to_bytes().to_vec();
    let g = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_cstr(g, &bytes);
    if let Some(s) = m.fw.sqlite.stmts.get_mut(&h) {
        s.column_names.push(g);
    }
    m.ret_u32(g);
}

fn sqlite3_libversion(m: &mut Machine) {
    let v = unsafe { CStr::from_ptr(ffi::sqlite3_libversion()) }.to_string_lossy().to_string();
    let p = m.alloc_static_cstr(&v);
    m.ret_u32(p);
}

fn sqlite3_complete(m: &mut Machine) {
    let (sql,): (GuestPtr,) = m.args();
    let mut s = m.mem().cstr_bytes(sql).to_vec();
    s.push(0);
    let r = unsafe { ffi::sqlite3_complete(s.as_ptr().cast()) };
    m.ret_i32(r);
}

fn sqlite3_bind_int(m: &mut Machine) {
    let (h, i, v): (GuestPtr, i32, i32) = m.args();
    let rc = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_bind_int(raw, i, v) },
        None => ffi::SQLITE_MISUSE,
    };
    m.ret_i32(rc);
}

fn sqlite3_bind_double(m: &mut Machine) {
    let (h, i, v): (GuestPtr, i32, f64) = m.args();
    let rc = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_bind_double(raw, i, v) },
        None => ffi::SQLITE_MISUSE,
    };
    m.ret_i32(rc);
}

fn sqlite3_bind_text(m: &mut Machine) {
    let (h, i, text, n, destructor): (GuestPtr, i32, GuestPtr, i32, GuestPtr) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let rc = if text == 0 {
        unsafe { ffi::sqlite3_bind_null(raw, i) }
    } else {
        let len = if n < 0 { m.mem().cstr_len(text) } else { n as u32 };
        let bytes = m.mem().bytes(text, len).to_vec();
        unsafe {
            ffi::sqlite3_bind_text(raw, i, bytes.as_ptr().cast(), bytes.len() as i32, ffi::SQLITE_TRANSIENT())
        }
    };
    if destructor != 0 && destructor != u32::MAX && text != 0 {
        m.call_guest(destructor, &[text]);
    }
    m.ret_i32(rc);
}

fn sqlite3_column_int(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let r = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_column_int(raw, i) },
        None => 0,
    };
    m.ret_i32(r);
}

fn sqlite3_column_double(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let r = match stmt_raw(m, h) {
        Some(raw) => unsafe { ffi::sqlite3_column_double(raw, i) },
        None => 0.0,
    };
    m.ret_f64(r);
}

fn sqlite3_column_text(m: &mut Machine) {
    let (h, i): (GuestPtr, i32) = m.args();
    let Some(raw) = stmt_raw(m, h) else {
        m.ret_u32(0);
        return;
    };
    let p = unsafe { ffi::sqlite3_column_text(raw, i) };
    if p.is_null() {
        m.ret_u32(0);
        return;
    }
    let n = unsafe { ffi::sqlite3_column_bytes(raw, i) } as usize;
    let bytes = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
    let g = m.heap.alloc(n as u32 + 1);
    m.mem_mut().write_cstr(g, &bytes);
    if let Some(s) = m.fw.sqlite.stmts.get_mut(&h) {
        s.column_text.push(g);
    }
    m.ret_u32(g);
}

struct ExecCtx<'a> {
    m: &'a mut Machine,
    callback: GuestPtr,
    arg: GuestPtr,
    aborted: bool,
}

extern "C" fn exec_trampoline(
    ctx: *mut std::os::raw::c_void,
    n: i32,
    values: *mut *mut std::os::raw::c_char,
    names: *mut *mut std::os::raw::c_char,
) -> i32 {
    let ctx = unsafe { &mut *(ctx as *mut ExecCtx) };
    let m = &mut *ctx.m;
    let count = n.max(0) as usize;
    let vals = m.heap.alloc((count as u32 + 1) * 4);
    let nams = m.heap.alloc((count as u32 + 1) * 4);
    let mut temps = Vec::new();
    for k in 0..count {
        for (arr, src) in [(vals, values), (nams, names)] {
            let p = unsafe { *src.add(k) };
            let g = if p.is_null() {
                0
            } else {
                let b = unsafe { CStr::from_ptr(p) }.to_bytes().to_vec();
                let g = m.heap.alloc(b.len() as u32 + 1);
                m.mem_mut().write_cstr(g, &b);
                temps.push(g);
                g
            };
            m.mem_mut().write_u32(arr + k as u32 * 4, g);
        }
    }
    let r = m.call_guest(ctx.callback, &[ctx.arg, n as u32, vals, nams]).0 as i32;
    for t in temps {
        m.heap.free(t);
    }
    m.heap.free(vals);
    m.heap.free(nams);
    if r != 0 {
        ctx.aborted = true;
    }
    r
}

fn sqlite3_exec(m: &mut Machine) {
    let (h, sql, callback, arg, errmsg): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(raw) = m.fw.sqlite.dbs.get(&h).map(|d| d.raw) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let s = CString::new(m.mem().cstr_bytes(sql).to_vec()).unwrap_or_default();
    let mut err: *mut std::os::raw::c_char = std::ptr::null_mut();
    arm_hooks(m, h);
    let _active = vfs::enter(m);
    let rc = if callback == 0 {
        unsafe { ffi::sqlite3_exec(raw, s.as_ptr(), None, std::ptr::null_mut(), &mut err) }
    } else {
        let mut ctx = ExecCtx { m, callback, arg, aborted: false };
        let rc = unsafe {
            ffi::sqlite3_exec(raw, s.as_ptr(), Some(exec_trampoline), (&mut ctx as *mut ExecCtx).cast(), &mut err)
        };
        let _ = ctx.aborted;
        rc
    };
    if errmsg != 0 {
        if err.is_null() {
            m.mem_mut().write_u32(errmsg, 0);
        } else {
            let b = unsafe { CStr::from_ptr(err) }.to_bytes().to_vec();
            let g = m.heap.alloc(b.len() as u32 + 1);
            m.mem_mut().write_cstr(g, &b);
            m.mem_mut().write_u32(errmsg, g);
        }
    }
    if !err.is_null() {
        unsafe { ffi::sqlite3_free(err.cast()) };
    }
    m.ret_i32(rc);
}

fn sqlite3_free(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    if p != 0 {
        m.heap.free(p);
    }
}

fn sqlite3_bind_parameter_index(m: &mut Machine) {
    let (h, name): (GuestPtr, GuestPtr) = m.args();
    let Ok(cname) = CString::new(m.mem().cstr_bytes(name).to_vec()) else {
        m.ret_i32(0);
        return;
    };
    let r = stmt_raw(m, h).map(|raw| unsafe { ffi::sqlite3_bind_parameter_index(raw, cname.as_ptr()) }).unwrap_or(0);
    m.ret_i32(r);
}

fn register_function(raw: *mut ffi::sqlite3, f: &GuestFunction, index: usize) -> i32 {
    let Ok(name) = CString::new(f.name.clone()) else {
        return ffi::SQLITE_MISUSE;
    };
    let app = (index + 1) as *mut std::os::raw::c_void;
    unsafe { ffi::sqlite3_create_function_v2(raw, name.as_ptr(), f.nargs, f.encoding, app, Some(scalar_trampoline), None, None, None) }
}

extern "C" fn scalar_trampoline(ctx: *mut ffi::sqlite3_context, argc: i32, argv: *mut *mut ffi::sqlite3_value) {
    let Some(m) = vfs::machine() else {
        unsafe { ffi::sqlite3_result_error(ctx, c"SQLite function called without an active machine".as_ptr(), -1) };
        return;
    };
    let index = (unsafe { ffi::sqlite3_user_data(ctx) } as usize).wrapping_sub(1);
    let Some(f) = m.fw.sqlite.functions.get(index).cloned() else {
        unsafe { ffi::sqlite3_result_error(ctx, c"unknown SQLite function".as_ptr(), -1) };
        return;
    };
    let count = argc.max(0) as u32;
    let block = m.heap.alloc((count * 2 + 1) * 4);
    let handle = block + count * 8;
    for k in 0..count {
        let v = block + (count + k) * 4;
        m.mem_mut().write_u32(block + k * 4, v);
        m.mem_mut().write_u32(v, 0);
        m.fw.sqlite.values.insert(v, unsafe { *argv.add(k as usize) });
    }
    m.mem_mut().write_u32(handle, 0);
    m.fw.sqlite.contexts.insert(handle, (ctx, f.user_data));
    m.fw.sqlite.value_bufs.push(Vec::new());
    m.call_guest(f.func, &[handle, argc as u32, block]);
    for b in m.fw.sqlite.value_bufs.pop().unwrap_or_default() {
        m.heap.free(b);
    }
    for k in 0..count {
        m.fw.sqlite.values.remove(&(block + (count + k) * 4));
    }
    m.fw.sqlite.contexts.remove(&handle);
    m.heap.free(block);
}

fn sqlite3_create_function(m: &mut Machine) {
    let (h, name, nargs, encoding, user_data, func, step, fin): (GuestPtr, GuestPtr, i32, i32, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(raw) = db_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    if step != 0 || fin != 0 {
        m.crash("sqlite3_create_function with aggregate step/final callbacks is not implemented yet");
    }
    let fname = m.mem().cstr(name);
    for f in m.fw.sqlite.functions.iter_mut() {
        if f.db == h && f.name.eq_ignore_ascii_case(&fname) && f.nargs == nargs {
            f.live = false;
        }
    }
    let f = GuestFunction { db: h, name: fname, nargs, encoding, user_data, func, live: func != 0 };
    let rc = if func == 0 {
        let Ok(c) = CString::new(f.name.clone()) else {
            m.ret_i32(ffi::SQLITE_MISUSE);
            return;
        };
        unsafe { ffi::sqlite3_create_function_v2(raw, c.as_ptr(), nargs, encoding, std::ptr::null_mut(), None, None, None, None) }
    } else {
        let index = m.fw.sqlite.functions.len();
        m.fw.sqlite.functions.push(f.clone());
        register_function(raw, &f, index)
    };
    if rc != ffi::SQLITE_OK {
        if let Some(last) = m.fw.sqlite.functions.last_mut().filter(|_| func != 0) {
            last.live = false;
        }
        set_db_errmsg(m, h);
    }
    m.ret_i32(rc);
}

fn context_raw(m: &mut Machine, ctx: GuestPtr, what: &str) -> *mut ffi::sqlite3_context {
    match m.fw.sqlite.contexts.get(&ctx) {
        Some((raw, _)) => *raw,
        None => m.crash(&format!("{what} called with an invalid sqlite3_context {ctx:#x}")),
    }
}

fn value_raw(m: &mut Machine, v: GuestPtr, what: &str) -> *mut ffi::sqlite3_value {
    match m.fw.sqlite.values.get(&v) {
        Some(raw) => *raw,
        None => m.crash(&format!("{what} called with an invalid sqlite3_value {v:#x}")),
    }
}

fn sqlite3_user_data(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    let r = match m.fw.sqlite.contexts.get(&ctx) {
        Some((_, user)) => *user,
        None => m.crash(&format!("sqlite3_user_data called with an invalid sqlite3_context {ctx:#x}")),
    };
    m.ret_u32(r);
}

fn sqlite3_value_type(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_type");
    let r = unsafe { ffi::sqlite3_value_type(raw) };
    m.ret_i32(r);
}

fn sqlite3_value_int(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_int");
    let r = unsafe { ffi::sqlite3_value_int(raw) };
    m.ret_i32(r);
}

fn sqlite3_value_int64(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_int64");
    let r = unsafe { ffi::sqlite3_value_int64(raw) };
    m.ret_u64(r as u64);
}

fn sqlite3_value_double(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_double");
    let r = unsafe { ffi::sqlite3_value_double(raw) };
    m.ret_f64(r);
}

fn sqlite3_value_bytes(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_bytes");
    let r = unsafe { ffi::sqlite3_value_bytes(raw) };
    m.ret_i32(r);
}

fn value_copy(m: &mut Machine, p: *const u8, n: usize) -> GuestPtr {
    let bytes = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
    let g = m.heap.alloc(n as u32 + 1);
    m.mem_mut().write_cstr(g, &bytes);
    if let Some(frame) = m.fw.sqlite.value_bufs.last_mut() {
        frame.push(g);
    }
    g
}

fn sqlite3_value_text(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_text");
    let p = unsafe { ffi::sqlite3_value_text(raw) };
    if p.is_null() {
        m.ret_u32(0);
        return;
    }
    let n = unsafe { ffi::sqlite3_value_bytes(raw) } as usize;
    let g = value_copy(m, p, n);
    m.ret_u32(g);
}

fn sqlite3_value_blob(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let raw = value_raw(m, v, "sqlite3_value_blob");
    let p = unsafe { ffi::sqlite3_value_blob(raw) };
    if p.is_null() {
        m.ret_u32(0);
        return;
    }
    let n = unsafe { ffi::sqlite3_value_bytes(raw) } as usize;
    let g = value_copy(m, p.cast(), n);
    m.ret_u32(g);
}

fn sqlite3_result_int(m: &mut Machine) {
    let (ctx, v): (GuestPtr, i32) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_int");
    unsafe { ffi::sqlite3_result_int(raw, v) };
}

fn sqlite3_result_int64(m: &mut Machine) {
    let (ctx, v): (GuestPtr, i64) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_int64");
    unsafe { ffi::sqlite3_result_int64(raw, v) };
}

fn sqlite3_result_double(m: &mut Machine) {
    let (ctx, v): (GuestPtr, f64) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_double");
    unsafe { ffi::sqlite3_result_double(raw, v) };
}

fn sqlite3_result_null(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_null");
    unsafe { ffi::sqlite3_result_null(raw) };
}

fn result_bytes(m: &mut Machine, data: GuestPtr, n: i32, text: bool) -> Vec<u8> {
    let len = if n < 0 && text { m.mem().cstr_len(data) } else { n.max(0) as u32 };
    m.mem().bytes(data, len).to_vec()
}

fn sqlite3_result_text(m: &mut Machine) {
    let (ctx, text, n, destructor): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_text");
    if text == 0 {
        unsafe { ffi::sqlite3_result_null(raw) };
        return;
    }
    let bytes = result_bytes(m, text, n, true);
    unsafe { ffi::sqlite3_result_text(raw, bytes.as_ptr().cast(), bytes.len() as i32, ffi::SQLITE_TRANSIENT()) };
    if destructor != 0 && destructor != u32::MAX {
        m.call_guest(destructor, &[text]);
    }
}

fn sqlite3_result_blob(m: &mut Machine) {
    let (ctx, data, n, destructor): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_blob");
    if data == 0 {
        unsafe { ffi::sqlite3_result_null(raw) };
        return;
    }
    let bytes = result_bytes(m, data, n, false);
    unsafe { ffi::sqlite3_result_blob(raw, bytes.as_ptr().cast(), bytes.len() as i32, ffi::SQLITE_TRANSIENT()) };
    if destructor != 0 && destructor != u32::MAX {
        m.call_guest(destructor, &[data]);
    }
}

fn sqlite3_result_error(m: &mut Machine) {
    let (ctx, msg, n): (GuestPtr, GuestPtr, i32) = m.args();
    let raw = context_raw(m, ctx, "sqlite3_result_error");
    let bytes = result_bytes(m, msg, n, true);
    unsafe { ffi::sqlite3_result_error(raw, bytes.as_ptr().cast(), bytes.len() as i32) };
}

fn guest_cstr_copy(m: &mut Machine, p: *const std::os::raw::c_char) -> GuestPtr {
    if p.is_null() {
        return 0;
    }
    let b = unsafe { CStr::from_ptr(p) }.to_bytes().to_vec();
    let g = m.heap.alloc(b.len() as u32 + 1);
    m.mem_mut().write_cstr(g, &b);
    g
}

fn sqlite3_get_table(m: &mut Machine) {
    let (h, sql, result, nrow, ncol, errmsg): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(raw) = db_raw(m, h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
    let s = CString::new(m.mem().cstr_bytes(sql).to_vec()).unwrap_or_default();
    arm_hooks(m, h);
    let mut table: *mut *mut std::os::raw::c_char = std::ptr::null_mut();
    let mut rows = 0;
    let mut cols = 0;
    let mut err: *mut std::os::raw::c_char = std::ptr::null_mut();
    let rc = {
        let _active = vfs::enter(m);
        unsafe { ffi::sqlite3_get_table(raw, s.as_ptr(), &mut table, &mut rows, &mut cols, &mut err) }
    };
    if errmsg != 0 {
        let g = guest_cstr_copy(m, err);
        m.mem_mut().write_u32(errmsg, g);
    }
    if !err.is_null() {
        unsafe { ffi::sqlite3_free(err.cast()) };
    }
    let guest = if table.is_null() {
        0
    } else {
        let cells = ((rows + 1) * cols).max(0) as u32;
        let block = m.heap.alloc((cells + 1) * 4);
        m.mem_mut().write_u32(block, cells);
        for k in 0..cells {
            let g = guest_cstr_copy(m, unsafe { *table.add(k as usize) });
            m.mem_mut().write_u32(block + 4 + k * 4, g);
        }
        unsafe { ffi::sqlite3_free_table(table) };
        block + 4
    };
    if result != 0 {
        m.mem_mut().write_u32(result, guest);
    }
    if nrow != 0 {
        m.mem_mut().write_u32(nrow, rows as u32);
    }
    if ncol != 0 {
        m.mem_mut().write_u32(ncol, cols as u32);
    }
    if rc != ffi::SQLITE_OK {
        set_db_errmsg(m, h);
    }
    m.ret_i32(rc);
}

fn sqlite3_free_table(m: &mut Machine) {
    let (table,): (GuestPtr,) = m.args();
    if table == 0 {
        return;
    }
    let block = table - 4;
    let cells = m.mem().read_u32(block);
    for k in 0..cells {
        let p = m.mem().read_u32(table + k * 4);
        if p != 0 {
            m.heap.free(p);
        }
    }
    m.heap.free(block);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_sqlite3_create_function", sqlite3_create_function),
    ("_sqlite3_user_data", sqlite3_user_data),
    ("_sqlite3_value_type", sqlite3_value_type),
    ("_sqlite3_value_int", sqlite3_value_int),
    ("_sqlite3_value_int64", sqlite3_value_int64),
    ("_sqlite3_value_double", sqlite3_value_double),
    ("_sqlite3_value_bytes", sqlite3_value_bytes),
    ("_sqlite3_value_text", sqlite3_value_text),
    ("_sqlite3_value_blob", sqlite3_value_blob),
    ("_sqlite3_result_int", sqlite3_result_int),
    ("_sqlite3_result_int64", sqlite3_result_int64),
    ("_sqlite3_result_double", sqlite3_result_double),
    ("_sqlite3_result_null", sqlite3_result_null),
    ("_sqlite3_result_text", sqlite3_result_text),
    ("_sqlite3_result_blob", sqlite3_result_blob),
    ("_sqlite3_result_error", sqlite3_result_error),
    ("_sqlite3_get_table", sqlite3_get_table),
    ("_sqlite3_free_table", sqlite3_free_table),
    ("_sqlite3_bind_parameter_index", sqlite3_bind_parameter_index),
    ("_sqlite3_bind_int64", sqlite3_bind_int64),
    ("_sqlite3_bind_null", sqlite3_bind_null),
    ("_sqlite3_bind_parameter_count", sqlite3_bind_parameter_count),
    ("_sqlite3_changes", sqlite3_changes),
    ("_sqlite3_thread_cleanup", sqlite3_thread_cleanup),
    ("_sqlite3_threadsafe", sqlite3_threadsafe),
    ("_sqlite3_errcode", sqlite3_errcode),
    ("_sqlite3_column_count", sqlite3_column_count),
    ("_sqlite3_data_count", sqlite3_data_count),
    ("_sqlite3_column_type", sqlite3_column_type),
    ("_sqlite3_column_int64", sqlite3_column_int64),
    ("_sqlite3_column_name", sqlite3_column_name),
    ("_sqlite3_column_decltype", sqlite3_column_decltype),
    ("_sqlite3_libversion", sqlite3_libversion),
    ("_sqlite3_complete", sqlite3_complete),
    ("_sqlite3_open_v2", sqlite3_open_v2),
    ("_sqlite3_open", sqlite3_open),
    ("_sqlite3_busy_timeout", sqlite3_busy_timeout),
    ("_sqlite3_busy_handler", sqlite3_busy_handler),
    ("_sqlite3_sleep", sqlite3_sleep),
    ("_sqlite3_trace", sqlite3_trace),
    ("_sqlite3_last_insert_rowid", sqlite3_last_insert_rowid),
    ("_sqlite3_bind_blob", sqlite3_bind_blob),
    ("_sqlite3_column_bytes", sqlite3_column_bytes),
    ("_sqlite3_column_blob", sqlite3_column_blob),
    ("_sqlite3_close", sqlite3_close),
    ("_sqlite3_errmsg", sqlite3_errmsg),
    ("_sqlite3_prepare_v2", sqlite3_prepare_v2),
    ("_sqlite3_prepare", sqlite3_prepare),
    ("_sqlite3_clear_bindings", sqlite3_clear_bindings),
    ("_sqlite3_step", sqlite3_step),
    ("_sqlite3_reset", sqlite3_reset),
    ("_sqlite3_finalize", sqlite3_finalize),
    ("_sqlite3_next_stmt", sqlite3_next_stmt),
    ("_sqlite3_sql", sqlite3_sql),
    ("_sqlite3_bind_int", sqlite3_bind_int),
    ("_sqlite3_bind_double", sqlite3_bind_double),
    ("_sqlite3_bind_text", sqlite3_bind_text),
    ("_sqlite3_column_int", sqlite3_column_int),
    ("_sqlite3_column_double", sqlite3_column_double),
    ("_sqlite3_column_text", sqlite3_column_text),
    ("_sqlite3_exec", sqlite3_exec),
    ("_sqlite3_free", sqlite3_free),
];

pub const DATA: &[(&str, DataFn)] = &[];
pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;
    use crate::Machine;

    fn host_call(m: &mut Machine, name: &str, args: &[u32]) -> u32 {
        let f = crate::dyld::lookup_existing(m, name).unwrap_or(0);
        m.call_guest(f, args).0
    }

    fn twice(m: &mut Machine) {
        let (ctx, _argc, argv): (u32, i32, u32) = m.args();
        let v = m.mem().read_u32(argv);
        let n = host_call(m, "_sqlite3_value_int", &[v]);
        let scale = host_call(m, "_sqlite3_user_data", &[ctx]);
        host_call(m, "_sqlite3_result_int", &[ctx, n * scale]);
    }

    fn open(b: &mut Bench) -> u32 {
        let path = b.cstr(":memory:");
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_sqlite3_open", &[path, out]), 0);
        let db = b.read_u32(out);
        let sql = b.cstr("CREATE TABLE t(a INTEGER, b TEXT); INSERT INTO t VALUES(1,'x'); INSERT INTO t VALUES(2,NULL);");
        assert_eq!(b.call_u32("_sqlite3_exec", &[db, sql, 0, 0, 0]), 0);
        db
    }

    #[test]
    fn get_table_returns_header_and_rows() {
        let mut b = Bench::new();
        let db = open(&mut b);
        let sql = b.cstr("SELECT a, b FROM t ORDER BY a");
        let out = b.alloc(16);
        assert_eq!(b.call_u32("_sqlite3_get_table", &[db, sql, out, out + 4, out + 8, out + 12]), 0);
        let table = b.read_u32(out);
        assert_eq!((b.read_u32(out + 4), b.read_u32(out + 8), b.read_u32(out + 12)), (2, 2, 0));
        let cells: Vec<Option<String>> = (0..6)
            .map(|k| match b.read_u32(table + k * 4) {
                0 => None,
                p => Some(b.read_cstr(p)),
            })
            .collect();
        let want = [Some("a"), Some("b"), Some("1"), Some("x"), Some("2"), None].map(|c| c.map(String::from));
        assert_eq!(cells, want);
        b.call_u32("_sqlite3_free_table", &[table]);
        assert_eq!(b.call_u32("_sqlite3_close", &[db]), 0);
    }

    #[test]
    fn guest_scalar_function_runs_from_sql() {
        let mut b = Bench::new();
        let db = open(&mut b);
        let f = crate::dyld::host_fn_trampoline(&mut b.m, "twice", twice);
        let name = b.cstr("twice");
        assert_eq!(b.call_u32("_sqlite3_create_function", &[db, name, 1, 1, 3, f, 0, 0]), 0);
        let sql = b.cstr("SELECT sum(twice(a)) FROM t");
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_sqlite3_prepare_v2", &[db, sql, u32::MAX, out, 0]), 0);
        let st = b.read_u32(out);
        assert_eq!(b.call_u32("_sqlite3_step", &[st]), 100);
        assert_eq!(b.call_u32("_sqlite3_column_int", &[st, 0]), 9);
        assert_eq!(b.call_u32("_sqlite3_finalize", &[st]), 0);
        assert_eq!(b.call_u32("_sqlite3_close", &[db]), 0);
    }
}

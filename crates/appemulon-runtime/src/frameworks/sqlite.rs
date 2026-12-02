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
    let rc = unsafe { ffi::sqlite3_busy_timeout(raw, ms) };
    m.ret_i32(rc);
}

fn sqlite3_close(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let Some(db) = m.fw.sqlite.dbs.remove(&h) else {
        m.ret_i32(ffi::SQLITE_MISUSE);
        return;
    };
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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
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
    ("_sqlite3_open_v2", sqlite3_open_v2),
    ("_sqlite3_open", sqlite3_open),
    ("_sqlite3_busy_timeout", sqlite3_busy_timeout),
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

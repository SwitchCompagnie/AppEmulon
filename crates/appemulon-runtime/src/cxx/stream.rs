use super::string as cxxstr;
use crate::dyld::host_fn_trampoline;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};

pub const IOS_SIZE: u32 = 136;
pub const FILEBUF_SIZE: u32 = 516;
pub const STRINGBUF_SIZE: u32 = 40;

const IOS_PRECISION: u32 = 4;
const IOS_WIDTH: u32 = 8;
const IOS_FLAGS: u32 = 12;
const IOS_EXCEPTIONS: u32 = 16;
const IOS_STATE: u32 = 20;
const IOS_FILL: u32 = 116;
const IOS_FILL_INIT: u32 = 117;
const IOS_STREAMBUF: u32 = 120;

const BADBIT: u32 = 1;
const EOFBIT: u32 = 2;
const FAILBIT: u32 = 4;

const F_BOOLALPHA: u32 = 1;
const F_DEC: u32 = 2;
const F_HEX: u32 = 8;
const F_LEFT: u32 = 32;
const F_OCT: u32 = 64;
const F_SHOWBASE: u32 = 512;
const F_SHOWPOS: u32 = 2048;
const F_SKIPWS: u32 = 4096;
const F_UPPERCASE: u32 = 16384;
const F_FIXED: u32 = 4;
const F_SCIENTIFIC: u32 = 256;
const F_SHOWPOINT: u32 = 1024;

const MODE_APP: u32 = 1;
const MODE_ATE: u32 = 2;
const MODE_IN: u32 = 8;
const MODE_OUT: u32 = 16;
const MODE_TRUNC: u32 = 32;

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Backing {
    Stdout,
    Stderr,
    Text { data: Vec<u8>, read: usize, write: usize },
    File {
        #[serde(with = "crate::savestate::opt_file")]
        file: Option<std::fs::File>,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct StreamState {
    pub object: GuestPtr,
    pub buf: GuestPtr,
    pub backing: Backing,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Streams {
    pub by_ios: HashMap<GuestPtr, StreamState>,
    pub buf_to_ios: HashMap<GuestPtr, GuestPtr>,
    #[serde(with = "crate::savestate::static_keys")]
    vtables: HashMap<&'static str, GuestPtr>,
    pub cout: GuestPtr,
    pub cerr: GuestPtr,
    #[serde(default)]
    pub cin: GuestPtr,
    locale_impl: GuestPtr,
    #[serde(default)]
    classic_locale: GuestPtr,
    locale_ids: u32,
    ctype_char: GuestPtr,
    ctype_wchar: GuestPtr,
}

fn ios_of(m: &Machine, p: GuestPtr) -> GuestPtr {
    let vptr = m.mem().read_u32(p);
    let off = m.mem().read_i32(vptr - 12);
    (p as i32 + off) as u32
}

fn dtor_complete(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    destroy(m, this);
    m.ret_u32(this);
}

fn dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vptr = m.mem().read_u32(this);
    let top = m.mem().read_i32(vptr - 8);
    let whole = (this as i32 + top) as u32;
    destroy(m, this);
    m.heap.free(whole);
}

fn vtable(m: &mut Machine, key: &'static str, vbase: i32, top: i32) -> GuestPtr {
    if !m.fw.cxx.streams.vtables.contains_key(key) {
        if let Some((name, _)) = GROUPS.iter().find(|(_, parts)| parts.iter().any(|p| p.0 == key)) {
            vtable_group(m, name);
        }
    }
    if let Some(v) = m.fw.cxx.streams.vtables.get(key) {
        return *v;
    }
    let base = m.alloc_static(64);
    let d1 = host_fn_trampoline(m, "std::stream::~stream()", dtor_complete);
    let d0 = host_fn_trampoline(m, "std::stream::~stream() deleting", dtor_deleting);
    let mem = m.mem_mut();
    mem.write_u32(base, vbase as u32);
    mem.write_u32(base + 4, top as u32);
    mem.write_u32(base + 8, 0);
    mem.write_u32(base + 12, d1);
    mem.write_u32(base + 16, d0);
    let v = base + 12;
    m.fw.cxx.streams.vtables.insert(key, v);
    v
}

fn streambuf_vtable(m: &mut Machine) -> GuestPtr {
    if let Some(v) = m.fw.cxx.streams.vtables.get("streambuf") {
        return *v;
    }
    let slots: [(&str, HostFn); 14] = [
        ("std::stringbuf::~stringbuf()", hsb_d1),
        ("std::stringbuf::~stringbuf() deleting", hsb_d0),
        ("std::stringbuf::imbue", hsb_imbue),
        ("std::stringbuf::setbuf", hsb_setbuf),
        ("std::stringbuf::seekoff", hsb_seekoff),
        ("std::stringbuf::seekpos", hsb_seekpos),
        ("std::stringbuf::sync", hsb_sync),
        ("std::stringbuf::showmanyc", hsb_showmanyc),
        ("std::stringbuf::xsgetn", hsb_xsgetn),
        ("std::stringbuf::underflow", hsb_underflow),
        ("std::stringbuf::uflow", hsb_uflow),
        ("std::stringbuf::pbackfail", hsb_pbackfail),
        ("std::stringbuf::xsputn", hsb_xsputn),
        ("std::stringbuf::overflow", hsb_overflow),
    ];
    let v = slot_vtable(m, &slots);
    m.fw.cxx.streams.vtables.insert("streambuf", v);
    v
}

fn slot_vtable(m: &mut Machine, slots: &[(&str, HostFn)]) -> GuestPtr {
    let base = m.alloc_static(8 + slots.len() as u32 * 4);
    m.mem_mut().write_u32(base, 0);
    m.mem_mut().write_u32(base + 4, 0);
    for (i, (name, f)) in slots.iter().enumerate() {
        let t = host_fn_trampoline(m, name, *f);
        m.mem_mut().write_u32(base + 8 + i as u32 * 4, t);
    }
    base + 8
}

fn base_streambuf_vtable(m: &mut Machine) -> GuestPtr {
    if let Some(v) = m.fw.cxx.streams.vtables.get("basic_streambuf") {
        return *v;
    }
    let slots: [(&str, HostFn); 14] = [
        ("std::streambuf::~streambuf()", base_d1),
        ("std::streambuf::~streambuf() deleting", base_d0),
        ("std::streambuf::imbue", base_imbue),
        ("std::streambuf::setbuf", base_setbuf),
        ("std::streambuf::seekoff", base_seek_fail),
        ("std::streambuf::seekpos", base_seek_fail),
        ("std::streambuf::sync", base_sync),
        ("std::streambuf::showmanyc", base_showmanyc),
        ("std::streambuf::xsgetn", base_xsgetn),
        ("std::streambuf::underflow", base_eof),
        ("std::streambuf::uflow", base_uflow),
        ("std::streambuf::pbackfail", base_eof1),
        ("std::streambuf::xsputn", base_xsputn),
        ("std::streambuf::overflow", base_eof1),
    ];
    let v = slot_vtable(m, &slots);
    m.fw.cxx.streams.vtables.insert("basic_streambuf", v);
    v
}

const EOF: i32 = -1;
const SB_EBACK: u32 = 4;
const SB_GPTR: u32 = 8;
const SB_EGPTR: u32 = 12;
const SB_PBASE: u32 = 16;
const SB_PPTR: u32 = 20;
const SB_EPPTR: u32 = 24;
const SLOT_SEEKOFF: u32 = 4;
const SLOT_SYNC: u32 = 6;
const SLOT_UNDERFLOW: u32 = 9;
const SLOT_UFLOW: u32 = 10;
const SLOT_PBACKFAIL: u32 = 11;
const SLOT_XSPUTN: u32 = 12;
const SLOT_OVERFLOW: u32 = 13;
const FPOS_SIZE: u32 = 136;

fn slot_fn(m: &Machine, buf: GuestPtr, slot: u32) -> GuestPtr {
    let vt = m.mem().read_u32(buf);
    m.mem().read_u32(vt + slot * 4)
}

fn vcall(m: &mut Machine, buf: GuestPtr, slot: u32, args: &[u32]) -> u32 {
    let f = slot_fn(m, buf, slot);
    let mut all = vec![buf];
    all.extend_from_slice(args);
    m.call_guest(f, &all).0
}

fn sb_bump(m: &mut Machine, buf: GuestPtr) -> i32 {
    let g = m.mem().read_u32(buf + SB_GPTR);
    let e = m.mem().read_u32(buf + SB_EGPTR);
    if g < e {
        let c = m.mem().read_u8(g);
        m.mem_mut().write_u32(buf + SB_GPTR, g + 1);
        return c as i32;
    }
    vcall(m, buf, SLOT_UFLOW, &[]) as i32
}

fn sb_unget(m: &mut Machine, buf: GuestPtr) -> bool {
    let b = m.mem().read_u32(buf + SB_EBACK);
    let g = m.mem().read_u32(buf + SB_GPTR);
    if b < g {
        m.mem_mut().write_u32(buf + SB_GPTR, g - 1);
        return true;
    }
    vcall(m, buf, SLOT_PBACKFAIL, &[EOF as u32]) as i32 != EOF
}

fn sb_putn(m: &mut Machine, buf: GuestPtr, bytes: &[u8]) -> bool {
    let p = m.mem().read_u32(buf + SB_PPTR);
    let e = m.mem().read_u32(buf + SB_EPPTR);
    let n = bytes.len() as u32;
    if p != 0 && e >= p && e - p >= n {
        m.mem_mut().write_bytes(p, bytes);
        m.mem_mut().write_u32(buf + SB_PPTR, p + n);
        return true;
    }
    let tmp = m.heap.alloc(n.max(1));
    m.mem_mut().write_bytes(tmp, bytes);
    let r = vcall(m, buf, SLOT_XSPUTN, &[tmp, n]);
    m.heap.free(tmp);
    r == n
}

fn sb_seek(m: &mut Machine, buf: GuestPtr, off: i64, dir: u32, mode: u32) -> i64 {
    let f = slot_fn(m, buf, SLOT_SEEKOFF);
    let dest = m.heap.alloc(FPOS_SIZE);
    m.mem_mut().fill(dest, 0, FPOS_SIZE);
    m.call_guest(f, &[dest, buf, off as u64 as u32, (off as u64 >> 32) as u32, dir, mode]);
    let r = m.mem().read_u64(dest) as i64;
    m.heap.free(dest);
    r
}

fn registered(m: &Machine, ios: GuestPtr) -> bool {
    m.fw.cxx.streams.by_ios.contains_key(&ios)
}

fn guest_buf(m: &Machine, ios: GuestPtr) -> GuestPtr {
    m.mem().read_u32(ios + IOS_STREAMBUF)
}

fn host_ios_of_buf(m: &mut Machine, buf: GuestPtr, what: &str) -> GuestPtr {
    match m.fw.cxx.streams.buf_to_ios.get(&buf).copied() {
        Some(i) => i,
        None => m.crash(&format!("std::{what} on a stream buffer that was constructed inline by the app (inline std::basic_stringbuf/basic_filebuf construction is not implemented)")),
    }
}

const FILEBUF_FILE: u32 = 76;

fn basic_file_is_open(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let ios = host_ios_of_buf(m, this - FILEBUF_FILE, "__basic_file::is_open");
    let open = matches!(m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing), Some(Backing::File { file: Some(_) }));
    m.ret_bool(open);
}

fn hsb_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if native(m, this) {
        return native_d1(m);
    }
    filebuf_release(m, this);
    m.ret_u32(this);
}

fn hsb_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if native(m, this) {
        return native_d0(m);
    }
    if standalone_filebuf(m, this).is_some() {
        return filebuf_dtor_deleting(m);
    }
    m.crash("deleting a std::basic_stringbuf/basic_filebuf that is embedded in a stream object");
}

fn hsb_imbue(m: &mut Machine) {
    let (_this, _loc): (GuestPtr, GuestPtr) = m.args();
}

fn hsb_setbuf(m: &mut Machine) {
    let (this, _s, _n): (GuestPtr, GuestPtr, i32) = m.args();
    m.ret_u32(this);
}

fn write_fpos(m: &mut Machine, dest: GuestPtr, v: i64) {
    m.mem_mut().fill(dest, 0, FPOS_SIZE);
    m.mem_mut().write_u64(dest, v as u64);
}

fn hsb_seekoff(m: &mut Machine) {
    let (dest, (this, off, dir, _mode)): (GuestPtr, (GuestPtr, i64, u32, u32)) = m.args_stret();
    if native(m, this) {
        return native_seekoff(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::pubseekoff");
    let to = match dir {
        0 => SeekFrom::Start(off.max(0) as u64),
        1 => SeekFrom::Current(off),
        _ => SeekFrom::End(off),
    };
    let r = if seek_to(m, ios, to) { file_position(m, ios).map(|p| p as i64).unwrap_or(-1) } else { -1 };
    write_fpos(m, dest, r);
}

fn hsb_seekpos(m: &mut Machine) {
    let (dest, (this, off)): (GuestPtr, (GuestPtr, i64)) = m.args_stret();
    if native(m, this) {
        return native_seekpos(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::pubseekpos");
    let r = if seek_to(m, ios, SeekFrom::Start(off.max(0) as u64)) { off } else { -1 };
    write_fpos(m, dest, r);
}

fn flush_backing(m: &mut Machine, ios: GuestPtr) {
    match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::Stdout) => {
            let _ = std::io::stdout().flush();
        }
        Some(Backing::File { file: Some(f) }) => {
            let _ = f.flush();
        }
        _ => {}
    }
}

fn hsb_sync(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if native(m, this) {
        return native_sync(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::pubsync");
    flush_backing(m, ios);
    m.ret_i32(0);
}

fn hsb_showmanyc(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if native(m, this) {
        return native_showmanyc(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::in_avail");
    let r = match m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing) {
        Some(Backing::Text { data, read, .. }) => {
            if *read >= data.len() {
                -1
            } else {
                (data.len() - *read) as i32
            }
        }
        _ => 0,
    };
    m.ret_i32(r);
}

fn hsb_xsgetn(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    if native(m, this) {
        return base_xsgetn(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::sgetn");
    let mut got = 0;
    while got < n.max(0) {
        match read_byte(m, ios) {
            Some(c) => {
                m.mem_mut().write_u8(s + got as u32, c);
                got += 1;
            }
            None => break,
        }
    }
    m.ret_i32(got);
}

fn hsb_underflow(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if native(m, this) {
        return native_underflow(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::sgetc");
    let r = match read_byte(m, ios) {
        Some(c) => {
            unread(m, ios);
            c as i32
        }
        None => EOF,
    };
    m.ret_i32(r);
}

fn hsb_uflow(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if native(m, this) {
        return base_uflow(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::sbumpc");
    let r = read_byte(m, ios).map(|c| c as i32).unwrap_or(EOF);
    m.ret_i32(r);
}

fn hsb_pbackfail(m: &mut Machine) {
    let (this, c): (GuestPtr, i32) = m.args();
    if native(m, this) {
        return native_pbackfail(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::sputbackc");
    let can = match m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing) {
        Some(Backing::Text { read, .. }) => *read > 0,
        Some(Backing::File { file: Some(_) }) => true,
        _ => false,
    };
    if !can {
        m.ret_i32(EOF);
        return;
    }
    unread(m, ios);
    m.ret_i32(if c == EOF { 0 } else { c });
}

fn hsb_xsputn(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    if native(m, this) {
        return base_xsputn(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::sputn");
    let bytes = m.mem().bytes(s, n.max(0) as u32).to_vec();
    let before = state(m, ios) & BADBIT;
    write_out(m, ios, &bytes);
    let failed = before == 0 && state(m, ios) & BADBIT != 0;
    m.ret_i32(if failed { 0 } else { n.max(0) });
}

fn hsb_overflow(m: &mut Machine) {
    let (this, c): (GuestPtr, i32) = m.args();
    if native(m, this) {
        return native_overflow(m);
    }
    let ios = host_ios_of_buf(m, this, "basic_streambuf::overflow");
    if c == EOF {
        m.ret_i32(0);
        return;
    }
    write_out(m, ios, &[c as u8]);
    m.ret_i32(c);
}

fn base_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn base_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if !m.heap.free(this) {
        m.crash(&format!("deleting std::basic_streambuf {this:#x} that was not allocated with operator new"));
    }
}

fn base_imbue(m: &mut Machine) {
    let (_this, _loc): (GuestPtr, GuestPtr) = m.args();
}

fn base_setbuf(m: &mut Machine) {
    let (this, _s, _n): (GuestPtr, GuestPtr, i32) = m.args();
    m.ret_u32(this);
}

fn base_seek_fail(m: &mut Machine) {
    let dest = m.cpu.reg(0);
    write_fpos(m, dest, -1);
}

fn base_sync(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    m.ret_i32(0);
}

fn base_showmanyc(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    m.ret_i32(0);
}

fn base_eof(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    m.ret_i32(EOF);
}

fn base_eof1(m: &mut Machine) {
    let (_this, _c): (GuestPtr, i32) = m.args();
    m.ret_i32(EOF);
}

fn base_uflow(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let c = vcall(m, this, SLOT_UNDERFLOW, &[]) as i32;
    if c == EOF {
        m.ret_i32(EOF);
        return;
    }
    let g = m.mem().read_u32(this + SB_GPTR);
    let ch = m.mem().read_u8(g);
    m.mem_mut().write_u32(this + SB_GPTR, g + 1);
    m.ret_i32(ch as i32);
}

fn base_xsgetn(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    let n = n.max(0) as u32;
    let mut done = 0u32;
    while done < n {
        let g = m.mem().read_u32(this + SB_GPTR);
        let e = m.mem().read_u32(this + SB_EGPTR);
        if g < e {
            let k = (e - g).min(n - done);
            m.mem_mut().copy_within(g, s + done, k);
            m.mem_mut().write_u32(this + SB_GPTR, g + k);
            done += k;
            continue;
        }
        let c = vcall(m, this, SLOT_UFLOW, &[]) as i32;
        if c == EOF {
            break;
        }
        m.mem_mut().write_u8(s + done, c as u8);
        done += 1;
    }
    m.ret_i32(done as i32);
}

fn base_xsputn(m: &mut Machine) {
    let (this, s, n): (GuestPtr, GuestPtr, i32) = m.args();
    let n = n.max(0) as u32;
    let mut done = 0u32;
    while done < n {
        let p = m.mem().read_u32(this + SB_PPTR);
        let e = m.mem().read_u32(this + SB_EPPTR);
        if p < e {
            let k = (e - p).min(n - done);
            m.mem_mut().copy_within(s + done, p, k);
            m.mem_mut().write_u32(this + SB_PPTR, p + k);
            done += k;
            continue;
        }
        let c = m.mem().read_u8(s + done) as u32;
        if vcall(m, this, SLOT_OVERFLOW, &[c]) as i32 == EOF {
            break;
        }
        done += 1;
    }
    m.ret_i32(done as i32);
}

fn stringbuf_m_sync(m: &mut Machine) {
    let (this, base, i, o): (GuestPtr, GuestPtr, u32, u32) = m.args();
    sync_ptrs(m, this, base, i, o);
}

const LOCALE_FACETS: u32 = 64;

fn locale_impl(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.streams.locale_impl == 0 {
        let p = m.alloc_static(64);
        m.mem_mut().fill(p, 0, 64);
        let facets = m.alloc_static(LOCALE_FACETS * 4);
        m.mem_mut().fill(facets, 0, LOCALE_FACETS * 4);
        let caches = m.alloc_static(LOCALE_FACETS * 4);
        m.mem_mut().fill(caches, 0, LOCALE_FACETS * 4);
        m.mem_mut().write_u32(p, 0x4000_0000);
        m.mem_mut().write_u32(p + 4, facets);
        m.mem_mut().write_u32(p + 8, LOCALE_FACETS);
        m.mem_mut().write_u32(p + 12, caches);
        m.fw.cxx.streams.locale_impl = p;
    }
    m.fw.cxx.streams.locale_impl
}

fn facet_index(m: &mut Machine, id: GuestPtr) -> u32 {
    if m.mem().read_u32(id) == 0 {
        m.fw.cxx.streams.locale_ids += 1;
        let n = m.fw.cxx.streams.locale_ids;
        if n > LOCALE_FACETS {
            m.crash("std::locale: more facet kinds than the emulated locale table holds");
        }
        m.mem_mut().write_u32(id, n);
    }
    m.mem().read_u32(id) - 1
}

fn install_facet(m: &mut Machine, id: GuestPtr, facet: GuestPtr) {
    let idx = facet_index(m, id);
    let imp = locale_impl(m);
    let facets = m.mem().read_u32(imp + 4);
    m.mem_mut().write_u32(facets + idx * 4, facet);
}

fn locale_id_m_id(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = facet_index(m, this);
    m.ret_u32(r);
}

fn locale_named(m: &mut Machine) {
    let (this, name): (GuestPtr, GuestPtr) = m.args();
    if name == 0 {
        super::except::throw_std(m, "St13runtime_error", "locale::locale NULL not valid");
    }
    let n = m.mem().cstr(name);
    if !matches!(n.as_str(), "C" | "" | "POSIX") {
        super::except::throw_std(m, "St13runtime_error", "locale::facet::_S_create_c_locale name not valid");
    }
    let imp = locale_impl(m);
    m.mem_mut().write_u32(this, imp);
    m.ret_u32(this);
}

fn facet_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

fn facet_d0(m: &mut Machine) {
    m.crash("deleting a standard std::locale facet");
}

fn upper_char(c: u32) -> u32 {
    if c < 128 { (c as u8).to_ascii_uppercase() as u32 } else { c }
}

fn lower_char(c: u32) -> u32 {
    if c < 128 { (c as u8).to_ascii_lowercase() as u32 } else { c }
}

fn ct_toupper(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(upper_char(c & 0xff) as u8 as i8 as i32 as u32);
}

fn ct_tolower(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(lower_char(c & 0xff) as u8 as i8 as i32 as u32);
}

fn ct_map_range(m: &mut Machine, f: fn(u32) -> u32, width: u32) {
    let (_this, lo, hi): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    while p < hi {
        if width == 1 {
            let c = m.mem().read_u8(p) as u32;
            m.mem_mut().write_u8(p, f(c) as u8);
        } else {
            let c = m.mem().read_u32(p);
            m.mem_mut().write_u32(p, f(c));
        }
        p += width;
    }
    m.ret_u32(hi);
}

fn ct_toupper_range(m: &mut Machine) {
    ct_map_range(m, upper_char, 1);
}

fn ct_tolower_range(m: &mut Machine) {
    ct_map_range(m, lower_char, 1);
}

fn ct_widen(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(c & 0xff);
}

fn ct_copy_range(m: &mut Machine) {
    let (_this, lo, hi, dest): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if hi > lo {
        m.mem_mut().copy_within(lo, dest, hi - lo);
    }
    m.ret_u32(hi);
}

fn ct_narrow(m: &mut Machine) {
    let (_this, c, _dfault): (GuestPtr, u32, u32) = m.args();
    m.ret_u32(c & 0xff);
}

fn ct_narrow_range(m: &mut Machine) {
    let (_this, lo, hi, _dfault, dest): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if hi > lo {
        m.mem_mut().copy_within(lo, dest, hi - lo);
    }
    m.ret_u32(hi);
}

fn ctype_char_facet(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.streams.ctype_char != 0 {
        return m.fw.cxx.streams.ctype_char;
    }
    let slots: [(&str, HostFn); 10] = [
        ("std::ctype<char>::~ctype()", facet_d1),
        ("std::ctype<char>::~ctype() deleting", facet_d0),
        ("std::ctype<char>::do_toupper", ct_toupper),
        ("std::ctype<char>::do_toupper(range)", ct_toupper_range),
        ("std::ctype<char>::do_tolower", ct_tolower),
        ("std::ctype<char>::do_tolower(range)", ct_tolower_range),
        ("std::ctype<char>::do_widen", ct_widen),
        ("std::ctype<char>::do_widen(range)", ct_copy_range),
        ("std::ctype<char>::do_narrow", ct_narrow),
        ("std::ctype<char>::do_narrow(range)", ct_narrow_range),
    ];
    let vt = slot_vtable(m, &slots);
    let rune = crate::libc::ctype::rune_locale(m);
    let runetype = rune + 0x34;
    let maplower = runetype + 1024;
    let mapupper = maplower + 1024;
    let f = m.alloc_static(548);
    m.mem_mut().fill(f, 0, 548);
    m.mem_mut().write_u32(f, vt);
    m.mem_mut().write_u32(f + 4, 0x4000_0000);
    m.mem_mut().write_u32(f + 16, mapupper);
    m.mem_mut().write_u32(f + 20, maplower);
    m.mem_mut().write_u32(f + 24, runetype);
    m.mem_mut().write_u8(f + 28, 1);
    for i in 0..256u32 {
        m.mem_mut().write_u8(f + 29 + i, i as u8);
        m.mem_mut().write_u8(f + 285 + i, i as u8);
    }
    m.mem_mut().write_u8(f + 541, 1);
    m.fw.cxx.streams.ctype_char = f;
    f
}

fn wide_class(c: u32) -> u32 {
    if c < 256 { crate::libc::ctype::class_bits(c) } else { 0 }
}

fn wct_is(m: &mut Machine) {
    let (_this, mask, c): (GuestPtr, u32, u32) = m.args();
    m.ret_bool(wide_class(c) & mask != 0);
}

fn wct_is_range(m: &mut Machine) {
    let (_this, lo, hi, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    let mut o = out;
    while p < hi {
        let c = m.mem().read_u32(p);
        m.mem_mut().write_u32(o, wide_class(c));
        p += 4;
        o += 4;
    }
    m.ret_u32(hi);
}

fn wct_scan(m: &mut Machine, want: bool) {
    let (_this, mask, lo, hi): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    while p < hi {
        let c = m.mem().read_u32(p);
        if (wide_class(c) & mask != 0) == want {
            break;
        }
        p += 4;
    }
    m.ret_u32(p);
}

fn wct_scan_is(m: &mut Machine) {
    wct_scan(m, true);
}

fn wct_scan_not(m: &mut Machine) {
    wct_scan(m, false);
}

fn wide_upper(c: u32) -> u32 {
    char::from_u32(c).map(|ch| {
        let mut u = ch.to_uppercase();
        match (u.next(), u.next()) {
            (Some(x), None) => x as u32,
            _ => c,
        }
    }).unwrap_or(c)
}

fn wide_lower(c: u32) -> u32 {
    char::from_u32(c).map(|ch| {
        let mut l = ch.to_lowercase();
        match (l.next(), l.next()) {
            (Some(x), None) => x as u32,
            _ => c,
        }
    }).unwrap_or(c)
}

fn wct_toupper(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(wide_upper(c));
}

fn wct_tolower(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(wide_lower(c));
}

fn wct_toupper_range(m: &mut Machine) {
    ct_map_range(m, wide_upper, 4);
}

fn wct_tolower_range(m: &mut Machine) {
    ct_map_range(m, wide_lower, 4);
}

fn wct_widen(m: &mut Machine) {
    let (_this, c): (GuestPtr, u32) = m.args();
    m.ret_u32(c & 0xff);
}

fn wct_widen_range(m: &mut Machine) {
    let (_this, lo, hi, dest): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut p = lo;
    let mut o = dest;
    while p < hi {
        let c = m.mem().read_u8(p) as u32;
        m.mem_mut().write_u32(o, c);
        p += 1;
        o += 4;
    }
    m.ret_u32(hi);
}

fn wct_narrow(m: &mut Machine) {
    let (_this, c, dfault): (GuestPtr, u32, u32) = m.args();
    m.ret_u32(if c < 128 { c } else { dfault & 0xff });
}

fn wct_narrow_range(m: &mut Machine) {
    let (_this, lo, hi, dfault, dest): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let mut p = lo;
    let mut o = dest;
    while p < hi {
        let c = m.mem().read_u32(p);
        m.mem_mut().write_u8(o, if c < 128 { c as u8 } else { dfault as u8 });
        p += 4;
        o += 1;
    }
    m.ret_u32(hi);
}

fn ctype_wchar_facet(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.streams.ctype_wchar != 0 {
        return m.fw.cxx.streams.ctype_wchar;
    }
    let slots: [(&str, HostFn); 14] = [
        ("std::ctype<wchar_t>::~ctype()", facet_d1),
        ("std::ctype<wchar_t>::~ctype() deleting", facet_d0),
        ("std::ctype<wchar_t>::do_is", wct_is),
        ("std::ctype<wchar_t>::do_is(range)", wct_is_range),
        ("std::ctype<wchar_t>::do_scan_is", wct_scan_is),
        ("std::ctype<wchar_t>::do_scan_not", wct_scan_not),
        ("std::ctype<wchar_t>::do_toupper", wct_toupper),
        ("std::ctype<wchar_t>::do_toupper(range)", wct_toupper_range),
        ("std::ctype<wchar_t>::do_tolower", wct_tolower),
        ("std::ctype<wchar_t>::do_tolower(range)", wct_tolower_range),
        ("std::ctype<wchar_t>::do_widen", wct_widen),
        ("std::ctype<wchar_t>::do_widen(range)", wct_widen_range),
        ("std::ctype<wchar_t>::do_narrow", wct_narrow),
        ("std::ctype<wchar_t>::do_narrow(range)", wct_narrow_range),
    ];
    let vt = slot_vtable(m, &slots);
    let f = m.alloc_static(2048);
    m.mem_mut().fill(f, 0, 2048);
    m.mem_mut().write_u32(f, vt);
    m.mem_mut().write_u32(f + 4, 0x4000_0000);
    m.fw.cxx.streams.ctype_wchar = f;
    f
}

fn np_decimal(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    m.ret_u32('.' as u32);
}

fn np_thousands(m: &mut Machine) {
    let (_this,): (GuestPtr,) = m.args();
    m.ret_u32(',' as u32);
}

fn np_grouping(m: &mut Machine) {
    let (dest, (_this,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    cxxstr::construct(m, dest, b"");
}

fn np_truename(m: &mut Machine) {
    let (dest, (_this,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    super::wstring::construct_str(m, dest, "true");
}

fn np_falsename(m: &mut Machine) {
    let (dest, (_this,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    super::wstring::construct_str(m, dest, "false");
}

fn numpunct_wchar_facet(m: &mut Machine) -> GuestPtr {
    let slots: [(&str, HostFn); 7] = [
        ("std::numpunct<wchar_t>::~numpunct()", facet_d1),
        ("std::numpunct<wchar_t>::~numpunct() deleting", facet_d0),
        ("std::numpunct<wchar_t>::do_decimal_point", np_decimal),
        ("std::numpunct<wchar_t>::do_thousands_sep", np_thousands),
        ("std::numpunct<wchar_t>::do_grouping", np_grouping),
        ("std::numpunct<wchar_t>::do_truename", np_truename),
        ("std::numpunct<wchar_t>::do_falsename", np_falsename),
    ];
    facet_object(m, &slots)
}

fn facet_id(m: &mut Machine, facet: GuestPtr) -> GuestPtr {
    let id = m.alloc_static(4);
    m.mem_mut().write_u32(id, 0);
    install_facet(m, id, facet);
    id
}

fn facet_object(m: &mut Machine, slots: &[(&str, HostFn)]) -> GuestPtr {
    let vt = slot_vtable(m, slots);
    let f = m.alloc_static(64);
    m.mem_mut().fill(f, 0, 64);
    m.mem_mut().write_u32(f, vt);
    m.mem_mut().write_u32(f + 4, 0x4000_0000);
    f
}

fn numpunct_wchar_id(m: &mut Machine) -> GuestPtr {
    let f = numpunct_wchar_facet(m);
    facet_id(m, f)
}

fn np_truename_char(m: &mut Machine) {
    let (dest, (_this,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    cxxstr::construct(m, dest, b"true");
}

fn np_falsename_char(m: &mut Machine) {
    let (dest, (_this,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    cxxstr::construct(m, dest, b"false");
}

fn numpunct_char_id(m: &mut Machine) -> GuestPtr {
    let slots: [(&str, HostFn); 7] = [
        ("std::numpunct<char>::~numpunct()", facet_d1),
        ("std::numpunct<char>::~numpunct() deleting", facet_d0),
        ("std::numpunct<char>::do_decimal_point", np_decimal),
        ("std::numpunct<char>::do_thousands_sep", np_thousands),
        ("std::numpunct<char>::do_grouping", np_grouping),
        ("std::numpunct<char>::do_truename", np_truename_char),
        ("std::numpunct<char>::do_falsename", np_falsename_char),
    ];
    let f = facet_object(m, &slots);
    facet_id(m, f)
}

fn collate_compare(m: &mut Machine) {
    let (_this, lo1, hi1, lo2, hi2): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let a = m.mem().bytes(lo1, hi1.saturating_sub(lo1)).to_vec();
    let b = m.mem().bytes(lo2, hi2.saturating_sub(lo2));
    let r = match a.as_slice().cmp(b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    m.ret_i32(r);
}

fn collate_transform(m: &mut Machine) {
    let (dest, (_this, lo, hi)): (GuestPtr, (GuestPtr, GuestPtr, GuestPtr)) = m.args_stret();
    let text = m.mem().bytes(lo, hi.saturating_sub(lo)).to_vec();
    cxxstr::construct(m, dest, &text);
}

fn collate_hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |h, &c| (c as i8 as i32 as u32).wrapping_add(h.rotate_left(7)))
}

fn collate_do_hash(m: &mut Machine) {
    let (_this, lo, hi): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let r = collate_hash(m.mem().bytes(lo, hi.saturating_sub(lo)));
    m.ret_u32(r);
}

fn collate_char_id(m: &mut Machine) -> GuestPtr {
    let slots: [(&str, HostFn); 5] = [
        ("std::collate<char>::~collate()", facet_d1),
        ("std::collate<char>::~collate() deleting", facet_d0),
        ("std::collate<char>::do_compare", collate_compare),
        ("std::collate<char>::do_transform", collate_transform),
        ("std::collate<char>::do_hash", collate_do_hash),
    ];
    let f = facet_object(m, &slots);
    facet_id(m, f)
}

fn messages_open(m: &mut Machine) {
    let (_this, _name, _loc): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.ret_i32(0);
}

fn messages_get(m: &mut Machine) {
    let (dest, (_this, _catalog, _set, _id, dfault)): (GuestPtr, (GuestPtr, i32, i32, i32, GuestPtr)) = m.args_stret();
    let text = cxxstr::contents(m, dfault);
    cxxstr::construct(m, dest, &text);
}

fn messages_close(m: &mut Machine) {
    let (_this, _catalog): (GuestPtr, i32) = m.args();
}

fn messages_char_id(m: &mut Machine) -> GuestPtr {
    let slots: [(&str, HostFn); 5] = [
        ("std::messages<char>::~messages()", facet_d1),
        ("std::messages<char>::~messages() deleting", facet_d0),
        ("std::messages<char>::do_open", messages_open),
        ("std::messages<char>::do_get", messages_get),
        ("std::messages<char>::do_close", messages_close),
    ];
    let f = facet_object(m, &slots);
    facet_id(m, f)
}

fn use_facet_ctype_char(m: &mut Machine) {
    let (_loc,): (GuestPtr,) = m.args();
    let r = ctype_char_facet(m);
    m.ret_u32(r);
}

fn use_facet_ctype_wchar(m: &mut Machine) {
    let (_loc,): (GuestPtr,) = m.args();
    let r = ctype_wchar_facet(m);
    m.ret_u32(r);
}

fn locale_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let imp = locale_impl(m);
    m.mem_mut().write_u32(this, imp);
    m.ret_u32(this);
}

fn locale_copy(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    let imp = m.mem().read_u32(other);
    m.mem_mut().write_u32(this, imp);
    m.ret_u32(this);
}

fn locale_classic(m: &mut Machine) {
    if m.fw.cxx.streams.classic_locale == 0 {
        let imp = locale_impl(m);
        let p = m.alloc_static(4);
        m.mem_mut().write_u32(p, imp);
        m.fw.cxx.streams.classic_locale = p;
    }
    let p = m.fw.cxx.streams.classic_locale;
    m.ret_u32(p);
}

const SLOT_IMBUE: u32 = 2;
const SB_LOCALE: u32 = 28;

fn ios_imbue(m: &mut Machine) {
    let (out, ios, loc): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let old = m.mem().read_u32(ios + 108);
    let new = m.mem().read_u32(loc);
    m.mem_mut().write_u32(out, old);
    m.mem_mut().write_u32(ios + 108, new);
    let buf = guest_buf(m, ios);
    if buf != 0 {
        vcall(m, buf, SLOT_IMBUE, &[loc]);
        m.mem_mut().write_u32(buf + SB_LOCALE, new);
    }
    m.ret_u32(out);
}

fn locale_name_of(m: &mut Machine, loc: GuestPtr) -> &'static str {
    let imp = m.mem().read_u32(loc);
    if imp == locale_impl(m) { "C" } else { "*" }
}

fn locale_name(m: &mut Machine) {
    let (dest, (this,)): (GuestPtr, (GuestPtr,)) = m.args_stret();
    let name = locale_name_of(m, this);
    cxxstr::construct(m, dest, name.as_bytes());
}

fn locale_equal(m: &mut Machine) {
    let (this, other): (GuestPtr, GuestPtr) = m.args();
    let same = m.mem().read_u32(this) == m.mem().read_u32(other);
    let named = locale_name_of(m, this);
    let r = same || (named != "*" && named == locale_name_of(m, other));
    m.ret_bool(r);
}

fn locale_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

const IOS_BASE_SIZE: u32 = 112;

fn ios_base_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vt = vtable(m, "ios_base", 0, 0);
    let imp = locale_impl(m);
    let mem = m.mem_mut();
    mem.fill(this, 0, IOS_BASE_SIZE);
    mem.write_u32(this, vt);
    mem.write_u32(this + IOS_PRECISION, 6);
    mem.write_u32(this + IOS_FLAGS, F_SKIPWS | F_DEC);
    mem.write_u32(this + 100, 8);
    mem.write_u32(this + 104, this + 36);
    mem.write_u32(this + 108, imp);
    m.ret_u32(this);
}

fn basic_ios_init(m: &mut Machine) {
    let (this, sb): (GuestPtr, GuestPtr) = m.args();
    ios_fields(m, this, sb);
}

fn ios_fields(m: &mut Machine, this: GuestPtr, sb: GuestPtr) {
    let mem = m.mem_mut();
    mem.write_u32(this + IOS_PRECISION, 6);
    mem.write_u32(this + IOS_WIDTH, 0);
    mem.write_u32(this + IOS_FLAGS, F_SKIPWS | F_DEC);
    mem.write_u32(this + IOS_EXCEPTIONS, 0);
    mem.write_u32(this + IOS_STATE, if sb == 0 { BADBIT } else { 0 });
    mem.write_u32(this + IOS_BASE_SIZE, 0);
    mem.write_u8(this + IOS_FILL, b' ');
    mem.write_u8(this + IOS_FILL_INIT, 1);
    mem.write_u32(this + IOS_STREAMBUF, sb);
    mem.fill(this + 124, 0, 12);
}

fn unregister_ios(m: &mut Machine, ios: GuestPtr) {
    if let Some(st) = m.fw.cxx.streams.by_ios.remove(&ios) {
        m.fw.cxx.streams.buf_to_ios.remove(&st.buf);
        match st.backing {
            Backing::File { file: Some(mut f) } => {
                let _ = f.flush();
            }
            Backing::Text { .. } if m.mem().read_u32(st.buf + SB_STRING) != 0 => cxxstr::destroy(m, st.buf + SB_STRING),
            _ => {}
        }
    }
}

fn istream_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let ios = ios_of(m, this);
    unregister_ios(m, ios);
    m.ret_u32(this);
}

fn istream_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let ios = ios_of(m, this);
    unregister_ios(m, ios);
    if !m.heap.free(this) {
        m.crash(&format!("deleting std::istream {this:#x} that was not allocated with operator new"));
    }
}

fn thunk_target(m: &Machine, this: GuestPtr) -> GuestPtr {
    let vt = m.mem().read_u32(this);
    let adj = m.mem().read_i32(vt - 12);
    (this as i32 + adj) as u32
}

fn istream_thunk_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let full = thunk_target(m, this);
    let ios = ios_of(m, full);
    unregister_ios(m, ios);
    m.ret_u32(full);
}

fn istream_thunk_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let full = thunk_target(m, this);
    let ios = ios_of(m, full);
    unregister_ios(m, ios);
    if !m.heap.free(full) {
        m.crash(&format!("deleting std::istream {full:#x} that was not allocated with operator new"));
    }
}

fn iostream_thunk8_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let full = this - 8;
    let ios = ios_of(m, full);
    unregister_ios(m, ios);
    m.ret_u32(full);
}

fn iostream_thunk8_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let full = this - 8;
    let ios = ios_of(m, full);
    unregister_ios(m, ios);
    if !m.heap.free(full) {
        m.crash(&format!("deleting std::iostream {full:#x} that was not allocated with operator new"));
    }
}

fn is_sentry_ctor(m: &mut Machine) {
    let (this, is, noskip): (GuestPtr, GuestPtr, u32) = m.args();
    let ios = ios_of(m, is);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) == 0 && noskip & 0xff == 0 && m.mem().read_u32(ios + IOS_FLAGS) & F_SKIPWS != 0 {
        loop {
            match read_byte(m, ios) {
                None => {
                    add_state(m, ios, EOFBIT);
                    break;
                }
                Some(c) if c.is_ascii_whitespace() => continue,
                Some(_) => {
                    unread(m, ios);
                    break;
                }
            }
        }
    }
    let ok = state(m, ios) & (BADBIT | FAILBIT | EOFBIT) == 0;
    if !ok {
        add_state(m, ios, FAILBIT);
    }
    m.mem_mut().write_u8(this, ok as u8);
    m.ret_u32(this);
}

fn is_ignore_n(m: &mut Machine) {
    let (is, n): (GuestPtr, i32) = m.args();
    ignore_until(m, is, n, EOF);
}

fn is_ignore(m: &mut Machine) {
    let (is, n, delim): (GuestPtr, i32, i32) = m.args();
    ignore_until(m, is, n, delim);
}

fn ignore_until(m: &mut Machine, is: GuestPtr, n: i32, delim: i32) {
    let ios = ios_of(m, is);
    set_gcount(m, is, 0);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    let mut count = 0i32;
    while n == i32::MAX || count < n {
        match read_byte(m, ios) {
            Some(c) => {
                count += 1;
                if delim != EOF && c as i32 == delim {
                    break;
                }
            }
            None => {
                add_state(m, ios, EOFBIT);
                break;
            }
        }
    }
    set_gcount(m, is, count as u32);
    m.ret_u32(is);
}

fn ios_narrow(m: &mut Machine) {
    let (_ios, c, _default): (GuestPtr, u32, u32) = m.args();
    m.ret_u32(c & 0xff);
}

fn is_get_int(m: &mut Machine) {
    let (is,): (GuestPtr,) = m.args();
    let ios = ios_of(m, is);
    set_gcount(m, is, 0);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_i32(EOF);
        return;
    }
    match read_byte(m, ios) {
        Some(c) => {
            set_gcount(m, is, 1);
            m.ret_i32(c as i32);
        }
        None => {
            add_state(m, ios, EOFBIT | FAILBIT);
            m.ret_i32(EOF);
        }
    }
}

fn get_into_streambuf(m: &mut Machine, is: GuestPtr, sb: GuestPtr, delim: u8) {
    let ios = ios_of(m, is);
    let mut extracted = 0u32;
    let mut st = 0;
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        st |= FAILBIT;
    } else {
        loop {
            match read_byte(m, ios) {
                None => {
                    st |= EOFBIT;
                    break;
                }
                Some(c) if c == delim => {
                    unread(m, ios);
                    break;
                }
                Some(c) => {
                    if !sb_putn(m, sb, &[c]) {
                        unread(m, ios);
                        break;
                    }
                    extracted += 1;
                }
            }
        }
    }
    if extracted == 0 {
        st |= FAILBIT;
    }
    set_gcount(m, is, extracted);
    if st != 0 {
        add_state(m, ios, st);
    }
    m.ret_u32(is);
}

fn is_get_streambuf_delim(m: &mut Machine) {
    let (is, sb, delim): (GuestPtr, GuestPtr, u8) = m.args();
    get_into_streambuf(m, is, sb, delim);
}

fn is_get_streambuf(m: &mut Machine) {
    let (is, sb): (GuestPtr, GuestPtr) = m.args();
    get_into_streambuf(m, is, sb, b'\n');
}

fn is_peek(m: &mut Machine) {
    let (is,): (GuestPtr,) = m.args();
    let ios = ios_of(m, is);
    set_gcount(m, is, 0);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        m.ret_i32(EOF);
        return;
    }
    match read_byte(m, ios) {
        Some(c) => {
            unread(m, ios);
            m.ret_i32(c as i32);
        }
        None => {
            add_state(m, ios, EOFBIT);
            m.ret_i32(EOF);
        }
    }
}

fn is_extract_int(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, false)) {
        match t.parse::<i32>() {
            Ok(v) => m.mem_mut().write_u32(out, v as u32),
            Err(_) => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn is_extract_short(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, false)) {
        match t.parse::<i16>() {
            Ok(v) => m.mem_mut().write_u16(out, v as u16),
            Err(_) => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn is_extract_bool(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, is);
    if m.mem().read_u32(ios + IOS_FLAGS) & F_BOOLALPHA != 0 {
        if let Some(t) = extract_token(m, is, |t, c| c.is_ascii_alphabetic() && t.len() < 5) {
            match t.as_str() {
                "true" => m.mem_mut().write_u8(out, 1),
                "false" => m.mem_mut().write_u8(out, 0),
                _ => add_state(m, ios, FAILBIT),
            }
        }
        m.ret_u32(is);
        return;
    }
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, false)) {
        match t.parse::<i64>() {
            Ok(v) if v == 0 || v == 1 => m.mem_mut().write_u8(out, v as u8),
            _ => add_state(m, ios, FAILBIT),
        }
    }
    m.ret_u32(is);
}

fn is_extract_char(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, is);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    let skip = m.mem().read_u32(ios + IOS_FLAGS) & F_SKIPWS != 0;
    loop {
        match read_byte(m, ios) {
            None => {
                add_state(m, ios, EOFBIT | FAILBIT);
                break;
            }
            Some(c) if skip && c.is_ascii_whitespace() => continue,
            Some(c) => {
                m.mem_mut().write_u8(out, c);
                break;
            }
        }
    }
    m.ret_u32(is);
}

fn is_read(m: &mut Machine) {
    let (is, buf, n): (GuestPtr, GuestPtr, i32) = m.args();
    let ios = ios_of(m, is);
    set_gcount(m, is, 0);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    let mut got = Vec::new();
    while (got.len() as i32) < n {
        match read_byte(m, ios) {
            Some(c) => got.push(c),
            None => {
                add_state(m, ios, EOFBIT | FAILBIT);
                break;
            }
        }
    }
    m.mem_mut().write_bytes(buf, &got);
    set_gcount(m, is, got.len() as u32);
    m.ret_u32(is);
}

fn is_extract_float(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, true)) {
        match t.parse::<f32>() {
            Ok(v) => m.mem_mut().write_u32(out, v.to_bits()),
            Err(_) => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn is_extract_string(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, is);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    let limit = if width > 0 { width as usize } else { usize::MAX };
    let skip = m.mem().read_u32(ios + IOS_FLAGS) & F_SKIPWS != 0;
    let mut tok = Vec::new();
    loop {
        if tok.len() >= limit {
            break;
        }
        match read_byte(m, ios) {
            None => {
                add_state(m, ios, EOFBIT);
                break;
            }
            Some(c) if tok.is_empty() && skip && c.is_ascii_whitespace() => continue,
            Some(c) if c.is_ascii_whitespace() => {
                unread(m, ios);
                break;
            }
            Some(c) => tok.push(c),
        }
    }
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    if tok.is_empty() {
        add_state(m, ios, FAILBIT);
    } else {
        cxxstr::assign_bytes(m, out, &tok);
    }
    m.ret_u32(is);
}

const ISSTREAM: Layout = Layout { key: "istringstream", key2: None, buf: 8, ios: 8 + STRINGBUF_SIZE, default_mode: MODE_IN };

fn isstream_ctor_str(m: &mut Machine) {
    let (this, s, mode): (GuestPtr, GuestPtr, u32) = m.args();
    let data = cxxstr::contents(m, s);
    let write = if mode & (MODE_APP | MODE_ATE) != 0 { data.len() } else { 0 };
    construct(m, this, &ISSTREAM, STRINGBUF_SIZE, Backing::Text { data, read: 0, write });
    m.mem_mut().write_u32(this + ISSTREAM.buf + 32, mode | MODE_IN);
    let er = cxxstr::empty_rep(m);
    m.mem_mut().write_u32(this + ISSTREAM.buf + 36, er + 12);
    m.ret_u32(this);
}

fn vtt(m: &mut Machine, entries: &[(&'static str, i32, i32)]) -> GuestPtr {
    let p = m.alloc_static(entries.len() as u32 * 4);
    for (i, (k, vb, top)) in entries.iter().enumerate() {
        let v = vtable(m, k, *vb, *top);
        m.mem_mut().write_u32(p + i as u32 * 4, v);
    }
    p
}

fn osstream_vtt(m: &mut Machine) -> GuestPtr {
    let i = OSSTREAM.ios as i32;
    vtt(m, &[(OSSTREAM.key, i, 0), ("ostringstream.cv", i, 0), ("ostringstream.cv.ios", 0, -i), ("ostringstream.ios", 0, -i)])
}

fn isstream_vtt(m: &mut Machine) -> GuestPtr {
    let i = ISSTREAM.ios as i32;
    vtt(m, &[(ISSTREAM.key, i, 0), ("istringstream.cv", i, 0), ("istringstream.cv.ios", 0, -i), ("istringstream.ios", 0, -i)])
}

fn sstream_vtt(m: &mut Machine) -> GuestPtr {
    let i = SSTREAM.ios as i32;
    vtt(
        m,
        &[
            (SSTREAM.key, i, 0),
            ("stringstream.cv", i, 0),
            ("stringstream.cv.is", i, 0),
            ("stringstream.cv.is.ios", 0, -i),
            ("stringstream.cv.os", i - 8, 0),
            ("stringstream.cv.os.ios", 0, -(i - 8)),
            ("stringstream.cv.ios", 0, -i),
            ("stringstream.cv.os2", i - 8, -8),
            ("stringstream.ios", 0, -i),
            ("stringstream.os", i - 8, -8),
        ],
    )
}

fn streambuf_base_symbol(m: &mut Machine) -> GuestPtr {
    base_streambuf_vtable(m) - 8
}

fn stringbuf_symbol(m: &mut Machine) -> GuestPtr {
    streambuf_vtable(m) - 8
}

fn basic_ios_symbol(m: &mut Machine) -> GuestPtr {
    vtable(m, "basic_ios", 0, 0) - 8
}

fn ti_iostream(m: &mut Machine) -> GuestPtr {
    super::except::type_info(m, "Sd")
}

fn ti_istream(m: &mut Machine) -> GuestPtr {
    super::except::type_info(m, "Si")
}

fn ti_streambuf(m: &mut Machine) -> GuestPtr {
    super::except::type_info(m, "St15basic_streambufIcSt11char_traitsIcEE")
}

fn init_ios(m: &mut Machine, ios: GuestPtr, top: i32, buf: GuestPtr) {
    let vt = vtable(m, "ios", 0, top);
    let mem = m.mem_mut();
    mem.fill(ios, 0, IOS_SIZE);
    mem.write_u32(ios, vt);
    mem.write_u32(ios + IOS_PRECISION, 6);
    mem.write_u32(ios + IOS_FLAGS, F_SKIPWS | F_DEC);
    mem.write_u8(ios + IOS_FILL, b' ');
    mem.write_u8(ios + IOS_FILL_INIT, 1);
    mem.write_u32(ios + IOS_STREAMBUF, buf);
}

fn init_streambuf(m: &mut Machine, buf: GuestPtr, size: u32) {
    let vt = streambuf_vtable(m);
    m.mem_mut().fill(buf, 0, size);
    m.mem_mut().write_u32(buf, vt);
}

fn register(m: &mut Machine, object: GuestPtr, ios: GuestPtr, buf: GuestPtr, backing: Backing) {
    m.fw.cxx.streams.buf_to_ios.insert(buf, ios);
    m.fw.cxx.streams.by_ios.insert(ios, StreamState { object, buf, backing });
}

fn destroy(m: &mut Machine, p: GuestPtr) {
    let ios = ios_of(m, p);
    unregister_ios(m, ios);
}

fn state(m: &Machine, ios: GuestPtr) -> u32 {
    m.mem().read_u32(ios + IOS_STATE)
}

fn set_state(m: &mut Machine, ios: GuestPtr, st: u32) {
    let buf = m.mem().read_u32(ios + IOS_STREAMBUF);
    let st = if buf == 0 { st | BADBIT } else { st };
    m.mem_mut().write_u32(ios + IOS_STATE, st);
    let ex = m.mem().read_u32(ios + IOS_EXCEPTIONS);
    if ex & st != 0 {
        m.crash("std::ios_base::failure raised by stream state (exceptions mask set)");
    }
}

fn add_state(m: &mut Machine, ios: GuestPtr, bits: u32) {
    let s = state(m, ios) | bits;
    set_state(m, ios, s);
}

fn ensure_std(m: &mut Machine) {
    if m.fw.cxx.streams.cout != 0 {
        return;
    }
    for (is_err, key) in [(false, "cout"), (true, "cerr")] {
        let obj = m.alloc_static(4 + IOS_SIZE + 4 + 32);
        let ios = obj + 4;
        let buf = obj + 4 + IOS_SIZE + 4;
        init_streambuf(m, buf, 32);
        let vt = vtable(m, key, 4, 0);
        m.mem_mut().write_u32(obj, vt);
        init_ios(m, ios, -4, buf);
        register(m, obj, ios, buf, if is_err { Backing::Stderr } else { Backing::Stdout });
        if is_err {
            m.fw.cxx.streams.cerr = obj;
        } else {
            m.fw.cxx.streams.cout = obj;
        }
    }
}

fn cout_sym(m: &mut Machine) -> GuestPtr {
    ensure_std(m);
    m.fw.cxx.streams.cout
}

fn cin_sym(m: &mut Machine) -> GuestPtr {
    if m.fw.cxx.streams.cin == 0 {
        let obj = m.alloc_static(8 + IOS_SIZE + 4 + 32);
        let ios = obj + 8;
        let buf = obj + 8 + IOS_SIZE + 4;
        init_streambuf(m, buf, 32);
        let vt = vtable(m, "cin", 8, 0);
        m.mem_mut().write_u32(obj, vt);
        m.mem_mut().write_u32(obj + 4, 0);
        init_ios(m, ios, -8, buf);
        register(m, obj, ios, buf, Backing::Text { data: Vec::new(), read: 0, write: 0 });
        m.fw.cxx.streams.cin = obj;
    }
    m.fw.cxx.streams.cin
}

fn cerr_sym(m: &mut Machine) -> GuestPtr {
    ensure_std(m);
    m.fw.cxx.streams.cerr
}

fn ios_init_ctor(m: &mut Machine) {
    ensure_std(m);
}

fn ios_init_dtor(_m: &mut Machine) {
    let _ = std::io::stdout().flush();
}

fn write_out(m: &mut Machine, ios: GuestPtr, bytes: &[u8]) {
    if state(m, ios) & (BADBIT | FAILBIT) != 0 {
        return;
    }
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf == 0 || !sb_putn(m, buf, bytes) {
            add_state(m, ios, BADBIT);
        }
        return;
    }
    let ok = match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::Stdout) => std::io::stdout().write_all(bytes).is_ok(),
        Some(Backing::Stderr) => {
            crate::libc::write_stderr(bytes);
            true
        }
        Some(Backing::Text { data, write, .. }) => {
            let end = *write + bytes.len();
            if data.len() < end {
                data.resize(end, 0);
            }
            data[*write..end].copy_from_slice(bytes);
            *write = end;
            true
        }
        Some(Backing::File { file: Some(f) }) => f.write_all(bytes).is_ok(),
        _ => false,
    };
    if !ok {
        add_state(m, ios, BADBIT);
    }
}

fn padded(m: &mut Machine, ios: GuestPtr, body: Vec<u8>) -> Vec<u8> {
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    if width <= 0 || body.len() >= width as usize {
        return body;
    }
    let fill = m.mem().read_u8(ios + IOS_FILL);
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let pad = vec![fill; width as usize - body.len()];
    if flags & F_LEFT != 0 {
        [body, pad].concat()
    } else {
        [pad, body].concat()
    }
}

fn format_integer(m: &Machine, ios: GuestPtr, v: i128, unsigned_view: Option<u64>) -> Vec<u8> {
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let upper = flags & F_UPPERCASE != 0;
    let base_hex = flags & F_HEX != 0;
    let base_oct = flags & F_OCT != 0;
    if base_hex || base_oct {
        let u = unsigned_view.unwrap_or(v as u64);
        let mut s = if base_hex {
            if upper { format!("{u:X}") } else { format!("{u:x}") }
        } else {
            format!("{u:o}")
        };
        if flags & F_SHOWBASE != 0 && u != 0 {
            s = if base_hex {
                format!("{}{s}", if upper { "0X" } else { "0x" })
            } else {
                format!("0{s}")
            };
        }
        return s.into_bytes();
    }
    let mut s = v.to_string();
    if flags & F_SHOWPOS != 0 && v >= 0 {
        s.insert(0, '+');
    }
    s.into_bytes()
}

fn os_put(m: &mut Machine) {
    let (os, c): (GuestPtr, u8) = m.args();
    let ios = ios_of(m, os);
    write_out(m, ios, &[c]);
    m.ret_u32(os);
}

fn os_flush(m: &mut Machine) {
    let (os,): (GuestPtr,) = m.args();
    let ios = ios_of(m, os);
    if registered(m, ios) {
        flush_backing(m, ios);
    } else {
        let buf = guest_buf(m, ios);
        if buf != 0 && vcall(m, buf, SLOT_SYNC, &[]) as i32 == -1 {
            add_state(m, ios, BADBIT);
        }
    }
    m.ret_u32(os);
}

fn os_write(m: &mut Machine) {
    let (os, p, n): (GuestPtr, GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    let bytes = m.mem().bytes(p, n.max(0) as u32).to_vec();
    write_out(m, ios, &bytes);
    m.ret_u32(os);
}

fn os_insert_bool(m: &mut Machine) {
    let (os, b): (GuestPtr, bool) = m.args();
    let ios = ios_of(m, os);
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let body = if flags & F_BOOLALPHA != 0 {
        (if b { "true" } else { "false" }).as_bytes().to_vec()
    } else {
        format_integer(m, ios, b as i128, None)
    };
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn os_insert_long(m: &mut Machine) {
    let (os, v): (GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u32 as u64));
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn os_insert_ulong(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u64));
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn os_insert_longlong(m: &mut Machine) {
    let (os, v): (GuestPtr, i64) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u64));
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn os_insert_int(m: &mut Machine) {
    let (os, v): (GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let unsigned = if flags & (F_HEX | F_OCT) != 0 { Some(v as u32 as u64) } else { None };
    let body = format_integer(m, ios, v as i128, unsigned);
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn ostream_insert(m: &mut Machine) {
    let (os, p, n): (GuestPtr, GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    let bytes = m.mem().bytes(p, n.max(0) as u32).to_vec();
    let out = padded(m, ios, bytes);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn ios_widen(m: &mut Machine) {
    let (_ios, c): (GuestPtr, u8) = m.args();
    m.ret_u32(c as u32);
}

fn ios_rdbuf(m: &mut Machine) {
    let (ios,): (GuestPtr,) = m.args();
    let buf = guest_buf(m, ios);
    m.ret_u32(buf);
}

fn ios_set_rdbuf(m: &mut Machine) {
    let (ios, buf): (GuestPtr, GuestPtr) = m.args();
    let old = guest_buf(m, ios);
    if registered(m, ios) && buf != old {
        m.crash("std::basic_ios::rdbuf(streambuf*) replacing the buffer of a host-backed stream is not implemented yet");
    }
    m.mem_mut().write_u32(ios + IOS_STREAMBUF, buf);
    set_state(m, ios, 0);
    m.ret_u32(old);
}

fn ios_eof(m: &mut Machine) {
    let (ios,): (GuestPtr,) = m.args();
    let st = state(m, ios);
    m.ret_bool(st & EOFBIT != 0);
}

fn ios_fail(m: &mut Machine) {
    let (ios,): (GuestPtr,) = m.args();
    let st = state(m, ios);
    m.ret_bool(st & (FAILBIT | BADBIT) != 0);
}

fn ios_good(m: &mut Machine) {
    let (ios,): (GuestPtr,) = m.args();
    let st = state(m, ios);
    m.ret_bool(st == 0);
}

fn ios_to_pointer(m: &mut Machine) {
    let (ios,): (GuestPtr,) = m.args();
    let st = state(m, ios);
    m.ret_u32(if st & (FAILBIT | BADBIT) != 0 { 0 } else { ios });
}

fn ios_setstate(m: &mut Machine) {
    let (ios, bits): (GuestPtr, u32) = m.args();
    add_state(m, ios, bits);
}

fn ios_set_fill(m: &mut Machine) {
    let (ios, c): (GuestPtr, u8) = m.args();
    let old = if m.mem().read_u8(ios + IOS_FILL_INIT) != 0 { m.mem().read_u8(ios + IOS_FILL) } else { b' ' };
    m.mem_mut().write_u8(ios + IOS_FILL, c);
    m.mem_mut().write_u8(ios + IOS_FILL_INIT, 1);
    m.ret_u32(old as u32);
}

fn is_gcount(m: &mut Machine) {
    let (is,): (GuestPtr,) = m.args();
    let n = m.mem().read_u32(is + 4);
    m.ret_u32(n);
}

fn sb_putback(m: &mut Machine, buf: GuestPtr, c: u8) -> bool {
    let b = m.mem().read_u32(buf + SB_EBACK);
    let g = m.mem().read_u32(buf + SB_GPTR);
    if b < g && m.mem().read_u8(g - 1) == c {
        m.mem_mut().write_u32(buf + SB_GPTR, g - 1);
        return true;
    }
    vcall(m, buf, SLOT_PBACKFAIL, &[c as u32]) as i32 != EOF
}

fn is_putback(m: &mut Machine) {
    let (is, c): (GuestPtr, u8) = m.args();
    let ios = ios_of(m, is);
    set_gcount(m, is, 0);
    let st = state(m, ios) & !EOFBIT;
    set_state(m, ios, st);
    if st & (BADBIT | FAILBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    let buf = guest_buf(m, ios);
    if buf == 0 || !sb_putback(m, buf, c) {
        add_state(m, ios, BADBIT);
    }
    m.ret_u32(is);
}

fn sb_sgetc(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let g = m.mem().read_u32(buf + SB_GPTR);
    let e = m.mem().read_u32(buf + SB_EGPTR);
    let c = if g < e { m.mem().read_u8(g) as i32 } else { vcall(m, buf, SLOT_UNDERFLOW, &[]) as i32 };
    m.ret_i32(c);
}

fn sb_snextc(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    if sb_bump(m, buf) == -1 {
        m.ret_i32(-1);
        return;
    }
    let g = m.mem().read_u32(buf + SB_GPTR);
    let e = m.mem().read_u32(buf + SB_EGPTR);
    let c = if g < e { m.mem().read_u8(g) as i32 } else { vcall(m, buf, SLOT_UNDERFLOW, &[]) as i32 };
    m.ret_i32(c);
}

fn sentry_ok(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = m.mem().read_u8(this) != 0;
    m.ret_bool(r);
}

fn sb_sbumpc(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let c = sb_bump(m, buf);
    m.ret_i32(c);
}

fn sb_sputc(m: &mut Machine) {
    let (buf, c): (GuestPtr, u8) = m.args();
    let p = m.mem().read_u32(buf + SB_PPTR);
    let e = m.mem().read_u32(buf + SB_EPPTR);
    if p != 0 && p < e {
        m.mem_mut().write_u8(p, c);
        m.mem_mut().write_u32(buf + SB_PPTR, p + 1);
        m.ret_i32(c as i32);
        return;
    }
    let r = vcall(m, buf, SLOT_OVERFLOW, &[c as u32]);
    m.ret_u32(r);
}

fn sb_pubsync(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let r = vcall(m, buf, SLOT_SYNC, &[]);
    m.ret_u32(r);
}

fn os_insert_ios_manip(m: &mut Machine) {
    let (os, f): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, os);
    m.call_guest(f, &[ios]);
    m.ret_u32(os);
}

fn ios_clear(m: &mut Machine) {
    let (ios, st): (GuestPtr, u32) = m.args();
    set_state(m, ios, st);
}

fn read_byte(m: &mut Machine, ios: GuestPtr) -> Option<u8> {
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf == 0 {
            return None;
        }
        let c = sb_bump(m, buf);
        return if c < 0 { None } else { Some(c as u8) };
    }
    match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::Text { data, read, .. }) => {
            let b = data.get(*read).copied();
            if b.is_some() {
                *read += 1;
            }
            b
        }
        Some(Backing::File { file: Some(f) }) => {
            let mut b = [0u8; 1];
            match f.read(&mut b) {
                Ok(1) => Some(b[0]),
                _ => None,
            }
        }
        _ => None,
    }
}

fn set_gcount(m: &mut Machine, is: GuestPtr, n: u32) {
    m.mem_mut().write_u32(is + 4, n);
}

fn is_getline(m: &mut Machine) {
    let (is, buf, n, delim): (GuestPtr, GuestPtr, i32, u8) = m.args();
    let ios = ios_of(m, is);
    let mut out = Vec::new();
    let mut extracted = 0u32;
    let mut st = 0;
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        st |= FAILBIT;
    } else {
        loop {
            if (out.len() as i32) >= n - 1 {
                st |= FAILBIT;
                break;
            }
            match read_byte(m, ios) {
                None => {
                    st |= EOFBIT;
                    break;
                }
                Some(c) if c == delim => {
                    extracted += 1;
                    break;
                }
                Some(c) => {
                    out.push(c);
                    extracted += 1;
                }
            }
        }
    }
    if n > 0 {
        m.mem_mut().write_cstr(buf, &out);
    }
    if extracted == 0 {
        st |= FAILBIT;
    }
    set_gcount(m, is, extracted);
    if st != 0 {
        add_state(m, ios, st);
    }
    m.ret_u32(is);
}

fn std_getline(m: &mut Machine) {
    let (is, s, delim): (GuestPtr, GuestPtr, u8) = m.args();
    let ios = ios_of(m, is);
    let mut out = Vec::new();
    let mut extracted = 0;
    let mut st = 0;
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        st |= FAILBIT;
    } else {
        loop {
            match read_byte(m, ios) {
                None => {
                    st |= EOFBIT;
                    break;
                }
                Some(c) if c == delim => {
                    extracted += 1;
                    break;
                }
                Some(c) => {
                    out.push(c);
                    extracted += 1;
                }
            }
        }
    }
    cxxstr::assign_bytes(m, s, &out);
    if extracted == 0 {
        st |= FAILBIT;
    }
    if st != 0 {
        add_state(m, ios, st);
    }
    m.ret_u32(is);
}

fn open_file(m: &mut Machine, name: GuestPtr, mode: u32) -> Option<std::fs::File> {
    let path = m.mem().cstr(name);
    let flags = crate::libc::stdio::OpenFlags {
        read: mode & MODE_IN != 0,
        write: mode & (MODE_OUT | MODE_APP) != 0,
        append: mode & MODE_APP != 0,
        create: mode & (MODE_OUT | MODE_APP) != 0,
        truncate: mode & MODE_TRUNC != 0 || (mode & MODE_OUT != 0 && mode & (MODE_IN | MODE_APP) == 0),
        exclusive: false,
    };
    if mode & MODE_IN != 0 && mode & MODE_OUT != 0 && mode & MODE_TRUNC == 0 {
        let hp = m.fs.resolve(&path)?;
        if !hp.host.exists() {
            return None;
        }
    }
    let mut f = crate::libc::stdio::open_host(m, &path, &flags).ok()?;
    if mode & MODE_ATE != 0 {
        let _ = f.seek(SeekFrom::End(0));
    }
    Some(f)
}

fn do_open(m: &mut Machine, ios: GuestPtr, name: GuestPtr, mode: u32) {
    let already = matches!(
        m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing),
        Some(Backing::File { file: Some(_) })
    );
    if already {
        add_state(m, ios, FAILBIT);
        return;
    }
    let f = open_file(m, name, mode);
    let ok = f.is_some();
    if let Some(st) = m.fw.cxx.streams.by_ios.get_mut(&ios) {
        st.backing = Backing::File { file: f };
    }
    if ok {
        set_state(m, ios, 0);
    } else {
        add_state(m, ios, FAILBIT);
    }
}

struct Layout {
    key: &'static str,
    key2: Option<&'static str>,
    buf: u32,
    ios: u32,
    default_mode: u32,
}

const IFSTREAM: Layout = Layout { key: "ifstream", key2: None, buf: 8, ios: 8 + FILEBUF_SIZE, default_mode: MODE_IN };
const OFSTREAM: Layout = Layout { key: "ofstream", key2: None, buf: 4, ios: 4 + FILEBUF_SIZE, default_mode: MODE_OUT };
const FSTREAM: Layout = Layout { key: "fstream", key2: Some("fstream.os"), buf: 12, ios: 12 + FILEBUF_SIZE, default_mode: 0 };
const OSSTREAM: Layout = Layout { key: "ostringstream", key2: None, buf: 4, ios: 4 + STRINGBUF_SIZE, default_mode: MODE_OUT };
const SSTREAM: Layout = Layout { key: "stringstream", key2: Some("stringstream.os"), buf: 12, ios: 12 + STRINGBUF_SIZE, default_mode: 0 };

fn construct(m: &mut Machine, this: GuestPtr, l: &Layout, buf_size: u32, backing: Backing) -> GuestPtr {
    let ios = this + l.ios;
    let buf = this + l.buf;
    let vt = vtable(m, l.key, l.ios as i32, 0);
    m.mem_mut().write_u32(this, vt);
    if l.buf >= 8 && l.key != "ofstream" && l.key != "ostringstream" {
        m.mem_mut().write_u32(this + 4, 0);
    }
    if let Some(k2) = l.key2 {
        let vt2 = vtable(m, k2, l.ios as i32 - 8, -8);
        m.mem_mut().write_u32(this + 8, vt2);
    }
    init_streambuf(m, buf, buf_size);
    if buf_size == STRINGBUF_SIZE {
        cxxstr::construct(m, buf + SB_STRING, &[]);
        m.mem_mut().write_u32(buf + SB_MODE, l.default_mode);
    }
    init_ios(m, ios, -(l.ios as i32), buf);
    register(m, this, ios, buf, backing);
    ios
}

fn fstream_ctor(m: &mut Machine, l: &Layout) {
    let (this, name, mode): (GuestPtr, GuestPtr, u32) = m.args();
    let ios = construct(m, this, l, FILEBUF_SIZE, Backing::File { file: None });
    do_open(m, ios, name, mode | l.default_mode);
    m.ret_u32(this);
}

fn fstream_open(m: &mut Machine, l: &Layout) {
    let (this, name, mode): (GuestPtr, GuestPtr, u32) = m.args();
    let ios = this + l.ios;
    do_open(m, ios, name, mode | l.default_mode);
}

fn fstream_close(m: &mut Machine, l: &Layout) {
    let (this,): (GuestPtr,) = m.args();
    let ios = this + l.ios;
    let had = match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::File { file }) => file.take().is_some(),
        _ => false,
    };
    if !had {
        add_state(m, ios, FAILBIT);
    }
}

fn fstream_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    destroy(m, this);
    m.ret_u32(this);
}

fn ifstream_ctor(m: &mut Machine) {
    fstream_ctor(m, &IFSTREAM)
}
fn ofstream_ctor(m: &mut Machine) {
    fstream_ctor(m, &OFSTREAM)
}
fn fstream_ctor_rw(m: &mut Machine) {
    fstream_ctor(m, &FSTREAM)
}
fn ifstream_open(m: &mut Machine) {
    fstream_open(m, &IFSTREAM)
}
fn ofstream_open(m: &mut Machine) {
    fstream_open(m, &OFSTREAM)
}
fn fstream_open_rw(m: &mut Machine) {
    fstream_open(m, &FSTREAM)
}
fn ifstream_close(m: &mut Machine) {
    fstream_close(m, &IFSTREAM)
}
fn ofstream_close(m: &mut Machine) {
    fstream_close(m, &OFSTREAM)
}
fn fstream_close_rw(m: &mut Machine) {
    fstream_close(m, &FSTREAM)
}

fn ifstream_ctor_default(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    construct(m, this, &IFSTREAM, FILEBUF_SIZE, Backing::File { file: None });
    m.ret_u32(this);
}

fn ofstream_ctor_default(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    construct(m, this, &OFSTREAM, FILEBUF_SIZE, Backing::File { file: None });
    m.ret_u32(this);
}

fn fstream_ctor_default(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    construct(m, this, &FSTREAM, FILEBUF_SIZE, Backing::File { file: None });
    m.ret_u32(this);
}

fn ios_base_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    unregister_ios(m, this);
    m.ret_u32(this);
}

fn filebuf_open(m: &mut Machine) {
    let (buf, name, mode): (GuestPtr, GuestPtr, u32) = m.args();
    let Some(ios) = m.fw.cxx.streams.buf_to_ios.get(&buf).copied() else {
        m.crash(&format!("std::filebuf::open on an unknown filebuf {buf:#x}"));
    };
    let open = matches!(m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing), Some(Backing::File { file: Some(_) }));
    if open {
        m.ret_u32(0);
        return;
    }
    let f = open_file(m, name, mode);
    let ok = f.is_some();
    if let Some(st) = m.fw.cxx.streams.by_ios.get_mut(&ios) {
        st.backing = Backing::File { file: f };
    }
    m.ret_u32(if ok { buf } else { 0 });
}

fn filebuf_close(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let ios = m.fw.cxx.streams.buf_to_ios.get(&buf).copied().unwrap_or(0);
    let had = match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::File { file }) => file.take().is_some(),
        _ => false,
    };
    m.ret_u32(if had { buf } else { 0 });
}

fn standalone_filebuf(m: &Machine, buf: GuestPtr) -> Option<GuestPtr> {
    let ios = m.fw.cxx.streams.buf_to_ios.get(&buf).copied()?;
    let st = m.fw.cxx.streams.by_ios.get(&ios)?;
    (st.object == buf).then_some(ios)
}

fn filebuf_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    init_streambuf(m, this, FILEBUF_SIZE);
    let ios = m.heap.alloc(IOS_SIZE);
    m.mem_mut().fill(ios, 0, IOS_SIZE);
    ios_fields(m, ios, this);
    register(m, this, ios, this, Backing::File { file: None });
    m.ret_u32(this);
}

fn filebuf_release(m: &mut Machine, this: GuestPtr) {
    if let Some(ios) = standalone_filebuf(m, this) {
        unregister_ios(m, ios);
        m.heap.free(ios);
    }
}

fn filebuf_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    filebuf_release(m, this);
    m.ret_u32(this);
}

fn filebuf_dtor_deleting(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    filebuf_release(m, this);
    if !m.heap.free(this) {
        m.crash(&format!("deleting std::basic_filebuf {this:#x} that was not allocated with operator new"));
    }
}

fn istream_ctor_complete(m: &mut Machine) {
    let (this, sb): (GuestPtr, GuestPtr) = m.args();
    let vt = vtable(m, "istream.complete", 8, 0);
    let ios_vt = vtable(m, "istream.complete.ios", 0, -8);
    m.mem_mut().write_u32(this, vt);
    m.mem_mut().write_u32(this + 4, 0);
    m.mem_mut().fill(this + 8, 0, IOS_SIZE);
    m.mem_mut().write_u32(this + 8, ios_vt);
    ios_fields(m, this + 8, sb);
    m.ret_u32(this);
}

fn ios_fill(m: &mut Machine) {
    let (ios,): (GuestPtr,) = m.args();
    if m.mem().read_u8(ios + IOS_FILL_INIT) == 0 {
        m.mem_mut().write_u8(ios + IOS_FILL, b' ');
        m.mem_mut().write_u8(ios + IOS_FILL_INIT, 1);
    }
    let r = m.mem().read_u8(ios + IOS_FILL);
    m.ret_u32(r as i8 as i32 as u32);
}

fn is_get_char(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, is);
    set_gcount(m, is, 0);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    match read_byte(m, ios) {
        Some(c) => {
            m.mem_mut().write_u8(out, c);
            set_gcount(m, is, 1);
        }
        None => add_state(m, ios, EOFBIT | FAILBIT),
    }
    m.ret_u32(is);
}

fn file_position(m: &mut Machine, ios: GuestPtr) -> Option<u64> {
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf == 0 {
            return None;
        }
        let r = sb_seek(m, buf, 0, 1, MODE_IN);
        return if r < 0 { None } else { Some(r as u64) };
    }
    match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::File { file: Some(f) }) => f.stream_position().ok(),
        Some(Backing::Text { read, .. }) => Some(*read as u64),
        _ => None,
    }
}

fn seek_to(m: &mut Machine, ios: GuestPtr, to: SeekFrom) -> bool {
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf == 0 {
            return false;
        }
        let (off, dir) = match to {
            SeekFrom::Start(o) => (o as i64, 0),
            SeekFrom::Current(o) => (o, 1),
            SeekFrom::End(o) => (o, 2),
        };
        return sb_seek(m, buf, off, dir, MODE_IN) >= 0;
    }
    match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::File { file: Some(f) }) => f.seek(to).is_ok(),
        Some(Backing::Text { data, read, .. }) => {
            let target = match to {
                SeekFrom::Start(o) => o as i64,
                SeekFrom::Current(o) => *read as i64 + o,
                SeekFrom::End(o) => data.len() as i64 + o,
            };
            if target < 0 || target as usize > data.len() {
                return false;
            }
            *read = target as usize;
            true
        }
        _ => false,
    }
}

fn seekg_common(m: &mut Machine, is: GuestPtr, to: SeekFrom) {
    let ios = ios_of(m, is);
    let st = state(m, ios) & !EOFBIT;
    set_state(m, ios, st);
    if st & (BADBIT | FAILBIT) == 0 && !seek_to(m, ios, to) {
        add_state(m, ios, FAILBIT);
    }
    m.ret_u32(is);
}

fn is_seekg_dir(m: &mut Machine) {
    let is = m.cpu.reg(0);
    let off = (m.cpu.reg(1) as u64 | ((m.cpu.reg(2) as u64) << 32)) as i64;
    let dir = m.cpu.reg(3);
    let to = match dir {
        0 => SeekFrom::Start(off.max(0) as u64),
        1 => SeekFrom::Current(off),
        _ => SeekFrom::End(off),
    };
    seekg_common(m, is, to);
}

fn is_seekg_pos(m: &mut Machine) {
    let is = m.cpu.reg(0);
    let off = (m.cpu.reg(1) as u64 | ((m.cpu.reg(2) as u64) << 32)) as i64;
    seekg_common(m, is, SeekFrom::Start(off.max(0) as u64));
}

fn os_tellp(m: &mut Machine) {
    let (dest, os): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, os);
    let pos = if state(m, ios) & (BADBIT | FAILBIT) != 0 {
        None
    } else if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf == 0 {
            None
        } else {
            let r = sb_seek(m, buf, 0, 1, MODE_OUT);
            if r < 0 { None } else { Some(r as u64) }
        }
    } else {
        match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
            Some(Backing::File { file: Some(f) }) => f.stream_position().ok(),
            Some(Backing::Text { write, .. }) => Some(*write as u64),
            _ => None,
        }
    };
    let v = pos.map(|p| p as i64).unwrap_or(-1);
    m.mem_mut().write_u64(dest, v as u64);
    m.mem_mut().fill(dest + 8, 0, 128);
}

fn os_insert_pointer(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    let ios = ios_of(m, os);
    let body = format!("{v:#x}").into_bytes();
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn is_tellg(m: &mut Machine) {
    let (dest, is): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, is);
    let pos = if state(m, ios) & (BADBIT | FAILBIT) != 0 { None } else { file_position(m, ios) };
    let v = pos.map(|p| p as i64).unwrap_or(-1);
    m.mem_mut().write_u64(dest, v as u64);
    m.mem_mut().fill(dest + 8, 0, 128);
}

fn fstream_dtor_base(m: &mut Machine, l: &Layout) {
    let (this, _vtt): (GuestPtr, GuestPtr) = m.args();
    let ios = this + l.ios;
    if let Some(st) = m.fw.cxx.streams.by_ios.remove(&ios) {
        m.fw.cxx.streams.buf_to_ios.remove(&st.buf);
    }
    m.ret_u32(this);
}

fn ifstream_dtor_base(m: &mut Machine) {
    fstream_dtor_base(m, &IFSTREAM)
}

fn ofstream_dtor_base(m: &mut Machine) {
    fstream_dtor_base(m, &OFSTREAM)
}

fn single_base_vtt(m: &mut Machine, l: &Layout) -> GuestPtr {
    let vt = vtable(m, l.key, l.ios as i32, 0);
    let ios_vt = vtable(m, "ios", 0, -(l.ios as i32));
    let p = m.alloc_static(16);
    m.mem_mut().write_u32(p, vt);
    m.mem_mut().write_u32(p + 4, vt);
    m.mem_mut().write_u32(p + 8, ios_vt);
    m.mem_mut().write_u32(p + 12, ios_vt);
    p
}

fn istream_vtt(m: &mut Machine) -> GuestPtr {
    let vt = vtable(m, "istream.complete", 8, 0);
    let ios_vt = vtable(m, "istream.complete.ios", 0, -8);
    let p = m.alloc_static(8);
    m.mem_mut().write_u32(p, vt);
    m.mem_mut().write_u32(p + 4, ios_vt);
    p
}

fn ifstream_vtt(m: &mut Machine) -> GuestPtr {
    single_base_vtt(m, &IFSTREAM)
}

fn ofstream_vtt(m: &mut Machine) -> GuestPtr {
    single_base_vtt(m, &OFSTREAM)
}

fn ostream_ctor_default_base(m: &mut Machine) {
    let (this, vtt): (GuestPtr, GuestPtr) = m.args();
    ctor_from_vtt(m, this, vtt, 0);
    m.ret_u32(this);
}

fn ti_basic_ios(m: &mut Machine) -> GuestPtr {
    super::except::type_info(m, "St9basic_iosIcSt11char_traitsIcEE")
}

fn isstream_ztv(m: &mut Machine) -> GuestPtr {
    vtable_group(m, "istringstream.ztv")
}

const WEOF: u32 = u32::MAX;

fn wide_peek(m: &mut Machine, ios: GuestPtr) -> Option<u32> {
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf == 0 {
            return None;
        }
        let g = m.mem().read_u32(buf + SB_GPTR);
        let e = m.mem().read_u32(buf + SB_EGPTR);
        if g < e {
            return Some(m.mem().read_u32(g));
        }
        let c = vcall(m, buf, SLOT_UNDERFLOW, &[]);
        return (c != WEOF).then_some(c);
    }
    match m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing) {
        Some(Backing::Text { data, read, .. }) => data.get(*read..*read + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        _ => None,
    }
}

fn wide_advance(m: &mut Machine, ios: GuestPtr) {
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        let g = m.mem().read_u32(buf + SB_GPTR);
        let e = m.mem().read_u32(buf + SB_EGPTR);
        if g < e {
            m.mem_mut().write_u32(buf + SB_GPTR, g + 4);
        } else {
            vcall(m, buf, SLOT_UFLOW, &[]);
        }
        return;
    }
    if let Some(Backing::Text { read, .. }) = m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        *read += 4;
    }
}

fn wide_space(c: u32) -> bool {
    wide_class(c) & crate::libc::ctype::CTYPE_S != 0
}

fn wis_extract_wstring(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, is);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        m.ret_u32(is);
        return;
    }
    if m.mem().read_u32(ios + IOS_FLAGS) & F_SKIPWS != 0 {
        loop {
            match wide_peek(m, ios) {
                None => {
                    add_state(m, ios, EOFBIT | FAILBIT);
                    m.ret_u32(is);
                    return;
                }
                Some(c) if wide_space(c) => wide_advance(m, ios),
                Some(_) => break,
            }
        }
    }
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    let limit = if width > 0 { width as usize } else { usize::MAX };
    let mut tok = Vec::new();
    let mut eof = false;
    while tok.len() < limit {
        match wide_peek(m, ios) {
            None => {
                eof = true;
                break;
            }
            Some(c) if wide_space(c) => break,
            Some(c) => {
                tok.push(c);
                wide_advance(m, ios);
            }
        }
    }
    super::wstring::assign_chars(m, out, &tok);
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    let mut bits = 0;
    if eof {
        bits |= EOFBIT;
    }
    if tok.is_empty() {
        bits |= FAILBIT;
    }
    if bits != 0 {
        add_state(m, ios, bits);
    }
    m.ret_u32(is);
}

fn sb_sgetc_raw(m: &mut Machine, buf: GuestPtr) -> i32 {
    let g = m.mem().read_u32(buf + SB_GPTR);
    let e = m.mem().read_u32(buf + SB_EGPTR);
    if g < e {
        m.mem().read_u8(g) as i32
    } else {
        vcall(m, buf, SLOT_UNDERFLOW, &[]) as i32
    }
}

fn sb_sputc_raw(m: &mut Machine, buf: GuestPtr, c: u8) -> i32 {
    let p = m.mem().read_u32(buf + SB_PPTR);
    let e = m.mem().read_u32(buf + SB_EPPTR);
    if p < e {
        m.mem_mut().write_u8(p, c);
        m.mem_mut().write_u32(buf + SB_PPTR, p + 1);
        c as i32
    } else {
        vcall(m, buf, SLOT_OVERFLOW, &[c as u32]) as i32
    }
}

fn copy_streambufs_eof(m: &mut Machine) {
    let (sbin, sbout, ineof): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mut ret: i32 = 0;
    let mut at_eof = true;
    let mut c = sb_sgetc_raw(m, sbin);
    while c != EOF {
        let g = m.mem().read_u32(sbin + SB_GPTR);
        let e = m.mem().read_u32(sbin + SB_EGPTR);
        let n = e.saturating_sub(g) as i32;
        if n > 1 {
            let wrote = vcall(m, sbout, SLOT_XSPUTN, &[g, n as u32]) as i32;
            m.mem_mut().write_u32(sbin + SB_GPTR, g.wrapping_add(wrote.max(0) as u32));
            ret += wrote.max(0);
            if wrote < n {
                at_eof = false;
                break;
            }
            c = vcall(m, sbin, SLOT_UNDERFLOW, &[]) as i32;
        } else {
            if sb_sputc_raw(m, sbout, c as u8) == EOF {
                at_eof = false;
                break;
            }
            ret += 1;
            c = if sb_bump(m, sbin) == EOF { EOF } else { sb_sgetc_raw(m, sbin) };
        }
    }
    m.mem_mut().write_u8(ineof, at_eof as u8);
    m.ret_i32(ret);
}

fn buf_is_open(m: &Machine, buf: GuestPtr) -> bool {
    let ios = m.fw.cxx.streams.buf_to_ios.get(&buf).copied().unwrap_or(0);
    matches!(m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing), Some(Backing::File { file: Some(_) }))
}

fn filebuf_is_open(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let r = buf_is_open(m, buf);
    m.ret_bool(r);
}

fn fstream_is_open(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = buf_is_open(m, this + FSTREAM.buf);
    m.ret_bool(r);
}

fn ifstream_is_open(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = buf_is_open(m, this + IFSTREAM.buf);
    m.ret_bool(r);
}

fn ofstream_is_open(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let r = buf_is_open(m, this + OFSTREAM.buf);
    m.ret_bool(r);
}

fn basic_ios_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vt = vtable(m, "ios", 0, 0);
    m.mem_mut().fill(this, 0, IOS_SIZE);
    m.mem_mut().write_u32(this, vt);
    m.ret_u32(this);
}

fn sstream_ctor_str(m: &mut Machine) {
    let (this, s, mode): (GuestPtr, GuestPtr, u32) = m.args();
    let data = cxxstr::contents(m, s);
    let write = if mode & (MODE_APP | MODE_ATE) != 0 { data.len() } else { 0 };
    construct(m, this, &SSTREAM, STRINGBUF_SIZE, Backing::Text { data, read: 0, write });
    m.mem_mut().write_u32(this + SSTREAM.buf + 32, mode);
    let er = cxxstr::empty_rep(m);
    m.mem_mut().write_u32(this + SSTREAM.buf + 36, er + 12);
    m.ret_u32(this);
}

fn sstream_ctor_mode(m: &mut Machine) {
    let (this, mode): (GuestPtr, u32) = m.args();
    construct(m, this, &SSTREAM, STRINGBUF_SIZE, Backing::Text { data: Vec::new(), read: 0, write: 0 });
    m.mem_mut().write_u32(this + SSTREAM.buf + 32, mode);
    let er = cxxstr::empty_rep(m);
    m.mem_mut().write_u32(this + SSTREAM.buf + 36, er + 12);
    m.ret_u32(this);
}

fn text_of_buf(m: &Machine, buf: GuestPtr) -> Vec<u8> {
    if native(m, buf) {
        return native_contents(m, buf);
    }
    let ios = m.fw.cxx.streams.buf_to_ios.get(&buf).copied().unwrap_or(0);
    match m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing) {
        Some(Backing::Text { data, .. }) => data.clone(),
        _ => Vec::new(),
    }
}

fn sstream_str(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let data = text_of_buf(m, this + SSTREAM.buf);
    cxxstr::construct(m, dest, &data);
    m.ret_u32(dest);
}

fn osstream_str(m: &mut Machine) {
    let (dest, this): (GuestPtr, GuestPtr) = m.args();
    let data = text_of_buf(m, this + OSSTREAM.buf);
    cxxstr::construct(m, dest, &data);
    m.ret_u32(dest);
}

fn sstream_set_str(m: &mut Machine) {
    let (this, s): (GuestPtr, GuestPtr) = m.args();
    set_stream_text(m, this, s, &SSTREAM);
}

fn osstream_set_str(m: &mut Machine) {
    let (this, s): (GuestPtr, GuestPtr) = m.args();
    set_stream_text(m, this, s, &OSSTREAM);
}

fn set_stream_text(m: &mut Machine, this: GuestPtr, s: GuestPtr, layout: &Layout) {
    let bytes = cxxstr::contents(m, s);
    let mode = m.mem().read_u32(this + layout.buf + 32);
    let ios = this + layout.ios;
    if let Some(Backing::Text { data, read, write }) = m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        *write = if mode & (MODE_APP | MODE_ATE) != 0 { bytes.len() } else { 0 };
        *data = bytes;
        *read = 0;
    }
}

fn osstream_ctor(m: &mut Machine) {
    let (this, mode): (GuestPtr, u32) = m.args();
    construct(m, this, &OSSTREAM, STRINGBUF_SIZE, Backing::Text { data: Vec::new(), read: 0, write: 0 });
    m.mem_mut().write_u32(this + OSSTREAM.buf + 32, mode | MODE_OUT);
    let er = cxxstr::empty_rep(m);
    m.mem_mut().write_u32(this + OSSTREAM.buf + 36, er + 12);
    m.ret_u32(this);
}

fn write_formatted(m: &mut Machine, os: GuestPtr, body: Vec<u8>) {
    let ios = ios_of(m, os);
    let out = padded(m, ios, body);
    write_out(m, ios, &out);
    m.ret_u32(os);
}

fn format_float_for(m: &Machine, ios: GuestPtr, v: f64) -> Vec<u8> {
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let prec = m.mem().read_i32(ios + IOS_PRECISION);
    let upper = flags & F_UPPERCASE != 0;
    let fixed = flags & F_FIXED != 0;
    let sci = flags & F_SCIENTIFIC != 0;
    let (conv, precision) = match (fixed, sci) {
        (true, false) => (b'f', Some(prec.max(0) as usize)),
        (false, true) => (b'e', Some(prec.max(0) as usize)),
        (true, true) => (b'a', None),
        _ => (b'g', Some(if prec < 0 { 6 } else { prec as usize })),
    };
    let conv = if upper { conv.to_ascii_uppercase() } else { conv };
    crate::libc::printf::format_double(v, conv, precision, flags & F_SHOWPOINT != 0, flags & F_SHOWPOS != 0)
}

fn os_insert_double(m: &mut Machine) {
    let (os, v): (GuestPtr, f64) = m.args();
    let ios = ios_of(m, os);
    let body = format_float_for(m, ios, v);
    write_formatted(m, os, body);
}

fn os_insert_float(m: &mut Machine) {
    let (os, v): (GuestPtr, f32) = m.args();
    let ios = ios_of(m, os);
    let body = format_float_for(m, ios, v as f64);
    write_formatted(m, os, body);
}

fn os_insert_ushort(m: &mut Machine) {
    let (os, v): (GuestPtr, u16) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u64));
    write_formatted(m, os, body);
}

fn os_insert_short(m: &mut Machine) {
    let (os, v): (GuestPtr, i16) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u16 as u64));
    write_formatted(m, os, body);
}

fn os_insert_ulonglong(m: &mut Machine) {
    let (os, v): (GuestPtr, u64) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v));
    write_formatted(m, os, body);
}

fn os_insert_manip(m: &mut Machine) {
    let (os, f): (GuestPtr, GuestPtr) = m.args();
    let (r, _) = m.call_guest(f, &[os]);
    m.ret_u32(r);
}

fn std_endl(m: &mut Machine) {
    let (os,): (GuestPtr,) = m.args();
    let ios = ios_of(m, os);
    write_out(m, ios, b"\n");
    if let Some(Backing::Stdout) = m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing) {
        let _ = std::io::stdout().flush();
    }
    if let Some(Backing::File { file: Some(f) }) = m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        let _ = f.flush();
    }
    m.ret_u32(os);
}

fn os_insert_cstr(m: &mut Machine) {
    let (os, p): (GuestPtr, GuestPtr) = m.args();
    if p == 0 {
        let ios = ios_of(m, os);
        add_state(m, ios, BADBIT);
        m.ret_u32(os);
        return;
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    write_formatted(m, os, bytes);
}

fn os_insert_char(m: &mut Machine) {
    let (os, c): (GuestPtr, u8) = m.args();
    write_formatted(m, os, vec![c]);
}

fn os_insert_string(m: &mut Machine) {
    let (os, s): (GuestPtr, GuestPtr) = m.args();
    let bytes = cxxstr::contents(m, s);
    write_formatted(m, os, bytes);
}

fn unread(m: &mut Machine, ios: GuestPtr) {
    if !registered(m, ios) {
        let buf = guest_buf(m, ios);
        if buf != 0 && !sb_unget(m, buf) {
            add_state(m, ios, BADBIT);
        }
        return;
    }
    match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|s| &mut s.backing) {
        Some(Backing::Text { read, .. }) => *read = read.saturating_sub(1),
        Some(Backing::File { file: Some(f) }) => {
            let _ = f.seek(SeekFrom::Current(-1));
        }
        _ => {}
    }
}

fn extract_token(m: &mut Machine, is: GuestPtr, accept: impl Fn(&[u8], u8) -> bool) -> Option<String> {
    let ios = ios_of(m, is);
    if state(m, ios) & (BADBIT | FAILBIT | EOFBIT) != 0 {
        add_state(m, ios, FAILBIT);
        return None;
    }
    let skip = m.mem().read_u32(ios + IOS_FLAGS) & F_SKIPWS != 0;
    let mut tok = Vec::new();
    loop {
        match read_byte(m, ios) {
            None => {
                add_state(m, ios, EOFBIT);
                break;
            }
            Some(c) if tok.is_empty() && skip && c.is_ascii_whitespace() => continue,
            Some(c) if accept(&tok, c) => tok.push(c),
            Some(_) => {
                unread(m, ios);
                break;
            }
        }
    }
    if tok.is_empty() {
        add_state(m, ios, FAILBIT);
        return None;
    }
    Some(String::from_utf8_lossy(&tok).to_string())
}

fn number_char(tok: &[u8], c: u8, float: bool) -> bool {
    if c.is_ascii_digit() {
        return true;
    }
    if (c == b'-' || c == b'+') && (tok.is_empty() || (float && matches!(tok.last(), Some(b'e') | Some(b'E')))) {
        return true;
    }
    float && ((c == b'.' && !tok.contains(&b'.')) || ((c == b'e' || c == b'E') && !tok.iter().any(|x| *x == b'e' || *x == b'E') && tok.iter().any(|x| x.is_ascii_digit())))
}

fn is_extract_double(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, true)) {
        match t.parse::<f64>() {
            Ok(v) => m.mem_mut().write_f64(out, v),
            Err(_) => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn is_extract_uint(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, false)) {
        let v = t.parse::<i64>().ok().filter(|v| *v >= -(u32::MAX as i64) && *v <= u32::MAX as i64);
        match v {
            Some(v) => m.mem_mut().write_u32(out, v as u32),
            None => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn is_extract_ulonglong(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, false)) {
        let v = match t.strip_prefix('-') {
            Some(rest) => rest.parse::<u64>().ok().map(|v| v.wrapping_neg()),
            None => t.trim_start_matches('+').parse::<u64>().ok(),
        };
        match v {
            Some(v) => m.mem_mut().write_u64(out, v),
            None => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn is_extract_longlong(m: &mut Machine) {
    let (is, out): (GuestPtr, GuestPtr) = m.args();
    if let Some(t) = extract_token(m, is, |t, c| number_char(t, c, false)) {
        match t.parse::<i64>() {
            Ok(v) => m.mem_mut().write_u64(out, v as u64),
            Err(_) => {
                let ios = ios_of(m, is);
                add_state(m, ios, FAILBIT);
            }
        }
    }
    m.ret_u32(is);
}

fn ios_fixed(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, F_FIXED);
    p
}

fn ios_scientific(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, F_SCIENTIFIC);
    p
}

fn stringbuf_str(m: &mut Machine) {
    let (dest, buf): (GuestPtr, GuestPtr) = m.args();
    let data = text_of_buf(m, buf);
    cxxstr::construct(m, dest, &data);
    m.ret_u32(dest);
}

fn wsstream_ctor_mode(m: &mut Machine) {
    let (this, mode): (GuestPtr, u32) = m.args();
    construct(m, this, &SSTREAM, STRINGBUF_SIZE, Backing::Text { data: Vec::new(), read: 0, write: 0 });
    m.mem_mut().write_u32(this + SSTREAM.buf + 32, mode);
    let er = super::wstring::empty_rep(m);
    m.mem_mut().write_u32(this + SSTREAM.buf + 36, er + 12);
    m.ret_u32(this);
}

fn wos_insert_cstr(m: &mut Machine) {
    let (os, p): (GuestPtr, GuestPtr) = m.args();
    let ios = ios_of(m, os);
    if p == 0 {
        add_state(m, ios, BADBIT);
        m.ret_u32(os);
        return;
    }
    if m.mem().read_i32(ios + IOS_WIDTH) > 0 {
        m.crash("operator<<(std::wostream&, const char*) with a field width is not implemented yet");
    }
    let wide: Vec<u8> = m.mem().cstr_bytes(p).iter().flat_map(|b| (*b as u32).to_le_bytes()).collect();
    write_out(m, ios, &wide);
    m.ret_u32(os);
}

fn wos_insert(m: &mut Machine) {
    let (os, p, n): (GuestPtr, GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    let n = n.max(0) as usize;
    let mut chars: Vec<u32> = (0..n as u32).map(|i| m.mem().read_u32(p + i * 4)).collect();
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    if width > 0 && (width as usize) > n {
        let fill = if m.mem().read_u8(ios + IOS_FILL + 4) != 0 { m.mem().read_u32(ios + IOS_FILL) } else { b' ' as u32 };
        let pad = vec![fill; width as usize - n];
        let flags = m.mem().read_u32(ios + IOS_FLAGS);
        chars = if flags & F_LEFT != 0 { [chars, pad].concat() } else { [pad, chars].concat() };
    }
    let bytes: Vec<u8> = chars.iter().flat_map(|c| c.to_le_bytes()).collect();
    write_out(m, ios, &bytes);
    m.ret_u32(os);
}

fn wos_write_narrow(m: &mut Machine, os: GuestPtr, body: Vec<u8>) {
    let ios = ios_of(m, os);
    let mut chars: Vec<u32> = body.iter().map(|b| *b as u32).collect();
    let width = m.mem().read_i32(ios + IOS_WIDTH);
    m.mem_mut().write_u32(ios + IOS_WIDTH, 0);
    if width > 0 && (width as usize) > chars.len() {
        let fill = if m.mem().read_u8(ios + IOS_FILL + 4) != 0 { m.mem().read_u32(ios + IOS_FILL) } else { b' ' as u32 };
        let pad = vec![fill; width as usize - chars.len()];
        let flags = m.mem().read_u32(ios + IOS_FLAGS);
        chars = if flags & F_LEFT != 0 { [chars, pad].concat() } else { [pad, chars].concat() };
    }
    let bytes: Vec<u8> = chars.iter().flat_map(|c| c.to_le_bytes()).collect();
    write_out(m, ios, &bytes);
    m.ret_u32(os);
}

fn wos_insert_int(m: &mut Machine) {
    let (os, v): (GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    let flags = m.mem().read_u32(ios + IOS_FLAGS);
    let unsigned = if flags & (F_HEX | F_OCT) != 0 { Some(v as u32 as u64) } else { None };
    let body = format_integer(m, ios, v as i128, unsigned);
    wos_write_narrow(m, os, body);
}

fn wos_insert_uint(m: &mut Machine) {
    let (os, v): (GuestPtr, u32) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u64));
    wos_write_narrow(m, os, body);
}

fn wos_insert_longlong(m: &mut Machine) {
    let (os, v): (GuestPtr, i64) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v as u64));
    wos_write_narrow(m, os, body);
}

fn wos_insert_ulonglong(m: &mut Machine) {
    let (os, v): (GuestPtr, u64) = m.args();
    let ios = ios_of(m, os);
    let body = format_integer(m, ios, v as i128, Some(v));
    wos_write_narrow(m, os, body);
}

fn wos_insert_double(m: &mut Machine) {
    let (os, v): (GuestPtr, f64) = m.args();
    let ios = ios_of(m, os);
    let body = format_float_for(m, ios, v);
    wos_write_narrow(m, os, body);
}

fn wos_insert_float(m: &mut Machine) {
    let (os, v): (GuestPtr, f32) = m.args();
    let ios = ios_of(m, os);
    let body = format_float_for(m, ios, v as f64);
    wos_write_narrow(m, os, body);
}

fn wstringbuf_str(m: &mut Machine) {
    let (dest, buf): (GuestPtr, GuestPtr) = m.args();
    let ios = m.fw.cxx.streams.buf_to_ios.get(&buf).copied().unwrap_or(0);
    let data = match m.fw.cxx.streams.by_ios.get(&ios).map(|s| &s.backing) {
        Some(Backing::Text { data, .. }) => data.clone(),
        _ => Vec::new(),
    };
    let chars: Vec<u32> = data.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
    super::wstring::construct(m, dest, &chars);
    m.ret_u32(dest);
}

fn os_setw(m: &mut Machine) {
    let (os, w): (GuestPtr, i32) = m.args();
    let ios = ios_of(m, os);
    m.mem_mut().write_u32(ios + IOS_WIDTH, w as u32);
    m.ret_u32(os);
}

fn os_setfill(m: &mut Machine) {
    let (os, c): (GuestPtr, u32) = m.args();
    let ios = ios_of(m, os);
    m.mem_mut().write_u8(ios + IOS_FILL, c as u8);
    m.mem_mut().write_u8(ios + IOS_FILL_INIT, 1);
    m.ret_u32(os);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZStlsIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_St5_Setw", os_setw),
    ("__ZStlsIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_St8_SetfillIS3_E", os_setfill),
    ("__ZNSt18basic_stringstreamIwSt11char_traitsIwESaIwEEC1ESt13_Ios_Openmode", wsstream_ctor_mode),
    ("__ZNSt18basic_stringstreamIwSt11char_traitsIwESaIwEED1Ev", fstream_dtor),
    ("__ZNKSt15basic_stringbufIwSt11char_traitsIwESaIwEE3strEv", wstringbuf_str),
    ("__ZStlsIwSt11char_traitsIwEERSt13basic_ostreamIT_T0_ES6_PKc", wos_insert_cstr),
    ("__ZSt16__ostream_insertIwSt11char_traitsIwEERSt13basic_ostreamIT_T0_ES6_PKS3_i", wos_insert),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEi", wos_insert_int),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEl", wos_insert_int),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEj", wos_insert_uint),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEm", wos_insert_uint),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEx", wos_insert_longlong),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEy", wos_insert_ulonglong),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEd", wos_insert_double),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEElsEf", wos_insert_float),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEE9_M_insertIlEERS2_T_", wos_insert_int),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEE9_M_insertImEERS2_T_", wos_insert_uint),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEE9_M_insertIxEERS2_T_", wos_insert_longlong),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEE9_M_insertIyEERS2_T_", wos_insert_ulonglong),
    ("__ZNSt13basic_ostreamIwSt11char_traitsIwEE9_M_insertIdEERS2_T_", wos_insert_double),
    ("__ZNSt8ios_base4InitC1Ev", ios_init_ctor),
    ("__ZNSt8ios_base4InitD1Ev", ios_init_dtor),
    ("__ZNSo3putEc", os_put),
    ("__ZNSo5flushEv", os_flush),
    ("__ZNSo5writeEPKci", os_write),
    ("__ZNSo9_M_insertIbEERSoT_", os_insert_bool),
    ("__ZNSolsEb", os_insert_bool),
    ("__ZNSo9_M_insertIlEERSoT_", os_insert_long),
    ("__ZNSo9_M_insertImEERSoT_", os_insert_ulong),
    ("__ZNSo9_M_insertIxEERSoT_", os_insert_longlong),
    ("__ZNSolsEi", os_insert_int),
    ("__ZNSolsEl", os_insert_int),
    (
        "__ZSt16__ostream_insertIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_PKS3_i",
        ostream_insert,
    ),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE5widenEc", ios_widen),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE5rdbufEv", ios_rdbuf),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEE5rdbufEPSt15basic_streambufIcS1_E", ios_set_rdbuf),
    ("__ZNSt6locale7classicEv", locale_classic),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEE5imbueERKSt6locale", ios_imbue),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE3eofEv", ios_eof),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE4failEv", ios_fail),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE4goodEv", ios_good),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEEcvPvEv", ios_to_pointer),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEE8setstateESt12_Ios_Iostate", ios_setstate),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEE4fillEc", ios_set_fill),
    ("__ZNKSi6gcountEv", is_gcount),
    ("__ZNSi7putbackEc", is_putback),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE6sbumpcEv", sb_sbumpc),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE5sgetcEv", sb_sgetc),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE6snextcEv", sb_snextc),
    ("__ZNKSi6sentrycvbEv", sentry_ok),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE5sputcEc", sb_sputc),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE7pubsyncEv", sb_pubsync),
    ("__ZNSolsEPFRSt8ios_baseS0_E", os_insert_ios_manip),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEE5clearESt12_Ios_Iostate", ios_clear),
    ("__ZNSi7getlineEPcic", is_getline),
    (
        "__ZSt7getlineIcSt11char_traitsIcESaIcEERSt13basic_istreamIT_T0_ES7_RSbIS4_S5_T1_ES4_",
        std_getline,
    ),
    ("__ZNKSt13basic_filebufIcSt11char_traitsIcEE7is_openEv", filebuf_is_open),
    ("__ZNSt13basic_fstreamIcSt11char_traitsIcEE7is_openEv", fstream_is_open),
    ("__ZNSt14basic_ifstreamIcSt11char_traitsIcEE7is_openEv", ifstream_is_open),
    ("__ZNSt14basic_ofstreamIcSt11char_traitsIcEE7is_openEv", ofstream_is_open),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEEC1Ev", basic_ios_ctor),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEEC2Ev", basic_ios_ctor),
    (
        "__ZNSt13basic_fstreamIcSt11char_traitsIcEE4openEPKcSt13_Ios_Openmode",
        fstream_open_rw,
    ),
    ("__ZNSt13basic_fstreamIcSt11char_traitsIcEE5closeEv", fstream_close_rw),
    (
        "__ZNSt13basic_fstreamIcSt11char_traitsIcEEC1EPKcSt13_Ios_Openmode",
        fstream_ctor_rw,
    ),
    ("__ZNSt13basic_fstreamIcSt11char_traitsIcEED1Ev", fstream_dtor),
    ("__ZNSt13basic_fstreamIcSt11char_traitsIcEEC1Ev", fstream_ctor_default),
    ("__ZNSt14basic_ifstreamIcSt11char_traitsIcEE5closeEv", ifstream_close),
    (
        "__ZNSt14basic_ifstreamIcSt11char_traitsIcEE4openEPKcSt13_Ios_Openmode",
        ifstream_open,
    ),
    (
        "__ZNSt14basic_ifstreamIcSt11char_traitsIcEEC1EPKcSt13_Ios_Openmode",
        ifstream_ctor,
    ),
    ("__ZNSt14basic_ifstreamIcSt11char_traitsIcEED1Ev", fstream_dtor),
    ("__ZNSt14basic_ifstreamIcSt11char_traitsIcEED2Ev", ifstream_dtor_base),
    ("__ZNSt14basic_ifstreamIcSt11char_traitsIcEEC1Ev", ifstream_ctor_default),
    ("__ZNSt8ios_baseD2Ev", ios_base_dtor),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEE4openEPKcSt13_Ios_Openmode", filebuf_open),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEE5closeEv", filebuf_close),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEEC1Ev", filebuf_ctor),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEEC2Ev", filebuf_ctor),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEED1Ev", filebuf_dtor),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEED2Ev", filebuf_dtor),
    ("__ZNSt13basic_filebufIcSt11char_traitsIcEED0Ev", filebuf_dtor_deleting),
    ("__ZNSiC1EPSt15basic_streambufIcSt11char_traitsIcEE", istream_ctor_complete),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE4fillEv", ios_fill),
    ("__ZNSi3getERc", is_get_char),
    ("__ZNSi5seekgExSt12_Ios_Seekdir", is_seekg_dir),
    ("__ZNSi5seekgESt4fposI11__mbstate_tE", is_seekg_pos),
    ("__ZNSi5tellgEv", is_tellg),
    ("__ZNSo5tellpEv", os_tellp),
    ("__ZNSo9_M_insertIPKvEERSoT_", os_insert_pointer),
    ("__ZNSt14basic_ofstreamIcSt11char_traitsIcEE5closeEv", ofstream_close),
    (
        "__ZNSt14basic_ofstreamIcSt11char_traitsIcEEC1EPKcSt13_Ios_Openmode",
        ofstream_ctor,
    ),
    ("__ZNSt14basic_ofstreamIcSt11char_traitsIcEED1Ev", fstream_dtor),
    ("__ZNSt14basic_ofstreamIcSt11char_traitsIcEEC1Ev", ofstream_ctor_default),
    ("__ZNSt14basic_ofstreamIcSt11char_traitsIcEE4openEPKcSt13_Ios_Openmode", ofstream_open),
    (
        "__ZNSt18basic_stringstreamIcSt11char_traitsIcESaIcEEC1ERKSsSt13_Ios_Openmode",
        sstream_ctor_str,
    ),
    (
        "__ZNSt18basic_stringstreamIcSt11char_traitsIcESaIcEEC1ESt13_Ios_Openmode",
        sstream_ctor_mode,
    ),
    ("__ZNSt18basic_stringstreamIcSt11char_traitsIcESaIcEED1Ev", fstream_dtor),
    ("__ZNSt18basic_stringstreamIcSt11char_traitsIcESaIcEED2Ev", fstream_dtor),
    ("__ZNSt19basic_istringstreamIcSt11char_traitsIcESaIcEED1Ev", fstream_dtor),
    ("__ZNSt19basic_istringstreamIcSt11char_traitsIcESaIcEED2Ev", fstream_dtor),
    ("__ZNKSt12__basic_fileIcE7is_openEv", basic_file_is_open),
    ("__ZNKSt15basic_stringbufIcSt11char_traitsIcESaIcEE3strEv", stringbuf_str),
    ("__ZNSt15basic_stringbufIcSt11char_traitsIcESaIcEE3strERKSs", stringbuf_set_str),
    ("__ZNKSt18basic_stringstreamIcSt11char_traitsIcESaIcEE3strEv", sstream_str),
    ("__ZNKSt19basic_ostringstreamIcSt11char_traitsIcESaIcEE3strEv", osstream_str),
    ("__ZNSt18basic_stringstreamIcSt11char_traitsIcESaIcEE3strERKSs", sstream_set_str),
    ("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEEC1ESt13_Ios_Openmode", osstream_ctor),
    ("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEEC2ESt13_Ios_Openmode", osstream_ctor),
    ("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEED1Ev", fstream_dtor),
    ("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEED2Ev", fstream_dtor),
    ("__ZNSolsEd", os_insert_double),
    ("__ZNSolsEe", os_insert_double),
    ("__ZNSolsEf", os_insert_float),
    ("__ZNSolsEj", os_insert_ulong),
    ("__ZNSolsEm", os_insert_ulong),
    ("__ZNSolsEs", os_insert_short),
    ("__ZNSolsEt", os_insert_ushort),
    ("__ZNSolsEx", os_insert_longlong),
    ("__ZNSolsEy", os_insert_ulonglong),
    ("__ZNSolsEPFRSoS_E", os_insert_manip),
    ("__ZSt4endlIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_", std_endl),
    ("__ZStlsISt11char_traitsIcEERSt13basic_ostreamIcT_ES5_PKc", os_insert_cstr),
    ("__ZStlsISt11char_traitsIcEERSt13basic_ostreamIcT_ES5_c", os_insert_char),
    ("__ZStlsIcSt11char_traitsIcESaIcEERSt13basic_ostreamIT_T0_ES7_RKSbIS4_S5_T1_E", os_insert_string),
    ("__ZNSirsERd", is_extract_double),
    ("__ZNSirsERj", is_extract_uint),
    ("__ZNSirsERx", is_extract_longlong),
    ("__ZNSirsERi", is_extract_int),
    ("__ZNSirsERs", is_extract_short),
    ("__ZNSi10_M_extractIlEERSiRT_", is_extract_int),
    ("__ZNSi6ignoreEi", is_ignore_n),
    ("__ZNSolsEPKv", os_insert_pointer),
    ("__ZNSt9basic_iosIwSt11char_traitsIwEE5clearESt12_Ios_Iostate", ios_clear),
    ("__ZNSi10_M_extractIdEERSiRT_", is_extract_double),
    ("__ZNSi10_M_extractIfEERSiRT_", is_extract_float),
    ("__ZNSi10_M_extractIbEERSiRT_", is_extract_bool),
    ("__ZNSirsERb", is_extract_bool),
    ("__ZNSi4readEPci", is_read),
    ("__ZStrsIcSt11char_traitsIcEERSt13basic_istreamIT_T0_ES6_RS3_", is_extract_char),
    ("__ZNSi10_M_extractIjEERSiRT_", is_extract_uint),
    ("__ZNSi10_M_extractIyEERSiRT_", is_extract_ulonglong),
    ("__ZNSi10_M_extractIxEERSiRT_", is_extract_longlong),
    ("__ZNSi6sentryC1ERSib", is_sentry_ctor),
    ("__ZNSdD1Ev", istream_d1),
    ("__ZNSdD0Ev", istream_d0),
    ("__ZThn8_NSdD1Ev", iostream_thunk8_d1),
    ("__ZThn8_NSdD0Ev", iostream_thunk8_d0),
    ("__ZTv0_n12_NSdD1Ev", istream_thunk_d1),
    ("__ZTv0_n12_NSdD0Ev", istream_thunk_d0),
    ("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEE3strERKSs", osstream_set_str),
    ("__ZNSi3getEv", is_get_int),
    ("__ZNSi6ignoreEii", is_ignore),
    ("__ZNKSt9basic_iosIcSt11char_traitsIcEE6narrowEcc", ios_narrow),
    ("__ZNSi3getERSt15basic_streambufIcSt11char_traitsIcEEc", is_get_streambuf_delim),
    ("__ZNSi3getERSt15basic_streambufIcSt11char_traitsIcEE", is_get_streambuf),
    ("__ZNSi4peekEv", is_peek),
    ("__ZNSiD1Ev", istream_d1),
    ("__ZNSiC2EPSt15basic_streambufIcSt11char_traitsIcEE", istream_ctor_base),
    ("__ZNSdC2Ev", iostream_ctor_base),
    ("__ZNSdD2Ev", stream_d2),
    ("__ZNSoC1EPSt15basic_streambufIcSt11char_traitsIcEE", ostream_ctor_complete),
    ("__ZNSoC2EPSt15basic_streambufIcSt11char_traitsIcEE", ostream_ctor_base),
    ("__ZNSoC2Ev", ostream_ctor_default_base),
    ("__ZNSt14basic_ofstreamIcSt11char_traitsIcEED2Ev", ofstream_dtor_base),
    ("__ZStrsIwSt11char_traitsIwESaIwEERSt13basic_istreamIT_T0_ES7_RSbIS4_S5_T1_E", wis_extract_wstring),
    ("__ZSt21__copy_streambufs_eofIcSt11char_traitsIcEEiPSt15basic_streambufIT_T0_ES6_Rb", copy_streambufs_eof),
    ("__ZNSoD1Ev", istream_d1),
    ("__ZNSoD0Ev", istream_d0),
    ("__ZNSoD2Ev", stream_d2),
    ("__ZNSiD2Ev", stream_d2),
    ("__ZTv0_n12_NSoD1Ev", istream_thunk_d1),
    ("__ZTv0_n12_NSoD0Ev", istream_thunk_d0),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEED2Ev", stream_d2),
    ("__ZNSiD0Ev", istream_d0),
    ("__ZTv0_n12_NSiD1Ev", istream_thunk_d1),
    ("__ZTv0_n12_NSiD0Ev", istream_thunk_d0),
    ("__ZStrsIcSt11char_traitsIcESaIcEERSt13basic_istreamIT_T0_ES7_RSbIS4_S5_T1_E", is_extract_string),
    ("__ZNSo9_M_insertIdEERSoT_", os_insert_double),
    ("__ZNSo9_M_insertIyEERSoT_", os_insert_ulonglong),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE4syncEv", base_sync),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEEC1Ev", streambuf_ctor_default),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEEC2Ev", streambuf_ctor_default),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEED1Ev", base_d1),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEED2Ev", base_d1),
    ("__ZNKSt15basic_streambufIcSt11char_traitsIcEE5ebackEv", sb_eback),
    ("__ZNKSt15basic_streambufIcSt11char_traitsIcEE4gptrEv", sb_gptr),
    ("__ZNKSt15basic_streambufIcSt11char_traitsIcEE5egptrEv", sb_egptr),
    ("__ZNKSt15basic_streambufIcSt11char_traitsIcEE5pbaseEv", sb_pbase),
    ("__ZNKSt15basic_streambufIcSt11char_traitsIcEE4pptrEv", sb_pptr),
    ("__ZNKSt15basic_streambufIcSt11char_traitsIcEE5epptrEv", sb_epptr),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE4setpEPcS3_", sb_setp),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE4setgEPcS3_S3_", sb_setg),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE5pbumpEi", sb_pbump),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE5gbumpEi", sb_gbump),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE5imbueERKSt6locale", base_imbue),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE5uflowEv", base_uflow),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE6setbufEPci", base_setbuf),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE6xsgetnEPci", base_xsgetn),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE6xsputnEPKci", base_xsputn),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE7seekoffExSt12_Ios_SeekdirSt13_Ios_Openmode", base_seek_fail),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE7seekposESt4fposI11__mbstate_tESt13_Ios_Openmode", base_seek_fail),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE8overflowEi", base_eof1),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE9pbackfailEi", base_eof1),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE9showmanycEv", base_showmanyc),
    ("__ZNSt15basic_streambufIcSt11char_traitsIcEE9underflowEv", base_eof),
    ("__ZNSt15basic_stringbufIcSt11char_traitsIcESaIcEE7_M_syncEPcmm", stringbuf_m_sync),
    ("__ZNSt15basic_stringbufIcSt11char_traitsIcESaIcEE17_M_stringbuf_initESt13_Ios_Openmode", stringbuf_init),
    ("__ZNSt19basic_istringstreamIcSt11char_traitsIcESaIcEEC1ERKSsSt13_Ios_Openmode", isstream_ctor_str),
    ("__ZNSt19basic_istringstreamIcSt11char_traitsIcESaIcEEC2ERKSsSt13_Ios_Openmode", isstream_ctor_str),
    ("__ZNSt6localeC1Ev", locale_ctor),
    ("__ZNSt6localeC1ERKS_", locale_copy),
    ("__ZNSt6localeC2ERKS_", locale_copy),
    ("__ZNSt6localeaSERKS_", locale_copy),
    ("__ZNSt6localeC1EPKc", locale_named),
    ("__ZNSt6localeC2EPKc", locale_named),
    ("__ZNKSt6locale2id5_M_idEv", locale_id_m_id),
    ("__ZSt9use_facetISt5ctypeIcEERKT_RKSt6locale", use_facet_ctype_char),
    ("__ZSt9use_facetISt5ctypeIwEERKT_RKSt6locale", use_facet_ctype_wchar),
    ("__ZNSt6localeC2Ev", locale_ctor),
    ("__ZNSt6localeD1Ev", locale_dtor),
    ("__ZNKSt6localeeqERKS_", locale_equal),
    ("__ZNKSt6locale4nameEv", locale_name),
    ("__ZNSt6localeD2Ev", locale_dtor),
    ("__ZNSt8ios_baseC2Ev", ios_base_ctor),
    ("__ZNSt9basic_iosIcSt11char_traitsIcEE4initEPSt15basic_streambufIcS1_E", basic_ios_init),
];

pub const DATA: &[(&str, crate::frameworks::DataFn)] =
    &[("__ZSt4cout", cout_sym), ("__ZSt3cin", cin_sym), ("__ZSt4cerr", cerr_sym), ("__ZNSt8ios_base5fixedE", ios_fixed), ("__ZNSt8ios_base10scientificE", ios_scientific), ("__ZTTSt14basic_ifstreamIcSt11char_traitsIcEE", ifstream_vtt),
    ("__ZTTSt19basic_ostringstreamIcSt11char_traitsIcESaIcEE", osstream_vtt),
    ("__ZTTSt19basic_istringstreamIcSt11char_traitsIcESaIcEE", isstream_vtt),
    ("__ZTTSt14basic_ofstreamIcSt11char_traitsIcEE", ofstream_vtt),
    ("__ZTVSt19basic_istringstreamIcSt11char_traitsIcESaIcEE", isstream_ztv),
    ("__ZTISt9basic_iosIcSt11char_traitsIcEE", ti_basic_ios),
    ("__ZTTSt18basic_stringstreamIcSt11char_traitsIcESaIcEE", sstream_vtt),
    ("__ZTVSt15basic_streambufIcSt11char_traitsIcEE", streambuf_base_symbol),
    ("__ZTVSt15basic_stringbufIcSt11char_traitsIcESaIcEE", stringbuf_symbol),
    ("__ZTVSt19basic_ostringstreamIcSt11char_traitsIcESaIcEE", osstream_ztv),
    ("__ZTVSt18basic_stringstreamIcSt11char_traitsIcESaIcEE", sstream_ztv),
    ("__ZTVSt9basic_iosIcSt11char_traitsIcEE", basic_ios_symbol),
    ("__ZTISd", ti_iostream),
    ("__ZNSt8numpunctIwE2idE", numpunct_wchar_id),
    ("__ZNSt8numpunctIcE2idE", numpunct_char_id),
    ("__ZNSt7collateIcE2idE", collate_char_id),
    ("__ZNSt8messagesIcE2idE", messages_char_id),
    ("__ZTTSi", istream_vtt),
    ("__ZTISi", ti_istream),
    ("__ZTISt15basic_streambufIcSt11char_traitsIcEE", ti_streambuf)];

fn streambuf_ctor_default(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let vt = base_streambuf_vtable(m);
    m.mem_mut().fill(this, 0, 32);
    m.mem_mut().write_u32(this, vt);
    m.ret_u32(this);
}

macro_rules! sb_field {
    ($name:ident, $off:expr) => {
        fn $name(m: &mut Machine) {
            let (this,): (GuestPtr,) = m.args();
            let r = m.mem().read_u32(this + $off);
            m.ret_u32(r);
        }
    };
}

sb_field!(sb_eback, 4);
sb_field!(sb_gptr, 8);
sb_field!(sb_egptr, 12);
sb_field!(sb_pbase, 16);
sb_field!(sb_pptr, 20);
sb_field!(sb_epptr, 24);

fn sb_setp(m: &mut Machine) {
    let (this, b, e): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mem = m.mem_mut();
    mem.write_u32(this + 16, b);
    mem.write_u32(this + 20, b);
    mem.write_u32(this + 24, e);
}

fn sb_setg(m: &mut Machine) {
    let (this, b, n, e): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let mem = m.mem_mut();
    mem.write_u32(this + 4, b);
    mem.write_u32(this + 8, n);
    mem.write_u32(this + 12, e);
}

fn sb_pbump(m: &mut Machine) {
    let (this, n): (GuestPtr, i32) = m.args();
    let p = m.mem().read_u32(this + 20);
    m.mem_mut().write_u32(this + 20, p.wrapping_add(n as u32));
}

fn sb_gbump(m: &mut Machine) {
    let (this, n): (GuestPtr, i32) = m.args();
    let p = m.mem().read_u32(this + 8);
    m.mem_mut().write_u32(this + 8, p.wrapping_add(n as u32));
}

fn ctor_from_vtt(m: &mut Machine, this: GuestPtr, vtt: GuestPtr, sb: GuestPtr) {
    let own = m.mem().read_u32(vtt);
    let base_vt = m.mem().read_u32(vtt + 4);
    m.mem_mut().write_u32(this, own);
    let off = m.mem().read_i32(own - 12);
    let ios = (this as i32 + off) as u32;
    m.mem_mut().write_u32(ios, base_vt);
    ios_fields(m, ios, sb);
}

fn istream_ctor_base(m: &mut Machine) {
    let (this, vtt, sb): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    ctor_from_vtt(m, this, vtt, sb);
    m.mem_mut().write_u32(this + 4, 0);
    m.ret_u32(this);
}

fn ostream_ctor_base(m: &mut Machine) {
    let (this, vtt, sb): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    ctor_from_vtt(m, this, vtt, sb);
    m.ret_u32(this);
}

fn iostream_ctor_base(m: &mut Machine) {
    let (this, vtt): (GuestPtr, GuestPtr) = m.args();
    ctor_from_vtt(m, this, vtt + 4, 0);
    m.mem_mut().write_u32(this + 4, 0);
    let ostream_vt = m.mem().read_u32(vtt + 12);
    let ostream = (this as i32 - m.mem().read_i32(ostream_vt - 8)) as u32;
    m.mem_mut().write_u32(ostream, ostream_vt);
    let own = m.mem().read_u32(vtt);
    m.mem_mut().write_u32(this, own);
    for slot in [20, 24] {
        let vt = m.mem().read_u32(vtt + slot);
        let at = (this as i32 - m.mem().read_i32(vt - 8)) as u32;
        m.mem_mut().write_u32(at, vt);
    }
    m.ret_u32(this);
}

fn ostream_ctor_complete(m: &mut Machine) {
    let (this, sb): (GuestPtr, GuestPtr) = m.args();
    let vt = vtable(m, "ostream.complete", 4, 0);
    let ios_vt = vtable(m, "ostream.complete.ios", 0, -4);
    m.mem_mut().write_u32(this, vt);
    m.mem_mut().fill(this + 4, 0, IOS_SIZE);
    m.mem_mut().write_u32(this + 4, ios_vt);
    ios_fields(m, this + 4, sb);
    m.ret_u32(this);
}

fn stream_d2(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    m.ret_u32(this);
}

const SB_MODE: u32 = 32;
const SB_STRING: u32 = 36;

fn native(m: &Machine, buf: GuestPtr) -> bool {
    !m.fw.cxx.streams.buf_to_ios.contains_key(&buf)
}

fn sb_ptr(m: &Machine, buf: GuestPtr, field: u32) -> GuestPtr {
    m.mem().read_u32(buf + field)
}

fn sync_ptrs(m: &mut Machine, this: GuestPtr, base: GuestPtr, i: u32, o: u32) {
    let mode = m.mem().read_u32(this + SB_MODE);
    let s = this + SB_STRING;
    let data = m.mem().read_u32(s);
    let len = cxxstr::length(m, s);
    let cap = m.mem().read_u32(data - 12 + 4);
    let mut endg = base + len;
    let mut endp = base + cap;
    let mut i = i;
    if base != data {
        endg += i;
        i = 0;
        endp = endg;
    }
    if mode & MODE_IN != 0 {
        m.mem_mut().write_u32(this + SB_EBACK, base);
        m.mem_mut().write_u32(this + SB_GPTR, base + i);
        m.mem_mut().write_u32(this + SB_EGPTR, endg);
    }
    if mode & MODE_OUT != 0 {
        m.mem_mut().write_u32(this + SB_PBASE, base);
        m.mem_mut().write_u32(this + SB_PPTR, base + o);
        m.mem_mut().write_u32(this + SB_EPPTR, endp);
        if mode & MODE_IN == 0 {
            m.mem_mut().write_u32(this + SB_EBACK, endg);
            m.mem_mut().write_u32(this + SB_GPTR, endg);
            m.mem_mut().write_u32(this + SB_EGPTR, endg);
        }
    }
}

fn stringbuf_init(m: &mut Machine) {
    let (this, mode): (GuestPtr, u32) = m.args();
    stringbuf_setup(m, this, mode);
}

fn stringbuf_set_str(m: &mut Machine) {
    let (this, src): (GuestPtr, GuestPtr) = m.args();
    let bytes = cxxstr::contents(m, src);
    let mode = m.mem().read_u32(this + SB_MODE);
    if let Some(ios) = m.fw.cxx.streams.buf_to_ios.get(&this).copied() {
        match m.fw.cxx.streams.by_ios.get_mut(&ios).map(|x| &mut x.backing) {
            Some(Backing::Text { data, read, write }) => {
                *write = if mode & (MODE_APP | MODE_ATE) != 0 { bytes.len() } else { 0 };
                *data = bytes;
                *read = 0;
            }
            _ => m.crash("std::basic_stringbuf::str(const std::string&) on a stream buffer that is not a string buffer"),
        }
        return;
    }
    cxxstr::assign_bytes(m, this + SB_STRING, &bytes);
    stringbuf_setup(m, this, mode);
}

fn stringbuf_setup(m: &mut Machine, this: GuestPtr, mode: u32) {
    m.mem_mut().write_u32(this + SB_MODE, mode);
    let s = this + SB_STRING;
    let len = if mode & (MODE_ATE | MODE_APP) != 0 { cxxstr::length(m, s) } else { 0 };
    if let Some(ios) = m.fw.cxx.streams.buf_to_ios.get(&this).copied() {
        let bytes = cxxstr::contents(m, s);
        if let Some(Backing::Text { data, read, write }) = m.fw.cxx.streams.by_ios.get_mut(&ios).map(|x| &mut x.backing) {
            *write = len as usize;
            *read = 0;
            *data = bytes;
            return;
        }
        m.crash("std::basic_stringbuf::_M_stringbuf_init on a stream buffer that is not a string buffer");
    }
    let data = m.mem().read_u32(s);
    sync_ptrs(m, this, data, 0, len);
}

fn native_update_egptr(m: &mut Machine, this: GuestPtr) {
    let mode = m.mem().read_u32(this + SB_MODE);
    let p = sb_ptr(m, this, SB_PPTR);
    if mode & MODE_IN != 0 && p > sb_ptr(m, this, SB_EGPTR) {
        m.mem_mut().write_u32(this + SB_EGPTR, p);
    }
}

pub fn native_contents(m: &Machine, this: GuestPtr) -> Vec<u8> {
    let p = sb_ptr(m, this, SB_PPTR);
    if p == 0 {
        return cxxstr::contents(m, this + SB_STRING);
    }
    let base = sb_ptr(m, this, SB_PBASE);
    let end = p.max(sb_ptr(m, this, SB_EGPTR));
    m.mem().bytes(base, end - base).to_vec()
}

fn native_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    cxxstr::destroy(m, this + SB_STRING);
    m.ret_u32(this);
}

fn native_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    cxxstr::destroy(m, this + SB_STRING);
    if !m.heap.free(this) {
        m.crash(&format!("deleting std::basic_stringbuf {this:#x} that was not allocated with operator new"));
    }
}

fn native_sync(m: &mut Machine) {
    m.ret_i32(0);
}

fn native_showmanyc(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let mode = m.mem().read_u32(this + SB_MODE);
    if mode & MODE_IN == 0 {
        m.ret_i32(-1);
        return;
    }
    native_update_egptr(m, this);
    let r = sb_ptr(m, this, SB_EGPTR) as i32 - sb_ptr(m, this, SB_GPTR) as i32;
    m.ret_i32(r);
}

fn native_underflow(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let mode = m.mem().read_u32(this + SB_MODE);
    if mode & MODE_IN == 0 {
        m.ret_i32(EOF);
        return;
    }
    native_update_egptr(m, this);
    let g = sb_ptr(m, this, SB_GPTR);
    let r = if g < sb_ptr(m, this, SB_EGPTR) { m.mem().read_u8(g) as i32 } else { EOF };
    m.ret_i32(r);
}

fn native_pbackfail(m: &mut Machine) {
    let (this, c): (GuestPtr, i32) = m.args();
    let mode = m.mem().read_u32(this + SB_MODE);
    let g = sb_ptr(m, this, SB_GPTR);
    if sb_ptr(m, this, SB_EBACK) >= g {
        m.ret_i32(EOF);
        return;
    }
    if c == EOF {
        m.mem_mut().write_u32(this + SB_GPTR, g - 1);
        m.ret_i32(0);
        return;
    }
    let same = m.mem().read_u8(g - 1) == c as u8;
    if !same && mode & MODE_OUT == 0 {
        m.ret_i32(EOF);
        return;
    }
    m.mem_mut().write_u32(this + SB_GPTR, g - 1);
    if !same {
        m.mem_mut().write_u8(g - 1, c as u8);
    }
    m.ret_i32(c);
}

fn native_overflow(m: &mut Machine) {
    let (this, c): (GuestPtr, i32) = m.args();
    let mode = m.mem().read_u32(this + SB_MODE);
    if mode & MODE_OUT == 0 {
        m.ret_i32(EOF);
        return;
    }
    if c == EOF {
        m.ret_i32(0);
        return;
    }
    let p = sb_ptr(m, this, SB_PPTR);
    let e = sb_ptr(m, this, SB_EPPTR);
    if p < e {
        m.mem_mut().write_u8(p, c as u8);
        m.mem_mut().write_u32(this + SB_PPTR, p + 1);
        m.ret_i32(c);
        return;
    }
    let pbase = sb_ptr(m, this, SB_PBASE);
    let mut bytes = if pbase != 0 { m.mem().bytes(pbase, e - pbase).to_vec() } else { Vec::new() };
    let goff = sb_ptr(m, this, SB_GPTR).saturating_sub(sb_ptr(m, this, SB_EBACK));
    let poff = p.saturating_sub(pbase);
    bytes.push(c as u8);
    let s = this + SB_STRING;
    let reserve = (bytes.len() as u32 * 2).max(512);
    cxxstr::assign_reserving(m, s, &bytes, reserve);
    let data = m.mem().read_u32(s);
    sync_ptrs(m, this, data, goff, poff + 1);
    m.ret_i32(c);
}

fn native_seek(m: &mut Machine, this: GuestPtr, off: i64, dir: u32, which: u32, absolute: bool) -> i64 {
    let mode = m.mem().read_u32(this + SB_MODE);
    let mut testin = which & mode & MODE_IN != 0;
    let mut testout = which & mode & MODE_OUT != 0;
    let testboth = !absolute && testin && testout && dir != 1;
    if !absolute {
        testin &= which & MODE_OUT == 0;
        testout &= which & MODE_IN == 0;
    }
    let beg = if testin { sb_ptr(m, this, SB_EBACK) } else { sb_ptr(m, this, SB_PBASE) };
    if !((beg != 0 || off == 0) && (testin || testout || testboth)) {
        return -1;
    }
    native_update_egptr(m, this);
    let mut offi = off;
    let mut offo = off;
    if dir == 1 {
        offi += sb_ptr(m, this, SB_GPTR) as i64 - beg as i64;
        offo += sb_ptr(m, this, SB_PPTR) as i64 - beg as i64;
    } else if dir == 2 {
        offi += sb_ptr(m, this, SB_EGPTR) as i64 - beg as i64;
        offo = offi;
    }
    let limit = sb_ptr(m, this, SB_EGPTR) as i64 - beg as i64;
    let mut ret = -1;
    if (testin || testboth) && offi >= 0 && limit >= offi {
        m.mem_mut().write_u32(this + SB_GPTR, (beg as i64 + offi) as u32);
        ret = offi;
    }
    if (testout || testboth) && offo >= 0 && limit >= offo {
        let pbase = sb_ptr(m, this, SB_PBASE) as i64;
        m.mem_mut().write_u32(this + SB_PPTR, (pbase + offo) as u32);
        ret = offo;
    }
    ret
}


fn native_seekoff(m: &mut Machine) {
    let (dest, (this, off, dir, which)): (GuestPtr, (GuestPtr, i64, u32, u32)) = m.args_stret();
    let r = native_seek(m, this, off, dir, which, false);
    write_fpos(m, dest, r);
}

fn native_seekpos(m: &mut Machine) {
    let (dest, (this, off)): (GuestPtr, (GuestPtr, i64)) = m.args_stret();
    let sp = m.cpu.reg(13);
    let which = m.mem().read_u32(sp + FPOS_SIZE - 8);
    let r = native_seek(m, this, off, 0, which, true);
    write_fpos(m, dest, r);
}

type GroupPart = (&'static str, i32, i32, bool);

const GROUPS: &[(&str, &[GroupPart])] = &[
    ("ostringstream.ztv", &[("ostringstream", OSSTREAM.ios as i32, 0, false), ("ostringstream.ios", -(OSSTREAM.ios as i32), -(OSSTREAM.ios as i32), true)]),
    ("istringstream.ztv", &[("istringstream", ISSTREAM.ios as i32, 0, false), ("istringstream.ios", -(ISSTREAM.ios as i32), -(ISSTREAM.ios as i32), true)]),
    (
        "stringstream.ztv",
        &[
            ("stringstream", SSTREAM.ios as i32, 0, false),
            ("stringstream.os", SSTREAM.ios as i32 - 8, -8, false),
            ("stringstream.ios", -(SSTREAM.ios as i32), -(SSTREAM.ios as i32), true),
        ],
    ),
];

fn vthunk_target(m: &Machine, this: GuestPtr) -> GuestPtr {
    let vptr = m.mem().read_u32(this);
    (this as i32 + m.mem().read_i32(vptr - 12)) as u32
}

fn vthunk_d1(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let obj = vthunk_target(m, this);
    destroy(m, obj);
    m.ret_u32(this);
}

fn vthunk_d0(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let obj = vthunk_target(m, this);
    destroy(m, obj);
    m.heap.free(obj);
}

fn vtable_group(m: &mut Machine, name: &str) -> GuestPtr {
    let Some((gname, parts)) = GROUPS.iter().find(|(n, _)| *n == name) else {
        m.crash(&format!("no stream vtable group {name}"));
    };
    if let Some(v) = m.fw.cxx.streams.vtables.get(gname) {
        return *v;
    }
    let base = m.alloc_static(parts.len() as u32 * 20);
    let d1 = host_fn_trampoline(m, "std::stream::~stream()", dtor_complete);
    let d0 = host_fn_trampoline(m, "std::stream::~stream() deleting", dtor_deleting);
    let t1 = host_fn_trampoline(m, "virtual thunk to std::stream::~stream()", vthunk_d1);
    let t0 = host_fn_trampoline(m, "virtual thunk to std::stream::~stream() deleting", vthunk_d0);
    for (i, (key, first, top, thunk)) in parts.iter().enumerate() {
        let p = base + i as u32 * 20;
        let (a, b) = if *thunk { (t1, t0) } else { (d1, d0) };
        let mem = m.mem_mut();
        mem.write_u32(p, *first as u32);
        mem.write_u32(p + 4, *top as u32);
        mem.write_u32(p + 8, 0);
        mem.write_u32(p + 12, a);
        mem.write_u32(p + 16, b);
        m.fw.cxx.streams.vtables.insert(key, p + 12);
    }
    m.fw.cxx.streams.vtables.insert(gname, base);
    base
}

fn osstream_ztv(m: &mut Machine) -> GuestPtr {
    vtable_group(m, "ostringstream.ztv")
}

fn sstream_ztv(m: &mut Machine) -> GuestPtr {
    vtable_group(m, "stringstream.ztv")
}


#[cfg(test)]
mod filebuf_tests {
    use crate::testbench::Bench;

    #[test]
    fn locales_compare_and_name_themselves() {
        let mut b = Bench::new();
        let (x, y) = (b.alloc(4), b.alloc(4));
        b.call("__ZNSt6localeC1Ev", &[x]);
        let c = b.cstr("C");
        b.call("__ZNSt6localeC1EPKc", &[y, c]);
        let classic = b.call_u32("__ZNSt6locale7classicEv", &[]);
        assert_eq!(b.call_u32("__ZNKSt6localeeqERKS_", &[x, y]) & 0xff, 1);
        assert_eq!(b.call_u32("__ZNKSt6localeeqERKS_", &[x, classic]) & 0xff, 1);
        let name = b.alloc(4);
        b.call("__ZNKSt6locale4nameEv", &[name, x]);
        assert_eq!(super::cxxstr::contents(&b.m, name), b"C");
    }

    #[test]
    fn standalone_filebuf_writes_and_reads_through_an_istream() {
        let mut b = Bench::new();
        let buf = b.alloc(super::FILEBUF_SIZE);
        assert_eq!(b.call_u32("__ZNSt13basic_filebufIcSt11char_traitsIcEEC1Ev", &[buf]), buf);
        let home = b.m.fs.guest_home().trim_end_matches('/').to_string();
        let path = b.cstr(&format!("{home}/Documents/filebuf.txt"));
        assert_eq!(b.call_u32("__ZNKSt13basic_filebufIcSt11char_traitsIcEE7is_openEv", &[buf]) & 0xff, 0);
        assert_eq!(b.call_u32("__ZNSt13basic_filebufIcSt11char_traitsIcEE4openEPKcSt13_Ios_Openmode", &[buf, path, 48]), buf);
        assert_eq!(b.call_u32("__ZNKSt13basic_filebufIcSt11char_traitsIcEE7is_openEv", &[buf]) & 0xff, 1);
        let text = b.cstr("42 world");
        let vt = b.read_u32(buf);
        let xsputn = b.read_u32(vt + 12 * 4);
        assert_eq!(b.m.call_guest(xsputn, &[buf, text, 8]).0, 8);
        assert_eq!(b.call_u32("__ZNSt13basic_filebufIcSt11char_traitsIcEE5closeEv", &[buf]), buf);
        assert_eq!(b.call_u32("__ZNSt13basic_filebufIcSt11char_traitsIcEE4openEPKcSt13_Ios_Openmode", &[buf, path, 8]), buf);
        let is = b.alloc(8 + super::IOS_SIZE);
        assert_eq!(b.call_u32("__ZNSiC1EPSt15basic_streambufIcSt11char_traitsIcEE", &[is, buf]), is);
        let out = b.alloc(4);
        b.call_u32("__ZNSirsERi", &[is, out]);
        assert_eq!(b.read_u32(out), 42);
        assert_eq!(b.read_u32(is + 8 + super::IOS_STATE), 0);
        assert_eq!(b.call_u32("__ZNKSt9basic_iosIcSt11char_traitsIcEE4fillEv", &[is + 8]), b' ' as u32);
        let underflow = b.read_u32(vt + 9 * 4);
        assert_eq!(b.m.call_guest(underflow, &[buf]).0, b' ' as u32);
        b.call_u32("__ZNSiD1Ev", &[is]);
        assert_eq!(b.call_u32("__ZNSt13basic_filebufIcSt11char_traitsIcEED1Ev", &[buf]), buf);
        assert!(!b.m.fw.cxx.streams.buf_to_ios.contains_key(&buf));
    }
}

#[cfg(test)]
mod iostream_tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn ostringstream_str_assignment_round_trips() {
        let mut b = Bench::new();
        let os = b.alloc(OSSTREAM.ios + IOS_SIZE);
        b.call_u32("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEEC1ESt13_Ios_Openmode", &[os, MODE_OUT]);
        let src = b.alloc(4);
        cxxstr::construct(&mut b.m, src, b"seeded");
        b.call_u32("__ZNSt19basic_ostringstreamIcSt11char_traitsIcESaIcEE3strERKSs", &[os, src]);
        let dest = b.alloc(4);
        b.call_u32("__ZNKSt19basic_ostringstreamIcSt11char_traitsIcESaIcEE3strEv", &[dest, os]);
        assert_eq!(cxxstr::contents(&b.m, dest), b"seeded".to_vec());
    }

    #[test]
    fn istream_sentry_and_unsigned_long_long_extraction() {
        let mut b = Bench::new();
        let src = b.alloc(4);
        cxxstr::construct(&mut b.m, src, b"   18446744073709551615 x");
        let is = b.alloc(ISSTREAM.ios + IOS_SIZE);
        b.call_u32("__ZNSt19basic_istringstreamIcSt11char_traitsIcESaIcEEC1ERKSsSt13_Ios_Openmode", &[is, src, MODE_IN]);
        let sentry = b.alloc(4);
        assert_eq!(b.call_u32("__ZNSi6sentryC1ERSib", &[sentry, is, 0]), sentry);
        assert_eq!(b.read(sentry, 1)[0], 1);
        let out = b.alloc(8);
        assert_eq!(b.call_u32("__ZNSi10_M_extractIyEERSiRT_", &[is, out]), is);
        assert_eq!(b.read(out, 8), u64::MAX.to_le_bytes().to_vec());
        b.call_u32("__ZNSi10_M_extractIyEERSiRT_", &[is, out]);
        let ios = ios_of(&b.m, is);
        assert_ne!(b.read_u32(ios + IOS_STATE) & FAILBIT, 0);
        b.call_u32("__ZNSi6sentryC1ERSib", &[sentry, is, 0]);
        assert_eq!(b.read(sentry, 1)[0], 0);
    }

    fn facet_of(b: &mut Bench, id_symbol: &str) -> GuestPtr {
        let id = crate::dyld::resolve_symbol(&mut b.m, id_symbol).unwrap_or_else(|e| panic!("{id_symbol}: {e}"));
        let index = b.call_u32("__ZNKSt6locale2id5_M_idEv", &[id]);
        let loc = b.alloc(4);
        b.call("__ZNSt6localeC1Ev", &[loc]);
        let imp = b.read_u32(loc);
        let facets = b.read_u32(imp + 4);
        b.read_u32(facets + index * 4)
    }

    fn slot(b: &Bench, facet: GuestPtr, i: u32) -> GuestPtr {
        b.read_u32(b.read_u32(facet) + i * 4)
    }

    #[test]
    fn char_facets_compare_hash_name_and_translate() {
        let mut b = Bench::new();
        let collate = facet_of(&mut b, "__ZNSt7collateIcE2idE");
        let (x, y) = (b.bytes(b"apple"), b.bytes(b"apricot"));
        let compare = slot(&b, collate, 2);
        assert_eq!(b.m.call_guest(compare, &[collate, x, x + 5, y, y + 7]).0 as i32, -1);
        assert_eq!(b.m.call_guest(compare, &[collate, y, y + 7, x, x + 5]).0 as i32, 1);
        assert_eq!(b.m.call_guest(compare, &[collate, x, x + 2, y, y + 2]).0, 0);
        let hash = slot(&b, collate, 4);
        let ab = b.bytes(b"ab");
        assert_eq!(b.m.call_guest(hash, &[collate, ab, ab + 2]).0, (b'a' as u32).rotate_left(7) + b'b' as u32);
        let out = b.alloc(4);
        let transform = slot(&b, collate, 3);
        b.m.call_guest(transform, &[out, collate, x, x + 5]);
        assert_eq!(cxxstr::contents(&b.m, out), b"apple");
        let numpunct = facet_of(&mut b, "__ZNSt8numpunctIcE2idE");
        let truename = slot(&b, numpunct, 5);
        b.m.call_guest(truename, &[out, numpunct]);
        assert_eq!(cxxstr::contents(&b.m, out), b"true");
        assert_eq!(b.m.call_guest(slot(&b, numpunct, 2), &[numpunct]).0, b'.' as u32);
        let messages = facet_of(&mut b, "__ZNSt8messagesIcE2idE");
        let name = b.alloc(4);
        cxxstr::construct(&mut b.m, name, b"catalog");
        assert_eq!(b.m.call_guest(slot(&b, messages, 2), &[messages, name, 0]).0, 0);
        let dfault = b.alloc(4);
        cxxstr::construct(&mut b.m, dfault, b"fallback");
        let get = slot(&b, messages, 3);
        b.m.call_guest(get, &[out, messages, 0, 1, 7, dfault]);
        assert_eq!(cxxstr::contents(&b.m, out), b"fallback");
    }

    #[test]
    fn istream_vtt_and_long_long_extraction() {
        let mut b = Bench::new();
        let vtt = crate::dyld::resolve_symbol(&mut b.m, "__ZTTSi").unwrap_or_else(|e| panic!("VTT: {e}"));
        let src = b.alloc(4);
        cxxstr::construct(&mut b.m, src, b"-9000000000");
        let is = b.alloc(ISSTREAM.ios + IOS_SIZE);
        b.call_u32("__ZNSt19basic_istringstreamIcSt11char_traitsIcESaIcEEC1ERKSsSt13_Ios_Openmode", &[is, src, MODE_IN]);
        let out = b.alloc(8);
        assert_eq!(b.call_u32("__ZNSi10_M_extractIxEERSiRT_", &[is, out]), is);
        assert_eq!(b.read(out, 8), (-9_000_000_000i64).to_le_bytes().to_vec());
        let plain = b.alloc(8 + IOS_SIZE);
        b.call_u32("__ZNSiC1EPSt15basic_streambufIcSt11char_traitsIcEE", &[plain, 0]);
        assert_eq!(b.read_u32(vtt), b.read_u32(plain));
        assert_eq!(b.read_u32(vtt + 4), b.read_u32(plain + 8));
    }

    #[test]
    fn cin_reads_end_of_file() {
        let mut b = Bench::new();
        let cin = crate::dyld::resolve_symbol(&mut b.m, "__ZSt3cin").unwrap_or_else(|e| panic!("cin: {e}"));
        let out = b.alloc(4);
        b.call_u32("__ZNSirsERi", &[cin, out]);
        let ios = ios_of(&b.m, cin);
        assert_eq!(ios, cin + 8);
        assert_eq!(b.read_u32(ios + IOS_STATE) & (FAILBIT | EOFBIT), FAILBIT | EOFBIT);
    }

    #[test]
    fn iostream_destructors_unregister_through_every_entry() {
        let mut b = Bench::new();
        for (sym, offset, deleting) in [
            ("__ZNSdD1Ev", 0, false),
            ("__ZNSdD0Ev", 0, true),
            ("__ZThn8_NSdD1Ev", 8, false),
            ("__ZThn8_NSdD0Ev", 8, true),
            ("__ZTv0_n12_NSdD1Ev", SSTREAM.ios, false),
            ("__ZTv0_n12_NSdD0Ev", SSTREAM.ios, true),
        ] {
            let s = b.alloc(SSTREAM.ios + IOS_SIZE);
            b.call_u32("__ZNSt18basic_stringstreamIcSt11char_traitsIcESaIcEEC1ESt13_Ios_Openmode", &[s, MODE_IN | MODE_OUT]);
            assert!(b.m.fw.cxx.streams.by_ios.contains_key(&(s + SSTREAM.ios)), "{sym}");
            if offset == SSTREAM.ios {
                let vt = b.alloc(16);
                b.m.mem_mut().write_u32(vt, (SSTREAM.ios as i32).wrapping_neg() as u32);
                b.m.mem_mut().write_u32(s + offset, vt + 12);
            }
            let r = b.call_u32(sym, &[s + offset]);
            if !deleting {
                assert_eq!(r, s, "{sym}");
            }
            assert!(!b.m.fw.cxx.streams.by_ios.contains_key(&(s + SSTREAM.ios)), "{sym}");
        }
        let w = b.alloc(16);
        let text = b.alloc(12);
        for (i, c) in [b'h', b'i', 0].iter().enumerate() {
            b.m.mem_mut().write_u32(text + i as u32 * 4, *c as u32);
        }
        b.call_u32("__ZNSbIwSt11char_traitsIwESaIwEEC1EPKwRKS1_", &[w, text, 0]);
        let p = b.call_u32("__ZNKSbIwSt11char_traitsIwESaIwEE5c_strEv", &[w]);
        assert_eq!(b.read(p, 12), vec![b'h', 0, 0, 0, b'i', 0, 0, 0, 0, 0, 0, 0]);
    }
}
use crate::foundation::array::ItemCallbacks;
use crate::foundation::number::{new_number, NumberData};
use crate::foundation::string::{get_or_constant, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    type_array_callbacks: GuestPtr,
    #[serde(with = "crate::savestate::static_keys")]
    cells: HashMap<&'static str, GuestPtr>,
    sources: Vec<Id>,
    streams: Vec<Id>,
    sockets: Vec<Id>,
    pub stopped_threads: std::collections::HashSet<u32>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CfSocket {
    fd: i32,
    valid: bool,
    callout: GuestPtr,
    types: u32,
    enabled: u32,
    info: GuestPtr,
    release: GuestPtr,
    flags: u32,
    source: Id,
    connect_error: Option<i32>,
    #[serde(default)]
    connecting: bool,
    #[serde(default)]
    waiting: bool,
}

const SOCK_READ: u32 = 1;
const SOCK_ACCEPT: u32 = 2;
const SOCK_DATA: u32 = 3;
const SOCK_CONNECT: u32 = 4;
const SOCK_WRITE: u32 = 8;
const SOCK_CLOSE_ON_INVALIDATE: u32 = 128;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RawArray(pub Vec<u32>);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BitVector(pub Vec<bool>);

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SourceData {
    info: GuestPtr,
    perform: GuestPtr,
    schedule: GuestPtr,
    cancel: GuestPtr,
    release: GuestPtr,
    signaled: bool,
    valid: bool,
    scheduled: Vec<(Id, Id)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct HttpMessage {
    method: String,
    url: Id,
    version: String,
    headers: Vec<(String, String)>,
    body: Id,
    status: i32,
    request: bool,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    parse: Option<HttpParse>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct HttpParse {
    pending: Vec<u8>,
    start_line: bool,
    complete: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ReadStream {
    pub request: Id,
    pub status: u32,
    pub client: Option<(u32, GuestPtr, GuestPtr, GuestPtr)>,
    pub scheduled: bool,
    pub error: Id,
    pending_error: bool,
    pub props: Vec<(Id, Id)>,
    #[serde(default)]
    pub delegate: Id,
    #[serde(default)]
    pub tid: u32,
    #[serde(default)]
    pub net: Option<super::cfstream::NetStream>,
}

impl ReadStream {
    fn new(request: Id, net: Option<super::cfstream::NetStream>) -> ReadStream {
        ReadStream { request, status: 0, client: None, scheduled: false, error: NIL, pending_error: false, props: Vec::new(), delegate: NIL, tid: 0, net }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct HttpAuth {
    scheme: String,
    realm: Option<String>,
}

fn type_retain(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn type_release(m: &mut Machine) {
    let (_alloc, v): (GuestPtr, Id) = m.args();
    objc::release(m, v);
}

fn type_description(m: &mut Machine) {
    let (v,): (Id,) = m.args();
    let d = msg(m, v, "description", &[]);
    let r = msg(m, d, "copy", &[]);
    m.ret_u32(r);
}

fn type_equal(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    let r = a == b || (a != NIL && b != NIL && msg(m, a, "isEqual:", &[b]) & 0xff != 0);
    m.ret_bool(r);
}

fn type_array_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cf3.type_array_callbacks == 0 {
        let p = m.alloc_static(20);
        let fns = [
            0,
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.retain", type_retain),
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.release", type_release),
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.copyDescription", type_description),
            crate::dyld::host_fn_trampoline(m, "kCFTypeArrayCallBacks.equal", type_equal),
        ];
        for (i, f) in fns.iter().enumerate() {
            m.mem_mut().write_u32(p + i as u32 * 4, *f);
        }
        m.fw.cf3.type_array_callbacks = p;
    }
    m.fw.cf3.type_array_callbacks
}

fn read_callbacks(m: &Machine, cb: GuestPtr) -> ItemCallbacks {
    ItemCallbacks { retain: m.mem().read_u32(cb + 4), release: m.mem().read_u32(cb + 8), equal: m.mem().read_u32(cb + 16) }
}

enum ArrayKind {
    Objects(Option<ItemCallbacks>),
    Raw,
}

fn array_kind(m: &mut Machine, cb: GuestPtr) -> ArrayKind {
    if cb == 0 {
        return ArrayKind::Raw;
    }
    let tcb = type_array_callbacks(m);
    let version = m.mem().read_u32(cb);
    if version != 0 {
        m.crash(&format!("CFArrayCallBacks version {version} is not implemented yet"));
    }
    let custom = read_callbacks(m, cb);
    if cb == tcb || custom == read_callbacks(m, tcb) {
        return ArrayKind::Objects(None);
    }
    ArrayKind::Objects(Some(custom))
}

fn new_raw(m: &mut Machine, items: Vec<u32>) -> Id {
    let cls = raw_class(m);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RawArray(items));
    o
}

pub fn raw_items(m: &Machine, a: Id) -> Option<Vec<u32>> {
    m.objc.host::<RawArray>(a).map(|r| r.0.clone())
}

pub fn new_raw_array(m: &mut Machine, items: Vec<u32>) -> Id {
    let cls = raw_class(m);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RawArray(items));
    o
}

fn raw_class(m: &mut Machine) -> Class {
    objc::class_named(m, "__CFRawArray")
}

fn array_create(m: &mut Machine) {
    let (_alloc, values, n, cb): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let items: Vec<u32> = (0..n.max(0) as u32).map(|i| m.mem().read_u32(values + i * 4)).collect();
    let r = match array_kind(m, cb) {
        ArrayKind::Objects(None) => crate::foundation::array::new_array(m, &items),
        ArrayKind::Objects(Some(c)) => crate::foundation::array::new_array_with_callbacks(m, false, &items, c),
        ArrayKind::Raw => new_raw(m, items),
    };
    m.ret_u32(r);
}

fn array_create_mutable(m: &mut Machine) {
    let (_alloc, _cap, cb): (GuestPtr, i32, GuestPtr) = m.args();
    let r = match array_kind(m, cb) {
        ArrayKind::Objects(None) => crate::foundation::array::new_mutable_array(m, &[]),
        ArrayKind::Objects(Some(c)) => crate::foundation::array::new_array_with_callbacks(m, true, &[], c),
        ArrayKind::Raw => new_raw(m, Vec::new()),
    };
    m.ret_u32(r);
}

fn array_append(m: &mut Machine) {
    let (a, v): (Id, u32) = m.args();
    msg(m, a, "addObject:", &[v]);
}

fn array_remove_all(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    msg(m, a, "removeAllObjects", &[]);
}

fn array_remove_at(m: &mut Machine) {
    let (a, i): (Id, u32) = m.args();
    msg(m, a, "removeObjectAtIndex:", &[i]);
}

fn array_insert_at(m: &mut Machine) {
    let (a, i, v): (Id, u32, u32) = m.args();
    msg(m, a, "insertObject:atIndex:", &[v, i]);
}

fn array_set_at(m: &mut Machine) {
    let (a, i, v): (Id, u32, u32) = m.args();
    let n = msg(m, a, "count", &[]);
    if i == n {
        msg(m, a, "addObject:", &[v]);
    } else {
        msg(m, a, "replaceObjectAtIndex:withObject:", &[i, v]);
    }
}

fn array_create_mutable_copy(m: &mut Machine) {
    let (_alloc, _cap, a): (GuestPtr, i32, Id) = m.args();
    let r = msg(m, a, "mutableCopy", &[]);
    m.ret_u32(r);
}

fn raw(m: &mut Machine, this: Id) -> &mut RawArray {
    if m.objc.host::<RawArray>(this).is_none() {
        m.objc.set_host(this, RawArray(Vec::new()));
    }
    m.objc.host_mut::<RawArray>(this).expect("raw array")
}

fn raw_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = raw(m, this).0.len() as u32;
    m.ret_u32(r);
}

fn raw_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let Some(v) = raw(m, this).0.get(i as usize).copied() else {
        objc::raise_exception(m, "NSRangeException", "CFArrayGetValueAtIndex: index out of bounds");
    };
    m.ret_u32(v);
}

fn raw_add(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    raw(m, this).0.push(v);
}

fn raw_insert(m: &mut Machine) {
    let (this, _sel, v, i): (Id, Sel, u32, u32) = m.args();
    if i as usize > raw(m, this).0.len() {
        objc::raise_exception(m, "NSRangeException", "CFArrayInsertValueAtIndex: index out of bounds");
    }
    raw(m, this).0.insert(i as usize, v);
}

fn raw_replace(m: &mut Machine) {
    let (this, _sel, i, v): (Id, Sel, u32, u32) = m.args();
    let Some(slot) = raw(m, this).0.get_mut(i as usize) else {
        objc::raise_exception(m, "NSRangeException", "CFArraySetValueAtIndex: index out of bounds");
    };
    *slot = v;
}

fn raw_remove_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    if i as usize >= raw(m, this).0.len() {
        objc::raise_exception(m, "NSRangeException", "CFArrayRemoveValueAtIndex: index out of bounds");
    }
    raw(m, this).0.remove(i as usize);
}

fn raw_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    raw(m, this).0.clear();
}

fn raw_mutable_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = raw(m, this).0.clone();
    let o = new_raw(m, items);
    m.ret_u32(o);
}

fn bit_vector_create(m: &mut Machine) {
    let (_alloc, bytes, n): (GuestPtr, GuestPtr, i32) = m.args();
    let n = n.max(0) as u32;
    let bits: Vec<bool> = (0..n).map(|i| bytes != 0 && m.mem().read_u8(bytes + i / 8) & (0x80 >> (i % 8)) != 0).collect();
    let cls = objc::class_named(m, "__CFBitVector");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, BitVector(bits));
    m.ret_u32(o);
}

fn bit_vector_create_mutable_copy(m: &mut Machine) {
    let (_alloc, cap, src): (GuestPtr, i32, Id) = m.args();
    let mut bits = m.objc.host::<BitVector>(src).map(|b| b.0.clone()).unwrap_or_default();
    if cap > 0 && (cap as usize) > bits.len() {
        bits.reserve(cap as usize - bits.len());
    }
    let cls = objc::class_named(m, "__CFBitVector");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, BitVector(bits));
    m.ret_u32(o);
}

fn bit_vector_get(m: &mut Machine) {
    let (bv, i): (Id, u32) = m.args();
    let r = m.objc.host::<BitVector>(bv).and_then(|b| b.0.get(i as usize).copied()).unwrap_or(false);
    m.ret_u32(r as u32);
}

fn bit_vector_set(m: &mut Machine) {
    let (bv, i, v): (Id, u32, u32) = m.args();
    if let Some(b) = m.objc.host_mut::<BitVector>(bv) {
        if (i as usize) < b.0.len() {
            b.0[i as usize] = v != 0;
        }
    }
}

fn bit_vector_count(m: &mut Machine) {
    let (bv,): (Id,) = m.args();
    let r = m.objc.host::<BitVector>(bv).map(|b| b.0.len()).unwrap_or(0) as u32;
    m.ret_u32(r);
}

fn bit_vector_set_count(m: &mut Machine) {
    let (bv, n): (Id, i32) = m.args();
    if let Some(b) = m.objc.host_mut::<BitVector>(bv) {
        b.0.resize(n.max(0) as usize, false);
    }
}

fn bundle_copy_resource_url(m: &mut Machine) {
    let (b, name, ext, dir): (Id, Id, Id, Id) = m.args();
    let u = crate::foundation::bundle::resource_url(m, b, name, ext, dir);
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn bundle_copy_dir_url(m: &mut Machine, suffix: &str) -> Id {
    let (b,): (Id,) = m.args();
    let root = crate::foundation::bundle::root_path(m, b);
    let u = crate::foundation::url::new_file_url(m, &format!("{root}{suffix}"));
    objc::retain(m, u)
}

fn bundle_copy_bundle_url(m: &mut Machine) {
    let r = bundle_copy_dir_url(m, "/");
    m.ret_u32(r);
}

fn bundle_copy_resources_url(m: &mut Machine) {
    let r = bundle_copy_dir_url(m, "/");
    m.ret_u32(r);
}

fn bundle_copy_executable_url(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let p = msg(m, b, "executablePath", &[]);
    let r = if p == NIL {
        NIL
    } else {
        let u = objc::msg_class(m, "NSURL", "fileURLWithPath:", &[p]);
        objc::retain(m, u)
    };
    m.ret_u32(r);
}

fn url_path_string(m: &mut Machine, url: Id) -> Option<String> {
    if url == NIL {
        return None;
    }
    if msg(m, url, "isFileURL", &[]) & 0xff == 0 {
        return None;
    }
    let abs = msg(m, url, "absoluteURL", &[]);
    let p = msg(m, if abs == NIL { url } else { abs }, "path", &[]);
    if p == NIL {
        None
    } else {
        Some(to_rust(m, p))
    }
}

fn url_get_file_system_representation(m: &mut Machine) {
    let (url, _resolve, buf, max): (Id, u32, GuestPtr, i32) = m.args();
    let ok = match url_path_string(m, url) {
        Some(p) if p.len() < max.max(0) as usize => {
            m.mem_mut().write_cstr(buf, p.as_bytes());
            true
        }
        _ => false,
    };
    m.ret_bool(ok);
}

fn url_copy_file_system_path(m: &mut Machine) {
    let (url, style): (Id, i32) = m.args();
    if style != 0 {
        m.crash(&format!("CFURLCopyFileSystemPath with path style {style} (only kCFURLPOSIXPathStyle is implemented)"));
    }
    let r = match url_path_string(m, url) {
        Some(p) => new_string(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn url_retained(m: &mut Machine, url: Id, sel: &str, args: &[u32]) -> Id {
    if url == NIL {
        return NIL;
    }
    let r = msg(m, url, sel, args);
    objc::retain(m, r)
}

fn url_copy_deleting_last(m: &mut Machine) {
    let (_alloc, url): (Id, Id) = m.args();
    let r = url_retained(m, url, "URLByDeletingLastPathComponent", &[]);
    m.ret_u32(r);
}

fn url_copy_appending(m: &mut Machine) {
    let (_alloc, url, comp, dir): (Id, Id, Id, u32) = m.args();
    let r = url_retained(m, url, "URLByAppendingPathComponent:isDirectory:", &[comp, dir & 0xff]);
    m.ret_u32(r);
}

fn url_copy_last_component(m: &mut Machine) {
    let (url,): (Id,) = m.args();
    let r = url_retained(m, url, "lastPathComponent", &[]);
    m.ret_u32(r);
}

fn url_copy_extension(m: &mut Machine) {
    let (url,): (Id,) = m.args();
    let last = if url == NIL { NIL } else { msg(m, url, "lastPathComponent", &[]) };
    let r = if last == NIL {
        NIL
    } else {
        let e = msg(m, last, "pathExtension", &[]);
        if e == NIL || msg(m, e, "length", &[]) == 0 { NIL } else { objc::retain(m, e) }
    };
    m.ret_u32(r);
}

fn file_url(m: &mut Machine, path: Id, dir: u32) -> Id {
    if path == NIL {
        return NIL;
    }
    let u = msg_class(m, "NSURL", "fileURLWithPath:isDirectory:", &[path, dir & 0xff]);
    objc::retain(m, u)
}

fn url_create_with_fs_path(m: &mut Machine) {
    let (_alloc, path, style, dir): (Id, Id, i32, u32) = m.args();
    if style != 0 {
        m.crash(&format!("CFURLCreateWithFileSystemPath with path style {style} (only kCFURLPOSIXPathStyle is implemented)"));
    }
    let r = file_url(m, path, dir);
    m.ret_u32(r);
}

fn url_create_from_fs_rep(m: &mut Machine) {
    let (_alloc, buf, len, dir): (Id, GuestPtr, i32, u32) = m.args();
    let bytes = m.mem().bytes(buf, len.max(0) as u32).to_vec();
    let s = String::from_utf8_lossy(&bytes).into_owned();
    let p = crate::foundation::string::new_autoreleased(m, &s);
    let r = file_url(m, p, dir);
    m.ret_u32(r);
}

fn bundle_identifier(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let r = msg(m, b, "bundleIdentifier", &[]);
    m.ret_u32(r);
}

fn bundle_info(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let r = msg(m, b, "infoDictionary", &[]);
    m.ret_u32(r);
}

fn bundle_version_number(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let k = get_or_constant(m, "CFBundleVersion");
    let v = msg(m, b, "objectForInfoDictionaryKey:", &[k]);
    let s = if v == NIL { String::new() } else { to_rust(m, v) };
    let mut it = s.split('.').map(|p| p.trim().parse::<u32>().unwrap_or(0));
    let major = it.next().unwrap_or(0).min(99);
    let minor = it.next().unwrap_or(0).min(9);
    let bug = it.next().unwrap_or(0).min(9);
    let major_bcd = ((major / 10) << 4) | (major % 10);
    let r = (major_bcd << 24) | (minor << 20) | (bug << 16) | (0x80 << 8);
    m.ret_u32(r);
}

fn data_create(m: &mut Machine) {
    let (_alloc, bytes, n): (GuestPtr, GuestPtr, i32) = m.args();
    let v = if bytes == 0 { Vec::new() } else { m.mem().bytes(bytes, n.max(0) as u32).to_vec() };
    let r = crate::foundation::data::new_data(m, &v);
    m.ret_u32(r);
}

fn data_get_byte_ptr(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "bytes", &[]);
    m.ret_u32(r);
}

fn data_get_length(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "length", &[]);
    m.ret_u32(r);
}

fn data_get_bytes(m: &mut Machine) {
    let (d, loc, len, out): (Id, u32, u32, GuestPtr) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, d);
    let s = (loc as usize).min(bytes.len());
    let e = (s + len as usize).min(bytes.len());
    m.mem_mut().write_bytes(out, &bytes[s..e]);
}

fn number_get_type(m: &mut Machine) {
    let (n,): (Id,) = m.args();
    let r = match crate::foundation::number::number_of(m, n) {
        Some(NumberData::Bool(_)) => 7,
        Some(NumberData::Int(v)) if v >= i32::MIN as i64 && v <= i32::MAX as i64 => 3,
        Some(NumberData::Int(_)) => 4,
        Some(NumberData::UInt(_)) => 4,
        Some(NumberData::Float(_)) => 5,
        Some(NumberData::Double(_)) => 6,
        None => 3,
    };
    m.ret_i32(r);
}

fn number_is_float_type(m: &mut Machine) {
    let (n,): (Id,) = m.args();
    let r = matches!(crate::foundation::number::number_of(m, n), Some(NumberData::Float(_) | NumberData::Double(_)));
    m.ret_bool(r);
}

fn make_collectable(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    m.ret_u32(o);
}

const ENCODINGS: &[(u32, u32, &str)] = &[
    (4, 0x0800_0100, "utf-8"),
    (1, 0x0600, "us-ascii"),
    (5, 0x0201, "iso-8859-1"),
    (30, 0, "macintosh"),
    (10, 0x0100, "utf-16"),
    (12, 0x0500, "windows-1252"),
    (7, 0x0BFF, "x-nonlossyascii"),
    (3, 0x0920, "euc-jp"),
    (8, 0x0A01, "shift_jis"),
    (9, 0x0202, "iso-8859-2"),
    (11, 0x0501, "windows-1250"),
    (13, 0x0503, "windows-1253"),
    (14, 0x0504, "windows-1254"),
    (15, 0x0502, "windows-1251"),
    (21, 0x0821, "iso-2022-jp"),
    (0x9000_0100, 0x1000_0100, "utf-16be"),
    (0x9400_0100, 0x1400_0100, "utf-16le"),
    (0x8c00_0100, 0x0c00_0100, "utf-32"),
    (0x9800_0100, 0x1800_0100, "utf-32be"),
    (0x9c00_0100, 0x1c00_0100, "utf-32le"),
];

pub fn ns_encoding_of_cf(e: u32) -> u32 {
    ENCODINGS.iter().find(|x| x.1 == e).map(|x| x.0).unwrap_or(0x8000_0000 | e)
}

fn cf_to_ns(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    m.ret_u32(ns_encoding_of_cf(e));
}

fn ns_to_cf(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = ENCODINGS.iter().find(|x| x.0 == e).map(|x| x.1).unwrap_or(if e & 0x8000_0000 != 0 { e & 0x7fff_ffff } else { 0xffff_ffff });
    m.ret_u32(r);
}

fn cf_to_iana(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = match ENCODINGS.iter().find(|x| x.1 == e) {
        Some(x) => get_or_constant(m, x.2),
        None => NIL,
    };
    m.ret_u32(r);
}

fn iana_to_cf(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let name = to_rust(m, s).to_ascii_lowercase();
    let alias = match name.as_str() {
        "utf8" => "utf-8",
        "ascii" => "us-ascii",
        "latin1" | "iso_8859-1" => "iso-8859-1",
        "sjis" | "x-sjis" => "shift_jis",
        "cp1252" => "windows-1252",
        other => other,
    };
    let r = ENCODINGS.iter().find(|x| x.2 == alias).map(|x| x.1).unwrap_or(0xffff_ffff);
    m.ret_u32(r);
}

fn string_with_characters(m: &mut Machine) {
    let (_alloc, chars, n): (GuestPtr, GuestPtr, i32) = m.args();
    let units: Vec<u16> = (0..n.max(0) as u32).map(|i| m.mem().read_u16(chars + i * 2)).collect();
    let s = String::from_utf16_lossy(&units);
    let r = new_string(m, &s);
    m.ret_u32(r);
}

fn replace_percent_escapes(m: &mut Machine) {
    let (_alloc, s, keep, _enc): (GuestPtr, Id, Id, u32) = m.args();
    let text = to_rust(m, s);
    let keep: Vec<char> = if keep == NIL { Vec::new() } else { to_rust(m, keep).chars().collect() };
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut ok = true;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
            match hex {
                Some(v) if keep.contains(&(v as char)) => {
                    out.extend_from_slice(&b[i..i + 3]);
                }
                Some(v) => out.push(v),
                None => {
                    ok = false;
                    break;
                }
            }
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    let r = match (ok, String::from_utf8(out)) {
        (true, Ok(t)) => new_string(m, &t),
        _ => NIL,
    };
    m.ret_u32(r);
}

fn source_create(m: &mut Machine) {
    let (_alloc, _order, ctx): (GuestPtr, i32, GuestPtr) = m.args();
    let version = m.mem().read_u32(ctx);
    if version != 0 {
        m.crash(&format!("CFRunLoopSourceCreate: version {version} (mach port) sources are not implemented yet"));
    }
    let r32 = |o: u32| m.mem().read_u32(ctx + o);
    let (info, retain, release, schedule, cancel, perform) = (r32(4), r32(8), r32(12), r32(28), r32(32), r32(36));
    if retain != 0 && info != 0 {
        m.call_guest(retain, &[info]);
    }
    let cls = objc::class_named(m, "__CFRunLoopSource");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SourceData { info, perform, schedule, cancel, release, signaled: false, valid: true, scheduled: Vec::new() });
    m.ret_u32(o);
}

fn source_add(m: &mut Machine) {
    let (rl, src, mode): (Id, Id, Id) = m.args();
    let Some(schedule) = m.objc.host_mut::<SourceData>(src).map(|s| {
        s.scheduled.push((rl, mode));
        (s.schedule, s.info)
    }) else {
        return;
    };
    if !m.fw.cf3.sources.contains(&src) {
        let s = objc::retain(m, src);
        m.fw.cf3.sources.push(s);
    }
    if schedule.0 != 0 {
        m.call_guest(schedule.0, &[schedule.1, rl, mode]);
    }
}

fn source_remove(m: &mut Machine) {
    let (rl, src, mode): (Id, Id, Id) = m.args();
    let Some((cancel, info, empty)) = m.objc.host_mut::<SourceData>(src).map(|s| {
        s.scheduled.retain(|x| *x != (rl, mode));
        (s.cancel, s.info, s.scheduled.is_empty())
    }) else {
        return;
    };
    if cancel != 0 {
        m.call_guest(cancel, &[info, rl, mode]);
    }
    if empty && m.fw.cf3.sources.contains(&src) {
        m.fw.cf3.sources.retain(|x| *x != src);
        objc::release(m, src);
    }
}

fn source_signal(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    if let Some(s) = m.objc.host_mut::<SourceData>(src) {
        s.signaled = true;
    }
}

fn source_invalidate(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    let list = m.objc.host_mut::<SourceData>(src).map(|s| {
        s.valid = false;
        std::mem::take(&mut s.scheduled)
    });
    let Some(list) = list else { return };
    let (cancel, info) = m.objc.host::<SourceData>(src).map(|s| (s.cancel, s.info)).unwrap_or((0, 0));
    for (rl, mode) in list {
        if cancel != 0 {
            m.call_guest(cancel, &[info, rl, mode]);
        }
    }
    if m.fw.cf3.sources.contains(&src) {
        m.fw.cf3.sources.retain(|x| *x != src);
        objc::release(m, src);
    }
}

fn source_is_valid(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    let r = m.objc.host::<SourceData>(src).is_some_and(|s| s.valid);
    m.ret_u32(r as u32);
}

fn source_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((release, info)) = m.objc.host::<SourceData>(this).map(|s| (s.release, s.info)) {
        if release != 0 && info != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

fn socket_new(m: &mut Machine, fd: i32, types: u32, callout: GuestPtr, ctx: GuestPtr) -> Id {
    let (mut info, retain, release) = if ctx != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if retain != 0 && info != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let cls = objc::class_named(m, "__CFSocket");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CfSocket { fd, valid: true, callout, types, enabled: types, info, release, flags: SOCK_READ | SOCK_ACCEPT | SOCK_DATA | SOCK_CLOSE_ON_INVALIDATE, source: NIL, connect_error: None, connecting: false, waiting: false });
    m.fw.cf3.sockets.push(o);
    o
}

fn socket_create(m: &mut Machine) {
    let (_alloc, family, kind, proto, types, callout, ctx): (GuestPtr, i32, i32, i32, u32, GuestPtr, GuestPtr) = m.args();
    let proto = proto.max(0);
    let family = if family <= 0 { 2 } else { family };
    let kind = if kind <= 0 { 1 } else { kind };
    if family != 2 && family != 30 && family != 1 {
        m.ret_u32(0);
        return;
    }
    let host = if crate::net::enabled(m) && family != 1 {
        match crate::net::sock::create(family, kind, proto) {
            Ok(h) => Some(h),
            Err(_) => {
                m.ret_u32(0);
                return;
            }
        }
    } else {
        None
    };
    let fd = crate::libc::posix::alloc_fd(
        m,
        crate::libc::posix::Fd::Socket(crate::libc::posix::SocketState { domain: family, kind, options: Vec::new(), nonblocking: false, port: 0, queue: std::collections::VecDeque::new(), host }),
    );
    let o = socket_new(m, fd, types, callout, ctx);
    m.ret_u32(o);
}

fn socket_create_with_native(m: &mut Machine) {
    let (_alloc, fd, types, callout, ctx): (GuestPtr, i32, u32, GuestPtr, GuestPtr) = m.args();
    let existing = m.fw.cf3.sockets.iter().copied().find(|s| m.objc.host::<CfSocket>(*s).is_some_and(|d| d.fd == fd && d.valid));
    if let Some(s) = existing {
        let r = objc::retain(m, s);
        m.ret_u32(r);
        return;
    }
    let o = socket_new(m, fd, types, callout, ctx);
    m.ret_u32(o);
}

fn sock(m: &mut Machine, s: Id) -> &mut CfSocket {
    if m.objc.host::<CfSocket>(s).is_none() {
        m.crash(&format!("CFSocket function called on an invalid socket {s:#x}"));
    }
    m.objc.host_mut::<CfSocket>(s).expect("socket")
}

fn socket_get_native(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let d = sock(m, s);
    let r = if d.valid { d.fd } else { -1 };
    m.ret_i32(r);
}

fn socket_is_valid(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = sock(m, s).valid;
    m.ret_bool(r);
}

fn socket_set_flags(m: &mut Machine) {
    let (s, flags): (Id, u32) = m.args();
    sock(m, s).flags = flags;
}

fn socket_get_flags(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = sock(m, s).flags;
    m.ret_u32(r);
}

fn socket_enable(m: &mut Machine) {
    let (s, types): (Id, u32) = m.args();
    let d = sock(m, s);
    d.enabled |= types & d.types;
}

fn socket_disable(m: &mut Machine) {
    let (s, types): (Id, u32) = m.args();
    sock(m, s).enabled &= !types;
}

fn socket_invalidate(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let (was, fd, flags, info, release, source) = {
        let d = sock(m, s);
        let was = std::mem::replace(&mut d.valid, false);
        (was, d.fd, d.flags, std::mem::replace(&mut d.info, 0), d.release, d.source)
    };
    if !was {
        return;
    }
    if flags & SOCK_CLOSE_ON_INVALIDATE != 0 {
        m.fw.libc.fds.remove(&fd);
    }
    if source != NIL {
        if let Some(src) = m.objc.host_mut::<SourceData>(source) {
            src.valid = false;
            src.scheduled.clear();
        }
        if m.fw.cf3.sources.contains(&source) {
            m.fw.cf3.sources.retain(|x| *x != source);
            objc::release(m, source);
        }
    }
    m.fw.cf3.sockets.retain(|x| *x != s);
    if release != 0 && info != 0 {
        m.call_guest(release, &[info]);
    }
}

fn socket_set_address(m: &mut Machine) {
    let (s, address): (Id, Id) = m.args();
    let fd = sock(m, s).fd;
    if address == NIL {
        m.ret_i32(-1);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, address);
    if let Some(h) = crate::net::sock::host(m, fd) {
        let r = match crate::net::sock::decode_addr(&bytes) {
            Some(a) => crate::net::sock::bind_host(&h, host_target(&h, a)).and_then(|_| if h.stream { crate::net::sock::listen_host(&h, 256) } else { Ok(()) }),
            None => Err(22),
        };
        m.ret_i32(if r.is_ok() { 0 } else { -1 });
        return;
    }
    let ok = if crate::libc::loopback::is_udp4_fd(m, fd) {
        crate::libc::loopback::bind(m, fd, bytes).is_ok()
    } else {
        match m.fw.libc.fds.get_mut(&fd) {
            Some(crate::libc::posix::Fd::Socket(st)) => {
                st.options.push((-1, -1, bytes));
                true
            }
            _ => false,
        }
    };
    m.ret_i32(if ok { 0 } else { -1 });
}

fn host_target(h: &crate::net::sock::HostSock, a: std::net::SocketAddr) -> std::net::SocketAddr {
    match (h.domain, a) {
        (crate::net::sock::AF_INET6, std::net::SocketAddr::V4(v)) => std::net::SocketAddr::V6(std::net::SocketAddrV6::new(v.ip().to_ipv6_mapped(), v.port(), 0, 0)),
        (_, a) => a,
    }
}

fn socket_copy_address(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let fd = sock(m, s).fd;
    if let Some(h) = crate::net::sock::host(m, fd) {
        let r = match crate::net::sock::addresses(&h).0 {
            Some(a) => crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&a)),
            None => NIL,
        };
        m.ret_u32(r);
        return;
    }
    let bytes = match m.fw.libc.fds.get(&fd) {
        Some(crate::libc::posix::Fd::Socket(st)) => {
            if crate::libc::loopback::is_udp4(st) {
                let mut v = vec![0u8; 16];
                v[0] = 16;
                v[1] = 2;
                v[2..4].copy_from_slice(&st.port.to_be_bytes());
                Some(v)
            } else {
                Some(st.options.iter().rev().find(|o| o.0 == -1 && o.1 == -1).map(|o| o.2.clone()).unwrap_or_else(|| {
                    let mut v = vec![0u8; 16];
                    v[0] = 16;
                    v[1] = st.domain as u8;
                    v
                }))
            }
        }
        _ => None,
    };
    let r = match bytes {
        Some(b) => crate::foundation::data::new_data(m, &b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn socket_copy_peer_address(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let fd = sock(m, s).fd;
    let peer = crate::net::sock::host(m, fd).and_then(|h| crate::net::sock::addresses(&h).1);
    let r = match peer {
        Some(a) => crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&a)),
        None => NIL,
    };
    m.ret_u32(r);
}

fn socket_connect_host(m: &mut Machine, s: Id, h: crate::net::sock::HostSock, address: Id, timeout: f64) {
    let saved = crate::net::save_args(m);
    let (types, waiting) = {
        let d = sock(m, s);
        (d.types, d.waiting)
    };
    if !waiting {
        let bytes = crate::foundation::data::bytes_of(m, address);
        let Some(to) = crate::net::sock::decode_addr(&bytes) else {
            m.ret_i32(-1);
            return;
        };
        match crate::net::sock::start_connect(&h, host_target(&h, to)) {
            Err(_) => {
                m.ret_i32(-1);
                return;
            }
            Ok(false) => {
                if timeout < 0.0 && types & SOCK_CONNECT != 0 {
                    sock(m, s).connecting = true;
                }
                m.ret_i32(0);
                return;
            }
            Ok(true) => {
                if timeout < 0.0 {
                    sock(m, s).connecting = true;
                    m.ret_i32(0);
                    return;
                }
                sock(m, s).waiting = true;
            }
        }
    }
    let limit = if timeout > 0.0 { Some(std::time::Duration::from_secs_f64(timeout.min(3600.0))) } else { None };
    let slot = h.slot.clone();
    match crate::net::wait(m, "CFSocketConnectToAddress", limit, move |_| slot.lock().map(|x| !x.connecting()).unwrap_or(true)) {
        crate::net::Wait::Blocked => crate::net::restore_args(m, &saved),
        crate::net::Wait::TimedOut => {
            sock(m, s).waiting = false;
            m.ret_i32(-2);
        }
        crate::net::Wait::Ready => {
            sock(m, s).waiting = false;
            let err = crate::net::sock::finish_connect(&h).unwrap_or(0);
            m.ret_i32(if err == 0 { 0 } else { -1 });
        }
    }
}

fn socket_connect(m: &mut Machine) {
    let (s, address, timeout): (Id, Id, f64) = m.args();
    if address == NIL {
        m.ret_i32(-1);
        return;
    }
    let fd = sock(m, s).fd;
    if let Some(h) = crate::net::sock::host(m, fd) {
        if !sock(m, s).valid {
            m.ret_i32(-1);
            return;
        }
        socket_connect_host(m, s, h, address, timeout);
        return;
    }
    let d = sock(m, s);
    if !d.valid {
        m.ret_i32(-1);
        return;
    }
    if timeout < 0.0 {
        if d.types & SOCK_CONNECT != 0 {
            d.connect_error = Some(crate::libc::loopback::ENETUNREACH);
        }
        m.ret_i32(0);
        return;
    }
    m.ret_i32(-1);
}

fn socket_create_source(m: &mut Machine) {
    let (_alloc, s, _order): (GuestPtr, Id, i32) = m.args();
    let existing = sock(m, s).source;
    if existing != NIL {
        let r = objc::retain(m, existing);
        m.ret_u32(r);
        return;
    }
    let cls = objc::class_named(m, "__CFRunLoopSource");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SourceData { info: 0, perform: 0, schedule: 0, cancel: 0, release: 0, signaled: false, valid: true, scheduled: Vec::new() });
    objc::retain(m, o);
    sock(m, s).source = o;
    m.ret_u32(o);
}

fn socket_live(m: &Machine, s: Id) -> Option<u32> {
    m.objc.host::<CfSocket>(s).filter(|d| d.valid).map(|d| d.enabled)
}

fn socket_disable_bits(m: &mut Machine, s: Id, bits: u32) {
    if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
        d.enabled &= !bits;
    }
}

fn host_socket_events(m: &mut Machine, s: Id, h: &crate::net::sock::HostSock, callout: GuestPtr, info: GuestPtr, flags: u32) -> bool {
    let mut did = false;
    if m.objc.host::<CfSocket>(s).is_some_and(|d| d.connecting) {
        let Some(err) = crate::net::sock::finish_connect(h) else { return false };
        if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
            d.connecting = false;
        }
        if socket_live(m, s).is_some_and(|e| e & SOCK_CONNECT != 0) {
            socket_disable_bits(m, s, SOCK_CONNECT);
            if err != 0 {
                let cell = m.heap.alloc(4);
                m.mem_mut().write_u32(cell, err as u32);
                m.call_guest(callout, &[s, SOCK_CONNECT, 0, cell, info]);
                m.heap.free(cell);
            } else {
                m.call_guest(callout, &[s, SOCK_CONNECT, 0, 0, info]);
            }
            did = true;
        }
        if err != 0 {
            return did;
        }
    }
    let Some(enabled) = socket_live(m, s) else { return did };
    let kind = enabled & 3;
    let (readable, writable) = match h.slot.lock() {
        Ok(mut x) => (x.readable(), x.writable()),
        Err(_) => return did,
    };
    let listener = crate::net::sock::is_stream_listener(h);
    if kind == SOCK_ACCEPT && listener {
        while let Some((stream, peer)) = crate::net::sock::take_accepted(h) {
            let nfd = crate::net::sock::adopt_stream(m, h.domain, stream, peer);
            let addr = crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&peer));
            let cell = m.heap.alloc(4);
            m.mem_mut().write_u32(cell, nfd as u32);
            m.call_guest(callout, &[s, SOCK_ACCEPT, addr, cell, info]);
            m.heap.free(cell);
            objc::release(m, addr);
            did = true;
            if socket_live(m, s).is_none_or(|e| e & 3 != SOCK_ACCEPT) {
                break;
            }
        }
    } else if kind == SOCK_READ && readable && !listener {
        m.call_guest(callout, &[s, SOCK_READ, 0, 0, info]);
        if flags & SOCK_READ == 0 {
            socket_disable_bits(m, s, 3);
        }
        did = true;
    } else if kind == SOCK_DATA && readable && !listener {
        match crate::net::sock::try_recv(h, 65536) {
            Err(35) => {}
            got => {
                let (data, from) = match got {
                    Ok(r) => (r.data, r.from),
                    Err(_) => (Vec::new(), None),
                };
                let ended = data.is_empty() && h.stream;
                let from = from.or_else(|| crate::net::sock::addresses(h).1);
                let a = match from {
                    Some(f) => crate::foundation::data::new_data(m, &crate::net::sock::encode_addr(&f)),
                    None => NIL,
                };
                let d = crate::foundation::data::new_data(m, &data);
                m.call_guest(callout, &[s, SOCK_DATA, a, d, info]);
                objc::release(m, a);
                objc::release(m, d);
                if ended || flags & SOCK_DATA != SOCK_DATA {
                    socket_disable_bits(m, s, 3);
                }
                did = true;
            }
        }
    }
    let Some(enabled) = socket_live(m, s) else { return did };
    if enabled & SOCK_WRITE != 0 && writable && !listener {
        m.call_guest(callout, &[s, SOCK_WRITE, 0, 0, info]);
        if flags & SOCK_WRITE == 0 {
            socket_disable_bits(m, s, SOCK_WRITE);
        }
        did = true;
    }
    did
}

fn socket_send_data(m: &mut Machine) {
    let (s, address, data, timeout): (Id, Id, Id, f64) = m.args();
    let fd = sock(m, s).fd;
    if !sock(m, s).valid || data == NIL {
        m.ret_i32(-1);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    let to = if address == NIL { None } else { Some(crate::foundation::data::bytes_of(m, address)) };
    if let Some(h) = crate::net::sock::host(m, fd) {
        let dest = match &to {
            Some(b) => match crate::net::sock::decode_addr(b) {
                Some(a) => Some(host_target(&h, a)),
                None => {
                    m.ret_i32(-1);
                    return;
                }
            },
            None => None,
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f64(if timeout > 0.0 { timeout.min(3600.0) } else { 0.0 });
        let mut off = 0;
        while off < bytes.len() {
            match crate::net::sock::try_send(&h, &bytes[off..], dest) {
                Ok(n) => off += n,
                Err(35) => {
                    if std::time::Instant::now() >= deadline {
                        m.ret_i32(-2);
                        return;
                    }
                    if !crate::thread::is_main(m) {
                        m.crash("CFSocketSendData waiting for socket buffer space on a secondary thread is not implemented yet");
                    }
                    crate::foundation::runloop::wait_host_real(m, std::time::Duration::from_millis(2));
                }
                Err(_) => {
                    m.ret_i32(-1);
                    return;
                }
            }
        }
        m.ret_i32(0);
        return;
    }
    if crate::libc::loopback::is_udp4_fd(m, fd) {
        let Some(addr) = to else {
            m.ret_i32(-1);
            return;
        };
        let p = m.heap.alloc(addr.len().max(1) as u32);
        m.mem_mut().write_bytes(p, &addr);
        let r = crate::libc::loopback::sendto(m, fd, bytes, p, addr.len() as u32);
        m.heap.free(p);
        m.ret_i32(if r.is_ok() { 0 } else { -1 });
        return;
    }
    m.ret_i32(-1);
}

fn socket_events(m: &mut Machine) -> bool {
    let list = m.fw.cf3.sockets.clone();
    let mut did = false;
    for s in list {
        let Some((fd, valid, callout, enabled, info, flags, source, pending)) =
            m.objc.host_mut::<CfSocket>(s).map(|d| (d.fd, d.valid, d.callout, d.enabled, d.info, d.flags, d.source, d.connect_error.take()))
        else {
            continue;
        };
        let live = valid && source != NIL && m.objc.host::<SourceData>(source).is_some_and(|x| x.valid && !x.scheduled.is_empty());
        if !live || callout == 0 {
            if let Some(e) = pending {
                if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                    d.connect_error = Some(e);
                }
            }
            continue;
        }
        if let Some(h) = crate::net::sock::host(m, fd) {
            if host_socket_events(m, s, &h, callout, info, flags) {
                did = true;
            }
            continue;
        }
        if let Some(err) = pending {
            if enabled & SOCK_CONNECT != 0 {
                let cell = m.heap.alloc(4);
                m.mem_mut().write_u32(cell, err as u32);
                m.call_guest(callout, &[s, SOCK_CONNECT, 0, cell, info]);
                m.heap.free(cell);
                if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                    d.enabled &= !SOCK_CONNECT;
                }
                did = true;
            }
        }
        let kind = enabled & 3;
        if (kind == SOCK_READ || kind == SOCK_DATA) && crate::libc::loopback::readable(m, fd) {
            if kind == SOCK_READ {
                m.call_guest(callout, &[s, SOCK_READ, 0, 0, info]);
                if flags & SOCK_READ == 0 {
                    if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                        d.enabled &= !3;
                    }
                }
            } else if let Some(dg) = crate::libc::loopback::take(m, fd, false) {
                let mut addr = vec![0u8; 16];
                addr[0] = 16;
                addr[1] = 2;
                addr[2..4].copy_from_slice(&dg.from_port.to_be_bytes());
                addr[4..8].copy_from_slice(&[127, 0, 0, 1]);
                let a = crate::foundation::data::new_data(m, &addr);
                let d = crate::foundation::data::new_data(m, &dg.data);
                m.call_guest(callout, &[s, SOCK_DATA, a, d, info]);
                objc::release(m, a);
                objc::release(m, d);
                if flags & SOCK_DATA != SOCK_DATA {
                    if let Some(x) = m.objc.host_mut::<CfSocket>(s) {
                        x.enabled &= !3;
                    }
                }
            }
            did = true;
        }
        if enabled & SOCK_WRITE != 0 && crate::libc::loopback::is_udp4_fd(m, fd) {
            m.call_guest(callout, &[s, SOCK_WRITE, 0, 0, info]);
            if flags & SOCK_WRITE == 0 {
                if let Some(d) = m.objc.host_mut::<CfSocket>(s) {
                    d.enabled &= !SOCK_WRITE;
                }
            }
            did = true;
        }
    }
    did
}

fn socket_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let valid = m.objc.host::<CfSocket>(this).is_some_and(|d| d.valid);
    if valid {
        m.cpu.set_reg(0, this);
        socket_invalidate(m);
    }
    let source = m.objc.host::<CfSocket>(this).map(|d| d.source).unwrap_or(NIL);
    m.fw.cf3.sockets.retain(|x| *x != this);
    if source != NIL {
        objc::release(m, source);
    }
    free_object(m, this);
}

pub fn pump(m: &mut Machine) -> bool {
    let list = m.fw.cf3.sources.clone();
    let mut did = socket_events(m);
    for src in list {
        let Some((perform, info)) = m.objc.host_mut::<SourceData>(src).and_then(|s| {
            if s.signaled && s.valid {
                s.signaled = false;
                Some((s.perform, s.info))
            } else {
                None
            }
        }) else {
            continue;
        };
        if perform != 0 {
            m.call_guest(perform, &[info]);
            did = true;
        }
    }
    let streams = m.fw.cf3.streams.clone();
    for st in streams {
        if super::cfstream::is_net(m, st) {
            if super::cfstream::pump_stream(m, st) {
                did = true;
            }
            continue;
        }
        let Some((client, err, delegate)) = m.objc.host_mut::<ReadStream>(st).map(|s| (s.client, std::mem::replace(&mut s.pending_error, false), s.delegate)) else {
            continue;
        };
        if !err {
            continue;
        }
        if let Some((flags, cb, info, _)) = client {
            if flags & 8 != 0 && cb != 0 {
                m.call_guest(cb, &[st, 8, info]);
                did = true;
            }
        }
        if delegate != NIL && objc::responds_to(m, delegate, "stream:handleEvent:") {
            msg(m, delegate, "stream:handleEvent:", &[st, 8]);
            did = true;
        }
    }
    did
}

fn run_loop_run(m: &mut Machine) {
    let tid = crate::thread::current_id(m);
    m.fw.cf3.stopped_threads.remove(&tid);
    crate::foundation::runloop::run_until(m, f64::INFINITY);
}

fn run_loop_run_in_mode(m: &mut Machine) {
    let (_mode, seconds, once): (Id, f64, u32) = m.args();
    let limit = m.now_seconds() + seconds.max(0.0);
    if crate::foundation::runloop::secondary_enter(m, limit, once & 0xff != 0, crate::foundation::runloop::RUN_RESULT) {
        return;
    }
    crate::foundation::runloop::run_until(m, limit);
    m.ret_i32(3);
}

fn run_loop_stop(m: &mut Machine) {
    let (rl,): (Id,) = m.args();
    let Some(tid) = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|d| d.thread) else {
        m.crash(&format!("CFRunLoopStop on {rl:#x}, which is not a run loop"));
    };
    m.fw.cf3.stopped_threads.insert(tid);
}

fn run_loop_wake_up(m: &mut Machine) {
    let (_rl,): (Id,) = m.args();
}

fn run_loop_perform_block(m: &mut Machine) {
    let (rl, _mode, block): (Id, Id, GuestPtr) = m.args();
    if rl == NIL || block == 0 {
        return;
    }
    let tid = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|r| r.thread);
    match tid {
        Some(0) => {
            let b = crate::libc::blocks::copy_block(m, block);
            crate::libc::dispatch::push_main(m, crate::foundation::runloop::MainWork::Block(b));
        }
        Some(t) => m.crash(&format!("CFRunLoopPerformBlock on the run loop of secondary thread {t} is not implemented")),
        None => m.crash(&format!("CFRunLoopPerformBlock: {rl:#x} is not a run loop")),
    }
}

fn http_message(m: &mut Machine, this: Id) -> &mut HttpMessage {
    if m.objc.host::<HttpMessage>(this).is_none() {
        m.crash(&format!("{this:#x} is not a CFHTTPMessage"));
    }
    m.objc.host_mut::<HttpMessage>(this).expect("http message")
}

fn message_create_request(m: &mut Machine) {
    let (_alloc, method, url, version): (GuestPtr, Id, Id, Id) = m.args();
    let method = to_rust(m, method);
    let version = if version == NIL { "HTTP/1.1".to_string() } else { to_rust(m, version) };
    let url = objc::retain(m, url);
    let cls = objc::class_named(m, "__CFHTTPMessage");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HttpMessage { method, url, version, request: true, ..Default::default() });
    m.ret_u32(o);
}

fn message_create_empty(m: &mut Machine) {
    let (_alloc, request): (GuestPtr, u8) = m.args();
    let cls = objc::class_named(m, "__CFHTTPMessage");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HttpMessage { request: request != 0, parse: Some(HttpParse::default()), ..Default::default() });
    m.ret_u32(o);
}

fn message_create_response(m: &mut Machine) {
    let (_alloc, status, description, version): (GuestPtr, i32, Id, Id) = m.args();
    let reason = if description == NIL { None } else { Some(to_rust(m, description)) };
    let version = if version == NIL { "HTTP/1.1".to_string() } else { to_rust(m, version) };
    let cls = objc::class_named(m, "__CFHTTPMessage");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HttpMessage { version, status, reason, ..Default::default() });
    m.ret_u32(o);
}

fn valid_http_version(v: &str) -> bool {
    v.strip_prefix("HTTP/")
        .and_then(|n| n.split_once('.'))
        .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()))
}

fn apply_start_line(h: &mut HttpMessage, line: &str) -> Option<()> {
    if h.request {
        let mut parts = line.split(' ');
        let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || method.is_empty() || target.is_empty() || !method.bytes().all(|c| c.is_ascii_graphic()) || !valid_http_version(version) {
            return None;
        }
        h.method = method.to_string();
        h.target = Some(target.to_string());
        h.version = version.to_string();
    } else {
        let mut parts = line.splitn(3, ' ');
        let (version, code) = (parts.next()?, parts.next()?);
        if !valid_http_version(version) || code.len() != 3 || !code.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        h.version = version.to_string();
        h.status = code.parse().ok()?;
        h.reason = Some(parts.next().unwrap_or("").to_string());
    }
    Some(())
}

fn apply_header_line(h: &mut HttpMessage, line: &str) -> Option<()> {
    if line.starts_with([' ', '\t']) {
        let (_, v) = h.headers.last_mut()?;
        let more = line.trim_matches([' ', '\t']);
        if !v.is_empty() && !more.is_empty() {
            v.push(' ');
        }
        v.push_str(more);
        return Some(());
    }
    let (k, v) = line.split_once(':')?;
    if k.is_empty() || k.contains([' ', '\t']) {
        return None;
    }
    let v = v.trim_matches([' ', '\t']);
    match h.headers.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(k)) {
        Some((_, old)) => {
            old.push_str(", ");
            old.push_str(v);
        }
        None => h.headers.push((k.to_string(), v.to_string())),
    }
    Some(())
}

fn feed_head(h: &mut HttpMessage, p: &mut HttpParse, chunk: &[u8]) -> Option<usize> {
    let base = p.pending.len();
    p.pending.extend_from_slice(chunk);
    let mut start = 0;
    while let Some(nl) = p.pending[start..].iter().position(|&b| b == b'\n') {
        let raw = &p.pending[start..start + nl];
        let line: String = raw.strip_suffix(b"\r").unwrap_or(raw).iter().map(|&b| b as char).collect();
        start += nl + 1;
        if !p.start_line {
            if !line.is_empty() {
                apply_start_line(h, &line)?;
                p.start_line = true;
            }
        } else if line.is_empty() {
            p.complete = true;
            p.pending.clear();
            return Some(start - base);
        } else {
            apply_header_line(h, &line)?;
        }
    }
    p.pending.drain(..start);
    Some(chunk.len())
}

fn parsed_request_url(m: &mut Machine, msg_id: Id) {
    let (target, host) = {
        let h = http_message(m, msg_id);
        (h.target.clone().unwrap_or_default(), h.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("Host")).map(|(_, v)| v.clone()))
    };
    let text = match host {
        Some(host) if !target.contains("://") => format!("http://{host}{target}"),
        _ => target,
    };
    let s = crate::foundation::string::new_autoreleased(m, &text);
    let url = msg_class(m, "NSURL", "URLWithString:", &[s]);
    let url = objc::retain(m, url);
    let old = std::mem::replace(&mut http_message(m, msg_id).url, url);
    objc::release(m, old);
}

fn message_append_bytes(m: &mut Machine) {
    let (msg_id, ptr, len): (Id, GuestPtr, i32) = m.args();
    let Some(mut parse) = http_message(m, msg_id).parse.take() else {
        m.ret_bool(false);
        return;
    };
    let len = len.max(0) as u32;
    let chunk = m.mem().bytes(ptr, len).to_vec();
    let was_complete = parse.complete;
    let offset = if was_complete { Some(0) } else { feed_head(http_message(m, msg_id), &mut parse, &chunk) };
    let complete = parse.complete;
    http_message(m, msg_id).parse = Some(parse);
    let Some(offset) = offset else {
        m.ret_bool(false);
        return;
    };
    if complete && !was_complete && http_message(m, msg_id).request {
        parsed_request_url(m, msg_id);
    }
    if complete && (offset as u32) < len {
        let n = len - offset as u32;
        let body = http_message(m, msg_id).body;
        if body != NIL && objc::is_kind_of(m, body, "NSMutableData") {
            msg(m, body, "appendBytes:length:", &[ptr + offset as u32, n]);
        } else {
            let mut bytes = crate::foundation::data::bytes_of(m, body);
            bytes.extend_from_slice(&chunk[offset..]);
            let cls = objc::class_named(m, "NSMutableData");
            let fresh = crate::foundation::data::new_data_of_class(m, cls, &bytes);
            http_message(m, msg_id).body = fresh;
            objc::release(m, body);
        }
    }
    m.ret_bool(true);
}

fn message_copy_body(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let body = http_message(m, msg_id).body;
    let r = if body == NIL { NIL } else { msg(m, body, "copy", &[]) };
    m.ret_u32(r);
}

fn status_line(h: &HttpMessage) -> String {
    let canonical = u16::try_from(h.status).ok().and_then(|c| ureq::http::StatusCode::from_u16(c).ok()).and_then(|c| c.canonical_reason());
    match h.reason.as_deref().or(canonical) {
        Some(r) if !r.is_empty() => format!("{} {} {r}", h.version, h.status),
        _ => format!("{} {}", h.version, h.status),
    }
}

fn message_copy_method(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let v = http_message(m, msg_id).method.clone();
    let r = new_string(m, &v);
    m.ret_u32(r);
}

fn message_copy_url(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let u = http_message(m, msg_id).url;
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn message_set_header(m: &mut Machine) {
    let (msg_id, field, value): (Id, Id, Id) = m.args();
    let f = to_rust(m, field);
    let v = if value == NIL { None } else { Some(to_rust(m, value)) };
    let h = &mut http_message(m, msg_id).headers;
    h.retain(|(k, _)| !k.eq_ignore_ascii_case(&f));
    if let Some(v) = v {
        h.push((f, v));
    }
}

fn message_set_body(m: &mut Machine) {
    let (msg_id, body): (Id, Id) = m.args();
    let body = objc::retain(m, body);
    let old = std::mem::replace(&mut http_message(m, msg_id).body, body);
    objc::release(m, old);
}

fn message_copy_headers(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let headers = http_message(m, msg_id).headers.clone();
    let pairs: Vec<(Id, Id)> = headers.iter().map(|(k, v)| (crate::foundation::string::new_autoreleased(m, k), crate::foundation::string::new_autoreleased(m, v))).collect();
    let r = crate::foundation::dictionary::new_dict(m, &pairs);
    m.ret_u32(r);
}

fn message_status(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let r = http_message(m, msg_id).status;
    m.ret_i32(r);
}

fn message_status_line(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let h = http_message(m, msg_id);
    let line = if h.request { None } else { Some(status_line(h)) };
    let r = match line {
        Some(line) => new_string(m, &line),
        None => NIL,
    };
    m.ret_u32(r);
}

fn message_is_header_complete(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let r = http_message(m, msg_id).parse.as_ref().is_none_or(|p| p.complete);
    m.ret_u32(r as u32);
}

fn message_copy_version(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let v = http_message(m, msg_id).version.clone();
    let r = new_string(m, &v);
    m.ret_u32(r);
}

fn message_apply_credentials(m: &mut Machine) {
    let (msg_id, auth, dict, _err): (Id, Id, Id, GuestPtr) = m.args();
    let scheme = m.objc.host::<HttpAuth>(auth).map(|a| a.scheme.clone()).unwrap_or_default();
    if !scheme.eq_ignore_ascii_case("Basic") {
        m.crash(&format!("CFHTTPMessageApplyCredentialDictionary: the {scheme} scheme is not implemented yet"));
    }
    let user = crate::foundation::dictionary::get_str(m, dict, "kCFHTTPAuthenticationUsername");
    let pass = crate::foundation::dictionary::get_str(m, dict, "kCFHTTPAuthenticationPassword");
    let user = if user == NIL { String::new() } else { to_rust(m, user) };
    let pass = if pass == NIL { String::new() } else { to_rust(m, pass) };
    let token = base64(format!("{user}:{pass}").as_bytes());
    let h = &mut http_message(m, msg_id).headers;
    h.retain(|(k, _)| !k.eq_ignore_ascii_case("Authorization"));
    h.push(("Authorization".into(), format!("Basic {token}")));
    m.ret_u32(1);
}

fn message_copy_header_value(m: &mut Machine) {
    let (msg_id, field): (Id, Id) = m.args();
    let f = to_rust(m, field);
    let v = http_message(m, msg_id).headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(&f)).map(|(_, v)| v.clone());
    let r = match v {
        Some(v) => new_string(m, &v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn message_copy_serialized(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let (request, method, url, version, line, target, headers, body) = {
        let h = http_message(m, msg_id);
        (h.request, h.method.clone(), h.url, h.version.clone(), status_line(h), h.target.clone(), h.headers.clone(), h.body)
    };
    let mut out = String::new();
    let mut headers = headers;
    if let (true, Some(target)) = (request, target) {
        out.push_str(&format!("{method} {target} {version}\r\n"));
    } else if request {
        let path = msg(m, url, "path", &[]);
        let mut target = if path == NIL { String::new() } else { to_rust(m, path) };
        if target.is_empty() {
            target.push('/');
        }
        let query = msg(m, url, "query", &[]);
        if query != NIL {
            target.push('?');
            target.push_str(&to_rust(m, query));
        }
        out.push_str(&format!("{method} {target} {version}\r\n"));
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Host")) {
            let host = msg(m, url, "host", &[]);
            if host != NIL {
                let mut hv = to_rust(m, host);
                let port = msg(m, url, "port", &[]);
                if port != NIL {
                    let p = msg(m, port, "intValue", &[]);
                    hv.push_str(&format!(":{p}"));
                }
                headers.insert(0, ("Host".into(), hv));
            }
        }
    } else {
        out.push_str(&format!("{line}\r\n"));
    }
    for (k, v) in &headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    if body != NIL {
        bytes.extend(crate::foundation::data::bytes_of(m, body));
    }
    let r = crate::foundation::data::new_data(m, &bytes);
    m.ret_u32(r);
}

fn message_add_authentication(m: &mut Machine) {
    let (msg_id, failure, user, pass, scheme, proxy): (Id, Id, Id, Id, Id, u8) = m.args();
    let scheme = if scheme != NIL {
        to_rust(m, scheme)
    } else if failure != NIL {
        let challenge = http_message(m, failure)
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(if proxy != 0 { "Proxy-Authenticate" } else { "WWW-Authenticate" }))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        challenge.split_whitespace().next().unwrap_or("").to_string()
    } else {
        String::new()
    };
    let scheme = if scheme.starts_with("kCFHTTPAuthenticationScheme") { scheme["kCFHTTPAuthenticationScheme".len()..].to_string() } else { scheme };
    if !scheme.eq_ignore_ascii_case("Basic") {
        m.crash(&format!("CFHTTPMessageAddAuthentication with the \"{scheme}\" scheme is not implemented (only Basic)"));
    }
    let user = if user == NIL { String::new() } else { to_rust(m, user) };
    let pass = if pass == NIL { String::new() } else { to_rust(m, pass) };
    let token = base64(format!("{user}:{pass}").as_bytes());
    let field = if proxy != 0 { "Proxy-Authorization" } else { "Authorization" };
    let h = &mut http_message(m, msg_id).headers;
    h.retain(|(k, _)| !k.eq_ignore_ascii_case(field));
    h.push((field.into(), format!("Basic {token}")));
    m.ret_bool(true);
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn message_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((u, b)) = m.objc.host::<HttpMessage>(this).map(|h| (h.url, h.body)) {
        crate::foundation::util::release_all(m, &[u, b]);
    }
    free_object(m, this);
}

fn auth_create(m: &mut Machine) {
    let (_alloc, response): (GuestPtr, Id) = m.args();
    let header = m
        .objc
        .host::<HttpMessage>(response)
        .and_then(|h| h.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("WWW-Authenticate") || k.eq_ignore_ascii_case("Proxy-Authenticate")).map(|(_, v)| v.clone()))
        .unwrap_or_default();
    let scheme = header.split_whitespace().next().unwrap_or("").to_string();
    let realm = header.split("realm=").nth(1).map(|r| r.trim_matches(|c| c == '"' || c == ' ').split('"').next().unwrap_or("").to_string());
    let cls = objc::class_named(m, "__CFHTTPAuthentication");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HttpAuth { scheme, realm });
    m.ret_u32(o);
}

fn auth_is_valid(m: &mut Machine) {
    let (a, err): (Id, GuestPtr) = m.args();
    let ok = m.objc.host::<HttpAuth>(a).is_some_and(|x| !x.scheme.is_empty());
    if !ok && err != 0 {
        m.mem_mut().write_u32(err, 4);
        m.mem_mut().write_u32(err + 4, (-1000i32) as u32);
    }
    m.ret_u32(ok as u32);
}

fn auth_requires_user(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let r = m.objc.host::<HttpAuth>(a).is_some_and(|x| x.scheme.eq_ignore_ascii_case("Basic") || x.scheme.eq_ignore_ascii_case("Digest") || x.scheme.eq_ignore_ascii_case("NTLM"));
    m.ret_u32(r as u32);
}

fn auth_requires_domain(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let r = m.objc.host::<HttpAuth>(a).is_some_and(|x| x.scheme.eq_ignore_ascii_case("NTLM"));
    m.ret_u32(r as u32);
}

fn auth_copy_method(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let s = m.objc.host::<HttpAuth>(a).map(|x| x.scheme.clone()).unwrap_or_default();
    let r = new_string(m, &s);
    m.ret_u32(r);
}

fn auth_copy_realm(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let r = match m.objc.host::<HttpAuth>(a).and_then(|x| x.realm.clone()) {
        Some(s) => new_string(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn stream(m: &mut Machine, s: Id) -> Option<&mut ReadStream> {
    m.objc.host_mut::<ReadStream>(s)
}

pub fn new_response_message(m: &mut Machine, head: &crate::net::http::Head) -> Id {
    let text = crate::foundation::string::new_autoreleased(m, &head.url);
    let url = msg_class(m, "NSURL", "URLWithString:", &[text]);
    let url = objc::retain(m, url);
    let cls = objc::class_named(m, "__CFHTTPMessage");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HttpMessage { url, version: "HTTP/1.1".into(), headers: head.headers.clone(), status: head.status as i32, ..Default::default() });
    o
}

pub fn request_parts(m: &Machine, message: Id) -> Option<(String, Id, Vec<(String, String)>, Id)> {
    m.objc.host::<HttpMessage>(message).filter(|h| h.request).map(|h| (h.method.clone(), h.url, h.headers.clone(), h.body))
}

fn http_stream_new(m: &mut Machine, request: Id, body: Id) -> Id {
    let request = objc::retain(m, request);
    let net = if crate::net::enabled(m) {
        let body = objc::retain(m, body);
        Some(super::cfstream::http_stream(body))
    } else {
        None
    };
    let cls = objc::class_named(m, "__CFHTTPReadStream");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ReadStream::new(request, net));
    o
}

fn stream_create(m: &mut Machine) {
    let (_alloc, request): (GuestPtr, Id) = m.args();
    let o = http_stream_new(m, request, NIL);
    m.ret_u32(o);
}

fn stream_create_streamed(m: &mut Machine) {
    let (_alloc, request, body): (GuestPtr, Id, Id) = m.args();
    let o = http_stream_new(m, request, body);
    m.ret_u32(o);
}

fn new_socket_stream(m: &mut Machine, class: &str, net: Option<super::cfstream::NetStream>) -> Id {
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ReadStream::new(NIL, net));
    o
}

fn socket_pair(m: &mut Machine, read: GuestPtr, write: GuestPtr, target: Option<(crate::net::link::Target, Option<(i32, crate::net::sock::HostSock)>)>) -> (Id, Id) {
    let (link, fd) = match target {
        Some((t, fd)) => (Some(crate::net::link::Link::new(t)), fd),
        None => (None, None),
    };
    let mut out = (NIL, NIL);
    if read != 0 {
        let net = link.clone().map(|l| super::cfstream::socket_stream(l, false, fd.clone()));
        out.0 = new_socket_stream(m, "__CFSocketReadStream", net);
        m.mem_mut().write_u32(read, out.0);
    }
    if write != 0 {
        let net = link.map(|l| super::cfstream::socket_stream(l, true, fd));
        out.1 = new_socket_stream(m, "__CFSocketWriteStream", net);
        m.mem_mut().write_u32(write, out.1);
    }
    out
}

fn pair_target(m: &Machine, name: String, port: u32) -> Option<(crate::net::link::Target, Option<(i32, crate::net::sock::HostSock)>)> {
    if crate::net::enabled(m) {
        Some((crate::net::link::Target::Host(name, port as u16), None))
    } else {
        None
    }
}

fn stream_pair_to_cfhost(m: &mut Machine) {
    let (_alloc, host, port, read, write): (GuestPtr, Id, i32, GuestPtr, GuestPtr) = m.args();
    let target = if crate::net::enabled(m) {
        let Some(name) = super::cf4::host_name(m, host) else {
            m.crash(&format!("CFStreamCreatePairWithSocketToCFHost with {host:#x}, which is not a CFHost created by CFHostCreateWithName"));
        };
        pair_target(m, name, port as u32)
    } else {
        None
    };
    socket_pair(m, read, write, target);
}

fn stream_pair_to_host(m: &mut Machine) {
    let (_alloc, host, port, read, write): (GuestPtr, Id, u32, GuestPtr, GuestPtr) = m.args();
    let name = if host == NIL { String::new() } else { to_rust(m, host) };
    let target = pair_target(m, name, port);
    socket_pair(m, read, write, target);
}

fn stream_pair_with_socket(m: &mut Machine) {
    let (_alloc, fd, read, write): (GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    let target = if crate::net::enabled(m) {
        match crate::net::sock::host(m, fd) {
            Some(h) if h.stream => Some((crate::net::link::Target::Sock(h.clone()), Some((fd, h)))),
            _ => m.crash(&format!("CFStreamCreatePairWithSocket on descriptor {fd}, which is not a TCP network socket, is not implemented yet")),
        }
    } else {
        None
    };
    socket_pair(m, read, write, target);
}

pub fn ns_get_streams_to_host(m: &mut Machine) {
    let (_cls, _sel, host, port, input, output): (Id, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    let name = if host == NIL { String::new() } else { to_rust(m, host) };
    let target = pair_target(m, name, port);
    let (r, w) = socket_pair(m, input, output, target);
    objc::autorelease(m, r);
    objc::autorelease(m, w);
}

fn write_stream_can_accept(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::can_accept(m, s);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

fn write_stream_write(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (s, buf, len): (Id, GuestPtr, i32) = m.args();
    if super::cfstream::is_net(m, s) {
        match super::cfstream::write(m, s, buf, len.max(0) as u32) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    let st = stream(m, s).map(|x| x.status).unwrap_or(0);
    m.ret_i32(if st == 7 { -1 } else { 0 });
}

fn ns_stream_has_space(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if super::cfstream::is_net(m, this) {
        let r = super::cfstream::can_accept(m, this);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

fn ns_stream_write(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (this, _sel, buf, len): (Id, Sel, GuestPtr, u32) = m.args();
    if super::cfstream::is_net(m, this) {
        match super::cfstream::write(m, this, buf, len) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    bridge(m, write_stream_write, &[this, buf, len]);
}

fn ns_stream_set_delegate(m: &mut Machine) {
    let (this, _sel, delegate): (Id, Sel, Id) = m.args();
    if let Some(st) = stream(m, this) {
        st.delegate = if delegate == this { NIL } else { delegate };
    }
}

fn ns_stream_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = stream(m, this).map(|st| st.delegate).unwrap_or(NIL);
    m.ret_u32(if d == NIL { this } else { d });
}

fn stream_set_client(m: &mut Machine) {
    let (s, flags, cb, ctx): (Id, u32, GuestPtr, GuestPtr) = m.args();
    let (mut info, retain, release) = if ctx != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if cb != 0 && retain != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let mut old = None;
    let ok = match stream(m, s) {
        Some(st) => {
            old = st.client.take();
            st.client = if cb == 0 { None } else { Some((flags, cb, info, release)) };
            true
        }
        None => false,
    };
    if let Some((_, _, oi, orel)) = old {
        if orel != 0 {
            m.call_guest(orel, &[oi]);
        }
    }
    m.ret_u32(ok as u32);
}

fn stream_schedule(m: &mut Machine) {
    let (s, rl, _mode): (Id, Id, Id) = m.args();
    let tid = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|d| d.thread).unwrap_or_else(|| crate::thread::current_id(m));
    if let Some(st) = stream(m, s) {
        st.scheduled = true;
        st.tid = tid;
    }
    if !m.fw.cf3.streams.contains(&s) {
        let o = objc::retain(m, s);
        m.fw.cf3.streams.push(o);
    }
}

fn stream_unschedule(m: &mut Machine) {
    let (s, _rl, _mode): (Id, Id, Id) = m.args();
    if let Some(st) = stream(m, s) {
        st.scheduled = false;
    }
    if m.fw.cf3.streams.contains(&s) {
        m.fw.cf3.streams.retain(|x| *x != s);
        objc::release(m, s);
    }
}

fn offline_error(m: &mut Machine) -> Id {
    crate::foundation::error::new_error(m, "kCFErrorDomainCFNetwork", 2, "The operation couldn’t be completed. (kCFErrorDomainCFNetwork error 2.)")
}

fn stream_open(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::open(m, s);
        m.ret_bool(r);
        return;
    }
    let e = offline_error(m);
    let e = objc::retain(m, e);
    let ok = match stream(m, s) {
        Some(st) => {
            st.status = 7;
            let old = std::mem::replace(&mut st.error, e);
            st.pending_error = true;
            Some(old)
        }
        None => None,
    };
    match ok {
        Some(old) => {
            objc::release(m, old);
            m.ret_u32(1);
        }
        None => {
            objc::release(m, e);
            m.ret_u32(0);
        }
    }
}

fn stream_close(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::close(m, s);
        return;
    }
    if let Some(st) = stream(m, s) {
        st.status = 6;
        st.pending_error = false;
    }
}

fn bridge(m: &mut Machine, f: fn(&mut Machine), args: &[u32]) {
    for (i, a) in args.iter().enumerate() {
        m.cpu.set_reg(i, *a);
    }
    f(m);
}

fn ns_stream_schedule(m: &mut Machine) {
    let (this, _sel, rl, mode): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_schedule, &[this, rl, mode]);
}

fn ns_stream_unschedule(m: &mut Machine) {
    let (this, _sel, rl, mode): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_unschedule, &[this, rl, mode]);
}

fn ns_stream_open(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_open, &[this]);
}

fn ns_stream_close(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_close, &[this]);
}

fn ns_stream_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_status, &[this]);
}

fn ns_stream_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if super::cfstream::is_net(m, this) {
        super::cfstream::refresh(m, this);
    }
    let e = stream(m, this).map(|st| st.error).unwrap_or(NIL);
    m.ret_u32(e);
}

fn ns_stream_has_bytes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_has_bytes, &[this]);
}

fn ns_stream_read(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (this, _sel, buf, len): (Id, Sel, GuestPtr, u32) = m.args();
    if super::cfstream::is_net(m, this) {
        match super::cfstream::read(m, this, buf, len) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    bridge(m, stream_read, &[this, buf, len]);
}

fn ns_stream_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    bridge(m, stream_copy_property, &[this, key]);
    let r = m.cpu.reg(0);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn ns_stream_set_property(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_set_property, &[this, key, value]);
}

fn stream_status(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
    }
    let r = stream(m, s).map(|st| st.status).unwrap_or(0);
    m.ret_u32(r);
}

fn stream_copy_error(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
    }
    let e = stream(m, s).map(|st| st.error).unwrap_or(NIL);
    let r = objc::retain(m, e);
    m.ret_u32(r);
}

fn stream_get_error(m: &mut Machine) {
    let (dest, s): (GuestPtr, Id) = m.args();
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
        let (domain, code) = super::cfstream::stream_error(m, s);
        m.mem_mut().write_u32(dest, domain as u32);
        m.mem_mut().write_u32(dest + 4, code as u32);
        return;
    }
    let has = stream(m, s).is_some_and(|st| st.error != NIL);
    m.mem_mut().write_u32(dest, if has { 4 } else { 0 });
    m.mem_mut().write_u32(dest + 4, if has { 2 } else { 0 });
}

fn stream_has_bytes(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::has_bytes(m, s);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

fn stream_read(m: &mut Machine) {
    let saved = crate::net::save_args(m);
    let (s, buf, len): (Id, GuestPtr, i32) = m.args();
    if super::cfstream::is_net(m, s) {
        match super::cfstream::read(m, s, buf, len.max(0) as u32) {
            Some(n) => m.ret_i32(n),
            None => crate::net::restore_args(m, &saved),
        }
        return;
    }
    let st = stream(m, s).map(|x| x.status).unwrap_or(0);
    m.ret_i32(if st == 7 { -1 } else { 0 });
}

fn stream_set_property(m: &mut Machine) {
    let (s, k, v): (Id, Id, Id) = m.args();
    let k = objc::retain(m, k);
    let v = objc::retain(m, v);
    let ok = match stream(m, s) {
        Some(st) => {
            st.props.push((k, v));
            true
        }
        None => false,
    };
    if ok && k != NIL && super::cfstream::is_net(m, s) {
        let key = to_rust(m, k);
        super::cfstream::apply_property(m, s, &key, v);
    }
    m.ret_u32(ok as u32);
}

fn stream_copy_property(m: &mut Machine) {
    let (s, k): (Id, Id) = m.args();
    let props = stream(m, s).map(|st| st.props.clone()).unwrap_or_default();
    let key = to_rust(m, k);
    if super::cfstream::is_net(m, s) {
        super::cfstream::refresh(m, s);
        if let Some(r) = super::cfstream::copy_property(m, s, &key) {
            m.ret_u32(r);
            return;
        }
    }
    for (pk, pv) in props.into_iter().rev() {
        if to_rust(m, pk) == key {
            let r = objc::retain(m, pv);
            m.ret_u32(r);
            return;
        }
    }
    m.ret_u32(NIL);
}

fn stream_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let client = m.objc.host_mut::<ReadStream>(this).and_then(|s| s.client.take());
    if let Some((_, _, info, release)) = client {
        if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    let extra = super::cfstream::dealloc(m, this);
    crate::foundation::util::release_all(m, &extra);
    if let Some(st) = m.objc.host::<ReadStream>(this) {
        let mut all = vec![st.request, st.error];
        for (k, v) in &st.props {
            all.push(*k);
            all.push(*v);
        }
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn no_proxy_list(m: &mut Machine) -> Id {
    let k = get_or_constant(m, "kCFProxyTypeKey");
    let v = get_or_constant(m, "kCFProxyTypeNone");
    let d = crate::foundation::dictionary::new_dict(m, &[(k, v)]);
    let r = crate::foundation::array::new_array(m, &[d]);
    objc::release(m, d);
    r
}

fn copy_system_proxy_settings(m: &mut Machine) {
    let k = get_or_constant(m, "HTTPEnable");
    let v = new_number(m, NumberData::Int(0));
    let k2 = get_or_constant(m, "HTTPSEnable");
    let v2 = new_number(m, NumberData::Int(0));
    let r = crate::foundation::dictionary::new_dict(m, &[(k, v), (k2, v2)]);
    crate::foundation::util::release_all(m, &[v, v2]);
    m.ret_u32(r);
}

fn copy_proxies_for_url(m: &mut Machine) {
    let (_url, _settings): (Id, Id) = m.args();
    let r = no_proxy_list(m);
    m.ret_u32(r);
}

fn copy_proxies_for_pac(m: &mut Machine) {
    let (_script, _url): (Id, Id) = m.args();
    let r = no_proxy_list(m);
    m.ret_u32(r);
}

pub fn cell(m: &mut Machine, name: &'static str, value: Id) -> GuestPtr {
    if let Some(p) = m.fw.cf3.cells.get(name) {
        return *p;
    }
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, value);
    m.fw.cf3.cells.insert(name, p);
    p
}

macro_rules! const_str {
    ($f:ident, $sym:expr, $val:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            let s = get_or_constant(m, $val);
            cell(m, $sym, s)
        }
    };
}

const_str!(k_http_v10, "kCFHTTPVersion1_0", "HTTP/1.0");
const_str!(k_http_v11, "kCFHTTPVersion1_1", "HTTP/1.1");
const_str!(k_auth_user, "kCFHTTPAuthenticationUsername", "kCFHTTPAuthenticationUsername");
const_str!(k_auth_pass, "kCFHTTPAuthenticationPassword", "kCFHTTPAuthenticationPassword");
const_str!(k_auth_domain, "kCFHTTPAuthenticationAccountDomain", "kCFHTTPAuthenticationAccountDomain");
const_str!(k_scheme_basic, "kCFHTTPAuthenticationSchemeBasic", "Basic");
const_str!(k_scheme_ntlm, "kCFHTTPAuthenticationSchemeNTLM", "NTLM");
const_str!(k_scheme_digest, "kCFHTTPAuthenticationSchemeDigest", "Digest");
const_str!(k_error_cfnetwork, "kCFErrorDomainCFNetwork", "kCFErrorDomainCFNetwork");
const_str!(k_proxy_type_key, "kCFProxyTypeKey", "kCFProxyTypeKey");
const_str!(k_proxy_host_key, "kCFProxyHostNameKey", "kCFProxyHostNameKey");
const_str!(k_proxy_port_key, "kCFProxyPortNumberKey", "kCFProxyPortNumberKey");
const_str!(k_proxy_pac_key, "kCFProxyAutoConfigurationURLKey", "kCFProxyAutoConfigurationURLKey");
const_str!(k_proxy_http, "kCFProxyTypeHTTP", "kCFProxyTypeHTTP");
const_str!(k_proxy_https, "kCFProxyTypeHTTPS", "kCFProxyTypeHTTPS");
const_str!(k_proxies_http_enable, "kCFNetworkProxiesHTTPEnable", "HTTPEnable");
const_str!(k_proxies_http_port, "kCFNetworkProxiesHTTPPort", "HTTPPort");
const_str!(k_proxies_http_proxy, "kCFNetworkProxiesHTTPProxy", "HTTPProxy");
const_str!(k_proxy_socks, "kCFProxyTypeSOCKS", "kCFProxyTypeSOCKS");
const_str!(k_proxy_none, "kCFProxyTypeNone", "kCFProxyTypeNone");
const_str!(k_proxy_pac, "kCFProxyTypeAutoConfigurationURL", "kCFProxyTypeAutoConfigurationURL");
const_str!(k_stream_persistent, "kCFStreamPropertyHTTPAttemptPersistentConnection", "kCFStreamPropertyHTTPAttemptPersistentConnection");
const_str!(k_stream_proxy, "kCFStreamPropertyHTTPProxy", "kCFStreamPropertyHTTPProxy");
const_str!(k_stream_proxy_host, "kCFStreamPropertyHTTPProxyHost", "HTTPProxy");
const_str!(k_stream_proxy_port, "kCFStreamPropertyHTTPProxyPort", "HTTPPort");
const_str!(k_stream_bytes_written, "kCFStreamPropertyHTTPRequestBytesWrittenCount", "kCFStreamPropertyHTTPRequestBytesWrittenCount");
const_str!(k_stream_response_header, "kCFStreamPropertyHTTPResponseHeader", "kCFStreamPropertyHTTPResponseHeader");
const_str!(k_stream_https_proxy_host, "kCFStreamPropertyHTTPSProxyHost", "HTTPSProxy");
const_str!(k_stream_https_proxy_port, "kCFStreamPropertyHTTPSProxyPort", "HTTPSPort");
const_str!(k_stream_socks, "kCFStreamPropertySOCKSProxy", "kCFStreamPropertySOCKSProxy");
const_str!(k_stream_socks_host, "kCFStreamPropertySOCKSProxyHost", "SOCKSProxy");
const_str!(k_stream_socks_port, "kCFStreamPropertySOCKSProxyPort", "SOCKSPort");
const_str!(k_stream_ssl, "kCFStreamPropertySSLSettings", "kCFStreamPropertySSLSettings");
const_str!(k_ssl_any_root, "kCFStreamSSLAllowsAnyRoot", "kCFStreamSSLAllowsAnyRoot");
const_str!(k_ssl_expired, "kCFStreamSSLAllowsExpiredCertificates", "kCFStreamSSLAllowsExpiredCertificates");
const_str!(k_ssl_certs, "kCFStreamSSLCertificates", "kCFStreamSSLCertificates");
const_str!(k_ssl_peer, "kCFStreamSSLPeerName", "kCFStreamSSLPeerName");
const_str!(k_ssl_validates, "kCFStreamSSLValidatesCertificateChain", "kCFStreamSSLValidatesCertificateChain");
const_str!(k_stream_security_level, "kCFStreamPropertySocketSecurityLevel", "kCFStreamPropertySocketSecurityLevel");
const_str!(k_level_none, "kCFStreamSocketSecurityLevelNone", "kCFStreamSocketSecurityLevelNone");
const_str!(k_level_ssl2, "kCFStreamSocketSecurityLevelSSLv2", "kCFStreamSocketSecurityLevelSSLv2");
const_str!(k_level_ssl3, "kCFStreamSocketSecurityLevelSSLv3", "kCFStreamSocketSecurityLevelSSLv3");
const_str!(k_level_tls1, "kCFStreamSocketSecurityLevelTLSv1", "kCFStreamSocketSecurityLevelTLSv1");
const_str!(ns_security_level_key, "NSStreamSocketSecurityLevelKey", "kCFStreamPropertySocketSecurityLevel");
const_str!(ns_level_none, "NSStreamSocketSecurityLevelNone", "kCFStreamSocketSecurityLevelNone");
const_str!(ns_level_ssl2, "NSStreamSocketSecurityLevelSSLv2", "kCFStreamSocketSecurityLevelSSLv2");
const_str!(ns_level_ssl3, "NSStreamSocketSecurityLevelSSLv3", "kCFStreamSocketSecurityLevelSSLv3");
const_str!(ns_level_tls1, "NSStreamSocketSecurityLevelTLSv1", "kCFStreamSocketSecurityLevelTLSv1");
const_str!(ns_level_negotiated, "NSStreamSocketSecurityLevelNegotiatedSSL", "kCFStreamSocketSecurityLevelNegotiatedSSL");
const_str!(k_stream_final_url, "kCFStreamPropertyHTTPFinalURL", "kCFStreamPropertyHTTPFinalURL");
const_str!(k_stream_data_written, "kCFStreamPropertyDataWritten", "kCFStreamPropertyDataWritten");
const_str!(ns_stream_data_written, "NSStreamDataWrittenToMemoryStreamKey", "kCFStreamPropertyDataWritten");
const_str!(k_stream_file_offset, "kCFStreamPropertyFileCurrentOffset", "kCFStreamPropertyFileCurrentOffset");
const_str!(ns_stream_file_offset, "NSStreamFileCurrentOffsetKey", "kCFStreamPropertyFileCurrentOffset");

fn k_stream_error_http(m: &mut Machine) -> GuestPtr {
    cell(m, "kCFStreamErrorDomainHTTP", 4)
}

pub fn bool_obj(m: &mut Machine, v: bool) -> Id {
    let key = if v { "kCFBooleanTrueObj" } else { "kCFBooleanFalseObj" };
    if let Some(p) = m.fw.cf3.cells.get(key) {
        return m.mem().read_u32(*p);
    }
    let o = new_number(m, NumberData::Bool(v));
    m.objc.refcounts.remove(&o);
    cell(m, key, o);
    o
}

fn k_true(m: &mut Machine) -> GuestPtr {
    let o = bool_obj(m, true);
    cell(m, "kCFBooleanTrue", o)
}

fn k_false(m: &mut Machine) -> GuestPtr {
    let o = bool_obj(m, false);
    cell(m, "kCFBooleanFalse", o)
}

fn k_null(m: &mut Machine) -> GuestPtr {
    let n = msg_class(m, "NSNull", "null", &[]);
    cell(m, "kCFNull", n)
}

fn number_const(m: &mut Machine, name: &'static str, v: f64) -> GuestPtr {
    if let Some(p) = m.fw.cf3.cells.get(name) {
        return *p;
    }
    let o = new_number(m, NumberData::Double(v));
    m.objc.refcounts.remove(&o);
    cell(m, name, o)
}

fn k_nan(m: &mut Machine) -> GuestPtr {
    number_const(m, "kCFNumberNaN", f64::NAN)
}

fn k_pos_inf(m: &mut Machine) -> GuestPtr {
    number_const(m, "kCFNumberPositiveInfinity", f64::INFINITY)
}

fn k_neg_inf(m: &mut Machine) -> GuestPtr {
    number_const(m, "kCFNumberNegativeInfinity", f64::NEG_INFINITY)
}

fn k_cf_version(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_f64(p, 690.1);
    p
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFHTTPMessageCopyHeaderFieldValue", message_copy_header_value),
    ("_CFHTTPMessageCopySerializedMessage", message_copy_serialized),
    ("_CFHTTPMessageAddAuthentication", message_add_authentication),
    ("_CFArrayCreate", array_create),
    ("_CFArrayCreateMutable", array_create_mutable),
    ("_CFArrayCreateMutableCopy", array_create_mutable_copy),
    ("_CFArrayAppendValue", array_append),
    ("_CFArrayRemoveAllValues", array_remove_all),
    ("_CFArrayRemoveValueAtIndex", array_remove_at),
    ("_CFArrayInsertValueAtIndex", array_insert_at),
    ("_CFArraySetValueAtIndex", array_set_at),
    ("_CFBitVectorCreate", bit_vector_create),
    ("_CFBitVectorCreateMutableCopy", bit_vector_create_mutable_copy),
    ("_CFBitVectorGetBitAtIndex", bit_vector_get),
    ("_CFBitVectorSetBitAtIndex", bit_vector_set),
    ("_CFBitVectorGetCount", bit_vector_count),
    ("_CFBitVectorSetCount", bit_vector_set_count),
    ("_CFBundleGetIdentifier", bundle_identifier),
    ("_CFBundleCopyResourceURL", bundle_copy_resource_url),
    ("_CFURLGetFileSystemRepresentation", url_get_file_system_representation),
    ("_CFURLCopyFileSystemPath", url_copy_file_system_path),
    ("_CFURLCreateCopyDeletingLastPathComponent", url_copy_deleting_last),
    ("_CFURLCreateCopyAppendingPathComponent", url_copy_appending),
    ("_CFURLCopyLastPathComponent", url_copy_last_component),
    ("_CFURLCopyPathExtension", url_copy_extension),
    ("_CFURLCreateWithFileSystemPath", url_create_with_fs_path),
    ("_CFURLCreateFromFileSystemRepresentation", url_create_from_fs_rep),
    ("_CFBundleCopyBundleURL", bundle_copy_bundle_url),
    ("_CFBundleCopyResourcesDirectoryURL", bundle_copy_resources_url),
    ("_CFBundleCopyExecutableURL", bundle_copy_executable_url),
    ("_CFBundleGetInfoDictionary", bundle_info),
    ("_CFBundleGetVersionNumber", bundle_version_number),
    ("_CFDataCreate", data_create),
    ("_CFDataGetBytePtr", data_get_byte_ptr),
    ("_CFDataGetLength", data_get_length),
    ("_CFDataGetBytes", data_get_bytes),
    ("_CFNumberGetType", number_get_type),
    ("_CFNumberIsFloatType", number_is_float_type),
    ("_CFMakeCollectable", make_collectable),
    ("_CFStringConvertEncodingToNSStringEncoding", cf_to_ns),
    ("_CFStringConvertNSStringEncodingToEncoding", ns_to_cf),
    ("_CFStringConvertEncodingToIANACharSetName", cf_to_iana),
    ("_CFStringConvertIANACharSetNameToEncoding", iana_to_cf),
    ("_CFStringCreateWithCharacters", string_with_characters),
    ("_CFURLCreateStringByReplacingPercentEscapesUsingEncoding", replace_percent_escapes),
    ("_CFURLCreateStringByReplacingPercentEscapes", replace_percent_escapes),
    ("_CFRunLoopSourceCreate", source_create),
    ("_CFRunLoopAddSource", source_add),
    ("_CFRunLoopRemoveSource", source_remove),
    ("_CFRunLoopSourceSignal", source_signal),
    ("_CFRunLoopSourceInvalidate", source_invalidate),
    ("_CFRunLoopSourceIsValid", source_is_valid),
    ("_CFRunLoopRun", run_loop_run),
    ("_CFRunLoopRunInMode", run_loop_run_in_mode),
    ("_CFRunLoopStop", run_loop_stop),
    ("_CFRunLoopWakeUp", run_loop_wake_up),
    ("_CFRunLoopPerformBlock", run_loop_perform_block),
    ("_CFHTTPMessageCreateRequest", message_create_request),
    ("_CFHTTPMessageCreateEmpty", message_create_empty),
    ("_CFHTTPMessageCreateResponse", message_create_response),
    ("_CFHTTPMessageAppendBytes", message_append_bytes),
    ("_CFHTTPMessageCopyBody", message_copy_body),
    ("_CFHTTPMessageSetHeaderFieldValue", message_set_header),
    ("_CFHTTPMessageCopyRequestMethod", message_copy_method),
    ("_CFHTTPMessageCopyRequestURL", message_copy_url),
    ("_CFHTTPMessageSetBody", message_set_body),
    ("_CFHTTPMessageCopyAllHeaderFields", message_copy_headers),
    ("_CFHTTPMessageGetResponseStatusCode", message_status),
    ("_CFHTTPMessageCopyResponseStatusLine", message_status_line),
    ("_CFHTTPMessageIsHeaderComplete", message_is_header_complete),
    ("_CFHTTPMessageCopyVersion", message_copy_version),
    ("_CFHTTPMessageApplyCredentialDictionary", message_apply_credentials),
    ("_CFHTTPAuthenticationCreateFromResponse", auth_create),
    ("_CFHTTPAuthenticationIsValid", auth_is_valid),
    ("_CFHTTPAuthenticationRequiresUserNameAndPassword", auth_requires_user),
    ("_CFHTTPAuthenticationRequiresAccountDomain", auth_requires_domain),
    ("_CFHTTPAuthenticationCopyMethod", auth_copy_method),
    ("_CFHTTPAuthenticationCopyRealm", auth_copy_realm),
    ("_CFReadStreamCreateForHTTPRequest", stream_create),
    ("_CFReadStreamCreateForStreamedHTTPRequest", stream_create_streamed),
    ("_CFReadStreamSetClient", stream_set_client),
    ("_CFReadStreamScheduleWithRunLoop", stream_schedule),
    ("_CFReadStreamUnscheduleFromRunLoop", stream_unschedule),
    ("_CFReadStreamOpen", stream_open),
    ("_CFReadStreamClose", stream_close),
    ("_CFReadStreamGetStatus", stream_status),
    ("_CFReadStreamCopyError", stream_copy_error),
    ("_CFReadStreamGetError", stream_get_error),
    ("_CFReadStreamHasBytesAvailable", stream_has_bytes),
    ("_CFReadStreamRead", stream_read),
    ("_CFReadStreamSetProperty", stream_set_property),
    ("_CFReadStreamCopyProperty", stream_copy_property),
    ("_CFStreamCreatePairWithSocketToCFHost", stream_pair_to_cfhost),
    ("_CFSocketCreate", socket_create),
    ("_CFSocketCreateWithNative", socket_create_with_native),
    ("_CFSocketGetNative", socket_get_native),
    ("_CFSocketIsValid", socket_is_valid),
    ("_CFSocketSetSocketFlags", socket_set_flags),
    ("_CFSocketGetSocketFlags", socket_get_flags),
    ("_CFSocketEnableCallBacks", socket_enable),
    ("_CFSocketDisableCallBacks", socket_disable),
    ("_CFSocketInvalidate", socket_invalidate),
    ("_CFSocketSetAddress", socket_set_address),
    ("_CFSocketCopyAddress", socket_copy_address),
    ("_CFSocketCopyPeerAddress", socket_copy_peer_address),
    ("_CFSocketConnectToAddress", socket_connect),
    ("_CFSocketCreateRunLoopSource", socket_create_source),
    ("_CFSocketSendData", socket_send_data),
    ("_CFStreamCreatePairWithSocketToHost", stream_pair_to_host),
    ("_CFStreamCreatePairWithSocket", stream_pair_with_socket),
    ("_CFWriteStreamSetClient", stream_set_client),
    ("_CFWriteStreamScheduleWithRunLoop", stream_schedule),
    ("_CFWriteStreamUnscheduleFromRunLoop", stream_unschedule),
    ("_CFWriteStreamOpen", stream_open),
    ("_CFWriteStreamClose", stream_close),
    ("_CFWriteStreamGetStatus", stream_status),
    ("_CFWriteStreamCopyError", stream_copy_error),
    ("_CFWriteStreamGetError", stream_get_error),
    ("_CFWriteStreamCanAcceptBytes", write_stream_can_accept),
    ("_CFWriteStreamWrite", write_stream_write),
    ("_CFWriteStreamSetProperty", stream_set_property),
    ("_CFWriteStreamCopyProperty", stream_copy_property),
    ("_CFNetworkCopySystemProxySettings", copy_system_proxy_settings),
    ("_CFNetworkCopyProxiesForURL", copy_proxies_for_url),
    ("_CFNetworkCopyProxiesForAutoConfigurationScript", copy_proxies_for_pac),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFTypeArrayCallBacks", type_array_callbacks),
    ("_kCFBooleanTrue", k_true),
    ("_kCFBooleanFalse", k_false),
    ("_kCFNull", k_null),
    ("_kCFNumberNaN", k_nan),
    ("_kCFNumberPositiveInfinity", k_pos_inf),
    ("_kCFNumberNegativeInfinity", k_neg_inf),
    ("_kCFCoreFoundationVersionNumber", k_cf_version),
    ("_kCFHTTPVersion1_0", k_http_v10),
    ("_kCFHTTPVersion1_1", k_http_v11),
    ("_kCFHTTPAuthenticationUsername", k_auth_user),
    ("_kCFHTTPAuthenticationPassword", k_auth_pass),
    ("_kCFHTTPAuthenticationAccountDomain", k_auth_domain),
    ("_kCFHTTPAuthenticationSchemeBasic", k_scheme_basic),
    ("_kCFHTTPAuthenticationSchemeNTLM", k_scheme_ntlm),
    ("_kCFHTTPAuthenticationSchemeDigest", k_scheme_digest),
    ("_kCFErrorDomainCFNetwork", k_error_cfnetwork),
    ("_kCFStreamErrorDomainHTTP", k_stream_error_http),
    ("_kCFProxyTypeKey", k_proxy_type_key),
    ("_kCFProxyHostNameKey", k_proxy_host_key),
    ("_kCFProxyPortNumberKey", k_proxy_port_key),
    ("_kCFProxyAutoConfigurationURLKey", k_proxy_pac_key),
    ("_kCFProxyTypeHTTP", k_proxy_http),
    ("_kCFNetworkProxiesHTTPEnable", k_proxies_http_enable),
    ("_kCFNetworkProxiesHTTPPort", k_proxies_http_port),
    ("_kCFNetworkProxiesHTTPProxy", k_proxies_http_proxy),
    ("_kCFProxyTypeHTTPS", k_proxy_https),
    ("_kCFProxyTypeSOCKS", k_proxy_socks),
    ("_kCFProxyTypeNone", k_proxy_none),
    ("_kCFProxyTypeAutoConfigurationURL", k_proxy_pac),
    ("_kCFStreamPropertyHTTPAttemptPersistentConnection", k_stream_persistent),
    ("_kCFStreamPropertyHTTPProxy", k_stream_proxy),
    ("_kCFStreamPropertyHTTPProxyHost", k_stream_proxy_host),
    ("_kCFStreamPropertyHTTPProxyPort", k_stream_proxy_port),
    ("_kCFStreamPropertyHTTPRequestBytesWrittenCount", k_stream_bytes_written),
    ("_kCFStreamPropertyHTTPResponseHeader", k_stream_response_header),
    ("_kCFStreamPropertyHTTPSProxyHost", k_stream_https_proxy_host),
    ("_kCFStreamPropertyHTTPSProxyPort", k_stream_https_proxy_port),
    ("_kCFStreamPropertySOCKSProxy", k_stream_socks),
    ("_kCFStreamPropertySOCKSProxyHost", k_stream_socks_host),
    ("_kCFStreamPropertySOCKSProxyPort", k_stream_socks_port),
    ("_kCFStreamPropertySSLSettings", k_stream_ssl),
    ("_kCFStreamSSLAllowsAnyRoot", k_ssl_any_root),
    ("_kCFStreamSSLAllowsExpiredCertificates", k_ssl_expired),
    ("_kCFStreamSSLCertificates", k_ssl_certs),
    ("_kCFStreamSSLPeerName", k_ssl_peer),
    ("_kCFStreamSSLValidatesCertificateChain", k_ssl_validates),
    ("_kCFStreamPropertySocketSecurityLevel", k_stream_security_level),
    ("_kCFStreamSocketSecurityLevelNone", k_level_none),
    ("_kCFStreamSocketSecurityLevelSSLv2", k_level_ssl2),
    ("_kCFStreamSocketSecurityLevelSSLv3", k_level_ssl3),
    ("_kCFStreamSocketSecurityLevelTLSv1", k_level_tls1),
    ("_NSStreamSocketSecurityLevelKey", ns_security_level_key),
    ("_NSStreamSocketSecurityLevelNone", ns_level_none),
    ("_NSStreamSocketSecurityLevelSSLv2", ns_level_ssl2),
    ("_NSStreamSocketSecurityLevelSSLv3", ns_level_ssl3),
    ("_NSStreamSocketSecurityLevelTLSv1", ns_level_tls1),
    ("_NSStreamSocketSecurityLevelNegotiatedSSL", ns_level_negotiated),
    ("_kCFStreamPropertyHTTPFinalURL", k_stream_final_url),
    ("_kCFStreamPropertyDataWritten", k_stream_data_written),
    ("_NSStreamDataWrittenToMemoryStreamKey", ns_stream_data_written),
    ("_kCFStreamPropertyFileCurrentOffset", k_stream_file_offset),
    ("_NSStreamFileCurrentOffsetKey", ns_stream_file_offset),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "__CFRawArray",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("count", raw_count),
            ("objectAtIndex:", raw_at),
            ("addObject:", raw_add),
            ("insertObject:atIndex:", raw_insert),
            ("replaceObjectAtIndex:withObject:", raw_replace),
            ("removeObjectAtIndex:", raw_remove_at),
            ("removeAllObjects", raw_remove_all),
            ("mutableCopy", raw_mutable_copy),
        ],
    },
    ClassTemplate { name: "__CFSocket", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", socket_dealloc)] },
    ClassTemplate { name: "__CFBitVector", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "__CFRunLoopSource", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", source_dealloc)] },
    ClassTemplate { name: "__CFHTTPMessage", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", message_dealloc)] },
    ClassTemplate { name: "__CFHTTPAuthentication", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "__CFSocketReadStream",
        superclass: Some("__CFHTTPReadStream"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "__CFSocketWriteStream",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("scheduleInRunLoop:forMode:", ns_stream_schedule),
            ("removeFromRunLoop:forMode:", ns_stream_unschedule),
            ("open", ns_stream_open),
            ("close", ns_stream_close),
            ("streamStatus", ns_stream_status),
            ("streamError", ns_stream_error),
            ("hasSpaceAvailable", ns_stream_has_space),
            ("write:maxLength:", ns_stream_write),
            ("propertyForKey:", ns_stream_property),
            ("setProperty:forKey:", ns_stream_set_property),
            ("setDelegate:", ns_stream_set_delegate),
            ("delegate", ns_stream_delegate),
            ("_appemulonStreamEvents:", super::cfstream::ns_stream_events),
            ("dealloc", stream_dealloc),
        ],
    },
    ClassTemplate {
        name: "__CFHTTPReadStream",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("scheduleInRunLoop:forMode:", ns_stream_schedule),
            ("removeFromRunLoop:forMode:", ns_stream_unschedule),
            ("open", ns_stream_open),
            ("close", ns_stream_close),
            ("streamStatus", ns_stream_status),
            ("streamError", ns_stream_error),
            ("hasBytesAvailable", ns_stream_has_bytes),
            ("read:maxLength:", ns_stream_read),
            ("propertyForKey:", ns_stream_property),
            ("setProperty:forKey:", ns_stream_set_property),
            ("setDelegate:", ns_stream_set_delegate),
            ("delegate", ns_stream_delegate),
            ("_appemulonStreamEvents:", super::cfstream::ns_stream_events),
            ("dealloc", stream_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    const RESPONSE: &[u8] = b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nX-Folded: first\r\n  second\r\nSet-Thing: 1\r\nset-thing: 2\r\nContent-Length: 11\r\n\r\nhello world";
    const REQUEST: &[u8] = b"POST /api/v1?x=1 HTTP/1.1\r\nHost: example.test:8080\r\nContent-Length: 4\r\nAccept: */*\r\n\r\nabcd";

    fn head_len(raw: &[u8]) -> usize {
        raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4).unwrap_or(raw.len())
    }

    fn feed(b: &mut Bench, msg: u32, raw: &[u8], seed: u64, max: u64) -> bool {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut at = 0;
        while at < raw.len() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let n = (1 + (state % max) as usize).min(raw.len() - at);
            let p = b.bytes(&raw[at..at + n]);
            if b.call_u32("_CFHTTPMessageAppendBytes", &[msg, p, n as u32]) & 0xff == 0 {
                return false;
            }
            at += n;
            let complete = b.call_u32("_CFHTTPMessageIsHeaderComplete", &[msg]) & 0xff != 0;
            assert_eq!(complete, at >= head_len(raw), "header completion after {at} bytes");
        }
        true
    }

    fn parse(b: &mut Bench, request: bool, raw: &[u8], seed: u64, max: u64) -> u32 {
        let msg = b.call_u32("_CFHTTPMessageCreateEmpty", &[0, request as u32]);
        assert!(feed(b, msg, raw, seed, max), "parse with seed {seed}");
        msg
    }

    fn header(b: &mut Bench, msg: u32, name: &str) -> Option<String> {
        let f = b.string(name);
        let v = b.call_u32("_CFHTTPMessageCopyHeaderFieldValue", &[msg, f]);
        b.to_string(v)
    }

    fn body(b: &mut Bench, msg: u32) -> Option<Vec<u8>> {
        let d = b.call_u32("_CFHTTPMessageCopyBody", &[msg]);
        b.data_bytes(d)
    }

    fn serialized(b: &mut Bench, msg: u32) -> Vec<u8> {
        let d = b.call_u32("_CFHTTPMessageCopySerializedMessage", &[msg]);
        b.data_bytes(d).expect("serialized message")
    }

    fn text(b: &mut Bench, f: &str, msg: u32) -> Option<String> {
        let v = b.call_u32(f, &[msg]);
        b.to_string(v)
    }

    #[test]
    fn http_response_parses_in_random_chunks() {
        let mut b = Bench::new();
        for seed in 1..=24 {
            let max = if seed == 24 { RESPONSE.len() as u64 } else { 1 + seed % 9 };
            let msg = parse(&mut b, false, RESPONSE, seed, max);
            assert_eq!(b.call_u32("_CFHTTPMessageGetResponseStatusCode", &[msg]), 404);
            assert_eq!(text(&mut b, "_CFHTTPMessageCopyResponseStatusLine", msg).as_deref(), Some("HTTP/1.1 404 Not Found"));
            assert_eq!(text(&mut b, "_CFHTTPMessageCopyVersion", msg).as_deref(), Some("HTTP/1.1"));
            assert_eq!(header(&mut b, msg, "content-TYPE").as_deref(), Some("text/plain"));
            assert_eq!(header(&mut b, msg, "X-Folded").as_deref(), Some("first second"));
            assert_eq!(header(&mut b, msg, "Set-Thing").as_deref(), Some("1, 2"));
            assert_eq!(header(&mut b, msg, "Missing"), None);
            let length: usize = header(&mut b, msg, "Content-Length").expect("length").parse().expect("number");
            let data = body(&mut b, msg).expect("body");
            assert_eq!(data.len(), length);
            assert_eq!(data, b"hello world");
            let all = b.call_u32("_CFHTTPMessageCopyAllHeaderFields", &[msg]);
            let all = b.dict_strings(all);
            assert_eq!(all.len(), 4);
            assert_eq!(all.get("Content-Type").map(String::as_str), Some("text/plain"));
            let type_id = b.call_u32("_CFHTTPMessageGetTypeID", &[]);
            assert_eq!(b.call_u32("_CFGetTypeID", &[msg]), type_id);
        }
    }

    #[test]
    fn http_request_parses_in_random_chunks() {
        let mut b = Bench::new();
        for seed in 1..=16 {
            let msg = parse(&mut b, true, REQUEST, seed, 1 + seed % 7);
            assert_eq!(text(&mut b, "_CFHTTPMessageCopyRequestMethod", msg).as_deref(), Some("POST"));
            let url = b.call_u32("_CFHTTPMessageCopyRequestURL", &[msg]);
            let abs = b.msg(url, "absoluteString", &[]);
            assert_eq!(b.to_string(abs).as_deref(), Some("http://example.test:8080/api/v1?x=1"));
            assert_eq!(header(&mut b, msg, "accept").as_deref(), Some("*/*"));
            assert_eq!(body(&mut b, msg).as_deref(), Some(&b"abcd"[..]));
            assert_eq!(text(&mut b, "_CFHTTPMessageCopyResponseStatusLine", msg), None);
            assert_eq!(serialized(&mut b, msg), REQUEST);
        }
    }

    #[test]
    fn http_head_without_body_has_no_body() {
        let mut b = Bench::new();
        let msg = parse(&mut b, false, b"HTTP/1.0 204\r\n\r\n", 3, 4);
        assert_eq!(b.call_u32("_CFHTTPMessageGetResponseStatusCode", &[msg]), 204);
        assert_eq!(text(&mut b, "_CFHTTPMessageCopyResponseStatusLine", msg).as_deref(), Some("HTTP/1.0 204"));
        assert_eq!(body(&mut b, msg), None);
        let empty = b.call_u32("_CFHTTPMessageCreateEmpty", &[0, 0]);
        assert_eq!(b.call_u32("_CFHTTPMessageIsHeaderComplete", &[empty]) & 0xff, 0);
    }

    #[test]
    fn http_malformed_data_is_rejected() {
        let mut b = Bench::new();
        for (request, raw) in [
            (false, &b"HTTP/1.1 abc OK\r\n\r\n"[..]),
            (false, b"HTTX/1.1 200 OK\r\n\r\n"),
            (false, b"HTTP/1.1 200 OK\r\nNoColon\r\n\r\n"),
            (false, b"HTTP/1.1 200 OK\r\n folded-first\r\n\r\n"),
            (true, b"GET /\r\n\r\n"),
            (true, b"HTTP/1.1 200 OK\r\n\r\n"),
            (true, b"GET / HTTP/1.1\r\nBad Name: x\r\n\r\n"),
        ] {
            let msg = b.call_u32("_CFHTTPMessageCreateEmpty", &[0, request as u32]);
            assert!(!feed(&mut b, msg, raw, 5, 6), "{}", String::from_utf8_lossy(raw));
        }
    }

    #[test]
    fn http_response_round_trips_through_serialization() {
        let mut b = Bench::new();
        let reason = b.string("Created Fine");
        let version = b.string("HTTP/1.0");
        let msg = b.call_u32("_CFHTTPMessageCreateResponse", &[0, 201, reason, version]);
        assert_eq!(b.call_u32("_CFHTTPMessageIsHeaderComplete", &[msg]) & 0xff, 1);
        let (k, v) = (b.string("Location"), b.string("/things/7"));
        b.call("_CFHTTPMessageSetHeaderFieldValue", &[msg, k, v]);
        let data = b.data(b"{\"id\":7}");
        b.call("_CFHTTPMessageSetBody", &[msg, data]);
        let wire = serialized(&mut b, msg);
        assert_eq!(wire, b"HTTP/1.0 201 Created Fine\r\nLocation: /things/7\r\n\r\n{\"id\":7}");
        for seed in 1..=8 {
            let back = parse(&mut b, false, &wire, seed, 5);
            assert_eq!(b.call_u32("_CFHTTPMessageGetResponseStatusCode", &[back]), 201);
            assert_eq!(header(&mut b, back, "location").as_deref(), Some("/things/7"));
            assert_eq!(body(&mut b, back).as_deref(), Some(&b"{\"id\":7}"[..]));
            assert_eq!(serialized(&mut b, back), wire);
        }
    }

    #[test]
    fn http_request_round_trips_through_serialization() {
        let mut b = Bench::new();
        let (method, text_url, version) = (b.string("PUT"), b.string("http://host.test/p/q?r=1"), b.string("HTTP/1.1"));
        let url = b.class_msg("NSURL", "URLWithString:", &[text_url]);
        let msg = b.call_u32("_CFHTTPMessageCreateRequest", &[0, method, url, version]);
        let (k, v) = (b.string("Content-Length"), b.string("3"));
        b.call("_CFHTTPMessageSetHeaderFieldValue", &[msg, k, v]);
        let data = b.data(b"xyz");
        b.call("_CFHTTPMessageSetBody", &[msg, data]);
        let wire = serialized(&mut b, msg);
        assert_eq!(wire, b"PUT /p/q?r=1 HTTP/1.1\r\nHost: host.test\r\nContent-Length: 3\r\n\r\nxyz");
        let back = parse(&mut b, true, &wire, 11, 3);
        assert_eq!(serialized(&mut b, back), wire);
        let url = b.call_u32("_CFHTTPMessageCopyRequestURL", &[back]);
        let abs = b.msg(url, "absoluteString", &[]);
        assert_eq!(b.to_string(abs).as_deref(), Some("http://host.test/p/q?r=1"));
    }
}
use crate::foundation::number::{new_number, NumberData};
use crate::foundation::string::{get_or_constant, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(Default)]
pub struct State {
    type_array_callbacks: GuestPtr,
    cells: HashMap<&'static str, GuestPtr>,
    sources: Vec<Id>,
    streams: Vec<Id>,
    pub stopped_threads: std::collections::HashSet<u32>,
}

pub struct RawArray(pub Vec<u32>);

pub struct BitVector(pub Vec<bool>);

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

pub struct HttpMessage {
    method: String,
    url: Id,
    version: String,
    headers: Vec<(String, String)>,
    body: Id,
    status: i32,
    request: bool,
}

pub struct ReadStream {
    request: Id,
    status: u32,
    client: Option<(u32, GuestPtr, GuestPtr, GuestPtr)>,
    scheduled: bool,
    error: Id,
    pending_error: bool,
    props: Vec<(Id, Id)>,
}

pub struct HttpAuth {
    scheme: String,
    realm: Option<String>,
}

fn type_array_callbacks(m: &mut Machine) -> GuestPtr {
    if m.fw.cf3.type_array_callbacks == 0 {
        let p = m.alloc_static(20);
        m.mem_mut().fill(p, 0, 20);
        m.fw.cf3.type_array_callbacks = p;
    }
    m.fw.cf3.type_array_callbacks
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
    let tcb = type_array_callbacks(m);
    let r = if cb == tcb {
        crate::foundation::array::new_array(m, &items)
    } else if cb == 0 {
        let cls = raw_class(m);
        let o = alloc_object(m, cls);
        m.objc.set_host(o, RawArray(items));
        o
    } else {
        m.crash("CFArrayCreate with custom callbacks is not implemented yet");
    };
    m.ret_u32(r);
}

fn array_create_mutable(m: &mut Machine) {
    let (_alloc, _cap, cb): (GuestPtr, i32, GuestPtr) = m.args();
    let tcb = type_array_callbacks(m);
    let r = if cb == tcb {
        crate::foundation::array::new_mutable_array(m, &[])
    } else if cb == 0 {
        let cls = raw_class(m);
        let o = alloc_object(m, cls);
        m.objc.set_host(o, RawArray(Vec::new()));
        o
    } else {
        m.crash("CFArrayCreateMutable with custom callbacks is not implemented yet");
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
    let list = &mut raw(m, this).0;
    let i = (i as usize).min(list.len());
    list.insert(i, v);
}

fn raw_replace(m: &mut Machine) {
    let (this, _sel, i, v): (Id, Sel, u32, u32) = m.args();
    if let Some(x) = raw(m, this).0.get_mut(i as usize) {
        *x = v;
    }
}

fn raw_remove_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let list = &mut raw(m, this).0;
    if (i as usize) < list.len() {
        list.remove(i as usize);
    }
}

fn raw_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    raw(m, this).0.clear();
}

fn raw_mutable_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = raw(m, this).0.clone();
    let cls = raw_class(m);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, RawArray(items));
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

fn cf_to_ns(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = ENCODINGS.iter().find(|x| x.1 == e).map(|x| x.0).unwrap_or(0x8000_0000 | e);
    m.ret_u32(r);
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

pub fn pump(m: &mut Machine) -> bool {
    let list = m.fw.cf3.sources.clone();
    let mut did = false;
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
        let Some((client, err)) = m.objc.host_mut::<ReadStream>(st).map(|s| (s.client, std::mem::replace(&mut s.pending_error, false))) else {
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
    m.objc.set_host(o, HttpMessage { method, url, version, headers: Vec::new(), body: NIL, status: 0, request: true });
    m.ret_u32(o);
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
    let (version, status) = {
        let h = http_message(m, msg_id);
        (h.version.clone(), h.status)
    };
    let r = new_string(m, &format!("{version} {status}"));
    m.ret_u32(r);
}

fn message_is_header_complete(m: &mut Machine) {
    let (msg_id,): (Id,) = m.args();
    let r = http_message(m, msg_id).request || http_message(m, msg_id).status != 0;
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
    let (request, method, url, version, status, headers, body) = {
        let h = http_message(m, msg_id);
        (h.request, h.method.clone(), h.url, h.version.clone(), h.status, h.headers.clone(), h.body)
    };
    let mut out = String::new();
    let mut headers = headers;
    if request {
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
        out.push_str(&format!("{version} {status}\r\n"));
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

fn stream_create(m: &mut Machine) {
    let (_alloc, request): (GuestPtr, Id) = m.args();
    let request = objc::retain(m, request);
    let cls = objc::class_named(m, "__CFHTTPReadStream");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ReadStream { request, status: 0, client: None, scheduled: false, error: NIL, pending_error: false, props: Vec::new() });
    m.ret_u32(o);
}

fn stream_create_streamed(m: &mut Machine) {
    let (_alloc, request, _body): (GuestPtr, Id, Id) = m.args();
    let request = objc::retain(m, request);
    let cls = objc::class_named(m, "__CFHTTPReadStream");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ReadStream { request, status: 0, client: None, scheduled: false, error: NIL, pending_error: false, props: Vec::new() });
    m.ret_u32(o);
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
    let (s, _rl, _mode): (Id, Id, Id) = m.args();
    if let Some(st) = stream(m, s) {
        st.scheduled = true;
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
    let e = stream(m, this).map(|st| st.error).unwrap_or(NIL);
    m.ret_u32(e);
}

fn ns_stream_has_bytes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_has_bytes, &[this]);
}

fn ns_stream_read(m: &mut Machine) {
    let (this, _sel, buf, len): (Id, Sel, GuestPtr, u32) = m.args();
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
    let r = stream(m, s).map(|st| st.status).unwrap_or(0);
    m.ret_u32(r);
}

fn stream_copy_error(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let e = stream(m, s).map(|st| st.error).unwrap_or(NIL);
    let r = objc::retain(m, e);
    m.ret_u32(r);
}

fn stream_get_error(m: &mut Machine) {
    let (dest, s): (GuestPtr, Id) = m.args();
    let has = stream(m, s).is_some_and(|st| st.error != NIL);
    m.mem_mut().write_u32(dest, if has { 4 } else { 0 });
    m.mem_mut().write_u32(dest + 4, if has { 2 } else { 0 });
}

fn stream_has_bytes(m: &mut Machine) {
    let (_s,): (Id,) = m.args();
    m.ret_u32(0);
}

fn stream_read(m: &mut Machine) {
    let (s, _buf, _len): (Id, GuestPtr, i32) = m.args();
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
    m.ret_u32(ok as u32);
}

fn stream_copy_property(m: &mut Machine) {
    let (s, k): (Id, Id) = m.args();
    let props = stream(m, s).map(|st| st.props.clone()).unwrap_or_default();
    let key = to_rust(m, k);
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

fn k_stream_error_http(m: &mut Machine) -> GuestPtr {
    cell(m, "kCFStreamErrorDomainHTTP", 4)
}

fn bool_obj(m: &mut Machine, v: bool) -> Id {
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
    ("_CFHTTPMessageCreateRequest", message_create_request),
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
    ClassTemplate { name: "__CFBitVector", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "__CFRunLoopSource", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", source_dealloc)] },
    ClassTemplate { name: "__CFHTTPMessage", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", message_dealloc)] },
    ClassTemplate { name: "__CFHTTPAuthentication", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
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
            ("dealloc", stream_dealloc),
        ],
    },
];

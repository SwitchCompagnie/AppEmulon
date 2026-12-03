use crate::foundation::number::NumberData;
use crate::foundation::string::get_or_constant;
use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::alloc_object;
use crate::objc::free_object;
use crate::objc::msg_class;
use crate::objc::Sel;
use super::cfsocket::CfSocket;
use super::cfhttp::HttpMessage;
use super::cfarray::RawArray;
use super::cfsocket::ReadStream;
use super::cfnumber::cell;
use super::cfsocket::pair_target;
use super::cfarray::raw_class;
use super::cfsocket::socket_pair;
use super::cfsocket::stream;
use super::cfsocket::stream_close;
use super::cfsocket::stream_copy_property;
use super::cfsocket::stream_open;
use super::cfsocket::stream_schedule;
use super::cfsocket::stream_set_property;
use super::cfsocket::stream_status;
use super::cfsocket::stream_unschedule;
use super::cfhost::HostData;
use crate::foundation::number::number_of;
use super::cfstring::null_allocator_value;

pub(crate) fn string_cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn show(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    let text = if o == NIL {
        "(null)".to_string()
    } else {
        let d = msg(m, o, "description", &[]);
        to_rust(m, d)
    };
    crate::libc::write_stderr(format!("{text}\n").as_bytes());
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFShow", show),
    ("_CFMakeCollectable", make_collectable),
    ("_CFEqual", cf_equal),
    ("_CFHash", cf_hash),
    ("_CFGetTypeID", get_type_id),
    ("_CFBooleanGetTypeID", boolean_type_id),
    ("_CFDateFormatterGetTypeID", date_formatter_type_id),
    ("_CFDataGetTypeID", data_type_id),
    ("_CFNumberGetTypeID", number_type_id),
    ("_CFStringGetTypeID", string_type_id),
    ("_CFCopyDescription", copy_description),
    ("_CFDateGetTypeID", date_type_id),
];

const SOCK_READ: u32 = 1;

const SOCK_ACCEPT: u32 = 2;

const SOCK_DATA: u32 = 3;

const SOCK_CONNECT: u32 = 4;

const SOCK_WRITE: u32 = 8;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SourceData {
    pub(crate) info: GuestPtr,
    pub(crate) perform: GuestPtr,
    pub(crate) schedule: GuestPtr,
    pub(crate) cancel: GuestPtr,
    pub(crate) release: GuestPtr,
    pub(crate) signaled: bool,
    pub(crate) valid: bool,
    pub(crate) scheduled: Vec<(Id, Id)>,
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

pub(crate) fn raw(m: &mut Machine, this: Id) -> &mut RawArray {
    if m.objc.host::<RawArray>(this).is_none() {
        m.objc.set_host(this, RawArray(Vec::new()));
    }
    m.objc.host_mut::<RawArray>(this).expect("raw array")
}

fn make_collectable(m: &mut Machine) {
    let (o,): (Id,) = m.args();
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

pub fn ns_get_streams_to_host(m: &mut Machine) {
    let (_cls, _sel, host, port, input, output): (Id, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    let name = if host == NIL { String::new() } else { to_rust(m, host) };
    let target = pair_target(m, name, port);
    let (r, w) = socket_pair(m, input, output, target);
    objc::autorelease(m, r);
    objc::autorelease(m, w);
}

pub(crate) fn ns_stream_set_delegate(m: &mut Machine) {
    let (this, _sel, delegate): (Id, Sel, Id) = m.args();
    if let Some(st) = stream(m, this) {
        st.delegate = if delegate == this { NIL } else { delegate };
    }
}

pub(crate) fn ns_stream_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = stream(m, this).map(|st| st.delegate).unwrap_or(NIL);
    m.ret_u32(if d == NIL { this } else { d });
}

pub(crate) fn bridge(m: &mut Machine, f: fn(&mut Machine), args: &[u32]) {
    for (i, a) in args.iter().enumerate() {
        m.cpu.set_reg(i, *a);
    }
    f(m);
}

pub(crate) fn ns_stream_schedule(m: &mut Machine) {
    let (this, _sel, rl, mode): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_schedule, &[this, rl, mode]);
}

pub(crate) fn ns_stream_unschedule(m: &mut Machine) {
    let (this, _sel, rl, mode): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_unschedule, &[this, rl, mode]);
}

pub(crate) fn ns_stream_open(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_open, &[this]);
}

pub(crate) fn ns_stream_close(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_close, &[this]);
}

pub(crate) fn ns_stream_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_status, &[this]);
}

pub(crate) fn ns_stream_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if super::cfstream::is_net(m, this) {
        super::cfstream::refresh(m, this);
    }
    let e = stream(m, this).map(|st| st.error).unwrap_or(NIL);
    m.ret_u32(e);
}

pub(crate) fn ns_stream_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    bridge(m, stream_copy_property, &[this, key]);
    let r = m.cpu.reg(0);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

pub(crate) fn ns_stream_set_property(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_set_property, &[this, key, value]);
}

pub(crate) fn stream_has_bytes(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::has_bytes(m, s);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

pub(crate) fn stream_dealloc(m: &mut Machine) {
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

fn k_null(m: &mut Machine) -> GuestPtr {
    let n = msg_class(m, "NSNull", "null", &[]);
    cell(m, "kCFNull", n)
}

fn k_cf_version(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_f64(p, 690.1);
    p
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFNull", k_null),
    ("_kCFCoreFoundationVersionNumber", k_cf_version),
    ("_kCFAllocatorNull", k_allocator_null),
];

pub fn host_name(m: &Machine, h: Id) -> Option<String> {
    m.objc.host::<HostData>(h).map(|d| d.name.clone())
}

const T_NULL: u32 = 16;

const T_SET: u32 = 17;

const T_DICTIONARY: u32 = 18;

const T_ARRAY: u32 = 19;

const T_DATA: u32 = 20;

const T_BOOLEAN: u32 = 21;

const T_NUMBER: u32 = 22;

const T_STRING: u32 = 7;

const T_URL: u32 = 29;

const T_UUID: u32 = 31;

const T_ERROR: u32 = 34;

const T_DATE: u32 = 42;

const T_TIMER: u32 = 47;

const T_HTTP_MESSAGE: u32 = 266;

const T_DATE_FORMATTER: u32 = 56;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) null_allocator: GuestPtr,
    pub(crate) constant_uuids: std::collections::HashMap<[u8; 16], Id>,
}

fn type_id_of(m: &mut Machine, o: Id) -> u32 {
    if o == NIL {
        m.crash("CFGetTypeID called with NULL");
    }
    if objc::is_kind_of(m, o, "NSNumber") {
        return match number_of(m, o) {
            Some(NumberData::Bool(_)) => T_BOOLEAN,
            _ => T_NUMBER,
        };
    }
    let table: &[(&str, u32)] = &[
        ("NSString", T_STRING),
        ("NSArray", T_ARRAY),
        ("NSDictionary", T_DICTIONARY),
        ("NSData", T_DATA),
        ("NSDate", T_DATE),
        ("NSURL", T_URL),
        ("NSNull", T_NULL),
        ("NSSet", T_SET),
        ("__CFCustomSet", T_SET),
        ("__NSCFUUID", T_UUID),
        ("NSError", T_ERROR),
        ("NSTimer", T_TIMER),
        ("__CFHTTPMessage", T_HTTP_MESSAGE),
        ("NSDateFormatter", T_DATE_FORMATTER),
    ];
    for (cls, id) in table {
        if objc::is_kind_of(m, o, cls) {
            return *id;
        }
    }
    let isa = objc::isa(m, o);
    let name = m.objc.class_name(isa).to_string();
    m.crash(&format!("CFGetTypeID on an instance of {name} is not implemented"))
}

fn get_type_id(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    let r = type_id_of(m, o);
    m.ret_u32(r);
}

fn boolean_type_id(m: &mut Machine) {
    m.ret_u32(T_BOOLEAN);
}

fn date_formatter_type_id(m: &mut Machine) {
    m.ret_u32(T_DATE_FORMATTER);
}

fn date_type_id(m: &mut Machine) {
    m.ret_u32(T_DATE);
}

fn data_type_id(m: &mut Machine) {
    m.ret_u32(T_DATA);
}

fn number_type_id(m: &mut Machine) {
    m.ret_u32(T_NUMBER);
}

fn string_type_id(m: &mut Machine) {
    m.ret_u32(T_STRING);
}

fn copy_description(m: &mut Machine) {
    let (cf,): (Id,) = m.args();
    if cf == NIL {
        m.crash("CFCopyDescription called with NULL");
    }
    let d = msg(m, cf, "description", &[]);
    let r = msg(m, d, "copy", &[]);
    m.ret_u32(r);
}

fn k_allocator_null(m: &mut Machine) -> GuestPtr {
    let v = null_allocator_value(m);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, v);
    c
}

pub(crate) fn zero_block(m: &mut Machine, size: u32) -> GuestPtr {
    let p = m.alloc_static(size);
    m.mem_mut().fill(p, 0, size);
    p
}

pub(crate) fn int_cell(m: &mut Machine, v: i32) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, v as u32);
    p
}

fn cf_equal(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    if a == NIL || b == NIL {
        m.crash("CFEqual called with a NULL argument");
    }
    let r = a == b || msg(m, a, "isEqual:", &[b]) & 0xff != 0;
    m.ret_bool(r);
}

fn cf_hash(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    if a == NIL {
        m.crash("CFHash called with NULL");
    }
    let r = msg(m, a, "hash", &[]);
    m.ret_u32(r);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn data_word(b: &mut Bench, sym: &str) -> u32 {
        let p = crate::dyld::resolve_symbol(&mut b.m, sym).unwrap_or_else(|e| panic!("{sym}: {e}"));
        b.read_u32(p)
    }

    fn data_string(b: &mut Bench, sym: &str) -> String {
        let id = data_word(b, sym);
        b.to_string(id).unwrap_or_default()
    }

    #[test]
    fn constants_streams_and_run_loop_blocks() {
        let mut b = Bench::new();
        assert_eq!(data_string(&mut b, "_NSURLErrorFailingURLErrorKey"), "NSErrorFailingURLKey");
        assert_eq!(data_string(&mut b, "_NSStreamDataWrittenToMemoryStreamKey"), "kCFStreamPropertyDataWritten");
        assert_eq!(data_string(&mut b, "_NSStreamFileCurrentOffsetKey"), "kCFStreamPropertyFileCurrentOffset");
        let t = crate::dyld::resolve_symbol(&mut b.m, "_kCFAbsoluteTimeIntervalSince1970").expect("1970");
        let raw = b.read(t, 8);
        assert_eq!(f64::from_le_bytes(raw.try_into().expect("8 bytes")), 978_307_200.0);
        assert_eq!(data_word(&mut b, "__ZNSs4_Rep11_S_max_sizeE"), 0x3fff_fffc);
        assert_eq!(data_word(&mut b, "_UIAccessibilityTraitAllowsDirectInteraction"), 1 << 13);
        assert_eq!(data_string(&mut b, "_kUTTypeImage"), "public.image");
        assert_eq!(data_string(&mut b, "_MPMediaItemPropertyGenre"), "genre");
        let h = crate::dyld::resolve_symbol(&mut b.m, "_kCLHeadingFilterNone").expect("heading");
        let raw = b.read(h, 8);
        assert_eq!(f64::from_le_bytes(raw.try_into().expect("8 bytes")), -1.0);

        let out = b.class_msg("NSOutputStream", "outputStreamToMemory", &[]);
        b.msg(out, "open", &[]);
        let bytes = b.bytes(b"stream");
        assert_eq!(b.msg(out, "write:maxLength:", &[bytes, 6]), 6);
        let key = data_word(&mut b, "_NSStreamDataWrittenToMemoryStreamKey");
        let d = b.msg(out, "propertyForKey:", &[key]);
        assert_eq!(b.data_bytes(d).as_deref(), Some(&b"stream"[..]));
        let src = b.data(b"0123456789");
        let input = b.class_msg("NSInputStream", "inputStreamWithData:", &[src]);
        b.msg(input, "open", &[]);
        let buf = b.alloc(4);
        assert_eq!(b.msg(input, "read:maxLength:", &[buf, 4]), 4);
        let off_key = data_word(&mut b, "_NSStreamFileCurrentOffsetKey");
        let off = b.msg(input, "propertyForKey:", &[off_key]);
        assert_eq!(b.msg(off, "unsignedIntValue", &[]), 4);
        let seven = b.class_msg("NSNumber", "numberWithInt:", &[7]);
        assert_eq!(b.msg(input, "setProperty:forKey:", &[seven, off_key]) & 0xff, 1);
        assert_eq!(b.msg(input, "read:maxLength:", &[buf, 4]), 3);
        assert_eq!(b.read(buf, 3), b"789".to_vec());

        let srandom = crate::dyld::resolve_symbol(&mut b.m, "_srandom").expect("srandom");
        let block = b.alloc(20);
        let words = [0u32, 1 << 28, 0, srandom, 0];
        b.write(block, &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let rl = b.call_u32("_CFRunLoopGetMain", &[]);
        b.call_u32("_CFRunLoopPerformBlock", &[rl, 0, block]);
        crate::foundation::runloop::run_due(&mut b.m);
        let after_block = b.call_u32("_random", &[]);
        b.call_u32("_srandom", &[block]);
        assert_eq!(b.call_u32("_random", &[]), after_block);

        let (x, y) = (b.string("x"), b.string("y"));
        let arr = b.class_msg("NSMutableArray", "array", &[]);
        for v in [x, y, x] {
            b.msg(arr, "addObject:", &[v]);
        }
        let x2 = b.string("x");
        let z = b.string("z");
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[arr, 0, 3, x2]), 0);
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[arr, 1, 2, x2]), 2);
        assert_eq!(b.call_u32("_CFArrayGetLastIndexOfValue", &[arr, 0, 3, x2]), 2);
        assert_eq!(b.call_u32("_CFArrayGetCountOfValue", &[arr, 0, 3, x2]), 2);
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[arr, 0, 3, z]) as i32, -1);
        assert_eq!(b.call_u32("_CFArrayContainsValue", &[arr, 0, 3, y]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFArrayContainsValue", &[arr, 0, 1, y]) & 0xff, 0);
        let raw = b.call_u32("_CFArrayCreateMutable", &[0, 0, 0]);
        for v in [5, 6] {
            b.call_u32("_CFArrayAppendValue", &[raw, v]);
        }
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[raw, 0, 2, 6]), 1);
    }
}

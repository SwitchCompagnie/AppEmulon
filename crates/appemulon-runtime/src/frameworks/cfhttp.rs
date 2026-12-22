use crate::foundation::number::new_number;
use crate::foundation::number::NumberData;
use crate::foundation::string::get_or_constant;
use crate::foundation::string::new_string;
use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::free_object;
use crate::objc::msg;
use crate::objc::msg_class;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfsocket::ReadStream;
use super::cfstream::bridge;
use super::cfnumber::cell;
use super::cfstream::ns_stream_close;
use super::cfstream::ns_stream_delegate;
use super::cfstream::ns_stream_error;
use super::cfstream::ns_stream_open;
use super::cfstream::ns_stream_property;
use super::cfstream::ns_stream_schedule;
use super::cfstream::ns_stream_set_delegate;
use super::cfstream::ns_stream_set_property;
use super::cfstream::ns_stream_status;
use super::cfstream::ns_stream_unschedule;
use super::cfstream::stream_dealloc;
use super::cfstream::stream_has_bytes;
use super::cfsocket::stream_read;
use super::cfbase::string_cell;

macro_rules! const_str {
    ($f:ident, $sym:expr, $val:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            let s = get_or_constant(m, $val);
            cell(m, $sym, s)
        }
    };
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct HttpMessage {
    pub(crate) method: String,
    pub(crate) url: Id,
    pub(crate) version: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Id,
    pub(crate) status: i32,
    pub(crate) request: bool,
    #[serde(default)]
    pub(crate) reason: Option<String>,
    #[serde(default)]
    pub(crate) target: Option<String>,
    #[serde(default)]
    pub(crate) parse: Option<HttpParse>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct HttpParse {
    pending: Vec<u8>,
    start_line: bool,
    complete: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct HttpAuth {
    scheme: String,
    realm: Option<String>,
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
    let scheme = if let Some(rest) = scheme.strip_prefix("kCFHTTPAuthenticationScheme") { rest.to_string() } else { scheme };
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

pub fn base64(data: &[u8]) -> String {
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

fn pac_result_perform(m: &mut Machine) {
    let (info,): (GuestPtr,) = m.args();
    let (cb, client) = (m.mem().read_u32(info), m.mem().read_u32(info + 4));
    if cb == 0 {
        return;
    }
    let list = no_proxy_list(m);
    m.call_guest(cb, &[client, list, NIL]);
    objc::release(m, list);
}

fn pac_result_release(m: &mut Machine) {
    let (info,): (GuestPtr,) = m.args();
    let (client, release) = (m.mem().read_u32(info + 4), m.mem().read_u32(info + 8));
    if release != 0 && client != 0 {
        m.call_guest(release, &[client]);
    }
    m.heap.free(info);
}

fn execute_proxy_auto_configuration_url(m: &mut Machine) {
    let (_pac, _target, cb, ctx): (Id, Id, GuestPtr, GuestPtr) = m.args();
    let (mut client, retain, release) = if ctx == 0 { (0, 0, 0) } else { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) };
    if retain != 0 && client != 0 {
        client = m.call_guest(retain, &[client]).0;
    }
    let info = m.heap.alloc(12);
    for (i, v) in [cb, client, release].into_iter().enumerate() {
        m.mem_mut().write_u32(info + i as u32 * 4, v);
    }
    let perform = super::cfrunloop::callout(m, "CFNetwork PAC result callout", pac_result_perform);
    let rel = super::cfrunloop::callout(m, "CFNetwork PAC result release", pac_result_release);
    let src = super::cfrunloop::new_signaled_source(m, info, perform, rel);
    m.ret_u32(src);
}

fn copy_proxies_for_pac(m: &mut Machine) {
    let (_script, _url): (Id, Id) = m.args();
    let r = no_proxy_list(m);
    m.ret_u32(r);
}

const_str!(k_http_v10, "kCFHTTPVersion1_0", "HTTP/1.0");

const_str!(k_http_v11, "kCFHTTPVersion1_1", "HTTP/1.1");

const_str!(k_auth_user, "kCFHTTPAuthenticationUsername", "kCFHTTPAuthenticationUsername");

const_str!(k_auth_pass, "kCFHTTPAuthenticationPassword", "kCFHTTPAuthenticationPassword");

const_str!(k_auth_domain, "kCFHTTPAuthenticationAccountDomain", "kCFHTTPAuthenticationAccountDomain");

const_str!(k_scheme_basic, "kCFHTTPAuthenticationSchemeBasic", "Basic");

const_str!(k_scheme_ntlm, "kCFHTTPAuthenticationSchemeNTLM", "NTLM");

const_str!(k_scheme_digest, "kCFHTTPAuthenticationSchemeDigest", "Digest");

const_str!(k_proxy_type_key, "kCFProxyTypeKey", "kCFProxyTypeKey");

const_str!(k_proxy_host_key, "kCFProxyHostNameKey", "kCFProxyHostNameKey");

const_str!(k_proxy_port_key, "kCFProxyPortNumberKey", "kCFProxyPortNumberKey");

const_str!(k_proxy_pac_key, "kCFProxyAutoConfigurationURLKey", "kCFProxyAutoConfigurationURLKey");

const_str!(k_proxy_http, "kCFProxyTypeHTTP", "kCFProxyTypeHTTP");

const_str!(k_proxy_https, "kCFProxyTypeHTTPS", "kCFProxyTypeHTTPS");

const_str!(k_proxies_pac_enable, "kCFNetworkProxiesProxyAutoConfigEnable", "ProxyAutoConfigEnable");

const_str!(k_proxies_pac_url, "kCFNetworkProxiesProxyAutoConfigURLString", "ProxyAutoConfigURLString");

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

const_str!(k_stream_final_url, "kCFStreamPropertyHTTPFinalURL", "kCFStreamPropertyHTTPFinalURL");

pub fn new_response_message(m: &mut Machine, head: &crate::net::http::Head) -> Id {
    let text = crate::foundation::string::new_autoreleased(m, &head.url);
    let url = msg_class(m, "NSURL", "URLWithString:", &[text]);
    let url = objc::retain(m, url);
    let cls = objc::class_named(m, "__CFHTTPMessage");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HttpMessage { url, version: "HTTP/1.1".into(), headers: head.headers.clone(), status: head.status as i32, ..Default::default() });
    o
}

pub type RequestParts = (String, Id, Vec<(String, String)>, Id);

pub fn request_parts(m: &Machine, message: Id) -> Option<RequestParts> {
    m.objc.host::<HttpMessage>(message).filter(|h| h.request).map(|h| (h.method.clone(), h.url, h.headers.clone(), h.body))
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFHTTPMessageCopyHeaderFieldValue", message_copy_header_value),
    ("_CFHTTPMessageCopySerializedMessage", message_copy_serialized),
    ("_CFHTTPMessageAddAuthentication", message_add_authentication),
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
    ("_CFNetworkCopySystemProxySettings", copy_system_proxy_settings),
    ("_CFNetworkCopyProxiesForURL", copy_proxies_for_url),
    ("_CFNetworkCopyProxiesForAutoConfigurationScript", copy_proxies_for_pac),
    ("_CFNetworkExecuteProxyAutoConfigurationURL", execute_proxy_auto_configuration_url),
    ("_CFHTTPMessageGetTypeID", http_message_type_id),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFHTTPVersion1_0", k_http_v10),
    ("_kCFHTTPVersion1_1", k_http_v11),
    ("_kCFHTTPAuthenticationUsername", k_auth_user),
    ("_kCFHTTPAuthenticationPassword", k_auth_pass),
    ("_kCFHTTPAuthenticationAccountDomain", k_auth_domain),
    ("_kCFHTTPAuthenticationSchemeBasic", k_scheme_basic),
    ("_kCFHTTPAuthenticationSchemeNTLM", k_scheme_ntlm),
    ("_kCFHTTPAuthenticationSchemeDigest", k_scheme_digest),
    ("_kCFProxyTypeKey", k_proxy_type_key),
    ("_kCFProxyHostNameKey", k_proxy_host_key),
    ("_kCFProxyPortNumberKey", k_proxy_port_key),
    ("_kCFProxyAutoConfigurationURLKey", k_proxy_pac_key),
    ("_kCFProxyTypeHTTP", k_proxy_http),
    ("_kCFNetworkProxiesHTTPEnable", k_proxies_http_enable),
    ("_kCFNetworkProxiesProxyAutoConfigEnable", k_proxies_pac_enable),
    ("_kCFNetworkProxiesProxyAutoConfigURLString", k_proxies_pac_url),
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
    ("_kCFStreamPropertyHTTPFinalURL", k_stream_final_url),
    ("_kCFStreamPropertyHTTPShouldAutoredirect", s_http_autoredirect),
];

pub const CLASSES: &[ClassTemplate] = &[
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
            ("setDelegate:", ns_stream_set_delegate),
            ("delegate", ns_stream_delegate),
            ("_appemulonStreamEvents:", super::cfstream::ns_stream_events),
            ("dealloc", stream_dealloc),
        ],
    },
];

const T_HTTP_MESSAGE: u32 = 266;

fn http_message_type_id(m: &mut Machine) {
    m.ret_u32(T_HTTP_MESSAGE);
}

fn s_http_autoredirect(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamPropertyHTTPShouldAutoredirect")
}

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
        b.string_of(v)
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
        b.string_of(v)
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
            assert_eq!(b.string_of(abs).as_deref(), Some("http://example.test:8080/api/v1?x=1"));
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
        assert_eq!(b.string_of(abs).as_deref(), Some("http://host.test/p/q?r=1"));
    }
}

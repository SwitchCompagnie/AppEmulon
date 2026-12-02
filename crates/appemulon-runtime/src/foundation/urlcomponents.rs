use super::string::{new_autoreleased, to_rust, unescape_percent};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Components {
    scheme: Option<String>,
    user: Option<String>,
    password: Option<String>,
    host: Option<String>,
    port: Option<u32>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

const SUB_DELIMS: &str = "!$&'()*+,;=";

fn unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-._~".contains(c)
}

fn user_allowed(c: char) -> bool {
    unreserved(c) || SUB_DELIMS.contains(c)
}

fn host_allowed(c: char) -> bool {
    unreserved(c) || SUB_DELIMS.contains(c) || "[]:".contains(c)
}

fn path_allowed(c: char) -> bool {
    unreserved(c) || SUB_DELIMS.contains(c) || ":@/".contains(c)
}

fn query_allowed(c: char) -> bool {
    unreserved(c) || SUB_DELIMS.contains(c) || ":@/?".contains(c)
}

fn encode(s: &str, allowed: impl Fn(char) -> bool) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if allowed(c) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

fn well_formed(s: &str, allowed: impl Fn(char) -> bool) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if !(b.get(i + 1).is_some_and(|x| x.is_ascii_hexdigit()) && b.get(i + 2).is_some_and(|x| x.is_ascii_hexdigit())) {
                return false;
            }
            i += 3;
            continue;
        }
        if !b[i].is_ascii() || !allowed(b[i] as char) {
            return false;
        }
        i += 1;
    }
    true
}

fn parse(s: &str) -> Option<Components> {
    let mut c = Components::default();
    let mut rest = s;
    if let Some(i) = rest.find(':') {
        let candidate = &rest[..i];
        let valid = candidate.chars().next().is_some_and(|f| f.is_ascii_alphabetic()) && candidate.chars().all(|x| x.is_ascii_alphanumeric() || "+-.".contains(x));
        if valid && !candidate.contains(['/', '?', '#']) {
            c.scheme = Some(candidate.to_string());
            rest = &rest[i + 1..];
        }
    }
    if let Some(i) = rest.find('#') {
        let f = &rest[i + 1..];
        if !well_formed(f, query_allowed) {
            return None;
        }
        c.fragment = Some(f.to_string());
        rest = &rest[..i];
    }
    if let Some(i) = rest.find('?') {
        let q = &rest[i + 1..];
        if !well_formed(q, query_allowed) {
            return None;
        }
        c.query = Some(q.to_string());
        rest = &rest[..i];
    }
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find('/').unwrap_or(after.len());
        let authority = &after[..end];
        rest = &after[end..];
        let host_part = match authority.rfind('@') {
            Some(at) => {
                let info = &authority[..at];
                let (u, p) = match info.find(':') {
                    Some(k) => (&info[..k], Some(&info[k + 1..])),
                    None => (info, None),
                };
                if !well_formed(u, user_allowed) || p.is_some_and(|p| !well_formed(p, user_allowed)) {
                    return None;
                }
                c.user = Some(u.to_string());
                c.password = p.map(str::to_string);
                &authority[at + 1..]
            }
            None => authority,
        };
        let port_at = if host_part.starts_with('[') { host_part.find(']').and_then(|k| host_part[k..].find(':').map(|j| j + k)) } else { host_part.rfind(':') };
        let host = match port_at {
            Some(k) => {
                let p = &host_part[k + 1..];
                if !p.is_empty() {
                    if !p.chars().all(|x| x.is_ascii_digit()) {
                        return None;
                    }
                    c.port = Some(p.parse().ok()?);
                }
                &host_part[..k]
            }
            None => host_part,
        };
        if !well_formed(host, host_allowed) {
            return None;
        }
        c.host = Some(host.to_string());
    }
    if !well_formed(rest, path_allowed) {
        return None;
    }
    c.path = rest.to_string();
    Some(c)
}

fn compose(c: &Components) -> String {
    let mut out = String::new();
    if let Some(s) = &c.scheme {
        out.push_str(s);
        out.push(':');
    }
    if c.host.is_some() || c.user.is_some() || c.password.is_some() || c.port.is_some() {
        out.push_str("//");
        if let Some(u) = &c.user {
            out.push_str(u);
        }
        if let Some(p) = &c.password {
            out.push(':');
            out.push_str(p);
        }
        if c.user.is_some() || c.password.is_some() {
            out.push('@');
        }
        if let Some(h) = &c.host {
            out.push_str(h);
        }
        if let Some(p) = c.port {
            out.push_str(&format!(":{p}"));
        }
    }
    out.push_str(&c.path);
    if let Some(q) = &c.query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = &c.fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn components(m: &mut Machine, this: Id) -> &mut Components {
    if m.objc.host::<Components>(this).is_none() {
        m.objc.set_host(this, Components::default());
    }
    m.objc.host_mut::<Components>(this).expect("url components")
}

fn opt_string(m: &mut Machine, s: Option<String>) -> Id {
    match s {
        Some(v) => new_autoreleased(m, &v),
        None => NIL,
    }
}

fn opt_arg(m: &mut Machine, s: Id) -> Option<String> {
    if s == NIL {
        None
    } else {
        Some(to_rust(m, s))
    }
}

fn decoded(s: &Option<String>) -> Option<String> {
    s.as_ref().map(|v| unescape_percent(v).unwrap_or_else(|| v.clone()))
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, Components::default());
    m.ret_u32(this);
}

fn init_from(m: &mut Machine, this: Id, text: Option<String>) -> Id {
    match text.and_then(|t| parse(&t)) {
        Some(c) => {
            m.objc.set_host(this, c);
            this
        }
        None => {
            objc::release(m, this);
            NIL
        }
    }
}

fn init_with_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = opt_arg(m, s);
    let r = init_from(m, this, text);
    m.ret_u32(r);
}

fn url_text(m: &mut Machine, url: Id, resolve: bool) -> Option<String> {
    if url == NIL {
        return None;
    }
    let u = if resolve { msg(m, url, "absoluteURL", &[]) } else { url };
    Some(super::url::url_string(m, u))
}

fn init_with_url(m: &mut Machine) {
    let (this, _sel, url, resolve): (Id, Sel, Id, bool) = m.args();
    let text = url_text(m, url, resolve);
    let r = init_from(m, this, text);
    m.ret_u32(r);
}

fn components_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Components::default());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn components_with_string(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let text = opt_arg(m, s);
    let r = init_from(m, o, text);
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn components_with_url(m: &mut Machine) {
    let (cls, _sel, url, resolve): (Class, Sel, Id, bool) = m.args();
    let o = alloc_object(m, cls);
    let text = url_text(m, url, resolve);
    let r = init_from(m, o, text);
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = compose(components(m, this));
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = components(m, this).clone();
    if c.host.is_some() && !c.path.is_empty() && !c.path.starts_with('/') {
        m.ret_u32(NIL);
        return;
    }
    let s = compose(&c);
    let r = autorelease_url(m, &s);
    m.ret_u32(r);
}

fn autorelease_url(m: &mut Machine, s: &str) -> Id {
    let u = super::url::new_url(m, s);
    autorelease(m, u)
}

fn url_relative(m: &mut Machine) {
    let (this, _sel, base): (Id, Sel, Id) = m.args();
    let s = compose(components(m, this));
    let text = new_autoreleased(m, &s);
    let cls = objc::class_named(m, "NSURL");
    let r = msg(m, cls, "URLWithString:relativeToURL:", &[text, base]);
    m.ret_u32(r);
}

macro_rules! decoded_part {
    ($get:ident, $set:ident, $field:ident, $allowed:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let v = decoded(&components(m, this).$field);
            let r = opt_string(m, v);
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, s): (Id, Sel, Id) = m.args();
            let v = opt_arg(m, s).map(|t| encode(&t, $allowed));
            components(m, this).$field = v;
        }
    };
}

macro_rules! encoded_part {
    ($get:ident, $set:ident, $field:ident, $allowed:expr, $what:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let v = components(m, this).$field.clone();
            let r = opt_string(m, v);
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, s): (Id, Sel, Id) = m.args();
            let v = opt_arg(m, s);
            if v.as_deref().is_some_and(|t| !well_formed(t, $allowed)) {
                objc::raise_exception(m, "NSInvalidArgumentException", concat!("invalid characters in ", $what));
            }
            components(m, this).$field = v;
        }
    };
}

decoded_part!(user, set_user, user, user_allowed);
decoded_part!(password, set_password, password, user_allowed);
decoded_part!(host, set_host, host, host_allowed);
decoded_part!(query, set_query, query, query_allowed);
decoded_part!(fragment, set_fragment, fragment, query_allowed);
encoded_part!(encoded_user, set_encoded_user, user, user_allowed, "percentEncodedUser");
encoded_part!(encoded_password, set_encoded_password, password, user_allowed, "percentEncodedPassword");
encoded_part!(encoded_host, set_encoded_host, host, host_allowed, "percentEncodedHost");
encoded_part!(encoded_query, set_encoded_query, query, query_allowed, "percentEncodedQuery");
encoded_part!(encoded_fragment, set_encoded_fragment, fragment, query_allowed, "percentEncodedFragment");

fn scheme(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = components(m, this).scheme.clone();
    let r = opt_string(m, v);
    m.ret_u32(r);
}

fn set_scheme(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let v = opt_arg(m, s);
    let ok = v.as_deref().is_none_or(|t| t.chars().next().is_some_and(|f| f.is_ascii_alphabetic()) && t.chars().all(|x| x.is_ascii_alphanumeric() || "+-.".contains(x)));
    if !ok {
        objc::raise_exception(m, "NSInvalidArgumentException", "invalid characters in scheme");
    }
    components(m, this).scheme = v;
}

fn port(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match components(m, this).port {
        Some(p) => super::number::new_number_autoreleased(m, super::number::NumberData::Int(p as i64)),
        None => NIL,
    };
    m.ret_u32(r);
}

fn set_port(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    let v = if n == NIL { None } else { Some(msg(m, n, "unsignedIntValue", &[])) };
    components(m, this).port = v;
}

fn path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let raw = components(m, this).path.clone();
    let v = unescape_percent(&raw).unwrap_or(raw);
    let r = new_autoreleased(m, &v);
    m.ret_u32(r);
}

fn set_path(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let v = opt_arg(m, s).map(|t| encode(&t, path_allowed)).unwrap_or_default();
    components(m, this).path = v;
}

fn encoded_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = components(m, this).path.clone();
    let r = new_autoreleased(m, &v);
    m.ret_u32(r);
}

fn set_encoded_path(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let v = opt_arg(m, s).unwrap_or_default();
    if !well_formed(&v, path_allowed) {
        objc::raise_exception(m, "NSInvalidArgumentException", "invalid characters in percentEncodedPath");
    }
    components(m, this).path = v;
}

pub fn parse_query_items(query: &str) -> Vec<(String, Option<String>)> {
    query
        .split('&')
        .map(|pair| match pair.find('=') {
            Some(i) => (pair[..i].to_string(), Some(pair[i + 1..].to_string())),
            None => (pair.to_string(), None),
        })
        .collect()
}

fn query_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(q) = components(m, this).query.clone() else {
        m.ret_u32(NIL);
        return;
    };
    let mut items = Vec::new();
    if !q.is_empty() {
        for (name, value) in parse_query_items(&q) {
            let name = unescape_percent(&name).unwrap_or(name);
            let value = value.map(|v| unescape_percent(&v).unwrap_or(v));
            let n = new_autoreleased(m, &name);
            let v = opt_string(m, value);
            let item = new_query_item(m, n, v);
            items.push(autorelease(m, item));
        }
    }
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn set_query_items(m: &mut Machine) {
    let (this, _sel, items): (Id, Sel, Id) = m.args();
    if items == NIL {
        components(m, this).query = None;
        return;
    }
    let list = super::array::items_of(m, items);
    let mut parts = Vec::new();
    for it in list {
        let name = msg(m, it, "name", &[]);
        let value = msg(m, it, "value", &[]);
        let name = if name == NIL { String::new() } else { to_rust(m, name) };
        let mut part = encode(&name, |c| query_allowed(c) && c != '&' && c != '=');
        if value != NIL {
            let v = to_rust(m, value);
            part.push('=');
            part.push_str(&encode(&v, |c| query_allowed(c) && c != '&'));
        }
        parts.push(part);
    }
    components(m, this).query = Some(parts.join("&"));
}

fn copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let c = components(m, this).clone();
    let cls = objc::class_of_receiver(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    m.ret_u32(o);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && m.objc.host::<Components>(other).is_some() && m.objc.host::<Components>(this) == m.objc.host::<Components>(other);
    m.ret_bool(r);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = compose(components(m, this));
    let r = s.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    m.ret_u32(r);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = components(m, this).clone();
    let show = |v: &Option<String>| v.clone().unwrap_or_else(|| "(null)".into());
    let s = format!(
        "<NSURLComponents {this:#x}> {{scheme = {}, user = {}, password = {}, host = {}, port = {}, path = {}, query = {}, fragment = {}}}",
        show(&c.scheme),
        show(&c.user),
        show(&c.password),
        show(&c.host),
        c.port.map(|p| p.to_string()).unwrap_or_else(|| "(null)".into()),
        c.path,
        show(&c.query),
        show(&c.fragment)
    );
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct QueryItem {
    name: Id,
    value: Id,
}

fn copy_or_nil(m: &mut Machine, s: Id) -> Id {
    if s == NIL {
        NIL
    } else {
        msg(m, s, "copy", &[])
    }
}

fn new_query_item(m: &mut Machine, name: Id, value: Id) -> Id {
    let cls = objc::class_named(m, "NSURLQueryItem");
    let o = alloc_object(m, cls);
    let name = copy_or_nil(m, name);
    let value = copy_or_nil(m, value);
    m.objc.set_host(o, QueryItem { name, value });
    o
}

fn item_with_name(m: &mut Machine) {
    let (_cls, _sel, name, value): (Class, Sel, Id, Id) = m.args();
    let o = new_query_item(m, name, value);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn item_init(m: &mut Machine) {
    let (this, _sel, name, value): (Id, Sel, Id, Id) = m.args();
    let name = copy_or_nil(m, name);
    let value = copy_or_nil(m, value);
    m.objc.set_host(this, QueryItem { name, value });
    m.ret_u32(this);
}

fn item_parts(m: &Machine, this: Id) -> (Id, Id) {
    m.objc.host::<QueryItem>(this).map(|q| (q.name, q.value)).unwrap_or((NIL, NIL))
}

fn item_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item_parts(m, this).0;
    m.ret_u32(r);
}

fn item_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = item_parts(m, this).1;
    m.ret_u32(r);
}

fn same_string(m: &mut Machine, a: Id, b: Id) -> bool {
    if a == NIL || b == NIL {
        return a == b;
    }
    msg(m, a, "isEqualToString:", &[b]) & 0xff != 0
}

fn item_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = if other == NIL || m.objc.host::<QueryItem>(other).is_none() {
        false
    } else {
        let (n1, v1) = item_parts(m, this);
        let (n2, v2) = item_parts(m, other);
        same_string(m, n1, n2) && same_string(m, v1, v2)
    };
    m.ret_bool(r);
}

fn item_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (n, v) = item_parts(m, this);
    let hn = if n == NIL { 0 } else { msg(m, n, "hash", &[]) };
    let hv = if v == NIL { 0 } else { msg(m, v, "hash", &[]) };
    m.ret_u32(hn ^ hv.rotate_left(7));
}

fn item_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn item_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (n, v) = item_parts(m, this);
    let n = if n == NIL { "(null)".to_string() } else { to_rust(m, n) };
    let v = if v == NIL { "(null)".to_string() } else { to_rust(m, v) };
    let s = format!("<NSURLQueryItem {this:#x}> {{name = {n}, value = {v}}}");
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn item_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (n, v) = item_parts(m, this);
    objc::release(m, n);
    objc::release(m, v);
    free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct UserActivity {
    activity_type: Id,
    title: Id,
    user_info: Id,
    webpage_url: Id,
    keywords: Id,
    delegate: Id,
    needs_save: bool,
    handoff: bool,
    search: bool,
    public_indexing: bool,
    current: bool,
    valid: bool,
}

fn activity(m: &mut Machine, this: Id) -> &mut UserActivity {
    if m.objc.host::<UserActivity>(this).is_none() {
        m.objc.set_host(this, UserActivity { handoff: true, valid: true, ..Default::default() });
    }
    m.objc.host_mut::<UserActivity>(this).expect("user activity")
}

fn activity_init_with_type(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = copy_or_nil(m, t);
    m.objc.set_host(this, UserActivity { activity_type: t, handoff: true, valid: true, ..Default::default() });
    m.ret_u32(this);
}

macro_rules! activity_object {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = activity(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if $copy { copy_or_nil(m, v) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut activity(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

macro_rules! activity_flag {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = activity(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            activity(m, this).$field = v;
        }
    };
}

activity_object!(activity_title, activity_set_title, title, true);
activity_object!(activity_user_info, activity_set_user_info, user_info, true);
activity_object!(activity_webpage_url, activity_set_webpage_url, webpage_url, true);
activity_object!(activity_keywords, activity_set_keywords, keywords, true);
activity_flag!(activity_needs_save, activity_set_needs_save, needs_save);
activity_flag!(activity_handoff, activity_set_handoff, handoff);
activity_flag!(activity_search, activity_set_search, search);
activity_flag!(activity_public, activity_set_public, public_indexing);

fn activity_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = activity(m, this).activity_type;
    m.ret_u32(r);
}

fn activity_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = activity(m, this).delegate;
    m.ret_u32(r);
}

fn activity_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    activity(m, this).delegate = d;
}

fn activity_add_user_info(m: &mut Machine) {
    let (this, _sel, entries): (Id, Sel, Id) = m.args();
    let current = activity(m, this).user_info;
    let merged = if current == NIL {
        super::dictionary::new_mutable_dict(m, &[])
    } else {
        msg(m, current, "mutableCopy", &[])
    };
    if entries != NIL {
        msg(m, merged, "addEntriesFromDictionary:", &[entries]);
    }
    let copy = msg(m, merged, "copy", &[]);
    objc::release(m, merged);
    let old = std::mem::replace(&mut activity(m, this).user_info, copy);
    objc::release(m, old);
}

fn activity_become_current(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if !activity(m, this).valid {
        return;
    }
    let previous = m.fw.foundation.current_activity;
    if previous != NIL && previous != this {
        activity(m, previous).current = false;
        objc::release(m, previous);
    }
    if previous != this {
        objc::retain(m, this);
        m.fw.foundation.current_activity = this;
    }
    activity(m, this).current = true;
}

fn resign(m: &mut Machine, this: Id) {
    activity(m, this).current = false;
    if m.fw.foundation.current_activity == this {
        m.fw.foundation.current_activity = NIL;
        objc::release(m, this);
    }
}

fn activity_resign_current(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    resign(m, this);
}

fn activity_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    activity(m, this).valid = false;
    resign(m, this);
}

fn activity_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(a) = m.objc.host::<UserActivity>(this) {
        let all = [a.activity_type, a.title, a.user_info, a.webpage_url, a.keywords];
        super::util::release_all(m, &all);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSURLComponents",
        superclass: Some("NSObject"),
        class_methods: &[
            ("new", components_new),
            ("componentsWithString:", components_with_string),
            ("componentsWithURL:resolvingAgainstBaseURL:", components_with_url),
        ],
        instance_methods: &[
            ("init", init),
            ("initWithString:", init_with_string),
            ("initWithURL:resolvingAgainstBaseURL:", init_with_url),
            ("URL", url),
            ("URLRelativeToURL:", url_relative),
            ("string", string),
            ("scheme", scheme),
            ("setScheme:", set_scheme),
            ("user", user),
            ("setUser:", set_user),
            ("password", password),
            ("setPassword:", set_password),
            ("host", host),
            ("setHost:", set_host),
            ("port", port),
            ("setPort:", set_port),
            ("path", path),
            ("setPath:", set_path),
            ("query", query),
            ("setQuery:", set_query),
            ("fragment", fragment),
            ("setFragment:", set_fragment),
            ("percentEncodedUser", encoded_user),
            ("setPercentEncodedUser:", set_encoded_user),
            ("percentEncodedPassword", encoded_password),
            ("setPercentEncodedPassword:", set_encoded_password),
            ("percentEncodedHost", encoded_host),
            ("setPercentEncodedHost:", set_encoded_host),
            ("percentEncodedPath", encoded_path),
            ("setPercentEncodedPath:", set_encoded_path),
            ("percentEncodedQuery", encoded_query),
            ("setPercentEncodedQuery:", set_encoded_query),
            ("percentEncodedFragment", encoded_fragment),
            ("setPercentEncodedFragment:", set_encoded_fragment),
            ("queryItems", query_items),
            ("setQueryItems:", set_query_items),
            ("copyWithZone:", copy),
            ("isEqual:", is_equal),
            ("hash", hash),
            ("description", description),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "NSURLQueryItem",
        superclass: Some("NSObject"),
        class_methods: &[("queryItemWithName:value:", item_with_name)],
        instance_methods: &[
            ("initWithName:value:", item_init),
            ("name", item_name),
            ("value", item_value),
            ("isEqual:", item_is_equal),
            ("hash", item_hash),
            ("copyWithZone:", item_copy),
            ("description", item_description),
            ("dealloc", item_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSUserActivity",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithActivityType:", activity_init_with_type),
            ("activityType", activity_type),
            ("title", activity_title),
            ("setTitle:", activity_set_title),
            ("userInfo", activity_user_info),
            ("setUserInfo:", activity_set_user_info),
            ("addUserInfoEntriesFromDictionary:", activity_add_user_info),
            ("webpageURL", activity_webpage_url),
            ("setWebpageURL:", activity_set_webpage_url),
            ("keywords", activity_keywords),
            ("setKeywords:", activity_set_keywords),
            ("delegate", activity_delegate),
            ("setDelegate:", activity_set_delegate),
            ("needsSave", activity_needs_save),
            ("setNeedsSave:", activity_set_needs_save),
            ("isEligibleForHandoff", activity_handoff),
            ("setEligibleForHandoff:", activity_set_handoff),
            ("isEligibleForSearch", activity_search),
            ("setEligibleForSearch:", activity_set_search),
            ("isEligibleForPublicIndexing", activity_public),
            ("setEligibleForPublicIndexing:", activity_set_public),
            ("becomeCurrent", activity_become_current),
            ("resignCurrent", activity_resign_current),
            ("invalidate", activity_invalidate),
            ("dealloc", activity_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_composes_full_url() {
        let c = parse("https://user:pw@example.com:8080/a/b?x=1&y#frag").expect("parse");
        assert_eq!(c.scheme.as_deref(), Some("https"));
        assert_eq!(c.user.as_deref(), Some("user"));
        assert_eq!(c.password.as_deref(), Some("pw"));
        assert_eq!(c.host.as_deref(), Some("example.com"));
        assert_eq!(c.port, Some(8080));
        assert_eq!(c.path, "/a/b");
        assert_eq!(c.query.as_deref(), Some("x=1&y"));
        assert_eq!(c.fragment.as_deref(), Some("frag"));
        assert_eq!(compose(&c), "https://user:pw@example.com:8080/a/b?x=1&y#frag");
    }

    #[test]
    fn rejects_invalid_characters() {
        assert!(parse("http://example.com/a b").is_none());
        assert!(parse("http://example.com/%zz").is_none());
    }

    #[test]
    fn splits_query_items() {
        let items = parse_query_items("a=1&b&c=x=y");
        assert_eq!(items, vec![("a".into(), Some("1".into())), ("b".into(), None), ("c".into(), Some("x=y".into()))]);
    }

    #[test]
    fn encodes_reserved_characters() {
        assert_eq!(encode("a b&c", |c| query_allowed(c) && c != '&'), "a%20b%26c");
        assert_eq!(encode("é", path_allowed), "%C3%A9");
    }
}

use super::string::{get_or_constant, new_autoreleased, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Cookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    expires: Option<f64>,
    secure: bool,
    http_only: bool,
    version: u32,
    comment: Option<String>,
    props: Id,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Space {
    host: String,
    port: i32,
    protocol: String,
    realm: Option<String>,
    method: String,
    proxy: Option<String>,
    #[serde(default)]
    trust: Id,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Credential {
    user: String,
    password: Option<String>,
    persistence: u32,
    #[serde(default)]
    trust: Id,
    #[serde(default)]
    identity: Id,
    #[serde(default)]
    certificates: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    cookie_storage: Id,
    cookies: Vec<Id>,
    accept_policy: u32,
    credential_storage: Id,
    credentials: Vec<(Id, Vec<Id>, Id)>,
}

pub const PERSISTENCE_FOR_SESSION: u32 = 1;

const KEYS: &[(&str, &str)] = &[
    ("_NSHTTPCookieName", "Name"),
    ("_NSHTTPCookieValue", "Value"),
    ("_NSHTTPCookieDomain", "Domain"),
    ("_NSHTTPCookiePath", "Path"),
    ("_NSHTTPCookieExpires", "Expires"),
    ("_NSHTTPCookieSecure", "Secure"),
    ("_NSHTTPCookieVersion", "Version"),
    ("_NSHTTPCookieComment", "Comment"),
    ("_NSHTTPCookieCommentURL", "CommentURL"),
    ("_NSHTTPCookieDiscard", "Discard"),
    ("_NSHTTPCookieMaximumAge", "Max-Age"),
    ("_NSHTTPCookieOriginURL", "OriginURL"),
    ("_NSHTTPCookiePort", "Port"),
];

fn str_val(m: &mut Machine, d: Id, key: &str) -> Option<String> {
    let v = super::dictionary::get_str(m, d, key);
    if v == NIL {
        return None;
    }
    let s = msg(m, v, "description", &[]);
    Some(to_rust(m, s))
}

fn cookie_from_props(m: &mut Machine, props: Id) -> Option<Cookie> {
    let name = str_val(m, props, "Name")?;
    let value = str_val(m, props, "Value")?;
    let path = str_val(m, props, "Path").unwrap_or_else(|| "/".into());
    let origin = super::dictionary::get_str(m, props, "OriginURL");
    let domain = match str_val(m, props, "Domain") {
        Some(d) => d,
        None if origin != NIL => {
            let u = if objc::is_kind_of(m, origin, "NSURL") { origin } else { msg_class_url(m, origin) };
            let h = msg(m, u, "host", &[]);
            if h == NIL {
                return None;
            }
            to_rust(m, h)
        }
        None => return None,
    };
    let exp = super::dictionary::get_str(m, props, "Expires");
    let max_age = str_val(m, props, "Max-Age").and_then(|s| s.trim().parse::<f64>().ok());
    let expires = if let Some(a) = max_age {
        Some(super::date::now_reference() + a)
    } else if exp != NIL && objc::is_kind_of(m, exp, "NSDate") {
        Some(super::date::interval_of(m, exp))
    } else if exp != NIL {
        let t = msg(m, exp, "description", &[]);
        let t = to_rust(m, t);
        parse_http_date(&t)
    } else {
        None
    };
    let discard = str_val(m, props, "Discard").is_some_and(|s| s.eq_ignore_ascii_case("TRUE"));
    let secure = str_val(m, props, "Secure").is_some_and(|s| !s.eq_ignore_ascii_case("FALSE") && !s.is_empty());
    let version = str_val(m, props, "Version").and_then(|v| v.parse().ok()).unwrap_or(0);
    let comment = str_val(m, props, "Comment");
    let http_only = str_val(m, props, "HttpOnly").is_some();
    let props = msg(m, props, "copy", &[]);
    Some(Cookie { name, value, domain, path, expires: if discard { None } else { expires }, secure, http_only, version, comment, props })
}

fn msg_class_url(m: &mut Machine, s: Id) -> Id {
    let cls = objc::class_named(m, "NSURL");
    msg(m, cls, "URLWithString:", &[s])
}

fn parse_http_date(s: &str) -> Option<f64> {
    let s = s.trim();
    let fmts = ["%a, %d %b %Y %H:%M:%S GMT", "%a, %d-%b-%Y %H:%M:%S GMT", "%A, %d-%b-%y %H:%M:%S GMT", "%a %b %e %H:%M:%S %Y"];
    for f in fmts {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(s, f) {
            return Some(t.and_utc().timestamp() as f64 - 978_307_200.0);
        }
    }
    None
}

fn new_cookie(m: &mut Machine, cls: Class, c: Cookie) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    o
}

fn cookie(m: &Machine, this: Id) -> Cookie {
    m.objc.host::<Cookie>(this).cloned().unwrap_or_default()
}

fn cookie_with_props(m: &mut Machine) {
    let (cls, _sel, props): (Class, Sel, Id) = m.args();
    let r = match cookie_from_props(m, props) {
        Some(c) => {
            let o = new_cookie(m, cls, c);
            autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn cookie_init_props(m: &mut Machine) {
    let (this, _sel, props): (Id, Sel, Id) = m.args();
    match cookie_from_props(m, props) {
        Some(c) => {
            m.objc.set_host(this, c);
            m.ret_u32(this);
        }
        None => {
            objc::release(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn parse_set_cookie(m: &mut Machine, header: &str, host: &str, url_path: &str) -> Vec<Cookie> {
    let mut out = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    for piece in header.split(',') {
        let looks_like_date_tail = parts.last().is_some_and(|p: &String| {
            let l = p.to_ascii_lowercase();
            l.contains("expires=") && !l.contains(" gmt") && piece.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit())
        });
        if looks_like_date_tail {
            if let Some(last) = parts.last_mut() {
                last.push(',');
                last.push_str(piece);
            }
        } else {
            parts.push(piece.to_string());
        }
    }
    for p in parts {
        let mut fields = p.split(';');
        let Some(first) = fields.next() else { continue };
        let Some((name, value)) = first.split_once('=') else { continue };
        let dir = match url_path.rfind('/') {
            Some(0) | None => "/".to_string(),
            Some(i) => url_path[..i].to_string(),
        };
        let mut c = Cookie { name: name.trim().into(), value: value.trim().into(), domain: host.to_string(), path: dir, ..Default::default() };
        for f in fields {
            let (k, v) = f.split_once('=').map(|(a, b)| (a.trim().to_ascii_lowercase(), b.trim().to_string())).unwrap_or((f.trim().to_ascii_lowercase(), String::new()));
            match k.as_str() {
                "domain" => c.domain = if v.starts_with('.') { v } else { format!(".{v}") },
                "path" => c.path = v,
                "expires" => c.expires = parse_http_date(&v),
                "max-age" => c.expires = v.parse::<f64>().ok().map(|a| super::date::now_reference() + a),
                "secure" => c.secure = true,
                "httponly" => c.http_only = true,
                "comment" => c.comment = Some(v),
                "version" => c.version = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        let props = props_dict(m, &c);
        c.props = props;
        out.push(c);
    }
    out
}

fn props_dict(m: &mut Machine, c: &Cookie) -> Id {
    let mut pairs = Vec::new();
    for (k, v) in [("Name", Some(c.name.clone())), ("Value", Some(c.value.clone())), ("Domain", Some(c.domain.clone())), ("Path", Some(c.path.clone())), ("Comment", c.comment.clone())] {
        if let Some(v) = v {
            let k = get_or_constant(m, k);
            let v = new_autoreleased(m, &v);
            pairs.push((k, v));
        }
    }
    if let Some(e) = c.expires {
        let k = get_or_constant(m, "Expires");
        let d = super::date::new_date(m, e);
        let d = autorelease(m, d);
        pairs.push((k, d));
    }
    if c.secure {
        let k = get_or_constant(m, "Secure");
        let v = get_or_constant(m, "TRUE");
        pairs.push((k, v));
    }
    super::dictionary::new_dict(m, &pairs)
}

fn cookies_from_headers(m: &mut Machine) {
    let (cls, _sel, headers, url): (Class, Sel, Id, Id) = m.args();
    let host_id = msg(m, url, "host", &[]);
    let host = if host_id == NIL { String::new() } else { to_rust(m, host_id) };
    let path_id = msg(m, url, "path", &[]);
    let path = if path_id == NIL { "/".to_string() } else { to_rust(m, path_id) };
    let mut list = Vec::new();
    for (k, v) in super::dictionary::entries(m, headers) {
        let key = to_rust(m, k);
        if key.eq_ignore_ascii_case("Set-Cookie") {
            let val = to_rust(m, v);
            for c in parse_set_cookie(m, &val, &host, &path) {
                let o = new_cookie(m, cls, c);
                list.push(autorelease(m, o));
            }
        }
    }
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn header_fields_with_cookies(m: &mut Machine) {
    let (_cls, _sel, list): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, list);
    let pairs: Vec<String> = items.iter().map(|c| cookie(m, *c)).map(|c| format!("{}={}", c.name, c.value)).collect();
    let r = if pairs.is_empty() {
        super::dictionary::new_dict(m, &[])
    } else {
        let k = get_or_constant(m, "Cookie");
        let v = new_autoreleased(m, &pairs.join("; "));
        super::dictionary::new_dict(m, &[(k, v)])
    };
    let r = autorelease(m, r);
    m.ret_u32(r);
}

macro_rules! cookie_str {
    ($fname:ident, $field:ident) => {
        fn $fname(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let v = cookie(m, this).$field;
            let r = new_autoreleased(m, &v);
            m.ret_u32(r);
        }
    };
}

cookie_str!(cookie_name, name);
cookie_str!(cookie_value, value);
cookie_str!(cookie_domain, domain);
cookie_str!(cookie_path, path);

fn cookie_expires(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match cookie(m, this).expires {
        Some(t) => {
            let d = super::date::new_date(m, t);
            autorelease(m, d)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn cookie_secure(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_bool(cookie(m, this).secure);
}

fn cookie_http_only(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_bool(cookie(m, this).http_only);
}

fn cookie_session(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_bool(cookie(m, this).expires.is_none());
}

fn cookie_version(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(cookie(m, this).version);
}

fn cookie_comment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match cookie(m, this).comment {
        Some(c) => new_autoreleased(m, &c),
        None => NIL,
    };
    m.ret_u32(r);
}

fn cookie_properties(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = cookie(m, this);
    let r = if c.props != NIL { c.props } else { NIL };
    m.ret_u32(r);
}

fn cookie_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = cookie(m, this).props;
    objc::release(m, p);
    free_object(m, this);
}

fn storage_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.netobj.cookie_storage == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.netobj.cookie_storage = o;
    }
    let r = m.fw.foundation.netobj.cookie_storage;
    m.ret_u32(r);
}

fn expired(m: &Machine, c: Id) -> bool {
    cookie(m, c).expires.is_some_and(|e| e < super::date::now_reference())
}

fn store_cookie(m: &mut Machine, c: Id) {
    if m.fw.foundation.netobj.accept_policy == 1 {
        return;
    }
    let new = cookie(m, c);
    let mut remove = Vec::new();
    for o in &m.fw.foundation.netobj.cookies {
        let x = cookie(m, *o);
        if x.name == new.name && x.domain.eq_ignore_ascii_case(&new.domain) && x.path == new.path {
            remove.push(*o);
        }
    }
    for o in remove {
        m.fw.foundation.netobj.cookies.retain(|x| *x != o);
        objc::release(m, o);
    }
    if !expired(m, c) {
        let c = objc::retain(m, c);
        m.fw.foundation.netobj.cookies.push(c);
    }
}

fn storage_cookies(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let list: Vec<Id> = m.fw.foundation.netobj.cookies.iter().copied().filter(|c| !expired(m, *c)).collect();
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn domain_matches(cookie_domain: &str, host: &str) -> bool {
    let d = cookie_domain.to_ascii_lowercase();
    let h = host.to_ascii_lowercase();
    if let Some(bare) = d.strip_prefix('.') {
        h == bare || h.ends_with(&d)
    } else {
        h == d
    }
}

fn storage_cookies_for_url(m: &mut Machine) {
    let (_this, _sel, url): (Id, Sel, Id) = m.args();
    let host_id = msg(m, url, "host", &[]);
    let host = if host_id == NIL { String::new() } else { to_rust(m, host_id) };
    let path_id = msg(m, url, "path", &[]);
    let path = if path_id == NIL { "/".to_string() } else { to_rust(m, path_id) };
    let scheme_id = msg(m, url, "scheme", &[]);
    let secure = scheme_id != NIL && to_rust(m, scheme_id).eq_ignore_ascii_case("https");
    let all = m.fw.foundation.netobj.cookies.clone();
    let list: Vec<Id> = all
        .into_iter()
        .filter(|c| {
            let x = cookie(m, *c);
            !expired(m, *c) && domain_matches(&x.domain, &host) && path.starts_with(&x.path) && (!x.secure || secure)
        })
        .collect();
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn storage_set_cookie(m: &mut Machine) {
    let (_this, _sel, c): (Id, Sel, Id) = m.args();
    store_cookie(m, c);
}

fn storage_set_cookies(m: &mut Machine) {
    let (_this, _sel, list, _url, _main): (Id, Sel, Id, Id, Id) = m.args();
    for c in super::array::items_of(m, list) {
        store_cookie(m, c);
    }
}

fn storage_delete(m: &mut Machine) {
    let (_this, _sel, c): (Id, Sel, Id) = m.args();
    let had = m.fw.foundation.netobj.cookies.contains(&c);
    m.fw.foundation.netobj.cookies.retain(|x| *x != c);
    if had {
        objc::release(m, c);
    }
}

fn storage_policy(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.foundation.netobj.accept_policy;
    m.ret_u32(r);
}

fn storage_set_policy(m: &mut Machine) {
    let (_this, _sel, p): (Id, Sel, u32) = m.args();
    m.fw.foundation.netobj.accept_policy = p;
}

fn credential(m: &Machine, this: Id) -> Credential {
    m.objc.host::<Credential>(this).cloned().unwrap_or_default()
}

pub struct CredentialInfo {
    pub user: String,
    pub password: Option<String>,
    pub persistence: u32,
    pub trust: Id,
    pub identity: Id,
}

pub fn credential_info(m: &Machine, cred: Id) -> Option<CredentialInfo> {
    m.objc.host::<Credential>(cred).map(|c| CredentialInfo { user: c.user.clone(), password: c.password.clone(), persistence: c.persistence, trust: c.trust, identity: c.identity })
}

fn identity_credential(m: &mut Machine, o: Id, identity: Id, certificates: Id, persistence: u32) {
    let identity = objc::retain(m, identity);
    let certificates = if certificates == NIL { NIL } else { msg(m, certificates, "copy", &[]) };
    m.objc.set_host(o, Credential { persistence, identity, certificates, ..Default::default() });
}

fn cred_init_identity(m: &mut Machine) {
    let (this, _sel, identity, certificates, persistence): (Id, Sel, Id, Id, u32) = m.args();
    identity_credential(m, this, identity, certificates, persistence);
    m.ret_u32(this);
}

fn cred_with_identity(m: &mut Machine) {
    let (cls, _sel, identity, certificates, persistence): (Class, Sel, Id, Id, u32) = m.args();
    let o = alloc_object(m, cls);
    identity_credential(m, o, identity, certificates, persistence);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn cred_identity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(credential(m, this).identity);
}

fn cred_certificates(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(credential(m, this).certificates);
}

fn cred_init(m: &mut Machine) {
    let (this, _sel, user, pass, persistence): (Id, Sel, Id, Id, u32) = m.args();
    let user = if user == NIL { String::new() } else { to_rust(m, user) };
    let password = if pass == NIL { None } else { Some(to_rust(m, pass)) };
    m.objc.set_host(this, Credential { user, password, persistence, trust: NIL, ..Default::default() });
    m.ret_u32(this);
}

fn cred_init_trust(m: &mut Machine) {
    let (this, _sel, trust): (Id, Sel, Id) = m.args();
    let trust = objc::retain(m, trust);
    m.objc.set_host(this, Credential { user: String::new(), password: None, persistence: PERSISTENCE_FOR_SESSION, trust, ..Default::default() });
    m.ret_u32(this);
}

fn cred_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = credential(m, this);
    super::util::release_all(m, &[c.trust, c.identity, c.certificates]);
    free_object(m, this);
}

fn cred_with(m: &mut Machine) {
    let (cls, _sel, user, pass, persistence): (Class, Sel, Id, Id, u32) = m.args();
    let o = alloc_object(m, cls);
    let user = if user == NIL { String::new() } else { to_rust(m, user) };
    let password = if pass == NIL { None } else { Some(to_rust(m, pass)) };
    m.objc.set_host(o, Credential { user, password, persistence, trust: NIL, ..Default::default() });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn cred_user(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let u = credential(m, this).user;
    let r = new_autoreleased(m, &u);
    m.ret_u32(r);
}

fn cred_password(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match credential(m, this).password {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn cred_has_password(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_bool(credential(m, this).password.is_some());
}

fn cred_persistence(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(credential(m, this).persistence);
}

fn cred_for_trust(m: &mut Machine) {
    let (cls, _sel, trust): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let trust = objc::retain(m, trust);
    m.objc.set_host(o, Credential { user: String::new(), password: None, persistence: PERSISTENCE_FOR_SESSION, trust, ..Default::default() });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

pub fn new_space(m: &mut Machine, host: &str, port: i32, protocol: &str, realm: Option<String>, method: &str, trust: Id) -> Id {
    let cls = objc::class_named(m, "NSURLProtectionSpace");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Space { host: host.to_string(), port, protocol: protocol.to_string(), realm, method: method.to_string(), proxy: None, trust });
    o
}

fn space_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = m.objc.host::<Space>(this).map(|s| s.trust).unwrap_or(NIL);
    objc::release(m, t);
    free_object(m, this);
}

fn space(m: &Machine, this: Id) -> Space {
    m.objc.host::<Space>(this).cloned().unwrap_or_default()
}

fn opt_str(m: &mut Machine, s: Id) -> Option<String> {
    if s == NIL {
        None
    } else {
        Some(to_rust(m, s))
    }
}

fn space_init(m: &mut Machine) {
    let (this, _sel, host, port, protocol, realm, method): (Id, Sel, Id, i32, Id, Id, Id) = m.args();
    let s = Space {
        host: opt_str(m, host).unwrap_or_default(),
        port,
        protocol: opt_str(m, protocol).unwrap_or_default(),
        realm: opt_str(m, realm),
        method: opt_str(m, method).unwrap_or_else(|| "NSURLAuthenticationMethodDefault".into()),
        proxy: None,
        trust: NIL,
    };
    m.objc.set_host(this, s);
    m.ret_u32(this);
}

fn space_init_proxy(m: &mut Machine) {
    let (this, _sel, host, port, kind, realm, method): (Id, Sel, Id, i32, Id, Id, Id) = m.args();
    let s = Space {
        host: opt_str(m, host).unwrap_or_default(),
        port,
        protocol: String::new(),
        realm: opt_str(m, realm),
        method: opt_str(m, method).unwrap_or_else(|| "NSURLAuthenticationMethodDefault".into()),
        proxy: Some(opt_str(m, kind).unwrap_or_default()),
        trust: NIL,
    };
    m.objc.set_host(this, s);
    m.ret_u32(this);
}

fn space_host(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = space(m, this).host;
    let r = new_autoreleased(m, &v);
    m.ret_u32(r);
}

fn space_port(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_i32(space(m, this).port);
}

fn space_protocol(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = space(m, this);
    let r = if s.proxy.is_some() { NIL } else { new_autoreleased(m, &s.protocol) };
    m.ret_u32(r);
}

fn space_realm(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match space(m, this).realm {
        Some(v) => new_autoreleased(m, &v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn space_method(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = space(m, this).method;
    let r = get_or_constant(m, &v);
    m.ret_u32(r);
}

fn space_server_trust(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = space(m, this).trust;
    m.ret_u32(t);
}

fn space_is_proxy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_bool(space(m, this).proxy.is_some());
}

fn space_proxy_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match space(m, this).proxy {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn space_secure(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = space(m, this);
    let r = s.protocol.eq_ignore_ascii_case("https") || s.proxy.as_deref().is_some_and(|p| p.eq_ignore_ascii_case("HTTPS"));
    m.ret_bool(r);
}

fn same_space(a: &Space, b: &Space) -> bool {
    a.host.eq_ignore_ascii_case(&b.host) && a.port == b.port && a.protocol.eq_ignore_ascii_case(&b.protocol) && a.realm == b.realm && a.method == b.method && a.proxy == b.proxy
}

fn space_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && m.objc.host::<Space>(other).is_some() && same_space(&space(m, this), &space(m, other));
    m.ret_bool(r);
}

fn space_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = space(m, this);
    let r = super::string::hash_str(&format!("{}:{}:{}", s.host.to_ascii_lowercase(), s.port, s.protocol));
    m.ret_u32(r);
}

fn space_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn cred_storage_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.netobj.credential_storage == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.netobj.credential_storage = o;
    }
    let r = m.fw.foundation.netobj.credential_storage;
    m.ret_u32(r);
}

fn entry_index(m: &Machine, sp: Id) -> Option<usize> {
    let s = space(m, sp);
    m.fw.foundation.netobj.credentials.iter().position(|(k, _, _)| same_space(&space(m, *k), &s))
}

fn ensure_entry(m: &mut Machine, sp: Id) -> usize {
    if let Some(i) = entry_index(m, sp) {
        return i;
    }
    let sp = objc::retain(m, sp);
    m.fw.foundation.netobj.credentials.push((sp, Vec::new(), NIL));
    m.fw.foundation.netobj.credentials.len() - 1
}

fn creds_dict(m: &mut Machine, list: &[Id]) -> Id {
    let pairs: Vec<(Id, Id)> = list
        .iter()
        .map(|c| {
            let u = credential(m, *c).user;
            (new_autoreleased(m, &u), *c)
        })
        .collect();
    let d = super::dictionary::new_dict(m, &pairs);
    autorelease(m, d)
}

fn cs_credentials_for(m: &mut Machine) {
    let (_this, _sel, sp): (Id, Sel, Id) = m.args();
    let r = match entry_index(m, sp) {
        Some(i) => {
            let list = m.fw.foundation.netobj.credentials[i].1.clone();
            creds_dict(m, &list)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn cs_all(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let entries = m.fw.foundation.netobj.credentials.clone();
    let pairs: Vec<(Id, Id)> = entries.iter().map(|(sp, list, _)| (*sp, creds_dict(m, list))).collect();
    let d = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn put_credential(m: &mut Machine, cred: Id, sp: Id) -> usize {
    let i = ensure_entry(m, sp);
    let user = credential(m, cred).user;
    let old: Vec<Id> = m.fw.foundation.netobj.credentials[i].1.iter().copied().filter(|c| credential(m, *c).user == user).collect();
    for o in old {
        m.fw.foundation.netobj.credentials[i].1.retain(|x| *x != o);
        objc::release(m, o);
    }
    if credential(m, cred).persistence != 0 {
        let c = objc::retain(m, cred);
        m.fw.foundation.netobj.credentials[i].1.push(c);
    }
    i
}

fn cs_set(m: &mut Machine) {
    let (_this, _sel, cred, sp): (Id, Sel, Id, Id) = m.args();
    put_credential(m, cred, sp);
}

fn cs_remove(m: &mut Machine) {
    let (_this, _sel, cred, sp): (Id, Sel, Id, Id) = m.args();
    if let Some(i) = entry_index(m, sp) {
        let user = credential(m, cred).user;
        let old: Vec<Id> = m.fw.foundation.netobj.credentials[i].1.iter().copied().filter(|c| credential(m, *c).user == user).collect();
        for o in old {
            m.fw.foundation.netobj.credentials[i].1.retain(|x| *x != o);
            if m.fw.foundation.netobj.credentials[i].2 == o {
                m.fw.foundation.netobj.credentials[i].2 = NIL;
            }
            objc::release(m, o);
        }
    }
}

fn cs_default(m: &mut Machine) {
    let (_this, _sel, sp): (Id, Sel, Id) = m.args();
    let r = entry_index(m, sp).map(|i| m.fw.foundation.netobj.credentials[i].2).unwrap_or(NIL);
    m.ret_u32(r);
}

fn cs_set_default(m: &mut Machine) {
    let (_this, _sel, cred, sp): (Id, Sel, Id, Id) = m.args();
    let i = put_credential(m, cred, sp);
    if m.fw.foundation.netobj.credentials[i].1.contains(&cred) {
        m.fw.foundation.netobj.credentials[i].2 = cred;
    }
}

fn key_data(m: &mut Machine, name: &str) -> GuestPtr {
    let v = KEYS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v).unwrap_or("");
    let s = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, s);
    c
}

macro_rules! key_fn {
    ($f:ident, $name:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            key_data(m, $name)
        }
    };
}

key_fn!(k_name, "_NSHTTPCookieName");
key_fn!(k_value, "_NSHTTPCookieValue");
key_fn!(k_domain, "_NSHTTPCookieDomain");
key_fn!(k_path, "_NSHTTPCookiePath");
key_fn!(k_expires, "_NSHTTPCookieExpires");
key_fn!(k_secure, "_NSHTTPCookieSecure");
key_fn!(k_version, "_NSHTTPCookieVersion");
key_fn!(k_comment, "_NSHTTPCookieComment");
key_fn!(k_comment_url, "_NSHTTPCookieCommentURL");
key_fn!(k_discard, "_NSHTTPCookieDiscard");
key_fn!(k_max_age, "_NSHTTPCookieMaximumAge");
key_fn!(k_origin, "_NSHTTPCookieOriginURL");
key_fn!(k_port, "_NSHTTPCookiePort");

fn const_cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! const_fn {
    ($f:ident, $s:expr) => {
        fn $f(m: &mut Machine) -> GuestPtr {
            const_cell(m, $s)
        }
    };
}

const_fn!(auth_default, "NSURLAuthenticationMethodDefault");
const_fn!(auth_basic, "NSURLAuthenticationMethodHTTPBasic");
const_fn!(auth_digest, "NSURLAuthenticationMethodHTTPDigest");
const_fn!(auth_form, "NSURLAuthenticationMethodHTMLForm");
const_fn!(auth_ntlm, "NSURLAuthenticationMethodNTLM");
const_fn!(auth_negotiate, "NSURLAuthenticationMethodNegotiate");
const_fn!(auth_client_cert, "NSURLAuthenticationMethodClientCertificate");
const_fn!(auth_server_trust, "NSURLAuthenticationMethodServerTrust");
const_fn!(proxy_http, "HTTP");
const_fn!(proxy_https, "HTTPS");
const_fn!(proxy_ftp, "FTP");
const_fn!(proxy_socks, "SOCKS");
const_fn!(cookies_changed, "NSHTTPCookieManagerCookiesChangedNotification");
const_fn!(policy_changed, "NSHTTPCookieManagerAcceptPolicyChangedNotification");
const_fn!(cred_changed, "NSURLCredentialStorageChangedNotification");

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSHTTPCookieName", k_name),
    ("_NSHTTPCookieValue", k_value),
    ("_NSHTTPCookieDomain", k_domain),
    ("_NSHTTPCookiePath", k_path),
    ("_NSHTTPCookieExpires", k_expires),
    ("_NSHTTPCookieSecure", k_secure),
    ("_NSHTTPCookieVersion", k_version),
    ("_NSHTTPCookieComment", k_comment),
    ("_NSHTTPCookieCommentURL", k_comment_url),
    ("_NSHTTPCookieDiscard", k_discard),
    ("_NSHTTPCookieMaximumAge", k_max_age),
    ("_NSHTTPCookieOriginURL", k_origin),
    ("_NSHTTPCookiePort", k_port),
    ("_NSURLAuthenticationMethodDefault", auth_default),
    ("_NSURLAuthenticationMethodHTTPBasic", auth_basic),
    ("_NSURLAuthenticationMethodHTTPDigest", auth_digest),
    ("_NSURLAuthenticationMethodHTMLForm", auth_form),
    ("_NSURLAuthenticationMethodNTLM", auth_ntlm),
    ("_NSURLAuthenticationMethodNegotiate", auth_negotiate),
    ("_NSURLAuthenticationMethodClientCertificate", auth_client_cert),
    ("_NSURLAuthenticationMethodServerTrust", auth_server_trust),
    ("_NSURLProtectionSpaceHTTPProxy", proxy_http),
    ("_NSURLProtectionSpaceHTTPSProxy", proxy_https),
    ("_NSURLProtectionSpaceFTPProxy", proxy_ftp),
    ("_NSURLProtectionSpaceSOCKSProxy", proxy_socks),
    ("_NSHTTPCookieManagerCookiesChangedNotification", cookies_changed),
    ("_NSHTTPCookieManagerAcceptPolicyChangedNotification", policy_changed),
    ("_NSURLCredentialStorageChangedNotification", cred_changed),
];

#[derive(serde::Serialize, serde::Deserialize)]
struct Challenge {
    space: Id,
    credential: Id,
    failures: u32,
    response: Id,
    error: Id,
    sender: Id,
}

fn challenge_init(m: &mut Machine) {
    let (this, _sel, space, cred, failures, response, error, sender): (Id, Sel, Id, Id, u32, Id, Id, Id) = m.args();
    let space = objc::retain(m, space);
    let credential = objc::retain(m, cred);
    let response = objc::retain(m, response);
    let error = objc::retain(m, error);
    let sender = objc::retain(m, sender);
    m.objc.set_host(this, Challenge { space, credential, failures, response, error, sender });
    m.ret_u32(this);
}

pub fn new_challenge(m: &mut Machine, space: Id, credential: Id, failures: u32, response: Id, error: Id, sender: Id) -> Id {
    let cls = objc::class_named(m, "NSURLAuthenticationChallenge");
    let o = alloc_object(m, cls);
    for x in [space, credential, response, error, sender] {
        objc::retain(m, x);
    }
    m.objc.set_host(o, Challenge { space, credential, failures, response, error, sender });
    o
}

pub fn challenge_parts(m: &Machine, challenge: Id) -> Option<(Id, Id, u32)> {
    m.objc.host::<Challenge>(challenge).map(|c| (c.space, c.credential, c.failures))
}

fn challenge_init_copy(m: &mut Machine) {
    let (this, _sel, other, sender): (Id, Sel, Id, Id) = m.args();
    let Some((s, c, f, r, e)) = m.objc.host::<Challenge>(other).map(|d| (d.space, d.credential, d.failures, d.response, d.error)) else {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    };
    for o in [s, c, r, e, sender] {
        objc::retain(m, o);
    }
    m.objc.set_host(this, Challenge { space: s, credential: c, failures: f, response: r, error: e, sender });
    m.ret_u32(this);
}

fn challenge_field(m: &mut Machine, f: fn(&Challenge) -> Id) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Challenge>(this).map(f).unwrap_or(NIL);
    m.ret_u32(r);
}

fn challenge_space(m: &mut Machine) {
    challenge_field(m, |c| c.space)
}

fn challenge_credential(m: &mut Machine) {
    challenge_field(m, |c| c.credential)
}

fn challenge_response(m: &mut Machine) {
    challenge_field(m, |c| c.response)
}

fn challenge_error(m: &mut Machine) {
    challenge_field(m, |c| c.error)
}

fn challenge_sender(m: &mut Machine) {
    challenge_field(m, |c| c.sender)
}

fn challenge_failures(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Challenge>(this).map(|c| c.failures).unwrap_or(0);
    m.ret_u32(r);
}

fn challenge_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<Challenge>(this).map(|c| [c.space, c.credential, c.response, c.error, c.sender]) {
        for o in c {
            objc::release(m, o);
        }
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSURLAuthenticationChallenge",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithProtectionSpace:proposedCredential:previousFailureCount:failureResponse:error:sender:", challenge_init),
            ("initWithAuthenticationChallenge:sender:", challenge_init_copy),
            ("protectionSpace", challenge_space),
            ("proposedCredential", challenge_credential),
            ("previousFailureCount", challenge_failures),
            ("failureResponse", challenge_response),
            ("error", challenge_error),
            ("sender", challenge_sender),
            ("dealloc", challenge_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSHTTPCookie",
        superclass: Some("NSObject"),
        class_methods: &[
            ("cookieWithProperties:", cookie_with_props),
            ("cookiesWithResponseHeaderFields:forURL:", cookies_from_headers),
            ("requestHeaderFieldsWithCookies:", header_fields_with_cookies),
        ],
        instance_methods: &[
            ("initWithProperties:", cookie_init_props),
            ("name", cookie_name),
            ("value", cookie_value),
            ("domain", cookie_domain),
            ("path", cookie_path),
            ("expiresDate", cookie_expires),
            ("isSecure", cookie_secure),
            ("isHTTPOnly", cookie_http_only),
            ("isSessionOnly", cookie_session),
            ("version", cookie_version),
            ("comment", cookie_comment),
            ("properties", cookie_properties),
            ("dealloc", cookie_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSHTTPCookieStorage",
        superclass: Some("NSObject"),
        class_methods: &[("sharedHTTPCookieStorage", storage_shared)],
        instance_methods: &[
            ("cookies", storage_cookies),
            ("cookiesForURL:", storage_cookies_for_url),
            ("setCookie:", storage_set_cookie),
            ("setCookies:forURL:mainDocumentURL:", storage_set_cookies),
            ("deleteCookie:", storage_delete),
            ("cookieAcceptPolicy", storage_policy),
            ("setCookieAcceptPolicy:", storage_set_policy),
        ],
    },
    ClassTemplate {
        name: "NSURLCredential",
        superclass: Some("NSObject"),
        class_methods: &[("credentialWithUser:password:persistence:", cred_with), ("credentialForTrust:", cred_for_trust), ("credentialWithIdentity:certificates:persistence:", cred_with_identity)],
        instance_methods: &[
            ("initWithUser:password:persistence:", cred_init),
            ("initWithTrust:", cred_init_trust),
            ("initWithIdentity:certificates:persistence:", cred_init_identity),
            ("identity", cred_identity),
            ("certificates", cred_certificates),
            ("dealloc", cred_dealloc),
            ("user", cred_user),
            ("password", cred_password),
            ("hasPassword", cred_has_password),
            ("persistence", cred_persistence),
        ],
    },
    ClassTemplate {
        name: "NSURLProtectionSpace",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithHost:port:protocol:realm:authenticationMethod:", space_init),
            ("initWithProxyHost:port:type:realm:authenticationMethod:", space_init_proxy),
            ("host", space_host),
            ("port", space_port),
            ("protocol", space_protocol),
            ("realm", space_realm),
            ("authenticationMethod", space_method),
            ("isProxy", space_is_proxy),
            ("serverTrust", space_server_trust),
            ("proxyType", space_proxy_type),
            ("receivesCredentialSecurely", space_secure),
            ("isEqual:", space_equal),
            ("hash", space_hash),
            ("copyWithZone:", space_copy),
            ("dealloc", space_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSURLCredentialStorage",
        superclass: Some("NSObject"),
        class_methods: &[("sharedCredentialStorage", cred_storage_shared)],
        instance_methods: &[
            ("credentialsForProtectionSpace:", cs_credentials_for),
            ("allCredentials", cs_all),
            ("setCredential:forProtectionSpace:", cs_set),
            ("removeCredential:forProtectionSpace:", cs_remove),
            ("defaultCredentialForProtectionSpace:", cs_default),
            ("setDefaultCredential:forProtectionSpace:", cs_set_default),
        ],
    },
];

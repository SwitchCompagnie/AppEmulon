use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;
use super::util::set_error;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct UrlData {
    pub s: String,
}

pub fn new_url(m: &mut Machine, s: &str) -> Id {
    let cls = objc::class_named(m, "NSURL");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, UrlData { s: s.to_string() });
    autorelease(m, o)
}

fn file_url_string(m: &Machine, path: &str) -> String {
    let absolute = if path.is_empty() || path.starts_with('/') { path.to_string() } else { format!("{}/{}", m.fs.cwd.trim_end_matches('/'), path) };
    format!("file://localhost{}", percent_path(&absolute))
}

pub fn new_file_url(m: &mut Machine, path: &str) -> Id {
    let s = file_url_string(m, path);
    new_url(m, &s)
}

fn percent_path(p: &str) -> String {
    let mut out = String::new();
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn url_string(m: &mut Machine, u: Id) -> String {
    m.objc.host::<UrlData>(u).map(|d| d.s.clone()).unwrap_or_default()
}

fn valid_url(s: &str) -> bool {
    !s.is_empty() && !s.contains(' ') && !s.contains('"') && !s.contains('<') && !s.contains('>')
}

fn url_with_string(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Id) = m.args();
    let text = to_rust(m, s);
    let r = if valid_url(&text) { new_url(m, &text) } else { NIL };
    m.ret_u32(r);
}

struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

fn split_url(s: &str) -> Parts<'_> {
    let (s, fragment) = match s.split_once('#') {
        Some((a, f)) => (a, Some(f)),
        None => (s, None),
    };
    let (s, query) = match s.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (s, None),
    };
    let scheme_ok = |x: &str| x.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && x.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    let (scheme, rest) = match s.find(':') {
        Some(i) if scheme_ok(&s[..i]) => (Some(&s[..i]), &s[i + 1..]),
        _ => (None, s),
    };
    let (authority, path) = match rest.strip_prefix("//") {
        Some(r) => {
            let end = r.find('/').unwrap_or(r.len());
            (Some(&r[..end]), &r[end..])
        }
        None => (None, rest),
    };
    Parts { scheme, authority, path, query, fragment }
}

pub fn resolve_relative(reference: &str, base: &str) -> String {
    if base.is_empty() {
        return reference.to_string();
    }
    let r = split_url(reference);
    let b = split_url(base);
    let (scheme, authority, path, query) = if r.scheme.is_some() {
        (r.scheme, r.authority, remove_dot_segments(r.path), r.query)
    } else if r.authority.is_some() {
        (b.scheme, r.authority, remove_dot_segments(r.path), r.query)
    } else if r.path.is_empty() {
        (b.scheme, b.authority, b.path.to_string(), r.query.or(b.query))
    } else if r.path.starts_with('/') {
        (b.scheme, b.authority, remove_dot_segments(r.path), r.query)
    } else {
        let merged = if b.authority.is_some() && b.path.is_empty() {
            format!("/{}", r.path)
        } else {
            match b.path.rfind('/') {
                Some(i) => format!("{}{}", &b.path[..=i], r.path),
                None => r.path.to_string(),
            }
        };
        (b.scheme, b.authority, remove_dot_segments(&merged), r.query)
    };
    let mut out = String::new();
    if let Some(s) = scheme {
        out.push_str(s);
        out.push(':');
    }
    if let Some(a) = authority {
        out.push_str("//");
        out.push_str(a);
    }
    out.push_str(&path);
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = r.fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn relative_string(m: &mut Machine, s: Id, base: Id) -> Option<String> {
    let text = to_rust(m, s);
    let b = if base == NIL { String::new() } else { url_string(m, base) };
    let full = resolve_relative(&text, &b);
    valid_url(&full).then_some(full)
}

fn url_with_string_relative(m: &mut Machine) {
    let (_cls, _sel, s, base): (Class, Sel, Id, Id) = m.args();
    let r = match relative_string(m, s, base) {
        Some(full) => new_url(m, &full),
        None => NIL,
    };
    m.ret_u32(r);
}

fn init_with_string_relative(m: &mut Machine) {
    let (this, _sel, s, base): (Id, Sel, Id, Id) = m.args();
    if s == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSURL initWithString:relativeToURL:]: nil string parameter");
    }
    match relative_string(m, s, base) {
        Some(full) => {
            m.objc.set_host(this, UrlData { s: full });
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn file_url_with_path(m: &mut Machine) {
    let (_cls, _sel, p): (Class, Sel, Id) = m.args();
    let path = to_rust(m, p);
    let r = new_file_url(m, &path);
    m.ret_u32(r);
}

fn init_with_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = to_rust(m, s);
    if valid_url(&text) {
        m.objc.set_host(this, UrlData { s: text });
        m.ret_u32(this);
    } else {
        free_object(m, this);
        m.ret_u32(0);
    }
}

fn dir_path(path: String, dir: bool) -> String {
    if dir && !path.ends_with('/') { format!("{path}/") } else { path }
}

fn file_url_with_path_dir(m: &mut Machine) {
    let (_cls, _sel, p, dir): (Class, Sel, Id, bool) = m.args();
    let path = dir_path(to_rust(m, p), dir);
    let r = new_file_url(m, &path);
    m.ret_u32(r);
}

fn init_file_url_dir(m: &mut Machine) {
    let (this, _sel, p, dir): (Id, Sel, Id, bool) = m.args();
    let path = dir_path(to_rust(m, p), dir);
    let s = file_url_string(m, &path);
    m.objc.set_host(this, UrlData { s });
    m.ret_u32(this);
}

fn absolute_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn remove_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segs: Vec<&str> = path.split('/').collect();
    let last = segs.len().saturating_sub(1);
    let mut trailing = false;
    for (i, seg) in segs.iter().enumerate() {
        match *seg {
            "." => trailing = i == last,
            ".." => {
                if out.len() > 1 || out.first().is_some_and(|f| !f.is_empty()) {
                    out.pop();
                }
                trailing = i == last;
            }
            _ => {
                out.push(seg);
                trailing = false;
            }
        }
    }
    let mut r = out.join("/");
    if path.starts_with('/') && !r.starts_with('/') {
        r.insert(0, '/');
    }
    if trailing && !r.ends_with('/') {
        r.push('/');
    }
    r
}

fn standardized_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let (scheme, authority, path, query, fragment) = split(&s);
    if !path.starts_with('/') {
        m.ret_u32(this);
        return;
    }
    let mut out = String::new();
    if !scheme.is_empty() {
        out.push_str(&scheme);
        out.push(':');
    }
    if s.contains("://") {
        out.push_str("//");
        out.push_str(&authority);
    }
    out.push_str(&remove_dot_segments(&path));
    if !query.is_empty() {
        out.push('?');
        out.push_str(&query);
    }
    if !fragment.is_empty() {
        out.push('#');
        out.push_str(&fragment);
    }
    let r = new_url(m, &out);
    m.ret_u32(r);
}

fn base_url(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn file_path_of(m: &mut Machine, url: Id) -> Option<String> {
    let s = url_string(m, url);
    if !s.starts_with("file:") {
        return None;
    }
    super::string::unescape_percent(&split(&s).2)
}

fn set_resource_value(m: &mut Machine) {
    let (this, _sel, value, key, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let k = to_rust(m, key);
    let path = file_path_of(m, this);
    let exists = path.as_ref().is_some_and(|p| m.fs.is_dir(p) || m.fs.resolve(p).is_some_and(|h| h.host.exists()));
    if !exists {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 4, "The file doesn't exist.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    }
    let norm = m.fs.normalize(&path.unwrap_or_default());
    let value = objc::retain(m, value);
    if let Some(old) = m.fw.foundation.url_resources.insert((norm, k), value) {
        objc::release(m, old);
    }
    m.ret_bool(true);
}

fn localized_type_description(path: &str, is_dir: bool) -> String {
    if is_dir {
        return "Folder".to_string();
    }
    let name = path.rsplit('/').next().unwrap_or("");
    let ext = match name.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() => e.to_ascii_lowercase(),
        _ => return "Document".to_string(),
    };
    let known = match ext.as_str() {
        "png" => "PNG image",
        "jpg" | "jpeg" => "JPEG image",
        "gif" => "GIF image",
        "bmp" => "Windows bitmap image",
        "tif" | "tiff" => "TIFF image",
        "txt" | "text" => "Plain Text Document",
        "rtf" => "Rich Text Document",
        "html" | "htm" => "HTML document",
        "xml" => "XML document",
        "json" => "JSON document",
        "plist" => "Property List",
        "pdf" => "PDF document",
        "zip" => "ZIP archive",
        "sqlite" | "db" => "SQLite database",
        "mov" => "QuickTime movie",
        "mp4" | "m4v" => "MPEG-4 movie",
        "mp3" => "MP3 audio",
        "m4a" => "Apple MPEG-4 audio",
        "wav" => "Waveform audio",
        "caf" => "Core Audio Format audio",
        _ => return format!("{} Document", ext.to_ascii_uppercase()),
    };
    known.to_string()
}

fn get_resource_value(m: &mut Machine) {
    let (this, _sel, out, key, err): (Id, Sel, GuestPtr, Id, GuestPtr) = m.args();
    let k = to_rust(m, key);
    let Some(path) = file_path_of(m, this) else {
        if out != 0 {
            m.mem_mut().write_u32(out, NIL);
        }
        m.ret_bool(true);
        return;
    };
    let norm = m.fs.normalize(&path);
    let host = m.fs.resolve(&norm).map(|h| h.host);
    let is_dir = m.fs.is_dir(&norm);
    let exists = is_dir || host.as_ref().is_some_and(|h| h.exists());
    if !exists {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 260, "The file couldn't be opened because there is no such file.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    }
    let stored = m.fw.foundation.url_resources.get(&(norm.clone(), k.clone())).copied();
    let v = match (stored, k.as_str()) {
        (Some(v), _) => v,
        (None, "NSURLIsDirectoryKey") => super::number::new_number_autoreleased(m, super::number::NumberData::Bool(is_dir)),
        (None, "NSURLIsRegularFileKey") => super::number::new_number_autoreleased(m, super::number::NumberData::Bool(!is_dir)),
        (None, "NSURLIsExcludedFromBackupKey") => super::number::new_number_autoreleased(m, super::number::NumberData::Bool(false)),
        (None, "NSURLLocalizedTypeDescriptionKey") => {
            let desc = localized_type_description(&norm, is_dir);
            new_autoreleased(m, &desc)
        }
        (None, "NSURLNameKey" | "NSURLLocalizedNameKey") => {
            let name = norm.rsplit('/').next().unwrap_or("").to_string();
            new_autoreleased(m, &name)
        }
        (None, "NSURLFileSizeKey" | "NSURLTotalFileSizeKey" | "NSURLFileAllocatedSizeKey" | "NSURLTotalFileAllocatedSizeKey") => {
            let len = host.as_ref().and_then(|h| std::fs::metadata(h).ok()).filter(|md| md.is_file()).map(|md| md.len());
            match len {
                Some(l) => super::number::new_number_autoreleased(m, super::number::NumberData::UInt(l)),
                None => NIL,
            }
        }
        (None, "NSURLCreationDateKey" | "NSURLContentModificationDateKey" | "NSURLContentAccessDateKey" | "NSURLAttributeModificationDateKey") => {
            let meta = host.as_ref().and_then(|h| std::fs::metadata(h).ok());
            let time = meta.and_then(|md| match k.as_str() {
                "NSURLCreationDateKey" => md.created().or_else(|_| md.modified()).ok(),
                "NSURLContentAccessDateKey" => md.accessed().or_else(|_| md.modified()).ok(),
                _ => md.modified().ok(),
            });
            match time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
                Some(d) => {
                    let date = super::date::new_date(m, d.as_secs_f64() - super::date::REFERENCE_EPOCH);
                    objc::autorelease(m, date)
                }
                None => NIL,
            }
        }
        (None, "NSURLIsSymbolicLinkKey") => {
            let link = host.as_ref().and_then(|h| std::fs::symlink_metadata(h).ok()).is_some_and(|md| md.file_type().is_symlink());
            super::number::new_number_autoreleased(m, super::number::NumberData::Bool(link))
        }
        (None, "NSURLIsHiddenKey") => {
            let hidden = norm.rsplit('/').next().is_some_and(|n| n.starts_with('.'));
            super::number::new_number_autoreleased(m, super::number::NumberData::Bool(hidden))
        }
        (None, "NSURLIsReadableKey") => super::number::new_number_autoreleased(m, super::number::NumberData::Bool(true)),
        (None, "NSURLIsWritableKey") => {
            let writable = m.fs.resolve(&norm).is_some_and(|h| h.writable);
            super::number::new_number_autoreleased(m, super::number::NumberData::Bool(writable))
        }
        (None, "NSURLFileResourceTypeKey") => super::string::get_or_constant(m, if is_dir { "NSURLFileResourceTypeDirectory" } else { "NSURLFileResourceTypeRegular" }),
        (None, other) => m.crash(&format!("-[NSURL getResourceValue:forKey:error:] for the key {other} is not implemented yet")),
    };
    if out != 0 {
        m.mem_mut().write_u32(out, v);
    }
    m.ret_bool(true);
}

fn init_file_url(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let path = to_rust(m, p);
    let s = file_url_string(m, &path);
    m.objc.set_host(this, UrlData { s });
    m.ret_u32(this);
}

fn split(s: &str) -> (String, String, String, String, String) {
    let (scheme, rest) = match s.find("://") {
        Some(i) => (s[..i].to_string(), &s[i + 3..]),
        None => match s.find(':') {
            Some(i) => (s[..i].to_string(), &s[i + 1..]),
            None => (String::new(), s),
        },
    };
    let (authority, path_q) = match rest.find('/') {
        Some(i) if s.contains("://") => (&rest[..i], &rest[i..]),
        _ if s.contains("://") => (rest, ""),
        _ => ("", rest),
    };
    let (path_q, fragment) = match path_q.find('#') {
        Some(i) => (&path_q[..i], path_q[i + 1..].to_string()),
        None => (path_q, String::new()),
    };
    let (path, query) = match path_q.find('?') {
        Some(i) => (path_q[..i].to_string(), path_q[i + 1..].to_string()),
        None => (path_q.to_string(), String::new()),
    };
    (scheme, authority.to_string(), path, query, fragment)
}

fn part(m: &mut Machine, f: fn(&str) -> Option<String>) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let r = match f(&s) {
        Some(v) => new_autoreleased(m, &v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn absolute_string(m: &mut Machine) {
    part(m, |s| Some(s.to_string()))
}

fn scheme(m: &mut Machine) {
    part(m, |s| Some(split(s).0))
}

fn host(m: &mut Machine) {
    part(m, |s| {
        let a = split(s).1;
        let a = a.rsplit('@').next().unwrap_or("").to_string();
        let h = a.split(':').next().unwrap_or("").to_string();
        if h.is_empty() { None } else { Some(h) }
    })
}

fn path(m: &mut Machine) {
    part(m, |s| {
        super::string::unescape_percent(&split(s).2).map(|p| if p.len() > 1 && p.ends_with('/') { p.trim_end_matches('/').to_string() } else { p })
    })
}

fn query(m: &mut Machine) {
    part(m, |s| {
        let q = split(s).3;
        if q.is_empty() { None } else { Some(q) }
    })
}

fn fragment(m: &mut Machine) {
    part(m, |s| {
        let f = split(s).4;
        if f.is_empty() { None } else { Some(f) }
    })
}

fn last_path_component(m: &mut Machine) {
    part(m, |s| Some(super::string::last_component(&split(s).2)))
}

fn path_extension(m: &mut Machine) {
    part(m, |s| {
        let path = split(s).2;
        let last = super::string::last_component(&path);
        Some(super::string::unescape_percent(&super::string::path_extension(&last)).unwrap_or_else(|| super::string::path_extension(&last)))
    })
}

fn is_file_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    m.ret_bool(s.starts_with("file:"));
}

fn url_by_appending_path_component(m: &mut Machine) {
    let (this, _sel, comp): (Id, Sel, Id) = m.args();
    let s = url_string(m, this);
    let c = to_rust(m, comp);
    let r = new_url(m, &format!("{}/{}", s.trim_end_matches('/'), percent_path(&c)));
    m.ret_u32(r);
}

fn url_by_appending_path_extension(m: &mut Machine) {
    let (this, _sel, ext): (Id, Sel, Id) = m.args();
    let s = url_string(m, this);
    let e = to_rust(m, ext);
    let slash = s.ends_with('/') && s.len() > 1;
    let base = if slash { &s[..s.len() - 1] } else { s.as_str() };
    let joined = if e.is_empty() { base.to_string() } else { format!("{base}.{}", percent_path(&e)) };
    let r = new_url(m, &if slash { format!("{joined}/") } else { joined });
    m.ret_u32(r);
}

fn url_by_deleting_path_extension(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let (head, query) = match s.find(['?', '#']) {
        Some(i) => (&s[..i], &s[i..]),
        None => (s.as_str(), ""),
    };
    let slash = head.ends_with('/') && head.len() > 1;
    let base = if slash { &head[..head.len() - 1] } else { head };
    let start = base.rfind('/').map(|i| i + 1).unwrap_or(0);
    let stripped = match base[start..].rfind('.') {
        Some(dot) if dot > 0 => &base[..start + dot],
        _ => base,
    };
    let r = new_url(m, &format!("{stripped}{}{query}", if slash { "/" } else { "" }));
    m.ret_u32(r);
}

fn resource_values_for_keys(m: &mut Machine) {
    let (this, _sel, keys, err): (Id, Sel, Id, GuestPtr) = m.args();
    let out = m.heap.alloc(4);
    let mut pairs = Vec::new();
    let mut ok = true;
    for key in super::array::items_of(m, keys) {
        m.mem_mut().write_u32(out, NIL);
        if msg(m, this, "getResourceValue:forKey:error:", &[out, key, err]) & 0xff == 0 {
            ok = false;
            break;
        }
        let v = m.mem().read_u32(out);
        if v != NIL {
            pairs.push((key, v));
        }
    }
    m.heap.free(out);
    if !ok {
        m.ret_u32(NIL);
        return;
    }
    let d = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn url_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = url_string(m, this);
    let b = if other == NIL { None } else { m.objc.host::<UrlData>(other).map(|d| d.s.clone()) };
    m.ret_bool(b.as_deref() == Some(a.as_str()));
}

fn url_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    m.ret_u32(super::string::hash_str(&s));
}

fn url_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RequestData {
    pub url: Id,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Id,
    pub body_stream: Id,
    pub extra: RequestExtra,
    pub timeout: f64,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RequestExtra {
    pub cache_policy: u32,
    pub handle_cookies: bool,
    pub pipelining: bool,
    pub service_type: u32,
    pub main_document: Id,
}

impl Default for RequestExtra {
    fn default() -> Self {
        RequestExtra { cache_policy: 0, handle_cookies: true, pipelining: false, service_type: 0, main_document: NIL }
    }
}

fn new_request(m: &mut Machine, cls: Class, url: Id, timeout: f64) -> Id {
    let o = alloc_object(m, cls);
    let url = objc::retain(m, url);
    m.objc.set_host(o, RequestData { url, method: "GET".into(), headers: Vec::new(), body: NIL, body_stream: NIL, extra: RequestExtra::default(), timeout });
    o
}

fn request_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let o = new_request(m, cls, url, 60.0);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn request_with_url_cache(m: &mut Machine) {
    let (cls, _sel, url, _policy, timeout): (Class, Sel, Id, u32, f64) = m.args();
    let o = new_request(m, cls, url, timeout);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_empty_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, RequestData { url: NIL, method: "GET".into(), headers: Vec::new(), body: NIL, body_stream: NIL, extra: RequestExtra::default(), timeout: 60.0 });
    m.ret_u32(this);
}

fn init_request(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let url = objc::retain(m, url);
    m.objc.set_host(this, RequestData { url, method: "GET".into(), headers: Vec::new(), body: NIL, body_stream: NIL, extra: RequestExtra::default(), timeout: 60.0 });
    m.ret_u32(this);
}

fn init_request_cache(m: &mut Machine) {
    let (this, _sel, url, _policy, timeout): (Id, Sel, Id, u32, f64) = m.args();
    let url = objc::retain(m, url);
    m.objc.set_host(this, RequestData { url, method: "GET".into(), headers: Vec::new(), body: NIL, body_stream: NIL, extra: RequestExtra::default(), timeout });
    m.ret_u32(this);
}

fn request_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RequestData>(this).map(|d| d.url).unwrap_or(0);
    m.ret_u32(r);
}

fn request_method(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<RequestData>(this).map(|d| d.method.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn set_http_method(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let v = to_rust(m, s);
    if let Some(d) = m.objc.host_mut::<RequestData>(this) {
        d.method = v;
    }
}

fn set_http_body(m: &mut Machine) {
    let (this, _sel, body): (Id, Sel, Id) = m.args();
    let body = objc::retain(m, body);
    let old = m.objc.host_mut::<RequestData>(this).map(|d| (std::mem::replace(&mut d.body, body), std::mem::replace(&mut d.body_stream, NIL)));
    if let Some((a, b)) = old {
        objc::release(m, a);
        objc::release(m, b);
    }
}

fn set_http_body_stream(m: &mut Machine) {
    let (this, _sel, stream): (Id, Sel, Id) = m.args();
    let stream = objc::retain(m, stream);
    let old = m.objc.host_mut::<RequestData>(this).map(|d| (std::mem::replace(&mut d.body_stream, stream), std::mem::replace(&mut d.body, NIL)));
    if let Some((a, b)) = old {
        objc::release(m, a);
        objc::release(m, b);
    }
}

fn http_body_stream(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RequestData>(this).map(|d| d.body_stream).unwrap_or(0);
    m.ret_u32(r);
}

fn all_header_fields(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let headers = m.objc.host::<RequestData>(this).map(|d| d.headers.clone()).unwrap_or_default();
    if headers.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let pairs: Vec<(Id, Id)> = headers.iter().map(|(k, v)| (new_autoreleased(m, k), new_autoreleased(m, v))).collect();
    let d = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn http_body(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RequestData>(this).map(|d| d.body).unwrap_or(0);
    m.ret_u32(r);
}

fn set_header(m: &mut Machine) {
    let (this, _sel, value, field): (Id, Sel, Id, Id) = m.args();
    let v = to_rust(m, value);
    let f = to_rust(m, field);
    if let Some(d) = m.objc.host_mut::<RequestData>(this) {
        d.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(&f));
        d.headers.push((f, v));
    }
}

fn add_header(m: &mut Machine) {
    let (this, _sel, value, field): (Id, Sel, Id, Id) = m.args();
    let v = to_rust(m, value);
    let f = to_rust(m, field);
    if let Some(d) = m.objc.host_mut::<RequestData>(this) {
        match d.headers.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&f)) {
            Some(e) => {
                e.1 = format!("{},{v}", e.1);
            }
            None => d.headers.push((f, v)),
        }
    }
}

fn set_timeout(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, f64) = m.args();
    if let Some(d) = m.objc.host_mut::<RequestData>(this) {
        d.timeout = t;
    }
}

fn with_extra(m: &mut Machine, this: Id, f: impl FnOnce(&mut RequestExtra)) {
    if let Some(d) = m.objc.host_mut::<RequestData>(this) {
        f(&mut d.extra);
    }
}

fn extra_of(m: &Machine, this: Id) -> RequestExtra {
    m.objc.host::<RequestData>(this).map(|d| d.extra).unwrap_or_default()
}

fn set_cache_policy(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, u32) = m.args();
    with_extra(m, this, |e| e.cache_policy = p);
}

fn cache_policy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extra_of(m, this).cache_policy;
    m.ret_u32(r);
}

fn set_handle_cookies(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    with_extra(m, this, |e| e.handle_cookies = v);
}

fn handle_cookies(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extra_of(m, this).handle_cookies;
    m.ret_bool(r);
}

fn set_pipelining(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    with_extra(m, this, |e| e.pipelining = v);
}

fn pipelining(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extra_of(m, this).pipelining;
    m.ret_bool(r);
}

fn set_service_type(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    with_extra(m, this, |e| e.service_type = v);
}

fn service_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extra_of(m, this).service_type;
    m.ret_u32(r);
}

fn set_main_document(m: &mut Machine) {
    let (this, _sel, u): (Id, Sel, Id) = m.args();
    let u = objc::retain(m, u);
    let old = m.objc.host_mut::<RequestData>(this).map(|d| std::mem::replace(&mut d.extra.main_document, u));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn main_document(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extra_of(m, this).main_document;
    m.ret_u32(r);
}

fn timeout_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RequestData>(this).map(|d| d.timeout).unwrap_or(60.0);
    m.ret_f64(r);
}

fn set_request_url(m: &mut Machine) {
    let (this, _sel, u): (Id, Sel, Id) = m.args();
    let u = objc::retain(m, u);
    let old = m.objc.host_mut::<RequestData>(this).map(|d| std::mem::replace(&mut d.url, u));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn header_value(m: &mut Machine) {
    let (this, _sel, field): (Id, Sel, Id) = m.args();
    let f = to_rust(m, field);
    let v = m
        .objc
        .host::<RequestData>(this)
        .and_then(|d| d.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(&f)).map(|x| x.1.clone()));
    let r = match v {
        Some(v) => new_autoreleased(m, &v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn request_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::urlprotocol::forget_request(m, this);
    if let Some((u, b, s, md)) = m.objc.host::<RequestData>(this).map(|d| (d.url, d.body, d.body_stream, d.extra.main_document)) {
        objc::release(m, u);
        objc::release(m, b);
        objc::release(m, s);
        objc::release(m, md);
    }
    free_object(m, this);
}

fn request_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let cls = if objc::is_kind_of(m, this, "NSMutableURLRequest") { objc::class_named(m, "NSURLRequest") } else { objc::isa(m, this) };
    let r = copy_request_as(m, this, cls);
    m.ret_u32(r);
}

fn request_mutable_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let cls = objc::class_named(m, "NSMutableURLRequest");
    let r = copy_request_as(m, this, cls);
    m.ret_u32(r);
}

fn copy_request_as(m: &mut Machine, this: Id, cls: objc::Class) -> Id {
    let Some((url, method, headers, body, body_stream, timeout, extra)) = m
        .objc
        .host::<RequestData>(this)
        .map(|d| (d.url, d.method.clone(), d.headers.clone(), d.body, d.body_stream, d.timeout, d.extra))
    else {
        return 0;
    };
    let o = alloc_object(m, cls);
    let url = objc::retain(m, url);
    let body = objc::retain(m, body);
    let body_stream = objc::retain(m, body_stream);
    objc::retain(m, extra.main_document);
    m.objc.set_host(o, RequestData { url, method, headers, body, body_stream, extra, timeout });
    super::urlprotocol::copy_properties(m, this, o);
    o
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ConnectionData {
    pub request: Id,
    pub delegate: Id,
    pub cancelled: bool,
    #[serde(default)]
    pub current: Id,
    #[serde(default)]
    pub queue: Id,
}

pub fn offline_error(m: &mut Machine, url: Id) -> Id {
    let e = super::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
    let _ = url;
    e
}

fn send_async(m: &mut Machine) {
    let (_cls, _sel, req, queue, handler): (Class, Sel, Id, Id, GuestPtr) = m.args();
    if super::urlprotocol::protocol_for(m, req).is_none() && crate::net::loads(m, req) {
        crate::net::urlconn::start_block(m, req, queue, handler);
        return;
    }
    let url = if req == NIL { NIL } else { msg(m, req, "URL", &[]) };
    let e = offline_error(m, url);
    super::ops::enqueue_block_call(m, queue, handler, &[NIL, NIL, e], &[e]);
}

fn deliver_failure(m: &mut Machine) {
    let (conn, _sel, _arg): (Id, Sel, Id) = m.args();
    let Some((req, delegate, cancelled)) = m
        .objc
        .host::<ConnectionData>(conn)
        .map(|d| (d.request, d.delegate, d.cancelled))
    else {
        return;
    };
    if cancelled {
        return;
    }
    let url = m.objc.host::<RequestData>(req).map(|d| d.url).unwrap_or(0);
    let err = offline_error(m, url);
    if objc::responds_to(m, delegate, "connection:didFailWithError:") {
        let s = objc::sel(m, "connection:didFailWithError:");
        super::thread::tail_send(m, delegate, s, &[conn, err]);
    }
}

fn start_connection(m: &mut Machine, conn: Id) {
    let req = m.objc.host::<ConnectionData>(conn).map(|d| d.request).unwrap_or(NIL);
    if let Some(cls) = super::urlprotocol::protocol_for(m, req) {
        super::urlprotocol::start_with_protocol(m, conn, cls, req);
        return;
    }
    if crate::net::loads(m, req) {
        crate::net::urlconn::start_connection(m, conn);
        return;
    }
    let tid = crate::thread::current_id(m);
    deliver_later(m, conn, "_appemulonDeliverFailure:", tid);
}

pub fn deliver_later(m: &mut Machine, conn: Id, sel: &str, tid: u32) {
    let s = objc::sel(m, sel);
    let queue = m.objc.host::<ConnectionData>(conn).map(|d| d.queue).unwrap_or(NIL);
    if queue == NIL {
        super::runloop::schedule_perform_on(m, tid, conn, s, NIL, 0.0);
        return;
    }
    let main = msg_class(m, "NSOperationQueue", "mainQueue", &[]);
    if queue == main {
        super::runloop::schedule_perform_on(m, 0, conn, s, NIL, 0.0);
        return;
    }
    let op = msg_class(m, "NSInvocationOperation", "alloc", &[]);
    let op = msg(m, op, "initWithTarget:selector:object:", &[conn, s, NIL]);
    msg(m, queue, "addOperation:", &[op]);
    objc::release(m, op);
}

fn connection_set_delegate_queue(m: &mut Machine) {
    let (this, _sel, queue): (Id, Sel, Id) = m.args();
    let queue = objc::retain(m, queue);
    let old = match m.objc.host_mut::<ConnectionData>(this) {
        Some(d) => std::mem::replace(&mut d.queue, queue),
        None => queue,
    };
    objc::release(m, old);
}

fn connection_with_request(m: &mut Machine) {
    let (cls, _sel, req, delegate): (Class, Sel, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    let req = objc::retain(m, req);
    let delegate = objc::retain(m, delegate);
    m.objc.set_host(o, ConnectionData { request: req, delegate, cancelled: false, current: NIL, queue: NIL });
    start_connection(m, o);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_connection(m: &mut Machine) {
    let (this, _sel, req, delegate): (Id, Sel, Id, Id) = m.args();
    let req = objc::retain(m, req);
    let delegate = objc::retain(m, delegate);
    m.objc.set_host(this, ConnectionData { request: req, delegate, cancelled: false, current: NIL, queue: NIL });
    start_connection(m, this);
    m.ret_u32(this);
}

fn init_connection_start(m: &mut Machine) {
    let (this, _sel, req, delegate, start): (Id, Sel, Id, Id, bool) = m.args();
    let req = objc::retain(m, req);
    let delegate = objc::retain(m, delegate);
    m.objc.set_host(this, ConnectionData { request: req, delegate, cancelled: false, current: NIL, queue: NIL });
    if start {
        start_connection(m, this);
    }
    m.ret_u32(this);
}

fn connection_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    start_connection(m, this);
}

fn connection_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::urlprotocol::cancel_connection(m, this);
    if let Some(d) = m.objc.host_mut::<ConnectionData>(this) {
        d.cancelled = true;
    }
    crate::net::urlconn::cancel(m, this);
}

fn schedule_in_run_loop(m: &mut Machine) {
    let (_this, _sel, _rl, _mode): (Id, Sel, Id, Id) = m.args();
}

fn send_sync(m: &mut Machine) {
    let (_cls, _sel, req, response, err): (Class, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let saved = crate::net::save_args(m);
    if super::urlprotocol::protocol_for(m, req).is_some() {
        m.crash("+[NSURLConnection sendSynchronousRequest:returningResponse:error:] through a registered NSURLProtocol is not implemented");
    }
    if crate::net::loads(m, req) {
        crate::net::urlconn::send_sync(m, saved, req, response, err);
        return;
    }
    if response != 0 {
        m.mem_mut().write_u32(response, 0);
    }
    if err != 0 {
        let url = m.objc.host::<RequestData>(req).map(|d| d.url).unwrap_or(0);
        let e = offline_error(m, url);
        m.mem_mut().write_u32(err, e);
    }
    m.ret_u32(0);
}

fn can_handle_request(m: &mut Machine) {
    let (_cls, _sel, req): (Class, Sel, Id) = m.args();
    let url = m.objc.host::<RequestData>(req).map(|d| d.url).unwrap_or(0);
    let s = url_string(m, url);
    m.ret_bool(s.starts_with("http:") || s.starts_with("https:") || s.starts_with("file:"));
}

fn connection_original_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ConnectionData>(this).map(|d| d.request).unwrap_or(NIL);
    m.ret_u32(r);
}

fn connection_current_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ConnectionData>(this).map(|d| if d.current != NIL { d.current } else { d.request }).unwrap_or(NIL);
    m.ret_u32(r);
}

pub fn set_current_request(m: &mut Machine, conn: Id, req: Id) {
    let req = objc::retain(m, req);
    let old = match m.objc.host_mut::<ConnectionData>(conn) {
        Some(d) => std::mem::replace(&mut d.current, req),
        None => req,
    };
    objc::release(m, old);
}

fn connection_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::urlprotocol::forget_connection(m, this);
    if let Some((r, d, c, q)) = m.objc.host::<ConnectionData>(this).map(|d| (d.request, d.delegate, d.current, d.queue)) {
        objc::release(m, r);
        objc::release(m, d);
        objc::release(m, c);
        objc::release(m, q);
    }
    free_object(m, this);
}


pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSURL",
        superclass: Some("NSObject"),
        class_methods: &[
            ("URLWithString:", url_with_string),
            ("URLWithString:relativeToURL:", url_with_string_relative),
            ("fileURLWithPath:", file_url_with_path),
            ("fileURLWithPath:isDirectory:", file_url_with_path_dir),
        ],
        instance_methods: &[
            ("initWithString:", init_with_string),
            ("initWithString:relativeToURL:", init_with_string_relative),
            ("initFileURLWithPath:", init_file_url),
            ("initFileURLWithPath:isDirectory:", init_file_url_dir),
            ("absoluteURL", absolute_url),
            ("standardizedURL", standardized_url),
            ("baseURL", base_url),
            ("relativeString", absolute_string),
            ("relativePath", path),
            ("setResourceValue:forKey:error:", set_resource_value),
            ("getResourceValue:forKey:error:", get_resource_value),
            ("absoluteString", absolute_string),
            ("description", absolute_string),
            ("scheme", scheme),
            ("host", host),
            ("path", path),
            ("query", query),
            ("fragment", fragment),
            ("lastPathComponent", last_path_component),
            ("pathExtension", path_extension),
            ("resourceValuesForKeys:error:", resource_values_for_keys),
            ("URLByDeletingPathExtension", url_by_deleting_path_extension),
            ("isFileURL", is_file_url),
            ("URLByAppendingPathComponent:", url_by_appending_path_component),
            ("URLByAppendingPathExtension:", url_by_appending_path_extension),
            ("isEqual:", url_is_equal),
            ("hash", url_hash),
            ("copyWithZone:", url_copy),
        ],
    },
    ClassTemplate {
        name: "NSURLRequest",
        superclass: Some("NSObject"),
        class_methods: &[
            ("requestWithURL:", request_with_url),
            ("requestWithURL:cachePolicy:timeoutInterval:", request_with_url_cache),
        ],
        instance_methods: &[
            ("init", init_empty_request),
            ("initWithURL:", init_request),
            ("initWithURL:cachePolicy:timeoutInterval:", init_request_cache),
            ("URL", request_url),
            ("HTTPMethod", request_method),
            ("HTTPBody", http_body),
            ("HTTPBodyStream", http_body_stream),
            ("allHTTPHeaderFields", all_header_fields),
            ("valueForHTTPHeaderField:", header_value),
            ("cachePolicy", cache_policy),
            ("timeoutInterval", timeout_interval),
            ("HTTPShouldHandleCookies", handle_cookies),
            ("HTTPShouldUsePipelining", pipelining),
            ("networkServiceType", service_type),
            ("mainDocumentURL", main_document),
            ("dealloc", request_dealloc),
            ("copyWithZone:", request_copy),
            ("mutableCopyWithZone:", request_mutable_copy),
        ],
    },
    ClassTemplate {
        name: "NSMutableURLRequest",
        superclass: Some("NSURLRequest"),
        class_methods: &[],
        instance_methods: &[
            ("setHTTPMethod:", set_http_method),
            ("setHTTPBody:", set_http_body),
            ("setHTTPBodyStream:", set_http_body_stream),
            ("setValue:forHTTPHeaderField:", set_header),
            ("addValue:forHTTPHeaderField:", add_header),
            ("setTimeoutInterval:", set_timeout),
            ("setCachePolicy:", set_cache_policy),
            ("setHTTPShouldHandleCookies:", set_handle_cookies),
            ("setHTTPShouldUsePipelining:", set_pipelining),
            ("setNetworkServiceType:", set_service_type),
            ("setMainDocumentURL:", set_main_document),
            ("setURL:", set_request_url),
        ],
    },
    ClassTemplate {
        name: "NSURLConnection",
        superclass: Some("NSObject"),
        class_methods: &[
            ("connectionWithRequest:delegate:", connection_with_request),
            ("sendSynchronousRequest:returningResponse:error:", send_sync),
            ("sendAsynchronousRequest:queue:completionHandler:", send_async),
            ("canHandleRequest:", can_handle_request),
        ],
        instance_methods: &[
            ("initWithRequest:delegate:", init_connection),
            ("initWithRequest:delegate:startImmediately:", init_connection_start),
            ("start", connection_start),
            ("cancel", connection_cancel),
            ("scheduleInRunLoop:forMode:", schedule_in_run_loop),
            ("unscheduleFromRunLoop:forMode:", schedule_in_run_loop),
            ("setDelegateQueue:", connection_set_delegate_queue),
            ("_appemulonDeliverFailure:", deliver_failure),
            ("_appemulonNetEvents:", crate::net::urlconn::deliver_connection),
            ("originalRequest", connection_original_request),
            ("currentRequest", connection_current_request),
            ("dealloc", connection_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSURLResponse",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "NSHTTPURLResponse",
        superclass: Some("NSURLResponse"),
        class_methods: &[],
        instance_methods: &[],
    },
];

fn url_init_scheme_host_path(m: &mut Machine) {
    let (this, _sel, scheme, host, path): (Id, Sel, Id, Id, Id) = m.args();
    let s = to_rust(m, scheme);
    let h = if host == NIL { String::new() } else { to_rust(m, host) };
    let p = to_rust(m, path);
    if !p.starts_with('/') {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("-[NSURL initWithScheme:host:path:]: path {p} should be absolute"));
    }
    let text = new_autoreleased(m, &format!("{s}://{h}{p}"));
    let r = msg(m, this, "initWithString:", &[text]);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSURL", class_methods: &[], instance_methods: &[("initWithScheme:host:path:", url_init_scheme_host_path)] },
    CategoryTemplate {
        class: "NSURL",
        class_methods: &[("fileURLWithPathComponents:", c_file_url_components)],
        instance_methods: &[
            ("URLByAppendingPathComponent:isDirectory:", url_append_dir),
            ("URLByDeletingLastPathComponent", url_deleting_last),
            ("URLByStandardizingPath", url_standardizing),
            ("port", url_port),
            ("user", url_user),
            ("password", url_password),
        ],
    },
    CategoryTemplate { class: "NSURL", class_methods: &[], instance_methods: &[("checkResourceIsReachableAndReturnError:", url_check_reachable), ("checkPromisedItemIsReachableAndReturnError:", url_check_reachable)] },
    CategoryTemplate {
        class: "NSURL",
        class_methods: &[("URLWithDataRepresentation:relativeToURL:", url_with_data_representation)],
        instance_methods: &[("encodeWithCoder:", url_encode_with_coder), ("initWithCoder:", url_init_with_coder)],
    },
];

pub fn escape_url_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        if b.is_ascii_graphic() && !b" \"<>\\^`{|}".contains(&b) || b == b'%' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url_with_data_representation(m: &mut Machine) {
    let (cls, _sel, data, base): (Class, Sel, Id, Id) = m.args();
    let bytes = super::data::bytes_of(m, data);
    let s = new_autoreleased(m, &escape_url_bytes(&bytes));
    let r = msg(m, cls, "URLWithString:relativeToURL:", &[s, base]);
    m.ret_u32(r);
}

fn url_encode_with_coder(m: &mut Machine) {
    let (this, _sel, coder): (Id, Sel, Id) = m.args();
    let base = msg(m, this, "baseURL", &[]);
    let rel = msg(m, this, "relativeString", &[]);
    let kb = new_autoreleased(m, "NS.base");
    let kr = new_autoreleased(m, "NS.relative");
    msg(m, coder, "encodeObject:forKey:", &[base, kb]);
    msg(m, coder, "encodeObject:forKey:", &[rel, kr]);
}

fn url_init_with_coder(m: &mut Machine) {
    let (this, _sel, coder): (Id, Sel, Id) = m.args();
    let kb = new_autoreleased(m, "NS.base");
    let kr = new_autoreleased(m, "NS.relative");
    let base = msg(m, coder, "decodeObjectForKey:", &[kb]);
    let rel = msg(m, coder, "decodeObjectForKey:", &[kr]);
    if rel == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    let r = msg(m, this, "initWithString:relativeToURL:", &[rel, base]);
    m.ret_u32(r);
}

fn url_append_dir(m: &mut Machine) {
    let (this, _sel, comp, dir): (Id, Sel, Id, u32) = m.args();
    let u = msg(m, this, "URLByAppendingPathComponent:", &[comp]);
    let r = if dir & 0xff != 0 {
        let s = msg(m, u, "absoluteString", &[]);
        let t = to_rust(m, s);
        if t.ends_with('/') {
            u
        } else {
            let cls = objc::class_named(m, "NSURL");
            let ns = new_autoreleased(m, &format!("{t}/"));
            msg(m, cls, "URLWithString:", &[ns])
        }
    } else {
        u
    };
    m.ret_u32(r);
}

fn url_with_path_string(m: &mut Machine, this: Id, path: &str) -> Id {
    if msg(m, this, "isFileURL", &[]) & 0xff != 0 {
        let p = new_autoreleased(m, path);
        let dir = path.ends_with('/') as u32;
        msg_class(m, "NSURL", "fileURLWithPath:isDirectory:", &[p, dir])
    } else {
        let s = msg(m, this, "absoluteString", &[]);
        let t = to_rust(m, s);
        let scheme_end = t.find("://").map(|i| i + 3).unwrap_or(0);
        let host_end = t[scheme_end..].find('/').map(|i| i + scheme_end).unwrap_or(t.len());
        let full = format!("{}{}", &t[..host_end], path);
        let ns = new_autoreleased(m, &full);
        msg_class(m, "NSURL", "URLWithString:", &[ns])
    }
}

fn url_deleting_last(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = msg(m, this, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let parent = super::string::deleting_last_component(&path);
    let parent = if parent.is_empty() { "/".to_string() } else if parent.ends_with('/') { parent } else { format!("{parent}/") };
    let r = url_with_path_string(m, this, &parent);
    m.ret_u32(r);
}

fn url_standardizing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = msg(m, this, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let mut parts: Vec<&str> = Vec::new();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    let mut out = format!("/{}", parts.join("/"));
    if path.ends_with('/') && out != "/" {
        out.push('/');
    }
    let r = url_with_path_string(m, this, &out);
    m.ret_u32(r);
}

fn c_file_url_components(m: &mut Machine) {
    let (_cls, _sel, comps): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, comps);
    let mut path = String::new();
    for (i, c) in items.iter().enumerate() {
        let t = to_rust(m, *c);
        path = if i == 0 { t } else { super::string::path_append(&path, &t) };
    }
    let p = new_autoreleased(m, &path);
    let r = msg_class(m, "NSURL", "fileURLWithPath:", &[p]);
    m.ret_u32(r);
}

fn authority(m: &mut Machine, url: Id) -> Option<String> {
    let s = msg(m, url, "absoluteString", &[]);
    let t = to_rust(m, s);
    let start = t.find("://")? + 3;
    let rest = &t[start..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

fn url_port(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = authority(m, this).unwrap_or_default();
    let host_port = a.rsplit('@').next().unwrap_or("");
    let after = match host_port.rfind(']') {
        Some(i) => &host_port[i + 1..],
        None => host_port,
    };
    let r = match after.rfind(':').map(|i| &after[i + 1..]).and_then(|p| p.parse::<i64>().ok()) {
        Some(p) => super::number::new_number_autoreleased(m, super::number::NumberData::Int(p)),
        None => NIL,
    };
    m.ret_u32(r);
}

fn userinfo_part(m: &mut Machine, this: Id, index: usize) -> Id {
    let a = authority(m, this).unwrap_or_default();
    let Some(at) = a.rfind('@') else { return NIL };
    let info = &a[..at];
    let part = match index {
        0 => info.split(':').next(),
        _ => info.split_once(':').map(|x| x.1),
    };
    match part {
        Some(p) => {
            let decoded = super::string::unescape_percent(p).unwrap_or_else(|| p.to_string());
            new_autoreleased(m, &decoded)
        }
        None => NIL,
    }
}

fn url_user(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = userinfo_part(m, this, 0);
    m.ret_u32(r);
}

fn url_password(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = userinfo_part(m, this, 1);
    m.ret_u32(r);
}

fn url_check_reachable(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    if msg(m, this, "isFileURL", &[]) & 0xff == 0 {
        let s = msg(m, this, "absoluteString", &[]);
        let t = to_rust(m, s);
        m.crash(&format!("-[NSURL checkResourceIsReachableAndReturnError:] for the non-file URL {t} is not implemented"));
    }
    let path = msg(m, this, "path", &[]);
    let fm = msg_class(m, "NSFileManager", "defaultManager", &[]);
    let ok = msg(m, fm, "fileExistsAtPath:", &[path]) & 0xff != 0;
    if !ok {
        set_error(m, err, 260, "The file couldn't be opened because there is no such file.");
    }
    m.ret_bool(ok);
}

#[cfg(test)]
mod relative_tests {
    use super::resolve_relative;

    #[test]
    fn resolves_rfc3986_references() {
        let base = "http://a/b/c/d;p?q";
        for (r, want) in [
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//g", "http://g"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y", "http://a/b/c/g?y"),
            ("#s", "http://a/b/c/d;p?q#s"),
            ("", "http://a/b/c/d;p?q"),
            ("..", "http://a/b/"),
            ("../g", "http://a/b/g"),
            ("../../g", "http://a/g"),
            ("../../../g", "http://a/g"),
            ("https://x.org/y", "https://x.org/y"),
        ] {
            assert_eq!(resolve_relative(r, base), want, "{r}");
        }
        assert_eq!(resolve_relative("api/v1", "http://host.com"), "http://host.com/api/v1");
    }
}

#[cfg(test)]
mod request_tests {
    use crate::testbench::Bench;

    #[test]
    fn plain_init_request_keeps_later_settings() {
        let mut b = Bench::new();
        let r = b.class_msg("NSMutableURLRequest", "alloc", &[]);
        let r = b.msg(r, "init", &[]);
        assert_eq!(b.msg(r, "URL", &[]), 0);
        let m = b.msg(r, "HTTPMethod", &[]);
        assert_eq!(b.to_string(m).unwrap(), "GET");
        let s = b.string("http://example.com/a?b=1");
        let u = b.class_msg("NSURL", "URLWithString:", &[s]);
        b.msg(r, "setURL:", &[u]);
        let post = b.string("POST");
        b.msg(r, "setHTTPMethod:", &[post]);
        let got = b.msg(r, "URL", &[]);
        let text = b.msg(got, "absoluteString", &[]);
        assert_eq!(b.to_string(text).unwrap(), "http://example.com/a?b=1");
        let m = b.msg(r, "HTTPMethod", &[]);
        assert_eq!(b.to_string(m).unwrap(), "POST");
    }
}

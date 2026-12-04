use crate::foundation::string::new_string;
use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::msg;
use crate::objc::msg_class;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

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

fn url_copy_net_location(m: &mut Machine) {
    let (url,): (Id,) = m.args();
    let host = if url == NIL { NIL } else { msg(m, url, "host", &[]) };
    if host == NIL {
        m.ret_u32(NIL);
        return;
    }
    let part = |m: &mut Machine, sel: &str| {
        let o = msg(m, url, sel, &[]);
        if o == NIL {
            return None;
        }
        let d = msg(m, o, "description", &[]);
        Some(to_rust(m, d))
    };
    let mut out = String::new();
    if let Some(u) = part(m, "user") {
        out.push_str(&u);
        if let Some(p) = part(m, "password") {
            out.push(':');
            out.push_str(&p);
        }
        out.push('@');
    }
    out.push_str(&to_rust(m, host));
    if let Some(p) = part(m, "port") {
        out.push(':');
        out.push_str(&p);
    }
    let r = new_string(m, &out);
    m.ret_u32(r);
}

fn url_copy_host_name(m: &mut Machine) {
    let (url,): (Id,) = m.args();
    let h = if url == NIL { NIL } else { msg(m, url, "host", &[]) };
    let r = if h == NIL { NIL } else { crate::objc::retain(m, h) };
    m.ret_u32(r);
}

fn url_copy_query_string(m: &mut Machine) {
    let (url, _leave): (Id, Id) = m.args();
    let q = if url == NIL { NIL } else { msg(m, url, "query", &[]) };
    let r = if q == NIL { NIL } else { objc::retain(m, q) };
    m.ret_u32(r);
}

fn url_copy_path(m: &mut Machine) {
    let (url,): (Id,) = m.args();
    let r = if url == NIL {
        NIL
    } else {
        let p = msg(m, url, "path", &[]);
        let text = if p == NIL { String::new() } else { to_rust(m, p) };
        let mut out = String::new();
        for b in text.bytes() {
            if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        new_string(m, &out)
    };
    m.ret_u32(r);
}

fn url_create_data_from_resource(m: &mut Machine) {
    let (_alloc, url, data_out, props_out, _desired, err_out): (GuestPtr, Id, GuestPtr, GuestPtr, Id, GuestPtr) = m.args();
    let data = match url_path_string(m, url) {
        Some(_) => msg_class(m, "NSData", "dataWithContentsOfURL:", &[url]),
        None => NIL,
    };
    let ok = data != NIL;
    if data_out != 0 {
        let d = if ok { objc::retain(m, data) } else { NIL };
        m.mem_mut().write_u32(data_out, d);
    }
    if props_out != 0 {
        let p = if ok { crate::foundation::dictionary::new_dict(m, &[]) } else { NIL };
        m.mem_mut().write_u32(props_out, p);
    }
    if err_out != 0 {
        let code: i32 = if ok { 0 } else if url_path_string(m, url).is_some() { -12 } else { -11 };
        m.mem_mut().write_u32(err_out, code as u32);
    }
    m.ret_bool(ok);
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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFURLGetFileSystemRepresentation", url_get_file_system_representation),
    ("_CFURLCopyFileSystemPath", url_copy_file_system_path),
    ("_CFURLCopyPath", url_copy_path),
    ("_CFURLCreateAbsoluteURLWithBytes", url_create_absolute_with_bytes),
    ("_CFURLCopyQueryString", url_copy_query_string),
    ("_CFURLCopyHostName", url_copy_host_name),
    ("_CFURLCopyNetLocation", url_copy_net_location),
    ("_CFURLCreateDataAndPropertiesFromResource", url_create_data_from_resource),
    ("_CFURLCreateCopyDeletingLastPathComponent", url_copy_deleting_last),
    ("_CFURLCreateCopyAppendingPathComponent", url_copy_appending),
    ("_CFURLCopyLastPathComponent", url_copy_last_component),
    ("_CFURLCopyPathExtension", url_copy_extension),
    ("_CFURLCreateWithFileSystemPath", url_create_with_fs_path),
    ("_CFURLCreateFromFileSystemRepresentation", url_create_from_fs_rep),
    ("_CFURLCreateStringByReplacingPercentEscapesUsingEncoding", replace_percent_escapes),
    ("_CFURLCreateStringByReplacingPercentEscapes", replace_percent_escapes),
    ("_CFURLCreateWithString", url_create_with_string),
    ("_CFURLCreateWithBytes", url_create_with_bytes),
    ("_CFURLCopyScheme", url_copy_scheme),
    ("_CFURLCopyUserName", url_copy_user),
    ("_CFURLCopyPassword", url_copy_password),
    ("_CFURLGetString", url_get_string),
];

fn url_create_with_string(m: &mut Machine) {
    let (_alloc, s, base): (GuestPtr, Id, Id) = m.args();
    let cls = objc::class_named(m, "NSURL");
    let u = if base == NIL { msg(m, cls, "URLWithString:", &[s]) } else { msg(m, cls, "URLWithString:relativeToURL:", &[s, base]) };
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn url_create_with_bytes(m: &mut Machine) {
    let (_alloc, bytes, len, enc, base): (GuestPtr, GuestPtr, u32, u32, Id) = m.args();
    let raw = m.mem().bytes(bytes, len).to_vec();
    let text = match enc {
        0x0600 | 0x0201 | 0x0500 | 0x08000100 => String::from_utf8_lossy(&raw).into_owned(),
        _ => m.crash(&format!("CFURLCreateWithBytes with string encoding {enc:#x} is not implemented")),
    };
    let s = crate::foundation::string::new_autoreleased(m, &text);
    let cls = objc::class_named(m, "NSURL");
    let u = if base == NIL { msg(m, cls, "URLWithString:", &[s]) } else { msg(m, cls, "URLWithString:relativeToURL:", &[s, base]) };
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn url_create_absolute_with_bytes(m: &mut Machine) {
    let (_alloc, bytes, len, enc, base, _compat): (GuestPtr, GuestPtr, u32, u32, Id, u32) = m.args();
    let raw = m.mem().bytes(bytes, len).to_vec();
    let text = match enc {
        0x0600 | 0x0201 | 0x0500 | 0x08000100 => String::from_utf8_lossy(&raw).into_owned(),
        _ => m.crash(&format!("CFURLCreateAbsoluteURLWithBytes with string encoding {enc:#x} is not implemented")),
    };
    let s = crate::foundation::string::new_autoreleased(m, &text);
    let cls = objc::class_named(m, "NSURL");
    let u = if base == NIL { msg(m, cls, "URLWithString:", &[s]) } else { msg(m, cls, "URLWithString:relativeToURL:", &[s, base]) };
    let abs = if u == NIL { NIL } else { msg(m, u, "absoluteURL", &[]) };
    let r = if abs == NIL { NIL } else { objc::retain(m, abs) };
    m.ret_u32(r);
}

fn url_copy_scheme(m: &mut Machine) {
    let (u,): (Id,) = m.args();
    let s = msg(m, u, "scheme", &[]);
    let r = objc::retain(m, s);
    m.ret_u32(r);
}

fn url_copy_user(m: &mut Machine) {
    let (u,): (Id,) = m.args();
    let s = msg(m, u, "user", &[]);
    let r = objc::retain(m, s);
    m.ret_u32(r);
}

fn url_copy_password(m: &mut Machine) {
    let (u,): (Id,) = m.args();
    let s = msg(m, u, "password", &[]);
    let r = objc::retain(m, s);
    m.ret_u32(r);
}

fn url_get_string(m: &mut Machine) {
    let (u,): (Id,) = m.args();
    let r = msg(m, u, "relativeString", &[]);
    m.ret_u32(r);
}

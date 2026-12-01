use super::string::{new_autoreleased, to_rust, StringData};
use crate::objc::{self, autorelease, free_object, msg, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const MAC_ROMAN_HIGH: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF,
    0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4,
    0x00A8, 0x2260, 0x00C6, 0x00D8, 0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1,
    0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0x00F7, 0x25CA,
    0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC,
    0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

pub fn decode_bytes(bytes: &[u8], enc: u32) -> Option<String> {
    match enc {
        4 => String::from_utf8(bytes.to_vec()).ok(),
        1 => bytes.iter().all(|b| *b < 0x80).then(|| bytes.iter().map(|b| *b as char).collect()),
        5 | 12 => Some(bytes.iter().map(|b| *b as char).collect()),
        30 => Some(bytes.iter().map(|b| if *b < 0x80 { *b as char } else { char::from_u32(MAC_ROMAN_HIGH[(*b - 0x80) as usize] as u32).unwrap_or('?') }).collect()),
        10 | 0x9400_0100 | 0x9000_0100 => {
            let be = enc == 0x9000_0100 || (enc == 10 && bytes.starts_with(&[0xFE, 0xFF]));
            let body = if enc == 10 && (bytes.starts_with(&[0xFE, 0xFF]) || bytes.starts_with(&[0xFF, 0xFE])) { &bytes[2..] } else { bytes };
            let units: Vec<u16> = body.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

fn default_cstring_encoding(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(30);
}

fn set_string(m: &mut Machine, this: Id, s: String) {
    m.objc.set_host(this, StringData { s, cstr: None });
}

fn init_with_cstring(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    if p == 0 {
        free_object(m, this);
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString initWithCString:]: NULL cString");
    }
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let s = decode_bytes(&bytes, 30).unwrap_or_default();
    set_string(m, this, s);
    m.ret_u32(this);
}

fn init_with_bytes_no_copy(m: &mut Machine) {
    let (this, _sel, p, len, enc, free_when_done): (Id, Sel, GuestPtr, u32, u32, bool) = m.args();
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(p, len).to_vec() };
    let decoded = decode_bytes(&bytes, enc);
    if free_when_done && p != 0 {
        m.heap.free(p);
    }
    match decoded {
        Some(s) => {
            set_string(m, this, s);
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn init_with_characters_no_copy(m: &mut Machine) {
    let (this, _sel, p, len, free_when_done): (Id, Sel, GuestPtr, u32, bool) = m.args();
    let units: Vec<u16> = (0..len).map(|i| m.mem().read_u16(p + i * 2)).collect();
    if free_when_done && p != 0 {
        m.heap.free(p);
    }
    set_string(m, this, super::string::from_utf16(&units));
    m.ret_u32(this);
}

fn padding(m: &mut Machine) {
    let (this, _sel, len, pad, start): (Id, Sel, u32, Id, u32) = m.args();
    let units = super::string::utf16(&to_rust(m, this));
    let pad_units = super::string::utf16(&to_rust(m, pad));
    let len = len as usize;
    let out: Vec<u16> = if units.len() >= len {
        units[..len].to_vec()
    } else {
        if pad_units.is_empty() || start as usize >= pad_units.len() {
            objc::raise_exception(m, "NSRangeException", "-[NSString stringByPaddingToLength:withString:startingAtIndex:]: out of range padIndex");
        }
        let mut v = units.clone();
        let mut i = start as usize;
        while v.len() < len {
            v.push(pad_units[i % pad_units.len()]);
            i += 1;
        }
        v
    };
    let r = new_autoreleased(m, &String::from_utf16_lossy(&out));
    m.ret_u32(r);
}

fn url_path_on_disk(m: &mut Machine, url: Id) -> Option<std::path::PathBuf> {
    if url == NIL || msg(m, url, "isFileURL", &[]) & 0xff == 0 {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    let p = to_rust(m, p);
    m.fs.resolve(&p).map(|h| h.host)
}

fn data_with_url_options(m: &mut Machine) {
    let (_cls, _sel, url, _opts, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(Ok(b)) => {
            let r = super::data::new_data_autoreleased(m, &b);
            m.ret_u32(r);
            return;
        }
        crate::net::urlconn::Contents::Done(Err(f)) => {
            if err != 0 {
                let e = crate::net::urlconn::error_object(m, &f);
                m.mem_mut().write_u32(err, e);
            }
            m.ret_u32(NIL);
            return;
        }
        crate::net::urlconn::Contents::NotRemote => {}
    }
    let bytes = url_path_on_disk(m, url).and_then(|p| std::fs::read(p).ok());
    match bytes {
        Some(b) => {
            let r = super::data::new_data_autoreleased(m, &b);
            m.ret_u32(r);
        }
        None => {
            if err != 0 {
                let is_file = url != NIL && msg(m, url, "isFileURL", &[]) & 0xff != 0;
                let e = if is_file {
                    super::error::new_error(m, "NSCocoaErrorDomain", 260, "The file couldn\u{2019}t be opened because there is no such file.")
                } else {
                    super::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.")
                };
                m.mem_mut().write_u32(err, e);
            }
            m.ret_u32(NIL);
        }
    }
}

fn dictionary_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let r = if url_path_on_disk(m, url).is_some() {
        let guest = msg(m, url, "path", &[]);
        msg(m, cls, "dictionaryWithContentsOfFile:", &[guest])
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn control_character_set(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let set: std::collections::BTreeSet<u32> = (0..0x20).chain(0x7F..0xA0).chain([0xAD, 0x200B, 0x200C, 0x200D, 0x200E, 0x200F, 0x2028, 0x2029, 0xFEFF]).collect();
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, super::charset::CharSet::Explicit(set));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn bundle_for_class(m: &mut Machine) {
    let (cls, _sel, _c): (Class, Sel, Class) = m.args();
    let r = msg(m, cls, "mainBundle", &[]);
    m.ret_u32(r);
}

fn localized_failure_reason(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let info = msg(m, this, "userInfo", &[]);
    let r = if info == NIL {
        NIL
    } else {
        let k = super::string::get_or_constant(m, "NSLocalizedFailureReason");
        msg(m, info, "objectForKey:", &[k])
    };
    m.ret_u32(r);
}

fn url_string(m: &mut Machine, this: Id) -> String {
    let s = msg(m, this, "absoluteString", &[]);
    to_rust(m, s)
}

fn resource_specifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let r = match s.find(':') {
        Some(i) if s[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) => new_autoreleased(m, &s[i + 1..]),
        _ => new_autoreleased(m, &s),
    };
    m.ret_u32(r);
}

fn parameter_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = url_string(m, this);
    let without_scheme_host = s.split_once("://").map(|(_, rest)| rest.find('/').map(|i| &rest[i..]).unwrap_or("")).unwrap_or(&s);
    let path = without_scheme_host.split(['?', '#']).next().unwrap_or("");
    let r = match path.find(';') {
        Some(i) => new_autoreleased(m, &path[i + 1..]),
        None => NIL,
    };
    m.ret_u32(r);
}

fn not_a_number(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, super::number::NumberData::Double(f64::NAN));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ResponseData {
    pub url: Id,
    pub mime: Id,
    pub length: i64,
    pub encoding: Id,
    pub status: i32,
    pub headers: Id,
}

fn response(m: &mut Machine, this: Id) -> Option<&ResponseData> {
    m.objc.host::<ResponseData>(this)
}

fn response_init(m: &mut Machine) {
    let (this, _sel, url, mime, length, enc): (Id, Sel, Id, Id, i32, Id) = m.args();
    let url = objc::retain(m, url);
    let mime = if mime == NIL { NIL } else { msg(m, mime, "copy", &[]) };
    let enc = if enc == NIL { NIL } else { msg(m, enc, "copy", &[]) };
    m.objc.set_host(this, ResponseData { url, mime, length: length as i64, encoding: enc, status: 200, headers: NIL });
    m.ret_u32(this);
}

fn response_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.url).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_mime(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.mime).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.length).unwrap_or(-1);
    m.ret_u64(r as u64);
}

fn response_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.encoding).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_filename(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let url = response(m, this).map(|d| d.url).unwrap_or(NIL);
    let r = if url == NIL {
        new_autoreleased(m, "Unknown")
    } else {
        msg(m, url, "lastPathComponent", &[])
    };
    m.ret_u32(r);
}

fn http_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.status).unwrap_or(0);
    m.ret_i32(r);
}

fn http_headers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = response(m, this).map(|d| d.headers).unwrap_or(NIL);
    let r = if h == NIL { super::dictionary::new_dict(m, &[]) } else { objc::retain(m, h) };
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn status_text(code: i32) -> &'static str {
    match code {
        100 => "continue",
        101 => "switching protocols",
        200 => "no error",
        201 => "created",
        202 => "accepted",
        203 => "non-authoritative information",
        204 => "no content",
        205 => "reset content",
        206 => "partial content",
        300 => "multiple choices",
        301 => "moved permanently",
        302 => "found",
        303 => "see other",
        304 => "not modified",
        305 => "needs proxy",
        307 => "temporarily redirected",
        400 => "bad request",
        401 => "unauthorized",
        402 => "payment required",
        403 => "forbidden",
        404 => "not found",
        405 => "method not allowed",
        406 => "unacceptable",
        407 => "proxy authentication required",
        408 => "request timed out",
        409 => "conflict",
        410 => "no longer exists",
        411 => "length required",
        412 => "precondition failed",
        413 => "request too large",
        414 => "requested URL too long",
        415 => "unsupported media type",
        416 => "requested range not satisfiable",
        417 => "expectation failed",
        500 => "internal server error",
        501 => "unimplemented",
        502 => "bad gateway",
        503 => "service unavailable",
        504 => "gateway timed out",
        505 => "unsupported version",
        _ => "server error",
    }
}

fn localized_status(m: &mut Machine) {
    let (_cls, _sel, code): (Class, Sel, i32) = m.args();
    let r = new_autoreleased(m, status_text(code));
    m.ret_u32(r);
}

fn response_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = response(m, this) {
        let all = [d.url, d.mime, d.encoding, d.headers];
        super::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn set_all_headers(m: &mut Machine) {
    let (this, _sel, dict): (Id, Sel, Id) = m.args();
    let pairs = if dict == NIL { Vec::new() } else { super::dictionary::entries(m, dict) };
    let mut headers = Vec::new();
    for (k, v) in pairs {
        let ks = to_rust(m, k);
        let vs = to_rust(m, v);
        headers.push((ks, vs));
    }
    if let Some(d) = m.objc.host_mut::<super::url::RequestData>(this) {
        for (k, v) in headers {
            d.headers.retain(|(hk, _)| !hk.eq_ignore_ascii_case(&k));
            d.headers.push((k, v));
        }
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSString",
        class_methods: &[("defaultCStringEncoding", default_cstring_encoding)],
        instance_methods: &[
            ("initWithCString:", init_with_cstring),
            ("initWithBytesNoCopy:length:encoding:freeWhenDone:", init_with_bytes_no_copy),
            ("initWithCharactersNoCopy:length:freeWhenDone:", init_with_characters_no_copy),
            ("stringByPaddingToLength:withString:startingAtIndex:", padding),
        ],
    },
    CategoryTemplate { class: "NSData", class_methods: &[("dataWithContentsOfURL:options:error:", data_with_url_options)], instance_methods: &[] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[("dictionaryWithContentsOfURL:", dictionary_with_url)], instance_methods: &[] },
    CategoryTemplate { class: "NSCharacterSet", class_methods: &[("controlCharacterSet", control_character_set)], instance_methods: &[] },
    CategoryTemplate { class: "NSBundle", class_methods: &[("bundleForClass:", bundle_for_class)], instance_methods: &[] },
    CategoryTemplate { class: "NSError", class_methods: &[], instance_methods: &[("localizedFailureReason", localized_failure_reason)] },
    CategoryTemplate {
        class: "NSURL",
        class_methods: &[],
        instance_methods: &[("resourceSpecifier", resource_specifier), ("parameterString", parameter_string)],
    },
    CategoryTemplate { class: "NSDecimalNumber", class_methods: &[("notANumber", not_a_number)], instance_methods: &[] },
    CategoryTemplate {
        class: "NSURLResponse",
        class_methods: &[],
        instance_methods: &[
            ("initWithURL:MIMEType:expectedContentLength:textEncodingName:", response_init),
            ("URL", response_url),
            ("MIMEType", response_mime),
            ("expectedContentLength", response_length),
            ("textEncodingName", response_encoding),
            ("suggestedFilename", response_filename),
            ("dealloc", response_dealloc),
        ],
    },
    CategoryTemplate {
        class: "NSHTTPURLResponse",
        class_methods: &[("localizedStringForStatusCode:", localized_status)],
        instance_methods: &[("statusCode", http_status), ("allHeaderFields", http_headers)],
    },
    CategoryTemplate { class: "NSMutableURLRequest", class_methods: &[], instance_methods: &[("setAllHTTPHeaderFields:", set_all_headers)] },
];

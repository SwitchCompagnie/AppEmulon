use super::string::{new_autoreleased, to_rust};
use super::util::obj_equal;
use crate::objc::{self, msg, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn c_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "UTF8String", &[]);
    m.ret_u32(r);
}

fn compare_options_range(m: &mut Machine) {
    let (this, _sel, other, opts, loc, len): (Id, Sel, Id, u32, u32, u32) = m.args();
    let sub = msg(m, this, "substringWithRange:", &[loc, len]);
    let r = msg(m, sub, "compare:options:", &[other, opts]);
    m.ret_u32(r);
}

fn compare_options_range_locale(m: &mut Machine) {
    let (this, _sel, other, opts, loc, len, _locale): (Id, Sel, Id, u32, u32, u32, Id) = m.args();
    let r = msg(m, this, "compare:options:range:", &[other, opts, loc, len]);
    m.ret_u32(r);
}

fn read_with_detected_encoding(m: &mut Machine, this: Id, path: Id, used: GuestPtr, err: GuestPtr) -> Id {
    let p = to_rust(m, path);
    let bytes = m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok());
    let enc = match bytes.as_deref() {
        Some([0xff, 0xfe, ..]) | Some([0xfe, 0xff, ..]) => 10,
        Some(b) if std::str::from_utf8(b).is_ok() => 4,
        Some(_) => 5,
        None => 4,
    };
    let r = msg(m, this, "initWithContentsOfFile:encoding:error:", &[path, enc, err]);
    if r != NIL && used != 0 {
        m.mem_mut().write_u32(used, enc);
    }
    r
}

fn init_with_file_used_encoding(m: &mut Machine) {
    let (this, _sel, path, used, err): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let r = read_with_detected_encoding(m, this, path, used, err);
    m.ret_u32(r);
}

enum UrlSource {
    File(Id),
    Bytes(Vec<u8>),
    Failed,
    Blocked,
}

fn url_source(m: &mut Machine, url: Id, err: GuestPtr) -> UrlSource {
    match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => UrlSource::Blocked,
        crate::net::urlconn::Contents::Done(Ok(b)) => UrlSource::Bytes(b),
        crate::net::urlconn::Contents::Done(Err(f)) => {
            if err != 0 {
                let e = crate::net::urlconn::error_object(m, &f);
                m.mem_mut().write_u32(err, e);
            }
            UrlSource::Failed
        }
        crate::net::urlconn::Contents::NotRemote => match url_path_or_error(m, url, err) {
            Some(p) => UrlSource::File(p),
            None => UrlSource::Failed,
        },
    }
}

fn string_from_bytes(m: &mut Machine, this: Id, bytes: &[u8], enc: u32, err: GuestPtr) -> Id {
    let d = super::data::new_data_autoreleased(m, bytes);
    let r = msg(m, this, "initWithData:encoding:", &[d, enc]);
    if r == NIL && err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 261, "The file couldn\u{2019}t be opened using the specified text encoding.");
        m.mem_mut().write_u32(err, e);
    }
    r
}

fn url_path_or_error(m: &mut Machine, url: Id, err: GuestPtr) -> Option<Id> {
    let s = super::url::url_string(m, url);
    if s.starts_with("file:") {
        return Some(msg(m, url, "path", &[]));
    }
    if err != 0 {
        let e = super::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
        m.mem_mut().write_u32(err, e);
    }
    None
}

fn string_with_url_encoding(m: &mut Machine) {
    let (cls, _sel, url, enc, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let r = match url_source(m, url, err) {
        UrlSource::Blocked => return,
        UrlSource::File(p) => msg(m, cls, "stringWithContentsOfFile:encoding:error:", &[p, enc, err]),
        UrlSource::Bytes(b) => {
            let o = msg(m, cls, "alloc", &[]);
            let r = string_from_bytes(m, o, &b, enc, err);
            if r == NIL { NIL } else { objc::autorelease(m, r) }
        }
        UrlSource::Failed => NIL,
    };
    m.ret_u32(r);
}

fn string_with_url_used_encoding(m: &mut Machine) {
    let (cls, _sel, url, used, err): (Class, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let source = match url_source(m, url, err) {
        UrlSource::Blocked => return,
        UrlSource::File(p) => Some(p),
        UrlSource::Bytes(b) => {
            let enc = if std::str::from_utf8(&b).is_ok() { 4 } else { 5 };
            let o = msg(m, cls, "alloc", &[]);
            let r = string_from_bytes(m, o, &b, enc, err);
            if r != NIL && used != 0 {
                m.mem_mut().write_u32(used, enc);
            }
            let r = if r == NIL { NIL } else { objc::autorelease(m, r) };
            m.ret_u32(r);
            return;
        }
        UrlSource::Failed => None,
    };
    let r = match source {
        Some(p) => {
            let o = msg(m, cls, "alloc", &[]);
            let r = read_with_detected_encoding(m, o, p, used, err);
            if r == NIL { NIL } else { objc::autorelease(m, r) }
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn init_with_url_encoding(m: &mut Machine) {
    let (this, _sel, url, enc, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let r = match url_source(m, url, err) {
        UrlSource::Blocked => return,
        UrlSource::File(p) => msg(m, this, "initWithContentsOfFile:encoding:error:", &[p, enc, err]),
        UrlSource::Bytes(b) => string_from_bytes(m, this, &b, enc, err),
        UrlSource::Failed => {
            objc::release(m, this);
            NIL
        }
    };
    m.ret_u32(r);
}

fn description_with_locale(m: &mut Machine) {
    let (this, _sel, _locale): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "description", &[]);
    m.ret_u32(r);
}

fn decimal_with_string_locale(m: &mut Machine) {
    let (cls, _sel, s, _locale): (Class, Sel, Id, Id) = m.args();
    let r = msg(m, cls, "decimalNumberWithString:", &[s]);
    m.ret_u32(r);
}

fn set_items(m: &mut Machine, s: Id) -> Vec<Id> {
    super::set::items_of(m, s)
}

fn contains_item(m: &mut Machine, list: &[Id], o: Id) -> bool {
    list.iter().any(|x| obj_equal(m, *x, o))
}

fn intersect_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mine = set_items(m, this);
    let theirs = set_items(m, other);
    for o in mine {
        if !contains_item(m, &theirs, o) {
            msg(m, this, "removeObject:", &[o]);
        }
    }
}

fn is_subset(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mine = set_items(m, this);
    let theirs = set_items(m, other);
    let r = mine.iter().all(|o| contains_item(m, &theirs, *o));
    m.ret_bool(r);
}

fn is_equal_to_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        m.ret_bool(false);
        return;
    }
    let mine = set_items(m, this);
    let theirs = set_items(m, other);
    let r = mine.len() == theirs.len() && mine.iter().all(|o| contains_item(m, &theirs, *o));
    m.ret_bool(r);
}

fn is_equal_to_time_zone(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        m.ret_bool(false);
        return;
    }
    let a = msg(m, this, "name", &[]);
    let b = msg(m, other, "name", &[]);
    let r = to_rust(m, a) == to_rust(m, b);
    m.ret_bool(r);
}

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

fn perform_on_thread_modes(m: &mut Machine) {
    let (this, _sel, s, thread, arg, wait, _modes): (Id, Sel, Sel, Id, Id, bool, Id) = m.args();
    let sel = objc::sel(m, "performSelector:onThread:withObject:waitUntilDone:");
    super::thread::tail_send(m, this, sel, &[s, thread, arg, wait as u32]);
}

fn remove_observer_context(m: &mut Machine) {
    let (this, _sel, observer, path, _ctx): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let sel = objc::sel(m, "removeObserver:forKeyPath:");
    super::thread::tail_send(m, this, sel, &[observer, path]);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSString",
        class_methods: &[("stringWithContentsOfURL:encoding:error:", string_with_url_encoding), ("stringWithContentsOfURL:usedEncoding:error:", string_with_url_used_encoding)],
        instance_methods: &[
            ("cString", c_string),
            ("compare:options:range:", compare_options_range),
            ("compare:options:range:locale:", compare_options_range_locale),
            ("initWithContentsOfFile:usedEncoding:error:", init_with_file_used_encoding),
            ("initWithContentsOfURL:encoding:error:", init_with_url_encoding),
        ],
    },
    CategoryTemplate { class: "NSNumber", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
    CategoryTemplate { class: "NSDate", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
    CategoryTemplate { class: "NSArray", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
    CategoryTemplate {
        class: "NSSet",
        class_methods: &[],
        instance_methods: &[("descriptionWithLocale:", description_with_locale), ("isEqualToSet:", is_equal_to_set), ("isSubsetOfSet:", is_subset)],
    },
    CategoryTemplate { class: "NSMutableSet", class_methods: &[], instance_methods: &[("intersectSet:", intersect_set)] },
    CategoryTemplate { class: "NSDecimalNumber", class_methods: &[("decimalNumberWithString:locale:", decimal_with_string_locale)], instance_methods: &[] },
    CategoryTemplate { class: "NSTimeZone", class_methods: &[], instance_methods: &[("isEqualToTimeZone:", is_equal_to_time_zone)] },
    CategoryTemplate { class: "NSURL", class_methods: &[], instance_methods: &[("initWithScheme:host:path:", url_init_scheme_host_path)] },
    CategoryTemplate {
        class: "NSObject",
        class_methods: &[],
        instance_methods: &[("performSelector:onThread:withObject:waitUntilDone:modes:", perform_on_thread_modes), ("removeObserver:forKeyPath:context:", remove_observer_context)],
    },
];

use crate::foundation::number::{new_number, number_of, NumberData};
use crate::foundation::runloop::{RunLoopData, TimerData};
use crate::foundation::string::{get_or_constant, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    null_allocator: GuestPtr,
    constant_uuids: std::collections::HashMap<[u8; 16], Id>,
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

macro_rules! type_id_fn {
    ($f:ident, $v:expr) => {
        fn $f(m: &mut Machine) {
            m.ret_u32($v);
        }
    };
}

type_id_fn!(boolean_type_id, T_BOOLEAN);
type_id_fn!(date_formatter_type_id, T_DATE_FORMATTER);
type_id_fn!(date_type_id, T_DATE);
type_id_fn!(data_type_id, T_DATA);
type_id_fn!(number_type_id, T_NUMBER);
type_id_fn!(string_type_id, T_STRING);
type_id_fn!(http_message_type_id, T_HTTP_MESSAGE);

fn boolean_get_value(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let v = match number_of(m, b) {
        Some(n) => n.as_f64() != 0.0,
        None => m.crash(&format!("CFBooleanGetValue on non-boolean {b:#x}")),
    };
    m.ret_bool(v);
}

fn dictionary_create(m: &mut Machine) {
    let (_alloc, keys, values, n, kcb, vcb): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let mut pairs = Vec::new();
    for i in 0..n {
        let k = m.mem().read_u32(keys + i * 4);
        let v = m.mem().read_u32(values + i * 4);
        pairs.push((k, v));
    }
    if !super::cf2::callbacks_supported(m, kcb, vcb) {
        let r = super::cfdict::create(m, kcb, vcb, &pairs);
        m.ret_u32(r);
        return;
    }
    let r = crate::foundation::dictionary::new_dict(m, &pairs);
    m.ret_u32(r);
}

fn dictionary_get_count(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "count", &[]);
    m.ret_u32(r);
}

fn dictionary_get_keys_and_values(m: &mut Machine) {
    let (d, keys, values): (Id, GuestPtr, GuestPtr) = m.args();
    let all = msg(m, d, "allKeys", &[]);
    let list = crate::foundation::array::items_of(m, all);
    for (i, k) in list.into_iter().enumerate() {
        let off = i as u32 * 4;
        if keys != 0 {
            m.mem_mut().write_u32(keys + off, k);
        }
        if values != 0 {
            let v = msg(m, d, "objectForKey:", &[k]);
            m.mem_mut().write_u32(values + off, v);
        }
    }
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

fn error_create(m: &mut Machine) {
    let (_alloc, domain, code, keys, values, n): (GuestPtr, Id, i32, GuestPtr, GuestPtr, u32) = m.args();
    let pairs: Vec<(Id, Id)> = (0..n).map(|i| (m.mem().read_u32(keys + i * 4), m.mem().read_u32(values + i * 4))).collect();
    let info = crate::foundation::dictionary::new_dict(m, &pairs);
    let cls = objc::class_named(m, "NSError");
    let e = msg(m, cls, "alloc", &[]);
    let e = msg(m, e, "initWithDomain:code:userInfo:", &[domain, code as u32, info]);
    objc::release(m, info);
    m.ret_u32(e);
}

fn error_get_code(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let r = msg(m, e, "code", &[]);
    m.ret_u32(r);
}

fn error_get_domain(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let r = msg(m, e, "domain", &[]);
    m.ret_u32(r);
}

fn error_copy_description(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let d = msg(m, e, "localizedDescription", &[]);
    let r = objc::retain(m, d);
    m.ret_u32(r);
}

fn error_copy_user_info(m: &mut Machine) {
    let (e,): (Id,) = m.args();
    let d = msg(m, e, "userInfo", &[]);
    let r = if d == NIL { crate::foundation::dictionary::new_dict(m, &[]) } else { objc::retain(m, d) };
    m.ret_u32(r);
}

fn locale_get_system(m: &mut Machine) {
    let cls = objc::class_named(m, "NSLocale");
    let r = msg(m, cls, "systemLocale", &[]);
    m.ret_u32(r);
}

fn locale_copy_current(m: &mut Machine) {
    let cls = objc::class_named(m, "NSLocale");
    let l = msg(m, cls, "currentLocale", &[]);
    let r = objc::retain(m, l);
    m.ret_u32(r);
}

fn locale_copy_preferred_languages(m: &mut Machine) {
    let cls = objc::class_named(m, "NSLocale");
    let a = msg(m, cls, "preferredLanguages", &[]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

fn notification_center_post(m: &mut Machine) {
    let (center, name, object, info, _deliver): (Id, Id, Id, Id, bool) = m.args();
    let note = crate::foundation::notification::new_notification(m, name, object, info);
    msg(m, center, "postNotification:", &[note]);
}

fn locale_get_value(m: &mut Machine) {
    let (locale, key): (Id, Id) = m.args();
    let r = msg(m, locale, "objectForKey:", &[key]);
    m.ret_u32(r);
}

fn locale_get_identifier(m: &mut Machine) {
    let (locale,): (Id,) = m.args();
    let r = msg(m, locale, "localeIdentifier", &[]);
    m.ret_u32(r);
}

fn locale_country_code(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "kCFLocaleCountryCodeKey");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn locale_language_code(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "kCFLocaleLanguageCodeKey");
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn notification_remove_every(m: &mut Machine) {
    let (_center, observer): (Id, Id) = m.args();
    crate::foundation::notification::remove_c_observers(m, observer);
}

fn read_number(m: &mut Machine, ty: u32, p: GuestPtr) -> NumberData {
    let mem = m.mem();
    match ty {
        1 | 7 => NumberData::Int(mem.read_u8(p) as i8 as i64),
        2 | 8 => NumberData::Int(mem.read_u16(p) as i16 as i64),
        3 | 9 | 10 | 14 | 15 => NumberData::Int(mem.read_i32(p) as i64),
        4 | 11 => NumberData::Int(mem.read_u64(p) as i64),
        5 | 12 | 16 => NumberData::Float(mem.read_f32(p)),
        6 | 13 => NumberData::Double(mem.read_f64(p)),
        _ => m.crash(&format!("CFNumberCreate with invalid CFNumberType {ty}")),
    }
}

fn number_create(m: &mut Machine) {
    let (_alloc, ty, p): (GuestPtr, u32, GuestPtr) = m.args();
    let v = read_number(m, ty, p);
    let r = new_number(m, v);
    m.ret_u32(r);
}

fn number_formatter_create(m: &mut Machine) {
    let (_alloc, locale, style): (GuestPtr, Id, u32) = m.args();
    let cls = objc::class_named(m, "NSNumberFormatter");
    let f = msg(m, cls, "alloc", &[]);
    let f = msg(m, f, "init", &[]);
    msg(m, f, "setNumberStyle:", &[style]);
    if locale != NIL {
        msg(m, f, "setLocale:", &[locale]);
    }
    m.ret_u32(f);
}

fn number_formatter_value(m: &mut Machine) {
    let (f, s, rangep, ty, out): (Id, Id, GuestPtr, u32, GuestPtr) = m.args();
    let text = to_rust(m, s);
    let units: Vec<u16> = text.encode_utf16().collect();
    let (loc, len) = if rangep != 0 { (m.mem().read_u32(rangep) as usize, m.mem().read_u32(rangep + 4) as usize) } else { (0, units.len()) };
    let end = (loc + len).min(units.len());
    let sub = String::from_utf16_lossy(&units[loc.min(end)..end]);
    let subs = new_string(m, &sub);
    let n = msg(m, f, "numberFromString:", &[subs]);
    objc::release(m, subs);
    let Some(v) = (if n == NIL { None } else { number_of(m, n) }) else {
        m.ret_bool(false);
        return;
    };
    let ok = super::cf2::store_number(m, v, ty as i32, out);
    if ok && rangep != 0 {
        m.mem_mut().write_u32(rangep + 4, (end - loc) as u32);
    }
    m.ret_bool(ok);
}

fn app_name(m: &mut Machine, app: Id) -> String {
    let a = to_rust(m, app);
    if a == "kCFPreferencesCurrentApplication" { m.bundle.identifier().to_string() } else { a }
}

fn check_user_host(m: &mut Machine, user: Id, host: Id, what: &str) {
    let u = to_rust(m, user);
    let h = to_rust(m, host);
    if u != "kCFPreferencesCurrentUser" || (h != "kCFPreferencesAnyHost" && h != "kCFPreferencesCurrentHost") {
        m.crash(&format!("{what} for user {u} / host {h} is not implemented (only the current user)"));
    }
}

fn prefs_copy_app_value(m: &mut Machine) {
    let (key, app): (Id, Id) = m.args();
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    let v = crate::foundation::dictionary::get(m, store, key);
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn prefs_copy_key_list(m: &mut Machine) {
    let (app, user, host): (Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesCopyKeyList");
    let name = app_name(m, app);
    let domain = crate::foundation::defaults::named_domain(m, &name);
    let store = crate::foundation::dictionary::entries(m, domain);
    if store.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let keys: Vec<Id> = store.iter().map(|(k, _)| *k).collect();
    let r = crate::foundation::array::new_array(m, &keys);
    m.ret_u32(r);
}

fn prefs_set_value(m: &mut Machine) {
    let (key, value, app, user, host): (Id, Id, Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesSetValue");
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    if value == NIL {
        msg(m, store, "removeObjectForKey:", &[key]);
    } else {
        msg(m, store, "setObject:forKey:", &[value, key]);
    }
}

fn prefs_set_app_value(m: &mut Machine) {
    let (key, value, app): (Id, Id, Id) = m.args();
    let name = app_name(m, app);
    let store = crate::foundation::defaults::named_domain(m, &name);
    if value == NIL {
        msg(m, store, "removeObjectForKey:", &[key]);
    } else {
        msg(m, store, "setObject:forKey:", &[value, key]);
    }
}

fn prefs_app_synchronize(m: &mut Machine) {
    let (app,): (Id,) = m.args();
    let name = app_name(m, app);
    let ok = crate::foundation::defaults::synchronize_domain(m, &name);
    m.ret_bool(ok);
}

fn prefs_synchronize(m: &mut Machine) {
    let (app, user, host): (Id, Id, Id) = m.args();
    check_user_host(m, user, host, "CFPreferencesSynchronize");
    let name = app_name(m, app);
    let ok = crate::foundation::defaults::synchronize_domain(m, &name);
    m.ret_bool(ok);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TimerCallout {
    callout: GuestPtr,
    info: GuestPtr,
    release: GuestPtr,
}

fn absolute_now() -> f64 {
    crate::libc::time::unix_now() - crate::foundation::date::REFERENCE_EPOCH
}

fn timer_create(m: &mut Machine) {
    let (_alloc, fire, interval, _flags, _order, callout, ctx): (GuestPtr, f64, f64, u32, i32, GuestPtr, GuestPtr) = m.args();
    let (mut info, retain, release) = if ctx != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if retain != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let tcls = objc::class_named(m, "__CFRunLoopTimerCallout");
    let target = alloc_object(m, tcls);
    m.objc.set_host(target, TimerCallout { callout, info, release });
    let cls = objc::class_named(m, "NSTimer");
    let t = alloc_object(m, cls);
    let fire_at = m.now_seconds() + (fire - absolute_now()).max(0.0);
    let sel = objc::sel(m, "fire:");
    m.objc.set_host(
        t,
        TimerData {
            fire_at,
            interval: if interval <= 0.0 { 0.0001 } else { interval },
            repeats: interval > 0.0,
            target,
            selector: sel,
            user_info: NIL,
            valid: true,
            scheduled: false,
            thread: 0,
            firing: false,
            tolerance: 0.0,
        },
    );
    m.ret_u32(t);
}

fn callout_fire(m: &mut Machine) {
    let (this, _sel, timer): (Id, Sel, Id) = m.args();
    let Some((f, info)) = m.objc.host::<TimerCallout>(this).map(|c| (c.callout, c.info)) else { return };
    m.call_guest(f, &[timer, info]);
}

fn callout_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((info, release)) = m.objc.host::<TimerCallout>(this).map(|c| (c.info, c.release)) {
        if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

fn run_loop_add_timer(m: &mut Machine) {
    let (rl, t, _mode): (Id, Id, Id) = m.args();
    let tid = match m.objc.host::<RunLoopData>(rl) {
        Some(d) => d.thread,
        None => m.crash(&format!("CFRunLoopAddTimer on invalid run loop {rl:#x}")),
    };
    crate::foundation::runloop::add_timer_on(m, t, tid);
}

fn timer_invalidate(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    msg(m, t, "invalidate", &[]);
}

fn timer_set_next_fire(m: &mut Machine) {
    let (t, fire): (Id, f64) = m.args();
    let at = m.now_seconds() + (fire - absolute_now()).max(0.0);
    match m.objc.host_mut::<TimerData>(t) {
        Some(d) => d.fire_at = at,
        None => m.crash(&format!("CFRunLoopTimerSetNextFireDate on invalid timer {t:#x}")),
    }
}

const MAC_ROMAN_HIGH: [u16; 128] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1, 0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8, 0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3, 0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC, 0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF, 0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8, 0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211, 0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8, 0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB, 0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153, 0x2013, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0x00F7, 0x25CA, 0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02, 0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1, 0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC, 0x00D3, 0x00D4, 0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC, 0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

const ENC_MAC_ROMAN: u32 = 0;
const ENC_UNICODE: u32 = 0x0100;
const ENC_LATIN1: u32 = 0x0201;
const ENC_WIN_LATIN1: u32 = 0x0500;
const ENC_ASCII: u32 = 0x0600;
const ENC_UTF8: u32 = 0x0800_0100;
const ENC_UTF16BE: u32 = 0x1000_0100;
const ENC_UTF16LE: u32 = 0x1400_0100;
const ENC_UTF32: u32 = 0x0c00_0100;
const ENC_UTF32BE: u32 = 0x1800_0100;
const ENC_UTF32LE: u32 = 0x1c00_0100;

fn encode_char(c: char, enc: u32) -> Option<Vec<u8>> {
    let u = c as u32;
    match enc {
        ENC_UTF8 => Some(c.to_string().into_bytes()),
        ENC_ASCII => (u < 0x80).then(|| vec![u as u8]),
        ENC_LATIN1 | ENC_WIN_LATIN1 => (u < 0x100).then(|| vec![u as u8]),
        ENC_MAC_ROMAN => {
            if u < 0x80 {
                Some(vec![u as u8])
            } else {
                MAC_ROMAN_HIGH.iter().position(|x| *x as u32 == u).map(|i| vec![0x80 + i as u8])
            }
        }
        ENC_UNICODE | ENC_UTF16LE | ENC_UTF16BE => {
            let mut buf = [0u16; 2];
            let units = c.encode_utf16(&mut buf);
            Some(units.iter().flat_map(|w| if enc == ENC_UTF16BE { w.to_be_bytes() } else { w.to_le_bytes() }).collect())
        }
        ENC_UTF32 | ENC_UTF32LE => Some(u.to_le_bytes().to_vec()),
        ENC_UTF32BE => Some(u.to_be_bytes().to_vec()),
        _ => None,
    }
}

fn known_encoding(enc: u32) -> bool {
    matches!(enc, ENC_MAC_ROMAN | ENC_UNICODE | ENC_LATIN1 | ENC_WIN_LATIN1 | ENC_ASCII | ENC_UTF8 | ENC_UTF16BE | ENC_UTF16LE | ENC_UTF32 | ENC_UTF32BE | ENC_UTF32LE)
}

fn decode(bytes: &[u8], enc: u32, external: bool) -> Option<String> {
    match enc {
        ENC_UTF8 => {
            let b = if external && bytes.starts_with(&[0xef, 0xbb, 0xbf]) { &bytes[3..] } else { bytes };
            String::from_utf8(b.to_vec()).ok()
        }
        ENC_ASCII => bytes.iter().map(|b| (*b < 0x80).then_some(*b as char)).collect(),
        ENC_LATIN1 | ENC_WIN_LATIN1 => Some(bytes.iter().map(|b| *b as char).collect()),
        ENC_MAC_ROMAN => bytes.iter().map(|b| if *b < 0x80 { Some(*b as char) } else { char::from_u32(MAC_ROMAN_HIGH[(*b - 0x80) as usize] as u32) }).collect(),
        ENC_UNICODE | ENC_UTF16LE | ENC_UTF16BE => {
            let mut big = enc == ENC_UTF16BE;
            let mut b = bytes;
            if enc == ENC_UNICODE && b.len() >= 2 {
                if b[0] == 0xfe && b[1] == 0xff {
                    big = true;
                    b = &b[2..];
                } else if b[0] == 0xff && b[1] == 0xfe {
                    b = &b[2..];
                }
            }
            if b.len() % 2 != 0 {
                return None;
            }
            let units: Vec<u16> = b.chunks(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
            String::from_utf16(&units).ok()
        }
        ENC_UTF32 | ENC_UTF32LE | ENC_UTF32BE => {
            let mut big = enc == ENC_UTF32BE;
            let mut b = bytes;
            if enc == ENC_UTF32 && b.len() >= 4 {
                if b[..4] == [0, 0, 0xfe, 0xff] {
                    big = true;
                    b = &b[4..];
                } else if b[..4] == [0xff, 0xfe, 0, 0] {
                    b = &b[4..];
                }
            }
            if b.len() % 4 != 0 {
                return None;
            }
            b.chunks(4).map(|c| char::from_u32(if big { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) })).collect()
        }
        _ => None,
    }
}

fn require_encoding(m: &mut Machine, enc: u32, what: &str) {
    if !known_encoding(enc) {
        m.crash(&format!("{what} with CFStringEncoding {enc:#x} is not implemented"));
    }
}

fn bom(enc: u32) -> &'static [u8] {
    match enc {
        ENC_UNICODE => &[0xff, 0xfe],
        ENC_UTF32 => &[0xff, 0xfe, 0, 0],
        _ => &[],
    }
}

fn string_create_external(m: &mut Machine) {
    let (_alloc, s, enc, loss): (GuestPtr, Id, u32, u8) = m.args();
    require_encoding(m, enc, "CFStringCreateExternalRepresentation");
    let text = to_rust(m, s);
    let mut out = bom(enc).to_vec();
    for c in text.chars() {
        match encode_char(c, enc) {
            Some(b) => out.extend(b),
            None if loss != 0 => out.push(loss),
            None => {
                m.ret_u32(NIL);
                return;
            }
        }
    }
    let r = crate::foundation::data::new_data(m, &out);
    m.ret_u32(r);
}

fn string_from_bytes(m: &mut Machine, bytes: &[u8], enc: u32, external: bool, what: &str) -> Id {
    require_encoding(m, enc, what);
    match decode(bytes, enc, external) {
        Some(s) => new_string(m, &s),
        None => NIL,
    }
}

fn string_create_from_external(m: &mut Machine) {
    let (_alloc, d, enc): (GuestPtr, Id, u32) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, d);
    let r = string_from_bytes(m, &bytes, enc, true, "CFStringCreateFromExternalRepresentation");
    m.ret_u32(r);
}

fn string_create_with_bytes(m: &mut Machine) {
    let (_alloc, p, n, enc, external): (GuestPtr, GuestPtr, u32, u32, u8) = m.args();
    let bytes = if n > 0 { m.mem().bytes(p, n).to_vec() } else { Vec::new() };
    let r = string_from_bytes(m, &bytes, enc, external != 0, "CFStringCreateWithBytes");
    m.ret_u32(r);
}

fn string_create_cstring_no_copy(m: &mut Machine) {
    let (_alloc, p, enc, dealloc): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let r = string_from_bytes(m, &bytes, enc, false, "CFStringCreateWithCStringNoCopy");
    let null = null_allocator_value(m);
    if dealloc != null && !crate::frameworks::cfattributed::custom_deallocate(m, dealloc, p) && m.heap.is_live(p) {
        m.heap.free(p);
    }
    m.ret_u32(r);
}

fn data_create_no_copy(m: &mut Machine) {
    let (_alloc, p, n, dealloc): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let bytes = if p == 0 || n <= 0 { Vec::new() } else { m.mem().bytes(p, n as u32).to_vec() };
    let r = crate::foundation::data::new_data(m, &bytes);
    let null = null_allocator_value(m);
    if dealloc != null && p != 0 && !crate::frameworks::cfattributed::custom_deallocate(m, dealloc, p) && m.heap.is_live(p) {
        m.heap.free(p);
    }
    m.ret_u32(r);
}

fn utf16_range(m: &mut Machine, s: Id, loc: u32, len: u32, what: &str) -> Vec<u16> {
    let text = to_rust(m, s);
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = loc as usize + len as usize;
    if end > units.len() {
        m.crash(&format!("{what}: range {{{loc}, {len}}} beyond string length {}", units.len()));
    }
    units[loc as usize..end].to_vec()
}

fn string_get_bytes(m: &mut Machine) {
    let (s, loc, len, enc, loss, external, buf, max, used): (Id, u32, u32, u32, u8, u8, GuestPtr, i32, GuestPtr) = m.args();
    require_encoding(m, enc, "CFStringGetBytes");
    let units = utf16_range(m, s, loc, len, "CFStringGetBytes");
    let mut out: Vec<u8> = if external != 0 { bom(enc).to_vec() } else { Vec::new() };
    let mut converted = 0usize;
    let mut i = 0usize;
    while i < units.len() {
        let (c, step) = match char::decode_utf16(units[i..].iter().copied()).next() {
            Some(Ok(c)) => (Some(c), c.len_utf16()),
            _ => (None, 1),
        };
        let bytes = match c.and_then(|c| encode_char(c, enc)) {
            Some(b) => b,
            None if loss != 0 => vec![loss],
            None => break,
        };
        if buf != 0 && out.len() + bytes.len() > max.max(0) as usize {
            break;
        }
        out.extend(bytes);
        converted += step;
        i += step;
    }
    if buf != 0 {
        m.mem_mut().write_bytes(buf, &out);
    }
    if used != 0 {
        m.mem_mut().write_u32(used, out.len() as u32);
    }
    m.ret_u32(converted as u32);
}

fn string_get_characters(m: &mut Machine) {
    let (s, loc, len, buf): (Id, u32, u32, GuestPtr) = m.args();
    let units = utf16_range(m, s, loc, len, "CFStringGetCharacters");
    for (i, u) in units.iter().enumerate() {
        m.mem_mut().write_u16(buf + i as u32 * 2, *u);
    }
}

fn string_get_characters_ptr(m: &mut Machine) {
    m.ret_u32(0);
}

fn string_get_fastest_encoding(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let ascii = to_rust(m, s).is_ascii();
    m.ret_u32(if ascii { 0 } else { ENC_UNICODE });
}

fn string_lowercase(m: &mut Machine) {
    let (s, _locale): (Id, Id) = m.args();
    let text = to_rust(m, s).to_lowercase();
    let n = new_string(m, &text);
    msg(m, s, "setString:", &[n]);
    objc::release(m, n);
}

fn string_uppercase(m: &mut Machine) {
    let (s, _locale): (Id, Id) = m.args();
    let text = to_rust(m, s).to_uppercase();
    let n = new_string(m, &text);
    msg(m, s, "setString:", &[n]);
    objc::release(m, n);
}

fn locale_create(m: &mut Machine) {
    let (_alloc, identifier): (GuestPtr, Id) = m.args();
    let cls = objc::class_named(m, "NSLocale");
    let l = msg(m, cls, "alloc", &[]);
    let r = msg(m, l, "initWithLocaleIdentifier:", &[identifier]);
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

fn string_trim_whitespace(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let text = to_rust(m, s);
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{85}' || c == '\u{a0}');
    if trimmed.len() != text.len() {
        let n = new_string(m, trimmed);
        msg(m, s, "setString:", &[n]);
        objc::release(m, n);
    }
}

fn number_compare(m: &mut Machine) {
    let (a, b, _ctx): (Id, Id, GuestPtr) = m.args();
    let r = msg(m, a, "compare:", &[b]);
    m.ret_u32(r);
}

fn date_create(m: &mut Machine) {
    let (_alloc, t): (GuestPtr, f64) = m.args();
    let r = crate::foundation::date::new_date(m, t);
    m.ret_u32(r);
}

fn date_get_absolute_time(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    if d == NIL {
        m.crash("CFDateGetAbsoluteTime called with NULL");
    }
    let t = crate::foundation::date::interval_of(m, d);
    m.ret_f64(t);
}

fn date_compare(m: &mut Machine) {
    let (a, b, _ctx): (Id, Id, GuestPtr) = m.args();
    let x = crate::foundation::date::interval_of(m, a);
    let y = crate::foundation::date::interval_of(m, b);
    m.ret_i32(if x < y { -1 } else if x > y { 1 } else { 0 });
}

fn date_get_time_interval_since_date(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    let x = crate::foundation::date::interval_of(m, a);
    let y = crate::foundation::date::interval_of(m, b);
    m.ret_f64(x - y);
}

fn url_get_string(m: &mut Machine) {
    let (u,): (Id,) = m.args();
    let r = msg(m, u, "relativeString", &[]);
    m.ret_u32(r);
}

fn uuid_get_bytes(m: &mut Machine) {
    let (dest, u): (GuestPtr, Id) = m.args();
    match m.objc.host::<super::cf::UuidData>(u).map(|d| d.0) {
        Some(b) => m.mem_mut().write_bytes(dest, &b),
        None if objc::is_kind_of(m, u, "NSUUID") => {
            msg(m, u, "getUUIDBytes:", &[dest]);
        }
        None => m.crash(&format!("CFUUIDGetUUIDBytes on non-UUID {u:#x}")),
    }
}

fn uuid_arg_bytes(m: &Machine) -> [u8; 16] {
    let sp = m.cpu.sp();
    let words = [m.cpu.reg(1), m.cpu.reg(2), m.cpu.reg(3), m.mem().read_u32(sp)];
    let mut b = [0u8; 16];
    for (i, w) in words.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    b
}

fn uuid_byte_args(m: &Machine) -> [u8; 16] {
    let sp = m.cpu.sp();
    let mut b = [0u8; 16];
    for (i, v) in b.iter_mut().enumerate() {
        *v = if i < 3 { m.cpu.reg(i + 1) } else { m.mem().read_u32(sp + (i as u32 - 3) * 4) } as u8;
    }
    b
}

fn new_uuid(m: &mut Machine, b: [u8; 16]) -> Id {
    let cls = objc::class_named(m, "__NSCFUUID");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, super::cf::UuidData(b));
    o
}

fn uuid_create_from_uuid_bytes(m: &mut Machine) {
    let b = uuid_arg_bytes(m);
    let r = new_uuid(m, b);
    m.ret_u32(r);
}

fn uuid_create_with_bytes(m: &mut Machine) {
    let b = uuid_byte_args(m);
    let r = new_uuid(m, b);
    m.ret_u32(r);
}

fn uuid_constant_with_bytes(m: &mut Machine) {
    let b = uuid_byte_args(m);
    if let Some(o) = m.fw.cf5.constant_uuids.get(&b) {
        let o = *o;
        m.ret_u32(o);
        return;
    }
    let o = new_uuid(m, b);
    m.objc.refcounts.remove(&o);
    m.fw.cf5.constant_uuids.insert(b, o);
    m.ret_u32(o);
}

fn stub_binder(m: &mut Machine) {
    m.crash("dyld_stub_binder was called: lazy symbol pointers are bound at load time, so a lazy stub reached an unbound slot");
}

fn null_allocator_value(m: &mut Machine) -> GuestPtr {
    if m.fw.cf5.null_allocator == 0 {
        let p = m.alloc_static(16);
        m.mem_mut().fill(p, 0, 16);
        m.fw.cf5.null_allocator = p;
    }
    m.fw.cf5.null_allocator
}

fn k_allocator_null(m: &mut Machine) -> GuestPtr {
    let v = null_allocator_value(m);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, v);
    c
}

fn zero_block(m: &mut Machine, size: u32) -> GuestPtr {
    let p = m.alloc_static(size);
    m.mem_mut().fill(p, 0, size);
    p
}

fn objc_empty(m: &mut Machine) -> GuestPtr {
    zero_block(m, 16)
}

fn edge_insets_zero(m: &mut Machine) -> GuestPtr {
    zero_block(m, 16)
}

fn window_level_normal(m: &mut Machine) -> GuestPtr {
    zero_block(m, 4)
}

fn cm_time_zero(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 24);
    m.mem_mut().write_u32(p + 8, 1);
    m.mem_mut().write_u32(p + 12, 1);
    p
}

fn f64_cell(m: &mut Machine, v: f64) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &v.to_le_bytes());
    p
}

fn absolute_time_since_1970(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 978_307_200.0)
}

fn absolute_time_since_1904(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 3_061_152_000.0)
}

fn trait_direct_interaction(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(1u64 << 13).to_le_bytes());
    p
}

fn string_cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_cell(m, $v) })*
    };
}

strings! {
    s_av_interruption => "AVAudioSessionInterruptionNotification",
    s_av_format_id => "AVFormatIDKey",
    s_av_sample_rate => "AVSampleRateKey",
    s_av_channels => "AVNumberOfChannelsKey",
    s_av_pcm_bits => "AVLinearPCMBitDepthKey",
    s_av_pcm_big => "AVLinearPCMIsBigEndianKey",
    s_av_pcm_float => "AVLinearPCMIsFloatKey",
    s_av_pcm_non_interleaved => "AVLinearPCMIsNonInterleaved",
    s_av_quality => "AVEncoderAudioQualityKey",
    s_av_bit_rate => "AVEncoderBitRateKey",
    s_av_bit_rate_per_channel => "AVEncoderBitRatePerChannelKey",
    s_av_bit_depth_hint => "AVEncoderBitDepthHintKey",
    s_av_src_quality => "AVSampleRateConverterAudioQualityKey",
    s_av_interruption_option => "AVAudioSessionInterruptionOptionKey",
    s_av_interruption_type => "AVAudioSessionInterruptionTypeKey",
    s_av_port_speaker => "Speaker",
    s_av_port_headphones => "Headphones",
    s_av_gravity_aspect => "AVLayerVideoGravityResizeAspect",
    s_av_did_play_to_end => "AVPlayerItemDidPlayToEndTimeNotification",
    s_file_creation_date => "NSFileCreationDate",
    s_file_posix => "NSFilePosixPermissions",
    s_font_attr => "NSFont",
    s_fg_color_attr => "NSColor",
    s_paragraph_attr => "NSParagraphStyle",
    s_locale_identifier => "locale:identifier",
    s_url_failing_string => "NSErrorFailingURLStringKey",
    s_url_failing_url => "NSErrorFailingURLKey",
    s_url_error_key => "NSURL",
    s_url_is_directory => "NSURLIsDirectoryKey",
    s_url_excluded_backup => "NSURLIsExcludedFromBackupKey",
    s_url_name => "NSURLNameKey",
    s_url_parent => "NSURLParentDirectoryURLKey",
    s_url_is_regular => "NSURLIsRegularFileKey",
    s_url_file_size => "NSURLFileSizeKey",
    s_url_total_file_size => "NSURLTotalFileSizeKey",
    s_url_allocated_size => "NSURLFileAllocatedSizeKey",
    s_url_total_allocated_size => "NSURLTotalFileAllocatedSizeKey",
    s_url_creation_date => "NSURLCreationDateKey",
    s_url_modification_date => "NSURLContentModificationDateKey",
    s_url_access_date => "NSURLContentAccessDateKey",
    s_url_attribute_date => "NSURLAttributeModificationDateKey",
    s_url_is_symlink => "NSURLIsSymbolicLinkKey",
    s_url_is_hidden => "NSURLIsHiddenKey",
    s_url_is_readable => "NSURLIsReadableKey",
    s_url_is_writable => "NSURLIsWritableKey",
    s_url_resource_type => "NSURLFileResourceTypeKey",
    s_url_type_directory => "NSURLFileResourceTypeDirectory",
    s_url_type_regular => "NSURLFileResourceTypeRegular",
    s_sk_item_id => "id",
    s_app_status_frame_changed => "UIApplicationDidChangeStatusBarFrameNotification",
    s_app_status_orientation_changed => "UIApplicationDidChangeStatusBarOrientationNotification",
    s_app_memory_warning => "UIApplicationDidReceiveMemoryWarningNotification",
    s_launch_source_app => "UIApplicationLaunchOptionsSourceApplicationKey",
    s_launch_url => "UIApplicationLaunchOptionsURLKey",
    s_launch_user_activity_dictionary => "UIApplicationLaunchOptionsUserActivityDictionaryKey",
    s_launch_user_activity => "UIApplicationLaunchOptionsUserActivityKey",
    s_user_activity_browsing_web => "NSUserActivityTypeBrowsingWeb",
    s_protected_available => "UIApplicationProtectedDataDidBecomeAvailable",
    s_protected_unavailable => "UIApplicationProtectedDataWillBecomeUnavailable",
    s_significant_time => "UIApplicationSignificantTimeChangeNotification",
    s_status_frame_key => "UIApplicationStatusBarFrameUserInfoKey",
    s_status_frame_will => "UIApplicationWillChangeStatusBarFrameNotification",
    s_status_orientation_will => "UIApplicationWillChangeStatusBarOrientationNotification",
    s_battery_level => "UIDeviceBatteryLevelDidChangeNotification",
    s_battery_state => "UIDeviceBatteryStateDidChangeNotification",
    s_proximity => "UIDeviceProximityStateDidChangeNotification",
    s_kb_did_change_frame => "UIKeyboardDidChangeFrameNotification",
    s_kb_will_change_frame => "UIKeyboardWillChangeFrameNotification",
    s_table_selection => "UITableViewSelectionDidChangeNotification",
    s_window_key => "UIWindowDidBecomeKeyNotification",
    s_window_visible => "UIWindowDidBecomeVisibleNotification",
    s_window_resign => "UIWindowDidResignKeyNotification",
    s_fill_both => "both",
    s_fill_forwards => "forwards",
    s_timing_ease_in_out => "easeInEaseOut",
    s_timing_ease_in => "easeIn",
    s_timing_ease_out => "easeOut",
    s_timing_linear => "linear",
    s_error_description => "NSDescription",
    s_addrinfo_failure => "kCFGetAddrInfoFailureKey",
    s_prefs_any_host => "kCFPreferencesAnyHost",
    s_prefs_any_user => "kCFPreferencesAnyUser",
    s_prefs_current_host => "kCFPreferencesCurrentHost",
    s_prefs_current_user => "kCFPreferencesCurrentUser",
    s_prefs_current_app => "kCFPreferencesCurrentApplication",
    s_http_autoredirect => "kCFStreamPropertyHTTPShouldAutoredirect",
    s_ut_tag_spec => "UTTypeTagSpecification",
    s_ut_image => "public.image",
    s_fill_removed => "removed",
    s_gravity_resize => "resize",
    s_filter_linear => "linear",
    s_filter_nearest => "nearest",
    s_filter_trilinear => "trilinear",
    s_gravity_resize_aspect => "resizeAspect",
    s_gravity_resize_aspect_fill => "resizeAspectFill",
    s_gravity_center => "center",
    s_gravity_top => "top",
    s_gravity_bottom => "bottom",
    s_gravity_left => "left",
    s_gravity_right => "right",
    s_gravity_top_left => "topLeft",
    s_gravity_top_right => "topRight",
    s_gravity_bottom_left => "bottomLeft",
    s_gravity_bottom_right => "bottomRight",
    s_cn_ssid => "SSID",
    s_cn_bssid => "BSSID",
    s_cn_ssid_data => "SSIDDATA",
    s_route_change => "AVAudioSessionRouteChangeNotification",
    s_route_change_reason => "AVAudioSessionRouteChangeReasonKey",
    s_silence_secondary => "AVAudioSessionSilenceSecondaryAudioHintNotification",
    s_movie_source_type => "MPMovieSourceTypeAvailableNotification",
    s_av_media_audio => "soun",
    s_av_media_video => "vide",
    s_ct_font_attr => "NSFont",
    s_ct_fg_color_attr => "CTForegroundColor",
    s_ct_ligature_attr => "NSLigature",
    s_ct_stroke_color_attr => "CTStrokeColor",
    s_ct_stroke_width_attr => "NSStrokeWidth",
    s_undefined_key_exception => "NSUnknownKeyException",
    s_defaults_did_change => "NSUserDefaultsDidChangeNotification",
    s_ca_animation_paced => "paced",
    s_ab_phone_iphone => "iPhone",
    s_ab_phone_main => "_$!<Main>!$_",
    s_ab_phone_mobile => "_$!<Mobile>!$_",
    s_ct_paragraph_attr => "NSParagraphStyle",
    s_ct_underline_attr => "NSUnderline",
    s_stream_close_native => "kCFStreamPropertyShouldCloseNativeSocket",
    s_stream_native_handle => "kCFStreamPropertySocketNativeHandle",
    s_stream_ssl_level => "kCFStreamSSLLevel",
    s_stream_level_negotiated => "kCFStreamSocketSecurityLevelNegotiatedSSL",
    s_malloc_exception => "NSMallocException",
    s_capture_720 => "AVCaptureSessionPreset1280x720",
    s_capture_480 => "AVCaptureSessionPreset640x480",
    s_capture_low => "AVCaptureSessionPresetLow",
    s_capture_medium => "AVCaptureSessionPresetMedium",
    s_cv_pixel_format => "PixelFormatType",
    s_playlist_name => "name",
    s_playlist_id => "playlistPersistentID",
    s_picker_original => "UIImagePickerControllerOriginalImage",
    s_picker_edited => "UIImagePickerControllerEditedImage",
}

fn int_cell(m: &mut Machine, v: i32) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, v as u32);
    p
}

fn d_stream_ssl(m: &mut Machine) -> GuestPtr {
    int_cell(m, 3)
}

fn d_stream_socks(m: &mut Machine) -> GuestPtr {
    int_cell(m, 5)
}

fn d_stream_net_services(m: &mut Machine) -> GuestPtr {
    int_cell(m, 10)
}

fn d_stream_mach(m: &mut Machine) -> GuestPtr {
    int_cell(m, 11)
}

fn d_stream_net_db(m: &mut Machine) -> GuestPtr {
    int_cell(m, 12)
}

fn d_stream_system_configuration(m: &mut Machine) -> GuestPtr {
    int_cell(m, 13)
}

fn d_nsobject_isa_offset(m: &mut Machine) -> GuestPtr {
    int_cell(m, 0)
}

fn cm_time_make(m: &mut Machine) {
    let (dest, (value, timescale)): (GuestPtr, (i64, i32)) = m.args_stret();
    let mem = m.mem_mut();
    mem.write_u64(dest, value as u64);
    mem.write_u32(dest + 8, timescale as u32);
    mem.write_u32(dest + 12, 1);
    mem.write_u64(dest + 16, 0);
}

fn cm_time_get_seconds(m: &mut Machine) {
    let (value, timescale, flags, _epoch): (i64, i32, u32, i64) = m.args();
    let r = if flags & 1 == 0 {
        f64::NAN
    } else if flags & 0x1c != 0 {
        if flags & 4 != 0 {
            f64::INFINITY
        } else if flags & 8 != 0 {
            f64::NEG_INFINITY
        } else {
            f64::NAN
        }
    } else if timescale == 0 {
        f64::NAN
    } else {
        value as f64 / timescale as f64
    };
    m.ret_f64(r);
}

fn array_matches(m: &mut Machine, a: Id, loc: u32, len: u32, v: u32) -> Vec<u32> {
    let items = match super::cf3::raw_items(m, a) {
        Some(raw) => raw,
        None => crate::foundation::array::items_of(m, a),
    };
    let end = loc.saturating_add(len);
    if end as usize > items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("CFArray range {loc}+{len} is beyond the {} values", items.len()));
    }
    let raw = super::cf3::raw_items(m, a).is_some();
    let mut out = Vec::new();
    for i in loc..end {
        let x = items[i as usize];
        if if raw { x == v } else { crate::foundation::array::same(m, a, x, v) } {
            out.push(i);
        }
    }
    out
}

fn array_first_index_of(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = array_matches(m, a, loc, len, v).first().map(|i| *i as i32).unwrap_or(-1);
    m.ret_i32(r);
}

fn array_last_index_of(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = array_matches(m, a, loc, len, v).last().map(|i| *i as i32).unwrap_or(-1);
    m.ret_i32(r);
}

fn array_contains_value(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = !array_matches(m, a, loc, len, v).is_empty();
    m.ret_bool(r);
}

fn array_count_of_value(m: &mut Machine) {
    let (a, loc, len, v): (Id, u32, u32, u32) = m.args();
    let r = array_matches(m, a, loc, len, v).len() as u32;
    m.ret_u32(r);
}

fn array_get_values(m: &mut Machine) {
    let (a, loc, len, out): (Id, u32, u32, GuestPtr) = m.args();
    for i in 0..len {
        let v = msg(m, a, "objectAtIndex:", &[loc + i]);
        m.mem_mut().write_u32(out + i * 4, v);
    }
}

fn array_replace_values(m: &mut Machine) {
    let (a, loc, len, values, count): (Id, u32, u32, GuestPtr, u32) = m.args();
    let n = msg(m, a, "count", &[]);
    if loc > n || loc + len > n {
        objc::raise_exception(m, "NSRangeException", "CFArrayReplaceValues: range out of bounds");
    }
    for _ in 0..len {
        msg(m, a, "removeObjectAtIndex:", &[loc]);
    }
    for i in 0..count {
        let v = m.mem().read_u32(values + i * 4);
        msg(m, a, "insertObject:atIndex:", &[v, loc + i]);
    }
}

fn data_get_mutable_byte_ptr(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "mutableBytes", &[]);
    m.ret_u32(r);
}

fn data_set_length(m: &mut Machine) {
    let (d, n): (Id, u32) = m.args();
    msg(m, d, "setLength:", &[n]);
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

fn run_loop_remove_timer(m: &mut Machine) {
    let (_rl, t, _mode): (Id, Id, Id) = m.args();
    let was = match m.objc.host_mut::<TimerData>(t) {
        Some(d) => std::mem::replace(&mut d.scheduled, false),
        None => false,
    };
    if was {
        m.fw.foundation.timers.retain(|x| *x != t);
        objc::release(m, t);
    }
}

fn run_loop_contains_timer(m: &mut Machine) {
    let (rl, t, _mode): (Id, Id, Id) = m.args();
    let thread = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|d| d.thread);
    let r = m.objc.host::<TimerData>(t).is_some_and(|d| d.valid && d.scheduled && thread.is_none_or(|x| x == d.thread));
    m.ret_bool(r);
}

fn string_create_with_bytes_no_copy(m: &mut Machine) {
    let (_alloc, p, n, enc, external, dealloc): (GuestPtr, GuestPtr, u32, u32, u8, GuestPtr) = m.args();
    let bytes = if n > 0 { m.mem().bytes(p, n).to_vec() } else { Vec::new() };
    let r = string_from_bytes(m, &bytes, enc, external != 0, "CFStringCreateWithBytesNoCopy");
    let null = null_allocator_value(m);
    if dealloc != null && p != 0 && !crate::frameworks::cfattributed::custom_deallocate(m, dealloc, p) && m.heap.is_live(p) {
        m.heap.free(p);
    }
    m.ret_u32(r);
}

fn utf16_at(m: &Machine, p: GuestPtr, n: u32) -> String {
    let units: Vec<u16> = (0..n).map(|i| m.mem().read_u16(p + i * 2)).collect();
    String::from_utf16_lossy(&units)
}

fn string_create_mutable_external(m: &mut Machine) {
    let (_alloc, chars, n, _cap, _dealloc): (GuestPtr, GuestPtr, u32, u32, GuestPtr) = m.args();
    let text = if chars == 0 { String::new() } else { utf16_at(m, chars, n) };
    let r = crate::foundation::string::new_mutable_string(m, &text);
    m.ret_u32(r);
}

fn string_set_external_chars(m: &mut Machine) {
    let (s, chars, n, _cap): (Id, GuestPtr, u32, u32) = m.args();
    let text = if chars == 0 { String::new() } else { utf16_at(m, chars, n) };
    let t = new_string(m, &text);
    msg(m, s, "setString:", &[t]);
    objc::release(m, t);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFDataCreateWithBytesNoCopy", data_create_no_copy),
    ("_CMTimeMake", cm_time_make),
    ("_CMTimeGetSeconds", cm_time_get_seconds),
    ("_CFArrayGetValues", array_get_values),
    ("_CFArrayGetFirstIndexOfValue", array_first_index_of),
    ("_CFArrayGetLastIndexOfValue", array_last_index_of),
    ("_CFArrayContainsValue", array_contains_value),
    ("_CFArrayGetCountOfValue", array_count_of_value),
    ("_CFArrayReplaceValues", array_replace_values),
    ("_CFDataGetMutableBytePtr", data_get_mutable_byte_ptr),
    ("_CFDataSetLength", data_set_length),
    ("_CFEqual", cf_equal),
    ("_CFHash", cf_hash),
    ("_CFRunLoopRemoveTimer", run_loop_remove_timer),
    ("_CFRunLoopContainsTimer", run_loop_contains_timer),
    ("_CFStringCreateWithBytesNoCopy", string_create_with_bytes_no_copy),
    ("_CFStringCreateMutableWithExternalCharactersNoCopy", string_create_mutable_external),
    ("_CFStringSetExternalCharactersNoCopy", string_set_external_chars),
    ("_CFGetTypeID", get_type_id),
    ("_CFBooleanGetTypeID", boolean_type_id),
    ("_CFDateFormatterGetTypeID", date_formatter_type_id),
    ("_CFDataGetTypeID", data_type_id),
    ("_CFNumberGetTypeID", number_type_id),
    ("_CFStringGetTypeID", string_type_id),
    ("_CFHTTPMessageGetTypeID", http_message_type_id),
    ("_CFBooleanGetValue", boolean_get_value),
    ("_CFDictionaryCreate", dictionary_create),
    ("_CFDictionaryGetCount", dictionary_get_count),
    ("_CFDictionaryGetKeysAndValues", dictionary_get_keys_and_values),
    ("_CFCopyDescription", copy_description),
    ("_CFErrorCreateWithUserInfoKeysAndValues", error_create),
    ("_CFErrorGetCode", error_get_code),
    ("_CFErrorGetDomain", error_get_domain),
    ("_CFErrorCopyDescription", error_copy_description),
    ("_CFErrorCopyUserInfo", error_copy_user_info),
    ("_CFLocaleGetSystem", locale_get_system),
    ("_CFLocaleCopyCurrent", locale_copy_current),
    ("_CFLocaleGetValue", locale_get_value),
    ("_CFLocaleGetIdentifier", locale_get_identifier),
    ("_CFLocaleCopyPreferredLanguages", locale_copy_preferred_languages),
    ("_CFNotificationCenterPostNotification", notification_center_post),
    ("_CFNotificationCenterRemoveEveryObserver", notification_remove_every),
    ("_CFNumberCreate", number_create),
    ("_CFNumberFormatterCreate", number_formatter_create),
    ("_CFNumberFormatterGetValueFromString", number_formatter_value),
    ("_CFPreferencesCopyAppValue", prefs_copy_app_value),
    ("_CFPreferencesCopyKeyList", prefs_copy_key_list),
    ("_CFPreferencesSetValue", prefs_set_value),
    ("_CFPreferencesSynchronize", prefs_synchronize),
    ("_CFPreferencesSetAppValue", prefs_set_app_value),
    ("_CFPreferencesAppSynchronize", prefs_app_synchronize),
    ("_CFRunLoopTimerCreate", timer_create),
    ("_CFRunLoopAddTimer", run_loop_add_timer),
    ("_CFRunLoopTimerInvalidate", timer_invalidate),
    ("_CFRunLoopTimerSetNextFireDate", timer_set_next_fire),
    ("_CFStringCreateExternalRepresentation", string_create_external),
    ("_CFStringCreateFromExternalRepresentation", string_create_from_external),
    ("_CFStringCreateWithBytes", string_create_with_bytes),
    ("_CFStringCreateWithCStringNoCopy", string_create_cstring_no_copy),
    ("_CFStringGetBytes", string_get_bytes),
    ("_CFStringGetCharacters", string_get_characters),
    ("_CFStringGetCharactersPtr", string_get_characters_ptr),
    ("_CFStringGetFastestEncoding", string_get_fastest_encoding),
    ("_CFStringLowercase", string_lowercase),
    ("_CFStringUppercase", string_uppercase),
    ("_CFLocaleCreate", locale_create),
    ("_CFURLCopyScheme", url_copy_scheme),
    ("_CFURLCopyUserName", url_copy_user),
    ("_CFURLCopyPassword", url_copy_password),
    ("_CFStringTrimWhitespace", string_trim_whitespace),
    ("_CFNumberCompare", number_compare),
    ("_CFDateCreate", date_create),
    ("_CFDateGetAbsoluteTime", date_get_absolute_time),
    ("_CFDateCompare", date_compare),
    ("_CFDateGetTimeIntervalSinceDate", date_get_time_interval_since_date),
    ("_CFDateGetTypeID", date_type_id),
    ("_CFURLGetString", url_get_string),
    ("_CFUUIDGetUUIDBytes", uuid_get_bytes),
    ("_CFUUIDCreateFromUUIDBytes", uuid_create_from_uuid_bytes),
    ("_CFUUIDCreateWithBytes", uuid_create_with_bytes),
    ("_CFUUIDGetConstantUUIDWithBytes", uuid_constant_with_bytes),
    ("dyld_stub_binder", stub_binder),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFAllocatorNull", k_allocator_null),
    ("_kCFLocaleCountryCode", locale_country_code),
    ("_kCFLocaleLanguageCode", locale_language_code),
    ("__objc_empty_cache", objc_empty),
    ("__objc_empty_vtable", objc_empty),
    ("_UIEdgeInsetsZero", edge_insets_zero),
    ("_UIWindowLevelNormal", window_level_normal),
    ("_kCMTimeZero", cm_time_zero),
    ("_AVAudioSessionInterruptionNotification", s_av_interruption),
    ("_AVAudioSessionInterruptionOptionKey", s_av_interruption_option),
    ("_AVAudioSessionInterruptionTypeKey", s_av_interruption_type),
    ("_AVAudioSessionPortBuiltInSpeaker", s_av_port_speaker),
    ("_AVAudioSessionPortHeadphones", s_av_port_headphones),
    ("_AVLayerVideoGravityResizeAspect", s_av_gravity_aspect),
    ("_AVPlayerItemDidPlayToEndTimeNotification", s_av_did_play_to_end),
    ("_NSFileCreationDate", s_file_creation_date),
    ("_NSFilePosixPermissions", s_file_posix),
    ("_NSFontAttributeName", s_font_attr),
    ("_NSForegroundColorAttributeName", s_fg_color_attr),
    ("_NSParagraphStyleAttributeName", s_paragraph_attr),
    ("_NSLocaleIdentifier", s_locale_identifier),
    ("_NSURLErrorFailingURLStringErrorKey", s_url_failing_string),
    ("_NSURLErrorFailingURLErrorKey", s_url_failing_url),
    ("_kCFAbsoluteTimeIntervalSince1970", absolute_time_since_1970),
    ("_kCFAbsoluteTimeIntervalSince1904", absolute_time_since_1904),
    ("_UIAccessibilityTraitAllowsDirectInteraction", trait_direct_interaction),
    ("_NSURLErrorKey", s_url_error_key),
    ("_NSURLIsDirectoryKey", s_url_is_directory),
    ("_NSURLIsExcludedFromBackupKey", s_url_excluded_backup),
    ("_NSURLNameKey", s_url_name),
    ("_NSURLParentDirectoryURLKey", s_url_parent),
    ("_NSURLIsRegularFileKey", s_url_is_regular),
    ("_NSURLFileSizeKey", s_url_file_size),
    ("_NSURLTotalFileSizeKey", s_url_total_file_size),
    ("_NSURLFileAllocatedSizeKey", s_url_allocated_size),
    ("_NSURLTotalFileAllocatedSizeKey", s_url_total_allocated_size),
    ("_NSURLCreationDateKey", s_url_creation_date),
    ("_NSURLContentModificationDateKey", s_url_modification_date),
    ("_NSURLContentAccessDateKey", s_url_access_date),
    ("_NSURLAttributeModificationDateKey", s_url_attribute_date),
    ("_NSURLIsSymbolicLinkKey", s_url_is_symlink),
    ("_NSURLIsHiddenKey", s_url_is_hidden),
    ("_NSURLIsReadableKey", s_url_is_readable),
    ("_NSURLIsWritableKey", s_url_is_writable),
    ("_NSURLFileResourceTypeKey", s_url_resource_type),
    ("_NSURLFileResourceTypeDirectory", s_url_type_directory),
    ("_NSURLFileResourceTypeRegular", s_url_type_regular),
    ("_SKStoreProductParameterITunesItemIdentifier", s_sk_item_id),
    ("_UIApplicationDidChangeStatusBarFrameNotification", s_app_status_frame_changed),
    ("_UIApplicationDidChangeStatusBarOrientationNotification", s_app_status_orientation_changed),
    ("_UIApplicationDidReceiveMemoryWarningNotification", s_app_memory_warning),
    ("_UIApplicationLaunchOptionsSourceApplicationKey", s_launch_source_app),
    ("_UIApplicationLaunchOptionsURLKey", s_launch_url),
    ("_UIApplicationLaunchOptionsUserActivityDictionaryKey", s_launch_user_activity_dictionary),
    ("_UIApplicationLaunchOptionsUserActivityKey", s_launch_user_activity),
    ("_NSUserActivityTypeBrowsingWeb", s_user_activity_browsing_web),
    ("_UIApplicationProtectedDataDidBecomeAvailable", s_protected_available),
    ("_UIApplicationProtectedDataWillBecomeUnavailable", s_protected_unavailable),
    ("_UIApplicationSignificantTimeChangeNotification", s_significant_time),
    ("_UIApplicationStatusBarFrameUserInfoKey", s_status_frame_key),
    ("_UIApplicationWillChangeStatusBarFrameNotification", s_status_frame_will),
    ("_UIApplicationWillChangeStatusBarOrientationNotification", s_status_orientation_will),
    ("_UIDeviceBatteryLevelDidChangeNotification", s_battery_level),
    ("_UIDeviceBatteryStateDidChangeNotification", s_battery_state),
    ("_UIDeviceProximityStateDidChangeNotification", s_proximity),
    ("_UIKeyboardDidChangeFrameNotification", s_kb_did_change_frame),
    ("_UIKeyboardWillChangeFrameNotification", s_kb_will_change_frame),
    ("_UITableViewSelectionDidChangeNotification", s_table_selection),
    ("_UIWindowDidBecomeKeyNotification", s_window_key),
    ("_UIWindowDidBecomeVisibleNotification", s_window_visible),
    ("_UIWindowDidResignKeyNotification", s_window_resign),
    ("_kCAFillModeBoth", s_fill_both),
    ("_kCAFillModeForwards", s_fill_forwards),
    ("_kCAFillModeRemoved", s_fill_removed),
    ("_kCAGravityResize", s_gravity_resize),
    ("_kCAFilterLinear", s_filter_linear),
    ("_kCAFilterNearest", s_filter_nearest),
    ("_kCAFilterTrilinear", s_filter_trilinear),
    ("_kCAGravityResizeAspect", s_gravity_resize_aspect),
    ("_kCAGravityResizeAspectFill", s_gravity_resize_aspect_fill),
    ("_kCAGravityCenter", s_gravity_center),
    ("_kCAGravityTop", s_gravity_top),
    ("_kCAGravityBottom", s_gravity_bottom),
    ("_kCAGravityLeft", s_gravity_left),
    ("_kCAGravityRight", s_gravity_right),
    ("_kCAGravityTopLeft", s_gravity_top_left),
    ("_kCAGravityTopRight", s_gravity_top_right),
    ("_kCAGravityBottomLeft", s_gravity_bottom_left),
    ("_kCAGravityBottomRight", s_gravity_bottom_right),
    ("_kCNNetworkInfoKeySSID", s_cn_ssid),
    ("_kCNNetworkInfoKeyBSSID", s_cn_bssid),
    ("_kCNNetworkInfoKeySSIDData", s_cn_ssid_data),
    ("_AVAudioSessionRouteChangeNotification", s_route_change),
    ("_AVAudioSessionRouteChangeReasonKey", s_route_change_reason),
    ("_AVAudioSessionSilenceSecondaryAudioHintNotification", s_silence_secondary),
    ("_MPMovieSourceTypeAvailableNotification", s_movie_source_type),
    ("_AVMediaTypeAudio", s_av_media_audio),
    ("_AVMediaTypeVideo", s_av_media_video),
    ("_kCTFontAttributeName", s_ct_font_attr),
    ("_kCTForegroundColorAttributeName", s_ct_fg_color_attr),
    ("_kCTLigatureAttributeName", s_ct_ligature_attr),
    ("_kCTStrokeColorAttributeName", s_ct_stroke_color_attr),
    ("_kCTStrokeWidthAttributeName", s_ct_stroke_width_attr),
    ("_NSUndefinedKeyException", s_undefined_key_exception),
    ("_AVFormatIDKey", s_av_format_id),
    ("_AVSampleRateKey", s_av_sample_rate),
    ("_AVNumberOfChannelsKey", s_av_channels),
    ("_AVLinearPCMBitDepthKey", s_av_pcm_bits),
    ("_AVLinearPCMIsBigEndianKey", s_av_pcm_big),
    ("_AVLinearPCMIsFloatKey", s_av_pcm_float),
    ("_AVLinearPCMIsNonInterleaved", s_av_pcm_non_interleaved),
    ("_AVEncoderAudioQualityKey", s_av_quality),
    ("_AVEncoderBitRateKey", s_av_bit_rate),
    ("_AVEncoderBitRatePerChannelKey", s_av_bit_rate_per_channel),
    ("_AVEncoderBitDepthHintKey", s_av_bit_depth_hint),
    ("_AVSampleRateConverterAudioQualityKey", s_av_src_quality),
    ("_NSUserDefaultsDidChangeNotification", s_defaults_did_change),
    ("_kCAAnimationPaced", s_ca_animation_paced),
    ("_kABPersonPhoneIPhoneLabel", s_ab_phone_iphone),
    ("_kABPersonPhoneMainLabel", s_ab_phone_main),
    ("_kABPersonPhoneMobileLabel", s_ab_phone_mobile),
    ("_kCTParagraphStyleAttributeName", s_ct_paragraph_attr),
    ("_kCTUnderlineStyleAttributeName", s_ct_underline_attr),
    ("_kCFStreamPropertyShouldCloseNativeSocket", s_stream_close_native),
    ("_kCFStreamPropertySocketNativeHandle", s_stream_native_handle),
    ("_kCFStreamSSLLevel", s_stream_ssl_level),
    ("_kCFStreamSocketSecurityLevelNegotiatedSSL", s_stream_level_negotiated),
    ("_NSMallocException", s_malloc_exception),
    ("_AVCaptureSessionPreset1280x720", s_capture_720),
    ("_AVCaptureSessionPreset640x480", s_capture_480),
    ("_AVCaptureSessionPresetLow", s_capture_low),
    ("_AVCaptureSessionPresetMedium", s_capture_medium),
    ("_kCVPixelBufferPixelFormatTypeKey", s_cv_pixel_format),
    ("_MPMediaPlaylistPropertyName", s_playlist_name),
    ("_MPMediaPlaylistPropertyPersistentID", s_playlist_id),
    ("_UIImagePickerControllerOriginalImage", s_picker_original),
    ("_UIImagePickerControllerEditedImage", s_picker_edited),
    ("_kCFStreamErrorDomainSSL", d_stream_ssl),
    ("_kCFStreamErrorDomainSOCKS", d_stream_socks),
    ("_kCFStreamErrorDomainNetServices", d_stream_net_services),
    ("_kCFStreamErrorDomainMach", d_stream_mach),
    ("_kCFStreamErrorDomainNetDB", d_stream_net_db),
    ("_kCFStreamErrorDomainSystemConfiguration", d_stream_system_configuration),
    ("_OBJC_IVAR_$_NSObject.isa", d_nsobject_isa_offset),
    ("_kCAMediaTimingFunctionEaseInEaseOut", s_timing_ease_in_out),
    ("_kCAMediaTimingFunctionEaseIn", s_timing_ease_in),
    ("_kCAMediaTimingFunctionEaseOut", s_timing_ease_out),
    ("_kCAMediaTimingFunctionLinear", s_timing_linear),
    ("_kCFErrorDescriptionKey", s_error_description),
    ("_kCFGetAddrInfoFailureKey", s_addrinfo_failure),
    ("_kCFPreferencesAnyHost", s_prefs_any_host),
    ("_kCFPreferencesAnyUser", s_prefs_any_user),
    ("_kCFPreferencesCurrentHost", s_prefs_current_host),
    ("_kCFPreferencesCurrentUser", s_prefs_current_user),
    ("_kCFPreferencesCurrentApplication", s_prefs_current_app),
    ("_kCFStreamPropertyHTTPShouldAutoredirect", s_http_autoredirect),
    ("_kUTTypeTagSpecificationKey", s_ut_tag_spec),
    ("_kUTTypeImage", s_ut_image),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "__CFRunLoopTimerCallout",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("fire:", callout_fire), ("dealloc", callout_dealloc)],
}];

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

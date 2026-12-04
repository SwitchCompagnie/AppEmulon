use crate::foundation::string::{new_mutable_string, new_string, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, ClassTemplate, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub dict_key_callbacks: GuestPtr,
    pub copy_string_key_callbacks: GuestPtr,
    pub dict_value_callbacks: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct UuidData(pub [u8; 16]);

fn absolute_time_get_current(m: &mut Machine) {
    let t = crate::libc::time::unix_now() - crate::foundation::date::REFERENCE_EPOCH;
    m.ret_f64(t);
}

fn time_zone_copy_system(m: &mut Machine) {
    let z = crate::foundation::timezone::system_zone(m);
    let r = objc::retain(m, z);
    m.ret_u32(r);
}

fn time_zone_copy_default(m: &mut Machine) {
    let z = crate::foundation::timezone::default_zone(m);
    let r = objc::retain(m, z);
    m.ret_u32(r);
}

fn absolute_time_get_gregorian_date(m: &mut Machine) {
    use chrono::{Datelike, Timelike};
    let (dest, (at, tz)): (GuestPtr, (f64, Id)) = m.args_stret();
    let offset = if tz == NIL { 0 } else { crate::foundation::timezone::data_of(m, tz).offset_at(at) };
    let local = at + crate::foundation::date::REFERENCE_EPOCH + offset as f64;
    let whole = local.floor();
    let Some(dt) = chrono::DateTime::from_timestamp(whole as i64, 0) else {
        m.crash(&format!("CFAbsoluteTimeGetGregorianDate({at}): the time is out of range"));
    };
    m.mem_mut().write_u32(dest, dt.year() as u32);
    m.mem_mut().write_u8(dest + 4, dt.month() as u8);
    m.mem_mut().write_u8(dest + 5, dt.day() as u8);
    m.mem_mut().write_u8(dest + 6, dt.hour() as u8);
    m.mem_mut().write_u8(dest + 7, dt.minute() as u8);
    m.mem_mut().write_f64(dest + 8, dt.second() as f64 + (local - whole));
}

fn absolute_time_get_day_of_week(m: &mut Machine) {
    let (at, tz): (f64, Id) = m.args();
    let offset = if tz == NIL { 0 } else { crate::foundation::timezone::data_of(m, tz).offset_at(at) };
    let days = ((at + offset as f64) / 86400.0).floor() as i64;
    m.ret_i32(days.rem_euclid(7) as i32 + 1);
}

fn time_zone_get_seconds_from_gmt(m: &mut Machine) {
    let (tz, at): (Id, f64) = m.args();
    let r = if tz == NIL { 0 } else { crate::foundation::timezone::data_of(m, tz).offset_at(at) };
    m.ret_f64(r as f64);
}

fn time_zone_is_dst(m: &mut Machine) {
    let (tz, at): (Id, f64) = m.args();
    let date = crate::foundation::date::new_date(m, at);
    let r = tz != NIL && objc::msg(m, tz, "isDaylightSavingTimeForDate:", &[date]) & 0xff != 0;
    objc::release(m, date);
    m.ret_bool(r);
}

fn time_zone_create_from_gmt(m: &mut Machine) {
    let (_alloc, ti): (GuestPtr, f64) = m.args();
    let tz = objc::msg_class(m, "NSTimeZone", "timeZoneForSecondsFromGMT:", &[ti as i32 as u32]);
    let r = if tz == NIL { NIL } else { objc::retain(m, tz) };
    m.ret_u32(r);
}

fn calendar_create_with_identifier(m: &mut Machine) {
    let (_alloc, ident): (GuestPtr, Id) = m.args();
    let c = objc::msg_class(m, "NSCalendar", "alloc", &[]);
    let r = objc::msg(m, c, "initWithCalendarIdentifier:", &[ident]);
    m.ret_u32(r);
}

fn calendar_get_first_weekday(m: &mut Machine) {
    let (_cal,): (Id,) = m.args();
    m.ret_u32(1);
}

fn gregorian_date_get_absolute_time(m: &mut Machine) {
    let (year, packed, second, tz): (i32, u32, f64, Id) = m.args();
    let [month, day, hour, minute] = packed.to_le_bytes();
    let Some(date) = chrono::NaiveDate::from_ymd_opt(year, month.max(1) as u32, day.max(1) as u32) else {
        m.ret_f64(f64::NAN);
        return;
    };
    let base = date.and_hms_opt(0, 0, 0).map(|d| d.and_utc().timestamp()).unwrap_or(0) as f64;
    let local = base + hour as i8 as f64 * 3600.0 + minute as i8 as f64 * 60.0 + second - crate::foundation::date::REFERENCE_EPOCH;
    let offset = if tz == NIL { 0 } else { crate::foundation::timezone::data_of(m, tz).offset_at(local) };
    m.ret_f64(local - offset as f64);
}

fn cf_release(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    if o == NIL {
        m.crash("CFRelease called with NULL");
    }
    objc::release(m, o);
}

fn cf_autorelease(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    if o == NIL {
        m.crash("CFAutorelease called with NULL");
    }
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn cf_retain(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    if o == NIL {
        m.crash("CFRetain called with NULL");
    }
    let r = objc::retain(m, o);
    m.ret_u32(r);
}

fn string_append_characters(m: &mut Machine) {
    let (s, chars, n): (Id, GuestPtr, i32) = m.args();
    let units: Vec<u16> = (0..n.max(0) as u32).map(|i| m.mem().read_u16(chars + i * 2)).collect();
    let extra = String::from_utf16_lossy(&units);
    let add = new_string(m, &extra);
    objc::msg(m, s, "appendString:", &[add]);
    objc::release(m, add);
}

fn string_create_with_cstring(m: &mut Machine) {
    let (_alloc, p, enc): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().cstr_bytes(p).to_vec();
    let s = match enc {
        0x0800_0100 => String::from_utf8_lossy(&bytes).into_owned(),
        _ => bytes.iter().map(|&b| b as char).collect(),
    };
    let r = new_string(m, &s);
    m.ret_u32(r);
}

fn string_create_mutable(m: &mut Machine) {
    let (_alloc, _max): (GuestPtr, i32) = m.args();
    let r = new_mutable_string(m, "");
    m.ret_u32(r);
}

fn string_get_length(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = to_rust(m, s).encode_utf16().count() as u32;
    m.ret_u32(r);
}

fn url_percent_escapes(m: &mut Machine) {
    let (_alloc, s, leave, legal, _enc): (GuestPtr, Id, Id, Id, u32) = m.args();
    let text = to_rust(m, s);
    let leave = if leave == NIL { String::new() } else { to_rust(m, leave) };
    let legal = if legal == NIL { String::new() } else { to_rust(m, legal) };
    let mut out = String::new();
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let encoded = ch.encode_utf8(&mut buf);
        let always_legal = ch.is_ascii_alphanumeric() || "-._~!$&'()*+,;=:@/?#[]".contains(ch);
        let must = !always_legal || legal.contains(ch);
        if leave.contains(ch) || !must {
            out.push(ch);
        } else {
            for b in encoded.bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    let r = new_string(m, &out);
    m.ret_u32(r);
}

pub fn random_bytes(m: &mut Machine) -> [u8; 16] {
    let mut b = [0u8; 16];
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0) as u64;
    let mut x = seed ^ (m.heap.size_of(0).unwrap_or(0) as u64) ^ 0x9e37_79b9_7f4a_7c15;
    for v in &mut b {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *v = (x >> 24) as u8;
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    b
}

fn uuid_create(m: &mut Machine) {
    let (_alloc,): (GuestPtr,) = m.args();
    let bytes = random_bytes(m);
    let cls = objc::class_named(m, "__NSCFUUID");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, UuidData(bytes));
    m.ret_u32(o);
}

fn uuid_create_string(m: &mut Machine) {
    let (_alloc, u): (GuestPtr, Id) = m.args();
    let b = m.objc.host::<UuidData>(u).map(|d| d.0).unwrap_or([0; 16]);
    let s = format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    );
    let r = new_string(m, &s);
    m.ret_u32(r);
}

fn bundle_get_main_bundle(m: &mut Machine) {
    let cls = objc::class_named(m, "NSBundle");
    let r = objc::msg(m, cls, "mainBundle", &[]);
    m.ret_u32(r);
}

fn bundle_get_value_for_key(m: &mut Machine) {
    let (b, key): (Id, Id) = m.args();
    let r = objc::msg(m, b, "objectForInfoDictionaryKey:", &[key]);
    m.ret_u32(r);
}

fn allocator_default(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 0);
    p
}

fn bundle_symbol_for_name(m: &mut Machine) {
    let (_bundle, name): (Id, Id) = m.args();
    let r = if name == NIL {
        0
    } else {
        let n = to_rust(m, name);
        crate::dyld::lookup_existing(m, &format!("_{n}")).unwrap_or(0)
    };
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFAbsoluteTimeGetCurrent", absolute_time_get_current),
    ("_CFAbsoluteTimeGetGregorianDate", absolute_time_get_gregorian_date),
    ("_CFAbsoluteTimeGetDayOfWeek", absolute_time_get_day_of_week),
    ("_CFCalendarCreateWithIdentifier", calendar_create_with_identifier),
    ("_CFCalendarGetFirstWeekday", calendar_get_first_weekday),
    ("_CFGregorianDateGetAbsoluteTime", gregorian_date_get_absolute_time),
    ("_CFTimeZoneGetSecondsFromGMT", time_zone_get_seconds_from_gmt),
    ("_CFTimeZoneIsDaylightSavingTime", time_zone_is_dst),
    ("_CFTimeZoneCreateWithTimeIntervalFromGMT", time_zone_create_from_gmt),
    ("_CFTimeZoneCopySystem", time_zone_copy_system),
    ("_CFTimeZoneCopyDefault", time_zone_copy_default),
    ("_CFRelease", cf_release),
    ("_CFRetain", cf_retain),
    ("_CFAutorelease", cf_autorelease),
    ("_CFStringAppendCharacters", string_append_characters),
    ("_CFStringCreateWithCString", string_create_with_cstring),
    ("_CFStringCreateMutable", string_create_mutable),
    ("_CFStringGetLength", string_get_length),
    ("_CFURLCreateStringByAddingPercentEscapes", url_percent_escapes),
    ("_CFUUIDCreate", uuid_create),
    ("_CFUUIDCreateString", uuid_create_string),
    ("_CFBundleGetMainBundle", bundle_get_main_bundle),
    ("_CFBundleGetFunctionPointerForName", bundle_symbol_for_name),
    ("_CFBundleGetDataPointerForName", bundle_symbol_for_name),
    ("_CFBundleGetValueForInfoDictionaryKey", bundle_get_value_for_key),
];

pub const DATA: &[(&str, DataFn)] = &[("_kCFAllocatorDefault", allocator_default), ("_kCFAllocatorSystemDefault", allocator_default), ("_kCFAllocatorMalloc", allocator_default)];

pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[&[ClassTemplate {
    name: "__NSCFUUID",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[],
}]];

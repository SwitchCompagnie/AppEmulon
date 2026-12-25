use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use chrono::{LocalResult, Offset, TimeZone};
use crate::objc::msg;
use crate::objc::CategoryTemplate;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Zone {
    Fixed(i32),
    Named(#[serde(with = "crate::savestate::time_zone")] chrono_tz::Tz),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TimeZoneData {
    pub zone: Zone,
    pub name: String,
}

impl TimeZoneData {
    pub fn offset_at(&self, reference: f64) -> i32 {
        match &self.zone {
            Zone::Fixed(s) => *s,
            Zone::Named(tz) => {
                let unix = (reference + super::date::REFERENCE_EPOCH).floor() as i64;
                match chrono::DateTime::from_timestamp(unix, 0) {
                    Some(utc) => tz.offset_from_utc_datetime(&utc.naive_utc()).fix().local_minus_utc(),
                    None => 0,
                }
            }
        }
    }

    pub fn abbreviation_at(&self, reference: f64) -> String {
        match &self.zone {
            Zone::Fixed(0) => "GMT".to_string(),
            Zone::Fixed(s) => gmt_name(*s),
            Zone::Named(tz) => {
                let unix = (reference + super::date::REFERENCE_EPOCH).floor() as i64;
                match chrono::DateTime::from_timestamp(unix, 0) {
                    Some(utc) => {
                        let a = tz.offset_from_utc_datetime(&utc.naive_utc()).to_string();
                        if a.starts_with('+') || a.starts_with('-') {
                            gmt_name(self.offset_at(reference))
                        } else {
                            a
                        }
                    }
                    None => "GMT".to_string(),
                }
            }
        }
    }

    pub fn dst_offset_at(&self, reference: f64) -> f64 {
        match &self.zone {
            Zone::Fixed(_) => 0.0,
            Zone::Named(tz) => {
                let unix = (reference + super::date::REFERENCE_EPOCH).floor() as i64;
                match chrono::DateTime::from_timestamp(unix, 0) {
                    Some(utc) => {
                        use chrono_tz::OffsetComponents;
                        tz.offset_from_utc_datetime(&utc.naive_utc()).dst_offset().num_seconds() as f64
                    }
                    None => 0.0,
                }
            }
        }
    }

    pub fn is_dst_at(&self, reference: f64) -> bool {
        match &self.zone {
            Zone::Fixed(_) => false,
            Zone::Named(tz) => {
                let unix = (reference + super::date::REFERENCE_EPOCH).floor() as i64;
                match chrono::DateTime::from_timestamp(unix, 0) {
                    Some(utc) => {
                        use chrono_tz::OffsetComponents;
                        tz.offset_from_utc_datetime(&utc.naive_utc()).dst_offset().num_seconds() > 0
                    }
                    None => false,
                }
            }
        }
    }

    pub fn gmt() -> TimeZoneData {
        TimeZoneData { zone: Zone::Fixed(0), name: "GMT".to_string() }
    }

    pub fn unix_from_local(&self, local: i64, daylight: Option<bool>) -> Option<i64> {
        use chrono_tz::OffsetComponents;
        let tz = match &self.zone {
            Zone::Fixed(s) => return Some(local - *s as i64),
            Zone::Named(tz) => tz,
        };
        let naive = chrono::DateTime::from_timestamp(local, 0)?.naive_utc();
        let offset = match tz.offset_from_local_datetime(&naive) {
            LocalResult::Single(o) => o,
            LocalResult::Ambiguous(first, second) => {
                if daylight == Some(false) {
                    second
                } else {
                    first
                }
            }
            LocalResult::None => tz.offset_from_utc_datetime(&naive.checked_sub_signed(chrono::Duration::days(1))?),
        };
        let saved = offset.dst_offset().num_seconds().max(0);
        let t = local - offset.fix().local_minus_utc() as i64;
        Some(match daylight {
            Some(false) => t + saved,
            Some(true) if saved == 0 => {
                let (standard, summer) = standard_and_daylight(self);
                t - summer.map_or(0, |s| (s - standard) as i64)
            }
            _ => t,
        })
    }

    pub fn reference_from_local(&self, local: f64) -> f64 {
        let unix = local + super::date::REFERENCE_EPOCH;
        match self.unix_from_local(unix.floor() as i64, None) {
            Some(t) => t as f64 + (unix - unix.floor()) - super::date::REFERENCE_EPOCH,
            None => local,
        }
    }
}

fn gmt_name(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let a = seconds.abs();
    let (h, mi) = (a / 3600, (a % 3600) / 60);
    if mi == 0 {
        format!("GMT{sign}{h:02}")
    } else {
        format!("GMT{sign}{h:02}{mi:02}")
    }
}

fn parse_gmt(name: &str) -> Option<i32> {
    let rest = name.strip_prefix("GMT").or_else(|| name.strip_prefix("UTC"))?;
    if rest.is_empty() {
        return Some(0);
    }
    let (sign, digits) = match rest.as_bytes()[0] {
        b'+' => (1, &rest[1..]),
        b'-' => (-1, &rest[1..]),
        _ => return None,
    };
    let digits: String = digits.chars().filter(|c| *c != ':').collect();
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (h, mi) = match digits.len() {
        1 | 2 => (digits.parse::<i32>().ok()?, 0),
        3 => (digits[..1].parse::<i32>().ok()?, digits[1..].parse::<i32>().ok()?),
        4 => (digits[..2].parse::<i32>().ok()?, digits[2..].parse::<i32>().ok()?),
        _ => return None,
    };
    if h > 18 || mi > 59 {
        return None;
    }
    Some(sign * (h * 3600 + mi * 60))
}

pub fn zone_named(name: &str) -> Option<TimeZoneData> {
    if let Some(s) = parse_gmt(name) {
        let n = if s == 0 { "GMT".to_string() } else { gmt_name(s) };
        return Some(TimeZoneData { zone: Zone::Fixed(s), name: n });
    }
    let tz: chrono_tz::Tz = name.parse().ok()?;
    Some(TimeZoneData { zone: Zone::Named(tz), name: name.to_string() })
}

pub fn host_time_zone() -> Option<String> {
    iana_time_zone::get_timezone().ok().filter(|n| zone_named(n).is_some())
}

pub fn time_zone_offset(name: &str) -> Option<i32> {
    zone_named(name).map(|z| z.offset_at(super::date::now_reference()))
}

pub fn time_zone_names() -> impl Iterator<Item = &'static str> {
    chrono_tz::TZ_VARIANTS.iter().map(|t| t.name())
}

fn configured(m: &Machine) -> TimeZoneData {
    zone_named(&m.options.time_zone).unwrap_or_else(TimeZoneData::gmt)
}

pub fn system_data(m: &mut Machine) -> TimeZoneData {
    let z = system_zone(m);
    data_of(m, z)
}

pub fn after_load(m: &mut Machine) {
    let z = m.fw.foundation.system_time_zone;
    if z != NIL {
        let d = configured(m);
        m.objc.set_host(z, d);
    }
}

pub fn new_zone_autoreleased(m: &mut Machine, d: TimeZoneData) -> Id {
    let cls = objc::class_named(m, "NSTimeZone");
    let o = new_zone(m, cls, d);
    autorelease(m, o)
}

fn new_zone(m: &mut Machine, cls: Class, d: TimeZoneData) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, d);
    o
}

pub fn system_zone(m: &mut Machine) -> Id {
    if m.fw.foundation.system_time_zone == NIL {
        let cls = objc::class_named(m, "NSTimeZone");
        let d = configured(m);
        let o = new_zone(m, cls, d);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.system_time_zone = o;
    }
    m.fw.foundation.system_time_zone
}

pub fn default_zone(m: &mut Machine) -> Id {
    if m.fw.foundation.default_time_zone == NIL {
        let s = system_zone(m);
        m.fw.foundation.default_time_zone = objc::retain(m, s);
    }
    m.fw.foundation.default_time_zone
}

pub fn data_of(m: &mut Machine, z: Id) -> TimeZoneData {
    let z = if z == NIL { default_zone(m) } else { z };
    match m.objc.host::<TimeZoneData>(z) {
        Some(d) => TimeZoneData { zone: d.zone.clone(), name: d.name.clone() },
        None => TimeZoneData::gmt(),
    }
}

fn system_time_zone(m: &mut Machine) {
    let r = system_zone(m);
    m.ret_u32(r);
}

fn default_time_zone(m: &mut Machine) {
    let r = default_zone(m);
    m.ret_u32(r);
}

fn set_default_time_zone(m: &mut Machine) {
    let (_cls, _sel, z): (Class, Sel, Id) = m.args();
    if z == NIL {
        return;
    }
    let z = objc::retain(m, z);
    let old = std::mem::replace(&mut m.fw.foundation.default_time_zone, z);
    objc::release(m, old);
}

fn reset_system_time_zone(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn time_zone_with_name(m: &mut Machine) {
    let (cls, _sel, name): (Class, Sel, Id) = m.args();
    let n = to_rust(m, name);
    let r = match zone_named(&n) {
        Some(d) => {
            let o = new_zone(m, cls, d);
            autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn time_zone_for_seconds(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, i32) = m.args();
    let name = if s == 0 { "GMT".to_string() } else { gmt_name(s) };
    let o = new_zone(m, cls, TimeZoneData { zone: Zone::Fixed(s), name });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn time_zone_with_abbreviation(m: &mut Machine) {
    let (cls, _sel, abbr): (Class, Sel, Id) = m.args();
    let a = to_rust(m, abbr);
    let known: &[(&str, &str)] = &[
        ("GMT", "GMT"),
        ("UTC", "UTC"),
        ("EST", "America/New_York"),
        ("EDT", "America/New_York"),
        ("CST", "America/Chicago"),
        ("CDT", "America/Chicago"),
        ("MST", "America/Denver"),
        ("MDT", "America/Denver"),
        ("PST", "America/Los_Angeles"),
        ("PDT", "America/Los_Angeles"),
        ("BST", "Europe/London"),
        ("CET", "Europe/Paris"),
        ("CEST", "Europe/Paris"),
        ("JST", "Asia/Tokyo"),
    ];
    let name = known.iter().find(|(k, _)| *k == a).map(|x| x.1.to_string()).or_else(|| parse_gmt(&a).map(|_| a.clone()));
    let r = match name.and_then(|n| zone_named(&n)) {
        Some(d) => {
            let o = new_zone(m, cls, d);
            autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn init_with_name(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    let n = to_rust(m, name);
    match zone_named(&n) {
        Some(d) => {
            m.objc.set_host(this, d);
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data_of(m, this);
    let r = new_autoreleased(m, &d.name);
    m.ret_u32(r);
}

fn abbreviation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data_of(m, this);
    let a = d.abbreviation_at(super::date::now_reference());
    let r = new_autoreleased(m, &a);
    m.ret_u32(r);
}

fn abbreviation_for_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let t = super::date::interval_of(m, date);
    let d = data_of(m, this);
    let r = new_autoreleased(m, &d.abbreviation_at(t));
    m.ret_u32(r);
}

fn seconds_from_gmt(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data_of(m, this);
    let r = d.offset_at(super::date::now_reference());
    m.ret_i32(r);
}

fn seconds_from_gmt_for_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let t = super::date::interval_of(m, date);
    let d = data_of(m, this);
    let r = d.offset_at(t);
    m.ret_i32(r);
}

fn is_dst(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data_of(m, this);
    let r = d.is_dst_at(super::date::now_reference());
    m.ret_bool(r);
}

fn is_dst_for_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let t = super::date::interval_of(m, date);
    let d = data_of(m, this);
    let r = d.is_dst_at(t);
    m.ret_bool(r);
}

fn dst_offset_for_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let t = super::date::interval_of(m, date);
    let r = data_of(m, this).dst_offset_at(t);
    m.ret_f64(r);
}

fn dst_offset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data_of(m, this).dst_offset_at(super::date::now_reference());
    m.ret_f64(r);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data_of(m, this);
    let now = super::date::now_reference();
    let s = format!("{} ({}) offset {}", d.name, d.abbreviation_at(now), d.offset_at(now));
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn gmt_format(seconds: i32) -> String {
    if seconds == 0 {
        return "GMT".to_string();
    }
    let sign = if seconds < 0 { '-' } else { '+' };
    let a = seconds.abs();
    format!("GMT{sign}{:02}:{:02}", a / 3600, (a % 3600) / 60)
}

fn standard_and_daylight(d: &TimeZoneData) -> (i32, Option<i32>) {
    match &d.zone {
        Zone::Fixed(s) => (*s, None),
        Zone::Named(tz) => {
            use chrono_tz::OffsetComponents;
            let start = (super::date::now_reference() + super::date::REFERENCE_EPOCH).floor() as i64;
            let mut base = None;
            let mut daylight = None;
            for week in 0..53 {
                let Some(utc) = chrono::DateTime::from_timestamp(start + week * 7 * 86400, 0) else { break };
                let off = tz.offset_from_utc_datetime(&utc.naive_utc());
                let b = off.base_utc_offset().num_seconds() as i32;
                base.get_or_insert(b);
                if off.dst_offset().num_seconds() > 0 {
                    daylight = Some(b + off.dst_offset().num_seconds() as i32);
                    break;
                }
            }
            (base.unwrap_or(0), daylight)
        }
    }
}

fn localized_name(m: &mut Machine) {
    let (this, _sel, style, _locale): (Id, Sel, i32, Id) = m.args();
    let d = data_of(m, this);
    let (standard, daylight) = standard_and_daylight(&d);
    let text = match style {
        0 | 1 => gmt_format(standard),
        2 | 3 => gmt_format(daylight.unwrap_or(standard)),
        4 => match &d.zone {
            Zone::Named(_) if d.name.contains('/') => {
                let city = d.name.rsplit('/').next().unwrap_or(&d.name).replace('_', " ");
                format!("{city} Time")
            }
            _ => gmt_format(standard),
        },
        5 => gmt_format(standard),
        other => m.crash(&format!("-[NSTimeZone localizedName:locale:] with name style {other} is not implemented")),
    };
    let r = new_autoreleased(m, &text);
    m.ret_u32(r);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && objc::is_kind_of(m, other, "NSTimeZone") && data_of(m, this).name == data_of(m, other).name;
    m.ret_bool(r);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn known_names(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let names: Vec<Id> = chrono_tz::TZ_VARIANTS.iter().map(|t| super::string::new_string(m, t.name())).collect();
    let r = super::array::new_array_autoreleased(m, &names);
    super::util::release_all(m, &names);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSTimeZone",
    superclass: Some("NSObject"),
    class_methods: &[
        ("systemTimeZone", system_time_zone),
        ("localTimeZone", default_time_zone),
        ("defaultTimeZone", default_time_zone),
        ("setDefaultTimeZone:", set_default_time_zone),
        ("resetSystemTimeZone", reset_system_time_zone),
        ("timeZoneWithName:", time_zone_with_name),
        ("timeZoneForSecondsFromGMT:", time_zone_for_seconds),
        ("timeZoneWithAbbreviation:", time_zone_with_abbreviation),
        ("knownTimeZoneNames", known_names),
    ],
    instance_methods: &[
        ("initWithName:", init_with_name),
        ("name", name),
        ("abbreviation", abbreviation),
        ("abbreviationForDate:", abbreviation_for_date),
        ("secondsFromGMT", seconds_from_gmt),
        ("secondsFromGMTForDate:", seconds_from_gmt_for_date),
        ("isDaylightSavingTime", is_dst),
        ("isDaylightSavingTimeForDate:", is_dst_for_date),
        ("daylightSavingTimeOffsetForDate:", dst_offset_for_date),
        ("daylightSavingTimeOffset", dst_offset),
        ("localizedName:locale:", localized_name),
        ("description", description),
        ("isEqual:", is_equal),
        ("copyWithZone:", copy_with_zone),
    ],
}];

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

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSTimeZone", class_methods: &[], instance_methods: &[("isEqualToTimeZone:", is_equal_to_time_zone)] },
];

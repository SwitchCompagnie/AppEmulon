use crate::foundation::date::REFERENCE_EPOCH;
use crate::foundation::timezone::{self, TimeZoneData, Zone};
use crate::objc::NIL;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

pub struct Moment {
    pub offset: i32,
    pub daylight: bool,
    pub name: String,
}

impl Moment {
    pub fn utc() -> Moment {
        Moment { offset: 0, daylight: false, name: "UTC".to_string() }
    }

    pub fn of(zone: &TimeZoneData, unix: i64) -> Moment {
        let at = unix as f64 - REFERENCE_EPOCH;
        let name = match &zone.zone {
            Zone::Fixed(_) => zone.name.clone(),
            Zone::Named(_) => zone.abbreviation_at(at),
        };
        Moment { offset: zone.offset_at(at), daylight: zone.is_dst_at(at), name }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Names(HashMap<String, GuestPtr>);

pub fn name_ptr(m: &mut Machine, name: &str) -> GuestPtr {
    if let Some(p) = crate::uikit::ext::<Names>(m, NIL).0.get(name) {
        return *p;
    }
    let p = m.alloc_static_cstr(name);
    crate::uikit::ext::<Names>(m, NIL).0.insert(name.to_string(), p);
    p
}

fn posix_zone(spec: &str) -> Option<TimeZoneData> {
    let split = spec.find(|c: char| !c.is_ascii_alphabetic())?;
    let (name, rest) = spec.split_at(split);
    if name.len() < 3 {
        return None;
    }
    let (sign, digits) = match rest.strip_prefix('-') {
        Some(d) => (1, d),
        None => (-1, rest.strip_prefix('+').unwrap_or(rest)),
    };
    let mut seconds = 0;
    let mut unit = 3600;
    for part in digits.split(':') {
        let v: i32 = part.parse().ok()?;
        if unit == 0 || !(0..=if unit == 3600 { 24 } else { 59 }).contains(&v) {
            return None;
        }
        seconds += v * unit;
        unit /= 60;
    }
    Some(TimeZoneData { zone: Zone::Fixed(sign * seconds), name: name.to_string() })
}

fn from_environment(spec: &str) -> TimeZoneData {
    let name = spec.strip_prefix(':').unwrap_or(spec);
    let utc = || TimeZoneData { zone: Zone::Fixed(0), name: "UTC".to_string() };
    if matches!(name, "" | "UTC" | "UCT" | "Zulu") {
        return utc();
    }
    match name.parse() {
        Ok(tz) => TimeZoneData { zone: Zone::Named(tz), name: name.to_string() },
        Err(_) => posix_zone(name).unwrap_or_else(utc),
    }
}

pub fn current(m: &mut Machine) -> TimeZoneData {
    match crate::libc::stdlib::env_value(m, "TZ") {
        Some(p) => from_environment(&m.mem().cstr(p)),
        None => timezone::system_data(m),
    }
}

pub fn local(m: &mut Machine, unix: i64) -> Moment {
    Moment::of(&current(m), unix)
}

pub fn unix_from_wall(m: &mut Machine, wall: i64, is_dst: i32) -> Option<i64> {
    let daylight = (is_dst >= 0).then_some(is_dst > 0);
    current(m).unix_from_local(wall, daylight)
}

pub fn kernel_zone(m: &mut Machine) -> (i32, bool) {
    let z = local(m, super::unix_now() as i64);
    (-z.offset / 60, z.daylight)
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    const WINTER: u32 = 1_735_128_000;
    const SUMMER: u32 = 1_751_371_200;

    fn bench(zone: &str) -> Bench {
        let mut b = Bench::new();
        b.m.options.time_zone = zone.to_string();
        b
    }

    fn fields(b: &Bench, tm: u32) -> Vec<i32> {
        (0..10).map(|i| b.read_u32(tm + i * 4) as i32).collect()
    }

    fn wall(b: &mut Bench, f: [i32; 9]) -> u32 {
        let tm = b.alloc(44);
        b.m.mem_mut().fill(tm, 0, 44);
        for (i, v) in f.iter().enumerate() {
            b.m.mem_mut().write_u32(tm + i as u32 * 4, *v as u32);
        }
        tm
    }

    #[test]
    fn localtime_follows_the_chosen_zone_and_gmtime_does_not() {
        let mut b = bench("Asia/Tokyo");
        let t = b.alloc(4);
        b.m.mem_mut().write_u32(t, WINTER);
        let tm = b.call_u32("_localtime", &[t]);
        assert_eq!(fields(&b, tm), vec![0, 0, 21, 25, 11, 124, 3, 359, 0, 32400]);
        let name = b.read_u32(tm + 40);
        assert_eq!(b.read_cstr(name), "JST");
        assert_eq!(b.call_u32("_mktime", &[tm]), WINTER);
        assert_eq!(b.read_u32(tm + 40), name);
        let tm = b.call_u32("_gmtime", &[t]);
        assert_eq!(fields(&b, tm), vec![0, 0, 12, 25, 11, 124, 3, 359, 0, 0]);
        assert_eq!(b.call_u32("_timegm", &[tm]), WINTER);
    }

    #[test]
    fn daylight_saving_time_is_applied() {
        let mut b = bench("Europe/Paris");
        let t = b.alloc(4);
        b.m.mem_mut().write_u32(t, SUMMER);
        let tm = b.call_u32("_localtime", &[t]);
        assert_eq!(fields(&b, tm), vec![0, 0, 14, 1, 6, 125, 2, 181, 1, 7200]);
        let fmt = b.cstr("%H:%M %z %Z %s");
        let out = b.alloc(64);
        b.call_u32("_strftime", &[out, 64, fmt, tm]);
        assert_eq!(b.read_cstr(out), format!("14:00 +0200 CEST {SUMMER}"));
        assert_eq!(b.call_u32("_mktime", &[tm]), SUMMER);
        let unknown = wall(&mut b, [0, 0, 14, 1, 6, 125, 0, 0, -1]);
        assert_eq!(b.call_u32("_mktime", &[unknown]), SUMMER);
        let standard = wall(&mut b, [0, 0, 14, 1, 6, 125, 0, 0, 0]);
        assert_eq!(b.call_u32("_mktime", &[standard]), SUMMER + 3600);
    }

    #[test]
    fn mktime_normalizes_months_and_days() {
        let mut b = bench("");
        let tm = wall(&mut b, [0, 0, 0, 32, 12, 124, 0, 0, 0]);
        assert_eq!(b.call_u32("_mktime", &[tm]), 1_738_368_000);
        assert_eq!(fields(&b, tm)[3..6], [1, 1, 125]);
        let tm = wall(&mut b, [0, 0, 0, 1, -1, 125, 0, 0, 0]);
        assert_eq!(b.call_u32("_mktime", &[tm]), 1_733_011_200);
    }

    #[test]
    fn the_tz_variable_overrides_the_zone() {
        let mut b = bench("Asia/Tokyo");
        let t = b.alloc(4);
        b.m.mem_mut().write_u32(t, WINTER);
        let key = b.cstr("TZ");
        for (spec, hour, name) in [("", 12, "UTC"), ("America/New_York", 7, "EST"), ("CET-1", 13, "CET"), (":Europe/Paris", 13, "CET"), ("nowhere", 12, "UTC")] {
            let v = b.cstr(spec);
            b.call_u32("_setenv", &[key, v, 1]);
            let tm = b.call_u32("_localtime", &[t]);
            assert_eq!(fields(&b, tm)[2], hour, "{spec}");
            let p = b.read_u32(tm + 40);
            assert_eq!(b.read_cstr(p), name, "{spec}");
        }
        b.call_u32("_unsetenv", &[key]);
        let tm = b.call_u32("_localtime", &[t]);
        assert_eq!(fields(&b, tm)[2], 21);
    }
}

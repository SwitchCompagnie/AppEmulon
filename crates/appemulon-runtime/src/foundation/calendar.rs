use super::date::{interval_of, new_date, REFERENCE_EPOCH};
use super::timezone::{self, TimeZoneData, Zone};
use crate::libc::time::{civil_from_days, days_from_civil, days_from_date};
use crate::objc::{self, alloc_object, autorelease, free_object, Class, ClassTemplate, Id, Sel, NIL};
use crate::uikit::{ext, ext_get, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct CalendarData {
    #[serde(default = "sunday")]
    first_weekday: i64,
}

fn sunday() -> i64 {
    1
}

impl Default for CalendarData {
    fn default() -> Self {
        CalendarData { first_weekday: 1 }
    }
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Components {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub weekday: i64,
    pub era: i64,
    pub week: i64,
    pub weekday_ordinal: i64,
    #[serde(default)]
    pub nanosecond: i64,
    #[serde(default)]
    pub week_of_month: i64,
    #[serde(default)]
    pub week_of_year: i64,
}

const UNDEFINED: i64 = 0x7fff_ffff;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct OwnZone(Option<(Zone, String)>);

fn own_zone(m: &Machine, o: Id) -> Option<TimeZoneData> {
    ext_get::<OwnZone>(m, o)?.0.clone().map(|(zone, name)| TimeZoneData { zone, name })
}

fn zone_of(m: &mut Machine, calendar: Id) -> TimeZoneData {
    own_zone(m, calendar).unwrap_or_else(|| timezone::data_of(m, NIL))
}

fn set_time_zone(m: &mut Machine) {
    let (this, _sel, z): (Id, Sel, Id) = m.args();
    if z == NIL {
        ext_take::<OwnZone>(m, this);
        return;
    }
    let d = timezone::data_of(m, z);
    ext::<OwnZone>(m, this).0 = Some((d.zone, d.name));
}

fn calendar_time_zone(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match own_zone(m, this) {
        Some(d) => timezone::new_zone_autoreleased(m, d),
        None => timezone::default_zone(m),
    };
    m.ret_u32(r);
}

fn components_time_zone(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = own_zone(m, this).map_or(NIL, |d| timezone::new_zone_autoreleased(m, d));
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext_take::<OwnZone>(m, this);
    free_object(m, this);
}

fn wall_of(zone: &TimeZoneData, reference: f64) -> f64 {
    reference + REFERENCE_EPOCH + zone.offset_at(reference) as f64
}

fn reference_of(zone: &TimeZoneData, wall: f64) -> f64 {
    zone.reference_from_local(wall - REFERENCE_EPOCH)
}

fn current_calendar(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CalendarData::default());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn copy_calendar(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let data = m.objc.host::<CalendarData>(this).copied().unwrap_or_default();
    let cls = crate::objc::isa(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, data);
    if let Some(d) = own_zone(m, this) {
        ext::<OwnZone>(m, o).0 = Some((d.zone, d.name));
    }
    m.ret_u32(o);
}

fn init_calendar(m: &mut Machine) {
    let (this, _sel, _ident): (Id, Sel, Id) = m.args();
    m.objc.set_host(this, CalendarData::default());
    m.ret_u32(this);
}

fn first_weekday_of(m: &Machine, cal: Id) -> i64 {
    m.objc.host::<CalendarData>(cal).map(|c| c.first_weekday).unwrap_or(1)
}

fn get_first_weekday(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = first_weekday_of(m, this) as u32;
    m.ret_u32(r);
}

fn set_first_weekday(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let v = if (1..=7).contains(&v) { v as i64 } else { (v as i64 - 1).rem_euclid(7) + 1 };
    match m.objc.host_mut::<CalendarData>(this) {
        Some(c) => c.first_weekday = v,
        None => m.objc.set_host(this, CalendarData { first_weekday: v }),
    }
}

const UNIT_ERA: u32 = 2;
const UNIT_YEAR: u32 = 4;
const UNIT_MONTH: u32 = 8;
const UNIT_DAY: u32 = 16;
const UNIT_HOUR: u32 = 32;
const UNIT_MINUTE: u32 = 64;
const UNIT_SECOND: u32 = 128;
const UNIT_WEEK: u32 = 256;
const UNIT_WEEKDAY: u32 = 512;
const UNIT_QUARTER: u32 = 2048;
const UNIT_WEEK_OF_MONTH: u32 = 4096;
const UNIT_WEEK_OF_YEAR: u32 = 8192;
const UNIT_TIME_ZONE: u32 = 1 << 21;

fn weekday_of_day(days: i64) -> i64 {
    (days + 4).rem_euclid(7) + 1
}

fn is_week_unit(unit: u32) -> bool {
    matches!(unit, UNIT_WEEK | UNIT_WEEK_OF_MONTH | UNIT_WEEK_OF_YEAR)
}

pub fn unit_bounds(unit: u32, secs: i64, first_weekday: i64) -> Option<(i64, i64)> {
    let days = secs.div_euclid(86400);
    let (y, mo, _) = civil_from_days(days);
    let month_start = |y: i64, mo: i64| days_from_civil(y + (mo - 1).div_euclid(12), (mo - 1).rem_euclid(12) + 1, 1) * 86400;
    Some(match unit {
        UNIT_SECOND => (secs, 1),
        UNIT_MINUTE => (secs.div_euclid(60) * 60, 60),
        UNIT_HOUR => (secs.div_euclid(3600) * 3600, 3600),
        UNIT_DAY | UNIT_WEEKDAY => (days * 86400, 86400),
        u if is_week_unit(u) => {
            let back = (weekday_of_day(days) - first_weekday).rem_euclid(7);
            ((days - back) * 86400, 7 * 86400)
        }
        UNIT_MONTH => (month_start(y, mo), month_start(y, mo + 1) - month_start(y, mo)),
        UNIT_QUARTER => {
            let q = (mo - 1) / 3 * 3 + 1;
            (month_start(y, q), month_start(y, q + 3) - month_start(y, q))
        }
        UNIT_YEAR => (month_start(y, 1), month_start(y + 1, 1) - month_start(y, 1)),
        _ => return None,
    })
}

pub fn ordinality(small: u32, large: u32, secs: i64, first_weekday: i64) -> Option<i64> {
    let days = secs.div_euclid(86400);
    let (y, mo, _) = civil_from_days(days);
    let large_start = if large == UNIT_ERA { days_from_civil(1, 1, 1) * 86400 } else { unit_bounds(large, secs, first_weekday)?.0 };
    if is_week_unit(large) && is_week_unit(small) {
        return None;
    }
    let fixed = |len: i64| Some((secs - large_start).div_euclid(len) + 1);
    match small {
        UNIT_SECOND if large != UNIT_SECOND => fixed(1),
        UNIT_MINUTE if !matches!(large, UNIT_SECOND | UNIT_MINUTE) => fixed(60),
        UNIT_HOUR if !matches!(large, UNIT_SECOND | UNIT_MINUTE | UNIT_HOUR) => fixed(3600),
        UNIT_DAY | UNIT_WEEKDAY if !matches!(large, UNIT_SECOND | UNIT_MINUTE | UNIT_HOUR | UNIT_DAY | UNIT_WEEKDAY) => fixed(86400),
        s if is_week_unit(s) && matches!(large, UNIT_MONTH | UNIT_QUARTER | UNIT_YEAR | UNIT_ERA) => {
            let start_day = large_start.div_euclid(86400);
            let offset = (weekday_of_day(start_day) - first_weekday).rem_euclid(7);
            Some((days - start_day + offset) / 7 + 1)
        }
        UNIT_MONTH => match large {
            UNIT_QUARTER => Some((mo - 1) % 3 + 1),
            UNIT_YEAR => Some(mo),
            UNIT_ERA => Some((y - 1) * 12 + mo),
            _ => None,
        },
        UNIT_QUARTER => match large {
            UNIT_YEAR => Some((mo - 1) / 3 + 1),
            UNIT_ERA => Some((y - 1) * 4 + (mo - 1) / 3 + 1),
            _ => None,
        },
        UNIT_YEAR if large == UNIT_ERA => Some(y),
        _ => None,
    }
}

fn wall_secs(m: &mut Machine, zone: &TimeZoneData, date: Id) -> i64 {
    let t = interval_of(m, date);
    wall_of(zone, t).floor() as i64
}

fn range_of_unit_start(m: &mut Machine) {
    let (this, _sel, unit, start, interval, date): (Id, Sel, u32, GuestPtr, GuestPtr, Id) = m.args();
    let zone = zone_of(m, this);
    let secs = wall_secs(m, &zone, date);
    let fw = first_weekday_of(m, this);
    let Some((s, len)) = unit_bounds(unit, secs, fw) else {
        m.ret_bool(false);
        return;
    };
    let (from, len) = if matches!(unit, UNIT_SECOND | UNIT_MINUTE | UNIT_HOUR) {
        let t = interval_of(m, date);
        (s as f64 - zone.offset_at(t) as f64 - REFERENCE_EPOCH, len as f64)
    } else {
        let from = reference_of(&zone, s as f64);
        (from, reference_of(&zone, (s + len) as f64) - from)
    };
    if start != 0 {
        let d = new_date(m, from);
        let d = autorelease(m, d);
        m.mem_mut().write_u32(start, d);
    }
    if interval != 0 {
        m.mem_mut().write_u64(interval, len.to_bits());
    }
    m.ret_bool(true);
}

fn ordinality_of_unit(m: &mut Machine) {
    let (this, _sel, small, large, date): (Id, Sel, u32, u32, Id) = m.args();
    let zone = zone_of(m, this);
    let secs = wall_secs(m, &zone, date);
    let fw = first_weekday_of(m, this);
    let r = ordinality(small, large, secs, fw).map(|v| v as u32).unwrap_or(0x7fff_ffff);
    m.ret_u32(r);
}

fn is_same_day(m: &mut Machine) {
    let (this, _sel, a, b): (Id, Sel, Id, Id) = m.args();
    let zone = zone_of(m, this);
    let sa = wall_secs(m, &zone, a);
    let sb = wall_secs(m, &zone, b);
    m.ret_bool(sa.div_euclid(86400) == sb.div_euclid(86400));
}

fn start_of_day(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let zone = zone_of(m, this);
    let secs = wall_secs(m, &zone, date);
    let d = new_date(m, reference_of(&zone, (secs.div_euclid(86400) * 86400) as f64));
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn components_from_date(m: &mut Machine) {
    let (this, _sel, units, date): (Id, Sel, u32, Id) = m.args();
    let fw = first_weekday_of(m, this);
    let zone = zone_of(m, this);
    let t = interval_of(m, date);
    let t = wall_of(&zone, t);
    let secs = t.floor() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    let comps = Components {
        year: y,
        month: mo,
        day: d,
        hour: rem / 3600,
        minute: (rem / 60) % 60,
        second: rem % 60,
        weekday: (days + 4).rem_euclid(7) + 1,
        era: 1,
        week: week_of_year(y, days),
        weekday_ordinal: (d - 1) / 7 + 1,
        nanosecond: ((t - t.floor()) * 1e9) as i64,
        week_of_month: ordinality(UNIT_WEEK_OF_MONTH, UNIT_MONTH, secs, fw).unwrap_or(UNDEFINED),
        week_of_year: ordinality(UNIT_WEEK_OF_YEAR, UNIT_YEAR, secs, fw).unwrap_or(UNDEFINED),
    };
    let cls = objc::class_named(m, "NSDateComponents");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, comps);
    if units & UNIT_TIME_ZONE != 0 {
        ext::<OwnZone>(m, o).0 = Some((zone.zone, zone.name));
    }
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn date_from_components(m: &mut Machine) {
    let (this, _sel, comps): (Id, Sel, Id) = m.args();
    let zone = own_zone(m, comps).unwrap_or_else(|| zone_of(m, this));
    let c = m.objc.host::<Components>(comps).copied().unwrap_or_default();
    let fix = |v: i64, d: i64| if v == UNDEFINED { d } else { v };
    let days = days_from_date(fix(c.year, 2001), fix(c.month, 1), fix(c.day, 1));
    let t = days * 86400 + fix(c.hour, 0) * 3600 + fix(c.minute, 0) * 60 + fix(c.second, 0);
    let d = new_date(m, reference_of(&zone, t as f64) + fix(c.nanosecond, 0) as f64 / 1e9);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn comps_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(
        this,
        Components {
            year: UNDEFINED,
            month: UNDEFINED,
            day: UNDEFINED,
            hour: UNDEFINED,
            minute: UNDEFINED,
            second: UNDEFINED,
            weekday: UNDEFINED,
            era: UNDEFINED,
            week: UNDEFINED,
            weekday_ordinal: UNDEFINED,
            nanosecond: UNDEFINED,
            week_of_month: UNDEFINED,
            week_of_year: UNDEFINED,
        },
    );
    m.ret_u32(this);
}

macro_rules! comp_accessors {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = m.objc.host::<Components>(this).map(|c| c.$field).unwrap_or(UNDEFINED);
            m.ret_i32(r as i32);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            if let Some(c) = m.objc.host_mut::<Components>(this) {
                c.$field = v as i64;
            }
        }
    };
}

comp_accessors!(year, set_year, year);
comp_accessors!(month, set_month, month);
comp_accessors!(day, set_day, day);
comp_accessors!(hour, set_hour, hour);
comp_accessors!(minute, set_minute, minute);
comp_accessors!(second, set_second, second);
comp_accessors!(weekday, set_weekday, weekday);
comp_accessors!(era, set_era, era);
comp_accessors!(week, set_week, week);
comp_accessors!(weekday_ordinal, set_weekday_ordinal, weekday_ordinal);
comp_accessors!(nanosecond, set_nanosecond, nanosecond);
comp_accessors!(week_of_month, set_week_of_month, week_of_month);
comp_accessors!(week_of_year_comp, set_week_of_year_comp, week_of_year);

fn week_of_year(y: i64, days: i64) -> i64 {
    let jan1 = days_from_civil(y, 1, 1);
    let jan1_wd = (jan1 + 4).rem_euclid(7);
    (days - jan1 + jan1_wd) / 7 + 1
}

fn split_time(t: f64) -> (i64, i64, i64, i64) {
    let secs = t.floor() as i64;
    let days = secs.div_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    (y, mo, d, secs.rem_euclid(86400))
}

fn add_months(t: f64, months: i64) -> f64 {
    let (y, mo, d, rem) = split_time(t);
    let total = y * 12 + (mo - 1) + months;
    let ny = total.div_euclid(12);
    let nm = total.rem_euclid(12) + 1;
    let dim = days_from_civil(if nm == 12 { ny + 1 } else { ny }, if nm == 12 { 1 } else { nm + 1 }, 1) - days_from_civil(ny, nm, 1);
    let nd = d.min(dim);
    (days_from_civil(ny, nm, nd) * 86400 + rem) as f64 + (t - t.floor())
}

fn components_between(m: &mut Machine) {
    let (this, _sel, units, from, to, _opts): (Id, Sel, u32, Id, Id, u32) = m.args();
    let zone = zone_of(m, this);
    let (from, to) = (interval_of(m, from), interval_of(m, to));
    let (a, b) = (wall_of(&zone, from), wall_of(&zone, to));
    let mut c = Components { year: UNDEFINED, month: UNDEFINED, day: UNDEFINED, hour: UNDEFINED, minute: UNDEFINED, second: UNDEFINED, weekday: UNDEFINED, era: UNDEFINED, week: UNDEFINED, weekday_ordinal: UNDEFINED, nanosecond: UNDEFINED, week_of_month: UNDEFINED, week_of_year: UNDEFINED };
    let mut anchor = a;
    if units & (4 | 8) != 0 {
        let (y1, m1, _, _) = split_time(a);
        let (y2, m2, _, _) = split_time(b);
        let mut months = (y2 * 12 + m2) - (y1 * 12 + m1);
        if months > 0 && add_months(a, months) > b {
            months -= 1;
        } else if months < 0 && add_months(a, months) < b {
            months += 1;
        }
        if units & 4 != 0 {
            c.year = months / 12;
            if units & 8 != 0 {
                c.month = months % 12;
            } else {
                months = c.year * 12;
            }
        } else {
            c.month = months;
        }
        anchor = add_months(a, months);
    }
    let mut days = ((b - anchor) / 86400.0).trunc() as i64;
    let left = |days: i64| {
        let at = anchor + days as f64 * 86400.0;
        to - if at == a { from } else { reference_of(&zone, at) }
    };
    if days != 0 && left(days) * (days as f64) < 0.0 {
        days -= days.signum();
    }
    let counted = match units & (256 | 16) {
        0 => 0,
        256 => days / 7 * 7,
        _ => days,
    };
    let mut rem = left(counted).trunc() as i64;
    if units & 256 != 0 {
        c.week = days / 7;
    }
    if units & 16 != 0 {
        c.day = if units & 256 != 0 { days % 7 } else { days };
    }
    if units & 32 != 0 {
        c.hour = rem / 3600;
        rem -= c.hour * 3600;
    }
    if units & 64 != 0 {
        c.minute = rem / 60;
        rem -= c.minute * 60;
    }
    if units & 128 != 0 {
        c.second = rem;
    }
    if units & 2 != 0 {
        c.era = 1;
    }
    let cls = objc::class_named(m, "NSDateComponents");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn date_by_adding(m: &mut Machine) {
    let (this, _sel, comps, date, _opts): (Id, Sel, Id, Id, u32) = m.args();
    let c = m.objc.host::<Components>(comps).copied().unwrap_or_default();
    let v = |x: i64| if x == UNDEFINED { 0 } else { x };
    let mut t = interval_of(m, date);
    let months = v(c.year) * 12 + v(c.month);
    let days = v(c.week) * 7 + v(c.day);
    if months != 0 || days != 0 {
        let zone = zone_of(m, this);
        t = reference_of(&zone, add_months(wall_of(&zone, t), months) + (days * 86400) as f64);
    }
    t += (v(c.hour) * 3600 + v(c.minute) * 60 + v(c.second)) as f64;
    let d = new_date(m, t);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSCalendar",
        superclass: Some("NSObject"),
        class_methods: &[
            ("currentCalendar", current_calendar),
            ("autoupdatingCurrentCalendar", current_calendar),
        ],
        instance_methods: &[
            ("initWithCalendarIdentifier:", init_calendar),
            ("copyWithZone:", copy_calendar),
            ("timeZone", calendar_time_zone),
            ("setTimeZone:", set_time_zone),
            ("dealloc", dealloc),
            ("components:fromDate:", components_from_date),
            ("components:fromDate:toDate:options:", components_between),
            ("dateByAddingComponents:toDate:options:", date_by_adding),
            ("dateFromComponents:", date_from_components),
            ("firstWeekday", get_first_weekday),
            ("setFirstWeekday:", set_first_weekday),
            ("rangeOfUnit:startDate:interval:forDate:", range_of_unit_start),
            ("ordinalityOfUnit:inUnit:forDate:", ordinality_of_unit),
            ("isDate:inSameDayAsDate:", is_same_day),
            ("startOfDayForDate:", start_of_day),
        ],
    },
    ClassTemplate {
        name: "NSDateComponents",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", comps_init),
            ("timeZone", components_time_zone),
            ("setTimeZone:", set_time_zone),
            ("dealloc", dealloc),
            ("year", year),
            ("setYear:", set_year),
            ("month", month),
            ("setMonth:", set_month),
            ("day", day),
            ("setDay:", set_day),
            ("hour", hour),
            ("setHour:", set_hour),
            ("minute", minute),
            ("setMinute:", set_minute),
            ("second", second),
            ("setSecond:", set_second),
            ("weekday", weekday),
            ("setWeekday:", set_weekday),
            ("era", era),
            ("setEra:", set_era),
            ("week", week),
            ("setWeek:", set_week),
            ("weekdayOrdinal", weekday_ordinal),
            ("setWeekdayOrdinal:", set_weekday_ordinal),
            ("nanosecond", nanosecond),
            ("setNanosecond:", set_nanosecond),
            ("weekOfMonth", week_of_month),
            ("setWeekOfMonth:", set_week_of_month),
            ("weekOfYear", week_of_year_comp),
            ("setWeekOfYear:", set_week_of_year_comp),
        ],
    },
];

#[cfg(test)]
mod tests {
    #[test]
    fn calendar_units_and_ordinality() {
        use super::{days_from_civil, ordinality, unit_bounds};
        let secs = days_from_civil(2024, 3, 13) * 86400 + 15 * 3600 + 30 * 60 + 5;
        assert_eq!(unit_bounds(16, secs, 1), Some((days_from_civil(2024, 3, 13) * 86400, 86400)));
        assert_eq!(unit_bounds(8, secs, 1), Some((days_from_civil(2024, 3, 1) * 86400, 31 * 86400)));
        assert_eq!(unit_bounds(4, secs, 1), Some((days_from_civil(2024, 1, 1) * 86400, 366 * 86400)));
        assert_eq!(unit_bounds(8192, secs, 1), Some((days_from_civil(2024, 3, 10) * 86400, 7 * 86400)));
        assert_eq!(unit_bounds(8192, secs, 2), Some((days_from_civil(2024, 3, 11) * 86400, 7 * 86400)));
        assert_eq!(ordinality(16, 8, secs, 1), Some(13));
        assert_eq!(ordinality(16, 4, secs, 1), Some(31 + 29 + 13));
        assert_eq!(ordinality(512, 8192, secs, 1), Some(4));
        assert_eq!(ordinality(512, 8192, secs, 2), Some(3));
        assert_eq!(ordinality(32, 16, secs, 1), Some(16));
        assert_eq!(ordinality(4096, 8, secs, 1), Some(3));
        assert_eq!(ordinality(8192, 4, secs, 1), Some(11));
        assert_eq!(ordinality(8, 4, secs, 1), Some(3));
    }

    fn date(b: &mut crate::testbench::Bench, unix: i64) -> u32 {
        super::new_date(&mut b.m, unix as f64 - super::REFERENCE_EPOCH)
    }

    fn unix(b: &mut crate::testbench::Bench, d: u32) -> i64 {
        (super::interval_of(&mut b.m, d) + super::REFERENCE_EPOCH) as i64
    }

    #[test]
    fn calendars_use_the_system_zone_or_their_own() {
        let mut b = crate::testbench::Bench::new();
        b.m.options.time_zone = "Asia/Tokyo".to_string();
        let cal = b.class_msg("NSCalendar", "currentCalendar", &[]);
        let d = date(&mut b, 1_735_138_800);
        let parts = b.msg(cal, "components:fromDate:", &[16 | 32 | super::UNIT_TIME_ZONE, d]);
        assert_eq!((b.msg(parts, "day", &[]), b.msg(parts, "hour", &[])), (26, 0));
        let back = b.msg(cal, "dateFromComponents:", &[parts]);
        assert_eq!(unix(&mut b, back), 1_735_138_800);
        let zone = b.msg(parts, "timeZone", &[]);
        let name = b.msg(zone, "name", &[]);
        assert_eq!(b.string_of(name).as_deref(), Some("Asia/Tokyo"));
        let paris = b.string("Europe/Paris");
        let paris = b.class_msg("NSTimeZone", "timeZoneWithName:", &[paris]);
        b.msg(cal, "setTimeZone:", &[paris]);
        let copy = b.msg(cal, "copy", &[]);
        let parts = b.msg(copy, "components:fromDate:", &[16 | 32, d]);
        assert_eq!((b.msg(parts, "day", &[]), b.msg(parts, "hour", &[])), (25, 16));
        assert_eq!(b.msg(parts, "timeZone", &[]), 0);
        let start = b.msg(copy, "startOfDayForDate:", &[d]);
        assert_eq!(unix(&mut b, start), 1_735_081_200);
    }

    #[test]
    fn days_keep_their_wall_time_across_a_clock_change() {
        let mut b = crate::testbench::Bench::new();
        b.m.options.time_zone = "Europe/Paris".to_string();
        let cal = b.class_msg("NSCalendar", "currentCalendar", &[]);
        let noon = date(&mut b, 1_743_246_000);
        let step = b.class_msg("NSDateComponents", "alloc", &[]);
        let step = b.msg(step, "init", &[]);
        b.msg(step, "setDay:", &[1]);
        let next = b.msg(cal, "dateByAddingComponents:toDate:options:", &[step, noon, 0]);
        assert_eq!(unix(&mut b, next), 1_743_246_000 + 23 * 3600);
        let gap = b.msg(cal, "components:fromDate:toDate:options:", &[16 | 32, noon, next, 0]);
        assert_eq!((b.msg(gap, "day", &[]), b.msg(gap, "hour", &[])), (1, 0));
        let hours = b.msg(cal, "components:fromDate:toDate:options:", &[32, noon, next, 0]);
        assert_eq!(b.msg(hours, "hour", &[]), 23);
        let (start, length) = (b.alloc(4), b.alloc(8));
        b.msg(cal, "rangeOfUnit:startDate:interval:forDate:", &[16, start, length, next]);
        assert_eq!(f64::from_bits(b.m.mem().read_u64(length)), 82_800.0);
    }
}

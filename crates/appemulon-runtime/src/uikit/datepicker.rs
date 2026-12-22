use super::geometry::Rect;
use super::view::bounds_of;
use super::{ext, ext_take};
use crate::foundation::coder;
use crate::foundation::date::{interval_of, new_date, now_reference};
use crate::foundation::string::new_autoreleased;
use crate::libc::time::{civil_from_days, days_from_civil};
use crate::objc::{self, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

const VALUE_CHANGED: u32 = 1 << 12;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const SHORT_MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const FIRST_DAY: i64 = -11_323;
const LAST_DAY: i64 = 47_846;

#[derive(serde::Serialize, serde::Deserialize)]
struct DateData {
    date: f64,
    mode: i32,
    min: Option<f64>,
    max: Option<f64>,
    interval: i32,
    countdown: f64,
    locale: Id,
    calendar: Id,
    zone: Id,
    picker: Id,
    source: Id,
}

impl Default for DateData {
    fn default() -> Self {
        DateData { date: now_reference(), mode: 2, min: None, max: None, interval: 1, countdown: 0.0, locale: NIL, calendar: NIL, zone: NIL, picker: NIL, source: NIL }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Column {
    Month,
    Day,
    Year,
    Hour,
    Minute,
    Meridiem,
    Days,
    CountHours,
    CountMinutes,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Owner(Id);

pub fn columns(mode: i32) -> &'static [Column] {
    match mode {
        0 => &[Column::Hour, Column::Minute, Column::Meridiem],
        1 => &[Column::Month, Column::Day, Column::Year],
        3 => &[Column::CountHours, Column::CountMinutes],
        _ => &[Column::Days, Column::Hour, Column::Minute, Column::Meridiem],
    }
}

pub fn row_count(c: Column, interval: i32) -> i32 {
    let step = interval.clamp(1, 30);
    match c {
        Column::Month => 12,
        Column::Day => 31,
        Column::Year => 9999,
        Column::Hour => 12,
        Column::Minute | Column::CountMinutes => (60 + step - 1) / step,
        Column::Meridiem => 2,
        Column::Days => (LAST_DAY - FIRST_DAY + 1) as i32,
        Column::CountHours => 24,
    }
}

pub fn days_in_month(y: i64, mo: i64) -> i64 {
    let next = if mo == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, mo + 1, 1) };
    next - days_from_civil(y, mo, 1)
}

pub struct Local {
    pub day: i64,
    pub second: i64,
}

const REFERENCE_DAY: i64 = 11_323;

pub fn split(local: f64) -> Local {
    let whole = local.floor() as i64;
    Local { day: whole.div_euclid(86_400) + REFERENCE_DAY, second: whole.rem_euclid(86_400) }
}

pub fn join(day: i64, second: i64, fraction: f64) -> f64 {
    ((day - REFERENCE_DAY) * 86_400 + second) as f64 + fraction
}

pub fn row_for(c: Column, l: &Local, interval: i32, countdown: f64) -> i32 {
    let (y, mo, d) = civil_from_days(l.day);
    let hour = l.second / 3600;
    let minute = (l.second / 60) % 60;
    let step = interval.clamp(1, 30) as i64;
    match c {
        Column::Month => (mo - 1) as i32,
        Column::Day => (d - 1) as i32,
        Column::Year => (y - 1).clamp(0, 9998) as i32,
        Column::Hour => ((hour + 11) % 12) as i32,
        Column::Minute => (minute / step) as i32,
        Column::Meridiem => (hour >= 12) as i32,
        Column::Days => (l.day.clamp(FIRST_DAY, LAST_DAY) - FIRST_DAY) as i32,
        Column::CountHours => ((countdown as i64) / 3600).clamp(0, 23) as i32,
        Column::CountMinutes => (((countdown as i64) / 60 % 60) / step) as i32,
    }
}

pub fn apply_rows(cols: &[Column], rows: &[i32], l: &Local, interval: i32) -> Local {
    let (mut y, mut mo, mut d) = civil_from_days(l.day);
    let mut day = None;
    let mut hour = l.second / 3600;
    let mut minute = (l.second / 60) % 60;
    let second = l.second % 60;
    let step = interval.clamp(1, 30) as i64;
    let mut pm = hour >= 12;
    let mut h12 = hour % 12;
    for (c, r) in cols.iter().zip(rows) {
        let r = *r as i64;
        match c {
            Column::Month => mo = r + 1,
            Column::Day => d = r + 1,
            Column::Year => y = r + 1,
            Column::Hour => h12 = (r + 1) % 12,
            Column::Minute => minute = (r * step).min(59),
            Column::Meridiem => pm = r == 1,
            Column::Days => day = Some(FIRST_DAY + r),
            Column::CountHours | Column::CountMinutes => {}
        }
    }
    if cols.contains(&Column::Hour) {
        hour = h12 + if pm { 12 } else { 0 };
    }
    let day = day.unwrap_or_else(|| days_from_civil(y, mo, d.min(days_in_month(y, mo))));
    Local { day, second: hour * 3600 + minute * 60 + second }
}

pub fn countdown_from(cols: &[Column], rows: &[i32], interval: i32) -> f64 {
    let step = interval.clamp(1, 30) as i64;
    let mut secs = 0i64;
    for (c, r) in cols.iter().zip(rows) {
        match c {
            Column::CountHours => secs += *r as i64 * 3600,
            Column::CountMinutes => secs += *r as i64 * step * 60,
            _ => {}
        }
    }
    secs.max(60) as f64
}

pub fn title(c: Column, row: i32, interval: i32, today: i64) -> String {
    let step = interval.clamp(1, 30);
    match c {
        Column::Month => MONTHS[(row as usize).min(11)].to_string(),
        Column::Day => (row + 1).to_string(),
        Column::Year => (row + 1).to_string(),
        Column::Hour => (row + 1).to_string(),
        Column::Minute => format!("{:02}", row * step),
        Column::Meridiem => if row == 0 { "AM" } else { "PM" }.to_string(),
        Column::Days => {
            let day = FIRST_DAY + row as i64;
            if day == today {
                return "Today".to_string();
            }
            let (_, mo, d) = civil_from_days(day);
            format!("{} {} {}", WEEKDAYS[day.rem_euclid(7) as usize], SHORT_MONTHS[(mo - 1) as usize], d)
        }
        Column::CountHours => format!("{row} hours"),
        Column::CountMinutes => format!("{} min", row * step),
    }
}

fn data(m: &mut Machine, v: Id) -> &mut DateData {
    ext::<DateData>(m, v)
}

fn offset(m: &mut Machine, v: Id, at: f64) -> f64 {
    let zone = data(m, v).zone;
    crate::foundation::timezone::data_of(m, zone).offset_at(at) as f64
}

fn local_of(m: &mut Machine, v: Id) -> Local {
    let date = data(m, v).date;
    let off = offset(m, v, date);
    split(date + off)
}

fn sync_picker(m: &mut Machine, v: Id) {
    let picker = data(m, v).picker;
    if picker == NIL {
        return;
    }
    let (mode, interval, countdown) = {
        let d = data(m, v);
        (d.mode, d.interval, d.countdown)
    };
    let l = local_of(m, v);
    msg(m, picker, "reloadAllComponents", &[]);
    for (i, c) in columns(mode).iter().enumerate() {
        let row = row_for(*c, &l, interval, countdown);
        msg(m, picker, "selectRow:inComponent:animated:", &[row as u32, i as u32, 0]);
    }
}

fn clamp(m: &mut Machine, v: Id, t: f64) -> f64 {
    let d = data(m, v);
    let t = d.min.map_or(t, |lo| t.max(lo));
    d.max.map_or(t, |hi| t.min(hi))
}

fn source_owner(m: &Machine, s: Id) -> Id {
    m.objc.host::<Owner>(s).map(|o| o.0).unwrap_or(NIL)
}

fn ds_components(m: &mut Machine) {
    let (this, _sel, _picker): (Id, Sel, Id) = m.args();
    let owner = source_owner(m, this);
    let mode = if owner == NIL { 2 } else { data(m, owner).mode };
    m.ret_u32(columns(mode).len() as u32);
}

fn ds_rows(m: &mut Machine) {
    let (this, _sel, _picker, component): (Id, Sel, Id, u32) = m.args();
    let owner = source_owner(m, this);
    if owner == NIL {
        m.ret_i32(0);
        return;
    }
    let (mode, interval) = (data(m, owner).mode, data(m, owner).interval);
    let r = columns(mode).get(component as usize).map_or(0, |c| row_count(*c, interval));
    m.ret_i32(r);
}

fn ds_title(m: &mut Machine) {
    let (this, _sel, _picker, row, component): (Id, Sel, Id, i32, u32) = m.args();
    let owner = source_owner(m, this);
    if owner == NIL {
        m.ret_u32(NIL);
        return;
    }
    let (mode, interval) = (data(m, owner).mode, data(m, owner).interval);
    let now = now_reference();
    let today = split(now + offset(m, owner, now)).day;
    let r = match columns(mode).get(component as usize) {
        Some(c) => {
            let t = title(*c, row, interval, today);
            new_autoreleased(m, &t)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn ds_selected(m: &mut Machine) {
    let (this, _sel, picker, _row, _component): (Id, Sel, Id, i32, u32) = m.args();
    let owner = source_owner(m, this);
    if owner == NIL {
        return;
    }
    let (mode, interval) = (data(m, owner).mode, data(m, owner).interval);
    let cols = columns(mode);
    let rows: Vec<i32> = (0..cols.len()).map(|i| msg(m, picker, "selectedRowInComponent:", &[i as u32]) as i32).collect();
    if mode == 3 {
        data(m, owner).countdown = countdown_from(cols, &rows, interval);
    } else {
        let l = local_of(m, owner);
        let fraction = data(m, owner).date.fract();
        let next = apply_rows(cols, &rows, &l, interval);
        let guess = join(next.day, next.second, fraction);
        let t = guess - offset(m, owner, guess);
        let clamped = clamp(m, owner, t);
        data(m, owner).date = clamped;
        if clamped != t {
            sync_picker(m, owner);
        }
    }
    super::controls::send_actions(m, owner, VALUE_CHANGED, NIL);
}

fn call_control(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIControl");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn build(m: &mut Machine, this: Id) {
    let cls = objc::class_named(m, "_UIDatePickerDataSource");
    let source = objc::alloc_object(m, cls);
    m.objc.set_host(source, Owner(this));
    let b = bounds_of(m, this);
    let pcls = objc::class_named(m, "UIPickerView");
    let picker = msg(m, pcls, "alloc", &[]);
    let picker = msg(m, picker, "initWithFrame:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
    msg(m, picker, "setDataSource:", &[source]);
    msg(m, picker, "setDelegate:", &[source]);
    msg(m, picker, "setShowsSelectionIndicator:", &[1]);
    msg(m, this, "addSubview:", &[picker]);
    let d = data(m, this);
    d.picker = picker;
    d.source = source;
    sync_picker(m, this);
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let h = 216.0f32;
    let w = if f.w > 0.0 { f.w } else { 320.0 };
    let r = call_control(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), w.to_bits(), h.to_bits()]);
    if r != NIL {
        data(m, r);
        build(m, r);
    }
    m.ret_u32(r);
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = call_control(m, this, "initWithCoder:", &[c]);
    if r != NIL {
        let mode = coder::decode_int(m, c, "UIDatePickerMode") as i32;
        let interval = coder::decode_int(m, c, "UIMinuteInterval") as i32;
        let date = coder::decode_object(m, c, "UIDate");
        let min = coder::decode_object(m, c, "UIMinimumDate");
        let max = coder::decode_object(m, c, "UIMaximumDate");
        let date = (date != NIL).then(|| interval_of(m, date));
        let min = (min != NIL).then(|| interval_of(m, min));
        let max = (max != NIL).then(|| interval_of(m, max));
        let d = data(m, r);
        d.mode = mode.clamp(0, 3);
        d.interval = if interval > 0 { interval } else { 1 };
        d.min = min;
        d.max = max;
        if let Some(t) = date {
            d.date = t;
        }
        build(m, r);
    }
    m.ret_u32(r);
}

fn layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let picker = data(m, this).picker;
    if picker != NIL {
        let b = bounds_of(m, this);
        super::view::set_frame(m, picker, b);
    }
}

fn date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = data(m, this).date;
    let d = new_date(m, t);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

fn store_date(m: &mut Machine, this: Id, d: Id) {
    if d == NIL {
        return;
    }
    let t = interval_of(m, d);
    let t = clamp(m, this, t);
    data(m, this).date = t;
    sync_picker(m, this);
}

fn set_date(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    store_date(m, this, d);
}

fn set_date_animated(m: &mut Machine) {
    let (this, _sel, d, _animated): (Id, Sel, Id, bool) = m.args();
    store_date(m, this, d);
}

fn mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).mode;
    m.ret_i32(r);
}

fn set_mode(m: &mut Machine) {
    let (this, _sel, mode): (Id, Sel, i32) = m.args();
    data(m, this).mode = mode.clamp(0, 3);
    sync_picker(m, this);
}

fn optional_date(m: &mut Machine, t: Option<f64>) -> Id {
    match t {
        Some(t) => {
            let d = new_date(m, t);
            objc::autorelease(m, d)
        }
        None => NIL,
    }
}

fn minimum(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = data(m, this).min;
    let r = optional_date(m, t);
    m.ret_u32(r);
}

fn maximum(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = data(m, this).max;
    let r = optional_date(m, t);
    m.ret_u32(r);
}

fn set_limit(m: &mut Machine, this: Id, d: Id, lower: bool) {
    let t = (d != NIL).then(|| interval_of(m, d));
    if lower {
        data(m, this).min = t;
    } else {
        data(m, this).max = t;
    }
    let current = data(m, this).date;
    let clamped = clamp(m, this, current);
    data(m, this).date = clamped;
    sync_picker(m, this);
}

fn set_minimum(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    set_limit(m, this, d, true);
}

fn set_maximum(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    set_limit(m, this, d, false);
}

fn minute_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).interval;
    m.ret_i32(r);
}

fn set_minute_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    if (1..=30).contains(&v) && 60 % v == 0 {
        data(m, this).interval = v;
        sync_picker(m, this);
    }
}

fn countdown(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).countdown;
    m.ret_f64(r);
}

fn set_countdown(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    data(m, this).countdown = v.clamp(0.0, 86_399.0);
    sync_picker(m, this);
}

macro_rules! object_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut data(m, this).$field, v);
            objc::release(m, old);
            sync_picker(m, this);
        }
    };
}

object_prop!(locale, set_locale, locale);
object_prop!(calendar, set_calendar, calendar);
object_prop!(time_zone, set_time_zone, zone);

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<DateData>(m, this) {
        if d.picker != NIL {
            msg(m, d.picker, "setDataSource:", &[NIL]);
            msg(m, d.picker, "setDelegate:", &[NIL]);
        }
        crate::foundation::util::release_all(m, &[d.locale, d.calendar, d.zone, d.picker, d.source]);
    }
    call_control(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIDatePicker",
        superclass: Some("UIControl"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", init_with_frame),
            ("initWithCoder:", init_with_coder),
            ("layoutSubviews", layout_subviews),
            ("date", date),
            ("setDate:", set_date),
            ("setDate:animated:", set_date_animated),
            ("datePickerMode", mode),
            ("setDatePickerMode:", set_mode),
            ("minimumDate", minimum),
            ("setMinimumDate:", set_minimum),
            ("maximumDate", maximum),
            ("setMaximumDate:", set_maximum),
            ("minuteInterval", minute_interval),
            ("setMinuteInterval:", set_minute_interval),
            ("countDownDuration", countdown),
            ("setCountDownDuration:", set_countdown),
            ("locale", locale),
            ("setLocale:", set_locale),
            ("calendar", calendar),
            ("setCalendar:", set_calendar),
            ("timeZone", time_zone),
            ("setTimeZone:", set_time_zone),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "_UIDatePickerDataSource",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("numberOfComponentsInPickerView:", ds_components),
            ("pickerView:numberOfRowsInComponent:", ds_rows),
            ("pickerView:titleForRow:forComponent:", ds_title),
            ("pickerView:didSelectRow:inComponent:", ds_selected),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_day_is_2001_01_01() {
        assert_eq!(days_from_civil(2001, 1, 1), REFERENCE_DAY);
        assert_eq!(days_from_civil(1970, 1, 1) - REFERENCE_DAY, -11_323);
        assert_eq!(FIRST_DAY, 0 - REFERENCE_DAY);
        assert_eq!(days_from_civil(2100, 12, 31), LAST_DAY);
    }

    #[test]
    fn rows_round_trip_through_dates() {
        let l = split(join(days_from_civil(2012, 2, 29), 15 * 3600 + 7 * 60 + 9, 0.0));
        let cols = columns(1);
        let rows: Vec<i32> = cols.iter().map(|c| row_for(*c, &l, 1, 0.0)).collect();
        assert_eq!(rows, vec![1, 28, 2011]);
        let time_cols = columns(0);
        let time_rows: Vec<i32> = time_cols.iter().map(|c| row_for(*c, &l, 5, 0.0)).collect();
        assert_eq!(time_rows, vec![2, 1, 1]);
        let back = apply_rows(time_cols, &[11, 0, 0], &l, 5);
        assert_eq!(back.day, l.day);
        assert_eq!(back.second, 9);
    }

    #[test]
    fn day_is_clamped_to_the_month() {
        let l = split(join(days_from_civil(2013, 1, 31), 0, 0.0));
        let next = apply_rows(columns(1), &[1, 30, 2012], &l, 1);
        assert_eq!(civil_from_days(next.day), (2013, 2, 28));
    }

    #[test]
    fn titles_and_countdown() {
        assert_eq!(title(Column::Minute, 3, 5, 0), "15");
        assert_eq!(title(Column::Days, (days_from_civil(2026, 12, 8) - FIRST_DAY) as i32, 1, 0), "Tue Dec 8");
        assert_eq!(title(Column::Days, 5, 1, FIRST_DAY + 5), "Today");
        assert_eq!(countdown_from(columns(3), &[1, 6], 5), 3600.0 + 1800.0);
        assert_eq!(countdown_from(columns(3), &[0, 0], 1), 60.0);
    }
}

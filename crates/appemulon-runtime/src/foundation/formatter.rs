use super::string::{new_autoreleased, to_rust};
use super::timezone;
use crate::objc::{self, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct DateFormatterData {
    format: Option<String>,
    date_style: u32,
    time_style: u32,
    zone: Id,
    locale: Id,
    calendar: Id,
    lenient: bool,
    am: Option<String>,
    pm: Option<String>,
    behavior: u32,
}

fn data(m: &mut Machine, this: Id) -> &mut DateFormatterData {
    if m.objc.host::<DateFormatterData>(this).is_none() {
        m.objc.set_host(this, DateFormatterData::default());
    }
    m.objc.host_mut::<DateFormatterData>(this).expect("formatter")
}

fn style_pattern(date: u32, time: u32) -> String {
    let d = match date {
        1 => "M/d/yy",
        2 => "MMM d, y",
        3 => "MMMM d, y",
        4 => "EEEE, MMMM d, y",
        _ => "",
    };
    let t = match time {
        1 => "h:mm a",
        2 => "h:mm:ss a",
        3 => "h:mm:ss a z",
        4 => "h:mm:ss a zzzz",
        _ => "",
    };
    match (d.is_empty(), t.is_empty()) {
        (false, false) => format!("{d} {t}"),
        (false, true) => d.to_string(),
        (true, false) => t.to_string(),
        (true, true) => String::new(),
    }
}

fn effective_format(m: &mut Machine, this: Id) -> String {
    let d = data(m, this);
    match &d.format {
        Some(f) => f.clone(),
        None => style_pattern(d.date_style, d.time_style),
    }
}

enum Tok {
    Field(char, usize),
    Lit(String),
}

fn tokenize(p: &str) -> Vec<Tok> {
    let chars: Vec<char> = p.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                out.push(Tok::Lit("'".into()));
                i += 2;
                continue;
            }
            let mut s = String::new();
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        s.push('\'');
                        i += 2;
                        continue;
                    }
                    break;
                }
                s.push(chars[i]);
                i += 1;
            }
            i += 1;
            out.push(Tok::Lit(s));
        } else if c.is_ascii_alphabetic() {
            let mut n = 1;
            while chars.get(i + n) == Some(&c) {
                n += 1;
            }
            out.push(Tok::Field(c, n));
            i += n;
        } else {
            out.push(Tok::Lit(c.to_string()));
            i += 1;
        }
    }
    out
}

fn offset_string(seconds: i32, colon: bool, z_for_zero: bool) -> String {
    if seconds == 0 && z_for_zero {
        return "Z".into();
    }
    let sign = if seconds < 0 { '-' } else { '+' };
    let a = seconds.abs();
    let (h, mi) = (a / 3600, (a % 3600) / 60);
    if colon {
        format!("{sign}{h:02}:{mi:02}")
    } else {
        format!("{sign}{h:02}{mi:02}")
    }
}

pub fn format_date(t: f64, zone: &timezone::TimeZoneData, pattern: &str, am: &str, pm: &str) -> String {
    let off = zone.offset_at(t);
    let local = t + super::date::REFERENCE_EPOCH + off as f64;
    let secs = local.floor() as i64;
    let frac = local - secs as f64;
    let Some(dt) = chrono::DateTime::from_timestamp(secs, 0).map(|d| d.naive_utc()) else {
        return String::new();
    };
    let mut out = String::new();
    for tok in tokenize(pattern) {
        match tok {
            Tok::Lit(s) => out.push_str(&s),
            Tok::Field(c, n) => {
                let num = |v: i64, n: usize| format!("{:0width$}", v, width = n);
                let s = match c {
                    'G' => if dt.year() > 0 { if n == 4 { "Anno Domini" } else { "AD" } } else if n == 4 { "Before Christ" } else { "BC" }.to_string(),
                    'y' | 'Y' | 'u' => {
                        let y = dt.year() as i64;
                        if n == 2 { num(y.rem_euclid(100), 2) } else { num(y, n) }
                    }
                    'M' | 'L' => {
                        let mo = dt.month() as usize;
                        match n {
                            1 | 2 => num(mo as i64, n),
                            3 => MONTHS[mo - 1][..3].to_string(),
                            4 => MONTHS[mo - 1].to_string(),
                            _ => MONTHS[mo - 1][..1].to_string(),
                        }
                    }
                    'd' => num(dt.day() as i64, n),
                    'D' => num(dt.ordinal() as i64, n),
                    'E' | 'e' | 'c' => {
                        let wd = dt.weekday().num_days_from_sunday() as usize;
                        if (c == 'e' || c == 'c') && n <= 2 {
                            num(wd as i64 + 1, n)
                        } else {
                            match n {
                                1..=3 => DAYS[wd][..3].to_string(),
                                4 => DAYS[wd].to_string(),
                                _ => DAYS[wd][..1].to_string(),
                            }
                        }
                    }
                    'a' => if dt.hour() < 12 { am } else { pm }.to_string(),
                    'h' => num(((dt.hour() + 11) % 12 + 1) as i64, n),
                    'H' => num(dt.hour() as i64, n),
                    'K' => num((dt.hour() % 12) as i64, n),
                    'k' => num(if dt.hour() == 0 { 24 } else { dt.hour() as i64 }, n),
                    'm' => num(dt.minute() as i64, n),
                    's' => num(dt.second() as i64, n),
                    'S' => {
                        let v = (frac * 10f64.powi(n as i32)).floor() as i64;
                        num(v, n)
                    }
                    'Z' => match n {
                        1..=3 => offset_string(off, false, false),
                        4 => format!("GMT{}", offset_string(off, true, false)),
                        _ => offset_string(off, true, true),
                    },
                    'z' => {
                        if n == 4 {
                            zone.name.clone()
                        } else {
                            zone.abbreviation_at(t)
                        }
                    }
                    'X' | 'x' => offset_string(off, n >= 3, c == 'X'),
                    'w' | 'W' | 'F' | 'q' | 'Q' => {
                        let v = match c {
                            'w' => dt.iso_week().week() as i64,
                            'W' => ((dt.day() as i64 - 1) / 7) + 1,
                            'F' => ((dt.day() as i64 - 1) / 7) + 1,
                            _ => (dt.month0() as i64 / 3) + 1,
                        };
                        num(v, n.min(2))
                    }
                    other => other.to_string().repeat(n),
                };
                out.push_str(&s);
            }
        }
    }
    out
}

struct Parsed {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    frac: f64,
    pm: Option<bool>,
    offset: Option<i32>,
    twelve: bool,
}

fn take_digits(s: &[char], i: &mut usize, max: usize) -> Option<i64> {
    let start = *i;
    let neg = s.get(*i) == Some(&'-');
    if neg {
        *i += 1;
    }
    let ds = *i;
    while *i < s.len() && s[*i].is_ascii_digit() && *i - ds < max {
        *i += 1;
    }
    if *i == ds {
        *i = start;
        return None;
    }
    let v: i64 = s[ds..*i].iter().collect::<String>().parse().ok()?;
    Some(if neg { -v } else { v })
}

fn take_name(s: &[char], i: &mut usize, names: &[&str], abbrev: Option<usize>) -> Option<usize> {
    let rest: String = s[*i..].iter().collect::<String>().to_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for (k, n) in names.iter().enumerate() {
        let cands = [n.to_lowercase(), abbrev.map(|a| n[..a.min(n.len())].to_lowercase()).unwrap_or_default()];
        for c in cands.iter().filter(|c| !c.is_empty()) {
            if rest.starts_with(c.as_str()) && best.is_none_or(|(_, l)| c.chars().count() > l) {
                best = Some((k, c.chars().count()));
            }
        }
    }
    let (k, l) = best?;
    *i += l;
    Some(k)
}

fn parse_offset(s: &[char], i: &mut usize) -> Option<i32> {
    let rest: String = s[*i..].iter().collect();
    let mut j = 0;
    if rest.starts_with("GMT") || rest.starts_with("UTC") {
        j = 3;
    }
    let r: Vec<char> = rest.chars().collect();
    if r.get(j) == Some(&'Z') {
        *i += j + 1;
        return Some(0);
    }
    let sign = match r.get(j) {
        Some('+') => 1,
        Some('-') => -1,
        _ if j == 3 => {
            *i += 3;
            return Some(0);
        }
        _ => return None,
    };
    j += 1;
    let mut digits = String::new();
    while j < r.len() && (r[j].is_ascii_digit() || r[j] == ':') && digits.len() < 5 {
        if r[j] != ':' {
            digits.push(r[j]);
        }
        j += 1;
    }
    let (h, mi) = match digits.len() {
        1 | 2 => (digits.parse::<i32>().ok()?, 0),
        3 => (digits[..1].parse::<i32>().ok()?, digits[1..].parse::<i32>().ok()?),
        4 => (digits[..2].parse::<i32>().ok()?, digits[2..].parse::<i32>().ok()?),
        _ => return None,
    };
    *i += j;
    Some(sign * (h * 3600 + mi * 60))
}

pub fn parse_date(text: &str, zone: &timezone::TimeZoneData, pattern: &str, am: &str, pm: &str) -> Option<f64> {
    let s: Vec<char> = text.chars().collect();
    let toks = tokenize(pattern);
    let mut p = Parsed { year: 2000, month: 1, day: 1, hour: 0, minute: 0, second: 0, frac: 0.0, pm: None, offset: None, twelve: false };
    let mut i = 0;
    for (ti, tok) in toks.iter().enumerate() {
        let next_numeric = matches!(toks.get(ti + 1), Some(Tok::Field(c, _)) if "yYuMLdDhHKkmsS".contains(*c));
        match tok {
            Tok::Lit(l) => {
                for lc in l.chars() {
                    if lc.is_whitespace() {
                        while i < s.len() && s[i].is_whitespace() {
                            i += 1;
                        }
                    } else if s.get(i) == Some(&lc) {
                        i += 1;
                    } else {
                        return None;
                    }
                }
            }
            Tok::Field(c, n) => {
                let width = if next_numeric || *c == 'S' { *n } else { usize::MAX };
                let width = if *c == 'y' && *n == 2 && next_numeric { 2 } else { width };
                match c {
                    'y' | 'Y' | 'u' => {
                        let start = i;
                        let v = take_digits(&s, &mut i, if *n == 2 { 2 } else { width })?;
                        p.year = if *n == 2 && i - start == 2 { (if v < 50 { 2000 } else { 1900 }) + v as i32 } else { v as i32 };
                    }
                    'M' | 'L' => {
                        if *n >= 3 {
                            p.month = take_name(&s, &mut i, &MONTHS, Some(3))? as u32 + 1;
                        } else {
                            p.month = take_digits(&s, &mut i, width.min(2))? as u32;
                        }
                    }
                    'd' => p.day = take_digits(&s, &mut i, width.min(2))? as u32,
                    'D' => {
                        let doy = take_digits(&s, &mut i, width.min(3))?;
                        let d = NaiveDate::from_yo_opt(p.year, doy as u32)?;
                        p.month = d.month();
                        p.day = d.day();
                    }
                    'E' | 'e' | 'c' => {
                        if *n >= 3 || *c == 'E' {
                            take_name(&s, &mut i, &DAYS, Some(3))?;
                        } else {
                            take_digits(&s, &mut i, width.min(1))?;
                        }
                    }
                    'a' => {
                        let k = take_name(&s, &mut i, &[am, pm], None)?;
                        p.pm = Some(k == 1);
                    }
                    'h' | 'K' => {
                        p.hour = take_digits(&s, &mut i, width.min(2))? as u32;
                        p.twelve = true;
                    }
                    'H' | 'k' => {
                        let h = take_digits(&s, &mut i, width.min(2))? as u32;
                        p.hour = if *c == 'k' && h == 24 { 0 } else { h };
                    }
                    'm' => p.minute = take_digits(&s, &mut i, width.min(2))? as u32,
                    's' => p.second = take_digits(&s, &mut i, width.min(2))? as u32,
                    'S' => {
                        let start = i;
                        let v = take_digits(&s, &mut i, *n)?;
                        p.frac = v as f64 / 10f64.powi((i - start) as i32);
                    }
                    'Z' | 'X' | 'x' => p.offset = Some(parse_offset(&s, &mut i)?),
                    'z' => {
                        let rest: String = s[i..].iter().collect();
                        let word: String = rest.chars().take_while(|ch| !ch.is_whitespace()).collect();
                        match parse_offset(&s, &mut i) {
                            Some(o) => p.offset = Some(o),
                            None => {
                                let z = timezone::zone_named(&word)?;
                                i += word.chars().count();
                                p.offset = Some(z.offset_at(0.0));
                            }
                        }
                    }
                    'G' => {
                        take_name(&s, &mut i, &["AD", "BC", "Anno Domini", "Before Christ"], None)?;
                    }
                    _ => return None,
                }
            }
        }
    }
    if i != s.len() {
        return None;
    }
    if p.twelve {
        p.hour %= 12;
        if p.pm == Some(true) {
            p.hour += 12;
        }
    } else if p.pm == Some(true) && p.hour < 12 {
        p.hour += 12;
    }
    let date = NaiveDate::from_ymd_opt(p.year, p.month, p.day)?;
    let dt: NaiveDateTime = date.and_hms_opt(p.hour, p.minute, p.second)?;
    let local = dt.and_utc().timestamp() as f64 + p.frac - super::date::REFERENCE_EPOCH;
    let off = match p.offset {
        Some(o) => o,
        None => {
            let guess = zone.offset_at(local);
            zone.offset_at(local - guess as f64)
        }
    };
    Some(local - off as f64)
}

fn symbols(m: &mut Machine, this: Id) -> (String, String) {
    let d = data(m, this);
    (d.am.clone().unwrap_or_else(|| "AM".into()), d.pm.clone().unwrap_or_else(|| "PM".into()))
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this).behavior = 1040;
    m.ret_u32(this);
}

fn set_date_format(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Id) = m.args();
    let s = if f == NIL { None } else { Some(to_rust(m, f)) };
    data(m, this).format = s;
}

fn date_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let f = effective_format(m, this);
    let r = new_autoreleased(m, &f);
    m.ret_u32(r);
}

fn set_date_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let d = data(m, this);
    d.date_style = v;
    d.format = None;
}

fn set_time_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let d = data(m, this);
    d.time_style = v;
    d.format = None;
}

fn date_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).date_style;
    m.ret_u32(r);
}

fn time_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).time_style;
    m.ret_u32(r);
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
        }
    };
}

object_prop!(locale, set_locale, locale);
object_prop!(calendar, set_calendar, calendar);

fn time_zone(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let z = data(m, this).zone;
    let r = if z == NIL { timezone::default_zone(m) } else { z };
    m.ret_u32(r);
}

fn set_time_zone(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut data(m, this).zone, v);
    objc::release(m, old);
}

fn set_lenient(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).lenient = v;
}

fn is_lenient(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).lenient;
    m.ret_bool(r);
}

fn set_behavior(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).behavior = v;
}

fn behavior(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).behavior;
    m.ret_u32(r);
}

fn set_am(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let s = to_rust(m, v);
    data(m, this).am = Some(s);
}

fn set_pm(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let s = to_rust(m, v);
    data(m, this).pm = Some(s);
}

fn am_symbol(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (a, _) = symbols(m, this);
    let r = new_autoreleased(m, &a);
    m.ret_u32(r);
}

fn pm_symbol(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (_, p) = symbols(m, this);
    let r = new_autoreleased(m, &p);
    m.ret_u32(r);
}

fn zone_of(m: &mut Machine, this: Id) -> timezone::TimeZoneData {
    let z = data(m, this).zone;
    timezone::data_of(m, z)
}

fn string_from_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    if date == NIL {
        m.ret_u32(NIL);
        return;
    }
    let t = super::date::interval_of(m, date);
    let pattern = effective_format(m, this);
    let zone = zone_of(m, this);
    let (a, p) = symbols(m, this);
    let s = format_date(t, &zone, &pattern, &a, &p);
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn date_from_string(m: &mut Machine) {
    let (this, _sel, text): (Id, Sel, Id) = m.args();
    if text == NIL {
        m.ret_u32(NIL);
        return;
    }
    let s = to_rust(m, text);
    let pattern = effective_format(m, this);
    let zone = zone_of(m, this);
    let (a, p) = symbols(m, this);
    let r = match parse_date(&s, &zone, &pattern, &a, &p) {
        Some(t) => {
            let d = super::date::new_date(m, t);
            objc::autorelease(m, d)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn localized_string(m: &mut Machine) {
    let (_cls, _sel, date, ds, ts): (Class, Sel, Id, u32, u32) = m.args();
    let t = super::date::interval_of(m, date);
    let zone = timezone::data_of(m, NIL);
    let s = format_date(t, &zone, &style_pattern(ds, ts), "AM", "PM");
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<DateFormatterData>(this) {
        let all = [d.zone, d.locale, d.calendar];
        super::util::release_all(m, &all);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSDateFormatter",
        superclass: Some("NSFormatter"),
        class_methods: &[("localizedStringFromDate:dateStyle:timeStyle:", localized_string)],
        instance_methods: &[
            ("init", init),
            ("dateFormat", date_format),
            ("setDateFormat:", set_date_format),
            ("dateStyle", date_style),
            ("setDateStyle:", set_date_style),
            ("timeStyle", time_style),
            ("setTimeStyle:", set_time_style),
            ("timeZone", time_zone),
            ("setTimeZone:", set_time_zone),
            ("locale", locale),
            ("setLocale:", set_locale),
            ("calendar", calendar),
            ("setCalendar:", set_calendar),
            ("isLenient", is_lenient),
            ("setLenient:", set_lenient),
            ("formatterBehavior", behavior),
            ("setFormatterBehavior:", set_behavior),
            ("AMSymbol", am_symbol),
            ("setAMSymbol:", set_am),
            ("PMSymbol", pm_symbol),
            ("setPMSymbol:", set_pm),
            ("stringFromDate:", string_from_date),
            ("dateFromString:", date_from_string),
            ("dealloc", dealloc),
        ],
    },
];

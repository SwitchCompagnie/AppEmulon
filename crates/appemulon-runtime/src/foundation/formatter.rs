use super::string::{new_autoreleased, to_rust};
use super::timezone;
use crate::frameworks::DataFn;
use crate::objc::{self, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use crate::objc::CategoryTemplate;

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
    #[serde(default)]
    cf_format: Id,
    #[serde(default)]
    relative: bool,
}

fn relative_pattern(m: &mut Machine, this: Id, t: f64, zone: &timezone::TimeZoneData) -> Option<String> {
    let d = data(m, this);
    if !d.relative || d.format.is_some() || d.date_style == 0 {
        return None;
    }
    let time_style = d.time_style;
    let now = super::date::now_reference();
    let day = |x: f64| ((x + zone.offset_at(x) as f64) / 86400.0).floor() as i64;
    let word = match day(t) - day(now) {
        0 => "Today",
        1 => "Tomorrow",
        -1 => "Yesterday",
        _ => return None,
    };
    let time = style_pattern(0, time_style);
    Some(if time.is_empty() { format!("'{word}'") } else { format!("'{word}' {time}") })
}

fn set_relative(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).relative = v;
}

fn get_relative(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).relative;
    m.ret_bool(r);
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
    let zone = zone_of(m, this);
    let pattern = match relative_pattern(m, this, t, &zone) {
        Some(p) => p,
        None => effective_format(m, this),
    };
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
        let all = [d.zone, d.locale, d.calendar, d.cf_format];
        super::util::release_all(m, &all);
    }
    free_object(m, this);
}

const AVAILABLE_FORMATS: &[(&str, &str)] = &[
    ("d", "d"),
    ("E", "ccc"),
    ("Ed", "d E"),
    ("Ehm", "E h:mm a"),
    ("EHm", "E HH:mm"),
    ("Ehms", "E h:mm:ss a"),
    ("EHms", "E HH:mm:ss"),
    ("Gy", "y G"),
    ("GyMMM", "MMM y G"),
    ("GyMMMd", "MMM d, y G"),
    ("GyMMMEd", "E, MMM d, y G"),
    ("h", "h a"),
    ("H", "HH"),
    ("hm", "h:mm a"),
    ("Hm", "HH:mm"),
    ("hms", "h:mm:ss a"),
    ("Hms", "HH:mm:ss"),
    ("hmsv", "h:mm:ss a v"),
    ("Hmsv", "HH:mm:ss v"),
    ("hmv", "h:mm a v"),
    ("Hmv", "HH:mm v"),
    ("M", "L"),
    ("Md", "M/d"),
    ("MEd", "E, M/d"),
    ("MMM", "LLL"),
    ("MMMd", "MMM d"),
    ("MMMEd", "E, MMM d"),
    ("MMMMd", "MMMM d"),
    ("ms", "mm:ss"),
    ("y", "y"),
    ("yM", "M/y"),
    ("yMd", "M/d/y"),
    ("yMEd", "E, M/d/y"),
    ("yMMM", "MMM y"),
    ("yMMMd", "MMM d, y"),
    ("yMMMEd", "E, MMM d, y"),
    ("yMMMM", "MMMM y"),
    ("yQQQ", "QQQ y"),
    ("yQQQQ", "QQQQ y"),
    ("MMMMW", "'week' W 'of' MMMM"),
    ("yw", "'week' w 'of' Y"),
];

const DATE_TIME_GLUE: &str = "{1}, {0}";

#[derive(Clone, Copy, PartialEq)]
struct Field {
    letter: char,
    len: usize,
}

fn field_kind(c: char) -> Option<char> {
    Some(match c {
        'G' => 'G',
        'y' | 'Y' | 'u' | 'U' | 'r' => 'y',
        'Q' | 'q' => 'Q',
        'M' | 'L' => 'M',
        'w' => 'w',
        'W' => 'W',
        'd' => 'd',
        'D' => 'D',
        'F' => 'F',
        'g' => 'g',
        'E' | 'e' | 'c' => 'E',
        'h' | 'H' | 'K' | 'k' => 'h',
        'm' => 'm',
        's' => 's',
        'S' | 'A' => 'S',
        'z' | 'Z' | 'O' | 'v' | 'V' | 'X' | 'x' => 'z',
        _ => return None,
    })
}

fn field_value(f: Field) -> i32 {
    const NUMERIC: i32 = 0x100;
    const DELTA: i32 = 0x10;
    let text = |len: usize| match len {
        4 => -0x104,
        5 => -0x101,
        6 => -0x102,
        _ => -0x103,
    };
    let n = f.len as i32;
    match f.letter {
        'M' | 'L' | 'Q' | 'q' | 'e' | 'c' if f.len <= 2 => NUMERIC + n,
        'M' | 'L' | 'Q' | 'q' | 'e' | 'c' | 'E' | 'G' => text(f.len),
        'h' => NUMERIC + 10 * DELTA + n,
        'H' => NUMERIC + 11 * DELTA + n,
        'K' => NUMERIC + 12 * DELTA + n,
        'k' => NUMERIC + 13 * DELTA + n,
        'z' => text(f.len) - DELTA,
        'Z' | 'O' | 'v' | 'V' | 'X' | 'x' => text(f.len),
        _ => NUMERIC + n,
    }
}

fn parse_fields(pattern: &str) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::new();
    let mut quoted = false;
    for c in pattern.chars() {
        if c == '\'' {
            quoted = !quoted;
            continue;
        }
        if quoted || !c.is_ascii_alphabetic() {
            continue;
        }
        match out.last_mut() {
            Some(f) if f.letter == c => f.len += 1,
            _ => out.push(Field { letter: c, len: 1 }),
        }
    }
    out
}

fn skeleton_fields(template: &str) -> Vec<Field> {
    let mut by_kind: Vec<(char, Field)> = Vec::new();
    for f in parse_fields(template) {
        let letter = match f.letter {
            'j' | 'J' | 'C' => 'h',
            'a' | 'b' | 'B' => continue,
            c => c,
        };
        let Some(kind) = field_kind(letter) else { continue };
        let f = Field { letter, len: f.len };
        match by_kind.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, existing)) => existing.len = existing.len.max(f.len),
            None => by_kind.push((kind, f)),
        }
    }
    by_kind.into_iter().map(|(_, f)| f).collect()
}

fn kind_of(fields: &[Field], kind: char) -> Option<Field> {
    fields.iter().copied().find(|f| field_kind(f.letter) == Some(kind))
}

fn distance(req: &[Field], cand: &[Field]) -> Option<(i32, Vec<char>)> {
    let mut d = 0;
    let mut missing = Vec::new();
    for c in cand {
        let k = field_kind(c.letter)?;
        if kind_of(req, k).is_none() {
            return None;
        }
    }
    for r in req {
        let k = field_kind(r.letter)?;
        match kind_of(cand, k) {
            Some(c) => d += (field_value(*r) - field_value(c)).abs(),
            None => {
                d += 0x1000;
                missing.push(k);
            }
        }
    }
    Some((d, missing))
}

fn best_available(req: &[Field]) -> Option<(&'static str, &'static str, Vec<char>)> {
    let mut best: Option<(i32, &'static str, &'static str, Vec<char>)> = None;
    for &(skel, pattern) in AVAILABLE_FORMATS {
        let cand = parse_fields(skel);
        if let Some((d, missing)) = distance(req, &cand) {
            if best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, skel, pattern, missing));
            }
        }
    }
    best.map(|(_, s, p, missing)| (s, p, missing))
}

fn adjust(pattern: &str, skeleton: &str, req: &[Field]) -> String {
    let skel = parse_fields(skeleton);
    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let mut quoted = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            quoted = !quoted;
            out.push(c);
            i += 1;
            continue;
        }
        if quoted || !c.is_ascii_alphabetic() {
            out.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        i += n;
        let pat = Field { letter: c, len: n };
        let Some(kind) = field_kind(c) else {
            out.extend(std::iter::repeat_n(c, n));
            continue;
        };
        let Some(r) = kind_of(req, kind) else {
            out.extend(std::iter::repeat_n(c, n));
            continue;
        };
        let letter = match kind {
            'h' => match r.letter {
                'H' | 'k' if c == 'H' => r.letter,
                'h' | 'K' if c == 'h' => r.letter,
                _ => c,
            },
            'M' | 'E' => c,
            'y' if r.letter != 'Y' => c,
            _ => r.letter,
        };
        let numeric = |f: Field| field_value(f) > 0;
        let len = match (kind, kind_of(&skel, kind)) {
            ('h' | 'm' | 's', _) => n,
            (_, Some(s)) if s.len == r.len || numeric(s) != numeric(pat) => n,
            _ => r.len,
        };
        out.extend(std::iter::repeat_n(letter, len));
    }
    out
}

fn with_fraction(pattern: String, req: &[Field]) -> String {
    let Some(frac) = kind_of(req, 'S') else { return pattern };
    match pattern.rfind('s') {
        Some(i) => format!("{}.{}{}", &pattern[..=i], "S".repeat(frac.len), &pattern[i + 1..]),
        None => pattern,
    }
}

fn append_item(pattern: String, f: Field) -> String {
    let text: String = std::iter::repeat_n(f.letter, f.len).collect();
    let name = match field_kind(f.letter) {
        Some('G') | Some('E') | Some('z') => return format!("{pattern} {text}"),
        Some('y') => return format!("{pattern} {text}"),
        Some('Q') => "quarter",
        Some('M') => "month",
        Some('w') | Some('W') => "week",
        Some('d') | Some('D') | Some('F') | Some('g') => "day",
        Some('h') => "hour",
        Some('m') => "minute",
        Some('s') | Some('S') => "second",
        _ => return format!("{pattern} {text}"),
    };
    format!("{pattern} ('{name}': {text})")
}

fn best_for(req: &[Field]) -> Option<String> {
    if req.is_empty() {
        return None;
    }
    let (skel, pattern, missing) = best_available(req)?;
    let mut out = with_fraction(adjust(pattern, skel, req), req);
    for k in missing {
        if k == 'S' && pattern.contains('s') {
            continue;
        }
        if let Some(f) = kind_of(req, k) {
            out = append_item(out, f);
        }
    }
    Some(out)
}

pub fn pattern_for_template(template: &str) -> Option<String> {
    let req = skeleton_fields(template);
    if req.is_empty() {
        return None;
    }
    if let Some((skel, pattern, missing)) = best_available(&req) {
        if missing.iter().all(|k| *k == 'S' && pattern.contains('s')) {
            return Some(with_fraction(adjust(pattern, skel, &req), &req));
        }
    }
    let is_time = |f: &Field| matches!(field_kind(f.letter), Some('h' | 'm' | 's' | 'S' | 'z'));
    let date: Vec<Field> = req.iter().copied().filter(|f| !is_time(f)).collect();
    let time: Vec<Field> = req.iter().copied().filter(is_time).collect();
    match (best_for(&date), best_for(&time)) {
        (Some(d), Some(t)) => Some(DATE_TIME_GLUE.replace("{1}", &d).replace("{0}", &t)),
        (Some(d), None) => Some(d),
        (None, Some(t)) => Some(t),
        (None, None) => None,
    }
}

fn date_format_from_template(m: &mut Machine) {
    let (_cls, _sel, template, _options, _locale): (Class, Sel, Id, u32, Id) = m.args();
    if template == NIL {
        m.ret_u32(NIL);
        return;
    }
    let t = to_rust(m, template);
    let r = match pattern_for_template(&t) {
        Some(p) => new_autoreleased(m, &p),
        None => NIL,
    };
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSDateFormatter",
        superclass: Some("NSFormatter"),
        class_methods: &[("localizedStringFromDate:dateStyle:timeStyle:", localized_string), ("dateFormatFromTemplate:options:locale:", date_format_from_template)],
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
            ("doesRelativeDateFormatting", get_relative),
            ("setDoesRelativeDateFormatting:", set_relative),
            ("dealloc", dealloc),
        ],
    },
];

fn cf_create(m: &mut Machine) {
    let (_alloc, locale, ds, ts): (GuestPtr, Id, u32, u32) = m.args();
    let cls = objc::class_named(m, "NSDateFormatter");
    let f = msg(m, cls, "alloc", &[]);
    let f = msg(m, f, "init", &[]);
    let locale = objc::retain(m, locale);
    let d = data(m, f);
    d.date_style = ds;
    d.time_style = ts;
    d.locale = locale;
    m.ret_u32(f);
}

fn cf_set_format(m: &mut Machine) {
    let (f, s): (Id, Id) = m.args();
    let v = if s == NIL { None } else { Some(to_rust(m, s)) };
    data(m, f).format = v;
}

fn cf_get_format(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let pattern = effective_format(m, f);
    let cached = data(m, f).cf_format;
    if cached != NIL && to_rust(m, cached) == pattern {
        m.ret_u32(cached);
        return;
    }
    let s = super::string::new_string(m, &pattern);
    data(m, f).cf_format = s;
    objc::release(m, cached);
    m.ret_u32(s);
}

fn cf_locale(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let l = data(m, f).locale;
    let r = if l == NIL {
        let cls = objc::class_named(m, "NSLocale");
        msg(m, cls, "systemLocale", &[])
    } else {
        l
    };
    m.ret_u32(r);
}

fn cf_date_style(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = data(m, f).date_style;
    m.ret_u32(r);
}

fn cf_time_style(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = data(m, f).time_style;
    m.ret_u32(r);
}

fn cf_format_time(m: &mut Machine, f: Id, t: f64) -> Id {
    let pattern = effective_format(m, f);
    let zone = zone_of(m, f);
    let (a, p) = symbols(m, f);
    let s = format_date(t, &zone, &pattern, &a, &p);
    super::string::new_string(m, &s)
}

fn cf_string_with_date(m: &mut Machine) {
    let (_alloc, f, date): (GuestPtr, Id, Id) = m.args();
    if f == NIL || date == NIL {
        m.crash("CFDateFormatterCreateStringWithDate called with NULL");
    }
    let t = super::date::interval_of(m, date);
    let r = cf_format_time(m, f, t);
    m.ret_u32(r);
}

fn cf_string_with_time(m: &mut Machine) {
    let (_alloc, f, t): (GuestPtr, Id, f64) = m.args();
    if f == NIL {
        m.crash("CFDateFormatterCreateStringWithAbsoluteTime called with NULL");
    }
    let r = cf_format_time(m, f, t);
    m.ret_u32(r);
}

fn cf_parse(m: &mut Machine, f: Id, text: Id, rangep: GuestPtr) -> Option<f64> {
    let full = to_rust(m, text);
    let units: Vec<u16> = full.encode_utf16().collect();
    let (loc, len) = if rangep != 0 { (m.mem().read_u32(rangep) as usize, m.mem().read_u32(rangep + 4) as usize) } else { (0, units.len()) };
    let end = (loc + len).min(units.len());
    let start = loc.min(end);
    let sub = String::from_utf16_lossy(&units[start..end]);
    let pattern = effective_format(m, f);
    let zone = zone_of(m, f);
    let (a, p) = symbols(m, f);
    let t = parse_date(&sub, &zone, &pattern, &a, &p)?;
    if rangep != 0 {
        m.mem_mut().write_u32(rangep + 4, (end - start) as u32);
    }
    Some(t)
}

fn cf_date_from_string(m: &mut Machine) {
    let (_alloc, f, text, rangep): (GuestPtr, Id, Id, GuestPtr) = m.args();
    if f == NIL || text == NIL {
        m.crash("CFDateFormatterCreateDateFromString called with NULL");
    }
    let r = match cf_parse(m, f, text, rangep) {
        Some(t) => super::date::new_date(m, t),
        None => NIL,
    };
    m.ret_u32(r);
}

fn cf_time_from_string(m: &mut Machine) {
    let (f, text, rangep, out): (Id, Id, GuestPtr, GuestPtr) = m.args();
    if f == NIL || text == NIL {
        m.crash("CFDateFormatterGetAbsoluteTimeFromString called with NULL");
    }
    match cf_parse(m, f, text, rangep) {
        Some(t) => {
            if out != 0 {
                m.mem_mut().write_bytes(out, &t.to_le_bytes());
            }
            m.ret_bool(true);
        }
        None => m.ret_bool(false),
    }
}

fn string_array(m: &mut Machine, items: &[String]) -> Id {
    let ids: Vec<Id> = items.iter().map(|s| super::string::new_string(m, s)).collect();
    let a = super::array::new_array(m, &ids);
    super::util::release_all(m, &ids);
    a
}

fn symbol_array(m: &mut Machine, names: &[&str], short: bool) -> Id {
    let v: Vec<String> = names.iter().map(|s| if short { s[..3].to_string() } else { s.to_string() }).collect();
    string_array(m, &v)
}

fn cf_copy_property(m: &mut Machine) {
    let (f, key): (Id, Id) = m.args();
    let k = to_rust(m, key);
    let r = match k.as_str() {
        "kCFDateFormatterTimeZoneKey" => {
            let z = data(m, f).zone;
            let z = if z == NIL { timezone::default_zone(m) } else { z };
            objc::retain(m, z)
        }
        "kCFDateFormatterIsLenientKey" => {
            let v = data(m, f).lenient;
            let b = crate::frameworks::cfnumber::bool_obj(m, v);
            objc::retain(m, b)
        }
        "kCFDateFormatterAMSymbolKey" => {
            let (a, _) = symbols(m, f);
            super::string::new_string(m, &a)
        }
        "kCFDateFormatterPMSymbolKey" => {
            let (_, p) = symbols(m, f);
            super::string::new_string(m, &p)
        }
        "kCFDateFormatterDefaultFormatKey" => {
            let d = data(m, f);
            let pattern = style_pattern(d.date_style, d.time_style);
            super::string::new_string(m, &pattern)
        }
        "kCFDateFormatterCalendarNameKey" => super::string::new_string(m, "gregorian"),
        "kCFDateFormatterCalendarKey" => {
            let c = data(m, f).calendar;
            let c = if c == NIL {
                let cls = objc::class_named(m, "NSCalendar");
                msg(m, cls, "currentCalendar", &[])
            } else {
                c
            };
            objc::retain(m, c)
        }
        "kCFDateFormatterMonthSymbolsKey" | "kCFDateFormatterStandaloneMonthSymbolsKey" => symbol_array(m, &MONTHS, false),
        "kCFDateFormatterShortMonthSymbolsKey" | "kCFDateFormatterShortStandaloneMonthSymbolsKey" => symbol_array(m, &MONTHS, true),
        "kCFDateFormatterWeekdaySymbolsKey" | "kCFDateFormatterStandaloneWeekdaySymbolsKey" => symbol_array(m, &DAYS, false),
        "kCFDateFormatterShortWeekdaySymbolsKey" | "kCFDateFormatterShortStandaloneWeekdaySymbolsKey" => symbol_array(m, &DAYS, true),
        _ => m.crash(&format!("CFDateFormatterCopyProperty({k}) not implemented")),
    };
    m.ret_u32(r);
}

fn replace_object(m: &mut Machine, slot: fn(&mut DateFormatterData) -> &mut Id, f: Id, value: Id) {
    let v = objc::retain(m, value);
    let old = std::mem::replace(slot(data(m, f)), v);
    objc::release(m, old);
}

fn cf_set_property(m: &mut Machine) {
    let (f, key, value): (Id, Id, Id) = m.args();
    let k = to_rust(m, key);
    match k.as_str() {
        "kCFDateFormatterTimeZoneKey" => replace_object(m, |d| &mut d.zone, f, value),
        "kCFDateFormatterCalendarKey" => replace_object(m, |d| &mut d.calendar, f, value),
        "kCFDateFormatterIsLenientKey" => {
            let v = matches!(super::number::number_of(m, value), Some(super::number::NumberData::Bool(true)));
            data(m, f).lenient = v;
        }
        "kCFDateFormatterAMSymbolKey" => {
            let s = to_rust(m, value);
            data(m, f).am = Some(s);
        }
        "kCFDateFormatterPMSymbolKey" => {
            let s = to_rust(m, value);
            data(m, f).pm = Some(s);
        }
        "kCFDateFormatterCalendarNameKey" => {
            let s = to_rust(m, value);
            if s != "gregorian" {
                m.crash(&format!("CFDateFormatterSetProperty: calendar {s} not implemented"));
            }
        }
        _ => m.crash(&format!("CFDateFormatterSetProperty({k}) not implemented")),
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFDateFormatterCreate", cf_create),
    ("_CFDateFormatterSetFormat", cf_set_format),
    ("_CFDateFormatterGetFormat", cf_get_format),
    ("_CFDateFormatterGetLocale", cf_locale),
    ("_CFDateFormatterGetDateStyle", cf_date_style),
    ("_CFDateFormatterGetTimeStyle", cf_time_style),
    ("_CFDateFormatterCreateStringWithDate", cf_string_with_date),
    ("_CFDateFormatterCreateStringWithAbsoluteTime", cf_string_with_time),
    ("_CFDateFormatterCreateDateFromString", cf_date_from_string),
    ("_CFDateFormatterGetAbsoluteTimeFromString", cf_time_from_string),
    ("_CFDateFormatterCopyProperty", cf_copy_property),
    ("_CFDateFormatterSetProperty", cf_set_property),
];

fn key_cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = super::string::get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! keys {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { key_cell(m, $v) })*
    };
}

keys! {
    k_time_zone => "kCFDateFormatterTimeZoneKey",
    k_is_lenient => "kCFDateFormatterIsLenientKey",
    k_am => "kCFDateFormatterAMSymbolKey",
    k_pm => "kCFDateFormatterPMSymbolKey",
    k_default_format => "kCFDateFormatterDefaultFormatKey",
    k_calendar => "kCFDateFormatterCalendarKey",
    k_calendar_name => "kCFDateFormatterCalendarNameKey",
    k_months => "kCFDateFormatterMonthSymbolsKey",
    k_short_months => "kCFDateFormatterShortMonthSymbolsKey",
    k_weekdays => "kCFDateFormatterWeekdaySymbolsKey",
    k_short_weekdays => "kCFDateFormatterShortWeekdaySymbolsKey",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFDateFormatterTimeZone", k_time_zone),
    ("_kCFDateFormatterIsLenient", k_is_lenient),
    ("_kCFDateFormatterAMSymbol", k_am),
    ("_kCFDateFormatterPMSymbol", k_pm),
    ("_kCFDateFormatterDefaultFormat", k_default_format),
    ("_kCFDateFormatterCalendar", k_calendar),
    ("_kCFDateFormatterCalendarName", k_calendar_name),
    ("_kCFDateFormatterMonthSymbols", k_months),
    ("_kCFDateFormatterShortMonthSymbols", k_short_months),
    ("_kCFDateFormatterWeekdaySymbols", k_weekdays),
    ("_kCFDateFormatterShortWeekdaySymbols", k_short_weekdays),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn templates_resolve_to_locale_patterns() {
        for (template, want) in [
            ("yMMMd", "MMM d, y"),
            ("yMMMMd", "MMMM d, y"),
            ("yyyyMMdd", "MM/dd/yyyy"),
            ("yMd", "M/d/y"),
            ("MMM", "LLL"),
            ("EEEEdMMMM", "EEEE, MMMM d"),
            ("jm", "h:mm a"),
            ("jjmmss", "h:mm:ss a"),
            ("Hm", "HH:mm"),
            ("yMMMdjmm", "MMM d, y, h:mm a"),
            ("hmsSSS", "h:mm:ss.SSS a"),
            ("Ehm", "E h:mm a"),
        ] {
            assert_eq!(super::pattern_for_template(template).as_deref(), Some(want), "{template}");
        }
        let mut b = Bench::new();
        let t = b.string("yMMMd");
        let r = b.class_msg("NSDateFormatter", "dateFormatFromTemplate:options:locale:", &[t, 0, 0]);
        assert_eq!(b.to_string(r).as_deref(), Some("MMM d, y"));
    }

    #[test]
    fn cf_date_formatter_round_trip() {
        let mut b = Bench::new();
        let f = b.call_u32("_CFDateFormatterCreate", &[0, 0, 0, 0]);
        let tzk = crate::dyld::resolve_symbol(&mut b.m, "_kCFDateFormatterTimeZone").expect("key");
        let tzk = b.read_u32(tzk);
        let gmt = b.string("GMT");
        let zone = b.class_msg("NSTimeZone", "timeZoneWithAbbreviation:", &[gmt]);
        b.call_u32("_CFDateFormatterSetProperty", &[f, tzk, zone]);
        let fmt = b.string("yyyy-MM-dd HH:mm:ss");
        b.call_u32("_CFDateFormatterSetFormat", &[f, fmt]);
        let got = b.call_u32("_CFDateFormatterGetFormat", &[f]);
        assert_eq!(b.to_string(got).as_deref(), Some("yyyy-MM-dd HH:mm:ss"));
        let t: f64 = 1_000_000_000.0;
        let bits = t.to_bits();
        let s = b.call_u32("_CFDateFormatterCreateStringWithAbsoluteTime", &[0, f, bits as u32, (bits >> 32) as u32]);
        assert_eq!(b.to_string(s).as_deref(), Some("2032-09-09 01:46:40"));
        let date = b.class_msg("NSDate", "dateWithTimeIntervalSinceReferenceDate:", &[bits as u32, (bits >> 32) as u32]);
        let s2 = b.call_u32("_CFDateFormatterCreateStringWithDate", &[0, f, date]);
        assert_eq!(b.to_string(s2).as_deref(), Some("2032-09-09 01:46:40"));
        let range = b.alloc(8);
        b.write(range, &[0u32.to_le_bytes(), 19u32.to_le_bytes()].concat());
        let out = b.alloc(8);
        let ok = b.call_u32("_CFDateFormatterGetAbsoluteTimeFromString", &[f, s, range, out]) & 0xff;
        assert_eq!(ok, 1);
        let back = f64::from_le_bytes(b.read(out, 8).try_into().expect("f64"));
        assert_eq!(back, t);
        assert_ne!(b.call_u32("_CFDateFormatterCreateDateFromString", &[0, f, s, 0]), 0);
        let bad = b.string("nope");
        assert_eq!(b.call_u32("_CFDateFormatterCreateDateFromString", &[0, f, bad, 0]), 0);
        assert_eq!(b.call_u32("_CFDateFormatterCopyProperty", &[f, tzk]), zone);
    }
}

fn formatter_parse(m: &mut Machine, this: Id, text: Id) -> Id {
    if text == NIL {
        return NIL;
    }
    if objc::is_kind_of(m, this, "NSDateFormatter") {
        msg(m, this, "dateFromString:", &[text])
    } else if objc::is_kind_of(m, this, "NSNumberFormatter") {
        msg(m, this, "numberFromString:", &[text])
    } else {
        let name = { let c = objc::isa(m, this); m.objc.class_name(c).to_string() };
        m.crash(&format!("-[{name} getObjectValue:forString:...] is not implemented for this formatter class yet"))
    }
}

fn formatter_get_object_range(m: &mut Machine) {
    let (this, _sel, out, text, _range, err): (Id, Sel, GuestPtr, Id, GuestPtr, GuestPtr) = m.args();
    let v = formatter_parse(m, this, text);
    if v != NIL {
        if out != 0 {
            m.mem_mut().write_u32(out, v);
        }
        m.ret_bool(true);
    } else {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 2048, "The value is invalid.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
    }
}

fn formatter_get_object_desc(m: &mut Machine) {
    let (this, _sel, out, text, desc): (Id, Sel, GuestPtr, Id, GuestPtr) = m.args();
    let v = formatter_parse(m, this, text);
    if v != NIL {
        if out != 0 {
            m.mem_mut().write_u32(out, v);
        }
        m.ret_bool(true);
    } else {
        if desc != 0 {
            let d = new_autoreleased(m, "Invalid value");
            m.mem_mut().write_u32(desc, d);
        }
        m.ret_bool(false);
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSFormatter",
        class_methods: &[],
        instance_methods: &[("getObjectValue:forString:range:error:", formatter_get_object_range), ("getObjectValue:forString:errorDescription:", formatter_get_object_desc)],
    },
];

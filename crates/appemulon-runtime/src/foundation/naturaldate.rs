use crate::objc::{autorelease, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const WEEKDAYS: [(&str, Weekday); 7] = [("mon", Weekday::Mon), ("tue", Weekday::Tue), ("wed", Weekday::Wed), ("thu", Weekday::Thu), ("fri", Weekday::Fri), ("sat", Weekday::Sat), ("sun", Weekday::Sun)];
const FILLERS: [&str; 6] = ["at", "on", "of", "the", "in", "this"];

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Next,
    Last,
}

#[derive(Default)]
struct Fields {
    year: Option<i32>,
    month: Option<u32>,
    day: Option<u32>,
    time: Option<(u32, u32, u32)>,
    now: bool,
    meridiem: Option<bool>,
    offset: Option<i32>,
    shift_days: i64,
    shift_months: i32,
    weekday: Option<(Weekday, Option<Direction>)>,
    recognized: bool,
}

fn word_index<T: Copy>(word: &str, table: &[(&str, T)]) -> Option<T> {
    if word.len() < 3 || !word.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    table.iter().find(|(name, _)| word.starts_with(name)).map(|(_, v)| *v)
}

fn month_of(word: &str) -> Option<u32> {
    let table: Vec<(&str, u32)> = MONTHS.iter().enumerate().map(|(i, n)| (*n, i as u32 + 1)).collect();
    word_index(word, &table)
}

fn number(s: &str) -> Option<u32> {
    (!s.is_empty() && s.len() <= 9 && s.chars().all(|c| c.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

fn full_year(y: u32, digits: usize) -> i32 {
    match (digits, y) {
        (1 | 2, y) if y < 70 => 2000 + y as i32,
        (1 | 2, y) => 1900 + y as i32,
        (_, y) => y as i32,
    }
}

fn parse_time(s: &str) -> Option<((u32, u32, u32), Option<bool>)> {
    let (body, meridiem) = split_meridiem(s);
    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut v = [0u32; 3];
    for (i, p) in parts.iter().enumerate() {
        let p = if i == 2 { p.split('.').next().unwrap_or("") } else { p };
        v[i] = number(p)?;
    }
    (v[0] < 24 && v[1] < 60 && v[2] < 61).then_some(((v[0], v[1], v[2]), meridiem))
}

fn split_meridiem(s: &str) -> (&str, Option<bool>) {
    for (suffix, pm) in [("a.m.", false), ("p.m.", true), ("am", false), ("pm", true)] {
        if let Some(body) = s.strip_suffix(suffix) {
            return (body, Some(pm));
        }
    }
    (s, None)
}

fn parse_offset(s: &str) -> Option<i32> {
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    let digits: String = rest.chars().filter(|c| *c != ':').collect();
    let (h, m) = match digits.len() {
        1 | 2 => (number(&digits)?, 0),
        4 => (number(&digits[..2])?, number(&digits[2..])?),
        _ => return None,
    };
    (h <= 14 && m < 60).then_some(sign * (h as i32 * 3600 + m as i32 * 60))
}

impl Fields {
    fn take(&mut self, token: &str, pending: &mut Option<Direction>) -> bool {
        match token {
            "now" => {
                self.now = true;
                return true;
            }
            "today" => return true,
            "tomorrow" => {
                self.shift_days += 1;
                return true;
            }
            "yesterday" => {
                self.shift_days -= 1;
                return true;
            }
            "noon" | "midday" => {
                self.time = Some((12, 0, 0));
                return true;
            }
            "midnight" => {
                self.time = Some((0, 0, 0));
                return true;
            }
            "next" => {
                *pending = Some(Direction::Next);
                return true;
            }
            "last" | "previous" => {
                *pending = Some(Direction::Last);
                return true;
            }
            "am" | "a.m." => {
                self.meridiem = Some(false);
                return true;
            }
            "pm" | "p.m." => {
                self.meridiem = Some(true);
                return true;
            }
            "gmt" | "utc" | "ut" | "z" => {
                self.offset = Some(0);
                return true;
            }
            _ => {}
        }
        if let Some(dir) = *pending {
            let sign = if dir == Direction::Next { 1 } else { -1 };
            let unit = match token.trim_end_matches('s') {
                "day" => Some((1, 0)),
                "week" => Some((7, 0)),
                "month" => Some((0, 1)),
                "year" => Some((0, 12)),
                _ => None,
            };
            if let Some((days, months)) = unit {
                *pending = None;
                self.shift_days += sign * days;
                self.shift_months += sign as i32 * months;
                return true;
            }
        }
        if let Some(w) = word_index(token, &WEEKDAYS) {
            self.weekday = Some((w, pending.take()));
            return true;
        }
        if let Some(mo) = month_of(token) {
            self.month = Some(mo);
            return true;
        }
        if let Some(rest) = token.strip_prefix("gmt").or_else(|| token.strip_prefix("utc")) {
            if let Some(o) = parse_offset(rest) {
                self.offset = Some(o);
                return true;
            }
        }
        if let Some(o) = parse_offset(token) {
            self.offset = Some(o);
            return true;
        }
        if let Some((date, time)) = token.split_once('t').filter(|(d, _)| d.contains('-')) {
            let utc = time.ends_with('z');
            let ok = self.take(date, pending) && self.take(time.trim_end_matches('z'), pending);
            if ok && utc {
                self.offset = Some(0);
            }
            return ok;
        }
        if token.contains(':') || (token.ends_with('m') && token.starts_with(|c: char| c.is_ascii_digit())) {
            let Some((t, meridiem)) = parse_time(token) else { return false };
            self.time = Some(t);
            if meridiem.is_some() {
                self.meridiem = meridiem;
            }
            return true;
        }
        for sep in ['/', '-', '.'] {
            let parts: Vec<&str> = token.split(sep).collect();
            if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|p| number(p).is_none()) {
                continue;
            }
            let n: Vec<u32> = parts.iter().filter_map(|p| number(p)).collect();
            if parts[0].len() == 4 {
                self.year = Some(n[0] as i32);
                self.month = Some(n[1]);
                self.day = n.get(2).copied();
            } else if sep == '.' {
                self.day = Some(n[0]);
                self.month = Some(n[1]);
                self.year = parts.get(2).map(|p| full_year(n[2], p.len()));
            } else {
                self.month = Some(n[0]);
                self.day = Some(n[1]);
                self.year = parts.get(2).map(|p| full_year(n[2], p.len()));
            }
            return true;
        }
        let trimmed = ["st", "nd", "rd", "th"].iter().find_map(|s| token.strip_suffix(s)).unwrap_or(token);
        if let Some(v) = number(trimmed) {
            if trimmed.len() >= 3 || v > 31 {
                self.year = Some(full_year(v, trimmed.len()));
            } else if self.day.is_none() {
                self.day = Some(v);
            } else if self.year.is_none() {
                self.year = Some(full_year(v, trimmed.len()));
            } else {
                return false;
            }
            return true;
        }
        FILLERS.contains(&token)
    }
}

fn shift_months(d: NaiveDate, months: i32) -> NaiveDate {
    if months == 0 {
        return d;
    }
    let total = d.year() * 12 + d.month0() as i32 + months;
    let (y, mo) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    (0..4).find_map(|k| NaiveDate::from_ymd_opt(y, mo, d.day().saturating_sub(k).max(1))).unwrap_or(d)
}

pub fn parse(text: &str, now: NaiveDateTime) -> Option<(NaiveDateTime, Option<i32>)> {
    let lower = text.to_ascii_lowercase();
    let mut f = Fields::default();
    let mut pending = None;
    for raw in lower.split(|c: char| c.is_whitespace() || c == ',') {
        let token = raw.trim_matches(|c: char| c == '(' || c == ')' || c == ';');
        let token = token.strip_suffix('.').filter(|t| !t.ends_with("a.m") && !t.ends_with("p.m")).unwrap_or(token);
        if token.is_empty() {
            continue;
        }
        if f.take(token, &mut pending) {
            f.recognized = true;
        }
    }
    if !f.recognized {
        return None;
    }
    let today = now.date();
    let year = f.year.unwrap_or(today.year());
    let month = f.month.unwrap_or(if f.year.is_some() && f.day.is_none() { 1 } else { today.month() });
    let day = f.day.unwrap_or(if f.month.is_some() || f.year.is_some() { 1 } else { today.day() });
    let mut date = NaiveDate::from_ymd_opt(year, month, day)?;
    if let Some((w, dir)) = f.weekday.filter(|_| f.day.is_none()) {
        let ahead = (w.num_days_from_monday() as i64 - date.weekday().num_days_from_monday() as i64).rem_euclid(7);
        date += Duration::days(match dir {
            Some(Direction::Next) => if ahead == 0 { 7 } else { ahead },
            Some(Direction::Last) => if ahead == 0 { -7 } else { ahead - 7 },
            None => ahead,
        });
    }
    date = shift_months(date, f.shift_months) + Duration::days(f.shift_days);
    let time = match f.time {
        None if f.now => now.time(),
        Some((h, mi, s)) => {
            let h = match f.meridiem {
                Some(true) if h < 12 => h + 12,
                Some(false) if h == 12 => 0,
                _ => h,
            };
            NaiveTime::from_hms_opt(h, mi, s.min(59))?
        }
        None => match f.meridiem {
            Some(pm) => NaiveTime::from_hms_opt(if pm { 12 } else { 0 }, 0, 0)?,
            None => NaiveTime::from_hms_opt(12, 0, 0)?,
        },
    };
    Some((date.and_time(time), f.offset))
}

fn local_now(m: &mut Machine) -> (NaiveDateTime, super::timezone::TimeZoneData) {
    let zone = super::timezone::default_zone(m);
    let zone = super::timezone::data_of(m, zone);
    let now = super::date::now_reference();
    let local = now + zone.offset_at(now) as f64 + super::date::REFERENCE_EPOCH;
    let dt = chrono::DateTime::from_timestamp(local.floor() as i64, ((local.fract()) * 1e9) as u32).map(|d| d.naive_utc()).unwrap_or_default();
    (dt.with_nanosecond(0).unwrap_or(dt), zone)
}

fn date_with_natural_language_string(m: &mut Machine) {
    let (_cls, _sel, text): (Class, Sel, Id) = m.args();
    if text == NIL {
        m.ret_u32(NIL);
        return;
    }
    let s = super::string::to_rust(m, text);
    let (now, zone) = local_now(m);
    let Some((when, offset)) = parse(&s, now) else {
        m.ret_u32(NIL);
        return;
    };
    let wall = when.and_utc().timestamp() as f64 - super::date::REFERENCE_EPOCH;
    let offset = offset.unwrap_or_else(|| {
        let guess = zone.offset_at(wall);
        zone.offset_at(wall - guess as f64)
    });
    let d = super::date::new_date(m, wall - offset as f64);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "NSDate",
    class_methods: &[("dateWithNaturalLanguageString:", date_with_natural_language_string)],
    instance_methods: &[],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d).and_then(|x| x.and_hms_opt(h, mi, s)).expect("valid date")
    }

    #[test]
    fn parses_written_numeric_and_relative_dates() {
        let now = at(2012, 3, 14, 9, 30, 0);
        assert_eq!(parse("Wed Aug 27 13:08:45 +0000 2008", now), Some((at(2008, 8, 27, 13, 8, 45), Some(0))));
        assert_eq!(parse("2012-12-25 10:00", now), Some((at(2012, 12, 25, 10, 0, 0), None)));
        assert_eq!(parse("2011-07-04T18:30:00Z", now), Some((at(2011, 7, 4, 18, 30, 0), Some(0))));
        assert_eq!(parse("12/25/2012", now), Some((at(2012, 12, 25, 12, 0, 0), None)));
        assert_eq!(parse("March 3rd, 2010 at 3pm", now), Some((at(2010, 3, 3, 15, 0, 0), None)));
        assert_eq!(parse("tomorrow", now), Some((at(2012, 3, 15, 12, 0, 0), None)));
        assert_eq!(parse("yesterday at midnight", now), Some((at(2012, 3, 13, 0, 0, 0), None)));
        assert_eq!(parse("next friday", now), Some((at(2012, 3, 16, 12, 0, 0), None)));
        assert_eq!(parse("last wednesday", now), Some((at(2012, 3, 7, 12, 0, 0), None)));
        assert_eq!(parse("next month", now), Some((at(2012, 4, 14, 12, 0, 0), None)));
        assert_eq!(parse("now", now), Some((now, None)));
        assert_eq!(parse("5 May 2001 11:45 pm GMT-0500", now), Some((at(2001, 5, 5, 23, 45, 0), Some(-5 * 3600))));
        assert_eq!(parse("gibberish words", now), None);
    }

    #[test]
    fn natural_language_dates_are_converted_from_their_zone() {
        let mut b = Bench::new();
        let text = b.string("Wed Aug 27 13:08:45 +0000 2008");
        let d = b.class_msg("NSDate", "dateWithNaturalLanguageString:", &[text]);
        assert_ne!(d, NIL);
        let t = super::super::date::interval_of(&mut b.m, d);
        assert_eq!(t + super::super::date::REFERENCE_EPOCH, 1_219_842_525.0);
        let junk = b.string("???");
        assert_eq!(b.class_msg("NSDate", "dateWithNaturalLanguageString:", &[junk]), NIL);
    }
}

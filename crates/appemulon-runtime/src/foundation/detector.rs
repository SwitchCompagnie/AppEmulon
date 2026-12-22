use crate::libc::time::{civil_from_days, days_from_civil};
use crate::objc::{self, alloc_object, autorelease, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub const KIND_DATE: u32 = 1 << 3;
pub const KIND_ADDRESS: u32 = 1 << 4;
pub const KIND_LINK: u32 = 1 << 5;
pub const KIND_PHONE: u32 = 1 << 11;
const KIND_TRANSIT: u32 = 1 << 12;
const DETECTABLE: u32 = KIND_DATE | KIND_ADDRESS | KIND_LINK | KIND_PHONE | KIND_TRANSIT;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DetectorData {
    pub types: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Detail {
    Link(String),
    Phone(String),
    Date(f64),
    Address(Vec<(&'static str, String)>),
}

impl Detail {
    pub fn kind(&self) -> u32 {
        match self {
            Detail::Link(_) => KIND_LINK,
            Detail::Phone(_) => KIND_PHONE,
            Detail::Date(_) => KIND_DATE,
            Detail::Address(_) => KIND_ADDRESS,
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Detail::Date(_) => 0,
            Detail::Address(_) => 1,
            Detail::Link(_) => 2,
            Detail::Phone(_) => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub detail: Detail,
}

pub fn scan(text: &str, types: u32, now: f64, offset: i32) -> Vec<Found> {
    let mut all = Vec::new();
    if types & KIND_LINK != 0 {
        all.extend(links(text));
    }
    if types & KIND_PHONE != 0 {
        all.extend(phones(text));
    }
    if types & (KIND_DATE | KIND_ADDRESS) != 0 {
        let toks = tokenize(text);
        if types & KIND_DATE != 0 {
            all.extend(dates(&toks, now, offset));
        }
        if types & KIND_ADDRESS != 0 {
            all.extend(addresses(text, &toks));
        }
    }
    all.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)).then(a.detail.rank().cmp(&b.detail.rank())));
    let mut out: Vec<Found> = Vec::new();
    for f in all {
        if out.last().is_none_or(|l| f.start >= l.end) {
            out.push(f);
        }
    }
    out
}

const LEAD: &[char] = &['(', '[', '{', '<', '"', '\'', '\u{201c}', '\u{2018}'];
const TRAIL: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'', '\u{201d}', '\u{2019}'];

const TLDS: &[&str] = &[
    "com", "net", "org", "edu", "gov", "mil", "int", "info", "biz", "name", "pro", "mobi", "io", "co", "me", "tv", "us", "uk", "ca", "de", "fr", "jp",
    "cn", "ru", "br", "au", "it", "es", "nl", "se", "no", "fi", "dk", "ch", "at", "be", "pl", "eu", "in", "kr", "mx", "ar", "tw", "hk", "sg", "nz",
    "ie", "pt", "gr", "cz", "hu", "il", "za", "tr", "ua", "app", "dev", "ly", "gl", "gg", "fm", "am", "ai", "to", "cc", "ws", "xyz", "travel", "jobs",
    "aero", "asia", "cat", "coop", "museum", "tel",
];

fn label_ok(l: &str) -> bool {
    !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn host_ok(host: &str, known_tld: bool) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || !labels.iter().all(|l| label_ok(l)) {
        return false;
    }
    let tld = labels[labels.len() - 1].to_ascii_lowercase();
    if !tld.chars().all(|c| c.is_ascii_alphabetic()) || tld.len() < 2 {
        return false;
    }
    !known_tld || TLDS.contains(&tld.as_str())
}

fn split_host(rest: &str) -> (&str, &str) {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let hp = &rest[..end];
    let host = match hp.rfind(':') {
        Some(i) if hp[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < hp.len() => &hp[..i],
        _ => hp,
    };
    (host, &rest[end..])
}

fn email_ok(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else { return false };
    !local.is_empty()
        && local.chars().all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c))
        && !local.starts_with('.')
        && host_ok(domain, false)
}

fn classify_link(core: &str) -> Option<String> {
    let lower = core.to_ascii_lowercase();
    if let Some(i) = core.find("://") {
        let scheme = &core[..i];
        let rest = &core[i + 3..];
        let scheme_ok = scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
        let (host, _) = split_host(rest);
        let host = host.rsplit('@').next().unwrap_or(host);
        if scheme_ok && !host.is_empty() && (host.contains('.') || host.eq_ignore_ascii_case("localhost") || scheme.eq_ignore_ascii_case("file")) {
            return Some(core.to_string());
        }
        return None;
    }
    if let Some(addr) = lower.strip_prefix("mailto:") {
        return email_ok(addr).then(|| core.to_string());
    }
    if core.contains('@') {
        return email_ok(core).then(|| format!("mailto:{core}"));
    }
    let (host, _) = split_host(core);
    let www = lower.starts_with("www.");
    if host_ok(host, !www) {
        return Some(format!("http://{core}"));
    }
    None
}

fn trim_token(tok: &str) -> (usize, usize) {
    let mut s = 0;
    let mut e = tok.len();
    loop {
        let t = &tok[s..e];
        if let Some(c) = t.chars().next().filter(|c| LEAD.contains(c)) {
            s += c.len_utf8();
            continue;
        }
        if let Some(c) = t.chars().next_back().filter(|c| TRAIL.contains(c)) {
            if c == ')' && t.matches('(').count() >= t.matches(')').count() {
                break;
            }
            e -= c.len_utf8();
            continue;
        }
        break;
    }
    (s, e.max(s))
}

pub fn links(text: &str) -> Vec<Found> {
    let mut out = Vec::new();
    let mut i = 0;
    for tok in text.split(char::is_whitespace) {
        let base = i;
        i += tok.len();
        if let Some(c) = text[i..].chars().next() {
            i += c.len_utf8();
        }
        let (s, e) = trim_token(tok);
        if s >= e {
            continue;
        }
        if let Some(url) = classify_link(&tok[s..e]) {
            out.push(Found { start: base + s, end: base + e, detail: Detail::Link(url) });
        }
    }
    out
}

fn date_shaped(groups: &[&str], seps: &[char]) -> bool {
    match (groups.len(), seps) {
        (3, ['-', '-']) => groups[0].len() == 4 && groups[1].len() <= 2 && groups[2].len() <= 2,
        (3, ['.', '.']) => groups[0].len() <= 2 && groups[1].len() <= 2 && groups[2].len() == 4,
        _ => false,
    }
}

pub fn phones(text: &str) -> Vec<Found> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let prev = if i > 0 { Some(chars[i - 1].1) } else { None };
        let next_digit = chars.get(i + 1).is_some_and(|x| x.1.is_ascii_digit());
        let starts = (c.is_ascii_digit() || ((c == '+' || c == '(') && next_digit)) && !prev.is_some_and(|p| p.is_alphanumeric() || "-./+".contains(p));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut last_digit_end = i;
        while j < chars.len() {
            let ch = chars[j].1;
            let p = if j > i { Some(chars[j - 1].1) } else { None };
            let ok = if ch.is_ascii_digit() {
                true
            } else if ch == '+' {
                j == i
            } else if ch == ' ' {
                p.is_some_and(|p| p.is_ascii_digit() || p == ')') && chars.get(j + 1).is_some_and(|n| n.1.is_ascii_digit() || n.1 == '(')
            } else if ch == '-' || ch == '.' || ch == '(' || ch == ')' {
                p.is_none_or(|p| !"-. ".contains(p) || ch == '(')
            } else {
                false
            };
            if !ok {
                break;
            }
            if ch.is_ascii_digit() || (ch == ')' && chars[i..j].iter().any(|x| x.1 == '(')) {
                last_digit_end = j + 1;
            }
            j += 1;
        }
        let span = &chars[i..last_digit_end];
        let s: String = span.iter().map(|x| x.1).collect();
        let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
        let after = chars.get(last_digit_end).map(|x| x.1);
        let opens = s.matches('(').count();
        let closes = s.matches(')').count();
        let groups: Vec<&str> = s.split(|c: char| !c.is_ascii_digit()).filter(|g| !g.is_empty()).collect();
        let seps: Vec<char> = s.chars().filter(|c| !c.is_ascii_digit() && *c != ' ').collect();
        let decimal = seps == ['.'];
        let valid = (7..=15).contains(&digits)
            && opens == closes
            && !after.is_some_and(|a| a.is_alphanumeric())
            && !date_shaped(&groups, &seps)
            && !decimal;
        if valid {
            let start = chars[i].0;
            let end = chars.get(last_digit_end).map(|x| x.0).unwrap_or(text.len());
            out.push(Found { start, end, detail: Detail::Phone(text[start..end].to_string()) });
        }
        i = j.max(i + 1);
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Num(u32, usize),
    Punct(char),
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    start: usize,
    end: usize,
    capital: bool,
}

fn tokenize(text: &str) -> Vec<Token> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end_of = |k: usize| chars.get(k).map(|x| x.0).unwrap_or(text.len());
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && chars[j].1.is_ascii_digit() {
                j += 1;
            }
            let digits: String = chars[i..j].iter().map(|x| x.1).collect();
            let v = digits.parse::<u32>().unwrap_or(u32::MAX);
            let mut k = j;
            while k < chars.len() && chars[k].1.is_alphabetic() {
                k += 1;
            }
            let suffix: String = chars[j..k].iter().map(|x| x.1.to_ascii_lowercase()).collect();
            let end = if matches!(suffix.as_str(), "st" | "nd" | "rd" | "th") { k } else { j };
            out.push(Token { tok: Tok::Num(v, digits.len()), start: chars[i].0, end: end_of(end), capital: false });
            i = end;
        } else if c.is_alphabetic() {
            let mut j = i;
            while j < chars.len() && (chars[j].1.is_alphabetic() || (chars[j].1 == '\'' && chars.get(j + 1).is_some_and(|n| n.1.is_alphabetic()))) {
                j += 1;
            }
            let w: String = chars[i..j].iter().map(|x| x.1).collect::<String>().to_lowercase();
            out.push(Token { tok: Tok::Word(w), start: chars[i].0, end: end_of(j), capital: c.is_uppercase() });
            i = j;
        } else {
            out.push(Token { tok: Tok::Punct(c), start: chars[i].0, end: end_of(i + 1), capital: false });
            i += 1;
        }
    }
    out
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const WEEKDAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

fn word(toks: &[Token], i: usize) -> Option<&str> {
    match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Word(w)) => Some(w.as_str()),
        _ => None,
    }
}

fn num(toks: &[Token], i: usize) -> Option<(u32, usize)> {
    match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Num(v, d)) => Some((*v, *d)),
        _ => None,
    }
}

fn punct(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.tok == Tok::Punct(c))
}

fn adjacent(toks: &[Token], i: usize) -> bool {
    i > 0 && toks.get(i).is_some_and(|t| t.start == toks[i - 1].end)
}

fn month_at(toks: &[Token], i: usize) -> Option<(usize, u32)> {
    let w = word(toks, i)?;
    if let Some(k) = MONTHS.iter().position(|m| *m == w) {
        return Some((i + 1, k as u32 + 1));
    }
    let abbr = w.len() >= 3 && toks[i].capital;
    let k = MONTHS.iter().position(|m| abbr && (m.starts_with(w) || (w == "sept" && *m == "september")))?;
    let next = if punct(toks, i + 1, '.') && adjacent(toks, i + 1) { i + 2 } else { i + 1 };
    Some((next, k as u32 + 1))
}

fn weekday_at(toks: &[Token], i: usize) -> Option<(usize, u32)> {
    let w = word(toks, i)?;
    if let Some(k) = WEEKDAYS.iter().position(|d| *d == w) {
        return Some((i + 1, k as u32));
    }
    let abbr = matches!(w, "sun" | "mon" | "tue" | "tues" | "wed" | "thu" | "thur" | "thurs" | "fri" | "sat") && toks[i].capital;
    let k = WEEKDAYS.iter().position(|d| abbr && d.starts_with(w))?;
    let next = if punct(toks, i + 1, '.') && adjacent(toks, i + 1) { i + 2 } else { i + 1 };
    Some((next, k as u32))
}

fn year_at(toks: &[Token], i: usize) -> Option<(usize, i64)> {
    let j = if punct(toks, i, ',') { i + 1 } else { i };
    match num(toks, j) {
        Some((y, 4)) if (1000..=9999).contains(&y) && toks[j].end - toks[j].start == 4 => Some((j + 1, y as i64)),
        _ => None,
    }
}

fn plain_day(toks: &[Token], i: usize) -> Option<u32> {
    match num(toks, i) {
        Some((d, n)) if n <= 2 && (1..=31).contains(&d) => Some(d),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Day {
    Absolute(Option<i64>, u32, u32),
    Relative(i64),
    Weekday(u32, i32),
}

fn absolute_day(toks: &[Token], i: usize) -> Option<(usize, Day)> {
    if let Some((j, mo)) = month_at(toks, i) {
        if let Some(d) = plain_day(toks, j) {
            if let Some((k, y)) = year_at(toks, j + 1) {
                return Some((k, Day::Absolute(Some(y), mo, d)));
            }
            return Some((j + 1, Day::Absolute(None, mo, d)));
        }
    }
    if let Some(d) = plain_day(toks, i) {
        let j = if word(toks, i + 1) == Some("of") { i + 2 } else { i + 1 };
        if let Some((k, mo)) = month_at(toks, j) {
            if let Some((l, y)) = year_at(toks, k) {
                return Some((l, Day::Absolute(Some(y), mo, d)));
            }
            return Some((k, Day::Absolute(None, mo, d)));
        }
    }
    if let (Some((y, 4)), true, Some((mo, _)), true, Some((d, _))) = (num(toks, i), punct(toks, i + 1, '-'), num(toks, i + 2), punct(toks, i + 3, '-'), num(toks, i + 4)) {
        if (1..=12).contains(&mo) && (1..=31).contains(&d) && (1..=4).all(|k| adjacent(toks, i + k)) {
            return Some((i + 5, Day::Absolute(Some(y as i64), mo, d)));
        }
    }
    if let (Some((mo, a)), true, Some((d, b)), true, Some((y, c))) = (num(toks, i), punct(toks, i + 1, '/'), num(toks, i + 2), punct(toks, i + 3, '/'), num(toks, i + 4)) {
        if a <= 2 && b <= 2 && (c == 2 || c == 4) && (1..=12).contains(&mo) && (1..=31).contains(&d) && (1..=4).all(|k| adjacent(toks, i + k)) {
            let y = if c == 2 { if y < 50 { 2000 + y } else { 1900 + y } } else { y } as i64;
            return Some((i + 5, Day::Absolute(Some(y), mo, d)));
        }
    }
    None
}

fn day_at(toks: &[Token], i: usize) -> Option<(usize, Day)> {
    match word(toks, i) {
        Some("today") => return Some((i + 1, Day::Relative(0))),
        Some("tomorrow") => return Some((i + 1, Day::Relative(1))),
        Some("yesterday") => return Some((i + 1, Day::Relative(-1))),
        _ => {}
    }
    let (modifier, j) = match word(toks, i) {
        Some("next") => (1, i + 1),
        Some("last") => (-1, i + 1),
        Some("this") => (0, i + 1),
        _ => (0, i),
    };
    if let Some((k, wd)) = weekday_at(toks, j) {
        if j == i {
            let l = if punct(toks, k, ',') { k + 1 } else { k };
            if let Some(abs) = absolute_day(toks, l) {
                return Some(abs);
            }
        }
        return Some((k, Day::Weekday(wd, modifier)));
    }
    if j != i {
        return None;
    }
    absolute_day(toks, i)
}

fn meridiem_at(toks: &[Token], i: usize) -> Option<(usize, bool)> {
    match word(toks, i) {
        Some("am") => Some((i + 1, false)),
        Some("pm") => Some((i + 1, true)),
        Some(w @ ("a" | "p")) if punct(toks, i + 1, '.') && word(toks, i + 2) == Some("m") => {
            let k = if punct(toks, i + 3, '.') { i + 4 } else { i + 3 };
            Some((k, w == "p"))
        }
        _ => None,
    }
}

fn time_at(toks: &[Token], i: usize, allow_at: bool) -> Option<(usize, (u32, u32, u32))> {
    if allow_at && matches!(word(toks, i), Some("at")) {
        return time_at(toks, i + 1, false);
    }
    match word(toks, i) {
        Some("noon") => return Some((i + 1, (12, 0, 0))),
        Some("midnight") => return Some((i + 1, (0, 0, 0))),
        _ => {}
    }
    let (h, hd) = num(toks, i)?;
    if hd > 2 || toks[i].end - toks[i].start != hd {
        return None;
    }
    let mut j = i + 1;
    let mut mi = 0;
    let mut s = 0;
    let mut colon = false;
    if punct(toks, j, ':') && adjacent(toks, j) {
        let (v, d) = num(toks, j + 1)?;
        if d != 2 || v > 59 || !adjacent(toks, j + 1) {
            return None;
        }
        mi = v;
        colon = true;
        j += 2;
        if punct(toks, j, ':') && adjacent(toks, j) {
            if let Some((v, 2)) = num(toks, j + 1) {
                if v <= 59 {
                    s = v;
                    j += 2;
                }
            }
        }
    }
    if let Some((k, pm)) = meridiem_at(toks, j) {
        if !(1..=12).contains(&h) {
            return None;
        }
        let h = (h % 12) + if pm { 12 } else { 0 };
        return Some((k, (h, mi, s)));
    }
    if colon && h <= 23 {
        return Some((j, (h, mi, s)));
    }
    None
}

fn resolve(day: Option<Day>, time: Option<(u32, u32, u32)>, now: f64, offset: i32) -> Option<f64> {
    let local_now = now + offset as f64;
    let today = (local_now / 86400.0).floor() as i64 + days_from_civil(2001, 1, 1);
    let (cy, _, _) = civil_from_days(today);
    let days = match day {
        None => today,
        Some(Day::Relative(d)) => today + d,
        Some(Day::Weekday(wd, modifier)) => {
            let cur = (today + 4).rem_euclid(7);
            let ahead = (wd as i64 - cur).rem_euclid(7);
            match modifier {
                1 => today + if ahead == 0 { 7 } else { ahead },
                -1 => today - if ahead == 0 { 7 } else { 7 - ahead },
                _ => today + ahead,
            }
        }
        Some(Day::Absolute(y, mo, d)) => {
            let y = y.unwrap_or(cy);
            let n = days_from_civil(y, mo as i64, d as i64);
            if civil_from_days(n) != (y, mo as i64, d as i64) {
                return None;
            }
            n
        }
    };
    let (h, mi, s) = time.unwrap_or((12, 0, 0));
    let local = (days - days_from_civil(2001, 1, 1)) as f64 * 86400.0 + (h * 3600 + mi * 60 + s) as f64;
    Some(local - offset as f64)
}

type DateMatch = (usize, Option<Day>, Option<(u32, u32, u32)>);

fn date_at(toks: &[Token], i: usize) -> Option<DateMatch> {
    if let Some((j, day)) = day_at(toks, i) {
        let k = if punct(toks, j, ',') { j + 1 } else { j };
        if let Some((l, t)) = time_at(toks, k, true) {
            return Some((l, Some(day), Some(t)));
        }
        return Some((j, Some(day), None));
    }
    let (j, t) = time_at(toks, i, false)?;
    let k = if punct(toks, j, ',') || word(toks, j) == Some("on") { j + 1 } else { j };
    if let Some((l, day)) = day_at(toks, k) {
        return Some((l, Some(day), Some(t)));
    }
    Some((j, None, Some(t)))
}

fn dates(toks: &[Token], now: f64, offset: i32) -> Vec<Found> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if let Some((j, day, time)) = date_at(toks, i) {
            if let Some(t) = resolve(day, time, now, offset) {
                out.push(Found { start: toks[i].start, end: toks[j - 1].end, detail: Detail::Date(t) });
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

const STREET_SUFFIXES: &[&str] = &[
    "street", "st", "avenue", "ave", "road", "rd", "boulevard", "blvd", "drive", "dr", "lane", "ln", "way", "court", "ct", "place", "pl", "terrace",
    "ter", "parkway", "pkwy", "highway", "hwy", "circle", "cir", "loop", "square", "sq", "plaza", "trail", "trl", "alley", "row", "crescent", "close",
];

const STATES: &[(&str, &str)] = &[
    ("AL", "alabama"), ("AK", "alaska"), ("AZ", "arizona"), ("AR", "arkansas"), ("CA", "california"), ("CO", "colorado"), ("CT", "connecticut"),
    ("DE", "delaware"), ("DC", "district of columbia"), ("FL", "florida"), ("GA", "georgia"), ("HI", "hawaii"), ("ID", "idaho"), ("IL", "illinois"),
    ("IN", "indiana"), ("IA", "iowa"), ("KS", "kansas"), ("KY", "kentucky"), ("LA", "louisiana"), ("ME", "maine"), ("MD", "maryland"),
    ("MA", "massachusetts"), ("MI", "michigan"), ("MN", "minnesota"), ("MS", "mississippi"), ("MO", "missouri"), ("MT", "montana"),
    ("NE", "nebraska"), ("NV", "nevada"), ("NH", "new hampshire"), ("NJ", "new jersey"), ("NM", "new mexico"), ("NY", "new york"),
    ("NC", "north carolina"), ("ND", "north dakota"), ("OH", "ohio"), ("OK", "oklahoma"), ("OR", "oregon"), ("PA", "pennsylvania"),
    ("RI", "rhode island"), ("SC", "south carolina"), ("SD", "south dakota"), ("TN", "tennessee"), ("TX", "texas"), ("UT", "utah"),
    ("VT", "vermont"), ("VA", "virginia"), ("WA", "washington"), ("WV", "west virginia"), ("WI", "wisconsin"), ("WY", "wyoming"),
];

fn state_at(text: &str, toks: &[Token], i: usize) -> Option<usize> {
    let t = toks.get(i)?;
    let raw = &text[t.start..t.end];
    if raw.len() == 2 && STATES.iter().any(|(a, _)| *a == raw) {
        return Some(i + 1);
    }
    for (_, full) in STATES {
        let parts: Vec<&str> = full.split(' ').collect();
        if parts.iter().enumerate().all(|(k, p)| word(toks, i + k) == Some(*p) && toks[i + k].capital) {
            return Some(i + parts.len());
        }
    }
    None
}

fn addresses(text: &str, toks: &[Token]) -> Vec<Found> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let Some((_, digits)) = num(toks, i) else {
            i += 1;
            continue;
        };
        if digits > 6 || (i > 0 && adjacent(toks, i)) || toks[i].end - toks[i].start != digits {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let mut suffix_end = None;
        while j < toks.len() && j <= i + 5 {
            let t = &toks[j];
            let is_name = (matches!(&t.tok, Tok::Word(_)) && t.capital) || (matches!(&t.tok, Tok::Num(_, _)) && t.end - t.start > digit_len(&t.tok));
            if !is_name {
                break;
            }
            if j > i + 1 && word(toks, j).is_some_and(|w| STREET_SUFFIXES.contains(&w)) {
                let e = if punct(toks, j + 1, '.') && adjacent(toks, j + 1) { j + 2 } else { j + 1 };
                suffix_end = Some(e);
                break;
            }
            j += 1;
        }
        let Some(street_end) = suffix_end else {
            i += 1;
            continue;
        };
        let street = text[toks[i].start..toks[street_end - 1].end].to_string();
        let mut comps = vec![("Street", street)];
        let mut end = street_end;
        if punct(toks, street_end, ',') {
            let mut k = street_end + 1;
            let city_start = k;
            while k < toks.len() && k < city_start + 3 && matches!(&toks[k].tok, Tok::Word(_)) && toks[k].capital {
                k += 1;
            }
            if k > city_start && punct(toks, k, ',') {
                if let Some(after_state) = state_at(text, toks, k + 1) {
                    comps.push(("City", text[toks[city_start].start..toks[k - 1].end].to_string()));
                    comps.push(("State", text[toks[k + 1].start..toks[after_state - 1].end].to_string()));
                    end = after_state;
                    if let Some((_, 5)) = num(toks, after_state) {
                        let mut z = after_state + 1;
                        if punct(toks, z, '-') && num(toks, z + 1).is_some_and(|(_, d)| d == 4) && adjacent(toks, z) && adjacent(toks, z + 1) {
                            z += 2;
                        }
                        comps.push(("ZIP", text[toks[after_state].start..toks[z - 1].end].to_string()));
                        end = z;
                    }
                }
            }
        }
        out.push(Found { start: toks[i].start, end: toks[end - 1].end, detail: Detail::Address(comps) });
        i = end;
    }
    out
}

fn digit_len(t: &Tok) -> usize {
    match t {
        Tok::Num(_, d) => *d,
        _ => 0,
    }
}

pub fn types_of(m: &Machine, o: Id) -> Option<u32> {
    m.objc.host::<DetectorData>(o).map(|d| d.types)
}

pub fn context(m: &mut Machine) -> (f64, i32) {
    let now = super::date::now_reference();
    let zone = super::timezone::data_of(m, NIL);
    (now, zone.offset_at(now))
}

pub fn payload(m: &mut Machine, d: &Detail) -> (Id, Id) {
    match d {
        Detail::Link(u) => {
            let url = super::url::new_url(m, u);
            (objc::retain(m, url), NIL)
        }
        Detail::Phone(p) => (super::string::new_string(m, p), NIL),
        Detail::Date(t) => {
            let date = super::date::new_date(m, *t);
            let tz = super::timezone::default_zone(m);
            (date, objc::retain(m, tz))
        }
        Detail::Address(comps) => {
            let pairs: Vec<(Id, Id)> = comps
                .iter()
                .map(|(k, v)| (super::string::get_or_constant(m, k), super::string::new_autoreleased(m, v)))
                .collect();
            (super::dictionary::new_dict(m, &pairs), NIL)
        }
    }
}

fn init_detector(m: &mut Machine, this: Id, types: u32, err: GuestPtr) -> Id {
    if types == 0 || types & !DETECTABLE != 0 {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 2048, &format!("The value \u{201c}{types}\u{201d} is invalid."));
            m.mem_mut().write_u32(err, e);
        }
        objc::release(m, this);
        return NIL;
    }
    m.objc.set_host(this, DetectorData { types });
    this
}

fn c_detector_with_types(m: &mut Machine) {
    let (cls, _sel, types, err): (Class, Sel, u64, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let r = init_detector(m, o, types as u32, err);
    let r = if r == NIL { NIL } else { autorelease(m, r) };
    m.ret_u32(r);
}

fn i_init_with_types(m: &mut Machine) {
    let (this, _sel, types, err): (Id, Sel, u64, GuestPtr) = m.args();
    let r = init_detector(m, this, types as u32, err);
    m.ret_u32(r);
}

fn i_checking_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = types_of(m, this).unwrap_or(0) as u64;
    m.ret_u64(t);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSDataDetector",
    superclass: Some("NSRegularExpression"),
    class_methods: &[("dataDetectorWithTypes:error:", c_detector_with_types)],
    instance_methods: &[("initWithTypes:error:", i_init_with_types), ("checkingTypes", i_checking_types)],
}];

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u32 = KIND_DATE | KIND_ADDRESS | KIND_LINK | KIND_PHONE;

    fn now_2014_03_05_wed() -> f64 {
        ((days_from_civil(2014, 3, 5) - days_from_civil(2001, 1, 1)) as f64) * 86400.0 + 9.0 * 3600.0
    }

    fn at(y: i64, mo: i64, d: i64, h: u32, mi: u32) -> f64 {
        ((days_from_civil(y, mo, d) - days_from_civil(2001, 1, 1)) as f64) * 86400.0 + (h * 3600 + mi * 60) as f64
    }

    fn spans(text: &str, types: u32) -> Vec<(String, Detail)> {
        scan(text, types, now_2014_03_05_wed(), 0).into_iter().map(|f| (text[f.start..f.end].to_string(), f.detail)).collect()
    }

    #[test]
    fn detects_links_and_emails() {
        let r = spans("Visit http://example.com/a?b=1, www.apple.com or apple.com. Mail me@host.org (see example.txt)", KIND_LINK);
        assert_eq!(
            r,
            vec![
                ("http://example.com/a?b=1".to_string(), Detail::Link("http://example.com/a?b=1".into())),
                ("www.apple.com".to_string(), Detail::Link("http://www.apple.com".into())),
                ("apple.com".to_string(), Detail::Link("http://apple.com".into())),
                ("me@host.org".to_string(), Detail::Link("mailto:me@host.org".into())),
            ]
        );
        assert!(spans("e.g. version 1.2.3 and file.txt", KIND_LINK).is_empty());
        assert_eq!(spans("(https://a.io/x_(y))", KIND_LINK)[0].0, "https://a.io/x_(y)");
    }

    #[test]
    fn detects_phone_numbers() {
        let r = spans("Call (555) 123-4567 or +1 408 996 1010, not 3.14159 or 2014-03-05 or 42.", KIND_PHONE);
        let texts: Vec<&str> = r.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(texts, vec!["(555) 123-4567", "+1 408 996 1010"]);
        assert_eq!(spans("ext 555.123.4567", KIND_PHONE)[0].1, Detail::Phone("555.123.4567".into()));
        assert!(spans("order 123456 items", KIND_PHONE).is_empty());
    }

    #[test]
    fn detects_dates() {
        let r = spans("Meet tomorrow at 5pm, or on March 10, 2014 at 9:30 a.m. or 2014-04-01 or next Friday or 17:45 on Monday", KIND_DATE);
        let got: Vec<(&str, f64)> = r
            .iter()
            .map(|(s, d)| match d {
                Detail::Date(t) => (s.as_str(), *t),
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("tomorrow at 5pm", at(2014, 3, 6, 17, 0)),
                ("March 10, 2014 at 9:30 a.m.", at(2014, 3, 10, 9, 30)),
                ("2014-04-01", at(2014, 4, 1, 12, 0)),
                ("next Friday", at(2014, 3, 7, 12, 0)),
                ("17:45 on Monday", at(2014, 3, 10, 17, 45)),
            ]
        );
        assert!(spans("you may go at 5 to 3 apples, February 30", KIND_DATE).is_empty());
        assert_eq!(spans("Due 12/25/14.", KIND_DATE)[0].1, Detail::Date(at(2014, 12, 25, 12, 0)));
        assert_eq!(spans("Friday, 7th of March", KIND_DATE)[0], ("Friday, 7th of March".to_string(), Detail::Date(at(2014, 3, 7, 12, 0))));
    }

    #[test]
    fn resolves_against_time_zone() {
        let r = scan("today at 10:00", KIND_DATE, now_2014_03_05_wed(), 3600);
        assert_eq!(r[0].detail, Detail::Date(at(2014, 3, 5, 9, 0)));
    }

    #[test]
    fn detects_addresses() {
        let r = spans("Ship to 1 Infinite Loop, Cupertino, CA 95014 today", KIND_ADDRESS);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, "1 Infinite Loop, Cupertino, CA 95014");
        assert_eq!(
            r[0].1,
            Detail::Address(vec![("Street", "1 Infinite Loop".into()), ("City", "Cupertino".into()), ("State", "CA".into()), ("ZIP", "95014".into())])
        );
        assert_eq!(spans("at 350 5th Ave.", KIND_ADDRESS)[0].0, "350 5th Ave.");
        assert!(spans("I have 3 Big Dogs", KIND_ADDRESS).is_empty());
    }

    #[test]
    fn mixed_types_do_not_overlap() {
        let r = spans("On 2014-03-07 call 555-123-4567 or see apple.com", ALL);
        let kinds: Vec<u32> = r.iter().map(|x| x.1.kind()).collect();
        assert_eq!(kinds, vec![KIND_DATE, KIND_PHONE, KIND_LINK]);
    }
}

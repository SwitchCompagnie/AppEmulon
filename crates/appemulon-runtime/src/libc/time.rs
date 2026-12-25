use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::time::Duration;

mod zone;

pub fn unix_now() -> f64 {
    crate::clock::unix_now()
}

fn time_fn(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let t = unix_now() as i64 as u32;
    if out != 0 {
        m.mem_mut().write_u32(out, t);
    }
    m.ret_u32(t);
}

fn ftime(m: &mut Machine) {
    let (tb,): (GuestPtr,) = m.args();
    let now = Duration::from_secs_f64(unix_now().max(0.0));
    if tb != 0 {
        m.mem_mut().write_u32(tb, now.as_secs() as u32);
        m.mem_mut().write_u16(tb + 4, now.subsec_millis() as u16);
        let (west, daylight) = zone::kernel_zone(m);
        m.mem_mut().write_u16(tb + 6, west as u16);
        m.mem_mut().write_u16(tb + 8, daylight as u16);
    }
    m.ret_i32(0);
}

fn gettimeofday(m: &mut Machine) {
    let (tv, tz): (GuestPtr, GuestPtr) = m.args();
    let now = Duration::from_secs_f64(unix_now().max(0.0));
    if tv != 0 {
        m.mem_mut().write_u32(tv, now.as_secs() as u32);
        m.mem_mut().write_u32(tv + 4, now.subsec_micros());
    }
    if tz != 0 {
        let (west, daylight) = zone::kernel_zone(m);
        m.mem_mut().write_u32(tz, west as u32);
        m.mem_mut().write_u32(tz + 4, daylight as u32);
    }
    m.ret_i32(0);
}

fn clock(m: &mut Machine) {
    let t = (m.now_seconds() * 1_000_000.0) as u32;
    m.ret_u32(t);
}

pub fn days_from_civil(y: i64, mo: i64, d: i64) -> i64 {
    let y = if mo <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn days_from_date(y: i64, mo: i64, d: i64) -> i64 {
    days_from_civil(y + (mo - 1).div_euclid(12), (mo - 1).rem_euclid(12) + 1, 1) + d - 1
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    (if mo <= 2 { y + 1 } else { y }, mo, d)
}

fn fill_tm(m: &mut Machine, out: GuestPtr, unix: i64, zone: &zone::Moment) {
    let t = unix + zone.offset as i64;
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    let yday = days - days_from_civil(y, 1, 1);
    let wday = (days + 4).rem_euclid(7);
    let fields = [
        secs % 60,
        (secs / 60) % 60,
        secs / 3600,
        d,
        mo - 1,
        y - 1900,
        wday,
        yday,
        zone.daylight as i64,
        zone.offset as i64,
    ];
    for (i, v) in fields.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *v as i32 as u32);
    }
    let name = zone::name_ptr(m, &zone.name);
    m.mem_mut().write_u32(out + 40, name);
}

fn static_tm(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.static_tm == 0 {
        m.fw.libc.static_tm = m.alloc_static(44);
    }
    m.fw.libc.static_tm
}

fn fill_local(m: &mut Machine, out: GuestPtr, t: i64) {
    let z = zone::local(m, t);
    fill_tm(m, out, t, &z);
}

fn gmtime(m: &mut Machine) {
    let (tp,): (GuestPtr,) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    let out = static_tm(m);
    fill_tm(m, out, t, &zone::Moment::utc());
    m.ret_u32(out);
}

fn tzset(_m: &mut Machine) {}

fn gmtime_r(m: &mut Machine) {
    let (tp, out): (GuestPtr, GuestPtr) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    fill_tm(m, out, t, &zone::Moment::utc());
    m.ret_u32(out);
}

fn localtime(m: &mut Machine) {
    let (tp,): (GuestPtr,) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    let out = static_tm(m);
    fill_local(m, out, t);
    m.ret_u32(out);
}

fn localtime_r(m: &mut Machine) {
    let (tp, out): (GuestPtr, GuestPtr) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    fill_local(m, out, t);
    m.ret_u32(out);
}

fn wall_seconds(f: &[i32]) -> i64 {
    let v = |i: usize| f[i] as i64;
    days_from_date(v(5) + 1900, v(4) + 1, v(3)) * 86400 + v(2) * 3600 + v(1) * 60 + v(0)
}

fn read_tm(m: &Machine, tm: GuestPtr) -> [i32; 10] {
    std::array::from_fn(|i| m.mem().read_i32(tm + i as u32 * 4))
}

fn mktime(m: &mut Machine) {
    let (tm,): (GuestPtr,) = m.args();
    let f = read_tm(m, tm);
    let Some(t) = zone::unix_from_wall(m, wall_seconds(&f), f[8]).filter(|t| i32::try_from(*t).is_ok()) else {
        m.ret_i32(-1);
        return;
    };
    fill_local(m, tm, t);
    m.ret_i32(t as i32);
}

fn timegm(m: &mut Machine) {
    let (tm,): (GuestPtr,) = m.args();
    let t = wall_seconds(&read_tm(m, tm));
    if i32::try_from(t).is_err() {
        m.ret_i32(-1);
        return;
    }
    fill_tm(m, tm, t, &zone::Moment::utc());
    m.ret_i32(t as i32);
}

const DAY_NAMES: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const MONTH_NAMES: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

struct Strp<'a> {
    zone: &'a crate::foundation::timezone::TimeZoneData,
    s: &'a [u8],
    i: usize,
    tm: [i32; 10],
    pm: Option<bool>,
}

impl Strp<'_> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn num(&mut self, max_digits: usize, lo: i64, hi: i64) -> Option<i64> {
        self.skip_ws();
        let neg = self.s.get(self.i) == Some(&b'-') && lo < 0;
        if neg {
            self.i += 1;
        }
        let start = self.i;
        let mut v: i64 = 0;
        while self.i < self.s.len() && self.i - start < max_digits && self.s[self.i].is_ascii_digit() {
            v = v * 10 + (self.s[self.i] - b'0') as i64;
            self.i += 1;
        }
        if self.i == start {
            return None;
        }
        let v = if neg { -v } else { v };
        (lo..=hi).contains(&v).then_some(v)
    }

    fn name(&mut self, names: &[&str]) -> Option<usize> {
        self.skip_ws();
        let rest = &self.s[self.i..];
        for (k, full) in names.iter().enumerate() {
            for cand in [full.as_bytes(), &full.as_bytes()[..3]] {
                if rest.len() >= cand.len() && rest[..cand.len()].eq_ignore_ascii_case(cand) {
                    self.i += cand.len();
                    return Some(k);
                }
            }
        }
        None
    }

    fn run(&mut self, fmt: &[u8]) -> Result<bool, String> {
        let mut f = 0;
        while f < fmt.len() {
            let c = fmt[f];
            f += 1;
            if c.is_ascii_whitespace() {
                self.skip_ws();
                continue;
            }
            if c != b'%' {
                if self.s.get(self.i) != Some(&c) {
                    return Ok(false);
                }
                self.i += 1;
                continue;
            }
            let mut conv = *fmt.get(f).ok_or("strptime format ends with a lone %")?;
            f += 1;
            if conv == b'E' || conv == b'O' {
                conv = *fmt.get(f).ok_or("strptime format ends with a lone modifier")?;
                f += 1;
            }
            let ok = match conv {
                b'%' => {
                    let hit = self.s.get(self.i) == Some(&b'%');
                    self.i += hit as usize;
                    hit
                }
                b'n' | b't' => {
                    self.skip_ws();
                    true
                }
                b'D' | b'x' => self.run(b"%m/%d/%y")?,
                b'F' => self.run(b"%Y-%m-%d")?,
                b'R' => self.run(b"%H:%M")?,
                b'T' | b'X' => self.run(b"%H:%M:%S")?,
                b'r' => self.run(b"%I:%M:%S %p")?,
                b'c' => self.run(b"%a %b %e %H:%M:%S %Y")?,
                b'Y' => self.num(4, 0, 9999).map(|v| self.tm[5] = v as i32 - 1900).is_some(),
                b'y' => self.num(2, 0, 99).map(|v| self.tm[5] = if v < 69 { v + 100 } else { v } as i32).is_some(),
                b'C' => self.num(2, 0, 99).map(|v| self.tm[5] = (v * 100 - 1900) as i32 + self.tm[5].rem_euclid(100)).is_some(),
                b'm' => self.num(2, 1, 12).map(|v| self.tm[4] = v as i32 - 1).is_some(),
                b'd' | b'e' => self.num(2, 1, 31).map(|v| self.tm[3] = v as i32).is_some(),
                b'H' | b'k' => self.num(2, 0, 23).map(|v| self.tm[2] = v as i32).is_some(),
                b'I' | b'l' => self.num(2, 1, 12).map(|v| self.tm[2] = v as i32).is_some(),
                b'M' => self.num(2, 0, 59).map(|v| self.tm[1] = v as i32).is_some(),
                b'S' => self.num(2, 0, 61).map(|v| self.tm[0] = v as i32).is_some(),
                b'j' => self.num(3, 1, 366).map(|v| self.tm[7] = v as i32 - 1).is_some(),
                b'w' => self.num(1, 0, 6).map(|v| self.tm[6] = v as i32).is_some(),
                b'U' | b'W' => self.num(2, 0, 53).is_some(),
                b'a' | b'A' => self.name(&DAY_NAMES).map(|k| self.tm[6] = k as i32).is_some(),
                b'b' | b'B' | b'h' => self.name(&MONTH_NAMES).map(|k| self.tm[4] = k as i32).is_some(),
                b'p' => {
                    self.skip_ws();
                    let rest = &self.s[self.i..];
                    if rest.len() >= 2 && rest[..2].eq_ignore_ascii_case(b"am") {
                        self.pm = Some(false);
                    } else if rest.len() >= 2 && rest[..2].eq_ignore_ascii_case(b"pm") {
                        self.pm = Some(true);
                    } else {
                        return Ok(false);
                    }
                    self.i += 2;
                    true
                }
                b's' => match self.num(19, i64::MIN / 2, i64::MAX / 2) {
                    Some(t) => {
                        let at = zone::Moment::of(self.zone, t);
                        self.tm[8] = at.daylight as i32;
                        self.tm[9] = at.offset;
                        let t = t + at.offset as i64;
                        let days = t.div_euclid(86400);
                        let secs = t.rem_euclid(86400);
                        let (y, mo, d) = civil_from_days(days);
                        self.tm[0] = (secs % 60) as i32;
                        self.tm[1] = ((secs / 60) % 60) as i32;
                        self.tm[2] = (secs / 3600) as i32;
                        self.tm[3] = d as i32;
                        self.tm[4] = mo as i32 - 1;
                        self.tm[5] = y as i32 - 1900;
                        self.tm[6] = (days + 4).rem_euclid(7) as i32;
                        self.tm[7] = (days - days_from_civil(y, 1, 1)) as i32;
                        true
                    }
                    None => false,
                },
                b'Z' => {
                    self.skip_ws();
                    let start = self.i;
                    while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                        self.i += 1;
                    }
                    self.i > start
                }
                b'z' => {
                    self.skip_ws();
                    let sign = match self.s.get(self.i) {
                        Some(b'+') => 1,
                        Some(b'-') => -1,
                        _ => return Ok(false),
                    };
                    self.i += 1;
                    let start = self.i;
                    match self.num(4, 0, 9999) {
                        Some(v) if self.i - start == 4 => {
                            self.tm[9] = sign * ((v / 100) * 3600 + (v % 100) * 60) as i32;
                            true
                        }
                        _ => false,
                    }
                }
                other => return Err(format!("strptime conversion %{} is not implemented yet", other as char)),
            };
            if !ok {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn strptime(m: &mut Machine) {
    let (buf, format, tm): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let s = m.mem().cstr_bytes(buf).to_vec();
    let fmt = m.mem().cstr_bytes(format).to_vec();
    let mut fields = [0i32; 10];
    for (k, v) in fields.iter_mut().enumerate() {
        *v = m.mem().read_i32(tm + k as u32 * 4);
    }
    let zone = zone::current(m);
    let mut p = Strp { zone: &zone, s: &s, i: 0, tm: fields, pm: None };
    let ok = match p.run(&fmt) {
        Ok(ok) => ok,
        Err(e) => m.crash(&e),
    };
    if !ok {
        m.ret_u32(0);
        return;
    }
    match p.pm {
        Some(true) if p.tm[2] < 12 => p.tm[2] += 12,
        Some(false) if p.tm[2] == 12 => p.tm[2] = 0,
        _ => {}
    }
    let consumed = p.i as u32;
    for (k, v) in p.tm.iter().enumerate() {
        m.mem_mut().write_u32(tm + k as u32 * 4, *v as u32);
    }
    m.ret_u32(buf + consumed);
}

pub fn sleep_for(m: &mut Machine, d: Duration) {
    if super::pthread::cancel_requested(m) {
        super::pthread::act_on_cancel(m);
        return;
    }
    crate::foundation::runloop::wait_host(m, d);
}

fn nanosleep(m: &mut Machine) {
    let (req, rem): (GuestPtr, GuestPtr) = m.args();
    let secs = m.mem().read_u32(req) as u64;
    let nanos = m.mem().read_u32(req + 4) as u64;
    sleep_for(m, Duration::from_secs(secs) + Duration::from_nanos(nanos));
    if rem != 0 {
        m.mem_mut().write_u32(rem, 0);
        m.mem_mut().write_u32(rem + 4, 0);
    }
    m.ret_i32(0);
}

fn usleep(m: &mut Machine) {
    let (us,): (u32,) = m.args();
    sleep_for(m, Duration::from_micros(us as u64));
    m.ret_i32(0);
}

fn sleep(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    sleep_for(m, Duration::from_secs(s as u64));
    m.ret_u32(0);
}

fn mach_absolute_time(m: &mut Machine) {
    let ns = (m.now_seconds() * 1e9) as u64;
    m.ret_u64(ns);
}

fn mach_timebase_info(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    m.mem_mut().write_u32(out, 1);
    m.mem_mut().write_u32(out + 4, 1);
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_time", time_fn),
    ("_gettimeofday", gettimeofday),
    ("_times", times),
    ("_ftime", ftime),
    ("_clock", clock),
    ("_gmtime", gmtime),
    ("_gmtime_r", gmtime_r),
    ("_tzset", tzset),
    ("_localtime", localtime),
    ("_localtime_r", localtime_r),
    ("_mktime", mktime),
    ("_strptime", strptime),
    ("_strptime_l", strptime),
    ("_timegm", timegm),
    ("_nanosleep", nanosleep),
    ("_usleep", usleep),
    ("_sleep", sleep),
    ("_mach_absolute_time", mach_absolute_time),
    ("_mach_timebase_info", mach_timebase_info),
    ("_difftime", difftime),
    ("_strftime", strftime),
    ("_strftime_l", strftime),
    ("_asctime", asctime),
    ("_ctime", ctime),
];

fn times(m: &mut Machine) {
    let (buf,): (GuestPtr,) = m.args();
    let ticks = (m.now_seconds() * 100.0) as u32;
    if buf != 0 {
        let mem = m.mem_mut();
        mem.write_u32(buf, ticks);
        mem.write_u32(buf + 4, 0);
        mem.write_u32(buf + 8, 0);
        mem.write_u32(buf + 12, 0);
    }
    m.ret_u32(ticks);
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn difftime(m: &mut Machine) {
    let (a, b): (i32, i32) = m.args();
    m.ret_f64(a as f64 - b as f64);
}

struct Stamp<'a> {
    zone: &'a str,
    offset: i32,
    unix: i64,
}

fn strftime_into(f: &[i32; 10], fmt: &[u8], at: &Stamp) -> Vec<u8> {
    let (sec, min, hour, mday, mon, year, wday, yday) = (f[0], f[1], f[2], f[3], f[4], f[5] + 1900, f[6], f[7]);
    let wd = DAYS[wday.rem_euclid(7) as usize];
    let mn = MONTHS[mon.rem_euclid(12) as usize];
    let h12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    let mut out = String::new();
    let mut i = 0;
    while i < fmt.len() {
        let c = fmt[i];
        i += 1;
        if c != b'%' || i >= fmt.len() {
            out.push(c as char);
            continue;
        }
        let mut k = fmt[i];
        i += 1;
        if (k == b'E' || k == b'O') && i < fmt.len() {
            k = fmt[i];
            i += 1;
        }
        let piece = match k {
            b'a' => wd[..3].to_string(),
            b'A' => wd.to_string(),
            b'b' | b'h' => mn[..3].to_string(),
            b'B' => mn.to_string(),
            b'c' => format!("{} {} {:2} {:02}:{:02}:{:02} {}", &wd[..3], &mn[..3], mday, hour, min, sec, year),
            b'C' => format!("{:02}", year / 100),
            b'd' => format!("{mday:02}"),
            b'D' => format!("{:02}/{:02}/{:02}", mon + 1, mday, year % 100),
            b'e' => format!("{mday:2}"),
            b'F' => format!("{year}-{:02}-{mday:02}", mon + 1),
            b'H' => format!("{hour:02}"),
            b'I' => format!("{h12:02}"),
            b'j' => format!("{:03}", yday + 1),
            b'k' => format!("{hour:2}"),
            b'l' => format!("{h12:2}"),
            b'm' => format!("{:02}", mon + 1),
            b'M' => format!("{min:02}"),
            b'n' => "\n".to_string(),
            b'p' => (if hour < 12 { "AM" } else { "PM" }).to_string(),
            b'r' => format!("{h12:02}:{min:02}:{sec:02} {}", if hour < 12 { "AM" } else { "PM" }),
            b'R' => format!("{hour:02}:{min:02}"),
            b'S' => format!("{sec:02}"),
            b't' => "\t".to_string(),
            b'T' | b'X' => format!("{hour:02}:{min:02}:{sec:02}"),
            b'u' => format!("{}", if wday == 0 { 7 } else { wday }),
            b'w' => format!("{wday}"),
            b'x' => format!("{:02}/{:02}/{:02}", mon + 1, mday, year % 100),
            b'y' => format!("{:02}", year % 100),
            b'Y' => format!("{year}"),
            b'z' => {
                let a = at.offset.abs() / 60;
                format!("{}{:02}{:02}", if at.offset < 0 { '-' } else { '+' }, a / 60, a % 60)
            }
            b'Z' => at.zone.to_string(),
            b'U' => format!("{:02}", (yday + 7 - wday) / 7),
            b'W' => format!("{:02}", (yday + 7 - (wday + 6) % 7) / 7),
            b'G' => format!("{year}"),
            b'g' => format!("{:02}", year % 100),
            b'V' => {
                let wdm = (wday + 6) % 7;
                let w = (yday - wdm + 10) / 7;
                format!("{:02}", w.max(1))
            }
            b's' => at.unix.to_string(),
            b'%' => "%".to_string(),
            other => format!("%{}", other as char),
        };
        out.push_str(&piece);
    }
    out.into_bytes()
}

pub fn strftime_tm(m: &mut Machine, tm: GuestPtr, fmt: &[u8]) -> Vec<u8> {
    let f = read_tm(m, tm);
    let unix = zone::unix_from_wall(m, wall_seconds(&f), f[8]).unwrap_or(-1);
    let zp = m.mem().read_u32(tm + 40);
    let zone = if zp == 0 { zone::local(m, unix).name } else { m.mem().cstr(zp) };
    strftime_into(&f, fmt, &Stamp { zone: &zone, offset: f[9], unix })
}

fn strftime(m: &mut Machine) {
    let (buf, max, fmt, tm): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let fmt = m.mem().cstr_bytes(fmt).to_vec();
    let out = strftime_tm(m, tm, &fmt);
    if out.len() as u32 + 1 > max {
        m.ret_u32(0);
        return;
    }
    m.mem_mut().write_cstr(buf, &out);
    m.ret_u32(out.len() as u32);
}

fn asctime(m: &mut Machine) {
    let (tm,): (GuestPtr,) = m.args();
    let r = asctime_at(m, tm);
    m.ret_u32(r);
}

fn ctime(m: &mut Machine) {
    let (tp,): (GuestPtr,) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    let tm = static_tm(m);
    fill_local(m, tm, t);
    let r = asctime_at(m, tm);
    m.ret_u32(r);
}

fn asctime_at(m: &mut Machine, tm: GuestPtr) -> GuestPtr {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let f = |i: u32| m.mem().read_i32(tm + i * 4);
    let (sec, min, hour, mday, mon, year, wday) = (f(0), f(1), f(2), f(3), f(4), f(5), f(6));
    let s = format!(
        "{} {} {:2} {:02}:{:02}:{:02} {}\n",
        DAYS.get(wday as usize).copied().unwrap_or("???"),
        MONTHS.get(mon as usize).copied().unwrap_or("???"),
        mday,
        hour,
        min,
        sec,
        year + 1900
    );
    if m.fw.libc.asctime_buf == 0 {
        m.fw.libc.asctime_buf = m.alloc_static(64);
    }
    let buf = m.fw.libc.asctime_buf;
    let mut bytes = s.into_bytes();
    bytes.truncate(63);
    bytes.push(0);
    m.mem_mut().write_bytes(buf, &bytes);
    buf
}

#[cfg(test)]
mod tests {
    #[test]
    fn locale_variants_parse_and_format_in_the_c_locale() {
        let mut b = crate::testbench::Bench::new();
        let tm = b.alloc(44);
        b.m.mem_mut().fill(tm, 0, 44);
        let text = b.cstr("2013-07-04 09:05:30 rest");
        let fmt = b.cstr("%Y-%m-%d %H:%M:%S");
        assert_eq!(b.call_u32("_strptime_l", &[text, fmt, tm, 0]), text + 19);
        let fields: Vec<i32> = (0..6).map(|i| b.read_u32(tm + i * 4) as i32).collect();
        assert_eq!(fields, vec![30, 5, 9, 4, 6, 113]);
        let out = b.alloc(64);
        let pattern = b.cstr("%d/%m/%Y %H:%M");
        assert_eq!(b.call_u32("_strftime_l", &[out, 64, pattern, tm, 0]), 16);
        assert_eq!(b.read_cstr(out), "04/07/2013 09:05");
        assert_eq!(b.call_u32("_strftime_l", &[out, 8, pattern, tm, 0]), 0);
    }
}

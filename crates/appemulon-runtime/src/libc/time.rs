use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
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
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    if tb != 0 {
        m.mem_mut().write_u32(tb, now.as_secs() as u32);
        m.mem_mut().write_u16(tb + 4, now.subsec_millis() as u16);
        m.mem_mut().write_u16(tb + 6, 0);
        m.mem_mut().write_u16(tb + 8, 0);
    }
    m.ret_i32(0);
}

fn gettimeofday(m: &mut Machine) {
    let (tv, tz): (GuestPtr, GuestPtr) = m.args();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    if tv != 0 {
        m.mem_mut().write_u32(tv, now.as_secs() as u32);
        m.mem_mut().write_u32(tv + 4, now.subsec_micros());
    }
    if tz != 0 {
        m.mem_mut().write_u32(tz, 0);
        m.mem_mut().write_u32(tz + 4, 0);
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

pub fn fill_tm(m: &mut Machine, out: GuestPtr, t: i64) {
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
        0,
        0,
    ];
    for (i, v) in fields.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *v as i32 as u32);
    }
    let utc = m.alloc_static_cstr("UTC");
    m.mem_mut().write_u32(out + 40, utc);
}

fn gmtime(m: &mut Machine) {
    let (tp,): (GuestPtr,) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    if m.fw.libc.static_tm == 0 {
        m.fw.libc.static_tm = m.alloc_static(44);
    }
    let out = m.fw.libc.static_tm;
    fill_tm(m, out, t);
    m.ret_u32(out);
}

fn tzset(_m: &mut Machine) {}

fn gmtime_r(m: &mut Machine) {
    let (tp, out): (GuestPtr, GuestPtr) = m.args();
    let t = m.mem().read_i32(tp) as i64;
    fill_tm(m, out, t);
    m.ret_u32(out);
}

fn mktime(m: &mut Machine) {
    let (tm,): (GuestPtr,) = m.args();
    let f: Vec<i64> = (0..6).map(|i| m.mem().read_i32(tm + i * 4) as i64).collect();
    let days = days_from_civil(f[5] + 1900, f[4] + 1, f[3]);
    let t = days * 86400 + f[2] * 3600 + f[1] * 60 + f[0];
    fill_tm(m, tm, t);
    m.ret_i32(t as i32);
}

const DAY_NAMES: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const MONTH_NAMES: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

struct Strp<'a> {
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
    let mut p = Strp { s: &s, i: 0, tm: fields, pm: None };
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
    ("_localtime", gmtime),
    ("_localtime_r", gmtime_r),
    ("_mktime", mktime),
    ("_strptime", strptime),
    ("_timegm", mktime),
    ("_nanosleep", nanosleep),
    ("_usleep", usleep),
    ("_sleep", sleep),
    ("_mach_absolute_time", mach_absolute_time),
    ("_mach_timebase_info", mach_timebase_info),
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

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

fn fill_tm(m: &mut Machine, out: GuestPtr, t: i64) {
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
    ("_clock", clock),
    ("_gmtime", gmtime),
    ("_gmtime_r", gmtime_r),
    ("_localtime", gmtime),
    ("_localtime_r", gmtime_r),
    ("_mktime", mktime),
    ("_timegm", mktime),
    ("_nanosleep", nanosleep),
    ("_usleep", usleep),
    ("_sleep", sleep),
    ("_mach_absolute_time", mach_absolute_time),
    ("_mach_timebase_info", mach_timebase_info),
];

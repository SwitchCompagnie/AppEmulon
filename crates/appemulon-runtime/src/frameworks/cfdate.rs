use crate::frameworks::DataFn;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfbase::zero_block;

fn date_create(m: &mut Machine) {
    let (_alloc, t): (GuestPtr, f64) = m.args();
    let r = crate::foundation::date::new_date(m, t);
    m.ret_u32(r);
}

fn date_get_absolute_time(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    if d == NIL {
        m.crash("CFDateGetAbsoluteTime called with NULL");
    }
    let t = crate::foundation::date::interval_of(m, d);
    m.ret_f64(t);
}

fn date_compare(m: &mut Machine) {
    let (a, b, _ctx): (Id, Id, GuestPtr) = m.args();
    let x = crate::foundation::date::interval_of(m, a);
    let y = crate::foundation::date::interval_of(m, b);
    m.ret_i32(if x < y { -1 } else if x > y { 1 } else { 0 });
}

fn date_get_time_interval_since_date(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    let x = crate::foundation::date::interval_of(m, a);
    let y = crate::foundation::date::interval_of(m, b);
    m.ret_f64(x - y);
}

fn f64_cell(m: &mut Machine, v: f64) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &v.to_le_bytes());
    p
}

fn absolute_time_since_1970(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 978_307_200.0)
}

fn absolute_time_since_1904(m: &mut Machine) -> GuestPtr {
    f64_cell(m, 3_061_152_000.0)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFDateCreate", date_create),
    ("_CFDateGetAbsoluteTime", date_get_absolute_time),
    ("_CFDateCompare", date_compare),
    ("_CFDateGetTimeIntervalSinceDate", date_get_time_interval_since_date),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFAbsoluteTimeIntervalSince1970", absolute_time_since_1970),
    ("_kCFAbsoluteTimeIntervalSince1904", absolute_time_since_1904),
];

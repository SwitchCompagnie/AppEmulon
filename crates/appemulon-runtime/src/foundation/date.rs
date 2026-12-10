use crate::libc::time::{civil_from_days, unix_now};
use crate::objc::{self, alloc_object, autorelease, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use crate::objc::CategoryTemplate;
use super::util::description_with_locale;

pub const REFERENCE_EPOCH: f64 = 978_307_200.0;

pub fn now_reference() -> f64 {
    unix_now() - REFERENCE_EPOCH
}

pub fn new_date(m: &mut Machine, t: f64) -> Id {
    let cls = objc::class_named(m, "NSDate");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DateData(t));
    o
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct DateData(pub f64);

pub fn interval_of(m: &mut Machine, d: Id) -> f64 {
    if d == NIL {
        return 0.0;
    }
    match m.objc.host::<DateData>(d) {
        Some(x) => x.0,
        None => {
            let s = objc::sel(m, "timeIntervalSinceReferenceDate");
            let (lo, hi) = objc::msg_send(m, d, s, &[]);
            f64::from_bits((hi as u64) << 32 | lo as u64)
        }
    }
}

fn make(m: &mut Machine, cls: Class, t: f64) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DateData(t));
    autorelease(m, o)
}

fn date(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, now_reference());
    m.ret_u32(r);
}

fn date_since_now(m: &mut Machine) {
    let (cls, _sel, d): (Class, Sel, f64) = m.args();
    let r = make(m, cls, now_reference() + d);
    m.ret_u32(r);
}

fn date_since_1970(m: &mut Machine) {
    let (cls, _sel, d): (Class, Sel, f64) = m.args();
    let r = make(m, cls, d - REFERENCE_EPOCH);
    m.ret_u32(r);
}

fn date_since_reference(m: &mut Machine) {
    let (cls, _sel, d): (Class, Sel, f64) = m.args();
    let r = make(m, cls, d);
    m.ret_u32(r);
}

fn distant_future(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, 63_113_904_000.0);
    m.ret_u32(r);
}

fn distant_past(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, -63_114_076_800.0);
    m.ret_u32(r);
}

fn class_time_interval_since_reference(m: &mut Machine) {
    m.ret_f64(now_reference());
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, DateData(now_reference()));
    m.ret_u32(this);
}

fn init_since_now(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, f64) = m.args();
    m.objc.set_host(this, DateData(now_reference() + d));
    m.ret_u32(this);
}

fn init_since_1970(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, f64) = m.args();
    m.objc.set_host(this, DateData(d - REFERENCE_EPOCH));
    m.ret_u32(this);
}

fn init_since_reference(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, f64) = m.args();
    m.objc.set_host(this, DateData(d));
    m.ret_u32(this);
}

fn get(m: &mut Machine) -> (Id, f64) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = interval_of(m, this);
    (this, t)
}

fn since_reference(m: &mut Machine) {
    let (_, t) = get(m);
    m.ret_f64(t);
}

fn since_1970(m: &mut Machine) {
    let (_, t) = get(m);
    m.ret_f64(t + REFERENCE_EPOCH);
}

fn since_now(m: &mut Machine) {
    let (_, t) = get(m);
    m.ret_f64(t - now_reference());
}

fn since_date(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = interval_of(m, this);
    let b = interval_of(m, other);
    m.ret_f64(a - b);
}

fn adding_interval(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, f64) = m.args();
    let t = interval_of(m, this);
    let cls = isa(m, this);
    let r = make(m, cls, t + d);
    m.ret_u32(r);
}

fn compare(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = interval_of(m, this);
    let b = interval_of(m, other);
    m.ret_i32(if a < b { -1 } else if a > b { 1 } else { 0 });
}

fn earlier(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        m.ret_u32(this);
        return;
    }
    let a = interval_of(m, this);
    let b = interval_of(m, other);
    m.ret_u32(if a <= b { this } else { other });
}

fn later(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        m.ret_u32(this);
        return;
    }
    let a = interval_of(m, this);
    let b = interval_of(m, other);
    m.ret_u32(if a >= b { this } else { other });
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL || !objc::is_kind_of(m, other, "NSDate") {
        m.ret_bool(false);
        return;
    }
    let a = interval_of(m, this);
    let b = interval_of(m, other);
    m.ret_bool(a == b);
}

pub fn describe_unix(t: f64) -> String {
    let secs = t.floor() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    format!(
        "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02} +0000",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}

fn description(m: &mut Machine) {
    let (_, t) = get(m);
    let r = super::string::new_autoreleased(m, &describe_unix(t + REFERENCE_EPOCH));
    m.ret_u32(r);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSDate",
    superclass: Some("NSObject"),
    class_methods: &[
        ("date", date),
        ("dateWithTimeIntervalSinceNow:", date_since_now),
        ("dateWithTimeIntervalSince1970:", date_since_1970),
        ("dateWithTimeIntervalSinceReferenceDate:", date_since_reference),
        ("distantFuture", distant_future),
        ("distantPast", distant_past),
        ("timeIntervalSinceReferenceDate", class_time_interval_since_reference),
    ],
    instance_methods: &[
            ("initWithCoder:", super::coder::date_init_with_coder),
        ("init", init),
        ("initWithTimeIntervalSinceNow:", init_since_now),
        ("initWithTimeIntervalSince1970:", init_since_1970),
        ("initWithTimeIntervalSinceReferenceDate:", init_since_reference),
        ("timeIntervalSinceReferenceDate", since_reference),
        ("timeIntervalSince1970", since_1970),
        ("timeIntervalSinceNow", since_now),
        ("timeIntervalSinceDate:", since_date),
        ("dateByAddingTimeInterval:", adding_interval),
        ("addTimeInterval:", adding_interval),
        ("compare:", compare),
        ("earlierDate:", earlier),
        ("laterDate:", later),
        ("isEqual:", is_equal),
        ("isEqualToDate:", is_equal),
        ("description", description),
        ("copyWithZone:", copy_with_zone),
    ],
}];

fn date_init_interval_since(m: &mut Machine) {
    let (this, _sel, secs, date): (Id, Sel, f64, Id) = m.args();
    let base = super::date::interval_of(m, date);
    m.objc.set_host(this, super::date::DateData(base + secs));
    m.ret_u32(this);
}

fn date_with_interval_since(m: &mut Machine) {
    let (_cls, _sel, secs, date): (Class, Sel, f64, Id) = m.args();
    let base = super::date::interval_of(m, date);
    let d = super::date::new_date(m, base + secs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSDate",
        class_methods: &[("dateWithTimeInterval:sinceDate:", date_with_interval_since)],
        instance_methods: &[("initWithTimeInterval:sinceDate:", date_init_interval_since)],
    },
    CategoryTemplate { class: "NSDate", class_methods: &[], instance_methods: &[("descriptionWithLocale:", description_with_locale)] },
];



#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn comparing_with_nil_returns_the_receiver() {
        let mut b = Bench::new();
        let now = b.class_msg("NSDate", "date", &[]);
        assert_eq!(b.msg(now, "earlierDate:", &[0]), now);
        assert_eq!(b.msg(now, "laterDate:", &[0]), now);
        let past = b.class_msg("NSDate", "distantPast", &[]);
        assert_eq!(b.msg(now, "earlierDate:", &[past]), past);
        assert_eq!(b.msg(now, "laterDate:", &[past]), now);
    }
}

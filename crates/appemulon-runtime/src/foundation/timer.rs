use super::runloop::TimerData;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

fn timer_init_fire_date(m: &mut Machine) {
    let (this, _sel, date, interval, target, s, info, repeats): (Id, Sel, Id, f64, Id, Sel, Id, bool) = m.args();
    let abs = super::date::interval_of(m, date);
    let fire_at = m.now_seconds() + (abs - super::date::now_reference());
    let target = objc::retain(m, target);
    let info = objc::retain(m, info);
    m.objc.set_host(
        this,
        TimerData {
            fire_at,
            interval: if interval <= 0.0 { 0.0001 } else { interval },
            repeats,
            target,
            selector: s,
            user_info: info,
            valid: true,
            scheduled: false,
            thread: 0,
            firing: false,
            tolerance: 0.0,
        },
    );
    m.ret_u32(this);
}

fn invocation_timer(m: &mut Machine, cls: Class, interval: f64, inv: Id, repeats: bool, schedule: bool) -> Id {
    msg(m, inv, "retainArguments", &[]);
    let t = alloc_object(m, cls);
    let inv = objc::retain(m, inv);
    let fire_at = m.now_seconds() + interval.max(0.0);
    let invoke = objc::sel(m, "invoke");
    m.objc.set_host(
        t,
        TimerData {
            fire_at,
            interval: if interval <= 0.0 { 0.0001 } else { interval },
            repeats,
            target: inv,
            selector: invoke,
            user_info: NIL,
            valid: true,
            scheduled: false,
            thread: 0,
            firing: false,
            tolerance: 0.0,
        },
    );
    if schedule {
        super::runloop::add_timer(m, t);
    }
    autorelease(m, t)
}

fn timer_scheduled_invocation(m: &mut Machine) {
    let (cls, _sel, interval, inv, repeats): (Class, Sel, f64, Id, bool) = m.args();
    let r = invocation_timer(m, cls, interval, inv, repeats, true);
    m.ret_u32(r);
}

fn timer_with_invocation(m: &mut Machine) {
    let (cls, _sel, interval, inv, repeats): (Class, Sel, f64, Id, bool) = m.args();
    let r = invocation_timer(m, cls, interval, inv, repeats, false);
    m.ret_u32(r);
}

fn runloop_get_cf(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSTimer",
        class_methods: &[("scheduledTimerWithTimeInterval:invocation:repeats:", timer_scheduled_invocation), ("timerWithTimeInterval:invocation:repeats:", timer_with_invocation)],
        instance_methods: &[("initWithFireDate:interval:target:selector:userInfo:repeats:", timer_init_fire_date)],
    },
    CategoryTemplate { class: "NSRunLoop", class_methods: &[], instance_methods: &[("getCFRunLoop", runloop_get_cf)] },
];

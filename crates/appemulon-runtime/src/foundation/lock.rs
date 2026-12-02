use crate::objc::{self, free_object, ClassTemplate, Id, Sel, NIL};
use crate::thread;
use crate::Machine;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct LockData {
    owner: Option<u32>,
    depth: u32,
    condition: i32,
    name: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SyncState {
    monitors: HashMap<Id, (u32, u32)>,
}

fn data(m: &mut Machine, this: Id) -> &mut LockData {
    if m.objc.host::<LockData>(this).is_none() {
        m.objc.set_host(this, LockData::default());
    }
    m.objc.host_mut::<LockData>(this).expect("lock")
}

fn is_recursive(m: &mut Machine, this: Id) -> bool {
    objc::is_kind_of(m, this, "NSRecursiveLock")
}

fn free_for(m: &Machine, this: Id, me: u32, recursive: bool, cond: Option<i32>) -> bool {
    let Some(d) = m.objc.host::<LockData>(this) else {
        return true;
    };
    let owner_ok = match d.owner {
        None => true,
        Some(o) => recursive && o == me,
    };
    owner_ok && cond.is_none_or(|c| c == d.condition)
}

fn take(m: &mut Machine, this: Id, me: u32) {
    let d = data(m, this);
    d.owner = Some(me);
    d.depth += 1;
}

fn acquire(m: &mut Machine, this: Id, cond: Option<i32>, deadline: Option<f64>) -> Option<bool> {
    let me = thread::current_id(m);
    let recursive = is_recursive(m, this);
    data(m, this);
    if !recursive && cond.is_none() && m.objc.host::<LockData>(this).is_some_and(|d| d.owner == Some(me)) && deadline.is_none() {
        m.crash("-[NSLock lock]: deadlock (the lock is already held by the current thread)");
    }
    let start = std::time::Instant::now();
    let limit = deadline.map(|d| (d - m.now_seconds()).max(0.0));
    let ready = |m: &Machine| free_for(m, this, me, recursive, cond) || limit.is_some_and(|l| start.elapsed().as_secs_f64() >= l);
    let waited = match limit {
        Some(l) => thread::wait_until_deadline(m, "an NSLock", ready, Duration::try_from_secs_f64(l).ok().and_then(|d| start.checked_add(d))),
        None => thread::wait_until_held(m, "an NSLock", ready, |m: &Machine| m.objc.host::<LockData>(this).and_then(|d| d.owner)),
    };
    if !waited {
        return None;
    }
    if free_for(m, this, me, recursive, cond) {
        take(m, this, me);
        Some(true)
    } else {
        Some(false)
    }
}

fn release(m: &mut Machine, this: Id) {
    let me = thread::current_id(m);
    let d = data(m, this);
    if d.owner != Some(me) || d.depth == 0 {
        return;
    }
    d.depth -= 1;
    if d.depth == 0 {
        d.owner = None;
    }
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this);
    m.ret_u32(this);
}

fn init_with_condition(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, i32) = m.args();
    data(m, this).condition = c;
    m.ret_u32(this);
}

fn lock(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    acquire(m, this, None, None);
}

fn unlock(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release(m, this);
}

fn try_lock(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let me = thread::current_id(m);
    let recursive = is_recursive(m, this);
    data(m, this);
    let ok = free_for(m, this, me, recursive, None);
    if ok {
        take(m, this, me);
    }
    m.ret_bool(ok);
}

fn date_seconds(m: &mut Machine, date: Id) -> f64 {
    let abs = super::date::interval_of(m, date);
    m.now_seconds() + (abs - super::date::now_reference())
}

fn lock_before_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let at = date_seconds(m, date);
    if let Some(r) = acquire(m, this, None, Some(at)) {
        m.ret_bool(r);
    }
}

fn condition(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).condition;
    m.ret_i32(r);
}

fn lock_when_condition(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, i32) = m.args();
    acquire(m, this, Some(c), None);
}

fn lock_when_condition_before(m: &mut Machine) {
    let (this, _sel, c, date): (Id, Sel, i32, Id) = m.args();
    let at = date_seconds(m, date);
    if let Some(r) = acquire(m, this, Some(c), Some(at)) {
        m.ret_bool(r);
    }
}

fn try_lock_when_condition(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, i32) = m.args();
    let me = thread::current_id(m);
    data(m, this);
    let ok = free_for(m, this, me, false, Some(c));
    if ok {
        take(m, this, me);
    }
    m.ret_bool(ok);
}

fn unlock_with_condition(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, i32) = m.args();
    release(m, this);
    data(m, this).condition = c;
}

fn name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).name;
    m.ret_u32(r);
}

fn set_name(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    let n = if n == NIL { NIL } else { objc::msg(m, n, "copy", &[]) };
    let old = std::mem::replace(&mut data(m, this).name, n);
    objc::release(m, old);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(n) = m.objc.host::<LockData>(this).map(|d| d.name) {
        objc::release(m, n);
    }
    free_object(m, this);
}

fn sync_enter(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj == NIL {
        m.ret_i32(0);
        return;
    }
    let me = thread::current_id(m);
    let ready = |m: &Machine| m.fw.foundation.sync.monitors.get(&obj).is_none_or(|(o, _)| *o == me);
    let holder = move |m: &Machine| m.fw.foundation.sync.monitors.get(&obj).map(|(o, _)| *o);
    if !thread::wait_until_held(m, "@synchronized", ready, holder) {
        return;
    }
    let e = m.fw.foundation.sync.monitors.entry(obj).or_insert((me, 0));
    e.1 += 1;
    m.ret_i32(0);
}

fn sync_exit(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let me = thread::current_id(m);
    let r = match m.fw.foundation.sync.monitors.get_mut(&obj) {
        Some((o, depth)) if *o == me => {
            *depth -= 1;
            if *depth == 0 {
                m.fw.foundation.sync.monitors.remove(&obj);
            }
            0
        }
        _ => -1,
    };
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[("_objc_sync_enter", sync_enter), ("_objc_sync_exit", sync_exit)];

const LOCK_METHODS: &[(&str, crate::HostFn)] = &[
    ("init", init),
    ("lock", lock),
    ("unlock", unlock),
    ("tryLock", try_lock),
    ("lockBeforeDate:", lock_before_date),
    ("name", name),
    ("setName:", set_name),
    ("dealloc", dealloc),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "NSLock", superclass: Some("NSObject"), class_methods: &[], instance_methods: LOCK_METHODS },
    ClassTemplate { name: "NSRecursiveLock", superclass: Some("NSObject"), class_methods: &[], instance_methods: LOCK_METHODS },
    ClassTemplate {
        name: "NSConditionLock",
        superclass: Some("NSLock"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCondition:", init_with_condition),
            ("condition", condition),
            ("lockWhenCondition:", lock_when_condition),
            ("lockWhenCondition:beforeDate:", lock_when_condition_before),
            ("tryLockWhenCondition:", try_lock_when_condition),
            ("unlockWithCondition:", unlock_with_condition),
        ],
    },
];

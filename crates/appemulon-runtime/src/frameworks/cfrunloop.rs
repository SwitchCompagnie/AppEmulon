use crate::foundation::string::get_or_constant;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfbase::string_cell;
use crate::objc::alloc_object;
use crate::objc::free_object;
use crate::objc::ClassTemplate;
use crate::objc::Sel;
use std::collections::HashMap;
use crate::foundation::runloop::RunLoopData;
use crate::foundation::runloop::TimerData;

fn run_loop_main(m: &mut Machine) {
    let cls = objc::class_named(m, "NSRunLoop");
    let r = msg(m, cls, "mainRunLoop", &[]);
    m.ret_u32(r);
}

fn run_loop_current(m: &mut Machine) {
    let cls = objc::class_named(m, "NSRunLoop");
    let r = msg(m, cls, "currentRunLoop", &[]);
    m.ret_u32(r);
}

fn run_loop_common(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFRunLoopCommonModes")
}

fn run_loop_default(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFRunLoopDefaultMode")
}

fn run_loop_copy_all_modes(m: &mut Machine) {
    let (_rl,): (Id,) = m.args();
    let default = get_or_constant(m, "kCFRunLoopDefaultMode");
    let tracking = get_or_constant(m, "UITrackingRunLoopMode");
    let r = crate::foundation::array::new_array(m, &[default, tracking]);
    m.ret_u32(r);
}

fn run_loop_is_waiting(m: &mut Machine) {
    let (_rl,): (Id,) = m.args();
    m.ret_bool(false);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFRunLoopGetMain", run_loop_main),
    ("_CFRunLoopGetCurrent", run_loop_current),
    ("_CFRunLoopCopyAllModes", run_loop_copy_all_modes),
    ("_CFRunLoopIsWaiting", run_loop_is_waiting),
    ("_CFRunLoopSourceCreate", source_create),
    ("_CFRunLoopAddSource", source_add),
    ("_CFRunLoopRemoveSource", source_remove),
    ("_CFRunLoopSourceSignal", source_signal),
    ("_CFRunLoopSourceInvalidate", source_invalidate),
    ("_CFRunLoopSourceIsValid", source_is_valid),
    ("_CFRunLoopRun", run_loop_run),
    ("_CFRunLoopRunInMode", run_loop_run_in_mode),
    ("_CFRunLoopStop", run_loop_stop),
    ("_CFRunLoopWakeUp", run_loop_wake_up),
    ("_CFRunLoopPerformBlock", run_loop_perform_block),
    ("_CFRunLoopRemoveTimer", run_loop_remove_timer),
    ("_CFRunLoopContainsTimer", run_loop_contains_timer),
    ("_CFRunLoopTimerCreate", timer_create),
    ("_CFRunLoopTimerCreateWithHandler", timer_create_with_handler),
    ("_CFRunLoopAddTimer", run_loop_add_timer),
    ("_CFRunLoopTimerInvalidate", timer_invalidate),
    ("_CFRunLoopTimerSetNextFireDate", timer_set_next_fire),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFRunLoopCommonModes", run_loop_common),
    ("_kCFRunLoopDefaultMode", run_loop_default),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) type_array_callbacks: GuestPtr,
    #[serde(with = "crate::savestate::static_keys")]
    pub(crate) cells: HashMap<&'static str, GuestPtr>,
    pub(crate) sources: Vec<Id>,
    pub(crate) streams: Vec<Id>,
    pub(crate) sockets: Vec<Id>,
    pub stopped_threads: std::collections::HashSet<u32>,
    #[serde(default, with = "crate::savestate::static_keys")]
    pub(crate) tramps: HashMap<&'static str, GuestPtr>,
}

pub fn callout(m: &mut Machine, name: &'static str, f: HostFn) -> GuestPtr {
    if let Some(p) = m.fw.cf3.tramps.get(name) {
        return *p;
    }
    let p = crate::dyld::host_fn_trampoline(m, name, f);
    m.fw.cf3.tramps.insert(name, p);
    p
}

pub fn new_signaled_source(m: &mut Machine, info: GuestPtr, perform: GuestPtr, release: GuestPtr) -> Id {
    let cls = objc::class_named(m, "__CFRunLoopSource");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SourceData { info, perform, schedule: 0, cancel: 0, release, signaled: true, valid: true, scheduled: Vec::new() });
    o
}

fn source_create(m: &mut Machine) {
    let (_alloc, _order, ctx): (GuestPtr, i32, GuestPtr) = m.args();
    let version = m.mem().read_u32(ctx);
    if version != 0 {
        m.crash(&format!("CFRunLoopSourceCreate: version {version} (mach port) sources are not implemented yet"));
    }
    let r32 = |o: u32| m.mem().read_u32(ctx + o);
    let (info, retain, release, schedule, cancel, perform) = (r32(4), r32(8), r32(12), r32(28), r32(32), r32(36));
    if retain != 0 && info != 0 {
        m.call_guest(retain, &[info]);
    }
    let cls = objc::class_named(m, "__CFRunLoopSource");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SourceData { info, perform, schedule, cancel, release, signaled: false, valid: true, scheduled: Vec::new() });
    m.ret_u32(o);
}

fn source_add(m: &mut Machine) {
    let (rl, src, mode): (Id, Id, Id) = m.args();
    let Some(schedule) = m.objc.host_mut::<SourceData>(src).map(|s| {
        s.scheduled.push((rl, mode));
        (s.schedule, s.info)
    }) else {
        return;
    };
    if !m.fw.cf3.sources.contains(&src) {
        let s = objc::retain(m, src);
        m.fw.cf3.sources.push(s);
    }
    if schedule.0 != 0 {
        m.call_guest(schedule.0, &[schedule.1, rl, mode]);
    }
}

fn source_remove(m: &mut Machine) {
    let (rl, src, mode): (Id, Id, Id) = m.args();
    let Some((cancel, info, empty)) = m.objc.host_mut::<SourceData>(src).map(|s| {
        s.scheduled.retain(|x| *x != (rl, mode));
        (s.cancel, s.info, s.scheduled.is_empty())
    }) else {
        return;
    };
    if cancel != 0 {
        m.call_guest(cancel, &[info, rl, mode]);
    }
    if empty && m.fw.cf3.sources.contains(&src) {
        m.fw.cf3.sources.retain(|x| *x != src);
        objc::release(m, src);
    }
}

fn source_signal(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    if let Some(s) = m.objc.host_mut::<SourceData>(src) {
        s.signaled = true;
    }
}

fn source_invalidate(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    let list = m.objc.host_mut::<SourceData>(src).map(|s| {
        s.valid = false;
        std::mem::take(&mut s.scheduled)
    });
    let Some(list) = list else { return };
    let (cancel, info) = m.objc.host::<SourceData>(src).map(|s| (s.cancel, s.info)).unwrap_or((0, 0));
    for (rl, mode) in list {
        if cancel != 0 {
            m.call_guest(cancel, &[info, rl, mode]);
        }
    }
    if m.fw.cf3.sources.contains(&src) {
        m.fw.cf3.sources.retain(|x| *x != src);
        objc::release(m, src);
    }
}

fn source_is_valid(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    let r = m.objc.host::<SourceData>(src).is_some_and(|s| s.valid);
    m.ret_u32(r as u32);
}

fn source_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((release, info)) = m.objc.host::<SourceData>(this).map(|s| (s.release, s.info)) {
        if release != 0 && info != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

fn run_loop_run(m: &mut Machine) {
    let tid = crate::thread::current_id(m);
    m.fw.cf3.stopped_threads.remove(&tid);
    crate::foundation::runloop::run_until(m, f64::INFINITY);
}

fn run_loop_run_in_mode(m: &mut Machine) {
    let (_mode, seconds, once): (Id, f64, u32) = m.args();
    let limit = m.now_seconds() + seconds.max(0.0);
    if crate::foundation::runloop::secondary_enter(m, limit, once & 0xff != 0, crate::foundation::runloop::RUN_RESULT) {
        return;
    }
    crate::foundation::runloop::run_until(m, limit);
    m.ret_i32(3);
}

fn run_loop_stop(m: &mut Machine) {
    let (rl,): (Id,) = m.args();
    let Some(tid) = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|d| d.thread) else {
        m.crash(&format!("CFRunLoopStop on {rl:#x}, which is not a run loop"));
    };
    m.fw.cf3.stopped_threads.insert(tid);
}

fn run_loop_wake_up(m: &mut Machine) {
    let (_rl,): (Id,) = m.args();
}

fn run_loop_perform_block(m: &mut Machine) {
    let (rl, _mode, block): (Id, Id, GuestPtr) = m.args();
    if rl == NIL || block == 0 {
        return;
    }
    let tid = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|r| r.thread);
    match tid {
        Some(0) => {
            let b = crate::libc::blocks::copy_block(m, block);
            crate::libc::dispatch::push_main(m, crate::foundation::runloop::MainWork::Block(b));
        }
        Some(t) => m.crash(&format!("CFRunLoopPerformBlock on the run loop of secondary thread {t} is not implemented")),
        None => m.crash(&format!("CFRunLoopPerformBlock: {rl:#x} is not a run loop")),
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "__CFRunLoopSource", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", source_dealloc)] },
    ClassTemplate {
    name: "__CFRunLoopTimerCallout",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("fire:", callout_fire), ("dealloc", callout_dealloc)],
}
];

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TimerCallout {
    callout: GuestPtr,
    info: GuestPtr,
    release: GuestPtr,
    #[serde(default)]
    block: bool,
}

fn absolute_now() -> f64 {
    crate::libc::time::unix_now() - crate::foundation::date::REFERENCE_EPOCH
}

fn timer_create(m: &mut Machine) {
    let (_alloc, fire, interval, _flags, _order, callout, ctx): (GuestPtr, f64, f64, u32, i32, GuestPtr, GuestPtr) = m.args();
    let (mut info, retain, release) = if ctx != 0 { (m.mem().read_u32(ctx + 4), m.mem().read_u32(ctx + 8), m.mem().read_u32(ctx + 12)) } else { (0, 0, 0) };
    if retain != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let tcls = objc::class_named(m, "__CFRunLoopTimerCallout");
    let target = alloc_object(m, tcls);
    m.objc.set_host(target, TimerCallout { callout, info, release, block: false });
    let t = new_cf_timer(m, target, fire, interval);
    m.ret_u32(t);
}

fn timer_create_with_handler(m: &mut Machine) {
    let (_alloc, fire, interval, _flags, _order, handler): (GuestPtr, f64, f64, u32, i32, GuestPtr) = m.args();
    let b = crate::libc::blocks::copy_block(m, handler);
    let invoke = m.mem().read_u32(b + 12);
    let tcls = objc::class_named(m, "__CFRunLoopTimerCallout");
    let target = alloc_object(m, tcls);
    m.objc.set_host(target, TimerCallout { callout: invoke, info: b, release: 0, block: true });
    let t = new_cf_timer(m, target, fire, interval);
    m.ret_u32(t);
}

fn new_cf_timer(m: &mut Machine, target: Id, fire: f64, interval: f64) -> Id {
    if m.options.trace {
        crate::libc::write_stderr(format!("[trace]   CFRunLoopTimer interval={interval}\n").as_bytes());
    }
    let cls = objc::class_named(m, "NSTimer");
    let t = alloc_object(m, cls);
    let fire_at = m.now_seconds() + (fire - absolute_now()).max(0.0);
    let sel = objc::sel(m, "fire:");
    m.objc.set_host(
        t,
        TimerData {
            fire_at,
            interval: if interval <= 0.0 { 0.0001 } else { interval },
            repeats: interval > 0.0,
            target,
            selector: sel,
            user_info: NIL,
            valid: true,
            scheduled: false,
            thread: 0,
            firing: false,
            tolerance: 0.0,
        },
    );
    t
}

fn callout_fire(m: &mut Machine) {
    let (this, _sel, timer): (Id, Sel, Id) = m.args();
    let Some((f, info, block)) = m.objc.host::<TimerCallout>(this).map(|c| (c.callout, c.info, c.block)) else { return };
    if block {
        m.call_guest(f, &[info, timer]);
    } else {
        m.call_guest(f, &[timer, info]);
    }
}

fn callout_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((info, release, block)) = m.objc.host::<TimerCallout>(this).map(|c| (c.info, c.release, c.block)) {
        if block {
            crate::libc::blocks::release_block(m, info);
        } else if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

fn run_loop_add_timer(m: &mut Machine) {
    let (rl, t, _mode): (Id, Id, Id) = m.args();
    let tid = match m.objc.host::<RunLoopData>(rl) {
        Some(d) => d.thread,
        None => m.crash(&format!("CFRunLoopAddTimer on invalid run loop {rl:#x}")),
    };
    crate::foundation::runloop::add_timer_on(m, t, tid);
}

fn timer_invalidate(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    msg(m, t, "invalidate", &[]);
}

fn timer_set_next_fire(m: &mut Machine) {
    let (t, fire): (Id, f64) = m.args();
    let at = m.now_seconds() + (fire - absolute_now()).max(0.0);
    match m.objc.host_mut::<TimerData>(t) {
        Some(d) => d.fire_at = at,
        None => m.crash(&format!("CFRunLoopTimerSetNextFireDate on invalid timer {t:#x}")),
    }
}

fn run_loop_remove_timer(m: &mut Machine) {
    let (_rl, t, _mode): (Id, Id, Id) = m.args();
    let was = match m.objc.host_mut::<TimerData>(t) {
        Some(d) => std::mem::replace(&mut d.scheduled, false),
        None => false,
    };
    if was {
        m.fw.foundation.timers.retain(|x| *x != t);
        objc::release(m, t);
    }
}

fn run_loop_contains_timer(m: &mut Machine) {
    let (rl, t, _mode): (Id, Id, Id) = m.args();
    let thread = m.objc.host::<crate::foundation::runloop::RunLoopData>(rl).map(|d| d.thread);
    let r = m.objc.host::<TimerData>(t).is_some_and(|d| d.valid && d.scheduled && thread.is_none_or(|x| x == d.thread));
    m.ret_bool(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SourceData {
    pub(crate) info: GuestPtr,
    pub(crate) perform: GuestPtr,
    pub(crate) schedule: GuestPtr,
    pub(crate) cancel: GuestPtr,
    pub(crate) release: GuestPtr,
    pub(crate) signaled: bool,
    pub(crate) valid: bool,
    pub(crate) scheduled: Vec<(Id, Id)>,
}

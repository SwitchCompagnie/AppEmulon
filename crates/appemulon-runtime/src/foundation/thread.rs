use crate::dyld::host_fn_trampoline;
use crate::objc::{self, alloc_object, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::{thread, Machine};
use appemulon_cpu::GuestPtr;
use std::time::Duration;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NSThreadData {
    pub target: Id,
    pub selector: Sel,
    pub arg: Id,
    pub dict: Id,
    pub name: Id,
    pub started: bool,
    pub finished: bool,
    pub priority: f64,
    pub cancelled: bool,
    pub stack_size: u32,
}

fn msg_send_addr(m: &mut Machine) -> GuestPtr {
    match crate::dyld::resolve_symbol(m, "_objc_msgSend") {
        Ok(a) => a,
        Err(e) => m.crash(&format!("NSThread cannot resolve objc_msgSend: {e}")),
    }
}

pub fn tail_send(m: &mut Machine, recv: Id, sel: Sel, args: &[u32]) {
    let target = msg_send_addr(m);
    m.cpu.set_reg(0, recv);
    m.cpu.set_reg(1, sel);
    for (i, a) in args.iter().enumerate().take(2) {
        m.cpu.set_reg(2 + i, *a);
    }
    m.cpu.set_pc_with_thumb(target);
}

fn thread_main(m: &mut Machine) {
    let (ns,): (Id,) = m.args();
    if m.objc.host::<NSThreadData>(ns).is_none() {
        m.crash("NSThread entry without thread data");
    }
    if m.fw.foundation.nsthread_done == 0 {
        m.fw.foundation.nsthread_done = host_fn_trampoline(m, "<NSThread done>", thread_done);
    }
    objc::push_pool(m);
    let done = m.fw.foundation.nsthread_done;
    m.cpu.set_reg(14, done);
    let s = objc::sel(m, "main");
    tail_send(m, ns, s, &[]);
}

fn thread_done(m: &mut Machine) {
    objc::pop_pool(m);
    let ns = thread::current_nsthread(m);
    if let Some(d) = m.objc.host_mut::<NSThreadData>(ns) {
        d.finished = true;
    }
    thread::finish_current(m, 0);
}

fn new_thread_data(m: &mut Machine, ns: Id, target: Id, sel: Sel, arg: Id) {
    let target = objc::retain(m, target);
    let arg = objc::retain(m, arg);
    m.objc.set_host(
        ns,
        NSThreadData {
            target,
            selector: sel,
            arg,
            dict: NIL,
            name: NIL,
            started: false,
            finished: false,
            priority: 0.5,
            cancelled: false,
            stack_size: crate::THREAD_STACK_SIZE,
        },
    );
}

fn start(m: &mut Machine, ns: Id) {
    if m.objc.host::<NSThreadData>(ns).is_none() {
        new_thread_data(m, ns, NIL, 0, NIL);
    }
    let already = m
        .objc
        .host_mut::<NSThreadData>(ns)
        .map(|d| std::mem::replace(&mut d.started, true))
        .unwrap_or(true);
    if already {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSThread start]: attempt to start the thread again");
    }
    if m.fw.foundation.nsthread_entry == 0 {
        m.fw.foundation.nsthread_entry = host_fn_trampoline(m, "<NSThread main>", thread_main);
    }
    objc::retain(m, ns);
    let entry = m.fw.foundation.nsthread_entry;
    let size = m.objc.host::<NSThreadData>(ns).map(|d| d.stack_size).unwrap_or(crate::THREAD_STACK_SIZE);
    thread::spawn_with_stack(m, entry, &[ns], ns, None, size);
}

fn stack_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NSThreadData>(this).map(|d| d.stack_size).unwrap_or(crate::THREAD_STACK_SIZE);
    m.ret_u32(r);
}

fn set_stack_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, u32) = m.args();
    if m.objc.host::<NSThreadData>(this).is_none() {
        new_thread_data(m, this, NIL, 0, NIL);
    }
    if let Some(d) = m.objc.host_mut::<NSThreadData>(this) {
        if !d.started {
            d.stack_size = size.div_ceil(4096) * 4096;
        }
    }
}

pub fn spawn_selector_returning(m: &mut Machine, target: Id, s: Sel, arg: Id) -> Id {
    let cls = objc::class_named(m, "NSThread");
    let ns = alloc_object(m, cls);
    new_thread_data(m, ns, target, s, arg);
    start(m, ns);
    objc::release(m, ns);
    ns
}

pub fn spawn_selector(m: &mut Machine, target: Id, s: Sel, arg: Id) {
    let cls = objc::class_named(m, "NSThread");
    let ns = alloc_object(m, cls);
    new_thread_data(m, ns, target, s, arg);
    start(m, ns);
    objc::release(m, ns);
}

fn detach_new_thread(m: &mut Machine) {
    let (_cls, _sel, s, target, arg): (Class, Sel, Sel, Id, Id) = m.args();
    spawn_selector(m, target, s, arg);
}

fn thread_main_method(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((target, sel, arg)) = m.objc.host::<NSThreadData>(this).map(|d| (d.target, d.selector, d.arg)) else {
        return;
    };
    if target != NIL {
        tail_send(m, target, sel, &[arg]);
    }
}

fn cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<NSThreadData>(this) {
        d.cancelled = true;
    }
}

fn is_cancelled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NSThreadData>(this).is_some_and(|d| d.cancelled);
    m.ret_bool(r);
}

fn init_plain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    new_thread_data(m, this, NIL, 0, NIL);
    m.ret_u32(this);
}

fn init_with_target(m: &mut Machine) {
    let (this, _sel, target, s, arg): (Id, Sel, Id, Sel, Id) = m.args();
    new_thread_data(m, this, target, s, arg);
    m.ret_u32(this);
}

fn start_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    start(m, this);
}

fn main_thread_object(m: &mut Machine) -> Id {
    if m.threads.main_nsthread == 0 {
        let cls = objc::class_named(m, "NSThread");
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        new_thread_data(m, o, NIL, 0, NIL);
        if let Some(d) = m.objc.host_mut::<NSThreadData>(o) {
            d.started = true;
        }
        m.threads.main_nsthread = o;
    }
    m.threads.main_nsthread
}

fn current_thread(m: &mut Machine) {
    let r = match m.threads.current {
        Some(i) if m.threads.list[i].nsthread != 0 => m.threads.list[i].nsthread,
        Some(i) => {
            let cls = objc::class_named(m, "NSThread");
            let o = alloc_object(m, cls);
            new_thread_data(m, o, NIL, 0, NIL);
            m.threads.list[i].nsthread = o;
            o
        }
        None => main_thread_object(m),
    };
    m.ret_u32(r);
}

fn main_thread(m: &mut Machine) {
    let r = main_thread_object(m);
    m.ret_u32(r);
}

fn class_is_main_thread(m: &mut Machine) {
    let r = thread::is_main(m);
    m.ret_bool(r);
}

fn is_main_thread(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = this == main_thread_object(m);
    m.ret_bool(r);
}

fn is_multithreaded(m: &mut Machine) {
    let r = !m.threads.list.is_empty();
    m.ret_bool(r);
}

fn sleep_for_interval(m: &mut Machine) {
    let (_cls, _sel, secs): (Class, Sel, f64) = m.args();
    super::runloop::wait_host(m, Duration::from_secs_f64(secs.max(0.0)));
}

fn sleep_until_date(m: &mut Machine) {
    let (_cls, _sel, date): (Class, Sel, Id) = m.args();
    let t = super::date::interval_of(m, date) - super::date::now_reference();
    super::runloop::wait_host(m, Duration::from_secs_f64(t.max(0.0)));
}

fn set_thread_priority(m: &mut Machine) {
    let (_cls, _sel, p): (Class, Sel, f64) = m.args();
    let ns = match m.threads.current {
        Some(i) => m.threads.list[i].nsthread,
        None => main_thread_object(m),
    };
    if let Some(d) = m.objc.host_mut::<NSThreadData>(ns) {
        d.priority = p;
    }
    m.ret_bool(true);
}

fn thread_priority(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NSThreadData>(this).map(|d| d.priority).unwrap_or(0.5);
    m.ret_f64(r);
}

fn set_priority_instance(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, f64) = m.args();
    if let Some(d) = m.objc.host_mut::<NSThreadData>(this) {
        d.priority = p;
    }
}

fn thread_dictionary(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cur = m.objc.host::<NSThreadData>(this).map(|d| d.dict).unwrap_or(0);
    let r = if cur != NIL {
        cur
    } else {
        let d = super::dictionary::new_mutable_dict(m, &[]);
        if let Some(x) = m.objc.host_mut::<NSThreadData>(this) {
            x.dict = d;
        }
        d
    };
    m.ret_u32(r);
}

fn name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NSThreadData>(this).map(|d| d.name).unwrap_or(0);
    m.ret_u32(r);
}

fn set_name(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    let n = objc::msg(m, n, "copy", &[]);
    let old = m.objc.host_mut::<NSThreadData>(this).map(|d| std::mem::replace(&mut d.name, n));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn is_finished(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NSThreadData>(this).is_some_and(|d| d.finished);
    m.ret_bool(r);
}

fn is_executing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NSThreadData>(this).is_some_and(|d| d.started && !d.finished);
    m.ret_bool(r);
}

fn exit_thread(m: &mut Machine) {
    if thread::is_main(m) {
        crate::libc::exit_process(m, 0);
    }
    thread::finish_current(m, 0);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<NSThreadData>(this) {
        let list = [d.target, d.arg, d.dict, d.name];
        for o in list {
            objc::release(m, o);
        }
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSThread",
    superclass: Some("NSObject"),
    class_methods: &[
        ("detachNewThreadSelector:toTarget:withObject:", detach_new_thread),
        ("currentThread", current_thread),
        ("mainThread", main_thread),
        ("isMainThread", class_is_main_thread),
        ("isMultiThreaded", is_multithreaded),
        ("sleepForTimeInterval:", sleep_for_interval),
        ("sleepUntilDate:", sleep_until_date),
        ("setThreadPriority:", set_thread_priority),
        ("exit", exit_thread),
    ],
    instance_methods: &[
        ("init", init_plain),
        ("main", thread_main_method),
        ("cancel", cancel),
        ("isCancelled", is_cancelled),
        ("initWithTarget:selector:object:", init_with_target),
        ("start", start_m),
        ("isMainThread", is_main_thread),
        ("threadPriority", thread_priority),
        ("setThreadPriority:", set_priority_instance),
        ("threadDictionary", thread_dictionary),
        ("name", name),
        ("setName:", set_name),
        ("isFinished", is_finished),
        ("isExecuting", is_executing),
        ("stackSize", stack_size),
        ("setStackSize:", set_stack_size),
        ("dealloc", dealloc),
    ],
}];

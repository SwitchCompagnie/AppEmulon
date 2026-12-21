use crate::objc::{self, alloc_object, autorelease, free_object, msg_send, ClassTemplate, Class, Id, Sel, NIL};
use crate::{thread, Machine};
use appemulon_cpu::GuestPtr;
use std::time::Duration;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TimerData {
    pub fire_at: f64,
    pub interval: f64,
    pub repeats: bool,
    pub target: Id,
    pub selector: Sel,
    pub user_info: Id,
    pub valid: bool,
    pub scheduled: bool,
    pub thread: u32,
    pub firing: bool,
    pub tolerance: f64,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RunLoopData {
    pub thread: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Perform {
    pub target: Id,
    pub selector: Sel,
    pub arg: Id,
    pub at: f64,
    pub seq: u64,
    pub thread: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum MainWork {
    Block(GuestPtr),
    Function(GuestPtr, GuestPtr),
    BlockWith(GuestPtr, Vec<Id>),
    GroupBlock(GuestPtr, GuestPtr),
    GroupFunction(GuestPtr, GuestPtr, GuestPtr),
    BlockArgs(GuestPtr, Vec<u32>, Vec<Id>),
    Message(Id, Sel, Vec<u32>, Vec<Id>),
}

pub fn send_later(m: &mut Machine, target: Id, sel: &str, args: &[u32], keep: &[Id]) {
    if target == NIL {
        return;
    }
    let s = objc::sel(m, sel);
    objc::retain(m, target);
    for k in keep {
        objc::retain(m, *k);
    }
    let mut keep = keep.to_vec();
    keep.push(target);
    crate::libc::dispatch::push_main(m, MainWork::Message(target, s, args.to_vec(), keep));
}

pub fn call_block_later(m: &mut Machine, block: GuestPtr, args: &[Id]) {
    if block == 0 {
        return;
    }
    let b = crate::libc::blocks::copy_block(m, block);
    for a in args {
        objc::retain(m, *a);
    }
    crate::libc::dispatch::push_main(m, MainWork::BlockWith(b, args.to_vec()));
}

pub fn call_block_later_raw(m: &mut Machine, block: GuestPtr, raw: &[u32], keep: &[Id]) {
    if block == 0 {
        return;
    }
    let b = crate::libc::blocks::copy_block(m, block);
    for a in keep {
        objc::retain(m, *a);
    }
    crate::libc::dispatch::push_main(m, MainWork::BlockArgs(b, raw.to_vec(), keep.to_vec()));
}

pub fn schedule_perform(m: &mut Machine, target: Id, s: Sel, arg: Id, delay: f64) {
    schedule_perform_on(m, 0, target, s, arg, delay);
}

pub fn schedule_perform_current(m: &mut Machine, target: Id, s: Sel, arg: Id, delay: f64) {
    let tid = thread::current_id(m);
    schedule_perform_on(m, tid, target, s, arg, delay);
}

pub fn schedule_perform_on(m: &mut Machine, tid: u32, target: Id, s: Sel, arg: Id, delay: f64) -> u64 {
    objc::retain(m, target);
    objc::retain(m, arg);
    let at = m.now_seconds() + delay.max(0.0);
    m.fw.foundation.perform_seq += 1;
    let seq = m.fw.foundation.perform_seq;
    m.fw.foundation.performs.push(Perform { target, selector: s, arg, at, seq, thread: tid });
    seq
}

pub fn perform_done(m: &Machine, seq: u64) -> bool {
    !m.fw.foundation.performs.iter().any(|p| p.seq == seq) && !m.fw.foundation.performs_running.contains(&seq)
}

fn run_thread_items(m: &mut Machine, tid: u32) -> bool {
    let now = m.now_seconds();
    let mut did = false;
    let due: Vec<Id> = m
        .fw
        .foundation
        .timers
        .iter()
        .copied()
        .filter(|t| m.objc.host::<TimerData>(*t).is_some_and(|d| d.valid && !d.firing && d.thread == tid && d.fire_at <= now))
        .collect();
    for t in due {
        fire_timer(m, t);
        did = true;
    }
    let perform_limit = m.fw.foundation.perform_seq;
    while let Some(i) = m.fw.foundation.performs.iter().position(|p| p.thread == tid && p.at <= now && p.seq <= perform_limit) {
        let p = m.fw.foundation.performs.remove(i);
        m.fw.foundation.performs_running.push(p.seq);
        msg_send(m, p.target, p.selector, &[p.arg]);
        m.fw.foundation.performs_running.retain(|x| *x != p.seq);
        objc::release(m, p.target);
        objc::release(m, p.arg);
        did = true;
    }
    did
}

fn thread_has_work(m: &Machine, tid: u32, now: f64) -> bool {
    m.fw.foundation.timers.iter().any(|t| m.objc.host::<TimerData>(*t).is_some_and(|d| d.valid && !d.firing && d.thread == tid && d.fire_at <= now))
        || m.fw.foundation.performs.iter().any(|p| p.thread == tid && p.at <= now)
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Pending {
    Perform { seq: u64, target: Id, arg: Id },
    Timer(Id),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct RunFrame {
    ret: GuestPtr,
    deadline: f64,
    single: bool,
    kind: u8,
    did: bool,
    pending: Option<Pending>,
}

pub const RUN_VOID: u8 = 0;
pub const RUN_RESULT: u8 = 1;
pub const RUN_BOOL: u8 = 2;

fn continue_addr(m: &mut Machine) -> GuestPtr {
    if m.fw.foundation.runloop_continue == 0 {
        m.fw.foundation.runloop_continue = crate::dyld::host_fn_trampoline(m, "<run loop continue>", run_loop_continue);
    }
    m.fw.foundation.runloop_continue
}

pub fn secondary_enter(m: &mut Machine, limit: f64, single: bool, kind: u8) -> bool {
    if thread::is_main(m) || !m.guest_levels.is_empty() {
        return false;
    }
    let tid = thread::current_id(m);
    let ret = m.cpu.lr();
    m.fw.foundation.runloop_frames.entry(tid).or_default().push(RunFrame { ret, deadline: limit, single, kind, did: false, pending: None });
    secondary_step(m, tid);
    true
}

fn run_loop_continue(m: &mut Machine) {
    let tid = thread::current_id(m);
    secondary_step(m, tid);
}

fn top_frame(m: &mut Machine, tid: u32) -> &mut RunFrame {
    if m.fw.foundation.runloop_frames.get(&tid).is_none_or(|f| f.is_empty()) {
        m.crash("a background run loop resumed without an active run");
    }
    m.fw.foundation.runloop_frames.get_mut(&tid).and_then(|f| f.last_mut()).expect("run frame")
}

fn finish_pending(m: &mut Machine, p: Pending) {
    match p {
        Pending::Perform { seq, target, arg } => {
            m.fw.foundation.performs_running.retain(|x| *x != seq);
            objc::release(m, target);
            objc::release(m, arg);
        }
        Pending::Timer(t) => {
            set_firing(m, t, false);
            after_timer_fired(m, t);
            objc::release(m, t);
        }
    }
}

fn secondary_step(m: &mut Machine, tid: u32) {
    if let Some(p) = top_frame(m, tid).pending.take() {
        finish_pending(m, p);
        objc::pop_pool(m);
        top_frame(m, tid).did = true;
    }
    let now = m.now_seconds();
    let (deadline, single, did, kind) = {
        let f = top_frame(m, tid);
        (f.deadline, f.single, f.did, f.kind)
    };
    let stopped = m.fw.cf3.stopped_threads.remove(&tid);
    if (did && single) || now >= deadline || stopped {
        let f = m.fw.foundation.runloop_frames.get_mut(&tid).and_then(|f| f.pop()).expect("run frame");
        match kind {
            RUN_RESULT => m.cpu.set_reg(0, if did { 4 } else { 3 }),
            RUN_BOOL => m.cpu.set_reg(0, 1),
            _ => {}
        }
        m.cpu.set_pc_with_thumb(f.ret);
        return;
    }
    let timer = m
        .fw
        .foundation
        .timers
        .iter()
        .copied()
        .find(|t| m.objc.host::<TimerData>(*t).is_some_and(|d| d.valid && !d.firing && d.thread == tid && d.fire_at <= now));
    let call = if let Some(t) = timer {
        let (target, sel) = m.objc.host::<TimerData>(t).map(|d| (d.target, d.selector)).unwrap_or((NIL, 0));
        objc::retain(m, t);
        set_firing(m, t, true);
        Some((target, sel, t, Pending::Timer(t)))
    } else if let Some(i) = m.fw.foundation.performs.iter().position(|p| p.thread == tid && p.at <= now) {
        let p = m.fw.foundation.performs.remove(i);
        m.fw.foundation.performs_running.push(p.seq);
        Some((p.target, p.selector, p.arg, Pending::Perform { seq: p.seq, target: p.target, arg: p.arg }))
    } else {
        None
    };
    if let Some((target, sel, arg, pending)) = call {
        objc::push_pool(m);
        top_frame(m, tid).pending = Some(pending);
        let send = crate::dyld::resolve_symbol(m, "_objc_msgSend").unwrap_or_else(|e| m.crash(&e));
        let cont = continue_addr(m);
        m.cpu.set_reg(0, target);
        m.cpu.set_reg(1, sel);
        m.cpu.set_reg(2, arg);
        m.cpu.set_reg(14, cont);
        m.cpu.set_pc_with_thumb(send);
        return;
    }
    let cont = continue_addr(m);
    m.cpu.set_pc_with_thumb(cont);
    let next = next_thread_event(m, tid).unwrap_or(deadline).min(deadline);
    let wait = (next - now).clamp(0.0, 0.002);
    if !thread::block_current_for(m, Duration::from_secs_f64(wait)) {
        m.crash("a background run loop cannot wait inside a nested guest call");
    }
}

fn next_thread_event(m: &Machine, tid: u32) -> Option<f64> {
    let timers = m.fw.foundation.timers.iter().filter_map(|t| m.objc.host::<TimerData>(*t).filter(|d| d.valid && d.thread == tid).map(|d| d.fire_at));
    let performs = m.fw.foundation.performs.iter().filter(|p| p.thread == tid).map(|p| p.at);
    timers.chain(performs).reduce(f64::min)
}

fn secondary_run(m: &mut Machine, limit: f64, single: bool) -> Option<bool> {
    let tid = thread::current_id(m);
    let deadline = *m.fw.foundation.runloop_deadlines.entry(tid).or_insert(limit);
    loop {
        objc::push_pool(m);
        let did = run_thread_items(m, tid);
        objc::pop_pool(m);
        let now = m.now_seconds();
        if (did && single) || now >= deadline {
            m.fw.foundation.runloop_deadlines.remove(&tid);
            return Some(did);
        }
        let ready = move |m: &Machine| {
            let now = m.now_seconds();
            now >= deadline || thread_has_work(m, tid, now)
        };
        if !thread::wait_until_deadline(m, "a background run loop", ready, deadline.is_finite().then_some(deadline)) {
            return None;
        }
        if !thread::in_nested_call(m) {
            let pc = m.cpu.pc();
            m.cpu.set_pc_with_thumb(pc - 4);
            thread::block_current_for(m, Duration::ZERO);
            return None;
        }
    }
}

pub fn cancel_perform(m: &mut Machine, target: Id, which: Option<(Sel, Id)>) {
    let mut removed = Vec::new();
    m.fw.foundation.performs.retain(|p| {
        let hit = p.target == target && which.is_none_or(|(s, a)| p.selector == s && p.arg == a);
        if hit {
            removed.push((p.target, p.arg));
        }
        !hit
    });
    for (t, a) in removed {
        objc::release(m, t);
        objc::release(m, a);
    }
}

pub fn wait_host(m: &mut Machine, d: Duration) {
    wait_host_with(m, d, crate::clock::sleep);
}

pub fn wait_host_real(m: &mut Machine, d: Duration) {
    wait_host_with(m, d, std::thread::sleep);
}

fn wait_host_with(m: &mut Machine, d: Duration, nap: fn(Duration)) {
    if thread::block_current_for(m, d) {
        return;
    }
    let until = m.now_seconds() + d.as_secs_f64();
    let main = thread::is_main(m);
    if main {
        thread::note_wait(m, "a sleep or timed wait");
    }
    loop {
        crate::frameworks::audiounit::pump_audio_threads(m);
        thread::run_ready_threads(m);
        let now = m.now_seconds();
        if now >= until {
            break;
        }
        let next = thread::next_wake(m).map(|w| w.min(until)).unwrap_or(until);
        let left = (next - now).clamp(0.0, 0.002);
        if left > 0.0 {
            nap(Duration::from_secs_f64(left));
        }
    }
    if main {
        thread::end_wait(m);
    }
}

fn fire_timer(m: &mut Machine, t: Id) {
    let Some((target, sel, repeats, interval)) = m
        .objc
        .host::<TimerData>(t)
        .filter(|d| d.valid)
        .map(|d| (d.target, d.selector, d.repeats, d.interval))
    else {
        return;
    };
    objc::retain(m, t);
    set_firing(m, t, true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| msg_send(m, target, sel, &[t])));
    set_firing(m, t, false);
    if let Err(p) = r {
        std::panic::resume_unwind(p);
    }
    let _ = (repeats, interval);
    after_timer_fired(m, t);
    objc::release(m, t);
}

fn set_firing(m: &mut Machine, t: Id, on: bool) {
    if let Some(d) = m.objc.host_mut::<TimerData>(t) {
        d.firing = on;
    }
}

fn after_timer_fired(m: &mut Machine, t: Id) {
    let Some((repeats, interval)) = m.objc.host::<TimerData>(t).map(|d| (d.repeats, d.interval)) else {
        return;
    };
    let now = m.now_seconds();
    if let Some(d) = m.objc.host_mut::<TimerData>(t) {
        if repeats && d.valid {
            let step = interval.max(0.0001);
            d.fire_at += step;
            if d.fire_at < now {
                d.fire_at = now + step;
            }
        } else if d.valid {
            d.valid = false;
        }
    }
    let still_valid = m.objc.host::<TimerData>(t).is_some_and(|d| d.valid);
    if !still_valid {
        invalidate(m, t);
    }
}

fn invalidate(m: &mut Machine, t: Id) {
    let info = m.objc.host_mut::<TimerData>(t).map(|d| {
        let was = d.scheduled;
        d.valid = false;
        d.scheduled = false;
        (was, d.target, d.user_info)
    });
    if let Some((was, target, info)) = info {
        if let Some(d) = m.objc.host_mut::<TimerData>(t) {
            d.target = NIL;
            d.user_info = NIL;
        }
        objc::release(m, target);
        objc::release(m, info);
        if was {
            m.fw.foundation.timers.retain(|x| *x != t);
            objc::release(m, t);
        }
    }
}

pub fn run_due(m: &mut Machine) -> bool {
    let (main, threads) = run_due_parts(m);
    main || threads
}

const THREAD_ONLY_PUMP_GAP: Duration = Duration::from_millis(1);

fn pump_after(m: &mut Machine, main: bool, threads: bool) {
    let recent = m.last_host_pump.is_some_and(|t| t.elapsed() < THREAD_ONLY_PUMP_GAP);
    if main || !threads || !recent {
        crate::uikit::app::pump_host(m);
        m.last_host_pump = Some(std::time::Instant::now());
    }
}

fn run_due_parts(m: &mut Machine) -> (bool, bool) {
    let tid = thread::current_id(m);
    if !thread::is_main(m) {
        let did = run_thread_items(m, tid);
        super::undo::end_event(m, tid);
        return (did, false);
    }
    let mut did = run_thread_items(m, 0);
    let work_limit = m.fw.foundation.main_enqueued;
    while m.fw.foundation.main_executed < work_limit && !m.fw.foundation.main_queue.is_empty() {
        let w = m.fw.foundation.main_queue.remove(0);
        m.fw.foundation.main_executed += 1;
        match w {
            MainWork::Block(b) => {
                let invoke = m.mem().read_u32(b + 12);
                m.call_guest(invoke, &[b]);
                crate::libc::blocks::release_block(m, b);
            }
            MainWork::Function(f, ctx) => {
                m.call_guest(f, &[ctx]);
            }
            MainWork::GroupBlock(b, g) => {
                let invoke = m.mem().read_u32(b + 12);
                m.call_guest(invoke, &[b]);
                crate::libc::blocks::release_block(m, b);
                crate::libc::dispatch::group_leave(m, g);
            }
            MainWork::GroupFunction(f, ctx, g) => {
                m.call_guest(f, &[ctx]);
                crate::libc::dispatch::group_leave(m, g);
            }
            MainWork::BlockArgs(b, raw, keep) => {
                let invoke = m.mem().read_u32(b + 12);
                let mut all = vec![b];
                all.extend_from_slice(&raw);
                m.call_guest(invoke, &all);
                crate::libc::blocks::release_block(m, b);
                crate::foundation::util::release_all(m, &keep);
            }
            MainWork::Message(target, s, args, keep) => {
                objc::msg_send(m, target, s, &args);
                crate::foundation::util::release_all(m, &keep);
            }
            MainWork::BlockWith(b, args) => {
                let invoke = m.mem().read_u32(b + 12);
                let mut all = vec![b];
                all.extend_from_slice(&args);
                m.call_guest(invoke, &all);
                crate::libc::blocks::release_block(m, b);
                crate::foundation::util::release_all(m, &args);
            }
        }
        did = true;
    }
    crate::libc::dispatch::pump(m);
    super::ops::pump(m);
    super::io::pump(m);
    crate::net::pump(m);
    if crate::frameworks::cfsocket::pump(m) {
        did = true;
    }
    crate::frameworks::devices::pump(m);
    let threads = thread::run_ready_threads(m);
    super::undo::end_event(m, tid);
    let pending = std::mem::take(&mut m.fw.foundation.deferred_free);
    for p in pending {
        m.heap.free(p);
    }
    (did, threads)
}

pub fn next_event_time(m: &Machine) -> Option<f64> {
    let mut best: Option<f64> = None;
    for t in &m.fw.foundation.timers {
        if let Some(d) = m.objc.host::<TimerData>(*t).filter(|d| d.valid && d.thread == 0) {
            best = Some(best.map_or(d.fire_at, |b| b.min(d.fire_at)));
        }
    }
    for p in m.fw.foundation.performs.iter().filter(|p| p.thread == 0) {
        best = Some(best.map_or(p.at, |b| b.min(p.at)));
    }
    if !m.fw.foundation.main_queue.is_empty() {
        best = Some(m.now_seconds());
    }
    if let Some(t) = crate::libc::dispatch::next_deadline(m) {
        best = Some(best.map_or(t, |b| b.min(t)));
    }
    if let Some(t) = crate::uikit::displaylink::next_display_link_time(m) {
        best = Some(best.map_or(t, |b| b.min(t)));
    }
    if let Some(t) = crate::uikit::glkit::next_time(m) {
        best = Some(best.map_or(t, |b| b.min(t)));
    }
    if let Some(w) = thread::next_wake(m) {
        best = Some(best.map_or(w, |b| b.min(w)));
    }
    best
}

pub fn run_until(m: &mut Machine, limit: f64) {
    if !thread::is_main(m) {
        if secondary_enter(m, limit, false, RUN_VOID) {
            return;
        }
        secondary_run(m, limit, false);
        return;
    }
    loop {
        if m.guest_levels.is_empty() {
            crate::savestate::at_safe_point(m);
        }
        objc::push_pool(m);
        let p = m.phase_start();
        let (main, threads) = run_due_parts(m);
        m.phase_end(0, p);
        pump_after(m, main, threads);
        let did = main || threads;
        objc::pop_pool(m);
        let now = m.now_seconds();
        if now >= limit || m.fw.cf3.stopped_threads.remove(&0) {
            return;
        }
        if did {
            continue;
        }
        let next = next_event_time(m).unwrap_or(limit).min(limit);
        let wait = (next - now).clamp(0.0, 0.004);
        if wait > 0.0 {
            thread::note_wait(m, "its run loop (idle)");
            crate::diag::check_time_limit(m);
            let p = m.phase_start();
            crate::clock::sleep(Duration::from_secs_f64(wait));
            m.phase_end(6, p);
            thread::end_wait(m);
        }
    }
}

fn create_timer(m: &mut Machine, cls: Class, interval: f64, target: Id, s: Sel, info: Id, repeats: bool, schedule: bool) -> Id {
    if m.options.trace {
        let name = objc::sel_name(m, s);
        crate::libc::write_stderr(format!("[trace]   NSTimer interval={interval} selector={name} repeats={repeats}
").as_bytes());
    }
    let t = alloc_object(m, cls);
    let target = objc::retain(m, target);
    let info = objc::retain(m, info);
    let fire_at = m.now_seconds() + interval.max(0.0);
    m.objc.set_host(
        t,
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
    if schedule {
        add_timer(m, t);
    }
    autorelease(m, t)
}

pub fn add_timer(m: &mut Machine, t: Id) {
    let tid = thread::current_id(m);
    add_timer_on(m, t, tid);
}

pub fn add_timer_on(m: &mut Machine, t: Id, tid: u32) {
    if let Some(d) = m.objc.host_mut::<TimerData>(t) {
        if !d.scheduled {
            d.thread = tid;
        }
    }
    let ok = m.objc.host_mut::<TimerData>(t).map(|d| {
        let was = d.scheduled;
        d.scheduled = true;
        d.valid && !was
    });
    if ok == Some(true) {
        objc::retain(m, t);
        m.fw.foundation.timers.push(t);
    }
}

fn scheduled_timer(m: &mut Machine) {
    let (cls, _sel, interval, target, s, info, repeats): (Class, Sel, f64, Id, Sel, Id, bool) = m.args();
    let r = create_timer(m, cls, interval, target, s, info, repeats, true);
    m.ret_u32(r);
}

fn timer_with_interval(m: &mut Machine) {
    let (cls, _sel, interval, target, s, info, repeats): (Class, Sel, f64, Id, Sel, Id, bool) = m.args();
    let r = create_timer(m, cls, interval, target, s, info, repeats, false);
    m.ret_u32(r);
}

fn timer_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    invalidate(m, this);
}

fn timer_is_valid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TimerData>(this).is_some_and(|d| d.valid);
    m.ret_bool(r);
}

fn timer_fire(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((target, sel, repeats)) = m
        .objc
        .host::<TimerData>(this)
        .filter(|d| d.valid)
        .map(|d| (d.target, d.selector, d.repeats))
    else {
        return;
    };
    msg_send(m, target, sel, &[this]);
    if !repeats {
        invalidate(m, this);
    }
}

fn timer_user_info(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TimerData>(this).map(|d| d.user_info).unwrap_or(0);
    m.ret_u32(r);
}

fn timer_tolerance(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<TimerData>(this).map(|d| d.tolerance).unwrap_or(0.0);
    m.ret_f64(r);
}

fn timer_set_tolerance(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, f64) = m.args();
    if let Some(d) = m.objc.host_mut::<TimerData>(this) {
        d.tolerance = t.max(0.0);
    }
}

fn timer_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m
        .objc
        .host::<TimerData>(this)
        .map(|d| if d.repeats { d.interval } else { 0.0 })
        .unwrap_or(0.0);
    m.ret_f64(r);
}

fn timer_fire_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let at = m.objc.host::<TimerData>(this).map(|d| d.fire_at).unwrap_or(0.0);
    let abs = super::date::now_reference() + (at - m.now_seconds());
    let r = super::date::new_date(m, abs);
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn timer_set_fire_date(m: &mut Machine) {
    let (this, _sel, date): (Id, Sel, Id) = m.args();
    let abs = super::date::interval_of(m, date);
    let rel = abs - super::date::now_reference();
    let at = m.now_seconds() + rel;
    if let Some(d) = m.objc.host_mut::<TimerData>(this) {
        d.fire_at = at;
    }
}

fn timer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((t, i)) = m.objc.host::<TimerData>(this).map(|d| (d.target, d.user_info)) {
        objc::release(m, t);
        objc::release(m, i);
    }
    free_object(m, this);
}

fn singleton_runloop(m: &mut Machine, cls: Class) -> Id {
    if m.fw.foundation.main_runloop == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, RunLoopData { thread: 0 });
        m.fw.foundation.main_runloop = o;
    }
    m.fw.foundation.main_runloop
}

pub fn run_loop_for_thread(m: &mut Machine, tid: u32) -> Id {
    let cls = objc::class_named(m, "NSRunLoop");
    if tid == 0 {
        return singleton_runloop(m, cls);
    }
    if let Some(r) = m.fw.foundation.thread_runloops.get(&tid) {
        return *r;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, RunLoopData { thread: tid });
    m.fw.foundation.thread_runloops.insert(tid, o);
    o
}

fn runloop_thread(m: &Machine, rl: Id) -> u32 {
    m.objc.host::<RunLoopData>(rl).map(|r| r.thread).unwrap_or(0)
}

fn current_run_loop(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let tid = thread::current_id(m);
    let r = run_loop_for_thread(m, tid);
    m.ret_u32(r);
}

fn main_run_loop(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = singleton_runloop(m, cls);
    m.ret_u32(r);
}

fn add_timer_for_mode(m: &mut Machine) {
    let (this, _sel, timer, _mode): (Id, Sel, Id, Id) = m.args();
    let tid = runloop_thread(m, this);
    add_timer_on(m, timer, tid);
}

fn run_forever(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    run_until(m, f64::INFINITY);
}

fn perform_selector_target_argument(m: &mut Machine) {
    let (_this, _sel, s, target, arg, _order, _modes): (Id, Sel, Sel, Id, Id, u32, Id) = m.args();
    schedule_perform(m, target, s, arg, 0.0);
}

fn run_until_date(m: &mut Machine) {
    let (_this, _sel, date): (Id, Sel, Id) = m.args();
    let abs = super::date::interval_of(m, date);
    let limit = m.now_seconds() + (abs - super::date::now_reference());
    run_until(m, limit);
}

fn run_mode_before_date(m: &mut Machine) {
    let (_this, _sel, _mode, date): (Id, Sel, Id, Id) = m.args();
    let abs = super::date::interval_of(m, date);
    let limit = m.now_seconds() + (abs - super::date::now_reference()).max(0.0);
    if !thread::is_main(m) {
        if secondary_enter(m, limit, true, RUN_BOOL) {
            return;
        }
        if secondary_run(m, limit, true).is_some() {
            m.ret_bool(true);
        }
        return;
    }
    objc::push_pool(m);
    let mut did = run_due(m);
    crate::uikit::app::pump_host(m);
    objc::pop_pool(m);
    while !did && m.now_seconds() < limit {
        let next = next_event_time(m).unwrap_or(limit).min(limit);
        let wait = (next - m.now_seconds()).clamp(0.0, 0.004);
        crate::clock::sleep(Duration::from_secs_f64(wait));
        objc::push_pool(m);
        did = run_due(m);
        crate::uikit::app::pump_host(m);
        objc::pop_pool(m);
    }
    m.ret_bool(true);
}

fn current_mode(m: &mut Machine) {
    let r = super::string::get_or_constant(m, "kCFRunLoopDefaultMode");
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSTimer",
        superclass: Some("NSObject"),
        class_methods: &[
            (
                "scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:",
                scheduled_timer,
            ),
            ("timerWithTimeInterval:target:selector:userInfo:repeats:", timer_with_interval),
        ],
        instance_methods: &[
            ("invalidate", timer_invalidate),
            ("isValid", timer_is_valid),
            ("fire", timer_fire),
            ("userInfo", timer_user_info),
            ("timeInterval", timer_interval),
            ("tolerance", timer_tolerance),
            ("setTolerance:", timer_set_tolerance),
            ("fireDate", timer_fire_date),
            ("setFireDate:", timer_set_fire_date),
            ("dealloc", timer_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSRunLoop",
        superclass: Some("NSObject"),
        class_methods: &[
            ("currentRunLoop", current_run_loop),
            ("mainRunLoop", main_run_loop),
        ],
        instance_methods: &[
            ("addTimer:forMode:", add_timer_for_mode),
            ("run", run_forever),
            ("runUntilDate:", run_until_date),
            ("performSelector:target:argument:order:modes:", perform_selector_target_argument),
            ("runMode:beforeDate:", run_mode_before_date),
            ("acceptInputForMode:beforeDate:", run_mode_before_date),
            ("currentMode", current_mode),
        ],
    },
];

use super::blocks::{copy_block, release_block};
use crate::dyld::host_fn_trampoline;
use crate::foundation::runloop::MainWork;
use crate::{thread, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::{HashMap, VecDeque};

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Work {
    Block(GuestPtr),
    Function(GuestPtr, GuestPtr),
    GroupBlock(GuestPtr, GuestPtr),
    GroupFunction(GuestPtr, GuestPtr, GuestPtr),
    Barrier(Box<Work>),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Source {
    queue: GuestPtr,
    handler: GuestPtr,
    next_fire: Option<f64>,
    interval: Option<f64>,
    suspended: u32,
    cancelled: bool,
    refcount: u32,
    cancel_handler: GuestPtr,
    data: u32,
    descriptor: Option<(DescriptorEvent, i32)>,
    level: u32,
    #[serde(default)]
    vnode: Option<Vnode>,
    #[serde(default)]
    kind: Option<SourceType>,
    #[serde(default)]
    pending: u32,
    #[serde(default)]
    armed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum SourceType {
    DataAdd,
    DataOr,
    Signal,
    Proc,
    MachRecv,
    MachSend,
    MemoryPressure,
}

const NSIG: u32 = 32;
const PROC_EVENTS: u32 = 0x8000_0000 | 0x4000_0000 | 0x2000_0000 | 0x1000_0000 | 0x0800_0000;
const MACH_SEND_DEAD: u32 = 0x1;
const MEMORYPRESSURE_EVENTS: u32 = 0x1 | 0x2 | 0x4;

impl SourceType {
    fn accepts(self, handle: u32, mask: u32) -> bool {
        match self {
            SourceType::DataAdd | SourceType::DataOr => handle == 0 && mask == 0,
            SourceType::Signal => handle < NSIG && mask == 0,
            SourceType::Proc => mask & !PROC_EVENTS == 0,
            SourceType::MachRecv => mask == 0,
            SourceType::MachSend => mask & !MACH_SEND_DEAD == 0,
            SourceType::MemoryPressure => mask & !MEMORYPRESSURE_EVENTS == 0,
        }
    }
}

pub const VNODE_DELETE: u32 = 0x1;
const VNODE_WRITE: u32 = 0x2;
const VNODE_EXTEND: u32 = 0x4;
const VNODE_ATTRIB: u32 = 0x8;
const VNODE_LINK: u32 = 0x10;
pub const VNODE_RENAME: u32 = 0x20;
const VNODE_REVOKE: u32 = 0x40;
const VNODE_FUNLOCK: u32 = 0x100;
const VNODE_POLL: f64 = 0.05;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Snapshot {
    exists: bool,
    len: u64,
    modified: Option<std::time::SystemTime>,
    readonly: bool,
    entries: Option<Vec<String>>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Vnode {
    fd: i32,
    path: Option<std::path::PathBuf>,
    mask: u32,
    snapshot: Option<Snapshot>,
    pending: u32,
    polled: f64,
}

fn snapshot_of(m: &Machine, v: &Vnode) -> Option<Snapshot> {
    let meta = match &v.path {
        Some(p) => std::fs::metadata(p).ok(),
        None => match m.fw.libc.fds.get(&v.fd) {
            Some(super::posix::Fd::File(f)) => f.metadata().ok(),
            _ => None,
        },
    };
    let Some(meta) = meta else {
        return Some(Snapshot { exists: false, len: 0, modified: None, readonly: false, entries: None });
    };
    let entries = match (&v.path, meta.is_dir()) {
        (Some(p), true) => {
            let mut names: Vec<String> = crate::payload::read_dir(p).ok()?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            Some(names)
        }
        _ => None,
    };
    Some(Snapshot { exists: true, len: meta.len(), modified: meta.modified().ok(), readonly: meta.permissions().readonly(), entries })
}

fn snapshot_changes(old: &Snapshot, new: &Snapshot) -> u32 {
    if old.exists && !new.exists {
        return VNODE_DELETE;
    }
    let mut bits = 0;
    if new.len > old.len && new.entries.is_none() {
        bits |= VNODE_WRITE | VNODE_EXTEND;
    } else if new.len != old.len || new.modified != old.modified || new.entries != old.entries {
        bits |= VNODE_WRITE;
    }
    if new.readonly != old.readonly {
        bits |= VNODE_ATTRIB;
    }
    bits
}

pub fn vnode_event(m: &mut Machine, host: &std::path::Path, bits: u32, moved_to: Option<&std::path::Path>) {
    for v in m.fw.libc.dispatch.sources.values_mut().filter_map(|s| s.vnode.as_mut()) {
        if v.path.as_deref() == Some(host) {
            v.pending |= bits;
            if let Some(to) = moved_to {
                v.path = Some(to.to_path_buf());
            }
            if bits & VNODE_DELETE != 0 {
                v.snapshot = Some(Snapshot { exists: false, len: 0, modified: None, readonly: false, entries: None });
            }
        }
    }
}

fn poll_vnodes(m: &mut Machine) {
    let now = m.now_seconds();
    let watched: Vec<GuestPtr> = m
        .fw
        .libc
        .dispatch
        .sources
        .iter()
        .filter(|(_, x)| !x.cancelled && x.vnode.as_ref().is_some_and(|v| v.pending != 0 || now - v.polled >= VNODE_POLL))
        .map(|(s, _)| *s)
        .collect();
    for s in watched {
        let due = m.fw.libc.dispatch.sources.get(&s).and_then(|x| x.vnode.as_ref()).is_some_and(|v| now - v.polled >= VNODE_POLL && v.snapshot.as_ref().is_none_or(|o| o.exists));
        let snap = if due { m.fw.libc.dispatch.sources.get(&s).and_then(|x| x.vnode.as_ref()).and_then(|v| snapshot_of(m, v)) } else { None };
        let (q, h) = {
            let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) else { continue };
            let ready = x.suspended == 0 && x.handler != 0;
            let Some(v) = x.vnode.as_mut() else { continue };
            if due {
                v.polled = now;
            }
            if let Some(new) = snap {
                if let Some(old) = &v.snapshot {
                    v.pending |= snapshot_changes(old, &new);
                }
                v.snapshot = Some(new);
            }
            let fire = v.pending & v.mask;
            if !ready || fire == 0 {
                v.pending &= v.mask;
                continue;
            }
            v.pending = 0;
            x.data = fire;
            (x.queue, x.handler)
        };
        let b = copy_block(m, h);
        enqueue(m, q, Work::Block(b));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum DescriptorEvent {
    Read,
    Write,
}

fn descriptor_level(m: &Machine, event: DescriptorEvent, fd: i32) -> u32 {
    match event {
        DescriptorEvent::Read => super::loopback::queued_bytes(m, fd),
        DescriptorEvent::Write if super::loopback::is_udp4_fd(m, fd) => 65536,
        DescriptorEvent::Write => 0,
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Group {
    count: u32,
    refcount: u32,
    notify: Vec<(GuestPtr, Work)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Semaphore {
    value: i64,
    refcount: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Queue {
    pub label: String,
    pub serial: bool,
    pub main: bool,
    pub pending: VecDeque<Work>,
    pub worker: Option<u32>,
    pub refcount: u32,
    pub target: GuestPtr,
    pub running: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct DispatchState {
    pub queues: HashMap<GuestPtr, Queue>,
    pub thread_queue: HashMap<u32, GuestPtr>,
    pub done_trampoline: GuestPtr,
    pub main_queue: GuestPtr,
    pub globals: HashMap<i32, GuestPtr>,
    pub current_work: HashMap<u32, Work>,
    pub sync_waits: HashMap<u32, u64>,
    pub sources: HashMap<GuestPtr, Source>,
    pub groups: HashMap<GuestPtr, Group>,
    pub delayed: Vec<(f64, GuestPtr, Work)>,
    pub suspended: HashMap<GuestPtr, u32>,
    pub timer_type: GuestPtr,
    pub read_type: GuestPtr,
    pub write_type: GuestPtr,
    #[serde(default)]
    pub vnode_type: GuestPtr,
    pub group_waits: HashMap<u32, f64>,
    pub semaphores: HashMap<GuestPtr, Semaphore>,
    pub sema_waits: HashMap<u32, (GuestPtr, Option<f64>)>,
    pub specific: HashMap<(GuestPtr, GuestPtr), GuestPtr>,
    pub concurrent_attr: GuestPtr,
    #[serde(default)]
    pub serial_qos_attr: GuestPtr,
    pub contexts: HashMap<GuestPtr, GuestPtr>,
    pub finalizers: HashMap<GuestPtr, GuestPtr>,
    #[serde(default)]
    pub datas: HashMap<GuestPtr, super::dispatch_data::DispatchData>,
    #[serde(default)]
    pub data_symbols: HashMap<String, GuestPtr>,
    #[serde(default)]
    pub sync_trampoline: GuestPtr,
    #[serde(default)]
    pub sync_returns: HashMap<u32, Vec<(GuestPtr, Option<GuestPtr>)>>,
    #[serde(default)]
    pub idle_workers: Vec<u32>,
    #[serde(default)]
    pub source_types: HashMap<GuestPtr, SourceType>,
    #[serde(default)]
    pub source_fire: GuestPtr,
    #[serde(default)]
    pub source_done: GuestPtr,
    #[serde(default)]
    pub source_returns: HashMap<u32, Vec<(GuestPtr, GuestPtr, GuestPtr)>>,
}

fn tag(m: &mut Machine, p: GuestPtr, class: &str) {
    let Some(c) = m.objc.class_named(class) else {
        m.crash(&format!("dispatch object class {class} is not registered yet"));
    };
    m.mem_mut().write_u32(p, c);
}

fn new_queue(m: &mut Machine, label: &str, serial: bool, main: bool) -> GuestPtr {
    let q = m.alloc_static(64);
    m.mem_mut().fill(q, 0, 64);
    tag(m, q, "OS_dispatch_queue");
    m.fw.libc.dispatch.queues.insert(
        q,
        Queue {
            label: label.to_string(),
            serial,
            main,
            pending: VecDeque::new(),
            worker: None,
            refcount: 1,
            target: 0,
            running: 0,
        },
    );
    q
}

pub fn main_queue(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.main_queue == 0 {
        let q = new_queue(m, "com.apple.main-thread", true, true);
        m.fw.libc.dispatch.main_queue = q;
    }
    m.fw.libc.dispatch.main_queue
}

fn work_entry(m: &Machine, w: &Work) -> (GuestPtr, GuestPtr) {
    match w {
        Work::Block(b) | Work::GroupBlock(b, _) => (m.mem().read_u32(*b + 12), *b),
        Work::Function(f, ctx) | Work::GroupFunction(f, ctx, _) => (*f, *ctx),
        Work::Barrier(inner) => work_entry(m, inner),
    }
}

fn finish_work(m: &mut Machine, w: Work) {
    match w {
        Work::Block(b) => release_block(m, b),
        Work::GroupBlock(b, g) => {
            release_block(m, b);
            group_leave(m, g);
        }
        Work::GroupFunction(_, _, g) => group_leave(m, g),
        Work::Function(..) => {}
        Work::Barrier(inner) => finish_work(m, *inner),
    }
}

pub fn group_leave(m: &mut Machine, g: GuestPtr) {
    let ready = match m.fw.libc.dispatch.groups.get_mut(&g) {
        Some(x) => {
            x.count = x.count.saturating_sub(1);
            if x.count == 0 { std::mem::take(&mut x.notify) } else { Vec::new() }
        }
        None => Vec::new(),
    };
    for (q, w) in ready {
        enqueue(m, q, w);
    }
}

fn group_notify(m: &mut Machine) {
    let (g, q, block): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let b = copy_block(m, block);
    let now = match m.fw.libc.dispatch.groups.get_mut(&g) {
        Some(x) if x.count > 0 => {
            x.notify.push((q, Work::Block(b)));
            false
        }
        Some(_) => true,
        None => m.crash(&format!("dispatch_group_notify on invalid group {g:#x}")),
    };
    if now {
        enqueue(m, q, Work::Block(b));
    }
}

fn group_notify_f(m: &mut Machine) {
    let (g, q, ctx, f): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let now = match m.fw.libc.dispatch.groups.get_mut(&g) {
        Some(x) if x.count > 0 => {
            x.notify.push((q, Work::Function(f, ctx)));
            false
        }
        Some(_) => true,
        None => m.crash(&format!("dispatch_group_notify_f on invalid group {g:#x}")),
    };
    if now {
        enqueue(m, q, Work::Function(f, ctx));
    }
}

fn semaphore_create(m: &mut Machine) {
    let (value,): (i32,) = m.args();
    if value < 0 {
        m.ret_u32(0);
        return;
    }
    let sm = m.alloc_static(16);
    m.mem_mut().fill(sm, 0, 16);
    tag(m, sm, "OS_dispatch_semaphore");
    m.fw.libc.dispatch.semaphores.insert(sm, Semaphore { value: value as i64, refcount: 1 });
    m.ret_u32(sm);
}

fn semaphore_signal(m: &mut Machine) {
    let (sm,): (GuestPtr,) = m.args();
    match m.fw.libc.dispatch.semaphores.get_mut(&sm) {
        Some(x) => x.value += 1,
        None => m.crash(&format!("dispatch_semaphore_signal on invalid semaphore {sm:#x}")),
    }
    let woke = m.fw.libc.dispatch.sema_waits.values().any(|(s, _)| *s == sm);
    m.ret_u32(woke as u32);
}

fn semaphore_take(m: &mut Machine, sm: GuestPtr) -> bool {
    match m.fw.libc.dispatch.semaphores.get_mut(&sm) {
        Some(x) if x.value > 0 => {
            x.value -= 1;
            true
        }
        Some(_) => false,
        None => m.crash(&format!("dispatch_semaphore_wait on invalid semaphore {sm:#x}")),
    }
}

fn semaphore_wait(m: &mut Machine) {
    let (sm, timeout): (GuestPtr, u64) = m.args();
    let tid = thread::current_id(m);
    if semaphore_take(m, sm) {
        m.fw.libc.dispatch.sema_waits.remove(&tid);
        m.ret_u32(0);
        return;
    }
    let deadline = match m.fw.libc.dispatch.sema_waits.get(&tid) {
        Some((_, d)) => *d,
        None => time_to_secs(m, timeout),
    };
    m.fw.libc.dispatch.sema_waits.insert(tid, (sm, deadline));
    let ready = move |m: &Machine| m.fw.libc.dispatch.semaphores.get(&sm).is_none_or(|x| x.value > 0) || deadline.is_some_and(|d| m.now_seconds() >= d);
    if !thread::wait_until(m, "dispatch_semaphore_wait", ready) {
        return;
    }
    m.fw.libc.dispatch.sema_waits.remove(&tid);
    let r = if semaphore_take(m, sm) { 0 } else { 1 };
    m.ret_u32(r);
}

fn current_queue(m: &mut Machine) -> GuestPtr {
    let tid = thread::current_id(m);
    match m.fw.libc.dispatch.thread_queue.get(&tid) {
        Some(q) => *q,
        None if thread::is_main(m) => main_queue(m),
        None => 0,
    }
}

fn lookup_specific(m: &Machine, mut q: GuestPtr, key: GuestPtr) -> GuestPtr {
    for _ in 0..16 {
        if q == 0 {
            break;
        }
        if let Some(v) = m.fw.libc.dispatch.specific.get(&(q, key)) {
            return *v;
        }
        q = m.fw.libc.dispatch.queues.get(&q).map(|x| x.target).unwrap_or(0);
    }
    0
}

fn queue_set_specific(m: &mut Machine) {
    let (q, key, ctx, _dtor): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if key == 0 {
        return;
    }
    if ctx == 0 {
        m.fw.libc.dispatch.specific.remove(&(q, key));
    } else {
        m.fw.libc.dispatch.specific.insert((q, key), ctx);
    }
}

fn queue_get_specific(m: &mut Machine) {
    let (q, key): (GuestPtr, GuestPtr) = m.args();
    let r = m.fw.libc.dispatch.specific.get(&(q, key)).copied().unwrap_or(0);
    m.ret_u32(r);
}

fn get_specific(m: &mut Machine) {
    let (key,): (GuestPtr,) = m.args();
    let q = current_queue(m);
    let r = lookup_specific(m, q, key);
    m.ret_u32(r);
}

fn once_claim(m: &mut Machine, pred: GuestPtr) -> bool {
    let v = m.mem().read_u32(pred);
    if v == u32::MAX {
        return false;
    }
    let me = thread::current_id(m);
    if v != 0 && v - 1 != me {
        let owner = v - 1;
        let done = move |m: &Machine| m.mem().read_u32(pred) == u32::MAX;
        thread::wait_until_held(m, "dispatch_once while another thread runs its initializer", done, move |_| Some(owner));
        return false;
    }
    m.mem_mut().write_u32(pred, me + 1);
    true
}

fn dispatch_once_f(m: &mut Machine) {
    let (pred, ctx, f): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if !once_claim(m, pred) {
        return;
    }
    m.call_guest(f, &[ctx]);
    m.mem_mut().write_u32(pred, u32::MAX);
}

fn attr_object(m: &mut Machine) -> GuestPtr {
    let cls = crate::objc::class_named(m, "NSObject");
    let o = crate::objc::alloc_object(m, cls);
    crate::objc::raw_retain(m, o);
    o
}

fn serial_qos_attr(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.serial_qos_attr == 0 {
        let p = attr_object(m);
        m.fw.libc.dispatch.serial_qos_attr = p;
    }
    m.fw.libc.dispatch.serial_qos_attr
}

fn queue_attr_make_with_qos_class(m: &mut Machine) {
    let (attr, _qos, priority): (GuestPtr, u32, i32) = m.args();
    if !(-15..=0).contains(&priority) {
        m.ret_u32(0);
        return;
    }
    let concurrent = queue_attr_concurrent(m);
    let r = if attr == concurrent { concurrent } else { serial_qos_attr(m) };
    m.ret_u32(r);
}

fn queue_attr_concurrent(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.concurrent_attr == 0 {
        let p = attr_object(m);
        m.fw.libc.dispatch.concurrent_attr = p;
    }
    m.fw.libc.dispatch.concurrent_attr
}

fn source_get_data(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = m.fw.libc.dispatch.sources.get(&s).map(|x| x.data).unwrap_or(0);
    m.ret_u32(r);
}

fn source_set_cancel_handler(m: &mut Machine) {
    let (s, block): (GuestPtr, GuestPtr) = m.args();
    let b = if block == 0 { 0 } else { copy_block(m, block) };
    let old = m.fw.libc.dispatch.sources.get_mut(&s).map(|x| std::mem::replace(&mut x.cancel_handler, b));
    if let Some(o) = old {
        if o != 0 {
            release_block(m, o);
        }
    }
}

fn worker_done(m: &mut Machine) {
    let tid = thread::current_id(m);
    let Some(q) = m.fw.libc.dispatch.thread_queue.get(&tid).copied() else {
        thread::finish_current(m, 0);
        return;
    };
    let cur = m.fw.libc.dispatch.current_work.remove(&tid);
    if let Some(w) = cur {
        finish_work(m, w);
    }
    let suspended = m.fw.libc.dispatch.suspended.get(&q).copied().unwrap_or(0) > 0;
    let serial = m.fw.libc.dispatch.queues.get(&q).is_some_and(|x| x.serial);
    let next = if suspended {
        None
    } else if serial {
        m.fw.libc.dispatch.queues.get_mut(&q).and_then(|x| x.pending.pop_front())
    } else {
        concurrent_next(m, q)
    };
    match next {
        Some(w) => {
            let (entry, arg) = work_entry(m, &w);
            m.fw.libc.dispatch.current_work.insert(tid, w);
            m.cpu.set_reg(0, arg);
            let done = m.fw.libc.dispatch.done_trampoline;
            m.cpu.set_reg(14, done);
            m.cpu.set_pc_with_thumb(entry);
        }
        None => {
            if let Some(x) = m.fw.libc.dispatch.queues.get_mut(&q) {
                x.worker = None;
                x.running = x.running.saturating_sub(1);
            }
            m.fw.libc.dispatch.thread_queue.remove(&tid);
            park_worker(m, tid);
        }
    }
}

fn park_worker(m: &mut Machine, tid: u32) {
    if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid) {
        t.pooled = true;
        t.wake_at = None;
    }
    m.fw.libc.dispatch.idle_workers.push(tid);
    m.threads.yield_requested = true;
}

fn reuse_worker(m: &mut Machine, entry: GuestPtr, arg: GuestPtr) -> Option<u32> {
    let done = m.fw.libc.dispatch.done_trampoline;
    while let Some(tid) = m.fw.libc.dispatch.idle_workers.pop() {
        let Some(t) = m.threads.list.iter_mut().find(|t| t.id == tid && t.pooled && !t.finished) else {
            continue;
        };
        t.pooled = false;
        t.wake_at = None;
        t.state.regs = [0; 16];
        t.state.regs[0] = arg;
        t.state.regs[13] = (t.stack + t.stack_size - 64) & !15;
        t.state.regs[14] = done;
        t.state.regs[15] = entry & !1;
        t.state.cpsr = if entry & 1 != 0 { t.state.cpsr | appemulon_cpu::CPSR_THUMB } else { t.state.cpsr & !appemulon_cpu::CPSR_THUMB };
        m.threads.start_pending = true;
        if m.threads.current.is_some() {
            thread::block_current_for(m, std::time::Duration::ZERO);
        }
        return Some(tid);
    }
    None
}

fn barrier_waiting(m: &Machine, q: GuestPtr) -> bool {
    m.fw.libc.dispatch.queues.get(&q).is_some_and(|x| x.pending.iter().any(|w| matches!(w, Work::Barrier(_))))
}

fn barrier_running(m: &Machine, q: GuestPtr) -> bool {
    m.fw.libc.dispatch.thread_queue.iter().any(|(t, x)| *x == q && matches!(m.fw.libc.dispatch.current_work.get(t), Some(Work::Barrier(_))))
}

fn concurrent_next(m: &mut Machine, q: GuestPtr) -> Option<Work> {
    let x = m.fw.libc.dispatch.queues.get_mut(&q)?;
    if matches!(x.pending.front(), Some(Work::Barrier(_))) {
        return if x.running <= 1 { x.pending.pop_front() } else { None };
    }
    let first = x.pending.pop_front()?;
    let mut rest = Vec::new();
    while matches!(x.pending.front(), Some(w) if !matches!(w, Work::Barrier(_))) {
        rest.push(x.pending.pop_front().expect("pending work"));
    }
    for w in rest {
        start_worker(m, q, w);
    }
    Some(first)
}

fn main_work(w: Work) -> MainWork {
    match w {
        Work::Block(b) => MainWork::Block(b),
        Work::Function(f, c) => MainWork::Function(f, c),
        Work::GroupBlock(b, g) => MainWork::GroupBlock(b, g),
        Work::GroupFunction(f, c, g) => MainWork::GroupFunction(f, c, g),
        Work::Barrier(inner) => main_work(*inner),
    }
}

fn barrier_async(m: &mut Machine, q: GuestPtr, w: Work) {
    let concurrent = m.fw.libc.dispatch.queues.get(&q).is_some_and(|x| !x.serial && !x.main);
    enqueue(m, q, if concurrent { Work::Barrier(Box::new(w)) } else { w });
}

fn dispatch_barrier_async(m: &mut Machine) {
    let (q, block): (GuestPtr, GuestPtr) = m.args();
    let b = copy_block(m, block);
    barrier_async(m, q, Work::Block(b));
}

fn dispatch_barrier_async_f(m: &mut Machine) {
    let (q, ctx, f): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    barrier_async(m, q, Work::Function(f, ctx));
}

fn start_worker(m: &mut Machine, q: GuestPtr, w: Work) {
    if m.fw.libc.dispatch.done_trampoline == 0 {
        m.fw.libc.dispatch.done_trampoline = host_fn_trampoline(m, "<dispatch worker done>", worker_done);
    }
    let (entry, arg) = work_entry(m, &w);
    let id = match reuse_worker(m, entry, arg) {
        Some(id) => id,
        None => {
            let id = thread::spawn(m, entry, &[arg], 0);
            let done = m.fw.libc.dispatch.done_trampoline;
            if let Some(t) = m.threads.list.iter_mut().find(|t| t.id == id) {
                t.state.regs[14] = done;
                t.detached = true;
            }
            id
        }
    };
    m.fw.libc.dispatch.thread_queue.insert(id, q);
    m.fw.libc.dispatch.current_work.insert(id, w);
    if let Some(x) = m.fw.libc.dispatch.queues.get_mut(&q) {
        x.running += 1;
        if x.serial {
            x.worker = Some(id);
        }
    }
}

pub fn enqueue_function(m: &mut Machine, q: GuestPtr, f: GuestPtr, ctx: GuestPtr) {
    enqueue(m, q, Work::Function(f, ctx));
}

pub fn enqueue_block(m: &mut Machine, q: GuestPtr, b: GuestPtr) {
    enqueue(m, q, Work::Block(b));
}

fn enqueue(m: &mut Machine, q: GuestPtr, w: Work) {
    let Some(queue) = m.fw.libc.dispatch.queues.get(&q) else {
        m.crash(&format!("dispatch to invalid queue {q:#x}"));
    };
    if queue.main {
        push_main(m, main_work(w));
        return;
    }
    let suspended = m.fw.libc.dispatch.suspended.get(&q).copied().unwrap_or(0) > 0;
    let serial_busy = queue.serial && queue.worker.is_some();
    let busy = queue.running > 0;
    let held = !queue.serial && (barrier_waiting(m, q) || barrier_running(m, q) || (matches!(w, Work::Barrier(_)) && busy));
    if serial_busy || suspended || held {
        m.fw.libc.dispatch.queues.get_mut(&q).expect("queue").pending.push_back(w);
        return;
    }
    start_worker(m, q, w);
}

pub fn push_main(m: &mut Machine, w: MainWork) -> u64 {
    m.fw.foundation.main_queue.push(w);
    m.fw.foundation.main_enqueued += 1;
    m.fw.foundation.main_enqueued
}

pub fn new_serial_queue(m: &mut Machine, label: &str) -> GuestPtr {
    new_queue(m, label, true, false)
}

pub fn async_function(m: &mut Machine, q: GuestPtr, f: GuestPtr, ctx: GuestPtr) {
    enqueue(m, q, Work::Function(f, ctx));
}

pub fn async_block(m: &mut Machine, q: GuestPtr, block: GuestPtr) {
    let b = copy_block(m, block);
    enqueue(m, q, Work::Block(b));
}

fn dispatch_async(m: &mut Machine) {
    let (q, block): (GuestPtr, GuestPtr) = m.args();
    let b = copy_block(m, block);
    enqueue(m, q, Work::Block(b));
}

fn dispatch_async_f(m: &mut Machine) {
    let (q, ctx, f): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    enqueue(m, q, Work::Function(f, ctx));
}

fn dispatch_sync(m: &mut Machine) {
    sync_block(m, true);
}

fn sync_done(m: &mut Machine) {
    let tid = thread::current_id(m);
    let Some((lr, previous)) = m.fw.libc.dispatch.sync_returns.get_mut(&tid).and_then(|v| v.pop()) else {
        m.crash("dispatch_sync block returned without a pending dispatch_sync");
    };
    match previous {
        Some(p) => {
            m.fw.libc.dispatch.thread_queue.insert(tid, p);
        }
        None => {
            m.fw.libc.dispatch.thread_queue.remove(&tid);
        }
    }
    m.cpu.set_pc_with_thumb(lr);
}

fn sync_block(m: &mut Machine, may_return_to_guest: bool) {
    let (q, block): (GuestPtr, GuestPtr) = m.args();
    let main = m.fw.libc.dispatch.queues.get(&q).is_some_and(|x| x.main);
    if main && !thread::is_main(m) && m.guest_levels.is_empty() {
        let tid = thread::current_id(m);
        let seq = match m.fw.libc.dispatch.sync_waits.get(&tid).copied() {
            Some(seq) => seq,
            None => {
                let b = copy_block(m, block);
                let seq = push_main(m, MainWork::Block(b));
                m.fw.libc.dispatch.sync_waits.insert(tid, seq);
                seq
            }
        };
        if m.fw.foundation.main_executed >= seq {
            m.fw.libc.dispatch.sync_waits.remove(&tid);
            return;
        }
        m.rewind_host_call();
        thread::block_current_for(m, std::time::Duration::from_millis(1));
        thread::restore_svc_args(m);
        return;
    }
    let tid = thread::current_id(m);
    let previous = if main { None } else { Some(m.fw.libc.dispatch.thread_queue.insert(tid, q)) };
    let invoke = m.mem().read_u32(block + 12);
    if let Some(previous) = previous.filter(|_| may_return_to_guest && !thread::is_main(m)) {
        if m.fw.libc.dispatch.sync_trampoline == 0 {
            m.fw.libc.dispatch.sync_trampoline = host_fn_trampoline(m, "<dispatch_sync done>", sync_done);
        }
        let lr = m.cpu.lr();
        m.fw.libc.dispatch.sync_returns.entry(tid).or_default().push((lr, previous));
        let done = m.fw.libc.dispatch.sync_trampoline;
        m.cpu.set_reg(14, done);
        m.cpu.set_reg(0, block);
        m.cpu.set_pc_with_thumb(invoke);
        return;
    }
    m.call_guest(invoke, &[block]);
    match previous {
        Some(Some(p)) => {
            m.fw.libc.dispatch.thread_queue.insert(tid, p);
        }
        Some(None) => {
            m.fw.libc.dispatch.thread_queue.remove(&tid);
        }
        None => {}
    }
}

fn dispatch_barrier_sync(m: &mut Machine) {
    let (q, _block): (GuestPtr, GuestPtr) = m.args();
    let Some((ordered, active)) = m.fw.libc.dispatch.queues.get(&q).map(|x| (x.serial || x.main, x.running > 0 || !x.pending.is_empty())) else {
        m.crash(&format!("dispatch_barrier_sync to invalid queue {q:#x}"));
    };
    if ordered {
        dispatch_sync(m);
        return;
    }
    let tid = thread::current_id(m);
    if m.fw.libc.dispatch.thread_queue.get(&tid) == Some(&q) {
        m.crash("dispatch_barrier_sync called on the concurrent queue it is running on (deadlock)");
    }
    let busy = active || m.fw.libc.dispatch.suspended.get(&q).copied().unwrap_or(0) > 0;
    if busy {
        m.rewind_host_call();
        thread::block_current_for(m, std::time::Duration::from_millis(1));
        thread::restore_svc_args(m);
        return;
    }
    m.fw.libc.dispatch.suspended.insert(q, 1);
    sync_block(m, false);
    release_pending(m, q);
}

fn dispatch_debug(m: &mut Machine) {
    let (object, fmt, mut va): (GuestPtr, GuestPtr, crate::abi::VaList) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let text = super::printf::format(m, &f, &mut va, false);
    let line = format!("{object:#x}: {}\n", String::from_utf8_lossy(&text));
    super::write_stderr(line.as_bytes());
}

fn dispatch_once(m: &mut Machine) {
    let (pred, block): (GuestPtr, GuestPtr) = m.args();
    if !once_claim(m, pred) {
        return;
    }
    let invoke = m.mem().read_u32(block + 12);
    m.call_guest(invoke, &[block]);
    m.mem_mut().write_u32(pred, u32::MAX);
}

fn dispatch_get_global_queue(m: &mut Machine) {
    let (prio, _flags): (i32, u32) = m.args();
    if let Some(q) = m.fw.libc.dispatch.globals.get(&prio).copied() {
        m.ret_u32(q);
        return;
    }
    let label = match prio {
        2 => "com.apple.root.high-priority",
        -2 => "com.apple.root.low-priority",
        i32::MIN..=-3 => "com.apple.root.background-priority",
        _ => "com.apple.root.default-priority",
    };
    let q = new_queue(m, label, false, false);
    m.fw.libc.dispatch.globals.insert(prio, q);
    m.ret_u32(q);
}

fn dispatch_get_current_queue(m: &mut Machine) {
    let tid = thread::current_id(m);
    let r = match m.fw.libc.dispatch.thread_queue.get(&tid) {
        Some(q) => *q,
        None if thread::is_main(m) => main_queue(m),
        None => {
            let key = 0;
            match m.fw.libc.dispatch.globals.get(&key).copied() {
                Some(q) => q,
                None => {
                    let q = new_queue(m, "com.apple.root.default-priority", false, false);
                    m.fw.libc.dispatch.globals.insert(key, q);
                    q
                }
            }
        }
    };
    m.ret_u32(r);
}

fn dispatch_queue_create(m: &mut Machine) {
    let (label, attr): (GuestPtr, GuestPtr) = m.args();
    let l = if label == 0 { String::new() } else { m.mem().cstr(label) };
    let serial = attr == 0 || attr == m.fw.libc.dispatch.serial_qos_attr;
    let q = new_queue(m, &l, serial, false);
    m.ret_u32(q);
}

fn dispatch_retain(m: &mut Machine) {
    let (q,): (GuestPtr,) = m.args();
    retain_obj(m, q);
}

pub fn retain_obj(m: &mut Machine, q: GuestPtr) {
    if let Some(x) = m.fw.libc.dispatch.semaphores.get_mut(&q) {
        x.refcount += 1;
    }
    if let Some(x) = m.fw.libc.dispatch.queues.get_mut(&q) {
        x.refcount += 1;
    }
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&q) {
        x.refcount += 1;
    }
    if let Some(x) = m.fw.libc.dispatch.groups.get_mut(&q) {
        x.refcount += 1;
    }
    if let Some(x) = m.fw.libc.dispatch.datas.get_mut(&q) {
        x.refcount += 1;
    }
}

fn dispatch_release(m: &mut Machine) {
    let (q,): (GuestPtr,) = m.args();
    release_obj(m, q);
}

fn object_freed(m: &mut Machine, q: GuestPtr) {
    let ctx = m.fw.libc.dispatch.contexts.remove(&q).unwrap_or(0);
    if let Some(f) = m.fw.libc.dispatch.finalizers.remove(&q) {
        if f != 0 {
            push_main(m, MainWork::Function(f, ctx));
        }
    }
}

fn dispatch_set_context(m: &mut Machine) {
    let (obj, ctx): (GuestPtr, GuestPtr) = m.args();
    m.fw.libc.dispatch.contexts.insert(obj, ctx);
}

fn dispatch_get_context(m: &mut Machine) {
    let (obj,): (GuestPtr,) = m.args();
    let r = m.fw.libc.dispatch.contexts.get(&obj).copied().unwrap_or(0);
    m.ret_u32(r);
}

fn dispatch_set_finalizer_f(m: &mut Machine) {
    let (obj, f): (GuestPtr, GuestPtr) = m.args();
    m.fw.libc.dispatch.finalizers.insert(obj, f);
}

pub fn release_obj(m: &mut Machine, q: GuestPtr) {
    if let Some(x) = m.fw.libc.dispatch.datas.get_mut(&q) {
        x.refcount = x.refcount.saturating_sub(1);
        if x.refcount == 0 {
            super::dispatch_data::free_data(m, q);
            object_freed(m, q);
        }
        return;
    }
    if let Some(x) = m.fw.libc.dispatch.semaphores.get_mut(&q) {
        x.refcount = x.refcount.saturating_sub(1);
        if x.refcount == 0 {
            m.fw.libc.dispatch.semaphores.remove(&q);
            object_freed(m, q);
        }
        return;
    }
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&q) {
        x.refcount = x.refcount.saturating_sub(1);
        if x.refcount == 0 {
            if let Some(s) = m.fw.libc.dispatch.sources.remove(&q) {
                if s.handler != 0 {
                    release_block(m, s.handler);
                }
            }
            object_freed(m, q);
        }
        return;
    }
    if let Some(x) = m.fw.libc.dispatch.groups.get_mut(&q) {
        x.refcount = x.refcount.saturating_sub(1);
        if x.refcount == 0 {
            m.fw.libc.dispatch.groups.remove(&q);
            object_freed(m, q);
        }
        return;
    }
    let remove = match m.fw.libc.dispatch.queues.get_mut(&q) {
        Some(x) if !x.main && x.refcount <= 1 && x.pending.is_empty() && x.worker.is_none() => {
            !m.fw.libc.dispatch.globals.values().any(|g| *g == q)
        }
        Some(x) => {
            x.refcount = x.refcount.saturating_sub(1).max(1);
            false
        }
        None => false,
    };
    if remove {
        m.fw.libc.dispatch.queues.remove(&q);
        object_freed(m, q);
    }
}

fn dispatch_set_target_queue(m: &mut Machine) {
    let (q, target): (GuestPtr, GuestPtr) = m.args();
    if let Some(x) = m.fw.libc.dispatch.queues.get_mut(&q) {
        x.target = target;
    }
}

fn dispatch_queue_get_label(m: &mut Machine) {
    let (q,): (GuestPtr,) = m.args();
    let l = m.fw.libc.dispatch.queues.get(&q).map(|x| x.label.clone()).unwrap_or_default();
    let p = m.alloc_static_cstr(&l);
    m.ret_u32(p);
}

const FOREVER: u64 = u64::MAX;

fn time_to_secs(m: &Machine, t: u64) -> Option<f64> {
    if t == FOREVER {
        return None;
    }
    let st = t as i64;
    if st < 0 {
        let wall_ns = (-st) as f64;
        let now_wall = super::time::unix_now() * 1e9;
        Some(m.now_seconds() + (wall_ns - now_wall) / 1e9)
    } else if t == 0 {
        Some(m.now_seconds())
    } else {
        Some(t as f64 / 1e9)
    }
}

fn dispatch_time(m: &mut Machine) {
    let (when, delta): (u64, i64) = m.args();
    let r = if when == FOREVER {
        FOREVER
    } else {
        let st = when as i64;
        if st < 0 {
            (st - delta) as u64
        } else {
            let base = if when == 0 { (m.now_seconds() * 1e9) as i64 } else { st };
            (base + delta).max(1) as u64
        }
    };
    m.ret_u64(r);
}

fn dispatch_walltime(m: &mut Machine) {
    let (ts, delta): (GuestPtr, i64) = m.args();
    let base = if ts == 0 {
        (super::time::unix_now() * 1e9) as i64
    } else {
        m.mem().read_u32(ts) as i64 * 1_000_000_000 + m.mem().read_u32(ts + 4) as i64
    };
    m.ret_u64((-(base + delta)) as u64);
}

pub fn main_block_at(m: &mut Machine, at: f64, block: GuestPtr) {
    let q = main_queue(m);
    let b = copy_block(m, block);
    m.fw.libc.dispatch.delayed.push((at, q, Work::Block(b)));
}

fn dispatch_after(m: &mut Machine) {
    let (when, q, block): (u64, GuestPtr, GuestPtr) = m.args();
    let b = copy_block(m, block);
    match time_to_secs(m, when) {
        Some(t) => m.fw.libc.dispatch.delayed.push((t, q, Work::Block(b))),
        None => release_block(m, b),
    }
}

fn dispatch_after_f(m: &mut Machine) {
    let (when, q, ctx, f): (u64, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if let Some(t) = time_to_secs(m, when) {
        m.fw.libc.dispatch.delayed.push((t, q, Work::Function(f, ctx)));
    }
}

fn group_create(m: &mut Machine) {
    let g = m.alloc_static(16);
    m.mem_mut().fill(g, 0, 16);
    tag(m, g, "OS_dispatch_group");
    m.fw.libc.dispatch.groups.insert(g, Group { count: 0, refcount: 1, notify: Vec::new() });
    m.ret_u32(g);
}

fn group_enter(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    if let Some(x) = m.fw.libc.dispatch.groups.get_mut(&g) {
        x.count += 1;
    }
}

fn group_leave_fn(m: &mut Machine) {
    let (g,): (GuestPtr,) = m.args();
    group_leave(m, g);
}

fn group_async(m: &mut Machine) {
    let (g, q, block): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let b = copy_block(m, block);
    if let Some(x) = m.fw.libc.dispatch.groups.get_mut(&g) {
        x.count += 1;
    }
    enqueue(m, q, Work::GroupBlock(b, g));
}

fn group_async_f(m: &mut Machine) {
    let (g, q, ctx, f): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if let Some(x) = m.fw.libc.dispatch.groups.get_mut(&g) {
        x.count += 1;
    }
    enqueue(m, q, Work::GroupFunction(f, ctx, g));
}

fn group_wait(m: &mut Machine) {
    let (g, timeout): (GuestPtr, u64) = m.args();
    let tid = thread::current_id(m);
    let deadline = match m.fw.libc.dispatch.group_waits.get(&tid) {
        Some(d) => Some(*d),
        None => time_to_secs(m, timeout),
    };
    if let Some(d) = deadline {
        m.fw.libc.dispatch.group_waits.insert(tid, d);
    }
    let ready = move |m: &Machine| m.fw.libc.dispatch.groups.get(&g).is_none_or(|x| x.count == 0) || deadline.is_some_and(|d| m.now_seconds() >= d);
    if !thread::wait_until(m, "dispatch_group_wait", ready) {
        return;
    }
    m.fw.libc.dispatch.group_waits.remove(&tid);
    let done = m.fw.libc.dispatch.groups.get(&g).is_none_or(|x| x.count == 0);
    m.ret_u32(if done { 0 } else { 1 });
}

fn timer_type(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.timer_type == 0 {
        m.fw.libc.dispatch.timer_type = m.alloc_static(16);
    }
    m.fw.libc.dispatch.timer_type
}

fn read_type(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.read_type == 0 {
        m.fw.libc.dispatch.read_type = m.alloc_static(16);
    }
    m.fw.libc.dispatch.read_type
}

fn write_type(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.write_type == 0 {
        m.fw.libc.dispatch.write_type = m.alloc_static(16);
    }
    m.fw.libc.dispatch.write_type
}

fn vnode_type(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.dispatch.vnode_type == 0 {
        m.fw.libc.dispatch.vnode_type = m.alloc_static(16);
    }
    m.fw.libc.dispatch.vnode_type
}

fn source_type(m: &mut Machine, kind: SourceType) -> GuestPtr {
    if let Some(p) = m.fw.libc.dispatch.source_types.iter().find(|(_, k)| **k == kind).map(|(p, _)| *p) {
        return p;
    }
    let p = m.alloc_static(16);
    m.mem_mut().fill(p, 0, 16);
    m.fw.libc.dispatch.source_types.insert(p, kind);
    p
}

fn data_add_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::DataAdd)
}

fn data_or_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::DataOr)
}

fn signal_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::Signal)
}

fn proc_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::Proc)
}

fn mach_recv_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::MachRecv)
}

fn mach_send_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::MachSend)
}

fn memorypressure_type(m: &mut Machine) -> GuestPtr {
    source_type(m, SourceType::MemoryPressure)
}

fn source_create(m: &mut Machine) {
    let (ty, handle, mask, q): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let d = &m.fw.libc.dispatch;
    let mut vnode = None;
    let kind = if ty == 0 { None } else { d.source_types.get(&ty).copied() };
    let descriptor = if let Some(k) = kind {
        if !k.accepts(handle, mask) {
            m.ret_u32(0);
            return;
        }
        None
    } else if ty != 0 && ty == d.vnode_type {
        let fd = handle as i32;
        let valid = VNODE_DELETE | VNODE_WRITE | VNODE_EXTEND | VNODE_ATTRIB | VNODE_LINK | VNODE_RENAME | VNODE_REVOKE | VNODE_FUNLOCK;
        if mask & !valid != 0 || !m.fw.libc.fds.contains_key(&fd) {
            m.ret_u32(0);
            return;
        }
        let mut v = Vnode { fd, path: m.fw.libc.fd_paths.get(&fd).cloned(), mask, snapshot: None, pending: 0, polled: f64::NEG_INFINITY };
        v.snapshot = snapshot_of(m, &v);
        v.polled = m.now_seconds();
        vnode = Some(v);
        None
    } else if ty != 0 && ty == d.timer_type {
        None
    } else if ty != 0 && ty == d.read_type {
        Some((DescriptorEvent::Read, handle as i32))
    } else if ty != 0 && ty == d.write_type {
        Some((DescriptorEvent::Write, handle as i32))
    } else {
        m.crash(&format!("dispatch_source_create with {ty:#x}, which is not a dispatch source type"));
    };
    if let Some((_, fd)) = descriptor {
        if !m.fw.libc.fds.contains_key(&fd) {
            m.ret_u32(0);
            return;
        }
    }
    let q = if q == 0 {
        let key = 0;
        match m.fw.libc.dispatch.globals.get(&key).copied() {
            Some(g) => g,
            None => {
                let g = new_queue(m, "com.apple.root.default-priority", false, false);
                m.fw.libc.dispatch.globals.insert(key, g);
                g
            }
        }
    } else {
        q
    };
    let s = m.alloc_static(16);
    m.mem_mut().fill(s, 0, 16);
    tag(m, s, "OS_dispatch_source");
    m.fw.libc.dispatch.sources.insert(s, Source { queue: q, handler: 0, next_fire: None, interval: None, suspended: 1, cancelled: false, refcount: 1, cancel_handler: 0, data: 0, descriptor, level: 0, vnode, kind, pending: 0, armed: false });
    m.ret_u32(s);
}

pub fn is_timer_source(m: &Machine, s: GuestPtr) -> bool {
    m.fw.libc.dispatch.sources.get(&s).is_some_and(|x| x.descriptor.is_none() && x.vnode.is_none() && x.kind.is_none())
}

pub fn timer_next_fire(m: &Machine, s: GuestPtr) -> Option<f64> {
    m.fw.libc.dispatch.sources.get(&s).and_then(|x| x.next_fire)
}

pub fn set_one_shot_timer(m: &mut Machine, s: GuestPtr, at: Option<f64>) {
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) {
        x.next_fire = at;
        x.interval = None;
    }
}

fn source_set_timer(m: &mut Machine) {
    let (s, start, interval, _leeway): (GuestPtr, u64, u64, u64) = m.args();
    let first = time_to_secs(m, start);
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) {
        x.next_fire = first;
        x.interval = if interval == FOREVER { None } else { Some((interval as f64 / 1e9).max(0.0001)) };
    }
}

fn source_set_event_handler(m: &mut Machine) {
    let (s, block): (GuestPtr, GuestPtr) = m.args();
    let b = if block == 0 { 0 } else { copy_block(m, block) };
    let old = m.fw.libc.dispatch.sources.get_mut(&s).map(|x| std::mem::replace(&mut x.handler, b));
    if let Some(o) = old {
        if o != 0 {
            release_block(m, o);
        }
    }
}

fn source_cancel(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let fire = match m.fw.libc.dispatch.sources.get_mut(&s) {
        Some(x) if !x.cancelled => {
            x.cancelled = true;
            Some((x.queue, std::mem::replace(&mut x.cancel_handler, 0)))
        }
        _ => None,
    };
    if let Some((q, h)) = fire {
        if h != 0 {
            enqueue(m, q, Work::Block(h));
        }
    }
}

fn source_merge_data(m: &mut Machine) {
    let (s, value): (GuestPtr, u32) = m.args();
    let Some((kind, pending, cancelled)) = m.fw.libc.dispatch.sources.get(&s).map(|x| (x.kind, x.pending, x.cancelled)) else {
        m.crash(&format!("dispatch_source_merge_data called with {s:#x}, which is not a dispatch source"));
    };
    let merged = match kind {
        Some(SourceType::DataAdd) => pending.wrapping_add(value),
        Some(SourceType::DataOr) => pending | value,
        _ => m.crash("dispatch_source_merge_data called on a source that is not of type DATA_ADD or DATA_OR"),
    };
    if cancelled {
        return;
    }
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) {
        x.pending = merged;
    }
    arm_data_source(m, s);
}

fn arm_data_source(m: &mut Machine, s: GuestPtr) {
    let q = match m.fw.libc.dispatch.sources.get_mut(&s) {
        Some(x) if !x.armed && !x.cancelled && x.suspended == 0 && x.pending != 0 => {
            x.armed = true;
            x.queue
        }
        _ => return,
    };
    if m.fw.libc.dispatch.source_fire == 0 {
        m.fw.libc.dispatch.source_fire = host_fn_trampoline(m, "<dispatch data source event>", data_source_fire);
    }
    let fire = m.fw.libc.dispatch.source_fire;
    retain_obj(m, s);
    enqueue(m, q, Work::Function(fire, s));
}

fn data_source_fire(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let handler = match m.fw.libc.dispatch.sources.get_mut(&s) {
        Some(x) => {
            x.armed = false;
            if x.cancelled || x.suspended > 0 || x.pending == 0 {
                0
            } else {
                x.data = std::mem::take(&mut x.pending);
                x.handler
            }
        }
        None => 0,
    };
    if handler == 0 {
        release_obj(m, s);
        return;
    }
    if m.fw.libc.dispatch.source_done == 0 {
        m.fw.libc.dispatch.source_done = host_fn_trampoline(m, "<dispatch data source handler done>", data_source_done);
    }
    let b = copy_block(m, handler);
    let tid = thread::current_id(m);
    let lr = m.cpu.lr();
    m.fw.libc.dispatch.source_returns.entry(tid).or_default().push((lr, b, s));
    let done = m.fw.libc.dispatch.source_done;
    let invoke = m.mem().read_u32(b + 12);
    m.cpu.set_reg(14, done);
    m.cpu.set_reg(0, b);
    m.cpu.set_pc_with_thumb(invoke);
}

fn data_source_done(m: &mut Machine) {
    let tid = thread::current_id(m);
    let Some((lr, b, s)) = m.fw.libc.dispatch.source_returns.get_mut(&tid).and_then(|v| v.pop()) else {
        m.crash("dispatch data source handler returned without a pending event");
    };
    release_block(m, b);
    release_obj(m, s);
    m.cpu.set_pc_with_thumb(lr);
}

fn source_testcancel(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let Some(cancelled) = m.fw.libc.dispatch.sources.get(&s).map(|x| x.cancelled) else {
        m.crash(&format!("dispatch_source_testcancel called with {s:#x}, which is not a dispatch source"));
    };
    m.ret_i32(cancelled as i32);
}

fn dispatch_suspend(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&o) {
        x.suspended += 1;
        return;
    }
    *m.fw.libc.dispatch.suspended.entry(o).or_insert(0) += 1;
}

fn dispatch_resume(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&o) {
        if x.suspended == 0 {
            m.crash("dispatch_resume on a dispatch source that is not suspended (over-resume)");
        }
        x.suspended -= 1;
        if x.suspended == 0 {
            arm_data_source(m, o);
        }
        return;
    }
    let left = match m.fw.libc.dispatch.suspended.get_mut(&o) {
        Some(n) if *n > 0 => {
            *n -= 1;
            *n
        }
        _ => m.crash(&format!("dispatch_resume on object {o:#x} that is not suspended")),
    };
    if left == 0 {
        release_pending(m, o);
    }
}

fn release_pending(m: &mut Machine, o: GuestPtr) {
    m.fw.libc.dispatch.suspended.remove(&o);
    let pending: Vec<Work> = m.fw.libc.dispatch.queues.get_mut(&o).map(|x| x.pending.drain(..).collect()).unwrap_or_default();
    for w in pending {
        enqueue(m, o, w);
    }
}

pub fn pump(m: &mut Machine) {
    poll_vnodes(m);
    let now = m.now_seconds();
    let mut i = 0;
    while i < m.fw.libc.dispatch.delayed.len() {
        if m.fw.libc.dispatch.delayed[i].0 <= now {
            let (_, q, w) = m.fw.libc.dispatch.delayed.remove(i);
            enqueue(m, q, w);
        } else {
            i += 1;
        }
    }
    let due: Vec<GuestPtr> = m
        .fw
        .libc
        .dispatch
        .sources
        .iter()
        .filter(|(_, x)| !x.cancelled && x.suspended == 0 && x.handler != 0 && x.next_fire.is_some_and(|t| t <= now))
        .map(|(s, _)| *s)
        .collect();
    for s in due {
        let Some((q, h, interval, next)) = m.fw.libc.dispatch.sources.get(&s).map(|x| (x.queue, x.handler, x.interval, x.next_fire)) else { continue };
        let b = copy_block(m, h);
        let fires = match (interval, next) {
            (Some(iv), Some(t)) => ((now - t) / iv).floor().max(0.0) as u32 + 1,
            _ => 1,
        };
        if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) {
            x.data = fires;
        }
        enqueue(m, q, Work::Block(b));
        if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) {
            x.next_fire = match (interval, next) {
                (Some(iv), Some(t)) => Some(if t + iv < now { now + iv } else { t + iv }),
                _ => None,
            };
        }
    }
    let watched: Vec<(GuestPtr, DescriptorEvent, i32)> = m
        .fw
        .libc
        .dispatch
        .sources
        .iter()
        .filter(|(_, x)| !x.cancelled && x.suspended == 0 && x.handler != 0)
        .filter_map(|(s, x)| x.descriptor.map(|(e, fd)| (*s, e, fd)))
        .collect();
    for (s, event, fd) in watched {
        let level = descriptor_level(m, event, fd);
        let Some((q, h, previous)) = m.fw.libc.dispatch.sources.get(&s).map(|x| (x.queue, x.handler, x.level)) else { continue };
        if let Some(x) = m.fw.libc.dispatch.sources.get_mut(&s) {
            x.level = level;
            if level != 0 {
                x.data = level;
            }
        }
        if level != 0 && level != previous {
            let b = copy_block(m, h);
            enqueue(m, q, Work::Block(b));
        }
    }
}

pub fn next_deadline(m: &Machine) -> Option<f64> {
    let a = m.fw.libc.dispatch.delayed.iter().map(|d| d.0).fold(None, |b: Option<f64>, t| Some(b.map_or(t, |x| x.min(t))));
    let b = m.fw.libc.dispatch.sources.values().filter(|x| !x.cancelled && x.suspended == 0 && x.handler != 0).filter_map(|x| x.next_fire).fold(None, |b: Option<f64>, t| Some(b.map_or(t, |x| x.min(t))));
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    }
}

fn main_q_symbol(m: &mut Machine) -> GuestPtr {
    main_queue(m)
}

fn obj_retain(m: &mut Machine) {
    let (this, _sel): (GuestPtr, crate::objc::Sel) = m.args();
    retain_obj(m, this);
    m.ret_u32(this);
}

fn obj_release(m: &mut Machine) {
    let (this, _sel): (GuestPtr, crate::objc::Sel) = m.args();
    release_obj(m, this);
}

fn obj_autorelease(m: &mut Machine) {
    let (this, _sel): (GuestPtr, crate::objc::Sel) = m.args();
    crate::objc::raw_autorelease(m, this);
    m.ret_u32(this);
}

fn obj_retain_count(m: &mut Machine) {
    let (this, _sel): (GuestPtr, crate::objc::Sel) = m.args();
    let d = &m.fw.libc.dispatch;
    let r = d.queues.get(&this).map(|q| q.refcount).or_else(|| d.sources.get(&this).map(|s| s.refcount)).or_else(|| d.groups.get(&this).map(|g| g.refcount)).unwrap_or(1);
    m.ret_u32(r);
}

fn obj_dealloc(_m: &mut Machine) {}

pub const CLASSES: &[crate::objc::ClassTemplate] = &[
    crate::objc::ClassTemplate {
        name: "OS_dispatch_object",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("retain", obj_retain), ("release", obj_release), ("autorelease", obj_autorelease), ("retainCount", obj_retain_count), ("dealloc", obj_dealloc)],
    },
    crate::objc::ClassTemplate { name: "OS_dispatch_queue", superclass: Some("OS_dispatch_object"), class_methods: &[], instance_methods: &[] },
    crate::objc::ClassTemplate { name: "OS_dispatch_group", superclass: Some("OS_dispatch_object"), class_methods: &[], instance_methods: &[] },
    crate::objc::ClassTemplate { name: "OS_dispatch_source", superclass: Some("OS_dispatch_object"), class_methods: &[], instance_methods: &[] },
    crate::objc::ClassTemplate { name: "OS_dispatch_semaphore", superclass: Some("OS_dispatch_object"), class_methods: &[], instance_methods: &[] },
    crate::objc::ClassTemplate { name: "OS_dispatch_data", superclass: Some("OS_dispatch_object"), class_methods: &[], instance_methods: &[] },
];

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_dispatch_async", dispatch_async),
    ("_dispatch_barrier_async", dispatch_barrier_async),
    ("_dispatch_barrier_sync", dispatch_barrier_sync),
    ("_dispatch_barrier_async_f", dispatch_barrier_async_f),
    ("_dispatch_async_f", dispatch_async_f),
    ("_dispatch_sync", dispatch_sync),
    ("_dispatch_once", dispatch_once),
    ("_dispatch_debug", dispatch_debug),
    ("_dispatch_get_global_queue", dispatch_get_global_queue),
    ("_dispatch_get_current_queue", dispatch_get_current_queue),
    ("_dispatch_queue_create", dispatch_queue_create),
    ("_dispatch_queue_attr_make_with_qos_class", queue_attr_make_with_qos_class),
    ("_dispatch_retain", dispatch_retain),
    ("_dispatch_release", dispatch_release),
    ("_dispatch_set_context", dispatch_set_context),
    ("_dispatch_get_context", dispatch_get_context),
    ("_dispatch_set_finalizer_f", dispatch_set_finalizer_f),
    ("_dispatch_set_target_queue", dispatch_set_target_queue),
    ("_dispatch_queue_get_label", dispatch_queue_get_label),
    ("_dispatch_time", dispatch_time),
    ("_dispatch_walltime", dispatch_walltime),
    ("_dispatch_after", dispatch_after),
    ("_dispatch_after_f", dispatch_after_f),
    ("_dispatch_group_create", group_create),
    ("_dispatch_group_enter", group_enter),
    ("_dispatch_group_leave", group_leave_fn),
    ("_dispatch_group_async", group_async),
    ("_dispatch_group_async_f", group_async_f),
    ("_dispatch_group_wait", group_wait),
    ("_dispatch_source_create", source_create),
    ("_dispatch_source_set_timer", source_set_timer),
    ("_dispatch_source_set_event_handler", source_set_event_handler),
    ("_dispatch_source_cancel", source_cancel),
    ("_dispatch_source_testcancel", source_testcancel),
    ("_dispatch_suspend", dispatch_suspend),
    ("_dispatch_resume", dispatch_resume),
    ("_dispatch_group_notify", group_notify),
    ("_dispatch_group_notify_f", group_notify_f),
    ("_dispatch_semaphore_create", semaphore_create),
    ("_dispatch_semaphore_signal", semaphore_signal),
    ("_dispatch_semaphore_wait", semaphore_wait),
    ("_dispatch_queue_set_specific", queue_set_specific),
    ("_dispatch_queue_get_specific", queue_get_specific),
    ("_dispatch_get_specific", get_specific),
    ("_dispatch_once_f", dispatch_once_f),
    ("_dispatch_source_get_data", source_get_data),
    ("_dispatch_source_merge_data", source_merge_data),
    ("_dispatch_source_set_cancel_handler", source_set_cancel_handler),
];

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("__dispatch_main_q", main_q_symbol),
    ("__dispatch_source_type_timer", timer_type),
    ("__dispatch_source_type_read", read_type),
    ("__dispatch_source_type_write", write_type),
    ("__dispatch_source_type_vnode", vnode_type),
    ("__dispatch_source_type_data_add", data_add_type),
    ("__dispatch_source_type_data_or", data_or_type),
    ("__dispatch_source_type_signal", signal_type),
    ("__dispatch_source_type_proc", proc_type),
    ("__dispatch_source_type_mach_recv", mach_recv_type),
    ("__dispatch_source_type_mach_send", mach_send_type),
    ("__dispatch_source_type_memorypressure", memorypressure_type),
    ("__dispatch_queue_attr_concurrent", queue_attr_concurrent),
];

#[cfg(test)]
mod vnode_tests {
    use super::{snapshot_changes, Snapshot, VNODE_ATTRIB, VNODE_DELETE, VNODE_EXTEND, VNODE_WRITE};
    use std::time::{Duration, SystemTime};

    fn snap(len: u64, secs: u64, readonly: bool, entries: Option<&[&str]>) -> Snapshot {
        Snapshot { exists: true, len, modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)), readonly, entries: entries.map(|e| e.iter().map(|s| s.to_string()).collect()) }
    }

    #[test]
    fn classifies_file_and_directory_changes() {
        assert_eq!(snapshot_changes(&snap(4, 1, false, None), &snap(9, 2, false, None)), VNODE_WRITE | VNODE_EXTEND);
        assert_eq!(snapshot_changes(&snap(4, 1, false, None), &snap(4, 2, false, None)), VNODE_WRITE);
        assert_eq!(snapshot_changes(&snap(4, 1, false, None), &snap(4, 1, true, None)), VNODE_ATTRIB);
        assert_eq!(snapshot_changes(&snap(4, 1, false, None), &snap(4, 1, false, None)), 0);
        assert_eq!(snapshot_changes(&snap(0, 1, false, Some(&["a"])), &snap(0, 1, false, Some(&["a", "b"]))), VNODE_WRITE);
        let gone = Snapshot { exists: false, len: 0, modified: None, readonly: false, entries: None };
        assert_eq!(snapshot_changes(&snap(4, 1, false, None), &gone), VNODE_DELETE);
    }
}

#[cfg(test)]
mod pool_tests {
    use crate::dyld::host_fn_trampoline;
    use crate::testbench::Bench;
    use crate::{thread, Machine};
    use std::cell::RefCell;

    thread_local! {
        static RAN_ON: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }

    fn record(m: &mut Machine) {
        let tid = thread::current_id(m);
        RAN_ON.with(|r| r.borrow_mut().push(tid));
    }

    fn settle(b: &mut Bench, runs: usize) {
        for _ in 0..100 {
            if RAN_ON.with(|r| r.borrow().len()) >= runs && b.m.threads.list.iter().all(|t| t.pooled || t.finished) {
                return;
            }
            thread::run_ready_threads(&mut b.m);
        }
        panic!("dispatched work did not finish");
    }

    #[test]
    fn idle_workers_are_reused_for_later_work() {
        let mut b = Bench::new();
        RAN_ON.with(|r| r.borrow_mut().clear());
        let f = host_fn_trampoline(&mut b.m, "<test record>", record);
        let q = b.call_u32("_dispatch_get_global_queue", &[0, 0]);
        b.call_u32("_dispatch_async_f", &[q, 0, f]);
        settle(&mut b, 1);
        let first = RAN_ON.with(|r| r.borrow()[0]);
        assert!(b.m.threads.list.iter().any(|t| t.id == first && t.pooled && !t.finished));
        b.call_u32("_dispatch_async_f", &[q, 0, f]);
        settle(&mut b, 2);
        assert_eq!(RAN_ON.with(|r| r.borrow().clone()), vec![first, first]);
        assert_eq!(b.m.threads.list.iter().filter(|t| !t.finished).count(), 1);
    }
}

#[cfg(test)]
mod source_tests {
    use crate::dyld::{host_fn_trampoline, resolve_symbol};
    use crate::testbench::Bench;
    use crate::{thread, HostFn, Machine};
    use appemulon_cpu::GuestPtr;
    use std::cell::RefCell;

    const CANCELLED: u32 = u32::MAX;

    thread_local! {
        static SEEN: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }

    fn record_data(m: &mut Machine) {
        let (block,): (GuestPtr,) = m.args();
        let s = m.mem().read_u32(block + 20);
        let f = resolve_symbol(m, "_dispatch_source_get_data").unwrap_or_else(|e| panic!("get_data: {e}"));
        let d = m.call_guest(f, &[s]).0;
        SEEN.with(|v| v.borrow_mut().push(d));
    }

    fn record_cancel(_m: &mut Machine) {
        SEEN.with(|v| v.borrow_mut().push(CANCELLED));
    }

    fn block(b: &mut Bench, name: &'static str, f: HostFn, s: GuestPtr) -> GuestPtr {
        let invoke = host_fn_trampoline(&mut b.m, name, f);
        let desc = b.alloc(8);
        b.write(desc, &[0, 0, 0, 0, 24, 0, 0, 0]);
        let blk = b.alloc(24);
        let words = [0u32, 1 << 28, 0, invoke, desc, s];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.write(blk, &bytes);
        blk
    }

    fn data_sym(b: &mut Bench, sym: &str) -> GuestPtr {
        resolve_symbol(&mut b.m, sym).unwrap_or_else(|e| panic!("{sym}: {e}"))
    }

    fn seen() -> Vec<u32> {
        SEEN.with(|v| v.borrow().clone())
    }

    fn drain(b: &mut Bench) {
        crate::foundation::runloop::run_due(&mut b.m);
    }

    #[test]
    fn data_sources_coalesce_merged_values_until_the_handler_runs() {
        let mut b = Bench::new();
        SEEN.with(|v| v.borrow_mut().clear());
        let q = data_sym(&mut b, "__dispatch_main_q");
        let add = data_sym(&mut b, "__dispatch_source_type_data_add");
        assert_eq!(b.call_u32("_dispatch_source_create", &[add, 1, 0, q]), 0);
        assert_eq!(b.call_u32("_dispatch_source_create", &[add, 0, 1, q]), 0);
        let s = b.call_u32("_dispatch_source_create", &[add, 0, 0, q]);
        assert_ne!(s, 0);
        let h = block(&mut b, "<test data handler>", record_data, s);
        b.call_u32("_dispatch_source_set_event_handler", &[s, h]);
        b.call_u32("_dispatch_source_merge_data", &[s, 3]);
        b.call_u32("_dispatch_source_merge_data", &[s, 4]);
        drain(&mut b);
        assert!(seen().is_empty());
        b.call_u32("_dispatch_resume", &[s]);
        b.call_u32("_dispatch_source_merge_data", &[s, 5]);
        drain(&mut b);
        assert_eq!(seen(), vec![12]);
        b.call_u32("_dispatch_source_merge_data", &[s, 0]);
        drain(&mut b);
        assert_eq!(seen(), vec![12]);
        b.call_u32("_dispatch_source_merge_data", &[s, 1]);
        drain(&mut b);
        assert_eq!(seen(), vec![12, 1]);
        assert_eq!(b.call_u32("_dispatch_source_get_data", &[s]), 1);
        b.call_u32("_dispatch_source_cancel", &[s]);
        b.call_u32("_dispatch_source_merge_data", &[s, 9]);
        drain(&mut b);
        assert_eq!(seen(), vec![12, 1]);
        b.call_u32("_dispatch_release", &[s]);

        let or = data_sym(&mut b, "__dispatch_source_type_data_or");
        let s = b.call_u32("_dispatch_source_create", &[or, 0, 0, q]);
        let h = block(&mut b, "<test data handler>", record_data, s);
        b.call_u32("_dispatch_source_set_event_handler", &[s, h]);
        b.call_u32("_dispatch_resume", &[s]);
        b.call_u32("_dispatch_source_merge_data", &[s, 0x1]);
        b.call_u32("_dispatch_source_merge_data", &[s, 0x4]);
        b.call_u32("_dispatch_source_merge_data", &[s, 0x1]);
        drain(&mut b);
        assert_eq!(seen(), vec![12, 1, 0x5]);
    }

    #[test]
    fn data_source_handler_runs_on_a_worker_queue() {
        let mut b = Bench::new();
        SEEN.with(|v| v.borrow_mut().clear());
        let label = b.cstr("bench.source");
        let q = b.call_u32("_dispatch_queue_create", &[label, 0]);
        let add = data_sym(&mut b, "__dispatch_source_type_data_add");
        let s = b.call_u32("_dispatch_source_create", &[add, 0, 0, q]);
        let h = block(&mut b, "<test data handler>", record_data, s);
        b.call_u32("_dispatch_source_set_event_handler", &[s, h]);
        b.call_u32("_dispatch_resume", &[s]);
        b.call_u32("_dispatch_suspend", &[q]);
        b.call_u32("_dispatch_source_merge_data", &[s, 2]);
        b.call_u32("_dispatch_source_merge_data", &[s, 40]);
        b.call_u32("_dispatch_resume", &[q]);
        for _ in 0..100 {
            if !seen().is_empty() && b.m.threads.list.iter().all(|t| t.pooled || t.finished) {
                break;
            }
            thread::run_ready_threads(&mut b.m);
        }
        assert_eq!(seen(), vec![42]);
        assert!(b.m.fw.libc.dispatch.source_returns.values().all(|v| v.is_empty()));
    }

    #[test]
    fn system_event_sources_validate_arguments_and_only_run_their_cancel_handler() {
        let mut b = Bench::new();
        SEEN.with(|v| v.borrow_mut().clear());
        let q = data_sym(&mut b, "__dispatch_main_q");
        let cases = [
            ("__dispatch_source_type_signal", 30, 0, (32, 0)),
            ("__dispatch_source_type_proc", 1, 0x8000_0000, (1, 0x1)),
            ("__dispatch_source_type_mach_recv", 0x103, 0, (0x103, 0x1)),
            ("__dispatch_source_type_mach_send", 0x103, 0x1, (0x103, 0x4)),
            ("__dispatch_source_type_memorypressure", 0, 0x7, (0, 0x8)),
        ];
        for (sym, handle, mask, (bad_handle, bad_mask)) in cases {
            let ty = data_sym(&mut b, sym);
            assert_eq!(b.call_u32("_dispatch_source_create", &[ty, bad_handle, bad_mask, q]), 0, "{sym}");
            let s = b.call_u32("_dispatch_source_create", &[ty, handle, mask, q]);
            assert_ne!(s, 0, "{sym}");
            let h = block(&mut b, "<test data handler>", record_data, s);
            let c = block(&mut b, "<test cancel handler>", record_cancel, s);
            b.call_u32("_dispatch_source_set_event_handler", &[s, h]);
            b.call_u32("_dispatch_source_set_cancel_handler", &[s, c]);
            b.call_u32("_dispatch_resume", &[s]);
            super::pump(&mut b.m);
            drain(&mut b);
            assert!(seen().is_empty(), "{sym}");
            assert!(!super::is_timer_source(&b.m, s), "{sym}");
            assert_eq!(b.call_u32("_dispatch_source_testcancel", &[s]), 0);
            b.call_u32("_dispatch_source_cancel", &[s]);
            assert_eq!(b.call_u32("_dispatch_source_testcancel", &[s]), 1);
            drain(&mut b);
            assert_eq!(seen(), vec![CANCELLED], "{sym}");
            b.call_u32("_dispatch_release", &[s]);
            SEEN.with(|v| v.borrow_mut().clear());
        }
    }
}

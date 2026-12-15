use crate::dyld::host_fn_trampoline;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_send, ClassTemplate, Class, Id, Sel, NIL};
use crate::{thread, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct OpData {
    cancelled: bool,
    executing: bool,
    finished: bool,
    deps: Vec<Id>,
    completion: GuestPtr,
    priority: i32,
    target: Id,
    selector: Sel,
    arg: Id,
    invocation: Id,
    result: Id,
    blocks: Vec<GuestPtr>,
    queued: bool,
    block_args: Vec<u32>,
    keep: Vec<Id>,
    #[serde(default)]
    completing: bool,
    #[serde(default)]
    qos: Option<i32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct QueueData {
    ops: Vec<Id>,
    running: Vec<Id>,
    max: i32,
    suspended: bool,
    name: Id,
    main: bool,
    #[serde(default)]
    qos: Option<i32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    main_queue: Id,
    queues: Vec<Id>,
    returns: HashMap<u32, Vec<(GuestPtr, Id)>>,
    done_trampoline: GuestPtr,
    thread_queue: HashMap<u32, Id>,
    op_threads: HashMap<Id, Id>,
    steps: HashMap<u32, Vec<(GuestPtr, Id, usize)>>,
    step_trampoline: GuestPtr,
    waiting_adds: HashMap<u32, Vec<Id>>,
}

fn op(m: &mut Machine, this: Id) -> &mut OpData {
    if m.objc.host::<OpData>(this).is_none() {
        m.objc.set_host(this, OpData::default());
    }
    m.objc.host_mut::<OpData>(this).expect("operation")
}

fn queue(m: &mut Machine, this: Id) -> &mut QueueData {
    if m.objc.host::<QueueData>(this).is_none() {
        m.objc.set_host(this, QueueData { max: -1, ..Default::default() });
    }
    m.objc.host_mut::<QueueData>(this).expect("operation queue")
}

fn kvo(m: &mut Machine, this: Id, key: &str, will: bool) {
    let k = super::string::get_or_constant(m, key);
    msg(m, this, if will { "willChangeValueForKey:" } else { "didChangeValueForKey:" }, &[k]);
}

fn op_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    op(m, this);
    m.ret_u32(this);
}

fn op_is_finished(m: &Machine, o: Id) -> bool {
    m.objc.host::<OpData>(o).is_some_and(|d| d.finished)
}

fn finish_op(m: &mut Machine, this: Id) {
    kvo(m, this, "isExecuting", true);
    kvo(m, this, "isFinished", true);
    let completion = {
        let d = op(m, this);
        d.executing = false;
        d.finished = true;
        d.completing = d.completion != 0;
        std::mem::replace(&mut d.completion, 0)
    };
    kvo(m, this, "isExecuting", false);
    kvo(m, this, "isFinished", false);
    if completion != 0 {
        objc::retain(m, this);
        let invoke = m.mem().read_u32(completion + 12);
        m.call_guest(invoke, &[completion]);
        release_block(m, completion);
        op(m, this).completing = false;
        objc::release(m, this);
    }
}

fn op_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if op(m, this).finished || op(m, this).executing {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSOperation start]: operation is already executing or finished");
    }
    if op(m, this).cancelled {
        finish_op(m, this);
        return;
    }
    kvo(m, this, "isExecuting", true);
    op(m, this).executing = true;
    kvo(m, this, "isExecuting", false);
    if m.fw.foundation.ops.done_trampoline == 0 {
        m.fw.foundation.ops.done_trampoline = host_fn_trampoline(m, "<NSOperation main returned>", main_returned);
    }
    let tid = thread::current_id(m);
    let lr = m.cpu.lr();
    m.fw.foundation.ops.returns.entry(tid).or_default().push((lr, this));
    let done = m.fw.foundation.ops.done_trampoline;
    m.cpu.set_reg(14, done);
    let s = objc::sel(m, "main");
    super::thread::tail_send(m, this, s, &[]);
}

fn main_returned(m: &mut Machine) {
    let tid = thread::current_id(m);
    let Some((lr, this)) = m.fw.foundation.ops.returns.get_mut(&tid).and_then(|v| v.pop()) else {
        m.crash("NSOperation -main returned without a matching -start");
    };
    finish_op(m, this);
    m.cpu.set_pc_with_thumb(lr);
}

fn op_main(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (target, s, arg, inv, blocks) = {
        let d = op(m, this);
        (d.target, d.selector, d.arg, d.invocation, d.blocks.clone())
    };
    if inv != NIL {
        let s = objc::sel(m, "invoke");
        super::thread::tail_send(m, inv, s, &[]);
        return;
    }
    if target != NIL {
        super::thread::tail_send(m, target, s, &[arg]);
        return;
    }
    if blocks.is_empty() {
        return;
    }
    let args = op(m, this).block_args.clone();
    if !args.is_empty() {
        for (i, a) in args.iter().enumerate() {
            m.cpu.set_reg(1 + i, *a);
        }
        tail_block(m, blocks[0]);
        return;
    }
    if blocks.len() > 1 {
        if m.fw.foundation.ops.step_trampoline == 0 {
            m.fw.foundation.ops.step_trampoline = host_fn_trampoline(m, "<NSBlockOperation next block>", block_step);
        }
        let tid = thread::current_id(m);
        let lr = m.cpu.lr();
        m.fw.foundation.ops.steps.entry(tid).or_default().push((lr, this, 1));
        let step = m.fw.foundation.ops.step_trampoline;
        m.cpu.set_reg(14, step);
    }
    tail_block(m, blocks[0]);
}

fn tail_block(m: &mut Machine, b: GuestPtr) {
    let invoke = m.mem().read_u32(b + 12);
    m.cpu.set_reg(0, b);
    m.cpu.set_pc_with_thumb(invoke);
}

pub fn enqueue_block_call(m: &mut Machine, q: Id, block: GuestPtr, args: &[u32], keep: &[Id]) {
    if block == 0 {
        return;
    }
    if args.len() > 3 {
        m.crash("NSOperationQueue block call with more than three arguments");
    }
    let main = q == NIL || m.objc.host::<QueueData>(q).is_some_and(|d| d.main);
    if main {
        super::runloop::call_block_later_raw(m, block, args, keep);
        return;
    }
    let cls = objc::class_named(m, "NSBlockOperation");
    let o = alloc_object(m, cls);
    let nb = copy_block(m, block);
    for k in keep {
        objc::retain(m, *k);
    }
    let d = op(m, o);
    d.blocks.push(nb);
    d.block_args = args.to_vec();
    d.keep = keep.to_vec();
    enqueue(m, q, o);
    objc::release(m, o);
}

fn block_step(m: &mut Machine) {
    let tid = thread::current_id(m);
    let Some((lr, this, idx)) = m.fw.foundation.ops.steps.get_mut(&tid).and_then(|v| v.pop()) else {
        m.crash("NSBlockOperation block returned without a pending operation");
    };
    let blocks = op(m, this).blocks.clone();
    if idx >= blocks.len() {
        m.cpu.set_pc_with_thumb(lr);
        return;
    }
    if idx + 1 < blocks.len() {
        m.fw.foundation.ops.steps.entry(tid).or_default().push((lr, this, idx + 1));
        let step = m.fw.foundation.ops.step_trampoline;
        m.cpu.set_reg(14, step);
    } else {
        m.cpu.set_reg(14, lr);
    }
    tail_block(m, blocks[idx]);
}

fn op_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if !op(m, this).cancelled {
        kvo(m, this, "isCancelled", true);
        op(m, this).cancelled = true;
        kvo(m, this, "isCancelled", false);
    }
}

macro_rules! op_flag {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = op(m, this).$field;
            m.ret_bool(r);
        }
    };
}

op_flag!(op_is_cancelled, cancelled);
op_flag!(op_is_executing, executing);
op_flag!(op_finished, finished);

fn op_is_concurrent(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn deps_done(m: &mut Machine, this: Id) -> bool {
    let deps = op(m, this).deps.clone();
    deps.iter().all(|d| has_left_main(m, *d) && !m.objc.host::<OpData>(*d).is_some_and(|x| x.completing))
}

fn has_left_main(m: &mut Machine, o: Id) -> bool {
    !m.objc.host::<OpData>(o).is_some_and(|d| d.executing) && msg(m, o, "isFinished", &[]) & 0xff != 0
}

fn op_is_ready(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = deps_done(m, this);
    m.ret_bool(r);
}

fn op_add_dependency(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let d = objc::retain(m, d);
    op(m, this).deps.push(d);
}

fn op_remove_dependency(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let had = {
        let list = &mut op(m, this).deps;
        match list.iter().position(|x| *x == d) {
            Some(i) => {
                list.remove(i);
                true
            }
            None => false,
        }
    };
    if had {
        objc::release(m, d);
    }
}

fn op_dependencies(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let deps = op(m, this).deps.clone();
    let r = super::array::new_array_autoreleased(m, &deps);
    m.ret_u32(r);
}

fn op_priority(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = op(m, this).priority;
    m.ret_i32(r);
}

fn op_set_priority(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, i32) = m.args();
    op(m, this).priority = p;
}

fn op_completion(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = op(m, this).completion;
    m.ret_u32(r);
}

fn op_set_completion(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let nb = if b == 0 { 0 } else { copy_block(m, b) };
    let old = std::mem::replace(&mut op(m, this).completion, nb);
    if old != 0 {
        release_block(m, old);
    }
}

const QOS_DEFAULT: i32 = -1;
const QOS_USER_INTERACTIVE: i32 = 0x21;

fn op_qos(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = op(m, this).qos.unwrap_or(QOS_DEFAULT);
    m.ret_i32(r);
}

fn op_set_qos(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    op(m, this).qos = Some(v);
}

fn q_qos(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let q = queue(m, this);
    let r = q.qos.unwrap_or(if q.main { QOS_USER_INTERACTIVE } else { QOS_DEFAULT });
    m.ret_i32(r);
}

fn q_set_qos(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    let q = queue(m, this);
    if !q.main {
        q.qos = Some(v);
    }
}

fn op_wait(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    thread::wait_until(m, "an NSOperation", move |m| op_is_finished(m, this));
}

fn op_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<OpData>(this) {
        let objs: Vec<Id> = d.deps.iter().copied().chain(d.keep.iter().copied()).chain([d.target, d.arg, d.invocation, d.result]).collect();
        let blocks: Vec<GuestPtr> = d.blocks.iter().copied().chain([d.completion]).filter(|b| *b != 0).collect();
        crate::foundation::util::release_all(m, &objs);
        for b in blocks {
            release_block(m, b);
        }
    }
    free_object(m, this);
}

fn inv_init_target(m: &mut Machine) {
    let (this, _sel, target, s, arg): (Id, Sel, Id, Sel, Id) = m.args();
    let sig = msg(m, target, "methodSignatureForSelector:", &[s]);
    if sig == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    let inv = super::string::with_class(m, "NSInvocation", "invocationWithMethodSignature:", &[sig]);
    msg(m, inv, "setTarget:", &[target]);
    msg(m, inv, "setSelector:", &[s]);
    if msg(m, sig, "numberOfArguments", &[]) > 2 {
        let cell = m.heap.alloc(4);
        m.mem_mut().write_u32(cell, arg);
        msg(m, inv, "setArgument:atIndex:", &[cell, 2]);
        m.heap.free(cell);
    }
    msg(m, inv, "retainArguments", &[]);
    let inv = objc::retain(m, inv);
    op(m, this).invocation = inv;
    m.ret_u32(this);
}

fn inv_init_invocation(m: &mut Machine) {
    let (this, _sel, inv): (Id, Sel, Id) = m.args();
    let inv = objc::retain(m, inv);
    msg(m, inv, "retainArguments", &[]);
    op(m, this).invocation = inv;
    m.ret_u32(this);
}

fn inv_invocation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = op(m, this).invocation;
    m.ret_u32(r);
}

fn inv_result(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let inv = op(m, this).invocation;
    if inv == NIL || op(m, this).cancelled {
        m.ret_u32(NIL);
        return;
    }
    let sig = msg(m, inv, "methodSignature", &[]);
    let t = msg(m, sig, "methodReturnType", &[]);
    let ty = m.mem().cstr(t);
    let len = msg(m, sig, "methodReturnLength", &[]).max(4);
    let buf = m.heap.alloc(len);
    msg(m, inv, "getReturnValue:", &[buf]);
    let lo = m.mem().read_u32(buf);
    let wide = if len >= 8 { m.mem().read_u64(buf) } else { lo as u64 };
    m.heap.free(buf);
    let kind = ty.trim_start_matches(['r', 'n', 'N', 'o', 'O', 'R', 'V']).chars().next().unwrap_or('v');
    let r = match kind {
        '@' | '#' => lo,
        'v' => objc::raise_exception(m, "NSInvocationOperationVoidResultException", "-[NSInvocationOperation result]: void result"),
        'f' => super::number::new_number_autoreleased(m, super::number::NumberData::Float(f32::from_bits(lo))),
        'd' => super::number::new_number_autoreleased(m, super::number::NumberData::Double(f64::from_bits(wide))),
        'q' => super::number::new_number_autoreleased(m, super::number::NumberData::Int(wide as i64)),
        'Q' => super::number::new_number_autoreleased(m, super::number::NumberData::UInt(wide)),
        'c' | 'B' => super::number::new_number_autoreleased(m, super::number::NumberData::Int(lo as u8 as i8 as i64)),
        'C' | 'I' | 'L' | 'S' => super::number::new_number_autoreleased(m, super::number::NumberData::UInt(lo as u64)),
        's' => super::number::new_number_autoreleased(m, super::number::NumberData::Int(lo as u16 as i16 as i64)),
        'i' | 'l' => super::number::new_number_autoreleased(m, super::number::NumberData::Int(lo as i32 as i64)),
        other => m.crash(&format!("-[NSInvocationOperation result] for return type '{other}' is not implemented yet")),
    };
    m.ret_u32(r);
}

fn block_op_with(m: &mut Machine) {
    let (cls, _sel, b): (Class, Sel, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let nb = copy_block(m, b);
    op(m, o).blocks.push(nb);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn block_op_add(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let nb = copy_block(m, b);
    op(m, this).blocks.push(nb);
}

fn block_op_blocks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = op(m, this).blocks.clone();
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn q_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    queue(m, this);
    m.fw.foundation.ops.queues.push(this);
    m.ret_u32(this);
}

fn q_main(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.ops.main_queue == NIL {
        let q = alloc_object(m, cls);
        m.objc.refcounts.remove(&q);
        queue(m, q).main = true;
        queue(m, q).max = 1;
        m.fw.foundation.ops.main_queue = q;
        m.fw.foundation.ops.queues.push(q);
    }
    let r = m.fw.foundation.ops.main_queue;
    m.ret_u32(r);
}

fn q_current(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if thread::is_main(m) {
        let s = objc::sel(m, "mainQueue");
        let (r, _) = msg_send(m, cls, s, &[]);
        m.ret_u32(r);
        return;
    }
    let tid = thread::current_id(m);
    let r = m.fw.foundation.ops.thread_queue.get(&tid).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn enqueue(m: &mut Machine, q: Id, o: Id) {
    if op(m, o).queued || op(m, o).finished || op(m, o).executing {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSOperationQueue addOperation:]: operation is finished, is executing, or is already in a queue");
    }
    op(m, o).queued = true;
    let o = objc::retain(m, o);
    queue(m, q).ops.push(o);
    if thread::is_main(m) && !queue(m, q).main && live_queue(m, q) {
        objc::retain(m, q);
        start_ready(m, q);
        objc::release(m, q);
    }
}

fn q_add(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    enqueue(m, this, o);
}

fn q_add_block(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let cls = objc::class_named(m, "NSBlockOperation");
    let o = alloc_object(m, cls);
    let nb = copy_block(m, b);
    op(m, o).blocks.push(nb);
    enqueue(m, this, o);
    objc::release(m, o);
}

fn q_add_many(m: &mut Machine) {
    let (this, _sel, list, wait): (Id, Sel, Id, bool) = m.args();
    let items = super::array::items_of(m, list);
    let tid = thread::current_id(m);
    if m.fw.foundation.ops.waiting_adds.get(&tid) != Some(&items) {
        for o in &items {
            enqueue(m, this, *o);
        }
    }
    if wait {
        let pending = items.clone();
        if thread::wait_until(m, "NSOperationQueue operations", move |m| pending.iter().all(|o| op_is_finished(m, *o))) {
            m.fw.foundation.ops.waiting_adds.remove(&tid);
        } else {
            m.fw.foundation.ops.waiting_adds.insert(tid, items);
        }
    }
}

fn q_operations(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = queue(m, this).ops.clone();
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn q_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = queue(m, this).ops.len() as u32;
    m.ret_u32(r);
}

fn q_max(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = queue(m, this).max;
    m.ret_i32(r);
}

fn q_set_max(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    if !queue(m, this).main {
        queue(m, this).max = v;
    }
}

fn q_suspended(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = queue(m, this).suspended;
    m.ret_bool(r);
}

fn q_set_suspended(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    queue(m, this).suspended = v;
}

fn q_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = queue(m, this).name;
    m.ret_u32(r);
}

fn q_set_name(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    let n = msg(m, n, "copy", &[]);
    let old = std::mem::replace(&mut queue(m, this).name, n);
    objc::release(m, old);
}

fn q_cancel_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = queue(m, this).ops.clone();
    for o in list {
        msg(m, o, "cancel", &[]);
    }
}

fn q_wait_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if thread::is_main(m) && queue(m, this).main {
        return;
    }
    thread::wait_until(m, "NSOperationQueue operations", move |m| m.objc.host::<QueueData>(this).is_none_or(|q| q.ops.is_empty()));
}

fn q_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.foundation.ops.queues.retain(|q| *q != this);
    if let Some(d) = m.objc.host::<QueueData>(this) {
        let mut all = d.ops.clone();
        all.push(d.name);
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn live_queue(m: &Machine, q: Id) -> bool {
    m.fw.foundation.ops.queues.contains(&q) && m.objc.host::<QueueData>(q).is_some()
}

fn reap(m: &mut Machine, q: Id) {
    let running = match m.objc.host::<QueueData>(q) {
        Some(d) => d.running.clone(),
        None => return,
    };
    for o in running {
        if !has_left_main(m, o) {
            continue;
        }
        let in_list = match m.objc.host_mut::<QueueData>(q) {
            Some(d) => {
                d.running.retain(|x| *x != o);
                let had = d.ops.contains(&o);
                d.ops.retain(|x| *x != o);
                had
            }
            None => false,
        };
        m.fw.foundation.ops.op_threads.remove(&o);
        objc::release(m, o);
        if in_list {
            objc::release(m, o);
        }
        objc::release(m, q);
        if !live_queue(m, q) {
            return;
        }
    }
}

pub fn pump(m: &mut Machine) {
    pump_queues(m, true);
}

pub fn pump_background(m: &mut Machine) {
    pump_queues(m, false);
}

fn pump_queues(m: &mut Machine, with_main: bool) {
    if !thread::is_main(m) {
        return;
    }
    let queues = m.fw.foundation.ops.queues.clone();
    for q in queues {
        if !live_queue(m, q) {
            continue;
        }
        if !with_main && m.objc.host::<QueueData>(q).is_some_and(|d| d.main) {
            continue;
        }
        objc::retain(m, q);
        reap(m, q);
        if live_queue(m, q) {
            start_ready(m, q);
        }
        objc::release(m, q);
    }
}

fn start_ready(m: &mut Machine, q: Id) {
    let Some((ops, running, max, suspended, main)) = m.objc.host::<QueueData>(q).map(|d| (d.ops.clone(), d.running.clone(), d.max, d.suspended, d.main)) else {
        return;
    };
    if suspended {
        return;
    }
    let limit = if max < 0 { 8 } else { max.max(1) as usize };
    if running.len() >= limit {
        return;
    }
    let mut candidates: Vec<(i32, usize, Id)> = Vec::new();
    for (i, o) in ops.iter().enumerate() {
        if running.contains(o) {
            continue;
        }
        if msg(m, *o, "isReady", &[]) & 0xff == 0 {
            continue;
        }
        let p = op(m, *o).priority;
        candidates.push((-p, i, *o));
    }
    candidates.sort();
    for (_, _, o) in candidates.into_iter().take(limit - running.len()) {
        if !live_queue(m, q) {
            return;
        }
        objc::retain(m, o);
        objc::retain(m, q);
        queue(m, q).running.push(o);
        let s = objc::sel(m, "start");
        if main {
            msg_send(m, o, s, &[]);
        } else {
            let ns = super::thread::spawn_selector_returning(m, o, s, NIL);
            if let Some(tid) = thread::tid_of_nsthread(m, ns) {
                m.fw.foundation.ops.thread_queue.insert(tid, q);
            }
            m.fw.foundation.ops.op_threads.insert(o, ns);
        }
    }
}

const OP_METHODS: &[(&str, crate::HostFn)] = &[
    ("init", op_init),
    ("start", op_start),
    ("main", op_main),
    ("cancel", op_cancel),
    ("isCancelled", op_is_cancelled),
    ("isExecuting", op_is_executing),
    ("isFinished", op_finished),
    ("isConcurrent", op_is_concurrent),
    ("isReady", op_is_ready),
    ("addDependency:", op_add_dependency),
    ("removeDependency:", op_remove_dependency),
    ("dependencies", op_dependencies),
    ("queuePriority", op_priority),
    ("setQueuePriority:", op_set_priority),
    ("completionBlock", op_completion),
    ("setCompletionBlock:", op_set_completion),
    ("qualityOfService", op_qos),
    ("setQualityOfService:", op_set_qos),
    ("waitUntilFinished", op_wait),
    ("dealloc", op_dealloc),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "NSOperation", superclass: Some("NSObject"), class_methods: &[], instance_methods: OP_METHODS },
    ClassTemplate {
        name: "NSInvocationOperation",
        superclass: Some("NSOperation"),
        class_methods: &[],
        instance_methods: &[
            ("initWithTarget:selector:object:", inv_init_target),
            ("initWithInvocation:", inv_init_invocation),
            ("invocation", inv_invocation),
            ("result", inv_result),
        ],
    },
    ClassTemplate {
        name: "NSBlockOperation",
        superclass: Some("NSOperation"),
        class_methods: &[("blockOperationWithBlock:", block_op_with)],
        instance_methods: &[("addExecutionBlock:", block_op_add), ("executionBlocks", block_op_blocks)],
    },
    ClassTemplate {
        name: "NSOperationQueue",
        superclass: Some("NSObject"),
        class_methods: &[("mainQueue", q_main), ("currentQueue", q_current)],
        instance_methods: &[
            ("init", q_init),
            ("addOperation:", q_add),
            ("addOperationWithBlock:", q_add_block),
            ("addOperations:waitUntilFinished:", q_add_many),
            ("operations", q_operations),
            ("operationCount", q_count),
            ("maxConcurrentOperationCount", q_max),
            ("setMaxConcurrentOperationCount:", q_set_max),
            ("isSuspended", q_suspended),
            ("setSuspended:", q_set_suspended),
            ("name", q_name),
            ("setName:", q_set_name),
            ("qualityOfService", q_qos),
            ("setQualityOfService:", q_set_qos),
            ("cancelAllOperations", q_cancel_all),
            ("waitUntilAllOperationsAreFinished", q_wait_all),
            ("dealloc", q_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn flag_block(b: &mut Bench) -> u32 {
        let code = b.bytes(&[0x01, 0x21, 0x41, 0x61, 0x70, 0x47]);
        let desc = b.alloc(8);
        b.write(desc, &[0, 0, 0, 0, 24, 0, 0, 0]);
        let block = b.alloc(24);
        let words = [0u32, 1 << 28, 0, code | 1, desc, 0];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.write(block, &bytes);
        block
    }

    #[test]
    fn completion_block_runs_as_the_operation_finishes() {
        let mut b = Bench::new();
        let block = flag_block(&mut b);
        let op = b.class_msg("NSOperation", "alloc", &[]);
        let op = b.msg(op, "init", &[]);
        let dependent = b.class_msg("NSOperation", "alloc", &[]);
        let dependent = b.msg(dependent, "init", &[]);
        b.msg(dependent, "addDependency:", &[op]);
        b.msg(op, "setCompletionBlock:", &[block]);
        assert_eq!(b.msg(dependent, "isReady", &[]) & 0xff, 0);
        b.msg(op, "start", &[]);
        assert_eq!(b.read_u32(block + 20), 1);
        assert_eq!(b.msg(op, "isFinished", &[]) & 0xff, 1);
        assert_eq!(b.msg(dependent, "isReady", &[]) & 0xff, 1);
    }

    fn record_dependent_readiness(m: &mut Machine) {
        let (this, _sel): (Id, Sel) = m.args();
        let dependent = op(m, this).arg;
        let ready = msg(m, dependent, "isReady", &[]) & 0xff;
        op(m, this).priority = ready as i32;
    }

    #[test]
    fn dependents_wait_for_main_even_when_a_subclass_reports_finished_early() {
        let mut b = Bench::new();
        let base = b.class_msg("NSOperation", "class", &[]);
        let name = b.cstr("EarlyOperation");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let yes = b.bytes(&[0x01, 0x20, 0x70, 0x47]) | 1;
        let main = host_fn_trampoline(&mut b.m, "<test operation main>", record_dependent_readiness);
        for (sel, imp, types) in [("isFinished", yes, "c8@0:4"), ("main", main, "v8@0:4")] {
            let s = objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        let early = b.msg(cls, "alloc", &[]);
        let early = b.msg(early, "init", &[]);
        let dependent = b.class_msg("NSOperation", "alloc", &[]);
        let dependent = b.msg(dependent, "init", &[]);
        b.msg(dependent, "addDependency:", &[early]);
        op(&mut b.m, early).arg = objc::retain(&mut b.m, dependent);
        op(&mut b.m, early).priority = -1;
        b.msg(early, "start", &[]);
        assert_eq!(op(&mut b.m, early).priority, 0);
        assert_eq!(b.msg(dependent, "isReady", &[]) & 0xff, 1);
    }
}

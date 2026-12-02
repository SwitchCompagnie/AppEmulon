use super::util::obj_equal;
use crate::objc::{self, alloc_object, autorelease, free_object, msg_send, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ObserverEntry {
    pub observer: Id,
    pub selector: Sel,
    pub block: GuestPtr,
    pub name: Id,
    pub object: Id,
    pub callback: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NotificationData {
    pub name: Id,
    pub object: Id,
    pub user_info: Id,
}

fn default_center(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.notification_center == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.notification_center = o;
    }
    let r = m.fw.foundation.notification_center;
    m.ret_u32(r);
}

fn add_observer(m: &mut Machine) {
    let (_this, _sel, observer, s, name, object): (Id, Sel, Id, Sel, Id, Id) = m.args();
    let name = objc::msg(m, name, "copy", &[]);
    m.fw.foundation.notification_observers.push(ObserverEntry {
        observer,
        selector: s,
        block: 0,
        name,
        object,
        callback: 0,
    });
}

pub fn add_c_observer(m: &mut Machine, observer: Id, callback: GuestPtr, name: Id, object: Id) {
    let name = if name == NIL { NIL } else { objc::msg(m, name, "copy", &[]) };
    m.fw.foundation.notification_observers.push(ObserverEntry { observer, selector: 0, block: 0, name, object, callback });
}

pub fn remove_c_observers(m: &mut Machine, observer: Id) {
    let list = std::mem::take(&mut m.fw.foundation.notification_observers);
    let mut keep = Vec::new();
    for e in list {
        if e.observer == observer && e.callback != 0 {
            objc::release(m, e.name);
        } else {
            keep.push(e);
        }
    }
    let added = std::mem::take(&mut m.fw.foundation.notification_observers);
    keep.extend(added);
    m.fw.foundation.notification_observers = keep;
}

fn add_observer_block(m: &mut Machine) {
    let (_this, _sel, name, object, _queue, block): (Id, Sel, Id, Id, Id, GuestPtr) = m.args();
    let name = objc::msg(m, name, "copy", &[]);
    let b = crate::libc::blocks::copy_block(m, block);
    let token = super::object::send_init(m, "NSObject");
    m.fw.foundation.notification_observers.push(ObserverEntry {
        observer: token,
        selector: 0,
        block: b,
        name,
        object,
        callback: 0,
    });
    let r = autorelease(m, token);
    m.ret_u32(r);
}

fn remove_entries(m: &mut Machine, observer: Id, name: Option<Id>, object: Id) {
    let list = std::mem::take(&mut m.fw.foundation.notification_observers);
    let mut keep = Vec::new();
    for e in list {
        let matches = e.observer == observer
            && (object == NIL || e.object == object)
            && match name {
                None => true,
                Some(n) if n == NIL => true,
                Some(n) => obj_equal(m, e.name, n),
            };
        if matches {
            objc::release(m, e.name);
            if e.block != 0 {
                crate::libc::blocks::release_block(m, e.block);
            }
        } else {
            keep.push(e);
        }
    }
    let added = std::mem::take(&mut m.fw.foundation.notification_observers);
    keep.extend(added);
    m.fw.foundation.notification_observers = keep;
}

fn remove_observer(m: &mut Machine) {
    let (_this, _sel, observer): (Id, Sel, Id) = m.args();
    remove_entries(m, observer, None, NIL);
}

fn remove_observer_name(m: &mut Machine) {
    let (_this, _sel, observer, name, object): (Id, Sel, Id, Id, Id) = m.args();
    remove_entries(m, observer, Some(name), object);
}

pub fn post(m: &mut Machine, note: Id) {
    let (name, object) = m
        .objc
        .host::<NotificationData>(note)
        .map(|d| (d.name, d.object))
        .unwrap_or((NIL, NIL));
    let info = m.objc.host::<NotificationData>(note).map(|d| d.user_info).unwrap_or(NIL);
    let targets: Vec<(Id, Sel, GuestPtr, Id, Id, GuestPtr)> = m
        .fw
        .foundation
        .notification_observers
        .iter()
        .map(|e| (e.observer, e.selector, e.block, e.name, e.object, e.callback))
        .collect();
    for (observer, s, block, ename, eobj, callback) in targets {
        if eobj != NIL && eobj != object {
            continue;
        }
        if ename != NIL && !obj_equal(m, ename, name) {
            continue;
        }
        let still = m
            .fw
            .foundation
            .notification_observers
            .iter()
            .any(|e| e.observer == observer && e.selector == s && e.block == block);
        if !still {
            continue;
        }
        if callback != 0 {
            let center = m.fw.foundation.notification_center;
            m.call_guest(callback, &[center, observer, name, object, info]);
        } else if block != 0 {
            let invoke = m.mem().read_u32(block + 12);
            m.call_guest(invoke, &[block, note]);
        } else {
            msg_send(m, observer, s, &[note]);
        }
    }
}

pub fn new_notification(m: &mut Machine, name: Id, object: Id, info: Id) -> Id {
    let cls = objc::class_named(m, "NSNotification");
    let o = alloc_object(m, cls);
    let name = objc::retain(m, name);
    let object = objc::retain(m, object);
    let info = objc::retain(m, info);
    m.objc.set_host(o, NotificationData { name, object, user_info: info });
    autorelease(m, o)
}

fn post_notification(m: &mut Machine) {
    let (_this, _sel, note): (Id, Sel, Id) = m.args();
    post(m, note);
}

fn post_name_object(m: &mut Machine) {
    let (_this, _sel, name, object): (Id, Sel, Id, Id) = m.args();
    let note = new_notification(m, name, object, NIL);
    post(m, note);
}

fn post_name_object_info(m: &mut Machine) {
    let (_this, _sel, name, object, info): (Id, Sel, Id, Id, Id) = m.args();
    let note = new_notification(m, name, object, info);
    post(m, note);
}

fn notification_with_name(m: &mut Machine) {
    let (_cls, _sel, name, object): (Class, Sel, Id, Id) = m.args();
    let r = new_notification(m, name, object, NIL);
    m.ret_u32(r);
}

fn notification_with_name_info(m: &mut Machine) {
    let (_cls, _sel, name, object, info): (Class, Sel, Id, Id, Id) = m.args();
    let r = new_notification(m, name, object, info);
    m.ret_u32(r);
}

fn field(m: &mut Machine, f: fn(&NotificationData) -> Id) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NotificationData>(this).map(f).unwrap_or(0);
    m.ret_u32(r);
}

fn note_name(m: &mut Machine) {
    field(m, |d| d.name)
}

fn note_object(m: &mut Machine) {
    field(m, |d| d.object)
}

fn note_user_info(m: &mut Machine) {
    field(m, |d| d.user_info)
}

fn note_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<NotificationData>(this) {
        let l = [d.name, d.object, d.user_info];
        for o in l {
            objc::release(m, o);
        }
    }
    free_object(m, this);
}

const POST_WHEN_IDLE: u32 = 1;
const POST_ASAP: u32 = 2;
const POST_NOW: u32 = 3;
const COALESCE_ON_NAME: u32 = 1;
const COALESCE_ON_SENDER: u32 = 2;

#[derive(serde::Serialize, serde::Deserialize)]
struct QueuedNotification {
    note: Id,
    style: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NotificationQueueData {
    center: Id,
    queued: Vec<QueuedNotification>,
    flush_pending: bool,
}

fn note_name_object(m: &mut Machine, note: Id) -> (Id, Id) {
    if let Some(r) = m.objc.host::<NotificationData>(note).map(|d| (d.name, d.object)) {
        return r;
    }
    let name = objc::msg(m, note, "name", &[]);
    let object = objc::msg(m, note, "object", &[]);
    (name, object)
}

fn queue_init_with_center(m: &mut Machine) {
    let (this, _sel, center): (Id, Sel, Id) = m.args();
    let center = objc::retain(m, center);
    m.objc.set_host(this, NotificationQueueData { center, queued: Vec::new(), flush_pending: false });
    m.ret_u32(this);
}

fn queue_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
    let center = objc::retain(m, center);
    m.objc.set_host(this, NotificationQueueData { center, queued: Vec::new(), flush_pending: false });
    m.ret_u32(this);
}

fn default_queue(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let tid = crate::thread::current_id(m);
    if let Some(q) = m.fw.foundation.notification_queues.get(&tid).copied() {
        m.ret_u32(q);
        return;
    }
    let center = objc::msg_class(m, "NSNotificationCenter", "defaultCenter", &[]);
    let o = objc::msg(m, cls, "alloc", &[]);
    let o = objc::msg(m, o, "initWithNotificationCenter:", &[center]);
    m.objc.refcounts.remove(&o);
    m.fw.foundation.notification_queues.insert(tid, o);
    m.ret_u32(o);
}

fn coalesce_matches(m: &mut Machine, queued: Id, note: Id, mask: u32) -> bool {
    if mask & (COALESCE_ON_NAME | COALESCE_ON_SENDER) == 0 {
        return queued == note;
    }
    let (qn, qo) = note_name_object(m, queued);
    let (nn, no) = note_name_object(m, note);
    if mask & COALESCE_ON_SENDER != 0 && qo != no {
        return false;
    }
    if mask & COALESCE_ON_NAME != 0 && !obj_equal(m, qn, nn) {
        return false;
    }
    true
}

fn dequeue_matching(m: &mut Machine, queue: Id, note: Id, mask: u32) {
    let Some(list) = m.objc.host_mut::<NotificationQueueData>(queue).map(|d| std::mem::take(&mut d.queued)) else {
        return;
    };
    let mut keep = Vec::new();
    let mut dropped = Vec::new();
    for q in list {
        if coalesce_matches(m, q.note, note, mask) {
            dropped.push(q.note);
        } else {
            keep.push(q);
        }
    }
    if let Some(d) = m.objc.host_mut::<NotificationQueueData>(queue) {
        keep.append(&mut d.queued);
        d.queued = keep;
    }
    for n in dropped {
        objc::release(m, n);
    }
}

fn queue_center(m: &Machine, queue: Id) -> Id {
    m.objc.host::<NotificationQueueData>(queue).map(|d| d.center).unwrap_or(NIL)
}

fn schedule_flush(m: &mut Machine, queue: Id) {
    let pending = match m.objc.host_mut::<NotificationQueueData>(queue) {
        Some(d) => std::mem::replace(&mut d.flush_pending, true),
        None => return,
    };
    if !pending {
        let s = objc::sel(m, "_appemulonPostQueued:");
        crate::foundation::runloop::schedule_perform_current(m, queue, s, NIL, 0.0);
    }
}

fn enqueue(m: &mut Machine, queue: Id, note: Id, style: u32, mask: u32) {
    if note == NIL {
        m.crash("-[NSNotificationQueue enqueueNotification:postingStyle:] called with a nil notification");
    }
    if m.objc.host::<NotificationQueueData>(queue).is_none() {
        m.crash("NSNotificationQueue used without being initialized");
    }
    if mask != 0 {
        dequeue_matching(m, queue, note, mask);
    }
    match style {
        POST_NOW => {
            let center = queue_center(m, queue);
            objc::retain(m, note);
            objc::msg(m, center, "postNotification:", &[note]);
            objc::release(m, note);
        }
        POST_ASAP | POST_WHEN_IDLE => {
            let note = objc::retain(m, note);
            if let Some(d) = m.objc.host_mut::<NotificationQueueData>(queue) {
                d.queued.push(QueuedNotification { note, style });
            }
            schedule_flush(m, queue);
        }
        other => m.crash(&format!("NSNotificationQueue posting style {other} is not a valid NSPostingStyle")),
    }
}

fn enqueue_style(m: &mut Machine) {
    let (this, _sel, note, style): (Id, Sel, Id, u32) = m.args();
    enqueue(m, this, note, style, COALESCE_ON_NAME | COALESCE_ON_SENDER);
}

fn enqueue_full(m: &mut Machine) {
    let (this, _sel, note, style, mask, _modes): (Id, Sel, Id, u32, u32, Id) = m.args();
    enqueue(m, this, note, style, mask);
}

fn dequeue_notifications(m: &mut Machine) {
    let (this, _sel, note, mask): (Id, Sel, Id, u32) = m.args();
    dequeue_matching(m, this, note, mask);
}

fn take_style(m: &mut Machine, queue: Id, style: u32) -> Vec<Id> {
    let Some(d) = m.objc.host_mut::<NotificationQueueData>(queue) else {
        return Vec::new();
    };
    let (take, keep): (Vec<QueuedNotification>, Vec<QueuedNotification>) = std::mem::take(&mut d.queued).into_iter().partition(|q| q.style == style);
    d.queued = keep;
    take.into_iter().map(|q| q.note).collect()
}

fn post_queued(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    if let Some(d) = m.objc.host_mut::<NotificationQueueData>(this) {
        d.flush_pending = false;
    }
    let center = queue_center(m, this);
    let asap = take_style(m, this, POST_ASAP);
    let idle = if asap.is_empty() { take_style(m, this, POST_WHEN_IDLE) } else { Vec::new() };
    for note in asap.into_iter().chain(idle) {
        objc::msg(m, center, "postNotification:", &[note]);
        objc::release(m, note);
    }
    let remaining = m.objc.host::<NotificationQueueData>(this).is_some_and(|d| !d.queued.is_empty());
    if remaining {
        schedule_flush(m, this);
    }
}

fn queue_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<NotificationQueueData>(this) {
        let center = d.center;
        let notes: Vec<Id> = std::mem::take(&mut d.queued).into_iter().map(|q| q.note).collect();
        objc::release(m, center);
        for n in notes {
            objc::release(m, n);
        }
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSNotificationCenter",
        superclass: Some("NSObject"),
        class_methods: &[("defaultCenter", default_center)],
        instance_methods: &[
            ("addObserver:selector:name:object:", add_observer),
            ("addObserverForName:object:queue:usingBlock:", add_observer_block),
            ("removeObserver:", remove_observer),
            ("removeObserver:name:object:", remove_observer_name),
            ("postNotification:", post_notification),
            ("postNotificationName:object:", post_name_object),
            ("postNotificationName:object:userInfo:", post_name_object_info),
        ],
    },
    ClassTemplate {
        name: "NSNotification",
        superclass: Some("NSObject"),
        class_methods: &[
            ("notificationWithName:object:", notification_with_name),
            ("notificationWithName:object:userInfo:", notification_with_name_info),
        ],
        instance_methods: &[
            ("name", note_name),
            ("object", note_object),
            ("userInfo", note_user_info),
            ("dealloc", note_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSNotificationQueue",
        superclass: Some("NSObject"),
        class_methods: &[("defaultQueue", default_queue)],
        instance_methods: &[
            ("init", queue_init),
            ("initWithNotificationCenter:", queue_init_with_center),
            ("enqueueNotification:postingStyle:", enqueue_style),
            ("enqueueNotification:postingStyle:coalesceMask:forModes:", enqueue_full),
            ("dequeueNotificationsMatching:coalesceMask:", dequeue_notifications),
            ("_appemulonPostQueued:", post_queued),
            ("dealloc", queue_dealloc),
        ],
    },
];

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
];

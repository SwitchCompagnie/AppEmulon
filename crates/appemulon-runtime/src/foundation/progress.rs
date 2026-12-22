use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::{thread, Machine};
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ProgressData {
    parent: Id,
    pending: i64,
    children: Vec<Id>,
    total: i64,
    completed: i64,
    cancellable: bool,
    pausable: bool,
    cancelled: bool,
    paused: bool,
    cancel_handler: GuestPtr,
    pause_handler: GuestPtr,
    resume_handler: GuestPtr,
    user_info: Id,
    kind: Id,
    description: Id,
    additional: Id,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Current {
    progress: Id,
    pending: i64,
    attached: bool,
}

fn new_data() -> ProgressData {
    ProgressData {
        parent: NIL,
        pending: 0,
        children: Vec::new(),
        total: 0,
        completed: 0,
        cancellable: true,
        pausable: false,
        cancelled: false,
        paused: false,
        cancel_handler: 0,
        pause_handler: 0,
        resume_handler: 0,
        user_info: NIL,
        kind: NIL,
        description: NIL,
        additional: NIL,
    }
}

fn data(m: &mut Machine, this: Id) -> &mut ProgressData {
    if m.objc.host::<ProgressData>(this).is_none() {
        m.objc.set_host(this, new_data());
    }
    m.objc.host_mut::<ProgressData>(this).expect("progress")
}

fn kvo(m: &mut Machine, this: Id, key: &str, will: bool) {
    let k = super::string::get_or_constant(m, key);
    msg(m, this, if will { "willChangeValueForKey:" } else { "didChangeValueForKey:" }, &[k]);
}

fn ancestors(m: &Machine, this: Id) -> Vec<Id> {
    let mut out = vec![this];
    let mut p = m.objc.host::<ProgressData>(this).map_or(NIL, |d| d.parent);
    while p != NIL && !out.contains(&p) {
        out.push(p);
        p = m.objc.host::<ProgressData>(p).map_or(NIL, |d| d.parent);
    }
    out
}

pub fn fraction(m: &Machine, this: Id) -> f64 {
    let Some(d) = m.objc.host::<ProgressData>(this) else { return 0.0 };
    if d.total <= 0 {
        return 0.0;
    }
    let mut done = d.completed.max(0) as f64;
    for c in &d.children {
        let pending = m.objc.host::<ProgressData>(*c).map_or(0, |x| x.pending);
        done += fraction(m, *c).min(1.0) * pending as f64;
    }
    done / d.total as f64
}

fn change(m: &mut Machine, this: Id, keys: &[&str], apply: impl FnOnce(&mut ProgressData)) {
    let chain = ancestors(m, this);
    for k in keys {
        kvo(m, this, k, true);
    }
    for a in &chain[1..] {
        kvo(m, *a, "fractionCompleted", true);
    }
    apply(data(m, this));
    for a in chain[1..].iter().rev() {
        kvo(m, *a, "fractionCompleted", false);
    }
    for k in keys.iter().rev() {
        kvo(m, this, k, false);
    }
    finish_if_done(m, this);
}

fn finish_if_done(m: &mut Machine, this: Id) {
    let (parent, pending, done) = match m.objc.host::<ProgressData>(this) {
        Some(d) => (d.parent, d.pending, d.total > 0 && d.completed >= d.total),
        None => return,
    };
    if !done || parent == NIL {
        return;
    }
    let listed = m.objc.host::<ProgressData>(parent).is_some_and(|p| p.children.contains(&this));
    if !listed {
        return;
    }
    change(m, parent, &["completedUnitCount", "fractionCompleted"], |p| {
        p.children.retain(|c| *c != this);
        p.completed += pending;
    });
    if let Some(d) = m.objc.host_mut::<ProgressData>(this) {
        d.parent = NIL;
    }
    objc::release(m, this);
}

fn current_stack(m: &mut Machine) -> &mut Vec<Current> {
    let tid = thread::current_id(m);
    m.fw.foundation.progress_current.entry(tid).or_default()
}

fn current(m: &mut Machine) -> Option<Current> {
    current_stack(m).last().cloned()
}

fn attach(m: &mut Machine, parent: Id, child: Id, pending: i64) {
    objc::retain(m, child);
    {
        let c = data(m, child);
        c.parent = parent;
        c.pending = pending;
    }
    change(m, parent, &["fractionCompleted"], |p| p.children.push(child));
}

fn init_with_parent(m: &mut Machine) {
    let (this, _sel, parent, info): (Id, Sel, Id, Id) = m.args();
    m.objc.set_host(this, new_data());
    if info != NIL {
        let copy = msg(m, info, "mutableCopy", &[]);
        data(m, this).user_info = copy;
    }
    if parent != NIL {
        let top = current(m);
        match top {
            Some(cur) if cur.progress == parent => {
                if !cur.attached {
                    if let Some(last) = current_stack(m).last_mut() {
                        last.attached = true;
                    }
                    attach(m, parent, this, cur.pending);
                }
            }
            _ => objc::raise_exception(m, "NSInvalidArgumentException", "-[NSProgress initWithParent:userInfo:]: The parent of an NSProgress must be the current progress or nil"),
        }
    }
    m.ret_u32(this);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "initWithParent:userInfo:", &[NIL, NIL]);
    m.ret_u32(r);
}

fn with_total(m: &mut Machine, cls: Class, total: i64, parent: Id) -> Id {
    let o = alloc_object(m, cls);
    let o = msg(m, o, "initWithParent:userInfo:", &[parent, NIL]);
    data(m, o).total = total;
    autorelease(m, o)
}

fn progress_with_total(m: &mut Machine) {
    let (cls, _sel, total): (Class, Sel, i64) = m.args();
    let parent = current(m).map_or(NIL, |c| c.progress);
    let r = with_total(m, cls, total, parent);
    m.ret_u32(r);
}

fn discrete_with_total(m: &mut Machine) {
    let (cls, _sel, total): (Class, Sel, i64) = m.args();
    let r = with_total(m, cls, total, NIL);
    m.ret_u32(r);
}

fn current_progress(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = current(m).map_or(NIL, |c| c.progress);
    m.ret_u32(r);
}

fn become_current(m: &mut Machine) {
    let (this, _sel, pending): (Id, Sel, i64) = m.args();
    if current(m).is_some_and(|c| c.progress == this) {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSProgress becomeCurrentWithPendingUnitCount:]: this progress is already current on this thread");
    }
    current_stack(m).push(Current { progress: this, pending, attached: false });
}

fn resign_current(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let top = current(m);
    let Some(cur) = top.filter(|c| c.progress == this) else {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSProgress resignCurrent]: this progress was not the current progress on this thread");
    };
    current_stack(m).pop();
    if !cur.attached {
        change(m, this, &["completedUnitCount", "fractionCompleted"], |d| d.completed += cur.pending);
    }
}

fn add_child(m: &mut Machine) {
    let (this, _sel, child, pending): (Id, Sel, Id, i64) = m.args();
    if child == NIL || m.objc.host::<ProgressData>(child).is_some_and(|c| c.parent != NIL) {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSProgress addChild:withPendingUnitCount:]: the child already has a parent");
    }
    attach(m, this, child, pending);
}

fn total(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).total;
    m.ret_u64(r as u64);
}

fn set_total(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i64) = m.args();
    change(m, this, &["totalUnitCount", "fractionCompleted", "indeterminate"], |d| d.total = v);
}

fn completed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).completed;
    m.ret_u64(r as u64);
}

fn set_completed(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i64) = m.args();
    change(m, this, &["completedUnitCount", "fractionCompleted", "indeterminate"], |d| d.completed = v);
}

fn fraction_completed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = fraction(m, this);
    m.ret_f64(r);
}

fn indeterminate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data(m, this);
    let r = d.total < 0 || d.completed < 0;
    m.ret_bool(r);
}

macro_rules! flag {
    ($get:ident, $set:ident, $field:ident, $key:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, u32) = m.args();
            change(m, this, &[$key], |d| d.$field = v & 0xff != 0);
        }
    };
}

flag!(cancellable, set_cancellable, cancellable, "cancellable");
flag!(pausable, set_pausable, pausable, "pausable");

fn cancelled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).cancelled;
    m.ret_bool(r);
}

fn paused(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).paused;
    m.ret_bool(r);
}

fn run_handler(m: &mut Machine, block: GuestPtr) {
    if block != 0 {
        super::array::call_block(m, block, &[]);
    }
}

fn cancel_tree(m: &mut Machine, this: Id) {
    if data(m, this).cancelled {
        return;
    }
    change(m, this, &["cancelled"], |d| d.cancelled = true);
    let (handler, children) = {
        let d = data(m, this);
        (d.cancel_handler, d.children.clone())
    };
    run_handler(m, handler);
    for c in children {
        cancel_tree(m, c);
    }
}

fn pause_tree(m: &mut Machine, this: Id, pause: bool) {
    if data(m, this).paused == pause {
        return;
    }
    change(m, this, &["paused"], |d| d.paused = pause);
    let (handler, children) = {
        let d = data(m, this);
        (if pause { d.pause_handler } else { d.resume_handler }, d.children.clone())
    };
    run_handler(m, handler);
    for c in children {
        pause_tree(m, c, pause);
    }
}

fn cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    cancel_tree(m, this);
}

fn pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    pause_tree(m, this, true);
}

fn resume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    pause_tree(m, this, false);
}

fn swap_block(m: &mut Machine, this: Id, which: u8, block: GuestPtr) {
    let copied = copy_block(m, block);
    let d = data(m, this);
    let slot = match which {
        0 => &mut d.cancel_handler,
        1 => &mut d.pause_handler,
        _ => &mut d.resume_handler,
    };
    let old = std::mem::replace(slot, copied);
    if old != 0 {
        release_block(m, old);
    }
}

fn set_cancel_handler(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    swap_block(m, this, 0, b);
    if b != 0 && data(m, this).cancelled {
        let h = data(m, this).cancel_handler;
        run_handler(m, h);
    }
}

fn set_pause_handler(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    swap_block(m, this, 1, b);
}

fn set_resume_handler(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    swap_block(m, this, 2, b);
}

fn cancel_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).cancel_handler;
    m.ret_u32(r);
}

fn pause_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).pause_handler;
    m.ret_u32(r);
}

fn resume_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).resume_handler;
    m.ret_u32(r);
}

fn user_info(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if data(m, this).user_info == NIL {
        let d = super::dictionary::new_mutable_dict(m, &[]);
        data(m, this).user_info = d;
    }
    let r = data(m, this).user_info;
    m.ret_u32(r);
}

fn set_user_info_object(m: &mut Machine) {
    let (this, _sel, obj, key): (Id, Sel, Id, Id) = m.args();
    if data(m, this).user_info == NIL {
        let d = super::dictionary::new_mutable_dict(m, &[]);
        data(m, this).user_info = d;
    }
    let info = data(m, this).user_info;
    kvo(m, this, "userInfo", true);
    if obj == NIL {
        msg(m, info, "removeObjectForKey:", &[key]);
    } else {
        msg(m, info, "setObject:forKey:", &[obj, key]);
    }
    kvo(m, this, "userInfo", false);
}

fn swap_object(m: &mut Machine, this: Id, which: u8, v: Id, key: &str) {
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    kvo(m, this, key, true);
    let d = data(m, this);
    let slot = match which {
        0 => &mut d.kind,
        1 => &mut d.description,
        _ => &mut d.additional,
    };
    let old = std::mem::replace(slot, v);
    objc::release(m, old);
    kvo(m, this, key, false);
}

fn kind(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).kind;
    m.ret_u32(r);
}

fn set_kind(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    swap_object(m, this, 0, v, "kind");
}

fn set_description(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    swap_object(m, this, 1, v, "localizedDescription");
}

fn set_additional(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    swap_object(m, this, 2, v, "localizedAdditionalDescription");
}

pub fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

fn localized_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let set = data(m, this).description;
    if set != NIL {
        m.ret_u32(set);
        return;
    }
    let pct = (fraction(m, this) * 100.0).floor() as i64;
    let r = super::string::new_autoreleased(m, &format!("{pct}% completed"));
    m.ret_u32(r);
}

fn localized_additional_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (set, done, total) = {
        let d = data(m, this);
        (d.additional, d.completed, d.total)
    };
    if set != NIL {
        m.ret_u32(set);
        return;
    }
    let r = super::string::new_autoreleased(m, &format!("{} of {}", grouped(done), grouped(total)));
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<ProgressData>(this) {
        let children = std::mem::take(&mut d.children);
        let objects = [d.user_info, d.kind, d.description, d.additional];
        let blocks = [d.cancel_handler, d.pause_handler, d.resume_handler];
        for c in &children {
            if let Some(cd) = m.objc.host_mut::<ProgressData>(*c) {
                cd.parent = NIL;
            }
        }
        super::util::release_all(m, &children);
        super::util::release_all(m, &objects);
        for b in blocks {
            if b != 0 {
                release_block(m, b);
            }
        }
    }
    for stack in m.fw.foundation.progress_current.values_mut() {
        stack.retain(|c| c.progress != this);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSProgress",
    superclass: Some("NSObject"),
    class_methods: &[
        ("progressWithTotalUnitCount:", progress_with_total),
        ("discreteProgressWithTotalUnitCount:", discrete_with_total),
        ("currentProgress", current_progress),
    ],
    instance_methods: &[
        ("init", init),
        ("initWithParent:userInfo:", init_with_parent),
        ("becomeCurrentWithPendingUnitCount:", become_current),
        ("resignCurrent", resign_current),
        ("addChild:withPendingUnitCount:", add_child),
        ("totalUnitCount", total),
        ("setTotalUnitCount:", set_total),
        ("completedUnitCount", completed),
        ("setCompletedUnitCount:", set_completed),
        ("fractionCompleted", fraction_completed),
        ("isIndeterminate", indeterminate),
        ("isCancellable", cancellable),
        ("setCancellable:", set_cancellable),
        ("isPausable", pausable),
        ("setPausable:", set_pausable),
        ("isCancelled", cancelled),
        ("isPaused", paused),
        ("cancel", cancel),
        ("pause", pause),
        ("resume", resume),
        ("cancellationHandler", cancel_handler),
        ("setCancellationHandler:", set_cancel_handler),
        ("pausingHandler", pause_handler),
        ("setPausingHandler:", set_pause_handler),
        ("resumingHandler", resume_handler),
        ("setResumingHandler:", set_resume_handler),
        ("userInfo", user_info),
        ("setUserInfoObject:forKey:", set_user_info_object),
        ("kind", kind),
        ("setKind:", set_kind),
        ("localizedDescription", localized_description),
        ("setLocalizedDescription:", set_description),
        ("localizedAdditionalDescription", localized_additional_description),
        ("setLocalizedAdditionalDescription:", set_additional),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use super::grouped;
    use crate::testbench::Bench;

    fn fraction(b: &mut Bench, p: u32) -> f64 {
        let name = b.cstr("fractionCompleted");
        let sel = b.call_u32("_sel_registerName", &[name]);
        let (lo, hi) = b.call("_objc_msgSend", &[p, sel]);
        f64::from_bits(((hi as u64) << 32) | lo as u64)
    }

    #[test]
    fn children_contribute_their_pending_units() {
        let mut b = Bench::new();
        let parent = b.class_msg("NSProgress", "progressWithTotalUnitCount:", &[10, 0]);
        b.msg(parent, "becomeCurrentWithPendingUnitCount:", &[4, 0]);
        let child = b.class_msg("NSProgress", "progressWithTotalUnitCount:", &[2, 0]);
        b.msg(parent, "resignCurrent", &[]);
        assert_eq!(fraction(&mut b, parent), 0.0);
        b.msg(child, "setCompletedUnitCount:", &[1, 0]);
        assert!((fraction(&mut b, child) - 0.5).abs() < 1e-9);
        assert!((fraction(&mut b, parent) - 0.2).abs() < 1e-9);
        b.msg(child, "setCompletedUnitCount:", &[2, 0]);
        assert_eq!(b.msg(parent, "completedUnitCount", &[]), 4);
        assert!((fraction(&mut b, parent) - 0.4).abs() < 1e-9);
        b.msg(parent, "becomeCurrentWithPendingUnitCount:", &[3, 0]);
        b.msg(parent, "resignCurrent", &[]);
        assert_eq!(b.msg(parent, "completedUnitCount", &[]), 7);
        let d = b.msg(parent, "localizedDescription", &[]);
        assert_eq!(b.string_of(d).as_deref(), Some("70% completed"));
        let d = b.msg(parent, "localizedAdditionalDescription", &[]);
        assert_eq!(b.string_of(d).as_deref(), Some("7 of 10"));
        b.msg(parent, "cancel", &[]);
        assert_eq!(b.msg(parent, "isCancelled", &[]) & 0xff, 1);
        assert_eq!(b.class_msg("NSProgress", "currentProgress", &[]), 0);
    }

    #[test]
    fn unit_counts_are_grouped_by_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(-1234567), "-1,234,567");
    }
}

use super::string::{get_or_constant, new_autoreleased, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, free_object, msg, msg_send, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const CHECKPOINT: &str = "NSUndoManagerCheckpointNotification";
const WILL_UNDO: &str = "NSUndoManagerWillUndoChangeNotification";
const WILL_REDO: &str = "NSUndoManagerWillRedoChangeNotification";
const DID_UNDO: &str = "NSUndoManagerDidUndoChangeNotification";
const DID_REDO: &str = "NSUndoManagerDidRedoChangeNotification";
const DID_OPEN: &str = "NSUndoManagerDidOpenUndoGroupNotification";
const WILL_CLOSE: &str = "NSUndoManagerWillCloseUndoGroupNotification";
const DID_CLOSE: &str = "NSUndoManagerDidCloseUndoGroupNotification";
const DISCARDABLE_KEY: &str = "NSUndoManagerGroupIsDiscardableKey";

#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Action {
    Message { target: Id, selector: Sel, arg: Id },
    Block { target: Id, block: GuestPtr },
    Invocation { target: Id, invocation: Id },
    Group(Group),
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Group {
    actions: Vec<Action>,
    name: String,
    discardable: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct UndoData {
    undo: Vec<Group>,
    redo: Vec<Group>,
    open: Vec<Group>,
    groups_by_event: bool,
    levels: u32,
    disabled: u32,
    undoing: bool,
    redoing: bool,
    modes: Id,
    prepared: Id,
}

fn data(m: &mut Machine, this: Id) -> &mut UndoData {
    if m.objc.host::<UndoData>(this).is_none() {
        m.objc.set_host(this, UndoData { groups_by_event: true, ..UndoData::default() });
    }
    m.objc.host_mut::<UndoData>(this).expect("undo manager")
}

fn post(m: &mut Machine, this: Id, name: &str) {
    if m.fw.foundation.notification_observers.is_empty() {
        return;
    }
    let n = get_or_constant(m, name);
    let note = super::notification::new_notification(m, n, this, NIL);
    super::notification::post(m, note);
}

fn post_discardable(m: &mut Machine, this: Id, name: &str, discardable: bool) {
    if m.fw.foundation.notification_observers.is_empty() {
        return;
    }
    let n = get_or_constant(m, name);
    let info = if discardable {
        let k = get_or_constant(m, DISCARDABLE_KEY);
        let v = super::number::new_number_autoreleased(m, super::number::NumberData::Bool(true));
        let d = super::dictionary::new_dict(m, &[(k, v)]);
        objc::autorelease(m, d)
    } else {
        NIL
    };
    let note = super::notification::new_notification(m, n, this, info);
    super::notification::post(m, note);
}

fn release_action(m: &mut Machine, a: &Action) {
    match a {
        Action::Message { arg, .. } => objc::release(m, *arg),
        Action::Block { block, .. } => crate::libc::blocks::release_block(m, *block),
        Action::Invocation { invocation, .. } => objc::release(m, *invocation),
        Action::Group(g) => release_group(m, g),
    }
}

fn release_group(m: &mut Machine, g: &Group) {
    for a in &g.actions {
        release_action(m, a);
    }
}

fn release_groups(m: &mut Machine, groups: &[Group]) {
    for g in groups {
        release_group(m, g);
    }
}

fn is_empty(g: &Group) -> bool {
    g.actions.iter().all(|a| matches!(a, Action::Group(inner) if is_empty(inner)))
}

fn trim(m: &mut Machine, this: Id) {
    let d = data(m, this);
    let limit = d.levels as usize;
    if limit == 0 || d.undo.len() <= limit {
        return;
    }
    let excess = d.undo.len() - limit;
    let dropped: Vec<Group> = d.undo.drain(..excess).collect();
    release_groups(m, &dropped);
}

fn begin(m: &mut Machine, this: Id) {
    let top_level_undo = {
        let d = data(m, this);
        (d.undoing || d.redoing) && d.open.is_empty()
    };
    if !top_level_undo {
        post(m, this, CHECKPOINT);
    }
    data(m, this).open.push(Group::default());
    post(m, this, DID_OPEN);
}

fn end(m: &mut Machine, this: Id) {
    if data(m, this).open.is_empty() {
        objc::raise_exception(m, "NSInternalInconsistencyException", "endUndoGrouping called with no matching begin");
    }
    post(m, this, CHECKPOINT);
    let discardable = data(m, this).open.last().is_some_and(|g| g.discardable);
    post_discardable(m, this, WILL_CLOSE, discardable);
    let (closed, undoing) = {
        let d = data(m, this);
        (d.open.pop().unwrap_or_default(), d.undoing)
    };
    let empty = is_empty(&closed);
    if empty {
        release_group(m, &closed);
    } else {
        let d = data(m, this);
        if let Some(parent) = d.open.last_mut() {
            parent.actions.push(Action::Group(closed));
        } else if undoing {
            d.redo.push(closed);
        } else {
            d.undo.push(closed);
            trim(m, this);
        }
    }
    post_discardable(m, this, DID_CLOSE, discardable);
}

fn watch_event(m: &mut Machine, this: Id) {
    let tid = crate::thread::current_id(m);
    let list = &mut m.fw.foundation.undo_event_groups;
    if !list.iter().any(|(t, u)| *t == tid && *u == this) {
        list.push((tid, this));
    }
}

pub fn end_event(m: &mut Machine, tid: u32) {
    if m.fw.foundation.undo_event_groups.is_empty() {
        return;
    }
    let due: Vec<Id> = m.fw.foundation.undo_event_groups.iter().filter(|(t, _)| *t == tid).map(|(_, u)| *u).collect();
    m.fw.foundation.undo_event_groups.retain(|(t, _)| *t != tid);
    for u in due {
        let close = m.objc.host::<UndoData>(u).is_some_and(|d| d.groups_by_event && d.open.len() == 1 && !d.undoing && !d.redoing);
        if close {
            objc::retain(m, u);
            end(m, u);
            objc::release(m, u);
        }
    }
}

fn register(m: &mut Machine, this: Id, action: Action) {
    let (disabled, by_event, level) = {
        let d = data(m, this);
        (d.disabled > 0, d.groups_by_event, d.open.len())
    };
    if disabled {
        release_action(m, &action);
        return;
    }
    if level == 0 {
        if !by_event {
            release_action(m, &action);
            let reason = format!("undo: NSUndoManager {this:#x} is in invalid state, must begin a group before registering undo");
            objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
        }
        begin(m, this);
        watch_event(m, this);
    }
    let cleared = {
        let d = data(m, this);
        if !d.undoing && !d.redoing {
            std::mem::take(&mut d.redo)
        } else {
            Vec::new()
        }
    };
    release_groups(m, &cleared);
    if let Some(g) = data(m, this).open.last_mut() {
        g.actions.push(action);
    }
}

fn register_selector(m: &mut Machine) {
    let (this, _sel, target, selector, arg): (Id, Sel, Id, Sel, Id) = m.args();
    let arg = objc::retain(m, arg);
    register(m, this, Action::Message { target, selector, arg });
}

fn register_handler(m: &mut Machine) {
    let (this, _sel, target, handler): (Id, Sel, Id, GuestPtr) = m.args();
    if handler == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "registerUndoWithTarget:handler: requires a handler");
    }
    let block = crate::libc::blocks::copy_block(m, handler);
    register(m, this, Action::Block { target, block });
}

fn prepare_with_invocation_target(m: &mut Machine) {
    let (this, _sel, target): (Id, Sel, Id) = m.args();
    data(m, this).prepared = target;
    m.ret_u32(this);
}

fn method_signature(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let prepared = data(m, this).prepared;
    let r = if prepared != NIL {
        msg(m, prepared, "methodSignatureForSelector:", &[s])
    } else {
        let cls = objc::isa(m, this);
        super::invocation::signature_for(m, cls, s).unwrap_or(NIL)
    };
    m.ret_u32(r);
}

fn forward_invocation(m: &mut Machine) {
    let (this, _sel, inv): (Id, Sel, Id) = m.args();
    let target = std::mem::replace(&mut data(m, this).prepared, NIL);
    if target == NIL {
        let s = msg(m, inv, "selector", &[]);
        let name = objc::sel_name(m, s);
        let reason = format!("-[NSUndoManager {name}]: unrecognized selector sent to instance {this:#x}");
        objc::raise_exception(m, "NSInvalidArgumentException", &reason);
    }
    msg(m, inv, "setTarget:", &[target]);
    msg(m, inv, "retainArguments", &[]);
    let invocation = objc::retain(m, inv);
    register(m, this, Action::Invocation { target, invocation });
}

fn perform(m: &mut Machine, g: &Group) {
    for a in g.actions.iter().rev() {
        match a {
            Action::Message { target, selector, arg } => {
                msg_send(m, *target, *selector, &[*arg]);
            }
            Action::Block { target, block } => {
                super::util::call_block(m, *block, &[*target]);
            }
            Action::Invocation { invocation, .. } => {
                msg(m, *invocation, "invoke", &[]);
            }
            Action::Group(inner) => perform(m, inner),
        }
    }
}

fn undo_nested(m: &mut Machine, this: Id, redo: bool) {
    if !data(m, this).open.is_empty() {
        let what = if redo { "redo" } else { "undo" };
        objc::raise_exception(m, "NSInternalInconsistencyException", &format!("{what} is only valid at the top level of undo grouping"));
    }
    if data(m, this).undoing || data(m, this).redoing {
        return;
    }
    post(m, this, CHECKPOINT);
    let group = {
        let d = data(m, this);
        if redo { d.redo.pop() } else { d.undo.pop() }
    };
    let Some(group) = group else { return };
    objc::retain(m, this);
    post(m, this, if redo { WILL_REDO } else { WILL_UNDO });
    {
        let d = data(m, this);
        if redo {
            d.redoing = true;
        } else {
            d.undoing = true;
        }
    }
    begin(m, this);
    perform(m, &group);
    if let Some(top) = data(m, this).open.first_mut() {
        top.name = group.name.clone();
        top.discardable = group.discardable;
    }
    while data(m, this).open.len() > 1 {
        end(m, this);
    }
    end(m, this);
    {
        let d = data(m, this);
        d.undoing = false;
        d.redoing = false;
    }
    release_group(m, &group);
    post(m, this, if redo { DID_REDO } else { DID_UNDO });
    objc::release(m, this);
}

fn undo(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let close = {
        let d = data(m, this);
        d.groups_by_event && d.open.len() == 1
    };
    if close {
        end(m, this);
    }
    undo_nested(m, this, false);
}

fn undo_nested_group(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    undo_nested(m, this, false);
}

fn redo(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    undo_nested(m, this, true);
}

fn begin_undo_grouping(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    begin(m, this);
}

fn end_undo_grouping(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    end(m, this);
}

fn grouping_level(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).open.len() as u32;
    m.ret_u32(r);
}

fn can_undo(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data(m, this);
    let r = !d.undo.is_empty() || d.open.first().is_some_and(|g| !is_empty(g));
    m.ret_bool(r);
}

fn can_redo(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    post(m, this, CHECKPOINT);
    let r = !data(m, this).redo.is_empty();
    m.ret_bool(r);
}

fn is_undoing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).undoing;
    m.ret_bool(r);
}

fn is_redoing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).redoing;
    m.ret_bool(r);
}

fn groups_by_event(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).groups_by_event;
    m.ret_bool(r);
}

fn set_groups_by_event(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).groups_by_event = v;
}

fn levels_of_undo(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).levels;
    m.ret_u32(r);
}

fn set_levels_of_undo(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).levels = v;
    trim(m, this);
    let d = data(m, this);
    let limit = d.levels as usize;
    if limit != 0 && d.redo.len() > limit {
        let excess = d.redo.len() - limit;
        let dropped: Vec<Group> = d.redo.drain(..excess).collect();
        release_groups(m, &dropped);
    }
}

fn run_loop_modes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut r = data(m, this).modes;
    if r == NIL {
        let mode = get_or_constant(m, "kCFRunLoopDefaultMode");
        r = super::array::new_array(m, &[mode]);
        data(m, this).modes = r;
    }
    m.ret_u32(r);
}

fn set_run_loop_modes(m: &mut Machine) {
    let (this, _sel, modes): (Id, Sel, Id) = m.args();
    let copy = if modes == NIL { NIL } else { msg(m, modes, "copy", &[]) };
    let old = std::mem::replace(&mut data(m, this).modes, copy);
    objc::release(m, old);
}

fn disable_registration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this).disabled += 1;
}

fn enable_registration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if data(m, this).disabled == 0 {
        objc::raise_exception(m, "NSInternalInconsistencyException", "Unbalanced call to enableUndoRegistration");
    }
    data(m, this).disabled -= 1;
}

fn registration_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).disabled == 0;
    m.ret_bool(r);
}

fn remove_all_actions(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (undo, redo, open) = {
        let d = data(m, this);
        d.disabled = 0;
        (std::mem::take(&mut d.undo), std::mem::take(&mut d.redo), std::mem::take(&mut d.open))
    };
    release_groups(m, &undo);
    release_groups(m, &redo);
    release_groups(m, &open);
    m.fw.foundation.undo_event_groups.retain(|(_, u)| *u != this);
}

fn strip_target(m: &mut Machine, g: &mut Group, target: Id) {
    let mut kept = Vec::with_capacity(g.actions.len());
    for a in std::mem::take(&mut g.actions) {
        match a {
            Action::Message { target: t, .. } | Action::Block { target: t, .. } | Action::Invocation { target: t, .. } if t == target => release_action(m, &a),
            Action::Group(mut inner) => {
                strip_target(m, &mut inner, target);
                if !inner.actions.is_empty() {
                    kept.push(Action::Group(inner));
                }
            }
            other => kept.push(other),
        }
    }
    g.actions = kept;
}

fn strip_stack(m: &mut Machine, groups: Vec<Group>, target: Id, keep_empty: bool) -> Vec<Group> {
    let mut out = Vec::with_capacity(groups.len());
    for mut g in groups {
        strip_target(m, &mut g, target);
        if keep_empty || !g.actions.is_empty() {
            out.push(g);
        }
    }
    out
}

fn remove_actions_with_target(m: &mut Machine) {
    let (this, _sel, target): (Id, Sel, Id) = m.args();
    let (undo, redo, open) = {
        let d = data(m, this);
        (std::mem::take(&mut d.undo), std::mem::take(&mut d.redo), std::mem::take(&mut d.open))
    };
    let undo = strip_stack(m, undo, target, false);
    let redo = strip_stack(m, redo, target, false);
    let open = strip_stack(m, open, target, true);
    let d = data(m, this);
    d.undo = undo;
    d.redo = redo;
    d.open = open;
}

fn set_action_name(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    if name == NIL {
        return;
    }
    let n = to_rust(m, name);
    let d = data(m, this);
    if let Some(g) = d.open.first_mut() {
        g.name = n;
    } else if let Some(g) = d.undo.last_mut() {
        g.name = n;
    }
}

fn set_action_is_discardable(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    let d = data(m, this);
    if let Some(g) = d.open.first_mut() {
        g.discardable = v;
    } else if let Some(g) = d.undo.last_mut() {
        g.discardable = v;
    }
}

fn undo_action_is_discardable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).undo.last().is_some_and(|g| g.discardable);
    m.ret_bool(r);
}

fn redo_action_is_discardable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).redo.last().is_some_and(|g| g.discardable);
    m.ret_bool(r);
}

fn undo_action_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = data(m, this).undo.last().map(|g| g.name.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn redo_action_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = data(m, this).redo.last().map(|g| g.name.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn menu_title(verb: &str, name: &str) -> String {
    if name.is_empty() {
        verb.to_string()
    } else {
        format!("{verb} {name}")
    }
}

fn undo_menu_item_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = data(m, this).undo.last().map(|g| g.name.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &menu_title("Undo", &n));
    m.ret_u32(r);
}

fn redo_menu_item_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = data(m, this).redo.last().map(|g| g.name.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &menu_title("Redo", &n));
    m.ret_u32(r);
}

fn undo_menu_title_for(m: &mut Machine) {
    let (_this, _sel, name): (Id, Sel, Id) = m.args();
    let n = if name == NIL { String::new() } else { to_rust(m, name) };
    let r = new_autoreleased(m, &menu_title("Undo", &n));
    m.ret_u32(r);
}

fn redo_menu_title_for(m: &mut Machine) {
    let (_this, _sel, name): (Id, Sel, Id) = m.args();
    let n = if name == NIL { String::new() } else { to_rust(m, name) };
    let r = new_autoreleased(m, &menu_title("Redo", &n));
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<UndoData>(this) {
        let groups: Vec<Group> = d.undo.drain(..).chain(d.redo.drain(..)).chain(d.open.drain(..)).collect();
        let modes = d.modes;
        release_groups(m, &groups);
        objc::release(m, modes);
    }
    m.fw.foundation.undo_event_groups.retain(|(_, u)| *u != this);
    free_object(m, this);
}

macro_rules! names {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr {
            let s = get_or_constant(m, $v);
            let cell = m.alloc_static(4);
            m.mem_mut().write_u32(cell, s);
            cell
        })*
    };
}

names! {
    checkpoint_name => CHECKPOINT,
    will_undo_name => WILL_UNDO,
    will_redo_name => WILL_REDO,
    did_undo_name => DID_UNDO,
    did_redo_name => DID_REDO,
    did_open_name => DID_OPEN,
    will_close_name => WILL_CLOSE,
    did_close_name => DID_CLOSE,
    discardable_key => DISCARDABLE_KEY,
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSUndoManagerCheckpointNotification", checkpoint_name),
    ("_NSUndoManagerWillUndoChangeNotification", will_undo_name),
    ("_NSUndoManagerWillRedoChangeNotification", will_redo_name),
    ("_NSUndoManagerDidUndoChangeNotification", did_undo_name),
    ("_NSUndoManagerDidRedoChangeNotification", did_redo_name),
    ("_NSUndoManagerDidOpenUndoGroupNotification", did_open_name),
    ("_NSUndoManagerWillCloseUndoGroupNotification", will_close_name),
    ("_NSUndoManagerDidCloseUndoGroupNotification", did_close_name),
    ("_NSUndoManagerGroupIsDiscardableKey", discardable_key),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSUndoManager",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("registerUndoWithTarget:selector:object:", register_selector),
        ("registerUndoWithTarget:handler:", register_handler),
        ("prepareWithInvocationTarget:", prepare_with_invocation_target),
        ("methodSignatureForSelector:", method_signature),
        ("forwardInvocation:", forward_invocation),
        ("undo", undo),
        ("undoNestedGroup", undo_nested_group),
        ("redo", redo),
        ("beginUndoGrouping", begin_undo_grouping),
        ("endUndoGrouping", end_undo_grouping),
        ("groupingLevel", grouping_level),
        ("canUndo", can_undo),
        ("canRedo", can_redo),
        ("isUndoing", is_undoing),
        ("isRedoing", is_redoing),
        ("groupsByEvent", groups_by_event),
        ("setGroupsByEvent:", set_groups_by_event),
        ("levelsOfUndo", levels_of_undo),
        ("setLevelsOfUndo:", set_levels_of_undo),
        ("runLoopModes", run_loop_modes),
        ("setRunLoopModes:", set_run_loop_modes),
        ("disableUndoRegistration", disable_registration),
        ("enableUndoRegistration", enable_registration),
        ("isUndoRegistrationEnabled", registration_enabled),
        ("removeAllActions", remove_all_actions),
        ("removeAllActionsWithTarget:", remove_actions_with_target),
        ("setActionName:", set_action_name),
        ("setActionIsDiscardable:", set_action_is_discardable),
        ("undoActionIsDiscardable", undo_action_is_discardable),
        ("redoActionIsDiscardable", redo_action_is_discardable),
        ("undoActionName", undo_action_name),
        ("redoActionName", redo_action_name),
        ("undoMenuItemTitle", undo_menu_item_title),
        ("redoMenuItemTitle", redo_menu_item_title),
        ("undoMenuTitleForUndoActionName:", undo_menu_title_for),
        ("redoMenuTitleForUndoActionName:", redo_menu_title_for),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::dyld::host_fn_trampoline;
    use crate::objc::{self, Id};
    use crate::testbench::Bench;
    use crate::Machine;
    use std::cell::RefCell;

    thread_local! {
        static UNDONE: RefCell<Vec<Id>> = const { RefCell::new(Vec::new()) };
    }

    fn record(m: &mut Machine) {
        let (_block, target): (u32, Id) = m.args();
        UNDONE.with(|d| d.borrow_mut().push(target));
    }

    fn handler_block(b: &mut Bench) -> u32 {
        let invoke = host_fn_trampoline(&mut b.m, "<test undo handler>", record);
        let descriptor = b.bytes(&[0u32, 20, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let isa = objc::class_named(&b.m, "__NSMallocBlock__");
        b.bytes(&[isa, (1 << 24) | 2, 0, invoke, descriptor].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>())
    }

    fn undone() -> Vec<Id> {
        UNDONE.with(|d| std::mem::take(&mut *d.borrow_mut()))
    }

    fn manager(b: &mut Bench) -> Id {
        let u = b.class_msg("NSUndoManager", "alloc", &[]);
        b.msg(u, "init", &[])
    }

    #[test]
    fn grouped_selector_actions_move_between_undo_and_redo() {
        let mut b = Bench::new();
        let u = manager(&mut b);
        let s = b.class_msg("NSMutableString", "string", &[]);
        let hello = b.string("hello");
        let sel = objc::sel(&mut b.m, "setString:");
        b.msg(u, "beginUndoGrouping", &[]);
        b.msg(u, "registerUndoWithTarget:selector:object:", &[s, sel, hello]);
        let name = b.string("Typing");
        b.msg(u, "setActionName:", &[name]);
        b.msg(u, "endUndoGrouping", &[]);
        assert_eq!(b.msg(u, "canUndo", &[]) & 0xff, 1);
        assert_eq!(b.msg(u, "canRedo", &[]) & 0xff, 0);
        let title = b.msg(u, "undoMenuItemTitle", &[]);
        assert_eq!(b.to_string(title).as_deref(), Some("Undo Typing"));
        b.msg(u, "undo", &[]);
        assert_eq!(b.to_string(s).as_deref(), Some("hello"));
        assert_eq!(b.msg(u, "canUndo", &[]) & 0xff, 0);
        assert_eq!(b.msg(u, "canRedo", &[]) & 0xff, 0);
        b.msg(u, "beginUndoGrouping", &[]);
        let empty = b.string("");
        b.msg(u, "registerUndoWithTarget:selector:object:", &[s, sel, empty]);
        b.msg(u, "endUndoGrouping", &[]);
        b.msg(u, "undo", &[]);
        assert_eq!(b.to_string(s).as_deref(), Some(""));
        assert_eq!(b.msg(u, "canRedo", &[]) & 0xff, 0);
        b.msg(u, "removeAllActions", &[]);
        assert_eq!(b.msg(u, "canUndo", &[]) & 0xff, 0);
    }

    #[test]
    fn invocation_targets_record_forwarded_messages() {
        let mut b = Bench::new();
        let u = manager(&mut b);
        let s = b.class_msg("NSMutableString", "string", &[]);
        let old = b.string("before");
        b.msg(s, "setString:", &[old]);
        let proxy = b.msg(u, "prepareWithInvocationTarget:", &[s]);
        assert_eq!(proxy, u);
        let saved = b.string("before");
        b.msg(proxy, "setString:", &[saved]);
        let now = b.string("after");
        b.msg(s, "setString:", &[now]);
        crate::foundation::runloop::run_due(&mut b.m);
        assert_eq!(b.msg(u, "canUndo", &[]) & 0xff, 1);
        b.msg(u, "undo", &[]);
        assert_eq!(b.to_string(s).as_deref(), Some("before"));
    }

    #[test]
    fn handlers_group_by_event_until_the_run_loop_turns() {
        let mut b = Bench::new();
        undone();
        let u = manager(&mut b);
        let block = handler_block(&mut b);
        let t1 = b.class_msg("NSObject", "new", &[]);
        let t2 = b.class_msg("NSObject", "new", &[]);
        b.msg(u, "registerUndoWithTarget:handler:", &[t1, block]);
        b.msg(u, "registerUndoWithTarget:handler:", &[t2, block]);
        assert_eq!(b.msg(u, "groupingLevel", &[]), 1);
        crate::foundation::runloop::run_due(&mut b.m);
        assert_eq!(b.msg(u, "groupingLevel", &[]), 0);
        b.msg(u, "registerUndoWithTarget:handler:", &[t1, block]);
        b.msg(u, "undo", &[]);
        assert_eq!(undone(), vec![t1]);
        b.msg(u, "undo", &[]);
        assert_eq!(undone(), vec![t2, t1]);
        assert_eq!(b.msg(u, "canUndo", &[]) & 0xff, 0);
    }

    #[test]
    fn levels_disable_and_remove_by_target() {
        let mut b = Bench::new();
        undone();
        let u = manager(&mut b);
        b.msg(u, "setGroupsByEvent:", &[0]);
        let block = handler_block(&mut b);
        let t1 = b.class_msg("NSObject", "new", &[]);
        let t2 = b.class_msg("NSObject", "new", &[]);
        b.msg(u, "setLevelsOfUndo:", &[2]);
        for t in [t1, t2, t1] {
            b.msg(u, "beginUndoGrouping", &[]);
            b.msg(u, "registerUndoWithTarget:handler:", &[t, block]);
            b.msg(u, "endUndoGrouping", &[]);
        }
        b.msg(u, "disableUndoRegistration", &[]);
        b.msg(u, "beginUndoGrouping", &[]);
        b.msg(u, "registerUndoWithTarget:handler:", &[t2, block]);
        b.msg(u, "endUndoGrouping", &[]);
        assert_eq!(b.msg(u, "isUndoRegistrationEnabled", &[]) & 0xff, 0);
        b.msg(u, "enableUndoRegistration", &[]);
        b.msg(u, "removeAllActionsWithTarget:", &[t1]);
        b.msg(u, "undo", &[]);
        assert_eq!(undone(), vec![t2]);
        assert_eq!(b.msg(u, "canUndo", &[]) & 0xff, 0);
    }
}

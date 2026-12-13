use super::{ext, ext_get, ext_take};
use crate::foundation::string::to_rust;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const STYLE_ACTION_SHEET: i32 = 0;
const STYLE_ALERT: i32 = 1;
const ACTION_CANCEL: i32 = 1;
const ACTION_DESTRUCTIVE: i32 = 2;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct AlertControllerData {
    message: Id,
    style: i32,
    actions: Vec<Id>,
    preferred: Id,
    order: Vec<usize>,
    #[serde(default)]
    fields: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ActionData {
    title: Id,
    style: i32,
    handler: GuestPtr,
    enabled: bool,
}

fn action_data(m: &Machine, a: Id) -> Option<&ActionData> {
    m.objc.host::<ActionData>(a)
}

fn super_call(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or_else(|| m.crash(&format!("UIViewController does not implement {sel}")));
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn copy_or_nil(m: &mut Machine, s: Id) -> Id {
    if s == NIL {
        NIL
    } else {
        msg(m, s, "copy", &[])
    }
}

fn controller_with_title(m: &mut Machine) {
    let (cls, _sel, title, message, style): (Class, Sel, Id, Id, i32) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    if title != NIL {
        msg(m, o, "setTitle:", &[title]);
    }
    let message = copy_or_nil(m, message);
    let d = ext::<AlertControllerData>(m, o);
    d.message = message;
    d.style = style;
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn message(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<AlertControllerData>(m, this).map(|d| d.message).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_message(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let s = copy_or_nil(m, s);
    let old = std::mem::replace(&mut ext::<AlertControllerData>(m, this).message, s);
    objc::release(m, old);
}

fn preferred_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<AlertControllerData>(m, this).map(|d| d.style).unwrap_or(STYLE_ACTION_SHEET);
    m.ret_i32(r);
}

fn actions(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = ext_get::<AlertControllerData>(m, this).map(|d| d.actions.clone()).unwrap_or_default();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn add_action(m: &mut Machine) {
    let (this, _sel, action): (Id, Sel, Id) = m.args();
    let Some(style) = action_data(m, action).map(|a| a.style) else {
        objc::raise_exception(m, "NSInvalidArgumentException", "UIAlertController addAction: expects a UIAlertAction");
    };
    let existing = ext_get::<AlertControllerData>(m, this).map(|d| d.actions.clone()).unwrap_or_default();
    if style == ACTION_CANCEL && existing.iter().any(|a| action_data(m, *a).is_some_and(|d| d.style == ACTION_CANCEL)) {
        objc::raise_exception(m, "NSInternalInconsistencyException", "UIAlertController can only have one action with a style of UIAlertActionStyleCancel");
    }
    let action = objc::retain(m, action);
    ext::<AlertControllerData>(m, this).actions.push(action);
}

fn preferred_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<AlertControllerData>(m, this).map(|d| d.preferred).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_preferred_action(m: &mut Machine) {
    let (this, _sel, action): (Id, Sel, Id) = m.args();
    let known = ext_get::<AlertControllerData>(m, this).is_some_and(|d| action == NIL || d.actions.contains(&action));
    if !known {
        objc::raise_exception(m, "NSInternalInconsistencyException", "The preferred action must be one of the actions of the UIAlertController");
    }
    ext::<AlertControllerData>(m, this).preferred = action;
}

fn add_text_field(m: &mut Machine) {
    let (this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let style = ext_get::<AlertControllerData>(m, this).map(|d| d.style).unwrap_or(STYLE_ACTION_SHEET);
    if style != STYLE_ALERT {
        objc::raise_exception(m, "NSInternalInconsistencyException", "Text fields can only be added to an alert controller of style UIAlertControllerStyleAlert");
    }
    let cls = objc::class_named(m, "UITextField");
    let field = msg(m, cls, "alloc", &[]);
    let field = msg(m, field, "initWithFrame:", &[0, 0, 238f32.to_bits(), 24f32.to_bits()]);
    ext::<AlertControllerData>(m, this).fields.push(field);
    if handler != 0 {
        let invoke = m.mem().read_u32(handler + 12);
        m.call_guest(invoke, &[handler, field]);
    }
}

fn fields_of(m: &Machine, this: Id) -> Vec<Id> {
    ext_get::<AlertControllerData>(m, this).map(|d| d.fields.clone()).unwrap_or_default()
}

pub fn resign_fields(m: &mut Machine, this: Id) {
    for f in fields_of(m, this) {
        super::textinput::end_editing(m, f, true);
    }
}

fn text_fields(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let fields = fields_of(m, this);
    let r = if fields.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &fields) };
    m.ret_u32(r);
}

fn controller_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<AlertControllerData>(m, this) {
        let mut all = d.actions.clone();
        all.extend_from_slice(&d.fields);
        all.push(d.message);
        crate::foundation::util::release_all(m, &all);
    }
    super_call(m, this, "dealloc", &[]);
}

fn display_order(m: &Machine, actions: &[Id], style: i32) -> Vec<usize> {
    let cancel = actions.iter().position(|a| action_data(m, *a).is_some_and(|d| d.style == ACTION_CANCEL));
    let mut order: Vec<usize> = (0..actions.len()).filter(|i| Some(*i) != cancel).collect();
    match cancel {
        Some(c) if style != STYLE_ACTION_SHEET && actions.len() == 2 => order.insert(0, c),
        Some(c) => order.push(c),
        None => {}
    }
    order
}

pub fn show(m: &mut Machine, this: Id) {
    let (message, style, list, preferred) = match ext_get::<AlertControllerData>(m, this) {
        Some(d) => (d.message, d.style, d.actions.clone(), d.preferred),
        None => (NIL, STYLE_ACTION_SHEET, Vec::new(), NIL),
    };
    let title = msg(m, this, "title", &[]);
    let title = if title == NIL { String::new() } else { to_rust(m, title) };
    let message = if message == NIL { String::new() } else { to_rust(m, message) };
    let order = if style == STYLE_ACTION_SHEET { (0..list.len()).collect() } else { display_order(m, &list, style) };
    let labels: Vec<String> = order
        .iter()
        .map(|i| {
            let t = action_data(m, list[*i]).map(|d| d.title).unwrap_or(NIL);
            if t == NIL {
                String::new()
            } else {
                to_rust(m, t)
            }
        })
        .collect();
    let position = |want: &dyn Fn(&ActionData) -> bool| order.iter().position(|i| action_data(m, list[*i]).is_some_and(want));
    let cancel = position(&|d| d.style == ACTION_CANCEL);
    let destructive = position(&|d| d.style == ACTION_DESTRUCTIVE);
    let emphasized = if preferred != NIL { order.iter().position(|i| list[*i] == preferred) } else { cancel };
    ext::<AlertControllerData>(m, this).order = order;
    if style == STYLE_ACTION_SHEET {
        let heading = if message.is_empty() { title } else if title.is_empty() { message } else { format!("{title}\n{message}") };
        super::alert_dialog::show_sheet(m, this, &heading, &labels, cancel, destructive);
    } else {
        super::alert_dialog::show_styled(m, this, &title, &message, &labels, emphasized, destructive);
        let fields = fields_of(m, this);
        if let Some(first) = fields.first() {
            super::alert_dialog::attach_fields(m, this, &fields);
            super::textinput::begin_editing(m, *first);
        }
    }
}

pub fn clicked(m: &mut Machine, this: Id, index: i32) {
    let action = ext_get::<AlertControllerData>(m, this)
        .and_then(|d| d.order.get(index as usize).and_then(|i| d.actions.get(*i)).copied())
        .unwrap_or(NIL);
    if action != NIL && action_data(m, action).is_some_and(|d| !d.enabled) {
        show(m, this);
        return;
    }
    objc::retain(m, this);
    resign_fields(m, this);
    let presenter = super::controller::links(m, this).presenting;
    if presenter != NIL {
        super::controller::dismiss_presented(m, presenter, true, 0);
    }
    let handler = action_data(m, action).map(|d| d.handler).unwrap_or(0);
    if handler != 0 {
        crate::foundation::runloop::call_block_later(m, handler, &[action]);
    }
    objc::release(m, this);
}

fn action_with_title(m: &mut Machine) {
    let (cls, _sel, title, style, handler): (Class, Sel, Id, i32, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let title = copy_or_nil(m, title);
    let handler = copy_block(m, handler);
    m.objc.set_host(o, ActionData { title, style, handler, enabled: true });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn action_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = action_data(m, this).map(|d| d.title).unwrap_or(NIL);
    m.ret_u32(r);
}

fn action_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = action_data(m, this).map(|d| d.style).unwrap_or(0);
    m.ret_i32(r);
}

fn action_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = action_data(m, this).is_some_and(|d| d.enabled);
    m.ret_bool(r);
}

fn action_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    if let Some(d) = m.objc.host_mut::<ActionData>(this) {
        d.enabled = v;
    }
}

fn action_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let Some((title, style, handler, enabled)) = action_data(m, this).map(|d| (d.title, d.style, d.handler, d.enabled)) else {
        m.ret_u32(NIL);
        return;
    };
    let cls = objc::class_of_receiver(m, this);
    let o = alloc_object(m, cls);
    let title = objc::retain(m, title);
    let handler = copy_block(m, handler);
    m.objc.set_host(o, ActionData { title, style, handler, enabled });
    m.ret_u32(o);
}

fn action_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((title, handler)) = action_data(m, this).map(|d| (d.title, d.handler)) {
        objc::release(m, title);
        release_block(m, handler);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIAlertController",
        superclass: Some("UIViewController"),
        class_methods: &[("alertControllerWithTitle:message:preferredStyle:", controller_with_title)],
        instance_methods: &[
            ("message", message),
            ("setMessage:", set_message),
            ("preferredStyle", preferred_style),
            ("actions", actions),
            ("addAction:", add_action),
            ("preferredAction", preferred_action),
            ("setPreferredAction:", set_preferred_action),
            ("addTextFieldWithConfigurationHandler:", add_text_field),
            ("textFields", text_fields),
            ("dealloc", controller_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIAlertAction",
        superclass: Some("NSObject"),
        class_methods: &[("actionWithTitle:style:handler:", action_with_title)],
        instance_methods: &[
            ("title", action_title),
            ("style", action_style),
            ("isEnabled", action_enabled),
            ("setEnabled:", action_set_enabled),
            ("copyWithZone:", action_copy),
            ("dealloc", action_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::dyld::host_fn_trampoline;
    use crate::objc::{self, msg, Id, NIL};
    use crate::testbench::Bench;
    use crate::Machine;

    fn configure(m: &mut Machine) {
        let (_block, field): (u32, Id) = m.args();
        let s = crate::foundation::string::new_autoreleased(m, "Name");
        msg(m, field, "setPlaceholder:", &[s]);
    }

    fn configure_block(b: &mut Bench) -> u32 {
        let invoke = host_fn_trampoline(&mut b.m, "<test text field configuration>", configure);
        let descriptor = b.bytes(&[0u32, 20, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let isa = objc::class_named(&b.m, "__NSMallocBlock__");
        b.bytes(&[isa, (1 << 24) | 2, 0, invoke, descriptor].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>())
    }

    #[test]
    fn alert_text_fields_are_configured_and_listed() {
        let mut b = Bench::new();
        let title = b.string("Sign in");
        let alert = b.class_msg("UIAlertController", "alertControllerWithTitle:message:preferredStyle:", &[title, NIL, 1]);
        assert_eq!(b.msg(alert, "textFields", &[]), NIL);
        let block = configure_block(&mut b);
        b.msg(alert, "addTextFieldWithConfigurationHandler:", &[block]);
        b.msg(alert, "addTextFieldWithConfigurationHandler:", &[NIL]);
        let fields = b.msg(alert, "textFields", &[]);
        assert_eq!(b.msg(fields, "count", &[]), 2);
        let first = b.msg(fields, "objectAtIndex:", &[0]);
        assert!(objc::is_kind_of(&b.m, first, "UITextField"));
        let placeholder = b.msg(first, "placeholder", &[]);
        assert_eq!(b.to_string(placeholder).as_deref(), Some("Name"));
        let second = b.msg(fields, "objectAtIndex:", &[1]);
        assert_eq!(b.msg(second, "placeholder", &[]), NIL);
    }
}

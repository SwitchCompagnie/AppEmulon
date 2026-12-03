use super::geometry::Rect;
use super::color::ColorData;
use super::{ext, ext_get};
use crate::objc::{self, msg, msg_send, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SearchBar {
    field: Id,
    delegate: Id,
    shows_cancel: bool,
    bar_style: u32,
    tint: Id,
    prompt: Id,
}

fn data(m: &mut Machine, this: Id) -> &mut SearchBar {
    ext::<SearchBar>(m, this)
}

fn field(m: &mut Machine, this: Id) -> Id {
    data(m, this).field
}

fn super_init_frame(m: &mut Machine, this: Id, r: Rect) -> Id {
    let cls = objc::class_named(m, "UIView");
    let sel = objc::sel(m, "initWithFrame:");
    let imp = objc::lookup_from_class(m, this, cls, sel);
    m.call_guest(imp, &[this, sel, r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]).0
}

fn setup(m: &mut Machine, this: Id, r: Rect) {
    let bg = super::color::new_color(m, ColorData { r: 0.73, g: 0.77, b: 0.80, a: 1.0 });
    msg(m, this, "setBackgroundColor:", &[bg]);
    objc::release(m, bg);
    let cls = objc::class_named(m, "UITextField");
    let f = msg(m, cls, "alloc", &[]);
    let fr = Rect::new(7.0, 7.0, (r.w - 14.0).max(0.0), (r.h - 14.0).max(0.0));
    let f = msg(m, f, "initWithFrame:", &[fr.x.to_bits(), fr.y.to_bits(), fr.w.to_bits(), fr.h.to_bits()]);
    msg(m, f, "setBorderStyle:", &[3]);
    msg(m, f, "setAutoresizingMask:", &[2]);
    msg(m, f, "setReturnKeyType:", &[6]);
    msg(m, f, "setDelegate:", &[this]);
    msg(m, this, "addSubview:", &[f]);
    data(m, this).field = f;
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let s = super_init_frame(m, this, r);
    if s != NIL {
        let r = if r.h <= 0.0 { Rect::new(r.x, r.y, r.w, 44.0) } else { r };
        setup(m, s, r);
    }
    m.ret_u32(s);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = Rect::new(0.0, 0.0, 320.0, 44.0);
    let s = super_init_frame(m, this, r);
    if s != NIL {
        setup(m, s, r);
    }
    m.ret_u32(s);
}

fn forward_get(m: &mut Machine, sel: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let f = field(m, this);
    let r = if f == NIL { 0 } else { msg(m, f, sel, &[]) };
    m.ret_u32(r);
}

fn forward_set(m: &mut Machine, sel: &str) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let f = field(m, this);
    if f != NIL {
        msg(m, f, sel, &[v]);
    }
}

fn text(m: &mut Machine) {
    forward_get(m, "text")
}

fn set_text(m: &mut Machine) {
    forward_set(m, "setText:")
}

fn placeholder(m: &mut Machine) {
    forward_get(m, "placeholder")
}

fn set_placeholder(m: &mut Machine) {
    forward_set(m, "setPlaceholder:")
}

fn keyboard_type(m: &mut Machine) {
    forward_get(m, "keyboardType")
}

fn set_keyboard_type(m: &mut Machine) {
    forward_set(m, "setKeyboardType:")
}

fn autocorrection(m: &mut Machine) {
    forward_get(m, "autocorrectionType")
}

fn set_autocorrection(m: &mut Machine) {
    forward_set(m, "setAutocorrectionType:")
}

fn autocapitalization(m: &mut Machine) {
    forward_get(m, "autocapitalizationType")
}

fn set_autocapitalization(m: &mut Machine) {
    forward_set(m, "setAutocapitalizationType:")
}

fn become_first(m: &mut Machine) {
    forward_get(m, "becomeFirstResponder")
}

fn resign_first(m: &mut Machine) {
    forward_get(m, "resignFirstResponder")
}

fn is_first(m: &mut Machine) {
    forward_get(m, "isFirstResponder")
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
}

fn shows_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).shows_cancel;
    m.ret_bool(r);
}

fn set_shows_cancel(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).shows_cancel = v & 0xff != 0;
}

fn set_shows_cancel_animated(m: &mut Machine) {
    let (this, _sel, v, _anim): (Id, Sel, u32, u32) = m.args();
    data(m, this).shows_cancel = v & 0xff != 0;
}

fn bar_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).bar_style;
    m.ret_u32(r);
}

fn set_bar_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).bar_style = v;
}

fn set_retained(m: &mut Machine, this: Id, v: Id, pick: fn(&mut SearchBar) -> &mut Id) {
    let v = objc::retain(m, v);
    let old = std::mem::replace(pick(data(m, this)), v);
    objc::release(m, old);
}

fn tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).tint;
    m.ret_u32(r);
}

fn set_tint(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_retained(m, this, v, |d| &mut d.tint);
}

fn prompt(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).prompt;
    m.ret_u32(r);
}

fn set_prompt(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    set_retained(m, this, v, |d| &mut d.prompt);
    objc::release(m, v);
}

fn ask(m: &mut Machine, this: Id, sel: &str, args: &[u32], default: bool) -> bool {
    let d = ext_get::<SearchBar>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if d == NIL || !objc::responds_to(m, d, sel) {
        return default;
    }
    let s = objc::sel(m, sel);
    let mut all = vec![this];
    all.extend_from_slice(args);
    msg_send(m, d, s, &all).0 & 0xff != 0
}

fn tell(m: &mut Machine, this: Id, sel: &str, args: &[u32]) {
    ask(m, this, sel, args, false);
}

fn tf_should_begin(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    let r = ask(m, this, "searchBarShouldBeginEditing:", &[], true);
    m.ret_bool(r);
}

fn tf_did_begin(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    tell(m, this, "searchBarTextDidBeginEditing:", &[]);
}

fn tf_should_end(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    let r = ask(m, this, "searchBarShouldEndEditing:", &[], true);
    m.ret_bool(r);
}

fn tf_did_end(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    tell(m, this, "searchBarTextDidEndEditing:", &[]);
}

fn tf_should_return(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    tell(m, this, "searchBarSearchButtonClicked:", &[]);
    m.ret_bool(true);
}

fn tf_should_change(m: &mut Machine) {
    let (this, _sel, _f, loc, len, repl): (Id, Sel, Id, u32, u32, Id) = m.args();
    let ok = ask(m, this, "searchBar:shouldChangeTextInRange:replacementText:", &[loc, len, repl], true);
    if ok {
        let s = objc::sel(m, "_appemulonSearchTextChanged:");
        crate::foundation::runloop::schedule_perform_current(m, this, s, NIL, 0.0);
    }
    m.ret_bool(ok);
}

fn text_changed(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let f = field(m, this);
    let t = if f == NIL { NIL } else { msg(m, f, "text", &[]) };
    tell(m, this, "searchBar:textDidChange:", &[t]);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = super::ext_take::<SearchBar>(m, this) {
        if d.field != NIL {
            msg(m, d.field, "setDelegate:", &[NIL]);
        }
        crate::foundation::util::release_all(m, &[d.field, d.tint, d.prompt]);
    }
    let cls = objc::class_named(m, "UIView");
    let sel = objc::sel(m, "dealloc");
    let imp = objc::lookup_from_class(m, this, cls, sel);
    m.call_guest(imp, &[this, sel]);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UISearchBar",
    superclass: Some("UIView"),
    class_methods: &[],
    instance_methods: &[
        ("init", init),
        ("initWithFrame:", init_with_frame),
        ("text", text),
        ("setText:", set_text),
        ("placeholder", placeholder),
        ("setPlaceholder:", set_placeholder),
        ("keyboardType", keyboard_type),
        ("setKeyboardType:", set_keyboard_type),
        ("autocorrectionType", autocorrection),
        ("setAutocorrectionType:", set_autocorrection),
        ("autocapitalizationType", autocapitalization),
        ("setAutocapitalizationType:", set_autocapitalization),
        ("becomeFirstResponder", become_first),
        ("resignFirstResponder", resign_first),
        ("isFirstResponder", is_first),
        ("delegate", delegate),
        ("setDelegate:", set_delegate),
        ("showsCancelButton", shows_cancel),
        ("setShowsCancelButton:", set_shows_cancel),
        ("setShowsCancelButton:animated:", set_shows_cancel_animated),
        ("barStyle", bar_style),
        ("setBarStyle:", set_bar_style),
        ("tintColor", tint),
        ("setTintColor:", set_tint),
        ("prompt", prompt),
        ("setPrompt:", set_prompt),
        ("textFieldShouldBeginEditing:", tf_should_begin),
        ("textFieldDidBeginEditing:", tf_did_begin),
        ("textFieldShouldEndEditing:", tf_should_end),
        ("textFieldDidEndEditing:", tf_did_end),
        ("textFieldShouldReturn:", tf_should_return),
        ("textField:shouldChangeCharactersInRange:replacementString:", tf_should_change),
        ("_appemulonSearchTextChanged:", text_changed),
        ("dealloc", dealloc),
    ],
},
    ClassTemplate { name: "UISearchDisplayController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];



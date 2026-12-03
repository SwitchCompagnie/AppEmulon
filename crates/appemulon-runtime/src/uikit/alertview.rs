use super::geometry::Rect;
use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AlertData {
    pub title: Id,
    pub message: Id,
    pub delegate: Id,
    pub buttons: Vec<Id>,
    pub cancel_index: i32,
    pub visible: bool,
}

fn alert(m: &mut Machine, this: Id) -> &mut AlertData {
    if !m.fw.uikit.alert_data.contains_key(&this) {
        m.fw.uikit.alert_data.insert(this, AlertData { title: NIL, message: NIL, delegate: NIL, buttons: Vec::new(), cancel_index: -1, visible: false });
    }
    m.fw.uikit.alert_data.get_mut(&this).expect("alert")
}

fn alert_init(m: &mut Machine) {
    let (this, _sel, title, message, delegate, cancel, mut va): (Id, Sel, Id, Id, Id, Id, crate::abi::VaList) = m.args();
    super::view::init_view(m, this, Rect::new(0.0, 0.0, 284.0, 141.0));
    let title = objc::msg(m, title, "copy", &[]);
    let message = objc::msg(m, message, "copy", &[]);
    let mut buttons = Vec::new();
    let mut cancel_index = -1;
    if cancel != NIL {
        cancel_index = 0;
        buttons.push(objc::msg(m, cancel, "copy", &[]));
    }
    loop {
        let b: Id = va.next(m);
        if b == NIL {
            break;
        }
        buttons.push(objc::msg(m, b, "copy", &[]));
    }
    let d = alert(m, this);
    d.title = title;
    d.message = message;
    d.delegate = delegate;
    d.buttons = buttons;
    d.cancel_index = cancel_index;
    m.ret_u32(this);
}

fn alert_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).title;
    m.ret_u32(r);
}

fn alert_set_title(m: &mut Machine) {
    let (this, _sel, title): (Id, Sel, Id) = m.args();
    let t = if title == NIL { NIL } else { objc::msg(m, title, "copy", &[]) };
    let old = std::mem::replace(&mut alert(m, this).title, t);
    objc::release(m, old);
}

fn alert_message(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).message;
    m.ret_u32(r);
}

fn alert_set_message(m: &mut Machine) {
    let (this, _sel, message): (Id, Sel, Id) = m.args();
    let t = if message == NIL { NIL } else { objc::msg(m, message, "copy", &[]) };
    let old = std::mem::replace(&mut alert(m, this).message, t);
    objc::release(m, old);
}

fn alert_add_button(m: &mut Machine) {
    let (this, _sel, title): (Id, Sel, Id) = m.args();
    let t = objc::msg(m, title, "copy", &[]);
    let d = alert(m, this);
    d.buttons.push(t);
    let r = d.buttons.len() as i32 - 1;
    m.ret_i32(r);
}

fn alert_cancel_index(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).cancel_index;
    m.ret_i32(r);
}

fn alert_set_cancel_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    alert(m, this).cancel_index = i;
}

fn alert_number_of_buttons(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).buttons.len() as i32;
    m.ret_i32(r);
}

fn alert_button_title(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    let r = alert(m, this).buttons.get(i as usize).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn alert_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    alert(m, this).delegate = d;
}

fn alert_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).delegate;
    m.ret_u32(r);
}

fn alert_show(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if alert(m, this).visible {
        return;
    }
    alert(m, this).visible = true;
    objc::retain(m, this);
    let delegate = alert(m, this).delegate;
    if objc::responds_to(m, delegate, "willPresentAlertView:") {
        msg(m, delegate, "willPresentAlertView:", &[this]);
    }
    if !alert(m, this).visible {
        return;
    }
    let title = alert(m, this).title;
    let message = alert(m, this).message;
    let buttons = alert(m, this).buttons.clone();
    let t = to_rust(m, title);
    let msgtxt = to_rust(m, message);
    let labels: Vec<String> = buttons.iter().map(|b| to_rust(m, *b)).collect();
    super::alert_dialog::show(m, this, &t, &msgtxt, &labels);
    if objc::responds_to(m, delegate, "didPresentAlertView:") {
        msg(m, delegate, "didPresentAlertView:", &[this]);
    }
}

pub fn dismiss_alert(m: &mut Machine, this: Id, index: i32) {
    if !alert(m, this).visible {
        return;
    }
    let delegate = alert(m, this).delegate;
    if index >= 0 && objc::responds_to(m, delegate, "alertView:clickedButtonAtIndex:") {
        msg(m, delegate, "alertView:clickedButtonAtIndex:", &[this, index as u32]);
    }
    if objc::responds_to(m, delegate, "alertView:willDismissWithButtonIndex:") {
        msg(m, delegate, "alertView:willDismissWithButtonIndex:", &[this, index as u32]);
    }
    alert(m, this).visible = false;
    if objc::responds_to(m, delegate, "alertView:didDismissWithButtonIndex:") {
        msg(m, delegate, "alertView:didDismissWithButtonIndex:", &[this, index as u32]);
    }
    objc::release(m, this);
}

fn alert_dismiss(m: &mut Machine) {
    let (this, _sel, index, _animated): (Id, Sel, i32, bool) = m.args();
    let delegate = alert(m, this).delegate;
    if objc::responds_to(m, delegate, "alertView:willDismissWithButtonIndex:") && alert(m, this).visible {
        msg(m, delegate, "alertView:willDismissWithButtonIndex:", &[this, index as u32]);
    }
    if alert(m, this).visible {
        alert(m, this).visible = false;
        super::alert_dialog::remove(m, this);
        if objc::responds_to(m, delegate, "alertView:didDismissWithButtonIndex:") {
            msg(m, delegate, "alertView:didDismissWithButtonIndex:", &[this, index as u32]);
        }
        objc::release(m, this);
    }
}

fn alert_is_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = alert(m, this).visible;
    m.ret_bool(r);
}

fn alert_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.alert_data.remove(&this) {
        let mut all = d.buttons.clone();
        all.push(d.title);
        all.push(d.message);
        crate::foundation::util::release_all(m, &all);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIAlertView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            (
                "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:",
                alert_init,
            ),
            ("addButtonWithTitle:", alert_add_button),
            ("title", alert_title),
            ("setTitle:", alert_set_title),
            ("message", alert_message),
            ("setMessage:", alert_set_message),
            ("cancelButtonIndex", alert_cancel_index),
            ("setCancelButtonIndex:", alert_set_cancel_index),
            ("numberOfButtons", alert_number_of_buttons),
            ("buttonTitleAtIndex:", alert_button_title),
            ("setDelegate:", alert_set_delegate),
            ("delegate", alert_delegate),
            ("show", alert_show),
            ("dismissWithClickedButtonIndex:animated:", alert_dismiss),
            ("isVisible", alert_is_visible),
            ("dealloc", alert_dealloc),
        ],
    },
];

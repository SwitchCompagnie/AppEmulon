use super::ext;
use super::ext_get;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ControllerExtras {
    transitioning_delegate: Id,
    captures_status_bar: bool,
}

fn vc_attempt_rotation(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn vc_status_bar_update(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc_based = m.bundle.info.get("UIViewControllerBasedStatusBarAppearance").and_then(|v| v.as_boolean()).unwrap_or(true);
    if !vc_based {
        return;
    }
    let hidden = msg(m, this, "prefersStatusBarHidden", &[]) & 0xff != 0;
    m.fw.uikit.status_bar_hidden = hidden;
}

fn vc_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn vc_zero(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn vc_status_bar_animation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(1);
}

fn vc_false(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn vc_set_transitioning_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<ControllerExtras>(m, this).transitioning_delegate = d;
}

fn vc_transitioning_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ControllerExtras>(m, this).map(|e| e.transitioning_delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_set_captures_status_bar(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ControllerExtras>(m, this).captures_status_bar = v;
}

fn vc_captures_status_bar(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ControllerExtras>(m, this).is_some_and(|e| e.captures_status_bar);
    m.ret_bool(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIViewController",
        class_methods: &[("attemptRotationToDeviceOrientation", vc_attempt_rotation)],
        instance_methods: &[
            ("setNeedsStatusBarAppearanceUpdate", vc_status_bar_update),
            ("prefersStatusBarHidden", vc_false),
            ("preferredStatusBarStyle", vc_zero),
            ("preferredStatusBarUpdateAnimation", vc_status_bar_animation),
            ("childViewControllerForStatusBarHidden", vc_nil),
            ("childViewControllerForStatusBarStyle", vc_nil),
            ("isBeingPresented", vc_false),
            ("isBeingDismissed", vc_false),
            ("setTransitioningDelegate:", vc_set_transitioning_delegate),
            ("transitioningDelegate", vc_transitioning_delegate),
            ("setModalPresentationCapturesStatusBarAppearance:", vc_set_captures_status_bar),
            ("modalPresentationCapturesStatusBarAppearance", vc_captures_status_bar),
        ],
    },
];

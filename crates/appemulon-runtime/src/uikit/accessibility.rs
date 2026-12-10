use crate::objc;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::{HostFn, Machine};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Accessibility {
    pub(crate) label: Id,
    pub(crate) hint: Id,
    pub(crate) value: Id,
    pub(crate) element: Option<bool>,
    pub(crate) traits: u64,
    pub(crate) language: Id,
    #[serde(default)]
    pub(crate) elements_hidden: bool,
    #[serde(default)]
    pub(crate) view_is_modal: bool,
}

fn acc(m: &mut Machine, this: Id) -> &mut Accessibility {
    super::ext::<Accessibility>(m, this)
}

fn set_acc_obj(m: &mut Machine, this: Id, v: Id, pick: fn(&mut Accessibility) -> &mut Id) {
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(pick(acc(m, this)), v);
    objc::release(m, old);
}

fn set_acc_language(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.language);
}

fn acc_language(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.language).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_label(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.label);
}

fn acc_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.label).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_hint(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.hint);
}

fn acc_hint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.hint).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_value(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.value);
}

fn acc_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.value).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_element(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    acc(m, this).element = Some(v);
}

fn set_elements_hidden(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    acc(m, this).elements_hidden = v;
}

fn elements_hidden(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).is_some_and(|a| a.elements_hidden);
    m.ret_bool(r);
}

fn set_view_is_modal(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    acc(m, this).view_is_modal = v;
}

fn view_is_modal(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).is_some_and(|a| a.view_is_modal);
    m.ret_bool(r);
}

fn acc_element(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let explicit = super::ext_get::<Accessibility>(m, this).and_then(|a| a.element);
    let r = explicit.unwrap_or_else(|| objc::is_kind_of(m, this, "UIControl") || objc::is_kind_of(m, this, "UILabel"));
    m.ret_bool(r);
}

fn set_acc_traits(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u64) = m.args();
    acc(m, this).traits = v;
}

fn acc_traits(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.traits).unwrap_or(0);
    m.ret_u64(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSObject",
        class_methods: &[],
        instance_methods: &[
            ("setAccessibilityLanguage:", set_acc_language),
            ("accessibilityLanguage", acc_language),
            ("setAccessibilityLabel:", set_acc_label),
            ("accessibilityLabel", acc_label),
            ("setAccessibilityHint:", set_acc_hint),
            ("accessibilityHint", acc_hint),
            ("setAccessibilityValue:", set_acc_value),
            ("accessibilityValue", acc_value),
            ("setIsAccessibilityElement:", set_acc_element),
            ("isAccessibilityElement", acc_element),
            ("setAccessibilityTraits:", set_acc_traits),
            ("accessibilityTraits", acc_traits),
            ("setAccessibilityElementsHidden:", set_elements_hidden),
            ("accessibilityElementsHidden", elements_hidden),
            ("setAccessibilityViewIsModal:", set_view_is_modal),
            ("accessibilityViewIsModal", view_is_modal),
        ],
    },
];

fn post_notification(m: &mut Machine) {
    let (_notification, _argument): (u32, u32) = m.args();
}

fn default_off(m: &mut Machine) {
    m.ret_bool(false);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_UIAccessibilityPostNotification", post_notification),
    ("_UIAccessibilityIsVoiceOverRunning", default_off),
    ("_UIAccessibilityIsSwitchControlRunning", default_off),
    ("_UIAccessibilityIsGuidedAccessEnabled", default_off),
    ("_UIAccessibilityIsClosedCaptioningEnabled", default_off),
    ("_UIAccessibilityIsMonoAudioEnabled", default_off),
    ("_UIAccessibilityIsInvertColorsEnabled", default_off),
    ("_UIAccessibilityIsGrayscaleEnabled", default_off),
    ("_UIAccessibilityIsBoldTextEnabled", default_off),
    ("_UIAccessibilityIsReduceMotionEnabled", default_off),
    ("_UIAccessibilityIsReduceTransparencyEnabled", default_off),
    ("_UIAccessibilityDarkerSystemColorsEnabled", default_off),
    ("_UIAccessibilityIsSpeakScreenEnabled", default_off),
    ("_UIAccessibilityIsSpeakSelectionEnabled", default_off),
];

#[cfg(test)]
mod tests {
    #[test]
    fn default_settings_report_every_assistive_feature_off() {
        let mut b = crate::testbench::Bench::new();
        for (name, _) in super::FUNCTIONS.iter().filter(|(n, _)| *n != "_UIAccessibilityPostNotification") {
            assert_eq!(b.call_u32(name, &[]) & 0xff, 0, "{name}");
        }
    }
}

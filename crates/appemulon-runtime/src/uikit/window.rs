use crate::objc;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::Machine;
use super::ext;
use super::ext_get;

fn is_key_window(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.key_window == this;
    m.ret_bool(r);
}

fn set_screen(m: &mut Machine) {
    let (_this, _sel, screen): (Id, Sel, Id) = m.args();
    let cls = objc::class_named(m, "UIScreen");
    let main = msg(m, cls, "mainScreen", &[]);
    if screen != main {
        m.crash("-[UIWindow setScreen:] with a screen other than the main screen (external displays) is not implemented yet");
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIWindow", class_methods: &[], instance_methods: &[("isKeyWindow", is_key_window), ("setScreen:", set_screen)] },
    CategoryTemplate { class: "UIWindow", class_methods: &[], instance_methods: &[("windowLevel", window_level), ("setWindowLevel:", set_window_level), ("level", window_level), ("setLevel:", set_window_level)] },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct WindowLevel(pub f32);

fn window_level(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WindowLevel>(m, this).map(|w| w.0).unwrap_or(0.0);
    m.ret_f32(r);
}

fn set_window_level(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    ext::<WindowLevel>(m, this).0 = v;
    let mut wins = m.fw.uikit.windows.clone();
    wins.sort_by(|a, b| {
        let la = ext_get::<WindowLevel>(m, *a).map(|w| w.0).unwrap_or(0.0);
        let lb = ext_get::<WindowLevel>(m, *b).map(|w| w.0).unwrap_or(0.0);
        la.partial_cmp(&lb).unwrap_or(std::cmp::Ordering::Equal)
    });
    m.fw.uikit.windows = wins;
}

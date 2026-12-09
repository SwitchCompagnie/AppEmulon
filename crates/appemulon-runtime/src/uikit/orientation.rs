use crate::foundation::{notification, string};
use crate::objc::{msg, msg_class, Id, NIL};
use crate::Machine;

pub const PORTRAIT: i32 = 1;
pub const UPSIDE_DOWN: i32 = 2;
pub const LANDSCAPE_RIGHT: i32 = 3;
pub const LANDSCAPE_LEFT: i32 = 4;

pub fn is_valid(o: i32) -> bool {
    (PORTRAIT..=LANDSCAPE_LEFT).contains(&o)
}

pub fn is_landscape(o: i32) -> bool {
    matches!(o, LANDSCAPE_RIGHT | LANDSCAPE_LEFT)
}

fn code(name: &str) -> Option<i32> {
    match name {
        "UIInterfaceOrientationPortrait" => Some(PORTRAIT),
        "UIInterfaceOrientationPortraitUpsideDown" => Some(UPSIDE_DOWN),
        "UIInterfaceOrientationLandscapeRight" => Some(LANDSCAPE_RIGHT),
        "UIInterfaceOrientationLandscapeLeft" => Some(LANDSCAPE_LEFT),
        _ => None,
    }
}

pub fn listed(m: &Machine) -> Vec<i32> {
    m.bundle
        .info
        .get(super::app::device_key("UISupportedInterfaceOrientations"))
        .or_else(|| m.bundle.info.get("UISupportedInterfaceOrientations"))
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_string().and_then(code)).collect())
        .unwrap_or_default()
}

fn declared(m: &Machine) -> Option<i32> {
    m.bundle
        .string(super::app::device_key("UIInterfaceOrientation"))
        .or_else(|| m.bundle.string("UIInterfaceOrientation"))
        .and_then(code)
}

pub fn pick(declared: Option<i32>, listed: &[i32]) -> i32 {
    if let Some(o) = declared {
        return o;
    }
    match listed.first() {
        Some(&o) if is_landscape(o) => o,
        Some(_) if !listed.contains(&PORTRAIT) => UPSIDE_DOWN,
        _ => PORTRAIT,
    }
}

pub fn launch_interface(m: &Machine) -> i32 {
    pick(declared(m), &listed(m))
}

pub fn supported_mask(m: &Machine) -> u32 {
    let listed = listed(m);
    if listed.is_empty() {
        let all_but_upside_down = (1 << PORTRAIT) | (1 << LANDSCAPE_RIGHT) | (1 << LANDSCAPE_LEFT);
        if super::device() == super::Device::IPad {
            all_but_upside_down | (1 << UPSIDE_DOWN)
        } else {
            all_but_upside_down
        }
    } else {
        listed.iter().fold(0, |acc, o| acc | (1 << o))
    }
}

fn choice_file(m: &Machine) -> std::path::PathBuf {
    let mut name = m.bundle.sandbox.as_os_str().to_owned();
    name.push(".orientation");
    std::path::PathBuf::from(name)
}

fn stored_choice(m: &Machine) -> Option<i32> {
    let v: i32 = std::fs::read_to_string(choice_file(m)).ok()?.trim().parse().ok()?;
    is_valid(v).then_some(v)
}

pub fn launch_device(m: &Machine) -> i32 {
    stored_choice(m).unwrap_or_else(|| launch_interface(m))
}

pub fn start(m: &mut Machine) {
    let interface = launch_interface(m);
    m.fw.uikit.user_orientation = stored_choice(m);
    m.fw.uikit.status_bar_orientation = interface;
    m.fw.uikit.device_orientation = m.fw.uikit.user_orientation.unwrap_or(interface);
}

fn follow(m: &mut Machine, interface: i32) {
    if is_valid(interface) && m.fw.uikit.user_orientation.is_none() {
        super::set_device_orientation(m, interface);
    }
}

pub fn turn_by_hand(m: &mut Machine) {
    let next = match m.fw.uikit.device_orientation {
        PORTRAIT => LANDSCAPE_LEFT,
        LANDSCAPE_LEFT => UPSIDE_DOWN,
        UPSIDE_DOWN => LANDSCAPE_RIGHT,
        _ => PORTRAIT,
    };
    super::set_device_orientation(m, next);
    let file = choice_file(m);
    if next == m.fw.uikit.status_bar_orientation {
        m.fw.uikit.user_orientation = None;
        let _ = std::fs::remove_file(file);
    } else {
        m.fw.uikit.user_orientation = Some(next);
        let _ = std::fs::write(file, next.to_string());
    }
    let device = msg_class(m, "UIDevice", "currentDevice", &[]);
    let n = string::get_or_constant(m, "UIDeviceOrientationDidChangeNotification");
    let note = notification::new_notification(m, n, device, NIL);
    notification::post(m, note);
}

pub fn set_interface(m: &mut Machine, o: i32) {
    m.fw.uikit.status_bar_orientation = o;
    if !is_valid(o) {
        return;
    }
    follow(m, o);
    let mut pairs: Vec<(Id, Id)> = m.fw.uikit.root_controllers.iter().map(|(w, v)| (*w, *v)).collect();
    pairs.extend(m.fw.uikit.rotating_windows.iter().map(|(w, v)| (*w, *v)));
    for (win, vc) in pairs {
        let from = super::controller::links(m, vc).orientation;
        if from != 0 && from != o && super::controller::supports(m, vc, o) {
            rotate_controller(m, vc, win, from, o);
        }
    }
}

pub fn settle_root(m: &mut Machine) {
    let roots: Vec<(Id, Id)> = m.fw.uikit.root_controllers.iter().map(|(w, vc)| (*w, *vc)).collect();
    let Some((win, vc)) = roots.into_iter().find(|(_, vc)| *vc != NIL) else {
        return;
    };
    adopt_supported(m, vc, win);
}

pub fn adopt_supported(m: &mut Machine, vc: Id, win: Id) -> bool {
    let current = m.fw.uikit.status_bar_orientation;
    if super::controller::supports(m, vc, current) {
        return false;
    }
    let mut candidates = listed(m);
    if candidates.is_empty() {
        candidates = vec![LANDSCAPE_RIGHT, LANDSCAPE_LEFT, UPSIDE_DOWN];
    }
    let Some(o) = candidates.into_iter().find(|o| super::controller::supports(m, vc, *o)) else {
        return false;
    };
    m.fw.uikit.status_bar_orientation = o;
    follow(m, o);
    rotate_controller(m, vc, win, current, o);
    true
}

pub fn reorient_root(m: &mut Machine, vc: Id) {
    let win = m.fw.uikit.root_controllers.iter().chain(m.fw.uikit.rotating_windows.iter()).find(|(_, v)| **v == vc).map(|(w, _)| *w);
    let Some(win) = win else { return };
    let current = match super::controller::links(m, vc).orientation {
        0 => PORTRAIT,
        o => o,
    };
    let o = m.fw.uikit.status_bar_orientation;
    if super::controller::supports(m, vc, o) {
        if current != o {
            rotate_controller(m, vc, win, current, o);
        }
    } else {
        adopt_supported(m, vc, win);
    }
}

pub fn rotate_controller(m: &mut Machine, vc: Id, win: Id, from: i32, o: i32) {
    if !super::device::os_at_least(m, 8) {
        msg(m, vc, "willRotateToInterfaceOrientation:duration:", &[o as u32, 0, 0]);
        finish_rotation(m, vc, win, from, o, true);
        return;
    }
    let screen = super::screen_bounds();
    let (w, h) = if is_landscape(o) { (screen.h, screen.w) } else { (screen.w, screen.h) };
    let t = super::transition::begin_rotation(m, vc, from, o);
    msg(m, vc, "viewWillTransitionToSize:withTransitionCoordinator:", &[w.to_bits(), h.to_bits(), t]);
    let legacy = super::transition::used_legacy_rotation(m, t);
    finish_rotation(m, vc, win, from, o, legacy);
    super::transition::finish(m, t, false);
}

fn finish_rotation(m: &mut Machine, vc: Id, win: Id, from: i32, o: i32, legacy: bool) {
    super::controller::fit_to_window(m, vc, win);
    if legacy {
        msg(m, vc, "willAnimateRotationToInterfaceOrientation:duration:", &[o as u32, 0, 0]);
    }
    let v = super::controller::view_of(m, vc);
    if v != NIL {
        super::view::layout_tree(m, v);
    }
    if legacy {
        msg(m, vc, "didRotateFromInterfaceOrientation:", &[from as u32]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_orientation_from_info() {
        assert_eq!(pick(None, &[]), PORTRAIT);
        assert_eq!(pick(Some(LANDSCAPE_RIGHT), &[PORTRAIT]), LANDSCAPE_RIGHT);
        assert_eq!(pick(None, &[LANDSCAPE_LEFT, LANDSCAPE_RIGHT, UPSIDE_DOWN, PORTRAIT]), LANDSCAPE_LEFT);
        assert_eq!(pick(None, &[PORTRAIT, UPSIDE_DOWN, LANDSCAPE_LEFT, LANDSCAPE_RIGHT]), PORTRAIT);
        assert_eq!(pick(None, &[UPSIDE_DOWN, PORTRAIT, LANDSCAPE_RIGHT]), PORTRAIT);
        assert_eq!(pick(None, &[UPSIDE_DOWN]), UPSIDE_DOWN);
    }
}

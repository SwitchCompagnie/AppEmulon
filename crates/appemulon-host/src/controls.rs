use crate::{HostEvent, TouchPhase};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PadButton {
    A,
    B,
    X,
    Y,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    Back,
    Start,
    LeftStickPress,
    RightStickPress,
    Up,
    Down,
    Left,
    Right,
}

impl PadButton {
    pub const ALL: [PadButton; 16] = [
        PadButton::A,
        PadButton::B,
        PadButton::X,
        PadButton::Y,
        PadButton::LeftBumper,
        PadButton::RightBumper,
        PadButton::LeftTrigger,
        PadButton::RightTrigger,
        PadButton::Back,
        PadButton::Start,
        PadButton::LeftStickPress,
        PadButton::RightStickPress,
        PadButton::Up,
        PadButton::Down,
        PadButton::Left,
        PadButton::Right,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PadButton::A => "a",
            PadButton::B => "b",
            PadButton::X => "x",
            PadButton::Y => "y",
            PadButton::LeftBumper => "lb",
            PadButton::RightBumper => "rb",
            PadButton::LeftTrigger => "lt",
            PadButton::RightTrigger => "rt",
            PadButton::Back => "back",
            PadButton::Start => "start",
            PadButton::LeftStickPress => "l3",
            PadButton::RightStickPress => "r3",
            PadButton::Up => "up",
            PadButton::Down => "down",
            PadButton::Left => "left",
            PadButton::Right => "right",
        }
    }

    pub fn from_key(s: &str) -> Option<PadButton> {
        PadButton::ALL.into_iter().find(|b| b.key() == s)
    }

    fn finger(self) -> u32 {
        1 + PadButton::ALL.iter().position(|b| *b == self).unwrap_or(0) as u32
    }

    fn is_dpad(self) -> bool {
        matches!(self, PadButton::Up | PadButton::Down | PadButton::Left | PadButton::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Control {
    Button(PadButton),
    LeftStick,
}

impl Control {
    pub fn key(self) -> &'static str {
        match self {
            Control::Button(b) => b.key(),
            Control::LeftStick => "lstick",
        }
    }

    pub fn label(self) -> String {
        match self {
            Control::Button(b) => b.key().to_uppercase(),
            Control::LeftStick => "LEFT STICK".to_string(),
        }
    }

    pub fn from_key(s: &str) -> Option<Control> {
        if s == "lstick" {
            return Some(Control::LeftStick);
        }
        PadButton::from_key(s).map(Control::Button)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PadInput {
    Connected(String),
    Disconnected(String),
    Button(PadButton, bool),
    Axis(PadAxis, f32),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    pub zones: BTreeMap<Control, (f32, f32)>,
}

impl Profile {
    pub fn parse(text: &str) -> Profile {
        let mut zones = BTreeMap::new();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let Some(c) = Control::from_key(k.trim()) else {
                continue;
            };
            let nums: Vec<f32> = v.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            if let [x, y] = nums[..] {
                if x.is_finite() && y.is_finite() {
                    zones.insert(c, (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
                }
            }
        }
        Profile { zones }
    }

    pub fn to_text(&self) -> String {
        self.zones.iter().map(|(c, (x, y))| format!("{} = {x:.4} {y:.4}\n", c.key())).collect()
    }
}

pub fn parse_pad_script(spec: &str) -> Result<Vec<(f64, PadInput)>, String> {
    let (what, at) = spec.rsplit_once(',').ok_or("expected input,seconds")?;
    let t: f64 = at.trim().parse().map_err(|e| format!("{e}"))?;
    let (name, value) = match what.split_once('=') {
        Some((n, v)) => (n.trim(), Some(v.trim().parse::<f32>().map_err(|e| format!("{e}"))?)),
        None => (what.trim(), None),
    };
    let axis = match name {
        "lx" => Some(PadAxis::LeftX),
        "ly" => Some(PadAxis::LeftY),
        "rx" => Some(PadAxis::RightX),
        "ry" => Some(PadAxis::RightY),
        _ => None,
    };
    if let Some(a) = axis {
        let v = value.ok_or("axis needs a value")?;
        return Ok(vec![(t, PadInput::Axis(a, v.clamp(-1.0, 1.0)))]);
    }
    match name {
        "connect" => return Ok(vec![(t, PadInput::Connected("Synthetic controller".into()))]),
        "disconnect" => return Ok(vec![(t, PadInput::Disconnected("Synthetic controller".into()))]),
        _ => {}
    }
    let b = PadButton::from_key(name).ok_or_else(|| format!("unknown controller input {name}"))?;
    Ok(match value {
        Some(v) => vec![(t, PadInput::Button(b, v >= 0.5))],
        None => vec![(t, PadInput::Button(b, true)), (t + 0.1, PadInput::Button(b, false))],
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum OverlayItem {
    Banner(String),
    Hint(String),
    Marker(String, f32, f32),
    Cursor(f32, f32, bool),
}

const DEADZONE: f32 = 0.2;
const STICK_FINGER: u32 = 40;
const CURSOR_FINGER: u32 = 41;
const STICK_RADIUS: f32 = 0.09;
const CURSOR_SPEED: f32 = 0.9;
const CURSOR_VISIBLE: f64 = 2.5;
const HINT_TIME: f64 = 4.0;

fn shaped(x: f32, y: f32) -> (f32, f32) {
    let mag = (x * x + y * y).sqrt();
    if mag <= DEADZONE {
        return (0.0, 0.0);
    }
    let k = ((mag - DEADZONE) / (1.0 - DEADZONE)).min(1.0) / mag;
    (x * k, y * k)
}

pub struct Controls {
    profile: Profile,
    file: Option<PathBuf>,
    pads: Vec<String>,
    left: (f32, f32),
    right: (f32, f32),
    held: BTreeSet<PadButton>,
    fingers: BTreeMap<u32, (f32, f32)>,
    lean: (f32, f32),
    cursor: (f32, f32),
    cursor_seen: f64,
    mapping: Option<Option<Control>>,
    hint: Option<(String, Option<f64>)>,
    aspect: f32,
    last_tick: f64,
}

impl Default for Controls {
    fn default() -> Self {
        Controls {
            profile: Profile::default(),
            file: None,
            pads: Vec::new(),
            left: (0.0, 0.0),
            right: (0.0, 0.0),
            held: BTreeSet::new(),
            fingers: BTreeMap::new(),
            lean: (0.0, 0.0),
            cursor: (0.5, 0.5),
            cursor_seen: f64::NEG_INFINITY,
            mapping: None,
            hint: None,
            aspect: 1.0,
            last_tick: 0.0,
        }
    }
}

impl Controls {
    pub fn load(&mut self, path: &Path) {
        self.profile = std::fs::read_to_string(path).map(|t| Profile::parse(&t)).unwrap_or_default();
        self.file = Some(path.to_path_buf());
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn set_aspect(&mut self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.0 {
            self.aspect = aspect;
        }
    }

    pub fn is_mapping(&self) -> bool {
        self.mapping.is_some()
    }

    pub fn has_pad(&self) -> bool {
        !self.pads.is_empty()
    }

    fn save(&self) {
        let Some(path) = &self.file else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(path, self.profile.to_text()) {
            eprintln!("[controller] cannot save {}: {e}", path.display());
        }
    }

    fn show_hint(&mut self, text: String) {
        self.hint = Some((text, None));
    }

    fn finger(&mut self, id: u32, pos: (f32, f32), out: &mut Vec<HostEvent>) {
        let phase = if self.fingers.insert(id, pos).is_some() { TouchPhase::Moved } else { TouchPhase::Began };
        out.push(HostEvent::Finger { id, phase, x: pos.0, y: pos.1 });
    }

    fn lift(&mut self, id: u32, out: &mut Vec<HostEvent>) {
        if let Some((x, y)) = self.fingers.remove(&id) {
            out.push(HostEvent::Finger { id, phase: TouchPhase::Ended, x, y });
        }
    }

    fn release_all(&mut self, out: &mut Vec<HostEvent>) {
        let ids: Vec<u32> = self.fingers.keys().copied().collect();
        for id in ids {
            self.lift(id, out);
        }
    }

    fn update_lean(&mut self, out: &mut Vec<HostEvent>) {
        let mut lean = (0.0f32, 0.0f32);
        if self.mapping.is_none() {
            if !self.profile.zones.contains_key(&Control::LeftStick) {
                lean = shaped(self.left.0, self.left.1);
            }
            let dpad = |b: PadButton| self.held.contains(&b) && !self.profile.zones.contains_key(&Control::Button(b));
            lean.0 += dpad(PadButton::Right) as i32 as f32 - dpad(PadButton::Left) as i32 as f32;
            lean.1 += dpad(PadButton::Up) as i32 as f32 - dpad(PadButton::Down) as i32 as f32;
            lean = (lean.0.clamp(-1.0, 1.0), lean.1.clamp(-1.0, 1.0));
        }
        if (lean.0 - self.lean.0).abs() > 1e-3 || (lean.1 - self.lean.1).abs() > 1e-3 || (lean != self.lean && lean == (0.0, 0.0)) {
            self.lean = lean;
            out.push(HostEvent::Lean { x: lean.0, y: lean.1 });
        }
    }

    fn update_stick_finger(&mut self, out: &mut Vec<HostEvent>) {
        let Some(&(cx, cy)) = self.profile.zones.get(&Control::LeftStick) else {
            self.lift(STICK_FINGER, out);
            return;
        };
        let (sx, sy) = shaped(self.left.0, self.left.1);
        if self.mapping.is_some() || (sx == 0.0 && sy == 0.0) {
            self.lift(STICK_FINGER, out);
            return;
        }
        let pos = ((cx + sx * STICK_RADIUS).clamp(0.0, 1.0), (cy - sy * STICK_RADIUS * self.aspect).clamp(0.0, 1.0));
        self.finger(STICK_FINGER, pos, out);
    }

    fn cursor_pressed(&self) -> bool {
        [PadButton::RightTrigger, PadButton::RightStickPress]
            .into_iter()
            .any(|b| self.held.contains(&b) && !self.profile.zones.contains_key(&Control::Button(b)))
    }

    pub fn input(&mut self, ev: PadInput, now: f64, out: &mut Vec<HostEvent>) {
        match ev {
            PadInput::Connected(name) => {
                self.show_hint(format!("{name} connected\nF3 maps its buttons to the screen"));
                self.pads.push(name);
            }
            PadInput::Disconnected(name) => {
                if let Some(i) = self.pads.iter().position(|p| *p == name) {
                    self.pads.remove(i);
                }
                self.show_hint(format!("{name} disconnected"));
                if self.pads.is_empty() {
                    self.held.clear();
                    self.left = (0.0, 0.0);
                    self.right = (0.0, 0.0);
                    self.release_all(out);
                    self.update_lean(out);
                }
            }
            PadInput::Button(b, down) => {
                if let Some(pick) = self.mapping.as_mut() {
                    if down {
                        *pick = Some(Control::Button(b));
                    }
                    return;
                }
                let was_cursor = self.cursor_pressed();
                if down {
                    self.held.insert(b);
                } else {
                    self.held.remove(&b);
                }
                if let Some(&pos) = self.profile.zones.get(&Control::Button(b)) {
                    if down {
                        self.finger(b.finger(), pos, out);
                    } else {
                        self.lift(b.finger(), out);
                    }
                } else if b.is_dpad() {
                    self.update_lean(out);
                } else if matches!(b, PadButton::RightTrigger | PadButton::RightStickPress) {
                    let pressed = self.cursor_pressed();
                    if pressed && !was_cursor {
                        self.cursor_seen = now;
                        self.finger(CURSOR_FINGER, self.cursor, out);
                    } else if !pressed && was_cursor {
                        self.cursor_seen = now;
                        self.lift(CURSOR_FINGER, out);
                    }
                } else if down {
                    self.show_hint(format!("{} is not mapped\nF3 maps it to the screen", Control::Button(b).label()));
                }
            }
            PadInput::Axis(a, v) => {
                let v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
                match a {
                    PadAxis::LeftX => self.left.0 = v,
                    PadAxis::LeftY => self.left.1 = v,
                    PadAxis::RightX => self.right.0 = v,
                    PadAxis::RightY => self.right.1 = v,
                }
                if let Some(pick) = self.mapping.as_mut() {
                    if matches!(a, PadAxis::LeftX | PadAxis::LeftY) && v.abs() > 0.7 {
                        *pick = Some(Control::LeftStick);
                    }
                    return;
                }
                if matches!(a, PadAxis::LeftX | PadAxis::LeftY) {
                    self.update_stick_finger(out);
                    self.update_lean(out);
                }
            }
        }
    }

    pub fn tick(&mut self, now: f64, out: &mut Vec<HostEvent>) {
        let dt = (now - self.last_tick).clamp(0.0, 0.1) as f32;
        self.last_tick = now;
        if let Some((_, since)) = self.hint.as_mut() {
            if since.is_some_and(|s| now - s > HINT_TIME) {
                self.hint = None;
            }
        }
        if self.mapping.is_some() {
            return;
        }
        let (vx, vy) = shaped(self.right.0, self.right.1);
        if vx == 0.0 && vy == 0.0 {
            return;
        }
        let speed = CURSOR_SPEED * (vx * vx + vy * vy).sqrt().sqrt();
        let mag = (vx * vx + vy * vy).sqrt();
        let (dx, dy) = (vx / mag * speed * dt, -vy / mag * speed * dt * self.aspect);
        self.cursor = ((self.cursor.0 + dx).clamp(0.0, 0.999), (self.cursor.1 + dy).clamp(0.0, 0.999));
        self.cursor_seen = now;
        if self.fingers.contains_key(&CURSOR_FINGER) {
            self.finger(CURSOR_FINGER, self.cursor, out);
        }
    }

    pub fn toggle_mapping(&mut self, out: &mut Vec<HostEvent>) {
        if self.mapping.take().is_some() {
            self.held.clear();
            self.update_stick_finger(out);
            self.update_lean(out);
            return;
        }
        self.mapping = Some(None);
        self.hint = None;
        self.release_all(out);
        self.update_lean(out);
    }

    pub fn mapping_click(&mut self, x: f32, y: f32) {
        if let Some(Some(c)) = self.mapping {
            self.profile.zones.insert(c, (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
            self.save();
            self.mapping = Some(None);
        }
    }

    pub fn mapping_remove(&mut self) {
        if let Some(Some(c)) = self.mapping {
            if self.profile.zones.remove(&c).is_some() {
                self.save();
            }
            self.mapping = Some(None);
        }
    }

    pub fn mapping_escape(&mut self, out: &mut Vec<HostEvent>) {
        match self.mapping {
            Some(Some(_)) => self.mapping = Some(None),
            Some(None) => self.toggle_mapping(out),
            None => {}
        }
    }

    pub fn overlay(&mut self, now: f64) -> Vec<OverlayItem> {
        let mut items = Vec::new();
        match self.mapping {
            Some(pick) => {
                for (c, (x, y)) in &self.profile.zones {
                    items.push(OverlayItem::Marker(c.label(), *x, *y));
                }
                let text = match pick {
                    None if self.pads.is_empty() => "Controller mapping - no controller connected\nF3 or Esc closes".to_string(),
                    None => "Controller mapping - F3 when done\nPress a button or push the left stick".to_string(),
                    Some(c) => format!("Click where {} touches\nRight-click removes it, Esc cancels", c.label()),
                };
                items.push(OverlayItem::Banner(text));
            }
            None => {
                if let Some((text, since)) = self.hint.as_mut() {
                    let start = *since.get_or_insert(now);
                    if now - start <= HINT_TIME {
                        items.push(OverlayItem::Hint(text.clone()));
                    }
                }
                let pressed = self.fingers.contains_key(&CURSOR_FINGER);
                if pressed || now - self.cursor_seen <= CURSOR_VISIBLE {
                    items.push(OverlayItem::Cursor(self.cursor.0, self.cursor.1, pressed));
                }
            }
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(zones: &[(Control, (f32, f32))]) -> Controls {
        let mut c = Controls::default();
        for (k, v) in zones {
            c.profile.zones.insert(*k, *v);
        }
        c.input(PadInput::Connected("Pad".into()), 0.0, &mut Vec::new());
        c
    }

    fn run(c: &mut Controls, ev: PadInput) -> Vec<HostEvent> {
        let mut out = Vec::new();
        c.input(ev, 0.0, &mut out);
        out
    }

    #[test]
    fn profile_round_trip() {
        let mut p = Profile::default();
        p.zones.insert(Control::Button(PadButton::A), (0.25, 0.75));
        p.zones.insert(Control::LeftStick, (0.1, 0.9));
        p.zones.insert(Control::Button(PadButton::RightTrigger), (1.0, 0.0));
        assert_eq!(Profile::parse(&p.to_text()), p);
    }

    #[test]
    fn profile_ignores_bad_lines() {
        let p = Profile::parse("a = 0.5 0.5\nzz = 0.1 0.1\nb = 3 -2\nx = nope\ny 0.2 0.2\n");
        assert_eq!(p.zones.len(), 2);
        assert_eq!(p.zones[&Control::Button(PadButton::B)], (1.0, 0.0));
    }

    #[test]
    fn mapped_button_presses_and_releases_finger() {
        let mut c = engine(&[(Control::Button(PadButton::A), (0.3, 0.6))]);
        let down = run(&mut c, PadInput::Button(PadButton::A, true));
        assert_eq!(down, vec![HostEvent::Finger { id: 1, phase: TouchPhase::Began, x: 0.3, y: 0.6 }]);
        let up = run(&mut c, PadInput::Button(PadButton::A, false));
        assert_eq!(up, vec![HostEvent::Finger { id: 1, phase: TouchPhase::Ended, x: 0.3, y: 0.6 }]);
    }

    #[test]
    fn two_buttons_are_two_fingers() {
        let mut c = engine(&[(Control::Button(PadButton::A), (0.3, 0.6)), (Control::Button(PadButton::B), (0.7, 0.6))]);
        let a = run(&mut c, PadInput::Button(PadButton::A, true));
        let b = run(&mut c, PadInput::Button(PadButton::B, true));
        let (HostEvent::Finger { id: ia, .. }, HostEvent::Finger { id: ib, .. }) = (&a[0], &b[0]) else {
            panic!("fingers expected");
        };
        assert_ne!(ia, ib);
    }

    #[test]
    fn unmapped_button_does_nothing() {
        let mut c = engine(&[]);
        assert!(run(&mut c, PadInput::Button(PadButton::X, true)).is_empty());
        assert!(run(&mut c, PadInput::Button(PadButton::X, false)).is_empty());
    }

    #[test]
    fn left_stick_tilts_in_two_axes() {
        let mut c = engine(&[]);
        let out = run(&mut c, PadInput::Axis(PadAxis::LeftX, 1.0));
        assert_eq!(out, vec![HostEvent::Lean { x: 1.0, y: 0.0 }]);
        let out = run(&mut c, PadInput::Axis(PadAxis::LeftY, -1.0));
        let HostEvent::Lean { x, y } = out[0] else { panic!("lean expected") };
        assert!(x > 0.6 && y < -0.6);
        run(&mut c, PadInput::Axis(PadAxis::LeftX, 0.0));
        let out = run(&mut c, PadInput::Axis(PadAxis::LeftY, 0.0));
        assert_eq!(out, vec![HostEvent::Lean { x: 0.0, y: 0.0 }]);
    }

    #[test]
    fn stick_deadzone() {
        let mut c = engine(&[]);
        assert!(run(&mut c, PadInput::Axis(PadAxis::LeftX, 0.15)).is_empty());
        let out = run(&mut c, PadInput::Axis(PadAxis::LeftX, 0.6));
        let HostEvent::Lean { x, .. } = out[0] else { panic!("lean expected") };
        assert!((x - 0.5).abs() < 1e-4);
    }

    #[test]
    fn dpad_tilts_unless_mapped() {
        let mut c = engine(&[(Control::Button(PadButton::Up), (0.5, 0.1))]);
        assert_eq!(run(&mut c, PadInput::Button(PadButton::Left, true)), vec![HostEvent::Lean { x: -1.0, y: 0.0 }]);
        let up = run(&mut c, PadInput::Button(PadButton::Up, true));
        assert!(matches!(up[..], [HostEvent::Finger { phase: TouchPhase::Began, .. }]));
        assert_eq!(run(&mut c, PadInput::Button(PadButton::Left, false)), vec![HostEvent::Lean { x: 0.0, y: 0.0 }]);
    }

    #[test]
    fn mapped_left_stick_drives_a_finger_not_tilt() {
        let mut c = engine(&[(Control::LeftStick, (0.2, 0.8))]);
        let out = run(&mut c, PadInput::Axis(PadAxis::LeftX, 1.0));
        assert_eq!(out.len(), 1);
        let HostEvent::Finger { phase, x, y, .. } = out[0] else { panic!("finger expected") };
        assert_eq!(phase, TouchPhase::Began);
        assert!(x > 0.2 && (y - 0.8).abs() < 1e-6);
        let out = run(&mut c, PadInput::Axis(PadAxis::LeftX, 0.0));
        assert!(matches!(out[..], [HostEvent::Finger { phase: TouchPhase::Ended, .. }]));
    }

    #[test]
    fn right_stick_moves_cursor_and_trigger_drags() {
        let mut c = engine(&[]);
        let start = c.cursor;
        run(&mut c, PadInput::Axis(PadAxis::RightX, 1.0));
        let mut out = Vec::new();
        c.tick(0.05, &mut out);
        assert!(out.is_empty());
        assert!(c.cursor.0 > start.0);
        let down = run(&mut c, PadInput::Button(PadButton::RightTrigger, true));
        assert!(matches!(down[..], [HostEvent::Finger { id: CURSOR_FINGER, phase: TouchPhase::Began, .. }]));
        c.tick(0.1, &mut out);
        assert!(matches!(out[..], [HostEvent::Finger { id: CURSOR_FINGER, phase: TouchPhase::Moved, .. }]));
        let up = run(&mut c, PadInput::Button(PadButton::RightTrigger, false));
        assert!(matches!(up[..], [HostEvent::Finger { id: CURSOR_FINGER, phase: TouchPhase::Ended, .. }]));
    }

    #[test]
    fn mapping_mode_assigns_and_removes() {
        let mut c = engine(&[]);
        let mut out = Vec::new();
        c.toggle_mapping(&mut out);
        assert!(run(&mut c, PadInput::Button(PadButton::B, true)).is_empty());
        c.mapping_click(0.4, 0.2);
        assert_eq!(c.profile().zones[&Control::Button(PadButton::B)], (0.4, 0.2));
        run(&mut c, PadInput::Axis(PadAxis::LeftY, 0.9));
        c.mapping_click(0.1, 0.9);
        assert_eq!(c.profile().zones[&Control::LeftStick], (0.1, 0.9));
        run(&mut c, PadInput::Button(PadButton::B, true));
        c.mapping_remove();
        assert!(!c.profile().zones.contains_key(&Control::Button(PadButton::B)));
        c.mapping_escape(&mut out);
        assert!(!c.is_mapping());
    }

    #[test]
    fn mapping_releases_held_fingers() {
        let mut c = engine(&[(Control::Button(PadButton::A), (0.5, 0.5))]);
        run(&mut c, PadInput::Button(PadButton::A, true));
        let mut out = Vec::new();
        c.toggle_mapping(&mut out);
        assert!(matches!(out[..], [HostEvent::Finger { phase: TouchPhase::Ended, .. }]));
    }

    #[test]
    fn disconnect_releases_everything() {
        let mut c = engine(&[(Control::Button(PadButton::A), (0.5, 0.5))]);
        run(&mut c, PadInput::Button(PadButton::A, true));
        run(&mut c, PadInput::Axis(PadAxis::LeftX, -1.0));
        let out = run(&mut c, PadInput::Disconnected("Pad".into()));
        assert!(out.contains(&HostEvent::Finger { id: 1, phase: TouchPhase::Ended, x: 0.5, y: 0.5 }));
        assert!(out.contains(&HostEvent::Lean { x: 0.0, y: 0.0 }));
        assert!(!c.has_pad());
    }

    #[test]
    fn profile_saved_to_file() {
        let dir = std::env::temp_dir().join(format!("appemulon-controls-{}", std::process::id()));
        let path = dir.join("controllers").join("com.example.game.txt");
        let mut c = Controls::default();
        c.load(&path);
        let mut out = Vec::new();
        c.toggle_mapping(&mut out);
        run(&mut c, PadInput::Button(PadButton::Start, true));
        c.mapping_click(0.9, 0.05);
        let mut again = Controls::default();
        again.load(&path);
        assert_eq!(again.profile().zones[&Control::Button(PadButton::Start)], (0.9, 0.05));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hint_expires() {
        let mut c = engine(&[]);
        assert!(matches!(c.overlay(1.0)[..], [OverlayItem::Hint(_)]));
        let mut out = Vec::new();
        c.tick(1.0 + HINT_TIME + 0.5, &mut out);
        assert!(c.overlay(1.0 + HINT_TIME + 0.5).is_empty());
    }

    #[test]
    fn script_parsing() {
        assert_eq!(parse_pad_script("a,2").unwrap(), vec![(2.0, PadInput::Button(PadButton::A, true)), (2.1, PadInput::Button(PadButton::A, false))]);
        assert_eq!(parse_pad_script("lx=-0.5,1.5").unwrap(), vec![(1.5, PadInput::Axis(PadAxis::LeftX, -0.5))]);
        assert_eq!(parse_pad_script("rt=1,3").unwrap(), vec![(3.0, PadInput::Button(PadButton::RightTrigger, true))]);
        assert!(matches!(parse_pad_script("connect,0").unwrap()[..], [(_, PadInput::Connected(_))]));
        assert!(parse_pad_script("q,1").is_err());
        assert!(parse_pad_script("lx,1").is_err());
    }
}

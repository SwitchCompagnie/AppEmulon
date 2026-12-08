use crate::{HostEvent, StateRequest, TouchPhase};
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

    fn default_key(self) -> &'static str {
        match self {
            PadButton::A => "k",
            PadButton::B => "l",
            PadButton::X => "j",
            PadButton::Y => "i",
            PadButton::LeftBumper => "u",
            PadButton::RightBumper => "o",
            PadButton::LeftTrigger => "q",
            PadButton::RightTrigger => "e",
            PadButton::Back => "backspace",
            PadButton::Start => "enter",
            PadButton::LeftStickPress => "c",
            PadButton::RightStickPress => "v",
            PadButton::Up => "up",
            PadButton::Down => "down",
            PadButton::Left => "left",
            PadButton::Right => "right",
        }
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
            Control::LeftStick => "LSTICK".to_string(),
        }
    }

    pub fn from_key(s: &str) -> Option<Control> {
        if s == "lstick" {
            return Some(Control::LeftStick);
        }
        PadButton::from_key(s).map(Control::Button)
    }

    fn wide(self) -> bool {
        self == Control::LeftStick
    }
}

pub const STATE_SLOTS: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Touch(f32, f32),
    Stick(f32, f32),
    Tilt,
    Rotate,
    Save(u32),
    Load(u32),
}

fn quantize(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 10000.0).round() / 10000.0
}

fn percent(v: f32) -> u32 {
    (v * 100.0).round() as u32
}

impl Action {
    pub fn point(self) -> Option<(f32, f32)> {
        match self {
            Action::Touch(x, y) | Action::Stick(x, y) => Some((x, y)),
            _ => None,
        }
    }

    pub fn wide(self) -> bool {
        matches!(self, Action::Stick(..) | Action::Tilt)
    }

    fn at(wide: bool, x: f32, y: f32) -> Action {
        if wide {
            Action::Stick(quantize(x), quantize(y))
        } else {
            Action::Touch(quantize(x), quantize(y))
        }
    }

    fn text(self) -> String {
        match self {
            Action::Touch(x, y) | Action::Stick(x, y) => format!("{x:.4} {y:.4}"),
            Action::Tilt => "tilt".to_string(),
            Action::Rotate => "rotate".to_string(),
            Action::Save(n) => format!("save {n}"),
            Action::Load(n) => format!("load {n}"),
        }
    }

    fn parse(v: &str, wide: bool) -> Option<Action> {
        let slot = |s: &str| s.parse::<u32>().ok().filter(|n| (1..=STATE_SLOTS).contains(n));
        let words: Vec<&str> = v.split_whitespace().collect();
        let a = match words[..] {
            ["tilt"] => Action::Tilt,
            ["rotate"] => Action::Rotate,
            ["save", n] => Action::Save(slot(n)?),
            ["load", n] => Action::Load(slot(n)?),
            [x, y] => {
                let (x, y): (f32, f32) = (x.parse().ok()?, y.parse().ok()?);
                if !x.is_finite() || !y.is_finite() {
                    return None;
                }
                Action::at(wide, x, y)
            }
            _ => return None,
        };
        (a.wide() == wide).then_some(a)
    }

    pub fn label(self) -> String {
        match self {
            Action::Touch(x, y) => format!("TOUCH {},{}", percent(x), percent(y)),
            Action::Stick(x, y) => format!("STICK {},{}", percent(x), percent(y)),
            Action::Tilt => "TILT".to_string(),
            Action::Rotate => "ROTATE".to_string(),
            Action::Save(n) => format!("SAVE {n}"),
            Action::Load(n) => format!("LOAD {n}"),
        }
    }
}

const ARROWS: [&str; 4] = ["up", "left", "down", "right"];
const WASD: [&str; 4] = ["w", "a", "s", "d"];
const DIRECTIONS: [&str; 4] = ["UP", "LEFT", "DOWN", "RIGHT"];

pub fn valid_key_name(s: &str) -> bool {
    !s.is_empty() && !s.contains(char::is_whitespace) && !s.contains('=')
}

pub fn key_label(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("shift+") {
        return format!("SHIFT+{}", key_label(rest));
    }
    if let Some(c) = name.strip_prefix("u+").and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
        return c.to_string();
    }
    match name {
        "backspace" => "BKSP".to_string(),
        "escape" => "ESC".to_string(),
        "pageup" => "PGUP".to_string(),
        "pagedown" => "PGDN".to_string(),
        "delete" => "DEL".to_string(),
        "insert" => "INS".to_string(),
        _ => name.to_uppercase(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyInput {
    One(String),
    Four([String; 4]),
}

fn four(names: [&str; 4]) -> KeyInput {
    KeyInput::Four(names.map(str::to_string))
}

impl KeyInput {
    pub fn wide(&self) -> bool {
        matches!(self, KeyInput::Four(_))
    }

    pub fn names(&self) -> Vec<&str> {
        match self {
            KeyInput::One(k) => vec![k.as_str()],
            KeyInput::Four(k) => k.iter().map(String::as_str).collect(),
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names().contains(&name)
    }

    pub fn label(&self) -> String {
        match self {
            KeyInput::One(k) => key_label(k),
            KeyInput::Four(k) if k.iter().map(String::as_str).eq(ARROWS) => "ARROWS".to_string(),
            KeyInput::Four(k) if k.iter().all(|n| key_label(n).chars().count() == 1) => k.iter().map(|n| key_label(n)).collect(),
            KeyInput::Four(k) => k.iter().map(|n| key_label(n)).collect::<Vec<_>>().join("/"),
        }
    }

    fn line(&self) -> String {
        match self {
            KeyInput::One(k) => format!("key {k}"),
            KeyInput::Four(k) => format!("keys {}", k.join(" ")),
        }
    }
}

fn insert_key(keys: &mut BTreeMap<KeyInput, Action>, input: KeyInput, action: Action) {
    keys.retain(|k, _| !input.names().iter().any(|n| k.contains(n)));
    keys.insert(input, action);
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Key(KeyInput),
    Pad(Control),
}

impl Input {
    fn wide(&self) -> bool {
        match self {
            Input::Key(k) => k.wide(),
            Input::Pad(c) => c.wide(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Input::Key(k) => k.label(),
            Input::Pad(c) => c.label(),
        }
    }
}

pub fn default_keys(pad: &BTreeMap<Control, Action>) -> BTreeMap<KeyInput, Action> {
    let mut keys = BTreeMap::new();
    for (c, a) in pad {
        let input = match (c, a) {
            (Control::Button(b), Action::Touch(..)) => KeyInput::One(b.default_key().to_string()),
            (Control::LeftStick, Action::Stick(..)) => four(WASD),
            _ => continue,
        };
        insert_key(&mut keys, input, *a);
    }
    if !keys.keys().any(|k| ARROWS.iter().any(|n| k.contains(n))) {
        keys.insert(four(ARROWS), Action::Tilt);
    }
    let fixed = [
        ("f2", Action::Rotate),
        ("f5", Action::Save(1)),
        ("f9", Action::Load(1)),
        ("shift+f6", Action::Save(2)),
        ("shift+f7", Action::Save(3)),
        ("shift+f8", Action::Save(4)),
        ("shift+f10", Action::Load(2)),
        ("shift+f11", Action::Load(3)),
        ("shift+f12", Action::Load(4)),
    ];
    for (k, a) in fixed {
        if !keys.keys().any(|i| i.contains(k)) {
            keys.insert(KeyInput::One(k.to_string()), a);
        }
    }
    keys
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    pub pad: BTreeMap<Control, Action>,
    pub keys: BTreeMap<KeyInput, Action>,
}

const FORMAT_VERSION: u32 = 2;

impl Profile {
    pub fn defaults() -> Profile {
        Profile { pad: BTreeMap::new(), keys: default_keys(&BTreeMap::new()) }
    }

    pub fn parse(text: &str) -> Profile {
        let mut p = Profile::default();
        let mut versioned = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let words: Vec<&str> = k.split_whitespace().collect();
            match words[..] {
                ["version"] => versioned = true,
                ["key", n] if valid_key_name(n) => {
                    if let Some(a) = Action::parse(v, false) {
                        insert_key(&mut p.keys, KeyInput::One(n.to_string()), a);
                    }
                }
                ["keys", u, l, d, r] if [u, l, d, r].iter().all(|n| valid_key_name(n)) && [u, l, d, r].iter().collect::<BTreeSet<_>>().len() == 4 => {
                    if let Some(a) = Action::parse(v, true) {
                        insert_key(&mut p.keys, four([u, l, d, r]), a);
                    }
                }
                [c] => {
                    if let Some(c) = Control::from_key(c) {
                        if let Some(a) = Action::parse(v, c.wide()) {
                            p.pad.insert(c, a);
                        }
                    }
                }
                _ => {}
            }
        }
        if !versioned {
            p.keys = default_keys(&p.pad);
        }
        p
    }

    pub fn to_text(&self) -> String {
        let mut s = format!("version = {FORMAT_VERSION}\n");
        for (c, a) in &self.pad {
            s.push_str(&format!("{} = {}\n", c.key(), a.text()));
        }
        for (k, a) in &self.keys {
            s.push_str(&format!("{} = {}\n", k.line(), a.text()));
        }
        s
    }

    fn inputs_for(&self, a: Action) -> Vec<Input> {
        let keys = self.keys.iter().filter(|(_, v)| **v == a).map(|(k, _)| Input::Key(k.clone()));
        let pads = self.pad.iter().filter(|(_, v)| **v == a).map(|(c, _)| Input::Pad(*c));
        keys.chain(pads).collect()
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

pub fn parse_key_script(spec: &str) -> Result<Vec<(f64, String, bool)>, String> {
    let (what, at) = spec.rsplit_once(',').ok_or("expected key,seconds")?;
    let t: f64 = at.trim().parse().map_err(|_| "the time must be a number of seconds")?;
    let (name, value) = match what.split_once('=') {
        Some((n, v)) => (n.trim(), Some(v.trim())),
        None => (what.trim(), None),
    };
    let name = name.to_lowercase();
    if !valid_key_name(&name) {
        return Err(format!("invalid key name {name:?}"));
    }
    Ok(match value {
        Some("1") => vec![(t, name, true)],
        Some("0") => vec![(t, name, false)],
        Some(v) => return Err(format!("key state must be 1 or 0, not {v}")),
        None => vec![(t, name.clone(), true), (t + 0.1, name, false)],
    })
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
    Pressure(PadButton, f32),
    Axis(PadAxis, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Keyboard,
    Gamepad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Cell(usize, Side),
    Remove(usize),
    AddTouch,
    AddStick,
    Reset,
    Close,
    Panel,
    Outside,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub action: Option<Action>,
    pub label: String,
    pub keyboard: String,
    pub gamepad: String,
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActionInfo {
    pub action: Action,
    pub label: String,
    pub keyboard: Vec<String>,
    pub gamepad: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelView {
    pub rows: Vec<Row>,
    pub scroll: usize,
    pub hover: Option<Hit>,
    pub active: Option<Hit>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OverlayItem {
    Banner(String),
    Hint(String),
    Marker(String, f32, f32),
    Cursor(f32, f32, bool),
    Panel(PanelView),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Want {
    Touch,
    Stick,
    Row(Action, Side),
}

#[derive(Debug, Clone, PartialEq)]
struct Capture {
    want: Want,
    keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
struct PanelState {
    scroll: usize,
    hover: Option<Hit>,
    capture: Option<Capture>,
    point: Option<Input>,
    note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Mode {
    Play,
    Quick(Option<Input>),
    Panel(PanelState),
}

const DEADZONE: f32 = 0.2;
const STICK_FINGER: u32 = 40;
const CURSOR_FINGER: u32 = 41;
const KEY_FINGER: u32 = 100;
const EXTERNAL_FINGER: u32 = 1000;
const STICK_RADIUS: f32 = 0.09;
const CURSOR_SPEED: f32 = 0.9;
const CURSOR_VISIBLE: f64 = 2.5;
const HINT_TIME: f64 = 4.0;
const STICK_PICK: f32 = 0.7;

fn shaped(x: f32, y: f32) -> (f32, f32) {
    let mag = (x * x + y * y).sqrt();
    if mag <= DEADZONE {
        return (0.0, 0.0);
    }
    let k = ((mag - DEADZONE) / (1.0 - DEADZONE)).min(1.0) / mag;
    (x * k, y * k)
}

fn action_rank(a: &Action) -> (bool, f32, f32) {
    let (x, y) = a.point().unwrap_or((0.0, 0.0));
    (a.wide(), y, x)
}

pub struct Controls {
    profile: Profile,
    file: Option<PathBuf>,
    pads: Vec<String>,
    left: (f32, f32),
    right: (f32, f32),
    held: BTreeSet<PadButton>,
    fingers: BTreeMap<u32, (f32, f32)>,
    keys_down: BTreeSet<String>,
    key_fingers: BTreeMap<KeyInput, u32>,
    external_lean: BTreeMap<usize, (f32, f32)>,
    lean: (f32, f32),
    cursor: (f32, f32),
    cursor_seen: f64,
    mode: Mode,
    hint: Option<(String, Option<f64>)>,
    aspect: f32,
    last_tick: f64,
    states: Vec<StateRequest>,
}

impl Default for Controls {
    fn default() -> Self {
        Controls {
            profile: Profile::defaults(),
            file: None,
            pads: Vec::new(),
            left: (0.0, 0.0),
            right: (0.0, 0.0),
            held: BTreeSet::new(),
            fingers: BTreeMap::new(),
            keys_down: BTreeSet::new(),
            key_fingers: BTreeMap::new(),
            external_lean: BTreeMap::new(),
            lean: (0.0, 0.0),
            cursor: (0.5, 0.5),
            cursor_seen: f64::NEG_INFINITY,
            mode: Mode::Play,
            hint: None,
            aspect: 1.0,
            last_tick: 0.0,
            states: Vec::new(),
        }
    }
}

impl Controls {
    pub fn load(&mut self, path: &Path) {
        self.profile = std::fs::read_to_string(path).map(|t| Profile::parse(&t)).unwrap_or_else(|_| Profile::defaults());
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

    pub fn is_playing(&self) -> bool {
        self.mode == Mode::Play
    }

    pub fn is_mapping(&self) -> bool {
        matches!(self.mode, Mode::Quick(_))
    }

    pub fn is_panel(&self) -> bool {
        matches!(self.mode, Mode::Panel(_))
    }

    pub fn editing(&self) -> bool {
        self.mode != Mode::Play
    }

    pub fn picking(&self) -> bool {
        match &self.mode {
            Mode::Quick(pick) => pick.is_some(),
            Mode::Panel(p) => p.point.is_some(),
            Mode::Play => false,
        }
    }

    pub fn has_pad(&self) -> bool {
        !self.pads.is_empty()
    }

    pub fn take_state(&mut self) -> Option<StateRequest> {
        if self.states.is_empty() {
            None
        } else {
            Some(self.states.remove(0))
        }
    }

    fn save(&self) {
        let Some(path) = &self.file else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(path, self.profile.to_text()) {
            eprintln!("[controls] cannot save {}: {e}", path.display());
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
        self.key_fingers.clear();
        self.keys_down.clear();
        self.external_lean.clear();
    }

    pub fn release_keys(&mut self, out: &mut Vec<HostEvent>) {
        self.keys_down.clear();
        let ids: Vec<u32> = std::mem::take(&mut self.key_fingers).into_values().collect();
        for id in ids {
            self.lift(id, out);
        }
        self.update_lean(out);
    }

    fn four_dir(&self, names: &[String; 4]) -> (f32, f32) {
        let d = |i: usize| self.keys_down.contains(&names[i]) as i32 as f32;
        (d(3) - d(1), d(0) - d(2))
    }

    fn pad_tilts_with_stick(&self) -> bool {
        matches!(self.profile.pad.get(&Control::LeftStick), None | Some(Action::Tilt))
    }

    fn update_lean(&mut self, out: &mut Vec<HostEvent>) {
        let mut lean = (0.0f32, 0.0f32);
        if self.mode == Mode::Play {
            if self.pad_tilts_with_stick() {
                lean = shaped(self.left.0, self.left.1);
            }
            let dpad = |b: PadButton| self.held.contains(&b) && !self.profile.pad.contains_key(&Control::Button(b));
            lean.0 += dpad(PadButton::Right) as i32 as f32 - dpad(PadButton::Left) as i32 as f32;
            lean.1 += dpad(PadButton::Up) as i32 as f32 - dpad(PadButton::Down) as i32 as f32;
            for (k, a) in &self.profile.keys {
                if let (KeyInput::Four(names), Action::Tilt) = (k, a) {
                    let (dx, dy) = self.four_dir(names);
                    lean = (lean.0 + dx, lean.1 + dy);
                }
            }
            for (dx, dy) in self.external_lean.values() {
                lean = (lean.0 + dx, lean.1 + dy);
            }
            lean = (lean.0.clamp(-1.0, 1.0), lean.1.clamp(-1.0, 1.0));
        }
        if (lean.0 - self.lean.0).abs() > 1e-3 || (lean.1 - self.lean.1).abs() > 1e-3 || (lean != self.lean && lean == (0.0, 0.0)) {
            self.lean = lean;
            out.push(HostEvent::Lean { x: lean.0, y: lean.1 });
        }
    }

    fn update_stick_finger(&mut self, out: &mut Vec<HostEvent>) {
        let Some(&Action::Stick(cx, cy)) = self.profile.pad.get(&Control::LeftStick) else {
            self.lift(STICK_FINGER, out);
            return;
        };
        let (sx, sy) = shaped(self.left.0, self.left.1);
        if self.mode != Mode::Play || (sx == 0.0 && sy == 0.0) {
            self.lift(STICK_FINGER, out);
            return;
        }
        let pos = ((cx + sx * STICK_RADIUS).clamp(0.0, 1.0), (cy - sy * STICK_RADIUS * self.aspect).clamp(0.0, 1.0));
        self.finger(STICK_FINGER, pos, out);
    }

    fn key_finger(&mut self, k: &KeyInput) -> u32 {
        if let Some(id) = self.key_fingers.get(k) {
            return *id;
        }
        let used: BTreeSet<u32> = self.key_fingers.values().copied().collect();
        let id = (KEY_FINGER..).find(|i| !used.contains(i)).unwrap_or(KEY_FINGER);
        self.key_fingers.insert(k.clone(), id);
        id
    }

    fn lift_key(&mut self, k: &KeyInput, out: &mut Vec<HostEvent>) {
        if let Some(id) = self.key_fingers.remove(k) {
            self.lift(id, out);
        }
    }

    fn update_key_stick(&mut self, k: &KeyInput, center: (f32, f32), out: &mut Vec<HostEvent>) {
        let KeyInput::Four(names) = k else {
            return;
        };
        let (dx, dy) = self.four_dir(names);
        if dx == 0.0 && dy == 0.0 {
            self.lift_key(k, out);
            return;
        }
        let m = (dx * dx + dy * dy).sqrt();
        let (dx, dy) = (dx / m, dy / m);
        let pos = ((center.0 + dx * STICK_RADIUS).clamp(0.0, 1.0), (center.1 - dy * STICK_RADIUS * self.aspect).clamp(0.0, 1.0));
        let id = self.key_finger(k);
        self.finger(id, pos, out);
    }

    fn run_action(&mut self, a: Action, down: bool, out: &mut Vec<HostEvent>) {
        if !down {
            return;
        }
        match a {
            Action::Rotate => out.push(HostEvent::RotateDevice),
            Action::Save(n) => self.states.push(StateRequest::Save(n)),
            Action::Load(n) => self.states.push(StateRequest::Load(n)),
            Action::Touch(..) | Action::Stick(..) | Action::Tilt => {}
        }
    }

    fn resolve(&self, name: &str) -> Option<String> {
        let bound = |n: &str| self.profile.keys.keys().any(|k| k.contains(n));
        if bound(name) {
            return Some(name.to_string());
        }
        name.strip_prefix("shift+").filter(|n| bound(n)).map(str::to_string)
    }

    pub fn is_bound(&self, name: &str) -> bool {
        self.resolve(name).is_some()
    }

    pub fn key(&mut self, name: &str, down: bool, out: &mut Vec<HostEvent>) -> bool {
        if self.mode != Mode::Play {
            return false;
        }
        let Some(name) = self.resolve(name) else {
            return false;
        };
        let changed = if down { self.keys_down.insert(name.clone()) } else { self.keys_down.remove(&name) };
        if !changed {
            return true;
        }
        let bound: Vec<(KeyInput, Action)> = self.profile.keys.iter().filter(|(k, _)| k.contains(&name)).map(|(k, a)| (k.clone(), *a)).collect();
        for (k, a) in bound {
            match a {
                Action::Touch(x, y) => {
                    if down {
                        let id = self.key_finger(&k);
                        self.finger(id, (x, y), out);
                    } else {
                        self.lift_key(&k, out);
                    }
                }
                Action::Stick(x, y) => self.update_key_stick(&k, (x, y), out),
                Action::Tilt => self.update_lean(out),
                _ => self.run_action(a, down, out),
            }
        }
        true
    }

    fn cursor_pressed(&self) -> bool {
        [PadButton::RightTrigger, PadButton::RightStickPress]
            .into_iter()
            .any(|b| self.held.contains(&b) && !self.profile.pad.contains_key(&Control::Button(b)))
    }

    fn captured(&mut self, input: Input) {
        let row = match &mut self.mode {
            Mode::Quick(pick) => {
                *pick = Some(input);
                None
            }
            Mode::Panel(p) => {
                let Some(want) = p.capture.as_ref().map(|c| c.want) else {
                    return;
                };
                match want {
                    Want::Touch | Want::Stick if (want == Want::Stick) == input.wide() => {
                        p.capture = None;
                        p.point = Some(input);
                        None
                    }
                    Want::Row(a, side) if a.wide() == input.wide() && matches!((side, &input), (Side::Keyboard, Input::Key(_)) | (Side::Gamepad, Input::Pad(_))) => {
                        p.capture = None;
                        p.note = Some(format!("{} set to {}", a.label(), input.label()));
                        Some((a, side, input))
                    }
                    _ => None,
                }
            }
            Mode::Play => None,
        };
        if let Some((a, side, input)) = row {
            self.assign_row(a, side, input);
        }
    }

    pub fn input(&mut self, ev: PadInput, now: f64, out: &mut Vec<HostEvent>) {
        match ev {
            PadInput::Connected(name) => {
                self.show_hint(format!("{name} connected\nF1 shows the controls"));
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
                    let ids: Vec<u32> = self.fingers.keys().copied().filter(|id| *id < KEY_FINGER).collect();
                    for id in ids {
                        self.lift(id, out);
                    }
                    self.update_lean(out);
                }
            }
            PadInput::Button(b, down) => {
                if self.mode != Mode::Play {
                    if down {
                        self.captured(Input::Pad(Control::Button(b)));
                    }
                    return;
                }
                let was_cursor = self.cursor_pressed();
                if down {
                    self.held.insert(b);
                } else {
                    self.held.remove(&b);
                }
                match self.profile.pad.get(&Control::Button(b)).copied() {
                    Some(Action::Touch(x, y)) => {
                        if down {
                            self.finger(b.finger(), (x, y), out);
                        } else {
                            self.lift(b.finger(), out);
                        }
                    }
                    Some(a) => self.run_action(a, down, out),
                    None if b.is_dpad() => self.update_lean(out),
                    None if matches!(b, PadButton::RightTrigger | PadButton::RightStickPress) => {
                        let pressed = self.cursor_pressed();
                        if pressed && !was_cursor {
                            self.cursor_seen = now;
                            self.finger(CURSOR_FINGER, self.cursor, out);
                        } else if !pressed && was_cursor {
                            self.cursor_seen = now;
                            self.lift(CURSOR_FINGER, out);
                        }
                    }
                    None => {
                        if down {
                            self.show_hint(format!("{} is not bound\nF1 shows the controls", Control::Button(b).label()));
                        }
                    }
                }
            }
            PadInput::Pressure(..) => {}
            PadInput::Axis(a, v) => {
                let v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
                match a {
                    PadAxis::LeftX => self.left.0 = v,
                    PadAxis::LeftY => self.left.1 = v,
                    PadAxis::RightX => self.right.0 = v,
                    PadAxis::RightY => self.right.1 = v,
                }
                if self.mode != Mode::Play {
                    if matches!(a, PadAxis::LeftX | PadAxis::LeftY) && v.abs() > STICK_PICK {
                        self.captured(Input::Pad(Control::LeftStick));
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
        if self.mode != Mode::Play {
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

    fn leave_editing(&mut self, out: &mut Vec<HostEvent>) {
        self.mode = Mode::Play;
        self.held.clear();
        self.update_stick_finger(out);
        self.update_lean(out);
    }

    fn enter_editing(&mut self, mode: Mode, out: &mut Vec<HostEvent>) {
        self.mode = mode;
        self.hint = None;
        self.release_all(out);
        self.update_lean(out);
    }

    pub fn toggle_mapping(&mut self, out: &mut Vec<HostEvent>) {
        if self.is_mapping() {
            self.leave_editing(out);
        } else {
            self.enter_editing(Mode::Quick(None), out);
        }
    }

    pub fn toggle_panel(&mut self, out: &mut Vec<HostEvent>) {
        if self.is_panel() {
            self.leave_editing(out);
        } else {
            self.enter_editing(Mode::Panel(PanelState::default()), out);
        }
    }

    fn bind(&mut self, input: Input, action: Action) {
        match input {
            Input::Key(k) => insert_key(&mut self.profile.keys, k, action),
            Input::Pad(c) => {
                self.profile.pad.insert(c, action);
            }
        }
    }

    fn unbind_side(&mut self, a: Action, side: Side) -> bool {
        let before = (self.profile.keys.len(), self.profile.pad.len());
        match side {
            Side::Keyboard => self.profile.keys.retain(|_, v| *v != a),
            Side::Gamepad => self.profile.pad.retain(|_, v| *v != a),
        }
        before != (self.profile.keys.len(), self.profile.pad.len())
    }

    fn assign_row(&mut self, a: Action, side: Side, input: Input) {
        self.unbind_side(a, side);
        self.bind(input, a);
        self.save();
    }

    pub fn mapping_click(&mut self, x: f32, y: f32) {
        let input = match &mut self.mode {
            Mode::Quick(pick) => pick.take(),
            Mode::Panel(p) => p.point.take(),
            Mode::Play => None,
        };
        let Some(input) = input else {
            return;
        };
        let a = Action::at(input.wide(), x, y);
        if let Mode::Panel(p) = &mut self.mode {
            p.note = Some(format!("{} set to {}", a.label(), input.label()));
        }
        self.bind(input, a);
        self.save();
    }

    pub fn mapping_remove(&mut self) {
        match &mut self.mode {
            Mode::Quick(pick) => {
                let Some(input) = pick.take() else {
                    return;
                };
                let removed = match input {
                    Input::Key(k) => self.profile.keys.remove(&k).is_some(),
                    Input::Pad(c) => self.profile.pad.remove(&c).is_some(),
                };
                if removed {
                    self.save();
                }
            }
            Mode::Panel(p) => p.point = None,
            Mode::Play => {}
        }
    }

    pub fn mapping_escape(&mut self, out: &mut Vec<HostEvent>) {
        match &mut self.mode {
            Mode::Quick(Some(_)) => self.mode = Mode::Quick(None),
            Mode::Quick(None) => self.toggle_mapping(out),
            Mode::Panel(p) if p.point.is_some() => p.point = None,
            Mode::Panel(p) if p.capture.is_some() => p.capture = None,
            Mode::Panel(_) => self.toggle_panel(out),
            Mode::Play => {}
        }
    }

    pub fn edit_key(&mut self, name: &str, out: &mut Vec<HostEvent>) {
        if name == "escape" {
            self.mapping_escape(out);
            return;
        }
        let pending = match &mut self.mode {
            Mode::Quick(_) => Some(KeyInput::One(name.to_string())),
            Mode::Panel(p) => {
                let Some(c) = p.capture.as_mut() else {
                    return;
                };
                let wide = match c.want {
                    Want::Touch => false,
                    Want::Stick => true,
                    Want::Row(a, Side::Keyboard) => a.wide(),
                    Want::Row(_, Side::Gamepad) => return,
                };
                if !wide {
                    Some(KeyInput::One(name.to_string()))
                } else {
                    if !c.keys.iter().any(|k| k == name) {
                        c.keys.push(name.to_string());
                    }
                    <[String; 4]>::try_from(c.keys.clone()).ok().map(KeyInput::Four)
                }
            }
            Mode::Play => None,
        };
        if let Some(k) = pending {
            self.captured(Input::Key(k));
        }
    }

    pub fn actions(&self) -> Vec<ActionInfo> {
        let mut actions: Vec<Action> = Vec::new();
        for a in self.profile.pad.values().chain(self.profile.keys.values()) {
            if a.point().is_some() && !actions.contains(a) {
                actions.push(*a);
            }
        }
        actions.sort_by(|a, b| action_rank(a).partial_cmp(&action_rank(b)).unwrap_or(std::cmp::Ordering::Equal));
        actions.push(Action::Tilt);
        actions.push(Action::Rotate);
        for n in 1..=STATE_SLOTS {
            actions.push(Action::Save(n));
            actions.push(Action::Load(n));
        }
        actions
            .into_iter()
            .map(|a| {
                let inputs = self.profile.inputs_for(a);
                let keyboard: Vec<String> = inputs.iter().filter(|i| matches!(i, Input::Key(_))).map(Input::label).collect();
                let mut gamepad: Vec<String> = inputs.iter().filter(|i| matches!(i, Input::Pad(_))).map(Input::label).collect();
                if a == Action::Tilt {
                    gamepad.clear();
                    if self.pad_tilts_with_stick() {
                        gamepad.push("LSTICK".to_string());
                    }
                    if PadButton::ALL.iter().filter(|b| b.is_dpad()).all(|b| !self.profile.pad.contains_key(&Control::Button(*b))) {
                        gamepad.push("DPAD".to_string());
                    }
                }
                ActionInfo { action: a, label: a.label(), keyboard, gamepad }
            })
            .collect()
    }

    fn rows(&self) -> Vec<Row> {
        let join = |v: &[String]| if v.is_empty() { "-".to_string() } else { v.join(" ") };
        let mut rows: Vec<Row> = self
            .actions()
            .into_iter()
            .map(|i| {
                let removable = !i.keyboard.is_empty() || (i.action != Action::Tilt && !i.gamepad.is_empty());
                Row { action: Some(i.action), label: i.label, keyboard: join(&i.keyboard), gamepad: join(&i.gamepad), removable }
            })
            .collect();
        rows.push(Row { action: None, label: "POINTER".to_string(), keyboard: "MOUSE".to_string(), gamepad: "RSTICK+RT".to_string(), removable: false });
        rows
    }

    fn action_at(&self, index: usize) -> Result<Action, String> {
        let actions = self.actions();
        actions.get(index).map(|i| i.action).ok_or_else(|| format!("there is no control action {index} (this game has {})", actions.len()))
    }

    pub fn press_action(&mut self, index: usize, down: bool, out: &mut Vec<HostEvent>) -> Result<(), String> {
        let a = self.action_at(index)?;
        if a.wide() {
            return Err(format!("control action {index} ({}) is a joystick and takes a direction, not a press", a.label()));
        }
        if self.mode != Mode::Play {
            return Ok(());
        }
        let id = EXTERNAL_FINGER + index as u32;
        match a {
            Action::Touch(x, y) if down => self.finger(id, (x, y), out),
            Action::Touch(..) => self.lift(id, out),
            _ => self.run_action(a, down, out),
        }
        Ok(())
    }

    pub fn action_vector(&mut self, index: usize, x: f32, y: f32, out: &mut Vec<HostEvent>) -> Result<(), String> {
        let a = self.action_at(index)?;
        if !a.wide() {
            return Err(format!("control action {index} ({}) is a press, not a joystick", a.label()));
        }
        if self.mode != Mode::Play {
            return Ok(());
        }
        let (x, y) = if x.is_finite() && y.is_finite() { (x, y) } else { (0.0, 0.0) };
        let m = (x * x + y * y).sqrt();
        let (x, y) = if m > 1.0 { (x / m, y / m) } else { (x, y) };
        match a {
            Action::Stick(cx, cy) => {
                let id = EXTERNAL_FINGER + index as u32;
                if x == 0.0 && y == 0.0 {
                    self.lift(id, out);
                } else {
                    let pos = ((cx + x * STICK_RADIUS).clamp(0.0, 1.0), (cy - y * STICK_RADIUS * self.aspect).clamp(0.0, 1.0));
                    self.finger(id, pos, out);
                }
            }
            _ => {
                if x == 0.0 && y == 0.0 {
                    self.external_lean.remove(&index);
                } else {
                    self.external_lean.insert(index, (x, y));
                }
                self.update_lean(out);
            }
        }
        Ok(())
    }

    fn capture_note(&self, c: &Capture) -> String {
        let pad = if self.pads.is_empty() { " (no controller connected)" } else { "" };
        match c.want {
            Want::Touch => format!("Press the key or gamepad button for the new touch{pad}"),
            Want::Stick => format!("Press the {} key, or push the left stick{pad}", DIRECTIONS[c.keys.len().min(3)]),
            Want::Row(a, Side::Keyboard) if a.wide() => format!("Press the {} key for {}", DIRECTIONS[c.keys.len().min(3)], a.label()),
            Want::Row(a, Side::Keyboard) => format!("Press the key for {}", a.label()),
            Want::Row(a, Side::Gamepad) if a.wide() => format!("Push the left stick for {}{pad}", a.label()),
            Want::Row(a, Side::Gamepad) => format!("Press the gamepad button for {}{pad}", a.label()),
        }
    }

    pub fn panel_view(&self) -> Option<PanelView> {
        let Mode::Panel(p) = &self.mode else {
            return None;
        };
        if p.point.is_some() {
            return None;
        }
        let rows = self.rows();
        let active = p.capture.as_ref().and_then(|c| match c.want {
            Want::Touch => Some(Hit::AddTouch),
            Want::Stick => Some(Hit::AddStick),
            Want::Row(a, side) => rows.iter().position(|r| r.action == Some(a)).map(|i| Hit::Cell(i, side)),
        });
        let note = match (&p.capture, &p.note) {
            (Some(c), _) => format!("{} - Esc cancels", self.capture_note(c)),
            (None, Some(n)) => n.clone(),
            (None, None) => "Click a cell to change it, right-click clears it".to_string(),
        };
        Some(PanelView { rows, scroll: p.scroll, hover: p.hover, active, note })
    }

    pub fn panel_hover(&mut self, hit: Hit) -> bool {
        let Mode::Panel(p) = &mut self.mode else {
            return false;
        };
        let hit = Some(hit).filter(|h| !matches!(h, Hit::Panel | Hit::Outside));
        let changed = p.hover != hit;
        p.hover = hit;
        changed
    }

    pub fn panel_scroll(&mut self, delta: i32, visible: usize) {
        let rows = self.rows().len();
        let Mode::Panel(p) = &mut self.mode else {
            return;
        };
        let max = rows.saturating_sub(visible);
        p.scroll = (p.scroll as i64 + delta as i64).clamp(0, max as i64) as usize;
    }

    pub fn panel_click(&mut self, hit: Hit, out: &mut Vec<HostEvent>) {
        let rows = self.rows();
        let Mode::Panel(p) = &mut self.mode else {
            return;
        };
        p.note = None;
        p.capture = None;
        match hit {
            Hit::Cell(i, side) => match rows.get(i).and_then(|r| r.action) {
                Some(Action::Tilt) if side == Side::Gamepad => {
                    p.note = Some("The left stick and d-pad tilt when they are not bound".to_string());
                }
                Some(a) => p.capture = Some(Capture { want: Want::Row(a, side), keys: Vec::new() }),
                None => p.note = Some("The mouse and the right stick with RT always point and touch".to_string()),
            },
            Hit::Remove(i) => {
                if let Some(a) = rows.get(i).and_then(|r| r.action) {
                    let k = self.unbind_side(a, Side::Keyboard);
                    let g = a != Action::Tilt && self.unbind_side(a, Side::Gamepad);
                    if k || g {
                        self.save();
                    }
                }
            }
            Hit::AddTouch => p.capture = Some(Capture { want: Want::Touch, keys: Vec::new() }),
            Hit::AddStick => p.capture = Some(Capture { want: Want::Stick, keys: Vec::new() }),
            Hit::Reset => {
                self.profile = Profile::defaults();
                self.save();
                if let Mode::Panel(p) = &mut self.mode {
                    p.note = Some("Default controls restored".to_string());
                    p.scroll = 0;
                }
            }
            Hit::Close => self.toggle_panel(out),
            Hit::Panel | Hit::Outside => {}
        }
    }

    pub fn panel_right_click(&mut self, hit: Hit) {
        let rows = self.rows();
        let Mode::Panel(p) = &mut self.mode else {
            return;
        };
        p.capture = None;
        if let Hit::Cell(i, side) = hit {
            if let Some(a) = rows.get(i).and_then(|r| r.action) {
                if (a, side) != (Action::Tilt, Side::Gamepad) && self.unbind_side(a, side) {
                    self.save();
                }
            }
        }
    }

    fn markers(&self) -> Vec<OverlayItem> {
        let mut seen: Vec<Action> = Vec::new();
        let mut items = Vec::new();
        for a in self.profile.pad.values().chain(self.profile.keys.values()) {
            let Some((x, y)) = a.point() else {
                continue;
            };
            if seen.contains(a) {
                continue;
            }
            seen.push(*a);
            let label = self.profile.inputs_for(*a).iter().map(Input::label).collect::<Vec<_>>().join("/");
            items.push(OverlayItem::Marker(label, x, y));
        }
        items
    }

    pub fn overlay(&mut self, now: f64) -> Vec<OverlayItem> {
        let mut items = Vec::new();
        match &self.mode {
            Mode::Quick(pick) => {
                items.extend(self.markers());
                let text = match pick {
                    None if self.pads.is_empty() => "Quick mapping - F3 when done\nPress a key to place it on the screen".to_string(),
                    None => "Quick mapping - F3 when done\nPress a key or button, or push the left stick".to_string(),
                    Some(i) => format!("Click where {} touches\nRight-click removes it, Esc cancels", i.label()),
                };
                items.push(OverlayItem::Banner(text));
            }
            Mode::Panel(p) => match &p.point {
                Some(i) => {
                    items.extend(self.markers());
                    let what = if i.wide() { "the joystick center for" } else { "where" };
                    let tail = if i.wide() { "" } else { " touches" };
                    items.push(OverlayItem::Banner(format!("Click {what} {}{tail}\nEsc cancels", i.label())));
                }
                None => {
                    if let Some(v) = self.panel_view() {
                        items.push(OverlayItem::Panel(v));
                    }
                }
            },
            Mode::Play => {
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
            c.profile.pad.insert(*k, Action::at(k.wide(), v.0, v.1));
        }
        c.input(PadInput::Connected("Pad".into()), 0.0, &mut Vec::new());
        c
    }

    fn run(c: &mut Controls, ev: PadInput) -> Vec<HostEvent> {
        let mut out = Vec::new();
        c.input(ev, 0.0, &mut out);
        out
    }

    fn press(c: &mut Controls, name: &str, down: bool) -> Vec<HostEvent> {
        let mut out = Vec::new();
        c.key(name, down, &mut out);
        out
    }

    fn temp_profile(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("appemulon-controls-{tag}-{}", std::process::id()));
        let path = dir.join("controllers").join("com.example.game.txt");
        (dir, path)
    }

    #[test]
    fn profile_round_trip() {
        let mut p = Profile::defaults();
        p.pad.insert(Control::Button(PadButton::A), Action::Touch(0.25, 0.75));
        p.pad.insert(Control::LeftStick, Action::Stick(0.1, 0.9));
        p.pad.insert(Control::Button(PadButton::Start), Action::Rotate);
        p.pad.insert(Control::Button(PadButton::Back), Action::Load(3));
        insert_key(&mut p.keys, KeyInput::One("z".into()), Action::Touch(1.0, 0.0));
        insert_key(&mut p.keys, four(["i", "j", "k", "l"]), Action::Stick(0.5, 0.5));
        insert_key(&mut p.keys, KeyInput::One("u+0021".into()), Action::Save(2));
        assert_eq!(Profile::parse(&p.to_text()), p);
    }

    #[test]
    fn profile_ignores_bad_lines() {
        let p = Profile::parse("a = 0.5 0.5\nzz = 0.1 0.1\nb = 3 -2\nx = nope\ny 0.2 0.2\nlstick = rotate\na = tilt\n");
        assert_eq!(p.pad.len(), 2);
        assert_eq!(p.pad[&Control::Button(PadButton::B)], Action::Touch(1.0, 0.0));
        let v2 = Profile::parse("version = 2\nkey z = 0.5\nkeys w a s = tilt\nkeys w w s d = tilt\nkey f2 = save 9\nkey x = tilt\nkeys up left down right = rotate\n");
        assert!(v2.keys.is_empty());
    }

    #[test]
    fn legacy_pad_profile_gets_keyboard_defaults() {
        let p = Profile::parse("a = 0.3000 0.6000\nlstick = 0.2000 0.8000\nup = 0.5000 0.1000\n");
        assert_eq!(p.pad[&Control::Button(PadButton::A)], Action::Touch(0.3, 0.6));
        assert_eq!(p.pad[&Control::LeftStick], Action::Stick(0.2, 0.8));
        assert_eq!(p.keys[&KeyInput::One("k".into())], Action::Touch(0.3, 0.6));
        assert_eq!(p.keys[&four(WASD)], Action::Stick(0.2, 0.8));
        assert_eq!(p.keys[&KeyInput::One("up".into())], Action::Touch(0.5, 0.1));
        assert!(!p.keys.values().any(|a| *a == Action::Tilt));
        assert_eq!(p.keys[&KeyInput::One("f5".into())], Action::Save(1));
        assert_eq!(p.keys[&KeyInput::One("shift+f12".into())], Action::Load(4));
        let text = p.to_text();
        assert!(text.starts_with("version = 2\n") && text.contains("a = 0.3000 0.6000\n") && text.contains("keys w a s d = 0.2000 0.8000\n"));
    }

    #[test]
    fn empty_profile_defaults() {
        let p = Profile::parse("");
        assert!(p.pad.is_empty());
        assert_eq!(p.keys[&four(ARROWS)], Action::Tilt);
        assert_eq!(p.keys[&KeyInput::One("f2".into())], Action::Rotate);
        assert_eq!(p, Profile::defaults());
        let cleared = Profile::parse("version = 2\n");
        assert!(cleared.keys.is_empty() && cleared.pad.is_empty());
    }

    #[test]
    fn keyboard_lines_do_not_parse_as_legacy_pad_lines() {
        let p = Profile::defaults();
        for line in p.to_text().lines().skip(1) {
            let (k, _) = line.split_once('=').unwrap_or(("", ""));
            assert!(Control::from_key(k.trim()).is_none());
        }
    }

    #[test]
    fn key_labels() {
        assert_eq!(four(ARROWS).label(), "ARROWS");
        assert_eq!(four(WASD).label(), "WASD");
        assert_eq!(four(["up", "a", "down", "d"]).label(), "UP/A/DOWN/D");
        assert_eq!(KeyInput::One("shift+f6".into()).label(), "SHIFT+F6");
        assert_eq!(KeyInput::One("u+0026".into()).label(), "&");
        assert_eq!(KeyInput::One("backspace".into()).label(), "BKSP");
    }

    #[test]
    fn key_touch_presses_and_releases_finger() {
        let mut c = engine(&[]);
        c.profile.keys.insert(KeyInput::One("z".into()), Action::Touch(0.3, 0.6));
        let down = press(&mut c, "z", true);
        assert_eq!(down, vec![HostEvent::Finger { id: KEY_FINGER, phase: TouchPhase::Began, x: 0.3, y: 0.6 }]);
        assert!(press(&mut c, "z", true).is_empty());
        let up = press(&mut c, "z", false);
        assert_eq!(up, vec![HostEvent::Finger { id: KEY_FINGER, phase: TouchPhase::Ended, x: 0.3, y: 0.6 }]);
    }

    #[test]
    fn two_keys_are_two_fingers() {
        let mut c = engine(&[]);
        c.profile.keys.insert(KeyInput::One("z".into()), Action::Touch(0.3, 0.6));
        c.profile.keys.insert(KeyInput::One("x".into()), Action::Touch(0.7, 0.6));
        let a = press(&mut c, "z", true);
        let b = press(&mut c, "x", true);
        let (HostEvent::Finger { id: ia, .. }, HostEvent::Finger { id: ib, .. }) = (&a[0], &b[0]) else {
            panic!("fingers expected");
        };
        assert_ne!(ia, ib);
        press(&mut c, "z", false);
        let again = press(&mut c, "z", true);
        assert!(matches!(again[..], [HostEvent::Finger { phase: TouchPhase::Began, .. }]));
    }

    #[test]
    fn unbound_key_is_not_consumed() {
        let mut c = engine(&[]);
        let mut out = Vec::new();
        assert!(!c.key("m", true, &mut out));
        assert!(out.is_empty());
    }

    #[test]
    fn arrows_tilt_by_default() {
        let mut c = engine(&[]);
        assert_eq!(press(&mut c, "left", true), vec![HostEvent::Lean { x: -1.0, y: 0.0 }]);
        assert_eq!(press(&mut c, "up", true), vec![HostEvent::Lean { x: -1.0, y: 1.0 }]);
        press(&mut c, "left", false);
        assert_eq!(press(&mut c, "up", false), vec![HostEvent::Lean { x: 0.0, y: 0.0 }]);
    }

    #[test]
    fn keyboard_joystick_moves_finger_around_center() {
        let mut c = engine(&[]);
        c.profile.keys.insert(four(WASD), Action::Stick(0.2, 0.8));
        let out = press(&mut c, "d", true);
        let HostEvent::Finger { phase, x, y, .. } = out[0] else { panic!("finger expected") };
        assert_eq!(phase, TouchPhase::Began);
        assert!((x - (0.2 + STICK_RADIUS)).abs() < 1e-6 && (y - 0.8).abs() < 1e-6);
        let out = press(&mut c, "w", true);
        let HostEvent::Finger { phase, x, y, .. } = out[0] else { panic!("finger expected") };
        assert_eq!(phase, TouchPhase::Moved);
        assert!(x > 0.2 && y < 0.8);
        press(&mut c, "d", false);
        let out = press(&mut c, "w", false);
        assert!(matches!(out[..], [HostEvent::Finger { phase: TouchPhase::Ended, .. }]));
    }

    #[test]
    fn function_keys_rotate_and_save() {
        let mut c = engine(&[]);
        assert_eq!(press(&mut c, "f2", true), vec![HostEvent::RotateDevice]);
        press(&mut c, "f2", false);
        press(&mut c, "shift+f5", true);
        press(&mut c, "shift+f5", false);
        press(&mut c, "shift+f7", true);
        press(&mut c, "f9", true);
        assert_eq!(c.take_state(), Some(StateRequest::Save(1)));
        assert_eq!(c.take_state(), Some(StateRequest::Save(3)));
        assert_eq!(c.take_state(), Some(StateRequest::Load(1)));
        assert_eq!(c.take_state(), None);
        let mut out = Vec::new();
        assert!(!c.key("f7", true, &mut out));
    }

    #[test]
    fn focus_loss_releases_keys() {
        let mut c = engine(&[]);
        c.profile.keys.insert(KeyInput::One("z".into()), Action::Touch(0.3, 0.6));
        press(&mut c, "z", true);
        press(&mut c, "right", true);
        let mut out = Vec::new();
        c.release_keys(&mut out);
        assert!(out.contains(&HostEvent::Finger { id: KEY_FINGER, phase: TouchPhase::Ended, x: 0.3, y: 0.6 }));
        assert!(out.contains(&HostEvent::Lean { x: 0.0, y: 0.0 }));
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
    fn pad_button_bound_to_state_and_rotate() {
        let mut c = engine(&[]);
        c.profile.pad.insert(Control::Button(PadButton::Start), Action::Save(2));
        c.profile.pad.insert(Control::Button(PadButton::Back), Action::Rotate);
        assert!(run(&mut c, PadInput::Button(PadButton::Start, true)).is_empty());
        assert_eq!(c.take_state(), Some(StateRequest::Save(2)));
        assert_eq!(run(&mut c, PadInput::Button(PadButton::Back, true)), vec![HostEvent::RotateDevice]);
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
        assert_eq!(c.profile().pad[&Control::Button(PadButton::B)], Action::Touch(0.4, 0.2));
        run(&mut c, PadInput::Axis(PadAxis::LeftY, 0.9));
        c.mapping_click(0.1, 0.9);
        assert_eq!(c.profile().pad[&Control::LeftStick], Action::Stick(0.1, 0.9));
        c.edit_key("m", &mut out);
        c.mapping_click(0.6, 0.6);
        assert_eq!(c.profile().keys[&KeyInput::One("m".into())], Action::Touch(0.6, 0.6));
        run(&mut c, PadInput::Button(PadButton::B, true));
        c.mapping_remove();
        assert!(!c.profile().pad.contains_key(&Control::Button(PadButton::B)));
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
        let (dir, path) = temp_profile("quick");
        let mut c = Controls::default();
        c.load(&path);
        let mut out = Vec::new();
        c.toggle_mapping(&mut out);
        run(&mut c, PadInput::Button(PadButton::Start, true));
        c.mapping_click(0.9, 0.05);
        let mut again = Controls::default();
        again.load(&path);
        assert_eq!(again.profile().pad[&Control::Button(PadButton::Start)], Action::Touch(0.9, 0.05));
        assert_eq!(again.profile().keys, Profile::defaults().keys);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn row_of(c: &Controls, a: Action) -> usize {
        c.panel_view().and_then(|v| v.rows.iter().position(|r| r.action == Some(a))).expect("row")
    }

    #[test]
    fn panel_adds_a_key_touch_and_saves_it() {
        let (dir, path) = temp_profile("panel");
        let mut c = Controls::default();
        c.load(&path);
        let mut out = Vec::new();
        c.toggle_panel(&mut out);
        assert!(c.panel_view().is_some());
        c.panel_click(Hit::AddTouch, &mut out);
        assert_eq!(c.panel_view().map(|v| v.active), Some(Some(Hit::AddTouch)));
        c.edit_key("space", &mut out);
        assert!(c.picking() && c.panel_view().is_none());
        c.mapping_click(0.5, 0.75);
        assert!(!c.picking());
        let v = c.panel_view().expect("panel");
        assert_eq!(v.rows[0].label, "TOUCH 50,75");
        assert_eq!(v.rows[0].keyboard, "SPACE");
        c.panel_click(Hit::Cell(0, Side::Gamepad), &mut out);
        run(&mut c, PadInput::Button(PadButton::A, true));
        assert_eq!(c.profile().pad[&Control::Button(PadButton::A)], Action::Touch(0.5, 0.75));
        let mut again = Controls::default();
        again.load(&path);
        assert_eq!(again.profile().keys[&KeyInput::One("space".into())], Action::Touch(0.5, 0.75));
        assert_eq!(again.profile().pad[&Control::Button(PadButton::A)], Action::Touch(0.5, 0.75));
        c.toggle_panel(&mut out);
        assert_eq!(press(&mut c, "space", true), vec![HostEvent::Finger { id: KEY_FINGER, phase: TouchPhase::Began, x: 0.5, y: 0.75 }]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn panel_adds_keyboard_joystick_from_four_keys() {
        let mut c = engine(&[]);
        let mut out = Vec::new();
        c.toggle_panel(&mut out);
        c.panel_click(Hit::AddStick, &mut out);
        for k in ["i", "j", "k"] {
            c.edit_key(k, &mut out);
            assert!(!c.picking());
        }
        c.edit_key("l", &mut out);
        assert!(c.picking());
        c.mapping_click(0.25, 0.5);
        assert_eq!(c.profile().keys[&four(["i", "j", "k", "l"])], Action::Stick(0.25, 0.5));
    }

    #[test]
    fn panel_reassigns_removes_and_resets() {
        let mut c = engine(&[]);
        let mut out = Vec::new();
        c.toggle_panel(&mut out);
        let save1 = row_of(&c, Action::Save(1));
        c.panel_click(Hit::Cell(save1, Side::Keyboard), &mut out);
        assert_eq!(c.panel_view().map(|v| v.active), Some(Some(Hit::Cell(save1, Side::Keyboard))));
        c.edit_key("p", &mut out);
        assert_eq!(c.profile().keys.get(&KeyInput::One("p".into())), Some(&Action::Save(1)));
        assert!(!c.profile().keys.contains_key(&KeyInput::One("f5".into())));
        let tilt = row_of(&c, Action::Tilt);
        c.panel_click(Hit::Cell(tilt, Side::Keyboard), &mut out);
        for k in ["w", "a", "s", "d"] {
            c.edit_key(k, &mut out);
        }
        assert_eq!(c.profile().keys.get(&four(WASD)), Some(&Action::Tilt));
        assert!(!c.profile().keys.contains_key(&four(ARROWS)));
        c.panel_click(Hit::Remove(row_of(&c, Action::Rotate)), &mut out);
        assert!(!c.profile().keys.values().any(|a| *a == Action::Rotate));
        c.panel_right_click(Hit::Cell(row_of(&c, Action::Load(1)), Side::Keyboard));
        assert!(!c.profile().keys.values().any(|a| *a == Action::Load(1)));
        c.panel_click(Hit::Reset, &mut out);
        assert_eq!(c.profile(), &Profile::defaults());
    }

    #[test]
    fn binding_a_key_steals_it_from_other_bindings() {
        let mut c = engine(&[]);
        let mut out = Vec::new();
        c.toggle_panel(&mut out);
        c.panel_click(Hit::AddTouch, &mut out);
        c.edit_key("up", &mut out);
        c.mapping_click(0.5, 0.5);
        assert!(!c.profile().keys.contains_key(&four(ARROWS)));
        assert_eq!(c.profile().keys[&KeyInput::One("up".into())], Action::Touch(0.5, 0.5));
    }

    #[test]
    fn panel_blocks_game_input_and_escape_steps_back() {
        let mut c = engine(&[(Control::Button(PadButton::A), (0.5, 0.5))]);
        let mut out = Vec::new();
        c.toggle_panel(&mut out);
        assert!(run(&mut c, PadInput::Button(PadButton::A, true)).is_empty());
        assert!(press(&mut c, "left", true).is_empty());
        c.panel_click(Hit::AddTouch, &mut out);
        c.edit_key("escape", &mut out);
        assert!(c.is_panel() && c.panel_view().map(|v| v.active) == Some(None));
        c.edit_key("escape", &mut out);
        assert!(!c.editing());
    }

    #[test]
    fn panel_scroll_is_clamped() {
        let mut c = engine(&[]);
        let mut out = Vec::new();
        c.toggle_panel(&mut out);
        let rows = c.panel_view().map(|v| v.rows.len()).unwrap_or(0);
        c.panel_scroll(100, 4);
        assert_eq!(c.panel_view().map(|v| v.scroll), Some(rows - 4));
        c.panel_scroll(-100, 4);
        assert_eq!(c.panel_view().map(|v| v.scroll), Some(0));
    }

    #[test]
    fn actions_are_listed_and_triggered_by_index() {
        let mut c = engine(&[(Control::Button(PadButton::A), (0.3, 0.6)), (Control::LeftStick, (0.2, 0.8))]);
        let actions = c.actions();
        assert_eq!(actions[0].action, Action::Touch(0.3, 0.6));
        assert_eq!(actions[0].gamepad, vec!["A".to_string()]);
        assert_eq!(actions[1].action, Action::Stick(0.2, 0.8));
        let tilt = actions.iter().position(|i| i.action == Action::Tilt).expect("tilt");
        let save = actions.iter().position(|i| i.action == Action::Save(1)).expect("save");
        let mut out = Vec::new();
        c.press_action(0, true, &mut out).expect("press");
        assert_eq!(out, vec![HostEvent::Finger { id: EXTERNAL_FINGER, phase: TouchPhase::Began, x: 0.3, y: 0.6 }]);
        out.clear();
        c.press_action(0, false, &mut out).expect("release");
        assert!(matches!(out[..], [HostEvent::Finger { phase: TouchPhase::Ended, .. }]));
        out.clear();
        c.action_vector(1, 1.0, 0.0, &mut out).expect("stick");
        let HostEvent::Finger { x, .. } = out[0] else { panic!("finger expected") };
        assert!((x - (0.2 + STICK_RADIUS)).abs() < 1e-6);
        out.clear();
        c.action_vector(tilt, 0.0, -2.0, &mut out).expect("tilt");
        assert_eq!(out, vec![HostEvent::Lean { x: 0.0, y: -1.0 }]);
        out.clear();
        c.action_vector(tilt, 0.0, 0.0, &mut out).expect("tilt off");
        assert_eq!(out, vec![HostEvent::Lean { x: 0.0, y: 0.0 }]);
        c.press_action(save, true, &mut out).expect("save");
        assert_eq!(c.take_state(), Some(StateRequest::Save(1)));
        assert!(c.press_action(1, true, &mut out).is_err());
        assert!(c.action_vector(0, 1.0, 0.0, &mut out).is_err());
        assert!(c.press_action(actions.len(), true, &mut out).is_err());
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

    #[test]
    fn key_script_parsing() {
        assert_eq!(parse_key_script("F1,2").unwrap(), vec![(2.0, "f1".to_string(), true), (2.1, "f1".to_string(), false)]);
        assert_eq!(parse_key_script("z=1,3").unwrap(), vec![(3.0, "z".to_string(), true)]);
        assert_eq!(parse_key_script("z=0,4").unwrap(), vec![(4.0, "z".to_string(), false)]);
        assert!(parse_key_script("z=2,4").is_err());
        assert!(parse_key_script("z").is_err());
        assert!(parse_key_script(" ,1").is_err());
    }
}

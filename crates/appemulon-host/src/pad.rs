use crate::controls::{PadAxis, PadButton, PadInput};
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
use std::collections::HashMap;

pub struct Pads {
    gilrs: Option<Gilrs>,
    names: HashMap<GamepadId, String>,
}

fn button(b: Button) -> Option<PadButton> {
    Some(match b {
        Button::South => PadButton::A,
        Button::East => PadButton::B,
        Button::West => PadButton::X,
        Button::North => PadButton::Y,
        Button::LeftTrigger => PadButton::LeftBumper,
        Button::RightTrigger => PadButton::RightBumper,
        Button::LeftTrigger2 => PadButton::LeftTrigger,
        Button::RightTrigger2 => PadButton::RightTrigger,
        Button::Select => PadButton::Back,
        Button::Start => PadButton::Start,
        Button::LeftThumb => PadButton::LeftStickPress,
        Button::RightThumb => PadButton::RightStickPress,
        Button::DPadUp => PadButton::Up,
        Button::DPadDown => PadButton::Down,
        Button::DPadLeft => PadButton::Left,
        Button::DPadRight => PadButton::Right,
        _ => return None,
    })
}

fn axis(a: Axis) -> Option<PadAxis> {
    Some(match a {
        Axis::LeftStickX => PadAxis::LeftX,
        Axis::LeftStickY => PadAxis::LeftY,
        Axis::RightStickX => PadAxis::RightX,
        Axis::RightStickY => PadAxis::RightY,
        _ => return None,
    })
}

impl Pads {
    pub fn new() -> Pads {
        let gilrs = match Gilrs::new() {
            Ok(g) => Some(g),
            Err(gilrs::Error::NotImplemented(g)) => Some(g),
            Err(e) => {
                eprintln!("[controller] controllers unavailable: {e}");
                None
            }
        };
        Pads { gilrs, names: HashMap::new() }
    }

    pub fn poll(&mut self, out: &mut Vec<PadInput>) {
        let Some(g) = self.gilrs.as_mut() else {
            return;
        };
        let present: Vec<(GamepadId, String)> = g.gamepads().map(|(id, p)| (id, p.name().to_string())).collect();
        for (id, name) in present {
            if let std::collections::hash_map::Entry::Vacant(e) = self.names.entry(id) {
                e.insert(name.clone());
                out.push(PadInput::Connected(name));
            }
        }
        while let Some(ev) = g.next_event() {
            match ev.event {
                EventType::Connected => {
                    if let std::collections::hash_map::Entry::Vacant(e) = self.names.entry(ev.id) {
                        let name = g.gamepad(ev.id).name().to_string();
                        e.insert(name.clone());
                        out.push(PadInput::Connected(name));
                    }
                }
                EventType::Disconnected => {
                    if let Some(name) = self.names.remove(&ev.id) {
                        out.push(PadInput::Disconnected(name));
                    }
                }
                EventType::ButtonPressed(b, _) => {
                    if let Some(b) = button(b) {
                        out.push(PadInput::Button(b, true));
                    }
                }
                EventType::ButtonReleased(b, _) => {
                    if let Some(b) = button(b) {
                        out.push(PadInput::Button(b, false));
                    }
                }
                EventType::ButtonChanged(b @ (Button::LeftTrigger2 | Button::RightTrigger2), v, _) => {
                    if let Some(b) = button(b) {
                        out.push(PadInput::Pressure(b, v));
                    }
                }
                EventType::AxisChanged(a, v, _) => {
                    if let Some(a) = axis(a) {
                        out.push(PadInput::Axis(a, v));
                    }
                }
                _ => {}
            }
        }
    }
}

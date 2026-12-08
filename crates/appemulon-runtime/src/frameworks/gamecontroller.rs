use crate::foundation::runloop::call_block_later_raw;
use crate::frameworks::DataFn;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, alloc_object, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::{PadAxis, PadButton, PadInput};

const BUTTON: u8 = 0;
const AXIS: u8 = 1;
const DPAD: u8 = 2;

const A: usize = 0;
const B: usize = 1;
const X: usize = 2;
const Y: usize = 3;
const LEFT_SHOULDER: usize = 4;
const RIGHT_SHOULDER: usize = 5;
const LEFT_TRIGGER: usize = 6;
const RIGHT_TRIGGER: usize = 7;
const DIRECTION_PAD: usize = 8;
const LEFT_STICK: usize = 9;
const RIGHT_STICK: usize = 10;

const PAD_X: usize = 0;
const PAD_Y: usize = 1;
const PAD_UP: usize = 2;
const PAD_DOWN: usize = 3;
const PAD_LEFT: usize = 4;
const PAD_RIGHT: usize = 5;

const PRESS_THRESHOLD: f32 = 0.1;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    controller: Id,
    pads: u32,
    arrows: [bool; 4],
    native: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Element {
    kind: u8,
    analog: bool,
    value: f32,
    pressed: bool,
    pressure: bool,
    parts: Vec<Id>,
    collection: Id,
    handler: GuestPtr,
    pressed_handler: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Profile {
    controller: Id,
    extended: bool,
    handler: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Controller {
    name: String,
    player: i32,
    gamepad: Id,
    extended: Id,
    elements: Vec<Id>,
    paused: GuestPtr,
    queue: GuestPtr,
}

fn element(m: &mut Machine, id: Id) -> &mut Element {
    if m.objc.host::<Element>(id).is_none() {
        m.objc.set_host(id, Element::default());
    }
    m.objc.host_mut::<Element>(id).unwrap()
}

fn profile(m: &mut Machine, id: Id) -> &mut Profile {
    if m.objc.host::<Profile>(id).is_none() {
        m.objc.set_host(id, Profile::default());
    }
    m.objc.host_mut::<Profile>(id).unwrap()
}

fn controller(m: &mut Machine, id: Id) -> &mut Controller {
    if m.objc.host::<Controller>(id).is_none() {
        m.objc.set_host(id, Controller { player: -1, ..Controller::default() });
    }
    m.objc.host_mut::<Controller>(id).unwrap()
}

fn new_element(m: &mut Machine, class: &str, kind: u8, analog: bool, collection: Id) -> Id {
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Element { kind, analog, collection, ..Element::default() });
    o
}

fn new_direction_pad(m: &mut Machine, analog: bool, collection: Id) -> Id {
    let pad = new_element(m, "GCControllerDirectionPad", DPAD, analog, collection);
    let x = new_element(m, "GCControllerAxisInput", AXIS, analog, pad);
    let y = new_element(m, "GCControllerAxisInput", AXIS, analog, pad);
    let mut parts = vec![x, y];
    for _ in 0..4 {
        parts.push(new_element(m, "GCControllerButtonInput", BUTTON, analog, pad));
    }
    element(m, pad).parts = parts;
    pad
}

fn new_controller(m: &mut Machine, name: &str) -> Id {
    let ctl = alloc_object(m, objc::class_named(m, "GCController"));
    let gamepad = alloc_object(m, objc::class_named(m, "GCGamepad"));
    let extended = alloc_object(m, objc::class_named(m, "GCExtendedGamepad"));
    m.objc.set_host(gamepad, Profile { controller: ctl, extended: false, handler: 0 });
    m.objc.set_host(extended, Profile { controller: ctl, extended: true, handler: 0 });
    let mut elements = Vec::new();
    for slot in 0..=RIGHT_STICK {
        let e = match slot {
            DIRECTION_PAD => new_direction_pad(m, false, extended),
            LEFT_STICK | RIGHT_STICK => new_direction_pad(m, true, extended),
            LEFT_TRIGGER | RIGHT_TRIGGER => new_element(m, "GCControllerButtonInput", BUTTON, true, extended),
            _ => new_element(m, "GCControllerButtonInput", BUTTON, false, extended),
        };
        elements.push(e);
    }
    let queue = crate::libc::dispatch::main_queue(m);
    m.objc.set_host(ctl, Controller { name: name.to_string(), player: -1, gamepad, extended, elements, paused: 0, queue });
    ctl
}

fn post(m: &mut Machine, name: &str, ctl: Id) {
    let n = crate::foundation::string::get_or_constant(m, name);
    let note = crate::foundation::notification::new_notification(m, n, ctl, NIL);
    crate::foundation::notification::post(m, note);
}

fn notify_profiles(m: &mut Machine, slot: usize, el: Id) {
    let ctl = m.fw.gamecontroller.controller;
    let (gamepad, extended) = {
        let c = controller(m, ctl);
        (c.gamepad, c.extended)
    };
    for p in [gamepad, extended] {
        let (handler, ext) = {
            let d = profile(m, p);
            (d.handler, d.extended)
        };
        if handler != 0 && (ext || slot <= DIRECTION_PAD) {
            call_block_later_raw(m, handler, &[p, el], &[p, el]);
        }
    }
}

fn set_button(m: &mut Machine, el: Id, value: f32, pressed: bool) -> bool {
    let d = element(m, el);
    if d.value == value && d.pressed == pressed {
        return false;
    }
    let pressed_changed = d.pressed != pressed;
    d.value = value;
    d.pressed = pressed;
    let (handler, pressed_handler) = (d.handler, d.pressed_handler);
    let raw = [el, value.to_bits(), pressed as u32];
    if handler != 0 {
        call_block_later_raw(m, handler, &raw, &[el]);
    }
    if pressed_changed && pressed_handler != 0 {
        call_block_later_raw(m, pressed_handler, &raw, &[el]);
    }
    true
}

fn set_axis(m: &mut Machine, el: Id, value: f32) -> bool {
    let d = element(m, el);
    if d.value == value {
        return false;
    }
    d.value = value;
    let handler = d.handler;
    if handler != 0 {
        call_block_later_raw(m, handler, &[el, value.to_bits()], &[el]);
    }
    true
}

fn set_direction_pad(m: &mut Machine, slot: usize, x: f32, y: f32) {
    let ctl = m.fw.gamecontroller.controller;
    let pad = controller(m, ctl).elements[slot];
    let parts = element(m, pad).parts.clone();
    let mut changed = set_axis(m, parts[PAD_X], x);
    changed |= set_axis(m, parts[PAD_Y], y);
    for (i, v) in [(PAD_UP, y), (PAD_DOWN, -y), (PAD_LEFT, -x), (PAD_RIGHT, x)] {
        let v = v.max(0.0);
        changed |= set_button(m, parts[i], v, v > PRESS_THRESHOLD);
    }
    if !changed {
        return;
    }
    let handler = element(m, pad).handler;
    if handler != 0 {
        call_block_later_raw(m, handler, &[pad, x.to_bits(), y.to_bits()], &[pad]);
    }
    notify_profiles(m, slot, pad);
}

fn press(m: &mut Machine, slot: usize, value: f32, pressed: bool) {
    let ctl = m.fw.gamecontroller.controller;
    let el = controller(m, ctl).elements[slot];
    if set_button(m, el, value, pressed) {
        notify_profiles(m, slot, el);
    }
}

fn slot_of(b: PadButton) -> Option<usize> {
    Some(match b {
        PadButton::A => A,
        PadButton::B => B,
        PadButton::X => X,
        PadButton::Y => Y,
        PadButton::LeftBumper => LEFT_SHOULDER,
        PadButton::RightBumper => RIGHT_SHOULDER,
        PadButton::LeftTrigger => LEFT_TRIGGER,
        PadButton::RightTrigger => RIGHT_TRIGGER,
        _ => return None,
    })
}

fn arrow_of(b: PadButton) -> Option<usize> {
    Some(match b {
        PadButton::Up => 0,
        PadButton::Down => 1,
        PadButton::Left => 2,
        PadButton::Right => 3,
        _ => return None,
    })
}

fn stick_value(m: &mut Machine, slot: usize, part: usize) -> f32 {
    let ctl = m.fw.gamecontroller.controller;
    let pad = controller(m, ctl).elements[slot];
    let el = element(m, pad).parts[part];
    element(m, el).value
}

pub fn handle_input(m: &mut Machine, input: PadInput) {
    match input {
        PadInput::Connected(name) => {
            m.fw.gamecontroller.pads += 1;
            if m.fw.gamecontroller.controller == NIL {
                m.fw.gamecontroller.controller = new_controller(m, &name);
            }
            let ctl = m.fw.gamecontroller.controller;
            if m.fw.gamecontroller.pads == 1 {
                controller(m, ctl).name = name;
                post(m, "GCControllerDidConnectNotification", ctl);
            }
        }
        PadInput::Disconnected(_) => {
            let ctl = m.fw.gamecontroller.controller;
            if m.fw.gamecontroller.pads == 0 || ctl == NIL {
                return;
            }
            m.fw.gamecontroller.pads -= 1;
            if m.fw.gamecontroller.pads == 0 {
                post(m, "GCControllerDidDisconnectNotification", ctl);
            }
        }
        _ if m.fw.gamecontroller.pads == 0 => {}
        PadInput::Button(PadButton::Start, true) => {
            let ctl = m.fw.gamecontroller.controller;
            let paused = controller(m, ctl).paused;
            if paused != 0 {
                call_block_later_raw(m, paused, &[ctl], &[ctl]);
            }
        }
        PadInput::Button(b, down) => {
            if let Some(i) = arrow_of(b) {
                m.fw.gamecontroller.arrows[i] = down;
                let [up, dn, left, right] = m.fw.gamecontroller.arrows;
                let x = right as i32 as f32 - left as i32 as f32;
                let y = up as i32 as f32 - dn as i32 as f32;
                set_direction_pad(m, DIRECTION_PAD, x, y);
            } else if let Some(slot) = slot_of(b) {
                let ctl = m.fw.gamecontroller.controller;
                let el = controller(m, ctl).elements[slot];
                let d = element(m, el);
                let value = if d.pressure { d.value } else if down { 1.0 } else { 0.0 };
                press(m, slot, value, down);
            }
        }
        PadInput::Pressure(b, v) => {
            if let Some(slot) = slot_of(b) {
                let ctl = m.fw.gamecontroller.controller;
                let el = controller(m, ctl).elements[slot];
                let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
                let pressed = element(m, el).pressed;
                element(m, el).pressure = true;
                press(m, slot, v, pressed);
            }
        }
        PadInput::Axis(a, v) => {
            let v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 };
            let (slot, horizontal) = match a {
                PadAxis::LeftX => (LEFT_STICK, true),
                PadAxis::LeftY => (LEFT_STICK, false),
                PadAxis::RightX => (RIGHT_STICK, true),
                PadAxis::RightY => (RIGHT_STICK, false),
            };
            let (x, y) = if horizontal { (v, stick_value(m, slot, PAD_Y)) } else { (stick_value(m, slot, PAD_X), v) };
            set_direction_pad(m, slot, x, y);
        }
    }
}

fn use_native_pad(m: &mut Machine) {
    if !m.fw.gamecontroller.native {
        m.fw.gamecontroller.native = true;
        if m.options.trace {
            crate::libc::write_stderr(b"[trace] the game reads the controller directly\n");
        }
    }
    if let Some(host) = m.fw.uikit.host.as_mut() {
        host.set_native_pad(true);
    }
}

fn connected(m: &Machine) -> Id {
    if m.fw.gamecontroller.pads > 0 {
        m.fw.gamecontroller.controller
    } else {
        NIL
    }
}

fn controllers(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let ctl = connected(m);
    let list: Vec<Id> = if ctl == NIL { Vec::new() } else { vec![ctl] };
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn start_discovery(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    if handler != 0 {
        crate::foundation::runloop::call_block_later(m, handler, &[]);
    }
}

fn stop_discovery(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn vendor_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let name = controller(m, this).name.clone();
    let s = crate::foundation::string::new_autoreleased(m, &name);
    m.ret_u32(s);
}

fn attached_to_device(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn player_index(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = controller(m, this).player;
    m.ret_i32(p);
}

fn set_player_index(m: &mut Machine) {
    let (this, _sel, index): (Id, Sel, i32) = m.args();
    controller(m, this).player = index.max(-1);
}

fn gamepad(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    use_native_pad(m);
    let p = controller(m, this).gamepad;
    m.ret_u32(p);
}

fn extended_gamepad(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    use_native_pad(m);
    let p = controller(m, this).extended;
    m.ret_u32(p);
}

fn no_profile(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn replace_block(m: &mut Machine, old: GuestPtr, new: GuestPtr) -> GuestPtr {
    if old != 0 {
        release_block(m, old);
    }
    if new != 0 {
        copy_block(m, new)
    } else {
        0
    }
}

fn paused_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = controller(m, this).paused;
    m.ret_u32(h);
}

fn set_paused_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let old = controller(m, this).paused;
    let h = replace_block(m, old, block);
    controller(m, this).paused = h;
}

fn handler_queue(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let q = controller(m, this).queue;
    m.ret_u32(q);
}

fn set_handler_queue(m: &mut Machine) {
    let (this, _sel, queue): (Id, Sel, GuestPtr) = m.args();
    let main = crate::libc::dispatch::main_queue(m);
    if queue != main {
        panic!("GCController handlerQueue: only the main queue is implemented");
    }
    controller(m, this).queue = queue;
}

fn profile_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = profile(m, this).controller;
    m.ret_u32(c);
}

fn profile_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = profile(m, this).handler;
    m.ret_u32(h);
}

fn set_profile_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let old = profile(m, this).handler;
    let h = replace_block(m, old, block);
    profile(m, this).handler = h;
}

fn profile_element(m: &mut Machine, slot: usize) {
    let (this, _sel): (Id, Sel) = m.args();
    let ctl = profile(m, this).controller;
    let e = controller(m, ctl).elements.get(slot).copied().unwrap_or(NIL);
    m.ret_u32(e);
}

fn button_a(m: &mut Machine) {
    profile_element(m, A);
}

fn button_b(m: &mut Machine) {
    profile_element(m, B);
}

fn button_x(m: &mut Machine) {
    profile_element(m, X);
}

fn button_y(m: &mut Machine) {
    profile_element(m, Y);
}

fn left_shoulder(m: &mut Machine) {
    profile_element(m, LEFT_SHOULDER);
}

fn right_shoulder(m: &mut Machine) {
    profile_element(m, RIGHT_SHOULDER);
}

fn left_trigger(m: &mut Machine) {
    profile_element(m, LEFT_TRIGGER);
}

fn right_trigger(m: &mut Machine) {
    profile_element(m, RIGHT_TRIGGER);
}

fn dpad(m: &mut Machine) {
    profile_element(m, DIRECTION_PAD);
}

fn left_thumbstick(m: &mut Machine) {
    profile_element(m, LEFT_STICK);
}

fn right_thumbstick(m: &mut Machine) {
    profile_element(m, RIGHT_STICK);
}

fn element_collection(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = element(m, this).collection;
    m.ret_u32(c);
}

fn element_analog(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = element(m, this).analog;
    m.ret_bool(a);
}

fn element_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = element(m, this).value;
    m.ret_f32(v);
}

fn element_pressed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = element(m, this).pressed;
    m.ret_bool(p);
}

fn value_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = element(m, this).handler;
    m.ret_u32(h);
}

fn set_value_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let old = element(m, this).handler;
    let h = replace_block(m, old, block);
    element(m, this).handler = h;
}

fn pressed_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = element(m, this).pressed_handler;
    m.ret_u32(h);
}

fn set_pressed_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let old = element(m, this).pressed_handler;
    let h = replace_block(m, old, block);
    element(m, this).pressed_handler = h;
}

fn pad_part(m: &mut Machine, part: usize) {
    let (this, _sel): (Id, Sel) = m.args();
    let e = element(m, this).parts.get(part).copied().unwrap_or(NIL);
    m.ret_u32(e);
}

fn x_axis(m: &mut Machine) {
    pad_part(m, PAD_X);
}

fn y_axis(m: &mut Machine) {
    pad_part(m, PAD_Y);
}

fn up(m: &mut Machine) {
    pad_part(m, PAD_UP);
}

fn down(m: &mut Machine) {
    pad_part(m, PAD_DOWN);
}

fn left(m: &mut Machine) {
    pad_part(m, PAD_LEFT);
}

fn right(m: &mut Machine) {
    pad_part(m, PAD_RIGHT);
}

fn voip_allowed(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

fn cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, s);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn did_connect(m: &mut Machine) -> GuestPtr {
    cell(m, "GCControllerDidConnectNotification")
}

fn did_disconnect(m: &mut Machine) -> GuestPtr {
    cell(m, "GCControllerDidDisconnectNotification")
}

pub const DATA: &[(&str, DataFn)] = &[("_GCControllerDidConnectNotification", did_connect), ("_GCControllerDidDisconnectNotification", did_disconnect)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GCController",
        superclass: Some("NSObject"),
        class_methods: &[
            ("controllers", controllers),
            ("startWirelessControllerDiscoveryWithCompletionHandler:", start_discovery),
            ("stopWirelessControllerDiscovery", stop_discovery),
        ],
        instance_methods: &[
            ("vendorName", vendor_name),
            ("isAttachedToDevice", attached_to_device),
            ("playerIndex", player_index),
            ("setPlayerIndex:", set_player_index),
            ("gamepad", gamepad),
            ("extendedGamepad", extended_gamepad),
            ("microGamepad", no_profile),
            ("motion", no_profile),
            ("controllerPausedHandler", paused_handler),
            ("setControllerPausedHandler:", set_paused_handler),
            ("handlerQueue", handler_queue),
            ("setHandlerQueue:", set_handler_queue),
        ],
    },
    ClassTemplate {
        name: "GCGamepad",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("controller", profile_controller),
            ("valueChangedHandler", profile_handler),
            ("setValueChangedHandler:", set_profile_handler),
            ("buttonA", button_a),
            ("buttonB", button_b),
            ("buttonX", button_x),
            ("buttonY", button_y),
            ("leftShoulder", left_shoulder),
            ("rightShoulder", right_shoulder),
            ("dpad", dpad),
        ],
    },
    ClassTemplate {
        name: "GCExtendedGamepad",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("controller", profile_controller),
            ("valueChangedHandler", profile_handler),
            ("setValueChangedHandler:", set_profile_handler),
            ("buttonA", button_a),
            ("buttonB", button_b),
            ("buttonX", button_x),
            ("buttonY", button_y),
            ("leftShoulder", left_shoulder),
            ("rightShoulder", right_shoulder),
            ("leftTrigger", left_trigger),
            ("rightTrigger", right_trigger),
            ("dpad", dpad),
            ("leftThumbstick", left_thumbstick),
            ("rightThumbstick", right_thumbstick),
        ],
    },
    ClassTemplate {
        name: "GCControllerElement",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("collection", element_collection), ("isAnalog", element_analog)],
    },
    ClassTemplate {
        name: "GCControllerButtonInput",
        superclass: Some("GCControllerElement"),
        class_methods: &[],
        instance_methods: &[
            ("value", element_value),
            ("isPressed", element_pressed),
            ("valueChangedHandler", value_handler),
            ("setValueChangedHandler:", set_value_handler),
            ("pressedChangedHandler", pressed_handler),
            ("setPressedChangedHandler:", set_pressed_handler),
        ],
    },
    ClassTemplate {
        name: "GCControllerAxisInput",
        superclass: Some("GCControllerElement"),
        class_methods: &[],
        instance_methods: &[("value", element_value), ("valueChangedHandler", value_handler), ("setValueChangedHandler:", set_value_handler)],
    },
    ClassTemplate {
        name: "GCControllerDirectionPad",
        superclass: Some("GCControllerElement"),
        class_methods: &[],
        instance_methods: &[
            ("xAxis", x_axis),
            ("yAxis", y_axis),
            ("up", up),
            ("down", down),
            ("left", left),
            ("right", right),
            ("valueChangedHandler", value_handler),
            ("setValueChangedHandler:", set_value_handler),
        ],
    },
    ClassTemplate { name: "GKVoiceChat", superclass: Some("NSObject"), class_methods: &[("isVoIPAllowed", voip_allowed)], instance_methods: &[] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn value(b: &mut Bench, el: Id) -> f32 {
        f32::from_bits(b.msg(el, "value", &[]))
    }

    fn connected_count(b: &mut Bench) -> u32 {
        let list = b.class_msg("GCController", "controllers", &[]);
        b.msg(list, "count", &[])
    }

    #[test]
    fn pad_input_reaches_the_extended_profile() {
        let mut b = Bench::new();
        assert_eq!(connected_count(&mut b), 0);
        handle_input(&mut b.m, PadInput::Connected("Pad".into()));
        assert_eq!(connected_count(&mut b), 1);
        let list = b.class_msg("GCController", "controllers", &[]);
        let ctl = b.msg(list, "objectAtIndex:", &[0]);
        let pad = b.msg(ctl, "extendedGamepad", &[]);
        assert_eq!(b.msg(pad, "controller", &[]), ctl);
        let a = b.msg(pad, "buttonA", &[]);
        handle_input(&mut b.m, PadInput::Button(PadButton::A, true));
        assert_eq!(b.msg(a, "isPressed", &[]), 1);
        assert_eq!(value(&mut b, a), 1.0);
        handle_input(&mut b.m, PadInput::Button(PadButton::A, false));
        assert_eq!(b.msg(a, "isPressed", &[]), 0);
        let stick = b.msg(pad, "leftThumbstick", &[]);
        handle_input(&mut b.m, PadInput::Axis(PadAxis::LeftY, 0.75));
        let up = b.msg(stick, "up", &[]);
        let down = b.msg(stick, "down", &[]);
        let y = b.msg(stick, "yAxis", &[]);
        assert_eq!((b.msg(up, "isPressed", &[]), b.msg(down, "isPressed", &[])), (1, 0));
        assert_eq!(value(&mut b, y), 0.75);
        let dpad = b.msg(pad, "dpad", &[]);
        let x = b.msg(dpad, "xAxis", &[]);
        handle_input(&mut b.m, PadInput::Button(PadButton::Right, true));
        handle_input(&mut b.m, PadInput::Button(PadButton::Left, true));
        assert_eq!(value(&mut b, x), 0.0);
        handle_input(&mut b.m, PadInput::Button(PadButton::Left, false));
        assert_eq!(value(&mut b, x), 1.0);
        let trigger = b.msg(pad, "leftTrigger", &[]);
        handle_input(&mut b.m, PadInput::Pressure(PadButton::LeftTrigger, 0.25));
        assert_eq!((value(&mut b, trigger), b.msg(trigger, "isPressed", &[])), (0.25, 0));
        handle_input(&mut b.m, PadInput::Disconnected("Pad".into()));
        assert_eq!(connected_count(&mut b), 0);
    }
}

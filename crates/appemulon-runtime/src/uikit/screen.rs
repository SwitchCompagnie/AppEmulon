use crate::objc;
use crate::objc::alloc_object;
use crate::objc::CategoryTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ScreenModeData;

fn screen_mode(m: &mut Machine) -> Id {
    if m.fw.uikit.screen_mode == NIL {
        let cls = objc::class_named(m, "UIScreenMode");
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, ScreenModeData);
        m.fw.uikit.screen_mode = o;
    }
    m.fw.uikit.screen_mode
}

fn screen_current_mode(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = screen_mode(m);
    m.ret_u32(r);
}

fn screen_available_modes(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let mode = screen_mode(m);
    let r = crate::foundation::array::new_array_autoreleased(m, &[mode]);
    m.ret_u32(r);
}

fn screen_brightness(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.brightness;
    m.ret_f32(r);
}

fn screen_set_brightness(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, f32) = m.args();
    m.fw.uikit.brightness = v.clamp(0.0, 1.0);
}

fn screen_overscan(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.overscan;
    m.ret_u32(r);
}

fn screen_set_overscan(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, u32) = m.args();
    m.fw.uikit.overscan = v;
}

fn screen_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn screen_set_mode(m: &mut Machine) {
    let (_this, _sel, mode): (Id, Sel, Id) = m.args();
    let ours = screen_mode(m);
    if mode != ours {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[UIScreen setCurrentMode:]: the mode is not one of the screen's availableModes");
    }
}

fn mode_size(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let b = super::screen_bounds();
    m.ret_struct(dest, super::geometry::Size { w: b.w * super::screen_scale(), h: b.h * super::screen_scale() });
}

fn mode_aspect(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f32(1.0);
}

pub const CLASSES: &[crate::objc::ClassTemplate] = &[
    crate::objc::ClassTemplate {
    name: "UIScreenMode",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("size", mode_size), ("pixelAspectRatio", mode_aspect)],
}
];

fn maximum_frames_per_second(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(60);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIScreen",
        class_methods: &[],
        instance_methods: &[
            ("maximumFramesPerSecond", maximum_frames_per_second),
            ("currentMode", screen_current_mode),
            ("setCurrentMode:", screen_set_mode),
            ("preferredMode", screen_current_mode),
            ("availableModes", screen_available_modes),
            ("brightness", screen_brightness),
            ("setBrightness:", screen_set_brightness),
            ("overscanCompensation", screen_overscan),
            ("setOverscanCompensation:", screen_set_overscan),
            ("mirroredScreen", screen_nil),
        ],
    },
];

use super::geometry::Rect;
use super::misc::ColorData;
use super::{ext, ext_get};
use crate::objc::{self, alloc_object, autorelease, msg, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PatternColor {
    pub image: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct WindowLevel(pub f32);

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct WebHistory {
    pub request: Id,
    pub detects_phone: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct CellAction(pub Sel);

fn begin_background_task(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    m.fw.uikit.next_background_task += 1;
    let id = m.fw.uikit.next_background_task;
    if handler != 0 {
        let b = crate::libc::blocks::copy_block(m, handler);
        m.fw.uikit.background_tasks.push((id, b));
    } else {
        m.fw.uikit.background_tasks.push((id, 0));
    }
    m.ret_u32(id);
}

fn end_background_task(m: &mut Machine) {
    let (_this, _sel, id): (Id, Sel, u32) = m.args();
    if let Some(pos) = m.fw.uikit.background_tasks.iter().position(|(t, _)| *t == id) {
        let (_, b) = m.fw.uikit.background_tasks.remove(pos);
        if b != 0 {
            crate::libc::blocks::release_block(m, b);
        }
    }
}

fn background_time_remaining(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f64(f64::MAX);
}

fn enabled_remote_types(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(0);
}

fn set_status_bar_orientation(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, i32) = m.args();
    apply_status_bar_orientation(m, o);
}

pub fn apply_status_bar_orientation(m: &mut Machine, o: i32) {
    m.fw.uikit.status_bar_orientation = o;
    let device = m.fw.uikit.device_orientation;
    if o != device && (1..=4).contains(&o) && super::app::saved_orientation(m).is_none() {
        super::set_device_orientation(m, o);
    }
    if !(1..=4).contains(&o) {
        return;
    }
    let mut pairs: Vec<(Id, Id)> = m.fw.uikit.root_controllers.iter().map(|(w, v)| (*w, *v)).collect();
    pairs.extend(m.fw.uikit.rotating_windows.iter().map(|(w, v)| (*w, *v)));
    for (win, vc) in pairs {
        let from = super::controller::links(m, vc).orientation;
        if from != 0 && from != o && super::controller::supports(m, vc, o) {
            super::app::rotate_controller(m, vc, win, from, o);
        }
    }
}

fn status_bar_frame(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = if m.fw.uikit.status_bar_hidden {
        Rect::default()
    } else {
        let b = super::screen_bounds();
        match m.fw.uikit.status_bar_orientation {
            3 => Rect::new(b.w - 20.0, 0.0, 20.0, b.h),
            4 => Rect::new(0.0, 0.0, 20.0, b.h),
            2 => Rect::new(0.0, b.h - 20.0, b.w, 20.0),
            _ => Rect::new(0.0, 0.0, b.w, 20.0),
        }
    };
    m.ret_struct(dest, r);
}

fn network_indicator(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.network_indicator;
    m.ret_bool(r);
}

fn named(m: &mut Machine, cls: Class, c: ColorData) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    autorelease(m, o)
}

macro_rules! color {
    ($name:ident, $r:expr, $g:expr, $b:expr, $a:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let r = named(m, cls, ColorData { r: $r, g: $g, b: $b, a: $a });
            m.ret_u32(r);
        }
    };
}

color!(yellow, 1.0, 1.0, 0.0, 1.0);
color!(cyan, 0.0, 1.0, 1.0, 1.0);
color!(magenta, 1.0, 0.0, 1.0, 1.0);
color!(orange, 1.0, 0.5, 0.0, 1.0);
color!(purple, 0.5, 0.0, 0.5, 1.0);
color!(brown, 0.6, 0.4, 0.2, 1.0);
color!(light_text, 1.0, 1.0, 1.0, 0.6);
color!(dark_text, 0.0, 0.0, 0.0, 1.0);
color!(group_table_background, 0.773, 0.8, 0.831, 1.0);
color!(flipside_background, 0.122, 0.129, 0.141, 1.0);
color!(scroll_view_textured_background, 0.435, 0.443, 0.475, 1.0);

fn color_with_cgcolor(m: &mut Machine) {
    let (cls, _sel, cg): (Class, Sel, Id) = m.args();
    if let Some(p) = m.objc.host::<PatternColor>(cg).map(|p| p.image) {
        let o = alloc_object(m, cls);
        let img = objc::retain(m, p);
        m.objc.set_host(o, PatternColor { image: img });
        let r = autorelease(m, o);
        m.ret_u32(r);
        return;
    }
    let c = super::misc::color_of(m, cg);
    let r = named(m, cls, c);
    m.ret_u32(r);
}

fn color_with_pattern(m: &mut Machine) {
    let (cls, _sel, img): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let img = objc::retain(m, img);
    m.objc.set_host(o, PatternColor { image: img });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_pattern(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    let img = objc::retain(m, img);
    m.objc.set_host(this, PatternColor { image: img });
    m.ret_u32(this);
}

fn color_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(i) = m.objc.host::<PatternColor>(this).map(|p| p.image) {
        super::compositor::forget_pattern(m, this);
        objc::release(m, i);
    }
    objc::free_object(m, this);
}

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

fn web_can_go(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn web_go(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn web_reload(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let req = ext_get::<WebHistory>(m, this).map(|h| h.request).unwrap_or(NIL);
    if req != NIL {
        msg(m, this, "loadRequest:", &[req]);
    }
}

fn web_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WebHistory>(m, this).map(|h| h.request).unwrap_or(NIL);
    m.ret_u32(r);
}

pub fn web_remember_request(m: &mut Machine, this: Id, req: Id) {
    let req = objc::retain(m, req);
    let old = std::mem::replace(&mut ext::<WebHistory>(m, this).request, req);
    objc::release(m, old);
}

fn web_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(h) = super::ext_take::<WebHistory>(m, this) {
        objc::release(m, h.request);
    }
    m.fw.uikit.webview_data.remove(&this);
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn web_set_detects(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<WebHistory>(m, this).detects_phone = v;
}

fn web_detects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WebHistory>(m, this).is_some_and(|h| h.detects_phone);
    m.ret_bool(r);
}

fn vc_nib_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<super::view::ControllerData>(this).map(|c| c.nib_name).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_nib_bundle(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "NSBundle");
    let r = msg(m, cls, "mainBundle", &[]);
    m.ret_u32(r);
}

fn cell_set_accessory_action(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    ext::<CellAction>(m, this).0 = s;
}

fn cell_accessory_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<CellAction>(m, this).map(|a| a.0).unwrap_or(0);
    m.ret_u32(r);
}

fn music_set_time(m: &mut Machine) {
    let (_this, _sel, _t): (Id, Sel, f64) = m.args();
}

fn media_can_filter(m: &mut Machine) {
    let (_cls, _sel, prop): (Class, Sel, Id) = m.args();
    let p = if prop == NIL { String::new() } else { crate::foundation::string::to_rust(m, prop) };
    let r = matches!(
        p.as_str(),
        "persistentID" | "mediaType" | "title" | "albumTitle" | "artist" | "albumArtist" | "genre" | "composer" | "isCompilation" | "podcastTitle" | "albumPersistentID" | "artistPersistentID" | "genrePersistentID"
    );
    m.ret_bool(r);
}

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

pub const CLASSES: &[crate::objc::ClassTemplate] = &[crate::objc::ClassTemplate {
    name: "UIScreenMode",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("size", mode_size), ("pixelAspectRatio", mode_aspect)],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIScreen",
        class_methods: &[],
        instance_methods: &[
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
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[
            ("beginBackgroundTaskWithExpirationHandler:", begin_background_task),
            ("endBackgroundTask:", end_background_task),
            ("backgroundTimeRemaining", background_time_remaining),
            ("enabledRemoteNotificationTypes", enabled_remote_types),
            ("setStatusBarOrientation:", set_status_bar_orientation),
            ("statusBarFrame", status_bar_frame),
            ("isNetworkActivityIndicatorVisible", network_indicator),
        ],
    },
    CategoryTemplate {
        class: "UIColor",
        class_methods: &[
            ("yellowColor", yellow),
            ("cyanColor", cyan),
            ("magentaColor", magenta),
            ("orangeColor", orange),
            ("purpleColor", purple),
            ("brownColor", brown),
            ("lightTextColor", light_text),
            ("darkTextColor", dark_text),
            ("groupTableViewBackgroundColor", group_table_background),
            ("viewFlipsideBackgroundColor", flipside_background),
            ("scrollViewTexturedBackgroundColor", scroll_view_textured_background),
            ("colorWithCGColor:", color_with_cgcolor),
            ("colorWithPatternImage:", color_with_pattern),
        ],
        instance_methods: &[("initWithPatternImage:", init_with_pattern), ("dealloc", color_dealloc)],
    },
    CategoryTemplate { class: "UIWindow", class_methods: &[], instance_methods: &[("windowLevel", window_level), ("setWindowLevel:", set_window_level)] },
    CategoryTemplate {
        class: "UIWebView",
        class_methods: &[],
        instance_methods: &[
            ("canGoBack", web_can_go),
            ("canGoForward", web_can_go),
            ("goBack", web_go),
            ("goForward", web_go),
            ("reload", web_reload),
            ("request", web_request),
            ("setDetectsPhoneNumbers:", web_set_detects),
            ("detectsPhoneNumbers", web_detects),
            ("dealloc", web_dealloc),
        ],
    },
    CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: &[("nibName", vc_nib_name), ("nibBundle", vc_nib_bundle)] },
    CategoryTemplate {
        class: "UITableViewCell",
        class_methods: &[],
        instance_methods: &[("setAccessoryAction:", cell_set_accessory_action), ("accessoryAction", cell_accessory_action)],
    },
    CategoryTemplate { class: "MPMusicPlayerController", class_methods: &[], instance_methods: &[("setCurrentPlaybackTime:", music_set_time)] },
    CategoryTemplate { class: "MPMediaItem", class_methods: &[("canFilterByProperty:", media_can_filter)], instance_methods: &[] },
];

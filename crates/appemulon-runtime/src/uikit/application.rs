use crate::objc;
use crate::objc::alloc_object;
use crate::objc::autorelease;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::ext;
use super::ext_get;
use crate::objc::free_object;
use crate::objc::responds_to;
use crate::objc::ClassTemplate;
use super::geometry::Rect;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct StatusBar {
    style: u32,
}

fn status_bar_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<StatusBar>(m, this).map(|s| s.style).unwrap_or(0);
    m.ret_u32(r);
}

fn set_status_bar_style(m: &mut Machine) {
    let (this, _sel, style): (Id, Sel, u32) = m.args();
    super::ext::<StatusBar>(m, this).style = style;
}

fn set_status_bar_style_animated(m: &mut Machine) {
    let (this, _sel, style, _animated): (Id, Sel, u32, bool) = m.args();
    super::ext::<StatusBar>(m, this).style = style;
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ShakeToEdit(Option<bool>);

fn supports_shake(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ShakeToEdit>(m, this).and_then(|s| s.0).unwrap_or(true);
    m.ret_bool(r);
}

fn set_supports_shake(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    super::ext::<ShakeToEdit>(m, this).0 = Some(v);
}

fn unregister_remote(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[("statusBarStyle", status_bar_style), ("setStatusBarStyle:", set_status_bar_style), ("setStatusBarStyle:animated:", set_status_bar_style_animated)],
    },
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[("applicationSupportsShakeToEdit", supports_shake), ("setApplicationSupportsShakeToEdit:", set_supports_shake), ("unregisterForRemoteNotifications", unregister_remote)],
    },
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[
            ("beginReceivingRemoteControlEvents", app_begin_remote_control),
            ("endReceivingRemoteControlEvents", app_end_remote_control),
            ("registerForRemoteNotifications", app_register_remote_notifications),
            ("registerUserNotificationSettings:", app_register_user_notification_settings),
            ("currentUserNotificationSettings", app_current_notification_settings),
            ("beginBackgroundTaskWithName:expirationHandler:", app_begin_background_task_named),
            ("ignoreSnapshotOnNextApplicationLaunch", app_ignore_snapshot),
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
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AppExtras {
    remote_control: bool,
    notification_settings: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NotificationSettings {
    types: u32,
    categories: Id,
}

fn app_begin_remote_control(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext::<AppExtras>(m, this).remote_control = true;
}

fn app_end_remote_control(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext::<AppExtras>(m, this).remote_control = false;
}

fn app_register_remote_notifications(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::app::fail_remote_registration(m, this);
}

fn app_register_user_notification_settings(m: &mut Machine) {
    let (this, _sel, settings): (Id, Sel, Id) = m.args();
    let settings = objc::retain(m, settings);
    let old = std::mem::replace(&mut ext::<AppExtras>(m, this).notification_settings, settings);
    objc::release(m, old);
    let delegate = m.fw.uikit.delegate;
    if delegate != NIL && responds_to(m, delegate, "application:didRegisterUserNotificationSettings:") {
        msg(m, delegate, "application:didRegisterUserNotificationSettings:", &[this, settings]);
    }
}

fn app_current_notification_settings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = ext_get::<AppExtras>(m, this).map(|e| e.notification_settings).unwrap_or(NIL);
    let r = if s != NIL {
        s
    } else {
        let cls = objc::class_named(m, "UIUserNotificationSettings");
        let o = alloc_object(m, cls);
        m.objc.set_host(o, NotificationSettings { types: 0, categories: NIL });
        autorelease(m, o)
    };
    m.ret_u32(r);
}

fn app_begin_background_task_named(m: &mut Machine) {
    let (this, _sel, _name, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let sel = objc::sel(m, "beginBackgroundTaskWithExpirationHandler:");
    let r = objc::msg_send(m, this, sel, &[handler]).0;
    m.ret_u32(r);
}

fn app_ignore_snapshot(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn settings_for_types(m: &mut Machine) {
    let (cls, _sel, types, categories): (Class, Sel, u32, Id) = m.args();
    let o = alloc_object(m, cls);
    let categories = if categories == NIL { NIL } else { msg(m, categories, "copy", &[]) };
    m.objc.set_host(o, NotificationSettings { types, categories });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn settings_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NotificationSettings>(this).map(|s| s.types).unwrap_or(0);
    m.ret_u32(r);
}

fn settings_categories(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NotificationSettings>(this).map(|s| s.categories).unwrap_or(NIL);
    m.ret_u32(r);
}

fn settings_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<NotificationSettings>(this).map(|s| s.categories) {
        objc::release(m, c);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIUserNotificationSettings",
        superclass: Some("NSObject"),
        class_methods: &[("settingsForTypes:categories:", settings_for_types)],
        instance_methods: &[("types", settings_types), ("categories", settings_categories), ("dealloc", settings_dealloc)],
    },
];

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

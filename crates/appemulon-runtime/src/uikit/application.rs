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

fn background_refresh_status(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(2);
}

fn protected_data_available(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn preferred_content_size_category(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::string::get_or_constant(m, "UICTContentSizeCategoryL");
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[("backgroundRefreshStatus", background_refresh_status), ("preferredContentSizeCategory", preferred_content_size_category), ("isProtectedDataAvailable", protected_data_available)],
    },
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
            ("isRegisteredForRemoteNotifications", registered_for_remote),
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

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct NotificationAction {
    identifier: Id,
    title: Id,
    activation: u32,
    authentication: bool,
    destructive: bool,
    behavior: u32,
    parameters: Id,
}

fn action_data(m: &mut Machine, this: Id) -> &mut NotificationAction {
    if m.objc.host::<NotificationAction>(this).is_none() {
        m.objc.set_host(this, NotificationAction::default());
    }
    m.objc.host_mut::<NotificationAction>(this).expect("notification action")
}

fn copied(m: &mut Machine, v: Id) -> Id {
    if v == NIL {
        NIL
    } else {
        msg(m, v, "copy", &[])
    }
}

macro_rules! action_object {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = action_data(m, this).$field;
            m.ret_u32(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = copied(m, v);
            let old = std::mem::replace(&mut action_data(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

action_object!(action_identifier, action_set_identifier, identifier);
action_object!(action_title, action_set_title, title);

fn action_parameters(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = action_data(m, this).parameters;
    let r = if r == NIL {
        let d = crate::foundation::dictionary::new_dict(m, &[]);
        autorelease(m, d)
    } else {
        r
    };
    m.ret_u32(r);
}

fn action_set_parameters(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied(m, v);
    let old = std::mem::replace(&mut action_data(m, this).parameters, v);
    objc::release(m, old);
}

macro_rules! action_word {
    ($get:ident, $set:ident, $field:ident, $ty:ty, $ret:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = action_data(m, this).$field;
            m.$ret(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, $ty) = m.args();
            action_data(m, this).$field = v;
        }
    };
}

action_word!(action_activation, action_set_activation, activation, u32, ret_u32);
action_word!(action_behavior, action_set_behavior, behavior, u32, ret_u32);
action_word!(action_authentication, action_set_authentication, authentication, bool, ret_bool);
action_word!(action_destructive, action_set_destructive, destructive, bool, ret_bool);

fn action_copy_as(m: &mut Machine, this: Id, class: &str) -> Id {
    let d = action_data(m, this).clone();
    for o in [d.identifier, d.title, d.parameters] {
        objc::retain(m, o);
    }
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, d);
    o
}

fn action_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let r = action_copy_as(m, this, "UIUserNotificationAction");
    m.ret_u32(r);
}

fn action_mutable_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let r = action_copy_as(m, this, "UIMutableUserNotificationAction");
    m.ret_u32(r);
}

fn action_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<NotificationAction>(this).cloned() {
        crate::foundation::util::release_all(m, &[d.identifier, d.title, d.parameters]);
    }
    free_object(m, this);
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct NotificationCategory {
    identifier: Id,
    default_actions: Id,
    minimal_actions: Id,
}

fn category_data(m: &mut Machine, this: Id) -> &mut NotificationCategory {
    if m.objc.host::<NotificationCategory>(this).is_none() {
        m.objc.set_host(this, NotificationCategory::default());
    }
    m.objc.host_mut::<NotificationCategory>(this).expect("notification category")
}

fn category_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = category_data(m, this).identifier;
    m.ret_u32(r);
}

fn category_set_identifier(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = copied(m, v);
    let old = std::mem::replace(&mut category_data(m, this).identifier, v);
    objc::release(m, old);
}

fn category_actions(m: &mut Machine) {
    let (this, _sel, context): (Id, Sel, u32) = m.args();
    let d = category_data(m, this);
    let r = match context {
        0 => d.default_actions,
        1 => d.minimal_actions,
        _ => NIL,
    };
    m.ret_u32(r);
}

fn category_set_actions(m: &mut Machine) {
    let (this, _sel, actions, context): (Id, Sel, Id, u32) = m.args();
    if context > 1 {
        return;
    }
    let v = copied(m, actions);
    let d = category_data(m, this);
    let slot = if context == 0 { &mut d.default_actions } else { &mut d.minimal_actions };
    let old = std::mem::replace(slot, v);
    objc::release(m, old);
}

fn category_copy_as(m: &mut Machine, this: Id, class: &str) -> Id {
    let d = category_data(m, this).clone();
    for o in [d.identifier, d.default_actions, d.minimal_actions] {
        objc::retain(m, o);
    }
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, d);
    o
}

fn category_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let r = category_copy_as(m, this, "UIUserNotificationCategory");
    m.ret_u32(r);
}

fn category_mutable_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let r = category_copy_as(m, this, "UIMutableUserNotificationCategory");
    m.ret_u32(r);
}

fn category_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<NotificationCategory>(this).cloned() {
        crate::foundation::util::release_all(m, &[d.identifier, d.default_actions, d.minimal_actions]);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIUserNotificationAction",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("identifier", action_identifier),
            ("title", action_title),
            ("activationMode", action_activation),
            ("isAuthenticationRequired", action_authentication),
            ("authenticationRequired", action_authentication),
            ("isDestructive", action_destructive),
            ("destructive", action_destructive),
            ("behavior", action_behavior),
            ("parameters", action_parameters),
            ("copyWithZone:", action_copy),
            ("mutableCopyWithZone:", action_mutable_copy),
            ("dealloc", action_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIMutableUserNotificationAction",
        superclass: Some("UIUserNotificationAction"),
        class_methods: &[],
        instance_methods: &[
            ("setIdentifier:", action_set_identifier),
            ("setTitle:", action_set_title),
            ("setActivationMode:", action_set_activation),
            ("setAuthenticationRequired:", action_set_authentication),
            ("setDestructive:", action_set_destructive),
            ("setBehavior:", action_set_behavior),
            ("setParameters:", action_set_parameters),
        ],
    },
    ClassTemplate {
        name: "UIUserNotificationCategory",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("identifier", category_identifier),
            ("actionsForContext:", category_actions),
            ("copyWithZone:", category_copy),
            ("mutableCopyWithZone:", category_mutable_copy),
            ("dealloc", category_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIMutableUserNotificationCategory",
        superclass: Some("UIUserNotificationCategory"),
        class_methods: &[],
        instance_methods: &[("setIdentifier:", category_set_identifier), ("setActions:forContext:", category_set_actions)],
    },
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

fn registered_for_remote(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn set_status_bar_orientation(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, i32) = m.args();
    super::orientation::set_interface(m, o);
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

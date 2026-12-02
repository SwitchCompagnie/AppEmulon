use crate::foundation::date;
use crate::foundation::string::to_rust;
use crate::objc::{self, free_object, msg, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct LocalNotificationData {
    pub fire_date: Id,
    pub time_zone: Id,
    pub alert_body: Id,
    pub alert_action: Id,
    pub sound_name: Id,
    pub user_info: Id,
    pub badge: i32,
    pub repeat: u32,
    pub has_action: bool,
    #[serde(default)]
    pub repeat_calendar: Id,
    #[serde(default)]
    pub launch_image: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Scheduled {
    pub notification: Id,
    pub fire_at: f64,
}

fn data(m: &mut Machine, this: Id) -> &mut LocalNotificationData {
    if m.objc.host::<LocalNotificationData>(this).is_none() {
        m.objc.set_host(this, LocalNotificationData { has_action: true, ..Default::default() });
    }
    m.objc.host_mut::<LocalNotificationData>(this).expect("notification")
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this);
    m.ret_u32(this);
}

macro_rules! object_property {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = data(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if $copy { objc::msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut data(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

object_property!(fire_date, set_fire_date, fire_date, true);
object_property!(time_zone, set_time_zone, time_zone, false);
object_property!(alert_body, set_alert_body, alert_body, true);
object_property!(alert_action, set_alert_action, alert_action, true);
object_property!(sound_name, set_sound_name, sound_name, true);
object_property!(user_info, set_user_info, user_info, true);
object_property!(repeat_calendar, set_repeat_calendar, repeat_calendar, true);
object_property!(alert_launch_image, set_alert_launch_image, launch_image, true);

fn badge(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).badge;
    m.ret_i32(r);
}

fn set_badge(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    data(m, this).badge = v;
}

fn repeat_interval(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).repeat;
    m.ret_u32(r);
}

fn set_repeat_interval(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).repeat = v;
}

fn has_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).has_action;
    m.ret_bool(r);
}

fn set_has_action(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).has_action = v;
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let cls = objc::isa(m, this);
    let o = objc::alloc_object(m, cls);
    let src = data(m, this);
    let calendar = src.repeat_calendar;
    let launch = src.launch_image;
    let (fd, tz, body, action, sound, info, badge, repeat, has) = (
        src.fire_date,
        src.time_zone,
        src.alert_body,
        src.alert_action,
        src.sound_name,
        src.user_info,
        src.badge,
        src.repeat,
        src.has_action,
    );
    for obj in [fd, tz, body, action, sound, info, calendar, launch] {
        objc::retain(m, obj);
    }
    m.objc.set_host(
        o,
        LocalNotificationData {
            fire_date: fd,
            time_zone: tz,
            alert_body: body,
            alert_action: action,
            sound_name: sound,
            user_info: info,
            badge,
            repeat,
            has_action: has,
            repeat_calendar: calendar,
            launch_image: launch,
        },
    );
    m.ret_u32(o);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<LocalNotificationData>(this) {
        let all = [d.fire_date, d.time_zone, d.alert_body, d.alert_action, d.sound_name, d.user_info, d.repeat_calendar, d.launch_image];
        for o in all {
            objc::release(m, o);
        }
    }
    free_object(m, this);
}

fn fire_time(m: &mut Machine, n: Id) -> f64 {
    let fd = data(m, n).fire_date;
    if fd == NIL {
        return m.now_seconds();
    }
    let abs = date::interval_of(m, fd);
    m.now_seconds() + (abs - date::now_reference())
}

fn schedule(m: &mut Machine, n: Id, fire_at: f64) {
    let copy = msg(m, n, "copy", &[]);
    m.fw.uikit.local_notifications.push(Scheduled { notification: copy, fire_at });
}

pub fn app_schedule(m: &mut Machine) {
    let (_app, _sel, n): (Id, Sel, Id) = m.args();
    if n == NIL {
        return;
    }
    let at = fire_time(m, n);
    schedule(m, n, at);
}

pub fn app_present_now(m: &mut Machine) {
    let (_app, _sel, n): (Id, Sel, Id) = m.args();
    if n == NIL {
        return;
    }
    let at = m.now_seconds();
    schedule(m, n, at);
}

fn remove_where(m: &mut Machine, pred: impl Fn(&mut Machine, Id) -> bool) {
    let list = std::mem::take(&mut m.fw.uikit.local_notifications);
    let mut keep = Vec::new();
    for s in list {
        if pred(m, s.notification) {
            objc::release(m, s.notification);
        } else {
            keep.push(s);
        }
    }
    m.fw.uikit.local_notifications = keep;
}

pub fn app_cancel(m: &mut Machine) {
    let (_app, _sel, n): (Id, Sel, Id) = m.args();
    let target = data(m, n);
    let (body, fire) = (target.alert_body, target.fire_date);
    remove_where(m, |m, x| {
        if x == n {
            return true;
        }
        let d = data(m, x);
        let (b, f) = (d.alert_body, d.fire_date);
        crate::foundation::util::obj_equal(m, b, body) && crate::foundation::util::obj_equal(m, f, fire)
    });
}

pub fn app_cancel_all(m: &mut Machine) {
    let (_app, _sel): (Id, Sel) = m.args();
    remove_where(m, |_, _| true);
}

pub fn app_scheduled(m: &mut Machine) {
    let (_app, _sel): (Id, Sel) = m.args();
    let now = m.now_seconds();
    let items: Vec<Id> = m
        .fw
        .uikit
        .local_notifications
        .iter()
        .filter(|s| s.fire_at > now)
        .map(|s| s.notification)
        .collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

pub fn app_set_scheduled(m: &mut Machine) {
    let (_app, _sel, arr): (Id, Sel, Id) = m.args();
    remove_where(m, |_, _| true);
    for n in crate::foundation::array::items_of(m, arr) {
        let at = fire_time(m, n);
        schedule(m, n, at);
    }
}

fn repeat_seconds(unit: u32) -> Option<f64> {
    match unit {
        4 => Some(365.25 * 86400.0),
        8 => Some(30.44 * 86400.0),
        16 | 512 => Some(86400.0),
        32 => Some(3600.0),
        64 => Some(60.0),
        256 | 8192 => Some(7.0 * 86400.0),
        _ => None,
    }
}

pub fn deliver_due(m: &mut Machine) {
    let now = m.now_seconds();
    let mut due = Vec::new();
    let mut i = 0;
    while i < m.fw.uikit.local_notifications.len() {
        if m.fw.uikit.local_notifications[i].fire_at <= now {
            due.push(m.fw.uikit.local_notifications.remove(i));
        } else {
            i += 1;
        }
    }
    for s in due {
        deliver(m, s.notification);
        let repeat = data(m, s.notification).repeat;
        match repeat_seconds(repeat) {
            Some(step) => {
                let mut next = s.fire_at + step;
                while next <= now {
                    next += step;
                }
                m.fw.uikit.local_notifications.push(Scheduled { notification: s.notification, fire_at: next });
            }
            None => objc::release(m, s.notification),
        }
    }
}

fn deliver(m: &mut Machine, n: Id) {
    let foreground = m.fw.uikit.host.as_ref().is_some_and(|h| h.is_focused());
    let app = m.fw.uikit.application;
    let delegate = m.fw.uikit.delegate;
    if foreground {
        if responds_to(m, delegate, "application:didReceiveLocalNotification:") {
            msg(m, delegate, "application:didReceiveLocalNotification:", &[app, n]);
        }
        return;
    }
    let d = data(m, n);
    let (body, badge) = (d.alert_body, d.badge);
    if badge != 0 {
        super::app::set_badge(m, badge);
    }
    if body == NIL {
        return;
    }
    let text = to_rust(m, body);
    let title = super::app::display_name(m);
    let icon = m.fw.uikit.icon_path.clone();
    appemulon_host::system_notification(&title, &title, &text, icon.as_deref());
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UILocalNotification",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("init", init),
        ("fireDate", fire_date),
        ("setFireDate:", set_fire_date),
        ("timeZone", time_zone),
        ("setTimeZone:", set_time_zone),
        ("alertBody", alert_body),
        ("setAlertBody:", set_alert_body),
        ("alertAction", alert_action),
        ("setAlertAction:", set_alert_action),
        ("soundName", sound_name),
        ("setSoundName:", set_sound_name),
        ("userInfo", user_info),
        ("setUserInfo:", set_user_info),
        ("applicationIconBadgeNumber", badge),
        ("setApplicationIconBadgeNumber:", set_badge),
        ("repeatInterval", repeat_interval),
        ("setRepeatInterval:", set_repeat_interval),
        ("repeatCalendar", repeat_calendar),
        ("setRepeatCalendar:", set_repeat_calendar),
        ("alertLaunchImage", alert_launch_image),
        ("setAlertLaunchImage:", set_alert_launch_image),
        ("hasAction", has_action),
        ("setHasAction:", set_has_action),
        ("copyWithZone:", copy_with_zone),
        ("dealloc", dealloc),
    ],
}];

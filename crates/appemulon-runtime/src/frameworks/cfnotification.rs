use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn notification_center_local(m: &mut Machine) {
    let cls = objc::class_named(m, "NSNotificationCenter");
    let r = msg(m, cls, "defaultCenter", &[]);
    m.ret_u32(r);
}

fn notification_center_add_observer(m: &mut Machine) {
    let (_center, observer, callback, name, object, _behavior): (Id, Id, GuestPtr, Id, Id, i32) = m.args();
    crate::foundation::notification::add_c_observer(m, observer, callback, name, object);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFNotificationCenterGetLocalCenter", notification_center_local),
    ("_CFNotificationCenterAddObserver", notification_center_add_observer),
    ("_CFNotificationCenterPostNotification", notification_center_post),
    ("_CFNotificationCenterRemoveEveryObserver", notification_remove_every),
];

fn notification_center_post(m: &mut Machine) {
    let (center, name, object, info, _deliver): (Id, Id, Id, Id, bool) = m.args();
    let note = crate::foundation::notification::new_notification(m, name, object, info);
    msg(m, center, "postNotification:", &[note]);
}

fn notification_remove_every(m: &mut Machine) {
    let (_center, observer): (Id, Id) = m.args();
    crate::foundation::notification::remove_c_observers(m, observer);
}

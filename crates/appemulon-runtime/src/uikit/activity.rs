use super::{ext, ext_get, ext_take};
use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::frameworks::DataFn;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const COPY: &str = "com.apple.UIKit.activity.CopyToPasteboard";
const ACTIVITY_CATEGORY_ACTION: i32 = 0;

const TYPES: &[(&str, &str)] = &[
    ("_UIActivityTypePostToFacebook", "com.apple.UIKit.activity.PostToFacebook"),
    ("_UIActivityTypePostToTwitter", "com.apple.UIKit.activity.PostToTwitter"),
    ("_UIActivityTypePostToWeibo", "com.apple.UIKit.activity.PostToWeibo"),
    ("_UIActivityTypeMessage", "com.apple.UIKit.activity.Message"),
    ("_UIActivityTypeMail", "com.apple.UIKit.activity.Mail"),
    ("_UIActivityTypePrint", "com.apple.UIKit.activity.Print"),
    ("_UIActivityTypeCopyToPasteboard", COPY),
    ("_UIActivityTypeAssignToContact", "com.apple.UIKit.activity.AssignToContact"),
    ("_UIActivityTypeSaveToCameraRoll", "com.apple.UIKit.activity.SaveToCameraRoll"),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ActivityData {
    items: Id,
    excluded: Id,
    handler: GuestPtr,
    copy_index: Option<i32>,
    #[serde(default)]
    items_handler: GuestPtr,
    #[serde(default)]
    activities: Id,
    #[serde(default)]
    custom_buttons: Vec<(i32, Id)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ActivityRun {
    controller: Id,
    presenter: Id,
    shown: Id,
}

fn vc_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn init_with_items(m: &mut Machine) {
    let (this, _sel, items, activities): (Id, Sel, Id, Id) = m.args();
    let r = vc_super(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        let items = if items == NIL { NIL } else { msg(m, items, "copy", &[]) };
        let activities = if activities == NIL { NIL } else { msg(m, activities, "copy", &[]) };
        let d = ext::<ActivityData>(m, r);
        d.items = items;
        d.activities = activities;
    }
    m.ret_u32(r);
}

fn excluded(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ActivityData>(m, this).excluded;
    m.ret_u32(r);
}

fn set_excluded(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    let list = if list == NIL { NIL } else { msg(m, list, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<ActivityData>(m, this).excluded, list);
    objc::release(m, old);
}

fn handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ActivityData>(m, this).handler;
    m.ret_u32(r);
}

fn set_handler(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let b = if b == 0 { 0 } else { copy_block(m, b) };
    let old = std::mem::replace(&mut ext::<ActivityData>(m, this).handler, b);
    if old != 0 {
        release_block(m, old);
    }
}

fn load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = super::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, v, "setBackgroundColor:", &[clear]);
    msg(m, this, "setView:", &[v]);
    objc::release(m, v);
}

fn is_excluded(m: &mut Machine, this: Id, kind: &str) -> bool {
    let list = ext_get::<ActivityData>(m, this).map(|d| d.excluded).unwrap_or(NIL);
    if list == NIL {
        return false;
    }
    let s = get_or_constant(m, kind);
    msg(m, list, "containsObject:", &[s]) != 0
}

fn copyable_text(m: &mut Machine, this: Id) -> Option<String> {
    let items = ext_get::<ActivityData>(m, this).map(|d| d.items).unwrap_or(NIL);
    if items == NIL {
        return None;
    }
    let n = msg(m, items, "count", &[]);
    let mut url = None;
    for i in 0..n {
        let item = msg(m, items, "objectAtIndex:", &[i]);
        if objc::is_kind_of(m, item, "NSString") {
            return Some(to_rust(m, item));
        }
        if url.is_none() && objc::is_kind_of(m, item, "NSURL") {
            let s = msg(m, item, "absoluteString", &[]);
            url = Some(to_rust(m, s));
        }
    }
    url
}

fn did_appear(m: &mut Machine) {
    let (this, _sel, _animated): (Id, Sel, bool) = m.args();
    let sheet = msg_class(m, "UIActionSheet", "alloc", &[]);
    let sheet = msg(m, sheet, "initWithTitle:delegate:cancelButtonTitle:destructiveButtonTitle:otherButtonTitles:", &[NIL, this, NIL, NIL, NIL]);
    let mut copy_index = None;
    if !is_excluded(m, this, COPY) && copyable_text(m, this).is_some() {
        let t = new_autoreleased(m, "Copy");
        copy_index = Some(msg(m, sheet, "addButtonWithTitle:", &[t]) as i32);
    }
    let mut custom_buttons = Vec::new();
    let (items, activities) = ext_get::<ActivityData>(m, this).map(|d| (d.items, d.activities)).unwrap_or((NIL, NIL));
    let n = if activities == NIL { 0 } else { msg(m, activities, "count", &[]) };
    for i in 0..n {
        let a = msg(m, activities, "objectAtIndex:", &[i]);
        let kind = msg(m, a, "activityType", &[]);
        let kind = if kind == NIL { None } else { Some(to_rust(m, kind)) };
        if kind.is_some_and(|k| is_excluded(m, this, &k)) {
            continue;
        }
        if msg(m, a, "canPerformWithActivityItems:", &[items]) & 0xff == 0 {
            continue;
        }
        let title = msg(m, a, "activityTitle", &[]);
        let title = if title == NIL { new_autoreleased(m, "") } else { title };
        let index = msg(m, sheet, "addButtonWithTitle:", &[title]) as i32;
        custom_buttons.push((index, a));
    }
    let cancel = new_autoreleased(m, "Cancel");
    let ci = msg(m, sheet, "addButtonWithTitle:", &[cancel]);
    msg(m, sheet, "setCancelButtonIndex:", &[ci]);
    let d = ext::<ActivityData>(m, this);
    d.copy_index = copy_index;
    d.custom_buttons = custom_buttons;
    let v = msg(m, this, "view", &[]);
    msg(m, sheet, "showInView:", &[v]);
    objc::release(m, sheet);
}

fn items_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ActivityData>(m, this).items_handler;
    m.ret_u32(r);
}

fn set_items_handler(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    let b = if b == 0 { 0 } else { copy_block(m, b) };
    let old = std::mem::replace(&mut ext::<ActivityData>(m, this).items_handler, b);
    if old != 0 {
        release_block(m, old);
    }
}

fn complete(m: &mut Machine, this: Id, kind: Id, completed: bool) {
    let h = ext_get::<ActivityData>(m, this).map(|d| d.handler).unwrap_or(0);
    if h != 0 {
        let invoke = m.mem().read_u32(h + 12);
        m.call_guest(invoke, &[h, kind, completed as u32]);
    }
    let ih = ext_get::<ActivityData>(m, this).map(|d| d.items_handler).unwrap_or(0);
    if ih != 0 {
        let invoke = m.mem().read_u32(ih + 12);
        m.call_guest(invoke, &[ih, kind, completed as u32, NIL, NIL]);
    }
}

fn run_custom(m: &mut Machine, this: Id, activity: Id) {
    let items = ext_get::<ActivityData>(m, this).map(|d| d.items).unwrap_or(NIL);
    msg(m, activity, "prepareWithActivityItems:", &[items]);
    let shown = msg(m, activity, "activityViewController", &[]);
    let mut presenter = msg(m, this, "presentingViewController", &[]);
    if presenter == NIL {
        let win = m.fw.uikit.key_window;
        presenter = if win == NIL { NIL } else { msg(m, win, "rootViewController", &[]) };
    }
    let run = ActivityRun { controller: objc::retain(m, this), presenter: objc::retain(m, presenter), shown: objc::retain(m, shown) };
    let old = std::mem::replace(ext::<ActivityRun>(m, activity), run);
    crate::foundation::util::release_all(m, &[old.controller, old.presenter, old.shown]);
    msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    if shown != NIL && presenter != NIL {
        msg(m, presenter, "presentModalViewController:animated:", &[shown, 1]);
    } else {
        msg(m, activity, "performActivity", &[]);
    }
}

fn clicked(m: &mut Machine) {
    let (this, _sel, _sheet, index): (Id, Sel, Id, i32) = m.args();
    let custom = ext_get::<ActivityData>(m, this).and_then(|d| d.custom_buttons.iter().find(|(i, _)| *i == index).map(|(_, a)| *a));
    if let Some(activity) = custom {
        objc::retain(m, this);
        run_custom(m, this, activity);
        objc::release(m, this);
        return;
    }
    let copy = ext_get::<ActivityData>(m, this).and_then(|d| d.copy_index) == Some(index);
    let kind = if copy {
        let text = copyable_text(m, this).unwrap_or_default();
        let board = msg_class(m, "UIPasteboard", "generalPasteboard", &[]);
        let s = new_autoreleased(m, &text);
        msg(m, board, "setString:", &[s]);
        get_or_constant(m, COPY)
    } else {
        NIL
    };
    objc::retain(m, this);
    msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    complete(m, this, kind, copy);
    objc::release(m, this);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ActivityData>(m, this) {
        crate::foundation::util::release_all(m, &[d.items, d.excluded, d.activities]);
        if d.handler != 0 {
            release_block(m, d.handler);
        }
        if d.items_handler != 0 {
            release_block(m, d.items_handler);
        }
    }
    vc_super(m, this, "dealloc", &[]);
}

fn type_cell(m: &mut Machine, sym: &str) -> GuestPtr {
    let Some((_, value)) = TYPES.iter().find(|(s, _)| *s == sym) else {
        m.crash(&format!("unknown activity type symbol {sym}"));
    };
    let o = get_or_constant(m, value);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! activity_type {
    ($name:ident, $sym:expr) => {
        fn $name(m: &mut Machine) -> GuestPtr {
            type_cell(m, $sym)
        }
    };
}

activity_type!(t_facebook, "_UIActivityTypePostToFacebook");
activity_type!(t_twitter, "_UIActivityTypePostToTwitter");
activity_type!(t_weibo, "_UIActivityTypePostToWeibo");
activity_type!(t_message, "_UIActivityTypeMessage");
activity_type!(t_mail, "_UIActivityTypeMail");
activity_type!(t_print, "_UIActivityTypePrint");
activity_type!(t_copy, "_UIActivityTypeCopyToPasteboard");
activity_type!(t_contact, "_UIActivityTypeAssignToContact");
activity_type!(t_camera_roll, "_UIActivityTypeSaveToCameraRoll");

pub const DATA: &[(&str, DataFn)] = &[
    ("_UIActivityTypePostToFacebook", t_facebook),
    ("_UIActivityTypePostToTwitter", t_twitter),
    ("_UIActivityTypePostToWeibo", t_weibo),
    ("_UIActivityTypeMessage", t_message),
    ("_UIActivityTypeMail", t_mail),
    ("_UIActivityTypePrint", t_print),
    ("_UIActivityTypeCopyToPasteboard", t_copy),
    ("_UIActivityTypeAssignToContact", t_contact),
    ("_UIActivityTypeSaveToCameraRoll", t_camera_roll),
];

fn activity_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn activity_category(m: &mut Machine) {
    let (_cls, _sel): (crate::objc::Class, Sel) = m.args();
    m.ret_i32(ACTIVITY_CATEGORY_ACTION);
}

fn activity_can_perform(m: &mut Machine) {
    let (_this, _sel, _items): (Id, Sel, Id) = m.args();
    m.ret_bool(false);
}

fn activity_prepare(m: &mut Machine) {
    let (_this, _sel, _items): (Id, Sel, Id) = m.args();
}

fn activity_perform(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn activity_did_finish(m: &mut Machine) {
    let (this, _sel, completed): (Id, Sel, bool) = m.args();
    let Some(run) = ext_take::<ActivityRun>(m, this) else { return };
    objc::retain(m, this);
    if run.shown != NIL && run.presenter != NIL {
        msg(m, run.presenter, "dismissModalViewControllerAnimated:", &[1]);
    }
    let kind = msg(m, this, "activityType", &[]);
    complete(m, run.controller, kind, completed);
    crate::foundation::util::release_all(m, &[run.controller, run.presenter, run.shown]);
    objc::release(m, this);
}

fn activity_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(run) = ext_take::<ActivityRun>(m, this) {
        crate::foundation::util::release_all(m, &[run.controller, run.presenter, run.shown]);
    }
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    objc::call_imp(m, imp, &[this, sel]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIActivity",
        superclass: Some("NSObject"),
        class_methods: &[("activityCategory", activity_category)],
        instance_methods: &[
            ("activityType", activity_nil),
            ("activityTitle", activity_nil),
            ("activityImage", activity_nil),
            ("activityViewController", activity_nil),
            ("canPerformWithActivityItems:", activity_can_perform),
            ("prepareWithActivityItems:", activity_prepare),
            ("performActivity", activity_perform),
            ("activityDidFinish:", activity_did_finish),
            ("dealloc", activity_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIActivityViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("initWithActivityItems:applicationActivities:", init_with_items),
            ("excludedActivityTypes", excluded),
            ("setExcludedActivityTypes:", set_excluded),
            ("completionHandler", handler),
            ("setCompletionHandler:", set_handler),
            ("completionWithItemsHandler", items_handler),
            ("setCompletionWithItemsHandler:", set_items_handler),
            ("loadView", load_view),
            ("viewDidAppear:", did_appear),
            ("actionSheet:clickedButtonAtIndex:", clicked),
            ("dealloc", dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::{ActivityData, ActivityRun};
    use crate::objc::{Id, NIL};
    use crate::testbench::Bench;
    use crate::uikit::{ext_get, ext_get_mut};

    fn custom_activity(b: &mut Bench, title: Id) -> Id {
        let base = b.cstr("UIActivity");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchActivity");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let n = b.cstr("_performed");
        let ty = b.cstr("@");
        b.call_u32("_class_addIvar", &[cls, n, 4, 2, ty]);
        let methods: [(&str, Vec<u16>, &str); 3] = [
            ("activityTitle", vec![0x4800, 0x4770, title as u16, (title >> 16) as u16], "@8@0:4"),
            ("canPerformWithActivityItems:", vec![0x2001, 0x4770], "c12@0:4@8"),
            ("performActivity", vec![0x6040, 0x4770], "v8@0:4"),
        ];
        for (sel, code, types) in methods {
            let imp = crate::libc::thumb_code(&mut b.m, &code);
            let s = crate::objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        b.class_msg("BenchActivity", "new", &[])
    }

    #[test]
    fn base_activity_offers_nothing() {
        let mut b = Bench::new();
        let a = b.class_msg("UIActivity", "new", &[]);
        assert_eq!(b.msg(a, "activityType", &[]), NIL);
        assert_eq!(b.msg(a, "activityTitle", &[]), NIL);
        assert_eq!(b.msg(a, "activityViewController", &[]), NIL);
        assert_eq!(b.msg(a, "canPerformWithActivityItems:", &[NIL]) & 0xff, 0);
        assert_eq!(b.class_msg("UIActivity", "activityCategory", &[]), 0);
        b.msg(a, "activityDidFinish:", &[1]);
    }

    #[test]
    fn application_activities_are_offered_and_performed() {
        let mut b = Bench::new();
        let title = b.string("Share Score");
        let a = custom_activity(&mut b, title);
        let text = b.string("I scored 100");
        let items = b.class_msg("NSArray", "arrayWithObject:", &[text]);
        let acts = b.class_msg("NSArray", "arrayWithObject:", &[a]);
        let vc = b.class_msg("UIActivityViewController", "alloc", &[]);
        let vc = b.msg(vc, "initWithActivityItems:applicationActivities:", &[items, acts]);
        b.msg(vc, "viewDidAppear:", &[0]);
        let buttons = b.m.fw.uikit.overlay.queue.last().map(|p| p.buttons.clone());
        assert_eq!(buttons, Some(vec!["Copy".to_string(), "Share Score".to_string(), "Cancel".to_string()]));
        let index = ext_get::<ActivityData>(&b.m, vc).map(|d| d.custom_buttons.clone()).expect("activity data");
        assert_eq!(index, vec![(1, a)]);
        b.msg(vc, "actionSheet:clickedButtonAtIndex:", &[NIL, 1]);
        assert_eq!(b.read_u32(a + 4), a);
        assert_eq!(ext_get::<ActivityRun>(&b.m, a).map(|r| r.controller), Some(vc));
        b.msg(a, "activityDidFinish:", &[1]);
        assert!(ext_get_mut::<ActivityRun>(&mut b.m, a).is_none());
    }
}

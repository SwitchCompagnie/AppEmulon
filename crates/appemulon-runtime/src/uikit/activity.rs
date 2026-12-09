use super::{ext, ext_get, ext_take};
use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::frameworks::DataFn;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const COPY: &str = "com.apple.UIKit.activity.CopyToPasteboard";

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
    if activities != NIL && msg(m, activities, "count", &[]) > 0 {
        m.crash("UIActivityViewController with custom application activities is not supported");
    }
    let r = vc_super(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        let items = if items == NIL { NIL } else { msg(m, items, "copy", &[]) };
        ext::<ActivityData>(m, r).items = items;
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
    let cancel = new_autoreleased(m, "Cancel");
    let ci = msg(m, sheet, "addButtonWithTitle:", &[cancel]);
    msg(m, sheet, "setCancelButtonIndex:", &[ci]);
    ext::<ActivityData>(m, this).copy_index = copy_index;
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

fn clicked(m: &mut Machine) {
    let (this, _sel, _sheet, index): (Id, Sel, Id, i32) = m.args();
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
    let h = ext_get::<ActivityData>(m, this).map(|d| d.handler).unwrap_or(0);
    if h != 0 {
        let invoke = m.mem().read_u32(h + 12);
        m.call_guest(invoke, &[h, kind, copy as u32]);
    }
    let ih = ext_get::<ActivityData>(m, this).map(|d| d.items_handler).unwrap_or(0);
    if ih != 0 {
        let invoke = m.mem().read_u32(ih + 12);
        m.call_guest(invoke, &[ih, kind, copy as u32, NIL, NIL]);
    }
    objc::release(m, this);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ActivityData>(m, this) {
        objc::release(m, d.items);
        objc::release(m, d.excluded);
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

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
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
}];

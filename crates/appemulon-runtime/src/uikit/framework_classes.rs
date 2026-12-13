use crate::objc::alloc_object;
use crate::objc::CategoryTemplate;
use crate::objc::Class;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use super::device::stable_uuid;

fn identifier_manager_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.identifier_manager == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.uikit.identifier_manager = o;
    }
    let r = m.fw.uikit.identifier_manager;
    m.ret_u32(r);
}

fn advertising_identifier(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = stable_uuid(m, b"advertising identifier");
    m.ret_u32(r);
}

fn advertising_tracking_enabled(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

const PREVIEWABLE: &[&str] = &[
    "pdf", "rtf", "rtfd", "txt", "text", "csv", "html", "htm", "xml", "json", "png", "jpg", "jpeg", "gif", "tif", "tiff", "bmp", "ico", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "pages", "numbers", "key",
];

fn ql_can_preview(m: &mut Machine) {
    let (_cls, _sel, item): (Class, Sel, Id) = m.args();
    let url = ql_item_url(m, item);
    let r = url != NIL && crate::objc::msg(m, url, "isFileURL", &[]) & 0xff != 0 && {
        let ext = crate::objc::msg(m, url, "pathExtension", &[]);
        let ext = if ext == NIL { String::new() } else { crate::foundation::string::to_rust(m, ext).to_ascii_lowercase() };
        PREVIEWABLE.contains(&ext.as_str())
    };
    m.ret_bool(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Preview {
    data_source: Id,
    delegate: Id,
    index: i32,
}

fn ql_data_source(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Preview>(m, this).map(|p| p.data_source).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ql_set_data_source(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    super::ext::<Preview>(m, this).data_source = v;
}

fn ql_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Preview>(m, this).map(|p| p.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ql_set_delegate(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    super::ext::<Preview>(m, this).delegate = v;
}

fn ql_item_count(m: &mut Machine, this: Id) -> i32 {
    let ds = super::ext_get::<Preview>(m, this).map(|p| p.data_source).unwrap_or(NIL);
    if ds != NIL && crate::objc::responds_to(m, ds, "numberOfPreviewItemsInPreviewController:") {
        crate::objc::msg(m, ds, "numberOfPreviewItemsInPreviewController:", &[this]) as i32
    } else {
        0
    }
}

fn ql_index(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Preview>(m, this).map(|p| p.index).unwrap_or(0);
    m.ret_i32(r);
}

fn ql_set_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    super::ext::<Preview>(m, this).index = i;
}

fn ql_current_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (ds, index) = super::ext_get::<Preview>(m, this).map(|p| (p.data_source, p.index)).unwrap_or((NIL, 0));
    let r = if (0..ql_item_count(m, this)).contains(&index) && crate::objc::responds_to(m, ds, "previewController:previewItemAtIndex:") {
        crate::objc::msg(m, ds, "previewController:previewItemAtIndex:", &[this, index as u32])
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn ql_reload(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let count = ql_item_count(m, this);
    let p = super::ext::<Preview>(m, this);
    p.index = p.index.min(count - 1).max(0);
}

const QL_IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "gif", "tif", "tiff", "bmp", "ico"];
const QL_TEXT_TYPES: &[&str] = &["txt", "text", "csv", "json", "xml"];
const FLEXIBLE_SIZE: u32 = 2 | 16;

fn ql_item_url(m: &mut Machine, item: Id) -> Id {
    if item == NIL {
        NIL
    } else if crate::objc::is_kind_of(m, item, "NSURL") {
        item
    } else if crate::objc::responds_to(m, item, "previewItemURL") {
        crate::objc::msg(m, item, "previewItemURL", &[])
    } else {
        NIL
    }
}

fn byte_count(n: u64) -> String {
    match n {
        0..=999 => format!("{n} bytes"),
        1_000..=999_999 => format!("{} KB", (n as f64 / 1_000.0).round() as u64),
        _ => format!("{:.1} MB", n as f64 / 1_000_000.0),
    }
}

fn ql_words(x: f32, y: f32, w: f32, h: f32) -> [u32; 4] {
    [x.to_bits(), y.to_bits(), w.to_bits(), h.to_bits()]
}

fn ql_label(m: &mut Machine, parent: Id, frame: [u32; 4], text: &str, size: f32, bold: bool, color: &str) {
    use crate::objc::{msg, msg_class};
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &frame);
    let s = crate::foundation::string::new_autoreleased(m, text);
    msg(m, l, "setText:", &[s]);
    let font = msg_class(m, "UIFont", if bold { "boldSystemFontOfSize:" } else { "systemFontOfSize:" }, &[size.to_bits()]);
    msg(m, l, "setFont:", &[font]);
    let c = msg_class(m, "UIColor", color, &[]);
    msg(m, l, "setTextColor:", &[c]);
    msg(m, l, "setTextAlignment:", &[1]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    msg(m, l, "setAutoresizingMask:", &[2 | 8 | 32]);
    msg(m, parent, "addSubview:", &[l]);
    crate::objc::release(m, l);
}

fn ql_content(m: &mut Machine, parent: Id, url: Id, w: f32, h: f32) {
    use crate::objc::{msg, msg_class};
    let path = if url == NIL { NIL } else { msg(m, url, "path", &[]) };
    let guest = if path == NIL { String::new() } else { crate::foundation::string::to_rust(m, path) };
    let host = m.fs.resolve(&guest).map(|p| p.host);
    let ext = std::path::Path::new(&guest).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if QL_IMAGE_TYPES.contains(&ext.as_str()) {
        let img = msg_class(m, "UIImage", "imageWithContentsOfFile:", &[path]);
        if img != NIL {
            let v = msg_class(m, "UIImageView", "alloc", &[]);
            let v = msg(m, v, "initWithImage:", &[img]);
            msg(m, v, "setFrame:", &ql_words(0.0, 0.0, w, h));
            msg(m, v, "setContentMode:", &[1]);
            msg(m, v, "setAutoresizingMask:", &[FLEXIBLE_SIZE]);
            msg(m, parent, "addSubview:", &[v]);
            crate::objc::release(m, v);
            return;
        }
    }
    if QL_TEXT_TYPES.contains(&ext.as_str()) {
        if let Some(bytes) = host.as_ref().and_then(|h| std::fs::read(h).ok()) {
            let v = msg_class(m, "UITextView", "alloc", &[]);
            let v = msg(m, v, "initWithFrame:", &ql_words(0.0, 0.0, w, h));
            msg(m, v, "setEditable:", &[0]);
            let s = crate::foundation::string::new_autoreleased(m, &String::from_utf8_lossy(&bytes));
            msg(m, v, "setText:", &[s]);
            let font = msg_class(m, "UIFont", "systemFontOfSize:", &[15f32.to_bits()]);
            msg(m, v, "setFont:", &[font]);
            msg(m, v, "setAutoresizingMask:", &[FLEXIBLE_SIZE]);
            msg(m, parent, "addSubview:", &[v]);
            crate::objc::release(m, v);
            return;
        }
    }
    let doc = msg_class(m, "UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
    let icons = msg(m, doc, "icons", &[]);
    let icon = if icons == NIL { NIL } else { msg(m, icons, "lastObject", &[]) };
    let mut y = (h / 2.0 - 120.0).max(10.0);
    if icon != NIL {
        let v = msg_class(m, "UIImageView", "alloc", &[]);
        let v = msg(m, v, "initWithImage:", &[icon]);
        let side = 120f32.min(w - 40.0);
        msg(m, v, "setFrame:", &ql_words((w - side) / 2.0, y, side, side));
        msg(m, v, "setContentMode:", &[1]);
        msg(m, v, "setAutoresizingMask:", &[1 | 4 | 8 | 32]);
        msg(m, parent, "addSubview:", &[v]);
        crate::objc::release(m, v);
        y += side + 16.0;
    }
    let name = if url == NIL { NIL } else { msg(m, url, "lastPathComponent", &[]) };
    let name = if name == NIL { String::new() } else { crate::foundation::string::to_rust(m, name) };
    ql_label(m, parent, ql_words(20.0, y, w - 40.0, 24.0), &name, 17.0, true, "blackColor");
    if let Some(len) = host.and_then(|h| std::fs::metadata(h).ok()).map(|md| md.len()) {
        ql_label(m, parent, ql_words(20.0, y + 26.0, w - 40.0, 20.0), &byte_count(len), 14.0, false, "grayColor");
    }
}

fn ql_load_view(m: &mut Machine) {
    use crate::objc::{msg, msg_class};
    let (this, _sel): (Id, Sel) = m.args();
    let b = super::screen_bounds();
    let (w, h) = if super::is_landscape(m) { (b.h, b.w) } else { (b.w, b.h) };
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &ql_words(0.0, 0.0, w, h));
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, v, "setBackgroundColor:", &[white]);
    msg(m, v, "setAutoresizingMask:", &[FLEXIBLE_SIZE]);
    let item = msg(m, this, "currentPreviewItem", &[]);
    let url = ql_item_url(m, item);
    let title = if item != NIL && crate::objc::responds_to(m, item, "previewItemTitle") { msg(m, item, "previewItemTitle", &[]) } else { NIL };
    let title = if title == NIL && url != NIL { msg(m, url, "lastPathComponent", &[]) } else { title };
    let nav = msg(m, this, "navigationController", &[]);
    let top = if nav == NIL {
        let bar = msg_class(m, "UINavigationBar", "alloc", &[]);
        let bar = msg(m, bar, "initWithFrame:", &ql_words(0.0, 0.0, w, 44.0));
        msg(m, bar, "setAutoresizingMask:", &[2]);
        let nav_item = msg_class(m, "UINavigationItem", "alloc", &[]);
        let nav_item = msg(m, nav_item, "initWithTitle:", &[title]);
        let done = msg_class(m, "UIBarButtonItem", "alloc", &[]);
        let s = crate::objc::sel(m, "_appemulonDone:");
        let done = msg(m, done, "initWithBarButtonSystemItem:target:action:", &[0, this, s]);
        msg(m, nav_item, "setRightBarButtonItem:", &[done]);
        msg(m, bar, "pushNavigationItem:animated:", &[nav_item, 0]);
        msg(m, v, "addSubview:", &[bar]);
        crate::foundation::util::release_all(m, &[done, nav_item, bar]);
        44.0
    } else {
        let nav_item = msg(m, this, "navigationItem", &[]);
        msg(m, nav_item, "setTitle:", &[title]);
        0.0
    };
    let content = msg_class(m, "UIView", "alloc", &[]);
    let content = msg(m, content, "initWithFrame:", &ql_words(0.0, top, w, h - top));
    msg(m, content, "setAutoresizingMask:", &[FLEXIBLE_SIZE]);
    msg(m, content, "setClipsToBounds:", &[1]);
    msg(m, v, "addSubview:", &[content]);
    crate::objc::release(m, content);
    ql_content(m, content, url, w, h - top);
    msg(m, this, "setView:", &[v]);
    crate::objc::release(m, v);
}

fn ql_done(m: &mut Machine) {
    use crate::objc::msg;
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    crate::objc::retain(m, this);
    let d = super::ext_get::<Preview>(m, this).map(|p| p.delegate).unwrap_or(NIL);
    if d != NIL && crate::objc::responds_to(m, d, "previewControllerWillDismiss:") {
        msg(m, d, "previewControllerWillDismiss:", &[this]);
    }
    msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    let d = super::ext_get::<Preview>(m, this).map(|p| p.delegate).unwrap_or(NIL);
    if d != NIL && crate::objc::responds_to(m, d, "previewControllerDidDismiss:") {
        msg(m, d, "previewControllerDidDismiss:", &[this]);
    }
    crate::objc::release(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AuthSession {
    url: Id,
    scheme: Id,
    completion: u32,
}

fn auth_init(m: &mut Machine) {
    let (this, _sel, url, scheme, completion): (Id, Sel, Id, Id, u32) = m.args();
    let url = crate::objc::msg(m, url, "copy", &[]);
    let scheme = if scheme == NIL { NIL } else { crate::objc::msg(m, scheme, "copy", &[]) };
    let completion = crate::libc::blocks::copy_block(m, completion);
    *super::ext::<AuthSession>(m, this) = AuthSession { url, scheme, completion };
    m.ret_u32(this);
}

fn auth_start(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn auth_cancel(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn auth_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = super::ext_take::<AuthSession>(m, this) {
        crate::foundation::util::release_all(m, &[s.url, s.scheme]);
        crate::libc::blocks::release_block(m, s.completion);
    }
    crate::objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "SFAuthenticationSession",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithURL:callbackURLScheme:completionHandler:", auth_init),
            ("start", auth_start),
            ("cancel", auth_cancel),
            ("dealloc", auth_dealloc),
        ],
    },
    ClassTemplate {
        name: "ASIdentifierManager",
        superclass: Some("NSObject"),
        class_methods: &[("sharedManager", identifier_manager_shared)],
        instance_methods: &[("advertisingIdentifier", advertising_identifier), ("isAdvertisingTrackingEnabled", advertising_tracking_enabled)],
    },
    ClassTemplate {
        name: "QLPreviewController",
        superclass: Some("UIViewController"),
        class_methods: &[("canPreviewItem:", ql_can_preview)],
        instance_methods: &[
            ("dataSource", ql_data_source),
            ("setDataSource:", ql_set_data_source),
            ("delegate", ql_delegate),
            ("setDelegate:", ql_set_delegate),
            ("currentPreviewItemIndex", ql_index),
            ("setCurrentPreviewItemIndex:", ql_set_index),
            ("currentPreviewItem", ql_current_item),
            ("reloadData", ql_reload),
            ("loadView", ql_load_view),
            ("_appemulonDone:", ql_done),
        ],
    },
    ClassTemplate { name: "CBCentralManager", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CLBeacon", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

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

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "MPMusicPlayerController", class_methods: &[], instance_methods: &[("setCurrentPlaybackTime:", music_set_time)] },
    CategoryTemplate { class: "MPMediaItem", class_methods: &[("canFilterByProperty:", media_can_filter)], instance_methods: &[] },
];

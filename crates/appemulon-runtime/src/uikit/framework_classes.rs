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
    let url = if item == NIL {
        NIL
    } else if crate::objc::is_kind_of(m, item, "NSURL") {
        item
    } else if crate::objc::responds_to(m, item, "previewItemURL") {
        crate::objc::msg(m, item, "previewItemURL", &[])
    } else {
        NIL
    };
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
    ClassTemplate { name: "TWRequest", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "MPVolumeView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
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

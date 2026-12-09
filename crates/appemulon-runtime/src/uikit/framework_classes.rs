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

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "ASIdentifierManager",
        superclass: Some("NSObject"),
        class_methods: &[("sharedManager", identifier_manager_shared)],
        instance_methods: &[("advertisingIdentifier", advertising_identifier), ("isAdvertisingTrackingEnabled", advertising_tracking_enabled)],
    },
    ClassTemplate { name: "TWRequest", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "EKStructuredLocation", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "EKReminder", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "MPVolumeView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "QLPreviewController", superclass: Some("UIViewController"), class_methods: &[("canPreviewItem:", ql_can_preview)], instance_methods: &[] },
    ClassTemplate { name: "CBCentralManager", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CLBeacon", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "GKNotificationBanner", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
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

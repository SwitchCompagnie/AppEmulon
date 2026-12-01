use super::{ext, ext_get};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, responds_to, CategoryTemplate, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default)]
struct AppExtras {
    remote_control: bool,
    notification_settings: Id,
}

#[derive(Default)]
struct ControllerExtras {
    transitioning_delegate: Id,
    captures_status_bar: bool,
}

#[derive(Default)]
struct ButtonExtras {
    adjusts_when_highlighted: Option<bool>,
    adjusts_when_disabled: Option<bool>,
}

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

fn fnv(seed: u64, data: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seed;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn device_identifier_for_vendor(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let bundle = msg_class(m, "NSBundle", "mainBundle", &[]);
    let id = msg(m, bundle, "bundleIdentifier", &[]);
    let name = if id == NIL { String::new() } else { super::super::foundation::string::to_rust(m, id) };
    let vendor: String = name.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(name);
    let r = stable_uuid(m, vendor.as_bytes());
    m.ret_u32(r);
}

fn stable_uuid(m: &mut Machine, key: &[u8]) -> Id {
    let a = fnv(0x4170_706c_6f6e, key);
    let b = fnv(0x7665_6e64_6f72, key);
    let text = format!(
        "{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}",
        (a >> 32) as u32,
        (a >> 16) as u16,
        (a as u16) & 0x0fff,
        ((b >> 48) as u16 & 0x3fff) | 0x8000,
        b & 0xffff_ffff_ffff
    );
    let s = super::super::foundation::string::new_autoreleased(m, &text);
    let cls = objc::class_named(m, "NSUUID");
    let u = alloc_object(m, cls);
    let u = msg(m, u, "initWithUUIDString:", &[s]);
    autorelease(m, u)
}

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
    m.ret_bool(true);
}

fn device_battery_monitoring(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn vc_attempt_rotation(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn vc_status_bar_update(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc_based = m.bundle.info.get("UIViewControllerBasedStatusBarAppearance").and_then(|v| v.as_boolean()).unwrap_or(true);
    if !vc_based {
        return;
    }
    let hidden = msg(m, this, "prefersStatusBarHidden", &[]) & 0xff != 0;
    m.fw.uikit.status_bar_hidden = hidden;
}

fn vc_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn vc_zero(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn vc_status_bar_animation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(1);
}

fn vc_false(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn vc_set_transitioning_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<ControllerExtras>(m, this).transitioning_delegate = d;
}

fn vc_transitioning_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ControllerExtras>(m, this).map(|e| e.transitioning_delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_set_captures_status_bar(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ControllerExtras>(m, this).captures_status_bar = v;
}

fn vc_captures_status_bar(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ControllerExtras>(m, this).is_some_and(|e| e.captures_status_bar);
    m.ret_bool(r);
}

fn view_is_descendant(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mut v = this;
    let mut r = false;
    for _ in 0..4096 {
        if v == NIL {
            break;
        }
        if v == other {
            r = true;
            break;
        }
        v = msg(m, v, "superview", &[]);
    }
    m.ret_bool(r);
}

fn color_with_alpha(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, f32) = m.args();
    let mut c = super::misc::color_of(m, this);
    c.a = a.clamp(0.0, 1.0);
    let cls = objc::class_named(m, "UIColor");
    let r = super::misc::make_color(m, cls, c);
    m.ret_u32(r);
}

fn image_with_data_scale(m: &mut Machine) {
    let (cls, _sel, data, scale): (Class, Sel, Id, f32) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, data);
    let r = match super::image::image_from_bytes(m, cls, &bytes, if scale > 0.0 { scale } else { 1.0 }) {
        Some(o) => autorelease(m, o),
        None => NIL,
    };
    m.ret_u32(r);
}

fn image_init_with_data_scale(m: &mut Machine) {
    let (this, _sel, data, scale): (Id, Sel, Id, f32) = m.args();
    let cls = objc::isa(m, this);
    let bytes = crate::foundation::data::bytes_of(m, data);
    free_object(m, this);
    let r = super::image::image_from_bytes(m, cls, &bytes, if scale > 0.0 { scale } else { 1.0 }).unwrap_or(NIL);
    m.ret_u32(r);
}

fn button_set_adjusts_image(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ButtonExtras>(m, this).adjusts_when_highlighted = Some(v);
}

fn button_adjusts_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ButtonExtras>(m, this).and_then(|e| e.adjusts_when_highlighted).unwrap_or(true);
    m.ret_bool(r);
}

fn button_set_adjusts_disabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ButtonExtras>(m, this).adjusts_when_disabled = Some(v);
}

fn button_adjusts_disabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ButtonExtras>(m, this).and_then(|e| e.adjusts_when_disabled).unwrap_or(true);
    m.ret_bool(r);
}

fn label_set_min_scale(m: &mut Machine) {
    let (_this, _sel, _v): (Id, Sel, f32) = m.args();
}

fn spinner_hides_when_stopped(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::misc::spinner_hides(m, this);
    m.ret_bool(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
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
        class: "UIDevice",
        class_methods: &[],
        instance_methods: &[("identifierForVendor", device_identifier_for_vendor), ("isBatteryMonitoringEnabled", device_battery_monitoring)],
    },
    CategoryTemplate {
        class: "UIViewController",
        class_methods: &[("attemptRotationToDeviceOrientation", vc_attempt_rotation)],
        instance_methods: &[
            ("setNeedsStatusBarAppearanceUpdate", vc_status_bar_update),
            ("prefersStatusBarHidden", vc_false),
            ("preferredStatusBarStyle", vc_zero),
            ("preferredStatusBarUpdateAnimation", vc_status_bar_animation),
            ("childViewControllerForStatusBarHidden", vc_nil),
            ("childViewControllerForStatusBarStyle", vc_nil),
            ("isBeingPresented", vc_false),
            ("isBeingDismissed", vc_false),
            ("setTransitioningDelegate:", vc_set_transitioning_delegate),
            ("transitioningDelegate", vc_transitioning_delegate),
            ("setModalPresentationCapturesStatusBarAppearance:", vc_set_captures_status_bar),
            ("modalPresentationCapturesStatusBarAppearance", vc_captures_status_bar),
        ],
    },
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: &[("isDescendantOfView:", view_is_descendant)] },
    CategoryTemplate { class: "UIColor", class_methods: &[], instance_methods: &[("colorWithAlphaComponent:", color_with_alpha)] },
    CategoryTemplate { class: "UIImage", class_methods: &[("imageWithData:scale:", image_with_data_scale)], instance_methods: &[("initWithData:scale:", image_init_with_data_scale)] },
    CategoryTemplate {
        class: "UIButton",
        class_methods: &[],
        instance_methods: &[("setAdjustsImageWhenHighlighted:", button_set_adjusts_image), ("adjustsImageWhenHighlighted", button_adjusts_image), ("setAdjustsImageWhenDisabled:", button_set_adjusts_disabled), ("adjustsImageWhenDisabled", button_adjusts_disabled)],
    },
    CategoryTemplate { class: "UILabel", class_methods: &[], instance_methods: &[("setMinimumScaleFactor:", label_set_min_scale)] },
    CategoryTemplate { class: "UIActivityIndicatorView", class_methods: &[], instance_methods: &[("hidesWhenStopped", spinner_hides_when_stopped)] },
];

fn tokenizer_init(m: &mut Machine) {
    let (this, _sel, _input): (Id, Sel, Id) = m.args();
    m.ret_u32(this);
}

fn transformer_set(m: &mut Machine) {
    let (_cls, _sel, t, name): (Class, Sel, Id, Id) = m.args();
    let key = crate::foundation::string::to_rust(m, name);
    let t = objc::retain(m, t);
    if let Some(old) = if t == NIL { m.fw.uikit.value_transformers.remove(&key) } else { m.fw.uikit.value_transformers.insert(key, t) } {
        objc::release(m, old);
    }
}

fn transformer_get(m: &mut Machine) {
    let (_cls, _sel, name): (Class, Sel, Id) = m.args();
    let key = crate::foundation::string::to_rust(m, name);
    let r = m.fw.uikit.value_transformers.get(&key).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn transformer_names(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let keys: Vec<String> = m.fw.uikit.value_transformers.keys().cloned().collect();
    let items: Vec<Id> = keys.iter().map(|k| crate::foundation::string::new_autoreleased(m, k)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn transformer_value_class(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = objc::class_named(m, "NSObject");
    m.ret_u32(r);
}

fn transformer_allows_reverse(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

fn transformer_transform(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, Id) = m.args();
    m.ret_u32(v);
}

fn transformer_reverse(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let cls = objc::isa(m, this);
    if msg(m, cls, "allowsReverseTransformation", &[]) & 0xff == 0 {
        objc::raise_exception(m, "NSInternalInconsistencyException", "NSValueTransformer: this transformer does not allow reverse transformation");
    }
    let r = msg(m, this, "transformedValue:", &[v]);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSValueTransformer",
        superclass: Some("NSObject"),
        class_methods: &[
            ("setValueTransformer:forName:", transformer_set),
            ("valueTransformerForName:", transformer_get),
            ("valueTransformerNames", transformer_names),
            ("transformedValueClass", transformer_value_class),
            ("allowsReverseTransformation", transformer_allows_reverse),
        ],
        instance_methods: &[("transformedValue:", transformer_transform), ("reverseTransformedValue:", transformer_reverse)],
    },
    ClassTemplate {
        name: "UIUserNotificationSettings",
        superclass: Some("NSObject"),
        class_methods: &[("settingsForTypes:categories:", settings_for_types)],
        instance_methods: &[("types", settings_types), ("categories", settings_categories), ("dealloc", settings_dealloc)],
    },
    ClassTemplate {
        name: "ASIdentifierManager",
        superclass: Some("NSObject"),
        class_methods: &[("sharedManager", identifier_manager_shared)],
        instance_methods: &[("advertisingIdentifier", advertising_identifier), ("isAdvertisingTrackingEnabled", advertising_tracking_enabled)],
    },
    ClassTemplate { name: "UITextPosition", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UITextRange", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UITextInputStringTokenizer", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("initWithTextInput:", tokenizer_init)] },
    ClassTemplate { name: "UIMenuController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UISearchDisplayController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "TWRequest", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSPipe", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSLayoutConstraint", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIDatePicker", superclass: Some("UIControl"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "ALAssetsLibrary", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CATextLayer", superclass: Some("CALayer"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSDataDetector", superclass: Some("NSRegularExpression"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSMetadataQuery", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSURLSession", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSURLSessionConfiguration", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSURLSessionTask", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSURLSessionDownloadTask", superclass: Some("NSURLSessionTask"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "EKStructuredLocation", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "EKReminder", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "MPVolumeView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UISplitViewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "QLPreviewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionView", superclass: Some("UIScrollView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionReusableView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewCell", superclass: Some("UICollectionReusableView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CBCentralManager", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSPointerArray", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSProgress", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSURLComponents", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIActivityItemProvider", superclass: Some("NSOperation"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIActivity", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "ALAssetsFilter", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CLBeacon", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIDocumentInteractionController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIPageViewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIRefreshControl", superclass: Some("UIControl"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewLayout", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewFlowLayout", superclass: Some("UICollectionViewLayout"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewLayoutAttributes", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIFontDescriptor", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UITableViewHeaderFooterView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIDocument", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSFileVersion", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "GKNotificationBanner", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVCaptureStillImageOutput", superclass: Some("AVCaptureOutput"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVCaptureVideoPreviewLayer", superclass: Some("CALayer"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAssetReader", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAssetReaderOutput", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "AVAssetReaderTrackOutput", superclass: Some("AVAssetReaderOutput"), class_methods: &[], instance_methods: &[] },
];

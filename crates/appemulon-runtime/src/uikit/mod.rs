pub mod accelerometer;
pub mod accessibility;
pub mod alertview;
pub mod appearance;
pub mod application;
pub mod collection;
pub mod color;
pub mod containers;
pub mod device;
pub mod displaylink;
pub mod emitter;
pub mod font;
pub mod foundation_classes;
pub mod framework_classes;
pub mod label;
pub mod layout;
pub mod autolayout;
pub mod pasteboard;
pub mod screen;
pub mod sharing;
pub mod spinner;
pub mod webview;
pub mod window;
pub mod alert_dialog;
pub mod alertcontroller;
pub mod animation;
pub mod app;
pub mod compositor;
pub mod controller;
pub mod controls;
pub mod popover;
pub mod geometry;
pub mod gesture;
pub mod icon;
pub mod launch;
pub mod image;
pub mod imageview;
pub mod layer;
pub mod layer_space;
pub mod navigation;
pub mod orientation;
pub mod nib;
pub mod picker;
pub mod datepicker;
pub mod scroll;
pub mod notifications;
pub mod png;
pub mod quartz;
pub mod document;
pub mod activity;
pub mod searchbar;
pub mod strings;
pub mod table;
pub mod header_footer;
pub mod textinput;
pub mod textrange;
pub mod transition;
pub mod layout_guide;
pub mod text_attributes;
pub mod refresh;
pub mod menu;
pub mod text;
pub mod touch;
pub mod view;
pub mod storyboard;
pub mod glkit;
pub mod coordinate_space;
pub mod traits;
pub mod tint;
pub mod textkit;
pub mod text_documents;
pub mod text_storage;
pub mod layout_manager;
pub mod replicator;
pub mod render;

use crate::frameworks::DataFn;
use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use geometry::Rect;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    IPhone4S,
    IPad,
}

static DEVICE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_device(d: Device) {
    DEVICE.store(if d == Device::IPad { 1 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
}

pub fn device() -> Device {
    if DEVICE.load(std::sync::atomic::Ordering::Relaxed) == 1 {
        Device::IPad
    } else {
        Device::IPhone4S
    }
}

pub fn device_modifier() -> &'static str {
    match device() {
        Device::IPad => "~ipad",
        Device::IPhone4S => "~iphone",
    }
}

static PREFERRED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn prefer_device(d: Option<Device>) {
    let v = match d {
        None => 0,
        Some(Device::IPhone4S) => 1,
        Some(Device::IPad) => 2,
    };
    PREFERRED.store(v, std::sync::atomic::Ordering::Relaxed);
}

fn preferred_device() -> Option<Device> {
    match PREFERRED.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Some(Device::IPhone4S),
        2 => Some(Device::IPad),
        _ => None,
    }
}

pub fn device_families(info: &plist::Dictionary) -> Vec<u64> {
    match info.get("UIDeviceFamily") {
        Some(plist::Value::Array(a)) => a.iter().filter_map(|v| v.as_unsigned_integer().or_else(|| v.as_string().and_then(|s| s.trim().parse().ok()))).collect(),
        Some(v) => v.as_unsigned_integer().or_else(|| v.as_string().and_then(|s| s.trim().parse().ok())).into_iter().collect(),
        None => Vec::new(),
    }
}

pub fn is_universal(info: &plist::Dictionary) -> bool {
    let families = device_families(info);
    families.contains(&1) && families.contains(&2)
}

pub fn device_for_bundle(info: &plist::Dictionary) -> Device {
    if is_universal(info) {
        if let Some(d) = preferred_device() {
            return d;
        }
    }
    if device_families(info).contains(&2) {
        Device::IPad
    } else {
        Device::IPhone4S
    }
}

pub fn screen_scale() -> f32 {
    match device() {
        Device::IPad => 1.0,
        Device::IPhone4S => 2.0,
    }
}

pub fn raster_scale(w: f32, h: f32) -> f32 {
    let base = screen_scale();
    let fit = 4096.0 / w.max(h).max(1.0);
    (base * crate::gles::render_scale() as f32).min(fit).max(base)
}

pub fn device_model() -> &'static str {
    match device() {
        Device::IPad => "iPad",
        Device::IPhone4S => "iPhone",
    }
}

pub fn machine_id() -> &'static str {
    match device() {
        Device::IPad => "iPad2,1",
        Device::IPhone4S => "iPhone4,1",
    }
}

pub fn hardware_model() -> &'static str {
    match device() {
        Device::IPad => "K93AP",
        Device::IPhone4S => "N94AP",
    }
}

pub fn screen_application_frame(m: &Machine) -> Rect {
    let b = screen_bounds();
    if m.fw.uikit.status_bar_hidden {
        b
    } else {
        Rect::new(0.0, 20.0, b.w, b.h - 20.0)
    }
}

pub fn screen_bounds() -> Rect {
    match device() {
        Device::IPad => Rect::new(0.0, 0.0, 768.0, 1024.0),
        Device::IPhone4S => Rect::new(0.0, 0.0, 320.0, 480.0),
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Animation {
    #[serde(default)]
    pub id: Id,
    pub duration: f64,
    pub delegate: Id,
    pub did_stop: Sel,
    pub will_start: Sel,
    pub context: GuestPtr,
    pub delay: f64,
    pub curve: i32,
    pub repeat: f32,
    pub autoreverse: bool,
    pub from_current: bool,
    #[serde(default)]
    pub keyframe: Option<animation::Keyframe>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(skip)]
    pub host: Option<appemulon_host::Host>,
    pub application: Id,
    pub delegate: Id,
    pub key_window: Id,
    pub windows: Vec<Id>,
    pub all_windows: Vec<Id>,
    pub root_controllers: HashMap<Id, Id>,
    pub root_views: HashMap<Id, Id>,
    pub rotating_windows: HashMap<Id, Id>,
    pub main_screen: Id,
    pub device: Id,
    pub accelerometer: Id,
    pub display_links: Vec<Id>,
    pub pasteboards: HashMap<String, Id>,
    pub image_cache: HashMap<String, Id>,
    pub control_data: HashMap<Id, controls::ControlData>,
    pub label_data: HashMap<Id, label::LabelData>,
    pub spinner_data: HashMap<Id, spinner::SpinnerData>,
    pub webview_data: HashMap<Id, webview::WebViewData>,
    pub alert_data: HashMap<Id, alertview::AlertData>,
    pub input_mode: Id,
    pub animation_stack: Vec<Animation>,
    pub status_bar_hidden: bool,
    pub status_bar_orientation: i32,
    pub idle_timer_disabled: bool,
    pub badge: i32,
    pub active_touches: Vec<(u32, Id)>,
    pub last_tap_time: f64,
    pub last_tap_count: u32,
    pub overlay: alert_dialog::Overlay,
    pub graphics_stack: Vec<Id>,
    pub quartz: quartz::State,
    pub pending_stops: Vec<(f64, Id, Sel, Vec<u32>, Id)>,
    pub icon_path: Option<std::path::PathBuf>,
    pub local_notifications: Vec<notifications::Scheduled>,
    pub imageview_data: HashMap<Id, imageview::ImageViewData>,
    pub image_contexts: Vec<image::ImageContext>,
    pub main_nib_objects: Vec<Id>,
    #[serde(with = "crate::savestate::typed_ext")]
    pub ext: HashMap<(Id, std::any::TypeId), crate::savestate::HostBox>,
    pub glk_controllers: Vec<Id>,
    pub font_cache: HashMap<(objc::Class, String, u32, bool), Id>,
    pub glk_pending: Vec<Id>,
    pub first_responder: Id,
    pub device_orientation: i32,
    #[serde(default)]
    pub user_orientation: Option<i32>,
    pub orientation_notifications: u32,
    pub identifier_manager: Id,
    pub value_transformers: std::collections::BTreeMap<String, Id>,
    pub tilt: f32,
    pub lean: (f32, f32),
    pub tilt_angle: f64,
    #[serde(skip)]
    pub phone: Option<std::sync::Arc<std::sync::Mutex<crate::phone::Shared>>>,
    pub phone_gravity: Option<(f64, f64, f64)>,
    pub phone_rotation: (f64, f64, f64),
    pub scrolling: Vec<Id>,
    pub keyboard: textinput::Keyboard,
    pub touch_scroll: Option<(u32, Id, bool)>,
    pub compositor: compositor::Compositor,
    pub next_background_task: u32,
    pub background_tasks: Vec<(u32, GuestPtr)>,
    pub network_indicator: bool,
    pub gestures: gesture::State,
    pub animations: animation::State,
    pub screen_mode: Id,
    pub brightness: f32,
    pub overscan: u32,
    #[serde(default)]
    pub appearance: appearance::Proxies,
    #[serde(default)]
    pub web_decision_fn: GuestPtr,
}

pub fn schedule_animation_stop(m: &mut Machine, delegate: Id, s: Sel, anim_id: Id, finished: Id, context: GuestPtr, delay: f64) {
    let name = objc::sel_name(m, s);
    let argc = name.matches(':').count();
    let target = objc::retain(m, delegate);
    let args = match argc {
        0 => vec![],
        1 => vec![objc::retain(m, anim_id)],
        2 => vec![objc::retain(m, anim_id), finished],
        _ => vec![objc::retain(m, anim_id), finished, context],
    };
    let held = objc::retain(m, finished);
    let at = m.now_seconds() + delay;
    m.fw.uikit.pending_stops.push((at, target, s, args, held));
}

fn text_alignment_to_ct(m: &mut Machine) {
    let (a,): (i32,) = m.args();
    let r = match a {
        1 => 2,
        2 => 1,
        other => other,
    };
    m.ret_i32(r);
}

fn ui_graphics_get_current_context(m: &mut Machine) {
    let r = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn graphics_push(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let c = objc::retain(m, c);
    m.fw.uikit.graphics_stack.push(c);
}

fn graphics_pop(m: &mut Machine) {
    if let Some(c) = m.fw.uikit.graphics_stack.pop() {
        objc::release(m, c);
    }
}

fn string_cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, s);
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, o);
    cell
}

macro_rules! notification_symbols {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_cell(m, $v) })*
    };
}

notification_symbols! {
    keyboard_did_show => "UIKeyboardDidShowNotification",
    keyboard_did_hide => "UIKeyboardDidHideNotification",
    kb_frame_begin => "UIKeyboardFrameBeginUserInfoKey",
    kb_frame_end => "UIKeyboardFrameEndUserInfoKey",
    kb_bounds => "UIKeyboardBoundsUserInfoKey",
    kb_center_begin => "UIKeyboardCenterBeginUserInfoKey",
    kb_center_end => "UIKeyboardCenterEndUserInfoKey",
    kb_duration => "UIKeyboardAnimationDurationUserInfoKey",
    kb_curve => "UIKeyboardAnimationCurveUserInfoKey",
    tf_did_change => "UITextFieldTextDidChangeNotification",
    tf_did_begin => "UITextFieldTextDidBeginEditingNotification",
    tf_did_end => "UITextFieldTextDidEndEditingNotification",
    tv_did_change => "UITextViewTextDidChangeNotification",
    tv_did_begin => "UITextViewTextDidBeginEditingNotification",
    tv_did_end => "UITextViewTextDidEndEditingNotification",
    window_hidden => "UIWindowDidBecomeHiddenNotification",
    storage_will_process => "NSTextStorageWillProcessEditingNotification",
    storage_did_process => "NSTextStorageDidProcessEditingNotification",
    launch_local => "UIApplicationLaunchOptionsLocalNotificationKey",
    launch_remote => "UIApplicationLaunchOptionsRemoteNotificationKey",
    default_sound => "UILocalNotificationDefaultSoundName",
    orientation_did_change => "UIDeviceOrientationDidChangeNotification",
    status_bar_orientation_key => "UIApplicationStatusBarOrientationUserInfoKey",
    ca_disable_actions => "disableActions",
    did_become_active => "UIApplicationDidBecomeActiveNotification",
    will_resign_active => "UIApplicationWillResignActiveNotification",
    did_enter_background => "UIApplicationDidEnterBackgroundNotification",
    will_enter_foreground => "UIApplicationWillEnterForegroundNotification",
    will_terminate => "UIApplicationWillTerminateNotification",
    did_finish_launching => "UIApplicationDidFinishLaunchingNotification",
    keyboard_will_show => "UIKeyboardWillShowNotification",
    keyboard_will_hide => "UIKeyboardWillHideNotification",
    screen_did_connect => "UIScreenDidConnectNotification",
    screen_did_disconnect => "UIScreenDidDisconnectNotification",
    screen_mode_did_change => "UIScreenModeDidChangeNotification",
    ca_fade => "fade",
    ca_move_in => "moveIn",
    ca_push => "push",
    ca_reveal => "reveal",
    ca_from_left => "fromLeft",
    ca_from_right => "fromRight",
    ca_from_top => "fromTop",
    ca_from_bottom => "fromBottom",
    text_attribute_font => "UITextAttributeFont",
    text_attribute_color => "UITextAttributeTextColor",
    text_attribute_shadow_color => "UITextAttributeTextShadowColor",
    text_attribute_shadow_offset => "UITextAttributeTextShadowOffset",
    transition_from_vc => "UITransitionContextFromViewControllerKey",
    transition_to_vc => "UITransitionContextToViewControllerKey",
    transition_from_view => "UITransitionContextFromViewKey",
    transition_to_view => "UITransitionContextToViewKey",
    menu_will_show => "UIMenuControllerWillShowMenuNotification",
    menu_did_show => "UIMenuControllerDidShowMenuNotification",
    menu_will_hide => "UIMenuControllerWillHideMenuNotification",
    menu_did_hide => "UIMenuControllerDidHideMenuNotification",
    launch_location => "UIApplicationLaunchOptionsLocationKey",
    launch_annotation => "UIApplicationLaunchOptionsAnnotationKey",
    open_url_annotation => "UIApplicationOpenURLOptionsAnnotationKey",
    open_url_source_app => "UIApplicationOpenURLOptionsSourceApplicationKey",
    restoration_storyboard => "UIStateRestorationViewControllerStoryboardKey",
    pasteboard_general => "com.apple.UIKit.pboard.general",
    pasteboard_find => "com.apple.UIKit.pboard.find",
    font_style_body => "UICTFontTextStyleBody",
    font_style_headline => "UICTFontTextStyleHeadline",
    font_style_subheadline => "UICTFontTextStyleSubhead",
    font_style_footnote => "UICTFontTextStyleFootnote",
    font_style_caption1 => "UICTFontTextStyleCaption1",
    font_style_caption2 => "UICTFontTextStyleCaption2",
    font_style_callout => "UICTFontTextStyleCallout",
    font_style_title1 => "UICTFontTextStyleTitle1",
    font_style_title2 => "UICTFontTextStyleTitle2",
    font_style_title3 => "UICTFontTextStyleTitle3",
    font_style_large_title => "UICTFontTextStyleLargeTitle",
    document_state_changed => "UIDocumentStateChangedNotification",
    collection_section_footer => "UICollectionElementKindSectionFooter",
    ca_transition => "transition",
    ca_on_order_in => "onOrderIn",
    ca_on_order_out => "onOrderOut",
    ca_animation_discrete => "discrete",
    ca_animation_linear => "linear",
    ca_gradient_axial => "axial",
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_UIApplicationMain", app::ui_application_main),
    ("_UIGraphicsGetCurrentContext", ui_graphics_get_current_context),
    ("_NSTextAlignmentToCTTextAlignment", text_alignment_to_ct),
    ("_NSTextAlignmentFromCTTextAlignment", text_alignment_to_ct),
    ("_UIImagePNGRepresentation", image::png_representation),
    ("_UIImageWriteToSavedPhotosAlbum", image::write_to_saved_photos_album),
    ("_UISaveVideoAtPathToSavedPhotosAlbum", image::save_video_to_saved_photos_album),
    ("_UIVideoAtPathIsCompatibleWithSavedPhotosAlbum", image::video_compatible_with_saved_photos_album),
    ("_UIImageJPEGRepresentation", image::jpeg_representation),
    ("_CGColorGetComponents", color::color_components),
    ("_UIRectFill", ui_rect_fill),
    ("_UIRectFrame", ui_rect_frame),
    ("_UIRectClip", ui_rect_clip),
    ("_UIRectFillUsingBlendMode", ui_rect_fill_using_blend_mode),
    ("_CGColorEqualToColor", color::color_equal),
    ("_UIGraphicsPushContext", graphics_push),
    ("_UIGraphicsPopContext", graphics_pop),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_UITextAttributeFont", text_attribute_font),
    ("_UITextAttributeTextColor", text_attribute_color),
    ("_UITextAttributeTextShadowColor", text_attribute_shadow_color),
    ("_UITextAttributeTextShadowOffset", text_attribute_shadow_offset),
    ("_UIDeviceOrientationDidChangeNotification", orientation_did_change),
    ("_UIApplicationStatusBarOrientationUserInfoKey", status_bar_orientation_key),
    ("_kCATransactionDisableActions", ca_disable_actions),
    ("_UIApplicationDidBecomeActiveNotification", did_become_active),
    ("_UIApplicationWillResignActiveNotification", will_resign_active),
    ("_UIApplicationDidEnterBackgroundNotification", did_enter_background),
    ("_UIApplicationWillEnterForegroundNotification", will_enter_foreground),
    ("_UIApplicationWillTerminateNotification", will_terminate),
    ("_UIApplicationDidFinishLaunchingNotification", did_finish_launching),
    ("_UIKeyboardWillShowNotification", keyboard_will_show),
    ("_UIKeyboardWillHideNotification", keyboard_will_hide),
    ("_UIKeyboardDidShowNotification", keyboard_did_show),
    ("_UIKeyboardDidHideNotification", keyboard_did_hide),
    ("_UIKeyboardFrameBeginUserInfoKey", kb_frame_begin),
    ("_UIKeyboardFrameEndUserInfoKey", kb_frame_end),
    ("_UIKeyboardBoundsUserInfoKey", kb_bounds),
    ("_UIKeyboardCenterBeginUserInfoKey", kb_center_begin),
    ("_UIKeyboardCenterEndUserInfoKey", kb_center_end),
    ("_UIKeyboardAnimationDurationUserInfoKey", kb_duration),
    ("_UIKeyboardAnimationCurveUserInfoKey", kb_curve),
    ("_UITextFieldTextDidChangeNotification", tf_did_change),
    ("_UITextFieldTextDidBeginEditingNotification", tf_did_begin),
    ("_UITextFieldTextDidEndEditingNotification", tf_did_end),
    ("_UITextViewTextDidChangeNotification", tv_did_change),
    ("_UITextViewTextDidBeginEditingNotification", tv_did_begin),
    ("_UITextViewTextDidEndEditingNotification", tv_did_end),
    ("_UIWindowDidBecomeHiddenNotification", window_hidden),
    ("_NSTextStorageWillProcessEditingNotification", storage_will_process),
    ("_NSTextStorageDidProcessEditingNotification", storage_did_process),
    ("_UIApplicationLaunchOptionsLocalNotificationKey", launch_local),
    ("_UIApplicationLaunchOptionsRemoteNotificationKey", launch_remote),
    ("_UILocalNotificationDefaultSoundName", default_sound),
    ("_UIBackgroundTaskInvalid", background_task_invalid),
    ("_UIWindowLevelStatusBar", window_level_status_bar),
    ("_UIScreenDidConnectNotification", screen_did_connect),
    ("_UIScreenDidDisconnectNotification", screen_did_disconnect),
    ("_UIScreenModeDidChangeNotification", screen_mode_did_change),
    ("_kCATransitionFade", ca_fade),
    ("_kCATransitionMoveIn", ca_move_in),
    ("_kCATransitionPush", ca_push),
    ("_kCATransitionReveal", ca_reveal),
    ("_kCATransitionFromLeft", ca_from_left),
    ("_kCATransitionFromRight", ca_from_right),
    ("_kCATransitionFromTop", ca_from_top),
    ("_kCATransitionFromBottom", ca_from_bottom),
    ("_kCATransition", ca_transition),
    ("_kCAOnOrderIn", ca_on_order_in),
    ("_kCAOnOrderOut", ca_on_order_out),
    ("_kCAAnimationDiscrete", ca_animation_discrete),
    ("_kCAAnimationLinear", ca_animation_linear),
    ("_kCAGradientLayerAxial", ca_gradient_axial),
    ("_UITransitionContextFromViewControllerKey", transition_from_vc),
    ("_UITransitionContextToViewControllerKey", transition_to_vc),
    ("_UITransitionContextFromViewKey", transition_from_view),
    ("_UITransitionContextToViewKey", transition_to_view),
    ("_UIMenuControllerWillShowMenuNotification", menu_will_show),
    ("_UIMenuControllerDidShowMenuNotification", menu_did_show),
    ("_UIMenuControllerWillHideMenuNotification", menu_will_hide),
    ("_UIMenuControllerDidHideMenuNotification", menu_did_hide),
    ("_UIApplicationLaunchOptionsLocationKey", launch_location),
    ("_UIDocumentStateChangedNotification", document_state_changed),
    ("_UICollectionElementKindSectionFooter", collection_section_footer),
    ("_UIPasteboardTypeListString", pasteboard_type_list_string),
    ("_UIScrollViewDecelerationRateNormal", scroll_deceleration_normal),
    ("_UIScrollViewDecelerationRateFast", scroll_deceleration_fast),
    ("_UIWindowLevelAlert", window_level_alert),
    ("_UILayoutFittingCompressedSize", layout_fitting_compressed),
    ("_UIViewNoIntrinsicMetric", no_intrinsic_metric),
    ("_UITableViewAutomaticDimension", table_automatic_dimension),
    ("_UIApplicationLaunchOptionsAnnotationKey", launch_annotation),
    ("_UIApplicationOpenURLOptionsAnnotationKey", open_url_annotation),
    ("_UIStateRestorationViewControllerStoryboardKey", restoration_storyboard),
    ("_UIApplicationOpenURLOptionsSourceApplicationKey", open_url_source_app),
    ("_UIPasteboardNameGeneral", pasteboard_general),
    ("_UIPasteboardNameFind", pasteboard_find),
    ("_UIFontTextStyleBody", font_style_body),
    ("_UIFontTextStyleHeadline", font_style_headline),
    ("_UIFontTextStyleSubheadline", font_style_subheadline),
    ("_UIFontTextStyleFootnote", font_style_footnote),
    ("_UIFontTextStyleCaption1", font_style_caption1),
    ("_UIFontTextStyleCaption2", font_style_caption2),
    ("_UIFontTextStyleCallout", font_style_callout),
    ("_UIFontTextStyleTitle1", font_style_title1),
    ("_UIFontTextStyleTitle2", font_style_title2),
    ("_UIFontTextStyleTitle3", font_style_title3),
    ("_UIFontTextStyleLargeTitle", font_style_large_title),
];

fn no_intrinsic_metric(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_f32(cell, -1.0);
    cell
}

fn table_automatic_dimension(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_f32(cell, table::AUTOMATIC_DIMENSION);
    cell
}

fn pasteboard_type_list_string(m: &mut Machine) -> GuestPtr {
    let items: Vec<Id> = ["public.utf8-plain-text", "public.text", "public.plain-text", "public.utf16-plain-text", "public.utf16-external-plain-text", "public.utf8-tab-separated-values-text"]
        .iter()
        .map(|t| crate::foundation::string::get_or_constant(m, t))
        .collect();
    let a = crate::foundation::array::new_array(m, &items);
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, a);
    cell
}

fn scroll_deceleration_normal(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_f32(cell, 0.998);
    cell
}

fn scroll_deceleration_fast(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_f32(cell, 0.99);
    cell
}

fn window_level_alert(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_f32(cell, 2000.0);
    cell
}

fn layout_fitting_compressed(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(8);
    m.mem_mut().write_f32(cell, 0.0);
    m.mem_mut().write_f32(cell + 4, 0.0);
    cell
}

fn background_task_invalid(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, 0);
    cell
}

fn window_level_status_bar(m: &mut Machine) -> GuestPtr {
    let cell = m.alloc_static(4);
    m.mem_mut().write_f32(cell, 1000.0);
    cell
}

pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[
    view::CLASSES,
    color::CLASSES,
    font::CLASSES,
    label::CLASSES,
    device::CLASSES,
    accelerometer::CLASSES,
    displaylink::CLASSES,
    pasteboard::CLASSES,
    spinner::CLASSES,
    webview::CLASSES,
    textkit::CLASSES,
    text_storage::CLASSES,
    layout_manager::CLASSES,
    alertview::CLASSES,
    application::CLASSES,
    framework_classes::CLASSES,
    foundation_classes::CLASSES,
    layout::CLASSES,
    containers::CLASSES,
    collection::CLASSES,
    sharing::CLASSES,
    screen::CLASSES,
    document::CLASSES,
    activity::CLASSES,
    quartz::CLASSES,
    searchbar::CLASSES,
    app::CLASSES,
    touch::CLASSES,
    image::CLASSES,
    imageview::CLASSES,
    nib::CLASSES,
    scroll::CLASSES,
    table::CLASSES,
    navigation::CLASSES,
    picker::CLASSES,
    datepicker::CLASSES,
    textinput::CLASSES,
    textrange::CLASSES,
    appearance::CLASSES,
    transition::CLASSES,
    layout_guide::CLASSES,
    refresh::CLASSES,
    menu::CLASSES,
    notifications::CLASSES,
    gesture::CLASSES,
    controls::CLASSES,
    popover::CLASSES,
    layer::CLASSES,
    layer_space::CLASSES,
    storyboard::CLASSES,
    storyboard::SEGUE_CLASSES,
    emitter::CLASSES,
    replicator::CLASSES,
    glkit::CLASSES,
    alertcontroller::CLASSES,
    coordinate_space::CLASSES,
    traits::CLASSES,
    header_footer::CLASSES,
];

fn ui_rect_fill(m: &mut Machine) {
    let (r,): (geometry::Rect,) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx != NIL {
        crate::frameworks::cg::fill_rect_current(m, ctx, r);
    }
}

fn ui_rect_frame(m: &mut Machine) {
    let (r,): (geometry::Rect,) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let side = (r.h - 2.0).max(0.0);
    for edge in [
        Rect::new(r.x, r.y, r.w, 1.0f32.min(r.h)),
        Rect::new(r.x, r.y + r.h - 1.0, r.w, 1.0f32.min(r.h)),
        Rect::new(r.x, r.y + 1.0, 1.0f32.min(r.w), side),
        Rect::new(r.x + r.w - 1.0, r.y + 1.0, 1.0f32.min(r.w), side),
    ] {
        if edge.w > 0.0 && edge.h > 0.0 {
            crate::frameworks::cg::fill_rect_current(m, ctx, edge);
        }
    }
}

fn ui_rect_clip(m: &mut Machine) {
    let (r,): (geometry::Rect,) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx != NIL {
        crate::frameworks::cg::clip_context_to_rect(m, ctx, r);
    }
}

fn ui_rect_fill_using_blend_mode(m: &mut Machine) {
    let (r, mode): (geometry::Rect, i32) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let old = crate::frameworks::cg::replace_blend_mode(m, ctx, mode);
    crate::frameworks::cg::fill_rect_current(m, ctx, r);
    crate::frameworks::cg::replace_blend_mode(m, ctx, old);
}

pub fn linked_sdk_version(m: &Machine) -> (u32, u32) {
    let parse = |v: &str| -> Option<(u32, u32)> {
        let mut it = v.split('.');
        let major = it.next()?.parse().ok()?;
        let minor = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        Some((major, minor))
    };
    let from_sdk = m.bundle.string("DTSDKName").and_then(|n| parse(n.trim_start_matches(|c: char| c.is_ascii_alphabetic())));
    from_sdk.or_else(|| m.bundle.string("MinimumOSVersion").and_then(parse)).unwrap_or((u32::MAX, 0))
}

pub fn linked_sdk_major(m: &Machine) -> u32 {
    linked_sdk_version(m).0
}

pub fn ext<T: Default + 'static + serde::Serialize + serde::de::DeserializeOwned>(m: &mut Machine, id: Id) -> &mut T {
    m.fw
        .uikit
        .ext
        .entry((id, std::any::TypeId::of::<T>()))
        .or_insert_with(|| crate::savestate::HostBox::new(T::default()))
        .downcast_mut::<T>()
        .expect("ext type")
}

pub fn ext_get_mut<T: 'static>(m: &mut Machine, id: Id) -> Option<&mut T> {
    m.fw.uikit.ext.get_mut(&(id, std::any::TypeId::of::<T>())).and_then(|b| b.downcast_mut::<T>())
}

pub fn ext_get<T: 'static>(m: &Machine, id: Id) -> Option<&T> {
    m.fw.uikit.ext.get(&(id, std::any::TypeId::of::<T>())).and_then(|b| b.downcast_ref::<T>())
}

pub fn ext_take<T: 'static>(m: &mut Machine, id: Id) -> Option<T> {
    m.fw.uikit.ext.remove(&(id, std::any::TypeId::of::<T>())).and_then(|b| b.take::<T>().ok())
}

pub fn ext_forget(m: &mut Machine, id: Id) {
    m.fw.uikit.ext.retain(|(k, _), _| *k != id);
}

pub fn is_landscape(m: &Machine) -> bool {
    orientation::is_landscape(m.fw.uikit.device_orientation)
}

pub fn set_device_orientation(m: &mut Machine, o: i32) {
    if m.fw.uikit.device_orientation == o {
        return;
    }
    m.fw.uikit.device_orientation = o;
    let (dw, dh) = display_size(m);
    let s = screen_scale();
    let (w, h) = ((dw * s) as u32, (dh * s) as u32);
    let Some(host) = m.fw.uikit.host.as_mut() else {
        return;
    };
    host.set_size(w, h);
    if host.showing_splash() {
        launch::show(m, o, w, h);
    }
}

pub fn display_size(m: &Machine) -> (f32, f32) {
    display_size_in(m.fw.uikit.device_orientation)
}

pub fn display_size_in(device_orientation: i32) -> (f32, f32) {
    let b = screen_bounds();
    if orientation::is_landscape(device_orientation) {
        (b.h, b.w)
    } else {
        (b.w, b.h)
    }
}

pub fn screen_to_display(m: &Machine, x: f32, y: f32) -> (f32, f32) {
    let b = screen_bounds();
    match m.fw.uikit.device_orientation {
        3 => (y, b.w - x),
        4 => (b.h - y, x),
        2 => (b.w - x, b.h - y),
        _ => (x, y),
    }
}

pub fn display_to_screen(m: &Machine, x: f32, y: f32) -> (f32, f32) {
    let b = screen_bounds();
    match m.fw.uikit.device_orientation {
        3 => (b.w - y, x),
        4 => (y, b.h - x),
        2 => (b.w - x, b.h - y),
        _ => (x, y),
    }
}

pub fn orientation_angle(o: i32) -> f32 {
    match o {
        3 => std::f32::consts::FRAC_PI_2,
        4 => -std::f32::consts::FRAC_PI_2,
        2 => std::f32::consts::PI,
        _ => 0.0,
    }
}

pub const CATEGORIES: &[objc::CategoryTemplate] = &[
    objc::CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: controller::METHODS },
    objc::CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: textinput::VIEW_CATEGORY },
    objc::CategoryTemplate { class: "CALayer", class_methods: layer::CLASS_METHODS, instance_methods: layer::METHODS },
    objc::CategoryTemplate { class: "CAEAGLLayer", class_methods: &[], instance_methods: layer::EAGL_METHODS },
    objc::CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: storyboard::VC_METHODS },
    objc::CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: storyboard::SEGUE_VC_METHODS },
    objc::CategoryTemplate { class: "UINavigationController", class_methods: &[], instance_methods: storyboard::SEGUE_NAV_METHODS },
    objc::CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: sharing::VIEW_METHODS },
];

pub fn game_framebuffer(m: &mut Machine) -> u32 {
    m.fw.uikit.host.as_mut().map(|h| h.game_framebuffer()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{device_for_bundle, is_universal, prefer_device, Device};

    fn info(families: &[u64]) -> plist::Dictionary {
        let mut d = plist::Dictionary::new();
        d.insert("UIDeviceFamily".into(), plist::Value::Array(families.iter().map(|f| plist::Value::Integer((*f).into())).collect()));
        d
    }

    #[test]
    fn a_device_preference_only_applies_to_universal_apps() {
        let phone = info(&[1]);
        let pad = info(&[2]);
        let both = info(&[1, 2]);
        assert!(is_universal(&both) && !is_universal(&phone) && !is_universal(&pad));
        assert_eq!(device_for_bundle(&both), Device::IPad);
        prefer_device(Some(Device::IPhone4S));
        assert_eq!(device_for_bundle(&both), Device::IPhone4S);
        assert_eq!(device_for_bundle(&pad), Device::IPad);
        prefer_device(Some(Device::IPad));
        assert_eq!(device_for_bundle(&phone), Device::IPhone4S);
        assert_eq!(device_for_bundle(&both), Device::IPad);
        prefer_device(None);
        assert_eq!(device_for_bundle(&both), Device::IPad);
    }
}

use crate::foundation::runloop::call_block_later;
use crate::foundation::string::new_autoreleased;
use crate::libc::blocks::copy_block;
use crate::objc::{self, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::{ext, ext_get, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct GkVcData {
    delegate: Id,
    category: Id,
    time_scope: i32,
    view_state: i32,
    #[serde(default)]
    hide_existing: bool,
}

fn nav_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UINavigationController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn not_signed_in(m: &mut Machine) -> Id {
    crate::foundation::error::new_error(m, "GKErrorDomain", 6, "The requested operation could not be completed because local player has not been authenticated.")
}

fn desc_load_all(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    if handler == 0 {
        return;
    }
    let b = copy_block(m, handler);
    let e = not_signed_in(m);
    let e = objc::retain(m, e);
    call_block_later(m, b, &[NIL, e]);
}

fn desc_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn desc_zero(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(0);
}

fn desc_load_image(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    if handler == 0 {
        return;
    }
    let b = copy_block(m, handler);
    let e = not_signed_in(m);
    let e = objc::retain(m, e);
    call_block_later(m, b, &[NIL, e]);
}

fn unavailable_root(m: &mut Machine, owner: Id, title: &str) -> Id {
    let vc = msg_class(m, "UIViewController", "alloc", &[]);
    let vc = msg(m, vc, "init", &[]);
    let b = crate::uikit::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let bg = msg_class(m, "UIColor", "groupTableViewBackgroundColor", &[]);
    msg(m, v, "setBackgroundColor:", &[bg]);
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[20f32.to_bits(), 120f32.to_bits(), (b.w - 40.0).to_bits(), 120f32.to_bits()]);
    let text = new_autoreleased(m, "Game Center Unavailable\nPlayer is not signed in");
    msg(m, l, "setText:", &[text]);
    msg(m, l, "setNumberOfLines:", &[0]);
    msg(m, l, "setTextAlignment:", &[1]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    msg(m, v, "addSubview:", &[l]);
    objc::release(m, l);
    msg(m, vc, "setView:", &[v]);
    objc::release(m, v);
    let t = new_autoreleased(m, title);
    msg(m, vc, "setTitle:", &[t]);
    let done = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let s = objc::sel(m, "_appemulonDone:");
    let done = msg(m, done, "initWithBarButtonSystemItem:target:action:", &[0, owner, s]);
    let item = msg(m, vc, "navigationItem", &[]);
    msg(m, item, "setRightBarButtonItem:", &[done]);
    objc::release(m, done);
    vc
}

fn achievements_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let root = unavailable_root(m, this, "Achievements");
    let r = nav_super(m, this, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r != NIL {
        ext::<GkVcData>(m, r);
    }
    m.ret_u32(r);
}

fn leaderboard_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let root = unavailable_root(m, this, "Leaderboards");
    let r = nav_super(m, this, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r != NIL {
        ext::<GkVcData>(m, r);
    }
    m.ret_u32(r);
}

fn vc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<GkVcData>(m, this).delegate;
    m.ret_u32(r);
}

fn vc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<GkVcData>(m, this).delegate = d;
}

fn vc_category(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<GkVcData>(m, this).category;
    m.ret_u32(r);
}

fn vc_set_category(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = if c == NIL { NIL } else { msg(m, c, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<GkVcData>(m, this).category, c);
    objc::release(m, old);
}

fn vc_time_scope(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<GkVcData>(m, this).time_scope;
    m.ret_i32(r);
}

fn vc_set_time_scope(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    ext::<GkVcData>(m, this).time_scope = v;
}

fn done(m: &mut Machine, this: Id, sel: &str) {
    let d = ext_get::<GkVcData>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if d != NIL && objc::responds_to(m, d, sel) {
        msg(m, d, sel, &[this]);
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn achievements_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    done(m, this, "achievementViewControllerDidFinish:");
}

fn leaderboard_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    done(m, this, "leaderboardViewControllerDidFinish:");
}

fn game_center_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let root = unavailable_root(m, this, "Game Center");
    let r = nav_super(m, this, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r != NIL {
        ext::<GkVcData>(m, r);
    }
    m.ret_u32(r);
}

fn vc_view_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<GkVcData>(m, this).view_state;
    m.ret_i32(r);
}

fn vc_set_view_state(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    ext::<GkVcData>(m, this).view_state = v;
}

fn game_center_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    done(m, this, "gameCenterViewControllerDidFinish:");
}

fn friend_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let root = unavailable_root(m, this, "Friend Request");
    let r = nav_super(m, this, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r != NIL {
        ext::<GkVcData>(m, r);
    }
    m.ret_u32(r);
}

fn friend_ignore_arg(m: &mut Machine) {
    let (_this, _sel, _arg): (Id, Sel, Id) = m.args();
}

fn friend_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    done(m, this, "friendRequestComposeViewControllerDidFinish:");
}

fn turn_matchmaker_init(m: &mut Machine) {
    let (this, _sel, _request): (Id, Sel, Id) = m.args();
    let root = unavailable_root(m, this, "Game Center");
    let r = nav_super(m, this, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r != NIL {
        ext::<GkVcData>(m, r);
    }
    m.ret_u32(r);
}

fn turn_show_existing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !ext::<GkVcData>(m, this).hide_existing;
    m.ret_bool(r);
}

fn turn_set_show_existing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<GkVcData>(m, this).hide_existing = !v;
}

fn turn_matchmaker_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    done(m, this, "turnBasedMatchmakerViewControllerWasCancelled:");
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ChallengeComposeData {
    handler: GuestPtr,
}

pub fn challenge_compose_controller(m: &mut Machine, handler: GuestPtr) -> Id {
    let vc = msg_class(m, "GKChallengeComposeController", "alloc", &[]);
    let root = unavailable_root(m, vc, "Challenge");
    let r = nav_super(m, vc, "initWithRootViewController:", &[root]);
    objc::release(m, root);
    if r == NIL {
        return NIL;
    }
    let h = if handler == 0 { 0 } else { copy_block(m, handler) };
    ext::<ChallengeComposeData>(m, r).handler = h;
    objc::autorelease(m, r)
}

fn challenge_compose_done(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let h = ext_get::<ChallengeComposeData>(m, this).map(|d| d.handler).unwrap_or(0);
    if h != 0 {
        call_block_later(m, h, &[this, 0, NIL]);
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn challenge_compose_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ChallengeComposeData>(m, this) {
        if d.handler != 0 {
            crate::libc::blocks::release_block(m, d.handler);
        }
    }
    nav_super(m, this, "dealloc", &[]);
}

fn vc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<GkVcData>(m, this) {
        objc::release(m, d.category);
    }
    nav_super(m, this, "dealloc", &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct BannerData {
    view: Id,
    handler: GuestPtr,
}

const BANNER_SECONDS: f64 = 3.0;

fn banner_label(m: &mut Machine, parent: Id, text: Id, y: f32, w: f32, style: (f32, bool), color: &str) {
    let (size, bold) = style;
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[12f32.to_bits(), y.to_bits(), (w - 24.0).to_bits(), 20f32.to_bits()]);
    msg(m, l, "setText:", &[text]);
    let font = msg_class(m, "UIFont", if bold { "boldSystemFontOfSize:" } else { "systemFontOfSize:" }, &[size.to_bits()]);
    msg(m, l, "setFont:", &[font]);
    let c = msg_class(m, "UIColor", color, &[]);
    msg(m, l, "setTextColor:", &[c]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    msg(m, parent, "addSubview:", &[l]);
    objc::release(m, l);
}

fn show_banner(m: &mut Machine, cls: Class, title: Id, message: Id, seconds: f64, handler: GuestPtr) {
    let b = crate::uikit::screen_bounds();
    let w = b.w - 16.0;
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[8f32.to_bits(), 24f32.to_bits(), w.to_bits(), 56f32.to_bits()]);
    let bg = msg_class(m, "UIColor", "colorWithWhite:alpha:", &[0.12f32.to_bits(), 0.92f32.to_bits()]);
    msg(m, v, "setBackgroundColor:", &[bg]);
    let layer = msg(m, v, "layer", &[]);
    msg(m, layer, "setCornerRadius:", &[10f32.to_bits()]);
    banner_label(m, v, title, 8.0, w, (15.0, true), "whiteColor");
    banner_label(m, v, message, 28.0, w, (13.0, false), "lightGrayColor");
    let app = msg_class(m, "UIApplication", "sharedApplication", &[]);
    let win = msg(m, app, "keyWindow", &[]);
    if win != NIL {
        msg(m, win, "addSubview:", &[v]);
    }
    let handler = if handler == 0 { 0 } else { copy_block(m, handler) };
    let banner = objc::alloc_object(m, cls);
    m.objc.set_host(banner, BannerData { view: v, handler });
    let s = objc::sel(m, "_appemulonDismiss:");
    let delay = if seconds > 0.0 { seconds } else { BANNER_SECONDS };
    crate::foundation::runloop::schedule_perform(m, banner, s, NIL, delay);
    objc::release(m, banner);
}

fn banner_show(m: &mut Machine) {
    let (cls, _sel, title, message, handler): (Class, Sel, Id, Id, GuestPtr) = m.args();
    show_banner(m, cls, title, message, BANNER_SECONDS, handler);
}

fn banner_show_duration(m: &mut Machine) {
    let (cls, _sel, title, message, seconds, handler): (Class, Sel, Id, Id, f64, GuestPtr) = m.args();
    show_banner(m, cls, title, message, seconds, handler);
}

fn banner_dismiss(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let Some(d) = m.objc.host_mut::<BannerData>(this).map(std::mem::take) else { return };
    if d.view != NIL {
        msg(m, d.view, "removeFromSuperview", &[]);
        objc::release(m, d.view);
    }
    if d.handler != 0 {
        crate::foundation::runloop::call_block_later_raw(m, d.handler, &[], &[]);
        crate::libc::blocks::release_block(m, d.handler);
    }
}

fn banner_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<BannerData>(this).map(std::mem::take) {
        objc::release(m, d.view);
        if d.handler != 0 {
            crate::libc::blocks::release_block(m, d.handler);
        }
    }
    objc::free_object(m, this);
}

const PICKER_ONLINE: u32 = 1;
const PICKER_NEARBY: u32 = 2;
const PEER_AVAILABLE: u32 = 0;
const PEER_CONNECTED: u32 = 2;
const PEER_CONNECTING: u32 = 4;
const SESSION_MODE_PEER: u32 = 2;
const PICKER_REFRESH_SECONDS: f64 = 1.0;
const PICKER_CONNECT_TIMEOUT: f64 = 30.0;
const TOUCH_UP_INSIDE: u32 = 1 << 6;
const PANEL_W: f32 = 284.0;
const PANEL_INSET: f32 = 12.0;
const ROW_H: f32 = 40.0;
const LIST_H: f32 = 124.0;

#[derive(Default, Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
enum PickerStage {
    #[default]
    Hidden,
    ChoosingType,
    WaitingForApp,
    Nearby,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PeerPickerData {
    delegate: Id,
    mask: u32,
    stage: PickerStage,
    session: Id,
    overlay: Id,
    list: Id,
    status: Id,
    spinner: Id,
    peers: Vec<Id>,
    rows: Vec<Id>,
    connecting: Id,
}

impl Default for PeerPickerData {
    fn default() -> Self {
        PeerPickerData { delegate: NIL, mask: PICKER_NEARBY, stage: PickerStage::Hidden, session: NIL, overlay: NIL, list: NIL, status: NIL, spinner: NIL, peers: Vec::new(), rows: Vec::new(), connecting: NIL }
    }
}

fn picker(m: &mut Machine, this: Id) -> &mut PeerPickerData {
    ext::<PeerPickerData>(m, this)
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> [u32; 4] {
    [x.to_bits(), y.to_bits(), w.to_bits(), h.to_bits()]
}

fn rgba(m: &mut Machine, r: f32, g: f32, b: f32, a: f32) -> Id {
    msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[r.to_bits(), g.to_bits(), b.to_bits(), a.to_bits()])
}

fn new_view(m: &mut Machine, parent: Id, frame: [u32; 4], color: Id) -> Id {
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &frame);
    msg(m, v, "setBackgroundColor:", &[color]);
    msg(m, parent, "addSubview:", &[v]);
    objc::release(m, v);
    v
}

fn new_label(m: &mut Machine, parent: Id, frame: [u32; 4], text: &str, style: (f32, bool), color: Id, align: u32) -> Id {
    let (size, bold) = style;
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &frame);
    let s = new_autoreleased(m, text);
    msg(m, l, "setText:", &[s]);
    let font = msg_class(m, "UIFont", if bold { "boldSystemFontOfSize:" } else { "systemFontOfSize:" }, &[size.to_bits()]);
    msg(m, l, "setFont:", &[font]);
    msg(m, l, "setTextColor:", &[color]);
    msg(m, l, "setTextAlignment:", &[align]);
    msg(m, l, "setNumberOfLines:", &[2]);
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    msg(m, parent, "addSubview:", &[l]);
    objc::release(m, l);
    l
}

fn panel_button(m: &mut Machine, parent: Id, target: Id, y: f32, title: &str, action: &str, tag: u32) -> Id {
    let b = msg_class(m, "UIButton", "buttonWithType:", &[0]);
    msg(m, b, "setFrame:", &rect(PANEL_INSET, y, PANEL_W - 2.0 * PANEL_INSET, 40.0));
    let bg = rgba(m, 0.22, 0.32, 0.56, 1.0);
    msg(m, b, "setBackgroundColor:", &[bg]);
    let layer = msg(m, b, "layer", &[]);
    msg(m, layer, "setCornerRadius:", &[7f32.to_bits()]);
    msg(m, layer, "setBorderWidth:", &[1f32.to_bits()]);
    let edge = rgba(m, 0.75, 0.8, 0.9, 1.0);
    let edge = msg(m, edge, "CGColor", &[]);
    msg(m, layer, "setBorderColor:", &[edge]);
    let t = new_autoreleased(m, title);
    msg(m, b, "setTitle:forState:", &[t, 0]);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, b, "setTitleColor:forState:", &[white, 0]);
    let label = msg(m, b, "titleLabel", &[]);
    let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[17f32.to_bits()]);
    msg(m, label, "setFont:", &[font]);
    msg(m, b, "setTag:", &[tag]);
    let s = objc::sel(m, action);
    msg(m, b, "addTarget:action:forControlEvents:", &[target, s, TOUCH_UP_INSIDE]);
    msg(m, parent, "addSubview:", &[b]);
    b
}

fn host_window(m: &Machine) -> Id {
    let key = m.fw.uikit.key_window;
    if key != NIL {
        return key;
    }
    m.fw.uikit.windows.last().copied().unwrap_or(NIL)
}

fn build_overlay(m: &mut Machine, panel_h: f32, title: &str) -> (Id, Id) {
    let b = crate::uikit::screen_bounds();
    let orientation = m.fw.uikit.status_bar_orientation;
    let (w, h) = if crate::uikit::orientation::is_landscape(orientation) { (b.h, b.w) } else { (b.w, b.h) };
    let dim = rgba(m, 0.0, 0.0, 0.0, 0.45);
    let overlay = msg_class(m, "UIView", "alloc", &[]);
    let overlay = msg(m, overlay, "initWithFrame:", &rect(0.0, 0.0, w, h));
    msg(m, overlay, "setBackgroundColor:", &[dim]);
    msg(m, overlay, "setCenter:", &[(b.w / 2.0).to_bits(), (b.h / 2.0).to_bits()]);
    let (sin, cos) = crate::uikit::orientation_angle(orientation).sin_cos();
    msg(m, overlay, "setTransform:", &[cos.to_bits(), sin.to_bits(), (-sin).to_bits(), cos.to_bits(), 0, 0]);
    let fill = rgba(m, 0.05, 0.12, 0.32, 0.92);
    let panel = new_view(m, overlay, rect(((w - PANEL_W) / 2.0).floor(), ((h - panel_h) / 2.0).floor(), PANEL_W, panel_h), fill);
    let layer = msg(m, panel, "layer", &[]);
    msg(m, layer, "setCornerRadius:", &[10f32.to_bits()]);
    msg(m, layer, "setBorderWidth:", &[2f32.to_bits()]);
    let edge = rgba(m, 0.85, 0.88, 0.95, 1.0);
    let edge = msg(m, edge, "CGColor", &[]);
    msg(m, layer, "setBorderColor:", &[edge]);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    new_label(m, panel, rect(PANEL_INSET, 10.0, PANEL_W - 2.0 * PANEL_INSET, 26.0), title, (18.0, true), white, 1);
    (overlay, panel)
}

fn present_overlay(m: &mut Machine, this: Id, overlay: Id) {
    let old = std::mem::replace(&mut picker(m, this).overlay, overlay);
    if old != NIL {
        msg(m, old, "removeFromSuperview", &[]);
        objc::release(m, old);
    }
    let win = host_window(m);
    if win != NIL {
        msg(m, win, "addSubview:", &[overlay]);
    }
}

fn device_plural() -> &'static str {
    match crate::uikit::device_model() {
        "iPad" => "iPads",
        _ => "iPhones",
    }
}

fn picker_init(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, sel]).0;
    if r != NIL {
        picker(m, r);
    }
    m.ret_u32(r);
}

fn picker_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).delegate;
    m.ret_u32(r);
}

fn picker_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    picker(m, this).delegate = d;
}

fn picker_mask(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).mask;
    m.ret_u32(r);
}

fn picker_set_mask(m: &mut Machine) {
    let (this, _sel, mask): (Id, Sel, u32) = m.args();
    picker(m, this).mask = mask;
}

fn picker_is_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).stage != PickerStage::Hidden;
    m.ret_bool(r);
}

fn tell_delegate(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> Option<u32> {
    let d = picker(m, this).delegate;
    if d == NIL || !objc::responds_to(m, d, sel) {
        return None;
    }
    let mut all = vec![this];
    all.extend_from_slice(args);
    Some(msg(m, d, sel, &all))
}

fn picker_show(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if picker(m, this).stage != PickerStage::Hidden {
        return;
    }
    objc::retain(m, this);
    let mask = picker(m, this).mask;
    if mask & PICKER_ONLINE != 0 && mask & PICKER_NEARBY != 0 {
        show_type_choice(m, this);
    } else if mask & PICKER_ONLINE != 0 {
        picker(m, this).stage = PickerStage::WaitingForApp;
        tell_delegate(m, this, "peerPickerController:didSelectConnectionType:", &[PICKER_ONLINE]);
    } else {
        start_nearby(m, this);
    }
}

fn show_type_choice(m: &mut Machine, this: Id) {
    picker(m, this).stage = PickerStage::ChoosingType;
    let (overlay, panel) = build_overlay(m, 196.0, "Choose Connection Type");
    panel_button(m, panel, this, 46.0, "Online", "_appemulonChooseType:", PICKER_ONLINE);
    panel_button(m, panel, this, 94.0, "Nearby", "_appemulonChooseType:", PICKER_NEARBY);
    panel_button(m, panel, this, 144.0, "Cancel", "_appemulonCancel:", 0);
    present_overlay(m, this, overlay);
}

fn picker_choose_type(m: &mut Machine) {
    let (this, _sel, sender): (Id, Sel, Id) = m.args();
    if picker(m, this).stage != PickerStage::ChoosingType {
        return;
    }
    let kind = msg(m, sender, "tag", &[]);
    objc::retain(m, this);
    if kind == PICKER_ONLINE {
        picker(m, this).stage = PickerStage::WaitingForApp;
        tell_delegate(m, this, "peerPickerController:didSelectConnectionType:", &[PICKER_ONLINE]);
    } else {
        tell_delegate(m, this, "peerPickerController:didSelectConnectionType:", &[PICKER_NEARBY]);
        if picker(m, this).stage == PickerStage::ChoosingType {
            start_nearby(m, this);
        }
    }
    objc::release(m, this);
}

fn start_nearby(m: &mut Machine, this: Id) {
    picker(m, this).stage = PickerStage::Nearby;
    let provided = tell_delegate(m, this, "peerPickerController:sessionForConnectionType:", &[PICKER_NEARBY]).unwrap_or(NIL);
    if picker(m, this).stage != PickerStage::Nearby {
        return;
    }
    let session = if provided != NIL {
        objc::retain(m, provided)
    } else {
        let s = msg_class(m, "GKSession", "alloc", &[]);
        msg(m, s, "initWithSessionID:displayName:sessionMode:", &[NIL, NIL, SESSION_MODE_PEER])
    };
    let old = std::mem::replace(&mut picker(m, this).session, session);
    objc::release(m, old);
    if session != NIL {
        msg(m, session, "setAvailable:", &[1]);
    }
    let title = format!("Choose an {}", crate::uikit::device_model());
    let (overlay, panel) = build_overlay(m, 226.0, &title);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    let list = new_view(m, panel, rect(PANEL_INSET, 44.0, PANEL_W - 2.0 * PANEL_INSET, LIST_H), white);
    msg(m, list, "setClipsToBounds:", &[1]);
    let layer = msg(m, list, "layer", &[]);
    msg(m, layer, "setCornerRadius:", &[6f32.to_bits()]);
    let spinner = msg_class(m, "UIActivityIndicatorView", "alloc", &[]);
    let spinner = msg(m, spinner, "initWithActivityIndicatorStyle:", &[2]);
    msg(m, list, "addSubview:", &[spinner]);
    objc::release(m, spinner);
    msg(m, spinner, "startAnimating", &[]);
    let gray = msg_class(m, "UIColor", "darkGrayColor", &[]);
    let text = format!("Searching for available {}…", device_plural());
    let status = new_label(m, list, rect(40.0, 0.0, PANEL_W - 2.0 * PANEL_INSET - 48.0, ROW_H), &text, (14.0, false), gray, 0);
    panel_button(m, panel, this, 178.0, "Cancel", "_appemulonCancel:", 0);
    {
        let d = picker(m, this);
        d.list = list;
        d.status = status;
        d.spinner = spinner;
        d.peers.clear();
        d.rows.clear();
        d.connecting = NIL;
    }
    layout_rows(m, this);
    present_overlay(m, this, overlay);
    let s = objc::sel(m, "_appemulonRefresh:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, PICKER_REFRESH_SECONDS);
}

fn layout_rows(m: &mut Machine, this: Id) {
    let (rows, status, spinner) = {
        let d = picker(m, this);
        (d.rows.clone(), d.status, d.spinner)
    };
    let y = rows.len() as f32 * ROW_H;
    if spinner != NIL {
        msg(m, spinner, "setCenter:", &[22f32.to_bits(), (y + ROW_H / 2.0).to_bits()]);
    }
    if status != NIL {
        msg(m, status, "setFrame:", &rect(40.0, y, PANEL_W - 2.0 * PANEL_INSET - 48.0, ROW_H));
    }
}

fn peers_in_state(m: &mut Machine, session: Id, state: u32) -> Vec<Id> {
    if session == NIL {
        return Vec::new();
    }
    let list = msg(m, session, "peersWithConnectionState:", &[state]);
    if list == NIL {
        return Vec::new();
    }
    let n = msg(m, list, "count", &[]);
    (0..n).map(|i| msg(m, list, "objectAtIndex:", &[i])).collect()
}

fn contains_peer(m: &mut Machine, list: &[Id], peer: Id) -> bool {
    list.iter().any(|p| crate::foundation::util::obj_equal(m, *p, peer))
}

fn picker_refresh(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    if picker(m, this).stage != PickerStage::Nearby {
        return;
    }
    let (session, connecting) = {
        let d = picker(m, this);
        (d.session, d.connecting)
    };
    if connecting != NIL {
        let connected = peers_in_state(m, session, PEER_CONNECTED);
        if contains_peer(m, &connected, connecting) {
            picker(m, this).connecting = NIL;
            objc::retain(m, this);
            tell_delegate(m, this, "peerPickerController:didConnectPeer:toSession:", &[connecting, session]);
            objc::release(m, connecting);
            let still = picker(m, this).stage == PickerStage::Nearby;
            objc::release(m, this);
            if still {
                schedule_refresh(m, this);
            }
            return;
        }
        let pending = peers_in_state(m, session, PEER_CONNECTING);
        if !contains_peer(m, &pending, connecting) {
            picker(m, this).connecting = NIL;
            objc::release(m, connecting);
            set_status(m, this, &format!("Searching for available {}…", device_plural()));
        }
    }
    let available = peers_in_state(m, session, PEER_AVAILABLE);
    let known = picker(m, this).peers.clone();
    let same = available.len() == known.len() && available.iter().zip(known.iter()).all(|(a, b)| crate::foundation::util::obj_equal(m, *a, *b));
    if !same {
        rebuild_rows(m, this, session, &available);
    }
    schedule_refresh(m, this);
}

fn schedule_refresh(m: &mut Machine, this: Id) {
    let s = objc::sel(m, "_appemulonRefresh:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, PICKER_REFRESH_SECONDS);
}

fn set_status(m: &mut Machine, this: Id, text: &str) {
    let status = picker(m, this).status;
    if status != NIL {
        let s = new_autoreleased(m, text);
        msg(m, status, "setText:", &[s]);
    }
}

fn rebuild_rows(m: &mut Machine, this: Id, session: Id, available: &[Id]) {
    let (old_rows, old_peers, list) = {
        let d = picker(m, this);
        (std::mem::take(&mut d.rows), std::mem::take(&mut d.peers), d.list)
    };
    for r in old_rows {
        msg(m, r, "removeFromSuperview", &[]);
    }
    crate::foundation::util::release_all(m, &old_peers);
    let black = msg_class(m, "UIColor", "blackColor", &[]);
    let sep = rgba(m, 0.85, 0.85, 0.87, 1.0);
    let mut rows = Vec::new();
    let mut peers = Vec::new();
    for (i, peer) in available.iter().enumerate() {
        let name = msg(m, session, "displayNameForPeer:", &[*peer]);
        let b = msg_class(m, "UIButton", "buttonWithType:", &[0]);
        msg(m, b, "setFrame:", &rect(0.0, i as f32 * ROW_H, PANEL_W - 2.0 * PANEL_INSET, ROW_H));
        let title = if name != NIL { name } else { *peer };
        msg(m, b, "setTitle:forState:", &[title, 0]);
        msg(m, b, "setTitleColor:forState:", &[black, 0]);
        msg(m, b, "setContentHorizontalAlignment:", &[1]);
        msg(m, b, "setContentEdgeInsets:", &[0, 14f32.to_bits(), 0, 0]);
        msg(m, b, "setTag:", &[i as u32]);
        let s = objc::sel(m, "_appemulonPick:");
        msg(m, b, "addTarget:action:forControlEvents:", &[this, s, TOUCH_UP_INSIDE]);
        new_view(m, b, rect(0.0, ROW_H - 1.0, PANEL_W - 2.0 * PANEL_INSET, 1.0), sep);
        msg(m, list, "addSubview:", &[b]);
        rows.push(b);
        peers.push(objc::retain(m, *peer));
    }
    {
        let d = picker(m, this);
        d.rows = rows;
        d.peers = peers;
    }
    layout_rows(m, this);
}

fn picker_pick(m: &mut Machine) {
    let (this, _sel, sender): (Id, Sel, Id) = m.args();
    if picker(m, this).stage != PickerStage::Nearby || picker(m, this).connecting != NIL {
        return;
    }
    let index = msg(m, sender, "tag", &[]) as usize;
    let Some(peer) = picker(m, this).peers.get(index).copied() else { return };
    let session = picker(m, this).session;
    let peer = objc::retain(m, peer);
    picker(m, this).connecting = peer;
    let name = msg(m, session, "displayNameForPeer:", &[peer]);
    let name = if name == NIL { String::new() } else { crate::foundation::string::to_rust(m, name) };
    set_status(m, this, &format!("Waiting for {name}…"));
    msg(m, session, "connectToPeer:withTimeout:", &[peer, PICKER_CONNECT_TIMEOUT.to_bits() as u32, (PICKER_CONNECT_TIMEOUT.to_bits() >> 32) as u32]);
}

fn hide(m: &mut Machine, this: Id) {
    if picker(m, this).stage == PickerStage::Hidden {
        return;
    }
    let s = objc::sel(m, "_appemulonRefresh:");
    crate::foundation::runloop::cancel_perform(m, this, Some((s, NIL)));
    let (overlay, session, peers, connecting) = {
        let d = picker(m, this);
        d.stage = PickerStage::Hidden;
        d.rows.clear();
        d.list = NIL;
        d.status = NIL;
        d.spinner = NIL;
        (std::mem::take(&mut d.overlay), std::mem::take(&mut d.session), std::mem::take(&mut d.peers), std::mem::take(&mut d.connecting))
    };
    if overlay != NIL {
        msg(m, overlay, "removeFromSuperview", &[]);
        objc::release(m, overlay);
    }
    if connecting != NIL {
        msg(m, session, "cancelConnectToPeer:", &[connecting]);
        objc::release(m, connecting);
    }
    crate::foundation::util::release_all(m, &peers);
    objc::release(m, session);
    objc::release(m, this);
}

fn picker_cancel(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    if picker(m, this).stage == PickerStage::Hidden {
        return;
    }
    objc::retain(m, this);
    hide(m, this);
    tell_delegate(m, this, "peerPickerControllerDidCancel:", &[]);
    objc::release(m, this);
}

fn picker_dismiss(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    hide(m, this);
}

fn picker_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PeerPickerData>(m, this) {
        if d.overlay != NIL {
            msg(m, d.overlay, "removeFromSuperview", &[]);
        }
        let mut objs = vec![d.overlay, d.session, d.connecting];
        objs.extend(d.peers);
        crate::foundation::util::release_all(m, &objs);
    }
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    objc::call_imp(m, imp, &[this, sel]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GKNotificationBanner",
        superclass: Some("NSObject"),
        class_methods: &[("showBannerWithTitle:message:completionHandler:", banner_show), ("showBannerWithTitle:message:duration:completionHandler:", banner_show_duration)],
        instance_methods: &[("_appemulonDismiss:", banner_dismiss), ("dealloc", banner_dealloc)],
    },
    ClassTemplate {
        name: "GKAchievementDescription",
        superclass: Some("NSObject"),
        class_methods: &[("loadAchievementDescriptionsWithCompletionHandler:", desc_load_all)],
        instance_methods: &[
            ("identifier", desc_nil),
            ("title", desc_nil),
            ("achievedDescription", desc_nil),
            ("unachievedDescription", desc_nil),
            ("image", desc_nil),
            ("maximumPoints", desc_zero),
            ("isHidden", desc_zero),
            ("groupIdentifier", desc_nil),
            ("isReplayable", desc_zero),
            ("loadImageWithCompletionHandler:", desc_load_image),
        ],
    },
    ClassTemplate {
        name: "GKFriendRequestComposeViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("init", friend_init),
            ("composeViewDelegate", vc_delegate),
            ("setComposeViewDelegate:", vc_set_delegate),
            ("setMessage:", friend_ignore_arg),
            ("addRecipientsWithEmailAddresses:", friend_ignore_arg),
            ("addRecipientsWithPlayerIDs:", friend_ignore_arg),
            ("_appemulonDone:", friend_done),
            ("dealloc", vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKAchievementViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("init", achievements_init),
            ("achievementDelegate", vc_delegate),
            ("setAchievementDelegate:", vc_set_delegate),
            ("_appemulonDone:", achievements_done),
            ("dealloc", vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKGameCenterViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("init", game_center_init),
            ("gameCenterDelegate", vc_delegate),
            ("setGameCenterDelegate:", vc_set_delegate),
            ("viewState", vc_view_state),
            ("setViewState:", vc_set_view_state),
            ("leaderboardCategory", vc_category),
            ("setLeaderboardCategory:", vc_set_category),
            ("leaderboardIdentifier", vc_category),
            ("setLeaderboardIdentifier:", vc_set_category),
            ("leaderboardTimeScope", vc_time_scope),
            ("setLeaderboardTimeScope:", vc_set_time_scope),
            ("_appemulonDone:", game_center_done),
            ("dealloc", vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKLeaderboardViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("init", leaderboard_init),
            ("leaderboardDelegate", vc_delegate),
            ("setLeaderboardDelegate:", vc_set_delegate),
            ("category", vc_category),
            ("setCategory:", vc_set_category),
            ("timeScope", vc_time_scope),
            ("setTimeScope:", vc_set_time_scope),
            ("_appemulonDone:", leaderboard_done),
            ("dealloc", vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKTurnBasedMatchmakerViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("initWithMatchRequest:", turn_matchmaker_init),
            ("turnBasedMatchmakerDelegate", vc_delegate),
            ("setTurnBasedMatchmakerDelegate:", vc_set_delegate),
            ("showExistingMatches", turn_show_existing),
            ("setShowExistingMatches:", turn_set_show_existing),
            ("_appemulonDone:", turn_matchmaker_done),
            ("dealloc", vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKChallengeComposeController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[("_appemulonDone:", challenge_compose_done), ("dealloc", challenge_compose_dealloc)],
    },
    ClassTemplate {
        name: "GKPeerPickerController",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", picker_init),
            ("delegate", picker_delegate),
            ("setDelegate:", picker_set_delegate),
            ("connectionTypesMask", picker_mask),
            ("setConnectionTypesMask:", picker_set_mask),
            ("isVisible", picker_is_visible),
            ("visible", picker_is_visible),
            ("show", picker_show),
            ("dismiss", picker_dismiss),
            ("_appemulonChooseType:", picker_choose_type),
            ("_appemulonPick:", picker_pick),
            ("_appemulonRefresh:", picker_refresh),
            ("_appemulonCancel:", picker_cancel),
            ("dealloc", picker_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::{picker, PickerStage, PICKER_NEARBY, PICKER_ONLINE};
    use crate::objc::{Id, NIL};
    use crate::testbench::Bench;

    fn delegate_class(b: &mut Bench) -> Id {
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchPeerPickerDelegate");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        for ivar in ["_cancelled", "_selected", "_asked", "_session"] {
            let n = b.cstr(ivar);
            let ty = b.cstr("@");
            b.call_u32("_class_addIvar", &[cls, n, 4, 2, ty]);
        }
        let methods: [(&str, &[u16], &str); 3] = [
            ("peerPickerControllerDidCancel:", &[0x6042, 0x4770], "v12@0:4@8"),
            ("peerPickerController:didSelectConnectionType:", &[0x6083, 0x4770], "v16@0:4@8I12"),
            ("peerPickerController:sessionForConnectionType:", &[0x60C3, 0x6900, 0x4770], "@16@0:4@8I12"),
        ];
        for (sel, code, types) in methods {
            let imp = crate::libc::thumb_code(&mut b.m, code);
            let s = crate::objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        b.class_msg("BenchPeerPickerDelegate", "new", &[])
    }

    fn key_window(b: &mut Bench) -> Id {
        let win = b.class_msg("UIWindow", "alloc", &[]);
        let win = b.msg(win, "initWithFrame:", &[0, 0, 320f32.to_bits(), 480f32.to_bits()]);
        b.msg(win, "makeKeyAndVisible", &[]);
        win
    }

    fn texts(b: &mut Bench, v: Id, out: &mut Vec<(String, Id)>) {
        if crate::objc::is_kind_of(&b.m, v, "UIButton") {
            let t = b.msg(v, "titleForState:", &[0]);
            if let Some(s) = b.string_of(t) {
                out.push((s, v));
            }
        } else if crate::objc::is_kind_of(&b.m, v, "UILabel") {
            let t = b.msg(v, "text", &[]);
            if let Some(s) = b.string_of(t) {
                out.push((s, v));
            }
        }
        let subs = b.msg(v, "subviews", &[]);
        let n = b.msg(subs, "count", &[]);
        for i in 0..n {
            let s = b.msg(subs, "objectAtIndex:", &[i]);
            texts(b, s, out);
        }
    }

    fn find(b: &mut Bench, root: Id, text: &str) -> Option<Id> {
        let mut all = Vec::new();
        texts(b, root, &mut all);
        all.into_iter().find(|(t, _)| t == text).map(|(_, v)| v)
    }

    #[test]
    fn nearby_picker_searches_with_its_own_session_until_cancelled() {
        let mut b = Bench::new();
        let win = key_window(&mut b);
        let d = delegate_class(&mut b);
        let p = b.class_msg("GKPeerPickerController", "new", &[]);
        assert_eq!(b.msg(p, "connectionTypesMask", &[]), PICKER_NEARBY);
        assert_eq!(b.msg(p, "isVisible", &[]) & 0xff, 0);
        b.msg(p, "setDelegate:", &[d]);
        b.msg(p, "show", &[]);
        assert_eq!(b.msg(p, "isVisible", &[]) & 0xff, 1);
        assert_eq!(b.read_u32(d + 12), PICKER_NEARBY);
        let session = picker(&mut b.m, p).session;
        assert_ne!(session, NIL);
        assert_eq!(b.msg(session, "isAvailable", &[]) & 0xff, 1);
        assert_eq!(b.msg(session, "sessionMode", &[]), 2);
        let subs = b.msg(win, "subviews", &[]);
        let overlay = b.msg(subs, "lastObject", &[]);
        assert_eq!(overlay, picker(&mut b.m, p).overlay);
        let title = format!("Choose an {}", crate::uikit::device_model());
        assert!(find(&mut b, overlay, &title).is_some());
        let searching = format!("Searching for available {}…", super::device_plural());
        assert!(find(&mut b, overlay, &searching).is_some());
        crate::foundation::runloop::run_due(&mut b.m);
        assert!(picker(&mut b.m, p).rows.is_empty());
        let cancel = find(&mut b, overlay, "Cancel").expect("cancel button");
        b.msg(cancel, "sendActionsForControlEvents:", &[1 << 6]);
        assert_eq!(b.msg(p, "isVisible", &[]) & 0xff, 0);
        assert_eq!(b.read_u32(d + 4), p);
        assert_eq!(b.msg(overlay, "superview", &[]), NIL);
        assert_eq!(picker(&mut b.m, p).session, NIL);
    }

    #[test]
    fn choosing_nearby_asks_the_delegate_for_its_session() {
        let mut b = Bench::new();
        key_window(&mut b);
        let d = delegate_class(&mut b);
        let own = b.class_msg("GKSession", "alloc", &[]);
        let own = b.msg(own, "initWithSessionID:displayName:sessionMode:", &[NIL, NIL, 2]);
        b.m.mem_mut().write_u32(d + 16, own);
        let p = b.class_msg("GKPeerPickerController", "new", &[]);
        b.msg(p, "setDelegate:", &[d]);
        b.msg(p, "setConnectionTypesMask:", &[PICKER_ONLINE | PICKER_NEARBY]);
        b.msg(p, "show", &[]);
        assert_eq!(picker(&mut b.m, p).stage, PickerStage::ChoosingType);
        let overlay = picker(&mut b.m, p).overlay;
        assert!(find(&mut b, overlay, "Choose Connection Type").is_some());
        assert!(find(&mut b, overlay, "Online").is_some());
        let nearby = find(&mut b, overlay, "Nearby").expect("nearby button");
        b.msg(nearby, "sendActionsForControlEvents:", &[1 << 6]);
        assert_eq!(b.read_u32(d + 8), PICKER_NEARBY);
        assert_eq!(b.read_u32(d + 12), PICKER_NEARBY);
        assert_eq!(picker(&mut b.m, p).stage, PickerStage::Nearby);
        assert_eq!(picker(&mut b.m, p).session, own);
        assert_eq!(b.msg(own, "isAvailable", &[]) & 0xff, 1);
        b.msg(p, "dismiss", &[]);
        assert_eq!(b.msg(p, "isVisible", &[]) & 0xff, 0);
        assert_eq!(b.read_u32(d + 4), 0);
    }

    #[test]
    fn choosing_online_leaves_the_picker_to_the_app() {
        let mut b = Bench::new();
        key_window(&mut b);
        let d = delegate_class(&mut b);
        let p = b.class_msg("GKPeerPickerController", "new", &[]);
        b.msg(p, "setDelegate:", &[d]);
        b.msg(p, "setConnectionTypesMask:", &[PICKER_ONLINE | PICKER_NEARBY]);
        b.msg(p, "show", &[]);
        let overlay = picker(&mut b.m, p).overlay;
        let online = find(&mut b, overlay, "Online").expect("online button");
        b.msg(online, "sendActionsForControlEvents:", &[1 << 6]);
        assert_eq!(b.read_u32(d + 8), PICKER_ONLINE);
        assert_eq!(b.read_u32(d + 12), 0);
        assert_eq!(b.msg(p, "isVisible", &[]) & 0xff, 1);
        assert_eq!(picker(&mut b.m, p).session, NIL);
        b.msg(p, "dismiss", &[]);
        assert_eq!(b.msg(p, "isVisible", &[]) & 0xff, 0);
    }
}

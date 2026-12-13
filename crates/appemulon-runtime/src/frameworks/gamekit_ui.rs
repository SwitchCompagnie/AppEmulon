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

fn banner_label(m: &mut Machine, parent: Id, text: Id, y: f32, w: f32, size: f32, bold: bool, color: &str) {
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
    banner_label(m, v, title, 8.0, w, 15.0, true, "whiteColor");
    banner_label(m, v, message, 28.0, w, 13.0, false, "lightGrayColor");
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
    ClassTemplate { name: "GKPeerPickerController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

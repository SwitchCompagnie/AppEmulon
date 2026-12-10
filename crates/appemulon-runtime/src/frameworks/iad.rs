use crate::foundation::string::{get_or_constant, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, msg, msg_class, CategoryTemplate, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::geometry::{Rect, Size};
use crate::uikit::{ext, ext_get, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const PORTRAIT: &str = "ADBannerContentSizePortrait";
const LANDSCAPE: &str = "ADBannerContentSizeLandscape";
const P320: &str = "ADBannerContentSize320x50";
const L480: &str = "ADBannerContentSize480x32";

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct BannerData {
    delegate: Id,
    required: Id,
    current: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct InterstitialData {
    delegate: Id,
}

fn size_for(id: &str) -> Size {
    match id {
        LANDSCAPE | L480 => Size { w: 480.0, h: 32.0 },
        _ => Size { w: 320.0, h: 50.0 },
    }
}

fn ad_error(m: &mut Machine) -> Id {
    crate::foundation::error::new_error(m, "ADErrorDomain", 1, "The operation couldn’t be completed. Ad Server unavailable")
}

fn super_view(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn schedule_failure(m: &mut Machine, this: Id) {
    let s = objc::sel(m, "_appemulonAdFailed");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 1.5);
}

fn banner_init(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let sz = size_for(PORTRAIT);
    let r = super_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), sz.w.to_bits(), sz.h.to_bits()]);
    if r != NIL {
        let cur = get_or_constant(m, PORTRAIT);
        let req = crate::foundation::set::new_set(m, &[cur]);
        let d = ext::<BannerData>(m, r);
        d.current = cur;
        d.required = req;
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
        schedule_failure(m, r);
    }
    m.ret_u32(r);
}

fn banner_plain_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "initWithFrame:", &[0, 0, 0, 0]);
    m.ret_u32(r);
}

fn banner_failed(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let delegate = ext_get::<BannerData>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if delegate != NIL && objc::responds_to(m, delegate, "bannerView:didFailToReceiveAdWithError:") {
        let e = ad_error(m);
        msg(m, delegate, "bannerView:didFailToReceiveAdWithError:", &[this, e]);
    }
}

fn banner_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BannerData>(m, this).delegate;
    m.ret_u32(r);
}

fn banner_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<BannerData>(m, this).delegate = d;
}

fn banner_loaded(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn banner_required(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BannerData>(m, this).required;
    m.ret_u32(r);
}

fn banner_set_required(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let s = msg(m, s, "copy", &[]);
    let old = std::mem::replace(&mut ext::<BannerData>(m, this).required, s);
    objc::release(m, old);
}

fn banner_current(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BannerData>(m, this).current;
    m.ret_u32(r);
}

fn banner_set_current(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let name = if s == NIL { PORTRAIT.to_string() } else { to_rust(m, s) };
    let required = ext::<BannerData>(m, this).required;
    if required != NIL && msg(m, required, "containsObject:", &[s]) & 0xff == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "ADBannerView: currentContentSizeIdentifier must be one of the requiredContentSizeIdentifiers");
    }
    let c = get_or_constant(m, &name);
    ext::<BannerData>(m, this).current = c;
    let sz = size_for(&name);
    let f = crate::uikit::view::frame_of(m, this);
    crate::uikit::view::set_frame(m, this, Rect::new(f.x, f.y, sz.w, sz.h));
}

fn banner_size_from(m: &mut Machine) {
    let (dest, (_cls, _sel, s)): (GuestPtr, (Class, Sel, Id)) = m.args_stret();
    let name = if s == NIL { PORTRAIT.to_string() } else { to_rust(m, s) };
    m.ret_struct(dest, size_for(&name));
}

fn banner_action(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn banner_cancel(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn banner_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    crate::foundation::runloop::cancel_perform(m, this, None);
    if let Some(d) = ext_take::<BannerData>(m, this) {
        objc::release(m, d.required);
    }
    super_view(m, this, "dealloc", &[]);
}

fn inter_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext::<InterstitialData>(m, this);
    schedule_failure(m, this);
    m.ret_u32(this);
}

fn inter_failed(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let delegate = ext_get::<InterstitialData>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if delegate != NIL && objc::responds_to(m, delegate, "interstitialAd:didFailWithError:") {
        let e = ad_error(m);
        msg(m, delegate, "interstitialAd:didFailWithError:", &[this, e]);
    }
}

fn inter_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<InterstitialData>(m, this).delegate;
    m.ret_u32(r);
}

fn inter_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<InterstitialData>(m, this).delegate = d;
}

fn inter_present_vc(m: &mut Machine) {
    let (_this, _sel, _vc): (Id, Sel, Id) = m.args();
    objc::raise_exception(m, "NSInternalInconsistencyException", "ADInterstitialAd: -presentFromViewController: called on an interstitial ad that has not loaded");
}

fn inter_present_in_view(m: &mut Machine) {
    let (_this, _sel, _v): (Id, Sel, Id) = m.args();
    m.ret_bool(false);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct InterstitialPolicy(i32);

fn vc_interstitial_policy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<InterstitialPolicy>(m, this).map(|p| p.0).unwrap_or(0);
    m.ret_i32(r);
}

fn vc_set_interstitial_policy(m: &mut Machine) {
    let (this, _sel, policy): (Id, Sel, i32) = m.args();
    ext::<InterstitialPolicy>(m, this).0 = policy;
}

fn vc_no_interstitial(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn vc_prepare_interstitials(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIViewController",
    class_methods: &[("prepareInterstitialAds", vc_prepare_interstitials)],
    instance_methods: &[
        ("interstitialPresentationPolicy", vc_interstitial_policy),
        ("setInterstitialPresentationPolicy:", vc_set_interstitial_policy),
        ("requestInterstitialAdPresentation", vc_no_interstitial),
        ("shouldPresentInterstitialAd", vc_no_interstitial),
        ("isPresentingFullScreenAd", vc_no_interstitial),
    ],
}];

fn inter_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    crate::foundation::runloop::cancel_perform(m, this, None);
    ext_take::<InterstitialData>(m, this);
    objc::free_object(m, this);
}

fn shared_client(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.misc.ad_client == NIL {
        let o = objc::alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.misc.ad_client = o;
    }
    let r = m.fw.misc.ad_client;
    m.ret_u32(r);
}

fn client_determine_attribution(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    crate::foundation::runloop::call_block_later_raw(m, handler, &[0], &[]);
}

fn client_lookup_conversion(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    crate::foundation::runloop::call_block_later(m, handler, &[NIL, NIL]);
}

fn client_request_attribution(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = crate::foundation::error::new_error(m, "ADClientErrorDomain", 0, "The operation couldn’t be completed. Attribution server unavailable");
    crate::foundation::runloop::call_block_later(m, handler, &[NIL, e]);
}

fn str_cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn d_portrait(m: &mut Machine) -> GuestPtr {
    str_cell(m, PORTRAIT)
}

fn d_landscape(m: &mut Machine) -> GuestPtr {
    str_cell(m, LANDSCAPE)
}

fn d_320(m: &mut Machine) -> GuestPtr {
    str_cell(m, P320)
}

fn d_480(m: &mut Machine) -> GuestPtr {
    str_cell(m, L480)
}

fn d_domain(m: &mut Machine) -> GuestPtr {
    str_cell(m, "ADErrorDomain")
}

fn d_client_domain(m: &mut Machine) -> GuestPtr {
    str_cell(m, "ADClientErrorDomain")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_ADBannerContentSizeIdentifierPortrait", d_portrait),
    ("_ADBannerContentSizeIdentifierLandscape", d_landscape),
    ("_ADBannerContentSizeIdentifier320x50", d_320),
    ("_ADBannerContentSizeIdentifier480x32", d_480),
    ("_ADErrorDomain", d_domain),
    ("_ADClientErrorDomain", d_client_domain),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "ADBannerView",
        superclass: Some("UIView"),
        class_methods: &[("sizeFromBannerContentSizeIdentifier:", banner_size_from)],
        instance_methods: &[
            ("init", banner_plain_init),
            ("initWithFrame:", banner_init),
            ("_appemulonAdFailed", banner_failed),
            ("delegate", banner_delegate),
            ("setDelegate:", banner_set_delegate),
            ("isBannerLoaded", banner_loaded),
            ("requiredContentSizeIdentifiers", banner_required),
            ("setRequiredContentSizeIdentifiers:", banner_set_required),
            ("currentContentSizeIdentifier", banner_current),
            ("setCurrentContentSizeIdentifier:", banner_set_current),
            ("isBannerViewActionInProgress", banner_action),
            ("cancelBannerViewAction", banner_cancel),
            ("dealloc", banner_dealloc),
        ],
    },
    ClassTemplate {
        name: "ADInterstitialAd",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", inter_init),
            ("_appemulonAdFailed", inter_failed),
            ("delegate", inter_delegate),
            ("setDelegate:", inter_set_delegate),
            ("isLoaded", banner_loaded),
            ("isActionInProgress", banner_action),
            ("cancelAction", banner_cancel),
            ("presentFromViewController:", inter_present_vc),
            ("presentInView:", inter_present_in_view),
            ("dealloc", inter_dealloc),
        ],
    },
    ClassTemplate {
        name: "ADClient",
        superclass: Some("NSObject"),
        class_methods: &[("sharedClient", shared_client)],
        instance_methods: &[
            ("determineAppInstallationAttributionWithCompletionHandler:", client_determine_attribution),
            ("lookupAdConversionDetails:", client_lookup_conversion),
            ("requestAttributionDetailsWithBlock:", client_request_attribution),
        ],
    },
];

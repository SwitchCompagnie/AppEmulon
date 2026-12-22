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
const AD_TYPE_BANNER: i32 = 0;
const AD_TYPE_MEDIUM_RECTANGLE: i32 = 1;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct BannerData {
    delegate: Id,
    required: Id,
    current: Id,
    #[serde(default)]
    ad_type: i32,
    #[serde(default)]
    sized_by_type: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct InterstitialData {
    delegate: Id,
}

fn banner_height(pad: bool, portrait: bool) -> f32 {
    if pad {
        66.0
    } else if portrait {
        50.0
    } else {
        32.0
    }
}

fn identifier_size(id: &str, pad: bool, screen: Size) -> Size {
    match id {
        P320 => Size { w: 320.0, h: 50.0 },
        L480 => Size { w: 480.0, h: 32.0 },
        LANDSCAPE => Size { w: screen.h, h: banner_height(pad, false) },
        _ => Size { w: screen.w, h: banner_height(pad, true) },
    }
}

fn fitted_size(ad_type: i32, size: Size, pad: bool, portrait: bool) -> Size {
    if ad_type == AD_TYPE_MEDIUM_RECTANGLE {
        Size { w: 300.0, h: 250.0 }
    } else {
        Size { w: size.w, h: banner_height(pad, portrait) }
    }
}

fn is_pad() -> bool {
    crate::uikit::device() == crate::uikit::Device::IPad
}

fn portrait_screen() -> Size {
    let b = crate::uikit::screen_bounds();
    Size { w: b.w, h: b.h }
}

fn status_bar_portrait(m: &Machine) -> bool {
    !crate::uikit::orientation::is_landscape(m.fw.uikit.status_bar_orientation)
}

fn size_for(id: &str) -> Size {
    identifier_size(id, is_pad(), portrait_screen())
}

fn fit(m: &Machine, ad_type: i32, size: Size) -> Size {
    fitted_size(ad_type, size, is_pad(), status_bar_portrait(m))
}

fn screen_width(m: &Machine) -> f32 {
    let s = portrait_screen();
    if status_bar_portrait(m) {
        s.w
    } else {
        s.h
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

fn rect_words(r: Rect) -> [u32; 4] {
    [r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]
}

fn banner_setup(m: &mut Machine, this: Id, f: Rect, ad_type: i32, sized_by_type: bool) -> Id {
    let r = super_view(m, this, "initWithFrame:", &rect_words(f));
    if r != NIL {
        let cur = get_or_constant(m, PORTRAIT);
        let req = crate::foundation::set::new_set(m, &[cur]);
        let d = ext::<BannerData>(m, r);
        d.current = cur;
        d.required = req;
        d.ad_type = ad_type;
        d.sized_by_type = sized_by_type;
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, r, "setBackgroundColor:", &[clear]);
        schedule_failure(m, r);
    }
    r
}

fn banner_init(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let sz = size_for(PORTRAIT);
    let r = banner_setup(m, this, Rect::new(f.x, f.y, sz.w, sz.h), AD_TYPE_BANNER, false);
    m.ret_u32(r);
}

fn banner_init_with_ad_type(m: &mut Machine) {
    let (this, _sel, ad_type): (Id, Sel, i32) = m.args();
    let w = screen_width(m);
    let sz = fit(m, ad_type, Size { w, h: 0.0 });
    let r = banner_setup(m, this, Rect::new(0.0, 0.0, sz.w, sz.h), ad_type, true);
    m.ret_u32(r);
}

fn banner_ad_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<BannerData>(m, this).map(|d| d.ad_type).unwrap_or(AD_TYPE_BANNER);
    m.ret_i32(r);
}

fn sized_type(m: &Machine, this: Id) -> Option<i32> {
    ext_get::<BannerData>(m, this).filter(|d| d.sized_by_type).map(|d| d.ad_type)
}

fn banner_set_frame(m: &mut Machine) {
    let (this, sel, f): (Id, Sel, Rect) = m.args();
    let f = match sized_type(m, this) {
        Some(t) => {
            let sz = fit(m, t, Size { w: f.w, h: f.h });
            Rect::new(f.x, f.y, sz.w, sz.h)
        }
        None => f,
    };
    let name = objc::sel_name(m, sel);
    super_view(m, this, &name, &rect_words(f));
}

fn banner_size_that_fits(m: &mut Machine) {
    let (dest, (this, _sel, size)): (GuestPtr, (Id, Sel, Size)) = m.args_stret();
    let t = ext_get::<BannerData>(m, this).map(|d| d.ad_type).unwrap_or(AD_TYPE_BANNER);
    let r = fit(m, t, size);
    m.ret_struct(dest, r);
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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AdSpaceLink(Id);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AdSpaceData {
    recipient: Id,
    identifier: Id,
    section: Id,
}

fn ad_space_of(m: &mut Machine, owner: Id) -> Id {
    if let Some(space) = ext_get::<AdSpaceLink>(m, owner).map(|l| l.0).filter(|s| *s != NIL) {
        return space;
    }
    let space = msg_class(m, "ADAdSpace", "new", &[]);
    let uuid = msg_class(m, "NSUUID", "UUID", &[]);
    let text = msg(m, uuid, "UUIDString", &[]);
    let identifier = msg(m, text, "copy", &[]);
    let d = ext::<AdSpaceData>(m, space);
    d.recipient = owner;
    d.identifier = identifier;
    ext::<AdSpaceLink>(m, owner).0 = space;
    space
}

fn release_ad_space(m: &mut Machine, owner: Id) {
    if let Some(space) = ext_take::<AdSpaceLink>(m, owner).map(|l| l.0).filter(|s| *s != NIL) {
        ext::<AdSpaceData>(m, space).recipient = NIL;
        objc::release(m, space);
    }
}

fn owner_ad_space(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ad_space_of(m, this);
    m.ret_u32(r);
}

fn space_recipient(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<AdSpaceData>(m, this).recipient;
    m.ret_u32(r);
}

fn space_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<AdSpaceData>(m, this).identifier;
    m.ret_u32(r);
}

fn space_set_identifier(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<AdSpaceData>(m, this).identifier, v);
    objc::release(m, old);
}

fn space_section(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<AdSpaceData>(m, this).section;
    m.ret_u32(r);
}

fn space_set_section(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<AdSpaceData>(m, this).section, v);
    objc::release(m, old);
}

fn space_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<AdSpaceData>(m, this) {
        objc::release(m, d.identifier);
        objc::release(m, d.section);
    }
    objc::free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PresentedAd(Id);

fn controller_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn presentation_init(m: &mut Machine) {
    let (this, _sel, ad): (Id, Sel, Id) = m.args();
    let r = controller_super(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        let ad = objc::retain(m, ad);
        ext::<PresentedAd>(m, r).0 = ad;
    }
    m.ret_u32(r);
}

fn presentation_ad(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<PresentedAd>(m, this).map(|p| p.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn presentation_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = ext_take::<PresentedAd>(m, this) {
        objc::release(m, p.0);
    }
    controller_super(m, this, "dealloc", &[]);
}

fn banner_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_ad_space(m, this);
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
    release_ad_space(m, this);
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
            ("initWithAdType:", banner_init_with_ad_type),
            ("adType", banner_ad_type),
            ("setFrame:", banner_set_frame),
            ("setBounds:", banner_set_frame),
            ("sizeThatFits:", banner_size_that_fits),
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
            ("adSpace", owner_ad_space),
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
            ("adSpace", owner_ad_space),
            ("dealloc", inter_dealloc),
        ],
    },
    ClassTemplate {
        name: "ADAdSpace",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("recipient", space_recipient),
            ("identifier", space_identifier),
            ("setIdentifier:", space_set_identifier),
            ("advertisingSection", space_section),
            ("setAdvertisingSection:", space_set_section),
            ("dealloc", space_dealloc),
        ],
    },
    ClassTemplate {
        name: "ADInterstitialAdPresentationViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[("initForInterstitialAd:", presentation_init), ("interstitialAd", presentation_ad), ("dealloc", presentation_dealloc)],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn content_size_identifiers_follow_the_device() {
        let phone = Size { w: 320.0, h: 480.0 };
        let pad = Size { w: 768.0, h: 1024.0 };
        assert_eq!(identifier_size(PORTRAIT, false, phone), Size { w: 320.0, h: 50.0 });
        assert_eq!(identifier_size(LANDSCAPE, false, phone), Size { w: 480.0, h: 32.0 });
        assert_eq!(identifier_size(PORTRAIT, true, pad), Size { w: 768.0, h: 66.0 });
        assert_eq!(identifier_size(LANDSCAPE, true, pad), Size { w: 1024.0, h: 66.0 });
        assert_eq!(identifier_size(L480, true, pad), Size { w: 480.0, h: 32.0 });
        assert_eq!(identifier_size(P320, true, pad), Size { w: 320.0, h: 50.0 });
    }

    #[test]
    fn ad_types_fit_their_sizes() {
        let s = Size { w: 700.0, h: 900.0 };
        assert_eq!(fitted_size(AD_TYPE_BANNER, s, false, true), Size { w: 700.0, h: 50.0 });
        assert_eq!(fitted_size(AD_TYPE_BANNER, s, false, false), Size { w: 700.0, h: 32.0 });
        assert_eq!(fitted_size(AD_TYPE_BANNER, s, true, true), Size { w: 700.0, h: 66.0 });
        assert_eq!(fitted_size(AD_TYPE_BANNER, s, true, false), Size { w: 700.0, h: 66.0 });
        assert_eq!(fitted_size(AD_TYPE_MEDIUM_RECTANGLE, s, false, true), Size { w: 300.0, h: 250.0 });
        assert_eq!(fitted_size(AD_TYPE_MEDIUM_RECTANGLE, s, true, false), Size { w: 300.0, h: 250.0 });
    }

    #[test]
    fn banners_created_with_an_ad_type_keep_their_height() {
        let mut b = Bench::new();
        b.m.fw.uikit.status_bar_orientation = crate::uikit::orientation::PORTRAIT;
        let v = b.class_msg("ADBannerView", "alloc", &[]);
        let v = b.msg(v, "initWithAdType:", &[AD_TYPE_BANNER as u32]);
        assert_eq!(b.msg(v, "adType", &[]) as i32, AD_TYPE_BANNER);
        assert_eq!(crate::uikit::view::frame_of(&b.m, v), Rect::new(0.0, 0.0, 320.0, 50.0));
        b.m.fw.uikit.status_bar_orientation = crate::uikit::orientation::LANDSCAPE_RIGHT;
        b.msg(v, "setBounds:", &rect_words(Rect::new(0.0, 0.0, 480.0, 320.0)));
        assert_eq!(crate::uikit::view::bounds_of(&b.m, v), Rect::new(0.0, 0.0, 480.0, 32.0));
        b.msg(v, "setFrame:", &rect_words(Rect::new(0.0, 288.0, 400.0, 100.0)));
        assert_eq!(crate::uikit::view::frame_of(&b.m, v), Rect::new(0.0, 288.0, 400.0, 32.0));
        let r = b.class_msg("ADBannerView", "alloc", &[]);
        let r = b.msg(r, "initWithAdType:", &[AD_TYPE_MEDIUM_RECTANGLE as u32]);
        assert_eq!(b.msg(r, "adType", &[]) as i32, AD_TYPE_MEDIUM_RECTANGLE);
        assert_eq!(crate::uikit::view::frame_of(&b.m, r), Rect::new(0.0, 0.0, 300.0, 250.0));
        b.msg(r, "setFrame:", &rect_words(Rect::new(10.0, 20.0, 480.0, 32.0)));
        assert_eq!(crate::uikit::view::frame_of(&b.m, r), Rect::new(10.0, 20.0, 300.0, 250.0));
    }

    #[test]
    fn banners_and_interstitials_own_an_ad_space() {
        let mut b = Bench::new();
        let v = b.class_msg("ADBannerView", "alloc", &[]);
        let v = b.msg(v, "initWithFrame:", &rect_words(Rect::new(0.0, 0.0, 0.0, 0.0)));
        let space = b.msg(v, "adSpace", &[]);
        assert_ne!(space, NIL);
        assert_eq!(b.msg(v, "adSpace", &[]), space);
        assert_eq!(b.msg(space, "recipient", &[]), v);
        let ident = b.msg(space, "identifier", &[]);
        assert_eq!(b.string_of(ident).map(|s| s.len()), Some(36));
        let section = b.string("games");
        b.msg(space, "setAdvertisingSection:", &[section]);
        let got = b.msg(space, "advertisingSection", &[]);
        assert_eq!(b.string_of(got).as_deref(), Some("games"));
        let ad = b.class_msg("ADInterstitialAd", "new", &[]);
        let other = b.msg(ad, "adSpace", &[]);
        assert_ne!(other, space);
        assert_eq!(b.msg(other, "recipient", &[]), ad);
        b.msg(space, "retain", &[]);
        crate::foundation::runloop::cancel_perform(&mut b.m, v, None);
        b.msg(v, "release", &[]);
        assert_eq!(b.msg(space, "recipient", &[]), NIL);
        let vc = b.class_msg("ADInterstitialAdPresentationViewController", "alloc", &[]);
        let vc = b.msg(vc, "initForInterstitialAd:", &[ad]);
        assert_eq!(b.msg(vc, "interstitialAd", &[]), ad);
        b.msg(vc, "release", &[]);
    }

    #[test]
    fn legacy_banners_report_the_banner_type() {
        let mut b = Bench::new();
        let v = b.class_msg("ADBannerView", "alloc", &[]);
        let v = b.msg(v, "initWithFrame:", &rect_words(Rect::new(0.0, 430.0, 0.0, 0.0)));
        assert_eq!(b.msg(v, "adType", &[]) as i32, AD_TYPE_BANNER);
        assert_eq!(crate::uikit::view::frame_of(&b.m, v), Rect::new(0.0, 430.0, 320.0, 50.0));
        b.msg(v, "setFrame:", &rect_words(Rect::new(0.0, 0.0, 480.0, 32.0)));
        assert_eq!(crate::uikit::view::frame_of(&b.m, v), Rect::new(0.0, 0.0, 480.0, 32.0));
    }
}

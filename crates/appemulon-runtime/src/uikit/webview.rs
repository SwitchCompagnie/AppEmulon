use crate::objc;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use super::ext;
use super::ext_get;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct WebViewData {
    pub delegate: Id,
    pub loading: bool,
    pub inline_media: bool,
    pub media_needs_action: bool,
    pub media_airplay: bool,
    pub scroll: Id,
}

fn webview_scroll_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if webview(m, this).scroll == NIL {
        let b = super::view::bounds_of(m, this);
        let sv = msg(m, objc::class_named(m, "UIScrollView"), "alloc", &[]);
        let sv = msg(m, sv, "initWithFrame:", &[0f32.to_bits(), 0f32.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        msg(m, sv, "setAutoresizingMask:", &[18]);
        super::view::add_subview(m, this, sv);
        objc::release(m, sv);
        webview(m, this).scroll = sv;
    }
    let r = webview(m, this).scroll;
    m.ret_u32(r);
}

fn webview(m: &mut Machine, this: Id) -> &mut WebViewData {
    if !m.fw.uikit.webview_data.contains_key(&this) {
        m.fw.uikit.webview_data.insert(this, WebViewData { delegate: NIL, loading: false, inline_media: false, media_needs_action: true, media_airplay: true, scroll: NIL });
    }
    m.fw.uikit.webview_data.get_mut(&this).expect("webview")
}

fn webview_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    webview(m, this).delegate = d;
}

fn webview_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).delegate;
    m.ret_u32(r);
}

pub fn browser_user_agent() -> String {
    let (model, os) = if super::device() == super::Device::IPad { ("iPad", "CPU OS") } else { ("iPhone", "CPU iPhone OS") };
    let version = super::SYSTEM_VERSION.replace('.', "_");
    format!("Mozilla/5.0 ({model}; {os} {version} like Mac OS X) AppleWebKit/534.46 (KHTML, like Gecko) Mobile/9B206")
}

fn with_browser_headers(m: &mut Machine, req: Id) -> Id {
    if req == NIL {
        return req;
    }
    let ua_key = crate::foundation::string::new_autoreleased(m, "User-Agent");
    if msg(m, req, "valueForHTTPHeaderField:", &[ua_key]) != NIL {
        return req;
    }
    let copy = msg(m, req, "mutableCopy", &[]);
    let ua = browser_user_agent();
    let ua = crate::foundation::string::new_autoreleased(m, &ua);
    msg(m, copy, "setValue:forHTTPHeaderField:", &[ua, ua_key]);
    objc::autorelease(m, copy)
}

fn webview_load_request(m: &mut Machine) {
    let (this, _sel, req): (Id, Sel, Id) = m.args();
    let req = with_browser_headers(m, req);
    super::webview::web_remember_request(m, this, req);
    let delegate = webview(m, this).delegate;
    let should = if objc::responds_to(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:") {
        msg(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:", &[this, req, 5]) & 0xff != 0
    } else {
        true
    };
    if !should {
        return;
    }
    webview(m, this).loading = true;
    if objc::responds_to(m, delegate, "webViewDidStartLoad:") {
        msg(m, delegate, "webViewDidStartLoad:", &[this]);
    }
    let s = objc::sel(m, "_appemulonFailLoad:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
}

fn webview_load_content(m: &mut Machine, this: Id, base: Id) {
    let delegate = webview(m, this).delegate;
    let url = if base == NIL { crate::foundation::url::new_url(m, "about:blank") } else { base };
    let cls = objc::class_named(m, "NSURLRequest");
    let req = msg(m, cls, "requestWithURL:", &[url]);
    let req = with_browser_headers(m, req);
    let should = if objc::responds_to(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:") {
        msg(m, delegate, "webView:shouldStartLoadWithRequest:navigationType:", &[this, req, 5]) & 0xff != 0
    } else {
        true
    };
    if !should {
        return;
    }
    webview(m, this).loading = true;
    if objc::responds_to(m, delegate, "webViewDidStartLoad:") {
        msg(m, delegate, "webViewDidStartLoad:", &[this]);
    }
    let s = objc::sel(m, "_appemulonCannotShow:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
}

fn webview_load_html(m: &mut Machine) {
    let (this, _sel, _html, base): (Id, Sel, Id, Id) = m.args();
    webview_load_content(m, this, base);
}

fn webview_load_data(m: &mut Machine) {
    let (this, _sel, _data, _mime, _enc, base): (Id, Sel, Id, Id, Id, Id) = m.args();
    webview_load_content(m, this, base);
}

fn webview_cannot_show(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    webview(m, this).loading = false;
    let delegate = webview(m, this).delegate;
    if objc::responds_to(m, delegate, "webView:didFailLoadWithError:") {
        let e = crate::foundation::error::new_error(m, "WebKitErrorDomain", 100, "AppEmulon has no HTML engine, so this content can't be shown.");
        msg(m, delegate, "webView:didFailLoadWithError:", &[this, e]);
    }
}

fn webview_inline_media(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).inline_media;
    m.ret_bool(r);
}

fn webview_set_inline_media(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    webview(m, this).inline_media = v;
}

fn webview_media_needs_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).media_needs_action;
    m.ret_bool(r);
}

fn webview_set_media_needs_action(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    webview(m, this).media_needs_action = v;
}

fn webview_media_airplay(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).media_airplay;
    m.ret_bool(r);
}

fn webview_set_media_airplay(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    webview(m, this).media_airplay = v;
}

fn webview_fail_load(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    webview(m, this).loading = false;
    let delegate = webview(m, this).delegate;
    if objc::responds_to(m, delegate, "webView:didFailLoadWithError:") {
        let e = crate::foundation::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
        msg(m, delegate, "webView:didFailLoadWithError:", &[this, e]);
    }
}

fn webview_eval_js(m: &mut Machine) {
    let (_this, _sel, js): (Id, Sel, Id) = m.args();
    let src = if js == NIL { String::new() } else { crate::foundation::string::to_rust(m, js) };
    let expr = src.trim().trim_end_matches(';').trim();
    let r = match expr {
        "navigator.userAgent" | "window.navigator.userAgent" => {
            let ua = browser_user_agent();
            crate::foundation::string::new_autoreleased(m, &ua)
        }
        _ => crate::foundation::string::get_or_constant(m, ""),
    };
    m.ret_u32(r);
}

fn webview_is_loading(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = webview(m, this).loading;
    m.ret_bool(r);
}

fn webview_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    webview(m, this).loading = false;
    let s = objc::sel(m, "_appemulonFailLoad:");
    crate::foundation::runloop::cancel_perform(m, this, Some((s, NIL)));
}

fn webview_noop1(m: &mut Machine) {
    let (_this, _sel, _v): (Id, Sel, u32) = m.args();
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIWebView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("setDelegate:", webview_set_delegate),
            ("delegate", webview_delegate),
            ("loadRequest:", webview_load_request),
            ("_appemulonFailLoad:", webview_fail_load),
            ("_appemulonCannotShow:", webview_cannot_show),
            ("loadHTMLString:baseURL:", webview_load_html),
            ("loadData:MIMEType:textEncodingName:baseURL:", webview_load_data),
            ("allowsInlineMediaPlayback", webview_inline_media),
            ("setAllowsInlineMediaPlayback:", webview_set_inline_media),
            ("mediaPlaybackRequiresUserAction", webview_media_needs_action),
            ("setMediaPlaybackRequiresUserAction:", webview_set_media_needs_action),
            ("mediaPlaybackAllowsAirPlay", webview_media_airplay),
            ("setMediaPlaybackAllowsAirPlay:", webview_set_media_airplay),
            ("stringByEvaluatingJavaScriptFromString:", webview_eval_js),
            ("isLoading", webview_is_loading),
            ("scrollView", webview_scroll_view),
            ("stopLoading", webview_stop),
            ("setScalesPageToFit:", webview_noop1),
            ("setDataDetectorTypes:", webview_noop1),
        ],
    },
    ClassTemplate { name: "WKWebView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "WKWebViewConfiguration", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "WKWebsiteDataStore", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct WebHistory {
    pub request: Id,
    pub detects_phone: bool,
}

fn web_can_go(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn web_go(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn web_reload(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let req = ext_get::<WebHistory>(m, this).map(|h| h.request).unwrap_or(NIL);
    if req != NIL {
        msg(m, this, "loadRequest:", &[req]);
    }
}

fn web_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WebHistory>(m, this).map(|h| h.request).unwrap_or(NIL);
    m.ret_u32(r);
}

pub fn web_remember_request(m: &mut Machine, this: Id, req: Id) {
    let req = objc::retain(m, req);
    let old = std::mem::replace(&mut ext::<WebHistory>(m, this).request, req);
    objc::release(m, old);
}

fn web_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(h) = super::ext_take::<WebHistory>(m, this) {
        objc::release(m, h.request);
    }
    m.fw.uikit.webview_data.remove(&this);
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn web_set_detects(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<WebHistory>(m, this).detects_phone = v;
}

fn web_detects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WebHistory>(m, this).is_some_and(|h| h.detects_phone);
    m.ret_bool(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIWebView",
        class_methods: &[],
        instance_methods: &[
            ("canGoBack", web_can_go),
            ("canGoForward", web_can_go),
            ("goBack", web_go),
            ("goForward", web_go),
            ("reload", web_reload),
            ("request", web_request),
            ("setDetectsPhoneNumbers:", web_set_detects),
            ("detectsPhoneNumbers", web_detects),
            ("dealloc", web_dealloc),
        ],
    },
];

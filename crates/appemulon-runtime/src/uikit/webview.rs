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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct UserContent {
    scripts: Vec<Id>,
    handlers: Vec<(String, Id)>,
}

fn user_content(m: &mut Machine, this: Id) -> &mut UserContent {
    if m.objc.host::<UserContent>(this).is_none() {
        m.objc.set_host(this, UserContent::default());
    }
    m.objc.host_mut::<UserContent>(this).expect("user content controller")
}

fn content_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    user_content(m, this);
    m.ret_u32(this);
}

fn content_scripts(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = user_content(m, this).scripts.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn content_add_script(m: &mut Machine) {
    let (this, _sel, script): (Id, Sel, Id) = m.args();
    if script == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[WKUserContentController addUserScript:]: userScript cannot be nil");
    }
    let script = objc::retain(m, script);
    user_content(m, this).scripts.push(script);
}

fn content_remove_scripts(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let old = std::mem::take(&mut user_content(m, this).scripts);
    crate::foundation::util::release_all(m, &old);
}

fn content_add_handler(m: &mut Machine) {
    let (this, _sel, handler, name): (Id, Sel, Id, Id) = m.args();
    let key = if name == NIL { String::new() } else { crate::foundation::string::to_rust(m, name) };
    if user_content(m, this).handlers.iter().any(|(n, _)| *n == key) {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("Attempt to add script message handler with name '{key}' when one already exists."));
    }
    let handler = objc::retain(m, handler);
    user_content(m, this).handlers.push((key, handler));
}

fn content_remove_handler(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    let key = if name == NIL { String::new() } else { crate::foundation::string::to_rust(m, name) };
    let d = user_content(m, this);
    let gone: Vec<Id> = d.handlers.iter().filter(|(n, _)| *n == key).map(|(_, h)| *h).collect();
    d.handlers.retain(|(n, _)| *n != key);
    crate::foundation::util::release_all(m, &gone);
}

fn content_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<UserContent>(this) {
        let mut all = d.scripts.clone();
        all.extend(d.handlers.iter().map(|(_, h)| *h));
        crate::foundation::util::release_all(m, &all);
    }
    objc::free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct UserScript {
    source: Id,
    injection_time: i32,
    main_frame_only: bool,
}

fn script_init(m: &mut Machine) {
    let (this, _sel, source, time, main_only): (Id, Sel, Id, i32, bool) = m.args();
    let source = if source == NIL { NIL } else { msg(m, source, "copy", &[]) };
    m.objc.set_host(this, UserScript { source, injection_time: time, main_frame_only: main_only });
    m.ret_u32(this);
}

fn script_source(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<UserScript>(this).map(|s| s.source).unwrap_or(NIL);
    m.ret_u32(r);
}

fn script_injection_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<UserScript>(this).map(|s| s.injection_time).unwrap_or(0);
    m.ret_i32(r);
}

fn script_main_frame_only(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<UserScript>(this).is_some_and(|s| s.main_frame_only);
    m.ret_bool(r);
}

fn script_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn script_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(src) = m.objc.host::<UserScript>(this).map(|s| s.source) {
        objc::release(m, src);
    }
    objc::free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct WebConfiguration {
    content: Id,
}

fn configuration_content(m: &mut Machine, this: Id) -> Id {
    if m.objc.host::<WebConfiguration>(this).is_none() {
        m.objc.set_host(this, WebConfiguration::default());
    }
    let current = m.objc.host::<WebConfiguration>(this).map(|c| c.content).unwrap_or(NIL);
    if current != NIL {
        return current;
    }
    let cls = objc::class_named(m, "WKUserContentController");
    let c = msg(m, cls, "alloc", &[]);
    let c = msg(m, c, "init", &[]);
    if let Some(d) = m.objc.host_mut::<WebConfiguration>(this) {
        d.content = c;
    }
    c
}

fn configuration_user_content(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = configuration_content(m, this);
    m.ret_u32(r);
}

fn configuration_set_user_content(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    if m.objc.host::<WebConfiguration>(this).is_none() {
        m.objc.set_host(this, WebConfiguration::default());
    }
    let old = m.objc.host_mut::<WebConfiguration>(this).map(|d| std::mem::replace(&mut d.content, c)).unwrap_or(NIL);
    objc::release(m, old);
}

fn configuration_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let content = configuration_content(m, this);
    let cls = objc::isa(m, this);
    let copy = msg(m, cls, "alloc", &[]);
    let copy = msg(m, copy, "init", &[]);
    let content = objc::retain(m, content);
    m.objc.set_host(copy, WebConfiguration { content });
    m.ret_u32(copy);
}

fn configuration_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<WebConfiguration>(this).map(|d| d.content) {
        objc::release(m, c);
    }
    objc::free_object(m, this);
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
            ("setDataDetectorTypes:", webview_noop1),
        ],
    },
    ClassTemplate { name: "WKWebView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "WKWebViewConfiguration",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("userContentController", configuration_user_content),
            ("setUserContentController:", configuration_set_user_content),
            ("copyWithZone:", configuration_copy),
            ("dealloc", configuration_dealloc),
        ],
    },
    ClassTemplate {
        name: "WKUserContentController",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", content_init),
            ("userScripts", content_scripts),
            ("addUserScript:", content_add_script),
            ("removeAllUserScripts", content_remove_scripts),
            ("addScriptMessageHandler:name:", content_add_handler),
            ("removeScriptMessageHandlerForName:", content_remove_handler),
            ("dealloc", content_dealloc),
        ],
    },
    ClassTemplate {
        name: "WKUserScript",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithSource:injectionTime:forMainFrameOnly:", script_init),
            ("source", script_source),
            ("injectionTime", script_injection_time),
            ("isForMainFrameOnly", script_main_frame_only),
            ("copyWithZone:", script_copy),
            ("dealloc", script_dealloc),
        ],
    },
    ClassTemplate { name: "WKWebsiteDataStore", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct WebHistory {
    pub request: Id,
    pub detects_phone: bool,
    #[serde(default)]
    pub scales_to_fit: bool,
    #[serde(default)]
    pub keyboard_free: bool,
    #[serde(default)]
    pub suppresses_incremental: bool,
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

fn web_scales_to_fit(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WebHistory>(m, this).is_some_and(|h| h.scales_to_fit);
    m.ret_bool(r);
}

fn web_set_scales_to_fit(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<WebHistory>(m, this).scales_to_fit = v;
}

fn web_keyboard_requires_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !ext_get::<WebHistory>(m, this).is_some_and(|h| h.keyboard_free);
    m.ret_bool(r);
}

fn web_set_keyboard_requires_action(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<WebHistory>(m, this).keyboard_free = !v;
}

fn web_suppresses_incremental(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<WebHistory>(m, this).is_some_and(|h| h.suppresses_incremental);
    m.ret_bool(r);
}

fn web_set_suppresses_incremental(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<WebHistory>(m, this).suppresses_incremental = v;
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
            ("scalesPageToFit", web_scales_to_fit),
            ("setScalesPageToFit:", web_set_scales_to_fit),
            ("keyboardDisplayRequiresUserAction", web_keyboard_requires_action),
            ("setKeyboardDisplayRequiresUserAction:", web_set_keyboard_requires_action),
            ("suppressesIncrementalRendering", web_suppresses_incremental),
            ("setSuppressesIncrementalRendering:", web_set_suppresses_incremental),
            ("dealloc", web_dealloc),
        ],
    },
];

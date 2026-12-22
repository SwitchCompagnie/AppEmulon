use crate::objc;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::ext;
use super::ext_get;
use super::ext_take;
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
    m.fw.uikit.webview_data.entry(this).or_insert(WebViewData { delegate: NIL, loading: false, inline_media: false, media_needs_action: true, media_airplay: true, scroll: NIL });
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

pub fn browser_user_agent(m: &Machine) -> String {
    let (model, os) = if super::device() == super::Device::IPad { ("iPad", "CPU OS") } else { ("iPhone", "CPU iPhone OS") };
    let release = super::device::os_release(m);
    let version = release.version.replace('.', "_");
    let build = release.build;
    format!("Mozilla/5.0 ({model}; {os} {version} like Mac OS X) AppleWebKit/534.46 (KHTML, like Gecko) Mobile/{build}")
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
    let ua = browser_user_agent(m);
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
    let (this, _sel, js): (Id, Sel, Id) = m.args();
    let src = if js == NIL { String::new() } else { crate::foundation::string::to_rust(m, js) };
    let ua = browser_user_agent(m);
    let out = crate::frameworks::javascriptcore::page_string(m, this, &ua, &src);
    let r = crate::foundation::string::new_autoreleased(m, &out);
    m.ret_u32(r);
}

fn js_exception_error(m: &mut Machine, message: &str) -> Id {
    let domain = crate::foundation::string::new_autoreleased(m, "WKErrorDomain");
    let desc_key = crate::foundation::string::get_or_constant(m, "NSLocalizedDescription");
    let desc = crate::foundation::string::new_autoreleased(m, "A JavaScript exception occurred");
    let msg_key = crate::foundation::string::get_or_constant(m, "WKJavaScriptExceptionMessage");
    let msg_val = crate::foundation::string::new_autoreleased(m, message);
    let info = crate::foundation::dictionary::new_dict(m, &[(desc_key, desc), (msg_key, msg_val)]);
    let info = objc::autorelease(m, info);
    let cls = objc::class_named(m, "NSError");
    msg(m, cls, "errorWithDomain:code:userInfo:", &[domain, 4, info])
}

fn wk_evaluate_js(m: &mut Machine) {
    let (this, _sel, js, completion): (Id, Sel, Id, GuestPtr) = m.args();
    let src = if js == NIL { String::new() } else { crate::foundation::string::to_rust(m, js) };
    let custom = wk(m, this).custom_user_agent;
    let custom = if custom == NIL { String::new() } else { crate::foundation::string::to_rust(m, custom) };
    let ua = if custom.is_empty() { browser_user_agent(m) } else { custom };
    let (result, error) = match crate::frameworks::javascriptcore::page_object(m, this, &ua, &src) {
        Ok(r) => (r, NIL),
        Err(crate::frameworks::javascriptcore::PageError::Exception(text)) => (NIL, js_exception_error(m, &text)),
        Err(crate::frameworks::javascriptcore::PageError::Unsupported) => {
            (NIL, crate::foundation::error::new_error(m, "WKErrorDomain", 5, "JavaScript execution returned a result of an unsupported type"))
        }
    };
    crate::foundation::runloop::call_block_later(m, completion, &[result, error]);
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

const MEDIA_TYPES_ALL: u32 = u32::MAX;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct WebConfiguration {
    content: Id,
    preferences: Id,
    process_pool: Id,
    data_store: Id,
    inline_media: bool,
    media_types: u32,
    airplay: bool,
    picture_in_picture: bool,
    selection_granularity: i32,
    suppresses_incremental: bool,
}

fn config(m: &mut Machine, this: Id) -> &mut WebConfiguration {
    if m.objc.host::<WebConfiguration>(this).is_none() {
        let ipad = super::device() == super::Device::IPad;
        m.objc.set_host(
            this,
            WebConfiguration {
                content: NIL,
                preferences: NIL,
                process_pool: NIL,
                data_store: NIL,
                inline_media: ipad,
                media_types: MEDIA_TYPES_ALL,
                airplay: true,
                picture_in_picture: true,
                selection_granularity: 0,
                suppresses_incremental: false,
            },
        );
    }
    m.objc.host_mut::<WebConfiguration>(this).expect("web view configuration")
}

#[derive(Clone, Copy)]
enum Part {
    Content,
    Preferences,
    ProcessPool,
    DataStore,
}

fn part_slot(c: &mut WebConfiguration, part: Part) -> &mut Id {
    match part {
        Part::Content => &mut c.content,
        Part::Preferences => &mut c.preferences,
        Part::ProcessPool => &mut c.process_pool,
        Part::DataStore => &mut c.data_store,
    }
}

fn configuration_part(m: &mut Machine, this: Id, part: Part) -> Id {
    let current = *part_slot(config(m, this), part);
    if current != NIL {
        return current;
    }
    let made = match part {
        Part::Content => objc::msg_class(m, "WKUserContentController", "new", &[]),
        Part::Preferences => objc::msg_class(m, "WKPreferences", "new", &[]),
        Part::ProcessPool => objc::msg_class(m, "WKProcessPool", "new", &[]),
        Part::DataStore => {
            let s = objc::msg_class(m, "WKWebsiteDataStore", "defaultDataStore", &[]);
            objc::retain(m, s)
        }
    };
    *part_slot(config(m, this), part) = made;
    made
}

fn set_configuration_part(m: &mut Machine, this: Id, part: Part, v: Id) {
    let v = objc::retain(m, v);
    let old = std::mem::replace(part_slot(config(m, this), part), v);
    objc::release(m, old);
}

fn configuration_user_content(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = configuration_part(m, this, Part::Content);
    m.ret_u32(r);
}

fn configuration_set_user_content(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    set_configuration_part(m, this, Part::Content, c);
}

fn configuration_preferences(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = configuration_part(m, this, Part::Preferences);
    m.ret_u32(r);
}

fn configuration_set_preferences(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_configuration_part(m, this, Part::Preferences, v);
}

fn configuration_process_pool(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = configuration_part(m, this, Part::ProcessPool);
    m.ret_u32(r);
}

fn configuration_set_process_pool(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_configuration_part(m, this, Part::ProcessPool, v);
}

fn configuration_data_store(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = configuration_part(m, this, Part::DataStore);
    m.ret_u32(r);
}

fn configuration_set_data_store(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_configuration_part(m, this, Part::DataStore, v);
}

macro_rules! configuration_bool {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = config(m, this).$field;
            m.ret_bool(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            config(m, this).$field = v;
        }
    };
}

configuration_bool!(configuration_inline_media, configuration_set_inline_media, inline_media);
configuration_bool!(configuration_airplay, configuration_set_airplay, airplay);
configuration_bool!(configuration_picture_in_picture, configuration_set_picture_in_picture, picture_in_picture);
configuration_bool!(configuration_suppresses_incremental, configuration_set_suppresses_incremental, suppresses_incremental);

fn configuration_requires_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = config(m, this).media_types != 0;
    m.ret_bool(r);
}

fn configuration_set_requires_action(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    config(m, this).media_types = if v { MEDIA_TYPES_ALL } else { 0 };
}

fn configuration_media_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = config(m, this).media_types;
    m.ret_u32(r);
}

fn configuration_set_media_types(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    config(m, this).media_types = v;
}

fn configuration_selection_granularity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = config(m, this).selection_granularity;
    m.ret_i32(r);
}

fn configuration_set_selection_granularity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    config(m, this).selection_granularity = v;
}

fn configuration_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    for part in [Part::Content, Part::Preferences, Part::ProcessPool, Part::DataStore] {
        configuration_part(m, this, part);
    }
    let data = config(m, this).clone();
    for o in [data.content, data.preferences, data.process_pool, data.data_store] {
        objc::retain(m, o);
    }
    let cls = objc::isa(m, this);
    let copy = objc::alloc_object(m, cls);
    m.objc.set_host(copy, data);
    m.ret_u32(copy);
}

fn configuration_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<WebConfiguration>(this).cloned() {
        crate::foundation::util::release_all(m, &[c.content, c.preferences, c.process_pool, c.data_store]);
    }
    objc::free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Preferences {
    javascript: bool,
    open_windows: bool,
    minimum_font_size: f32,
}

fn preferences(m: &mut Machine, this: Id) -> &mut Preferences {
    if m.objc.host::<Preferences>(this).is_none() {
        m.objc.set_host(this, Preferences { javascript: true, open_windows: false, minimum_font_size: 0.0 });
    }
    m.objc.host_mut::<Preferences>(this).expect("web preferences")
}

fn preferences_javascript(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = preferences(m, this).javascript;
    m.ret_bool(r);
}

fn preferences_set_javascript(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    preferences(m, this).javascript = v;
}

fn preferences_open_windows(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = preferences(m, this).open_windows;
    m.ret_bool(r);
}

fn preferences_set_open_windows(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    preferences(m, this).open_windows = v;
}

fn preferences_minimum_font_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = preferences(m, this).minimum_font_size;
    m.ret_f32(r);
}

fn preferences_set_minimum_font_size(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    preferences(m, this).minimum_font_size = v;
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NavigationAction {
    request: Id,
    frame: Id,
}

fn new_navigation_action(m: &mut Machine, request: Id) -> Id {
    let frame_cls = objc::class_named(m, "WKFrameInfo");
    let frame = objc::alloc_object(m, frame_cls);
    let req = objc::retain(m, request);
    m.objc.set_host(frame, FrameInfo { main: true, request: req });
    let cls = objc::class_named(m, "WKNavigationAction");
    let action = objc::alloc_object(m, cls);
    let req = objc::retain(m, request);
    m.objc.set_host(action, NavigationAction { request: req, frame });
    objc::autorelease(m, action)
}

fn action_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NavigationAction>(this).map(|a| a.request).unwrap_or(NIL);
    m.ret_u32(r);
}

fn action_navigation_type(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(-1);
}

fn action_frame(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NavigationAction>(this).map(|a| a.frame).unwrap_or(NIL);
    m.ret_u32(r);
}

fn action_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((r, f)) = m.objc.host::<NavigationAction>(this).map(|a| (a.request, a.frame)) {
        crate::foundation::util::release_all(m, &[r, f]);
    }
    objc::free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FrameInfo {
    main: bool,
    request: Id,
}

fn frame_is_main(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FrameInfo>(this).is_some_and(|f| f.main);
    m.ret_bool(r);
}

fn frame_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FrameInfo>(this).map(|f| f.request).unwrap_or(NIL);
    m.ret_u32(r);
}

fn frame_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(r) = m.objc.host::<FrameInfo>(this).map(|f| f.request) {
        objc::release(m, r);
    }
    objc::free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct DataStore {
    persistent: bool,
    cookies: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct DefaultDataStore(Id);

fn new_data_store(m: &mut Machine, cls: Id, persistent: bool) -> Id {
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, DataStore { persistent, cookies: NIL });
    o
}

fn store_default(m: &mut Machine) {
    let (_cls, _sel): (Id, Sel) = m.args();
    let key = objc::class_named(m, "WKWebsiteDataStore");
    if ext_get::<DefaultDataStore>(m, key).is_none() {
        let o = new_data_store(m, key, true);
        m.objc.refcounts.remove(&o);
        ext::<DefaultDataStore>(m, key).0 = o;
    }
    let r = ext_get::<DefaultDataStore>(m, key).map(|s| s.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn store_non_persistent(m: &mut Machine) {
    let (_cls, _sel): (Id, Sel) = m.args();
    let key = objc::class_named(m, "WKWebsiteDataStore");
    let o = new_data_store(m, key, false);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn store_is_persistent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<DataStore>(this).is_some_and(|s| s.persistent);
    m.ret_bool(r);
}

fn store_cookies(m: &mut Machine, this: Id) -> Id {
    let current = m.objc.host::<DataStore>(this).map(|s| s.cookies).unwrap_or(NIL);
    if current != NIL {
        return current;
    }
    let cls = objc::class_named(m, "WKHTTPCookieStore");
    let jar = objc::alloc_object(m, cls);
    m.objc.set_host(jar, CookieJar::default());
    if m.objc.host::<DataStore>(this).is_none() {
        m.objc.set_host(this, DataStore::default());
    }
    if let Some(s) = m.objc.host_mut::<DataStore>(this) {
        s.cookies = jar;
    }
    jar
}

fn store_cookie_store(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = store_cookies(m, this);
    m.ret_u32(r);
}

fn store_remove_data(m: &mut Machine) {
    let (this, _sel, types, since, completion): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let key = crate::foundation::string::get_or_constant(m, "WKWebsiteDataTypeCookies");
    let has_cookies = types != NIL && msg(m, types, "containsObject:", &[key]) & 0xff != 0;
    if has_cookies {
        let from = crate::foundation::date::interval_of(m, since);
        let jar = store_cookies(m, this);
        let gone: Vec<Id> = match m.objc.host_mut::<CookieJar>(jar) {
            Some(j) => {
                let (drop, keep): (Vec<_>, Vec<_>) = j.cookies.drain(..).partition(|(_, t)| *t >= from);
                j.cookies = keep;
                drop.into_iter().map(|(c, _)| c).collect()
            }
            None => Vec::new(),
        };
        crate::foundation::util::release_all(m, &gone);
    }
    crate::foundation::runloop::call_block_later(m, completion, &[]);
}

fn store_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<DataStore>(this).map(|s| s.cookies) {
        objc::release(m, c);
    }
    objc::free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CookieJar {
    cookies: Vec<(Id, f64)>,
}

fn cookie_part(m: &mut Machine, cookie: Id, sel: &str) -> String {
    let v = msg(m, cookie, sel, &[]);
    if v == NIL {
        String::new()
    } else {
        crate::foundation::string::to_rust(m, v)
    }
}

fn cookie_identity(m: &mut Machine, cookie: Id) -> (String, String, String) {
    (cookie_part(m, cookie, "name"), cookie_part(m, cookie, "domain").to_ascii_lowercase(), cookie_part(m, cookie, "path"))
}

fn jar_remove(m: &mut Machine, jar: Id, cookie: Id) {
    let ident = cookie_identity(m, cookie);
    let all: Vec<Id> = m.objc.host::<CookieJar>(jar).map(|j| j.cookies.iter().map(|c| c.0).collect()).unwrap_or_default();
    let mut gone = Vec::new();
    for c in all {
        if cookie_identity(m, c) == ident {
            gone.push(c);
        }
    }
    if let Some(j) = m.objc.host_mut::<CookieJar>(jar) {
        j.cookies.retain(|(c, _)| !gone.contains(c));
    }
    crate::foundation::util::release_all(m, &gone);
}

fn cookies_get_all(m: &mut Machine) {
    let (this, _sel, completion): (Id, Sel, GuestPtr) = m.args();
    let list: Vec<Id> = m.objc.host::<CookieJar>(this).map(|j| j.cookies.iter().map(|c| c.0).collect()).unwrap_or_default();
    let arr = crate::foundation::array::new_array_autoreleased(m, &list);
    crate::foundation::runloop::call_block_later(m, completion, &[arr]);
}

fn cookies_set(m: &mut Machine) {
    let (this, _sel, cookie, completion): (Id, Sel, Id, GuestPtr) = m.args();
    if cookie != NIL {
        jar_remove(m, this, cookie);
        let c = objc::retain(m, cookie);
        let now = crate::foundation::date::now_reference();
        if m.objc.host::<CookieJar>(this).is_none() {
            m.objc.set_host(this, CookieJar::default());
        }
        if let Some(j) = m.objc.host_mut::<CookieJar>(this) {
            j.cookies.push((c, now));
        }
    }
    crate::foundation::runloop::call_block_later(m, completion, &[]);
}

fn cookies_delete(m: &mut Machine) {
    let (this, _sel, cookie, completion): (Id, Sel, Id, GuestPtr) = m.args();
    if cookie != NIL {
        jar_remove(m, this, cookie);
    }
    crate::foundation::runloop::call_block_later(m, completion, &[]);
}

fn cookies_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let all: Vec<Id> = m.objc.host::<CookieJar>(this).map(|j| j.cookies.iter().map(|c| c.0).collect()).unwrap_or_default();
    crate::foundation::util::release_all(m, &all);
    objc::free_object(m, this);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Pending {
    navigation: Id,
    request: Id,
    content: bool,
    decision: GuestPtr,
    started: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct WkView {
    configuration: Id,
    navigation_delegate: Id,
    ui_delegate: Id,
    url: Id,
    loading: bool,
    progress: f64,
    custom_user_agent: Id,
    link_preview: bool,
    gestures: bool,
    scroll: Id,
    last_content: bool,
    pending: Option<Pending>,
}

fn wk(m: &mut Machine, this: Id) -> &mut WkView {
    ext::<WkView>(m, this)
}

fn kvo(m: &mut Machine, this: Id, key: &str, will: bool) {
    let k = crate::foundation::string::get_or_constant(m, key);
    msg(m, this, if will { "willChangeValueForKey:" } else { "didChangeValueForKey:" }, &[k]);
}

fn set_load_state(m: &mut Machine, this: Id, loading: bool, progress: f64) {
    let (was_loading, was_progress) = {
        let w = wk(m, this);
        (w.loading, w.progress)
    };
    let mut keys = Vec::new();
    if was_loading != loading {
        keys.push("loading");
    }
    if was_progress != progress {
        keys.push("estimatedProgress");
    }
    for k in &keys {
        kvo(m, this, k, true);
    }
    let w = wk(m, this);
    w.loading = loading;
    w.progress = progress;
    for k in keys.iter().rev() {
        kvo(m, this, k, false);
    }
}

fn set_url(m: &mut Machine, this: Id, url: Id) {
    if wk(m, this).url == url {
        return;
    }
    kvo(m, this, "URL", true);
    let url = objc::retain(m, url);
    let old = std::mem::replace(&mut wk(m, this).url, url);
    objc::release(m, old);
    kvo(m, this, "URL", false);
}

fn wk_setup(m: &mut Machine, this: Id, configuration: Id) {
    let copy = msg(m, configuration, "copy", &[]);
    let link_preview = super::linked_sdk_major(m) >= 10;
    let w = wk(m, this);
    w.configuration = copy;
    w.link_preview = link_preview;
    let white = super::color::new_color(m, super::color::ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
    match m.objc.host_mut::<super::view::ViewData>(this) {
        Some(v) if v.background == NIL => v.background = white,
        _ => objc::release(m, white),
    }
}

fn rect_args(f: super::geometry::Rect) -> [u32; 4] {
    [f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]
}

fn wk_init_with_configuration(m: &mut Machine) {
    let (this, _sel, f, configuration): (Id, Sel, super::geometry::Rect, Id) = m.args();
    if configuration == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "Configuration cannot be nil");
    }
    let r = super::scroll::call_view(m, this, "initWithFrame:", &rect_args(f));
    if r != NIL {
        wk_setup(m, r, configuration);
    }
    m.ret_u32(r);
}

fn wk_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, super::geometry::Rect) = m.args();
    let r = super::scroll::call_view(m, this, "initWithFrame:", &rect_args(f));
    if r != NIL {
        let configuration = objc::msg_class(m, "WKWebViewConfiguration", "new", &[]);
        wk_setup(m, r, configuration);
        objc::release(m, configuration);
    }
    m.ret_u32(r);
}

fn wk_configuration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = wk(m, this).configuration;
    let r = if c == NIL {
        NIL
    } else {
        let copy = msg(m, c, "copy", &[]);
        objc::autorelease(m, copy)
    };
    m.ret_u32(r);
}

fn wk_navigation_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).navigation_delegate;
    m.ret_u32(r);
}

fn wk_set_navigation_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    wk(m, this).navigation_delegate = d;
}

fn wk_ui_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).ui_delegate;
    m.ret_u32(r);
}

fn wk_set_ui_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    wk(m, this).ui_delegate = d;
}

fn drop_pending(m: &mut Machine, this: Id) -> Option<Pending> {
    let p = wk(m, this).pending.take()?;
    for name in ["_appemulonDecideNavigation:", "_appemulonRespondNavigation:", "_appemulonFailNavigation:"] {
        let s = objc::sel(m, name);
        crate::foundation::runloop::cancel_perform(m, this, Some((s, NIL)));
    }
    if let Some(r) = ext_take::<ContentResponse>(m, this) {
        objc::release(m, r.0);
    }
    Some(p)
}

fn release_pending(m: &mut Machine, p: Pending) {
    crate::foundation::util::release_all(m, &[p.navigation, p.request]);
}

fn cancel_navigation(m: &mut Machine, this: Id) {
    let Some(p) = drop_pending(m, this) else {
        return;
    };
    if p.started {
        set_load_state(m, this, false, 1.0);
        let d = wk(m, this).navigation_delegate;
        if d != NIL && objc::responds_to(m, d, "webView:didFailProvisionalNavigation:withError:") {
            let e = crate::foundation::error::new_error(m, "NSURLErrorDomain", -999, "cancelled");
            msg(m, d, "webView:didFailProvisionalNavigation:withError:", &[this, p.navigation, e]);
        }
    }
    release_pending(m, p);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ContentResponse(Id);

fn start_content_navigation(m: &mut Machine, this: Id, request: Id, mime: &str, encoding: Option<&str>, length: i64) -> Id {
    let navigation = start_navigation(m, this, request, true);
    let url = msg(m, request, "URL", &[]);
    let mime = crate::foundation::string::get_or_constant(m, mime);
    let encoding = encoding.map(|e| crate::foundation::string::get_or_constant(m, e)).unwrap_or(NIL);
    let response = objc::msg_class(m, "NSURLResponse", "alloc", &[]);
    let response = msg(m, response, "initWithURL:MIMEType:expectedContentLength:textEncodingName:", &[url, mime, length.clamp(i32::MIN as i64, i32::MAX as i64) as i32 as u32, encoding]);
    ext::<ContentResponse>(m, this).0 = response;
    navigation
}

fn start_navigation(m: &mut Machine, this: Id, request: Id, content: bool) -> Id {
    cancel_navigation(m, this);
    let url = msg(m, request, "URL", &[]);
    set_url(m, this, url);
    let cls = objc::class_named(m, "WKNavigation");
    let navigation = objc::alloc_object(m, cls);
    let request = objc::retain(m, request);
    let w = wk(m, this);
    w.last_content = content;
    w.pending = Some(Pending { navigation, request, content, decision: 0, started: false });
    let s = objc::sel(m, "_appemulonDecideNavigation:");
    crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
    objc::retain(m, navigation);
    objc::autorelease(m, navigation)
}

fn decision_block(m: &mut Machine, this: Id) -> GuestPtr {
    if m.fw.uikit.web_decision_fn == 0 {
        m.fw.uikit.web_decision_fn = crate::dyld::host_fn_trampoline(m, "<WKWebView navigation decision handler>", wk_decision_made);
    }
    let invoke = m.fw.uikit.web_decision_fn;
    let b = m.heap.alloc(32);
    let cls = objc::class_named(m, "__NSMallocBlock__");
    let mem = m.mem_mut();
    mem.write_u32(b, cls);
    mem.write_u32(b + 4, (1 << 24) | 2);
    mem.write_u32(b + 8, 0);
    mem.write_u32(b + 12, invoke);
    mem.write_u32(b + 16, b + 24);
    mem.write_u32(b + 20, this);
    mem.write_u32(b + 24, 0);
    mem.write_u32(b + 28, 24);
    b
}

fn wk_decide_navigation(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let Some(p) = wk(m, this).pending else {
        return;
    };
    let d = wk(m, this).navigation_delegate;
    if d != NIL && objc::responds_to(m, d, "webView:decidePolicyForNavigationAction:decisionHandler:") {
        let action = new_navigation_action(m, p.request);
        let block = decision_block(m, this);
        if let Some(q) = wk(m, this).pending.as_mut() {
            q.decision = block;
        }
        msg(m, d, "webView:decidePolicyForNavigationAction:decisionHandler:", &[this, action, block]);
        crate::libc::blocks::release_block(m, block);
    } else {
        begin_provisional(m, this);
    }
}

fn wk_decision_made(m: &mut Machine) {
    let (block, policy): (GuestPtr, i32) = m.args();
    let this = m.mem().read_u32(block + 20);
    let Some(p) = ext_get::<WkView>(m, this).and_then(|w| w.pending).filter(|p| p.decision == block) else {
        return;
    };
    if p.started {
        response_decided(m, this, policy);
    } else if policy == 1 {
        begin_provisional(m, this);
    } else if let Some(p) = drop_pending(m, this) {
        release_pending(m, p);
    }
}

fn begin_provisional(m: &mut Machine, this: Id) {
    let Some(p) = wk(m, this).pending.as_mut().map(|p| {
        p.decision = 0;
        p.started = true;
        *p
    }) else {
        return;
    };
    set_load_state(m, this, true, 0.1);
    let d = wk(m, this).navigation_delegate;
    if d != NIL && objc::responds_to(m, d, "webView:didStartProvisionalNavigation:") {
        msg(m, d, "webView:didStartProvisionalNavigation:", &[this, p.navigation]);
    }
    if wk(m, this).pending.is_some_and(|q| q.navigation == p.navigation) {
        let next = if ext_get::<ContentResponse>(m, this).is_some_and(|r| r.0 != NIL) { "_appemulonRespondNavigation:" } else { "_appemulonFailNavigation:" };
        let s = objc::sel(m, next);
        crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct NavigationResponse {
    response: Id,
    main: bool,
}

fn wk_respond_navigation(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let response = ext_get::<ContentResponse>(m, this).map(|r| r.0).unwrap_or(NIL);
    if wk(m, this).pending.is_none() || response == NIL {
        return;
    }
    let d = wk(m, this).navigation_delegate;
    if d == NIL || !objc::responds_to(m, d, "webView:decidePolicyForNavigationResponse:decisionHandler:") {
        response_decided(m, this, 1);
        return;
    }
    let cls = objc::class_named(m, "WKNavigationResponse");
    let o = objc::alloc_object(m, cls);
    let response = objc::retain(m, response);
    m.objc.set_host(o, NavigationResponse { response, main: true });
    let o = objc::autorelease(m, o);
    let block = decision_block(m, this);
    if let Some(q) = wk(m, this).pending.as_mut() {
        q.decision = block;
    }
    msg(m, d, "webView:decidePolicyForNavigationResponse:decisionHandler:", &[this, o, block]);
    crate::libc::blocks::release_block(m, block);
}

fn response_decided(m: &mut Machine, this: Id, policy: i32) {
    if let Some(q) = wk(m, this).pending.as_mut() {
        q.decision = 0;
    }
    if let Some(r) = ext_take::<ContentResponse>(m, this) {
        objc::release(m, r.0);
    }
    if policy == 1 {
        let s = objc::sel(m, "_appemulonFailNavigation:");
        crate::foundation::runloop::schedule_perform(m, this, s, NIL, 0.0);
    } else {
        fail_pending(m, this, "WebKitErrorDomain", 102, "Frame load interrupted");
    }
}

fn response_response(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NavigationResponse>(this).map(|n| n.response).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_is_main(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<NavigationResponse>(this).is_some_and(|n| n.main);
    m.ret_bool(r);
}

pub fn webkit_shows_mime(mime: &str) -> bool {
    let mime = mime.to_ascii_lowercase();
    (mime.starts_with("text/") && mime != "text/calendar" && mime != "text/vcard")
        || mime.starts_with("image/")
        || ["application/xhtml+xml", "application/xml", "application/pdf", "application/json", "application/javascript", "application/x-javascript", "image/svg+xml"].contains(&mime.as_str())
}

fn response_can_show(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let response = m.objc.host::<NavigationResponse>(this).map(|n| n.response).unwrap_or(NIL);
    let mime = if response == NIL { NIL } else { msg(m, response, "MIMEType", &[]) };
    let r = mime != NIL && webkit_shows_mime(&crate::foundation::string::to_rust(m, mime));
    m.ret_bool(r);
}

fn response_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(r) = m.objc.host::<NavigationResponse>(this).map(|n| n.response) {
        objc::release(m, r);
    }
    objc::free_object(m, this);
}

fn wk_fail_navigation(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let Some(content) = wk(m, this).pending.map(|p| p.content) else {
        return;
    };
    if content {
        fail_pending(m, this, "WebKitErrorDomain", 100, "AppEmulon has no HTML engine, so this content can't be shown.");
    } else {
        fail_pending(m, this, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
    }
}

fn fail_pending(m: &mut Machine, this: Id, domain: &str, code: i32, text: &str) {
    let Some(p) = wk(m, this).pending.take() else {
        return;
    };
    set_load_state(m, this, false, 1.0);
    let d = wk(m, this).navigation_delegate;
    if d != NIL && objc::responds_to(m, d, "webView:didFailProvisionalNavigation:withError:") {
        let e = crate::foundation::error::new_error(m, domain, code, text);
        msg(m, d, "webView:didFailProvisionalNavigation:withError:", &[this, p.navigation, e]);
    }
    release_pending(m, p);
}

fn content_request(m: &mut Machine, base: Id) -> Id {
    let url = if base == NIL { crate::foundation::url::new_url(m, "about:blank") } else { base };
    objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[url])
}

fn wk_load_request(m: &mut Machine) {
    let (this, _sel, request): (Id, Sel, Id) = m.args();
    if request == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[WKWebView loadRequest:]: request cannot be nil");
    }
    let r = start_navigation(m, this, request, false);
    m.ret_u32(r);
}

fn wk_load_html(m: &mut Machine) {
    let (this, _sel, html, base): (Id, Sel, Id, Id) = m.args();
    let request = content_request(m, base);
    let length = if html == NIL { 0 } else { crate::foundation::string::to_rust(m, html).len() as i64 };
    let r = start_content_navigation(m, this, request, "text/html", Some("UTF-8"), length);
    m.ret_u32(r);
}

fn wk_load_data(m: &mut Machine) {
    let (this, _sel, data, mime, encoding, base): (Id, Sel, Id, Id, Id, Id) = m.args();
    let request = content_request(m, base);
    let length = if data == NIL { 0 } else { msg(m, data, "length", &[]) as i64 };
    let mime = if mime == NIL { "application/octet-stream".to_string() } else { crate::foundation::string::to_rust(m, mime) };
    let encoding = if encoding == NIL { None } else { Some(crate::foundation::string::to_rust(m, encoding)) };
    let r = start_content_navigation(m, this, request, &mime, encoding.as_deref(), length);
    m.ret_u32(r);
}

fn require_file_url(m: &mut Machine, url: Id) {
    if url != NIL && msg(m, url, "isFileURL", &[]) & 0xff != 0 {
        return;
    }
    let text = if url == NIL {
        "(null)".to_string()
    } else {
        let s = msg(m, url, "absoluteString", &[]);
        if s == NIL { String::new() } else { crate::foundation::string::to_rust(m, s) }
    };
    objc::raise_exception(m, "NSInvalidArgumentException", &format!("{text} is not a file URL"));
}

fn wk_load_file_url(m: &mut Machine) {
    let (this, _sel, url, access): (Id, Sel, Id, Id) = m.args();
    require_file_url(m, url);
    require_file_url(m, access);
    let request = objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[url]);
    let path = msg(m, url, "path", &[]);
    let path = if path == NIL { String::new() } else { crate::foundation::string::to_rust(m, path) };
    let ext = std::path::Path::new(&path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime = crate::frameworks::security::mime_for_extension(&ext).unwrap_or("application/octet-stream");
    let length = m.fs.resolve(&path).and_then(|h| std::fs::metadata(&h.host).ok()).map(|md| md.len() as i64).unwrap_or(-1);
    let r = start_content_navigation(m, this, request, mime, None, length);
    m.ret_u32(r);
}

fn wk_reload(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (url, content) = {
        let w = wk(m, this);
        (w.url, w.last_content)
    };
    let r = if url == NIL {
        NIL
    } else {
        let request = objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[url]);
        start_navigation(m, this, request, content)
    };
    m.ret_u32(r);
}

fn wk_stop_loading(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    cancel_navigation(m, this);
}

fn wk_go(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn wk_can_go(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn wk_is_loading(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).loading;
    m.ret_bool(r);
}

fn wk_estimated_progress(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).progress;
    m.ret_f64(r);
}

fn wk_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).url;
    m.ret_u32(r);
}

fn wk_title(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn wk_scroll_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if wk(m, this).scroll == NIL {
        let b = super::view::bounds_of(m, this);
        let sv = objc::msg_class(m, "UIScrollView", "alloc", &[]);
        let sv = msg(m, sv, "initWithFrame:", &[0f32.to_bits(), 0f32.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        msg(m, sv, "setAutoresizingMask:", &[18]);
        super::view::add_subview(m, this, sv);
        objc::release(m, sv);
        wk(m, this).scroll = sv;
    }
    let r = wk(m, this).scroll;
    m.ret_u32(r);
}

fn wk_custom_user_agent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).custom_user_agent;
    m.ret_u32(r);
}

fn wk_set_custom_user_agent(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut wk(m, this).custom_user_agent, v);
    objc::release(m, old);
}

fn wk_allows_link_preview(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).link_preview;
    m.ret_bool(r);
}

fn wk_set_allows_link_preview(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    wk(m, this).link_preview = v;
}

fn wk_back_forward_gestures(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = wk(m, this).gestures;
    m.ret_bool(r);
}

fn wk_set_back_forward_gestures(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    wk(m, this).gestures = v;
}

fn wk_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(w) = super::ext_take::<WkView>(m, this) {
        crate::foundation::runloop::cancel_perform(m, this, None);
        let mut all = vec![w.configuration, w.url, w.custom_user_agent];
        if let Some(p) = w.pending {
            all.extend([p.navigation, p.request]);
        }
        crate::foundation::util::release_all(m, &all);
    }
    crate::frameworks::javascriptcore::drop_page(m, this);
    super::scroll::call_view(m, this, "dealloc", &[]);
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
    ClassTemplate {
        name: "WKWebView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", wk_init_with_frame),
            ("initWithFrame:configuration:", wk_init_with_configuration),
            ("configuration", wk_configuration),
            ("navigationDelegate", wk_navigation_delegate),
            ("setNavigationDelegate:", wk_set_navigation_delegate),
            ("UIDelegate", wk_ui_delegate),
            ("setUIDelegate:", wk_set_ui_delegate),
            ("loadRequest:", wk_load_request),
            ("loadHTMLString:baseURL:", wk_load_html),
            ("loadData:MIMEType:characterEncodingName:baseURL:", wk_load_data),
            ("loadFileURL:allowingReadAccessToURL:", wk_load_file_url),
            ("reload", wk_reload),
            ("reloadFromOrigin", wk_reload),
            ("stopLoading", wk_stop_loading),
            ("goBack", wk_go),
            ("goForward", wk_go),
            ("canGoBack", wk_can_go),
            ("canGoForward", wk_can_go),
            ("hasOnlySecureContent", wk_can_go),
            ("isLoading", wk_is_loading),
            ("estimatedProgress", wk_estimated_progress),
            ("URL", wk_url),
            ("title", wk_title),
            ("scrollView", wk_scroll_view),
            ("evaluateJavaScript:completionHandler:", wk_evaluate_js),
            ("customUserAgent", wk_custom_user_agent),
            ("setCustomUserAgent:", wk_set_custom_user_agent),
            ("allowsLinkPreview", wk_allows_link_preview),
            ("setAllowsLinkPreview:", wk_set_allows_link_preview),
            ("allowsBackForwardNavigationGestures", wk_back_forward_gestures),
            ("setAllowsBackForwardNavigationGestures:", wk_set_back_forward_gestures),
            ("_appemulonDecideNavigation:", wk_decide_navigation),
            ("_appemulonRespondNavigation:", wk_respond_navigation),
            ("_appemulonFailNavigation:", wk_fail_navigation),
            ("dealloc", wk_dealloc),
        ],
    },
    ClassTemplate {
        name: "WKWebViewConfiguration",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("userContentController", configuration_user_content),
            ("setUserContentController:", configuration_set_user_content),
            ("preferences", configuration_preferences),
            ("setPreferences:", configuration_set_preferences),
            ("processPool", configuration_process_pool),
            ("setProcessPool:", configuration_set_process_pool),
            ("websiteDataStore", configuration_data_store),
            ("setWebsiteDataStore:", configuration_set_data_store),
            ("allowsInlineMediaPlayback", configuration_inline_media),
            ("setAllowsInlineMediaPlayback:", configuration_set_inline_media),
            ("allowsAirPlayForMediaPlayback", configuration_airplay),
            ("setAllowsAirPlayForMediaPlayback:", configuration_set_airplay),
            ("mediaPlaybackAllowsAirPlay", configuration_airplay),
            ("setMediaPlaybackAllowsAirPlay:", configuration_set_airplay),
            ("allowsPictureInPictureMediaPlayback", configuration_picture_in_picture),
            ("setAllowsPictureInPictureMediaPlayback:", configuration_set_picture_in_picture),
            ("suppressesIncrementalRendering", configuration_suppresses_incremental),
            ("setSuppressesIncrementalRendering:", configuration_set_suppresses_incremental),
            ("requiresUserActionForMediaPlayback", configuration_requires_action),
            ("setRequiresUserActionForMediaPlayback:", configuration_set_requires_action),
            ("mediaPlaybackRequiresUserAction", configuration_requires_action),
            ("setMediaPlaybackRequiresUserAction:", configuration_set_requires_action),
            ("mediaTypesRequiringUserActionForPlayback", configuration_media_types),
            ("setMediaTypesRequiringUserActionForPlayback:", configuration_set_media_types),
            ("selectionGranularity", configuration_selection_granularity),
            ("setSelectionGranularity:", configuration_set_selection_granularity),
            ("copyWithZone:", configuration_copy),
            ("dealloc", configuration_dealloc),
        ],
    },
    ClassTemplate {
        name: "WKPreferences",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("javaScriptEnabled", preferences_javascript),
            ("setJavaScriptEnabled:", preferences_set_javascript),
            ("javaScriptCanOpenWindowsAutomatically", preferences_open_windows),
            ("setJavaScriptCanOpenWindowsAutomatically:", preferences_set_open_windows),
            ("minimumFontSize", preferences_minimum_font_size),
            ("setMinimumFontSize:", preferences_set_minimum_font_size),
        ],
    },
    ClassTemplate { name: "WKProcessPool", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "WKNavigation", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "WKNavigationAction",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("request", action_request),
            ("navigationType", action_navigation_type),
            ("sourceFrame", action_frame),
            ("targetFrame", action_frame),
            ("dealloc", action_dealloc),
        ],
    },
    ClassTemplate {
        name: "WKNavigationResponse",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("response", response_response),
            ("isForMainFrame", response_is_main),
            ("canShowMIMEType", response_can_show),
            ("dealloc", response_dealloc),
        ],
    },
    ClassTemplate {
        name: "WKFrameInfo",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("isMainFrame", frame_is_main), ("request", frame_request), ("dealloc", frame_dealloc)],
    },
    ClassTemplate {
        name: "WKHTTPCookieStore",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("getAllCookies:", cookies_get_all),
            ("setCookie:completionHandler:", cookies_set),
            ("deleteCookie:completionHandler:", cookies_delete),
            ("dealloc", cookies_dealloc),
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
    ClassTemplate {
        name: "WKWebsiteDataStore",
        superclass: Some("NSObject"),
        class_methods: &[("defaultDataStore", store_default), ("nonPersistentDataStore", store_non_persistent)],
        instance_methods: &[
            ("isPersistent", store_is_persistent),
            ("httpCookieStore", store_cookie_store),
            ("removeDataOfTypes:modifiedSince:completionHandler:", store_remove_data),
            ("dealloc", store_dealloc),
        ],
    },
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
    crate::frameworks::javascriptcore::drop_page(m, this);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn configuration_copies_share_parts_and_keep_media_defaults() {
        let mut b = Bench::new();
        let c = b.class_msg("WKWebViewConfiguration", "new", &[]);
        let prefs = b.msg(c, "preferences", &[]);
        assert_ne!(prefs, NIL);
        assert_eq!(b.msg(prefs, "javaScriptEnabled", &[]) & 0xff, 1);
        assert_eq!(b.msg(c, "requiresUserActionForMediaPlayback", &[]) & 0xff, 1);
        b.msg(c, "setRequiresUserActionForMediaPlayback:", &[0]);
        assert_eq!(b.msg(c, "mediaTypesRequiringUserActionForPlayback", &[]), 0);
        let copy = b.msg(c, "copy", &[]);
        assert_ne!(copy, c);
        assert_eq!(b.msg(copy, "preferences", &[]), prefs);
        assert_eq!(b.msg(copy, "mediaTypesRequiringUserActionForPlayback", &[]), 0);
        let store = b.msg(copy, "websiteDataStore", &[]);
        let default_store = b.class_msg("WKWebsiteDataStore", "defaultDataStore", &[]);
        assert_eq!(store, default_store);
        assert_eq!(b.msg(store, "isPersistent", &[]) & 0xff, 1);
        let private = b.class_msg("WKWebsiteDataStore", "nonPersistentDataStore", &[]);
        assert_eq!(b.msg(private, "isPersistent", &[]) & 0xff, 0);
    }

    #[derive(Default, serde::Serialize, serde::Deserialize)]
    struct Seen {
        response: Id,
        block: GuestPtr,
        error_code: i32,
        failures: u32,
    }

    fn seen_response(m: &mut Machine) {
        let (this, _sel, _web, response, block): (Id, Sel, Id, Id, GuestPtr) = m.args();
        let response = objc::retain(m, response);
        let block = crate::libc::blocks::copy_block(m, block);
        let s = ext::<Seen>(m, this);
        s.response = response;
        s.block = block;
    }

    fn seen_failure(m: &mut Machine) {
        let (this, _sel, _web, _navigation, error): (Id, Sel, Id, Id, Id) = m.args();
        let code = msg(m, error, "code", &[]) as i32;
        let s = ext::<Seen>(m, this);
        s.error_code = code;
        s.failures += 1;
    }

    fn navigation_delegate(b: &mut Bench) -> Id {
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchNavigationDelegate");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let types = b.cstr("v@:@@@");
        for (sel, f) in [("webView:decidePolicyForNavigationResponse:decisionHandler:", seen_response as crate::HostFn), ("webView:didFailProvisionalNavigation:withError:", seen_failure)] {
            let s = objc::sel(&mut b.m, sel);
            let imp = crate::dyld::host_fn_trampoline(&mut b.m, sel, f);
            b.call_u32("_class_addMethod", &[cls, s, imp, types]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        b.call_u32("_class_createInstance", &[cls, 0])
    }

    #[test]
    fn content_loads_ask_the_delegate_about_their_response() {
        let mut b = Bench::new();
        let delegate = navigation_delegate(&mut b);
        let web = b.class_msg("WKWebView", "alloc", &[]);
        let web = b.msg(web, "initWithFrame:", &[0, 0, 100f32.to_bits(), 100f32.to_bits()]);
        b.msg(web, "setNavigationDelegate:", &[delegate]);
        let html = b.string("<p>hi</p>");
        b.msg(web, "loadHTMLString:baseURL:", &[html, 0]);
        b.msg(web, "_appemulonDecideNavigation:", &[0]);
        b.msg(web, "_appemulonRespondNavigation:", &[0]);
        let (response, block) = ext_get::<Seen>(&b.m, delegate).map(|s| (s.response, s.block)).expect("response asked");
        assert_eq!(b.msg(response, "isForMainFrame", &[]) & 0xff, 1);
        assert_eq!(b.msg(response, "canShowMIMEType", &[]) & 0xff, 1);
        let inner = b.msg(response, "response", &[]);
        let mime = b.msg(inner, "MIMEType", &[]);
        assert_eq!(b.string_of(mime).as_deref(), Some("text/html"));
        assert_eq!(b.msg(inner, "expectedContentLength", &[]), 9);
        let invoke = b.read_u32(block + 12);
        b.m.call_guest(invoke, &[block, 0]);
        let seen = ext_get::<Seen>(&b.m, delegate).expect("seen");
        assert_eq!((seen.failures, seen.error_code), (1, 102));
        assert_eq!(b.msg(web, "isLoading", &[]) & 0xff, 0);
        assert!(webkit_shows_mime("image/png"));
        assert!(!webkit_shows_mime("application/zip"));
    }
}

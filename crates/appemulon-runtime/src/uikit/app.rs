use crate::foundation::{notification, string};
use crate::objc::{self, alloc_object, msg, msg_class, responds_to, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn fire_animation_stops(m: &mut Machine) {
    let now = m.now_seconds();
    let mut due = Vec::new();
    let mut i = 0;
    while i < m.fw.uikit.pending_stops.len() {
        if m.fw.uikit.pending_stops[i].0 <= now {
            due.push(m.fw.uikit.pending_stops.remove(i));
        } else {
            i += 1;
        }
    }
    for (_, target, s, args, held) in due {
        objc::msg_send(m, target, s, &args);
        if let Some(&anim_id) = args.first() {
            objc::release(m, anim_id);
        }
        objc::release(m, target);
        objc::release(m, held);
    }
}

pub fn pump_host(m: &mut Machine) {
    let p = m.phase_start();
    fire_animation_stops(m);
    super::notifications::deliver_due(m);
    m.phase_end(3, p);
    let p = m.phase_start();
    let windows = m.fw.uikit.windows.clone();
    for w in windows {
        super::view::layout_tree(m, w);
    }
    m.phase_end(1, p);
    let p = m.phase_start();
    crate::frameworks::audio::deliver_finished(m);
    crate::frameworks::audiounit::pump_audio_threads(m);
    crate::frameworks::capture::tick(m);
    m.phase_end(3, p);
    let p = m.phase_start();
    super::displaylink::fire_display_links(m);
    super::glkit::tick(m);
    m.phase_end(2, p);
    let p = m.phase_start();
    super::accelerometer::deliver_accelerometer(m);
    super::scroll::animate_scroll_views(m);
    crate::frameworks::movieplayer::tick_movies(m);
    crate::frameworks::avplayback::tick(m);
    super::textinput::tick(m);
    super::gesture::tick(m);
    super::animation::tick(m);
    super::quartz::tick(m);
    m.phase_end(3, p);
    let p = m.phase_start();
    super::compositor::tick(m);
    m.phase_end(4, p);
    let p = m.phase_start();
    pump_events(m);
    m.phase_end(5, p);
}

fn pump_events(m: &mut Machine) {
    let now = m.now_seconds();
    let typing = super::textinput::is_text_input(m, m.fw.uikit.first_responder);
    let Some(host) = m.fw.uikit.host.as_mut() else {
        return;
    };
    host.set_typing(typing);
    let mut i = 0;
    while i < m.options.pad_script.len() {
        if now >= m.options.pad_script[i].0 {
            host.inject_pad(m.options.pad_script.remove(i).1);
        } else {
            i += 1;
        }
    }
    let mut i = 0;
    while i < m.options.key_script.len() {
        if now >= m.options.key_script[i].0 {
            let (_, name, down) = m.options.key_script.remove(i);
            host.inject_key(&name, down);
        } else {
            i += 1;
        }
    }
    if let Some(phone) = &m.fw.uikit.phone {
        crate::phone::sync(phone, host);
    }
    let mut events = host.pump();
    pump_phone(m, &mut events);
    let now = m.now_seconds();
    let mut i = 0;
    let (dw, dh) = super::display_size(m);
    while i < m.options.center_taps.len() {
        let t = m.options.center_taps[i];
        if now >= t {
            m.options.center_taps.remove(i);
            m.options.taps.push((dw / 2.0, dh / 2.0, t));
        } else {
            i += 1;
        }
    }
    let mut i = 0;
    while i < m.options.taps.len() {
        let (x, y, t) = m.options.taps[i];
        if now >= t {
            m.options.taps.remove(i);
            events.push(appemulon_host::HostEvent::Touch { phase: appemulon_host::TouchPhase::Began, x: x / dw, y: y / dh });
            m.options.tap_releases.push((x, y, now + 0.1));
        } else {
            i += 1;
        }
    }
    let mut i = 0;
    while i < m.options.tap_releases.len() {
        let (x, y, t) = m.options.tap_releases[i];
        if now >= t {
            m.options.tap_releases.remove(i);
            events.push(appemulon_host::HostEvent::Touch { phase: appemulon_host::TouchPhase::Ended, x: x / dw, y: y / dh });
        } else {
            i += 1;
        }
    }
    for e in events {
        match e {
            appemulon_host::HostEvent::Touch { phase, x, y } => super::touch::handle_host_touch(m, 0, phase, x, y),
            appemulon_host::HostEvent::Finger { id, phase, x, y } => super::touch::handle_host_touch(m, id, phase, x, y),
            appemulon_host::HostEvent::Lean { x, y } => {
                m.fw.uikit.lean = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
                if m.options.trace {
                    let (gx, gy, gz) = crate::frameworks::devices::gravity(m);
                    crate::libc::write_stderr(format!("[trace] controller tilt ({x:.2}, {y:.2}) gravity ({gx:.3}, {gy:.3}, {gz:.3})\n").as_bytes());
                }
            }
            appemulon_host::HostEvent::Text(t) => super::textinput::insert_text(m, &t),
            appemulon_host::HostEvent::Key(k) => super::textinput::key(m, k),
            appemulon_host::HostEvent::RotateDevice => rotate_device(m),
            appemulon_host::HostEvent::Pad(input) => crate::frameworks::gamecontroller::handle_input(m, input),
            appemulon_host::HostEvent::Quit => terminate(m),
        }
    }
}

fn pump_phone(m: &mut Machine, events: &mut Vec<appemulon_host::HostEvent>) {
    let Some(phone) = m.fw.uikit.phone.clone() else {
        return;
    };
    let (dw, dh) = super::display_size(m);
    let Ok(mut sh) = phone.lock() else {
        return;
    };
    sh.display = (dw.round() as u32, dh.round() as u32);
    sh.orientation = m.fw.uikit.device_orientation;
    for (id, phase, x, y) in sh.touches.drain(..) {
        events.push(appemulon_host::HostEvent::Finger { id, phase, x, y });
    }
    m.fw.uikit.phone_gravity = sh.gravity.map(|g| (g[0], g[1], g[2]));
    m.fw.uikit.phone_rotation = (sh.rotation[0], sh.rotation[1], sh.rotation[2]);
    let points = sh.held_points();
    drop(sh);
    if let Some(host) = m.fw.uikit.host.as_mut() {
        host.set_touch_points(points);
    }
}

fn orientation_file(m: &Machine) -> std::path::PathBuf {
    let mut name = m.bundle.sandbox.as_os_str().to_owned();
    name.push(".orientation");
    std::path::PathBuf::from(name)
}

pub fn saved_orientation(m: &Machine) -> Option<i32> {
    let v: i32 = std::fs::read_to_string(orientation_file(m)).ok()?.trim().parse().ok()?;
    (1..=4).contains(&v).then_some(v)
}

fn rotate_device(m: &mut Machine) {
    let next = match m.fw.uikit.device_orientation {
        1 => 4,
        4 => 2,
        2 => 3,
        _ => 1,
    };
    super::set_device_orientation(m, next);
    let _ = std::fs::write(orientation_file(m), next.to_string());
    let device = msg_class(m, "UIDevice", "currentDevice", &[]);
    let n = string::get_or_constant(m, "UIDeviceOrientationDidChangeNotification");
    let note = notification::new_notification(m, n, device, NIL);
    notification::post(m, note);
}

fn post(m: &mut Machine, name: &str) {
    let app = m.fw.uikit.application;
    let n = string::get_or_constant(m, name);
    let note = notification::new_notification(m, n, app, NIL);
    notification::post(m, note);
}

fn terminate(m: &mut Machine) -> ! {
    let app = m.fw.uikit.application;
    let delegate = m.fw.uikit.delegate;
    if responds_to(m, delegate, "applicationWillResignActive:") {
        msg(m, delegate, "applicationWillResignActive:", &[app]);
    }
    post(m, "UIApplicationWillResignActiveNotification");
    if responds_to(m, delegate, "applicationDidEnterBackground:") {
        msg(m, delegate, "applicationDidEnterBackground:", &[app]);
    }
    post(m, "UIApplicationDidEnterBackgroundNotification");
    if responds_to(m, delegate, "applicationWillTerminate:") {
        msg(m, delegate, "applicationWillTerminate:", &[app]);
    }
    post(m, "UIApplicationWillTerminateNotification");
    crate::foundation::defaults::synchronize(m);
    crate::libc::exit_process(m, 0)
}

pub fn display_name(m: &Machine) -> String {
    m.bundle
        .string("CFBundleDisplayName")
        .or(m.bundle.string("CFBundleName"))
        .unwrap_or("AppEmulon")
        .to_string()
}

pub fn set_badge(m: &mut Machine, n: i32) {
    m.fw.uikit.badge = n;
    let name = display_name(m);
    let title = if n > 0 { format!("{name} ({n})") } else { name };
    if let Some(h) = m.fw.uikit.host.as_ref() {
        h.set_title(&title);
    }
}

fn orientation_code(name: &str) -> i32 {
    match name {
        "UIInterfaceOrientationLandscapeRight" => 3,
        "UIInterfaceOrientationLandscapeLeft" => 4,
        "UIInterfaceOrientationPortraitUpsideDown" => 2,
        _ => 1,
    }
}

fn plist_orientations(m: &Machine) -> Vec<i32> {
    m.bundle
        .info
        .get(device_key("UISupportedInterfaceOrientations"))
        .or_else(|| m.bundle.info.get("UISupportedInterfaceOrientations"))
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_string().map(orientation_code)).collect())
        .unwrap_or_default()
}

fn app_supported_orientations_for_window(m: &mut Machine) {
    let (this, _sel, window): (Id, Sel, Id) = m.args();
    let delegate = m.fw.uikit.delegate;
    if delegate != NIL && objc::responds_to(m, delegate, "application:supportedInterfaceOrientationsForWindow:") {
        let r = msg(m, delegate, "application:supportedInterfaceOrientationsForWindow:", &[this, window]);
        m.ret_u32(r);
        return;
    }
    let listed = plist_orientations(m);
    let r = if listed.is_empty() {
        if super::device() == super::Device::IPad { 0x1e } else { 0x1a }
    } else {
        listed.iter().fold(0u32, |acc, o| acc | (1 << o))
    };
    m.ret_u32(r);
}

fn settle_root_orientation(m: &mut Machine) {
    let roots: Vec<(Id, Id)> = m.fw.uikit.root_controllers.iter().map(|(w, vc)| (*w, *vc)).collect();
    let Some((win, vc)) = roots.into_iter().find(|(_, vc)| *vc != NIL) else {
        return;
    };
    adopt_supported_orientation(m, vc, win);
}

pub fn adopt_supported_orientation(m: &mut Machine, vc: Id, win: Id) -> bool {
    let current = m.fw.uikit.status_bar_orientation;
    if super::controller::supports(m, vc, current) {
        return false;
    }
    let mut candidates = plist_orientations(m);
    if candidates.is_empty() {
        candidates = vec![3, 4, 2];
    }
    let Some(o) = candidates.into_iter().find(|o| super::controller::supports(m, vc, *o)) else {
        return false;
    };
    m.fw.uikit.status_bar_orientation = o;
    if saved_orientation(m).is_none() {
        super::set_device_orientation(m, o);
    }
    rotate_controller(m, vc, win, current, o);
    true
}

pub fn reorient_root(m: &mut Machine, vc: Id) {
    let win = m.fw.uikit.root_controllers.iter().chain(m.fw.uikit.rotating_windows.iter()).find(|(_, v)| **v == vc).map(|(w, _)| *w);
    let Some(win) = win else { return };
    let current = match super::controller::links(m, vc).orientation {
        0 => 1,
        o => o,
    };
    let o = m.fw.uikit.status_bar_orientation;
    if super::controller::supports(m, vc, o) {
        if current != o {
            rotate_controller(m, vc, win, current, o);
        }
    } else {
        adopt_supported_orientation(m, vc, win);
    }
}

pub fn rotate_controller(m: &mut Machine, vc: Id, win: Id, from: i32, o: i32) {
    msg(m, vc, "willRotateToInterfaceOrientation:duration:", &[o as u32, 0, 0]);
    super::controller::fit_to_window(m, vc, win);
    msg(m, vc, "willAnimateRotationToInterfaceOrientation:duration:", &[o as u32, 0, 0]);
    let v = super::controller::view_of(m, vc);
    if v != NIL {
        super::view::layout_tree(m, v);
    }
    msg(m, vc, "didRotateFromInterfaceOrientation:", &[from as u32]);
}

fn initial_orientation(m: &Machine) -> i32 {
    let list = m
        .bundle
        .info
        .get(device_key("UISupportedInterfaceOrientations"))
        .or_else(|| m.bundle.info.get("UISupportedInterfaceOrientations"))
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_string().map(str::to_string)).collect::<Vec<_>>())
        .unwrap_or_default();
    let initial = m.bundle.string(device_key("UIInterfaceOrientation")).or_else(|| m.bundle.string("UIInterfaceOrientation")).map(str::to_string);
    let pick = initial.or_else(|| if list.iter().any(|o| o == "UIInterfaceOrientationPortrait") { None } else { list.first().cloned() });
    match pick.as_deref() {
        Some("UIInterfaceOrientationLandscapeRight") => 3,
        Some("UIInterfaceOrientationLandscapeLeft") => 4,
        Some("UIInterfaceOrientationPortraitUpsideDown") => 2,
        _ => 1,
    }
}

fn app_handles_launch(m: &mut Machine, app: Id) -> bool {
    let cls = objc::class_of_receiver(m, app);
    let base = objc::class_named(m, "UIApplication");
    if cls == base {
        return false;
    }
    ["application:didFinishLaunchingWithOptions:", "applicationDidFinishLaunching:"].iter().any(|name| {
        let s = objc::sel(m, name);
        let own = m.objc.lookup_imp(cls, s);
        own.is_some() && own != m.objc.lookup_imp(base, s)
    })
}

fn device_key(base: &str) -> &'static str {
    let ipad = super::device() == super::Device::IPad;
    match (base, ipad) {
        ("NSMainNibFile", true) => "NSMainNibFile~ipad",
        ("NSMainNibFile", false) => "NSMainNibFile~iphone",
        ("UISupportedInterfaceOrientations", true) => "UISupportedInterfaceOrientations~ipad",
        ("UISupportedInterfaceOrientations", false) => "UISupportedInterfaceOrientations~iphone",
        ("UIInterfaceOrientation", true) => "UIInterfaceOrientation~ipad",
        _ => "UIInterfaceOrientation~iphone",
    }
}

fn main_nib_name(m: &Machine) -> Option<String> {
    m.bundle.string(device_key("NSMainNibFile")).or_else(|| m.bundle.string("NSMainNibFile")).map(str::to_string)
}

fn launch_display(m: &mut Machine) -> (i32, u32, u32) {
    let saved = (m.fw.uikit.device_orientation, m.fw.uikit.status_bar_orientation);
    let orientation = initial_orientation(m);
    m.fw.uikit.device_orientation = saved_orientation(m).unwrap_or(orientation);
    m.fw.uikit.status_bar_orientation = orientation;
    let device = m.fw.uikit.device_orientation;
    let (dw, dh) = super::display_size(m);
    (m.fw.uikit.device_orientation, m.fw.uikit.status_bar_orientation) = saved;
    (device, (dw * super::screen_scale()) as u32, (dh * super::screen_scale()) as u32)
}

pub fn open_host_window(m: &mut Machine) {
    if m.fw.uikit.host.is_some() {
        return;
    }
    let title = display_name(m);
    let (orientation, w, h) = launch_display(m);
    match appemulon_host::Host::new(&title, w, h) {
        Ok(mut host) => {
            host.set_render_scale(crate::gles::render_scale() as u32);
            m.fw.uikit.host = Some(host);
        }
        Err(e) => m.crash(&format!("cannot open host window: {e}")),
    }
    super::launch::show(m, orientation, w, h);
    m.cpu.set_tick(Some(appemulon_host::Host::keep_alive_period()));
    super::icon::install(m);
}

pub fn keep_alive(m: &mut Machine) {
    let Some(host) = m.fw.uikit.host.as_mut() else {
        return;
    };
    if host.keep_alive() {
        crate::libc::stdio::flush_all(m);
        std::process::exit(0);
    }
    crate::savestate::poll(m);
    crate::diag::check_time_limit(m);
}

pub fn ui_application_main(m: &mut Machine) {
    let (_argc, _argv, principal, delegate_name): (i32, GuestPtr, Id, Id) = m.args();
    let orientation = initial_orientation(m);
    m.fw.uikit.device_orientation = saved_orientation(m).unwrap_or(orientation);
    m.fw.uikit.status_bar_orientation = orientation;
    open_host_window(m);
    let (dw, dh) = super::display_size(m);
    let (w, h) = ((dw * super::screen_scale()) as u32, (dh * super::screen_scale()) as u32);
    if let Some(host) = m.fw.uikit.host.as_mut() {
        let changed = host.size() != (w, h);
        host.set_size(w, h);
        if changed && host.showing_splash() {
            let o = m.fw.uikit.device_orientation;
            super::launch::show(m, o, w, h);
        }
    }
    m.fw.uikit.status_bar_hidden = m
        .bundle
        .info
        .get("UIStatusBarHidden")
        .and_then(|v| v.as_boolean())
        .unwrap_or(false);
    let app_cls = if principal != NIL {
        let n = string::to_rust(m, principal);
        m.objc
            .class_named(&n)
            .unwrap_or_else(|| m.crash(&format!("principal class {n} not found")))
    } else {
        objc::class_named(m, "UIApplication")
    };
    let app = msg(m, app_cls, "alloc", &[]);
    m.objc.refcounts.remove(&app);
    m.fw.uikit.application = app;
    let app = msg(m, app, "init", &[]);
    m.fw.uikit.application = app;
    let main_nib = main_nib_name(m);
    if delegate_name != NIL {
        let dn = string::to_rust(m, delegate_name);
        let dcls = m
            .objc
            .class_named(&dn)
            .unwrap_or_else(|| m.crash(&format!("application delegate class {dn} not found")));
        let app_class = objc::class_of_receiver(m, app);
        let delegate = if m.objc.is_subclass(app_class, dcls) {
            app
        } else {
            let d = msg(m, dcls, "alloc", &[]);
            msg(m, d, "init", &[])
        };
        m.fw.uikit.delegate = delegate;
    }
    if let Some(nib) = main_nib {
        objc::push_pool(m);
        super::nib::load_main_nib(m, &nib, app);
        objc::pop_pool(m);
    }
    if m.fw.uikit.delegate == NIL && app_handles_launch(m, app) {
        m.fw.uikit.delegate = app;
    }
    let delegate = m.fw.uikit.delegate;
    if delegate == NIL {
        m.crash("the application has no delegate: UIApplicationMain named none, the application object did not set one and no main nib connected one");
    }
    let storyboard_window = match super::storyboard::main_storyboard_name(m) {
        Some(name) if main_nib_name(m).is_none() => {
            objc::push_pool(m);
            let w = super::storyboard::load_main_interface(m, &name, delegate);
            objc::pop_pool(m);
            w
        }
        _ => NIL,
    };
    objc::push_pool(m);
    if responds_to(m, delegate, "application:didFinishLaunchingWithOptions:") {
        msg(m, delegate, "application:didFinishLaunchingWithOptions:", &[app, NIL]);
    } else if responds_to(m, delegate, "applicationDidFinishLaunching:") {
        msg(m, delegate, "applicationDidFinishLaunching:", &[app]);
    }
    if storyboard_window != NIL && !m.fw.uikit.windows.contains(&storyboard_window) {
        msg(m, storyboard_window, "makeKeyAndVisible", &[]);
    }
    settle_root_orientation(m);
    post(m, "UIApplicationDidFinishLaunchingNotification");
    if responds_to(m, delegate, "applicationDidBecomeActive:") {
        msg(m, delegate, "applicationDidBecomeActive:", &[app]);
    }
    post(m, "UIApplicationDidBecomeActiveNotification");
    objc::pop_pool(m);
    loop {
        crate::foundation::runloop::run_until(m, f64::INFINITY);
    }
}

fn shared_application(m: &mut Machine) {
    let r = m.fw.uikit.application;
    m.ret_u32(r);
}

fn app_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn app_delegate(m: &mut Machine) {
    let r = m.fw.uikit.delegate;
    m.ret_u32(r);
}

fn app_set_delegate(m: &mut Machine) {
    let (_this, _sel, d): (Id, Sel, Id) = m.args();
    m.fw.uikit.delegate = d;
}

fn app_key_window(m: &mut Machine) {
    let r = m.fw.uikit.key_window;
    m.ret_u32(r);
}

fn app_windows(m: &mut Machine) {
    let mut w = m.fw.uikit.all_windows.clone();
    for v in m.fw.uikit.windows.clone() {
        if !w.contains(&v) {
            w.push(v);
        }
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &w);
    m.ret_u32(r);
}

fn app_status_bar_orientation(m: &mut Machine) {
    m.ret_i32(m.fw.uikit.status_bar_orientation);
}

fn app_set_status_bar_orientation(m: &mut Machine) {
    let (_this, _sel, o, _animated): (Id, Sel, i32, bool) = m.args();
    super::application::apply_status_bar_orientation(m, o);
}

fn app_status_bar_orientation_duration(m: &mut Machine) {
    m.ret_f64(0.3);
}

fn app_set_status_bar_hidden(m: &mut Machine) {
    let (_this, _sel, h): (Id, Sel, bool) = m.args();
    m.fw.uikit.status_bar_hidden = h;
}

fn app_is_status_bar_hidden(m: &mut Machine) {
    m.ret_bool(m.fw.uikit.status_bar_hidden);
}

fn app_set_idle_timer_disabled(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, bool) = m.args();
    m.fw.uikit.idle_timer_disabled = v;
}

fn app_idle_timer_disabled(m: &mut Machine) {
    m.ret_bool(m.fw.uikit.idle_timer_disabled);
}

fn app_application_state(m: &mut Machine) {
    m.ret_i32(0);
}

fn own_url_schemes(m: &Machine) -> Vec<String> {
    m.bundle
        .info
        .get("CFBundleURLTypes")
        .and_then(|v| v.as_array())
        .map(|types| {
            types
                .iter()
                .filter_map(|t| t.as_dictionary()?.get("CFBundleURLSchemes")?.as_array())
                .flat_map(|a| a.iter().filter_map(|x| x.as_string().map(str::to_ascii_lowercase)))
                .collect()
        })
        .unwrap_or_default()
}

fn handled_by_this_app(m: &mut Machine, url: Id) -> bool {
    if url == NIL {
        return false;
    }
    let scheme = msg(m, url, "scheme", &[]);
    if scheme == NIL {
        return false;
    }
    let scheme = string::to_rust(m, scheme).to_ascii_lowercase();
    own_url_schemes(m).contains(&scheme)
}

fn app_can_open_url(m: &mut Machine) {
    let (_this, _sel, url): (Id, Sel, Id) = m.args();
    let r = handled_by_this_app(m, url);
    m.ret_bool(r);
}

fn app_open_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    if !handled_by_this_app(m, url) {
        m.ret_bool(false);
        return;
    }
    let delegate = m.fw.uikit.delegate;
    if responds_to(m, delegate, "application:openURL:sourceApplication:annotation:") {
        let id = m.bundle.identifier().to_string();
        let source = string::new_autoreleased(m, &id);
        crate::foundation::runloop::send_later(m, delegate, "application:openURL:sourceApplication:annotation:", &[this, url, source, NIL], &[url, source]);
    } else if responds_to(m, delegate, "application:handleOpenURL:") {
        crate::foundation::runloop::send_later(m, delegate, "application:handleOpenURL:", &[this, url], &[url]);
    }
    m.ret_bool(true);
}

fn app_register_remote(m: &mut Machine) {
    let (this, _sel, _types): (Id, Sel, u32) = m.args();
    fail_remote_registration(m, this);
}

pub fn fail_remote_registration(m: &mut Machine, this: Id) {
    let delegate = m.fw.uikit.delegate;
    if responds_to(m, delegate, "application:didFailToRegisterForRemoteNotificationsWithError:") {
        let e = crate::foundation::error::new_error(m, "NSCocoaErrorDomain", 3010, "remote notifications are not supported on this device");
        msg(m, delegate, "application:didFailToRegisterForRemoteNotificationsWithError:", &[this, e]);
    }
}

fn app_set_badge(m: &mut Machine) {
    let (_this, _sel, n): (Id, Sel, i32) = m.args();
    set_badge(m, n);
}

fn app_badge(m: &mut Machine) {
    m.ret_i32(m.fw.uikit.badge);
}

fn app_noop(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn app_set_network_indicator(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, bool) = m.args();
    m.fw.uikit.network_indicator = v;
}

fn app_is_ignoring(m: &mut Machine) {
    m.ret_bool(false);
}

fn app_send_action(m: &mut Machine) {
    let (_this, _sel, action, target, sender, event): (Id, Sel, Sel, Id, Id, Id) = m.args();
    if target != NIL {
        objc::msg_send(m, target, action, &[sender, event]);
        m.ret_bool(true);
    } else {
        m.ret_bool(false);
    }
}

fn app_class_alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.application != NIL {
        objc::raise_exception(m, "NSInternalInconsistencyException", "There can only be one UIApplication instance.");
    }
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UIApplication",
    superclass: Some("UIResponder"),
    class_methods: &[
        ("sharedApplication", shared_application),
        ("alloc", app_class_alloc),
    ],
    instance_methods: &[
        ("init", app_init),
        ("delegate", app_delegate),
        ("setDelegate:", app_set_delegate),
        ("keyWindow", app_key_window),
        ("windows", app_windows),
        ("statusBarOrientation", app_status_bar_orientation),
        ("setStatusBarOrientation:animated:", app_set_status_bar_orientation),
        ("statusBarOrientationAnimationDuration", app_status_bar_orientation_duration),
        ("setStatusBarHidden:", app_set_status_bar_hidden),
        ("setStatusBarHidden:animated:", app_set_status_bar_hidden),
        ("setStatusBarHidden:withAnimation:", app_set_status_bar_hidden),
        ("isStatusBarHidden", app_is_status_bar_hidden),
        ("setIdleTimerDisabled:", app_set_idle_timer_disabled),
        ("isIdleTimerDisabled", app_idle_timer_disabled),
        ("applicationState", app_application_state),
        ("openURL:", app_open_url),
        ("canOpenURL:", app_can_open_url),
        ("registerForRemoteNotificationTypes:", app_register_remote),
        ("setApplicationIconBadgeNumber:", app_set_badge),
        ("applicationIconBadgeNumber", app_badge),
        ("scheduleLocalNotification:", super::notifications::app_schedule),
        ("presentLocalNotificationNow:", super::notifications::app_present_now),
        ("cancelLocalNotification:", super::notifications::app_cancel),
        ("cancelAllLocalNotifications", super::notifications::app_cancel_all),
        ("scheduledLocalNotifications", super::notifications::app_scheduled),
        ("setScheduledLocalNotifications:", super::notifications::app_set_scheduled),
        ("beginIgnoringInteractionEvents", app_noop),
        ("endIgnoringInteractionEvents", app_noop),
        ("isIgnoringInteractionEvents", app_is_ignoring),
        ("setNetworkActivityIndicatorVisible:", app_set_network_indicator),
        ("sendAction:to:from:forEvent:", app_send_action),
        ("supportedInterfaceOrientationsForWindow:", app_supported_orientations_for_window),
    ],
}];

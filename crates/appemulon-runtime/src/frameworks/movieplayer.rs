use super::movie::{self, Video};
use crate::foundation::number::{new_number_autoreleased, NumberData};
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, free_object, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::sync::Arc;

#[derive(serde::Serialize, serde::Deserialize)]
struct Playback {
    file: Vec<u8>,
    video: Option<Video>,
    voice: Option<u64>,
    audio_rate: f64,
    duration: f64,
    frame: Vec<u8>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct MovieData {
    url: Id,
    control_mode: i32,
    scaling_mode: i32,
    control_style: i32,
    repeat_mode: i32,
    view: Id,
    background: Id,
    #[serde(default)]
    content: Id,
    autoplay: bool,
    fullscreen: bool,
    app_session: bool,
    presented: bool,
    state: i32,
    load_state: u32,
    position: f64,
    clock: f64,
    initial_time: f64,
    end_time: f64,
    natural: (f32, f32),
    playback: Option<Box<Playback>>,
    owner_vc: Id,
    restore_orientation: Option<i32>,
    orientation: Option<i32>,
    #[serde(default = "airplay_default")]
    allows_airplay: bool,
    #[serde(default)]
    thumbnail_requests: Vec<(f64, bool)>,
    #[serde(default)]
    source_type: i32,
    #[serde(default)]
    media_types: u32,
    #[serde(default)]
    load_failed: bool,
    #[serde(default)]
    preload_pending: bool,
    #[serde(default)]
    stage: Id,
}

fn airplay_default() -> bool {
    true
}

fn movie(m: &mut Machine, this: Id) -> &mut MovieData {
    if m.objc.host::<MovieData>(this).is_none() {
        m.objc.set_host(
            this,
            MovieData {
                url: NIL,
                control_mode: 0,
                scaling_mode: 1,
                control_style: 2,
                repeat_mode: 0,
                view: NIL,
                background: NIL,
                content: NIL,
                autoplay: true,
                fullscreen: false,
                app_session: true,
                presented: false,
                state: 0,
                load_state: 0,
                position: 0.0,
                clock: 0.0,
                initial_time: 0.0,
                end_time: -1.0,
                natural: (0.0, 0.0),
                owner_vc: NIL,
                restore_orientation: None,
                orientation: None,
                playback: None,
                allows_airplay: true,
                thumbnail_requests: Vec::new(),
                source_type: 0,
                media_types: 0,
                load_failed: false,
                preload_pending: false,
                stage: NIL,
            },
        );
    }
    m.objc.host_mut::<MovieData>(this).expect("movie player")
}

fn post(m: &mut Machine, obj: Id, name: &str, info: Id) {
    let n = get_or_constant(m, name);
    let note = crate::foundation::notification::new_notification(m, n, obj, info);
    crate::foundation::notification::post(m, note);
}

fn rect_words(x: f32, y: f32, w: f32, h: f32) -> [u32; 4] {
    [x.to_bits(), y.to_bits(), w.to_bits(), h.to_bits()]
}

fn finish(m: &mut Machine, this: Id, reason: i64, error: Id) {
    let key = get_or_constant(m, "MPMoviePlayerPlaybackDidFinishReasonUserInfoKey");
    let n = new_number_autoreleased(m, NumberData::Int(reason));
    let mut pairs = vec![(key, n)];
    if error != NIL {
        let k = get_or_constant(m, "error");
        pairs.push((k, error));
    }
    let info = crate::foundation::dictionary::new_dict(m, &pairs);
    let info = objc::autorelease(m, info);
    post(m, this, "MPMoviePlayerPlaybackDidFinishNotification", info);
    let owner = movie(m, this).owner_vc;
    if owner != NIL {
        msg(m, owner, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn vc_super(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct MovieVcData {
    player: Id,
}

fn mvc_init(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let r = vc_super(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        let p = msg_class(m, "MPMoviePlayerController", "alloc", &[]);
        let p = msg(m, p, "initWithContentURL:", &[url]);
        movie(m, p).owner_vc = r;
        movie(m, p).presented = false;
        crate::uikit::ext::<MovieVcData>(m, r).player = p;
    }
    m.ret_u32(r);
}

fn mvc_player(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext::<MovieVcData>(m, this).player;
    m.ret_u32(r);
}

fn mvc_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = crate::uikit::ext::<MovieVcData>(m, this).player;
    let v = ensure_view(m, p);
    let b = crate::uikit::screen_bounds();
    msg(m, v, "setFrame:", &rect_words(0.0, 0.0, b.w, b.h));
    msg(m, v, "setAutoresizingMask:", &[18]);
    msg(m, this, "setView:", &[v]);
}

fn mvc_did_appear(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    vc_super(m, this, "viewDidAppear:", &[animated as u32]);
    let p = crate::uikit::ext::<MovieVcData>(m, this).player;
    if movie(m, p).autoplay {
        start(m, p);
    }
}

fn mvc_did_disappear(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    vc_super(m, this, "viewDidDisappear:", &[animated as u32]);
    let p = crate::uikit::ext::<MovieVcData>(m, this).player;
    if movie(m, p).state != 0 {
        halt(m, p, 0);
    }
}

fn mvc_rotate(m: &mut Machine) {
    let (_this, _sel, _o): (Id, Sel, i32) = m.args();
    m.ret_bool(true);
}

fn mvc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<MovieVcData>(m, this) {
        if d.player != NIL {
            movie(m, d.player).owner_vc = NIL;
            objc::release(m, d.player);
        }
    }
    vc_super(m, this, "dealloc", &[]);
}

fn present_movie_vc(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    msg(m, this, "presentModalViewController:animated:", &[vc, 1]);
}

fn dismiss_movie_vc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
}

pub const CATEGORIES: &[crate::objc::CategoryTemplate] = &[crate::objc::CategoryTemplate {
    class: "UIViewController",
    class_methods: &[],
    instance_methods: &[("presentMoviePlayerViewControllerAnimated:", present_movie_vc), ("dismissMoviePlayerViewControllerAnimated", dismiss_movie_vc)],
}];

pub const VC_CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "MPMoviePlayerViewController",
    superclass: Some("UIViewController"),
    class_methods: &[],
    instance_methods: &[
        ("initWithContentURL:", mvc_init),
        ("moviePlayer", mvc_player),
        ("loadView", mvc_load_view),
        ("viewDidAppear:", mvc_did_appear),
        ("viewDidDisappear:", mvc_did_disappear),
        ("shouldAutorotateToInterfaceOrientation:", mvc_rotate),
        ("dealloc", mvc_dealloc),
    ],
}];

fn fail(m: &mut Machine, this: Id, desc: &str) {
    if std::mem::replace(&mut movie(m, this).load_failed, true) {
        return;
    }
    movie(m, this).load_state = 0;
    let e = crate::foundation::error::new_error(m, "MPMoviePlayerErrorDomain", 1, desc);
    crate::foundation::runloop::send_later(m, this, "_reportLoadFailure:", &[e], &[]);
}

fn report_load_failure(m: &mut Machine) {
    let (this, _sel, e): (Id, Sel, Id) = m.args();
    let e = objc::autorelease(m, e);
    post(m, this, "MPMoviePlayerLoadStateDidChangeNotification", NIL);
    finish(m, this, 1, e);
}

fn host_file(m: &mut Machine, url: Id) -> Result<Vec<u8>, String> {
    if url == NIL {
        return Err("no content URL".into());
    }
    let is_file = msg(m, url, "isFileURL", &[]) & 0xff != 0;
    if !is_file && !crate::foundation::url::url_string(m, url).starts_with('/') {
        return Err("The Internet connection appears to be offline.".into());
    }
    let p = msg(m, url, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let host = m.fs.resolve(&path).map(|h| h.host).ok_or_else(|| format!("cannot open {path}"))?;
    std::fs::read(&host).map_err(|e| format!("cannot open {path}: {e}"))
}

fn prepare(m: &mut Machine, this: Id) -> bool {
    if movie(m, this).playback.is_some() {
        return true;
    }
    if movie(m, this).load_failed {
        return false;
    }
    let url = movie(m, this).url;
    let file = match host_file(m, url) {
        Ok(f) => f,
        Err(e) => {
            fail(m, this, &e);
            return false;
        }
    };
    let tracks = match movie::parse(&file) {
        Ok(t) => t,
        Err(e) => {
            fail(m, this, &e);
            return false;
        }
    };
    let mut video = None;
    let mut sound = None;
    for t in &tracks {
        if &t.handler == b"vide" && video.is_none() && !t.samples.is_empty() {
            match Video::new(t, &file) {
                Ok(v) => video = Some(v),
                Err(e) => m.crash(&format!("MPMoviePlayerController: {e}")),
            }
        } else if &t.handler == b"soun" && sound.is_none() && !t.samples.is_empty() {
            match movie::decode_audio(t, &file) {
                Ok(s) => sound = Some(s),
                Err(e) => m.crash(&format!("MPMoviePlayerController: {e}")),
            }
        }
    }
    if video.is_none() && sound.is_none() {
        fail(m, this, "The movie contains no playable tracks.");
        return false;
    }
    let audio_duration = sound.as_ref().map(|s| s.duration()).unwrap_or(0.0);
    let video_duration = video.as_ref().map(|v| v.duration()).unwrap_or(0.0);
    let audio_rate = sound.as_ref().map(|s| s.rate as f64).unwrap_or(0.0);
    let natural = video.as_ref().map(|v| (v.width as f32, v.height as f32)).unwrap_or((0.0, 0.0));
    let media_types = video.is_some() as u32 | (sound.is_some() as u32) << 1;
    let voice = sound.map(|s| super::audio::mixer(m).add(Arc::new(s)));
    let d = movie(m, this);
    let source_found = d.source_type == 0;
    if source_found {
        d.source_type = 1;
    }
    d.media_types = media_types;
    d.natural = natural;
    d.load_state = 3;
    d.playback = Some(Box::new(Playback { file, video, voice, audio_rate, duration: audio_duration.max(video_duration), frame: Vec::new() }));
    if source_found {
        post(m, this, "MPMovieSourceTypeAvailableNotification", NIL);
    }
    post(m, this, "MPMovieMediaTypesAvailableNotification", NIL);
    post(m, this, "MPMovieNaturalSizeAvailableNotification", NIL);
    post(m, this, "MPMovieDurationAvailableNotification", NIL);
    post(m, this, "MPMoviePlayerLoadStateDidChangeNotification", NIL);
    post(m, this, "MPMediaPlaybackIsPreparedToPlayDidChangeNotification", NIL);
    post(m, this, "MPMoviePlayerContentPreloadDidFinishNotification", NIL);
    true
}

fn ensure_view(m: &mut Machine, this: Id) -> Id {
    if movie(m, this).view == NIL {
        let b = crate::uikit::screen_bounds();
        let v = msg_class(m, "UIView", "alloc", &[]);
        let v = msg(m, v, "initWithFrame:", &rect_words(0.0, 0.0, b.w, b.h));
        let black = msg_class(m, "UIColor", "blackColor", &[]);
        msg(m, v, "setBackgroundColor:", &[black]);
        let content = msg_class(m, "UIView", "alloc", &[]);
        let content = msg(m, content, "initWithFrame:", &rect_words(0.0, 0.0, b.w, b.h));
        msg(m, content, "setAutoresizingMask:", &[18]);
        msg(m, content, "setUserInteractionEnabled:", &[0]);
        msg(m, v, "addSubview:", &[content]);
        let d = movie(m, this);
        d.view = v;
        d.content = content;
    }
    movie(m, this).view
}

fn content_view(m: &mut Machine, this: Id) -> Id {
    ensure_view(m, this);
    movie(m, this).content
}

fn present(m: &mut Machine, this: Id) {
    if movie(m, this).owner_vc != NIL {
        return;
    }
    let v = ensure_view(m, this);
    drop_abandoned_stage(m, this);
    if crate::uikit::view::window_of(m, v) != NIL {
        return;
    }
    let app = msg_class(m, "UIApplication", "sharedApplication", &[]);
    let win = msg(m, app, "keyWindow", &[]);
    if win == NIL {
        return;
    }
    let b = crate::uikit::screen_bounds();
    let orientation = match movie(m, this).orientation {
        Some(o) => o,
        None => fullscreen_orientation(m),
    };
    let angle = crate::uikit::orientation_angle(orientation);
    let (w, h) = if matches!(orientation, 3 | 4) { (b.h, b.w) } else { (b.w, b.h) };
    msg(m, v, "setTransform:", &[1f32.to_bits(), 0, 0, 1f32.to_bits(), 0, 0]);
    msg(m, v, "setFrame:", &rect_words(0.0, 0.0, w, h));
    let stage = msg_class(m, "UIView", "alloc", &[]);
    let stage = msg(m, stage, "initWithFrame:", &rect_words(0.0, 0.0, w, h));
    msg(m, stage, "setCenter:", &[(b.w / 2.0).to_bits(), (b.h / 2.0).to_bits()]);
    let (sin, cos) = angle.sin_cos();
    msg(m, stage, "setTransform:", &[cos.to_bits(), sin.to_bits(), (-sin).to_bits(), cos.to_bits(), 0, 0]);
    msg(m, stage, "addSubview:", &[v]);
    msg(m, win, "addSubview:", &[stage]);
    movie(m, this).stage = stage;
    movie(m, this).presented = true;
    let device = m.fw.uikit.device_orientation;
    if matches!(orientation, 3 | 4) && !matches!(device, 3 | 4) {
        movie(m, this).restore_orientation = Some(device);
        crate::uikit::set_device_orientation(m, orientation);
    }
}

fn set_orientation(m: &mut Machine) {
    let (this, _sel, o, _animated): (Id, Sel, i32, bool) = m.args();
    if (1..=4).contains(&o) {
        movie(m, this).orientation = Some(o);
    }
}

fn orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match movie(m, this).orientation {
        Some(o) => o,
        None => fullscreen_orientation(m),
    };
    m.ret_i32(r);
}

fn fullscreen_orientation(m: &Machine) -> i32 {
    let current = m.fw.uikit.status_bar_orientation;
    let min_os = m.bundle.info.get("MinimumOSVersion").and_then(|v| v.as_string()).unwrap_or("3.2");
    let mut parts = min_os.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let version = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    if version < (3, 2) && !matches!(current, 3 | 4) {
        3
    } else {
        current
    }
}

fn on_stage(m: &mut Machine, this: Id) -> bool {
    let (v, stage) = (movie(m, this).view, movie(m, this).stage);
    stage != NIL && crate::uikit::view::view_data(m, v).is_some_and(|d| d.superview == stage)
}

fn drop_stage(m: &mut Machine, this: Id) {
    let stage = std::mem::replace(&mut movie(m, this).stage, NIL);
    if stage != NIL {
        msg(m, stage, "removeFromSuperview", &[]);
        objc::release(m, stage);
    }
}

fn drop_abandoned_stage(m: &mut Machine, this: Id) {
    if movie(m, this).stage != NIL && !on_stage(m, this) {
        drop_stage(m, this);
    }
}

fn dismiss(m: &mut Machine, this: Id) {
    if std::mem::replace(&mut movie(m, this).presented, false) {
        if on_stage(m, this) {
            let v = movie(m, this).view;
            msg(m, v, "removeFromSuperview", &[]);
        }
        drop_stage(m, this);
        if let Some(o) = movie(m, this).restore_orientation.take() {
            crate::uikit::set_device_orientation(m, o);
        }
    }
}

fn set_state(m: &mut Machine, this: Id, state: i32) {
    if std::mem::replace(&mut movie(m, this).state, state) != state {
        post(m, this, "MPMoviePlayerPlaybackStateDidChangeNotification", NIL);
    }
}

fn current_time(m: &mut Machine, this: Id) -> f64 {
    let now = m.now_seconds();
    let d = movie(m, this);
    if d.state == 1 {
        now - d.clock
    } else {
        d.position
    }
}

fn seek_to(m: &mut Machine, this: Id, t: f64) {
    let now = m.now_seconds();
    let d = movie(m, this);
    let t = t.max(0.0);
    d.position = t;
    d.clock = now - t;
    let Some(p) = d.playback.as_mut() else { return };
    if let Some(v) = p.video.as_mut() {
        if let Err(e) = v.seek(t) {
            m.crash(&format!("MPMoviePlayerController: {e}"));
        }
    }
    let (voice, rate) = (p.voice, p.audio_rate);
    if let Some(id) = voice {
        super::audio::mixer(m).with(id, |vc| vc.pos = t * rate);
    }
}

fn set_voice_playing(m: &mut Machine, this: Id, on: bool) {
    let voice = movie(m, this).playback.as_ref().and_then(|p| p.voice);
    if let Some(id) = voice {
        super::audio::mixer(m).with(id, |v| {
            v.playing = on;
            v.finished = false;
        });
    }
}

fn start(m: &mut Machine, this: Id) {
    if !prepare(m, this) {
        return;
    }
    if movie(m, this).state == 1 {
        return;
    }
    if movie(m, this).state == 0 {
        let t = movie(m, this).initial_time;
        seek_to(m, this, t);
    }
    let pos = movie(m, this).position;
    let now = m.now_seconds();
    movie(m, this).clock = now - pos;
    set_voice_playing(m, this, true);
    if !m.fw.media.movies.contains(&this) {
        let r = objc::retain(m, this);
        m.fw.media.movies.push(r);
    }
    present(m, this);
    set_state(m, this, 1);
    tick_one(m, this);
}

fn halt(m: &mut Machine, this: Id, state: i32) {
    let t = current_time(m, this);
    movie(m, this).position = if state == 0 { 0.0 } else { t };
    set_voice_playing(m, this, false);
    if let Some(i) = m.fw.media.movies.iter().position(|x| *x == this) {
        m.fw.media.movies.remove(i);
        objc::autorelease(m, this);
    }
    set_state(m, this, state);
}

fn tick_one(m: &mut Machine, this: Id) {
    let t = current_time(m, this);
    let mode = match movie(m, this).scaling_mode {
        0 => 4,
        2 => 2,
        3 => 0,
        _ => 1,
    };
    let end_time = movie(m, this).end_time;
    let view = content_view(m, this);
    drop_abandoned_stage(m, this);
    let Some(mut p) = movie(m, this).playback.take() else { return };
    let mut fresh = false;
    if let Some(v) = p.video.as_mut() {
        while v.frame_due(t) {
            match v.decode_next(&p.file, &mut p.frame) {
                Ok(true) => fresh = true,
                Ok(false) => break,
                Err(e) => m.crash(&format!("MPMoviePlayerController: {e}")),
            }
        }
        if fresh {
            let (w, h) = (v.width, v.height);
            crate::uikit::compositor::set_video_frame(m, view, &p.frame, w, h, mode);
        }
    }
    let duration = p.duration;
    movie(m, this).playback = Some(p);
    let limit = if end_time > 0.0 { end_time.min(duration) } else { duration };
    if t >= limit {
        if movie(m, this).repeat_mode == 1 {
            seek_to(m, this, 0.0);
            set_voice_playing(m, this, true);
            return;
        }
        halt(m, this, 0);
        dismiss(m, this);
        finish(m, this, 0, NIL);
    }
}

pub fn tick_movies(m: &mut Machine) {
    let list = m.fw.media.movies.clone();
    for p in list {
        if m.fw.media.movies.contains(&p) && movie(m, p).state == 1 {
            tick_one(m, p);
        }
    }
}

fn init_with_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let url = objc::retain(m, url);
    movie(m, this).url = url;
    if url != NIL {
        schedule_preload(m, this);
    }
    m.ret_u32(this);
}

fn schedule_preload(m: &mut Machine, this: Id) {
    if !std::mem::replace(&mut movie(m, this).preload_pending, true) {
        crate::foundation::runloop::send_later(m, this, "_preloadContent", &[], &[]);
    }
}

fn preload_content(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    movie(m, this).preload_pending = false;
    if movie(m, this).url == NIL {
        return;
    }
    post(m, this, "MPMoviePlayerNowPlayingMovieDidChangeNotification", NIL);
    if !prepare(m, this) {
        return;
    }
    let autoplay = crate::uikit::linked_sdk_version(m) >= (3, 2) && movie(m, this).autoplay && movie(m, this).state == 0 && movie(m, this).position == 0.0;
    if autoplay {
        start(m, this);
    }
}

fn content_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).url;
    m.ret_u32(r);
}

fn set_content_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    halt(m, this, 0);
    let url = objc::retain(m, url);
    let old = std::mem::replace(&mut movie(m, this).url, url);
    objc::release(m, old);
    release_playback(m, this);
    if url != NIL {
        schedule_preload(m, this);
    }
}

fn release_playback(m: &mut Machine, this: Id) {
    let voice = movie(m, this).playback.take().and_then(|p| p.voice);
    if let Some(id) = voice {
        super::audio::mixer(m).remove(id);
    }
    let v = movie(m, this).content;
    if v != NIL {
        crate::uikit::compositor::forget_video(m, v);
    }
    movie(m, this).load_state = 0;
    movie(m, this).media_types = 0;
    movie(m, this).load_failed = false;
}

macro_rules! movie_int {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = movie(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            movie(m, this).$field = v;
        }
    };
}

movie_int!(control_mode, set_control_mode, control_mode);
movie_int!(control_style, set_control_style, control_style);
movie_int!(repeat_mode, set_repeat_mode, repeat_mode);
movie_int!(source_type, set_source_type, source_type);

fn media_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).media_types;
    m.ret_u32(r);
}

fn scaling_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).scaling_mode;
    m.ret_i32(r);
}

fn set_scaling_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    movie(m, this).scaling_mode = v;
    post(m, this, "MPMoviePlayerScalingModeDidChangeNotification", NIL);
}

fn autoplay(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).autoplay;
    m.ret_bool(r);
}

fn set_autoplay(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    movie(m, this).autoplay = v;
}

fn app_session(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).app_session;
    m.ret_bool(r);
}

fn set_app_session(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    movie(m, this).app_session = v;
}

fn view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ensure_view(m, this);
    m.ret_u32(r);
}

fn background_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if movie(m, this).background == NIL {
        let v = ensure_view(m, this);
        let b = crate::uikit::view::bounds_of(m, v);
        let bg = msg_class(m, "UIView", "alloc", &[]);
        let bg = msg(m, bg, "initWithFrame:", &rect_words(0.0, 0.0, b.w, b.h));
        msg(m, bg, "setAutoresizingMask:", &[18]);
        msg(m, v, "insertSubview:atIndex:", &[bg, 0]);
        movie(m, this).background = bg;
    }
    let r = movie(m, this).background;
    m.ret_u32(r);
}

fn background_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = ensure_view(m, this);
    let r = msg(m, v, "backgroundColor", &[]);
    m.ret_u32(r);
}

fn set_background_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let v = ensure_view(m, this);
    msg(m, v, "setBackgroundColor:", &[c]);
}

fn fullscreen(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).fullscreen;
    m.ret_bool(r);
}

fn set_fullscreen(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    set_fullscreen_to(m, this, v);
}

fn set_fullscreen_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, bool, bool) = m.args();
    set_fullscreen_to(m, this, v);
}

fn set_fullscreen_to(m: &mut Machine, this: Id, v: bool) {
    if std::mem::replace(&mut movie(m, this).fullscreen, v) == v {
        return;
    }
    let (will, did) = if v {
        ("MPMoviePlayerWillEnterFullscreenNotification", "MPMoviePlayerDidEnterFullscreenNotification")
    } else {
        ("MPMoviePlayerWillExitFullscreenNotification", "MPMoviePlayerDidExitFullscreenNotification")
    };
    post(m, this, will, NIL);
    if v {
        let view = ensure_view(m, this);
        if crate::uikit::view::window_of(m, view) == NIL {
            present(m, this);
        }
    } else {
        dismiss(m, this);
    }
    post(m, this, did, NIL);
}

fn play(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    start(m, this);
}

fn prepare_to_play(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = movie(m, this);
    if d.url != NIL && d.playback.is_none() && !d.load_failed {
        schedule_preload(m, this);
    }
}

fn is_prepared(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).playback.is_some();
    m.ret_bool(r);
}

fn pause(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if movie(m, this).state == 1 {
        halt(m, this, 2);
    }
}

fn stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if movie(m, this).playback.is_some() {
        let active = movie(m, this).state != 0;
        halt(m, this, 0);
        dismiss(m, this);
        if active {
            crate::foundation::runloop::send_later(m, this, "_reportPlaybackEnded", &[], &[]);
        }
    }
}

fn report_playback_ended(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    finish(m, this, 0, NIL);
}

fn playback_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).state;
    m.ret_i32(r);
}

fn load_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).load_state;
    m.ret_u32(r);
}

fn playback_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = current_time(m, this);
    m.ret_f64(r);
}

fn set_playback_time(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, f64) = m.args();
    if prepare(m, this) {
        seek_to(m, this, t);
    }
}

fn duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).playback.as_ref().map(|p| p.duration).unwrap_or(0.0);
    m.ret_f64(r);
}

fn initial_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).initial_time;
    m.ret_f64(r);
}

fn set_initial_time(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, f64) = m.args();
    movie(m, this).initial_time = t.max(0.0);
}

fn end_time(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).end_time;
    m.ret_f64(r);
}

fn set_end_time(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, f64) = m.args();
    movie(m, this).end_time = t;
}

fn natural_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = movie(m, this).natural;
    m.ret_struct(dest, crate::uikit::geometry::Size { w, h });
}

fn current_rate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = if movie(m, this).state == 1 { 1.0f32 } else { 0.0 };
    m.ret_f32(r);
}

fn allows_airplay(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = movie(m, this).allows_airplay;
    m.ret_bool(r);
}

fn set_allows_airplay(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    movie(m, this).allows_airplay = v;
}

fn airplay_active(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn thumbnail(m: &mut Machine, this: Id, t: f64, exact: bool) -> Result<(Id, f64), String> {
    if movie(m, this).playback.is_none() {
        let url = movie(m, this).url;
        let file = host_file(m, url)?;
        let tracks = movie::parse(&file)?;
        let still = movie::still_of_tracks(&tracks, &file, t, exact)?;
        return still_image(m, still);
    }
    let still = {
        let p = movie(m, this).playback.as_ref().expect("movie playback");
        movie::parse(&p.file).and_then(|tracks| movie::still_of_tracks(&tracks, &p.file, t, exact))
    }?;
    still_image(m, still)
}

fn still_image(m: &mut Machine, still: Option<movie::Still>) -> Result<(Id, f64), String> {
    let Some(s) = still else { return Err("The movie contains no video.".into()) };
    let time = s.time;
    let cg = super::cg::new_image(m, crate::uikit::png::Decoded { width: s.width, height: s.height, rgba: s.rgba, has_alpha: false, gray: false });
    let img = msg_class(m, "UIImage", "imageWithCGImage:", &[cg]);
    objc::release(m, cg);
    Ok((img, time))
}

fn thumbnail_at(m: &mut Machine) {
    let (this, _sel, t, opt): (Id, Sel, f64, i32) = m.args();
    let r = thumbnail(m, this, t, opt == 1).map(|(img, _)| img).unwrap_or(NIL);
    m.ret_u32(r);
}

fn request_thumbnails(m: &mut Machine) {
    let (this, _sel, times, opt): (Id, Sel, Id, i32) = m.args();
    let list = if times == NIL { Vec::new() } else { crate::foundation::array::items_of(m, times) };
    let mut requests = Vec::new();
    for n in list {
        let Some(t) = crate::foundation::number::number_of(m, n).map(|d| d.as_f64()) else { continue };
        requests.push((t, opt == 1));
    }
    if requests.is_empty() {
        return;
    }
    let first = movie(m, this).thumbnail_requests.is_empty();
    movie(m, this).thumbnail_requests.extend(requests);
    if first {
        crate::foundation::runloop::send_later(m, this, "_appemulonDeliverThumbnails", &[], &[]);
    }
}

fn deliver_thumbnails(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let requests = std::mem::take(&mut movie(m, this).thumbnail_requests);
    for (t, exact) in requests {
        let time_key = get_or_constant(m, "MPMoviePlayerThumbnailTimeKey");
        let mut pairs = Vec::new();
        match thumbnail(m, this, t, exact) {
            Ok((img, actual)) => {
                let key = get_or_constant(m, "MPMoviePlayerThumbnailImageKey");
                pairs.push((key, img));
                let n = new_number_autoreleased(m, NumberData::Double(actual));
                pairs.push((time_key, n));
            }
            Err(e) => {
                let key = get_or_constant(m, "MPMoviePlayerThumbnailErrorKey");
                let err = crate::foundation::error::new_error(m, "MPMoviePlayerErrorDomain", 1, &e);
                let err = objc::autorelease(m, err);
                pairs.push((key, err));
                let n = new_number_autoreleased(m, NumberData::Double(t));
                pairs.push((time_key, n));
            }
        }
        let info = crate::foundation::dictionary::new_dict(m, &pairs);
        let info = objc::autorelease(m, info);
        post(m, this, "MPMoviePlayerThumbnailImageRequestDidFinishNotification", info);
    }
}

fn cancel_thumbnails(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    movie(m, this).thumbnail_requests.clear();
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_playback(m, this);
    drop_stage(m, this);
    if let Some(d) = m.objc.host::<MovieData>(this) {
        let all = [d.url, d.view, d.background, d.content];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "MPMoviePlayerController",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("initWithContentURL:", init_with_url),
        ("setOrientation:animated:", set_orientation),
        ("orientation", orientation),
        ("_preloadContent", preload_content),
        ("_reportLoadFailure:", report_load_failure),
        ("_reportPlaybackEnded", report_playback_ended),
        ("contentURL", content_url),
        ("setContentURL:", set_content_url),
        ("movieControlMode", control_mode),
        ("setMovieControlMode:", set_control_mode),
        ("controlStyle", control_style),
        ("setControlStyle:", set_control_style),
        ("repeatMode", repeat_mode),
        ("setRepeatMode:", set_repeat_mode),
        ("movieSourceType", source_type),
        ("setMovieSourceType:", set_source_type),
        ("movieMediaTypes", media_types),
        ("scalingMode", scaling_mode),
        ("setScalingMode:", set_scaling_mode),
        ("shouldAutoplay", autoplay),
        ("setShouldAutoplay:", set_autoplay),
        ("useApplicationAudioSession", app_session),
        ("setUseApplicationAudioSession:", set_app_session),
        ("view", view),
        ("backgroundView", background_view),
        ("backgroundColor", background_color),
        ("setBackgroundColor:", set_background_color),
        ("isFullscreen", fullscreen),
        ("setFullscreen:", set_fullscreen),
        ("setFullscreen:animated:", set_fullscreen_animated),
        ("play", play),
        ("prepareToPlay", prepare_to_play),
        ("isPreparedToPlay", is_prepared),
        ("pause", pause),
        ("stop", stop),
        ("playbackState", playback_state),
        ("loadState", load_state),
        ("currentPlaybackTime", playback_time),
        ("setCurrentPlaybackTime:", set_playback_time),
        ("duration", duration),
        ("playableDuration", duration),
        ("initialPlaybackTime", initial_time),
        ("setInitialPlaybackTime:", set_initial_time),
        ("endPlaybackTime", end_time),
        ("setEndPlaybackTime:", set_end_time),
        ("naturalSize", natural_size),
        ("thumbnailImageAtTime:timeOption:", thumbnail_at),
        ("requestThumbnailImagesAtTimes:timeOption:", request_thumbnails),
        ("cancelAllThumbnailImageRequests", cancel_thumbnails),
        ("_appemulonDeliverThumbnails", deliver_thumbnails),
        ("currentPlaybackRate", current_rate),
        ("allowsAirPlay", allows_airplay),
        ("setAllowsAirPlay:", set_allows_airplay),
        ("isAirPlayVideoActive", airplay_active),
        ("dealloc", dealloc),
    ],
},
ClassTemplate { name: "MPVideoView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] }];

#[cfg(test)]
mod tests {
    use super::{drop_abandoned_stage, movie, rect_words};
    use crate::objc::Id;
    use crate::testbench::Bench;

    #[test]
    fn idle_movie_player_rate_and_airplay() {
        let mut b = Bench::new();
        let p = b.class_msg("MPMoviePlayerController", "alloc", &[]);
        assert_eq!(f32::from_bits(b.msg(p, "currentPlaybackRate", &[])), 0.0);
        assert_eq!(b.msg(p, "allowsAirPlay", &[]) & 0xff, 1);
        b.msg(p, "setAllowsAirPlay:", &[0]);
        assert_eq!(b.msg(p, "allowsAirPlay", &[]) & 0xff, 0);
        let n = b.class_msg("NSNumber", "numberWithInt:", &[1]);
        let times = b.class_msg("NSArray", "arrayWithObject:", &[n]);
        b.msg(p, "requestThumbnailImagesAtTimes:timeOption:", &[times, 0]);
        b.msg(p, "cancelAllThumbnailImageRequests", &[]);
        assert_eq!(b.m.objc.host::<super::MovieData>(p).map(|d| d.thumbnail_requests.len()), Some(0));
        assert_eq!(b.msg(p, "movieSourceType", &[]), 0);
        b.msg(p, "setMovieSourceType:", &[2]);
        assert_eq!(b.msg(p, "movieSourceType", &[]), 2);
        assert_eq!(b.msg(p, "movieMediaTypes", &[]), 0);
    }

    fn drain(b: &mut Bench) {
        crate::foundation::runloop::run_due(&mut b.m);
        crate::foundation::runloop::run_due(&mut b.m);
    }

    fn finish_watcher(b: &mut Bench) -> (u32, u32) {
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchMovieWatcher");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let ivar = b.cstr("_count");
        let ty = b.cstr("i");
        b.call_u32("_class_addIvar", &[cls, ivar, 4, 2, ty]);
        let imp = crate::libc::thumb_code(&mut b.m, &[0x6842, 0x3201, 0x6042, 0x4770]);
        let s = crate::objc::sel(&mut b.m, "finished:");
        let types = b.cstr("v12@0:4@8");
        b.call_u32("_class_addMethod", &[cls, s, imp, types]);
        b.call_u32("_objc_registerClassPair", &[cls]);
        (b.class_msg("BenchMovieWatcher", "new", &[]), s)
    }

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn pcm_movie(frames: u32, rate: u32) -> Vec<u8> {
        let table = |entries: &[&[u32]]| -> Vec<u8> {
            let mut v = vec![0u8; 4];
            v.extend((entries.len() as u32).to_be_bytes());
            for e in entries {
                for x in *e {
                    v.extend(x.to_be_bytes());
                }
            }
            v
        };
        let mut entry = vec![0u8; 28];
        entry[16..18].copy_from_slice(&1u16.to_be_bytes());
        entry[18..20].copy_from_slice(&8u16.to_be_bytes());
        entry[24..28].copy_from_slice(&(rate << 16).to_be_bytes());
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsd.extend(atom(b"sowt", &entry));
        let mut stsz = vec![0u8; 4];
        stsz.extend(1u32.to_be_bytes());
        stsz.extend(frames.to_be_bytes());
        let mdat_offset = 8u32;
        let stbl = [atom(b"stsd", &stsd), atom(b"stts", &table(&[&[frames, 1]])), atom(b"stsc", &table(&[&[1, frames, 1]])), atom(b"stsz", &stsz), atom(b"stco", &table(&[&[mdat_offset + 8]]))].concat();
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(b"soun");
        hdlr.extend([0u8; 12]);
        let mut mdhd = vec![0u8; 12];
        mdhd.extend(rate.to_be_bytes());
        mdhd.extend(frames.to_be_bytes());
        let mdia = [atom(b"mdhd", &mdhd), atom(b"hdlr", &hdlr), atom(b"minf", &atom(b"stbl", &stbl))].concat();
        let mut file = atom(b"wide", &[]);
        file.extend(atom(b"mdat", &vec![0x40u8; frames as usize]));
        file.extend(atom(b"moov", &atom(b"trak", &atom(b"mdia", &mdia))));
        file
    }

    #[test]
    fn the_background_view_stays_behind_the_movie_content() {
        let mut b = Bench::new();
        let p = b.class_msg("MPMoviePlayerController", "new", &[]);
        let v = b.msg(p, "view", &[]);
        let bg = b.msg(p, "backgroundView", &[]);
        let overlay = b.class_msg("UIView", "new", &[]);
        b.msg(v, "addSubview:", &[overlay]);
        let subs = b.msg(v, "subviews", &[]);
        assert_eq!(b.msg(subs, "count", &[]), 3);
        assert_eq!(b.msg(subs, "objectAtIndex:", &[0]), bg);
        let content = b.msg(subs, "objectAtIndex:", &[1]);
        assert_eq!(content, movie(&mut b.m, p).content);
        assert_eq!(b.msg(content, "isUserInteractionEnabled", &[]) & 0xff, 0);
        assert_eq!(b.msg(subs, "objectAtIndex:", &[2]), overlay);
    }

    #[test]
    fn a_full_screen_movie_view_moved_by_the_app_is_not_rotated_twice() {
        let mut b = Bench::new();
        let screen = crate::uikit::screen_bounds();
        b.m.fw.uikit.application = b.class_msg("UIApplication", "new", &[]);
        let window = b.class_msg("UIWindow", "alloc", &[]);
        let window = b.msg(window, "initWithFrame:", &rect_words(0.0, 0.0, screen.w, screen.h));
        b.msg(window, "makeKeyAndVisible", &[]);
        let p = b.class_msg("MPMoviePlayerController", "new", &[]);
        b.msg(p, "setOrientation:animated:", &[3, 0]);
        b.msg(p, "setFullscreen:", &[1]);
        let v = b.msg(p, "view", &[]);
        let stage = b.msg(v, "superview", &[]);
        assert_eq!(b.msg(stage, "superview", &[]), window);
        let angle = crate::uikit::orientation_angle(3);
        let rotation = |b: &mut Bench, v: Id| {
            let t = crate::uikit::view::view_data(&b.m, v).expect("view").transform;
            (t.a, t.b)
        };
        assert_eq!(rotation(&mut b, stage), (angle.cos(), angle.sin()));
        assert_eq!(rotation(&mut b, v), (1.0, 0.0));
        let host = b.class_msg("UIView", "new", &[]);
        b.msg(window, "addSubview:", &[host]);
        b.msg(host, "addSubview:", &[v]);
        drop_abandoned_stage(&mut b.m, p);
        let subs = b.msg(window, "subviews", &[]);
        assert_eq!(b.msg(subs, "count", &[]), 1);
        b.msg(p, "setFullscreen:", &[0]);
        assert_eq!(b.msg(v, "superview", &[]), host);
    }

    #[test]
    fn stopping_an_active_movie_finishes_playback_from_the_run_loop() {
        let mut b = Bench::new();
        let (watcher, s) = finish_watcher(&mut b);
        let dir = b.call_u32("_NSTemporaryDirectory", &[]);
        let name = b.string("clip.mov");
        let path = b.msg(dir, "stringByAppendingPathComponent:", &[name]);
        let data = b.data(&pcm_movie(8000, 8000));
        assert_eq!(b.msg(data, "writeToFile:atomically:", &[path, 1]) & 0xff, 1);
        let url = b.class_msg("NSURL", "fileURLWithPath:", &[path]);
        let p = b.class_msg("MPMoviePlayerController", "alloc", &[]);
        let p = b.msg(p, "initWithContentURL:", &[url]);
        b.msg(p, "setShouldAutoplay:", &[0]);
        let center = b.class_msg("NSNotificationCenter", "defaultCenter", &[]);
        let note = b.string("MPMoviePlayerPlaybackDidFinishNotification");
        b.msg(center, "addObserver:selector:name:object:", &[watcher, s, note, p]);
        drain(&mut b);
        b.msg(p, "stop", &[]);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 0);
        b.msg(p, "play", &[]);
        assert_eq!(b.msg(p, "playbackState", &[]), 1);
        b.msg(p, "stop", &[]);
        assert_eq!(b.msg(p, "playbackState", &[]), 0);
        assert_eq!(b.read_u32(watcher + 4), 0);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 1);
        b.msg(p, "stop", &[]);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 1);
    }

    #[test]
    fn load_failures_finish_playback_once_from_the_run_loop() {
        let mut b = Bench::new();
        let (watcher, s) = finish_watcher(&mut b);

        let path = b.string("/missing/intro.mov");
        let url = b.class_msg("NSURL", "alloc", &[]);
        let url = b.msg(url, "initWithString:", &[path]);
        let p = b.class_msg("MPMoviePlayerController", "alloc", &[]);
        let p = b.msg(p, "initWithContentURL:", &[url]);
        let center = b.class_msg("NSNotificationCenter", "defaultCenter", &[]);
        let note = b.string("MPMoviePlayerPlaybackDidFinishNotification");
        b.msg(center, "addObserver:selector:name:object:", &[watcher, s, note, p]);

        b.msg(p, "play", &[]);
        assert_eq!(b.read_u32(watcher + 4), 0);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 1);
        assert_eq!(b.msg(p, "loadState", &[]), 0);
        b.msg(p, "play", &[]);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 1);

        let q = b.class_msg("MPMoviePlayerController", "alloc", &[]);
        let q = b.msg(q, "initWithContentURL:", &[url]);
        b.msg(center, "addObserver:selector:name:object:", &[watcher, s, note, q]);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 2);
        b.msg(q, "prepareToPlay", &[]);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 2);

        let r = b.class_msg("MPMoviePlayerController", "new", &[]);
        b.msg(r, "setContentURL:", &[url]);
        b.msg(center, "addObserver:selector:name:object:", &[watcher, s, note, r]);
        b.msg(r, "prepareToPlay", &[]);
        assert_eq!(b.read_u32(watcher + 4), 2);
        drain(&mut b);
        assert_eq!(b.read_u32(watcher + 4), 3);
    }
}

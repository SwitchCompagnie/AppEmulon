use crate::foundation::string::{get_or_constant, new_autoreleased};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, responds_to, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct MusicPlayerData {
    repeat: i32,
    shuffle: i32,
    volume: f32,
    notifying: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct QueryData {
    predicates: Vec<Id>,
    grouping: i32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PropertyPredicateData {
    value: Id,
    property: Id,
    comparison: i32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct CollectionData {
    items: Vec<Id>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct PickerData {
    delegate: Id,
    media_types: u32,
    multiple: bool,
    prompt: Id,
}

fn player(m: &mut Machine, this: Id) -> &mut MusicPlayerData {
    if m.objc.host::<MusicPlayerData>(this).is_none() {
        m.objc.set_host(this, MusicPlayerData { repeat: 0, shuffle: 0, volume: 1.0, notifying: false });
    }
    m.objc.host_mut::<MusicPlayerData>(this).expect("music player")
}

pub fn system_volume(m: &Machine) -> f32 {
    [m.fw.media.ipod_player, m.fw.media.app_player]
        .iter()
        .find_map(|p| m.objc.host::<MusicPlayerData>(*p).map(|d| d.volume))
        .unwrap_or(1.0)
}

fn singleton(m: &mut Machine, cls: Class, slot: fn(&mut Machine) -> &mut Id) -> Id {
    if *slot(m) == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        player(m, o);
        *slot(m) = o;
    }
    *slot(m)
}

fn ipod_player(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = singleton(m, cls, |m| &mut m.fw.media.ipod_player);
    m.ret_u32(r);
}

fn application_player(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = singleton(m, cls, |m| &mut m.fw.media.app_player);
    m.ret_u32(r);
}

fn default_library(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.media.library == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.media.library = o;
    }
    let r = m.fw.media.library;
    m.ret_u32(r);
}

fn library_notifications(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn zero_i32(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn nil_getter(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn zero_f64(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f64(0.0);
}

fn repeat_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).repeat;
    m.ret_i32(r);
}

fn set_repeat_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    player(m, this).repeat = v;
}

fn shuffle_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).shuffle;
    m.ret_i32(r);
}

fn set_shuffle_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    player(m, this).shuffle = v;
}

fn volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = player(m, this).volume;
    m.ret_f32(r);
}

fn set_volume(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    let notifying = player(m, this).notifying;
    player(m, this).volume = v.clamp(0.0, 1.0);
    if notifying {
        post(m, this, "MPMusicPlayerControllerVolumeDidChangeNotification");
    }
}

fn post(m: &mut Machine, obj: Id, name: &str) {
    let n = get_or_constant(m, name);
    let note = crate::foundation::notification::new_notification(m, n, obj, NIL);
    crate::foundation::notification::post(m, note);
}

fn set_now_playing(m: &mut Machine) {
    let (_this, _sel, item): (Id, Sel, Id) = m.args();
    if item != NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "MPMusicPlayerController: the item is not in the current queue");
    }
}

fn set_queue(m: &mut Machine) {
    let (_this, _sel, _q): (Id, Sel, Id) = m.args();
}

fn transport(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn begin_notifications(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    player(m, this).notifying = true;
}

fn end_notifications(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    player(m, this).notifying = false;
}

fn index_of_now_playing(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(u32::MAX);
}

fn query(m: &mut Machine, this: Id) -> &mut QueryData {
    if m.objc.host::<QueryData>(this).is_none() {
        m.objc.set_host(this, QueryData::default());
    }
    m.objc.host_mut::<QueryData>(this).expect("query")
}

fn query_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    query(m, this);
    m.ret_u32(this);
}

fn query_init_with_predicates(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let items = if set == NIL { Vec::new() } else { crate::foundation::set::items_of(m, set) };
    crate::foundation::util::retain_all(m, &items);
    query(m, this).predicates = items;
    m.ret_u32(this);
}

fn grouped_query(m: &mut Machine, cls: Class, grouping: i32) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, QueryData { predicates: Vec::new(), grouping });
    autorelease(m, o)
}

macro_rules! query_ctor {
    ($name:ident, $g:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let r = grouped_query(m, cls, $g);
            m.ret_u32(r);
        }
    };
}

query_ctor!(songs_query, 0);
query_ctor!(albums_query, 1);
query_ctor!(artists_query, 2);
query_ctor!(album_artists_query, 3);
query_ctor!(composers_query, 4);
query_ctor!(genres_query, 5);
query_ctor!(playlists_query, 6);
query_ctor!(podcasts_query, 7);
query_ctor!(audiobooks_query, 8);
query_ctor!(compilations_query, 9);

fn add_filter(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = objc::retain(m, p);
    query(m, this).predicates.push(p);
}

fn remove_filter(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let q = query(m, this);
    let had = q.predicates.contains(&p);
    q.predicates.retain(|x| *x != p);
    if had {
        objc::release(m, p);
    }
}

fn filter_predicates(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = query(m, this).predicates.clone();
    let s = crate::foundation::set::new_set(m, &items);
    let r = autorelease(m, s);
    m.ret_u32(r);
}

fn grouping_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = query(m, this).grouping;
    m.ret_i32(r);
}

fn set_grouping_type(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    query(m, this).grouping = v;
}

fn empty_array(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn query_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<QueryData>(this).map(|q| q.predicates.clone()) {
        crate::foundation::util::release_all(m, &p);
    }
    free_object(m, this);
}

fn new_property_predicate(m: &mut Machine, cls: Class, value: Id, property: Id, comparison: i32) -> Id {
    let o = alloc_object(m, cls);
    let value = objc::retain(m, value);
    let property = objc::msg(m, property, "copy", &[]);
    m.objc.set_host(o, PropertyPredicateData { value, property, comparison });
    autorelease(m, o)
}

fn predicate_with_value(m: &mut Machine) {
    let (cls, _sel, v, p): (Class, Sel, Id, Id) = m.args();
    let r = new_property_predicate(m, cls, v, p, 0);
    m.ret_u32(r);
}

fn predicate_with_value_comparison(m: &mut Machine) {
    let (cls, _sel, v, p, c): (Class, Sel, Id, Id, i32) = m.args();
    let r = new_property_predicate(m, cls, v, p, c);
    m.ret_u32(r);
}

fn pred_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PropertyPredicateData>(this).map(|p| p.value).unwrap_or(NIL);
    m.ret_u32(r);
}

fn pred_property(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PropertyPredicateData>(this).map(|p| p.property).unwrap_or(NIL);
    m.ret_u32(r);
}

fn pred_comparison(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PropertyPredicateData>(this).map(|p| p.comparison).unwrap_or(0);
    m.ret_i32(r);
}

fn pred_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<PropertyPredicateData>(this) {
        let all = [p.value, p.property];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn collection_with_items(m: &mut Machine) {
    let (cls, _sel, arr): (Class, Sel, Id) = m.args();
    let items = crate::foundation::array::items_of(m, arr);
    crate::foundation::util::retain_all(m, &items);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CollectionData { items });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn collection_init_with_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = crate::foundation::array::items_of(m, arr);
    crate::foundation::util::retain_all(m, &items);
    m.objc.set_host(this, CollectionData { items });
    m.ret_u32(this);
}

fn collection_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<CollectionData>(this).map(|c| c.items.clone()).unwrap_or_default();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn collection_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CollectionData>(this).map(|c| c.items.len()).unwrap_or(0) as u32;
    m.ret_u32(r);
}

fn collection_representative(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CollectionData>(this).and_then(|c| c.items.first().copied()).unwrap_or(NIL);
    m.ret_u32(r);
}

fn collection_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(items) = m.objc.host::<CollectionData>(this).map(|c| c.items.clone()) {
        crate::foundation::util::release_all(m, &items);
    }
    free_object(m, this);
}

fn item_value_for_property(m: &mut Machine) {
    let (_this, _sel, _p): (Id, Sel, Id) = m.args();
    m.ret_u32(NIL);
}

fn picker(m: &mut Machine, this: Id) -> &mut PickerData {
    m.fw.media.pickers.entry(this).or_insert_with(|| PickerData { media_types: 0xff, ..Default::default() })
}

fn call_vc_impl(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn picker_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = call_vc_impl(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    m.ret_u32(r);
}

fn picker_init_with_types(m: &mut Machine) {
    let (this, _sel, types): (Id, Sel, u32) = m.args();
    let r = call_vc_impl(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    picker(m, r).media_types = types;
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

fn picker_media_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).media_types;
    m.ret_u32(r);
}

fn picker_multiple(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).multiple;
    m.ret_bool(r);
}

fn picker_set_multiple(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    picker(m, this).multiple = v;
}

fn picker_prompt(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).prompt;
    m.ret_u32(r);
}

fn picker_set_prompt(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = if p == NIL { NIL } else { objc::msg(m, p, "copy", &[]) };
    let old = std::mem::replace(&mut picker(m, this).prompt, p);
    objc::release(m, old);
}

fn rect_words(x: f32, y: f32, w: f32, h: f32) -> [u32; 4] {
    [x.to_bits(), y.to_bits(), w.to_bits(), h.to_bits()]
}

fn picker_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = crate::uikit::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &rect_words(0.0, 0.0, b.w, b.h));
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, v, "setBackgroundColor:", &[white]);
    let bar = msg_class(m, "UIView", "alloc", &[]);
    let bar = msg(m, bar, "initWithFrame:", &rect_words(0.0, 0.0, b.w, 44.0));
    let gray = msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[0.43f32.to_bits(), 0.52f32.to_bits(), 0.64f32.to_bits(), 1f32.to_bits()]);
    msg(m, bar, "setBackgroundColor:", &[gray]);
    msg(m, v, "addSubview:", &[bar]);
    objc::release(m, bar);
    let title = msg_class(m, "UILabel", "alloc", &[]);
    let title = msg(m, title, "initWithFrame:", &rect_words(80.0, 0.0, b.w - 160.0, 44.0));
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, title, "setBackgroundColor:", &[clear]);
    let white2 = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, title, "setTextColor:", &[white2]);
    let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[20f32.to_bits()]);
    msg(m, title, "setFont:", &[font]);
    msg(m, title, "setTextAlignment:", &[1]);
    let t = new_autoreleased(m, "Songs");
    msg(m, title, "setText:", &[t]);
    msg(m, v, "addSubview:", &[title]);
    objc::release(m, title);
    let cancel = msg_class(m, "UIButton", "buttonWithType:", &[1]);
    msg(m, cancel, "setFrame:", &rect_words(b.w - 75.0, 7.0, 68.0, 30.0));
    let ct = new_autoreleased(m, "Cancel");
    msg(m, cancel, "setTitle:forState:", &[ct, 0]);
    let s = objc::sel(m, "_appemulonCancel:");
    msg(m, cancel, "addTarget:action:forControlEvents:", &[this, s, 1 << 6]);
    msg(m, v, "addSubview:", &[cancel]);
    let empty = msg_class(m, "UILabel", "alloc", &[]);
    let empty = msg(m, empty, "initWithFrame:", &rect_words(0.0, b.h / 2.0 - 20.0, b.w, 40.0));
    msg(m, empty, "setBackgroundColor:", &[clear]);
    let ef = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[18f32.to_bits()]);
    msg(m, empty, "setFont:", &[ef]);
    msg(m, empty, "setTextAlignment:", &[1]);
    let et = new_autoreleased(m, "No Songs");
    msg(m, empty, "setText:", &[et]);
    msg(m, v, "addSubview:", &[empty]);
    objc::release(m, empty);
    msg(m, this, "setView:", &[v]);
    objc::release(m, v);
}

fn picker_cancel(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let d = picker(m, this).delegate;
    if d != NIL && responds_to(m, d, "mediaPickerDidCancel:") {
        msg(m, d, "mediaPickerDidCancel:", &[this]);
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn picker_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.fw.media.pickers.remove(&this) {
        objc::release(m, p.prompt);
    }
    call_vc_impl(m, this, "dealloc", &[]);
}

fn cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! string_data {
    ($name:ident, $s:expr) => {
        fn $name(m: &mut Machine) -> GuestPtr {
            cell(m, $s)
        }
    };
}

string_data!(preload_done, "MPMoviePlayerContentPreloadDidFinishNotification");
string_data!(playback_done, "MPMoviePlayerPlaybackDidFinishNotification");
string_data!(thumbnail_image_key, "MPMoviePlayerThumbnailImageKey");
string_data!(thumbnail_done, "MPMoviePlayerThumbnailImageRequestDidFinishNotification");
string_data!(thumbnail_error_key, "MPMoviePlayerThumbnailErrorKey");
string_data!(ready_for_display_changed, "MPMoviePlayerReadyForDisplayDidChangeNotification");
string_data!(media_types_available, "MPMovieMediaTypesAvailableNotification");
string_data!(prop_album_artist, "albumArtist");
string_data!(prop_composer, "composer");
string_data!(prepared_changed, "MPMediaPlaybackIsPreparedToPlayDidChangeNotification");
string_data!(scaling_changed, "MPMoviePlayerScalingModeDidChangeNotification");
string_data!(now_playing_changed, "MPMusicPlayerControllerNowPlayingItemDidChangeNotification");
string_data!(state_changed, "MPMusicPlayerControllerPlaybackStateDidChangeNotification");
string_data!(volume_changed, "MPMusicPlayerControllerVolumeDidChangeNotification");
string_data!(finish_reason_key, "MPMoviePlayerPlaybackDidFinishReasonUserInfoKey");
string_data!(movie_state_changed, "MPMoviePlayerPlaybackStateDidChangeNotification");
string_data!(load_state_changed, "MPMoviePlayerLoadStateDidChangeNotification");
string_data!(natural_size_available, "MPMovieNaturalSizeAvailableNotification");
string_data!(duration_available, "MPMovieDurationAvailableNotification");
string_data!(will_enter_full, "MPMoviePlayerWillEnterFullscreenNotification");
string_data!(did_enter_full, "MPMoviePlayerDidEnterFullscreenNotification");
string_data!(will_exit_full, "MPMoviePlayerWillExitFullscreenNotification");
string_data!(did_exit_full, "MPMoviePlayerDidExitFullscreenNotification");
string_data!(now_playing_movie_changed, "MPMoviePlayerNowPlayingMovieDidChangeNotification");
string_data!(library_changed, "MPMediaLibraryDidChangeNotification");
string_data!(prop_title, "title");
string_data!(prop_artist, "artist");
string_data!(prop_genre, "genre");
string_data!(prop_album, "albumTitle");
string_data!(prop_media_type, "mediaType");
string_data!(prop_persistent_id, "persistentID");
string_data!(prop_duration, "playbackDuration");
string_data!(prop_asset_url, "assetURL");

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub ipod_player: Id,
    pub app_player: Id,
    pub library: Id,
    pub pickers: std::collections::HashMap<Id, PickerData>,
    pub tweet_sheets: std::collections::HashMap<Id, GuestPtr>,
    pub movies: Vec<Id>,
    #[serde(default)]
    pub volume_alert: Id,
}

fn volume_alert_visible(m: &mut Machine) -> bool {
    let a = m.fw.media.volume_alert;
    a != NIL && msg(m, a, "isVisible", &[]) != 0
}

fn volume_settings_alert_show(m: &mut Machine) {
    if volume_alert_visible(m) {
        return;
    }
    let old = std::mem::replace(&mut m.fw.media.volume_alert, NIL);
    if old != NIL {
        objc::release(m, old);
    }
    let a = msg_class(m, "UIAlertView", "alloc", &[]);
    let title = get_or_constant(m, "Volume");
    let done = get_or_constant(m, "Done");
    let a = msg(m, a, "initWithTitle:message:delegate:cancelButtonTitle:otherButtonTitles:", &[title, NIL, NIL, done, NIL]);
    m.fw.media.volume_alert = a;
    msg(m, a, "show", &[]);
}

fn volume_settings_alert_hide(m: &mut Machine) {
    if volume_alert_visible(m) {
        let a = m.fw.media.volume_alert;
        let index = msg(m, a, "cancelButtonIndex", &[]);
        msg(m, a, "dismissWithClickedButtonIndex:animated:", &[index, 1]);
    }
}

fn volume_settings_alert_is_visible(m: &mut Machine) {
    let r = volume_alert_visible(m);
    m.ret_bool(r);
}

pub const FUNCTIONS: &[(&str, crate::HostFn)] = &[
    ("_MPVolumeSettingsAlertShow", volume_settings_alert_show),
    ("_MPVolumeSettingsAlertHide", volume_settings_alert_hide),
    ("_MPVolumeSettingsAlertIsVisible", volume_settings_alert_is_visible),
];

#[cfg(test)]
mod volume_alert_tests {
    #[test]
    fn volume_settings_alert_shows_and_hides() {
        let mut b = crate::testbench::Bench::new();
        assert_eq!(b.call_u32("_MPVolumeSettingsAlertIsVisible", &[]), 0);
        b.call("_MPVolumeSettingsAlertShow", &[]);
        assert_eq!(b.call_u32("_MPVolumeSettingsAlertIsVisible", &[]), 1);
        let a = b.m.fw.media.volume_alert;
        let title = crate::objc::msg(&mut b.m, a, "title", &[]);
        assert_eq!(crate::foundation::string::to_rust(&mut b.m, title), "Volume");
        b.call("_MPVolumeSettingsAlertShow", &[]);
        assert_eq!(b.m.fw.media.volume_alert, a);
        b.call("_MPVolumeSettingsAlertHide", &[]);
        assert_eq!(b.call_u32("_MPVolumeSettingsAlertIsVisible", &[]), 0);
    }
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_MPMoviePlayerContentPreloadDidFinishNotification", preload_done),
    ("_MPMoviePlayerPlaybackDidFinishNotification", playback_done),
    ("_MPMoviePlayerThumbnailImageKey", thumbnail_image_key),
    ("_MPMoviePlayerThumbnailImageRequestDidFinishNotification", thumbnail_done),
    ("_MPMoviePlayerThumbnailErrorKey", thumbnail_error_key),
    ("_MPMoviePlayerReadyForDisplayDidChangeNotification", ready_for_display_changed),
    ("_MPMovieMediaTypesAvailableNotification", media_types_available),
    ("_MPMediaItemPropertyAlbumArtist", prop_album_artist),
    ("_MPMediaItemPropertyComposer", prop_composer),
    ("_MPMediaPlaybackIsPreparedToPlayDidChangeNotification", prepared_changed),
    ("_MPMoviePlayerScalingModeDidChangeNotification", scaling_changed),
    ("_MPMusicPlayerControllerNowPlayingItemDidChangeNotification", now_playing_changed),
    ("_MPMusicPlayerControllerPlaybackStateDidChangeNotification", state_changed),
    ("_MPMusicPlayerControllerVolumeDidChangeNotification", volume_changed),
    ("_MPMoviePlayerPlaybackDidFinishReasonUserInfoKey", finish_reason_key),
    ("_MPMoviePlayerPlaybackStateDidChangeNotification", movie_state_changed),
    ("_MPMoviePlayerLoadStateDidChangeNotification", load_state_changed),
    ("_MPMovieNaturalSizeAvailableNotification", natural_size_available),
    ("_MPMovieDurationAvailableNotification", duration_available),
    ("_MPMoviePlayerWillEnterFullscreenNotification", will_enter_full),
    ("_MPMoviePlayerDidEnterFullscreenNotification", did_enter_full),
    ("_MPMoviePlayerWillExitFullscreenNotification", will_exit_full),
    ("_MPMoviePlayerDidExitFullscreenNotification", did_exit_full),
    ("_MPMoviePlayerNowPlayingMovieDidChangeNotification", now_playing_movie_changed),
    ("_MPMediaLibraryDidChangeNotification", library_changed),
    ("_MPMediaItemPropertyTitle", prop_title),
    ("_MPMediaItemPropertyArtist", prop_artist),
    ("_MPMediaItemPropertyGenre", prop_genre),
    ("_MPMediaItemPropertyAlbumTitle", prop_album),
    ("_MPMediaItemPropertyMediaType", prop_media_type),
    ("_MPMediaItemPropertyPersistentID", prop_persistent_id),
    ("_MPMediaItemPropertyPlaybackDuration", prop_duration),
    ("_MPMediaItemPropertyAssetURL", prop_asset_url),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CommandCenter {
    shared: Id,
    commands: Vec<(String, Id)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RemoteCommand {
    enabled: bool,
    targets: Vec<(Id, Sel)>,
    handlers: Vec<(Id, GuestPtr)>,
}

fn shared_command_center(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let mut o = crate::uikit::ext_get::<CommandCenter>(m, cls).map(|c| c.shared).unwrap_or(NIL);
    if o == NIL {
        o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        crate::uikit::ext::<CommandCenter>(m, cls).shared = o;
    }
    m.ret_u32(o);
}

fn command_named(m: &mut Machine, center: Id, name: &str) -> Id {
    if let Some(c) = crate::uikit::ext_get::<CommandCenter>(m, center).and_then(|c| c.commands.iter().find(|(n, _)| n == name).map(|x| x.1)) {
        return c;
    }
    let cls = objc::class_named(m, "MPRemoteCommand");
    let c = alloc_object(m, cls);
    m.objc.set_host(c, RemoteCommand { enabled: true, targets: Vec::new(), handlers: Vec::new() });
    crate::uikit::ext::<CommandCenter>(m, center).commands.push((name.to_string(), c));
    c
}

macro_rules! remote_command {
    ($fn:ident, $name:literal) => {
        fn $fn(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = command_named(m, this, $name);
            m.ret_u32(r);
        }
    };
}

remote_command!(play_command, "play");
remote_command!(pause_command, "pause");
remote_command!(stop_command, "stop");
remote_command!(toggle_command, "togglePlayPause");
remote_command!(next_track_command, "nextTrack");
remote_command!(previous_track_command, "previousTrack");
remote_command!(seek_forward_command, "seekForward");
remote_command!(seek_backward_command, "seekBackward");

fn remote(m: &mut Machine, c: Id) -> &mut RemoteCommand {
    if m.objc.host::<RemoteCommand>(c).is_none() {
        m.objc.set_host(c, RemoteCommand { enabled: true, targets: Vec::new(), handlers: Vec::new() });
    }
    m.objc.host_mut::<RemoteCommand>(c).expect("remote command")
}

fn command_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = remote(m, this).enabled;
    m.ret_bool(r);
}

fn command_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    remote(m, this).enabled = v;
}

fn command_add_target(m: &mut Machine) {
    let (this, _sel, target, action): (Id, Sel, Id, Sel) = m.args();
    let r = remote(m, this);
    if !r.targets.contains(&(target, action)) {
        r.targets.push((target, action));
    }
}

fn command_add_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let token = msg_class(m, "NSObject", "new", &[]);
    let block = crate::libc::blocks::copy_block(m, block);
    remote(m, this).handlers.push((token, block));
    m.ret_u32(token);
}

fn command_remove_target_action(m: &mut Machine) {
    let (this, _sel, target, action): (Id, Sel, Id, Sel) = m.args();
    remote(m, this).targets.retain(|t| !(t.0 == target && (action == 0 || t.1 == action)));
}

fn command_remove_target(m: &mut Machine) {
    let (this, _sel, target): (Id, Sel, Id) = m.args();
    let r = remote(m, this);
    r.targets.retain(|t| target != NIL && t.0 != target);
    let gone: Vec<(Id, GuestPtr)> = if target == NIL { std::mem::take(&mut r.handlers) } else { r.handlers.iter().copied().filter(|h| h.0 == target).collect() };
    r.handlers.retain(|h| target != NIL && h.0 != target);
    for (token, block) in gone {
        crate::libc::blocks::release_block(m, block);
        objc::release(m, token);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "MPRemoteCommandCenter",
        superclass: Some("NSObject"),
        class_methods: &[("sharedCommandCenter", shared_command_center)],
        instance_methods: &[
            ("playCommand", play_command),
            ("pauseCommand", pause_command),
            ("stopCommand", stop_command),
            ("togglePlayPauseCommand", toggle_command),
            ("nextTrackCommand", next_track_command),
            ("previousTrackCommand", previous_track_command),
            ("seekForwardCommand", seek_forward_command),
            ("seekBackwardCommand", seek_backward_command),
        ],
    },
    ClassTemplate {
        name: "MPRemoteCommand",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("isEnabled", command_enabled),
            ("setEnabled:", command_set_enabled),
            ("addTarget:action:", command_add_target),
            ("addTargetWithHandler:", command_add_handler),
            ("removeTarget:action:", command_remove_target_action),
            ("removeTarget:", command_remove_target),
        ],
    },
    ClassTemplate {
        name: "MPMediaLibrary",
        superclass: Some("NSObject"),
        class_methods: &[("defaultMediaLibrary", default_library)],
        instance_methods: &[
            ("beginGeneratingLibraryChangeNotifications", library_notifications),
            ("endGeneratingLibraryChangeNotifications", library_notifications),
        ],
    },
    ClassTemplate {
        name: "MPMusicPlayerController",
        superclass: Some("NSObject"),
        class_methods: &[("iPodMusicPlayer", ipod_player), ("systemMusicPlayer", ipod_player), ("applicationMusicPlayer", application_player)],
        instance_methods: &[
            ("playbackState", zero_i32),
            ("repeatMode", repeat_mode),
            ("setRepeatMode:", set_repeat_mode),
            ("shuffleMode", shuffle_mode),
            ("setShuffleMode:", set_shuffle_mode),
            ("volume", volume),
            ("setVolume:", set_volume),
            ("nowPlayingItem", nil_getter),
            ("setNowPlayingItem:", set_now_playing),
            ("currentPlaybackTime", zero_f64),
            ("indexOfNowPlayingItem", index_of_now_playing),
            ("setQueueWithQuery:", set_queue),
            ("setQueueWithItemCollection:", set_queue),
            ("play", transport),
            ("pause", transport),
            ("stop", transport),
            ("skipToNextItem", transport),
            ("skipToPreviousItem", transport),
            ("skipToBeginning", transport),
            ("beginSeekingForward", transport),
            ("beginSeekingBackward", transport),
            ("endSeeking", transport),
            ("beginGeneratingPlaybackNotifications", begin_notifications),
            ("endGeneratingPlaybackNotifications", end_notifications),
        ],
    },
    ClassTemplate {
        name: "MPMediaQuery",
        superclass: Some("NSObject"),
        class_methods: &[
            ("songsQuery", songs_query),
            ("albumsQuery", albums_query),
            ("artistsQuery", artists_query),
            ("albumArtistsQuery", album_artists_query),
            ("composersQuery", composers_query),
            ("genresQuery", genres_query),
            ("playlistsQuery", playlists_query),
            ("podcastsQuery", podcasts_query),
            ("audiobooksQuery", audiobooks_query),
            ("compilationsQuery", compilations_query),
        ],
        instance_methods: &[
            ("init", query_init),
            ("initWithFilterPredicates:", query_init_with_predicates),
            ("addFilterPredicate:", add_filter),
            ("removeFilterPredicate:", remove_filter),
            ("filterPredicates", filter_predicates),
            ("groupingType", grouping_type),
            ("setGroupingType:", set_grouping_type),
            ("items", empty_array),
            ("collections", empty_array),
            ("dealloc", query_dealloc),
        ],
    },
    ClassTemplate { name: "MPMediaPredicate", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "MPMediaPropertyPredicate",
        superclass: Some("MPMediaPredicate"),
        class_methods: &[
            ("predicateWithValue:forProperty:", predicate_with_value),
            ("predicateWithValue:forProperty:comparisonType:", predicate_with_value_comparison),
        ],
        instance_methods: &[
            ("value", pred_value),
            ("property", pred_property),
            ("comparisonType", pred_comparison),
            ("dealloc", pred_dealloc),
        ],
    },
    ClassTemplate {
        name: "MPMediaEntity",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("valueForProperty:", item_value_for_property)],
    },
    ClassTemplate { name: "MPMediaItem", superclass: Some("MPMediaEntity"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "MPMediaItemCollection",
        superclass: Some("MPMediaEntity"),
        class_methods: &[("collectionWithItems:", collection_with_items)],
        instance_methods: &[
            ("initWithItems:", collection_init_with_items),
            ("items", collection_items),
            ("count", collection_count),
            ("representativeItem", collection_representative),
            ("dealloc", collection_dealloc),
        ],
    },
    ClassTemplate {
        name: "MPMediaPickerController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("init", picker_init),
            ("initWithMediaTypes:", picker_init_with_types),
            ("delegate", picker_delegate),
            ("setDelegate:", picker_set_delegate),
            ("mediaTypes", picker_media_types),
            ("allowsPickingMultipleItems", picker_multiple),
            ("setAllowsPickingMultipleItems:", picker_set_multiple),
            ("prompt", picker_prompt),
            ("setPrompt:", picker_set_prompt),
            ("loadView", picker_load_view),
            ("_appemulonCancel:", picker_cancel),
            ("dealloc", picker_dealloc),
        ],
    },
];

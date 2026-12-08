use crate::foundation::runloop::call_block_later;
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const NOT_AUTHENTICATED: i32 = 6;
const COMMUNICATIONS_FAILURE: i32 = 3;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ScoreData {
    category: Id,
    value: i64,
    context: u64,
    date: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct AchievementData {
    identifier: Id,
    percent: f64,
    date: Id,
    shows_banner: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct LeaderboardData {
    category: Id,
    player_ids: Id,
    time_scope: i32,
    player_scope: i32,
    range: (u32, u32),
}

fn gk_error(m: &mut Machine, code: i32) -> Id {
    let msg = match code {
        COMMUNICATIONS_FAILURE => "The requested operation could not be completed because the Internet connection appears to be offline.",
        _ => "The requested operation could not be completed because local player has not been authenticated.",
    };
    crate::foundation::error::new_error(m, "GKErrorDomain", code, msg)
}

pub fn not_authenticated_error(m: &mut Machine) -> Id {
    gk_error(m, NOT_AUTHENTICATED)
}

fn local_player(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.gamekit.local_player == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.gamekit.local_player = o;
    }
    let r = m.fw.gamekit.local_player;
    m.ret_u32(r);
}

fn bool_no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn nil_getter(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn authenticate(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, COMMUNICATIONS_FAILURE);
    call_block_later(m, handler, &[e]);
}

fn authenticate_handler(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.gamekit.authenticate_handler;
    m.ret_u32(r);
}

fn set_authenticate_handler(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let h = if handler == 0 { 0 } else { crate::libc::blocks::copy_block(m, handler) };
    let old = std::mem::replace(&mut m.fw.gamekit.authenticate_handler, h);
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
    if h != 0 {
        let e = gk_error(m, COMMUNICATIONS_FAILURE);
        call_block_later(m, h, &[NIL, e]);
    }
}

fn load_friends(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn load_photo(m: &mut Machine) {
    let (_this, _sel, _size, handler): (Id, Sel, u32, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn load_players(m: &mut Machine) {
    let (_cls, _sel, _ids, handler): (Class, Sel, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn score(m: &mut Machine, this: Id) -> &mut ScoreData {
    if m.objc.host::<ScoreData>(this).is_none() {
        m.objc.set_host(this, ScoreData::default());
    }
    m.objc.host_mut::<ScoreData>(this).expect("score")
}

fn score_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let now = crate::foundation::date::now_reference();
    let d = crate::foundation::date::new_date(m, now);
    score(m, this).date = d;
    m.ret_u32(this);
}

fn score_init_with_category(m: &mut Machine) {
    let (this, _sel, cat): (Id, Sel, Id) = m.args();
    let now = crate::foundation::date::now_reference();
    let d = crate::foundation::date::new_date(m, now);
    let cat = objc::msg(m, cat, "copy", &[]);
    let s = score(m, this);
    s.date = d;
    s.category = cat;
    m.ret_u32(this);
}

fn score_category(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = score(m, this).category;
    m.ret_u32(r);
}

fn score_set_category(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::msg(m, c, "copy", &[]);
    let old = std::mem::replace(&mut score(m, this).category, c);
    objc::release(m, old);
}

fn score_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = score(m, this).value;
    m.ret_u64(r as u64);
}

fn score_set_value(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i64) = m.args();
    score(m, this).value = v;
}

fn score_context(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = score(m, this).context;
    m.ret_u64(r);
}

fn score_set_context(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u64) = m.args();
    score(m, this).context = v;
}

fn score_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = score(m, this).date;
    m.ret_u32(r);
}

fn score_formatted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = score(m, this).value;
    let r = crate::foundation::string::new_autoreleased(m, &v.to_string());
    m.ret_u32(r);
}

fn score_rank(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn report_with_handler(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[e]);
}

fn score_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ScoreData>(this) {
        let all = [d.category, d.date];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn ach(m: &mut Machine, this: Id) -> &mut AchievementData {
    if m.objc.host::<AchievementData>(this).is_none() {
        m.objc.set_host(this, AchievementData::default());
    }
    m.objc.host_mut::<AchievementData>(this).expect("achievement")
}

fn ach_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ach(m, this);
    m.ret_u32(this);
}

fn ach_init_with_identifier(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    let ident = objc::msg(m, ident, "copy", &[]);
    ach(m, this).identifier = ident;
    m.ret_u32(this);
}

fn ach_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).identifier;
    m.ret_u32(r);
}

fn ach_set_identifier(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::msg(m, v, "copy", &[]);
    let old = std::mem::replace(&mut ach(m, this).identifier, v);
    objc::release(m, old);
}

fn ach_percent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).percent;
    m.ret_f64(r);
}

fn ach_set_percent(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    let now = crate::foundation::date::now_reference();
    let d = crate::foundation::date::new_date(m, now);
    let a = ach(m, this);
    a.percent = v.clamp(0.0, 100.0);
    let old = std::mem::replace(&mut a.date, d);
    objc::release(m, old);
}

fn ach_completed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).percent >= 100.0;
    m.ret_bool(r);
}

fn ach_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).date;
    m.ret_u32(r);
}

fn ach_banner(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).shows_banner;
    m.ret_bool(r);
}

fn ach_set_banner(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ach(m, this).shows_banner = v;
}

fn ach_load(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn ach_reset(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[e]);
}

fn ach_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<AchievementData>(this) {
        let all = [d.identifier, d.date];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn board(m: &mut Machine, this: Id) -> &mut LeaderboardData {
    if m.objc.host::<LeaderboardData>(this).is_none() {
        m.objc.set_host(this, LeaderboardData { time_scope: 2, range: (1, 25), ..Default::default() });
    }
    m.objc.host_mut::<LeaderboardData>(this).expect("leaderboard")
}

fn board_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    board(m, this);
    m.ret_u32(this);
}

fn board_init_with_players(m: &mut Machine) {
    let (this, _sel, ids): (Id, Sel, Id) = m.args();
    let ids = objc::retain(m, ids);
    board(m, this).player_ids = ids;
    m.ret_u32(this);
}

fn board_category(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = board(m, this).category;
    m.ret_u32(r);
}

fn board_set_category(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::msg(m, v, "copy", &[]);
    let old = std::mem::replace(&mut board(m, this).category, v);
    objc::release(m, old);
}

fn board_time_scope(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = board(m, this).time_scope;
    m.ret_i32(r);
}

fn board_set_time_scope(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    board(m, this).time_scope = v;
}

fn board_player_scope(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = board(m, this).player_scope;
    m.ret_i32(r);
}

fn board_set_player_scope(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    board(m, this).player_scope = v;
}

fn board_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (a, b) = board(m, this).range;
    m.ret_words(dest, &[a, b]);
}

fn board_set_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    board(m, this).range = (loc, len);
}

fn board_max_range(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(0);
}

fn board_load_scores(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn board_load_categories(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, NIL, e]);
}

fn board_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<LeaderboardData>(this) {
        let all = [d.category, d.player_ids];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MatchRequestData {
    min_players: u32,
    max_players: u32,
    player_group: u32,
    player_attributes: u32,
    players_to_invite: Id,
}

fn match_request(m: &mut Machine, this: Id) -> &mut MatchRequestData {
    if m.objc.host::<MatchRequestData>(this).is_none() {
        m.objc.set_host(this, MatchRequestData { min_players: 2, max_players: 4, player_group: 0, player_attributes: 0, players_to_invite: NIL });
    }
    m.objc.host_mut::<MatchRequestData>(this).expect("match request")
}

fn request_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    match_request(m, this);
    m.ret_u32(this);
}

macro_rules! request_u32 {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = match_request(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, u32) = m.args();
            match_request(m, this).$field = v;
        }
    };
}

request_u32!(request_min, request_set_min, min_players);
request_u32!(request_max, request_set_max, max_players);
request_u32!(request_group, request_set_group, player_group);
request_u32!(request_attributes, request_set_attributes, player_attributes);

fn request_invitees(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match_request(m, this).players_to_invite;
    m.ret_u32(r);
}

fn request_set_invitees(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut match_request(m, this).players_to_invite, v);
    objc::release(m, old);
}

fn request_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(v) = m.objc.host::<MatchRequestData>(this).map(|d| d.players_to_invite) {
        objc::release(m, v);
    }
    free_object(m, this);
}

fn shared_matchmaker(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.gamekit.matchmaker == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.gamekit.matchmaker = o;
    }
    let r = m.fw.gamekit.matchmaker;
    m.ret_u32(r);
}

fn matchmaker_find(m: &mut Machine) {
    let (_this, _sel, _request, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn matchmaker_add_players(m: &mut Machine) {
    let (_this, _sel, _match, _request, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[e]);
}

fn matchmaker_query_group(m: &mut Machine) {
    let (_this, _sel, _group, handler): (Id, Sel, u32, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[0, e]);
}

fn matchmaker_query(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[0, e]);
}

fn matchmaker_invite_handler(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.gamekit.invite_handler;
    m.ret_u32(r);
}

fn matchmaker_set_invite_handler(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let h = if handler == 0 { 0 } else { crate::libc::blocks::copy_block(m, handler) };
    let old = std::mem::replace(&mut m.fw.gamekit.invite_handler, h);
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
}

fn matchmaker_cancel(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn matchmaker_vc_init(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    free_object(m, this);
    m.ret_u32(NIL);
}

fn auth_change_name(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "GKPlayerAuthenticationDidChangeNotificationName");
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, o);
    cell
}

fn player_change_name(m: &mut Machine) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, "GKPlayerDidChangeNotificationName");
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, o);
    cell
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ChallengeData {
    issuing_player: Id,
    receiving_player: Id,
    state: u32,
    issue_date: Id,
    completion_date: Id,
    message: Id,
    subject: Id,
}

fn challenge(m: &mut Machine, this: Id) -> &mut ChallengeData {
    if m.objc.host::<ChallengeData>(this).is_none() {
        m.objc.set_host(this, ChallengeData::default());
    }
    m.objc.host_mut::<ChallengeData>(this).expect("challenge")
}

fn challenge_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    challenge(m, this);
    m.ret_u32(this);
}

fn challenge_load_received(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

macro_rules! challenge_obj {
    ($get:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = challenge(m, this).$field;
            m.ret_u32(r);
        }
    };
}

challenge_obj!(challenge_issuing_player, issuing_player);
challenge_obj!(challenge_receiving_player, receiving_player);
challenge_obj!(challenge_issue_date, issue_date);
challenge_obj!(challenge_completion_date, completion_date);
challenge_obj!(challenge_message, message);
challenge_obj!(challenge_subject, subject);

fn challenge_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = challenge(m, this).state;
    m.ret_u32(r);
}

fn challenge_decline(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = challenge(m, this);
    if d.state == 1 {
        d.state = 3;
    }
}

fn challenge_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ChallengeData>(this) {
        let all = [d.issuing_player, d.receiving_player, d.issue_date, d.completion_date, d.message, d.subject];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn challenge_event_handler(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.gamekit.challenge_handler == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.gamekit.challenge_handler = o;
    }
    let r = m.fw.gamekit.challenge_handler;
    m.ret_u32(r);
}

fn challenge_handler_delegate(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.gamekit.challenge_delegate;
    m.ret_u32(r);
}

fn challenge_handler_set_delegate(m: &mut Machine) {
    let (_this, _sel, delegate): (Id, Sel, Id) = m.args();
    m.fw.gamekit.challenge_delegate = delegate;
}

fn issue_challenge(m: &mut Machine) {
    let (_this, _sel, _players, _message): (Id, Sel, Id, Id) = m.args();
}

fn select_challengeable(m: &mut Machine) {
    let (_this, _sel, _players, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

pub const DATA: &[(&str, DataFn)] = &[("_GKPlayerAuthenticationDidChangeNotificationName", auth_change_name), ("_GKPlayerDidChangeNotificationName", player_change_name)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GKMatchRequest",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", request_init),
            ("minPlayers", request_min),
            ("setMinPlayers:", request_set_min),
            ("maxPlayers", request_max),
            ("setMaxPlayers:", request_set_max),
            ("playerGroup", request_group),
            ("setPlayerGroup:", request_set_group),
            ("playerAttributes", request_attributes),
            ("setPlayerAttributes:", request_set_attributes),
            ("playersToInvite", request_invitees),
            ("setPlayersToInvite:", request_set_invitees),
            ("dealloc", request_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKMatchmaker",
        superclass: Some("NSObject"),
        class_methods: &[("sharedMatchmaker", shared_matchmaker)],
        instance_methods: &[
            ("findMatchForRequest:withCompletionHandler:", matchmaker_find),
            ("findPlayersForHostedMatchRequest:withCompletionHandler:", matchmaker_find),
            ("addPlayersToMatch:matchRequest:completionHandler:", matchmaker_add_players),
            ("queryPlayerGroupActivity:withCompletionHandler:", matchmaker_query_group),
            ("queryActivityWithCompletionHandler:", matchmaker_query),
            ("inviteHandler", matchmaker_invite_handler),
            ("setInviteHandler:", matchmaker_set_invite_handler),
            ("cancel", matchmaker_cancel),
        ],
    },
    ClassTemplate {
        name: "GKMatchmakerViewController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[("initWithMatchRequest:", matchmaker_vc_init), ("initWithInvite:", matchmaker_vc_init)],
    },
    ClassTemplate {
        name: "GKPlayer",
        superclass: Some("NSObject"),
        class_methods: &[("loadPlayersForIdentifiers:withCompletionHandler:", load_players)],
        instance_methods: &[("playerID", nil_getter), ("alias", nil_getter), ("displayName", nil_getter), ("isFriend", bool_no), ("loadPhotoForSize:withCompletionHandler:", load_photo)],
    },
    ClassTemplate {
        name: "GKLocalPlayer",
        superclass: Some("GKPlayer"),
        class_methods: &[("localPlayer", local_player)],
        instance_methods: &[
            ("isAuthenticated", bool_no),
            ("isUnderage", bool_no),
            ("friends", nil_getter),
            ("authenticateWithCompletionHandler:", authenticate),
            ("authenticateHandler", authenticate_handler),
            ("setAuthenticateHandler:", set_authenticate_handler),
            ("loadFriendsWithCompletionHandler:", load_friends),
        ],
    },
    ClassTemplate {
        name: "GKScore",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", score_init),
            ("initWithCategory:", score_init_with_category),
            ("category", score_category),
            ("setCategory:", score_set_category),
            ("value", score_value),
            ("setValue:", score_set_value),
            ("context", score_context),
            ("setContext:", score_set_context),
            ("date", score_date),
            ("formattedValue", score_formatted),
            ("playerID", nil_getter),
            ("rank", score_rank),
            ("reportScoreWithCompletionHandler:", report_with_handler),
            ("issueChallengeToPlayers:message:", issue_challenge),
            ("dealloc", score_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKAchievement",
        superclass: Some("NSObject"),
        class_methods: &[("loadAchievementsWithCompletionHandler:", ach_load), ("resetAchievementsWithCompletionHandler:", ach_reset)],
        instance_methods: &[
            ("init", ach_init),
            ("initWithIdentifier:", ach_init_with_identifier),
            ("identifier", ach_identifier),
            ("setIdentifier:", ach_set_identifier),
            ("percentComplete", ach_percent),
            ("setPercentComplete:", ach_set_percent),
            ("isCompleted", ach_completed),
            ("isHidden", bool_no),
            ("lastReportedDate", ach_date),
            ("showsCompletionBanner", ach_banner),
            ("setShowsCompletionBanner:", ach_set_banner),
            ("reportAchievementWithCompletionHandler:", report_with_handler),
            ("issueChallengeToPlayers:message:", issue_challenge),
            ("selectChallengeablePlayerIDs:withCompletionHandler:", select_challengeable),
            ("dealloc", ach_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKLeaderboard",
        superclass: Some("NSObject"),
        class_methods: &[("loadCategoriesWithCompletionHandler:", board_load_categories)],
        instance_methods: &[
            ("init", board_init),
            ("initWithPlayerIDs:", board_init_with_players),
            ("category", board_category),
            ("setCategory:", board_set_category),
            ("timeScope", board_time_scope),
            ("setTimeScope:", board_set_time_scope),
            ("playerScope", board_player_scope),
            ("setPlayerScope:", board_set_player_scope),
            ("range", board_range),
            ("maxRange", board_max_range),
            ("setRange:", board_set_range),
            ("scores", nil_getter),
            ("localPlayerScore", nil_getter),
            ("isLoading", bool_no),
            ("loadScoresWithCompletionHandler:", board_load_scores),
            ("dealloc", board_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKChallenge",
        superclass: Some("NSObject"),
        class_methods: &[("loadReceivedChallengesWithCompletionHandler:", challenge_load_received)],
        instance_methods: &[
            ("init", challenge_init),
            ("issuingPlayerID", challenge_issuing_player),
            ("receivingPlayerID", challenge_receiving_player),
            ("state", challenge_state),
            ("issueDate", challenge_issue_date),
            ("completionDate", challenge_completion_date),
            ("message", challenge_message),
            ("decline", challenge_decline),
            ("dealloc", challenge_dealloc),
        ],
    },
    ClassTemplate { name: "GKScoreChallenge", superclass: Some("GKChallenge"), class_methods: &[], instance_methods: &[("score", challenge_subject)] },
    ClassTemplate { name: "GKAchievementChallenge", superclass: Some("GKChallenge"), class_methods: &[], instance_methods: &[("achievement", challenge_subject)] },
    ClassTemplate {
        name: "GKChallengeEventHandler",
        superclass: Some("NSObject"),
        class_methods: &[("challengeEventHandler", challenge_event_handler)],
        instance_methods: &[("delegate", challenge_handler_delegate), ("setDelegate:", challenge_handler_set_delegate)],
    },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub local_player: Id,
    matchmaker: Id,
    invite_handler: GuestPtr,
    authenticate_handler: GuestPtr,
    challenge_handler: Id,
    challenge_delegate: Id,
    #[serde(default)]
    pub turn_handler: Id,
    #[serde(default)]
    pub turn_delegate: Id,
}

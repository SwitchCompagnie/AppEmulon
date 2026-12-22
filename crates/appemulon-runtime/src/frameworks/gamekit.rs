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
    #[serde(default)]
    player_id: Id,
    #[serde(default)]
    player: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct AchievementData {
    identifier: Id,
    percent: f64,
    date: Id,
    shows_banner: bool,
    #[serde(default)]
    player_id: Id,
    #[serde(default)]
    player: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct LeaderboardData {
    category: Id,
    player_ids: Id,
    time_scope: i32,
    player_scope: i32,
    range: (u32, u32),
    #[serde(default)]
    players: Id,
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

fn load_friend_players(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn player_id_of(m: &mut Machine, player: Id) -> Id {
    if player == NIL {
        return NIL;
    }
    let id = objc::msg(m, player, "playerID", &[]);
    if id == NIL {
        NIL
    } else {
        objc::msg(m, id, "copy", &[])
    }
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

fn score_init_with_leaderboard(m: &mut Machine, this: Id, board: Id, player_id: Id, player: Id) {
    let now = crate::foundation::date::now_reference();
    let d = crate::foundation::date::new_date(m, now);
    let board = if board == NIL { NIL } else { objc::msg(m, board, "copy", &[]) };
    let s = score(m, this);
    s.date = d;
    s.category = board;
    s.player_id = player_id;
    s.player = player;
    m.ret_u32(this);
}

fn score_init_with_identifier(m: &mut Machine) {
    let (this, _sel, board): (Id, Sel, Id) = m.args();
    score_init_with_leaderboard(m, this, board, NIL, NIL);
}

fn score_init_for_player_id(m: &mut Machine) {
    let (this, _sel, board, player_id): (Id, Sel, Id, Id) = m.args();
    let player_id = if player_id == NIL { NIL } else { objc::msg(m, player_id, "copy", &[]) };
    score_init_with_leaderboard(m, this, board, player_id, NIL);
}

fn score_init_for_player(m: &mut Machine) {
    let (this, _sel, board, player): (Id, Sel, Id, Id) = m.args();
    let player_id = player_id_of(m, player);
    let player = objc::retain(m, player);
    score_init_with_leaderboard(m, this, board, player_id, player);
}

fn score_player_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = score(m, this).player_id;
    m.ret_u32(r);
}

fn score_player(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = score(m, this).player;
    m.ret_u32(r);
}

fn report_scores(m: &mut Machine) {
    let (_cls, _sel, _scores, handler): (Class, Sel, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[e]);
}

fn report_scores_with_challenges(m: &mut Machine) {
    let (_cls, _sel, _scores, _challenges, handler): (Class, Sel, Id, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[e]);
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
        let all = [d.category, d.date, d.player_id, d.player];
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

fn ach_init_for_player_id(m: &mut Machine) {
    let (this, _sel, ident, player_id): (Id, Sel, Id, Id) = m.args();
    let ident = if ident == NIL { NIL } else { objc::msg(m, ident, "copy", &[]) };
    let player_id = if player_id == NIL { NIL } else { objc::msg(m, player_id, "copy", &[]) };
    let a = ach(m, this);
    a.identifier = ident;
    a.player_id = player_id;
    m.ret_u32(this);
}

fn ach_init_for_player(m: &mut Machine) {
    let (this, _sel, ident, player): (Id, Sel, Id, Id) = m.args();
    let ident = if ident == NIL { NIL } else { objc::msg(m, ident, "copy", &[]) };
    let player_id = player_id_of(m, player);
    let player = objc::retain(m, player);
    let a = ach(m, this);
    a.identifier = ident;
    a.player_id = player_id;
    a.player = player;
    m.ret_u32(this);
}

fn ach_player_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).player_id;
    m.ret_u32(r);
}

fn ach_player(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ach(m, this).player;
    m.ret_u32(r);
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

fn ach_report_many(m: &mut Machine) {
    let (_cls, _sel, _achievements, handler): (Class, Sel, Id, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[e]);
}

fn ach_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<AchievementData>(this) {
        let all = [d.identifier, d.date, d.player_id, d.player];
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

fn board_init_with_player_objects(m: &mut Machine) {
    let (this, _sel, players): (Id, Sel, Id) = m.args();
    let list = if players == NIL { Vec::new() } else { crate::foundation::array::items_of(m, players) };
    let mut ids = Vec::new();
    for p in list {
        let id = objc::msg(m, p, "playerID", &[]);
        if id != NIL {
            ids.push(id);
        }
    }
    let ids = if players == NIL { NIL } else { crate::foundation::array::new_array(m, &ids) };
    let players = if players == NIL { NIL } else { objc::msg(m, players, "copy", &[]) };
    let b = board(m, this);
    b.player_ids = ids;
    b.players = players;
    m.ret_u32(this);
}

fn board_player_ids(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = board(m, this).player_ids;
    m.ret_u32(r);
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

fn board_load_leaderboards(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

fn board_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<LeaderboardData>(this) {
        let all = [d.category, d.player_ids, d.players];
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
    #[serde(default)]
    recipients: Id,
    #[serde(default)]
    invite_message: Id,
    #[serde(default)]
    invitee_handler: GuestPtr,
    #[serde(default)]
    recipient_handler: GuestPtr,
}

fn match_request(m: &mut Machine, this: Id) -> &mut MatchRequestData {
    if m.objc.host::<MatchRequestData>(this).is_none() {
        m.objc.set_host(this, MatchRequestData { min_players: 2, max_players: 4, player_group: 0, player_attributes: 0, players_to_invite: NIL, recipients: NIL, invite_message: NIL, invitee_handler: 0, recipient_handler: 0 });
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

macro_rules! request_copied {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = match_request(m, this).$field;
            m.ret_u32(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut match_request(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

request_copied!(request_recipients, request_set_recipients, recipients);
request_copied!(request_invite_message, request_set_invite_message, invite_message);

macro_rules! request_block {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = match_request(m, this).$field;
            m.ret_u32(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
            let handler = crate::libc::blocks::copy_block(m, handler);
            let old = std::mem::replace(&mut match_request(m, this).$field, handler);
            crate::libc::blocks::release_block(m, old);
        }
    };
}

request_block!(request_invitee_handler, request_set_invitee_handler, invitee_handler);
request_block!(request_recipient_handler, request_set_recipient_handler, recipient_handler);

fn request_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<MatchRequestData>(this) {
        let (ids, blocks) = ([d.players_to_invite, d.recipients, d.invite_message], [d.invitee_handler, d.recipient_handler]);
        crate::foundation::util::release_all(m, &ids);
        for b in blocks {
            crate::libc::blocks::release_block(m, b);
        }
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

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct MatchmakerVcData {
    delegate: Id,
    hosted: bool,
    connected: Vec<Id>,
    adding_to: Id,
}

fn mm_vc(m: &mut Machine, this: Id) -> &mut MatchmakerVcData {
    crate::uikit::ext::<MatchmakerVcData>(m, this)
}

fn mm_vc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = mm_vc(m, this).delegate;
    m.ret_u32(r);
}

fn mm_vc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    mm_vc(m, this).delegate = d;
}

fn mm_vc_hosted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = mm_vc(m, this).hosted;
    m.ret_bool(r);
}

fn mm_vc_set_hosted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    mm_vc(m, this).hosted = v;
}

fn set_hosted_player(m: &mut Machine, this: Id, player: Id, connected: bool) {
    if player == NIL {
        return;
    }
    let list = mm_vc(m, this).connected.clone();
    let mut found = None;
    for (i, p) in list.iter().enumerate() {
        if objc::msg(m, *p, "isEqual:", &[player]) & 0xff != 0 {
            found = Some(i);
        }
    }
    match (found, connected) {
        (None, true) => {
            let p = objc::msg(m, player, "copy", &[]);
            mm_vc(m, this).connected.push(p);
        }
        (Some(i), false) => {
            let p = mm_vc(m, this).connected.remove(i);
            objc::release(m, p);
        }
        _ => {}
    }
}

fn mm_vc_set_hosted_player(m: &mut Machine) {
    let (this, _sel, player, connected): (Id, Sel, Id, bool) = m.args();
    set_hosted_player(m, this, player, connected);
}

fn mm_vc_set_hosted_player_ready(m: &mut Machine) {
    let (this, _sel, player): (Id, Sel, Id) = m.args();
    set_hosted_player(m, this, player, true);
}

fn mm_vc_add_players(m: &mut Machine) {
    let (this, _sel, mtch): (Id, Sel, Id) = m.args();
    let mtch = objc::retain(m, mtch);
    let old = std::mem::replace(&mut mm_vc(m, this).adding_to, mtch);
    objc::release(m, old);
}

fn mm_vc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<MatchmakerVcData>(m, this) {
        crate::foundation::util::release_all(m, &d.connected);
        objc::release(m, d.adding_to);
    }
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "UINavigationController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MatchData {
    delegate: Id,
}

fn match_data(m: &mut Machine, this: Id) -> &mut MatchData {
    if m.objc.host::<MatchData>(this).is_none() {
        m.objc.set_host(this, MatchData::default());
    }
    m.objc.host_mut::<MatchData>(this).expect("match")
}

fn empty_array(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn zero_count(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(0);
}

fn match_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match_data(m, this).delegate;
    m.ret_u32(r);
}

fn match_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    match_data(m, this).delegate = d;
}

fn send_failed(m: &mut Machine, error: GuestPtr) {
    if error != 0 {
        let e = gk_error(m, NOT_AUTHENTICATED);
        let e = objc::autorelease(m, e);
        m.mem_mut().write_u32(error, e);
    }
    m.ret_bool(false);
}

fn match_send_to_players(m: &mut Machine) {
    let (_this, _sel, _data, _players, _mode, error): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    send_failed(m, error);
}

fn match_send_to_all(m: &mut Machine) {
    let (_this, _sel, _data, _mode, error): (Id, Sel, Id, u32, GuestPtr) = m.args();
    send_failed(m, error);
}

fn match_disconnect(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    match_data(m, this).delegate = NIL;
}

fn match_voice_chat(m: &mut Machine) {
    let (_this, _sel, _name): (Id, Sel, Id) = m.args();
    m.ret_u32(NIL);
}

fn match_choose_host(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    call_block_later(m, handler, &[NIL]);
}

fn match_rematch(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    call_block_later(m, handler, &[NIL, e]);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct VoiceChatData {
    name: Id,
    active: bool,
    volume: f32,
    muted: Vec<Id>,
    handler: GuestPtr,
}

fn voice(m: &mut Machine, this: Id) -> &mut VoiceChatData {
    if m.objc.host::<VoiceChatData>(this).is_none() {
        m.objc.set_host(this, VoiceChatData { name: NIL, active: false, volume: 1.0, muted: Vec::new(), handler: 0 });
    }
    m.objc.host_mut::<VoiceChatData>(this).expect("voice chat")
}

fn voip_allowed(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

fn voice_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = voice(m, this).name;
    m.ret_u32(r);
}

fn voice_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = voice(m, this).active;
    m.ret_bool(r);
}

fn voice_set_active(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    voice(m, this).active = v;
}

fn voice_volume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = voice(m, this).volume;
    m.ret_f32(r);
}

fn voice_set_volume(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    voice(m, this).volume = v.clamp(0.0, 1.0);
}

fn voice_start(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    voice(m, this);
}

fn voice_stop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    voice(m, this).active = false;
}

fn voice_set_mute(m: &mut Machine) {
    let (this, _sel, muted, player): (Id, Sel, bool, Id) = m.args();
    if player == NIL {
        return;
    }
    let list = voice(m, this).muted.clone();
    let mut found = None;
    for (i, p) in list.iter().enumerate() {
        if objc::msg(m, *p, "isEqual:", &[player]) & 0xff != 0 {
            found = Some(i);
        }
    }
    match (found, muted) {
        (None, true) => {
            let p = objc::msg(m, player, "copy", &[]);
            voice(m, this).muted.push(p);
        }
        (Some(i), false) => {
            let p = voice(m, this).muted.remove(i);
            objc::release(m, p);
        }
        _ => {}
    }
}

fn voice_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = voice(m, this).handler;
    m.ret_u32(r);
}

fn voice_set_handler(m: &mut Machine) {
    let (this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let h = if handler == 0 { 0 } else { crate::libc::blocks::copy_block(m, handler) };
    let old = std::mem::replace(&mut voice(m, this).handler, h);
    if old != 0 {
        crate::libc::blocks::release_block(m, old);
    }
}

fn voice_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((name, muted, handler)) = m.objc.host::<VoiceChatData>(this).map(|d| (d.name, d.muted.clone(), d.handler)) {
        objc::release(m, name);
        crate::foundation::util::release_all(m, &muted);
        if handler != 0 {
            crate::libc::blocks::release_block(m, handler);
        }
    }
    free_object(m, this);
}

fn identity_signature(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let e = gk_error(m, NOT_AUTHENTICATED);
    crate::foundation::runloop::call_block_later_raw(m, handler, &[NIL, NIL, NIL, 0, 0, e], &[e]);
}

fn challenge_compose(m: &mut Machine) {
    let (_this, _sel, _a, _b, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let r = super::gamekit_ui::challenge_compose_controller(m, handler);
    m.ret_u32(r);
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
            ("recipients", request_recipients),
            ("setRecipients:", request_set_recipients),
            ("inviteMessage", request_invite_message),
            ("setInviteMessage:", request_set_invite_message),
            ("inviteeResponseHandler", request_invitee_handler),
            ("setInviteeResponseHandler:", request_set_invitee_handler),
            ("recipientResponseHandler", request_recipient_handler),
            ("setRecipientResponseHandler:", request_set_recipient_handler),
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
        instance_methods: &[
            ("initWithMatchRequest:", matchmaker_vc_init),
            ("initWithInvite:", matchmaker_vc_init),
            ("matchmakerDelegate", mm_vc_delegate),
            ("setMatchmakerDelegate:", mm_vc_set_delegate),
            ("isHosted", mm_vc_hosted),
            ("setHosted:", mm_vc_set_hosted),
            ("setHostedPlayer:connected:", mm_vc_set_hosted_player),
            ("setHostedPlayer:didConnect:", mm_vc_set_hosted_player),
            ("setHostedPlayerReady:", mm_vc_set_hosted_player_ready),
            ("addPlayersToMatch:", mm_vc_add_players),
            ("dealloc", mm_vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKMatch",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("playerIDs", empty_array),
            ("players", empty_array),
            ("expectedPlayerCount", zero_count),
            ("delegate", match_delegate),
            ("setDelegate:", match_set_delegate),
            ("sendData:toPlayers:withDataMode:error:", match_send_to_players),
            ("sendData:toPlayers:dataMode:error:", match_send_to_players),
            ("sendDataToAllPlayers:withDataMode:error:", match_send_to_all),
            ("disconnect", match_disconnect),
            ("voiceChatWithName:", match_voice_chat),
            ("chooseBestHostPlayerWithCompletionHandler:", match_choose_host),
            ("chooseBestHostingPlayerWithCompletionHandler:", match_choose_host),
            ("rematchWithCompletionHandler:", match_rematch),
        ],
    },
    ClassTemplate {
        name: "GKInvite",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("inviter", nil_getter), ("sender", nil_getter), ("isHosted", bool_no), ("playerGroup", zero_count), ("playerAttributes", zero_count)],
    },
    ClassTemplate {
        name: "GKVoiceChat",
        superclass: Some("NSObject"),
        class_methods: &[("isVoIPAllowed", voip_allowed)],
        instance_methods: &[
            ("name", voice_name),
            ("isActive", voice_active),
            ("setActive:", voice_set_active),
            ("volume", voice_volume),
            ("setVolume:", voice_set_volume),
            ("playerIDs", empty_array),
            ("players", empty_array),
            ("start", voice_start),
            ("stop", voice_stop),
            ("setMute:forPlayer:", voice_set_mute),
            ("setPlayer:muted:", voice_set_mute),
            ("playerStateUpdateHandler", voice_handler),
            ("setPlayerStateUpdateHandler:", voice_set_handler),
            ("playerVoiceChatStateDidChangeHandler", voice_handler),
            ("setPlayerVoiceChatStateDidChangeHandler:", voice_set_handler),
            ("dealloc", voice_dealloc),
        ],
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
            ("generateIdentityVerificationSignatureWithCompletionHandler:", identity_signature),
            ("loadFriendsWithCompletionHandler:", load_friends),
            ("loadFriendPlayersWithCompletionHandler:", load_friend_players),
        ],
    },
    ClassTemplate {
        name: "GKScore",
        superclass: Some("NSObject"),
        class_methods: &[("reportScores:withCompletionHandler:", report_scores), ("reportScores:withEligibleChallenges:withCompletionHandler:", report_scores_with_challenges)],
        instance_methods: &[
            ("init", score_init),
            ("initWithCategory:", score_init_with_category),
            ("initWithLeaderboardIdentifier:", score_init_with_identifier),
            ("initWithLeaderboardIdentifier:forPlayer:", score_init_for_player_id),
            ("initWithLeaderboardIdentifier:player:", score_init_for_player),
            ("category", score_category),
            ("setCategory:", score_set_category),
            ("leaderboardIdentifier", score_category),
            ("setLeaderboardIdentifier:", score_set_category),
            ("player", score_player),
            ("value", score_value),
            ("setValue:", score_set_value),
            ("context", score_context),
            ("setContext:", score_set_context),
            ("date", score_date),
            ("formattedValue", score_formatted),
            ("playerID", score_player_id),
            ("rank", score_rank),
            ("reportScoreWithCompletionHandler:", report_with_handler),
            ("issueChallengeToPlayers:message:", issue_challenge),
            ("challengeComposeControllerWithPlayers:message:completionHandler:", challenge_compose),
            ("challengeComposeControllerWithMessage:players:completionHandler:", challenge_compose),
            ("dealloc", score_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKAchievement",
        superclass: Some("NSObject"),
        class_methods: &[
            ("loadAchievementsWithCompletionHandler:", ach_load),
            ("resetAchievementsWithCompletionHandler:", ach_reset),
            ("reportAchievements:withCompletionHandler:", ach_report_many),
        ],
        instance_methods: &[
            ("init", ach_init),
            ("initWithIdentifier:", ach_init_with_identifier),
            ("initWithIdentifier:forPlayer:", ach_init_for_player_id),
            ("initWithIdentifier:player:", ach_init_for_player),
            ("playerID", ach_player_id),
            ("player", ach_player),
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
            ("challengeComposeControllerWithPlayers:message:completionHandler:", challenge_compose),
            ("challengeComposeControllerWithMessage:players:completionHandler:", challenge_compose),
            ("selectChallengeablePlayerIDs:withCompletionHandler:", select_challengeable),
            ("dealloc", ach_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKLeaderboard",
        superclass: Some("NSObject"),
        class_methods: &[("loadCategoriesWithCompletionHandler:", board_load_categories), ("loadLeaderboardsWithCompletionHandler:", board_load_leaderboards)],
        instance_methods: &[
            ("init", board_init),
            ("initWithPlayerIDs:", board_init_with_players),
            ("initWithPlayers:", board_init_with_player_objects),
            ("playerIDs", board_player_ids),
            ("category", board_category),
            ("setCategory:", board_set_category),
            ("identifier", board_category),
            ("setIdentifier:", board_set_category),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn match_request_keeps_invitation_settings() {
        let mut b = Bench::new();
        let req = b.class_msg("GKMatchRequest", "alloc", &[]);
        let req = b.msg(req, "init", &[]);
        assert_eq!(b.msg(req, "inviteMessage", &[]), NIL);
        let text = b.string("Join my squad");
        b.msg(req, "setInviteMessage:", &[text]);
        let got = b.msg(req, "inviteMessage", &[]);
        assert_eq!(b.string_of(got).as_deref(), Some("Join my squad"));
        assert_eq!(b.msg(req, "recipients", &[]), NIL);
        let list = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(req, "setRecipients:", &[list]);
        let got = b.msg(req, "recipients", &[]);
        assert_eq!(b.msg(got, "count", &[]), 0);
        assert_eq!(b.msg(req, "inviteeResponseHandler", &[]), 0);
        assert_eq!(b.msg(req, "recipientResponseHandler", &[]), 0);
    }

    #[test]
    fn unconnected_match_cannot_send_data() {
        let mut b = Bench::new();
        let mtch = b.class_msg("GKMatch", "alloc", &[]);
        let mtch = b.msg(mtch, "init", &[]);
        assert_eq!(b.msg(mtch, "expectedPlayerCount", &[]), 0);
        let ids = b.msg(mtch, "playerIDs", &[]);
        assert_eq!(b.msg(ids, "count", &[]), 0);
        let data = b.data(&[1, 2, 3]);
        let err = b.alloc(4);
        assert_eq!(b.msg(mtch, "sendDataToAllPlayers:withDataMode:error:", &[data, 0, err]) & 0xff, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]) as i32, NOT_AUTHENTICATED);
        assert_eq!(b.msg(mtch, "voiceChatWithName:", &[0]), 0);
    }

    #[test]
    fn scores_and_achievements_for_players() {
        let mut b = Bench::new();
        let board = b.string("com.game.best");
        let pid = b.string("G:42");
        let s = b.class_msg("GKScore", "alloc", &[]);
        let s = b.msg(s, "initWithLeaderboardIdentifier:forPlayer:", &[board, pid]);
        let ident = b.msg(s, "leaderboardIdentifier", &[]);
        assert_eq!(b.string_of(ident).as_deref(), Some("com.game.best"));
        let cat = b.msg(s, "category", &[]);
        assert_eq!(b.string_of(cat).as_deref(), Some("com.game.best"));
        let got = b.msg(s, "playerID", &[]);
        assert_eq!(b.string_of(got).as_deref(), Some("G:42"));
        assert_ne!(b.msg(s, "date", &[]), 0);
        let a = b.class_msg("GKAchievement", "alloc", &[]);
        let a = b.msg(a, "initWithIdentifier:forPlayer:", &[board, pid]);
        let got = b.msg(a, "playerID", &[]);
        assert_eq!(b.string_of(got).as_deref(), Some("G:42"));
        let players = b.class_msg("NSArray", "array", &[]);
        let l = b.class_msg("GKLeaderboard", "alloc", &[]);
        let l = b.msg(l, "initWithPlayers:", &[players]);
        let ids = b.msg(l, "playerIDs", &[]);
        assert_eq!(b.msg(ids, "count", &[]), 0);
    }

    #[test]
    fn voice_chat_keeps_mutes_and_volume() {
        let mut b = Bench::new();
        let chat = b.class_msg("GKVoiceChat", "alloc", &[]);
        let chat = b.msg(chat, "init", &[]);
        b.msg(chat, "setVolume:", &[2.0f32.to_bits()]);
        assert_eq!(f32::from_bits(b.msg(chat, "volume", &[])), 1.0);
        let p = b.string("G:1");
        let same = b.string("G:1");
        b.msg(chat, "setMute:forPlayer:", &[1, p]);
        b.msg(chat, "setMute:forPlayer:", &[1, same]);
        assert_eq!(b.m.objc.host::<VoiceChatData>(chat).map(|d| d.muted.len()), Some(1));
        b.msg(chat, "setMute:forPlayer:", &[0, same]);
        assert_eq!(b.m.objc.host::<VoiceChatData>(chat).map(|d| d.muted.len()), Some(0));
    }

    #[test]
    fn matchmaker_view_controller_tracks_hosted_players() {
        let mut b = Bench::new();
        let vc = b.class_msg("GKMatchmakerViewController", "alloc", &[]);
        b.msg(vc, "setHosted:", &[1]);
        assert_eq!(b.msg(vc, "isHosted", &[]) & 0xff, 1);
        let p = b.string("G:2");
        b.msg(vc, "setHostedPlayerReady:", &[p]);
        b.msg(vc, "setHostedPlayer:connected:", &[p, 1]);
        assert_eq!(crate::uikit::ext_get::<MatchmakerVcData>(&b.m, vc).map(|d| d.connected.len()), Some(1));
        b.msg(vc, "setHostedPlayer:connected:", &[p, 0]);
        assert_eq!(crate::uikit::ext_get::<MatchmakerVcData>(&b.m, vc).map(|d| d.connected.len()), Some(0));
    }
}

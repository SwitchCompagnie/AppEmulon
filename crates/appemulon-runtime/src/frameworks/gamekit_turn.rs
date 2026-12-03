use crate::foundation::runloop::call_block_later;
use crate::objc::{self, alloc_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::frameworks::DataFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

const MATCH_DATA_MAXIMUM_SIZE: u32 = 65536;
const TURN_TIMEOUT_NONE: f64 = 31_449_600.0;

fn turn_timeout_none(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_f64(p, TURN_TIMEOUT_NONE);
    p
}

pub const DATA: &[(&str, DataFn)] = &[("_GKTurnTimeoutNone", turn_timeout_none)];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MatchData {
    message: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ParticipantData {
    outcome: i32,
}

fn not_authenticated(m: &mut Machine) -> Id {
    super::gamekit::not_authenticated_error(m)
}

fn fail_two(m: &mut Machine, handler: GuestPtr) {
    let e = not_authenticated(m);
    call_block_later(m, handler, &[NIL, e]);
}

fn fail_one(m: &mut Machine, handler: GuestPtr) {
    let e = not_authenticated(m);
    call_block_later(m, handler, &[e]);
}

fn load_matches(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    fail_two(m, handler);
}

fn find_match(m: &mut Machine) {
    let (_cls, _sel, _request, handler): (Class, Sel, Id, GuestPtr) = m.args();
    fail_two(m, handler);
}

fn nil_getter(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn zero_getter(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn empty_participants(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn match_message(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<MatchData>(this).map(|d| d.message).unwrap_or(NIL);
    m.ret_u32(r);
}

fn match_set_message(m: &mut Machine) {
    let (this, _sel, message): (Id, Sel, Id) = m.args();
    let message = if message == NIL { NIL } else { objc::msg(m, message, "copy", &[]) };
    if m.objc.host::<MatchData>(this).is_none() {
        m.objc.set_host(this, MatchData::default());
    }
    let old = std::mem::replace(&mut m.objc.host_mut::<MatchData>(this).expect("turn-based match").message, message);
    objc::release(m, old);
}

fn match_data_maximum_size(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(MATCH_DATA_MAXIMUM_SIZE);
}

fn match_load_data(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    fail_two(m, handler);
}

fn match_handler_only(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    fail_one(m, handler);
}

fn match_rematch(m: &mut Machine) {
    let (_this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    fail_two(m, handler);
}

fn match_one_arg(m: &mut Machine) {
    let (_this, _sel, _a, handler): (Id, Sel, u32, GuestPtr) = m.args();
    fail_one(m, handler);
}

fn match_two_args(m: &mut Machine) {
    let (_this, _sel, _a, _b, handler): (Id, Sel, u32, Id, GuestPtr) = m.args();
    fail_one(m, handler);
}

fn match_three_args(m: &mut Machine) {
    let (_this, _sel, _a, _b, _c, handler): (Id, Sel, u32, Id, Id, GuestPtr) = m.args();
    fail_one(m, handler);
}

fn match_next_with_timeout(m: &mut Machine) {
    let (_this, _sel, _next, _timeout, _data, handler): (Id, Sel, Id, f64, Id, GuestPtr) = m.args();
    fail_one(m, handler);
}

fn match_quit_with_timeout(m: &mut Machine) {
    let (_this, _sel, _outcome, _next, _timeout, _data, handler): (Id, Sel, i32, Id, f64, Id, GuestPtr) = m.args();
    fail_one(m, handler);
}

fn match_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(message) = m.objc.host::<MatchData>(this).map(|d| d.message) {
        objc::release(m, message);
    }
    objc::free_object(m, this);
}

fn participant_outcome(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ParticipantData>(this).map(|d| d.outcome).unwrap_or(0);
    m.ret_i32(r);
}

fn participant_set_outcome(m: &mut Machine) {
    let (this, _sel, outcome): (Id, Sel, i32) = m.args();
    if m.objc.host::<ParticipantData>(this).is_none() {
        m.objc.set_host(this, ParticipantData::default());
    }
    m.objc.host_mut::<ParticipantData>(this).expect("turn-based participant").outcome = outcome;
}

fn shared_handler(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.gamekit.turn_handler == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.gamekit.turn_handler = o;
    }
    let r = m.fw.gamekit.turn_handler;
    m.ret_u32(r);
}

fn handler_delegate(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = m.fw.gamekit.turn_delegate;
    m.ret_u32(r);
}

fn handler_set_delegate(m: &mut Machine) {
    let (_this, _sel, delegate): (Id, Sel, Id) = m.args();
    m.fw.gamekit.turn_delegate = delegate;
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GKTurnBasedMatch",
        superclass: Some("NSObject"),
        class_methods: &[
            ("loadMatchesWithCompletionHandler:", load_matches),
            ("findMatchForRequest:withCompletionHandler:", find_match),
            ("loadMatchWithID:withCompletionHandler:", find_match),
        ],
        instance_methods: &[
            ("matchID", nil_getter),
            ("creationDate", nil_getter),
            ("participants", empty_participants),
            ("status", zero_getter),
            ("currentParticipant", nil_getter),
            ("matchData", nil_getter),
            ("message", match_message),
            ("setMessage:", match_set_message),
            ("matchDataMaximumSize", match_data_maximum_size),
            ("loadMatchDataWithCompletionHandler:", match_load_data),
            ("removeWithCompletionHandler:", match_handler_only),
            ("acceptInviteWithCompletionHandler:", match_rematch),
            ("declineInviteWithCompletionHandler:", match_handler_only),
            ("rematchWithCompletionHandler:", match_rematch),
            ("participantQuitOutOfTurnWithOutcome:withCompletionHandler:", match_one_arg),
            ("endMatchInTurnWithMatchData:completionHandler:", match_one_arg),
            ("saveCurrentTurnWithMatchData:completionHandler:", match_one_arg),
            ("endTurnWithNextParticipant:matchData:completionHandler:", match_two_args),
            ("endMatchInTurnWithMatchData:scores:achievements:completionHandler:", match_three_args),
            ("participantQuitInTurnWithOutcome:nextParticipant:matchData:completionHandler:", match_three_args),
            ("endTurnWithNextParticipants:turnTimeout:matchData:completionHandler:", match_next_with_timeout),
            ("participantQuitInTurnWithOutcome:nextParticipants:turnTimeout:matchData:completionHandler:", match_quit_with_timeout),
            ("dealloc", match_dealloc),
        ],
    },
    ClassTemplate {
        name: "GKTurnBasedParticipant",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("playerID", nil_getter),
            ("player", nil_getter),
            ("lastTurnDate", nil_getter),
            ("timeoutDate", nil_getter),
            ("status", zero_getter),
            ("matchOutcome", participant_outcome),
            ("setMatchOutcome:", participant_set_outcome),
        ],
    },
    ClassTemplate {
        name: "GKTurnBasedEventHandler",
        superclass: Some("NSObject"),
        class_methods: &[("sharedTurnBasedEventHandler", shared_handler)],
        instance_methods: &[("delegate", handler_delegate), ("setDelegate:", handler_set_delegate)],
    },
];

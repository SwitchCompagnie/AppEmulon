use crate::foundation::date::{new_date, now_reference};
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

const UTF8: u32 = 4;

pub struct LogSource {
    pub url: Id,
    pub bytes: u64,
    pub duration: f64,
    pub error: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Session {
    id: Id,
    started: Option<f64>,
    offset: f64,
    watched: f64,
    running_since: Option<f64>,
}

pub fn playback_changed(m: &mut Machine, item: Id, playing: bool, position: f64) {
    let now = m.now_seconds();
    if crate::uikit::ext_get::<Session>(m, item).is_none_or(|s| s.id == NIL) {
        let uuid = objc::msg_class(m, "NSUUID", "UUID", &[]);
        let text = msg(m, uuid, "UUIDString", &[]);
        let id = msg(m, text, "copy", &[]);
        crate::uikit::ext::<Session>(m, item).id = id;
    }
    let s = crate::uikit::ext::<Session>(m, item);
    if let Some(since) = s.running_since.take() {
        s.watched += (now - since).max(0.0);
    }
    if playing {
        if s.started.is_none() {
            s.started = Some(now_reference());
            s.offset = position;
        }
        s.running_since = Some(now);
    }
}

pub fn forget(m: &mut Machine, item: Id) {
    if let Some(s) = crate::uikit::ext_take::<Session>(m, item) {
        objc::release(m, s.id);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AccessEvent {
    uri: Id,
    session: Id,
    start_date: f64,
    start_offset: f64,
    watched: f64,
    bytes: i64,
    bitrate: f64,
    media_duration: f64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ErrorEvent {
    date: f64,
    uri: Id,
    session: Id,
    code: i32,
    domain: Id,
    comment: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Log {
    events: Vec<Id>,
}

fn uri_of(m: &mut Machine, url: Id) -> Id {
    if url == NIL {
        return NIL;
    }
    let s = msg(m, url, "absoluteString", &[]);
    if s == NIL { NIL } else { msg(m, s, "copy", &[]) }
}

fn retained(m: &mut Machine, o: Id) -> Id {
    if o == NIL { NIL } else { objc::retain(m, o) }
}

fn new_log(m: &mut Machine, class: &str, events: Vec<Id>) -> Id {
    let o = alloc_object(m, objc::class_named(m, class));
    m.objc.set_host(o, Log { events });
    autorelease(m, o)
}

pub fn access_log(m: &mut Machine, src: LogSource, item: Id) -> Id {
    let now = m.now_seconds();
    let Some((session, started, offset, watched)) = crate::uikit::ext_get::<Session>(m, item).and_then(|s| s.started.map(|d| (s.id, d, s.offset, s.watched + s.running_since.map(|r| (now - r).max(0.0)).unwrap_or(0.0)))) else {
        return NIL;
    };
    let bitrate = if src.duration > 0.0 { src.bytes as f64 * 8.0 / src.duration } else { -1.0 };
    let uri = uri_of(m, src.url);
    let session = retained(m, session);
    let event = alloc_object(m, objc::class_named(m, "AVPlayerItemAccessLogEvent"));
    m.objc.set_host(event, AccessEvent { uri, session, start_date: started, start_offset: offset, watched, bytes: src.bytes as i64, bitrate, media_duration: src.duration });
    new_log(m, "AVPlayerItemAccessLog", vec![event])
}

pub fn error_log(m: &mut Machine, src: LogSource, item: Id) -> Id {
    if src.error == NIL {
        return NIL;
    }
    let code = msg(m, src.error, "code", &[]) as i32;
    let domain = msg(m, src.error, "domain", &[]);
    let domain = retained(m, domain);
    let comment = msg(m, src.error, "localizedDescription", &[]);
    let comment = if comment == NIL { NIL } else { msg(m, comment, "copy", &[]) };
    let uri = uri_of(m, src.url);
    let session = crate::uikit::ext_get::<Session>(m, item).map(|s| s.id).unwrap_or(NIL);
    let session = retained(m, session);
    let event = alloc_object(m, objc::class_named(m, "AVPlayerItemErrorLogEvent"));
    m.objc.set_host(event, ErrorEvent { date: now_reference(), uri, session, code, domain, comment });
    new_log(m, "AVPlayerItemErrorLog", vec![event])
}

fn access(m: &Machine, this: Id) -> Option<&AccessEvent> {
    m.objc.host::<AccessEvent>(this)
}

fn failure(m: &Machine, this: Id) -> Option<&ErrorEvent> {
    m.objc.host::<ErrorEvent>(this)
}

fn log_events(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<Log>(this).map(|l| l.events.clone()).unwrap_or_default();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn log_encoding(m: &mut Machine) {
    m.ret_u32(UTF8);
}

fn text_or_dash(m: &mut Machine, s: Id) -> String {
    if s == NIL { "-".into() } else { to_rust(m, s).replace(' ', "+") }
}

fn number_or_dash(v: f64) -> String {
    if v < 0.0 { "-".into() } else { format!("{v}") }
}

fn timestamp(t: f64) -> String {
    crate::foundation::date::describe_unix(t + 978_307_200.0).chars().take(19).collect()
}

fn extended_log(m: &mut Machine, fields: &str, rows: Vec<String>) -> Id {
    let date = timestamp(now_reference());
    let mut text = format!("#Version: 1.0\n#Software: AppleCoreMedia\n#Date: {date}\n#Fields: {fields}\n");
    for r in rows {
        text.push_str(&r);
        text.push('\n');
    }
    crate::foundation::data::new_data_autoreleased(m, text.as_bytes())
}

fn access_extended(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let events = m.objc.host::<Log>(this).map(|l| l.events.clone()).unwrap_or_default();
    let mut rows = Vec::new();
    for e in events {
        let Some((uri, session, start, offset, watched, bytes, bitrate)) = access(m, e).map(|a| (a.uri, a.session, a.start_date, a.start_offset, a.watched, a.bytes, a.bitrate)) else { continue };
        let (uri, session) = (text_or_dash(m, uri), text_or_dash(m, session));
        rows.push(format!("{}\t{uri}\t{session}\t{offset}\t{watched}\t0\t{bytes}\t{}\t{}\t0", timestamp(start), number_or_dash(bitrate), number_or_dash(bitrate)));
    }
    let r = extended_log(m, "date time uri cs-guid s-playback-start-offset c-duration-watched c-stalls bytes sc-indicated-bitrate c-observed-bitrate c-frames-dropped", rows);
    m.ret_u32(r);
}

fn error_extended(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let events = m.objc.host::<Log>(this).map(|l| l.events.clone()).unwrap_or_default();
    let mut rows = Vec::new();
    for e in events {
        let Some((date, uri, session, code, domain, comment)) = failure(m, e).map(|f| (f.date, f.uri, f.session, f.code, f.domain, f.comment)) else { continue };
        let (uri, session, domain, comment) = (text_or_dash(m, uri), text_or_dash(m, session), text_or_dash(m, domain), text_or_dash(m, comment));
        rows.push(format!("{}\t{uri}\t{session}\t{code}\t{domain}\t{comment}", timestamp(date)));
    }
    let r = extended_log(m, "date time uri cs-guid s-e-status-code s-e-domain s-e-comment", rows);
    m.ret_u32(r);
}

fn log_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(l) = m.objc.host::<Log>(this).map(|l| l.events.clone()) {
        crate::foundation::util::release_all(m, &l);
    }
    objc::free_object(m, this);
}

fn ret_date(m: &mut Machine, t: Option<f64>) {
    let r = match t {
        Some(t) => {
            let d = new_date(m, t);
            autorelease(m, d)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn ae_uri(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.uri).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ae_session(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.session).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ae_start_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = access(m, this).map(|a| a.start_date);
    ret_date(m, t);
}

fn ae_start_offset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.start_offset).unwrap_or(-1.0);
    m.ret_f64(r);
}

fn ae_watched(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.watched).unwrap_or(-1.0);
    m.ret_f64(r);
}

fn ae_segments_duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.media_duration).unwrap_or(-1.0);
    m.ret_f64(r);
}

fn ae_bytes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.bytes).unwrap_or(-1);
    m.ret_u64(r as u64);
}

fn ae_bitrate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = access(m, this).map(|a| a.bitrate).unwrap_or(-1.0);
    m.ret_f64(r);
}

fn ae_one(m: &mut Machine) {
    m.ret_i32(1);
}

fn ae_zero(m: &mut Machine) {
    m.ret_i32(0);
}

fn ae_zero_f64(m: &mut Machine) {
    m.ret_f64(0.0);
}

fn ae_unknown_f64(m: &mut Machine) {
    m.ret_f64(-1.0);
}

fn ae_nil(m: &mut Machine) {
    m.ret_u32(NIL);
}

fn ae_playback_type(m: &mut Machine) {
    let r = get_or_constant(m, "File");
    m.ret_u32(r);
}

fn ae_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((uri, session)) = access(m, this).map(|a| (a.uri, a.session)) {
        objc::release(m, uri);
        objc::release(m, session);
    }
    objc::free_object(m, this);
}

fn ee_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = failure(m, this).map(|f| f.date);
    ret_date(m, t);
}

fn ee_uri(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = failure(m, this).map(|f| f.uri).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ee_session(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = failure(m, this).map(|f| f.session).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ee_code(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = failure(m, this).map(|f| f.code).unwrap_or(0);
    m.ret_i32(r);
}

fn ee_domain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = failure(m, this).map(|f| f.domain).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ee_comment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = failure(m, this).map(|f| f.comment).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ee_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(ids) = failure(m, this).map(|f| [f.uri, f.session, f.domain, f.comment]) {
        crate::foundation::util::release_all(m, &ids);
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVPlayerItemAccessLog",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("events", log_events),
            ("extendedLogData", access_extended),
            ("extendedLogDataStringEncoding", log_encoding),
            ("dealloc", log_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVPlayerItemErrorLog",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("events", log_events),
            ("extendedLogData", error_extended),
            ("extendedLogDataStringEncoding", log_encoding),
            ("dealloc", log_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVPlayerItemAccessLogEvent",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("URI", ae_uri),
            ("playbackSessionID", ae_session),
            ("playbackStartDate", ae_start_date),
            ("playbackStartOffset", ae_start_offset),
            ("durationWatched", ae_watched),
            ("segmentsDownloadedDuration", ae_segments_duration),
            ("numberOfBytesTransferred", ae_bytes),
            ("observedBitrate", ae_bitrate),
            ("observedMaxBitrate", ae_bitrate),
            ("observedMinBitrate", ae_bitrate),
            ("indicatedBitrate", ae_bitrate),
            ("indicatedAverageBitrate", ae_bitrate),
            ("observedBitrateStandardDeviation", ae_zero_f64),
            ("numberOfSegmentsDownloaded", ae_one),
            ("numberOfMediaRequests", ae_one),
            ("numberOfServerAddressChanges", ae_zero),
            ("numberOfStalls", ae_zero),
            ("numberOfDroppedVideoFrames", ae_zero),
            ("downloadOverdue", ae_zero),
            ("mediaRequestsWWAN", ae_zero),
            ("transferDuration", ae_zero_f64),
            ("startupTime", ae_unknown_f64),
            ("switchBitrate", ae_unknown_f64),
            ("averageVideoBitrate", ae_unknown_f64),
            ("averageAudioBitrate", ae_unknown_f64),
            ("serverAddress", ae_nil),
            ("playbackType", ae_playback_type),
            ("dealloc", ae_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVPlayerItemErrorLogEvent",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("date", ee_date),
            ("URI", ee_uri),
            ("playbackSessionID", ee_session),
            ("errorStatusCode", ee_code),
            ("errorDomain", ee_domain),
            ("errorComment", ee_comment),
            ("serverAddress", ae_nil),
            ("dealloc", ee_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn f64_of(b: &mut Bench, o: Id, sel: &str) -> f64 {
        let s = objc::sel(&mut b.m, sel);
        let (lo, hi) = b.call("_objc_msgSend", &[o, s]);
        f64::from_bits(lo as u64 | ((hi as u64) << 32))
    }

    #[test]
    fn access_log_describes_the_played_session() {
        let mut b = Bench::new();
        let item = b.class_msg("NSObject", "new", &[]);
        let text = b.string("file:///clip.mp4");
        let url = b.class_msg("NSURL", "URLWithString:", &[text]);
        let src = |url| LogSource { url, bytes: 1_000_000, duration: 10.0, error: NIL };
        assert_eq!(access_log(&mut b.m, src(url), item), NIL);
        playback_changed(&mut b.m, item, true, 2.5);
        playback_changed(&mut b.m, item, false, 4.0);
        let log = access_log(&mut b.m, src(url), item);
        let events = b.msg(log, "events", &[]);
        assert_eq!(b.msg(events, "count", &[]), 1);
        let e = b.msg(events, "objectAtIndex:", &[0]);
        let uri = b.msg(e, "URI", &[]);
        assert_eq!(b.string_of(uri).as_deref(), Some("file:///clip.mp4"));
        let sel = objc::sel(&mut b.m, "numberOfBytesTransferred");
        let (lo, hi) = b.call("_objc_msgSend", &[e, sel]);
        assert_eq!(lo as u64 | ((hi as u64) << 32), 1_000_000);
        assert_eq!(f64_of(&mut b, e, "observedBitrate"), 800_000.0);
        assert_eq!(f64_of(&mut b, e, "playbackStartOffset"), 2.5);
        assert!(f64_of(&mut b, e, "durationWatched") >= 0.0);
        assert_eq!(b.msg(e, "numberOfDroppedVideoFrames", &[]), 0);
        assert_ne!(b.msg(e, "playbackStartDate", &[]), NIL);
        let session = b.msg(e, "playbackSessionID", &[]);
        assert_eq!(b.string_of(session).map(|s| s.len()), Some(36));
        let data = b.msg(log, "extendedLogData", &[]);
        let text = String::from_utf8(b.data_bytes(data).expect("log data")).expect("utf8");
        assert!(text.starts_with("#Version: 1.0\n"));
        assert!(text.contains("\tfile:///clip.mp4\t"));
        assert_eq!(b.msg(log, "extendedLogDataStringEncoding", &[]), 4);
        forget(&mut b.m, item);
    }

    #[test]
    fn error_log_reports_the_item_error() {
        let mut b = Bench::new();
        let item = b.class_msg("NSObject", "new", &[]);
        assert_eq!(error_log(&mut b.m, LogSource { url: NIL, bytes: 0, duration: 0.0, error: NIL }, item), NIL);
        let domain = b.string("NSURLErrorDomain");
        let error = b.class_msg("NSError", "errorWithDomain:code:userInfo:", &[domain, (-1009i32) as u32, 0]);
        let log = error_log(&mut b.m, LogSource { url: NIL, bytes: 0, duration: 0.0, error }, item);
        let events = b.msg(log, "events", &[]);
        let e = b.msg(events, "objectAtIndex:", &[0]);
        assert_eq!(b.msg(e, "errorStatusCode", &[]) as i32, -1009);
        let d = b.msg(e, "errorDomain", &[]);
        assert_eq!(b.string_of(d).as_deref(), Some("NSURLErrorDomain"));
        assert_ne!(b.msg(e, "date", &[]), NIL);
        assert_eq!(b.msg(e, "URI", &[]), NIL);
    }
}

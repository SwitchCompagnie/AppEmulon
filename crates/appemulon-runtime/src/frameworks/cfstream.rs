use crate::objc::free_object;
use super::cfsocket::pair_target;
use super::cfsocket::socket_pair;
use super::cfsocket::stream;
use super::cfsocket::stream_close;
use super::cfsocket::stream_copy_property;
use super::cfsocket::stream_open;
use super::cfsocket::stream_schedule;
use super::cfsocket::stream_set_property;
use super::cfsocket::stream_status;
use super::cfsocket::stream_unschedule;
use crate::foundation::string::to_rust;
use crate::frameworks::cfsocket::ReadStream;
use crate::net::http::{self, Event, Failure, Head, Job};
use crate::net::link::{Link, TlsCfg, DOMAIN_NETDB, DOMAIN_POSIX, DOMAIN_SSL};
use crate::net::sock::HostSock;
use crate::net::Wait;
use crate::objc::{self, msg, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::VecDeque;

const EV_OPEN: u32 = 1;
const EV_BYTES: u32 = 2;
const EV_SPACE: u32 = 4;
const EV_ERROR: u32 = 8;
const EV_END: u32 = 16;
const ST_NOT_OPEN: u32 = 0;
const ST_OPENING: u32 = 1;
const ST_OPEN: u32 = 2;
const ST_AT_END: u32 = 5;
const ST_CLOSED: u32 = 6;
const ST_ERROR: u32 = 7;
const DOMAIN_HTTP: i32 = 4;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct HttpState {
    body_stream: Id,
    job: Option<Job>,
    head: Option<Head>,
    response: Id,
    buf: VecDeque<u8>,
    done: bool,
    failure: Option<Failure>,
    body_len: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Source {
    Socket { link: Link, fd: Option<(i32, HostSock)>, native: Option<(i32, HostSock)> },
    Http(Box<HttpState>),
    Bound(BoundState),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BoundState {
    peer: Id,
    buf: VecDeque<u8>,
    cap: usize,
    writer_closed: bool,
}

fn bound_stream(peer: Id, cap: usize, write: bool) -> NetStream {
    let state = BoundState { peer, buf: VecDeque::new(), cap, writer_closed: false };
    NetStream { source: Source::Bound(state), write, fired: 0, armed: false, perform_pending: false, err: None, acquired: false }
}

fn bound_of(m: &Machine, s: Id) -> Option<(&BoundState, bool)> {
    let n = m.objc.host::<ReadStream>(s)?.net.as_ref()?;
    match &n.source {
        Source::Bound(b) => Some((b, n.write)),
        _ => None,
    }
}

fn bound_mut(m: &mut Machine, s: Id) -> Option<&mut BoundState> {
    match net(m, s).map(|n| &mut n.source) {
        Some(Source::Bound(b)) => Some(b),
        _ => None,
    }
}

fn bound_free(m: &Machine, writer: Id) -> Option<usize> {
    let (b, _) = bound_of(m, writer)?;
    if b.peer == NIL {
        return None;
    }
    let reader_status = m.objc.host::<ReadStream>(b.peer).map(|r| r.status)?;
    if reader_status == ST_CLOSED || reader_status == ST_ERROR {
        return None;
    }
    let (r, _) = bound_of(m, b.peer)?;
    Some(r.cap.saturating_sub(r.buf.len()))
}

fn bound_readable(m: &Machine, reader: Id) -> bool {
    bound_of(m, reader).is_none_or(|(b, _)| !b.buf.is_empty() || b.writer_closed)
}

fn bound_refresh(m: &mut Machine, s: Id, st: u32) {
    let Some((write, empty, writer_closed)) = bound_of(m, s).map(|(b, w)| (w, b.buf.is_empty(), b.writer_closed)) else { return };
    if write {
        if st == ST_OPEN && bound_free(m, s).is_none() {
            fail(m, s, (DOMAIN_POSIX, 32));
        }
        return;
    }
    if st == ST_OPEN && writer_closed && empty {
        set_status(m, s, ST_AT_END);
    }
}

fn bound_detach(m: &mut Machine, s: Id) {
    let Some((peer, write)) = bound_of(m, s).map(|(b, w)| (b.peer, w)) else { return };
    if let Some(b) = bound_mut(m, s) {
        b.peer = NIL;
    }
    if peer == NIL {
        return;
    }
    if let Some(b) = bound_mut(m, peer) {
        b.peer = NIL;
        if write {
            b.writer_closed = true;
        }
    }
}

pub fn create_bound_pair(m: &mut Machine) {
    let (_alloc, read_out, write_out, size): (GuestPtr, GuestPtr, GuestPtr, i32) = m.args();
    let cap = size.max(1) as usize;
    let r = super::cfsocket::new_socket_stream(m, "__CFSocketReadStream", Some(bound_stream(NIL, cap, false)));
    let w = super::cfsocket::new_socket_stream(m, "__CFSocketWriteStream", Some(bound_stream(r, cap, true)));
    if let Some(b) = bound_mut(m, r) {
        b.peer = w;
    }
    if read_out != 0 {
        m.mem_mut().write_u32(read_out, r);
    }
    if write_out != 0 {
        m.mem_mut().write_u32(write_out, w);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NetStream {
    source: Source,
    write: bool,
    fired: u32,
    armed: bool,
    perform_pending: bool,
    err: Option<(i32, i32)>,
    acquired: bool,
}

pub fn http_stream(body_stream: Id) -> NetStream {
    let state = HttpState { body_stream, job: None, head: None, response: NIL, buf: VecDeque::new(), done: false, failure: None, body_len: 0 };
    NetStream { source: Source::Http(Box::new(state)), write: false, fired: 0, armed: false, perform_pending: false, err: None, acquired: false }
}

pub fn socket_stream(link: Link, write: bool, fd: Option<(i32, HostSock)>) -> NetStream {
    NetStream { source: Source::Socket { link, fd, native: None }, write, fired: 0, armed: false, perform_pending: false, err: None, acquired: false }
}

fn net(m: &mut Machine, s: Id) -> Option<&mut NetStream> {
    m.objc.host_mut::<ReadStream>(s).and_then(|r| r.net.as_mut())
}

pub fn is_net(m: &Machine, s: Id) -> bool {
    m.objc.host::<ReadStream>(s).is_some_and(|r| r.net.is_some())
}

fn status(m: &Machine, s: Id) -> u32 {
    m.objc.host::<ReadStream>(s).map(|r| r.status).unwrap_or(ST_NOT_OPEN)
}

fn set_status(m: &mut Machine, s: Id, v: u32) {
    if let Some(r) = m.objc.host_mut::<ReadStream>(s) {
        r.status = v;
    }
}

fn link_of(m: &Machine, s: Id) -> Option<Link> {
    match m.objc.host::<ReadStream>(s).and_then(|r| r.net.as_ref()).map(|n| &n.source) {
        Some(Source::Socket { link, .. }) => Some(link.clone()),
        _ => None,
    }
}

fn job_of(m: &Machine, s: Id) -> Option<Job> {
    match m.objc.host::<ReadStream>(s).and_then(|r| r.net.as_ref()).map(|n| &n.source) {
        Some(Source::Http(h)) => h.job.clone(),
        _ => None,
    }
}

fn available(m: &Machine, s: Id) -> usize {
    match m.objc.host::<ReadStream>(s).and_then(|r| r.net.as_ref()).map(|n| &n.source) {
        Some(Source::Socket { link, .. }) => link.available(),
        Some(Source::Http(h)) => h.buf.len(),
        Some(Source::Bound(b)) => b.buf.len(),
        None => 0,
    }
}

fn writable(m: &Machine, s: Id) -> bool {
    match m.objc.host::<ReadStream>(s).and_then(|r| r.net.as_ref()).map(|n| &n.source) {
        Some(Source::Socket { link, .. }) => link.can_write(),
        Some(Source::Bound(_)) => bound_free(m, s).is_some_and(|f| f > 0),
        _ => false,
    }
}

fn failure_code(f: &Failure) -> (i32, i32) {
    match f.code {
        http::ERR_CANNOT_FIND_HOST => (DOMAIN_NETDB, 8),
        http::ERR_TIMED_OUT => (DOMAIN_POSIX, 60),
        http::ERR_CANNOT_CONNECT => (DOMAIN_POSIX, 61),
        http::ERR_CONNECTION_LOST => (DOMAIN_POSIX, 54),
        http::ERR_NOT_CONNECTED => (DOMAIN_POSIX, 50),
        http::ERR_SECURE_FAILED => (DOMAIN_SSL, -9800),
        http::ERR_CERT_UNTRUSTED => (DOMAIN_SSL, -9807),
        http::ERR_BAD_RESPONSE => (DOMAIN_HTTP, -1),
        http::ERR_TOO_MANY_REDIRECTS => (DOMAIN_HTTP, -2),
        http::ERR_BAD_URL | http::ERR_UNSUPPORTED_URL => (DOMAIN_POSIX, 22),
        _ => (DOMAIN_POSIX, 5),
    }
}

pub(crate) fn error_object(m: &mut Machine, e: (i32, i32)) -> Id {
    let (domain, code) = match e.0 {
        DOMAIN_POSIX => ("NSPOSIXErrorDomain", e.1),
        DOMAIN_SSL => ("NSOSStatusErrorDomain", e.1),
        DOMAIN_NETDB => ("kCFErrorDomainCFNetwork", 2),
        DOMAIN_HTTP => ("kCFErrorDomainCFNetwork", if e.1 == -2 { 304 } else { 303 }),
        _ => ("kCFErrorDomainCFNetwork", e.1),
    };
    crate::foundation::error::new_error(m, domain, code, &format!("The operation couldn\u{2019}t be completed. ({domain} error {code}.)"))
}

pub fn stream_error(m: &Machine, s: Id) -> (i32, i32) {
    m.objc.host::<ReadStream>(s).and_then(|r| if r.status == ST_ERROR { r.net.as_ref().and_then(|n| n.err) } else { None }).unwrap_or((0, 0))
}

fn fail(m: &mut Machine, s: Id, e: (i32, i32)) {
    let obj = error_object(m, e);
    let obj = objc::retain(m, obj);
    let old = match m.objc.host_mut::<ReadStream>(s) {
        Some(r) => {
            r.status = ST_ERROR;
            if let Some(n) = r.net.as_mut() {
                n.err = Some(e);
            }
            std::mem::replace(&mut r.error, obj)
        }
        None => obj,
    };
    objc::release(m, old);
}

pub fn refresh(m: &mut Machine, s: Id) {
    let st = status(m, s);
    if st == ST_NOT_OPEN || st == ST_CLOSED || st == ST_ERROR {
        return;
    }
    let write = net(m, s).map(|n| n.write).unwrap_or(false);
    if let Some(link) = link_of(m, s) {
        if let Some(e) = link.error() {
            fail(m, s, e);
            return;
        }
        let mut next = st;
        if next == ST_OPENING && link.is_open() {
            next = ST_OPEN;
        }
        if !write && next == ST_OPEN && link.at_end() {
            next = ST_AT_END;
        }
        set_status(m, s, next);
        return;
    }
    if bound_of(m, s).is_some() {
        bound_refresh(m, s, st);
        return;
    }
    let Some(job) = job_of(m, s) else { return };
    while let Some(ev) = job.take() {
        match ev {
            Event::Redirect { .. } | Event::Challenge(_) => {}
            Event::Response(head) => {
                let resp = super::cfhttp::new_response_message(m, &head);
                let old = match net(m, s).map(|n| &mut n.source) {
                    Some(Source::Http(h)) => {
                        h.head = Some(head);
                        std::mem::replace(&mut h.response, resp)
                    }
                    _ => resp,
                };
                objc::release(m, old);
            }
            Event::Data(d) => {
                if let Some(Source::Http(h)) = net(m, s).map(|n| &mut n.source) {
                    h.buf.extend(d);
                }
            }
            Event::Finished => {
                if let Some(Source::Http(h)) = net(m, s).map(|n| &mut n.source) {
                    h.done = true;
                }
            }
            Event::Failed(f) => {
                if let Some(Source::Http(h)) = net(m, s).map(|n| &mut n.source) {
                    h.failure = Some(f);
                }
            }
        }
    }
    let Some((has_head, done, empty, failure)) = (match net(m, s).map(|n| &n.source) {
        Some(Source::Http(h)) => Some((h.head.is_some(), h.done, h.buf.is_empty(), h.failure.clone())),
        _ => None,
    }) else {
        return;
    };
    if let Some(f) = failure {
        fail(m, s, failure_code(&f));
        return;
    }
    let mut next = st;
    if next == ST_OPENING && has_head {
        next = ST_OPEN;
    }
    if next == ST_OPEN && done && empty {
        next = ST_AT_END;
    }
    set_status(m, s, next);
}

fn next_event(m: &mut Machine, s: Id, consume: bool) -> Option<u32> {
    let avail = available(m, s);
    let can = writable(m, s);
    let r = m.objc.host_mut::<ReadStream>(s)?;
    let st = r.status;
    let n = r.net.as_mut()?;
    if st == ST_NOT_OPEN || st == ST_CLOSED {
        return None;
    }
    let ev = if st == ST_ERROR {
        if n.fired & EV_ERROR != 0 {
            return None;
        }
        EV_ERROR
    } else if st >= ST_OPEN && n.fired & EV_OPEN == 0 {
        EV_OPEN
    } else if !n.write && n.armed && avail > 0 {
        EV_BYTES
    } else if n.write && n.armed && can && st == ST_OPEN {
        EV_SPACE
    } else if st == ST_AT_END && n.fired & EV_END == 0 {
        EV_END
    } else {
        return None;
    };
    if consume {
        if ev == EV_BYTES || ev == EV_SPACE {
            n.armed = false;
        } else {
            n.fired |= ev;
        }
    }
    Some(ev)
}

fn dispatch(m: &mut Machine, s: Id, ev: u32) {
    let (client, delegate) = m.objc.host::<ReadStream>(s).map(|r| (r.client, r.delegate)).unwrap_or((None, NIL));
    if let Some((flags, cb, info, _)) = client {
        if flags & ev != 0 && cb != 0 {
            m.call_guest(cb, &[s, ev, info]);
        }
    }
    if delegate != NIL && objc::responds_to(m, delegate, "stream:handleEvent:") {
        msg(m, delegate, "stream:handleEvent:", &[s, ev]);
    }
}

fn deliver(m: &mut Machine, s: Id) -> bool {
    objc::retain(m, s);
    let mut did = false;
    for _ in 0..16 {
        let scheduled = m.objc.host::<ReadStream>(s).is_some_and(|r| r.scheduled);
        if !scheduled {
            break;
        }
        refresh(m, s);
        let Some(ev) = next_event(m, s, true) else { break };
        dispatch(m, s, ev);
        did = true;
    }
    objc::release(m, s);
    did
}

fn thread_alive(m: &Machine, tid: u32) -> bool {
    tid == 0 || m.threads.list.iter().any(|t| t.id == tid && !t.finished)
}

pub fn pump_stream(m: &mut Machine, s: Id) -> bool {
    let Some((tid, scheduled, pending)) = m.objc.host::<ReadStream>(s).and_then(|r| r.net.as_ref().map(|n| (r.tid, r.scheduled, n.perform_pending))) else {
        return false;
    };
    if !scheduled || !thread_alive(m, tid) {
        return false;
    }
    if tid == 0 {
        return deliver(m, s);
    }
    if pending {
        return false;
    }
    refresh(m, s);
    if next_event(m, s, false).is_none() {
        return false;
    }
    if let Some(n) = net(m, s) {
        n.perform_pending = true;
    }
    let sel = objc::sel(m, "_appemulonStreamEvents:");
    crate::foundation::runloop::schedule_perform_on(m, tid, s, sel, NIL, 0.0);
    false
}

pub fn ns_stream_events(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    if let Some(n) = net(m, this) {
        n.perform_pending = false;
    }
    deliver(m, this);
}

fn prop(m: &mut Machine, s: Id, key: &str) -> Id {
    let props = m.objc.host::<ReadStream>(s).map(|r| r.props.clone()).unwrap_or_default();
    for (k, v) in props.into_iter().rev() {
        if k != NIL && to_rust(m, k) == key {
            return v;
        }
    }
    NIL
}

fn truthy(m: &mut Machine, v: Id) -> Option<bool> {
    if v == NIL {
        None
    } else {
        Some(msg(m, v, "boolValue", &[]) & 0xff != 0)
    }
}

fn is_null(m: &mut Machine, v: Id) -> bool {
    v != NIL && v == objc::msg_class(m, "NSNull", "null", &[])
}

fn ssl_settings(m: &mut Machine, dict: Id) -> TlsCfg {
    let validates = crate::foundation::dictionary::get_str(m, dict, "kCFStreamSSLValidatesCertificateChain");
    let any_root = crate::foundation::dictionary::get_str(m, dict, "kCFStreamSSLAllowsAnyRoot");
    let peer = crate::foundation::dictionary::get_str(m, dict, "kCFStreamSSLPeerName");
    let skip = truthy(m, validates) == Some(false) || truthy(m, any_root) == Some(true);
    let null_peer = is_null(m, peer);
    let peer_name = if peer != NIL && !null_peer { Some(to_rust(m, peer)) } else { None };
    TlsCfg { verify: !skip, check_name: !null_peer, peer: peer_name }
}

pub fn apply_property(m: &mut Machine, s: Id, key: &str, value: Id) {
    let Some(link) = link_of(m, s) else { return };
    match key {
        "kCFStreamPropertySSLSettings" if value != NIL => {
            let cfg = ssl_settings(m, value);
            link.set_tls(cfg);
        }
        "kCFStreamPropertySocketSecurityLevel" if value != NIL => {
            let level = to_rust(m, value);
            if level != "kCFStreamSocketSecurityLevelNone" && !link.tls_enabled() {
                link.set_tls(TlsCfg { verify: true, check_name: true, peer: None });
            }
        }
        _ => {}
    }
}

pub fn copy_property(m: &mut Machine, s: Id, key: &str) -> Option<Id> {
    match key {
        "kCFStreamPropertyHTTPResponseHeader" => {
            let resp = match net(m, s).map(|n| &n.source) {
                Some(Source::Http(h)) => h.response,
                _ => return None,
            };
            Some(objc::retain(m, resp))
        }
        "kCFStreamPropertyHTTPRequestBytesWrittenCount" => {
            let sent = match net(m, s).map(|n| &n.source) {
                Some(Source::Http(h)) => {
                    if h.head.is_some() {
                        h.body_len
                    } else {
                        0
                    }
                }
                _ => return None,
            };
            Some(crate::foundation::number::new_number(m, crate::foundation::number::NumberData::Int(sent as i64)))
        }
        "kCFStreamPropertyHTTPFinalURL" => {
            let url = match net(m, s).map(|n| &n.source) {
                Some(Source::Http(h)) => h.head.as_ref().map(|x| x.url.clone()),
                _ => return None,
            };
            let Some(url) = url else { return Some(NIL) };
            let text = crate::foundation::string::new_autoreleased(m, &url);
            let u = objc::msg_class(m, "NSURL", "URLWithString:", &[text]);
            Some(objc::retain(m, u))
        }
        "kCFStreamPropertySocketNativeHandle" => {
            let (link, fd, native) = match net(m, s).map(|n| &n.source) {
                Some(Source::Socket { link, fd, native }) => (link.clone(), fd.as_ref().map(|x| x.0), native.as_ref().map(|x| x.0)),
                _ => return None,
            };
            let handle = if let Some(fd) = fd {
                fd
            } else if let Some(native) = native {
                native
            } else {
                let Some(stream) = link.connected_stream() else { return Some(NIL) };
                let Ok(peer) = stream.peer_addr() else { return Some(NIL) };
                let domain = if peer.is_ipv4() { crate::net::sock::AF_INET } else { crate::net::sock::AF_INET6 };
                let nfd = crate::net::sock::adopt_stream(m, domain, stream, peer);
                let owner = crate::net::sock::host(m, nfd).map(|h| (nfd, h));
                if let Some(Source::Socket { native, .. }) = net(m, s).map(|n| &mut n.source) {
                    *native = owner;
                }
                nfd
            };
            Some(crate::foundation::data::new_data(m, &handle.to_le_bytes()))
        }
        _ => None,
    }
}

fn build_request(m: &mut Machine, s: Id) -> Result<(http::Request, u64), Failure> {
    let bad = |code: i32, url: &str| Failure { code, text: http::failure_text(code).to_string(), url: url.to_string() };
    let (request, body_stream) = match m.objc.host::<ReadStream>(s) {
        Some(r) => (
            r.request,
            match r.net.as_ref().map(|n| &n.source) {
                Some(Source::Http(h)) => h.body_stream,
                _ => NIL,
            },
        ),
        None => return Err(bad(http::ERR_BAD_URL, "")),
    };
    let Some((method, url, headers, body)) = super::cfhttp::request_parts(m, request) else {
        return Err(bad(http::ERR_BAD_URL, ""));
    };
    let url = if url == NIL {
        String::new()
    } else {
        let a = msg(m, url, "absoluteString", &[]);
        if a == NIL {
            String::new()
        } else {
            to_rust(m, a)
        }
    };
    let lower = url.to_ascii_lowercase();
    if url.is_empty() || url::Url::parse(&url).is_err() {
        return Err(bad(http::ERR_BAD_URL, &url));
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(bad(http::ERR_UNSUPPORTED_URL, &url));
    }
    let body = if body != NIL {
        crate::foundation::data::bytes_of(m, body)
    } else if body_stream != NIL {
        crate::net::urlconn::read_body_stream(m, body_stream)
    } else {
        Vec::new()
    };
    let redirect = prop(m, s, "kCFStreamPropertyHTTPShouldAutoredirect");
    let follow = truthy(m, redirect).unwrap_or(false);
    let ssl = prop(m, s, "kCFStreamPropertySSLSettings");
    let verify = if ssl == NIL { true } else { ssl_settings(m, ssl).verify };
    let len = body.len() as u64;
    let method = if method.is_empty() { "GET".to_string() } else { method };
    Ok((http::Request { url, method, headers, body, timeout: 60.0, user_agent: http::user_agent(m), follow_redirects: follow, verify, ask_trust: false, ask_auth: false }, len))
}

pub fn open(m: &mut Machine, s: Id) -> bool {
    if status(m, s) != ST_NOT_OPEN {
        return false;
    }
    if let Some(link) = link_of(m, s) {
        link.acquire();
        if let Some(n) = net(m, s) {
            n.acquired = true;
            n.armed = true;
        }
        set_status(m, s, ST_OPENING);
        return true;
    }
    if bound_of(m, s).is_some() {
        if let Some(n) = net(m, s) {
            n.armed = true;
        }
        set_status(m, s, ST_OPEN);
        refresh(m, s);
        return true;
    }
    let (job, len) = match build_request(m, s) {
        Ok((req, len)) => {
            crate::net::trace(m, || format!("{} {} (stream)", req.method, req.url));
            (Job::start(req), len)
        }
        Err(f) => {
            crate::net::trace(m, || format!("error {} {} (stream)", f.code, f.url));
            (Job::failed(f), 0)
        }
    };
    if let Some(n) = net(m, s) {
        n.armed = true;
        if let Source::Http(h) = &mut n.source {
            h.job = Some(job);
            h.body_len = len;
        }
    }
    set_status(m, s, ST_OPENING);
    true
}

fn close_fd(m: &mut Machine, fd: i32, owner: &HostSock) {
    if !crate::net::sock::host(m, fd).is_some_and(|h| std::sync::Arc::ptr_eq(&h.slot, &owner.slot)) {
        return;
    }
    if let Some(crate::libc::posix::Fd::Socket(st)) = m.fw.libc.fds.remove(&fd) {
        if let Some(h) = &st.host {
            crate::net::sock::close(h);
        }
    }
}

pub fn close(m: &mut Machine, s: Id) {
    let should_close = {
        let v = prop(m, s, "kCFStreamPropertyShouldCloseNativeSocket");
        truthy(m, v).unwrap_or(false)
    };
    let mut to_close = Vec::new();
    if let Some(n) = net(m, s) {
        let acquired = std::mem::replace(&mut n.acquired, false);
        match &mut n.source {
            Source::Socket { link, fd, native } => {
                if acquired {
                    link.release();
                }
                if link.users() == 0 {
                    if let Some(x) = native.take() {
                        to_close.push(x);
                    }
                    if should_close {
                        if let Some(x) = fd.take() {
                            to_close.push(x);
                        }
                    }
                }
            }
            Source::Http(h) => {
                if let Some(j) = &h.job {
                    j.cancel();
                }
            }
            Source::Bound(_) => {}
        }
    }
    if bound_of(m, s).is_some_and(|(_, w)| w) {
        bound_detach(m, s);
    }
    for (fd, owner) in to_close {
        close_fd(m, fd, &owner);
    }
    set_status(m, s, ST_CLOSED);
}

pub fn dealloc(m: &mut Machine, s: Id) -> Vec<Id> {
    bound_detach(m, s);
    let Some(n) = net(m, s) else { return Vec::new() };
    let acquired = std::mem::replace(&mut n.acquired, false);
    match &mut n.source {
        Source::Socket { link, .. } => {
            if acquired {
                link.release();
            }
            Vec::new()
        }
        Source::Http(h) => {
            if let Some(j) = &h.job {
                j.cancel();
            }
            vec![std::mem::replace(&mut h.response, NIL), std::mem::replace(&mut h.body_stream, NIL)]
        }
        Source::Bound(_) => Vec::new(),
    }
}

pub fn has_bytes(m: &mut Machine, s: Id) -> bool {
    refresh(m, s);
    available(m, s) > 0
}

pub fn can_accept(m: &mut Machine, s: Id) -> bool {
    refresh(m, s);
    status(m, s) == ST_OPEN && writable(m, s)
}

pub fn read(m: &mut Machine, s: Id, buf: GuestPtr, len: u32) -> Option<i32> {
    loop {
        refresh(m, s);
        let st = status(m, s);
        if st == ST_NOT_OPEN || st == ST_CLOSED || st == ST_ERROR {
            return Some(-1);
        }
        let avail = available(m, s);
        if avail > 0 && len > 0 {
            let data: Vec<u8> = match net(m, s) {
                Some(n) => {
                    n.armed = true;
                    match &mut n.source {
                        Source::Socket { link, .. } => link.read(len as usize),
                        Source::Http(h) => {
                            let k = (len as usize).min(h.buf.len());
                            h.buf.drain(..k).collect()
                        }
                        Source::Bound(b) => {
                            let k = (len as usize).min(b.buf.len());
                            b.buf.drain(..k).collect()
                        }
                    }
                }
                None => Vec::new(),
            };
            m.mem_mut().write_bytes(buf, &data);
            refresh(m, s);
            return Some(data.len() as i32);
        }
        if st == ST_AT_END || len == 0 {
            return Some(0);
        }
        let ready: Box<dyn Fn(&Machine) -> bool> = if let Some(link) = link_of(m, s) {
            Box::new(move |_| link.readable())
        } else if let Some(job) = job_of(m, s) {
            Box::new(move |_| job.has_events() || job.complete())
        } else if bound_of(m, s).is_some() {
            Box::new(move |m| bound_readable(m, s))
        } else {
            return Some(-1);
        };
        match crate::net::wait(m, "CFReadStreamRead", None, ready) {
            Wait::Blocked => return None,
            Wait::Ready | Wait::TimedOut => {}
        }
    }
}

pub fn write(m: &mut Machine, s: Id, buf: GuestPtr, len: u32) -> Option<i32> {
    loop {
        refresh(m, s);
        let st = status(m, s);
        if st == ST_NOT_OPEN || st == ST_CLOSED || st == ST_ERROR {
            return Some(-1);
        }
        if bound_of(m, s).is_some() {
            return bound_write(m, s, buf, len);
        }
        let Some(link) = link_of(m, s) else {
            return Some(-1);
        };
        if len == 0 {
            return Some(0);
        }
        if link.can_write() {
            let data = m.mem().bytes(buf, len).to_vec();
            let n = link.write(&data);
            if let Some(x) = net(m, s) {
                x.armed = true;
            }
            if n > 0 {
                return Some(n as i32);
            }
        }
        match crate::net::wait(m, "CFWriteStreamWrite", None, move |_| link.write_settled()) {
            Wait::Blocked => return None,
            Wait::Ready | Wait::TimedOut => {}
        }
    }
}

fn bound_write(m: &mut Machine, s: Id, buf: GuestPtr, len: u32) -> Option<i32> {
    if len == 0 {
        return Some(0);
    }
    loop {
        let Some(free) = bound_free(m, s) else {
            fail(m, s, (DOMAIN_POSIX, 32));
            return Some(-1);
        };
        if free > 0 {
            let k = (len as usize).min(free);
            let data = m.mem().bytes(buf, k as u32).to_vec();
            let reader = bound_of(m, s).map(|(b, _)| b.peer).unwrap_or(NIL);
            if let Some(r) = bound_mut(m, reader) {
                r.buf.extend(data);
            }
            if let Some(n) = net(m, s) {
                n.armed = true;
            }
            return Some(k as i32);
        }
        match crate::net::wait(m, "CFWriteStreamWrite", None, move |m| bound_free(m, s) != Some(0)) {
            Wait::Blocked => return None,
            Wait::Ready | Wait::TimedOut => {}
        }
    }
}

pub fn ns_get_streams_to_host(m: &mut Machine) {
    let (_cls, _sel, host, port, input, output): (Id, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    let name = if host == NIL { String::new() } else { to_rust(m, host) };
    let target = pair_target(m, name, port);
    let (r, w) = socket_pair(m, input, output, target);
    objc::autorelease(m, r);
    objc::autorelease(m, w);
}

pub(crate) fn ns_stream_set_delegate(m: &mut Machine) {
    let (this, _sel, delegate): (Id, Sel, Id) = m.args();
    if let Some(st) = stream(m, this) {
        st.delegate = if delegate == this { NIL } else { delegate };
    }
}

pub(crate) fn ns_stream_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = stream(m, this).map(|st| st.delegate).unwrap_or(NIL);
    m.ret_u32(if d == NIL { this } else { d });
}

pub(crate) fn bridge(m: &mut Machine, f: fn(&mut Machine), args: &[u32]) {
    for (i, a) in args.iter().enumerate() {
        m.cpu.set_reg(i, *a);
    }
    f(m);
}

pub(crate) fn ns_stream_schedule(m: &mut Machine) {
    let (this, _sel, rl, mode): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_schedule, &[this, rl, mode]);
}

pub(crate) fn ns_stream_unschedule(m: &mut Machine) {
    let (this, _sel, rl, mode): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_unschedule, &[this, rl, mode]);
}

pub(crate) fn ns_stream_open(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_open, &[this]);
}

pub(crate) fn ns_stream_close(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_close, &[this]);
}

pub(crate) fn ns_stream_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bridge(m, stream_status, &[this]);
}

pub(crate) fn ns_stream_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if super::cfstream::is_net(m, this) {
        super::cfstream::refresh(m, this);
    }
    let e = stream(m, this).map(|st| st.error).unwrap_or(NIL);
    m.ret_u32(e);
}

pub(crate) fn ns_stream_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    bridge(m, stream_copy_property, &[this, key]);
    let r = m.cpu.reg(0);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

pub(crate) fn ns_stream_set_property(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    bridge(m, stream_set_property, &[this, key, value]);
}

pub(crate) fn stream_has_bytes(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if super::cfstream::is_net(m, s) {
        let r = super::cfstream::has_bytes(m, s);
        m.ret_bool(r);
        return;
    }
    m.ret_u32(0);
}

pub(crate) fn stream_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let client = m.objc.host_mut::<ReadStream>(this).and_then(|s| s.client.take());
    if let Some((_, _, info, release)) = client {
        if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    let extra = super::cfstream::dealloc(m, this);
    crate::foundation::util::release_all(m, &extra);
    if let Some(st) = m.objc.host::<ReadStream>(this) {
        let mut all = vec![st.request, st.error];
        for (k, v) in &st.props {
            all.push(*k);
            all.push(*v);
        }
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn bound_pair_transfers_and_ends() {
        let mut b = Bench::new();
        let out = b.alloc(8);
        b.call("_CFStreamCreateBoundPair", &[0, out, out + 4, 8]);
        let r = b.read_u32(out);
        let w = b.read_u32(out + 4);
        assert!(r != 0 && w != 0);
        assert_eq!(b.call_u32("_CFReadStreamOpen", &[r]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFWriteStreamOpen", &[w]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFWriteStreamGetStatus", &[w]), 2);
        assert_eq!(b.call_u32("_CFReadStreamHasBytesAvailable", &[r]) & 0xff, 0);
        assert_eq!(b.call_u32("_CFWriteStreamCanAcceptBytes", &[w]) & 0xff, 1);
        let src = b.bytes(b"hello bound pair");
        assert_eq!(b.call_u32("_CFWriteStreamWrite", &[w, src, 16]), 8);
        assert_eq!(b.call_u32("_CFWriteStreamCanAcceptBytes", &[w]) & 0xff, 0);
        assert_eq!(b.call_u32("_CFReadStreamHasBytesAvailable", &[r]) & 0xff, 1);
        let dst = b.alloc(32);
        assert_eq!(b.call_u32("_CFReadStreamRead", &[r, dst, 5]), 5);
        assert_eq!(b.read(dst, 5), b"hello");
        assert_eq!(b.call_u32("_CFWriteStreamCanAcceptBytes", &[w]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFWriteStreamWrite", &[w, src + 8, 8]), 5);
        assert_eq!(b.call_u32("_CFReadStreamRead", &[r, dst, 32]), 8);
        assert_eq!(b.read(dst, 8), b" bound p");
        assert_eq!(b.call_u32("_CFWriteStreamWrite", &[w, src + 13, 3]), 3);
        b.call("_CFWriteStreamClose", &[w]);
        assert_eq!(b.call_u32("_CFReadStreamGetStatus", &[r]), 2);
        assert_eq!(b.call_u32("_CFReadStreamRead", &[r, dst, 32]), 3);
        assert_eq!(b.read(dst, 3), b"air");
        assert_eq!(b.call_u32("_CFReadStreamGetStatus", &[r]), 5);
        assert_eq!(b.call_u32("_CFReadStreamRead", &[r, dst, 32]), 0);
    }
}
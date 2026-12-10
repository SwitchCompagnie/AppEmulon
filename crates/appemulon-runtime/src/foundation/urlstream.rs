use super::urlsession::{make_task, session, task, task_mut, KIND_STREAM, STATE_CANCELING, STATE_COMPLETED, STATE_RUNNING, STATE_SUSPENDED};
use crate::net::http::{failure_text, Failure, ERR_CANCELLED, ERR_NOT_CONNECTED, ERR_TIMED_OUT};
use crate::net::link::{Link, Target, TlsCfg};
use crate::objc::{self, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::VecDeque;

const NET_SERVICES_NOT_FOUND: i32 = -72002;
const POSIX_NOT_CONNECTED: i32 = 57;

#[derive(serde::Serialize, serde::Deserialize)]
enum Endpoint {
    Host(String, u16),
    Service,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ReadOp {
    min: usize,
    max: usize,
    deadline: Option<f64>,
    handler: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum WriteOp {
    Data { bytes: Vec<u8>, pushed: usize, end: Option<u64>, deadline: Option<f64>, handler: GuestPtr },
    Secure { started: bool },
    Close { started: bool },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct StreamState {
    endpoint: Endpoint,
    link: Option<Link>,
    reads: VecDeque<ReadOp>,
    writes: VecDeque<WriteOp>,
    read_closed: bool,
    eof_reported: bool,
    write_closed: bool,
    failure: Id,
}

impl StreamState {
    fn new(endpoint: Endpoint) -> StreamState {
        StreamState { endpoint, link: None, reads: VecDeque::new(), writes: VecDeque::new(), read_closed: false, eof_reported: false, write_closed: false, failure: NIL }
    }
}

fn stream(m: &mut Machine, t: Id) -> &mut StreamState {
    if task(m, t).stream.is_none() {
        m.crash(&format!("{t:#x} is not an NSURLSessionStreamTask"));
    }
    task_mut(m, t).stream.as_deref_mut().expect("stream task")
}

fn url_error(m: &mut Machine, code: i32) -> Id {
    let f = Failure { code, text: failure_text(code).to_string(), url: String::new() };
    crate::net::urlconn::error_object(m, &f)
}

fn new_stream_task(m: &mut Machine, sess: Id, endpoint: Endpoint) -> Id {
    let t = make_task(m, sess, NIL, 0, KIND_STREAM);
    task_mut(m, t).stream = Some(Box::new(StreamState::new(endpoint)));
    t
}

pub(super) fn stream_task_with_host(m: &mut Machine) {
    let (this, _sel, host, port): (Id, Sel, Id, i32) = m.args();
    if host == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "streamTaskWithHostName:port: requires a host name");
    }
    let name = super::string::to_rust(m, host);
    let r = new_stream_task(m, this, Endpoint::Host(name, port as u16));
    m.ret_u32(r);
}

pub(super) fn stream_task_with_service(m: &mut Machine) {
    let (this, _sel, service): (Id, Sel, Id) = m.args();
    if service == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "streamTaskWithNetService: requires a service");
    }
    let r = new_stream_task(m, this, Endpoint::Service);
    m.ret_u32(r);
}

fn activate(m: &mut Machine, t: Id) {
    if !m.fw.net.stream_tasks.contains(&t) {
        objc::retain(m, t);
        m.fw.net.stream_tasks.push(t);
    }
}

fn set_failure(m: &mut Machine, t: Id, err: Id) {
    if stream(m, t).failure != NIL {
        return;
    }
    let err = objc::retain(m, err);
    stream(m, t).failure = err;
}

fn stream_resume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if task(m, this).state != STATE_SUSPENDED {
        return;
    }
    task_mut(m, this).state = STATE_RUNNING;
    let start = stream(m, this).link.is_none() && stream(m, this).failure == NIL;
    if start {
        let target = match &stream(m, this).endpoint {
            Endpoint::Host(h, p) => Some((h.clone(), *p)),
            Endpoint::Service => None,
        };
        match target {
            None => {
                let e = super::error::new_error(m, "kCFErrorDomainCFNetwork", NET_SERVICES_NOT_FOUND, &format!("The operation couldn\u{2019}t be completed. (kCFErrorDomainCFNetwork error {NET_SERVICES_NOT_FOUND}.)"));
                set_failure(m, this, e);
            }
            Some(_) if !crate::net::enabled(m) => {
                let e = url_error(m, ERR_NOT_CONNECTED);
                set_failure(m, this, e);
            }
            Some((host, port)) => {
                crate::net::trace(m, || format!("stream task to {host}:{port}"));
                let link = Link::new(Target::Host(host, port));
                link.acquire();
                stream(m, this).link = Some(link);
            }
        }
    }
    activate(m, this);
}

fn stream_suspend(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if task(m, this).state == STATE_RUNNING {
        task_mut(m, this).state = STATE_SUSPENDED;
    }
}

fn stream_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let st = task(m, this).state;
    if st == STATE_COMPLETED || st == STATE_CANCELING {
        return;
    }
    task_mut(m, this).state = STATE_CANCELING;
    let e = url_error(m, ERR_CANCELLED);
    set_failure(m, this, e);
    activate(m, this);
}

fn deadline(m: &Machine, timeout: f64) -> Option<f64> {
    (timeout > 0.0).then(|| m.now_seconds() + timeout)
}

fn late_error(m: &mut Machine, t: Id) -> Id {
    let e = task(m, t).error;
    if e != NIL {
        return e;
    }
    super::error::new_error(m, "NSPOSIXErrorDomain", POSIX_NOT_CONNECTED, "The operation couldn\u{2019}t be completed. Socket is not connected")
}

fn queue_of(m: &mut Machine, t: Id) -> Id {
    let sess = task(m, t).session;
    session(m, sess).queue
}

fn deliver_read(m: &mut Machine, t: Id, handler: GuestPtr, data: Id, eof: bool, err: Id) {
    let q = queue_of(m, t);
    super::ops::enqueue_block_call(m, q, handler, &[data, eof as u32, err], &[data, err]);
    crate::libc::blocks::release_block(m, handler);
}

fn deliver_write(m: &mut Machine, t: Id, handler: GuestPtr, err: Id) {
    let q = queue_of(m, t);
    super::ops::enqueue_block_call(m, q, handler, &[err], &[err]);
    crate::libc::blocks::release_block(m, handler);
}

fn read_data(m: &mut Machine) {
    let (this, _sel, min, max, timeout, handler): (Id, Sel, u32, u32, f64, GuestPtr) = m.args();
    if handler == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "readDataOfMinLength:maxLength:timeout:completionHandler: requires a completion handler");
    }
    if max == 0 || min > max {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("invalid read lengths: min {min}, max {max}"));
    }
    let handler = crate::libc::blocks::copy_block(m, handler);
    if task(m, this).state == STATE_COMPLETED {
        let e = late_error(m, this);
        deliver_read(m, this, handler, NIL, false, e);
        return;
    }
    let d = deadline(m, timeout);
    stream(m, this).reads.push_back(ReadOp { min: min.max(1) as usize, max: max as usize, deadline: d, handler });
}

fn write_data(m: &mut Machine) {
    let (this, _sel, data, timeout, handler): (Id, Sel, Id, f64, GuestPtr) = m.args();
    if handler == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "writeData:timeout:completionHandler: requires a completion handler");
    }
    let bytes = if data == NIL { Vec::new() } else { super::data::bytes_of(m, data) };
    let handler = crate::libc::blocks::copy_block(m, handler);
    if task(m, this).state == STATE_COMPLETED || stream(m, this).write_closed || stream(m, this).writes.iter().any(|w| matches!(w, WriteOp::Close { .. })) {
        let e = late_error(m, this);
        deliver_write(m, this, handler, e);
        return;
    }
    let d = deadline(m, timeout);
    stream(m, this).writes.push_back(WriteOp::Data { bytes, pushed: 0, end: None, deadline: d, handler });
}

fn close_read(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    stream(m, this).read_closed = true;
}

fn close_write(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = stream(m, this);
    if !s.write_closed && !s.writes.iter().any(|w| matches!(w, WriteOp::Close { .. })) {
        s.writes.push_back(WriteOp::Close { started: false });
    }
}

fn start_secure(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = stream(m, this);
    if !s.write_closed {
        s.writes.push_back(WriteOp::Secure { started: false });
    }
}

fn delegate_says(m: &mut Machine, t: Id, sel: &str) {
    let sess = task(m, t).session;
    let delegate = session(m, sess).delegate;
    if delegate != NIL && objc::responds_to(m, delegate, sel) {
        msg(m, delegate, sel, &[sess, t]);
    }
}

fn finish(m: &mut Machine, t: Id, err: Id) {
    let (reads, writes, link) = {
        let s = stream(m, t);
        (std::mem::take(&mut s.reads), std::mem::take(&mut s.writes), s.link.take())
    };
    if let Some(l) = link {
        l.release();
    }
    for r in reads {
        deliver_read(m, t, r.handler, NIL, false, err);
    }
    for w in writes {
        if let WriteOp::Data { handler, .. } = w {
            deliver_write(m, t, handler, err);
        }
    }
    let err = objc::retain(m, err);
    let old = {
        let td = task_mut(m, t);
        td.state = STATE_COMPLETED;
        std::mem::replace(&mut td.error, err)
    };
    objc::release(m, old);
    let sess = task(m, t).session;
    let delegate = session(m, sess).delegate;
    if delegate != NIL && objc::responds_to(m, delegate, "URLSession:task:didCompleteWithError:") {
        msg(m, delegate, "URLSession:task:didCompleteWithError:", &[sess, t, err]);
    }
}

fn pump_writes(m: &mut Machine, t: Id, link: &Link, now: f64) {
    loop {
        let written = link.written();
        let front = stream(m, t).writes.front_mut().map(|w| match w {
            WriteOp::Data { end: Some(end), handler, .. } if written >= *end => Some(Ok(*handler)),
            WriteOp::Data { deadline: Some(d), handler, .. } if now >= *d => Some(Err(*handler)),
            WriteOp::Secure { started } => {
                if !*started {
                    link.set_tls(TlsCfg { verify: true, check_name: true, peer: None });
                    *started = true;
                }
                link.is_open().then_some(Ok(0))
            }
            WriteOp::Close { started } => {
                if !*started {
                    link.shutdown_write();
                    *started = true;
                }
                link.write_closed().then_some(Ok(0))
            }
            WriteOp::Data { .. } => None,
        });
        let Some(Some(outcome)) = front else { break };
        let op = stream(m, t).writes.pop_front();
        match (op, outcome) {
            (Some(WriteOp::Data { .. }), Ok(h)) => deliver_write(m, t, h, NIL),
            (Some(WriteOp::Data { .. }), Err(h)) => {
                let e = url_error(m, ERR_TIMED_OUT);
                deliver_write(m, t, h, e);
            }
            (Some(WriteOp::Close { .. }), _) => {
                stream(m, t).write_closed = true;
                delegate_says(m, t, "URLSession:writeClosedForStreamTask:");
            }
            _ => {}
        }
    }
    for w in stream(m, t).writes.iter_mut() {
        match w {
            WriteOp::Data { bytes, pushed, end, .. } => {
                if *pushed < bytes.len() {
                    *pushed += link.write(&bytes[*pushed..]);
                }
                if *pushed < bytes.len() {
                    break;
                }
                if end.is_none() {
                    *end = Some(link.queued());
                }
            }
            _ => break,
        }
    }
}

fn pump_reads(m: &mut Machine, t: Id, link: &Link, now: f64) {
    if link.eof() && !stream(m, t).eof_reported {
        stream(m, t).eof_reported = true;
        delegate_says(m, t, "URLSession:readClosedForStreamTask:");
    }
    while let Some(r) = stream(m, t).reads.front() {
        let (min, max, dl, handler) = (r.min, r.max, r.deadline, r.handler);
        let closed = stream(m, t).read_closed;
        let avail = link.available();
        if closed {
            stream(m, t).reads.pop_front();
            deliver_read(m, t, handler, NIL, true, NIL);
        } else if avail >= min || link.eof() {
            stream(m, t).reads.pop_front();
            let bytes = link.read(max);
            let eof = link.eof() && link.available() == 0;
            task_mut(m, t).received += bytes.len() as u64;
            let data = if bytes.is_empty() { NIL } else { super::data::new_data_autoreleased(m, &bytes) };
            deliver_read(m, t, handler, data, eof, NIL);
        } else if dl.is_some_and(|d| now >= d) {
            stream(m, t).reads.pop_front();
            let e = url_error(m, ERR_TIMED_OUT);
            deliver_read(m, t, handler, NIL, false, e);
        } else {
            break;
        }
    }
}

fn pump_task(m: &mut Machine, t: Id) -> bool {
    let st = task(m, t).state;
    if st == STATE_COMPLETED {
        return false;
    }
    if st == STATE_SUSPENDED {
        return true;
    }
    let failure = stream(m, t).failure;
    if failure != NIL {
        stream(m, t).failure = NIL;
        finish(m, t, failure);
        objc::release(m, failure);
        return false;
    }
    let Some(link) = stream(m, t).link.clone() else { return true };
    if let Some(e) = link.error() {
        let err = crate::frameworks::cfstream::error_object(m, e);
        finish(m, t, err);
        return false;
    }
    let now = m.now_seconds();
    pump_writes(m, t, &link, now);
    pump_reads(m, t, &link, now);
    let drained = link.available() == 0;
    let s = stream(m, t);
    let read_done = s.read_closed || (s.eof_reported && drained);
    if read_done && s.write_closed && s.reads.is_empty() && s.writes.is_empty() {
        finish(m, t, NIL);
        return false;
    }
    true
}

pub fn pump(m: &mut Machine) {
    if m.fw.net.stream_tasks.is_empty() {
        return;
    }
    let tasks = m.fw.net.stream_tasks.clone();
    for t in tasks {
        if !pump_task(m, t) {
            m.fw.net.stream_tasks.retain(|x| *x != t);
            objc::release(m, t);
        }
    }
}

pub(super) fn release_stream(m: &mut Machine, s: StreamState) {
    if let Some(l) = s.link {
        l.release();
    }
    for r in s.reads {
        crate::libc::blocks::release_block(m, r.handler);
    }
    for w in s.writes {
        if let WriteOp::Data { handler, .. } = w {
            crate::libc::blocks::release_block(m, handler);
        }
    }
    objc::release(m, s.failure);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSURLSessionStreamTask",
    superclass: Some("NSURLSessionTask"),
    class_methods: &[],
    instance_methods: &[
        ("resume", stream_resume),
        ("suspend", stream_suspend),
        ("cancel", stream_cancel),
        ("readDataOfMinLength:maxLength:timeout:completionHandler:", read_data),
        ("writeData:timeout:completionHandler:", write_data),
        ("closeRead", close_read),
        ("closeWrite", close_write),
        ("startSecureConnection", start_secure),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::dyld::host_fn_trampoline;
    use crate::objc::{self, Id, NIL};
    use crate::testbench::Bench;
    use crate::Machine;
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    #[derive(Debug, PartialEq)]
    enum Call {
        Read(Option<Vec<u8>>, bool, i32),
        Write(i32),
    }

    thread_local! {
        static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
    }

    fn code(m: &mut Machine, err: Id) -> i32 {
        if err == NIL {
            0
        } else {
            objc::msg(m, err, "code", &[]) as i32
        }
    }

    fn record_read(m: &mut Machine) {
        let (_block, data, eof, err): (u32, Id, u32, Id) = m.args();
        let bytes = (data != NIL).then(|| crate::foundation::data::bytes_of(m, data));
        let c = code(m, err);
        CALLS.with(|v| v.borrow_mut().push(Call::Read(bytes, eof & 0xff != 0, c)));
    }

    fn record_write(m: &mut Machine) {
        let (_block, err): (u32, Id) = m.args();
        let c = code(m, err);
        CALLS.with(|v| v.borrow_mut().push(Call::Write(c)));
    }

    fn block(b: &mut Bench, f: fn(&mut Machine)) -> u32 {
        let invoke = host_fn_trampoline(&mut b.m, "<test stream handler>", f);
        let descriptor = b.bytes(&[0u32, 20, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let isa = objc::class_named(&b.m, "__NSMallocBlock__");
        b.bytes(&[isa, (1 << 24) | 2, 0, invoke, descriptor].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>())
    }

    fn pump_until(b: &mut Bench, what: &str, done: impl Fn(&mut Bench) -> bool) {
        let start = Instant::now();
        while !done(b) {
            assert!(start.elapsed() < Duration::from_secs(20), "{what} did not happen");
            crate::foundation::runloop::run_due(&mut b.m);
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn wait_for(b: &mut Bench, n: usize) -> Vec<Call> {
        pump_until(b, "stream task callbacks", |_| CALLS.with(|v| v.borrow().len()) >= n);
        CALLS.with(|v| std::mem::take(&mut *v.borrow_mut()))
    }

    fn session(b: &mut Bench) -> Id {
        let main = b.class_msg("NSOperationQueue", "mainQueue", &[]);
        let cfg = b.class_msg("NSURLSessionConfiguration", "defaultSessionConfiguration", &[]);
        b.class_msg("NSURLSession", "sessionWithConfiguration:delegate:delegateQueue:", &[cfg, 0, main])
    }

    fn read(b: &mut Bench, t: Id, min: u32, max: u32, handler: u32) {
        b.msg(t, "readDataOfMinLength:maxLength:timeout:completionHandler:", &[min, max, 0, 0, handler]);
    }

    #[test]
    fn exchanges_bytes_and_half_closes_over_tcp() {
        let mut b = Bench::new();
        b.m.options.network = true;
        CALLS.with(|v| v.borrow_mut().clear());
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().expect("accept");
            let mut ping = [0u8; 4];
            s.read_exact(&mut ping).expect("ping");
            s.write_all(b"pong:").expect("write");
            s.write_all(&ping).expect("write");
            let mut rest = Vec::new();
            s.read_to_end(&mut rest).expect("rest");
            s.write_all(b"bye").expect("bye");
        });
        let reader = block(&mut b, record_read);
        let writer = block(&mut b, record_write);
        let sess = session(&mut b);
        let host = b.string("127.0.0.1");
        let t = b.msg(sess, "streamTaskWithHostName:port:", &[host, port as u32]);
        assert_eq!(b.msg(t, "state", &[]), 1);
        let ping = b.data(b"ping");
        let timeout = 5f64.to_bits();
        b.msg(t, "writeData:timeout:completionHandler:", &[ping, timeout as u32, (timeout >> 32) as u32, writer]);
        read(&mut b, t, 9, 64, reader);
        b.msg(t, "resume", &[]);
        let calls = wait_for(&mut b, 2);
        assert_eq!(calls, [Call::Write(0), Call::Read(Some(b"pong:ping".to_vec()), false, 0)]);
        b.msg(t, "closeWrite", &[]);
        read(&mut b, t, 64, 64, reader);
        let calls = wait_for(&mut b, 1);
        assert_eq!(calls, [Call::Read(Some(b"bye".to_vec()), true, 0)]);
        pump_until(&mut b, "stream task completion", |b| b.msg(t, "state", &[]) == 3);
        assert_eq!(b.msg(t, "error", &[]), NIL);
        read(&mut b, t, 1, 8, reader);
        let calls = wait_for(&mut b, 1);
        assert_eq!(calls, [Call::Read(None, false, 57)]);
    }

    #[test]
    fn offline_unresolvable_and_cancelled_tasks_fail_pending_operations() {
        let mut b = Bench::new();
        b.m.options.network = false;
        CALLS.with(|v| v.borrow_mut().clear());
        let reader = block(&mut b, record_read);
        let writer = block(&mut b, record_write);
        let sess = session(&mut b);
        let host = b.string("example.com");
        let t = b.msg(sess, "streamTaskWithHostName:port:", &[host, 80]);
        read(&mut b, t, 1, 8, reader);
        b.msg(t, "resume", &[]);
        let calls = wait_for(&mut b, 1);
        assert_eq!(calls, [Call::Read(None, false, -1009)]);
        assert_eq!(b.msg(t, "state", &[]), 3);
        let svc = b.class_msg("NSNetService", "alloc", &[]);
        let domain = b.string("local.");
        let kind = b.string("_game._tcp.");
        let name = b.string("Peer");
        let svc = b.msg(svc, "initWithDomain:type:name:", &[domain, kind, name]);
        let t = b.msg(sess, "streamTaskWithNetService:", &[svc]);
        let data = b.data(b"x");
        b.msg(t, "writeData:timeout:completionHandler:", &[data, 0, 0, writer]);
        b.msg(t, "resume", &[]);
        let calls = wait_for(&mut b, 1);
        assert_eq!(calls, [Call::Write(-72002)]);
        let t = b.msg(sess, "streamTaskWithHostName:port:", &[host, 80]);
        read(&mut b, t, 1, 8, reader);
        b.msg(t, "cancel", &[]);
        let calls = wait_for(&mut b, 1);
        assert_eq!(calls, [Call::Read(None, false, -999)]);
        assert_eq!(b.msg(t, "state", &[]), 3);
    }
}

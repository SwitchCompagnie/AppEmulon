use super::http::{self, Event, Failure, Head, Job};
use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust};
use crate::foundation::url::{ConnectionData, RequestData};
use crate::objc::{self, alloc_object, msg, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Connection,
    Task,
    Block { queue: Id, handler: GuestPtr },
    DataBlock { queue: Id, handler: GuestPtr },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Active {
    pub owner: Id,
    pub job: Job,
    pub tid: u32,
    pub kind: Kind,
    pub scheduled: bool,
}

pub fn request_url(m: &mut Machine, req: Id) -> String {
    let url = m.objc.host::<RequestData>(req).map(|d| d.url).unwrap_or(NIL);
    if url == NIL {
        return String::new();
    }
    let s = msg(m, url, "absoluteString", &[]);
    if s == NIL {
        String::new()
    } else {
        to_rust(m, s)
    }
}

pub fn read_body_stream(m: &mut Machine, stream: Id) -> Vec<u8> {
    let mut out = Vec::new();
    msg(m, stream, "open", &[]);
    let buf = m.heap.alloc(16384);
    loop {
        let n = msg(m, stream, "read:maxLength:", &[buf, 16384]) as i32;
        if n <= 0 {
            break;
        }
        out.extend_from_slice(m.mem().bytes(buf, n as u32));
    }
    m.heap.free(buf);
    msg(m, stream, "close", &[]);
    out
}

pub fn build_request(m: &mut Machine, req: Id) -> Result<http::Request, Failure> {
    let url = request_url(m, req);
    let lower = url.to_ascii_lowercase();
    let fail = |code: i32, url: &str| Failure { code, text: http::failure_text(code).to_string(), url: url.to_string() };
    if url.is_empty() || url::Url::parse(&url).is_err() {
        return Err(fail(http::ERR_BAD_URL, &url));
    }
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(fail(http::ERR_UNSUPPORTED_URL, &url));
    }
    let Some((method, mut headers, body, stream, timeout, cookies)) =
        m.objc.host::<RequestData>(req).map(|d| (d.method.clone(), d.headers.clone(), d.body, d.body_stream, d.timeout, d.extra.handle_cookies))
    else {
        return Err(fail(http::ERR_BAD_URL, &url));
    };
    let body = if body != NIL {
        crate::foundation::data::bytes_of(m, body)
    } else if stream != NIL {
        read_body_stream(m, stream)
    } else {
        Vec::new()
    };
    if cookies && !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Cookie")) {
        if let Some(c) = cookie_header(m, req) {
            headers.push(("Cookie".into(), c));
        }
    }
    if !body.is_empty() && method.eq_ignore_ascii_case("POST") && !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Content-Type")) {
        headers.push(("Content-Type".into(), "application/x-www-form-urlencoded".into()));
    }
    let method = if method.is_empty() { "GET".to_string() } else { method };
    super::trace(m, || format!("{method} {url} ({} bytes)", body.len()));
    Ok(http::Request { url, method, headers, body, timeout, user_agent: http::user_agent(m), follow_redirects: true, verify: true, ask_trust: false, ask_auth: false })
}

fn cookie_header(m: &mut Machine, req: Id) -> Option<String> {
    let url = m.objc.host::<RequestData>(req).map(|d| d.url).unwrap_or(NIL);
    if url == NIL {
        return None;
    }
    let storage = objc::msg_class(m, "NSHTTPCookieStorage", "sharedHTTPCookieStorage", &[]);
    let list = msg(m, storage, "cookiesForURL:", &[url]);
    if list == NIL {
        return None;
    }
    let fields = objc::msg_class(m, "NSHTTPCookie", "requestHeaderFieldsWithCookies:", &[list]);
    let v = crate::foundation::dictionary::get_str(m, fields, "Cookie");
    if v == NIL {
        None
    } else {
        Some(to_rust(m, v))
    }
}

fn nsurl(m: &mut Machine, s: &str) -> Id {
    let str_id = new_autoreleased(m, s);
    objc::msg_class(m, "NSURL", "URLWithString:", &[str_id])
}

pub fn store_cookies(m: &mut Machine, head: &Head) {
    if !head.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Set-Cookie")) {
        return;
    }
    let url = nsurl(m, &head.url);
    if url == NIL {
        return;
    }
    let dict = headers_dict(m, &head.headers);
    let cookies = objc::msg_class(m, "NSHTTPCookie", "cookiesWithResponseHeaderFields:forURL:", &[dict, url]);
    objc::release(m, dict);
    let storage = objc::msg_class(m, "NSHTTPCookieStorage", "sharedHTTPCookieStorage", &[]);
    msg(m, storage, "setCookies:forURL:mainDocumentURL:", &[cookies, url, NIL]);
}

fn headers_dict(m: &mut Machine, headers: &[(String, String)]) -> Id {
    let pairs: Vec<(Id, Id)> = headers.iter().map(|(k, v)| (new_autoreleased(m, k), new_autoreleased(m, v))).collect();
    crate::foundation::dictionary::new_dict(m, &pairs)
}

pub fn response_object(m: &mut Machine, head: &Head) -> Id {
    if super::fileurl::is_file_url(&head.url) {
        return super::fileurl::response_object(m, head);
    }
    super::trace(m, || format!("{} {}", head.status, head.url));
    let url = nsurl(m, &head.url);
    let url = objc::retain(m, url);
    let ctype = head.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("Content-Type")).map(|(_, v)| v.clone());
    let (mime, charset) = match &ctype {
        Some(t) => {
            let mut parts = t.split(';');
            let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            let charset = parts.find_map(|p| p.trim().strip_prefix("charset=").or_else(|| p.trim().strip_prefix("CHARSET=")).map(|c| c.trim_matches('"').to_ascii_lowercase()));
            (if mime.is_empty() { None } else { Some(mime) }, charset)
        }
        None => (None, None),
    };
    let mime = mime.unwrap_or_else(|| "application/octet-stream".into());
    let mime = crate::foundation::string::new_string(m, &mime);
    let encoding = match charset {
        Some(c) => crate::foundation::string::new_string(m, &c),
        None => NIL,
    };
    let headers = headers_dict(m, &head.headers);
    let cls = objc::class_named(m, "NSHTTPURLResponse");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, crate::foundation::urlresponse::ResponseData { url, mime, length: head.length, encoding, status: head.status as i32, headers });
    o
}

pub fn error_object(m: &mut Machine, f: &Failure) -> Id {
    super::trace(m, || format!("error {} {}", f.code, f.url));
    let cls = objc::class_named(m, "NSError");
    let domain = crate::foundation::string::new_string(m, "NSURLErrorDomain");
    let mut pairs = vec![(get_or_constant(m, "NSLocalizedDescription"), new_autoreleased(m, &f.text))];
    if !f.url.is_empty() {
        pairs.push((get_or_constant(m, "NSErrorFailingURLStringKey"), new_autoreleased(m, &f.url)));
        let u = nsurl(m, &f.url);
        if u != NIL {
            pairs.push((get_or_constant(m, "NSErrorFailingURLKey"), u));
        }
    }
    let info = crate::foundation::dictionary::new_dict(m, &pairs);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, crate::foundation::error::ErrorData { domain, code: f.code, user_info: info });
    objc::autorelease(m, o)
}

pub fn failed_job(f: Failure) -> Job {
    Job::failed(f)
}

fn register(m: &mut Machine, owner: Id, job: Job, kind: Kind) {
    let tid = crate::thread::current_id(m);
    objc::retain(m, owner);
    m.fw.net.conns.push(Active { owner, job, tid, kind, scheduled: false });
}

pub fn start_connection(m: &mut Machine, conn: Id) {
    let (req, delegate) = m.objc.host::<ConnectionData>(conn).map(|d| (d.request, d.delegate)).unwrap_or((NIL, NIL));
    if m.fw.net.conns.iter().any(|a| a.owner == conn) {
        return;
    }
    let job = open(m, req, |m, r| {
        r.ask_auth = true;
        r.ask_trust = crate::foundation::urlauth::wants_trust_challenges(m, delegate);
    });
    register(m, conn, job, Kind::Connection);
}

fn open(m: &mut Machine, req: Id, prepare: impl FnOnce(&mut Machine, &mut http::Request)) -> Job {
    if let Some(job) = super::fileurl::job(m, req) {
        return job;
    }
    match build_request(m, req) {
        Ok(mut r) => {
            prepare(m, &mut r);
            Job::start(r)
        }
        Err(f) => failed_job(f),
    }
}

pub fn start_task(m: &mut Machine, task: Id, req: Id) {
    let job = open(m, req, |_, _| {});
    register(m, task, job, Kind::Task);
}

pub fn start_block(m: &mut Machine, req: Id, queue: Id, handler: GuestPtr) {
    start_handler(m, req, queue, handler, false);
}

pub fn start_data_block(m: &mut Machine, req: Id, queue: Id, handler: GuestPtr) {
    start_handler(m, req, queue, handler, true);
}

fn start_handler(m: &mut Machine, req: Id, queue: Id, handler: GuestPtr, data_first: bool) {
    let job = open(m, req, |_, _| {});
    let handler = crate::libc::blocks::copy_block(m, handler);
    let queue = objc::retain(m, queue);
    let tid = crate::thread::current_id(m);
    m.fw.net.conns.push(Active { owner: NIL, job, tid, kind: if data_first { Kind::DataBlock { queue, handler } } else { Kind::Block { queue, handler } }, scheduled: false });
}

pub fn cancel(m: &mut Machine, owner: Id) {
    let Some(i) = m.fw.net.conns.iter().position(|a| a.owner == owner && owner != NIL) else { return };
    let a = m.fw.net.conns.remove(i);
    a.job.cancel();
    objc::release(m, a.owner);
}

pub fn is_active(m: &Machine, owner: Id) -> bool {
    m.fw.net.conns.iter().any(|a| a.owner == owner)
}

pub fn pump(m: &mut Machine) {
    let mut i = 0;
    while i < m.fw.net.conns.len() {
        let (owner, tid, scheduled, has, done, is_block) = {
            let a = &m.fw.net.conns[i];
            (a.owner, a.tid, a.scheduled, a.job.has_events(), a.job.complete(), matches!(a.kind, Kind::Block { .. } | Kind::DataBlock { .. }))
        };
        if is_block {
            if done {
                let a = m.fw.net.conns.remove(i);
                finish_block(m, a);
                continue;
            }
            i += 1;
            continue;
        }
        if has && !scheduled && thread_alive(m, tid) {
            m.fw.net.conns[i].scheduled = true;
            crate::foundation::url::deliver_later(m, owner, "_appemulonNetEvents:", tid);
        } else if has && !thread_alive(m, tid) && !scheduled {
            m.fw.net.conns[i].tid = 0;
        }
        i += 1;
    }
}

fn thread_alive(m: &Machine, tid: u32) -> bool {
    tid == 0 || m.threads.list.iter().any(|t| t.id == tid && !t.finished)
}

fn finish_block(m: &mut Machine, a: Active) {
    let (queue, handler, data_first) = match a.kind {
        Kind::Block { queue, handler } => (queue, handler, false),
        Kind::DataBlock { queue, handler } => (queue, handler, true),
        Kind::Connection | Kind::Task => return,
    };
    let got = http::drain(&a.job);
    objc::push_pool(m);
    for r in &got.redirects {
        store_cookies(m, r);
    }
    let (resp, data, err) = match (&got.head, &got.error) {
        (_, Some(f)) => (NIL, NIL, error_object(m, f)),
        (Some(h), None) => {
            store_cookies(m, h);
            let r = response_object(m, h);
            let r = objc::autorelease(m, r);
            let d = crate::foundation::data::new_data_autoreleased(m, &got.body);
            (r, d, NIL)
        }
        (None, None) => {
            let f = Failure { code: http::ERR_CANCELLED, text: http::failure_text(http::ERR_CANCELLED).into(), url: String::new() };
            (NIL, NIL, error_object(m, &f))
        }
    };
    let args = if data_first { [data, resp, err] } else { [resp, data, err] };
    crate::foundation::ops::enqueue_block_call(m, queue, handler, &args, &[resp, data, err]);
    objc::pop_pool(m);
    crate::libc::blocks::release_block(m, handler);
    objc::release(m, queue);
}

pub fn begin_delivery(m: &mut Machine, owner: Id) -> bool {
    match m.fw.net.conns.iter_mut().find(|a| a.owner == owner) {
        Some(a) => {
            a.scheduled = false;
            true
        }
        None => false,
    }
}

pub fn next_event(m: &mut Machine, owner: Id) -> Option<Event> {
    take_event(m, owner)
}

pub fn more_data(m: &mut Machine, owner: Id, into: &mut Vec<u8>) {
    if let Some(a) = m.fw.net.conns.iter().find(|a| a.owner == owner) {
        a.job.take_more_data(into, 256 * 1024);
    }
}

pub fn end_delivery(m: &mut Machine, owner: Id) {
    finish(m, owner);
}

fn take_event(m: &mut Machine, owner: Id) -> Option<Event> {
    let a = m.fw.net.conns.iter().find(|a| a.owner == owner)?;
    a.job.take()
}

fn finish(m: &mut Machine, owner: Id) {
    if let Some(i) = m.fw.net.conns.iter().position(|a| a.owner == owner) {
        let a = m.fw.net.conns.remove(i);
        objc::release(m, a.owner);
    }
}

fn connection_live(m: &Machine, conn: Id) -> Option<Id> {
    let d = m.objc.host::<ConnectionData>(conn)?;
    if d.cancelled {
        None
    } else {
        Some(d.delegate)
    }
}

pub fn deliver_connection(m: &mut Machine) {
    let (conn, _sel, _arg): (Id, Sel, Id) = m.args();
    if let Some(a) = m.fw.net.conns.iter_mut().find(|a| a.owner == conn) {
        a.scheduled = false;
    } else {
        return;
    }
    objc::retain(m, conn);
    let handle_cookies = m.objc.host::<ConnectionData>(conn).map(|d| d.request).and_then(|r| m.objc.host::<RequestData>(r).map(|d| d.extra.handle_cookies)).unwrap_or(true);
    loop {
        let Some(delegate) = connection_live(m, conn) else {
            cancel(m, conn);
            break;
        };
        let Some(ev) = take_event(m, conn) else { break };
        match ev {
            Event::Challenge(auth) => crate::foundation::urlauth::present(m, conn, delegate, auth),
            Event::Redirect { head, to } => {
                if handle_cookies {
                    store_cookies(m, &head);
                }
                if objc::responds_to(m, delegate, "connection:willSendRequest:redirectResponse:") {
                    let u = nsurl(m, &to);
                    let req = objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[u]);
                    let resp = response_object(m, &head);
                    let r = msg(m, delegate, "connection:willSendRequest:redirectResponse:", &[conn, req, resp]);
                    objc::release(m, resp);
                    if r == NIL {
                        cancel(m, conn);
                        let resp = response_object(m, &head);
                        if connection_live(m, conn).is_some() && objc::responds_to(m, delegate, "connection:didReceiveResponse:") {
                            msg(m, delegate, "connection:didReceiveResponse:", &[conn, resp]);
                        }
                        objc::release(m, resp);
                        if connection_live(m, conn).is_some() && objc::responds_to(m, delegate, "connectionDidFinishLoading:") {
                            msg(m, delegate, "connectionDidFinishLoading:", &[conn]);
                        }
                        break;
                    }
                    crate::foundation::url::set_current_request(m, conn, r);
                } else {
                    let u = nsurl(m, &to);
                    let req = objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[u]);
                    crate::foundation::url::set_current_request(m, conn, req);
                }
            }
            Event::Response(head) => {
                if handle_cookies {
                    store_cookies(m, &head);
                }
                if objc::responds_to(m, delegate, "connection:didReceiveResponse:") {
                    let resp = response_object(m, &head);
                    msg(m, delegate, "connection:didReceiveResponse:", &[conn, resp]);
                    objc::release(m, resp);
                }
            }
            Event::Data(mut bytes) => {
                if let Some(a) = m.fw.net.conns.iter().find(|a| a.owner == conn) {
                    a.job.take_more_data(&mut bytes, 256 * 1024);
                }
                if objc::responds_to(m, delegate, "connection:didReceiveData:") {
                    let d = crate::foundation::data::new_data_autoreleased(m, &bytes);
                    msg(m, delegate, "connection:didReceiveData:", &[conn, d]);
                }
            }
            Event::Finished => {
                finish(m, conn);
                objc::release(m, conn);
                if objc::responds_to(m, delegate, "connectionDidFinishLoading:") {
                    let s = objc::sel(m, "connectionDidFinishLoading:");
                    crate::foundation::thread::tail_send(m, delegate, s, &[conn]);
                }
                return;
            }
            Event::Failed(f) => {
                finish(m, conn);
                objc::release(m, conn);
                if objc::responds_to(m, delegate, "connection:didFailWithError:") {
                    let e = error_object(m, &f);
                    let s = objc::sel(m, "connection:didFailWithError:");
                    crate::foundation::thread::tail_send(m, delegate, s, &[conn, e]);
                }
                return;
            }
        }
    }
    objc::release(m, conn);
}

pub fn send_sync(m: &mut Machine, saved: super::Args, req: Id, response: GuestPtr, err: GuestPtr) {
    if let Some(job) = super::fileurl::job(m, req) {
        finish_sync(m, http::drain(&job), response, err);
        return;
    }
    let tid = crate::thread::current_id(m);
    let request = if m.fw.net.sync_fetches.contains_key(&tid) {
        None
    } else {
        match build_request(m, req) {
            Ok(r) => Some(r),
            Err(f) => {
                finish_sync(m, http::Fetched { head: None, body: Vec::new(), error: Some(f), redirects: Vec::new() }, response, err);
                return;
            }
        }
    };
    let placeholder = http::Request { url: String::new(), method: String::new(), headers: Vec::new(), body: Vec::new(), timeout: 60.0, user_agent: String::new(), follow_redirects: true, verify: true, ask_trust: false, ask_auth: false };
    let Some(got) = http::fetch(m, request.unwrap_or(placeholder)) else {
        super::restore_args(m, &saved);
        return;
    };
    finish_sync(m, got, response, err);
}

fn finish_sync(m: &mut Machine, got: http::Fetched, response: GuestPtr, err: GuestPtr) {
    for r in &got.redirects {
        store_cookies(m, r);
    }
    match (&got.head, &got.error) {
        (Some(h), None) => {
            store_cookies(m, h);
            if response != 0 {
                let r = response_object(m, h);
                let r = objc::autorelease(m, r);
                m.mem_mut().write_u32(response, r);
            }
            if err != 0 {
                m.mem_mut().write_u32(err, NIL);
            }
            let d = crate::foundation::data::new_data_autoreleased(m, &got.body);
            m.ret_u32(d);
        }
        _ => {
            let f = got.error.clone().unwrap_or(Failure { code: http::ERR_UNKNOWN, text: http::failure_text(http::ERR_UNKNOWN).into(), url: String::new() });
            if response != 0 {
                m.mem_mut().write_u32(response, NIL);
            }
            if err != 0 {
                let e = error_object(m, &f);
                m.mem_mut().write_u32(err, e);
            }
            m.ret_u32(NIL);
        }
    }
}

pub fn fetch_url(m: &mut Machine, url: &str) -> Option<Result<Vec<u8>, Failure>> {
    let tid = crate::thread::current_id(m);
    let req = if m.fw.net.sync_fetches.contains_key(&tid) { http::simple_get(m, "") } else { http::simple_get(m, url) };
    let got = http::fetch(m, req)?;
    Some(match (got.head, got.error) {
        (Some(h), None) if (200..300).contains(&h.status) => Ok(got.body),
        (Some(h), None) => Err(Failure { code: http::ERR_BAD_RESPONSE, text: format!("The server returned status {}", h.status), url: url.to_string() }),
        (_, Some(f)) => Err(f),
        (None, None) => Err(Failure { code: http::ERR_UNKNOWN, text: http::failure_text(http::ERR_UNKNOWN).into(), url: url.to_string() }),
    })
}

pub enum Contents {
    NotRemote,
    Blocked,
    Done(Result<Vec<u8>, Failure>),
}

pub fn contents_of_url(m: &mut Machine, url: Id) -> Contents {
    if !super::enabled(m) || url == NIL {
        return Contents::NotRemote;
    }
    let saved = super::save_args(m);
    let s = msg(m, url, "absoluteString", &[]);
    let s = if s == NIL { String::new() } else { to_rust(m, s) };
    let lower = s.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Contents::NotRemote;
    }
    match fetch_url(m, &s) {
        None => {
            super::restore_args(m, &saved);
            Contents::Blocked
        }
        Some(r) => Contents::Done(r),
    }
}

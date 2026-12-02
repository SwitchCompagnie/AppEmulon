use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const ERR_UNKNOWN: i32 = -1;
pub const ERR_CANCELLED: i32 = -999;
pub const ERR_BAD_URL: i32 = -1000;
pub const ERR_TIMED_OUT: i32 = -1001;
pub const ERR_UNSUPPORTED_URL: i32 = -1002;
pub const ERR_CANNOT_FIND_HOST: i32 = -1003;
pub const ERR_CANNOT_CONNECT: i32 = -1004;
pub const ERR_CONNECTION_LOST: i32 = -1005;
pub const ERR_TOO_MANY_REDIRECTS: i32 = -1007;
pub const ERR_NOT_CONNECTED: i32 = -1009;
pub const ERR_BAD_RESPONSE: i32 = -1011;
pub const ERR_SECURE_FAILED: i32 = -1200;
pub const ERR_CERT_UNTRUSTED: i32 = -1202;
const MAX_HOPS: u32 = 16;
const CHUNK: usize = 64 * 1024;

#[derive(Clone)]
pub struct Request {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout: f64,
    pub user_agent: String,
    pub follow_redirects: bool,
    pub verify: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Failure {
    pub code: i32,
    pub text: String,
    pub url: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Head {
    pub url: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub length: i64,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Event {
    Redirect { head: Head, to: String },
    Response(Head),
    Data(Vec<u8>),
    Finished,
    Failed(Failure),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shared {
    events: VecDeque<Event>,
    cancelled: bool,
    done: bool,
}

#[derive(Clone)]
pub struct Job {
    shared: Arc<Mutex<Shared>>,
}

impl serde::Serialize for Job {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let sh = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let lost = !sh.done && !sh.cancelled;
        (&sh.events, sh.cancelled, sh.done || lost, lost).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Job {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (mut events, cancelled, done, lost): (VecDeque<Event>, bool, bool, bool) = serde::Deserialize::deserialize(d)?;
        if lost {
            events.push_back(Event::Failed(Failure { code: ERR_CONNECTION_LOST, text: failure_text(ERR_CONNECTION_LOST).to_string(), url: String::new() }));
        }
        Ok(Job { shared: Arc::new(Mutex::new(Shared { events, cancelled, done })) })
    }
}

pub fn failure_text(code: i32) -> &'static str {
    match code {
        ERR_CANCELLED => "cancelled",
        ERR_BAD_URL => "bad URL",
        ERR_TIMED_OUT => "The request timed out.",
        ERR_UNSUPPORTED_URL => "unsupported URL",
        ERR_CANNOT_FIND_HOST => "A server with the specified hostname could not be found.",
        ERR_CANNOT_CONNECT => "Could not connect to the server.",
        ERR_CONNECTION_LOST => "The network connection was lost.",
        ERR_TOO_MANY_REDIRECTS => "too many HTTP redirects",
        ERR_NOT_CONNECTED => "The Internet connection appears to be offline.",
        ERR_BAD_RESPONSE => "The operation couldn\u{2019}t be completed. (NSURLErrorDomain error -1011.)",
        ERR_SECURE_FAILED => "An SSL error has occurred and a secure connection to the server cannot be made.",
        ERR_CERT_UNTRUSTED => "The certificate for this server is invalid.",
        _ => "unknown error",
    }
}

fn failure(code: i32, url: &str) -> Failure {
    Failure { code, text: failure_text(code).to_string(), url: url.to_string() }
}

fn io_code(e: &std::io::Error) -> i32 {
    if matches!(e.raw_os_error(), Some(11001) | Some(11002) | Some(11004) | Some(-2) | Some(-5)) {
        return ERR_CANNOT_FIND_HOST;
    }
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => ERR_TIMED_OUT,
        ErrorKind::ConnectionRefused => ERR_CANNOT_CONNECT,
        ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable | ErrorKind::AddrNotAvailable => ERR_CANNOT_CONNECT,
        ErrorKind::NetworkDown => ERR_NOT_CONNECTED,
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => ERR_CONNECTION_LOST,
        ErrorKind::InvalidData => {
            if e.to_string().to_ascii_lowercase().contains("certificate") {
                ERR_CERT_UNTRUSTED
            } else {
                ERR_SECURE_FAILED
            }
        }
        _ => ERR_CONNECTION_LOST,
    }
}

fn error_code(e: &ureq::Error) -> i32 {
    match e {
        ureq::Error::HostNotFound => ERR_CANNOT_FIND_HOST,
        ureq::Error::Timeout(_) => ERR_TIMED_OUT,
        ureq::Error::ConnectionFailed => ERR_CANNOT_CONNECT,
        ureq::Error::Io(io) => io_code(io),
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => ERR_BAD_URL,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => ERR_TOO_MANY_REDIRECTS,
        ureq::Error::Rustls(rustls::Error::InvalidCertificate(_)) => ERR_CERT_UNTRUSTED,
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => ERR_SECURE_FAILED,
        ureq::Error::Protocol(_) => ERR_BAD_RESPONSE,
        _ => ERR_UNKNOWN,
    }
}

pub fn canonical_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut upper = true;
    for c in name.chars() {
        if upper {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        upper = c == '-';
    }
    out
}

fn collect_headers(h: &ureq::http::HeaderMap) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (k, v) in h.iter() {
        let name = canonical_name(k.as_str());
        let value = String::from_utf8_lossy(v.as_bytes()).into_owned();
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, existing)) => {
                existing.push_str(", ");
                existing.push_str(&value);
            }
            None => out.push((name, value)),
        }
    }
    out
}

fn header<'a>(list: &'a [(String, String)], name: &str) -> Option<&'a str> {
    list.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

pub fn content_length(list: &[(String, String)]) -> i64 {
    header(list, "Content-Length").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(-1)
}

fn agent(timeout: f64, verify: bool) -> ureq::Agent {
    let t = if timeout.is_finite() && timeout > 0.0 { Duration::from_secs_f64(timeout.min(3600.0)) } else { Duration::from_secs(60) };
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).disable_verification(!verify).build();
    let cfg = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .allow_non_standard_methods(true)
        .timeout_resolve(Some(t))
        .timeout_connect(Some(t))
        .timeout_send_request(Some(t))
        .timeout_recv_response(Some(t))
        .timeout_per_read(Some(t))
        .tls_config(tls)
        .user_agent(ureq::config::AutoHeaderValue::None)
        .build();
    cfg.into()
}

fn cookie_pairs(set_cookie: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in set_cookie.split(',') {
        let first = part.split(';').next().unwrap_or("");
        if let Some((k, v)) = first.split_once('=') {
            let k = k.trim();
            if !k.is_empty() && !k.contains(' ') {
                out.push((k.to_string(), v.trim().to_string()));
            }
        }
    }
    out
}

fn merge_cookie(header_value: &str, jar: &[(String, String)]) -> String {
    let mut pairs: Vec<(String, String)> = header_value
        .split(';')
        .filter_map(|p| p.split_once('=').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())))
        .collect();
    for (k, v) in jar {
        match pairs.iter_mut().find(|(n, _)| n == k) {
            Some(p) => p.1 = v.clone(),
            None => pairs.push((k.clone(), v.clone())),
        }
    }
    pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
}

impl Job {
    pub fn start(req: Request) -> Job {
        let job = Job { shared: Arc::new(Mutex::new(Shared::default())) };
        let worker = job.clone();
        let spawned = std::thread::Builder::new().name("appemulon-http".into()).spawn(move || worker.run(req.clone()));
        if spawned.is_err() {
            job.push(Event::Failed(failure(ERR_UNKNOWN, "")));
            job.finish();
        }
        job
    }

    fn push(&self, e: Event) {
        if let Ok(mut s) = self.shared.lock() {
            s.events.push_back(e);
        }
    }

    fn finish(&self) {
        if let Ok(mut s) = self.shared.lock() {
            s.done = true;
        }
    }

    fn cancelled(&self) -> bool {
        self.shared.lock().map(|s| s.cancelled).unwrap_or(true)
    }

    pub fn cancel(&self) {
        if let Ok(mut s) = self.shared.lock() {
            s.cancelled = true;
            s.events.clear();
        }
    }

    pub fn has_events(&self) -> bool {
        self.shared.lock().map(|s| !s.events.is_empty()).unwrap_or(false)
    }

    pub fn finished(&self) -> bool {
        self.shared.lock().map(|s| s.done && s.events.is_empty()).unwrap_or(true)
    }

    pub fn complete(&self) -> bool {
        self.shared.lock().map(|s| s.done).unwrap_or(true)
    }

    pub fn failed(f: Failure) -> Job {
        let job = Job { shared: Arc::new(Mutex::new(Shared::default())) };
        job.push(Event::Failed(f));
        job.finish();
        job
    }

    pub fn take_more_data(&self, into: &mut Vec<u8>, limit: usize) {
        let Ok(mut s) = self.shared.lock() else { return };
        while into.len() < limit {
            match s.events.front() {
                Some(Event::Data(_)) => {
                    if let Some(Event::Data(d)) = s.events.pop_front() {
                        into.extend_from_slice(&d);
                    }
                }
                _ => break,
            }
        }
    }

    pub fn take(&self) -> Option<Event> {
        self.shared.lock().ok().and_then(|mut s| s.events.pop_front())
    }

    fn run(&self, req: Request) {
        self.exchange(req);
        self.finish();
    }

    fn exchange(&self, req: Request) {
        let agent = agent(req.timeout, req.verify);
        let mut url = req.url.clone();
        let mut method = req.method.to_ascii_uppercase();
        let mut body = req.body.clone();
        let origin = host_of(&url);
        let mut jar: Vec<(String, String)> = Vec::new();
        let mut hops = 0;
        loop {
            if self.cancelled() {
                return;
            }
            let same_origin = host_of(&url) == origin;
            let mut b = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
            let mut has_cookie = false;
            let mut has_agent = false;
            for (k, v) in &req.headers {
                if k.eq_ignore_ascii_case("Content-Length") || k.eq_ignore_ascii_case("Host") {
                    continue;
                }
                if k.eq_ignore_ascii_case("Cookie") {
                    if !same_origin {
                        continue;
                    }
                    has_cookie = true;
                    b = b.header(k.as_str(), merge_cookie(v, &jar));
                    continue;
                }
                if k.eq_ignore_ascii_case("User-Agent") {
                    has_agent = true;
                }
                if (k.eq_ignore_ascii_case("Content-Type") || k.eq_ignore_ascii_case("Content-Encoding")) && body.is_empty() && hops > 0 {
                    continue;
                }
                b = b.header(k.as_str(), v.as_str());
            }
            if !has_cookie && !jar.is_empty() && same_origin {
                b = b.header("Cookie", merge_cookie("", &jar));
            }
            if !has_agent {
                b = b.header("User-Agent", req.user_agent.as_str());
            }
            if !req.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Accept-Language")) {
                b = b.header("Accept-Language", "en-us");
            }
            if !req.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Accept")) {
                b = b.header("Accept", "*/*");
            }
            let request = match b.body(body.clone()) {
                Ok(r) => r,
                Err(_) => {
                    self.push(Event::Failed(failure(ERR_BAD_URL, &url)));
                    return;
                }
            };
            let mut resp = match agent.run(request) {
                Ok(r) => r,
                Err(e) => {
                    self.push(Event::Failed(failure(error_code(&e), &url)));
                    return;
                }
            };
            let status = resp.status().as_u16();
            let headers = collect_headers(resp.headers());
            let location = header(&headers, "Location").map(|s| s.to_string());
            if let Some(c) = header(&headers, "Set-Cookie") {
                for (k, v) in cookie_pairs(c) {
                    match jar.iter_mut().find(|(n, _)| *n == k) {
                        Some(p) => p.1 = v,
                        None => jar.push((k, v)),
                    }
                }
            }
            let redirect = req.follow_redirects && matches!(status, 301 | 302 | 303 | 307 | 308) && location.is_some();
            if redirect {
                let target = location.as_deref().and_then(|l| url::Url::parse(&url).ok().and_then(|base| base.join(l).ok())).map(|u| u.to_string());
                let Some(target) = target else {
                    self.push(Event::Failed(failure(ERR_BAD_RESPONSE, &url)));
                    return;
                };
                hops += 1;
                if hops > MAX_HOPS {
                    self.push(Event::Failed(failure(ERR_TOO_MANY_REDIRECTS, &url)));
                    return;
                }
                if status == 303 || ((status == 301 || status == 302) && method == "POST") {
                    if method != "HEAD" {
                        method = "GET".into();
                    }
                    body.clear();
                }
                let length = content_length(&headers);
                self.push(Event::Redirect { head: Head { url: url.clone(), status, headers, length }, to: target.clone() });
                url = target;
                continue;
            }
            let length = content_length(&headers);
            self.push(Event::Response(Head { url: url.clone(), status, headers, length }));
            if method == "HEAD" {
                self.push(Event::Finished);
                return;
            }
            let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
            let mut buf = vec![0u8; CHUNK];
            loop {
                if self.cancelled() {
                    return;
                }
                match reader.read(&mut buf) {
                    Ok(0) => {
                        self.push(Event::Finished);
                        return;
                    }
                    Ok(n) => self.push(Event::Data(buf[..n].to_vec())),
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => {
                        let code = match e.get_ref().and_then(|x| x.downcast_ref::<ureq::Error>()) {
                            Some(u) => error_code(u),
                            None => io_code(&e),
                        };
                        self.push(Event::Failed(failure(code, &url)));
                        return;
                    }
                }
            }
        }
    }
}

pub fn user_agent(m: &crate::Machine) -> String {
    let name = m.bundle.string("CFBundleExecutable").or_else(|| m.bundle.string("CFBundleName")).unwrap_or("App").to_string();
    let version = m.bundle.string("CFBundleVersion").unwrap_or("1.0").to_string();
    let name: String = name.chars().map(|c| if c.is_ascii_graphic() { c } else { '%' }).collect();
    format!("{name}/{version} CFNetwork/548.1.4 Darwin/11.0.0")
}

pub struct Fetched {
    pub head: Option<Head>,
    pub body: Vec<u8>,
    pub error: Option<Failure>,
    pub redirects: Vec<Head>,
}

pub fn drain(job: &Job) -> Fetched {
    let mut out = Fetched { head: None, body: Vec::new(), error: None, redirects: Vec::new() };
    while let Some(e) = job.take() {
        match e {
            Event::Redirect { head, .. } => out.redirects.push(head),
            Event::Response(h) => out.head = Some(h),
            Event::Data(d) => out.body.extend_from_slice(&d),
            Event::Finished => {}
            Event::Failed(f) => out.error = Some(f),
        }
    }
    out
}

pub fn fetch(m: &mut crate::Machine, req: Request) -> Option<Fetched> {
    let tid = crate::thread::current_id(m);
    let job = match m.fw.net.sync_fetches.get(&tid) {
        Some(j) => j.clone(),
        None => {
            let j = Job::start(req);
            m.fw.net.sync_fetches.insert(tid, j.clone());
            j
        }
    };
    let watched = job.clone();
    match super::wait(m, "a synchronous URL request", None, move |_| watched.complete()) {
        super::Wait::Blocked => None,
        super::Wait::Ready | super::Wait::TimedOut => {
            m.fw.net.sync_fetches.remove(&tid);
            Some(drain(&job))
        }
    }
}

pub fn simple_get(m: &crate::Machine, url: &str) -> Request {
    Request { url: url.to_string(), method: "GET".into(), headers: Vec::new(), body: Vec::new(), timeout: 60.0, user_agent: user_agent(m), follow_redirects: true, verify: true }
}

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
pub const ERR_USER_CANCELLED_AUTH: i32 = -1012;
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
    pub ask_trust: bool,
    pub ask_auth: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Failure {
    pub code: i32,
    pub text: String,
    pub url: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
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
    Challenge(Auth),
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Scheme {
    Basic,
    Digest,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Auth {
    Trust { host: String, port: u16, chain: Vec<Vec<u8>> },
    Http { host: String, port: u16, protocol: String, realm: Option<String>, scheme: Scheme, failures: u32, head: Head },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Answer {
    Credential { user: String, password: String },
    Trust,
    Plain,
    Cancel,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shared {
    events: VecDeque<Event>,
    cancelled: bool,
    done: bool,
    answer: Option<Answer>,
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
        Ok(Job { shared: Arc::new(Mutex::new(Shared { events, cancelled, done, answer: None })) })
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
        ERR_USER_CANCELLED_AUTH => "The operation couldn\u{2019}t be completed. (NSURLErrorDomain error -1012.)",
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

fn timeout_of(timeout: f64) -> Duration {
    if timeout.is_finite() && timeout > 0.0 {
        Duration::from_secs_f64(timeout.min(3600.0))
    } else {
        Duration::from_secs(60)
    }
}

fn secure_target(url: &str) -> Option<(String, u16)> {
    let u = url::Url::parse(url).ok()?;
    if u.scheme() != "https" {
        return None;
    }
    Some((u.host_str()?.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase(), u.port_or_known_default()?))
}

#[derive(Debug)]
struct Capture {
    inner: std::sync::Arc<dyn rustls::client::danger::ServerCertVerifier>,
    chain: Arc<Mutex<Option<Vec<Vec<u8>>>>>,
}

impl rustls::client::danger::ServerCertVerifier for Capture {
    fn verify_server_cert(
        &self,
        end: &rustls::pki_types::CertificateDer<'_>,
        inter: &[rustls::pki_types::CertificateDer<'_>],
        name: &rustls::pki_types::ServerName<'_>,
        ocsp: &[u8],
        now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let mut all = vec![end.to_vec()];
        all.extend(inter.iter().map(|c| c.to_vec()));
        *self.chain.lock().unwrap_or_else(|e| e.into_inner()) = Some(all);
        self.inner.verify_server_cert(end, inter, name, ocsp, now)
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &rustls::pki_types::CertificateDer<'_>, dss: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &rustls::pki_types::CertificateDer<'_>, dss: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

fn peer_chain(host: &str, port: u16, timeout: Duration) -> Option<Vec<Vec<u8>>> {
    use std::net::ToSocketAddrs;
    let addr = (host, port).to_socket_addrs().ok()?.next()?;
    let mut tcp = std::net::TcpStream::connect_timeout(&addr, timeout).ok()?;
    tcp.set_read_timeout(Some(timeout)).ok()?;
    tcp.set_write_timeout(Some(timeout)).ok()?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = super::link::TlsCfg { verify: false, check_name: false, peer: None };
    let chain = Arc::new(Mutex::new(None));
    let verifier = Arc::new(Capture { inner: super::link::server_verifier(&cfg, provider.clone()).ok()?, chain: chain.clone() });
    let config = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().ok()?.dangerous().with_custom_certificate_verifier(verifier).with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).ok()?;
    let mut conn = rustls::ClientConnection::new(Arc::new(config), name).ok()?;
    while conn.is_handshaking() && chain.lock().map(|c| c.is_none()).unwrap_or(false) {
        conn.complete_io(&mut tcp).ok()?;
    }
    let captured = chain.lock().ok()?.take();
    captured
}

pub struct Challenge {
    pub scheme: Scheme,
    pub params: Vec<(String, String)>,
}

impl Challenge {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub fn authorization(&self, user: &str, password: &str, method: &str, uri: &str, count: u32, cnonce: &str) -> String {
        if self.scheme == Scheme::Basic {
            return format!("Basic {}", crate::frameworks::cfhttp::base64(format!("{user}:{password}").as_bytes()));
        }
        let md5 = |s: &str| {
            use md5::Digest;
            md5::Md5::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        let realm = self.param("realm").unwrap_or("");
        let nonce = self.param("nonce").unwrap_or("");
        let sess = self.param("algorithm").is_some_and(|a| a.eq_ignore_ascii_case("MD5-sess"));
        let mut ha1 = md5(&format!("{user}:{realm}:{password}"));
        if sess {
            ha1 = md5(&format!("{ha1}:{nonce}:{cnonce}"));
        }
        let ha2 = md5(&format!("{method}:{uri}"));
        let qop = self.param("qop").is_some_and(|q| q.split(',').any(|x| x.trim().eq_ignore_ascii_case("auth")));
        let nc = format!("{count:08x}");
        let response = if qop { md5(&format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}")) } else { md5(&format!("{ha1}:{nonce}:{ha2}")) };
        let mut out = format!("Digest username=\"{user}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\", response=\"{response}\"");
        if let Some(a) = self.param("algorithm") {
            out.push_str(&format!(", algorithm={a}"));
        }
        if let Some(o) = self.param("opaque") {
            out.push_str(&format!(", opaque=\"{o}\""));
        }
        if qop {
            out.push_str(&format!(", qop=auth, nc={nc}, cnonce=\"{cnonce}\""));
        }
        out
    }
}

pub fn parse_challenges(v: &str) -> Vec<(String, Vec<(String, String)>)> {
    let b: Vec<char> = v.chars().collect();
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let mut i = 0;
    let token = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && !b[*i].is_whitespace() && b[*i] != ',' && b[*i] != '=' {
            *i += 1;
        }
        b[start..*i].iter().collect::<String>()
    };
    while i < b.len() {
        while i < b.len() && (b[i].is_whitespace() || b[i] == ',') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let t = token(&mut i);
        let mut j = i;
        while j < b.len() && b[j].is_whitespace() {
            j += 1;
        }
        if j < b.len() && b[j] == '=' && !out.is_empty() {
            i = j + 1;
            while i < b.len() && b[i].is_whitespace() {
                i += 1;
            }
            let mut value = String::new();
            if i < b.len() && b[i] == '"' {
                i += 1;
                while i < b.len() && b[i] != '"' {
                    if b[i] == '\\' && i + 1 < b.len() {
                        i += 1;
                    }
                    value.push(b[i]);
                    i += 1;
                }
                i += 1;
            } else {
                while i < b.len() && b[i] != ',' && !b[i].is_whitespace() {
                    value.push(b[i]);
                    i += 1;
                }
            }
            if let Some(last) = out.last_mut() {
                last.1.push((t, value));
            }
        } else if t.is_empty() {
            i += 1;
        } else {
            out.push((t, Vec::new()));
        }
    }
    out
}

pub fn pick_challenge(v: &str) -> Option<Challenge> {
    let all = parse_challenges(v);
    let digest = all.iter().find(|(s, p)| {
        s.eq_ignore_ascii_case("Digest") && p.iter().find(|(k, _)| k.eq_ignore_ascii_case("algorithm")).is_none_or(|(_, a)| a.eq_ignore_ascii_case("MD5") || a.eq_ignore_ascii_case("MD5-sess"))
    });
    if let Some((_, params)) = digest {
        return Some(Challenge { scheme: Scheme::Digest, params: params.clone() });
    }
    all.iter().find(|(s, _)| s.eq_ignore_ascii_case("Basic")).map(|(_, params)| Challenge { scheme: Scheme::Basic, params: params.clone() })
}

fn request_uri(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => match u.query() {
            Some(q) => format!("{}?{q}", u.path()),
            None => u.path().to_string(),
        },
        Err(_) => "/".into(),
    }
}

fn cnonce() -> String {
    let mut b = [0u8; 8];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn agent(timeout: f64, verify: bool) -> ureq::Agent {
    let t = timeout_of(timeout);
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
        Job::completed(vec![Event::Failed(f)])
    }

    pub fn completed(events: Vec<Event>) -> Job {
        let job = Job { shared: Arc::new(Mutex::new(Shared::default())) };
        for e in events {
            job.push(e);
        }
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

    pub fn answer(&self, a: Answer) {
        if let Ok(mut s) = self.shared.lock() {
            s.answer = Some(a);
        }
    }

    fn ask(&self, auth: Auth) -> Option<Answer> {
        if let Ok(mut s) = self.shared.lock() {
            s.answer = None;
            s.events.push_back(Event::Challenge(auth));
        }
        loop {
            match self.shared.lock() {
                Ok(mut s) => {
                    if s.cancelled {
                        return None;
                    }
                    if let Some(a) = s.answer.take() {
                        return Some(a);
                    }
                }
                Err(_) => return None,
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    fn check_trust(&self, req: &Request, url: &str, asked: &mut Vec<(String, u16)>, accepted: &mut Vec<(String, u16)>) -> Result<(), ()> {
        let Some((host, port)) = secure_target(url) else { return Ok(()) };
        if !req.ask_trust || asked.contains(&(host.clone(), port)) {
            return Ok(());
        }
        asked.push((host.clone(), port));
        let Some(chain) = peer_chain(&host, port, timeout_of(req.timeout)) else { return Ok(()) };
        match self.ask(Auth::Trust { host: host.clone(), port, chain }) {
            None => Err(()),
            Some(Answer::Cancel) => {
                self.push(Event::Failed(failure(ERR_USER_CANCELLED_AUTH, url)));
                Err(())
            }
            Some(Answer::Trust) => {
                accepted.push((host, port));
                Ok(())
            }
            Some(_) => Ok(()),
        }
    }

    fn run(&self, req: Request) {
        self.exchange(req);
        self.finish();
    }

    fn exchange(&self, req: Request) {
        let mut url = req.url.clone();
        let mut method = req.method.to_ascii_uppercase();
        let mut body = req.body.clone();
        let origin = host_of(&url);
        let mut jar: Vec<(String, String)> = Vec::new();
        let mut hops = 0;
        let mut asked = Vec::new();
        let mut accepted = Vec::new();
        let mut authorization: Option<String> = None;
        let mut failures = 0u32;
        let mut digest_count = 0u32;
        loop {
            if self.cancelled() {
                return;
            }
            if self.check_trust(&req, &url, &mut asked, &mut accepted).is_err() {
                return;
            }
            let trusted = secure_target(&url).is_some_and(|t| accepted.contains(&t));
            let agent = agent(req.timeout, req.verify && !trusted);
            let same_origin = host_of(&url) == origin;
            let mut b = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
            let mut has_cookie = false;
            let mut has_agent = false;
            for (k, v) in &req.headers {
                if k.eq_ignore_ascii_case("Content-Length") || k.eq_ignore_ascii_case("Host") || (authorization.is_some() && k.eq_ignore_ascii_case("Authorization")) {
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
            if let Some(a) = &authorization {
                b = b.header("Authorization", a.as_str());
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
            if status == 401 && req.ask_auth {
                if let Some(c) = header(&headers, "WWW-Authenticate").and_then(pick_challenge) {
                    let parsed = url::Url::parse(&url).ok();
                    let host = parsed.as_ref().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_default();
                    let port = parsed.as_ref().and_then(|u| u.port_or_known_default()).unwrap_or(80);
                    let protocol = parsed.as_ref().map(|u| u.scheme().to_string()).unwrap_or_default();
                    let head = Head { url: url.clone(), status, headers: headers.clone(), length: content_length(&headers) };
                    let auth = Auth::Http { host, port, protocol, realm: c.param("realm").map(|s| s.to_string()), scheme: c.scheme, failures, head };
                    match self.ask(auth) {
                        None => return,
                        Some(Answer::Cancel) => {
                            self.push(Event::Failed(failure(ERR_USER_CANCELLED_AUTH, &url)));
                            return;
                        }
                        Some(Answer::Credential { user, password }) => {
                            digest_count += 1;
                            let cnonce = cnonce();
                            authorization = Some(c.authorization(&user, &password, &method, &request_uri(&url), digest_count, &cnonce));
                            failures += 1;
                            continue;
                        }
                        Some(_) => {}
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
                if host_of(&target) != host_of(&url) {
                    authorization = None;
                }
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
            Event::Finished | Event::Challenge(_) => {}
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
    Request { url: url.to_string(), method: "GET".into(), headers: Vec::new(), body: Vec::new(), timeout: 60.0, user_agent: user_agent(m), follow_redirects: true, verify: true, ask_trust: false, ask_auth: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn parses_several_challenges() {
        let all = parse_challenges("Basic realm=\"a, b\", Digest realm=\"r\", nonce=\"n\", qop=\"auth,auth-int\", Negotiate");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].0, "Basic");
        assert_eq!(all[0].1, vec![("realm".to_string(), "a, b".to_string())]);
        assert_eq!(all[1].1.len(), 3);
        assert_eq!(all[2].0, "Negotiate");
        let c = pick_challenge("Basic realm=\"x\", Digest realm=\"r\", nonce=\"n\"").expect("challenge");
        assert_eq!(c.scheme, Scheme::Digest);
        assert_eq!(pick_challenge("NTLM").map(|c| c.scheme), None);
    }

    #[test]
    fn digest_matches_rfc2617() {
        let c = pick_challenge("Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"").expect("challenge");
        let h = c.authorization("Mufasa", "Circle Of Life", "GET", "/dir/index.html", 1, "0a4f113b");
        assert!(h.contains("response=\"6629fae49393a05397450978507c4ef1\""), "{h}");
        assert!(h.contains("nc=00000001"));
        let b = pick_challenge("Basic realm=\"x\"").expect("basic");
        assert_eq!(b.authorization("Aladdin", "open sesame", "GET", "/", 1, ""), "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==");
    }

    fn serve(listener: TcpListener) -> Vec<String> {
        let mut seen = Vec::new();
        for _ in 0..2 {
            let Ok((s, _)) = listener.accept() else { break };
            let mut r = BufReader::new(s.try_clone().expect("clone"));
            let mut auth = String::new();
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if line.to_ascii_lowercase().starts_with("authorization:") {
                    auth = line[14..].trim().to_string();
                }
            }
            let mut s = s;
            let reply = if auth.is_empty() {
                "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"zone\"\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndeny"
            } else {
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            };
            let _ = s.write_all(reply.as_bytes());
            seen.push(auth);
        }
        seen
    }

    fn wait_event(job: &Job) -> Event {
        let start = std::time::Instant::now();
        loop {
            if let Some(e) = job.take() {
                return e;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "no event");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn local_request(port: u16) -> Request {
        Request { url: format!("http://127.0.0.1:{port}/x"), method: "GET".into(), headers: Vec::new(), body: Vec::new(), timeout: 10.0, user_agent: "t".into(), follow_redirects: true, verify: true, ask_trust: false, ask_auth: true }
    }

    #[test]
    fn basic_challenge_retries_with_credential() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = std::thread::spawn(move || serve(listener));
        let job = Job::start(local_request(port));
        match wait_event(&job) {
            Event::Challenge(Auth::Http { realm, scheme, failures, head, port: p, .. }) => {
                assert_eq!(realm.as_deref(), Some("zone"));
                assert_eq!(scheme, Scheme::Basic);
                assert_eq!(failures, 0);
                assert_eq!(head.status, 401);
                assert_eq!(p, port);
            }
            _ => panic!("expected a challenge"),
        }
        job.answer(Answer::Credential { user: "Aladdin".into(), password: "open sesame".into() });
        match wait_event(&job) {
            Event::Response(h) => assert_eq!(h.status, 200),
            _ => panic!("expected the response"),
        }
        let seen = server.join().expect("server");
        assert_eq!(seen, vec![String::new(), "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==".to_string()]);
    }

    #[test]
    fn plain_and_cancelled_challenges() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || serve(listener));
        let job = Job::start(local_request(port));
        assert!(matches!(wait_event(&job), Event::Challenge(_)));
        job.answer(Answer::Plain);
        match wait_event(&job) {
            Event::Response(h) => assert_eq!(h.status, 401),
            _ => panic!("expected the 401 response"),
        }
        let job = Job::start(local_request(port));
        assert!(matches!(wait_event(&job), Event::Challenge(_)));
        job.answer(Answer::Cancel);
        match wait_event(&job) {
            Event::Failed(f) => assert_eq!(f.code, ERR_USER_CANCELLED_AUTH),
            _ => panic!("expected a failure"),
        }
    }
}

use super::sock::{errno_of, Conn, HostSock};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const DOMAIN_POSIX: i32 = 1;
pub const DOMAIN_SSL: i32 = 3;
pub const DOMAIN_NETDB: i32 = 12;
const EAI_NONAME: i32 = 8;
const EBADF: i32 = 9;
const ENOBUFS: i32 = 55;
const ENOTCONN: i32 = 57;
const ETIMEDOUT: i32 = 60;
const ECANCELED: i32 = 89;
const ERR_SSL_PROTOCOL: i32 = -9800;
const ERR_SSL_CLOSED_ABORT: i32 = -9806;
const ERR_SSL_CERT: i32 = -9807;
const CONNECT_LIMIT: Duration = Duration::from_secs(75);
const OUT_LIMIT: usize = 256 * 1024;
const IN_LIMIT: usize = 4 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(3);

#[derive(Clone)]
pub struct TlsCfg {
    pub verify: bool,
    pub check_name: bool,
    pub peer: Option<String>,
}

pub enum Target {
    Host(String, u16),
    Sock(HostSock),
}

#[derive(Default)]
struct Inner {
    target: Option<Target>,
    host: Option<String>,
    tls: Option<TlsCfg>,
    started: bool,
    open: bool,
    handshaking: bool,
    inbuf: VecDeque<u8>,
    outbuf: Vec<u8>,
    eof: bool,
    error: Option<(i32, i32)>,
    closing: bool,
    users: u32,
    stream: Option<TcpStream>,
    queued: u64,
    written: u64,
    shutdown_write: bool,
    write_closed: bool,
}

#[derive(Clone)]
pub struct Link {
    inner: Arc<Mutex<Inner>>,
}

impl Link {
    pub fn new(target: Target) -> Link {
        let host = match &target {
            Target::Host(h, _) => Some(h.clone()),
            Target::Sock(_) => None,
        };
        Link { inner: Arc::new(Mutex::new(Inner { target: Some(target), host, ..Inner::default() })) }
    }

    pub fn lost() -> Link {
        Link { inner: Arc::new(Mutex::new(Inner { started: true, error: Some((DOMAIN_POSIX, ENOTCONN)), ..Inner::default() })) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_tls(&self, cfg: TlsCfg) {
        let mut i = self.lock();
        if i.open && i.error.is_none() {
            i.handshaking = true;
        }
        i.tls = Some(cfg);
    }

    pub fn tls_enabled(&self) -> bool {
        self.lock().tls.is_some()
    }

    pub fn acquire(&self) {
        let target = {
            let mut i = self.lock();
            i.users += 1;
            if i.started {
                return;
            }
            i.started = true;
            i.target.take()
        };
        let Some(target) = target else {
            self.fail((DOMAIN_POSIX, EBADF));
            return;
        };
        let worker = self.clone();
        let spawned = std::thread::Builder::new().name("appemulon-cfstream".into()).spawn(move || worker.run(target));
        if spawned.is_err() {
            self.fail((DOMAIN_POSIX, ENOBUFS));
        }
    }

    pub fn release(&self) {
        let mut i = self.lock();
        i.users = i.users.saturating_sub(1);
        if i.users == 0 {
            i.closing = true;
        }
    }

    pub fn users(&self) -> u32 {
        self.lock().users
    }

    pub fn is_open(&self) -> bool {
        let i = self.lock();
        i.open && !i.handshaking
    }

    pub fn error(&self) -> Option<(i32, i32)> {
        self.lock().error
    }

    pub fn available(&self) -> usize {
        self.lock().inbuf.len()
    }

    pub fn eof(&self) -> bool {
        self.lock().eof
    }

    pub fn queued(&self) -> u64 {
        self.lock().queued
    }

    pub fn written(&self) -> u64 {
        self.lock().written
    }

    pub fn shutdown_write(&self) {
        self.lock().shutdown_write = true;
    }

    pub fn write_closed(&self) -> bool {
        self.lock().write_closed
    }

    pub fn at_end(&self) -> bool {
        let i = self.lock();
        i.eof && i.inbuf.is_empty()
    }

    pub fn readable(&self) -> bool {
        let i = self.lock();
        !i.inbuf.is_empty() || i.eof || i.error.is_some() || i.closing
    }

    pub fn read(&self, max: usize) -> Vec<u8> {
        let mut i = self.lock();
        let n = max.min(i.inbuf.len());
        i.inbuf.drain(..n).collect()
    }

    pub fn can_write(&self) -> bool {
        let i = self.lock();
        i.open && !i.handshaking && i.error.is_none() && !i.closing && i.outbuf.len() < OUT_LIMIT
    }

    pub fn write_settled(&self) -> bool {
        let i = self.lock();
        i.error.is_some() || i.closing || (i.open && !i.handshaking && i.outbuf.len() < OUT_LIMIT)
    }

    pub fn write(&self, data: &[u8]) -> usize {
        let mut i = self.lock();
        if !i.open || i.handshaking || i.error.is_some() || i.closing {
            return 0;
        }
        if i.shutdown_write {
            return 0;
        }
        let n = data.len().min(OUT_LIMIT.saturating_sub(i.outbuf.len()));
        i.outbuf.extend_from_slice(&data[..n]);
        i.queued += n as u64;
        n
    }

    pub fn connected_stream(&self) -> Option<TcpStream> {
        let i = self.lock();
        i.stream.as_ref().and_then(|s| s.try_clone().ok())
    }

    fn closing(&self) -> bool {
        self.lock().closing
    }

    fn fail(&self, e: (i32, i32)) {
        let mut i = self.lock();
        if i.error.is_none() {
            i.error = Some(e);
        }
        i.handshaking = false;
    }

    fn run(&self, target: Target) {
        let s = match connect(self, target) {
            Ok(s) => s,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        if let Err(e) = s.set_nonblocking(true) {
            self.fail((DOMAIN_POSIX, errno_of(&e)));
            return;
        }
        {
            let mut i = self.lock();
            i.stream = s.try_clone().ok();
            i.handshaking = i.tls.is_some();
            i.open = true;
        }
        if let Err(e) = self.pump(s) {
            self.fail(e);
        }
    }

    fn pump(&self, mut s: TcpStream) -> Result<(), (i32, i32)> {
        let mut tls: Option<ClientConnection> = None;
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut read_done = false;
        loop {
            let (closing, want_tls, room, host) = {
                let mut i = self.lock();
                let mut more = std::mem::take(&mut i.outbuf);
                pending.append(&mut more);
                (i.closing, if tls.is_none() { i.tls.clone() } else { None }, i.inbuf.len() < IN_LIMIT, i.host.clone())
            };
            if closing {
                if let Some(c) = tls.as_mut() {
                    c.send_close_notify();
                    let _ = flush_tls(c, &mut s);
                }
                let _ = s.shutdown(Shutdown::Both);
                return Ok(());
            }
            if let Some(cfg) = want_tls {
                if pending.is_empty() {
                    self.lock().handshaking = true;
                    let c = handshake(self, &mut s, &cfg, host)?;
                    tls = Some(c);
                    self.lock().handshaking = false;
                    continue;
                }
            }
            let mut progressed = false;
            match tls.as_mut() {
                None => {
                    if !pending.is_empty() {
                        match (&s).write(&pending) {
                            Ok(n) => {
                                pending.drain(..n);
                                self.lock().written += n as u64;
                                progressed = true;
                            }
                            Err(e) if quiet(&e) => {}
                            Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
                        }
                    }
                }
                Some(c) => {
                    if !pending.is_empty() {
                        let n = c.writer().write(&pending).map_err(|e| (DOMAIN_POSIX, errno_of(&e)))?;
                        pending.drain(..n);
                        self.lock().written += n as u64;
                        progressed = n > 0;
                    }
                    flush_tls(c, &mut s).map_err(|e| (DOMAIN_POSIX, errno_of(&e)))?;
                }
            }
            if pending.is_empty() {
                let close = {
                    let i = self.lock();
                    i.shutdown_write && !i.write_closed && i.outbuf.is_empty()
                };
                if close {
                    match tls.as_mut() {
                        Some(c) => {
                            c.send_close_notify();
                            flush_tls(c, &mut s).map_err(|e| (DOMAIN_POSIX, errno_of(&e)))?;
                        }
                        None => s.shutdown(Shutdown::Write).map_err(|e| (DOMAIN_POSIX, errno_of(&e)))?,
                    }
                    self.lock().write_closed = true;
                    progressed = true;
                }
            }
            if !read_done && room {
                match tls.as_mut() {
                    None => match (&s).read(&mut buf) {
                        Ok(0) => {
                            read_done = true;
                            self.lock().eof = true;
                        }
                        Ok(n) => {
                            self.lock().inbuf.extend(&buf[..n]);
                            progressed = true;
                        }
                        Err(e) if quiet(&e) => {}
                        Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
                    },
                    Some(c) => {
                        if self.drain_plain(c, &mut buf)? {
                            read_done = true;
                        } else {
                            match c.read_tls(&mut s) {
                                Ok(0) => {
                                    read_done = true;
                                    self.lock().eof = true;
                                }
                                Ok(_) => {
                                    c.process_new_packets().map_err(|e| tls_error(&e))?;
                                    if self.drain_plain(c, &mut buf)? {
                                        read_done = true;
                                    }
                                    progressed = true;
                                }
                                Err(e) if quiet(&e) => {}
                                Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
                            }
                        }
                    }
                }
            }
            if !progressed {
                std::thread::sleep(POLL);
            }
        }
    }

    fn drain_plain(&self, c: &mut ClientConnection, buf: &mut [u8]) -> Result<bool, (i32, i32)> {
        loop {
            match c.reader().read(buf) {
                Ok(0) => {
                    self.lock().eof = true;
                    return Ok(true);
                }
                Ok(n) => self.lock().inbuf.extend(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(false),
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => {
                    self.lock().eof = true;
                    return Ok(true);
                }
                Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
            }
        }
    }
}

fn quiet(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted)
}

fn connect(link: &Link, target: Target) -> Result<TcpStream, (i32, i32)> {
    match target {
        Target::Host(host, port) => {
            let addrs: Vec<SocketAddr> = (host.as_str(), port).to_socket_addrs().map_err(|_| (DOMAIN_NETDB, EAI_NONAME))?.collect();
            if addrs.is_empty() {
                return Err((DOMAIN_NETDB, EAI_NONAME));
            }
            let mut last = (DOMAIN_POSIX, ETIMEDOUT);
            for a in addrs {
                if link.closing() {
                    return Err((DOMAIN_POSIX, ECANCELED));
                }
                match TcpStream::connect_timeout(&a, CONNECT_LIMIT) {
                    Ok(s) => return Ok(s),
                    Err(e) => last = (DOMAIN_POSIX, errno_of(&e)),
                }
            }
            Err(last)
        }
        Target::Sock(h) => {
            let start = Instant::now();
            loop {
                {
                    let slot = h.slot.lock().map_err(|_| (DOMAIN_POSIX, EBADF))?;
                    match &slot.conn {
                        Conn::Tcp(t) => return t.try_clone().map_err(|e| (DOMAIN_POSIX, errno_of(&e))),
                        Conn::Connecting => {}
                        _ => return Err((DOMAIN_POSIX, if slot.error != 0 { slot.error } else { ENOTCONN })),
                    }
                }
                if link.closing() {
                    return Err((DOMAIN_POSIX, ECANCELED));
                }
                if start.elapsed() > CONNECT_LIMIT {
                    return Err((DOMAIN_POSIX, ETIMEDOUT));
                }
                std::thread::sleep(POLL);
            }
        }
    }
}

fn flush_tls(c: &mut ClientConnection, s: &mut TcpStream) -> io::Result<()> {
    while c.wants_write() {
        match c.write_tls(s) {
            Ok(_) => {}
            Err(e) if quiet(&e) => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn tls_error(e: &rustls::Error) -> (i32, i32) {
    match e {
        rustls::Error::InvalidCertificate(_) => (DOMAIN_SSL, ERR_SSL_CERT),
        _ => (DOMAIN_SSL, ERR_SSL_PROTOCOL),
    }
}

fn handshake(link: &Link, s: &mut TcpStream, cfg: &TlsCfg, host: Option<String>) -> Result<ClientConnection, (i32, i32)> {
    let config = client_config(cfg).map_err(|e| tls_error(&e))?;
    let name = cfg.peer.clone().filter(|p| !p.is_empty()).or(host).unwrap_or_default();
    let server = match ServerName::try_from(name) {
        Ok(n) => n,
        Err(_) => match s.peer_addr() {
            Ok(a) => ServerName::IpAddress(a.ip().into()),
            Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
        },
    };
    let mut c = ClientConnection::new(Arc::new(config), server).map_err(|e| tls_error(&e))?;
    let start = Instant::now();
    while c.is_handshaking() {
        if link.closing() {
            return Err((DOMAIN_POSIX, ECANCELED));
        }
        if start.elapsed() > CONNECT_LIMIT {
            return Err((DOMAIN_POSIX, ETIMEDOUT));
        }
        let mut progressed = false;
        if c.wants_write() {
            match c.write_tls(s) {
                Ok(_) => progressed = true,
                Err(e) if quiet(&e) => {}
                Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
            }
        }
        if c.wants_read() {
            match c.read_tls(s) {
                Ok(0) => return Err((DOMAIN_SSL, ERR_SSL_CLOSED_ABORT)),
                Ok(_) => {
                    c.process_new_packets().map_err(|e| tls_error(&e))?;
                    progressed = true;
                }
                Err(e) if quiet(&e) => {}
                Err(e) => return Err((DOMAIN_POSIX, errno_of(&e))),
            }
        }
        if !progressed {
            std::thread::sleep(POLL);
        }
    }
    flush_tls(&mut c, s).map_err(|e| (DOMAIN_POSIX, errno_of(&e)))?;
    Ok(c)
}

fn client_config(cfg: &TlsCfg) -> Result<ClientConfig, rustls::Error> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions()?;
    let verifier = server_verifier(cfg, provider)?;
    Ok(builder.dangerous().with_custom_certificate_verifier(verifier).with_no_client_auth())
}

pub fn server_verifier(cfg: &TlsCfg, provider: Arc<CryptoProvider>) -> Result<Arc<dyn ServerCertVerifier>, rustls::Error> {
    if !cfg.verify {
        return Ok(Arc::new(AnyCert(provider)));
    }
    let platform: Arc<dyn ServerCertVerifier> = Arc::new(rustls_platform_verifier::Verifier::new(provider)?);
    Ok(if cfg.check_name { platform } else { Arc::new(AnyName(platform)) })
}

#[derive(Debug)]
struct AnyCert(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCert {
    fn verify_server_cert(&self, _end: &CertificateDer<'_>, _inter: &[CertificateDer<'_>], _name: &ServerName<'_>, _ocsp: &[u8], _now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Debug)]
struct AnyName(Arc<dyn ServerCertVerifier>);

impl ServerCertVerifier for AnyName {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, inter: &[CertificateDer<'_>], name: &ServerName<'_>, ocsp: &[u8], now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        match self.0.verify_server_cert(end, inter, name, ocsp, now) {
            Err(rustls::Error::InvalidCertificate(CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. })) => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}

impl serde::Serialize for Link {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bool(self.lock().started)
    }
}

impl<'de> serde::Deserialize<'de> for Link {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let _started = <bool as serde::Deserialize>::deserialize(d)?;
        Ok(Link::lost())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ServerConfig, ServerConnection, StreamOwned};
    use std::net::TcpListener;

    fn settle(link: &Link, done: impl Fn(&Link) -> bool) {
        let start = Instant::now();
        while !done(link) {
            assert!(start.elapsed() < Duration::from_secs(20), "link did not settle");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn exchange(link: &Link) {
        settle(link, |l| l.is_open() || l.error().is_some());
        assert_eq!(link.error(), None);
        assert!(link.can_write());
        assert_eq!(link.write(b"ping"), 4);
        settle(link, |l| l.available() >= 9 || l.error().is_some());
        assert_eq!(link.error(), None);
        assert_eq!(link.read(64), b"pong:ping".to_vec());
        settle(link, |l| l.at_end() || l.error().is_some());
        assert_eq!(link.error(), None);
    }

    fn serve_plain() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().expect("accept");
            let mut b = [0u8; 4];
            s.read_exact(&mut b).expect("read");
            s.write_all(b"pong:").expect("write");
            s.write_all(&b).expect("write");
        });
        port
    }

    fn serve_tls() -> u16 {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).expect("cert");
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(ck.cert.der().to_vec())], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.key_pair.serialize_der())))
            .expect("config");
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let (s, _) = l.accept().expect("accept");
            let conn = ServerConnection::new(Arc::new(config)).expect("server");
            let mut tls = StreamOwned::new(conn, s);
            let mut b = [0u8; 4];
            if tls.read_exact(&mut b).is_err() {
                return;
            }
            let _ = tls.write_all(b"pong:");
            let _ = tls.write_all(&b);
            tls.conn.send_close_notify();
            let _ = tls.flush();
        });
        port
    }

    #[test]
    fn plain_round_trip() {
        let port = serve_plain();
        let link = Link::new(Target::Host("127.0.0.1".into(), port));
        link.acquire();
        exchange(&link);
        link.release();
    }

    #[test]
    fn tls_round_trip_without_validation() {
        let port = serve_tls();
        let link = Link::new(Target::Host("localhost".into(), port));
        link.set_tls(TlsCfg { verify: false, check_name: true, peer: None });
        link.acquire();
        exchange(&link);
        link.release();
    }

    #[test]
    fn tls_rejects_untrusted_certificate() {
        let port = serve_tls();
        let link = Link::new(Target::Host("localhost".into(), port));
        link.set_tls(TlsCfg { verify: true, check_name: true, peer: None });
        link.acquire();
        settle(&link, |l| l.error().is_some() || l.is_open());
        assert_eq!(link.error().map(|e| e.0), Some(DOMAIN_SSL));
        link.release();
    }

    #[test]
    fn write_shutdown_reaches_the_peer_and_counts_bytes() {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().expect("accept");
            let mut got = Vec::new();
            s.read_to_end(&mut got).expect("read");
            s.write_all(format!("got:{}", got.len()).as_bytes()).expect("write");
        });
        let link = Link::new(Target::Host("127.0.0.1".into(), port));
        link.acquire();
        settle(&link, |l| l.is_open() || l.error().is_some());
        assert_eq!(link.write(b"abc"), 3);
        link.shutdown_write();
        assert_eq!(link.write(b"more"), 0);
        settle(&link, |l| l.write_closed() || l.error().is_some());
        assert_eq!((link.queued(), link.written()), (3, 3));
        settle(&link, |l| l.at_end() || l.available() >= 5 && l.eof() || l.error().is_some());
        assert_eq!(link.error(), None);
        assert_eq!(link.read(64), b"got:3".to_vec());
        link.release();
    }

    #[test]
    fn unknown_host_reports_netdb() {
        let link = Link::new(Target::Host("appemulon-test.invalid".into(), 80));
        link.acquire();
        settle(&link, |l| l.error().is_some());
        assert_eq!(link.error(), Some((DOMAIN_NETDB, EAI_NONAME)));
    }

    #[test]
    fn refused_connection_reports_posix() {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        drop(l);
        let link = Link::new(Target::Host("127.0.0.1".into(), port));
        link.acquire();
        settle(&link, |l| l.error().is_some());
        assert_eq!(link.error(), Some((DOMAIN_POSIX, 61)));
    }
}

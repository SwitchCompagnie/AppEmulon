use crate::net::link::{self, TlsCfg};
use crate::objc::{self, alloc_object, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{ClientSessionMemoryCache, Resumption};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{AlertDescription, CertificateError, ClientConfig, ClientConnection, DigitallySignedStruct, ProtocolVersion, SignatureScheme, SupportedCipherSuite, SupportedProtocolVersion};
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, OnceLock};

const NO_ERR: i32 = 0;
const PARAM_ERR: i32 = -50;
const BAD_REQ_ERR: i32 = -909;
const ERR_PROTOCOL: i32 = -9800;
const ERR_NEGOTIATION: i32 = -9801;
const ERR_FATAL_ALERT: i32 = -9802;
const ERR_WOULD_BLOCK: i32 = -9803;
const ERR_CLOSED_GRACEFUL: i32 = -9805;
const ERR_CLOSED_ABORT: i32 = -9806;
const ERR_CHAIN_INVALID: i32 = -9807;
const ERR_BAD_CERT: i32 = -9808;
const ERR_INTERNAL: i32 = -9810;
const ERR_UNKNOWN_ROOT: i32 = -9812;
const ERR_CERT_EXPIRED: i32 = -9814;
const ERR_CERT_NOT_YET_VALID: i32 = -9815;
const ERR_CLOSED_NO_NOTIFY: i32 = -9816;
const ERR_BUFFER_OVERFLOW: i32 = -9817;
const ERR_PEER_UNEXPECTED_MSG: i32 = -9819;
const ERR_PEER_BAD_RECORD_MAC: i32 = -9820;
const ERR_PEER_RECORD_OVERFLOW: i32 = -9822;
const ERR_PEER_HANDSHAKE_FAIL: i32 = -9824;
const ERR_PEER_BAD_CERT: i32 = -9825;
const ERR_PEER_UNSUPPORTED_CERT: i32 = -9826;
const ERR_PEER_CERT_REVOKED: i32 = -9827;
const ERR_PEER_CERT_EXPIRED: i32 = -9828;
const ERR_PEER_CERT_UNKNOWN: i32 = -9829;
const ERR_PEER_ILLEGAL_PARAM: i32 = -9830;
const ERR_PEER_UNKNOWN_CA: i32 = -9831;
const ERR_PEER_ACCESS_DENIED: i32 = -9832;
const ERR_PEER_DECODE_ERROR: i32 = -9833;
const ERR_PEER_DECRYPT_ERROR: i32 = -9834;
const ERR_PEER_PROTOCOL_VERSION: i32 = -9836;
const ERR_PEER_INSUFFICIENT_SECURITY: i32 = -9837;
const ERR_PEER_INTERNAL: i32 = -9838;
const ERR_PEER_USER_CANCELLED: i32 = -9839;
const ERR_PEER_NO_RENEGOTIATION: i32 = -9840;
const ERR_PEER_AUTH_COMPLETED: i32 = -9841;
const ERR_HOST_NAME_MISMATCH: i32 = -9843;
const ERR_BAD_RECORD_MAC: i32 = -9846;
const ERR_RECORD_OVERFLOW: i32 = -9847;

const STATE_IDLE: u32 = 0;
const STATE_HANDSHAKE: u32 = 1;
const STATE_CONNECTED: u32 = 2;
const STATE_CLOSED: u32 = 3;
const STATE_ABORTED: u32 = 4;

const PROTOCOL_UNKNOWN: u32 = 0;
const PROTOCOL_SSL3: u32 = 2;
const PROTOCOL_TLS1: u32 = 4;
const PROTOCOL_TLS11: u32 = 7;
const PROTOCOL_TLS12: u32 = 8;
const PROTOCOL_TLS13: u32 = 10;
const PROTOCOL_ORDER: [u32; 5] = [PROTOCOL_SSL3, PROTOCOL_TLS1, PROTOCOL_TLS11, PROTOCOL_TLS12, PROTOCOL_TLS13];

const OPTION_BREAK_ON_SERVER_AUTH: u32 = 0;
const OPTION_BREAK_ON_CERT_REQUESTED: u32 = 1;
const OPTION_BREAK_ON_CLIENT_AUTH: u32 = 2;
const OPTION_FALSE_START: u32 = 3;
const OPTION_SEND_ONE_BYTE_RECORD: u32 = 4;
const OPTION_ALLOW_SERVER_IDENTITY_CHANGE: u32 = 5;
const OPTION_FALLBACK: u32 = 6;
const OPTION_BREAK_ON_CLIENT_HELLO: u32 = 7;

const HEADER: usize = 5;
const MAX_RECORD_BODY: usize = 16384 + 2048;
const SCRATCH: usize = 32 * 1024;

pub trait Transport {
    fn read(&mut self, max: usize) -> (i32, Vec<u8>);
    fn write(&mut self, data: &[u8]) -> (i32, usize);
}

type Chain = Arc<Mutex<Option<Vec<Vec<u8>>>>>;

#[derive(Debug)]
struct Seen {
    inner: Arc<dyn ServerCertVerifier>,
    chain: Chain,
}

impl ServerCertVerifier for Seen {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, inter: &[CertificateDer<'_>], name: &ServerName<'_>, ocsp: &[u8], now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let mut all = vec![end.to_vec()];
        all.extend(inter.iter().map(|c| c.to_vec()));
        *self.chain.lock().unwrap_or_else(|e| e.into_inner()) = Some(all);
        self.inner.verify_server_cert(end, inter, name, ocsp, now)
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

struct Session {
    conn: ClientConnection,
    chain: Chain,
    record: Vec<u8>,
    out: Vec<u8>,
    plain: VecDeque<u8>,
    peer_closed: bool,
    auth_reported: bool,
}

fn record_need(record: &[u8]) -> Result<usize, i32> {
    if record.len() < HEADER {
        return Ok(HEADER);
    }
    let body = u16::from_be_bytes([record[3], record[4]]) as usize;
    if body > MAX_RECORD_BODY {
        return Err(ERR_RECORD_OVERFLOW);
    }
    Ok(HEADER + body)
}

impl Session {
    fn flush(&mut self, io: &mut dyn Transport) -> i32 {
        loop {
            while self.conn.wants_write() {
                if self.conn.write_tls(&mut self.out).is_err() {
                    return ERR_INTERNAL;
                }
            }
            if self.out.is_empty() {
                return NO_ERR;
            }
            let (st, n) = io.write(&self.out);
            let n = n.min(self.out.len());
            self.out.drain(..n);
            if st != NO_ERR {
                return if st == ERR_WOULD_BLOCK && self.out.is_empty() { NO_ERR } else { st };
            }
            if n == 0 {
                return ERR_CLOSED_ABORT;
            }
        }
    }

    fn pull(&mut self, io: &mut dyn Transport) -> Result<(), i32> {
        loop {
            let need = record_need(&self.record)?;
            if self.record.len() >= need && self.record.len() >= HEADER {
                break;
            }
            let want = need - self.record.len();
            let (st, data) = io.read(want);
            let n = data.len().min(want);
            self.record.extend_from_slice(&data[..n]);
            if st != NO_ERR {
                if self.record.len() >= HEADER && self.record.len() >= record_need(&self.record)? {
                    break;
                }
                return Err(st);
            }
            if n == 0 {
                return Err(ERR_CLOSED_ABORT);
            }
        }
        let record = std::mem::take(&mut self.record);
        let mut rest = record.as_slice();
        while !rest.is_empty() {
            if self.conn.read_tls(&mut rest).is_err() {
                return Err(ERR_INTERNAL);
            }
        }
        if let Err(e) = self.conn.process_new_packets() {
            let _ = self.flush(io);
            return Err(map_error(&e));
        }
        let mut buf = [0u8; 4096];
        loop {
            match self.conn.reader().read(&mut buf) {
                Ok(0) => {
                    self.peer_closed = true;
                    break;
                }
                Ok(n) => self.plain.extend(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => {
                    self.peer_closed = true;
                    break;
                }
            }
        }
        Ok(())
    }

    fn take_plain(&mut self, out: &mut Vec<u8>, len: usize) {
        let n = len.saturating_sub(out.len()).min(self.plain.len());
        out.extend(self.plain.drain(..n));
    }

    fn handshake(&mut self, io: &mut dyn Transport, break_on_auth: bool) -> i32 {
        loop {
            if break_on_auth && !self.auth_reported && self.chain.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                self.auth_reported = true;
                return ERR_PEER_AUTH_COMPLETED;
            }
            let st = self.flush(io);
            if st != NO_ERR {
                return st;
            }
            if !self.conn.is_handshaking() {
                return NO_ERR;
            }
            if let Err(e) = self.pull(io) {
                return e;
            }
        }
    }
}

fn alert_code(a: AlertDescription) -> i32 {
    match a {
        AlertDescription::CloseNotify => ERR_CLOSED_GRACEFUL,
        AlertDescription::UnexpectedMessage => ERR_PEER_UNEXPECTED_MSG,
        AlertDescription::BadRecordMac => ERR_PEER_BAD_RECORD_MAC,
        AlertDescription::RecordOverflow => ERR_PEER_RECORD_OVERFLOW,
        AlertDescription::HandshakeFailure => ERR_PEER_HANDSHAKE_FAIL,
        AlertDescription::BadCertificate => ERR_PEER_BAD_CERT,
        AlertDescription::UnsupportedCertificate => ERR_PEER_UNSUPPORTED_CERT,
        AlertDescription::CertificateRevoked => ERR_PEER_CERT_REVOKED,
        AlertDescription::CertificateExpired => ERR_PEER_CERT_EXPIRED,
        AlertDescription::CertificateUnknown => ERR_PEER_CERT_UNKNOWN,
        AlertDescription::IllegalParameter => ERR_PEER_ILLEGAL_PARAM,
        AlertDescription::UnknownCA => ERR_PEER_UNKNOWN_CA,
        AlertDescription::AccessDenied => ERR_PEER_ACCESS_DENIED,
        AlertDescription::DecodeError => ERR_PEER_DECODE_ERROR,
        AlertDescription::DecryptError => ERR_PEER_DECRYPT_ERROR,
        AlertDescription::ProtocolVersion => ERR_PEER_PROTOCOL_VERSION,
        AlertDescription::InsufficientSecurity => ERR_PEER_INSUFFICIENT_SECURITY,
        AlertDescription::InternalError => ERR_PEER_INTERNAL,
        AlertDescription::UserCanceled => ERR_PEER_USER_CANCELLED,
        AlertDescription::NoRenegotiation => ERR_PEER_NO_RENEGOTIATION,
        _ => ERR_FATAL_ALERT,
    }
}

fn map_error(e: &rustls::Error) -> i32 {
    match e {
        rustls::Error::InvalidCertificate(c) => match c {
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => ERR_CERT_EXPIRED,
            CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => ERR_CERT_NOT_YET_VALID,
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => ERR_HOST_NAME_MISMATCH,
            CertificateError::UnknownIssuer => ERR_UNKNOWN_ROOT,
            CertificateError::BadEncoding => ERR_BAD_CERT,
            _ => ERR_CHAIN_INVALID,
        },
        rustls::Error::NoCertificatesPresented => ERR_CHAIN_INVALID,
        rustls::Error::AlertReceived(a) => alert_code(*a),
        rustls::Error::DecryptError => ERR_BAD_RECORD_MAC,
        rustls::Error::PeerIncompatible(_) => ERR_NEGOTIATION,
        _ => ERR_PROTOCOL,
    }
}

fn settle(state: &mut u32, code: i32) -> i32 {
    if !matches!(code, NO_ERR | ERR_WOULD_BLOCK | ERR_PEER_AUTH_COMPLETED | ERR_CLOSED_GRACEFUL | ERR_CLOSED_NO_NOTIFY) {
        *state = STATE_ABORTED;
    }
    code
}

fn rank(protocol: u32) -> Option<usize> {
    PROTOCOL_ORDER.iter().position(|p| *p == protocol)
}

fn protocol_code(v: ProtocolVersion) -> u32 {
    match v {
        ProtocolVersion::SSLv3 => PROTOCOL_SSL3,
        ProtocolVersion::TLSv1_0 => PROTOCOL_TLS1,
        ProtocolVersion::TLSv1_1 => PROTOCOL_TLS11,
        ProtocolVersion::TLSv1_2 => PROTOCOL_TLS12,
        ProtocolVersion::TLSv1_3 => PROTOCOL_TLS13,
        _ => PROTOCOL_UNKNOWN,
    }
}

pub fn supported_ciphers() -> Vec<u16> {
    rustls::crypto::ring::default_provider().cipher_suites.iter().map(|s| u16::from(s.suite())).collect()
}

fn session_cache() -> Arc<ClientSessionMemoryCache> {
    static CACHE: OnceLock<Arc<ClientSessionMemoryCache>> = OnceLock::new();
    CACHE.get_or_init(|| Arc::new(ClientSessionMemoryCache::new(256))).clone()
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Core {
    server: bool,
    peer: Option<String>,
    options: u32,
    min: u32,
    max: u32,
    enabled: Option<Vec<u16>>,
    state: u32,
    #[serde(skip)]
    session: Option<Session>,
}

impl Core {
    pub fn new(server: bool) -> Core {
        Core { server, peer: None, options: 0, min: PROTOCOL_TLS1, max: PROTOCOL_TLS13, enabled: None, state: STATE_IDLE, session: None }
    }

    fn option(&self, option: u32) -> bool {
        self.options & (1 << option) != 0
    }

    fn set_option(&mut self, option: u32, on: bool) {
        if on {
            self.options |= 1 << option;
        } else {
            self.options &= !(1 << option);
        }
    }

    fn start(&mut self) -> Result<(), String> {
        if self.server {
            return Err("SSLHandshake on a server-side (kSSLServerSide) SSL context is not implemented yet".into());
        }
        let base = rustls::crypto::ring::default_provider();
        let suites: Vec<SupportedCipherSuite> = base.cipher_suites.iter().filter(|s| self.enabled.as_ref().is_none_or(|e| e.contains(&u16::from(s.suite())))).copied().collect();
        if suites.is_empty() {
            let list: Vec<String> = self.enabled.iter().flatten().map(|c| format!("{c:#06x}")).collect();
            return Err(format!("SSLHandshake with only the cipher suites [{}] enabled is not implemented yet", list.join(", ")));
        }
        let (lo, hi) = (rank(self.min).unwrap_or(0), rank(self.max).unwrap_or(PROTOCOL_ORDER.len() - 1));
        let mut versions: Vec<&'static SupportedProtocolVersion> = Vec::new();
        for (code, v) in [(PROTOCOL_TLS12, &rustls::version::TLS12), (PROTOCOL_TLS13, &rustls::version::TLS13)] {
            let r = rank(code).unwrap_or(0);
            if lo <= r && r <= hi && suites.iter().any(|s| s.version().version == v.version) {
                versions.push(v);
            }
        }
        if versions.is_empty() {
            return Err(format!("SSLHandshake limited to SSLProtocol {}..{} (below TLS 1.2) is not implemented yet", self.min, self.max));
        }
        let provider = Arc::new(CryptoProvider { cipher_suites: suites, ..base });
        let cfg = if self.option(OPTION_BREAK_ON_SERVER_AUTH) { TlsCfg { verify: false, check_name: false, peer: None } } else { TlsCfg { verify: true, check_name: self.peer.is_some(), peer: None } };
        let inner = link::server_verifier(&cfg, provider.clone()).map_err(|e| format!("SSLHandshake: TLS verifier setup failed: {e}"))?;
        let chain: Chain = Arc::new(Mutex::new(None));
        let verifier = Arc::new(Seen { inner, chain: chain.clone() });
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&versions)
            .map_err(|e| format!("SSLHandshake: TLS configuration failed: {e}"))?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        config.resumption = Resumption::store(session_cache());
        let name = self.peer.clone().and_then(|p| ServerName::try_from(p).ok()).unwrap_or(ServerName::IpAddress(Ipv4Addr::UNSPECIFIED.into()));
        let mut conn = ClientConnection::new(Arc::new(config), name).map_err(|e| format!("SSLHandshake: TLS client setup failed: {e}"))?;
        conn.set_buffer_limit(None);
        self.session = Some(Session { conn, chain, record: Vec::new(), out: Vec::new(), plain: VecDeque::new(), peer_closed: false, auth_reported: false });
        Ok(())
    }


    fn finished_code(&self) -> Option<i32> {
        match self.state {
            STATE_CLOSED => Some(ERR_CLOSED_GRACEFUL),
            STATE_ABORTED => Some(ERR_CLOSED_ABORT),
            _ => None,
        }
    }

    pub fn handshake(&mut self, io: &mut dyn Transport) -> Result<i32, String> {
        if self.state == STATE_IDLE {
            self.start()?;
            self.state = STATE_HANDSHAKE;
        }
        if let Some(code) = self.finished_code() {
            return Ok(code);
        }
        if self.state == STATE_CONNECTED {
            return Ok(NO_ERR);
        }
        let break_on_auth = self.option(OPTION_BREAK_ON_SERVER_AUTH);
        let Some(s) = self.session.as_mut() else {
            self.state = STATE_ABORTED;
            return Ok(ERR_CLOSED_ABORT);
        };
        let r = s.handshake(io, break_on_auth);
        if r == NO_ERR {
            self.state = STATE_CONNECTED;
        }
        Ok(settle(&mut self.state, r))
    }

    fn ready(&mut self, io: &mut dyn Transport) -> Result<Option<i32>, String> {
        if matches!(self.state, STATE_IDLE | STATE_HANDSHAKE) {
            let r = self.handshake(io)?;
            if r != NO_ERR {
                return Ok(Some(r));
            }
        }
        if let Some(code) = self.finished_code() {
            return Ok(Some(code));
        }
        if self.session.is_none() {
            self.state = STATE_ABORTED;
            return Ok(Some(ERR_CLOSED_ABORT));
        }
        Ok(None)
    }

    pub fn read(&mut self, io: &mut dyn Transport, len: usize) -> Result<(i32, Vec<u8>), String> {
        if let Some(code) = self.ready(io)? {
            return Ok((code, Vec::new()));
        }
        let Some(s) = self.session.as_mut() else { return Ok((ERR_CLOSED_ABORT, Vec::new())) };
        let st = s.flush(io);
        if st != NO_ERR && st != ERR_WOULD_BLOCK {
            return Ok((settle(&mut self.state, st), Vec::new()));
        }
        let mut out = Vec::new();
        loop {
            s.take_plain(&mut out, len);
            if out.len() < len && !s.peer_closed {
                if let Err(e) = s.pull(io) {
                    return Ok((settle(&mut self.state, e), out));
                }
                s.take_plain(&mut out, len);
            }
            if out.is_empty() && len > 0 {
                if s.peer_closed {
                    self.state = STATE_CLOSED;
                    return Ok((ERR_CLOSED_GRACEFUL, out));
                }
                continue;
            }
            return Ok((NO_ERR, out));
        }
    }

    pub fn write(&mut self, io: &mut dyn Transport, data: &[u8]) -> Result<(i32, usize), String> {
        if let Some(code) = self.ready(io)? {
            return Ok((code, 0));
        }
        let Some(s) = self.session.as_mut() else { return Ok((ERR_CLOSED_ABORT, 0)) };
        let st = s.flush(io);
        if st != NO_ERR {
            return Ok((settle(&mut self.state, st), 0));
        }
        if data.is_empty() {
            return Ok((NO_ERR, 0));
        }
        if s.conn.writer().write_all(data).is_err() {
            return Ok((settle(&mut self.state, ERR_INTERNAL), 0));
        }
        let st = s.flush(io);
        Ok((settle(&mut self.state, st), data.len()))
    }

    pub fn close(&mut self, io: &mut dyn Transport) -> i32 {
        if let Some(s) = self.session.as_mut() {
            if matches!(self.state, STATE_HANDSHAKE | STATE_CONNECTED) {
                s.conn.send_close_notify();
                let _ = s.flush(io);
            }
        }
        if self.state != STATE_ABORTED {
            self.state = STATE_CLOSED;
        }
        NO_ERR
    }

    pub fn state(&self) -> u32 {
        self.state
    }

    pub fn buffered(&self) -> usize {
        self.session.as_ref().map_or(0, |s| s.plain.len())
    }

    pub fn peer_chain(&self) -> Option<Vec<Vec<u8>>> {
        self.session.as_ref().and_then(|s| s.chain.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    pub fn negotiated_cipher(&self) -> Option<u16> {
        self.session.as_ref().filter(|_| self.state == STATE_CONNECTED).and_then(|s| s.conn.negotiated_cipher_suite()).map(|c| u16::from(c.suite()))
    }

    pub fn negotiated_protocol(&self) -> u32 {
        self.session.as_ref().filter(|_| self.state == STATE_CONNECTED).and_then(|s| s.conn.protocol_version()).map_or(PROTOCOL_UNKNOWN, protocol_code)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ContextData {
    read_fn: GuestPtr,
    write_fn: GuestPtr,
    connection: u32,
    scratch: GuestPtr,
    peer_id: Option<(GuestPtr, u32)>,
    core: Option<Core>,
}

struct GuestIo<'a> {
    m: &'a mut Machine,
    read_fn: GuestPtr,
    write_fn: GuestPtr,
    connection: u32,
    scratch: GuestPtr,
}

impl Transport for GuestIo<'_> {
    fn read(&mut self, max: usize) -> (i32, Vec<u8>) {
        let n = max.min(SCRATCH) as u32;
        let lenp = self.scratch + SCRATCH as u32;
        self.m.mem_mut().write_u32(lenp, n);
        let (st, _) = self.m.call_guest(self.read_fn, &[self.connection, self.scratch, lenp]);
        let got = self.m.mem().read_u32(lenp).min(n);
        (st as i32, self.m.mem().bytes(self.scratch, got).to_vec())
    }

    fn write(&mut self, data: &[u8]) -> (i32, usize) {
        let n = data.len().min(SCRATCH);
        let lenp = self.scratch + SCRATCH as u32;
        self.m.mem_mut().write_bytes(self.scratch, &data[..n]);
        self.m.mem_mut().write_u32(lenp, n as u32);
        let (st, _) = self.m.call_guest(self.write_fn, &[self.connection, self.scratch, lenp]);
        let done = (self.m.mem().read_u32(lenp) as usize).min(n);
        (st as i32, done)
    }
}

fn data<'a>(m: &'a mut Machine, c: Id, what: &str) -> Option<&'a mut ContextData> {
    if c == NIL {
        return None;
    }
    if m.objc.host::<ContextData>(c).is_none() {
        m.crash(&format!("{what} called with {c:#x}, which is not an SSLContext"));
    }
    m.objc.host_mut::<ContextData>(c)
}

fn core<'a>(m: &'a mut Machine, c: Id, what: &str) -> Option<&'a mut Core> {
    let d = data(m, c, what)?;
    if d.core.is_none() {
        m.crash(&format!("{what} re-entered an SSLContext from its own I/O callback, which is not implemented yet"));
    }
    m.objc.host_mut::<ContextData>(c).and_then(|d| d.core.as_mut())
}

fn with_io<R>(m: &mut Machine, c: Id, what: &str, f: impl FnOnce(&mut Core, &mut GuestIo) -> Result<R, String>) -> Option<R> {
    core(m, c, what)?;
    let d = m.objc.host_mut::<ContextData>(c)?;
    let mut taken = d.core.take()?;
    let (read_fn, write_fn, connection, scratch) = (d.read_fn, d.write_fn, d.connection, d.scratch);
    if read_fn == 0 || write_fn == 0 {
        m.crash(&format!("{what} on an SSLContext without SSLSetIOFuncs"));
    }
    let mut io = GuestIo { m, read_fn, write_fn, connection, scratch };
    let r = f(&mut taken, &mut io);
    if let Some(d) = m.objc.host_mut::<ContextData>(c) {
        d.core = Some(taken);
    }
    match r {
        Ok(v) => Some(v),
        Err(msg) => m.crash(&msg),
    }
}

fn new_context(m: &mut Machine, server: bool) -> Id {
    let cls = objc::class_named(m, "SSLContext");
    let o = alloc_object(m, cls);
    let scratch = m.heap.alloc(SCRATCH as u32 + 4);
    m.objc.set_host(o, ContextData { read_fn: 0, write_fn: 0, connection: 0, scratch, peer_id: None, core: Some(Core::new(server)) });
    o
}

fn create_context(m: &mut Machine) {
    let (_alloc, side, kind): (u32, u32, u32) = m.args();
    if kind != 0 {
        m.crash("SSLCreateContext with kSSLDatagramType (DTLS) is not implemented yet");
    }
    let o = new_context(m, side == 0);
    m.ret_u32(o);
}

fn new_context_fn(m: &mut Machine) {
    let (server, out): (u32, GuestPtr) = m.args();
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let o = new_context(m, server & 0xff != 0);
    m.mem_mut().write_u32(out, o);
    m.ret_i32(NO_ERR);
}

fn dispose_context(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    if data(m, c, "SSLDisposeContext").is_none() {
        m.ret_i32(PARAM_ERR);
        return;
    }
    objc::release(m, c);
    m.ret_i32(NO_ERR);
}

fn context_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<ContextData>(this) {
        let scratch = d.scratch;
        let peer = d.peer_id.take();
        m.heap.free(scratch);
        if let Some((p, _)) = peer {
            m.heap.free(p);
        }
    }
    objc::free_object(m, this);
}

fn set_io_funcs(m: &mut Machine) {
    let (c, read_fn, write_fn): (Id, GuestPtr, GuestPtr) = m.args();
    let Some(d) = data(m, c, "SSLSetIOFuncs") else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    d.read_fn = read_fn;
    d.write_fn = write_fn;
    m.ret_i32(NO_ERR);
}

fn set_connection(m: &mut Machine) {
    let (c, connection): (Id, u32) = m.args();
    let Some(d) = data(m, c, "SSLSetConnection") else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    d.connection = connection;
    m.ret_i32(NO_ERR);
}

fn get_connection(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(connection) = data(m, c, "SSLGetConnection").map(|d| d.connection) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, connection);
    m.ret_i32(NO_ERR);
}

fn set_peer_domain_name(m: &mut Machine) {
    let (c, name, len): (Id, GuestPtr, u32) = m.args();
    let peer = (name != 0).then(|| {
        let b = m.mem().bytes(name, len).to_vec();
        let end = b.iter().position(|x| *x == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).into_owned()
    });
    let Some(k) = core(m, c, "SSLSetPeerDomainName") else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    k.peer = peer.filter(|p| !p.is_empty());
    m.ret_i32(NO_ERR);
}

fn get_peer_domain_name_length(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(n) = core(m, c, "SSLGetPeerDomainNameLength").map(|k| k.peer.as_ref().map_or(0, |p| p.len())) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out != 0 {
        m.mem_mut().write_u32(out, n as u32);
    }
    m.ret_i32(NO_ERR);
}

fn get_peer_domain_name(m: &mut Machine) {
    let (c, buf, lenp): (Id, GuestPtr, GuestPtr) = m.args();
    let Some(peer) = core(m, c, "SSLGetPeerDomainName").map(|k| k.peer.clone().unwrap_or_default()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if lenp == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let cap = m.mem().read_u32(lenp) as usize;
    if cap < peer.len() {
        m.ret_i32(ERR_BUFFER_OVERFLOW);
        return;
    }
    if buf != 0 {
        m.mem_mut().write_bytes(buf, peer.as_bytes());
    }
    m.mem_mut().write_u32(lenp, peer.len() as u32);
    m.ret_i32(NO_ERR);
}

fn set_session_option(m: &mut Machine) {
    let (c, option, value): (Id, u32, u32) = m.args();
    let on = value & 0xff != 0;
    let what = match option {
        OPTION_BREAK_ON_CERT_REQUESTED => "kSSLSessionOptionBreakOnCertRequested (client certificates)",
        OPTION_BREAK_ON_CLIENT_AUTH => "kSSLSessionOptionBreakOnClientAuth (server side)",
        OPTION_BREAK_ON_CLIENT_HELLO => "kSSLSessionOptionBreakOnClientHello (server side)",
        _ => "",
    };
    if on && !what.is_empty() {
        m.crash(&format!("SSLSetSessionOption {what} is not implemented yet"));
    }
    let Some(k) = core(m, c, "SSLSetSessionOption") else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    let known = matches!(option, OPTION_BREAK_ON_SERVER_AUTH | OPTION_BREAK_ON_CERT_REQUESTED | OPTION_BREAK_ON_CLIENT_AUTH | OPTION_FALSE_START | OPTION_SEND_ONE_BYTE_RECORD | OPTION_ALLOW_SERVER_IDENTITY_CHANGE | OPTION_FALLBACK | OPTION_BREAK_ON_CLIENT_HELLO);
    if !known {
        m.ret_i32(PARAM_ERR);
        return;
    }
    k.set_option(option, on);
    m.ret_i32(NO_ERR);
}

fn get_session_option(m: &mut Machine) {
    let (c, option, out): (Id, u32, GuestPtr) = m.args();
    let Some(on) = core(m, c, "SSLGetSessionOption").map(|k| k.option(option.min(31))) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 || option > OPTION_BREAK_ON_CLIENT_HELLO {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_bytes(out, &[on as u8]);
    m.ret_i32(NO_ERR);
}

fn set_certificate(m: &mut Machine) {
    let (c, certs): (Id, Id) = m.args();
    if core(m, c, "SSLSetCertificate").is_none() {
        m.ret_i32(PARAM_ERR);
        return;
    }
    if certs != NIL {
        m.crash("SSLSetCertificate with an identity (client or server certificate) is not implemented yet");
    }
    m.ret_i32(NO_ERR);
}

fn set_peer_id(m: &mut Machine) {
    let (c, id, len): (Id, GuestPtr, u32) = m.args();
    if id == 0 && len != 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let bytes = if id == 0 { Vec::new() } else { m.mem().bytes(id, len).to_vec() };
    let Some(old) = data(m, c, "SSLSetPeerID").map(|d| d.peer_id.take()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if let Some((p, _)) = old {
        m.heap.free(p);
    }
    let stored = (!bytes.is_empty()).then(|| {
        let p = m.heap.alloc(bytes.len() as u32);
        m.mem_mut().write_bytes(p, &bytes);
        (p, bytes.len() as u32)
    });
    if let Some(d) = m.objc.host_mut::<ContextData>(c) {
        d.peer_id = stored;
    }
    m.ret_i32(NO_ERR);
}

fn get_peer_id(m: &mut Machine) {
    let (c, out, lenp): (Id, GuestPtr, GuestPtr) = m.args();
    let Some(peer) = data(m, c, "SSLGetPeerID").map(|d| d.peer_id) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 || lenp == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let (p, n) = peer.unwrap_or((0, 0));
    m.mem_mut().write_u32(out, p);
    m.mem_mut().write_u32(lenp, n);
    m.ret_i32(NO_ERR);
}

fn write_ciphers(m: &mut Machine, list: &[u16], buf: GuestPtr, lenp: GuestPtr) {
    if lenp == 0 || buf == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    if (m.mem().read_u32(lenp) as usize) < list.len() {
        m.ret_i32(ERR_BUFFER_OVERFLOW);
        return;
    }
    for (i, s) in list.iter().enumerate() {
        m.mem_mut().write_u16(buf + 2 * i as u32, *s);
    }
    m.mem_mut().write_u32(lenp, list.len() as u32);
    m.ret_i32(NO_ERR);
}

fn enabled_list(k: &Core) -> Vec<u16> {
    let supported = supported_ciphers();
    match &k.enabled {
        Some(e) => e.iter().copied().filter(|c| supported.contains(c)).collect(),
        None => supported,
    }
}

fn get_number_supported_ciphers(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    if core(m, c, "SSLGetNumberSupportedCiphers").is_none() || out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, supported_ciphers().len() as u32);
    m.ret_i32(NO_ERR);
}

fn get_supported_ciphers(m: &mut Machine) {
    let (c, buf, lenp): (Id, GuestPtr, GuestPtr) = m.args();
    if core(m, c, "SSLGetSupportedCiphers").is_none() {
        m.ret_i32(PARAM_ERR);
        return;
    }
    write_ciphers(m, &supported_ciphers(), buf, lenp);
}

fn get_number_enabled_ciphers(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(n) = core(m, c, "SSLGetNumberEnabledCiphers").map(|k| enabled_list(k).len()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, n as u32);
    m.ret_i32(NO_ERR);
}

fn get_enabled_ciphers(m: &mut Machine) {
    let (c, buf, lenp): (Id, GuestPtr, GuestPtr) = m.args();
    let Some(list) = core(m, c, "SSLGetEnabledCiphers").map(|k| enabled_list(k)) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    write_ciphers(m, &list, buf, lenp);
}

fn set_enabled_ciphers(m: &mut Machine) {
    let (c, buf, n): (Id, GuestPtr, u32) = m.args();
    if buf == 0 && n != 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let list: Vec<u16> = (0..n).map(|i| m.mem().read_u16(buf + 2 * i)).collect();
    let Some(k) = core(m, c, "SSLSetEnabledCiphers") else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if k.state != STATE_IDLE {
        m.ret_i32(BAD_REQ_ERR);
        return;
    }
    k.enabled = Some(list);
    m.ret_i32(NO_ERR);
}

fn get_negotiated_cipher(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(suite) = core(m, c, "SSLGetNegotiatedCipher").map(|k| k.negotiated_cipher()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u16(out, suite.unwrap_or(0));
    m.ret_i32(if suite.is_some() { NO_ERR } else { BAD_REQ_ERR });
}

fn get_negotiated_protocol(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(p) = core(m, c, "SSLGetNegotiatedProtocolVersion").map(|k| k.negotiated_protocol()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, p);
    m.ret_i32(NO_ERR);
}

fn set_protocol_bound(m: &mut Machine, what: &str, max: bool) {
    let (c, protocol): (Id, u32) = m.args();
    let valid = rank(protocol).is_some();
    let Some(k) = core(m, c, what) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if !valid {
        m.ret_i32(PARAM_ERR);
        return;
    }
    if k.state != STATE_IDLE {
        m.ret_i32(BAD_REQ_ERR);
        return;
    }
    if max {
        k.max = protocol;
    } else {
        k.min = protocol;
    }
    m.ret_i32(NO_ERR);
}

fn set_protocol_min(m: &mut Machine) {
    set_protocol_bound(m, "SSLSetProtocolVersionMin", false);
}

fn set_protocol_max(m: &mut Machine) {
    set_protocol_bound(m, "SSLSetProtocolVersionMax", true);
}

fn get_protocol_bound(m: &mut Machine, what: &str, max: bool) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(v) = core(m, c, what).map(|k| if max { k.max } else { k.min }) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, v);
    m.ret_i32(NO_ERR);
}

fn get_protocol_min(m: &mut Machine) {
    get_protocol_bound(m, "SSLGetProtocolVersionMin", false);
}

fn get_protocol_max(m: &mut Machine) {
    get_protocol_bound(m, "SSLGetProtocolVersionMax", true);
}

fn get_session_state(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(s) = core(m, c, "SSLGetSessionState").map(|k| k.state()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, s);
    m.ret_i32(NO_ERR);
}

fn get_buffered_read_size(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some(n) = core(m, c, "SSLGetBufferedReadSize").map(|k| k.buffered()) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(out, n as u32);
    m.ret_i32(NO_ERR);
}

fn copy_peer_trust(m: &mut Machine) {
    let (c, out): (Id, GuestPtr) = m.args();
    let Some((chain, peer)) = core(m, c, "SSLCopyPeerTrust").map(|k| (k.peer_chain(), k.peer.clone())) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    if out == 0 {
        m.ret_i32(PARAM_ERR);
        return;
    }
    let t = match chain {
        Some(chain) if !chain.is_empty() => super::sectrust::new_peer_trust(m, &chain, peer),
        _ => NIL,
    };
    m.mem_mut().write_u32(out, t);
    m.ret_i32(NO_ERR);
}

fn handshake(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = with_io(m, c, "SSLHandshake", |k, io| k.handshake(io));
    m.ret_i32(r.unwrap_or(PARAM_ERR));
}

fn read(m: &mut Machine) {
    let (c, buf, len, processed): (Id, GuestPtr, u32, GuestPtr) = m.args();
    if processed == 0 || (buf == 0 && len != 0) {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(processed, 0);
    let Some((st, bytes)) = with_io(m, c, "SSLRead", |k, io| k.read(io, len as usize)) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    m.mem_mut().write_bytes(buf, &bytes);
    m.mem_mut().write_u32(processed, bytes.len() as u32);
    m.ret_i32(st);
}

fn write(m: &mut Machine) {
    let (c, buf, len, processed): (Id, GuestPtr, u32, GuestPtr) = m.args();
    if processed == 0 || (buf == 0 && len != 0) {
        m.ret_i32(PARAM_ERR);
        return;
    }
    m.mem_mut().write_u32(processed, 0);
    let bytes = if len == 0 { Vec::new() } else { m.mem().bytes(buf, len).to_vec() };
    let Some((st, n)) = with_io(m, c, "SSLWrite", |k, io| k.write(io, &bytes)) else {
        m.ret_i32(PARAM_ERR);
        return;
    };
    m.mem_mut().write_u32(processed, n as u32);
    m.ret_i32(st);
}

fn close(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let idle = core(m, c, "SSLClose").map(|k| k.session.is_none());
    let r = match idle {
        None => PARAM_ERR,
        Some(true) => {
            if let Some(k) = core(m, c, "SSLClose") {
                k.state = STATE_CLOSED;
            }
            NO_ERR
        }
        Some(false) => with_io(m, c, "SSLClose", |k, io| Ok(k.close(io))).unwrap_or(PARAM_ERR),
    };
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_SSLCreateContext", create_context),
    ("_SSLNewContext", new_context_fn),
    ("_SSLDisposeContext", dispose_context),
    ("_SSLSetIOFuncs", set_io_funcs),
    ("_SSLSetConnection", set_connection),
    ("_SSLGetConnection", get_connection),
    ("_SSLSetPeerDomainName", set_peer_domain_name),
    ("_SSLGetPeerDomainNameLength", get_peer_domain_name_length),
    ("_SSLGetPeerDomainName", get_peer_domain_name),
    ("_SSLSetSessionOption", set_session_option),
    ("_SSLGetSessionOption", get_session_option),
    ("_SSLSetCertificate", set_certificate),
    ("_SSLSetPeerID", set_peer_id),
    ("_SSLGetPeerID", get_peer_id),
    ("_SSLGetNumberSupportedCiphers", get_number_supported_ciphers),
    ("_SSLGetSupportedCiphers", get_supported_ciphers),
    ("_SSLGetNumberEnabledCiphers", get_number_enabled_ciphers),
    ("_SSLGetEnabledCiphers", get_enabled_ciphers),
    ("_SSLSetEnabledCiphers", set_enabled_ciphers),
    ("_SSLGetNegotiatedCipher", get_negotiated_cipher),
    ("_SSLGetNegotiatedProtocolVersion", get_negotiated_protocol),
    ("_SSLSetProtocolVersionMin", set_protocol_min),
    ("_SSLSetProtocolVersionMax", set_protocol_max),
    ("_SSLGetProtocolVersionMin", get_protocol_min),
    ("_SSLGetProtocolVersionMax", get_protocol_max),
    ("_SSLGetSessionState", get_session_state),
    ("_SSLGetBufferedReadSize", get_buffered_read_size),
    ("_SSLCopyPeerTrust", copy_peer_trust),
    ("_SSLHandshake", handshake),
    ("_SSLRead", read),
    ("_SSLWrite", write),
    ("_SSLClose", close),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate { name: "SSLContext", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", context_dealloc)] }];

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use rustls::{ServerConfig, ServerConnection};

    struct Pipe {
        server: ServerConnection,
        to_client: VecDeque<u8>,
        trickle: bool,
        tick: bool,
        alert: Option<rustls::Error>,
    }

    impl Pipe {
        fn new(trickle: bool) -> (Pipe, Vec<u8>) {
            let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).expect("cert");
            let der = ck.cert.der().to_vec();
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("versions")
                .with_no_client_auth()
                .with_single_cert(vec![CertificateDer::from(der.clone())], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.key_pair.serialize_der())))
                .expect("config");
            let server = ServerConnection::new(Arc::new(config)).expect("server");
            (Pipe { server, to_client: VecDeque::new(), trickle, tick: false, alert: None }, der)
        }

        fn pump(&mut self) {
            let mut got = Vec::new();
            let mut buf = [0u8; 1024];
            while let Ok(n) = self.server.reader().read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            if !got.is_empty() {
                self.server.writer().write_all(&[b"pong:".as_slice(), &got].concat()).expect("echo");
            }
            let mut out = Vec::new();
            while self.server.wants_write() {
                self.server.write_tls(&mut out).expect("write_tls");
            }
            self.to_client.extend(out);
        }
    }

    impl Transport for Pipe {
        fn read(&mut self, max: usize) -> (i32, Vec<u8>) {
            self.pump();
            if self.trickle {
                self.tick = !self.tick;
                if self.tick {
                    return (ERR_WOULD_BLOCK, Vec::new());
                }
            }
            let n = max.min(self.to_client.len()).min(if self.trickle { 1 } else { max });
            let out: Vec<u8> = self.to_client.drain(..n).collect();
            (if out.len() < max { ERR_WOULD_BLOCK } else { NO_ERR }, out)
        }

        fn write(&mut self, data: &[u8]) -> (i32, usize) {
            let n = if self.trickle { data.len().min(7) } else { data.len() };
            let mut rest = &data[..n];
            while !rest.is_empty() {
                self.server.read_tls(&mut rest).expect("read_tls");
            }
            match self.server.process_new_packets() {
                Ok(_) => self.pump(),
                Err(e) => self.alert = Some(e),
            }
            (if n < data.len() { ERR_WOULD_BLOCK } else { NO_ERR }, n)
        }
    }

    fn until_ready(core: &mut Core, pipe: &mut Pipe) -> i32 {
        for _ in 0..100_000 {
            let r = core.handshake(pipe).expect("handshake");
            if r != ERR_WOULD_BLOCK {
                return r;
            }
        }
        panic!("handshake never finished");
    }

    fn read_exact(core: &mut Core, pipe: &mut Pipe, n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..100_000 {
            if out.len() == n {
                return out;
            }
            let (st, got) = core.read(pipe, n - out.len()).expect("read");
            assert!(st == NO_ERR || st == ERR_WOULD_BLOCK, "read status {st}");
            out.extend(got);
        }
        panic!("read never finished");
    }

    fn write_all(core: &mut Core, pipe: &mut Pipe, data: &[u8]) {
        let mut sent = 0;
        for _ in 0..100_000 {
            let (st, n) = core.write(pipe, &data[sent..]).expect("write");
            sent += n;
            if st == NO_ERR && sent == data.len() {
                return;
            }
            assert_eq!(st, ERR_WOULD_BLOCK);
        }
        panic!("write never finished");
    }

    fn echo_session(trickle: bool, max: u32) -> Core {
        let (mut pipe, der) = Pipe::new(trickle);
        let mut core = Core::new(false);
        core.peer = Some("localhost".into());
        core.max = max;
        core.set_option(OPTION_BREAK_ON_SERVER_AUTH, true);
        assert_eq!(until_ready(&mut core, &mut pipe), ERR_PEER_AUTH_COMPLETED);
        assert_eq!(core.state(), STATE_HANDSHAKE);
        assert_eq!(core.peer_chain().expect("chain")[0], der);
        assert_eq!(until_ready(&mut core, &mut pipe), NO_ERR);
        assert_eq!(core.state(), STATE_CONNECTED);
        assert_eq!(core.negotiated_protocol(), max);
        assert!(core.negotiated_cipher().is_some_and(|c| supported_ciphers().contains(&c)));
        write_all(&mut core, &mut pipe, b"ping");
        assert_eq!(read_exact(&mut core, &mut pipe, 4), b"pong");
        assert_eq!(core.buffered(), 5);
        assert_eq!(read_exact(&mut core, &mut pipe, 5), b":ping");
        assert_eq!(core.buffered(), 0);
        assert_eq!(core.close(&mut pipe), NO_ERR);
        assert_eq!(core.state(), STATE_CLOSED);
        assert_eq!(core.read(&mut pipe, 4).expect("read").0, ERR_CLOSED_GRACEFUL);
        core
    }

    #[test]
    fn break_on_server_auth_then_echo_tls13() {
        echo_session(false, PROTOCOL_TLS13);
    }

    #[test]
    fn break_on_server_auth_then_echo_tls12() {
        echo_session(false, PROTOCOL_TLS12);
    }

    #[test]
    fn would_block_io_resumes() {
        echo_session(true, PROTOCOL_TLS12);
        echo_session(true, PROTOCOL_TLS13);
    }

    #[test]
    fn untrusted_certificate_aborts_handshake() {
        let (mut pipe, der) = Pipe::new(false);
        let mut core = Core::new(false);
        core.peer = Some("localhost".into());
        let r = until_ready(&mut core, &mut pipe);
        assert!(matches!(r, ERR_UNKNOWN_ROOT | ERR_CHAIN_INVALID), "status {r}");
        assert_eq!(core.state(), STATE_ABORTED);
        assert_eq!(core.peer_chain().expect("chain")[0], der);
        assert_eq!(core.write(&mut pipe, b"x").expect("write").0, ERR_CLOSED_ABORT);
        assert!(matches!(
            pipe.alert,
            Some(rustls::Error::AlertReceived(
                AlertDescription::UnknownCA | AlertDescription::BadCertificate | AlertDescription::CertificateUnknown | AlertDescription::DecryptError
            ))
        ));
    }

    #[test]
    fn enabled_ciphers_limit_negotiation() {
        let (mut pipe, _) = Pipe::new(false);
        let mut core = Core::new(false);
        core.enabled = Some(vec![0x1302, 0xc02f]);
        core.set_option(OPTION_BREAK_ON_SERVER_AUTH, true);
        assert_eq!(until_ready(&mut core, &mut pipe), ERR_PEER_AUTH_COMPLETED);
        assert_eq!(until_ready(&mut core, &mut pipe), NO_ERR);
        assert_eq!(core.negotiated_cipher(), Some(0x1302));
        let (mut pipe, _) = Pipe::new(false);
        let mut weak = Core::new(false);
        weak.enabled = Some(vec![0x002f]);
        assert!(weak.handshake(&mut pipe).is_err());
        let mut old = Core::new(false);
        old.max = PROTOCOL_TLS11;
        assert!(old.handshake(&mut pipe).is_err());
    }

    #[test]
    fn context_functions_on_the_bench() {
        let mut b = crate::testbench::Bench::new();
        let c = b.call_u32("_SSLCreateContext", &[0, 1, 0]);
        assert_ne!(c, 0);
        let host = b.cstr("example.com");
        assert_eq!(b.call_u32("_SSLSetPeerDomainName", &[c, host, 11]) as i32, NO_ERR);
        let out = b.alloc(64);
        b.write(out, &11u32.to_le_bytes());
        let buf = b.alloc(16);
        assert_eq!(b.call_u32("_SSLGetPeerDomainName", &[c, buf, out]) as i32, NO_ERR);
        assert_eq!(b.read(buf, 11), b"example.com");
        assert_eq!(b.call_u32("_SSLSetSessionOption", &[c, OPTION_BREAK_ON_SERVER_AUTH, 1]) as i32, NO_ERR);
        assert_eq!(b.call_u32("_SSLGetSessionOption", &[c, OPTION_BREAK_ON_SERVER_AUTH, out]) as i32, NO_ERR);
        assert_eq!(b.read(out, 1), vec![1]);
        assert_eq!(b.call_u32("_SSLSetProtocolVersionMax", &[c, PROTOCOL_TLS12]) as i32, NO_ERR);
        assert_eq!(b.call_u32("_SSLGetProtocolVersionMax", &[c, out]) as i32, NO_ERR);
        assert_eq!(b.read_u32(out), PROTOCOL_TLS12);
        assert_eq!(b.call_u32("_SSLSetProtocolVersionMin", &[c, 9]) as i32, PARAM_ERR);
        assert_eq!(b.call_u32("_SSLGetNumberSupportedCiphers", &[c, out]) as i32, NO_ERR);
        let n = b.read_u32(out);
        assert_eq!(n as usize, supported_ciphers().len());
        let list = b.alloc(2 * n);
        assert_eq!(b.call_u32("_SSLGetSupportedCiphers", &[c, list, out]) as i32, NO_ERR);
        assert_eq!(u16::from_le_bytes([b.read(list, 2)[0], b.read(list, 2)[1]]), supported_ciphers()[0]);
        let wanted = b.bytes(&[0x2f, 0x00, 0x02, 0x13]);
        assert_eq!(b.call_u32("_SSLSetEnabledCiphers", &[c, wanted, 2]) as i32, NO_ERR);
        assert_eq!(b.call_u32("_SSLGetNumberEnabledCiphers", &[c, out]) as i32, NO_ERR);
        assert_eq!(b.read_u32(out), 1);
        assert_eq!(b.call_u32("_SSLGetSessionState", &[c, out]) as i32, NO_ERR);
        assert_eq!(b.read_u32(out), STATE_IDLE);
        assert_eq!(b.call_u32("_SSLGetBufferedReadSize", &[c, out]) as i32, NO_ERR);
        assert_eq!(b.read_u32(out), 0);
        assert_eq!(b.call_u32("_SSLCopyPeerTrust", &[c, out]) as i32, NO_ERR);
        assert_eq!(b.read_u32(out), 0);
        let id = b.bytes(b"peer");
        assert_eq!(b.call_u32("_SSLSetPeerID", &[c, id, 4]) as i32, NO_ERR);
        assert_eq!(b.call_u32("_SSLGetPeerID", &[c, out, out + 4]) as i32, NO_ERR);
        let (p, len) = (b.read_u32(out), b.read_u32(out + 4));
        assert_eq!(b.read(p, len), b"peer");
        assert_eq!(b.call_u32("_SSLClose", &[c]) as i32, NO_ERR);
        assert_eq!(b.call_u32("_SSLGetSessionState", &[c, out]) as i32, NO_ERR);
        assert_eq!(b.read_u32(out), STATE_CLOSED);
        b.call_u32("_CFRelease", &[c]);
    }

    #[test]
    fn peer_trust_checks_the_host_name() {
        let mut b = crate::testbench::Bench::new();
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).expect("cert");
        let der = ck.cert.der().to_vec();
        let out = b.alloc(4);
        for (host, expected) in [("localhost", 4), ("example.com", 5)] {
            let t = crate::frameworks::sectrust::new_peer_trust(&mut b.m, std::slice::from_ref(&der), Some(host.into()));
            let anchor = b.data(&der);
            let cert = b.call_u32("_SecCertificateCreateWithData", &[0, anchor]);
            assert_eq!(b.call_u32("_SecTrustSetAnchorCertificates", &[t, cert]) as i32, NO_ERR);
            assert_eq!(b.call_u32("_SecTrustEvaluate", &[t, out]) as i32, NO_ERR);
            assert_eq!(b.read_u32(out), expected, "{host}");
            b.call_u32("_CFRelease", &[t]);
        }
    }
}

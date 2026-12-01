use appemulon_host::TouchPhase;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::{Arc, Mutex};

const PAGE: &str = include_str!("page.html");
const PREFERRED_PORT: u16 = 47223;
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Shared {
    pub clients: u32,
    pub gravity: Option<[f64; 3]>,
    pub rotation: [f64; 3],
    #[serde(skip)]
    pub touches: Vec<(TouchPhase, f32, f32)>,
    pub display: (u32, u32),
    touch_down: Option<(f32, f32)>,
}

pub struct Phone {
    pub shared: Arc<Mutex<Shared>>,
    pub url: String,
}

fn local_ip() -> Result<IpAddr, String> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("cannot open a network socket: {e}"))?;
    s.connect("192.0.2.1:9").map_err(|_| "this computer is not connected to a network".to_string())?;
    let ip = s.local_addr().map_err(|e| format!("cannot read the local address: {e}"))?.ip();
    if ip.is_unspecified() || ip.is_loopback() {
        return Err("this computer is not connected to a network".into());
    }
    Ok(ip)
}

fn random_token() -> String {
    let mut out = String::new();
    for i in 0..3u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out[..32].to_string()
}

struct Identity {
    cert: Vec<u8>,
    key: Vec<u8>,
    token: String,
}

fn identity(dir: &Path, ip: IpAddr) -> Result<Identity, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let (cert_p, key_p, ip_p, token_p) = (dir.join("certificate.der"), dir.join("key.der"), dir.join("address.txt"), dir.join("token.txt"));
    let token = match std::fs::read_to_string(&token_p) {
        Ok(t) if t.trim().len() == 32 => t.trim().to_string(),
        _ => {
            let t = random_token();
            std::fs::write(&token_p, &t).map_err(|e| format!("cannot write {}: {e}", token_p.display()))?;
            t
        }
    };
    let same_ip = std::fs::read_to_string(&ip_p).map(|s| s.trim() == ip.to_string()).unwrap_or(false);
    if same_ip {
        if let (Ok(cert), Ok(key)) = (std::fs::read(&cert_p), std::fs::read(&key_p)) {
            return Ok(Identity { cert, key, token });
        }
    }
    let ck = rcgen::generate_simple_self_signed(vec![ip.to_string()]).map_err(|e| format!("cannot create the certificate: {e}"))?;
    let cert = ck.cert.der().to_vec();
    let key = ck.key_pair.serialize_der();
    std::fs::write(&cert_p, &cert).map_err(|e| format!("cannot write {}: {e}", cert_p.display()))?;
    std::fs::write(&key_p, &key).map_err(|e| format!("cannot write {}: {e}", key_p.display()))?;
    std::fs::write(&ip_p, ip.to_string()).map_err(|e| format!("cannot write {}: {e}", ip_p.display()))?;
    Ok(Identity { cert, key, token })
}

pub fn start(dir: &Path) -> Result<Phone, String> {
    let ip = local_ip()?;
    let id = identity(dir, ip)?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS setup failed: {e}"))?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(id.cert)], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(id.key)))
        .map_err(|e| format!("TLS setup failed: {e}"))?;
    let config = Arc::new(config);
    let listener = TcpListener::bind(("0.0.0.0", PREFERRED_PORT))
        .or_else(|_| TcpListener::bind(("0.0.0.0", 0)))
        .map_err(|e| format!("cannot listen on the network: {e}"))?;
    let port = listener.local_addr().map_err(|e| format!("cannot read the listening port: {e}"))?.port();
    let shared = Arc::new(Mutex::new(Shared { display: (640, 960), ..Default::default() }));
    let token = id.token.clone();
    let s2 = shared.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (config, shared, token) = (config.clone(), s2.clone(), token.clone());
            std::thread::spawn(move || {
                let _ = serve(stream, config, shared, &token);
            });
        }
    });
    let url = match ip {
        IpAddr::V6(v6) => format!("https://[{v6}]:{port}/{}", id.token),
        IpAddr::V4(v4) => format!("https://{v4}:{port}/{}", id.token),
    };
    Ok(Phone { shared, url })
}

type Tls = StreamOwned<ServerConnection, TcpStream>;

fn read_head(s: &mut Tls) -> Result<String, String> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if buf.len() > 16 * 1024 {
            return Err("request too large".into());
        }
        match s.read(&mut byte) {
            Ok(0) => return Err("connection closed".into()),
            Ok(_) => buf.push(byte[0]),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn respond(s: &mut Tls, status: &str, kind: &str, body: &[u8]) -> Result<(), String> {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(body)).and_then(|_| s.flush()).map_err(|e| e.to_string())
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn serve(tcp: TcpStream, config: Arc<ServerConfig>, shared: Arc<Mutex<Shared>>, token: &str) -> Result<(), String> {
    let _ = tcp.set_nodelay(true);
    let conn = ServerConnection::new(config).map_err(|e| e.to_string())?;
    let mut s = StreamOwned::new(conn, tcp);
    let head = read_head(&mut s)?;
    let mut lines = head.lines();
    let request = lines.next().unwrap_or_default();
    let mut parts = request.split_whitespace();
    let (method, path) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
    let header = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let page = format!("/{token}");
    if method != "GET" {
        return respond(&mut s, "405 Method Not Allowed", "text/plain", b"method not allowed");
    }
    if path == page || path == format!("{page}/") {
        return respond(&mut s, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes());
    }
    if path != format!("{page}/ws") || !header("upgrade").is_some_and(|u| u.eq_ignore_ascii_case("websocket")) {
        return respond(&mut s, "404 Not Found", "text/plain", b"not found");
    }
    let Some(key) = header("sec-websocket-key") else {
        return respond(&mut s, "400 Bad Request", "text/plain", b"missing websocket key");
    };
    use sha1::Digest;
    let accept = base64(&sha1::Sha1::digest(format!("{key}{WS_GUID}").as_bytes()));
    let reply = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
    s.write_all(reply.as_bytes()).and_then(|_| s.flush()).map_err(|e| e.to_string())?;
    if let Ok(mut sh) = shared.lock() {
        sh.clients += 1;
    }
    announce("connected");
    let r = websocket(&mut s, &shared);
    if let Ok(mut sh) = shared.lock() {
        sh.clients = sh.clients.saturating_sub(1);
        if sh.clients == 0 {
            sh.gravity = None;
            sh.rotation = [0.0; 3];
        }
        if let Some((x, y)) = sh.touch_down.take() {
            sh.touches.push((TouchPhase::Ended, x, y));
        }
    }
    announce("disconnected");
    r
}

fn announce(what: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "[phone] {what}");
    let _ = out.flush();
}

fn send_text(s: &mut Tls, text: &str) -> Result<(), String> {
    let b = text.as_bytes();
    let mut frame = vec![0x81u8];
    if b.len() < 126 {
        frame.push(b.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(b.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(b);
    s.write_all(&frame).and_then(|_| s.flush()).map_err(|e| e.to_string())
}

fn websocket(s: &mut Tls, shared: &Arc<Mutex<Shared>>) -> Result<(), String> {
    let mut sent_display = (0, 0);
    loop {
        let display = shared.lock().map(|sh| sh.display).unwrap_or((640, 960));
        if display != sent_display {
            send_text(s, &format!("d {} {}", display.0, display.1))?;
            sent_display = display;
        }
        let mut h = [0u8; 2];
        s.read_exact(&mut h).map_err(|e| e.to_string())?;
        let opcode = h[0] & 0x0f;
        let masked = h[1] & 0x80 != 0;
        let mut len = (h[1] & 0x7f) as u64;
        if len == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).map_err(|e| e.to_string())?;
            len = u16::from_be_bytes(b) as u64;
        } else if len == 127 {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).map_err(|e| e.to_string())?;
            len = u64::from_be_bytes(b);
        }
        if len > 64 * 1024 || !masked {
            return Err("invalid websocket frame".into());
        }
        let mut mask = [0u8; 4];
        s.read_exact(&mut mask).map_err(|e| e.to_string())?;
        let mut payload = vec![0u8; len as usize];
        s.read_exact(&mut payload).map_err(|e| e.to_string())?;
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        match opcode {
            0x1 => handle_message(&String::from_utf8_lossy(&payload), shared),
            0x8 => return Ok(()),
            0x9 => {
                let mut frame = vec![0x8a, payload.len() as u8];
                frame.extend_from_slice(&payload);
                s.write_all(&frame).and_then(|_| s.flush()).map_err(|e| e.to_string())?;
            }
            _ => {}
        }
    }
}

fn handle_message(text: &str, shared: &Arc<Mutex<Shared>>) {
    let mut it = text.split_whitespace();
    let kind = it.next().unwrap_or_default();
    let nums: Vec<f64> = it.filter_map(|v| v.parse().ok()).collect();
    let Ok(mut sh) = shared.lock() else { return };
    match (kind, nums.as_slice()) {
        ("m", [gx, gy, gz, rx, ry, rz]) => {
            sh.gravity = Some([*gx, *gy, *gz]);
            sh.rotation = [*rx, *ry, *rz];
        }
        ("tb" | "tm" | "te", [x, y]) => {
            let (x, y) = ((*x as f32).clamp(0.0, 1.0), (*y as f32).clamp(0.0, 1.0));
            let phase = match kind {
                "tb" => TouchPhase::Began,
                "tm" => TouchPhase::Moved,
                _ => TouchPhase::Ended,
            };
            if phase == TouchPhase::Began && sh.touch_down.is_some() {
                return;
            }
            if phase != TouchPhase::Began && sh.touch_down.is_none() {
                return;
            }
            sh.touch_down = if phase == TouchPhase::Ended { None } else { Some((x, y)) };
            sh.touches.push((phase, x, y));
        }
        _ => {}
    }
}

use appemulon_host::controls::{Action, ActionInfo};
use appemulon_host::{Host, TouchPhase};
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
pub const FIRST_FINGER: u32 = 100;
const MAX_ACTIONS: f64 = 4096.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Press(usize, bool),
    Vector(usize, f32, f32),
}

#[derive(Clone, Copy)]
struct Hold {
    client: u32,
    index: usize,
    vector: bool,
}

#[derive(Clone, Copy)]
struct Held {
    client: u32,
    id: u64,
    finger: u32,
    at: (f32, f32),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Shared {
    pub clients: u32,
    pub gravity: Option<[f64; 3]>,
    pub rotation: [f64; 3],
    #[serde(skip)]
    pub touches: Vec<(u32, TouchPhase, f32, f32)>,
    pub display: (u32, u32),
    pub orientation: i32,
    #[serde(skip)]
    held: Vec<Held>,
    #[serde(skip)]
    next_client: u32,
    #[serde(skip)]
    pub game: String,
    #[serde(skip)]
    commands: Vec<Command>,
    #[serde(skip)]
    holds: Vec<Hold>,
    #[serde(skip)]
    controls: String,
    #[serde(skip)]
    controls_version: u64,
}

impl Shared {
    pub fn held_points(&self) -> Vec<(f32, f32)> {
        self.held.iter().map(|h| h.at).collect()
    }

    fn release_client(&mut self, client: u32) {
        let (gone, kept): (Vec<Held>, Vec<Held>) = self.held.iter().partition(|h| h.client == client);
        self.held = kept;
        for h in gone {
            self.touches.push((h.finger, TouchPhase::Ended, h.at.0, h.at.1));
        }
        let (gone, kept): (Vec<Hold>, Vec<Hold>) = self.holds.iter().partition(|h| h.client == client);
        self.holds = kept;
        for h in gone {
            self.commands.push(if h.vector { Command::Vector(h.index, 0.0, 0.0) } else { Command::Press(h.index, false) });
        }
    }

    fn hold(&self, client: u32, index: usize) -> Option<usize> {
        self.holds.iter().position(|h| h.client == client && h.index == index)
    }

    fn press(&mut self, client: u32, index: usize, down: bool) {
        match (down, self.hold(client, index)) {
            (true, None) => {
                self.holds.push(Hold { client, index, vector: false });
                self.commands.push(Command::Press(index, true));
            }
            (false, Some(i)) => {
                self.holds.remove(i);
                self.commands.push(Command::Press(index, false));
            }
            _ => {}
        }
    }

    fn vector(&mut self, client: u32, index: usize, x: f32, y: f32) {
        let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
        match (x == 0.0 && y == 0.0, self.hold(client, index)) {
            (true, None) => return,
            (true, Some(i)) => {
                self.holds.remove(i);
            }
            (false, None) => self.holds.push(Hold { client, index, vector: true }),
            (false, Some(_)) => {}
        }
        if let Some(Command::Vector(last, lx, ly)) = self.commands.last_mut() {
            if *last == index {
                (*lx, *ly) = (x, y);
                return;
            }
        }
        self.commands.push(Command::Vector(index, x, y));
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn set_controls(&mut self, text: String) {
        if text != self.controls {
            self.controls = text;
            self.controls_version += 1;
            self.holds.clear();
        }
    }

    fn touch(&mut self, client: u32, kind: &str, id: u64, x: f32, y: f32) {
        let at = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        let found = self.held.iter().position(|h| h.client == client && h.id == id);
        match (kind, found) {
            ("tb", None) => {
                let finger = (FIRST_FINGER..).find(|f| !self.held.iter().any(|h| h.finger == *f)).unwrap_or(FIRST_FINGER);
                self.held.push(Held { client, id, finger, at });
                self.touches.push((finger, TouchPhase::Began, at.0, at.1));
            }
            ("tm", Some(i)) => {
                self.held[i].at = at;
                self.touches.push((self.held[i].finger, TouchPhase::Moved, at.0, at.1));
            }
            ("te", Some(i)) => {
                let h = self.held.remove(i);
                self.touches.push((h.finger, TouchPhase::Ended, at.0, at.1));
            }
            _ => {}
        }
    }
}

fn json_text(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| json_text(s)).collect::<Vec<_>>().join(","))
}

pub fn controls_message(game: &str, actions: &[ActionInfo], editing: bool) -> String {
    let items: Vec<String> = actions
        .iter()
        .map(|a| {
            let (kind, x, y) = match a.action {
                Action::Touch(x, y) => ("touch", x, y),
                Action::Stick(x, y) => ("stick", x, y),
                Action::Tilt => ("tilt", 0.0, 0.0),
                Action::Rotate => ("rotate", 0.0, 0.0),
                Action::Save(_) => ("save", 0.0, 0.0),
                Action::Load(_) => ("load", 0.0, 0.0),
            };
            format!(
                "{{\"kind\":\"{kind}\",\"x\":{x:.4},\"y\":{y:.4},\"label\":{},\"pad\":{},\"keys\":{}}}",
                json_text(&a.label),
                json_list(&a.gamepad),
                json_list(&a.keyboard)
            )
        })
        .collect();
    format!("c {{\"game\":{},\"editing\":{editing},\"actions\":[{}]}}", json_text(game), items.join(","))
}

pub fn sync(shared: &Mutex<Shared>, host: &mut Host) {
    let Ok(mut sh) = shared.lock() else {
        return;
    };
    for c in sh.take_commands() {
        let _ = match c {
            Command::Press(i, down) => host.press_action(i, down),
            Command::Vector(i, x, y) => host.action_vector(i, x, y),
        };
    }
    if sh.clients > 0 {
        let text = controls_message(&sh.game, &host.actions(), host.editing());
        sh.set_controls(text);
    }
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
    let shared = Arc::new(Mutex::new(Shared { display: (640, 960), orientation: 1, ..Default::default() }));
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
    let client = match shared.lock() {
        Ok(mut sh) => {
            sh.clients += 1;
            sh.next_client = sh.next_client.wrapping_add(1);
            sh.next_client
        }
        Err(_) => return Err("the phone link state is unavailable".into()),
    };
    announce("connected");
    let r = websocket(&mut s, &shared, client);
    if let Ok(mut sh) = shared.lock() {
        sh.clients = sh.clients.saturating_sub(1);
        if sh.clients == 0 {
            sh.gravity = None;
            sh.rotation = [0.0; 3];
        }
        sh.release_client(client);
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
    } else if b.len() <= u16::MAX as usize {
        frame.push(126);
        frame.extend_from_slice(&(b.len() as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(b.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(b);
    s.write_all(&frame).and_then(|_| s.flush()).map_err(|e| e.to_string())
}

fn websocket(s: &mut Tls, shared: &Arc<Mutex<Shared>>, client: u32) -> Result<(), String> {
    let mut sent = (0, 0, 0);
    let mut sent_controls = 0;
    loop {
        let (now, controls) = shared
            .lock()
            .map(|sh| ((sh.display.0, sh.display.1, sh.orientation), (sh.controls_version != sent_controls).then(|| (sh.controls_version, sh.controls.clone()))))
            .unwrap_or(((640, 960, 1), None));
        if now != sent {
            send_text(s, &format!("d {} {} {}", now.0, now.1, now.2))?;
            sent = now;
        }
        if let Some((version, text)) = controls {
            send_text(s, &text)?;
            sent_controls = version;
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
            0x1 => {
                let text = String::from_utf8_lossy(&payload);
                if let Ok(mut sh) = shared.lock() {
                    for line in text.lines() {
                        handle_message(line, &mut sh, client);
                    }
                }
            }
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

fn handle_message(text: &str, sh: &mut Shared, client: u32) {
    let mut it = text.split_whitespace();
    let kind = it.next().unwrap_or_default();
    let nums: Vec<f64> = it.filter_map(|v| v.parse().ok()).collect();
    match (kind, nums.as_slice()) {
        ("m", [gx, gy, gz, rx, ry, rz]) => {
            sh.gravity = Some([*gx, *gy, *gz]);
            sh.rotation = [*rx, *ry, *rz];
        }
        ("tb" | "tm" | "te", [id, x, y]) if id.is_finite() && *id >= 0.0 => sh.touch(client, kind, *id as u64, *x as f32, *y as f32),
        ("ap", [i, down]) if action_index(*i) => sh.press(client, *i as usize, *down != 0.0),
        ("av", [i, x, y]) if action_index(*i) && x.is_finite() && y.is_finite() => sh.vector(client, *i as usize, *x as f32, *y as f32),
        _ => {}
    }
}

fn action_index(v: f64) -> bool {
    v.is_finite() && (0.0..MAX_ACTIONS).contains(&v) && v.fract() == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(sh: &mut Shared, client: u32, lines: &str) -> Vec<(u32, TouchPhase, f32, f32)> {
        for l in lines.lines() {
            handle_message(l, sh, client);
        }
        std::mem::take(&mut sh.touches)
    }

    #[test]
    fn every_finger_is_a_separate_touch() {
        let mut sh = Shared::default();
        let down = feed(&mut sh, 1, "tb 7 0.25 0.5
tb 9 0.75 0.5");
        assert_eq!(down, vec![(FIRST_FINGER, TouchPhase::Began, 0.25, 0.5), (FIRST_FINGER + 1, TouchPhase::Began, 0.75, 0.5)]);
        assert_eq!(sh.held_points(), vec![(0.25, 0.5), (0.75, 0.5)]);
        let moved = feed(&mut sh, 1, "tm 9 0.8 0.4
tm 3 0.1 0.1");
        assert_eq!(moved, vec![(FIRST_FINGER + 1, TouchPhase::Moved, 0.8, 0.4)]);
        let up = feed(&mut sh, 1, "te 7 0.3 0.5");
        assert_eq!(up, vec![(FIRST_FINGER, TouchPhase::Ended, 0.3, 0.5)]);
        let again = feed(&mut sh, 1, "tb 11 2 -1");
        assert_eq!(again, vec![(FIRST_FINGER, TouchPhase::Began, 1.0, 0.0)]);
    }

    #[test]
    fn a_closed_client_lifts_its_fingers_only() {
        let mut sh = Shared::default();
        feed(&mut sh, 1, "tb 1 0.1 0.1");
        feed(&mut sh, 2, "tb 1 0.9 0.9");
        sh.release_client(1);
        assert_eq!(std::mem::take(&mut sh.touches), vec![(FIRST_FINGER, TouchPhase::Ended, 0.1, 0.1)]);
        assert_eq!(sh.held_points(), vec![(0.9, 0.9)]);
    }

    fn commands(sh: &mut Shared, client: u32, lines: &str) -> Vec<Command> {
        feed(sh, client, lines);
        sh.take_commands()
    }

    #[test]
    fn button_presses_are_held_once_per_client() {
        let mut sh = Shared::default();
        assert_eq!(commands(&mut sh, 1, "ap 2 1\nap 2 1\nap 0 1"), vec![Command::Press(2, true), Command::Press(0, true)]);
        assert_eq!(commands(&mut sh, 2, "ap 2 1"), vec![Command::Press(2, true)]);
        assert_eq!(commands(&mut sh, 1, "ap 2 0\nap 2 0\nap 5 0"), vec![Command::Press(2, false)]);
        assert!(commands(&mut sh, 1, "ap -1 1\nap 1.5 1\nap 99999 1\nap x 1\nap 3\nap NaN 1").is_empty());
    }

    #[test]
    fn stick_vectors_coalesce_clamp_and_release() {
        let mut sh = Shared::default();
        assert!(commands(&mut sh, 1, "av 4 0 0").is_empty());
        assert_eq!(commands(&mut sh, 1, "av 4 0.2 0.1\nav 4 0.5 -3"), vec![Command::Vector(4, 0.5, -1.0)]);
        assert_eq!(commands(&mut sh, 1, "av 4 0.5 0.5\nav 6 1 0\nav 4 0 0"), vec![Command::Vector(4, 0.5, 0.5), Command::Vector(6, 1.0, 0.0), Command::Vector(4, 0.0, 0.0)]);
        assert!(commands(&mut sh, 1, "av 4 0 0\nav 4 inf 0\nav 4 0.3").is_empty());
    }

    #[test]
    fn a_closed_client_releases_its_buttons_and_sticks() {
        let mut sh = Shared::default();
        commands(&mut sh, 1, "ap 1 1\nav 3 0.4 0.4");
        commands(&mut sh, 2, "ap 1 1");
        sh.release_client(1);
        assert_eq!(sh.take_commands(), vec![Command::Press(1, false), Command::Vector(3, 0.0, 0.0)]);
        assert!(commands(&mut sh, 1, "ap 1 0").is_empty());
        assert_eq!(commands(&mut sh, 2, "ap 1 0"), vec![Command::Press(1, false)]);
    }

    #[test]
    fn a_new_action_list_forgets_held_controls() {
        let mut sh = Shared::default();
        sh.set_controls("c 1".into());
        let first = sh.controls_version;
        commands(&mut sh, 1, "ap 0 1");
        sh.set_controls("c 1".into());
        assert_eq!(sh.controls_version, first);
        assert_eq!(commands(&mut sh, 1, "ap 0 0"), vec![Command::Press(0, false)]);
        commands(&mut sh, 1, "ap 0 1");
        sh.set_controls("c 2".into());
        assert_eq!(sh.controls_version, first + 1);
        assert!(commands(&mut sh, 1, "ap 0 0").is_empty());
    }

    #[test]
    fn the_action_list_is_json() {
        let actions = vec![
            ActionInfo { action: Action::Touch(0.25, 0.5), label: "TOUCH 25,50".into(), keyboard: vec!["K".into()], gamepad: vec!["A".into()] },
            ActionInfo { action: Action::Stick(0.1, 0.8), label: "STICK 10,80".into(), keyboard: vec!["WASD".into()], gamepad: vec![] },
            ActionInfo { action: Action::Touch(1.0, 0.0), label: "TOUCH".into(), keyboard: vec!["\"".into(), "\\".into(), "\n".into()], gamepad: vec![] },
            ActionInfo { action: Action::Save(2), label: "SAVE 2".into(), keyboard: vec![], gamepad: vec![] },
        ];
        assert_eq!(
            controls_message("com.example.\"game\"", &actions, true),
            concat!(
                "c {\"game\":\"com.example.\\\"game\\\"\",\"editing\":true,\"actions\":[",
                "{\"kind\":\"touch\",\"x\":0.2500,\"y\":0.5000,\"label\":\"TOUCH 25,50\",\"pad\":[\"A\"],\"keys\":[\"K\"]},",
                "{\"kind\":\"stick\",\"x\":0.1000,\"y\":0.8000,\"label\":\"STICK 10,80\",\"pad\":[],\"keys\":[\"WASD\"]},",
                "{\"kind\":\"touch\",\"x\":1.0000,\"y\":0.0000,\"label\":\"TOUCH\",\"pad\":[],\"keys\":[\"\\\"\",\"\\\\\",\"\\u000a\"]},",
                "{\"kind\":\"save\",\"x\":0.0000,\"y\":0.0000,\"label\":\"SAVE 2\",\"pad\":[],\"keys\":[]}]}"
            )
        );
    }
}

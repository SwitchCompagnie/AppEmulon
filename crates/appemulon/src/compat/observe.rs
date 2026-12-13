use super::compare::{self, Image};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum LoadError {
    Encrypted,
    Arm64Only,
    Cpu(String),
    Missing(Vec<String>),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum End {
    Survived,
    Crashed { reason: String, at_s: f64 },
    Exited { code: i32, at_s: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    Content,
    Black,
    White,
    Uniform,
}

impl Look {
    pub fn blank(self) -> bool {
        self != Look::Content
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub at_s: f64,
    pub file: Option<String>,
    pub look: Option<Look>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub title: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub load_error: Option<LoadError>,
    pub missing: Vec<String>,
    pub frames: u64,
    pub fps_max: f64,
    pub fps_last: f64,
    pub run_s: f64,
    pub end: End,
    pub shots: Vec<Shot>,
    pub changing: bool,
    pub open_alerts: Vec<Alert>,
    pub problems: Vec<String>,
    #[serde(default)]
    pub called: Vec<String>,
}

impl Observation {
    pub fn not_run(load_error: LoadError) -> Observation {
        Observation {
            load_error: Some(load_error),
            missing: Vec::new(),
            frames: 0,
            fps_max: 0.0,
            fps_last: 0.0,
            run_s: 0.0,
            end: End::Survived,
            shots: Vec::new(),
            changing: false,
            open_alerts: Vec::new(),
            problems: Vec::new(),
            called: Vec::new(),
        }
    }

    pub fn last_shot(&self) -> Option<&str> {
        self.shots.iter().rev().find_map(|s| s.file.as_deref())
    }
}

pub const METHOD_PREFIX: &str = "@selector(";

pub fn method_item(sel: &str) -> String {
    if method_start(sel) == Some(0) {
        sel.to_string()
    } else {
        format!("{METHOD_PREFIX}{sel})")
    }
}

pub fn order_missing(items: Vec<String>) -> Vec<String> {
    let mut concrete: Vec<String> = items.iter().filter(|s| !s.starts_with(METHOD_PREFIX)).cloned().collect();
    let mut methods: Vec<String> = items.into_iter().filter(|s| s.starts_with(METHOD_PREFIX)).collect();
    concrete.sort();
    concrete.dedup();
    methods.sort();
    methods.dedup();
    concrete.extend(methods);
    concrete
}

fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.find(key).map(|i| &line[i + key.len()..])
}

fn missing_import(line: &str) -> String {
    for key in ["missing Objective-C class ", "missing Objective-C metaclass ", "missing exception type for class "] {
        if let Some(rest) = after(line, key) {
            return rest.split_whitespace().next().unwrap_or(rest).to_string();
        }
    }
    line.trim().to_string()
}

pub fn parse_check(output: &str, success: bool) -> (Option<LoadError>, Vec<String>) {
    let mut missing = Vec::new();
    let mut unresolved = Vec::new();
    let mut in_unresolved = false;
    let mut error: Option<String> = None;
    let mut panic: Option<String> = None;
    for raw in output.lines() {
        let line = raw.trim_end();
        if let Some(sel) = line.strip_prefix("not implemented method: ") {
            missing.push(method_item(sel.trim()));
            continue;
        }
        if let Some(name) = line.strip_prefix("not implemented: ") {
            missing.push(name.trim().to_string());
            continue;
        }
        if in_unresolved && line.starts_with("  ") {
            unresolved.push(missing_import(line));
            continue;
        }
        in_unresolved = false;
        if let Some(e) = line.strip_prefix("error: ") {
            if e.starts_with("unresolved imports:") {
                in_unresolved = true;
            } else if error.is_none() {
                error = Some(e.to_string());
            }
        } else if let Some(p) = line.strip_prefix("appemulon: ") {
            if panic.is_none() && !p.starts_with("  ") {
                panic = Some(p.to_string());
            }
        }
    }
    let missing = order_missing(missing);
    if !unresolved.is_empty() {
        let mut u = unresolved;
        u.sort();
        u.dedup();
        return (Some(LoadError::Missing(u)), missing);
    }
    if success {
        return (None, missing);
    }
    let text = error.or(panic).unwrap_or_else(|| "the emulator stopped without a report".into());
    let lower = text.to_lowercase();
    let e = if lower.contains("fairplay") {
        LoadError::Encrypted
    } else if lower.contains("unsupported cpu") && lower.contains("arm64") {
        LoadError::Arm64Only
    } else if lower.contains("unsupported cpu") {
        LoadError::Cpu(text)
    } else {
        LoadError::Failed(short_reason(&text))
    };
    (Some(e), missing)
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    if let Some(i) = out.rfind(' ').filter(|i| *i > max / 2) {
        out.truncate(i);
    }
    out.push('…');
    out
}

pub fn short_reason(msg: &str) -> String {
    let msg = msg.trim();
    let msg = msg.strip_prefix("guest crash: ").unwrap_or(msg);
    if let Some(rest) = after(msg, "called unimplemented function ") {
        let name = rest.split(" from ").next().unwrap_or(rest).trim();
        return format!("{}() not implemented", name.trim_start_matches('_'));
    }
    if let Some(rest) = after(msg, "the app used the constant ") {
        let name = rest.split(',').next().unwrap_or(rest).trim();
        return format!("constant {} not implemented", name.trim_start_matches('_'));
    }
    if msg.contains("unrecognized selector sent to") {
        let text = after(msg, "reason: '").unwrap_or(msg);
        let method = text.split(": unrecognized").next().unwrap_or(text);
        let method = method_start(method).map(|i| &method[i..]).unwrap_or(method);
        return format!("{} not implemented", cut(method, 80));
    }
    if let Some(rest) = after(msg, "Terminating app due to uncaught exception ") {
        return cut(&format!("uncaught exception {rest}"), 90);
    }
    if let Some(rest) = after(msg, "guest memory fault: ") {
        return format!("memory fault ({})", cut(rest.split(" at 0x").next().unwrap_or(rest), 60));
    }
    let mut end = msg.len();
    for key in [" from 0x", " at 0x", " at pc ", " (crates", " (src"] {
        if let Some(i) = msg.find(key) {
            end = end.min(i);
        }
    }
    cut(&msg[..end], 90)
}

fn method_start(text: &str) -> Option<usize> {
    match (text.rfind("-["), text.rfind("+[")) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

pub fn runtime_missing(line: &str) -> Option<String> {
    if let Some(rest) = line.trim().strip_prefix("[unimplemented] ") {
        let (kind, what) = rest.split_once(' ')?;
        return match kind {
            "function" => Some(what.split(" from ").next().unwrap_or(what).trim().to_string()),
            "constant" | "class" | "method" => Some(what.trim().to_string()),
            _ => None,
        };
    }
    if let Some(rest) = after(line, "called unimplemented function ") {
        return Some(rest.split(" from ").next().unwrap_or(rest).trim().to_string());
    }
    if let Some(rest) = after(line, "the app used the constant ") {
        return Some(rest.split(',').next().unwrap_or(rest).trim().to_string());
    }
    if line.contains("unrecognized selector sent to") {
        let text = after(line, "reason: '").unwrap_or(line);
        let method = text.split(": unrecognized").next().unwrap_or(text).trim();
        if let Some(i) = method_start(method) {
            return Some(method[i..].to_string());
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct AlertLine {
    event: String,
    id: u32,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    message: String,
}

#[derive(Debug, Default)]
pub struct RunLog {
    pub frames: u64,
    pub fps: Vec<f64>,
    pub last_t: f64,
    pub end_t: Option<f64>,
    pub crash: Option<String>,
    pub missing: Vec<String>,
    pub problems: Vec<String>,
    alerts: BTreeMap<u32, Alert>,
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|t| t.strip_prefix(key))
}

impl RunLog {
    pub fn line(&mut self, line: &str) {
        let l = line.trim_end();
        if let Some(rest) = l.strip_prefix("[stats] end ") {
            if let Some(t) = field(rest, "t=").and_then(|t| t.trim_end_matches('s').parse::<f64>().ok()) {
                self.end_t = Some(t);
                self.last_t = self.last_t.max(t);
            }
            if let Some(f) = field(rest, "frames=").and_then(|f| f.parse::<u64>().ok()) {
                self.frames = self.frames.max(f);
            }
            return;
        }
        if let Some((frames, fps)) = super::run::parse_stats(l) {
            self.frames = self.frames.max(frames);
            self.fps.push(fps);
            if let Some(t) = l.strip_prefix("[stats] t=").and_then(|r| r.split('s').next()).and_then(|t| t.parse::<f64>().ok()) {
                self.last_t = self.last_t.max(t);
            }
            return;
        }
        if let Some(json) = l.strip_prefix("[alert] ") {
            if let Ok(a) = serde_json::from_str::<AlertLine>(json) {
                if a.event == "show" && a.kind != "sheet" {
                    self.alerts.insert(a.id, Alert { title: a.title, message: a.message });
                } else if a.event == "dismiss" {
                    self.alerts.remove(&a.id);
                }
            }
            return;
        }
        if let Some(m) = runtime_missing(l) {
            if !self.missing.contains(&m) {
                self.missing.push(m);
            }
        }
        if super::run::is_problem(l) && self.problems.len() < 20 {
            let p: String = l.trim().chars().take(400).collect();
            if !self.problems.contains(&p) {
                self.problems.push(p);
            }
        }
        if self.crash.is_none() {
            if let Some(p) = l.strip_prefix("appemulon: ") {
                if !p.starts_with(' ') {
                    self.crash = Some(p.to_string());
                }
            } else if let Some(e) = l.strip_prefix("error: ") {
                self.crash = Some(e.to_string());
            }
        }
    }

    pub fn open_alerts(&self) -> Vec<Alert> {
        self.alerts.values().cloned().collect()
    }
}

pub fn look(img: &Image) -> Look {
    let px: Vec<&[u8]> = img.rgba.chunks_exact(4).step_by(2).collect();
    if px.is_empty() {
        return Look::Black;
    }
    let n = px.len() as f64;
    let mut mean = [0f64; 3];
    for p in &px {
        for c in 0..3 {
            mean[c] += p[c] as f64;
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    let near = px.iter().filter(|p| (0..3).all(|c| (p[c] as f64 - mean[c]).abs() <= 10.0)).count() as f64;
    if near / n < 0.995 {
        return Look::Content;
    }
    let lum = (mean[0] + mean[1] + mean[2]) / 3.0;
    if lum < 24.0 {
        Look::Black
    } else if lum > 232.0 {
        Look::White
    } else {
        Look::Uniform
    }
}

pub fn differs(a: &Image, b: &Image) -> bool {
    if (a.width, a.height) != (b.width, b.height) {
        return true;
    }
    compare::diff(a, b, 32, 6).0 > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Image {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let c = f(x, y);
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        Image { width: w, height: h, rgba }
    }

    #[test]
    fn classifies_blank_and_content_frames() {
        assert_eq!(look(&img(64, 64, |_, _| [0, 0, 0])), Look::Black);
        assert_eq!(look(&img(64, 64, |_, _| [255, 255, 250])), Look::White);
        assert_eq!(look(&img(64, 64, |_, _| [40, 90, 200])), Look::Uniform);
        assert_eq!(look(&img(64, 64, |x, _| if x < 32 { [0, 0, 0] } else { [200, 30, 30] })), Look::Content);
        let a = img(64, 64, |x, y| if x > 40 && y > 40 { [255, 255, 255] } else { [0, 0, 0] });
        assert_eq!(look(&a), Look::Content);
        assert!(!differs(&a, &a));
        assert!(differs(&a, &img(64, 64, |_, _| [0, 0, 0])));
        assert!(differs(&a, &img(32, 64, |_, _| [0, 0, 0])));
    }

    #[test]
    fn reads_check_output() {
        let ok = "not implemented: _umask\nnot implemented method: addConstraint:\nnot implemented method: -[GKPeerPickerController show]\nnot implemented: _fdopen\nnot implemented method: +[UIView layerClass]\nok: the app loads\n";
        assert_eq!(parse_check(ok, true), (None, ["+[UIView layerClass]", "-[GKPeerPickerController show]", "_fdopen", "_umask", "@selector(addConstraint:)"].map(String::from).to_vec()));
        let missing = "error: unresolved imports:\n  missing Objective-C class GKLocalPlayer\n  missing Objective-C metaclass ADBannerView\n";
        assert_eq!(parse_check(missing, false).0, Some(LoadError::Missing(vec!["ADBannerView".into(), "GKLocalPlayer".into()])));
        assert_eq!(parse_check("error: fairplay encryption active (cryptid=1); decrypted binary required\n", false).0, Some(LoadError::Encrypted));
        assert_eq!(parse_check("error: unsupported cpu Arm64: only armv6/armv7 binaries can run\n", false).0, Some(LoadError::Arm64Only));
        assert_eq!(parse_check("appemulon: guest crash: called unimplemented function _foo from 0x1234\n  r0 = 0\n", false).0, Some(LoadError::Failed("foo() not implemented".into())));
    }

    #[test]
    fn shortens_crash_reasons() {
        assert_eq!(short_reason("guest crash: called unimplemented function _SecTrustEvaluate from 0x3f2a1 in Game"), "SecTrustEvaluate() not implemented");
        assert_eq!(short_reason("guest crash: the app used the constant _kCFProxyTypeKey, which is not implemented yet"), "constant kCFProxyTypeKey not implemented");
        assert_eq!(
            short_reason("guest crash: Terminating app due to uncaught exception 'NSInvalidArgumentException', reason: '-[UIView fooBar:]: unrecognized selector sent to instance 0x1234'"),
            "-[UIView fooBar:] not implemented"
        );
        let abort = "guest crash: abort() called (last Objective-C exception raised: NSInvalidArgumentException: -[AVPlayerLayer setPlayer:]: unrecognized selector sent to instance 0x1524e090)";
        assert_eq!(short_reason(abort), "-[AVPlayerLayer setPlayer:] not implemented");
        assert_eq!(runtime_missing(abort), Some("-[AVPlayerLayer setPlayer:]".to_string()));
        assert_eq!(runtime_missing("[unimplemented] function _umask from 0x10 in Game"), Some("_umask".to_string()));
        assert_eq!(runtime_missing("[unimplemented] method -[UIView fooBar:]"), Some("-[UIView fooBar:]".to_string()));
        assert_eq!(runtime_missing("[unimplemented] constant kFoo"), Some("kFoo".to_string()));
        assert_eq!(runtime_missing("[unimplemented] class GKFoo"), Some("GKFoo".to_string()));
        assert_eq!(short_reason("guest memory fault: access of 4 bytes at 0x00000010"), "memory fault (access of 4 bytes)");
        assert_eq!(short_reason("guest crash: READ_UNMAPPED at pc 0x5bb674"), "READ_UNMAPPED");
        assert!(short_reason(&"word ".repeat(60)).chars().count() <= 91);
    }

    #[test]
    fn follows_a_run_log() {
        let mut r = RunLog::default();
        for l in [
            "[stats] t=5.0s calls=10 guest=1.00s threads=2 thread_time=0.10s frames=120 fps=24.0",
            "[alert] {\"event\":\"show\",\"kind\":\"alert\",\"id\":4096,\"title\":\"Network error\",\"message\":\"Cannot connect\",\"buttons\":[\"OK\"]}",
            "[alert] {\"event\":\"show\",\"kind\":\"alert\",\"id\":8192,\"title\":\"Hi\",\"message\":\"\",\"buttons\":[]}",
            "[alert] {\"event\":\"dismiss\",\"id\":8192}",
            "[stats] end t=7.5s frames=150",
            "appemulon: guest crash: called unimplemented function _umask from 0x10",
            "appemulon:   frame 0x1",
        ] {
            r.line(l);
        }
        assert_eq!(r.frames, 150);
        assert_eq!(r.end_t, Some(7.5));
        assert_eq!(r.last_t, 7.5);
        assert_eq!(r.crash.as_deref(), Some("guest crash: called unimplemented function _umask from 0x10"));
        assert_eq!(r.missing, vec!["_umask".to_string()]);
        assert_eq!(r.open_alerts(), vec![Alert { title: "Network error".into(), message: "Cannot connect".into() }]);
    }
}

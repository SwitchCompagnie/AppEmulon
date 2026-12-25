use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOG_LIMIT: usize = 4 << 20;

#[derive(Default, Clone)]
pub struct PhoneLink {
    pub url: Option<String>,
    pub error: Option<String>,
    pub connected: u32,
}

pub struct Running {
    pub index: usize,
    pub started: Instant,
    pub uses_phone: bool,
    child: Child,
    log: Arc<Mutex<String>>,
    phone: Arc<Mutex<PhoneLink>>,
}

pub struct Finished {
    pub index: usize,
    pub success: bool,
    pub stopped_by_user: bool,
    pub log: String,
    pub played: Duration,
}

fn emulator_exe() -> PathBuf {
    let name = format!("appemulon{}", std::env::consts::EXE_SUFFIX);
    match std::env::current_exe() {
        Ok(p) => p.with_file_name(name),
        Err(_) => PathBuf::from(name),
    }
}

fn note_phone(line: &str, phone: &Arc<Mutex<PhoneLink>>) {
    let Some(rest) = line.strip_prefix("[phone] ") else { return };
    let Ok(mut p) = phone.lock() else { return };
    match rest.trim() {
        "connected" => p.connected += 1,
        "disconnected" => p.connected = p.connected.saturating_sub(1),
        other => match other.strip_prefix("unavailable: ") {
            Some(e) => p.error = Some(e.to_string()),
            None if other.starts_with("https://") => p.url = Some(other.to_string()),
            None => {}
        },
    }
}

fn pump<R: Read + Send + 'static>(r: R, log: Arc<Mutex<String>>, phone: Arc<Mutex<PhoneLink>>) {
    std::thread::spawn(move || {
        let reader = BufReader::new(r);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            note_phone(&line, &phone);
            let Ok(mut l) = log.lock() else { break };
            l.push_str(&line);
            l.push('\n');
            if l.len() > LOG_LIMIT {
                let cut = l.len() - LOG_LIMIT / 2;
                let cut = (cut..l.len()).find(|i| l.is_char_boundary(*i)).unwrap_or(cut);
                l.replace_range(..cut, "[... earlier output trimmed ...]\n");
            }
        }
    });
}

pub fn emulator_signature() -> String {
    let Ok(md) = std::fs::metadata(emulator_exe()) else { return String::new() };
    let t = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    format!("{}-{t}", md.len())
}

pub fn check(app: &Path, work: &Path) -> (bool, String) {
    let mut cmd = Command::new(emulator_exe());
    cmd.arg("check").arg(app).arg("--work").arg(work).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(out) => {
            let mut log = String::from_utf8_lossy(&out.stdout).into_owned();
            log.push_str(&String::from_utf8_lossy(&out.stderr));
            (out.status.success(), log)
        }
        Err(e) => (false, format!("error: could not start the emulator: {e}")),
    }
}

pub struct LaunchOptions<'a> {
    pub uses_phone: bool,
    pub tilt_angle: u32,
    pub render_scale: u32,
    pub network: bool,
    pub language: &'a str,
    pub time_zone: &'a str,
    pub device: &'a str,
}

pub fn launch(index: usize, app: &Path, work: &Path, opts: &LaunchOptions) -> Result<Running, String> {
    let LaunchOptions { uses_phone, tilt_angle, render_scale, network, language, time_zone, device } = *opts;
    let exe = emulator_exe();
    if !exe.exists() {
        return Err(format!("the emulator executable was not found next to the launcher ({})", exe.display()));
    }
    let mut cmd = Command::new(&exe);
    cmd.arg("run").arg(app).arg("--work").arg(work).arg("--tilt-angle").arg(tilt_angle.to_string()).arg("--render-scale").arg(render_scale.to_string()).arg("--language").arg(language).arg("--timezone").arg(time_zone).arg("--device").arg(device);
    if uses_phone {
        cmd.arg("--phone");
    }
    if network {
        cmd.arg("--network");
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", exe.display()))?;
    let log = Arc::new(Mutex::new(String::new()));
    let phone = Arc::new(Mutex::new(PhoneLink::default()));
    if let Some(out) = child.stdout.take() {
        pump(out, log.clone(), phone.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, log.clone(), phone.clone());
    }
    Ok(Running { index, started: Instant::now(), uses_phone, child, log, phone })
}

impl Running {
    pub fn phone(&self) -> PhoneLink {
        self.phone.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn poll(&mut self) -> Option<Finished> {
        match self.child.try_wait() {
            Ok(Some(status)) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let log = self.log.lock().map(|l| l.clone()).unwrap_or_default();
                Some(Finished { index: self.index, success: status.success(), stopped_by_user: false, log, played: self.started.elapsed() })
            }
            Ok(None) => None,
            Err(e) => Some(Finished { index: self.index, success: false, stopped_by_user: false, log: format!("could not query the emulator process: {e}"), played: self.started.elapsed() }),
        }
    }

    pub fn stop(&mut self) -> Finished {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let log = self.log.lock().map(|l| l.clone()).unwrap_or_default();
        Finished { index: self.index, success: true, stopped_by_user: true, log, played: self.started.elapsed() }
    }
}

#[derive(Clone)]
pub struct Report {
    pub missing: Vec<String>,
    pub summary: String,
    pub unsupported: bool,
    pub damaged: bool,
}

fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.find(marker).map(|i| &line[i + marker.len()..])
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

pub fn analyze(log: &str) -> Report {
    let mut missing = Vec::new();
    let mut crash: Option<String> = None;
    let mut error: Option<String> = None;
    for line in log.lines() {
        let line = line.trim();
        if let Some(rest) = after(line, "called unimplemented function ") {
            let name = rest.split(" from ").next().unwrap_or(rest).trim_start_matches('_');
            push_unique(&mut missing, format!("Function {name}()"));
        } else if let Some(rest) = after(line, "the app used the constant ") {
            let name = rest.split(',').next().unwrap_or(rest).trim();
            push_unique(&mut missing, format!("Constant {name}"));
        } else if let Some(rest) = after(line, "missing Objective-C class ") {
            let name = rest.split_whitespace().next().unwrap_or(rest);
            push_unique(&mut missing, format!("Class {name}"));
        } else if line.contains("unrecognized selector sent to") {
            let text = after(line, "reason: '").unwrap_or(line);
            let method = text.split(": unrecognized").next().unwrap_or(text);
            push_unique(&mut missing, format!("Method {method}"));
        } else if line.contains(" is not implemented") || line.contains("are not implemented") {
            let text = after(line, "guest crash: ").unwrap_or(line);
            push_unique(&mut missing, text.to_string());
        } else if crash.is_none() {
            if let Some(rest) = after(line, "guest crash: ") {
                crash = Some(rest.to_string());
            } else if let Some(rest) = after(line, "guest memory fault: ") {
                crash = Some(format!("memory fault: {rest}"));
            } else if let Some(rest) = line.strip_prefix("error: ") {
                error = Some(rest.to_string());
            }
        }
    }
    if !missing.is_empty() {
        let summary = format!("Uses {} feature{} AppEmulon does not implement yet", missing.len(), if missing.len() == 1 { "" } else { "s" });
        return Report { missing, summary, unsupported: true, damaged: false };
    }
    if let Some(e) = error {
        if e.contains("fairplay") {
            return Report { missing, summary: "The executable is FairPlay-encrypted; a decrypted copy is required".into(), unsupported: true, damaged: false };
        }
        return Report { missing, summary: e, unsupported: false, damaged: false };
    }
    match crash {
        Some(c) if c.starts_with("the app file is damaged") => Report { missing, summary: "The app file is damaged (its code does not match its headers). Try another copy of this app.".into(), unsupported: false, damaged: true },
        Some(c) => Report { missing, summary: c, unsupported: false, damaged: false },
        None => Report { missing, summary: "The emulator stopped without a report".into(), unsupported: false, damaged: false },
    }
}

#[cfg(test)]
mod tests {
    use super::analyze;

    #[test]
    fn damaged_file() {
        let r = analyze("appemulon: guest crash: the app file is damaged: the Objective-C class at 0x15788c has no valid name
");
        assert!(r.damaged);
        assert!(!r.unsupported);
        assert!(r.missing.is_empty());
        assert!(r.summary.starts_with("The app file is damaged"));
    }

    #[test]
    fn unimplemented_function() {
        let r = analyze("appemulon: guest crash: called unimplemented function _mach_port_allocate from 0x385101
  r0 = 0x0
");
        assert!(r.unsupported);
        assert_eq!(r.missing, vec!["Function mach_port_allocate()".to_string()]);
    }

    #[test]
    fn missing_classes() {
        let r = analyze("error: unresolved imports:
  missing Objective-C class AVPlayer
  missing Objective-C metaclass NSURLProtocol
  missing Objective-C class UISearchBar (weak import)
");
        assert_eq!(r.missing, vec!["Class AVPlayer".to_string(), "Class UISearchBar".to_string()]);
    }

    #[test]
    fn unrecognized_selector() {
        let r = analyze("appemulon: guest crash: Terminating app due to uncaught exception 'NSInvalidArgumentException', reason: '-[NSCache setDelegate:]: unrecognized selector sent to instance 0x122043b0'
");
        assert_eq!(r.missing, vec!["Method -[NSCache setDelegate:]".to_string()]);
    }

    #[test]
    fn plain_crash() {
        let r = analyze("appemulon: guest crash: READ_UNMAPPED at pc 0x5bb674
");
        assert!(!r.unsupported);
        assert_eq!(r.summary, "READ_UNMAPPED at pc 0x5bb674");
    }

    #[test]
    fn encrypted() {
        let r = analyze("error: fairplay encryption active (cryptid=1); decrypted binary required
");
        assert!(r.unsupported);
        assert!(r.summary.contains("FairPlay"));
    }
}

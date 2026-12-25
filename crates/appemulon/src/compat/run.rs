use super::catalog::Game;
use super::report::{GameResult, Outcome};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_PROBLEMS: usize = 20;

pub struct Job {
    pub game: Game,
    pub slug: String,
    pub ipa: PathBuf,
}

pub struct Settings {
    pub exe: PathBuf,
    pub out: PathBuf,
    pub work: PathBuf,
    pub timeout: Duration,
    pub settle: Duration,
    pub keep_work: bool,
    pub turbo: bool,
}

#[derive(Default)]
struct Capture {
    frames: u64,
    fps: Vec<f64>,
    problems: Vec<String>,
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|t| t.strip_prefix(key))
}

pub fn parse_stats(line: &str) -> Option<(u64, f64)> {
    let rest = line.trim().strip_prefix("[stats] t=")?;
    let frames = field(rest, "frames=")?.parse().ok()?;
    let fps = field(rest, "fps=")?.parse().ok()?;
    Some((frames, fps))
}

pub fn is_problem(line: &str) -> bool {
    let l = line.trim_end();
    if l.starts_with("appemulon:   ") {
        return false;
    }
    l.starts_with("appemulon: ")
        || l.starts_with("error: ")
        || l.contains("guest crash:")
        || l.contains("guest memory fault:")
        || l.contains("called unimplemented function")
        || l.contains("unrecognized selector sent to")
}

impl Capture {
    fn line(&mut self, line: &str) {
        if let Some((frames, fps)) = parse_stats(line) {
            self.frames = self.frames.max(frames);
            self.fps.push(fps);
        } else if is_problem(line) && self.problems.len() < MAX_PROBLEMS {
            let l: String = line.trim().chars().take(400).collect();
            if !self.problems.contains(&l) {
                self.problems.push(l);
            }
        }
    }
}

fn pump<R: Read + Send + 'static>(r: R, log: Arc<Mutex<BufWriter<File>>>, cap: Arc<Mutex<Capture>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&buf);
            if let Ok(mut l) = log.lock() {
                let _ = l.write_all(line.as_bytes());
                if !line.ends_with('\n') {
                    let _ = l.write_all(b"\n");
                }
            }
            if let Ok(mut c) = cap.lock() {
                c.line(line.trim_end_matches(['\r', '\n']));
            }
        }
    })
}

fn failed(job: &Job, s: &Settings, started: Instant, msg: String) -> GameResult {
    let log = format!("logs/{}.log", job.slug);
    let _ = std::fs::write(s.out.join(&log), format!("{msg}\n"));
    GameResult {
        name: job.game.name.clone(),
        bundle_id: job.game.bundle_id.clone(),
        version: job.game.version.clone(),
        score: job.game.score,
        ipa: job.game.ipa.clone(),
        slug: job.slug.clone(),
        target_frame: job.game.frames,
        outcome: Outcome::FailedToStart,
        exit_code: None,
        duration_s: started.elapsed().as_secs_f64(),
        frames: 0,
        fps_max: 0.0,
        fps_last: 0.0,
        fps_samples: vec![],
        screenshot: None,
        log,
        problems: vec![msg],
    }
}

fn remove_dir(p: &Path) {
    if p.exists() {
        let _ = std::fs::remove_dir_all(p);
    }
}

pub fn run_one(job: &Job, s: &Settings) -> GameResult {
    let started = Instant::now();
    let work = s.work.join(&job.slug);
    remove_dir(&work.join("sandbox"));
    if let Err(e) = std::fs::create_dir_all(&work) {
        return failed(job, s, started, format!("cannot create {}: {e}", work.display()));
    }
    let shot_rel = format!("shots/{}.png", job.slug);
    let shot = s.out.join(&shot_rel);
    let _ = std::fs::remove_file(&shot);
    let log_rel = format!("logs/{}.log", job.slug);
    let log_file = match File::create(s.out.join(&log_rel)) {
        Ok(f) => f,
        Err(e) => return failed(job, s, started, format!("cannot create {}: {e}", s.out.join(&log_rel).display())),
    };
    let mut cmd = Command::new(&s.exe);
    cmd.arg("run")
        .arg(&job.ipa)
        .arg("--work")
        .arg(&work)
        .arg("--stats")
        .args(["--timezone", "UTC"])
        .arg("--screenshot")
        .arg(&shot)
        .arg("--screenshot-frame")
        .arg(job.game.frames.to_string());
    if s.turbo {
        cmd.arg("--turbo");
    }
    for t in &job.game.taps {
        cmd.arg(format!("--tap={t}"));
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return failed(job, s, started, format!("cannot start {}: {e}", s.exe.display())),
    };
    let log = Arc::new(Mutex::new(BufWriter::new(log_file)));
    let cap = Arc::new(Mutex::new(Capture::default()));
    let mut readers = Vec::new();
    if let Some(o) = child.stdout.take() {
        readers.push(pump(o, log.clone(), cap.clone()));
    }
    if let Some(e) = child.stderr.take() {
        readers.push(pump(e, log.clone(), cap.clone()));
    }
    let timeout = job.game.timeout.map(Duration::from_secs).unwrap_or(s.timeout);
    let mut shot_seen: Option<Instant> = None;
    let mut status = None;
    let mut reached = false;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                status = Some(st);
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if shot_seen.is_none() && shot.exists() {
            shot_seen = Some(Instant::now());
        }
        if shot_seen.is_some_and(|t| t.elapsed() >= s.settle) {
            reached = true;
            break;
        }
        if started.elapsed() >= timeout {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    for r in readers {
        let _ = r.join();
    }
    if let Ok(mut l) = log.lock() {
        let _ = l.flush();
    }
    if !s.keep_work {
        remove_dir(&work);
    }
    let cap = std::mem::take(&mut *cap.lock().unwrap_or_else(|p| p.into_inner()));
    let has_shot = shot.exists();
    let outcome = match status {
        Some(st) if st.success() => Outcome::Exited,
        Some(_) => Outcome::Crashed,
        None if reached || has_shot => Outcome::ReachedFrame,
        None => Outcome::Timeout,
    };
    GameResult {
        name: job.game.name.clone(),
        bundle_id: job.game.bundle_id.clone(),
        version: job.game.version.clone(),
        score: job.game.score,
        ipa: job.game.ipa.clone(),
        slug: job.slug.clone(),
        target_frame: job.game.frames,
        outcome,
        exit_code: status.and_then(|s| s.code()),
        duration_s: started.elapsed().as_secs_f64(),
        frames: cap.frames,
        fps_max: cap.fps.iter().copied().fold(0.0, f64::max),
        fps_last: cap.fps.last().copied().unwrap_or(0.0),
        fps_samples: cap.fps,
        screenshot: has_shot.then_some(shot_rel),
        log: log_rel,
        problems: cap.problems,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_stats_lines() {
        assert_eq!(parse_stats("[stats] t=12.5s calls=100 guest=1.00s threads=2 thread_time=0.10s frames=612 fps=59.8"), Some((612, 59.8)));
        assert_eq!(parse_stats("[stats] main at 0x1000 called from 0x2000"), None);
    }

    #[test]
    fn spots_problem_lines() {
        assert!(is_problem("appemulon: guest crash: READ_UNMAPPED at pc 0x5bb674"));
        assert!(is_problem("error: unresolved imports:"));
        assert!(!is_problem("appemulon:   frame 0x1234"));
        assert!(!is_problem("[stats] t=1.0s"));
    }
}

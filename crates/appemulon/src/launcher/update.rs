use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::ffi::OsString;
use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/SwitchCompagnie/AppEmulon/releases/latest";
const RELEASES: &str = "https://github.com/SwitchCompagnie/AppEmulon/releases";
const DOWNLOADS: &str = "https://github.com/SwitchCompagnie/AppEmulon/releases/download/";
const CACHE_FOR: u64 = 6 * 3600;
const START_GAP: u64 = 15 * 60;
const NOTE_FOR: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let s = text.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split_once('+').map_or(s, |(a, _)| a);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut parts = core.split('.');
        let mut nums = [0u64; 3];
        for n in &mut nums {
            let p = parts.next()?;
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *n = p.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre: Vec<String> = match pre {
            Some(p) => p.split('.').map(String::from).collect(),
            None => Vec::new(),
        };
        let numeric_with_zero = |i: &str| i.len() > 1 && i.starts_with('0') && i.bytes().all(|b| b.is_ascii_digit());
        if pre.iter().any(|i| i.is_empty() || numeric_with_zero(i) || !i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            return None;
        }
        Some(Version { core: nums, pre })
    }
}

fn ident_cmp(a: &str, b: &str) -> Ordering {
    let numeric = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    match (numeric(a), numeric(b)) {
        (true, true) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => self.pre.iter().zip(&other.pre).map(|(a, b)| ident_cmp(a, b)).find(|o| o.is_ne()).unwrap_or_else(|| self.pre.len().cmp(&other.pre.len())),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.core[0], self.core[1], self.core[2])?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub tag: String,
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.tag)
    }

    pub fn version_text(&self) -> String {
        self.version().map_or_else(|| self.tag.clone(), |v| v.to_string())
    }
}

pub fn parse_release(json: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("unreadable answer: {e}"))?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return Err("the latest release is not a stable one".into());
    }
    let tag = v["tag_name"].as_str().ok_or("the release has no tag")?.to_string();
    if Version::parse(&tag).is_none() {
        return Err(format!("the release tag {tag} is not a version"));
    }
    let page = v["html_url"].as_str().filter(|u| u.starts_with(RELEASES)).map_or_else(|| format!("{RELEASES}/tag/{tag}"), String::from);
    let assets = v["assets"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    let name = a["name"].as_str()?.to_string();
                    let size = a["size"].as_u64()?;
                    let url = a["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS))?.to_string();
                    Some(Asset { name, size, url })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release { tag, page, assets })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Windows,
    Linux,
    Mac,
}

impl Target {
    pub fn current() -> Option<Target> {
        if cfg!(windows) {
            Some(Target::Windows)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Target::Linux)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Target::Mac)
        } else {
            None
        }
    }

    fn asset_name(self, version: &Version) -> String {
        match self {
            Target::Windows => format!("AppEmulon-Setup-{version}.exe"),
            Target::Linux => format!("AppEmulon-{version}-x86_64.AppImage"),
            Target::Mac => format!("AppEmulon-{version}-macos-arm64.dmg"),
        }
    }
}

pub fn pick_asset(release: &Release, target: Target) -> Option<&Asset> {
    let name = target.asset_name(&release.version()?);
    release.assets.iter().find(|a| a.name == name && a.size > 0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    Setup { silent: bool },
    AppImage { path: PathBuf },
    DiskImage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Download { asset: Asset, dest: PathBuf, install: Install },
    OpenPage(String),
}

pub struct Host {
    pub target: Option<Target>,
    pub appimage: Option<PathBuf>,
    pub installed: bool,
    pub temp: PathBuf,
}

impl Host {
    pub fn current() -> Host {
        let installed = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("Uninstall.exe").is_file())).unwrap_or(false);
        Host { target: Target::current(), appimage: std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()), installed, temp: download_dir() }
    }
}

fn download_dir() -> PathBuf {
    std::env::temp_dir().join("AppEmulon-update")
}

pub fn action(release: &Release, host: &Host) -> Action {
    let page = Action::OpenPage(release.page.clone());
    let Some((target, asset)) = host.target.and_then(|t| pick_asset(release, t).map(|a| (t, a.clone()))) else { return page };
    match target {
        Target::Windows => Action::Download { dest: host.temp.join(&asset.name), asset, install: Install::Setup { silent: host.installed } },
        Target::Mac => Action::Download { dest: host.temp.join(&asset.name), asset, install: Install::DiskImage },
        Target::Linux => match host.appimage.as_ref().and_then(|p| p.parent().map(|d| (p, d))) {
            Some((path, dir)) => Action::Download { dest: dir.join(format!(".{}.part", asset.name)), asset, install: Install::AppImage { path: path.clone() } },
            None => page,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub quit: bool,
}

#[cfg(unix)]
fn make_executable(p: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(p: &Path) -> std::io::Result<()> {
    std::fs::metadata(p).map(|_| ())
}

pub fn finish(install: &Install, file: &Path) -> Result<Launch, String> {
    match install {
        Install::Setup { silent } => Ok(Launch { program: file.to_path_buf(), args: if *silent { vec!["/S".into()] } else { Vec::new() }, quit: true }),
        Install::AppImage { path } => {
            make_executable(file).map_err(|e| format!("could not make the new version executable: {e}"))?;
            std::fs::rename(file, path).map_err(|e| format!("could not replace {}: {e}", path.display()))?;
            Ok(Launch { program: path.clone(), args: Vec::new(), quit: true })
        }
        Install::DiskImage => Ok(Launch { program: PathBuf::from("open"), args: vec![file.as_os_str().to_os_string()], quit: false }),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    pub checked: u64,
    pub latest: Option<Release>,
    pub skipped: Option<String>,
}

impl Cache {
    pub fn load(file: &Path) -> Cache {
        std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        }
        std::fs::write(file, text).map_err(|e| format!("could not save the update check: {e}"))
    }

    pub fn due(&self, now: u64, gap: u64) -> bool {
        now < self.checked || now - self.checked >= gap
    }

    pub fn record(&mut self, release: Release, now: u64, manual: bool) {
        self.checked = now;
        self.latest = Some(release);
        if manual {
            self.skipped = None;
        }
    }

    pub fn offer(&self, current: &Version) -> Option<&Release> {
        let r = self.latest.as_ref()?;
        let v = r.version()?;
        (v > *current && self.skipped.as_deref() != Some(v.to_string().as_str())).then_some(r)
    }

    pub fn skip(&mut self, release: &Release) {
        self.skipped = Some(release.version_text());
    }
}

fn agent(total: Option<Duration>) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .timeout_global(total)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .tls_config(tls)
        .user_agent(format!("AppEmulon/{CURRENT}"))
        .build()
        .into()
}

pub fn fetch() -> Result<Release, String> {
    let mut resp = agent(Some(Duration::from_secs(10))).get(API).header("Accept", "application/vnd.github+json").call().map_err(|e| e.to_string())?;
    let text = resp.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| e.to_string())?;
    parse_release(&text)
}

fn download(asset: &Asset, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    }
    let mut resp = agent(None).get(&asset.url).call().map_err(|e| e.to_string())?;
    let mut reader = resp.body_mut().with_config().limit(asset.size).reader();
    let mut out = std::fs::File::create(dest).map_err(|e| format!("could not write {}: {e}", dest.display()))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("could not write {}: {e}", dest.display()))?;
        done += n as u64;
        progress(done, asset.size);
    }
    out.sync_all().map_err(|e| e.to_string())?;
    if done != asset.size {
        return Err(format!("the download is incomplete ({done} of {} bytes)", asset.size));
    }
    Ok(())
}

pub enum Phase {
    Idle,
    Checking { manual: bool },
    Downloading { version: String, done: u64, total: u64 },
    Failed(String),
    Waiting(String),
}

enum Event {
    Checked(Result<Release, String>, bool),
    Progress(u64, u64),
    Downloaded(Result<Launch, String>),
}

pub struct Updater {
    file: PathBuf,
    cache: Cache,
    current: Version,
    pub phase: Phase,
    pub check_error: Option<String>,
    pub note: Option<(String, Instant)>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    attempted: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Updater {
    pub fn new(data: &Path) -> Updater {
        let _ = std::fs::remove_dir_all(download_dir());
        let file = data.join("update.json");
        let (tx, rx) = channel();
        Updater { cache: Cache::load(&file), file, current: Version::parse(CURRENT).unwrap_or(Version { core: [0, 0, 0], pre: Vec::new() }), phase: Phase::Idle, check_error: None, note: None, tx, rx, attempted: 0 }
    }

    pub fn current(&self) -> &Version {
        &self.current
    }

    pub fn checked_at(&self) -> u64 {
        self.cache.checked
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Checking { .. } | Phase::Downloading { .. })
    }

    pub fn offer(&self) -> Option<Release> {
        self.cache.offer(&self.current).cloned()
    }

    pub fn quiet(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Checking { .. }) && self.offer().is_none()
    }

    pub fn check(&mut self, manual: bool, notify: impl Fn() + Send + 'static) {
        self.check_after(if manual { 0 } else { CACHE_FOR }, manual, notify);
    }

    pub fn check_on_start(&mut self, notify: impl Fn() + Send + 'static) {
        self.check_after(START_GAP, false, notify);
    }

    fn check_after(&mut self, gap: u64, manual: bool, notify: impl Fn() + Send + 'static) {
        let t = now();
        let tried_recently = t >= self.attempted && t - self.attempted < gap;
        if self.busy() || (!manual && (!self.cache.due(t, gap) || tried_recently)) {
            return;
        }
        self.attempted = t;
        self.phase = Phase::Checking { manual };
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new().name("appemulon-update-check".into()).spawn(move || {
            let _ = tx.send(Event::Checked(fetch(), manual));
            notify();
        });
        if spawned.is_err() {
            self.phase = Phase::Idle;
        }
    }

    pub fn skip(&mut self) {
        if let Some(r) = self.offer() {
            self.cache.skip(&r);
            let _ = self.cache.save(&self.file);
        }
    }

    pub fn start(&mut self, notify: impl Fn() + Send + 'static) -> Option<String> {
        let release = self.offer()?;
        let (asset, dest, install) = match action(&release, &Host::current()) {
            Action::OpenPage(url) => return Some(url),
            Action::Download { asset, dest, install } => (asset, dest, install),
        };
        self.phase = Phase::Downloading { version: release.version_text(), done: 0, total: asset.size };
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new().name("appemulon-update-download".into()).spawn(move || {
            let mut last: Option<Instant> = None;
            let mut progress = |done: u64, total: u64| {
                if done == total || last.is_none_or(|t| t.elapsed() >= Duration::from_millis(100)) {
                    last = Some(Instant::now());
                    let _ = tx.send(Event::Progress(done, total));
                    notify();
                }
            };
            let result = download(&asset, &dest, &mut progress).and_then(|()| finish(&install, &dest));
            if result.is_err() {
                let _ = std::fs::remove_file(&dest);
            }
            let _ = tx.send(Event::Downloaded(result));
            notify();
        });
        if spawned.is_err() {
            self.phase = Phase::Failed("could not start the download".into());
        }
        None
    }

    pub fn poll(&mut self) -> Option<Launch> {
        let mut launch = None;
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Checked(Ok(release), manual) => {
                    self.check_error = None;
                    self.cache.record(release, now(), manual);
                    if let Err(e) = self.cache.save(&self.file) {
                        self.check_error = Some(e);
                    }
                    if manual && self.offer().is_none() {
                        self.note = Some(("Up to date".into(), Instant::now()));
                    }
                    self.phase = Phase::Idle;
                }
                Event::Checked(Err(e), manual) => {
                    self.check_error = Some(e);
                    if manual {
                        self.note = Some(("Couldn't check".into(), Instant::now()));
                    }
                    self.phase = Phase::Idle;
                }
                Event::Progress(done, total) => {
                    if let Phase::Downloading { done: d, total: t, .. } = &mut self.phase {
                        *d = done;
                        *t = total;
                    }
                }
                Event::Downloaded(Ok(l)) => {
                    self.phase = if l.quit { Phase::Idle } else { Phase::Waiting("Open the disk image and drag AppEmulon into Applications".into()) };
                    launch = Some(l);
                }
                Event::Downloaded(Err(e)) => self.phase = Phase::Failed(e),
            }
        }
        if self.note.as_ref().is_some_and(|(_, t)| t.elapsed() >= NOTE_FOR) {
            self.note = None;
        }
        launch
    }

    pub fn fail(&mut self, error: String) {
        self.phase = Phase::Failed(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn release(tag: &str, names: &[&str]) -> Release {
        Release {
            tag: tag.into(),
            page: format!("{RELEASES}/tag/{tag}"),
            assets: names.iter().map(|n| Asset { name: n.to_string(), size: 1234, url: format!("{DOWNLOADS}{tag}/{n}") }).collect(),
        }
    }

    #[test]
    fn versions_order_like_semver() {
        assert!(v("v1.0.2") > v("1.0.1"));
        assert!(v("1.10.0") > v("1.9.9"));
        assert!(v("2.0.0") > v("1.99.99"));
        assert_eq!(v("v1.0.1"), v("1.0.1+build.5"));
        assert!(v("1.0.0") > v("1.0.0-rc.1"));
        let chain = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0"];
        for w in chain.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert_eq!(v("1.2.3-rc.1").to_string(), "1.2.3-rc.1");
        for bad in ["", "1.0", "1.0.0.0", "x1.0.0", "1..0", "1.0.0-", "1.0.0-a..b", "1.0.0-01", "1.a.0"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn parses_the_github_answer() {
        let json = r#"{"tag_name":"v1.0.2","html_url":"https://github.com/SwitchCompagnie/AppEmulon/releases/tag/v1.0.2","draft":false,"prerelease":false,
            "assets":[{"name":"AppEmulon-Setup-1.0.2.exe","size":9000,"browser_download_url":"https://github.com/SwitchCompagnie/AppEmulon/releases/download/v1.0.2/AppEmulon-Setup-1.0.2.exe"},
                      {"name":"evil.exe","size":10,"browser_download_url":"https://example.com/evil.exe"}]}"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.tag, "v1.0.2");
        assert_eq!(r.assets.len(), 1);
        assert_eq!(r.assets[0].size, 9000);
        assert!(parse_release(r#"{"tag_name":"v1.0.3","prerelease":true,"assets":[]}"#).is_err());
        assert!(parse_release(r#"{"tag_name":"v1.0.3","draft":true}"#).is_err());
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_err());
        let odd = parse_release(r#"{"tag_name":"v2.0.0","html_url":"https://example.com/x"}"#).unwrap();
        assert_eq!(odd.page, format!("{RELEASES}/tag/v2.0.0"));
    }

    #[test]
    fn picks_the_asset_for_each_platform() {
        let r = release("v1.2.0", &["AppEmulon-1.2.0-windows-x86_64.zip", "AppEmulon-Setup-1.2.0.exe", "AppEmulon-1.2.0-x86_64.AppImage", "AppEmulon-1.2.0-macos-arm64.dmg"]);
        assert_eq!(pick_asset(&r, Target::Windows).unwrap().name, "AppEmulon-Setup-1.2.0.exe");
        assert_eq!(pick_asset(&r, Target::Linux).unwrap().name, "AppEmulon-1.2.0-x86_64.AppImage");
        assert_eq!(pick_asset(&r, Target::Mac).unwrap().name, "AppEmulon-1.2.0-macos-arm64.dmg");
        let old = release("v1.2.0", &["AppEmulon-Setup-1.1.0.exe", "AppEmulon-1.2.0-windows-x86_64.zip"]);
        assert!(pick_asset(&old, Target::Windows).is_none());
        assert!(pick_asset(&old, Target::Linux).is_none());
    }

    #[test]
    fn chooses_how_to_update() {
        let r = release("v1.2.0", &["AppEmulon-Setup-1.2.0.exe", "AppEmulon-1.2.0-x86_64.AppImage", "AppEmulon-1.2.0-macos-arm64.dmg"]);
        let temp = PathBuf::from("tmp");
        let host = |target, appimage: Option<&str>, installed| Host { target, appimage: appimage.map(PathBuf::from), installed, temp: temp.clone() };
        match action(&r, &host(Some(Target::Windows), None, true)) {
            Action::Download { dest, install, .. } => {
                assert_eq!(dest, temp.join("AppEmulon-Setup-1.2.0.exe"));
                assert_eq!(install, Install::Setup { silent: true });
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(action(&r, &host(Some(Target::Windows), None, false)), Action::Download { install: Install::Setup { silent: false }, .. }));
        match action(&r, &host(Some(Target::Linux), Some("apps/AppEmulon.AppImage"), false)) {
            Action::Download { dest, install, .. } => {
                assert_eq!(dest, Path::new("apps").join(".AppEmulon-1.2.0-x86_64.AppImage.part"));
                assert_eq!(install, Install::AppImage { path: PathBuf::from("apps/AppEmulon.AppImage") });
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(action(&r, &host(Some(Target::Linux), None, false)), Action::OpenPage(r.page.clone()));
        assert!(matches!(action(&r, &host(Some(Target::Mac), None, false)), Action::Download { install: Install::DiskImage, .. }));
        assert_eq!(action(&r, &host(None, None, false)), Action::OpenPage(r.page.clone()));
        let bare = release("v1.2.0", &["AppEmulon-1.2.0-windows-x86_64.zip"]);
        assert_eq!(action(&bare, &host(Some(Target::Windows), None, true)), Action::OpenPage(bare.page.clone()));
    }

    #[test]
    fn launches_the_downloaded_file() {
        let setup = finish(&Install::Setup { silent: true }, Path::new("s.exe")).unwrap();
        assert_eq!(setup.args, vec![OsString::from("/S")]);
        assert!(setup.quit);
        assert!(finish(&Install::Setup { silent: false }, Path::new("s.exe")).unwrap().args.is_empty());
        let dmg = finish(&Install::DiskImage, Path::new("a.dmg")).unwrap();
        assert_eq!(dmg.program, PathBuf::from("open"));
        assert!(!dmg.quit);
        let dir = std::env::temp_dir().join(format!("appemulon-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("AppEmulon.AppImage");
        let part = dir.join(".new.part");
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&part, b"new").unwrap();
        let l = finish(&Install::AppImage { path: old.clone() }, &part).unwrap();
        assert_eq!(l.program, old);
        assert_eq!(std::fs::read(&old).unwrap(), b"new");
        assert!(!part.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn caches_and_skips() {
        let current = v("1.0.1");
        let mut c = Cache::default();
        assert!(c.due(1_000_000, CACHE_FOR));
        assert!(c.offer(&current).is_none());
        c.record(release("v1.0.2", &[]), 1_000_000, false);
        assert!(!c.due(1_000_000 + 3600, CACHE_FOR));
        assert!(c.due(1_000_000 + 3600, START_GAP));
        assert!(!c.due(1_000_000 + 60, START_GAP));
        assert!(c.due(1_000_000 + CACHE_FOR, CACHE_FOR));
        assert!(c.due(999_000, CACHE_FOR));
        assert_eq!(c.offer(&current).unwrap().tag, "v1.0.2");
        assert!(c.offer(&v("1.0.2")).is_none());
        let r = c.offer(&current).cloned().unwrap();
        c.skip(&r);
        assert!(c.offer(&current).is_none());
        c.record(release("v1.0.2", &[]), 1_000_100, false);
        assert!(c.offer(&current).is_none());
        c.record(release("v1.0.3", &[]), 1_000_200, false);
        assert_eq!(c.offer(&current).unwrap().tag, "v1.0.3");
        c.skip(&c.offer(&current).cloned().unwrap());
        c.record(release("v1.0.3", &[]), 1_000_300, true);
        assert_eq!(c.offer(&current).unwrap().tag, "v1.0.3");
        let file = std::env::temp_dir().join(format!("appemulon-update-cache-{}.json", std::process::id()));
        c.skip(&release("v1.0.3", &[]));
        c.save(&file).unwrap();
        assert_eq!(Cache::load(&file), c);
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(Cache::load(&file), Cache::default());
        std::fs::remove_file(&file).unwrap();
    }
}

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use zip::result::ZipError;
use zip::ZipArchive;

pub fn entry_path(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.split('/') {
        if part == ".." {
            return None;
        }
        if part.is_empty() || part == "." {
            continue;
        }
        let part = part.trim_end_matches(['.', ' ']);
        if part.is_empty() || part.contains(['\\', ':', '<', '>', '"', '|', '?', '*']) || part.chars().any(|c| c.is_control()) || reserved_device(part) {
            return None;
        }
        path.push(part);
    }
    (path.components().count() > 0).then_some(path)
}

fn reserved_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit())
}

pub fn hidden_entries<R: io::Read + io::Seek>(archive: &mut ZipArchive<R>, ignore_case: bool) -> Result<HashSet<usize>, ZipError> {
    let mut kept: HashMap<PathBuf, (usize, u64)> = HashMap::new();
    let mut hidden = HashSet::new();
    for i in 0..archive.len() {
        let file = archive.by_index_raw(i)?;
        if file.is_dir() {
            continue;
        }
        let Some(path) = entry_path(&file.name()?) else {
            continue;
        };
        let key = if ignore_case { PathBuf::from(path.to_string_lossy().to_lowercase()) } else { path };
        let size = file.size();
        match kept.get(&key) {
            Some((_, other)) if *other >= size => {
                hidden.insert(i);
            }
            _ => {
                if let Some((smaller, _)) = kept.insert(key, (i, size)) {
                    hidden.insert(smaller);
                }
            }
        }
    }
    Ok(hidden)
}

fn key_of(rel: &Path) -> String {
    let parts: Vec<String> = rel.components().filter_map(|c| match c {
        Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
        _ => None,
    }).collect();
    let key = parts.join("/");
    if cfg!(windows) { key.to_lowercase() } else { key }
}

struct Payload {
    root: PathBuf,
    archive: ZipArchive<File>,
    files: HashMap<String, (usize, PathBuf)>,
    dirs: HashMap<String, PathBuf>,
    children: HashMap<String, Vec<String>>,
    done: HashSet<String>,
    whole: HashSet<String>,
    shallow: HashSet<String>,
}

impl Payload {
    fn open(ipa: &Path, root: &Path) -> Result<Payload, String> {
        let file = File::open(ipa).map_err(|e| format!("{}: {e}", ipa.display()))?;
        let mut archive = ZipArchive::new(file).map_err(|e| format!("{}: {e}", ipa.display()))?;
        let hidden = hidden_entries(&mut archive, cfg!(windows)).map_err(|e| e.to_string())?;
        let mut p = Payload { root: root.to_path_buf(), archive, files: HashMap::new(), dirs: HashMap::new(), children: HashMap::new(), done: HashSet::new(), whole: HashSet::new(), shallow: HashSet::new() };
        for i in 0..p.archive.len() {
            if hidden.contains(&i) {
                continue;
            }
            let Ok(entry) = p.archive.by_index_raw(i) else { continue };
            let is_dir = entry.is_dir();
            let Some(rel) = entry.name().ok().and_then(|n| entry_path(&n)) else { continue };
            drop(entry);
            let key = key_of(&rel);
            if is_dir {
                p.add_dir(&rel);
            } else {
                if let Some(parent) = rel.parent() {
                    p.add_dir(parent);
                }
                p.link(&rel);
                p.files.insert(key, (i, rel));
            }
        }
        if let Some(app) = p.app_dir().and_then(|a| a.strip_prefix(&p.root).ok().map(Path::to_path_buf)) {
            let mut cur = PathBuf::new();
            for c in app.components() {
                cur.push(c);
                p.shallow.insert(key_of(&cur));
            }
        }
        Ok(p)
    }

    fn add_dir(&mut self, rel: &Path) {
        let mut cur = PathBuf::new();
        for c in rel.components() {
            cur.push(c);
            let key = key_of(&cur);
            if !self.dirs.contains_key(&key) {
                self.link(&cur);
                self.dirs.insert(key, cur.clone());
            }
        }
    }

    fn link(&mut self, rel: &Path) {
        let parent = rel.parent().map(key_of).unwrap_or_default();
        let key = key_of(rel);
        let list = self.children.entry(parent).or_default();
        if !list.contains(&key) {
            list.push(key);
        }
    }

    fn relative(&self, path: &Path) -> Option<String> {
        path.strip_prefix(&self.root).ok().map(key_of)
    }

    fn materialize(&mut self, key: &str) -> io::Result<()> {
        if self.done.contains(key) {
            return Ok(());
        }
        if let Some(rel) = self.dirs.get(key) {
            fs::create_dir_all(self.root.join(rel))?;
        } else if let Some((index, rel)) = self.files.get(key).cloned() {
            let path = self.root.join(&rel);
            if !path.is_file() {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut entry = self.archive.by_index(index).map_err(io::Error::other)?;
                let staging = path.with_extension(format!("{}.part", path.extension().and_then(|e| e.to_str()).unwrap_or("")));
                let mut out = io::BufWriter::with_capacity(1 << 20, File::create(&staging)?);
                io::copy(&mut entry, &mut out)?;
                out.flush()?;
                drop(out);
                fs::rename(&staging, &path)?;
            }
        } else {
            return Ok(());
        }
        self.done.insert(key.to_string());
        Ok(())
    }

    fn materialize_all(&mut self, key: &str) -> io::Result<()> {
        if !self.whole.insert(key.to_string()) {
            return Ok(());
        }
        self.materialize(key)?;
        for k in self.children.get(key).cloned().unwrap_or_default() {
            if self.dirs.contains_key(&k) {
                self.materialize_all(&k)?;
            } else {
                self.materialize(&k)?;
            }
        }
        Ok(())
    }

    fn ensure(&mut self, path: &Path) {
        let Some(key) = self.relative(path) else { return };
        let _ = if self.dirs.contains_key(&key) && !self.shallow.contains(&key) { self.materialize_all(&key) } else { self.materialize(&key) };
    }

    fn ensure_children(&mut self, path: &Path) {
        let Some(key) = self.relative(path) else { return };
        let _ = self.materialize(&key);
        let kids = self.children.get(&key).cloned().unwrap_or_default();
        for k in kids {
            let _ = self.materialize(&k);
        }
    }

    fn app_dir(&self) -> Option<PathBuf> {
        let kids = self.children.get(&key_of(Path::new("Payload")))?;
        kids.iter().filter_map(|k| self.dirs.get(k)).find(|rel| rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))).map(|rel| self.root.join(rel))
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static PAYLOAD: Mutex<Option<Payload>> = Mutex::new(None);

pub fn open_lazily(ipa: &Path, root: &Path) -> Result<PathBuf, String> {
    let payload = Payload::open(ipa, root)?;
    let app = payload.app_dir().ok_or_else(|| "no .app in Payload".to_string())?;
    *PAYLOAD.lock().unwrap_or_else(|p| p.into_inner()) = Some(payload);
    ACTIVE.store(true, Ordering::Release);
    ensure(&app);
    ensure(&app.join("Info.plist"));
    Ok(app)
}

fn with_payload(f: impl FnOnce(&mut Payload)) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let started = Instant::now();
    if let Some(p) = PAYLOAD.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        let before = p.done.len();
        f(p);
        if p.done.len() != before {
            crate::clock::exclude(started.elapsed());
        }
    }
}

pub fn ensure(path: &Path) {
    with_payload(|p| p.ensure(path));
}

pub fn ensure_children(path: &Path) {
    with_payload(|p| p.ensure_children(path));
}

pub fn read_dir(path: &Path) -> io::Result<fs::ReadDir> {
    ensure_children(path);
    fs::read_dir(path)
}

#[cfg(test)]
mod tests {
    use super::Payload;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn ipa(dir: &std::path::Path) -> std::path::PathBuf {
        let path = dir.join("game.ipa");
        let mut zip = ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, body) in [("Payload/Game.app/Info.plist", "plist"), ("Payload/Game.app/Game", "exe"), ("Payload/Game.app/Data/Level1.dat", "one"), ("Payload/Game.app/Data/Level2.dat", "two"), ("Payload/Game.app/Art/hero.png", "png"), ("Payload/Game.app/Art/Deep/model.mom", "mom"), ("Payload/Game.app/Sounds/a.caf", "caf")] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn extracts_only_what_is_asked_for() {
        let dir = std::env::temp_dir().join(format!("appemulon-payload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ipa = ipa(&dir);
        let root = dir.join("work");
        let mut p = Payload::open(&ipa, &root).unwrap();
        let app = p.app_dir().unwrap();
        assert_eq!(app, root.join("Payload").join("Game.app"));
        p.ensure(&app.join("Info.plist"));
        assert_eq!(std::fs::read_to_string(app.join("Info.plist")).unwrap(), "plist");
        assert!(!app.join("Data").exists());
        let asked = if cfg!(windows) { "HERO.png" } else { "hero.png" };
        p.ensure(&app.join("Art").join(asked));
        assert_eq!(std::fs::read_to_string(app.join("Art").join("hero.png")).unwrap(), "png");
        assert!(!app.join("Data").join("Level1.dat").exists());
        p.ensure_children(&app.join("Data"));
        let mut names: Vec<String> = std::fs::read_dir(app.join("Data")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["Level1.dat", "Level2.dat"]);
        p.ensure(&app.join("Missing.txt"));
        assert!(!app.join("Art").join("Deep").exists());
        p.ensure(&app.join("Art"));
        assert_eq!(std::fs::read_to_string(app.join("Art").join("Deep").join("model.mom")).unwrap(), "mom");
        p.ensure_children(&app);
        assert!(app.join("Game").is_file());
        assert!(app.join("Sounds").is_dir());
        assert!(!app.join("Sounds").join("a.caf").exists());
        assert!(!app.join("Missing.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

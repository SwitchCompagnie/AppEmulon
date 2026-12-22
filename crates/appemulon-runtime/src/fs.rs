use crate::Bundle;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const APP_UUID: &str = "A1B2C3D4-0000-4000-8000-A9910E5C0DE5";

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Fs {
    home: String,
    bundle_guest: String,
    bundle_host: PathBuf,
    sandbox_host: PathBuf,
    exec_name: String,
    pub cwd: String,
    links: BTreeMap<String, String>,
    links_file: PathBuf,
    system_files: BTreeMap<String, PathBuf>,
    system_dirs: BTreeSet<String>,
}

impl Fs {
    pub fn new(bundle: &Bundle) -> Self {
        let home = format!("/var/mobile/Applications/{APP_UUID}");
        let bundle_guest = format!("{home}/{}", bundle.dir_name());
        for sub in ["Documents", "Library/Caches", "Library/Preferences", "tmp"] {
            let _ = std::fs::create_dir_all(bundle.sandbox.join(sub));
        }
        let links_file = bundle.sandbox.with_extension("symlinks");
        let links = std::fs::read_to_string(&links_file)
            .map(|t| t.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect())
            .unwrap_or_default();
        Fs {
            links,
            links_file,
            home,
            bundle_guest,
            bundle_host: bundle.root.clone(),
            sandbox_host: bundle.sandbox.clone(),
            exec_name: bundle.executable_name().to_string(),
            cwd: "/".to_string(),
            system_files: BTreeMap::new(),
            system_dirs: crate::libc::dl::SYSTEM_FRAMEWORKS.iter().map(|f| format!("/System/Library/Frameworks/{f}.framework")).collect(),
        }
    }

    pub fn guest_home(&self) -> &str {
        &self.home
    }

    pub fn guest_bundle_path(&self) -> &str {
        &self.bundle_guest
    }

    pub fn guest_executable_path(&self) -> String {
        format!("{}/{}", self.bundle_guest, self.exec_name)
    }

    pub fn normalize(&self, path: &str) -> String {
        let joined = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("{}/{}", self.cwd.trim_end_matches('/'), path)
        };
        let mut parts: Vec<&str> = Vec::new();
        for c in joined.split('/') {
            match c {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                s => parts.push(s),
            }
        }
        let mut out = String::new();
        for p in parts {
            out.push('/');
            out.push_str(p);
        }
        if out.is_empty() {
            out.push('/');
        }
        out
    }

    fn follow(&self, mut norm: String) -> String {
        for _ in 0..32 {
            let hit = self.links.iter().find(|(k, _)| norm == **k || (norm.starts_with(k.as_str()) && norm.as_bytes().get(k.len()) == Some(&b'/')));
            let Some((k, dest)) = hit else { return norm };
            let rest = &norm[k.len()..];
            let base = if dest.starts_with('/') { dest.clone() } else { format!("{}/{dest}", parent_of(k)) };
            norm = self.normalize(&format!("{base}{rest}"));
        }
        norm
    }

    fn link_key(&self, path: &str) -> String {
        let norm = self.normalize(path);
        match norm.rsplit_once('/') {
            Some((parent, name)) if !name.is_empty() => {
                let p = self.follow(if parent.is_empty() { "/".to_string() } else { parent.to_string() });
                format!("{}/{name}", p.trim_end_matches('/'))
            }
            _ => norm,
        }
    }

    pub fn link_target(&self, path: &str) -> Option<String> {
        self.links.get(&self.link_key(path)).cloned()
    }

    pub fn links_in(&self, dir: &str) -> Vec<String> {
        let d = self.follow(self.normalize(dir));
        self.links.keys().filter(|k| parent_of(k) == d.trim_end_matches('/') || (d == "/" && parent_of(k).is_empty())).map(|k| k.rsplit('/').next().unwrap_or("").to_string()).collect()
    }

    pub fn bundle_in(&self, dir: &str) -> Option<String> {
        let d = self.follow(self.normalize(dir));
        (parent_of(&self.bundle_guest) == d.trim_end_matches('/')).then(|| self.bundle_guest.rsplit('/').next().unwrap_or("").to_string())
    }

    pub fn add_link(&mut self, path: &str, dest: &str) -> bool {
        let key = self.link_key(path);
        if self.links.contains_key(&key) || self.resolve_raw(&key).is_none_or(|h| !h.writable || h.host.exists()) {
            return false;
        }
        self.links.insert(key, dest.to_string());
        self.save_links();
        true
    }

    pub fn remove_link(&mut self, path: &str) -> bool {
        let key = self.link_key(path);
        let had = self.links.remove(&key).is_some();
        if had {
            self.save_links();
        }
        had
    }

    fn save_links(&self) {
        let text: String = self.links.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
        let _ = std::fs::write(&self.links_file, text);
    }

    pub fn resolve(&self, path: &str) -> Option<HostPath> {
        if path.is_empty() {
            return None;
        }
        let norm = self.follow(self.normalize(path));
        self.resolve_raw(&norm)
    }

    pub fn add_system_dir(&mut self, guest: &str) {
        let norm = self.normalize(guest);
        self.system_dirs.insert(norm);
    }

    pub fn add_system_file(&mut self, guest: &str, host: PathBuf) {
        let norm = self.normalize(guest);
        self.system_files.insert(norm, host);
    }

    fn resolve_raw(&self, norm: &str) -> Option<HostPath> {
        let norm = norm.to_string();
        if let Some(h) = self.system_files.get(&norm) {
            return Some(HostPath { host: h.clone(), writable: false });
        }
        if let Some(rest) = strip_dir(&norm, &self.bundle_guest) {
            let host = join_rel(&self.bundle_host, rest);
            crate::payload::ensure(&host);
            return Some(HostPath { host, writable: false });
        }
        if let Some(rest) = strip_dir(&norm, &self.home) {
            return Some(HostPath {
                host: join_rel(&self.sandbox_host, rest),
                writable: true,
            });
        }
        None
    }

    pub fn is_dir(&self, path: &str) -> bool {
        self.is_virtual_dir(path) || self.resolve(path).is_some_and(|h| h.host.is_dir())
    }

    pub fn is_virtual_dir(&self, path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        let norm = self.follow(self.normalize(path));
        if norm == "/" || self.system_dirs.contains(&norm) {
            return true;
        }
        for prefix in [self.home.as_str(), self.bundle_guest.as_str()].into_iter().chain(self.system_files.keys().map(|k| k.as_str())).chain(self.system_dirs.iter().map(|k| k.as_str())) {
            if prefix.starts_with(&norm) && prefix.as_bytes().get(norm.len()) == Some(&b'/') {
                return true;
            }
        }
        false
    }
}

pub struct HostPath {
    pub host: PathBuf,
    pub writable: bool,
}

fn parent_of(p: &str) -> &str {
    p.rsplit_once('/').map(|x| x.0).unwrap_or("")
}

fn strip_dir<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    if path == dir {
        return Some("");
    }
    path.strip_prefix(dir).and_then(|r| r.strip_prefix('/'))
}

const HOST_RESERVED: &str = "\\:*?\"<>|";
const ESCAPE_BASE: u32 = 0xF000;

pub fn host_name(part: &str) -> String {
    if !cfg!(windows) {
        return part.to_string();
    }
    part.chars()
        .map(|c| if HOST_RESERVED.contains(c) || (c as u32) < 0x20 { char::from_u32(ESCAPE_BASE + c as u32).unwrap_or(c) } else { c })
        .collect()
}

pub fn guest_name(name: &str) -> String {
    if !cfg!(windows) {
        return name.to_string();
    }
    name.chars()
        .map(|c| {
            let v = c as u32;
            match v.checked_sub(ESCAPE_BASE).and_then(char::from_u32) {
                Some(orig) if v < ESCAPE_BASE + 0x80 && (HOST_RESERVED.contains(orig) || (orig as u32) < 0x20) => orig,
                _ => c,
            }
        })
        .collect()
}

fn join_rel(base: &Path, rest: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in rest.split('/').filter(|s| !s.is_empty()) {
        p.push(host_name(part));
    }
    p
}

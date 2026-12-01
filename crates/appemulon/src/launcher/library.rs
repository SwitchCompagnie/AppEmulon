use plist::{Dictionary, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, PartialEq)]
pub enum Status {
    New,
    Encrypted,
    Played,
    Unsupported(String),
    Crashed(String),
    Damaged,
}

impl Status {
    fn encode(&self) -> String {
        match self {
            Status::New => "new".into(),
            Status::Encrypted => "encrypted".into(),
            Status::Played => "played".into(),
            Status::Unsupported(s) => format!("unsupported:{s}"),
            Status::Crashed(s) => format!("crashed:{s}"),
            Status::Damaged => "damaged".into(),
        }
    }

    fn decode(s: &str) -> Status {
        if let Some(r) = s.strip_prefix("unsupported:") {
            return Status::Unsupported(r.to_string());
        }
        if let Some(r) = s.strip_prefix("crashed:") {
            return Status::Crashed(r.to_string());
        }
        match s {
            "encrypted" => Status::Encrypted,
            "played" => Status::Played,
            "damaged" => Status::Damaged,
            _ => Status::New,
        }
    }
}

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub min_os: String,
    pub icon: Option<PathBuf>,
    pub added: u64,
    pub last_played: u64,
    pub status: Status,
    pub checked_with: String,
}

impl Entry {
    pub fn recency(&self) -> u64 {
        self.added.max(self.last_played)
    }

    pub fn log_path(&self, data: &Path) -> PathBuf {
        data.join("logs").join(format!("{}.log", sanitize(&self.bundle_id)))
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn data_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(|| PathBuf::from(".")).join("AppEmulon")
}

pub fn work_dir(data: &Path) -> PathBuf {
    data.join("work")
}

fn library_file(data: &Path) -> PathBuf {
    data.join("library.plist")
}

fn get_str(d: &Dictionary, k: &str) -> String {
    d.get(k).and_then(|v| v.as_string()).unwrap_or("").to_string()
}

fn get_u64(d: &Dictionary, k: &str) -> u64 {
    d.get(k).and_then(|v| v.as_unsigned_integer()).unwrap_or(0)
}

pub fn load(data: &Path) -> Vec<Entry> {
    let Ok(v) = Value::from_file(library_file(data)) else { return Vec::new() };
    let Some(arr) = v.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for item in arr {
        let Some(d) = item.as_dictionary() else { continue };
        let icon = get_str(d, "icon");
        out.push(Entry {
            path: PathBuf::from(get_str(d, "path")),
            name: get_str(d, "name"),
            bundle_id: get_str(d, "bundle_id"),
            version: get_str(d, "version"),
            min_os: get_str(d, "min_os"),
            icon: if icon.is_empty() { None } else { Some(PathBuf::from(icon)) },
            added: get_u64(d, "added"),
            last_played: get_u64(d, "last_played"),
            status: Status::decode(&get_str(d, "status")),
            checked_with: get_str(d, "checked_with"),
        });
    }
    out
}

pub fn save(data: &Path, entries: &[Entry]) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let arr: Vec<Value> = entries
        .iter()
        .map(|e| {
            let mut d = Dictionary::new();
            d.insert("path".into(), Value::String(e.path.to_string_lossy().into_owned()));
            d.insert("name".into(), Value::String(e.name.clone()));
            d.insert("bundle_id".into(), Value::String(e.bundle_id.clone()));
            d.insert("version".into(), Value::String(e.version.clone()));
            d.insert("min_os".into(), Value::String(e.min_os.clone()));
            d.insert("icon".into(), Value::String(e.icon.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()));
            d.insert("added".into(), Value::Integer(e.added.into()));
            d.insert("last_played".into(), Value::Integer(e.last_played.into()));
            d.insert("status".into(), Value::String(e.status.encode()));
            d.insert("checked_with".into(), Value::String(e.checked_with.clone()));
            Value::Dictionary(d)
        })
        .collect();
    Value::Array(arr).to_file_xml(library_file(data)).map_err(|e| e.to_string())
}

pub fn inspect(path: &Path, data: &Path) -> Result<Entry, String> {
    let work = work_dir(data);
    let (bundle, image) = appemulon::load(path, &work)?;
    let fallback = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = ["CFBundleDisplayName", "CFBundleName"].iter().filter_map(|k| bundle.string(k)).find(|s| !s.trim().is_empty()).map(|s| s.to_string()).unwrap_or(fallback);
    let version = bundle.string("CFBundleShortVersionString").or_else(|| bundle.string("CFBundleVersion")).unwrap_or("").to_string();
    let min_os = bundle.string("MinimumOSVersion").unwrap_or("").to_string();
    let bundle_id = bundle.identifier().to_string();
    let icon = appemulon_runtime::app_icon_rgba(&bundle, 128).and_then(|(size, rgba)| {
        let dir = data.join("icons");
        std::fs::create_dir_all(&dir).ok()?;
        let file = dir.join(format!("{}.png", sanitize(&bundle_id)));
        std::fs::write(&file, appemulon_runtime::encode_png(size, size, &rgba)).ok()?;
        Some(file)
    });
    let status = if image.ensure_decrypted().is_err() { Status::Encrypted } else { Status::New };
    Ok(Entry { path: path.to_path_buf(), name, bundle_id, version, min_os, icon, added: now(), last_played: 0, status, checked_with: String::new() })
}

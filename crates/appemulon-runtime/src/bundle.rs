use plist::{Dictionary, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Bundle {
    pub root: PathBuf,
    pub executable: PathBuf,
    pub info: Dictionary,
    pub sandbox: PathBuf,
}

impl Bundle {
    pub fn from_app_dir(app: &Path, sandbox_root: &Path) -> Result<Self, String> {
        let info_path = app.join("Info.plist");
        crate::payload::ensure(&info_path);
        let value = Value::from_file(&info_path)
            .map_err(|e| format!("{}: {e}", info_path.display()))?;
        let info = value
            .into_dictionary()
            .ok_or_else(|| format!("{}: root is not a dictionary", info_path.display()))?;
        let exec_name = info
            .get("CFBundleExecutable")
            .and_then(|v| v.as_string())
            .ok_or_else(|| "Info.plist has no CFBundleExecutable".to_string())?
            .to_string();
        let executable = app.join(&exec_name);
        crate::payload::ensure(&executable);
        if !executable.is_file() {
            return Err(format!("executable missing: {}", executable.display()));
        }
        let id = info
            .get("CFBundleIdentifier")
            .and_then(|v| v.as_string())
            .unwrap_or(&exec_name)
            .to_string();
        let sandbox = sandbox_root.join(id);
        Ok(Self {
            root: app.to_path_buf(),
            executable,
            info,
            sandbox,
        })
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        self.info.get(key).and_then(|v| v.as_string())
    }

    pub fn identifier(&self) -> &str {
        self.string("CFBundleIdentifier").unwrap_or("")
    }

    pub fn entitlements(&self) -> Option<Dictionary> {
        let entitlements = self.root.join("Entitlements.plist");
        crate::payload::ensure(&entitlements);
        if let Ok(Value::Dictionary(d)) = Value::from_file(entitlements) {
            return Some(d);
        }
        let bin = std::fs::read(&self.executable).ok()?;
        let start = bin.windows(6).rposition(|w| w == b"<?xml ")?;
        let tail = &bin[start..];
        let end = tail.windows(8).position(|w| w == b"</plist>")? + 8;
        match Value::from_reader_xml(&tail[..end]) {
            Ok(Value::Dictionary(d)) if d.contains_key("application-identifier") => Some(d),
            _ => None,
        }
    }

    pub fn keychain_access_group(&self) -> Option<String> {
        let e = self.entitlements()?;
        if let Some(Value::Array(groups)) = e.get("keychain-access-groups") {
            if let Some(g) = groups.first().and_then(|v| v.as_string()) {
                return Some(g.to_string());
            }
        }
        e.get("application-identifier").and_then(|v| v.as_string()).map(str::to_string)
    }

    pub fn executable_name(&self) -> &str {
        self.string("CFBundleExecutable").unwrap_or("")
    }

    pub fn dir_name(&self) -> String {
        self.root
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{}.app", self.executable_name()))
    }
}

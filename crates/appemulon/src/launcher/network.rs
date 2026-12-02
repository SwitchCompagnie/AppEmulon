use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct NetworkAccess {
    file: PathBuf,
    blocked: BTreeSet<String>,
}

impl NetworkAccess {
    pub fn load(data: &Path) -> NetworkAccess {
        let file = data.join("network-blocked.txt");
        let blocked = std::fs::read_to_string(&file).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default();
        NetworkAccess { file, blocked }
    }

    pub fn allowed(&self, bundle_id: &str) -> bool {
        !self.blocked.contains(bundle_id)
    }

    pub fn set(&mut self, bundle_id: &str, on: bool) -> Result<(), String> {
        let changed = if on { self.blocked.remove(bundle_id) } else { self.blocked.insert(bundle_id.to_string()) };
        if !changed {
            return Ok(());
        }
        let text: String = self.blocked.iter().map(|b| format!("{b}\n")).collect();
        std::fs::write(&self.file, text).map_err(|e| format!("could not save the internet access setting: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::NetworkAccess;

    #[test]
    fn allowed_by_default_and_persists_per_bundle() {
        let dir = std::env::temp_dir().join(format!("appemulon-network-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut n = NetworkAccess::load(&dir);
        assert!(n.allowed("com.example.a"));
        n.set("com.example.a", false).unwrap();
        n.set("com.example.b", false).unwrap();
        n.set("com.example.b", true).unwrap();
        let again = NetworkAccess::load(&dir);
        assert!(!again.allowed("com.example.a"));
        assert!(again.allowed("com.example.b"));
        assert!(again.allowed("com.example.c"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

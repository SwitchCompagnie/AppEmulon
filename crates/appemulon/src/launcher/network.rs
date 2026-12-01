use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct NetworkAccess {
    file: PathBuf,
    allowed: BTreeSet<String>,
}

impl NetworkAccess {
    pub fn load(data: &Path) -> NetworkAccess {
        let file = data.join("network.txt");
        let allowed = std::fs::read_to_string(&file).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default();
        NetworkAccess { file, allowed }
    }

    pub fn allowed(&self, bundle_id: &str) -> bool {
        self.allowed.contains(bundle_id)
    }

    pub fn set(&mut self, bundle_id: &str, on: bool) -> Result<(), String> {
        let changed = if on { self.allowed.insert(bundle_id.to_string()) } else { self.allowed.remove(bundle_id) };
        if !changed {
            return Ok(());
        }
        let text: String = self.allowed.iter().map(|b| format!("{b}\n")).collect();
        std::fs::write(&self.file, text).map_err(|e| format!("could not save the internet access setting: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::NetworkAccess;

    #[test]
    fn persists_per_bundle() {
        let dir = std::env::temp_dir().join(format!("appemulon-network-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut n = NetworkAccess::load(&dir);
        assert!(!n.allowed("com.example.a"));
        n.set("com.example.a", true).unwrap();
        n.set("com.example.b", true).unwrap();
        n.set("com.example.b", false).unwrap();
        let again = NetworkAccess::load(&dir);
        assert!(again.allowed("com.example.a"));
        assert!(!again.allowed("com.example.b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

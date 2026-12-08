use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const PARTS: [&str; 2] = ["Documents", "Library"];

pub fn sandbox(data: &Path, bundle_id: &str) -> PathBuf {
    crate::library::work_dir(data).join("sandbox").join(bundle_id)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Option<PathBuf>)>) -> Result<(), String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut items: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        let rel = p.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
        if p.is_dir() {
            out.push((format!("{rel}/"), None));
            walk(root, &p, out)?;
        } else {
            out.push((rel, Some(p)));
        }
    }
    Ok(())
}

pub fn backup(data: &Path, bundle_id: &str, dest: &Path) -> Result<usize, String> {
    let root = sandbox(data, bundle_id);
    let mut entries = Vec::new();
    for part in PARTS {
        let dir = root.join(part);
        if dir.is_dir() {
            entries.push((format!("{part}/"), None));
            walk(&root, &dir, &mut entries)?;
        }
    }
    if !entries.iter().any(|(_, f)| f.is_some()) {
        return Err("this game has no saved files yet".to_string());
    }
    let file = std::fs::File::create(dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut files = 0;
    for (name, path) in entries {
        match path {
            None => zip.add_directory(name.trim_end_matches('/'), options).map_err(|e| e.to_string())?,
            Some(p) => {
                let bytes = std::fs::read(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
                zip.start_file(name, options).map_err(|e| e.to_string())?;
                zip.write_all(&bytes).map_err(|e| e.to_string())?;
                files += 1;
            }
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(files)
}

fn safe_name(name: &str) -> Option<&str> {
    let top = name.split('/').next()?;
    if !PARTS.contains(&top) || name.contains('\\') || name.split('/').any(|c| c == ".." || c == ".") || name.starts_with('/') || name.contains(':') {
        return None;
    }
    Some(name)
}

pub fn restore(data: &Path, bundle_id: &str, src: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(src).map_err(|e| format!("cannot open {}: {e}", src.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{} is not a saves backup: {e}", src.display()))?;
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.into_owned();
        if safe_name(&name).is_none() {
            return Err(format!("{} is not a saves backup made by AppEmulon ({name} is outside Documents and Library)", src.display()));
        }
        entries.push((i, name, f.is_dir()));
    }
    if !entries.iter().any(|(_, _, dir)| !dir) {
        return Err(format!("{} contains no saved files", src.display()));
    }
    let root = sandbox(data, bundle_id);
    for part in PARTS {
        let dir = root.join(part);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("cannot clear {}: {e}", dir.display()))?;
        }
    }
    let mut files = 0;
    for (i, name, dir) in entries {
        let target = root.join(name.trim_end_matches('/'));
        if dir {
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        std::fs::write(&target, bytes).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
        files += 1;
    }
    for sub in ["Documents", "Library/Caches", "Library/Preferences"] {
        let _ = std::fs::create_dir_all(root.join(sub));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::{backup, restore, safe_name, sandbox};

    #[test]
    fn names_outside_the_sandbox_parts_are_rejected() {
        assert!(safe_name("Documents/save.dat").is_some());
        assert!(safe_name("Library/Preferences/x.plist").is_some());
        assert!(safe_name("tmp/x").is_none());
        assert!(safe_name("Documents/../../evil").is_none());
        assert!(safe_name("/Documents/x").is_none());
    }

    #[test]
    fn backup_and_restore_round_trip() {
        let data = std::env::temp_dir().join(format!("appemulon-saves-test-{}", std::process::id()));
        let root = sandbox(&data, "com.example.game");
        std::fs::create_dir_all(root.join("Documents/slots")).unwrap();
        std::fs::create_dir_all(root.join("Library/Preferences")).unwrap();
        std::fs::write(root.join("Documents/slots/a.sav"), b"level 7").unwrap();
        std::fs::write(root.join("Library/Preferences/p.plist"), b"prefs").unwrap();
        let zip = data.join("backup.zip");
        assert_eq!(backup(&data, "com.example.game", &zip).unwrap(), 2);
        std::fs::write(root.join("Documents/slots/a.sav"), b"level 1").unwrap();
        std::fs::write(root.join("Documents/new.sav"), b"later").unwrap();
        assert_eq!(restore(&data, "com.example.game", &zip).unwrap(), 2);
        assert_eq!(std::fs::read(root.join("Documents/slots/a.sav")).unwrap(), b"level 7");
        assert!(!root.join("Documents/new.sav").exists());
        assert_eq!(std::fs::read(root.join("Library/Preferences/p.plist")).unwrap(), b"prefs");
        let _ = std::fs::remove_dir_all(&data);
    }
}

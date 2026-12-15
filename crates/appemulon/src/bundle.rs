use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;
use zip::ZipArchive;

#[derive(Debug, Error)]
pub enum BundleError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("{0}")]
    Msg(String),
}

pub fn locate_app(path: &Path, work: &Path) -> Result<PathBuf, BundleError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "ipa" {
        let dest = work.join(
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "app".into()),
        );
        if !dest.join("Payload").is_dir() {
            extract_ipa(path, &dest)?;
        }
        return find_app(&dest.join("Payload"));
    }
    if path.is_dir() && ext == "app" {
        return Ok(path.to_path_buf());
    }
    Err(BundleError::Msg(format!(
        "unsupported input {} (expected .ipa or .app)",
        path.display()
    )))
}

fn extract_ipa(ipa: &Path, dest: &Path) -> Result<(), BundleError> {
    let name = dest.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "app".into());
    let staging = dest.with_file_name(format!("{name}.extracting-{}", std::process::id()));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    if let Err(e) = extract_all(ipa, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    if dest.join("Payload").is_dir() {
        fs::remove_dir_all(&staging)?;
        return Ok(());
    }
    if dest.exists() {
        fs::remove_dir_all(dest)?;
    }
    fs::rename(&staging, dest)?;
    Ok(())
}

fn extract_all(ipa: &Path, out: &Path) -> Result<(), BundleError> {
    let mut archive = ZipArchive::new(fs::File::open(ipa)?)?;
    let count = archive.len();
    let hidden = hidden_entries(&mut archive, ignores_case(out))?;
    let hidden = &hidden;
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8).min(count.max(1));
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers).map(|first| s.spawn(move || extract_share(ipa, out, hidden, first, workers))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err(BundleError::Msg("an extraction thread panicked".into()))))
            .collect::<Result<Vec<()>, BundleError>>()
    })?;
    Ok(())
}

fn ignores_case(dir: &Path) -> bool {
    let Some(name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return false;
    };
    [name.to_uppercase(), name.to_lowercase()].iter().any(|other| *other != name && dir.with_file_name(other).exists())
}

fn hidden_entries<R: io::Read + io::Seek>(archive: &mut ZipArchive<R>, ignore_case: bool) -> Result<HashSet<usize>, BundleError> {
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

fn extract_share(ipa: &Path, out: &Path, hidden: &HashSet<usize>, first: usize, step: usize) -> Result<(), BundleError> {
    let mut archive = ZipArchive::new(fs::File::open(ipa)?)?;
    for i in (first..archive.len()).step_by(step) {
        if hidden.contains(&i) {
            continue;
        }
        let mut file = archive.by_index(i)?;
        let raw = file.name()?;
        let name = entry_path(&raw).ok_or_else(|| BundleError::Msg(format!("bad zip path: {raw}")))?;
        let path = out.join(&name);
        if file.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut outfile = io::BufWriter::with_capacity(1 << 20, fs::File::create(&path)?);
        io::copy(&mut file, &mut outfile)?;
        outfile.flush()?;
    }
    Ok(())
}

fn entry_path(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.split('/') {
        if part == ".." {
            return None;
        }
        if part.is_empty() || part == "." {
            continue;
        }
        let part = part.trim_end_matches(['.', ' ']);
        if part.is_empty()
            || part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
            || part.chars().any(|c| c.is_control())
            || reserved_device(part)
        {
            return None;
        }
        path.push(part);
    }
    (path.components().count() > 0).then_some(path)
}

fn reserved_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit())
}

fn find_app(payload: &Path) -> Result<PathBuf, BundleError> {
    if !payload.is_dir() {
        return Err(BundleError::Msg("IPA missing Payload/".into()));
    }
    for entry in fs::read_dir(payload)? {
        let entry = entry?;
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("app") {
            return Ok(p);
        }
    }
    Err(BundleError::Msg("no .app in Payload".into()))
}

#[cfg(test)]
mod tests {
    use super::{entry_path, hidden_entries};
    use std::collections::HashSet;
    use std::io::{Cursor, Write};
    use std::path::PathBuf;
    use zip::write::SimpleFileOptions;
    use zip::{ZipArchive, ZipWriter};

    #[test]
    fn entries_sharing_a_path_keep_the_largest_file() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, size) in [("Payload/A.app/GAME", 100), ("Payload/A.app/Game", 16), ("Payload/A.app/b", 1), ("Payload/A.app/B", 2), ("Payload/A.app/c", 5)] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(&vec![7; size]).unwrap();
        }
        let mut archive = ZipArchive::new(zip.finish().unwrap()).unwrap();
        assert_eq!(hidden_entries(&mut archive, true).unwrap(), HashSet::from([1, 2]));
        assert_eq!(hidden_entries(&mut archive, false).unwrap(), HashSet::new());
    }

    #[test]
    fn entry_paths() {
        assert_eq!(entry_path("Payload/A.app/Info.plist"), Some(PathBuf::from("Payload").join("A.app").join("Info.plist")));
        assert_eq!(entry_path("Payload/A.app/Ghay "), Some(PathBuf::from("Payload").join("A.app").join("Ghay")));
        assert_eq!(entry_path("/Payload/./A.app/"), Some(PathBuf::from("Payload").join("A.app")));
        assert_eq!(entry_path("Payload/../../x"), None);
        assert_eq!(entry_path("Payload/a:b"), None);
        assert_eq!(entry_path("Payload/a\\..\\b"), None);
        assert_eq!(entry_path("Payload/con.txt"), None);
        assert_eq!(entry_path("Payload/COM1"), None);
        assert_eq!(entry_path("Payload/console.png"), Some(PathBuf::from("Payload").join("console.png")));
        assert_eq!(entry_path("Payload/... "), None);
        assert_eq!(entry_path(""), None);
    }
}

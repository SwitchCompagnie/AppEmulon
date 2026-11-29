use std::fs;
use std::io::{Read, Write};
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

fn extract_ipa(ipa: &Path, work: &Path) -> Result<(), BundleError> {
    fs::create_dir_all(work)?;
    let file = fs::File::open(ipa)?;
    let mut archive = ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file
            .enclosed_name()
            .ok_or_else(|| BundleError::Msg("bad zip path".into()))?
            .to_path_buf();
        let out = work.join(&name);
        if file.name().ends_with('/') {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut outfile = fs::File::create(&out)?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        outfile.write_all(&buf)?;
    }
    Ok(())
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

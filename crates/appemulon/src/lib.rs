pub mod bundle;
pub mod compat;
pub mod diagnose;

pub use appemulon_cpu::Backend as CpuBackend;

use appemulon_macho::MachOImage;
use appemulon_runtime::Bundle;
use std::path::{Path, PathBuf};

pub fn select_cpu(backend: Option<CpuBackend>) {
    if let Some(b) = backend {
        std::env::set_var(CpuBackend::ENV, b.name());
    }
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

fn file_name(bundle_id: &str) -> String {
    bundle_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn controls_file(bundle_id: &str) -> PathBuf {
    data_dir().join("controllers").join(format!("{}.txt", file_name(bundle_id)))
}

pub fn photos_dir() -> PathBuf {
    data_dir().join("Photos")
}

pub fn states_dir(bundle_id: &str) -> PathBuf {
    data_dir().join("states").join(file_name(bundle_id))
}

pub fn load(input: &Path, work: &Path) -> Result<(Bundle, MachOImage), String> {
    let app = bundle::locate_app(input, work).map_err(|e| e.to_string())?;
    let bundle = Bundle::from_app_dir(&app, &work.join("sandbox"))?;
    let image = MachOImage::load_file(&bundle.executable).map_err(|e| e.to_string())?;
    Ok((bundle, image))
}

pub mod bundle;
pub mod compat;

use appemulon_macho::MachOImage;
use appemulon_runtime::Bundle;
use std::path::Path;

pub fn load(input: &Path, work: &Path) -> Result<(Bundle, MachOImage), String> {
    let app = bundle::locate_app(input, work).map_err(|e| e.to_string())?;
    let bundle = Bundle::from_app_dir(&app, &work.join("sandbox"))?;
    let image = MachOImage::load_file(&bundle.executable).map_err(|e| e.to_string())?;
    Ok((bundle, image))
}

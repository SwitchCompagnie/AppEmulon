use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    IPhone,
    IPad,
}

impl Device {
    fn name(self) -> &'static str {
        match self {
            Device::IPhone => "iphone",
            Device::IPad => "ipad",
        }
    }

    fn parse(s: &str) -> Option<Device> {
        match s {
            "iphone" => Some(Device::IPhone),
            "ipad" => Some(Device::IPad),
            _ => None,
        }
    }

    pub fn arg(self) -> &'static str {
        self.name()
    }
}

pub const DEFAULT: Device = Device::IPad;

pub struct DeviceChoice {
    file: PathBuf,
    chosen: BTreeMap<String, Device>,
}

impl DeviceChoice {
    pub fn load(data: &Path) -> DeviceChoice {
        let file = data.join("devices.txt");
        let chosen = std::fs::read_to_string(&file)
            .map(|t| {
                t.lines()
                    .filter_map(|l| {
                        let (id, d) = l.trim().rsplit_once(char::is_whitespace)?;
                        Some((id.trim().to_string(), Device::parse(d.trim())?))
                    })
                    .filter(|(id, _)| !id.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        DeviceChoice { file, chosen }
    }

    pub fn get(&self, bundle_id: &str) -> Device {
        self.chosen.get(bundle_id).copied().unwrap_or(DEFAULT)
    }

    pub fn set(&mut self, bundle_id: &str, d: Device) -> Result<(), String> {
        let changed = if d == DEFAULT { self.chosen.remove(bundle_id).is_some() } else { self.chosen.insert(bundle_id.to_string(), d) != Some(d) };
        if !changed {
            return Ok(());
        }
        let text: String = self.chosen.iter().map(|(id, d)| format!("{id} {}\n", d.name())).collect();
        std::fs::write(&self.file, text).map_err(|e| format!("could not save the device setting: {e}"))
    }
}

pub fn is_universal(app: &Path) -> Option<bool> {
    let info = if app.is_dir() {
        plist::Value::from_file(app.join("Info.plist")).ok()?
    } else {
        let f = std::fs::File::open(app).ok()?;
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
        let names = appemulon::compat::ipa::entry_names(&zip).ok()?;
        let prefix = appemulon::compat::ipa::app_prefix(names.iter().map(String::as_str))?;
        let bytes = appemulon::compat::ipa::read_entry(&mut zip, &format!("{prefix}Info.plist")).ok()?;
        plist::Value::from_reader(std::io::Cursor::new(bytes)).ok()?
    };
    Some(appemulon_runtime::is_universal(info.as_dictionary()?))
}

#[cfg(test)]
mod tests {
    use super::{Device, DeviceChoice, DEFAULT};

    #[test]
    fn defaults_to_ipad_and_persists_per_bundle() {
        let dir = std::env::temp_dir().join(format!("appemulon-devices-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = DeviceChoice::load(&dir);
        assert_eq!(c.get("com.example.a"), DEFAULT);
        c.set("com.example.a", Device::IPhone).unwrap();
        c.set("com.example.b", Device::IPhone).unwrap();
        c.set("com.example.b", Device::IPad).unwrap();
        let again = DeviceChoice::load(&dir);
        assert_eq!(again.get("com.example.a"), Device::IPhone);
        assert_eq!(again.get("com.example.b"), Device::IPad);
        assert_eq!(again.get("com.example.c"), Device::IPad);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

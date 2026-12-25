use std::path::{Path, PathBuf};

pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("fr", "French"),
    ("de", "German"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("sv", "Swedish"),
    ("da", "Danish"),
    ("nb", "Norwegian"),
    ("fi", "Finnish"),
    ("pl", "Polish"),
    ("tr", "Turkish"),
    ("ru", "Russian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh-Hans", "Chinese (Simplified)"),
    ("zh-Hant", "Chinese (Traditional)"),
];

const REGIONS: &[&str] = &["Africa/", "America/", "Antarctica/", "Asia/", "Atlantic/", "Australia/", "Europe/", "Indian/", "Pacific/"];

pub const AUTOMATIC: &str = "auto";

pub struct Settings {
    file: PathBuf,
    pub language: String,
    pub time_zone: String,
}

impl Settings {
    pub fn load(data: &Path) -> Settings {
        let file = data.join("settings.txt");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let value = |key: &str| text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string()));
        let language = value("language").filter(|v| LANGUAGES.iter().any(|(code, _)| code == v)).unwrap_or_else(|| "en".to_string());
        let time_zone = value("timezone").filter(|v| appemulon_runtime::time_zone_offset(v).is_some()).unwrap_or_else(|| AUTOMATIC.to_string());
        Settings { file, language, time_zone }
    }

    pub fn save(&self) -> Result<(), String> {
        std::fs::write(&self.file, format!("language={}\ntimezone={}\n", self.language, self.time_zone)).map_err(|e| format!("could not save the settings: {e}"))
    }
}

pub fn language_name(code: &str) -> &'static str {
    LANGUAGES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n).unwrap_or("English")
}

fn offset_label(seconds: i32) -> String {
    if seconds == 0 {
        return "UTC".to_string();
    }
    let minutes = seconds.abs() / 60;
    let sign = if seconds < 0 { '-' } else { '+' };
    if minutes % 60 == 0 {
        format!("UTC{sign}{}", minutes / 60)
    } else {
        format!("UTC{sign}{}:{:02}", minutes / 60, minutes % 60)
    }
}

pub fn time_zone_label(name: &str) -> String {
    let offset = offset_label(appemulon_runtime::time_zone_offset(name).unwrap_or(0));
    if REGIONS.iter().any(|r| name.starts_with(r)) {
        format!("{} ({offset})", name.replace('_', " "))
    } else {
        offset
    }
}

pub fn automatic_label() -> String {
    match appemulon_runtime::host_time_zone() {
        Some(z) => format!("Automatic: {}", time_zone_label(&z)),
        None => "Automatic: UTC".to_string(),
    }
}

pub fn matching_time_zones(filter: &str) -> Vec<&'static str> {
    let words: Vec<String> = filter.to_lowercase().split_whitespace().map(str::to_string).collect();
    std::iter::once("UTC")
        .chain(appemulon_runtime::time_zone_names().filter(|n| REGIONS.iter().any(|r| n.starts_with(r))))
        .filter(|n| {
            let label = time_zone_label(n).to_lowercase();
            words.iter().all(|w| label.contains(w.as_str()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keep_both_values_and_ignore_unknown_ones() {
        let dir = std::env::temp_dir().join(format!("appemulon-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Settings::load(&dir);
        assert_eq!((s.language.as_str(), s.time_zone.as_str()), ("en", AUTOMATIC));
        s.language = "ja".to_string();
        s.time_zone = "Asia/Tokyo".to_string();
        s.save().unwrap();
        let s = Settings::load(&dir);
        assert_eq!((s.language.as_str(), s.time_zone.as_str()), ("ja", "Asia/Tokyo"));
        std::fs::write(dir.join("settings.txt"), "language=fr\ntimezone=Mars/Base\n").unwrap();
        let s = Settings::load(&dir);
        assert_eq!((s.language.as_str(), s.time_zone.as_str()), ("fr", AUTOMATIC));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn time_zones_are_labelled_and_searchable() {
        assert_eq!(time_zone_label("Asia/Tokyo"), "Asia/Tokyo (UTC+9)");
        assert_eq!(time_zone_label("Asia/Kolkata"), "Asia/Kolkata (UTC+5:30)");
        assert_eq!(time_zone_label("Etc/GMT+11"), "UTC-11");
        assert_eq!(time_zone_label("UTC"), "UTC");
        assert_eq!(matching_time_zones("tokyo"), vec!["Asia/Tokyo"]);
        assert!(matching_time_zones("new york").contains(&"America/New_York"));
        assert!(matching_time_zones("").len() > 300);
        assert!(matching_time_zones("nowhere").is_empty());
    }
}

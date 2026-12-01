use plist::{Dictionary, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Play {
    pub seconds: u64,
    pub sessions: u64,
    pub last: u64,
}

#[derive(Default)]
pub struct PlayLog {
    games: HashMap<String, Play>,
}

fn file(data: &Path) -> PathBuf {
    data.join("playtime.plist")
}

fn number(d: &Dictionary, k: &str) -> u64 {
    d.get(k).and_then(|v| v.as_unsigned_integer()).unwrap_or(0)
}

impl PlayLog {
    pub fn load(data: &Path) -> PlayLog {
        let Ok(v) = Value::from_file(file(data)) else { return PlayLog::default() };
        let Some(d) = v.as_dictionary() else { return PlayLog::default() };
        let games = d
            .iter()
            .filter_map(|(k, v)| {
                let g = v.as_dictionary()?;
                Some((k.clone(), Play { seconds: number(g, "seconds"), sessions: number(g, "sessions"), last: number(g, "last") }))
            })
            .collect();
        PlayLog { games }
    }

    pub fn save(&self, data: &Path) -> Result<(), String> {
        std::fs::create_dir_all(data).map_err(|e| e.to_string())?;
        let mut root = Dictionary::new();
        for (k, p) in &self.games {
            let mut d = Dictionary::new();
            d.insert("seconds".into(), Value::Integer(p.seconds.into()));
            d.insert("sessions".into(), Value::Integer(p.sessions.into()));
            d.insert("last".into(), Value::Integer(p.last.into()));
            root.insert(k.clone(), Value::Dictionary(d));
        }
        Value::Dictionary(root).to_file_xml(file(data)).map_err(|e| e.to_string())
    }

    pub fn get(&self, bundle_id: &str) -> Play {
        self.games.get(bundle_id).copied().unwrap_or_default()
    }

    pub fn record(&mut self, bundle_id: &str, seconds: u64, ended: u64) {
        let p = self.games.entry(bundle_id.to_string()).or_default();
        p.seconds += seconds;
        p.sessions += 1;
        p.last = p.last.max(ended);
    }
}

pub fn duration(seconds: u64) -> String {
    match seconds {
        0 => "No play time yet".into(),
        1..=59 => "Under a minute".into(),
        60..=3599 => format!("{} min", seconds / 60),
        _ => format!("{} h {:02} min", seconds / 3600, seconds % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::{duration, PlayLog};

    #[test]
    fn durations() {
        assert_eq!(duration(0), "No play time yet");
        assert_eq!(duration(42), "Under a minute");
        assert_eq!(duration(12 * 60 + 5), "12 min");
        assert_eq!(duration(3 * 3600 + 5 * 60 + 9), "3 h 05 min");
    }

    #[test]
    fn records_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("appemulon-playtime-test-{}", std::process::id()));
        let mut log = PlayLog::default();
        log.record("com.example.game", 90, 1000);
        log.record("com.example.game", 30, 900);
        log.save(&dir).unwrap();
        let back = PlayLog::load(&dir).get("com.example.game");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(back.seconds, 120);
        assert_eq!(back.sessions, 2);
        assert_eq!(back.last, 1000);
        assert_eq!(PlayLog::default().get("com.example.other").sessions, 0);
    }
}

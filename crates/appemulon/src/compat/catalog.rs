use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const DEFAULT_FRAMES: u64 = 600;
pub const MISSING_KEPT: usize = 30;

fn default_frames() -> u64 {
    DEFAULT_FRAMES
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    #[serde(default)]
    pub bundle_id: String,
    #[serde(default)]
    pub version: String,
    pub score: u8,
    pub status: String,
    #[serde(default)]
    pub ipa: String,
    #[serde(default = "default_frames")]
    pub frames: u64,
    #[serde(default)]
    pub taps: Vec<String>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub reference: bool,
    #[serde(default)]
    pub missing: Vec<String>,
    #[serde(default)]
    pub missing_total: usize,
}

impl Game {
    pub fn new(name: &str, score: u8, status: &str) -> Game {
        Game {
            name: name.to_string(),
            bundle_id: String::new(),
            version: String::new(),
            score,
            status: status.to_string(),
            ipa: String::new(),
            frames: DEFAULT_FRAMES,
            taps: Vec::new(),
            timeout: None,
            verified: false,
            reference: false,
            missing: Vec::new(),
            missing_total: 0,
        }
    }

    pub fn missing_count(&self) -> usize {
        self.missing_total.max(self.missing.len())
    }

    pub fn set_missing(&mut self, all: &[String]) {
        self.missing = all.iter().take(MISSING_KEPT).cloned().collect();
        self.missing_total = if all.len() > self.missing.len() { all.len() } else { 0 };
    }
}

#[derive(Debug, Deserialize)]
struct Catalog {
    #[serde(default)]
    game: Vec<Game>,
}

pub fn parse_tap(s: &str) -> Result<(f32, f32, f64), String> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 3 {
        return Err("expected x,y,seconds in screen points".into());
    }
    let x = parts[0].trim().parse::<f32>().map_err(|e| e.to_string())?;
    let y = parts[1].trim().parse::<f32>().map_err(|e| e.to_string())?;
    let t = parts[2].trim().parse::<f64>().map_err(|e| e.to_string())?;
    Ok((x, y, t))
}

pub fn parse_swipe(s: &str) -> Result<Vec<(f64, appemulon_host::TouchPhase, f32, f32)>, String> {
    let v: Vec<f64> = s.split(',').map(|p| p.trim().parse::<f64>().map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
    let [x0, y0, x1, y1, t] = v[..] else {
        return Err("expected x0,y0,x1,y1,seconds in screen points".into());
    };
    const STEPS: usize = 12;
    const STEP: f64 = 1.0 / 30.0;
    let at = |k: usize| {
        let f = k as f64 / STEPS as f64;
        ((x0 + (x1 - x0) * f) as f32, (y0 + (y1 - y0) * f) as f32)
    };
    let mut out = vec![(t, appemulon_host::TouchPhase::Began, x0 as f32, y0 as f32)];
    for k in 1..=STEPS {
        let (x, y) = at(k);
        out.push((t + k as f64 * STEP, appemulon_host::TouchPhase::Moved, x, y));
    }
    out.push((t + (STEPS + 1) as f64 * STEP, appemulon_host::TouchPhase::Ended, x1 as f32, y1 as f32));
    Ok(out)
}

pub fn parse(text: &str) -> Result<Vec<Game>, String> {
    let catalog: Catalog = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut names = HashSet::new();
    for g in &catalog.game {
        if g.name.trim().is_empty() {
            return Err("a game has an empty name".into());
        }
        if !names.insert(g.name.to_lowercase()) {
            return Err(format!("the game \"{}\" is listed twice", g.name));
        }
        if g.score > 10 {
            return Err(format!("{}: score {} is above 10", g.name, g.score));
        }
        if g.frames == 0 {
            return Err(format!("{}: frames must be at least 1", g.name));
        }
        for t in &g.taps {
            parse_tap(t).map_err(|e| format!("{}: tap \"{t}\": {e}", g.name))?;
        }
    }
    Ok(catalog.game)
}

pub fn load(path: &Path) -> Result<Vec<Game>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| quoted(s)).collect::<Vec<_>>().join(", "))
}

pub fn to_toml(games: &[Game]) -> String {
    let mut out = String::new();
    for (i, g) in games.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str("[[game]]\n");
        out.push_str(&format!("name = {}\n", quoted(&g.name)));
        out.push_str(&format!("bundle_id = {}\n", quoted(&g.bundle_id)));
        out.push_str(&format!("version = {}\n", quoted(&g.version)));
        out.push_str(&format!("score = {}\n", g.score));
        out.push_str(&format!("status = {}\n", quoted(&g.status)));
        out.push_str(&format!("ipa = {}\n", quoted(&g.ipa)));
        out.push_str(&format!("frames = {}\n", g.frames));
        if !g.taps.is_empty() {
            out.push_str(&format!("taps = {}\n", list(&g.taps)));
        }
        if let Some(t) = g.timeout {
            out.push_str(&format!("timeout = {t}\n"));
        }
        if g.verified {
            out.push_str("verified = true\n");
        }
        if g.reference {
            out.push_str("reference = true\n");
        }
        if !g.missing.is_empty() {
            out.push_str(&format!("missing = {}\n", list(&g.missing)));
        }
        if g.missing_total > g.missing.len() {
            out.push_str(&format!("missing_total = {}\n", g.missing_total));
        }
    }
    out
}

pub fn save(path: &Path, games: &[Game]) -> Result<(), String> {
    let text = to_toml(games);
    let text = match std::fs::read_to_string(path) {
        Ok(old) if old.contains("\r\n") => text.replace('\n', "\r\n"),
        _ => text,
    };
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("game");
    }
    out
}

pub fn slugs(games: &[Game]) -> Vec<String> {
    unique_slugs(games.iter().map(|g| g.name.as_str()))
}

pub fn unique_slugs<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    names
        .map(|n| {
            let base = slug(n);
            let mut s = base.clone();
            let mut k = 2;
            while !seen.insert(s.clone()) {
                s = format!("{base}-{k}");
                k += 1;
            }
            s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries_with_defaults() {
        let games = parse(
            "[[game]]\nname = \"A\"\nbundle_id = \"com.a\"\nversion = \"1.0\"\nscore = 8\nstatus = \"Playable\"\nipa = \"a.ipa\"\ntaps = [\"10,20,3\"]\n\n[[game]]\nname = \"B\"\nscore = 0\nstatus = \"Does not start\"\n",
        )
        .unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].taps, vec!["10,20,3".to_string()]);
        assert_eq!(games[1].frames, DEFAULT_FRAMES);
        assert!(games[1].ipa.is_empty());
        assert!(!games[1].verified);
    }

    #[test]
    fn rejects_bad_entries() {
        assert!(parse("[[game]]\nname = \"A\"\nscore = 11\nstatus = \"x\"\n").is_err());
        assert!(parse("[[game]]\nname = \"A\"\nscore = 1\nstatus = \"x\"\ntaps = [\"1,2\"]\n").is_err());
        assert!(parse("[[game]]\nname = \"A\"\nscore = 1\nstatus = \"x\"\n[[game]]\nname = \"a\"\nscore = 1\nstatus = \"x\"\n").is_err());
    }

    #[test]
    fn slugs_are_unique() {
        let g = |n: &str| Game::new(n, 0, "");
        assert_eq!(slugs(&[g("Fruit Ninja HD (iPad)"), g("Fruit-Ninja HD iPad")]), vec!["fruit-ninja-hd-ipad".to_string(), "fruit-ninja-hd-ipad-2".to_string()]);
        assert_eq!(slug("Minecraft – Pocket Edition"), "minecraft-pocket-edition");
    }

    #[test]
    fn writes_back_what_it_reads_with_manual_fields() {
        let text = "[[game]]\nname = \"Minecraft – \\\"Pocket\\\" Edition\"\nbundle_id = \"com.mojang\"\nversion = \"0.1.2\"\nscore = 8\nstatus = \"Playable\"\nipa = \"mc.ipa\"\nframes = 900\ntaps = [\"512,384,12\", \"10,20,3.5\"]\ntimeout = 240\nverified = true\nreference = true\n\n[[game]]\nname = \"New\"\nbundle_id = \"com.new\"\nversion = \"1\"\nscore = 3\nstatus = \"Reaches its title or menus\"\nipa = \"new.ipa\"\nframes = 600\nmissing = [\"_SecTrustEvaluate\", \"@selector(addConstraint:)\"]\nmissing_total = 41\n";
        let games = parse(text).unwrap();
        assert_eq!(games[0].taps.len(), 2);
        assert_eq!(games[0].timeout, Some(240));
        assert!(games[0].verified && games[0].reference && !games[1].reference);
        assert_eq!(games[1].missing_count(), 41);
        assert_eq!(to_toml(&games), text);
        assert_eq!(parse(&to_toml(&games)).unwrap(), games);
    }

    #[test]
    fn keeps_the_first_missing_items_and_the_total() {
        let mut g = Game::new("A", 3, "x");
        let all: Vec<String> = (0..MISSING_KEPT + 5).map(|i| format!("_f{i:02}")).collect();
        g.set_missing(&all);
        assert_eq!(g.missing.len(), MISSING_KEPT);
        assert_eq!(g.missing_count(), MISSING_KEPT + 5);
        g.set_missing(&all[..2]);
        assert_eq!(g.missing_total, 0);
        assert_eq!(g.missing_count(), 2);
    }
}

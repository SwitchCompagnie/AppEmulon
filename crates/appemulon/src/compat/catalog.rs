use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const DEFAULT_FRAMES: u64 = 600;

fn default_frames() -> u64 {
    DEFAULT_FRAMES
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    let mut seen = HashSet::new();
    games
        .iter()
        .map(|g| {
            let base = slug(&g.name);
            let mut s = base.clone();
            let mut n = 2;
            while !seen.insert(s.clone()) {
                s = format!("{base}-{n}");
                n += 1;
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
    }

    #[test]
    fn rejects_bad_entries() {
        assert!(parse("[[game]]\nname = \"A\"\nscore = 11\nstatus = \"x\"\n").is_err());
        assert!(parse("[[game]]\nname = \"A\"\nscore = 1\nstatus = \"x\"\ntaps = [\"1,2\"]\n").is_err());
        assert!(parse("[[game]]\nname = \"A\"\nscore = 1\nstatus = \"x\"\n[[game]]\nname = \"a\"\nscore = 1\nstatus = \"x\"\n").is_err());
    }

    #[test]
    fn slugs_are_unique() {
        let g = |n: &str| Game { name: n.into(), bundle_id: String::new(), version: String::new(), score: 0, status: String::new(), ipa: String::new(), frames: 1, taps: vec![], timeout: None };
        assert_eq!(slugs(&[g("Fruit Ninja HD (iPad)"), g("Fruit-Ninja HD iPad")]), vec!["fruit-ninja-hd-ipad".to_string(), "fruit-ninja-hd-ipad-2".to_string()]);
        assert_eq!(slug("Minecraft – Pocket Edition"), "minecraft-pocket-edition");
    }
}

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::OnceLock;

const MANIFEST: &str = include_str!("../../../../compat/games.toml");

#[derive(Clone, Debug, PartialEq)]
pub struct Tested {
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub score: Option<u8>,
    pub status: String,
}

#[derive(Clone, Copy)]
pub struct Match<'a> {
    pub game: &'a Tested,
    pub exact: bool,
}

fn text(v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(s) => Some(s.trim().to_string()),
        toml::Value::Integer(i) => Some(i.to_string()),
        toml::Value::Float(f) => Some(f.to_string()),
        _ => None,
    }
}

fn score(v: &toml::Value) -> Option<u8> {
    let n = match v {
        toml::Value::Integer(i) => *i as f64,
        toml::Value::Float(f) => *f,
        toml::Value::String(s) => s.split('/').next()?.trim().parse().ok()?,
        _ => return None,
    };
    n.is_finite().then(|| n.round().clamp(0.0, 10.0) as u8)
}

pub fn parse(manifest: &str) -> Vec<Tested> {
    let Ok(table) = manifest.parse::<toml::Table>() else { return Vec::new() };
    let Some(games) = table.get("game").and_then(|v| v.as_array()) else { return Vec::new() };
    games
        .iter()
        .filter_map(|g| {
            let t = g.as_table()?;
            let get = |k: &str| t.get(k).and_then(text).unwrap_or_default();
            let bundle_id = get("bundle_id");
            if bundle_id.is_empty() {
                return None;
            }
            Some(Tested { name: get("name"), bundle_id, version: get("version"), score: t.get("score").and_then(score), status: get("status") })
        })
        .collect()
}

fn index() -> &'static HashMap<String, Vec<Tested>> {
    static INDEX: OnceLock<HashMap<String, Vec<Tested>>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map: HashMap<String, Vec<Tested>> = HashMap::new();
        for g in parse(MANIFEST) {
            map.entry(g.bundle_id.to_ascii_lowercase()).or_default().push(g);
        }
        map
    })
}

fn parts(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(u64::MAX)).collect()
}

fn closeness(installed: &[u64], tested: &[u64]) -> (Reverse<usize>, u64, bool) {
    let n = installed.len().max(tested.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    match (0..n).find(|&i| at(installed, i) != at(tested, i)) {
        Some(i) => (Reverse(i), at(installed, i).abs_diff(at(tested, i)), at(tested, i) > at(installed, i)),
        None => (Reverse(n), 0, false),
    }
}

fn same_version(a: &str, b: &str) -> bool {
    let (pa, pb) = (parts(a), parts(b));
    if pa.is_empty() || pb.is_empty() {
        return a.trim().eq_ignore_ascii_case(b.trim());
    }
    closeness(&pa, &pb) == (Reverse(pa.len().max(pb.len())), 0, false)
}

pub fn find<'a>(games: &'a [Tested], bundle_id: &str, version: &str) -> Option<Match<'a>> {
    let candidates: Vec<&Tested> = games.iter().filter(|g| g.bundle_id.eq_ignore_ascii_case(bundle_id)).collect();
    if let Some(g) = candidates.iter().find(|g| same_version(&g.version, version)) {
        return Some(Match { game: g, exact: true });
    }
    let installed = parts(version);
    candidates.into_iter().min_by_key(|g| closeness(&installed, &parts(&g.version))).map(|game| Match { game, exact: false })
}

pub fn lookup(bundle_id: &str, version: &str) -> Option<Match<'static>> {
    find(index().get(&bundle_id.to_ascii_lowercase())?, bundle_id, version)
}

#[cfg(test)]
mod tests {
    use super::{find, index, lookup, parse};

    const SAMPLE: &str = r#"
[meta]
updated = 2026-11-30

[[game]]
name = "Temple Run"
bundle_id = "com.imangi.templerun"
version = "1.5"
score = 7
status = "Playable"
notes = ["hold the arrows"]
tested_on = { os = "Windows", build = 1 }

[[game]]
name = "Temple Run"
bundle_id = "com.imangi.templerun"
version = "1.0.2"
score = 4.6
status = "Reaches the menu"

[[game]]
name = "Temple Run"
bundle_id = "com.imangi.templerun"
version = "2.1"
score = 9
status = "Plays smoothly"

[[game]]
name = "No identifier"
version = "1.0"

[[game]]
name = "Score as text"
bundle_id = "com.example.text"
version = 2
score = "8/10"
status = "Playable"
extra = true
"#;

    #[test]
    fn tolerates_extra_fields() {
        let g = parse(SAMPLE);
        assert_eq!(g.len(), 4);
        assert_eq!(g[0].score, Some(7));
        assert_eq!(g[1].score, Some(5));
        assert_eq!(g[3].version, "2");
        assert_eq!(g[3].score, Some(8));
    }

    #[test]
    fn invalid_manifest_is_empty() {
        assert!(parse("[[game]\nname = ").is_empty());
        assert!(parse("").is_empty());
    }

    #[test]
    fn exact_version_wins() {
        let g = parse(SAMPLE);
        let m = find(&g, "COM.IMANGI.TEMPLERUN", "1.5.0").unwrap();
        assert!(m.exact);
        assert_eq!(m.game.version, "1.5");
    }

    #[test]
    fn closest_version() {
        let g = parse(SAMPLE);
        let m = find(&g, "com.imangi.templerun", "1.4").unwrap();
        assert!(!m.exact);
        assert_eq!(m.game.version, "1.5");
        assert_eq!(find(&g, "com.imangi.templerun", "1.0.3").unwrap().game.version, "1.0.2");
        assert_eq!(find(&g, "com.imangi.templerun", "3.0").unwrap().game.version, "2.1");
        assert!(!find(&g, "com.imangi.templerun", "").unwrap().exact);
    }

    #[test]
    fn unknown_game() {
        assert!(find(&parse(SAMPLE), "com.example.unknown", "1.0").is_none());
    }

    #[test]
    fn embedded_manifest_parses() {
        assert!(!index().is_empty());
        assert!(index().values().flatten().all(|g| g.score.is_none_or(|s| s <= 10)));
        let g = index().values().flatten().next().unwrap();
        assert!(lookup(&g.bundle_id.to_uppercase(), &g.version).unwrap().exact);
    }
}

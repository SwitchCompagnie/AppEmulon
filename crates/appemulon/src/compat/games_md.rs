use super::catalog::Game;

pub const HEADER: &str = "| Game | Version tested | Score | Status | Checked | Not implemented |";
const SHOWN_MISSING: usize = 2;

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

pub fn missing_summary(g: &Game) -> String {
    let n = g.missing_count();
    if n == 0 {
        return String::new();
    }
    let mut names: Vec<String> = g.missing.iter().take(SHOWN_MISSING).map(|s| format!("`{}`", s.replace('`', "'"))).collect();
    if n > names.len() {
        names.push("…".into());
    }
    format!("{n}: {}", names.join(", "))
}

pub fn table(games: &[Game]) -> String {
    let mut order: Vec<&Game> = games.iter().collect();
    order.sort_by(|a, b| b.score.cmp(&a.score).then(b.verified.cmp(&a.verified)));
    let mut out = String::new();
    out.push_str(HEADER);
    out.push('\n');
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for g in order {
        out.push_str(&format!(
            "| {} | {} | {}/10 | {} | {} | {} |\n",
            cell(&g.name),
            cell(&g.version),
            g.score,
            cell(&g.status),
            if g.verified { "by hand" } else { "auto" },
            cell(&missing_summary(g))
        ));
    }
    out
}

pub fn splice(doc: &str, games: &[Game]) -> Result<String, String> {
    let lines: Vec<&str> = doc.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.trim_start().starts_with("| Game |"))
        .ok_or("no table starting with \"| Game |\" was found")?;
    let end = lines[start..]
        .iter()
        .position(|l| !l.trim_start().starts_with('|'))
        .map(|n| start + n)
        .unwrap_or(lines.len());
    let mut out = String::new();
    for l in &lines[..start] {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str(&table(games));
    for l in &lines[end..] {
        out.push_str(l);
        out.push('\n');
    }
    if !doc.ends_with('\n') && out.ends_with('\n') {
        out.pop();
    }
    if doc.contains("\r\n") {
        out = out.replace('\n', "\r\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str, score: u8) -> Game {
        Game { version: "1.0".into(), verified: true, ..Game::new(name, score, "s|t") }
    }

    #[test]
    fn replaces_only_the_table_and_sorts_by_score() {
        let doc = "# T\n\nintro\n\n| Game | Version tested | Status |\n| --- | --- | --- |\n| Old | 1 | x |\n\nafter\n";
        let mut auto = game("Auto", 2);
        auto.verified = false;
        auto.set_missing(&["_a".to_string(), "_b".to_string(), "@selector(c)".to_string()]);
        let games = [game("Low", 2), game("High", 9), auto, game("Mid", 2)];
        let out = splice(doc, &games).unwrap();
        assert_eq!(
            out,
            "# T\n\nintro\n\n| Game | Version tested | Score | Status | Checked | Not implemented |\n| --- | --- | --- | --- | --- | --- |\n| High | 1.0 | 9/10 | s\\|t | by hand |  |\n| Low | 1.0 | 2/10 | s\\|t | by hand |  |\n| Mid | 1.0 | 2/10 | s\\|t | by hand |  |\n| Auto | 1.0 | 2/10 | s\\|t | auto | 3: `_a`, `_b`, … |\n\nafter\n"
        );
        assert_eq!(splice(&out, &games).unwrap(), out);
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let doc = "a\r\n| Game | Status |\r\n| --- | --- |\r\nb\r\n";
        let out = splice(doc, &[game("X", 3)]).unwrap();
        assert_eq!(out, "a\r\n| Game | Version tested | Score | Status | Checked | Not implemented |\r\n| --- | --- | --- | --- | --- | --- |\r\n| X | 1.0 | 3/10 | s\\|t | by hand |  |\r\nb\r\n");
    }
}

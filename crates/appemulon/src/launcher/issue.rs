pub const NEW_ISSUE: &str = "https://github.com/SwitchCompagnie/AppEmulon/issues/new";
pub const TEMPLATE: &str = "game-does-not-work.yml";
const MAX_URL: usize = 7600;

pub struct Problem {
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub min_os: String,
    pub status: String,
    pub summary: Option<String>,
    pub missing: Vec<String>,
    pub system: String,
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn replace_ignore_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let find = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&find) {
        out.push_str(&text[at..at + i]);
        out.push_str(with);
        at += i + find.len();
    }
    out.push_str(&text[at..]);
    out
}

fn mask_user_dirs(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let next = ["\\users\\", "/users/", "/home/"].iter().filter_map(|m| lower[at..].find(m).map(|i| (at + i, m.len()))).min();
        let Some((i, len)) = next else { break };
        let start = i + len;
        let end = text[start..].find(['\\', '/', '\'', '"', '\n', ':', ',', ';']).map(|e| start + e).unwrap_or(text.len());
        out.push_str(&text[at..start]);
        if text[start..end].starts_with('<') || end == start {
            out.push_str(&text[start..end]);
        } else {
            out.push_str("<user>");
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

pub fn scrub(text: &str, homes: &[String], users: &[String]) -> String {
    let mut out = text.to_string();
    let mut homes: Vec<String> = homes.iter().filter(|h| h.len() > 3).flat_map(|h| [h.clone(), h.replace('\\', "/"), h.replace('/', "\\")]).collect();
    homes.sort_by_key(|h| std::cmp::Reverse(h.len()));
    for h in &homes {
        out = replace_ignore_case(&out, h.trim_end_matches(['\\', '/']), "~");
    }
    out = mask_user_dirs(&out);
    for u in users.iter().filter(|u| u.chars().count() >= 3) {
        out = replace_ignore_case(&out, u, "<user>");
    }
    out
}

pub fn local_identity() -> (Vec<String>, Vec<String>) {
    let homes = ["USERPROFILE", "HOME"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.is_empty()).collect();
    let users = ["USERNAME", "USER", "LOGNAME"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.is_empty()).collect();
    (homes, users)
}


fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn url(p: &Problem, homes: &[String], users: &[String]) -> String {
    let clean = |s: &str| scrub(s, homes, users);
    let mut version = if p.version.is_empty() { "unknown".to_string() } else { format!("Version {}", p.version) };
    if !p.min_os.is_empty() {
        version.push_str(&format!(" · iOS {}+", p.min_os));
    }
    let bundle = if p.bundle_id.is_empty() { "unknown".to_string() } else { p.bundle_id.clone() };
    let fixed = [
        ("template", TEMPLATE.to_string()),
        ("title", clean(&shorten(&format!("[App] {} {}", p.name, p.version).trim().to_string(), 120))),
        ("app", clean(&shorten(&p.name, 120))),
        ("version", clean(&shorten(&version, 120))),
        ("bundle", clean(&shorten(&bundle, 160))),
        ("status", p.status.clone()),
        ("system", clean(&shorten(&p.system, 200))),
    ];
    let mut base = String::from(NEW_ISSUE);
    for (i, (k, v)) in fixed.iter().enumerate() {
        base.push(if i == 0 { '?' } else { '&' });
        base.push_str(k);
        base.push('=');
        base.push_str(&encode(v));
    }
    base.push_str("&report=");
    let room = MAX_URL.saturating_sub(base.len());
    let mut head = format!("{}\n", p.name);
    if let Some(s) = &p.summary {
        head.push_str(&shorten(s, 1200));
        head.push('\n');
    }
    let head = clean(&head);
    let mut body = encode(&head);
    if body.len() > room {
        body.clear();
        for c in head.chars() {
            let e = encode(c.encode_utf8(&mut [0; 4]));
            if body.len() + e.len() > room {
                break;
            }
            body.push_str(&e);
        }
        return base + &body;
    }
    let more = |n: usize| encode(&format!("- … and {n} more (see the full log)\n"));
    let reserve = more(p.missing.len()).len();
    for (i, m) in p.missing.iter().enumerate() {
        let line = encode(&clean(&format!("- {}\n", shorten(m, 300))));
        let last = i + 1 == p.missing.len();
        if body.len() + line.len() + if last { 0 } else { reserve } > room {
            let tail = more(p.missing.len() - i);
            if body.len() + tail.len() <= room {
                body.push_str(&tail);
            }
            break;
        }
        body.push_str(&line);
    }
    base + &body
}

pub fn os_description() -> String {
    let probe = if cfg!(windows) { ("cmd", vec!["/C", "ver"]) } else { ("uname", vec!["-sr"]) };
    let mut cmd = std::process::Command::new(probe.0);
    cmd.args(&probe.1).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let found = cmd.output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty());
    let text = match found {
        Some(s) if cfg!(windows) => match s.split_once("[Version ") {
            Some((_, v)) => format!("Windows {}", v.trim_end_matches(']').trim()),
            None => s,
        },
        Some(s) => s,
        None => std::env::consts::OS.to_string(),
    };
    format!("{text} ({})", std::env::consts::ARCH)
}

pub fn system() -> String {
    format!("AppEmulon {} · {}", env!("CARGO_PKG_VERSION"), os_description())
}

#[cfg(test)]
mod tests {
    use super::{scrub, url, Problem, MAX_URL, NEW_ISSUE};

    fn problem(missing: usize) -> Problem {
        Problem {
            name: "Temple Run".into(),
            bundle_id: "com.imangi.templerun".into(),
            version: "1.5".into(),
            min_os: "3.0".into(),
            status: "Not supported yet".into(),
            summary: Some("Uses 2 features AppEmulon does not implement yet; save in C:\\Users\\Jane Doe\\AppData\\Roaming\\AppEmulon".into()),
            missing: (0..missing).map(|i| format!("Function some_long_function_name_number_{i}()")).collect(),
            system: "AppEmulon 1.0.1 · Windows 10.0.26300 (x86_64)".into(),
        }
    }

    fn decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn prefilled_fields() {
        let u = url(&problem(2), &[], &[]);
        assert!(u.starts_with(&format!("{NEW_ISSUE}?template=game-does-not-work.yml&title=")));
        let d = decode(&u);
        assert!(d.contains("&app=Temple Run&"));
        assert!(d.contains("&version=Version 1.5 · iOS 3.0+&"));
        assert!(d.contains("&bundle=com.imangi.templerun&"));
        assert!(d.contains("&status=Not supported yet&"));
        assert!(d.contains("&system=AppEmulon 1.0.1 · Windows 10.0.26300 (x86_64)"));
        assert!(d.contains("- Function some_long_function_name_number_1()"));
        assert!(!u.contains(' '));
    }

    #[test]
    fn never_leaks_the_user() {
        let homes = vec!["C:\\Users\\Jane Doe".to_string()];
        let users = vec!["Jane Doe".to_string()];
        let d = decode(&url(&problem(1), &homes, &users));
        assert!(!d.contains("Jane"));
        assert!(d.contains("~\\AppData\\Roaming\\AppEmulon"));
        assert_eq!(scrub("/home/bob/games/x.ipa and C:\\Users\\alice\\x", &[], &[]), "/home/<user>/games/x.ipa and C:\\Users\\<user>\\x");
        assert_eq!(scrub("opened c:/users/jane doe/Desktop", &homes, &users), "opened ~/Desktop");
        assert_eq!(scrub("thread pid 42 ok", &[], &["al".into()]), "thread pid 42 ok");
    }

    #[test]
    fn fits_url_limits() {
        let u = url(&problem(2000), &[], &[]);
        assert!(u.len() <= MAX_URL);
        assert!(decode(&u).contains("more (see the full log)"));
        let mut p = problem(0);
        p.summary = Some("x".repeat(50_000));
        assert!(url(&p, &[], &[]).len() <= MAX_URL);
    }

    #[test]
    fn without_report() {
        let mut p = problem(0);
        p.summary = None;
        p.version.clear();
        p.min_os.clear();
        let d = decode(&url(&p, &[], &[]));
        assert!(d.contains("&version=unknown&"));
        assert!(d.ends_with("&report=Temple Run\n"));
    }
}

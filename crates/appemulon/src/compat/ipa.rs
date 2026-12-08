use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arch {
    Arm32,
    Arm64Only,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpaInfo {
    pub file: String,
    pub size: u64,
    pub mtime: u64,
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub bundle_version: String,
    pub exe_hash: String,
    pub arch: Arch,
    pub encrypted: bool,
    pub error: Option<String>,
}

impl IpaInfo {
    pub fn matches_version(&self, v: &str) -> bool {
        let v = v.trim();
        v.is_empty() || v == self.version || v == self.bundle_version
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub keep: usize,
    pub duplicates: Vec<usize>,
}

pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn file_hash(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        for b in &buf[..n] {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    Ok(format!("{h:016x}"))
}

pub fn signature(path: &Path) -> (u64, u64) {
    let Ok(md) = std::fs::metadata(path) else { return (0, 0) };
    let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    (md.len(), mtime)
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn le32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

const CPU_ARM: u32 = 12;
const CPU_ARM64: u32 = 0x0100_000c;

fn arch_of(cpus: &[u32]) -> Arch {
    if cpus.contains(&CPU_ARM) {
        Arch::Arm32
    } else if cpus.contains(&CPU_ARM64) {
        Arch::Arm64Only
    } else {
        Arch::Other(cpus.iter().map(|c| format!("{c:#x}")).collect::<Vec<_>>().join(", "))
    }
}

pub fn detect_arch(exe: &[u8]) -> Arch {
    match be32(exe, 0) {
        Some(0xcafe_babe) | Some(0xcafe_babf) => {
            let n = be32(exe, 4).unwrap_or(0).min(32) as usize;
            let step = if be32(exe, 0) == Some(0xcafe_babf) { 32 } else { 20 };
            let cpus: Vec<u32> = (0..n).filter_map(|i| be32(exe, 8 + i * step)).collect();
            arch_of(&cpus)
        }
        _ => match le32(exe, 0) {
            Some(0xfeed_face) | Some(0xfeed_facf) => arch_of(&[le32(exe, 4).unwrap_or(0)]),
            other => Arch::Other(format!("not a Mach-O file (magic {:#x})", other.unwrap_or(0))),
        },
    }
}

fn text(d: &plist::Dictionary, key: &str) -> Option<String> {
    d.get(key).and_then(|v| v.as_string()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && !s.contains("${"))
}

pub fn app_prefix<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut found: Vec<String> = names
        .filter_map(|n| {
            let parts: Vec<&str> = n.split('/').collect();
            (parts.len() == 3 && parts[0] == "Payload" && parts[1].to_ascii_lowercase().ends_with(".app") && parts[2] == "Info.plist").then(|| format!("Payload/{}/", parts[1]))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

pub fn entry_names<R: Read + std::io::Seek>(zip: &zip::ZipArchive<R>) -> Result<Vec<String>, String> {
    zip.file_names().map(|n| n.map(|n| n.into_owned()).map_err(|e| format!("bad entry name in the IPA: {e}"))).collect()
}

pub fn read_entry<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>, String> {
    let mut f = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let mut out = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut out).map_err(|e| format!("{name}: {e}"))?;
    Ok(out)
}

pub fn inspect(path: &Path) -> IpaInfo {
    let file = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (size, mtime) = signature(path);
    let mut info = IpaInfo {
        file,
        size,
        mtime,
        name: stem,
        bundle_id: String::new(),
        version: String::new(),
        bundle_version: String::new(),
        exe_hash: String::new(),
        arch: Arch::Other(String::new()),
        encrypted: false,
        error: None,
    };
    if let Err(e) = fill(path, &mut info) {
        info.error = Some(e);
    }
    info
}

fn fill(path: &Path, info: &mut IpaInfo) -> Result<(), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("cannot open the IPA: {e}"))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| format!("not a valid IPA archive: {e}"))?;
    let names = entry_names(&zip)?;
    let prefix = app_prefix(names.iter().map(String::as_str)).ok_or("no Payload/*.app/Info.plist in the IPA")?;
    let plist_bytes = read_entry(&mut zip, &format!("{prefix}Info.plist"))?;
    let dict = plist::Value::from_reader(std::io::Cursor::new(plist_bytes))
        .map_err(|e| format!("Info.plist: {e}"))?
        .into_dictionary()
        .ok_or("Info.plist is not a dictionary")?;
    let store_name = read_entry(&mut zip, "iTunesMetadata.plist")
        .ok()
        .and_then(|b| plist::Value::from_reader(std::io::Cursor::new(b)).ok())
        .and_then(|v| v.into_dictionary())
        .and_then(|d| text(&d, "itemName"));
    if let Some(n) = store_name.or_else(|| text(&dict, "CFBundleDisplayName")).or_else(|| text(&dict, "CFBundleName")) {
        info.name = n;
    }
    info.bundle_id = text(&dict, "CFBundleIdentifier").unwrap_or_default();
    info.bundle_version = text(&dict, "CFBundleVersion").unwrap_or_default();
    info.version = text(&dict, "CFBundleShortVersionString").unwrap_or_else(|| info.bundle_version.clone());
    let exe_name = text(&dict, "CFBundleExecutable").ok_or("Info.plist has no CFBundleExecutable")?;
    let exe = read_entry(&mut zip, &format!("{prefix}{exe_name}"))?;
    info.exe_hash = format!("{:016x}", fnv1a(&exe));
    info.arch = detect_arch(&exe);
    if info.arch == Arch::Arm32 {
        match appemulon_macho::MachOImage::parse(&exe) {
            Ok(img) => info.encrypted = img.ensure_decrypted().is_err(),
            Err(e) => return Err(format!("the executable cannot be read: {e}")),
        }
    }
    Ok(())
}

pub fn dedup(infos: &[IpaInfo], preferred: impl Fn(&IpaInfo) -> bool) -> Vec<Group> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut index: HashMap<(String, String, String, String), usize> = HashMap::new();
    for (i, info) in infos.iter().enumerate() {
        if info.error.is_some() || info.exe_hash.is_empty() {
            groups.push(vec![i]);
            continue;
        }
        let key = (info.bundle_id.clone(), info.version.clone(), info.bundle_version.clone(), info.exe_hash.clone());
        match index.get(&key) {
            Some(g) => groups[*g].push(i),
            None => {
                index.insert(key, groups.len());
                groups.push(vec![i]);
            }
        }
    }
    groups
        .into_iter()
        .map(|members| {
            let shortest = members.iter().copied().min_by_key(|i| (infos[*i].file.len(), infos[*i].file.clone())).unwrap_or(members[0]);
            let keep = members.iter().copied().find(|i| preferred(&infos[*i])).unwrap_or(shortest);
            Group { keep, duplicates: members.into_iter().filter(|i| *i != keep).collect() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(file: &str, id: &str, version: &str, hash: &str) -> IpaInfo {
        IpaInfo {
            file: file.into(),
            size: 1,
            mtime: 1,
            name: file.into(),
            bundle_id: id.into(),
            version: version.into(),
            bundle_version: version.into(),
            exe_hash: hash.into(),
            arch: Arch::Arm32,
            encrypted: false,
            error: None,
        }
    }

    #[test]
    fn groups_identical_ipas_and_keeps_the_preferred_one() {
        let list = vec![
            info("a (1).ipa", "com.a", "1.0", "aa"),
            info("a.ipa", "com.a", "1.0", "aa"),
            info("a-cracked.ipa", "com.a", "1.0", "bb"),
            info("a2.ipa", "com.a", "2.0", "aa"),
            IpaInfo { error: Some("bad zip".into()), ..info("x.ipa", "", "", "") },
            IpaInfo { error: Some("bad zip".into()), ..info("y.ipa", "", "", "") },
        ];
        let groups = dedup(&list, |i| i.file == "a (1).ipa");
        assert_eq!(groups.len(), 5);
        assert_eq!(groups[0], Group { keep: 0, duplicates: vec![1] });
        assert!(groups[1..].iter().all(|g| g.duplicates.is_empty()));
        let groups = dedup(&list, |_| false);
        assert_eq!(groups[0], Group { keep: 1, duplicates: vec![0] });
    }

    #[test]
    fn detects_architectures() {
        let mut thin32 = vec![0xce, 0xfa, 0xed, 0xfe];
        thin32.extend_from_slice(&12u32.to_le_bytes());
        assert_eq!(detect_arch(&thin32), Arch::Arm32);
        let mut thin64 = vec![0xcf, 0xfa, 0xed, 0xfe];
        thin64.extend_from_slice(&CPU_ARM64.to_le_bytes());
        assert_eq!(detect_arch(&thin64), Arch::Arm64Only);
        let mut fat = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2];
        for cpu in [CPU_ARM64, CPU_ARM] {
            fat.extend_from_slice(&cpu.to_be_bytes());
            fat.extend_from_slice(&[0u8; 16]);
        }
        assert_eq!(detect_arch(&fat), Arch::Arm32);
        fat.truncate(28);
        fat[7] = 1;
        assert_eq!(detect_arch(&fat), Arch::Arm64Only);
        assert!(matches!(detect_arch(b"PK\x03\x04"), Arch::Other(_)));
    }

    #[test]
    fn finds_the_app_folder_and_matches_versions() {
        let names = ["Payload/", "Payload/Game.app/Game", "Payload/Game.app/Info.plist", "Payload/Game.app/Sub/Info.plist", "iTunesMetadata.plist"];
        assert_eq!(app_prefix(names.iter().copied()), Some("Payload/Game.app/".to_string()));
        assert_eq!(app_prefix(["Payload/x/Info.plist"].iter().copied()), None);
        let i = IpaInfo { bundle_version: "1337".into(), ..info("a.ipa", "com.a", "1.2", "aa") };
        assert!(i.matches_version("1.2") && i.matches_version("1337") && i.matches_version(""));
        assert!(!i.matches_version("1.3"));
    }
}

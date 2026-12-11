use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::OnceLock;

const SELECTORS: &[u8] = include_bytes!("ios_selectors.gz");
const ALWAYS_LINKED: &[&str] = &["Foundation", "CoreFoundation"];

fn catalog() -> &'static HashMap<String, HashSet<String>> {
    static CATALOG: OnceLock<HashMap<String, HashSet<String>>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(SELECTORS).read_to_string(&mut text).expect("embedded iOS selector list");
        let mut out: HashMap<String, HashSet<String>> = HashMap::new();
        let mut current = String::new();
        for line in text.lines() {
            if let Some(fw) = line.strip_prefix('@') {
                current = fw.to_string();
            } else {
                out.entry(current.clone()).or_default().insert(line.to_string());
            }
        }
        out
    })
}

pub fn framework_name(install_name: &str) -> Option<&str> {
    let (dir, _) = install_name.rsplit_once(".framework/")?;
    Some(dir.rsplit('/').next().unwrap_or(dir))
}

pub struct Sdk {
    frameworks: Vec<&'static HashSet<String>>,
}

impl Sdk {
    pub fn linked<'a>(install_names: impl IntoIterator<Item = &'a str>) -> Self {
        let cat = catalog();
        let mut names: Vec<&str> = install_names.into_iter().filter_map(framework_name).chain(ALWAYS_LINKED.iter().copied()).collect();
        names.sort_unstable();
        names.dedup();
        Sdk { frameworks: names.into_iter().filter_map(|n| cat.get(n)).collect() }
    }

    pub fn declares(&self, sel: &str) -> bool {
        self.frameworks.iter().any(|f| f.contains(sel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_selectors_of_linked_frameworks() {
        assert_eq!(framework_name("/System/Library/Frameworks/UIKit.framework/UIKit"), Some("UIKit"));
        assert_eq!(framework_name("/usr/lib/libz.dylib"), None);
        let ui = Sdk::linked(["/System/Library/Frameworks/UIKit.framework/UIKit"]);
        assert!(ui.declares("addSubview:") && ui.declares("stringByAppendingString:"));
        assert!(!ui.declares("setCullMode:") && !ui.declares("proxyForJson") && !ui.declares("newCommandQueue"));
        let scene = Sdk::linked(["/System/Library/Frameworks/SceneKit.framework/SceneKit"]);
        assert!(scene.declares("setCullMode:"));
    }
}

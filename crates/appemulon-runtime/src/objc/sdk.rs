use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::OnceLock;

const CATALOG: &[u8] = include_bytes!("ios_selectors.gz");
const ALWAYS_LINKED: &[&str] = &["Foundation", "CoreFoundation"];

#[derive(Default)]
pub struct SdkClass {
    pub superclass: Option<&'static str>,
    instance: HashSet<&'static str>,
    class: HashSet<&'static str>,
}

impl SdkClass {
    pub fn declares(&self, sel: &str, meta: bool) -> bool {
        if meta { self.class.contains(sel) } else { self.instance.contains(sel) }
    }
}

#[derive(Default)]
pub struct Catalog {
    classes: HashMap<&'static str, SdkClass>,
    frameworks: HashMap<&'static str, HashSet<&'static str>>,
}

impl Catalog {
    pub fn parse(text: &'static str) -> Catalog {
        let mut out = Catalog::default();
        let mut current: Option<&'static str> = None;
        let mut framework = "";
        for line in text.lines() {
            if let Some(fw) = line.strip_prefix(':') {
                framework = fw;
                continue;
            }
            let side = line.as_bytes().first().copied();
            if let (Some(b'-' | b'+'), Some(name)) = (side, current) {
                let sel = &line[1..];
                out.frameworks.entry(framework).or_default().insert(sel);
                let c = out.classes.get_mut(name).expect("current class");
                if side == Some(b'+') { c.class.insert(sel) } else { c.instance.insert(sel) };
                continue;
            }
            let mut parts = line.split(' ');
            let (Some(name), Some(superclass), Some(fw)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            framework = fw;
            current = Some(name);
            let superclass = (superclass != ".").then_some(superclass);
            out.classes.insert(name, SdkClass { superclass, ..SdkClass::default() });
        }
        out
    }

    pub fn class(&self, name: &str) -> Option<&SdkClass> {
        self.classes.get(name)
    }

    pub fn declaring_class(&self, class: &str, sel: &str, meta: bool) -> Option<&'static str> {
        let mut name: &'static str = self.classes.get_key_value(class)?.0;
        for _ in 0..64 {
            let c = self.classes.get(name)?;
            if c.declares(sel, meta) {
                return Some(name);
            }
            name = c.superclass?;
        }
        None
    }
}

pub fn catalog() -> &'static Catalog {
    static CAT: OnceLock<Catalog> = OnceLock::new();
    CAT.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(CATALOG).read_to_string(&mut text).expect("embedded iOS class catalog");
        Catalog::parse(Box::leak(text.into_boxed_str()))
    })
}

pub fn framework_name(install_name: &str) -> Option<&str> {
    let (dir, _) = install_name.rsplit_once(".framework/")?;
    Some(dir.rsplit('/').next().unwrap_or(dir))
}

pub struct Sdk {
    frameworks: Vec<&'static HashSet<&'static str>>,
}

impl Sdk {
    pub fn linked<'a>(install_names: impl IntoIterator<Item = &'a str>) -> Self {
        let cat = catalog();
        let mut names: Vec<&str> = install_names.into_iter().filter_map(framework_name).chain(ALWAYS_LINKED.iter().copied()).collect();
        names.sort_unstable();
        names.dedup();
        Sdk { frameworks: names.into_iter().filter_map(|n| cat.frameworks.get(n)).collect() }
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

    #[test]
    fn reads_classes_with_their_ancestors_and_sides() {
        let cat = Catalog::parse("UIResponder . UIKit\n-becomeFirstResponder\nUIView UIResponder UIKit\n-addSubview:\n+layerClass\n:QuartzCore\n-snapshotLayer\nNSString . Foundation\n-length\n:UIKit\n-drawAtPoint:withFont:\n");
        assert_eq!(cat.declaring_class("UIView", "addSubview:", false), Some("UIView"));
        assert_eq!(cat.declaring_class("UIView", "becomeFirstResponder", false), Some("UIResponder"));
        assert_eq!(cat.declaring_class("UIView", "layerClass", true), Some("UIView"));
        assert_eq!(cat.declaring_class("UIView", "layerClass", false), None);
        assert_eq!(cat.declaring_class("UIView", "addSubview:", true), None);
        assert_eq!(cat.declaring_class("UIButton", "addSubview:", false), None);
        assert_eq!(cat.declaring_class("NSString", "drawAtPoint:withFont:", false), Some("NSString"));
        assert_eq!(cat.class("UIView").map(|c| c.superclass), Some(Some("UIResponder")));
        assert!(cat.frameworks["UIKit"].contains("drawAtPoint:withFont:") && !cat.frameworks["Foundation"].contains("drawAtPoint:withFont:"));
        assert!(cat.frameworks["QuartzCore"].contains("snapshotLayer") && cat.frameworks["UIKit"].contains("becomeFirstResponder"));
        let real = catalog();
        assert_eq!(real.declaring_class("UIButton", "addSubview:", false), Some("UIView"));
        assert!(real.declaring_class("UIAlertView", "show", false).is_some());
    }
}

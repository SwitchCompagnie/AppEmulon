use super::functions::{parse_attributes, property_entries, property_list};
use super::load::{pointers, text_section};
use super::sdk::{catalog, Catalog, Sdk};
use super::{Class, Sel};
use crate::foundation::coredata::model_accessor_names;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::{BTreeSet, HashSet};

fn is_callback(sel: &str) -> bool {
    let mut words = Vec::new();
    let mut cur = String::new();
    for c in sel.chars() {
        if c == ':' || c.is_ascii_uppercase() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            if c == ':' {
                continue;
            }
        }
        cur.push(c.to_ascii_lowercase());
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words.iter().any(|w| matches!(w.as_str(), "did" | "will" | "should"))
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn accessor_names(name: &str, attributes: &[u8]) -> Vec<String> {
    if name.is_empty() {
        return Vec::new();
    }
    let attrs = parse_attributes(attributes);
    let value = |key: u8| attrs.iter().find(|(n, _)| n.as_slice() == [key]).map(|(_, v)| String::from_utf8_lossy(v).into_owned());
    let key = capitalized(name);
    let mut out = vec![value(b'G').filter(|g| !g.is_empty()).unwrap_or_else(|| name.to_string())];
    if value(b'R').is_none() {
        out.push(value(b'S').filter(|s| !s.is_empty()).unwrap_or_else(|| format!("set{key}:")));
    }
    if value(b'D').is_some() {
        out.extend([
            format!("primitive{key}"),
            format!("setPrimitive{key}:"),
            format!("add{key}Object:"),
            format!("remove{key}Object:"),
            format!("add{key}:"),
            format!("remove{key}:"),
            format!("countOf{key}"),
            format!("enumeratorOf{key}"),
            format!("memberOf{key}:"),
            format!("intersect{key}:"),
            format!("objectIn{key}AtIndex:"),
            format!("{name}AtIndexes:"),
            format!("get{key}:range:"),
            format!("insertObject:in{key}AtIndex:"),
            format!("insert{key}:atIndexes:"),
            format!("removeObjectFrom{key}AtIndex:"),
            format!("remove{key}AtIndexes:"),
            format!("replaceObjectIn{key}AtIndex:withObject:"),
            format!("replace{key}AtIndexes:with{key}:"),
        ]);
    }
    out
}

fn declared_properties(m: &Machine) -> Vec<GuestPtr> {
    let mut out: Vec<GuestPtr> = m.objc.classes.iter().filter(|(_, c)| !c.host).flat_map(|(cls, _)| property_list(m, *cls)).collect();
    for p in m.objc.protocols.values().copied() {
        if m.mem().is_valid(p, 36) && m.mem().read_u32(p + 32) >= 32 {
            out.extend(property_entries(m, m.mem().read_u32(p + 28)));
        }
    }
    for (_, cat) in m.dyld.image_sections().iter().flat_map(|secs| pointers(m, secs, "__objc_catlist")) {
        if m.mem().is_valid(cat, 24) {
            out.extend(property_entries(m, m.mem().read_u32(cat + 20)));
        }
    }
    out
}

fn declared_accessors(m: &Machine) -> HashSet<String> {
    let mut out = HashSet::new();
    for e in declared_properties(m) {
        let (name, attrs) = (m.mem().read_u32(e), m.mem().read_u32(e + 4));
        if name == 0 || attrs == 0 || !m.mem().is_valid(name, 1) || !m.mem().is_valid(attrs, 1) {
            continue;
        }
        out.extend(accessor_names(&m.mem().cstr(name), m.mem().cstr_bytes(attrs)));
    }
    out
}

fn method_list_selectors(m: &Machine, list: GuestPtr) -> Vec<Sel> {
    if list == 0 || !m.mem().is_valid(list, 8) {
        return Vec::new();
    }
    let entsize = (m.mem().read_u32(list) & !3).max(12);
    let count = m.mem().read_u32(list + 4);
    let mut out = Vec::new();
    for i in 0..count {
        let e = list + 8 + i * entsize;
        if !m.mem().is_valid(e, 4) {
            break;
        }
        out.push(m.mem().read_u32(e));
    }
    out
}

fn protocol_selectors(m: &Machine) -> HashSet<Sel> {
    let mut out = HashSet::new();
    for p in m.objc.protocols.values().copied() {
        if m.mem().is_valid(p, 28) {
            for off in [12u32, 16, 20, 24] {
                out.extend(method_list_selectors(m, m.mem().read_u32(p + off)));
            }
        }
    }
    out
}

fn game_selectors(m: &Machine) -> HashSet<Sel> {
    let mut out: HashSet<Sel> = m.objc.classes.values().filter(|c| !c.host).flat_map(|c| c.methods.keys().copied()).collect();
    for (_, cat) in m.dyld.image_sections().iter().flat_map(|secs| pointers(m, secs, "__objc_catlist")) {
        if m.mem().is_valid(cat, 16) {
            out.extend(method_list_selectors(m, m.mem().read_u32(cat + 8)));
            out.extend(method_list_selectors(m, m.mem().read_u32(cat + 12)));
        }
    }
    out
}

fn builds_models_in_code(m: &Machine, classrefs: &[Class]) -> bool {
    ["NSAttributeDescription", "NSRelationshipDescription"].iter().any(|n| m.objc.class_named(n).is_some_and(|c| classrefs.contains(&c)))
}

fn is_property_name(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn game_accessors(m: &Machine, classrefs: &[Class], strings: &[&str]) -> HashSet<String> {
    let mut out = declared_accessors(m);
    out.extend(crate::foundation::momodel::bundle_model_accessors(&m.bundle.root));
    if builds_models_in_code(m, classrefs) {
        out.extend(strings.iter().filter(|s| is_property_name(s)).flat_map(|s| model_accessor_names(s, true)));
    }
    out
}

fn host_class(m: &Machine, mut cls: Class) -> Option<Class> {
    for _ in 0..64 {
        let info = m.objc.classes.get(&cls)?;
        if info.is_meta {
            return None;
        }
        if info.host {
            return (!m.objc.unimplemented.contains(&cls)).then_some(cls);
        }
        cls = info.superclass;
    }
    None
}

fn cstrings(m: &Machine) -> Vec<&str> {
    let mut out = Vec::new();
    for secs in m.dyld.image_sections() {
        let Some((addr, size)) = text_section(&secs, "__cstring") else { continue };
        if size == 0 || !m.mem().is_valid(addr, size) {
            continue;
        }
        out.extend(m.mem().bytes(addr, size).split(|b| *b == 0).filter(|c| !c.is_empty()).filter_map(|c| std::str::from_utf8(c).ok()));
    }
    out
}

fn classrefs(m: &Machine) -> Vec<Class> {
    m.dyld.image_sections().iter().flat_map(|secs| pointers(m, secs, "__objc_classrefs")).map(|(_, c)| c).filter(|c| *c != 0).collect()
}

fn subclassed_classes(m: &Machine) -> HashSet<Class> {
    let mut out = HashSet::new();
    for c in m.objc.classes.values().filter(|c| !c.host && !c.is_meta) {
        let mut cls = host_class(m, c.superclass).unwrap_or(0);
        while cls != 0 && out.insert(cls) {
            cls = m.objc.superclass_of(cls);
        }
    }
    out
}

fn referenced_classes(m: &Machine, cat: &Catalog, classrefs: &[Class], strings: &[&str]) -> BTreeSet<Class> {
    let mut found = classrefs.to_vec();
    found.extend(m.objc.classes.values().filter(|c| !c.host && !c.is_meta).map(|c| c.superclass));
    found.extend(strings.iter().filter(|s| cat.class(s).is_some()).filter_map(|s| m.objc.class_named(s)));
    found.into_iter().filter_map(|c| host_class(m, c)).collect()
}

fn answered_elsewhere(m: &Machine, cat: &Catalog) -> HashSet<Sel> {
    let mut out = HashSet::new();
    for c in m.objc.classes.values().filter(|c| c.host) {
        let sdk = cat.class(&c.name);
        let legit = |sel: &Sel| sdk.is_none_or(|k| m.objc.sel_name(*sel).is_some_and(|n| k.declares(n, c.is_meta)));
        out.extend(c.methods.keys().filter(|s| legit(s)));
    }
    out
}

fn class_gaps(m: &Machine, cat: &Catalog, classes: &BTreeSet<Class>, subclassed: &HashSet<Class>, sent: &[(Sel, &str)]) -> BTreeSet<(String, Sel)> {
    let elsewhere = answered_elsewhere(m, cat);
    let mut receivers: Vec<Class> = classes.iter().chain(m.objc.class_named("NSObject").as_ref()).flat_map(|&c| [c, m.objc.metaclass_of(c)]).collect();
    receivers.retain(|c| *c != 0);
    let mut out = BTreeSet::new();
    for &(sel, sname) in sent {
        if elsewhere.contains(&sel) || receivers.iter().any(|&r| m.objc.find_method(r, sel).is_some()) {
            continue;
        }
        for &cls in classes {
            let name = m.objc.class_name(cls);
            for meta in [false, true] {
                let Some(declaring) = cat.declaring_class(name, sname, meta) else { continue };
                let (shown, owner) = match m.objc.class_named(declaring) {
                    Some(d) if m.objc.is_subclass(cls, d) => (declaring, d),
                    _ => (name, cls),
                };
                if is_callback(sname) && !subclassed.contains(&owner) {
                    continue;
                }
                out.insert((format!("{}[{shown} {sname}]", if meta { '+' } else { '-' }), sel));
            }
        }
    }
    out
}

pub fn unimplemented_selectors(m: &Machine) -> Vec<String> {
    let refs = classrefs(m);
    let strings = cstrings(m);
    let owned = game_selectors(m);
    let accessors = game_accessors(m, &refs, &strings);
    let mut sent: Vec<(Sel, &str)> = m
        .dyld
        .image_sections()
        .iter()
        .flat_map(|secs| pointers(m, secs, "__objc_selrefs"))
        .filter(|(_, sel)| *sel != 0 && !owned.contains(sel))
        .filter_map(|(_, sel)| Some((sel, m.objc.sel_name(sel)?)))
        .filter(|(_, name)| !name.starts_with('_') && !accessors.contains(*name))
        .collect();
    sent.sort_unstable();
    sent.dedup();
    let cat = catalog();
    let gaps = class_gaps(m, cat, &referenced_classes(m, cat, &refs, &strings), &subclassed_classes(m), &sent);
    let attributed: HashSet<Sel> = gaps.iter().map(|(_, sel)| *sel).collect();
    let mut implemented: HashSet<Sel> = m.objc.classes.values().flat_map(|c| c.methods.keys().copied()).collect();
    implemented.extend(protocol_selectors(m));
    let sdk = Sdk::linked(m.dyld.image.dylibs.iter().chain(m.dyld.libraries.iter().flat_map(|l| l.image.dylibs.iter())).map(|d| d.name.as_str()));
    let mut out: Vec<String> = gaps.into_iter().map(|(entry, _)| entry).collect();
    out.extend(
        sent.iter()
            .filter(|(sel, name)| !attributed.contains(sel) && !implemented.contains(sel) && !is_callback(name) && sdk.declares(name))
            .map(|(_, name)| name.to_string()),
    );
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::{accessor_names, class_gaps, declared_accessors, host_class, is_callback, is_property_name, subclassed_classes};
    use crate::objc::load::{canonical_protocol, read_class_pair};
    use crate::objc::sdk::Catalog;
    use crate::objc::{register_sel, unimplemented_class};
    use crate::testbench::Bench;
    use appemulon_cpu::GuestPtr;
    use std::collections::{BTreeSet, HashSet};

    fn property_list(b: &mut Bench, props: &[(&str, &str)]) -> GuestPtr {
        let list = b.alloc(8 + 8 * props.len() as u32);
        b.mem_mut().write_u32(list, 8);
        b.mem_mut().write_u32(list + 4, props.len() as u32);
        for (i, (name, attrs)) in props.iter().enumerate() {
            let (n, a) = (b.cstr(name), b.cstr(attrs));
            let e = list + 8 + i as u32 * 8;
            b.mem_mut().write_u32(e, n);
            b.mem_mut().write_u32(e + 4, a);
        }
        list
    }

    fn guest_class(b: &mut Bench, name: &str, props: &[(&str, &str)]) -> u32 {
        let root = b.objc.class_named("NSObject").expect("NSObject");
        let (cls, meta, ro, meta_ro) = (b.alloc(20), b.alloc(20), b.alloc(40), b.alloc(40));
        let n = b.cstr(name);
        let list = property_list(b, props);
        for (c, r) in [(cls, ro), (meta, meta_ro)] {
            b.mem_mut().write_u32(c + 16, r);
            b.mem_mut().write_u32(r + 8, 4);
            b.mem_mut().write_u32(r + 16, n);
        }
        b.mem_mut().write_u32(cls, meta);
        b.mem_mut().write_u32(cls + 4, root);
        b.mem_mut().write_u32(ro + 36, list);
        read_class_pair(&mut b.m, cls)
    }

    #[test]
    fn derives_property_accessors_from_attributes() {
        assert_eq!(accessor_names("timestamp", b"Tq,N,V_timestamp"), ["timestamp", "setTimestamp:"]);
        assert_eq!(accessor_names("hidden", b"Tc,R,N,GisHidden"), ["isHidden"]);
        assert_eq!(accessor_names("key", b"T@\"NSString\",C,N,SassignKey:,V_key"), ["key", "assignKey:"]);
        assert!(accessor_names("", b"Ti").is_empty());
        let dynamic = accessor_names("items", b"T@\"NSSet\",&,D,N");
        for sel in ["items", "setItems:", "primitiveItems", "setPrimitiveItems:", "addItemsObject:", "removeItemsObject:", "addItems:", "removeItems:", "countOfItems", "objectInItemsAtIndex:", "itemsAtIndexes:", "insertObject:inItemsAtIndex:", "replaceItemsAtIndexes:withItems:", "enumeratorOfItems", "memberOfItems:"] {
            assert!(dynamic.iter().any(|s| s == sel), "{sel}");
        }
        assert!(!accessor_names("items", b"T@\"NSSet\",&,N").iter().any(|s| s == "addItemsObject:"));
    }

    #[test]
    fn game_properties_own_their_accessors() {
        let mut b = Bench::new();
        let cls = guest_class(&mut b, "GameMessage", &[("hasKey", "Tc,R,N"), ("number", "Ti,N,V_number"), ("entries", "T@\"NSSet\",&,D,N")]);
        assert_ne!(cls, 0);
        let proto = b.alloc(40);
        let (pname, plist) = (b.cstr("GameClientInfo"), property_list(&mut b, &[("clientInfo", "T@\"NSString\",C,N")]));
        b.mem_mut().write_u32(proto + 4, pname);
        b.mem_mut().write_u32(proto + 28, plist);
        b.mem_mut().write_u32(proto + 32, 40);
        canonical_protocol(&mut b.m, proto);
        let owned = declared_accessors(&b.m);
        for sel in ["hasKey", "number", "setNumber:", "entries", "addEntriesObject:", "setPrimitiveEntries:", "clientInfo", "setClientInfo:"] {
            assert!(owned.contains(sel), "{sel}");
        }
        assert!(!owned.contains("setHasKey:") && !owned.contains("addNumberObject:"));
    }

    #[test]
    fn spots_delegate_callbacks() {
        assert!(is_callback("didDownloadBlob:"));
        assert!(is_callback("adView:willChangeAdSizeTo:"));
        assert!(is_callback("applifierImpactDidOpen:"));
        assert!(is_callback("gestureRecognizerShouldBegin:"));
        assert!(!is_callback("addConstraint:"));
        assert!(!is_callback("alertControllerWithTitle:message:preferredStyle:"));
        assert!(!is_callback("dividerImage"));
    }

    #[test]
    fn takes_only_identifiers_as_property_names() {
        assert!(is_property_name("eventName") && is_property_name("client_version2"));
        assert!(!is_property_name("EventName") && !is_property_name("event name") && !is_property_name("%@") && !is_property_name(""));
    }


    #[test]
    fn reports_methods_of_used_ios_classes_that_appemulon_lacks() {
        let mut b = Bench::new();
        let cat_text = "UIView UIResponder UIKit\n-setFrame:\n-zzLayoutTest\n+zzLayerTest\nUIControl UIView UIKit\nUIButton UIControl UIKit\nUIAlertView UIView UIKit\n-show\nNSProxy . Foundation\n+performSelector:\nGKPeerPickerController GKZzBase GameKit\n-show\n-performSelector:\n-useCredential:forAuthenticationChallenge:\nGKZzBase . GameKit\n-zzBaseTest\n";
        let cat = Catalog::parse(cat_text);
        let names = ["setFrame:", "zzLayoutTest", "zzLayerTest", "show", "zzBaseTest", "zzNobodyTest", "performSelector:", "useCredential:forAuthenticationChallenge:"];
        let sent: Vec<(u32, &str)> = names.iter().map(|n| (register_sel(&mut b.m, n), *n)).collect();
        let classes: BTreeSet<u32> = ["UIButton", "GKPeerPickerController", "NSProxy"].iter().map(|n| b.objc.class_named(n).expect(n)).collect();
        let gaps: Vec<String> = class_gaps(&b.m, &cat, &classes, &HashSet::new(), &sent).into_iter().map(|(e, _)| e).collect();
        assert_eq!(gaps, ["+[UIView zzLayerTest]", "-[GKPeerPickerController zzBaseTest]", "-[UIView zzLayoutTest]"]);
        let undeclared = Catalog::parse(&*Box::leak(cat_text.replace("UIAlertView UIView UIKit\n-show\n", "UIAlertView UIView UIKit\n").into_boxed_str()));
        let gaps: Vec<String> = class_gaps(&b.m, &undeclared, &classes, &HashSet::new(), &sent).into_iter().map(|(e, _)| e).collect();
        assert_eq!(gaps, ["+[UIView zzLayerTest]", "-[GKPeerPickerController show]", "-[GKPeerPickerController zzBaseTest]", "-[UIView zzLayoutTest]"]);
        let with_alert: BTreeSet<u32> = classes.iter().copied().chain(b.objc.class_named("UIAlertView")).collect();
        let gaps: Vec<String> = class_gaps(&b.m, &undeclared, &with_alert, &HashSet::new(), &sent).into_iter().map(|(e, _)| e).collect();
        assert_eq!(gaps, ["+[UIView zzLayerTest]", "-[GKPeerPickerController zzBaseTest]", "-[UIView zzLayoutTest]"]);

        let hook: Vec<(u32, &str)> = vec![(register_sel(&mut b.m, "zzDidLayoutTest"), "zzDidLayoutTest")];
        let hooks = Catalog::parse("UIView UIResponder UIKit\n-zzDidLayoutTest\nUIControl UIView UIKit\nUIButton UIControl UIKit\n");
        let view = b.objc.class_named("UIView").expect("UIView");
        assert!(class_gaps(&b.m, &hooks, &classes, &HashSet::new(), &hook).is_empty());
        let gaps: Vec<String> = class_gaps(&b.m, &hooks, &classes, &HashSet::from([view]), &hook).into_iter().map(|(e, _)| e).collect();
        assert_eq!(gaps, ["-[UIView zzDidLayoutTest]"]);
    }

    #[test]
    fn maps_game_classes_to_their_appemulon_ancestor() {
        let mut b = Bench::new();
        let game = guest_class(&mut b, "GameView", &[]);
        let view = b.objc.class_named("UIView").expect("UIView");
        assert_eq!(host_class(&b.m, game), b.objc.class_named("NSObject"));
        assert_eq!(subclassed_classes(&b.m), b.objc.class_named("NSObject").into_iter().collect());
        assert_eq!(host_class(&b.m, view), Some(view));
        assert_eq!(host_class(&b.m, b.objc.metaclass_of(view)), None);
        let missing = unimplemented_class(&mut b.m, "GKZzMissingClass");
        assert_eq!(host_class(&b.m, missing), None);
    }
}

use super::sdk::Sdk;
use super::functions::{parse_attributes, property_entries, property_list};
use super::{register_sel, register_sel_at, Class, ClassInfo, Ivar, Method, Sel};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_macho::Section;
use std::collections::{HashMap, HashSet};

fn section(sections: &[Section], name: &str) -> Option<(GuestPtr, u32)> {
    sections
        .iter()
        .find(|s| s.name == name && (s.segname == "__DATA" || s.segname == "__OBJC" || s.segname == "__DATA_CONST"))
        .map(|s| (s.addr as u32, s.size as u32))
}

fn pointers(m: &Machine, sections: &[Section], name: &str) -> Vec<(GuestPtr, GuestPtr)> {
    let Some((addr, size)) = section(sections, name) else {
        return Vec::new();
    };
    (0..size / 4)
        .map(|i| {
            let slot = addr + i * 4;
            (slot, m.mem().read_u32(slot))
        })
        .collect()
}

fn read_sel_ref(m: &mut Machine, ptr: GuestPtr) -> Sel {
    let name = m.mem().cstr(ptr);
    register_sel_at(m, &name, ptr)
}

fn read_method_list(m: &mut Machine, list: GuestPtr) -> Vec<(Sel, Method)> {
    if list == 0 {
        return Vec::new();
    }
    let entsize = m.mem().read_u32(list) & !3;
    let count = m.mem().read_u32(list + 4);
    let mut out = Vec::new();
    for i in 0..count {
        let e = list + 8 + i * entsize.max(12);
        let name_ptr = m.mem().read_u32(e);
        let imp = m.mem().read_u32(e + 8);
        let s = read_sel_ref(m, name_ptr);
        m.mem_mut().write_u32(e, s);
        out.push((s, Method { imp, handle: e }));
    }
    out
}

fn read_protocol_list(m: &mut Machine, list: GuestPtr) -> Vec<GuestPtr> {
    if list == 0 {
        return Vec::new();
    }
    let count = m.mem().read_u32(list);
    let mut out = Vec::new();
    for i in 0..count {
        let slot = list + 4 + i * 4;
        let p = m.mem().read_u32(slot);
        let canon = canonical_protocol(m, p);
        m.mem_mut().write_u32(slot, canon);
        out.push(canon);
    }
    out
}

pub fn canonical_protocol(m: &mut Machine, p: GuestPtr) -> GuestPtr {
    if p == 0 {
        return 0;
    }
    let name = m.mem().cstr(m.mem().read_u32(p + 4));
    if let Some(c) = m.objc.protocols.get(&name) {
        return *c;
    }
    m.objc.protocols.insert(name, p);
    if let Some(proto_class) = m.objc.class_named("Protocol") {
        m.mem_mut().write_u32(p, proto_class);
    }
    let sub = m.mem().read_u32(p + 8);
    read_protocol_list(m, sub);
    for off in [12u32, 16, 20, 24] {
        let ml = m.mem().read_u32(p + off);
        if ml != 0 {
            read_method_list(m, ml);
        }
    }
    p
}

fn realize_class(
    m: &mut Machine,
    cls: Class,
    guest: &HashSet<Class>,
    in_progress: &mut HashSet<Class>,
) {
    if m.objc.classes.contains_key(&cls) || !in_progress.insert(cls) {
        return;
    }
    let superclass = m.mem().read_u32(cls + 4);
    if superclass != 0 && guest.contains(&superclass) {
        realize_class(m, superclass, guest, in_progress);
    }
    if superclass != 0 && !m.objc.classes.contains_key(&superclass) {
        m.crash(&format!(
            "class at {cls:#x} has unknown superclass {superclass:#x}"
        ));
    }
    let meta = m.mem().read_u32(cls);
    let ro = m.mem().read_u32(cls + 16) & !3;
    let meta_ro = m.mem().read_u32(meta + 16) & !3;
    let name = m.mem().cstr(m.mem().read_u32(ro + 16));
    if name.is_empty() || name.chars().any(|c| c.is_control() || c == char::REPLACEMENT_CHARACTER) {
        m.crash(&format!("the app file is damaged: the Objective-C class at {cls:#x} has no valid name, so the app's code does not match its own headers (the file was probably modified or badly copied)"));
    }

    let instance_start = m.mem().read_u32(ro + 4);
    let mut instance_size = m.mem().read_u32(ro + 8);
    let super_size = if superclass != 0 {
        m.objc.classes[&superclass].instance_size
    } else {
        0
    };
    let slide = super_size.saturating_sub(instance_start);
    let mut ivars = Vec::new();
    let ivar_list = m.mem().read_u32(ro + 28);
    if ivar_list != 0 {
        let entsize = m.mem().read_u32(ivar_list);
        let count = m.mem().read_u32(ivar_list + 4);
        for i in 0..count {
            let e = ivar_list + 8 + i * entsize.max(20);
            let offset_ptr = m.mem().read_u32(e);
            let iname = m.mem().cstr(m.mem().read_u32(e + 4));
            if offset_ptr != 0 && slide != 0 {
                let off = m.mem().read_u32(offset_ptr);
                m.mem_mut().write_u32(offset_ptr, off + slide);
            }
            ivars.push(Ivar {
                name: iname,
                offset_ptr,
                handle: e,
            });
        }
    }
    if slide != 0 {
        instance_size += slide;
        m.mem_mut().write_u32(ro + 4, instance_start + slide);
        m.mem_mut().write_u32(ro + 8, instance_size);
    }

    let methods: HashMap<Sel, Method> =
        read_method_list(m, m.mem().read_u32(ro + 20)).into_iter().collect();
    let class_methods: HashMap<Sel, Method> =
        read_method_list(m, m.mem().read_u32(meta_ro + 20)).into_iter().collect();
    let protocols = read_protocol_list(m, m.mem().read_u32(ro + 24));

    let (super_meta, root_meta) = if superclass == 0 {
        (cls, meta)
    } else {
        let sm = m.objc.metaclass_of(superclass);
        let rm = m.objc.classes[&sm].metaclass;
        (sm, rm)
    };
    m.mem_mut().write_u32(meta, root_meta);
    m.mem_mut().write_u32(meta + 4, super_meta);
    let cache = m.objc.empty_cache;
    m.mem_mut().write_u32(cls + 8, cache);
    m.mem_mut().write_u32(meta + 8, cache);

    m.objc.classes.insert(
        cls,
        ClassInfo {
            name: name.clone(),
            is_meta: false,
            superclass,
            metaclass: meta,
            instance_size: instance_size.max(4),
            methods,
            ivars,
            protocols,
            ro,
            initialized: false,
            host: false,
        },
    );
    m.objc.classes.insert(
        meta,
        ClassInfo {
            name: name.clone(),
            is_meta: true,
            superclass: super_meta,
            metaclass: root_meta,
            instance_size: super::CLASS_T_SIZE,
            methods: class_methods,
            ivars: Vec::new(),
            protocols: Vec::new(),
            ro: meta_ro,
            initialized: false,
            host: false,
        },
    );
    m.objc.class_of_meta.insert(meta, cls);
    if let Some(prev) = m.objc.class_by_name.insert(name.clone(), cls) {
        if !m.objc.classes.get(&prev).is_some_and(|c| c.host) {
            m.objc.class_by_name.insert(name.clone(), prev);
            let place = |m: &Machine, c: Class| m.dyld.describe_image(c);
            let msg = format!("objc: Class {name} is implemented in both {} ({prev:#x}) and {} ({cls:#x}). One of the two will be used. Which one is undefined.
", place(m, prev), place(m, cls));
            crate::libc::write_stderr(msg.as_bytes());
        }
    }
}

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

pub fn unimplemented_selectors(m: &Machine) -> Vec<String> {
    let mut implemented: HashSet<Sel> = m.objc.classes.values().flat_map(|c| c.methods.keys().copied()).collect();
    for p in m.objc.protocols.values().copied() {
        if !m.mem().is_valid(p, 28) {
            continue;
        }
        for off in [12u32, 16, 20, 24] {
            let list = m.mem().read_u32(p + off);
            if list == 0 || !m.mem().is_valid(list, 8) {
                continue;
            }
            let entsize = (m.mem().read_u32(list) & !3).max(12);
            let count = m.mem().read_u32(list + 4);
            for i in 0..count {
                let e = list + 8 + i * entsize;
                if !m.mem().is_valid(e, 4) {
                    break;
                }
                implemented.insert(m.mem().read_u32(e));
            }
        }
    }
    let declared = declared_accessors(m);
    let sdk = Sdk::linked(m.dyld.image.dylibs.iter().chain(m.dyld.libraries.iter().flat_map(|l| l.image.dylibs.iter())).map(|d| d.name.as_str()));
    let refs: Vec<(GuestPtr, GuestPtr)> = m.dyld.image_sections().iter().flat_map(|secs| pointers(m, secs, "__objc_selrefs")).collect();
    let mut out: Vec<String> = refs
        .into_iter()
        .filter(|(_, sel)| *sel != 0 && !implemented.contains(sel))
        .filter_map(|(_, sel)| m.objc.sel_name(sel).map(str::to_string))
        .filter(|name| !name.starts_with('_') && !is_callback(name) && !declared.contains(name) && sdk.declares(name))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn load_image(m: &mut Machine) {
    for secs in m.dyld.image_sections() {
        load_sections(m, &secs);
    }
}

fn load_sections(m: &mut Machine, secs: &[Section]) {
    for (slot, ptr) in pointers(m, secs, "__objc_selrefs") {
        if ptr != 0 {
            let s = read_sel_ref(m, ptr);
            m.mem_mut().write_u32(slot, s);
        }
    }
    for (slot, ptr) in pointers(m, secs, "__objc_protolist") {
        let c = canonical_protocol(m, ptr);
        m.mem_mut().write_u32(slot, c);
    }
    for (slot, ptr) in pointers(m, secs, "__objc_protorefs") {
        let c = canonical_protocol(m, ptr);
        m.mem_mut().write_u32(slot, c);
    }
    let mut class_list: Vec<Class> = pointers(m, secs, "__objc_classlist")
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    for (_, p) in pointers(m, secs, "__objc_nlclslist") {
        if !class_list.contains(&p) {
            class_list.push(p);
        }
    }
    let guest: HashSet<Class> = class_list.iter().copied().collect();
    let mut in_progress = HashSet::new();
    for cls in &class_list {
        realize_class(m, *cls, &guest, &mut in_progress);
    }
    for (_, cat) in pointers(m, secs, "__objc_catlist") {
        attach_category(m, cat);
    }
    crate::objc::invalidate_caches(m);
}

pub fn read_class_pair(m: &mut Machine, cls: Class) -> Class {
    if m.objc.classes.contains_key(&cls) {
        return cls;
    }
    let superclass = m.mem().read_u32(cls + 4);
    if superclass != 0 && !m.objc.classes.contains_key(&superclass) {
        return 0;
    }
    let ro = m.mem().read_u32(cls + 16) & !3;
    let name = m.mem().cstr(m.mem().read_u32(ro + 16));
    if m.objc.class_by_name.get(&name).is_some_and(|c| !m.objc.classes.get(c).is_some_and(|i| i.host)) {
        return 0;
    }
    let guest = HashSet::from([cls]);
    realize_class(m, cls, &guest, &mut HashSet::new());
    crate::objc::invalidate_caches(m);
    cls
}

fn attach_category(m: &mut Machine, cat: GuestPtr) {
    let cls = m.mem().read_u32(cat + 4);
    if cls == 0 || !m.objc.classes.contains_key(&cls) {
        return;
    }
    let inst = read_method_list(m, m.mem().read_u32(cat + 8));
    let class_m = read_method_list(m, m.mem().read_u32(cat + 12));
    let protos = read_protocol_list(m, m.mem().read_u32(cat + 16));
    let meta = m.objc.metaclass_of(cls);
    let info = m.objc.classes.get_mut(&cls).expect("class");
    info.methods.extend(inst);
    info.protocols.extend(protos);
    m.objc
        .classes
        .get_mut(&meta)
        .expect("meta")
        .methods
        .extend(class_m);
}

pub fn run_load_methods(m: &mut Machine, secs: &[Section]) {
    let load = register_sel(m, "load");
    let mut classes: Vec<Class> = pointers(m, secs, "__objc_nlclslist")
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    while let Some(c) = classes.pop() {
        let mut chain = Vec::new();
        let mut x = c;
        while x != 0 && !seen.contains(&x) {
            chain.push(x);
            x = m.objc.superclass_of(x);
        }
        for x in chain.into_iter().rev() {
            if seen.insert(x) {
                ordered.push(x);
            }
        }
    }
    let nl: HashSet<Class> = pointers(m, secs, "__objc_nlclslist")
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    for cls in ordered {
        if !nl.contains(&cls) {
            continue;
        }
        let meta = m.objc.metaclass_of(cls);
        let Some(meta_info) = m.objc.classes.get(&meta) else {
            m.crash(&format!("non-lazy class {cls:#x} was not realized"));
        };
        if let Some(meth) = meta_info.methods.get(&load).copied() {
            m.call_guest(meth.imp, &[cls, load]);
        }
    }
    for (_, cat) in pointers(m, secs, "__objc_nlcatlist") {
        let cls = m.mem().read_u32(cat + 4);
        let list = m.mem().read_u32(cat + 12);
        if cls == 0 || list == 0 {
            continue;
        }
        let entsize = m.mem().read_u32(list) & !3;
        let count = m.mem().read_u32(list + 4);
        for i in 0..count {
            let e = list + 8 + i * entsize.max(12);
            if m.mem().read_u32(e) == load {
                let imp = m.mem().read_u32(e + 8);
                m.call_guest(imp, &[cls, load]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{accessor_names, canonical_protocol, declared_accessors, is_callback, read_class_pair};
    use crate::testbench::Bench;
    use appemulon_cpu::GuestPtr;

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
}

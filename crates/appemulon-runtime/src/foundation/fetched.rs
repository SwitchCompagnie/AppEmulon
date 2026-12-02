use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const CHANGE_INSERT: u32 = 1;
const CHANGE_DELETE: u32 = 2;
const CHANGE_MOVE: u32 = 3;
const CHANGE_UPDATE: u32 = 4;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Controller {
    request: Id,
    context: Id,
    key_path: Id,
    cache_name: Id,
    delegate: Id,
    fetched: Id,
    sections: Id,
    groups: Vec<(String, Vec<Id>)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SectionInfo {
    name: Id,
    index_title: Id,
    objects: Id,
}

fn ctl(m: &mut Machine, this: Id) -> &mut Controller {
    if m.objc.host::<Controller>(this).is_none() {
        m.objc.set_host(this, Controller::default());
    }
    m.objc.host_mut::<Controller>(this).expect("fetched results controller")
}

fn copy_or_nil(m: &mut Machine, v: Id) -> Id {
    if v == NIL { NIL } else { msg(m, v, "copy", &[]) }
}

fn init(m: &mut Machine) {
    let (this, _sel, request, context, key_path, cache_name): (Id, Sel, Id, Id, Id, Id) = m.args();
    if request == NIL || context == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "An instance of NSFetchedResultsController requires a non-nil fetchRequest and managedObjectContext");
    }
    let sorts = msg(m, request, "sortDescriptors", &[]);
    if sorts == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "An instance of NSFetchedResultsController requires a fetch request with sort descriptors");
    }
    let request = objc::retain(m, request);
    let context = objc::retain(m, context);
    let key_path = copy_or_nil(m, key_path);
    let cache_name = copy_or_nil(m, cache_name);
    m.objc.set_host(this, Controller { request, context, key_path, cache_name, ..Default::default() });
    m.fw.foundation.fetched_controllers.push(this);
    m.ret_u32(this);
}

macro_rules! getter {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = ctl(m, this).$field;
            m.ret_u32(r);
        }
    };
}

getter!(fetch_request, request);
getter!(managed_object_context, context);
getter!(section_name_key_path, key_path);
getter!(cache_name, cache_name);
getter!(delegate, delegate);
getter!(fetched_objects, fetched);
getter!(sections, sections);

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ctl(m, this).delegate = d;
}

fn section_name_of(m: &mut Machine, key_path: Id, o: Id) -> String {
    let v = msg(m, o, "valueForKeyPath:", &[key_path]);
    if v == NIL {
        return String::new();
    }
    let s = msg(m, v, "description", &[]);
    if s == NIL { String::new() } else { to_rust(m, s) }
}

fn index_title(m: &mut Machine, this: Id, name: &str) -> Id {
    let d = ctl(m, this).delegate;
    let ns = super::string::get_or_constant(m, name);
    if d != NIL && objc::responds_to(m, d, "controller:sectionIndexTitleForSectionName:") {
        return msg(m, d, "controller:sectionIndexTitleForSectionName:", &[this, ns]);
    }
    msg(m, this, "sectionIndexTitleForSectionName:", &[ns])
}

fn fetch(m: &mut Machine, this: Id, err: GuestPtr) -> bool {
    let (request, context, key_path) = {
        let c = ctl(m, this);
        (c.request, c.context, c.key_path)
    };
    let arr = msg(m, context, "executeFetchRequest:error:", &[request, err]);
    if arr == NIL {
        return false;
    }
    let items = super::array::items_of(m, arr);
    let mut groups: Vec<(String, Vec<Id>)> = Vec::new();
    for o in items {
        let name = if key_path == NIL { String::new() } else { section_name_of(m, key_path, o) };
        match groups.last_mut() {
            Some((n, list)) if *n == name => list.push(o),
            _ => groups.push((name, vec![o])),
        }
    }
    if key_path == NIL && groups.is_empty() {
        groups.push((String::new(), Vec::new()));
    }
    let cls = objc::class_named(m, "_NSDefaultSectionInfo");
    let mut infos = Vec::new();
    for (name, list) in &groups {
        let info = alloc_object(m, cls);
        let n = super::string::new_string(m, name);
        let title = index_title(m, this, name);
        let title = objc::retain(m, title);
        let objects = super::array::new_array(m, list);
        m.objc.set_host(info, SectionInfo { name: n, index_title: title, objects });
        infos.push(info);
    }
    let sections = super::array::new_array(m, &infos);
    crate::foundation::util::release_all(m, &infos);
    let fetched = objc::retain(m, arr);
    let (old_f, old_s) = {
        let c = ctl(m, this);
        c.groups = groups;
        (std::mem::replace(&mut c.fetched, fetched), std::mem::replace(&mut c.sections, sections))
    };
    crate::foundation::util::release_all(m, &[old_f, old_s]);
    true
}

fn perform_fetch(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    let r = fetch(m, this, err);
    m.ret_bool(r);
}

fn locate(groups: &[(String, Vec<Id>)], o: Id) -> Option<(u32, u32)> {
    for (s, (_, list)) in groups.iter().enumerate() {
        if let Some(r) = list.iter().position(|x| *x == o) {
            return Some((s as u32, r as u32));
        }
    }
    None
}

fn index_path(m: &mut Machine, (section, row): (u32, u32)) -> Id {
    msg_class(m, "NSIndexPath", "indexPathForRow:inSection:", &[row, section])
}

fn object_at_index_path(m: &mut Machine) {
    let (this, _sel, ip): (Id, Sel, Id) = m.args();
    let section = msg(m, ip, "section", &[]);
    let row = msg(m, ip, "row", &[]);
    let r = ctl(m, this).groups.get(section as usize).and_then(|(_, l)| l.get(row as usize)).copied();
    match r {
        Some(o) => m.ret_u32(o),
        None => objc::raise_exception(m, "NSRangeException", &format!("no object at index {row} in section at index {section}")),
    }
}

fn index_path_for_object(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let pos = locate(&ctl(m, this).groups, o);
    let r = match pos {
        Some(p) => index_path(m, p),
        None => NIL,
    };
    m.ret_u32(r);
}

fn section_index_title_for_name(m: &mut Machine) {
    let (_this, _sel, name): (Id, Sel, Id) = m.args();
    let s = if name == NIL { String::new() } else { to_rust(m, name) };
    let r = match s.chars().next() {
        Some(c) => new_autoreleased(m, &c.to_uppercase().collect::<String>()),
        None => NIL,
    };
    m.ret_u32(r);
}

fn titles(m: &mut Machine, this: Id) -> Vec<Id> {
    let sections = ctl(m, this).sections;
    if sections == NIL {
        return Vec::new();
    }
    let mut out = Vec::new();
    for info in super::array::items_of(m, sections) {
        let t = m.objc.host::<SectionInfo>(info).map(|i| i.index_title).unwrap_or(NIL);
        if t == NIL {
            continue;
        }
        let mut dup = false;
        for &x in &out {
            if msg(m, x, "isEqualToString:", &[t]) & 0xff != 0 {
                dup = true;
                break;
            }
        }
        if !dup {
            out.push(t);
        }
    }
    out
}

fn section_index_titles(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = titles(m, this);
    let r = super::array::new_array_autoreleased(m, &t);
    m.ret_u32(r);
}

fn section_for_index_title(m: &mut Machine) {
    let (this, _sel, title, index): (Id, Sel, Id, u32) = m.args();
    let sections = ctl(m, this).sections;
    let infos = if sections == NIL { Vec::new() } else { super::array::items_of(m, sections) };
    for (i, info) in infos.into_iter().enumerate() {
        let t = m.objc.host::<SectionInfo>(info).map(|x| x.index_title).unwrap_or(NIL);
        if t != NIL && title != NIL && msg(m, t, "isEqualToString:", &[title]) & 0xff != 0 {
            m.ret_u32(i as u32);
            return;
        }
    }
    let n = titles(m, this).len() as u32;
    if index >= n {
        let t = if title == NIL { String::new() } else { to_rust(m, title) };
        objc::raise_exception(m, "NSRangeException", &format!("Index title at {index} is not equal to '{t}'"));
    }
    m.ret_u32(index);
}

fn delete_cache(m: &mut Machine) {
    let (_cls, _sel, _name): (Class, Sel, Id) = m.args();
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.foundation.fetched_controllers.retain(|c| *c != this);
    if let Some(c) = m.objc.host::<Controller>(this) {
        let all = [c.request, c.context, c.key_path, c.cache_name, c.fetched, c.sections];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn info(m: &Machine, this: Id) -> SectionInfo {
    m.objc.host::<SectionInfo>(this).map(|i| SectionInfo { name: i.name, index_title: i.index_title, objects: i.objects }).unwrap_or_default()
}

fn info_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = info(m, this).name;
    m.ret_u32(r);
}

fn info_index_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = info(m, this).index_title;
    m.ret_u32(r);
}

fn info_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = info(m, this).objects;
    m.ret_u32(r);
}

fn info_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let objects = info(m, this).objects;
    let r = if objects == NIL { 0 } else { msg(m, objects, "count", &[]) };
    m.ret_u32(r);
}

fn info_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let i = info(m, this);
    crate::foundation::util::release_all(m, &[i.name, i.index_title, i.objects]);
    free_object(m, this);
}

const CHANGE_SELECTORS: &[&str] = &[
    "controllerWillChangeContent:",
    "controller:didChangeObject:atIndexPath:forChangeType:newIndexPath:",
    "controller:didChangeSection:atIndex:forChangeType:",
    "controllerDidChangeContent:",
];

fn tracks_changes(m: &mut Machine, delegate: Id) -> bool {
    delegate != NIL && CHANGE_SELECTORS.iter().any(|s| objc::responds_to(m, delegate, s))
}

fn report_object(m: &mut Machine, this: Id, delegate: Id, o: Id, old: Option<(u32, u32)>, new: Option<(u32, u32)>, kind: u32) {
    let sel = "controller:didChangeObject:atIndexPath:forChangeType:newIndexPath:";
    if !objc::responds_to(m, delegate, sel) {
        return;
    }
    let old_ip = match old {
        Some(p) => index_path(m, p),
        None => NIL,
    };
    let new_ip = match new {
        Some(p) => index_path(m, p),
        None => NIL,
    };
    msg(m, delegate, sel, &[this, o, old_ip, kind, new_ip]);
}

fn report_section(m: &mut Machine, this: Id, delegate: Id, index: u32, kind: u32) {
    let sel = "controller:didChangeSection:atIndex:forChangeType:";
    if !objc::responds_to(m, delegate, sel) {
        return;
    }
    let sections = ctl(m, this).sections;
    let info = if sections == NIL { NIL } else { msg(m, sections, "objectAtIndex:", &[index]) };
    msg(m, delegate, sel, &[this, info, index, kind]);
}

fn refresh(m: &mut Machine, this: Id, updated: &[Id]) {
    let delegate = ctl(m, this).delegate;
    if ctl(m, this).fetched == NIL || !tracks_changes(m, delegate) {
        return;
    }
    let old_groups = ctl(m, this).groups.clone();
    let (old_fetched, old_sections) = {
        let c = ctl(m, this);
        (c.fetched, c.sections)
    };
    objc::retain(m, old_fetched);
    objc::retain(m, old_sections);
    if !fetch(m, this, 0) {
        crate::foundation::util::release_all(m, &[old_fetched, old_sections]);
        return;
    }
    let new_groups = ctl(m, this).groups.clone();
    let old_names: Vec<&String> = old_groups.iter().map(|(n, _)| n).collect();
    let new_names: Vec<&String> = new_groups.iter().map(|(n, _)| n).collect();
    let mut section_changes = Vec::new();
    for (i, n) in old_names.iter().enumerate() {
        if !new_names.contains(n) {
            section_changes.push((i as u32, CHANGE_DELETE));
        }
    }
    for (i, n) in new_names.iter().enumerate() {
        if !old_names.contains(n) {
            section_changes.push((i as u32, CHANGE_INSERT));
        }
    }
    let mut object_changes = Vec::new();
    for (_, list) in &old_groups {
        for &o in list {
            let old = locate(&old_groups, o);
            match locate(&new_groups, o) {
                None => object_changes.push((o, old, None, CHANGE_DELETE)),
                Some(new) if updated.contains(&o) => {
                    let kind = if Some(new) == old { CHANGE_UPDATE } else { CHANGE_MOVE };
                    object_changes.push((o, old, Some(new), kind));
                }
                Some(_) => {}
            }
        }
    }
    for (_, list) in &new_groups {
        for &o in list {
            if locate(&old_groups, o).is_none() {
                object_changes.push((o, None, locate(&new_groups, o), CHANGE_INSERT));
            }
        }
    }
    if section_changes.is_empty() && object_changes.is_empty() {
        crate::foundation::util::release_all(m, &[old_fetched, old_sections]);
        return;
    }
    if objc::responds_to(m, delegate, "controllerWillChangeContent:") {
        msg(m, delegate, "controllerWillChangeContent:", &[this]);
    }
    for (index, kind) in section_changes {
        if kind == CHANGE_DELETE {
            let info = msg(m, old_sections, "objectAtIndex:", &[index]);
            if objc::responds_to(m, delegate, "controller:didChangeSection:atIndex:forChangeType:") {
                msg(m, delegate, "controller:didChangeSection:atIndex:forChangeType:", &[this, info, index, kind]);
            }
        } else {
            report_section(m, this, delegate, index, kind);
        }
    }
    for (o, old, new, kind) in object_changes {
        report_object(m, this, delegate, o, old, if kind == CHANGE_UPDATE { None } else { new }, kind);
    }
    if objc::responds_to(m, delegate, "controllerDidChangeContent:") {
        msg(m, delegate, "controllerDidChangeContent:", &[this]);
    }
    crate::foundation::util::release_all(m, &[old_fetched, old_sections]);
}

pub fn context_saved(m: &mut Machine, context: Id, updated: &[Id]) {
    let controllers = m.fw.foundation.fetched_controllers.clone();
    for c in controllers {
        if !m.fw.foundation.fetched_controllers.contains(&c) {
            continue;
        }
        if m.objc.host::<Controller>(c).map(|x| x.context) != Some(context) {
            continue;
        }
        objc::retain(m, c);
        refresh(m, c, updated);
        objc::release(m, c);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSFetchedResultsController",
        superclass: Some("NSObject"),
        class_methods: &[("deleteCacheWithName:", delete_cache)],
        instance_methods: &[
            ("initWithFetchRequest:managedObjectContext:sectionNameKeyPath:cacheName:", init),
            ("fetchRequest", fetch_request),
            ("managedObjectContext", managed_object_context),
            ("sectionNameKeyPath", section_name_key_path),
            ("cacheName", cache_name),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("performFetch:", perform_fetch),
            ("fetchedObjects", fetched_objects),
            ("sections", sections),
            ("objectAtIndexPath:", object_at_index_path),
            ("indexPathForObject:", index_path_for_object),
            ("sectionIndexTitleForSectionName:", section_index_title_for_name),
            ("sectionIndexTitles", section_index_titles),
            ("sectionForSectionIndexTitle:atIndex:", section_for_index_title),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "_NSDefaultSectionInfo",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("name", info_name), ("indexTitle", info_index_title), ("objects", info_objects), ("numberOfObjects", info_count), ("dealloc", info_dealloc)],
    },
];

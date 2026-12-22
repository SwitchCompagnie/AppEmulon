use super::coredata::{bag_dealloc, bag_num, bag_obj, set_bag_num, set_bag_obj, store_path, STORE_ID, STORE_LINKS};
use super::coredata_relationship::relationships;
use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub const ADD: u32 = 2;
pub const REMOVE: u32 = 3;
pub const COPY: u32 = 4;
pub const TRANSFORM: u32 = 5;

const INFERRED_MAPPING_ERROR: i32 = 134190;
const MIGRATION_MISSING_SOURCE_ERROR: i32 = 134130;
const MIGRATION_ERROR: i32 = 134110;

struct EntityInfo {
    name: String,
    attributes: Vec<(String, u32, bool, Id)>,
    relationships: Vec<String>,
}

fn entities_of(m: &mut Machine, model: Id) -> Vec<EntityInfo> {
    let list = bag_obj(m, model, "entities");
    let items = if list == NIL { Vec::new() } else { super::array::items_of(m, list) };
    let mut out = Vec::new();
    for e in items {
        let n = bag_obj(m, e, "name");
        let name = if n == NIL { String::new() } else { to_rust(m, n) };
        let props = bag_obj(m, e, "properties");
        let props = if props == NIL { Vec::new() } else { super::array::items_of(m, props) };
        let mut attrs = Vec::new();
        for p in props {
            if super::coredata_relationship::is_relationship(m, p) || bag_num(m, p, "transient", 0.0) != 0.0 {
                continue;
            }
            let pn = bag_obj(m, p, "name");
            if pn == NIL {
                continue;
            }
            let pname = to_rust(m, pn);
            let ty = bag_num(m, p, "attributeType", 0.0) as u32;
            let optional = bag_num(m, p, "optional", 1.0) != 0.0;
            let default = bag_obj(m, p, "defaultValue");
            attrs.push((pname, ty, optional, default));
        }
        let rels = relationships(m, e).into_iter().filter(|r| !r.transient).map(|r| r.name).collect();
        out.push(EntityInfo { name, attributes: attrs, relationships: rels });
    }
    out
}

fn compatible(from: u32, to: u32) -> bool {
    let integer = |t: u32| matches!(t, 100 | 200 | 300);
    let float = |t: u32| matches!(t, 400 | 500 | 600);
    from == to || (integer(from) && (integer(to) || float(to))) || (float(from) && float(to))
}

pub type SourceEntity = (String, Vec<(String, u32)>, Vec<String>);
pub type DestEntity = (String, Vec<(String, u32, bool, bool)>, Vec<String>);
pub type EntityMapping = (u32, String, String, Vec<String>, Vec<String>);

pub fn infer(source: &[SourceEntity], dest: &[DestEntity]) -> Result<Vec<EntityMapping>, String> {
    let mut out = Vec::new();
    for (dname, dattrs, drels) in dest {
        match source.iter().find(|(n, _, _)| n == dname) {
            Some((sname, sattrs, srels)) => {
                let mut same = sattrs.len() == dattrs.len() && srels.len() == drels.len();
                for (an, ty, optional, has_default) in dattrs {
                    match sattrs.iter().find(|(n, _)| n == an) {
                        Some((_, sty)) => {
                            if !compatible(*sty, *ty) {
                                return Err(format!("attribute {dname}.{an} changed type from {sty} to {ty}"));
                            }
                            same &= sty == ty;
                        }
                        None => {
                            if !optional && !has_default {
                                return Err(format!("attribute {dname}.{an} is required and has no default value"));
                            }
                            same = false;
                        }
                    }
                }
                same &= drels.iter().all(|r| srels.contains(r));
                let kind = if same { COPY } else { TRANSFORM };
                let attrs = dattrs.iter().map(|a| a.0.clone()).collect();
                out.push((kind, sname.clone(), dname.clone(), attrs, drels.clone()));
            }
            None => {
                let attrs = dattrs.iter().map(|a| a.0.clone()).collect();
                out.push((ADD, String::new(), dname.clone(), attrs, drels.clone()));
            }
        }
    }
    for (sname, _, _) in source {
        if !dest.iter().any(|(n, _, _)| n == sname) {
            out.push((REMOVE, sname.clone(), String::new(), Vec::new(), Vec::new()));
        }
    }
    Ok(out)
}

fn new_named(m: &mut Machine, class: &str, name: &str) -> Id {
    let cls = objc::class_named(m, class);
    let o = alloc_object(m, cls);
    let n = new_autoreleased(m, name);
    set_bag_obj(m, o, "name", n, true);
    o
}

fn property_mappings(m: &mut Machine, names: &[String]) -> Id {
    let items: Vec<Id> = names.iter().map(|n| new_named(m, "NSPropertyMapping", n)).collect();
    let a = super::array::new_array(m, &items);
    crate::foundation::util::release_all(m, &items);
    autorelease(m, a)
}

fn set_string(m: &mut Machine, o: Id, key: &str, v: &str) {
    if v.is_empty() {
        return;
    }
    let s = new_autoreleased(m, v);
    set_bag_obj(m, o, key, s, true);
}

fn fail(m: &mut Machine, err: GuestPtr, code: i32, reason: &str) {
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", code, reason);
        m.mem_mut().write_u32(err, e);
    }
}

fn inferred(m: &mut Machine) {
    let (cls, _sel, source, dest, err): (Class, Sel, Id, Id, GuestPtr) = m.args();
    let src: Vec<_> = entities_of(m, source).into_iter().map(|e| (e.name, e.attributes.into_iter().map(|a| (a.0, a.1)).collect(), e.relationships)).collect();
    let dst: Vec<_> = entities_of(m, dest).into_iter().map(|e| (e.name, e.attributes.into_iter().map(|a| (a.0, a.1, a.2, a.3 != NIL)).collect(), e.relationships)).collect();
    let plan = match infer(&src, &dst) {
        Ok(p) => p,
        Err(reason) => {
            fail(m, err, INFERRED_MAPPING_ERROR, &format!("Can't find or automatically infer mapping model for migration: {reason}"));
            m.ret_u32(NIL);
            return;
        }
    };
    let mut mappings = Vec::new();
    for (kind, sname, dname, attrs, rels) in plan {
        let em = new_named(m, "NSEntityMapping", &format!("{sname}To{dname}"));
        set_bag_num(m, em, "mappingType", kind as f64);
        set_string(m, em, "sourceEntityName", &sname);
        set_string(m, em, "destinationEntityName", &dname);
        let a = property_mappings(m, &attrs);
        set_bag_obj(m, em, "attributeMappings", a, true);
        let r = property_mappings(m, &rels);
        set_bag_obj(m, em, "relationshipMappings", r, true);
        mappings.push(em);
    }
    let mm = alloc_object(m, cls);
    let arr = super::array::new_array(m, &mappings);
    set_bag_obj(m, mm, "entityMappings", arr, true);
    objc::release(m, arr);
    crate::foundation::util::release_all(m, &mappings);
    let r = autorelease(m, mm);
    m.ret_u32(r);
}

fn compiled_mapping_models(m: &mut Machine, bundles: Id) -> Vec<String> {
    let list = if bundles == NIL {
        let main = crate::objc::msg_class(m, "NSBundle", "mainBundle", &[]);
        vec![main]
    } else {
        super::array::items_of(m, bundles)
    };
    let mut found = Vec::new();
    for b in list {
        let ext = new_autoreleased(m, "cdm");
        let paths = msg(m, b, "pathsForResourcesOfType:inDirectory:", &[ext, NIL]);
        for p in super::array::items_of(m, paths) {
            found.push(to_rust(m, p));
        }
    }
    found
}

fn from_bundles(m: &mut Machine) {
    let (_cls, _sel, bundles, _source, _dest): (Class, Sel, Id, Id, Id) = m.args();
    let found = compiled_mapping_models(m, bundles);
    if let Some(p) = found.first() {
        m.crash(&format!("compiled Core Data mapping models (.cdm) are not implemented yet: {p}"));
    }
    m.ret_u32(NIL);
}

fn init_with_url(m: &mut Machine) {
    let (_this, _sel, url): (Id, Sel, Id) = m.args();
    let p = store_path(m, url).unwrap_or_default();
    m.crash(&format!("compiled Core Data mapping models (.cdm) are not implemented yet: {p}"));
}

fn entity_mappings_by_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = bag_obj(m, this, "entityMappings");
    let items = if list == NIL { Vec::new() } else { super::array::items_of(m, list) };
    let mut pairs = Vec::new();
    for e in items {
        let n = bag_obj(m, e, "name");
        if n != NIL {
            pairs.push((n, e));
        }
    }
    let d = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

macro_rules! obj_prop {
    ($get:ident, $set:ident, $key:expr, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bag_obj(m, this, $key);
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            set_bag_obj(m, this, $key, v, $copy);
        }
    };
}

obj_prop!(mm_entity_mappings, mm_set_entity_mappings, "entityMappings", true);
obj_prop!(em_name, em_set_name, "name", true);
obj_prop!(em_source_name, em_set_source_name, "sourceEntityName", true);
obj_prop!(em_dest_name, em_set_dest_name, "destinationEntityName", true);
obj_prop!(em_attributes, em_set_attributes, "attributeMappings", true);
obj_prop!(em_relationships, em_set_relationships, "relationshipMappings", true);
obj_prop!(em_user_info, em_set_user_info, "userInfo", true);
obj_prop!(em_policy, em_set_policy, "entityMigrationPolicyClassName", true);
obj_prop!(pm_name, pm_set_name, "name", true);
obj_prop!(pm_user_info, pm_set_user_info, "userInfo", true);
obj_prop!(mg_source, mg_set_source, "sourceModel", false);
obj_prop!(mg_dest, mg_set_dest, "destinationModel", false);
obj_prop!(mg_mapping, mg_set_mapping, "mappingModel", false);
obj_prop!(mg_current, mg_set_current, "currentEntityMapping", false);
obj_prop!(mg_user_info, mg_set_user_info, "userInfo", false);

fn em_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bag_num(m, this, "mappingType", 0.0) as u32;
    m.ret_u32(r);
}

fn em_set_type(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    set_bag_num(m, this, "mappingType", v as f64);
}

fn mg_init(m: &mut Machine) {
    let (this, _sel, source, dest): (Id, Sel, Id, Id) = m.args();
    set_bag_obj(m, this, "sourceModel", source, false);
    set_bag_obj(m, this, "destinationModel", dest, false);
    m.ret_u32(this);
}

fn mg_progress(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bag_num(m, this, "migrationProgress", 0.0) as f32;
    m.ret_f32(r);
}

fn mg_uses_store_specific(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bag_num(m, this, "usesStoreSpecificMigrationManager", 1.0) != 0.0;
    m.ret_bool(r);
}

fn mg_set_uses_store_specific(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    set_bag_num(m, this, "usesStoreSpecificMigrationManager", v as u8 as f64);
}

fn names(m: &mut Machine, list: Id) -> Vec<String> {
    let items = if list == NIL { Vec::new() } else { super::array::items_of(m, list) };
    let mut out = Vec::new();
    for p in items {
        let n = bag_obj(m, p, "name");
        if n != NIL {
            out.push(to_rust(m, n));
        }
    }
    out
}

pub struct Plan {
    pub kind: u32,
    pub source: String,
    pub dest: String,
    pub attributes: Vec<String>,
    pub relationships: Vec<String>,
    pub defaults: Vec<(String, plist::Value)>,
}

pub fn migrate_records(store: &plist::Dictionary, plans: &[Plan]) -> plist::Dictionary {
    let mut out = plist::Dictionary::new();
    for plan in plans {
        if !matches!(plan.kind, COPY | TRANSFORM) {
            continue;
        }
        let Some(list) = store.get(&plan.source).and_then(|v| v.as_array()) else { continue };
        let mut migrated = Vec::new();
        for rec in list {
            let Some(rec) = rec.as_dictionary() else { continue };
            let mut n = plist::Dictionary::new();
            if let Some(id) = rec.get(STORE_ID) {
                n.insert(STORE_ID.into(), id.clone());
            }
            for a in &plan.attributes {
                if let Some(v) = rec.get(a) {
                    n.insert(a.clone(), v.clone());
                } else if let Some((_, d)) = plan.defaults.iter().find(|(k, _)| k == a) {
                    n.insert(a.clone(), d.clone());
                }
            }
            if let Some(links) = rec.get(STORE_LINKS).and_then(|v| v.as_dictionary()) {
                let kept: plist::Dictionary = links.iter().filter(|(k, _)| plan.relationships.contains(k)).map(|(k, v)| (k.clone(), v.clone())).collect();
                if !kept.is_empty() {
                    n.insert(STORE_LINKS.into(), plist::Value::Dictionary(kept));
                }
            }
            migrated.push(plist::Value::Dictionary(n));
        }
        match out.get_mut(&plan.dest) {
            Some(plist::Value::Array(a)) => a.extend(migrated),
            _ => {
                out.insert(plan.dest.clone(), plist::Value::Array(migrated));
            }
        }
    }
    out
}

fn mg_migrate(m: &mut Machine) {
    let (this, _sel, source_url, source_type, _source_options, mapping, dest_url, dest_type, _dest_options, err): (Id, Sel, Id, Id, Id, Id, Id, Id, Id, GuestPtr) = m.args();
    let st = if source_type == NIL { String::new() } else { to_rust(m, source_type) };
    let dt = if dest_type == NIL { String::new() } else { to_rust(m, dest_type) };
    for t in [&st, &dt] {
        if !matches!(t.as_str(), "SQLite" | "Binary" | "InMemory") {
            m.crash(&format!("Core Data migration with store type {t} is not implemented"));
        }
    }
    set_bag_obj(m, this, "mappingModel", mapping, false);
    let Some(src_path) = store_path(m, source_url) else {
        fail(m, err, MIGRATION_MISSING_SOURCE_ERROR, "The source store URL is missing.");
        m.ret_bool(false);
        return;
    };
    let store = m.fs.resolve(&src_path).and_then(|h| plist::Value::from_file(&h.host).ok()).and_then(|v| v.into_dictionary());
    let Some(store) = store else {
        fail(m, err, MIGRATION_MISSING_SOURCE_ERROR, &format!("Can't find the source store at {src_path}."));
        m.ret_bool(false);
        return;
    };
    let list = bag_obj(m, mapping, "entityMappings");
    let mappings = if list == NIL { Vec::new() } else { super::array::items_of(m, list) };
    let dest_model = bag_obj(m, this, "destinationModel");
    let dest_entities = entities_of(m, dest_model);
    let mut plans = Vec::new();
    for em in &mappings {
        let kind = bag_num(m, *em, "mappingType", 0.0) as u32;
        if kind == 1 || bag_obj(m, *em, "entityMigrationPolicyClassName") != NIL {
            m.crash("Core Data custom entity migration policies are not implemented yet");
        }
        let sn = bag_obj(m, *em, "sourceEntityName");
        let dn = bag_obj(m, *em, "destinationEntityName");
        let source = if sn == NIL { String::new() } else { to_rust(m, sn) };
        let dest = if dn == NIL { String::new() } else { to_rust(m, dn) };
        let a = bag_obj(m, *em, "attributeMappings");
        let attributes = names(m, a);
        let r = bag_obj(m, *em, "relationshipMappings");
        let relationships = names(m, r);
        let mut defaults = Vec::new();
        if let Some(info) = dest_entities.iter().find(|e| e.name == dest) {
            for (an, _, _, d) in &info.attributes {
                if *d != NIL {
                    if let Some(v) = super::plist::to_plist(m, *d) {
                        defaults.push((an.clone(), v));
                    }
                }
            }
        }
        plans.push(Plan { kind, source, dest, attributes, relationships, defaults });
    }
    let total = mappings.len().max(1) as f64;
    for (i, em) in mappings.iter().enumerate() {
        set_bag_obj(m, this, "currentEntityMapping", *em, false);
        set_bag_num(m, this, "migrationProgress", (i + 1) as f64 / total);
    }
    set_bag_obj(m, this, "currentEntityMapping", NIL, false);
    let migrated = migrate_records(&store, &plans);
    if dt != "InMemory" {
        let Some(dest_path) = store_path(m, dest_url) else {
            fail(m, err, MIGRATION_ERROR, "The destination store URL is missing.");
            m.ret_bool(false);
            return;
        };
        let written = m.fs.resolve(&dest_path).map(|h| plist::Value::Dictionary(migrated).to_file_binary(&h.host).is_ok()).unwrap_or(false);
        if !written {
            fail(m, err, MIGRATION_ERROR, &format!("The migrated store could not be written to {dest_path}."));
            m.ret_bool(false);
            return;
        }
    }
    m.ret_bool(true);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSMappingModel",
        superclass: Some("NSObject"),
        class_methods: &[("inferredMappingModelForSourceModel:destinationModel:error:", inferred), ("mappingModelFromBundles:forSourceModel:destinationModel:", from_bundles)],
        instance_methods: &[
            ("initWithContentsOfURL:", init_with_url),
            ("entityMappings", mm_entity_mappings),
            ("setEntityMappings:", mm_set_entity_mappings),
            ("entityMappingsByName", entity_mappings_by_name),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSEntityMapping",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("name", em_name),
            ("setName:", em_set_name),
            ("mappingType", em_type),
            ("setMappingType:", em_set_type),
            ("sourceEntityName", em_source_name),
            ("setSourceEntityName:", em_set_source_name),
            ("destinationEntityName", em_dest_name),
            ("setDestinationEntityName:", em_set_dest_name),
            ("attributeMappings", em_attributes),
            ("setAttributeMappings:", em_set_attributes),
            ("relationshipMappings", em_relationships),
            ("setRelationshipMappings:", em_set_relationships),
            ("userInfo", em_user_info),
            ("setUserInfo:", em_set_user_info),
            ("entityMigrationPolicyClassName", em_policy),
            ("setEntityMigrationPolicyClassName:", em_set_policy),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSPropertyMapping",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("name", pm_name), ("setName:", pm_set_name), ("userInfo", pm_user_info), ("setUserInfo:", pm_set_user_info), ("dealloc", bag_dealloc)],
    },
    ClassTemplate {
        name: "NSMigrationManager",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithSourceModel:destinationModel:", mg_init),
            ("sourceModel", mg_source),
            ("setSourceModel:", mg_set_source),
            ("destinationModel", mg_dest),
            ("setDestinationModel:", mg_set_dest),
            ("mappingModel", mg_mapping),
            ("setMappingModel:", mg_set_mapping),
            ("currentEntityMapping", mg_current),
            ("setCurrentEntityMapping:", mg_set_current),
            ("userInfo", mg_user_info),
            ("setUserInfo:", mg_set_user_info),
            ("migrationProgress", mg_progress),
            ("usesStoreSpecificMigrationManager", mg_uses_store_specific),
            ("setUsesStoreSpecificMigrationManager:", mg_set_uses_store_specific),
            ("migrateStoreFromURL:type:options:withMappingModel:toDestinationURL:destinationType:destinationOptions:error:", mg_migrate),
            ("dealloc", bag_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn s(v: &str) -> String {
        v.to_string()
    }

    #[test]
    fn inference_matches_entities_and_attributes_by_name() {
        let source = vec![(s("Game"), vec![(s("score"), 200), (s("name"), 700)], vec![s("player")]), (s("Old"), vec![], vec![])];
        let dest = vec![(s("Game"), vec![(s("score"), 300, false, false), (s("name"), 700, false, false), (s("level"), 200, true, false)], vec![s("player")]), (s("Fresh"), vec![], vec![])];
        let plan = infer(&source, &dest).unwrap();
        assert_eq!(plan.len(), 3);
        assert_eq!((plan[0].0, plan[0].1.as_str(), plan[0].2.as_str()), (TRANSFORM, "Game", "Game"));
        assert_eq!(plan[0].3, vec![s("score"), s("name"), s("level")]);
        assert_eq!((plan[1].0, plan[1].2.as_str()), (ADD, "Fresh"));
        assert_eq!((plan[2].0, plan[2].1.as_str()), (REMOVE, "Old"));
        let same = infer(&source[..1], &[(s("Game"), vec![(s("score"), 200, true, false), (s("name"), 700, true, false)], vec![s("player")])]).unwrap();
        assert_eq!(same[0].0, COPY);
        assert!(infer(&source, &[(s("Game"), vec![(s("level"), 200, false, false)], vec![])]).is_err());
        assert!(infer(&source, &[(s("Game"), vec![(s("name"), 200, true, false)], vec![])]).is_err());
    }

    #[test]
    fn records_follow_their_entity_mappings() {
        let mut store = plist::Dictionary::new();
        let mut rec = plist::Dictionary::new();
        rec.insert(STORE_ID.into(), plist::Value::Integer(3.into()));
        rec.insert("name".into(), plist::Value::String(s("x")));
        rec.insert("gone".into(), plist::Value::Integer(1.into()));
        let mut links = plist::Dictionary::new();
        links.insert("player".into(), plist::Value::Integer(5.into()));
        links.insert("dropped".into(), plist::Value::Integer(6.into()));
        rec.insert(STORE_LINKS.into(), plist::Value::Dictionary(links));
        store.insert("Game".into(), plist::Value::Array(vec![plist::Value::Dictionary(rec)]));
        store.insert("Old".into(), plist::Value::Array(vec![plist::Value::Dictionary(plist::Dictionary::new())]));
        let plans = vec![
            Plan { kind: TRANSFORM, source: s("Game"), dest: s("Match"), attributes: vec![s("name"), s("level")], relationships: vec![s("player")], defaults: vec![(s("level"), plist::Value::Integer(1.into()))] },
            Plan { kind: REMOVE, source: s("Old"), dest: String::new(), attributes: vec![], relationships: vec![], defaults: vec![] },
        ];
        let out = migrate_records(&store, &plans);
        assert_eq!(out.len(), 1);
        let r = out.get("Match").unwrap().as_array().unwrap()[0].as_dictionary().unwrap();
        assert_eq!(r.get(STORE_ID).and_then(|v| v.as_signed_integer()), Some(3));
        assert_eq!(r.get("name").and_then(|v| v.as_string()), Some("x"));
        assert_eq!(r.get("level").and_then(|v| v.as_signed_integer()), Some(1));
        assert!(r.get("gone").is_none());
        let l = r.get(STORE_LINKS).unwrap().as_dictionary().unwrap();
        assert_eq!(l.len(), 1);
    }

    fn model(b: &mut Bench, attrs: &[&str]) -> u32 {
        let e = b.class_msg("NSEntityDescription", "alloc", &[]);
        let e = b.msg(e, "init", &[]);
        let n = b.string("Game");
        b.msg(e, "setName:", &[n]);
        let props = b.class_msg("NSMutableArray", "array", &[]);
        for a in attrs {
            let p = b.class_msg("NSAttributeDescription", "alloc", &[]);
            let p = b.msg(p, "init", &[]);
            let n = b.string(a);
            b.msg(p, "setName:", &[n]);
            b.msg(p, "setAttributeType:", &[700]);
            b.msg(props, "addObject:", &[p]);
        }
        b.msg(e, "setProperties:", &[props]);
        let mm = b.class_msg("NSManagedObjectModel", "alloc", &[]);
        let mm = b.msg(mm, "init", &[]);
        let ents = b.class_msg("NSArray", "arrayWithObject:", &[e]);
        b.msg(mm, "setEntities:", &[ents]);
        mm
    }

    fn context(b: &mut Bench, model: u32, url: u32) -> u32 {
        let psc = b.class_msg("NSPersistentStoreCoordinator", "alloc", &[]);
        let psc = b.msg(psc, "initWithManagedObjectModel:", &[model]);
        let kind = b.string("SQLite");
        let store = b.msg(psc, "addPersistentStoreWithType:configuration:URL:options:error:", &[kind, 0, url, 0, 0]);
        assert_ne!(store, 0);
        let ctx = b.class_msg("NSManagedObjectContext", "alloc", &[]);
        let ctx = b.msg(ctx, "init", &[]);
        b.msg(ctx, "setPersistentStoreCoordinator:", &[psc]);
        ctx
    }

    #[test]
    fn migration_manager_moves_a_store_to_a_new_model() {
        let mut b = Bench::new();
        let v1 = model(&mut b, &["name", "old"]);
        let v2 = model(&mut b, &["name", "note"]);
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).unwrap();
        let p = b.string(&format!("{home}/v1.sqlite"));
        let src = b.class_msg("NSURL", "fileURLWithPath:", &[p]);
        let p = b.string(&format!("{home}/v2.sqlite"));
        let dst = b.class_msg("NSURL", "fileURLWithPath:", &[p]);
        let ctx = context(&mut b, v1, src);
        let en = b.string("Game");
        let o = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[en, ctx]);
        let v = b.string("first");
        let k = b.string("name");
        b.msg(o, "setValue:forKey:", &[v, k]);
        assert_eq!(b.msg(ctx, "save:", &[0]) & 0xff, 1);
        let mapping = b.class_msg("NSMappingModel", "inferredMappingModelForSourceModel:destinationModel:error:", &[v1, v2, 0]);
        assert_ne!(mapping, 0);
        let ems = b.msg(mapping, "entityMappings", &[]);
        assert_eq!(b.msg(ems, "count", &[]), 1);
        let em = b.msg(ems, "objectAtIndex:", &[0]);
        assert_eq!(b.msg(em, "mappingType", &[]), TRANSFORM);
        let mgr = b.class_msg("NSMigrationManager", "alloc", &[]);
        let mgr = b.msg(mgr, "initWithSourceModel:destinationModel:", &[v1, v2]);
        let kind = b.string("SQLite");
        let ok = b.msg(mgr, "migrateStoreFromURL:type:options:withMappingModel:toDestinationURL:destinationType:destinationOptions:error:", &[src, kind, 0, mapping, dst, kind, 0, 0]);
        assert_eq!(ok & 0xff, 1);
        assert_eq!(f32::from_bits(b.msg(mgr, "migrationProgress", &[])), 1.0);
        let ctx = context(&mut b, v2, dst);
        let req = b.class_msg("NSFetchRequest", "fetchRequestWithEntityName:", &[en]);
        let found = b.msg(ctx, "executeFetchRequest:error:", &[req, 0]);
        assert_eq!(b.msg(found, "count", &[]), 1);
        let g = b.msg(found, "objectAtIndex:", &[0]);
        let name = b.msg(g, "valueForKey:", &[k]);
        assert_eq!(b.string_of(name).as_deref(), Some("first"));
    }
}

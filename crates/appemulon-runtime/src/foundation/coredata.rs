use super::string::{get_or_constant, new_autoreleased, to_rust};
use crate::dyld::host_fn_trampoline;
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const TRANSFORMABLE: u32 = 1800;
const BINARY_DATA: u32 = 1000;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Bag {
    objs: Vec<(String, Id)>,
    nums: Vec<(String, f64)>,
}

fn bag(m: &mut Machine, o: Id) -> &mut Bag {
    if m.objc.host::<Bag>(o).is_none() {
        m.objc.set_host(o, Bag::default());
    }
    m.objc.host_mut::<Bag>(o).expect("bag")
}

fn bag_obj(m: &Machine, o: Id, k: &str) -> Id {
    m.objc.host::<Bag>(o).and_then(|b| b.objs.iter().find(|(x, _)| x == k).map(|(_, v)| *v)).unwrap_or(NIL)
}

fn bag_num(m: &Machine, o: Id, k: &str, def: f64) -> f64 {
    m.objc.host::<Bag>(o).and_then(|b| b.nums.iter().find(|(x, _)| x == k).map(|(_, v)| *v)).unwrap_or(def)
}

fn set_bag_obj(m: &mut Machine, o: Id, k: &str, v: Id, copy: bool) {
    let v = if v == NIL { NIL } else if copy { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
    let b = bag(m, o);
    let old = b.objs.iter().position(|(x, _)| x == k).map(|i| b.objs.remove(i).1);
    b.objs.push((k.to_string(), v));
    if let Some(old) = old {
        objc::release(m, old);
    }
}

fn set_bag_num(m: &mut Machine, o: Id, k: &str, v: f64) {
    let b = bag(m, o);
    b.nums.retain(|(x, _)| x != k);
    b.nums.push((k.to_string(), v));
}

fn bag_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let objs = m.objc.host_mut::<Bag>(this).map(|b| std::mem::take(&mut b.objs)).unwrap_or_default();
    for (_, v) in objs {
        objc::release(m, v);
    }
    free_object(m, this);
}

fn copy_retain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = objc::retain(m, this);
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

macro_rules! num_prop {
    ($get:ident, $set:ident, $key:expr, $def:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bag_num(m, this, $key, $def as f64) as u32;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, u32) = m.args();
            set_bag_num(m, this, $key, v as f64);
        }
    };
}

obj_prop!(p_name, p_set_name, "name", true);
obj_prop!(p_value_class, p_set_value_class, "attributeValueClassName", true);
obj_prop!(p_default, p_set_default, "defaultValue", false);
obj_prop!(p_transformer, p_set_transformer, "valueTransformerName", true);
obj_prop!(p_user_info, p_set_user_info, "userInfo", true);
num_prop!(p_type, p_set_type, "attributeType", 0);
num_prop!(p_optional, p_set_optional, "optional", 1);
num_prop!(p_transient, p_set_transient, "transient", 0);
num_prop!(p_indexed, p_set_indexed, "indexed", 0);
obj_prop!(e_name, e_set_name, "name", true);
obj_prop!(e_class_name, e_set_class_name, "managedObjectClassName", true);
obj_prop!(e_hash_modifier, e_set_hash_modifier, "versionHashModifier", true);
obj_prop!(e_properties, e_set_properties, "properties", true);
obj_prop!(mm_entities, mm_set_entities, "entities", true);
obj_prop!(mm_versions, mm_set_versions, "versionIdentifiers", true);
obj_prop!(mm_templates, mm_set_templates, "fetchRequestTemplatesByName", true);
obj_prop!(fr_entity_name, fr_set_entity_name, "entityName", true);
obj_prop!(fr_predicate, fr_set_predicate, "predicate", false);
obj_prop!(fr_sort, fr_set_sort, "sortDescriptors", true);
num_prop!(fr_limit, fr_set_limit, "fetchLimit", 0);
num_prop!(fr_offset, fr_set_offset, "fetchOffset", 0);
num_prop!(fr_faults, fr_set_faults, "returnsObjectsAsFaults", 1);
num_prop!(fr_batch, fr_set_batch, "fetchBatchSize", 0);
obj_prop!(ps_url, ps_set_url, "URL", true);
obj_prop!(ps_type, ps_set_type, "type", true);
obj_prop!(ps_options, ps_set_options, "options", true);

fn attributes(m: &mut Machine, entity: Id) -> Vec<(String, u32)> {
    let props = bag_obj(m, entity, "properties");
    if props == NIL {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in super::array::items_of(m, props) {
        let n = bag_obj(m, p, "name");
        if n == NIL {
            continue;
        }
        let name = to_rust(m, n);
        let ty = bag_num(m, p, "attributeType", 0.0) as u32;
        out.push((name, ty));
    }
    out
}

fn entity_name(m: &mut Machine, entity: Id) -> String {
    let n = bag_obj(m, entity, "name");
    if n == NIL { String::new() } else { to_rust(m, n) }
}

fn by_name(m: &mut Machine, entity: Id) -> Id {
    let props = bag_obj(m, entity, "properties");
    let items = if props == NIL { Vec::new() } else { super::array::items_of(m, props) };
    let mut pairs = Vec::new();
    for p in items {
        let n = bag_obj(m, p, "name");
        if n != NIL {
            pairs.push((n, p));
        }
    }
    let d = super::dictionary::new_dict(m, &pairs);
    autorelease(m, d)
}

fn e_attributes_by_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = by_name(m, this);
    m.ret_u32(r);
}

fn mm_template(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    let t = bag_obj(m, this, "fetchRequestTemplatesByName");
    let r = if t == NIL || name == NIL { NIL } else { msg(m, t, "objectForKey:", &[name]) };
    m.ret_u32(r);
}

fn default_values(m: &mut Machine, entity: Id) -> Vec<(String, Id)> {
    let props = bag_obj(m, entity, "properties");
    if props == NIL {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in super::array::items_of(m, props) {
        let n = bag_obj(m, p, "name");
        let d = bag_obj(m, p, "defaultValue");
        if n != NIL && d != NIL {
            let name = to_rust(m, n);
            out.push((name, d));
        }
    }
    out
}

fn mm_entities_by_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ents = bag_obj(m, this, "entities");
    let items = if ents == NIL { Vec::new() } else { super::array::items_of(m, ents) };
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

#[derive(serde::Serialize, serde::Deserialize)]
struct Store {
    model: Id,
    url: Id,
    kind: String,
    objects: Vec<Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Context {
    kind: u32,
    queue: GuestPtr,
    coordinator: Id,
    inserted: Vec<Id>,
    updated: Vec<Id>,
    deleted: Vec<Id>,
    merge_policy: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Managed {
    entity: Id,
    context: Id,
    values: HashMap<String, Id>,
    #[serde(default)]
    id: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ObjectId {
    object: Id,
    entity: Id,
    number: u32,
    permanent: bool,
}

fn model_entity(m: &mut Machine, model: Id, name: &str) -> Option<Id> {
    let ents = bag_obj(m, model, "entities");
    if ents == NIL {
        return None;
    }
    for e in super::array::items_of(m, ents) {
        if entity_name(m, e) == name {
            return Some(e);
        }
    }
    None
}

fn context_model(m: &Machine, ctx: Id) -> Id {
    let coord = m.objc.host::<Context>(ctx).map(|c| c.coordinator).unwrap_or(NIL);
    m.objc.host::<Store>(coord).map(|s| s.model).unwrap_or(NIL)
}

fn mo_get(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let key = objc::sel_name(m, sel);
    let r = m.objc.host::<Managed>(this).and_then(|d| d.values.get(&key).copied()).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_value(m: &mut Machine, this: Id, key: &str, v: Id) {
    let v = objc::retain(m, v);
    let (old, ctx) = match m.objc.host_mut::<Managed>(this) {
        Some(d) => (d.values.insert(key.to_string(), v), d.context),
        None => m.crash("Core Data attribute setter on an object without an entity"),
    };
    if let Some(o) = old {
        objc::release(m, o);
    }
    if let Some(c) = m.objc.host_mut::<Context>(ctx) {
        if !c.inserted.contains(&this) && !c.updated.contains(&this) {
            c.updated.push(this);
        }
    }
}

fn mo_set(m: &mut Machine) {
    let (this, sel, v): (Id, Sel, Id) = m.args();
    let name = objc::sel_name(m, sel);
    let base = name.strip_prefix("set").and_then(|s| s.strip_suffix(':')).unwrap_or(&name);
    let mut chars = base.chars();
    let key = match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    set_value(m, this, &key, v);
}

fn ensure_accessors(m: &mut Machine, entity: Id) {
    let cname = bag_obj(m, entity, "managedObjectClassName");
    let cls = if cname == NIL { objc::class_named(m, "NSManagedObject") } else {
        let n = to_rust(m, cname);
        match m.objc.class_named(&n) {
            Some(c) => c,
            None => m.crash(&format!("Core Data entity uses the missing class {n}")),
        }
    };
    let getter = host_fn_trampoline(m, "<Core Data attribute getter>", mo_get);
    let setter = host_fn_trampoline(m, "<Core Data attribute setter>", mo_set);
    for (name, _) in attributes(m, entity) {
        let mut chars = name.chars();
        let set_name = match chars.next() {
            Some(c) => format!("set{}{}:", c.to_uppercase(), chars.as_str()),
            None => continue,
        };
        for (sel_name, imp) in [(name.clone(), getter), (set_name, setter)] {
            let sel = objc::sel(m, &sel_name);
            let has = m.objc.classes.get(&cls).is_some_and(|c| c.methods.contains_key(&sel));
            if !has {
                let handle = objc::alloc_method_handle(m, sel, imp);
                if let Some(c) = m.objc.classes.get_mut(&cls) {
                    c.methods.insert(sel, objc::Method { imp, handle });
                }
            }
        }
    }
    crate::objc::invalidate_caches(m);
}

fn class_for_entity(m: &mut Machine, entity: Id) -> Class {
    let cname = bag_obj(m, entity, "managedObjectClassName");
    if cname == NIL {
        return objc::class_named(m, "NSManagedObject");
    }
    let n = to_rust(m, cname);
    match m.objc.class_named(&n) {
        Some(c) => c,
        None => m.crash(&format!("Core Data entity uses the missing class {n}")),
    }
}

fn mo_init(m: &mut Machine) {
    let (this, _sel, entity, ctx): (Id, Sel, Id, Id) = m.args();
    if entity == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSManagedObject initWithEntity:insertIntoManagedObjectContext:]: nil entity");
    }
    ensure_accessors(m, entity);
    let mut values = HashMap::new();
    for (name, v) in default_values(m, entity) {
        let v = objc::retain(m, v);
        values.insert(name, v);
    }
    let entity = objc::retain(m, entity);
    m.objc.set_host(this, Managed { entity, context: ctx, values, id: NIL });
    if ctx != NIL {
        objc::retain(m, this);
        if let Some(c) = m.objc.host_mut::<Context>(ctx) {
            c.inserted.push(this);
        }
    }
    m.ret_u32(this);
}

fn mo_entity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Managed>(this).map(|d| d.entity).unwrap_or(NIL);
    m.ret_u32(r);
}

fn mo_context(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Managed>(this).map(|d| d.context).unwrap_or(NIL);
    m.ret_u32(r);
}

fn is_attribute(m: &mut Machine, this: Id, key: &str) -> bool {
    let Some(e) = m.objc.host::<Managed>(this).map(|d| d.entity) else { return false };
    attributes(m, e).iter().any(|(n, _)| n == key)
}

fn super_call(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let cls = objc::class_named(m, "NSObject");
    let s = objc::sel(m, sel);
    let imp = objc::lookup_from_class(m, this, cls, s);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn mo_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = if is_attribute(m, this, &k) {
        m.objc.host::<Managed>(this).and_then(|d| d.values.get(&k).copied()).unwrap_or(NIL)
    } else {
        super_call(m, this, "valueForKey:", &[key])
    };
    m.ret_u32(r);
}

fn mo_set_value_for_key(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    if is_attribute(m, this, &k) {
        set_value(m, this, &k, v);
    } else {
        super_call(m, this, "setValue:forKey:", &[v, key]);
    }
}

fn mo_primitive_value(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = m.objc.host::<Managed>(this).and_then(|d| d.values.get(&k).copied()).unwrap_or(NIL);
    m.ret_u32(r);
}

fn mo_set_primitive_value(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    let v = objc::retain(m, v);
    let old = m.objc.host_mut::<Managed>(this).and_then(|d| d.values.insert(k, v));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn state_flag(m: &Machine, this: Id, which: u8) -> bool {
    let Some(ctx) = m.objc.host::<Managed>(this).map(|d| d.context) else { return false };
    let Some(c) = m.objc.host::<Context>(ctx) else { return false };
    match which {
        0 => c.inserted.contains(&this),
        1 => c.updated.contains(&this),
        _ => c.deleted.contains(&this),
    }
}

fn mo_is_inserted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state_flag(m, this, 0);
    m.ret_bool(r);
}

fn mo_is_updated(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state_flag(m, this, 1);
    m.ret_bool(r);
}

fn mo_is_deleted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state_flag(m, this, 2);
    m.ret_bool(r);
}

fn mo_has_changes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state_flag(m, this, 0) || state_flag(m, this, 1) || state_flag(m, this, 2);
    m.ret_bool(r);
}

fn mo_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<Managed>(this) {
        let entity = d.entity;
        let values: Vec<Id> = d.values.drain().map(|(_, v)| v).collect();
        let id = std::mem::replace(&mut d.id, NIL);
        crate::foundation::util::release_all(m, &values);
        objc::release(m, entity);
        if let Some(i) = m.objc.host_mut::<ObjectId>(id) {
            i.object = NIL;
        }
        objc::release(m, id);
    }
    free_object(m, this);
}

fn mo_object_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((existing, entity)) = m.objc.host::<Managed>(this).map(|d| (d.id, d.entity)) else {
        m.crash("-[NSManagedObject objectID] on an object without an entity");
    };
    if existing != NIL {
        m.ret_u32(existing);
        return;
    }
    let cls = objc::class_named(m, "NSManagedObjectID");
    let id = alloc_object(m, cls);
    let entity = objc::retain(m, entity);
    m.fw.foundation.next_object_id += 1;
    let number = m.fw.foundation.next_object_id;
    m.objc.set_host(id, ObjectId { object: this, entity, number, permanent: false });
    if let Some(d) = m.objc.host_mut::<Managed>(this) {
        d.id = id;
    }
    m.ret_u32(id);
}

fn stored(m: &Machine, o: Id) -> bool {
    let ctx = m.objc.host::<Managed>(o).map(|d| d.context).unwrap_or(NIL);
    let coord = m.objc.host::<Context>(ctx).map(|c| c.coordinator).unwrap_or(NIL);
    m.objc.host::<Store>(coord).is_some_and(|s| s.objects.contains(&o))
}

fn oid(m: &mut Machine, id: Id) -> (Id, Id, u32, bool) {
    match m.objc.host::<ObjectId>(id) {
        Some(d) => (d.object, d.entity, d.number, d.permanent),
        None => m.crash("NSManagedObjectID that was not created by Core Data"),
    }
}

fn oid_entity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = oid(m, this).1;
    m.ret_u32(r);
}

fn oid_is_temporary(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (object, _, _, permanent) = oid(m, this);
    let r = !permanent && !(object != NIL && stored(m, object));
    m.ret_bool(r);
}

fn oid_uri(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (object, entity, number, permanent) = oid(m, this);
    let name = entity_name(m, entity);
    let s = if permanent || (object != NIL && stored(m, object)) { format!("x-coredata://appemulon-store/{name}/p{number}") } else { format!("x-coredata:///{name}/t{number}") };
    let s = new_autoreleased(m, &s);
    let r = msg_class(m, "NSURL", "URLWithString:", &[s]);
    m.ret_u32(r);
}

fn oid_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let url = msg(m, this, "URIRepresentation", &[]);
    let s = msg(m, url, "absoluteString", &[]);
    let text = format!("{} <{}>", if url == NIL { String::new() } else { to_rust(m, s) }, "NSManagedObjectID");
    let r = new_autoreleased(m, &text);
    m.ret_u32(r);
}

fn oid_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(e) = m.objc.host::<ObjectId>(this).map(|d| d.entity) {
        objc::release(m, e);
    }
    free_object(m, this);
}

fn ctx_object_with_id(m: &mut Machine) {
    let (_this, _sel, id): (Id, Sel, Id) = m.args();
    let (object, _, _, _) = oid(m, id);
    if object == NIL {
        m.crash("-[NSManagedObjectContext objectWithID:] for an object that no longer exists");
    }
    m.ret_u32(object);
}

fn ctx_existing_object_with_id(m: &mut Machine) {
    let (_this, _sel, id, err): (Id, Sel, Id, GuestPtr) = m.args();
    let (object, _, _, _) = oid(m, id);
    if object == NIL && err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 133000, "The object for this ID no longer exists.");
        m.mem_mut().write_u32(err, e);
    }
    m.ret_u32(object);
}

fn ctx_obtain_permanent_ids(m: &mut Machine) {
    let (_this, _sel, objects, _err): (Id, Sel, Id, GuestPtr) = m.args();
    let items = if objects == NIL { Vec::new() } else { super::array::items_of(m, objects) };
    for o in items {
        let id = msg(m, o, "objectID", &[]);
        if let Some(d) = m.objc.host_mut::<ObjectId>(id) {
            d.permanent = true;
        }
    }
    m.ret_bool(true);
}

fn c_entity_for_name(m: &mut Machine) {
    let (_cls, _sel, name, ctx): (Class, Sel, Id, Id) = m.args();
    let model = context_model(m, ctx);
    if model == NIL {
        objc::raise_exception(m, "NSInternalInconsistencyException", "+entityForName: could not locate an NSManagedObjectModel");
    }
    let n = to_rust(m, name);
    let r = model_entity(m, model, &n).unwrap_or(NIL);
    m.ret_u32(r);
}

fn c_insert_new(m: &mut Machine) {
    let (_cls, _sel, name, ctx): (Class, Sel, Id, Id) = m.args();
    let model = context_model(m, ctx);
    let n = to_rust(m, name);
    let Some(entity) = model_entity(m, model, &n) else {
        objc::raise_exception(m, "NSInternalInconsistencyException", &format!("+insertNewObjectForEntityForName: could not locate an entity named '{n}' in this model"));
    };
    let cls = class_for_entity(m, entity);
    let o = alloc_object(m, cls);
    let sel = objc::sel(m, "initWithEntity:insertIntoManagedObjectContext:");
    let o = objc::msg_send(m, o, sel, &[entity, ctx]).0;
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn psc_init(m: &mut Machine) {
    let (this, _sel, model): (Id, Sel, Id) = m.args();
    let model = objc::retain(m, model);
    m.objc.set_host(this, Store { model, url: NIL, kind: String::new(), objects: Vec::new() });
    m.ret_u32(this);
}

fn psc_model(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Store>(this).map(|s| s.model).unwrap_or(NIL);
    m.ret_u32(r);
}

fn store_path(m: &mut Machine, url: Id) -> Option<String> {
    if url == NIL {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    if p == NIL { None } else { Some(to_rust(m, p)) }
}

fn encode_value(m: &mut Machine, v: Id, ty: u32) -> Option<plist::Value> {
    if v == NIL {
        return None;
    }
    if ty == TRANSFORMABLE {
        let data = msg_class(m, "NSKeyedArchiver", "archivedDataWithRootObject:", &[v]);
        let bytes = super::data::bytes_of(m, data);
        let mut d = plist::Dictionary::new();
        d.insert("archived".into(), plist::Value::Data(bytes));
        return Some(plist::Value::Dictionary(d));
    }
    super::plist::to_plist(m, v)
}

fn decode_value(m: &mut Machine, v: &plist::Value, ty: u32) -> Id {
    if ty == TRANSFORMABLE {
        if let Some(b) = v.as_dictionary().and_then(|d| d.get("archived")).and_then(|x| x.as_data()) {
            let data = super::data::new_data_autoreleased(m, b);
            let o = msg_class(m, "NSKeyedUnarchiver", "unarchiveObjectWithData:", &[data]);
            return objc::retain(m, o);
        }
    }
    let o = super::plist::from_plist(m, v, false);
    if ty == BINARY_DATA || o == NIL {
        return o;
    }
    o
}

fn write_store(m: &mut Machine, coord: Id) {
    let Some((url, kind, objects)) = m.objc.host::<Store>(coord).map(|s| (s.url, s.kind.clone(), s.objects.clone())) else { return };
    if kind == "InMemory" {
        return;
    }
    let Some(path) = store_path(m, url) else { return };
    let mut entities: plist::Dictionary = plist::Dictionary::new();
    for o in objects {
        let Some((entity, values)) = m.objc.host::<Managed>(o).map(|d| (d.entity, d.values.clone())) else { continue };
        let ename = entity_name(m, entity);
        let mut rec = plist::Dictionary::new();
        for (name, ty) in attributes(m, entity) {
            if let Some(v) = values.get(&name) {
                if let Some(pv) = encode_value(m, *v, ty) {
                    rec.insert(name, pv);
                }
            }
        }
        if !entities.contains_key(&ename) {
            entities.insert(ename.clone(), plist::Value::Array(Vec::new()));
        }
        if let Some(plist::Value::Array(a)) = entities.get_mut(&ename) {
            a.push(plist::Value::Dictionary(rec));
        }
    }
    if let Some(hp) = m.fs.resolve(&path) {
        if plist::Value::Dictionary(entities).to_file_binary(&hp.host).is_err() {
            m.crash(&format!("Core Data could not write its store at {path}"));
        }
    }
}

fn load_store(m: &mut Machine, coord: Id, path: &str) {
    let Some(hp) = m.fs.resolve(path) else { return };
    let Ok(v) = plist::Value::from_file(&hp.host) else { return };
    let Some(d) = v.as_dictionary().cloned() else { return };
    let model = m.objc.host::<Store>(coord).map(|s| s.model).unwrap_or(NIL);
    for (ename, list) in d {
        let Some(entity) = model_entity(m, model, &ename) else { continue };
        ensure_accessors(m, entity);
        let attrs = attributes(m, entity);
        let cls = class_for_entity(m, entity);
        for rec in list.as_array().cloned().unwrap_or_default() {
            let Some(rec) = rec.as_dictionary() else { continue };
            let mut values = HashMap::new();
            for (name, ty) in &attrs {
                if let Some(pv) = rec.get(name) {
                    let o = decode_value(m, pv, *ty);
                    values.insert(name.clone(), o);
                }
            }
            let o = alloc_object(m, cls);
            let ent = objc::retain(m, entity);
            m.objc.set_host(o, Managed { entity: ent, context: NIL, values, id: NIL });
            if let Some(s) = m.objc.host_mut::<Store>(coord) {
                s.objects.push(o);
            }
        }
    }
}

fn psc_add_store(m: &mut Machine) {
    let (this, _sel, kind, _config, url, options, err): (Id, Sel, Id, Id, Id, Id, GuestPtr) = m.args();
    let k = if kind == NIL { String::new() } else { to_rust(m, kind) };
    if !matches!(k.as_str(), "SQLite" | "InMemory" | "Binary") {
        m.crash(&format!("Core Data persistent store type {k} is not implemented"));
    }
    if k != "InMemory" && url == NIL {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 134080, "The persistent store URL is missing.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_u32(NIL);
        return;
    }
    let url_r = objc::retain(m, url);
    if let Some(s) = m.objc.host_mut::<Store>(this) {
        s.url = url_r;
        s.kind = k.clone();
    }
    if k != "InMemory" {
        if let Some(p) = store_path(m, url) {
            load_store(m, this, &p);
        }
    }
    let cls = objc::class_named(m, "NSPersistentStore");
    let ps = alloc_object(m, cls);
    set_bag_obj(m, ps, "URL", url, true);
    set_bag_obj(m, ps, "type", kind, true);
    set_bag_obj(m, ps, "options", options, true);
    let r = autorelease(m, ps);
    m.ret_u32(r);
}

fn psc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((model, url, objects)) = m.objc.host::<Store>(this).map(|s| (s.model, s.url, s.objects.clone())) {
        crate::foundation::util::release_all(m, &objects);
        crate::foundation::util::release_all(m, &[model, url]);
    }
    free_object(m, this);
}

fn ctx_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, Context { kind: 0, queue: 0, coordinator: NIL, inserted: Vec::new(), updated: Vec::new(), deleted: Vec::new(), merge_policy: NIL });
    m.ret_u32(this);
}

fn ctx_init_type(m: &mut Machine) {
    let (this, _sel, kind): (Id, Sel, u32) = m.args();
    if kind > 2 {
        m.crash(&format!("NSManagedObjectContext concurrency type {kind} is invalid"));
    }
    let queue = if kind == 1 { crate::libc::dispatch::new_serial_queue(m, "NSManagedObjectContext private queue") } else { 0 };
    m.objc.set_host(this, Context { kind, queue, coordinator: NIL, inserted: Vec::new(), updated: Vec::new(), deleted: Vec::new(), merge_policy: NIL });
    m.ret_u32(this);
}

fn ctx(m: &mut Machine, this: Id) -> &mut Context {
    if m.objc.host::<Context>(this).is_none() {
        m.objc.set_host(this, Context { kind: 0, queue: 0, coordinator: NIL, inserted: Vec::new(), updated: Vec::new(), deleted: Vec::new(), merge_policy: NIL });
    }
    m.objc.host_mut::<Context>(this).expect("context")
}

fn ctx_set_coordinator(m: &mut Machine) {
    let (this, _sel, coord): (Id, Sel, Id) = m.args();
    let coord = objc::retain(m, coord);
    let old = std::mem::replace(&mut ctx(m, this).coordinator, coord);
    objc::release(m, old);
    let objects = m.objc.host::<Store>(coord).map(|s| s.objects.clone()).unwrap_or_default();
    for o in objects {
        if let Some(d) = m.objc.host_mut::<Managed>(o) {
            if d.context == NIL {
                d.context = this;
            }
        }
    }
}

fn ctx_coordinator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ctx(m, this).coordinator;
    m.ret_u32(r);
}

fn ctx_perform(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let (kind, queue) = {
        let c = ctx(m, this);
        (c.kind, c.queue)
    };
    if kind == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSManagedObjectContext performBlock:] can only be used with a queue-based concurrency type");
    }
    if kind == 1 {
        crate::libc::dispatch::async_block(m, queue, block);
    } else {
        crate::foundation::runloop::call_block_later(m, block, &[]);
    }
}

fn ctx_perform_and_wait(m: &mut Machine) {
    let (_this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let invoke = m.mem().read_u32(block + 12);
    m.call_guest(invoke, &[block]);
}

fn ctx_insert(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    if let Some(d) = m.objc.host_mut::<Managed>(o) {
        d.context = this;
    }
    let c = ctx(m, this);
    if !c.inserted.contains(&o) {
        c.inserted.push(o);
        objc::retain(m, o);
    }
}

fn ctx_delete(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let c = ctx(m, this);
    if let Some(i) = c.inserted.iter().position(|x| *x == o) {
        c.inserted.remove(i);
        objc::release(m, o);
        return;
    }
    c.updated.retain(|x| *x != o);
    if !c.deleted.contains(&o) {
        c.deleted.push(o);
    }
}

fn ctx_has_changes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = ctx(m, this);
    let r = !c.inserted.is_empty() || !c.updated.is_empty() || !c.deleted.is_empty();
    m.ret_bool(r);
}

fn set_of(m: &mut Machine, items: &[Id]) -> Id {
    let arr = super::array::new_array_autoreleased(m, items);
    msg_class(m, "NSSet", "setWithArray:", &[arr])
}

fn ctx_save(m: &mut Machine) {
    let (this, _sel, _err): (Id, Sel, GuestPtr) = m.args();
    let (coord, inserted, updated, deleted) = {
        let c = ctx(m, this);
        (c.coordinator, std::mem::take(&mut c.inserted), std::mem::take(&mut c.updated), std::mem::take(&mut c.deleted))
    };
    if inserted.is_empty() && updated.is_empty() && deleted.is_empty() {
        m.ret_bool(true);
        return;
    }
    if coord == NIL {
        m.crash("-[NSManagedObjectContext save:] without a persistent store coordinator");
    }
    if let Some(s) = m.objc.host_mut::<Store>(coord) {
        s.objects.retain(|o| !deleted.contains(o));
        s.objects.extend(inserted.iter().copied());
    }
    write_store(m, coord);
    let ins = set_of(m, &inserted);
    let upd = set_of(m, &updated);
    let del = set_of(m, &deleted);
    let k_ins = get_or_constant(m, "inserted");
    let k_upd = get_or_constant(m, "updated");
    let k_del = get_or_constant(m, "deleted");
    let info = super::dictionary::new_dict(m, &[(k_ins, ins), (k_upd, upd), (k_del, del)]);
    let name = get_or_constant(m, "NSManagedObjectContextDidSaveNotification");
    let note = super::notification::new_notification(m, name, this, info);
    objc::release(m, info);
    super::notification::post(m, note);
    super::fetched::context_saved(m, this, &updated);
    crate::foundation::util::release_all(m, &deleted);
    m.ret_bool(true);
}

fn ctx_fetch(m: &mut Machine) {
    let (this, _sel, req, _err): (Id, Sel, Id, GuestPtr) = m.args();
    let en = bag_obj(m, req, "entityName");
    let name = if en == NIL { String::new() } else { to_rust(m, en) };
    let (coord, inserted, deleted) = {
        let c = ctx(m, this);
        (c.coordinator, c.inserted.clone(), c.deleted.clone())
    };
    let stored = m.objc.host::<Store>(coord).map(|s| s.objects.clone()).unwrap_or_default();
    let mut out = Vec::new();
    for o in stored.into_iter().chain(inserted) {
        if deleted.contains(&o) || out.contains(&o) {
            continue;
        }
        let Some(e) = m.objc.host::<Managed>(o).map(|d| d.entity) else { continue };
        if entity_name(m, e) != name {
            continue;
        }
        out.push(o);
    }
    let pred = bag_obj(m, req, "predicate");
    if pred != NIL {
        let mut kept = Vec::new();
        for o in out {
            if msg(m, pred, "evaluateWithObject:", &[o]) & 0xff != 0 {
                kept.push(o);
            }
        }
        out = kept;
    }
    let mut arr = super::array::new_array_autoreleased(m, &out);
    let sds = bag_obj(m, req, "sortDescriptors");
    if sds != NIL {
        arr = msg(m, arr, "sortedArrayUsingDescriptors:", &[sds]);
    }
    let offset = bag_num(m, req, "fetchOffset", 0.0) as usize;
    let limit = bag_num(m, req, "fetchLimit", 0.0) as usize;
    if offset > 0 || limit > 0 {
        let items = super::array::items_of(m, arr);
        let end = if limit > 0 { (offset + limit).min(items.len()) } else { items.len() };
        let slice: Vec<Id> = items.get(offset.min(items.len())..end).map(|s| s.to_vec()).unwrap_or_default();
        arr = super::array::new_array_autoreleased(m, &slice);
    }
    m.ret_u32(arr);
}

fn ctx_count(m: &mut Machine) {
    let (this, _sel, req, err): (Id, Sel, Id, GuestPtr) = m.args();
    let sel = objc::sel(m, "executeFetchRequest:error:");
    let arr = objc::msg_send(m, this, sel, &[req, err]).0;
    let r = msg(m, arr, "count", &[]);
    m.ret_u32(r);
}

fn ctx_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host_mut::<Context>(this) {
        let mut all = std::mem::take(&mut c.inserted);
        all.push(c.coordinator);
        all.push(c.merge_policy);
        let queue = c.queue;
        crate::foundation::util::release_all(m, &all);
        if queue != 0 {
            crate::libc::dispatch::release_obj(m, queue);
        }
    }
    free_object(m, this);
}

fn fr_with_entity_name(m: &mut Machine) {
    let (cls, _sel, name): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    set_bag_obj(m, o, "entityName", name, true);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn fr_init_with_entity_name(m: &mut Machine) {
    let (this, _sel, name): (Id, Sel, Id) = m.args();
    set_bag_obj(m, this, "entityName", name, true);
    m.ret_u32(this);
}

fn fr_set_entity(m: &mut Machine) {
    let (this, _sel, entity): (Id, Sel, Id) = m.args();
    set_bag_obj(m, this, "entity", entity, false);
    let n = bag_obj(m, entity, "name");
    set_bag_obj(m, this, "entityName", n, true);
}

fn fr_entity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bag_obj(m, this, "entity");
    m.ret_u32(r);
}

fn string_const(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn k_sqlite_error_domain(m: &mut Machine) -> GuestPtr {
    string_const(m, "NSSQLiteErrorDomain")
}

fn k_migrate(m: &mut Machine) -> GuestPtr {
    string_const(m, "NSMigratePersistentStoresAutomaticallyOption")
}

fn k_infer_mapping(m: &mut Machine) -> GuestPtr {
    string_const(m, "NSInferMappingModelAutomaticallyOption")
}

fn k_sqlite(m: &mut Machine) -> GuestPtr {
    string_const(m, "SQLite")
}

fn k_in_memory(m: &mut Machine) -> GuestPtr {
    string_const(m, "InMemory")
}

fn k_binary(m: &mut Machine) -> GuestPtr {
    string_const(m, "Binary")
}

fn k_inserted(m: &mut Machine) -> GuestPtr {
    string_const(m, "inserted")
}

fn k_updated(m: &mut Machine) -> GuestPtr {
    string_const(m, "updated")
}

fn k_deleted(m: &mut Machine) -> GuestPtr {
    string_const(m, "deleted")
}

fn k_did_save(m: &mut Machine) -> GuestPtr {
    string_const(m, "NSManagedObjectContextDidSaveNotification")
}

fn mo_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let e = m.objc.host::<Managed>(this).map(|d| d.entity).unwrap_or(NIL);
    let name = if e == NIL { String::new() } else { entity_name(m, e) };
    let r = new_autoreleased(m, &format!("<NSManagedObject {this:#x} entity {name}>"));
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MergePolicy {
    kind: u32,
}

fn merge_policy(m: &mut Machine, kind: u32) -> Id {
    if let Some(p) = m.fw.foundation.merge_policies.get(&kind) {
        return *p;
    }
    let cls = objc::class_named(m, "NSMergePolicy");
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, MergePolicy { kind });
    m.fw.foundation.merge_policies.insert(kind, o);
    o
}

fn policy_cell(m: &mut Machine, kind: u32) -> GuestPtr {
    let o = merge_policy(m, kind);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn k_error_policy(m: &mut Machine) -> GuestPtr {
    policy_cell(m, 0)
}

fn k_store_trump_policy(m: &mut Machine) -> GuestPtr {
    policy_cell(m, 1)
}

fn k_object_trump_policy(m: &mut Machine) -> GuestPtr {
    policy_cell(m, 2)
}

fn k_overwrite_policy(m: &mut Machine) -> GuestPtr {
    policy_cell(m, 3)
}

fn k_rollback_policy(m: &mut Machine) -> GuestPtr {
    policy_cell(m, 4)
}

fn policy_init_type(m: &mut Machine) {
    let (this, _sel, kind): (Id, Sel, u32) = m.args();
    if kind > 4 {
        m.crash(&format!("NSMergePolicy type {kind} is invalid"));
    }
    m.objc.set_host(this, MergePolicy { kind });
    m.ret_u32(this);
}

fn policy_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<MergePolicy>(this).map(|p| p.kind).unwrap_or(0);
    m.ret_u32(r);
}

fn ctx_merge_policy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = ctx(m, this).merge_policy;
    let r = if p == NIL { merge_policy(m, 0) } else { p };
    m.ret_u32(r);
}

fn ctx_set_merge_policy(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    objc::retain(m, p);
    let old = std::mem::replace(&mut ctx(m, this).merge_policy, p);
    objc::release(m, old);
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSSQLiteStoreType", k_sqlite),
    ("_NSSQLiteErrorDomain", k_sqlite_error_domain),
    ("_NSMigratePersistentStoresAutomaticallyOption", k_migrate),
    ("_NSInferMappingModelAutomaticallyOption", k_infer_mapping),
    ("_NSInMemoryStoreType", k_in_memory),
    ("_NSBinaryStoreType", k_binary),
    ("_NSInsertedObjectsKey", k_inserted),
    ("_NSUpdatedObjectsKey", k_updated),
    ("_NSDeletedObjectsKey", k_deleted),
    ("_NSManagedObjectContextDidSaveNotification", k_did_save),
    ("_NSErrorMergePolicy", k_error_policy),
    ("_NSMergeByPropertyStoreTrumpMergePolicy", k_store_trump_policy),
    ("_NSMergeByPropertyObjectTrumpMergePolicy", k_object_trump_policy),
    ("_NSOverwriteMergePolicy", k_overwrite_policy),
    ("_NSRollbackMergePolicy", k_rollback_policy),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSMergePolicy",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("initWithMergeType:", policy_init_type), ("mergeType", policy_type)],
    },
    ClassTemplate {
        name: "NSPropertyDescription",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("name", p_name),
            ("setName:", p_set_name),
            ("isOptional", p_optional),
            ("setOptional:", p_set_optional),
            ("isTransient", p_transient),
            ("setTransient:", p_set_transient),
            ("isIndexed", p_indexed),
            ("setIndexed:", p_set_indexed),
            ("userInfo", p_user_info),
            ("setUserInfo:", p_set_user_info),
            ("copyWithZone:", copy_retain),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSAttributeDescription",
        superclass: Some("NSPropertyDescription"),
        class_methods: &[],
        instance_methods: &[
            ("attributeType", p_type),
            ("setAttributeType:", p_set_type),
            ("attributeValueClassName", p_value_class),
            ("setAttributeValueClassName:", p_set_value_class),
            ("defaultValue", p_default),
            ("setDefaultValue:", p_set_default),
            ("valueTransformerName", p_transformer),
            ("setValueTransformerName:", p_set_transformer),
        ],
    },
    ClassTemplate {
        name: "NSEntityDescription",
        superclass: Some("NSObject"),
        class_methods: &[("entityForName:inManagedObjectContext:", c_entity_for_name), ("insertNewObjectForEntityForName:inManagedObjectContext:", c_insert_new)],
        instance_methods: &[
            ("name", e_name),
            ("setName:", e_set_name),
            ("managedObjectClassName", e_class_name),
            ("setManagedObjectClassName:", e_set_class_name),
            ("versionHashModifier", e_hash_modifier),
            ("setVersionHashModifier:", e_set_hash_modifier),
            ("properties", e_properties),
            ("setProperties:", e_set_properties),
            ("attributesByName", e_attributes_by_name),
            ("propertiesByName", e_attributes_by_name),
            ("copyWithZone:", copy_retain),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSManagedObjectModel",
        superclass: Some("NSObject"),
        class_methods: &[("mergedModelFromBundles:", super::momodel::merged_model_from_bundles)],
        instance_methods: &[
            ("initWithContentsOfURL:", super::momodel::init_with_contents_of_url),
            ("initWithCoder:", super::momodel::init_with_coder),
            ("fetchRequestTemplatesByName", mm_templates),
            ("setFetchRequestTemplatesByName:", mm_set_templates),
            ("fetchRequestTemplateForName:", mm_template),
            ("entities", mm_entities),
            ("setEntities:", mm_set_entities),
            ("entitiesByName", mm_entities_by_name),
            ("versionIdentifiers", mm_versions),
            ("setVersionIdentifiers:", mm_set_versions),
            ("copyWithZone:", copy_retain),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSPersistentStore",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("URL", ps_url), ("setURL:", ps_set_url), ("type", ps_type), ("setType:", ps_set_type), ("options", ps_options), ("setOptions:", ps_set_options), ("dealloc", bag_dealloc)],
    },
    ClassTemplate {
        name: "NSPersistentStoreCoordinator",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithManagedObjectModel:", psc_init),
            ("managedObjectModel", psc_model),
            ("addPersistentStoreWithType:configuration:URL:options:error:", psc_add_store),
            ("dealloc", psc_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSManagedObjectContext",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", ctx_init),
            ("initWithConcurrencyType:", ctx_init_type),
            ("persistentStoreCoordinator", ctx_coordinator),
            ("setPersistentStoreCoordinator:", ctx_set_coordinator),
            ("mergePolicy", ctx_merge_policy),
            ("setMergePolicy:", ctx_set_merge_policy),
            ("performBlock:", ctx_perform),
            ("performBlockAndWait:", ctx_perform_and_wait),
            ("insertObject:", ctx_insert),
            ("deleteObject:", ctx_delete),
            ("hasChanges", ctx_has_changes),
            ("save:", ctx_save),
            ("executeFetchRequest:error:", ctx_fetch),
            ("objectWithID:", ctx_object_with_id),
            ("existingObjectWithID:error:", ctx_existing_object_with_id),
            ("obtainPermanentIDsForObjects:error:", ctx_obtain_permanent_ids),
            ("countForFetchRequest:error:", ctx_count),
            ("dealloc", ctx_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSFetchRequest",
        superclass: Some("NSObject"),
        class_methods: &[("fetchRequestWithEntityName:", fr_with_entity_name)],
        instance_methods: &[
            ("initWithEntityName:", fr_init_with_entity_name),
            ("entityName", fr_entity_name),
            ("entity", fr_entity),
            ("setEntity:", fr_set_entity),
            ("predicate", fr_predicate),
            ("setPredicate:", fr_set_predicate),
            ("sortDescriptors", fr_sort),
            ("setSortDescriptors:", fr_set_sort),
            ("fetchLimit", fr_limit),
            ("setFetchLimit:", fr_set_limit),
            ("fetchOffset", fr_offset),
            ("setFetchOffset:", fr_set_offset),
            ("returnsObjectsAsFaults", fr_faults),
            ("setReturnsObjectsAsFaults:", fr_set_faults),
            ("fetchBatchSize", fr_batch),
            ("setFetchBatchSize:", fr_set_batch),
            ("setEntityName:", fr_set_entity_name),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSManagedObjectID",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("entity", oid_entity),
            ("isTemporaryID", oid_is_temporary),
            ("URIRepresentation", oid_uri),
            ("description", oid_description),
            ("copyWithZone:", copy_retain),
            ("dealloc", oid_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSManagedObject",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithEntity:insertIntoManagedObjectContext:", mo_init),
            ("entity", mo_entity),
            ("managedObjectContext", mo_context),
            ("objectID", mo_object_id),
            ("valueForKey:", mo_value_for_key),
            ("setValue:forKey:", mo_set_value_for_key),
            ("primitiveValueForKey:", mo_primitive_value),
            ("setPrimitiveValue:forKey:", mo_set_primitive_value),
            ("isInserted", mo_is_inserted),
            ("isUpdated", mo_is_updated),
            ("isDeleted", mo_is_deleted),
            ("hasChanges", mo_has_changes),
            ("description", mo_description),
            ("dealloc", mo_dealloc),
        ],
    },
];


#[cfg(test)]
mod object_id_tests {
    use crate::testbench::Bench;

    #[test]
    fn object_ids_become_permanent_on_save_and_find_their_object() {
        let mut b = Bench::new();
        let entity = b.class_msg("NSEntityDescription", "alloc", &[]);
        let entity = b.msg(entity, "init", &[]);
        let name = b.string("Car");
        b.msg(entity, "setName:", &[name]);
        let model = b.class_msg("NSManagedObjectModel", "alloc", &[]);
        let model = b.msg(model, "init", &[]);
        let ents = b.class_msg("NSArray", "arrayWithObject:", &[entity]);
        b.msg(model, "setEntities:", &[ents]);
        let psc = b.class_msg("NSPersistentStoreCoordinator", "alloc", &[]);
        let psc = b.msg(psc, "initWithManagedObjectModel:", &[model]);
        let kind = b.string("InMemory");
        let store = b.msg(psc, "addPersistentStoreWithType:configuration:URL:options:error:", &[kind, 0, 0, 0, 0]);
        assert_ne!(store, 0);
        let ctx = b.class_msg("NSManagedObjectContext", "alloc", &[]);
        let ctx = b.msg(ctx, "init", &[]);
        b.msg(ctx, "setPersistentStoreCoordinator:", &[psc]);
        let car = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[name, ctx]);
        let id = b.msg(car, "objectID", &[]);
        assert_eq!(b.msg(car, "objectID", &[]), id);
        assert_eq!(b.msg(id, "isTemporaryID", &[]) & 0xff, 1);
        assert_eq!(b.msg(ctx, "objectWithID:", &[id]), car);
        assert_eq!(b.msg(ctx, "save:", &[0]) & 0xff, 1);
        assert_eq!(b.msg(id, "isTemporaryID", &[]) & 0xff, 0);
        let url = b.msg(id, "URIRepresentation", &[]);
        let s = b.msg(url, "absoluteString", &[]);
        let s = b.to_string(s).unwrap();
        assert!(s.starts_with("x-coredata://") && s.contains("/Car/p"), "{s}");
        let err = b.alloc(4);
        assert_eq!(b.msg(ctx, "existingObjectWithID:error:", &[id, err]), car);
    }
}
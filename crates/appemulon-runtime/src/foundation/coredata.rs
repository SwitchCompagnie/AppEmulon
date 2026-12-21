use super::coredata_relationship as rel;
use super::string::{get_or_constant, new_autoreleased, to_rust};
use crate::dyld::host_fn_trampoline;
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const TRANSFORMABLE: u32 = 1800;
const BINARY_DATA: u32 = 1000;
pub(super) const STORE_ID: &str = "$id";
pub(super) const STORE_LINKS: &str = "$relationships";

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

pub(super) fn bag_obj(m: &Machine, o: Id, k: &str) -> Id {
    m.objc.host::<Bag>(o).and_then(|b| b.objs.iter().find(|(x, _)| x == k).map(|(_, v)| *v)).unwrap_or(NIL)
}

pub(super) fn bag_num(m: &Machine, o: Id, k: &str, def: f64) -> f64 {
    m.objc.host::<Bag>(o).and_then(|b| b.nums.iter().find(|(x, _)| x == k).map(|(_, v)| *v)).unwrap_or(def)
}

pub(super) fn set_bag_obj(m: &mut Machine, o: Id, k: &str, v: Id, copy: bool) {
    let v = if v == NIL { NIL } else if copy { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
    let b = bag(m, o);
    let old = b.objs.iter().position(|(x, _)| x == k).map(|i| b.objs.remove(i).1);
    b.objs.push((k.to_string(), v));
    if let Some(old) = old {
        objc::release(m, old);
    }
}

pub(super) fn set_bag_num(m: &mut Machine, o: Id, k: &str, v: f64) {
    let b = bag(m, o);
    b.nums.retain(|(x, _)| x != k);
    b.nums.push((k.to_string(), v));
}

pub(super) fn bag_dealloc(m: &mut Machine) {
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
num_prop!(e_abstract, e_set_abstract, "abstract", 0);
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
num_prop!(fr_includes_values, fr_set_includes_values, "includesPropertyValues", 1);
num_prop!(fr_includes_pending, fr_set_includes_pending, "includesPendingChanges", 1);
num_prop!(fr_includes_sub, fr_set_includes_sub, "includesSubentities", 1);
num_prop!(fr_result_type, fr_set_result_type, "resultType", 0);
obj_prop!(fr_props_to_fetch, fr_set_props_to_fetch, "propertiesToFetch", true);
num_prop!(p_external_record, p_set_external_record, "storedInExternalRecord", 0);
num_prop!(p_external_binary, p_set_external_binary, "allowsExternalBinaryDataStorage", 0);
obj_prop!(ps_url, ps_set_url, "URL", true);
obj_prop!(ps_type, ps_set_type, "type", true);
obj_prop!(ps_options, ps_set_options, "options", true);
obj_prop!(r_destination, r_set_destination, "destinationEntity", false);
obj_prop!(r_inverse, r_set_inverse, "inverseRelationship", false);
obj_prop!(r_destination_name, r_set_destination_name, "destinationEntityName", true);
obj_prop!(r_inverse_name, r_set_inverse_name, "inverseName", true);
num_prop!(r_min, r_set_min, "minCount", 0);
num_prop!(r_max, r_set_max, "maxCount", 1);
num_prop!(r_rule, r_set_rule, "deleteRule", 1);
num_prop!(r_ordered, r_set_ordered, "ordered", 0);

fn r_to_many(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bag_num(m, this, "maxCount", 1.0) as u32 != 1;
    m.ret_bool(r);
}

fn attributes(m: &mut Machine, entity: Id) -> Vec<(String, u32)> {
    let props = bag_obj(m, entity, "properties");
    if props == NIL {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in super::array::items_of(m, props) {
        let n = bag_obj(m, p, "name");
        if n == NIL || rel::is_relationship(m, p) {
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

fn by_name(m: &mut Machine, entity: Id, which: Option<bool>) -> Id {
    let props = bag_obj(m, entity, "properties");
    let items = if props == NIL { Vec::new() } else { super::array::items_of(m, props) };
    let mut pairs = Vec::new();
    for p in items {
        let n = bag_obj(m, p, "name");
        if n != NIL && which.is_none_or(|w| rel::is_relationship(m, p) == w) {
            pairs.push((n, p));
        }
    }
    let d = super::dictionary::new_dict(m, &pairs);
    autorelease(m, d)
}

fn e_attributes_by_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = by_name(m, this, Some(false));
    m.ret_u32(r);
}

fn e_relationships_by_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = by_name(m, this, Some(true));
    m.ret_u32(r);
}

fn e_properties_by_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = by_name(m, this, None);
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
    #[serde(default)]
    stores: Vec<Id>,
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
    #[serde(default)]
    undo: Id,
    #[serde(default)]
    parent: Id,
}

impl Context {
    fn new(kind: u32, queue: GuestPtr) -> Self {
        Context { kind, queue, coordinator: NIL, inserted: Vec::new(), updated: Vec::new(), deleted: Vec::new(), merge_policy: NIL, undo: NIL, parent: NIL }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    values: HashMap<String, Id>,
    many: HashMap<String, Vec<Id>>,
}

impl Snapshot {
    fn ids(&self) -> Vec<Id> {
        self.values.values().copied().chain(self.many.values().flatten().copied()).collect()
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Managed {
    pub(super) entity: Id,
    context: Id,
    pub(super) values: HashMap<String, Id>,
    #[serde(default)]
    id: Id,
    #[serde(default)]
    pub(super) many: HashMap<String, Vec<Id>>,
    #[serde(default)]
    pub(super) rev: u32,
    #[serde(default)]
    committed: Option<Snapshot>,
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
    let coord = root_coordinator(m, ctx);
    m.objc.host::<Store>(coord).map(|s| s.model).unwrap_or(NIL)
}

fn get_key(m: &mut Machine, this: Id, key: &str) -> Id {
    match rel::rel_for(m, this, key) {
        Some(r) => rel::get_relationship(m, this, &r),
        None => m.objc.host::<Managed>(this).and_then(|d| d.values.get(key).copied()).unwrap_or(NIL),
    }
}

fn mo_get(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let key = objc::sel_name(m, sel);
    let r = get_key(m, this, &key);
    m.ret_u32(r);
}

pub(super) fn touch(m: &mut Machine, this: Id) {
    let ctx = m.objc.host::<Managed>(this).map(|d| d.context).unwrap_or(NIL);
    if let Some(c) = m.objc.host_mut::<Context>(ctx) {
        if !c.inserted.contains(&this) && !c.updated.contains(&this) && !c.deleted.contains(&this) {
            c.updated.push(this);
        }
    }
}

pub(super) fn is_deleted_in(m: &Machine, ctx: Id, o: Id) -> bool {
    m.objc.host::<Context>(ctx).is_some_and(|c| c.deleted.contains(&o))
}

fn set_value(m: &mut Machine, this: Id, key: &str, v: Id) {
    if let Some(r) = rel::rel_for(m, this, key) {
        rel::set_relationship(m, this, &r, v);
        return;
    }
    let v = objc::retain(m, v);
    let old = match m.objc.host_mut::<Managed>(this) {
        Some(d) => d.values.insert(key.to_string(), v),
        None => m.crash("Core Data attribute setter on an object without an entity"),
    };
    if let Some(o) = old {
        objc::release(m, o);
    }
    touch(m, this);
}

fn lower_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn accessor_key(m: &mut Machine, this: Id, base: &str) -> String {
    let lower = lower_first(base);
    if rel::rel_for(m, this, &lower).is_some() || is_attribute(m, this, &lower) { lower } else { base.to_string() }
}

fn mo_set(m: &mut Machine) {
    let (this, sel, v): (Id, Sel, Id) = m.args();
    let name = objc::sel_name(m, sel);
    let base = name.strip_prefix("set").and_then(|s| s.strip_suffix(':')).unwrap_or(&name);
    let key = accessor_key(m, this, base);
    set_value(m, this, &key, v);
}

fn many_accessor(m: &mut Machine, add: bool) {
    let (this, sel, arg): (Id, Sel, Id) = m.args();
    let name = objc::sel_name(m, sel);
    let rest = name.strip_prefix(if add { "add" } else { "remove" }).unwrap_or(&name);
    let (base, single) = match rest.strip_suffix("Object:") {
        Some(b) => (b, true),
        None => (rest.strip_suffix(':').unwrap_or(rest), false),
    };
    let key = accessor_key(m, this, base);
    let items = if single { vec![arg] } else { rel::collection_items(m, arg) };
    if add {
        rel::add_objects(m, this, &key, &items);
    } else {
        rel::remove_objects(m, this, &key, &items);
    }
}

fn mo_add_many(m: &mut Machine) {
    many_accessor(m, true);
}

fn mo_remove_many(m: &mut Machine) {
    many_accessor(m, false);
}

fn upper_first(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

pub fn model_accessor_names(name: &str, many: bool) -> Vec<String> {
    let upper = upper_first(name);
    let mut out = vec![name.to_string(), format!("set{upper}:"), format!("primitive{upper}"), format!("setPrimitive{upper}:")];
    if many {
        out.extend([format!("add{upper}Object:"), format!("remove{upper}Object:"), format!("add{upper}:"), format!("remove{upper}:")]);
    }
    out
}

fn accessor_imps(m: &mut Machine) -> [GuestPtr; 6] {
    if let Some(imps) = m.fw.foundation.core_data_accessors {
        return imps;
    }
    let imps = [
        host_fn_trampoline(m, "<Core Data attribute getter>", mo_get),
        host_fn_trampoline(m, "<Core Data attribute setter>", mo_set),
        host_fn_trampoline(m, "<Core Data relationship adder>", mo_add_many),
        host_fn_trampoline(m, "<Core Data relationship remover>", mo_remove_many),
        host_fn_trampoline(m, "<Core Data primitive getter>", mo_primitive_get),
        host_fn_trampoline(m, "<Core Data primitive setter>", mo_primitive_set),
    ];
    m.fw.foundation.core_data_accessors = Some(imps);
    imps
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
    let [getter, setter, adder, remover, primitive_getter, primitive_setter] = accessor_imps(m);
    let mut names: Vec<(String, bool)> = attributes(m, entity).into_iter().map(|(n, _)| (n, false)).collect();
    names.extend(rel::relationships(m, entity).into_iter().map(|r| (r.name, r.many)));
    for (name, many) in names {
        if name.is_empty() {
            continue;
        }
        let imps = [getter, setter, primitive_getter, primitive_setter, adder, remover, adder, remover];
        for (sel_name, imp) in model_accessor_names(&name, many).into_iter().zip(imps) {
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

fn alloc_with_entity(m: &mut Machine, cls: Class, entity: Id) -> Id {
    let o = alloc_object(m, cls);
    if entity != NIL {
        let entity = objc::retain(m, entity);
        m.objc.set_host(o, Managed { entity, context: NIL, values: HashMap::new(), id: NIL, many: HashMap::new(), rev: 0, committed: None });
    }
    o
}

fn c_alloc_with_entity(m: &mut Machine) {
    let (cls, _sel, entity): (Class, Sel, Id) = m.args();
    if entity != NIL {
        ensure_accessors(m, entity);
    }
    let o = alloc_with_entity(m, cls, entity);
    m.ret_u32(o);
}

fn c_alloc_batch(m: &mut Machine) {
    let (cls, _sel, buf, entity, count): (Class, Sel, GuestPtr, Id, u32) = m.args();
    if buf == 0 {
        m.ret_u32(0);
        return;
    }
    if entity != NIL && count > 0 {
        ensure_accessors(m, entity);
    }
    for i in 0..count {
        let o = alloc_with_entity(m, cls, entity);
        m.mem_mut().write_u32(buf + i * 4, o);
    }
    m.ret_u32(count);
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
    if let Some(old) = m.objc.host::<Managed>(this).map(|d| d.entity) {
        objc::release(m, old);
    }
    m.objc.set_host(this, Managed { entity, context: ctx, values, id: NIL, many: HashMap::new(), rev: 0, committed: None });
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

fn is_property(m: &mut Machine, this: Id, key: &str) -> bool {
    is_attribute(m, this, key) || rel::rel_for(m, this, key).is_some()
}

fn mo_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = if is_property(m, this, &k) { get_key(m, this, &k) } else { super_call(m, this, "valueForKey:", &[key]) };
    m.ret_u32(r);
}

fn mo_set_value_for_key(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    if is_property(m, this, &k) {
        set_value(m, this, &k, v);
    } else {
        super_call(m, this, "setValue:forKey:", &[v, key]);
    }
}

fn mutable_collection(m: &mut Machine, this: Id, key: Id, sel: &str) -> Id {
    let k = to_rust(m, key);
    match rel::rel_for(m, this, &k) {
        Some(r) if r.many => rel::new_proxy(m, this, &k),
        _ => objc::raise_exception(m, "NSUnknownKeyException", &format!("-[NSManagedObject {sel}]: {k} is not a to-many relationship of this entity")),
    }
}

fn mo_mutable_set(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = mutable_collection(m, this, key, "mutableSetValueForKey:");
    m.ret_u32(r);
}

fn mo_mutable_ordered_set(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = mutable_collection(m, this, key, "mutableOrderedSetValueForKey:");
    m.ret_u32(r);
}

fn mo_primitive_value(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = get_key(m, this, &k);
    m.ret_u32(r);
}

fn set_primitive(m: &mut Machine, this: Id, k: String, v: Id) {
    if rel::rel_for(m, this, &k).is_some_and(|r| r.many) {
        let items = if v == NIL { Vec::new() } else { rel::collection_items(m, v) };
        for i in &items {
            objc::retain(m, *i);
        }
        let old = m.objc.host_mut::<Managed>(this).and_then(|d| d.many.insert(k, items)).unwrap_or_default();
        super::util::release_all(m, &old);
        return;
    }
    let v = objc::retain(m, v);
    let old = m.objc.host_mut::<Managed>(this).and_then(|d| d.values.insert(k, v));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn mo_set_primitive_value(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    set_primitive(m, this, k, v);
}

fn property_for_suffix(m: &mut Machine, this: Id, suffix: &str) -> String {
    let Some(e) = m.objc.host::<Managed>(this).map(|d| d.entity) else { m.crash("Core Data primitive accessor on an object without an entity") };
    let mut names: Vec<String> = attributes(m, e).into_iter().map(|(n, _)| n).collect();
    names.extend(rel::relationships(m, e).into_iter().map(|r| r.name));
    match names.into_iter().find(|n| upper_first(n) == suffix) {
        Some(n) => n,
        None => m.crash(&format!("Core Data entity has no property for primitive{suffix}")),
    }
}

fn mo_primitive_get(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let name = objc::sel_name(m, sel);
    let key = property_for_suffix(m, this, name.trim_start_matches("primitive"));
    let r = get_key(m, this, &key);
    m.ret_u32(r);
}

fn mo_primitive_set(m: &mut Machine) {
    let (this, sel, v): (Id, Sel, Id) = m.args();
    let name = objc::sel_name(m, sel);
    let suffix = name.trim_start_matches("setPrimitive").trim_end_matches(':');
    let key = property_for_suffix(m, this, suffix);
    set_primitive(m, this, key, v);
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
        let mut values: Vec<Id> = d.values.drain().map(|(_, v)| v).collect();
        values.extend(d.many.drain().flat_map(|(_, v)| v));
        if let Some(snap) = d.committed.take() {
            values.extend(snap.ids());
        }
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
    let coord = root_coordinator(m, ctx);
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
    m.objc.set_host(this, Store { model, url: NIL, kind: String::new(), objects: Vec::new(), stores: Vec::new() });
    m.ret_u32(this);
}

fn psc_model(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Store>(this).map(|s| s.model).unwrap_or(NIL);
    m.ret_u32(r);
}

pub(super) fn store_path(m: &mut Machine, url: Id) -> Option<String> {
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
    for (index, o) in objects.iter().copied().enumerate() {
        let Some((entity, values)) = m.objc.host::<Managed>(o).map(|d| (d.entity, d.values.clone())) else { continue };
        let ename = entity_name(m, entity);
        let mut rec = plist::Dictionary::new();
        rec.insert(STORE_ID.into(), plist::Value::Integer((index as i64).into()));
        if let Some(links) = rel::encode_links(m, o, &objects) {
            rec.insert(STORE_LINKS.into(), links);
        }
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
    let mut by_id = HashMap::new();
    let mut pending = Vec::new();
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
            let o = alloc_with_entity(m, cls, entity);
            if let Some(d) = m.objc.host_mut::<Managed>(o) {
                d.values = values;
            }
            if let Some(s) = m.objc.host_mut::<Store>(coord) {
                s.objects.push(o);
            }
            if let Some(id) = rec.get(STORE_ID).and_then(|v| v.as_signed_integer()) {
                by_id.insert(id, o);
            }
            if let Some(links) = rec.get(STORE_LINKS).and_then(|v| v.as_dictionary()) {
                pending.push((o, links.clone()));
            }
        }
    }
    for (o, links) in pending {
        rel::decode_links(m, o, &links, &by_id);
    }
    for o in by_id.into_values() {
        take_snapshot(m, o);
    }
}

fn take_snapshot(m: &mut Machine, o: Id) {
    let Some(d) = m.objc.host_mut::<Managed>(o) else { return };
    let snap = Snapshot { values: d.values.clone(), many: d.many.clone() };
    let old = d.committed.replace(snap.clone());
    crate::foundation::util::retain_all(m, &snap.ids());
    if let Some(old) = old {
        crate::foundation::util::release_all(m, &old.ids());
    }
}

fn restore_snapshot(m: &mut Machine, o: Id) -> bool {
    let Some(snap) = m.objc.host::<Managed>(o).and_then(|d| d.committed.clone()) else { return false };
    crate::foundation::util::retain_all(m, &snap.ids());
    let Some(d) = m.objc.host_mut::<Managed>(o) else { return false };
    let old_values = std::mem::replace(&mut d.values, snap.values);
    let old_many = std::mem::replace(&mut d.many, snap.many);
    d.rev = d.rev.wrapping_add(1);
    let old: Vec<Id> = old_values.into_values().chain(old_many.into_values().flatten()).collect();
    crate::foundation::util::release_all(m, &old);
    true
}

fn psc_stores(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let stores = m.objc.host::<Store>(this).map(|s| s.stores.clone()).unwrap_or_default();
    let r = super::array::new_array_autoreleased(m, &stores);
    m.ret_u32(r);
}

fn psc_store_for_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let stores = m.objc.host::<Store>(this).map(|s| s.stores.clone()).unwrap_or_default();
    let mut r = NIL;
    for ps in stores {
        let u = bag_obj(m, ps, "URL");
        if u != NIL && url != NIL && msg(m, u, "isEqual:", &[url]) & 0xff != 0 {
            r = ps;
            break;
        }
    }
    m.ret_u32(r);
}

fn psc_remove_store(m: &mut Machine) {
    let (this, _sel, store, err): (Id, Sel, Id, GuestPtr) = m.args();
    let found = m.objc.host_mut::<Store>(this).and_then(|s| s.stores.iter().position(|x| *x == store).map(|i| s.stores.remove(i)));
    let Some(ps) = found else {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 134070, "The persistent store is not managed by this coordinator.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    };
    let emptied = m.objc.host::<Store>(this).is_some_and(|s| s.stores.is_empty());
    if emptied {
        let (url, objects) = match m.objc.host_mut::<Store>(this) {
            Some(s) => {
                s.kind.clear();
                (std::mem::replace(&mut s.url, NIL), std::mem::take(&mut s.objects))
            }
            None => (NIL, Vec::new()),
        };
        crate::foundation::util::release_all(m, &objects);
        objc::release(m, url);
    }
    objc::autorelease(m, ps);
    m.ret_bool(true);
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
    if let Some(s) = m.objc.host_mut::<Store>(this) {
        s.stores.push(ps);
    }
    m.ret_u32(ps);
}

fn psc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((model, url, objects, stores)) = m.objc.host::<Store>(this).map(|s| (s.model, s.url, s.objects.clone(), s.stores.clone())) {
        crate::foundation::util::release_all(m, &objects);
        crate::foundation::util::release_all(m, &stores);
        crate::foundation::util::release_all(m, &[model, url]);
    }
    free_object(m, this);
}

fn ctx_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, Context::new(0, 0));
    m.ret_u32(this);
}

fn ctx_init_type(m: &mut Machine) {
    let (this, _sel, kind): (Id, Sel, u32) = m.args();
    if kind > 2 {
        m.crash(&format!("NSManagedObjectContext concurrency type {kind} is invalid"));
    }
    let queue = if kind == 1 { crate::libc::dispatch::new_serial_queue(m, "NSManagedObjectContext private queue") } else { 0 };
    m.objc.set_host(this, Context::new(kind, queue));
    m.ret_u32(this);
}

fn ctx(m: &mut Machine, this: Id) -> &mut Context {
    if m.objc.host::<Context>(this).is_none() {
        m.objc.set_host(this, Context::new(0, 0));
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
    let r = root_coordinator(m, this);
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
    if ctx(m, this).deleted.contains(&o) {
        return;
    }
    ctx(m, this).deleted.push(o);
    rel::on_delete(m, this, o);
    let c = ctx(m, this);
    c.updated.retain(|x| *x != o);
    if let Some(i) = c.inserted.iter().position(|x| *x == o) {
        c.inserted.remove(i);
        c.deleted.retain(|x| *x != o);
        autorelease(m, o);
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

fn ctx_chain(m: &Machine, this: Id) -> Vec<Id> {
    let mut out = Vec::new();
    let mut c = this;
    while c != NIL && !out.contains(&c) {
        out.push(c);
        c = m.objc.host::<Context>(c).map(|x| x.parent).unwrap_or(NIL);
    }
    out
}

fn root_coordinator(m: &Machine, this: Id) -> Id {
    ctx_chain(m, this).into_iter().map(|c| m.objc.host::<Context>(c).map(|x| x.coordinator).unwrap_or(NIL)).find(|c| *c != NIL).unwrap_or(NIL)
}

fn push_to_parent(m: &mut Machine, parent: Id, inserted: Vec<Id>, updated: Vec<Id>, deleted: Vec<Id>) {
    for o in inserted {
        let p = ctx(m, parent);
        if p.inserted.contains(&o) {
            objc::release(m, o);
        } else {
            p.inserted.push(o);
        }
    }
    for o in updated {
        let p = ctx(m, parent);
        if !p.inserted.contains(&o) && !p.updated.contains(&o) && !p.deleted.contains(&o) {
            p.updated.push(o);
        }
    }
    for o in deleted {
        let p = ctx(m, parent);
        p.updated.retain(|x| *x != o);
        if let Some(i) = p.inserted.iter().position(|x| *x == o) {
            p.inserted.remove(i);
            autorelease(m, o);
        } else if !p.deleted.contains(&o) {
            p.deleted.push(o);
        }
    }
}

fn ctx_save(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    let pending = ctx(m, this).deleted.clone();
    if let Some(name) = rel::denied(m, &pending) {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 1600, &format!("The {name} relationship has a deny delete rule and still has destination objects."));
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
        return;
    }
    let (parent, coord, inserted, updated, deleted) = {
        let c = ctx(m, this);
        (c.parent, c.coordinator, std::mem::take(&mut c.inserted), std::mem::take(&mut c.updated), std::mem::take(&mut c.deleted))
    };
    if inserted.is_empty() && updated.is_empty() && deleted.is_empty() {
        m.ret_bool(true);
        return;
    }
    let ins = set_of(m, &inserted);
    let upd = set_of(m, &updated);
    let del = set_of(m, &deleted);
    if parent != NIL {
        push_to_parent(m, parent, inserted, updated.clone(), deleted);
    } else {
        if coord == NIL {
            m.crash("-[NSManagedObjectContext save:] without a persistent store coordinator");
        }
        if let Some(s) = m.objc.host_mut::<Store>(coord) {
            s.objects.retain(|o| !deleted.contains(o));
            s.objects.extend(inserted.iter().copied());
        }
        write_store(m, coord);
        for o in inserted.iter().chain(updated.iter()) {
            take_snapshot(m, *o);
        }
        crate::foundation::util::release_all(m, &deleted);
    }
    let k_ins = get_or_constant(m, "inserted");
    let k_upd = get_or_constant(m, "updated");
    let k_del = get_or_constant(m, "deleted");
    let info = super::dictionary::new_dict(m, &[(k_ins, ins), (k_upd, upd), (k_del, del)]);
    let name = get_or_constant(m, "NSManagedObjectContextDidSaveNotification");
    let note = super::notification::new_notification(m, name, this, info);
    objc::release(m, info);
    super::notification::post(m, note);
    super::fetched::context_saved(m, this, &updated);
    m.ret_bool(true);
}

fn fetch_objects(m: &mut Machine, this: Id, req: Id, pending: bool) -> Vec<Id> {
    let en = bag_obj(m, req, "entityName");
    let name = if en == NIL { String::new() } else { to_rust(m, en) };
    let chain = ctx_chain(m, this);
    let coord = root_coordinator(m, this);
    let mut inserted = Vec::new();
    let mut deleted = Vec::new();
    if pending {
        for c in &chain {
            if let Some(x) = m.objc.host::<Context>(*c) {
                inserted.extend(x.inserted.iter().copied());
                deleted.extend(x.deleted.iter().copied());
            }
        }
    }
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
    let sds = bag_obj(m, req, "sortDescriptors");
    if sds != NIL {
        let arr = super::array::new_array_autoreleased(m, &out);
        let sorted = msg(m, arr, "sortedArrayUsingDescriptors:", &[sds]);
        out = super::array::items_of(m, sorted);
    }
    let offset = bag_num(m, req, "fetchOffset", 0.0) as usize;
    let limit = bag_num(m, req, "fetchLimit", 0.0) as usize;
    if offset > 0 || limit > 0 {
        let end = if limit > 0 { (offset + limit).min(out.len()) } else { out.len() };
        out = out.get(offset.min(out.len())..end).map(|s| s.to_vec()).unwrap_or_default();
    }
    out
}

const RESULT_OBJECTS: u32 = 0;
const RESULT_IDS: u32 = 1;
const RESULT_DICTIONARIES: u32 = 2;
const RESULT_COUNT: u32 = 4;

fn fetched_property_names(m: &mut Machine, req: Id, entity: Id) -> Vec<String> {
    let props = bag_obj(m, req, "propertiesToFetch");
    if props == NIL {
        return attributes(m, entity).into_iter().map(|(n, _)| n).collect();
    }
    let mut names = Vec::new();
    for p in super::array::items_of(m, props) {
        let n = if objc::is_kind_of(m, p, "NSString") { p } else { bag_obj(m, p, "name") };
        if n != NIL {
            names.push(to_rust(m, n));
        }
    }
    names
}

fn result_dictionary(m: &mut Machine, req: Id, o: Id) -> Id {
    let Some((entity, current, snap)) = m.objc.host::<Managed>(o).map(|d| (d.entity, d.values.clone(), d.committed.clone())) else { return NIL };
    let values = snap.map(|s| s.values).unwrap_or(current);
    let mut pairs = Vec::new();
    for name in fetched_property_names(m, req, entity) {
        let Some(v) = values.get(&name).copied().filter(|v| *v != NIL) else { continue };
        let v = if m.objc.host::<Managed>(v).is_some() { msg(m, v, "objectID", &[]) } else { v };
        let k = new_autoreleased(m, &name);
        pairs.push((k, v));
    }
    let d = super::dictionary::new_dict(m, &pairs);
    autorelease(m, d)
}

fn ctx_fetch(m: &mut Machine) {
    let (this, _sel, req, _err): (Id, Sel, Id, GuestPtr) = m.args();
    let kind = bag_num(m, req, "resultType", 0.0) as u32;
    let pending = bag_num(m, req, "includesPendingChanges", 1.0) != 0.0 && kind != RESULT_DICTIONARIES;
    let objects = fetch_objects(m, this, req, pending);
    let items: Vec<Id> = match kind {
        RESULT_OBJECTS => objects,
        RESULT_IDS => objects.into_iter().map(|o| msg(m, o, "objectID", &[])).collect(),
        RESULT_DICTIONARIES => objects.into_iter().map(|o| result_dictionary(m, req, o)).collect(),
        RESULT_COUNT => vec![super::number::new_number_autoreleased(m, super::number::NumberData::Int(objects.len() as i64))],
        other => objc::raise_exception(m, "NSInvalidArgumentException", &format!("-[NSManagedObjectContext executeFetchRequest:error:]: invalid result type {other}")),
    };
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn ctx_count(m: &mut Machine) {
    let (this, _sel, req, _err): (Id, Sel, Id, GuestPtr) = m.args();
    let pending = bag_num(m, req, "includesPendingChanges", 1.0) != 0.0;
    let r = fetch_objects(m, this, req, pending).len() as u32;
    m.ret_u32(r);
}

fn ctx_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host_mut::<Context>(this) {
        let mut all = std::mem::take(&mut c.inserted);
        all.push(c.coordinator);
        all.push(c.merge_policy);
        all.push(c.undo);
        all.push(c.parent);
        let queue = c.queue;
        crate::foundation::util::release_all(m, &all);
        if queue != 0 {
            crate::libc::dispatch::release_obj(m, queue);
        }
    }
    free_object(m, this);
}

fn ctx_undo_manager(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ctx(m, this).undo;
    m.ret_u32(r);
}

fn ctx_set_undo_manager(m: &mut Machine) {
    let (this, _sel, u): (Id, Sel, Id) = m.args();
    objc::retain(m, u);
    let old = std::mem::replace(&mut ctx(m, this).undo, u);
    objc::release(m, old);
}

fn ctx_concurrency_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ctx(m, this).kind;
    m.ret_u32(r);
}

fn ctx_parent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ctx(m, this).parent;
    m.ret_u32(r);
}

fn ctx_set_parent(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    if p != NIL && ctx(m, this).coordinator != NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "Context already has a coordinator;  cannot replace.");
    }
    if p != NIL && ctx_chain(m, p).contains(&this) {
        objc::raise_exception(m, "NSInvalidArgumentException", "Parent NSManagedObjectContext must not be a descendant of the child.");
    }
    objc::retain(m, p);
    let old = std::mem::replace(&mut ctx(m, this).parent, p);
    objc::release(m, old);
}

fn ctx_set(m: &mut Machine, which: u8) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = {
        let c = ctx(m, this);
        match which {
            0 => c.inserted.clone(),
            1 => c.updated.clone(),
            _ => c.deleted.clone(),
        }
    };
    let r = set_of(m, &items);
    m.ret_u32(r);
}

fn ctx_inserted_objects(m: &mut Machine) {
    ctx_set(m, 0);
}

fn ctx_updated_objects(m: &mut Machine) {
    ctx_set(m, 1);
}

fn ctx_deleted_objects(m: &mut Machine) {
    ctx_set(m, 2);
}

fn ctx_registered_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let coord = root_coordinator(m, this);
    let mut items: Vec<Id> = m.objc.host::<Store>(coord).map(|s| s.objects.clone()).unwrap_or_default();
    items.retain(|o| m.objc.host::<Managed>(*o).is_some_and(|d| d.context == this));
    let c = ctx(m, this);
    for o in c.inserted.iter().chain(c.updated.iter()).chain(c.deleted.iter()) {
        if !items.contains(o) {
            items.push(*o);
        }
    }
    let r = set_of(m, &items);
    m.ret_u32(r);
}

fn ctx_rollback(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (inserted, updated, deleted) = {
        let c = ctx(m, this);
        (std::mem::take(&mut c.inserted), std::mem::take(&mut c.updated), std::mem::take(&mut c.deleted))
    };
    for o in updated.iter().chain(deleted.iter()) {
        restore_snapshot(m, *o);
    }
    for o in inserted {
        if let Some(d) = m.objc.host_mut::<Managed>(o) {
            d.context = NIL;
        }
        autorelease(m, o);
    }
}

fn ctx_refresh(m: &mut Machine) {
    let (this, _sel, o, merge): (Id, Sel, Id, bool) = m.args();
    if merge || o == NIL {
        return;
    }
    if restore_snapshot(m, o) {
        ctx(m, this).updated.retain(|x| *x != o);
    }
}

fn mo_access_value(m: &mut Machine) {
    let (_this, _sel, _key): (Id, Sel, Id) = m.args();
}

fn mo_is_fault(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn same_object(m: &mut Machine, a: Id, b: Id) -> bool {
    a == b || (a != NIL && b != NIL && msg(m, a, "isEqual:", &[b]) & 0xff != 0)
}

fn same_items(a: &[Id], b: &[Id]) -> bool {
    a.len() == b.len() && a.iter().all(|x| b.contains(x))
}

fn value_or_null(m: &mut Machine, v: Option<Id>) -> Id {
    match v.filter(|x| *x != NIL) {
        Some(x) => x,
        None => msg_class(m, "NSNull", "null", &[]),
    }
}

fn mo_changed_values(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((values, many, snap)) = m.objc.host::<Managed>(this).map(|d| (d.values.clone(), d.many.clone(), d.committed.clone().unwrap_or_default())) else {
        let r = super::dictionary::new_dict(m, &[]);
        let r = autorelease(m, r);
        m.ret_u32(r);
        return;
    };
    let mut pairs = Vec::new();
    let mut keys: Vec<String> = values.keys().chain(snap.values.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        let cur = values.get(&k).copied().unwrap_or(NIL);
        let old = snap.values.get(&k).copied().unwrap_or(NIL);
        if !same_object(m, cur, old) {
            let key = new_autoreleased(m, &k);
            let v = value_or_null(m, Some(cur));
            pairs.push((key, v));
        }
    }
    let mut many_keys: Vec<String> = many.keys().chain(snap.many.keys()).cloned().collect();
    many_keys.sort();
    many_keys.dedup();
    for k in many_keys {
        let cur = many.get(&k).cloned().unwrap_or_default();
        let old = snap.many.get(&k).cloned().unwrap_or_default();
        if !same_items(&cur, &old) {
            let key = new_autoreleased(m, &k);
            let v = set_of(m, &cur);
            pairs.push((key, v));
        }
    }
    let r = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn mo_committed_values(m: &mut Machine) {
    let (this, _sel, keys): (Id, Sel, Id) = m.args();
    let Some((entity, snap)) = m.objc.host::<Managed>(this).map(|d| (d.entity, d.committed.clone())) else {
        let r = super::dictionary::new_dict(m, &[]);
        let r = autorelease(m, r);
        m.ret_u32(r);
        return;
    };
    let Some(snap) = snap else {
        let r = super::dictionary::new_dict(m, &[]);
        let r = autorelease(m, r);
        m.ret_u32(r);
        return;
    };
    let names: Vec<String> = if keys == NIL {
        let mut n: Vec<String> = attributes(m, entity).into_iter().map(|(n, _)| n).collect();
        n.extend(rel::relationships(m, entity).into_iter().map(|r| r.name));
        n
    } else {
        super::array::items_of(m, keys).into_iter().map(|k| to_rust(m, k)).collect()
    };
    let mut pairs = Vec::new();
    for name in names {
        let key = new_autoreleased(m, &name);
        let v = match snap.many.get(&name) {
            Some(items) => set_of(m, items),
            None => value_or_null(m, snap.values.get(&name).copied()),
        };
        pairs.push((key, v));
    }
    let r = super::dictionary::new_dict(m, &pairs);
    let r = autorelease(m, r);
    m.ret_u32(r);
}

const VALIDATION_MISSING_MANDATORY: u32 = 1570;
const VALIDATION_MULTIPLE_ERRORS: u32 = 1560;

fn property_named(m: &mut Machine, entity: Id, key: &str) -> Option<Id> {
    let props = bag_obj(m, entity, "properties");
    if props == NIL {
        return None;
    }
    super::array::items_of(m, props).into_iter().find(|p| {
        let n = bag_obj(m, *p, "name");
        n != NIL && to_rust(m, n) == key
    })
}

fn validation_error(m: &mut Machine, this: Id, key: &str, code: u32) -> Id {
    let text = format!("The operation couldn't be completed. (Cocoa error {code}.)");
    let e = super::error::new_error(m, "NSCocoaErrorDomain", code as i32, &text);
    let info = msg(m, e, "userInfo", &[]);
    let mut pairs: Vec<(Id, Id)> = if info == NIL { Vec::new() } else { super::dictionary::entries(m, info) };
    let k_obj = get_or_constant(m, "NSValidationErrorObject");
    let k_key = get_or_constant(m, "NSValidationErrorKey");
    let name = new_autoreleased(m, key);
    pairs.push((k_obj, this));
    pairs.push((k_key, name));
    let d = super::dictionary::new_dict(m, &pairs);
    let d = autorelease(m, d);
    let domain = get_or_constant(m, "NSCocoaErrorDomain");
    msg_class(m, "NSError", "errorWithDomain:code:userInfo:", &[domain, code, d])
}

fn validate_property(m: &mut Machine, this: Id, io: GuestPtr, key: &str, err: GuestPtr) -> bool {
    let entity = m.objc.host::<Managed>(this).map(|d| d.entity).unwrap_or(NIL);
    if let Some(p) = property_named(m, entity, key) {
        let optional = bag_num(m, p, "optional", 1.0) != 0.0;
        let v = if io == 0 { NIL } else { m.mem().read_u32(io) };
        let empty_many = rel::rel_for(m, this, key).is_some_and(|r| r.many) && v != NIL && msg(m, v, "count", &[]) == 0;
        if !optional && (v == NIL || empty_many) {
            if err != 0 {
                let e = validation_error(m, this, key, VALIDATION_MISSING_MANDATORY);
                m.mem_mut().write_u32(err, e);
            }
            return false;
        }
    }
    super::object::custom_validation(m, this, io, key, err)
}

fn mo_validate_value(m: &mut Machine) {
    let (this, _sel, io, key, err): (Id, Sel, GuestPtr, Id, GuestPtr) = m.args();
    let k = to_rust(m, key);
    let r = validate_property(m, this, io, &k, err);
    m.ret_bool(r);
}

fn validate_all(m: &mut Machine, this: Id, err: GuestPtr) -> bool {
    let entity = m.objc.host::<Managed>(this).map(|d| d.entity).unwrap_or(NIL);
    let mut names: Vec<String> = attributes(m, entity).into_iter().map(|(n, _)| n).collect();
    names.extend(rel::relationships(m, entity).into_iter().map(|r| r.name));
    let cell = m.heap.alloc(8);
    let mut errors = Vec::new();
    for name in names {
        let v = get_key(m, this, &name);
        m.mem_mut().write_u32(cell, v);
        m.mem_mut().write_u32(cell + 4, NIL);
        if !validate_property(m, this, cell, &name, cell + 4) {
            let e = m.mem().read_u32(cell + 4);
            if e != NIL {
                errors.push(e);
            }
        }
    }
    m.heap.free(cell);
    if errors.is_empty() {
        return true;
    }
    if err != 0 {
        let e = if errors.len() == 1 {
            errors[0]
        } else {
            let list = super::array::new_array_autoreleased(m, &errors);
            let k = get_or_constant(m, "NSDetailedErrors");
            let d = super::dictionary::new_dict(m, &[(k, list)]);
            let d = autorelease(m, d);
            let domain = get_or_constant(m, "NSCocoaErrorDomain");
            msg_class(m, "NSError", "errorWithDomain:code:userInfo:", &[domain, VALIDATION_MULTIPLE_ERRORS, d])
        };
        m.mem_mut().write_u32(err, e);
    }
    false
}

fn mo_validate_for_insert(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    let r = validate_all(m, this, err);
    m.ret_bool(r);
}

fn mo_validate_for_delete(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    match rel::denied(m, &[this]) {
        Some(name) => {
            if err != 0 {
                let e = validation_error(m, this, &name, 1600);
                m.mem_mut().write_u32(err, e);
            }
            m.ret_bool(false);
        }
        None => m.ret_bool(true),
    }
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

fn k_sqlite_pragmas(m: &mut Machine) -> GuestPtr {
    string_const(m, "NSSQLitePragmasOption")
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
    ("_NSSQLitePragmasOption", k_sqlite_pragmas),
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
            ("isStoredInExternalRecord", p_external_record),
            ("setStoredInExternalRecord:", p_set_external_record),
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
            ("allowsExternalBinaryDataStorage", p_external_binary),
            ("setAllowsExternalBinaryDataStorage:", p_set_external_binary),
        ],
    },
    ClassTemplate {
        name: "NSRelationshipDescription",
        superclass: Some("NSPropertyDescription"),
        class_methods: &[],
        instance_methods: &[
            ("destinationEntity", r_destination),
            ("setDestinationEntity:", r_set_destination),
            ("inverseRelationship", r_inverse),
            ("setInverseRelationship:", r_set_inverse),
            ("destinationEntityName", r_destination_name),
            ("setDestinationEntityName:", r_set_destination_name),
            ("inverseRelationshipName", r_inverse_name),
            ("setInverseRelationshipName:", r_set_inverse_name),
            ("minCount", r_min),
            ("setMinCount:", r_set_min),
            ("maxCount", r_max),
            ("setMaxCount:", r_set_max),
            ("deleteRule", r_rule),
            ("setDeleteRule:", r_set_rule),
            ("isOrdered", r_ordered),
            ("setOrdered:", r_set_ordered),
            ("isToMany", r_to_many),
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
            ("isAbstract", e_abstract),
            ("setAbstract:", e_set_abstract),
            ("properties", e_properties),
            ("setProperties:", e_set_properties),
            ("attributesByName", e_attributes_by_name),
            ("relationshipsByName", e_relationships_by_name),
            ("propertiesByName", e_properties_by_name),
            ("copyWithZone:", copy_retain),
            ("dealloc", bag_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSManagedObjectModel",
        superclass: Some("NSObject"),
        class_methods: &[("mergedModelFromBundles:", super::momodel::merged_model_from_bundles), ("modelByMergingModels:", super::momodel::model_by_merging_models)],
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
            ("persistentStores", psc_stores),
            ("persistentStoreForURL:", psc_store_for_url),
            ("removePersistentStore:error:", psc_remove_store),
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
            ("undoManager", ctx_undo_manager),
            ("setUndoManager:", ctx_set_undo_manager),
            ("concurrencyType", ctx_concurrency_type),
            ("parentContext", ctx_parent),
            ("setParentContext:", ctx_set_parent),
            ("insertedObjects", ctx_inserted_objects),
            ("updatedObjects", ctx_updated_objects),
            ("deletedObjects", ctx_deleted_objects),
            ("registeredObjects", ctx_registered_objects),
            ("rollback", ctx_rollback),
            ("refreshObject:mergeChanges:", ctx_refresh),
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
            ("includesPropertyValues", fr_includes_values),
            ("setIncludesPropertyValues:", fr_set_includes_values),
            ("includesPendingChanges", fr_includes_pending),
            ("setIncludesPendingChanges:", fr_set_includes_pending),
            ("includesSubentities", fr_includes_sub),
            ("setIncludesSubentities:", fr_set_includes_sub),
            ("resultType", fr_result_type),
            ("setResultType:", fr_set_result_type),
            ("propertiesToFetch", fr_props_to_fetch),
            ("setPropertiesToFetch:", fr_set_props_to_fetch),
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
        class_methods: &[("allocWithEntity:", c_alloc_with_entity), ("allocBatch:withEntity:count:", c_alloc_batch)],
        instance_methods: &[
            ("initWithEntity:insertIntoManagedObjectContext:", mo_init),
            ("entity", mo_entity),
            ("managedObjectContext", mo_context),
            ("objectID", mo_object_id),
            ("valueForKey:", mo_value_for_key),
            ("setValue:forKey:", mo_set_value_for_key),
            ("mutableSetValueForKey:", mo_mutable_set),
            ("mutableOrderedSetValueForKey:", mo_mutable_ordered_set),
            ("primitiveValueForKey:", mo_primitive_value),
            ("setPrimitiveValue:forKey:", mo_set_primitive_value),
            ("isInserted", mo_is_inserted),
            ("isUpdated", mo_is_updated),
            ("isDeleted", mo_is_deleted),
            ("hasChanges", mo_has_changes),
            ("isFault", mo_is_fault),
            ("willAccessValueForKey:", mo_access_value),
            ("didAccessValueForKey:", mo_access_value),
            ("changedValues", mo_changed_values),
            ("committedValuesForKeys:", mo_committed_values),
            ("validateValue:forKey:error:", mo_validate_value),
            ("validateForInsert:", mo_validate_for_insert),
            ("validateForUpdate:", mo_validate_for_insert),
            ("validateForDelete:", mo_validate_for_delete),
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
        assert_eq!(b.msg(entity, "isAbstract", &[]) & 0xff, 0);
        b.msg(entity, "setAbstract:", &[1]);
        assert_eq!(b.msg(entity, "isAbstract", &[]) & 0xff, 1);
        b.msg(entity, "setAbstract:", &[0]);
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

    fn car_stack(b: &mut Bench) -> (u32, u32) {
        let attr = b.class_msg("NSAttributeDescription", "alloc", &[]);
        let attr = b.msg(attr, "init", &[]);
        let n = b.string("name");
        b.msg(attr, "setName:", &[n]);
        b.msg(attr, "setAttributeType:", &[700]);
        b.msg(attr, "setOptional:", &[0]);
        let entity = b.class_msg("NSEntityDescription", "alloc", &[]);
        let entity = b.msg(entity, "init", &[]);
        let name = b.string("Car");
        b.msg(entity, "setName:", &[name]);
        let props = b.class_msg("NSArray", "arrayWithObject:", &[attr]);
        b.msg(entity, "setProperties:", &[props]);
        let model = b.class_msg("NSManagedObjectModel", "alloc", &[]);
        let model = b.msg(model, "init", &[]);
        let ents = b.class_msg("NSArray", "arrayWithObject:", &[entity]);
        b.msg(model, "setEntities:", &[ents]);
        let psc = b.class_msg("NSPersistentStoreCoordinator", "alloc", &[]);
        let psc = b.msg(psc, "initWithManagedObjectModel:", &[model]);
        let kind = b.string("InMemory");
        b.msg(psc, "addPersistentStoreWithType:configuration:URL:options:error:", &[kind, 0, 0, 0, 0]);
        let ctx = b.class_msg("NSManagedObjectContext", "alloc", &[]);
        let ctx = b.msg(ctx, "init", &[]);
        b.msg(ctx, "setPersistentStoreCoordinator:", &[psc]);
        (psc, ctx)
    }

    fn insert_car(b: &mut Bench, ctx: u32, value: &str) -> u32 {
        let en = b.string("Car");
        let car = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[en, ctx]);
        let v = b.string(value);
        let k = b.string("name");
        b.msg(car, "setValue:forKey:", &[v, k]);
        car
    }

    fn name_of(b: &mut Bench, o: u32) -> String {
        let k = b.string("name");
        let v = b.msg(o, "valueForKey:", &[k]);
        b.to_string(v).unwrap_or_default()
    }

    #[test]
    fn inserting_objects_reuses_the_accessor_trampolines() {
        let mut b = Bench::new();
        let (_psc, ctx) = car_stack(&mut b);
        insert_car(&mut b, ctx, "Mini");
        let before = b.m.dyld.host_fns.len();
        for i in 0..50 {
            insert_car(&mut b, ctx, &format!("Car {i}"));
        }
        assert_eq!(b.m.dyld.host_fns.len(), before);
    }

    #[test]
    fn changes_roll_back_to_the_saved_snapshot() {
        let mut b = Bench::new();
        let (_psc, ctx) = car_stack(&mut b);
        let car = insert_car(&mut b, ctx, "Mini");
        let set = b.msg(ctx, "insertedObjects", &[]);
        assert_eq!(b.msg(set, "count", &[]), 1);
        assert_eq!(b.msg(ctx, "save:", &[0]) & 0xff, 1);
        let k = b.string("name");
        let v = b.string("Fiat");
        b.msg(car, "setValue:forKey:", &[v, k]);
        let set = b.msg(ctx, "updatedObjects", &[]);
        assert_eq!(b.msg(set, "count", &[]), 1);
        let changed = b.msg(car, "changedValues", &[]);
        let got = b.msg(changed, "objectForKey:", &[k]);
        assert_eq!(b.to_string(got).as_deref(), Some("Fiat"));
        let committed = b.msg(car, "committedValuesForKeys:", &[0]);
        let got = b.msg(committed, "objectForKey:", &[k]);
        assert_eq!(b.to_string(got).as_deref(), Some("Mini"));
        b.msg(ctx, "rollback", &[]);
        assert_eq!(name_of(&mut b, car), "Mini");
        assert_eq!(b.msg(ctx, "hasChanges", &[]) & 0xff, 0);
        let changed = b.msg(car, "changedValues", &[]);
        assert_eq!(b.msg(changed, "count", &[]), 0);
        let fresh = insert_car(&mut b, ctx, "Temp");
        b.msg(ctx, "rollback", &[]);
        let set = b.msg(ctx, "insertedObjects", &[]);
        assert_eq!(b.msg(set, "count", &[]), 0);
        assert_ne!(fresh, 0);
    }

    #[test]
    fn child_contexts_save_into_their_parent() {
        let mut b = Bench::new();
        let (_psc, root) = car_stack(&mut b);
        let child = b.class_msg("NSManagedObjectContext", "alloc", &[]);
        let child = b.msg(child, "initWithConcurrencyType:", &[2]);
        assert_eq!(b.msg(child, "concurrencyType", &[]), 2);
        b.msg(child, "setParentContext:", &[root]);
        assert_eq!(b.msg(child, "parentContext", &[]), root);
        insert_car(&mut b, child, "Golf");
        let n = b.string("Car");
        let req = b.class_msg("NSFetchRequest", "fetchRequestWithEntityName:", &[n]);
        assert_eq!(b.msg(root, "countForFetchRequest:error:", &[req, 0]), 0);
        assert_eq!(b.msg(child, "countForFetchRequest:error:", &[req, 0]), 1);
        assert_eq!(b.msg(child, "save:", &[0]) & 0xff, 1);
        let set = b.msg(root, "insertedObjects", &[]);
        assert_eq!(b.msg(set, "count", &[]), 1);
        assert_eq!(b.msg(root, "countForFetchRequest:error:", &[req, 0]), 1);
        b.msg(req, "setIncludesPendingChanges:", &[0]);
        assert_eq!(b.msg(root, "countForFetchRequest:error:", &[req, 0]), 0);
        b.msg(req, "setIncludesPendingChanges:", &[1]);
        assert_eq!(b.msg(root, "save:", &[0]) & 0xff, 1);
        b.msg(req, "setResultType:", &[4]);
        let arr = b.msg(root, "executeFetchRequest:error:", &[req, 0]);
        let num = b.msg(arr, "objectAtIndex:", &[0]);
        assert_eq!(b.msg(num, "intValue", &[]), 1);
        b.msg(req, "setResultType:", &[2]);
        let arr = b.msg(root, "executeFetchRequest:error:", &[req, 0]);
        let dict = b.msg(arr, "objectAtIndex:", &[0]);
        let k = b.string("name");
        let v = b.msg(dict, "objectForKey:", &[k]);
        assert_eq!(b.to_string(v).as_deref(), Some("Golf"));
    }

    #[test]
    fn objects_allocated_with_an_entity_know_it_before_init() {
        let mut b = Bench::new();
        let (_psc, ctx) = car_stack(&mut b);
        let en = b.string("Car");
        let entity = b.class_msg("NSEntityDescription", "entityForName:inManagedObjectContext:", &[en, ctx]);
        let car = b.class_msg("NSManagedObject", "allocWithEntity:", &[entity]);
        assert_eq!(b.msg(car, "entity", &[]), entity);
        assert_eq!(b.msg(car, "managedObjectContext", &[]), 0);
        let car = b.msg(car, "initWithEntity:insertIntoManagedObjectContext:", &[entity, ctx]);
        assert_eq!(b.msg(car, "managedObjectContext", &[]), ctx);
        let k = b.string("name");
        let v = b.string("Clio");
        b.msg(car, "setValue:forKey:", &[v, k]);
        assert_eq!(name_of(&mut b, car), "Clio");
        let buf = b.alloc(12);
        assert_eq!(b.class_msg("NSManagedObject", "allocBatch:withEntity:count:", &[buf, entity, 3]), 3);
        let batch: Vec<u32> = (0..3).map(|i| b.read_u32(buf + i * 4)).collect();
        assert!(batch[0] != batch[1] && batch[1] != batch[2] && batch[0] != batch[2]);
        for o in batch {
            assert_eq!(b.msg(o, "entity", &[]), entity);
            assert_eq!(b.msg(o, "isInserted", &[]) & 0xff, 0);
        }
        assert_eq!(b.class_msg("NSManagedObject", "allocBatch:withEntity:count:", &[buf, entity, 0]), 0);
    }

    #[test]
    fn mandatory_attributes_fail_validation_and_stores_can_be_removed() {
        let mut b = Bench::new();
        let (psc, ctx) = car_stack(&mut b);
        let en = b.string("Car");
        let car = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[en, ctx]);
        let err = b.alloc(4);
        assert_eq!(b.msg(car, "validateForInsert:", &[err]) & 0xff, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]), 1570);
        let k = b.string("name");
        let v = b.string("Polo");
        b.msg(car, "setValue:forKey:", &[v, k]);
        assert_eq!(b.msg(car, "validateForInsert:", &[err]) & 0xff, 1);
        let stores = b.msg(psc, "persistentStores", &[]);
        assert_eq!(b.msg(stores, "count", &[]), 1);
        let store = b.msg(stores, "objectAtIndex:", &[0]);
        assert_eq!(b.msg(psc, "removePersistentStore:error:", &[store, 0]) & 0xff, 1);
        let stores = b.msg(psc, "persistentStores", &[]);
        assert_eq!(b.msg(stores, "count", &[]), 0);
        assert_eq!(b.msg(psc, "removePersistentStore:error:", &[store, err]) & 0xff, 0);
    }
}
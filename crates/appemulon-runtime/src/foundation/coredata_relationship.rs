use super::coredata::{bag_num, bag_obj, touch, Managed};
use super::string::to_rust;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use std::collections::HashMap;

pub(super) struct Rel {
    pub name: String,
    pub many: bool,
    pub ordered: bool,
    pub transient: bool,
    pub inverse: Option<String>,
    pub rule: u32,
}

pub(super) fn is_relationship(m: &Machine, p: Id) -> bool {
    objc::is_kind_of(m, p, "NSRelationshipDescription")
}

fn name_of(m: &mut Machine, o: Id, key: &str) -> Option<String> {
    let n = bag_obj(m, o, key);
    if n == NIL { None } else { Some(to_rust(m, n)) }
}

fn describe(m: &mut Machine, p: Id) -> Rel {
    let name = name_of(m, p, "name").unwrap_or_default();
    let inv = bag_obj(m, p, "inverseRelationship");
    let inverse = if inv != NIL { name_of(m, inv, "name") } else { name_of(m, p, "inverseName") };
    Rel {
        name,
        many: bag_num(m, p, "maxCount", 1.0) as u32 != 1,
        ordered: bag_num(m, p, "ordered", 0.0) != 0.0,
        transient: bag_num(m, p, "transient", 0.0) != 0.0,
        inverse,
        rule: bag_num(m, p, "deleteRule", 1.0) as u32,
    }
}

fn properties(m: &mut Machine, entity: Id) -> Vec<Id> {
    let props = bag_obj(m, entity, "properties");
    if props == NIL { Vec::new() } else { super::array::items_of(m, props) }
}

pub(super) fn relationships(m: &mut Machine, entity: Id) -> Vec<Rel> {
    let mut out = Vec::new();
    for p in properties(m, entity) {
        if is_relationship(m, p) {
            out.push(describe(m, p));
        }
    }
    out
}

fn entity_of(m: &Machine, o: Id) -> Id {
    m.objc.host::<Managed>(o).map(|d| d.entity).unwrap_or(NIL)
}

pub(super) fn rel_for(m: &mut Machine, o: Id, key: &str) -> Option<Rel> {
    let e = entity_of(m, o);
    if e == NIL {
        return None;
    }
    relationships(m, e).into_iter().find(|r| r.name == key)
}

pub(super) fn related(m: &Machine, o: Id, r: &Rel) -> Vec<Id> {
    let Some(d) = m.objc.host::<Managed>(o) else { return Vec::new() };
    if r.many {
        d.many.get(&r.name).cloned().unwrap_or_default()
    } else {
        d.values.get(&r.name).copied().filter(|v| *v != NIL).into_iter().collect()
    }
}

fn raw_add(m: &mut Machine, o: Id, key: &str, many: bool, t: Id) {
    if many {
        let has = m.objc.host::<Managed>(o).is_some_and(|d| d.many.get(key).is_some_and(|v| v.contains(&t)));
        if has {
            return;
        }
        objc::retain(m, t);
        if let Some(d) = m.objc.host_mut::<Managed>(o) {
            d.many.entry(key.to_string()).or_default().push(t);
            d.rev = d.rev.wrapping_add(1);
        }
    } else {
        objc::retain(m, t);
        let old = m.objc.host_mut::<Managed>(o).and_then(|d| d.values.insert(key.to_string(), t));
        if let Some(old) = old {
            objc::release(m, old);
        }
    }
    touch(m, o);
}

fn raw_remove(m: &mut Machine, o: Id, key: &str, many: bool, t: Id) {
    let removed = match m.objc.host_mut::<Managed>(o) {
        Some(d) if many => {
            let list = d.many.entry(key.to_string()).or_default();
            let found = list.iter().position(|x| *x == t).map(|i| list.remove(i));
            if found.is_some() {
                d.rev = d.rev.wrapping_add(1);
            }
            found
        }
        Some(d) => {
            if d.values.get(key) == Some(&t) { d.values.remove(key) } else { None }
        }
        None => None,
    };
    if let Some(r) = removed {
        touch(m, o);
        objc::release(m, r);
    }
}

fn inverse_of(m: &mut Machine, t: Id, r: &Rel) -> Option<Rel> {
    let inv = r.inverse.clone()?;
    rel_for(m, t, &inv)
}

fn link(m: &mut Machine, o: Id, r: &Rel, t: Id) {
    if !r.many {
        let cur = related(m, o, r);
        if cur.contains(&t) {
            return;
        }
        for c in cur {
            unlink(m, o, r, c);
        }
    }
    raw_add(m, o, &r.name, r.many, t);
    let Some(ir) = inverse_of(m, t, r) else { return };
    if !ir.many {
        for prev in related(m, t, &ir) {
            if prev != o {
                raw_remove(m, prev, &r.name, r.many, t);
                raw_remove(m, t, &ir.name, false, prev);
            }
        }
    }
    raw_add(m, t, &ir.name, ir.many, o);
}

fn unlink(m: &mut Machine, o: Id, r: &Rel, t: Id) {
    objc::retain(m, t);
    raw_remove(m, o, &r.name, r.many, t);
    if let Some(ir) = inverse_of(m, t, r) {
        raw_remove(m, t, &ir.name, ir.many, o);
    }
    autorelease(m, t);
}

pub(super) fn collection_items(m: &mut Machine, c: Id) -> Vec<Id> {
    if c == NIL {
        return Vec::new();
    }
    if objc::is_kind_of(m, c, "NSArray") {
        return super::array::items_of(m, c);
    }
    if m.objc.host::<Proxy>(c).is_some() {
        return proxy_items(m, c);
    }
    if objc::is_kind_of(m, c, "NSOrderedSet") {
        let a = msg(m, c, "array", &[]);
        return super::array::items_of(m, a);
    }
    super::set::items_of(m, c)
}

fn set_many(m: &mut Machine, o: Id, r: &Rel, items: &[Id]) {
    let cur = related(m, o, r);
    for c in &cur {
        if !items.contains(c) {
            unlink(m, o, r, *c);
        }
    }
    for i in items {
        link(m, o, r, *i);
    }
    if r.ordered {
        if let Some(d) = m.objc.host_mut::<Managed>(o) {
            if let Some(list) = d.many.get_mut(&r.name) {
                let mut sorted: Vec<Id> = items.iter().copied().filter(|i| list.contains(i)).collect();
                sorted.dedup();
                *list = sorted;
                d.rev = d.rev.wrapping_add(1);
            }
        }
    }
}

pub(super) fn set_relationship(m: &mut Machine, o: Id, r: &Rel, v: Id) {
    if r.many {
        let items = collection_items(m, v);
        set_many(m, o, r, &items);
    } else {
        for c in related(m, o, r) {
            if c != v {
                unlink(m, o, r, c);
            }
        }
        if v != NIL {
            link(m, o, r, v);
        }
    }
}

fn snapshot(m: &mut Machine, items: &[Id], ordered: bool) -> Id {
    let arr = super::array::new_array_autoreleased(m, items);
    if ordered { msg_class(m, "NSOrderedSet", "orderedSetWithArray:", &[arr]) } else { msg_class(m, "NSSet", "setWithArray:", &[arr]) }
}

pub(super) fn get_relationship(m: &mut Machine, o: Id, r: &Rel) -> Id {
    if r.many {
        return new_proxy(m, o, &r.name);
    }
    related(m, o, r).first().copied().unwrap_or(NIL)
}

pub(super) fn add_objects(m: &mut Machine, o: Id, key: &str, items: &[Id]) {
    let Some(r) = rel_for(m, o, key) else {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("{key} is not a to-many relationship"));
    };
    for i in items {
        link(m, o, &r, *i);
    }
}

pub(super) fn remove_objects(m: &mut Machine, o: Id, key: &str, items: &[Id]) {
    let Some(r) = rel_for(m, o, key) else {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("{key} is not a to-many relationship"));
    };
    for i in items {
        unlink(m, o, &r, *i);
    }
}

pub(super) fn on_delete(m: &mut Machine, ctx: Id, o: Id) {
    let e = entity_of(m, o);
    if e == NIL {
        return;
    }
    for r in relationships(m, e) {
        if r.rule == 0 || r.rule == 3 {
            continue;
        }
        for t in related(m, o, &r) {
            objc::retain(m, t);
            unlink(m, o, &r, t);
            if r.rule == 2 && !super::coredata::is_deleted_in(m, ctx, t) {
                msg(m, ctx, "deleteObject:", &[t]);
            }
            autorelease(m, t);
        }
    }
}

pub(super) fn denied(m: &mut Machine, deleted: &[Id]) -> Option<String> {
    for o in deleted {
        let e = entity_of(m, *o);
        if e == NIL {
            continue;
        }
        for r in relationships(m, e) {
            if r.rule == 3 && !related(m, *o, &r).is_empty() {
                return Some(r.name);
            }
        }
    }
    None
}

pub(super) fn encode_links(m: &mut Machine, o: Id, objects: &[Id]) -> Option<plist::Value> {
    let e = entity_of(m, o);
    let mut out = plist::Dictionary::new();
    for r in relationships(m, e) {
        if r.transient {
            continue;
        }
        let ids: Vec<plist::Value> = related(m, o, &r).iter().filter_map(|t| objects.iter().position(|x| x == t)).map(|i| plist::Value::Integer((i as i64).into())).collect();
        if r.many {
            out.insert(r.name, plist::Value::Array(ids));
        } else if let Some(v) = ids.into_iter().next() {
            out.insert(r.name, v);
        }
    }
    if out.is_empty() { None } else { Some(plist::Value::Dictionary(out)) }
}

pub(super) fn decode_links(m: &mut Machine, o: Id, links: &plist::Dictionary, by_id: &HashMap<i64, Id>) {
    let e = entity_of(m, o);
    for r in relationships(m, e) {
        let Some(v) = links.get(&r.name) else { continue };
        let ids: Vec<i64> = match v {
            plist::Value::Array(a) => a.iter().filter_map(|x| x.as_signed_integer()).collect(),
            other => other.as_signed_integer().into_iter().collect(),
        };
        for id in ids {
            if let Some(t) = by_id.get(&id) {
                raw_add(m, o, &r.name, r.many, *t);
            }
        }
    }
}

pub(super) fn resolve(m: &mut Machine, entities: &[Id]) {
    let mut named = Vec::new();
    for e in entities {
        let n = name_of(m, *e, "name").unwrap_or_default();
        named.push((n, *e));
    }
    for e in entities {
        for p in properties(m, *e) {
            if !is_relationship(m, p) {
                continue;
            }
            let mut dest = bag_obj(m, p, "destinationEntity");
            if dest == NIL {
                if let Some(n) = name_of(m, p, "destinationEntityName") {
                    if let Some((_, d)) = named.iter().find(|(x, _)| *x == n) {
                        dest = *d;
                        msg(m, p, "setDestinationEntity:", &[dest]);
                    }
                }
            }
            if dest == NIL || bag_obj(m, p, "inverseRelationship") != NIL {
                continue;
            }
            let Some(inv) = name_of(m, p, "inverseName") else { continue };
            for q in properties(m, dest) {
                if name_of(m, q, "name").as_deref() == Some(inv.as_str()) {
                    msg(m, p, "setInverseRelationship:", &[q]);
                }
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Proxy {
    owner: Id,
    key: String,
    snap: Id,
    rev: u32,
}

pub(super) fn new_proxy(m: &mut Machine, owner: Id, key: &str) -> Id {
    let cls = objc::class_named(m, "_NSManagedRelationshipProxy");
    let p = alloc_object(m, cls);
    let owner = objc::retain(m, owner);
    m.objc.set_host(p, Proxy { owner, key: key.to_string(), snap: NIL, rev: 0 });
    autorelease(m, p)
}

fn proxy(m: &mut Machine, this: Id) -> (Id, Rel) {
    let Some((owner, key)) = m.objc.host::<Proxy>(this).map(|p| (p.owner, p.key.clone())) else {
        m.crash("Core Data relationship proxy without an owner");
    };
    match rel_for(m, owner, &key) {
        Some(r) => (owner, r),
        None => m.crash(&format!("Core Data relationship proxy for the unknown relationship {key}")),
    }
}

fn proxy_items(m: &mut Machine, this: Id) -> Vec<Id> {
    let (owner, r) = proxy(m, this);
    related(m, owner, &r)
}

fn proxy_snapshot(m: &mut Machine, this: Id) -> Id {
    let (owner, r) = proxy(m, this);
    let rev = m.objc.host::<Managed>(owner).map(|d| d.rev).unwrap_or(0);
    let (snap, old_rev) = m.objc.host::<Proxy>(this).map(|p| (p.snap, p.rev)).unwrap_or((NIL, 0));
    if snap != NIL && old_rev == rev {
        return snap;
    }
    let items = related(m, owner, &r);
    let s = snapshot(m, &items, r.ordered);
    let s = objc::retain(m, s);
    if let Some(p) = m.objc.host_mut::<Proxy>(this) {
        p.snap = s;
        p.rev = rev;
    }
    objc::release(m, snap);
    s
}

fn px_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = proxy_items(m, this).len() as u32;
    m.ret_u32(r);
}

fn px_enumerate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (owner, r) = proxy(m, this);
    let items = related(m, owner, &r);
    let rev = m.objc.host::<Managed>(owner).map(|d| d.rev).unwrap_or(0);
    super::array::fast_enumerate(m, this, &items, rev);
}

fn px_all_objects(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = proxy_items(m, this);
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn px_contains(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = proxy_items(m, this).contains(&o);
    m.ret_bool(r);
}

fn px_member(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = if proxy_items(m, this).contains(&o) { o } else { NIL };
    m.ret_u32(r);
}

fn px_add(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    if o == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[_NSManagedRelationshipProxy addObject:]: object cannot be nil");
    }
    let (owner, r) = proxy(m, this);
    link(m, owner, &r, o);
}

fn px_remove(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let (owner, r) = proxy(m, this);
    if related(m, owner, &r).contains(&o) {
        unlink(m, owner, &r, o);
    }
}

fn px_add_all(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let items = collection_items(m, c);
    let (owner, r) = proxy(m, this);
    for i in items {
        link(m, owner, &r, i);
    }
}

fn px_remove_all_of(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let items = collection_items(m, c);
    let (owner, r) = proxy(m, this);
    let cur = related(m, owner, &r);
    for i in items {
        if cur.contains(&i) {
            unlink(m, owner, &r, i);
        }
    }
}

fn px_intersect(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let keep = collection_items(m, c);
    let (owner, r) = proxy(m, this);
    for i in related(m, owner, &r) {
        if !keep.contains(&i) {
            unlink(m, owner, &r, i);
        }
    }
}

fn px_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (owner, r) = proxy(m, this);
    set_many(m, owner, &r, &[]);
}

fn px_set(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let items = collection_items(m, c);
    let (owner, r) = proxy(m, this);
    set_many(m, owner, &r, &items);
}

fn px_insert_at(m: &mut Machine) {
    let (this, _sel, o, i): (Id, Sel, Id, u32) = m.args();
    let (owner, r) = proxy(m, this);
    let mut items = related(m, owner, &r);
    items.retain(|x| *x != o);
    let at = (i as usize).min(items.len());
    items.insert(at, o);
    set_many(m, owner, &r, &items);
}

fn px_remove_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let (owner, r) = proxy(m, this);
    let items = related(m, owner, &r);
    let Some(o) = items.get(i as usize).copied() else {
        objc::raise_exception(m, "NSRangeException", &format!("index {i} beyond bounds [0 .. {}]", items.len()));
    };
    unlink(m, owner, &r, o);
}

fn px_object_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let items = proxy_items(m, this);
    let Some(o) = items.get(i as usize).copied() else {
        objc::raise_exception(m, "NSRangeException", &format!("index {i} beyond bounds [0 .. {}]", items.len()));
    };
    m.ret_u32(o);
}

fn px_array(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = proxy_items(m, this);
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn px_forward(m: &mut Machine) {
    let (this, _sel, _s): (Id, Sel, Sel) = m.args();
    let r = proxy_snapshot(m, this);
    m.ret_u32(r);
}

fn chain_contains(m: &Machine, mut c: Class, target: Class) -> bool {
    while c != 0 {
        if c == target {
            return true;
        }
        c = m.objc.superclass_of(c);
    }
    false
}

fn px_is_kind(m: &mut Machine) {
    let (this, _sel, cls): (Id, Sel, Class) = m.args();
    let ordered = {
        let (_, r) = proxy(m, this);
        r.ordered
    };
    let base = objc::class_named(m, if ordered { "NSMutableOrderedSet" } else { "NSMutableSet" });
    let own = objc::isa(m, this);
    let r = chain_contains(m, base, cls) || chain_contains(m, own, cls);
    m.ret_bool(r);
}

fn px_responds(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let own = objc::isa(m, this);
    let r = m.objc.lookup_imp(own, s).is_some() || {
        let snap = proxy_snapshot(m, this);
        msg(m, snap, "respondsToSelector:", &[s]) & 0xff != 0
    };
    m.ret_bool(r);
}

fn px_forward_msg(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let snap = proxy_snapshot(m, this);
    msg(m, snap, sel, args)
}

fn px_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = px_forward_msg(m, this, "description", &[]);
    m.ret_u32(r);
}

fn px_is_equal(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, Id) = m.args();
    let r = this == o || px_forward_msg(m, this, "isEqual:", &[o]) & 0xff != 0;
    m.ret_bool(r);
}

fn px_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = px_forward_msg(m, this, "hash", &[]);
    m.ret_u32(r);
}

fn px_value_for_key(m: &mut Machine) {
    let (this, _sel, k): (Id, Sel, Id) = m.args();
    let r = px_forward_msg(m, this, "valueForKey:", &[k]);
    m.ret_u32(r);
}

fn px_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = px_forward_msg(m, this, "copy", &[]);
    m.ret_u32(r);
}

fn px_mutable_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = px_forward_msg(m, this, "mutableCopy", &[]);
    m.ret_u32(r);
}

fn px_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((owner, snap)) = m.objc.host::<Proxy>(this).map(|p| (p.owner, p.snap)) {
        crate::foundation::util::release_all(m, &[owner, snap]);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "_NSManagedRelationshipProxy",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("count", px_count),
        ("countByEnumeratingWithState:objects:count:", px_enumerate),
        ("allObjects", px_all_objects),
        ("array", px_array),
        ("containsObject:", px_contains),
        ("member:", px_member),
        ("objectAtIndex:", px_object_at),
        ("addObject:", px_add),
        ("removeObject:", px_remove),
        ("addObjectsFromArray:", px_add_all),
        ("unionSet:", px_add_all),
        ("unionOrderedSet:", px_add_all),
        ("minusSet:", px_remove_all_of),
        ("minusOrderedSet:", px_remove_all_of),
        ("removeObjectsInArray:", px_remove_all_of),
        ("intersectSet:", px_intersect),
        ("intersectOrderedSet:", px_intersect),
        ("removeAllObjects", px_remove_all),
        ("setSet:", px_set),
        ("insertObject:atIndex:", px_insert_at),
        ("removeObjectAtIndex:", px_remove_at),
        ("forwardingTargetForSelector:", px_forward),
        ("isKindOfClass:", px_is_kind),
        ("respondsToSelector:", px_responds),
        ("description", px_description),
        ("isEqual:", px_is_equal),
        ("hash", px_hash),
        ("valueForKey:", px_value_for_key),
        ("copyWithZone:", px_copy),
        ("mutableCopyWithZone:", px_mutable_copy),
        ("dealloc", px_dealloc),
    ],
}];


#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn attribute(b: &mut Bench, name: &str) -> u32 {
        let a = b.class_msg("NSAttributeDescription", "alloc", &[]);
        let a = b.msg(a, "init", &[]);
        let n = b.string(name);
        b.msg(a, "setName:", &[n]);
        b.msg(a, "setAttributeType:", &[700]);
        a
    }

    fn relationship(b: &mut Bench, name: &str, dest: u32, max: u32, rule: u32) -> u32 {
        let r = b.class_msg("NSRelationshipDescription", "alloc", &[]);
        let r = b.msg(r, "init", &[]);
        let n = b.string(name);
        b.msg(r, "setName:", &[n]);
        b.msg(r, "setDestinationEntity:", &[dest]);
        b.msg(r, "setMaxCount:", &[max]);
        b.msg(r, "setDeleteRule:", &[rule]);
        r
    }

    fn entity(b: &mut Bench, name: &str) -> u32 {
        let e = b.class_msg("NSEntityDescription", "alloc", &[]);
        let e = b.msg(e, "init", &[]);
        let n = b.string(name);
        b.msg(e, "setName:", &[n]);
        e
    }

    fn open(b: &mut Bench, model: u32, path: &str) -> u32 {
        let psc = b.class_msg("NSPersistentStoreCoordinator", "alloc", &[]);
        let psc = b.msg(psc, "initWithManagedObjectModel:", &[model]);
        let p = b.string(path);
        let url = b.class_msg("NSURL", "fileURLWithPath:", &[p]);
        let kind = b.string("SQLite");
        let store = b.msg(psc, "addPersistentStoreWithType:configuration:URL:options:error:", &[kind, 0, url, 0, 0]);
        assert_ne!(store, 0);
        let ctx = b.class_msg("NSManagedObjectContext", "alloc", &[]);
        let ctx = b.msg(ctx, "init", &[]);
        b.msg(ctx, "setPersistentStoreCoordinator:", &[psc]);
        ctx
    }

    fn fetch(b: &mut Bench, ctx: u32, name: &str, pred: u32) -> Vec<u32> {
        let n = b.string(name);
        let req = b.class_msg("NSFetchRequest", "fetchRequestWithEntityName:", &[n]);
        if pred != 0 {
            b.msg(req, "setPredicate:", &[pred]);
        }
        let arr = b.msg(ctx, "executeFetchRequest:error:", &[req, 0]);
        let count = b.msg(arr, "count", &[]);
        (0..count).map(|i| b.msg(arr, "objectAtIndex:", &[i])).collect()
    }

    fn count_of(b: &mut Bench, o: u32, key: &str) -> u32 {
        let k = b.string(key);
        let s = b.msg(o, "valueForKey:", &[k]);
        b.msg(s, "count", &[])
    }

    fn get(b: &mut Bench, o: u32, key: &str) -> u32 {
        let k = b.string(key);
        b.msg(o, "valueForKey:", &[k])
    }

    #[test]
    fn relationships_keep_inverses_apply_delete_rules_and_persist() {
        let mut b = Bench::new();
        let artist = entity(&mut b, "Artist");
        let song = entity(&mut b, "Song");
        let songs = relationship(&mut b, "songs", song, 0, 2);
        let owner = relationship(&mut b, "artist", artist, 1, 1);
        b.msg(songs, "setInverseRelationship:", &[owner]);
        b.msg(owner, "setInverseRelationship:", &[songs]);
        assert_eq!(b.msg(songs, "isToMany", &[]) & 0xff, 1);
        assert_eq!(b.msg(owner, "isToMany", &[]) & 0xff, 0);
        let name = attribute(&mut b, "name");
        let title = attribute(&mut b, "title");
        let props = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(props, "addObject:", &[name]);
        b.msg(props, "addObject:", &[songs]);
        b.msg(artist, "setProperties:", &[props]);
        let props = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(props, "addObject:", &[title]);
        b.msg(props, "addObject:", &[owner]);
        b.msg(song, "setProperties:", &[props]);
        let by = b.msg(artist, "relationshipsByName", &[]);
        assert_eq!(b.msg(by, "count", &[]), 1);
        let by = b.msg(artist, "attributesByName", &[]);
        assert_eq!(b.msg(by, "count", &[]), 1);
        let by = b.msg(artist, "propertiesByName", &[]);
        assert_eq!(b.msg(by, "count", &[]), 2);
        let model = b.class_msg("NSManagedObjectModel", "alloc", &[]);
        let model = b.msg(model, "init", &[]);
        let ents = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(ents, "addObject:", &[artist]);
        b.msg(ents, "addObject:", &[song]);
        b.msg(model, "setEntities:", &[ents]);
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.to_string(home).unwrap();
        let fm = b.class_msg("NSFileManager", "defaultManager", &[]);
        let dir = b.string(&format!("{home}/Documents"));
        b.msg(fm, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[dir, 1, 0, 0]);
        let path = format!("{home}/Documents/rel.sqlite");

        let ctx = open(&mut b, model, &path);
        let en = b.string("Artist");
        let a = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[en, ctx]);
        let v = b.string("Band");
        let k = b.string("name");
        b.msg(a, "setValue:forKey:", &[v, k]);
        let sn = b.string("Song");
        let s1 = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[sn, ctx]);
        let s2 = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[sn, ctx]);
        let k = b.string("artist");
        b.msg(s1, "setValue:forKey:", &[a, k]);
        assert_eq!(count_of(&mut b, a, "songs"), 1);
        let k = b.string("songs");
        let set = b.msg(a, "mutableSetValueForKey:", &[k]);
        b.msg(set, "addObject:", &[s2]);
        assert_eq!(b.msg(set, "count", &[]), 2);
        assert_eq!(get(&mut b, s2, "artist"), a);
        b.msg(a, "removeSongsObject:", &[s2]);
        assert_eq!(get(&mut b, s2, "artist"), 0);
        assert_eq!(count_of(&mut b, a, "songs"), 1);
        b.msg(a, "addSongsObject:", &[s2]);
        assert_eq!(b.msg(s2, "artist", &[]), a);
        assert_eq!(b.msg(ctx, "save:", &[0]) & 0xff, 1);

        let ctx = open(&mut b, model, &path);
        let artists = fetch(&mut b, ctx, "Artist", 0);
        assert_eq!(artists.len(), 1);
        let a = artists[0];
        assert_eq!(count_of(&mut b, a, "songs"), 2);
        let f = b.string("artist.name == %@");
        let v = b.string("Band");
        let args = b.class_msg("NSArray", "arrayWithObject:", &[v]);
        let pred = b.class_msg("NSPredicate", "predicateWithFormat:argumentArray:", &[f, args]);
        let found = fetch(&mut b, ctx, "Song", pred);
        assert_eq!(found.len(), 2);
        for s in &found {
            assert_eq!(get(&mut b, *s, "artist"), a);
        }
        b.msg(ctx, "deleteObject:", &[found[0]]);
        assert_eq!(count_of(&mut b, a, "songs"), 1);
        b.msg(ctx, "deleteObject:", &[a]);
        assert_eq!(b.msg(found[1], "isDeleted", &[]) & 0xff, 1);
        assert_eq!(b.msg(ctx, "save:", &[0]) & 0xff, 1);

        let ctx = open(&mut b, model, &path);
        assert_eq!(fetch(&mut b, ctx, "Artist", 0).len(), 0);
        assert_eq!(fetch(&mut b, ctx, "Song", 0).len(), 0);
    }

    fn model_with(b: &mut Bench, entities: &[u32]) -> u32 {
        let model = b.class_msg("NSManagedObjectModel", "alloc", &[]);
        let model = b.msg(model, "init", &[]);
        let ents = b.class_msg("NSMutableArray", "array", &[]);
        for e in entities {
            b.msg(ents, "addObject:", &[*e]);
        }
        b.msg(model, "setEntities:", &[ents]);
        model
    }

    #[test]
    fn merged_models_and_primitive_accessors() {
        let mut b = Bench::new();
        let artist = entity(&mut b, "Artist");
        let song = entity(&mut b, "Song");
        let songs = relationship(&mut b, "songs", song, 0, 2);
        let name = attribute(&mut b, "name");
        let props = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(props, "addObject:", &[name]);
        b.msg(props, "addObject:", &[songs]);
        b.msg(artist, "setProperties:", &[props]);
        let first = model_with(&mut b, &[artist]);
        let second = model_with(&mut b, &[song]);
        let both = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(both, "addObject:", &[first]);
        b.msg(both, "addObject:", &[second]);
        let merged = b.class_msg("NSManagedObjectModel", "modelByMergingModels:", &[both]);
        let by = b.msg(merged, "entitiesByName", &[]);
        assert_eq!(b.msg(by, "count", &[]), 2);

        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.to_string(home).unwrap();
        let fm = b.class_msg("NSFileManager", "defaultManager", &[]);
        let dir = b.string(&format!("{home}/Documents"));
        b.msg(fm, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[dir, 1, 0, 0]);
        let ctx = open(&mut b, merged, &format!("{home}/Documents/merged.sqlite"));
        let en = b.string("Artist");
        let a = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[en, ctx]);
        let v = b.string("Band");
        b.msg(a, "setPrimitiveName:", &[v]);
        let got = b.msg(a, "primitiveName", &[]);
        assert_eq!(b.to_string(got).as_deref(), Some("Band"));
        let named = get(&mut b, a, "name");
        assert_eq!(b.to_string(named).as_deref(), Some("Band"));
        let sn = b.string("Song");
        let s = b.class_msg("NSEntityDescription", "insertNewObjectForEntityForName:inManagedObjectContext:", &[sn, ctx]);
        let set = b.class_msg("NSSet", "setWithObject:", &[s]);
        b.msg(a, "setPrimitiveSongs:", &[set]);
        assert_eq!(count_of(&mut b, a, "songs"), 1);
        let prim = b.msg(a, "primitiveSongs", &[]);
        assert_eq!(b.msg(prim, "count", &[]), 1);
    }
}
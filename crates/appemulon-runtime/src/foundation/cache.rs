use crate::objc::{self, free_object, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CacheData {
    dict: Id,
    order: Vec<Id>,
    count_limit: u32,
    cost_limit: u32,
    name: Id,
    delegate: Id,
}

fn data(m: &mut Machine, this: Id) -> Id {
    if m.objc.host::<CacheData>(this).is_none() {
        let d = super::dictionary::new_mutable_dict(m, &[]);
        m.objc.set_host(this, CacheData { dict: d, order: Vec::new(), count_limit: 0, cost_limit: 0, name: NIL, delegate: NIL });
    }
    m.objc.host::<CacheData>(this).map(|c| c.dict).unwrap_or(0)
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this);
    m.ret_u32(this);
}

fn object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let d = data(m, this);
    let r = super::dictionary::get(m, d, key);
    m.ret_u32(r);
}

fn will_evict(m: &mut Machine, this: Id, obj: Id) {
    let d = m.objc.host::<CacheData>(this).map(|c| c.delegate).unwrap_or(NIL);
    if d != NIL && obj != NIL && objc::responds_to(m, d, "cache:willEvictObject:") {
        objc::msg(m, d, "cache:willEvictObject:", &[this, obj]);
    }
}

fn evict(m: &mut Machine, this: Id) {
    loop {
        let (limit, len, first, d) = match m.objc.host::<CacheData>(this) {
            Some(c) => (c.count_limit, c.order.len(), c.order.first().copied(), c.dict),
            None => return,
        };
        if limit == 0 || len as u32 <= limit {
            return;
        }
        let Some(k) = first else {
            return;
        };
        if let Some(c) = m.objc.host_mut::<CacheData>(this) {
            c.order.remove(0);
        }
        let v = super::dictionary::get(m, d, k);
        will_evict(m, this, v);
        objc::msg(m, d, "removeObjectForKey:", &[k]);
        objc::release(m, k);
    }
}

fn set_object_for_key(m: &mut Machine) {
    let (this, _sel, obj, key): (Id, Sel, Id, Id) = m.args();
    let d = data(m, this);
    let existing = super::dictionary::get(m, d, key);
    super::dictionary::set(m, d, key, obj);
    if existing == NIL {
        let k = objc::msg(m, key, "copy", &[]);
        if let Some(c) = m.objc.host_mut::<CacheData>(this) {
            c.order.push(k);
        }
    }
    evict(m, this);
}

fn set_object_for_key_cost(m: &mut Machine) {
    set_object_for_key(m)
}

fn remove_object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let d = data(m, this);
    let v = super::dictionary::get(m, d, key);
    will_evict(m, this, v);
    objc::msg(m, d, "removeObjectForKey:", &[key]);
    let order = m.objc.host::<CacheData>(this).map(|c| c.order.clone()).unwrap_or_default();
    for (i, k) in order.iter().enumerate() {
        if super::util::obj_equal(m, *k, key) {
            if let Some(c) = m.objc.host_mut::<CacheData>(this) {
                c.order.remove(i);
            }
            objc::release(m, *k);
            break;
        }
    }
}

fn remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data(m, this);
    for (_, v) in super::dictionary::entries(m, d) {
        will_evict(m, this, v);
    }
    objc::msg(m, d, "removeAllObjects", &[]);
    let order = m.objc.host_mut::<CacheData>(this).map(|c| std::mem::take(&mut c.order)).unwrap_or_default();
    super::util::release_all(m, &order);
}

fn set_count_limit(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, u32) = m.args();
    data(m, this);
    if let Some(c) = m.objc.host_mut::<CacheData>(this) {
        c.count_limit = n;
    }
    evict(m, this);
}

fn count_limit(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CacheData>(this).map(|c| c.count_limit).unwrap_or(0);
    m.ret_u32(r);
}

fn set_total_cost_limit(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, u32) = m.args();
    data(m, this);
    if let Some(d) = m.objc.host_mut::<CacheData>(this) {
        d.cost_limit = n;
    }
}

fn total_cost_limit(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this);
    let r = m.objc.host::<CacheData>(this).map(|d| d.cost_limit).unwrap_or(0);
    m.ret_u32(r);
}

fn set_name(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, Id) = m.args();
    data(m, this);
    let n = objc::msg(m, n, "copy", &[]);
    let old = m.objc.host_mut::<CacheData>(this).map(|c| std::mem::replace(&mut c.name, n));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CacheData>(this).map(|c| c.name).unwrap_or(0);
    m.ret_u32(r);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this);
    let r = m.objc.host::<CacheData>(this).map(|c| c.delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this);
    if let Some(c) = m.objc.host_mut::<CacheData>(this) {
        c.delegate = d;
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((d, order, n)) = m.objc.host::<CacheData>(this).map(|c| (c.dict, c.order.clone(), c.name)) {
        objc::release(m, d);
        objc::release(m, n);
        super::util::release_all(m, &order);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSCache",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("init", init),
        ("objectForKey:", object_for_key),
        ("setObject:forKey:", set_object_for_key),
        ("setObject:forKey:cost:", set_object_for_key_cost),
        ("removeObjectForKey:", remove_object_for_key),
        ("removeAllObjects", remove_all),
        ("setCountLimit:", set_count_limit),
        ("countLimit", count_limit),
        ("setTotalCostLimit:", set_total_cost_limit),
        ("totalCostLimit", total_cost_limit),
        ("setName:", set_name),
        ("name", name),
        ("delegate", delegate),
        ("setDelegate:", set_delegate),
        ("dealloc", dealloc),
    ],
}];

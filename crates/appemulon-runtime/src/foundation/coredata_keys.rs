use super::util::{obj_equal, obj_hash};
use crate::objc::{self, alloc_object, free_object, msg, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const NOT_FOUND: u32 = 0x7fff_ffff;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct KnownKeys {
    keys: Vec<Id>,
    buckets: HashMap<u32, Vec<usize>>,
    buffer: GuestPtr,
}

fn keys_of(m: &Machine, this: Id) -> Vec<Id> {
    m.objc.host::<KnownKeys>(this).map(|d| d.keys.clone()).unwrap_or_default()
}

fn strategy_alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let cls = if cls == objc::class_named(m, "NSKnownKeysMappingStrategy") { objc::class_named(m, "NSKnownKeysMappingStrategy1") } else { cls };
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn install(m: &mut Machine, this: Id, given: &[Id]) {
    if given.contains(&NIL) {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSKnownKeysMappingStrategy1 initForKeys:count:]: attempt to use a nil key");
    }
    let old = m.objc.host_mut::<KnownKeys>(this).map(std::mem::take);
    let mut table = KnownKeys::default();
    for &k in given {
        let k = msg(m, k, "copy", &[]);
        let h = obj_hash(m, k);
        table.buckets.entry(h).or_default().push(table.keys.len());
        table.keys.push(k);
    }
    table.buffer = m.heap.alloc((table.keys.len() as u32 * 4).max(4));
    for (i, k) in table.keys.iter().enumerate() {
        m.mem_mut().write_u32(table.buffer + i as u32 * 4, *k);
    }
    m.objc.set_host(this, table);
    if let Some(old) = old {
        discard(m, old);
    }
}

fn discard(m: &mut Machine, table: KnownKeys) {
    crate::foundation::util::release_all(m, &table.keys);
    if table.buffer != 0 {
        m.heap.free(table.buffer);
    }
}

fn init_for_keys(m: &mut Machine) {
    let (this, _sel, keys): (Id, Sel, Id) = m.args();
    let given = if keys == NIL { Vec::new() } else { super::array::items_of(m, keys) };
    install(m, this, &given);
    m.ret_u32(this);
}

fn init_for_keys_count(m: &mut Machine) {
    let (this, _sel, keys, count): (Id, Sel, GuestPtr, u32) = m.args();
    let given: Vec<Id> = if keys == 0 { Vec::new() } else { (0..count).map(|i| m.mem().read_u32(keys + i * 4)).collect() };
    install(m, this, &given);
    m.ret_u32(this);
}

fn index_of(m: &mut Machine, this: Id, key: Id) -> u32 {
    if key == NIL {
        return NOT_FOUND;
    }
    let h = obj_hash(m, key);
    let candidates: Vec<(usize, Id)> = m
        .objc
        .host::<KnownKeys>(this)
        .and_then(|d| d.buckets.get(&h).map(|v| v.iter().map(|&i| (i, d.keys[i])).collect()))
        .unwrap_or_default();
    for (i, k) in candidates {
        if obj_equal(m, k, key) {
            return i as u32;
        }
    }
    NOT_FOUND
}

fn index_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = index_of(m, this, key);
    m.ret_u32(r);
}

fn fast_index_for_known_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let same = m.objc.host::<KnownKeys>(this).and_then(|d| d.keys.iter().position(|&k| k == key));
    let r = match same {
        Some(i) => i as u32,
        None => msg(m, this, "indexForKey:", &[key]),
    };
    m.ret_u32(r);
}

fn keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<KnownKeys>(this).map(|d| d.buffer).unwrap_or(0);
    m.ret_u32(r);
}

fn length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<KnownKeys>(this).map(|d| d.keys.len() as u32).unwrap_or(0);
    m.ret_u32(r);
}

fn all_keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = keys_of(m, this);
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn count_by_enumerating(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = keys_of(m, this);
    super::array::fast_enumerate(m, this, &items, 0);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mine = keys_of(m, this);
    let r = match m.objc.host::<KnownKeys>(other).map(|d| d.keys.clone()) {
        _ if other == this => true,
        Some(theirs) if theirs.len() == mine.len() => {
            let mut same = true;
            for (a, b) in mine.iter().zip(&theirs) {
                if !obj_equal(m, *a, *b) {
                    same = false;
                    break;
                }
            }
            same
        }
        _ => false,
    };
    m.ret_bool(r);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<KnownKeys>(this).map(|d| d.keys.len() as u32).unwrap_or(0);
    m.ret_u32(r);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(table) = m.objc.host_mut::<KnownKeys>(this).map(std::mem::take) {
        discard(m, table);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSKnownKeysMappingStrategy",
        superclass: Some("NSObject"),
        class_methods: &[("alloc", strategy_alloc), ("allocWithZone:", strategy_alloc)],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "NSKnownKeysMappingStrategy1",
        superclass: Some("NSKnownKeysMappingStrategy"),
        class_methods: &[],
        instance_methods: &[
            ("initForKeys:", init_for_keys),
            ("initForKeys:count:", init_for_keys_count),
            ("indexForKey:", index_for_key),
            ("fastIndexForKnownKey:", fast_index_for_known_key),
            ("keys", keys),
            ("length", length),
            ("allKeys", all_keys),
            ("countByEnumeratingWithState:objects:count:", count_by_enumerating),
            ("isEqual:", is_equal),
            ("hash", hash),
            ("copyWithZone:", copy_with_zone),
            ("dealloc", dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    const NOT_FOUND: u32 = 0x7fff_ffff;

    fn strategy(b: &mut Bench, names: &[&str]) -> (u32, Vec<u32>) {
        let keys: Vec<u32> = names.iter().map(|n| b.string(n)).collect();
        let buf = b.alloc(4 * keys.len() as u32);
        for (i, k) in keys.iter().enumerate() {
            b.write(buf + 4 * i as u32, &k.to_le_bytes());
        }
        let arr = b.class_msg("NSArray", "arrayWithObjects:count:", &[buf, keys.len() as u32]);
        let s = b.class_msg("NSKnownKeysMappingStrategy", "alloc", &[]);
        let s = b.msg(s, "initForKeys:", &[arr]);
        let stored = b.msg(s, "keys", &[]);
        let stored = (0..keys.len() as u32).map(|i| b.read_u32(stored + 4 * i)).collect();
        (s, stored)
    }

    #[test]
    fn known_keys_map_each_key_to_its_index() {
        let mut b = Bench::new();
        let (s, stored) = strategy(&mut b, &["name", "age", "city"]);
        let cname = b.cstr("NSKnownKeysMappingStrategy1");
        let cls = b.call_u32("_objc_getClass", &[cname]);
        assert_eq!(b.msg(s, "class", &[]), cls);
        assert_eq!(b.msg(s, "length", &[]), 3);
        let age = b.string("age");
        assert_eq!(b.msg(s, "indexForKey:", &[age]), 1);
        assert_eq!(b.msg(s, "fastIndexForKnownKey:", &[age]), 1);
        assert_eq!(b.msg(s, "fastIndexForKnownKey:", &[stored[2]]), 2);
        assert_eq!(b.to_string(stored[0]).as_deref(), Some("name"));
        let other = b.string("zip");
        assert_eq!(b.msg(s, "indexForKey:", &[other]), NOT_FOUND);
        assert_eq!(b.msg(s, "fastIndexForKnownKey:", &[other]), NOT_FOUND);
        assert_eq!(b.msg(s, "indexForKey:", &[0]), NOT_FOUND);
        let all = b.msg(s, "allKeys", &[]);
        assert_eq!(b.msg(all, "count", &[]), 3);
        assert_eq!(b.msg(all, "objectAtIndex:", &[1]), stored[1]);
        let state = b.alloc(32);
        b.write(state, &[0; 32]);
        let out = b.alloc(16);
        assert_eq!(b.msg(s, "countByEnumeratingWithState:objects:count:", &[state, out, 4]), 3);
        assert_eq!(b.read_u32(b.read_u32(state + 4) + 8), stored[2]);
    }

    #[test]
    fn known_keys_from_a_buffer_compare_by_their_keys() {
        let mut b = Bench::new();
        let (s, _) = strategy(&mut b, &["x", "y"]);
        let keys = [b.string("x"), b.string("y")];
        let buf = b.alloc(8);
        b.write(buf, &keys[0].to_le_bytes());
        b.write(buf + 4, &keys[1].to_le_bytes());
        let t = b.class_msg("NSKnownKeysMappingStrategy", "alloc", &[]);
        let t = b.msg(t, "initForKeys:count:", &[buf, 2]);
        assert_eq!(b.msg(t, "length", &[]), 2);
        assert_eq!(b.msg(t, "indexForKey:", &[keys[1]]), 1);
        assert_eq!(b.msg(s, "isEqual:", &[t]) & 0xff, 1);
        assert_eq!(b.msg(s, "hash", &[]), b.msg(t, "hash", &[]));
        let (u, _) = strategy(&mut b, &["y", "x"]);
        assert_eq!(b.msg(s, "isEqual:", &[u]) & 0xff, 0);
        assert_eq!(b.msg(t, "copy", &[]), t);
    }
}

use super::util::{obj_equal, obj_hash};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
struct UuidData([u8; 16]);

fn parse_uuid(s: &str) -> Option<[u8; 16]> {
    let groups: Vec<&str> = s.split('-').collect();
    if groups.len() != 5 || [8, 4, 4, 4, 12].iter().zip(&groups).any(|(n, g)| g.len() != *n) {
        return None;
    }
    let hex: String = groups.concat();
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn uuid_string(b: &[u8; 16]) -> String {
    let h: Vec<String> = b.iter().map(|x| format!("{x:02X}")).collect();
    format!("{}-{}-{}-{}-{}", h[0..4].concat(), h[4..6].concat(), h[6..8].concat(), h[8..10].concat(), h[10..16].concat())
}

fn uuid_bytes(m: &Machine, o: Id) -> [u8; 16] {
    m.objc.host::<UuidData>(o).map(|d| d.0).unwrap_or([0; 16])
}

fn c_uuid(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    let b = crate::frameworks::cf::random_bytes(m);
    m.objc.set_host(o, UuidData(b));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn i_uuid_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = crate::frameworks::cf::random_bytes(m);
    m.objc.set_host(this, UuidData(b));
    m.ret_u32(this);
}

fn i_uuid_init_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = if s == NIL { String::new() } else { super::string::to_rust(m, s) };
    match parse_uuid(&text) {
        Some(b) => {
            m.objc.set_host(this, UuidData(b));
            m.ret_u32(this);
        }
        None => {
            objc::release(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn i_uuid_init_bytes(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    let mut b = [0u8; 16];
    b.copy_from_slice(m.mem().bytes(p, 16));
    m.objc.set_host(this, UuidData(b));
    m.ret_u32(this);
}

fn i_uuid_get_bytes(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    let b = uuid_bytes(m, this);
    m.mem_mut().write_bytes(p, &b);
}

fn i_uuid_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = uuid_string(&uuid_bytes(m, this));
    let r = super::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn i_uuid_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = format!("<__NSConcreteUUID {this:#x}> {}", uuid_string(&uuid_bytes(m, this)));
    let r = super::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn i_uuid_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && objc::is_kind_of(m, other, "NSUUID") && uuid_bytes(m, this) == uuid_bytes(m, other);
    m.ret_bool(r);
}

fn i_uuid_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = uuid_bytes(m, this);
    let r = b.chunks(4).fold(0u32, |h, c| h.rotate_left(5) ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
    m.ret_u32(r);
}

fn i_copy_retain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

const MEM_STRONG: u32 = 0;
const MEM_ZEROING_WEAK: u32 = 1;
const MEM_OPAQUE: u32 = 2;
const MEM_WEAK: u32 = 5;
const PERS_OBJECT: u32 = 0;
const PERS_OPAQUE: u32 = 0x100;
const PERS_POINTER: u32 = 0x200;
const PERS_INTEGER: u32 = 0x500;
const COPY_IN: u32 = 0x10000;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Ref {
    Strong(Id),
    Weak(GuestPtr),
    Raw(u32),
}

fn validate_options(m: &mut Machine, opts: u32, what: &str) {
    let mem = opts & 0xff;
    let pers = opts & 0xff00;
    if !matches!(mem, MEM_STRONG | MEM_ZEROING_WEAK | MEM_OPAQUE | MEM_WEAK) || !matches!(pers, PERS_OBJECT | PERS_OPAQUE | PERS_POINTER | PERS_INTEGER) || opts & !(0xffff | COPY_IN) != 0 {
        m.crash(&format!("{what} with NSPointerFunctionsOptions {opts:#x} is not implemented"));
    }
}

fn is_object(opts: u32) -> bool {
    matches!(opts & 0xff00, PERS_OBJECT | PERS_POINTER)
}

fn make_ref(m: &mut Machine, v: u32, opts: u32) -> Ref {
    match opts & 0xff {
        MEM_ZEROING_WEAK | MEM_WEAK if is_object(opts) => {
            let slot = m.heap.alloc(4);
            m.mem_mut().write_u32(slot, v);
            if v != NIL {
                m.objc.weak_refs.entry(v).or_default().push(slot);
            }
            Ref::Weak(slot)
        }
        MEM_STRONG if is_object(opts) => {
            let o = if opts & COPY_IN != 0 && v != NIL { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            Ref::Strong(o)
        }
        _ => Ref::Raw(v),
    }
}

fn ref_get(m: &Machine, r: Ref) -> u32 {
    match r {
        Ref::Strong(o) => o,
        Ref::Weak(slot) => m.mem().read_u32(slot),
        Ref::Raw(v) => v,
    }
}

fn drop_ref(m: &mut Machine, r: Ref) {
    match r {
        Ref::Strong(o) => objc::release(m, o),
        Ref::Weak(slot) => {
            let v = m.mem().read_u32(slot);
            if v != NIL {
                if let Some(list) = m.objc.weak_refs.get_mut(&v) {
                    list.retain(|s| *s != slot);
                }
            }
            m.heap.free(slot);
        }
        Ref::Raw(_) => {}
    }
}

fn same(m: &mut Machine, a: u32, b: u32, opts: u32) -> bool {
    if opts & 0xff00 == PERS_OBJECT && a != 0 && b != 0 {
        obj_equal(m, a, b)
    } else {
        a == b
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct HashTable {
    opts: u32,
    items: Vec<Ref>,
    mutations: u32,
}

fn hash_live(m: &mut Machine, this: Id) -> Vec<u32> {
    let Some(t) = m.objc.host::<HashTable>(this) else { return Vec::new() };
    let items = t.items.clone();
    let mut live = Vec::new();
    let mut dead = Vec::new();
    for (i, r) in items.iter().enumerate() {
        let v = ref_get(m, *r);
        if matches!(r, Ref::Weak(_)) && v == NIL {
            dead.push(i);
        } else {
            live.push(v);
        }
    }
    for i in dead.into_iter().rev() {
        let r = m.objc.host_mut::<HashTable>(this).map(|t| t.items.remove(i));
        if let Some(r) = r {
            drop_ref(m, r);
        }
    }
    live
}

fn hash_setup(m: &mut Machine, o: Id, opts: u32) {
    validate_options(m, opts, "NSHashTable");
    m.objc.set_host(o, HashTable { opts, items: Vec::new(), mutations: 0 });
}

fn c_hash_weak(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    hash_setup(m, o, MEM_WEAK);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_hash_with_options(m: &mut Machine) {
    let (cls, _sel, opts): (Class, Sel, u32) = m.args();
    let o = alloc_object(m, cls);
    hash_setup(m, o, opts);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn i_hash_init_options(m: &mut Machine) {
    let (this, _sel, opts, _cap): (Id, Sel, u32, u32) = m.args();
    hash_setup(m, this, opts);
    m.ret_u32(this);
}

fn i_hash_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    hash_setup(m, this, MEM_STRONG);
    m.ret_u32(this);
}

fn hash_find(m: &mut Machine, this: Id, v: u32) -> Option<usize> {
    let opts = m.objc.host::<HashTable>(this)?.opts;
    let items = m.objc.host::<HashTable>(this)?.items.clone();
    for (i, r) in items.iter().enumerate() {
        let cur = ref_get(m, *r);
        if cur != NIL && same(m, cur, v, opts) {
            return Some(i);
        }
    }
    None
}

fn i_hash_add(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    if v == NIL {
        return;
    }
    hash_live(m, this);
    if hash_find(m, this, v).is_some() {
        return;
    }
    let opts = m.objc.host::<HashTable>(this).map(|t| t.opts).unwrap_or(0);
    let r = make_ref(m, v, opts);
    if let Some(t) = m.objc.host_mut::<HashTable>(this) {
        t.items.push(r);
        t.mutations += 1;
    }
}

fn i_hash_remove(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    if let Some(i) = hash_find(m, this, v) {
        let r = m.objc.host_mut::<HashTable>(this).map(|t| {
            t.mutations += 1;
            t.items.remove(i)
        });
        if let Some(r) = r {
            drop_ref(m, r);
        }
    }
}

fn i_hash_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host_mut::<HashTable>(this).map(|t| {
        t.mutations += 1;
        std::mem::take(&mut t.items)
    });
    for r in items.unwrap_or_default() {
        drop_ref(m, r);
    }
}

fn i_hash_contains(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let r = v != NIL && hash_find(m, this, v).is_some();
    m.ret_bool(r);
}

fn i_hash_member(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let r = match hash_find(m, this, v) {
        Some(i) => {
            let r = m.objc.host::<HashTable>(this).map(|t| t.items[i]);
            r.map(|r| ref_get(m, r)).unwrap_or(NIL)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn i_hash_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = hash_live(m, this).len() as u32;
    m.ret_u32(r);
}

fn i_hash_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live = hash_live(m, this);
    let r = super::array::new_array_autoreleased(m, &live);
    m.ret_u32(r);
}

fn i_hash_any(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = hash_live(m, this).first().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn i_hash_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live = hash_live(m, this);
    let r = super::enumerator::new_enumerator(m, live);
    m.ret_u32(r);
}

fn i_hash_set(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live = hash_live(m, this);
    let cls = objc::class_named(m, "NSSet");
    let arr = super::array::new_array_autoreleased(m, &live);
    let r = msg(m, cls, "setWithArray:", &[arr]);
    m.ret_u32(r);
}

fn i_hash_fast(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live = hash_live(m, this);
    let muts = m.objc.host::<HashTable>(this).map(|t| t.mutations).unwrap_or(0);
    super::array::fast_enumerate(m, this, &live, muts);
}

fn i_hash_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host_mut::<HashTable>(this).map(|t| std::mem::take(&mut t.items)).unwrap_or_default();
    for r in items {
        drop_ref(m, r);
    }
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PointerArray {
    opts: u32,
    items: Vec<Ref>,
    mutations: u32,
}

fn pa_setup(m: &mut Machine, this: Id, opts: u32) {
    validate_options(m, opts, "NSPointerArray");
    m.objc.set_host(this, PointerArray { opts, items: Vec::new(), mutations: 0 });
}

fn pa<'a>(m: &'a mut Machine, this: Id) -> &'a mut PointerArray {
    if m.objc.host::<PointerArray>(this).is_none() {
        pa_setup(m, this, MEM_STRONG);
    }
    m.objc.host_mut::<PointerArray>(this).expect("pointer array")
}

fn pa_values(m: &mut Machine, this: Id) -> Vec<u32> {
    let items = pa(m, this).items.clone();
    items.iter().map(|r| ref_get(m, *r)).collect()
}

fn pa_check(m: &mut Machine, this: Id, index: u32, limit: usize, what: &str) {
    if index as usize >= limit {
        let n = pa(m, this).items.len();
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSConcretePointerArray {what}]: attempt to access pointer at index {index} beyond bounds {n}"));
    }
}

fn c_pa_with_options(m: &mut Machine, opts: u32) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    pa_setup(m, o, opts);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn c_pa_strong(m: &mut Machine) {
    c_pa_with_options(m, MEM_STRONG)
}

fn c_pa_weak(m: &mut Machine) {
    c_pa_with_options(m, MEM_WEAK)
}

fn c_pa_options(m: &mut Machine) {
    let (_cls, _sel, opts): (Class, Sel, u32) = m.args();
    c_pa_with_options(m, opts)
}

fn i_pa_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    pa_setup(m, this, MEM_STRONG);
    m.ret_u32(this);
}

fn i_pa_init_options(m: &mut Machine) {
    let (this, _sel, opts): (Id, Sel, u32) = m.args();
    pa_setup(m, this, opts);
    m.ret_u32(this);
}

fn i_pa_add(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, u32) = m.args();
    let opts = pa(m, this).opts;
    let r = make_ref(m, p, opts);
    let a = pa(m, this);
    a.items.push(r);
    a.mutations += 1;
}

fn i_pa_insert(m: &mut Machine) {
    let (this, _sel, p, index): (Id, Sel, u32, u32) = m.args();
    let n = pa(m, this).items.len();
    pa_check(m, this, index, n + 1, "insertPointer:atIndex:");
    let opts = pa(m, this).opts;
    let r = make_ref(m, p, opts);
    let a = pa(m, this);
    a.items.insert(index as usize, r);
    a.mutations += 1;
}

fn i_pa_remove(m: &mut Machine) {
    let (this, _sel, index): (Id, Sel, u32) = m.args();
    let n = pa(m, this).items.len();
    pa_check(m, this, index, n, "removePointerAtIndex:");
    let a = pa(m, this);
    let r = a.items.remove(index as usize);
    a.mutations += 1;
    drop_ref(m, r);
}

fn i_pa_replace(m: &mut Machine) {
    let (this, _sel, index, p): (Id, Sel, u32, u32) = m.args();
    let n = pa(m, this).items.len();
    pa_check(m, this, index, n, "replacePointerAtIndex:withPointer:");
    let opts = pa(m, this).opts;
    let r = make_ref(m, p, opts);
    let a = pa(m, this);
    let old = std::mem::replace(&mut a.items[index as usize], r);
    a.mutations += 1;
    drop_ref(m, old);
}

fn i_pa_at(m: &mut Machine) {
    let (this, _sel, index): (Id, Sel, u32) = m.args();
    let n = pa(m, this).items.len();
    pa_check(m, this, index, n, "pointerAtIndex:");
    let r = pa(m, this).items[index as usize];
    let v = ref_get(m, r);
    m.ret_u32(v);
}

fn i_pa_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = pa(m, this).items.len() as u32;
    m.ret_u32(n);
}

fn i_pa_set_count(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, u32) = m.args();
    let a = pa(m, this);
    a.mutations += 1;
    if (n as usize) < a.items.len() {
        let gone: Vec<Ref> = a.items.drain(n as usize..).collect();
        for r in gone {
            drop_ref(m, r);
        }
    } else {
        a.items.resize(n as usize, Ref::Raw(0));
    }
}

fn i_pa_compact(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = std::mem::take(&mut pa(m, this).items);
    let mut kept = Vec::new();
    for r in items {
        if ref_get(m, r) == 0 {
            drop_ref(m, r);
        } else {
            kept.push(r);
        }
    }
    let a = pa(m, this);
    a.items = kept;
    a.mutations += 1;
}

fn i_pa_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live: Vec<u32> = pa_values(m, this).into_iter().filter(|v| *v != 0).collect();
    let r = super::array::new_array_autoreleased(m, &live);
    m.ret_u32(r);
}

fn i_pa_fast(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let values = pa_values(m, this);
    let muts = pa(m, this).mutations;
    super::array::fast_enumerate(m, this, &values, muts);
}

fn i_pa_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host_mut::<PointerArray>(this).map(|t| std::mem::take(&mut t.items)).unwrap_or_default();
    for r in items {
        drop_ref(m, r);
    }
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MapTable {
    key_opts: u32,
    value_opts: u32,
    entries: Vec<(Ref, Ref)>,
    mutations: u32,
}

fn map_setup(m: &mut Machine, o: Id, key_opts: u32, value_opts: u32) {
    validate_options(m, key_opts, "NSMapTable keys");
    validate_options(m, value_opts, "NSMapTable values");
    m.objc.set_host(o, MapTable { key_opts, value_opts, entries: Vec::new(), mutations: 0 });
}

fn map_live(m: &mut Machine, this: Id) -> Vec<(u32, u32)> {
    let Some(t) = m.objc.host::<MapTable>(this) else { return Vec::new() };
    let entries = t.entries.clone();
    let mut live = Vec::new();
    let mut dead = Vec::new();
    for (i, (k, v)) in entries.iter().enumerate() {
        let kk = ref_get(m, *k);
        let vv = ref_get(m, *v);
        if (matches!(k, Ref::Weak(_)) && kk == NIL) || (matches!(v, Ref::Weak(_)) && vv == NIL) {
            dead.push(i);
        } else {
            live.push((kk, vv));
        }
    }
    for i in dead.into_iter().rev() {
        let e = m.objc.host_mut::<MapTable>(this).map(|t| t.entries.remove(i));
        if let Some((k, v)) = e {
            drop_ref(m, k);
            drop_ref(m, v);
        }
    }
    live
}

fn map_find(m: &mut Machine, this: Id, key: u32) -> Option<usize> {
    let opts = m.objc.host::<MapTable>(this)?.key_opts;
    let entries = m.objc.host::<MapTable>(this)?.entries.clone();
    for (i, (k, _)) in entries.iter().enumerate() {
        let cur = ref_get(m, *k);
        if cur != NIL && same(m, cur, key, opts) {
            return Some(i);
        }
    }
    None
}

macro_rules! map_ctor {
    ($f:ident, $k:expr, $v:expr) => {
        fn $f(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let o = alloc_object(m, cls);
            map_setup(m, o, $k, $v);
            let r = autorelease(m, o);
            m.ret_u32(r);
        }
    };
}

map_ctor!(c_map_strong_strong, MEM_STRONG, MEM_STRONG);
map_ctor!(c_map_weak_strong, MEM_WEAK, MEM_STRONG);
map_ctor!(c_map_strong_weak, MEM_STRONG, MEM_WEAK);
map_ctor!(c_map_weak_weak, MEM_WEAK, MEM_WEAK);

fn c_map_with_options(m: &mut Machine) {
    let (cls, _sel, k, v): (Class, Sel, u32, u32) = m.args();
    let o = alloc_object(m, cls);
    map_setup(m, o, k, v);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn i_map_init_options(m: &mut Machine) {
    let (this, _sel, k, v, _cap): (Id, Sel, u32, u32, u32) = m.args();
    map_setup(m, this, k, v);
    m.ret_u32(this);
}

fn i_map_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    map_setup(m, this, MEM_STRONG, MEM_STRONG);
    m.ret_u32(this);
}

fn i_map_object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    map_live(m, this);
    let r = match map_find(m, this, key) {
        Some(i) => {
            let v = m.objc.host::<MapTable>(this).map(|t| t.entries[i].1);
            v.map(|v| ref_get(m, v)).unwrap_or(NIL)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn map_remove(m: &mut Machine, this: Id, key: u32) {
    if let Some(i) = map_find(m, this, key) {
        let e = m.objc.host_mut::<MapTable>(this).map(|t| {
            t.mutations += 1;
            t.entries.remove(i)
        });
        if let Some((k, v)) = e {
            drop_ref(m, k);
            drop_ref(m, v);
        }
    }
}

fn i_map_set(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    if key == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSMapTable setObject:forKey:]: key is nil");
    }
    if value == NIL {
        map_remove(m, this, key);
        return;
    }
    let (ko, vo) = m.objc.host::<MapTable>(this).map(|t| (t.key_opts, t.value_opts)).unwrap_or((0, 0));
    let v = make_ref(m, value, vo);
    match map_find(m, this, key) {
        Some(i) => {
            let old = m.objc.host_mut::<MapTable>(this).map(|t| {
                t.mutations += 1;
                std::mem::replace(&mut t.entries[i].1, v)
            });
            if let Some(old) = old {
                drop_ref(m, old);
            }
        }
        None => {
            let k = make_ref(m, key, ko);
            if let Some(t) = m.objc.host_mut::<MapTable>(this) {
                t.entries.push((k, v));
                t.mutations += 1;
            }
        }
    }
}

fn i_map_remove(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    map_remove(m, this, key);
}

fn i_map_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let entries = m.objc.host_mut::<MapTable>(this).map(|t| {
        t.mutations += 1;
        std::mem::take(&mut t.entries)
    });
    for (k, v) in entries.unwrap_or_default() {
        drop_ref(m, k);
        drop_ref(m, v);
    }
}

fn i_map_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = map_live(m, this).len() as u32;
    m.ret_u32(r);
}

fn i_map_key_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys: Vec<Id> = map_live(m, this).into_iter().map(|e| e.0).collect();
    let r = super::enumerator::new_enumerator(m, keys);
    m.ret_u32(r);
}

fn i_map_object_enumerator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vals: Vec<Id> = map_live(m, this).into_iter().map(|e| e.1).collect();
    let r = super::enumerator::new_enumerator(m, vals);
    m.ret_u32(r);
}

fn i_map_dictionary(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live = map_live(m, this);
    let d = super::dictionary::new_dict(m, &live);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn i_map_fast(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys: Vec<Id> = map_live(m, this).into_iter().map(|e| e.0).collect();
    let muts = m.objc.host::<MapTable>(this).map(|t| t.mutations).unwrap_or(0);
    super::array::fast_enumerate(m, this, &keys, muts);
}

fn i_map_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let entries = m.objc.host_mut::<MapTable>(this).map(|t| std::mem::take(&mut t.entries)).unwrap_or_default();
    for (k, v) in entries {
        drop_ref(m, k);
        drop_ref(m, v);
    }
    free_object(m, this);
}

fn i_hash_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let live = hash_live(m, this);
    let mut h = live.len() as u32;
    for o in live {
        h ^= obj_hash(m, o);
    }
    m.ret_u32(h);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSPointerArray",
        superclass: Some("NSObject"),
        class_methods: &[
            ("strongObjectsPointerArray", c_pa_strong),
            ("pointerArrayWithStrongObjects", c_pa_strong),
            ("weakObjectsPointerArray", c_pa_weak),
            ("pointerArrayWithWeakObjects", c_pa_weak),
            ("pointerArrayWithOptions:", c_pa_options),
        ],
        instance_methods: &[
            ("init", i_pa_init),
            ("initWithOptions:", i_pa_init_options),
            ("addPointer:", i_pa_add),
            ("insertPointer:atIndex:", i_pa_insert),
            ("removePointerAtIndex:", i_pa_remove),
            ("replacePointerAtIndex:withPointer:", i_pa_replace),
            ("pointerAtIndex:", i_pa_at),
            ("count", i_pa_count),
            ("setCount:", i_pa_set_count),
            ("compact", i_pa_compact),
            ("allObjects", i_pa_all),
            ("countByEnumeratingWithState:objects:count:", i_pa_fast),
            ("dealloc", i_pa_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSUUID",
        superclass: Some("NSObject"),
        class_methods: &[("UUID", c_uuid)],
        instance_methods: &[
            ("init", i_uuid_init),
            ("initWithUUIDString:", i_uuid_init_string),
            ("initWithUUIDBytes:", i_uuid_init_bytes),
            ("getUUIDBytes:", i_uuid_get_bytes),
            ("UUIDString", i_uuid_string),
            ("description", i_uuid_description),
            ("isEqual:", i_uuid_equal),
            ("hash", i_uuid_hash),
            ("copyWithZone:", i_copy_retain),
        ],
    },
    ClassTemplate {
        name: "NSHashTable",
        superclass: Some("NSObject"),
        class_methods: &[
            ("weakObjectsHashTable", c_hash_weak),
            ("hashTableWithWeakObjects", c_hash_weak),
            ("hashTableWithOptions:", c_hash_with_options),
        ],
        instance_methods: &[
            ("init", i_hash_init),
            ("initWithOptions:capacity:", i_hash_init_options),
            ("addObject:", i_hash_add),
            ("removeObject:", i_hash_remove),
            ("removeAllObjects", i_hash_remove_all),
            ("containsObject:", i_hash_contains),
            ("member:", i_hash_member),
            ("count", i_hash_count),
            ("allObjects", i_hash_all),
            ("anyObject", i_hash_any),
            ("objectEnumerator", i_hash_enumerator),
            ("setRepresentation", i_hash_set),
            ("hash", i_hash_hash),
            ("countByEnumeratingWithState:objects:count:", i_hash_fast),
            ("dealloc", i_hash_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSMapTable",
        superclass: Some("NSObject"),
        class_methods: &[
            ("strongToStrongObjectsMapTable", c_map_strong_strong),
            ("weakToStrongObjectsMapTable", c_map_weak_strong),
            ("strongToWeakObjectsMapTable", c_map_strong_weak),
            ("weakToWeakObjectsMapTable", c_map_weak_weak),
            ("mapTableWithStrongToStrongObjects", c_map_strong_strong),
            ("mapTableWithWeakToStrongObjects", c_map_weak_strong),
            ("mapTableWithStrongToWeakObjects", c_map_strong_weak),
            ("mapTableWithWeakToWeakObjects", c_map_weak_weak),
            ("mapTableWithKeyOptions:valueOptions:", c_map_with_options),
        ],
        instance_methods: &[
            ("init", i_map_init),
            ("initWithKeyOptions:valueOptions:capacity:", i_map_init_options),
            ("objectForKey:", i_map_object_for_key),
            ("setObject:forKey:", i_map_set),
            ("removeObjectForKey:", i_map_remove),
            ("removeAllObjects", i_map_remove_all),
            ("count", i_map_count),
            ("keyEnumerator", i_map_key_enumerator),
            ("objectEnumerator", i_map_object_enumerator),
            ("dictionaryRepresentation", i_map_dictionary),
            ("countByEnumeratingWithState:objects:count:", i_map_fast),
            ("dealloc", i_map_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn pointer_array_keeps_order_nulls_and_drops_weak_entries() {
        let mut b = Bench::new();
        let pa = b.class_msg("NSPointerArray", "strongObjectsPointerArray", &[]);
        let one = b.string("one");
        let two = b.string("two");
        b.msg(pa, "addPointer:", &[one]);
        b.msg(pa, "addPointer:", &[0]);
        b.msg(pa, "insertPointer:atIndex:", &[two, 0]);
        assert_eq!(b.msg(pa, "count", &[]), 3);
        assert_eq!(b.msg(pa, "pointerAtIndex:", &[0]), two);
        assert_eq!(b.msg(pa, "pointerAtIndex:", &[1]), one);
        assert_eq!(b.msg(pa, "pointerAtIndex:", &[2]), 0);
        let all = b.msg(pa, "allObjects", &[]);
        assert_eq!(b.msg(all, "count", &[]), 2);
        b.msg(pa, "compact", &[]);
        assert_eq!(b.msg(pa, "count", &[]), 2);
        b.msg(pa, "setCount:", &[4]);
        assert_eq!(b.msg(pa, "pointerAtIndex:", &[3]), 0);
        b.msg(pa, "removePointerAtIndex:", &[0]);
        assert_eq!(b.msg(pa, "pointerAtIndex:", &[0]), one);

        let weak = b.class_msg("NSPointerArray", "weakObjectsPointerArray", &[]);
        let obj = b.class_msg("NSObject", "new", &[]);
        b.msg(weak, "addPointer:", &[obj]);
        assert_eq!(b.msg(weak, "pointerAtIndex:", &[0]), obj);
        b.msg(obj, "release", &[]);
        assert_eq!(b.msg(weak, "pointerAtIndex:", &[0]), 0);
        assert_eq!(b.msg(weak, "count", &[]), 1);
    }

    #[test]
    fn set_from_c_array_reset_bytes_and_normalization() {
        let mut b = Bench::new();
        let x = b.string("x");
        let y = b.string("y");
        let buf = b.alloc(12);
        b.write(buf, &[x.to_le_bytes(), y.to_le_bytes(), x.to_le_bytes()].concat());
        let set = b.class_msg("NSSet", "setWithObjects:count:", &[buf, 3]);
        assert_eq!(b.msg(set, "count", &[]), 2);

        let d = b.data(&[1, 2, 3, 4]);
        let md = b.msg(d, "mutableCopy", &[]);
        b.msg(md, "resetBytesInRange:", &[2, 4]);
        assert_eq!(b.data_bytes(md).unwrap(), vec![1, 2, 0, 0, 0, 0]);

        let s = b.string("e\u{301}");
        let pre = b.msg(s, "precomposedStringWithCanonicalMapping", &[]);
        assert_eq!(b.to_string(pre).unwrap(), "\u{e9}");
        let de = b.msg(pre, "decomposedStringWithCanonicalMapping", &[]);
        assert_eq!(b.to_string(de).unwrap(), "e\u{301}");
        let fi = b.string("\u{fb01}");
        let k = b.msg(fi, "precomposedStringWithCompatibilityMapping", &[]);
        assert_eq!(b.to_string(k).unwrap(), "fi");
    }
}

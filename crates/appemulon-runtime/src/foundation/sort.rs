use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SortDescriptor {
    key: Id,
    ascending: bool,
    selector: Sel,
    #[serde(default)]
    comparator: GuestPtr,
}

pub fn compare_with_descriptors(m: &mut Machine, descs: &[Id], a: Id, b: Id) -> i32 {
    for d in descs {
        let Some((key, asc, s, block)) = m.objc.host::<SortDescriptor>(*d).map(|x| (x.key, x.ascending, x.selector, x.comparator)) else {
            continue;
        };
        let (va, vb) = if key == NIL {
            (a, b)
        } else {
            (
                objc::msg(m, a, "valueForKeyPath:", &[key]),
                objc::msg(m, b, "valueForKeyPath:", &[key]),
            )
        };
        let c = if block != 0 {
            super::util::call_block(m, block, &[va, vb]) as i32
        } else if va == NIL && vb == NIL {
            0
        } else if va == NIL {
            -1
        } else if vb == NIL {
            1
        } else {
            objc::msg_send(m, va, s, &[vb]).0 as i32
        };
        if c != 0 {
            return if asc { c } else { -c };
        }
    }
    0
}

fn make(m: &mut Machine, this: Id, key: Id, asc: bool, s: Sel, comparator: GuestPtr) -> Id {
    let key = if key == NIL { NIL } else { objc::msg(m, key, "copy", &[]) };
    let comparator = crate::libc::blocks::copy_block(m, comparator);
    m.objc.set_host(this, SortDescriptor { key, ascending: asc, selector: s, comparator });
    this
}

fn sort_descriptor_with_key(m: &mut Machine) {
    let (cls, _sel, key, asc): (Class, Sel, Id, bool) = m.args();
    let s = objc::sel(m, "compare:");
    let o = alloc_object(m, cls);
    make(m, o, key, asc, s, 0);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn sort_descriptor_with_key_selector(m: &mut Machine) {
    let (cls, _sel, key, asc, s): (Class, Sel, Id, bool, Sel) = m.args();
    let o = alloc_object(m, cls);
    make(m, o, key, asc, s, 0);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn sort_descriptor_with_key_comparator(m: &mut Machine) {
    let (cls, _sel, key, asc, block): (Class, Sel, Id, bool, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    make(m, o, key, asc, 0, block);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_key(m: &mut Machine) {
    let (this, _sel, key, asc): (Id, Sel, Id, bool) = m.args();
    let s = objc::sel(m, "compare:");
    let r = make(m, this, key, asc, s, 0);
    m.ret_u32(r);
}

fn init_with_key_selector(m: &mut Machine) {
    let (this, _sel, key, asc, s): (Id, Sel, Id, bool, Sel) = m.args();
    let r = make(m, this, key, asc, s, 0);
    m.ret_u32(r);
}

fn init_with_key_comparator(m: &mut Machine) {
    let (this, _sel, key, asc, block): (Id, Sel, Id, bool, GuestPtr) = m.args();
    let r = make(m, this, key, asc, 0, block);
    m.ret_u32(r);
}

fn comparator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<SortDescriptor>(this).map(|d| d.comparator).unwrap_or(0);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((k, block)) = m.objc.host::<SortDescriptor>(this).map(|d| (d.key, d.comparator)) {
        objc::release(m, k);
        crate::libc::blocks::release_block(m, block);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSSortDescriptor",
    superclass: Some("NSObject"),
    class_methods: &[
        ("sortDescriptorWithKey:ascending:", sort_descriptor_with_key),
        ("sortDescriptorWithKey:ascending:selector:", sort_descriptor_with_key_selector),
        ("sortDescriptorWithKey:ascending:comparator:", sort_descriptor_with_key_comparator),
    ],
    instance_methods: &[
        ("initWithKey:ascending:", init_with_key),
        ("initWithKey:ascending:selector:", init_with_key_selector),
        ("initWithKey:ascending:comparator:", init_with_key_comparator),
        ("comparator", comparator),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::objc::Id;
    use crate::testbench::Bench;
    use crate::Machine;

    fn by_length(m: &mut Machine) {
        let (_block, a, b): (u32, Id, Id) = m.args();
        let la = crate::foundation::string::to_rust(m, a).len();
        let lb = crate::foundation::string::to_rust(m, b).len();
        m.ret_i32(la.cmp(&lb) as i32);
    }

    #[test]
    fn comparator_descriptors_sort_by_the_block() {
        let mut b = Bench::new();
        let invoke = crate::dyld::host_fn_trampoline(&mut b.m, "test.by_length", by_length);
        let desc = b.alloc(8);
        b.write(desc, &[0, 0, 0, 0, 20, 0, 0, 0]);
        let block = b.alloc(20);
        let words = [0u32, 1 << 28, 0, invoke, desc];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.write(block, &bytes);
        let items: Vec<Id> = ["ccc", "a", "bb"].iter().map(|s| b.string(s)).collect();
        let arr = crate::foundation::array::new_array_autoreleased(&mut b.m, &items);
        let d = b.class_msg("NSSortDescriptor", "sortDescriptorWithKey:ascending:comparator:", &[0, 0, block]);
        assert_eq!(b.msg(d, "comparator", &[]), block);
        let descs = crate::foundation::array::new_array_autoreleased(&mut b.m, &[d]);
        let sorted = b.msg(arr, "sortedArrayUsingDescriptors:", &[descs]);
        let out: Vec<String> = crate::foundation::array::items_of(&mut b.m, sorted).into_iter().map(|s| b.to_string(s).unwrap_or_default()).collect();
        assert_eq!(out, ["ccc", "bb", "a"]);
        let mut dict = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        for (k, v) in [("x", "zzz"), ("y", "z"), ("z", "zz")] {
            let (k, v) = (b.string(k), b.string(v));
            b.msg(dict, "setObject:forKey:", &[v, k]);
        }
        dict = b.msg(dict, "copy", &[]);
        let keys = b.msg(dict, "keysSortedByValueWithOptions:usingComparator:", &[16, block]);
        let out: Vec<String> = crate::foundation::array::items_of(&mut b.m, keys).into_iter().map(|s| b.to_string(s).unwrap_or_default()).collect();
        assert_eq!(out, ["y", "z", "x"]);
    }
}

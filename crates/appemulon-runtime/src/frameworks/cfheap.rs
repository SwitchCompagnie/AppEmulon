use crate::objc::{self, alloc_object, free_object, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
struct Heap {
    values: Vec<u32>,
    retain: GuestPtr,
    release: GuestPtr,
    compare: GuestPtr,
    info: GuestPtr,
}

fn heap(m: &Machine, h: Id) -> &Heap {
    match m.objc.host::<Heap>(h) {
        Some(x) => x,
        None => m.crash(&format!("{h:#x} is not a CFBinaryHeap")),
    }
}

fn compare(m: &mut Machine, cmp: GuestPtr, info: GuestPtr, a: u32, b: u32) -> i32 {
    if cmp == 0 {
        return a.cmp(&b) as i32;
    }
    m.call_guest(cmp, &[a, b, info]).0 as i32
}

fn create(m: &mut Machine) {
    let (_alloc, _capacity, callbacks, context): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let (retain, release, cmp) = if callbacks == 0 {
        (0, 0, 0)
    } else {
        let mem = m.mem();
        (mem.read_u32(callbacks + 4), mem.read_u32(callbacks + 8), mem.read_u32(callbacks + 16))
    };
    let info = if context == 0 { 0 } else { m.mem().read_u32(context + 4) };
    let cls = objc::class_named(m, "__NSCFBinaryHeap");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, Heap { values: Vec::new(), retain, release, compare: cmp, info });
    m.ret_u32(o);
}

fn add_value(m: &mut Machine) {
    let (h, v): (Id, u32) = m.args();
    let (retain, cmp, info) = {
        let x = heap(m, h);
        (x.retain, x.compare, x.info)
    };
    let v = if retain != 0 { m.call_guest(retain, &[0, v]).0 } else { v };
    let mut lo = 0usize;
    let mut hi = heap(m, h).values.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let other = heap(m, h).values[mid];
        if compare(m, cmp, info, other, v) <= 0 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if let Some(x) = m.objc.host_mut::<Heap>(h) {
        x.values.insert(lo, v);
    }
}

fn count(m: &mut Machine) {
    let (h,): (Id,) = m.args();
    let r = heap(m, h).values.len() as u32;
    m.ret_u32(r);
}

fn minimum(m: &mut Machine) {
    let (h,): (Id,) = m.args();
    let r = heap(m, h).values.first().copied().unwrap_or(0);
    m.ret_u32(r);
}

fn minimum_if_present(m: &mut Machine) {
    let (h, out): (Id, GuestPtr) = m.args();
    match heap(m, h).values.first().copied() {
        Some(v) => {
            if out != 0 {
                m.mem_mut().write_u32(out, v);
            }
            m.ret_bool(true);
        }
        None => m.ret_bool(false),
    }
}

fn release_value(m: &mut Machine, release: GuestPtr, v: u32) {
    if release != 0 {
        m.call_guest(release, &[0, v]);
    }
}

fn remove_minimum(m: &mut Machine) {
    let (h,): (Id,) = m.args();
    let release = heap(m, h).release;
    let first = m.objc.host_mut::<Heap>(h).and_then(|x| if x.values.is_empty() { None } else { Some(x.values.remove(0)) });
    if let Some(v) = first {
        release_value(m, release, v);
    }
}

fn remove_all(m: &mut Machine) {
    let (h,): (Id,) = m.args();
    let release = heap(m, h).release;
    let values = m.objc.host_mut::<Heap>(h).map(|x| std::mem::take(&mut x.values)).unwrap_or_default();
    for v in values {
        release_value(m, release, v);
    }
}

fn get_values(m: &mut Machine) {
    let (h, out): (Id, GuestPtr) = m.args();
    let values = heap(m, h).values.clone();
    for (i, v) in values.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *v);
    }
}

fn apply_function(m: &mut Machine) {
    let (h, f, ctx): (Id, GuestPtr, GuestPtr) = m.args();
    let values = heap(m, h).values.clone();
    for v in values {
        m.call_guest(f, &[v, ctx]);
    }
}

fn contains_value(m: &mut Machine) {
    let (h, v): (Id, u32) = m.args();
    let (cmp, info, values) = {
        let x = heap(m, h);
        (x.compare, x.info, x.values.clone())
    };
    let mut found = false;
    for o in values {
        if compare(m, cmp, info, o, v) == 0 {
            found = true;
            break;
        }
    }
    m.ret_bool(found);
}

fn heap_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (release, values) = m.objc.host_mut::<Heap>(this).map(|x| (x.release, std::mem::take(&mut x.values))).unwrap_or((0, Vec::new()));
    for v in values {
        release_value(m, release, v);
    }
    free_object(m, this);
}

fn array_bsearch(m: &mut Machine) {
    let (arr, loc, len, value, cmp, ctx): (Id, u32, u32, u32, GuestPtr, GuestPtr) = m.args();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    if loc as usize + len as usize > items.len() {
        m.crash(&format!("CFArrayBSearchValues range {loc}+{len} is outside an array of {} values", items.len()));
    }
    let mut lo = loc;
    let mut hi = loc + len;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let r = m.call_guest(cmp, &[items[mid as usize], value, ctx]).0 as i32;
        if r < 0 {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    m.ret_u32(lo);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFBinaryHeapCreate", create),
    ("_CFBinaryHeapAddValue", add_value),
    ("_CFBinaryHeapGetCount", count),
    ("_CFBinaryHeapGetMinimum", minimum),
    ("_CFBinaryHeapGetMinimumIfPresent", minimum_if_present),
    ("_CFBinaryHeapRemoveMinimumValue", remove_minimum),
    ("_CFBinaryHeapRemoveAllValues", remove_all),
    ("_CFBinaryHeapGetValues", get_values),
    ("_CFBinaryHeapApplyFunction", apply_function),
    ("_CFBinaryHeapContainsValue", contains_value),
    ("_CFArrayBSearchValues", array_bsearch),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "__NSCFBinaryHeap",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("dealloc", heap_dealloc)],
}];

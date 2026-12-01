use super::runloop::TimerData;
use super::string::{new_autoreleased, path_append, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, CategoryTemplate, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::BTreeSet;

const NOT_FOUND: u32 = 0x7fff_ffff;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct IndexSet(BTreeSet<u32>);

fn indexes(m: &Machine, o: Id) -> BTreeSet<u32> {
    m.objc.host::<IndexSet>(o).map(|d| d.0.clone()).unwrap_or_default()
}

fn indexes_mut(m: &mut Machine, o: Id) -> &mut BTreeSet<u32> {
    if m.objc.host::<IndexSet>(o).is_none() {
        m.objc.set_host(o, IndexSet::default());
    }
    &mut m.objc.host_mut::<IndexSet>(o).expect("index set storage").0
}

fn new_index_set(m: &mut Machine, cls: Class, set: BTreeSet<u32>) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, IndexSet(set));
    o
}

fn range_set(loc: u32, len: u32) -> BTreeSet<u32> {
    (loc..loc.saturating_add(len)).collect()
}

fn is_class_index_set(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = new_index_set(m, cls, BTreeSet::new());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_class_with_index(m: &mut Machine) {
    let (cls, _sel, i): (Class, Sel, u32) = m.args();
    let o = new_index_set(m, cls, [i].into_iter().collect());
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_class_with_range(m: &mut Machine) {
    let (cls, _sel, loc, len): (Class, Sel, u32, u32) = m.args();
    let o = new_index_set(m, cls, range_set(loc, len));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_class_with_set(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    let s = indexes(m, other);
    let o = new_index_set(m, cls, s);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn is_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, IndexSet::default());
    m.ret_u32(this);
}

fn is_init_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    m.objc.set_host(this, IndexSet([i].into_iter().collect()));
    m.ret_u32(this);
}

fn is_init_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    m.objc.set_host(this, IndexSet(range_set(loc, len)));
    m.ret_u32(this);
}

fn is_init_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let s = indexes(m, other);
    m.objc.set_host(this, IndexSet(s));
    m.ret_u32(this);
}

fn is_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = indexes(m, this).len() as u32;
    m.ret_u32(r);
}

fn is_first(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = indexes(m, this).first().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_last(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = indexes(m, this).last().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_contains(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).contains(&i);
    m.ret_bool(r);
}

fn is_contains_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let s = indexes(m, this);
    let r = len > 0 && range_set(loc, len).is_subset(&s);
    m.ret_bool(r);
}

fn is_contains_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = indexes(m, other).is_subset(&indexes(m, this));
    m.ret_bool(r);
}

fn is_intersects_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let r = indexes(m, this).range(loc..loc.saturating_add(len)).next().is_some();
    m.ret_bool(r);
}

fn is_count_in_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let r = indexes(m, this).range(loc..loc.saturating_add(len)).count() as u32;
    m.ret_u32(r);
}

fn is_greater(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(i.saturating_add(1)..).next().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_greater_eq(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(i..).next().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_less(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(..i).next_back().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_less_eq(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = indexes(m, this).range(..=i).next_back().copied().unwrap_or(NOT_FOUND);
    m.ret_u32(r);
}

fn is_get_indexes(m: &mut Machine) {
    let (this, _sel, buf, max, range_ptr): (Id, Sel, GuestPtr, u32, GuestPtr) = m.args();
    let s = indexes(m, this);
    let (lo, hi) = if range_ptr == 0 {
        (0, u32::MAX)
    } else {
        let loc = m.mem().read_u32(range_ptr);
        let len = m.mem().read_u32(range_ptr + 4);
        (loc, loc.saturating_add(len))
    };
    let picked: Vec<u32> = s.range(lo..hi).take(max as usize).copied().collect();
    for (i, v) in picked.iter().enumerate() {
        m.mem_mut().write_u32(buf + 4 * i as u32, *v);
    }
    if range_ptr != 0 {
        let next = picked.last().map(|l| l + 1).unwrap_or(hi);
        let next = if picked.len() < max as usize { hi } else { next };
        m.mem_mut().write_u32(range_ptr, next);
        m.mem_mut().write_u32(range_ptr + 4, hi - next);
    }
    m.ret_u32(picked.len() as u32);
}

fn is_equal_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && m.objc.host::<IndexSet>(other).is_some() && indexes(m, this) == indexes(m, other);
    m.ret_bool(r);
}

fn is_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = indexes(m, this);
    let r = s.iter().fold(s.len() as u32, |h, v| h.wrapping_mul(31).wrapping_add(*v));
    m.ret_u32(r);
}

fn is_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let s = indexes(m, this);
    let cls = objc::class_named(m, "NSIndexSet");
    let r = new_index_set(m, cls, s);
    m.ret_u32(r);
}

fn is_mutable_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let s = indexes(m, this);
    let cls = objc::class_named(m, "NSMutableIndexSet");
    let r = new_index_set(m, cls, s);
    m.ret_u32(r);
}

fn ranges_of(s: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for v in s {
        match out.last_mut() {
            Some((start, len)) if *start + *len == *v => *len += 1,
            _ => out.push((*v, 1)),
        }
    }
    out
}

fn is_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = indexes(m, this);
    let parts: Vec<String> = ranges_of(&s).iter().map(|(a, l)| if *l == 1 { format!("{a}") } else { format!("{a}-{}", a + l - 1) }).collect();
    let text = format!("<{}: 0x{this:08x}>[number of indexes: {} (in {} ranges), indexes: ({})]", { let c = objc::isa(m, this); m.objc.class_name(c).to_string() }, s.len(), parts.len(), parts.join(" "));
    let r = new_autoreleased(m, &text);
    m.ret_u32(r);
}

fn is_enumerate(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    enumerate(m, this, block, false);
}

fn is_enumerate_options(m: &mut Machine) {
    let (this, _sel, opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    enumerate(m, this, block, opts & 2 != 0);
}

fn enumerate(m: &mut Machine, this: Id, block: GuestPtr, reverse: bool) {
    let mut s: Vec<u32> = indexes(m, this).into_iter().collect();
    if reverse {
        s.reverse();
    }
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for i in s {
        m.call_guest(invoke, &[block, i, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn is_index_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let s: Vec<u32> = indexes(m, this).into_iter().collect();
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    let mut r = NOT_FOUND;
    for i in s {
        let hit = m.call_guest(invoke, &[block, i, stop]).0 & 0xff != 0;
        if hit {
            r = i;
            break;
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    m.ret_u32(r);
}

fn mis_add(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    indexes_mut(m, this).insert(i);
}

fn mis_add_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let o = indexes(m, other);
    indexes_mut(m, this).extend(o);
}

fn mis_add_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    indexes_mut(m, this).extend(range_set(loc, len));
}

fn mis_remove(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    indexes_mut(m, this).remove(&i);
}

fn mis_remove_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let o = indexes(m, other);
    indexes_mut(m, this).retain(|v| !o.contains(v));
}

fn mis_remove_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let end = loc.saturating_add(len);
    indexes_mut(m, this).retain(|v| *v < loc || *v >= end);
}

fn mis_remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    indexes_mut(m, this).clear();
}

fn mis_shift(m: &mut Machine) {
    let (this, _sel, start, delta): (Id, Sel, u32, i32) = m.args();
    let s = indexes(m, this);
    let cut = start as i64 + delta.min(0) as i64;
    let mut out = BTreeSet::new();
    for v in s {
        if v < start {
            if (v as i64) < cut {
                out.insert(v);
            }
        } else {
            let n = v as i64 + delta as i64;
            if n >= 0 {
                out.insert(n as u32);
            }
        }
    }
    m.objc.set_host(this, IndexSet(out));
}

fn array_objects_at_indexes(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let items = super::array::items_of(m, this);
    let s = indexes(m, set);
    if let Some(bad) = s.iter().find(|i| **i as usize >= items.len()) {
        let msg_text = format!("-[NSArray objectsAtIndexes:]: index {bad} beyond bounds [0 .. {}]", items.len() as i64 - 1);
        objc::raise_exception(m, "NSRangeException", &msg_text);
    }
    let picked: Vec<Id> = s.iter().map(|i| items[*i as usize]).collect();
    let r = super::array::new_array_autoreleased(m, &picked);
    m.ret_u32(r);
}

fn mutable_remove_at_indexes(m: &mut Machine) {
    let (this, _sel, set): (Id, Sel, Id) = m.args();
    let s = indexes(m, set);
    for i in s.into_iter().rev() {
        msg(m, this, "removeObjectAtIndex:", &[i]);
    }
}

fn mutable_insert_at_indexes(m: &mut Machine) {
    let (this, _sel, objects, set): (Id, Sel, Id, Id) = m.args();
    let objs = super::array::items_of(m, objects);
    let s = indexes(m, set);
    if objs.len() != s.len() {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSMutableArray insertObjects:atIndexes:]: count of array does not match count of index set");
    }
    for (i, o) in s.into_iter().zip(objs) {
        msg(m, this, "insertObject:atIndex:", &[o, i]);
    }
}

fn copied_items(m: &mut Machine, items: &[Id]) -> Vec<Id> {
    items.iter().map(|it| msg(m, *it, "copy", &[])).collect()
}

fn array_init_copy_items(m: &mut Machine) {
    let (this, _sel, other, copy): (Id, Sel, Id, bool) = m.args();
    if !copy {
        let r = msg(m, this, "initWithArray:", &[other]);
        m.ret_u32(r);
        return;
    }
    let items = super::array::items_of(m, other);
    let copies = copied_items(m, &items);
    let tmp = super::array::new_array_autoreleased(m, &copies);
    for c in &copies {
        objc::release(m, *c);
    }
    let r = msg(m, this, "initWithArray:", &[tmp]);
    m.ret_u32(r);
}

fn dict_init_copy_items(m: &mut Machine) {
    let (this, _sel, other, copy): (Id, Sel, Id, bool) = m.args();
    if !copy {
        let r = msg(m, this, "initWithDictionary:", &[other]);
        m.ret_u32(r);
        return;
    }
    let pairs = super::dictionary::entries(m, other);
    let values: Vec<Id> = pairs.iter().map(|p| p.1).collect();
    let copies = copied_items(m, &values);
    let new_pairs: Vec<(Id, Id)> = pairs.iter().map(|p| p.0).zip(copies.iter().copied()).collect();
    let tmp = super::dictionary::new_dict(m, &new_pairs);
    for c in &copies {
        objc::release(m, *c);
    }
    let r = msg(m, this, "initWithDictionary:", &[tmp]);
    objc::release(m, tmp);
    m.ret_u32(r);
}

fn description_locale_indent(m: &mut Machine) {
    let (this, _sel, _locale, _indent): (Id, Sel, Id, u32) = m.args();
    let r = msg(m, this, "description", &[]);
    m.ret_u32(r);
}

fn dict_value(m: &mut Machine, this: Id, key: &str) -> Id {
    let k = super::string::get_or_constant(m, key);
    msg(m, this, "objectForKey:", &[k])
}

fn dict_file_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = dict_value(m, this, "NSFileType");
    m.ret_u32(r);
}

fn dict_file_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = dict_value(m, this, "NSFileSize");
    let r = if v == NIL { 0 } else { super::number::number_of(m, v).map(|n| n.as_f64() as u64).unwrap_or(0) };
    m.ret_u64(r);
}

fn dict_file_mod_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = dict_value(m, this, "NSFileModificationDate");
    m.ret_u32(r);
}

fn string_path_with_components(m: &mut Machine) {
    let (_cls, _sel, comps): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, comps);
    let mut out = String::new();
    for it in items {
        let c = to_rust(m, it);
        if c.is_empty() {
            continue;
        }
        if c == "/" && out.is_empty() {
            out.push('/');
            continue;
        }
        out = if out.is_empty() { c.trim_end_matches('/').to_string() } else { path_append(&out, c.trim_matches('/')) };
    }
    let r = new_autoreleased(m, &out);
    m.ret_u32(r);
}

fn bundle_preferred_from_array(m: &mut Machine) {
    let (_cls, _sel, arr): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, arr);
    let names: Vec<String> = items.iter().map(|i| to_rust(m, *i)).collect();
    let dev = m.bundle.string("CFBundleDevelopmentRegion").unwrap_or("en").to_string();
    let mut pick = None;
    for want in ["en", "English", "en_US", dev.as_str(), "Base"] {
        if let Some(i) = names.iter().position(|n| n == want) {
            pick = Some(i);
            break;
        }
    }
    let chosen: Vec<Id> = pick.or(if items.is_empty() { None } else { Some(0) }).map(|i| vec![items[i]]).unwrap_or_default();
    let r = super::array::new_array_autoreleased(m, &chosen);
    m.ret_u32(r);
}

fn read_url_bytes(m: &mut Machine, url: Id) -> Option<Vec<u8>> {
    if url == NIL {
        return None;
    }
    let s = super::url::url_string(m, url);
    if !s.starts_with("file:") {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    let path = to_rust(m, p);
    let hp = m.fs.resolve(&path)?;
    if hp.host.is_dir() {
        return None;
    }
    std::fs::read(hp.host).ok()
}

fn data_with_contents_of_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let remote = match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(r) => Some(r.ok()),
        crate::net::urlconn::Contents::NotRemote => None,
    };
    let bytes = match remote {
        Some(b) => b,
        None => read_url_bytes(m, url),
    };
    let r = match bytes {
        Some(b) => {
            let o = super::data::new_data_of_class(m, cls, &b);
            autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn data_init_with_contents_of_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let remote = match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(r) => Some(r.ok()),
        crate::net::urlconn::Contents::NotRemote => None,
    };
    let bytes = match remote {
        Some(b) => b,
        None => read_url_bytes(m, url),
    };
    match bytes {
        Some(b) => {
            let cls = objc::isa(m, this);
            objc::free_object(m, this);
            let o = super::data::new_data_of_class(m, cls, &b);
            m.ret_u32(o);
        }
        None => {
            objc::release(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn date_init_interval_since(m: &mut Machine) {
    let (this, _sel, secs, date): (Id, Sel, f64, Id) = m.args();
    let base = super::date::interval_of(m, date);
    m.objc.set_host(this, super::date::DateData(base + secs));
    m.ret_u32(this);
}

fn date_with_interval_since(m: &mut Machine) {
    let (_cls, _sel, secs, date): (Class, Sel, f64, Id) = m.args();
    let base = super::date::interval_of(m, date);
    let d = super::date::new_date(m, base + secs);
    let r = autorelease(m, d);
    m.ret_u32(r);
}

fn timer_init_fire_date(m: &mut Machine) {
    let (this, _sel, date, interval, target, s, info, repeats): (Id, Sel, Id, f64, Id, Sel, Id, bool) = m.args();
    let abs = super::date::interval_of(m, date);
    let fire_at = m.now_seconds() + (abs - super::date::now_reference());
    let target = objc::retain(m, target);
    let info = objc::retain(m, info);
    m.objc.set_host(
        this,
        TimerData {
            fire_at,
            interval: if interval <= 0.0 { 0.0001 } else { interval },
            repeats,
            target,
            selector: s,
            user_info: info,
            valid: true,
            scheduled: false,
            thread: 0,
            firing: false,
            tolerance: 0.0,
        },
    );
    m.ret_u32(this);
}

fn invocation_timer(m: &mut Machine, cls: Class, interval: f64, inv: Id, repeats: bool, schedule: bool) -> Id {
    msg(m, inv, "retainArguments", &[]);
    let t = alloc_object(m, cls);
    let inv = objc::retain(m, inv);
    let fire_at = m.now_seconds() + interval.max(0.0);
    let invoke = objc::sel(m, "invoke");
    m.objc.set_host(
        t,
        TimerData {
            fire_at,
            interval: if interval <= 0.0 { 0.0001 } else { interval },
            repeats,
            target: inv,
            selector: invoke,
            user_info: NIL,
            valid: true,
            scheduled: false,
            thread: 0,
            firing: false,
            tolerance: 0.0,
        },
    );
    if schedule {
        super::runloop::add_timer(m, t);
    }
    autorelease(m, t)
}

fn timer_scheduled_invocation(m: &mut Machine) {
    let (cls, _sel, interval, inv, repeats): (Class, Sel, f64, Id, bool) = m.args();
    let r = invocation_timer(m, cls, interval, inv, repeats, true);
    m.ret_u32(r);
}

fn timer_with_invocation(m: &mut Machine) {
    let (cls, _sel, interval, inv, repeats): (Class, Sel, f64, Id, bool) = m.args();
    let r = invocation_timer(m, cls, interval, inv, repeats, false);
    m.ret_u32(r);
}

fn runloop_get_cf(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn formatter_parse(m: &mut Machine, this: Id, text: Id) -> Id {
    if text == NIL {
        return NIL;
    }
    if objc::is_kind_of(m, this, "NSDateFormatter") {
        msg(m, this, "dateFromString:", &[text])
    } else if objc::is_kind_of(m, this, "NSNumberFormatter") {
        msg(m, this, "numberFromString:", &[text])
    } else {
        let name = { let c = objc::isa(m, this); m.objc.class_name(c).to_string() };
        m.crash(&format!("-[{name} getObjectValue:forString:...] is not implemented for this formatter class yet"))
    }
}

fn formatter_get_object_range(m: &mut Machine) {
    let (this, _sel, out, text, _range, err): (Id, Sel, GuestPtr, Id, GuestPtr, GuestPtr) = m.args();
    let v = formatter_parse(m, this, text);
    if v != NIL {
        if out != 0 {
            m.mem_mut().write_u32(out, v);
        }
        m.ret_bool(true);
    } else {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 2048, "The value is invalid.");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_bool(false);
    }
}

fn formatter_get_object_desc(m: &mut Machine) {
    let (this, _sel, out, text, desc): (Id, Sel, GuestPtr, Id, GuestPtr) = m.args();
    let v = formatter_parse(m, this, text);
    if v != NIL {
        if out != 0 {
            m.mem_mut().write_u32(out, v);
        }
        m.ret_bool(true);
    } else {
        if desc != 0 {
            let d = new_autoreleased(m, "Invalid value");
            m.mem_mut().write_u32(desc, d);
        }
        m.ret_bool(false);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSIndexSet",
        superclass: Some("NSObject"),
        class_methods: &[
            ("indexSet", is_class_index_set),
            ("indexSetWithIndex:", is_class_with_index),
            ("indexSetWithIndexesInRange:", is_class_with_range),
        ],
        instance_methods: &[
            ("init", is_init),
            ("initWithIndex:", is_init_index),
            ("initWithIndexesInRange:", is_init_range),
            ("initWithIndexSet:", is_init_set),
            ("count", is_count),
            ("firstIndex", is_first),
            ("lastIndex", is_last),
            ("containsIndex:", is_contains),
            ("containsIndexesInRange:", is_contains_range),
            ("containsIndexes:", is_contains_set),
            ("intersectsIndexesInRange:", is_intersects_range),
            ("countOfIndexesInRange:", is_count_in_range),
            ("indexGreaterThanIndex:", is_greater),
            ("indexGreaterThanOrEqualToIndex:", is_greater_eq),
            ("indexLessThanIndex:", is_less),
            ("indexLessThanOrEqualToIndex:", is_less_eq),
            ("getIndexes:maxCount:inIndexRange:", is_get_indexes),
            ("isEqualToIndexSet:", is_equal_set),
            ("isEqual:", is_equal_set),
            ("hash", is_hash),
            ("copyWithZone:", is_copy),
            ("mutableCopyWithZone:", is_mutable_copy),
            ("description", is_description),
            ("enumerateIndexesUsingBlock:", is_enumerate),
            ("enumerateIndexesWithOptions:usingBlock:", is_enumerate_options),
            ("indexPassingTest:", is_index_passing),
        ],
    },
    ClassTemplate {
        name: "NSMutableIndexSet",
        superclass: Some("NSIndexSet"),
        class_methods: &[],
        instance_methods: &[
            ("addIndex:", mis_add),
            ("addIndexes:", mis_add_set),
            ("addIndexesInRange:", mis_add_range),
            ("removeIndex:", mis_remove),
            ("removeIndexes:", mis_remove_set),
            ("removeIndexesInRange:", mis_remove_range),
            ("removeAllIndexes", mis_remove_all),
            ("shiftIndexesStartingAtIndex:by:", mis_shift),
        ],
    },
];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSIndexSet",
        class_methods: &[("indexSetWithIndexSet:", is_class_with_set)],
        instance_methods: &[],
    },
    CategoryTemplate {
        class: "NSArray",
        class_methods: &[],
        instance_methods: &[
            ("objectsAtIndexes:", array_objects_at_indexes),
            ("initWithArray:copyItems:", array_init_copy_items),
            ("descriptionWithLocale:indent:", description_locale_indent),
        ],
    },
    CategoryTemplate {
        class: "NSMutableArray",
        class_methods: &[],
        instance_methods: &[("removeObjectsAtIndexes:", mutable_remove_at_indexes), ("insertObjects:atIndexes:", mutable_insert_at_indexes)],
    },
    CategoryTemplate {
        class: "NSDictionary",
        class_methods: &[],
        instance_methods: &[
            ("initWithDictionary:copyItems:", dict_init_copy_items),
            ("descriptionWithLocale:indent:", description_locale_indent),
            ("fileType", dict_file_type),
            ("fileSize", dict_file_size),
            ("fileModificationDate", dict_file_mod_date),
        ],
    },
    CategoryTemplate { class: "NSString", class_methods: &[("pathWithComponents:", string_path_with_components)], instance_methods: &[] },
    CategoryTemplate { class: "NSBundle", class_methods: &[("preferredLocalizationsFromArray:", bundle_preferred_from_array)], instance_methods: &[] },
    CategoryTemplate {
        class: "NSData",
        class_methods: &[("dataWithContentsOfURL:", data_with_contents_of_url)],
        instance_methods: &[("initWithContentsOfURL:", data_init_with_contents_of_url)],
    },
    CategoryTemplate {
        class: "NSDate",
        class_methods: &[("dateWithTimeInterval:sinceDate:", date_with_interval_since)],
        instance_methods: &[("initWithTimeInterval:sinceDate:", date_init_interval_since)],
    },
    CategoryTemplate {
        class: "NSTimer",
        class_methods: &[("scheduledTimerWithTimeInterval:invocation:repeats:", timer_scheduled_invocation), ("timerWithTimeInterval:invocation:repeats:", timer_with_invocation)],
        instance_methods: &[("initWithFireDate:interval:target:selector:userInfo:repeats:", timer_init_fire_date)],
    },
    CategoryTemplate { class: "NSRunLoop", class_methods: &[], instance_methods: &[("getCFRunLoop", runloop_get_cf)] },
    CategoryTemplate {
        class: "NSFormatter",
        class_methods: &[],
        instance_methods: &[("getObjectValue:forString:range:error:", formatter_get_object_range), ("getObjectValue:forString:errorDescription:", formatter_get_object_desc)],
    },
];

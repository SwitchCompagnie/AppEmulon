use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, msg, msg_class, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn file_path(m: &mut Machine, url: Id, what: &str) -> Id {
    if url == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("{what}: nil URL"));
    }
    if msg(m, url, "isFileURL", &[]) & 0xff == 0 {
        let s = msg(m, url, "absoluteString", &[]);
        let t = to_rust(m, s);
        m.crash(&format!("{what} with the non-file URL {t} is not implemented"));
    }
    msg(m, url, "path", &[])
}

fn url_append_dir(m: &mut Machine) {
    let (this, _sel, comp, dir): (Id, Sel, Id, u32) = m.args();
    let u = msg(m, this, "URLByAppendingPathComponent:", &[comp]);
    let r = if dir & 0xff != 0 {
        let s = msg(m, u, "absoluteString", &[]);
        let t = to_rust(m, s);
        if t.ends_with('/') {
            u
        } else {
            let cls = objc::class_named(m, "NSURL");
            let ns = new_autoreleased(m, &format!("{t}/"));
            msg(m, cls, "URLWithString:", &[ns])
        }
    } else {
        u
    };
    m.ret_u32(r);
}

fn url_with_path_string(m: &mut Machine, this: Id, path: &str) -> Id {
    if msg(m, this, "isFileURL", &[]) & 0xff != 0 {
        let p = new_autoreleased(m, path);
        let dir = path.ends_with('/') as u32;
        msg_class(m, "NSURL", "fileURLWithPath:isDirectory:", &[p, dir])
    } else {
        let s = msg(m, this, "absoluteString", &[]);
        let t = to_rust(m, s);
        let scheme_end = t.find("://").map(|i| i + 3).unwrap_or(0);
        let host_end = t[scheme_end..].find('/').map(|i| i + scheme_end).unwrap_or(t.len());
        let full = format!("{}{}", &t[..host_end], path);
        let ns = new_autoreleased(m, &full);
        msg_class(m, "NSURL", "URLWithString:", &[ns])
    }
}

fn url_deleting_last(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = msg(m, this, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let parent = super::string::deleting_last_component(&path);
    let parent = if parent.is_empty() { "/".to_string() } else if parent.ends_with('/') { parent } else { format!("{parent}/") };
    let r = url_with_path_string(m, this, &parent);
    m.ret_u32(r);
}

fn url_standardizing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = msg(m, this, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let mut parts: Vec<&str> = Vec::new();
    for c in path.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            x => parts.push(x),
        }
    }
    let mut out = format!("/{}", parts.join("/"));
    if path.ends_with('/') && out != "/" {
        out.push('/');
    }
    let r = url_with_path_string(m, this, &out);
    m.ret_u32(r);
}

fn c_file_url_components(m: &mut Machine) {
    let (_cls, _sel, comps): (Class, Sel, Id) = m.args();
    let items = super::array::items_of(m, comps);
    let mut path = String::new();
    for (i, c) in items.iter().enumerate() {
        let t = to_rust(m, *c);
        path = if i == 0 { t } else { super::string::path_append(&path, &t) };
    }
    let p = new_autoreleased(m, &path);
    let r = msg_class(m, "NSURL", "fileURLWithPath:", &[p]);
    m.ret_u32(r);
}

fn fm_contents_url(m: &mut Machine) {
    let (this, _sel, url, _keys, opts, err): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    let path = file_path(m, url, "contentsOfDirectoryAtURL:includingPropertiesForKeys:options:error:");
    let names = msg(m, this, "contentsOfDirectoryAtPath:error:", &[path, err]);
    if names == NIL {
        m.ret_u32(NIL);
        return;
    }
    let mut out = Vec::new();
    for n in super::array::items_of(m, names) {
        let t = to_rust(m, n);
        if opts & 4 != 0 && t.starts_with('.') {
            continue;
        }
        let full = msg(m, path, "stringByAppendingPathComponent:", &[n]);
        out.push(msg_class(m, "NSURL", "fileURLWithPath:", &[full]));
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn fm_create_dir_url(m: &mut Machine) {
    let (this, _sel, url, inter, attrs, err): (Id, Sel, Id, u32, Id, GuestPtr) = m.args();
    let path = file_path(m, url, "createDirectoryAtURL:withIntermediateDirectories:attributes:error:");
    let r = msg(m, this, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[path, inter & 0xff, attrs, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_move_url(m: &mut Machine) {
    let (this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = file_path(m, from, "moveItemAtURL:toURL:error:");
    let b = file_path(m, to, "moveItemAtURL:toURL:error:");
    let r = msg(m, this, "moveItemAtPath:toPath:error:", &[a, b, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_copy_url(m: &mut Machine) {
    let (this, _sel, from, to, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let a = file_path(m, from, "copyItemAtURL:toURL:error:");
    let b = file_path(m, to, "copyItemAtURL:toURL:error:");
    let r = msg(m, this, "copyItemAtPath:toPath:error:", &[a, b, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_remove_url(m: &mut Machine) {
    let (this, _sel, url, err): (Id, Sel, Id, GuestPtr) = m.args();
    let a = file_path(m, url, "removeItemAtURL:error:");
    let r = msg(m, this, "removeItemAtPath:error:", &[a, err]);
    m.ret_bool(r & 0xff != 0);
}

fn fm_enumerator_url(m: &mut Machine) {
    let (this, _sel, url, _keys, opts, _handler): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    let path = file_path(m, url, "enumeratorAtURL:includingPropertiesForKeys:options:errorHandler:");
    let subs = msg(m, this, "subpathsAtPath:", &[path]);
    let mut out = Vec::new();
    if subs != NIL {
        for n in super::array::items_of(m, subs) {
            let t = to_rust(m, n);
            if opts & 1 != 0 && t.contains('/') {
                continue;
            }
            if opts & 4 != 0 && t.split('/').any(|c| c.starts_with('.')) {
                continue;
            }
            let full = msg(m, path, "stringByAppendingPathComponent:", &[n]);
            out.push(msg_class(m, "NSURL", "fileURLWithPath:", &[full]));
        }
    }
    let r = super::enumerator::new_enumerator(m, out);
    m.ret_u32(r);
}

fn data_write_url(m: &mut Machine) {
    let (this, _sel, url, atomic): (Id, Sel, Id, u32) = m.args();
    let p = file_path(m, url, "writeToURL:atomically:");
    let r = msg(m, this, "writeToFile:atomically:", &[p, atomic & 0xff]);
    m.ret_bool(r & 0xff != 0);
}

fn string_write_url(m: &mut Machine) {
    let (this, _sel, url, atomic, enc, err): (Id, Sel, Id, u32, u32, GuestPtr) = m.args();
    let p = file_path(m, url, "writeToURL:atomically:encoding:error:");
    let r = msg(m, this, "writeToFile:atomically:encoding:error:", &[p, atomic & 0xff, enc, err]);
    m.ret_bool(r & 0xff != 0);
}

fn data_write_url_options(m: &mut Machine) {
    let (this, _sel, url, opts, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let p = file_path(m, url, "writeToURL:options:error:");
    let r = msg(m, this, "writeToFile:options:error:", &[p, opts, err]);
    m.ret_bool(r & 0xff != 0);
}

fn array_subscript(m: &mut Machine) {
    let (this, _sel, idx): (Id, Sel, u32) = m.args();
    let r = msg(m, this, "objectAtIndex:", &[idx]);
    m.ret_u32(r);
}

fn array_set_subscript(m: &mut Machine) {
    let (this, _sel, obj, idx): (Id, Sel, Id, u32) = m.args();
    let count = msg(m, this, "count", &[]);
    if idx == count {
        msg(m, this, "addObject:", &[obj]);
    } else {
        msg(m, this, "replaceObjectAtIndex:withObject:", &[idx, obj]);
    }
}

fn dict_subscript(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "objectForKey:", &[key]);
    m.ret_u32(r);
}

fn dict_set_subscript(m: &mut Machine) {
    let (this, _sel, obj, key): (Id, Sel, Id, Id) = m.args();
    msg(m, this, "setObject:forKey:", &[obj, key]);
}

fn authority(m: &mut Machine, url: Id) -> Option<String> {
    let s = msg(m, url, "absoluteString", &[]);
    let t = to_rust(m, s);
    let start = t.find("://")? + 3;
    let rest = &t[start..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

fn url_port(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = authority(m, this).unwrap_or_default();
    let host_port = a.rsplit('@').next().unwrap_or("");
    let after = match host_port.rfind(']') {
        Some(i) => &host_port[i + 1..],
        None => host_port,
    };
    let r = match after.rfind(':').map(|i| &after[i + 1..]).and_then(|p| p.parse::<i64>().ok()) {
        Some(p) => super::number::new_number_autoreleased(m, super::number::NumberData::Int(p)),
        None => NIL,
    };
    m.ret_u32(r);
}

fn userinfo_part(m: &mut Machine, this: Id, index: usize) -> Id {
    let a = authority(m, this).unwrap_or_default();
    let Some(at) = a.rfind('@') else { return NIL };
    let info = &a[..at];
    let part = match index {
        0 => info.split(':').next(),
        _ => info.split_once(':').map(|x| x.1),
    };
    match part {
        Some(p) => {
            let decoded = super::string::unescape_percent(p).unwrap_or_else(|| p.to_string());
            new_autoreleased(m, &decoded)
        }
        None => NIL,
    }
}

fn url_user(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = userinfo_part(m, this, 0);
    m.ret_u32(r);
}

fn url_password(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = userinfo_part(m, this, 1);
    m.ret_u32(r);
}

fn undefined_key(m: &mut Machine, this: Id, key: Id, setter: bool) -> ! {
    let cls = m.objc.class_name(objc::isa(m, this)).to_string();
    let k = if key == NIL { "(null)".to_string() } else { to_rust(m, key) };
    let what = if setter { "setValue:forUndefinedKey:" } else { "valueForUndefinedKey:" };
    objc::raise_exception(m, "NSUnknownKeyException", &format!("[<{cls} {this:#x}> {what}]: this class is not key value coding-compliant for the key {k}."))
}

fn value_for_undefined(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    undefined_key(m, this, key, false);
}

fn set_value_for_undefined(m: &mut Machine) {
    let (this, _sel, _v, key): (Id, Sel, Id, Id) = m.args();
    undefined_key(m, this, key, true);
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8], opts: u32) -> String {
    let mut raw = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        raw.push(B64[(n >> 18) as usize & 63] as char);
        raw.push(B64[(n >> 12) as usize & 63] as char);
        raw.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        raw.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    let line = if opts & 1 != 0 { 64 } else if opts & 2 != 0 { 76 } else { 0 };
    if line == 0 {
        return raw;
    }
    let sep = match (opts & 16 != 0, opts & 32 != 0) {
        (true, false) => "\r",
        (false, true) => "\n",
        _ => "\r\n",
    };
    let parts: Vec<&str> = raw.as_bytes().chunks(line).map(|c| std::str::from_utf8(c).unwrap_or("")).collect();
    parts.join(sep)
}

fn b64_decode(text: &[u8], ignore_unknown: bool) -> Option<Vec<u8>> {
    let mut vals = Vec::new();
    let mut pad = 0;
    for &c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            b'\r' | b'\n' if ignore_unknown => continue,
            _ if ignore_unknown => continue,
            _ => return None,
        };
        if pad > 0 {
            return None;
        }
        vals.push(v as u32);
    }
    if (vals.len() + pad) % 4 != 0 || pad > 2 {
        return None;
    }
    let mut out = Vec::new();
    for c in vals.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |acc, (i, v)| acc | v << (18 - 6 * i as u32));
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn data_b64_string(m: &mut Machine) {
    let (this, _sel, opts): (Id, Sel, u32) = m.args();
    let bytes = super::data::bytes_of(m, this);
    let r = new_autoreleased(m, &b64_encode(&bytes, opts));
    m.ret_u32(r);
}

fn data_b64_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let bytes = super::data::bytes_of(m, this);
    let r = new_autoreleased(m, &b64_encode(&bytes, 0));
    m.ret_u32(r);
}

fn data_b64_data(m: &mut Machine) {
    let (this, _sel, opts): (Id, Sel, u32) = m.args();
    let bytes = super::data::bytes_of(m, this);
    let r = super::data::new_data_autoreleased(m, b64_encode(&bytes, opts).as_bytes());
    m.ret_u32(r);
}

fn init_data_with(m: &mut Machine, this: Id, decoded: Option<Vec<u8>>) -> Id {
    match decoded {
        Some(b) => {
            let tmp = super::data::new_data_autoreleased(m, &b);
            msg(m, this, "initWithData:", &[tmp])
        }
        None => {
            objc::release(m, this);
            NIL
        }
    }
}

fn data_init_b64_string(m: &mut Machine) {
    let (this, _sel, s, opts): (Id, Sel, Id, u32) = m.args();
    let text = if s == NIL { String::new() } else { to_rust(m, s) };
    let d = b64_decode(text.as_bytes(), opts & 1 != 0);
    let r = init_data_with(m, this, d);
    m.ret_u32(r);
}

fn data_init_b64_encoding(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = if s == NIL { String::new() } else { to_rust(m, s) };
    let d = b64_decode(text.as_bytes(), true);
    let r = init_data_with(m, this, d);
    m.ret_u32(r);
}

fn data_init_b64_data(m: &mut Machine) {
    let (this, _sel, data, opts): (Id, Sel, Id, u32) = m.args();
    let bytes = super::data::bytes_of(m, data);
    let d = b64_decode(&bytes, opts & 1 != 0);
    let r = init_data_with(m, this, d);
    m.ret_u32(r);
}

fn call_block(m: &mut Machine, block: GuestPtr, args: &[u32]) -> u32 {
    let invoke = m.mem().read_u32(block + 12);
    let mut all = vec![block];
    all.extend_from_slice(args);
    m.call_guest(invoke, &all).0
}

fn new_stop(m: &mut Machine) -> GuestPtr {
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    stop
}

fn array_index_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = super::array::items_of(m, this);
    let stop = new_stop(m);
    let mut r = 0x7fff_ffff;
    for (i, o) in items.iter().enumerate() {
        if call_block(m, block, &[*o, i as u32, stop]) & 0xff != 0 {
            r = i as u32;
            break;
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    m.ret_u32(r);
}

fn array_indexes_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = super::array::items_of(m, this);
    let stop = new_stop(m);
    let set = msg_class(m, "NSMutableIndexSet", "indexSet", &[]);
    for (i, o) in items.iter().enumerate() {
        if call_block(m, block, &[*o, i as u32, stop]) & 0xff != 0 {
            msg(m, set, "addIndex:", &[i as u32]);
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    m.ret_u32(set);
}

fn array_enumerate_options(m: &mut Machine) {
    let (this, _sel, opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    let items = super::array::items_of(m, this);
    let stop = new_stop(m);
    let order: Vec<usize> = if opts & 2 != 0 { (0..items.len()).rev().collect() } else { (0..items.len()).collect() };
    for i in order {
        call_block(m, block, &[items[i], i as u32, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn sorted_by_block(m: &mut Machine, this: Id, block: GuestPtr) -> Vec<Id> {
    let mut items = super::array::items_of(m, this);
    super::array::sort_items(m, &mut items, |m, a, b| call_block(m, block, &[a, b]) as i32);
    items
}

fn array_sorted_comparator(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = sorted_by_block(m, this, block);
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn array_sort_comparator(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let items = sorted_by_block(m, this, block);
    let tmp = super::array::new_array(m, &items);
    msg(m, this, "setArray:", &[tmp]);
    objc::release(m, tmp);
}

fn dict_keys_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let entries = super::dictionary::entries(m, this);
    let stop = new_stop(m);
    let mut keys = Vec::new();
    for (k, v) in entries {
        if call_block(m, block, &[k, v, stop]) & 0xff != 0 {
            keys.push(k);
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    let arr = super::array::new_array_autoreleased(m, &keys);
    let r = msg_class(m, "NSSet", "setWithArray:", &[arr]);
    m.ret_u32(r);
}

fn set_passing(m: &mut Machine, this: Id, block: GuestPtr) -> Id {
    let items = super::set::items_of(m, this);
    let stop = new_stop(m);
    let mut kept = Vec::new();
    for o in items {
        if call_block(m, block, &[o, stop]) & 0xff != 0 {
            kept.push(o);
        }
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    let arr = super::array::new_array_autoreleased(m, &kept);
    msg_class(m, "NSSet", "setWithArray:", &[arr])
}

fn set_objects_passing(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let r = set_passing(m, this, block);
    m.ret_u32(r);
}

fn set_objects_options_passing(m: &mut Machine) {
    let (this, _sel, _opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    let r = set_passing(m, this, block);
    m.ret_u32(r);
}

fn set_enumerate(m: &mut Machine, this: Id, block: GuestPtr) {
    let items = super::set::items_of(m, this);
    let stop = new_stop(m);
    for o in items {
        call_block(m, block, &[o, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn set_enumerate_block(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    set_enumerate(m, this, block);
}

fn set_enumerate_options(m: &mut Machine) {
    let (this, _sel, _opts, block): (Id, Sel, u32, GuestPtr) = m.args();
    set_enumerate(m, this, block);
}

fn set_adding_array(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let s = msg(m, this, "mutableCopy", &[]);
    if arr != NIL {
        msg(m, s, "addObjectsFromArray:", &[arr]);
    }
    let r = msg(m, s, "copy", &[]);
    objc::release(m, s);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn set_adding_object(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let s = msg(m, this, "mutableCopy", &[]);
    if obj != NIL {
        msg(m, s, "addObject:", &[obj]);
    }
    let r = msg(m, s, "copy", &[]);
    objc::release(m, s);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn set_adding_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let s = msg(m, this, "mutableCopy", &[]);
    if other != NIL {
        msg(m, s, "unionSet:", &[other]);
    }
    let r = msg(m, s, "copy", &[]);
    objc::release(m, s);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn string_can_convert(m: &mut Machine) {
    let (this, _sel, enc): (Id, Sel, u32) = m.args();
    let t = to_rust(m, this);
    let ok = match enc {
        1 => t.is_ascii(),
        5 | 12 => t.chars().all(|c| (c as u32) < 0x100),
        4 | 7 | 10 | 0x9000_0100 | 0x9400_0100 | 0x8c00_0100 | 0x9800_0100 | 0x9c00_0100 => true,
        30 => {
            let probe = new_autoreleased(m, &t);
            msg(m, probe, "cStringUsingEncoding:", &[enc]) != 0
        }
        _ => m.crash(&format!("-[NSString canBeConvertedToEncoding:] with NSStringEncoding {enc} is not implemented")),
    };
    m.ret_bool(ok);
}

fn locale_with_identifier(m: &mut Machine) {
    let (cls, _sel, ident): (Class, Sel, Id) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "initWithLocaleIdentifier:", &[ident]);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn number_init_long(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    let r = msg(m, this, "initWithInt:", &[v as u32]);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSObject", class_methods: &[], instance_methods: &[("valueForUndefinedKey:", value_for_undefined), ("setValue:forUndefinedKey:", set_value_for_undefined)] },
    CategoryTemplate {
        class: "NSURL",
        class_methods: &[("fileURLWithPathComponents:", c_file_url_components)],
        instance_methods: &[
            ("URLByAppendingPathComponent:isDirectory:", url_append_dir),
            ("URLByDeletingLastPathComponent", url_deleting_last),
            ("URLByStandardizingPath", url_standardizing),
            ("port", url_port),
            ("user", url_user),
            ("password", url_password),
        ],
    },
    CategoryTemplate {
        class: "NSFileManager",
        class_methods: &[],
        instance_methods: &[
            ("contentsOfDirectoryAtURL:includingPropertiesForKeys:options:error:", fm_contents_url),
            ("createDirectoryAtURL:withIntermediateDirectories:attributes:error:", fm_create_dir_url),
            ("moveItemAtURL:toURL:error:", fm_move_url),
            ("copyItemAtURL:toURL:error:", fm_copy_url),
            ("removeItemAtURL:error:", fm_remove_url),
            ("enumeratorAtURL:includingPropertiesForKeys:options:errorHandler:", fm_enumerator_url),
        ],
    },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("writeToURL:atomically:", data_write_url)] },
    CategoryTemplate { class: "NSArray", class_methods: &[], instance_methods: &[("writeToURL:atomically:", data_write_url)] },
    CategoryTemplate {
        class: "NSData",
        class_methods: &[],
        instance_methods: &[
            ("writeToURL:atomically:", data_write_url),
            ("writeToURL:options:error:", data_write_url_options),
            ("base64EncodedStringWithOptions:", data_b64_string),
            ("base64EncodedDataWithOptions:", data_b64_data),
            ("base64Encoding", data_b64_encoding),
            ("initWithBase64EncodedString:options:", data_init_b64_string),
            ("initWithBase64EncodedData:options:", data_init_b64_data),
            ("initWithBase64Encoding:", data_init_b64_encoding),
        ],
    },
    CategoryTemplate {
        class: "NSArray",
        class_methods: &[],
        instance_methods: &[
            ("indexOfObjectPassingTest:", array_index_passing),
            ("indexesOfObjectsPassingTest:", array_indexes_passing),
            ("enumerateObjectsWithOptions:usingBlock:", array_enumerate_options),
            ("sortedArrayUsingComparator:", array_sorted_comparator),
        ],
    },
    CategoryTemplate { class: "NSMutableArray", class_methods: &[], instance_methods: &[("sortUsingComparator:", array_sort_comparator)] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("keysOfEntriesPassingTest:", dict_keys_passing)] },
    CategoryTemplate { class: "NSSet", class_methods: &[], instance_methods: &[
            ("setByAddingObjectsFromArray:", set_adding_array),
            ("setByAddingObject:", set_adding_object),
            ("setByAddingObjectsFromSet:", set_adding_set),
            ("objectsPassingTest:", set_objects_passing),
            ("objectsWithOptions:passingTest:", set_objects_options_passing),
            ("enumerateObjectsUsingBlock:", set_enumerate_block),
            ("enumerateObjectsWithOptions:usingBlock:", set_enumerate_options),
        ] },
    CategoryTemplate { class: "NSString", class_methods: &[], instance_methods: &[("canBeConvertedToEncoding:", string_can_convert), ("writeToURL:atomically:encoding:error:", string_write_url)] },
    CategoryTemplate { class: "NSLocale", class_methods: &[("localeWithLocaleIdentifier:", locale_with_identifier)], instance_methods: &[] },
    CategoryTemplate { class: "NSNumber", class_methods: &[], instance_methods: &[("initWithLong:", number_init_long)] },
    CategoryTemplate { class: "NSArray", class_methods: &[], instance_methods: &[("objectAtIndexedSubscript:", array_subscript)] },
    CategoryTemplate { class: "NSMutableArray", class_methods: &[], instance_methods: &[("setObject:atIndexedSubscript:", array_set_subscript)] },
    CategoryTemplate { class: "NSOrderedSet", class_methods: &[], instance_methods: &[("objectAtIndexedSubscript:", array_subscript)] },
    CategoryTemplate { class: "NSDictionary", class_methods: &[], instance_methods: &[("objectForKeyedSubscript:", dict_subscript)] },
    CategoryTemplate { class: "NSMutableDictionary", class_methods: &[], instance_methods: &[("setObject:forKeyedSubscript:", dict_set_subscript)] },
];

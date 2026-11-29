use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, msg, msg_class, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const NOT_FOUND: u32 = 0x7fff_ffff;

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

fn set_error(m: &mut Machine, err: GuestPtr, code: i32, desc: &str) {
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", code, desc);
        m.mem_mut().write_u32(err, e);
    }
}

fn dict_objects_for_keys(m: &mut Machine) {
    let (this, _sel, keys, marker): (Id, Sel, Id, Id) = m.args();
    let keys = super::array::items_of(m, keys);
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        let v = msg(m, this, "objectForKey:", &[k]);
        out.push(if v == NIL { marker } else { v });
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn dict_keys_sorted_by_value(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let entries = super::dictionary::entries(m, this);
    let mut keys: Vec<Id> = entries.iter().map(|(k, _)| *k).collect();
    super::array::sort_items(m, &mut keys, |m, a, b| {
        let va = msg(m, this, "objectForKey:", &[a]);
        let vb = msg(m, this, "objectForKey:", &[b]);
        call_block(m, block, &[va, vb]) as i32
    });
    let r = super::array::new_array_autoreleased(m, &keys);
    m.ret_u32(r);
}

fn set_intersects(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = if other == NIL { Vec::new() } else { super::set::items_of(m, other) };
    let mut r = false;
    for o in items {
        if msg(m, this, "containsObject:", &[o]) & 0xff != 0 {
            r = true;
            break;
        }
    }
    m.ret_bool(r);
}

fn set_init_with_set_copy(m: &mut Machine) {
    let (this, _sel, other, copy): (Id, Sel, Id, bool) = m.args();
    let items = if other == NIL { Vec::new() } else { super::set::items_of(m, other) };
    let arr = if copy {
        let mut copies = Vec::with_capacity(items.len());
        for o in items {
            copies.push(msg(m, o, "copy", &[]));
        }
        let a = super::array::new_array_autoreleased(m, &copies);
        crate::foundation::util::release_all(m, &copies);
        a
    } else {
        super::array::new_array_autoreleased(m, &items)
    };
    let r = msg(m, this, "initWithArray:", &[arr]);
    m.ret_u32(r);
}

fn set_set_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let items = if other == NIL { Vec::new() } else { super::set::items_of(m, other) };
    let arr = super::array::new_array(m, &items);
    msg(m, this, "removeAllObjects", &[]);
    msg(m, this, "addObjectsFromArray:", &[arr]);
    objc::release(m, arr);
}

fn string_contains(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString containsString:]: nil argument");
    }
    let a = to_rust(m, this);
    let b = to_rust(m, other);
    m.ret_bool(a.contains(&b));
}

fn string_enumerate_lines(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let s = to_rust(m, this);
    let stop = new_stop(m);
    let lines: Vec<String> = s.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
    let count = if s.ends_with('\n') { lines.len() - 1 } else { lines.len() };
    for line in lines.into_iter().take(count) {
        objc::push_pool(m);
        let l = new_autoreleased(m, &line);
        call_block(m, block, &[l, stop]);
        objc::pop_pool(m);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn string_removing_percent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let r = match percent_decode(&s) {
        Some(d) => new_autoreleased(m, &d),
        None => NIL,
    };
    m.ret_u32(r);
}

fn string_resolving_symlinks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    let std = msg(m, this, "stringByStandardizingPath", &[]);
    let p = to_rust(m, std);
    let resolved = m.fs.resolve(&p).and_then(|h| std::fs::read_link(&h.host).ok());
    let r = match resolved {
        Some(_) => m.crash(&format!("-[NSString stringByResolvingSymlinksInPath] on the host symbolic link {s} is not implemented")),
        None => std,
    };
    m.ret_u32(r);
}

fn string_lowercase_locale(m: &mut Machine) {
    let (this, _sel, _locale): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "lowercaseString", &[]);
    m.ret_u32(r);
}

fn string_with_fs_representation(m: &mut Machine) {
    let (_cls, _sel, p, len): (Class, Sel, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(p, len).to_vec();
    let s = String::from_utf8_lossy(&bytes).into_owned();
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn fm_fs_representation(m: &mut Machine) {
    let (_this, _sel, path): (Id, Sel, Id) = m.args();
    let r = msg(m, path, "fileSystemRepresentation", &[]);
    m.ret_u32(r);
}

fn array_index_in_sorted_range(m: &mut Machine) {
    let (this, _sel, obj, loc, len, opts, block): (Id, Sel, Id, u32, u32, u32, GuestPtr) = m.args();
    let items = super::array::items_of(m, this);
    let end = loc as usize + len as usize;
    if end > items.len() {
        objc::raise_exception(m, "NSRangeException", "-[NSArray indexOfObject:inSortedRange:options:usingComparator:]: range out of bounds");
    }
    let first = opts & (1 << 8) != 0;
    let last = opts & (1 << 9) != 0;
    let insertion = opts & (1 << 10) != 0;
    let (mut lo, mut hi) = (loc as usize, end);
    let mut found: Option<usize> = None;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let c = call_block(m, block, &[items[mid], obj]) as i32;
        if c < 0 {
            lo = mid + 1;
        } else if c > 0 {
            hi = mid;
        } else {
            found = Some(mid);
            if first {
                hi = mid;
            } else if last || insertion {
                lo = mid + 1;
            } else {
                break;
            }
        }
    }
    let r = if insertion {
        if first { found.unwrap_or(lo) } else { lo }
    } else {
        match found {
            Some(i) => i,
            None => NOT_FOUND as usize,
        }
    };
    m.ret_u32(r as u32);
}

fn index_list(m: &mut Machine, set: Id) -> Vec<u32> {
    let mut out = Vec::new();
    let mut i = msg(m, set, "firstIndex", &[]);
    while i != NOT_FOUND && out.len() < 1 << 24 {
        out.push(i);
        i = msg(m, set, "indexGreaterThanIndex:", &[i]);
    }
    out
}

fn array_enumerate_at_indexes(m: &mut Machine) {
    let (this, _sel, set, opts, block): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let items = super::array::items_of(m, this);
    let mut idx = index_list(m, set);
    if opts & 2 != 0 {
        idx.reverse();
    }
    let stop = new_stop(m);
    for i in idx {
        let Some(o) = items.get(i as usize).copied() else {
            objc::raise_exception(m, "NSRangeException", "-[NSArray enumerateObjectsAtIndexes:options:usingBlock:]: index beyond bounds");
        };
        call_block(m, block, &[o, i, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn fm_urls_for_directory(m: &mut Machine) {
    let (this, _sel, dir, domain): (Id, Sel, u32, u32) = m.args();
    let sel = objc::sel(m, "URLForDirectory:inDomain:appropriateForURL:create:error:");
    let u = objc::msg_send(m, this, sel, &[dir, domain, NIL, 0, 0]).0;
    let list = if u == NIL { Vec::new() } else { vec![u] };
    let r = super::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn fm_set_attributes(m: &mut Machine) {
    let (_this, _sel, attrs, path, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let Some(hp) = m.fs.resolve(&p) else {
        set_error(m, err, 4, "The file doesn't exist.");
        m.ret_bool(false);
        return;
    };
    if !hp.host.exists() {
        set_error(m, err, 4, "The file doesn't exist.");
        m.ret_bool(false);
        return;
    }
    for (k, v) in super::dictionary::entries(m, attrs) {
        let key = to_rust(m, k);
        match key.as_str() {
            "NSFileProtectionKey" | "NSFileExtendedAttributes" | "NSFilePosixPermissions" | "NSFileOwnerAccountName" | "NSFileGroupOwnerAccountName" => {}
            "NSFileModificationDate" => {
                let t = super::date::interval_of(m, v) + 978_307_200.0;
                let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t.max(0.0));
                let ok = std::fs::File::options().write(true).open(&hp.host).and_then(|f| f.set_modified(when)).is_ok();
                if !ok {
                    set_error(m, err, 513, "You don't have permission to modify the file.");
                    m.ret_bool(false);
                    return;
                }
            }
            other => m.crash(&format!("-[NSFileManager setAttributes:ofItemAtPath:error:] with the attribute {other} is not implemented")),
        }
    }
    m.ret_bool(true);
}

fn url_check_reachable(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    if msg(m, this, "isFileURL", &[]) & 0xff == 0 {
        let s = msg(m, this, "absoluteString", &[]);
        let t = to_rust(m, s);
        m.crash(&format!("-[NSURL checkResourceIsReachableAndReturnError:] for the non-file URL {t} is not implemented"));
    }
    let path = msg(m, this, "path", &[]);
    let fm = msg_class(m, "NSFileManager", "defaultManager", &[]);
    let ok = msg(m, fm, "fileExistsAtPath:", &[path]) & 0xff != 0;
    if !ok {
        set_error(m, err, 260, "The file couldn't be opened because there is no such file.");
    }
    m.ret_bool(ok);
}

fn decode_object_of_class(m: &mut Machine) {
    let (this, _sel, _cls, key): (Id, Sel, Class, Id) = m.args();
    let r = msg(m, this, "decodeObjectForKey:", &[key]);
    m.ret_u32(r);
}

fn data_init_contents_options(m: &mut Machine) {
    let (this, _sel, path, _opts, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let r = msg(m, this, "initWithContentsOfFile:", &[path]);
    if r == NIL {
        set_error(m, err, 260, "The file couldn't be opened because there is no such file.");
    }
    m.ret_u32(r);
}

fn fm_no_ubiquity(m: &mut Machine) {
    let (_this, _sel, _ident): (Id, Sel, Id) = m.args();
    m.ret_u32(NIL);
}

fn fm_no_ubiquity_token(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSDictionary",
        class_methods: &[],
        instance_methods: &[("objectsForKeys:notFoundMarker:", dict_objects_for_keys), ("keysSortedByValueUsingComparator:", dict_keys_sorted_by_value)],
    },
    CategoryTemplate {
        class: "NSSet",
        class_methods: &[],
        instance_methods: &[("intersectsSet:", set_intersects), ("initWithSet:copyItems:", set_init_with_set_copy)],
    },
    CategoryTemplate { class: "NSMutableSet", class_methods: &[], instance_methods: &[("setSet:", set_set_set)] },
    CategoryTemplate {
        class: "NSString",
        class_methods: &[("stringWithFileSystemRepresentation:length:", string_with_fs_representation)],
        instance_methods: &[
            ("containsString:", string_contains),
            ("enumerateLinesUsingBlock:", string_enumerate_lines),
            ("stringByRemovingPercentEncoding", string_removing_percent),
            ("stringByResolvingSymlinksInPath", string_resolving_symlinks),
            ("lowercaseStringWithLocale:", string_lowercase_locale),
        ],
    },
    CategoryTemplate {
        class: "NSArray",
        class_methods: &[],
        instance_methods: &[
            ("indexOfObject:inSortedRange:options:usingComparator:", array_index_in_sorted_range),
            ("enumerateObjectsAtIndexes:options:usingBlock:", array_enumerate_at_indexes),
        ],
    },
    CategoryTemplate {
        class: "NSFileManager",
        class_methods: &[],
        instance_methods: &[
            ("URLsForDirectory:inDomains:", fm_urls_for_directory),
            ("setAttributes:ofItemAtPath:error:", fm_set_attributes),
            ("fileSystemRepresentationWithPath:", fm_fs_representation),
            ("stringWithFileSystemRepresentation:length:", string_with_fs_representation),
            ("URLForUbiquityContainerIdentifier:", fm_no_ubiquity),
            ("ubiquityIdentityToken", fm_no_ubiquity_token),
        ],
    },
    CategoryTemplate { class: "NSURL", class_methods: &[], instance_methods: &[("checkResourceIsReachableAndReturnError:", url_check_reachable)] },
    CategoryTemplate { class: "NSCoder", class_methods: &[], instance_methods: &[("decodeObjectOfClass:forKey:", decode_object_of_class)] },
    CategoryTemplate { class: "NSData", class_methods: &[], instance_methods: &[("initWithContentsOfFile:options:error:", data_init_contents_options)] },
];

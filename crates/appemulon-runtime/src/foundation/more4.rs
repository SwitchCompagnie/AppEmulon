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

struct Piece {
    start: usize,
    end: usize,
    enclosing_start: usize,
    enclosing_end: usize,
}

fn terminated_pieces(s: &str, paragraphs: bool) -> Vec<Piece> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        let is_term = match c {
            '\n' | '\r' | '\u{2029}' => true,
            '\u{2028}' | '\u{85}' => !paragraphs,
            _ => false,
        };
        if is_term {
            let mut end = pos + c.len_utf8();
            if c == '\r' && chars.get(i + 1).is_some_and(|(_, n)| *n == '\n') {
                end += 1;
                i += 1;
            }
            out.push(Piece { start, end: pos, enclosing_start: start, enclosing_end: end });
            start = end;
        }
        i += 1;
    }
    if start < s.len() {
        out.push(Piece { start, end: s.len(), enclosing_start: start, enclosing_end: s.len() });
    }
    out
}

fn word_pieces(s: &str) -> Vec<Piece> {
    use unicode_segmentation::UnicodeSegmentation;
    let words: Vec<(usize, &str)> = s.unicode_word_indices().collect();
    let mut out = Vec::new();
    for (i, (pos, w)) in words.iter().enumerate() {
        let enclosing_start = if i == 0 { 0 } else { *pos };
        let enclosing_end = words.get(i + 1).map(|(p, _)| *p).unwrap_or(s.len());
        out.push(Piece { start: *pos, end: pos + w.len(), enclosing_start, enclosing_end });
    }
    out
}

fn sentence_pieces(s: &str) -> Vec<Piece> {
    use unicode_segmentation::UnicodeSegmentation;
    s.split_sentence_bound_indices()
        .filter(|(_, t)| !t.trim().is_empty())
        .map(|(pos, t)| Piece { start: pos, end: pos + t.trim_end().len(), enclosing_start: pos, enclosing_end: pos + t.len() })
        .collect()
}

fn composed_pieces(s: &str) -> Vec<Piece> {
    use unicode_segmentation::UnicodeSegmentation;
    s.grapheme_indices(true).map(|(pos, g)| Piece { start: pos, end: pos + g.len(), enclosing_start: pos, enclosing_end: pos + g.len() }).collect()
}

fn string_enumerate_substrings(m: &mut Machine) {
    let (this, _sel, loc, len, options, block): (Id, Sel, u32, u32, u32, GuestPtr) = m.args();
    let all: Vec<u16> = to_rust(m, this).encode_utf16().collect();
    let (loc, len) = (loc as usize, len as usize);
    if loc.checked_add(len).is_none_or(|end| end > all.len()) {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSString enumerateSubstringsInRange:options:usingBlock:]: Range {{{loc}, {len}}} out of bounds; string length {}", all.len()));
    }
    let text = String::from_utf16_lossy(&all[loc..loc + len]);
    let mut pieces = match options & 0xff {
        0 => terminated_pieces(&text, false),
        1 => terminated_pieces(&text, true),
        2 => composed_pieces(&text),
        3 => word_pieces(&text),
        4 => sentence_pieces(&text),
        other => m.crash(&format!("-[NSString enumerateSubstringsInRange:options:usingBlock:] enumeration kind {other} is not implemented yet")),
    };
    if options & (1 << 8) != 0 {
        pieces.reverse();
    }
    let unit = |byte: usize| loc + text[..byte].encode_utf16().count();
    let want_substring = options & (1 << 9) == 0;
    let stop = new_stop(m);
    for p in pieces {
        objc::push_pool(m);
        let sub = if want_substring { new_autoreleased(m, &text[p.start..p.end]) } else { NIL };
        let (s, e) = (unit(p.start), unit(p.end));
        let (es, ee) = (unit(p.enclosing_start), unit(p.enclosing_end));
        call_block(m, block, &[sub, s as u32, (e - s) as u32, es as u32, (ee - es) as u32, stop]);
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
            "NSFileOwnerAccountID" | "NSFileGroupOwnerAccountID" => {
                let id = super::number::number_of(m, v).map(|n| n.as_i64()).unwrap_or(-1);
                if id != 501 {
                    set_error(m, err, 513, "You don't have permission to change the owner of the file.");
                    m.ret_bool(false);
                    return;
                }
            }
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

fn code_point_at(u: &[u16], i: usize) -> (u32, usize) {
    let a = u[i] as u32;
    if (0xD800..0xDC00).contains(&a) && i + 1 < u.len() && (0xDC00..0xE000).contains(&(u[i + 1] as u32)) {
        (0x10000 + ((a - 0xD800) << 10) + (u[i + 1] as u32 - 0xDC00), 2)
    } else {
        (a, 1)
    }
}

fn is_extender(c: u32) -> bool {
    matches!(c, 0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC
        | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF
        | 0x200C | 0x20D0..=0x20FF | 0x3099..=0x309A | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

fn is_regional(c: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&c)
}

fn cluster_bounds(u: &[u16]) -> Vec<usize> {
    let mut b = vec![0];
    let mut i = 0;
    while i < u.len() {
        let (c, n) = code_point_at(u, i);
        let mut j = i + n;
        let mut regional = if is_regional(c) { 1 } else { 0 };
        while j < u.len() {
            let (d, k) = code_point_at(u, j);
            if is_extender(d) {
                j += k;
            } else if d == 0x200D {
                j += k;
                if j < u.len() {
                    j += code_point_at(u, j).1;
                }
            } else if regional == 1 && is_regional(d) {
                regional = 2;
                j += k;
            } else {
                break;
            }
        }
        b.push(j);
        i = j;
    }
    b
}

fn cluster_containing(bounds: &[usize], i: usize) -> (usize, usize) {
    let k = bounds.partition_point(|&x| x <= i);
    (bounds[k - 1], bounds[k.min(bounds.len() - 1)])
}

fn composed_at_index(m: &mut Machine) {
    let (dest, (this, _sel, idx)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let u = super::string::utf16(&to_rust(m, this));
    if idx as usize >= u.len() {
        let reason = format!("-[NSString rangeOfComposedCharacterSequenceAtIndex:]: index {idx} out of bounds; string length {}", u.len());
        objc::raise_exception(m, "NSRangeException", &reason);
    }
    let (a, b) = cluster_containing(&cluster_bounds(&u), idx as usize);
    m.mem_mut().write_u32(dest, a as u32);
    m.mem_mut().write_u32(dest + 4, (b - a) as u32);
}

fn composed_for_range(m: &mut Machine) {
    let (dest, (this, _sel, loc, len)): (GuestPtr, (Id, Sel, u32, u32)) = m.args_stret();
    let u = super::string::utf16(&to_rust(m, this));
    let (loc, len) = (loc as usize, len as usize);
    if loc + len > u.len() {
        let reason = format!("-[NSString rangeOfComposedCharacterSequencesForRange:]: range {{{loc}, {len}}} out of bounds; string length {}", u.len());
        objc::raise_exception(m, "NSRangeException", &reason);
    }
    let bounds = cluster_bounds(&u);
    let (start, end) = if loc == u.len() {
        (loc, loc)
    } else {
        let start = cluster_containing(&bounds, loc).0;
        let last = if len == 0 { loc } else { loc + len - 1 };
        (start, cluster_containing(&bounds, last).1)
    };
    m.mem_mut().write_u32(dest, start as u32);
    m.mem_mut().write_u32(dest + 4, (end - start) as u32);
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
            ("rangeOfComposedCharacterSequenceAtIndex:", composed_at_index),
            ("rangeOfComposedCharacterSequencesForRange:", composed_for_range),
            ("enumerateLinesUsingBlock:", string_enumerate_lines),
            ("enumerateSubstringsInRange:options:usingBlock:", string_enumerate_substrings),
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

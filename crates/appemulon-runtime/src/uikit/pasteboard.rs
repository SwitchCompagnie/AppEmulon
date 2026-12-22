use crate::foundation::string::new_autoreleased;
use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PasteboardData {
    pub name: Id,
    pub items: Vec<(Id, Id)>,
    #[serde(default)]
    pub change_count: i32,
    #[serde(default)]
    pub item_sizes: Vec<usize>,
    #[serde(default)]
    pub persistent: bool,
}

const STRING_TYPES: &[&str] = &["public.utf8-plain-text", "public.text", "public.plain-text"];
const URL_TYPES: &[&str] = &["public.url"];
const IMAGE_TYPES: &[&str] = &["public.png", "public.tiff", "public.jpeg", "com.compuserve.gif"];
const COLOR_TYPES: &[&str] = &["com.apple.uikit.color"];

fn replace_items(m: &mut Machine, this: Id, items: Vec<(Id, Id)>) {
    let sizes = if items.is_empty() { Vec::new() } else { vec![items.len()] };
    replace_item_groups(m, this, items, sizes);
}

fn item_groups(d: &PasteboardData) -> Vec<Vec<(Id, Id)>> {
    if d.item_sizes.iter().sum::<usize>() != d.items.len() {
        return if d.items.is_empty() { Vec::new() } else { vec![d.items.clone()] };
    }
    let mut rest = d.items.as_slice();
    d.item_sizes
        .iter()
        .map(|n| {
            let (head, tail) = rest.split_at(*n);
            rest = tail;
            head.to_vec()
        })
        .collect()
}

fn groups_of(m: &Machine, this: Id) -> Vec<Vec<(Id, Id)>> {
    m.objc.host::<PasteboardData>(this).map(item_groups).unwrap_or_default()
}

fn first_item(m: &Machine, this: Id) -> Vec<(Id, Id)> {
    groups_of(m, this).into_iter().next().unwrap_or_default()
}

fn replace_item_groups(m: &mut Machine, this: Id, items: Vec<(Id, Id)>, sizes: Vec<usize>) {
    let before = pasteboard_type_names(m, this);
    let old = m.objc.host_mut::<PasteboardData>(this).map(|p| {
        p.change_count += 1;
        p.item_sizes = sizes;
        std::mem::replace(&mut p.items, items)
    });
    for (a, b) in old.unwrap_or_default() {
        objc::release(m, a);
        objc::release(m, b);
    }
    let after = pasteboard_type_names(m, this);
    let added: Vec<Id> = after.iter().filter(|t| !before.contains(t)).map(|t| new_autoreleased(m, t)).collect();
    let removed: Vec<Id> = before.iter().filter(|t| !after.contains(t)).map(|t| new_autoreleased(m, t)).collect();
    let added = crate::foundation::array::new_array_autoreleased(m, &added);
    let removed = crate::foundation::array::new_array_autoreleased(m, &removed);
    let pairs = [
        (crate::foundation::string::get_or_constant(m, "UIPasteboardChangedTypesAddedKey"), added),
        (crate::foundation::string::get_or_constant(m, "UIPasteboardChangedTypesRemovedKey"), removed),
    ];
    let info = crate::foundation::dictionary::new_dict(m, &pairs);
    let info = objc::autorelease(m, info);
    let n = crate::foundation::string::get_or_constant(m, "UIPasteboardChangedNotification");
    let note = crate::foundation::notification::new_notification(m, n, this, info);
    crate::foundation::notification::post(m, note);
}

pub fn general(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "UIPasteboard");
    objc::msg(m, cls, "generalPasteboard", &[])
}

pub fn copy_string(m: &mut Machine, board: Id, text: &str) {
    let ty = crate::foundation::string::new_string(m, "public.utf8-plain-text");
    let s = crate::foundation::string::new_string(m, text);
    replace_items(m, board, vec![(ty, s)]);
}

fn change_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PasteboardData>(this).map(|p| p.change_count).unwrap_or(0);
    m.ret_i32(r);
}

fn remove_pasteboard_with_name(m: &mut Machine) {
    let (_cls, _sel, name): (Class, Sel, Id) = m.args();
    let n = to_rust(m, name);
    m.fw.uikit.pasteboards.remove(&n);
}

fn pasteboard_with_name(m: &mut Machine) {
    let (cls, _sel, name, create): (Class, Sel, Id, bool) = m.args();
    let n = to_rust(m, name);
    if let Some(p) = m.fw.uikit.pasteboards.get(&n) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    if !create {
        m.ret_u32(0);
        return;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    let name = objc::msg(m, name, "copy", &[]);
    m.objc.set_host(o, PasteboardData { name, items: Vec::new(), change_count: 0, item_sizes: Vec::new(), persistent: false });
    m.fw.uikit.pasteboards.insert(n, o);
    m.ret_u32(o);
}

fn pasteboard_with_unique_name(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let uuid = objc::msg_class(m, "NSUUID", "UUID", &[]);
    let text = objc::msg(m, uuid, "UUIDString", &[]);
    let n = format!("com.apple.UIKit.pboard.{}", to_rust(m, text));
    let name = crate::foundation::string::new_string(m, &n);
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, PasteboardData { name, items: Vec::new(), change_count: 0, item_sizes: Vec::new(), persistent: false });
    m.fw.uikit.pasteboards.insert(n, o);
    m.ret_u32(o);
}

fn general_pasteboard(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let name = crate::foundation::string::get_or_constant(m, "com.apple.UIKit.pboard.general");
    let n = "com.apple.UIKit.pboard.general".to_string();
    if let Some(p) = m.fw.uikit.pasteboards.get(&n) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, PasteboardData { name, items: Vec::new(), change_count: 0, item_sizes: Vec::new(), persistent: true });
    m.fw.uikit.pasteboards.insert(n, o);
    m.ret_u32(o);
}

fn pasteboard_set_data(m: &mut Machine) {
    let (this, _sel, data, ty): (Id, Sel, Id, Id) = m.args();
    let data = objc::msg(m, data, "copy", &[]);
    let ty = objc::msg(m, ty, "copy", &[]);
    replace_items(m, this, vec![(ty, data)]);
}

fn pasteboard_data_for_type(m: &mut Machine) {
    let (this, _sel, ty): (Id, Sel, Id) = m.args();
    let items = first_item(m, this);
    for (t, d) in items {
        if crate::foundation::util::obj_equal(m, t, ty) {
            m.ret_u32(d);
            return;
        }
    }
    m.ret_u32(0);
}

fn item_value(m: &mut Machine, item: &[(Id, Id)], types: &[&str]) -> Option<Id> {
    item.iter().copied().find(|(t, _)| {
        let t = to_rust(m, *t);
        types.contains(&t.as_str())
    }).map(|(_, v)| v)
}

fn values_of(m: &mut Machine, this: Id, types: &[&str]) -> Vec<Id> {
    groups_of(m, this).iter().filter_map(|g| item_value(m, g, types)).collect()
}

fn as_string(m: &mut Machine, v: Id) -> Id {
    if v == NIL || objc::is_kind_of(m, v, "NSString") {
        return v;
    }
    if objc::is_kind_of(m, v, "NSData") {
        let b = crate::foundation::data::bytes_of(m, v);
        return new_autoreleased(m, &String::from_utf8_lossy(&b));
    }
    NIL
}

fn as_url(m: &mut Machine, v: Id) -> Id {
    if v == NIL || objc::is_kind_of(m, v, "NSURL") {
        return v;
    }
    let s = as_string(m, v);
    if s == NIL {
        return NIL;
    }
    objc::msg_class(m, "NSURL", "URLWithString:", &[s])
}

fn as_image(m: &mut Machine, v: Id) -> Id {
    if v == NIL || objc::is_kind_of(m, v, "UIImage") {
        return v;
    }
    if objc::is_kind_of(m, v, "NSData") {
        return objc::msg_class(m, "UIImage", "imageWithData:", &[v]);
    }
    NIL
}

fn as_color(m: &mut Machine, v: Id) -> Id {
    if v == NIL || objc::is_kind_of(m, v, "UIColor") {
        return v;
    }
    if objc::is_kind_of(m, v, "NSData") {
        let c = objc::msg_class(m, "NSKeyedUnarchiver", "unarchiveObjectWithData:", &[v]);
        if c != NIL && objc::is_kind_of(m, c, "UIColor") {
            return c;
        }
    }
    NIL
}

fn first_value(m: &mut Machine, this: Id, types: &[&str], convert: fn(&mut Machine, Id) -> Id) -> Id {
    let item = first_item(m, this);
    match item_value(m, &item, types) {
        Some(v) => convert(m, v),
        None => NIL,
    }
}

fn all_values(m: &mut Machine, this: Id, types: &[&str], convert: fn(&mut Machine, Id) -> Id) -> Id {
    let raw = values_of(m, this, types);
    let values: Vec<Id> = raw.into_iter().map(|v| convert(m, v)).filter(|v| *v != NIL).collect();
    if values.is_empty() {
        return NIL;
    }
    crate::foundation::array::new_array_autoreleased(m, &values)
}

fn has_values(m: &mut Machine, this: Id, types: &[&str]) -> bool {
    !values_of(m, this, types).is_empty()
}

fn snapshot(m: &mut Machine, value: Id) -> Id {
    if ["NSString", "NSURL", "NSData"].iter().any(|c| objc::is_kind_of(m, value, c)) {
        objc::msg(m, value, "copy", &[])
    } else {
        objc::retain(m, value)
    }
}

fn set_one(m: &mut Machine, this: Id, ty: &str, value: Id) {
    if value == NIL {
        replace_items(m, this, Vec::new());
        return;
    }
    let t = crate::foundation::string::new_string(m, ty);
    let v = snapshot(m, value);
    replace_items(m, this, vec![(t, v)]);
}

fn set_each(m: &mut Machine, this: Id, ty: &str, list: Id) {
    let values = if list == NIL { Vec::new() } else { crate::foundation::array::items_of(m, list) };
    let mut items = Vec::new();
    for v in values {
        let t = crate::foundation::string::new_string(m, ty);
        let v = snapshot(m, v);
        items.push((t, v));
    }
    let sizes = vec![1; items.len()];
    replace_item_groups(m, this, items, sizes);
}

fn pasteboard_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = first_value(m, this, STRING_TYPES, as_string);
    m.ret_u32(r);
}

fn pasteboard_set_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    set_one(m, this, STRING_TYPES[0], s);
}

fn pasteboard_strings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = all_values(m, this, STRING_TYPES, as_string);
    m.ret_u32(r);
}

fn pasteboard_set_strings(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    set_each(m, this, STRING_TYPES[0], list);
}

fn pasteboard_has_strings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = has_values(m, this, STRING_TYPES);
    m.ret_bool(r);
}

fn pasteboard_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = first_value(m, this, URL_TYPES, as_url);
    m.ret_u32(r);
}

fn pasteboard_set_url(m: &mut Machine) {
    let (this, _sel, u): (Id, Sel, Id) = m.args();
    set_one(m, this, URL_TYPES[0], u);
}

fn pasteboard_urls(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = all_values(m, this, URL_TYPES, as_url);
    m.ret_u32(r);
}

fn pasteboard_set_urls(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    set_each(m, this, URL_TYPES[0], list);
}

fn pasteboard_has_urls(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = has_values(m, this, URL_TYPES);
    m.ret_bool(r);
}

fn pasteboard_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = first_value(m, this, IMAGE_TYPES, as_image);
    m.ret_u32(r);
}

fn pasteboard_set_image(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, Id) = m.args();
    set_one(m, this, IMAGE_TYPES[0], i);
}

fn pasteboard_images(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = all_values(m, this, IMAGE_TYPES, as_image);
    m.ret_u32(r);
}

fn pasteboard_set_images(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    set_each(m, this, IMAGE_TYPES[0], list);
}

fn pasteboard_has_images(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = has_values(m, this, IMAGE_TYPES);
    m.ret_bool(r);
}

fn pasteboard_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = first_value(m, this, COLOR_TYPES, as_color);
    m.ret_u32(r);
}

fn pasteboard_set_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    set_one(m, this, COLOR_TYPES[0], c);
}

fn pasteboard_colors(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = all_values(m, this, COLOR_TYPES, as_color);
    m.ret_u32(r);
}

fn pasteboard_set_colors(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    set_each(m, this, COLOR_TYPES[0], list);
}

fn pasteboard_has_colors(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = has_values(m, this, COLOR_TYPES);
    m.ret_bool(r);
}

fn pasteboard_set_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let mut items = Vec::new();
    let mut sizes = Vec::new();
    let list = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    for d in list {
        let entries = crate::foundation::dictionary::entries(m, d);
        sizes.push(entries.len());
        for (k, v) in entries {
            let k = objc::msg(m, k, "copy", &[]);
            let v = objc::msg(m, v, "copy", &[]);
            items.push((k, v));
        }
    }
    replace_item_groups(m, this, items, sizes);
}

fn pasteboard_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let groups = groups_of(m, this);
    let dicts: Vec<Id> = groups.iter().map(|g| crate::foundation::dictionary::new_dict(m, g)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &dicts);
    crate::foundation::util::release_all(m, &dicts);
    m.ret_u32(r);
}

fn pasteboard_number_of_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = groups_of(m, this).len() as u32;
    m.ret_u32(r);
}

fn pasteboard_set_persistent(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, bool) = m.args();
    if let Some(d) = m.objc.host_mut::<PasteboardData>(this) {
        d.persistent = p;
    }
}

fn pasteboard_is_persistent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PasteboardData>(this).is_some_and(|d| d.persistent);
    m.ret_bool(r);
}

fn pasteboard_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PasteboardData>(this).map(|p| p.name).unwrap_or(NIL);
    m.ret_u32(r);
}

fn pasteboard_type_names(m: &mut Machine, this: Id) -> Vec<String> {
    let types: Vec<Id> = first_item(m, this).iter().map(|(t, _)| *t).collect();
    types.into_iter().map(|t| to_rust(m, t)).collect()
}

fn pasteboard_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let names = pasteboard_type_names(m, this);
    let ids: Vec<Id> = names.iter().map(|n| crate::foundation::string::new_autoreleased(m, n)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &ids);
    m.ret_u32(r);
}

fn pasteboard_contains_types(m: &mut Machine) {
    let (this, _sel, wanted): (Id, Sel, Id) = m.args();
    let have = pasteboard_type_names(m, this);
    let wanted: Vec<Id> = if wanted == NIL { Vec::new() } else { crate::foundation::array::items_of(m, wanted) };
    let found = wanted.into_iter().any(|w| {
        let w = to_rust(m, w);
        have.contains(&w)
    });
    m.ret_bool(found);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIPasteboard",
        superclass: Some("NSObject"),
        class_methods: &[
            ("pasteboardWithName:create:", pasteboard_with_name),
            ("removePasteboardWithName:", remove_pasteboard_with_name),
            ("generalPasteboard", general_pasteboard),
            ("pasteboardWithUniqueName", pasteboard_with_unique_name),
        ],
        instance_methods: &[
            ("setData:forPasteboardType:", pasteboard_set_data),
            ("dataForPasteboardType:", pasteboard_data_for_type),
            ("valueForPasteboardType:", pasteboard_data_for_type),
            ("setValue:forPasteboardType:", pasteboard_set_data),
            ("string", pasteboard_string),
            ("setString:", pasteboard_set_string),
            ("strings", pasteboard_strings),
            ("setStrings:", pasteboard_set_strings),
            ("hasStrings", pasteboard_has_strings),
            ("URL", pasteboard_url),
            ("setURL:", pasteboard_set_url),
            ("URLs", pasteboard_urls),
            ("setURLs:", pasteboard_set_urls),
            ("hasURLs", pasteboard_has_urls),
            ("image", pasteboard_image),
            ("setImage:", pasteboard_set_image),
            ("images", pasteboard_images),
            ("setImages:", pasteboard_set_images),
            ("hasImages", pasteboard_has_images),
            ("color", pasteboard_color),
            ("setColor:", pasteboard_set_color),
            ("colors", pasteboard_colors),
            ("setColors:", pasteboard_set_colors),
            ("hasColors", pasteboard_has_colors),
            ("setItems:", pasteboard_set_items),
            ("items", pasteboard_items),
            ("numberOfItems", pasteboard_number_of_items),
            ("setPersistent:", pasteboard_set_persistent),
            ("isPersistent", pasteboard_is_persistent),
            ("name", pasteboard_name),
            ("pasteboardTypes", pasteboard_types),
            ("containsPasteboardTypes:", pasteboard_contains_types),
            ("changeCount", change_count),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn pasteboard_keeps_items_apart() {
        let mut b = Bench::new();
        let name = b.string("com.example.items");
        let board = b.class_msg("UIPasteboard", "pasteboardWithName:create:", &[name, 1]);
        assert_eq!(b.msg(board, "numberOfItems", &[]), 0);
        let first = b.dict(&[("public.utf8-plain-text", "one")]);
        let second = b.dict(&[("public.utf8-plain-text", "two"), ("public.url", "https://example.com")]);
        let list = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(list, "addObject:", &[first]);
        b.msg(list, "addObject:", &[second]);
        b.msg(board, "setItems:", &[list]);
        assert_eq!(b.msg(board, "numberOfItems", &[]), 2);
        let items = b.msg(board, "items", &[]);
        assert_eq!(b.msg(items, "count", &[]), 2);
        let last = b.msg(items, "objectAtIndex:", &[1]);
        assert_eq!(b.msg(last, "count", &[]), 2);
        let s = b.msg(board, "string", &[]);
        assert_eq!(b.string_of(s).as_deref(), Some("one"));
        let types = b.msg(board, "pasteboardTypes", &[]);
        assert_eq!(b.msg(types, "count", &[]), 1);
        let text = b.string("three");
        b.msg(board, "setString:", &[text]);
        assert_eq!(b.msg(board, "numberOfItems", &[]), 1);
    }

    #[test]
    fn plural_setters_store_one_item_each() {
        let mut b = Bench::new();
        let name = b.string("com.example.typed");
        let board = b.class_msg("UIPasteboard", "pasteboardWithName:create:", &[name, 1]);
        assert_eq!(b.msg(board, "hasStrings", &[]) & 0xff, 0);
        assert_eq!(b.msg(board, "strings", &[]), 0);
        let list = b.class_msg("NSMutableArray", "array", &[]);
        for s in ["first", "second"] {
            let s = b.string(s);
            b.msg(list, "addObject:", &[s]);
        }
        b.msg(board, "setStrings:", &[list]);
        assert_eq!(b.msg(board, "numberOfItems", &[]), 2);
        assert_eq!(b.msg(board, "hasStrings", &[]) & 0xff, 1);
        assert_eq!(b.msg(board, "hasURLs", &[]) & 0xff, 0);
        let strings = b.msg(board, "strings", &[]);
        assert_eq!(b.msg(strings, "count", &[]), 2);
        let second = b.msg(strings, "objectAtIndex:", &[1]);
        assert_eq!(b.string_of(second).as_deref(), Some("second"));
        let first = b.msg(board, "string", &[]);
        assert_eq!(b.string_of(first).as_deref(), Some("first"));
        let text = b.string("https://example.com/a");
        let url = b.class_msg("NSURL", "URLWithString:", &[text]);
        b.msg(board, "setURL:", &[url]);
        assert_eq!(b.msg(board, "numberOfItems", &[]), 1);
        assert_eq!(b.msg(board, "hasStrings", &[]) & 0xff, 0);
        assert_eq!(b.msg(board, "hasURLs", &[]) & 0xff, 1);
        let got = b.msg(board, "URL", &[]);
        let abs = b.msg(got, "absoluteString", &[]);
        assert_eq!(b.string_of(abs).as_deref(), Some("https://example.com/a"));
        assert_eq!(b.msg(board, "string", &[]), 0);
        let red = b.class_msg("UIColor", "redColor", &[]);
        let blue = b.class_msg("UIColor", "blueColor", &[]);
        let colors = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(colors, "addObject:", &[red]);
        b.msg(colors, "addObject:", &[blue]);
        b.msg(board, "setColors:", &[colors]);
        assert_eq!(b.msg(board, "hasColors", &[]) & 0xff, 1);
        let got = b.msg(board, "colors", &[]);
        assert_eq!(b.msg(got, "count", &[]), 2);
        let c = b.msg(board, "color", &[]);
        assert_eq!(b.msg(c, "isEqual:", &[red]) & 0xff, 1);
        b.msg(board, "setColor:", &[0]);
        assert_eq!(b.msg(board, "numberOfItems", &[]), 0);
        assert_eq!(b.msg(board, "hasImages", &[]) & 0xff, 0);
        assert_eq!(b.msg(board, "images", &[]), 0);
    }

    #[test]
    fn general_pasteboard_is_persistent() {
        let mut b = Bench::new();
        let general = b.class_msg("UIPasteboard", "generalPasteboard", &[]);
        assert_eq!(b.msg(general, "isPersistent", &[]) & 0xff, 1);
        let name = b.string("com.example.flag");
        let board = b.class_msg("UIPasteboard", "pasteboardWithName:create:", &[name, 1]);
        assert_eq!(b.msg(board, "isPersistent", &[]) & 0xff, 0);
        b.msg(board, "setPersistent:", &[1]);
        assert_eq!(b.msg(board, "isPersistent", &[]) & 0xff, 1);
    }
}

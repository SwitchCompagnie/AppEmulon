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
}

fn replace_items(m: &mut Machine, this: Id, items: Vec<(Id, Id)>) {
    let before = pasteboard_type_names(m, this);
    let old = m.objc.host_mut::<PasteboardData>(this).map(|p| {
        p.change_count += 1;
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
    m.objc.set_host(o, PasteboardData { name, items: Vec::new(), change_count: 0 });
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
    m.objc.set_host(o, PasteboardData { name, items: Vec::new(), change_count: 0 });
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
    m.objc.set_host(o, PasteboardData { name, items: Vec::new(), change_count: 0 });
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
    let items = m.objc.host::<PasteboardData>(this).map(|p| p.items.clone()).unwrap_or_default();
    for (t, d) in items {
        if crate::foundation::util::obj_equal(m, t, ty) {
            m.ret_u32(d);
            return;
        }
    }
    m.ret_u32(0);
}

fn pasteboard_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<PasteboardData>(this).map(|p| p.items.clone()).unwrap_or_default();
    for (t, d) in items {
        let ts = to_rust(m, t);
        if ts == "public.utf8-plain-text" || ts == "public.text" {
            let r = if objc::is_kind_of(m, d, "NSString") {
                d
            } else {
                let b = crate::foundation::data::bytes_of(m, d);
                new_autoreleased(m, &String::from_utf8_lossy(&b))
            };
            m.ret_u32(r);
            return;
        }
    }
    m.ret_u32(0);
}

fn pasteboard_set_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let ty = crate::foundation::string::new_string(m, "public.utf8-plain-text");
    let s = objc::msg(m, s, "copy", &[]);
    replace_items(m, this, vec![(ty, s)]);
}

fn pasteboard_set_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let mut items = Vec::new();
    for d in crate::foundation::array::items_of(m, arr) {
        for (k, v) in crate::foundation::dictionary::entries(m, d) {
            let k = objc::msg(m, k, "copy", &[]);
            let v = objc::msg(m, v, "copy", &[]);
            items.push((k, v));
        }
    }
    replace_items(m, this, items);
}

fn pasteboard_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = m.objc.host::<PasteboardData>(this).map(|p| p.items.clone()).unwrap_or_default();
    let r = if items.is_empty() {
        crate::foundation::array::new_array_autoreleased(m, &[])
    } else {
        let d = crate::foundation::dictionary::new_dict(m, &items);
        let a = crate::foundation::array::new_array_autoreleased(m, &[d]);
        objc::release(m, d);
        a
    };
    m.ret_u32(r);
}

fn pasteboard_set_persistent(m: &mut Machine) {
    let (_this, _sel, _p): (Id, Sel, bool) = m.args();
}

fn pasteboard_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PasteboardData>(this).map(|p| p.name).unwrap_or(NIL);
    m.ret_u32(r);
}

fn pasteboard_type_names(m: &mut Machine, this: Id) -> Vec<String> {
    let types: Vec<Id> = m.objc.host::<PasteboardData>(this).map(|d| d.items.iter().map(|(t, _)| *t).collect()).unwrap_or_default();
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
            ("setItems:", pasteboard_set_items),
            ("items", pasteboard_items),
            ("setPersistent:", pasteboard_set_persistent),
            ("name", pasteboard_name),
            ("pasteboardTypes", pasteboard_types),
            ("containsPasteboardTypes:", pasteboard_contains_types),
            ("changeCount", change_count),
        ],
    },
];

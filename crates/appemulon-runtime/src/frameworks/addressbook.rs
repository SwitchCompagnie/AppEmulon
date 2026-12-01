use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const FIRST_NAME: i32 = 0;
const LAST_NAME: i32 = 1;
const PHONE: i32 = 3;
const EMAIL: i32 = 4;
const MIDDLE_NAME: i32 = 6;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PersonData {
    values: HashMap<i32, Id>,
    image: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MultiValueData {
    entries: Vec<(Id, Id)>,
}

fn book_create(m: &mut Machine) {
    let cls = objc::class_named(m, "ABAddressBook");
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn copy_all_people(m: &mut Machine) {
    let (_book,): (Id,) = m.args();
    let a = crate::foundation::array::new_array_autoreleased(m, &[]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

fn person_count(m: &mut Machine) {
    let (_book,): (Id,) = m.args();
    m.ret_u32(0);
}

fn person_create(m: &mut Machine) {
    let cls = objc::class_named(m, "ABPerson");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PersonData::default());
    m.ret_u32(o);
}

fn person(m: &mut Machine, p: Id) -> &mut PersonData {
    if m.objc.host::<PersonData>(p).is_none() {
        m.crash(&format!("AddressBook record function called with {p:#x}, which is not an ABPerson"));
    }
    m.objc.host_mut::<PersonData>(p).expect("person")
}

fn record_copy_value(m: &mut Machine) {
    let (p, prop): (Id, i32) = m.args();
    let v = person(m, p).values.get(&prop).copied().unwrap_or(NIL);
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn record_set_value(m: &mut Machine) {
    let (p, prop, value, _err): (Id, i32, Id, GuestPtr) = m.args();
    let v = objc::retain(m, value);
    let old = person(m, p).values.insert(prop, v);
    if let Some(o) = old {
        objc::release(m, o);
    }
    m.ret_bool(true);
}

fn person_copy_image(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let img = person(m, p).image;
    let r = objc::retain(m, img);
    m.ret_u32(r);
}

fn person_has_image(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let r = person(m, p).image != NIL;
    m.ret_bool(r);
}

fn person_set_image(m: &mut Machine) {
    let (p, data, _err): (Id, Id, GuestPtr) = m.args();
    let d = objc::retain(m, data);
    let old = std::mem::replace(&mut person(m, p).image, d);
    objc::release(m, old);
    m.ret_bool(true);
}

fn person_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((vals, img)) = m.objc.host::<PersonData>(this).map(|d| (d.values.values().copied().collect::<Vec<_>>(), d.image)) {
        for v in vals {
            objc::release(m, v);
        }
        objc::release(m, img);
    }
    objc::free_object(m, this);
}

fn name_of(m: &mut Machine, p: Id, prop: i32) -> String {
    let v = person(m, p).values.get(&prop).copied().unwrap_or(NIL);
    if v == NIL { String::new() } else { to_rust(m, v) }
}

fn compare_by_name(m: &mut Machine) {
    let (a, b, ordering): (Id, Id, u32) = m.args();
    let key = |m: &mut Machine, p: Id| {
        let first = name_of(m, p, FIRST_NAME).to_lowercase();
        let last = name_of(m, p, LAST_NAME).to_lowercase();
        if ordering == 0 { (first, last) } else { (last, first) }
    };
    let ka = key(m, a);
    let kb = key(m, b);
    m.ret_i32(match ka.cmp(&kb) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    });
}

fn sort_ordering(m: &mut Machine) {
    m.ret_u32(1);
}

fn multi_create(m: &mut Machine) {
    let (_kind,): (u32,) = m.args();
    let cls = objc::class_named(m, "ABMultiValue");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, MultiValueData::default());
    m.ret_u32(o);
}

fn multi(m: &mut Machine, mv: Id) -> &mut MultiValueData {
    if m.objc.host::<MultiValueData>(mv).is_none() {
        m.crash(&format!("ABMultiValue function called with {mv:#x}, which is not an ABMultiValue"));
    }
    m.objc.host_mut::<MultiValueData>(mv).expect("multivalue")
}

fn multi_add(m: &mut Machine) {
    let (mv, value, label, out_id): (Id, Id, Id, GuestPtr) = m.args();
    let v = objc::retain(m, value);
    let l = objc::retain(m, label);
    let d = multi(m, mv);
    d.entries.push((l, v));
    let id = d.entries.len() as u32 - 1;
    if out_id != 0 {
        m.mem_mut().write_u32(out_id, id);
    }
    m.ret_bool(true);
}

fn multi_count(m: &mut Machine) {
    let (mv,): (Id,) = m.args();
    let r = multi(m, mv).entries.len() as u32;
    m.ret_u32(r);
}

fn multi_copy_value(m: &mut Machine) {
    let (mv, i): (Id, u32) = m.args();
    let v = multi(m, mv).entries.get(i as usize).map(|e| e.1);
    let Some(v) = v else {
        objc::raise_exception(m, "NSRangeException", &format!("ABMultiValueCopyValueAtIndex: index {i} out of range"));
    };
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn multi_copy_label(m: &mut Machine) {
    let (mv, i): (Id, u32) = m.args();
    let v = multi(m, mv).entries.get(i as usize).map(|e| e.0);
    let Some(v) = v else {
        objc::raise_exception(m, "NSRangeException", &format!("ABMultiValueCopyLabelAtIndex: index {i} out of range"));
    };
    let r = objc::retain(m, v);
    m.ret_u32(r);
}

fn multi_index_for_identifier(m: &mut Machine) {
    let (mv, id): (Id, i32) = m.args();
    let n = multi(m, mv).entries.len() as i32;
    m.ret_i32(if id >= 0 && id < n { id } else { -1 });
}

fn record_get_id(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    person(m, p);
    m.ret_i32(-1);
}

fn multi_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(entries) = m.objc.host::<MultiValueData>(this).map(|d| d.entries.clone()) {
        for (l, v) in entries {
            objc::release(m, l);
            objc::release(m, v);
        }
    }
    objc::free_object(m, this);
}

fn int_cell(m: &mut Machine, v: i32) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, v as u32);
    p
}

fn k_first(m: &mut Machine) -> GuestPtr {
    int_cell(m, FIRST_NAME)
}

fn k_last(m: &mut Machine) -> GuestPtr {
    int_cell(m, LAST_NAME)
}

fn k_middle(m: &mut Machine) -> GuestPtr {
    int_cell(m, MIDDLE_NAME)
}

fn k_phone(m: &mut Machine) -> GuestPtr {
    int_cell(m, PHONE)
}

fn k_email(m: &mut Machine) -> GuestPtr {
    int_cell(m, EMAIL)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_ABAddressBookCreate", book_create),
    ("_ABAddressBookCopyArrayOfAllPeople", copy_all_people),
    ("_ABAddressBookGetPersonCount", person_count),
    ("_ABPersonCreate", person_create),
    ("_ABRecordCopyValue", record_copy_value),
    ("_ABRecordSetValue", record_set_value),
    ("_ABPersonCopyImageData", person_copy_image),
    ("_ABPersonHasImageData", person_has_image),
    ("_ABPersonSetImageData", person_set_image),
    ("_ABPersonComparePeopleByName", compare_by_name),
    ("_ABPersonGetSortOrdering", sort_ordering),
    ("_ABMultiValueCreateMutable", multi_create),
    ("_ABMultiValueAddValueAndLabel", multi_add),
    ("_ABMultiValueGetCount", multi_count),
    ("_ABMultiValueGetIndexForIdentifier", multi_index_for_identifier),
    ("_ABRecordGetRecordID", record_get_id),
    ("_ABMultiValueCopyValueAtIndex", multi_copy_value),
    ("_ABMultiValueCopyLabelAtIndex", multi_copy_label),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kABPersonFirstNameProperty", k_first),
    ("_kABPersonLastNameProperty", k_last),
    ("_kABPersonMiddleNameProperty", k_middle),
    ("_kABPersonPhoneProperty", k_phone),
    ("_kABPersonEmailProperty", k_email),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PickerData {
    delegate: Id,
    properties: Id,
    book: GuestPtr,
}

fn picker_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext::<PickerData>(m, this).delegate;
    m.ret_u32(r);
}

fn picker_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    crate::uikit::ext::<PickerData>(m, this).delegate = d;
}

fn picker_properties(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext::<PickerData>(m, this).properties;
    m.ret_u32(r);
}

fn picker_set_properties(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut crate::uikit::ext::<PickerData>(m, this).properties, v);
    objc::release(m, old);
}

fn picker_book(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = crate::uikit::ext::<PickerData>(m, this).book;
    m.ret_u32(r);
}

fn picker_set_book(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, GuestPtr) = m.args();
    crate::uikit::ext::<PickerData>(m, this).book = b;
}

fn picker_load_view(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.crash("ABPeoplePickerNavigationController: the contact picker interface is not implemented yet");
}

fn picker_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<PickerData>(m, this) {
        objc::release(m, d.properties);
    }
    let s = objc::sel(m, "dealloc");
    let sup = objc::class_named(m, "UINavigationController");
    if let Some(imp) = m.objc.lookup_imp(sup, s) {
        objc::call_imp(m, imp, &[this, s]);
    }
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "ABPeoplePickerNavigationController",
        superclass: Some("UINavigationController"),
        class_methods: &[],
        instance_methods: &[
            ("peoplePickerDelegate", picker_delegate),
            ("setPeoplePickerDelegate:", picker_set_delegate),
            ("displayedProperties", picker_properties),
            ("setDisplayedProperties:", picker_set_properties),
            ("addressBook", picker_book),
            ("setAddressBook:", picker_set_book),
            ("loadView", picker_load_view),
            ("dealloc", picker_dealloc),
        ],
    },
    ClassTemplate { name: "ABAddressBook", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "ABPerson", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", person_dealloc)] },
    ClassTemplate { name: "ABMultiValue", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", multi_dealloc)] },
];

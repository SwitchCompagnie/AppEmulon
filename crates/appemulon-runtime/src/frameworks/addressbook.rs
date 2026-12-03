use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::{BTreeMap, HashMap};

const FIRST_NAME: i32 = 0;
const LAST_NAME: i32 = 1;
const PHONE: i32 = 3;
const EMAIL: i32 = 4;
const ADDRESS: i32 = 5;
const MIDDLE_NAME: i32 = 6;
const ORGANIZATION: i32 = 10;
const NICKNAME: i32 = 19;
const PREFIX: i32 = 20;
const SUFFIX: i32 = 21;
const URL: i32 = 22;
const DEPARTMENT: i32 = 11;
const INSTANT_MESSAGE: i32 = 13;
const NOTE: i32 = 14;
const BIRTHDAY: i32 = 17;
const JOB_TITLE: i32 = 18;

const STRING_TYPE: u32 = 1;
const INTEGER_TYPE: u32 = 2;
const DATE_TYPE: u32 = 4;
const DICTIONARY_TYPE: u32 = 5;
const MULTI_MASK: u32 = 0x100;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    records: BTreeMap<i32, Id>,
    next_record_id: i32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct BookData {
    added: Vec<Id>,
    removed: Vec<i32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PersonData {
    values: HashMap<i32, Id>,
    image: Id,
    #[serde(default)]
    record_id: Option<i32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MultiValueData {
    entries: Vec<(Id, Id)>,
    #[serde(default)]
    ids: Vec<i32>,
    #[serde(default)]
    next_id: i32,
}

impl MultiValueData {
    fn identifier(&self, i: usize) -> i32 {
        self.ids.get(i).copied().unwrap_or(i as i32)
    }

    fn push(&mut self, label: Id, value: Id) -> i32 {
        while self.ids.len() < self.entries.len() {
            self.ids.push(self.ids.len() as i32);
        }
        let id = self.next_id.max(self.entries.len() as i32);
        self.next_id = id + 1;
        self.entries.push((label, value));
        self.ids.push(id);
        id
    }
}

fn new_book(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "ABAddressBook");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, BookData::default());
    o
}

fn book(m: &mut Machine, b: Id) -> &mut BookData {
    if m.objc.host::<BookData>(b).is_none() {
        m.crash(&format!("AddressBook function called with {b:#x}, which is not an ABAddressBook"));
    }
    m.objc.host_mut::<BookData>(b).expect("address book")
}

fn book_create(m: &mut Machine) {
    let o = new_book(m);
    m.ret_u32(o);
}

fn book_create_with_options(m: &mut Machine) {
    let (_options, err): (Id, GuestPtr) = m.args();
    if err != 0 {
        m.mem_mut().write_u32(err, 0);
    }
    let o = new_book(m);
    m.ret_u32(o);
}

fn authorization_status(m: &mut Machine) {
    m.ret_i32(3);
}

fn request_access(m: &mut Machine) {
    let (b, completion): (Id, GuestPtr) = m.args();
    book(m, b);
    crate::foundation::runloop::call_block_later_raw(m, completion, &[1, 0], &[]);
}

fn visible_people(m: &mut Machine, b: Id) -> Vec<Id> {
    let (added, removed) = {
        let d = book(m, b);
        (d.added.clone(), d.removed.clone())
    };
    let mut people: Vec<Id> = m.fw.addressbook.records.iter().filter(|(id, _)| !removed.contains(id)).map(|(_, p)| *p).collect();
    people.extend(added);
    people
}

fn copy_all_people(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let people = visible_people(m, b);
    let a = crate::foundation::array::new_array_autoreleased(m, &people);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

fn person_count(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let n = visible_people(m, b).len() as u32;
    m.ret_u32(n);
}

fn clear_error(m: &mut Machine, err: GuestPtr) {
    if err != 0 {
        m.mem_mut().write_u32(err, 0);
    }
}

fn add_record(m: &mut Machine) {
    let (b, record, err): (Id, Id, GuestPtr) = m.args();
    clear_error(m, err);
    let rid = person(m, record).record_id;
    let d = book(m, b);
    if let Some(id) = rid {
        d.removed.retain(|r| *r != id);
    } else if !d.added.contains(&record) {
        d.added.push(record);
        objc::retain(m, record);
    }
    m.ret_bool(true);
}

fn remove_record(m: &mut Machine) {
    let (b, record, err): (Id, Id, GuestPtr) = m.args();
    clear_error(m, err);
    let rid = person(m, record).record_id;
    let pending = book(m, b).added.iter().position(|p| *p == record);
    let found = if let Some(i) = pending {
        book(m, b).added.remove(i);
        objc::release(m, record);
        true
    } else if let Some(id) = rid.filter(|id| m.fw.addressbook.records.contains_key(id)) {
        let d = book(m, b);
        if !d.removed.contains(&id) {
            d.removed.push(id);
        }
        true
    } else {
        false
    };
    m.ret_bool(found);
}

fn book_save(m: &mut Machine) {
    let (b, err): (Id, GuestPtr) = m.args();
    clear_error(m, err);
    let (added, removed) = {
        let d = book(m, b);
        (std::mem::take(&mut d.added), std::mem::take(&mut d.removed))
    };
    for id in removed {
        if let Some(p) = m.fw.addressbook.records.remove(&id) {
            person(m, p).record_id = None;
            objc::release(m, p);
        }
    }
    for p in added {
        let st = &mut m.fw.addressbook;
        st.next_record_id = st.next_record_id.max(0) + 1;
        let id = st.next_record_id;
        st.records.insert(id, p);
        person(m, p).record_id = Some(id);
    }
    m.ret_bool(true);
}

fn has_unsaved_changes(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let d = book(m, b);
    let r = !d.added.is_empty() || !d.removed.is_empty();
    m.ret_bool(r);
}

fn person_with_record_id(m: &mut Machine) {
    let (b, id): (Id, i32) = m.args();
    let removed = book(m, b).removed.contains(&id);
    let p = if removed { NIL } else { m.fw.addressbook.records.get(&id).copied().unwrap_or(NIL) };
    m.ret_u32(p);
}

fn book_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(added) = m.objc.host::<BookData>(this).map(|d| d.added.clone()) {
        for p in added {
            objc::release(m, p);
        }
    }
    objc::free_object(m, this);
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
    let id = multi(m, mv).push(l, v);
    if out_id != 0 {
        m.mem_mut().write_u32(out_id, id as u32);
    }
    m.ret_bool(true);
}

fn multi_mutable_copy(m: &mut Machine) {
    let (src,): (Id,) = m.args();
    let entries = multi(m, src).entries.clone();
    let cls = objc::class_named(m, "ABMultiValue");
    let o = alloc_object(m, cls);
    let mut d = MultiValueData::default();
    for (l, v) in entries {
        let l = objc::retain(m, l);
        let v = objc::retain(m, v);
        d.push(l, v);
    }
    m.objc.set_host(o, d);
    m.ret_u32(o);
}

fn multi_remove(m: &mut Machine) {
    let (mv, i): (Id, u32) = m.args();
    let i = i as usize;
    if i >= multi(m, mv).entries.len() {
        objc::raise_exception(m, "NSRangeException", &format!("ABMultiValueRemoveValueAndLabelAtIndex: index {i} out of range"));
    }
    let d = multi(m, mv);
    let (l, v) = d.entries.remove(i);
    if i < d.ids.len() {
        d.ids.remove(i);
    }
    objc::release(m, l);
    objc::release(m, v);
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
    let d = multi(m, mv);
    let r = (0..d.entries.len()).find(|i| d.identifier(*i) == id).map_or(-1, |i| i as i32);
    m.ret_i32(r);
}

fn record_get_id(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let r = person(m, p).record_id.unwrap_or(-1);
    m.ret_i32(r);
}

fn record_get_type(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    person(m, p);
    m.ret_u32(0);
}

fn type_of_property(m: &mut Machine) {
    let (prop,): (i32,) = m.args();
    let t = match prop {
        0 | 1 | 6..=11 | 14 | 18..=21 => STRING_TYPE,
        16 => INTEGER_TYPE,
        15 | 17 | 26 | 27 => DATE_TYPE,
        3 | 4 | 22 | 23 => MULTI_MASK | STRING_TYPE,
        5 | 13 | 46 => MULTI_MASK | DICTIONARY_TYPE,
        12 => MULTI_MASK | DATE_TYPE,
        _ => 0,
    };
    m.ret_u32(t);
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

fn k_department(m: &mut Machine) -> GuestPtr {
    int_cell(m, DEPARTMENT)
}

fn k_instant_message(m: &mut Machine) -> GuestPtr {
    int_cell(m, INSTANT_MESSAGE)
}

fn k_note(m: &mut Machine) -> GuestPtr {
    int_cell(m, NOTE)
}

fn k_birthday(m: &mut Machine) -> GuestPtr {
    int_cell(m, BIRTHDAY)
}

fn k_job_title(m: &mut Machine) -> GuestPtr {
    int_cell(m, JOB_TITLE)
}

fn k_im_service(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "service")
}

fn k_im_username(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "username")
}

fn k_url(m: &mut Machine) -> GuestPtr {
    int_cell(m, URL)
}

fn record_copy_composite_name(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let mut parts = Vec::new();
    for prop in [PREFIX, FIRST_NAME, MIDDLE_NAME, LAST_NAME, SUFFIX] {
        let v = person(m, p).values.get(&prop).copied().unwrap_or(NIL);
        if v != NIL {
            let s = to_rust(m, v);
            if !s.is_empty() {
                parts.push(s);
            }
        }
    }
    if parts.is_empty() {
        let org = person(m, p).values.get(&ORGANIZATION).copied().unwrap_or(NIL);
        if org != NIL {
            parts.push(to_rust(m, org));
        }
    }
    let r = if parts.is_empty() { NIL } else { crate::foundation::string::new_string(m, &parts.join(" ")) };
    m.ret_u32(r);
}

fn k_email(m: &mut Machine) -> GuestPtr {
    int_cell(m, EMAIL)
}

fn k_address(m: &mut Machine) -> GuestPtr {
    int_cell(m, ADDRESS)
}

fn k_nickname(m: &mut Machine) -> GuestPtr {
    int_cell(m, NICKNAME)
}

fn k_organization(m: &mut Machine) -> GuestPtr {
    int_cell(m, ORGANIZATION)
}

fn k_prefix(m: &mut Machine) -> GuestPtr {
    int_cell(m, PREFIX)
}

fn k_suffix(m: &mut Machine) -> GuestPtr {
    int_cell(m, SUFFIX)
}

fn key_street(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "Street")
}

fn key_city(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "City")
}

fn key_state(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "State")
}

fn key_zip(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "ZIP")
}

fn key_country(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "Country")
}

fn key_country_code(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "CountryCode")
}

fn label_home_page(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "_$!<HomePage>!$_")
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_ABAddressBookCreate", book_create),
    ("_ABAddressBookCopyArrayOfAllPeople", copy_all_people),
    ("_ABAddressBookGetPersonCount", person_count),
    ("_ABAddressBookCreateWithOptions", book_create_with_options),
    ("_ABAddressBookGetAuthorizationStatus", authorization_status),
    ("_ABAddressBookRequestAccessWithCompletion", request_access),
    ("_ABAddressBookAddRecord", add_record),
    ("_ABAddressBookRemoveRecord", remove_record),
    ("_ABAddressBookSave", book_save),
    ("_ABAddressBookHasUnsavedChanges", has_unsaved_changes),
    ("_ABAddressBookGetPersonWithRecordID", person_with_record_id),
    ("_ABRecordGetRecordType", record_get_type),
    ("_ABPersonGetTypeOfProperty", type_of_property),
    ("_ABMultiValueCreateMutableCopy", multi_mutable_copy),
    ("_ABMultiValueRemoveValueAndLabelAtIndex", multi_remove),
    ("_ABPersonCreate", person_create),
    ("_ABRecordCopyValue", record_copy_value),
    ("_ABRecordCopyCompositeName", record_copy_composite_name),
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

fn label_work(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "_$!<Work>!$_")
}

fn label_home(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "_$!<Home>!$_")
}

fn label_other(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "_$!<Other>!$_")
}

fn label_mobile(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "_$!<Mobile>!$_")
}

fn label_iphone(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "iPhone")
}

fn label_main(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "_$!<Main>!$_")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kABWorkLabel", label_work),
    ("_kABHomeLabel", label_home),
    ("_kABOtherLabel", label_other),
    ("_kABPersonPhoneMobileLabel", label_mobile),
    ("_kABPersonPhoneIPhoneLabel", label_iphone),
    ("_kABPersonPhoneMainLabel", label_main),
    ("_kABPersonFirstNameProperty", k_first),
    ("_kABPersonLastNameProperty", k_last),
    ("_kABPersonMiddleNameProperty", k_middle),
    ("_kABPersonPhoneProperty", k_phone),
    ("_kABPersonEmailProperty", k_email),
    ("_kABPersonURLProperty", k_url),
    ("_kABPersonDepartmentProperty", k_department),
    ("_kABPersonInstantMessageProperty", k_instant_message),
    ("_kABPersonNoteProperty", k_note),
    ("_kABPersonBirthdayProperty", k_birthday),
    ("_kABPersonJobTitleProperty", k_job_title),
    ("_kABPersonInstantMessageServiceKey", k_im_service),
    ("_kABPersonInstantMessageUsernameKey", k_im_username),
    ("_kABPersonAddressProperty", k_address),
    ("_kABPersonNicknameProperty", k_nickname),
    ("_kABPersonOrganizationProperty", k_organization),
    ("_kABPersonPrefixProperty", k_prefix),
    ("_kABPersonSuffixProperty", k_suffix),
    ("_kABPersonAddressStreetKey", key_street),
    ("_kABPersonAddressCityKey", key_city),
    ("_kABPersonAddressStateKey", key_state),
    ("_kABPersonAddressZIPKey", key_zip),
    ("_kABPersonAddressCountryKey", key_country),
    ("_kABPersonAddressCountryCodeKey", key_country_code),
    ("_kABPersonHomePageLabel", label_home_page),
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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PersonVcData {
    delegate: Id,
    person: Id,
    book: Id,
    group: Id,
    properties: Id,
    allows_editing: bool,
    actions_hidden: bool,
    linked: bool,
}

fn pvc(m: &mut Machine, this: Id) -> &mut PersonVcData {
    crate::uikit::ext::<PersonVcData>(m, this)
}

fn pvc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).delegate;
    m.ret_u32(r);
}

fn pvc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    pvc(m, this).delegate = d;
}

fn pvc_person(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).person;
    m.ret_u32(r);
}

fn pvc_set_person(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = objc::retain(m, p);
    let old = std::mem::replace(&mut pvc(m, this).person, p);
    objc::release(m, old);
}

fn pvc_book(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).book;
    m.ret_u32(r);
}

fn pvc_set_book(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, Id) = m.args();
    let b = objc::retain(m, b);
    let old = std::mem::replace(&mut pvc(m, this).book, b);
    objc::release(m, old);
}

fn pvc_group(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).group;
    m.ret_u32(r);
}

fn pvc_set_group(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    let g = objc::retain(m, g);
    let old = std::mem::replace(&mut pvc(m, this).group, g);
    objc::release(m, old);
}

fn pvc_properties(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).properties;
    m.ret_u32(r);
}

fn pvc_set_properties(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut pvc(m, this).properties, v);
    objc::release(m, old);
}

fn pvc_allows_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).allows_editing;
    m.ret_bool(r);
}

fn pvc_set_allows_editing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    pvc(m, this).allows_editing = v;
}

fn pvc_allows_actions(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !pvc(m, this).actions_hidden;
    m.ret_bool(r);
}

fn pvc_set_allows_actions(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    pvc(m, this).actions_hidden = !v;
}

fn pvc_linked(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pvc(m, this).linked;
    m.ret_bool(r);
}

fn pvc_set_linked(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    pvc(m, this).linked = v;
}

fn person_vc_load_view(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.crash("ABPersonViewController: the contact card interface is not implemented yet");
}

fn new_person_vc_load_view(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.crash("ABNewPersonViewController: the new contact interface is not implemented yet");
}

fn person_vc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = crate::uikit::ext_take::<PersonVcData>(m, this) {
        for o in [d.person, d.book, d.group, d.properties] {
            objc::release(m, o);
        }
    }
    let s = objc::sel(m, "dealloc");
    let sup = objc::class_named(m, "UIViewController");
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
    ClassTemplate { name: "ABAddressBook", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", book_dealloc)] },
    ClassTemplate { name: "ABPerson", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", person_dealloc)] },
    ClassTemplate { name: "ABMultiValue", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", multi_dealloc)] },
    ClassTemplate {
        name: "ABPersonViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("personViewDelegate", pvc_delegate),
            ("setPersonViewDelegate:", pvc_set_delegate),
            ("displayedPerson", pvc_person),
            ("setDisplayedPerson:", pvc_set_person),
            ("addressBook", pvc_book),
            ("setAddressBook:", pvc_set_book),
            ("displayedProperties", pvc_properties),
            ("setDisplayedProperties:", pvc_set_properties),
            ("allowsEditing", pvc_allows_editing),
            ("setAllowsEditing:", pvc_set_allows_editing),
            ("allowsActions", pvc_allows_actions),
            ("setAllowsActions:", pvc_set_allows_actions),
            ("shouldShowLinkedPeople", pvc_linked),
            ("setShouldShowLinkedPeople:", pvc_set_linked),
            ("loadView", person_vc_load_view),
            ("dealloc", person_vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "ABNewPersonViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("newPersonViewDelegate", pvc_delegate),
            ("setNewPersonViewDelegate:", pvc_set_delegate),
            ("displayedPerson", pvc_person),
            ("setDisplayedPerson:", pvc_set_person),
            ("addressBook", pvc_book),
            ("setAddressBook:", pvc_set_book),
            ("parentGroup", pvc_group),
            ("setParentGroup:", pvc_set_group),
            ("loadView", new_person_vc_load_view),
            ("dealloc", person_vc_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn saved_person_is_found_by_record_id() {
        let mut b = Bench::new();
        let err = b.alloc(4);
        b.write(err, &[0xff; 4]);
        let book = b.call_u32("_ABAddressBookCreateWithOptions", &[0, err]);
        assert_ne!(book, 0);
        assert_eq!(b.read_u32(err), 0);
        let person = b.call_u32("_ABPersonCreate", &[]);
        let name = b.string("Ada");
        assert_eq!(b.call_u32("_ABRecordSetValue", &[person, 0, name, 0]), 1);
        assert_eq!(b.call_u32("_ABRecordGetRecordID", &[person]) as i32, -1);
        assert_eq!(b.call_u32("_ABAddressBookAddRecord", &[book, person, 0]), 1);
        assert_eq!(b.call_u32("_ABAddressBookHasUnsavedChanges", &[book]), 1);
        assert_eq!(b.call_u32("_ABAddressBookGetPersonCount", &[book]), 1);
        assert_eq!(b.call_u32("_ABAddressBookSave", &[book, 0]), 1);
        assert_eq!(b.call_u32("_ABAddressBookHasUnsavedChanges", &[book]), 0);
        let id = b.call_u32("_ABRecordGetRecordID", &[person]) as i32;
        assert!(id > 0);
        let other = b.call_u32("_ABAddressBookCreate", &[]);
        let found = b.call_u32("_ABAddressBookGetPersonWithRecordID", &[other, id as u32]);
        assert_eq!(found, person);
        let v = b.call_u32("_ABRecordCopyValue", &[found, 0]);
        assert_eq!(b.to_string(v).as_deref(), Some("Ada"));
        assert_eq!(b.call_u32("_ABRecordGetRecordType", &[found]), 0);
        assert_eq!(b.call_u32("_ABPersonGetTypeOfProperty", &[5]), 0x105);
        assert_eq!(b.call_u32("_ABAddressBookRemoveRecord", &[other, person, 0]), 1);
        assert_eq!(b.call_u32("_ABAddressBookSave", &[other, 0]), 1);
        assert_eq!(b.call_u32("_ABAddressBookGetPersonWithRecordID", &[book, id as u32]), 0);
    }

    #[test]
    fn composite_name_joins_the_name_parts() {
        let mut b = Bench::new();
        let person = b.call_u32("_ABPersonCreate", &[]);
        let first = b.string("Ada");
        let last = b.string("Lovelace");
        assert_eq!(b.call_u32("_ABRecordSetValue", &[person, 0, first, 0]), 1);
        assert_eq!(b.call_u32("_ABRecordSetValue", &[person, 1, last, 0]), 1);
        let name = b.call_u32("_ABRecordCopyCompositeName", &[person]);
        assert_eq!(b.to_string(name).as_deref(), Some("Ada Lovelace"));
        let empty = b.call_u32("_ABPersonCreate", &[]);
        assert_eq!(b.call_u32("_ABRecordCopyCompositeName", &[empty]), 0);
    }
}

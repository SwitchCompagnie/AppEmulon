use crate::foundation::array::{items_of, new_array_autoreleased};
use crate::foundation::string::{new_autoreleased, new_string, to_rust};
use crate::foundation::util::{call_block, new_stop, release_all};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const AUTHORIZED: u32 = 3;
const SORT_USER_DEFAULT: u32 = 1;
const SORT_GIVEN_NAME: u32 = 2;
const SORT_FAMILY_NAME: u32 = 3;

const STRING_KEYS: [&str; 10] = ["givenName", "familyName", "middleName", "namePrefix", "nameSuffix", "nickname", "organizationName", "departmentName", "jobTitle", "note"];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct FetchRequest {
    keys: Id,
    predicate: Id,
    sort_order: u32,
    unify: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ContactData {
    identifier: Id,
    fields: Vec<(String, Id)>,
    fetched: Vec<String>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Labeled {
    identifier: Id,
    label: Id,
    value: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PhoneNumber {
    digits: Id,
}

fn store_status(m: &mut Machine) {
    let (_cls, _sel, _entity): (Class, Sel, u32) = m.args();
    m.ret_u32(AUTHORIZED);
}

fn store_request_access(m: &mut Machine) {
    let (_this, _sel, _entity, handler): (Id, Sel, u32, GuestPtr) = m.args();
    crate::foundation::runloop::call_block_later_raw(m, handler, &[1, NIL], &[]);
}

fn request(m: &mut Machine, this: Id) -> &mut FetchRequest {
    if m.objc.host::<FetchRequest>(this).is_none() {
        m.objc.set_host(this, FetchRequest { unify: true, ..Default::default() });
    }
    m.objc.host_mut::<FetchRequest>(this).expect("fetch request")
}

fn text_or_empty(m: &mut Machine, s: Id) -> String {
    if s == NIL { String::new() } else { to_rust(m, s) }
}

fn sort_key(m: &mut Machine, given: Id, family: Id, order: u32) -> Option<(String, String)> {
    let g = text_or_empty(m, given).to_lowercase();
    let f = text_or_empty(m, family).to_lowercase();
    match order {
        SORT_GIVEN_NAME => Some((g, f)),
        SORT_USER_DEFAULT | SORT_FAMILY_NAME => Some((f, g)),
        _ => None,
    }
}

fn labeled(m: &mut Machine, label: Id, value: Id) -> Id {
    let cls = objc::class_named(m, "CNLabeledValue");
    let o = alloc_object(m, cls);
    let uuid = objc::msg_class(m, "NSUUID", "UUID", &[]);
    let ident = msg(m, uuid, "UUIDString", &[]);
    let identifier = msg(m, ident, "copy", &[]);
    let label = objc::retain(m, label);
    let value = objc::retain(m, value);
    m.objc.set_host(o, Labeled { identifier, label, value });
    autorelease(m, o)
}

fn phone_number(m: &mut Machine, digits: Id) -> Id {
    let cls = objc::class_named(m, "CNPhoneNumber");
    let o = alloc_object(m, cls);
    let digits = if digits == NIL { new_string(m, "") } else { msg(m, digits, "copy", &[]) };
    m.objc.set_host(o, PhoneNumber { digits });
    autorelease(m, o)
}

fn contact_from(m: &mut Machine, p: &crate::frameworks::addressbook::PersonFields, fetched: Vec<String>) -> Id {
    let mut fields = Vec::new();
    let strings = [p.given, p.family, p.middle, p.prefix, p.suffix, p.nickname, p.organization, p.department, p.job_title, p.note];
    for (key, v) in STRING_KEYS.iter().zip(strings) {
        let s = if v == NIL { new_string(m, "") } else { msg(m, v, "copy", &[]) };
        fields.push((key.to_string(), s));
    }
    let mut phones = Vec::new();
    for (label, value) in &p.phones {
        let n = phone_number(m, *value);
        phones.push(labeled(m, *label, n));
    }
    let mut emails = Vec::new();
    for (label, value) in &p.emails {
        emails.push(labeled(m, *label, *value));
    }
    for (key, items) in [("phoneNumbers", phones), ("emailAddresses", emails)] {
        let a = new_array_autoreleased(m, &items);
        let a = objc::retain(m, a);
        fields.push((key.to_string(), a));
    }
    let identifier = new_string(m, &format!("{:08X}-0000-4000-8000-{:012X}:ABPerson", p.record_id, p.record_id));
    let cls = objc::class_named(m, "CNContact");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ContactData { identifier, fields, fetched });
    autorelease(m, o)
}

fn store_enumerate(m: &mut Machine) {
    let (_this, _sel, req, _err, block): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    if req == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[CNContactStore enumerateContactsWithFetchRequest:error:usingBlock:]: fetchRequest cannot be nil");
    }
    let (keys, predicate, order) = {
        let r = request(m, req);
        (r.keys, r.predicate, r.sort_order)
    };
    if predicate != NIL {
        m.crash("-[CNContactStore enumerateContactsWithFetchRequest:error:usingBlock:] with a predicate is not implemented");
    }
    let mut fetched = Vec::new();
    for k in items_of(m, keys) {
        if !objc::is_kind_of(m, k, "NSString") {
            m.crash("CNContactFetchRequest keysToFetch with key descriptors is not implemented");
        }
        fetched.push(to_rust(m, k));
    }
    let mut people = Vec::new();
    for p in crate::frameworks::addressbook::saved_people(m) {
        let k = sort_key(m, p.given, p.family, order);
        people.push((k, p));
    }
    people.sort_by(|a, b| a.0.cmp(&b.0));
    let stop = new_stop(m);
    for (_, p) in people {
        let c = contact_from(m, &p, fetched.clone());
        call_block(m, block, &[c, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
    m.ret_bool(true);
}

fn fr_init_keys(m: &mut Machine) {
    let (this, _sel, keys): (Id, Sel, Id) = m.args();
    let keys = if keys == NIL { NIL } else { msg(m, keys, "copy", &[]) };
    m.objc.set_host(this, FetchRequest { keys, unify: true, ..Default::default() });
    m.ret_u32(this);
}

fn fr_keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).keys;
    m.ret_u32(r);
}

fn fr_set_keys(m: &mut Machine) {
    let (this, _sel, keys): (Id, Sel, Id) = m.args();
    let keys = if keys == NIL { NIL } else { msg(m, keys, "copy", &[]) };
    let old = std::mem::replace(&mut request(m, this).keys, keys);
    objc::release(m, old);
}

fn fr_predicate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).predicate;
    m.ret_u32(r);
}

fn fr_set_predicate(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Id) = m.args();
    let p = objc::retain(m, p);
    let old = std::mem::replace(&mut request(m, this).predicate, p);
    objc::release(m, old);
}

fn fr_sort_order(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).sort_order;
    m.ret_u32(r);
}

fn fr_set_sort_order(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    request(m, this).sort_order = v;
}

fn fr_unify(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).unify;
    m.ret_bool(r);
}

fn fr_set_unify(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    request(m, this).unify = v;
}

fn fr_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((k, p)) = m.objc.host::<FetchRequest>(this).map(|r| (r.keys, r.predicate)) {
        release_all(m, &[k, p]);
    }
    free_object(m, this);
}

fn contact_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ContactData>(this).map(|c| c.identifier).unwrap_or(NIL);
    m.ret_u32(r);
}

fn contact_field(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let key = objc::sel_name(m, sel);
    let found = m.objc.host::<ContactData>(this).map(|c| (c.fetched.contains(&key), c.fields.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(NIL)));
    match found {
        Some((true, v)) => m.ret_u32(v),
        _ => objc::raise_exception(m, "CNPropertyNotFetchedException", "A property was not requested when contact was fetched."),
    }
}

fn contact_key_available(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = text_or_empty(m, key);
    let r = k == "identifier" || m.objc.host::<ContactData>(this).is_some_and(|c| c.fetched.contains(&k));
    m.ret_bool(r);
}


fn contact_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(mut all) = m.objc.host::<ContactData>(this).map(|c| c.fields.iter().map(|(_, v)| *v).collect::<Vec<Id>>()) {
        all.push(m.objc.host::<ContactData>(this).map(|c| c.identifier).unwrap_or(NIL));
        release_all(m, &all);
    }
    free_object(m, this);
}

fn lv_with(m: &mut Machine) {
    let (_cls, _sel, label, value): (Class, Sel, Id, Id) = m.args();
    let r = labeled(m, label, value);
    m.ret_u32(r);
}

fn lv_init(m: &mut Machine) {
    let (this, _sel, label, value): (Id, Sel, Id, Id) = m.args();
    let uuid = objc::msg_class(m, "NSUUID", "UUID", &[]);
    let ident = msg(m, uuid, "UUIDString", &[]);
    let identifier = msg(m, ident, "copy", &[]);
    let label = objc::retain(m, label);
    let value = objc::retain(m, value);
    m.objc.set_host(this, Labeled { identifier, label, value });
    m.ret_u32(this);
}

fn lv_part(m: &mut Machine, which: fn(&Labeled) -> Id) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<Labeled>(this).map(which).unwrap_or(NIL);
    m.ret_u32(r);
}

fn lv_label(m: &mut Machine) {
    lv_part(m, |l| l.label);
}

fn lv_value(m: &mut Machine) {
    lv_part(m, |l| l.value);
}

fn lv_identifier(m: &mut Machine) {
    lv_part(m, |l| l.identifier);
}

fn lv_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(all) = m.objc.host::<Labeled>(this).map(|l| [l.identifier, l.label, l.value]) {
        release_all(m, &all);
    }
    free_object(m, this);
}

fn pn_with(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Id) = m.args();
    let r = phone_number(m, s);
    m.ret_u32(r);
}

fn pn_init(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let digits = if s == NIL { new_string(m, "") } else { msg(m, s, "copy", &[]) };
    m.objc.set_host(this, PhoneNumber { digits });
    m.ret_u32(this);
}

fn pn_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PhoneNumber>(this).map(|p| p.digits).unwrap_or(NIL);
    m.ret_u32(r);
}

fn pn_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = m.objc.host::<PhoneNumber>(this).map(|p| p.digits);
    let b = m.objc.host::<PhoneNumber>(other).map(|p| p.digits);
    let r = match (a, b) {
        (Some(a), Some(b)) => msg(m, a, "isEqualToString:", &[b]) & 0xff != 0,
        _ => this == other,
    };
    m.ret_bool(r);
}

fn pn_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<PhoneNumber>(this).map(|p| p.digits).unwrap_or(NIL);
    let r = if s == NIL { this } else { msg(m, s, "hash", &[]) };
    m.ret_u32(r);
}

fn pn_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<PhoneNumber>(this).map(|p| p.digits).unwrap_or(NIL);
    let t = text_or_empty(m, s);
    let r = new_autoreleased(m, &format!("<CNPhoneNumber: {this:#x}: stringValue={t}>"));
    m.ret_u32(r);
}

fn pn_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<PhoneNumber>(this).map(|p| p.digits) {
        objc::release(m, d);
    }
    free_object(m, this);
}

fn immutable_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

macro_rules! cells {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { super::cfbase::string_cell(m, $v) })*
    };
}

cells! {
    k_identifier => "identifier",
    k_given => "givenName",
    k_family => "familyName",
    k_middle => "middleName",
    k_prefix => "namePrefix",
    k_suffix => "nameSuffix",
    k_nickname => "nickname",
    k_organization => "organizationName",
    k_department => "departmentName",
    k_job => "jobTitle",
    k_note => "note",
    k_emails => "emailAddresses",
    l_home => "_$!<Home>!$_",
    l_work => "_$!<Work>!$_",
    l_other => "_$!<Other>!$_",
    l_mobile => "_$!<Mobile>!$_",
    l_iphone => "iPhone",
    l_main => "_$!<Main>!$_",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_CNContactIdentifierKey", k_identifier),
    ("_CNContactGivenNameKey", k_given),
    ("_CNContactFamilyNameKey", k_family),
    ("_CNContactMiddleNameKey", k_middle),
    ("_CNContactNamePrefixKey", k_prefix),
    ("_CNContactNameSuffixKey", k_suffix),
    ("_CNContactNicknameKey", k_nickname),
    ("_CNContactOrganizationNameKey", k_organization),
    ("_CNContactDepartmentNameKey", k_department),
    ("_CNContactJobTitleKey", k_job),
    ("_CNContactNoteKey", k_note),
    ("_CNContactEmailAddressesKey", k_emails),
    ("_CNLabelHome", l_home),
    ("_CNLabelWork", l_work),
    ("_CNLabelOther", l_other),
    ("_CNLabelPhoneNumberMobile", l_mobile),
    ("_CNLabelPhoneNumberiPhone", l_iphone),
    ("_CNLabelPhoneNumberMain", l_main),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CNContactStore",
        superclass: Some("NSObject"),
        class_methods: &[("authorizationStatusForEntityType:", store_status)],
        instance_methods: &[("requestAccessForEntityType:completionHandler:", store_request_access), ("enumerateContactsWithFetchRequest:error:usingBlock:", store_enumerate)],
    },
    ClassTemplate {
        name: "CNContactFetchRequest",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithKeysToFetch:", fr_init_keys),
            ("keysToFetch", fr_keys),
            ("setKeysToFetch:", fr_set_keys),
            ("predicate", fr_predicate),
            ("setPredicate:", fr_set_predicate),
            ("sortOrder", fr_sort_order),
            ("setSortOrder:", fr_set_sort_order),
            ("unifyResults", fr_unify),
            ("setUnifyResults:", fr_set_unify),
            ("dealloc", fr_dealloc),
        ],
    },
    ClassTemplate {
        name: "CNContact",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("identifier", contact_identifier),
            ("givenName", contact_field),
            ("familyName", contact_field),
            ("middleName", contact_field),
            ("namePrefix", contact_field),
            ("nameSuffix", contact_field),
            ("nickname", contact_field),
            ("organizationName", contact_field),
            ("departmentName", contact_field),
            ("jobTitle", contact_field),
            ("note", contact_field),
            ("phoneNumbers", contact_field),
            ("emailAddresses", contact_field),
            ("isKeyAvailable:", contact_key_available),
            ("copyWithZone:", immutable_copy),
            ("dealloc", contact_dealloc),
        ],
    },
    ClassTemplate {
        name: "CNLabeledValue",
        superclass: Some("NSObject"),
        class_methods: &[("labeledValueWithLabel:value:", lv_with)],
        instance_methods: &[
            ("initWithLabel:value:", lv_init),
            ("label", lv_label),
            ("value", lv_value),
            ("identifier", lv_identifier),
            ("copyWithZone:", immutable_copy),
            ("dealloc", lv_dealloc),
        ],
    },
    ClassTemplate {
        name: "CNPhoneNumber",
        superclass: Some("NSObject"),
        class_methods: &[("phoneNumberWithStringValue:", pn_with)],
        instance_methods: &[
            ("initWithStringValue:", pn_init),
            ("stringValue", pn_value),
            ("isEqual:", pn_is_equal),
            ("hash", pn_hash),
            ("description", pn_description),
            ("copyWithZone:", immutable_copy),
            ("dealloc", pn_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::objc::{msg, Id};
    use crate::testbench::Bench;
    use crate::Machine;

    fn collect(m: &mut Machine) {
        let (block, contact, _stop): (u32, Id, u32) = m.args();
        let found = m.mem().read_u32(block + 20);
        msg(m, found, "addObject:", &[contact]);
    }

    #[test]
    fn contact_store_enumerates_saved_people() {
        let mut b = Bench::new();
        assert_eq!(b.class_msg("CNContactStore", "authorizationStatusForEntityType:", &[0]), 3);
        let book = b.call_u32("_ABAddressBookCreateWithOptions", &[0, 0]);
        let person = b.call_u32("_ABPersonCreate", &[]);
        let first = b.string("Ada");
        b.call_u32("_ABRecordSetValue", &[person, 0, first, 0]);
        let phones = b.call_u32("_ABMultiValueCreateMutable", &[0x101]);
        let label = b.string("_$!<Mobile>!$_");
        let number = b.string("555-0100");
        b.call_u32("_ABMultiValueAddValueAndLabel", &[phones, number, label, 0]);
        b.call_u32("_ABRecordSetValue", &[person, 3, phones, 0]);
        b.call_u32("_ABAddressBookAddRecord", &[book, person, 0]);
        b.call_u32("_ABAddressBookSave", &[book, 0]);

        let store = b.class_msg("CNContactStore", "new", &[]);
        let given = b.string("givenName");
        let phone_key = b.string("phoneNumbers");
        let keys = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(keys, "addObject:", &[given]);
        b.msg(keys, "addObject:", &[phone_key]);
        let req = b.class_msg("CNContactFetchRequest", "alloc", &[]);
        let req = b.msg(req, "initWithKeysToFetch:", &[keys]);
        let found = b.class_msg("NSMutableArray", "array", &[]);
        b.msg(found, "retain", &[]);
        let invoke = crate::dyld::host_fn_trampoline(&mut b.m, "test.collect_contact", collect);
        let desc = b.alloc(8);
        b.write(desc, &[0, 0, 0, 0, 24, 0, 0, 0]);
        let block = b.alloc(24);
        let words = [0u32, 1 << 28, 0, invoke, desc, found];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        b.write(block, &bytes);
        assert_eq!(b.msg(store, "enumerateContactsWithFetchRequest:error:usingBlock:", &[req, 0, block]) & 0xff, 1);
        assert_eq!(b.msg(found, "count", &[]), 1);
        let c = b.msg(found, "objectAtIndex:", &[0]);
        let name = b.msg(c, "givenName", &[]);
        assert_eq!(b.to_string(name).as_deref(), Some("Ada"));
        let nums = b.msg(c, "phoneNumbers", &[]);
        assert_eq!(b.msg(nums, "count", &[]), 1);
        let lv = b.msg(nums, "objectAtIndex:", &[0]);
        let l = b.msg(lv, "label", &[]);
        assert_eq!(b.to_string(l).as_deref(), Some("_$!<Mobile>!$_"));
        let v = b.msg(lv, "value", &[]);
        let s = b.msg(v, "stringValue", &[]);
        assert_eq!(b.to_string(s).as_deref(), Some("555-0100"));
        let family = b.string("familyName");
        assert_eq!(b.msg(c, "isKeyAvailable:", &[family]) & 0xff, 0);
    }
}

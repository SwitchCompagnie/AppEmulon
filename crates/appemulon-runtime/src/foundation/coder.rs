use super::number::NumberData;
use crate::objc::{self, free_object, isa, msg, responds_to, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::geometry::{Affine, Point, Rect, Size};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Val {
    Int(i64),
    Bool(bool),
    Float(f64),
    Data(Vec<u8>),
    Nil,
    Obj(usize),
    Str(String),
    Array(Vec<Val>),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub classes: Vec<String>,
    pub values: Vec<(String, Val)>,
    pub prim: Option<Val>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Archive {
    pub nib: bool,
    pub entries: Vec<Entry>,
    pub root: usize,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CoderData {
    archive: Archive,
    decoded: Vec<Option<Id>>,
    stack: Vec<usize>,
    pub owner: Id,
    pub externals: Vec<(String, Id)>,
    extra: Vec<Id>,
    buffers: Vec<GuestPtr>,
    delegate: Id,
    #[serde(default)]
    generic: std::collections::HashMap<usize, u32>,
    #[serde(default)]
    secure: bool,
    #[serde(default)]
    strings: Option<(Id, String)>,
    #[serde(default)]
    failure: Id,
    #[serde(default)]
    top_level: u32,
}

const CODER_READ_CORRUPT: i32 = 4864;
const CORRUPT_DESCRIPTION: &str = "The data couldn\u{2019}t be read because it isn\u{2019}t in the correct format.";

pub fn adopts_secure_coding(m: &mut Machine, cls: Class) -> bool {
    responds_to(m, cls, "supportsSecureCoding") && msg(m, cls, "supportsSecureCoding", &[]) & 0xff != 0
}

fn fail_unarchive(m: &mut Machine, c: Id, reason: &str) {
    if data(m, c).top_level == 0 {
        objc::raise_exception(m, "NSInvalidUnarchiveOperationException", reason);
    }
    if data(m, c).failure != NIL {
        return;
    }
    let e = super::error::new_error(m, "NSCocoaErrorDomain", CODER_READ_CORRUPT, CORRUPT_DESCRIPTION);
    let e = objc::retain(m, e);
    let d = data(m, c);
    d.failure = e;
    d.extra.push(e);
}

fn failed(m: &Machine, c: Id) -> bool {
    m.objc.host::<CoderData>(c).is_some_and(|d| d.failure != NIL)
}

fn fn_requires_secure(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CoderData>(this).is_some_and(|d| d.secure);
    m.ret_bool(r);
}

fn fn_set_requires_secure(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    if let Some(d) = m.objc.host_mut::<CoderData>(this) {
        d.secure = v & 0xff != 0;
    }
}

fn supports_secure_coding(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

macro_rules! secure_classes {
    ($($name:expr),* $(,)?) => {
        &[$(CategoryTemplate { class: $name, class_methods: &[("supportsSecureCoding", supports_secure_coding)], instance_methods: &[] }),*]
    };
}

pub const SECURE_CODING_CATEGORIES: &[CategoryTemplate] = secure_classes!(
    "NSString", "NSArray", "NSDictionary", "NSSet", "NSOrderedSet", "NSNumber", "NSValue", "NSData", "NSDate", "NSURL", "NSNull", "NSUUID", "NSIndexSet",
    "NSError", "NSLocale", "NSTimeZone", "NSCalendar", "NSDateComponents", "NSAttributedString", "NSCharacterSet", "NSSortDescriptor",
);

fn varint(b: &[u8], o: &mut usize) -> Result<u64, String> {
    let mut v = 0u64;
    let mut shift = 0;
    loop {
        let c = *b.get(*o).ok_or("truncated NIB archive")?;
        *o += 1;
        v |= ((c & 0x7f) as u64) << shift;
        shift += 7;
        if c & 0x80 != 0 {
            return Ok(v);
        }
        if shift > 63 {
            return Err("bad varint in NIB archive".into());
        }
    }
}

fn take<'a>(b: &'a [u8], o: &mut usize, n: usize) -> Result<&'a [u8], String> {
    let s = b.get(*o..*o + n).ok_or("truncated NIB archive")?;
    *o += n;
    Ok(s)
}

pub fn parse_nib_archive(b: &[u8]) -> Result<Archive, String> {
    if !b.starts_with(b"NIBArchive") || b.len() < 50 {
        return Err("not a NIBArchive".into());
    }
    let h: Vec<usize> = (0..10).map(|i| u32::from_le_bytes(b[10 + i * 4..14 + i * 4].try_into().unwrap()) as usize).collect();
    let (nobj, oobj, nkey, okey, nval, oval, ncls, ocls) = (h[2], h[3], h[4], h[5], h[6], h[7], h[8], h[9]);
    let mut o = okey;
    let mut keys = Vec::with_capacity(nkey);
    for _ in 0..nkey {
        let n = varint(b, &mut o)? as usize;
        keys.push(String::from_utf8_lossy(take(b, &mut o, n)?).into_owned());
    }
    let mut o = ocls;
    let mut classes: Vec<(String, Vec<usize>)> = Vec::with_capacity(ncls);
    for _ in 0..ncls {
        let n = varint(b, &mut o)? as usize;
        let extra = varint(b, &mut o)? as usize;
        let mut fallbacks = Vec::new();
        for _ in 0..extra {
            fallbacks.push(u32::from_le_bytes(take(b, &mut o, 4)?.try_into().unwrap()) as usize);
        }
        let name = String::from_utf8_lossy(take(b, &mut o, n)?).trim_end_matches('\0').to_string();
        classes.push((name, fallbacks));
    }
    let mut o = oval;
    let mut values = Vec::with_capacity(nval);
    for _ in 0..nval {
        let k = varint(b, &mut o)? as usize;
        let key = keys.get(k).cloned().ok_or("bad key index in NIB archive")?;
        let t = take(b, &mut o, 1)?[0];
        let v = match t {
            0 => Val::Int(take(b, &mut o, 1)?[0] as i8 as i64),
            1 => Val::Int(i16::from_le_bytes(take(b, &mut o, 2)?.try_into().unwrap()) as i64),
            2 => Val::Int(i32::from_le_bytes(take(b, &mut o, 4)?.try_into().unwrap()) as i64),
            3 => Val::Int(i64::from_le_bytes(take(b, &mut o, 8)?.try_into().unwrap())),
            4 => Val::Bool(false),
            5 => Val::Bool(true),
            6 => Val::Float(f32::from_le_bytes(take(b, &mut o, 4)?.try_into().unwrap()) as f64),
            7 => Val::Float(f64::from_le_bytes(take(b, &mut o, 8)?.try_into().unwrap())),
            8 => {
                let n = varint(b, &mut o)? as usize;
                Val::Data(take(b, &mut o, n)?.to_vec())
            }
            9 => Val::Nil,
            10 => Val::Obj(u32::from_le_bytes(take(b, &mut o, 4)?.try_into().unwrap()) as usize),
            _ => return Err(format!("unknown NIB value type {t}")),
        };
        values.push((key, v));
    }
    let mut o = oobj;
    let mut entries = Vec::with_capacity(nobj);
    for _ in 0..nobj {
        let c = varint(b, &mut o)? as usize;
        let vi = varint(b, &mut o)? as usize;
        let vc = varint(b, &mut o)? as usize;
        let (name, fallbacks) = classes.get(c).cloned().ok_or("bad class index in NIB archive")?;
        let mut names = vec![name];
        for f in fallbacks {
            if let Some((n, _)) = classes.get(f) {
                names.push(n.clone());
            }
        }
        let vals = values.get(vi..vi + vc).ok_or("bad value range in NIB archive")?.to_vec();
        entries.push(Entry { classes: names, values: vals, prim: None });
    }
    if entries.is_empty() {
        return Err("empty NIB archive".into());
    }
    Ok(Archive { nib: true, entries, root: 0 })
}

fn conv(v: &plist::Value) -> Val {
    match v {
        plist::Value::Uid(u) => Val::Obj(u.get() as usize),
        plist::Value::Integer(i) => Val::Int(i.as_signed().unwrap_or_else(|| i.as_unsigned().unwrap_or(0) as i64)),
        plist::Value::Real(r) => Val::Float(*r),
        plist::Value::Boolean(b) => Val::Bool(*b),
        plist::Value::String(s) => Val::Str(s.clone()),
        plist::Value::Data(d) => Val::Data(d.clone()),
        plist::Value::Array(a) => Val::Array(a.iter().map(conv).collect()),
        _ => Val::Nil,
    }
}

const XML_UID_KEY: &str = "CF$UID";

pub fn uids_as_xml(v: plist::Value) -> plist::Value {
    match v {
        plist::Value::Uid(u) => {
            let mut d = plist::Dictionary::new();
            d.insert(XML_UID_KEY.into(), plist::Value::Integer(u.get().into()));
            plist::Value::Dictionary(d)
        }
        plist::Value::Array(a) => plist::Value::Array(a.into_iter().map(uids_as_xml).collect()),
        plist::Value::Dictionary(d) => plist::Value::Dictionary(d.into_iter().map(|(k, v)| (k, uids_as_xml(v))).collect()),
        other => other,
    }
}

fn uids_from_xml(v: plist::Value) -> plist::Value {
    match v {
        plist::Value::Dictionary(d) => {
            if d.len() == 1 {
                if let Some(n) = d.get(XML_UID_KEY).and_then(|x| x.as_unsigned_integer()) {
                    return plist::Value::Uid(plist::Uid::new(n));
                }
            }
            plist::Value::Dictionary(d.into_iter().map(|(k, v)| (k, uids_from_xml(v))).collect())
        }
        plist::Value::Array(a) => plist::Value::Array(a.into_iter().map(uids_from_xml).collect()),
        other => other,
    }
}

pub fn parse_keyed_archive(b: &[u8]) -> Result<Archive, String> {
    let v = uids_from_xml(plist::Value::from_reader(std::io::Cursor::new(b)).map_err(|e| format!("keyed archive: {e}"))?);
    let d = v.as_dictionary().ok_or("keyed archive is not a dictionary")?;
    if d.get("$archiver").and_then(|a| a.as_string()) != Some("NSKeyedArchiver") {
        return Err("not an NSKeyedArchiver archive".into());
    }
    let objects = d.get("$objects").and_then(|o| o.as_array()).ok_or("keyed archive without $objects")?;
    let class_names = |idx: usize| -> Vec<String> {
        objects
            .get(idx)
            .and_then(|c| c.as_dictionary())
            .map(|c| {
                let mut v: Vec<String> = c
                    .get("$classes")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|s| s.as_string().map(str::to_string)).collect())
                    .unwrap_or_default();
                if v.is_empty() {
                    if let Some(n) = c.get("$classname").and_then(|x| x.as_string()) {
                        v.push(n.to_string());
                    }
                }
                v
            })
            .unwrap_or_default()
    };
    let mut entries = Vec::with_capacity(objects.len() + 1);
    for o in objects {
        let e = match o {
            plist::Value::String(s) if s == "$null" => Entry { classes: vec![], values: vec![], prim: Some(Val::Nil) },
            plist::Value::Dictionary(dict) => match dict.get("$class") {
                Some(plist::Value::Uid(u)) => Entry {
                    classes: class_names(u.get() as usize),
                    values: dict.iter().filter(|(k, _)| k.as_str() != "$class").map(|(k, v)| (k.clone(), conv(v))).collect(),
                    prim: None,
                },
                _ => Entry { classes: vec![], values: vec![], prim: Some(Val::Nil) },
            },
            other => Entry { classes: vec![], values: vec![], prim: Some(conv(other)) },
        };
        entries.push(e);
    }
    let top = d.get("$top").and_then(|t| t.as_dictionary()).ok_or("keyed archive without $top")?;
    let root = entries.len();
    entries.push(Entry { classes: vec![], values: top.iter().map(|(k, v)| (k.clone(), conv(v))).collect(), prim: None });
    Ok(Archive { nib: false, entries, root })
}

pub fn parse_archive(b: &[u8]) -> Result<Archive, String> {
    if b.starts_with(b"NIBArchive") {
        parse_nib_archive(b)
    } else {
        parse_keyed_archive(b)
    }
}

pub fn new_coder(m: &mut Machine, class: &str, archive: Archive, owner: Id, externals: Vec<(String, Id)>) -> Id {
    let n = archive.entries.len();
    let root = archive.root;
    let cls = objc::class_named(m, class);
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(
        o,
        CoderData { archive, decoded: vec![None; n], stack: vec![root], owner, externals, extra: Vec::new(), buffers: Vec::new(), delegate: NIL, generic: Default::default(), secure: false, strings: None, failure: NIL, top_level: 0 },
    );
    o
}

fn data(m: &mut Machine, c: Id) -> &mut CoderData {
    if m.objc.host::<CoderData>(c).is_none() {
        m.crash(&format!("NSCoder method on an object that is not a keyed decoder ({c:#x})"));
    }
    m.objc.host_mut::<CoderData>(c).expect("coder")
}

pub fn is_nib(m: &mut Machine, c: Id) -> bool {
    data(m, c).archive.nib
}

pub fn owner(m: &mut Machine, c: Id) -> Id {
    data(m, c).owner
}

pub fn external(m: &mut Machine, c: Id, name: &str) -> Option<Id> {
    data(m, c).externals.iter().find(|(k, _)| k == name).map(|x| x.1)
}

pub fn value(m: &mut Machine, c: Id, key: &str) -> Option<Val> {
    let d = data(m, c);
    let idx = *d.stack.last()?;
    d.archive.entries.get(idx)?.values.iter().find(|(k, _)| k == key).map(|x| x.1.clone())
}

pub fn current_index(m: &mut Machine, c: Id) -> Option<usize> {
    data(m, c).stack.last().copied()
}

pub fn root_index(m: &mut Machine, c: Id) -> Option<usize> {
    let d = data(m, c);
    let top = d.archive.entries.get(d.archive.root)?;
    match top.values.iter().find(|(k, _)| k == "root").map(|x| &x.1) {
        Some(Val::Obj(i)) => Some(*i),
        _ => None,
    }
}

pub type EntryParts = (Vec<String>, Vec<(String, Val)>, Option<Val>);

pub fn entry_at(m: &mut Machine, c: Id, i: usize) -> Option<EntryParts> {
    let e = data(m, c).archive.entries.get(i)?;
    Some((e.classes.clone(), e.values.clone(), e.prim.clone()))
}

pub fn values_named(m: &mut Machine, c: Id, key: &str) -> Vec<Val> {
    let d = data(m, c);
    let Some(idx) = d.stack.last().copied() else {
        return Vec::new();
    };
    d.archive.entries.get(idx).map(|e| e.values.iter().filter(|(k, _)| k == key).map(|x| x.1.clone()).collect()).unwrap_or_default()
}

fn keep(m: &mut Machine, c: Id, o: Id) -> Id {
    if o != NIL {
        data(m, c).extra.push(o);
    }
    o
}

fn prim_object(m: &mut Machine, v: &Val) -> Id {
    match v {
        Val::Str(s) => super::string::new_string(m, s),
        Val::Int(i) => super::number::new_number(m, NumberData::Int(*i)),
        Val::Float(f) => super::number::new_number(m, NumberData::Double(*f)),
        Val::Bool(b) => super::number::new_number(m, NumberData::Bool(*b)),
        Val::Data(d) => super::data::new_data(m, d),
        Val::Array(items) => {
            let objs: Vec<Id> = items.iter().map(|x| prim_object(m, x)).collect();
            let a = super::array::new_array(m, &objs);
            for o in objs {
                objc::release(m, o);
            }
            a
        }
        Val::Nil | Val::Obj(_) => NIL,
    }
}

pub fn set_strings_table(m: &mut Machine, c: Id, bundle: Id, table: &str) {
    data(m, c).strings = Some((bundle, table.to_string()));
}

pub fn replace_current(m: &mut Machine, c: Id, obj: Id) {
    let d = data(m, c);
    if let Some(i) = d.stack.last().copied() {
        d.decoded[i] = Some(obj);
    }
}

pub fn decode_index(m: &mut Machine, c: Id, i: usize) -> Id {
    let (cached, prim, classes) = {
        let d = data(m, c);
        let Some(e) = d.archive.entries.get(i) else {
            m.crash(&format!("archive object reference {i} is out of range"));
        };
        (d.decoded[i], e.prim.clone(), e.classes.clone())
    };
    if let Some(o) = cached {
        return o;
    }
    if let Some(p) = prim {
        let o = prim_object(m, &p);
        data(m, c).decoded[i] = Some(o);
        return o;
    }
    let cls: Option<Class> = classes.iter().find_map(|n| m.fw.foundation.unarchiver_classes.get(n).copied().or_else(|| m.objc.class_named(n)));
    let Some(cls) = cls else {
        m.crash(&format!("archived object of class {} cannot be decoded: the class is not implemented", classes.join(" / ")));
    };
    if data(m, c).secure && !adopts_secure_coding(m, cls) {
        let name = m.objc.class_name(cls).to_string();
        fail_unarchive(m, c, &format!("The data couldn’t be read because it isn’t in the correct format. Class '{name}' does not adopt NSSecureCoding."));
        return NIL;
    }
    let obj = msg(m, cls, "alloc", &[]);
    data(m, c).decoded[i] = Some(obj);
    data(m, c).stack.push(i);
    let mut r = msg(m, obj, "initWithCoder:", &[c]);
    data(m, c).stack.pop();
    if r != NIL && responds_to(m, r, "awakeAfterUsingCoder:") {
        let r2 = msg(m, r, "awakeAfterUsingCoder:", &[c]);
        if r2 != r {
            r = r2;
        }
    }
    data(m, c).decoded[i] = Some(r);
    r
}

pub fn decode_val(m: &mut Machine, c: Id, v: &Val) -> Id {
    match v {
        Val::Obj(i) => decode_index(m, c, *i),
        Val::Nil => NIL,
        other => {
            let o = prim_object(m, other);
            keep(m, c, o)
        }
    }
}

pub fn decode_object(m: &mut Machine, c: Id, key: &str) -> Id {
    if failed(m, c) {
        return NIL;
    }
    match value(m, c, key) {
        Some(v) => decode_val(m, c, &v),
        None => NIL,
    }
}

pub fn decode_string(m: &mut Machine, c: Id, key: &str) -> Option<String> {
    let o = decode_object(m, c, key);
    if o == NIL {
        return None;
    }
    Some(super::string::to_rust(m, o))
}

pub fn decode_int(m: &mut Machine, c: Id, key: &str) -> i64 {
    match value(m, c, key) {
        Some(Val::Int(i)) => i,
        Some(Val::Bool(b)) => b as i64,
        Some(Val::Float(f)) => f as i64,
        _ => 0,
    }
}

pub fn decode_bool(m: &mut Machine, c: Id, key: &str) -> bool {
    decode_int(m, c, key) != 0
}

pub fn decode_f64(m: &mut Machine, c: Id, key: &str) -> f64 {
    match value(m, c, key) {
        Some(Val::Int(i)) => i as f64,
        Some(Val::Bool(b)) => b as i64 as f64,
        Some(Val::Float(f)) => f,
        _ => 0.0,
    }
}

fn numbers(v: &Val) -> Vec<f32> {
    match v {
        Val::Data(b) if b.first() == Some(&6) => b[1..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect(),
        Val::Data(b) if b.first() == Some(&7) => b[1..].as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c) as f32).collect(),
        Val::Str(s) => s
            .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == 'e' || ch == 'E' || ch == '+'))
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<f32>().ok())
            .collect(),
        _ => Vec::new(),
    }
}

pub fn decode_floats(m: &mut Machine, c: Id, key: &str, n: usize) -> Vec<f32> {
    let mut v = match value(m, c, key) {
        Some(Val::Obj(_)) => decode_string(m, c, key).map(|s| numbers(&Val::Str(s))).unwrap_or_default(),
        Some(x) => numbers(&x),
        None => Vec::new(),
    };
    v.resize(n, 0.0);
    v
}

pub fn decode_rect(m: &mut Machine, c: Id, key: &str) -> Rect {
    let v = decode_floats(m, c, key, 4);
    Rect::new(v[0], v[1], v[2], v[3])
}

pub fn decode_point(m: &mut Machine, c: Id, key: &str) -> Point {
    let v = decode_floats(m, c, key, 2);
    Point { x: v[0], y: v[1] }
}

pub fn decode_size(m: &mut Machine, c: Id, key: &str) -> Size {
    let v = decode_floats(m, c, key, 2);
    Size { w: v[0], h: v[1] }
}

pub fn decode_transform(m: &mut Machine, c: Id, key: &str) -> Affine {
    if value(m, c, key).is_none() {
        return Affine::IDENTITY;
    }
    let v = decode_floats(m, c, key, 6);
    Affine { a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5] }
}

pub fn inline_objects(m: &mut Machine, c: Id) -> Vec<Id> {
    let vals = if is_nib(m, c) {
        values_named(m, c, "UINibEncoderEmptyKey")
    } else {
        match value(m, c, "NS.objects") {
            Some(Val::Array(a)) => a,
            _ => Vec::new(),
        }
    };
    vals.iter().map(|v| decode_val(m, c, v)).collect()
}

pub fn inline_pairs(m: &mut Machine, c: Id) -> Vec<(Id, Id)> {
    if is_nib(m, c) {
        let objs = inline_objects(m, c);
        return objs.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect();
    }
    let keys = match value(m, c, "NS.keys") {
        Some(Val::Array(a)) => a,
        _ => Vec::new(),
    };
    let objs = match value(m, c, "NS.objects") {
        Some(Val::Array(a)) => a,
        _ => Vec::new(),
    };
    keys.iter().zip(objs.iter()).map(|(k, v)| (decode_val(m, c, k), decode_val(m, c, v))).collect()
}

fn key_arg(m: &mut Machine, key: Id) -> String {
    super::string::to_rust(m, key)
}

fn decode_object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = decode_object(m, this, &k);
    m.ret_u32(r);
}

pub fn contains_key(m: &mut Machine, c: Id, key: &str) -> bool {
    value(m, c, key).is_some()
}

fn contains_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = value(m, this, &k).is_some();
    m.ret_bool(r);
}

fn decode_bool_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = decode_bool(m, this, &k);
    m.ret_bool(r);
}

fn decode_int_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = decode_int(m, this, &k);
    m.ret_i32(r as i32);
}

fn decode_int64_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = decode_int(m, this, &k);
    m.ret_u64(r as u64);
}

fn decode_float_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = decode_f64(m, this, &k);
    m.ret_f32(r as f32);
}

fn decode_double_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = key_arg(m, key);
    let r = decode_f64(m, this, &k);
    m.ret_f64(r);
}

fn decode_bytes_for_key(m: &mut Machine) {
    let (this, _sel, key, len_out): (Id, Sel, Id, GuestPtr) = m.args();
    let k = key_arg(m, key);
    let bytes = match value(m, this, &k) {
        Some(Val::Data(d)) => Some(d),
        _ => None,
    };
    let r = match bytes {
        Some(b) => {
            let p = m.heap.alloc((b.len() as u32).max(1));
            m.mem_mut().write_bytes(p, &b);
            data(m, this).buffers.push(p);
            if len_out != 0 {
                m.mem_mut().write_u32(len_out, b.len() as u32);
            }
            p
        }
        None => {
            if len_out != 0 {
                m.mem_mut().write_u32(len_out, 0);
            }
            0
        }
    };
    m.ret_u32(r);
}

fn decode_point_for_key(m: &mut Machine) {
    let (dest, (this, _sel, key)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = key_arg(m, key);
    let p = decode_point(m, this, &k);
    m.ret_struct(dest, p);
}

fn decode_size_for_key(m: &mut Machine) {
    let (dest, (this, _sel, key)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = key_arg(m, key);
    let s = decode_size(m, this, &k);
    m.ret_struct(dest, s);
}

fn decode_rect_for_key(m: &mut Machine) {
    let (dest, (this, _sel, key)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = key_arg(m, key);
    let r = decode_rect(m, this, &k);
    m.ret_struct(dest, r);
}

fn decode_transform_for_key(m: &mut Machine) {
    let (dest, (this, _sel, key)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = key_arg(m, key);
    let t = decode_transform(m, this, &k);
    m.ret_words(dest, &[t.a.to_bits(), t.b.to_bits(), t.c.to_bits(), t.d.to_bits(), t.tx.to_bits(), t.ty.to_bits()]);
}

fn decode_edge_insets_for_key(m: &mut Machine) {
    let (dest, (this, _sel, key)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = key_arg(m, key);
    let v = decode_floats(m, this, &k, 4);
    let words: Vec<u32> = v.iter().map(|f| f.to_bits()).collect();
    m.ret_words(dest, &words);
}

fn decode_offset_for_key(m: &mut Machine) {
    let (dest, (this, _sel, key)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = key_arg(m, key);
    let v = decode_floats(m, this, &k, 2);
    let words: Vec<u32> = v.iter().map(|f| f.to_bits()).collect();
    m.ret_words(dest, &words);
}

fn allows_keyed(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn bool_no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn unkeyed(m: &mut Machine) {
    m.crash(&format!("{} on a keyed decoder: unkeyed coding is not available on this coder", m.current_fn_name()));
}

fn next_generic_key(m: &mut Machine, c: Id) -> Option<String> {
    let d = data(m, c);
    if d.archive.nib {
        return None;
    }
    let idx = *d.stack.last()?;
    let n = d.generic.entry(idx).or_insert(0);
    let k = format!("${n}");
    *n += 1;
    Some(k)
}

fn decode_object_unkeyed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(k) = next_generic_key(m, this) else { return unkeyed(m) };
    let r = decode_object(m, this, &k);
    m.ret_u32(r);
}

fn decode_bytes_unkeyed(m: &mut Machine) {
    let (this, _sel, len_out): (Id, Sel, GuestPtr) = m.args();
    let Some(k) = next_generic_key(m, this) else { return unkeyed(m) };
    let bytes = match value(m, this, &k) {
        Some(Val::Data(d)) => d,
        _ => {
            if len_out != 0 {
                m.mem_mut().write_u32(len_out, 0);
            }
            m.ret_u32(0);
            return;
        }
    };
    let p = m.heap.alloc((bytes.len() as u32).max(1));
    m.mem_mut().write_bytes(p, &bytes);
    data(m, this).buffers.push(p);
    if len_out != 0 {
        m.mem_mut().write_u32(len_out, bytes.len() as u32);
    }
    m.ret_u32(p);
}

fn decode_data_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(k) = next_generic_key(m, this) else { return unkeyed(m) };
    let r = decode_object(m, this, &k);
    if r != NIL && !objc::is_kind_of(m, r, "NSData") {
        objc::raise_exception(m, "NSInvalidUnarchiveOperationException", "*** -[NSKeyedUnarchiver decodeDataObject]: value is not a data object");
    }
    m.ret_u32(r);
}

fn decode_value_of_type(m: &mut Machine) {
    let (this, _sel, ty, addr): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let Some(k) = next_generic_key(m, this) else { return unkeyed(m) };
    let t = m.mem().cstr(ty);
    let code = t.trim_start_matches(['r', 'n', 'N', 'o', 'O', 'R', 'V']).as_bytes().first().copied().unwrap_or(0);
    if code == b'@' {
        let o = decode_object(m, this, &k);
        let o = objc::retain(m, o);
        m.mem_mut().write_u32(addr, o);
        return;
    }
    let v = value(m, this, &k);
    let int = match &v {
        Some(Val::Int(i)) => *i,
        Some(Val::Bool(b)) => *b as i64,
        Some(Val::Float(f)) => *f as i64,
        _ => 0,
    };
    let real = match &v {
        Some(Val::Float(f)) => *f,
        Some(Val::Int(i)) => *i as f64,
        _ => 0.0,
    };
    let mem = m.mem_mut();
    match code {
        b'c' | b'C' | b'B' => mem.write_u8(addr, int as u8),
        b's' | b'S' => mem.write_u16(addr, int as u16),
        b'i' | b'l' | b'I' | b'L' => mem.write_u32(addr, int as u32),
        b'q' | b'Q' => mem.write_u64(addr, int as u64),
        b'f' => mem.write_u32(addr, (real as f32).to_bits()),
        b'd' => mem.write_u64(addr, real.to_bits()),
        b'{' => objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSKeyedUnarchiver decodeValueOfObjCType:at:]: this unarchiver cannot decode structs"),
        _ => objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[NSKeyedUnarchiver decodeValueOfObjCType:at:]: unsupported type \"{t}\" for this unarchiver")),
    }
}

fn coder_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_data.remove(&this) {
        if let Ok(cd) = d.take::<CoderData>() {
            let mut objs: Vec<Id> = cd.decoded.iter().flatten().copied().filter(|o| *o != NIL).collect();
            objs.extend(cd.extra.iter().copied());
            for p in &cd.buffers {
                m.heap.free(*p);
            }
            for o in objs {
                objc::release(m, o);
            }
        }
    }
    free_object(m, this);
}

fn read_archive(m: &mut Machine, data_obj: Id) -> Option<Archive> {
    let bytes = super::data::bytes_of(m, data_obj);
    parse_keyed_archive(&bytes).ok()
}

fn unarchive_root(m: &mut Machine, archive: Archive) -> Id {
    let c = new_coder(m, "NSKeyedUnarchiver", archive, NIL, Vec::new());
    let root = decode_object(m, c, "root");
    let root = objc::retain(m, root);
    objc::release(m, c);
    objc::autorelease(m, root)
}

fn unarchive_with_data(m: &mut Machine) {
    let (_cls, _sel, d): (Class, Sel, Id) = m.args();
    let r = match read_archive(m, d) {
        Some(a) => unarchive_root(m, a),
        None => {
            if d != NIL {
                objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSKeyedUnarchiver initForReadingWithData:]: incomprehensible archive");
            }
            NIL
        }
    };
    m.ret_u32(r);
}

fn set_class_for_class_name(m: &mut Machine) {
    let (_cls, _sel, class, name): (Class, Sel, Class, Id) = m.args();
    let n = super::string::to_rust(m, name);
    if class == NIL {
        m.fw.foundation.unarchiver_classes.remove(&n);
    } else {
        m.fw.foundation.unarchiver_classes.insert(n, class);
    }
}

fn class_for_class_name(m: &mut Machine) {
    let (_cls, _sel, name): (Class, Sel, Id) = m.args();
    let n = super::string::to_rust(m, name);
    let r = m.fw.foundation.unarchiver_classes.get(&n).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn unarchive_with_file(m: &mut Machine) {
    let (_cls, _sel, path): (Class, Sel, Id) = m.args();
    let p = super::string::to_rust(m, path);
    let bytes = m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok());
    let r = match bytes.and_then(|b| parse_keyed_archive(&b).ok()) {
        Some(a) => unarchive_root(m, a),
        None => NIL,
    };
    m.ret_u32(r);
}

fn init_for_reading(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    match read_archive(m, d) {
        Some(archive) => {
            let n = archive.entries.len();
            let root = archive.root;
            m.objc.set_host(
                this,
                CoderData { archive, decoded: vec![None; n], stack: vec![root], owner: NIL, externals: Vec::new(), extra: Vec::new(), buffers: Vec::new(), delegate: NIL, generic: Default::default(), secure: false, strings: None, failure: NIL, top_level: 0 },
            );
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSKeyedUnarchiver initForReadingWithData:]: incomprehensible archive");
        }
    }
}

fn finish_decoding(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn replace_object(m: &mut Machine, this: Id, o: Id) -> Id {
    free_object(m, this);
    o
}

pub fn string_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let s = match value(m, c, "NS.bytes").or_else(|| value(m, c, "NS.string")) {
        Some(Val::Data(b)) => String::from_utf8_lossy(&b).into_owned(),
        Some(Val::Str(s)) => s,
        _ => String::new(),
    };
    m.objc.set_host(this, super::string::StringData { s, cstr: None });
    m.ret_u32(this);
}

pub fn localizable_string_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let own = match value(m, c, "NS.bytes").or_else(|| value(m, c, "NS.string")) {
        Some(Val::Data(b)) => Some(String::from_utf8_lossy(&b).into_owned()),
        Some(Val::Str(s)) => Some(s),
        _ => None,
    };
    let dev = decode_string(m, c, "NSDev").or(own).unwrap_or_default();
    let key = decode_object(m, c, "NSKey");
    let table = data(m, c).strings.clone();
    let s = match table {
        Some((bundle, table)) if key != NIL && bundle != NIL => {
            let value = super::string::new_autoreleased(m, &dev);
            let table = super::string::new_autoreleased(m, &table);
            let r = msg(m, bundle, "localizedStringForKey:value:table:", &[key, value, table]);
            if r == NIL { dev } else { super::string::to_rust(m, r) }
        }
        _ => dev,
    };
    m.objc.set_host(this, super::string::StringData { s, cstr: None });
    m.ret_u32(this);
}

pub fn array_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let items = inline_objects(m, c);
    let cls = isa(m, this);
    let o = super::array::new_array_of_class(m, cls, &items);
    let r = replace_object(m, this, o);
    m.ret_u32(r);
}

pub fn dictionary_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let pairs = inline_pairs(m, c);
    let cls = isa(m, this);
    let o = super::dictionary::new_dict_of_class(m, cls, &pairs);
    let r = replace_object(m, this, o);
    m.ret_u32(r);
}

pub fn set_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let items = inline_objects(m, c);
    let cls = isa(m, this);
    let o = super::set::new_set_of_class(m, cls, &items);
    let r = replace_object(m, this, o);
    m.ret_u32(r);
}

pub fn number_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let n = if let Some(v) = value(m, c, "NS.dblval").or_else(|| value(m, c, "NS.floatval")) {
        match v {
            Val::Float(f) => NumberData::Double(f),
            Val::Int(i) => NumberData::Double(i as f64),
            _ => NumberData::Double(0.0),
        }
    } else if let Some(v) = value(m, c, "NS.boolval") {
        NumberData::Bool(matches!(v, Val::Bool(true)) || matches!(v, Val::Int(i) if i != 0))
    } else {
        NumberData::Int(decode_int(m, c, "NS.intval"))
    };
    m.objc.set_host(this, n);
    m.ret_u32(this);
}

pub fn data_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let bytes = match value(m, c, "NS.bytes").or_else(|| value(m, c, "NS.data")) {
        Some(Val::Data(b)) => b,
        _ => Vec::new(),
    };
    let cls = isa(m, this);
    let o = super::data::new_data_of_class(m, cls, &bytes);
    let r = replace_object(m, this, o);
    m.ret_u32(r);
}

pub fn date_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let t = decode_f64(m, c, "NS.time");
    m.objc.set_host(this, super::date::DateData(t));
    m.ret_u32(this);
}

const CODER_METHODS: &[(&str, crate::HostFn)] = &[
    ("decodeObjectForKey:", decode_object_for_key),
    ("containsValueForKey:", contains_value_for_key),
    ("decodeBoolForKey:", decode_bool_for_key),
    ("decodeIntForKey:", decode_int_for_key),
    ("decodeIntegerForKey:", decode_int_for_key),
    ("decodeInt32ForKey:", decode_int_for_key),
    ("decodeInt64ForKey:", decode_int64_for_key),
    ("decodeFloatForKey:", decode_float_for_key),
    ("decodeDoubleForKey:", decode_double_for_key),
    ("decodeBytesForKey:returnedLength:", decode_bytes_for_key),
    ("decodeCGPointForKey:", decode_point_for_key),
    ("decodeCGSizeForKey:", decode_size_for_key),
    ("decodeCGRectForKey:", decode_rect_for_key),
    ("decodeCGAffineTransformForKey:", decode_transform_for_key),
    ("decodeUIEdgeInsetsForKey:", decode_edge_insets_for_key),
    ("decodeUIOffsetForKey:", decode_offset_for_key),
    ("allowsKeyedCoding", allows_keyed),
    ("requiresSecureCoding", bool_no),
    ("decodeObject", decode_object_unkeyed),
    ("decodeDataObject", decode_data_object),
    ("decodeBytesWithReturnedLength:", decode_bytes_unkeyed),
    ("decodeValueOfObjCType:at:", decode_value_of_type),
    ("dealloc", coder_dealloc),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSCoder",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: CODER_METHODS,
    },
    ClassTemplate {
        name: "NSKeyedUnarchiver",
        superclass: Some("NSCoder"),
        class_methods: &[("unarchiveObjectWithData:", unarchive_with_data), ("unarchiveObjectWithFile:", unarchive_with_file), ("setClass:forClassName:", set_class_for_class_name), ("classForClassName:", class_for_class_name)],
        instance_methods: &[
            ("initForReadingWithData:", init_for_reading),
            ("requiresSecureCoding", fn_requires_secure),
            ("setRequiresSecureCoding:", fn_set_requires_secure),
            ("finishDecoding", finish_decoding),
            ("setDelegate:", set_delegate),
            ("delegate", delegate),
        ],
    },
    ClassTemplate {
        name: "UINibDecoder",
        superclass: Some("NSCoder"),
        class_methods: &[],
        instance_methods: &[],
    },
];

fn checked_object(m: &mut Machine, this: Id, key: Id, allowed: Option<Vec<Class>>) -> Id {
    let r = msg(m, this, "decodeObjectForKey:", &[key]);
    let Some(allowed) = allowed else { return r };
    let secure = m.objc.host::<CoderData>(this).is_some_and(|d| d.secure);
    if secure && r != NIL && !allowed.iter().any(|c| msg(m, r, "isKindOfClass:", &[*c]) & 0xff != 0) {
        let k = if key == NIL { String::new() } else { super::string::to_rust(m, key) };
        let got = m.objc.class_name(isa(m, r)).to_string();
        let names: Vec<String> = allowed.iter().map(|c| m.objc.class_name(*c).to_string()).collect();
        fail_unarchive(m, this, &format!("value for key '{k}' was of unexpected class '{got}'. Allowed classes are '{{({})}}'.", names.join(", ")));
        return NIL;
    }
    r
}

fn class_list(m: &mut Machine, set: Id) -> Vec<Class> {
    if set == NIL { Vec::new() } else { super::set::items_of(m, set) }
}

fn decode_object_of_class(m: &mut Machine) {
    let (this, _sel, cls, key): (Id, Sel, Class, Id) = m.args();
    let allowed = if cls == NIL { Vec::new() } else { vec![cls] };
    let r = checked_object(m, this, key, Some(allowed));
    m.ret_u32(r);
}

fn decode_object_of_classes(m: &mut Machine) {
    let (this, _sel, set, key): (Id, Sel, Id, Id) = m.args();
    let allowed = class_list(m, set);
    let r = checked_object(m, this, key, Some(allowed));
    m.ret_u32(r);
}

fn top_level_object(m: &mut Machine, this: Id, key: Id, allowed: Option<Vec<Class>>, err: GuestPtr) -> Id {
    data(m, this).top_level += 1;
    let r = checked_object(m, this, key, allowed);
    data(m, this).top_level -= 1;
    let failure = data(m, this).failure;
    if failure == NIL {
        return r;
    }
    if err != 0 {
        m.mem_mut().write_u32(err, failure);
    }
    NIL
}

fn decode_top_level(m: &mut Machine) {
    let (this, _sel, err): (Id, Sel, GuestPtr) = m.args();
    let key = super::string::get_or_constant(m, "root");
    let r = top_level_object(m, this, key, None, err);
    m.ret_u32(r);
}

fn decode_top_level_for_key(m: &mut Machine) {
    let (this, _sel, key, err): (Id, Sel, Id, GuestPtr) = m.args();
    let r = top_level_object(m, this, key, None, err);
    m.ret_u32(r);
}

fn decode_top_level_of_class(m: &mut Machine) {
    let (this, _sel, cls, key, err): (Id, Sel, Class, Id, GuestPtr) = m.args();
    let allowed = if cls == NIL { Vec::new() } else { vec![cls] };
    let r = top_level_object(m, this, key, Some(allowed), err);
    m.ret_u32(r);
}

fn decode_top_level_of_classes(m: &mut Machine) {
    let (this, _sel, set, key, err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let allowed = class_list(m, set);
    let r = top_level_object(m, this, key, Some(allowed), err);
    m.ret_u32(r);
}

fn coder_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<CoderData>(this).map(|d| d.failure).unwrap_or(NIL);
    m.ret_u32(r);
}

fn unarchive_top_level_with_data(m: &mut Machine) {
    let (_cls, _sel, d, err): (Class, Sel, Id, GuestPtr) = m.args();
    let Some(archive) = read_archive(m, d) else {
        super::util::set_error(m, err, CODER_READ_CORRUPT, CORRUPT_DESCRIPTION);
        m.ret_u32(NIL);
        return;
    };
    let c = new_coder(m, "NSKeyedUnarchiver", archive, NIL, Vec::new());
    let key = super::string::get_or_constant(m, "root");
    let r = top_level_object(m, c, key, None, err);
    let r = objc::retain(m, r);
    if r == NIL && err != 0 {
        let e = m.mem().read_u32(err);
        let e = objc::retain(m, e);
        objc::autorelease(m, e);
    }
    objc::release(m, c);
    let r = objc::autorelease(m, r);
    m.ret_u32(r);
}

fn awake_after_using_coder(m: &mut Machine) {
    let (this, _sel, _coder): (Id, Sel, Id) = m.args();
    m.ret_u32(this);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSCoder",
        class_methods: &[],
        instance_methods: &[
            ("decodeObjectOfClass:forKey:", decode_object_of_class),
            ("decodeObjectOfClasses:forKey:", decode_object_of_classes),
            ("decodeTopLevelObjectAndReturnError:", decode_top_level),
            ("decodeTopLevelObjectForKey:error:", decode_top_level_for_key),
            ("decodeTopLevelObjectOfClass:forKey:error:", decode_top_level_of_class),
            ("decodeTopLevelObjectOfClasses:forKey:error:", decode_top_level_of_classes),
            ("error", coder_error),
        ],
    },
    CategoryTemplate { class: "NSKeyedUnarchiver", class_methods: &[("unarchiveTopLevelObjectWithData:error:", unarchive_top_level_with_data)], instance_methods: &[] },
    CategoryTemplate { class: "NSObject", class_methods: &[], instance_methods: &[("awakeAfterUsingCoder:", awake_after_using_coder)] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn string_entry(s: &str) -> Entry {
        Entry { classes: vec!["NSString".into()], values: vec![("NS.bytes".into(), Val::Data(s.as_bytes().to_vec()))], prim: None }
    }

    fn localizable(own: &str, key: usize, dev: usize) -> Entry {
        let values = vec![("NS.bytes".into(), Val::Data(own.as_bytes().to_vec())), ("NSKey".into(), Val::Obj(key)), ("NSDev".into(), Val::Obj(dev))];
        Entry { classes: vec!["NSLocalizableString".into(), "NSString".into()], values, prim: None }
    }

    #[test]
    fn localizable_strings_come_from_the_nib_strings_table() {
        let mut b = Bench::new();
        let lproj = b.m.bundle.root.join("en.lproj");
        std::fs::create_dir_all(&lproj).unwrap();
        std::fs::write(lproj.join("Main.strings"), "\"abc-12-xyz.text\" = \"Play\";\n").unwrap();
        let entries = vec![localizable("Start", 1, 2), string_entry("abc-12-xyz.text"), string_entry("Start"), localizable("Quit", 4, 5), string_entry("def-34-uvw.text"), string_entry("Quit")];
        let archive = Archive { nib: true, entries, root: 0 };
        let c = new_coder(&mut b.m, "UINibDecoder", archive, NIL, Vec::new());
        let plain = decode_index(&mut b.m, c, 3);
        assert_eq!(b.string_of(plain).as_deref(), Some("Quit"));
        let bundle = b.class_msg("NSBundle", "mainBundle", &[]);
        set_strings_table(&mut b.m, c, bundle, "Main");
        let localized = decode_index(&mut b.m, c, 0);
        assert!(objc::is_kind_of(&b.m, localized, "NSString"));
        assert_eq!(b.string_of(localized).as_deref(), Some("Play"));
    }

    #[test]
    fn top_level_decoding_reports_failures_as_errors() {
        let mut b = Bench::new();
        let items: Vec<Id> = ["a", "b"].iter().map(|s| b.string(s)).collect();
        let arr = crate::foundation::array::new_array_autoreleased(&mut b.m, &items);
        let data = b.class_msg("NSKeyedArchiver", "archivedDataWithRootObject:", &[arr]);
        let err = b.alloc(4);
        b.write(err, &[0; 4]);
        let r = b.class_msg("NSKeyedUnarchiver", "unarchiveTopLevelObjectWithData:error:", &[data, err]);
        assert_eq!(crate::foundation::array::items_of(&mut b.m, r).len(), 2);
        assert_eq!(b.read_u32(err), 0);
        let junk = b.data(b"not an archive");
        let r = b.class_msg("NSKeyedUnarchiver", "unarchiveTopLevelObjectWithData:error:", &[junk, err]);
        assert_eq!(r, NIL);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]), 4864);
        let u = b.class_msg("NSKeyedUnarchiver", "alloc", &[]);
        let u = b.msg(u, "initForReadingWithData:", &[data]);
        b.msg(u, "setRequiresSecureCoding:", &[1]);
        let dict_class = objc::class_named(&b.m, "NSDictionary");
        let root = b.string("root");
        b.write(err, &[0; 4]);
        let r = b.msg(u, "decodeTopLevelObjectOfClass:forKey:error:", &[dict_class, root, err]);
        assert_eq!(r, NIL);
        let e = b.read_u32(err);
        assert_ne!(e, NIL);
        assert_eq!(b.msg(u, "error", &[]), e);
        assert_eq!(b.msg(u, "decodeObjectForKey:", &[root]), NIL);
        let u2 = b.class_msg("NSKeyedUnarchiver", "alloc", &[]);
        let u2 = b.msg(u2, "initForReadingWithData:", &[data]);
        let r = b.msg(u2, "decodeTopLevelObjectAndReturnError:", &[err]);
        assert_eq!(crate::foundation::array::items_of(&mut b.m, r).len(), 2);
        assert_eq!(b.msg(u2, "error", &[]), NIL);
    }
}

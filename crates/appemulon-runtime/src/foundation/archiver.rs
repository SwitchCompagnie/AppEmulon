use super::number::NumberData;
use super::string::to_rust;
use crate::objc::{self, alloc_object, free_object, isa, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use plist::{Dictionary, Uid, Value};
use std::collections::HashMap;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ArchiverData {
    #[serde(with = "crate::savestate::plist_values")]
    objects: Vec<Value>,
    ids: HashMap<Id, usize>,
    classes: HashMap<String, usize>,
    #[serde(with = "crate::savestate::plist_dicts")]
    stack: Vec<Dictionary>,
    output: Id,
    xml: bool,
    finished: bool,
    #[serde(default)]
    secure: bool,
}

fn new_state(output: Id) -> ArchiverData {
    ArchiverData {
        objects: vec![Value::String("$null".into())],
        ids: HashMap::new(),
        classes: HashMap::new(),
        stack: vec![Dictionary::new()],
        output,
        xml: false,
        finished: false,
        secure: false,
    }
}

fn requires_secure(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).secure;
    m.ret_bool(r);
}

fn set_requires_secure(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).secure = v & 0xff != 0;
}

fn encode_edge_insets(m: &mut Machine) {
    let (this, _sel, top, left, bottom, right, key): (Id, Sel, f32, f32, f32, f32, Id) = m.args();
    put(m, this, key, Value::String(geometry(&[top, left, bottom, right])));
}

fn data(m: &mut Machine, this: Id) -> &mut ArchiverData {
    if m.objc.host::<ArchiverData>(this).is_none() {
        m.crash("NSKeyedArchiver method on an archiver that was not initialised for writing");
    }
    m.objc.host_mut::<ArchiverData>(this).expect("archiver")
}

fn class_uid(m: &mut Machine, this: Id, obj: Id, name_override: Option<&str>) -> Uid {
    let mut names = Vec::new();
    match name_override {
        Some(n) => {
            names.push(n.to_string());
            names.push("NSObject".into());
        }
        None => {
            let c0 = isa(m, obj);
            let mut c = super::kvo::visible_class(m, c0);
            while c != 0 {
                names.push(m.objc.class_name(c).to_string());
                c = m.objc.superclass_of(c);
            }
        }
    }
    let key = names[0].clone();
    if let Some(i) = data(m, this).classes.get(&key) {
        return Uid::new(*i as u64);
    }
    let mut d = Dictionary::new();
    d.insert("$classname".into(), Value::String(key.clone()));
    d.insert("$classes".into(), Value::Array(names.into_iter().map(Value::String).collect()));
    let a = data(m, this);
    let idx = a.objects.len();
    a.objects.push(Value::Dictionary(d));
    a.classes.insert(key, idx);
    Uid::new(idx as u64)
}

fn public_class_name(m: &mut Machine, obj: Id, mutable: &str, immutable: &str) -> String {
    let n = m.objc.class_name(isa(m, obj)).to_string();
    if n.contains("Mutable") || objc::is_kind_of(m, obj, mutable) {
        mutable.to_string()
    } else {
        immutable.to_string()
    }
}

fn instance(m: &mut Machine, this: Id, obj: Id, class: Option<&str>, fields: Vec<(String, Value)>) -> Uid {
    let uid = class_uid(m, this, obj, class);
    let mut d = Dictionary::new();
    d.insert("$class".into(), Value::Uid(uid));
    for (k, v) in fields {
        d.insert(k, v);
    }
    let a = data(m, this);
    let idx = a.objects.len();
    a.objects.push(Value::Dictionary(d));
    a.ids.insert(obj, idx);
    Uid::new(idx as u64)
}

fn reserve(m: &mut Machine, this: Id, obj: Id) -> usize {
    let a = data(m, this);
    let idx = a.objects.len();
    a.objects.push(Value::String("$null".into()));
    a.ids.insert(obj, idx);
    idx
}

pub fn encode(m: &mut Machine, this: Id, obj: Id) -> Uid {
    if obj == NIL {
        return Uid::new(0);
    }
    if let Some(i) = data(m, this).ids.get(&obj) {
        return Uid::new(*i as u64);
    }
    if objc::is_kind_of(m, obj, "NSString") {
        let s = to_rust(m, obj);
        if objc::is_kind_of(m, obj, "NSMutableString") {
            return instance(m, this, obj, Some("NSMutableString"), vec![("NS.string".into(), Value::String(s))]);
        }
        let a = data(m, this);
        let idx = a.objects.len();
        a.objects.push(Value::String(s));
        a.ids.insert(obj, idx);
        return Uid::new(idx as u64);
    }
    if objc::is_kind_of(m, obj, "NSNumber") {
        let v = match super::number::number_of(m, obj) {
            Some(NumberData::Bool(b)) => Value::Boolean(b),
            Some(NumberData::Int(i)) => Value::Integer(i.into()),
            Some(NumberData::UInt(u)) => Value::Integer(u.into()),
            Some(NumberData::Float(f)) => Value::Real(f as f64),
            Some(NumberData::Double(d)) => Value::Real(d),
            None => Value::Integer(0.into()),
        };
        let a = data(m, this);
        let idx = a.objects.len();
        a.objects.push(v);
        a.ids.insert(obj, idx);
        return Uid::new(idx as u64);
    }
    if objc::is_kind_of(m, obj, "NSData") {
        let bytes = super::data::bytes_of(m, obj);
        if objc::is_kind_of(m, obj, "NSMutableData") {
            return instance(m, this, obj, Some("NSMutableData"), vec![("NS.data".into(), Value::Data(bytes))]);
        }
        let a = data(m, this);
        let idx = a.objects.len();
        a.objects.push(Value::Data(bytes));
        a.ids.insert(obj, idx);
        return Uid::new(idx as u64);
    }
    if objc::is_kind_of(m, obj, "NSNull") {
        return instance(m, this, obj, Some("NSNull"), Vec::new());
    }
    if objc::is_kind_of(m, obj, "NSDate") {
        let t = super::date::interval_of(m, obj);
        return instance(m, this, obj, Some("NSDate"), vec![("NS.time".into(), Value::Real(t))]);
    }
    if objc::is_kind_of(m, obj, "NSArray") || objc::is_kind_of(m, obj, "NSSet") {
        let is_set = objc::is_kind_of(m, obj, "NSSet");
        let name = if is_set { public_class_name(m, obj, "NSMutableSet", "NSSet") } else { public_class_name(m, obj, "NSMutableArray", "NSArray") };
        let idx = reserve(m, this, obj);
        let items = if is_set { super::set::items_of(m, obj) } else { super::array::items_of(m, obj) };
        let uids: Vec<Value> = items.iter().map(|o| Value::Uid(encode(m, this, *o))).collect();
        let cls = class_uid(m, this, obj, Some(&name));
        let mut d = Dictionary::new();
        d.insert("$class".into(), Value::Uid(cls));
        d.insert("NS.objects".into(), Value::Array(uids));
        data(m, this).objects[idx] = Value::Dictionary(d);
        return Uid::new(idx as u64);
    }
    if objc::is_kind_of(m, obj, "NSDictionary") {
        let name = public_class_name(m, obj, "NSMutableDictionary", "NSDictionary");
        let idx = reserve(m, this, obj);
        let pairs = super::dictionary::entries(m, obj);
        let mut keys = Vec::new();
        let mut vals = Vec::new();
        for (k, v) in pairs {
            keys.push(Value::Uid(encode(m, this, k)));
            vals.push(Value::Uid(encode(m, this, v)));
        }
        let cls = class_uid(m, this, obj, Some(&name));
        let mut d = Dictionary::new();
        d.insert("$class".into(), Value::Uid(cls));
        d.insert("NS.keys".into(), Value::Array(keys));
        d.insert("NS.objects".into(), Value::Array(vals));
        data(m, this).objects[idx] = Value::Dictionary(d);
        return Uid::new(idx as u64);
    }
    if !objc::responds_to(m, obj, "encodeWithCoder:") {
        let n = m.objc.class_name(isa(m, obj)).to_string();
        let reason = format!("-[{n} encodeWithCoder:]: unrecognized selector sent to instance {obj:#x}");
        objc::raise_exception(m, "NSInvalidArgumentException", &reason);
    }
    let substitute = if objc::responds_to(m, obj, "replacementObjectForKeyedArchiver:") { msg(m, obj, "replacementObjectForKeyedArchiver:", &[this]) } else { obj };
    let obj2 = if substitute == NIL { obj } else { substitute };
    if data(m, this).secure {
        let cls = isa(m, obj2);
        if !super::coder::adopts_secure_coding(m, cls) {
            let n = m.objc.class_name(cls).to_string();
            objc::raise_exception(m, "NSInvalidArgumentException", &format!("Class '{n}' does not adopt NSSecureCoding, which is required when encoding with requiresSecureCoding set."));
        }
    }
    let idx = reserve(m, this, obj);
    if obj2 != obj {
        data(m, this).ids.insert(obj2, idx);
    }
    data(m, this).stack.push(Dictionary::new());
    msg(m, obj2, "encodeWithCoder:", &[this]);
    let mut d = data(m, this).stack.pop().unwrap_or_default();
    let cls_name = if objc::responds_to(m, obj2, "classForKeyedArchiver") {
        let c = msg(m, obj2, "classForKeyedArchiver", &[]);
        if c == NIL { None } else { Some(m.objc.class_name(c).to_string()) }
    } else {
        None
    };
    let cls = match cls_name {
        Some(n) => {
            let real_cls = isa(m, obj2);
            let real_cls = super::kvo::visible_class(m, real_cls);
            let real = m.objc.class_name(real_cls).to_string();
            if n == real { class_uid(m, this, obj2, None) } else { class_uid(m, this, obj2, Some(&n)) }
        }
        None => class_uid(m, this, obj2, None),
    };
    d.insert("$class".into(), Value::Uid(cls));
    data(m, this).objects[idx] = Value::Dictionary(d);
    Uid::new(idx as u64)
}

fn put(m: &mut Machine, this: Id, key: Id, v: Value) {
    let k = to_rust(m, key);
    if let Some(top) = data(m, this).stack.last_mut() {
        top.insert(k, v);
    }
}

fn finish(m: &mut Machine, this: Id) -> Vec<u8> {
    let a = data(m, this);
    a.finished = true;
    let top = a.stack.first().cloned().unwrap_or_default();
    let mut root = Dictionary::new();
    root.insert("$version".into(), Value::Integer(100000.into()));
    root.insert("$archiver".into(), Value::String("NSKeyedArchiver".into()));
    root.insert("$top".into(), Value::Dictionary(top));
    root.insert("$objects".into(), Value::Array(a.objects.clone()));
    let xml = a.xml;
    let mut out = Vec::new();
    let v = Value::Dictionary(root);
    let r = if xml { super::coder::uids_as_xml(v).to_writer_xml(&mut out) } else { v.to_writer_binary(&mut out) };
    if let Err(e) = r {
        m.crash(&format!("NSKeyedArchiver: cannot serialise archive: {e}"));
    }
    out
}

pub fn archive_root(m: &mut Machine, root: Id) -> Vec<u8> {
    let cls = objc::class_named(m, "NSKeyedArchiver");
    let a = alloc_object(m, cls);
    m.objc.set_host(a, new_state(NIL));
    let uid = encode(m, a, root);
    if let Some(top) = data(m, a).stack.last_mut() {
        top.insert("root".into(), Value::Uid(uid));
    }
    let bytes = finish(m, a);
    free_object(m, a);
    bytes
}

fn archived_data(m: &mut Machine) {
    let (_cls, _sel, root): (Class, Sel, Id) = m.args();
    let bytes = archive_root(m, root);
    let r = super::data::new_data_autoreleased(m, &bytes);
    m.ret_u32(r);
}

fn archive_to_file(m: &mut Machine) {
    let (_cls, _sel, root, path): (Class, Sel, Id, Id) = m.args();
    let bytes = archive_root(m, root);
    let p = to_rust(m, path);
    let ok = match m.fs.resolve(&p) {
        Some(h) => std::fs::write(&h.host, &bytes).is_ok(),
        None => false,
    };
    m.ret_bool(ok);
}

fn init_for_writing(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let d = objc::retain(m, d);
    m.objc.set_host(this, new_state(d));
    m.ret_u32(this);
}

fn set_output_format(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, u32) = m.args();
    data(m, this).xml = f == 100;
}

fn output_format(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = if data(m, this).xml { 100 } else { 200 };
    m.ret_u32(r);
}

fn finish_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if data(m, this).finished {
        return;
    }
    let bytes = finish(m, this);
    let out = data(m, this).output;
    if out != NIL {
        let p = m.heap.alloc((bytes.len() as u32).max(1));
        m.mem_mut().write_bytes(p, &bytes);
        msg(m, out, "appendBytes:length:", &[p, bytes.len() as u32]);
        m.heap.free(p);
    }
}

fn encode_object(m: &mut Machine) {
    let (this, _sel, obj, key): (Id, Sel, Id, Id) = m.args();
    let uid = encode(m, this, obj);
    put(m, this, key, Value::Uid(uid));
}

fn generic_key(m: &mut Machine, this: Id) -> String {
    let n = data(m, this).stack.last().map(|d| d.keys().filter(|k| k.starts_with('$')).count()).unwrap_or(0);
    format!("${n}")
}

fn put_generic(m: &mut Machine, this: Id, v: Value) {
    let k = generic_key(m, this);
    if let Some(top) = data(m, this).stack.last_mut() {
        top.insert(k, v);
    }
}

fn encode_object_unkeyed(m: &mut Machine) {
    let (this, _sel, obj): (Id, Sel, Id) = m.args();
    let uid = encode(m, this, obj);
    put_generic(m, this, Value::Uid(uid));
}

fn encode_value_of_type(m: &mut Machine) {
    let (this, _sel, ty, addr): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr(ty);
    let mem = m.mem();
    let v = match t.trim_start_matches(['r', 'n', 'N', 'o', 'O', 'R', 'V']).as_bytes().first().copied().unwrap_or(0) {
        b'@' => {
            let obj = mem.read_u32(addr);
            let uid = encode(m, this, obj);
            Value::Uid(uid)
        }
        b'c' => Value::Integer((mem.read_u8(addr) as i8 as i64).into()),
        b'C' => Value::Integer((mem.read_u8(addr) as i64).into()),
        b's' => Value::Integer((mem.read_u16(addr) as i16 as i64).into()),
        b'S' => Value::Integer((mem.read_u16(addr) as i64).into()),
        b'i' | b'l' => Value::Integer((mem.read_i32(addr) as i64).into()),
        b'I' | b'L' => Value::Integer((mem.read_u32(addr) as i64).into()),
        b'q' => Value::Integer((mem.read_u64(addr) as i64).into()),
        b'Q' => Value::Integer(mem.read_u64(addr).into()),
        b'f' => Value::Real(f32::from_bits(mem.read_u32(addr)) as f64),
        b'd' => Value::Real(f64::from_bits(mem.read_u64(addr))),
        b'B' => Value::Boolean(mem.read_u8(addr) != 0),
        b'{' => objc::raise_exception(m, "NSInvalidArgumentException", "*** -[NSKeyedArchiver encodeValueOfObjCType:at:]: this archiver cannot encode structs"),
        _ => objc::raise_exception(m, "NSInvalidArgumentException", &format!("*** -[NSKeyedArchiver encodeValueOfObjCType:at:]: unsupported type \"{t}\" for this archiver")),
    };
    put_generic(m, this, v);
}

fn encode_bytes_unkeyed(m: &mut Machine) {
    let (this, _sel, p, len): (Id, Sel, GuestPtr, u32) = m.args();
    let bytes = if p == 0 { Vec::new() } else { m.mem().bytes(p, len).to_vec() };
    put_generic(m, this, Value::Data(bytes));
}

fn encode_data_object(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let uid = encode(m, this, d);
    put_generic(m, this, Value::Uid(uid));
}

fn encode_conditional(m: &mut Machine) {
    let (this, _sel, obj, key): (Id, Sel, Id, Id) = m.args();
    let known = data(m, this).ids.get(&obj).copied();
    let v = match known {
        Some(i) => Uid::new(i as u64),
        None => Uid::new(0),
    };
    put(m, this, key, Value::Uid(v));
}

fn encode_bool(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, bool, Id) = m.args();
    put(m, this, key, Value::Boolean(v));
}

fn encode_int(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, i32, Id) = m.args();
    put(m, this, key, Value::Integer((v as i64).into()));
}

fn encode_int64(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, i64, Id) = m.args();
    put(m, this, key, Value::Integer(v.into()));
}

fn encode_float(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, f32, Id) = m.args();
    put(m, this, key, Value::Real(v as f64));
}

fn encode_double(m: &mut Machine) {
    let (this, _sel, v, key): (Id, Sel, f64, Id) = m.args();
    put(m, this, key, Value::Real(v));
}

fn encode_bytes(m: &mut Machine) {
    let (this, _sel, p, len, key): (Id, Sel, GuestPtr, u32, Id) = m.args();
    let bytes = if p == 0 { Vec::new() } else { m.mem().bytes(p, len).to_vec() };
    put(m, this, key, Value::Data(bytes));
}

fn geometry(v: &[f32]) -> String {
    let f = |x: f32| {
        if x.fract() == 0.0 {
            format!("{}", x as i64)
        } else {
            format!("{x}")
        }
    };
    match v.len() {
        2 => format!("{{{}, {}}}", f(v[0]), f(v[1])),
        _ => format!("{{{{{}, {}}}, {{{}, {}}}}}", f(v[0]), f(v[1]), f(v[2]), f(v[3])),
    }
}

fn encode_point(m: &mut Machine) {
    let (this, _sel, x, y, key): (Id, Sel, f32, f32, Id) = m.args();
    put(m, this, key, Value::String(geometry(&[x, y])));
}

fn encode_rect(m: &mut Machine) {
    let (this, _sel, x, y, w, h, key): (Id, Sel, f32, f32, f32, f32, Id) = m.args();
    put(m, this, key, Value::String(geometry(&[x, y, w, h])));
}

fn allows_keyed(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(o) = m.objc.host::<ArchiverData>(this).map(|d| d.output) {
        objc::release(m, o);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSKeyedArchiver",
    superclass: Some("NSCoder"),
    class_methods: &[("archivedDataWithRootObject:", archived_data), ("archiveRootObject:toFile:", archive_to_file)],
    instance_methods: &[
        ("initForWritingWithMutableData:", init_for_writing),
        ("setOutputFormat:", set_output_format),
        ("outputFormat", output_format),
        ("finishEncoding", finish_encoding),
        ("encodeObject:forKey:", encode_object),
        ("encodeConditionalObject:forKey:", encode_conditional),
        ("encodeObject:", encode_object_unkeyed),
        ("encodeRootObject:", encode_object_unkeyed),
        ("encodeValueOfObjCType:at:", encode_value_of_type),
        ("encodeDataObject:", encode_data_object),
        ("encodeBytes:length:", encode_bytes_unkeyed),
        ("encodeBool:forKey:", encode_bool),
        ("encodeInt:forKey:", encode_int),
        ("encodeInteger:forKey:", encode_int),
        ("encodeInt32:forKey:", encode_int),
        ("encodeInt64:forKey:", encode_int64),
        ("encodeFloat:forKey:", encode_float),
        ("encodeDouble:forKey:", encode_double),
        ("encodeBytes:length:forKey:", encode_bytes),
        ("encodeCGPoint:forKey:", encode_point),
        ("encodeCGSize:forKey:", encode_point),
        ("encodeCGRect:forKey:", encode_rect),
        ("encodeUIEdgeInsets:forKey:", encode_edge_insets),
        ("encodeUIOffset:forKey:", encode_point),
        ("requiresSecureCoding", requires_secure),
        ("setRequiresSecureCoding:", set_requires_secure),
        ("allowsKeyedCoding", allows_keyed),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn xml_archives_write_uids_as_cf_uid_dictionaries_and_read_back() {
        let mut b = Bench::new();
        let out = b.class_msg("NSMutableData", "data", &[]);
        let a = b.class_msg("NSKeyedArchiver", "alloc", &[]);
        let a = b.msg(a, "initForWritingWithMutableData:", &[out]);
        b.msg(a, "setOutputFormat:", &[100]);
        let s = b.string("hello");
        let k = b.string("greeting");
        b.msg(a, "encodeObject:forKey:", &[s, k]);
        b.msg(a, "finishEncoding", &[]);
        let bytes = b.data_bytes(out).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("<?xml") && text.contains("<key>CF$UID</key>"));
        let u = b.class_msg("NSKeyedUnarchiver", "alloc", &[]);
        let u = b.msg(u, "initForReadingWithData:", &[out]);
        let back = b.msg(u, "decodeObjectForKey:", &[k]);
        assert_eq!(b.to_string(back).as_deref(), Some("hello"));
    }

    #[test]
    fn unkeyed_values_round_trip_through_generic_keys() {
        let mut b = Bench::new();
        let out = b.class_msg("NSMutableData", "data", &[]);
        let a = b.class_msg("NSKeyedArchiver", "alloc", &[]);
        let a = b.msg(a, "initForWritingWithMutableData:", &[out]);
        let s = b.string("hello");
        b.msg(a, "encodeObject:", &[s]);
        let int_type = b.cstr("i");
        let dbl_type = b.cstr("d");
        let v = b.bytes(&(-42i32).to_le_bytes());
        b.msg(a, "encodeValueOfObjCType:at:", &[int_type, v]);
        let d = b.bytes(&2.5f64.to_le_bytes());
        b.msg(a, "encodeValueOfObjCType:at:", &[dbl_type, d]);
        let blob = b.data(&[1, 2, 3]);
        b.msg(a, "encodeDataObject:", &[blob]);
        b.msg(a, "finishEncoding", &[]);
        let u = b.class_msg("NSKeyedUnarchiver", "alloc", &[]);
        let u = b.msg(u, "initForReadingWithData:", &[out]);
        let back = b.msg(u, "decodeObject", &[]);
        assert_eq!(b.to_string(back).as_deref(), Some("hello"));
        let slot = b.alloc(8);
        b.msg(u, "decodeValueOfObjCType:at:", &[int_type, slot]);
        assert_eq!(b.read_u32(slot) as i32, -42);
        b.msg(u, "decodeValueOfObjCType:at:", &[dbl_type, slot]);
        assert_eq!(f64::from_le_bytes(b.read(slot, 8).try_into().unwrap()), 2.5);
        let got = b.msg(u, "decodeDataObject", &[]);
        assert_eq!(b.data_bytes(got), Some(vec![1, 2, 3]));
    }

    #[test]
    fn secure_archives_round_trip_edge_insets_and_allowed_classes() {
        let mut b = Bench::new();
        let out = b.class_msg("NSMutableData", "data", &[]);
        let a = b.class_msg("NSKeyedArchiver", "alloc", &[]);
        let a = b.msg(a, "initForWritingWithMutableData:", &[out]);
        assert_eq!(b.msg(a, "requiresSecureCoding", &[]) & 0xff, 0);
        b.msg(a, "setRequiresSecureCoding:", &[1]);
        assert_eq!(b.msg(a, "requiresSecureCoding", &[]) & 0xff, 1);
        let s = b.string("https://example.com/a");
        let url = b.class_msg("NSURL", "URLWithString:", &[s]);
        let k_url = b.string("url");
        b.msg(a, "encodeObject:forKey:", &[url, k_url]);
        let k_in = b.string("insets");
        let bits = |f: f32| f.to_bits();
        b.msg(a, "encodeUIEdgeInsets:forKey:", &[bits(1.0), bits(2.5), bits(3.0), bits(4.0), k_in]);
        b.msg(a, "finishEncoding", &[]);
        let u = b.class_msg("NSKeyedUnarchiver", "alloc", &[]);
        let u = b.msg(u, "initForReadingWithData:", &[out]);
        b.msg(u, "setRequiresSecureCoding:", &[1]);
        assert_eq!(b.msg(u, "requiresSecureCoding", &[]) & 0xff, 1);
        let name = b.cstr("NSURL");
        let cls = b.call_u32("_objc_getClass", &[name]);
        let back = b.msg(u, "decodeObjectOfClass:forKey:", &[cls, k_url]);
        let abs = b.msg(back, "absoluteString", &[]);
        assert_eq!(b.to_string(abs).as_deref(), Some("https://example.com/a"));
        let dest = b.alloc(16);
        let name = b.cstr("decodeUIEdgeInsetsForKey:");
        let sel = b.call_u32("_sel_registerName", &[name]);
        b.call("_objc_msgSend_stret", &[dest, u, sel, k_in]);
        let words: Vec<f32> = b.read(dest, 16).chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(words, vec![1.0, 2.5, 3.0, 4.0]);
    }
}

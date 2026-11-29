use super::number::{number_of, NumberData};
use crate::objc::{self, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use plist::Value;

pub fn from_plist(m: &mut Machine, v: &Value, mutable: bool) -> Id {
    match v {
        Value::String(s) => {
            if mutable {
                super::string::new_mutable_string(m, s)
            } else {
                super::string::new_string(m, s)
            }
        }
        Value::Boolean(b) => super::number::new_number(m, NumberData::Bool(*b)),
        Value::Integer(i) => {
            let n = match i.as_signed() {
                Some(x) => NumberData::Int(x),
                None => NumberData::UInt(i.as_unsigned().unwrap_or(0)),
            };
            super::number::new_number(m, n)
        }
        Value::Real(r) => super::number::new_number(m, NumberData::Double(*r)),
        Value::Data(d) => super::data::new_data(m, d),
        Value::Date(d) => {
            let st: std::time::SystemTime = (*d).into();
            let secs = st
                .duration_since(std::time::UNIX_EPOCH)
                .map(|x| x.as_secs_f64())
                .unwrap_or(0.0);
            super::date::new_date(m, secs - super::date::REFERENCE_EPOCH)
        }
        Value::Array(a) => {
            let items: Vec<Id> = a.iter().map(|x| from_plist(m, x, mutable)).collect();
            let arr = if mutable {
                super::array::new_mutable_array(m, &items)
            } else {
                super::array::new_array(m, &items)
            };
            super::util::release_all(m, &items);
            arr
        }
        Value::Dictionary(d) => {
            let mut pairs = Vec::new();
            for (k, x) in d.iter() {
                let key = super::string::new_string(m, k);
                let val = from_plist(m, x, mutable);
                pairs.push((key, val));
            }
            let dict = if mutable {
                super::dictionary::new_mutable_dict(m, &pairs)
            } else {
                super::dictionary::new_dict(m, &pairs)
            };
            for (k, x) in pairs {
                objc::release(m, k);
                objc::release(m, x);
            }
            dict
        }
        Value::Uid(u) => super::number::new_number(m, NumberData::UInt(u.get())),
        _ => super::string::new_string(m, ""),
    }
}

pub fn to_plist(m: &mut Machine, o: Id) -> Option<Value> {
    if o == NIL {
        return None;
    }
    if objc::is_kind_of(m, o, "NSString") {
        return Some(Value::String(super::string::to_rust(m, o)));
    }
    if objc::is_kind_of(m, o, "NSNumber") {
        let n = number_of(m, o)?;
        return Some(match n {
            NumberData::Bool(b) => Value::Boolean(b),
            NumberData::Int(i) => Value::Integer(i.into()),
            NumberData::UInt(u) => Value::Integer(u.into()),
            NumberData::Float(f) => Value::Real(f as f64),
            NumberData::Double(d) => Value::Real(d),
        });
    }
    if objc::is_kind_of(m, o, "NSData") {
        return Some(Value::Data(super::data::bytes_of(m, o)));
    }
    if objc::is_kind_of(m, o, "NSDate") {
        let t = super::date::interval_of(m, o) + super::date::REFERENCE_EPOCH;
        let st = std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t.max(0.0));
        return Some(Value::Date(st.into()));
    }
    if objc::is_kind_of(m, o, "NSArray") {
        let items = super::array::items_of(m, o);
        let mut out = Vec::new();
        for it in items {
            out.push(to_plist(m, it)?);
        }
        return Some(Value::Array(out));
    }
    if objc::is_kind_of(m, o, "NSDictionary") {
        let mut d = plist::Dictionary::new();
        for (k, v) in super::dictionary::entries(m, o) {
            if !objc::is_kind_of(m, k, "NSString") {
                return None;
            }
            let ks = super::string::to_rust(m, k);
            d.insert(ks, to_plist(m, v)?);
        }
        return Some(Value::Dictionary(d));
    }
    None
}

pub fn write_object_to_file(m: &mut Machine, o: Id, path: Id) -> bool {
    let Some(v) = to_plist(m, o) else {
        return false;
    };
    let p = super::string::to_rust(m, path);
    match m.fs.resolve(&p) {
        Some(hp) if hp.writable => v.to_file_xml(&hp.host).is_ok(),
        _ => false,
    }
}

fn property_list_from_data(m: &mut Machine) {
    let (_cls, _sel, data, opts, format, err): (Class, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    let bytes = super::data::bytes_of(m, data);
    match Value::from_reader(std::io::Cursor::new(&bytes)) {
        Ok(v) => {
            if format != 0 {
                let f = if bytes.starts_with(b"bplist") { 200 } else { 100 };
                m.mem_mut().write_u32(format, f);
            }
            let o = from_plist(m, &v, opts != 0);
            let r = objc::autorelease(m, o);
            m.ret_u32(r);
        }
        Err(e) => {
            if err != 0 {
                let er = super::error::new_error(m, "NSCocoaErrorDomain", 3840, &e.to_string());
                m.mem_mut().write_u32(err, er);
            }
            m.ret_u32(0);
        }
    }
}

fn property_list_from_data_old(m: &mut Machine) {
    let (_cls, _sel, data, opts, format, err): (Class, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    let bytes = super::data::bytes_of(m, data);
    match Value::from_reader(std::io::Cursor::new(&bytes)) {
        Ok(v) => {
            if format != 0 {
                m.mem_mut().write_u32(format, if bytes.starts_with(b"bplist") { 200 } else { 100 });
            }
            let o = from_plist(m, &v, opts != 0);
            let r = objc::autorelease(m, o);
            m.ret_u32(r);
        }
        Err(e) => {
            if err != 0 {
                let s = super::string::new_autoreleased(m, &e.to_string());
                m.mem_mut().write_u32(err, s);
            }
            m.ret_u32(0);
        }
    }
}

fn data_from_property_list(m: &mut Machine) {
    let (_cls, _sel, obj, format, _opts, err): (Class, Sel, Id, u32, u32, GuestPtr) = m.args();
    let Some(v) = to_plist(m, obj) else {
        if err != 0 {
            let e = super::error::new_error(m, "NSCocoaErrorDomain", 3851, "Property list invalid for format");
            m.mem_mut().write_u32(err, e);
        }
        m.ret_u32(0);
        return;
    };
    let mut buf = Vec::new();
    let ok = if format == 200 {
        v.to_writer_binary(&mut buf).is_ok()
    } else {
        v.to_writer_xml(&mut buf).is_ok()
    };
    let r = if ok { super::data::new_data_autoreleased(m, &buf) } else { 0 };
    m.ret_u32(r);
}

fn data_from_property_list_old(m: &mut Machine) {
    let (_cls, _sel, obj, format, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let Some(v) = to_plist(m, obj) else {
        if err != 0 {
            let s = super::string::new_autoreleased(m, "Property list invalid for format");
            m.mem_mut().write_u32(err, s);
        }
        m.ret_u32(0);
        return;
    };
    let mut buf = Vec::new();
    let ok = if format == 200 {
        v.to_writer_binary(&mut buf).is_ok()
    } else {
        v.to_writer_xml(&mut buf).is_ok()
    };
    let r = if ok { super::data::new_data_autoreleased(m, &buf) } else { 0 };
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSPropertyListSerialization",
    superclass: Some("NSObject"),
    class_methods: &[
        ("propertyListWithData:options:format:error:", property_list_from_data),
        (
            "propertyListFromData:mutabilityOption:format:errorDescription:",
            property_list_from_data_old,
        ),
        ("dataWithPropertyList:format:options:error:", data_from_property_list),
        ("dataFromPropertyList:format:errorDescription:", data_from_property_list_old),
    ],
    instance_methods: &[],
}];

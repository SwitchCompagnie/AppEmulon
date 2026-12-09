use super::number::{number_of, NumberData};
use crate::objc::{self, ClassTemplate, Class, Id, Sel, NIL};
use crate::{HostFn, Machine};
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
    match parse_any(&bytes) {
        Ok((v, f)) => {
            if format != 0 {
                m.mem_mut().write_u32(format, f);
            }
            let o = from_plist(m, &v, opts != 0);
            let r = objc::autorelease(m, o);
            m.ret_u32(r);
        }
        Err(e) => {
            if err != 0 {
                let er = super::error::new_error(m, "NSCocoaErrorDomain", 3840, &e);
                m.mem_mut().write_u32(err, er);
            }
            m.ret_u32(0);
        }
    }
}

fn property_list_from_data_old(m: &mut Machine) {
    let (_cls, _sel, data, opts, format, err): (Class, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    let bytes = super::data::bytes_of(m, data);
    match parse_any(&bytes) {
        Ok((v, f)) => {
            if format != 0 {
                m.mem_mut().write_u32(format, f);
            }
            let o = from_plist(m, &v, opts != 0);
            let r = objc::autorelease(m, o);
            m.ret_u32(r);
        }
        Err(e) => {
            if err != 0 {
                let s = super::string::new_autoreleased(m, &e);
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

fn cf_parse(m: &mut Machine, data: Id, mutability: u32) -> Result<(Id, u32), String> {
    if data == NIL {
        return Err("Cannot parse a NULL or zero-length data".to_string());
    }
    let bytes = super::data::bytes_of(m, data);
    let (v, format) = parse_any(&bytes)?;
    Ok((from_plist(m, &v, mutability != 0), format))
}

fn cf_create_from_xml_data(m: &mut Machine) {
    let (_alloc, data, mutability, err): (GuestPtr, Id, u32, GuestPtr) = m.args();
    match cf_parse(m, data, mutability) {
        Ok((o, _)) => m.ret_u32(o),
        Err(e) => {
            if err != 0 {
                let s = super::string::new_string(m, &e);
                m.mem_mut().write_u32(err, s);
            }
            m.ret_u32(0);
        }
    }
}

fn cf_create_with_data(m: &mut Machine) {
    let (_alloc, data, options, format, err): (GuestPtr, Id, u32, GuestPtr, GuestPtr) = m.args();
    match cf_parse(m, data, options) {
        Ok((o, f)) => {
            if format != 0 {
                m.mem_mut().write_u32(format, f);
            }
            m.ret_u32(o);
        }
        Err(e) => {
            if err != 0 {
                let er = super::error::new_error(m, "NSCocoaErrorDomain", 3840, &e);
                objc::retain(m, er);
                m.mem_mut().write_u32(err, er);
            }
            m.ret_u32(0);
        }
    }
}

fn cf_serialize(m: &mut Machine, obj: Id, format: u32) -> Option<Id> {
    let v = to_plist(m, obj)?;
    let mut buf = Vec::new();
    let ok = match format {
        200 => v.to_writer_binary(&mut buf).is_ok(),
        100 => v.to_writer_xml(&mut buf).is_ok(),
        other => m.crash(&format!("CFPropertyList: writing format {other} is not implemented (only XML and binary)")),
    };
    if !ok {
        return None;
    }
    let d = super::data::new_data_autoreleased(m, &buf);
    Some(objc::retain(m, d))
}

fn cf_create_xml_data(m: &mut Machine) {
    let (_alloc, obj): (GuestPtr, Id) = m.args();
    let r = cf_serialize(m, obj, 100).unwrap_or(0);
    m.ret_u32(r);
}

fn cf_create_data(m: &mut Machine) {
    let (_alloc, obj, format, _options, err): (GuestPtr, Id, u32, u32, GuestPtr) = m.args();
    match cf_serialize(m, obj, format) {
        Some(d) => m.ret_u32(d),
        None => {
            if err != 0 {
                let er = super::error::new_error(m, "NSCocoaErrorDomain", 3851, "Property list invalid for format");
                objc::retain(m, er);
                m.mem_mut().write_u32(err, er);
            }
            m.ret_u32(0);
        }
    }
}

fn cf_is_valid(m: &mut Machine) {
    let (obj, format): (Id, u32) = m.args();
    let ok = (format == 100 || format == 200) && to_plist(m, obj).is_some();
    m.ret_bool(ok);
}

fn cf_create_deep_copy(m: &mut Machine) {
    let (_alloc, obj, options): (GuestPtr, Id, u32) = m.args();
    let r = match cf_serialize(m, obj, 200) {
        Some(d) => {
            let copy = cf_parse(m, d, options).map(|(o, _)| o).unwrap_or(NIL);
            objc::release(m, d);
            copy
        }
        None => NIL,
    };
    m.ret_u32(r);
}

struct OpenStep<'a> {
    c: &'a [char],
    i: usize,
}

impl OpenStep<'_> {
    fn skip(&mut self) {
        loop {
            while self.i < self.c.len() && self.c[self.i].is_whitespace() {
                self.i += 1;
            }
            if self.c[self.i..].starts_with(&['/', '/']) {
                while self.i < self.c.len() && self.c[self.i] != '\n' {
                    self.i += 1;
                }
            } else if self.c[self.i..].starts_with(&['/', '*']) {
                self.i += 2;
                while self.i < self.c.len() && !self.c[self.i..].starts_with(&['*', '/']) {
                    self.i += 1;
                }
                self.i = (self.i + 2).min(self.c.len());
            } else {
                return;
            }
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip();
        self.c.get(self.i).copied()
    }

    fn unquoted(c: char) -> bool {
        c.is_ascii_alphanumeric() || "_$+/:.-".contains(c)
    }

    fn quoted(&mut self, q: char) -> Option<String> {
        self.i += 1;
        let mut units: Vec<u16> = Vec::new();
        loop {
            let c = *self.c.get(self.i)?;
            self.i += 1;
            if c == q {
                return String::from_utf16(&units).ok();
            }
            if c != '\\' {
                let mut buf = [0u16; 2];
                units.extend_from_slice(c.encode_utf16(&mut buf));
                continue;
            }
            let e = *self.c.get(self.i)?;
            self.i += 1;
            let unit = match e {
                'a' => 7,
                'b' => 8,
                'f' => 12,
                'n' => 10,
                'r' => 13,
                't' => 9,
                'v' => 11,
                'U' => {
                    let hex: String = self.c[self.i..].iter().take(4).take_while(|c| c.is_ascii_hexdigit()).collect();
                    self.i += hex.len();
                    u16::from_str_radix(&hex, 16).ok()?
                }
                '0'..='7' => {
                    let mut v = e.to_digit(8)?;
                    for _ in 0..2 {
                        match self.c.get(self.i).and_then(|c| c.to_digit(8)) {
                            Some(d) => {
                                v = v * 8 + d;
                                self.i += 1;
                            }
                            None => break,
                        }
                    }
                    v as u16
                }
                other => {
                    let mut buf = [0u16; 2];
                    units.extend_from_slice(other.encode_utf16(&mut buf));
                    continue;
                }
            };
            units.push(unit);
        }
    }

    fn string(&mut self) -> Option<String> {
        match self.peek()? {
            q @ ('"' | '\'') => self.quoted(q),
            c if Self::unquoted(c) => {
                let start = self.i;
                while self.i < self.c.len() && Self::unquoted(self.c[self.i]) {
                    self.i += 1;
                }
                Some(self.c[start..self.i].iter().collect())
            }
            _ => None,
        }
    }

    fn data(&mut self) -> Option<Value> {
        self.i += 1;
        let mut nibbles = Vec::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            if c == '>' {
                break;
            }
            nibbles.push(c.to_digit(16)? as u8);
        }
        if nibbles.len() % 2 != 0 {
            return None;
        }
        Some(Value::Data(nibbles.chunks(2).map(|p| (p[0] << 4) | p[1]).collect()))
    }

    fn dict_body(&mut self, close: Option<char>) -> Option<Value> {
        let mut d = plist::Dictionary::new();
        loop {
            match self.peek() {
                None if close.is_none() => return Some(Value::Dictionary(d)),
                Some(c) if Some(c) == close => {
                    self.i += 1;
                    return Some(Value::Dictionary(d));
                }
                _ => {}
            }
            let k = self.string()?;
            let v = if self.peek()? == '=' {
                self.i += 1;
                self.value()?
            } else {
                Value::String(k.clone())
            };
            if self.peek()? != ';' {
                return None;
            }
            self.i += 1;
            d.insert(k, v);
        }
    }

    fn array(&mut self) -> Option<Value> {
        self.i += 1;
        let mut a = Vec::new();
        loop {
            if self.peek()? == ')' {
                self.i += 1;
                return Some(Value::Array(a));
            }
            a.push(self.value()?);
            match self.peek()? {
                ',' => self.i += 1,
                ')' => {}
                _ => return None,
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        match self.peek()? {
            '{' => {
                self.i += 1;
                self.dict_body(Some('}'))
            }
            '(' => self.array(),
            '<' => self.data(),
            _ => self.string().map(Value::String),
        }
    }
}

pub fn parse_openstep(text: &str) -> Option<Value> {
    let chars: Vec<char> = text.trim_start_matches('\u{feff}').chars().collect();
    let mut p = OpenStep { c: &chars, i: 0 };
    p.peek()?;
    let v = p.value()?;
    match p.peek() {
        None => Some(v),
        Some('=') | Some(';') => OpenStep { c: &chars, i: 0 }.dict_body(None),
        Some(_) => None,
    }
}

pub fn parse_strings_format(text: &str) -> Option<Value> {
    let chars: Vec<char> = text.trim_start_matches('\u{feff}').chars().collect();
    OpenStep { c: &chars, i: 0 }.dict_body(None)
}

pub fn parse_any(bytes: &[u8]) -> Result<(Value, u32), String> {
    match Value::from_reader(std::io::Cursor::new(bytes)) {
        Ok(v) => Ok((v, if bytes.starts_with(b"bplist") { 200 } else { 100 })),
        Err(e) => {
            let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
                let be = bytes[0] == 0xfe;
                let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
                String::from_utf16(&units).ok()
            } else {
                std::str::from_utf8(bytes).ok().map(str::to_string)
            };
            match text.as_deref().and_then(parse_openstep) {
                Some(v) => Ok((v, 1)),
                None => Err(e.to_string()),
            }
        }
    }
}

fn valid_openstep(m: &mut Machine, o: Id) -> bool {
    if o == NIL {
        return false;
    }
    if objc::is_kind_of(m, o, "NSString") || objc::is_kind_of(m, o, "NSData") {
        return true;
    }
    if objc::is_kind_of(m, o, "NSArray") {
        let items = super::array::items_of(m, o);
        return items.into_iter().all(|x| valid_openstep(m, x));
    }
    if objc::is_kind_of(m, o, "NSDictionary") {
        let entries = super::dictionary::entries(m, o);
        return entries.into_iter().all(|(k, v)| objc::is_kind_of(m, k, "NSString") && valid_openstep(m, v));
    }
    false
}

fn property_list_is_valid(m: &mut Machine) {
    let (_cls, _sel, obj, format): (Class, Sel, Id, u32) = m.args();
    let r = match format {
        1 => valid_openstep(m, obj),
        100 | 200 => to_plist(m, obj).is_some(),
        _ => false,
    };
    m.ret_bool(r);
}

pub fn string_property_list(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let text = super::string::to_rust(m, this);
    let t = text.trim_start();
    let parsed = if t.starts_with("<?xml") || t.starts_with("<!DOCTYPE") || t.starts_with("<plist") {
        Value::from_reader(std::io::Cursor::new(text.as_bytes())).ok()
    } else {
        parse_openstep(&text)
    };
    let Some(v) = parsed else {
        objc::raise_exception(m, "NSParseErrorException", "-[NSString propertyList]: the string is not a valid property list");
    };
    let o = from_plist(m, &v, false);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

pub fn string_property_list_from_strings(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let text = super::string::to_rust(m, this);
    let r = match parse_strings_format(&text) {
        Some(v) => {
            let o = from_plist(m, &v, false);
            objc::autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFPropertyListCreateFromXMLData", cf_create_from_xml_data),
    ("_CFPropertyListCreateDeepCopy", cf_create_deep_copy),
    ("_CFPropertyListCreateWithData", cf_create_with_data),
    ("_CFPropertyListCreateXMLData", cf_create_xml_data),
    ("_CFPropertyListCreateData", cf_create_data),
    ("_CFPropertyListIsValid", cf_is_valid),
];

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
        ("propertyList:isValidForFormat:", property_list_is_valid),
    ],
    instance_methods: &[],
}];

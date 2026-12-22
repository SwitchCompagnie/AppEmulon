use super::number::{new_number, number_of, NumberData};
use super::string::{new_mutable_string, new_string, to_rust};
use crate::objc::{self, autorelease, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const READ_MUTABLE_CONTAINERS: u32 = 1;
const READ_MUTABLE_LEAVES: u32 = 2;
const READ_ALLOW_FRAGMENTS: u32 = 4;
const WRITE_PRETTY: u32 = 1;

enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], ' ' | '\t' | '\n' | '\r') {
            self.i += 1;
        }
    }

    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} around character {}.", self.i))
    }

    fn value(&mut self, depth: u32) -> Result<Json, String> {
        if depth > 512 {
            return self.err("Too many nested arrays or dictionaries");
        }
        self.ws();
        let Some(&c) = self.s.get(self.i) else { return self.err("Unexpected end of file while parsing object") };
        match c {
            '{' => {
                self.i += 1;
                let mut out = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&'}') {
                    self.i += 1;
                    return Ok(Json::Object(out));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&'"') {
                        return self.err("No string key for value in object");
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&':') {
                        return self.err("No ':' after key in object");
                    }
                    self.i += 1;
                    let v = self.value(depth + 1)?;
                    out.push((k, v));
                    self.ws();
                    match self.s.get(self.i) {
                        Some(',') => self.i += 1,
                        Some('}') => {
                            self.i += 1;
                            return Ok(Json::Object(out));
                        }
                        _ => return self.err("Badly formed object"),
                    }
                }
            }
            '[' => {
                self.i += 1;
                let mut out = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&']') {
                    self.i += 1;
                    return Ok(Json::Array(out));
                }
                loop {
                    out.push(self.value(depth + 1)?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(',') => self.i += 1,
                        Some(']') => {
                            self.i += 1;
                            return Ok(Json::Array(out));
                        }
                        _ => return self.err("Badly formed array"),
                    }
                }
            }
            '"' => Ok(Json::Str(self.string()?)),
            't' => self.word("true", Json::Bool(true)),
            'f' => self.word("false", Json::Bool(false)),
            'n' => self.word("null", Json::Null),
            '-' | '0'..='9' => self.number(),
            _ => self.err("Invalid value"),
        }
    }

    fn word(&mut self, w: &str, v: Json) -> Result<Json, String> {
        let chars: Vec<char> = w.chars().collect();
        if self.s.len() >= self.i + chars.len() && self.s[self.i..self.i + chars.len()] == chars[..] {
            self.i += chars.len();
            Ok(v)
        } else {
            self.err("Invalid value")
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.s.get(self.i) == Some(&'-') {
            self.i += 1;
        }
        let digits_start = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i == digits_start {
            return self.err("Invalid number");
        }
        let mut float = false;
        if self.s.get(self.i) == Some(&'.') {
            float = true;
            self.i += 1;
            let f = self.i;
            while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
            if self.i == f {
                return self.err("Invalid number");
            }
        }
        if matches!(self.s.get(self.i), Some('e') | Some('E')) {
            float = true;
            self.i += 1;
            if matches!(self.s.get(self.i), Some('+') | Some('-')) {
                self.i += 1;
            }
            let e = self.i;
            while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1;
            }
            if self.i == e {
                return self.err("Invalid number");
            }
        }
        let text: String = self.s[start..self.i].iter().collect();
        if !float {
            if let Ok(v) = text.parse::<i64>() {
                return Ok(Json::Int(v));
            }
        }
        match text.parse::<f64>() {
            Ok(v) => Ok(Json::Float(v)),
            Err(_) => self.err("Invalid number"),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.s.len() {
            return self.err("Invalid escape sequence");
        }
        let t: String = self.s[self.i..self.i + 4].iter().collect();
        self.i += 4;
        u32::from_str_radix(&t, 16).or_else(|_| self.err("Invalid escape sequence"))
    }

    fn string(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(&c) = self.s.get(self.i) else { return self.err("Unterminated string") };
            self.i += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(&e) = self.s.get(self.i) else { return self.err("Unterminated string") };
                    self.i += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hi = self.hex4()?;
                            let cp = if (0xd800..0xdc00).contains(&hi) && self.s.get(self.i) == Some(&'\\') && self.s.get(self.i + 1) == Some(&'u') {
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&lo) {
                                    return self.err("Invalid surrogate pair");
                                }
                                0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00)
                            } else {
                                hi
                            };
                            match char::from_u32(cp) {
                                Some(ch) => out.push(ch),
                                None => return self.err("Invalid unicode escape"),
                            }
                        }
                        _ => return self.err("Invalid escape sequence"),
                    }
                }
                c if (c as u32) < 0x20 => return self.err("Unescaped control character"),
                c => out.push(c),
            }
        }
    }
}

fn decode_text(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8(bytes[3..].to_vec()).ok();
    }
    let utf16 = |b: &[u8], big: bool| -> Option<String> {
        if !b.len().is_multiple_of(2) {
            return None;
        }
        let u: Vec<u16> = b.chunks(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16(&u).ok()
    };
    let utf32 = |b: &[u8], big: bool| -> Option<String> {
        if !b.len().is_multiple_of(4) {
            return None;
        }
        b.chunks(4).map(|c| char::from_u32(if big { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) })).collect()
    };
    if bytes.len() >= 4 {
        match (bytes[0], bytes[1], bytes[2], bytes[3]) {
            (0, 0, 0, _) => return utf32(bytes, true),
            (_, 0, 0, 0) => return utf32(bytes, false),
            (0, _, 0, _) => return utf16(bytes, true),
            (_, 0, _, 0) => return utf16(bytes, false),
            _ => {}
        }
    } else if bytes.len() >= 2 {
        match (bytes[0], bytes[1]) {
            (0, _) => return utf16(bytes, true),
            (_, 0) => return utf16(bytes, false),
            _ => {}
        }
    }
    String::from_utf8(bytes.to_vec()).ok()
}

fn build(m: &mut Machine, v: &Json, opts: u32) -> Id {
    match v {
        Json::Null => {
            let n = msg_class(m, "NSNull", "null", &[]);
            objc::retain(m, n)
        }
        Json::Bool(b) => new_number(m, NumberData::Bool(*b)),
        Json::Int(i) => new_number(m, NumberData::Int(*i)),
        Json::Float(f) => new_number(m, NumberData::Double(*f)),
        Json::Str(s) => {
            if opts & READ_MUTABLE_LEAVES != 0 {
                new_mutable_string(m, s)
            } else {
                new_string(m, s)
            }
        }
        Json::Array(items) => {
            let ids: Vec<Id> = items.iter().map(|x| build(m, x, opts)).collect();
            let r = if opts & READ_MUTABLE_CONTAINERS != 0 { super::array::new_mutable_array(m, &ids) } else { super::array::new_array(m, &ids) };
            super::util::release_all(m, &ids);
            r
        }
        Json::Object(pairs) => {
            let mut ids = Vec::new();
            for (k, x) in pairs {
                let kk = new_string(m, k);
                let vv = build(m, x, opts);
                ids.push((kk, vv));
            }
            let r = if opts & READ_MUTABLE_CONTAINERS != 0 { super::dictionary::new_mutable_dict(m, &ids) } else { super::dictionary::new_dict(m, &ids) };
            for (k, x) in ids {
                objc::release(m, k);
                objc::release(m, x);
            }
            r
        }
    }
}

fn set_error(m: &mut Machine, out: GuestPtr, desc: &str) {
    if out != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 3840, desc);
        m.mem_mut().write_u32(out, e);
    }
}

fn parse_data(m: &mut Machine, data: Id, opts: u32, err: GuestPtr) -> Id {
    if data == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "data parameter is nil");
    }
    let bytes = super::data::bytes_of(m, data);
    let Some(text) = decode_text(&bytes) else {
        set_error(m, err, "Unable to convert data to string around character 0.");
        return NIL;
    };
    let chars: Vec<char> = text.chars().collect();
    let mut p = Parser { s: &chars, i: 0 };
    p.ws();
    if p.i >= chars.len() {
        set_error(m, err, "No value.");
        return NIL;
    }
    if opts & READ_ALLOW_FRAGMENTS == 0 && !matches!(chars[p.i], '{' | '[') {
        set_error(m, err, "JSON text did not start with array or object and option to allow fragments not set.");
        return NIL;
    }
    let v = match p.value(0) {
        Ok(v) => v,
        Err(e) => {
            set_error(m, err, &e);
            return NIL;
        }
    };
    p.ws();
    if p.i < chars.len() {
        set_error(m, err, &format!("Garbage at end around character {}.", p.i));
        return NIL;
    }
    let r = build(m, &v, opts);
    autorelease(m, r)
}

fn c_json_object_with_data(m: &mut Machine) {
    let (_cls, _sel, data, opts, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let r = parse_data(m, data, opts, err);
    m.ret_u32(r);
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn format_double(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v}");
    if s.len() > 20 { format!("{v:e}") } else { s }
}

enum Invalid {
    Type(String),
    Number(String),
    Key,
}

fn write_value(m: &mut Machine, o: Id, pretty: bool, depth: usize, out: &mut String) -> Result<(), Invalid> {
    let indent = |out: &mut String, d: usize| {
        if pretty {
            out.push('\n');
            for _ in 0..d {
                out.push_str("  ");
            }
        }
    };
    if objc::is_kind_of(m, o, "NSString") {
        let s = to_rust(m, o);
        quote(&s, out);
    } else if objc::is_kind_of(m, o, "NSNumber") {
        match number_of(m, o) {
            Some(NumberData::Bool(b)) => out.push_str(if b { "true" } else { "false" }),
            Some(NumberData::Int(i)) => out.push_str(&i.to_string()),
            Some(NumberData::UInt(u)) => out.push_str(&u.to_string()),
            Some(n) => {
                let f = n.as_f64();
                if !f.is_finite() {
                    return Err(Invalid::Number(if f.is_nan() { "NaN".into() } else { "inf".into() }));
                }
                out.push_str(&format_double(f));
            }
            None => return Err(Invalid::Type("NSNumber".into())),
        }
    } else if objc::is_kind_of(m, o, "NSNull") {
        out.push_str("null");
    } else if objc::is_kind_of(m, o, "NSArray") {
        let items = super::array::items_of(m, o);
        out.push('[');
        for (i, it) in items.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            indent(out, depth + 1);
            write_value(m, *it, pretty, depth + 1, out)?;
        }
        if !items.is_empty() {
            indent(out, depth);
        }
        out.push(']');
    } else if objc::is_kind_of(m, o, "NSDictionary") {
        let entries = super::dictionary::entries(m, o);
        out.push('{');
        for (i, (k, v)) in entries.iter().enumerate() {
            if !objc::is_kind_of(m, *k, "NSString") {
                return Err(Invalid::Key);
            }
            if i > 0 {
                out.push(',');
            }
            indent(out, depth + 1);
            let ks = to_rust(m, *k);
            quote(&ks, out);
            out.push_str(if pretty { " : " } else { ":" });
            write_value(m, *v, pretty, depth + 1, out)?;
        }
        if !entries.is_empty() {
            indent(out, depth);
        }
        out.push('}');
    } else {
        let isa = objc::isa(m, o);
        return Err(Invalid::Type(m.objc.class_name(isa).to_string()));
    }
    Ok(())
}

fn top_level_ok(m: &Machine, o: Id) -> bool {
    o != NIL && (objc::is_kind_of(m, o, "NSArray") || objc::is_kind_of(m, o, "NSDictionary"))
}

fn c_data_with_json_object(m: &mut Machine) {
    let (_cls, _sel, o, opts, _err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    if !top_level_ok(m, o) {
        let name = if o == NIL { "nil".to_string() } else { m.objc.class_name(objc::isa(m, o)).to_string() };
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("Invalid top-level type in JSON write ({name})"));
    }
    let mut out = String::new();
    match write_value(m, o, opts & WRITE_PRETTY != 0, 0, &mut out) {
        Ok(()) => {
            let r = super::data::new_data_autoreleased(m, out.as_bytes());
            m.ret_u32(r);
        }
        Err(Invalid::Type(t)) => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Invalid type in JSON write ({t})")),
        Err(Invalid::Number(n)) => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Invalid number value ({n}) in JSON write")),
        Err(Invalid::Key) => objc::raise_exception(m, "NSInvalidArgumentException", "Invalid (non-string) key in JSON dictionary"),
    }
}

fn c_is_valid(m: &mut Machine) {
    let (_cls, _sel, o): (Class, Sel, Id) = m.args();
    let mut out = String::new();
    let r = top_level_ok(m, o) && write_value(m, o, false, 0, &mut out).is_ok();
    m.ret_bool(r);
}

fn c_json_object_with_stream(m: &mut Machine) {
    let (_cls, _sel, stream, opts, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let mut bytes = Vec::new();
    let buf = m.heap.alloc(4096);
    loop {
        let n = msg(m, stream, "read:maxLength:", &[buf, 4096]) as i32;
        if n <= 0 {
            break;
        }
        bytes.extend_from_slice(m.mem().bytes(buf, n as u32));
    }
    m.heap.free(buf);
    let d = super::data::new_data_autoreleased(m, &bytes);
    let r = parse_data(m, d, opts, err);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSJSONSerialization",
    superclass: Some("NSObject"),
    class_methods: &[
        ("JSONObjectWithData:options:error:", c_json_object_with_data),
        ("JSONObjectWithStream:options:error:", c_json_object_with_stream),
        ("dataWithJSONObject:options:error:", c_data_with_json_object),
        ("isValidJSONObject:", c_is_valid),
    ],
    instance_methods: &[],
}];

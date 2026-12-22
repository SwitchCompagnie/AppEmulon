use super::string::{new_autoreleased, to_rust};
use crate::objc::{self, free_object, msg, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ParserData {
    bytes: Vec<u8>,
    delegate: Id,
    namespaces: bool,
    abort: bool,
    error: Id,
    line: u32,
    column: u32,
    names: std::collections::HashMap<String, Id>,
}

enum Ev {
    Start(String, Vec<(String, String)>),
    End(String),
    Text(String),
    CData(Vec<u8>),
    Comment(String),
    Pi(String, String),
}

fn data(m: &mut Machine, this: Id) -> &mut ParserData {
    if m.objc.host::<ParserData>(this).is_none() {
        m.objc.set_host(this, ParserData { bytes: Vec::new(), delegate: NIL, namespaces: false, abort: false, error: NIL, line: 0, column: 0, names: std::collections::HashMap::new() });
    }
    m.objc.host_mut::<ParserData>(this).expect("xml parser")
}

fn position(bytes: &[u8], pos: usize) -> (u32, u32) {
    let upto = &bytes[..pos.min(bytes.len())];
    let line = upto.iter().filter(|b| **b == b'\n').count() as u32 + 1;
    let col = upto.iter().rev().take_while(|b| **b != b'\n').count() as u32 + 1;
    (line, col)
}

type ParseFailure = (String, usize, i32);

fn tokenize(bytes: &[u8]) -> (Vec<(Ev, usize)>, Option<ParseFailure>) {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    reader.config_mut().check_end_names = true;
    let mut out = Vec::new();
    let mut buf = Vec::new();
    let mut depth = 0i32;
    let mut seen_root = false;
    loop {
        let pos = reader.buffer_position() as usize;
        let ev = match reader.read_event_into(&mut buf) {
            Ok(e) => e,
            Err(e) => return (out, Some((e.to_string(), reader.error_position() as usize, 111))),
        };
        match ev {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Vec::new();
                for a in e.attributes() {
                    match a {
                        Ok(a) => {
                            let v = a.unescape_value().map(|c| c.into_owned()).unwrap_or_default();
                            attrs.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), v));
                        }
                        Err(err) => return (out, Some((err.to_string(), pos, 65))),
                    }
                }
                out.push((Ev::Start(name, attrs), pos));
                depth += 1;
                seen_root = true;
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let mut attrs = Vec::new();
                for a in e.attributes() {
                    match a {
                        Ok(a) => {
                            let v = a.unescape_value().map(|c| c.into_owned()).unwrap_or_default();
                            attrs.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), v));
                        }
                        Err(err) => return (out, Some((err.to_string(), pos, 65))),
                    }
                }
                out.push((Ev::Start(name.clone(), attrs), pos));
                out.push((Ev::End(name), pos));
                seen_root = true;
            }
            Event::End(e) => {
                out.push((Ev::End(String::from_utf8_lossy(e.name().as_ref()).into_owned()), pos));
                depth -= 1;
            }
            Event::Text(t) => {
                if depth > 0 {
                    match t.unescape() {
                        Ok(s) => out.push((Ev::Text(s.into_owned()), pos)),
                        Err(err) => return (out, Some((err.to_string(), pos, 68))),
                    }
                } else if t.iter().any(|b| !b.is_ascii_whitespace()) {
                    return (out, Some(("Extra content at the end of the document".into(), pos, 5)));
                }
            }
            Event::CData(c) => out.push((Ev::CData(c.into_inner().into_owned()), pos)),
            Event::Comment(c) => out.push((Ev::Comment(String::from_utf8_lossy(&c).into_owned()), pos)),
            Event::PI(p) => {
                let s = String::from_utf8_lossy(&p).into_owned();
                let (target, rest) = s.split_once(char::is_whitespace).map(|(a, b)| (a.to_string(), b.trim().to_string())).unwrap_or((s.clone(), String::new()));
                out.push((Ev::Pi(target, rest), pos));
            }
            Event::Decl(_) | Event::DocType(_) => {}
            Event::Eof => {
                if !seen_root {
                    return (out, Some(("Document is empty".into(), pos, 4)));
                }
                if depth != 0 {
                    return (out, Some(("Premature end of data".into(), pos, 5)));
                }
                return (out, None);
            }
        }
        buf.clear();
    }
}

fn delegate_call(m: &mut Machine, this: Id, sel: &str, args: &[u32]) {
    let d = data(m, this).delegate;
    if d != NIL && responds_to(m, d, sel) {
        let mut all = vec![this];
        all.extend_from_slice(args);
        msg(m, d, sel, &all);
    }
}

fn interned(m: &mut Machine, this: Id, name: &str) -> Id {
    if let Some(s) = data(m, this).names.get(name) {
        return *s;
    }
    let s = super::string::new_string(m, name);
    data(m, this).names.insert(name.to_string(), s);
    s
}

fn split_name(m: &mut Machine, this: Id, qname: &str) -> (Id, Id, Id) {
    let ns = data(m, this).namespaces;
    let q = interned(m, this, qname);
    if !ns {
        return (q, NIL, NIL);
    }
    let local = qname.rsplit(':').next().unwrap_or(qname);
    let l = interned(m, this, local);
    let uri = interned(m, this, "");
    (l, uri, q)
}

fn release_names(m: &mut Machine, this: Id) {
    let names: Vec<Id> = data(m, this).names.drain().map(|(_, v)| v).collect();
    for n in names {
        objc::release(m, n);
    }
}

fn parse(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let bytes = data(m, this).bytes.clone();
    data(m, this).abort = false;
    let (events, error) = tokenize(&bytes);
    delegate_call(m, this, "parserDidStartDocument:", &[]);
    for (ev, pos) in events {
        if data(m, this).abort {
            break;
        }
        let (line, col) = position(&bytes, pos);
        let d = data(m, this);
        d.line = line;
        d.column = col;
        match ev {
            Ev::Start(name, attrs) => {
                let pairs: Vec<(Id, Id)> = attrs.iter().map(|(k, v)| (new_autoreleased(m, k), new_autoreleased(m, v))).collect();
                let dict = super::dictionary::new_dict(m, &pairs);
                let dict = objc::autorelease(m, dict);
                let (el, uri, q) = split_name(m, this, &name);
                delegate_call(m, this, "parser:didStartElement:namespaceURI:qualifiedName:attributes:", &[el, uri, q, dict]);
            }
            Ev::End(name) => {
                let (el, uri, q) = split_name(m, this, &name);
                delegate_call(m, this, "parser:didEndElement:namespaceURI:qualifiedName:", &[el, uri, q]);
            }
            Ev::Text(t) => {
                if !t.is_empty() {
                    let s = new_autoreleased(m, &t);
                    delegate_call(m, this, "parser:foundCharacters:", &[s]);
                }
            }
            Ev::CData(b) => {
                let delegate = data(m, this).delegate;
                if delegate != NIL && responds_to(m, delegate, "parser:foundCDATA:") {
                    let d = super::data::new_data_autoreleased(m, &b);
                    delegate_call(m, this, "parser:foundCDATA:", &[d]);
                } else {
                    let s = new_autoreleased(m, &String::from_utf8_lossy(&b));
                    delegate_call(m, this, "parser:foundCharacters:", &[s]);
                }
            }
            Ev::Comment(c) => {
                let s = new_autoreleased(m, &c);
                delegate_call(m, this, "parser:foundComment:", &[s]);
            }
            Ev::Pi(t, d) => {
                let a = new_autoreleased(m, &t);
                let b = new_autoreleased(m, &d);
                delegate_call(m, this, "parser:foundProcessingInstructionWithTarget:data:", &[a, b]);
            }
        }
    }
    let aborted = data(m, this).abort;
    let failure = if aborted { Some(("aborted by delegate".to_string(), 0usize, 512)) } else { error };
    match failure {
        Some((reason, pos, code)) => {
            let (line, col) = position(&bytes, pos);
            let d = data(m, this);
            d.line = line;
            d.column = col;
            let err = super::error::new_error(m, "NSXMLParserErrorDomain", code, &reason);
            let err = objc::retain(m, err);
            let old = std::mem::replace(&mut data(m, this).error, err);
            objc::release(m, old);
            delegate_call(m, this, "parser:parseErrorOccurred:", &[err]);
            m.ret_bool(false);
        }
        None => {
            delegate_call(m, this, "parserDidEndDocument:", &[]);
            m.ret_bool(true);
        }
    }
}

fn init_with_data(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let bytes = super::data::bytes_of(m, d);
    data(m, this).bytes = bytes;
    m.ret_u32(this);
}

fn init_with_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let remote = match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(r) => Some(r.ok()),
        crate::net::urlconn::Contents::NotRemote => None,
    };
    let is_file = msg(m, url, "isFileURL", &[]) & 0xff != 0;
    let bytes = if let Some(b) = remote {
        b
    } else if is_file {
        let p = msg(m, url, "path", &[]);
        let p = to_rust(m, p);
        m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok())
    } else {
        None
    };
    match bytes {
        Some(b) => {
            data(m, this).bytes = b;
            m.ret_u32(this);
        }
        None => {
            free_object(m, this);
            m.ret_u32(NIL);
        }
    }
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

fn set_namespaces(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).namespaces = v;
}

fn namespaces(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).namespaces;
    m.ret_bool(r);
}

fn set_flag(m: &mut Machine) {
    let (_this, _sel, _v): (Id, Sel, bool) = m.args();
}

fn abort_parsing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this).abort = true;
}

fn parser_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).error;
    m.ret_u32(r);
}

fn line_number(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).line;
    m.ret_u32(r);
}

fn column_number(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).column;
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(e) = m.objc.host::<ParserData>(this).map(|d| d.error) {
        objc::release(m, e);
    }
    if m.objc.host::<ParserData>(this).is_some() {
        release_names(m, this);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSXMLParser",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("initWithData:", init_with_data),
        ("initWithContentsOfURL:", init_with_url),
        ("setDelegate:", set_delegate),
        ("delegate", delegate),
        ("setShouldProcessNamespaces:", set_namespaces),
        ("shouldProcessNamespaces", namespaces),
        ("setShouldReportNamespacePrefixes:", set_flag),
        ("setShouldResolveExternalEntities:", set_flag),
        ("parse", parse),
        ("abortParsing", abort_parsing),
        ("parserError", parser_error),
        ("lineNumber", line_number),
        ("columnNumber", column_number),
        ("dealloc", dealloc),
    ],
}];

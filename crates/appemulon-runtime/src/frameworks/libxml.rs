use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;

pub mod sax;

pub const ELEMENT: u32 = 1;
pub const ATTRIBUTE: u32 = 2;
pub const TEXT: u32 = 3;
pub const CDATA: u32 = 4;
pub const PI: u32 = 7;
pub const COMMENT: u32 = 8;
pub const DOCUMENT: u32 = 9;
const NAMESPACE_DECL: u32 = 18;

pub const N_TYPE: u32 = 4;
pub const N_NAME: u32 = 8;
pub const N_CHILDREN: u32 = 12;
pub const N_LAST: u32 = 16;
pub const N_PARENT: u32 = 20;
pub const N_NEXT: u32 = 24;
pub const N_PREV: u32 = 28;
pub const N_DOC: u32 = 32;
pub const N_NS: u32 = 36;
pub const N_CONTENT: u32 = 40;
pub const N_PROPERTIES: u32 = 44;
pub const N_NSDEF: u32 = 48;
const NODE_SIZE: u32 = 60;
const ATTR_SIZE: u32 = 48;
const D_OLDNS: u32 = 52;
const D_VERSION: u32 = 56;
const D_ENCODING: u32 = 60;
const D_URL: u32 = 72;
const D_PARSEFLAGS: u32 = 88;
const DOC_SIZE: u32 = 96;
pub const NS_NEXT: u32 = 0;
pub const NS_HREF: u32 = 8;
pub const NS_PREFIX: u32 = 12;
const NS_SIZE: u32 = 24;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(with = "crate::savestate::static_keys")]
    statics: HashMap<&'static str, GuestPtr>,
    error: GuestPtr,
    has_error: bool,
    outputs: HashMap<GuestPtr, Vec<u8>>,
    free_cell: GuestPtr,
    readers: HashMap<GuestPtr, TextReader>,
    #[serde(default)]
    html_ctxts: HashMap<GuestPtr, (Vec<u8>, u32)>,
    #[serde(default)]
    saves: HashMap<GuestPtr, SaveCtx>,
    #[serde(default)]
    schema_parsers: HashMap<GuestPtr, Vec<u8>>,
    #[serde(default)]
    schemas: HashMap<GuestPtr, GuestPtr>,
    #[serde(default)]
    schema_valids: HashMap<GuestPtr, GuestPtr>,
    #[serde(default)]
    line_numbers: i32,
    #[serde(default)]
    generic_handler: (GuestPtr, GuestPtr),
    #[serde(default)]
    structured_handler: (GuestPtr, GuestPtr),
    #[serde(default)]
    format_cell: GuestPtr,
    #[serde(default)]
    drop_blanks: bool,
    #[serde(default)]
    no_empty_cell: GuestPtr,
    #[serde(default)]
    schema_handlers: HashMap<GuestPtr, (GuestPtr, GuestPtr)>,
    #[serde(default)]
    push: HashMap<GuestPtr, sax::PushCtxt>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SaveCtx {
    buffer: GuestPtr,
    fd: i32,
    options: u32,
    written: i32,
    failed: bool,
}

pub const HTML_DOCUMENT: u32 = 13;

const R_ELEMENT: u32 = 1;
const R_TEXT: u32 = 3;
const R_CDATA: u32 = 4;
const R_PI: u32 = 7;
const R_COMMENT: u32 = 8;
const R_DOCTYPE: u32 = 10;
const R_SIGNIFICANT_WHITESPACE: u32 = 14;
const R_END_ELEMENT: u32 = 15;

#[derive(serde::Serialize, serde::Deserialize)]
struct ReaderNode {
    kind: u32,
    name: String,
    value: Option<String>,
    depth: i32,
    empty: bool,
    attrs: Vec<(String, String)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TextReader {
    nodes: Vec<ReaderNode>,
    pos: Option<usize>,
    error: Option<(String, i32)>,
    strings: HashMap<String, GuestPtr>,
}

pub fn rd(m: &Machine, p: GuestPtr, off: u32) -> u32 {
    m.mem().read_u32(p + off)
}

fn wr(m: &mut Machine, p: GuestPtr, off: u32, v: u32) {
    m.mem_mut().write_u32(p + off, v);
}

pub fn rstr(m: &Machine, p: GuestPtr) -> Option<String> {
    if p == 0 {
        None
    } else {
        Some(String::from_utf8_lossy(m.mem().cstr_bytes(p)).into_owned())
    }
}

fn gstr(m: &mut Machine, s: &str) -> GuestPtr {
    let p = m.heap.alloc(s.len() as u32 + 1);
    m.mem_mut().write_bytes(p, s.as_bytes());
    m.mem_mut().write_u8(p + s.len() as u32, 0);
    p
}

fn opt_gstr(m: &mut Machine, s: Option<&str>) -> GuestPtr {
    match s {
        Some(s) => gstr(m, s),
        None => 0,
    }
}

fn static_name(m: &mut Machine, s: &'static str) -> GuestPtr {
    if let Some(p) = m.fw.libxml.statics.get(s) {
        return *p;
    }
    let p = m.alloc_static_cstr(s);
    m.fw.libxml.statics.insert(s, p);
    p
}

fn free_str(m: &mut Machine, p: GuestPtr) {
    if p != 0 && !m.fw.libxml.statics.values().any(|s| *s == p) {
        m.heap.free(p);
    }
}

pub fn node_type(m: &Machine, n: GuestPtr) -> u32 {
    rd(m, n, N_TYPE)
}

pub fn node_name(m: &Machine, n: GuestPtr) -> String {
    rstr(m, rd(m, n, N_NAME)).unwrap_or_default()
}

pub fn children(m: &Machine, n: GuestPtr) -> Vec<GuestPtr> {
    let mut out = Vec::new();
    let mut c = rd(m, n, N_CHILDREN);
    while c != 0 {
        out.push(c);
        c = rd(m, c, N_NEXT);
    }
    out
}

pub fn attributes(m: &Machine, n: GuestPtr) -> Vec<GuestPtr> {
    if node_type(m, n) != ELEMENT {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut a = rd(m, n, N_PROPERTIES);
    while a != 0 {
        out.push(a);
        a = rd(m, a, N_NEXT);
    }
    out
}

fn ns_list(m: &Machine, mut ns: GuestPtr) -> Vec<GuestPtr> {
    let mut out = Vec::new();
    while ns != 0 {
        out.push(ns);
        ns = rd(m, ns, NS_NEXT);
    }
    out
}

fn new_node(m: &mut Machine, kind: u32, name: GuestPtr, content: Option<&str>) -> GuestPtr {
    let n = m.heap.alloc(NODE_SIZE);
    m.mem_mut().fill(n, 0, NODE_SIZE);
    wr(m, n, N_TYPE, kind);
    wr(m, n, N_NAME, name);
    let c = opt_gstr(m, content);
    wr(m, n, N_CONTENT, c);
    n
}

fn new_text(m: &mut Machine, s: &str) -> GuestPtr {
    let name = static_name(m, "text");
    new_node(m, TEXT, name, Some(s))
}

fn new_ns_struct(m: &mut Machine, href: Option<&str>, prefix: Option<&str>) -> GuestPtr {
    let ns = m.heap.alloc(NS_SIZE);
    m.mem_mut().fill(ns, 0, NS_SIZE);
    wr(m, ns, 4, NAMESPACE_DECL);
    let h = opt_gstr(m, href);
    let p = opt_gstr(m, prefix);
    wr(m, ns, NS_HREF, h);
    wr(m, ns, NS_PREFIX, p);
    ns
}

fn append_child_raw(m: &mut Machine, parent: GuestPtr, child: GuestPtr) {
    let last = rd(m, parent, N_LAST);
    wr(m, child, N_PARENT, parent);
    wr(m, child, N_PREV, last);
    wr(m, child, N_NEXT, 0);
    if last == 0 {
        wr(m, parent, N_CHILDREN, child);
    } else {
        wr(m, last, N_NEXT, child);
    }
    wr(m, parent, N_LAST, child);
}

fn new_attr(m: &mut Machine, node: GuestPtr, ns: GuestPtr, name: &str, value: Option<&str>) -> GuestPtr {
    let a = m.heap.alloc(ATTR_SIZE);
    m.mem_mut().fill(a, 0, ATTR_SIZE);
    wr(m, a, N_TYPE, ATTRIBUTE);
    let nm = gstr(m, name);
    wr(m, a, N_NAME, nm);
    wr(m, a, N_NS, ns);
    if let Some(v) = value {
        let t = new_text(m, v);
        append_child_raw(m, a, t);
    }
    if node != 0 {
        let doc = rd(m, node, N_DOC);
        wr(m, a, N_DOC, doc);
        set_tree_doc(m, a, doc);
        wr(m, a, N_PARENT, node);
        let mut last = rd(m, node, N_PROPERTIES);
        if last == 0 {
            wr(m, node, N_PROPERTIES, a);
        } else {
            while rd(m, last, N_NEXT) != 0 {
                last = rd(m, last, N_NEXT);
            }
            wr(m, last, N_NEXT, a);
            wr(m, a, N_PREV, last);
        }
    }
    a
}

pub fn ns_href(m: &Machine, ns: GuestPtr) -> Option<String> {
    if ns == 0 { None } else { rstr(m, rd(m, ns, NS_HREF)) }
}

pub fn ns_prefix(m: &Machine, ns: GuestPtr) -> Option<String> {
    if ns == 0 { None } else { rstr(m, rd(m, ns, NS_PREFIX)) }
}

fn xml_ns(m: &mut Machine, doc: GuestPtr) -> GuestPtr {
    if doc != 0 {
        let old = rd(m, doc, D_OLDNS);
        if old != 0 {
            return old;
        }
    }
    let ns = new_ns_struct(m, Some("http://www.w3.org/XML/1998/namespace"), Some("xml"));
    if doc != 0 {
        wr(m, doc, D_OLDNS, ns);
    }
    ns
}

pub fn search_ns(m: &mut Machine, doc: GuestPtr, node: GuestPtr, prefix: Option<&str>) -> GuestPtr {
    if prefix == Some("xml") {
        return xml_ns(m, doc);
    }
    let mut n = node;
    while n != 0 {
        let t = node_type(m, n);
        if t == ELEMENT {
            for ns in ns_list(m, rd(m, n, N_NSDEF)) {
                if ns_prefix(m, ns).as_deref() == prefix && (prefix.is_some() || rd(m, ns, NS_HREF) != 0) {
                    return ns;
                }
            }
        }
        if t != ELEMENT && t != ATTRIBUTE && n != node {
            break;
        }
        n = rd(m, n, N_PARENT);
    }
    0
}

fn search_ns_by_href(m: &mut Machine, doc: GuestPtr, node: GuestPtr, href: &str) -> GuestPtr {
    if href == "http://www.w3.org/XML/1998/namespace" {
        return xml_ns(m, doc);
    }
    let mut n = node;
    while n != 0 {
        if node_type(m, n) == ELEMENT {
            for ns in ns_list(m, rd(m, n, N_NSDEF)) {
                if ns_href(m, ns).as_deref() == Some(href) {
                    let prefix = ns_prefix(m, ns);
                    if search_ns(m, doc, node, prefix.as_deref()) == ns {
                        return ns;
                    }
                }
            }
        }
        n = rd(m, n, N_PARENT);
    }
    0
}

pub fn set_tree_doc(m: &mut Machine, n: GuestPtr, doc: GuestPtr) {
    if n == 0 {
        return;
    }
    wr(m, n, N_DOC, doc);
    if node_type(m, n) == ELEMENT {
        for a in attributes(m, n) {
            set_tree_doc(m, a, doc);
        }
    }
    for c in children(m, n) {
        set_tree_doc(m, c, doc);
    }
}

pub fn free_ns(m: &mut Machine, ns: GuestPtr) {
    let h = rd(m, ns, NS_HREF);
    let p = rd(m, ns, NS_PREFIX);
    free_str(m, h);
    free_str(m, p);
    m.heap.free(ns);
}

pub fn free_node(m: &mut Machine, n: GuestPtr) {
    if n == 0 {
        return;
    }
    let t = node_type(m, n);
    for c in children(m, n) {
        free_node(m, c);
    }
    if t == ELEMENT {
        for a in attributes(m, n) {
            free_node(m, a);
        }
        for ns in ns_list(m, rd(m, n, N_NSDEF)) {
            free_ns(m, ns);
        }
    }
    if t == DOCUMENT || t == HTML_DOCUMENT {
        let old = rd(m, n, D_OLDNS);
        if old != 0 {
            free_ns(m, old);
        }
        for off in [D_VERSION, D_ENCODING, D_URL, N_NAME] {
            let p = rd(m, n, off);
            free_str(m, p);
        }
        m.heap.free(n);
        return;
    }
    let name = rd(m, n, N_NAME);
    free_str(m, name);
    if t != ATTRIBUTE {
        let c = rd(m, n, N_CONTENT);
        free_str(m, c);
    }
    m.heap.free(n);
}

pub fn unlink(m: &mut Machine, n: GuestPtr) {
    let parent = rd(m, n, N_PARENT);
    let prev = rd(m, n, N_PREV);
    let next = rd(m, n, N_NEXT);
    if node_type(m, n) == ATTRIBUTE {
        if parent != 0 && rd(m, parent, N_PROPERTIES) == n {
            wr(m, parent, N_PROPERTIES, next);
        }
    } else if parent != 0 {
        if rd(m, parent, N_CHILDREN) == n {
            wr(m, parent, N_CHILDREN, next);
        }
        if rd(m, parent, N_LAST) == n {
            wr(m, parent, N_LAST, prev);
        }
    }
    if prev != 0 {
        wr(m, prev, N_NEXT, next);
    }
    if next != 0 {
        wr(m, next, N_PREV, prev);
    }
    wr(m, n, N_PARENT, 0);
    wr(m, n, N_PREV, 0);
    wr(m, n, N_NEXT, 0);
}

pub fn string_value(m: &Machine, n: GuestPtr) -> String {
    match node_type(m, n) {
        TEXT | CDATA | COMMENT | PI => rstr(m, rd(m, n, N_CONTENT)).unwrap_or_default(),
        _ => {
            let mut out = String::new();
            collect_text(m, n, &mut out);
            out
        }
    }
}

fn collect_text(m: &Machine, n: GuestPtr, out: &mut String) {
    for c in children(m, n) {
        match node_type(m, c) {
            TEXT | CDATA => out.push_str(&rstr(m, rd(m, c, N_CONTENT)).unwrap_or_default()),
            ELEMENT => collect_text(m, c, out),
            _ => {}
        }
    }
}

enum PNode {
    Elem(String, Vec<(String, String)>, Vec<PNode>),
    Text(String),
    CData(String),
    Comment(String),
    Pi(String, String),
}

struct Parsed {
    version: Option<String>,
    encoding: Option<String>,
    top: Vec<PNode>,
}

fn parse_xml(bytes: &[u8], nocdata: bool) -> Result<Parsed, (String, i32)> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut stack: Vec<(String, Vec<(String, String)>, Vec<PNode>)> = Vec::new();
    let mut top: Vec<PNode> = Vec::new();
    let mut version = None;
    let mut encoding = None;
    let mut seen_root = false;
    let attrs_of = |e: &quick_xml::events::BytesStart| -> Result<Vec<(String, String)>, (String, i32)> {
        let mut v = Vec::new();
        for a in e.attributes() {
            let a = a.map_err(|err| (err.to_string(), 65))?;
            let val = a.unescape_value().map_err(|err| (err.to_string(), 68))?.into_owned();
            v.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), val));
        }
        Ok(v)
    };
    loop {
        let ev = reader.read_event_into(&mut buf).map_err(|e| (e.to_string(), 1))?;
        let push = |stack: &mut Vec<(String, Vec<(String, String)>, Vec<PNode>)>, top: &mut Vec<PNode>, n: PNode| match stack.last_mut() {
            Some(s) => s.2.push(n),
            None => top.push(n),
        };
        match ev {
            Event::Decl(d) => {
                version = d.version().ok().map(|v| String::from_utf8_lossy(&v).into_owned());
                encoding = d.encoding().and_then(|e| e.ok()).map(|e| String::from_utf8_lossy(&e).into_owned());
            }
            Event::Start(e) => {
                if stack.is_empty() && seen_root {
                    return Err(("Extra content at the end of the document".into(), 5));
                }
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let attrs = attrs_of(&e)?;
                stack.push((name, attrs, Vec::new()));
                seen_root = true;
            }
            Event::Empty(e) => {
                if stack.is_empty() && seen_root {
                    return Err(("Extra content at the end of the document".into(), 5));
                }
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let attrs = attrs_of(&e)?;
                push(&mut stack, &mut top, PNode::Elem(name, attrs, Vec::new()));
                seen_root = true;
            }
            Event::End(_) => {
                let Some((name, attrs, kids)) = stack.pop() else {
                    return Err(("Unexpected end tag".into(), 76));
                };
                push(&mut stack, &mut top, PNode::Elem(name, attrs, kids));
            }
            Event::Text(t) => {
                if stack.is_empty() {
                    if t.iter().any(|b| !b.is_ascii_whitespace()) {
                        return Err((if seen_root { "Extra content at the end of the document" } else { "Start tag expected, '<' not found" }.into(), 4));
                    }
                } else {
                    let s = t.unescape().map_err(|e| (e.to_string(), 26))?.into_owned();
                    match stack.last_mut().and_then(|s| s.2.last_mut()) {
                        Some(PNode::Text(prev)) => prev.push_str(&s),
                        _ => push(&mut stack, &mut top, PNode::Text(s)),
                    }
                }
            }
            Event::CData(c) => {
                let s = String::from_utf8_lossy(&c.into_inner()).into_owned();
                if nocdata {
                    match stack.last_mut().and_then(|s| s.2.last_mut()) {
                        Some(PNode::Text(prev)) => prev.push_str(&s),
                        _ => push(&mut stack, &mut top, PNode::Text(s)),
                    }
                } else {
                    push(&mut stack, &mut top, PNode::CData(s));
                }
            }
            Event::Comment(c) => push(&mut stack, &mut top, PNode::Comment(String::from_utf8_lossy(&c).into_owned())),
            Event::PI(p) => {
                let s = String::from_utf8_lossy(&p).into_owned();
                let (target, rest) = s.split_once(char::is_whitespace).map(|(a, b)| (a.to_string(), b.trim_start().to_string())).unwrap_or((s.clone(), String::new()));
                push(&mut stack, &mut top, PNode::Pi(target, rest));
            }
            Event::DocType(_) => {}
            Event::Eof => {
                if !stack.is_empty() {
                    return Err(("Premature end of data".into(), 77));
                }
                if !seen_root {
                    return Err(("Document is empty".into(), 4));
                }
                return Ok(Parsed { version, encoding, top });
            }
        }
        buf.clear();
    }
}

fn reader_nodes(bytes: &[u8], options: u32) -> (Vec<ReaderNode>, Option<(String, i32)>) {
    let noblanks = options & (1 << 8) != 0;
    let nocdata = options & (1 << 14) != 0;
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut nodes: Vec<ReaderNode> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut seen_root = false;
    let attrs_of = |e: &quick_xml::events::BytesStart| -> Result<Vec<(String, String)>, (String, i32)> {
        let mut v = Vec::new();
        for a in e.attributes() {
            let a = a.map_err(|err| (err.to_string(), 65))?;
            let val = a.unescape_value().map_err(|err| (err.to_string(), 68))?.into_owned();
            v.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), val));
        }
        Ok(v)
    };
    let node = |kind: u32, name: &str, value: Option<String>, depth: usize| ReaderNode { kind, name: name.to_string(), value, depth: depth as i32, empty: false, attrs: Vec::new() };
    loop {
        let ev = match reader.read_event_into(&mut buf) {
            Ok(ev) => ev,
            Err(e) => return (nodes, Some((e.to_string(), 1))),
        };
        match ev {
            Event::Decl(_) => {}
            Event::Start(e) | Event::Empty(e) if open.is_empty() && seen_root => {
                let _ = e;
                return (nodes, Some(("Extra content at the end of the document".into(), 5)));
            }
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let attrs = match attrs_of(&e) {
                    Ok(a) => a,
                    Err(err) => return (nodes, Some(err)),
                };
                nodes.push(ReaderNode { kind: R_ELEMENT, name: name.clone(), value: None, depth: open.len() as i32, empty: false, attrs });
                open.push(name);
                seen_root = true;
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let attrs = match attrs_of(&e) {
                    Ok(a) => a,
                    Err(err) => return (nodes, Some(err)),
                };
                nodes.push(ReaderNode { kind: R_ELEMENT, name, value: None, depth: open.len() as i32, empty: true, attrs });
                seen_root = true;
            }
            Event::End(_) => {
                let Some(name) = open.pop() else {
                    return (nodes, Some(("Unexpected end tag".into(), 76)));
                };
                nodes.push(node(R_END_ELEMENT, &name, None, open.len()));
            }
            Event::Text(t) => {
                let blank = t.iter().all(|b| b.is_ascii_whitespace());
                if open.is_empty() {
                    if !blank {
                        let msg = if seen_root { "Extra content at the end of the document" } else { "Start tag expected, '<' not found" };
                        return (nodes, Some((msg.into(), 4)));
                    }
                } else if !(blank && noblanks) {
                    let s = match t.unescape() {
                        Ok(s) => s.into_owned(),
                        Err(e) => return (nodes, Some((e.to_string(), 26))),
                    };
                    let kind = if blank { R_SIGNIFICANT_WHITESPACE } else { R_TEXT };
                    match nodes.last_mut() {
                        Some(prev) if (prev.kind == R_TEXT || prev.kind == R_SIGNIFICANT_WHITESPACE) && prev.depth == open.len() as i32 => {
                            prev.value.get_or_insert_with(String::new).push_str(&s);
                            if kind == R_TEXT {
                                prev.kind = R_TEXT;
                            }
                        }
                        _ => nodes.push(node(kind, "#text", Some(s), open.len())),
                    }
                }
            }
            Event::CData(c) => {
                let s = String::from_utf8_lossy(&c.into_inner()).into_owned();
                if nocdata {
                    nodes.push(node(R_TEXT, "#text", Some(s), open.len()));
                } else {
                    nodes.push(node(R_CDATA, "#cdata-section", Some(s), open.len()));
                }
            }
            Event::Comment(c) => nodes.push(node(R_COMMENT, "#comment", Some(String::from_utf8_lossy(&c).into_owned()), open.len())),
            Event::PI(p) => {
                let s = String::from_utf8_lossy(&p).into_owned();
                let (target, rest) = s.split_once(char::is_whitespace).map(|(a, b)| (a.to_string(), b.trim_start().to_string())).unwrap_or((s.clone(), String::new()));
                nodes.push(node(R_PI, &target, Some(rest), open.len()));
            }
            Event::DocType(d) => {
                let s = String::from_utf8_lossy(&d).into_owned();
                let name = s.split_whitespace().next().unwrap_or("").to_string();
                nodes.push(node(R_DOCTYPE, &name, None, 0));
            }
            Event::Eof => {
                if !open.is_empty() {
                    return (nodes, Some(("Premature end of data".into(), 77)));
                }
                if !seen_root {
                    return (nodes, Some(("Document is empty".into(), 4)));
                }
                return (nodes, None);
            }
        }
        buf.clear();
    }
}

fn new_reader(m: &mut Machine, bytes: &[u8], options: u32) -> GuestPtr {
    let (nodes, error) = reader_nodes(bytes, options);
    let h = m.heap.alloc(4);
    m.mem_mut().write_u32(h, 0);
    m.fw.libxml.readers.insert(h, TextReader { nodes, pos: None, error, strings: HashMap::new() });
    h
}

fn reader_for_memory(m: &mut Machine) {
    let (buf, size, _url, _enc, options): (GuestPtr, i32, GuestPtr, GuestPtr, u32) = m.args();
    if buf == 0 || size < 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().bytes(buf, size as u32).to_vec();
    let r = new_reader(m, &bytes, options);
    m.ret_u32(r);
}

fn read_path(m: &mut Machine, p: GuestPtr) -> Option<Vec<u8>> {
    let path = rstr(m, p)?;
    let path = path.strip_prefix("file://").unwrap_or(&path).to_string();
    m.fs.resolve(&path).and_then(|h| std::fs::read(h.host).ok())
}

fn reader_for_file(m: &mut Machine) {
    let (file, _enc, options): (GuestPtr, GuestPtr, u32) = m.args();
    let Some(bytes) = read_path(m, file) else {
        let name = rstr(m, file).unwrap_or_default();
        set_error(m, 1549, &format!("failed to load external entity \"{name}\""));
        m.ret_u32(0);
        return;
    };
    let r = new_reader(m, &bytes, options);
    m.ret_u32(r);
}

fn reader_of(m: &mut Machine, r: GuestPtr) -> &mut TextReader {
    if !m.fw.libxml.readers.contains_key(&r) {
        m.crash(&format!("xmlTextReader function called on an invalid reader {r:#x}"));
    }
    m.fw.libxml.readers.get_mut(&r).expect("reader")
}

fn current(m: &mut Machine, r: GuestPtr) -> Option<&ReaderNode> {
    let rd = reader_of(m, r);
    rd.pos.and_then(|i| rd.nodes.get(i))
}

fn free_text_reader(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    if r == 0 {
        return;
    }
    let Some(rd) = m.fw.libxml.readers.remove(&r) else {
        m.crash(&format!("xmlFreeTextReader called on an invalid reader {r:#x}"));
    };
    for p in rd.strings.into_values() {
        m.heap.free(p);
    }
    m.heap.free(r);
}

fn reader_read(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let rd = reader_of(m, r);
    let next = rd.pos.map(|i| i + 1).unwrap_or(0);
    if next < rd.nodes.len() {
        rd.pos = Some(next);
        m.ret_i32(1);
        return;
    }
    rd.pos = Some(rd.nodes.len());
    match rd.error.take() {
        Some((msg, code)) => {
            set_error(m, code, &msg);
            m.ret_i32(-1);
        }
        None => m.ret_i32(0),
    }
}

fn reader_node_type(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let v = current(m, r).map(|n| n.kind as i32).unwrap_or(0);
    m.ret_i32(v);
}

fn interned(m: &mut Machine, r: GuestPtr, s: &str) -> GuestPtr {
    if let Some(p) = reader_of(m, r).strings.get(s) {
        return *p;
    }
    let p = gstr(m, s);
    reader_of(m, r).strings.insert(s.to_string(), p);
    p
}

fn reader_const_name(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let Some(name) = current(m, r).map(|n| n.name.clone()) else {
        m.ret_u32(0);
        return;
    };
    let p = interned(m, r, &name);
    m.ret_u32(p);
}

fn reader_name(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let name = current(m, r).map(|n| n.name.clone());
    let p = opt_gstr(m, name.as_deref());
    m.ret_u32(p);
}

fn reader_const_value(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let Some(v) = current(m, r).and_then(|n| n.value.clone()) else {
        m.ret_u32(0);
        return;
    };
    let p = interned(m, r, &v);
    m.ret_u32(p);
}

fn reader_value(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let v = current(m, r).and_then(|n| n.value.clone());
    let p = opt_gstr(m, v.as_deref());
    m.ret_u32(p);
}

fn reader_has_value(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let v = current(m, r).map(|n| n.value.is_some() as i32).unwrap_or(0);
    m.ret_i32(v);
}

fn reader_is_empty(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let v = current(m, r).map(|n| (n.kind == R_ELEMENT && n.empty) as i32).unwrap_or(-1);
    m.ret_i32(v);
}

fn reader_depth(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let v = current(m, r).map(|n| n.depth).unwrap_or(-1);
    m.ret_i32(v);
}

fn reader_attribute_count(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let v = current(m, r).map(|n| if n.kind == R_ELEMENT { n.attrs.len() as i32 } else { 0 }).unwrap_or(-1);
    m.ret_i32(v);
}

fn reader_get_attribute(m: &mut Machine) {
    let (r, name): (GuestPtr, GuestPtr) = m.args();
    let want = rstr(m, name);
    let v = match (current(m, r), want) {
        (Some(n), Some(w)) if n.kind == R_ELEMENT => n.attrs.iter().find(|(k, _)| *k == w).map(|(_, v)| v.clone()),
        _ => None,
    };
    let p = opt_gstr(m, v.as_deref());
    m.ret_u32(p);
}

fn reader_close(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let rd = reader_of(m, r);
    rd.pos = Some(rd.nodes.len());
    rd.error = None;
    m.ret_i32(0);
}

fn read_file(m: &mut Machine) {
    let (file, _enc, options): (GuestPtr, GuestPtr, u32) = m.args();
    let Some(bytes) = read_path(m, file) else {
        let name = rstr(m, file).unwrap_or_default();
        set_error(m, 1549, &format!("failed to load external entity \"{name}\""));
        m.ret_u32(0);
        return;
    };
    let url = rstr(m, file);
    let r = parse_to_doc(m, &bytes, url, options);
    m.ret_u32(r);
}

fn prop_value(m: &mut Machine, n: GuestPtr, name: GuestPtr, no_ns: bool) -> GuestPtr {
    let Some(want) = rstr(m, name) else {
        return 0;
    };
    if n == 0 || node_type(m, n) != ELEMENT {
        return 0;
    }
    let found = attributes(m, n).into_iter().find(|a| node_name(m, *a) == want && (!no_ns || rd(m, *a, N_NS) == 0));
    match found {
        Some(a) => {
            let v = string_value(m, a);
            gstr(m, &v)
        }
        None => 0,
    }
}

fn get_prop(m: &mut Machine) {
    let (n, name): (GuestPtr, GuestPtr) = m.args();
    let r = prop_value(m, n, name, false);
    m.ret_u32(r);
}

fn get_no_ns_prop(m: &mut Machine) {
    let (n, name): (GuestPtr, GuestPtr) = m.args();
    let r = prop_value(m, n, name, true);
    m.ret_u32(r);
}

fn split_qname(q: &str) -> (Option<&str>, &str) {
    match q.split_once(':') {
        Some((p, l)) if !p.is_empty() && !l.is_empty() => (Some(p), l),
        _ => (None, q),
    }
}

fn build(m: &mut Machine, doc: GuestPtr, parent: GuestPtr, p: &PNode, noblanks: bool) {
    let n = match p {
        PNode::Text(s) => {
            if noblanks && s.chars().all(|c| c.is_ascii_whitespace()) && node_type(m, parent) == ELEMENT {
                return;
            }
            new_text(m, s)
        }
        PNode::CData(s) => {
            let name = static_name(m, "cdata");
            new_node(m, CDATA, name, Some(s))
        }
        PNode::Comment(s) => {
            let name = static_name(m, "comment");
            new_node(m, COMMENT, name, Some(s))
        }
        PNode::Pi(t, c) => {
            let name = gstr(m, t);
            new_node(m, PI, name, if c.is_empty() { None } else { Some(c) })
        }
        PNode::Elem(qname, attrs, kids) => {
            let el = new_node(m, ELEMENT, 0, None);
            wr(m, el, N_DOC, doc);
            append_child_raw(m, parent, el);
            let mut last_ns = 0;
            for (k, v) in attrs {
                let decl = if k == "xmlns" { Some(None) } else { k.strip_prefix("xmlns:").map(Some) };
                if let Some(prefix) = decl {
                    let ns = new_ns_struct(m, Some(v), prefix);
                    if last_ns == 0 {
                        wr(m, el, N_NSDEF, ns);
                    } else {
                        wr(m, last_ns, NS_NEXT, ns);
                    }
                    last_ns = ns;
                }
            }
            let (prefix, local) = split_qname(qname);
            let ns = search_ns(m, doc, el, prefix);
            let stored = if prefix.is_some() && ns == 0 { qname.as_str() } else { local };
            let nm = gstr(m, stored);
            wr(m, el, N_NAME, nm);
            wr(m, el, N_NS, ns);
            for (k, v) in attrs {
                if k == "xmlns" || k.starts_with("xmlns:") {
                    continue;
                }
                let (prefix, local) = split_qname(k);
                let ans = if prefix.is_some() { search_ns(m, doc, el, prefix) } else { 0 };
                let stored = if prefix.is_some() && ans == 0 { k.as_str() } else { local };
                new_attr(m, el, ans, stored, Some(v));
            }
            for k in kids {
                build(m, doc, el, k, noblanks);
            }
            return;
        }
    };
    wr(m, n, N_DOC, doc);
    append_child_raw(m, parent, n);
}

fn new_doc(m: &mut Machine, version: Option<&str>) -> GuestPtr {
    let d = m.heap.alloc(DOC_SIZE);
    m.mem_mut().fill(d, 0, DOC_SIZE);
    wr(m, d, N_TYPE, DOCUMENT);
    wr(m, d, N_DOC, d);
    let v = gstr(m, version.unwrap_or("1.0"));
    wr(m, d, D_VERSION, v);
    wr(m, d, 40, u32::MAX);
    wr(m, d, 76, 1);
    d
}

fn set_error(m: &mut Machine, code: i32, msg: &str) {
    let p = record_error(m, code, msg);
    let (sh, sctx) = m.fw.libxml.structured_handler;
    if sh != 0 {
        let e = m.fw.libxml.error;
        m.call_guest(sh, &[sctx, e]);
        return;
    }
    let (gh, gctx) = m.fw.libxml.generic_handler;
    if gh != 0 {
        call_with_format(m, gh, gctx, p);
        return;
    }
    crate::libc::write_stderr(format!("Entity: line 1: parser error : {msg}\n").as_bytes());
}

fn call_with_format(m: &mut Machine, f: GuestPtr, ctx: GuestPtr, text: GuestPtr) {
    if m.fw.libxml.format_cell == 0 {
        m.fw.libxml.format_cell = m.alloc_static_cstr("%s");
    }
    let fmt = m.fw.libxml.format_cell;
    m.call_guest(f, &[ctx, fmt, text]);
}

fn record_error(m: &mut Machine, code: i32, msg: &str) -> GuestPtr {
    if m.fw.libxml.error == 0 {
        let e = m.alloc_static(52);
        m.fw.libxml.error = e;
    }
    let e = m.fw.libxml.error;
    let old = rd(m, e, 8);
    if old != 0 {
        m.heap.free(old);
    }
    m.mem_mut().fill(e, 0, 52);
    let text = format!("{msg}\n");
    let p = gstr(m, &text);
    wr(m, e, 0, 1);
    wr(m, e, 4, code as u32);
    wr(m, e, 8, p);
    wr(m, e, 12, 3);
    wr(m, e, 20, 1);
    m.fw.libxml.has_error = true;
    p
}

fn schema_error(m: &mut Machine, c: GuestPtr, code: i32, msg: &str) {
    match m.fw.libxml.schema_handlers.get(&c).copied() {
        Some((f, ctx)) if f != 0 => {
            let p = record_error(m, code, msg);
            call_with_format(m, f, ctx, p);
        }
        _ => set_error(m, code, msg),
    }
}

fn schema_set_errors(m: &mut Machine) {
    let (c, err, _warn, ctx): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if c != 0 {
        m.fw.libxml.schema_handlers.insert(c, (err, ctx));
    }
}

fn keep_blanks_default(m: &mut Machine) {
    let (v,): (i32,) = m.args();
    let old = !m.fw.libxml.drop_blanks as i32;
    m.fw.libxml.drop_blanks = v == 0;
    m.ret_i32(old);
}

fn legacy_options(m: &Machine) -> u32 {
    if m.fw.libxml.drop_blanks { 1 << 8 } else { 0 }
}

fn no_empty_tags_cell(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.fw.libxml.no_empty_cell = p;
    p
}

fn no_empty_tags(m: &Machine) -> bool {
    let c = m.fw.libxml.no_empty_cell;
    c != 0 && m.mem().read_u32(c) != 0
}

fn set_generic_error_func(m: &mut Machine) {
    let (ctx, handler): (GuestPtr, GuestPtr) = m.args();
    m.fw.libxml.generic_handler = (handler, ctx);
}

fn init_generic_error_default_func(m: &mut Machine) {
    let (handler,): (GuestPtr,) = m.args();
    let h = if handler == 0 { 0 } else { m.mem().read_u32(handler) };
    let ctx = m.fw.libxml.generic_handler.1;
    m.fw.libxml.generic_handler = (h, ctx);
}

fn set_structured_error_func(m: &mut Machine) {
    let (ctx, handler): (GuestPtr, GuestPtr) = m.args();
    m.fw.libxml.structured_handler = (handler, ctx);
}

fn parse_to_doc(m: &mut Machine, bytes: &[u8], url: Option<String>, options: u32) -> GuestPtr {
    match parse_xml(bytes, options & (1 << 14) != 0) {
        Ok(p) => {
            let doc = new_doc(m, p.version.as_deref());
            let enc = opt_gstr(m, p.encoding.as_deref());
            wr(m, doc, D_ENCODING, enc);
            let u = opt_gstr(m, url.as_deref());
            wr(m, doc, D_URL, u);
            wr(m, doc, D_PARSEFLAGS, options);
            for t in &p.top {
                build(m, doc, doc, t, options & (1 << 8) != 0);
            }
            doc
        }
        Err((msg, code)) => {
            set_error(m, code, &msg);
            0
        }
    }
}

fn read_memory(m: &mut Machine) {
    let (buf, size, url, _enc, options): (GuestPtr, i32, GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(buf, size.max(0) as u32).to_vec();
    let u = rstr(m, url);
    let r = parse_to_doc(m, &bytes, u, options);
    m.ret_u32(r);
}

fn parse_doc(m: &mut Machine) {
    let (cur,): (GuestPtr,) = m.args();
    if cur == 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().cstr_bytes(cur).to_vec();
    let options = legacy_options(m);
    let r = parse_to_doc(m, &bytes, None, options);
    m.ret_u32(r);
}

fn esc(s: &str, attr: bool) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' if attr => o.push_str("&quot;"),
            '\n' if attr => o.push_str("&#10;"),
            '\t' if attr => o.push_str("&#9;"),
            '\r' => o.push_str("&#13;"),
            _ => o.push(c),
        }
    }
    o
}

fn qualified(m: &Machine, n: GuestPtr) -> String {
    let name = node_name(m, n);
    match ns_prefix(m, rd(m, n, N_NS)) {
        Some(p) => format!("{p}:{name}"),
        None => name,
    }
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn serialize(m: &Machine, n: GuestPtr, level: usize, format: bool, out: &mut String) {
    match node_type(m, n) {
        ELEMENT => {
            let q = qualified(m, n);
            out.push('<');
            out.push_str(&q);
            for ns in ns_list(m, rd(m, n, N_NSDEF)) {
                let href = esc(&ns_href(m, ns).unwrap_or_default(), true);
                match ns_prefix(m, ns) {
                    Some(p) => out.push_str(&format!(" xmlns:{p}=\"{href}\"")),
                    None => out.push_str(&format!(" xmlns=\"{href}\"")),
                }
            }
            for a in attributes(m, n) {
                let v = string_value(m, a);
                out.push_str(&format!(" {}=\"{}\"", qualified(m, a), esc(&v, true)));
            }
            let kids = children(m, n);
            if kids.is_empty() {
                if no_empty_tags(m) {
                    out.push_str(&format!("></{q}>"));
                    return;
                }
                out.push_str("/>");
                return;
            }
            out.push('>');
            let fmt = format && kids.iter().all(|c| !matches!(node_type(m, *c), TEXT | CDATA | 5));
            if fmt {
                out.push('\n');
            }
            for c in kids {
                if fmt {
                    indent(out, level + 1);
                }
                serialize(m, c, level + 1, fmt, out);
                if fmt {
                    out.push('\n');
                }
            }
            if fmt {
                indent(out, level);
            }
            out.push_str(&format!("</{q}>"));
        }
        TEXT => out.push_str(&esc(&rstr(m, rd(m, n, N_CONTENT)).unwrap_or_default(), false)),
        CDATA => out.push_str(&format!("<![CDATA[{}]]>", rstr(m, rd(m, n, N_CONTENT)).unwrap_or_default())),
        COMMENT => out.push_str(&format!("<!--{}-->", rstr(m, rd(m, n, N_CONTENT)).unwrap_or_default())),
        PI => match rstr(m, rd(m, n, N_CONTENT)) {
            Some(c) => out.push_str(&format!("<?{} {c}?>", node_name(m, n))),
            None => out.push_str(&format!("<?{}?>", node_name(m, n))),
        },
        ATTRIBUTE => {
            let v = string_value(m, n);
            out.push_str(&format!(" {}=\"{}\"", qualified(m, n), esc(&v, true)));
        }
        DOCUMENT | HTML_DOCUMENT => serialize_doc(m, n, format, true, out),
        _ => {}
    }
}

fn serialize_doc(m: &Machine, d: GuestPtr, format: bool, decl: bool, out: &mut String) {
    let v = rstr(m, rd(m, d, D_VERSION)).unwrap_or_else(|| "1.0".into());
    if decl && node_type(m, d) == DOCUMENT {
        match rstr(m, rd(m, d, D_ENCODING)) {
            Some(e) => out.push_str(&format!("<?xml version=\"{v}\" encoding=\"{e}\"?>\n")),
            None => out.push_str(&format!("<?xml version=\"{v}\"?>\n")),
        }
    }
    for c in children(m, d) {
        serialize(m, c, 0, format, out);
        out.push('\n');
    }
}

fn check_serializable(m: &mut Machine, n: GuestPtr) {
    let t = node_type(m, n);
    if !matches!(t, ELEMENT | TEXT | CDATA | COMMENT | PI | ATTRIBUTE | DOCUMENT | HTML_DOCUMENT) {
        m.crash(&format!("libxml2 serialization of node type {t} is not implemented yet"));
    }
    if matches!(t, ELEMENT | DOCUMENT | HTML_DOCUMENT) {
        for c in children(m, n) {
            check_serializable(m, c);
        }
    }
}

fn doc_dump(m: &mut Machine, d: GuestPtr, mem: GuestPtr, size: GuestPtr, format: bool) {
    if d == 0 {
        if mem != 0 {
            wr(m, mem, 0, 0);
        }
        if size != 0 {
            wr(m, size, 0, 0);
        }
        return;
    }
    check_serializable(m, d);
    let mut out = String::new();
    serialize_doc(m, d, format, true, &mut out);
    let p = gstr(m, &out);
    if mem != 0 {
        wr(m, mem, 0, p);
    }
    if size != 0 {
        wr(m, size, 0, out.len() as u32);
    }
}

fn doc_dump_memory(m: &mut Machine) {
    let (d, mem, size): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    doc_dump(m, d, mem, size, false);
}

fn doc_dump_format_memory(m: &mut Machine) {
    let (d, mem, size, format): (GuestPtr, GuestPtr, GuestPtr, i32) = m.args();
    doc_dump(m, d, mem, size, format != 0);
}

fn buffer_append(m: &mut Machine, b: GuestPtr, s: &[u8]) {
    let content = rd(m, b, 0);
    let used = rd(m, b, 4);
    let size = rd(m, b, 8);
    let need = used + s.len() as u32 + 1;
    let content = if need > size {
        let ns = need.max(size * 2).max(64);
        let np = m.heap.alloc(ns);
        if content != 0 {
            m.mem_mut().copy_within(content, np, used);
            m.heap.free(content);
        }
        wr(m, b, 0, np);
        wr(m, b, 8, ns);
        np
    } else {
        content
    };
    m.mem_mut().write_bytes(content + used, s);
    m.mem_mut().write_u8(content + used + s.len() as u32, 0);
    wr(m, b, 4, used + s.len() as u32);
}

fn buffer_create(m: &mut Machine) {
    let b = m.heap.alloc(20);
    m.mem_mut().fill(b, 0, 20);
    let c = m.heap.alloc(64);
    m.mem_mut().write_u8(c, 0);
    wr(m, b, 0, c);
    wr(m, b, 8, 64);
    wr(m, b, 16, c);
    m.ret_u32(b);
}

fn buffer_free(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    if b == 0 {
        return;
    }
    let c = rd(m, b, 0);
    if c != 0 {
        m.heap.free(c);
    }
    m.heap.free(b);
}

fn buffer_content(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let r = if b == 0 { 0 } else { rd(m, b, 0) };
    m.ret_u32(r);
}

fn buffer_length(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let r = if b == 0 { 0 } else { rd(m, b, 4) };
    m.ret_u32(r);
}

fn node_dump(m: &mut Machine) {
    let (b, _doc, cur, level, format): (GuestPtr, GuestPtr, GuestPtr, i32, i32) = m.args();
    if b == 0 || cur == 0 {
        m.ret_i32(-1);
        return;
    }
    check_serializable(m, cur);
    let mut out = String::new();
    serialize(m, cur, level.max(0) as usize, format != 0, &mut out);
    buffer_append(m, b, out.as_bytes());
    m.ret_i32(out.len() as i32);
}

fn output_create_io(m: &mut Machine) {
    let (write, close, ctx, encoder): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if encoder != 0 {
        m.crash("xmlOutputBufferCreateIO with a character encoder is not implemented yet");
    }
    let o = m.heap.alloc(40);
    m.mem_mut().fill(o, 0, 40);
    wr(m, o, 0, ctx);
    wr(m, o, 4, write);
    wr(m, o, 8, close);
    m.fw.libxml.outputs.insert(o, Vec::new());
    m.ret_u32(o);
}

fn output_flush_inner(m: &mut Machine, o: GuestPtr) -> i32 {
    let Some(pending) = m.fw.libxml.outputs.get_mut(&o).map(std::mem::take) else {
        return -1;
    };
    if pending.is_empty() {
        return 0;
    }
    let write = rd(m, o, 4);
    let ctx = rd(m, o, 0);
    if write == 0 {
        return pending.len() as i32;
    }
    let buf = m.heap.alloc(pending.len() as u32);
    m.mem_mut().write_bytes(buf, &pending);
    let (r, _) = m.call_guest(write, &[ctx, buf, pending.len() as u32]);
    m.heap.free(buf);
    let r = r as i32;
    if r < 0 {
        wr(m, o, 28, 1);
        return r;
    }
    let written = rd(m, o, 24) as i32 + r;
    wr(m, o, 24, written as u32);
    r
}

fn output_flush(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    let r = output_flush_inner(m, o);
    m.ret_i32(r);
}

fn output_close(m: &mut Machine) {
    let (o,): (GuestPtr,) = m.args();
    if !m.fw.libxml.outputs.contains_key(&o) {
        m.ret_i32(-1);
        return;
    }
    let r = output_flush_inner(m, o);
    let close = rd(m, o, 8);
    let ctx = rd(m, o, 0);
    if close != 0 {
        m.call_guest(close, &[ctx]);
    }
    let written = rd(m, o, 24) as i32;
    let failed = rd(m, o, 28) != 0 || r < 0;
    m.fw.libxml.outputs.remove(&o);
    m.heap.free(o);
    m.ret_i32(if failed { -1 } else { written });
}

fn node_dump_output(m: &mut Machine) {
    let (o, _doc, cur, level, format, encoding): (GuestPtr, GuestPtr, GuestPtr, i32, i32, GuestPtr) = m.args();
    if let Some(e) = rstr(m, encoding) {
        if !e.eq_ignore_ascii_case("utf-8") && !e.eq_ignore_ascii_case("utf8") {
            m.crash(&format!("xmlNodeDumpOutput with encoding {e} is not implemented yet"));
        }
    }
    if cur == 0 {
        return;
    }
    check_serializable(m, cur);
    let mut out = String::new();
    serialize(m, cur, level.max(0) as usize, format != 0, &mut out);
    if let Some(p) = m.fw.libxml.outputs.get_mut(&o) {
        p.extend_from_slice(out.as_bytes());
    }
}

fn new_doc_fn(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    let s = rstr(m, v);
    let r = new_doc(m, s.as_deref());
    m.ret_u32(r);
}

fn new_node_fn(m: &mut Machine) {
    let (ns, name): (GuestPtr, GuestPtr) = m.args();
    let Some(n) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    let nm = gstr(m, &n);
    let node = new_node(m, ELEMENT, nm, None);
    wr(m, node, N_NS, ns);
    m.ret_u32(node);
}

fn new_text_fn(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    let s = rstr(m, c);
    let name = static_name(m, "text");
    let r = new_node(m, TEXT, name, s.as_deref());
    m.ret_u32(r);
}

fn new_comment(m: &mut Machine) {
    let (content,): (GuestPtr,) = m.args();
    let c = rstr(m, content);
    let name = static_name(m, "comment");
    let r = new_node(m, COMMENT, name, c.as_deref());
    m.ret_u32(r);
}

fn new_text_len(m: &mut Machine) {
    let (content, len): (GuestPtr, i32) = m.args();
    let s = if content == 0 { None } else { Some(String::from_utf8_lossy(m.mem().bytes(content, len.max(0) as u32)).into_owned()) };
    let name = static_name(m, "text");
    let r = new_node(m, TEXT, name, s.as_deref());
    m.ret_u32(r);
}

fn new_doc_node(m: &mut Machine) {
    let (doc, ns, name, content): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(n) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    let nm = gstr(m, &n);
    let node = new_node(m, ELEMENT, nm, None);
    wr(m, node, N_NS, ns);
    wr(m, node, N_DOC, doc);
    if let Some(c) = rstr(m, content) {
        let t = new_text(m, &c);
        wr(m, t, N_DOC, doc);
        append_child_raw(m, node, t);
    }
    m.ret_u32(node);
}

fn parse_memory(m: &mut Machine) {
    let (buf, size): (GuestPtr, i32) = m.args();
    let bytes = m.mem().bytes(buf, size.max(0) as u32).to_vec();
    let options = legacy_options(m);
    let r = parse_to_doc(m, &bytes, None, options);
    m.ret_u32(r);
}

fn str_qequal(m: &mut Machine) {
    let (pref, name, s): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if s == 0 || name == 0 {
        m.ret_i32(0);
        return;
    }
    let mut want = Vec::new();
    if pref != 0 {
        want.extend_from_slice(m.mem().cstr_bytes(pref));
        want.push(b':');
    }
    want.extend_from_slice(m.mem().cstr_bytes(name));
    let r = m.mem().cstr_bytes(s) == want.as_slice();
    m.ret_i32(r as i32);
}

fn copy_doc(m: &mut Machine) {
    let (doc, recursive): (GuestPtr, i32) = m.args();
    if doc == 0 {
        m.ret_u32(0);
        return;
    }
    let version = rstr(m, rd(m, doc, D_VERSION));
    let d = new_doc(m, version.as_deref());
    if recursive != 0 {
        for c in children(m, doc) {
            let k = copy_node_rec(m, c, d, d, 1);
            append_child_raw(m, d, k);
        }
    }
    m.ret_u32(d);
}

fn copy_prop(m: &mut Machine) {
    let (target, attr): (GuestPtr, GuestPtr) = m.args();
    if attr == 0 {
        m.ret_u32(0);
        return;
    }
    let doc = if target != 0 { rd(m, target, N_DOC) } else { rd(m, attr, N_DOC) };
    let r = copy_node_rec(m, attr, doc, target, 1);
    m.ret_u32(r);
}

fn copy_dtd(m: &mut Machine) {
    let (dtd,): (GuestPtr,) = m.args();
    if dtd != 0 {
        m.crash("xmlCopyDtd on a document type declaration is not implemented yet");
    }
    m.ret_u32(0);
}

fn copy_namespace(m: &mut Machine) {
    let (ns,): (GuestPtr,) = m.args();
    if ns == 0 {
        m.ret_u32(0);
        return;
    }
    let href_p = rd(m, ns, NS_HREF);
    let prefix_p = rd(m, ns, NS_PREFIX);
    let href = rstr(m, href_p);
    let prefix = rstr(m, prefix_p);
    let r = new_ns_struct(m, href.as_deref(), prefix.as_deref());
    m.ret_u32(r);
}

fn ctxt_get_last_error(m: &mut Machine) {
    let (_ctxt,): (GuestPtr,) = m.args();
    let r = if m.fw.libxml.has_error { m.fw.libxml.error } else { 0 };
    m.ret_u32(r);
}

fn new_pi(m: &mut Machine) {
    let (name, content): (GuestPtr, GuestPtr) = m.args();
    let Some(n) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    let c = rstr(m, content);
    let nm = gstr(m, &n);
    let r = new_node(m, PI, nm, c.as_deref());
    m.ret_u32(r);
}

fn new_prop(m: &mut Machine) {
    let (node, name, value): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(n) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    if node != 0 && node_type(m, node) != ELEMENT {
        m.ret_u32(0);
        return;
    }
    let v = rstr(m, value);
    let r = new_attr(m, node, 0, &n, v.as_deref());
    m.ret_u32(r);
}

fn new_ns_prop(m: &mut Machine) {
    let (node, ns, name, value): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(n) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    if node != 0 && node_type(m, node) != ELEMENT {
        m.ret_u32(0);
        return;
    }
    let v = rstr(m, value);
    let r = new_attr(m, node, ns, &n, v.as_deref());
    m.ret_u32(r);
}

fn new_ns_fn(m: &mut Machine) {
    let (node, href, prefix): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if node != 0 && node_type(m, node) != ELEMENT {
        m.ret_u32(0);
        return;
    }
    let p = rstr(m, prefix);
    if p.as_deref() == Some("xml") {
        m.ret_u32(0);
        return;
    }
    let h = rstr(m, href);
    if node != 0 {
        for ns in ns_list(m, rd(m, node, N_NSDEF)) {
            if ns_prefix(m, ns) == p {
                m.ret_u32(0);
                return;
            }
        }
    }
    let ns = new_ns_struct(m, h.as_deref(), p.as_deref());
    if node != 0 {
        let list = ns_list(m, rd(m, node, N_NSDEF));
        match list.last() {
            Some(l) => wr(m, *l, NS_NEXT, ns),
            None => wr(m, node, N_NSDEF, ns),
        }
    }
    m.ret_u32(ns);
}

fn merge_text(m: &mut Machine, into: GuestPtr, from: GuestPtr) {
    let a = rstr(m, rd(m, into, N_CONTENT)).unwrap_or_default();
    let b = rstr(m, rd(m, from, N_CONTENT)).unwrap_or_default();
    let old = rd(m, into, N_CONTENT);
    free_str(m, old);
    let p = gstr(m, &(a + &b));
    wr(m, into, N_CONTENT, p);
}

fn add_child(m: &mut Machine) {
    let (parent, cur): (GuestPtr, GuestPtr) = m.args();
    if parent == 0 || cur == 0 || parent == cur {
        m.ret_u32(0);
        return;
    }
    if rd(m, cur, N_PARENT) != 0 || rd(m, cur, N_PREV) != 0 || rd(m, cur, N_NEXT) != 0 {
        unlink(m, cur);
    }
    let pt = node_type(m, parent);
    let ct = node_type(m, cur);
    if ct == TEXT {
        if pt == TEXT && rd(m, parent, N_NAME) == rd(m, cur, N_NAME) {
            merge_text(m, parent, cur);
            free_node(m, cur);
            m.ret_u32(parent);
            return;
        }
        let last = rd(m, parent, N_LAST);
        if last != 0 && node_type(m, last) == TEXT && rd(m, last, N_NAME) == rd(m, cur, N_NAME) {
            merge_text(m, last, cur);
            free_node(m, cur);
            m.ret_u32(last);
            return;
        }
    }
    let doc = rd(m, parent, N_DOC);
    if rd(m, cur, N_DOC) != doc {
        set_tree_doc(m, cur, doc);
    }
    if ct == ATTRIBUTE {
        if pt != ELEMENT {
            m.ret_u32(0);
            return;
        }
        let name = node_name(m, cur);
        let ns = rd(m, cur, N_NS);
        for a in attributes(m, parent) {
            if node_name(m, a) == name && rd(m, a, N_NS) == ns && a != cur {
                unlink(m, a);
                free_node(m, a);
            }
        }
        wr(m, cur, N_PARENT, parent);
        let attrs = attributes(m, parent);
        match attrs.last() {
            Some(l) => {
                wr(m, *l, N_NEXT, cur);
                wr(m, cur, N_PREV, *l);
            }
            None => wr(m, parent, N_PROPERTIES, cur),
        }
        m.ret_u32(cur);
        return;
    }
    if pt == TEXT || pt == CDATA || pt == COMMENT || pt == PI {
        m.ret_u32(0);
        return;
    }
    append_child_raw(m, parent, cur);
    m.ret_u32(cur);
}

fn add_prev_sibling(m: &mut Machine) {
    let (cur, elem): (GuestPtr, GuestPtr) = m.args();
    if cur == 0 || elem == 0 || cur == elem {
        m.ret_u32(0);
        return;
    }
    unlink(m, elem);
    if node_type(m, elem) == TEXT {
        if node_type(m, cur) == TEXT {
            let a = rstr(m, rd(m, elem, N_CONTENT)).unwrap_or_default();
            let b = rstr(m, rd(m, cur, N_CONTENT)).unwrap_or_default();
            let old = rd(m, cur, N_CONTENT);
            free_str(m, old);
            let p = gstr(m, &(a + &b));
            wr(m, cur, N_CONTENT, p);
            free_node(m, elem);
            m.ret_u32(cur);
            return;
        }
        let prev = rd(m, cur, N_PREV);
        if prev != 0 && node_type(m, prev) == TEXT {
            merge_text(m, prev, elem);
            free_node(m, elem);
            m.ret_u32(prev);
            return;
        }
    }
    let doc = rd(m, cur, N_DOC);
    if rd(m, elem, N_DOC) != doc {
        set_tree_doc(m, elem, doc);
    }
    let parent = rd(m, cur, N_PARENT);
    let prev = rd(m, cur, N_PREV);
    wr(m, elem, N_PARENT, parent);
    wr(m, elem, N_NEXT, cur);
    wr(m, elem, N_PREV, prev);
    wr(m, cur, N_PREV, elem);
    if prev != 0 {
        wr(m, prev, N_NEXT, elem);
    }
    if parent != 0 {
        if node_type(m, elem) == ATTRIBUTE {
            if rd(m, parent, N_PROPERTIES) == cur {
                wr(m, parent, N_PROPERTIES, elem);
            }
        } else if rd(m, parent, N_CHILDREN) == cur {
            wr(m, parent, N_CHILDREN, elem);
        }
    }
    m.ret_u32(elem);
}

fn copy_node_rec(m: &mut Machine, n: GuestPtr, doc: GuestPtr, parent: GuestPtr, extended: i32) -> GuestPtr {
    let t = node_type(m, n);
    match t {
        TEXT | CDATA | COMMENT | PI => {
            let name = rd(m, n, N_NAME);
            let nm = if m.fw.libxml.statics.values().any(|s| *s == name) { name } else { let s = node_name(m, n); gstr(m, &s) };
            let c = rstr(m, rd(m, n, N_CONTENT));
            let r = new_node(m, t, nm, c.as_deref());
            wr(m, r, N_DOC, doc);
            wr(m, r, N_PARENT, parent);
            r
        }
        ATTRIBUTE => {
            let name = node_name(m, n);
            let v = string_value(m, n);
            let a = new_attr(m, 0, 0, &name, Some(&v));
            set_tree_doc(m, a, doc);
            wr(m, a, N_PARENT, parent);
            let ons = rd(m, n, N_NS);
            if ons != 0 && parent != 0 {
                let p = ns_prefix(m, ons);
                let mut ns = search_ns(m, doc, parent, p.as_deref());
                if ns == 0 {
                    let mut root = parent;
                    while rd(m, root, N_PARENT) != 0 && node_type(m, rd(m, root, N_PARENT)) == ELEMENT {
                        root = rd(m, root, N_PARENT);
                    }
                    let h = ns_href(m, ons);
                    ns = new_ns_struct(m, h.as_deref(), p.as_deref());
                    let list = ns_list(m, rd(m, root, N_NSDEF));
                    match list.last() {
                        Some(l) => wr(m, *l, NS_NEXT, ns),
                        None => wr(m, root, N_NSDEF, ns),
                    }
                }
                wr(m, a, N_NS, ns);
            }
            a
        }
        ELEMENT => {
            let name = node_name(m, n);
            let nm = gstr(m, &name);
            let r = new_node(m, ELEMENT, nm, None);
            wr(m, r, N_DOC, doc);
            wr(m, r, N_PARENT, parent);
            if extended != 0 {
                let mut last = 0;
                for ns in ns_list(m, rd(m, n, N_NSDEF)) {
                    let h = ns_href(m, ns);
                    let p = ns_prefix(m, ns);
                    let c = new_ns_struct(m, h.as_deref(), p.as_deref());
                    if last == 0 {
                        wr(m, r, N_NSDEF, c);
                    } else {
                        wr(m, last, NS_NEXT, c);
                    }
                    last = c;
                }
            }
            let ons = rd(m, n, N_NS);
            if ons != 0 {
                let p = ns_prefix(m, ons);
                let mut ns = search_ns(m, doc, r, p.as_deref());
                if ns == 0 {
                    let mut root = r;
                    while rd(m, root, N_PARENT) != 0 && node_type(m, rd(m, root, N_PARENT)) == ELEMENT {
                        root = rd(m, root, N_PARENT);
                    }
                    let h = ns_href(m, ons);
                    ns = new_ns_struct(m, h.as_deref(), p.as_deref());
                    let list = ns_list(m, rd(m, root, N_NSDEF));
                    match list.last() {
                        Some(l) => wr(m, *l, NS_NEXT, ns),
                        None => wr(m, root, N_NSDEF, ns),
                    }
                }
                wr(m, r, N_NS, ns);
            }
            if extended != 0 {
                let mut last = 0;
                for a in attributes(m, n) {
                    let c = copy_node_rec(m, a, doc, r, extended);
                    if last == 0 {
                        wr(m, r, N_PROPERTIES, c);
                    } else {
                        wr(m, last, N_NEXT, c);
                        wr(m, c, N_PREV, last);
                    }
                    last = c;
                }
            }
            if extended == 1 {
                for c in children(m, n) {
                    let cc = copy_node_rec(m, c, doc, r, extended);
                    append_child_raw(m, r, cc);
                }
            }
            r
        }
        _ => m.crash(&format!("xmlCopyNode of node type {t} is not implemented yet")),
    }
}

fn copy_node(m: &mut Machine) {
    let (n, extended): (GuestPtr, i32) = m.args();
    if n == 0 {
        m.ret_u32(0);
        return;
    }
    let doc = rd(m, n, N_DOC);
    let r = copy_node_rec(m, n, doc, 0, extended);
    m.ret_u32(r);
}

fn doc_get_root(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    let r = if d == 0 { 0 } else { children(m, d).into_iter().find(|c| node_type(m, *c) == ELEMENT).unwrap_or(0) };
    m.ret_u32(r);
}

fn doc_set_root(m: &mut Machine) {
    let (d, root): (GuestPtr, GuestPtr) = m.args();
    if d == 0 || root == 0 || node_type(m, root) != ELEMENT {
        m.ret_u32(0);
        return;
    }
    unlink(m, root);
    set_tree_doc(m, root, d);
    let old = children(m, d).into_iter().find(|c| node_type(m, *c) == ELEMENT).unwrap_or(0);
    if old == 0 {
        append_child_raw(m, d, root);
    } else {
        let prev = rd(m, old, N_PREV);
        let next = rd(m, old, N_NEXT);
        wr(m, root, N_PARENT, d);
        wr(m, root, N_PREV, prev);
        wr(m, root, N_NEXT, next);
        if prev != 0 {
            wr(m, prev, N_NEXT, root);
        } else {
            wr(m, d, N_CHILDREN, root);
        }
        if next != 0 {
            wr(m, next, N_PREV, root);
        } else {
            wr(m, d, N_LAST, root);
        }
        wr(m, old, N_PARENT, 0);
        wr(m, old, N_PREV, 0);
        wr(m, old, N_NEXT, 0);
    }
    m.ret_u32(old);
}

fn free_doc(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    if d != 0 {
        free_node(m, d);
    }
}

fn free_node_fn(m: &mut Machine) {
    let (n,): (GuestPtr,) = m.args();
    if n != 0 {
        free_node(m, n);
    }
}

fn free_ns_fn(m: &mut Machine) {
    let (ns,): (GuestPtr,) = m.args();
    if ns != 0 {
        free_ns(m, ns);
    }
}

fn free_ns_list(m: &mut Machine) {
    let (ns,): (GuestPtr,) = m.args();
    for n in ns_list(m, ns) {
        free_ns(m, n);
    }
}

fn has_prop(m: &mut Machine) {
    let (n, name): (GuestPtr, GuestPtr) = m.args();
    let Some(want) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    if n == 0 || node_type(m, n) != ELEMENT {
        m.ret_u32(0);
        return;
    }
    let r = attributes(m, n).into_iter().find(|a| node_name(m, *a) == want).unwrap_or(0);
    m.ret_u32(r);
}

fn has_ns_prop(m: &mut Machine) {
    let (n, name, href): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(want) = rstr(m, name) else {
        m.ret_u32(0);
        return;
    };
    if n == 0 || node_type(m, n) != ELEMENT {
        m.ret_u32(0);
        return;
    }
    let h = rstr(m, href);
    let r = attributes(m, n).into_iter().find(|a| node_name(m, *a) == want && ns_href(m, rd(m, *a, N_NS)) == h).unwrap_or(0);
    m.ret_u32(r);
}

fn node_get_content(m: &mut Machine) {
    let (n,): (GuestPtr,) = m.args();
    if n == 0 {
        m.ret_u32(0);
        return;
    }
    let t = node_type(m, n);
    if t == PI || t == COMMENT || t == TEXT || t == CDATA {
        let c = rd(m, n, N_CONTENT);
        if c == 0 {
            m.ret_u32(0);
            return;
        }
    }
    let s = string_value(m, n);
    let r = gstr(m, &s);
    m.ret_u32(r);
}

fn encode_special_chars(m: &mut Machine) {
    let (_doc, input): (GuestPtr, GuestPtr) = m.args();
    if input == 0 {
        m.ret_u32(0);
        return;
    }
    let src = m.mem().cstr_bytes(input).to_vec();
    let mut out = String::new();
    for c in String::from_utf8_lossy(&src).chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            c => out.push(c),
        }
    }
    let r = gstr(m, &out);
    m.ret_u32(r);
}

fn indent_tree_output_cell(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, 1);
    p
}

fn generic_error_context_cell(m: &mut Machine) -> GuestPtr {
    m.alloc_static(4)
}

fn node_list_get_string(m: &mut Machine) {
    let (_doc, list, in_line): (GuestPtr, GuestPtr, i32) = m.args();
    if list == 0 {
        m.ret_u32(0);
        return;
    }
    let mut out = String::new();
    let mut n = list;
    while n != 0 {
        let t = node_type(m, n);
        if t == TEXT || t == CDATA {
            let s = rstr(m, rd(m, n, N_CONTENT)).unwrap_or_default();
            if in_line != 0 || t == CDATA {
                out.push_str(&s);
            } else {
                out.push_str(&esc(&s, false));
            }
        } else if t == 5 {
            out.push_str(&format!("&{};", node_name(m, n)));
        }
        n = rd(m, n, N_NEXT);
    }
    let r = gstr(m, &out);
    m.ret_u32(r);
}

fn node_set_content(m: &mut Machine) {
    let (n, content): (GuestPtr, GuestPtr) = m.args();
    if n == 0 {
        return;
    }
    let s = rstr(m, content);
    match node_type(m, n) {
        ELEMENT | ATTRIBUTE | DOCUMENT | HTML_DOCUMENT => {
            for c in children(m, n) {
                unlink(m, c);
                free_node(m, c);
            }
            if let Some(s) = s {
                let t = new_text(m, &s);
                let doc = rd(m, n, N_DOC);
                wr(m, t, N_DOC, doc);
                append_child_raw(m, n, t);
            }
        }
        TEXT | CDATA | COMMENT | PI => {
            let old = rd(m, n, N_CONTENT);
            free_str(m, old);
            let p = opt_gstr(m, s.as_deref());
            wr(m, n, N_CONTENT, p);
        }
        t => m.crash(&format!("xmlNodeSetContent on node type {t} is not implemented yet")),
    }
}

fn node_set_name(m: &mut Machine) {
    let (n, name): (GuestPtr, GuestPtr) = m.args();
    let Some(s) = rstr(m, name) else { return };
    if n == 0 || matches!(node_type(m, n), TEXT | CDATA | COMMENT | DOCUMENT | HTML_DOCUMENT) {
        return;
    }
    let old = rd(m, n, N_NAME);
    free_str(m, old);
    let p = gstr(m, &s);
    wr(m, n, N_NAME, p);
}

fn search_ns_fn(m: &mut Machine) {
    let (doc, node, prefix): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if node == 0 {
        m.ret_u32(0);
        return;
    }
    let p = rstr(m, prefix);
    let r = search_ns(m, doc, node, p.as_deref());
    m.ret_u32(r);
}

fn search_ns_by_href_fn(m: &mut Machine) {
    let (doc, node, href): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some(h) = rstr(m, href) else {
        m.ret_u32(0);
        return;
    };
    if node == 0 {
        m.ret_u32(0);
        return;
    }
    let r = search_ns_by_href(m, doc, node, &h);
    m.ret_u32(r);
}

fn set_ns(m: &mut Machine) {
    let (n, ns): (GuestPtr, GuestPtr) = m.args();
    if n != 0 && matches!(node_type(m, n), ELEMENT | ATTRIBUTE) {
        wr(m, n, N_NS, ns);
    }
}

fn set_tree_doc_fn(m: &mut Machine) {
    let (n, doc): (GuestPtr, GuestPtr) = m.args();
    set_tree_doc(m, n, doc);
}

fn unlink_fn(m: &mut Machine) {
    let (n,): (GuestPtr,) = m.args();
    if n != 0 {
        unlink(m, n);
    }
}

fn str_dup(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    if s == 0 {
        m.ret_u32(0);
        return;
    }
    let b = m.mem().cstr_bytes(s).to_vec();
    let p = m.heap.alloc(b.len() as u32 + 1);
    m.mem_mut().write_bytes(p, &b);
    m.mem_mut().write_u8(p + b.len() as u32, 0);
    m.ret_u32(p);
}

fn str_len(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let r = if s == 0 { 0 } else { m.mem().cstr_bytes(s).len() as i32 };
    m.ret_i32(r);
}

fn str_equal(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let r = if a == b {
        true
    } else if a == 0 || b == 0 {
        false
    } else {
        m.mem().cstr_bytes(a) == m.mem().cstr_bytes(b)
    };
    m.ret_i32(r as i32);
}

fn str_cmp(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    let r = if a == b {
        0
    } else if a == 0 {
        -1
    } else if b == 0 {
        1
    } else {
        let x = m.mem().cstr_bytes(a);
        let y = m.mem().cstr_bytes(b);
        match x.iter().zip(y.iter()).find(|(p, q)| p != q) {
            Some((p, q)) => *p as i32 - *q as i32,
            None => x.len() as i32 - y.len() as i32,
        }
    };
    m.ret_i32(r);
}

fn str_sub(m: &mut Machine) {
    let (s, start, len): (GuestPtr, i32, i32) = m.args();
    if s == 0 || start < 0 || len < 0 {
        m.ret_u32(0);
        return;
    }
    let text = rstr(m, s).unwrap_or_default();
    let chars: Vec<char> = text.chars().collect();
    if start as usize > chars.len() {
        m.ret_u32(0);
        return;
    }
    let end = (start as usize + len as usize).min(chars.len());
    let sub: String = chars[start as usize..end].iter().collect();
    let r = gstr(m, &sub);
    m.ret_u32(r);
}

fn init_parser(_m: &mut Machine) {}

fn reset_last_error(m: &mut Machine) {
    m.fw.libxml.has_error = false;
    let e = m.fw.libxml.error;
    if e != 0 {
        let msg = rd(m, e, 8);
        if msg != 0 {
            m.heap.free(msg);
        }
        m.mem_mut().fill(e, 0, 52);
    }
}

fn get_last_error(m: &mut Machine) {
    let r = if m.fw.libxml.has_error { m.fw.libxml.error } else { 0 };
    m.ret_u32(r);
}

fn free_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libxml.free_cell == 0 {
        let f = crate::dyld::lookup_existing(m, "_free").unwrap_or(0);
        let p = m.alloc_static(4);
        m.mem_mut().write_u32(p, f);
        m.fw.libxml.free_cell = p;
    }
    m.fw.libxml.free_cell
}

pub fn new_gstr(m: &mut Machine, s: &str) -> GuestPtr {
    gstr(m, s)
}

pub fn set_xml_error(m: &mut Machine, code: i32, msg: &str) {
    set_error(m, code, msg);
}

const HTML_VOID: &[&str] = &["area", "base", "basefont", "br", "col", "embed", "frame", "hr", "img", "input", "isindex", "keygen", "link", "meta", "param", "source", "track", "wbr"];
const HTML_HEAD: &[&str] = &["base", "link", "meta", "script", "style", "title", "noscript"];
const HTML_BLOCK: &[&str] = &["address", "article", "aside", "blockquote", "div", "dl", "fieldset", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "menu", "nav", "ol", "p", "pre", "section", "table", "ul"];
const HTML_ENTITIES: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", '\u{a0}'), ("copy", '\u{a9}'), ("reg", '\u{ae}'), ("trade", '\u{2122}'),
    ("hellip", '\u{2026}'), ("mdash", '\u{2014}'), ("ndash", '\u{2013}'), ("lsquo", '\u{2018}'), ("rsquo", '\u{2019}'), ("ldquo", '\u{201c}'), ("rdquo", '\u{201d}'),
    ("bull", '\u{2022}'), ("middot", '\u{b7}'), ("laquo", '\u{ab}'), ("raquo", '\u{bb}'), ("euro", '\u{20ac}'), ("pound", '\u{a3}'), ("yen", '\u{a5}'), ("cent", '\u{a2}'),
    ("deg", '\u{b0}'), ("plusmn", '\u{b1}'), ("times", '\u{d7}'), ("divide", '\u{f7}'), ("sect", '\u{a7}'), ("para", '\u{b6}'), ("iexcl", '\u{a1}'), ("iquest", '\u{bf}'),
    ("agrave", '\u{e0}'), ("aacute", '\u{e1}'), ("acirc", '\u{e2}'), ("atilde", '\u{e3}'), ("auml", '\u{e4}'), ("aring", '\u{e5}'), ("aelig", '\u{e6}'), ("ccedil", '\u{e7}'),
    ("egrave", '\u{e8}'), ("eacute", '\u{e9}'), ("ecirc", '\u{ea}'), ("euml", '\u{eb}'), ("igrave", '\u{ec}'), ("iacute", '\u{ed}'), ("icirc", '\u{ee}'), ("iuml", '\u{ef}'),
    ("ntilde", '\u{f1}'), ("ograve", '\u{f2}'), ("oacute", '\u{f3}'), ("ocirc", '\u{f4}'), ("otilde", '\u{f5}'), ("ouml", '\u{f6}'), ("oslash", '\u{f8}'), ("ugrave", '\u{f9}'),
    ("uacute", '\u{fa}'), ("ucirc", '\u{fb}'), ("uuml", '\u{fc}'), ("yacute", '\u{fd}'), ("yuml", '\u{ff}'), ("szlig", '\u{df}'), ("Agrave", '\u{c0}'), ("Aacute", '\u{c1}'),
    ("Acirc", '\u{c2}'), ("Auml", '\u{c4}'), ("Ccedil", '\u{c7}'), ("Egrave", '\u{c8}'), ("Eacute", '\u{c9}'), ("Ecirc", '\u{ca}'), ("Ouml", '\u{d6}'), ("Uuml", '\u{dc}'),
];

fn html_decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let body = &rest[1..];
        let decoded = if let Some(num) = body.strip_prefix('#') {
            let (hex, digits) = match num.strip_prefix(['x', 'X']) {
                Some(h) => (true, h),
                None => (false, num),
            };
            let len = digits.find(|c: char| !(if hex { c.is_ascii_hexdigit() } else { c.is_ascii_digit() })).unwrap_or(digits.len());
            let value = u32::from_str_radix(&digits[..len], if hex { 16 } else { 10 }).ok().and_then(char::from_u32);
            value.filter(|_| len > 0).map(|c| {
                let consumed = 2 + hex as usize + len + digits[len..].starts_with(';') as usize;
                (c, consumed)
            })
        } else {
            let len = body.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(body.len());
            HTML_ENTITIES.iter().find(|(n, _)| *n == &body[..len]).map(|(_, c)| (*c, 1 + len + body[len..].starts_with(';') as usize))
        };
        match decoded {
            Some((c, consumed)) => {
                out.push(c);
                rest = &rest[consumed..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn html_text(bytes: &[u8], encoding: Option<&str>) -> String {
    let latin = encoding.is_some_and(|e| ["iso-8859-1", "latin1", "iso-latin-1", "windows-1252"].iter().any(|n| e.eq_ignore_ascii_case(n)));
    match std::str::from_utf8(bytes) {
        Ok(s) if !latin => s.to_string(),
        _ => bytes.iter().map(|b| *b as char).collect(),
    }
}

struct HtmlTree {
    stack: Vec<(String, Vec<(String, String)>, Vec<PNode>)>,
    top: Vec<PNode>,
    implied: bool,
    head: bool,
    body: bool,
}

impl HtmlTree {
    fn push(&mut self, n: PNode) {
        let list = match self.stack.last_mut() {
            Some(s) => &mut s.2,
            None => &mut self.top,
        };
        if let (PNode::Text(new), Some(PNode::Text(prev))) = (&n, list.last_mut()) {
            prev.push_str(new);
            return;
        }
        list.push(n);
    }

    fn close_top(&mut self) {
        if let Some((n, a, k)) = self.stack.pop() {
            self.push(PNode::Elem(n, a, k));
        }
    }

    fn top_name(&self) -> Option<&str> {
        self.stack.last().map(|s| s.0.as_str())
    }

    fn open(&mut self, name: &str, attrs: Vec<(String, String)>) {
        self.stack.push((name.to_string(), attrs, Vec::new()));
    }

    fn ensure_html(&mut self) {
        if self.implied && self.stack.is_empty() {
            self.open("html", Vec::new());
        }
    }

    fn ensure_body(&mut self) {
        if !self.implied || self.body {
            return;
        }
        self.ensure_html();
        if self.top_name() == Some("head") {
            self.close_top();
        }
        if self.top_name() == Some("html") {
            self.open("body", Vec::new());
            self.body = true;
        }
    }

    fn auto_close(&mut self, new: &str) {
        while let Some(top) = self.top_name() {
            let closes = match top {
                "p" => HTML_BLOCK.contains(&new),
                "li" => new == "li",
                "dt" | "dd" => matches!(new, "dt" | "dd"),
                "option" => matches!(new, "option" | "optgroup"),
                "td" | "th" => matches!(new, "td" | "th" | "tr" | "tbody" | "thead" | "tfoot"),
                "tr" => matches!(new, "tr" | "tbody" | "thead" | "tfoot"),
                "thead" | "tbody" | "tfoot" => matches!(new, "tbody" | "thead" | "tfoot"),
                _ => false,
            };
            if !closes {
                break;
            }
            self.close_top();
        }
        if HTML_BLOCK.contains(&new) {
            let scope = self.stack.iter().rposition(|s| matches!(s.0.as_str(), "p" | "html" | "body" | "table" | "td" | "th" | "caption" | "object" | "button"));
            if let Some(pos) = scope.filter(|p| self.stack[*p].0 == "p") {
                while self.stack.len() > pos {
                    self.close_top();
                }
            }
        }
    }

    fn start(&mut self, name: &str, attrs: Vec<(String, String)>, self_closing: bool) {
        if self.implied {
            match name {
                "html" => {
                    if self.stack.is_empty() {
                        self.open("html", attrs);
                    }
                    return;
                }
                "head" => {
                    self.ensure_html();
                    if !self.head && !self.body && self.top_name() == Some("html") {
                        self.open("head", attrs);
                        self.head = true;
                    }
                    return;
                }
                "body" => {
                    if !self.body {
                        self.ensure_html();
                        if self.top_name() == Some("head") {
                            self.close_top();
                        }
                        self.open("body", attrs);
                        self.body = true;
                    }
                    return;
                }
                _ => {}
            }
            self.ensure_html();
            if HTML_HEAD.contains(&name) && !self.body {
                if self.top_name() == Some("html") && !self.head {
                    self.open("head", Vec::new());
                    self.head = true;
                }
            } else if !self.body {
                self.ensure_body();
            }
        }
        self.auto_close(name);
        if HTML_VOID.contains(&name) || self_closing {
            self.push(PNode::Elem(name.to_string(), attrs, Vec::new()));
        } else {
            self.open(name, attrs);
        }
    }

    fn end(&mut self, name: &str) {
        if matches!(name, "html" | "body") || HTML_VOID.contains(&name) {
            return;
        }
        if let Some(pos) = self.stack.iter().rposition(|s| s.0 == name) {
            while self.stack.len() > pos {
                self.close_top();
            }
        }
    }

    fn text(&mut self, s: String) {
        if s.is_empty() {
            return;
        }
        let blank = s.chars().all(|c| c.is_ascii_whitespace());
        if self.implied && matches!(self.top_name(), None | Some("html") | Some("head")) {
            if blank {
                return;
            }
            self.ensure_body();
            if matches!(self.top_name(), Some("body")) && !self.stack.is_empty() {
                self.open("p", Vec::new());
            }
        } else if !self.implied && self.stack.is_empty() && blank {
            return;
        }
        self.push(PNode::Text(s));
    }
}

fn html_attrs(src: &str) -> (Vec<(String, String)>, bool, usize) {
    let b = src.as_bytes();
    let mut i = 0;
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut self_closing = false;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return (attrs, self_closing, i);
        }
        if b[i] == b'>' {
            return (attrs, self_closing, i + 1);
        }
        if b[i] == b'/' {
            self_closing = b.get(i + 1) == Some(&b'>');
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>') && !(b[i] == b'/' && b.get(i + 1) == Some(&b'>')) {
            i += 1;
        }
        let name = src[start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && matches!(b[i], b'"' | b'\'') {
                let q = b[i];
                let vs = i + 1;
                let ve = b[vs..].iter().position(|c| *c == q).map(|p| vs + p).unwrap_or(b.len());
                value = html_decode(&src[vs..ve]);
                i = (ve + 1).min(b.len());
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = html_decode(&src[vs..i]);
            }
        }
        if !name.is_empty() && !attrs.iter().any(|(k, _)| *k == name) {
            attrs.push((name, value));
        }
    }
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.as_bytes().windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

fn parse_html(src: &str, implied: bool) -> Vec<PNode> {
    let mut t = HtmlTree { stack: Vec::new(), top: Vec::new(), implied, head: false, body: false };
    let mut rest = src;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            t.text(html_decode(rest));
            break;
        };
        if lt > 0 {
            t.text(html_decode(&rest[..lt]));
        }
        rest = &rest[lt..];
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->").unwrap_or(after.len());
            let comment = after[..end].to_string();
            if implied {
                t.ensure_html();
            }
            t.push(PNode::Comment(comment));
            rest = after.get(end + 3..).unwrap_or("");
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            let end = rest.find('>').map(|p| p + 1).unwrap_or(rest.len());
            rest = &rest[end..];
        } else if let Some(after) = rest.strip_prefix("</") {
            let len = after.find(|c: char| c.is_ascii_whitespace() || c == '>').unwrap_or(after.len());
            let name = after[..len].to_ascii_lowercase();
            let end = after.find('>').map(|p| p + 1).unwrap_or(after.len());
            if !name.is_empty() {
                t.end(&name);
            }
            rest = &after[end..];
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            let after = &rest[1..];
            let len = after.find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/').unwrap_or(after.len());
            let name = after[..len].to_ascii_lowercase();
            let (attrs, self_closing, used) = html_attrs(&after[len..]);
            rest = &after[len + used..];
            let raw = matches!(name.as_str(), "script" | "style");
            let rcdata = matches!(name.as_str(), "textarea" | "title");
            t.start(&name, attrs, self_closing && !raw && !rcdata);
            if (raw || rcdata) && !self_closing {
                let close = format!("</{name}");
                let end = find_ci(rest, &close).unwrap_or(rest.len());
                let body = &rest[..end];
                if !body.is_empty() {
                    t.push(PNode::Text(if raw { body.to_string() } else { html_decode(body) }));
                }
                t.end(&name);
                let after_close = &rest[end..];
                let skip = after_close.find('>').map(|p| p + 1).unwrap_or(after_close.len());
                rest = &after_close[skip..];
            }
        } else {
            t.text("<".to_string());
            rest = &rest[1..];
        }
    }
    while !t.stack.is_empty() {
        t.close_top();
    }
    t.top
}

fn html_to_doc(m: &mut Machine, bytes: &[u8], url: Option<String>, encoding: Option<String>, options: u32) -> GuestPtr {
    let text = html_text(bytes, encoding.as_deref());
    let top = parse_html(&text, options & (1 << 13) == 0);
    if top.is_empty() {
        set_error(m, 4, "Document is empty");
        return 0;
    }
    let doc = new_doc(m, None);
    wr(m, doc, N_TYPE, HTML_DOCUMENT);
    let enc = opt_gstr(m, encoding.as_deref());
    wr(m, doc, D_ENCODING, enc);
    let u = opt_gstr(m, url.as_deref());
    wr(m, doc, D_URL, u);
    wr(m, doc, D_PARSEFLAGS, options);
    for n in &top {
        build(m, doc, doc, n, options & (1 << 8) != 0);
    }
    doc
}

fn html_read_memory(m: &mut Machine) {
    let (buf, size, url, enc, options): (GuestPtr, i32, GuestPtr, GuestPtr, u32) = m.args();
    if buf == 0 || size < 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().bytes(buf, size as u32).to_vec();
    let u = rstr(m, url);
    let e = rstr(m, enc);
    let r = html_to_doc(m, &bytes, u, e, options);
    m.ret_u32(r);
}

fn html_read_file(m: &mut Machine) {
    let (file, enc, options): (GuestPtr, GuestPtr, u32) = m.args();
    let Some(bytes) = read_path(m, file) else {
        let name = rstr(m, file).unwrap_or_default();
        set_error(m, 1549, &format!("failed to load HTML file \"{name}\""));
        m.ret_u32(0);
        return;
    };
    let u = rstr(m, file);
    let e = rstr(m, enc);
    let r = html_to_doc(m, &bytes, u, e, options);
    m.ret_u32(r);
}

const CTXT_SIZE: u32 = 512;

fn html_create_memory_ctxt(m: &mut Machine) {
    let (buf, size): (GuestPtr, i32) = m.args();
    if buf == 0 || size <= 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().bytes(buf, size as u32).to_vec();
    let c = m.heap.alloc(CTXT_SIZE);
    m.mem_mut().fill(c, 0, CTXT_SIZE);
    wr(m, c, 32, 1);
    m.fw.libxml.html_ctxts.insert(c, (bytes, 0));
    m.ret_u32(c);
}

fn html_parse_document(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    let Some((bytes, options)) = m.fw.libxml.html_ctxts.get(&c).cloned() else {
        m.crash(&format!("htmlParseDocument called with an invalid parser context {c:#x}"));
    };
    let doc = html_to_doc(m, &bytes, None, None, options);
    wr(m, c, 8, doc);
    wr(m, c, 12, (doc != 0) as u32);
    m.ret_i32(if doc != 0 { 0 } else { -1 });
}

fn html_free_ctxt(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    if sax::free_ctxt(m, c) {
        return;
    }
    if m.fw.libxml.html_ctxts.remove(&c).is_some() {
        m.heap.free(c);
    }
}

fn doc_copy_node(m: &mut Machine) {
    let (n, doc, extended): (GuestPtr, GuestPtr, i32) = m.args();
    if n == 0 {
        m.ret_u32(0);
        return;
    }
    let r = copy_node_rec(m, n, doc, 0, extended);
    m.ret_u32(r);
}

fn char_encoding_name(m: &mut Machine) {
    let (e,): (i32,) = m.args();
    let name = match e {
        1 => "UTF-8",
        2 | 3 => "UTF-16",
        4 => "EBCDIC",
        5..=8 => "ISO-10646-UCS-4",
        9 => "ISO-10646-UCS-2",
        10 => "ISO-8859-1",
        11 => "ISO-8859-2",
        12 => "ISO-8859-3",
        13 => "ISO-8859-4",
        14 => "ISO-8859-5",
        15 => "ISO-8859-6",
        16 => "ISO-8859-7",
        17 => "ISO-8859-8",
        18 => "ISO-8859-9",
        19 => "ISO-2022-JP",
        20 => "Shift-JIS",
        21 => "EUC-JP",
        _ => {
            m.ret_u32(0);
            return;
        }
    };
    let p = static_name(m, name);
    m.ret_u32(p);
}

fn check_save_args(m: &mut Machine, encoding: GuestPtr, options: u32, what: &str) {
    if let Some(e) = rstr(m, encoding) {
        if !e.eq_ignore_ascii_case("utf-8") && !e.eq_ignore_ascii_case("utf8") {
            m.crash(&format!("{what} with encoding {e} is not implemented yet"));
        }
    }
    if options & !(1 | 2 | 8 | 32) != 0 {
        m.crash(&format!("{what} with save options {options:#x} is not implemented yet"));
    }
}

fn new_save(m: &mut Machine, buffer: GuestPtr, fd: i32, options: u32) -> GuestPtr {
    let s = m.heap.alloc(16);
    m.mem_mut().fill(s, 0, 16);
    m.fw.libxml.saves.insert(s, SaveCtx { buffer, fd, options, written: 0, failed: false });
    s
}

fn save_to_buffer(m: &mut Machine) {
    let (buffer, encoding, options): (GuestPtr, GuestPtr, u32) = m.args();
    check_save_args(m, encoding, options, "xmlSaveToBuffer");
    if buffer == 0 {
        m.ret_u32(0);
        return;
    }
    let s = new_save(m, buffer, -1, options);
    m.ret_u32(s);
}

fn save_to_fd(m: &mut Machine) {
    let (fd, encoding, options): (i32, GuestPtr, u32) = m.args();
    check_save_args(m, encoding, options, "xmlSaveToFd");
    let s = new_save(m, 0, fd, options);
    m.ret_u32(s);
}

fn save_doc(m: &mut Machine) {
    let (s, d): (GuestPtr, GuestPtr) = m.args();
    let Some((buffer, fd, options)) = m.fw.libxml.saves.get(&s).map(|c| (c.buffer, c.fd, c.options)) else {
        m.ret_i32(-1);
        return;
    };
    if d == 0 {
        m.ret_i32(-1);
        return;
    }
    check_serializable(m, d);
    let mut out = String::new();
    serialize_doc(m, d, options & 1 != 0, options & 2 == 0, &mut out);
    let ok = if buffer != 0 {
        buffer_append(m, buffer, out.as_bytes());
        true
    } else {
        crate::libc::posix::write_fd(m, fd, out.as_bytes()) == out.len() as i32
    };
    if let Some(c) = m.fw.libxml.saves.get_mut(&s) {
        if ok {
            c.written += out.len() as i32;
        } else {
            c.failed = true;
        }
    }
    m.ret_i32(if ok { 0 } else { -1 });
}

fn save_close(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let Some(c) = m.fw.libxml.saves.remove(&s) else {
        m.ret_i32(-1);
        return;
    };
    m.heap.free(s);
    m.ret_i32(if c.failed { -1 } else { c.written });
}

fn save_file(m: &mut Machine) {
    let (file, d): (GuestPtr, GuestPtr) = m.args();
    let Some(name) = rstr(m, file) else {
        m.ret_i32(-1);
        return;
    };
    if d == 0 {
        m.ret_i32(-1);
        return;
    }
    check_serializable(m, d);
    let mut out = String::new();
    serialize_doc(m, d, false, true, &mut out);
    let ok = if name == "-" {
        crate::libc::posix::write_fd(m, 1, out.as_bytes()) == out.len() as i32
    } else {
        let path = name.strip_prefix("file://").unwrap_or(&name).to_string();
        m.fs.resolve(&path).is_some_and(|h| std::fs::write(h.host, out.as_bytes()).is_ok())
    };
    m.ret_i32(if ok { out.len() as i32 } else { -1 });
}

fn line_numbers_default(m: &mut Machine) {
    let (v,): (i32,) = m.args();
    let old = m.fw.libxml.line_numbers;
    m.fw.libxml.line_numbers = v;
    m.ret_i32(old);
}

fn memory_dump(_m: &mut Machine) {}

const XSD_NS: &str = "http://www.w3.org/2001/XMLSchema";

fn schema_new_mem_parser(m: &mut Machine) {
    let (buf, size): (GuestPtr, i32) = m.args();
    if buf == 0 || size <= 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().bytes(buf, size as u32).to_vec();
    let c = m.heap.alloc(16);
    m.mem_mut().fill(c, 0, 16);
    m.fw.libxml.schema_parsers.insert(c, bytes);
    m.ret_u32(c);
}

fn schema_parse(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    let Some(bytes) = m.fw.libxml.schema_parsers.get(&c).cloned() else {
        m.ret_u32(0);
        return;
    };
    let parsed = match parse_xml(&bytes, false) {
        Ok(p) => p,
        Err((msg, code)) => {
            schema_error(m, c, code, &msg);
            m.ret_u32(0);
            return;
        }
    };
    let root = parsed.top.iter().find_map(|n| match n {
        PNode::Elem(name, attrs, _) => Some((name, attrs)),
        _ => None,
    });
    let is_schema = root.is_some_and(|(name, attrs)| {
        let (prefix, local) = split_qname(name);
        let decl = match prefix {
            Some(p) => format!("xmlns:{p}"),
            None => "xmlns".to_string(),
        };
        local == "schema" && attrs.iter().any(|(k, v)| *k == decl && v == XSD_NS)
    });
    if !is_schema {
        schema_error(m, c, 1771, "The XML document is not a schema document");
        m.ret_u32(0);
        return;
    }
    let s = m.heap.alloc(16);
    m.mem_mut().fill(s, 0, 16);
    m.fw.libxml.schemas.insert(s, c);
    m.ret_u32(s);
}

fn schema_new_valid(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    if s != 0 && !m.fw.libxml.schemas.contains_key(&s) {
        m.crash(&format!("xmlSchemaNewValidCtxt called with an invalid schema {s:#x}"));
    }
    let v = m.heap.alloc(16);
    m.mem_mut().fill(v, 0, 16);
    m.fw.libxml.schema_valids.insert(v, s);
    m.ret_u32(v);
}

fn schema_validate_doc(m: &mut Machine) {
    m.crash("xmlSchemaValidateDoc: XML Schema validation is not implemented yet");
}

fn schema_free(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    if m.fw.libxml.schemas.remove(&s).is_some() {
        m.heap.free(s);
    }
}

fn schema_free_parser(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    m.fw.libxml.schema_handlers.remove(&c);
    if m.fw.libxml.schema_parsers.remove(&c).is_some() {
        m.heap.free(c);
    }
}

fn schema_free_valid(m: &mut Machine) {
    let (v,): (GuestPtr,) = m.args();
    m.fw.libxml.schema_handlers.remove(&v);
    if m.fw.libxml.schema_valids.remove(&v).is_some() {
        m.heap.free(v);
    }
}

fn schema_cleanup_types(_m: &mut Machine) {}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_htmlReadMemory", html_read_memory),
    ("_htmlReadFile", html_read_file),
    ("_htmlCreateMemoryParserCtxt", html_create_memory_ctxt),
    ("_htmlParseDocument", html_parse_document),
    ("_htmlFreeParserCtxt", html_free_ctxt),
    ("_xmlDocCopyNode", doc_copy_node),
    ("_xmlGetCharEncodingName", char_encoding_name),
    ("_xmlSaveToBuffer", save_to_buffer),
    ("_xmlSaveToFd", save_to_fd),
    ("_xmlSaveDoc", save_doc),
    ("_xmlSaveClose", save_close),
    ("_xmlSaveFile", save_file),
    ("_xmlLineNumbersDefault", line_numbers_default),
    ("_xmlMemoryDump", memory_dump),
    ("_xmlSchemaNewMemParserCtxt", schema_new_mem_parser),
    ("_xmlSchemaParse", schema_parse),
    ("_xmlSchemaNewValidCtxt", schema_new_valid),
    ("_xmlSchemaValidateDoc", schema_validate_doc),
    ("_xmlSchemaFree", schema_free),
    ("_xmlSchemaFreeParserCtxt", schema_free_parser),
    ("_xmlSchemaFreeValidCtxt", schema_free_valid),
    ("_xmlSchemaCleanupTypes", schema_cleanup_types),
    ("_xmlSchemaSetParserErrors", schema_set_errors),
    ("_xmlSchemaSetValidErrors", schema_set_errors),
    ("_xmlKeepBlanksDefault", keep_blanks_default),
    ("_xmlInitParser", init_parser),
    ("_xmlCleanupParser", init_parser),
    ("_xmlReadMemory", read_memory),
    ("_xmlReadFile", read_file),
    ("_xmlGetProp", get_prop),
    ("_xmlGetNoNsProp", get_no_ns_prop),
    ("_xmlReaderForMemory", reader_for_memory),
    ("_xmlReaderForFile", reader_for_file),
    ("_xmlFreeTextReader", free_text_reader),
    ("_xmlTextReaderRead", reader_read),
    ("_xmlTextReaderNodeType", reader_node_type),
    ("_xmlTextReaderConstName", reader_const_name),
    ("_xmlTextReaderName", reader_name),
    ("_xmlTextReaderConstValue", reader_const_value),
    ("_xmlTextReaderValue", reader_value),
    ("_xmlTextReaderHasValue", reader_has_value),
    ("_xmlTextReaderIsEmptyElement", reader_is_empty),
    ("_xmlTextReaderDepth", reader_depth),
    ("_xmlTextReaderAttributeCount", reader_attribute_count),
    ("_xmlTextReaderGetAttribute", reader_get_attribute),
    ("_xmlTextReaderClose", reader_close),
    ("_xmlParseDoc", parse_doc),
    ("_xmlNewDoc", new_doc_fn),
    ("_xmlNewNode", new_node_fn),
    ("_xmlNewText", new_text_fn),
    ("_xmlNewPI", new_pi),
    ("_xmlNewProp", new_prop),
    ("_xmlNewNsProp", new_ns_prop),
    ("_xmlNewNs", new_ns_fn),
    ("_xmlAddChild", add_child),
    ("_xmlAddPrevSibling", add_prev_sibling),
    ("_xmlCopyNode", copy_node),
    ("_xmlDocGetRootElement", doc_get_root),
    ("_xmlDocSetRootElement", doc_set_root),
    ("_xmlFreeDoc", free_doc),
    ("_xmlFreeNode", free_node_fn),
    ("_xmlFreeProp", free_node_fn),
    ("_xmlEncodeSpecialChars", encode_special_chars),
    ("_xmlFreeParserCtxt", html_free_ctxt),
    ("_xmlFreeNs", free_ns_fn),
    ("_xmlFreeNsList", free_ns_list),
    ("_xmlHasProp", has_prop),
    ("_xmlHasNsProp", has_ns_prop),
    ("_xmlNodeGetContent", node_get_content),
    ("_xmlNodeListGetString", node_list_get_string),
    ("_xmlNodeSetContent", node_set_content),
    ("_xmlNodeSetName", node_set_name),
    ("_xmlSearchNs", search_ns_fn),
    ("_xmlSearchNsByHref", search_ns_by_href_fn),
    ("_xmlSetNs", set_ns),
    ("_xmlSetTreeDoc", set_tree_doc_fn),
    ("_xmlUnlinkNode", unlink_fn),
    ("_xmlDocDumpMemory", doc_dump_memory),
    ("_xmlDocDumpFormatMemory", doc_dump_format_memory),
    ("_xmlBufferCreate", buffer_create),
    ("_xmlBufferFree", buffer_free),
    ("_xmlBufferContent", buffer_content),
    ("_xmlBufferLength", buffer_length),
    ("_xmlNodeDump", node_dump),
    ("_xmlOutputBufferCreateIO", output_create_io),
    ("_xmlOutputBufferFlush", output_flush),
    ("_xmlOutputBufferClose", output_close),
    ("_xmlNodeDumpOutput", node_dump_output),
    ("_xmlStrdup", str_dup),
    ("_xmlStrlen", str_len),
    ("_xmlStrEqual", str_equal),
    ("_xmlStrcmp", str_cmp),
    ("_xmlStrsub", str_sub),
    ("_xmlResetLastError", reset_last_error),
    ("_xmlGetLastError", get_last_error),
    ("_xmlSetGenericErrorFunc", set_generic_error_func),
    ("_initGenericErrorDefaultFunc", init_generic_error_default_func),
    ("_xmlSetStructuredErrorFunc", set_structured_error_func),
    ("_xmlCtxtGetLastError", ctxt_get_last_error),
    ("_xmlNewComment", new_comment),
    ("_xmlNewTextLen", new_text_len),
    ("_xmlNewDocNode", new_doc_node),
    ("_xmlParseMemory", parse_memory),
    ("_xmlStrQEqual", str_qequal),
    ("_xmlCopyNamespace", copy_namespace),
    ("_xmlCopyDoc", copy_doc),
    ("_xmlCopyProp", copy_prop),
    ("_xmlCopyDtd", copy_dtd),
    ("_xmlFreeDtd", free_node_fn),
];

pub const DATA: &[(&str, DataFn)] = &[("_xmlFree", free_cell), ("_xmlIndentTreeOutput", indent_tree_output_cell), ("_xmlGenericErrorContext", generic_error_context_cell), ("_xmlSaveNoEmptyTags", no_empty_tags_cell), ("_xmlLastError", sax::last_error_cell)];

#[cfg(test)]
mod tests {
    fn record_error(m: &mut crate::Machine) {
        let (ctx, err): (u32, u32) = m.args();
        m.mem_mut().write_u32(ctx, err);
    }

    #[test]
    fn copy_doc_keeps_the_tree_and_attributes() {
        let mut b = crate::testbench::Bench::new();
        let xml = b"<r a='1'><b>x</b></r>";
        let buf = b.alloc(xml.len() as u32);
        b.write(buf, xml);
        let doc = b.call_u32("_xmlReadMemory", &[buf, xml.len() as u32, 0, 0, 0]);
        let copy = b.call_u32("_xmlCopyDoc", &[doc, 1]);
        assert_ne!(copy, doc);
        let root = b.call_u32("_xmlDocGetRootElement", &[copy]);
        let a = b.cstr("a");
        let v = b.call_u32("_xmlGetProp", &[root, a]);
        assert_eq!(b.read_cstr(v), "1");
        let text = b.call_u32("_xmlNodeGetContent", &[root]);
        assert_eq!(b.read_cstr(text), "x");
        b.call("_xmlFreeDoc", &[doc]);
        b.call("_xmlFreeDoc", &[copy]);
    }

    #[test]
    fn structured_error_handler_receives_parse_errors() {
        let mut b = crate::testbench::Bench::new();
        let slot = b.alloc(4);
        b.write(slot, &[0; 4]);
        let f = crate::dyld::host_fn_trampoline(&mut b.m, "test.record_xml_error", record_error);
        b.call("_xmlSetStructuredErrorFunc", &[slot, f]);
        let bad = b"<a><b></a>";
        let buf = b.alloc(bad.len() as u32);
        b.write(buf, bad);
        assert_eq!(b.call_u32("_xmlReadMemory", &[buf, bad.len() as u32, 0, 0, 0]), 0);
        let err = b.read_u32(slot);
        assert_ne!(err, 0);
        assert_eq!(err, b.call_u32("_xmlGetLastError", &[]));
        b.call("_xmlSetStructuredErrorFunc", &[0, 0]);
    }

    use super::*;
    use crate::testbench::Bench;

    fn names(b: &Bench, n: u32) -> Vec<String> {
        children(&b.m, n).into_iter().filter(|c| node_type(&b.m, *c) == ELEMENT).map(|c| node_name(&b.m, c)).collect()
    }

    #[test]
    fn html_parser_repairs_a_messy_snippet() {
        let mut b = Bench::new();
        let src = "<TITLE>T &amp; c</title><P class=x>one<br><Li>a<li>b &eacute;</ul><p>two";
        let buf = b.cstr(src);
        let doc = b.call_u32("_htmlReadMemory", &[buf, src.len() as u32, 0, 0, 0]);
        assert_ne!(doc, 0);
        assert_eq!(node_type(&b.m, doc), HTML_DOCUMENT);
        let root = b.call_u32("_xmlDocGetRootElement", &[doc]);
        assert_eq!(node_name(&b.m, root), "html");
        assert_eq!(names(&b, root), ["head", "body"]);
        let head = children(&b.m, root)[0];
        assert_eq!(string_value(&b.m, head), "T & c");
        let body = children(&b.m, root)[1];
        assert_eq!(names(&b, body), ["p", "p"]);
        let p = children(&b.m, body)[0];
        assert_eq!(names(&b, p), ["br", "li", "li"]);
        assert_eq!(string_value(&b.m, children(&b.m, p)[3]), "b \u{e9}");
        let class = b.cstr("class");
        let v = b.call_u32("_xmlGetProp", &[p, class]);
        assert_eq!(b.read_cstr(v), "x");
        b.call_u32("_xmlFreeDoc", &[doc]);
        let ctxt = b.call_u32("_htmlCreateMemoryParserCtxt", &[buf, src.len() as u32]);
        assert_eq!(b.call_u32("_htmlParseDocument", &[ctxt]), 0);
        let doc = b.read_u32(ctxt + 8);
        assert_ne!(doc, 0);
        b.call_u32("_htmlFreeParserCtxt", &[ctxt]);
        b.call_u32("_xmlFreeDoc", &[doc]);
    }

    #[test]
    fn save_to_buffer_round_trips_a_document() {
        let mut b = Bench::new();
        let src = "<a x=\"1\"><b>t&lt;</b><c/></a>";
        let buf = b.cstr(src);
        let doc = b.call_u32("_xmlReadMemory", &[buf, src.len() as u32, 0, 0, 0]);
        assert_ne!(doc, 0);
        let out = b.call_u32("_xmlBufferCreate", &[]);
        let save = b.call_u32("_xmlSaveToBuffer", &[out, 0, 2]);
        assert_eq!(b.call_u32("_xmlSaveDoc", &[save, doc]), 0);
        let written = b.call_u32("_xmlSaveClose", &[save]);
        let content = b.call_u32("_xmlBufferContent", &[out]);
        let text = b.read_cstr(content);
        assert_eq!(text, format!("{src}\n"));
        assert_eq!(written as usize, text.len());
        let again = b.call_u32("_xmlReadMemory", &[content, text.len() as u32, 0, 0, 0]);
        assert_ne!(again, 0);
        let root = b.call_u32("_xmlDocGetRootElement", &[again]);
        let copy = b.call_u32("_xmlDocCopyNode", &[root, doc, 1]);
        assert_eq!(rd(&b.m, copy, N_DOC), doc);
        assert_eq!(string_value(&b.m, copy), "t<");
        let name = b.call_u32("_xmlGetCharEncodingName", &[10]);
        assert_eq!(b.read_cstr(name), "ISO-8859-1");
    }
}

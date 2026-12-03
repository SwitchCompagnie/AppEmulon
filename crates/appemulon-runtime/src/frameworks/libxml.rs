use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;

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
}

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
    if t == DOCUMENT {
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
    crate::libc::write_stderr(format!("Entity: line 1: parser error : {msg}\n").as_bytes());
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
    let r = parse_to_doc(m, &bytes, None, 0);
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
        DOCUMENT => serialize_doc(m, n, format, out),
        _ => {}
    }
}

fn serialize_doc(m: &Machine, d: GuestPtr, format: bool, out: &mut String) {
    let v = rstr(m, rd(m, d, D_VERSION)).unwrap_or_else(|| "1.0".into());
    match rstr(m, rd(m, d, D_ENCODING)) {
        Some(e) => out.push_str(&format!("<?xml version=\"{v}\" encoding=\"{e}\"?>\n")),
        None => out.push_str(&format!("<?xml version=\"{v}\"?>\n")),
    }
    for c in children(m, d) {
        serialize(m, c, 0, format, out);
        out.push('\n');
    }
}

fn check_serializable(m: &mut Machine, n: GuestPtr) {
    let t = node_type(m, n);
    if !matches!(t, ELEMENT | TEXT | CDATA | COMMENT | PI | ATTRIBUTE | DOCUMENT) {
        m.crash(&format!("libxml2 serialization of node type {t} is not implemented yet"));
    }
    if t == ELEMENT || t == DOCUMENT {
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
    serialize_doc(m, d, format, &mut out);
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
        ELEMENT | ATTRIBUTE | DOCUMENT => {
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
    if n == 0 || matches!(node_type(m, n), TEXT | CDATA | COMMENT | DOCUMENT) {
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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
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
];

pub const DATA: &[(&str, DataFn)] = &[("_xmlFree", free_cell)];

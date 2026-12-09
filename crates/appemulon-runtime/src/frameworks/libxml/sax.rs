use super::{call_with_format, gstr, parse_html, parse_to_doc, rd, record_error, rstr, set_error, split_qname, wr, PNode, CTXT_SIZE};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use quick_xml::events::Event;
use quick_xml::Reader;

const SAX2_MAGIC: u32 = 0xDEED_BEAF;
const SAX_SIZE: u32 = 128;
const H_START_DOCUMENT: u32 = 48;
const H_END_DOCUMENT: u32 = 52;
const H_START_ELEMENT: u32 = 56;
const H_END_ELEMENT: u32 = 60;
const H_CHARACTERS: u32 = 68;
const H_IGNORABLE_WHITESPACE: u32 = 72;
const H_PI: u32 = 76;
const H_COMMENT: u32 = 80;
const H_ERROR: u32 = 88;
const H_CDATA: u32 = 100;
const H_INITIALIZED: u32 = 108;
const H_START_ELEMENT_NS: u32 = 116;
const H_END_ELEMENT_NS: u32 = 120;
const H_SERROR: u32 = 124;
const C_SAX: u32 = 0;
const C_USER_DATA: u32 = 4;
const C_MY_DOC: u32 = 8;
const C_WELL_FORMED: u32 = 12;
const C_ERR_NO: u32 = 84;
const ERR_USER_STOP: i32 = 111;

#[derive(Debug, Clone, PartialEq)]
pub enum Sax {
    StartDocument,
    EndDocument,
    Start(String, Vec<(String, String)>),
    End(String),
    Text(String),
    CData(String),
    Comment(String),
    Pi(String, String),
    Error(String, i32),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SaxStream {
    buf: Vec<u8>,
    pos: usize,
    stack: Vec<String>,
    started: bool,
    seen_root: bool,
    done: bool,
    failed: bool,
}

impl SaxStream {
    pub fn push_bytes(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
    }

    pub fn all_bytes(&self) -> &[u8] {
        &self.buf
    }

    fn event(&mut self, ev: Event, out: &mut Vec<Sax>) -> Result<(), (String, i32)> {
        if !self.started {
            self.started = true;
            out.push(Sax::StartDocument);
        }
        let attrs_of = |e: &quick_xml::events::BytesStart| -> Result<Vec<(String, String)>, (String, i32)> {
            let mut v = Vec::new();
            for a in e.attributes() {
                let a = a.map_err(|err| (err.to_string(), 65))?;
                let val = a.unescape_value().map_err(|err| (err.to_string(), 68))?.into_owned();
                v.push((String::from_utf8_lossy(a.key.as_ref()).into_owned(), val));
            }
            Ok(v)
        };
        match ev {
            Event::Start(_) | Event::Empty(_) if self.stack.is_empty() && self.seen_root => {
                return Err(("Extra content at the end of the document".into(), 5));
            }
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                out.push(Sax::Start(name.clone(), attrs_of(&e)?));
                self.stack.push(name);
                self.seen_root = true;
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                out.push(Sax::Start(name.clone(), attrs_of(&e)?));
                out.push(Sax::End(name));
                self.seen_root = true;
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                match self.stack.pop() {
                    Some(open) if open == name => out.push(Sax::End(name)),
                    Some(open) => return Err((format!("Opening and ending tag mismatch: {open} line 1 and {name}"), 76)),
                    None if self.seen_root => return Err(("Extra content at the end of the document".into(), 5)),
                    None => return Err(("StartTag: invalid element name".into(), 68)),
                }
            }
            Event::Text(t) => {
                if self.stack.is_empty() {
                    if t.iter().any(|b| !b.is_ascii_whitespace()) {
                        let msg = if self.seen_root { ("Extra content at the end of the document", 5) } else { ("Start tag expected, '<' not found", 4) };
                        return Err((msg.0.into(), msg.1));
                    }
                } else {
                    let s = t.unescape().map_err(|e| (e.to_string(), 26))?.into_owned();
                    if !s.is_empty() {
                        out.push(Sax::Text(s));
                    }
                }
            }
            Event::CData(c) => out.push(Sax::CData(String::from_utf8_lossy(&c.into_inner()).into_owned())),
            Event::Comment(c) => out.push(Sax::Comment(String::from_utf8_lossy(&c).into_owned())),
            Event::PI(p) => {
                let s = String::from_utf8_lossy(&p).into_owned();
                let (target, rest) = s.split_once(char::is_whitespace).map(|(a, b)| (a.to_string(), b.trim_start().to_string())).unwrap_or((s.clone(), String::new()));
                out.push(Sax::Pi(target, rest));
            }
            Event::Decl(_) | Event::DocType(_) | Event::Eof => {}
        }
        Ok(())
    }

    pub fn feed(&mut self, chunk: &[u8], terminate: bool) -> Vec<Sax> {
        let mut out = Vec::new();
        if self.done || self.failed {
            return out;
        }
        self.buf.extend_from_slice(chunk);
        let slice = self.buf[self.pos..].to_vec();
        let mut reader = Reader::from_reader(&slice[..]);
        reader.config_mut().trim_text(false);
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        let mut scratch = Vec::new();
        let mut good = 0usize;
        loop {
            match reader.read_event_into(&mut scratch) {
                Ok(Event::Eof) => break,
                Ok(ev) => {
                    if !terminate && matches!(ev, Event::Text(_)) && reader.buffer_position() as usize == slice.len() {
                        break;
                    }
                    let ev = ev.into_owned();
                    if let Err((msg, code)) = self.event(ev, &mut out) {
                        out.push(Sax::Error(msg, code));
                        self.failed = true;
                        return out;
                    }
                    good = reader.buffer_position() as usize;
                }
                Err(quick_xml::Error::Syntax(_)) if !terminate => break,
                Err(e) => {
                    let code = if matches!(e, quick_xml::Error::Syntax(_)) { 77 } else { 1 };
                    out.push(Sax::Error(e.to_string(), code));
                    self.failed = true;
                    return out;
                }
            }
            scratch.clear();
        }
        self.pos += good;
        if terminate {
            if let Some(open) = self.stack.last() {
                out.push(Sax::Error(format!("Premature end of data in tag {open} line 1"), 77));
                self.failed = true;
            } else if !self.seen_root {
                out.push(Sax::Error("Document is empty".into(), 4));
                self.failed = true;
            } else {
                out.push(Sax::EndDocument);
                self.done = true;
            }
        }
        out
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PushCtxt {
    stream: SaxStream,
    scopes: Vec<Vec<(Option<String>, String)>>,
    stopped: bool,
    html: bool,
}

fn handler(m: &Machine, c: GuestPtr, off: u32) -> GuestPtr {
    let sax = rd(m, c, C_SAX);
    if sax == 0 { 0 } else { rd(m, sax, off) }
}

fn is_sax2(m: &Machine, c: GuestPtr) -> bool {
    let sax = rd(m, c, C_SAX);
    sax != 0
        && rd(m, sax, H_INITIALIZED) == SAX2_MAGIC
        && (rd(m, sax, H_START_ELEMENT_NS) != 0 || rd(m, sax, H_END_ELEMENT_NS) != 0 || (rd(m, sax, H_START_ELEMENT) == 0 && rd(m, sax, H_END_ELEMENT) == 0))
}

fn call_text(m: &mut Machine, f: GuestPtr, user: GuestPtr, s: &str) {
    let p = gstr(m, s);
    m.call_guest(f, &[user, p, s.len() as u32]);
    m.heap.free(p);
}

fn lookup(scopes: &[Vec<(Option<String>, String)>], prefix: Option<&str>) -> Option<String> {
    if prefix == Some("xml") {
        return Some("http://www.w3.org/XML/1998/namespace".into());
    }
    scopes.iter().rev().flat_map(|s| s.iter().rev()).find(|(p, _)| p.as_deref() == prefix).map(|(_, u)| u.clone()).filter(|u| !u.is_empty())
}

fn start_ns(m: &mut Machine, f: GuestPtr, user: GuestPtr, name: &str, attrs: &[(String, String)], scopes: &mut Vec<Vec<(Option<String>, String)>>) {
    let mut decls = Vec::new();
    let mut plain = Vec::new();
    for (k, v) in attrs {
        if k == "xmlns" {
            decls.push((None, v.clone()));
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            decls.push((Some(p.to_string()), v.clone()));
        } else {
            plain.push((k.clone(), v.clone()));
        }
    }
    scopes.push(decls.clone());
    if f == 0 {
        return;
    }
    let mut owned = Vec::new();
    let mut opt = |m: &mut Machine, s: Option<&str>| match s {
        Some(s) => {
            let p = gstr(m, s);
            owned.push(p);
            p
        }
        None => 0,
    };
    let (prefix, local) = split_qname(name);
    let uri = lookup(scopes, prefix);
    let local_p = opt(m, Some(local));
    let prefix_p = opt(m, prefix);
    let uri_p = opt(m, uri.as_deref());
    let ns_arr = if decls.is_empty() { 0 } else { m.heap.alloc(decls.len() as u32 * 8) };
    for (i, (p, u)) in decls.iter().enumerate() {
        let pp = opt(m, p.as_deref());
        let up = opt(m, Some(u));
        m.mem_mut().write_u32(ns_arr + i as u32 * 8, pp);
        m.mem_mut().write_u32(ns_arr + i as u32 * 8 + 4, up);
    }
    let at_arr = if plain.is_empty() { 0 } else { m.heap.alloc(plain.len() as u32 * 20) };
    for (i, (k, v)) in plain.iter().enumerate() {
        let (ap, al) = split_qname(k);
        let auri = ap.and_then(|p| lookup(scopes, Some(p)));
        let lp = opt(m, Some(al));
        let pp = opt(m, ap);
        let up = opt(m, auri.as_deref());
        let vp = opt(m, Some(v));
        let base = at_arr + i as u32 * 20;
        for (k, w) in [lp, pp, up, vp, vp + v.len() as u32].iter().enumerate() {
            m.mem_mut().write_u32(base + k as u32 * 4, *w);
        }
    }
    m.call_guest(f, &[user, local_p, prefix_p, uri_p, decls.len() as u32, ns_arr, plain.len() as u32, 0, at_arr]);
    for p in owned.into_iter().chain([ns_arr, at_arr]) {
        if p != 0 {
            m.heap.free(p);
        }
    }
}

fn end_ns(m: &mut Machine, f: GuestPtr, user: GuestPtr, name: &str, scopes: &mut Vec<Vec<(Option<String>, String)>>) {
    if f != 0 {
        let (prefix, local) = split_qname(name);
        let uri = lookup(scopes, prefix);
        let lp = gstr(m, local);
        let pp = prefix.map(|p| gstr(m, p)).unwrap_or(0);
        let up = uri.as_deref().map(|u| gstr(m, u)).unwrap_or(0);
        m.call_guest(f, &[user, lp, pp, up]);
        for p in [lp, pp, up] {
            if p != 0 {
                m.heap.free(p);
            }
        }
    }
    scopes.pop();
}

fn start_sax1(m: &mut Machine, f: GuestPtr, user: GuestPtr, name: &str, attrs: &[(String, String)]) {
    if f == 0 {
        return;
    }
    let np = gstr(m, name);
    let mut strs = Vec::new();
    let arr = if attrs.is_empty() {
        0
    } else {
        let a = m.heap.alloc((attrs.len() as u32 * 2 + 1) * 4);
        for (i, (k, v)) in attrs.iter().enumerate() {
            let kp = gstr(m, k);
            let vp = gstr(m, v);
            m.mem_mut().write_u32(a + i as u32 * 8, kp);
            m.mem_mut().write_u32(a + i as u32 * 8 + 4, vp);
            strs.push(kp);
            strs.push(vp);
        }
        m.mem_mut().write_u32(a + attrs.len() as u32 * 8, 0);
        a
    };
    m.call_guest(f, &[user, np, arr]);
    for p in strs.into_iter().chain([np, arr]) {
        if p != 0 {
            m.heap.free(p);
        }
    }
}

fn report_error(m: &mut Machine, c: GuestPtr, user: GuestPtr, code: i32, msg: &str) {
    wr(m, c, C_WELL_FORMED, 0);
    wr(m, c, C_ERR_NO, code as u32);
    let structured = m.fw.libxml.structured_handler.0;
    let serror = if is_sax2_magic(m, c) { handler(m, c, H_SERROR) } else { 0 };
    let error = handler(m, c, H_ERROR);
    if serror == 0 && (structured != 0 || error == 0) {
        set_error(m, code, msg);
        return;
    }
    let text = record_error(m, code, msg);
    if serror != 0 {
        let e = m.fw.libxml.error;
        m.call_guest(serror, &[user, e]);
    } else {
        call_with_format(m, error, user, text);
    }
}

fn is_sax2_magic(m: &Machine, c: GuestPtr) -> bool {
    let sax = rd(m, c, C_SAX);
    sax != 0 && rd(m, sax, H_INITIALIZED) == SAX2_MAGIC
}

fn stopped(m: &Machine, c: GuestPtr) -> bool {
    m.fw.libxml.push.get(&c).is_none_or(|p| p.stopped)
}

fn dispatch(m: &mut Machine, c: GuestPtr, events: Vec<Sax>, scopes: &mut Vec<Vec<(Option<String>, String)>>) {
    let user = rd(m, c, C_USER_DATA);
    let sax2 = is_sax2(m, c);
    for ev in events {
        if stopped(m, c) {
            return;
        }
        match ev {
            Sax::StartDocument => {
                let f = handler(m, c, H_START_DOCUMENT);
                if f != 0 {
                    m.call_guest(f, &[user]);
                }
            }
            Sax::EndDocument => {
                let f = handler(m, c, H_END_DOCUMENT);
                if f != 0 {
                    m.call_guest(f, &[user]);
                }
            }
            Sax::Start(name, attrs) => {
                if sax2 {
                    let f = handler(m, c, H_START_ELEMENT_NS);
                    start_ns(m, f, user, &name, &attrs, scopes);
                } else {
                    let f = handler(m, c, H_START_ELEMENT);
                    start_sax1(m, f, user, &name, &attrs);
                }
            }
            Sax::End(name) => {
                if sax2 {
                    let f = handler(m, c, H_END_ELEMENT_NS);
                    end_ns(m, f, user, &name, scopes);
                } else {
                    let f = handler(m, c, H_END_ELEMENT);
                    if f != 0 {
                        let np = gstr(m, &name);
                        m.call_guest(f, &[user, np]);
                        m.heap.free(np);
                    }
                }
            }
            Sax::Text(s) => {
                let blank = s.bytes().all(|b| b.is_ascii_whitespace());
                let off = if blank && m.fw.libxml.drop_blanks { H_IGNORABLE_WHITESPACE } else { H_CHARACTERS };
                let f = handler(m, c, off);
                if f != 0 {
                    call_text(m, f, user, &s);
                }
            }
            Sax::CData(s) => {
                let f = match handler(m, c, H_CDATA) {
                    0 => handler(m, c, H_CHARACTERS),
                    f => f,
                };
                if f != 0 {
                    call_text(m, f, user, &s);
                }
            }
            Sax::Comment(s) => {
                let f = handler(m, c, H_COMMENT);
                if f != 0 {
                    let p = gstr(m, &s);
                    m.call_guest(f, &[user, p]);
                    m.heap.free(p);
                }
            }
            Sax::Pi(target, data) => {
                let f = handler(m, c, H_PI);
                if f != 0 {
                    let tp = gstr(m, &target);
                    let dp = if data.is_empty() { 0 } else { gstr(m, &data) };
                    m.call_guest(f, &[user, tp, dp]);
                    m.heap.free(tp);
                    if dp != 0 {
                        m.heap.free(dp);
                    }
                }
            }
            Sax::Error(msg, code) => report_error(m, c, user, code, &msg),
        }
    }
}

fn new_ctxt(m: &mut Machine, sax: GuestPtr, user: GuestPtr, html: bool) -> GuestPtr {
    let c = m.heap.alloc(CTXT_SIZE);
    m.mem_mut().fill(c, 0, CTXT_SIZE);
    if sax != 0 {
        let copy = m.heap.alloc(SAX_SIZE);
        let size = if rd(m, sax, H_INITIALIZED) == SAX2_MAGIC { SAX_SIZE } else { H_INITIALIZED };
        m.mem_mut().fill(copy, 0, SAX_SIZE);
        m.mem_mut().copy_within(sax, copy, size);
        wr(m, c, C_SAX, copy);
    }
    wr(m, c, C_USER_DATA, if user == 0 { c } else { user });
    wr(m, c, C_WELL_FORMED, 1);
    wr(m, c, 32, html as u32);
    m.fw.libxml.push.insert(c, PushCtxt { stream: SaxStream::default(), scopes: Vec::new(), stopped: false, html });
    c
}

pub fn free_ctxt(m: &mut Machine, c: GuestPtr) -> bool {
    if m.fw.libxml.push.remove(&c).is_none() {
        return false;
    }
    let sax = rd(m, c, C_SAX);
    if sax != 0 {
        m.heap.free(sax);
    }
    m.heap.free(c);
    true
}

fn run_chunk(m: &mut Machine, c: GuestPtr, chunk: &[u8], terminate: bool) -> i32 {
    let Some(mut p) = m.fw.libxml.push.remove(&c) else {
        m.crash(&format!("xmlParseChunk called with an invalid parser context {c:#x}"));
    };
    if p.stopped {
        m.fw.libxml.push.insert(c, p);
        return rd(m, c, C_ERR_NO) as i32;
    }
    let events = p.stream.feed(chunk, terminate);
    let mut scopes = std::mem::take(&mut p.scopes);
    let has_sax = rd(m, c, C_SAX) != 0;
    m.fw.libxml.push.insert(c, p);
    if has_sax {
        dispatch(m, c, events, &mut scopes);
    } else if let Some(Sax::Error(msg, code)) = events.iter().find(|e| matches!(e, Sax::Error(..))).cloned() {
        let user = rd(m, c, C_USER_DATA);
        report_error(m, c, user, code, &msg);
    } else if terminate {
        let bytes = m.fw.libxml.push.get(&c).map(|p| p.stream.all_bytes().to_vec()).unwrap_or_default();
        let options = super::legacy_options(m);
        let doc = parse_to_doc(m, &bytes, None, options);
        wr(m, c, C_MY_DOC, doc);
        if doc == 0 {
            wr(m, c, C_WELL_FORMED, 0);
        }
    }
    if let Some(p) = m.fw.libxml.push.get_mut(&c) {
        p.scopes = scopes;
    }
    rd(m, c, C_ERR_NO) as i32
}

fn create_push_parser_ctxt(m: &mut Machine) {
    let (sax, user, chunk, size, _filename): (GuestPtr, GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let c = new_ctxt(m, sax, user, false);
    if chunk != 0 && size > 0 {
        let bytes = m.mem().bytes(chunk, size as u32).to_vec();
        if let Some(p) = m.fw.libxml.push.get_mut(&c) {
            p.stream.push_bytes(&bytes);
        }
    }
    m.ret_u32(c);
}

fn parse_chunk(m: &mut Machine) {
    let (c, chunk, size, terminate): (GuestPtr, GuestPtr, i32, i32) = m.args();
    let bytes = if chunk != 0 && size > 0 { m.mem().bytes(chunk, size as u32).to_vec() } else { Vec::new() };
    let r = run_chunk(m, c, &bytes, terminate != 0);
    m.ret_i32(r);
}

fn stop_parser(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    if let Some(p) = m.fw.libxml.push.get_mut(&c) {
        p.stopped = true;
        wr(m, c, C_ERR_NO, ERR_USER_STOP as u32);
        wr(m, c, C_WELL_FORMED, 0);
    }
}

fn sax_user_parse_memory(m: &mut Machine) {
    let (sax, user, buffer, size): (GuestPtr, GuestPtr, GuestPtr, i32) = m.args();
    let bytes = if buffer != 0 && size > 0 { m.mem().bytes(buffer, size as u32).to_vec() } else { Vec::new() };
    let c = new_ctxt(m, sax, user, false);
    run_chunk(m, c, &bytes, true);
    let r = if rd(m, c, C_WELL_FORMED) != 0 {
        0
    } else {
        match rd(m, c, C_ERR_NO) as i32 {
            0 => -1,
            e => e,
        }
    };
    free_ctxt(m, c);
    m.ret_i32(r);
}

fn html_events(nodes: &[PNode], out: &mut Vec<Sax>) {
    for n in nodes {
        match n {
            PNode::Elem(name, attrs, kids) => {
                out.push(Sax::Start(name.clone(), attrs.clone()));
                html_events(kids, out);
                out.push(Sax::End(name.clone()));
            }
            PNode::Text(t) => out.push(Sax::Text(t.clone())),
            PNode::CData(t) => out.push(Sax::CData(t.clone())),
            PNode::Comment(t) => out.push(Sax::Comment(t.clone())),
            PNode::Pi(a, b) => out.push(Sax::Pi(a.clone(), b.clone())),
        }
    }
}

fn html_sax_parse_doc(m: &mut Machine) {
    let (cur, encoding, sax, user): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if cur == 0 {
        m.ret_u32(0);
        return;
    }
    let bytes = m.mem().cstr_bytes(cur).to_vec();
    let enc = rstr(m, encoding);
    if sax == 0 {
        let r = super::html_to_doc(m, &bytes, None, enc, 0);
        m.ret_u32(r);
        return;
    }
    let text = super::html_text(&bytes, enc.as_deref());
    let top = parse_html(&text, true);
    let mut events = vec![Sax::StartDocument];
    if top.is_empty() {
        events.push(Sax::Error("Document is empty".into(), 4));
    } else {
        html_events(&top, &mut events);
        events.push(Sax::EndDocument);
    }
    let c = new_ctxt(m, sax, user, true);
    let mut scopes = Vec::new();
    dispatch(m, c, events, &mut scopes);
    free_ctxt(m, c);
    m.ret_u32(0);
}

fn predefined(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "apos" => Some('\''),
        "quot" => Some('"'),
        _ => None,
    }
}

pub fn decode_entities(src: &[u8], what: u32, ends: [u8; 3]) -> (Vec<u8>, Vec<String>) {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if c != 0 && ends.contains(&c) {
            break;
        }
        let tail = &src[i..];
        let semi = tail.iter().position(|&b| b == b';');
        if c == b'&' && tail.get(1) == Some(&b'#') {
            let Some(e) = semi else {
                errors.push("CharRef: invalid decimal value".into());
                break;
            };
            let body = String::from_utf8_lossy(&tail[2..e]).into_owned();
            let v = match body.strip_prefix('x') {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => body.parse::<u32>().ok(),
            };
            match v.and_then(char::from_u32).filter(|ch| *ch != '\0') {
                Some(ch) => out.extend_from_slice(ch.encode_utf8(&mut [0u8; 4]).as_bytes()),
                None => errors.push(format!("xmlParseStringCharRef: invalid xmlChar value {}", v.unwrap_or(0))),
            }
            i += e + 1;
        } else if c == b'&' && what & 1 != 0 {
            let Some(e) = semi else {
                errors.push("xmlParseStringEntityRef: no name".into());
                break;
            };
            let name = String::from_utf8_lossy(&tail[1..e]).into_owned();
            match predefined(&name) {
                Some(ch) => out.push(ch as u8),
                None => errors.push(format!("Entity '{name}' not defined")),
            }
            i += e + 1;
        } else if c == b'%' && what & 2 != 0 {
            let Some(e) = semi else {
                errors.push("xmlParseStringPEReference: no name".into());
                break;
            };
            let name = String::from_utf8_lossy(&tail[1..e]).into_owned();
            errors.push(format!("PEReference: %{name}; not found"));
            i += e + 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    (out, errors)
}

fn string_len_decode_entities(m: &mut Machine) {
    let (_ctxt, s, len, what, end, end2, end3): (GuestPtr, GuestPtr, i32, u32, u8, u8, u8) = m.args();
    if s == 0 || len < 0 {
        m.ret_u32(0);
        return;
    }
    let src = m.mem().bytes(s, len as u32).to_vec();
    let (out, errors) = decode_entities(&src, what, [end, end2, end3]);
    for e in errors {
        set_error(m, 26, &e);
    }
    let p = m.heap.alloc(out.len() as u32 + 1);
    m.mem_mut().write_bytes(p, &out);
    m.mem_mut().write_u8(p + out.len() as u32, 0);
    m.ret_u32(p);
}

pub fn last_error_cell(m: &mut Machine) -> GuestPtr {
    if m.fw.libxml.error == 0 {
        let e = m.alloc_static(52);
        m.mem_mut().fill(e, 0, 52);
        m.fw.libxml.error = e;
    }
    m.fw.libxml.error
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_xmlCreatePushParserCtxt", create_push_parser_ctxt),
    ("_xmlParseChunk", parse_chunk),
    ("_xmlStopParser", stop_parser),
    ("_xmlSAXUserParseMemory", sax_user_parse_memory),
    ("_htmlSAXParseDoc", html_sax_parse_doc),
    ("_xmlStringLenDecodeEntities", string_len_decode_entities),
];

#[cfg(test)]
mod tests {
    use super::{decode_entities, Sax, SaxStream};
    use crate::testbench::Bench;
    use std::cell::RefCell;

    thread_local! {
        static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn log(s: String) {
        LOG.with(|l| l.borrow_mut().push(s));
    }

    fn on_start(m: &mut crate::Machine) {
        let (_u, name, attrs): (u32, u32, u32) = m.args();
        let mut s = format!("<{}", m.mem().cstr(name));
        if attrs != 0 {
            let mut i = 0;
            while m.mem().read_u32(attrs + i * 4) != 0 {
                s.push_str(&format!(" {}={}", m.mem().cstr(m.mem().read_u32(attrs + i * 4)), m.mem().cstr(m.mem().read_u32(attrs + i * 4 + 4))));
                i += 2;
            }
        }
        log(s);
    }

    fn on_end(m: &mut crate::Machine) {
        let (_u, name): (u32, u32) = m.args();
        log(format!("</{}", m.mem().cstr(name)));
    }

    fn on_chars(m: &mut crate::Machine) {
        let (_u, p, n): (u32, u32, u32) = m.args();
        log(format!("#{}", String::from_utf8_lossy(m.mem().bytes(p, n))));
    }

    fn on_start_ns(m: &mut crate::Machine) {
        let (_u, local, _prefix, uri, nns, _ns, nattr, _def, attrs): (u32, u32, u32, u32, u32, u32, u32, u32, u32) = m.args();
        let uri = if uri == 0 { "-".to_string() } else { m.mem().cstr(uri) };
        let mut s = format!("<{}@{} ns={nns}", m.mem().cstr(local), uri);
        for i in 0..nattr {
            let base = attrs + i * 20;
            let v = m.mem().read_u32(base + 12);
            let e = m.mem().read_u32(base + 16);
            s.push_str(&format!(" {}={}", m.mem().cstr(m.mem().read_u32(base)), String::from_utf8_lossy(m.mem().bytes(v, e - v))));
        }
        log(s);
    }

    fn on_stop(m: &mut crate::Machine) {
        log("stop".into());
        super::stop_parser(m);
    }

    fn handler(b: &mut Bench, start: u32, sax2: bool) -> u32 {
        let h = b.alloc(128);
        b.write(h, &[0; 128]);
        let end = crate::dyld::host_fn_trampoline(&mut b.m, "test.sax_end", on_end);
        let chars = crate::dyld::host_fn_trampoline(&mut b.m, "test.sax_chars", on_chars);
        b.write(h + if sax2 { 116 } else { 56 }, &start.to_le_bytes());
        if !sax2 {
            b.write(h + 60, &end.to_le_bytes());
        } else {
            b.write(h + 108, &0xDEED_BEAFu32.to_le_bytes());
        }
        b.write(h + 68, &chars.to_le_bytes());
        h
    }

    fn take() -> Vec<String> {
        LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    #[test]
    fn stream_waits_for_complete_markup() {
        let mut s = SaxStream::default();
        assert_eq!(s.feed(b"<?xml version='1.0'?><root a='1'><it", false), vec![Sax::StartDocument, Sax::Start("root".into(), vec![("a".into(), "1".into())])]);
        assert_eq!(s.feed(b"em>x &amp; y</item><!-- c", false), vec![Sax::Start("item".into(), vec![]), Sax::Text("x & y".into()), Sax::End("item".into())]);
        assert_eq!(s.feed(b" --></root>", true), vec![Sax::Comment(" c ".into()), Sax::End("root".into()), Sax::EndDocument]);
        let mut bad = SaxStream::default();
        let ev = bad.feed(b"<a><b></a>", true);
        assert!(matches!(ev.last(), Some(Sax::Error(_, 76))));
        let mut short = SaxStream::default();
        assert!(matches!(short.feed(b"<a><b/>", true).last(), Some(Sax::Error(_, 77))));
    }

    #[test]
    fn decodes_entities_until_a_stop_char() {
        let (out, errs) = decode_entities(b"a&lt;b&#65;&#x42;&foo;c\"rest", 1, [b'"', 0, 0]);
        assert_eq!(out, b"a<bABc");
        assert_eq!(errs.len(), 1);
        let (raw, _) = decode_entities(b"&amp;&#33;", 0, [0, 0, 0]);
        assert_eq!(raw, b"&amp;!");
    }

    #[test]
    fn push_parser_calls_sax1_handlers_per_chunk() {
        let mut b = Bench::new();
        let start = crate::dyld::host_fn_trampoline(&mut b.m, "test.sax_start", on_start);
        let h = handler(&mut b, start, false);
        let ctxt = b.call_u32("_xmlCreatePushParserCtxt", &[h, 0, 0, 0, 0]);
        take();
        let a = b.bytes(b"<r k=\"v\"><x>hi</x");
        assert_eq!(b.call_u32("_xmlParseChunk", &[ctxt, a, 17, 0]), 0);
        assert_eq!(take(), vec!["<r k=v", "<x", "#hi"]);
        let c = b.bytes(b"></r>");
        assert_eq!(b.call_u32("_xmlParseChunk", &[ctxt, c, 5, 1]), 0);
        assert_eq!(take(), vec!["</x", "</r"]);
        b.call_u32("_xmlFreeParserCtxt", &[ctxt]);
    }

    #[test]
    fn sax2_reports_namespaces_and_stop_parser_halts() {
        let mut b = Bench::new();
        let start = crate::dyld::host_fn_trampoline(&mut b.m, "test.sax_start_ns", on_start_ns);
        let h = handler(&mut b, start, true);
        let xml = b"<a xmlns='urn:a' xmlns:p='urn:p'><p:b p:c='1' d='2'/></a>";
        let buf = b.bytes(xml);
        take();
        assert_eq!(b.call_u32("_xmlSAXUserParseMemory", &[h, 0, buf, xml.len() as u32]), 0);
        assert_eq!(take(), vec!["<a@urn:a ns=2", "<b@urn:p ns=0 c=1 d=2"]);
        let stop = crate::dyld::host_fn_trampoline(&mut b.m, "test.sax_stop", on_stop);
        let h1 = handler(&mut b, stop, false);
        let ctxt = b.call_u32("_xmlCreatePushParserCtxt", &[h1, 0, 0, 0, 0]);
        let doc = b.bytes(b"<a><b/>text</a>");
        assert_eq!(b.call_u32("_xmlParseChunk", &[ctxt, doc, 15, 1]), 111);
        assert_eq!(take(), vec!["stop"]);
        b.call_u32("_xmlFreeParserCtxt", &[ctxt]);
    }

    #[test]
    fn push_parser_without_sax_builds_a_document() {
        let mut b = Bench::new();
        let ctxt = b.call_u32("_xmlCreatePushParserCtxt", &[0, 0, 0, 0, 0]);
        let x = b.bytes(b"<r><c>1</c></r>");
        assert_eq!(b.call_u32("_xmlParseChunk", &[ctxt, x, 15, 1]), 0);
        let doc = b.read_u32(ctxt + 8);
        assert_ne!(doc, 0);
        let root = b.call_u32("_xmlDocGetRootElement", &[doc]);
        assert_eq!(super::super::node_name(&b.m, root), "r");
        b.call_u32("_xmlFreeDoc", &[doc]);
        b.call_u32("_xmlFreeParserCtxt", &[ctxt]);
    }
}

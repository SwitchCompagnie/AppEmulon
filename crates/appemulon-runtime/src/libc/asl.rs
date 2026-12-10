use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use crate::abi::VaList;
use super::stdlib::exe_name;

const TYPE_MSG: u32 = 0;
const TYPE_QUERY: u32 = 1;
const OP_MASK: u32 = 0x7;
const OP_EQUAL: u32 = 0x1;
const OP_CASEFOLD: u32 = 0x10;
const OP_PREFIX: u32 = 0x20;
const OP_SUFFIX: u32 = 0x40;
const OP_SUBSTRING: u32 = 0x60;
const OP_NUMERIC: u32 = 0x80;
const OP_REGEX: u32 = 0x100;

#[derive(serde::Serialize, serde::Deserialize)]
struct Msg {
    pairs: Vec<(String, String, u32)>,
    strings: Vec<GuestPtr>,
    #[serde(default)]
    query: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    log: Vec<Vec<(String, String)>>,
    msgs: HashMap<GuestPtr, Msg>,
    responses: HashMap<GuestPtr, (Vec<GuestPtr>, usize)>,
    clients: HashMap<GuestPtr, (String, String, u32)>,
    #[serde(default)]
    filters: HashMap<GuestPtr, u32>,
    #[serde(default)]
    outputs: HashMap<GuestPtr, Vec<OutputFile>>,
    #[serde(default)]
    ident: GuestPtr,
}

const DEFAULT_FILTER: u32 = 0x3f;

fn filter_of(m: &Machine, client: GuestPtr) -> u32 {
    m.fw.libc.asl.filters.get(&client).copied().unwrap_or(DEFAULT_FILTER)
}

fn asl_set_filter(m: &mut Machine) {
    let (client, filter): (GuestPtr, u32) = m.args();
    let previous = filter_of(m, client);
    m.fw.libc.asl.filters.insert(client, filter);
    m.ret_u32(previous);
}

pub fn record(m: &mut Machine, message: &str) {
    let sender = m.bundle.executable_name().to_string();
    record_entry(m, message, 4, sender, "user".to_string());
}

fn record_entry(m: &mut Machine, message: &str, level: u32, sender: String, facility: String) {
    let entry = build_entry(m, message, level, sender, facility);
    m.fw.libc.asl.log.push(entry);
}

fn build_entry(m: &mut Machine, message: &str, level: u32, sender: String, facility: String) -> Vec<(String, String)> {
    let now = crate::clock::unix_now().max(0.0) as u64;
    let id = m.fw.libc.asl.log.len() + 1;
    let entry = vec![
        ("ASLMessageID".to_string(), id.to_string()),
        ("Time".to_string(), now.to_string()),
        ("Host".to_string(), "localhost".to_string()),
        ("Sender".to_string(), sender),
        ("Facility".to_string(), facility),
        ("PID".to_string(), "4242".to_string()),
        ("UID".to_string(), "501".to_string()),
        ("GID".to_string(), "501".to_string()),
        ("Level".to_string(), level.to_string()),
        ("Message".to_string(), message.to_string()),
    ];
    entry
}

fn asl_open(m: &mut Machine) {
    let (ident, facility, opts): (GuestPtr, GuestPtr, u32) = m.args();
    let sender = if ident == 0 { m.bundle.executable_name().to_string() } else { m.mem().cstr(ident) };
    let facility = if facility == 0 { "user".to_string() } else { m.mem().cstr(facility) };
    let h = m.heap.alloc(4);
    m.fw.libc.asl.clients.insert(h, (sender, facility, opts));
    m.ret_u32(h);
}

fn asl_close(m: &mut Machine) {
    let (client,): (GuestPtr,) = m.args();
    close_client(m, client);
}

fn close_client(m: &mut Machine, client: GuestPtr) {
    m.fw.libc.asl.filters.remove(&client);
    m.fw.libc.asl.outputs.remove(&client);
    if m.fw.libc.asl.clients.remove(&client).is_some() {
        m.heap.free(client);
    }
}

fn asl_log(m: &mut Machine) {
    let (client, _msg, level, fmt, va): (GuestPtr, GuestPtr, u32, GuestPtr, crate::abi::VaList) = m.args();
    log_with(m, client, level, fmt, va);
}

fn asl_log_message(m: &mut Machine) {
    let (level, fmt, va): (u32, GuestPtr, crate::abi::VaList) = m.args();
    log_with(m, 0, level, fmt, va);
}

fn log_with(m: &mut Machine, client: GuestPtr, level: u32, fmt: GuestPtr, mut va: crate::abi::VaList) {
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let text = String::from_utf8_lossy(&super::printf::format(m, &f, &mut va, true)).into_owned();
    let (sender, facility, opts) = m.fw.libc.asl.clients.get(&client).cloned().unwrap_or_else(|| (m.bundle.executable_name().to_string(), "user".to_string(), 0));
    if opts & 1 != 0 {
        super::write_stderr(format!("{sender}: {text}\n").as_bytes());
    }
    let entry = build_entry(m, &text, level, sender, facility);
    write_outputs(m, client, level, &entry);
    if level < 32 && (filter_of(m, client) >> level) & 1 != 0 {
        m.fw.libc.asl.log.push(entry);
    }
    m.ret_i32(0);
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct OutputFile {
    fd: i32,
    message_format: String,
    time_format: String,
    filter: u32,
}

const LEVEL_NAMES: &[&str] = &["Emergency", "Alert", "Critical", "Error", "Warning", "Notice", "Info", "Debug"];

fn expand_message_format(format: &str) -> Option<String> {
    Some(match format {
        "raw" => "$Message".to_string(),
        "std" => "$((Time)(lcl)) $(Host) $(Sender)[$(PID)] <$((Level)(str))>: $Message".to_string(),
        "bsd" => "$((Time)(lcl)) $(Host) $(Sender)[$(PID)]: $Message".to_string(),
        "xml" => return None,
        other => other.to_string(),
    })
}

fn format_time(m: &mut Machine, secs: i64, style: &str) -> String {
    let offset = match style {
        "sec" | "raw" => return secs.to_string(),
        "utc" | "zulu" | "Z" => 0,
        _ => {
            let zone = crate::foundation::timezone::system_zone(m);
            let data = crate::foundation::timezone::data_of(m, zone);
            data.offset_at((secs - 978_307_200) as f64) as i64
        }
    };
    let Some(t) = chrono::DateTime::from_timestamp(secs + offset, 0).map(|d| d.naive_utc()) else {
        return secs.to_string();
    };
    if offset == 0 && style != "lcl" && style != "local" {
        t.format("%Y-%m-%d %H:%M:%SZ").to_string()
    } else {
        t.format("%b %e %H:%M:%S").to_string()
    }
}

fn entry_value(m: &mut Machine, entry: &[(String, String)], key: &str, style: Option<&str>, time_format: &str) -> String {
    let value = entry.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default();
    match key {
        "Time" => {
            let secs = value.parse::<i64>().unwrap_or(0);
            format_time(m, secs, style.unwrap_or(time_format))
        }
        "Level" if style == Some("str") => {
            let n = value.parse::<usize>().unwrap_or(7);
            LEVEL_NAMES.get(n).copied().unwrap_or("Debug").to_string()
        }
        _ => value,
    }
}

fn render_output(m: &mut Machine, format: &str, time_format: &str, entry: &[(String, String)]) -> String {
    let chars: Vec<char> = format.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push(match chars[i + 1] {
                'n' => '\n',
                't' => '\t',
                other => other,
            });
            i += 2;
            continue;
        }
        if c != '$' || i + 1 >= chars.len() {
            out.push(c);
            i += 1;
            continue;
        }
        if chars[i + 1] == '$' {
            out.push('$');
            i += 2;
            continue;
        }
        if chars[i + 1] == '(' && chars.get(i + 2) == Some(&'(') {
            let rest: String = chars[i + 3..].iter().collect();
            let parsed = rest.split_once(")(").and_then(|(key, tail)| tail.split_once("))").map(|(style, _)| (key.to_string(), style.to_string())));
            if let Some((key, style)) = parsed {
                let v = entry_value(m, entry, &key, Some(&style), time_format);
                out.push_str(&v);
                i += 3 + key.chars().count() + 2 + style.chars().count() + 2;
                continue;
            }
        } else if chars[i + 1] == '(' {
            let rest: String = chars[i + 2..].iter().collect();
            if let Some((key, _)) = rest.split_once(')') {
                let v = entry_value(m, entry, key, None, time_format);
                out.push_str(&v);
                i += 2 + key.chars().count() + 1;
                continue;
            }
        } else {
            let key: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '_').collect();
            if !key.is_empty() {
                let v = entry_value(m, entry, &key, None, time_format);
                out.push_str(&v);
                i += 1 + key.len();
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn write_outputs(m: &mut Machine, client: GuestPtr, level: u32, entry: &[(String, String)]) {
    let outputs = m.fw.libc.asl.outputs.get(&client).cloned().unwrap_or_default();
    if outputs.is_empty() {
        return;
    }
    for o in outputs {
        if level >= 32 || (o.filter >> level) & 1 == 0 {
            continue;
        }
        let mut line = render_output(m, &o.message_format, &o.time_format, entry);
        if !line.ends_with('\n') {
            line.push('\n');
        }
        super::posix::write_fd(m, o.fd, line.as_bytes());
    }
}

fn asl_add_output_file(m: &mut Machine) {
    let (client, fd, mfmt, tfmt, filter, _encoding): (GuestPtr, i32, GuestPtr, GuestPtr, u32, u32) = m.args();
    let mfmt = if mfmt == 0 { "std".to_string() } else { m.mem().cstr(mfmt) };
    let Some(message_format) = expand_message_format(&mfmt) else {
        m.crash("asl_add_output_file: the xml message format is not implemented yet");
    };
    let time_format = if tfmt == 0 { "lcl".to_string() } else { m.mem().cstr(tfmt) };
    let list = m.fw.libc.asl.outputs.entry(client).or_default();
    list.retain(|o| o.fd != fd);
    list.push(OutputFile { fd, message_format, time_format, filter });
    m.ret_i32(0);
}

fn asl_add_log_file(m: &mut Machine) {
    let (client, fd): (GuestPtr, i32) = m.args();
    let list = m.fw.libc.asl.outputs.entry(client).or_default();
    list.retain(|o| o.fd != fd);
    list.push(OutputFile { fd, message_format: expand_message_format("std").unwrap_or_default(), time_format: "lcl".to_string(), filter: 0xff });
    m.ret_i32(0);
}

fn asl_remove_output_file(m: &mut Machine) {
    let (client, fd): (GuestPtr, i32) = m.args();
    let removed = match m.fw.libc.asl.outputs.get_mut(&client) {
        Some(list) => {
            let before = list.len();
            list.retain(|o| o.fd != fd);
            before != list.len()
        }
        None => false,
    };
    m.ret_i32(if removed { 0 } else { -1 });
}

fn new_msg(m: &mut Machine, pairs: Vec<(String, String, u32)>, query: bool) -> GuestPtr {
    let h = m.heap.alloc(4);
    m.fw.libc.asl.msgs.insert(h, Msg { pairs, strings: Vec::new(), query });
    h
}

fn free_msg(m: &mut Machine, h: GuestPtr) {
    if let Some(msg) = m.fw.libc.asl.msgs.remove(&h) {
        for p in msg.strings {
            m.heap.free(p);
        }
        m.heap.free(h);
    }
}

fn asl_new(m: &mut Machine) {
    let (kind,): (u32,) = m.args();
    if kind != TYPE_MSG && kind != TYPE_QUERY {
        m.ret_u32(0);
        return;
    }
    let h = new_msg(m, Vec::new(), kind == TYPE_QUERY);
    m.ret_u32(h);
}

fn asl_free(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    free_msg(m, h);
}

fn asl_set_query(m: &mut Machine) {
    let (h, key, value, op): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let r = set_pair(m, h, key, value, op);
    m.ret_i32(r);
}

fn asl_set(m: &mut Machine) {
    let (h, key, value): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let op = if m.fw.libc.asl.msgs.get(&h).is_some_and(|msg| msg.query) { OP_EQUAL } else { 0 };
    let r = set_pair(m, h, key, value, op);
    m.ret_i32(r);
}

fn set_pair(m: &mut Machine, h: GuestPtr, key: GuestPtr, value: GuestPtr, op: u32) -> i32 {
    if key == 0 || !m.fw.libc.asl.msgs.contains_key(&h) {
        return -1;
    }
    if op & OP_REGEX != 0 {
        m.crash("asl_set_query with ASL_QUERY_OP_REGEX is not implemented yet");
    }
    let k = m.mem().cstr(key);
    let v = if value == 0 { String::new() } else { m.mem().cstr(value) };
    if let Some(msg) = m.fw.libc.asl.msgs.get_mut(&h) {
        msg.pairs.retain(|(pk, _, _)| *pk != k);
        msg.pairs.push((k, v, op));
    }
    0
}

fn matches(entry: &[(String, String)], query: &[(String, String, u32)]) -> bool {
    query.iter().all(|(key, want, op)| {
        let have = entry.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        let cmp = op & OP_MASK;
        if cmp == 7 || cmp == 0 {
            return have.is_some();
        }
        let Some(have) = have else { return false };
        if op & OP_NUMERIC != 0 {
            let (Ok(a), Ok(b)) = (have.trim().parse::<i64>(), want.trim().parse::<i64>()) else { return false };
            return match cmp {
                1 => a == b,
                2 => a > b,
                3 => a >= b,
                4 => a < b,
                5 => a <= b,
                _ => a != b,
            };
        }
        let (a, b) = if op & OP_CASEFOLD != 0 { (have.to_lowercase(), want.to_lowercase()) } else { (have.to_string(), want.clone()) };
        let hit = match op & OP_SUBSTRING {
            OP_PREFIX => a.starts_with(&b),
            OP_SUFFIX => a.ends_with(&b),
            OP_SUBSTRING => a.contains(&b),
            _ => match cmp {
                1 => a == b,
                2 => a > b,
                3 => a >= b,
                4 => a < b,
                5 => a <= b,
                _ => a != b,
            },
        };
        if op & OP_SUBSTRING != 0 && cmp == 6 {
            !hit
        } else {
            hit
        }
    })
}

fn asl_search(m: &mut Machine) {
    let (_client, q): (GuestPtr, GuestPtr) = m.args();
    let query = match m.fw.libc.asl.msgs.get(&q) {
        Some(msg) => msg.pairs.clone(),
        None if q == 0 => Vec::new(),
        None => {
            m.ret_u32(0);
            return;
        }
    };
    let hits: Vec<Vec<(String, String)>> = m.fw.libc.asl.log.iter().filter(|e| matches(e, &query)).cloned().collect();
    let mut handles = Vec::with_capacity(hits.len());
    for e in hits {
        let pairs = e.into_iter().map(|(k, v)| (k, v, 0)).collect();
        handles.push(new_msg(m, pairs, false));
    }
    let r = m.heap.alloc(4);
    m.fw.libc.asl.responses.insert(r, (handles, 0));
    m.ret_u32(r);
}

fn advance_response(m: &mut Machine, r: GuestPtr) -> GuestPtr {
    let next = m.fw.libc.asl.responses.get_mut(&r).and_then(|(list, pos)| {
        let h = list.get(*pos).copied();
        *pos += 1;
        h
    });
    next.unwrap_or(0)
}

fn response_next(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let next = advance_response(m, r);
    m.ret_u32(next);
}

fn free_response(m: &mut Machine, r: GuestPtr) {
    if let Some((list, _)) = m.fw.libc.asl.responses.remove(&r) {
        for h in list {
            free_msg(m, h);
        }
        m.heap.free(r);
    }
}

fn response_free(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    free_response(m, r);
}

fn asl_next(m: &mut Machine) {
    let (obj,): (GuestPtr,) = m.args();
    let next = advance_response(m, obj);
    m.ret_u32(next);
}

fn asl_release(m: &mut Machine) {
    let (obj,): (GuestPtr,) = m.args();
    if m.fw.libc.asl.msgs.contains_key(&obj) {
        free_msg(m, obj);
    } else if m.fw.libc.asl.responses.contains_key(&obj) {
        free_response(m, obj);
    } else if m.fw.libc.asl.clients.contains_key(&obj) {
        close_client(m, obj);
    }
}

fn keep_string(m: &mut Machine, h: GuestPtr, s: &str) -> GuestPtr {
    let p = m.heap.alloc(s.len() as u32 + 1);
    m.mem_mut().write_cstr(p, s.as_bytes());
    if let Some(msg) = m.fw.libc.asl.msgs.get_mut(&h) {
        msg.strings.push(p);
    }
    p
}

fn asl_get(m: &mut Machine) {
    let (h, key): (GuestPtr, GuestPtr) = m.args();
    if key == 0 {
        m.ret_u32(0);
        return;
    }
    let k = m.mem().cstr(key);
    let v = m.fw.libc.asl.msgs.get(&h).and_then(|msg| msg.pairs.iter().find(|(pk, _, _)| *pk == k).map(|(_, v, _)| v.clone()));
    let r = match v {
        Some(v) => keep_string(m, h, &v),
        None => 0,
    };
    m.ret_u32(r);
}

fn asl_key(m: &mut Machine) {
    let (h, n): (GuestPtr, u32) = m.args();
    let k = m.fw.libc.asl.msgs.get(&h).and_then(|msg| msg.pairs.get(n as usize).map(|(k, _, _)| k.clone()));
    let r = match k {
        Some(k) => keep_string(m, h, &k),
        None => 0,
    };
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_asl_new", asl_new),
    ("_asl_open", asl_open),
    ("_asl_close", asl_close),
    ("_asl_log", asl_log),
    ("_asl_log_message", asl_log_message),
    ("_asl_set_filter", asl_set_filter),
    ("_asl_add_output_file", asl_add_output_file),
    ("_asl_add_log_file", asl_add_log_file),
    ("_asl_remove_output_file", asl_remove_output_file),
    ("_asl_free", asl_free),
    ("_asl_release", asl_release),
    ("_asl_set", asl_set),
    ("_asl_next", asl_next),
    ("_asl_set_query", asl_set_query),
    ("_asl_search", asl_search),
    ("_aslresponse_next", response_next),
    ("_aslresponse_free", response_free),
    ("_asl_get", asl_get),
    ("_asl_key", asl_key),
    ("_syslog", syslog),
    ("_openlog", openlog),
    ("_closelog", closelog),
];

fn openlog(m: &mut Machine) {
    let (ident, _option, _facility): (GuestPtr, i32, i32) = m.args();
    m.fw.libc.asl.ident = ident;
}

fn closelog(m: &mut Machine) {
    m.fw.libc.asl.ident = 0;
}

fn syslog(m: &mut Machine) {
    let (_prio, fmt, mut va): (i32, GuestPtr, VaList) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let mut out = super::printf::format(m, &f, &mut va, false);
    let ident = m.fw.libc.asl.ident;
    let name = if ident == 0 { exe_name(m) } else { m.mem().cstr(ident) };
    let mut line = format!("{name}[4242] ").into_bytes();
    line.append(&mut out);
    if line.last() != Some(&b'\n') {
        line.push(b'\n');
    }
    super::write_stderr(&line);
}

#[cfg(test)]
mod tests {
    #[test]
    fn set_next_and_release_follow_the_asl_object_api() {
        let mut b = crate::testbench::Bench::new();
        let msg = b.call_u32("_asl_new", &[0]);
        let key = b.cstr("Key");
        let (v, w) = (b.cstr("v"), b.cstr("w"));
        assert_eq!(b.call_u32("_asl_set", &[msg, key, v]), 0);
        assert_eq!(b.call_u32("_asl_set", &[msg, key, w]), 0);
        let got = b.call_u32("_asl_get", &[msg, key]);
        assert_eq!(b.read_cstr(got), "w");
        let first = b.call_u32("_asl_key", &[msg, 0]);
        assert_eq!(b.read_cstr(first), "Key");
        assert_eq!(b.call_u32("_asl_key", &[msg, 1]), 0);
        assert_eq!(b.call_u32("_asl_set", &[0, key, v]) as i32, -1);
        let fmt = b.cstr("hello %d");
        b.call_u32("_asl_log", &[0, 0, 3, fmt, 7]);
        b.call_u32("_asl_log", &[0, 0, 3, fmt, 8]);
        let query = b.call_u32("_asl_new", &[1]);
        let field = b.cstr("Message");
        let wanted = b.cstr("hello 7");
        assert_eq!(b.call_u32("_asl_set", &[query, field, wanted]), 0);
        let response = b.call_u32("_asl_search", &[0, query]);
        let hit = b.call_u32("_asl_next", &[response]);
        assert_ne!(hit, 0);
        let text = b.call_u32("_asl_get", &[hit, field]);
        assert_eq!(b.read_cstr(text), "hello 7");
        assert_eq!(b.call_u32("_asl_next", &[response]), 0);
        assert_eq!(b.call_u32("_asl_next", &[msg]), 0);
        b.call_u32("_asl_release", &[response]);
        b.call_u32("_asl_release", &[query]);
        b.call_u32("_asl_release", &[msg]);
        assert!(b.m.fw.libc.asl.msgs.is_empty() && b.m.fw.libc.asl.responses.is_empty());
        let client = b.call_u32("_asl_open", &[0, 0, 0]);
        assert!(b.m.fw.libc.asl.clients.contains_key(&client));
        b.call_u32("_asl_release", &[client]);
        assert!(!b.m.fw.libc.asl.clients.contains_key(&client));
    }
}

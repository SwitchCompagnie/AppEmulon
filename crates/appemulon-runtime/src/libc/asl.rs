use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const TYPE_MSG: u32 = 0;
const TYPE_QUERY: u32 = 1;
const OP_MASK: u32 = 0x7;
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
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    log: Vec<Vec<(String, String)>>,
    msgs: HashMap<GuestPtr, Msg>,
    responses: HashMap<GuestPtr, (Vec<GuestPtr>, usize)>,
    clients: HashMap<GuestPtr, (String, String, u32)>,
}

pub fn record(m: &mut Machine, message: &str) {
    let sender = m.bundle.executable_name().to_string();
    record_entry(m, message, 4, sender, "user".to_string());
}

fn record_entry(m: &mut Machine, message: &str, level: u32, sender: String, facility: String) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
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
    m.fw.libc.asl.log.push(entry);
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
    if m.fw.libc.asl.clients.remove(&client).is_some() {
        m.heap.free(client);
    }
}

fn asl_log(m: &mut Machine) {
    let (client, _msg, level, fmt, mut va): (GuestPtr, GuestPtr, u32, GuestPtr, crate::abi::VaList) = m.args();
    let f = m.mem().cstr_bytes(fmt).to_vec();
    let text = String::from_utf8_lossy(&super::printf::format(m, &f, &mut va, true)).into_owned();
    let (sender, facility, opts) = m.fw.libc.asl.clients.get(&client).cloned().unwrap_or_else(|| (m.bundle.executable_name().to_string(), "user".to_string(), 0));
    if opts & 1 != 0 {
        super::write_stderr(format!("{sender}: {text}\n").as_bytes());
    }
    record_entry(m, &text, level, sender, facility);
    m.ret_i32(0);
}

fn new_msg(m: &mut Machine, pairs: Vec<(String, String, u32)>) -> GuestPtr {
    let h = m.heap.alloc(4);
    m.fw.libc.asl.msgs.insert(h, Msg { pairs, strings: Vec::new() });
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
    let h = new_msg(m, Vec::new());
    m.ret_u32(h);
}

fn asl_free(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    free_msg(m, h);
}

fn asl_set_query(m: &mut Machine) {
    let (h, key, value, op): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    if key == 0 || !m.fw.libc.asl.msgs.contains_key(&h) {
        m.ret_i32(-1);
        return;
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
    m.ret_i32(0);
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
        handles.push(new_msg(m, pairs));
    }
    let r = m.heap.alloc(4);
    m.fw.libc.asl.responses.insert(r, (handles, 0));
    m.ret_u32(r);
}

fn response_next(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    let next = m.fw.libc.asl.responses.get_mut(&r).and_then(|(list, pos)| {
        let h = list.get(*pos).copied();
        *pos += 1;
        h
    });
    m.ret_u32(next.unwrap_or(0));
}

fn response_free(m: &mut Machine) {
    let (r,): (GuestPtr,) = m.args();
    if let Some((list, _)) = m.fw.libc.asl.responses.remove(&r) {
        for h in list {
            free_msg(m, h);
        }
        m.heap.free(r);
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
    ("_asl_free", asl_free),
    ("_asl_set_query", asl_set_query),
    ("_asl_search", asl_search),
    ("_aslresponse_next", response_next),
    ("_aslresponse_free", response_free),
    ("_asl_get", asl_get),
    ("_asl_key", asl_key),
];

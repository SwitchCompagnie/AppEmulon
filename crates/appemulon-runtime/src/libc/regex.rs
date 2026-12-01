use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use ::regex::bytes::Regex;

const REG_EXTENDED: u32 = 1;
const REG_ICASE: u32 = 2;
const REG_NOSUB: u32 = 4;
const REG_NEWLINE: u32 = 8;
const REG_NOTBOL: u32 = 1;
const REG_NOTEOL: u32 = 2;
const REG_STARTEND: u32 = 4;

const REG_NOMATCH: i32 = 1;
const REG_BADPAT: i32 = 2;
const REG_EBRACK: i32 = 7;
const REG_EPAREN: i32 = 8;
const REG_ESUBREG: i32 = 6;
const REG_INVARG: i32 = 16;

const MAGIC: u32 = 62053;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Compiled {
    #[serde(with = "crate::savestate::regex_bytes")]
    re: Regex,
    nsub: u32,
    nosub: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    compiled: std::collections::HashMap<u32, Compiled>,
    next: u32,
}

fn push_literal(out: &mut String, b: u8) {
    if b.is_ascii_alphanumeric() || b == b' ' || b == b'_' {
        out.push(b as char);
    } else {
        out.push_str(&format!("\\x{b:02X}"));
    }
}

fn bracket(p: &[u8], mut i: usize, out: &mut String) -> Result<usize, i32> {
    out.push('[');
    i += 1;
    if p.get(i) == Some(&b'^') {
        out.push('^');
        i += 1;
    }
    let mut first = true;
    loop {
        let Some(&c) = p.get(i) else {
            return Err(REG_EBRACK);
        };
        if c == b']' && !first {
            out.push(']');
            return Ok(i + 1);
        }
        first = false;
        if c == b'[' && matches!(p.get(i + 1), Some(b':') | Some(b'.') | Some(b'=')) {
            let kind = p[i + 1];
            let close = (i + 2..p.len().saturating_sub(1)).find(|&j| p[j] == kind && p[j + 1] == b']').ok_or(REG_EBRACK)?;
            let inner = &p[i + 2..close];
            if kind == b':' {
                out.push_str("[:");
                out.push_str(&String::from_utf8_lossy(inner));
                out.push_str(":]");
            } else {
                for &b in inner {
                    push_literal(out, b);
                }
            }
            i = close + 2;
            continue;
        }
        if c == b'-' && p.get(i + 1) != Some(&b']') && !out.ends_with('[') && !out.ends_with("[^") {
            out.push('-');
        } else {
            push_literal(out, c);
        }
        i += 1;
    }
}

fn translate(p: &[u8], extended: bool) -> Result<(String, u32), i32> {
    let mut out = String::new();
    let mut nsub = 0u32;
    let mut depth = 0i32;
    let mut i = 0;
    let mut at_start = true;
    while i < p.len() {
        let c = p[i];
        let was_start = at_start;
        at_start = false;
        match c {
            b'[' => i = bracket(p, i, &mut out)?,
            b'\\' => {
                let Some(&n) = p.get(i + 1) else {
                    return Err(REG_BADPAT);
                };
                i += 2;
                if !extended && n == b'(' {
                    out.push('(');
                    nsub += 1;
                    depth += 1;
                    at_start = true;
                } else if !extended && n == b')' {
                    if depth == 0 {
                        return Err(REG_EPAREN);
                    }
                    depth -= 1;
                    out.push(')');
                } else if !extended && (n == b'{' || n == b'}') {
                    out.push(n as char);
                } else if n.is_ascii_digit() && n != b'0' {
                    return Err(REG_ESUBREG);
                } else {
                    push_literal(&mut out, n);
                }
            }
            b'(' if extended => {
                out.push('(');
                nsub += 1;
                depth += 1;
                at_start = true;
                i += 1;
            }
            b')' if extended => {
                if depth == 0 {
                    return Err(REG_EPAREN);
                }
                depth -= 1;
                out.push(')');
                i += 1;
            }
            b'|' if extended => {
                out.push('|');
                at_start = true;
                i += 1;
            }
            b'+' | b'?' | b'{' | b'}' if extended => {
                out.push(c as char);
                i += 1;
            }
            b'*' if !was_start => {
                out.push('*');
                i += 1;
            }
            b'.' => {
                out.push('.');
                i += 1;
            }
            b'^' if extended || was_start => {
                out.push('^');
                at_start = true;
                i += 1;
            }
            b'$' if extended || i + 1 == p.len() || p[i + 1..].starts_with(b"\\)") => {
                out.push('$');
                i += 1;
            }
            _ => {
                push_literal(&mut out, c);
                i += 1;
            }
        }
    }
    if depth != 0 {
        return Err(REG_EPAREN);
    }
    Ok((out, nsub))
}

fn regcomp(m: &mut Machine) {
    let (preg, pattern, cflags): (GuestPtr, GuestPtr, u32) = m.args();
    if preg == 0 || pattern == 0 {
        m.ret_i32(REG_INVARG);
        return;
    }
    let p = m.mem().cstr_bytes(pattern).to_vec();
    let (body, nsub) = match translate(&p, cflags & REG_EXTENDED != 0) {
        Ok(v) => v,
        Err(e) => {
            m.ret_i32(e);
            return;
        }
    };
    let mut flags = String::from("(?-u");
    if cflags & REG_ICASE != 0 {
        flags.push('i');
    }
    flags.push_str(if cflags & REG_NEWLINE != 0 { "m" } else { "s" });
    flags.push(')');
    let Ok(re) = Regex::new(&format!("{flags}{body}")) else {
        m.ret_i32(REG_BADPAT);
        return;
    };
    let st = &mut m.fw.libc.regex;
    st.next += 1;
    let handle = st.next;
    st.compiled.insert(handle, Compiled { re, nsub, nosub: cflags & REG_NOSUB != 0 });
    let mem = m.mem_mut();
    mem.write_u32(preg, MAGIC);
    mem.write_u32(preg + 4, nsub);
    mem.write_u32(preg + 8, pattern + p.len() as u32);
    mem.write_u32(preg + 12, handle);
    m.ret_i32(0);
}

fn regexec(m: &mut Machine) {
    let (preg, string, nmatch, pmatch, eflags): (GuestPtr, GuestPtr, u32, GuestPtr, u32) = m.args();
    if eflags & (REG_NOTBOL | REG_NOTEOL) != 0 {
        m.crash("regexec with REG_NOTBOL or REG_NOTEOL is not implemented yet");
    }
    let handle = m.mem().read_u32(preg + 12);
    let (start, subject) = if eflags & REG_STARTEND != 0 {
        let so = m.mem().read_u32(pmatch) as usize;
        let eo = m.mem().read_u32(pmatch + 8) as usize;
        (so, m.mem().bytes(string, eo as u32).to_vec())
    } else {
        (0, m.mem().cstr_bytes(string).to_vec())
    };
    let Some(c) = m.fw.libc.regex.compiled.get(&handle) else {
        m.ret_i32(REG_BADPAT);
        return;
    };
    let nosub = c.nosub;
    let nsub = c.nsub;
    let found: Option<Vec<Option<(usize, usize)>>> =
        c.re.captures_at(&subject, start).map(|caps| (0..caps.len()).map(|g| caps.get(g).map(|x| (x.start(), x.end()))).collect());
    let Some(groups) = found else {
        m.ret_i32(REG_NOMATCH);
        return;
    };
    if !nosub && pmatch != 0 {
        for i in 0..nmatch {
            let pos = if i <= nsub { groups.get(i as usize).copied().flatten() } else { None };
            let (so, eo) = pos.map(|(s, e)| (s as i64, e as i64)).unwrap_or((-1, -1));
            let mem = m.mem_mut();
            mem.write_u64(pmatch + i * 16, so as u64);
            mem.write_u64(pmatch + i * 16 + 8, eo as u64);
        }
    }
    m.ret_i32(0);
}

fn regfree(m: &mut Machine) {
    let (preg,): (GuestPtr,) = m.args();
    if preg == 0 {
        return;
    }
    let handle = m.mem().read_u32(preg + 12);
    m.fw.libc.regex.compiled.remove(&handle);
    m.mem_mut().write_u32(preg, 0);
    m.mem_mut().write_u32(preg + 12, 0);
}

fn regerror(m: &mut Machine) {
    let (code, _preg, buf, size): (i32, GuestPtr, GuestPtr, u32) = m.args();
    let text = match code {
        0 => "success",
        REG_NOMATCH => "regexec() failed to match",
        REG_BADPAT => "invalid regular expression",
        REG_ESUBREG => "invalid backreference number",
        REG_EBRACK => "brackets ([ ]) not balanced",
        REG_EPAREN => "parentheses not balanced",
        REG_INVARG => "invalid argument to regex routine",
        _ => "unknown regex error",
    };
    if buf != 0 && size > 0 {
        let n = (text.len() as u32).min(size - 1);
        m.mem_mut().write_bytes(buf, &text.as_bytes()[..n as usize]);
        m.mem_mut().write_u8(buf + n, 0);
    }
    m.ret_u32(text.len() as u32 + 1);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_regcomp", regcomp),
    ("_regexec", regexec),
    ("_regfree", regfree),
    ("_regerror", regerror),
];

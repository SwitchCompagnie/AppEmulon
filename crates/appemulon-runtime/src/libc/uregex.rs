use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use super::icu_regex::{self, PatternError};
use fancy_regex::Regex;
use std::collections::HashMap;

const U_BUFFER_OVERFLOW_ERROR: i32 = 15;
const U_INDEX_OUTOFBOUNDS_ERROR: i32 = 8;
const U_ILLEGAL_ARGUMENT_ERROR: i32 = 1;
const U_REGEX_INVALID_STATE: i32 = 66306;
const U_REGEX_INVALID_FLAG: i32 = 66315;

const UNIX_LINES: u32 = 1;
const CASE_INSENSITIVE: u32 = 2;
const COMMENTS: u32 = 4;
const MULTILINE: u32 = 8;
const LITERAL: u32 = 16;
const DOTALL: u32 = 32;
const CANON_EQ: u32 = 128;
const UWORD: u32 = 256;
const ERROR_ON_UNKNOWN_ESCAPES: u32 = 512;
const ALL_FLAGS: u32 = UNIX_LINES | CASE_INSENSITIVE | COMMENTS | MULTILINE | LITERAL | DOTALL | CANON_EQ | UWORD | ERROR_ON_UNKNOWN_ESCAPES;

#[derive(serde::Serialize, serde::Deserialize)]
struct Compiled {
    #[serde(with = "crate::savestate::regex_fancy")]
    re: Regex,
    pattern: Vec<u16>,
    flags: u32,
    text: String,
    offsets: Vec<usize>,
    groups: Option<Vec<Option<(usize, usize)>>>,
    next: usize,
    append: usize,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    res: HashMap<GuestPtr, Compiled>,
    names: HashMap<i32, GuestPtr>,
}

fn failed(m: &Machine, status: GuestPtr) -> bool {
    status != 0 && m.mem().read_i32(status) > 0
}

fn set_status(m: &mut Machine, status: GuestPtr, code: i32) {
    if status != 0 {
        m.mem_mut().write_u32(status, code as u32);
    }
}

fn read_units(m: &Machine, p: GuestPtr, len: i32) -> Vec<u16> {
    if p == 0 {
        return Vec::new();
    }
    if len >= 0 {
        return (0..len as u32).map(|i| m.mem().read_u16(p + i * 2)).collect();
    }
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        let u = m.mem().read_u16(p + i * 2);
        if u == 0 {
            return out;
        }
        out.push(u);
        i += 1;
    }
}

fn options(flags: u32) -> icu_regex::Options {
    icu_regex::Options {
        case_insensitive: flags & CASE_INSENSITIVE != 0,
        comments: flags & COMMENTS != 0,
        multiline: flags & MULTILINE != 0,
        dotall: flags & DOTALL != 0,
        literal: flags & LITERAL != 0,
        unix_lines: flags & UNIX_LINES != 0,
        error_on_unknown_escapes: flags & ERROR_ON_UNKNOWN_ESCAPES != 0,
    }
}

fn build(m: &mut Machine, pattern: &[u16], flags: u32) -> Result<Regex, i32> {
    if flags & !ALL_FLAGS != 0 {
        return Err(U_REGEX_INVALID_FLAG);
    }
    let src = String::from_utf16_lossy(pattern);
    match icu_regex::compile(&src, &options(flags)) {
        Ok(re) => Ok(re),
        Err(PatternError::Syntax(code, _)) => Err(code),
        Err(e @ PatternError::Unsupported(_)) => m.crash(&format!("uregex_open: the ICU pattern {src:?} uses {e}")),
    }
}

fn utf16_offsets(text: &str) -> Vec<usize> {
    let mut offsets = Vec::with_capacity(text.len() + 1);
    let mut unit = 0;
    for ch in text.chars() {
        for _ in 0..ch.len_utf8() {
            offsets.push(unit);
        }
        unit += ch.len_utf16();
    }
    offsets.push(unit);
    offsets
}

fn byte_of_unit(c: &Compiled, unit: usize) -> Option<usize> {
    if unit == 0 {
        return Some(0);
    }
    c.offsets.iter().position(|u| *u == unit).filter(|b| c.text.is_char_boundary(*b))
}

fn uregex_open(m: &mut Machine) {
    let (pattern, len, flags, _parse_error, status): (GuestPtr, i32, u32, GuestPtr, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_u32(0);
        return;
    }
    if pattern == 0 || len < -1 {
        set_status(m, status, U_ILLEGAL_ARGUMENT_ERROR);
        m.ret_u32(0);
        return;
    }
    let units = read_units(m, pattern, len);
    let re = match build(m, &units, flags) {
        Ok(re) => re,
        Err(code) => {
            set_status(m, status, code);
            m.ret_u32(0);
            return;
        }
    };
    let h = m.heap.alloc(4);
    m.fw.libc.uregex.res.insert(h, Compiled { re, pattern: units, flags, text: String::new(), offsets: vec![0], groups: None, next: 0, append: 0 });
    m.ret_u32(h);
}

fn compiled(m: &mut Machine, h: GuestPtr) -> &mut Compiled {
    if !m.fw.libc.uregex.res.contains_key(&h) {
        m.crash(&format!("uregex function called on an invalid regular expression {h:#x}"));
    }
    m.fw.libc.uregex.res.get_mut(&h).expect("uregex")
}

fn uregex_clone(m: &mut Machine) {
    let (h, status): (GuestPtr, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_u32(0);
        return;
    }
    let (pattern, flags) = {
        let c = compiled(m, h);
        (c.pattern.clone(), c.flags)
    };
    let Ok(re) = build(m, &pattern, flags) else {
        m.crash("uregex_clone: the regular expression no longer compiles");
    };
    let n = m.heap.alloc(4);
    m.fw.libc.uregex.res.insert(n, Compiled { re, pattern, flags, text: String::new(), offsets: vec![0], groups: None, next: 0, append: 0 });
    m.ret_u32(n);
}

fn uregex_close(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    if h != 0 && m.fw.libc.uregex.res.remove(&h).is_some() {
        m.heap.free(h);
    }
}

fn uregex_set_text(m: &mut Machine) {
    let (h, text, len, status): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    if failed(m, status) {
        return;
    }
    if text == 0 || len < -1 {
        set_status(m, status, U_ILLEGAL_ARGUMENT_ERROR);
        return;
    }
    let units = read_units(m, text, len);
    let s = String::from_utf16_lossy(&units);
    let c = compiled(m, h);
    c.offsets = utf16_offsets(&s);
    c.text = s;
    c.groups = None;
    c.next = 0;
    c.append = 0;
}

fn search(m: &mut Machine, h: GuestPtr, from: usize) -> bool {
    let c = compiled(m, h);
    let result = c.re.captures_from_pos(&c.text, from).map(|found| found.map(|caps| (0..caps.len()).map(|g| caps.get(g).map(|x| (x.start(), x.end()))).collect::<Vec<_>>()));
    let found = match result {
        Ok(found) => found,
        Err(e) => m.crash(&format!("uregex matching failed: {e}")),
    };
    let c = compiled(m, h);
    match found {
        Some(groups) => {
            let (s, e) = groups[0].unwrap_or((from, from));
            c.next = if e == s { next_char(&c.text, e) } else { e };
            c.groups = Some(groups);
            true
        }
        None => {
            c.groups = None;
            c.next = c.text.len() + 1;
            false
        }
    }
}

fn next_char(text: &str, at: usize) -> usize {
    match text[at..].chars().next() {
        Some(ch) => at + ch.len_utf8(),
        None => text.len() + 1,
    }
}

fn uregex_find(m: &mut Machine) {
    let (h, start, status): (GuestPtr, i32, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_u32(0);
        return;
    }
    if start == -1 {
        let c = compiled(m, h);
        let from = c.next;
        let r = from <= c.text.len() && search(m, h, from);
        m.ret_u32(r as u32);
        return;
    }
    let c = compiled(m, h);
    let Some(b) = (start >= 0).then(|| byte_of_unit(c, start as usize)).flatten().filter(|b| *b <= c.text.len()) else {
        set_status(m, status, U_INDEX_OUTOFBOUNDS_ERROR);
        m.ret_u32(0);
        return;
    };
    compiled(m, h).append = 0;
    let r = search(m, h, b);
    m.ret_u32(r as u32);
}

fn uregex_find_next(m: &mut Machine) {
    let (h, status): (GuestPtr, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_u32(0);
        return;
    }
    let c = compiled(m, h);
    let from = c.next;
    let r = from <= c.text.len() && search(m, h, from);
    m.ret_u32(r as u32);
}

fn group_bounds(m: &mut Machine, h: GuestPtr, group: i32, status: GuestPtr) -> Option<Option<(usize, usize)>> {
    let c = compiled(m, h);
    let Some(groups) = c.groups.clone() else {
        set_status(m, status, U_REGEX_INVALID_STATE);
        return None;
    };
    if group < 0 || group as usize >= groups.len() {
        set_status(m, status, U_INDEX_OUTOFBOUNDS_ERROR);
        return None;
    }
    let offsets = &compiled(m, h).offsets;
    Some(groups[group as usize].map(|(s, e)| (offsets[s], offsets[e])))
}

fn uregex_start(m: &mut Machine) {
    let (h, group, status): (GuestPtr, i32, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_i32(-1);
        return;
    }
    let r = match group_bounds(m, h, group, status) {
        Some(Some((s, _))) => s as i32,
        _ => -1,
    };
    m.ret_i32(r);
}

fn uregex_end(m: &mut Machine) {
    let (h, group, status): (GuestPtr, i32, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_i32(-1);
        return;
    }
    let r = match group_bounds(m, h, group, status) {
        Some(Some((_, e))) => e as i32,
        _ => -1,
    };
    m.ret_i32(r);
}

fn uregex_group_count(m: &mut Machine) {
    let (h, status): (GuestPtr, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_i32(0);
        return;
    }
    let r = compiled(m, h).re.captures_len() as i32 - 1;
    m.ret_i32(r);
}

fn uregex_reset(m: &mut Machine) {
    let (h, index, status): (GuestPtr, i32, GuestPtr) = m.args();
    if failed(m, status) {
        return;
    }
    let c = compiled(m, h);
    let Some(b) = (index >= 0).then(|| byte_of_unit(c, index as usize)).flatten().filter(|b| *b <= c.text.len()) else {
        set_status(m, status, U_INDEX_OUTOFBOUNDS_ERROR);
        return;
    };
    let c = compiled(m, h);
    c.groups = None;
    c.next = b;
    c.append = 0;
}

fn write_out(m: &mut Machine, dest: GuestPtr, cap: GuestPtr, units: &[u16], status: GuestPtr) -> i32 {
    let mut buf = if dest == 0 { 0 } else { m.mem().read_u32(dest) };
    let mut room = if cap == 0 { 0 } else { m.mem().read_i32(cap).max(0) as u32 };
    let n = (units.len() as u32).min(room);
    if buf != 0 {
        for (i, u) in units.iter().take(n as usize).enumerate() {
            m.mem_mut().write_u16(buf + i as u32 * 2, *u);
        }
    }
    buf += n * 2;
    room -= n;
    if (units.len() as u32) > n {
        set_status(m, status, U_BUFFER_OVERFLOW_ERROR);
    } else if room > 0 && buf != 0 {
        m.mem_mut().write_u16(buf, 0);
    }
    if dest != 0 {
        m.mem_mut().write_u32(dest, buf);
    }
    if cap != 0 {
        m.mem_mut().write_u32(cap, room);
    }
    units.len() as i32
}

fn expand(m: &mut Machine, repl: &[u16], groups: &[Option<(usize, usize)>], text: &str) -> Vec<u16> {
    let r: Vec<char> = char::decode_utf16(repl.iter().copied()).map(|c| c.unwrap_or('\u{fffd}')).collect();
    let mut out = String::new();
    let mut i = 0;
    while i < r.len() {
        match r[i] {
            '\\' if i + 1 < r.len() => {
                out.push(r[i + 1]);
                i += 2;
            }
            '$' if i + 1 < r.len() && r[i + 1].is_ascii_digit() => {
                let mut j = i + 1;
                let mut n = 0usize;
                while j < r.len() && r[j].is_ascii_digit() && n * 10 + (r[j] as usize - '0' as usize) < groups.len() {
                    n = n * 10 + (r[j] as usize - '0' as usize);
                    j += 1;
                }
                if j == i + 1 {
                    m.crash(&format!("uregex_appendReplacement: replacement refers to capture group {} which does not exist", r[i + 1]));
                }
                if let Some((s, e)) = groups[n] {
                    out.push_str(&text[s..e]);
                }
                i = j;
            }
            '$' if i + 1 < r.len() && r[i + 1] == '{' => {
                m.crash("uregex_appendReplacement: named capture groups in replacements are not implemented");
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.encode_utf16().collect()
}

fn uregex_append_replacement(m: &mut Machine) {
    let (h, repl, len, dest, cap, status): (GuestPtr, GuestPtr, i32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_i32(0);
        return;
    }
    let units = read_units(m, repl, len);
    let c = compiled(m, h);
    let Some(groups) = c.groups.clone() else {
        set_status(m, status, U_REGEX_INVALID_STATE);
        m.ret_i32(0);
        return;
    };
    let text = c.text.clone();
    let (ms, me) = groups[0].unwrap_or((0, 0));
    let from = c.append.min(ms);
    let mut out: Vec<u16> = text[from..ms].encode_utf16().collect();
    let replaced = expand(m, &units, &groups, &text);
    out.extend_from_slice(&replaced);
    compiled(m, h).append = me;
    let r = write_out(m, dest, cap, &out, status);
    m.ret_i32(r);
}

fn uregex_append_tail(m: &mut Machine) {
    let (h, dest, cap, status): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if failed(m, status) {
        m.ret_i32(0);
        return;
    }
    let c = compiled(m, h);
    let from = c.append.min(c.text.len());
    let out: Vec<u16> = c.text[from..].encode_utf16().collect();
    c.append = c.text.len();
    let r = write_out(m, dest, cap, &out, status);
    m.ret_i32(r);
}

fn u_strlen(m: &mut Machine) {
    let (s,): (GuestPtr,) = m.args();
    let mut n = 0u32;
    while m.mem().read_u16(s + n * 2) != 0 {
        n += 1;
    }
    m.ret_u32(n);
}

fn error_name(code: i32) -> String {
    let fixed = match code {
        -128 => "U_USING_FALLBACK_WARNING",
        -127 => "U_USING_DEFAULT_WARNING",
        -126 => "U_SAFECLONE_ALLOCATED_WARNING",
        -125 => "U_STATE_OLD_WARNING",
        -124 => "U_STRING_NOT_TERMINATED_WARNING",
        -123 => "U_SORT_KEY_TOO_SHORT_WARNING",
        -122 => "U_AMBIGUOUS_ALIAS_WARNING",
        -121 => "U_DIFFERENT_UCA_VERSION",
        0 => "U_ZERO_ERROR",
        1 => "U_ILLEGAL_ARGUMENT_ERROR",
        2 => "U_MISSING_RESOURCE_ERROR",
        3 => "U_INVALID_FORMAT_ERROR",
        4 => "U_FILE_ACCESS_ERROR",
        5 => "U_INTERNAL_PROGRAM_ERROR",
        6 => "U_MESSAGE_PARSE_ERROR",
        7 => "U_MEMORY_ALLOCATION_ERROR",
        8 => "U_INDEX_OUTOFBOUNDS_ERROR",
        9 => "U_PARSE_ERROR",
        10 => "U_INVALID_CHAR_FOUND",
        11 => "U_TRUNCATED_CHAR_FOUND",
        12 => "U_ILLEGAL_CHAR_FOUND",
        13 => "U_INVALID_TABLE_FORMAT",
        14 => "U_INVALID_TABLE_FILE",
        15 => "U_BUFFER_OVERFLOW_ERROR",
        16 => "U_UNSUPPORTED_ERROR",
        17 => "U_RESOURCE_TYPE_MISMATCH",
        18 => "U_ILLEGAL_ESCAPE_SEQUENCE",
        19 => "U_UNSUPPORTED_ESCAPE_SEQUENCE",
        20 => "U_NO_SPACE_AVAILABLE",
        21 => "U_CE_NOT_FOUND_ERROR",
        22 => "U_PRIMARY_TOO_LONG_ERROR",
        23 => "U_STATE_TOO_OLD_ERROR",
        24 => "U_TOO_MANY_ALIASES_ERROR",
        25 => "U_ENUM_OUT_OF_SYNC_ERROR",
        26 => "U_INVARIANT_CONVERSION_ERROR",
        27 => "U_INVALID_STATE_ERROR",
        28 => "U_COLLATOR_VERSION_MISMATCH",
        29 => "U_USELESS_COLLATOR_ERROR",
        30 => "U_NO_WRITE_PERMISSION",
        66304 => "U_REGEX_INTERNAL_ERROR",
        66305 => "U_REGEX_RULE_SYNTAX",
        66306 => "U_REGEX_INVALID_STATE",
        66307 => "U_REGEX_BAD_ESCAPE_SEQUENCE",
        66308 => "U_REGEX_PROPERTY_SYNTAX",
        66309 => "U_REGEX_UNIMPLEMENTED",
        66310 => "U_REGEX_MISMATCHED_PAREN",
        66311 => "U_REGEX_NUMBER_TOO_BIG",
        66312 => "U_REGEX_BAD_INTERVAL",
        66313 => "U_REGEX_MAX_LT_MIN",
        66314 => "U_REGEX_INVALID_BACK_REF",
        66315 => "U_REGEX_INVALID_FLAG",
        66316 => "U_REGEX_LOOK_BEHIND_LIMIT",
        66317 => "U_REGEX_SET_CONTAINS_STRING",
        66318 => "U_REGEX_OCTAL_TOO_BIG",
        66319 => "U_REGEX_MISSING_CLOSE_BRACKET",
        66320 => "U_REGEX_INVALID_RANGE",
        66321 => "U_REGEX_STACK_OVERFLOW",
        66322 => "U_REGEX_TIME_OUT",
        66323 => "U_REGEX_STOPPED_BY_CALLER",
        66324 => "U_REGEX_PATTERN_TOO_BIG",
        66325 => "U_REGEX_INVALID_CAPTURE_GROUP_NAME",
        _ => "",
    };
    if fixed.is_empty() { format!("[BOGUS UErrorCode {code}]") } else { fixed.to_string() }
}

fn u_error_name(m: &mut Machine) {
    let (code,): (i32,) = m.args();
    let p = match m.fw.libc.uregex.names.get(&code) {
        Some(p) => *p,
        None => {
            let p = m.alloc_static_cstr(&error_name(code));
            m.fw.libc.uregex.names.insert(code, p);
            p
        }
    };
    m.ret_u32(p);
}

const UTF8_ERROR_VALUES: [i32; 6] = [0x15, 0x9f, 0xffff, 0x10ffff, 0x3ff_ffff, 0x7fff_ffff];
const UTF8_MIN_LEGAL: [i32; 4] = [0, 0x80, 0x800, 0x10000];

fn is_trail(b: u8) -> bool {
    b & 0xc0 == 0x80
}

pub fn utf8_next_safe(s: &[u8], start: usize, lead: i32, strict: i8) -> (i32, usize) {
    let lb = lead as u8;
    let count = if lb < 0xf0 {
        (lb >= 0xc0) as usize + (lb >= 0xe0) as usize
    } else if lb < 0xfe {
        3 + (lb >= 0xf8) as usize + (lb >= 0xfc) as usize
    } else {
        0
    };
    let mut i = start;
    if start + count > s.len() {
        while i < s.len() && is_trail(s[i]) {
            i += 1;
        }
        return (if strict >= 0 { UTF8_ERROR_VALUES[i - start] } else { -1 }, i);
    }
    if count == 0 {
        return (if strict >= 0 { UTF8_ERROR_VALUES[0] } else { -1 }, i);
    }
    let mut c = lead & ((1 << (6 - count.min(5))) - 1);
    let mut illegal = count > 3;
    if !illegal {
        for k in 0..count {
            let t = s[i];
            i += 1;
            c = (c << 6) | (t & 0x3f) as i32;
            if k == 0 && count == 3 && c >= 0x110 {
                illegal = true;
                break;
            }
            illegal |= !is_trail(t);
        }
    }
    let surrogate = (0xd800..=0xdfff).contains(&c);
    if illegal || (count <= 3 && c < UTF8_MIN_LEGAL[count]) || (surrogate && strict != -2) {
        let mut left = count;
        i = start;
        while left > 0 && i < s.len() && is_trail(s[i]) {
            i += 1;
            left -= 1;
        }
        return (if strict >= 0 { UTF8_ERROR_VALUES[count - left] } else { -1 }, i);
    }
    let nonchar = (0xfdd0..=0xfdef).contains(&c) || (c & 0xfffe == 0xfffe && c <= 0x10ffff);
    if strict > 0 && nonchar {
        return (UTF8_ERROR_VALUES[count], i);
    }
    (c, i)
}

fn utf8_next_char_safe_body(m: &mut Machine) {
    let (s, pi, length, c, strict): (GuestPtr, GuestPtr, i32, i32, i32) = m.args();
    let i = m.mem().read_u32(pi) as i32;
    let len = length.max(i).max(0) as u32;
    let bytes = m.mem().bytes(s, len).to_vec();
    let (r, next) = utf8_next_safe(&bytes, i.max(0) as usize, c, strict as i8);
    m.mem_mut().write_u32(pi, next as u32);
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_uregex_open", uregex_open),
    ("_uregex_clone", uregex_clone),
    ("_uregex_close", uregex_close),
    ("_uregex_setText", uregex_set_text),
    ("_uregex_find", uregex_find),
    ("_uregex_findNext", uregex_find_next),
    ("_uregex_start", uregex_start),
    ("_uregex_end", uregex_end),
    ("_uregex_groupCount", uregex_group_count),
    ("_uregex_reset", uregex_reset),
    ("_uregex_appendReplacement", uregex_append_replacement),
    ("_uregex_appendTail", uregex_append_tail),
    ("_u_strlen", u_strlen),
    ("_u_errorName", u_error_name),
    ("_utf8_nextCharSafeBody", utf8_next_char_safe_body),
];

#[cfg(test)]
mod utf8_tests {
    use super::utf8_next_safe;

    #[test]
    fn decodes_and_rejects_like_icu() {
        let s = "a\u{e9}\u{20ac}\u{1f600}".as_bytes();
        assert_eq!(utf8_next_safe(s, 2, s[1] as i32, -1), (0xe9, 3));
        assert_eq!(utf8_next_safe(s, 4, s[3] as i32, -1), (0x20ac, 6));
        assert_eq!(utf8_next_safe(s, 7, s[6] as i32, -1), (0x1f600, 10));
        assert_eq!(utf8_next_safe(&[0xc0, 0x80], 1, 0xc0, -1), (-1, 2));
        assert_eq!(utf8_next_safe(&[0xe2, 0x82], 1, 0xe2, 0), (0x9f, 2));
        assert_eq!(utf8_next_safe(&[0xed, 0xa0, 0x80], 1, 0xed, -1), (-1, 3));
        assert_eq!(utf8_next_safe(&[0xed, 0xa0, 0x80], 1, 0xed, -2), (0xd800, 3));
        assert_eq!(utf8_next_safe(&[0xef, 0xbf, 0xbf], 1, 0xef, 1), (0xffff, 3));
        assert_eq!(utf8_next_safe(&[0x80, 0x41], 1, 0x80, -1), (-1, 1));
        assert_eq!(utf8_next_safe(&[0xe2, 0x41, 0x41], 1, 0xe2, -1), (-1, 1));
    }
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn utf16(b: &mut Bench, s: &str) -> (u32, u32) {
        let bytes: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        (b.bytes(&bytes), s.encode_utf16().count() as u32)
    }

    fn open(b: &mut Bench, pattern: &str, flags: u32, status: u32) -> u32 {
        b.write(status, &0u32.to_le_bytes());
        let (p, n) = utf16(b, pattern);
        b.call_u32("_uregex_open", &[p, n, flags, 0, status])
    }

    #[test]
    fn opens_icu_patterns_and_reports_syntax_errors() {
        let mut b = Bench::new();
        let status = b.alloc(4);
        let re = open(&mut b, r"(?m)\Q[%\E\s*(.*?)\s*\Q%]\E", 0, status);
        assert_ne!(re, 0);
        assert_eq!(b.read_u32(status), 0);
        let (t, n) = utf16(&mut b, "a [% name %]\r\n[% x\ry %]");
        b.call_u32("_uregex_setText", &[re, t, n, status]);
        assert_eq!(b.call_u32("_uregex_groupCount", &[re, status]), 1);
        assert_eq!(b.call_u32("_uregex_find", &[re, 0, status]), 1);
        assert_eq!(b.call_u32("_uregex_start", &[re, 1, status]), 5);
        assert_eq!(b.call_u32("_uregex_end", &[re, 1, status]), 9);
        assert_eq!(b.call_u32("_uregex_findNext", &[re, status]), 0);
        assert_eq!(b.read_u32(status), 0);
        assert_eq!(open(&mut b, "(a", 0, status), 0);
        assert_eq!(b.read_u32(status), 66310);
        assert_eq!(open(&mut b, r"\y", 512, status), 0);
        assert_eq!(b.read_u32(status), 66307);
        assert_eq!(open(&mut b, "a", 0x4000, status), 0);
        assert_eq!(b.read_u32(status), 66315);
        assert_ne!(open(&mut b, "a.b", 16, status), 0);
    }
}

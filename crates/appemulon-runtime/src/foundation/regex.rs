use super::string::{new_autoreleased, to_rust, utf16};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::libc::icu_regex::{self, PatternError};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const NOT_FOUND: u32 = 0x7fff_ffff;
const OPT_CASE_INSENSITIVE: u32 = 1;
const OPT_COMMENTS: u32 = 2;
const OPT_LITERAL: u32 = 4;
const OPT_DOT_ALL: u32 = 8;
const OPT_MULTILINE: u32 = 16;
const OPT_UNIX_LINES: u32 = 32;
const OPT_UNICODE_WORDS: u32 = 64;
const MATCH_PROGRESS: u32 = 1;
const MATCH_COMPLETION: u32 = 2;
const MATCH_ANCHORED: u32 = 4;
const MATCH_TRANSPARENT: u32 = 8;
const MATCH_NO_ANCHORING: u32 = 16;

#[derive(serde::Serialize, serde::Deserialize)]
struct RegexData {
    pattern: Id,
    options: u32,
    #[serde(with = "crate::savestate::regex_fancy")]
    re: fancy_regex::Regex,
    groups: usize,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ResultData {
    ranges: Vec<(u32, u32)>,
    regex: Id,
    #[serde(default = "regex_kind")]
    kind: u32,
    #[serde(default)]
    payload: Id,
    #[serde(default)]
    time_zone: Id,
    #[serde(default)]
    duration: f64,
}

struct Match {
    ranges: Vec<(u32, u32)>,
    detail: Option<super::detector::Detail>,
}

use super::detector::{KIND_ADDRESS, KIND_DATE, KIND_LINK, KIND_PHONE};
const KIND_REGEX: u32 = 1 << 10;

fn regex_kind() -> u32 {
    KIND_REGEX
}

fn compile(pattern: &str, options: u32) -> Result<fancy_regex::Regex, PatternError> {
    let o = icu_regex::Options {
        case_insensitive: options & OPT_CASE_INSENSITIVE != 0,
        comments: options & OPT_COMMENTS != 0,
        multiline: options & OPT_MULTILINE != 0,
        dotall: options & OPT_DOT_ALL != 0,
        literal: options & OPT_LITERAL != 0,
        unix_lines: options & OPT_UNIX_LINES != 0,
        error_on_unknown_escapes: false,
    };
    icu_regex::compile(pattern, &o)
}

fn init_regex(m: &mut Machine, this: Id, pattern: Id, options: u32, err: GuestPtr) -> Id {
    if pattern == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSRegularExpression initWithPattern:options:error:]: nil argument");
    }
    if options & !(OPT_CASE_INSENSITIVE | OPT_COMMENTS | OPT_LITERAL | OPT_DOT_ALL | OPT_MULTILINE | OPT_UNIX_LINES | OPT_UNICODE_WORDS) != 0 {
        m.crash(&format!("NSRegularExpression options {options:#x} are not implemented"));
    }
    let p = to_rust(m, pattern);
    match compile(&p, options) {
        Ok(re) => {
            let groups = re.captures_len().saturating_sub(1);
            let pattern = msg(m, pattern, "copy", &[]);
            m.objc.set_host(this, RegexData { pattern, options, re, groups });
            this
        }
        Err(e @ PatternError::Unsupported(_)) => m.crash(&format!("NSRegularExpression: the ICU pattern {p:?} uses {e}")),
        Err(e) => {
            if err != 0 {
                let er = super::error::new_error(m, "NSCocoaErrorDomain", 2048, &format!("The value \u{201c}{p}\u{201d} is invalid. ({e})"));
                m.mem_mut().write_u32(err, er);
            }
            objc::release(m, this);
            NIL
        }
    }
}

fn c_regex_with_pattern(m: &mut Machine) {
    let (cls, _sel, pattern, options, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let o = alloc_object(m, cls);
    let r = init_regex(m, o, pattern, options, err);
    let r = if r == NIL { NIL } else { autorelease(m, r) };
    m.ret_u32(r);
}

fn i_init_with_pattern(m: &mut Machine) {
    let (this, _sel, pattern, options, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let r = init_regex(m, this, pattern, options, err);
    m.ret_u32(r);
}

fn i_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<RegexData>(this).map(|d| d.pattern) {
        objc::release(m, p);
    }
    free_object(m, this);
}

fn i_pattern(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RegexData>(this).map(|d| d.pattern).unwrap_or(NIL);
    m.ret_u32(r);
}

fn i_options(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RegexData>(this).map(|d| d.options).unwrap_or(0);
    m.ret_u32(r);
}

fn i_groups(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<RegexData>(this).map(|d| d.groups).unwrap_or(0) as u32;
    m.ret_u32(r);
}

struct Text {
    s: String,
    byte_to_unit: Vec<u32>,
    unit_to_byte: Vec<usize>,
}

fn text_of(s: String) -> Text {
    let mut byte_to_unit = vec![0u32; s.len() + 1];
    let mut unit_to_byte = Vec::new();
    let mut u = 0u32;
    for (b, c) in s.char_indices() {
        for k in 0..c.len_utf8() {
            byte_to_unit[b + k] = u;
        }
        for _ in 0..c.len_utf16() {
            unit_to_byte.push(b);
        }
        u += c.len_utf16() as u32;
    }
    byte_to_unit[s.len()] = u;
    unit_to_byte.push(s.len());
    Text { s, byte_to_unit, unit_to_byte }
}

fn find_all(m: &mut Machine, this: Id, string: Id, opts: u32, loc: u32, len: u32, limit: usize) -> Vec<Match> {
    if string == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSRegularExpression enumerateMatchesInString:options:range:usingBlock:]: nil argument");
    }
    let raw = to_rust(m, string);
    let t = text_of(raw);
    let units = t.unit_to_byte.len() as u32 - 1;
    if opts & (MATCH_TRANSPARENT | MATCH_NO_ANCHORING) != 0 && !(loc == 0 && len == units) {
        m.crash(&format!("NSRegularExpression matching options {opts:#x} (transparent / non-anchoring bounds) on a partial range are not implemented"));
    }
    if loc as u64 + len as u64 > units as u64 {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSRegularExpression enumerateMatchesInString:options:range:usingBlock:]: Range {{{loc}, {len}}} out of bounds; string length {units}"));
    }
    let b0 = t.unit_to_byte[loc as usize];
    let b1 = t.unit_to_byte[(loc + len) as usize];
    let slice = &t.s[b0..b1];
    if let Some(types) = super::detector::types_of(m, this) {
        let (now, offset) = super::detector::context(m);
        let mut out = Vec::new();
        for f in super::detector::scan(slice, types, now, offset) {
            let s = t.byte_to_unit[b0 + f.start];
            let e = t.byte_to_unit[b0 + f.end];
            if opts & MATCH_ANCHORED != 0 && s != loc {
                break;
            }
            out.push(Match { ranges: vec![(s, e - s)], detail: Some(f.detail) });
            if out.len() >= limit {
                break;
            }
        }
        return out;
    }
    let Some(d) = m.objc.host::<RegexData>(this) else { return Vec::new() };
    let re = d.re.clone();
    let mut out = Vec::new();
    for caps in re.captures_iter(slice) {
        let caps = match caps {
            Ok(c) => c,
            Err(e) => m.crash(&format!("NSRegularExpression matching failed: {e}")),
        };
        let mut ranges = Vec::new();
        for i in 0..caps.len() {
            match caps.get(i) {
                Some(g) => {
                    let s = t.byte_to_unit[b0 + g.start()];
                    let e = t.byte_to_unit[b0 + g.end()];
                    ranges.push((s, e - s));
                }
                None => ranges.push((NOT_FOUND, 0)),
            }
        }
        if opts & MATCH_ANCHORED != 0 && ranges[0].0 != loc {
            break;
        }
        out.push(Match { ranges, detail: None });
        if out.len() >= limit {
            break;
        }
    }
    out
}

fn new_result(m: &mut Machine, regex: Id, mt: Match) -> Id {
    let cls = objc::class_named(m, "NSTextCheckingResult");
    let o = alloc_object(m, cls);
    let data = match mt.detail {
        None => {
            let regex = objc::retain(m, regex);
            ResultData { ranges: mt.ranges, regex, kind: KIND_REGEX, payload: NIL, time_zone: NIL, duration: 0.0 }
        }
        Some(d) => {
            let (payload, time_zone) = super::detector::payload(m, &d);
            ResultData { ranges: mt.ranges, regex: NIL, kind: d.kind(), payload, time_zone, duration: 0.0 }
        }
    };
    m.objc.set_host(o, data);
    autorelease(m, o)
}

fn i_first_match(m: &mut Machine) {
    let (this, _sel, s, opts, loc, len): (Id, Sel, Id, u32, u32, u32) = m.args();
    let mut all = find_all(m, this, s, opts, loc, len, 1);
    let r = if all.is_empty() { NIL } else { new_result(m, this, all.remove(0)) };
    m.ret_u32(r);
}

fn i_matches(m: &mut Machine) {
    let (this, _sel, s, opts, loc, len): (Id, Sel, Id, u32, u32, u32) = m.args();
    let all = find_all(m, this, s, opts, loc, len, usize::MAX);
    let items: Vec<Id> = all.into_iter().map(|r| new_result(m, this, r)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn i_number_of_matches(m: &mut Machine) {
    let (this, _sel, s, opts, loc, len): (Id, Sel, Id, u32, u32, u32) = m.args();
    let r = find_all(m, this, s, opts, loc, len, usize::MAX).len() as u32;
    m.ret_u32(r);
}

fn i_range_of_first(m: &mut Machine) {
    let (dest, (this, _sel, s, opts, loc, len)): (GuestPtr, (Id, Sel, Id, u32, u32, u32)) = m.args_stret();
    let all = find_all(m, this, s, opts, loc, len, 1);
    let (a, b) = all.first().map(|r| r.ranges[0]).unwrap_or((NOT_FOUND, 0));
    m.mem_mut().write_u32(dest, a);
    m.mem_mut().write_u32(dest + 4, b);
}

fn i_enumerate(m: &mut Machine) {
    let (this, _sel, s, opts, loc, len, block): (Id, Sel, Id, u32, u32, u32, GuestPtr) = m.args();
    if opts & (MATCH_PROGRESS | MATCH_COMPLETION) != 0 {
        m.crash("NSRegularExpression enumerateMatches with progress/completion reporting is not implemented");
    }
    let all = find_all(m, this, s, opts, loc, len, usize::MAX);
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for r in all {
        let res = new_result(m, this, r);
        m.call_guest(invoke, &[block, res, 0, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn expand_template(units: &[u16], ranges: &[(u32, u32)], template: &[u16]) -> Vec<u16> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < template.len() {
        let c = template[i];
        if c == b'\\' as u16 && i + 1 < template.len() {
            out.push(template[i + 1]);
            i += 2;
        } else if c == b'$' as u16 && i + 1 < template.len() && (template[i + 1] as u8 as char).is_ascii_digit() && template[i + 1] < 128 {
            let mut n = (template[i + 1] - b'0' as u16) as usize;
            i += 2;
            while i < template.len() && template[i] < 128 && (template[i] as u8 as char).is_ascii_digit() {
                let next = n * 10 + (template[i] - b'0' as u16) as usize;
                if next >= ranges.len() {
                    break;
                }
                n = next;
                i += 1;
            }
            if let Some(&(s, l)) = ranges.get(n) {
                if s != NOT_FOUND {
                    out.extend_from_slice(&units[s as usize..(s + l) as usize]);
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

fn replaced(m: &mut Machine, this: Id, s: Id, opts: u32, loc: u32, len: u32, template: Id) -> (Vec<u16>, u32) {
    let all = find_all(m, this, s, opts, loc, len, usize::MAX);
    let units = utf16(&to_rust(m, s));
    let tpl = utf16(&to_rust(m, template));
    let mut out = Vec::new();
    let mut pos = 0usize;
    for r in &all {
        let (ms, ml) = r.ranges[0];
        out.extend_from_slice(&units[pos..ms as usize]);
        out.extend(expand_template(&units, &r.ranges, &tpl));
        pos = (ms + ml) as usize;
    }
    out.extend_from_slice(&units[pos..]);
    (out, all.len() as u32)
}

fn i_string_by_replacing(m: &mut Machine) {
    let (this, _sel, s, opts, loc, len, template): (Id, Sel, Id, u32, u32, u32, Id) = m.args();
    let (out, _) = replaced(m, this, s, opts, loc, len, template);
    let r = new_autoreleased(m, &String::from_utf16_lossy(&out));
    m.ret_u32(r);
}

fn i_replace_in_place(m: &mut Machine) {
    let (this, _sel, s, opts, loc, len, template): (Id, Sel, Id, u32, u32, u32, Id) = m.args();
    let (out, n) = replaced(m, this, s, opts, loc, len, template);
    if n > 0 {
        let ns = super::string::new_string(m, &String::from_utf16_lossy(&out));
        msg(m, s, "setString:", &[ns]);
        objc::release(m, ns);
    }
    m.ret_u32(n);
}

fn i_replacement_for_result(m: &mut Machine) {
    let (_this, _sel, result, s, offset, template): (Id, Sel, Id, Id, i32, Id) = m.args();
    let ranges: Vec<(u32, u32)> = m.objc.host::<ResultData>(result).map(|d| d.ranges.clone()).unwrap_or_default();
    let shifted: Vec<(u32, u32)> = ranges.iter().map(|&(a, b)| if a == NOT_FOUND { (a, b) } else { ((a as i32 + offset) as u32, b) }).collect();
    let units = utf16(&to_rust(m, s));
    let tpl = utf16(&to_rust(m, template));
    let out = expand_template(&units, &shifted, &tpl);
    let r = new_autoreleased(m, &String::from_utf16_lossy(&out));
    m.ret_u32(r);
}

fn c_escaped_pattern(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Id) = m.args();
    let t = to_rust(m, s);
    let r = new_autoreleased(m, &fancy_regex::escape(&t));
    m.ret_u32(r);
}

fn c_escaped_template(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Id) = m.args();
    let t = to_rust(m, s);
    let mut out = String::new();
    for c in t.chars() {
        if c == '\\' || c == '$' {
            out.push('\\');
        }
        out.push(c);
    }
    let r = new_autoreleased(m, &out);
    m.ret_u32(r);
}

fn copy_retain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn result_ranges(m: &Machine, o: Id) -> Vec<(u32, u32)> {
    m.objc.host::<ResultData>(o).map(|d| d.ranges.clone()).unwrap_or_default()
}

fn r_range(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (a, b) = result_ranges(m, this).first().copied().unwrap_or((NOT_FOUND, 0));
    m.mem_mut().write_u32(dest, a);
    m.mem_mut().write_u32(dest + 4, b);
}

fn r_range_at(m: &mut Machine) {
    let (dest, (this, _sel, idx)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let ranges = result_ranges(m, this);
    let Some(&(a, b)) = ranges.get(idx as usize) else {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSTextCheckingResult rangeAtIndex:]: index {idx} out of bounds ({} ranges)", ranges.len()));
    };
    m.mem_mut().write_u32(dest, a);
    m.mem_mut().write_u32(dest + 4, b);
}

fn r_number_of_ranges(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = result_ranges(m, this).len() as u32;
    m.ret_u32(r);
}

fn r_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let k = m.objc.host::<ResultData>(this).map(|d| d.kind).unwrap_or(KIND_REGEX);
    m.ret_u64(k as u64);
}

fn typed_result(m: &mut Machine, cls: Class, kind: u32, loc: u32, len: u32, payload: Id) -> Id {
    let o = alloc_object(m, cls);
    let copied = if payload == NIL { NIL } else { objc::msg(m, payload, "copy", &[]) };
    m.objc.set_host(o, ResultData { ranges: vec![(loc, len)], regex: NIL, kind, payload: copied, time_zone: NIL, duration: 0.0 });
    autorelease(m, o)
}

fn c_date_result(m: &mut Machine) {
    let (cls, _sel, loc, len, date): (Class, Sel, u32, u32, Id) = m.args();
    let r = typed_result(m, cls, KIND_DATE, loc, len, date);
    m.ret_u32(r);
}

fn c_date_result_full(m: &mut Machine) {
    let (cls, _sel, loc, len, date, zone, duration): (Class, Sel, u32, u32, Id, Id, f64) = m.args();
    let r = typed_result(m, cls, KIND_DATE, loc, len, date);
    let zone = if zone == NIL { NIL } else { msg(m, zone, "copy", &[]) };
    if let Some(d) = m.objc.host_mut::<ResultData>(r) {
        d.time_zone = zone;
        d.duration = duration;
    }
    m.ret_u32(r);
}

fn r_date(m: &mut Machine) {
    payload_of(m, KIND_DATE);
}

fn r_time_zone(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ResultData>(this).map(|d| d.time_zone).unwrap_or(NIL);
    m.ret_u32(r);
}

fn r_duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ResultData>(this).map(|d| d.duration).unwrap_or(0.0);
    m.ret_f64(r);
}

fn c_address_result(m: &mut Machine) {
    let (cls, _sel, loc, len, components): (Class, Sel, u32, u32, Id) = m.args();
    let r = typed_result(m, cls, KIND_ADDRESS, loc, len, components);
    m.ret_u32(r);
}

fn c_link_result(m: &mut Machine) {
    let (cls, _sel, loc, len, url): (Class, Sel, u32, u32, Id) = m.args();
    let r = typed_result(m, cls, KIND_LINK, loc, len, url);
    m.ret_u32(r);
}

fn c_phone_result(m: &mut Machine) {
    let (cls, _sel, loc, len, number): (Class, Sel, u32, u32, Id) = m.args();
    let r = typed_result(m, cls, KIND_PHONE, loc, len, number);
    m.ret_u32(r);
}

fn payload_of(m: &mut Machine, kind: u32) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ResultData>(this).filter(|d| d.kind == kind).map(|d| d.payload).unwrap_or(NIL);
    m.ret_u32(r);
}

fn r_address_components(m: &mut Machine) {
    payload_of(m, KIND_ADDRESS);
}

fn r_url(m: &mut Machine) {
    payload_of(m, KIND_LINK);
}

fn r_phone_number(m: &mut Machine) {
    payload_of(m, KIND_PHONE);
}

fn r_regex(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ResultData>(this).map(|d| d.regex).unwrap_or(NIL);
    m.ret_u32(r);
}

fn r_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((r, p, z)) = m.objc.host::<ResultData>(this).map(|d| (d.regex, d.payload, d.time_zone)) {
        objc::release(m, r);
        objc::release(m, p);
        objc::release(m, z);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSRegularExpression",
        superclass: Some("NSObject"),
        class_methods: &[
            ("regularExpressionWithPattern:options:error:", c_regex_with_pattern),
            ("escapedPatternForString:", c_escaped_pattern),
            ("escapedTemplateForString:", c_escaped_template),
        ],
        instance_methods: &[
            ("initWithPattern:options:error:", i_init_with_pattern),
            ("dealloc", i_dealloc),
            ("pattern", i_pattern),
            ("options", i_options),
            ("numberOfCaptureGroups", i_groups),
            ("firstMatchInString:options:range:", i_first_match),
            ("matchesInString:options:range:", i_matches),
            ("numberOfMatchesInString:options:range:", i_number_of_matches),
            ("rangeOfFirstMatchInString:options:range:", i_range_of_first),
            ("enumerateMatchesInString:options:range:usingBlock:", i_enumerate),
            ("stringByReplacingMatchesInString:options:range:withTemplate:", i_string_by_replacing),
            ("replaceMatchesInString:options:range:withTemplate:", i_replace_in_place),
            ("replacementStringForResult:inString:offset:template:", i_replacement_for_result),
            ("copyWithZone:", copy_retain),
        ],
    },
    ClassTemplate {
        name: "NSTextCheckingResult",
        superclass: Some("NSObject"),
        class_methods: &[
            ("addressCheckingResultWithRange:components:", c_address_result),
            ("linkCheckingResultWithRange:URL:", c_link_result),
            ("phoneNumberCheckingResultWithRange:phoneNumber:", c_phone_result),
            ("dateCheckingResultWithRange:date:", c_date_result),
            ("dateCheckingResultWithRange:date:timeZone:duration:", c_date_result_full),
        ],
        instance_methods: &[
            ("range", r_range),
            ("rangeAtIndex:", r_range_at),
            ("numberOfRanges", r_number_of_ranges),
            ("resultType", r_type),
            ("regularExpression", r_regex),
            ("addressComponents", r_address_components),
            ("URL", r_url),
            ("phoneNumber", r_phone_number),
            ("date", r_date),
            ("timeZone", r_time_zone),
            ("duration", r_duration),
            ("copyWithZone:", copy_retain),
            ("dealloc", r_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::objc::NIL;
    use crate::testbench::Bench;

    #[test]
    fn patterns_use_icu_syntax() {
        let mut b = Bench::new();
        let err = b.alloc(4);
        let p = b.string(r"\Q[[\E\s*(.*?)\s*\Q]]\E");
        let re = b.class_msg("NSRegularExpression", "regularExpressionWithPattern:options:error:", &[p, 0, err]);
        assert_ne!(re, NIL);
        assert_eq!(b.msg(re, "numberOfCaptureGroups", &[]), 1);
        let s = b.string("x [[ link ]] y [[b]]");
        assert_eq!(b.msg(re, "numberOfMatchesInString:options:range:", &[s, 0, 0, 20]), 2);
        let lines = b.string("a\u{2028}b");
        let dot = b.string("a.b");
        let re = b.class_msg("NSRegularExpression", "regularExpressionWithPattern:options:error:", &[dot, 0, err]);
        assert_eq!(b.msg(re, "numberOfMatchesInString:options:range:", &[lines, 0, 0, 3]), 0);
        let re = b.class_msg("NSRegularExpression", "regularExpressionWithPattern:options:error:", &[dot, 8, err]);
        assert_eq!(b.msg(re, "numberOfMatchesInString:options:range:", &[lines, 0, 0, 3]), 1);
        let bad = b.string("[a");
        assert_eq!(b.class_msg("NSRegularExpression", "regularExpressionWithPattern:options:error:", &[bad, 0, err]), NIL);
        assert_ne!(b.read_u32(err), NIL);
    }
}

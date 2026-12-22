use super::string::{cluster_bounds, find_range, from_utf16, new_autoreleased, to_rust, utf16};
use crate::abi::VaList;
use crate::objc::{self, msg, msg_class, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

const CASE_INSENSITIVE: u32 = 1;
const LITERAL: u32 = 2;
const BACKWARDS: u32 = 4;
const ANCHORED: u32 = 8;
const DIACRITIC_INSENSITIVE: u32 = 128;
const WIDTH_INSENSITIVE: u32 = 256;
const REGULAR_EXPRESSION: u32 = 1024;
const NOT_FOUND: u32 = 0x7fff_ffff;

const ENCODINGS: &[(u32, &str)] = &[
    (4, "Unicode (UTF-8)"),
    (1, "Western (ASCII)"),
    (5, "Western (ISO Latin 1)"),
    (12, "Western (Windows Latin 1)"),
    (30, "Western (Mac OS Roman)"),
    (10, "Unicode (UTF-16)"),
    (0x9000_0100, "Unicode (UTF-16BE)"),
    (0x9400_0100, "Unicode (UTF-16LE)"),
    (0x8c00_0100, "Unicode (UTF-32)"),
    (0x9800_0100, "Unicode (UTF-32BE)"),
    (0x9c00_0100, "Unicode (UTF-32LE)"),
];

const OTHER_ENCODING_NAMES: &[(u32, &str)] = &[
    (2, "Western (NextStep)"),
    (3, "Japanese (EUC)"),
    (6, "Symbol (Mac OS)"),
    (7, "Non-lossy ASCII"),
    (8, "Japanese (Windows, DOS)"),
    (9, "Central European (ISO Latin 2)"),
    (11, "Cyrillic (Windows)"),
    (13, "Greek (Windows)"),
    (14, "Turkish (Windows)"),
    (15, "Central European (Windows Latin 2)"),
    (21, "Japanese (ISO 2022-JP)"),
];

pub fn locale_language(m: &mut Machine, locale: Id) -> String {
    if locale == NIL {
        return String::new();
    }
    let id = msg(m, locale, "localeIdentifier", &[]);
    let s = if id == NIL { String::new() } else { to_rust(m, id) };
    s.split(['_', '-', '@']).next().unwrap_or("").to_ascii_lowercase()
}

fn current_language(m: &mut Machine) -> String {
    let l = msg_class(m, "NSLocale", "currentLocale", &[]);
    locale_language(m, l)
}

fn turkic(lang: &str) -> bool {
    lang == "tr" || lang == "az"
}

pub fn upper(s: &str, lang: &str) -> String {
    if !turkic(lang) {
        return s.to_uppercase();
    }
    s.chars().map(|c| if c == 'i' { "\u{130}".to_string() } else { c.to_uppercase().collect() }).collect()
}

pub fn lower(s: &str, lang: &str) -> String {
    if !turkic(lang) {
        return s.to_lowercase();
    }
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            'I' if chars.peek() == Some(&'\u{307}') => {
                chars.next();
                out.push('i');
            }
            'I' => out.push('\u{131}'),
            '\u{130}' => out.push('i'),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

pub fn capitalize(s: &str, lang: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push_str(&upper(&first.to_string(), lang));
            out.push_str(&lower(chars.as_str(), lang));
        }
        word.clear();
    };
    for c in s.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn width_fold(s: &str) -> String {
    let wide = |c: char| c == '\u{3000}' || ('\u{ff00}'..='\u{ffef}').contains(&c);
    let mut out = String::new();
    let mut run = String::new();
    for c in s.chars() {
        if wide(c) {
            run.push(c);
            continue;
        }
        out.extend(run.nfkc());
        run.clear();
        out.push(c);
    }
    out.extend(run.nfkc());
    out
}

fn fold_case(s: &str, lang: &str) -> String {
    s.chars().map(|c| lower(&upper(&c.to_string(), lang), lang)).collect()
}

pub fn fold(s: &str, opts: u32, lang: &str) -> String {
    let literal = opts & LITERAL != 0;
    let mut t = s.to_string();
    if opts & WIDTH_INSENSITIVE != 0 {
        t = width_fold(&t);
    }
    if opts & DIACRITIC_INSENSITIVE != 0 {
        t = t.nfd().filter(|c| !is_combining_mark(*c)).collect();
    }
    if opts & CASE_INSENSITIVE != 0 {
        t = fold_case(&t, lang);
    }
    if literal { t } else { t.nfc().collect() }
}

pub fn search(hay: &[u16], needle: &str, opts: u32, lang: &str, start: usize, end: usize) -> Option<(usize, usize)> {
    if needle.is_empty() || start >= end {
        return None;
    }
    if opts & (CASE_INSENSITIVE | DIACRITIC_INSENSITIVE | WIDTH_INSENSITIVE) == 0 && opts & LITERAL != 0 {
        let n = utf16(needle);
        return find_range(hay, &n, opts & (BACKWARDS | ANCHORED), start, end).map(|i| (i, i + n.len()));
    }
    let bounds: Vec<usize> = cluster_bounds(&hay[start..end]).into_iter().map(|b| b + start).collect();
    let clusters: Vec<String> = bounds.windows(2).map(|w| fold(&from_utf16(&hay[w[0]..w[1]]), opts, lang)).collect();
    let target = fold(needle, opts, lang);
    if target.is_empty() {
        return None;
    }
    let n = clusters.len();
    let match_from = |i: usize| -> Option<usize> {
        let mut acc = String::new();
        for (j, c) in clusters.iter().enumerate().skip(i) {
            acc.push_str(c);
            if acc == target {
                return Some(j + 1);
            }
            if acc.len() >= target.len() || !target.starts_with(acc.as_str()) {
                return None;
            }
        }
        None
    };
    let backwards = opts & BACKWARDS != 0;
    let anchored = opts & ANCHORED != 0;
    let order: Box<dyn Iterator<Item = usize>> = if backwards { Box::new((0..n).rev()) } else { Box::new(0..n) };
    for i in order {
        if anchored && !backwards && i != 0 {
            return None;
        }
        if let Some(j) = match_from(i) {
            if anchored && backwards && j != n {
                continue;
            }
            return Some((bounds[i], bounds[j]));
        }
    }
    None
}

fn write_range(m: &mut Machine, dest: GuestPtr, found: Option<(usize, usize)>) {
    let (loc, len) = match found {
        Some((a, b)) => (a as u32, (b - a) as u32),
        None => (NOT_FOUND, 0),
    };
    m.mem_mut().write_u32(dest, loc);
    m.mem_mut().write_u32(dest + 4, len);
}

fn require_string(m: &mut Machine, s: Id, what: &str) -> String {
    if s == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("-[NSString {what}]: nil argument"));
    }
    to_rust(m, s)
}

type RangeLocaleArgs = (Id, Sel, Id, u32, u32, u32, Id);

fn range_of_string_locale(m: &mut Machine) {
    let (dest, (this, _sel, other, opts, loc, len, locale)): (GuestPtr, RangeLocaleArgs) = m.args_stret();
    let needle = require_string(m, other, "rangeOfString:options:range:locale:");
    let hay = utf16(&to_rust(m, this));
    let end = loc as usize + len as usize;
    if end > hay.len() {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSString rangeOfString:options:range:locale:]: Range {{{loc}, {len}}} out of bounds; string length {}", hay.len()));
    }
    if opts & REGULAR_EXPRESSION != 0 {
        let s = objc::sel(m, "rangeOfString:options:range:");
        objc::msg_send_stret(m, dest, this, s, &[other, opts, loc, len]);
        return;
    }
    let lang = locale_language(m, locale);
    let found = search(&hay, &needle, opts, &lang, loc as usize, end);
    write_range(m, dest, found);
}

fn standard_search(m: &mut Machine, this: Id, other: Id, what: &str) -> Option<(usize, usize)> {
    let needle = require_string(m, other, what);
    let hay = utf16(&to_rust(m, this));
    let lang = current_language(m);
    search(&hay, &needle, CASE_INSENSITIVE | DIACRITIC_INSENSITIVE, &lang, 0, hay.len())
}

fn localized_standard_contains(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = standard_search(m, this, other, "localizedStandardContainsString:").is_some();
    m.ret_bool(r);
}

fn localized_standard_range(m: &mut Machine) {
    let (dest, (this, _sel, other)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let r = standard_search(m, this, other, "localizedStandardRangeOfString:");
    write_range(m, dest, r);
}

fn folding(m: &mut Machine) {
    let (this, _sel, opts, locale): (Id, Sel, u32, Id) = m.args();
    let lang = locale_language(m, locale);
    let s = to_rust(m, this);
    let r = new_autoreleased(m, &fold(&s, opts & !LITERAL, &lang));
    m.ret_u32(r);
}

fn cased(m: &mut Machine, this: Id, lang: &str, f: fn(&str, &str) -> String) -> Id {
    let s = to_rust(m, this);
    new_autoreleased(m, &f(&s, lang))
}

fn uppercase_locale(m: &mut Machine) {
    let (this, _sel, locale): (Id, Sel, Id) = m.args();
    let lang = locale_language(m, locale);
    let r = cased(m, this, &lang, upper);
    m.ret_u32(r);
}

pub fn lowercase_locale(m: &mut Machine) {
    let (this, _sel, locale): (Id, Sel, Id) = m.args();
    let lang = locale_language(m, locale);
    let r = cased(m, this, &lang, lower);
    m.ret_u32(r);
}

fn capitalized_locale(m: &mut Machine) {
    let (this, _sel, locale): (Id, Sel, Id) = m.args();
    let lang = locale_language(m, locale);
    let r = cased(m, this, &lang, capitalize);
    m.ret_u32(r);
}

fn localized_uppercase(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let lang = current_language(m);
    let r = cased(m, this, &lang, upper);
    m.ret_u32(r);
}

fn localized_lowercase(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let lang = current_language(m);
    let r = cased(m, this, &lang, lower);
    m.ret_u32(r);
}

fn localized_capitalized(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let lang = current_language(m);
    let r = cased(m, this, &lang, capitalize);
    m.ret_u32(r);
}

pub fn common_prefix_len(a: &[u16], b: &[u16], opts: u32) -> usize {
    let ab = cluster_bounds(a);
    let bb = cluster_bounds(b);
    let mut matched = 0;
    for (wa, wb) in ab.windows(2).zip(bb.windows(2)) {
        let ca = &a[wa[0]..wa[1]];
        let cb = &b[wb[0]..wb[1]];
        let same = if opts & (CASE_INSENSITIVE | DIACRITIC_INSENSITIVE | WIDTH_INSENSITIVE) == 0 && opts & LITERAL != 0 {
            ca == cb
        } else {
            fold(&from_utf16(ca), opts, "") == fold(&from_utf16(cb), opts, "")
        };
        if !same {
            break;
        }
        matched = wa[1];
    }
    matched
}

fn common_prefix(m: &mut Machine) {
    let (this, _sel, other, opts): (Id, Sel, Id, u32) = m.args();
    let a = utf16(&to_rust(m, this));
    let b = if other == NIL { Vec::new() } else { utf16(&to_rust(m, other)) };
    let n = common_prefix_len(&a, &b, opts);
    let r = new_autoreleased(m, &from_utf16(&a[..n]));
    m.ret_u32(r);
}

fn applying_transform(m: &mut Machine) {
    let (this, _sel, transform, reverse): (Id, Sel, Id, bool) = m.args();
    let id = require_string(m, transform, "stringByApplyingTransform:reverse:");
    let s = to_rust(m, this);
    let r = match crate::frameworks::cftransform::transform_text(m, &s, &id, reverse) {
        Some(t) => new_autoreleased(m, &t),
        None => NIL,
    };
    m.ret_u32(r);
}

fn format_with_locale(m: &mut Machine, fmt: Id, locale: Id, va: &mut VaList) -> String {
    if fmt == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSString initWithFormat:locale:arguments:]: nil argument");
    }
    let f = to_rust(m, fmt);
    let out = crate::libc::printf::format_in_locale(m, f.as_bytes(), va, true, locale);
    String::from_utf8_lossy(&out).into_owned()
}

fn init_with_format_locale_arguments(m: &mut Machine) {
    let (this, _sel, fmt, locale, ap): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let mut va = VaList::from_pointer(ap);
    let s = format_with_locale(m, fmt, locale, &mut va);
    let n = super::string::new_string(m, &s);
    let r = msg(m, this, "initWithString:", &[n]);
    objc::release(m, n);
    m.ret_u32(r);
}

fn init_with_format_locale(m: &mut Machine) {
    let (this, _sel, fmt, locale, mut va): (Id, Sel, Id, Id, VaList) = m.args();
    let s = format_with_locale(m, fmt, locale, &mut va);
    let n = super::string::new_string(m, &s);
    let r = msg(m, this, "initWithString:", &[n]);
    objc::release(m, n);
    m.ret_u32(r);
}

fn available_encodings(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.string_encodings == 0 {
        let p = m.alloc_static(4 * (ENCODINGS.len() as u32 + 1));
        for (i, (e, _)) in ENCODINGS.iter().enumerate() {
            m.mem_mut().write_u32(p + 4 * i as u32, *e);
        }
        m.mem_mut().write_u32(p + 4 * ENCODINGS.len() as u32, 0);
        m.fw.foundation.string_encodings = p;
    }
    let r = m.fw.foundation.string_encodings;
    m.ret_u32(r);
}

pub fn encoding_name(enc: u32) -> &'static str {
    ENCODINGS.iter().chain(OTHER_ENCODING_NAMES).find(|(e, _)| *e == enc).map(|(_, n)| *n).unwrap_or("")
}

fn localized_encoding_name(m: &mut Machine) {
    let (_cls, _sel, enc): (Class, Sel, u32) = m.args();
    let r = new_autoreleased(m, encoding_name(enc));
    m.ret_u32(r);
}

fn mac_roman_lossless(s: &str) -> bool {
    s.chars().all(|c| super::textenc::encode_mac_roman(c).is_some())
}

fn fastest_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let ascii = to_rust(m, this).is_ascii();
    m.ret_u32(if ascii { 30 } else { 10 });
}

fn smallest_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = to_rust(m, this);
    m.ret_u32(if mac_roman_lossless(&s) { 30 } else { 10 });
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "NSString",
    class_methods: &[("availableStringEncodings", available_encodings), ("localizedNameOfStringEncoding:", localized_encoding_name)],
    instance_methods: &[
        ("rangeOfString:options:range:locale:", range_of_string_locale),
        ("localizedStandardContainsString:", localized_standard_contains),
        ("localizedStandardRangeOfString:", localized_standard_range),
        ("stringByFoldingWithOptions:locale:", folding),
        ("uppercaseStringWithLocale:", uppercase_locale),
        ("capitalizedStringWithLocale:", capitalized_locale),
        ("localizedUppercaseString", localized_uppercase),
        ("localizedLowercaseString", localized_lowercase),
        ("localizedCapitalizedString", localized_capitalized),
        ("commonPrefixWithString:options:", common_prefix),
        ("stringByApplyingTransform:reverse:", applying_transform),
        ("initWithFormat:locale:arguments:", init_with_format_locale_arguments),
        ("initWithFormat:locale:", init_with_format_locale),
        ("fastestEncoding", fastest_encoding),
        ("smallestEncoding", smallest_encoding),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn range(b: &mut Bench, this: Id, sel: &str, args: &[u32]) -> (u32, u32) {
        let dest = b.alloc(8);
        let s = objc::sel(&mut b.m, sel);
        objc::msg_send_stret(&mut b.m, dest, this, s, args);
        (b.read_u32(dest), b.read_u32(dest + 4))
    }

    #[test]
    fn folding_and_insensitive_search() {
        assert_eq!(fold("Crème Brûlée", CASE_INSENSITIVE | DIACRITIC_INSENSITIVE, ""), "creme brulee");
        assert_eq!(fold("Ｆｕｌｌ　ＷＩＤＴＨ", WIDTH_INSENSITIVE, ""), "Full WIDTH");
        assert_eq!(fold("STRASSE", CASE_INSENSITIVE, ""), fold("straße", CASE_INSENSITIVE, ""));
        let hay = utf16("Le Café de la Gare");
        assert_eq!(search(&hay, "cafe", CASE_INSENSITIVE | DIACRITIC_INSENSITIVE, "", 0, hay.len()), Some((3, 7)));
        assert_eq!(search(&hay, "cafe", CASE_INSENSITIVE, "", 0, hay.len()), None);
        let decomposed = utf16("cafe\u{301}s");
        assert_eq!(search(&decomposed, "café", 0, "", 0, decomposed.len()), Some((0, 5)));
        assert_eq!(search(&decomposed, "café", LITERAL, "", 0, decomposed.len()), None);
        let rep = utf16("abcabc");
        assert_eq!(search(&rep, "abc", BACKWARDS, "", 0, rep.len()), Some((3, 6)));
        assert_eq!(search(&rep, "bc", ANCHORED, "", 0, rep.len()), None);
        assert_eq!(search(&rep, "bc", ANCHORED | BACKWARDS, "", 0, rep.len()), Some((4, 6)));
    }

    #[test]
    fn locale_case_mapping() {
        assert_eq!(upper("istanbul", "tr"), "\u{130}STANBUL");
        assert_eq!(lower("ISPARTA", "tr"), "\u{131}sparta");
        assert_eq!(upper("istanbul", "en"), "ISTANBUL");
        assert_eq!(capitalize("hello wORLD it's", ""), "Hello World It'S");
        assert_eq!(capitalize("ilk iş", "tr"), "\u{130}lk \u{130}ş");
    }

    #[test]
    fn nsstring_locale_methods() {
        let mut b = Bench::new();
        let s = b.string("Résumé of the Day");
        let needle = b.string("RESUME");
        assert_eq!(b.msg(s, "localizedStandardContainsString:", &[needle]) & 0xff, 1);
        assert_eq!(range(&mut b, s, "localizedStandardRangeOfString:", &[needle]), (0, 6));
        let day = b.string("DAY");
        assert_eq!(range(&mut b, s, "rangeOfString:options:range:locale:", &[day, CASE_INSENSITIVE, 0, 17, NIL]), (14, 3));
        assert_eq!(range(&mut b, s, "rangeOfString:options:range:locale:", &[day, 0, 0, 17, NIL]), (NOT_FOUND, 0));
        let other = b.string("résister");
        let p = b.msg(s, "commonPrefixWithString:options:", &[other, CASE_INSENSITIVE]);
        assert_eq!(b.string_of(p).as_deref(), Some("Rés"));
        let f = b.msg(s, "stringByFoldingWithOptions:locale:", &[CASE_INSENSITIVE | DIACRITIC_INSENSITIVE, NIL]);
        assert_eq!(b.string_of(f).as_deref(), Some("resume of the day"));
        let u = b.msg(s, "localizedUppercaseString", &[]);
        assert_eq!(b.string_of(u).as_deref(), Some("RÉSUMÉ OF THE DAY"));
        let t = b.string("Any-Hex/XML");
        let x = b.string("é");
        let h = b.msg(x, "stringByApplyingTransform:reverse:", &[t, 0]);
        assert_eq!(b.string_of(h).as_deref(), Some("&#xE9;"));
        let back = b.msg(h, "stringByApplyingTransform:reverse:", &[t, 1]);
        assert_eq!(b.string_of(back).as_deref(), Some("é"));
        let bogus = b.string("Not-A-Transform-Id");
        assert_eq!(b.msg(x, "stringByApplyingTransform:reverse:", &[bogus, 0]), NIL);
        assert_eq!(b.msg(x, "smallestEncoding", &[]), 30);
        let greek = b.string("αβγ");
        assert_eq!(b.msg(greek, "smallestEncoding", &[]), 10);
        assert_eq!(b.msg(greek, "fastestEncoding", &[]), 10);
        let list = b.class_msg("NSString", "availableStringEncodings", &[]);
        let mut encodings = Vec::new();
        let mut p = list;
        while b.read_u32(p) != 0 {
            encodings.push(b.read_u32(p));
            p += 4;
        }
        assert!(encodings.contains(&4) && encodings.contains(&30));
        let n = b.class_msg("NSString", "localizedNameOfStringEncoding:", &[4]);
        assert_eq!(b.string_of(n).as_deref(), Some("Unicode (UTF-8)"));
        let n = b.class_msg("NSString", "localizedNameOfStringEncoding:", &[0x1234]);
        assert_eq!(b.string_of(n).as_deref(), Some(""));
    }
}

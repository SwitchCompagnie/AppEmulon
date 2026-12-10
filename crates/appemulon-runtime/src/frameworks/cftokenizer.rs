use crate::objc::{self, alloc_object, ClassTemplate, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const UNIT_WORD: u32 = 0;
const UNIT_SENTENCE: u32 = 1;
const UNIT_PARAGRAPH: u32 = 2;
const UNIT_LINE_BREAK: u32 = 3;
const UNIT_WORD_BOUNDARY: u32 = 4;

const TOKEN_NONE: u32 = 0;
const TOKEN_NORMAL: u32 = 1;
const TOKEN_HAS_NUMBERS: u32 = 1 << 3;
const TOKEN_HAS_NON_LETTERS: u32 = 1 << 4;
const TOKEN_IS_CJ_WORD: u32 = 1 << 5;

const NOT_FOUND: u32 = -1i32 as u32;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Tokenizer {
    unit: u32,
    tokens: Vec<Token>,
    current: Option<usize>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Token {
    start: u32,
    len: u32,
    kind: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Word,
    Ideograph,
    Space,
    Newline,
    Other,
}

fn is_ideograph(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2fa1f | 0x0e00..=0x0e7f)
}

fn class_of(c: char) -> Class {
    if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}' | '\u{85}') {
        Class::Newline
    } else if c.is_whitespace() {
        Class::Space
    } else if is_ideograph(c) {
        Class::Ideograph
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Other
    }
}

struct Chars {
    items: Vec<(u32, u32, char)>,
}

impl Chars {
    fn new(units: &[u16], base: u32) -> Self {
        let mut items = Vec::new();
        let mut at = base;
        for c in char::decode_utf16(units.iter().copied()) {
            let c = c.unwrap_or('\u{fffd}');
            let n = c.len_utf16() as u32;
            items.push((at, n, c));
            at += n;
        }
        Chars { items }
    }

    fn token(&self, from: usize, to: usize, kind: u32) -> Token {
        let start = self.items[from].0;
        let end = self.items[to - 1].0 + self.items[to - 1].1;
        Token { start, len: end - start, kind }
    }
}

fn word_kind(chars: &[(u32, u32, char)]) -> u32 {
    let mut kind = TOKEN_NORMAL;
    if chars.iter().any(|x| x.2.is_numeric()) {
        kind |= TOKEN_HAS_NUMBERS;
    }
    if chars.iter().any(|x| !x.2.is_alphabetic()) {
        kind |= TOKEN_HAS_NON_LETTERS;
    }
    if chars.iter().any(|x| is_ideograph(x.2)) {
        kind |= TOKEN_IS_CJ_WORD;
    }
    kind
}

fn joins_word(items: &[(u32, u32, char)], i: usize) -> bool {
    matches!(items[i].2, '\'' | '\u{2019}' | '.' | ',')
        && i > 0
        && i + 1 < items.len()
        && class_of(items[i - 1].2) == Class::Word
        && class_of(items[i + 1].2) == Class::Word
        && (items[i].2 == '\'' || items[i].2 == '\u{2019}' || (items[i - 1].2.is_numeric() && items[i + 1].2.is_numeric()))
}

fn words(c: &Chars, boundaries: bool) -> Vec<Token> {
    let items = &c.items;
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let cls = class_of(items[i].2);
        let mut j = i + 1;
        match cls {
            Class::Word => {
                while j < items.len() && (class_of(items[j].2) == Class::Word || joins_word(items, j)) {
                    j += 1;
                }
            }
            Class::Space | Class::Newline => {
                while j < items.len() && matches!(class_of(items[j].2), Class::Space | Class::Newline) {
                    j += 1;
                }
            }
            Class::Ideograph | Class::Other => {}
        }
        let word = matches!(cls, Class::Word | Class::Ideograph);
        if word || boundaries {
            let kind = if word { word_kind(&items[i..j]) } else { TOKEN_NORMAL | TOKEN_HAS_NON_LETTERS };
            out.push(c.token(i, j, kind));
        }
        i = j;
    }
    out
}

fn split_after(c: &Chars, ends_here: impl Fn(&[(u32, u32, char)], usize) -> bool, take_spaces: bool) -> Vec<Token> {
    let items = &c.items;
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < items.len() {
        if ends_here(items, i) {
            let mut j = i + 1;
            if take_spaces {
                while j < items.len() && matches!(class_of(items[j].2), Class::Space | Class::Newline) {
                    j += 1;
                }
            }
            out.push(c.token(start, j, TOKEN_NORMAL));
            start = j;
            i = j;
            continue;
        }
        i += 1;
    }
    if start < items.len() {
        out.push(c.token(start, items.len(), TOKEN_NORMAL));
    }
    out
}

fn sentence_end(items: &[(u32, u32, char)], i: usize) -> bool {
    let c = items[i].2;
    if matches!(c, '\u{3002}' | '\u{ff01}' | '\u{ff1f}' | '\n' | '\u{2029}') {
        return true;
    }
    if !matches!(c, '.' | '!' | '?' | '\u{2026}') {
        return false;
    }
    let mut j = i + 1;
    while j < items.len() && matches!(items[j].2, '"' | '\'' | ')' | '\u{201d}' | '\u{2019}') {
        j += 1;
    }
    j == items.len() || matches!(class_of(items[j].2), Class::Space | Class::Newline) && !matches!(items.get(i + 1).map(|x| x.2), Some('.' | '!' | '?'))
}

fn paragraph_end(items: &[(u32, u32, char)], i: usize) -> bool {
    match items[i].2 {
        '\r' => items.get(i + 1).map(|x| x.2) != Some('\n'),
        '\n' | '\u{2029}' | '\u{85}' => true,
        _ => false,
    }
}

fn line_break_after(items: &[(u32, u32, char)], i: usize) -> bool {
    let here = class_of(items[i].2);
    let next = items.get(i + 1).map(|x| class_of(x.2));
    match (here, next) {
        (_, None) => false,
        (Class::Newline, _) => true,
        (Class::Space, Some(n)) => !matches!(n, Class::Space | Class::Newline),
        (Class::Ideograph, _) | (_, Some(Class::Ideograph)) => true,
        (Class::Other, Some(Class::Word)) => matches!(items[i].2, '-' | '/' | '\u{2014}'),
        _ => false,
    }
}

fn tokenize(units: &[u16], base: u32, unit: u32) -> Vec<Token> {
    let c = Chars::new(units, base);
    if c.items.is_empty() {
        return Vec::new();
    }
    match unit {
        UNIT_WORD => words(&c, false),
        UNIT_WORD_BOUNDARY => words(&c, true),
        UNIT_SENTENCE => split_after(&c, sentence_end, true),
        UNIT_PARAGRAPH => split_after(&c, paragraph_end, false),
        UNIT_LINE_BREAK => split_after(&c, line_break_after, false),
        _ => Vec::new(),
    }
}

pub(crate) fn word_boundary_ranges(units: &[u16]) -> Vec<(u32, u32)> {
    tokenize(units, 0, UNIT_WORD_BOUNDARY).iter().map(|t| (t.start, t.len)).collect()
}

pub(crate) fn sentence_ranges(units: &[u16]) -> Vec<(u32, u32)> {
    tokenize(units, 0, UNIT_SENTENCE).iter().map(|t| (t.start, t.len)).collect()
}

fn load(m: &mut Machine, t: Id, string: Id, loc: u32, len: u32) {
    let unit = m.objc.host::<Tokenizer>(t).map(|d| d.unit).unwrap_or(UNIT_WORD);
    let text = if string == NIL { Vec::new() } else { crate::foundation::string::utf16(&crate::foundation::string::to_rust(m, string)) };
    let from = (loc as usize).min(text.len());
    let to = (loc as usize).saturating_add(len as usize).min(text.len());
    let tokens = tokenize(&text[from..to], from as u32, unit);
    m.objc.set_host(t, Tokenizer { unit, tokens, current: None });
}

fn tokenizer<'a>(m: &'a mut Machine, t: Id, what: &str) -> &'a mut Tokenizer {
    if m.objc.host::<Tokenizer>(t).is_none() {
        m.crash(&format!("{what} on {t:#x}, which is not a CFStringTokenizer"));
    }
    m.objc.host_mut::<Tokenizer>(t).expect("tokenizer")
}

fn tokenizer_create(m: &mut Machine) {
    let (_alloc, string, loc, len, options, _locale): (GuestPtr, Id, u32, u32, u32, Id) = m.args();
    let unit = options & 0xff;
    if unit > UNIT_WORD_BOUNDARY {
        m.crash(&format!("CFStringTokenizerCreate with unit {unit:#x} is not implemented yet"));
    }
    if options & !0xff != 0 {
        m.crash(&format!("CFStringTokenizerCreate with attribute options {:#x} is not implemented yet", options & !0xff));
    }
    let cls = objc::class_named(m, "__CFStringTokenizer");
    let t = alloc_object(m, cls);
    m.objc.set_host(t, Tokenizer { unit, ..Tokenizer::default() });
    load(m, t, string, loc, len);
    m.ret_u32(t);
}

fn tokenizer_set_string(m: &mut Machine) {
    let (t, string, loc, len): (Id, Id, u32, u32) = m.args();
    tokenizer(m, t, "CFStringTokenizerSetString");
    load(m, t, string, loc, len);
}

fn tokenizer_advance(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    let d = tokenizer(m, t, "CFStringTokenizerAdvanceToNextToken");
    let next = d.current.map_or(0, |i| i + 1);
    let kind = match d.tokens.get(next) {
        Some(tok) => {
            d.current = Some(next);
            tok.kind
        }
        None => {
            d.current = Some(d.tokens.len());
            TOKEN_NONE
        }
    };
    m.ret_u32(kind);
}

fn tokenizer_go_to(m: &mut Machine) {
    let (t, index): (Id, u32) = m.args();
    let d = tokenizer(m, t, "CFStringTokenizerGoToTokenAtIndex");
    let found = d.tokens.iter().position(|x| index >= x.start && index < x.start + x.len);
    d.current = Some(found.unwrap_or(d.tokens.len()));
    let kind = found.map_or(TOKEN_NONE, |i| d.tokens[i].kind);
    m.ret_u32(kind);
}

fn tokenizer_current_range(m: &mut Machine) {
    let (dest, t): (GuestPtr, Id) = m.args();
    let d = tokenizer(m, t, "CFStringTokenizerGetCurrentTokenRange");
    let (a, b) = d.current.and_then(|i| d.tokens.get(i)).map_or((NOT_FOUND, 0), |x| (x.start, x.len));
    m.mem_mut().write_u32(dest, a);
    m.mem_mut().write_u32(dest + 4, b);
}

fn script_language(c: char) -> Option<&'static str> {
    Some(match c as u32 {
        0x3040..=0x30ff => "ja",
        0xac00..=0xd7af | 0x1100..=0x11ff | 0x3130..=0x318f => "ko",
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff => "zh-Hans",
        0x0400..=0x04ff => "ru",
        0x0600..=0x06ff => "ar",
        0x0590..=0x05ff => "he",
        0x0370..=0x03ff => "el",
        0x0e00..=0x0e7f => "th",
        0x0900..=0x097f => "hi",
        _ => return None,
    })
}

fn copy_best_language(m: &mut Machine) {
    let (string, loc, len): (Id, u32, u32) = m.args();
    let text = if string == NIL { Vec::new() } else { crate::foundation::string::utf16(&crate::foundation::string::to_rust(m, string)) };
    let from = (loc as usize).min(text.len());
    let to = (loc as usize).saturating_add(len as usize).min(text.len());
    let chars: Vec<char> = char::decode_utf16(text[from..to].iter().copied()).filter_map(Result::ok).collect();
    let kana = chars.iter().any(|c| matches!(*c as u32, 0x3040..=0x30ff));
    let lang = if kana { Some("ja") } else { chars.iter().find_map(|c| script_language(*c)) };
    let r = match lang {
        Some(l) => crate::foundation::string::new_string(m, l),
        None => NIL,
    };
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFStringTokenizerCreate", tokenizer_create),
    ("_CFStringTokenizerSetString", tokenizer_set_string),
    ("_CFStringTokenizerAdvanceToNextToken", tokenizer_advance),
    ("_CFStringTokenizerGoToTokenAtIndex", tokenizer_go_to),
    ("_CFStringTokenizerGetCurrentTokenRange", tokenizer_current_range),
    ("_CFStringTokenizerCopyBestStringLanguage", copy_best_language),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "__CFStringTokenizer",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[],
}];

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(text: &str, unit: u32) -> Vec<String> {
        let units = crate::foundation::string::utf16(text);
        tokenize(&units, 0, unit).iter().map(|t| String::from_utf16_lossy(&units[t.start as usize..(t.start + t.len) as usize])).collect()
    }

    #[test]
    fn splits_words_sentences_and_paragraphs() {
        assert_eq!(ranges("Don't stop, 3.5 km!", UNIT_WORD), ["Don't", "stop", "3.5", "km"]);
        assert_eq!(ranges("Hi there. How are you? Fine", UNIT_SENTENCE), ["Hi there. ", "How are you? ", "Fine"]);
        assert_eq!(ranges("one\ntwo\r\nthree", UNIT_PARAGRAPH), ["one\n", "two\r\n", "three"]);
        assert_eq!(ranges("a b", UNIT_WORD_BOUNDARY), ["a", " ", "b"]);
        assert_eq!(ranges("ab cd", UNIT_LINE_BREAK), ["ab ", "cd"]);
        assert_eq!(ranges("日本", UNIT_WORD), ["日", "本"]);
    }

    #[test]
    fn walks_tokens_through_the_api() {
        let mut b = crate::testbench::Bench::new();
        let s = b.string("hello big world");
        let t = b.call_u32("_CFStringTokenizerCreate", &[0, s, 0, 15, 0, 0]);
        assert_eq!(b.call_u32("_CFStringTokenizerAdvanceToNextToken", &[t]), TOKEN_NORMAL);
        assert_eq!(b.call_u32("_CFStringTokenizerAdvanceToNextToken", &[t]), TOKEN_NORMAL);
        let d = b.m.objc.host::<Tokenizer>(t).expect("tokenizer");
        let tok = &d.tokens[d.current.expect("current")];
        assert_eq!((tok.start, tok.len), (6, 3));
        assert_eq!(b.call_u32("_CFStringTokenizerGoToTokenAtIndex", &[t, 11]), TOKEN_NORMAL);
        assert_eq!(b.call_u32("_CFStringTokenizerAdvanceToNextToken", &[t]), TOKEN_NONE);
    }
}

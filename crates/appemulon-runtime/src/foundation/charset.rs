use crate::objc::{self, alloc_object, autorelease, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use std::collections::BTreeSet;
use crate::objc::CategoryTemplate;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum CharSet {
    Whitespace,
    WhitespaceNewline,
    Newline,
    Decimal,
    Letters,
    Alphanumeric,
    Punctuation,
    Uppercase,
    Lowercase,
    Explicit(BTreeSet<u32>),
    Inverted(Box<CharSet>),
    Union(Vec<CharSet>),
    Intersection(Vec<CharSet>),
    NonBase,
    Symbol,
}

fn is_symbol(c: char) -> bool {
    static SYMBOL: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = SYMBOL.get_or_init(|| regex::Regex::new(r"^\p{S}$").expect("symbol category regex"));
    let mut buf = [0u8; 4];
    re.is_match(c.encode_utf8(&mut buf))
}

impl CharSet {
    pub fn contains(&self, c: u32) -> bool {
        let ch = char::from_u32(c);
        match self {
            CharSet::Whitespace => c == 0x20 || c == 0x09 || ch.is_some_and(|x| x.is_whitespace() && !"\n\r\u{2028}\u{2029}\u{0b}\u{0c}\u{85}".contains(x)),
            CharSet::WhitespaceNewline => ch.is_some_and(|x| x.is_whitespace()),
            CharSet::Newline => matches!(c, 0x0a..=0x0d | 0x85 | 0x2028 | 0x2029),
            CharSet::Decimal => ch.is_some_and(|x| x.is_numeric()),
            CharSet::Letters => ch.is_some_and(|x| x.is_alphabetic()),
            CharSet::Alphanumeric => ch.is_some_and(|x| x.is_alphanumeric()),
            CharSet::Punctuation => ch.is_some_and(|x| x.is_ascii_punctuation()),
            CharSet::Uppercase => ch.is_some_and(|x| x.is_uppercase()),
            CharSet::Lowercase => ch.is_some_and(|x| x.is_lowercase()),
            CharSet::Explicit(s) => s.contains(&c),
            CharSet::Inverted(inner) => !inner.contains(c),
            CharSet::Union(v) => v.iter().any(|s| s.contains(c)),
            CharSet::Intersection(v) => v.iter().all(|s| s.contains(c)),
            CharSet::NonBase => ch.is_some_and(unicode_normalization::char::is_combining_mark),
            CharSet::Symbol => ch.is_some_and(is_symbol),
        }
    }
}

pub fn contains(m: &mut Machine, set: Id, c: u32) -> bool {
    if set == NIL {
        return false;
    }
    match m.objc.host::<CharSet>(set) {
        Some(s) => s.contains(c),
        None => objc::msg(m, set, "characterIsMember:", &[c]) & 0xff != 0,
    }
}

fn make(m: &mut Machine, recv: Class, s: CharSet) -> Id {
    let o = alloc_object(m, recv);
    m.objc.set_host(o, s);
    autorelease(m, o)
}

macro_rules! predefined {
    ($name:ident, $v:expr) => {
        fn $name(m: &mut Machine) {
            let (cls, _sel): (Class, Sel) = m.args();
            let r = make(m, cls, $v);
            m.ret_u32(r);
        }
    };
}

predefined!(whitespace, CharSet::Whitespace);
predefined!(whitespace_newline, CharSet::WhitespaceNewline);
predefined!(newline, CharSet::Newline);
predefined!(decimal, CharSet::Decimal);
predefined!(letters, CharSet::Letters);
predefined!(alphanumeric, CharSet::Alphanumeric);
predefined!(punctuation, CharSet::Punctuation);
predefined!(uppercase, CharSet::Uppercase);
predefined!(lowercase, CharSet::Lowercase);
predefined!(non_base, CharSet::NonBase);
predefined!(symbol, CharSet::Symbol);

fn long_character_is_member(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, u32) = m.args();
    let r = contains(m, this, c);
    m.ret_bool(r);
}

fn remove_set(m: &mut Machine, this: Id, remove: BTreeSet<u32>) {
    let cur = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let new = match cur {
        CharSet::Explicit(mut e) => {
            e.retain(|c| !remove.contains(c));
            CharSet::Explicit(e)
        }
        other => CharSet::Intersection(vec![other, CharSet::Inverted(Box::new(CharSet::Explicit(remove)))]),
    };
    m.objc.set_host(this, new);
}

fn remove_characters_in_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = super::string::to_rust(m, s);
    remove_set(m, this, text.chars().map(|c| c as u32).collect());
}

fn remove_characters_in_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    remove_set(m, this, (loc..loc.saturating_add(len)).collect());
}

fn url_set(extra: &str) -> CharSet {
    let ascii = ('0'..='9').chain('A'..='Z').chain('a'..='z').chain(extra.chars());
    CharSet::Explicit(ascii.map(|c| c as u32).collect())
}

predefined!(url_query, url_set("!$&'()*+,-./:;=?@_~"));
predefined!(url_fragment, url_set("!$&'()*+,-./:;=?@_~"));
predefined!(url_path, url_set("!$&'()*+,-./:=@_~"));
predefined!(url_host, url_set("!$&'()*+,-.:;=[]_~"));
predefined!(url_user, url_set("!$&'()*+,-.;=_~"));
predefined!(url_password, url_set("!$&'()*+,-.;=_~"));

fn with_characters_in_string(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    let text = super::string::to_rust(m, s);
    let set: BTreeSet<u32> = text.encode_utf16().map(|u| u as u32).collect();
    let r = make(m, cls, CharSet::Explicit(set));
    m.ret_u32(r);
}

fn with_range(m: &mut Machine) {
    let (cls, _sel, loc, len): (Class, Sel, u32, u32) = m.args();
    let set: BTreeSet<u32> = (loc..loc + len).collect();
    let r = make(m, cls, CharSet::Explicit(set));
    m.ret_u32(r);
}

fn character_is_member(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, u32) = m.args();
    let r = m.objc.host::<CharSet>(this).map(|s| s.contains(c & 0xffff)).unwrap_or(false);
    m.ret_bool(r);
}

fn inverted_set(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let cls = objc::class_named(m, "NSCharacterSet");
    let r = make(m, cls, CharSet::Inverted(Box::new(s)));
    m.ret_u32(r);
}

fn is_superset_of_set(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    if other == NIL {
        m.ret_bool(true);
        return;
    }
    let Some(b) = m.objc.host::<CharSet>(other).cloned() else {
        m.crash(&format!("isSupersetOfSet: with a character set {other:#x} that is not an NSCharacterSet"));
    };
    let r = match &b {
        CharSet::Explicit(e) => e.iter().all(|c| a.contains(*c)),
        _ => (0..=0x10ffffu32).all(|c| !b.contains(c) || a.contains(c)),
    };
    m.ret_bool(r);
}

fn add_characters_in_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = super::string::to_rust(m, s);
    let add: BTreeSet<u32> = text.encode_utf16().map(|u| u as u32).collect();
    let cur = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let new = match cur {
        CharSet::Explicit(mut e) => {
            e.extend(add);
            CharSet::Explicit(e)
        }
        other => CharSet::Union(vec![other, CharSet::Explicit(add)]),
    };
    m.objc.set_host(this, new);
}

fn add_characters_in_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let add: BTreeSet<u32> = (loc..loc + len).collect();
    let cur = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let new = match cur {
        CharSet::Explicit(mut e) => {
            e.extend(add);
            CharSet::Explicit(e)
        }
        other => CharSet::Union(vec![other, CharSet::Explicit(add)]),
    };
    m.objc.set_host(this, new);
}

fn form_union(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let b = m.objc.host::<CharSet>(other).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    m.objc.set_host(this, CharSet::Union(vec![a, b]));
}

fn form_intersection(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let Some(b) = m.objc.host::<CharSet>(other).cloned() else {
        m.crash(&format!("formIntersectionWithCharacterSet: with a character set {other:#x} that is not an NSCharacterSet"));
    };
    m.objc.set_host(this, CharSet::Intersection(vec![a, b]));
}

fn invert(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    m.objc.set_host(this, CharSet::Inverted(Box::new(a)));
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, CharSet::Explicit(BTreeSet::new()));
    m.ret_u32(this);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let s = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let cls = objc::class_named(m, "NSCharacterSet");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, s);
    m.ret_u32(o);
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let s = m.objc.host::<CharSet>(this).cloned().unwrap_or(CharSet::Explicit(BTreeSet::new()));
    let cls = objc::class_named(m, "NSMutableCharacterSet");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, s);
    m.ret_u32(o);
}

const PREDEFINED: &[(&str, crate::HostFn)] = &[
    ("whitespaceCharacterSet", whitespace),
    ("whitespaceAndNewlineCharacterSet", whitespace_newline),
    ("newlineCharacterSet", newline),
    ("decimalDigitCharacterSet", decimal),
    ("letterCharacterSet", letters),
    ("alphanumericCharacterSet", alphanumeric),
    ("punctuationCharacterSet", punctuation),
    ("uppercaseLetterCharacterSet", uppercase),
    ("lowercaseLetterCharacterSet", lowercase),
    ("nonBaseCharacterSet", non_base),
    ("symbolCharacterSet", symbol),
    ("URLQueryAllowedCharacterSet", url_query),
    ("URLFragmentAllowedCharacterSet", url_fragment),
    ("URLPathAllowedCharacterSet", url_path),
    ("URLHostAllowedCharacterSet", url_host),
    ("URLUserAllowedCharacterSet", url_user),
    ("URLPasswordAllowedCharacterSet", url_password),
    ("characterSetWithCharactersInString:", with_characters_in_string),
    ("characterSetWithRange:", with_range),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSCharacterSet",
        superclass: Some("NSObject"),
        class_methods: PREDEFINED,
        instance_methods: &[
            ("init", init),
            ("characterIsMember:", character_is_member),
            ("longCharacterIsMember:", long_character_is_member),
            ("invertedSet", inverted_set),
            ("isSupersetOfSet:", is_superset_of_set),
            ("copyWithZone:", copy_with_zone),
            ("mutableCopyWithZone:", mutable_copy_with_zone),
        ],
    },
    ClassTemplate {
        name: "NSMutableCharacterSet",
        superclass: Some("NSCharacterSet"),
        class_methods: &[],
        instance_methods: &[
            ("addCharactersInString:", add_characters_in_string),
            ("addCharactersInRange:", add_characters_in_range),
            ("removeCharactersInString:", remove_characters_in_string),
            ("removeCharactersInRange:", remove_characters_in_range),
            ("formUnionWithCharacterSet:", form_union),
            ("formIntersectionWithCharacterSet:", form_intersection),
            ("invert", invert),
        ],
    },
];

fn control_character_set(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let set: std::collections::BTreeSet<u32> = (0..0x20).chain(0x7F..0xA0).chain([0xAD, 0x200B, 0x200C, 0x200D, 0x200E, 0x200F, 0x2028, 0x2029, 0xFEFF]).collect();
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, super::charset::CharSet::Explicit(set));
    let r = autorelease(m, o);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "NSCharacterSet", class_methods: &[("controlCharacterSet", control_character_set)], instance_methods: &[] },
];

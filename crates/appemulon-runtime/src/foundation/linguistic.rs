use super::string::{get_or_constant, to_rust, utf16};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, autorelease, free_object, msg, CategoryTemplate, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const OMIT_WORDS: u32 = 1 << 0;
const OMIT_PUNCTUATION: u32 = 1 << 1;
const OMIT_WHITESPACE: u32 = 1 << 2;
const OMIT_OTHER: u32 = 1 << 3;

const SCHEME_TOKEN_TYPE: &str = "TokenType";
const SCHEME_LANGUAGE: &str = "Language";
const SCHEME_SCRIPT: &str = "Script";
const RULE_SCHEMES: &[&str] = &[SCHEME_TOKEN_TYPE, SCHEME_LANGUAGE, SCHEME_SCRIPT];
const UNDETERMINED: &str = "und";
const COMMON_SCRIPT: &str = "Zyyy";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Word,
    Punctuation,
    Whitespace,
    Other,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::Word => "Word",
            Kind::Punctuation => "Punctuation",
            Kind::Whitespace => "Whitespace",
            Kind::Other => "Other",
        }
    }

    fn omitted(self, options: u32) -> bool {
        let bit = match self {
            Kind::Word => OMIT_WORDS,
            Kind::Punctuation => OMIT_PUNCTUATION,
            Kind::Whitespace => OMIT_WHITESPACE,
            Kind::Other => OMIT_OTHER,
        };
        options & bit != 0
    }
}

#[derive(Clone, Debug)]
struct Token {
    start: usize,
    len: usize,
    kind: Kind,
    script: &'static str,
    sentence: (usize, usize),
}

fn is_punctuation(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation() && !matches!(c, '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~');
    }
    matches!(c as u32,
        0x00a1 | 0x00a7 | 0x00ab | 0x00b6 | 0x00b7 | 0x00bb | 0x00bf
        | 0x037e | 0x0387
        | 0x055a..=0x055f | 0x0589 | 0x058a
        | 0x05be | 0x05c0 | 0x05c3 | 0x05c6 | 0x05f3 | 0x05f4
        | 0x060c | 0x060d | 0x061b | 0x061e | 0x061f | 0x066a..=0x066d | 0x06d4
        | 0x0964 | 0x0965 | 0x0970 | 0x0e4f | 0x0e5a | 0x0e5b | 0x10fb
        | 0x2010..=0x2027 | 0x2030..=0x2043 | 0x2045..=0x2051 | 0x2053..=0x205e
        | 0x207d | 0x207e | 0x208d | 0x208e
        | 0x2308..=0x230b | 0x2329 | 0x232a | 0x2768..=0x2775 | 0x27c5 | 0x27c6 | 0x27e6..=0x27ef
        | 0x2983..=0x2998 | 0x29d8..=0x29db | 0x29fc | 0x29fd
        | 0x2e00..=0x2e4f
        | 0x3001..=0x3003 | 0x3008..=0x3011 | 0x3014..=0x301f | 0x3030 | 0x303d | 0x30a0 | 0x30fb
        | 0xfe10..=0xfe19 | 0xfe30..=0xfe52 | 0xfe54..=0xfe61 | 0xfe63 | 0xfe68 | 0xfe6a | 0xfe6b
        | 0xff01..=0xff03 | 0xff05..=0xff0a | 0xff0c..=0xff0f | 0xff1a | 0xff1b | 0xff1f | 0xff20
        | 0xff3b..=0xff3d | 0xff3f | 0xff5b | 0xff5d | 0xff5f..=0xff65)
}

fn script_of(c: char) -> Option<&'static str> {
    let v = c as u32;
    Some(match v {
        0x41..=0x5a | 0x61..=0x7a | 0xaa | 0xba | 0xc0..=0xd6 | 0xd8..=0xf6 | 0xf8..=0x24f | 0x1e00..=0x1eff | 0x2c60..=0x2c7f | 0xa720..=0xa7ff | 0xff21..=0xff3a | 0xff41..=0xff5a => "Latn",
        0x370..=0x3ff | 0x1f00..=0x1fff => "Grek",
        0x400..=0x52f | 0x2de0..=0x2dff | 0xa640..=0xa69f => "Cyrl",
        0x531..=0x58f => "Armn",
        0x590..=0x5ff | 0xfb1d..=0xfb4f => "Hebr",
        0x600..=0x6ff | 0x750..=0x77f | 0x8a0..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff => "Arab",
        0x900..=0x97f => "Deva",
        0x980..=0x9ff => "Beng",
        0xa00..=0xa7f => "Guru",
        0xa80..=0xaff => "Gujr",
        0xb00..=0xb7f => "Orya",
        0xb80..=0xbff => "Taml",
        0xc00..=0xc7f => "Telu",
        0xc80..=0xcff => "Knda",
        0xd00..=0xd7f => "Mlym",
        0xd80..=0xdff => "Sinh",
        0xe00..=0xe7f => "Thai",
        0xe80..=0xeff => "Laoo",
        0xf00..=0xfff => "Tibt",
        0x1000..=0x109f => "Mymr",
        0x10a0..=0x10ff | 0x2d00..=0x2d2f => "Geor",
        0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7ff | 0xffa0..=0xffdc => "Kore",
        0x1200..=0x139f => "Ethi",
        0x13a0..=0x13ff => "Cher",
        0x1780..=0x17ff => "Khmr",
        0x1800..=0x18af => "Mong",
        0x3040..=0x309f | 0x30a0..=0x30ff | 0x31f0..=0x31ff | 0xff66..=0xff9f => "Jpan",
        0x2e80..=0x2fdf | 0x3005 | 0x3007 | 0x3021..=0x3029 | 0x3038..=0x303b | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2fa1f => "Hani",
        _ => return None,
    })
}

fn script_language(script: &str) -> Option<&'static str> {
    Some(match script {
        "Grek" => "el",
        "Armn" => "hy",
        "Hebr" => "he",
        "Guru" => "pa",
        "Gujr" => "gu",
        "Orya" => "or",
        "Taml" => "ta",
        "Telu" => "te",
        "Knda" => "kn",
        "Mlym" => "ml",
        "Sinh" => "si",
        "Thai" => "th",
        "Laoo" => "lo",
        "Tibt" => "bo",
        "Mymr" => "my",
        "Geor" => "ka",
        "Kore" => "ko",
        "Cher" => "chr",
        "Khmr" => "km",
        "Mong" => "mn",
        "Jpan" => "ja",
        _ => return None,
    })
}

fn token_script(chars: &[char]) -> &'static str {
    let scripts: Vec<&'static str> = chars.iter().filter_map(|c| script_of(*c)).collect();
    if scripts.contains(&"Jpan") {
        return "Jpan";
    }
    scripts.first().copied().unwrap_or(COMMON_SCRIPT)
}

fn kind_of(chars: &[char]) -> Kind {
    match chars.first() {
        Some(c) if c.is_whitespace() => Kind::Whitespace,
        _ if chars.iter().any(|c| c.is_alphanumeric() || script_of(*c).is_some()) => Kind::Word,
        _ if chars.iter().all(|c| is_punctuation(*c)) => Kind::Punctuation,
        _ => Kind::Other,
    }
}

fn analyse(units: &[u16]) -> Vec<Token> {
    let sentences = crate::frameworks::cftokenizer::sentence_ranges(units);
    let mut out = Vec::new();
    for (start, len) in crate::frameworks::cftokenizer::word_boundary_ranges(units) {
        let (start, len) = (start as usize, len as usize);
        let chars: Vec<char> = char::decode_utf16(units[start..start + len].iter().copied()).map(|c| c.unwrap_or('\u{fffd}')).collect();
        let sentence = sentences.iter().find(|(s, l)| start >= *s as usize && start < (*s + *l) as usize).map(|(s, l)| (*s as usize, *l as usize)).unwrap_or((start, len));
        out.push(Token { start, len, kind: kind_of(&chars), script: token_script(&chars), sentence });
    }
    out
}

fn sentence_language(tokens: &[Token], sentence: (usize, usize)) -> Option<&'static str> {
    tokens.iter().filter(|t| t.sentence == sentence && t.kind == Kind::Word).find_map(|t| script_language(t.script))
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TaggerData {
    schemes: Id,
    options: u32,
    string: Id,
    orthographies: Vec<(usize, usize, Id)>,
}

fn tagger(m: &mut Machine, this: Id) -> &mut TaggerData {
    if m.objc.host::<TaggerData>(this).is_none() {
        m.objc.set_host(this, TaggerData::default());
    }
    m.objc.host_mut::<TaggerData>(this).expect("tagger")
}

struct Analysis {
    units: Vec<u16>,
    tokens: Vec<Token>,
    orthographies: Vec<(usize, usize, Id)>,
    schemes: Vec<String>,
}

fn analysis(m: &mut Machine, this: Id) -> Analysis {
    let (string, schemes, orthographies) = {
        let d = tagger(m, this);
        (d.string, d.schemes, d.orthographies.clone())
    };
    let units = if string == NIL { Vec::new() } else { utf16(&to_rust(m, string)) };
    let schemes = if schemes == NIL { Vec::new() } else { super::array::items_of(m, schemes).into_iter().map(|s| to_rust(m, s)).collect() };
    let tokens = analyse(&units);
    Analysis { units, tokens, orthographies, schemes }
}

fn orthography_language(m: &mut Machine, a: &Analysis, at: usize, script: &str) -> Option<String> {
    let o = a.orthographies.iter().rev().find(|(s, l, _)| at >= *s && at < s + l).map(|x| x.2)?;
    let s = super::string::new_autoreleased(m, script);
    let lang = msg(m, o, "dominantLanguageForScript:", &[s]);
    (lang != NIL).then(|| to_rust(m, lang))
}

fn tag_for(m: &mut Machine, a: &Analysis, t: &Token, scheme: &str) -> Option<String> {
    if !a.schemes.iter().any(|s| s == scheme) {
        return None;
    }
    match scheme {
        SCHEME_TOKEN_TYPE => Some(t.kind.tag().to_string()),
        SCHEME_SCRIPT => Some(t.script.to_string()),
        SCHEME_LANGUAGE => {
            let script = if t.script == COMMON_SCRIPT {
                a.tokens.iter().filter(|x| x.sentence == t.sentence).map(|x| x.script).find(|s| *s != COMMON_SCRIPT).unwrap_or(COMMON_SCRIPT)
            } else {
                t.script
            };
            if let Some(l) = orthography_language(m, a, t.start, script) {
                return Some(l);
            }
            let detected = if t.script == COMMON_SCRIPT { sentence_language(&a.tokens, t.sentence) } else { script_language(t.script).or_else(|| sentence_language(&a.tokens, t.sentence)) };
            Some(detected.unwrap_or(UNDETERMINED).to_string())
        }
        _ => None,
    }
}

fn tag_object(m: &mut Machine, tag: Option<String>) -> Id {
    match tag {
        Some(t) => get_or_constant(m, &t),
        None => NIL,
    }
}

fn selected<'a>(a: &'a Analysis, loc: usize, len: usize, options: u32) -> impl Iterator<Item = &'a Token> {
    let end = loc.saturating_add(len);
    a.tokens.iter().filter(move |t| t.start < end && t.start + t.len > loc && !t.kind.omitted(options))
}

fn scheme_name(m: &mut Machine, scheme: Id) -> String {
    if scheme == NIL {
        String::new()
    } else {
        to_rust(m, scheme)
    }
}

fn range_value(m: &mut Machine, loc: usize, len: usize) -> Id {
    objc::msg_class(m, "NSValue", "valueWithRange:", &[loc as u32, len as u32])
}

fn write_range(m: &mut Machine, p: GuestPtr, loc: usize, len: usize) {
    if p != 0 {
        m.mem_mut().write_u32(p, loc as u32);
        m.mem_mut().write_u32(p + 4, len as u32);
    }
}

fn enumerate(m: &mut Machine, a: &Analysis, loc: u32, len: u32, scheme: &str, options: u32, block: GuestPtr) {
    if block == 0 {
        return;
    }
    let tokens: Vec<Token> = selected(a, loc as usize, len as usize, options).cloned().collect();
    let stop = super::util::new_stop(m);
    for t in tokens {
        let tag = tag_for(m, a, &t, scheme);
        let tag = tag_object(m, tag);
        super::util::call_block(m, block, &[tag, t.start as u32, t.len as u32, t.sentence.0 as u32, t.sentence.1 as u32, stop]);
        if m.mem().read_u32(stop) & 0xff != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn tags_in_range(m: &mut Machine, a: &Analysis, loc: u32, len: u32, scheme: &str, options: u32, ranges_out: GuestPtr) -> Id {
    let tokens: Vec<Token> = selected(a, loc as usize, len as usize, options).cloned().collect();
    let null = objc::msg_class(m, "NSNull", "null", &[]);
    let mut tags = Vec::with_capacity(tokens.len());
    let mut ranges = Vec::with_capacity(tokens.len());
    for t in &tokens {
        let tag = tag_for(m, a, t, scheme);
        let o = tag_object(m, tag);
        tags.push(if o == NIL { null } else { o });
        if ranges_out != 0 {
            ranges.push(range_value(m, t.start, t.len));
        }
    }
    if ranges_out != 0 {
        let r = super::array::new_array_autoreleased(m, &ranges);
        m.mem_mut().write_u32(ranges_out, r);
    }
    super::array::new_array_autoreleased(m, &tags)
}

fn available_schemes(m: &mut Machine) {
    let (_cls, _sel, _language): (Class, Sel, Id) = m.args();
    let items: Vec<Id> = RULE_SCHEMES.iter().map(|s| get_or_constant(m, s)).collect();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn init_with_schemes(m: &mut Machine) {
    let (this, _sel, schemes, options): (Id, Sel, Id, u32) = m.args();
    let schemes = if schemes == NIL { super::array::new_array(m, &[]) } else { msg(m, schemes, "copy", &[]) };
    let d = tagger(m, this);
    d.schemes = schemes;
    d.options = options;
    m.ret_u32(this);
}

fn tag_schemes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tagger(m, this).schemes;
    m.ret_u32(r);
}

fn string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tagger(m, this).string;
    m.ret_u32(r);
}

fn set_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    objc::retain(m, s);
    let (old, orthographies) = {
        let d = tagger(m, this);
        (std::mem::replace(&mut d.string, s), std::mem::take(&mut d.orthographies))
    };
    objc::release(m, old);
    for (_, _, o) in orthographies {
        objc::release(m, o);
    }
}

fn string_edited(m: &mut Machine) {
    let (this, _sel, loc, len, delta): (Id, Sel, u32, u32, i32) = m.args();
    let (loc, end) = (loc as usize, loc as usize + len as usize);
    let d = tagger(m, this);
    for (s, l, _) in d.orthographies.iter_mut() {
        let e = *s + *l;
        if *s >= end {
            *s = (*s as i64 + delta as i64).max(loc as i64) as usize;
        } else if e > loc {
            *l = (*l as i64 + delta as i64).max(0) as usize;
        }
    }
}

fn set_orthography(m: &mut Machine) {
    let (this, _sel, o, loc, len): (Id, Sel, Id, u32, u32) = m.args();
    if o == NIL {
        return;
    }
    objc::retain(m, o);
    tagger(m, this).orthographies.push((loc as usize, len as usize, o));
}

fn orthography_at(m: &mut Machine) {
    let (this, _sel, at, range): (Id, Sel, u32, GuestPtr) = m.args();
    let found = tagger(m, this).orthographies.iter().rev().find(|(s, l, _)| (at as usize) >= *s && (at as usize) < s + l).copied();
    let r = match found {
        Some((s, l, o)) => {
            write_range(m, range, s, l);
            o
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn enumerate_tags(m: &mut Machine) {
    let (this, _sel, loc, len, scheme, options, block): (Id, Sel, u32, u32, Id, u32, GuestPtr) = m.args();
    let a = analysis(m, this);
    let scheme = scheme_name(m, scheme);
    enumerate(m, &a, loc, len, &scheme, options, block);
}

fn tag_at_index(m: &mut Machine) {
    let (this, _sel, at, scheme, token_range, sentence_range): (Id, Sel, u32, Id, GuestPtr, GuestPtr) = m.args();
    let a = analysis(m, this);
    if at as usize >= a.units.len() {
        objc::raise_exception(m, "NSRangeException", &format!("index {at} out of bounds; string length {}", a.units.len()));
    }
    let scheme = scheme_name(m, scheme);
    let t = a.tokens.iter().find(|t| (at as usize) >= t.start && (at as usize) < t.start + t.len).cloned();
    let r = match t {
        Some(t) => {
            write_range(m, token_range, t.start, t.len);
            write_range(m, sentence_range, t.sentence.0, t.sentence.1);
            let tag = tag_for(m, &a, &t, &scheme);
            tag_object(m, tag)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn possible_tags(m: &mut Machine) {
    let (this, _sel, at, scheme, token_range, sentence_range, scores): (Id, Sel, u32, Id, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let a = analysis(m, this);
    if at as usize >= a.units.len() {
        objc::raise_exception(m, "NSRangeException", &format!("index {at} out of bounds; string length {}", a.units.len()));
    }
    let scheme = scheme_name(m, scheme);
    let t = a.tokens.iter().find(|t| (at as usize) >= t.start && (at as usize) < t.start + t.len).cloned();
    let tag = match &t {
        Some(t) => {
            write_range(m, token_range, t.start, t.len);
            write_range(m, sentence_range, t.sentence.0, t.sentence.1);
            let tag = tag_for(m, &a, t, &scheme);
            tag_object(m, tag)
        }
        None => NIL,
    };
    if tag == NIL {
        if scores != 0 {
            m.mem_mut().write_u32(scores, NIL);
        }
        m.ret_u32(NIL);
        return;
    }
    if scores != 0 {
        let one = super::number::new_number_autoreleased(m, super::number::NumberData::Double(1.0));
        let s = super::array::new_array_autoreleased(m, &[one]);
        m.mem_mut().write_u32(scores, s);
    }
    let r = super::array::new_array_autoreleased(m, &[tag]);
    m.ret_u32(r);
}

fn tagger_tags_in_range(m: &mut Machine) {
    let (this, _sel, loc, len, scheme, options, ranges): (Id, Sel, u32, u32, Id, u32, GuestPtr) = m.args();
    let a = analysis(m, this);
    let scheme = scheme_name(m, scheme);
    let r = tags_in_range(m, &a, loc, len, &scheme, options, ranges);
    m.ret_u32(r);
}

fn sentence_range_for_range(m: &mut Machine) {
    let (dest, (this, _sel, loc, len)): (GuestPtr, (Id, Sel, u32, u32)) = m.args_stret();
    let a = analysis(m, this);
    let sentences = crate::frameworks::cftokenizer::sentence_ranges(&a.units);
    let (loc, end) = (loc as usize, loc as usize + len as usize);
    let covering: Vec<(usize, usize)> = sentences
        .iter()
        .map(|(s, l)| (*s as usize, (*s + *l) as usize))
        .filter(|(s, e)| if len == 0 { loc >= *s && loc < *e } else { *s < end && *e > loc })
        .collect();
    let (s, e) = match (covering.first(), covering.last()) {
        (Some(first), Some(last)) => (first.0, last.1),
        _ => (loc.min(a.units.len()), loc.min(a.units.len())),
    };
    m.ret_words(dest, &[s as u32, (e - s) as u32]);
}

fn tagger_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host_mut::<TaggerData>(this) {
        let mut owned = vec![d.schemes, d.string];
        owned.extend(d.orthographies.drain(..).map(|x| x.2));
        super::util::release_all(m, &owned);
    }
    free_object(m, this);
}

fn string_analysis(m: &mut Machine, this: Id, scheme: &str, orthography: Id) -> Analysis {
    let units = utf16(&to_rust(m, this));
    let orthographies = if orthography == NIL { Vec::new() } else { vec![(0, units.len(), orthography)] };
    let tokens = analyse(&units);
    Analysis { units, tokens, orthographies, schemes: vec![scheme.to_string()] }
}

fn string_enumerate_tags(m: &mut Machine) {
    let (this, _sel, loc, len, scheme, options, orthography, block): (Id, Sel, u32, u32, Id, u32, Id, GuestPtr) = m.args();
    let scheme = scheme_name(m, scheme);
    let a = string_analysis(m, this, &scheme, orthography);
    enumerate(m, &a, loc, len, &scheme, options, block);
}

fn string_tags_in_range(m: &mut Machine) {
    let (this, _sel, loc, len, scheme, options, orthography, ranges): (Id, Sel, u32, u32, Id, u32, Id, GuestPtr) = m.args();
    let scheme = scheme_name(m, scheme);
    let a = string_analysis(m, this, &scheme, orthography);
    let r = tags_in_range(m, &a, loc, len, &scheme, options, ranges);
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct OrthographyData {
    script: Id,
    map: Id,
}

fn orthography(m: &mut Machine, this: Id) -> (Id, Id) {
    match m.objc.host::<OrthographyData>(this) {
        Some(d) => (d.script, d.map),
        None => m.crash(&format!("{this:#x} is not an initialised NSOrthography")),
    }
}

fn init_orthography(m: &mut Machine, this: Id, script: Id, map: Id) -> Id {
    if script == NIL || map == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "NSOrthography needs a dominant script and a language map");
    }
    let script = msg(m, script, "copy", &[]);
    let map = msg(m, map, "copy", &[]);
    m.objc.set_host(this, OrthographyData { script, map });
    this
}

fn orthography_with(m: &mut Machine) {
    let (cls, _sel, script, map): (Class, Sel, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = init_orthography(m, o, script, map);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn orthography_init(m: &mut Machine) {
    let (this, _sel, script, map): (Id, Sel, Id, Id) = m.args();
    let r = init_orthography(m, this, script, map);
    m.ret_u32(r);
}

fn languages_for(m: &mut Machine, this: Id, script: Id) -> Id {
    let (_, map) = orthography(m, this);
    if script == NIL {
        return NIL;
    }
    msg(m, map, "objectForKey:", &[script])
}

fn first_language(m: &mut Machine, this: Id, script: Id) -> Id {
    let langs = languages_for(m, this, script);
    if langs == NIL || msg(m, langs, "count", &[]) == 0 {
        return NIL;
    }
    msg(m, langs, "objectAtIndex:", &[0])
}

fn dominant_script(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = orthography(m, this).0;
    m.ret_u32(r);
}

fn language_map(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = orthography(m, this).1;
    m.ret_u32(r);
}

fn languages_for_script(m: &mut Machine) {
    let (this, _sel, script): (Id, Sel, Id) = m.args();
    let r = languages_for(m, this, script);
    m.ret_u32(r);
}

fn dominant_language_for_script(m: &mut Machine) {
    let (this, _sel, script): (Id, Sel, Id) = m.args();
    let r = first_language(m, this, script);
    m.ret_u32(r);
}

fn dominant_language(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (script, _) = orthography(m, this);
    let r = first_language(m, this, script);
    m.ret_u32(r);
}

fn all_scripts(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (script, map) = orthography(m, this);
    let mut out = vec![script];
    for (k, _) in super::dictionary::entries(m, map) {
        if !super::util::obj_equal(m, k, script) {
            out.push(k);
        }
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn all_languages(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (script, map) = orthography(m, this);
    let mut keys = vec![script];
    for (k, _) in super::dictionary::entries(m, map) {
        if !super::util::obj_equal(m, k, script) {
            keys.push(k);
        }
    }
    let mut out: Vec<Id> = Vec::new();
    for k in keys {
        let langs = msg(m, map, "objectForKey:", &[k]);
        if langs == NIL {
            continue;
        }
        for l in super::array::items_of(m, langs) {
            let mut seen = false;
            for o in &out {
                if super::util::obj_equal(m, *o, l) {
                    seen = true;
                    break;
                }
            }
            if !seen {
                out.push(l);
            }
        }
    }
    let r = super::array::new_array_autoreleased(m, &out);
    m.ret_u32(r);
}

fn orthography_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = this == other
        || match (m.objc.host::<OrthographyData>(this).map(|d| (d.script, d.map)), m.objc.host::<OrthographyData>(other).map(|d| (d.script, d.map))) {
            (Some((s1, m1)), Some((s2, m2))) => super::util::obj_equal(m, s1, s2) && super::util::obj_equal(m, m1, m2),
            _ => false,
        };
    m.ret_bool(r);
}

fn orthography_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (script, _) = orthography(m, this);
    let r = super::util::obj_hash(m, script);
    m.ret_u32(r);
}

fn orthography_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (script, map) = orthography(m, this);
    let s = to_rust(m, script);
    let d = super::util::describe(m, map);
    let r = super::string::new_autoreleased(m, &format!("{s} {d}"));
    m.ret_u32(r);
}

fn orthography_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn orthography_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((s, d)) = m.objc.host::<OrthographyData>(this).map(|d| (d.script, d.map)) {
        objc::release(m, s);
        objc::release(m, d);
    }
    free_object(m, this);
}

macro_rules! names {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr {
            let s = get_or_constant(m, $v);
            let cell = m.alloc_static(4);
            m.mem_mut().write_u32(cell, s);
            cell
        })*
    };
}

names! {
    scheme_token_type => SCHEME_TOKEN_TYPE,
    scheme_lexical_class => "LexicalClass",
    scheme_name_type => "NameType",
    scheme_name_type_or_lexical_class => "NameTypeOrLexicalClass",
    scheme_lemma => "Lemma",
    scheme_language => SCHEME_LANGUAGE,
    scheme_script => SCHEME_SCRIPT,
    tag_word => "Word",
    tag_punctuation => "Punctuation",
    tag_whitespace => "Whitespace",
    tag_other => "Other",
    tag_noun => "Noun",
    tag_verb => "Verb",
    tag_adjective => "Adjective",
    tag_adverb => "Adverb",
    tag_pronoun => "Pronoun",
    tag_determiner => "Determiner",
    tag_particle => "Particle",
    tag_preposition => "Preposition",
    tag_number => "Number",
    tag_conjunction => "Conjunction",
    tag_interjection => "Interjection",
    tag_classifier => "Classifier",
    tag_idiom => "Idiom",
    tag_other_word => "OtherWord",
    tag_sentence_terminator => "SentenceTerminator",
    tag_open_quote => "OpenQuote",
    tag_close_quote => "CloseQuote",
    tag_open_parenthesis => "OpenParenthesis",
    tag_close_parenthesis => "CloseParenthesis",
    tag_word_joiner => "WordJoiner",
    tag_dash => "Dash",
    tag_other_punctuation => "OtherPunctuation",
    tag_paragraph_break => "ParagraphBreak",
    tag_other_whitespace => "OtherWhitespace",
    tag_personal_name => "PersonalName",
    tag_place_name => "PlaceName",
    tag_organization_name => "OrganizationName",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSLinguisticTagSchemeTokenType", scheme_token_type),
    ("_NSLinguisticTagSchemeLexicalClass", scheme_lexical_class),
    ("_NSLinguisticTagSchemeNameType", scheme_name_type),
    ("_NSLinguisticTagSchemeNameTypeOrLexicalClass", scheme_name_type_or_lexical_class),
    ("_NSLinguisticTagSchemeLemma", scheme_lemma),
    ("_NSLinguisticTagSchemeLanguage", scheme_language),
    ("_NSLinguisticTagSchemeScript", scheme_script),
    ("_NSLinguisticTagWord", tag_word),
    ("_NSLinguisticTagPunctuation", tag_punctuation),
    ("_NSLinguisticTagWhitespace", tag_whitespace),
    ("_NSLinguisticTagOther", tag_other),
    ("_NSLinguisticTagNoun", tag_noun),
    ("_NSLinguisticTagVerb", tag_verb),
    ("_NSLinguisticTagAdjective", tag_adjective),
    ("_NSLinguisticTagAdverb", tag_adverb),
    ("_NSLinguisticTagPronoun", tag_pronoun),
    ("_NSLinguisticTagDeterminer", tag_determiner),
    ("_NSLinguisticTagParticle", tag_particle),
    ("_NSLinguisticTagPreposition", tag_preposition),
    ("_NSLinguisticTagNumber", tag_number),
    ("_NSLinguisticTagConjunction", tag_conjunction),
    ("_NSLinguisticTagInterjection", tag_interjection),
    ("_NSLinguisticTagClassifier", tag_classifier),
    ("_NSLinguisticTagIdiom", tag_idiom),
    ("_NSLinguisticTagOtherWord", tag_other_word),
    ("_NSLinguisticTagSentenceTerminator", tag_sentence_terminator),
    ("_NSLinguisticTagOpenQuote", tag_open_quote),
    ("_NSLinguisticTagCloseQuote", tag_close_quote),
    ("_NSLinguisticTagOpenParenthesis", tag_open_parenthesis),
    ("_NSLinguisticTagCloseParenthesis", tag_close_parenthesis),
    ("_NSLinguisticTagWordJoiner", tag_word_joiner),
    ("_NSLinguisticTagDash", tag_dash),
    ("_NSLinguisticTagOtherPunctuation", tag_other_punctuation),
    ("_NSLinguisticTagParagraphBreak", tag_paragraph_break),
    ("_NSLinguisticTagOtherWhitespace", tag_other_whitespace),
    ("_NSLinguisticTagPersonalName", tag_personal_name),
    ("_NSLinguisticTagPlaceName", tag_place_name),
    ("_NSLinguisticTagOrganizationName", tag_organization_name),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSLinguisticTagger",
        superclass: Some("NSObject"),
        class_methods: &[("availableTagSchemesForLanguage:", available_schemes)],
        instance_methods: &[
            ("initWithTagSchemes:options:", init_with_schemes),
            ("tagSchemes", tag_schemes),
            ("string", string),
            ("setString:", set_string),
            ("stringEditedInRange:changeInLength:", string_edited),
            ("setOrthography:range:", set_orthography),
            ("orthographyAtIndex:effectiveRange:", orthography_at),
            ("enumerateTagsInRange:scheme:options:usingBlock:", enumerate_tags),
            ("tagAtIndex:scheme:tokenRange:sentenceRange:", tag_at_index),
            ("possibleTagsAtIndex:scheme:tokenRange:sentenceRange:scores:", possible_tags),
            ("tagsInRange:scheme:options:tokenRanges:", tagger_tags_in_range),
            ("sentenceRangeForRange:", sentence_range_for_range),
            ("dealloc", tagger_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSOrthography",
        superclass: Some("NSObject"),
        class_methods: &[("orthographyWithDominantScript:languageMap:", orthography_with)],
        instance_methods: &[
            ("initWithDominantScript:languageMap:", orthography_init),
            ("dominantScript", dominant_script),
            ("languageMap", language_map),
            ("languagesForScript:", languages_for_script),
            ("dominantLanguageForScript:", dominant_language_for_script),
            ("dominantLanguage", dominant_language),
            ("allScripts", all_scripts),
            ("allLanguages", all_languages),
            ("isEqual:", orthography_equal),
            ("hash", orthography_hash),
            ("description", orthography_description),
            ("copyWithZone:", orthography_copy),
            ("dealloc", orthography_dealloc),
        ],
    },
];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "NSString",
    class_methods: &[],
    instance_methods: &[
        ("enumerateLinguisticTagsInRange:scheme:options:orthography:usingBlock:", string_enumerate_tags),
        ("linguisticTagsInRange:scheme:options:orthography:tokenRanges:", string_tags_in_range),
    ],
}];

#[cfg(test)]
mod tests {
    use super::analyse;
    use crate::foundation::string::{from_utf16, utf16};
    use crate::testbench::Bench;

    fn token_texts(text: &str) -> Vec<(String, &'static str)> {
        let units = utf16(text);
        analyse(&units).into_iter().map(|t| (from_utf16(&units[t.start..t.start + t.len]), t.kind.tag())).collect()
    }

    #[test]
    fn tokens_are_classified_by_rule() {
        let got = token_texts("Don't stop, 3.5 km! $5 \u{00ab}oui\u{00bb}");
        let want: Vec<(String, &str)> = [
            ("Don't", "Word"),
            (" ", "Whitespace"),
            ("stop", "Word"),
            (",", "Punctuation"),
            (" ", "Whitespace"),
            ("3.5", "Word"),
            (" ", "Whitespace"),
            ("km", "Word"),
            ("!", "Punctuation"),
            (" ", "Whitespace"),
            ("$", "Other"),
            ("5", "Word"),
            (" ", "Whitespace"),
            ("\u{00ab}", "Punctuation"),
            ("oui", "Word"),
            ("\u{00bb}", "Punctuation"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), *b))
        .collect();
        assert_eq!(got, want);
        let units = utf16("Hi there. Привет мир. こんにちは");
        let scripts: Vec<&str> = analyse(&units).iter().map(|t| t.script).collect();
        assert_eq!(scripts, ["Latn", "Zyyy", "Latn", "Zyyy", "Zyyy", "Cyrl", "Zyyy", "Cyrl", "Zyyy", "Zyyy", "Jpan", "Jpan", "Jpan", "Jpan", "Jpan"]);
    }

    fn strings(b: &mut Bench, arr: u32) -> Vec<Option<String>> {
        let n = b.msg(arr, "count", &[]);
        let null = b.class_msg("NSNull", "null", &[]);
        (0..n)
            .map(|i| {
                let o = b.msg(arr, "objectAtIndex:", &[i]);
                if o == null {
                    None
                } else {
                    b.to_string(o)
                }
            })
            .collect()
    }

    #[test]
    fn strings_report_tags_and_respect_omit_options() {
        let mut b = Bench::new();
        let s = b.string("Hello, world. Γεια σου");
        let len = b.msg(s, "length", &[]);
        let scheme = b.string("TokenType");
        let ranges = b.alloc(4);
        let tags = b.msg(s, "linguisticTagsInRange:scheme:options:orthography:tokenRanges:", &[0, len, scheme, 2 | 4, 0, ranges]);
        assert_eq!(strings(&mut b, tags), [Some("Word".into()), Some("Word".into()), Some("Word".into()), Some("Word".into())]);
        let r = b.read_u32(ranges);
        assert_eq!(b.msg(r, "count", &[]), 4);
        let second = b.msg(r, "objectAtIndex:", &[1]);
        let range = b.alloc(8);
        b.msg(second, "getValue:", &[range]);
        assert_eq!((b.read_u32(range), b.read_u32(range + 4)), (7, 5));
        let scheme = b.string("Language");
        let tags = b.msg(s, "linguisticTagsInRange:scheme:options:orthography:tokenRanges:", &[0, len, scheme, 2 | 4, 0, 0]);
        assert_eq!(strings(&mut b, tags), [Some("und".into()), Some("und".into()), Some("el".into()), Some("el".into())]);
        let scheme = b.string("LexicalClass");
        let tags = b.msg(s, "linguisticTagsInRange:scheme:options:orthography:tokenRanges:", &[0, len, scheme, 4, 0, 0]);
        assert_eq!(strings(&mut b, tags), vec![None; 6]);
    }

    #[test]
    fn tagger_finds_tokens_sentences_and_orthography_languages() {
        let mut b = Bench::new();
        let schemes = b.class_msg("NSLinguisticTagger", "availableTagSchemesForLanguage:", &[0]);
        assert_eq!(strings(&mut b, schemes), [Some("TokenType".into()), Some("Language".into()), Some("Script".into())]);
        let t = b.class_msg("NSLinguisticTagger", "alloc", &[]);
        let t = b.msg(t, "initWithTagSchemes:options:", &[schemes, 0]);
        let s = b.string("One two. Three four.");
        b.msg(t, "setString:", &[s]);
        let token = b.alloc(8);
        let sentence = b.alloc(8);
        let scheme = b.string("TokenType");
        let tag = b.msg(t, "tagAtIndex:scheme:tokenRange:sentenceRange:", &[10, scheme, token, sentence]);
        assert_eq!(b.to_string(tag).as_deref(), Some("Word"));
        assert_eq!((b.read_u32(token), b.read_u32(token + 4)), (9, 5));
        assert_eq!((b.read_u32(sentence), b.read_u32(sentence + 4)), (9, 11));
        let latn = b.string("Latn");
        let fr = b.string("fr");
        let langs = b.class_msg("NSArray", "arrayWithObject:", &[fr]);
        let map = b.class_msg("NSDictionary", "dictionaryWithObject:forKey:", &[langs, latn]);
        let o = b.class_msg("NSOrthography", "orthographyWithDominantScript:languageMap:", &[latn, map]);
        let lang = b.msg(o, "dominantLanguage", &[]);
        assert_eq!(b.to_string(lang).as_deref(), Some("fr"));
        b.msg(t, "setOrthography:range:", &[o, 0, 20]);
        let scheme = b.string("Language");
        let tag = b.msg(t, "tagAtIndex:scheme:tokenRange:sentenceRange:", &[0, scheme, token, sentence]);
        assert_eq!(b.to_string(tag).as_deref(), Some("fr"));
        let scheme = b.string("Lemma");
        assert_eq!(b.msg(t, "tagAtIndex:scheme:tokenRange:sentenceRange:", &[0, scheme, token, sentence]), 0);
    }
}

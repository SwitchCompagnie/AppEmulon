mod html;
mod rtf;

use crate::foundation::dictionary::{get_str, new_dict};
use crate::foundation::number::{new_number_autoreleased, NumberData};
use crate::foundation::string::{get_or_constant, new_autoreleased, to_rust, utf16};
use crate::foundation::textenc;
use crate::objc::{self, msg, msg_class, CategoryTemplate, Id, Sel, NIL};
use crate::uikit::color::{color_of, new_color, ColorData};
use crate::uikit::font::{face_with_traits, make_font, traits_of_name, FontData};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const TRAIT_ITALIC: u32 = 1;
const TRAIT_BOLD: u32 = 2;
const NATURAL_ALIGNMENT: u32 = 4;
const UTF8: u32 = 4;
const WINDOWS_LATIN1: u32 = 12;
const UTF16: u32 = 10;
const READ_CORRUPT_FILE: i32 = 259;
const READ_INAPPLICABLE_ENCODING: i32 = 261;
const WRITE_INAPPLICABLE_ENCODING: i32 = 517;
const READ_INAPPLICABLE_TYPE: i32 = 65806;
const WRITE_INAPPLICABLE_TYPE: i32 = 66062;

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Style {
    pub font: Option<Font>,
    pub color: Option<[f32; 4]>,
    pub background: Option<[f32; 4]>,
    pub underline: i64,
    pub link: Option<String>,
    pub alignment: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

pub struct Paragraph {
    pub runs: Vec<Run>,
    pub alignment: Option<u32>,
}

pub fn push_text(runs: &mut Vec<Run>, text: &str, style: &Style) {
    if text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.style == *style => last.text.push_str(text),
        _ => runs.push(Run { text: text.to_string(), style: style.clone() }),
    }
}

pub fn paragraphs(runs: &[Run]) -> Vec<Paragraph> {
    let mut out = Vec::new();
    let mut current = Paragraph { runs: Vec::new(), alignment: None };
    let mut started = false;
    for run in runs {
        for (i, piece) in run.text.split('\n').enumerate() {
            if i > 0 {
                if !started {
                    current.alignment = run.style.alignment;
                }
                out.push(std::mem::replace(&mut current, Paragraph { runs: Vec::new(), alignment: None }));
                started = false;
            }
            if !piece.is_empty() {
                if !started {
                    current.alignment = run.style.alignment;
                    started = true;
                }
                push_text(&mut current.runs, piece, &run.style);
            }
        }
    }
    if started {
        out.push(current);
    }
    out
}

pub fn text_of(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Plain,
    Rtf,
    Html,
}

impl Kind {
    fn named(name: &str) -> Option<Kind> {
        match name {
            "NSPlainText" => Some(Kind::Plain),
            "NSRTF" => Some(Kind::Rtf),
            "NSHTML" => Some(Kind::Html),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Plain => "NSPlainText",
            Kind::Rtf => "NSRTF",
            Kind::Html => "NSHTML",
        }
    }

    fn sniff(bytes: &[u8]) -> Kind {
        let start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(bytes.len());
        let head: Vec<u8> = bytes[start..].iter().take(512).map(u8::to_ascii_lowercase).collect();
        if head.starts_with(b"{\\rtf") {
            Kind::Rtf
        } else if head.starts_with(b"<!doctype html") || head.starts_with(b"<html") || (head.starts_with(b"<") && html::looks_like_markup(&head)) {
            Kind::Html
        } else {
            Kind::Plain
        }
    }
}

fn font_traits(m: &mut Machine, name: &str) -> u32 {
    crate::frameworks::coretext::catalog(m).into_iter().find(|e| e.ps == name).map(|e| e.traits & (TRAIT_BOLD | TRAIT_ITALIC)).unwrap_or_else(|| traits_of_name(name))
}

fn resolve_face(m: &mut Machine, font: &Font) -> (String, bool) {
    let mask = TRAIT_BOLD | TRAIT_ITALIC;
    let wanted = if font.bold { TRAIT_BOLD } else { 0 } | if font.italic { TRAIT_ITALIC } else { 0 };
    let catalog = crate::frameworks::coretext::catalog(m);
    let lower = font.name.to_ascii_lowercase();
    let entry = catalog.iter().find(|e| e.ps == font.name).or_else(|| catalog.iter().find(|e| e.family.to_ascii_lowercase() == lower));
    let Some(entry) = entry else {
        return (font.name.clone(), font.bold);
    };
    if entry.ps == font.name && entry.traits & mask == wanted {
        return (entry.ps.clone(), wanted & TRAIT_BOLD != 0);
    }
    let faces: Vec<(String, u32)> = catalog.iter().filter(|e| e.family == entry.family).map(|e| (e.ps.clone(), e.traits)).collect();
    match face_with_traits(&faces, "", wanted) {
        Some(ps) => (ps, wanted & TRAIT_BOLD != 0),
        None => (entry.ps.clone(), entry.traits & TRAIT_BOLD != 0),
    }
}

fn rgba(c: ColorData) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

fn style_of(m: &mut Machine, attrs: Id) -> Style {
    let mut style = Style::default();
    if attrs == NIL {
        return style;
    }
    let font = get_str(m, attrs, "NSFont");
    if font != NIL {
        let name_id = msg(m, font, "fontName", &[]);
        let name = if name_id == NIL { String::new() } else { to_rust(m, name_id) };
        let size = f32::from_bits(msg(m, font, "pointSize", &[]));
        let traits = font_traits(m, &name);
        let bold = traits & TRAIT_BOLD != 0 || m.objc.host::<FontData>(font).is_some_and(|f| f.bold);
        style.font = Some(Font { name, size, bold, italic: traits & TRAIT_ITALIC != 0 });
    }
    for (key, slot) in [("NSColor", &mut style.color), ("NSBackgroundColor", &mut style.background)] {
        let c = get_str(m, attrs, key);
        if c != NIL && objc::is_kind_of(m, c, "UIColor") {
            *slot = Some(rgba(color_of(m, c)));
        }
    }
    let underline = get_str(m, attrs, "NSUnderline");
    if underline != NIL {
        style.underline = msg(m, underline, "integerValue", &[]) as i32 as i64;
    }
    let link = get_str(m, attrs, "NSLink");
    if link != NIL {
        style.link = if objc::is_kind_of(m, link, "NSURL") {
            Some(crate::foundation::url::url_string(m, link))
        } else if objc::is_kind_of(m, link, "NSString") {
            Some(to_rust(m, link))
        } else {
            None
        };
    }
    let para = get_str(m, attrs, "NSParagraphStyle");
    if para != NIL {
        let a = msg(m, para, "alignment", &[]);
        style.alignment = (a != NATURAL_ALIGNMENT).then_some(a);
    }
    style
}

fn runs_in(m: &mut Machine, this: Id, loc: usize, len: usize) -> Vec<Run> {
    let (text, attrs) = crate::foundation::attributed::contents(m, this).unwrap_or_default();
    let mut runs = Vec::new();
    let mut i = loc;
    while i < loc + len {
        let a = attrs[i];
        let mut e = i + 1;
        while e < loc + len && attrs[e] == a {
            e += 1;
        }
        let style = style_of(m, a);
        push_text(&mut runs, &String::from_utf16_lossy(&text[i..e]), &style);
        i = e;
    }
    runs
}

fn default_font(kind: Kind) -> Font {
    let name = if kind == Kind::Html { "TimesNewRomanPSMT" } else { "Helvetica" };
    Font { name: name.to_string(), size: 12.0, bold: false, italic: false }
}

fn attributes_for(m: &mut Machine, style: &Style, kind: Kind) -> Id {
    let font = style.font.clone().unwrap_or_else(|| default_font(kind));
    let (face, bold) = resolve_face(m, &font);
    let cls = objc::class_named(m, "UIFont");
    let font_id = make_font(m, cls, font.size, bold, &face);
    let para = msg_class(m, "NSMutableParagraphStyle", "alloc", &[]);
    let para = msg(m, para, "init", &[]);
    msg(m, para, "setAlignment:", &[style.alignment.unwrap_or(NATURAL_ALIGNMENT)]);
    let mut owned = vec![para];
    let mut pairs = vec![(get_or_constant(m, "NSFont"), font_id), (get_or_constant(m, "NSParagraphStyle"), para)];
    for (key, value) in [("NSColor", style.color), ("NSBackgroundColor", style.background)] {
        if let Some([r, g, b, a]) = value {
            let c = new_color(m, ColorData { r, g, b, a });
            owned.push(c);
            pairs.push((get_or_constant(m, key), c));
        }
    }
    if style.underline != 0 {
        let n = new_number_autoreleased(m, NumberData::Int(style.underline));
        pairs.push((get_or_constant(m, "NSUnderline"), n));
    }
    if let Some(link) = &style.link {
        let s = new_autoreleased(m, link);
        let u = msg_class(m, "NSURL", "URLWithString:", &[s]);
        if u != NIL {
            pairs.push((get_or_constant(m, "NSLink"), u));
        }
    }
    let d = new_dict(m, &pairs);
    for o in owned {
        objc::release(m, o);
    }
    d
}

fn store_runs(m: &mut Machine, this: Id, runs: &[Run], kind: Kind) {
    let mut text = Vec::new();
    let mut attrs = Vec::new();
    let mut made: Vec<(Style, Id)> = Vec::new();
    for run in runs {
        let d = match made.iter().find(|(s, _)| *s == run.style) {
            Some((_, d)) => *d,
            None => {
                let d = attributes_for(m, &run.style, kind);
                made.push((run.style.clone(), d));
                d
            }
        };
        let units = utf16(&run.text);
        attrs.extend(vec![d; units.len()]);
        text.extend(units);
    }
    crate::foundation::attributed::set_contents(m, this, text, attrs);
    for (_, d) in made {
        objc::release(m, d);
    }
}

fn store_plain(m: &mut Machine, this: Id, text: &str, defaults: Id) {
    if defaults == NIL {
        let runs = vec![Run { text: text.to_string(), style: Style::default() }];
        store_runs(m, this, &runs, Kind::Plain);
        return;
    }
    let d = msg(m, defaults, "copy", &[]);
    let units = utf16(text);
    let attrs = vec![d; units.len()];
    crate::foundation::attributed::set_contents(m, this, units, attrs);
    objc::release(m, d);
}

fn number_option(m: &mut Machine, dict: Id, key: &str) -> Option<u32> {
    if dict == NIL {
        return None;
    }
    let v = get_str(m, dict, key);
    (v != NIL).then(|| msg(m, v, "unsignedIntegerValue", &[]))
}

fn string_option(m: &mut Machine, dict: Id, key: &str) -> Option<String> {
    if dict == NIL {
        return None;
    }
    let v = get_str(m, dict, key);
    (v != NIL).then(|| to_rust(m, v))
}

fn decode_plain(bytes: &[u8], encoding: Option<u32>) -> Option<(String, u32)> {
    if let Some(enc) = encoding {
        let body = if enc == UTF8 { bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes) } else { bytes };
        return textenc::decode_bytes(body, enc).map(|s| (s, enc));
    }
    if let Some(body) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8(body.to_vec()).ok().map(|s| (s, UTF8));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return textenc::decode_bytes(bytes, UTF16).map(|s| (s, UTF16));
    }
    match String::from_utf8(bytes.to_vec()) {
        Ok(s) => Some((s, UTF8)),
        Err(_) => textenc::decode_bytes(bytes, WINDOWS_LATIN1).map(|s| (s, WINDOWS_LATIN1)),
    }
}

fn fail(m: &mut Machine, err: GuestPtr, code: i32, desc: &str) {
    crate::foundation::util::set_error(m, err, code, desc);
}

fn generic_failure(code: i32) -> String {
    format!("The operation couldn\u{2019}t be completed. (Cocoa error {code}.)")
}

fn data_from_range(m: &mut Machine) {
    let (this, _sel, loc, len, attrs, err): (Id, Sel, u32, u32, Id, GuestPtr) = m.args();
    let total = crate::foundation::attributed::contents(m, this).map(|(t, _)| t.len()).unwrap_or(0);
    if loc as usize + len as usize > total {
        objc::raise_exception(m, "NSRangeException", &format!("dataFromRange:documentAttributes:error:: Range or index out of bounds ({{{loc}, {len}}} in length {total})"));
    }
    let kind = string_option(m, attrs, "DocumentType").and_then(|n| Kind::named(&n));
    let Some(kind) = kind else {
        fail(m, err, WRITE_INAPPLICABLE_TYPE, &generic_failure(WRITE_INAPPLICABLE_TYPE));
        m.ret_u32(NIL);
        return;
    };
    let runs = runs_in(m, this, loc as usize, len as usize);
    let bytes = match kind {
        Kind::Plain => {
            let enc = number_option(m, attrs, "CharacterEncoding").unwrap_or(UTF8);
            textenc::encode_bytes(&text_of(&runs), enc)
        }
        Kind::Rtf => Some(rtf::write(&runs)),
        Kind::Html => Some(html::write(&runs).into_bytes()),
    };
    let Some(bytes) = bytes else {
        fail(m, err, WRITE_INAPPLICABLE_ENCODING, "The file couldn\u{2019}t be saved using the specified text encoding.");
        m.ret_u32(NIL);
        return;
    };
    let r = crate::foundation::data::new_data_autoreleased(m, &bytes);
    m.ret_u32(r);
}

fn document_attributes(m: &mut Machine, kind: Kind, encoding: Option<u32>) -> Id {
    let ty = get_or_constant(m, kind.name());
    let mut pairs = vec![(get_or_constant(m, "DocumentType"), ty)];
    if let Some(enc) = encoding {
        let n = new_number_autoreleased(m, NumberData::UInt(enc as u64));
        pairs.push((get_or_constant(m, "CharacterEncoding"), n));
    }
    let d = new_dict(m, &pairs);
    objc::autorelease(m, d)
}

fn init_with_data(m: &mut Machine) {
    let (this, _sel, data, options, doc_attrs, err): (Id, Sel, Id, Id, GuestPtr, GuestPtr) = m.args();
    if data == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "initWithData:options:documentAttributes:error:: nil data");
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    let named = string_option(m, options, "DocumentType");
    let kind = match &named {
        Some(n) => Kind::named(n),
        None => Some(Kind::sniff(&bytes)),
    };
    let encoding = number_option(m, options, "CharacterEncoding");
    let outcome = match kind {
        None => Err((READ_INAPPLICABLE_TYPE, generic_failure(READ_INAPPLICABLE_TYPE))),
        Some(Kind::Plain) => match decode_plain(&bytes, encoding) {
            Some((text, enc)) => {
                let defaults = if options == NIL { NIL } else { get_str(m, options, "DefaultAttributes") };
                store_plain(m, this, &text, defaults);
                Ok((Kind::Plain, Some(enc)))
            }
            None => Err((READ_INAPPLICABLE_ENCODING, "The file couldn\u{2019}t be opened because the text encoding of its contents can\u{2019}t be determined.".to_string())),
        },
        Some(Kind::Rtf) => match rtf::read(&bytes) {
            Some(runs) => {
                store_runs(m, this, &runs, Kind::Rtf);
                Ok((Kind::Rtf, None))
            }
            None => Err((READ_CORRUPT_FILE, "The file couldn\u{2019}t be opened because it isn\u{2019}t in the correct format.".to_string())),
        },
        Some(Kind::Html) => match html::decode(&bytes, encoding) {
            Some((text, enc)) => {
                let catalog = crate::frameworks::coretext::catalog(m);
                let known = |name: &str| {
                    let lower = name.to_ascii_lowercase();
                    catalog.iter().any(|e| e.ps == name || e.family.to_ascii_lowercase() == lower)
                };
                let runs = html::read(&text, &known);
                store_runs(m, this, &runs, Kind::Html);
                Ok((Kind::Html, Some(enc)))
            }
            None => Err((READ_INAPPLICABLE_ENCODING, "The file couldn\u{2019}t be opened because the text encoding of its contents can\u{2019}t be determined.".to_string())),
        },
    };
    match outcome {
        Ok((kind, enc)) => {
            if doc_attrs != 0 {
                let d = document_attributes(m, kind, enc);
                m.mem_mut().write_u32(doc_attrs, d);
            }
            m.ret_u32(this);
        }
        Err((code, desc)) => {
            fail(m, err, code, &desc);
            objc::release(m, this);
            m.ret_u32(NIL);
        }
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "NSAttributedString",
    class_methods: &[],
    instance_methods: &[("dataFromRange:documentAttributes:error:", data_from_range), ("initWithData:options:documentAttributes:error:", init_with_data)],
}];

#[cfg(test)]
mod tests {
    use crate::objc::{Id, NIL};
    use crate::testbench::Bench;

    fn options(b: &mut Bench, pairs: &[(&str, Id)]) -> Id {
        let d = b.class_msg("NSMutableDictionary", "dictionary", &[]);
        for (k, v) in pairs {
            let k = b.string(k);
            b.msg(d, "setObject:forKey:", &[*v, k]);
        }
        d
    }

    fn sample(b: &mut Bench) -> Id {
        let text = b.string("Hello world");
        let s = b.class_msg("NSMutableAttributedString", "alloc", &[]);
        let s = b.msg(s, "initWithString:", &[text]);
        let font = b.class_msg("UIFont", "boldSystemFontOfSize:", &[18f32.to_bits()]);
        let red = b.class_msg("UIColor", "redColor", &[]);
        let one = b.class_msg("NSNumber", "numberWithInt:", &[1]);
        let target = b.string("https://example.com/x");
        let url = b.class_msg("NSURL", "URLWithString:", &[target]);
        for (key, value, loc, len) in [("NSFont", font, 0, 5), ("NSColor", red, 6, 5), ("NSUnderline", one, 6, 5), ("NSLink", url, 6, 5)] {
            let k = b.string(key);
            b.msg(s, "addAttribute:value:range:", &[k, value, loc, len]);
        }
        s
    }

    fn attribute(b: &mut Bench, s: Id, key: &str, at: u32) -> Id {
        let k = b.string(key);
        b.msg(s, "attribute:atIndex:effectiveRange:", &[k, at, 0])
    }

    fn export(b: &mut Bench, s: Id, kind: &str, extra: &[(&str, Id)]) -> (Id, Id) {
        let ty = b.string(kind);
        let mut pairs = vec![("DocumentType", ty)];
        pairs.extend_from_slice(extra);
        let attrs = options(b, &pairs);
        let err = b.alloc(4);
        b.write(err, &[0; 4]);
        let len = b.msg(s, "length", &[]);
        let data = b.msg(s, "dataFromRange:documentAttributes:error:", &[0, len, attrs, err]);
        (data, b.read_u32(err))
    }

    fn import(b: &mut Bench, data: Id, opts: Id) -> (Id, Id, Id) {
        let out = b.alloc(8);
        b.write(out, &[0; 8]);
        let s = b.class_msg("NSAttributedString", "alloc", &[]);
        let s = b.msg(s, "initWithData:options:documentAttributes:error:", &[data, opts, out, out + 4]);
        (s, b.read_u32(out), b.read_u32(out + 4))
    }

    fn check_styles(b: &mut Bench, s: Id) {
        let font = attribute(b, s, "NSFont", 0);
        let name = b.msg(font, "fontName", &[]);
        assert_eq!(b.string_of(name).as_deref(), Some("Helvetica-Bold"));
        assert_eq!(f32::from_bits(b.msg(font, "pointSize", &[])), 18.0);
        let color = attribute(b, s, "NSColor", 6);
        let out = b.alloc(16);
        b.msg(color, "getRed:green:blue:alpha:", &[out, out + 4, out + 8, out + 12]);
        let rgba: Vec<f32> = (0..4).map(|i| f32::from_bits(b.read_u32(out + 4 * i))).collect();
        assert_eq!(rgba, vec![1.0, 0.0, 0.0, 1.0]);
        let underline = attribute(b, s, "NSUnderline", 7);
        assert_eq!(b.msg(underline, "integerValue", &[]), 1);
        let link = attribute(b, s, "NSLink", 10);
        let abs = b.msg(link, "absoluteString", &[]);
        assert_eq!(b.string_of(abs).as_deref(), Some("https://example.com/x"));
        assert_eq!(attribute(b, s, "NSLink", 2), NIL);
    }

    #[test]
    fn rtf_documents_keep_fonts_colours_underlines_and_links() {
        let mut b = Bench::new();
        let s = sample(&mut b);
        let (data, err) = export(&mut b, s, "NSRTF", &[]);
        assert_eq!(err, NIL);
        let bytes = b.data_bytes(data).unwrap();
        assert!(bytes.starts_with(b"{\\rtf1"));
        let (back, attrs, err) = import(&mut b, data, NIL);
        assert_eq!(err, NIL);
        let text = b.msg(back, "string", &[]);
        assert_eq!(b.string_of(text).as_deref(), Some("Hello world"));
        assert_eq!(b.dict_strings(attrs).get("DocumentType").map(String::as_str), Some("NSRTF"));
        check_styles(&mut b, back);
    }

    #[test]
    fn html_documents_report_their_encoding() {
        let mut b = Bench::new();
        let s = sample(&mut b);
        let (data, _) = export(&mut b, s, "NSHTML", &[]);
        let html = String::from_utf8(b.data_bytes(data).unwrap()).unwrap();
        assert!(html.contains("<a href=\"https://example.com/x\">"));
        let ty = b.string("NSHTML");
        let opts = options(&mut b, &[("DocumentType", ty)]);
        let (back, attrs, err) = import(&mut b, data, opts);
        assert_eq!(err, NIL);
        let text = b.msg(back, "string", &[]);
        assert_eq!(b.string_of(text).as_deref(), Some("Hello world\n"));
        let info = b.dict_strings(attrs);
        assert_eq!(info.get("DocumentType").map(String::as_str), Some("NSHTML"));
        assert_eq!(info.get("CharacterEncoding").map(String::as_str), Some("4"));
        check_styles(&mut b, back);
    }

    #[test]
    fn plain_text_uses_the_requested_encoding() {
        let mut b = Bench::new();
        let text = b.string("h\u{e9}llo\nworld");
        let s = b.class_msg("NSAttributedString", "alloc", &[]);
        let s = b.msg(s, "initWithString:", &[text]);
        let latin = b.class_msg("NSNumber", "numberWithUnsignedInteger:", &[12]);
        let (data, _) = export(&mut b, s, "NSPlainText", &[("CharacterEncoding", latin)]);
        assert_eq!(b.data_bytes(data).unwrap(), b"h\xe9llo\nworld".to_vec());
        let ascii = b.class_msg("NSNumber", "numberWithUnsignedInteger:", &[1]);
        let (none, err) = export(&mut b, s, "NSPlainText", &[("CharacterEncoding", ascii)]);
        assert_eq!(none, NIL);
        assert_eq!(b.msg(err, "code", &[]), 517);
        let ty = b.string("NSPlainText");
        let opts = options(&mut b, &[("DocumentType", ty), ("CharacterEncoding", latin)]);
        let (back, attrs, _) = import(&mut b, data, opts);
        let got = b.msg(back, "string", &[]);
        assert_eq!(b.string_of(got).as_deref(), Some("h\u{e9}llo\nworld"));
        assert_eq!(b.dict_strings(attrs).get("CharacterEncoding").map(String::as_str), Some("12"));
        let font = attribute(&mut b, back, "NSFont", 0);
        assert_eq!(f32::from_bits(b.msg(font, "pointSize", &[])), 12.0);
    }

    #[test]
    fn unsupported_types_fail_with_cocoa_errors() {
        let mut b = Bench::new();
        let s = sample(&mut b);
        let (data, err) = export(&mut b, s, "NSRTFD", &[]);
        assert_eq!(data, NIL);
        assert_eq!(b.msg(err, "code", &[]), 66062);
        let bytes = b.data(b"{\\rtf1 x}");
        let ty = b.string("NSRTFD");
        let opts = options(&mut b, &[("DocumentType", ty)]);
        let (back, _, err) = import(&mut b, bytes, opts);
        assert_eq!(back, NIL);
        assert_eq!(b.msg(err, "code", &[]), 65806);
        let ty = b.string("NSRTF");
        let opts = options(&mut b, &[("DocumentType", ty)]);
        let junk = b.data(b"plain words");
        let (back, _, err) = import(&mut b, junk, opts);
        assert_eq!(back, NIL);
        assert_eq!(b.msg(err, "code", &[]), 259);
    }
}

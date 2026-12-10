use crate::foundation::string::{from_utf16, get_or_constant, new_string, to_rust, utf16};
use crate::frameworks::DataFn;
use crate::objc::{self, msg, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hex {
    Java,
    C,
    Xml,
    Xml10,
    Perl,
    Unicode,
    Any,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Nfd,
    Nfc,
    Nfkd,
    Nfkc,
    RemoveMarks,
    Null,
    ToLatin,
    LatinAscii,
    Lower,
    Upper,
    Title,
    ToHex(Hex),
    FromHex(Hex),
    Halfwidth,
    Fullwidth,
}

const UNIMPLEMENTED: &[&str] = &[
    "any-name",
    "name-any",
    "latin-any",
    "ascii-latin",
    "latin-katakana",
    "katakana-latin",
    "latin-hiragana",
    "hiragana-latin",
    "hiragana-katakana",
    "katakana-hiragana",
    "mandarin-latin",
    "han-latin",
    "latin-hangul",
    "hangul-latin",
    "latin-arabic",
    "arabic-latin",
    "latin-hebrew",
    "hebrew-latin",
    "latin-thai",
    "thai-latin",
    "latin-cyrillic",
    "cyrillic-latin",
    "latin-greek",
    "greek-latin",
];

enum Parsed {
    Steps(Vec<Step>),
    Invalid,
    Unimplemented(String),
}

fn hex_style(s: &str) -> Option<Hex> {
    Some(match s {
        "" => Hex::Any,
        "/java" => Hex::Java,
        "/c" => Hex::C,
        "/xml" => Hex::Xml,
        "/xml10" => Hex::Xml10,
        "/perl" => Hex::Perl,
        "/unicode" => Hex::Unicode,
        _ => return None,
    })
}

fn parse_step(raw: &str) -> Result<Step, Option<String>> {
    let id: String = raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if let Some(filter) = id.strip_suffix(" remove").or_else(|| id.strip_suffix(" any-remove")) {
        let f = filter.trim_start_matches('[').trim_end_matches(']').trim_matches(':').replace(' ', "");
        return match f.as_str() {
            "mn" | "nonspacingmark" | "nonspacingmarks" | "m" | "mark" | "combiningmark" => Ok(Step::RemoveMarks),
            _ => Err(Some(raw.to_string())),
        };
    }
    let bare = id.strip_prefix("any-").unwrap_or(&id);
    Ok(match bare {
        "nfd" => Step::Nfd,
        "nfc" => Step::Nfc,
        "nfkd" => Step::Nfkd,
        "nfkc" => Step::Nfkc,
        "null" => Step::Null,
        "latin" => Step::ToLatin,
        "lower" => Step::Lower,
        "upper" => Step::Upper,
        "title" => Step::Title,
        "latin-ascii" => Step::LatinAscii,
        "fullwidth-halfwidth" => Step::Halfwidth,
        "halfwidth-fullwidth" => Step::Fullwidth,
        _ => {
            if let Some(style) = id.strip_prefix("hex-any") {
                return hex_style(style).map(Step::FromHex).ok_or(None);
            }
            if let Some(style) = bare.strip_prefix("hex") {
                return hex_style(style).map(|h| Step::ToHex(if h == Hex::Any { Hex::Java } else { h })).ok_or(None);
            }
            if UNIMPLEMENTED.contains(&id.as_str()) || UNIMPLEMENTED.contains(&bare) {
                return Err(Some(raw.to_string()));
            }
            return Err(None);
        }
    })
}

fn inverse(step: Step) -> Result<Step, String> {
    Ok(match step {
        Step::Nfd => Step::Nfc,
        Step::Nfc => Step::Nfd,
        Step::Nfkd => Step::Nfkc,
        Step::Nfkc => Step::Nfkd,
        Step::RemoveMarks | Step::Null => Step::Null,
        Step::Lower => Step::Upper,
        Step::Upper | Step::Title => Step::Lower,
        Step::ToHex(h) => Step::FromHex(h),
        Step::FromHex(Hex::Any) => Step::ToHex(Hex::Java),
        Step::FromHex(h) => Step::ToHex(h),
        Step::Halfwidth => Step::Fullwidth,
        Step::Fullwidth => Step::Halfwidth,
        Step::ToLatin => return Err("Latin-Any".into()),
        Step::LatinAscii => return Err("ASCII-Latin".into()),
    })
}

fn parse(id: &str, reverse: bool) -> Parsed {
    let mut steps = Vec::new();
    for part in id.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        match parse_step(part) {
            Ok(s) => steps.push(s),
            Err(Some(name)) => return Parsed::Unimplemented(name),
            Err(None) => return Parsed::Invalid,
        }
    }
    if steps.is_empty() {
        return Parsed::Invalid;
    }
    if reverse {
        let mut inv = Vec::new();
        for s in steps.into_iter().rev() {
            match inverse(s) {
                Ok(x) => inv.push(x),
                Err(name) => return Parsed::Unimplemented(name),
            }
        }
        steps = inv;
    }
    Parsed::Steps(steps)
}

fn is_mark(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}

fn latin_or_common(c: char) -> bool {
    let u = c as u32;
    u < 0x0370
        || (0x1D00..0x1DC0).contains(&u)
        || (0x1DC0..0x1E00).contains(&u)
        || (0x1E00..0x1F00).contains(&u)
        || (0x2000..0x2C00).contains(&u)
        || (0x2C60..0x2C80).contains(&u)
        || (0xA720..0xA800).contains(&u)
        || (0xAB30..0xAB70).contains(&u)
        || (0xFB00..0xFB07).contains(&u)
        || (0xFE00..0xFE10).contains(&u)
        || (0xFE20..0xFE30).contains(&u)
        || u == 0xFEFF
        || u >= 0x1F000
}

fn ascii_of(c: char) -> Option<&'static str> {
    Some(match c {
        'Æ' => "AE",
        'æ' => "ae",
        'Ð' => "D",
        'ð' => "d",
        'Ø' => "O",
        'ø' => "o",
        'Þ' => "TH",
        'þ' => "th",
        'ß' => "ss",
        'Đ' => "D",
        'đ' => "d",
        'Ħ' => "H",
        'ħ' => "h",
        'ı' => "i",
        'Ĳ' => "IJ",
        'ĳ' => "ij",
        'ĸ' => "q",
        'Ŀ' => "L",
        'ŀ' => "l",
        'Ł' => "L",
        'ł' => "l",
        'ŉ' => "'n",
        'Ŋ' => "N",
        'ŋ' => "n",
        'Œ' => "OE",
        'œ' => "oe",
        'Ŧ' => "T",
        'ŧ' => "t",
        'ſ' => "s",
        'ƒ' => "f",
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => "\"",
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}' | '\u{2212}' => "-",
        '\u{2026}' => "...",
        '\u{00AB}' => "<<",
        '\u{00BB}' => ">>",
        '\u{2039}' => "<",
        '\u{203A}' => ">",
        '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2009}' | '\u{202F}' => " ",
        '\u{00D7}' => "x",
        '\u{00F7}' => "/",
        '\u{00A9}' => "(C)",
        '\u{00AE}' => "(R)",
        '\u{2122}' => "TM",
        '\u{00BC}' => " 1/4",
        '\u{00BD}' => " 1/2",
        '\u{00BE}' => " 3/4",
        _ => return None,
    })
}

fn latin_ascii(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
        } else if let Some(a) = ascii_of(c) {
            out.push_str(a);
        } else {
            let base: String = c.to_string().nfd().filter(|d| !is_mark(*d)).collect();
            if !base.is_empty() && base.is_ascii() {
                out.push_str(&base);
            } else {
                out.push(c);
            }
        }
    }
    out
}

fn title(s: &str) -> String {
    let mut out = String::new();
    let mut in_word = false;
    for c in s.chars() {
        if c.is_alphanumeric() || (in_word && (is_mark(c) || c == '\'')) {
            if in_word {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            in_word = true;
        } else {
            out.push(c);
            in_word = false;
        }
    }
    out
}

fn width(s: &str, to_half: bool) -> Result<String, char> {
    let mut out = String::new();
    for c in s.chars() {
        let u = c as u32;
        let mapped = if to_half {
            match u {
                0xFF01..=0xFF5E => char::from_u32(u - 0xFEE0),
                0x3000 => Some(' '),
                0xFFE0 => Some('\u{A2}'),
                0xFFE1 => Some('\u{A3}'),
                0xFFE2 => Some('\u{AC}'),
                0xFFE3 => Some('\u{AF}'),
                0xFFE4 => Some('\u{A6}'),
                0xFFE5 => Some('\u{A5}'),
                0xFFE6 => Some('\u{20A9}'),
                0x3001..=0x30FF | 0x3131..=0x318E => return Err(c),
                _ => Some(c),
            }
        } else {
            match u {
                0x21..=0x7E => char::from_u32(u + 0xFEE0),
                0x20 => Some('\u{3000}'),
                0xA2 => Some('\u{FFE0}'),
                0xA3 => Some('\u{FFE1}'),
                0xAC => Some('\u{FFE2}'),
                0xAF => Some('\u{FFE3}'),
                0xA6 => Some('\u{FFE4}'),
                0xA5 => Some('\u{FFE5}'),
                0x20A9 => Some('\u{FFE6}'),
                0xFF61..=0xFFDC => return Err(c),
                _ => Some(c),
            }
        };
        out.push(mapped.unwrap_or(c));
    }
    Ok(out)
}

fn to_hex(s: &str, style: Hex) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let u = c as u32;
        match style {
            Hex::Java | Hex::Any => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04X}", unit));
                }
            }
            Hex::C if u > 0xFFFF => out.push_str(&format!("\\U{u:08X}")),
            Hex::C => out.push_str(&format!("\\u{u:04X}")),
            Hex::Xml => out.push_str(&format!("&#x{u:X};")),
            Hex::Xml10 => out.push_str(&format!("&#{u};")),
            Hex::Perl => out.push_str(&format!("\\x{{{u:X}}}")),
            Hex::Unicode => out.push_str(&format!("U+{u:04X}")),
        }
    }
    out
}

fn hex_digits(s: &[char], radix: u32, min: usize, max: usize) -> Option<(u32, usize)> {
    let mut v: u32 = 0;
    let mut n = 0;
    while n < max && n < s.len() {
        let Some(d) = s[n].to_digit(radix) else { break };
        v = v.checked_mul(radix)?.checked_add(d)?;
        n += 1;
    }
    (n >= min).then_some((v, n))
}

fn match_escape(s: &[char], style: Hex) -> Option<(u32, usize)> {
    let starts = |p: &str| s.len() >= p.len() && s.iter().zip(p.chars()).all(|(a, b)| *a == b);
    match style {
        Hex::Java => {
            if !starts("\\u") {
                return None;
            }
            hex_digits(&s[2..], 16, 4, 4).map(|(v, n)| (v, n + 2))
        }
        Hex::C => {
            if starts("\\U") {
                return hex_digits(&s[2..], 16, 8, 8).map(|(v, n)| (v, n + 2));
            }
            match_escape(s, Hex::Java)
        }
        Hex::Xml => {
            if !starts("&#x") && !starts("&#X") {
                return None;
            }
            let (v, n) = hex_digits(&s[3..], 16, 1, 6)?;
            (s.get(3 + n) == Some(&';')).then_some((v, n + 4))
        }
        Hex::Xml10 => {
            if !starts("&#") {
                return None;
            }
            let (v, n) = hex_digits(&s[2..], 10, 1, 7)?;
            (s.get(2 + n) == Some(&';')).then_some((v, n + 3))
        }
        Hex::Perl => {
            if !starts("\\x{") {
                return None;
            }
            let (v, n) = hex_digits(&s[3..], 16, 1, 6)?;
            (s.get(3 + n) == Some(&'}')).then_some((v, n + 4))
        }
        Hex::Unicode => {
            if !starts("U+") && !starts("u+") {
                return None;
            }
            hex_digits(&s[2..], 16, 4, 6).map(|(v, n)| (v, n + 2))
        }
        Hex::Any => [Hex::C, Hex::Xml, Hex::Xml10, Hex::Perl, Hex::Unicode].iter().find_map(|h| match_escape(s, *h)),
    }
}

fn from_hex(s: &str, style: Hex) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some((v, n)) = match_escape(&chars[i..], style) {
            if v <= 0xFFFF {
                units.push(v as u16);
                i += n;
                continue;
            }
            if let Some(c) = char::from_u32(v) {
                let mut buf = [0u16; 2];
                units.extend_from_slice(c.encode_utf16(&mut buf));
                i += n;
                continue;
            }
        }
        let mut buf = [0u16; 2];
        units.extend_from_slice(chars[i].encode_utf16(&mut buf));
        i += 1;
    }
    String::from_utf16_lossy(&units)
}

fn apply(m: &Machine, steps: &[Step], text: String) -> String {
    let mut s = text;
    for step in steps {
        s = match step {
            Step::Nfd => s.nfd().collect(),
            Step::Nfc => s.nfc().collect(),
            Step::Nfkd => s.nfkd().collect(),
            Step::Nfkc => s.nfkc().collect(),
            Step::RemoveMarks => s.chars().filter(|c| !is_mark(*c)).collect(),
            Step::Null => s,
            Step::ToLatin => {
                if let Some(c) = s.chars().find(|c| !latin_or_common(*c)) {
                    m.crash(&format!("CFStringTransform Any-Latin of U+{:04X} (a non-Latin script) is not implemented", c as u32));
                }
                s
            }
            Step::LatinAscii => latin_ascii(&s),
            Step::Lower => s.to_lowercase(),
            Step::Upper => s.to_uppercase(),
            Step::Title => title(&s),
            Step::ToHex(h) => to_hex(&s, *h),
            Step::FromHex(h) => from_hex(&s, *h),
            Step::Halfwidth | Step::Fullwidth => match width(&s, *step == Step::Halfwidth) {
                Ok(x) => x,
                Err(c) => m.crash(&format!("CFStringTransform {:?} of kana or jamo U+{:04X} is not implemented", step, c as u32)),
            },
        };
    }
    s
}

fn parsed_steps(m: &mut Machine, id: &str, reverse: bool) -> Option<Vec<Step>> {
    match parse(id, reverse) {
        Parsed::Steps(s) => Some(s),
        Parsed::Invalid => None,
        Parsed::Unimplemented(name) => m.crash(&format!("CFStringTransform with the transform \"{name}\" is not implemented")),
    }
}

pub fn transform_text(m: &mut Machine, text: &str, id: &str, reverse: bool) -> Option<String> {
    let steps = parsed_steps(m, id, reverse)?;
    Some(apply(m, &steps, text.to_string()))
}

fn string_transform(m: &mut Machine) {
    let (string, range, transform, reverse): (Id, GuestPtr, Id, u32) = m.args();
    if string == NIL || transform == NIL {
        m.ret_bool(false);
        return;
    }
    let id = to_rust(m, transform);
    let Some(steps) = parsed_steps(m, &id, reverse & 0xff != 0) else {
        m.ret_bool(false);
        return;
    };
    let text = to_rust(m, string);
    let units = utf16(&text);
    let (loc, len) = if range == 0 { (0, units.len()) } else { (m.mem().read_u32(range) as usize, m.mem().read_u32(range + 4) as usize) };
    if loc > units.len() || len > units.len() - loc {
        m.crash(&format!("CFStringTransform range {loc}+{len} is outside a string of length {}", units.len()));
    }
    let piece = from_utf16(&units[loc..loc + len]);
    let done = utf16(&apply(m, &steps, piece));
    if range != 0 {
        m.mem_mut().write_u32(range + 4, done.len() as u32);
    }
    let mut all = units[..loc].to_vec();
    all.extend_from_slice(&done);
    all.extend_from_slice(&units[loc + len..]);
    let n = new_string(m, &from_utf16(&all));
    msg(m, string, "setString:", &[n]);
    objc::release(m, n);
    m.ret_bool(true);
}

fn cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! transforms {
    ($($f:ident => $sym:expr, $v:expr);* $(;)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { cell(m, $v) })*
        pub const DATA: &[(&str, DataFn)] = &[$(($sym, $f)),*];
    };
}

transforms! {
    t_strip_combining => "_kCFStringTransformStripCombiningMarks", "NFD; [:nonspacing mark:] Remove; NFC";
    t_strip_diacritics => "_kCFStringTransformStripDiacritics", "NFD; [:Nonspacing Mark:] Remove; NFC";
    t_to_latin => "_kCFStringTransformToLatin", "Any-Latin";
    t_full_half => "_kCFStringTransformFullwidthHalfwidth", "Fullwidth-Halfwidth";
    t_latin_katakana => "_kCFStringTransformLatinKatakana", "Latin-Katakana";
    t_latin_hiragana => "_kCFStringTransformLatinHiragana", "Latin-Hiragana";
    t_hiragana_katakana => "_kCFStringTransformHiraganaKatakana", "Hiragana-Katakana";
    t_mandarin_latin => "_kCFStringTransformMandarinLatin", "Mandarin-Latin";
    t_latin_hangul => "_kCFStringTransformLatinHangul", "Latin-Hangul";
    t_latin_arabic => "_kCFStringTransformLatinArabic", "Latin-Arabic";
    t_latin_hebrew => "_kCFStringTransformLatinHebrew", "Latin-Hebrew";
    t_latin_thai => "_kCFStringTransformLatinThai", "Latin-Thai";
    t_latin_cyrillic => "_kCFStringTransformLatinCyrillic", "Latin-Cyrillic";
    t_latin_greek => "_kCFStringTransformLatinGreek", "Latin-Greek";
    t_to_xml_hex => "_kCFStringTransformToXMLHex", "Any-Hex/XML";
    t_to_unicode_name => "_kCFStringTransformToUnicodeName", "Any-Name";
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_CFStringTransform", string_transform)];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn run(b: &mut Bench, text: &str, id: &str, reverse: bool, range: Option<(u32, u32)>) -> (u32, String, Option<u32>) {
        let s = b.class_msg("NSMutableString", "string", &[]);
        let t = b.string(text);
        b.msg(s, "setString:", &[t]);
        let tid = b.string(id);
        let r = match range {
            Some((l, n)) => {
                let p = b.alloc(8);
                b.write(p, &[l.to_le_bytes(), n.to_le_bytes()].concat());
                p
            }
            None => 0,
        };
        let ok = b.call_u32("_CFStringTransform", &[s, r, tid, reverse as u32]) & 0xff;
        let out = b.to_string(s).unwrap_or_default();
        (ok, out, (r != 0).then(|| b.read_u32(r + 4)))
    }

    #[test]
    fn string_transform_common_identifiers() {
        let mut b = Bench::new();
        let strip = crate::dyld::resolve_symbol(&mut b.m, "_kCFStringTransformStripCombiningMarks").expect("constant");
        let strip = b.read_u32(strip);
        let strip = b.to_string(strip).expect("id");
        assert_eq!(run(&mut b, "Crème Brûlée Ångström", &strip, false, None), (1, "Creme Brulee Angstrom".into(), None));
        assert_eq!(run(&mut b, "café", "Any-Latin; Latin-ASCII; Any-Lower", false, None).1, "cafe");
        assert_eq!(run(&mut b, "Straße Œuvre ﬁn “q”", "Latin-ASCII", false, None).1, "Strasse OEuvre fin \"q\"");
        assert_eq!(run(&mut b, "éé", "NFD", false, Some((1, 1))), (1, "ée\u{301}".into(), Some(2)));
        assert_eq!(run(&mut b, "e\u{301}", "NFD", true, None).1, "é");
        assert_eq!(run(&mut b, "aé", "Any-Hex/XML", false, None).1, "&#x61;&#xE9;");
        assert_eq!(run(&mut b, "&#x61;&#xE9;x", "Any-Hex/XML", true, None).1, "aéx");
        assert_eq!(run(&mut b, "a\u{1F600}", "Any-Hex/Java", false, None).1, "\\u0061\\uD83D\\uDE00");
        assert_eq!(run(&mut b, "\\u0061\\uD83D\\uDE00 U+00E9", "Hex-Any", false, None).1, "a\u{1F600} é");
        assert_eq!(run(&mut b, "ＡＢｃ１　!", "Fullwidth-Halfwidth", false, None).1, "ABc1 !");
        assert_eq!(run(&mut b, "Ab", "Fullwidth-Halfwidth", true, None).1, "Ａｂ");
        assert_eq!(run(&mut b, "hello wORLD", "Any-Title", false, None).1, "Hello World");
        assert_eq!(run(&mut b, "Plain", "Not-A-Transform", false, None), (0, "Plain".into(), None));
        assert_eq!(run(&mut b, "Plain", "Any-Latin", false, None), (1, "Plain".into(), None));
    }
}

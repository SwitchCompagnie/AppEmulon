use super::{paragraphs, push_text, Font, Run, Style};
use crate::foundation::textenc;

const UTF8: u32 = 4;
const LATIN1: u32 = 5;
const WINDOWS_LATIN1: u32 = 12;
const UTF16: u32 = 10;
const MAC_ROMAN: u32 = 30;
const DEFAULT_SIZE: f32 = 12.0;
const DEFAULT_FAMILY: &str = "Times New Roman";
const LINK_COLOR: [f32; 4] = [0.0, 0.0, 238.0 / 255.0, 1.0];

const MARKUP_HINTS: &[&str] = &["<p", "<div", "<span", "<b>", "<br", "<body", "<head", "<a ", "<font", "<h1", "<h2", "<h3", "<i>", "<u>", "<table", "<ul", "<ol", "<meta", "<style", "<!--", "<strong", "<em>"];

pub fn looks_like_markup(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    MARKUP_HINTS.iter().any(|h| text.contains(h))
}

fn charset_encoding(name: &str) -> Option<u32> {
    match name {
        "utf-8" | "utf8" => Some(UTF8),
        "iso-8859-1" | "latin1" | "iso_8859-1" | "l1" => Some(LATIN1),
        "windows-1252" | "cp1252" | "us-ascii" | "ascii" => Some(WINDOWS_LATIN1),
        "utf-16" | "utf16" => Some(UTF16),
        "macintosh" | "x-mac-roman" | "mac" => Some(MAC_ROMAN),
        _ => None,
    }
}

fn declared_charset(bytes: &[u8]) -> Option<u32> {
    let head: Vec<u8> = bytes.iter().take(1024).map(u8::to_ascii_lowercase).collect();
    let text = String::from_utf8_lossy(&head);
    let at = text.find("charset=")? + "charset=".len();
    let rest = text[at..].trim_start_matches(['"', '\'']);
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(rest.len());
    charset_encoding(&rest[..end])
}

pub fn decode(bytes: &[u8], encoding: Option<u32>) -> Option<(String, u32)> {
    if let Some(enc) = encoding {
        let body = if enc == UTF8 { bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes) } else { bytes };
        return textenc::decode_bytes(body, enc).map(|s| (s, enc));
    }
    if let Some(body) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return Some((String::from_utf8_lossy(body).into_owned(), UTF8));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return textenc::decode_bytes(bytes, UTF16).map(|s| (s, UTF16));
    }
    match declared_charset(bytes) {
        Some(UTF8) => Some((String::from_utf8_lossy(bytes).into_owned(), UTF8)),
        Some(enc) => textenc::decode_bytes(bytes, enc).map(|s| (s, enc)),
        None => textenc::decode_bytes(bytes, WINDOWS_LATIN1).map(|s| (s, WINDOWS_LATIN1)),
    }
}

fn hex2(v: f32) -> String {
    format!("{:02x}", (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn css_color(c: [f32; 4]) -> String {
    if c[3] < 1.0 {
        let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("rgba({}, {}, {}, {:.2})", ch(c[0]), ch(c[1]), ch(c[2]), c[3].clamp(0.0, 1.0))
    } else {
        format!("#{}{}{}", hex2(c[0]), hex2(c[1]), hex2(c[2]))
    }
}

fn escape(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\u{2028}' if !attribute => out.push_str("<br>"),
            _ => out.push(c),
        }
    }
    out
}

fn alignment_css(a: Option<u32>) -> &'static str {
    match a {
        Some(0) => "; text-align: left",
        Some(1) => "; text-align: center",
        Some(2) => "; text-align: right",
        Some(3) => "; text-align: justify",
        _ => "",
    }
}

fn span_css(style: &Style) -> String {
    let font = style.font.clone().unwrap_or(Font { name: "Helvetica".to_string(), size: 12.0, bold: false, italic: false });
    let mut css = format!(
        "font-family: '{}'; font-weight: {}; font-style: {}; font-size: {:.2}px",
        font.name.replace('\'', ""),
        if font.bold { "bold" } else { "normal" },
        if font.italic { "italic" } else { "normal" },
        font.size
    );
    if let Some(c) = style.color {
        css.push_str(&format!("; color: {}", css_color(c)));
    }
    if let Some(c) = style.background {
        css.push_str(&format!("; background-color: {}", css_color(c)));
    }
    if style.underline != 0 {
        css.push_str("; text-decoration: underline");
    }
    css
}

pub fn write(runs: &[Run]) -> String {
    let paras = paragraphs(runs);
    let mut para_classes: Vec<Option<u32>> = Vec::new();
    let mut span_classes: Vec<String> = Vec::new();
    let mut body = String::new();
    for p in &paras {
        let pi = match para_classes.iter().position(|a| *a == p.alignment) {
            Some(i) => i,
            None => {
                para_classes.push(p.alignment);
                para_classes.len() - 1
            }
        };
        body.push_str(&format!("<p class=\"p{}\">", pi + 1));
        if p.runs.is_empty() {
            body.push_str("<br>");
        }
        for r in &p.runs {
            let css = span_css(&r.style);
            let si = match span_classes.iter().position(|c| *c == css) {
                Some(i) => i,
                None => {
                    span_classes.push(css);
                    span_classes.len() - 1
                }
            };
            let span = format!("<span class=\"s{}\">{}</span>", si + 1, escape(&r.text, false));
            match &r.style.link {
                Some(url) => body.push_str(&format!("<a href=\"{}\">{}</a>", escape(url, true), span)),
                None => body.push_str(&span),
            }
        }
        body.push_str("</p>\n");
    }
    let mut out = String::from(
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01//EN\" \"http://www.w3.org/TR/html4/strict.dtd\">\n<html>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\">\n<meta http-equiv=\"Content-Style-Type\" content=\"text/css\">\n<title></title>\n<meta name=\"Generator\" content=\"Cocoa HTML Writer\">\n<style type=\"text/css\">\n",
    );
    for (i, a) in para_classes.iter().enumerate() {
        out.push_str(&format!("p.p{} {{margin: 0.0px 0.0px 0.0px 0.0px; white-space: pre-wrap{}}}\n", i + 1, alignment_css(*a)));
    }
    for (i, css) in span_classes.iter().enumerate() {
        out.push_str(&format!("span.s{} {{{}}}\n", i + 1, css));
    }
    out.push_str("</style>\n</head>\n<body>\n");
    out.push_str(&body);
    out.push_str("</body>\n</html>\n");
    out
}

const ENTITIES: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", '\u{A0}'), ("copy", '\u{A9}'), ("reg", '\u{AE}'), ("trade", '\u{2122}'), ("hellip", '\u{2026}'),
    ("mdash", '\u{2014}'), ("ndash", '\u{2013}'), ("lsquo", '\u{2018}'), ("rsquo", '\u{2019}'), ("ldquo", '\u{201C}'), ("rdquo", '\u{201D}'), ("bull", '\u{2022}'), ("middot", '\u{B7}'),
    ("euro", '\u{20AC}'), ("pound", '\u{A3}'), ("yen", '\u{A5}'), ("cent", '\u{A2}'), ("sect", '\u{A7}'), ("deg", '\u{B0}'), ("plusmn", '\u{B1}'), ("times", '\u{D7}'), ("divide", '\u{F7}'),
    ("laquo", '\u{AB}'), ("raquo", '\u{BB}'), ("iexcl", '\u{A1}'), ("iquest", '\u{BF}'), ("eacute", '\u{E9}'), ("egrave", '\u{E8}'), ("agrave", '\u{E0}'), ("ccedil", '\u{E7}'),
    ("uuml", '\u{FC}'), ("ouml", '\u{F6}'), ("auml", '\u{E4}'), ("szlig", '\u{DF}'),
];

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').filter(|e| *e <= 12);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = if let Some(num) = name.strip_prefix('#') {
                let v = match num.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => num.parse::<u32>().ok(),
                };
                v.and_then(char::from_u32)
            } else {
                ENTITIES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
            };
            c.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

enum Token {
    Text(String),
    Open(String, Vec<(String, String)>),
    Close(String),
    Raw(String, String),
}

const RAW_ELEMENTS: &[&str] = &["script", "style", "title", "textarea", "xmp"];

fn tokenize(src: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let b = src.as_bytes();
    let mut pos = 0;
    let mut text_start = 0;
    while pos < b.len() {
        if b[pos] != b'<' {
            pos += 1;
            continue;
        }
        let next = b.get(pos + 1).copied().unwrap_or(0);
        let markup = next.is_ascii_alphabetic() || next == b'/' || next == b'!' || next == b'?';
        if !markup {
            pos += 1;
            continue;
        }
        if text_start < pos {
            out.push(Token::Text(decode_entities(&src[text_start..pos])));
        }
        if src[pos..].starts_with("<!--") {
            pos = src[pos + 4..].find("-->").map(|e| pos + 4 + e + 3).unwrap_or(b.len());
        } else if next == b'!' || next == b'?' {
            pos = src[pos..].find('>').map(|e| pos + e + 1).unwrap_or(b.len());
        } else if next == b'/' {
            let end = src[pos..].find('>').map(|e| pos + e).unwrap_or(b.len());
            let name = src[pos + 2..end].trim().to_ascii_lowercase();
            out.push(Token::Close(name));
            pos = (end + 1).min(b.len());
        } else {
            let (name, attrs, end) = parse_tag(src, pos + 1);
            pos = end;
            if RAW_ELEMENTS.contains(&name.as_str()) {
                let lower = src[pos..].to_ascii_lowercase();
                let close = lower.find(&format!("</{name}")).map(|e| pos + e).unwrap_or(b.len());
                out.push(Token::Open(name.clone(), attrs));
                out.push(Token::Raw(name.clone(), src[pos..close].to_string()));
                out.push(Token::Close(name));
                pos = src[close..].find('>').map(|e| close + e + 1).unwrap_or(b.len());
            } else {
                out.push(Token::Open(name, attrs));
            }
        }
        text_start = pos;
    }
    if text_start < b.len() {
        out.push(Token::Text(decode_entities(&src[text_start..])));
    }
    out
}

fn parse_tag(src: &str, start: usize) -> (String, Vec<(String, String)>, usize) {
    let b = src.as_bytes();
    let mut pos = start;
    while pos < b.len() && !(b[pos].is_ascii_whitespace() || b[pos] == b'>' || b[pos] == b'/') {
        pos += 1;
    }
    let name = src[start..pos].to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        while pos < b.len() && (b[pos].is_ascii_whitespace() || b[pos] == b'/') {
            pos += 1;
        }
        if pos >= b.len() {
            return (name, attrs, pos);
        }
        if b[pos] == b'>' {
            return (name, attrs, pos + 1);
        }
        let s = pos;
        while pos < b.len() && !(b[pos].is_ascii_whitespace() || b[pos] == b'=' || b[pos] == b'>' || b[pos] == b'/') {
            pos += 1;
        }
        let key = src[s..pos].to_ascii_lowercase();
        while pos < b.len() && b[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let mut value = String::new();
        if pos < b.len() && b[pos] == b'=' {
            pos += 1;
            while pos < b.len() && b[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < b.len() && (b[pos] == b'"' || b[pos] == b'\'') {
                let q = b[pos];
                let e = b[pos + 1..].iter().position(|c| *c == q).map(|e| pos + 1 + e).unwrap_or(b.len());
                value = decode_entities(&src[pos + 1..e]);
                pos = (e + 1).min(b.len());
            } else {
                let s = pos;
                while pos < b.len() && !(b[pos].is_ascii_whitespace() || b[pos] == b'>') {
                    pos += 1;
                }
                value = decode_entities(&src[s..pos]);
            }
        }
        if !key.is_empty() {
            attrs.push((key, value));
        }
    }
}

const NAMED_COLORS: &[(&str, [u8; 3])] = &[
    ("black", [0, 0, 0]), ("white", [255, 255, 255]), ("red", [255, 0, 0]), ("green", [0, 128, 0]), ("blue", [0, 0, 255]), ("yellow", [255, 255, 0]), ("cyan", [0, 255, 255]),
    ("aqua", [0, 255, 255]), ("magenta", [255, 0, 255]), ("fuchsia", [255, 0, 255]), ("gray", [128, 128, 128]), ("grey", [128, 128, 128]), ("silver", [192, 192, 192]),
    ("maroon", [128, 0, 0]), ("olive", [128, 128, 0]), ("lime", [0, 255, 0]), ("navy", [0, 0, 128]), ("purple", [128, 0, 128]), ("teal", [0, 128, 128]), ("orange", [255, 165, 0]),
    ("brown", [165, 42, 42]), ("pink", [255, 192, 203]),
];

fn parse_color(v: &str) -> Option<Option<[f32; 4]>> {
    let v = v.trim().to_ascii_lowercase();
    if v == "transparent" {
        return Some(None);
    }
    let byte = |x: u8| x as f32 / 255.0;
    if let Some(h) = v.strip_prefix('#') {
        let digits: Vec<u8> = h.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<Vec<u8>>>()?;
        let c = match digits.len() {
            3 => [digits[0] * 17, digits[1] * 17, digits[2] * 17, 255],
            6 => [digits[0] * 16 + digits[1], digits[2] * 16 + digits[3], digits[4] * 16 + digits[5], 255],
            8 => [digits[0] * 16 + digits[1], digits[2] * 16 + digits[3], digits[4] * 16 + digits[5], digits[6] * 16 + digits[7]],
            _ => return None,
        };
        return Some(Some(c.map(byte)));
    }
    if let Some(args) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")) {
        let parts: Vec<&str> = args.trim_end_matches(')').split(',').map(str::trim).collect();
        if parts.len() < 3 {
            return None;
        }
        let ch = |p: &str| -> Option<f32> {
            match p.strip_suffix('%') {
                Some(pc) => pc.parse::<f32>().ok().map(|x| x / 100.0),
                None => p.parse::<f32>().ok().map(|x| x / 255.0),
            }
        };
        let a = parts.get(3).and_then(|p| p.parse::<f32>().ok()).unwrap_or(1.0);
        return Some(Some([ch(parts[0])?, ch(parts[1])?, ch(parts[2])?, a].map(|x| x.clamp(0.0, 1.0))));
    }
    NAMED_COLORS.iter().find(|(n, _)| *n == v).map(|(_, c)| Some([byte(c[0]), byte(c[1]), byte(c[2]), 1.0]))
}

const KEYWORD_SIZES: &[(&str, f32)] = &[("xx-small", 0.5625), ("x-small", 0.625), ("small", 0.8125), ("medium", 1.0), ("large", 1.125), ("x-large", 1.5), ("xx-large", 2.0), ("xxx-large", 3.0)];

fn parse_size(v: &str, parent: f32) -> Option<f32> {
    let v = v.trim().to_ascii_lowercase();
    if let Some((_, f)) = KEYWORD_SIZES.iter().find(|(n, _)| *n == v) {
        return Some(DEFAULT_SIZE * f);
    }
    match v.as_str() {
        "larger" => return Some(parent * 1.2),
        "smaller" => return Some(parent / 1.2),
        _ => {}
    }
    let number = |s: &str| s.trim().parse::<f32>().ok();
    if let Some(n) = v.strip_suffix("px") {
        number(n)
    } else if let Some(n) = v.strip_suffix("pt") {
        number(n).map(|x| x * 4.0 / 3.0)
    } else if let Some(n) = v.strip_suffix("em") {
        number(n).map(|x| x * parent)
    } else if let Some(n) = v.strip_suffix('%') {
        number(n).map(|x| x * parent / 100.0)
    } else {
        number(&v)
    }
}

fn font_tag_size(v: &str) -> Option<f32> {
    let v = v.trim();
    let level = match v.chars().next()? {
        '+' => 3 + v[1..].parse::<i32>().ok()?,
        '-' => 3 - v[1..].parse::<i32>().ok()?,
        _ => v.parse::<i32>().ok()?,
    };
    let names = ["x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large"];
    let name = names[(level.clamp(1, 7) - 1) as usize];
    KEYWORD_SIZES.iter().find(|(n, _)| *n == name).map(|(_, f)| DEFAULT_SIZE * f)
}

fn split_families(v: &str) -> Vec<String> {
    v.split(',').map(|f| f.trim().trim_matches(['"', '\'']).trim().to_string()).filter(|f| !f.is_empty()).collect()
}

fn generic_family(f: &str) -> Option<&'static str> {
    match f.to_ascii_lowercase().as_str() {
        "serif" => Some("Times New Roman"),
        "sans-serif" => Some("Helvetica"),
        "monospace" => Some("Courier"),
        "-apple-system" | "system-ui" => Some("Helvetica Neue"),
        _ => None,
    }
}

#[derive(Clone)]
struct Computed {
    family: String,
    size: f32,
    bold: bool,
    italic: bool,
    underline: bool,
    color: Option<[f32; 4]>,
    background: Option<[f32; 4]>,
    link: Option<String>,
    align: Option<u32>,
    preserve: bool,
}

impl Computed {
    fn style(&self) -> Style {
        Style {
            font: Some(Font { name: self.family.clone(), size: self.size, bold: self.bold, italic: self.italic }),
            color: self.color,
            background: self.background,
            underline: if self.underline { 1 } else { 0 },
            link: self.link.clone(),
            alignment: self.align,
        }
    }
}

struct Rule {
    tag: Option<String>,
    class: Option<String>,
    declarations: Vec<(String, String)>,
}

fn parse_declarations(css: &str) -> Vec<(String, String)> {
    css.split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let v = v.trim().trim_end_matches("!important").trim();
            Some((k.trim().to_ascii_lowercase(), v.to_string()))
        })
        .collect()
}

fn parse_stylesheet(css: &str, rules: &mut Vec<Rule>) {
    let mut clean = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        clean.push_str(&rest[..at]);
        rest = rest[at + 2..].find("*/").map(|e| &rest[at + 2 + e + 2..]).unwrap_or("");
    }
    clean.push_str(rest);
    let mut rest = clean.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = &rest[..open];
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        let declarations = parse_declarations(&rest[open + 1..open + close]);
        for sel in selectors.split(',') {
            let sel = sel.trim();
            if sel.is_empty() || sel.contains([' ', '>', '+', '~', ':', '[', '#']) || sel.starts_with('@') {
                continue;
            }
            let (tag, class) = match sel.split_once('.') {
                Some((t, c)) => (t, Some(c.to_string())),
                None => (sel, None),
            };
            let tag = (!tag.is_empty() && tag != "*").then(|| tag.to_ascii_lowercase());
            rules.push(Rule { tag, class, declarations: declarations.clone() });
        }
        rest = &rest[open + close + 1..];
    }
}

const BLOCKS: &[&str] = &[
    "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "blockquote", "pre", "table", "tr", "address", "center", "dl", "dt", "dd", "hr", "form", "section", "article",
    "header", "footer", "nav", "aside", "figure", "body", "html", "fieldset", "caption",
];
const PARAGRAPH_LIKE: &[&str] = &["p", "li", "h1", "h2", "h3", "h4", "h5", "h6"];
const VOID: &[&str] = &["br", "img", "hr", "meta", "link", "input", "area", "base", "col", "param", "source", "wbr", "embed"];

struct Element {
    tag: String,
    computed: Computed,
    list: Option<(bool, u32)>,
}

struct Builder<'a> {
    known: &'a dyn Fn(&str) -> bool,
    rules: Vec<Rule>,
    stack: Vec<Element>,
    runs: Vec<Run>,
    at_line_start: bool,
    pending_space: Option<Style>,
    block_has_content: bool,
    trailing_line_break: bool,
    in_head: bool,
}

impl Builder<'_> {
    fn current(&self) -> Computed {
        self.stack.last().map(|e| e.computed.clone()).unwrap_or(Computed {
            family: DEFAULT_FAMILY.to_string(),
            size: DEFAULT_SIZE,
            bold: false,
            italic: false,
            underline: false,
            color: Some([0.0, 0.0, 0.0, 1.0]),
            background: None,
            link: None,
            align: None,
            preserve: false,
        })
    }

    fn pick_family(&self, value: &str) -> Option<String> {
        let families = split_families(value);
        let resolved: Vec<String> = families.iter().map(|f| generic_family(f).map(str::to_string).unwrap_or_else(|| f.clone())).collect();
        resolved.iter().find(|f| (self.known)(f)).cloned().or_else(|| resolved.first().cloned())
    }

    fn apply(&self, c: &mut Computed, key: &str, value: &str, parent_size: f32) {
        let lower = value.to_ascii_lowercase();
        match key {
            "color" => {
                if let Some(v) = parse_color(value) {
                    c.color = v;
                }
            }
            "background-color" | "background" => {
                if let Some(v) = value.split_whitespace().find_map(parse_color) {
                    c.background = v;
                }
            }
            "font-family" => {
                if let Some(f) = self.pick_family(value) {
                    c.family = f;
                }
            }
            "font-size" => {
                if let Some(s) = parse_size(value, parent_size) {
                    c.size = s;
                }
            }
            "font-weight" => {
                c.bold = match lower.as_str() {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    n => n.parse::<u32>().map(|w| w >= 600).unwrap_or(c.bold),
                }
            }
            "font-style" => c.italic = lower == "italic" || lower == "oblique",
            "text-decoration" | "text-decoration-line" => {
                if lower.contains("underline") {
                    c.underline = true;
                }
            }
            "text-align" => {
                c.align = match lower.as_str() {
                    "left" | "-webkit-left" => Some(0),
                    "center" | "-webkit-center" => Some(1),
                    "right" | "-webkit-right" => Some(2),
                    "justify" => Some(3),
                    "start" | "end" | "auto" => None,
                    _ => c.align,
                }
            }
            "white-space" => c.preserve = lower.starts_with("pre"),
            "font" => self.apply_font_shorthand(c, value, parent_size),
            _ => {}
        }
    }

    fn apply_font_shorthand(&self, c: &mut Computed, value: &str, parent_size: f32) {
        let mut italic = false;
        let mut bold = false;
        let mut rest = value.trim();
        while !rest.is_empty() {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let token = &rest[..end];
            let lower = token.to_ascii_lowercase();
            let weight = lower.parse::<u32>().ok();
            match lower.as_str() {
                "italic" | "oblique" => italic = true,
                "bold" | "bolder" => bold = true,
                "normal" | "small-caps" | "lighter" => {}
                _ if weight.is_some() => bold = weight.is_some_and(|w| w >= 600),
                _ => {
                    let size = token.split('/').next().unwrap_or(token);
                    if let Some(s) = parse_size(size, parent_size) {
                        c.size = s;
                        c.italic = italic;
                        c.bold = bold;
                        if let Some(f) = self.pick_family(&rest[end..]) {
                            c.family = f;
                        }
                    }
                    return;
                }
            }
            rest = rest[end..].trim_start();
        }
    }

    fn open(&mut self, tag: &str, attrs: &[(String, String)]) {
        if tag == "head" {
            self.in_head = true;
        }
        if tag == "body" {
            self.in_head = false;
        }
        let parent = self.current();
        let mut c = parent.clone();
        let size = parent.size;
        match tag {
            "b" | "strong" | "th" => c.bold = true,
            "i" | "em" | "cite" | "var" | "dfn" | "address" => c.italic = true,
            "u" | "ins" => c.underline = true,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let factor = [2.0, 1.5, 1.17, 1.0, 0.83, 0.67][(tag.as_bytes()[1] - b'1') as usize];
                c.size = size * factor;
                c.bold = true;
            }
            "big" => c.size = size * 1.2,
            "small" | "sub" | "sup" => c.size = size / 1.2,
            "center" => c.align = Some(1),
            "pre" | "xmp" => {
                c.family = "Courier".to_string();
                c.preserve = true;
            }
            "code" | "tt" | "kbd" | "samp" => c.family = "Courier".to_string(),
            "a" => {
                if let Some((_, href)) = attrs.iter().find(|(k, _)| k == "href") {
                    c.link = Some(href.clone());
                    c.color = Some(LINK_COLOR);
                    c.underline = true;
                }
            }
            _ => {}
        }
        for (k, v) in attrs {
            match (tag, k.as_str()) {
                (_, "align") => self.apply(&mut c, "text-align", v, size),
                ("font", "face") => self.apply(&mut c, "font-family", v, size),
                ("font", "color") => self.apply(&mut c, "color", v, size),
                ("font", "size") => {
                    if let Some(s) = font_tag_size(v) {
                        c.size = s;
                    }
                }
                (_, "bgcolor") => self.apply(&mut c, "background-color", v, size),
                _ => {}
            }
        }
        let classes: Vec<&str> = attrs.iter().find(|(k, _)| k == "class").map(|(_, v)| v.split_whitespace().collect()).unwrap_or_default();
        let mut matched: Vec<(u32, &Rule)> = self
            .rules
            .iter()
            .filter(|r| r.tag.as_deref().is_none_or(|t| t == tag) && r.class.as_deref().is_none_or(|cl| classes.contains(&cl)))
            .map(|r| (r.tag.is_some() as u32 + 10 * r.class.is_some() as u32, r))
            .collect();
        matched.sort_by_key(|(s, _)| *s);
        for (_, rule) in matched {
            for (k, v) in &rule.declarations {
                self.apply(&mut c, k, v, size);
            }
        }
        if let Some((_, style)) = attrs.iter().find(|(k, _)| k == "style") {
            for (k, v) in parse_declarations(style) {
                self.apply(&mut c, &k, &v, size);
            }
        }
        let list = match tag {
            "ul" => Some((false, 0)),
            "ol" => Some((true, 0)),
            _ => None,
        };
        if BLOCKS.contains(&tag) {
            self.line_break(&parent);
            self.block_has_content = false;
        }
        let void = VOID.contains(&tag);
        if !void {
            self.stack.push(Element { tag: tag.to_string(), computed: c.clone(), list });
        }
        match tag {
            "br" => self.line_break_element(&c),
            "li" => {
                let marker = self.stack.iter_mut().rev().find_map(|e| e.list.as_mut()).map(|(ordered, n)| {
                    *n += 1;
                    if *ordered { format!("\t{n}.\t") } else { "\t\u{2022}\t".to_string() }
                });
                if let Some(m) = marker {
                    self.emit(&m, &c);
                    self.at_line_start = true;
                }
            }
            "hr" => self.line_break(&c),
            _ => {}
        }
    }

    fn close(&mut self, tag: &str) {
        if tag == "head" {
            self.in_head = false;
        }
        let Some(i) = self.stack.iter().rposition(|e| e.tag == tag) else {
            return;
        };
        let element = self.stack.remove(i);
        self.stack.truncate(i);
        if BLOCKS.contains(&tag) {
            if self.trailing_line_break {
                if let Some(last) = self.runs.last_mut() {
                    if last.text.ends_with('\u{2028}') {
                        last.text.pop();
                        last.text.push('\n');
                    }
                }
                self.trailing_line_break = false;
            }
            self.line_break(&element.computed);
        } else if tag == "td" || tag == "th" {
            self.emit("\t", &element.computed);
            self.at_line_start = true;
        }
    }

    fn line_break_element(&mut self, c: &Computed) {
        self.pending_space = None;
        let block = self.stack.iter().rev().find(|e| BLOCKS.contains(&e.tag.as_str())).map(|e| e.tag.clone());
        if !self.block_has_content {
            self.emit("\n", c);
            self.at_line_start = true;
            self.block_has_content = true;
            return;
        }
        let paragraph = block.as_deref().is_some_and(|t| PARAGRAPH_LIKE.contains(&t));
        self.emit(if paragraph { "\u{2028}" } else { "\n" }, c);
        self.trailing_line_break = paragraph;
        self.at_line_start = true;
    }

    fn line_break(&mut self, c: &Computed) {
        self.pending_space = None;
        if !self.at_line_start {
            let style = self.runs.last().map(|r| r.style.clone()).unwrap_or_else(|| c.style());
            push_text(&mut self.runs, "\n", &style);
            self.trailing_line_break = false;
            self.at_line_start = true;
        }
    }

    fn emit(&mut self, text: &str, c: &Computed) {
        push_text(&mut self.runs, text, &c.style());
        self.trailing_line_break = false;
    }

    fn text(&mut self, text: &str) {
        if self.in_head {
            return;
        }
        let c = self.current();
        if c.preserve {
            let t = text.replace("\r\n", "\n").replace('\r', "\n");
            if t.is_empty() {
                return;
            }
            self.emit(&t, &c);
            self.at_line_start = t.ends_with('\n');
            self.block_has_content = true;
            return;
        }
        let style = c.style();
        let mut out = String::new();
        for ch in text.chars() {
            if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0c') {
                if self.pending_space.is_none() && !self.at_line_start {
                    self.pending_space = Some(style.clone());
                }
                continue;
            }
            if let Some(space) = self.pending_space.take() {
                if !out.is_empty() {
                    self.emit(&out, &c);
                    out.clear();
                }
                push_text(&mut self.runs, " ", &space);
            }
            self.at_line_start = false;
            out.push(ch);
        }
        if !out.is_empty() {
            self.emit(&out, &c);
            self.block_has_content = true;
        }
    }
}

pub fn read(src: &str, known: &dyn Fn(&str) -> bool) -> Vec<Run> {
    let tokens = tokenize(src);
    let mut b = Builder { known, rules: Vec::new(), stack: Vec::new(), runs: Vec::new(), at_line_start: true, pending_space: None, block_has_content: false, trailing_line_break: false, in_head: false };
    for t in &tokens {
        if let Token::Raw(name, content) = t {
            if name == "style" {
                parse_stylesheet(content, &mut b.rules);
            }
        }
    }
    for t in tokens {
        match t {
            Token::Text(s) => b.text(&s),
            Token::Open(name, attrs) => b.open(&name, &attrs),
            Token::Close(name) => b.close(&name),
            Token::Raw(..) => {}
        }
    }
    b.runs
}

#[cfg(test)]
mod tests {
    use super::super::{Font, Run, Style};

    fn known(name: &str) -> bool {
        ["Helvetica", "Times New Roman", "Courier", "Georgia"].contains(&name)
    }

    fn text(runs: &[Run]) -> String {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn round_trips_styles_through_the_cocoa_layout() {
        let bold = Style {
            font: Some(Font { name: "Helvetica".into(), size: 18.0, bold: true, italic: false }),
            color: Some([1.0, 0.0, 0.0, 1.0]),
            alignment: Some(1),
            ..Style::default()
        };
        let body = Style {
            font: Some(Font { name: "Georgia".into(), size: 12.0, bold: false, italic: true }),
            color: Some([0.0, 0.0, 0.0, 1.0]),
            background: Some([1.0, 1.0, 0.0, 1.0]),
            underline: 1,
            ..Style::default()
        };
        let runs = vec![Run { text: "Big <title> & co\n".into(), style: bold.clone() }, Run { text: "\nsecond  line".into(), style: body.clone() }];
        let html = super::write(&runs);
        assert!(html.contains("<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\">"));
        assert!(html.contains("p.p1 {margin: 0.0px 0.0px 0.0px 0.0px; white-space: pre-wrap; text-align: center}"));
        assert!(html.contains("<p class=\"p1\"><span class=\"s1\">Big &lt;title&gt; &amp; co</span></p>"));
        assert!(html.contains("<p class=\"p2\"><br></p>"));
        let back = super::read(&html, &known);
        assert_eq!(text(&back), "Big <title> & co\n\nsecond  line\n");
        assert_eq!(back[0].style, bold);
        let last = back.iter().find(|r| r.text.contains("second")).unwrap();
        assert_eq!(last.style, body);
    }

    #[test]
    fn reads_inline_markup_like_webkit() {
        let src = "<html><head><title>x</title><style>.red{color:#f00}</style></head><body>\n<p align=right>Hello   <b>bold</b> <i class=red>it&eacute;</i><br>next<br></p><ul><li>one</li><li>two</li></ul><p><a href=\"https://a.example/?q=1&amp;r=2\">link</a> <font face=\"Nope, Courier\" size=5>big</font> <span style=\"font: italic bold 9pt Georgia\">g</span></p></body></html>";
        let runs = super::read(src, &known);
        assert_eq!(text(&runs), "Hello bold it\u{e9}\u{2028}next\n\t\u{2022}\tone\n\t\u{2022}\ttwo\nlink big g\n");
        let bold = runs.iter().find(|r| r.text == "bold").unwrap();
        assert!(bold.style.font.as_ref().unwrap().bold);
        assert_eq!(bold.style.alignment, Some(2));
        assert_eq!(bold.style.font.as_ref().unwrap().name, "Times New Roman");
        let it = runs.iter().find(|r| r.text.starts_with("it")).unwrap();
        assert_eq!(it.style.color, Some([1.0, 0.0, 0.0, 1.0]));
        assert!(it.style.font.as_ref().unwrap().italic);
        let link = runs.iter().find(|r| r.text == "link").unwrap();
        assert_eq!(link.style.link.as_deref(), Some("https://a.example/?q=1&r=2"));
        assert_eq!(link.style.underline, 1);
        let big = runs.iter().find(|r| r.text == "big").unwrap();
        assert_eq!(big.style.font.as_ref().unwrap().name, "Courier");
        assert_eq!(big.style.font.as_ref().unwrap().size, 18.0);
        let g = runs.iter().find(|r| r.text.starts_with('g')).unwrap();
        assert_eq!(g.style.font, Some(Font { name: "Georgia".into(), size: 12.0, bold: true, italic: true }));
    }

    #[test]
    fn honours_the_declared_charset() {
        let utf8 = "<meta charset=\"utf-8\"><p>caf\u{e9}</p>".as_bytes().to_vec();
        assert_eq!(super::decode(&utf8, None).map(|(s, e)| (s.contains("caf\u{e9}"), e)), Some((true, 4)));
        let latin = b"<p>caf\xe9 \x80</p>".to_vec();
        assert_eq!(super::decode(&latin, None).map(|(s, e)| (s, e)), Some(("<p>caf\u{e9} \u{20ac}</p>".to_string(), 12)));
        assert!(super::decode(b"\xff\xfe", Some(4)).is_none());
    }
}

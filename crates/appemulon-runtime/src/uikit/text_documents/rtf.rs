use super::{paragraphs, push_text, text_of, Font, Run, Style};
use crate::foundation::textenc::{decode_cp1252, encode_cp1252};
use std::collections::HashMap;

fn default_font() -> Font {
    Font { name: "Helvetica".to_string(), size: 12.0, bold: false, italic: false }
}

fn channel(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rgb(c: [f32; 4]) -> [u8; 3] {
    [channel(c[0]), channel(c[1]), channel(c[2])]
}

fn index_of<T: PartialEq>(list: &mut Vec<T>, item: T) -> usize {
    match list.iter().position(|x| *x == item) {
        Some(i) => i,
        None => {
            list.push(item);
            list.len() - 1
        }
    }
}

fn escape(text: &str, out: &mut String) {
    let mut units = [0u16; 2];
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\t' => out.push_str("\\tab "),
            '\u{2028}' => out.push_str("\\line "),
            ' '..='~' => out.push(c),
            _ => match encode_cp1252(c).filter(|b| *b >= 0x80) {
                Some(b) => out.push_str(&format!("\\'{b:02x}")),
                None => {
                    for u in c.encode_utf16(&mut units).iter() {
                        out.push_str(&format!("\\uc0\\u{} ", *u as i16));
                    }
                }
            },
        }
    }
}

fn underline_word(v: i64) -> &'static str {
    match v {
        0 => "\\ulnone",
        2 => "\\ulth",
        9 => "\\uldb",
        _ => "\\ul",
    }
}

fn alignment_word(a: Option<u32>) -> &'static str {
    match a {
        Some(0) => "\\ql",
        Some(1) => "\\qc",
        Some(2) => "\\qr",
        Some(3) => "\\qj",
        _ => "",
    }
}

#[derive(PartialEq)]
struct Format {
    font: usize,
    half_points: i32,
    bold: bool,
    italic: bool,
    underline: i64,
    color: usize,
    background: usize,
}

pub fn write(runs: &[Run]) -> Vec<u8> {
    let mut fonts: Vec<String> = Vec::new();
    let mut colors: Vec<[u8; 3]> = Vec::new();
    let mut formats = Vec::new();
    let paras = paragraphs(runs);
    for p in &paras {
        let mut line = Vec::new();
        for r in &p.runs {
            let font = r.style.font.clone().unwrap_or_else(default_font);
            let f = Format {
                font: index_of(&mut fonts, font.name.clone()),
                half_points: (font.size * 2.0).round() as i32,
                bold: font.bold,
                italic: font.italic,
                underline: r.style.underline,
                color: r.style.color.map(|c| index_of(&mut colors, rgb(c)) + 1).unwrap_or(0),
                background: r.style.background.map(|c| index_of(&mut colors, rgb(c)) + 1).unwrap_or(0),
            };
            line.push(f);
        }
        formats.push(line);
    }
    if fonts.is_empty() {
        fonts.push(default_font().name);
    }
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\cocoartf1265\\cocoasubrtf210\n{\\fonttbl");
    for (i, name) in fonts.iter().enumerate() {
        out.push_str(&format!("\\f{i}\\fnil\\fcharset0 {name};"));
    }
    out.push_str("}\n{\\colortbl;");
    for [r, g, b] in &colors {
        out.push_str(&format!("\\red{r}\\green{g}\\blue{b};"));
    }
    out.push_str("}\n");
    let ends_with_newline = text_of(runs).ends_with('\n');
    let mut current: Option<Format> = None;
    let mut alignment: Option<Option<u32>> = None;
    for (i, (p, line)) in paras.iter().zip(formats).enumerate() {
        if alignment != Some(p.alignment) {
            out.push_str(&format!("\\pard\\pardirnatural{}\n", alignment_word(p.alignment)));
            alignment = Some(p.alignment);
        }
        for (r, f) in p.runs.iter().zip(line) {
            let mut words = String::new();
            let prev = current.as_ref();
            if prev.is_none_or(|c| c.font != f.font) {
                words.push_str(&format!("\\f{}", f.font));
            }
            if prev.is_none_or(|c| c.half_points != f.half_points) {
                words.push_str(&format!("\\fs{}", f.half_points));
            }
            if prev.map_or(f.bold, |c| c.bold != f.bold) {
                words.push_str(if f.bold { "\\b" } else { "\\b0" });
            }
            if prev.map_or(f.italic, |c| c.italic != f.italic) {
                words.push_str(if f.italic { "\\i" } else { "\\i0" });
            }
            if prev.map_or(f.underline != 0, |c| c.underline != f.underline) {
                words.push_str(underline_word(f.underline));
            }
            if prev.is_none_or(|c| c.color != f.color) {
                words.push_str(&format!("\\cf{}", f.color));
            }
            if prev.map_or(f.background != 0, |c| c.background != f.background) {
                words.push_str(&format!("\\cb{}", f.background));
            }
            if !words.is_empty() {
                out.push_str(&words);
                out.push(' ');
            }
            match &r.style.link {
                Some(url) => {
                    out.push_str("{\\field{\\*\\fldinst{HYPERLINK \"");
                    escape(&url.replace('"', "%22"), &mut out);
                    out.push_str("\"}}{\\fldrslt ");
                    escape(&r.text, &mut out);
                    out.push_str("}}");
                }
                None => escape(&r.text, &mut out),
            }
            current = Some(f);
        }
        if i + 1 < paras.len() || ends_with_newline {
            out.push_str("\\\n");
        }
    }
    out.push('}');
    out.into_bytes()
}

#[derive(Clone, Copy, PartialEq)]
enum Dest {
    Text,
    FontTable,
    ColorTable,
    FieldInstruction,
    Skip,
}

#[derive(Clone)]
struct State {
    dest: Dest,
    star: bool,
    font: i32,
    half_points: i32,
    bold: bool,
    italic: bool,
    underline: i64,
    color: usize,
    background: usize,
    unicode_skip: usize,
    link: Option<String>,
    alignment: Option<u32>,
}

impl Default for State {
    fn default() -> State {
        State { dest: Dest::Text, star: false, font: 0, half_points: 24, bold: false, italic: false, underline: 0, color: 0, background: 0, unicode_skip: 1, link: None, alignment: None }
    }
}

const SKIPPED: &[&str] = &[
    "stylesheet", "info", "pict", "header", "headerl", "headerr", "headerf", "footer", "footerl", "footerr", "footerf", "footnote", "listtable", "listoverridetable", "revtbl", "rsidtbl",
    "generator", "xmlnstbl", "themedata", "colorschememapping", "latentstyles", "datastore", "object", "filetbl", "expandedcolortbl", "mmathPr", "pgdsctbl", "nonshppict",
];

struct Reader {
    stack: Vec<State>,
    fonts: HashMap<i32, String>,
    font_number: i32,
    font_name: String,
    colors: Vec<Option<[f32; 4]>>,
    components: [Option<u8>; 3],
    default_font: i32,
    instruction: String,
    field_link: Option<String>,
    pending_skip: usize,
    high_surrogate: Option<u16>,
    runs: Vec<Run>,
}

fn hyperlink_target(instruction: &str) -> Option<String> {
    let rest = instruction.trim_start();
    let rest = rest.strip_prefix("HYPERLINK")?;
    let mut parts = rest.trim_start();
    while let Some(after) = parts.strip_prefix('\\') {
        let skip = after.find(char::is_whitespace).unwrap_or(after.len());
        parts = after[skip..].trim_start();
        if !parts.starts_with('"') && !parts.starts_with('\\') {
            let skip = parts.find(char::is_whitespace).unwrap_or(parts.len());
            parts = parts[skip..].trim_start();
        }
    }
    if let Some(q) = parts.strip_prefix('"') {
        let end = q.find('"').unwrap_or(q.len());
        return Some(q[..end].to_string());
    }
    let end = parts.find(char::is_whitespace).unwrap_or(parts.len());
    (end > 0).then(|| parts[..end].to_string())
}

impl Reader {
    fn state(&mut self) -> &mut State {
        if self.stack.is_empty() {
            self.stack.push(State::default());
        }
        let last = self.stack.len() - 1;
        &mut self.stack[last]
    }

    fn style(&self) -> Style {
        let s = self.stack.last().cloned().unwrap_or_default();
        let name = self.fonts.get(&s.font).or_else(|| self.fonts.get(&self.default_font)).cloned().unwrap_or_else(|| default_font().name);
        Style {
            font: Some(Font { name, size: s.half_points as f32 / 2.0, bold: s.bold, italic: s.italic }),
            color: self.colors.get(s.color).copied().flatten(),
            background: self.colors.get(s.background).copied().flatten(),
            underline: s.underline,
            link: s.link.clone(),
            alignment: s.alignment,
        }
    }

    fn emit(&mut self, c: char) {
        let dest = self.state().dest;
        match dest {
            Dest::Text => {
                if self.pending_skip > 0 {
                    self.pending_skip -= 1;
                    return;
                }
                let style = self.style();
                let mut buf = [0u8; 4];
                push_text(&mut self.runs, c.encode_utf8(&mut buf), &style);
            }
            Dest::FontTable => {
                if c == ';' {
                    let name = self.font_name.trim().to_string();
                    self.fonts.insert(self.font_number, name);
                    self.font_name.clear();
                } else {
                    self.font_name.push(c);
                }
            }
            Dest::ColorTable => {
                if c == ';' {
                    let entry = match self.components {
                        [None, None, None] => None,
                        [r, g, b] => Some([r, g, b].map(|v| v.unwrap_or(0) as f32 / 255.0)).map(|[r, g, b]| [r, g, b, 1.0]),
                    };
                    self.colors.push(entry);
                    self.components = [None, None, None];
                }
            }
            Dest::FieldInstruction => self.instruction.push(c),
            Dest::Skip => {}
        }
    }

    fn emit_unicode(&mut self, n: i32) {
        let u = (n as i64).rem_euclid(65536) as u16;
        match (self.high_surrogate.take(), u) {
            (Some(hi), 0xDC00..=0xDFFF) => {
                if let Some(c) = char::decode_utf16([hi, u]).next().and_then(Result::ok) {
                    self.emit(c);
                }
            }
            (_, 0xD800..=0xDBFF) => self.high_surrogate = Some(u),
            _ => {
                if let Some(c) = char::from_u32(u as u32) {
                    self.emit(c);
                }
            }
        }
        self.pending_skip = self.stack.last().map(|s| s.unicode_skip).unwrap_or(1);
    }

    fn open(&mut self) {
        let mut s = self.stack.last().cloned().unwrap_or_default();
        s.star = false;
        self.stack.push(s);
    }

    fn close(&mut self) {
        let Some(top) = self.stack.pop() else {
            return;
        };
        let parent = self.stack.last().map(|s| s.dest);
        if top.dest == Dest::FieldInstruction && parent != Some(Dest::FieldInstruction) {
            self.field_link = hyperlink_target(&self.instruction);
            self.instruction.clear();
        }
        if top.dest == Dest::FontTable && parent != Some(Dest::FontTable) && !self.font_name.trim().is_empty() {
            let name = self.font_name.trim().to_string();
            self.fonts.insert(self.font_number, name);
            self.font_name.clear();
        }
        self.pending_skip = 0;
    }

    fn word(&mut self, word: &str, param: Option<i32>) {
        let star = std::mem::take(&mut self.state().star);
        let dest = self.state().dest;
        if dest == Dest::Skip {
            return;
        }
        let entered = match word {
            "fonttbl" => Some(Dest::FontTable),
            "colortbl" => Some(Dest::ColorTable),
            "fldinst" => Some(Dest::FieldInstruction),
            "fldrslt" => Some(Dest::Text),
            _ => None,
        };
        if let Some(d) = entered {
            match d {
                Dest::ColorTable => self.colors.clear(),
                Dest::FieldInstruction => self.instruction.clear(),
                _ => {}
            }
            let link = if word == "fldrslt" { self.field_link.clone() } else { self.state().link.clone() };
            let s = self.state();
            s.dest = d;
            s.link = link;
            return;
        }
        if star || SKIPPED.contains(&word) {
            self.state().dest = Dest::Skip;
            return;
        }
        let on = param != Some(0);
        match dest {
            Dest::FontTable => {
                if word == "f" {
                    self.font_number = param.unwrap_or(0);
                    self.font_name.clear();
                }
            }
            Dest::ColorTable => {
                let v = param.unwrap_or(0).clamp(0, 255) as u8;
                match word {
                    "red" => self.components[0] = Some(v),
                    "green" => self.components[1] = Some(v),
                    "blue" => self.components[2] = Some(v),
                    _ => {}
                }
            }
            Dest::FieldInstruction => {}
            Dest::Text | Dest::Skip => self.text_word(word, param, on),
        }
    }

    fn text_word(&mut self, word: &str, param: Option<i32>, on: bool) {
        let default_font = self.default_font;
        match word {
            "par" => self.emit('\n'),
            "line" => self.emit('\u{2028}'),
            "tab" => self.emit('\t'),
            "emdash" => self.emit('\u{2014}'),
            "endash" => self.emit('\u{2013}'),
            "bullet" => self.emit('\u{2022}'),
            "lquote" => self.emit('\u{2018}'),
            "rquote" => self.emit('\u{2019}'),
            "ldblquote" => self.emit('\u{201C}'),
            "rdblquote" => self.emit('\u{201D}'),
            "u" => self.emit_unicode(param.unwrap_or(0)),
            "uc" => self.state().unicode_skip = param.unwrap_or(1).max(0) as usize,
            "deff" => self.default_font = param.unwrap_or(0),
            "plain" => {
                let s = self.state();
                s.font = default_font;
                s.half_points = 24;
                s.bold = false;
                s.italic = false;
                s.underline = 0;
                s.color = 0;
                s.background = 0;
            }
            "pard" => self.state().alignment = None,
            "ql" => self.state().alignment = Some(0),
            "qc" => self.state().alignment = Some(1),
            "qr" => self.state().alignment = Some(2),
            "qj" => self.state().alignment = Some(3),
            "f" => self.state().font = param.unwrap_or(0),
            "fs" => self.state().half_points = param.unwrap_or(24).max(1),
            "b" => self.state().bold = on,
            "i" => self.state().italic = on,
            "ul" | "uld" | "uldash" | "uldashd" | "uldashdd" | "ulw" | "ulwave" | "ulhwave" => self.state().underline = if on { 1 } else { 0 },
            "ulth" | "ulthd" | "ulthdash" | "ulthdashd" | "ulthdashdd" | "ulthldash" | "ulldash" => self.state().underline = if on { 2 } else { 0 },
            "uldb" | "ululdbwave" => self.state().underline = if on { 9 } else { 0 },
            "ulnone" => self.state().underline = 0,
            "cf" => self.state().color = param.unwrap_or(0).max(0) as usize,
            "cb" | "highlight" | "chcbpat" => self.state().background = param.unwrap_or(0).max(0) as usize,
            _ => {}
        }
    }
}

pub fn read(bytes: &[u8]) -> Option<Vec<Run>> {
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace())?;
    if !bytes[start..].starts_with(b"{\\rtf") {
        return None;
    }
    let mut r = Reader {
        stack: Vec::new(),
        fonts: HashMap::new(),
        font_number: 0,
        font_name: String::new(),
        colors: Vec::new(),
        components: [None, None, None],
        default_font: 0,
        instruction: String::new(),
        field_link: None,
        pending_skip: 0,
        high_surrogate: None,
        runs: Vec::new(),
    };
    let mut pos = start;
    while pos < bytes.len() {
        let b = bytes[pos];
        pos += 1;
        match b {
            b'{' => r.open(),
            b'}' => {
                r.close();
                if r.stack.is_empty() {
                    break;
                }
            }
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&next) = bytes.get(pos) else {
                    break;
                };
                if next.is_ascii_alphabetic() {
                    let s = pos;
                    while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
                        pos += 1;
                    }
                    let word = String::from_utf8_lossy(&bytes[s..pos]).into_owned();
                    let n = pos;
                    if pos < bytes.len() && bytes[pos] == b'-' {
                        pos += 1;
                    }
                    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                        pos += 1;
                    }
                    let param = if pos > n { std::str::from_utf8(&bytes[n..pos]).ok().and_then(|t| t.parse::<i32>().ok()) } else { None };
                    if pos < bytes.len() && bytes[pos] == b' ' {
                        pos += 1;
                    }
                    r.word(&word, param);
                    continue;
                }
                pos += 1;
                match next {
                    b'\\' | b'{' | b'}' => r.emit(next as char),
                    b'~' => r.emit('\u{A0}'),
                    b'_' => r.emit('\u{2011}'),
                    b'*' => r.state().star = true,
                    b'\n' | b'\r' => r.word("par", None),
                    b'\'' => {
                        let hex = bytes.get(pos..pos + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                        if let Some(v) = hex {
                            pos += 2;
                            r.emit(decode_cp1252(v));
                        }
                    }
                    _ => {}
                }
            }
            _ => r.emit(if b < 0x80 { b as char } else { decode_cp1252(b) }),
        }
    }
    Some(r.runs)
}

#[cfg(test)]
mod tests {
    use super::super::{Font, Run, Style};

    fn styled(text: &str, style: Style) -> Run {
        Run { text: text.to_string(), style }
    }

    #[test]
    fn writes_fonts_colours_and_paragraphs_like_cocoa() {
        let bold = Style { font: Some(Font { name: "Helvetica-Bold".into(), size: 18.0, bold: true, italic: false }), color: Some([1.0, 0.0, 0.0, 1.0]), alignment: Some(1), ..Style::default() };
        let plain = Style { font: Some(Font { name: "Helvetica".into(), size: 12.0, bold: false, italic: false }), ..Style::default() };
        let out = String::from_utf8(super::write(&[styled("Title\n", bold), styled("caf\u{e9} {x} \u{4e16}", plain)])).unwrap();
        assert!(out.starts_with("{\\rtf1\\ansi\\ansicpg1252"));
        assert!(out.contains("{\\fonttbl\\f0\\fnil\\fcharset0 Helvetica-Bold;\\f1\\fnil\\fcharset0 Helvetica;}"));
        assert!(out.contains("{\\colortbl;\\red255\\green0\\blue0;}"));
        assert!(out.contains("\\pard\\pardirnatural\\qc\n\\f0\\fs36\\b\\cf1 Title\\\n"));
        assert!(out.contains("caf\\'e9 \\{x\\} \\uc0\\u19990 }"));
    }

    #[test]
    fn reads_back_what_it_writes() {
        let link = Style {
            font: Some(Font { name: "Georgia".into(), size: 14.0, bold: false, italic: true }),
            underline: 1,
            link: Some("https://example.com/?a=1".into()),
            background: Some([0.0, 0.0, 1.0, 1.0]),
            ..Style::default()
        };
        let link = Style { alignment: Some(2), ..link };
        let plain = Style { font: Some(Font { name: "Helvetica".into(), size: 12.0, bold: false, italic: false }), alignment: Some(2), ..Style::default() };
        let runs = vec![styled("go \u{1F600}\tthere", link), styled(" now\n", plain)];
        let back = super::read(&super::write(&runs)).unwrap();
        assert_eq!(back, runs);
    }

    #[test]
    fn reads_foreign_rtf() {
        let src = br"{\rtf1\ansi\deff0{\fonttbl{\f0\froman Times;}{\f1\fswiss Arial;}}{\colortbl ;\red0\green128\blue0;}\uc1
\pard\qr\f1\fs20 Hello \b bold\b0  \cf1 green\cf0\par
{\i it}\u8364?\'93q\'94\line end}";
        let runs = super::read(src).unwrap();
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text, "Hello bold green\nit\u{20AC}\u{201C}q\u{201D}\u{2028}end");
        let bold = runs.iter().find(|r| r.text == "bold").unwrap();
        assert!(bold.style.font.as_ref().unwrap().bold);
        assert_eq!(bold.style.font.as_ref().unwrap().name, "Arial");
        assert_eq!(bold.style.font.as_ref().unwrap().size, 10.0);
        assert_eq!(bold.style.alignment, Some(2));
        let green = runs.iter().find(|r| r.text.starts_with("green")).unwrap();
        assert_eq!(green.style.color, Some([0.0, 128.0 / 255.0, 0.0, 1.0]));
        assert!(runs.iter().find(|r| r.text == "it").unwrap().style.font.as_ref().unwrap().italic);
        assert!(super::read(b"<html>").is_none());
    }
}

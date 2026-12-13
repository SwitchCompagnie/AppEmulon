use std::collections::HashMap;

pub const U_REGEX_RULE_SYNTAX: i32 = 66305;
pub const U_REGEX_BAD_ESCAPE_SEQUENCE: i32 = 66307;
pub const U_REGEX_PROPERTY_SYNTAX: i32 = 66308;
pub const U_REGEX_MISMATCHED_PAREN: i32 = 66310;
pub const U_REGEX_NUMBER_TOO_BIG: i32 = 66311;
pub const U_REGEX_BAD_INTERVAL: i32 = 66312;
pub const U_REGEX_MAX_LT_MIN: i32 = 66313;
pub const U_REGEX_INVALID_BACK_REF: i32 = 66314;
pub const U_REGEX_INVALID_FLAG: i32 = 66315;
pub const U_REGEX_OCTAL_TOO_BIG: i32 = 66318;
pub const U_REGEX_MISSING_CLOSE_BRACKET: i32 = 66319;
pub const U_REGEX_INVALID_RANGE: i32 = 66320;
pub const U_REGEX_INVALID_CAPTURE_GROUP_NAME: i32 = 66325;

const LINE_ENDS: &str = r"\n\x0B\x0C\r\x{85}\x{2028}\x{2029}";

#[derive(Clone, Copy, Default, Debug)]
pub struct Options {
    pub case_insensitive: bool,
    pub comments: bool,
    pub multiline: bool,
    pub dotall: bool,
    pub literal: bool,
    pub unix_lines: bool,
    pub error_on_unknown_escapes: bool,
}

#[derive(Debug, PartialEq)]
pub enum PatternError {
    Syntax(i32, String),
    Unsupported(String),
}

impl std::fmt::Display for PatternError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PatternError::Syntax(code, msg) => write!(f, "{msg} (ICU error {code})"),
            PatternError::Unsupported(msg) => write!(f, "{msg}, which is not implemented yet"),
        }
    }
}

pub fn compile(pattern: &str, o: &Options) -> Result<fancy_regex::Regex, PatternError> {
    let translated = translate(pattern, o)?;
    fancy_regex::Regex::new(&translated).map_err(|e| PatternError::Unsupported(format!("a construct the regex engine rejects in its translation {translated:?} ({e})")))
}

pub fn translate(pattern: &str, o: &Options) -> Result<String, PatternError> {
    let mut t = Translator {
        chars: pattern.chars().collect(),
        pos: 0,
        flags: Flags { m: o.multiline, s: o.dotall, x: o.comments },
        unix_lines: o.unix_lines,
        strict: o.error_on_unknown_escapes,
        quoting: false,
        out: String::new(),
        atom: None,
        stack: Vec::new(),
        groups: 0,
        names: HashMap::new(),
        backrefs: Vec::new(),
    };
    if o.case_insensitive {
        t.out.push_str("(?i)");
    }
    if o.literal {
        for c in pattern.chars() {
            push_literal(&mut t.out, c);
        }
        return Ok(t.out);
    }
    t.run()?;
    Ok(t.out)
}

#[derive(Clone, Copy)]
struct Flags {
    m: bool,
    s: bool,
    x: bool,
}

#[derive(Clone, Copy)]
struct Atom {
    start: usize,
    zero_width: bool,
}

struct Frame {
    flags: Flags,
    start: usize,
    zero_width: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok {
    Char(char, bool),
    Escape(char),
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum SetState {
    Open,
    Start,
    Lit(char),
    Set,
    Range,
    Op,
}

struct Translator {
    chars: Vec<char>,
    pos: usize,
    flags: Flags,
    unix_lines: bool,
    strict: bool,
    quoting: bool,
    out: String,
    atom: Option<Atom>,
    stack: Vec<Frame>,
    groups: usize,
    names: HashMap<String, usize>,
    backrefs: Vec<usize>,
}

fn syntax<T>(code: i32, msg: impl Into<String>) -> Result<T, PatternError> {
    Err(PatternError::Syntax(code, msg.into()))
}

fn is_pattern_white_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}')
}

fn push_literal(out: &mut String, c: char) {
    if c.is_ascii_alphanumeric() || matches!(c, '<' | '>') || (!c.is_ascii() && !c.is_control() && !c.is_whitespace()) {
        out.push(c);
    } else if c.is_ascii_punctuation() {
        out.push('\\');
        out.push(c);
    } else {
        out.push_str(&format!("\\x{{{:X}}}", c as u32));
    }
}

fn literal(c: char) -> String {
    let mut s = String::new();
    push_literal(&mut s, c);
    s
}

fn posix_property(loose: &str) -> Option<(&'static str, bool)> {
    Some(match loose {
        "alnum" => (r"\p{Alphabetic}\p{Nd}", false),
        "blank" => (r"\t\p{Zs}", false),
        "graph" => (r"\p{Cc}\p{Cn}\p{Z}", true),
        "print" => (r"\p{Cc}\p{Cn}\p{Zl}\p{Zp}", true),
        "xdigit" => (r"\p{Nd}\p{Hex_Digit}", false),
        _ => return None,
    })
}

fn property(name: &str, negated: bool) -> Result<String, PatternError> {
    let name = name.trim();
    if name.is_empty() || name.contains(['\\', '[', ']', '{', '}']) {
        return syntax(U_REGEX_PROPERTY_SYNTAX, format!("invalid property name {name:?}"));
    }
    let loose: String = name.chars().filter(|c| !matches!(c, ' ' | '_' | '-')).flat_map(char::to_lowercase).collect();
    if let Some((body, inverted)) = posix_property(&loose) {
        return Ok(if inverted != negated { format!("[^{body}]") } else { format!("[{body}]") });
    }
    let positive = format!(r"\p{{{name}}}");
    if regex::Regex::new(&positive).is_err() {
        return Err(PatternError::Unsupported(format!("the Unicode property {name:?}")));
    }
    Ok(if negated { format!(r"\P{{{name}}}") } else { positive })
}

fn class_escape(c: char) -> Option<String> {
    Some(match c {
        'd' | 'D' | 's' | 'S' | 'w' | 'W' => format!("\\{c}"),
        'h' => r"[\t\p{Zs}]".to_string(),
        'H' => r"[^\t\p{Zs}]".to_string(),
        'v' => format!("[{LINE_ENDS}]"),
        'V' => format!("[^{LINE_ENDS}]"),
        _ => return None,
    })
}

impl Translator {
    fn peek_raw(&self, k: usize) -> Option<char> {
        self.chars.get(self.pos + k).copied()
    }

    fn hex(&mut self, min: usize, max: usize) -> Result<u32, PatternError> {
        let mut v = 0u32;
        let mut n = 0;
        while n < max {
            match self.peek_raw(0).and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    v = v * 16 + d;
                    self.pos += 1;
                    n += 1;
                }
                None => break,
            }
        }
        if n < min {
            return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, "malformed hexadecimal escape");
        }
        Ok(v)
    }

    fn unescape(&mut self, e: char) -> Result<char, PatternError> {
        let v = match e {
            'a' => 7,
            'e' => 0x1b,
            'f' => 0x0c,
            'n' => 0x0a,
            'r' => 0x0d,
            't' => 0x09,
            'c' => match self.peek_raw(0) {
                Some(c) => {
                    self.pos += 1;
                    c as u32 & 0x1f
                }
                None => return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, "\\c at the end of the pattern"),
            },
            'u' => self.hex(4, 4)?,
            'U' => self.hex(8, 8)?,
            _ => {
                if self.peek_raw(0) == Some('{') {
                    self.pos += 1;
                    let v = self.hex(1, 8)?;
                    if self.peek_raw(0) != Some('}') {
                        return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, "unterminated \\x{...} escape");
                    }
                    self.pos += 1;
                    v
                } else {
                    self.hex(1, 2)?
                }
            }
        };
        if (0xd800..0xdc00).contains(&v) && self.peek_raw(0) == Some('\\') && self.peek_raw(1) == Some('u') {
            let save = self.pos;
            self.pos += 2;
            let lo = self.hex(4, 4);
            if let Ok(lo @ 0xdc00..=0xdfff) = lo {
                return Ok(char::from_u32(0x10000 + ((v - 0xd800) << 10) + (lo - 0xdc00)).expect("surrogate pair"));
            }
            self.pos = save;
        }
        match char::from_u32(v) {
            Some(c) => Ok(c),
            None if v > 0x10ffff => syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, format!("code point {v:#x} is out of range")),
            None => Err(PatternError::Unsupported(format!("a lone surrogate escape U+{v:04X}"))),
        }
    }

    fn octal(&mut self) -> Result<char, PatternError> {
        let mut v = 0u32;
        for i in 0..3 {
            match self.peek_raw(0) {
                Some(c @ '0'..='7') => {
                    let next = v * 8 + (c as u32 - '0' as u32);
                    if next > 255 {
                        break;
                    }
                    v = next;
                    self.pos += 1;
                }
                _ => {
                    if i == 0 {
                        return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, "\\0 is not followed by octal digits");
                    }
                    break;
                }
            }
        }
        char::from_u32(v).ok_or(PatternError::Syntax(U_REGEX_OCTAL_TOO_BIG, "octal escape out of range".into()))
    }

    fn next(&mut self) -> Result<Tok, PatternError> {
        loop {
            if self.quoting {
                match self.peek_raw(0) {
                    None => {
                        self.quoting = false;
                        return Ok(Tok::End);
                    }
                    Some('\\') if self.peek_raw(1) == Some('E') => {
                        self.quoting = false;
                        self.pos += 2;
                        continue;
                    }
                    Some(c) => {
                        self.pos += 1;
                        return Ok(Tok::Char(c, true));
                    }
                }
            }
            if self.flags.x {
                while let Some(c) = self.peek_raw(0) {
                    if c == '#' {
                        while let Some(c) = self.peek_raw(0) {
                            if matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}') {
                                break;
                            }
                            self.pos += 1;
                        }
                    } else if is_pattern_white_space(c) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            let Some(c) = self.peek_raw(0) else { return Ok(Tok::End) };
            self.pos += 1;
            if c != '\\' {
                return Ok(Tok::Char(c, false));
            }
            let Some(e) = self.peek_raw(0) else {
                return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, "the pattern ends with a backslash");
            };
            self.pos += 1;
            return match e {
                'a' | 'c' | 'e' | 'f' | 'n' | 'r' | 't' | 'u' | 'U' | 'x' => Ok(Tok::Char(self.unescape(e)?, true)),
                '0' => Ok(Tok::Char(self.octal()?, true)),
                'Q' => {
                    self.quoting = true;
                    continue;
                }
                _ => Ok(Tok::Escape(e)),
            };
        }
    }

    fn peek(&mut self) -> Result<Tok, PatternError> {
        let (pos, quoting) = (self.pos, self.quoting);
        let t = self.next();
        self.pos = pos;
        self.quoting = quoting;
        t
    }

    fn line_ends(&self) -> String {
        if self.unix_lines { r"\n".to_string() } else { format!("[{LINE_ENDS}]") }
    }

    fn dollar(&self, multiline: bool) -> String {
        match (multiline, self.unix_lines) {
            (true, true) => r"(?m:$)".to_string(),
            (false, true) => r"(?=\n?\z)".to_string(),
            (true, false) => r"(?:\z|(?=[\x0B\x0C\r\x{85}\x{2028}\x{2029}])|(?<!\r)(?=\n))".to_string(),
            (false, false) => r"(?:\z|(?=(?:\r\n|[\x0B\x0C\r\x{85}\x{2028}\x{2029}])\z)|(?<!\r)(?=\n\z))".to_string(),
        }
    }

    fn emit_atom(&mut self, s: &str, zero_width: bool) {
        let start = self.out.len();
        self.out.push_str(s);
        self.atom = Some(Atom { start, zero_width });
    }

    fn run(&mut self) -> Result<(), PatternError> {
        loop {
            match self.next()? {
                Tok::End => break,
                Tok::Char(c, true) => self.emit_atom(&literal(c), false),
                Tok::Char(c, false) => self.plain(c)?,
                Tok::Escape(e) => self.escape(e)?,
            }
        }
        if !self.stack.is_empty() {
            return syntax(U_REGEX_MISMATCHED_PAREN, "missing closing parenthesis");
        }
        if let Some(n) = self.backrefs.iter().find(|n| **n > self.groups) {
            return syntax(U_REGEX_INVALID_BACK_REF, format!("back reference to group {n}, but the pattern has {} groups", self.groups));
        }
        Ok(())
    }

    fn plain(&mut self, c: char) -> Result<(), PatternError> {
        match c {
            '.' => {
                let s = if self.flags.s {
                    r"(?s:.)".to_string()
                } else if self.unix_lines {
                    r"[^\n]".to_string()
                } else {
                    format!("[^{LINE_ENDS}]")
                };
                self.emit_atom(&s, false);
            }
            '^' => {
                let s = if self.flags.m { format!(r"(?:\A|(?<={})(?!\z))", self.line_ends()) } else { r"\A".to_string() };
                self.emit_atom(&s, true);
            }
            '$' => {
                let s = self.dollar(self.flags.m);
                self.emit_atom(&s, true);
            }
            '|' => {
                self.out.push('|');
                self.atom = None;
            }
            '(' => self.open_group()?,
            ')' => {
                let Some(f) = self.stack.pop() else {
                    return syntax(U_REGEX_MISMATCHED_PAREN, "unbalanced closing parenthesis");
                };
                self.out.push(')');
                self.flags = f.flags;
                self.atom = Some(Atom { start: f.start, zero_width: f.zero_width });
            }
            '*' | '?' => self.quantifier(&c.to_string(), 0)?,
            '+' => self.quantifier("+", 1)?,
            '{' => {
                let (q, min) = self.interval()?;
                self.quantifier(&q, min)?;
            }
            '[' => {
                let s = self.set()?;
                self.emit_atom(&s, false);
            }
            c => self.emit_atom(&literal(c), false),
        }
        Ok(())
    }

    fn escape(&mut self, e: char) -> Result<(), PatternError> {
        match e {
            'A' => self.emit_atom(r"\A", true),
            'z' => self.emit_atom(r"\z", true),
            'Z' => {
                let s = self.dollar(false);
                self.emit_atom(&s, true);
            }
            'b' => self.emit_atom(r"\b", true),
            'B' => self.emit_atom(r"\B", true),
            'G' => self.emit_atom(r"\G", true),
            'R' => self.emit_atom(&format!(r"(?>\r\n|[{LINE_ENDS}])"), false),
            'X' => return Err(PatternError::Unsupported("\\X (extended grapheme clusters)".into())),
            'N' => return Err(PatternError::Unsupported("\\N{...} named characters".into())),
            'p' | 'P' => {
                let s = self.property_escape(e == 'P')?;
                self.emit_atom(&s, false);
            }
            'k' => {
                let name = self.group_name('<')?;
                let Some(&n) = self.names.get(&name) else {
                    return syntax(U_REGEX_INVALID_CAPTURE_GROUP_NAME, format!("unknown capture group name {name:?}"));
                };
                self.emit_atom(&format!(r"(?:\{n})"), false);
            }
            '1'..='9' => {
                let mut n = e as usize - '0' as usize;
                while n < self.groups {
                    match self.peek_raw(0) {
                        Some(d @ '0'..='9') => {
                            n = n * 10 + (d as usize - '0' as usize);
                            self.pos += 1;
                        }
                        _ => break,
                    }
                }
                self.backrefs.push(n);
                self.emit_atom(&format!(r"(?:\{n})"), false);
            }
            c if c.is_ascii_alphabetic() => {
                if let Some(s) = class_escape(c) {
                    self.emit_atom(&s, false);
                } else if self.strict {
                    return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, format!("unknown escape \\{c}"));
                } else {
                    self.emit_atom(&literal(c), false);
                }
            }
            c => self.emit_atom(&literal(c), false),
        }
        Ok(())
    }

    fn property_escape(&mut self, negated: bool) -> Result<String, PatternError> {
        if self.peek_raw(0) != Some('{') {
            return syntax(U_REGEX_PROPERTY_SYNTAX, "\\p must be followed by {name}");
        }
        let start = self.pos + 1;
        let Some(len) = self.chars[start..].iter().position(|c| *c == '}') else {
            return syntax(U_REGEX_PROPERTY_SYNTAX, "unterminated \\p{...}");
        };
        let name: String = self.chars[start..start + len].iter().collect();
        self.pos = start + len + 1;
        property(&name, negated)
    }

    fn group_name(&mut self, open: char) -> Result<String, PatternError> {
        if self.peek_raw(0) != Some(open) {
            return syntax(U_REGEX_INVALID_CAPTURE_GROUP_NAME, "expected a capture group name");
        }
        self.pos += 1;
        let mut name = String::new();
        loop {
            match self.peek_raw(0) {
                Some('>') if !name.is_empty() => {
                    self.pos += 1;
                    return Ok(name);
                }
                Some(c) if c.is_ascii_alphabetic() || (c.is_ascii_digit() && !name.is_empty()) => {
                    name.push(c);
                    self.pos += 1;
                }
                _ => return syntax(U_REGEX_INVALID_CAPTURE_GROUP_NAME, "invalid capture group name"),
            }
        }
    }

    fn push_group(&mut self, open: &str, zero_width: bool) {
        let start = self.out.len();
        self.stack.push(Frame { flags: self.flags, start, zero_width });
        self.out.push_str(open);
        self.atom = None;
    }

    fn open_group(&mut self) -> Result<(), PatternError> {
        if self.peek_raw(0) != Some('?') {
            self.groups += 1;
            self.push_group("(", false);
            return Ok(());
        }
        self.pos += 1;
        match self.peek_raw(0) {
            Some(':') => {
                self.pos += 1;
                self.push_group("(?:", false);
            }
            Some('>') => {
                self.pos += 1;
                self.push_group("(?>", false);
            }
            Some(c @ ('=' | '!')) => {
                self.pos += 1;
                self.push_group(&format!("(?{c}"), true);
            }
            Some('<') if matches!(self.peek_raw(1), Some('=' | '!')) => {
                let c = self.peek_raw(1).expect("lookbehind");
                self.pos += 2;
                self.push_group(&format!("(?<{c}"), true);
            }
            Some('<') => {
                let name = self.group_name('<')?;
                self.groups += 1;
                if self.names.insert(name.clone(), self.groups).is_some() {
                    return syntax(U_REGEX_INVALID_CAPTURE_GROUP_NAME, format!("duplicate capture group name {name:?}"));
                }
                self.push_group("(", false);
            }
            Some('#') => {
                let Some(len) = self.chars[self.pos..].iter().position(|c| *c == ')') else {
                    return syntax(U_REGEX_MISMATCHED_PAREN, "unterminated (?# comment");
                };
                self.pos += len + 1;
            }
            _ => self.flag_group()?,
        }
        Ok(())
    }

    fn flag_group(&mut self) -> Result<(), PatternError> {
        let mut flags = self.flags;
        let mut case: Option<bool> = None;
        let mut on = true;
        loop {
            let Some(c) = self.peek_raw(0) else {
                return syntax(U_REGEX_MISMATCHED_PAREN, "unterminated flag group");
            };
            self.pos += 1;
            match c {
                'i' => case = Some(on),
                'm' => flags.m = on,
                's' => flags.s = on,
                'x' => flags.x = on,
                'w' => {}
                '-' if on => on = false,
                ':' | ')' => {
                    let spec = match case {
                        Some(true) => "i",
                        Some(false) => "-i",
                        None => "",
                    };
                    if c == ':' {
                        self.push_group(&format!("(?{spec}:"), false);
                    } else {
                        if !spec.is_empty() {
                            self.out.push_str(&format!("(?{spec})"));
                        }
                        self.atom = None;
                    }
                    self.flags = flags;
                    return Ok(());
                }
                _ => return syntax(U_REGEX_INVALID_FLAG, format!("unknown flag {c:?} in (?...)")),
            }
        }
    }

    fn quantifier(&mut self, q: &str, min: u32) -> Result<(), PatternError> {
        let Some(atom) = self.atom.take() else {
            return syntax(U_REGEX_RULE_SYNTAX, format!("quantifier {q} has nothing to repeat"));
        };
        let mode = match self.peek()? {
            Tok::Char(c @ ('?' | '+'), false) => {
                self.next()?;
                Some(c)
            }
            _ => None,
        };
        if !atom.zero_width {
            self.out.push_str(q);
            self.out.extend(mode);
        } else if min == 0 {
            let inner = self.out.split_off(atom.start);
            let wrapped = if mode == Some('?') { format!("(?:|{inner})") } else { format!("(?:{inner}|)") };
            self.out.push_str(&wrapped);
        }
        Ok(())
    }

    fn number(&mut self) -> Result<Option<u32>, PatternError> {
        let mut v: Option<u64> = None;
        while let Tok::Char(c @ '0'..='9', false) = self.peek()? {
            self.next()?;
            let n = v.unwrap_or(0) * 10 + (c as u64 - '0' as u64);
            if n > i32::MAX as u64 {
                return syntax(U_REGEX_NUMBER_TOO_BIG, "interval bound is too big");
            }
            v = Some(n);
        }
        Ok(v.map(|n| n as u32))
    }

    fn interval(&mut self) -> Result<(String, u32), PatternError> {
        let Some(lo) = self.number()? else {
            return syntax(U_REGEX_BAD_INTERVAL, "malformed {n,m} interval");
        };
        let q = match self.next()? {
            Tok::Char('}', false) => format!("{{{lo}}}"),
            Tok::Char(',', false) => {
                let hi = self.number()?;
                if self.next()? != Tok::Char('}', false) {
                    return syntax(U_REGEX_BAD_INTERVAL, "malformed {n,m} interval");
                }
                match hi {
                    Some(hi) if hi < lo => return syntax(U_REGEX_MAX_LT_MIN, "interval maximum is less than its minimum"),
                    Some(hi) => format!("{{{lo},{hi}}}"),
                    None => format!("{{{lo},}}"),
                }
            }
            _ => return syntax(U_REGEX_BAD_INTERVAL, "malformed {n,m} interval"),
        };
        Ok((q, lo))
    }

    fn posix_set(&mut self) -> Result<Option<String>, PatternError> {
        let rest = &self.chars[self.pos..];
        if rest.first() != Some(&':') {
            return Ok(None);
        }
        let Some(end) = rest.windows(2).position(|w| w == [':', ']']) else { return Ok(None) };
        let inner: String = rest[1..end].iter().collect();
        let (negated, name) = match inner.strip_prefix('^') {
            Some(n) => (true, n.to_string()),
            None => (false, inner),
        };
        if name.is_empty() || name.contains(['[', ']', ':', '\\']) {
            return Ok(None);
        }
        self.pos += end + 2;
        property(&name, negated).map(Some)
    }

    fn set(&mut self) -> Result<String, PatternError> {
        if let Some(s) = self.posix_set()? {
            return Ok(s);
        }
        let mut negated = false;
        if self.peek()? == Tok::Char('^', false) {
            self.next()?;
            negated = true;
        }
        let mut items: Vec<String> = Vec::new();
        let mut expr: Option<(String, &'static str)> = None;
        let mut state = SetState::Open;
        loop {
            let tok = self.next()?;
            match tok {
                Tok::End => return syntax(U_REGEX_MISSING_CLOSE_BRACKET, "missing closing ] of a set"),
                Tok::Char(']', false) if state == SetState::Open => {
                    items.push(literal(']'));
                    state = SetState::Lit(']');
                }
                Tok::Char(']', false) => {
                    if state == SetState::Op {
                        return syntax(U_REGEX_RULE_SYNTAX, "set operator without a right operand");
                    }
                    let current = format!("[{}]", items.concat());
                    let body = match expr {
                        Some((left, op)) => format!("{left}{op}{current}"),
                        None => items.concat(),
                    };
                    return Ok(format!("[{}{body}]", if negated { "^" } else { "" }));
                }
                Tok::Char('[', false) => {
                    let s = self.set()?;
                    items.push(s);
                    state = SetState::Set;
                }
                Tok::Char(c @ ('-' | '&'), false) => {
                    let op = if c == '-' { "--" } else { "&&" };
                    let next = self.peek()?;
                    let doubled = next == Tok::Char(c, false);
                    match state {
                        SetState::Open | SetState::Start if doubled => {
                            return syntax(U_REGEX_RULE_SYNTAX, format!("set begins with {op}"));
                        }
                        SetState::Lit(_) | SetState::Set | SetState::Range if doubled => {
                            self.next()?;
                            let current = format!("[{}]", items.concat());
                            items.clear();
                            expr = Some(match expr.take() {
                                Some((left, prev)) => (format!("[{left}{prev}{current}]"), op),
                                None => (current, op),
                            });
                            state = SetState::Op;
                        }
                        SetState::Set if next == Tok::Char('[', false) => {
                            self.next()?;
                            let right = self.set()?;
                            let left = items.pop().expect("set operand");
                            items.push(format!("[{left}{op}{right}]"));
                            state = SetState::Set;
                        }
                        SetState::Lit(from) if c == '-' && !matches!(next, Tok::Char('[' | ']', false)) => {
                            let to = match self.next()? {
                                Tok::Char(to, _) => to,
                                Tok::Escape(e) => {
                                    if class_escape(e).is_some() || matches!(e, 'p' | 'P' | 'N') {
                                        return syntax(U_REGEX_RULE_SYNTAX, format!("\\{e} cannot end a range"));
                                    }
                                    self.set_literal_escape(e)?
                                }
                                Tok::End => return syntax(U_REGEX_MISSING_CLOSE_BRACKET, "missing closing ] of a set"),
                            };
                            if to < from {
                                return syntax(U_REGEX_INVALID_RANGE, format!("invalid range {from}-{to}"));
                            }
                            items.pop();
                            items.push(format!("{}-{}", literal(from), literal(to)));
                            state = SetState::Range;
                        }
                        _ => {
                            items.push(literal(c));
                            state = SetState::Lit(c);
                        }
                    }
                }
                Tok::Escape(e) => match e {
                    'p' | 'P' => {
                        let s = self.property_escape(e == 'P')?;
                        items.push(s);
                        state = SetState::Set;
                    }
                    'N' => return Err(PatternError::Unsupported("\\N{...} named characters".into())),
                    _ => {
                        if let Some(s) = class_escape(e) {
                            items.push(s);
                            state = SetState::Range;
                        } else {
                            let c = self.set_literal_escape(e)?;
                            items.push(literal(c));
                            state = SetState::Lit(c);
                        }
                    }
                },
                Tok::Char(c, _) => {
                    items.push(literal(c));
                    state = SetState::Lit(c);
                }
            }
            if state == SetState::Open {
                state = SetState::Start;
            }
        }
    }

    fn set_literal_escape(&self, e: char) -> Result<char, PatternError> {
        if self.strict && e.is_ascii_alphabetic() {
            return syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, format!("unknown escape \\{e} in a set"));
        }
        Ok(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn re(p: &str) -> fancy_regex::Regex {
        compile(p, &Options::default()).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    fn re_with(p: &str, o: Options) -> fancy_regex::Regex {
        compile(p, &o).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    fn find(r: &fancy_regex::Regex, s: &str) -> Option<String> {
        r.find(s).expect("match").map(|m| m.as_str().to_string())
    }

    fn all(r: &fancy_regex::Regex, s: &str) -> Vec<String> {
        r.find_iter(s).map(|m| m.expect("match").as_str().to_string()).collect()
    }

    fn err(p: &str) -> i32 {
        match translate(p, &Options::default()) {
            Err(PatternError::Syntax(code, _)) => code,
            other => panic!("{p}: expected a syntax error, got {other:?}"),
        }
    }

    #[test]
    fn quotes_literal_runs() {
        let r = re(r"\Q[%\E(.*?)\Q%]\E");
        assert_eq!(find(&r, "a [% x.y %] b").as_deref(), Some("[% x.y %]"));
        assert_eq!(find(&re(r"a\Q*+\E"), "a*+").as_deref(), Some("a*+"));
        assert_eq!(find(&re(r"\Qab\E+"), "abbb").as_deref(), Some("abbb"));
        assert_eq!(find(&re(r"\Q(unterminated"), "x(unterminated").as_deref(), Some("(unterminated"));
        assert_eq!(find(&re(r"[\Q]-\E]+"), "a-]-b").as_deref(), Some("-]-"));
        assert_eq!(find(&re_with(r"\Q a b \E", Options { comments: true, ..Default::default() }), "x a b y").as_deref(), Some(" a b "));
    }

    #[test]
    fn dungeon_raid_template_pattern() {
        let p = r"(?m)(?:(\Q[%\E)(?:\s+)?(.*?)(?:(?:\s+)?\Q|\E(?:\s+)?(.*?))?(?:\s+)?\Q%]\E|(\Q[[\E)(?:\s+)?(.*?)(?:(?:\s+)?\Q|\E(?:\s+)?(.*?))?(?:\s+)?\Q]]\E)";
        let r = re(p);
        assert_eq!(r.captures_len(), 7);
        let c = r.captures("x [% name | upper %] y").expect("ok").expect("match");
        assert_eq!(c.get(2).map(|m| m.as_str()), Some("name"));
        assert_eq!(c.get(3).map(|m| m.as_str()), Some("upper"));
        let c = r.captures("[[ link ]]").expect("ok").expect("match");
        assert_eq!(c.get(4).map(|m| m.as_str()), Some("[["));
        assert_eq!(c.get(5).map(|m| m.as_str()), Some("link"));
        assert!(r.captures("[% a\r b %]").expect("ok").is_none());
    }

    #[test]
    fn dot_and_anchors_follow_icu_line_terminators() {
        assert_eq!(find(&re("a.c"), "a\rc"), None);
        assert_eq!(find(&re("a.c"), "a\u{2028}c"), None);
        assert_eq!(find(&re("(?s)a.c"), "a\rc").as_deref(), Some("a\rc"));
        assert_eq!(find(&re_with("a.c", Options { unix_lines: true, ..Default::default() }), "a\rc").as_deref(), Some("a\rc"));
        assert_eq!(find(&re("abc$"), "abc\n").as_deref(), Some("abc"));
        assert_eq!(find(&re("abc$"), "abc\r\n").as_deref(), Some("abc"));
        assert_eq!(find(&re("abc$"), "abc\nx"), None);
        assert_eq!(find(&re(r"abc\Z"), "abc\u{2029}").as_deref(), Some("abc"));
        assert_eq!(all(&re("(?m)^\\w+$"), "one\r\ntwo\u{2028}three"), vec!["one", "two", "three"]);
        assert_eq!(all(&re("(?m)^"), "a\n").len(), 1);
        assert_eq!(find(&re("^b"), "a\nb"), None);
    }

    #[test]
    fn possessive_and_atomic() {
        assert_eq!(find(&re("a*+a"), "aaaa"), None);
        assert_eq!(find(&re("a++b"), "aaab").as_deref(), Some("aaab"));
        assert_eq!(find(&re("x{1,3}+x"), "xxx"), None);
        assert_eq!(find(&re("(?>a|ab)c"), "abc"), None);
        assert_eq!(find(&re("a{2,}?"), "aaaa").as_deref(), Some("aa"));
    }

    #[test]
    fn escapes() {
        assert_eq!(find(&re(r"\x{1F600}\x41é\U0001F601"), "\u{1F600}A\u{e9}\u{1F601}").as_deref(), Some("\u{1F600}A\u{e9}\u{1F601}"));
        assert_eq!(find(&re(r"\x2a+"), "**").as_deref(), Some("**"));
        assert_eq!(find(&re(r"😀"), "\u{1F600}").as_deref(), Some("\u{1F600}"));
        assert_eq!(find(&re(r"\0101\012"), "A\n").as_deref(), Some("A\n"));
        assert_eq!(find(&re(r"\cA\e\a"), "\u{1}\u{1b}\u{7}").as_deref(), Some("\u{1}\u{1b}\u{7}"));
        assert_eq!(find(&re(r"\h+"), "a \t\u{a0}b").as_deref(), Some(" \t\u{a0}"));
        assert_eq!(find(&re(r"\v"), "a\u{85}").as_deref(), Some("\u{85}"));
        assert_eq!(all(&re(r"\R"), "a\r\nb\nc\rd"), vec!["\r\n", "\n", "\r"]);
        assert_eq!(find(&re(r"\y\#"), "y#").as_deref(), Some("y#"));
        assert!(matches!(translate(r"\y", &Options { error_on_unknown_escapes: true, ..Default::default() }), Err(PatternError::Syntax(U_REGEX_BAD_ESCAPE_SEQUENCE, _))));
        assert_eq!(err(r"\u12"), U_REGEX_BAD_ESCAPE_SEQUENCE);
        assert_eq!(err(r"\0"), U_REGEX_BAD_ESCAPE_SEQUENCE);
        assert!(matches!(translate(r"\N{LATIN SMALL LETTER A}", &Options::default()), Err(PatternError::Unsupported(_))));
    }

    #[test]
    fn sets() {
        assert_eq!(all(&re(r"[[a-z]--[aeiou]]+"), "hello world"), vec!["h", "ll", "w", "rld"]);
        assert_eq!(all(&re(r"[\p{L}&&\p{Lu}]+"), "abCDe"), vec!["CD"]);
        assert_eq!(all(&re(r"[[a-z]-[aeiou]]+"), "hello"), vec!["h", "ll"]);
        assert_eq!(all(&re(r"[[a-z]&[a-c]x]+"), "abxyz"), vec!["abx"]);
        assert_eq!(all(&re(r"[a[b]-[b]]+"), "ab"), vec!["a"]);
        assert_eq!(all(&re(r"[^[a-z]--[aeiou]]+"), "hello"), vec!["e", "o"]);
        assert_eq!(all(&re(r"[]a]+"), "]a]"), vec!["]a]"]);
        assert_eq!(all(&re(r"[a-]+"), "a-a"), vec!["a-a"]);
        assert_eq!(all(&re(r"[-a]+"), "a-"), vec!["a-"]);
        assert_eq!(all(&re(r"[a&b]+"), "a&b"), vec!["a&b"]);
        assert_eq!(all(&re(r"[~~]+"), "~~"), vec!["~~"]);
        assert_eq!(all(&re(r"[\x41-\x43]+"), "ABCD"), vec!["ABC"]);
        assert_eq!(all(&re(r"[a-\x{63}]+"), "abcd"), vec!["abc"]);
        assert_eq!(all(&re(r"[\b]"), "b"), vec!["b"]);
        assert_eq!(all(&re(r"[[:alpha:]]+"), "\u{e9}t\u{e9}1"), vec!["\u{e9}t\u{e9}"]);
        assert_eq!(all(&re(r"[:^alpha:]+"), "ab12cd"), vec!["12"]);
        assert_eq!(all(&re(r"[\p{xdigit}]+"), "fg09"), vec!["f", "09"]);
        assert_eq!(all(&re(r"\p{blank}+"), "a \tb"), vec![" \t"]);
        assert_eq!(all(&re(r"\P{alnum}+"), "a1-+b"), vec!["-+"]);
        assert_eq!(all(&re(r"[\p{graph}]+"), "a b"), vec!["a", "b"]);
        assert_eq!(all(&re(r"\p{IsL}+"), "ab1"), vec!["ab"]);
        assert_eq!(all(&re(r"[\d\h]+"), "1 2x"), vec!["1 2"]);
        assert_eq!(all(&re_with(r"[a b]+", Options { comments: true, ..Default::default() }), "ab a"), vec!["ab", "a"]);
        assert_eq!(err("[a"), U_REGEX_MISSING_CLOSE_BRACKET);
        assert_eq!(err("[z-a]"), U_REGEX_INVALID_RANGE);
        assert_eq!(err("[--a]"), U_REGEX_RULE_SYNTAX);
        assert_eq!(err("[a&&]"), U_REGEX_RULE_SYNTAX);
        assert_eq!(err(r"[a-\d]"), U_REGEX_RULE_SYNTAX);
        assert!(matches!(translate(r"\p{InBasicLatin}", &Options::default()), Err(PatternError::Unsupported(_))));
    }

    #[test]
    fn groups_flags_and_backrefs() {
        assert_eq!(find(&re(r"(?<word>\w+) \k<word>"), "say hello hello").as_deref(), Some("hello hello"));
        assert_eq!(find(&re(r"(a)(?<n>b)\1\2"), "abab").as_deref(), Some("abab"));
        let r = re(r"(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)\11");
        assert_eq!(find(&r, "abcdefghijkk").as_deref(), Some("abcdefghijkk"));
        assert_eq!(find(&re(r"(a)\10"), "aa0").as_deref(), Some("aa0"));
        assert_eq!(find(&re(r"a(?# a comment )b"), "ab").as_deref(), Some("ab"));
        assert_eq!(find(&re(r"(?i)hello"), "HeLLo").as_deref(), Some("HeLLo"));
        assert_eq!(find(&re(r"(?i:a)b"), "AB"), None);
        assert_eq!(find(&re(r"(?x) a b # comment"), "ab").as_deref(), Some("ab"));
        assert_eq!(find(&re(r"(?x: a b )c d"), "abc d").as_deref(), Some("abc d"));
        assert_eq!(find(&re(r"a(?=b)"), "ab").as_deref(), Some("a"));
        assert_eq!(find(&re(r"(?<=a)b"), "ab").as_deref(), Some("b"));
        assert_eq!(find(&re(r"(?<!a)b"), "ab"), None);
        assert_eq!(find(&re(r"x(?=y)?"), "xz").as_deref(), Some("x"));
        assert_eq!(find(&re(r"a$?b"), "ab").as_deref(), Some("ab"));
        assert_eq!(re(r"(a)(?:b)(?<c>d)(?=e)").captures_len(), 3);
        assert_eq!(find(&re_with(r"a.b", Options { literal: true, ..Default::default() }), "axb a.b").as_deref(), Some("a.b"));
        assert_eq!(find(&re_with(r"ab", Options { case_insensitive: true, ..Default::default() }), "AB").as_deref(), Some("AB"));
        assert_eq!(err("(a"), U_REGEX_MISMATCHED_PAREN);
        assert_eq!(err("a)"), U_REGEX_MISMATCHED_PAREN);
        assert_eq!(err(r"(a)\2"), U_REGEX_INVALID_BACK_REF);
        assert_eq!(err(r"\k<x>(?<x>a)"), U_REGEX_INVALID_CAPTURE_GROUP_NAME);
        assert_eq!(err(r"(?<x>a)(?<x>b)"), U_REGEX_INVALID_CAPTURE_GROUP_NAME);
        assert_eq!(err("(?q)"), U_REGEX_INVALID_FLAG);
        assert_eq!(err("*a"), U_REGEX_RULE_SYNTAX);
        assert_eq!(err("a**"), U_REGEX_RULE_SYNTAX);
        assert_eq!(err("a{2"), U_REGEX_BAD_INTERVAL);
        assert_eq!(err("a{,2}"), U_REGEX_BAD_INTERVAL);
        assert_eq!(err("a{3,2}"), U_REGEX_MAX_LT_MIN);
    }
}

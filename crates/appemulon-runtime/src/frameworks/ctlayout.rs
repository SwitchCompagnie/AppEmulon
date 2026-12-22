use crate::foundation::number::number_of;
use crate::foundation::string::get_or_constant;
use crate::frameworks::{cg, coretext};
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::uikit::geometry::{Affine, Point, Rect, Size};
use crate::{GuestStruct, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ParaStyle {
    alignment: u8,
    line_break: u8,
    first_indent: f32,
    head_indent: f32,
    tail_indent: f32,
    line_height_multiple: f32,
    max_line_height: f32,
    min_line_height: f32,
    line_spacing: f32,
    para_spacing: f32,
    para_spacing_before: f32,
    max_line_spacing: f32,
    min_line_spacing: f32,
    line_spacing_adjustment: f32,
}

impl Default for ParaStyle {
    fn default() -> Self {
        ParaStyle {
            alignment: 4,
            line_break: 0,
            first_indent: 0.0,
            head_indent: 0.0,
            tail_indent: 0.0,
            line_height_multiple: 0.0,
            max_line_height: 0.0,
            min_line_height: 0.0,
            line_spacing: 0.0,
            para_spacing: 0.0,
            para_spacing_before: 0.0,
            max_line_spacing: f32::MAX,
            min_line_spacing: 0.0,
            line_spacing_adjustment: 0.0,
        }
    }
}

fn paragraph_style_create(m: &mut Machine) {
    let (settings, count): (GuestPtr, u32) = m.args();
    let mut st = ParaStyle::default();
    for i in 0..count {
        let base = settings + i * 12;
        let spec = m.mem().read_u32(base);
        let size = m.mem().read_u32(base + 4);
        let value = m.mem().read_u32(base + 8);
        if value == 0 {
            continue;
        }
        let f = |m: &Machine| m.mem().read_f32(value);
        match spec {
            0 => st.alignment = m.mem().read_u8(value),
            1 => st.first_indent = f(m),
            2 => st.head_indent = f(m),
            3 => st.tail_indent = f(m),
            4 | 5 => {}
            6 => st.line_break = m.mem().read_u8(value),
            7 => st.line_height_multiple = f(m),
            8 => st.max_line_height = f(m),
            9 => st.min_line_height = f(m),
            10 => st.line_spacing = f(m),
            11 => st.para_spacing = f(m),
            12 => st.para_spacing_before = f(m),
            13 => {
                let dir = m.mem().read_u8(value) as i8;
                if dir == 1 {
                    m.crash("CTParagraphStyleCreate: right-to-left base writing direction is not implemented");
                }
            }
            14 => st.max_line_spacing = f(m),
            15 => st.min_line_spacing = f(m),
            16 => st.line_spacing_adjustment = f(m),
            other => m.crash(&format!("CTParagraphStyleCreate: specifier {other} (value size {size}) is not implemented")),
        }
    }
    let cls = objc::class_named(m, "CTParagraphStyle");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, st);
    m.ret_u32(o);
}

struct Glyph {
    index: usize,
    units: usize,
    ch: char,
    glyph: u16,
    advance: f32,
    rise: f32,
    size: f32,
    font: Rc<Vec<u8>>,
    ascent: f32,
    descent: f32,
    leading: f32,
    attrs: Id,
    style: ParaStyle,
}

#[derive(Clone)]
struct Look {
    font: Rc<Vec<u8>>,
    size: f32,
    kern: f32,
    script: i32,
    style: ParaStyle,
}

fn attr(m: &mut Machine, dict: Id, key: &str) -> Id {
    if dict == NIL {
        return NIL;
    }
    let k = get_or_constant(m, key);
    msg(m, dict, "objectForKey:", &[k])
}

fn attr_f32(m: &mut Machine, dict: Id, key: &str) -> f32 {
    let v = attr(m, dict, key);
    number_of(m, v).map(|n| n.as_f64() as f32).unwrap_or(0.0)
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2029}' | '\u{2028}' | '\u{85}')
}

fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

fn look_of(m: &mut Machine, dict: Id) -> Look {
    let font = attr(m, dict, "NSFont");
    let (bytes, size) = coretext::font_of(m, font);
    let kern = attr_f32(m, dict, "NSKern");
    let script = attr_f32(m, dict, "NSSuperScript") as i32;
    let ps = attr(m, dict, "NSParagraphStyle");
    let style = if ps == NIL { ParaStyle::default() } else { m.objc.host::<ParaStyle>(ps).copied().unwrap_or_default() };
    if attr(m, dict, "CTRunDelegate") != NIL {
        m.crash("CoreText: kCTRunDelegateAttributeName is not implemented");
    }
    if attr_f32(m, dict, "CTVerticalForms") != 0.0 {
        m.crash("CoreText: kCTVerticalFormsAttributeName is not implemented");
    }
    Look { font: bytes, size, kern, script, style }
}

type LookMetrics = (f32, f32, f32, f32, f32);

fn shape(m: &mut Machine, string: Id, start: usize, len: usize) -> (Vec<Glyph>, usize) {
    let Some((text, attrs)) = crate::foundation::attributed::contents(m, string) else {
        let cls = m.objc.class_name(objc::isa(m, string)).to_string();
        m.crash(&format!("CoreText: a {cls} was given where an attributed string is required"));
    };
    let end = if len == 0 { text.len() } else { (start + len).min(text.len()) };
    let mut out = Vec::new();
    let mut i = start.min(text.len());
    let mut looks: HashMap<Id, Look> = HashMap::new();
    let mut glyph_cache: HashMap<(usize, char), (u16, f32)> = HashMap::new();
    let mut metric_cache: HashMap<(usize, u32), LookMetrics> = HashMap::new();
    while i < end {
        let (ch, units) = match char::decode_utf16(text[i..].iter().copied()).next() {
            Some(Ok(c)) => (c, c.len_utf16()),
            _ => ('\u{fffd}', 1),
        };
        if ch == '\t' {
            m.crash("CoreText layout of tab characters is not implemented");
        }
        if is_rtl(ch) {
            m.crash(&format!("CoreText layout of right-to-left text (U+{:04X}) is not implemented", ch as u32));
        }
        let dict = attrs.get(i).copied().unwrap_or(NIL);
        let look = match looks.get(&dict) {
            Some(l) => l.clone(),
            None => {
                let l = look_of(m, dict);
                looks.insert(dict, l.clone());
                l
            }
        };
        let fkey = Rc::as_ptr(&look.font) as usize;
        let newline = is_newline(ch);
        let shaped = if newline { ' ' } else { ch };
        let (glyph, adv_units) = *glyph_cache.entry((fkey, shaped)).or_insert_with(|| match ttf_parser::Face::parse(&look.font, 0) {
            Ok(face) => {
                let g = face.glyph_index(shaped).unwrap_or(ttf_parser::GlyphId(0));
                let a = face.glyph_hor_advance(g).unwrap_or(0) as f32 / face.units_per_em().max(1) as f32;
                (g.0, a)
            }
            Err(_) => (0, 0.5),
        });
        let (ascent, descent, leading, sup, sub) = *metric_cache.entry((fkey, look.size.to_bits())).or_insert_with(|| {
            let (a, d, l) = coretext::metrics(&look.font, look.size);
            let (sup, sub) = match ttf_parser::Face::parse(&look.font, 0) {
                Ok(face) => {
                    let s = look.size / face.units_per_em().max(1) as f32;
                    (face.superscript_metrics().map(|x| x.y_offset as f32 * s).unwrap_or(0.0), face.subscript_metrics().map(|x| -(x.y_offset as f32) * s).unwrap_or(0.0))
                }
                Err(_) => (0.0, 0.0),
            };
            (a, d, l, sup, sub)
        });
        let rise = match look.script {
            n if n > 0 => sup * n as f32,
            n if n < 0 => sub * (-n) as f32,
            _ => 0.0,
        };
        let advance = if newline { 0.0 } else { adv_units * look.size + look.kern };
        out.push(Glyph { index: i, units, ch, glyph, advance, rise, size: look.size, font: look.font, ascent, descent, leading, attrs: dict, style: look.style });
        i += units;
    }
    (out, end)
}

struct Laid {
    glyphs: Vec<usize>,
    start: usize,
    end: usize,
    width: f32,
    ascent: f32,
    descent: f32,
    leading: f32,
    paragraph_end: bool,
    paragraph_start: bool,
}

fn break_lines(glyphs: &[Glyph], width: f32, mode: Option<u8>) -> Vec<Laid> {
    let mut lines = Vec::new();
    let mut i = 0;
    let mut paragraph_start = true;
    while i < glyphs.len() {
        let style = glyphs[i].style;
        let wrap = mode.unwrap_or(style.line_break);
        let avail = if mode.is_some() {
            width
        } else {
            let indent = if paragraph_start { style.first_indent } else { style.head_indent };
            let tail = if style.tail_indent > 0.0 { width - style.tail_indent } else { width + style.tail_indent };
            (tail - indent).max(0.0)
        };
        let mut x = 0.0;
        let mut j = i;
        let mut last_break: Option<usize> = None;
        let mut paragraph_end = false;
        while j < glyphs.len() {
            let g = &glyphs[j];
            if is_newline(g.ch) {
                j += 1;
                paragraph_end = g.ch != '\u{2028}';
                break;
            }
            if g.ch != ' ' && x + g.advance > avail && j > i && wrap != 2 {
                if wrap != 1 {
                    if let Some(b) = last_break {
                        j = b;
                    }
                }
                break;
            }
            x += g.advance;
            j += 1;
            if g.ch == ' ' || g.ch == '-' {
                last_break = Some(j);
            }
        }
        if wrap == 2 && j < glyphs.len() && !paragraph_end {
            while j < glyphs.len() && !is_newline(glyphs[j].ch) {
                j += 1;
            }
            if j < glyphs.len() {
                j += 1;
                paragraph_end = true;
            }
        }
        let content: Vec<usize> = (i..j).filter(|k| !is_newline(glyphs[*k].ch)).collect();
        let mut visible = content.len();
        while visible > 0 && glyphs[content[visible - 1]].ch == ' ' {
            visible -= 1;
        }
        let w: f32 = content[..visible].iter().map(|k| glyphs[*k].advance).sum();
        let pick = if content.is_empty() { vec![i.min(glyphs.len() - 1)] } else { content.clone() };
        let ascent = pick.iter().map(|k| glyphs[*k].ascent).fold(0.0, f32::max);
        let descent = pick.iter().map(|k| glyphs[*k].descent).fold(0.0, f32::max);
        let leading = pick.iter().map(|k| glyphs[*k].leading).fold(0.0, f32::max);
        let start = glyphs[i].index;
        let end = if j < glyphs.len() { glyphs[j].index } else { glyphs[glyphs.len() - 1].index + glyphs[glyphs.len() - 1].units };
        lines.push(Laid { glyphs: content, start, end, width: w, ascent, descent, leading, paragraph_end, paragraph_start });
        paragraph_start = paragraph_end;
        i = j;
    }
    lines
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct G {
    id: u16,
    x: f32,
    y: f32,
    adv: f32,
    idx: usize,
    units: usize,
    ws: bool,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Paint {
    color: Option<[f32; 4]>,
    underline: i32,
    underline_color: Option<[f32; 4]>,
    stroke: f32,
    stroke_color: Option<[f32; 4]>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Run {
    attrs: Id,
    font: Rc<Vec<u8>>,
    size: f32,
    paint: Paint,
    ascent: f32,
    descent: f32,
    leading: f32,
    g: Vec<G>,
}

impl Run {
    fn range(&self) -> (usize, usize) {
        let s = self.g.iter().map(|g| g.idx).min().unwrap_or(0);
        let e = self.g.iter().map(|g| g.idx + g.units).max().unwrap_or(s);
        (s, e - s)
    }
    fn width(&self, r: std::ops::Range<usize>) -> f32 {
        self.g[r].iter().map(|g| g.adv).sum()
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CtLine {
    runs: Vec<Run>,
    ascent: f32,
    descent: f32,
    leading: f32,
    start: usize,
    len: usize,
    run_array: Id,
}

impl CtLine {
    fn width(&self) -> f32 {
        self.runs.iter().map(|r| r.width(0..r.g.len())).sum()
    }
    fn trailing(&self) -> f32 {
        let mut w = 0.0;
        for g in self.runs.iter().rev().flat_map(|r| r.g.iter().rev()) {
            if !g.ws {
                break;
            }
            w += g.adv;
        }
        w
    }
    fn glyphs(&self) -> impl Iterator<Item = &G> {
        self.runs.iter().flat_map(|r| r.g.iter())
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CtRun {
    run: Run,
    bufs: [GuestPtr; 4],
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CtTypesetter {
    string: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CtFrame {
    #[serde(default)]
    path: Id,
    lines: Id,
    origins: Vec<(f32, f32)>,
    rect: Rect,
    start: usize,
    len: usize,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CtFramesetter {
    string: Id,
}

fn color_attr(m: &mut Machine, dict: Id, keys: &[&str]) -> Option<[f32; 4]> {
    for k in keys {
        let c = attr(m, dict, k);
        if c != NIL {
            let v = crate::uikit::color::color_of(m, c);
            return Some([v.r, v.g, v.b, v.a]);
        }
    }
    None
}

fn paint_of(m: &mut Machine, dict: Id) -> Paint {
    let from_ctx = attr(m, dict, "CTForegroundColorFromContext");
    let from_ctx = from_ctx != NIL && number_of(m, from_ctx).map(|n| n.as_f64() != 0.0).unwrap_or(true);
    let color = if from_ctx { None } else { Some(color_attr(m, dict, &["CTForegroundColor", "NSColor"]).unwrap_or([0.0, 0.0, 0.0, 1.0])) };
    let underline = attr_f32(m, dict, "NSUnderline") as i32;
    let underline_color = color_attr(m, dict, &["CTUnderlineColor"]);
    let stroke = attr_f32(m, dict, "NSStrokeWidth");
    let stroke_color = color_attr(m, dict, &["CTStrokeColor", "NSStrokeColor"]);
    Paint { color, underline, underline_color, stroke, stroke_color }
}

fn run_attrs(m: &mut Machine, src: Id) -> Id {
    if src != NIL && attr(m, src, "NSFont") != NIL {
        return objc::retain(m, src);
    }
    let f = coretext::default_font(m);
    let k = get_or_constant(m, "NSFont");
    let d = if src == NIL { crate::foundation::dictionary::new_mutable_dict(m, &[]) } else { msg(m, src, "mutableCopy", &[]) };
    msg(m, d, "setObject:forKey:", &[f, k]);
    d
}

fn new_run(m: &mut Machine, g: &Glyph) -> Run {
    let attrs = run_attrs(m, g.attrs);
    let paint = paint_of(m, g.attrs);
    Run { attrs, font: g.font.clone(), size: g.size, paint, ascent: g.ascent, descent: g.descent, leading: g.leading, g: Vec::new() }
}

fn build_runs(m: &mut Machine, glyphs: &[Glyph], pick: &[usize], extra_per_space: f32) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut srcs: Vec<Id> = Vec::new();
    let mut x = 0.0;
    for &k in pick {
        let g = &glyphs[k];
        let same = match srcs.last() {
            Some(s) => *s == g.attrs || (Rc::ptr_eq(&runs[runs.len() - 1].font, &g.font) && runs[runs.len() - 1].size == g.size && *s != NIL && g.attrs != NIL && crate::foundation::util::obj_equal(m, *s, g.attrs)),
            None => false,
        };
        if !same {
            let r = new_run(m, g);
            runs.push(r);
            srcs.push(g.attrs);
        }
        let space = g.ch == ' ';
        let adv = g.advance + if space { extra_per_space } else { 0.0 };
        let ws = space || is_newline(g.ch);
        let n = runs.len();
        runs[n - 1].g.push(G { id: g.glyph, x, y: g.rise, adv, idx: g.index, units: g.units, ws });
        x += adv;
    }
    runs
}

fn new_line(m: &mut Machine, runs: Vec<Run>, start: usize, len: usize, fallback: (f32, f32, f32)) -> Id {
    let (ascent, descent, leading) = if runs.is_empty() {
        fallback
    } else {
        (runs.iter().map(|r| r.ascent).fold(0.0, f32::max), runs.iter().map(|r| r.descent).fold(0.0, f32::max), runs.iter().map(|r| r.leading).fold(0.0, f32::max))
    };
    let cls = objc::class_named(m, "CTLine");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtLine { runs, ascent, descent, leading, start, len, run_array: NIL });
    o
}

fn retain_runs(m: &mut Machine, runs: &[Run]) {
    for r in runs {
        objc::retain(m, r.attrs);
    }
}

fn reposition(runs: &mut [Run]) {
    let mut x = 0.0;
    for r in runs.iter_mut() {
        for g in r.g.iter_mut() {
            g.x = x;
            x += g.adv;
        }
    }
}

fn line_of(m: &Machine, l: Id) -> &CtLine {
    match m.objc.host::<CtLine>(l) {
        Some(x) => x,
        None => m.crash(&format!("CoreText: {l:#x} is not a CTLine")),
    }
}

fn attributed_length(m: &mut Machine, s: Id) -> usize {
    match crate::foundation::attributed::contents(m, s) {
        Some((t, _)) => t.len(),
        None => {
            let cls = m.objc.class_name(objc::isa(m, s)).to_string();
            m.crash(&format!("CoreText: a {cls} was given where an attributed string is required"))
        }
    }
}

fn line_from_range(m: &mut Machine, string: Id, loc: usize, len: usize) -> Id {
    let (glyphs, end) = shape(m, string, loc, len);
    let pick: Vec<usize> = (0..glyphs.len()).collect();
    let runs = build_runs(m, &glyphs, &pick, 0.0);
    let fallback = if glyphs.is_empty() {
        let (b, s) = coretext::font_of(m, NIL);
        coretext::metrics(&b, s)
    } else {
        (glyphs[0].ascent, glyphs[0].descent, glyphs[0].leading)
    };
    new_line(m, runs, loc, end.saturating_sub(loc), fallback)
}

fn line_create_with_attributed_string(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    attributed_length(m, s);
    let o = line_from_range(m, s, 0, 0);
    m.ret_u32(o);
}

fn typesetter_create(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    if s == NIL {
        m.ret_u32(NIL);
        return;
    }
    attributed_length(m, s);
    let copy = msg(m, s, "copy", &[]);
    let cls = objc::class_named(m, "CTTypesetter");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtTypesetter { string: copy });
    m.ret_u32(o);
}

fn typesetter_string(m: &Machine, t: Id) -> Id {
    match m.objc.host::<CtTypesetter>(t) {
        Some(x) => x.string,
        None => m.crash(&format!("CoreText: {t:#x} is not a CTTypesetter")),
    }
}

fn suggest_break(m: &mut Machine, t: Id, start: i32, width: f64, mode: u8) -> i32 {
    let s = typesetter_string(m, t);
    let n = attributed_length(m, s);
    if start < 0 || start as usize > n {
        m.crash(&format!("CTTypesetterSuggestLineBreak: start index {start} beyond string length {n}"));
    }
    let (glyphs, _) = shape(m, s, start as usize, 0);
    if glyphs.is_empty() {
        return 0;
    }
    let laid = break_lines(&glyphs, width as f32, Some(mode));
    laid.first().map(|l| (l.end - start as usize) as i32).unwrap_or(0)
}

fn typesetter_suggest_line_break(m: &mut Machine) {
    let (t, start, width): (Id, i32, f64) = m.args();
    let r = suggest_break(m, t, start, width, 0);
    m.ret_i32(r);
}

fn typesetter_suggest_line_break_with_offset(m: &mut Machine) {
    let (t, start, width, _offset): (Id, i32, f64, f64) = m.args();
    let r = suggest_break(m, t, start, width, 0);
    m.ret_i32(r);
}

fn typesetter_suggest_cluster_break(m: &mut Machine) {
    let (t, start, width): (Id, i32, f64) = m.args();
    let r = suggest_break(m, t, start, width, 1);
    m.ret_i32(r);
}

fn typesetter_line(m: &mut Machine, t: Id, loc: u32, len: u32) -> Id {
    let s = typesetter_string(m, t);
    let n = attributed_length(m, s);
    if loc as usize + len as usize > n {
        m.crash(&format!("CTTypesetterCreateLine: range {{{loc}, {len}}} beyond string length {n}"));
    }
    line_from_range(m, s, loc as usize, len as usize)
}

fn typesetter_create_line(m: &mut Machine) {
    let (t, loc, len): (Id, u32, u32) = m.args();
    let o = typesetter_line(m, t, loc, len);
    m.ret_u32(o);
}

fn typesetter_create_line_with_offset(m: &mut Machine) {
    let (t, loc, len, _offset): (Id, u32, u32, f64) = m.args();
    let o = typesetter_line(m, t, loc, len);
    m.ret_u32(o);
}

fn line_get_glyph_count(m: &mut Machine) {
    let (l,): (Id,) = m.args();
    let n = line_of(m, l).runs.iter().map(|r| r.g.len()).sum::<usize>();
    m.ret_u32(n as u32);
}

fn new_run_object(m: &mut Machine, run: &Run) -> Id {
    objc::retain(m, run.attrs);
    let cls = objc::class_named(m, "CTRun");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtRun { run: run.clone(), bufs: [0; 4] });
    o
}

fn line_get_glyph_runs(m: &mut Machine) {
    let (l,): (Id,) = m.args();
    let existing = line_of(m, l).run_array;
    if existing != NIL {
        m.ret_u32(existing);
        return;
    }
    let runs = line_of(m, l).runs.clone();
    let mut objs = Vec::new();
    for r in &runs {
        objs.push(new_run_object(m, r));
    }
    let arr = crate::foundation::array::new_array(m, &objs);
    for o in objs {
        objc::release(m, o);
    }
    if let Some(x) = m.objc.host_mut::<CtLine>(l) {
        x.run_array = arr;
    }
    m.ret_u32(arr);
}

fn line_typographic_bounds(m: &mut Machine) {
    let (l, ascent, descent, leading): (Id, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let (w, a, d, le) = {
        let x = line_of(m, l);
        (x.width(), x.ascent, x.descent, x.leading)
    };
    if ascent != 0 {
        m.mem_mut().write_f32(ascent, a);
    }
    if descent != 0 {
        m.mem_mut().write_f32(descent, d);
    }
    if leading != 0 {
        m.mem_mut().write_f32(leading, le);
    }
    m.ret_f64(w as f64);
}

fn line_get_trailing_whitespace_width(m: &mut Machine) {
    let (l,): (Id,) = m.args();
    let w = line_of(m, l).trailing();
    m.ret_f64(w as f64);
}

fn line_get_string_range(m: &mut Machine) {
    let (dest, (l,)): (GuestPtr, (Id,)) = m.args_stret();
    let (s, n) = {
        let x = line_of(m, l);
        (x.start, x.len)
    };
    m.mem_mut().write_u32(dest, s as u32);
    m.mem_mut().write_u32(dest + 4, n as u32);
}

fn line_get_pen_offset_for_flush(m: &mut Machine) {
    let (l, factor, flush_width): (Id, f32, f64) = m.args();
    let visible = {
        let x = line_of(m, l);
        x.width() - x.trailing()
    };
    let f = factor.clamp(0.0, 1.0) as f64;
    let r = ((flush_width - visible as f64) * f).max(0.0);
    m.ret_f64(r);
}

fn line_get_offset_for_string_index(m: &mut Machine) {
    let (l, idx, secondary): (Id, i32, GuestPtr) = m.args();
    let x = {
        let line = line_of(m, l);
        let idx = idx.max(0) as usize;
        if idx <= line.start {
            line.glyphs().next().map(|g| g.x).unwrap_or(0.0)
        } else if idx >= line.start + line.len {
            line.width()
        } else {
            match line.glyphs().find(|g| idx >= g.idx && idx < g.idx + g.units.max(1)) {
                Some(g) => g.x,
                None => line.glyphs().filter(|g| g.idx >= idx).map(|g| g.x).fold(line.width(), f32::min),
            }
        }
    };
    if secondary != 0 {
        m.mem_mut().write_f32(secondary, x);
    }
    m.ret_f64(x as f64);
}

fn line_index_for_position(m: &mut Machine) {
    let (l, x, _y): (Id, f32, f32) = m.args();
    let r = {
        let line = line_of(m, l);
        let mut carets: Vec<(usize, f32)> = line.glyphs().map(|g| (g.idx, g.x)).collect();
        carets.push((line.start + line.len, line.width()));
        carets.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map(|c| c.0 as i32).unwrap_or(-1)
    };
    m.ret_i32(r);
}

fn glyph_bounds<'a>(runs: impl Iterator<Item = (&'a Run, std::ops::Range<usize>)>) -> Option<Rect> {
    let mut total: Option<Rect> = None;
    for (r, range) in runs {
        let Ok(face) = ttf_parser::Face::parse(&r.font, 0) else {
            continue;
        };
        let s = r.size / face.units_per_em().max(1) as f32;
        for g in &r.g[range] {
            if let Some(b) = coretext::glyph_rect(&face, g.id, s) {
                total = coretext::union(total, Rect::new(b.x + g.x, b.y + g.y, b.w, b.h));
            }
        }
    }
    total
}

fn ctx_offset(m: &Machine, c: Id) -> (f32, f32) {
    if c == NIL {
        (0.0, 0.0)
    } else {
        cg::text_position(m, c)
    }
}

fn line_get_image_bounds(m: &mut Machine) {
    let (dest, (l, c)): (GuestPtr, (Id, Id)) = m.args_stret();
    let (ox, oy) = ctx_offset(m, c);
    let b = {
        let line = line_of(m, l);
        glyph_bounds(line.runs.iter().map(|r| (r, 0..r.g.len())))
    };
    let r = match b {
        Some(b) => Rect::new(b.x + ox, b.y + oy, b.w, b.h),
        None => Rect::new(ox, oy, 0.0, 0.0),
    };
    m.ret_struct(dest, r);
}

struct Outline {
    t: Affine,
    subs: Vec<Vec<(f32, f32)>>,
    cur: Vec<(f32, f32)>,
}

impl Outline {
    fn finish(&mut self) {
        if self.cur.len() > 1 {
            let first = self.cur[0];
            if self.cur.last().copied() != Some(first) {
                self.cur.push(first);
            }
            self.subs.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
    fn last(&self) -> (f32, f32) {
        self.cur.last().copied().unwrap_or((0.0, 0.0))
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push(self.t.apply(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.t.apply(x, y);
        self.cur.push(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let s = self.last();
        let c = self.t.apply(x1, y1);
        let p = self.t.apply(x, y);
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let mt = 1.0 - t;
            self.cur.push((mt * mt * s.0 + 2.0 * mt * t * c.0 + t * t * p.0, mt * mt * s.1 + 2.0 * mt * t * c.1 + t * t * p.1));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.last();
        let c1 = self.t.apply(x1, y1);
        let c2 = self.t.apply(x2, y2);
        let p = self.t.apply(x, y);
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let mt = 1.0 - t;
            let a = mt * mt * mt;
            let b = 3.0 * mt * mt * t;
            let c = 3.0 * mt * t * t;
            let d = t * t * t;
            self.cur.push((a * s.0 + b * c1.0 + c * c2.0 + d * p.0, a * s.1 + b * c1.1 + c * c2.1 + d * p.1));
        }
    }
    fn close(&mut self) {
        self.finish();
    }
}

fn stroke_glyphs(m: &mut Machine, c: Id, r: &Run, items: &[(u16, f32, f32)], origin: (f32, f32), color: [f32; 4]) {
    let Ok(face) = ttf_parser::Face::parse(&r.font, 0) else {
        return;
    };
    let tm = cg::text_matrix(m, c);
    let scale = r.size / face.units_per_em().max(1) as f32;
    let mut out = Outline { t: Affine::IDENTITY, subs: Vec::new(), cur: Vec::new() };
    for (g, x, y) in items {
        let mut pen = tm;
        pen.tx = origin.0 + x * tm.a + y * tm.c;
        pen.ty = origin.1 + x * tm.b + y * tm.d;
        out.t = Affine::scale(scale, scale).concat(&pen);
        face.outline_glyph(ttf_parser::GlyphId(*g), &mut out);
        out.finish();
    }
    let p = cg::path_new(m);
    for sub in out.subs {
        cg::path_push_subpath(m, p, sub);
    }
    let width = r.paint.stroke.abs() * r.size / 100.0;
    cg::context_stroke_path_obj(m, c, p, Some(color), width, 0);
    objc::release(m, p);
}

fn draw_run(m: &mut Machine, c: Id, r: &Run, range: std::ops::Range<usize>, origin: (f32, f32)) {
    if range.is_empty() {
        return;
    }
    let color = r.paint.color.unwrap_or_else(|| cg::context_fill_rgba(m, c));
    let items: Vec<(u16, f32, f32)> = r.g[range.clone()].iter().filter(|g| !g.ws).map(|g| (g.id, g.x, g.y)).collect();
    if r.paint.stroke <= 0.0 {
        cg::fill_glyph_run(m, c, &r.font, r.size, &items, origin, color);
    }
    if r.paint.stroke != 0.0 {
        stroke_glyphs(m, c, r, &items, origin, r.paint.stroke_color.unwrap_or(color));
    }
    if r.paint.underline != 0 {
        let style = r.paint.underline & 0xff;
        if r.paint.underline & !0xff != 0 {
            m.crash(&format!("CoreText: underline pattern {:#x} is not implemented", r.paint.underline & !0xff));
        }
        let (pos, thick) = match ttf_parser::Face::parse(&r.font, 0) {
            Ok(face) => {
                let s = r.size / face.units_per_em().max(1) as f32;
                face.underline_metrics().map(|u| (u.position as f32 * s, (u.thickness as f32 * s).max(0.5))).unwrap_or((-r.size * 0.1, r.size * 0.05))
            }
            Err(_) => (-r.size * 0.1, r.size * 0.05),
        };
        let first = &r.g[range.start];
        let last = &r.g[range.end - 1];
        let x0 = first.x;
        let x1 = last.x + last.adv;
        let ucolor = r.paint.underline_color.unwrap_or(color);
        let tm = cg::text_matrix(m, c);
        let mut lines: Vec<(f32, f32)> = Vec::new();
        match style {
            1 => lines.push((pos, thick)),
            2 => lines.push((pos, thick * 2.0)),
            9 => {
                lines.push((pos, thick));
                lines.push((pos - thick * 2.0, thick));
            }
            other => m.crash(&format!("CoreText: underline style {other} is not implemented")),
        }
        for (p, t) in lines {
            let y0 = p - t / 2.0;
            let pts = [(x0, y0), (x1, y0), (x1, y0 + t), (x0, y0 + t)].map(|(x, y)| (origin.0 + x * tm.a + y * tm.c, origin.1 + x * tm.b + y * tm.d));
            cg::fill_polygon(m, c, &pts, ucolor);
        }
    }
}

fn draw_line(m: &mut Machine, c: Id, line: Id, origin: (f32, f32)) {
    let runs = line_of(m, line).runs.clone();
    for r in &runs {
        draw_run(m, c, r, 0..r.g.len(), origin);
    }
}

fn line_draw(m: &mut Machine) {
    let (l, c): (Id, Id) = m.args();
    let tm = cg::text_position(m, c);
    draw_line(m, c, l, tm);
}

#[derive(Clone, Copy)]
struct Flat {
    run: usize,
    g: G,
}

fn assemble(m: &mut Machine, templates: &[&Run], flat: &[Flat]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut last: Option<usize> = None;
    for f in flat {
        if last != Some(f.run) {
            let t = templates[f.run];
            runs.push(Run { g: Vec::new(), ..t.clone() });
            last = Some(f.run);
        }
        let n = runs.len();
        runs[n - 1].g.push(f.g);
    }
    reposition(&mut runs);
    retain_runs(m, &runs);
    runs
}

fn line_create_truncated_line(m: &mut Machine) {
    let (l, width, kind, token): (Id, f64, u32, Id) = m.args();
    let width = width as f32;
    let src = line_of(m, l);
    let (start, len, metrics) = (src.start, src.len, (src.ascent, src.descent, src.leading));
    let line_runs = src.runs.clone();
    let visible = src.width() - src.trailing();
    let token_runs = if token == NIL { Vec::new() } else { line_of(m, token).runs.clone() };
    let mut templates: Vec<&Run> = line_runs.iter().collect();
    templates.extend(token_runs.iter());
    let flat: Vec<Flat> = line_runs.iter().enumerate().flat_map(|(i, r)| r.g.iter().map(move |g| Flat { run: i, g: *g })).collect();
    if visible <= width {
        let runs = assemble(m, &templates, &flat);
        let o = new_line(m, runs, start, len, metrics);
        m.ret_u32(o);
        return;
    }
    let token_w: f32 = token_runs.iter().map(|r| r.width(0..r.g.len())).sum();
    let avail = width - token_w;
    if avail < 0.0 {
        m.ret_u32(NIL);
        return;
    }
    let base = line_runs.len();
    let token_flat = |cut: usize| -> Vec<Flat> {
        token_runs.iter().enumerate().flat_map(|(i, r)| r.g.iter().map(move |g| Flat { run: base + i, g: G { idx: cut, units: 0, ..*g } })).collect()
    };
    let take_prefix = |limit: f32| -> usize {
        let mut w = 0.0;
        let mut n = 0;
        while n < flat.len() && w + flat[n].g.adv <= limit {
            w += flat[n].g.adv;
            n += 1;
        }
        while n > 0 && flat[n - 1].g.ws {
            n -= 1;
        }
        n
    };
    let take_suffix = |limit: f32, floor: usize| -> usize {
        let mut w = 0.0;
        let mut n = flat.len();
        while n > floor && w + flat[n - 1].g.adv <= limit {
            w += flat[n - 1].g.adv;
            n -= 1;
        }
        while n < flat.len() && flat[n].g.ws {
            n += 1;
        }
        n
    };
    let out: Vec<Flat> = match kind {
        1 => {
            let n = take_prefix(avail);
            let cut = flat.get(n).map(|f| f.g.idx).unwrap_or(start + len);
            let mut v = flat[..n].to_vec();
            v.extend(token_flat(cut));
            v
        }
        0 => {
            let mut body: Vec<Flat> = flat.clone();
            while body.last().is_some_and(|f| f.g.ws) {
                body.pop();
            }
            let mut w = 0.0;
            let mut n = body.len();
            while n > 0 && w + body[n - 1].g.adv <= avail {
                w += body[n - 1].g.adv;
                n -= 1;
            }
            let cut = body.get(n).map(|f| f.g.idx).unwrap_or(start);
            let mut v = token_flat(cut);
            v.extend_from_slice(&body[n..]);
            v
        }
        2 => {
            let n = take_prefix(avail / 2.0);
            let head: f32 = flat[..n].iter().map(|f| f.g.adv).sum();
            let tail = take_suffix(avail - head, n);
            let cut = flat.get(n).map(|f| f.g.idx).unwrap_or(start + len);
            let mut v = flat[..n].to_vec();
            v.extend(token_flat(cut));
            let mut rest: Vec<Flat> = flat[tail..].to_vec();
            while rest.last().is_some_and(|f| f.g.ws) {
                rest.pop();
            }
            v.extend(rest);
            v
        }
        other => m.crash(&format!("CTLineCreateTruncatedLine with truncation type {other} is not implemented")),
    };
    let runs = assemble(m, &templates, &out);
    let o = new_line(m, runs, start, len, metrics);
    m.ret_u32(o);
}

fn line_create_justified_line(m: &mut Machine) {
    let (l, factor, width): (Id, f32, f64) = m.args();
    let src = line_of(m, l);
    let (start, len, metrics) = (src.start, src.len, (src.ascent, src.descent, src.leading));
    let runs = src.runs.clone();
    let visible = src.width() - src.trailing();
    let mut flat: Vec<Flat> = runs.iter().enumerate().flat_map(|(i, r)| r.g.iter().map(move |g| Flat { run: i, g: *g })).collect();
    let mut body = flat.len();
    while body > 0 && flat[body - 1].g.ws {
        body -= 1;
    }
    let spaces = flat[..body].iter().filter(|f| f.g.ws).count();
    let extra = (width as f32 - visible) * factor.clamp(0.0, 1.0);
    if factor > 0.0 && spaces > 0 && extra > 0.0 {
        let each = extra / spaces as f32;
        for f in flat[..body].iter_mut().filter(|f| f.g.ws) {
            f.g.adv += each;
        }
    }
    let templates: Vec<&Run> = runs.iter().collect();
    let out = assemble(m, &templates, &flat);
    let o = new_line(m, out, start, len, metrics);
    m.ret_u32(o);
}

fn line_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((attrs, arr)) = m.objc.host::<CtLine>(this).map(|l| (l.runs.iter().map(|r| r.attrs).collect::<Vec<_>>(), l.run_array)) {
        for a in attrs {
            objc::release(m, a);
        }
        if arr != NIL {
            objc::release(m, arr);
        }
    }
    free_object(m, this);
}

fn run_of(m: &Machine, r: Id) -> &Run {
    match m.objc.host::<CtRun>(r) {
        Some(x) => &x.run,
        None => m.crash(&format!("CoreText: {r:#x} is not a CTRun")),
    }
}

fn run_range(m: &Machine, r: Id, loc: u32, len: u32, what: &str) -> std::ops::Range<usize> {
    let n = run_of(m, r).g.len();
    let s = loc as usize;
    let e = if len == 0 { n } else { s + len as usize };
    if s > n || e > n {
        m.crash(&format!("{what}: range {{{loc}, {len}}} beyond the run's {n} glyphs"));
    }
    s..e
}

fn run_get_glyph_count(m: &mut Machine) {
    let (r,): (Id,) = m.args();
    let n = run_of(m, r).g.len();
    m.ret_u32(n as u32);
}

fn run_get_attributes(m: &mut Machine) {
    let (r,): (Id,) = m.args();
    let a = run_of(m, r).attrs;
    m.ret_u32(a);
}

fn run_get_status(m: &mut Machine) {
    let (r,): (Id,) = m.args();
    run_of(m, r);
    m.ret_u32(0);
}

fn run_get_string_range(m: &mut Machine) {
    let (dest, (r,)): (GuestPtr, (Id,)) = m.args_stret();
    let (s, n) = run_of(m, r).range();
    m.mem_mut().write_u32(dest, s as u32);
    m.mem_mut().write_u32(dest + 4, n as u32);
}

fn write_glyph_data(m: &mut Machine, r: Id, range: std::ops::Range<usize>, out: GuestPtr, kind: usize) {
    let g: Vec<G> = run_of(m, r).g[range].to_vec();
    for (i, x) in g.iter().enumerate() {
        let i = i as u32;
        match kind {
            0 => m.mem_mut().write_u16(out + i * 2, x.id),
            1 => Point { x: x.x, y: x.y }.write(m.mem_mut(), out + i * 8),
            2 => Size { w: x.adv, h: 0.0 }.write(m.mem_mut(), out + i * 8),
            _ => m.mem_mut().write_u32(out + i * 4, x.idx as u32),
        }
    }
}

fn run_get_data(m: &mut Machine, kind: usize, what: &str) {
    let (r, loc, len, out): (Id, u32, u32, GuestPtr) = m.args();
    let range = run_range(m, r, loc, len, what);
    if out != 0 {
        write_glyph_data(m, r, range, out, kind);
    }
}

fn run_get_glyphs(m: &mut Machine) {
    run_get_data(m, 0, "CTRunGetGlyphs");
}

fn run_get_positions(m: &mut Machine) {
    run_get_data(m, 1, "CTRunGetPositions");
}

fn run_get_advances(m: &mut Machine) {
    run_get_data(m, 2, "CTRunGetAdvances");
}

fn run_get_string_indices(m: &mut Machine) {
    run_get_data(m, 3, "CTRunGetStringIndices");
}

fn run_get_ptr(m: &mut Machine, kind: usize) {
    let (r,): (Id,) = m.args();
    let n = run_of(m, r).g.len() as u32;
    let existing = m.objc.host::<CtRun>(r).map(|x| x.bufs[kind]).unwrap_or(0);
    if existing != 0 || n == 0 {
        m.ret_u32(existing);
        return;
    }
    let elem = [2, 8, 8, 4][kind];
    let p = m.heap.alloc(n * elem);
    write_glyph_data(m, r, 0..n as usize, p, kind);
    if let Some(x) = m.objc.host_mut::<CtRun>(r) {
        x.bufs[kind] = p;
    }
    m.ret_u32(p);
}

fn run_get_glyphs_ptr(m: &mut Machine) {
    run_get_ptr(m, 0);
}

fn run_get_positions_ptr(m: &mut Machine) {
    run_get_ptr(m, 1);
}

fn run_get_advances_ptr(m: &mut Machine) {
    run_get_ptr(m, 2);
}

fn run_get_string_indices_ptr(m: &mut Machine) {
    run_get_ptr(m, 3);
}

fn run_get_typographic_bounds(m: &mut Machine) {
    let (r, loc, len, ascent, descent, leading): (Id, u32, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let range = run_range(m, r, loc, len, "CTRunGetTypographicBounds");
    let (w, a, d, l) = {
        let x = run_of(m, r);
        (x.width(range), x.ascent, x.descent, x.leading)
    };
    if ascent != 0 {
        m.mem_mut().write_f32(ascent, a);
    }
    if descent != 0 {
        m.mem_mut().write_f32(descent, d);
    }
    if leading != 0 {
        m.mem_mut().write_f32(leading, l);
    }
    m.ret_f64(w as f64);
}

fn run_get_image_bounds(m: &mut Machine) {
    let (dest, (r, c, loc, len)): (GuestPtr, (Id, Id, u32, u32)) = m.args_stret();
    let range = run_range(m, r, loc, len, "CTRunGetImageBounds");
    let (ox, oy) = ctx_offset(m, c);
    let b = {
        let x = run_of(m, r);
        glyph_bounds(std::iter::once((x, range)))
    };
    let rect = match b {
        Some(b) => Rect::new(b.x + ox, b.y + oy, b.w, b.h),
        None => Rect::new(ox, oy, 0.0, 0.0),
    };
    m.ret_struct(dest, rect);
}

fn run_get_text_matrix(m: &mut Machine) {
    let (dest, (r,)): (GuestPtr, (Id,)) = m.args_stret();
    run_of(m, r);
    m.ret_struct(dest, Affine::IDENTITY);
}

fn run_draw(m: &mut Machine) {
    let (r, c, loc, len): (Id, Id, u32, u32) = m.args();
    let range = run_range(m, r, loc, len, "CTRunDraw");
    let run = run_of(m, r).clone();
    let origin = cg::text_position(m, c);
    draw_run(m, c, &run, range, origin);
}

fn run_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((attrs, bufs)) = m.objc.host::<CtRun>(this).map(|x| (x.run.attrs, x.bufs)) {
        objc::release(m, attrs);
        for b in bufs.into_iter().filter(|b| *b != 0) {
            m.heap.free(b);
        }
    }
    free_object(m, this);
}

fn typesetter_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host::<CtTypesetter>(this).map(|t| t.string) {
        objc::release(m, s);
    }
    free_object(m, this);
}

fn line_advance(l: &Laid, style: &ParaStyle) -> f32 {
    let mut h = l.ascent + l.descent;
    if style.line_height_multiple > 0.0 {
        h *= style.line_height_multiple;
    }
    if style.min_line_height > 0.0 {
        h = h.max(style.min_line_height);
    }
    if style.max_line_height > 0.0 {
        h = h.min(style.max_line_height);
    }
    let spacing = (l.leading + style.line_spacing + style.line_spacing_adjustment).clamp(style.min_line_spacing, style.max_line_spacing);
    h + spacing
}

fn make_frame_line(m: &mut Machine, glyphs: &[Glyph], l: &Laid, width: f32) -> (Id, f32) {
    let style = l.glyphs.first().map(|k| glyphs[*k].style).unwrap_or_default();
    let indent = if l.paragraph_start { style.first_indent } else { style.head_indent };
    let tail = if style.tail_indent > 0.0 { width - style.tail_indent } else { width + style.tail_indent };
    let avail = (tail - indent).max(0.0);
    let mut visible = l.glyphs.len();
    while visible > 0 && glyphs[l.glyphs[visible - 1]].ch == ' ' {
        visible -= 1;
    }
    let spaces = l.glyphs[..visible].iter().filter(|k| glyphs[**k].ch == ' ').count();
    let justify = style.alignment == 3 && !l.paragraph_end && spaces > 0 && avail.is_finite();
    let extra = if justify { (avail - l.width).max(0.0) / spaces as f32 } else { 0.0 };
    let shift = match style.alignment {
        1 if avail.is_finite() => (avail - l.width).max(0.0),
        2 if avail.is_finite() => (avail - l.width).max(0.0) / 2.0,
        _ => 0.0,
    } + indent;
    let mut runs = build_runs(m, glyphs, &l.glyphs, 0.0);
    if justify {
        let mut x = 0.0;
        let mut n = 0;
        for r in runs.iter_mut() {
            for g in r.g.iter_mut() {
                g.x = x;
                if g.ws && n < visible {
                    g.adv += extra;
                }
                x += g.adv;
                n += 1;
            }
        }
    }
    let o = new_line(m, runs, l.start, l.end - l.start, (l.ascent, l.descent, l.leading));
    (o, shift)
}

fn framesetter_create(m: &mut Machine) {
    let (string,): (Id,) = m.args();
    if string == NIL {
        m.ret_u32(0);
        return;
    }
    let copy = msg(m, string, "copy", &[]);
    let cls = objc::class_named(m, "CTFramesetter");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtFramesetter { string: copy });
    m.ret_u32(o);
}

fn setter_string(m: &mut Machine, fs: Id) -> Id {
    match m.objc.host::<CtFramesetter>(fs) {
        Some(d) => d.string,
        None => m.crash(&format!("CoreText: invalid framesetter {fs:#x}")),
    }
}

fn fit(lines: &[Laid], glyphs: &[Glyph], height: f32) -> (usize, f32, Vec<f32>) {
    let mut used = 0.0f32;
    let mut baselines = Vec::new();
    let mut top = 0.0f32;
    for (n, l) in lines.iter().enumerate() {
        let style = l.glyphs.first().map(|k| glyphs[*k].style).unwrap_or_default();
        if n > 0 && l.paragraph_start {
            top += style.para_spacing_before;
        }
        let baseline = top + l.ascent;
        if baseline + l.descent > height + 0.01 {
            return (n, used, baselines);
        }
        baselines.push(baseline);
        used = baseline + l.descent;
        top += line_advance(l, &style);
        if l.paragraph_end {
            top += style.para_spacing;
        }
    }
    (lines.len(), used, baselines)
}

fn framesetter_create_frame(m: &mut Machine) {
    let (fs, loc, len, path, _attrs): (Id, u32, u32, Id, Id) = m.args();
    let string = setter_string(m, fs);
    if path == NIL {
        m.crash("CTFramesetterCreateFrame with a NULL path");
    }
    let rect = cg::path_bounds(m, path);
    if !rect.x.is_finite() || !rect.y.is_finite() {
        m.crash("CTFramesetterCreateFrame with an empty path");
    }
    let (glyphs, _) = shape(m, string, loc as usize, len as usize);
    let laid = break_lines(&glyphs, rect.w, None);
    let (count, _, baselines) = fit(&laid, &glyphs, rect.h);
    let mut lines = Vec::new();
    let mut origins = Vec::new();
    for (l, b) in laid.iter().take(count).zip(baselines.iter()) {
        let (line, shift) = make_frame_line(m, &glyphs, l, rect.w);
        lines.push(line);
        origins.push((shift, rect.h - b));
    }
    let start = loc as usize;
    let end = laid.get(count.wrapping_sub(1)).filter(|_| count > 0).map(|l| l.end).unwrap_or(start);
    let arr = crate::foundation::array::new_array(m, &lines);
    for l in lines {
        objc::release(m, l);
    }
    let cls = objc::class_named(m, "CTFrame");
    let o = alloc_object(m, cls);
    let path = objc::retain(m, path);
    m.objc.set_host(o, CtFrame { path, lines: arr, origins, rect, start, len: end.saturating_sub(start) });
    m.ret_u32(o);
}

type SuggestSizeArgs = (Id, u32, u32, Id, f32, f32, GuestPtr);

fn framesetter_suggest_size(m: &mut Machine) {
    let (dest, (fs, loc, len, _attrs, cw, ch, fit_range)): (GuestPtr, SuggestSizeArgs) = m.args_stret();
    let string = setter_string(m, fs);
    let (glyphs, _) = shape(m, string, loc as usize, len as usize);
    let width = if cw <= 0.0 || cw > 1.0e7 { f32::INFINITY } else { cw };
    let height = if ch <= 0.0 || ch > 1.0e7 { f32::INFINITY } else { ch };
    let laid = break_lines(&glyphs, width, None);
    let (count, used, _) = fit(&laid, &glyphs, height);
    let w = laid
        .iter()
        .take(count)
        .map(|l| {
            let style = l.glyphs.first().map(|k| glyphs[*k].style).unwrap_or_default();
            l.width + if l.paragraph_start { style.first_indent } else { style.head_indent }
        })
        .fold(0.0, f32::max);
    if fit_range != 0 {
        let end = if count > 0 { laid[count - 1].end } else { loc as usize };
        m.mem_mut().write_u32(fit_range, loc);
        m.mem_mut().write_u32(fit_range + 4, end.saturating_sub(loc as usize) as u32);
    }
    m.mem_mut().write_f32(dest, w.ceil());
    m.mem_mut().write_f32(dest + 4, used.ceil());
}

fn frame(m: &mut Machine, f: Id) -> &CtFrame {
    if m.objc.host::<CtFrame>(f).is_none() {
        m.crash(&format!("CoreText: invalid frame {f:#x}"));
    }
    m.objc.host::<CtFrame>(f).expect("frame")
}

fn frame_get_lines(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = frame(m, f).lines;
    m.ret_u32(r);
}

fn frame_get_line_origins(m: &mut Machine) {
    let (f, loc, len, out): (Id, u32, u32, GuestPtr) = m.args();
    let origins = frame(m, f).origins.clone();
    let end = if len == 0 { origins.len() } else { (loc + len) as usize };
    for (i, o) in origins.iter().enumerate().take(end.min(origins.len())).skip(loc as usize) {
        let p = out + (i as u32 - loc) * 8;
        m.mem_mut().write_f32(p, o.0);
        m.mem_mut().write_f32(p + 4, o.1);
    }
}

fn frame_get_visible_range(m: &mut Machine) {
    let (dest, (f,)): (GuestPtr, (Id,)) = m.args_stret();
    let (s, l) = {
        let d = frame(m, f);
        (d.start, d.len)
    };
    m.mem_mut().write_u32(dest, s as u32);
    m.mem_mut().write_u32(dest + 4, l as u32);
}

fn frame_draw(m: &mut Machine) {
    let (f, c): (Id, Id) = m.args();
    let (lines, origins, rect) = {
        let d = frame(m, f);
        (d.lines, d.origins.clone(), d.rect)
    };
    let items = crate::foundation::array::items_of(m, lines);
    for (l, o) in items.into_iter().zip(origins) {
        draw_line(m, c, l, (rect.x + o.0, rect.y + o.1));
    }
}

fn frame_get_path(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = m.objc.host::<CtFrame>(f).map(|x| x.path).unwrap_or(NIL);
    m.ret_u32(r);
}

fn frame_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((l, p)) = m.objc.host::<CtFrame>(this).map(|f| (f.lines, f.path)) {
        objc::release(m, l);
        if p != NIL {
            objc::release(m, p);
        }
    }
    free_object(m, this);
}

fn framesetter_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host::<CtFramesetter>(this).map(|f| f.string) {
        objc::release(m, s);
    }
    free_object(m, this);
}

fn plain_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CTParagraphStyleCreate", paragraph_style_create),
    ("_CTFramesetterCreateWithAttributedString", framesetter_create),
    ("_CTFramesetterCreateFrame", framesetter_create_frame),
    ("_CTFramesetterSuggestFrameSizeWithConstraints", framesetter_suggest_size),
    ("_CTFrameGetLines", frame_get_lines),
    ("_CTFrameGetPath", frame_get_path),
    ("_CTFrameGetLineOrigins", frame_get_line_origins),
    ("_CTFrameGetVisibleStringRange", frame_get_visible_range),
    ("_CTFrameDraw", frame_draw),
    ("_CTLineCreateWithAttributedString", line_create_with_attributed_string),
    ("_CTLineCreateTruncatedLine", line_create_truncated_line),
    ("_CTLineCreateJustifiedLine", line_create_justified_line),
    ("_CTLineDraw", line_draw),
    ("_CTLineGetGlyphCount", line_get_glyph_count),
    ("_CTLineGetGlyphRuns", line_get_glyph_runs),
    ("_CTLineGetImageBounds", line_get_image_bounds),
    ("_CTLineGetOffsetForStringIndex", line_get_offset_for_string_index),
    ("_CTLineGetPenOffsetForFlush", line_get_pen_offset_for_flush),
    ("_CTLineGetStringIndexForPosition", line_index_for_position),
    ("_CTLineGetStringRange", line_get_string_range),
    ("_CTLineGetTrailingWhitespaceWidth", line_get_trailing_whitespace_width),
    ("_CTLineGetTypographicBounds", line_typographic_bounds),
    ("_CTRunDraw", run_draw),
    ("_CTRunGetAdvances", run_get_advances),
    ("_CTRunGetAdvancesPtr", run_get_advances_ptr),
    ("_CTRunGetAttributes", run_get_attributes),
    ("_CTRunGetGlyphCount", run_get_glyph_count),
    ("_CTRunGetGlyphs", run_get_glyphs),
    ("_CTRunGetGlyphsPtr", run_get_glyphs_ptr),
    ("_CTRunGetImageBounds", run_get_image_bounds),
    ("_CTRunGetPositions", run_get_positions),
    ("_CTRunGetPositionsPtr", run_get_positions_ptr),
    ("_CTRunGetStatus", run_get_status),
    ("_CTRunGetStringIndices", run_get_string_indices),
    ("_CTRunGetStringIndicesPtr", run_get_string_indices_ptr),
    ("_CTRunGetStringRange", run_get_string_range),
    ("_CTRunGetTextMatrix", run_get_text_matrix),
    ("_CTRunGetTypographicBounds", run_get_typographic_bounds),
    ("_CTTypesetterCreateWithAttributedString", typesetter_create),
    ("_CTTypesetterCreateLine", typesetter_create_line),
    ("_CTTypesetterCreateLineWithOffset", typesetter_create_line_with_offset),
    ("_CTTypesetterSuggestLineBreak", typesetter_suggest_line_break),
    ("_CTTypesetterSuggestLineBreakWithOffset", typesetter_suggest_line_break_with_offset),
    ("_CTTypesetterSuggestClusterBreak", typesetter_suggest_cluster_break),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "CTParagraphStyle", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", plain_dealloc)] },
    ClassTemplate { name: "CTLine", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", line_dealloc)] },
    ClassTemplate { name: "CTRun", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", run_dealloc)] },
    ClassTemplate { name: "CTTypesetter", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", typesetter_dealloc)] },
    ClassTemplate { name: "CTFrame", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", frame_dealloc)] },
    ClassTemplate { name: "CTFramesetter", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", framesetter_dealloc)] },
];

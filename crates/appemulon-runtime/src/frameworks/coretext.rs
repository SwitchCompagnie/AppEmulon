use crate::frameworks::cg;
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::uikit::geometry::Rect;
use crate::{GuestStruct, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
pub struct State {
    registered: HashMap<String, Rc<Vec<u8>>>,
    app_fonts_loaded: bool,
}

pub struct CtFont {
    bytes: Rc<Vec<u8>>,
    size: f32,
    name: String,
}

#[derive(Clone, Copy)]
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

#[derive(Clone)]
struct Run {
    bytes: Rc<Vec<u8>>,
    size: f32,
    color: [f32; 4],
    underline: i32,
    glyphs: Vec<(u16, f32)>,
}

pub struct CtLine {
    runs: Vec<Run>,
    width: f32,
    ascent: f32,
    descent: f32,
    leading: f32,
    start: usize,
    len: usize,
    carets: Vec<(usize, f32)>,
}

pub struct CtFrame {
    lines: Id,
    origins: Vec<(f32, f32)>,
    rect: Rect,
    start: usize,
    len: usize,
}

pub struct CtFramesetter {
    string: Id,
}

struct Glyph {
    index: usize,
    units: usize,
    ch: char,
    glyph: u16,
    advance: f32,
    font: Rc<Vec<u8>>,
    size: f32,
    ascent: f32,
    descent: f32,
    leading: f32,
    color: [f32; 4],
    underline: i32,
    style: ParaStyle,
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

fn face_metrics(bytes: &[u8], size: f32) -> (f32, f32, f32) {
    match ttf_parser::Face::parse(bytes, 0) {
        Ok(f) => {
            let s = size / f.units_per_em().max(1) as f32;
            (f.ascender() as f32 * s, -(f.descender() as f32) * s, f.line_gap() as f32 * s)
        }
        Err(_) => (size * 0.8, size * 0.2, 0.0),
    }
}

fn font_names(bytes: &[u8]) -> Vec<String> {
    let Ok(face) = ttf_parser::Face::parse(bytes, 0) else {
        return Vec::new();
    };
    [ttf_parser::name_id::POST_SCRIPT_NAME, ttf_parser::name_id::FULL_NAME, ttf_parser::name_id::FAMILY]
        .iter()
        .filter_map(|id| cg::face_name(&face, *id))
        .collect()
}

fn register_bytes(m: &mut Machine, bytes: Vec<u8>) -> bool {
    let names = font_names(&bytes);
    if names.is_empty() {
        return false;
    }
    let rc = Rc::new(bytes);
    for n in names {
        m.fw.coretext.registered.entry(n).or_insert_with(|| rc.clone());
    }
    true
}

fn load_app_fonts(m: &mut Machine) {
    if m.fw.coretext.app_fonts_loaded {
        return;
    }
    m.fw.coretext.app_fonts_loaded = true;
    let files: Vec<String> = m
        .bundle
        .info
        .get("UIAppFonts")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_string().map(str::to_string)).collect())
        .unwrap_or_default();
    for f in files {
        let path = m.bundle.root.join(&f);
        if let Ok(bytes) = std::fs::read(&path) {
            register_bytes(m, bytes);
        }
    }
}

fn font_for_name(m: &mut Machine, name: &str) -> Rc<Vec<u8>> {
    load_app_fonts(m);
    if let Some(b) = m.fw.coretext.registered.get(name) {
        return b.clone();
    }
    let bold = name.contains("Bold") || name.contains("Black") || name.contains("Heavy");
    match crate::uikit::text::font_data(bold) {
        Some(b) => Rc::new(b.to_vec()),
        None => m.crash(&format!("CoreText: no font file is available for {name}")),
    }
}

fn new_ct_font(m: &mut Machine, bytes: Rc<Vec<u8>>, size: f32, name: String) -> Id {
    let cls = objc::class_named(m, "CTFont");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtFont { bytes, size, name });
    o
}

fn font_create_with_name(m: &mut Machine) {
    let (name, size, matrix): (Id, f32, GuestPtr) = m.args();
    if matrix != 0 {
        let t = crate::uikit::geometry::Affine::read(m.mem(), matrix);
        if !t.is_identity() {
            m.crash("CTFontCreateWithName with a non-identity font matrix is not implemented");
        }
    }
    let n = if name == NIL { "Helvetica".to_string() } else { crate::foundation::string::to_rust(m, name) };
    let size = if size <= 0.0 { 12.0 } else { size };
    let bytes = font_for_name(m, &n);
    let o = new_ct_font(m, bytes, size, n);
    m.ret_u32(o);
}

fn font_manager_register_graphics_font(m: &mut Machine) {
    let (font, err): (Id, GuestPtr) = m.args();
    let ok = match cg::font_bytes(m, font) {
        Some(b) => register_bytes(m, b),
        None => false,
    };
    if !ok && err != 0 {
        let e = crate::foundation::error::new_error(m, "com.apple.CoreText.CTFontManagerErrorDomain", 105, "The font could not be registered");
        let e = objc::retain(m, e);
        m.mem_mut().write_u32(err, e);
    }
    m.ret_bool(ok);
}

fn ct_font_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

fn ct_font_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = m.objc.host::<CtFont>(this).map(|f| f.name.clone()).unwrap_or_default();
    let r = crate::foundation::string::new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn ct_font_point_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<CtFont>(this).map(|f| f.size).unwrap_or(0.0);
    m.ret_f32(s);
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

fn attr(m: &mut Machine, dict: Id, key: &str) -> Id {
    if dict == NIL {
        return NIL;
    }
    let k = crate::foundation::string::get_or_constant(m, key);
    msg(m, dict, "objectForKey:", &[k])
}

fn font_of(m: &mut Machine, f: Id) -> (Rc<Vec<u8>>, f32) {
    if f != NIL {
        if let Some(cf) = m.objc.host::<CtFont>(f) {
            return (cf.bytes.clone(), cf.size);
        }
        if let Some(uf) = m.objc.host::<crate::uikit::misc::FontData>(f) {
            let (size, bold, name) = (uf.size, uf.bold, uf.name.clone());
            let bytes = if m.fw.coretext.registered.contains_key(&name) {
                font_for_name(m, &name)
            } else {
                font_for_name(m, if bold { "Helvetica-Bold" } else { "Helvetica" })
            };
            return (bytes, size);
        }
        let cls = m.objc.class_name(objc::isa(m, f)).to_string();
        m.crash(&format!("CoreText: a {cls} used as the font attribute is not implemented"));
    }
    (font_for_name(m, "Helvetica"), 12.0)
}

fn shape(m: &mut Machine, string: Id, start: usize, len: usize) -> (Vec<Glyph>, usize) {
    let Some((text, attrs)) = crate::foundation::attributed::contents(m, string) else {
        m.crash("CoreText: the framesetter string is not an attributed string");
    };
    let end = if len == 0 { text.len() } else { (start + len).min(text.len()) };
    let mut out = Vec::new();
    let mut i = start.min(text.len());
    let mut faces: HashMap<usize, (u16, f32)> = HashMap::new();
    while i < end {
        let (ch, units) = match char::decode_utf16(text[i..].iter().copied()).next() {
            Some(Ok(c)) => (c, c.len_utf16()),
            _ => ('\u{fffd}', 1),
        };
        let dict = attrs.get(i).copied().unwrap_or(NIL);
        let font = attr(m, dict, "NSFont");
        let (bytes, size) = font_of(m, font);
        let color_obj = attr(m, dict, "CTForegroundColor");
        let color_obj = if color_obj == NIL { attr(m, dict, "NSColor") } else { color_obj };
        let color = if color_obj == NIL {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            let c = crate::uikit::misc::color_of(m, color_obj);
            [c.r, c.g, c.b, c.a]
        };
        let ul = attr(m, dict, "NSUnderline");
        let underline = if ul == NIL { 0 } else { msg(m, ul, "intValue", &[]) as i32 };
        let ps = attr(m, dict, "NSParagraphStyle");
        let style = if ps == NIL { ParaStyle::default() } else { m.objc.host::<ParaStyle>(ps).copied().unwrap_or_default() };
        if ch == '\t' {
            m.crash("CoreText layout of tab characters is not implemented");
        }
        let key = Rc::as_ptr(&bytes) as usize ^ (ch as usize).rotate_left(40);
        let (glyph, adv_units) = match faces.get(&key) {
            Some(v) => *v,
            None => {
                let v = match ttf_parser::Face::parse(&bytes, 0) {
                    Ok(face) => {
                        let g = face.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
                        let a = face.glyph_hor_advance(g).unwrap_or(0) as f32 / face.units_per_em().max(1) as f32;
                        (g.0, a)
                    }
                    Err(_) => (0, 0.5),
                };
                faces.insert(key, v);
                v
            }
        };
        let (ascent, descent, leading) = face_metrics(&bytes, size);
        let newline = matches!(ch, '\n' | '\r' | '\u{2029}' | '\u{2028}');
        out.push(Glyph { index: i, units, ch, glyph, advance: if newline { 0.0 } else { adv_units * size }, font: bytes, size, ascent, descent, leading, color, underline, style });
        i += units;
    }
    (out, end)
}

fn break_lines(glyphs: &[Glyph], width: f32) -> Vec<Laid> {
    let mut lines = Vec::new();
    let mut i = 0;
    let mut paragraph_start = true;
    while i < glyphs.len() {
        let style = glyphs[i].style;
        let indent = if paragraph_start { style.first_indent } else { style.head_indent };
        let tail = if style.tail_indent > 0.0 { width - style.tail_indent } else { width + style.tail_indent };
        let avail = (tail - indent).max(0.0);
        let mut x = 0.0;
        let mut j = i;
        let mut last_break: Option<usize> = None;
        let mut paragraph_end = false;
        while j < glyphs.len() {
            let g = &glyphs[j];
            if matches!(g.ch, '\n' | '\r' | '\u{2029}' | '\u{2028}') {
                j += 1;
                paragraph_end = g.ch != '\u{2028}';
                break;
            }
            if g.ch != ' ' && x + g.advance > avail && j > i && style.line_break != 2 {
                if style.line_break != 1 {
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
        if style.line_break == 2 && j < glyphs.len() && !paragraph_end {
            while j < glyphs.len() && !matches!(glyphs[j].ch, '\n' | '\r' | '\u{2029}' | '\u{2028}') {
                j += 1;
            }
            if j < glyphs.len() {
                j += 1;
                paragraph_end = true;
            }
        }
        let content: Vec<usize> = (i..j).filter(|k| !matches!(glyphs[*k].ch, '\n' | '\r' | '\u{2029}' | '\u{2028}')).collect();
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

fn make_line(m: &mut Machine, glyphs: &[Glyph], l: &Laid, width: f32) -> Id {
    let style = l.glyphs.first().map(|k| glyphs[*k].style).unwrap_or_default();
    let indent = if l.paragraph_start { style.first_indent } else { style.head_indent };
    let tail = if style.tail_indent > 0.0 { width - style.tail_indent } else { width + style.tail_indent };
    let avail = (tail - indent).max(0.0);
    let spaces = l.glyphs.iter().filter(|k| glyphs[**k].ch == ' ').count();
    let justify = style.alignment == 3 && !l.paragraph_end && spaces > 0 && avail.is_finite();
    let extra = if justify { (avail - l.width).max(0.0) / spaces as f32 } else { 0.0 };
    let shift = match style.alignment {
        1 if avail.is_finite() => (avail - l.width).max(0.0),
        2 if avail.is_finite() => (avail - l.width).max(0.0) / 2.0,
        _ => 0.0,
    } + indent;
    let mut runs: Vec<Run> = Vec::new();
    let mut carets = Vec::new();
    let mut x = shift;
    for k in &l.glyphs {
        let g = &glyphs[*k];
        carets.push((g.index, x));
        let same = runs.last().is_some_and(|r| Rc::ptr_eq(&r.bytes, &g.font) && r.size == g.size && r.color == g.color && r.underline == g.underline);
        if !same {
            runs.push(Run { bytes: g.font.clone(), size: g.size, color: g.color, underline: g.underline, glyphs: Vec::new() });
        }
        if let Some(r) = runs.last_mut() {
            r.glyphs.push((g.glyph, x));
        }
        x += g.advance;
        if justify && g.ch == ' ' {
            x += extra;
        }
    }
    carets.push((l.end, x));
    let cls = objc::class_named(m, "CTLine");
    let o = alloc_object(m, cls);
    let w = if justify { avail } else { l.width + shift };
    m.objc.set_host(o, CtLine { runs, width: w, ascent: l.ascent, descent: l.descent, leading: l.leading, start: l.start, len: l.end - l.start, carets });
    o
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
    let laid = break_lines(&glyphs, rect.w);
    let (count, _, baselines) = fit(&laid, &glyphs, rect.h);
    let mut lines = Vec::new();
    let mut origins = Vec::new();
    for (l, b) in laid.iter().take(count).zip(baselines.iter()) {
        lines.push(make_line(m, &glyphs, l, rect.w));
        origins.push((0.0, rect.h - b));
    }
    let start = loc as usize;
    let end = laid.get(count.wrapping_sub(1)).filter(|_| count > 0).map(|l| l.end).unwrap_or(start);
    let arr = crate::foundation::array::new_array(m, &lines);
    for l in lines {
        objc::release(m, l);
    }
    let cls = objc::class_named(m, "CTFrame");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtFrame { lines: arr, origins, rect, start, len: end.saturating_sub(start) });
    m.ret_u32(o);
}

fn framesetter_suggest_size(m: &mut Machine) {
    let (dest, (fs, loc, len, _attrs, cw, ch, fit_range)): (GuestPtr, (Id, u32, u32, Id, f32, f32, GuestPtr)) = m.args_stret();
    let string = setter_string(m, fs);
    let (glyphs, _) = shape(m, string, loc as usize, len as usize);
    let width = if cw <= 0.0 || cw > 1.0e7 { f32::INFINITY } else { cw };
    let height = if ch <= 0.0 || ch > 1.0e7 { f32::INFINITY } else { ch };
    let laid = break_lines(&glyphs, width);
    let (count, used, _) = fit(&laid, &glyphs, height);
    let w = laid.iter().take(count).map(|l| {
        let style = l.glyphs.first().map(|k| glyphs[*k].style).unwrap_or_default();
        l.width + if l.paragraph_start { style.first_indent } else { style.head_indent }
    }).fold(0.0, f32::max);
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

fn draw_line(m: &mut Machine, c: Id, line: Id, origin: (f32, f32)) {
    let Some(runs) = m.objc.host::<CtLine>(line).map(|l| l.runs.clone()) else {
        return;
    };
    for r in runs {
        cg::fill_glyph_run(m, c, &r.bytes, r.size, &r.glyphs, origin, r.color);
        if r.underline != 0 && !r.glyphs.is_empty() {
            let (pos, thick) = match ttf_parser::Face::parse(&r.bytes, 0) {
                Ok(face) => {
                    let s = r.size / face.units_per_em().max(1) as f32;
                    face.underline_metrics().map(|u| (u.position as f32 * s, (u.thickness as f32 * s).max(0.5))).unwrap_or((-r.size * 0.1, r.size * 0.05))
                }
                Err(_) => (-r.size * 0.1, r.size * 0.05),
            };
            let x0 = r.glyphs[0].1;
            let x1 = r.glyphs.last().map(|g| g.1).unwrap_or(x0) + r.size * 0.5;
            let thick = if r.underline & 0xff == 2 { thick * 2.0 } else { thick };
            cg::fill_rect_rgba(m, c, Rect::new(origin.0 + x0, origin.1 + pos - thick / 2.0, x1 - x0, thick), r.color);
        }
    }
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

fn line_draw(m: &mut Machine) {
    let (l, c): (Id, Id) = m.args();
    let tm = cg::text_position(m, c);
    draw_line(m, c, l, tm);
}

fn line_index_for_position(m: &mut Machine) {
    let (l, x, _y): (Id, f32, f32) = m.args();
    let Some(carets) = m.objc.host::<CtLine>(l).map(|d| d.carets.clone()) else {
        m.ret_i32(-1);
        return;
    };
    let r = carets.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map(|c| c.0 as i32).unwrap_or(-1);
    m.ret_i32(r);
}

fn line_typographic_bounds(m: &mut Machine) {
    let (l, ascent, descent, leading): (Id, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some((w, a, d, le)) = m.objc.host::<CtLine>(l).map(|x| (x.width, x.ascent, x.descent, x.leading)) else {
        m.ret_f64(0.0);
        return;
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

fn line_get_string_range(m: &mut Machine) {
    let (dest, (l,)): (GuestPtr, (Id,)) = m.args_stret();
    let (s, n) = m.objc.host::<CtLine>(l).map(|x| (x.start, x.len)).unwrap_or((0, 0));
    m.mem_mut().write_u32(dest, s as u32);
    m.mem_mut().write_u32(dest + 4, n as u32);
}

fn frame_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(l) = m.objc.host::<CtFrame>(this).map(|f| f.lines) {
        objc::release(m, l);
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
    ("_CTFontCreateWithName", font_create_with_name),
    ("_CTFontCreateWithGraphicsFont", font_create_with_graphics_font),
    ("_CTFontCreateCopyWithAttributes", font_create_copy_with_attributes),
    ("_CTFontCopyGraphicsFont", font_copy_graphics_font),
    ("_CTFontGetSize", font_get_size),
    ("_CTFontGetUnitsPerEm", font_get_units_per_em),
    ("_CTFontGetBoundingBox", font_get_bounding_box),
    ("_CTFontGetGlyphsForCharacters", font_get_glyphs_for_characters),
    ("_CTFontGetAdvancesForGlyphs", font_get_advances_for_glyphs),
    ("_CTFontGetBoundingRectsForGlyphs", font_get_bounding_rects_for_glyphs),
    ("_CTFontCreateForString", font_create_for_string),
    ("_CTFontManagerRegisterGraphicsFont", font_manager_register_graphics_font),
    ("_CTParagraphStyleCreate", paragraph_style_create),
    ("_CTFramesetterCreateWithAttributedString", framesetter_create),
    ("_CTFramesetterCreateFrame", framesetter_create_frame),
    ("_CTFramesetterSuggestFrameSizeWithConstraints", framesetter_suggest_size),
    ("_CTFrameGetLines", frame_get_lines),
    ("_CTFrameGetLineOrigins", frame_get_line_origins),
    ("_CTFrameGetVisibleStringRange", frame_get_visible_range),
    ("_CTFrameDraw", frame_draw),
    ("_CTLineDraw", line_draw),
    ("_CTLineGetStringIndexForPosition", line_index_for_position),
    ("_CTLineGetTypographicBounds", line_typographic_bounds),
    ("_CTLineGetStringRange", line_get_string_range),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "CTFont", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("fontName", ct_font_name), ("pointSize", ct_font_point_size), ("dealloc", ct_font_dealloc)] },
    ClassTemplate { name: "CTParagraphStyle", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", plain_dealloc)] },
    ClassTemplate { name: "CTLine", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", plain_dealloc)] },
    ClassTemplate { name: "CTFrame", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", frame_dealloc)] },
    ClassTemplate { name: "CTFramesetter", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", framesetter_dealloc)] },
];

fn require_identity(m: &mut Machine, matrix: GuestPtr, what: &str) {
    if matrix != 0 {
        let t = crate::uikit::geometry::Affine::read(m.mem(), matrix);
        if !t.is_identity() {
            m.crash(&format!("{what} with a non-identity font matrix is not implemented"));
        }
    }
}

fn ct_font(m: &Machine, f: Id) -> (Rc<Vec<u8>>, f32, String) {
    match m.objc.host::<CtFont>(f) {
        Some(x) => (x.bytes.clone(), x.size, x.name.clone()),
        None => m.crash(&format!("{f:#x} is not a CTFont")),
    }
}

fn font_create_with_graphics_font(m: &mut Machine) {
    let (font, size, matrix, _attrs): (Id, f32, GuestPtr, Id) = m.args();
    require_identity(m, matrix, "CTFontCreateWithGraphicsFont");
    let Some(bytes) = cg::font_bytes(m, font) else {
        m.crash(&format!("CTFontCreateWithGraphicsFont with {font:#x}, which is not a CGFont"));
    };
    let name = ttf_parser::Face::parse(&bytes, 0).ok().and_then(|f| cg::face_name(&f, ttf_parser::name_id::POST_SCRIPT_NAME)).unwrap_or_default();
    let size = if size <= 0.0 { 12.0 } else { size };
    let o = new_ct_font(m, Rc::new(bytes), size, name);
    m.ret_u32(o);
}

fn font_create_copy_with_attributes(m: &mut Machine) {
    let (font, size, matrix, _attrs): (Id, f32, GuestPtr, Id) = m.args();
    require_identity(m, matrix, "CTFontCreateCopyWithAttributes");
    let (bytes, old, name) = ct_font(m, font);
    let size = if size <= 0.0 { old } else { size };
    let o = new_ct_font(m, bytes, size, name);
    m.ret_u32(o);
}

fn font_copy_graphics_font(m: &mut Machine) {
    let (font, attrs): (Id, GuestPtr) = m.args();
    if attrs != 0 {
        m.mem_mut().write_u32(attrs, 0);
    }
    let (bytes, _, _) = ct_font(m, font);
    let o = cg::new_font(m, bytes.to_vec());
    m.ret_u32(o);
}

fn font_get_size(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let (_, size, _) = ct_font(m, font);
    m.ret_f32(size);
}

fn font_get_units_per_em(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let (bytes, _, _) = ct_font(m, font);
    let r = ttf_parser::Face::parse(&bytes, 0).map(|f| f.units_per_em() as u32).unwrap_or(1000);
    m.ret_u32(r);
}

fn with_ct_face<T>(m: &Machine, font: Id, f: impl FnOnce(&ttf_parser::Face, f32) -> T) -> T {
    let (bytes, size, _) = ct_font(m, font);
    match ttf_parser::Face::parse(&bytes, 0) {
        Ok(face) => {
            let scale = size / face.units_per_em().max(1) as f32;
            f(&face, scale)
        }
        Err(_) => m.crash(&format!("CTFont {font:#x} holds font data that cannot be parsed")),
    }
}

fn font_get_bounding_box(m: &mut Machine) {
    let (dest, (font,)): (GuestPtr, (Id,)) = m.args_stret();
    let r = with_ct_face(m, font, |face, s| {
        let b = face.global_bounding_box();
        Rect::new(b.x_min as f32 * s, b.y_min as f32 * s, (b.x_max - b.x_min) as f32 * s, (b.y_max - b.y_min) as f32 * s)
    });
    m.ret_struct(dest, r);
}

fn font_get_glyphs_for_characters(m: &mut Machine) {
    let (font, chars, glyphs, count): (Id, GuestPtr, GuestPtr, u32) = m.args();
    let units: Vec<u16> = (0..count).map(|i| m.mem().read_u16(chars + i * 2)).collect();
    let ids: Vec<u16> = with_ct_face(m, font, |face, _| {
        char::decode_utf16(units.iter().copied()).map(|c| c.ok().and_then(|c| face.glyph_index(c)).map(|g| g.0).unwrap_or(0)).collect()
    });
    let mut all = true;
    for (i, g) in ids.iter().enumerate() {
        m.mem_mut().write_u16(glyphs + i as u32 * 2, *g);
        all &= *g != 0;
    }
    for i in ids.len() as u32..count {
        m.mem_mut().write_u16(glyphs + i * 2, 0);
        all = false;
    }
    m.ret_bool(all);
}

fn font_get_advances_for_glyphs(m: &mut Machine) {
    let (font, orientation, glyphs, out, count): (Id, u32, GuestPtr, GuestPtr, u32) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let vertical = orientation == 2;
    let adv: Vec<f32> = with_ct_face(m, font, |face, s| {
        ids.iter()
            .map(|g| {
                let id = ttf_parser::GlyphId(*g);
                let a = if vertical { face.glyph_ver_advance(id) } else { face.glyph_hor_advance(id) };
                a.unwrap_or(0) as f32 * s
            })
            .collect()
    });
    if out != 0 {
        for (i, a) in adv.iter().enumerate() {
            let size = if vertical { crate::uikit::geometry::Size { w: 0.0, h: *a } } else { crate::uikit::geometry::Size { w: *a, h: 0.0 } };
            size.write(m.mem_mut(), out + i as u32 * 8);
        }
    }
    m.ret_f64(adv.iter().map(|a| *a as f64).sum());
}

fn font_get_bounding_rects_for_glyphs(m: &mut Machine) {
    let (dest, (font, _orientation, glyphs, out, count)): (GuestPtr, (Id, u32, GuestPtr, GuestPtr, u32)) = m.args_stret();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let rects: Vec<Rect> = with_ct_face(m, font, |face, s| {
        ids.iter()
            .map(|g| match face.glyph_bounding_box(ttf_parser::GlyphId(*g)) {
                Some(b) => Rect::new(b.x_min as f32 * s, b.y_min as f32 * s, (b.x_max - b.x_min) as f32 * s, (b.y_max - b.y_min) as f32 * s),
                None => Rect::new(0.0, 0.0, 0.0, 0.0),
            })
            .collect()
    });
    if out != 0 {
        for (i, r) in rects.iter().enumerate() {
            r.write(m.mem_mut(), out + i as u32 * 16);
        }
    }
    let mut total: Option<Rect> = None;
    for r in rects.iter().filter(|r| r.w > 0.0 || r.h > 0.0) {
        total = Some(match total {
            None => *r,
            Some(t) => {
                let x0 = t.x.min(r.x);
                let y0 = t.y.min(r.y);
                let x1 = (t.x + t.w).max(r.x + r.w);
                let y1 = (t.y + t.h).max(r.y + r.h);
                Rect::new(x0, y0, x1 - x0, y1 - y0)
            }
        });
    }
    m.ret_struct(dest, total.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)));
}

fn font_create_for_string(m: &mut Machine) {
    let (font, _string, _loc, _len): (Id, Id, u32, u32) = m.args();
    let (bytes, size, name) = ct_font(m, font);
    let o = new_ct_font(m, bytes, size, name);
    m.ret_u32(o);
}

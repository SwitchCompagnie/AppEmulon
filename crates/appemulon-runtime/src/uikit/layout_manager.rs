use super::geometry::{Point, Rect};
use super::{ext, ext_get, ext_take};
use crate::foundation::string::to_rust;
use crate::objc::{self, msg, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::rc::Rc;

const NOT_FOUND: u32 = 0x7fff_ffff;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Para {
    pub align: u32,
    pub line_break: u32,
    pub line_spacing: f32,
    pub paragraph_spacing: f32,
    pub spacing_before: f32,
    pub first_head: f32,
    pub head: f32,
    pub tail: f32,
    pub min_line: f32,
    pub max_line: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line_height: f32,
    pub ascent: f32,
    pub para: Para,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub w: f32,
    pub h: f32,
    pub padding: f32,
    pub max_lines: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub container: usize,
    pub start: u32,
    pub end: u32,
    pub rect: Rect,
    pub used: Rect,
    pub text_x: f32,
    pub baseline: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub lines: Vec<Line>,
    pub extra: Option<Line>,
    pub laid: u32,
}

fn is_terminator(u: u16) -> bool {
    matches!(u, 0x0a | 0x0d | 0x2028 | 0x2029)
}

fn is_space(u: u16) -> bool {
    u == 0x20 || u == 0x09
}

fn span_at(spans: &[Span], i: usize) -> Option<&Span> {
    spans.iter().find(|s| s.start <= i && i < s.end).or(spans.last())
}

fn metrics(spans: &[Span], from: usize, to: usize, fallback: (f32, f32)) -> (f32, f32) {
    let mut lh: f32 = 0.0;
    let mut asc: f32 = 0.0;
    for s in spans.iter().filter(|s| s.start < to && s.end > from) {
        lh = lh.max(s.line_height);
        asc = asc.max(s.ascent);
    }
    if lh > 0.0 {
        return (lh, asc);
    }
    span_at(spans, from).map(|s| (s.line_height, s.ascent)).unwrap_or(fallback)
}

fn line_end(text: &[u16], adv: &[f32], start: usize, pend: usize, avail: f32, mode: u32) -> usize {
    let wraps = mode <= 1;
    let mut x = 0.0;
    let mut brk = None;
    let mut i = start;
    while i < pend {
        let u = text[i];
        let low_surrogate = (0xdc00..0xe000).contains(&u);
        if wraps && !is_space(u) && !low_surrogate && i > start && x + adv[i] > avail {
            return match (mode, brk) {
                (0, Some(b)) => b,
                _ => i,
            };
        }
        x += adv[i];
        if is_space(u) {
            brk = Some(i + 1);
        }
        i += 1;
    }
    pend
}

fn text_width(text: &[u16], adv: &[f32], start: usize, end: usize) -> f32 {
    let mut e = end;
    while e > start && (is_space(text[e - 1]) || is_terminator(text[e - 1])) {
        e -= 1;
    }
    adv[start..e].iter().sum()
}

struct Placer<'a> {
    frames: &'a [Frame],
    container: usize,
    y: f32,
    count: u32,
}

impl Placer<'_> {
    fn frame(&self) -> Option<&Frame> {
        self.frames.get(self.container)
    }

    fn fits(&self, h: f32) -> bool {
        let Some(f) = self.frame() else { return false };
        let room = f.max_lines == 0 || self.count < f.max_lines;
        room && (self.count == 0 || self.y + h <= f.h)
    }

    fn next(&mut self) -> bool {
        self.container += 1;
        self.y = 0.0;
        self.count = 0;
        self.container < self.frames.len()
    }

    fn take(&mut self, h: f32) -> (usize, f32) {
        let at = (self.container, self.y);
        self.y += h;
        self.count += 1;
        at
    }
}

struct Shape {
    first: bool,
    last: bool,
    at_start: bool,
    range: (usize, usize),
    width: f32,
    metrics: (f32, f32),
}

impl Shape {
    fn heights(&self, para: &Para) -> (f32, f32, f32) {
        let (mut lh, _) = self.metrics;
        if para.min_line > 0.0 {
            lh = lh.max(para.min_line);
        }
        if para.max_line > 0.0 {
            lh = lh.min(para.max_line);
        }
        let before = if self.first && !self.at_start { para.spacing_before } else { 0.0 };
        let after = para.line_spacing + if self.last { para.paragraph_spacing } else { 0.0 };
        (before, lh, after)
    }

    fn height(&self, para: &Para) -> f32 {
        let (before, lh, after) = self.heights(para);
        before + lh + after
    }
}

fn available(frame: &Frame, para: &Para, first: bool) -> (f32, f32) {
    let indent = if first { para.first_head } else { para.head };
    let inner = frame.w - 2.0 * frame.padding;
    let tail = if para.tail > 0.0 { (inner - para.tail).max(0.0) } else { -para.tail };
    (indent, (inner - indent - tail).max(0.0))
}

fn make_line(frame: &Frame, para: &Para, shape: &Shape, at: (usize, f32)) -> Line {
    let (before, lh, after) = shape.heights(para);
    let (indent, avail) = available(frame, para, shape.first);
    let factor = match para.align {
        1 => 0.5,
        2 => 1.0,
        _ => 0.0,
    };
    let text_x = frame.padding + indent + (avail - shape.width).max(0.0) * factor;
    Line {
        container: at.0,
        start: shape.range.0 as u32,
        end: shape.range.1 as u32,
        rect: Rect::new(0.0, at.1, frame.w, before + lh + after),
        used: Rect::new(text_x - frame.padding, at.1 + before, shape.width + 2.0 * frame.padding, lh),
        text_x,
        baseline: before + shape.metrics.1,
    }
}

fn place(placer: &mut Placer, para: &Para, shape: &Shape) -> Option<Line> {
    loop {
        let frame = placer.frame().copied()?;
        let h = shape.height(para);
        if placer.fits(h) {
            let at = placer.take(h);
            return Some(make_line(&frame, para, shape, at));
        }
        if !placer.next() {
            return None;
        }
    }
}

pub fn lay_out(text: &[u16], adv: &[f32], spans: &[Span], frames: &[Frame], fallback: (f32, f32)) -> Layout {
    let n = text.len();
    let mut out = Layout::default();
    let mut placer = Placer { frames, container: 0, y: 0.0, count: 0 };
    let mut pos = 0;
    while pos < n {
        let mut pend = pos;
        while pend < n && !is_terminator(text[pend]) {
            pend += 1;
        }
        let term = if pend >= n {
            0
        } else if text[pend] == 0x0d && pend + 1 < n && text[pend + 1] == 0x0a {
            2
        } else {
            1
        };
        let para = span_at(spans, pos).map(|s| s.para).unwrap_or_default();
        let mut start = pos;
        let mut first = true;
        loop {
            let Some(frame) = placer.frame().copied() else { return out };
            let (_, avail) = available(&frame, &para, first);
            let end = line_end(text, adv, start, pend, avail, para.line_break);
            let last = end == pend;
            let stop = if last { pend + term } else { end };
            let shape = Shape {
                first,
                last,
                at_start: start == 0,
                range: (start, stop),
                width: text_width(text, adv, start, end),
                metrics: metrics(spans, start, end.max(start + 1).min(n), fallback),
            };
            if !placer.fits(shape.height(&para)) {
                if !placer.next() {
                    return out;
                }
                continue;
            }
            let at = placer.take(shape.height(&para));
            out.lines.push(make_line(&frame, &para, &shape, at));
            out.laid = stop as u32;
            start = stop;
            first = false;
            if last {
                break;
            }
        }
        pos = start;
    }
    if n == 0 || is_terminator(text[n - 1]) {
        let para = span_at(spans, n.saturating_sub(1)).map(|s| s.para).unwrap_or_default();
        let metrics = if n == 0 { span_at(spans, 0).map(|s| (s.line_height, s.ascent)).unwrap_or(fallback) } else { metrics(spans, n - 1, n, fallback) };
        let shape = Shape { first: true, last: true, at_start: n == 0, range: (n, n), width: 0.0, metrics };
        out.extra = place(&mut placer, &para, &shape);
    }
    out
}

pub fn union(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        None => b,
        Some(a) => {
            let x0 = a.x.min(b.x);
            let y0 = a.y.min(b.y);
            let x1 = (a.x + a.w).max(b.x + b.w);
            let y1 = (a.y + a.h).max(b.y + b.h);
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        }
    }
}

impl Layout {
    pub fn used_rect(&self, container: usize) -> Rect {
        let mut r: Option<Rect> = None;
        for l in self.lines.iter().chain(self.extra.iter()).filter(|l| l.container == container) {
            r = Some(union(r, l.used));
        }
        r.unwrap_or_default()
    }

    pub fn glyph_range(&self, container: usize) -> (u32, u32) {
        let mut it = self.lines.iter().filter(|l| l.container == container);
        let Some(first) = it.next() else {
            let at = self.lines.iter().filter(|l| l.container < container).map(|l| l.end).max().unwrap_or(0);
            return (at, 0);
        };
        let end = self.lines.iter().filter(|l| l.container == container).map(|l| l.end).max().unwrap_or(first.end);
        (first.start, end - first.start)
    }

    pub fn line_at(&self, glyph: u32) -> Option<&Line> {
        self.lines.iter().find(|l| l.start <= glyph && glyph < l.end)
    }
}

#[derive(Clone, Copy)]
struct Run {
    start: usize,
    end: usize,
    color: Id,
    background: Id,
    size: f32,
    bold: bool,
}

struct Cached {
    text: Vec<u16>,
    adv: Vec<f32>,
    runs: Vec<Run>,
    containers: Vec<Id>,
    layout: Layout,
}

impl Cached {
    fn x_at(&self, line: &Line, glyph: u32) -> f32 {
        let from = line.start as usize;
        let to = (glyph as usize).clamp(from, self.adv.len());
        line.text_x + self.adv[from..to].iter().sum::<f32>()
    }

    fn container_index(&self, c: Id) -> Option<usize> {
        self.containers.iter().position(|x| *x == c)
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ManagerData {
    storage: Id,
    containers: Vec<Id>,
    delegate: Id,
    noncontiguous: bool,
    #[serde(skip)]
    cache: Option<Rc<Cached>>,
}

fn data(m: &mut Machine, this: Id) -> &mut ManagerData {
    ext::<ManagerData>(m, this)
}

pub fn invalidate(m: &mut Machine, this: Id) {
    if let Some(d) = super::ext_get_mut::<ManagerData>(m, this) {
        d.cache = None;
    }
    let delegate = ext_get::<ManagerData>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if delegate != NIL && responds_to(m, delegate, "layoutManagerDidInvalidateLayout:") {
        msg(m, delegate, "layoutManagerDidInvalidateLayout:", &[this]);
    }
}

fn para_of(m: &mut Machine, style: Id) -> Para {
    if style == NIL {
        return Para { align: 4, ..Para::default() };
    }
    let f = |m: &mut Machine, sel: &str| f32::from_bits(msg(m, style, sel, &[]));
    Para {
        align: msg(m, style, "alignment", &[]),
        line_break: msg(m, style, "lineBreakMode", &[]),
        line_spacing: f(m, "lineSpacing"),
        paragraph_spacing: f(m, "paragraphSpacing"),
        spacing_before: f(m, "paragraphSpacingBefore"),
        first_head: f(m, "firstLineHeadIndent"),
        head: f(m, "headIndent"),
        tail: f(m, "tailIndent"),
        min_line: f(m, "minimumLineHeight"),
        max_line: f(m, "maximumLineHeight"),
    }
}

fn default_font(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "UIFont");
    super::font::make_font(m, cls, 12.0, false, "Helvetica")
}

fn build(m: &mut Machine, this: Id) -> Cached {
    let (storage, containers) = {
        let d = data(m, this);
        (d.storage, d.containers.clone())
    };
    let text: Vec<u16> = if storage == NIL {
        Vec::new()
    } else {
        let s = msg(m, storage, "string", &[]);
        if s == NIL { Vec::new() } else { to_rust(m, s).encode_utf16().collect() }
    };
    let mut runs = Vec::new();
    let mut spans = Vec::new();
    let mut adv = vec![0.0; text.len()];
    let range = m.heap.alloc(8);
    let mut i = 0;
    while i < text.len() {
        m.mem_mut().write_u32(range, i as u32);
        m.mem_mut().write_u32(range + 4, (text.len() - i) as u32);
        let attrs = msg(m, storage, "attributesAtIndex:effectiveRange:", &[i as u32, range]);
        let (loc, len) = (m.mem().read_u32(range) as usize, m.mem().read_u32(range + 4) as usize);
        let end = if loc <= i && loc + len > i { (loc + len).min(text.len()) } else { i + 1 };
        let get = |m: &mut Machine, key: &str| if attrs == NIL { NIL } else { crate::foundation::dictionary::get_str(m, attrs, key) };
        let font = match get(m, "NSFont") {
            NIL => default_font(m),
            f => f,
        };
        let color = get(m, "NSColor");
        let background = get(m, "NSBackgroundColor");
        let style = get(m, "NSParagraphStyle");
        let para = para_of(m, style);
        let (size, bold) = super::label::font_metrics(m, font);
        let a = super::text::advances(&text[i..end], size, bold);
        adv[i..end].copy_from_slice(&a);
        runs.push(Run { start: i, end, color, background, size, bold });
        spans.push(Span { start: i, end, line_height: super::strings::line_height(size, bold), ascent: super::text::ascent(size, bold), para });
        i = end;
    }
    m.heap.free(range);
    let frames: Vec<Frame> = containers.iter().map(|c| super::textkit::container_frame(m, *c)).collect();
    let fallback = (super::strings::line_height(12.0, false), super::text::ascent(12.0, false));
    let layout = lay_out(&text, &adv, &spans, &frames, fallback);
    Cached { text, adv, runs, containers, layout }
}

fn cached(m: &mut Machine, this: Id) -> Rc<Cached> {
    if let Some(c) = data(m, this).cache.clone() {
        return c;
    }
    let c = Rc::new(build(m, this));
    data(m, this).cache = Some(c.clone());
    let delegate = data(m, this).delegate;
    if delegate != NIL && responds_to(m, delegate, "layoutManager:didCompleteLayoutForTextContainer:atEnd:") {
        let laid_all = c.layout.laid as usize >= c.text.len();
        for (i, container) in c.containers.iter().enumerate() {
            let has = c.layout.lines.iter().chain(c.layout.extra.iter()).any(|l| l.container == i);
            let at_end = laid_all && !c.layout.lines.iter().chain(c.layout.extra.iter()).any(|l| l.container > i);
            if has || at_end {
                msg(m, delegate, "layoutManager:didCompleteLayoutForTextContainer:atEnd:", &[this, *container, at_end as u32]);
            }
        }
    }
    c
}

fn i_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    data(m, this);
    m.ret_u32(this);
}

fn i_text_storage(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).storage;
    m.ret_u32(r);
}

fn i_set_text_storage(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    data(m, this).storage = s;
    invalidate(m, this);
}

fn i_replace_text_storage(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let old = data(m, this).storage;
    if old == s {
        return;
    }
    objc::retain(m, this);
    if old != NIL {
        msg(m, old, "removeLayoutManager:", &[this]);
    }
    if s != NIL {
        msg(m, s, "addLayoutManager:", &[this]);
    }
    objc::release(m, this);
}

fn i_text_containers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = data(m, this).containers.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn insert_container(m: &mut Machine, this: Id, c: Id, at: usize) {
    if c == NIL || data(m, this).containers.contains(&c) {
        return;
    }
    objc::retain(m, c);
    let d = data(m, this);
    let at = at.min(d.containers.len());
    d.containers.insert(at, c);
    super::textkit::set_container_layout_manager(m, c, this);
    invalidate(m, this);
}

fn i_add_text_container(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    insert_container(m, this, c, usize::MAX);
}

fn i_insert_text_container(m: &mut Machine) {
    let (this, _sel, c, at): (Id, Sel, Id, u32) = m.args();
    let n = data(m, this).containers.len();
    if at as usize > n {
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSLayoutManager insertTextContainer:atIndex:]: index {at} beyond bounds [0 .. {n}]"));
    }
    insert_container(m, this, c, at as usize);
}

fn i_remove_text_container(m: &mut Machine) {
    let (this, _sel, at): (Id, Sel, u32) = m.args();
    let n = data(m, this).containers.len();
    if at as usize >= n {
        objc::raise_exception(m, "NSRangeException", &format!("*** -[NSLayoutManager removeTextContainerAtIndex:]: index {at} beyond bounds [0 .. {}]", n.saturating_sub(1)));
    }
    let c = data(m, this).containers.remove(at as usize);
    super::textkit::set_container_layout_manager(m, c, NIL);
    objc::release(m, c);
    invalidate(m, this);
}

fn i_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn i_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
}

fn i_number_of_glyphs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let storage = data(m, this).storage;
    let r = if storage == NIL { 0 } else { msg(m, storage, "length", &[]) };
    m.ret_u32(r);
}

fn i_ensure_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    cached(m, this);
}

fn i_used_rect(m: &mut Machine) {
    let (dest, (this, _sel, c)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = cached(m, this);
    let r = k.container_index(c).map(|i| k.layout.used_rect(i)).unwrap_or_default();
    m.ret_struct(dest, r);
}

fn i_glyph_range_for_container(m: &mut Machine) {
    let (dest, (this, _sel, c)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = cached(m, this);
    let r = k.container_index(c).map(|i| k.layout.glyph_range(i)).unwrap_or((NOT_FOUND, 0));
    m.ret_words(dest, &[r.0, r.1]);
}

fn bounding_rect(k: &Cached, loc: u32, len: u32, container: usize) -> Rect {
    let end = loc.saturating_add(len);
    let mut r: Option<Rect> = None;
    for l in k.layout.lines.iter().filter(|l| l.container == container) {
        let (a, b) = (loc.max(l.start), end.min(l.end));
        let touches = if len == 0 { l.start <= loc && loc < l.end } else { a < b };
        if !touches {
            continue;
        }
        let x0 = k.x_at(l, a);
        let x1 = if len == 0 { x0 } else { k.x_at(l, b) };
        r = Some(union(r, Rect::new(x0, l.rect.y, x1 - x0, l.rect.h)));
    }
    r.unwrap_or_default()
}

fn i_bounding_rect(m: &mut Machine) {
    let (dest, (this, _sel, loc, len, c)): (GuestPtr, (Id, Sel, u32, u32, Id)) = m.args_stret();
    let k = cached(m, this);
    let r = k.container_index(c).map(|i| bounding_rect(&k, loc, len, i)).unwrap_or_default();
    m.ret_struct(dest, r);
}

fn write_range(m: &mut Machine, ptr: GuestPtr, r: (u32, u32)) {
    if ptr != 0 {
        m.mem_mut().write_u32(ptr, r.0);
        m.mem_mut().write_u32(ptr + 4, r.1);
    }
}

fn line_for(m: &mut Machine, this: Id, glyph: u32, out: GuestPtr) -> (Rc<Cached>, Option<Line>) {
    let k = cached(m, this);
    let line = k.layout.line_at(glyph).cloned();
    let r = line.as_ref().map(|l| (l.start, l.end - l.start)).unwrap_or((0, 0));
    write_range(m, out, r);
    (k, line)
}

fn i_line_fragment_rect(m: &mut Machine) {
    let (dest, (this, _sel, glyph, out)): (GuestPtr, (Id, Sel, u32, GuestPtr)) = m.args_stret();
    let (_, line) = line_for(m, this, glyph, out);
    m.ret_struct(dest, line.map(|l| l.rect).unwrap_or_default());
}

fn i_line_fragment_used_rect(m: &mut Machine) {
    let (dest, (this, _sel, glyph, out)): (GuestPtr, (Id, Sel, u32, GuestPtr)) = m.args_stret();
    let (_, line) = line_for(m, this, glyph, out);
    m.ret_struct(dest, line.map(|l| l.used).unwrap_or_default());
}

fn i_container_for_glyph(m: &mut Machine) {
    let (this, _sel, glyph, out): (Id, Sel, u32, GuestPtr) = m.args();
    let k = cached(m, this);
    let r = match k.layout.line_at(glyph) {
        Some(l) => {
            let i = l.container;
            write_range(m, out, k.layout.glyph_range(i));
            k.containers[i]
        }
        None => {
            write_range(m, out, (0, 0));
            NIL
        }
    };
    m.ret_u32(r);
}

fn i_identity_range(m: &mut Machine) {
    let (dest, (_this, _sel, loc, len, actual)): (GuestPtr, (Id, Sel, u32, u32, GuestPtr)) = m.args_stret();
    write_range(m, actual, (loc, len));
    m.ret_words(dest, &[loc, len]);
}

fn i_identity_index(m: &mut Machine) {
    let (_this, _sel, i): (Id, Sel, u32) = m.args();
    m.ret_u32(i);
}

fn i_location_for_glyph(m: &mut Machine) {
    let (dest, (this, _sel, glyph)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let k = cached(m, this);
    let p = match k.layout.line_at(glyph) {
        Some(l) => Point { x: k.x_at(l, glyph), y: l.baseline },
        None => Point { x: 0.0, y: 0.0 },
    };
    m.ret_struct(dest, p);
}

fn index_for_point(k: &Cached, container: usize, p: Point) -> (u32, f32) {
    let lines: Vec<&Line> = k.layout.lines.iter().filter(|l| l.container == container).collect();
    let Some(line) = lines.iter().find(|l| p.y < l.rect.y + l.rect.h).or(lines.last()).copied() else {
        return (k.text.len() as u32, 0.0);
    };
    let mut x = line.text_x;
    let mut g = line.start;
    while g < line.end {
        let u = k.text[g as usize];
        if is_terminator(u) {
            break;
        }
        let w = k.adv[g as usize];
        if p.x < x + w {
            let frac = if w > 0.0 { ((p.x - x) / w).clamp(0.0, 1.0) } else { 0.0 };
            return (g, frac);
        }
        x += w;
        g += 1;
    }
    let last = if g > line.start { g - 1 } else { g };
    (last, 1.0)
}

fn i_glyph_index_for_point(m: &mut Machine) {
    let (this, _sel, x, y, c): (Id, Sel, f32, f32, Id) = m.args();
    let k = cached(m, this);
    let r = k.container_index(c).map(|i| index_for_point(&k, i, Point { x, y }).0).unwrap_or(0);
    m.ret_u32(r);
}

fn i_character_index_for_point(m: &mut Machine) {
    let (this, _sel, x, y, c, frac_out): (Id, Sel, f32, f32, Id, GuestPtr) = m.args();
    let k = cached(m, this);
    let (r, frac) = k.container_index(c).map(|i| index_for_point(&k, i, Point { x, y })).unwrap_or((0, 0.0));
    if frac_out != 0 {
        m.mem_mut().write_f32(frac_out, frac);
    }
    m.ret_u32(r);
}

fn i_extra_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let k = cached(m, this);
    m.ret_struct(dest, k.layout.extra.as_ref().map(|l| l.rect).unwrap_or_default());
}

fn i_extra_used_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let k = cached(m, this);
    m.ret_struct(dest, k.layout.extra.as_ref().map(|l| l.used).unwrap_or_default());
}

fn i_extra_container(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let k = cached(m, this);
    let r = k.layout.extra.as_ref().map(|l| k.containers[l.container]).unwrap_or(NIL);
    m.ret_u32(r);
}

fn i_first_unlaid(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let k = cached(m, this);
    m.ret_u32(k.layout.laid);
}

fn i_invalidate_layout(m: &mut Machine) {
    let (this, _sel, loc, len, actual): (Id, Sel, u32, u32, GuestPtr) = m.args();
    write_range(m, actual, (loc, len));
    invalidate(m, this);
}

fn i_invalidate_glyphs(m: &mut Machine) {
    let (this, _sel, loc, len, delta, actual): (Id, Sel, u32, u32, i32, GuestPtr) = m.args();
    write_range(m, actual, (loc, (len as i64 + delta as i64).max(0) as u32));
    invalidate(m, this);
}

fn redisplay(m: &mut Machine, this: Id) {
    for c in data(m, this).containers.clone() {
        let v = super::textkit::container_view(m, c);
        if v != NIL {
            super::view::set_needs_display(m, v);
        }
    }
}

fn i_invalidate_display(m: &mut Machine) {
    let (this, _sel, _loc, _len): (Id, Sel, u32, u32) = m.args();
    redisplay(m, this);
}

fn i_noncontiguous(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).noncontiguous;
    m.ret_bool(r);
}

fn i_set_noncontiguous(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).noncontiguous = v;
}

fn i_has_noncontiguous(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn i_process_editing(m: &mut Machine) {
    let (this, _sel, storage, _mask, _loc, _len, _delta, _iloc, _ilen): (Id, Sel, Id, u32, u32, u32, i32, u32, u32) = m.args();
    invalidate(m, this);
    let text = if storage == NIL { String::new() } else {
        let s = msg(m, storage, "string", &[]);
        if s == NIL { String::new() } else { to_rust(m, s) }
    };
    for c in data(m, this).containers.clone() {
        let v = super::textkit::container_view(m, c);
        if v != NIL {
            super::textinput::adopt_storage_text(m, v, &text);
        }
    }
}

fn segments(k: &Cached, loc: u32, len: u32) -> Vec<(Line, usize, usize, Run)> {
    let end = loc.saturating_add(len) as usize;
    let mut out = Vec::new();
    for l in &k.layout.lines {
        let a = (l.start as usize).max(loc as usize);
        let b = (l.end as usize).min(end);
        if a >= b {
            continue;
        }
        for r in k.runs.iter().filter(|r| r.start < b && r.end > a) {
            let s = a.max(r.start);
            let mut e = b.min(r.end);
            while e > s && is_terminator(k.text[e - 1]) {
                e -= 1;
            }
            if s < e {
                out.push((l.clone(), s, e, *r));
            }
        }
    }
    out
}

fn i_draw_glyphs(m: &mut Machine) {
    let (this, _sel, loc, len, x, y): (Id, Sel, u32, u32, f32, f32) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let k = cached(m, this);
    let saved = crate::frameworks::cg::fill_rgba(m, ctx);
    for (l, s, e, r) in segments(&k, loc, len) {
        let c = if r.color == NIL { super::color::ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } } else { super::color::color_of(m, r.color) };
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
        let piece = String::from_utf16_lossy(&k.text[s..e]);
        let px = x + k.x_at(&l, s as u32);
        let py = y + l.rect.y + l.baseline - super::text::ascent(r.size, r.bold);
        crate::frameworks::cg::draw_text_line(m, ctx, &piece, r.size, r.bold, Point { x: px, y: py });
    }
    if let Some(f) = saved {
        crate::frameworks::cg::set_fill_rgba(m, ctx, f);
    }
}

fn i_draw_background(m: &mut Machine) {
    let (this, _sel, loc, len, x, y): (Id, Sel, u32, u32, f32, f32) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let k = cached(m, this);
    let saved = crate::frameworks::cg::fill_rgba(m, ctx);
    for (l, s, e, r) in segments(&k, loc, len) {
        if r.background == NIL {
            continue;
        }
        let c = super::color::color_of(m, r.background);
        crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
        let x0 = k.x_at(&l, s as u32);
        let x1 = k.x_at(&l, e as u32);
        crate::frameworks::cg::fill_rect_current(m, ctx, Rect::new(x + x0, y + l.used.y, x1 - x0, l.used.h));
    }
    if let Some(f) = saved {
        crate::frameworks::cg::set_fill_rgba(m, ctx, f);
    }
}

fn i_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ManagerData>(m, this) {
        for c in d.containers {
            super::textkit::set_container_layout_manager(m, c, NIL);
            objc::release(m, c);
        }
    }
    let cls = objc::class_named(m, "NSObject");
    if let Some(imp) = m.objc.lookup_imp(cls, sel) {
        objc::call_imp(m, imp, &[this, sel]);
    }
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSLayoutManager",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("init", i_init),
        ("textStorage", i_text_storage),
        ("setTextStorage:", i_set_text_storage),
        ("replaceTextStorage:", i_replace_text_storage),
        ("textContainers", i_text_containers),
        ("addTextContainer:", i_add_text_container),
        ("insertTextContainer:atIndex:", i_insert_text_container),
        ("removeTextContainerAtIndex:", i_remove_text_container),
        ("delegate", i_delegate),
        ("setDelegate:", i_set_delegate),
        ("numberOfGlyphs", i_number_of_glyphs),
        ("ensureLayoutForTextContainer:", i_ensure_layout),
        ("ensureLayoutForGlyphRange:", i_ensure_layout),
        ("ensureLayoutForCharacterRange:", i_ensure_layout),
        ("ensureGlyphsForGlyphRange:", i_ensure_layout),
        ("ensureGlyphsForCharacterRange:", i_ensure_layout),
        ("usedRectForTextContainer:", i_used_rect),
        ("glyphRangeForTextContainer:", i_glyph_range_for_container),
        ("boundingRectForGlyphRange:inTextContainer:", i_bounding_rect),
        ("lineFragmentRectForGlyphAtIndex:effectiveRange:", i_line_fragment_rect),
        ("lineFragmentUsedRectForGlyphAtIndex:effectiveRange:", i_line_fragment_used_rect),
        ("textContainerForGlyphAtIndex:effectiveRange:", i_container_for_glyph),
        ("glyphRangeForCharacterRange:actualCharacterRange:", i_identity_range),
        ("characterRangeForGlyphRange:actualGlyphRange:", i_identity_range),
        ("glyphIndexForCharacterAtIndex:", i_identity_index),
        ("characterIndexForGlyphAtIndex:", i_identity_index),
        ("locationForGlyphAtIndex:", i_location_for_glyph),
        ("glyphIndexForPoint:inTextContainer:", i_glyph_index_for_point),
        ("characterIndexForPoint:inTextContainer:fractionOfDistanceBetweenInsertionPoints:", i_character_index_for_point),
        ("extraLineFragmentRect", i_extra_rect),
        ("extraLineFragmentUsedRect", i_extra_used_rect),
        ("extraLineFragmentTextContainer", i_extra_container),
        ("firstUnlaidGlyphIndex", i_first_unlaid),
        ("firstUnlaidCharacterIndex", i_first_unlaid),
        ("invalidateLayoutForCharacterRange:actualCharacterRange:", i_invalidate_layout),
        ("invalidateGlyphsForCharacterRange:changeInLength:actualCharacterRange:", i_invalidate_glyphs),
        ("invalidateDisplayForCharacterRange:", i_invalidate_display),
        ("invalidateDisplayForGlyphRange:", i_invalidate_display),
        ("allowsNonContiguousLayout", i_noncontiguous),
        ("setAllowsNonContiguousLayout:", i_set_noncontiguous),
        ("hasNonContiguousLayout", i_has_noncontiguous),
        ("processEditingForTextStorage:edited:range:changeInLength:invalidatedRange:", i_process_editing),
        ("drawGlyphsForGlyphRange:atPoint:", i_draw_glyphs),
        ("drawBackgroundForGlyphRange:atPoint:", i_draw_background),
        ("dealloc", i_dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn frame(w: f32, max_lines: u32) -> Frame {
        Frame { w, h: f32::MAX, padding: 5.0, max_lines }
    }

    fn uniform(text: &str, para: Para) -> (Vec<u16>, Vec<f32>, Vec<Span>) {
        let t: Vec<u16> = text.encode_utf16().collect();
        let adv = vec![10.0; t.len()];
        let spans = vec![Span { start: 0, end: t.len(), line_height: 10.0, ascent: 8.0, para }];
        (t, adv, spans)
    }

    #[test]
    fn words_wrap_and_a_trailing_newline_leaves_an_extra_fragment() {
        let (t, adv, spans) = uniform("aa bb cc\n", Para::default());
        let l = lay_out(&t, &adv, &spans, &[frame(60.0, 0)], (10.0, 8.0));
        assert_eq!(l.lines.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(), vec![(0, 6), (6, 9)]);
        assert_eq!(l.lines[0].used, Rect::new(0.0, 0.0, 60.0, 10.0));
        assert_eq!(l.lines[1].used, Rect::new(0.0, 10.0, 30.0, 10.0));
        let extra = l.extra.clone().expect("extra fragment");
        assert_eq!((extra.start, extra.end, extra.rect.y), (9, 9, 20.0));
        assert_eq!(l.used_rect(0), Rect::new(0.0, 0.0, 60.0, 30.0));
        assert_eq!(l.glyph_range(0), (0, 9));
        assert_eq!(l.laid, 9);
    }

    #[test]
    fn long_words_break_between_characters() {
        let (t, adv, spans) = uniform("abcdefgh", Para::default());
        let l = lay_out(&t, &adv, &spans, &[frame(40.0, 0)], (10.0, 8.0));
        assert_eq!(l.lines.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(), vec![(0, 3), (3, 6), (6, 8)]);
        assert!(l.extra.is_none());
    }

    #[test]
    fn line_limits_move_text_into_the_next_container() {
        let (t, adv, spans) = uniform("aa bb cc", Para::default());
        let l = lay_out(&t, &adv, &spans, &[frame(60.0, 1), frame(60.0, 0)], (10.0, 8.0));
        assert_eq!(l.glyph_range(0), (0, 6));
        assert_eq!(l.glyph_range(1), (6, 2));
        assert_eq!(l.lines[1].rect.y, 0.0);
        let only = lay_out(&t, &adv, &spans, &[frame(60.0, 1)], (10.0, 8.0));
        assert_eq!(only.laid, 6);
    }

    #[test]
    fn alignment_and_spacing_shape_the_fragments() {
        let para = Para { align: 1, line_spacing: 2.0, paragraph_spacing: 4.0, ..Para::default() };
        let (t, adv, spans) = uniform("ab\ncd", para);
        let l = lay_out(&t, &adv, &spans, &[frame(60.0, 0)], (10.0, 8.0));
        assert_eq!(l.lines[0].text_x, 20.0);
        assert_eq!(l.lines[0].used.x, 15.0);
        assert_eq!(l.lines[0].rect.h, 16.0);
        assert_eq!(l.lines[1].rect.y, 16.0);
        assert_eq!(l.lines[0].baseline, 8.0);
    }

    fn used_rect(b: &mut Bench, lm: Id, c: Id) -> Rect {
        let out = b.alloc(16);
        let sel = objc::sel(&mut b.m, "usedRectForTextContainer:");
        objc::msg_send_stret(&mut b.m, out, lm, sel, &[c]);
        let f = |o: u32| f32::from_bits(b.read_u32(out + o));
        Rect::new(f(0), f(4), f(8), f(12))
    }

    fn glyph_range(b: &mut Bench, lm: Id, c: Id) -> (u32, u32) {
        let out = b.alloc(8);
        let sel = objc::sel(&mut b.m, "glyphRangeForTextContainer:");
        objc::msg_send_stret(&mut b.m, out, lm, sel, &[c]);
        (b.read_u32(out), b.read_u32(out + 4))
    }

    #[test]
    fn layout_manager_measures_its_text_storage_and_follows_edits() {
        let mut b = Bench::new();
        let font = b.class_msg("UIFont", "systemFontOfSize:", &[17f32.to_bits()]);
        let key = b.string("NSFont");
        let attrs = crate::foundation::dictionary::new_dict(&mut b.m, &[(key, font)]);
        let s = b.string("Hello");
        let storage = b.class_msg("NSTextStorage", "alloc", &[]);
        let storage = b.msg(storage, "initWithString:attributes:", &[s, attrs]);
        let lm = b.class_msg("NSLayoutManager", "alloc", &[]);
        let lm = b.msg(lm, "init", &[]);
        let c = b.class_msg("NSTextContainer", "alloc", &[]);
        let c = b.msg(c, "initWithSize:", &[1000f32.to_bits(), f32::MAX.to_bits()]);
        b.msg(storage, "addLayoutManager:", &[lm]);
        b.msg(lm, "addTextContainer:", &[c]);
        assert_eq!(b.msg(lm, "textStorage", &[]), storage);
        assert_eq!(b.msg(c, "layoutManager", &[]), lm);
        b.msg(lm, "ensureLayoutForTextContainer:", &[c]);
        let lh = super::super::strings::line_height(17.0, false);
        let one = used_rect(&mut b, lm, c);
        assert_eq!(one.h, lh);
        assert!(one.w > 10.0);
        let more = b.string("\nWorld");
        b.msg(storage, "replaceCharactersInRange:withString:", &[5, 0, more]);
        assert_eq!(used_rect(&mut b, lm, c).h, 2.0 * lh);
        assert_eq!(glyph_range(&mut b, lm, c), (0, 11));
        assert_eq!(b.msg(lm, "numberOfGlyphs", &[]), 11);
        b.msg(storage, "removeLayoutManager:", &[lm]);
        assert_eq!(b.msg(lm, "textStorage", &[]), NIL);
        assert_eq!(glyph_range(&mut b, lm, c), (0, 0));
    }

    #[test]
    fn text_view_storage_and_text_stay_in_step() {
        let mut b = Bench::new();
        let v = b.class_msg("UITextView", "alloc", &[]);
        let v = b.msg(v, "initWithFrame:", &[0, 0, 200f32.to_bits(), 100f32.to_bits()]);
        let t = b.string("abc");
        b.msg(v, "setText:", &[t]);
        let storage = b.msg(v, "textStorage", &[]);
        assert_eq!(b.msg(storage, "length", &[]), 3);
        let lm = b.msg(v, "layoutManager", &[]);
        assert_eq!(b.msg(lm, "textStorage", &[]), storage);
        let containers = b.msg(lm, "textContainers", &[]);
        let first = b.msg(containers, "objectAtIndex:", &[0]);
        assert_eq!(b.msg(v, "textContainer", &[]), first);
        let x = b.string("XY");
        b.msg(storage, "replaceCharactersInRange:withString:", &[1, 1, x]);
        let text = b.msg(v, "text", &[]);
        assert_eq!(b.to_string(text).as_deref(), Some("aXYc"));
        let t2 = b.string("new");
        b.msg(v, "setText:", &[t2]);
        let s = b.msg(storage, "string", &[]);
        assert_eq!(b.to_string(s).as_deref(), Some("new"));
    }
}

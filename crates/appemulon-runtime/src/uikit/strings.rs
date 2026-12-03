use super::geometry::{Point, Rect, Size};
use super::label::font_metrics;
use crate::foundation::string::to_rust;
use crate::objc::{Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn line_height(size: f32, bold: bool) -> f32 {
    super::text::measure("Ag", size, bold).map(|x| x.1).unwrap_or(size * 1.2)
}

pub fn text_width(s: &str, size: f32, bold: bool) -> f32 {
    width_of(s, size, bold)
}

fn width_of(s: &str, size: f32, bold: bool) -> f32 {
    super::text::measure(s, size, bold).map(|x| x.0).unwrap_or(s.chars().count() as f32 * size * 0.5)
}

pub fn layout(text: &str, size: f32, bold: bool, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        if max_w == f32::MAX || max_w <= 0.0 {
            lines.push(para.to_string());
            continue;
        }
        let mut cur = String::new();
        for word in para.split(' ') {
            let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if width_of(&trial, size, bold) > max_w && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = trial;
            }
        }
        lines.push(cur);
    }
    lines
}

fn measure_block(text: &str, font: Id, m: &Machine, max_w: f32, max_h: f32) -> Size {
    let (size, bold) = font_metrics(m, font);
    let lh = line_height(size, bold);
    let lines = layout(text, size, bold, max_w);
    let mut w: f32 = 0.0;
    let mut h = 0.0;
    for l in &lines {
        if h + lh > max_h && h > 0.0 {
            break;
        }
        w = w.max(width_of(l, size, bold));
        h += lh;
    }
    Size { w: w.ceil().min(max_w), h: h.ceil() }
}

pub fn size_with_font(m: &mut Machine) {
    let (dest, (this, _sel, font)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let s = to_rust(m, this);
    let r = measure_block(&s, font, m, f32::MAX, f32::MAX);
    m.ret_struct(dest, r);
}

pub fn size_with_font_constrained(m: &mut Machine) {
    let (dest, (this, _sel, font, cs)): (GuestPtr, (Id, Sel, Id, Size)) = m.args_stret();
    let s = to_rust(m, this);
    let r = measure_block(&s, font, m, cs.w, cs.h);
    m.ret_struct(dest, r);
}

pub fn size_with_font_for_width(m: &mut Machine) {
    let (dest, (this, _sel, font, w, _mode)): (GuestPtr, (Id, Sel, Id, f32, i32)) = m.args_stret();
    let s = to_rust(m, this);
    let (size, bold) = font_metrics(m, font);
    let first = s.lines().next().unwrap_or("").to_string();
    let r = Size { w: width_of(&first, size, bold).min(w).ceil(), h: line_height(size, bold).ceil() };
    m.ret_struct(dest, r);
}

fn shrunk_size(text: &str, size: f32, bold: bool, min: f32, w: f32) -> f32 {
    let floor = if min > 0.0 { min.min(size) } else { size };
    let mut actual = size;
    while actual > floor && width_of(text, actual, bold) > w {
        actual = (actual - 1.0).max(floor);
    }
    actual
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").to_string()
}

pub fn size_with_font_min_size(m: &mut Machine) {
    let (dest, (this, _sel, font, min, actual_out, w, _mode)): (GuestPtr, (Id, Sel, Id, f32, GuestPtr, f32, i32)) = m.args_stret();
    let first = first_line(&to_rust(m, this));
    let (size, bold) = font_metrics(m, font);
    let actual = shrunk_size(&first, size, bold, min, w);
    if actual_out != 0 {
        m.mem_mut().write_u32(actual_out, actual.to_bits());
    }
    let r = Size { w: width_of(&first, actual, bold).min(w).ceil(), h: line_height(actual, bold).ceil() };
    m.ret_struct(dest, r);
}

pub fn draw_at_point_for_width_min_size(m: &mut Machine) {
    let (dest, (this, _sel, p, w, font, min, actual_out, _mode, _baseline)): (GuestPtr, (Id, Sel, Point, f32, Id, f32, GuestPtr, i32, i32)) = m.args_stret();
    let first = first_line(&to_rust(m, this));
    let (size, bold) = font_metrics(m, font);
    let actual = shrunk_size(&first, size, bold, min, w);
    if actual_out != 0 {
        m.mem_mut().write_u32(actual_out, actual.to_bits());
    }
    let line = fit_line(&first, actual, bold, w, false);
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx != NIL {
        crate::frameworks::cg::draw_text_line(m, ctx, &line, actual, bold, p);
    }
    let r = Size { w: width_of(&line, actual, bold).min(w).ceil(), h: line_height(actual, bold).ceil() };
    m.ret_struct(dest, r);
}

fn draw_lines(m: &mut Machine, text: &str, font: Id, rect: Rect, align: i32) -> Size {
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    let (size, bold) = font_metrics(m, font);
    let lh = line_height(size, bold);
    let lines = layout(text, size, bold, rect.w);
    let mut y = rect.y;
    let mut maxw: f32 = 0.0;
    for l in &lines {
        if y + lh > rect.y + rect.h + 0.5 && y > rect.y {
            break;
        }
        let lw = width_of(l, size, bold);
        maxw = maxw.max(lw);
        let x = match align {
            1 => rect.x + (rect.w - lw) / 2.0,
            2 => rect.x + rect.w - lw,
            _ => rect.x,
        };
        if ctx != NIL {
            crate::frameworks::cg::draw_text_line(m, ctx, l, size, bold, Point { x, y });
        }
        y += lh;
    }
    Size { w: maxw.ceil(), h: (y - rect.y).ceil() }
}

fn fit_line(line: &str, size: f32, bold: bool, max_w: f32, force_ellipsis: bool) -> String {
    if !force_ellipsis && width_of(line, size, bold) <= max_w {
        return line.to_string();
    }
    let mut chars: Vec<char> = line.chars().collect();
    loop {
        let candidate: String = chars.iter().collect::<String>() + "\u{2026}";
        if chars.is_empty() || width_of(&candidate, size, bold) <= max_w {
            return candidate;
        }
        chars.pop();
    }
}

pub fn draw_text_block(m: &mut Machine, ctx: Id, text: &str, font: Id, rect: Rect, align: i32, max_lines: i32, vcenter: bool) {
    let (size, bold) = if font == NIL { (17.0, false) } else { font_metrics(m, font) };
    let lh = line_height(size, bold);
    let mut lines = layout(text, size, bold, if max_lines == 1 { f32::MAX } else { rect.w });
    let fit_lines = if max_lines > 0 { max_lines as usize } else { ((rect.h / lh).floor() as usize).max(1) };
    let truncated = lines.len() > fit_lines;
    lines.truncate(fit_lines);
    let count = lines.len();
    if let Some(last) = lines.last_mut() {
        *last = fit_line(last, size, bold, rect.w, truncated);
    }
    for l in lines.iter_mut().take(count.saturating_sub(1)) {
        *l = fit_line(l, size, bold, rect.w, false);
    }
    let total = lh * count as f32;
    let mut y = if vcenter { rect.y + (rect.h - total) / 2.0 } else { rect.y };
    for l in &lines {
        let lw = width_of(l, size, bold);
        let x = match align {
            1 => rect.x + (rect.w - lw) / 2.0,
            2 => rect.x + rect.w - lw,
            _ => rect.x,
        };
        crate::frameworks::cg::draw_text_line(m, ctx, l, size, bold, Point { x, y });
        y += lh;
    }
}

pub fn measure_text_block(m: &Machine, text: &str, font: Id, max_w: f32, max_h: f32) -> Size {
    measure_block(text, font, m, max_w, max_h)
}

pub fn text_size(m: &Machine, text: &str, font: Id) -> Size {
    let (size, bold) = if font == NIL { (17.0, false) } else { font_metrics(m, font) };
    Size { w: width_of(text, size, bold), h: line_height(size, bold) }
}

pub fn draw_at_point_with_font(m: &mut Machine) {
    let (dest, (this, _sel, p, font)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let s = to_rust(m, this);
    let r = draw_lines(m, &s, font, Rect::new(p.x, p.y, f32::MAX, f32::MAX), 0);
    m.ret_struct(dest, r);
}

pub fn draw_in_rect_with_font(m: &mut Machine) {
    let (dest, (this, _sel, rect, font)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let s = to_rust(m, this);
    let r = draw_lines(m, &s, font, rect, 0);
    m.ret_struct(dest, r);
}

pub fn draw_in_rect_with_font_mode(m: &mut Machine) {
    let (dest, (this, _sel, rect, font, _mode)): (GuestPtr, (Id, Sel, Rect, Id, i32)) = m.args_stret();
    let s = to_rust(m, this);
    let r = draw_lines(m, &s, font, rect, 0);
    m.ret_struct(dest, r);
}

pub fn draw_in_rect_with_font_aligned(m: &mut Machine) {
    let (dest, (this, _sel, rect, font, _mode, align)): (GuestPtr, (Id, Sel, Rect, Id, i32, i32)) = m.args_stret();
    let s = to_rust(m, this);
    let r = draw_lines(m, &s, font, rect, align);
    m.ret_struct(dest, r);
}

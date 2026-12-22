use crate::canvas::{faded, solid, Image, Paint, BUTTON_FG, FG, LINE, MUTED, OUTLINE, SURFACE, SURFACE_HOVER, WHITE};
use crate::controls::{Hit, PanelView, Side};
use crate::text::{body, caps, ellipsize, measure, title, Style};

const MARGIN: f32 = 12.0;
const MAX_WIDTH: f32 = 680.0;
const MIN_ROWS: usize = 4;
const SHRINK: [f32; 6] = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5];
const BUTTONS: [(Hit, &str); 4] = [(Hit::AddTouch, "+ Touch"), (Hit::AddStick, "+ Joystick"), (Hit::Reset, "Reset"), (Hit::Close, "Close")];

#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub unit: f32,
    pub pad: usize,
    pub row_h: usize,
    pub title_y: usize,
    pub header_y: usize,
    pub header_h: usize,
    pub gap: usize,
    pub cols: [(usize, usize); 4],
    pub list_y: usize,
    pub visible: usize,
    pub note_y: usize,
    pub note_h: usize,
    pub button_h: usize,
    pub buttons: Vec<(Hit, usize, usize, usize)>,
}

fn px(v: f32) -> usize {
    v.round().max(1.0) as usize
}

fn row_style(u: f32) -> Style {
    body(13.0 * u)
}

fn note_style(u: f32) -> Style {
    body(12.5 * u)
}

fn header_style(u: f32) -> Style {
    caps(10.0 * u)
}

fn button_style(u: f32) -> Style {
    caps(10.5 * u)
}

fn title_style(u: f32) -> Style {
    title(14.0 * u)
}

fn place_buttons(u: f32, w: usize, pad: usize, bottom: usize, button_h: usize) -> (Vec<(Hit, usize, usize, usize)>, usize) {
    let inner = px(18.0 * u);
    let spacing = px(8.0 * u);
    let content = w.saturating_sub(2 * pad);
    let mut lines: Vec<Vec<(Hit, usize)>> = vec![Vec::new()];
    let mut used = 0;
    for (hit, label) in BUTTONS {
        let bw = measure(button_style(u), label).ceil() as usize + 2 * inner;
        let line = lines.len() - 1;
        if !lines[line].is_empty() && used + spacing + bw > content {
            lines.push(Vec::new());
            used = 0;
        }
        let line = lines.len() - 1;
        used += if lines[line].is_empty() { bw } else { spacing + bw };
        lines[line].push((hit, bw));
    }
    let n = lines.len();
    let top = bottom.saturating_sub(n * button_h + (n - 1) * spacing);
    let mut out = Vec::new();
    for (li, line) in lines.iter().enumerate() {
        let y = top + li * (button_h + spacing);
        let mut x = pad;
        for (hit, bw) in line {
            let bx = if *hit == Hit::Close { w.saturating_sub(pad + bw).max(x) } else { x };
            out.push((*hit, bx, y, *bw));
            x = bx + bw + spacing;
        }
    }
    (out, top)
}

fn sized(area: (usize, usize), u: f32, rows: usize) -> Geometry {
    let full = laid_out(area, u, None);
    let want = rows.max(MIN_ROWS);
    if full.visible <= want {
        return full;
    }
    laid_out(area, u, Some(full.h - (full.visible - want) * full.row_h))
}

fn laid_out(area: (usize, usize), u: f32, limit: Option<usize>) -> Geometry {
    let (aw, ah) = (area.0 as f32, area.1 as f32);
    let pad = px(20.0 * u);
    let row_h = px(32.0 * u);
    let gap = px(10.0 * u);
    let title_h = px(26.0 * u);
    let header_h = px(28.0 * u);
    let note_h = px(24.0 * u);
    let button_h = px(32.0 * u);
    let remove = px(28.0 * u);
    let col_gap = px(16.0 * u);
    let w = (aw - 2.0 * MARGIN).min(MAX_WIDTH * u).max((2 * pad + remove + 3 * col_gap + 3) as f32) as usize;
    let h = limit.unwrap_or((ah - 2.0 * MARGIN).max((2 * pad + title_h + header_h + row_h + note_h + button_h) as f32) as usize);
    let content = w.saturating_sub(2 * pad);
    let rest = content.saturating_sub(remove + 3 * col_gap);
    let label = rest * 40 / 100;
    let keyboard = rest * 31 / 100;
    let gamepad = rest - label - keyboard;
    let kx = pad + label + col_gap;
    let gx = kx + keyboard + col_gap;
    let cols = [(pad, label), (kx, keyboard), (gx, gamepad), (w - pad - remove, remove)];
    let title_y = pad;
    let header_y = title_y + title_h + gap;
    let list_y = header_y + header_h;
    let (buttons, buttons_top) = place_buttons(u, w, pad, h.saturating_sub(pad), button_h);
    let note_y = buttons_top.saturating_sub(note_h + gap);
    let visible = note_y.saturating_sub(gap / 2 + list_y) / row_h;
    Geometry { x: (aw as usize).saturating_sub(w) / 2, y: (ah as usize).saturating_sub(h) / 2, w, h, unit: u, pad, row_h, title_y, header_y, header_h, gap, cols, list_y, visible, note_y, note_h, button_h, buttons }
}

fn fits(g: &Geometry) -> bool {
    let content = g.w.saturating_sub(2 * g.pad);
    g.visible >= MIN_ROWS && g.cols[0].1 as f32 >= 70.0 * g.unit && g.buttons.iter().all(|(_, _, _, bw)| *bw <= content) && g.buttons.iter().map(|b| b.2).collect::<std::collections::BTreeSet<_>>().len() <= 2
}

pub fn geometry(area: (usize, usize), scale: f32, rows: usize) -> Geometry {
    let scale = scale.clamp(0.5, 4.0);
    SHRINK.iter().map(|k| sized(area, scale * k, rows)).find(fits).unwrap_or_else(|| sized(area, scale * SHRINK[SHRINK.len() - 1], rows))
}

fn first_row(view: &PanelView, g: &Geometry) -> usize {
    view.scroll.min(view.rows.len().saturating_sub(g.visible))
}

pub fn hit(view: &PanelView, area: (usize, usize), scale: f32, x: f64, y: f64) -> Hit {
    let g = geometry(area, scale, view.rows.len());
    if x < g.x as f64 || y < g.y as f64 {
        return Hit::Outside;
    }
    let (px, py) = ((x - g.x as f64) as usize, (y - g.y as f64) as usize);
    if px >= g.w || py >= g.h {
        return Hit::Outside;
    }
    let half = g.cols[1].0 - g.cols[0].0 - g.cols[0].1;
    let half = half / 2;
    if py >= g.list_y && py < g.list_y + g.visible * g.row_h {
        let idx = first_row(view, &g) + (py - g.list_y) / g.row_h;
        let Some(row) = view.rows.get(idx) else {
            return Hit::Panel;
        };
        let within = |(cx, n): (usize, usize)| px + half >= cx && px < cx + n + half;
        if within(g.cols[1]) {
            return Hit::Cell(idx, Side::Keyboard);
        }
        if within(g.cols[2]) {
            return Hit::Cell(idx, Side::Gamepad);
        }
        if within(g.cols[3]) && row.removable {
            return Hit::Remove(idx);
        }
        return Hit::Panel;
    }
    for (hit, bx, by, bw) in &g.buttons {
        if px >= *bx && px < bx + bw && py >= *by && py < by + g.button_h {
            return *hit;
        }
    }
    Hit::Panel
}

fn cell_box(g: &Geometry, col: usize, ry: usize) -> (f32, f32, f32, f32) {
    let (cx, n) = g.cols[col];
    let half = ((g.cols[1].0 - g.cols[0].0 - g.cols[0].1) / 2) as f32;
    let inset = (4.0 * g.unit).round();
    (cx as f32 - half + 2.0, ry as f32 + inset, n as f32 + 2.0 * half - 4.0, g.row_h as f32 - 2.0 * inset)
}

pub(crate) fn render(view: &PanelView, area: (usize, usize), scale: f32) -> (Image, usize, usize) {
    let g = geometry(area, scale, view.rows.len());
    let u = g.unit;
    let stroke = u.round().max(1.0);
    let mut img = Image::new(g.w, g.h);
    let (wf, hf) = (g.w as f32, g.h as f32);
    let radius = 16.0 * u;
    img.fill_round(0.0, 0.0, wf, hf, radius, solid(SURFACE));
    img.stroke_round((0.0, 0.0, wf, hf), radius, stroke, solid(LINE));
    let pad = g.pad as f32;
    let title_mid = (g.title_y + g.header_y.saturating_sub(g.gap + g.title_y) / 2) as f32;
    let title_w = img.text(pad, title_mid, title_style(u), "Controls", solid(FG));
    let first = first_row(view, &g);
    let shown = g.visible.min(view.rows.len().saturating_sub(first));
    let info = if view.rows.len() > g.visible { format!("{}-{} of {}, wheel scrolls", first + 1, first + shown, view.rows.len()) } else { "F1 closes".to_string() };
    let info = ellipsize(note_style(u), &info, (wf - 2.0 * pad - title_w - 16.0 * u).max(0.0));
    let info_w = measure(note_style(u), &info);
    img.text(wf - pad - info_w, title_mid, note_style(u), &info, solid(MUTED));
    let header_mid = g.header_y as f32 + g.header_h as f32 / 2.0;
    for (i, t) in ["Action", "Keyboard", "Gamepad"].into_iter().enumerate() {
        let (cx, n) = g.cols[i];
        let t = ellipsize(header_style(u), t, n as f32);
        img.text(cx as f32, header_mid, header_style(u), &t, solid(MUTED));
    }
    let content = wf - 2.0 * pad;
    img.rect(pad, g.list_y as f32 - stroke, content, stroke, solid(LINE));
    for vi in 0..shown {
        let idx = first + vi;
        let row = &view.rows[idx];
        let ry = g.list_y + vi * g.row_h;
        let mid = ry as f32 + g.row_h as f32 / 2.0;
        if vi + 1 < shown {
            img.rect(pad, (ry + g.row_h) as f32 - stroke, content, stroke, faded(LINE, 0.6));
        }
        let editable = row.action.is_some();
        for (side, col, text) in [(Side::Keyboard, 1, &row.keyboard), (Side::Gamepad, 2, &row.gamepad)] {
            let hit = Hit::Cell(idx, side);
            let (bx, by, bw, bh) = cell_box(&g, col, ry);
            let active = view.active == Some(hit);
            if active {
                img.fill_round(bx, by, bw, bh, 7.0 * u, solid(SURFACE_HOVER));
                img.stroke_round((bx, by, bw, bh), 7.0 * u, stroke, faded(FG, 0.8));
            } else if view.hover == Some(hit) && editable {
                img.fill_round(bx, by, bw, bh, 7.0 * u, solid(SURFACE_HOVER));
            }
            let (cx, n) = g.cols[col];
            let shown_text = if active { "Press...".to_string() } else { ellipsize(row_style(u), text, n as f32) };
            let color = if active || (editable && text != "-") { FG } else { MUTED };
            img.text(cx as f32, mid, row_style(u), &shown_text, solid(color));
        }
        let label = ellipsize(row_style(u), &row.label, g.cols[0].1 as f32);
        img.text(g.cols[0].0 as f32, mid, row_style(u), &label, solid(if editable { FG } else { MUTED }));
        if row.removable {
            let hover = view.hover == Some(Hit::Remove(idx));
            let (cx, n) = g.cols[3];
            let c = (cx as f32 + n as f32 / 2.0, mid);
            if hover {
                img.circle(c.0, c.1, 12.0 * u, solid(SURFACE_HOVER));
            }
            let arm = 4.0 * u;
            let ink = solid(if hover { WHITE } else { MUTED });
            img.line((c.0 - arm, c.1 - arm), (c.0 + arm, c.1 + arm), 1.5 * u, ink);
            img.line((c.0 - arm, c.1 + arm), (c.0 + arm, c.1 - arm), 1.5 * u, ink);
        }
    }
    if view.rows.len() > g.visible && g.visible > 0 {
        let track = (g.visible * g.row_h) as f32;
        let thumb = (track * g.visible as f32 / view.rows.len() as f32).max(12.0 * u);
        let top = g.list_y as f32 + (track - thumb) * first as f32 / view.rows.len().saturating_sub(g.visible).max(1) as f32;
        let bar = 3.0 * u;
        img.fill_round(wf - pad / 2.0 - bar / 2.0, top, bar, thumb, bar / 2.0, solid(OUTLINE));
    }
    img.rect(pad, g.note_y as f32 - g.gap as f32 / 2.0, content, stroke, solid(LINE));
    let note = ellipsize(note_style(u), &view.note, content);
    img.text(pad, g.note_y as f32 + g.note_h as f32 / 2.0, note_style(u), &note, solid(if view.active.is_some() { FG } else { MUTED }));
    for (hit, bx, by, bw) in &g.buttons {
        let (x, y, w, h) = (*bx as f32, *by as f32, *bw as f32, g.button_h as f32);
        let primary = *hit == Hit::Close;
        let hovered = view.hover == Some(*hit);
        let active = view.active == Some(*hit);
        let ink: Paint = if primary {
            img.fill_round(x, y, w, h, h / 2.0, solid(if hovered { FG } else { WHITE }));
            solid(BUTTON_FG)
        } else {
            if hovered || active {
                img.fill_round(x, y, w, h, h / 2.0, solid(SURFACE_HOVER));
            }
            let edge = if active { faded(FG, 0.8) } else if hovered { faded(FG, 0.45) } else { solid(OUTLINE) };
            img.stroke_round((x, y, w, h), h / 2.0, stroke, edge);
            solid(FG)
        };
        let label = BUTTONS.iter().find(|(h, _)| h == hit).map(|(_, t)| *t).unwrap_or("");
        let tw = measure(button_style(u), label);
        img.text((x + (w - tw) / 2.0).round(), y + h / 2.0, button_style(u), label, ink);
    }
    (img, g.x, g.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::Row;

    fn view(n: usize) -> PanelView {
        let rows = (0..n)
            .map(|i| Row { action: Some(crate::controls::Action::Save(1)), label: format!("ROW {i}"), keyboard: "Z".to_string(), gamepad: "-".to_string(), removable: i % 2 == 0 })
            .collect();
        PanelView { rows, scroll: 0, hover: None, active: None, note: "note".to_string() }
    }

    fn center(g: &Geometry, col: usize, vi: usize) -> (f64, f64) {
        let (cx, n) = g.cols[col];
        ((g.x + cx + n / 2) as f64, (g.y + g.list_y + vi * g.row_h + g.row_h / 2) as f64)
    }

    #[test]
    fn layout_fits_every_area_and_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (area, rows) in [(320, 480), (480, 320), (1024, 768), (640, 960), (2048, 1536)].into_iter().flat_map(|a| [(a, 3), (a, 30)]) {
                let g = geometry(area, scale, rows);
                assert!(g.visible <= rows.max(MIN_ROWS), "{area:?} {scale} {rows}");
                assert!(g.visible >= 1, "{area:?} {scale}");
                assert!(g.x + g.w <= area.0 && g.y + g.h <= area.1, "{area:?} {scale}");
                assert!(g.list_y + g.visible * g.row_h <= g.note_y);
                assert!(g.note_y + g.note_h <= g.buttons.iter().map(|b| b.2).min().unwrap_or(g.h));
                for (_, bx, by, bw) in &g.buttons {
                    assert!(bx + bw <= g.w - g.pad + 1 && by + g.button_h <= g.h, "{area:?} {scale}");
                }
                assert!(g.cols[3].0 + g.cols[3].1 <= g.w);
                assert!(g.cols.windows(2).all(|c| c[0].0 + c[0].1 <= c[1].0));
            }
        }
    }

    #[test]
    fn hidpi_scale_makes_everything_bigger() {
        let one = geometry((2048, 1536), 1.0, 30);
        let two = geometry((2048, 1536), 2.0, 30);
        assert_eq!(one.unit, 1.0);
        assert_eq!(two.unit, 2.0);
        assert_eq!(two.row_h, 2 * one.row_h);
        assert!(two.w > one.w);
        let small = geometry((320, 480), 2.0, 30);
        assert!(small.unit < 2.0 && small.visible >= 1);
        let short = geometry((2048, 1536), 1.0, 6);
        assert_eq!(short.visible, 6);
        assert!(short.h < one.h && short.w == one.w);
        assert_eq!(short.y, (1536 - short.h) / 2);
    }

    #[test]
    fn hits_cells_buttons_and_outside() {
        let area = (480, 320);
        let g = geometry(area, 1.0, 20);
        let v = view(20);
        let (x, y) = center(&g, 1, 0);
        assert_eq!(hit(&v, area, 1.0, x, y), Hit::Cell(0, Side::Keyboard));
        let (x, y) = center(&g, 2, 1);
        assert_eq!(hit(&v, area, 1.0, x, y), Hit::Cell(1, Side::Gamepad));
        let (x, y) = center(&g, 3, 2);
        assert_eq!(hit(&v, area, 1.0, x, y), Hit::Remove(2));
        let (x, y) = center(&g, 3, 1);
        assert_eq!(hit(&v, area, 1.0, x, y), Hit::Panel);
        let scrolled = PanelView { scroll: 3, ..view(20) };
        let (x, y) = center(&g, 1, 0);
        assert_eq!(hit(&scrolled, area, 1.0, x, y), Hit::Cell(3, Side::Keyboard));
        for (h, bx, by, bw) in &g.buttons {
            assert_eq!(hit(&v, area, 1.0, (g.x + bx + bw / 2) as f64, (g.y + by + 2) as f64), *h);
        }
        assert_eq!(hit(&v, area, 1.0, 1.0, 1.0), Hit::Outside);
        assert_eq!(hit(&v, area, 1.0, (g.x + g.pad + 1) as f64, (g.y + g.pad + 1) as f64), Hit::Panel);
    }

    #[test]
    fn close_is_right_aligned_primary() {
        let g = geometry((1024, 768), 1.0, 3);
        let close = g.buttons.iter().find(|b| b.0 == Hit::Close).map(|b| b.1 + b.3).unwrap_or(0);
        assert_eq!(close, g.w - g.pad);
        let (img, _, _) = render(&view(3), (1024, 768), 1.0);
        let (_, bx, by, bw) = g.buttons.iter().find(|b| b.0 == Hit::Close).copied().unwrap_or((Hit::Close, 0, 0, 0));
        let p = img.pixel(bx + bw / 2, by + 3);
        assert!(p[0] > 240 && p[3] == 255, "{p:?}");
    }

    #[test]
    fn render_is_rounded_and_marks_active_cell() {
        let area = (480, 320);
        let g = geometry(area, 1.0, 3);
        let mut v = view(3);
        let (img, x, y) = render(&v, area, 1.0);
        assert_eq!((img.w, img.h, x, y), (g.w, g.h, g.x, g.y));
        assert_eq!(img.pixel(0, 0)[3], 0);
        assert!(img.pixel(g.w / 2, g.h / 2)[3] > 240);
        let (bx, by, _, _) = cell_box(&g, 1, g.list_y);
        let probe = |img: &Image| img.pixel(bx as usize + 6, by as usize + 2);
        let idle = probe(&img);
        v.active = Some(Hit::Cell(0, Side::Keyboard));
        let (img, _, _) = render(&v, area, 1.0);
        let lit = probe(&img);
        assert!(lit[0] > idle[0] && lit[0] < 60, "{idle:?} {lit:?}");
        assert!(lit[2] >= lit[0], "{lit:?}");
    }
}

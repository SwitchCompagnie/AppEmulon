use crate::controls::{Hit, PanelView, Side};
use crate::overlay::{Image, ACCENT, INK, PANEL};

const MARGIN: usize = 8;
const MUTED: [u8; 3] = [140, 132, 165];
const STRIPE: [u8; 3] = [31, 29, 47];
const HOVER: [u8; 3] = [62, 50, 94];
const BUTTON: [u8; 3] = [46, 40, 70];
const LINE: [u8; 3] = [76, 64, 108];
const MIN_CHARS: usize = 36;
const MAX_CHARS: usize = 64;
const MIN_ROWS: usize = 4;
const BUTTONS: [(Hit, &str); 4] = [(Hit::AddTouch, "+TOUCH"), (Hit::AddStick, "+JOYSTICK"), (Hit::Reset, "RESET"), (Hit::Close, "CLOSE")];

#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub scale: usize,
    pub pad: usize,
    pub row_h: usize,
    pub chars: usize,
    pub cols: [(usize, usize); 4],
    pub list_y: usize,
    pub visible: usize,
    pub note_y: usize,
    pub buttons_y: usize,
    pub buttons: Vec<(Hit, usize, usize)>,
}

impl Geometry {
    fn cw(&self) -> usize {
        6 * self.scale
    }

    fn text_y(&self) -> usize {
        (self.row_h - 7 * self.scale) / 2
    }
}

fn sized(area: (usize, usize), scale: usize) -> Geometry {
    let (aw, ah) = area;
    let cw = 6 * scale;
    let pad = 4 * scale + 2;
    let row_h = 10 * scale + 4;
    let gap = 2 * scale;
    let w = aw.saturating_sub(2 * MARGIN).min(MAX_CHARS * cw + 2 * pad).max(2 * pad + cw);
    let h = ah.saturating_sub(2 * MARGIN).max(2 * pad + 4 * row_h);
    let chars = w.saturating_sub(2 * pad) / cw;
    let r = chars.saturating_sub(4);
    let label = r * 36 / 100;
    let keyboard = r * 33 / 100;
    let gamepad = r - label - keyboard;
    let cols = [(pad, label), (pad + (label + 1) * cw, keyboard), (pad + (label + keyboard + 2) * cw, gamepad), (pad + (label + keyboard + gamepad + 3) * cw, 1)];
    let buttons_y = h.saturating_sub(pad + row_h);
    let note_y = buttons_y.saturating_sub(row_h + gap);
    let list_y = pad + 2 * row_h + gap;
    let visible = note_y.saturating_sub(gap + list_y) / row_h;
    let mut buttons = Vec::new();
    let mut bx = pad;
    for (hit, text) in BUTTONS {
        let bw = (text.len() + 2) * cw;
        buttons.push((hit, bx, bw));
        bx += bw + cw;
    }
    Geometry { x: aw.saturating_sub(w) / 2, y: ah.saturating_sub(h) / 2, w, h, scale, pad, row_h, chars, cols, list_y, visible, note_y, buttons_y, buttons }
}

pub fn geometry(area: (usize, usize)) -> Geometry {
    let big = sized(area, 2);
    if big.chars >= MIN_CHARS && big.visible >= MIN_ROWS {
        big
    } else {
        sized(area, 1)
    }
}

fn first_row(view: &PanelView, g: &Geometry) -> usize {
    view.scroll.min(view.rows.len().saturating_sub(g.visible))
}

pub fn hit(view: &PanelView, area: (usize, usize), x: f64, y: f64) -> Hit {
    let g = geometry(area);
    if x < g.x as f64 || y < g.y as f64 {
        return Hit::Outside;
    }
    let (px, py) = ((x - g.x as f64) as usize, (y - g.y as f64) as usize);
    if px >= g.w || py >= g.h {
        return Hit::Outside;
    }
    let cw = g.cw();
    if py >= g.list_y && py < g.list_y + g.visible * g.row_h {
        let idx = first_row(view, &g) + (py - g.list_y) / g.row_h;
        let Some(row) = view.rows.get(idx) else {
            return Hit::Panel;
        };
        let within = |(cx, n): (usize, usize)| px + cw / 2 >= cx && px < cx + n * cw + cw / 2;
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
    if py >= g.buttons_y && py < g.buttons_y + g.row_h {
        for (hit, bx, bw) in &g.buttons {
            if px >= *bx && px < bx + bw {
                return *hit;
            }
        }
    }
    Hit::Panel
}

fn clip(text: &str, n: usize) -> String {
    if text.chars().count() <= n {
        return text.to_string();
    }
    let mut s: String = text.chars().take(n.saturating_sub(1)).collect();
    if n > 0 {
        s.push('.');
    }
    s
}

pub fn render(view: &PanelView, area: (usize, usize)) -> (Image, usize, usize) {
    let g = geometry(area);
    let (s, cw, ty) = (g.scale, g.cw(), g.text_y());
    let mut img = Image::new(g.w, g.h, PANEL);
    img.frame(ACCENT);
    img.text(g.pad, g.pad + ty, "CONTROLS", s, INK);
    let first = first_row(view, &g);
    let shown = g.visible.min(view.rows.len().saturating_sub(first));
    let info = if view.rows.len() > g.visible { format!("{}-{} OF {}, WHEEL SCROLLS", first + 1, first + shown, view.rows.len()) } else { "F1 CLOSES".to_string() };
    let info = clip(&info, g.chars.saturating_sub(10));
    img.text(g.w.saturating_sub(g.pad + info.chars().count() * cw), g.pad + ty, &info, s, MUTED);
    let header_y = g.pad + g.row_h;
    for (i, t) in ["ACTION", "KEYBOARD", "GAMEPAD"].into_iter().enumerate() {
        img.text(g.cols[i].0, header_y + ty, &clip(t, g.cols[i].1), s, ACCENT);
    }
    img.rect(g.pad, g.list_y.saturating_sub(s + 1), g.w.saturating_sub(2 * g.pad), 1, LINE);
    for vi in 0..shown {
        let idx = first + vi;
        let row = &view.rows[idx];
        let ry = g.list_y + vi * g.row_h;
        if vi % 2 == 1 {
            img.rect(g.pad / 2, ry, g.w.saturating_sub(g.pad), g.row_h, STRIPE);
        }
        let editable = row.action.is_some();
        for (side, col, text) in [(Side::Keyboard, 1, &row.keyboard), (Side::Gamepad, 2, &row.gamepad)] {
            let hit = Hit::Cell(idx, side);
            let (cx, n) = g.cols[col];
            let bg = if view.active == Some(hit) {
                Some(ACCENT)
            } else if view.hover == Some(hit) && editable {
                Some(HOVER)
            } else {
                None
            };
            if let Some(c) = bg {
                img.rect(cx - cw / 2, ry, (n + 1) * cw, g.row_h, c);
            }
            let ink = if view.active == Some(hit) {
                "...".to_string()
            } else {
                clip(text, n)
            };
            let color = if !editable || text == "-" { MUTED } else { INK };
            img.text(cx, ry + ty, &ink, s, color);
        }
        img.text(g.cols[0].0, ry + ty, &clip(&row.label, g.cols[0].1), s, if editable { INK } else { MUTED });
        if row.removable {
            let hover = view.hover == Some(Hit::Remove(idx));
            if hover {
                img.rect(g.cols[3].0 - cw / 2, ry, 2 * cw, g.row_h, HOVER);
            }
            img.text(g.cols[3].0, ry + ty, "X", s, if hover { INK } else { ACCENT });
        }
    }
    img.rect(g.pad, g.note_y.saturating_sub(s + 1), g.w.saturating_sub(2 * g.pad), 1, LINE);
    img.text(g.pad, g.note_y + ty, &clip(&view.note, g.chars), s, if view.active.is_some() { INK } else { MUTED });
    for (hit, bx, bw) in &g.buttons {
        let c = if view.active == Some(*hit) {
            ACCENT
        } else if view.hover == Some(*hit) {
            HOVER
        } else {
            BUTTON
        };
        img.rect(*bx, g.buttons_y, *bw, g.row_h, c);
        let text = BUTTONS.iter().find(|(h, _)| h == hit).map(|(_, t)| *t).unwrap_or("");
        img.text(bx + cw, g.buttons_y + ty, text, s, INK);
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
        ((g.x + cx + n * g.cw() / 2) as f64, (g.y + g.list_y + vi * g.row_h + g.row_h / 2) as f64)
    }

    #[test]
    fn scale_follows_area() {
        assert_eq!(geometry((480, 320)).scale, 2);
        assert_eq!(geometry((320, 480)).scale, 1);
        let g = geometry((1024, 768));
        assert_eq!(g.scale, 2);
        assert!(g.w <= 1024 - 2 * MARGIN && g.chars <= MAX_CHARS);
        for area in [(320, 480), (480, 320), (1024, 768), (640, 960)] {
            let g = geometry(area);
            assert!(g.visible >= 1, "{area:?}");
            assert!(g.list_y + g.visible * g.row_h <= g.note_y);
            assert!(g.buttons_y + g.row_h <= g.h);
            let (bx, bw) = g.buttons.last().map(|(_, x, w)| (*x, *w)).unwrap_or((0, 0));
            assert!(bx + bw <= g.w, "{area:?}");
            assert!(g.cols[3].0 + g.cw() <= g.w);
        }
    }

    #[test]
    fn hits_cells_buttons_and_outside() {
        let area = (480, 320);
        let g = geometry(area);
        let v = view(20);
        let (x, y) = center(&g, 1, 0);
        assert_eq!(hit(&v, area, x, y), Hit::Cell(0, Side::Keyboard));
        let (x, y) = center(&g, 2, 1);
        assert_eq!(hit(&v, area, x, y), Hit::Cell(1, Side::Gamepad));
        let (x, y) = center(&g, 3, 2);
        assert_eq!(hit(&v, area, x, y), Hit::Remove(2));
        let (x, y) = center(&g, 3, 1);
        assert_eq!(hit(&v, area, x, y), Hit::Panel);
        let scrolled = PanelView { scroll: 3, ..view(20) };
        let (x, y) = center(&g, 1, 0);
        assert_eq!(hit(&scrolled, area, x, y), Hit::Cell(3, Side::Keyboard));
        for (h, bx, bw) in &g.buttons {
            assert_eq!(hit(&v, area, (g.x + bx + bw / 2) as f64, (g.y + g.buttons_y + 2) as f64), *h);
        }
        assert_eq!(hit(&v, area, 1.0, 1.0), Hit::Outside);
        assert_eq!(hit(&v, area, (g.x + g.pad + 1) as f64, (g.y + g.pad + 1) as f64), Hit::Panel);
    }

    #[test]
    fn render_marks_active_cell() {
        let area = (480, 320);
        let g = geometry(area);
        let mut v = view(3);
        let (img, x, y) = render(&v, area);
        assert_eq!((img.w, img.h, x, y), (g.w, g.h, g.x, g.y));
        let (cx, _) = g.cols[1];
        let probe = |img: &Image| {
            let o = ((g.list_y + 1) * img.w + cx - g.cw() / 2 + 1) * 3;
            [img.rgb[o], img.rgb[o + 1], img.rgb[o + 2]]
        };
        assert_ne!(probe(&img), ACCENT);
        v.active = Some(Hit::Cell(0, Side::Keyboard));
        let (img, _, _) = render(&v, area);
        assert_eq!(probe(&img), ACCENT);
    }

    #[test]
    fn clip_shortens() {
        assert_eq!(clip("ABCDEF", 4), "ABC.");
        assert_eq!(clip("ABC", 4), "ABC");
        assert_eq!(clip("ABC", 0), "");
    }
}

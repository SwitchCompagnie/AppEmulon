use crate::controls::OverlayItem;
use crate::gl;

const GLYPHS: &[(char, [u8; 7])] = &[
    ('A', [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('B', [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110]),
    ('C', [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
    ('D', [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110]),
    ('E', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
    ('F', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('G', [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111]),
    ('H', [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('I', [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('J', [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100]),
    ('K', [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001]),
    ('L', [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111]),
    ('M', [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
    ('N', [0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001]),
    ('O', [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('P', [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('Q', [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101]),
    ('R', [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
    ('S', [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
    ('T', [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('U', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('V', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
    ('W', [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010]),
    ('X', [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001]),
    ('Y', [0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100]),
    ('Z', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111]),
    ('0', [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
    ('1', [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('2', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111]),
    ('3', [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110]),
    ('4', [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
    ('5', [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
    ('6', [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
    ('7', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
    ('8', [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
    ('9', [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100]),
    ('.', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100]),
    (',', [0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b00100, 0b01000]),
    (':', [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000]),
    ('-', [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000]),
    ('+', [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000]),
    ('!', [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100]),
    ('?', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100]),
    ('\'', [0b01100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000]),
    ('(', [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010]),
    (')', [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000]),
    ('/', [0b00000, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000]),
    ('_', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111]),
    ('=', [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000]),
    ('&', [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101]),
    ('"', [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000]),
    ('#', [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010]),
    ('*', [0b00000, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0b00000]),
    ('<', [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010]),
    ('>', [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000]),
    ('[', [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110]),
    (']', [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110]),
    (';', [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b00100, 0b01000]),
    ('%', [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011]),
    ('^', [0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000]),
    ('|', [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('@', [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110]),
    ('$', [0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100]),
    ('~', [0b00000, 0b00000, 0b01000, 0b10101, 0b00010, 0b00000, 0b00000]),
    ('\\', [0b00000, 0b10000, 0b01000, 0b00100, 0b00010, 0b00001, 0b00000]),
];

const PIXEL: usize = 2;
const PAD: usize = 6;
pub(crate) const PANEL: [u8; 3] = [24, 22, 36];
pub(crate) const ACCENT: [u8; 3] = [154, 95, 214];
pub(crate) const INK: [u8; 3] = [245, 240, 255];

pub(crate) struct Image {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) rgb: Vec<u8>,
}

impl Image {
    pub(crate) fn new(w: usize, h: usize, fill: [u8; 3]) -> Image {
        Image { w, h, rgb: fill.repeat(w * h) }
    }

    pub(crate) fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: [u8; 3]) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                let o = (yy * self.w + xx) * 3;
                self.rgb[o..o + 3].copy_from_slice(&c);
            }
        }
    }

    pub(crate) fn frame(&mut self, c: [u8; 3]) {
        let (w, h) = (self.w, self.h);
        self.rect(0, 0, w, 1, c);
        self.rect(0, h - 1, w, 1, c);
        self.rect(0, 0, 1, h, c);
        self.rect(w - 1, 0, 1, h, c);
    }

    pub(crate) fn text(&mut self, x: usize, y: usize, text: &str, scale: usize, c: [u8; 3]) {
        for (i, ch) in text.chars().enumerate() {
            for (r, bits) in glyph(ch).iter().enumerate() {
                for col in 0..5 {
                    if bits & (0b10000 >> col) != 0 {
                        self.rect(x + (i * 6 + col) * scale, y + r * scale, scale, scale, c);
                    }
                }
            }
        }
    }
}

fn base_letter(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'À' | 'Á' | 'Â' | 'Ä' => 'A',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'î' | 'ï' | 'Î' | 'Ï' => 'I',
        'ô' | 'ö' | 'Ô' | 'Ö' => 'O',
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
        'ç' | 'Ç' => 'C',
        _ => c.to_ascii_uppercase(),
    }
}

fn glyph(c: char) -> [u8; 7] {
    let c = base_letter(c);
    GLYPHS.iter().find(|(g, _)| *g == c).map(|(_, rows)| *rows).unwrap_or([0; 7])
}

fn fit(text: &str, max_w: usize) -> String {
    let max_chars = (max_w.saturating_sub(2 * PAD) / (6 * PIXEL)).max(4);
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.chars().count() <= max_chars {
                return l.to_string();
            }
            let mut s: String = l.chars().take(max_chars - 3).collect();
            s.push_str("...");
            s
        })
        .collect();
    lines.join("\n")
}

fn text_image(text: &str, bg: [u8; 3], border: [u8; 3]) -> Image {
    let lines: Vec<&str> = text.lines().collect();
    let n = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0).max(1);
    let w = n * 6 * PIXEL - PIXEL + 2 * PAD;
    let h = lines.len().max(1) * 10 * PIXEL - 3 * PIXEL + 2 * PAD;
    let mut img = Image::new(w, h, bg);
    img.frame(border);
    for (li, line) in lines.iter().enumerate() {
        let x0 = PAD + (w - 2 * PAD - (line.chars().count() * 6 * PIXEL).saturating_sub(PIXEL)) / 2;
        img.text(x0, PAD + li * 10 * PIXEL, line, PIXEL, INK);
    }
    img
}

fn cursor_image(pressed: bool) -> Image {
    let mut img = Image::new(14, 14, if pressed { INK } else { ACCENT });
    img.frame([0, 0, 0]);
    img.rect(1, 1, 12, 1, INK);
    img.rect(1, 12, 12, 1, INK);
    img.rect(1, 1, 1, 12, INK);
    img.rect(12, 1, 1, 12, INK);
    img
}

enum Anchor {
    Top,
    Bottom,
    Center(f32, f32),
    TopLeft(usize, usize),
}

pub struct Overlay {
    tex: u32,
    fbo: u32,
    key: Vec<String>,
    slots: Vec<(usize, usize, usize, Anchor)>,
}

impl Overlay {
    pub fn new() -> Overlay {
        Overlay { tex: 0, fbo: 0, key: Vec::new(), slots: Vec::new() }
    }

    fn build(&mut self, g: &gl::Gles2, items: &[OverlayItem], area: (usize, usize)) {
        let area_w = area.0;
        let key: Vec<String> = items
            .iter()
            .map(|i| match i {
                OverlayItem::Banner(t) => format!("b{t}"),
                OverlayItem::Hint(t) => format!("h{t}"),
                OverlayItem::Marker(t, _, _) => format!("m{t}"),
                OverlayItem::Cursor(_, _, p) => format!("c{p}"),
                OverlayItem::Panel(v) => format!("p{}x{}{v:?}", area.0, area.1),
            })
            .collect();
        let mut images = Vec::new();
        let mut anchors = Vec::new();
        for item in items {
            let (img, anchor) = match item {
                OverlayItem::Banner(t) => (text_image(&fit(t, area_w), PANEL, ACCENT), Anchor::Top),
                OverlayItem::Hint(t) => (text_image(&fit(t, area_w), PANEL, ACCENT), Anchor::Bottom),
                OverlayItem::Marker(t, x, y) => (text_image(t, ACCENT, INK), Anchor::Center(*x, *y)),
                OverlayItem::Cursor(x, y, p) => (cursor_image(*p), Anchor::Center(*x, *y)),
                OverlayItem::Panel(v) => {
                    let (img, x, y) = crate::panel::render(v, area);
                    (img, Anchor::TopLeft(x, y))
                }
            };
            images.push(img);
            anchors.push(anchor);
        }
        if key != self.key {
            let w = images.iter().map(|i| i.w).max().unwrap_or(1).max(1);
            let h = images.iter().map(|i| i.h).sum::<usize>().max(1);
            let mut atlas = vec![0u8; w * h * 4];
            let mut y0 = 0;
            for img in &images {
                for y in 0..img.h {
                    let dst_row = h - 1 - (y0 + y);
                    for x in 0..img.w {
                        let s = (y * img.w + x) * 3;
                        let d = (dst_row * w + x) * 4;
                        atlas[d..d + 3].copy_from_slice(&img.rgb[s..s + 3]);
                        atlas[d + 3] = 255;
                    }
                }
                y0 += img.h;
            }
            unsafe {
                let (mut bound, mut draw, mut align) = (0i32, 0i32, 4i32);
                g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
                g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
                g.GetIntegerv(gl::UNPACK_ALIGNMENT, &mut align);
                if self.tex == 0 {
                    g.GenTextures(1, &mut self.tex);
                    g.GenFramebuffers(1, &mut self.fbo);
                }
                g.BindTexture(gl::TEXTURE_2D, self.tex);
                g.PixelStorei(gl::UNPACK_ALIGNMENT, 4);
                g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, atlas.as_ptr().cast());
                g.PixelStorei(gl::UNPACK_ALIGNMENT, align);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, self.fbo);
                g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, self.tex, 0);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
                g.BindTexture(gl::TEXTURE_2D, bound as u32);
            }
            self.key = key;
        }
        let total: usize = images.iter().map(|i| i.h).sum();
        let mut y0 = 0;
        self.slots.clear();
        for (img, anchor) in images.iter().zip(anchors) {
            self.slots.push((total - y0 - img.h, img.w, img.h, anchor));
            y0 += img.h;
        }
    }

    pub fn draw(&mut self, g: &gl::Gles2, items: &[OverlayItem], left: i32, area: (i32, i32)) {
        if items.is_empty() {
            return;
        }
        let (aw, ah) = area;
        self.build(g, items, (aw.max(1) as usize, ah.max(1) as usize));
        unsafe {
            let (mut read, mut draw) = (0i32, 0i32);
            g.GetIntegerv(gl::READ_FRAMEBUFFER_BINDING, &mut read);
            g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
            let scissor_on = g.IsEnabled(gl::SCISSOR_TEST) != 0;
            g.Disable(gl::SCISSOR_TEST);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, self.fbo);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, 0);
            for (sy, w, h, anchor) in &self.slots {
                let (w, h, sy) = (*w as i32, *h as i32, *sy as i32);
                let (x, y) = match anchor {
                    Anchor::Top => (left + (aw - w) / 2, ah - 8 - h),
                    Anchor::Bottom => (left + (aw - w) / 2, 8),
                    Anchor::Center(nx, ny) => (
                        (left + (nx * aw as f32) as i32 - w / 2).clamp(left, (left + aw - w).max(left)),
                        (ah - (ny * ah as f32) as i32 - h / 2).clamp(0, (ah - h).max(0)),
                    ),
                    Anchor::TopLeft(px, py) => (left + *px as i32, ah - *py as i32 - h),
                };
                g.BlitFramebuffer(0, sy, w, sy + h, x, y, x + w, y + h, gl::COLOR_BUFFER_BIT, gl::NEAREST);
            }
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, read as u32);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
            if scissor_on {
                g.Enable(gl::SCISSOR_TEST);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_fits_five_columns() {
        for (_, rows) in GLYPHS {
            assert!(rows.iter().all(|r| *r < 32));
        }
    }

    #[test]
    fn text_image_size_and_ink() {
        let img = text_image("A1", PANEL, ACCENT);
        assert_eq!((img.w, img.h), (2 * 6 * PIXEL - PIXEL + 2 * PAD, 7 * PIXEL + 2 * PAD));
        assert!(img.rgb.chunks(3).any(|p| p == INK));
    }

    #[test]
    fn long_text_is_shortened() {
        let s = fit(&format!("{}\nshort", "x".repeat(200)), 200);
        let first = s.lines().next().unwrap_or("");
        assert!(first.ends_with("...") && first.chars().count() * 6 * PIXEL <= 200);
        assert_eq!(s.lines().nth(1), Some("short"));
        let img = text_image(&s, PANEL, ACCENT);
        assert_eq!(img.h, 2 * 10 * PIXEL - 3 * PIXEL + 2 * PAD);
    }
}

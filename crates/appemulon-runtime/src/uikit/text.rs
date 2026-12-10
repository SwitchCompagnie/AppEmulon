use std::sync::OnceLock;

pub struct Coverage {
    pub w: usize,
    pub h: usize,
    acc: Vec<f32>,
}

impl Coverage {
    pub fn new(w: usize, h: usize) -> Self {
        Coverage { w, h, acc: vec![0.0; w * h + 4] }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if (y0 - y1).abs() < f32::EPSILON {
            return;
        }
        let (dir, x0, y0, x1, y1) = if y0 < y1 { (1.0, x0, y0, x1, y1) } else { (-1.0, x1, y1, x0, y0) };
        let dxdy = (x1 - x0) / (y1 - y0);
        let mut x = x0;
        if y0 < 0.0 {
            x -= y0 * dxdy;
        }
        let y_end = y1.min(self.h as f32);
        let mut y = y0.max(0.0) as usize;
        while (y as f32) < y_end {
            let linestart = y * self.w;
            let dy = ((y + 1) as f32).min(y1) - (y as f32).max(y0);
            let xnext = x + dxdy * dy;
            let d = dy * dir;
            let (xa, xb) = if x < xnext { (x, xnext) } else { (xnext, x) };
            let xa_floor = xa.floor();
            let xa_i = xa_floor as i32;
            let xb_ceil = xb.ceil();
            let xb_i = xb_ceil as i32;
            if xb_i <= xa_i + 1 {
                let xmf = 0.5 * (x + xnext) - xa_floor;
                let i = linestart as i32 + xa_i;
                if i >= 0 && (i as usize) < self.acc.len() - 1 {
                    self.acc[i as usize] += d - d * xmf;
                    self.acc[i as usize + 1] += d * xmf;
                }
            } else {
                let s = 1.0 / (xb - xa);
                let x0f = xa - xa_floor;
                let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
                let x1f = xb - xb_ceil + 1.0;
                let am = 0.5 * s * x1f * x1f;
                let i0 = linestart as i32 + xa_i;
                if i0 >= 0 && (i0 as usize) < self.acc.len() {
                    self.acc[i0 as usize] += d * a0;
                }
                if xb_i == xa_i + 2 {
                    let i = i0 + 1;
                    if i >= 0 && (i as usize) < self.acc.len() {
                        self.acc[i as usize] += d * (1.0 - a0 - am);
                    }
                } else {
                    let a1 = s * (1.5 - x0f);
                    let i = i0 + 1;
                    if i >= 0 && (i as usize) < self.acc.len() {
                        self.acc[i as usize] += d * (a1 - a0);
                    }
                    for xi in (xa_i + 2)..(xb_i - 1) {
                        let i = linestart as i32 + xi;
                        if i >= 0 && (i as usize) < self.acc.len() {
                            self.acc[i as usize] += d * s;
                        }
                    }
                    let a2 = a1 + (xb_i - xa_i - 3) as f32 * s;
                    let i = linestart as i32 + xb_i - 1;
                    if i >= 0 && (i as usize) < self.acc.len() {
                        self.acc[i as usize] += d * (1.0 - a2 - am);
                    }
                }
                let i = linestart as i32 + xb_i;
                if i >= 0 && (i as usize) < self.acc.len() {
                    self.acc[i as usize] += d * am;
                }
            }
            x = xnext;
            y += 1;
        }
    }

    pub fn finish(&self) -> Vec<u8> {
        self.resolve(|w| w.abs().min(1.0))
    }

    pub fn finish_even_odd(&self) -> Vec<u8> {
        self.resolve(|w| {
            let a = w.abs() % 2.0;
            if a > 1.0 { 2.0 - a } else { a }
        })
    }

    fn resolve(&self, cover: impl Fn(f32) -> f32) -> Vec<u8> {
        let mut out = vec![0u8; self.w * self.h];
        let mut acc = 0.0f32;
        for (i, o) in out.iter_mut().enumerate() {
            acc += self.acc[i];
            *o = (cover(acc) * 255.0 + 0.5) as u8;
        }
        out
    }
}

struct Outline<'a> {
    cov: &'a mut Coverage,
    scale: f32,
    ox: f32,
    oy: f32,
    last: (f32, f32),
    start: (f32, f32),
}

impl Outline<'_> {
    fn map(&self, x: f32, y: f32) -> (f32, f32) {
        (self.ox + x * self.scale, self.oy - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.last = p;
        self.start = p;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        self.cov.line(self.last.0, self.last.1, p.0, p.1);
        self.last = p;
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let c = self.map(x1, y1);
        let p = self.map(x, y);
        let s = self.last;
        let n = 8;
        let mut prev = s;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            let q = (
                mt * mt * s.0 + 2.0 * mt * t * c.0 + t * t * p.0,
                mt * mt * s.1 + 2.0 * mt * t * c.1 + t * t * p.1,
            );
            self.cov.line(prev.0, prev.1, q.0, q.1);
            prev = q;
        }
        self.last = p;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let c1 = self.map(x1, y1);
        let c2 = self.map(x2, y2);
        let p = self.map(x, y);
        let s = self.last;
        let n = 12;
        let mut prev = s;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            let q = (
                mt * mt * mt * s.0 + 3.0 * mt * mt * t * c1.0 + 3.0 * mt * t * t * c2.0 + t * t * t * p.0,
                mt * mt * mt * s.1 + 3.0 * mt * mt * t * c1.1 + 3.0 * mt * t * t * c2.1 + t * t * t * p.1,
            );
            self.cov.line(prev.0, prev.1, q.0, q.1);
            prev = q;
        }
        self.last = p;
    }
    fn close(&mut self) {
        if self.last != self.start {
            self.cov.line(self.last.0, self.last.1, self.start.0, self.start.1);
        }
        self.last = self.start;
    }
}

fn system_font(bold: bool) -> Option<&'static (std::path::PathBuf, Vec<u8>)> {
    static REGULAR: OnceLock<Option<(std::path::PathBuf, Vec<u8>)>> = OnceLock::new();
    static BOLD: OnceLock<Option<(std::path::PathBuf, Vec<u8>)>> = OnceLock::new();
    let cell = if bold { &BOLD } else { &REGULAR };
    cell.get_or_init(|| {
        let names: &[&str] = if bold {
            &["arialbd.ttf", "Arial Bold.ttf", "DejaVuSans-Bold.ttf", "LiberationSans-Bold.ttf"]
        } else {
            &["arial.ttf", "Arial.ttf", "DejaVuSans.ttf", "LiberationSans-Regular.ttf"]
        };
        let dirs = [
            std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_default(),
            "/System/Library/Fonts/Supplemental".into(),
            "/Library/Fonts".into(),
            "/usr/share/fonts/truetype/dejavu".into(),
            "/usr/share/fonts/truetype/liberation".into(),
        ];
        for d in dirs.iter().filter(|d| !d.is_empty()) {
            for n in names {
                let path = std::path::Path::new(d).join(n);
                if let Ok(b) = std::fs::read(&path) {
                    return Some((path, b));
                }
            }
        }
        None
    })
    .as_ref()
}

const CJK_FONTS: &[&str] = &[
    "C:/Windows/Fonts/YuGothM.ttc",
    "C:/Windows/Fonts/meiryo.ttc",
    "C:/Windows/Fonts/msgothic.ttc",
    "C:/Windows/Fonts/msyh.ttc",
    "C:/Windows/Fonts/malgun.ttf",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
];

fn fallback_faces() -> &'static [ttf_parser::Face<'static>] {
    static DATA: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    static FACES: OnceLock<Vec<ttf_parser::Face<'static>>> = OnceLock::new();
    FACES.get_or_init(|| {
        let data = DATA.get_or_init(|| CJK_FONTS.iter().filter_map(|p| std::fs::read(p).ok()).take(3).collect());
        data.iter().filter_map(|b| ttf_parser::Face::parse(b, 0).ok()).collect()
    })
}

fn glyph_for<'a>(primary: &'a ttf_parser::Face<'static>, ch: char) -> (&'a ttf_parser::Face<'static>, ttf_parser::GlyphId) {
    if let Some(g) = primary.glyph_index(ch) {
        return (primary, g);
    }
    for f in fallback_faces() {
        if let Some(g) = f.glyph_index(ch) {
            return (f, g);
        }
    }
    (primary, ttf_parser::GlyphId(0))
}

pub fn font_data(bold: bool) -> Option<&'static [u8]> {
    system_font(bold).map(|f| f.1.as_slice())
}

pub fn font_path(bold: bool) -> Option<&'static std::path::Path> {
    system_font(bold).map(|f| f.0.as_path())
}

pub struct RenderedText {
    pub w: usize,
    pub h: usize,
    pub alpha: Vec<u8>,
}

fn drawable_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter_map(|c| match c {
        '\t' => Some(' '),
        c if c.is_control() => None,
        c => Some(c),
    })
}

pub fn measure(text: &str, size: f32, bold: bool) -> Option<(f32, f32)> {
    let face = ttf_parser::Face::parse(font_data(bold)?, 0).ok()?;
    let scale = size / face.units_per_em() as f32;
    let mut w = 0.0;
    for ch in drawable_chars(text) {
        let (f, gid) = glyph_for(&face, ch);
        w += f.glyph_hor_advance(gid).unwrap_or(0) as f32 * size / f.units_per_em() as f32;
    }
    let h = (face.ascender() - face.descender()) as f32 * scale;
    Some((w, h))
}

pub fn advances(units: &[u16], size: f32, bold: bool) -> Vec<f32> {
    let face = font_data(bold).and_then(|d| ttf_parser::Face::parse(d, 0).ok());
    let mut out = vec![0.0; units.len()];
    let mut i = 0;
    for r in char::decode_utf16(units.iter().copied()) {
        let (ch, n) = match r {
            Ok(c) => (c, c.len_utf16()),
            Err(_) => ('\u{fffd}', 1),
        };
        let ch = if ch == '\t' { ' ' } else { ch };
        if !ch.is_control() {
            out[i] = match &face {
                Some(face) => {
                    let (f, gid) = glyph_for(face, ch);
                    f.glyph_hor_advance(gid).unwrap_or(0) as f32 * size / f.units_per_em() as f32
                }
                None => size * 0.5,
            };
        }
        i += n;
    }
    out
}

pub fn ascent(size: f32, bold: bool) -> f32 {
    font_data(bold)
        .and_then(|d| ttf_parser::Face::parse(d, 0).ok())
        .map(|f| f.ascender() as f32 * size / f.units_per_em() as f32)
        .unwrap_or(size * 0.8)
}

pub fn render(text: &str, size: f32, bold: bool) -> Option<RenderedText> {
    let face = ttf_parser::Face::parse(font_data(bold)?, 0).ok()?;
    let scale = size / face.units_per_em() as f32;
    let (tw, th) = measure(text, size, bold)?;
    let w = tw.ceil() as usize + 2;
    let h = th.ceil() as usize + 2;
    let mut cov = Coverage::new(w, h);
    let baseline = face.ascender() as f32 * scale + 1.0;
    let mut x = 1.0f32;
    for ch in drawable_chars(text) {
        let (f, gid) = glyph_for(&face, ch);
        let s = size / f.units_per_em() as f32;
        let mut b = Outline { cov: &mut cov, scale: s, ox: x, oy: baseline, last: (0.0, 0.0), start: (0.0, 0.0) };
        f.outline_glyph(gid, &mut b);
        x += f.glyph_hor_advance(gid).unwrap_or(0) as f32 * s;
    }
    Some(RenderedText { w, h, alpha: cov.finish() })
}

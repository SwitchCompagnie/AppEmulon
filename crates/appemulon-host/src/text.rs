use crate::canvas::{Image, Paint};
use ab_glyph::{point, Font, FontRef, GlyphId, PxScale, ScaleFont};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Face {
    Body,
    Label,
    Title,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Style {
    pub(crate) face: Face,
    pub(crate) size: f32,
    pub(crate) tracking: f32,
}

pub(crate) fn body(size: f32) -> Style {
    Style { face: Face::Body, size, tracking: 0.0 }
}

pub(crate) fn caps(size: f32) -> Style {
    Style { face: Face::Label, size, tracking: size * 0.12 }
}

pub(crate) fn title(size: f32) -> Style {
    Style { face: Face::Title, size, tracking: size * 0.1 }
}

struct Fonts {
    body: FontRef<'static>,
    label: FontRef<'static>,
    title: FontRef<'static>,
}

fn fonts() -> Option<&'static Fonts> {
    static FONTS: OnceLock<Option<Fonts>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            Some(Fonts {
                body: FontRef::try_from_slice(crate::fonts::INTER).ok()?,
                label: FontRef::try_from_slice(crate::fonts::SPACE_MONO_BOLD).ok()?,
                title: FontRef::try_from_slice(crate::fonts::ORBITRON).ok()?,
            })
        })
        .as_ref()
}

fn font(face: Face) -> Option<&'static FontRef<'static>> {
    let f = fonts()?;
    Some(match face {
        Face::Body => &f.body,
        Face::Label => &f.label,
        Face::Title => &f.title,
    })
}

fn px_scale(font: &FontRef<'static>, size: f32) -> PxScale {
    let em = font.units_per_em().unwrap_or(1000.0).max(1.0);
    PxScale::from(size * font.height_unscaled() / em)
}

fn prepare(style: Style, text: &str) -> String {
    match style.face {
        Face::Body => text.to_string(),
        Face::Label | Face::Title => text.to_uppercase(),
    }
}

fn layout(style: Style, text: &str, mut each: impl FnMut(&FontRef<'static>, PxScale, GlyphId, f32)) -> f32 {
    let Some(f) = font(style.face) else {
        return 0.0;
    };
    let scale = px_scale(f, style.size);
    let sf = f.as_scaled(scale);
    let mut caret = 0.0;
    let mut prev: Option<GlyphId> = None;
    for ch in text.chars() {
        let id = f.glyph_id(ch);
        if let Some(p) = prev {
            caret += sf.kern(p, id);
            caret += style.tracking;
        }
        each(f, scale, id, caret);
        caret += sf.h_advance(id);
        prev = Some(id);
    }
    caret
}

pub(crate) fn measure(style: Style, text: &str) -> f32 {
    layout(style, &prepare(style, text), |_, _, _, _| {})
}

pub(crate) fn cap_height(style: Style) -> f32 {
    font(style.face)
        .and_then(|f| {
            let g = f.glyph_id('H').with_scale_and_position(px_scale(f, style.size), point(0.0, 0.0));
            f.outline_glyph(g).map(|o| o.px_bounds().height())
        })
        .unwrap_or(style.size * 0.7)
}

fn dots(style: Style) -> &'static str {
    match style.face {
        Face::Body => "\u{2026}",
        Face::Label | Face::Title => "...",
    }
}

pub(crate) fn ellipsize(style: Style, text: &str, max_w: f32) -> String {
    if measure(style, text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let tail = dots(style);
    let fits = |n: usize| {
        let s: String = chars[..n].iter().collect();
        measure(style, &format!("{}{tail}", s.trim_end())) <= max_w
    };
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 && !fits(0) {
        return String::new();
    }
    let s: String = chars[..lo].iter().collect();
    format!("{}{tail}", s.trim_end())
}

impl Image {
    pub(crate) fn text(&mut self, x: f32, middle: f32, style: Style, text: &str, paint: Paint) -> f32 {
        let baseline = (middle + cap_height(style) / 2.0).round();
        layout(style, &prepare(style, text), |f, scale, id, cx| {
            let g = id.with_scale_and_position(scale, point(x + cx, baseline));
            if let Some(o) = f.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, c| self.blend(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, paint, c.min(1.0).powf(0.85)));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{solid, FG};

    #[test]
    fn launcher_fonts_load() {
        assert!(fonts().is_some());
        for face in [Face::Body, Face::Label, Face::Title] {
            let s = Style { face, size: 13.0, tracking: 0.0 };
            assert!(measure(s, "Controls") > 20.0, "{face:?}");
        }
    }

    #[test]
    fn measure_grows_with_text_and_size() {
        assert_eq!(measure(body(13.0), ""), 0.0);
        assert!(measure(body(13.0), "ABC") < measure(body(13.0), "ABCDEF"));
        let small = measure(body(13.0), "Keyboard");
        let big = measure(body(26.0), "Keyboard");
        assert!((big - 2.0 * small).abs() < 0.5, "{small} {big}");
        assert_eq!(measure(caps(11.0), "close"), measure(caps(11.0), "CLOSE"));
        assert!(measure(caps(11.0), "CLOSE") > measure(Style { tracking: 0.0, ..caps(11.0) }, "CLOSE"));
    }

    #[test]
    fn cap_height_is_plausible() {
        let h = cap_height(body(20.0));
        assert!(h > 12.0 && h < 17.0, "{h}");
    }

    #[test]
    fn ellipsize_fits_and_keeps_short_text() {
        let s = body(13.0);
        assert_eq!(ellipsize(s, "SPACE", 200.0), "SPACE");
        let long = "Press the gamepad button for TOUCH 50,75 (no controller connected)";
        let cut = ellipsize(s, long, 120.0);
        assert!(cut.ends_with('\u{2026}') && measure(s, &cut) <= 120.0, "{cut}");
        assert!(cut.chars().count() > 4);
        assert_eq!(ellipsize(s, long, 1.0), "");
        let c = caps(11.0);
        let cut = ellipsize(c, "KEYBOARD AND MOUSE", 60.0);
        assert!(cut.ends_with("...") && measure(c, &cut) <= 60.0, "{cut}");
    }

    #[test]
    fn text_draws_smooth_ink_inside_its_box() {
        let mut img = Image::new(120, 30);
        let w = img.text(4.0, 15.0, body(16.0), "Keyboard", solid(FG));
        assert!(w > 40.0 && w < 100.0);
        let alphas: Vec<u8> = (0..img.h).flat_map(|y| (0..img.w).map(move |x| (x, y))).map(|(x, y)| img.pixel(x, y)[3]).collect();
        assert!(alphas.iter().any(|a| *a > 200));
        assert!(alphas.iter().any(|a| *a > 20 && *a < 200));
        assert!((0..img.w).all(|x| img.pixel(x, 0)[3] == 0 && img.pixel(x, img.h - 1)[3] == 0));
    }
}

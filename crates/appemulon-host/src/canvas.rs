pub(crate) const SURFACE: [u8; 3] = [13, 13, 24];
pub(crate) const SURFACE_HOVER: [u8; 3] = [26, 26, 46];
pub(crate) const LINE: [u8; 3] = [38, 38, 56];
pub(crate) const OUTLINE: [u8; 3] = [72, 72, 100];
pub(crate) const FG: [u8; 3] = [238, 238, 248];
pub(crate) const MUTED: [u8; 3] = [140, 140, 160];
pub(crate) const BG: [u8; 3] = [3, 3, 8];
pub(crate) const WHITE: [u8; 3] = [255, 255, 255];
pub(crate) const BUTTON_FG: [u8; 3] = [8, 8, 16];

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Paint {
    pub(crate) color: [u8; 3],
    pub(crate) alpha: f32,
}

pub(crate) fn solid(color: [u8; 3]) -> Paint {
    Paint { color, alpha: 1.0 }
}

pub(crate) fn faded(color: [u8; 3], alpha: f32) -> Paint {
    Paint { color, alpha }
}

pub(crate) struct Image {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) rgba: Vec<u8>,
}

pub(crate) fn round_box(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let qx = (px - (x + w / 2.0)).abs() - (w / 2.0 - r);
    let qy = (py - (y + h / 2.0)).abs() - (h / 2.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

pub(crate) fn segment(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt()
}

impl Image {
    pub(crate) fn new(w: usize, h: usize) -> Image {
        Image { w, h, rgba: vec![0; w * h * 4] }
    }

    #[cfg(test)]
    pub(crate) fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let o = (y * self.w + x) * 4;
        [self.rgba[o], self.rgba[o + 1], self.rgba[o + 2], self.rgba[o + 3]]
    }

    pub(crate) fn blend(&mut self, x: i32, y: i32, paint: Paint, coverage: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let a = (coverage * paint.alpha).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let o = (y as usize * self.w + x as usize) * 4;
        let keep = 1.0 - a;
        for k in 0..3 {
            self.rgba[o + k] = (paint.color[k] as f32 * a + self.rgba[o + k] as f32 * keep).round() as u8;
        }
        self.rgba[o + 3] = (255.0 * a + self.rgba[o + 3] as f32 * keep).round() as u8;
    }

    pub(crate) fn shape(&mut self, bounds: (f32, f32, f32, f32), paint: Paint, sd: impl Fn(f32, f32) -> f32) {
        let x0 = bounds.0.floor().max(0.0) as i32;
        let y0 = bounds.1.floor().max(0.0) as i32;
        let x1 = (bounds.2.ceil() as i32).min(self.w as i32);
        let y1 = (bounds.3.ceil() as i32).min(self.h as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                let d = sd(x as f32 + 0.5, y as f32 + 0.5);
                self.blend(x, y, paint, (0.5 - d).clamp(0.0, 1.0));
            }
        }
    }

    pub(crate) fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, paint: Paint) {
        let (x0, y0) = (x.round() as i32, y.round() as i32);
        let (x1, y1) = ((x + w).round() as i32, (y + h).round() as i32);
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.blend(xx, yy, paint, 1.0);
            }
        }
    }

    pub(crate) fn fill_round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, paint: Paint) {
        self.shape((x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0), paint, |px, py| round_box(px, py, x, y, w, h, r));
    }

    pub(crate) fn stroke_round(&mut self, (x, y, w, h): (f32, f32, f32, f32), r: f32, width: f32, paint: Paint) {
        let half = width / 2.0;
        self.shape((x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0), paint, |px, py| round_box(px, py, x + half, y + half, w - width, h - width, (r - half).max(0.0)).abs() - half);
    }

    pub(crate) fn circle(&mut self, cx: f32, cy: f32, r: f32, paint: Paint) {
        self.shape((cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0), paint, |px, py| ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r);
    }

    pub(crate) fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, paint: Paint) {
        let o = r + width;
        self.shape((cx - o, cy - o, cx + o, cy + o), paint, |px, py| (((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r).abs() - width / 2.0);
    }

    pub(crate) fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, paint: Paint) {
        let m = width + 1.0;
        let bounds = (a.0.min(b.0) - m, a.1.min(b.1) - m, a.0.max(b.0) + m, a.1.max(b.1) + m);
        self.shape(bounds, paint, |px, py| segment(px, py, a, b) - width / 2.0);
    }

    pub(crate) fn flipped(&self) -> Vec<u8> {
        let row = self.w * 4;
        let mut out = Vec::with_capacity(self.rgba.len());
        for r in (0..self.h).rev() {
            out.extend_from_slice(&self.rgba[r * row..(r + 1) * row]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_panel_has_clear_corners_and_solid_center() {
        let mut img = Image::new(40, 30);
        img.fill_round(0.0, 0.0, 40.0, 30.0, 10.0, solid(SURFACE));
        assert_eq!(img.pixel(0, 0)[3], 0);
        assert_eq!(img.pixel(20, 15), [SURFACE[0], SURFACE[1], SURFACE[2], 255]);
        let edge = img.pixel(1, 4)[3];
        assert!(edge > 0 && edge < 255);
    }

    #[test]
    fn stroke_stays_inside_and_leaves_center() {
        let mut img = Image::new(40, 30);
        img.stroke_round((0.0, 0.0, 40.0, 30.0), 8.0, 1.0, solid(LINE));
        assert_eq!(img.pixel(20, 15)[3], 0);
        assert_eq!(img.pixel(20, 0), [LINE[0], LINE[1], LINE[2], 255]);
        assert_eq!(img.pixel(0, 15), [LINE[0], LINE[1], LINE[2], 255]);
    }

    #[test]
    fn blending_is_premultiplied() {
        let mut img = Image::new(1, 1);
        img.blend(0, 0, faded(WHITE, 0.5), 1.0);
        assert_eq!(img.pixel(0, 0), [128, 128, 128, 128]);
        img.blend(0, 0, solid(BG), 1.0);
        assert_eq!(img.pixel(0, 0), [BG[0], BG[1], BG[2], 255]);
    }

    #[test]
    fn flip_reverses_rows() {
        let mut img = Image::new(1, 2);
        img.rect(0.0, 0.0, 1.0, 1.0, solid(WHITE));
        let f = img.flipped();
        assert_eq!(&f[4..8], &[255, 255, 255, 255]);
        assert_eq!(&f[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn line_and_ring_cover_their_path() {
        let mut img = Image::new(20, 20);
        img.line((2.0, 10.0), (18.0, 10.0), 2.0, solid(FG));
        assert_eq!(img.pixel(10, 9)[3], 255);
        assert_eq!(img.pixel(10, 3)[3], 0);
        let mut img = Image::new(20, 20);
        img.ring(10.0, 10.0, 6.0, 2.0, solid(FG));
        assert_eq!(img.pixel(10, 10)[3], 0);
        assert_eq!(img.pixel(15, 9)[3], 255);
        img.circle(10.0, 10.0, 2.0, solid(MUTED));
        assert_eq!(img.pixel(10, 10)[3], 255);
        assert_eq!(img.pixel(1, 1)[3], 0);
    }
}

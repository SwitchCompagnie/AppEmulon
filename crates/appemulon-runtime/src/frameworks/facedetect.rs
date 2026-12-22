#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub left_eye: Option<(f32, f32)>,
    pub right_eye: Option<(f32, f32)>,
    pub mouth: Option<(f32, f32)>,
}

pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub luma: Vec<f32>,
    pub skin: Vec<bool>,
    pub red: Vec<f32>,
}

const WORK_SIZE: usize = 240;

pub fn prepare(rgba: &[u8], width: usize, height: usize) -> Gray {
    let step = (width.max(height) as f32 / WORK_SIZE as f32).max(1.0);
    let w = ((width as f32 / step) as usize).max(1);
    let h = ((height as f32 / step) as usize).max(1);
    let mut luma = vec![0.0; w * h];
    let mut skin = vec![false; w * h];
    let mut red = vec![0.0; w * h];
    for y in 0..h {
        let y0 = (y as f32 * step) as usize;
        let y1 = (((y + 1) as f32 * step) as usize).clamp(y0 + 1, height);
        for x in 0..w {
            let x0 = (x as f32 * step) as usize;
            let x1 = (((x + 1) as f32 * step) as usize).clamp(x0 + 1, width);
            let mut acc = [0.0f32; 3];
            let mut n = 0.0;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy * width + sx) * 4;
                    acc[0] += rgba[i] as f32;
                    acc[1] += rgba[i + 1] as f32;
                    acc[2] += rgba[i + 2] as f32;
                    n += 1.0;
                }
            }
            let (r, g, b) = (acc[0] / n, acc[1] / n, acc[2] / n);
            let yy = 0.299 * r + 0.587 * g + 0.114 * b;
            let cb = 128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b;
            let cr = 128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b;
            let i = y * w + x;
            luma[i] = yy;
            red[i] = cr;
            skin[i] = yy > 40.0 && (133.0..=180.0).contains(&cr) && (77.0..=130.0).contains(&cb) && r > g && r > b;
        }
    }
    let mut smooth = skin.clone();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let mut n = 0;
            for dy in 0..3 {
                for dx in 0..3 {
                    n += skin[(y + dy - 1) * w + x + dx - 1] as u32;
                }
            }
            smooth[y * w + x] = n >= 5;
        }
    }
    Gray { w, h, luma, skin: smooth, red }
}

struct Component {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    area: usize,
}

fn components(g: &Gray) -> Vec<Component> {
    let mut label = vec![u32::MAX; g.w * g.h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..g.w * g.h {
        if !g.skin[start] || label[start] != u32::MAX {
            continue;
        }
        let id = out.len() as u32;
        let mut c = Component { x0: usize::MAX, y0: usize::MAX, x1: 0, y1: 0, area: 0 };
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % g.w, i / g.w);
            c.x0 = c.x0.min(x);
            c.y0 = c.y0.min(y);
            c.x1 = c.x1.max(x);
            c.y1 = c.y1.max(y);
            c.area += 1;
            let mut push = |j: usize| {
                if g.skin[j] && label[j] == u32::MAX {
                    label[j] = id;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1);
            }
            if x + 1 < g.w {
                push(i + 1);
            }
            if y > 0 {
                push(i - g.w);
            }
            if y + 1 < g.h {
                push(i + g.w);
            }
        }
        out.push(c);
    }
    out
}

fn dark_centroid(g: &Gray, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<(f32, f32, f32)> {
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut vals: Vec<f32> = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        for x in x0..x1 {
            vals.push(g.luma[y * g.w + x]);
        }
    }
    let mut sorted = vals.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let cut = sorted[(sorted.len() / 10).min(sorted.len() - 1)];
    let mean = sorted.iter().sum::<f32>() / sorted.len() as f32;
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in y0..y1 {
        for x in x0..x1 {
            if g.luma[y * g.w + x] <= cut {
                sx += x as f32 + 0.5;
                sy += y as f32 + 0.5;
                n += 1.0;
            }
        }
    }
    (n > 0.0).then(|| (sx / n, sy / n, mean - cut))
}

fn reddest_centroid(g: &Gray, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<(f32, f32)> {
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut scores: Vec<f32> = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        for x in x0..x1 {
            let i = y * g.w + x;
            scores.push(g.red[i] - g.luma[i] * 0.25);
        }
    }
    let mut sorted = scores.clone();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let cut = sorted[(sorted.len() / 8).min(sorted.len() - 1)];
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    let mut k = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if scores[k] >= cut {
                sx += x as f32 + 0.5;
                sy += y as f32 + 0.5;
                n += 1.0;
            }
            k += 1;
        }
    }
    (n > 0.0).then(|| (sx / n, sy / n))
}

pub fn detect(rgba: &[u8], width: usize, height: usize, min_size: f32) -> Vec<Face> {
    if width < 8 || height < 8 || rgba.len() < width * height * 4 {
        return Vec::new();
    }
    let g = prepare(rgba, width, height);
    let scale_x = width as f32 / g.w as f32;
    let scale_y = height as f32 / g.h as f32;
    let min_side = (g.w.min(g.h) as f32 * min_size.max(0.08)).max(6.0);
    let mut faces = Vec::new();
    for c in components(&g) {
        let cw = c.x1 - c.x0 + 1;
        let ch = c.y1 - c.y0 + 1;
        if (cw as f32) < min_side {
            continue;
        }
        let fh = ch.min((cw as f32 * 1.35) as usize);
        let fill = c.area as f32 / (cw * ch) as f32;
        let aspect = fh as f32 / cw as f32;
        if fill < 0.35 || !(0.75..=1.6).contains(&aspect) {
            continue;
        }
        let (fx0, fy0) = (c.x0, c.y0);
        let band = |a: f32, b: f32| (fy0 + (fh as f32 * a) as usize, fy0 + (fh as f32 * b) as usize);
        let (ey0, ey1) = band(0.2, 0.55);
        let mid = fx0 + cw / 2;
        let left = dark_centroid(&g, fx0 + cw / 8, ey0, mid, ey1);
        let right = dark_centroid(&g, mid, ey0, fx0 + cw - cw / 8, ey1);
        let (Some(l), Some(r)) = (left, right) else { continue };
        if l.2 < 18.0 || r.2 < 18.0 || (l.1 - r.1).abs() > fh as f32 * 0.2 || (r.0 - l.0) < cw as f32 * 0.2 {
            continue;
        }
        let (my0, my1) = band(0.62, 0.92);
        let mouth = reddest_centroid(&g, fx0 + cw / 4, my0, fx0 + cw - cw / 4, my1.min(g.h));
        faces.push((
            c.area,
            Face {
                x: fx0 as f32 * scale_x,
                y: fy0 as f32 * scale_y,
                w: cw as f32 * scale_x,
                h: fh as f32 * scale_y,
                left_eye: Some((l.0 * scale_x, l.1 * scale_y)),
                right_eye: Some((r.0 * scale_x, r.1 * scale_y)),
                mouth: mouth.map(|(x, y)| (x * scale_x, y * scale_y)),
            },
        ));
    }
    faces.sort_by_key(|f| std::cmp::Reverse(f.0));
    faces.into_iter().map(|f| f.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(img: &mut [u8], w: usize, x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3]) {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w + x) * 4;
                img[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }

    fn synthetic_face() -> (Vec<u8>, usize, usize) {
        let (w, h) = (200, 200);
        let mut img = vec![0u8; w * h * 4];
        paint(&mut img, w, 0, 0, w, h, [40, 90, 160]);
        paint(&mut img, w, 60, 40, 140, 150, [224, 172, 140]);
        paint(&mut img, w, 75, 70, 90, 80, [30, 20, 20]);
        paint(&mut img, w, 110, 70, 125, 80, [30, 20, 20]);
        paint(&mut img, w, 85, 120, 115, 128, [180, 40, 50]);
        (img, w, h)
    }

    #[test]
    fn finds_synthetic_face_and_landmarks() {
        let (img, w, h) = synthetic_face();
        let faces = detect(&img, w, h, 0.0);
        assert_eq!(faces.len(), 1);
        let f = faces[0];
        assert!((f.x - 60.0).abs() < 4.0 && (f.y - 40.0).abs() < 4.0, "{f:?}");
        let (lx, ly) = f.left_eye.unwrap();
        let (rx, _) = f.right_eye.unwrap();
        assert!((lx - 82.0).abs() < 6.0 && (ly - 75.0).abs() < 6.0, "{f:?}");
        assert!((rx - 117.0).abs() < 6.0, "{f:?}");
        let (mx, my) = f.mouth.unwrap();
        assert!((mx - 100.0).abs() < 8.0 && (my - 124.0).abs() < 8.0, "{f:?}");
    }

    #[test]
    fn ignores_plain_skin_patch_and_background() {
        let (w, h) = (120, 120);
        let mut img = vec![0u8; w * h * 4];
        paint(&mut img, w, 0, 0, w, h, [40, 90, 160]);
        assert!(detect(&img, w, h, 0.0).is_empty());
        paint(&mut img, w, 30, 30, 90, 100, [224, 172, 140]);
        assert!(detect(&img, w, h, 0.0).is_empty());
    }
}

use super::coremedia::string_cell;
use super::DataFn;
use crate::foundation::number::{number_of, NumberData};
use crate::foundation::string::{get_or_constant, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::uikit::geometry::{Affine, Point, Rect};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::BTreeMap;
use std::sync::Arc;

type Px = [f32; 4];

const INFINITE_ORIGIN: f32 = -8.507_059e37;
const INFINITE_SIZE: f32 = 1.701_411_8e38;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Extent {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Extent {
    const INFINITE: Extent = Extent { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, w: f64::INFINITY, h: f64::INFINITY };
    const EMPTY: Extent = Extent { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };

    fn is_infinite(&self) -> bool {
        self.w.is_infinite() || self.h.is_infinite()
    }

    fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    fn from_rect(r: Rect) -> Extent {
        if r.w >= INFINITE_SIZE * 0.5 || r.h >= INFINITE_SIZE * 0.5 {
            return Extent::INFINITE;
        }
        let (x, w) = if r.w < 0.0 { (r.x + r.w, -r.w) } else { (r.x, r.w) };
        let (y, h) = if r.h < 0.0 { (r.y + r.h, -r.h) } else { (r.y, r.h) };
        Extent { x: x as f64, y: y as f64, w: w as f64, h: h as f64 }
    }

    fn to_rect(self) -> Rect {
        if self.is_infinite() {
            Rect { x: INFINITE_ORIGIN, y: INFINITE_ORIGIN, w: INFINITE_SIZE, h: INFINITE_SIZE }
        } else if self.is_empty() {
            Rect { x: f32::INFINITY, y: f32::INFINITY, w: 0.0, h: 0.0 }
        } else {
            Rect { x: self.x as f32, y: self.y as f32, w: self.w as f32, h: self.h as f32 }
        }
    }

    fn intersect(&self, o: &Extent) -> Extent {
        if self.is_infinite() {
            return *o;
        }
        if o.is_infinite() {
            return *self;
        }
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        if x1 <= x0 || y1 <= y0 {
            Extent::EMPTY
        } else {
            Extent { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        }
    }

    fn outset(&self, d: f64) -> Extent {
        if self.is_infinite() || self.is_empty() {
            return *self;
        }
        Extent { x: self.x - d, y: self.y - d, w: self.w + 2.0 * d, h: self.h + 2.0 * d }
    }

    fn integral(&self) -> IRect {
        let x0 = self.x.floor();
        let y0 = self.y.floor();
        let x1 = (self.x + self.w).ceil();
        let y1 = (self.y + self.h).ceil();
        IRect { x: x0 as i64, y: y0 as i64, w: (x1 - x0).max(0.0) as i64, h: (y1 - y0).max(0.0) as i64 }
    }

    fn transformed(&self, t: &Affine) -> Extent {
        if self.is_infinite() || self.is_empty() {
            return *self;
        }
        let pts = [(self.x, self.y), (self.x + self.w, self.y), (self.x, self.y + self.h), (self.x + self.w, self.y + self.h)];
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for (x, y) in pts {
            let (a, b) = apply(t, x, y);
            x0 = x0.min(a);
            y0 = y0.min(b);
            x1 = x1.max(a);
            y1 = y1.max(b);
        }
        Extent { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct IRect {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

impl IRect {
    fn extent(&self) -> Extent {
        Extent { x: self.x as f64, y: self.y as f64, w: self.w as f64, h: self.h as f64 }
    }
}

fn apply(t: &Affine, x: f64, y: f64) -> (f64, f64) {
    (t.a as f64 * x + t.c as f64 * y + t.tx as f64, t.b as f64 * x + t.d as f64 * y + t.ty as f64)
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum Node {
    Bitmap { width: u32, height: u32, pixels: Arc<Vec<Px>> },
    Color(Px),
    Transform { t: [f32; 6], src: Box<Node> },
    Crop { rect: Extent, src: Box<Node> },
    Clamp { src: Box<Node> },
    Blur { sigma: f64, src: Box<Node> },
    Lanczos { sx: f64, sy: f64, src: Box<Node> },
}

fn affine(t: &[f32; 6]) -> Affine {
    Affine { a: t[0], b: t[1], c: t[2], d: t[3], tx: t[4], ty: t[5] }
}

fn extent(n: &Node) -> Extent {
    match n {
        Node::Bitmap { width, height, .. } => Extent { x: 0.0, y: 0.0, w: *width as f64, h: *height as f64 },
        Node::Color(_) | Node::Clamp { .. } => Extent::INFINITE,
        Node::Transform { t, src } => extent(src).transformed(&affine(t)),
        Node::Crop { rect, src } => rect.intersect(&extent(src)),
        Node::Blur { sigma, src } => extent(src).outset((sigma * 3.0).ceil()),
        Node::Lanczos { sx, sy, src } => {
            let e = extent(src);
            if e.is_infinite() || e.is_empty() {
                e
            } else {
                let x0 = (e.x * sx).floor();
                let y0 = (e.y * sy).floor();
                let x1 = ((e.x + e.w) * sx).ceil();
                let y1 = ((e.y + e.h) * sy).ceil();
                Extent { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
            }
        }
    }
}

fn render(n: &Node, r: IRect) -> Vec<Px> {
    let count = (r.w.max(0) * r.h.max(0)) as usize;
    if count == 0 {
        return Vec::new();
    }
    match n {
        Node::Bitmap { width, height, pixels } => {
            let (w, h) = (*width as i64, *height as i64);
            let mut out = vec![[0.0; 4]; count];
            for y in 0..r.h {
                let sy = r.y + y;
                if sy < 0 || sy >= h {
                    continue;
                }
                for x in 0..r.w {
                    let sx = r.x + x;
                    if sx >= 0 && sx < w {
                        out[(y * r.w + x) as usize] = pixels[(sy * w + sx) as usize];
                    }
                }
            }
            out
        }
        Node::Color(c) => vec![*c; count],
        Node::Crop { rect, src } => {
            let mut out = render(src, r);
            for y in 0..r.h {
                let cy = (r.y + y) as f64 + 0.5;
                for x in 0..r.w {
                    let cx = (r.x + x) as f64 + 0.5;
                    if !(cx >= rect.x && cx < rect.x + rect.w && cy >= rect.y && cy < rect.y + rect.h) {
                        out[(y * r.w + x) as usize] = [0.0; 4];
                    }
                }
            }
            out
        }
        Node::Clamp { src } => {
            let e = extent(src);
            if e.is_infinite() {
                return render(src, r);
            }
            let ir = e.integral();
            if ir.w <= 0 || ir.h <= 0 {
                return vec![[0.0; 4]; count];
            }
            let x0 = r.x.clamp(ir.x, ir.x + ir.w - 1);
            let x1 = (r.x + r.w - 1).clamp(ir.x, ir.x + ir.w - 1);
            let y0 = r.y.clamp(ir.y, ir.y + ir.h - 1);
            let y1 = (r.y + r.h - 1).clamp(ir.y, ir.y + ir.h - 1);
            let sr = IRect { x: x0, y: y0, w: x1 - x0 + 1, h: y1 - y0 + 1 };
            let s = render(src, sr);
            let mut out = Vec::with_capacity(count);
            for y in 0..r.h {
                let sy = (r.y + y).clamp(y0, y1) - y0;
                for x in 0..r.w {
                    let sx = (r.x + x).clamp(x0, x1) - x0;
                    out.push(s[(sy * sr.w + sx) as usize]);
                }
            }
            out
        }
        Node::Transform { t, src } => render_transform(&affine(t), src, r),
        Node::Blur { sigma, src } => render_blur(*sigma, src, r),
        Node::Lanczos { sx, sy, src } => render_lanczos(*sx, *sy, src, r),
    }
}

fn render_transform(t: &Affine, src: &Node, r: IRect) -> Vec<Px> {
    let count = (r.w * r.h) as usize;
    let Some(inv) = t.invert() else { return vec![[0.0; 4]; count] };
    if t.a == 1.0 && t.b == 0.0 && t.c == 0.0 && t.d == 1.0 && t.tx.fract() == 0.0 && t.ty.fract() == 0.0 {
        return render(src, IRect { x: r.x - t.tx as i64, y: r.y - t.ty as i64, w: r.w, h: r.h });
    }
    let need = r.extent().transformed(&inv).outset(1.0).intersect(&extent(src));
    if need.is_empty() {
        return vec![[0.0; 4]; count];
    }
    let sr = need.integral();
    let s = render(src, sr);
    let fetch = |x: i64, y: i64| -> Px {
        if x < sr.x || y < sr.y || x >= sr.x + sr.w || y >= sr.y + sr.h {
            [0.0; 4]
        } else {
            s[((y - sr.y) * sr.w + (x - sr.x)) as usize]
        }
    };
    let mut out = Vec::with_capacity(count);
    for y in 0..r.h {
        for x in 0..r.w {
            let (u, v) = apply(&inv, (r.x + x) as f64 + 0.5, (r.y + y) as f64 + 0.5);
            let (u, v) = (u - 0.5, v - 0.5);
            let (fx, fy) = (u.floor(), v.floor());
            let (ax, ay) = ((u - fx) as f32, (v - fy) as f32);
            let (ix, iy) = (fx as i64, fy as i64);
            let p00 = fetch(ix, iy);
            let p10 = fetch(ix + 1, iy);
            let p01 = fetch(ix, iy + 1);
            let p11 = fetch(ix + 1, iy + 1);
            let mut p = [0.0; 4];
            for c in 0..4 {
                let top = p00[c] + (p10[c] - p00[c]) * ax;
                let bottom = p01[c] + (p11[c] - p01[c]) * ax;
                p[c] = top + (bottom - top) * ay;
            }
            out.push(p);
        }
    }
    out
}

fn gaussian_kernel(sigma: f64) -> Vec<f32> {
    let k = (sigma * 3.0).ceil().max(1.0) as i64;
    let mut w: Vec<f64> = (-k..=k).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f64 = w.iter().sum();
    for v in w.iter_mut() {
        *v /= sum;
    }
    w.into_iter().map(|v| v as f32).collect()
}

fn render_blur(sigma: f64, src: &Node, r: IRect) -> Vec<Px> {
    if sigma <= 0.0 {
        return render(src, r);
    }
    let kernel = gaussian_kernel(sigma);
    let k = (kernel.len() / 2) as i64;
    let sr = IRect { x: r.x - k, y: r.y - k, w: r.w + 2 * k, h: r.h + 2 * k };
    let s = render(src, sr);
    let mut mid = vec![[0.0f32; 4]; (r.w * sr.h) as usize];
    for y in 0..sr.h {
        let row = &s[(y * sr.w) as usize..((y + 1) * sr.w) as usize];
        for x in 0..r.w {
            let mut acc = [0.0f32; 4];
            for (i, w) in kernel.iter().enumerate() {
                let p = row[(x + i as i64) as usize];
                for c in 0..4 {
                    acc[c] += p[c] * w;
                }
            }
            mid[(y * r.w + x) as usize] = acc;
        }
    }
    let mut out = vec![[0.0f32; 4]; (r.w * r.h) as usize];
    for y in 0..r.h {
        for x in 0..r.w {
            let mut acc = [0.0f32; 4];
            for (i, w) in kernel.iter().enumerate() {
                let p = mid[((y + i as i64) * r.w + x) as usize];
                for c in 0..4 {
                    acc[c] += p[c] * w;
                }
            }
            out[(y * r.w + x) as usize] = acc;
        }
    }
    out
}

fn lanczos(x: f64) -> f64 {
    const A: f64 = 3.0;
    if x == 0.0 {
        1.0
    } else if x.abs() >= A {
        0.0
    } else {
        let px = std::f64::consts::PI * x;
        A * px.sin() * (px / A).sin() / (px * px)
    }
}

fn lanczos_taps(scale: f64, start: i64, n: i64) -> (i64, i64, Vec<(i64, Vec<f32>)>) {
    let stretch = if scale < 1.0 { 1.0 / scale } else { 1.0 };
    let support = 3.0 * stretch;
    let mut lo = i64::MAX;
    let mut hi = i64::MIN;
    let mut taps = Vec::with_capacity(n as usize);
    for i in 0..n {
        let center = ((start + i) as f64 + 0.5) / scale;
        let first = (center - support - 0.5).floor() as i64;
        let last = (center + support - 0.5).ceil() as i64;
        let mut w: Vec<f64> = (first..=last).map(|j| lanczos(((j as f64 + 0.5) - center) / stretch)).collect();
        let sum: f64 = w.iter().sum();
        if sum.abs() > 1e-12 {
            for v in w.iter_mut() {
                *v /= sum;
            }
        }
        lo = lo.min(first);
        hi = hi.max(last);
        taps.push((first, w.into_iter().map(|v| v as f32).collect()));
    }
    (lo, hi, taps)
}

fn render_lanczos(sx: f64, sy: f64, src: &Node, r: IRect) -> Vec<Px> {
    let count = (r.w * r.h) as usize;
    if sx <= 0.0 || sy <= 0.0 {
        return vec![[0.0; 4]; count];
    }
    let (x_lo, x_hi, x_taps) = lanczos_taps(sx, r.x, r.w);
    let (y_lo, y_hi, y_taps) = lanczos_taps(sy, r.y, r.h);
    let sr = IRect { x: x_lo, y: y_lo, w: x_hi - x_lo + 1, h: y_hi - y_lo + 1 };
    let s = render(src, sr);
    let mut mid = vec![[0.0f32; 4]; (r.w * sr.h) as usize];
    for y in 0..sr.h {
        let row = &s[(y * sr.w) as usize..((y + 1) * sr.w) as usize];
        for (x, (first, w)) in x_taps.iter().enumerate() {
            let mut acc = [0.0f32; 4];
            for (k, wk) in w.iter().enumerate() {
                let p = row[(first + k as i64 - sr.x) as usize];
                for c in 0..4 {
                    acc[c] += p[c] * wk;
                }
            }
            mid[(y * r.w) as usize + x] = acc;
        }
    }
    let mut out = vec![[0.0f32; 4]; count];
    for (y, (first, w)) in y_taps.iter().enumerate() {
        for x in 0..r.w as usize {
            let mut acc = [0.0f32; 4];
            for (k, wk) in w.iter().enumerate() {
                let p = mid[((first + k as i64 - sr.y) * r.w) as usize + x];
                for c in 0..4 {
                    acc[c] += p[c] * wk;
                }
            }
            for v in acc.iter_mut().take(3) {
                *v = v.max(0.0);
            }
            acc[3] = acc[3].clamp(0.0, 1.0);
            out[y * r.w as usize + x] = acc;
        }
    }
    out
}

fn to_straight_rgba(px: &[Px], w: i64, h: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in (0..h).rev() {
        for p in &px[(y * w) as usize..((y + 1) * w) as usize] {
            let a = p[3].clamp(0.0, 1.0);
            let f = |v: f32| if a > 0.0 { ((v / a).clamp(0.0, 1.0) * 255.0 + 0.5) as u8 } else { 0 };
            out.extend_from_slice(&[f(p[0]), f(p[1]), f(p[2]), (a * 255.0 + 0.5) as u8]);
        }
    }
    out
}

fn bitmap_from_rows(width: u32, height: u32, top_down_rgba: impl Fn(u32, u32) -> [u8; 4]) -> Node {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in (0..height).rev() {
        for x in 0..width {
            let p = top_down_rgba(x, y);
            let a = p[3] as f32 / 255.0;
            pixels.push([p[0] as f32 / 255.0 * a, p[1] as f32 / 255.0 * a, p[2] as f32 / 255.0 * a, a]);
        }
    }
    Node::Bitmap { width, height, pixels: Arc::new(pixels) }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ImageData {
    node: Node,
}

fn ci_class(m: &Machine, name: &str) -> Class {
    objc::class_named(m, name)
}

fn node_of(m: &Machine, img: Id) -> Node {
    match m.objc.host::<ImageData>(img) {
        Some(d) => d.node.clone(),
        None => m.crash(&format!("Core Image used {img:#x}, which is not a CIImage")),
    }
}

fn new_ci_image(m: &mut Machine, node: Node) -> Id {
    let o = alloc_object(m, ci_class(m, "CIImage"));
    m.objc.set_host(o, ImageData { node });
    o
}

fn autoreleased_image(m: &mut Machine, node: Node) -> Id {
    let o = new_ci_image(m, node);
    autorelease(m, o)
}

fn node_from_cgimage(m: &Machine, cg: Id) -> Option<Node> {
    let d = crate::frameworks::cg::image_of(m, cg)?;
    let (w, h) = (d.width, d.height);
    let rgba = &d.rgba;
    let has_alpha = d.has_alpha;
    Some(bitmap_from_rows(w, h, |x, y| {
        let i = ((y * w + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], if has_alpha { rgba[i + 3] } else { 255 }]
    }))
}

fn node_from_pixel_buffer(m: &Machine, pb: Id) -> Node {
    let (base, w, h, bpr) = super::capture::pixel_buffer(m, pb);
    let bytes = m.mem().bytes(base, bpr * h).to_vec();
    bitmap_from_rows(w, h, |x, y| {
        let i = (y * bpr + x * 4) as usize;
        [bytes[i + 2], bytes[i + 1], bytes[i], bytes[i + 3]]
    })
}

fn image_init_with_cgimage(m: &mut Machine, this: Id, cg: Id) -> Id {
    match node_from_cgimage(m, cg) {
        Some(node) => {
            m.objc.set_host(this, ImageData { node });
            this
        }
        None => {
            objc::release(m, this);
            NIL
        }
    }
}

fn image_with_cgimage(m: &mut Machine) {
    let (cls, _sel, cg): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = image_init_with_cgimage(m, o, cg);
    let r = if o == NIL { NIL } else { autorelease(m, o) };
    m.ret_u32(r);
}

fn init_with_cgimage(m: &mut Machine) {
    let (this, _sel, cg): (Id, Sel, Id) = m.args();
    let r = image_init_with_cgimage(m, this, cg);
    m.ret_u32(r);
}

fn image_init_with_pixel_buffer(m: &mut Machine, this: Id, pb: Id) -> Id {
    if pb == NIL || !super::capture::is_pixel_buffer(m, pb) {
        objc::release(m, this);
        return NIL;
    }
    let node = node_from_pixel_buffer(m, pb);
    m.objc.set_host(this, ImageData { node });
    this
}

fn image_with_pixel_buffer(m: &mut Machine) {
    let (cls, _sel, pb): (Class, Sel, Id) = m.args();
    let o = alloc_object(m, cls);
    let o = image_init_with_pixel_buffer(m, o, pb);
    let r = if o == NIL { NIL } else { autorelease(m, o) };
    m.ret_u32(r);
}

fn init_with_pixel_buffer(m: &mut Machine) {
    let (this, _sel, pb): (Id, Sel, Id) = m.args();
    let r = image_init_with_pixel_buffer(m, this, pb);
    m.ret_u32(r);
}

fn empty_image(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = autoreleased_image(m, Node::Crop { rect: Extent::EMPTY, src: Box::new(Node::Color([0.0; 4])) });
    m.ret_u32(r);
}

fn image_extent(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let e = extent(&node_of(m, this));
    m.ret_struct(dest, e.to_rect());
}

fn image_crop(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let src = node_of(m, this);
    let rect = Extent::from_rect(r);
    let node = if rect.is_infinite() { src } else { Node::Crop { rect, src: Box::new(src) } };
    let o = autoreleased_image(m, node);
    m.ret_u32(o);
}

fn image_apply_transform(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Affine) = m.args();
    let src = node_of(m, this);
    let o = autoreleased_image(m, transform_node(src, t));
    m.ret_u32(o);
}

fn image_clamp(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let src = node_of(m, this);
    let o = autoreleased_image(m, Node::Clamp { src: Box::new(src) });
    m.ret_u32(o);
}

fn image_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn transform_node(src: Node, t: Affine) -> Node {
    if t == Affine::IDENTITY {
        return src;
    }
    Node::Transform { t: [t.a, t.b, t.c, t.d, t.tx, t.ty], src: Box::new(src) }
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum FilterKind {
    GaussianBlur,
    AffineClamp,
    AffineTransform,
    LanczosScale,
    Crop,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FilterData {
    kind: FilterKind,
    name: String,
    values: BTreeMap<String, Id>,
}

fn filter_kind(name: &str) -> Option<FilterKind> {
    Some(match name {
        "CIGaussianBlur" => FilterKind::GaussianBlur,
        "CIAffineClamp" => FilterKind::AffineClamp,
        "CIAffineTransform" => FilterKind::AffineTransform,
        "CILanczosScaleTransform" => FilterKind::LanczosScale,
        "CICrop" => FilterKind::Crop,
        _ => return None,
    })
}

fn input_keys(kind: FilterKind) -> &'static [&'static str] {
    match kind {
        FilterKind::GaussianBlur => &["inputImage", "inputRadius"],
        FilterKind::AffineClamp | FilterKind::AffineTransform => &["inputImage", "inputTransform"],
        FilterKind::LanczosScale => &["inputImage", "inputScale", "inputAspectRatio"],
        FilterKind::Crop => &["inputImage", "inputRectangle"],
    }
}

fn filter(m: &mut Machine, f: Id) -> &mut FilterData {
    if m.objc.host::<FilterData>(f).is_none() {
        m.crash(&format!("CIFilter method called on {f:#x}, which is not a filter created by +filterWithName:"));
    }
    m.objc.host_mut::<FilterData>(f).expect("filter")
}

fn set_filter_value(m: &mut Machine, f: Id, key: &str, value: Id) {
    let kind = filter(m, f).kind;
    if !input_keys(kind).contains(&key) {
        let name = filter(m, f).name.clone();
        objc::raise_exception(m, "NSUnknownKeyException", &format!("[<CIFilter {name}> setValue:forUndefinedKey:]: this class is not key value coding-compliant for the key {key}."));
    }
    let v = if value == NIL { NIL } else { msg(m, value, "copy", &[]) };
    let old = filter(m, f).values.insert(key.to_string(), v);
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn number_value(m: &mut Machine, f: Id, key: &str) -> Option<f64> {
    let v = filter(m, f).values.get(key).copied().unwrap_or(NIL);
    number_of(m, v).map(|n| n.as_f64())
}

fn value_bytes(m: &mut Machine, f: Id, key: &str) -> Option<Vec<u8>> {
    let v = filter(m, f).values.get(key).copied().unwrap_or(NIL);
    if v == NIL {
        return None;
    }
    m.objc.host::<crate::foundation::value::ValueData>(v).map(|d| d.bytes.clone())
}

fn floats(b: &[u8], n: usize) -> Option<Vec<f32>> {
    (b.len() >= n * 4).then(|| b.chunks_exact(4).take(n).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn transform_value(m: &mut Machine, f: Id) -> Affine {
    match value_bytes(m, f, "inputTransform").and_then(|b| floats(&b, 6)) {
        Some(v) => Affine { a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5] },
        None => Affine::IDENTITY,
    }
}

fn set_defaults_for(m: &mut Machine, f: Id) {
    let kind = filter(m, f).kind;
    let defaults: Vec<(&str, Id)> = match kind {
        FilterKind::GaussianBlur => {
            let n = crate::foundation::number::new_number_autoreleased(m, NumberData::Double(10.0));
            vec![("inputRadius", n)]
        }
        FilterKind::LanczosScale => {
            let s = crate::foundation::number::new_number_autoreleased(m, NumberData::Double(1.0));
            let a = crate::foundation::number::new_number_autoreleased(m, NumberData::Double(1.0));
            vec![("inputScale", s), ("inputAspectRatio", a)]
        }
        FilterKind::AffineClamp | FilterKind::AffineTransform => {
            let t = Affine::IDENTITY;
            let v = crate::foundation::value::new_value(m, &[t.a, t.b, t.c, t.d, t.tx, t.ty], "{CGAffineTransform=ffffff}");
            vec![("inputTransform", v)]
        }
        FilterKind::Crop => Vec::new(),
    };
    for (k, v) in defaults {
        set_filter_value(m, f, k, v);
    }
}

fn filter_with_name(m: &mut Machine) {
    let (cls, _sel, name): (Class, Sel, Id) = m.args();
    let r = make_filter(m, cls, name);
    m.ret_u32(r);
}

fn make_filter(m: &mut Machine, cls: Class, name: Id) -> Id {
    if name == NIL {
        return NIL;
    }
    let n = to_rust(m, name);
    let Some(kind) = filter_kind(&n) else {
        m.crash(&format!("Core Image filter {n} is not implemented yet"));
    };
    let o = alloc_object(m, cls);
    m.objc.set_host(o, FilterData { kind, name: n, values: BTreeMap::new() });
    if kind != FilterKind::AffineTransform && kind != FilterKind::Crop {
        set_defaults_for(m, o);
    }
    autorelease(m, o)
}

fn filter_with_name_keys_and_values(m: &mut Machine) {
    let (cls, _sel, name): (Class, Sel, Id) = m.args();
    let f = make_filter(m, cls, name);
    if f != NIL {
        let mut i = 3;
        loop {
            let k: u32 = crate::arg(m, i);
            if k == NIL {
                break;
            }
            let v: u32 = crate::arg(m, i + 1);
            let key = to_rust(m, k);
            set_filter_value(m, f, &key, v);
            i += 2;
        }
    }
    m.ret_u32(f);
}

fn filter_set_defaults(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    set_defaults_for(m, this);
}

fn filter_set_value(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    set_filter_value(m, this, &k, value);
}

fn filter_output(m: &mut Machine, f: Id) -> Id {
    let kind = filter(m, f).kind;
    let input = filter(m, f).values.get("inputImage").copied().unwrap_or(NIL);
    if input == NIL {
        return NIL;
    }
    let src = node_of(m, input);
    let node = match kind {
        FilterKind::GaussianBlur => {
            let r = number_value(m, f, "inputRadius").unwrap_or(10.0);
            if r <= 0.0 {
                src
            } else {
                Node::Blur { sigma: r, src: Box::new(src) }
            }
        }
        FilterKind::AffineClamp => {
            let t = transform_value(m, f);
            transform_node(Node::Clamp { src: Box::new(src) }, t)
        }
        FilterKind::AffineTransform => {
            let t = transform_value(m, f);
            transform_node(src, t)
        }
        FilterKind::LanczosScale => {
            let s = number_value(m, f, "inputScale").unwrap_or(1.0);
            let a = number_value(m, f, "inputAspectRatio").unwrap_or(1.0);
            Node::Lanczos { sx: s * a, sy: s, src: Box::new(src) }
        }
        FilterKind::Crop => {
            let rect = match value_bytes(m, f, "inputRectangle").and_then(|b| floats(&b, 4)) {
                Some(v) => Extent { x: v[0] as f64, y: v[1] as f64, w: v[2] as f64, h: v[3] as f64 },
                None => Extent::INFINITE,
            };
            Node::Crop { rect, src: Box::new(src) }
        }
    };
    autoreleased_image(m, node)
}

fn filter_output_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = filter_output(m, this);
    m.ret_u32(r);
}

fn filter_value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let r = match k.as_str() {
        "outputImage" => filter_output(m, this),
        "name" => {
            let n = filter(m, this).name.clone();
            get_or_constant(m, &n)
        }
        _ => {
            let kind = filter(m, this).kind;
            if !input_keys(kind).contains(&k.as_str()) {
                let name = filter(m, this).name.clone();
                objc::raise_exception(m, "NSUnknownKeyException", &format!("[<CIFilter {name}> valueForUndefinedKey:]: this class is not key value coding-compliant for the key {k}."));
            }
            filter(m, this).values.get(&k).copied().unwrap_or(NIL)
        }
    };
    m.ret_u32(r);
}

fn filter_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = filter(m, this).name.clone();
    let r = get_or_constant(m, &n);
    m.ret_u32(r);
}

fn filter_input_keys(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let kind = filter(m, this).kind;
    let keys: Vec<Id> = input_keys(kind).iter().map(|k| get_or_constant(m, k)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &keys);
    m.ret_u32(r);
}

fn filter_output_keys(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let k = get_or_constant(m, "outputImage");
    let r = crate::foundation::array::new_array_autoreleased(m, &[k]);
    m.ret_u32(r);
}

fn filter_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(values) = m.objc.host::<FilterData>(this).map(|d| d.values.values().copied().collect::<Vec<Id>>()) {
        crate::foundation::util::release_all(m, &values);
    }
    objc::free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ContextData {
    eagl: Id,
    #[serde(default)]
    cg: Id,
}

fn new_context(m: &mut Machine, cls: Class, eagl: Id) -> Id {
    let o = alloc_object(m, cls);
    let eagl = if eagl != NIL { objc::retain(m, eagl) } else { NIL };
    m.objc.set_host(o, ContextData { eagl, cg: NIL });
    o
}

fn context_with_cgcontext(m: &mut Machine) {
    let (cls, _sel, cg, _options): (Class, Sel, Id, Id) = m.args();
    let o = new_context(m, cls, NIL);
    let cg = objc::retain(m, cg);
    if let Some(d) = m.objc.host_mut::<ContextData>(o) {
        d.cg = cg;
    }
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn context_draw_image(m: &mut Machine) {
    let (this, _sel, img, into, from): (Id, Sel, Id, Rect, Rect) = m.args();
    let (eagl, cg) = m.objc.host::<ContextData>(this).map(|d| (d.eagl, d.cg)).unwrap_or((NIL, NIL));
    if cg == NIL {
        let target = if eagl != NIL { "an EAGL context" } else { "a context without a CGContext destination" };
        m.crash(&format!("-[CIContext drawImage:inRect:fromRect:] into {target} is not implemented"));
    }
    if img == NIL {
        return;
    }
    let Some((ir, px)) = render_rect(m, img, from) else { return };
    let rgba = to_straight_rgba(&px, ir.w, ir.h);
    let d = crate::uikit::png::Decoded { width: ir.w as u32, height: ir.h as u32, rgba, has_alpha: true, gray: false };
    let picture = crate::frameworks::cg::new_image(m, d);
    crate::frameworks::cg::draw_image_in(m, cg, into, picture);
    objc::release(m, picture);
}

fn context_with_options(m: &mut Machine) {
    let (cls, _sel, _options): (Class, Sel, Id) = m.args();
    let o = new_context(m, cls, NIL);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn context_with_eagl(m: &mut Machine) {
    let (cls, _sel, eagl): (Class, Sel, Id) = m.args();
    let o = new_context(m, cls, eagl);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn context_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let eagl = NIL;
    m.objc.set_host(this, ContextData { eagl, cg: NIL });
    m.ret_u32(this);
}

fn render_rect(m: &mut Machine, img: Id, r: Rect) -> Option<(IRect, Vec<Px>)> {
    let node = node_of(m, img);
    let e = Extent::from_rect(r);
    if e.is_infinite() || e.is_empty() {
        return None;
    }
    let ir = e.integral();
    if ir.w <= 0 || ir.h <= 0 || ir.w * ir.h > 64 << 20 {
        return None;
    }
    let px = render(&node, ir);
    Some((ir, px))
}

pub fn rendered_cgimage(m: &mut Machine, img: Id) -> Id {
    let r = extent(&node_of(m, img)).to_rect();
    match render_rect(m, img, r) {
        Some((ir, px)) => {
            let rgba = to_straight_rgba(&px, ir.w, ir.h);
            let d = crate::uikit::png::Decoded { width: ir.w as u32, height: ir.h as u32, rgba, has_alpha: true, gray: false };
            crate::frameworks::cg::new_image(m, d)
        }
        None => NIL,
    }
}

fn context_create_cgimage(m: &mut Machine) {
    let (_this, _sel, img, r): (Id, Sel, Id, Rect) = m.args();
    let out = if img == NIL {
        NIL
    } else {
        match render_rect(m, img, r) {
            Some((ir, px)) => {
                let rgba = to_straight_rgba(&px, ir.w, ir.h);
                let d = crate::uikit::png::Decoded { width: ir.w as u32, height: ir.h as u32, rgba, has_alpha: true, gray: false };
                crate::frameworks::cg::new_image(m, d)
            }
            None => NIL,
        }
    };
    m.ret_u32(out);
}

fn context_create_cgimage_format(m: &mut Machine) {
    let (_this, _sel, img, r, format, _space): (Id, Sel, Id, Rect, i32, Id) = m.args();
    if format != KCI_FORMAT_RGBA8 && format != KCI_FORMAT_ARGB8 && format != KCI_FORMAT_BGRA8 {
        m.crash(&format!("-[CIContext createCGImage:fromRect:format:colorSpace:] with format {format} is not implemented yet"));
    }
    let out = if img == NIL {
        NIL
    } else {
        match render_rect(m, img, r) {
            Some((ir, px)) => {
                let rgba = to_straight_rgba(&px, ir.w, ir.h);
                let d = crate::uikit::png::Decoded { width: ir.w as u32, height: ir.h as u32, rgba, has_alpha: true, gray: false };
                crate::frameworks::cg::new_image(m, d)
            }
            None => NIL,
        }
    };
    m.ret_u32(out);
}

const KCI_FORMAT_ARGB8: i32 = 264;
const KCI_FORMAT_BGRA8: i32 = 278;
const KCI_FORMAT_RGBA8: i32 = 280;

fn context_render_to_pixel_buffer(m: &mut Machine) {
    let (_this, _sel, img, pb): (Id, Sel, Id, Id) = m.args();
    if img == NIL || pb == NIL {
        return;
    }
    let (base, w, h, bpr) = super::capture::pixel_buffer(m, pb);
    let node = node_of(m, img);
    let px = render(&node, IRect { x: 0, y: 0, w: w as i64, h: h as i64 });
    let rgba = to_straight_rgba(&px, w as i64, h as i64);
    for y in 0..h {
        let mut row = Vec::with_capacity((w * 4) as usize);
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let a = rgba[i + 3] as u32;
            let pm = |v: u8| ((v as u32 * a + 127) / 255) as u8;
            row.extend_from_slice(&[pm(rgba[i + 2]), pm(rgba[i + 1]), pm(rgba[i]), rgba[i + 3]]);
        }
        m.mem_mut().write_bytes(base + y * bpr, &row);
    }
}

fn context_render_to_bitmap(m: &mut Machine) {
    let (_this, _sel, img, data, row_bytes, r, format, _space): (Id, Sel, Id, GuestPtr, u32, Rect, i32, Id) = m.args();
    let layout: [usize; 4] = match format {
        KCI_FORMAT_RGBA8 => [0, 1, 2, 3],
        KCI_FORMAT_BGRA8 => [2, 1, 0, 3],
        KCI_FORMAT_ARGB8 => [1, 2, 3, 0],
        _ => m.crash(&format!("-[CIContext render:toBitmap:rowBytes:bounds:format:colorSpace:] with format {format} is not implemented yet")),
    };
    if img == NIL || data == 0 {
        return;
    }
    let Some((ir, px)) = render_rect(m, img, r) else { return };
    for y in 0..ir.h {
        let src = &px[((ir.h - 1 - y) * ir.w) as usize..((ir.h - y) * ir.w) as usize];
        let mut row = vec![0u8; (ir.w * 4) as usize];
        for (x, p) in src.iter().enumerate() {
            for c in 0..4 {
                row[x * 4 + layout[c]] = (p[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        m.mem_mut().write_bytes(data + y as u32 * row_bytes, &row);
    }
}

fn context_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((e, cg)) = m.objc.host::<ContextData>(this).map(|d| (d.eagl, d.cg)) {
        objc::release(m, e);
        objc::release(m, cg);
    }
    objc::free_object(m, this);
}

fn image_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DetectorData {
    min_size: f32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FaceData {
    bounds: Rect,
    left_eye: Option<Point>,
    right_eye: Option<Point>,
    mouth: Option<Point>,
}

fn detector_of_type(m: &mut Machine) {
    let (cls, _sel, ty, _context, options): (Class, Sel, Id, Id, Id) = m.args();
    let t = if ty == NIL { String::new() } else { to_rust(m, ty) };
    if t != "CIDetectorTypeFace" {
        m.ret_u32(NIL);
        return;
    }
    let min_size = if options == NIL {
        0.0
    } else {
        let v = crate::foundation::dictionary::get_str(m, options, "CIDetectorMinFeatureSize");
        number_of(m, v).map(|n| n.as_f64() as f32).unwrap_or(0.0)
    };
    let o = alloc_object(m, cls);
    m.objc.set_host(o, DetectorData { min_size });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn exif_to_original(o: i32, w: f32, h: f32, u: f32, v: f32) -> (f32, f32) {
    match o {
        2 => (w - u, v),
        3 => (w - u, h - v),
        4 => (u, h - v),
        5 => (v, u),
        6 => (v, h - u),
        7 => (w - v, h - u),
        8 => (w - v, u),
        _ => (u, v),
    }
}

fn upright(rgba: &[u8], w: usize, h: usize, o: i32) -> (Vec<u8>, usize, usize) {
    if !(2..=8).contains(&o) {
        return (rgba.to_vec(), w, h);
    }
    let (uw, uh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; uw * uh * 4];
    for v in 0..uh {
        for u in 0..uw {
            let (x, y) = exif_to_original(o, w as f32, h as f32, u as f32 + 0.5, v as f32 + 0.5);
            let (x, y) = ((x as usize).min(w - 1), (y as usize).min(h - 1));
            let s = (y * w + x) * 4;
            let d = (v * uw + u) * 4;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (out, uw, uh)
}

fn features_in_image(m: &mut Machine) {
    let (this, sel, img, options): (Id, Sel, Id, Id) = m.args();
    let with_options = m.objc.sel_name(sel).is_some_and(|n| n.ends_with("options:"));
    let Some(min_size) = m.objc.host::<DetectorData>(this).map(|d| d.min_size) else {
        m.crash("-[CIDetector featuresInImage:] on an object that is not a detector");
    };
    let orientation = if with_options && options != NIL {
        let v = crate::foundation::dictionary::get_str(m, options, "CIDetectorImageOrientation");
        number_of(m, v).map(|n| n.as_i64() as i32).unwrap_or(1)
    } else {
        1
    };
    let node = if img == NIL { None } else { Some(node_of(m, img)) };
    let e = node.as_ref().map(extent).unwrap_or(Extent::EMPTY);
    let mut found = Vec::new();
    if let Some(node) = node.filter(|_| !e.is_infinite() && !e.is_empty()) {
        let ir = e.integral();
        let px = render(&node, ir);
        let rgba = to_straight_rgba(&px, ir.w, ir.h);
        let (w, h) = (ir.w as usize, ir.h as usize);
        let (up, uw, uh) = upright(&rgba, w, h, orientation);
        let (fw, fh) = (w as f32, h as f32);
        for f in super::facedetect::detect(&up, uw, uh, min_size) {
            let to_ci = |u: f32, v: f32| {
                let (x, y) = exif_to_original(orientation, fw, fh, u, v);
                Point { x: ir.x as f32 + x, y: ir.y as f32 + (fh - y) }
            };
            let corners = [to_ci(f.x, f.y), to_ci(f.x + f.w, f.y), to_ci(f.x, f.y + f.h), to_ci(f.x + f.w, f.y + f.h)];
            let x0 = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
            let y0 = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            let x1 = corners.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
            let y1 = corners.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
            let mut eyes = [f.left_eye.map(|(u, v)| to_ci(u, v)), f.right_eye.map(|(u, v)| to_ci(u, v))];
            if let [Some(a), Some(b)] = eyes {
                if a.x > b.x {
                    eyes = [Some(b), Some(a)];
                }
            }
            found.push(FaceData { bounds: Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, left_eye: eyes[0], right_eye: eyes[1], mouth: f.mouth.map(|(u, v)| to_ci(u, v)) });
        }
    }
    let cls = ci_class(m, "CIFaceFeature");
    let mut items = Vec::with_capacity(found.len());
    for d in found {
        let o = alloc_object(m, cls);
        m.objc.set_host(o, d);
        items.push(o);
    }
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    crate::foundation::util::release_all(m, &items);
    m.ret_u32(r);
}

fn detector_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

fn face(m: &Machine, f: Id) -> &FaceData {
    match m.objc.host::<FaceData>(f) {
        Some(d) => d,
        None => m.crash("CIFaceFeature method on an object that was not returned by -[CIDetector featuresInImage:]"),
    }
}

fn feature_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    face(m, this);
    let r = get_or_constant(m, "Face");
    m.ret_u32(r);
}

fn feature_bounds(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let b = face(m, this).bounds;
    m.ret_struct(dest, b);
}

fn ret_point(m: &mut Machine, dest: GuestPtr, p: Option<Point>) {
    m.ret_struct(dest, p.unwrap_or_default());
}

fn face_has_left_eye(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = face(m, this).left_eye.is_some();
    m.ret_bool(r);
}

fn face_left_eye(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = face(m, this).left_eye;
    ret_point(m, dest, p);
}

fn face_has_right_eye(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = face(m, this).right_eye.is_some();
    m.ret_bool(r);
}

fn face_right_eye(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = face(m, this).right_eye;
    ret_point(m, dest, p);
}

fn face_has_mouth(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = face(m, this).mouth.is_some();
    m.ret_bool(r);
}

fn face_mouth(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = face(m, this).mouth;
    ret_point(m, dest, p);
}

fn no(m: &mut Machine) {
    m.ret_bool(false);
}

fn zero(m: &mut Machine) {
    m.ret_i32(0);
}

fn zero_float(m: &mut Machine) {
    m.ret_f32(0.0);
}

fn feature_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

macro_rules! strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_cell(m, $v) })*
    };
}

strings! {
    s_input_image => "inputImage",
    s_output_image => "outputImage",
    s_input_radius => "inputRadius",
    s_input_scale => "inputScale",
    s_input_aspect => "inputAspectRatio",
    s_input_transform => "inputTransform",
    s_ctx_working_space => "working_color_space",
    s_ctx_output_space => "output_color_space",
    s_ctx_software => "software_renderer",
    s_image_color_space => "kCIImageColorSpace",
    s_detector_face => "CIDetectorTypeFace",
    s_detector_accuracy => "CIDetectorAccuracy",
    s_detector_low => "CIDetectorAccuracyLow",
    s_detector_high => "CIDetectorAccuracyHigh",
    s_detector_orientation => "CIDetectorImageOrientation",
    s_detector_tracking => "CIDetectorTracking",
    s_detector_min_size => "CIDetectorMinFeatureSize",
    s_feature_face => "Face",
    s_property_orientation => "Orientation",
}

fn int_cell(m: &mut Machine, v: i32) -> GuestPtr {
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, v as u32);
    c
}

fn k_format_argb8(m: &mut Machine) -> GuestPtr {
    int_cell(m, KCI_FORMAT_ARGB8)
}

fn k_format_bgra8(m: &mut Machine) -> GuestPtr {
    int_cell(m, KCI_FORMAT_BGRA8)
}

fn k_format_rgba8(m: &mut Machine) -> GuestPtr {
    int_cell(m, KCI_FORMAT_RGBA8)
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCIFormatARGB8", k_format_argb8),
    ("_kCIFormatBGRA8", k_format_bgra8),
    ("_kCIFormatRGBA8", k_format_rgba8),
    ("_kCIInputImageKey", s_input_image),
    ("_kCIOutputImageKey", s_output_image),
    ("_kCIInputRadiusKey", s_input_radius),
    ("_kCIInputScaleKey", s_input_scale),
    ("_kCIInputAspectRatioKey", s_input_aspect),
    ("_kCIInputTransformKey", s_input_transform),
    ("_kCIContextWorkingColorSpace", s_ctx_working_space),
    ("_kCIContextOutputColorSpace", s_ctx_output_space),
    ("_kCIContextUseSoftwareRenderer", s_ctx_software),
    ("_kCIImageColorSpace", s_image_color_space),
    ("_CIDetectorTypeFace", s_detector_face),
    ("_CIDetectorAccuracy", s_detector_accuracy),
    ("_CIDetectorAccuracyLow", s_detector_low),
    ("_CIDetectorAccuracyHigh", s_detector_high),
    ("_CIDetectorImageOrientation", s_detector_orientation),
    ("_CIDetectorTracking", s_detector_tracking),
    ("_CIDetectorMinFeatureSize", s_detector_min_size),
    ("_CIFeatureTypeFace", s_feature_face),
    ("_kCGImagePropertyOrientation", s_property_orientation),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "CIImage",
        superclass: Some("NSObject"),
        class_methods: &[
            ("imageWithCGImage:", image_with_cgimage),
            ("imageWithCGImage:options:", image_with_cgimage),
            ("imageWithCVPixelBuffer:", image_with_pixel_buffer),
            ("imageWithCVPixelBuffer:options:", image_with_pixel_buffer),
            ("emptyImage", empty_image),
        ],
        instance_methods: &[
            ("initWithCGImage:", init_with_cgimage),
            ("initWithCGImage:options:", init_with_cgimage),
            ("initWithCVPixelBuffer:", init_with_pixel_buffer),
            ("initWithCVPixelBuffer:options:", init_with_pixel_buffer),
            ("extent", image_extent),
            ("imageByCroppingToRect:", image_crop),
            ("imageByApplyingTransform:", image_apply_transform),
            ("imageByClampingToExtent", image_clamp),
            ("copyWithZone:", image_copy),
            ("dealloc", image_dealloc),
        ],
    },
    ClassTemplate {
        name: "CIContext",
        superclass: Some("NSObject"),
        class_methods: &[
            ("contextWithOptions:", context_with_options),
            ("contextWithEAGLContext:", context_with_eagl),
            ("contextWithEAGLContext:options:", context_with_eagl),
            ("contextWithCGContext:options:", context_with_cgcontext),
        ],
        instance_methods: &[
            ("init", context_init),
            ("createCGImage:fromRect:", context_create_cgimage),
            ("drawImage:inRect:fromRect:", context_draw_image),
            ("createCGImage:fromRect:format:colorSpace:", context_create_cgimage_format),
            ("render:toCVPixelBuffer:", context_render_to_pixel_buffer),
            ("render:toBitmap:rowBytes:bounds:format:colorSpace:", context_render_to_bitmap),
            ("dealloc", context_dealloc),
        ],
    },
    ClassTemplate {
        name: "CIFilter",
        superclass: Some("NSObject"),
        class_methods: &[("filterWithName:", filter_with_name), ("filterWithName:keysAndValues:", filter_with_name_keys_and_values)],
        instance_methods: &[
            ("setDefaults", filter_set_defaults),
            ("setValue:forKey:", filter_set_value),
            ("valueForKey:", filter_value_for_key),
            ("outputImage", filter_output_image),
            ("name", filter_name),
            ("inputKeys", filter_input_keys),
            ("outputKeys", filter_output_keys),
            ("dealloc", filter_dealloc),
        ],
    },
    ClassTemplate {
        name: "CIDetector",
        superclass: Some("NSObject"),
        class_methods: &[("detectorOfType:context:options:", detector_of_type)],
        instance_methods: &[("featuresInImage:", features_in_image), ("featuresInImage:options:", features_in_image), ("dealloc", detector_dealloc)],
    },
    ClassTemplate { name: "CIFeature", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("type", feature_type), ("bounds", feature_bounds)] },
    ClassTemplate {
        name: "CIFaceFeature",
        superclass: Some("CIFeature"),
        class_methods: &[],
        instance_methods: &[
            ("hasLeftEyePosition", face_has_left_eye),
            ("leftEyePosition", face_left_eye),
            ("hasRightEyePosition", face_has_right_eye),
            ("rightEyePosition", face_right_eye),
            ("hasMouthPosition", face_has_mouth),
            ("mouthPosition", face_mouth),
            ("hasTrackingID", no),
            ("trackingID", zero),
            ("hasTrackingFrameCount", no),
            ("trackingFrameCount", zero),
            ("hasFaceAngle", no),
            ("faceAngle", zero_float),
            ("hasSmile", no),
            ("leftEyeClosed", no),
            ("rightEyeClosed", no),
            ("dealloc", feature_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn checker(w: u32, h: u32) -> Node {
        bitmap_from_rows(w, h, |x, y| if (x + y) % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })
    }

    #[test]
    fn blur_preserves_flat_color_and_expands_extent() {
        let flat = bitmap_from_rows(8, 8, |_, _| [100, 150, 200, 255]);
        let blur = Node::Blur { sigma: 2.0, src: Box::new(Node::Clamp { src: Box::new(flat.clone()) }) };
        let px = render(&blur, IRect { x: 0, y: 0, w: 8, h: 8 });
        for p in px {
            assert!((p[0] - 100.0 / 255.0).abs() < 1e-3 && (p[3] - 1.0).abs() < 1e-4);
        }
        let e = extent(&Node::Blur { sigma: 2.0, src: Box::new(flat) });
        assert_eq!(e, Extent { x: -6.0, y: -6.0, w: 20.0, h: 20.0 });
    }

    #[test]
    fn lanczos_halves_size_and_averages() {
        let n = Node::Lanczos { sx: 0.5, sy: 0.5, src: Box::new(Node::Clamp { src: Box::new(checker(16, 16)) }) };
        let e = extent(&Node::Lanczos { sx: 0.5, sy: 0.5, src: Box::new(checker(16, 16)) });
        assert_eq!(e, Extent { x: 0.0, y: 0.0, w: 8.0, h: 8.0 });
        let px = render(&n, IRect { x: 2, y: 2, w: 4, h: 4 });
        for p in px {
            assert!((p[0] - 0.5).abs() < 0.05 && (p[2] - 0.5).abs() < 0.05, "{p:?}");
        }
    }

    #[test]
    fn bitmap_rows_are_flipped_to_bottom_up() {
        let n = bitmap_from_rows(1, 2, |_, y| if y == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 255] });
        let px = render(&n, IRect { x: 0, y: 0, w: 1, h: 2 });
        assert_eq!(px[0][1], 1.0);
        assert_eq!(px[1][0], 1.0);
        let back = to_straight_rgba(&px, 1, 2);
        assert_eq!(&back[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn translation_and_crop() {
        let n = Node::Crop { rect: Extent { x: 1.0, y: 1.0, w: 1.0, h: 1.0 }, src: Box::new(Node::Color([1.0; 4])) };
        let t = transform_node(n, Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 2.0, ty: 0.0 });
        assert_eq!(extent(&t), Extent { x: 3.0, y: 1.0, w: 1.0, h: 1.0 });
        let px = render(&t, IRect { x: 2, y: 1, w: 3, h: 1 });
        assert_eq!(px.iter().map(|p| p[3]).collect::<Vec<_>>(), vec![0.0, 1.0, 0.0]);
    }

    #[test]
    fn drawing_into_a_cgcontext_paints_the_chosen_part() {
        let mut b = crate::testbench::Bench::new();
        let node = bitmap_from_rows(2, 1, |x, _| if x == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
        let img = new_ci_image(&mut b.m, node);
        let cg = crate::frameworks::cg::new_bitmap_context(&mut b.m, 4, 4);
        let ctx = b.class_msg("CIContext", "contextWithCGContext:options:", &[cg, NIL]);
        let into = [0, 0, 4f32.to_bits(), 4f32.to_bits()];
        let from = [1f32.to_bits(), 0, 1f32.to_bits(), 1f32.to_bits()];
        let args: Vec<u32> = [img].into_iter().chain(into).chain(from).collect();
        b.msg(ctx, "drawImage:inRect:fromRect:", &args);
        let data = b.call_u32("_CGBitmapContextGetData", &[cg]);
        let px = b.read(data, 64);
        assert!(px.chunks(4).all(|p| p == [0, 0, 255, 255]), "{px:?}");
    }
}

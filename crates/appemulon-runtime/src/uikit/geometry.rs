use crate::abi::{ArgCursor, GuestArg};
use crate::{GuestStruct, Machine};
use appemulon_cpu::{GuestPtr, Memory};

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Insets {
    pub top: f32,
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Default for Affine {
    fn default() -> Self {
        Affine::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty)
    }

    pub fn concat(&self, o: &Affine) -> Affine {
        Affine {
            a: self.a * o.a + self.b * o.c,
            b: self.a * o.b + self.b * o.d,
            c: self.c * o.a + self.d * o.c,
            d: self.c * o.b + self.d * o.d,
            tx: self.tx * o.a + self.ty * o.c + o.tx,
            ty: self.tx * o.b + self.ty * o.d + o.ty,
        }
    }

    pub fn invert(&self) -> Option<Affine> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = 1.0 / det;
        Some(Affine {
            a: self.d * inv,
            b: -self.b * inv,
            c: -self.c * inv,
            d: self.a * inv,
            tx: (self.c * self.ty - self.d * self.tx) * inv,
            ty: (self.b * self.tx - self.a * self.ty) * inv,
        })
    }

    pub fn translate(tx: f32, ty: f32) -> Affine {
        Affine { tx, ty, ..Affine::IDENTITY }
    }

    pub fn scale(sx: f32, sy: f32) -> Affine {
        Affine { a: sx, d: sy, ..Affine::IDENTITY }
    }

    pub fn rotate(angle: f32) -> Affine {
        let (s, c) = angle.sin_cos();
        Affine { a: c, b: s, c: -s, d: c, tx: 0.0, ty: 0.0 }
    }

    pub fn is_identity(&self) -> bool {
        *self == Affine::IDENTITY
    }

    pub fn apply_rect(&self, r: Rect) -> Rect {
        let s = r.standardized();
        let pts = [(s.x, s.y), (s.x + s.w, s.y), (s.x, s.y + s.h), (s.x + s.w, s.y + s.h)].map(|(x, y)| self.apply(x, y));
        let minx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let maxx = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let miny = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        Rect::new(minx, miny, maxx - minx, maxy - miny)
    }
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn standardized(&self) -> Rect {
        let (x, w) = if self.w < 0.0 { (self.x + self.w, -self.w) } else { (self.x, self.w) };
        let (y, h) = if self.h < 0.0 { (self.y + self.h, -self.h) } else { (self.y, self.h) };
        Rect { x, y, w, h }
    }

    pub fn intersection(&self, o: &Rect) -> Option<Rect> {
        let (a, b) = (self.standardized(), o.standardized());
        let x0 = a.min_x().max(b.min_x());
        let y0 = a.min_y().max(b.min_y());
        let x1 = a.max_x().min(b.max_x());
        let y1 = a.max_y().min(b.max_y());
        (x1 >= x0 && y1 >= y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    pub fn contains(&self, p: Point) -> bool {
        let r = self.standardized();
        p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h
    }

    pub fn min_x(&self) -> f32 {
        self.standardized().x
    }
    pub fn min_y(&self) -> f32 {
        self.standardized().y
    }
    pub fn max_x(&self) -> f32 {
        let r = self.standardized();
        r.x + r.w
    }
    pub fn max_y(&self) -> f32 {
        let r = self.standardized();
        r.y + r.h
    }
}

macro_rules! guest_floats {
    ($t:ty, $n:expr, [$($f:ident),*]) => {
        impl GuestArg for $t {
            fn read(c: &mut ArgCursor, m: &Machine) -> Self {
                let mut v = <$t>::default();
                $(v.$f = f32::from_bits(c.word(m));)*
                v
            }
            fn words(&self) -> Vec<u32> {
                vec![$(self.$f.to_bits()),*]
            }
        }
        impl GuestStruct for $t {
            const SIZE: u32 = $n * 4;
            fn read(mem: &Memory, addr: GuestPtr) -> Self {
                let mut v = <$t>::default();
                let mut i = 0u32;
                $(v.$f = mem.read_f32(addr + i * 4); i += 1;)*
                let _ = i;
                v
            }
            fn write(self, mem: &mut Memory, addr: GuestPtr) {
                let mut i = 0u32;
                $(mem.write_f32(addr + i * 4, self.$f); i += 1;)*
                let _ = i;
            }
        }
    };
}

guest_floats!(Point, 2, [x, y]);
guest_floats!(Size, 2, [w, h]);
guest_floats!(Rect, 4, [x, y, w, h]);
guest_floats!(Insets, 4, [top, left, bottom, right]);
guest_floats!(Affine, 6, [a, b, c, d, tx, ty]);

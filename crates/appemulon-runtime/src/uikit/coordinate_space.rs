use super::geometry::{Point, Rect};
use super::layer_space::between;
use super::view::ViewData;
use super::{ext, ext_get};
use crate::objc::{self, alloc_object, msg, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const FIXED_SPACE_CLASS: &str = "_UIScreenFixedCoordinateSpace";

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct FixedSpace(Id);

fn main_screen(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "UIScreen");
    msg(m, cls, "mainScreen", &[])
}

fn space_layer(m: &Machine, space: Id) -> Option<Id> {
    if space == NIL {
        return None;
    }
    if let Some(d) = m.objc.host::<ViewData>(space) {
        return Some(d.layer);
    }
    if objc::is_kind_of(m, space, "UIView") {
        return None;
    }
    if objc::is_kind_of(m, space, "UIScreen") || objc::is_kind_of(m, space, FIXED_SPACE_CLASS) {
        return Some(NIL);
    }
    None
}

fn own_layer(m: &mut Machine, this: Id) -> Id {
    if m.objc.host::<ViewData>(this).is_none() && objc::is_kind_of(m, this, "UIView") {
        return msg(m, this, "layer", &[]);
    }
    space_layer(m, this).unwrap_or(NIL)
}

fn layer_for(m: &mut Machine, space: Id) -> Option<Id> {
    if space != NIL && m.objc.host::<ViewData>(space).is_none() && objc::is_kind_of(m, space, "UIView") {
        return Some(msg(m, space, "layer", &[]));
    }
    space_layer(m, space)
}

fn foreign_point(m: &mut Machine, space: Id, sel: &str, p: Point, screen: Id) -> Point {
    let s = objc::sel(m, sel);
    let tmp = m.heap.alloc(8);
    m.mem_mut().write_f32(tmp, 0.0);
    m.mem_mut().write_f32(tmp + 4, 0.0);
    objc::msg_send_stret(m, tmp, space, s, &[p.x.to_bits(), p.y.to_bits(), screen]);
    let r = Point { x: m.mem().read_f32(tmp), y: m.mem().read_f32(tmp + 4) };
    m.heap.free(tmp);
    r
}

fn foreign_rect(m: &mut Machine, space: Id, sel: &str, r: Rect, screen: Id) -> Rect {
    let s = objc::sel(m, sel);
    let tmp = m.heap.alloc(16);
    for i in 0..4 {
        m.mem_mut().write_f32(tmp + i * 4, 0.0);
    }
    objc::msg_send_stret(m, tmp, space, s, &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits(), screen]);
    let out = Rect::new(m.mem().read_f32(tmp), m.mem().read_f32(tmp + 4), m.mem().read_f32(tmp + 8), m.mem().read_f32(tmp + 12));
    m.heap.free(tmp);
    out
}

fn convert_point_to(m: &mut Machine) {
    let (dest, (this, _sel, p, to)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let mine = own_layer(m, this);
    let r = match layer_for(m, to) {
        Some(target) => {
            let (x, y) = between(m, mine, target).apply(p.x, p.y);
            Point { x, y }
        }
        None if to == NIL => p,
        None => {
            let (x, y) = between(m, mine, NIL).apply(p.x, p.y);
            let screen = main_screen(m);
            foreign_point(m, to, "convertPoint:fromCoordinateSpace:", Point { x, y }, screen)
        }
    };
    m.ret_struct(dest, r);
}

fn convert_point_from(m: &mut Machine) {
    let (dest, (this, _sel, p, from)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let mine = own_layer(m, this);
    let r = match layer_for(m, from) {
        Some(source) => {
            let (x, y) = between(m, source, mine).apply(p.x, p.y);
            Point { x, y }
        }
        None if from == NIL => p,
        None => {
            let screen = main_screen(m);
            let s = foreign_point(m, from, "convertPoint:toCoordinateSpace:", p, screen);
            let (x, y) = between(m, NIL, mine).apply(s.x, s.y);
            Point { x, y }
        }
    };
    m.ret_struct(dest, r);
}

fn convert_rect_to(m: &mut Machine) {
    let (dest, (this, _sel, r, to)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let mine = own_layer(m, this);
    let out = match layer_for(m, to) {
        Some(target) => between(m, mine, target).apply_rect(r),
        None if to == NIL => r,
        None => {
            let on_screen = between(m, mine, NIL).apply_rect(r);
            let screen = main_screen(m);
            foreign_rect(m, to, "convertRect:fromCoordinateSpace:", on_screen, screen)
        }
    };
    m.ret_struct(dest, out);
}

fn convert_rect_from(m: &mut Machine) {
    let (dest, (this, _sel, r, from)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let mine = own_layer(m, this);
    let out = match layer_for(m, from) {
        Some(source) => between(m, source, mine).apply_rect(r),
        None if from == NIL => r,
        None => {
            let screen = main_screen(m);
            let on_screen = foreign_rect(m, from, "convertRect:toCoordinateSpace:", r, screen);
            between(m, NIL, mine).apply_rect(on_screen)
        }
    };
    m.ret_struct(dest, out);
}

fn screen_coordinate_space(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn screen_fixed_space(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if ext_get::<FixedSpace>(m, this).map(|f| f.0).unwrap_or(NIL) == NIL {
        let cls = objc::class_named(m, FIXED_SPACE_CLASS);
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        ext::<FixedSpace>(m, this).0 = o;
    }
    let r = ext_get::<FixedSpace>(m, this).map(|f| f.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn screen_native_scale(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f32(super::screen_scale());
}

pub fn native_bounds() -> Rect {
    let b = super::screen_bounds();
    let s = super::screen_scale();
    Rect::new(0.0, 0.0, b.w * s, b.h * s)
}

fn screen_native_bounds(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    m.ret_struct(dest, native_bounds());
}

fn fixed_bounds(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    m.ret_struct(dest, super::screen_bounds());
}

const CONVERSIONS: &[(&str, crate::HostFn)] = &[
    ("convertPoint:toCoordinateSpace:", convert_point_to),
    ("convertPoint:fromCoordinateSpace:", convert_point_from),
    ("convertRect:toCoordinateSpace:", convert_rect_to),
    ("convertRect:fromCoordinateSpace:", convert_rect_from),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: FIXED_SPACE_CLASS,
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("bounds", fixed_bounds),
        ("convertPoint:toCoordinateSpace:", convert_point_to),
        ("convertPoint:fromCoordinateSpace:", convert_point_from),
        ("convertRect:toCoordinateSpace:", convert_rect_to),
        ("convertRect:fromCoordinateSpace:", convert_rect_from),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: CONVERSIONS },
    CategoryTemplate { class: "UIScreen", class_methods: &[], instance_methods: CONVERSIONS },
    CategoryTemplate {
        class: "UIScreen",
        class_methods: &[],
        instance_methods: &[
            ("coordinateSpace", screen_coordinate_space),
            ("fixedCoordinateSpace", screen_fixed_space),
            ("nativeScale", screen_native_scale),
            ("nativeBounds", screen_native_bounds),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn new_view(b: &mut Bench, r: Rect) -> Id {
        let v = b.class_msg("UIView", "alloc", &[]);
        b.msg(v, "initWithFrame:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()])
    }

    fn point(b: &mut Bench, recv: Id, sel: &str, p: Point, other: Id) -> Point {
        let s = objc::sel(&mut b.m, sel);
        let dest = b.alloc(8);
        objc::msg_send_stret(&mut b.m, dest, recv, s, &[p.x.to_bits(), p.y.to_bits(), other]);
        Point { x: b.m.mem().read_f32(dest), y: b.m.mem().read_f32(dest + 4) }
    }

    fn rect(b: &mut Bench, recv: Id, sel: &str, r: Rect, other: Id) -> Rect {
        let s = objc::sel(&mut b.m, sel);
        let dest = b.alloc(16);
        objc::msg_send_stret(&mut b.m, dest, recv, s, &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits(), other]);
        let mem = b.m.mem();
        Rect::new(mem.read_f32(dest), mem.read_f32(dest + 4), mem.read_f32(dest + 8), mem.read_f32(dest + 12))
    }

    #[test]
    fn views_convert_through_the_screen_space() {
        let mut b = Bench::new();
        let window = new_view(&mut b, Rect::new(0.0, 0.0, 320.0, 480.0));
        let root = new_view(&mut b, Rect::new(0.0, 0.0, 480.0, 320.0));
        b.msg(window, "addSubview:", &[root]);
        b.msg(root, "setCenter:", &[160f32.to_bits(), 240f32.to_bits()]);
        b.msg(root, "setTransform:", &[0, 1f32.to_bits(), (-1f32).to_bits(), 0, 0, 0]);
        let panel = new_view(&mut b, Rect::new(100.0, 50.0, 40.0, 20.0));
        b.msg(root, "addSubview:", &[panel]);
        let screen = b.class_msg("UIScreen", "mainScreen", &[]);
        let space = b.msg(screen, "coordinateSpace", &[]);
        assert_eq!(space, screen);
        let p = point(&mut b, panel, "convertPoint:toCoordinateSpace:", Point { x: 0.0, y: 0.0 }, space);
        assert_eq!(p, Point { x: 270.0, y: 100.0 });
        let back = point(&mut b, panel, "convertPoint:fromCoordinateSpace:", p, space);
        assert_eq!(back, Point { x: 0.0, y: 0.0 });
        let r = rect(&mut b, panel, "convertRect:toCoordinateSpace:", Rect::new(0.0, 0.0, 40.0, 20.0), space);
        assert_eq!(r, Rect::new(250.0, 100.0, 20.0, 40.0));
        let r = rect(&mut b, screen, "convertRect:fromCoordinateSpace:", Rect::new(0.0, 0.0, 40.0, 20.0), panel);
        assert_eq!(r, Rect::new(250.0, 100.0, 20.0, 40.0));
        let fixed = b.msg(screen, "fixedCoordinateSpace", &[]);
        assert_ne!(fixed, NIL);
        assert_eq!(b.msg(screen, "fixedCoordinateSpace", &[]), fixed);
        let f = rect(&mut b, fixed, "convertRect:fromCoordinateSpace:", Rect::new(1.0, 2.0, 3.0, 4.0), screen);
        assert_eq!(f, Rect::new(1.0, 2.0, 3.0, 4.0));
        let sibling = new_view(&mut b, Rect::new(10.0, 20.0, 5.0, 5.0));
        b.msg(window, "addSubview:", &[sibling]);
        let s = point(&mut b, panel, "convertPoint:toCoordinateSpace:", Point { x: 0.0, y: 0.0 }, sibling);
        assert_eq!(s, Point { x: 260.0, y: 80.0 });
    }
}

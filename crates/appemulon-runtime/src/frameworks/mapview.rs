use crate::abi::{ArgCursor, GuestArg};
use crate::objc::{self, msg, ClassTemplate, Id, Sel, NIL};
use crate::uikit::geometry::{Point, Rect};
use crate::uikit::{ext, ext_take};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::f64::consts::PI;

const METERS_PER_DEGREE: f64 = 111_319.490_793_273_57;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Region {
    lat: f64,
    lon: f64,
    span_lat: f64,
    span_lon: f64,
}

impl GuestArg for Region {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        Region { lat: f64::read(c, m), lon: f64::read(c, m), span_lat: f64::read(c, m), span_lon: f64::read(c, m) }
    }
    fn words(&self) -> Vec<u32> {
        [self.lat, self.lon, self.span_lat, self.span_lon].iter().flat_map(|v| v.words()).collect()
    }
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Coordinate {
    lat: f64,
    lon: f64,
}

impl GuestArg for Coordinate {
    fn read(c: &mut ArgCursor, m: &Machine) -> Self {
        Coordinate { lat: f64::read(c, m), lon: f64::read(c, m) }
    }
    fn words(&self) -> Vec<u32> {
        [self.lat, self.lon].iter().flat_map(|v| v.words()).collect()
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct MapData {
    ready: bool,
    delegate: Id,
    map_type: u32,
    region: Region,
    shows_user_location: bool,
    zoom_disabled: bool,
    scroll_disabled: bool,
    pitch_disabled: bool,
    rotate_disabled: bool,
    tracking_mode: u32,
    user_location: Id,
    annotations: Vec<Id>,
    selected: Vec<Id>,
    views: Vec<(Id, Id)>,
    reusable: Vec<Id>,
}

fn map(m: &mut Machine, v: Id) -> &mut MapData {
    let d = ext::<MapData>(m, v);
    if !d.ready {
        d.ready = true;
        d.region = Region { lat: 0.0, lon: 0.0, span_lat: 170.0, span_lon: 360.0 };
    }
    d
}

fn write_region(m: &mut Machine, dest: GuestPtr, r: Region) {
    let words = r.words();
    m.ret_words(dest, &words);
}

fn write_coordinate(m: &mut Machine, dest: GuestPtr, c: Coordinate) {
    let words = c.words();
    m.ret_words(dest, &words);
}

fn super_view(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn setup(m: &mut Machine, this: Id) {
    map(m, this);
    let color = crate::uikit::color::new_color(m, crate::uikit::color::ColorData { r: 0.933, g: 0.922, b: 0.882, a: 1.0 });
    msg(m, this, "setBackgroundColor:", &[color]);
    objc::release(m, color);
    msg(m, this, "setClipsToBounds:", &[1]);
    let cls = objc::class_named(m, "MKUserLocation");
    let loc = objc::alloc_object(m, cls);
    map(m, this).user_location = loc;
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = super_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    if r != NIL {
        setup(m, r);
    }
    m.ret_u32(r);
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, coder): (Id, Sel, Id) = m.args();
    let r = super_view(m, this, "initWithCoder:", &[coder]);
    if r != NIL {
        setup(m, r);
    }
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<MapData>(m, this) {
        let mut all = d.annotations.clone();
        all.extend(d.views.iter().map(|(_, v)| *v));
        all.extend(d.reusable.iter().copied());
        all.extend(d.selected.iter().copied());
        all.push(d.user_location);
        crate::foundation::util::release_all(m, &all);
    }
    super_view(m, this, "dealloc", &[]);
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = map(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    map(m, this).delegate = d;
}

fn map_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = map(m, this).map_type;
    m.ret_u32(r);
}

fn set_map_type(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, u32) = m.args();
    map(m, this).map_type = t;
}

fn aspect(m: &Machine, this: Id) -> f64 {
    let b = crate::uikit::view::bounds_of(m, this);
    if b.w > 0.0 && b.h > 0.0 { b.w as f64 / b.h as f64 } else { 1.0 }
}

fn mercator(lat: f64) -> f64 {
    let l = lat.clamp(-85.051_128_78, 85.051_128_78).to_radians();
    (PI / 4.0 + l / 2.0).tan().ln()
}

fn inverse_mercator(y: f64) -> f64 {
    (2.0 * y.exp().atan() - PI / 2.0).to_degrees()
}

fn fit(m: &Machine, this: Id, r: Region) -> Region {
    let lat = r.lat.clamp(-85.0, 85.0);
    let lon = if r.lon.is_finite() { ((r.lon + 180.0).rem_euclid(360.0)) - 180.0 } else { 0.0 };
    let mut span_lat = r.span_lat.abs().clamp(0.0001, 170.0);
    let mut span_lon = r.span_lon.abs().clamp(0.0001, 360.0);
    let top = mercator(lat + span_lat / 2.0);
    let bottom = mercator(lat - span_lat / 2.0);
    let height_rad = (top - bottom).max(1e-9);
    let width_rad = span_lon.to_radians();
    let a = aspect(m, this);
    if width_rad / height_rad < a {
        span_lon = (height_rad * a).to_degrees().min(360.0);
    } else {
        let want = width_rad / a;
        let center = mercator(lat);
        let t = inverse_mercator(center + want / 2.0);
        let b = inverse_mercator(center - want / 2.0);
        span_lat = (t - b).min(170.0);
    }
    Region { lat, lon, span_lat, span_lon }
}

fn region(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = map(m, this).region;
    write_region(m, dest, r);
}

fn notify(m: &mut Machine, this: Id, sel: &str, animated: bool) {
    let d = map(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, sel) {
        msg(m, d, sel, &[this, animated as u32]);
    }
}

fn apply_region(m: &mut Machine, this: Id, r: Region, animated: bool) {
    let fitted = fit(m, this, r);
    notify(m, this, "mapView:regionWillChangeAnimated:", animated);
    map(m, this).region = fitted;
    crate::uikit::view::set_needs_layout(m, this);
    notify(m, this, "mapView:regionDidChangeAnimated:", animated);
}

fn set_region(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Region) = m.args();
    apply_region(m, this, r, false);
}

fn set_region_animated(m: &mut Machine) {
    let (this, _sel, r, animated): (Id, Sel, Region, bool) = m.args();
    apply_region(m, this, r, animated);
}

fn region_that_fits(m: &mut Machine) {
    let (dest, (this, _sel, r)): (GuestPtr, (Id, Sel, Region)) = m.args_stret();
    let f = fit(m, this, r);
    write_region(m, dest, f);
}

fn center_coordinate(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = map(m, this).region;
    write_coordinate(m, dest, Coordinate { lat: r.lat, lon: r.lon });
}

fn set_center(m: &mut Machine, this: Id, c: Coordinate, animated: bool) {
    let r = map(m, this).region;
    apply_region(m, this, Region { lat: c.lat, lon: c.lon, ..r }, animated);
}

fn set_center_coordinate(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Coordinate) = m.args();
    set_center(m, this, c, false);
}

fn set_center_coordinate_animated(m: &mut Machine) {
    let (this, _sel, c, animated): (Id, Sel, Coordinate, bool) = m.args();
    set_center(m, this, c, animated);
}

fn to_point(m: &mut Machine, this: Id, c: Coordinate) -> Point {
    let r = map(m, this).region;
    let b = crate::uikit::view::bounds_of(m, this);
    let left = r.lon - r.span_lon / 2.0;
    let mut dx = c.lon - left;
    if dx < -180.0 {
        dx += 360.0;
    } else if dx > 360.0 {
        dx -= 360.0;
    }
    let x = dx / r.span_lon * b.w as f64;
    let top = mercator(r.lat + r.span_lat / 2.0);
    let bottom = mercator(r.lat - r.span_lat / 2.0);
    let y = (top - mercator(c.lat)) / (top - bottom).max(1e-12) * b.h as f64;
    Point { x: b.x + x as f32, y: b.y + y as f32 }
}

fn to_coordinate(m: &mut Machine, this: Id, p: Point) -> Coordinate {
    let r = map(m, this).region;
    let b = crate::uikit::view::bounds_of(m, this);
    let fx = if b.w > 0.0 { ((p.x - b.x) / b.w) as f64 } else { 0.5 };
    let fy = if b.h > 0.0 { ((p.y - b.y) / b.h) as f64 } else { 0.5 };
    let lon = r.lon - r.span_lon / 2.0 + fx * r.span_lon;
    let top = mercator(r.lat + r.span_lat / 2.0);
    let bottom = mercator(r.lat - r.span_lat / 2.0);
    let lat = inverse_mercator(top - fy * (top - bottom));
    Coordinate { lat, lon: ((lon + 180.0).rem_euclid(360.0)) - 180.0 }
}

fn convert_point_between(m: &mut Machine, p: Point, from: Id, to: Id) -> Point {
    if from == to {
        return p;
    }
    let tmp = m.heap.alloc(8);
    let s = objc::sel(m, "convertPoint:toView:");
    objc::msg_send_stret(m, tmp, from, s, &[p.x.to_bits(), p.y.to_bits(), to]);
    let r = Point { x: m.mem().read_f32(tmp), y: m.mem().read_f32(tmp + 4) };
    m.heap.free(tmp);
    r
}

fn convert_coordinate_to_point(m: &mut Machine) {
    let (dest, (this, _sel, c, view)): (GuestPtr, (Id, Sel, Coordinate, Id)) = m.args_stret();
    let p = to_point(m, this, c);
    let p = if view == this { p } else { convert_point_between(m, p, this, view) };
    m.ret_struct(dest, p);
}

fn convert_point_to_coordinate(m: &mut Machine) {
    let (dest, (this, _sel, p, view)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let local = if view == this || view == NIL { p } else { convert_point_between(m, p, view, this) };
    let c = to_coordinate(m, this, local);
    write_coordinate(m, dest, c);
}

macro_rules! flag {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = !map(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            map(m, this).$field = !v;
        }
    };
}

flag!(zoom_enabled, set_zoom_enabled, zoom_disabled);
flag!(scroll_enabled, set_scroll_enabled, scroll_disabled);
flag!(pitch_enabled, set_pitch_enabled, pitch_disabled);
flag!(rotate_enabled, set_rotate_enabled, rotate_disabled);

fn shows_user_location(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = map(m, this).shows_user_location;
    m.ret_bool(r);
}

fn set_shows_user_location(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    map(m, this).shows_user_location = v;
}

fn user_location(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = map(m, this).user_location;
    m.ret_u32(r);
}

fn user_location_visible(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn tracking_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = map(m, this).tracking_mode;
    m.ret_u32(r);
}

fn set_tracking_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    map(m, this).tracking_mode = v;
    if v != 0 {
        map(m, this).shows_user_location = true;
    }
}

fn set_tracking_mode_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, u32, bool) = m.args();
    map(m, this).tracking_mode = v;
    if v != 0 {
        map(m, this).shows_user_location = true;
    }
}

fn annotations(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = map(m, this).annotations.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn add(m: &mut Machine, this: Id, a: Id) {
    if a == NIL || map(m, this).annotations.contains(&a) {
        return;
    }
    objc::retain(m, a);
    map(m, this).annotations.push(a);
    crate::uikit::view::set_needs_layout(m, this);
}

fn remove(m: &mut Machine, this: Id, a: Id) {
    let d = map(m, this);
    let Some(i) = d.annotations.iter().position(|x| *x == a) else { return };
    d.annotations.remove(i);
    let was_selected = d.selected.iter().position(|x| *x == a).map(|i| d.selected.remove(i));
    let view = d.views.iter().position(|(x, _)| *x == a).map(|i| d.views.remove(i).1);
    if let Some(v) = view {
        crate::uikit::view::remove_from_superview(m, v);
        enqueue_reusable(m, this, v);
    }
    if let Some(s) = was_selected {
        objc::release(m, s);
    }
    objc::release(m, a);
}

fn enqueue_reusable(m: &mut Machine, this: Id, v: Id) {
    let rid = msg(m, v, "reuseIdentifier", &[]);
    if rid == NIL {
        objc::release(m, v);
        return;
    }
    msg(m, v, "prepareForReuse", &[]);
    map(m, this).reusable.push(v);
}

fn add_annotation(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    add(m, this, a);
}

fn add_annotations(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    for a in items {
        add(m, this, a);
    }
}

fn remove_annotation(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    remove(m, this, a);
}

fn remove_annotations(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    for a in items {
        remove(m, this, a);
    }
}

fn view_for_annotation(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let r = map(m, this).views.iter().find(|(x, _)| *x == a).map(|(_, v)| *v).unwrap_or(NIL);
    m.ret_u32(r);
}

fn dequeue(m: &mut Machine) {
    let (this, _sel, rid): (Id, Sel, Id) = m.args();
    let candidates = map(m, this).reusable.clone();
    for v in candidates {
        let vid = msg(m, v, "reuseIdentifier", &[]);
        if vid != NIL && rid != NIL && msg(m, vid, "isEqualToString:", &[rid]) & 0xff != 0 {
            map(m, this).reusable.retain(|x| *x != v);
            let r = objc::autorelease(m, v);
            m.ret_u32(r);
            return;
        }
    }
    m.ret_u32(NIL);
}

fn selected_annotations(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = map(m, this).selected.clone();
    let r = if items.is_empty() { NIL } else { crate::foundation::array::new_array_autoreleased(m, &items) };
    m.ret_u32(r);
}

fn select(m: &mut Machine, this: Id, a: Id, animated: bool) {
    if a == NIL || map(m, this).selected.contains(&a) {
        return;
    }
    let previous = map(m, this).selected.clone();
    for p in previous {
        deselect(m, this, p, animated);
    }
    objc::retain(m, a);
    map(m, this).selected.push(a);
    let view = map(m, this).views.iter().find(|(x, _)| *x == a).map(|(_, v)| *v);
    if let Some(v) = view {
        msg(m, v, "setSelected:animated:", &[1, animated as u32]);
        let d = map(m, this).delegate;
        if d != NIL && objc::responds_to(m, d, "mapView:didSelectAnnotationView:") {
            msg(m, d, "mapView:didSelectAnnotationView:", &[this, v]);
        }
    }
}

fn deselect(m: &mut Machine, this: Id, a: Id, animated: bool) {
    let d = map(m, this);
    let Some(i) = d.selected.iter().position(|x| *x == a) else { return };
    d.selected.remove(i);
    let view = d.views.iter().find(|(x, _)| *x == a).map(|(_, v)| *v);
    if let Some(v) = view {
        msg(m, v, "setSelected:animated:", &[0, animated as u32]);
        let d = map(m, this).delegate;
        if d != NIL && objc::responds_to(m, d, "mapView:didDeselectAnnotationView:") {
            msg(m, d, "mapView:didDeselectAnnotationView:", &[this, v]);
        }
    }
    objc::release(m, a);
}

fn set_selected_annotations(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    let previous = map(m, this).selected.clone();
    for p in previous {
        deselect(m, this, p, false);
    }
    if let Some(a) = items.first() {
        select(m, this, *a, false);
    }
}

fn select_annotation(m: &mut Machine) {
    let (this, _sel, a, animated): (Id, Sel, Id, bool) = m.args();
    select(m, this, a, animated);
}

fn deselect_annotation(m: &mut Machine) {
    let (this, _sel, a, animated): (Id, Sel, Id, bool) = m.args();
    deselect(m, this, a, animated);
}

fn annotation_coordinate(m: &mut Machine, a: Id) -> Coordinate {
    let tmp = m.heap.alloc(16);
    let s = objc::sel(m, "coordinate");
    objc::msg_send_stret(m, tmp, a, s, &[]);
    let c = Coordinate { lat: m.mem().read_f64(tmp), lon: m.mem().read_f64(tmp + 8) };
    m.heap.free(tmp);
    c
}

fn create_view(m: &mut Machine, this: Id, a: Id) -> Id {
    let d = map(m, this).delegate;
    let user = map(m, this).user_location == a;
    let mut v = NIL;
    if d != NIL && objc::responds_to(m, d, "mapView:viewForAnnotation:") {
        v = msg(m, d, "mapView:viewForAnnotation:", &[this, a]);
    }
    if v == NIL {
        if user {
            m.crash("MKMapView: the default user location annotation view is not implemented yet");
        }
        m.crash("MKMapView: the default MKPinAnnotationView for annotations without a delegate-provided view is not implemented yet");
    }
    objc::retain(m, v);
    msg(m, v, "setAnnotation:", &[a]);
    v
}

fn place(m: &mut Machine, this: Id, a: Id, v: Id) {
    let c = annotation_coordinate(m, a);
    let p = to_point(m, this, c);
    let off = msg_point(m, v, "centerOffset");
    let f = crate::uikit::view::frame_of(m, v);
    let nf = Rect::new(p.x + off.x - f.w / 2.0, p.y + off.y - f.h / 2.0, f.w, f.h);
    crate::uikit::view::set_frame(m, v, nf);
}

fn msg_point(m: &mut Machine, v: Id, sel: &str) -> Point {
    let tmp = m.heap.alloc(8);
    let s = objc::sel(m, sel);
    objc::msg_send_stret(m, tmp, v, s, &[]);
    let p = Point { x: m.mem().read_f32(tmp), y: m.mem().read_f32(tmp + 4) };
    m.heap.free(tmp);
    p
}

fn layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super_view(m, this, "layoutSubviews", &[]);
    if crate::uikit::view::window_of(m, this) == NIL {
        return;
    }
    let anns = map(m, this).annotations.clone();
    let mut added = Vec::new();
    for a in anns {
        if !map(m, this).annotations.contains(&a) {
            continue;
        }
        let existing = map(m, this).views.iter().find(|(x, _)| *x == a).map(|(_, v)| *v);
        let v = match existing {
            Some(v) => v,
            None => {
                let v = create_view(m, this, a);
                map(m, this).views.push((a, v));
                crate::uikit::view::add_subview(m, this, v);
                if map(m, this).selected.contains(&a) {
                    msg(m, v, "setSelected:animated:", &[1, 0]);
                }
                added.push(v);
                v
            }
        };
        place(m, this, a, v);
    }
    if !added.is_empty() {
        let d = map(m, this).delegate;
        if d != NIL && objc::responds_to(m, d, "mapView:didAddAnnotationViews:") {
            let arr = crate::foundation::array::new_array_autoreleased(m, &added);
            msg(m, d, "mapView:didAddAnnotationViews:", &[this, arr]);
        }
    }
}

fn set_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    super_view(m, this, "setFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    crate::uikit::view::set_needs_layout(m, this);
}

fn region_make_with_distance(m: &mut Machine) {
    let (dest, (c, lat_m, lon_m)): (GuestPtr, (Coordinate, f64, f64)) = m.args_stret();
    let span_lat = lat_m / METERS_PER_DEGREE;
    let cos = c.lat.to_radians().cos().abs().max(1e-12);
    let span_lon = lon_m / (METERS_PER_DEGREE * cos);
    write_region(m, dest, Region { lat: c.lat, lon: c.lon, span_lat, span_lon });
}

fn user_location_coordinate(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    write_coordinate(m, dest, Coordinate { lat: -180.0, lon: -180.0 });
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct UserLocationData {
    title: Id,
    subtitle: Id,
}

fn ul_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = m.objc.host::<UserLocationData>(this).map(|d| d.title).unwrap_or(NIL);
    let r = if t == NIL { crate::foundation::string::get_or_constant(m, "Current Location") } else { t };
    m.ret_u32(r);
}

fn ul_set_title(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    if m.objc.host::<UserLocationData>(this).is_none() {
        m.objc.set_host(this, UserLocationData::default());
    }
    let old = m.objc.host_mut::<UserLocationData>(this).map(|d| std::mem::replace(&mut d.title, t)).unwrap_or(NIL);
    objc::release(m, old);
}

fn ul_subtitle(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<UserLocationData>(this).map(|d| d.subtitle).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ul_set_subtitle(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    if m.objc.host::<UserLocationData>(this).is_none() {
        m.objc.set_host(this, UserLocationData::default());
    }
    let old = m.objc.host_mut::<UserLocationData>(this).map(|d| std::mem::replace(&mut d.subtitle, t)).unwrap_or(NIL);
    objc::release(m, old);
}

fn ul_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn ul_no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn ul_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<UserLocationData>(this) {
        let all = [d.title, d.subtitle];
        crate::foundation::util::release_all(m, &all);
    }
    objc::free_object(m, this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_MKCoordinateRegionMakeWithDistance", region_make_with_distance)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "MKMapView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", init_with_frame),
            ("initWithCoder:", init_with_coder),
            ("dealloc", dealloc),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("mapType", map_type),
            ("setMapType:", set_map_type),
            ("region", region),
            ("setRegion:", set_region),
            ("setRegion:animated:", set_region_animated),
            ("regionThatFits:", region_that_fits),
            ("centerCoordinate", center_coordinate),
            ("setCenterCoordinate:", set_center_coordinate),
            ("setCenterCoordinate:animated:", set_center_coordinate_animated),
            ("convertCoordinate:toPointToView:", convert_coordinate_to_point),
            ("convertPoint:toCoordinateFromView:", convert_point_to_coordinate),
            ("isZoomEnabled", zoom_enabled),
            ("setZoomEnabled:", set_zoom_enabled),
            ("isScrollEnabled", scroll_enabled),
            ("setScrollEnabled:", set_scroll_enabled),
            ("isPitchEnabled", pitch_enabled),
            ("setPitchEnabled:", set_pitch_enabled),
            ("isRotateEnabled", rotate_enabled),
            ("setRotateEnabled:", set_rotate_enabled),
            ("showsUserLocation", shows_user_location),
            ("setShowsUserLocation:", set_shows_user_location),
            ("userLocation", user_location),
            ("isUserLocationVisible", user_location_visible),
            ("userTrackingMode", tracking_mode),
            ("setUserTrackingMode:", set_tracking_mode),
            ("setUserTrackingMode:animated:", set_tracking_mode_animated),
            ("annotations", annotations),
            ("addAnnotation:", add_annotation),
            ("addAnnotations:", add_annotations),
            ("removeAnnotation:", remove_annotation),
            ("removeAnnotations:", remove_annotations),
            ("viewForAnnotation:", view_for_annotation),
            ("dequeueReusableAnnotationViewWithIdentifier:", dequeue),
            ("selectedAnnotations", selected_annotations),
            ("setSelectedAnnotations:", set_selected_annotations),
            ("selectAnnotation:animated:", select_annotation),
            ("deselectAnnotation:animated:", deselect_annotation),
            ("layoutSubviews", layout_subviews),
            ("setFrame:", set_frame),
        ],
    },
    ClassTemplate {
        name: "MKUserLocation",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("coordinate", user_location_coordinate),
            ("location", ul_nil),
            ("heading", ul_nil),
            ("isUpdating", ul_no),
            ("title", ul_title),
            ("setTitle:", ul_set_title),
            ("subtitle", ul_subtitle),
            ("setSubtitle:", ul_set_subtitle),
            ("dealloc", ul_dealloc),
        ],
    },
];

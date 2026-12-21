use super::geometry::{Affine, Point, Rect, Size};
use crate::objc::{self, alloc_object, free_object, isa, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;
use super::accessibility::Accessibility;
use super::ext;
use super::ext_get;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ViewData {
    pub bounds: Rect,
    pub center: Point,
    pub transform: Affine,
    pub superview: Id,
    pub subviews: Vec<Id>,
    pub layer: Id,
    pub hidden: bool,
    pub alpha: f32,
    pub opaque: bool,
    pub interaction: bool,
    pub multitouch: bool,
    pub background: Id,
    pub tag: i32,
    pub autoresizing: u32,
    pub autoresizes: bool,
    pub content_mode: i32,
    pub controller: Id,
    pub clips: bool,
    pub needs_layout: bool,
    pub needs_display: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct LayerData {
    pub view: Id,
    pub contents_scale: f32,
    pub drawable_properties: Id,
    pub opaque: bool,
    pub contents: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ControllerData {
    pub view: Id,
    pub nib_name: Id,
    pub title: Id,
    #[serde(default)]
    pub nib_bundle: Id,
    #[serde(default)]
    pub nib_view_pending: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ScreenData;

pub fn view_data(m: &Machine, v: Id) -> Option<&ViewData> {
    m.objc.host::<ViewData>(v)
}

fn view_mut(m: &mut Machine, v: Id) -> &mut ViewData {
    if m.objc.host::<ViewData>(v).is_none() {
        if !objc::is_kind_of(m, v, "UIView") {
            m.crash(&format!("UIView method on {v:#x}, which is not a UIView"));
        }
        init_view(m, v, Rect::new(0.0, 0.0, 0.0, 0.0));
    }
    m.objc.host_mut::<ViewData>(v).expect("view")
}

pub fn frame_of(m: &Machine, v: Id) -> Rect {
    match view_data(m, v) {
        Some(d) => {
            let w = d.bounds.w;
            let h = d.bounds.h;
            if d.transform.is_identity() {
                Rect::new(d.center.x - w / 2.0, d.center.y - h / 2.0, w, h)
            } else {
                let pts = [
                    (-w / 2.0, -h / 2.0),
                    (w / 2.0, -h / 2.0),
                    (-w / 2.0, h / 2.0),
                    (w / 2.0, h / 2.0),
                ];
                let mut minx = f32::MAX;
                let mut miny = f32::MAX;
                let mut maxx = f32::MIN;
                let mut maxy = f32::MIN;
                for (x, y) in pts {
                    let (tx, ty) = d.transform.apply(x, y);
                    minx = minx.min(tx);
                    maxx = maxx.max(tx);
                    miny = miny.min(ty);
                    maxy = maxy.max(ty);
                }
                Rect::new(d.center.x + minx, d.center.y + miny, maxx - minx, maxy - miny)
            }
        }
        None => Rect::default(),
    }
}

pub fn bounds_of(m: &Machine, v: Id) -> Rect {
    view_data(m, v).map(|d| d.bounds).unwrap_or_default()
}

pub fn set_geometry(m: &mut Machine, v: Id, bounds: Rect, center: Point, transform: Affine) {
    let old = bounds_of(m, v);
    {
        let d = view_mut(m, v);
        d.bounds = bounds;
        d.center = center;
        d.transform = transform;
        d.needs_layout = true;
    }
    if old.w != bounds.w || old.h != bounds.h {
        super::layout::bounds_changed(m, v);
        resize_subviews(m, v, old);
    }
}

fn untransformed_frame(t: &Affine, f: Rect, current: (f32, f32)) -> (Point, f32, f32) {
    let center = Point { x: f.x + f.w / 2.0 - t.tx, y: f.y + f.h / 2.0 - t.ty };
    let (a, b, c, d) = (t.a.abs(), t.b.abs(), t.c.abs(), t.d.abs());
    let det = a * d - b * c;
    if det.abs() < 1e-6 {
        return (center, current.0, current.1);
    }
    let w = (d * f.w - c * f.h) / det;
    let h = (a * f.h - b * f.w) / det;
    (center, w.max(0.0), h.max(0.0))
}

pub fn set_frame(m: &mut Machine, v: Id, f: Rect) {
    let old = bounds_of(m, v);
    let t = view_data(m, v).map(|d| d.transform).unwrap_or_default();
    let (center, w, h) = if t.is_identity() { (Point { x: f.x + f.w / 2.0, y: f.y + f.h / 2.0 }, f.w, f.h) } else { untransformed_frame(&t, f, (old.w, old.h)) };
    super::animation::record(m, v, super::animation::Value::Center(center));
    super::animation::record(m, v, super::animation::Value::Size(w, h));
    let d = view_mut(m, v);
    d.center = center;
    d.bounds.w = w;
    d.bounds.h = h;
    if old.w != w || old.h != h {
        d.needs_layout = true;
        super::layout::bounds_changed(m, v);
        resize_subviews(m, v, old);
    }
}

fn resize_subviews(m: &mut Machine, v: Id, old: Rect) {
    let (subs, autores, new) = match view_data(m, v) {
        Some(d) => (d.subviews.clone(), d.autoresizes, d.bounds),
        None => return,
    };
    if !autores {
        return;
    }
    let dw = new.w - old.w;
    let dh = new.h - old.h;
    for s in subs {
        let mask = view_data(m, s).map(|d| d.autoresizing).unwrap_or(0);
        if mask == 0 {
            continue;
        }
        let mut f = frame_of(m, s);
        let (fl, fw, fr) = (mask & 1 != 0, mask & 2 != 0, mask & 4 != 0);
        let (ft, fh, fb) = (mask & 8 != 0, mask & 16 != 0, mask & 32 != 0);
        let distribute = |flex: [bool; 3], sizes: [f32; 3], delta: f32| -> [f32; 3] {
            let total: f32 = flex.iter().zip(sizes.iter()).filter(|(f, _)| **f).map(|(_, s)| s.max(0.0)).sum();
            let count = flex.iter().filter(|f| **f).count() as f32;
            let mut out = [0.0; 3];
            for i in 0..3 {
                if flex[i] {
                    out[i] = if total > 0.0 { delta * sizes[i].max(0.0) / total } else { delta / count };
                }
            }
            out
        };
        let h = distribute([fl, fw, fr], [f.x, f.w, old.w - f.x - f.w], dw);
        let vv = distribute([ft, fh, fb], [f.y, f.h, old.h - f.y - f.h], dh);
        f.x += h[0];
        f.w += h[1];
        f.y += vv[0];
        f.h += vv[1];
        set_frame(m, s, f);
    }
}

pub fn layer_class_for(m: &mut Machine, cls: Class) -> Class {
    let r = msg(m, cls, "layerClass", &[]);
    if r == NIL {
        objc::class_named(m, "CALayer")
    } else {
        r
    }
}

pub fn init_view(m: &mut Machine, this: Id, frame: Rect) {
    let early = m.objc.host::<ViewData>(this).map(|d| (d.layer, d.multitouch, d.interaction));
    if objc::is_kind_of(m, this, "UIWindow") && !m.fw.uikit.all_windows.contains(&this) {
        m.fw.uikit.all_windows.push(this);
    }
    let cls = isa(m, this);
    let lc = layer_class_for(m, cls);
    let layer = alloc_object(m, lc);
    m.objc.set_host(layer, LayerData { view: this, contents_scale: 1.0, drawable_properties: NIL, opaque: false, contents: NIL });
    m.objc.set_host(
        this,
        ViewData {
            bounds: Rect::new(0.0, 0.0, frame.w, frame.h),
            center: Point { x: frame.x + frame.w / 2.0, y: frame.y + frame.h / 2.0 },
            transform: Affine::IDENTITY,
            superview: NIL,
            subviews: Vec::new(),
            layer,
            hidden: false,
            alpha: 1.0,
            opaque: true,
            interaction: true,
            multitouch: false,
            background: NIL,
            tag: 0,
            autoresizing: 0,
            autoresizes: true,
            content_mode: 0,
            controller: NIL,
            clips: false,
            needs_layout: true,
            needs_display: true,
        },
    );
    if let Some((old_layer, multitouch, interaction)) = early {
        let d = view_mut(m, this);
        d.multitouch = multitouch;
        d.interaction = interaction;
        objc::release(m, old_layer);
    }
}

fn view_layer_class(m: &mut Machine) {
    let c = objc::class_named(m, "CALayer");
    m.ret_u32(c);
}

fn view_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "initWithFrame:", &[0, 0, 0, 0]);
    m.ret_u32(r);
}

fn view_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    init_view(m, this, f);
    m.ret_u32(this);
}

fn view_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((subs, layer, bg)) = view_data(m, this).map(|d| (d.subviews.clone(), d.layer, d.background)) {
        for s in subs {
            if let Some(sd) = m.objc.host_mut::<ViewData>(s) {
                sd.superview = NIL;
            }
            objc::release(m, s);
        }
        objc::release(m, layer);
        objc::release(m, bg);
    }
    m.fw.uikit.all_windows.retain(|w| *w != this);
    crate::uikit::compositor::forget_view(m, this);
    super::view::forget(m, this);
    super::layout::forget(m, this);
    super::layout_guide::forget_view(m, this);
    super::animation::forget_view(m, this);
    super::gesture::view_forget(m, this);
    super::view::view_forget(m, this);
    super::controls::button_forget(m, this);
    super::tint::forget(m, this);
    super::ext_forget(m, this);
    free_object(m, this);
}

fn view_frame(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let f = frame_of(m, this);
    m.ret_struct(dest, f);
}

fn view_set_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    set_frame(m, this, f);
}

fn view_bounds(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let b = bounds_of(m, this);
    m.ret_struct(dest, b);
}

fn view_set_bounds(m: &mut Machine) {
    let (this, _sel, b): (Id, Sel, Rect) = m.args();
    super::animation::record(m, this, super::animation::Value::Size(b.w, b.h));
    let old = bounds_of(m, this);
    view_mut(m, this).bounds = b;
    if old.w != b.w || old.h != b.h {
        view_mut(m, this).needs_layout = true;
        super::layout::bounds_changed(m, this);
        resize_subviews(m, this, old);
    }
}

fn view_center(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let c = view_data(m, this).map(|d| d.center).unwrap_or_default();
    m.ret_struct(dest, c);
}

fn view_set_center(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    super::animation::record(m, this, super::animation::Value::Center(p));
    view_mut(m, this).center = p;
}

fn view_transform(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let t = view_data(m, this).map(|d| d.transform).unwrap_or_default();
    m.ret_struct(dest, t);
}

fn view_set_transform(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Affine) = m.args();
    super::animation::record(m, this, super::animation::Value::Transform(t));
    view_mut(m, this).transform = t;
}

pub fn add_subview(m: &mut Machine, this: Id, sub: Id) {
    if sub == NIL || sub == this {
        return;
    }
    objc::retain(m, sub);
    remove_from_superview(m, sub);
    view_mut(m, sub).superview = this;
    view_mut(m, sub).needs_layout = true;
    view_mut(m, this).subviews.push(sub);
    view_mut(m, this).needs_layout = true;
    let win = window_of(m, this);
    if win != NIL {
        super::appearance::apply_to_tree(m, sub);
        msg(m, sub, "didMoveToWindow", &[]);
    }
    msg(m, this, "didAddSubview:", &[sub]);
    msg(m, sub, "didMoveToSuperview", &[]);
}

pub fn remove_from_superview(m: &mut Machine, v: Id) {
    let sup = view_data(m, v).map(|d| d.superview).unwrap_or(NIL);
    if sup == NIL {
        return;
    }
    msg(m, sup, "willRemoveSubview:", &[v]);
    if let Some(sd) = m.objc.host_mut::<ViewData>(sup) {
        sd.subviews.retain(|x| *x != v);
    }
    view_mut(m, v).superview = NIL;
    objc::release(m, v);
}

fn view_add_subview(m: &mut Machine) {
    let (this, _sel, sub): (Id, Sel, Id) = m.args();
    add_subview(m, this, sub);
}

fn view_insert_subview_at(m: &mut Machine) {
    let (this, _sel, sub, idx): (Id, Sel, Id, u32) = m.args();
    add_subview(m, this, sub);
    let d = view_mut(m, this);
    if let Some(p) = d.subviews.iter().position(|x| *x == sub) {
        d.subviews.remove(p);
        let i = (idx as usize).min(d.subviews.len());
        d.subviews.insert(i, sub);
    }
}

fn layer_convert_time(m: &mut Machine) {
    let (_this, _sel, t, _other): (Id, Sel, f64, Id) = m.args();
    m.ret_f64(t);
}

fn view_bring_to_front(m: &mut Machine) {
    let (this, _sel, sub): (Id, Sel, Id) = m.args();
    let d = view_mut(m, this);
    if let Some(p) = d.subviews.iter().position(|x| *x == sub) {
        d.subviews.remove(p);
        d.subviews.push(sub);
    }
}

fn view_exchange_subviews(m: &mut Machine) {
    let (this, _sel, a, b): (Id, Sel, u32, u32) = m.args();
    let d = view_mut(m, this);
    let n = d.subviews.len();
    if a as usize >= n || b as usize >= n {
        let msg = format!("-[UIView exchangeSubviewAtIndex:withSubviewAtIndex:]: index {} beyond bounds [0 .. {}]", a.max(b), n.saturating_sub(1));
        objc::raise_exception(m, "NSRangeException", &msg);
    }
    d.subviews.swap(a as usize, b as usize);
    set_needs_display(m, this);
}

fn view_send_to_back(m: &mut Machine) {
    let (this, _sel, sub): (Id, Sel, Id) = m.args();
    let d = view_mut(m, this);
    if let Some(p) = d.subviews.iter().position(|x| *x == sub) {
        d.subviews.remove(p);
        d.subviews.insert(0, sub);
    }
}

fn view_remove_from_superview(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    remove_from_superview(m, this);
}

fn view_superview(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.superview).unwrap_or(NIL);
    m.ret_u32(r);
}

fn view_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let subs = view_data(m, this).map(|d| d.subviews.clone()).unwrap_or_default();
    let r = crate::foundation::array::new_array_autoreleased(m, &subs);
    m.ret_u32(r);
}

pub fn window_of(m: &Machine, mut v: Id) -> Id {
    let win_cls = objc::class_named(m, "UIWindow");
    while v != NIL {
        if m.objc.is_subclass(isa(m, v), win_cls) {
            return v;
        }
        v = view_data(m, v).map(|d| d.superview).unwrap_or(NIL);
    }
    NIL
}

fn view_window(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = window_of(m, this);
    m.ret_u32(r);
}

fn view_layer(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.layer).unwrap_or(NIL);
    m.ret_u32(r);
}

macro_rules! view_bool_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = view_data(m, this).map(|d| d.$field).unwrap_or(false);
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            view_mut(m, this).$field = v;
        }
    };
}

view_bool_prop!(view_is_hidden, view_set_hidden, hidden);
view_bool_prop!(view_is_opaque, view_set_opaque, opaque);
view_bool_prop!(view_interaction, view_set_interaction, interaction);
view_bool_prop!(view_multitouch, view_set_multitouch, multitouch);
view_bool_prop!(view_autoresizes, view_set_autoresizes, autoresizes);
view_bool_prop!(view_clips, view_set_clips, clips);

fn view_alpha(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.alpha).unwrap_or(1.0);
    m.ret_f32(r);
}

fn view_set_alpha(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, f32) = m.args();
    super::animation::record(m, this, super::animation::Value::Alpha(a));
    view_mut(m, this).alpha = a;
}

fn view_background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.background).unwrap_or(NIL);
    m.ret_u32(r);
}

fn view_set_background(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::animation::record_color(m, this, c);
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut view_mut(m, this).background, c);
    objc::release(m, old);
}

fn view_tag(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.tag).unwrap_or(0);
    m.ret_i32(r);
}

fn view_set_tag(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, i32) = m.args();
    view_mut(m, this).tag = t;
}

fn view_with_tag(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, i32) = m.args();
    fn find(m: &Machine, v: Id, t: i32) -> Id {
        let Some(d) = view_data(m, v) else {
            return NIL;
        };
        if d.tag == t {
            return v;
        }
        for s in d.subviews.clone() {
            let r = find(m, s, t);
            if r != NIL {
                return r;
            }
        }
        NIL
    }
    let r = find(m, this, t);
    m.ret_u32(r);
}

fn view_set_autoresizing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    view_mut(m, this).autoresizing = v;
}

fn view_autoresizing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.autoresizing).unwrap_or(0);
    m.ret_u32(r);
}

fn view_set_content_mode(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    view_mut(m, this).content_mode = v;
}

fn view_content_mode(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_data(m, this).map(|d| d.content_mode).unwrap_or(0);
    m.ret_i32(r);
}

fn view_content_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let layer = view_data(m, this).map(|d| d.layer).unwrap_or(NIL);
    let r = m.objc.host::<LayerData>(layer).map(|l| l.contents_scale).unwrap_or(1.0);
    m.ret_f32(r);
}

fn view_set_content_scale(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, f32) = m.args();
    let layer = view_data(m, this).map(|d| d.layer).unwrap_or(NIL);
    if let Some(l) = m.objc.host_mut::<LayerData>(layer) {
        l.contents_scale = s;
    }
}

pub fn to_window(m: &Machine, mut v: Id, mut p: Point) -> Point {
    while v != NIL {
        let Some(d) = view_data(m, v) else {
            break;
        };
        let lx = p.x - d.bounds.x - d.bounds.w / 2.0;
        let ly = p.y - d.bounds.y - d.bounds.h / 2.0;
        let (tx, ty) = d.transform.apply(lx, ly);
        p = Point { x: d.center.x + tx, y: d.center.y + ty };
        if d.superview == NIL {
            break;
        }
        v = d.superview;
        if let Some(st) = sublayer_affine_of_view(m, v) {
            let (x, y) = st.apply(p.x, p.y);
            p = Point { x, y };
        }
    }
    p
}

fn sublayer_affine_of_view(m: &Machine, v: Id) -> Option<Affine> {
    let layer = view_data(m, v)?.layer;
    super::layer::sublayer_affine_of(m, layer)
}

fn from_sublayer_space(m: &Machine, v: Id, p: Point) -> Point {
    match sublayer_affine_of_view(m, v).and_then(|a| a.invert()) {
        Some(inv) => {
            let (x, y) = inv.apply(p.x, p.y);
            Point { x, y }
        }
        None => p,
    }
}

pub fn from_window(m: &Machine, v: Id, p: Point) -> Point {
    let mut chain = Vec::new();
    let mut c = v;
    while c != NIL {
        chain.push(c);
        c = view_data(m, c).map(|d| d.superview).unwrap_or(NIL);
    }
    let mut p = p;
    let win_cls = objc::class_named(m, "UIWindow");
    for c in chain.into_iter().rev() {
        let Some(d) = view_data(m, c) else {
            continue;
        };
        p = from_sublayer_space(m, d.superview, p);
        if d.superview == NIL && m.objc.is_subclass(isa(m, c), win_cls) && d.center.x == d.bounds.w / 2.0 && d.center.y == d.bounds.h / 2.0 && d.transform.is_identity() {
            p = Point { x: p.x + d.bounds.x, y: p.y + d.bounds.y };
            continue;
        }
        let inv = d.transform.invert().unwrap_or(Affine::IDENTITY);
        let (lx, ly) = inv.apply(p.x - d.center.x, p.y - d.center.y);
        p = Point { x: lx + d.bounds.x + d.bounds.w / 2.0, y: ly + d.bounds.y + d.bounds.h / 2.0 };
    }
    p
}

fn view_convert_point_from(m: &mut Machine) {
    let (dest, (this, _sel, p, from)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let w = if from == NIL { p } else { to_window(m, from, p) };
    let r = from_window(m, this, w);
    m.ret_struct(dest, r);
}

fn view_convert_point_to(m: &mut Machine) {
    let (dest, (this, _sel, p, to)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    let w = to_window(m, this, p);
    let r = if to == NIL { w } else { from_window(m, to, w) };
    m.ret_struct(dest, r);
}

fn view_convert_rect_to(m: &mut Machine) {
    let (dest, (this, _sel, r, to)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let a = to_window(m, this, Point { x: r.x, y: r.y });
    let b = to_window(m, this, Point { x: r.x + r.w, y: r.y + r.h });
    let (a, b) = if to == NIL { (a, b) } else { (from_window(m, to, a), from_window(m, to, b)) };
    let out = Rect::new(a.x.min(b.x), a.y.min(b.y), (b.x - a.x).abs(), (b.y - a.y).abs());
    m.ret_struct(dest, out);
}

fn view_point_inside(m: &mut Machine) {
    let (this, _sel, p, _event): (Id, Sel, Point, Id) = m.args();
    let b = bounds_of(m, this);
    m.ret_bool(b.contains(p));
}

pub fn hit_test(m: &mut Machine, v: Id, p: Point, event: Id) -> Id {
    let Some((hidden, alpha, interaction, subs)) = view_data(m, v).map(|d| (d.hidden, d.alpha, d.interaction, d.subviews.clone())) else {
        return NIL;
    };
    if hidden || alpha < 0.01 || !interaction {
        return NIL;
    }
    if msg(m, v, "pointInside:withEvent:", &[p.x.to_bits(), p.y.to_bits(), event]) & 0xff == 0 {
        return NIL;
    }
    let inner = from_sublayer_space(m, v, p);
    for s in subs.iter().rev() {
        let Some(sd) = view_data(m, *s) else {
            continue;
        };
        let inv = sd.transform.invert().unwrap_or(Affine::IDENTITY);
        let (lx, ly) = inv.apply(inner.x - sd.center.x, inner.y - sd.center.y);
        let sp = Point { x: lx + sd.bounds.x + sd.bounds.w / 2.0, y: ly + sd.bounds.y + sd.bounds.h / 2.0 };
        let r = msg(m, *s, "hitTest:withEvent:", &[sp.x.to_bits(), sp.y.to_bits(), event]);
        if r != NIL {
            return r;
        }
    }
    v
}

fn view_hit_test(m: &mut Machine) {
    let (this, _sel, p, event): (Id, Sel, Point, Id) = m.args();
    let r = hit_test(m, this, p, event);
    m.ret_u32(r);
}

fn view_size_that_fits(m: &mut Machine) {
    let (dest, (this, _sel, _size)): (GuestPtr, (Id, Sel, Size)) = m.args_stret();
    let b = bounds_of(m, this);
    m.ret_struct(dest, Size { w: b.w, h: b.h });
}

fn view_size_to_fit(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = bounds_of(m, this);
    let size_ptr = m.heap.alloc(8);
    let s = objc::sel(m, "sizeThatFits:");
    objc::msg_send_stret(m, size_ptr, this, s, &[b.w.to_bits(), b.h.to_bits()]);
    let w = m.mem().read_f32(size_ptr);
    let h = m.mem().read_f32(size_ptr + 4);
    m.heap.free(size_ptr);
    let f = frame_of(m, this);
    set_frame(m, this, Rect::new(f.x, f.y, w, h));
}

fn noop(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn noop1(m: &mut Machine) {
    let (_this, _sel, _a): (Id, Sel, u32) = m.args();
}

fn view_layout_if_needed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    layout_tree(m, this);
}

pub fn set_needs_layout(m: &mut Machine, v: Id) {
    if m.objc.host::<ViewData>(v).is_some() {
        view_mut(m, v).needs_layout = true;
    }
}

fn view_set_needs_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    view_mut(m, this).needs_layout = true;
}

pub fn layout_tree(m: &mut Machine, v: Id) {
    let Some(needs) = m.objc.host::<ViewData>(v).map(|d| d.needs_layout) else {
        return;
    };
    if needs {
        view_mut(m, v).needs_layout = false;
        if super::view::take_needs_constraints(m, v) {
            msg(m, v, "updateConstraints", &[]);
        }
        super::layout::apply(m, v);
        let vc = view_data(m, v).map(|d| d.controller).unwrap_or(NIL);
        if vc != NIL {
            msg(m, vc, "viewWillLayoutSubviews", &[]);
        }
        msg(m, v, "layoutSubviews", &[]);
        if vc != NIL {
            msg(m, vc, "viewDidLayoutSubviews", &[]);
        }
        if let Some(d) = m.objc.host_mut::<ViewData>(v) {
            d.needs_layout = false;
        }
    }
    let subs = view_data(m, v).map(|d| d.subviews.clone()).unwrap_or_default();
    for s in subs {
        layout_tree(m, s);
    }
}

fn view_next_responder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match view_data(m, this) {
        Some(d) if d.controller != NIL => d.controller,
        Some(d) if d.superview != NIL => d.superview,
        Some(_) => {
            let win_cls = objc::class_named(m, "UIWindow");
            if m.objc.is_subclass(isa(m, this), win_cls) {
                m.fw.uikit.application
            } else {
                NIL
            }
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn class_begin_animations(m: &mut Machine) {
    let (_cls, _sel, id, ctx): (Class, Sel, Id, GuestPtr) = m.args();
    let id = objc::retain(m, id);
    m.fw.uikit.animation_stack.push(super::Animation { id, duration: 0.2, delegate: NIL, did_stop: 0, will_start: 0, context: ctx, delay: 0.0, curve: 0, repeat: 1.0, autoreverse: false, from_current: false, keyframe: None });
}

fn class_commit_animations(m: &mut Machine) {
    let Some(a) = m.fw.uikit.animation_stack.pop() else {
        return;
    };
    if a.delegate != NIL && a.will_start != 0 && { let n = objc::sel_name(m, a.will_start); objc::responds_to(m, a.delegate, &n) } {
        objc::msg_send(m, a.delegate, a.will_start, &[a.id, a.context]);
    }
    if a.delegate != NIL && a.did_stop != 0 {
        let finished = crate::foundation::number::new_number_autoreleased(m, crate::foundation::number::NumberData::Bool(true));
        let anim_id = a.id;
        let total = a.delay + if a.repeat > 1.0 { a.duration * a.repeat as f64 } else { a.duration } * if a.autoreverse { 2.0 } else { 1.0 };
        super::schedule_animation_stop(m, a.delegate, a.did_stop, anim_id, finished, a.context, total);
    }
    objc::release(m, a.id);
}

fn class_set_animation_duration(m: &mut Machine) {
    let (_cls, _sel, d): (Class, Sel, f64) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.duration = d;
    }
}

fn class_set_animation_delegate(m: &mut Machine) {
    let (_cls, _sel, d): (Class, Sel, Id) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.delegate = d;
    }
}

fn class_set_animation_did_stop(m: &mut Machine) {
    let (_cls, _sel, s): (Class, Sel, Sel) = m.args();
    if let Some(a) = m.fw.uikit.animation_stack.last_mut() {
        a.did_stop = s;
    }
}

fn class_noop1(m: &mut Machine) {
    let (_cls, _sel, _a): (Class, Sel, u32) = m.args();
}

fn responder_next(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn responder_forward(m: &mut Machine) {
    let (this, s, touches, event): (Id, Sel, Id, Id) = m.args();
    let next = msg(m, this, "nextResponder", &[]);
    if next != NIL {
        objc::msg_send(m, next, s, &[touches, event]);
    }
}

fn responder_become(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.fw.uikit.first_responder == this {
        m.ret_bool(true);
        return;
    }
    if msg(m, this, "canBecomeFirstResponder", &[]) & 0xff == 0 {
        m.ret_bool(false);
        return;
    }
    let cur = m.fw.uikit.first_responder;
    if cur != NIL && msg(m, cur, "resignFirstResponder", &[]) & 0xff == 0 {
        m.ret_bool(false);
        return;
    }
    m.fw.uikit.first_responder = this;
    m.ret_bool(true);
}

fn responder_resign(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.fw.uikit.first_responder == this {
        m.fw.uikit.first_responder = NIL;
    }
    m.ret_bool(true);
}

fn responder_is_first(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.first_responder == this;
    m.ret_bool(r);
}

fn responder_bool_yes(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn responder_bool_no(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn window_make_key_and_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let shown = m.fw.uikit.windows.contains(&this);
    if !shown {
        objc::retain(m, this);
        m.fw.uikit.windows.push(this);
    }
    m.fw.uikit.key_window = this;
    view_mut(m, this).hidden = false;
    let vc = m.fw.uikit.root_controllers.get(&this).copied().unwrap_or(NIL);
    if vc == NIL {
        return;
    }
    let v = super::controller::loaded_view(m, vc);
    if v != NIL && view_data(m, v).map(|d| d.superview) == Some(this) {
        if shown {
            return;
        }
        super::controller::appear(m, vc, true, false);
        super::controller::appear(m, vc, false, false);
        let now = super::controller::loaded_view(m, vc);
        if now != v && now != NIL && view_data(m, now).map(|d| d.superview) != Some(this) {
            if view_data(m, v).map(|d| d.superview) == Some(this) {
                remove_from_superview(m, v);
            }
            super::controller::fit_to_window(m, vc, this);
            add_subview(m, this, now);
            m.fw.uikit.root_views.insert(this, now);
        }
        return;
    }
    let old = m.fw.uikit.root_views.get(&this).copied().unwrap_or(NIL);
    if old != NIL && old != v && view_data(m, old).map(|d| d.superview) == Some(this) {
        remove_from_superview(m, old);
    }
    super::controller::install_root(m, this, vc);
}

fn window_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    init_view(m, this, f);
    if super::linked_sdk_major(m) < 4 && !m.fw.uikit.windows.contains(&this) {
        objc::retain(m, this);
        m.fw.uikit.windows.push(this);
    }
    m.ret_u32(this);
}

fn window_make_key(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.key_window = this;
}

fn window_resign_key(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.fw.uikit.key_window == this {
        m.fw.uikit.key_window = NIL;
    }
}

fn window_root_vc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.root_controllers.get(&this).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn window_set_root_vc(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    let vc = objc::retain(m, vc);
    if let Some(old) = m.fw.uikit.root_controllers.insert(this, vc) {
        let ov = m.objc.host::<ControllerData>(old).map(|c| c.view).unwrap_or(NIL);
        if ov != NIL {
            remove_from_superview(m, ov);
        }
        objc::release(m, old);
    }
    if vc == NIL {
        return;
    }
    if m.fw.uikit.windows.contains(&this) {
        super::controller::install_root(m, this, vc);
    } else {
        super::controller::attach_root(m, this, vc);
    }
}

fn window_add_subview(m: &mut Machine) {
    let (this, _sel, sub): (Id, Sel, Id) = m.args();
    let vc = view_data(m, sub).map(|d| d.controller).unwrap_or(NIL);
    let first = vc != NIL && !m.fw.uikit.root_controllers.contains_key(&this) && !m.fw.uikit.rotating_windows.contains_key(&this);
    if first {
        m.fw.uikit.rotating_windows.insert(this, vc);
        let o = m.fw.uikit.status_bar_orientation;
        if !super::orientation::adopt_supported(m, vc, this) {
            if o == 1 {
                if super::controller::keeps_nib_frame(m, vc) {
                    super::controller::fit_to_window(m, vc, this);
                }
            } else if super::controller::supports(m, vc, o) {
                if super::device::os_at_least(m, 8) {
                    super::controller::fit_to_window(m, vc, this);
                } else {
                    super::orientation::rotate_controller(m, vc, this, 1, o);
                }
            }
        }
        super::controller::appear(m, vc, true, false);
    }
    add_subview(m, this, sub);
    if first {
        super::controller::appear(m, vc, false, false);
    }
}

fn window_send_event(m: &mut Machine) {
    let (_this, _sel, event): (Id, Sel, Id) = m.args();
    super::touch::dispatch_event(m, event);
}

fn vc_init_with_nib(m: &mut Machine) {
    let (this, _sel, nib, bundle): (Id, Sel, Id, Id) = m.args();
    let nib = objc::retain(m, nib);
    let bundle = objc::retain(m, bundle);
    m.objc.set_host(this, ControllerData { view: NIL, nib_name: nib, title: NIL, nib_bundle: bundle, nib_view_pending: false });
    m.ret_u32(this);
}

fn vc_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    m.ret_u32(r);
}

fn vc_data(m: &mut Machine, this: Id) -> &mut ControllerData {
    if m.objc.host::<ControllerData>(this).is_none() {
        m.objc.set_host(this, ControllerData { view: NIL, nib_name: NIL, title: NIL, nib_bundle: NIL, nib_view_pending: false });
    }
    m.objc.host_mut::<ControllerData>(this).expect("controller")
}

fn vc_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if vc_data(m, this).view == NIL {
        msg(m, this, "loadView", &[]);
        if vc_data(m, this).view == NIL {
            m.crash("-[UIViewController loadView] did not set a view");
        }
        msg(m, this, "viewDidLoad", &[]);
    } else if std::mem::take(&mut vc_data(m, this).nib_view_pending) {
        msg(m, this, "viewDidLoad", &[]);
    }
    let r = vc_data(m, this).view;
    m.ret_u32(r);
}

fn vc_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let nib = vc_data(m, this).nib_name;
    let name = if nib != NIL { Some(crate::foundation::string::to_rust(m, nib)) } else { super::nib::controller_nib_name(m, this) };
    if let Some(n) = name {
        let dir = super::storyboard::nib_dir_of(m, this).unwrap_or_default();
        let bundle = vc_data(m, this).nib_bundle;
        let externals = super::storyboard::view_externals(m, this);
        if !super::nib::load_into_owner_from(m, bundle, &n, &dir, this, externals) {
            let reason = format!("Could not load NIB in bundle with name '{n}'");
            objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
        }
        super::controller::remember_nib_frame(m, this);
        return;
    }
    let b = super::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
    set_vc_view(m, this, v);
    objc::release(m, v);
}

fn screen_display_link(m: &mut Machine) {
    let (_this, _sel, target, action): (Id, Sel, Id, Sel) = m.args();
    let r = msg_class(m, "CADisplayLink", "displayLinkWithTarget:selector:", &[target, action]);
    m.ret_u32(r);
}

pub fn set_vc_view(m: &mut Machine, this: Id, v: Id) {
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut vc_data(m, this).view, v);
    if old != NIL {
        if let Some(d) = m.objc.host_mut::<ViewData>(old) {
            d.controller = NIL;
        }
        objc::release(m, old);
    }
    if v != NIL {
        view_mut(m, v).controller = this;
    }
}

fn vc_set_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_vc_view(m, this, v);
}

fn vc_is_view_loaded(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = vc_data(m, this).view != NIL;
    m.ret_bool(r);
}

fn vc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((v, n, t)) = m.objc.host::<ControllerData>(this).map(|c| (c.view, c.nib_name, c.title)) {
        if v != NIL {
            if let Some(d) = m.objc.host_mut::<ViewData>(v) {
                d.controller = NIL;
            }
        }
        objc::release(m, v);
        objc::release(m, n);
        objc::release(m, t);
    }
    super::controller::release_links(m, this);
    super::appearance::forget_controller(m, this);
    super::storyboard::forget_controller(m, this);
    super::controller::controller_forget(m, this);
    super::ext_forget(m, this);
    free_object(m, this);
}

fn vc_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = vc_data(m, this).title;
    m.ret_u32(r);
}

fn vc_set_title(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = msg(m, t, "copy", &[]);
    let old = std::mem::replace(&mut vc_data(m, this).title, t);
    objc::release(m, old);
    super::controller::title_changed(m, this, t);
}

fn screen_main(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.uikit.main_screen == NIL {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.objc.set_host(o, ScreenData);
        m.fw.uikit.main_screen = o;
    }
    let r = m.fw.uikit.main_screen;
    m.ret_u32(r);
}

fn window_screen(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let cls = crate::objc::class_named(m, "UIScreen");
    let s = msg(m, cls, "mainScreen", &[]);
    m.ret_u32(s);
}

fn screen_screens(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let s = msg(m, cls, "mainScreen", &[]);
    let r = crate::foundation::array::new_array_autoreleased(m, &[s]);
    m.ret_u32(r);
}

fn screen_bounds(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    m.ret_struct(dest, super::screen_bounds());
}

fn screen_application_frame(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let b = super::screen_bounds();
    let hidden = m.fw.uikit.status_bar_hidden;
    let f = if hidden { b } else { Rect::new(0.0, 20.0, b.w, b.h - 20.0) };
    m.ret_struct(dest, f);
}

fn screen_scale(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f32(super::screen_scale());
}

fn layer_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.objc.host::<LayerData>(this).is_none() {
        m.objc.set_host(this, LayerData { view: NIL, contents_scale: 1.0, drawable_properties: NIL, opaque: false, contents: NIL });
    }
    m.ret_u32(this);
}

fn layer_data(m: &mut Machine, this: Id) -> &mut LayerData {
    if m.objc.host::<LayerData>(this).is_none() {
        m.objc.set_host(this, LayerData { view: NIL, contents_scale: 1.0, drawable_properties: NIL, opaque: false, contents: NIL });
    }
    m.objc.host_mut::<LayerData>(this).expect("layer")
}

fn layer_set_opaque(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, bool) = m.args();
    layer_data(m, this).opaque = o;
}

fn layer_is_opaque(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layer_data(m, this).opaque;
    m.ret_bool(r);
}

fn layer_contents_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layer_data(m, this).contents_scale;
    m.ret_f32(r);
}

fn layer_set_contents_scale(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, f32) = m.args();
    layer_data(m, this).contents_scale = s;
}

fn layer_set_drawable_properties(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    let d = msg(m, d, "copy", &[]);
    let old = std::mem::replace(&mut layer_data(m, this).drawable_properties, d);
    objc::release(m, old);
}

fn layer_drawable_properties(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layer_data(m, this).drawable_properties;
    m.ret_u32(r);
}

fn layer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((d, c)) = m.objc.host::<LayerData>(this).map(|l| (l.drawable_properties, l.contents)) {
        objc::release(m, d);
        objc::release(m, c);
    }
    super::layer::release_geom(m, this);
    super::layer_space::release_extras(m, this);
    crate::uikit::compositor::forget_layer(m, this);
    free_object(m, this);
}

pub fn set_layer_contents(m: &mut Machine, layer: Id, c: Id) {
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut layer_data(m, layer).contents, c);
    if old != c {
        crate::uikit::compositor::contents_replaced(m, layer);
    }
    objc::release(m, old);
}

fn layer_contents(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layer_data(m, this).contents;
    m.ret_u32(r);
}

fn layer_set_contents(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    set_layer_contents(m, this, c);
}

fn layer_set_needs_display(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = layer_data(m, this).view;
    if let Some(d) = m.objc.host_mut::<ViewData>(v) {
        d.needs_display = true;
    } else if v == NIL {
        crate::uikit::compositor::invalidate_layer(m, this);
    }
}

pub fn set_needs_display(m: &mut Machine, v: Id) {
    if let Some(d) = m.objc.host_mut::<ViewData>(v) {
        d.needs_display = true;
    }
}

fn view_set_needs_display(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    set_needs_display(m, this);
}

fn view_set_needs_display_in_rect(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    set_needs_display(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIResponder",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("nextResponder", responder_next),
            ("touchesBegan:withEvent:", responder_forward),
            ("touchesMoved:withEvent:", responder_forward),
            ("touchesEnded:withEvent:", responder_forward),
            ("touchesCancelled:withEvent:", responder_forward),
            ("canBecomeFirstResponder", responder_bool_no),
            ("canResignFirstResponder", responder_bool_yes),
            ("becomeFirstResponder", responder_become),
            ("resignFirstResponder", responder_resign),
            ("isFirstResponder", responder_is_first),
        ],
    },
    ClassTemplate {
        name: "UIView",
        superclass: Some("UIResponder"),
        class_methods: &[
            ("layerClass", view_layer_class),
            ("beginAnimations:context:", class_begin_animations),
            ("commitAnimations", class_commit_animations),
            ("setAnimationDuration:", class_set_animation_duration),
            ("setAnimationDelegate:", class_set_animation_delegate),
            ("setAnimationDidStopSelector:", class_set_animation_did_stop),
            ("setAnimationTransition:forView:cache:", class_noop1),
        ],
        instance_methods: &[
            ("init", view_init),
            ("initWithFrame:", view_init_with_frame),
            ("initWithCoder:", super::nib::view_init_with_coder),
            ("dealloc", view_dealloc),
            ("frame", view_frame),
            ("setFrame:", view_set_frame),
            ("bounds", view_bounds),
            ("setBounds:", view_set_bounds),
            ("center", view_center),
            ("setCenter:", view_set_center),
            ("transform", view_transform),
            ("setTransform:", view_set_transform),
            ("addSubview:", view_add_subview),
            ("insertSubview:atIndex:", view_insert_subview_at),
            ("bringSubviewToFront:", view_bring_to_front),
            ("exchangeSubviewAtIndex:withSubviewAtIndex:", view_exchange_subviews),
            ("sendSubviewToBack:", view_send_to_back),
            ("removeFromSuperview", view_remove_from_superview),
            ("superview", view_superview),
            ("subviews", view_subviews),
            ("window", view_window),
            ("layer", view_layer),
            ("isHidden", view_is_hidden),
            ("setHidden:", view_set_hidden),
            ("isOpaque", view_is_opaque),
            ("setOpaque:", view_set_opaque),
            ("isUserInteractionEnabled", view_interaction),
            ("setUserInteractionEnabled:", view_set_interaction),
            ("isMultipleTouchEnabled", view_multitouch),
            ("setMultipleTouchEnabled:", view_set_multitouch),
            ("autoresizesSubviews", view_autoresizes),
            ("setAutoresizesSubviews:", view_set_autoresizes),
            ("clipsToBounds", view_clips),
            ("setClipsToBounds:", view_set_clips),
            ("alpha", view_alpha),
            ("setAlpha:", view_set_alpha),
            ("backgroundColor", view_background),
            ("setBackgroundColor:", view_set_background),
            ("tag", view_tag),
            ("setTag:", view_set_tag),
            ("viewWithTag:", view_with_tag),
            ("autoresizingMask", view_autoresizing),
            ("setAutoresizingMask:", view_set_autoresizing),
            ("contentMode", view_content_mode),
            ("setContentMode:", view_set_content_mode),
            ("contentScaleFactor", view_content_scale),
            ("setContentScaleFactor:", view_set_content_scale),
            ("convertPoint:fromView:", view_convert_point_from),
            ("convertPoint:toView:", view_convert_point_to),
            ("convertRect:toView:", view_convert_rect_to),
            ("pointInside:withEvent:", view_point_inside),
            ("hitTest:withEvent:", view_hit_test),
            ("sizeThatFits:", view_size_that_fits),
            ("sizeToFit", view_size_to_fit),
            ("setNeedsDisplay", view_set_needs_display),
            ("setNeedsDisplayInRect:", view_set_needs_display_in_rect),
            ("setNeedsLayout", view_set_needs_layout),
            ("layoutSubviews", noop),
            ("layoutIfNeeded", view_layout_if_needed),
            ("didMoveToWindow", noop),
            ("didMoveToSuperview", noop),
            ("didAddSubview:", noop1),
            ("willRemoveSubview:", noop1),
            ("drawRect:", noop1),
            ("nextResponder", view_next_responder),
        ],
    },
    ClassTemplate {
        name: "UIWindow",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", window_init_with_frame),
            ("initWithCoder:", super::nib::window_init_with_coder),
            ("makeKeyAndVisible", window_make_key_and_visible),
            ("makeKeyWindow", window_make_key),
            ("resignKeyWindow", window_resign_key),
            ("screen", window_screen),
            ("rootViewController", window_root_vc),
            ("setRootViewController:", window_set_root_vc),
            ("sendEvent:", window_send_event),
            ("addSubview:", window_add_subview),
        ],
    },
    ClassTemplate {
        name: "UIViewController",
        superclass: Some("UIResponder"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCoder:", super::nib::vc_init_with_coder),
            ("init", vc_init),
            ("initWithNibName:bundle:", vc_init_with_nib),
            ("view", vc_view),
            ("loadView", vc_load_view),
            ("setView:", vc_set_view),
            ("isViewLoaded", vc_is_view_loaded),
            ("viewDidLoad", noop),
            ("viewDidUnload", noop),
            ("viewWillLayoutSubviews", noop),
            ("viewDidLayoutSubviews", noop),
            ("viewWillAppear:", noop1),
            ("viewDidAppear:", noop1),
            ("viewWillDisappear:", noop1),
            ("viewDidDisappear:", noop1),
            ("didReceiveMemoryWarning", noop),
            ("title", vc_title),
            ("setTitle:", vc_set_title),
            ("dealloc", vc_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIScreen",
        superclass: Some("NSObject"),
        class_methods: &[("mainScreen", screen_main), ("screens", screen_screens)],
        instance_methods: &[
            ("bounds", screen_bounds),
            ("applicationFrame", screen_application_frame),
            ("displayLinkWithTarget:selector:", screen_display_link),
            ("scale", screen_scale),
        ],
    },
    ClassTemplate {
        name: "CALayer",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", layer_init),
            ("convertTime:fromLayer:", layer_convert_time),
            ("convertTime:toLayer:", layer_convert_time),
            ("bounds", super::layer::bounds),
            ("frame", super::layer::frame),
            ("isOpaque", layer_is_opaque),
            ("setOpaque:", layer_set_opaque),
            ("contentsScale", layer_contents_scale),
            ("setContentsScale:", layer_set_contents_scale),
            ("delegate", super::layer::delegate),
            ("contents", layer_contents),
            ("setContents:", layer_set_contents),
            ("setNeedsDisplay", layer_set_needs_display),
            ("dealloc", layer_dealloc),
        ],
    },
    ClassTemplate {
        name: "CAEAGLLayer",
        superclass: Some("CALayer"),
        class_methods: &[],
        instance_methods: &[
            ("setDrawableProperties:", layer_set_drawable_properties),
            ("drawableProperties", layer_drawable_properties),
        ],
    },
];

pub fn dump_tree(m: &mut Machine) {
    let windows = m.fw.uikit.windows.clone();
    for w in windows {
        dump_view(m, w, 0);
    }
}

fn dump_view(m: &mut Machine, v: Id, depth: usize) {
    let Some(d) = m.objc.host::<ViewData>(v) else { return };
    let (b, c, hidden, alpha, bg, subs, interaction) = (d.bounds, d.center, d.hidden, d.alpha, d.background, d.subviews.clone(), d.interaction);
    let cls = objc::isa(m, v);
    let name = m.objc.class_name(cls).to_string();
    let color = m.objc.host::<super::color::ColorData>(bg).map(|c| format!(" bg=({:.2},{:.2},{:.2},{:.2})", c.r, c.g, c.b, c.a)).unwrap_or_default();
    let line = format!("[views] {}{name} {v:#x} center=({:.0},{:.0}) size=({:.0}x{:.0}){}{}{}
", "  ".repeat(depth), c.x, c.y, b.w, b.h, if hidden { " hidden" } else if !interaction { " no-touch" } else { "" }, if alpha < 1.0 { format!(" alpha={alpha:.2}") } else { String::new() }, color);
    crate::libc::write_stderr(line.as_bytes());
    for s in subs {
        dump_view(m, s, depth + 1);
    }
}

fn subview_index(m: &mut Machine, parent: Id, sibling: Id) -> Option<u32> {
    let subs = msg(m, parent, "subviews", &[]);
    let items = crate::foundation::array::items_of(m, subs);
    items.iter().position(|x| *x == sibling).map(|i| i as u32)
}

fn insert_above(m: &mut Machine) {
    let (this, _sel, view, sibling): (Id, Sel, Id, Id) = m.args();
    if view == sibling {
        return;
    }
    if view != NIL && objc::msg(m, view, "superview", &[]) == this {
        objc::retain(m, view);
        msg(m, view, "removeFromSuperview", &[]);
        insert_relative(m, this, view, sibling, 1);
        objc::release(m, view);
    } else {
        insert_relative(m, this, view, sibling, 1);
    }
}

fn insert_below(m: &mut Machine) {
    let (this, _sel, view, sibling): (Id, Sel, Id, Id) = m.args();
    if view == sibling {
        return;
    }
    if view != NIL && objc::msg(m, view, "superview", &[]) == this {
        objc::retain(m, view);
        msg(m, view, "removeFromSuperview", &[]);
        insert_relative(m, this, view, sibling, 0);
        objc::release(m, view);
    } else {
        insert_relative(m, this, view, sibling, 0);
    }
}

fn insert_relative(m: &mut Machine, this: Id, view: Id, sibling: Id, offset: u32) {
    match subview_index(m, this, sibling) {
        Some(i) => {
            msg(m, this, "insertSubview:atIndex:", &[view, i + offset]);
        }
        None => {
            msg(m, this, "addSubview:", &[view]);
        }
    }
}

pub fn view_forget(m: &mut Machine, v: Id) {
    if let Some(a) = super::ext_take::<Accessibility>(m, v) {
        objc::release(m, a.label);
        objc::release(m, a.hint);
        objc::release(m, a.value);
    }
}

fn convert_rect_from(m: &mut Machine) {
    let (dest, (this, _sel, r, from)): (GuestPtr, (Id, Sel, super::geometry::Rect, Id)) = m.args_stret();
    let conv = |m: &mut Machine, x: f32, y: f32| -> (f32, f32) {
        let sel = objc::sel(m, "convertPoint:fromView:");
        let tmp = m.heap.alloc(8);
        objc::msg_send_stret(m, tmp, this, sel, &[x.to_bits(), y.to_bits(), from]);
        let p = (m.mem().read_f32(tmp), m.mem().read_f32(tmp + 4));
        m.heap.free(tmp);
        p
    };
    let a = conv(m, r.x, r.y);
    let b = conv(m, r.x + r.w, r.y + r.h);
    let out = super::geometry::Rect::new(a.0.min(b.0), a.1.min(b.1), (b.0 - a.0).abs(), (b.1 - a.1).abs());
    m.ret_struct(dest, out);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIView",
        class_methods: &[],
        instance_methods: &[
            ("insertSubview:aboveSubview:", insert_above),
            ("insertSubview:belowSubview:", insert_below),
        ],
    },
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: &[("convertRect:fromView:", convert_rect_from)] },
    CategoryTemplate {
    class: "UIView",
    class_methods: &[],
    instance_methods: &[
        ("clearsContextBeforeDrawing", clears),
        ("setClearsContextBeforeDrawing:", set_clears),
        ("isExclusiveTouch", exclusive),
        ("setExclusiveTouch:", set_exclusive),
        ("accessibilityIdentifier", accessibility_id),
        ("setAccessibilityIdentifier:", set_accessibility_id),
        ("translatesAutoresizingMaskIntoConstraints", translates),
        ("setTranslatesAutoresizingMaskIntoConstraints:", set_translates),
        ("setNeedsUpdateConstraints", set_needs_update_constraints),
        ("updateConstraints", update_constraints),
        ("invalidateIntrinsicContentSize", invalidate_intrinsic),
        ("convertRect:toWindow:", convert_rect_to_window),
    ],
},
    CategoryTemplate {
    class: "UIWindow",
    class_methods: &[],
    instance_methods: &[
        ("convertRect:fromWindow:", convert_rect_from_window),
        ("convertPoint:toWindow:", convert_point_to_window),
        ("convertPoint:fromWindow:", convert_point_from_window),
    ],
},
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: &[("isDescendantOfView:", view_is_descendant)] },
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: &[("contentStretch", view_content_stretch), ("setContentStretch:", view_set_content_stretch)] },
];

pub const FULL_STRETCH: Rect = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

#[derive(serde::Serialize, serde::Deserialize)]
struct ContentStretch(Rect);

impl Default for ContentStretch {
    fn default() -> Self {
        ContentStretch(FULL_STRETCH)
    }
}

pub fn content_stretch(m: &Machine, v: Id) -> Rect {
    ext_get::<ContentStretch>(m, v).map(|c| c.0).unwrap_or(FULL_STRETCH)
}

fn view_content_stretch(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = content_stretch(m, this);
    m.ret_struct(dest, r);
}

fn view_set_content_stretch(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let unit = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    let x = unit(r.x);
    let y = unit(r.y);
    let clamped = Rect::new(x, y, unit(r.w).min(1.0 - x), unit(r.h).min(1.0 - y));
    ext::<ContentStretch>(m, this).0 = clamped;
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ViewExtras {
    clears: bool,
    exclusive: bool,
    accessibility_id: Id,
    translates: bool,
    pub needs_constraints: bool,
}

impl Default for ViewExtras {
    fn default() -> Self {
        ViewExtras { clears: true, exclusive: false, accessibility_id: NIL, translates: true, needs_constraints: false }
    }
}

fn extras(m: &mut Machine, v: Id) -> &mut ViewExtras {
    ext::<ViewExtras>(m, v)
}

fn clears(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.clears).unwrap_or(true);
    m.ret_bool(r);
}

fn set_clears(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    extras(m, this).clears = v & 0xff != 0;
}

fn exclusive(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.exclusive).unwrap_or(false);
    m.ret_bool(r);
}

fn set_exclusive(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    extras(m, this).exclusive = v & 0xff != 0;
}

fn accessibility_id(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.accessibility_id).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_accessibility_id(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut extras(m, this).accessibility_id, v);
    objc::release(m, old);
}

fn translates(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ViewExtras>(m, this).map(|e| e.translates).unwrap_or(true);
    m.ret_bool(r);
}

fn set_translates(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    set_translates_mask(m, this, v & 0xff != 0);
}

pub fn translates_mask(m: &Machine, v: Id) -> bool {
    ext_get::<ViewExtras>(m, v).map(|e| e.translates).unwrap_or(true)
}

pub fn set_translates_mask(m: &mut Machine, v: Id, on: bool) {
    extras(m, v).translates = on;
    super::layout::invalidate(m, v);
}

pub fn needs_constraints(m: &Machine, v: Id) -> bool {
    ext_get::<ViewExtras>(m, v).is_some_and(|e| e.needs_constraints)
}

fn set_needs_update_constraints(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    extras(m, this).needs_constraints = true;
    super::view::set_needs_layout(m, this);
}

fn update_constraints(_m: &mut Machine) {}

fn invalidate_intrinsic(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    super::view::set_needs_layout(m, this);
}

pub fn forget(m: &mut Machine, v: Id) {
    if let Some(e) = super::ext_take::<ViewExtras>(m, v) {
        objc::release(m, e.accessibility_id);
    }
}

pub fn take_needs_constraints(m: &mut Machine, v: Id) -> bool {
    match super::ext_get_mut::<ViewExtras>(m, v) {
        Some(e) if e.needs_constraints => {
            e.needs_constraints = false;
            true
        }
        _ => false,
    }
}

fn convert_rect_to_window(m: &mut Machine) {
    let (dest, (this, _sel, r, win)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    let sel = objc::sel(m, "convertRect:toView:");
    let imp = m.objc.lookup_imp(objc::isa(m, this), sel).unwrap_or(0);
    objc::call_imp(m, imp, &[dest, this, sel, r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits(), win]);
}

fn forward_stret(m: &mut Machine, dest: GuestPtr, this: Id, sel: &str, args: &[u32]) {
    let sel = objc::sel(m, sel);
    let imp = m.objc.lookup_imp(objc::isa(m, this), sel).unwrap_or(0);
    let mut all = vec![dest, this, sel];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all);
}

fn convert_rect_from_window(m: &mut Machine) {
    let (dest, (this, _sel, r, win)): (GuestPtr, (Id, Sel, Rect, Id)) = m.args_stret();
    forward_stret(m, dest, this, "convertRect:fromView:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits(), win]);
}

fn convert_point_to_window(m: &mut Machine) {
    let (dest, (this, _sel, p, win)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    forward_stret(m, dest, this, "convertPoint:toView:", &[p.x.to_bits(), p.y.to_bits(), win]);
}

fn convert_point_from_window(m: &mut Machine) {
    let (dest, (this, _sel, p, win)): (GuestPtr, (Id, Sel, Point, Id)) = m.args_stret();
    forward_stret(m, dest, this, "convertPoint:fromView:", &[p.x.to_bits(), p.y.to_bits(), win]);
}

fn view_is_descendant(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mut v = this;
    let mut r = false;
    for _ in 0..4096 {
        if v == NIL {
            break;
        }
        if v == other {
            r = true;
            break;
        }
        v = msg(m, v, "superview", &[]);
    }
    m.ret_bool(r);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn frame(b: &mut Bench, v: Id) -> Rect {
        let s = objc::sel(&mut b.m, "frame");
        let dest = b.alloc(16);
        objc::msg_send_stret(&mut b.m, dest, v, s, &[]);
        let mem = b.m.mem();
        Rect::new(mem.read_f32(dest), mem.read_f32(dest + 4), mem.read_f32(dest + 8), mem.read_f32(dest + 12))
    }

    #[test]
    fn frames_set_on_transformed_views_size_the_untransformed_bounds() {
        let mut b = Bench::new();
        let v = b.class_msg("UIView", "alloc", &[]);
        let v = b.msg(v, "initWithFrame:", &[0, 0, 480f32.to_bits(), 320f32.to_bits()]);
        b.msg(v, "setTransform:", &[0, 1f32.to_bits(), (-1f32).to_bits(), 0, 0, 0]);
        b.msg(v, "setFrame:", &[0, 0, 320f32.to_bits(), 480f32.to_bits()]);
        assert_eq!(bounds_of(&b.m, v), Rect::new(0.0, 0.0, 480.0, 320.0));
        assert_eq!(frame(&mut b, v), Rect::new(0.0, 0.0, 320.0, 480.0));
        b.msg(v, "setTransform:", &[2f32.to_bits(), 0, 0, 2f32.to_bits(), 10f32.to_bits(), 0]);
        b.msg(v, "setFrame:", &[0, 0, 100f32.to_bits(), 60f32.to_bits()]);
        assert_eq!(bounds_of(&b.m, v), Rect::new(0.0, 0.0, 50.0, 30.0));
        assert_eq!(frame(&mut b, v), Rect::new(0.0, 0.0, 100.0, 60.0));
    }

    fn counting_imp(b: &mut Bench, cell: u32) -> u32 {
        crate::libc::thumb_code(&mut b.m, &[0x4902, 0x680a, 0x3201, 0x600a, 0x4770, 0xbf00, cell as u16, (cell >> 16) as u16])
    }

    #[test]
    fn the_first_controller_view_added_to_a_landscape_window_gets_rotation_callbacks() {
        let mut b = Bench::new();
        b.m.fw.uikit.status_bar_orientation = 3;
        b.m.fw.uikit.status_bar_hidden = true;
        let cells = b.alloc(8);
        b.write(cells, &[0; 8]);
        let base = b.cstr("UIViewController");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchRotatingController");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let yes = crate::libc::thumb_code(&mut b.m, &[0x2001, 0x4770]);
        let will = counting_imp(&mut b, cells);
        let did = counting_imp(&mut b, cells + 4);
        for (sel, imp, types) in [("shouldAutorotateToInterfaceOrientation:", yes, "c12@0:4i8"), ("willRotateToInterfaceOrientation:duration:", will, "v20@0:4i8d12"), ("didRotateFromInterfaceOrientation:", did, "v12@0:4i8")] {
            let s = objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        let vc = b.class_msg("BenchRotatingController", "new", &[]);
        let screen = super::super::screen_bounds();
        let win = b.class_msg("UIWindow", "alloc", &[]);
        let win = b.msg(win, "initWithFrame:", &[0, 0, screen.w.to_bits(), screen.h.to_bits()]);
        let v = b.msg(vc, "view", &[]);
        b.msg(win, "addSubview:", &[v]);
        assert_eq!((b.read_u32(cells), b.read_u32(cells + 4)), (1, 1));
        let r = bounds_of(&mut b.m, v);
        assert_eq!((r.w, r.h), (screen.h, screen.w));
        assert_eq!(b.msg(vc, "interfaceOrientation", &[]), 3);
    }

    fn nib_controller_in_window(b: &mut Bench, mask: u32, moved: bool) -> Rect {
        let screen = super::super::screen_bounds();
        let win = b.class_msg("UIWindow", "alloc", &[]);
        let win = b.msg(win, "initWithFrame:", &[0, 0, screen.w.to_bits(), screen.h.to_bits()]);
        let vc = b.class_msg("UIViewController", "new", &[]);
        let v = b.class_msg("UIView", "alloc", &[]);
        let v = b.msg(v, "initWithFrame:", &[0, 0, screen.w.to_bits(), (screen.h - 20.0).to_bits()]);
        b.msg(v, "setAutoresizingMask:", &[mask]);
        b.msg(vc, "setView:", &[v]);
        crate::uikit::controller::remember_nib_frame(&mut b.m, vc);
        if moved {
            b.msg(v, "setFrame:", &[0, 0, screen.w.to_bits(), 100f32.to_bits()]);
        }
        b.msg(win, "addSubview:", &[v]);
        frame_of(&b.m, v)
    }

    #[test]
    fn a_window_adopts_the_view_its_root_controller_swapped_in() {
        let mut b = Bench::new();
        b.m.fw.uikit.status_bar_hidden = true;
        let screen = super::super::screen_bounds();
        let win = b.class_msg("UIWindow", "alloc", &[]);
        let win = b.msg(win, "initWithFrame:", &[0, 0, screen.w.to_bits(), screen.h.to_bits()]);
        b.msg(win, "makeKeyAndVisible", &[]);
        let vc = b.class_msg("UIViewController", "new", &[]);
        b.msg(win, "setRootViewController:", &[vc]);
        let first = b.msg(vc, "view", &[]);
        assert_eq!(view_data(&b.m, first).map(|d| d.superview), Some(win));
        let canvas = b.class_msg("UIView", "alloc", &[]);
        let canvas = b.msg(canvas, "initWithFrame:", &[0, 0, 10f32.to_bits(), 10f32.to_bits()]);
        b.msg(vc, "setView:", &[canvas]);
        super::super::controller::adopt_replaced_root_view(&mut b.m, win);
        assert_eq!(view_data(&b.m, canvas).map(|d| d.superview), Some(win));
        assert_ne!(view_data(&b.m, first).map(|d| d.superview), Some(win));
        assert_eq!(frame_of(&b.m, canvas), screen);
        let holder = b.class_msg("UIView", "new", &[]);
        let other = b.class_msg("UIView", "new", &[]);
        b.msg(holder, "addSubview:", &[other]);
        b.msg(vc, "setView:", &[other]);
        super::super::controller::adopt_replaced_root_view(&mut b.m, win);
        assert_eq!(view_data(&b.m, other).map(|d| d.superview), Some(holder));
        assert_eq!(view_data(&b.m, canvas).map(|d| d.superview), Some(win));
    }

    #[test]
    fn resizable_nib_views_added_to_a_window_fill_the_interface() {
        let mut b = Bench::new();
        b.m.fw.uikit.status_bar_orientation = 1;
        let screen = super::super::screen_bounds();
        let below_bar = Rect::new(0.0, 20.0, screen.w, screen.h - 20.0);
        b.m.fw.uikit.status_bar_hidden = true;
        assert_eq!(nib_controller_in_window(&mut b, 18, false), screen);
        assert_eq!(nib_controller_in_window(&mut b, 0, false), Rect::new(0.0, 0.0, screen.w, screen.h - 20.0));
        assert_eq!(nib_controller_in_window(&mut b, 18, true), Rect::new(0.0, 0.0, screen.w, 100.0));
        b.m.fw.uikit.status_bar_hidden = false;
        assert_eq!(nib_controller_in_window(&mut b, 18, false), below_bar);
    }

    thread_local! {
        static SUBVIEW_EVENTS: std::cell::RefCell<Vec<(&'static str, Id)>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn record_added(m: &mut Machine) {
        let (_this, _sel, sub): (Id, Sel, Id) = m.args();
        SUBVIEW_EVENTS.with(|e| e.borrow_mut().push(("added", sub)));
    }

    fn record_removing(m: &mut Machine) {
        let (this, _sel, sub): (Id, Sel, Id) = m.args();
        let still = view_data(m, sub).map(|d| d.superview) == Some(this);
        SUBVIEW_EVENTS.with(|e| e.borrow_mut().push((if still { "removing" } else { "late" }, sub)));
    }

    #[test]
    fn a_superview_hears_about_added_and_removed_subviews() {
        let mut b = Bench::new();
        let base = b.cstr("UIView");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchWatchingView");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let types = b.cstr("v12@0:4@8");
        for (sel, f) in [("didAddSubview:", record_added as fn(&mut Machine)), ("willRemoveSubview:", record_removing)] {
            let imp = crate::dyld::host_fn_trampoline(&mut b.m, sel, f);
            let s = objc::sel(&mut b.m, sel);
            b.call_u32("_class_addMethod", &[cls, s, imp, types]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        let parent = b.msg(cls, "new", &[]);
        let child = b.class_msg("UIView", "new", &[]);
        b.msg(parent, "addSubview:", &[child]);
        b.msg(child, "removeFromSuperview", &[]);
        let plain = b.class_msg("UIView", "new", &[]);
        b.msg(plain, "addSubview:", &[child]);
        b.msg(child, "removeFromSuperview", &[]);
        assert_eq!(SUBVIEW_EVENTS.with(|e| e.borrow().clone()), [("added", child), ("removing", child)]);
    }
}

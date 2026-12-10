use super::autolayout::{self, Frame, Item, Spec, VflItem};
use super::geometry::{Affine, Point, Rect, Size};
use super::view::{self, view_data};
use super::{ext, ext_get, ext_take};
use crate::foundation::{array, coder};
use crate::foundation::string::to_rust;
use crate::objc::{self, alloc_object, free_object, msg, CategoryTemplate, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ConstraintData {
    pub first: Id,
    pub first_attr: i32,
    pub relation: i32,
    pub second: Id,
    pub second_attr: i32,
    pub multiplier: f32,
    pub constant: f32,
    pub priority: f32,
    pub identifier: Id,
    pub holder: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ViewLayout {
    constraints: Vec<Id>,
    dirty: bool,
    hugging: (f32, f32),
    resistance: (f32, f32),
}

impl Default for ViewLayout {
    fn default() -> Self {
        ViewLayout { constraints: Vec::new(), dirty: false, hugging: (250.0, 250.0), resistance: (750.0, 750.0) }
    }
}

fn data(m: &Machine, c: Id) -> Option<&ConstraintData> {
    m.objc.host::<ConstraintData>(c)
}

fn data_mut(m: &mut Machine, c: Id) -> Option<&mut ConstraintData> {
    m.objc.host_mut::<ConstraintData>(c)
}

fn superview(m: &Machine, v: Id) -> Id {
    view_data(m, v).map(|d| d.superview).unwrap_or(NIL)
}

fn holds_constraints(m: &Machine, v: Id) -> bool {
    ext_get::<ViewLayout>(m, v).is_some_and(|l| !l.constraints.is_empty())
}

fn topmost_holder(m: &Machine, v: Id) -> Option<Id> {
    let mut top = None;
    let mut c = v;
    while c != NIL {
        if holds_constraints(m, c) {
            top = Some(c);
        }
        c = superview(m, c);
    }
    top
}

pub fn invalidate(m: &mut Machine, v: Id) {
    if view_data(m, v).is_none() {
        return;
    }
    ext::<ViewLayout>(m, v).dirty = true;
    view::set_needs_layout(m, v);
    if let Some(t) = topmost_holder(m, v) {
        view::set_needs_layout(m, t);
    }
}

pub fn bounds_changed(m: &mut Machine, v: Id) {
    if let Some(l) = super::ext_get_mut::<ViewLayout>(m, v) {
        l.dirty = true;
    }
}

fn new_constraint(m: &mut Machine, cls: Class, d: ConstraintData) -> Id {
    let c = alloc_object(m, cls);
    m.objc.set_host(c, d);
    c
}

fn ancestors(m: &Machine, v: Id) -> Vec<Id> {
    let mut out = Vec::new();
    let mut c = v;
    while c != NIL && out.len() < 4096 {
        out.push(c);
        c = superview(m, c);
    }
    out
}

fn owning_item(m: &Machine, item: Id) -> Id {
    if super::layout_guide::is_layout_guide(m, item) {
        super::layout_guide::guide_owner(m, item)
    } else {
        item
    }
}

fn common_ancestor(m: &Machine, a: Id, b: Id) -> Id {
    let (a, b) = (owning_item(m, a), owning_item(m, b));
    if b == NIL || view_data(m, b).is_none() {
        return a;
    }
    if view_data(m, a).is_none() {
        return b;
    }
    let up = ancestors(m, a);
    ancestors(m, b).into_iter().find(|v| up.contains(v)).unwrap_or(a)
}

fn install(m: &mut Machine, c: Id, holder: Id) {
    if view_data(m, holder).is_none() {
        return;
    }
    let old = data(m, c).map(|d| d.holder).unwrap_or(NIL);
    if old == holder {
        return;
    }
    if old != NIL {
        uninstall(m, c);
    }
    objc::retain(m, c);
    if let Some(d) = data_mut(m, c) {
        d.holder = holder;
    }
    ext::<ViewLayout>(m, holder).constraints.push(c);
    invalidate(m, holder);
}

fn uninstall(m: &mut Machine, c: Id) {
    let Some(holder) = data(m, c).map(|d| d.holder).filter(|h| *h != NIL) else {
        return;
    };
    if let Some(d) = data_mut(m, c) {
        d.holder = NIL;
    }
    invalidate(m, holder);
    if let Some(l) = super::ext_get_mut::<ViewLayout>(m, holder) {
        l.constraints.retain(|x| *x != c);
    }
    objc::release(m, c);
}

fn set_active(m: &mut Machine, c: Id, on: bool) {
    let Some((first, second)) = data(m, c).map(|d| (d.first, d.second)) else {
        return;
    };
    if on {
        let holder = common_ancestor(m, first, second);
        install(m, c, holder);
    } else {
        uninstall(m, c);
    }
}

fn touch(m: &mut Machine, c: Id) {
    if let Some(h) = data(m, c).map(|d| d.holder).filter(|h| *h != NIL) {
        invalidate(m, h);
    }
}

pub fn forget(m: &mut Machine, v: Id) {
    if let Some(l) = ext_take::<ViewLayout>(m, v) {
        for c in l.constraints {
            if let Some(d) = data_mut(m, c) {
                d.holder = NIL;
            }
            objc::release(m, c);
        }
    }
}

fn size_msg(m: &mut Machine, v: Id, sel: &str, args: &[u32]) -> Size {
    let p = m.heap.alloc(8);
    m.mem_mut().write_u32(p, (-1.0f32).to_bits());
    m.mem_mut().write_u32(p + 4, (-1.0f32).to_bits());
    let s = objc::sel(m, sel);
    objc::msg_send_stret(m, p, v, s, args);
    let w = m.mem().read_f32(p);
    let h = m.mem().read_f32(p + 4);
    m.heap.free(p);
    Size { w, h }
}

pub(super) fn fitting_size(m: &mut Machine, v: Id, target: Size) -> Size {
    size_msg(m, v, "systemLayoutSizeFittingSize:", &[target.w.to_bits(), target.h.to_bits()])
}

fn to_root(m: &Machine, mut v: Id, root: Id, mut p: Point) -> Point {
    while v != root {
        let Some(d) = view_data(m, v) else {
            return p;
        };
        let (tx, ty) = d.transform.apply(p.x - d.bounds.x - d.bounds.w / 2.0, p.y - d.bounds.y - d.bounds.h / 2.0);
        p = Point { x: d.center.x + tx, y: d.center.y + ty };
        if d.superview == NIL {
            return view::from_window(m, root, p);
        }
        v = d.superview;
    }
    p
}

fn from_root(m: &Machine, v: Id, root: Id, p: Point) -> Point {
    let mut chain = ancestors(m, v);
    let Some(at) = chain.iter().position(|c| *c == root) else {
        return view::from_window(m, v, view::to_window(m, root, p));
    };
    chain.truncate(at);
    let mut p = p;
    for c in chain.into_iter().rev() {
        let Some(d) = view_data(m, c) else {
            continue;
        };
        let inv = d.transform.invert().unwrap_or(Affine::IDENTITY);
        let (lx, ly) = inv.apply(p.x - d.center.x, p.y - d.center.y);
        p = Point { x: lx + d.bounds.x + d.bounds.w / 2.0, y: ly + d.bounds.y + d.bounds.h / 2.0 };
    }
    p
}

fn root_frame(m: &Machine, v: Id, root: Id) -> Frame {
    if v == root {
        let b = view::bounds_of(m, v);
        return Frame { x: b.x as f64, y: b.y as f64, w: b.w as f64, h: b.h as f64 };
    }
    let f = view::frame_of(m, v);
    let o = to_root(m, superview(m, v), root, Point { x: f.x, y: f.y });
    Frame { x: o.x as f64, y: o.y as f64, w: f.w as f64, h: f.h as f64 }
}

fn is_inside(m: &Machine, v: Id, root: Id) -> bool {
    ancestors(m, v).contains(&root)
}

struct System {
    ids: Vec<Id>,
    items: Vec<Item>,
    specs: Vec<Spec>,
}

impl System {
    fn index(&mut self, m: &mut Machine, v: Id, root: Id, free_root: Option<Size>) -> Option<usize> {
        if let Some(i) = self.ids.iter().position(|x| *x == v) {
            return Some(i);
        }
        if super::layout_guide::is_layout_guide(m, v) {
            let (owner, lf, follows_owner) = super::layout_guide::guide_layout(m, v)?;
            let o = to_root(m, owner, root, Point { x: lf.x, y: lf.y });
            let frame = Frame { x: o.x as f64, y: o.y as f64, w: lf.w as f64, h: lf.h as f64 };
            let inside = is_inside(m, owner, root);
            let owner_index = if follows_owner && inside { Some(self.index(m, owner, root, free_root)?) } else { None };
            self.ids.push(v);
            self.items.push(if inside { Item::free(frame) } else { Item::fixed(frame) });
            let gi = self.ids.len() - 1;
            if let Some(oi) = owner_index {
                let ob = view::bounds_of(m, owner);
                let (l, t) = ((lf.x - ob.x) as f64, (lf.y - ob.y) as f64);
                let (r, b) = ((ob.x + ob.w - lf.x - lf.w) as f64, (ob.y + ob.h - lf.y - lf.h) as f64);
                for (attr, constant) in [(1, l), (3, t), (7, -l - r), (8, -t - b)] {
                    self.specs.push(Spec { first: gi, first_attr: attr, relation: 0, second: Some(oi), second_attr: attr, multiplier: 1.0, constant, priority: 1000.0 });
                }
            }
            return Some(gi);
        }
        view_data(m, v)?;
        let translates = view::translates_mask(m, v);
        let mut frame = root_frame(m, v, root);
        let item = if v == root {
            match free_root {
                Some(s) => {
                    frame.w = s.w as f64;
                    frame.h = s.h as f64;
                    Item::free(frame)
                }
                None => Item::fixed(frame),
            }
        } else if translates || !is_inside(m, v, root) {
            Item::fixed(frame)
        } else {
            let mut it = Item::free(frame);
            let s = size_msg(m, v, "intrinsicContentSize", &[]);
            it.intrinsic = (s.w as f64, s.h as f64);
            if let Some(l) = ext_get::<ViewLayout>(m, v) {
                it.hugging = l.hugging;
                it.resistance = l.resistance;
            }
            it
        };
        self.ids.push(v);
        self.items.push(item);
        Some(self.ids.len() - 1)
    }
}

fn build(m: &mut Machine, root: Id, free_root: Option<Size>) -> System {
    let mut sys = System { ids: Vec::new(), items: Vec::new(), specs: Vec::new() };
    if free_root.is_some() {
        sys.index(m, root, root, free_root);
    }
    let mut stack = vec![root];
    let mut constraints = Vec::new();
    while let Some(v) = stack.pop() {
        if let Some(l) = super::ext_get_mut::<ViewLayout>(m, v) {
            l.dirty = false;
            constraints.extend(l.constraints.iter().copied());
        }
        if let Some(d) = view_data(m, v) {
            stack.extend(d.subviews.iter().rev().copied());
        }
    }
    for c in constraints {
        let Some(d) = data(m, c) else { continue };
        let (first, fa, rel, second, sa, mul, k, pri) = (d.first, d.first_attr, d.relation, d.second, d.second_attr, d.multiplier, d.constant, d.priority);
        let Some(fi) = sys.index(m, first, root, free_root) else { continue };
        let si = if second == NIL || sa == 0 {
            None
        } else {
            match sys.index(m, second, root, free_root) {
                Some(i) => Some(i),
                None => continue,
            }
        };
        sys.specs.push(Spec { first: fi, first_attr: fa, relation: rel, second: si, second_attr: sa, multiplier: mul as f64, constant: k as f64, priority: pri });
    }
    sys
}

fn solve_tree(m: &mut Machine, root: Id) {
    let sys = build(m, root, None);
    if sys.specs.is_empty() {
        return;
    }
    let frames = autolayout::solve(&sys.items, &sys.specs);
    let mut order: Vec<(usize, Id, Frame)> = sys
        .ids
        .iter()
        .zip(&sys.items)
        .zip(frames)
        .filter(|((_, it), _)| !it.fixed)
        .map(|((v, _), f)| (ancestors(m, owning_item(m, *v)).len() + (owning_item(m, *v) != *v) as usize, *v, f))
        .collect();
    order.sort_by_key(|(depth, _, _)| *depth);
    for (_, v, f) in order {
        if super::layout_guide::is_layout_guide(m, v) {
            let owner = owning_item(m, v);
            let o = from_root(m, owner, root, Point { x: f.x as f32, y: f.y as f32 });
            super::layout_guide::set_guide_frame(m, v, Rect::new(o.x, o.y, f.w.max(0.0) as f32, f.h.max(0.0) as f32));
            continue;
        }
        let sup = superview(m, v);
        let p = Point { x: f.x as f32, y: f.y as f32 };
        let o = if sup != NIL { from_root(m, sup, root, p) } else { p };
        let r = Rect::new(o.x, o.y, f.w.max(0.0) as f32, f.h.max(0.0) as f32);
        let cur = view::frame_of(m, v);
        let close = (cur.x - r.x).abs() < 0.01 && (cur.y - r.y).abs() < 0.01 && (cur.w - r.w).abs() < 0.01 && (cur.h - r.h).abs() < 0.01;
        if !close {
            view::set_frame(m, v, r);
        }
    }
}

pub fn apply(m: &mut Machine, v: Id) {
    let mut top = None;
    let mut dirty = false;
    let mut c = v;
    while c != NIL {
        if let Some(l) = ext_get::<ViewLayout>(m, c) {
            dirty |= l.dirty;
            if !l.constraints.is_empty() {
                top = Some(c);
            }
        }
        c = superview(m, c);
    }
    if let Some(t) = top {
        if t == v || dirty {
            solve_tree(m, t);
        }
    }
}

pub fn decode_view_layout(m: &mut Machine, this: Id, c: Id) {
    if coder::decode_bool(m, c, "UIViewDoesNotTranslateAutoresizingMaskIntoConstraints") {
        view::set_translates_mask(m, this, false);
    }
    let arr = coder::decode_object(m, c, "UIViewAutolayoutConstraints");
    if arr == NIL {
        return;
    }
    for k in array::items_of(m, arr) {
        if data(m, k).is_some() {
            install(m, k, this);
        }
    }
}

fn constraint_with_item(m: &mut Machine) {
    let (cls, _sel, first, fa, rel, second, sa, mul, k): (Class, Sel, Id, i32, i32, Id, i32, f32, f32) = m.args();
    let c = new_constraint(m, cls, ConstraintData { first, first_attr: fa, relation: rel, second, second_attr: sa, multiplier: mul, constant: k, priority: 1000.0, identifier: NIL, holder: NIL });
    let r = objc::autorelease(m, c);
    m.ret_u32(r);
}

fn dictionary_entries(m: &mut Machine, d: Id) -> Vec<(String, Id)> {
    if d == NIL {
        return Vec::new();
    }
    let keys = msg(m, d, "allKeys", &[]);
    let mut out = Vec::new();
    for k in array::items_of(m, keys) {
        let v = msg(m, d, "objectForKey:", &[k]);
        let name = to_rust(m, k);
        out.push((name, v));
    }
    out
}

fn constraints_with_visual_format(m: &mut Machine) {
    let (cls, _sel, format, options, metrics, views): (Class, Sel, Id, u32, Id, Id) = m.args();
    let fmt = to_rust(m, format);
    let mut metric_values = HashMap::new();
    for (k, v) in dictionary_entries(m, metrics) {
        let f = f32::from_bits(msg(m, v, "floatValue", &[]));
        metric_values.insert(k, f as f64);
    }
    let view_map: HashMap<String, Id> = dictionary_entries(m, views).into_iter().collect();
    let parsed = match autolayout::parse_vfl(&fmt, &metric_values) {
        Ok(p) => p,
        Err(e) => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Unable to parse constraint format: {e}\n{fmt}")),
    };
    let names = autolayout::vfl_views(&parsed);
    let mut resolved = Vec::new();
    for n in &names {
        match view_map.get(n) {
            Some(v) => resolved.push(*v),
            None => objc::raise_exception(m, "NSInvalidArgumentException", &format!("Unable to parse constraint format: {n} is not a key in the views dictionary.\n{fmt}")),
        }
    }
    let sup = resolved.first().map(|v| superview(m, *v)).unwrap_or(NIL);
    let lookup = |it: &VflItem| -> Id {
        match it {
            VflItem::Superview => sup,
            VflItem::View(n) => view_map.get(n).copied().unwrap_or(NIL),
        }
    };
    let mut out = Vec::new();
    for p in &parsed {
        let first = lookup(&p.first);
        let second = p.second.as_ref().map(&lookup).unwrap_or(NIL);
        if first == NIL || (p.second.is_some() && second == NIL) {
            continue;
        }
        out.push(new_constraint(m, cls, ConstraintData { first, first_attr: p.first_attr, relation: p.relation, second, second_attr: p.second_attr, multiplier: 1.0, constant: p.constant as f32, priority: p.priority, identifier: NIL, holder: NIL }));
    }
    for attr in 1..=12 {
        if options & (1 << attr) == 0 {
            continue;
        }
        for pair in resolved.windows(2) {
            out.push(new_constraint(m, cls, ConstraintData { first: pair[1], first_attr: attr, relation: 0, second: pair[0], second_attr: attr, multiplier: 1.0, constant: 0.0, priority: 1000.0, identifier: NIL, holder: NIL }));
        }
    }
    let r = array::new_array_autoreleased(m, &out);
    for c in out {
        objc::release(m, c);
    }
    m.ret_u32(r);
}

fn activate_constraints(m: &mut Machine) {
    let (_cls, _sel, arr): (Class, Sel, Id) = m.args();
    for c in array::items_of(m, arr) {
        set_active(m, c, true);
    }
}

fn deactivate_constraints(m: &mut Machine) {
    let (_cls, _sel, arr): (Class, Sel, Id) = m.args();
    for c in array::items_of(m, arr) {
        set_active(m, c, false);
    }
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let int_of = |m: &mut Machine, keys: &[&str]| -> i32 {
        for k in keys {
            if coder::value(m, c, k).is_some() {
                return coder::decode_int(m, c, k) as i32;
            }
        }
        0
    };
    let float_of = |m: &mut Machine, keys: &[&str], default: f64| -> f32 {
        for k in keys {
            if coder::value(m, c, k).is_some() {
                return coder::decode_f64(m, c, k) as f32;
            }
        }
        default as f32
    };
    let first = coder::decode_object(m, c, "NSFirstItem");
    let second = coder::decode_object(m, c, "NSSecondItem");
    let first_attr = int_of(m, &["NSFirstAttribute", "NSFirstAttributeV2"]);
    let second_attr = int_of(m, &["NSSecondAttribute", "NSSecondAttributeV2"]);
    let relation = int_of(m, &["NSRelation"]);
    let multiplier = float_of(m, &["NSMultiplier"], 1.0);
    let constant = float_of(m, &["NSConstant", "NSConstantV2"], 0.0);
    let priority = float_of(m, &["NSPriority"], 1000.0);
    let ident = coder::decode_object(m, c, "NSLayoutIdentifier");
    let identifier = if ident == NIL { NIL } else { msg(m, ident, "copy", &[]) };
    m.objc.set_host(this, ConstraintData { first, first_attr, relation, second, second_attr, multiplier, constant, priority, identifier, holder: NIL });
    m.ret_u32(this);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, ConstraintData { first: NIL, first_attr: 0, relation: 0, second: NIL, second_attr: 0, multiplier: 1.0, constant: 0.0, priority: 1000.0, identifier: NIL, holder: NIL });
    m.ret_u32(this);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(id) = data(m, this).map(|d| d.identifier) {
        objc::release(m, id);
    }
    free_object(m, this);
}

macro_rules! getter {
    ($name:ident, $field:ident, $ret:ident, $default:expr) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let v = data(m, this).map(|d| d.$field).unwrap_or($default);
            m.$ret(v);
        }
    };
}

getter!(first_item, first, ret_u32, NIL);
getter!(second_item, second, ret_u32, NIL);
getter!(first_attribute, first_attr, ret_i32, 0);
getter!(second_attribute, second_attr, ret_i32, 0);
getter!(relation, relation, ret_i32, 0);
getter!(multiplier, multiplier, ret_f32, 1.0);
getter!(constant, constant, ret_f32, 0.0);
getter!(priority, priority, ret_f32, 1000.0);
getter!(identifier, identifier, ret_u32, NIL);

fn set_constant(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    if let Some(d) = data_mut(m, this) {
        d.constant = v;
    }
    touch(m, this);
}

fn set_priority(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    if let Some(d) = data_mut(m, this) {
        d.priority = v;
    }
    touch(m, this);
}

fn set_identifier(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = match data_mut(m, this) {
        Some(d) => std::mem::replace(&mut d.identifier, v),
        None => v,
    };
    objc::release(m, old);
}

fn is_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).is_some_and(|d| d.holder != NIL);
    m.ret_bool(r);
}

fn set_active_msg(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    set_active(m, this, v & 0xff != 0);
}

fn view_add_constraint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    if data(m, c).is_some() {
        install(m, c, this);
    }
}

fn view_add_constraints(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    for c in array::items_of(m, arr) {
        if data(m, c).is_some() {
            install(m, c, this);
        }
    }
}

fn remove_from(m: &mut Machine, this: Id, c: Id) {
    if data(m, c).is_some_and(|d| d.holder == this) {
        uninstall(m, c);
    }
}

fn view_remove_constraint(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    remove_from(m, this, c);
}

fn view_remove_constraints(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    for c in array::items_of(m, arr) {
        remove_from(m, this, c);
    }
}

fn view_constraints(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let list = ext_get::<ViewLayout>(m, this).map(|l| l.constraints.clone()).unwrap_or_default();
    let r = array::new_array_autoreleased(m, &list);
    m.ret_u32(r);
}

fn view_update_constraints_if_needed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if view::take_needs_constraints(m, this) {
        msg(m, this, "updateConstraints", &[]);
    }
}

fn view_needs_update_constraints(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view::needs_constraints(m, this);
    m.ret_bool(r);
}

fn view_intrinsic_size(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    m.ret_struct(dest, Size { w: autolayout::NO_METRIC as f32, h: autolayout::NO_METRIC as f32 });
}

fn fitting_intrinsic_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let s = size_msg(m, this, "sizeThatFits:", &[0, 0]);
    m.ret_struct(dest, s);
}

fn button_intrinsic_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let label = msg(m, this, "titleLabel", &[]);
    let title = msg(m, this, "currentTitle", &[]);
    let font = if label == NIL { NIL } else { msg(m, label, "font", &[]) };
    let t = if title == NIL || font == NIL { Size { w: 0.0, h: 0.0 } } else { size_msg(m, title, "sizeWithFont:", &[font]) };
    let img = msg(m, this, "currentImage", &[]);
    let i = if img == NIL { Size { w: 0.0, h: 0.0 } } else { size_msg(m, img, "size", &[]) };
    let bg = msg(m, this, "currentBackgroundImage", &[]);
    let b = if bg == NIL { Size { w: 0.0, h: 0.0 } } else { size_msg(m, bg, "size", &[]) };
    m.ret_struct(dest, Size { w: (t.w + i.w).max(b.w), h: t.h.max(i.h).max(b.h) });
}

fn slider_intrinsic_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let thumb = msg(m, this, "currentThumbImage", &[]);
    let t = if thumb == NIL { Size { w: 0.0, h: 0.0 } } else { size_msg(m, thumb, "size", &[]) };
    m.ret_struct(dest, Size { w: autolayout::NO_METRIC as f32, h: t.h.max(23.0) });
}

fn view_system_layout_size(m: &mut Machine) {
    let (dest, (this, _sel, target)): (GuestPtr, (Id, Sel, Size)) = m.args_stret();
    let r = system_fitting_size(m, this, target, None);
    m.ret_struct(dest, r);
}

fn view_system_layout_size_priorities(m: &mut Machine) {
    let (dest, (this, _sel, target, horizontal, vertical)): (GuestPtr, (Id, Sel, Size, f32, f32)) = m.args_stret();
    let r = system_fitting_size(m, this, target, Some((horizontal, vertical)));
    m.ret_struct(dest, r);
}

fn system_fitting_size(m: &mut Machine, this: Id, target: Size, priorities: Option<(f32, f32)>) -> Size {
    let mut sys = build(m, this, Some(target));
    if !sys.specs.is_empty() {
        if let Some((horizontal, vertical)) = priorities {
            for (attr, constant, priority) in [(7, target.w, horizontal), (8, target.h, vertical)] {
                sys.specs.push(Spec { first: 0, first_attr: attr, relation: 0, second: None, second_attr: 0, multiplier: 1.0, constant: constant as f64, priority });
            }
        }
    }
    if sys.specs.is_empty() {
        let s = size_msg(m, this, "intrinsicContentSize", &[]);
        if s.w >= 0.0 && s.h >= 0.0 {
            s
        } else {
            let b = view::bounds_of(m, this);
            Size { w: b.w, h: b.h }
        }
    } else {
        let f = autolayout::solve(&sys.items, &sys.specs);
        Size { w: f[0].w.max(0.0) as f32, h: f[0].h.max(0.0) as f32 }
    }
}

fn axis_get(m: &Machine, v: Id, axis: i32, resistance: bool) -> f32 {
    let l = ext_get::<ViewLayout>(m, v);
    let pair = match l {
        Some(l) if resistance => l.resistance,
        Some(l) => l.hugging,
        None if resistance => (750.0, 750.0),
        None => (250.0, 250.0),
    };
    if axis == 0 {
        pair.0
    } else {
        pair.1
    }
}

fn axis_set(m: &mut Machine, v: Id, axis: i32, p: f32, resistance: bool) {
    let l = ext::<ViewLayout>(m, v);
    let pair = if resistance { &mut l.resistance } else { &mut l.hugging };
    if axis == 0 {
        pair.0 = p;
    } else {
        pair.1 = p;
    }
    invalidate(m, v);
}

fn set_hugging(m: &mut Machine) {
    let (this, _sel, p, axis): (Id, Sel, f32, i32) = m.args();
    axis_set(m, this, axis, p, false);
}

fn hugging(m: &mut Machine) {
    let (this, _sel, axis): (Id, Sel, i32) = m.args();
    let r = axis_get(m, this, axis, false);
    m.ret_f32(r);
}

fn set_resistance(m: &mut Machine) {
    let (this, _sel, p, axis): (Id, Sel, f32, i32) = m.args();
    axis_set(m, this, axis, p, true);
}

fn resistance(m: &mut Machine) {
    let (this, _sel, axis): (Id, Sel, i32) = m.args();
    let r = axis_get(m, this, axis, true);
    m.ret_f32(r);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct AnchorData {
    item: Id,
    attribute: i32,
}

fn new_anchor(m: &mut Machine, item: Id, attribute: i32) -> Id {
    let class = match attribute {
        3 | 4 | 10 | 11 | 12 => "NSLayoutYAxisAnchor",
        7 | 8 => "NSLayoutDimension",
        _ => "NSLayoutXAxisAnchor",
    };
    let cls = objc::class_named(m, class);
    let a = alloc_object(m, cls);
    m.objc.set_host(a, AnchorData { item, attribute });
    objc::autorelease(m, a)
}

fn anchor_of(m: &Machine, a: Id) -> Option<AnchorData> {
    m.objc.host::<AnchorData>(a).copied()
}

macro_rules! view_anchor {
    ($name:ident, $attr:expr) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = new_anchor(m, this, $attr);
            m.ret_u32(r);
        }
    };
}

view_anchor!(left_anchor, 1);
view_anchor!(right_anchor, 2);
view_anchor!(top_anchor, 3);
view_anchor!(bottom_anchor, 4);
view_anchor!(leading_anchor, 5);
view_anchor!(trailing_anchor, 6);
view_anchor!(width_anchor, 7);
view_anchor!(height_anchor, 8);
view_anchor!(center_x_anchor, 9);
view_anchor!(center_y_anchor, 10);
view_anchor!(last_baseline_anchor, 11);
view_anchor!(first_baseline_anchor, 12);

fn anchor_constraint(m: &mut Machine, this: Id, other: Id, relation: i32, multiplier: f32, constant: f32) -> Id {
    let Some(a) = anchor_of(m, this) else {
        return NIL;
    };
    let (second, second_attr) = match anchor_of(m, other) {
        Some(b) => (b.item, b.attribute),
        None => (NIL, 0),
    };
    let cls = objc::class_named(m, "NSLayoutConstraint");
    let c = new_constraint(
        m,
        cls,
        ConstraintData { first: a.item, first_attr: a.attribute, relation, second, second_attr, multiplier, constant, priority: 1000.0, identifier: NIL, holder: NIL },
    );
    objc::autorelease(m, c)
}

macro_rules! anchor_relation {
    ($plain:ident, $with_constant:ident, $relation:expr) => {
        fn $plain(m: &mut Machine) {
            let (this, _sel, other): (Id, Sel, Id) = m.args();
            let r = anchor_constraint(m, this, other, $relation, 1.0, 0.0);
            m.ret_u32(r);
        }

        fn $with_constant(m: &mut Machine) {
            let (this, _sel, other, k): (Id, Sel, Id, f32) = m.args();
            let r = anchor_constraint(m, this, other, $relation, 1.0, k);
            m.ret_u32(r);
        }
    };
}

anchor_relation!(anchor_equal, anchor_equal_constant, 0);
anchor_relation!(anchor_at_least, anchor_at_least_constant, 1);
anchor_relation!(anchor_at_most, anchor_at_most_constant, -1);

macro_rules! dimension_relation {
    ($to_constant:ident, $multiplier:ident, $multiplier_constant:ident, $relation:expr) => {
        fn $to_constant(m: &mut Machine) {
            let (this, _sel, k): (Id, Sel, f32) = m.args();
            let r = anchor_constraint(m, this, NIL, $relation, 1.0, k);
            m.ret_u32(r);
        }

        fn $multiplier(m: &mut Machine) {
            let (this, _sel, other, mul): (Id, Sel, Id, f32) = m.args();
            let r = anchor_constraint(m, this, other, $relation, mul, 0.0);
            m.ret_u32(r);
        }

        fn $multiplier_constant(m: &mut Machine) {
            let (this, _sel, other, mul, k): (Id, Sel, Id, f32, f32) = m.args();
            let r = anchor_constraint(m, this, other, $relation, mul, k);
            m.ret_u32(r);
        }
    };
}

dimension_relation!(dimension_equal_constant, dimension_equal_multiplier, dimension_equal_multiplier_constant, 0);
dimension_relation!(dimension_at_least_constant, dimension_at_least_multiplier, dimension_at_least_multiplier_constant, 1);
dimension_relation!(dimension_at_most_constant, dimension_at_most_multiplier, dimension_at_most_multiplier_constant, -1);

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSLayoutAnchor",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("constraintEqualToAnchor:", anchor_equal),
            ("constraintEqualToAnchor:constant:", anchor_equal_constant),
            ("constraintGreaterThanOrEqualToAnchor:", anchor_at_least),
            ("constraintGreaterThanOrEqualToAnchor:constant:", anchor_at_least_constant),
            ("constraintLessThanOrEqualToAnchor:", anchor_at_most),
            ("constraintLessThanOrEqualToAnchor:constant:", anchor_at_most_constant),
        ],
    },
    ClassTemplate { name: "NSLayoutXAxisAnchor", superclass: Some("NSLayoutAnchor"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSLayoutYAxisAnchor", superclass: Some("NSLayoutAnchor"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "NSLayoutDimension",
        superclass: Some("NSLayoutAnchor"),
        class_methods: &[],
        instance_methods: &[
            ("constraintEqualToConstant:", dimension_equal_constant),
            ("constraintGreaterThanOrEqualToConstant:", dimension_at_least_constant),
            ("constraintLessThanOrEqualToConstant:", dimension_at_most_constant),
            ("constraintEqualToAnchor:multiplier:", dimension_equal_multiplier),
            ("constraintEqualToAnchor:multiplier:constant:", dimension_equal_multiplier_constant),
            ("constraintGreaterThanOrEqualToAnchor:multiplier:", dimension_at_least_multiplier),
            ("constraintGreaterThanOrEqualToAnchor:multiplier:constant:", dimension_at_least_multiplier_constant),
            ("constraintLessThanOrEqualToAnchor:multiplier:", dimension_at_most_multiplier),
            ("constraintLessThanOrEqualToAnchor:multiplier:constant:", dimension_at_most_multiplier_constant),
        ],
    },
    ClassTemplate {
        name: "NSLayoutConstraint",
        superclass: Some("NSObject"),
        class_methods: &[
            ("constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:", constraint_with_item),
            ("constraintsWithVisualFormat:options:metrics:views:", constraints_with_visual_format),
            ("activateConstraints:", activate_constraints),
            ("deactivateConstraints:", deactivate_constraints),
        ],
        instance_methods: &[
            ("init", init),
            ("initWithCoder:", init_with_coder),
            ("dealloc", dealloc),
            ("firstItem", first_item),
            ("secondItem", second_item),
            ("firstAttribute", first_attribute),
            ("secondAttribute", second_attribute),
            ("relation", relation),
            ("multiplier", multiplier),
            ("constant", constant),
            ("setConstant:", set_constant),
            ("priority", priority),
            ("setPriority:", set_priority),
            ("isActive", is_active),
            ("active", is_active),
            ("setActive:", set_active_msg),
            ("identifier", identifier),
            ("setIdentifier:", set_identifier),
        ],
    },
    ClassTemplate { name: "NSIBPrototypingLayoutConstraint", superclass: Some("NSLayoutConstraint"), class_methods: &[], instance_methods: &[] },
];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIView",
        class_methods: &[],
        instance_methods: &[
            ("addConstraint:", view_add_constraint),
            ("addConstraints:", view_add_constraints),
            ("removeConstraint:", view_remove_constraint),
            ("removeConstraints:", view_remove_constraints),
            ("constraints", view_constraints),
            ("updateConstraintsIfNeeded", view_update_constraints_if_needed),
            ("needsUpdateConstraints", view_needs_update_constraints),
            ("intrinsicContentSize", view_intrinsic_size),
            ("systemLayoutSizeFittingSize:", view_system_layout_size),
            ("systemLayoutSizeFittingSize:withHorizontalFittingPriority:verticalFittingPriority:", view_system_layout_size_priorities),
            ("setContentHuggingPriority:forAxis:", set_hugging),
            ("contentHuggingPriorityForAxis:", hugging),
            ("setContentCompressionResistancePriority:forAxis:", set_resistance),
            ("contentCompressionResistancePriorityForAxis:", resistance),
            ("leftAnchor", left_anchor),
            ("rightAnchor", right_anchor),
            ("topAnchor", top_anchor),
            ("bottomAnchor", bottom_anchor),
            ("leadingAnchor", leading_anchor),
            ("trailingAnchor", trailing_anchor),
            ("widthAnchor", width_anchor),
            ("heightAnchor", height_anchor),
            ("centerXAnchor", center_x_anchor),
            ("centerYAnchor", center_y_anchor),
            ("firstBaselineAnchor", first_baseline_anchor),
            ("lastBaselineAnchor", last_baseline_anchor),
        ],
    },
    CategoryTemplate {
        class: "UILayoutGuide",
        class_methods: &[],
        instance_methods: &[
            ("leftAnchor", left_anchor),
            ("rightAnchor", right_anchor),
            ("topAnchor", top_anchor),
            ("bottomAnchor", bottom_anchor),
            ("leadingAnchor", leading_anchor),
            ("trailingAnchor", trailing_anchor),
            ("widthAnchor", width_anchor),
            ("heightAnchor", height_anchor),
            ("centerXAnchor", center_x_anchor),
            ("centerYAnchor", center_y_anchor),
        ],
    },
    CategoryTemplate { class: "UILabel", class_methods: &[], instance_methods: &[("intrinsicContentSize", fitting_intrinsic_size)] },
    CategoryTemplate { class: "UIImageView", class_methods: &[], instance_methods: &[("intrinsicContentSize", fitting_intrinsic_size)] },
    CategoryTemplate { class: "UIButton", class_methods: &[], instance_methods: &[("intrinsicContentSize", button_intrinsic_size)] },
    CategoryTemplate { class: "UISlider", class_methods: &[], instance_methods: &[("intrinsicContentSize", slider_intrinsic_size)] },
];

#[cfg(test)]
mod tests {

    #[test]
    fn anchors_build_constraints_between_items() {
        let mut b = crate::testbench::Bench::new();
        let v = b.class_msg("UIView", "new", &[]);
        let w = b.class_msg("UIView", "new", &[]);
        let top = b.msg(v, "topAnchor", &[]);
        let other = b.msg(w, "bottomAnchor", &[]);
        let c = b.msg(top, "constraintEqualToAnchor:constant:", &[other, 8f32.to_bits()]);
        assert_eq!(b.msg(c, "firstItem", &[]), v);
        assert_eq!(b.msg(c, "secondItem", &[]), w);
        assert_eq!(b.msg(c, "firstAttribute", &[]), 3);
        assert_eq!(b.msg(c, "secondAttribute", &[]), 4);
        let width = b.msg(v, "widthAnchor", &[]);
        assert!(objc::is_kind_of(&b.m, width, "NSLayoutDimension"));
        let k = b.msg(width, "constraintGreaterThanOrEqualToConstant:", &[40f32.to_bits()]);
        assert_eq!(b.msg(k, "secondItem", &[]), NIL);
        assert_eq!(b.msg(k, "relation", &[]) as i32, 1);
    }
    use super::*;
    use crate::testbench::Bench;

    fn new_view(b: &mut Bench, w: f32, h: f32) -> Id {
        let v = b.class_msg("UIView", "alloc", &[]);
        b.msg(v, "initWithFrame:", &[0, 0, w.to_bits(), h.to_bits()])
    }

    fn pin(b: &mut Bench, holder: Id, first: Id, fa: u32, second: Id, sa: u32, k: f32) {
        let c = b.class_msg("NSLayoutConstraint", "constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:", &[first, fa, 0, second, sa, 1f32.to_bits(), k.to_bits()]);
        b.msg(holder, "addConstraint:", &[c]);
    }

    fn laid_out(b: &mut Bench, window: Id, v: Id) -> Rect {
        view::layout_tree(&mut b.m, window);
        view::frame_of(&b.m, v)
    }

    #[test]
    fn constraints_solve_in_rotated_root_space_and_again_after_resize() {
        let mut b = Bench::new();
        let window = new_view(&mut b, 320.0, 480.0);
        let root = new_view(&mut b, 480.0, 320.0);
        b.msg(window, "addSubview:", &[root]);
        b.msg(root, "setCenter:", &[160f32.to_bits(), 240f32.to_bits()]);
        b.msg(root, "setTransform:", &[0, 1f32.to_bits(), (-1f32).to_bits(), 0, 0, 0]);
        let panel = new_view(&mut b, 10.0, 10.0);
        b.msg(root, "addSubview:", &[panel]);
        b.msg(panel, "setTranslatesAutoresizingMaskIntoConstraints:", &[0]);
        pin(&mut b, root, panel, 9, root, 9, 0.0);
        pin(&mut b, root, panel, 10, root, 10, 0.0);
        pin(&mut b, root, panel, 7, NIL, 0, 200.0);
        pin(&mut b, root, panel, 8, NIL, 0, 100.0);
        assert_eq!(laid_out(&mut b, window, panel), Rect::new(140.0, 110.0, 200.0, 100.0));
        let inner = new_view(&mut b, 100.0, 50.0);
        b.msg(panel, "addSubview:", &[inner]);
        let dot = new_view(&mut b, 1.0, 1.0);
        b.msg(inner, "addSubview:", &[dot]);
        b.msg(dot, "setTranslatesAutoresizingMaskIntoConstraints:", &[0]);
        pin(&mut b, inner, dot, 6, inner, 6, -10.0);
        pin(&mut b, inner, dot, 3, inner, 3, 5.0);
        pin(&mut b, inner, dot, 7, NIL, 0, 20.0);
        pin(&mut b, inner, dot, 8, NIL, 0, 20.0);
        assert_eq!(laid_out(&mut b, window, dot), Rect::new(70.0, 5.0, 20.0, 20.0));
        b.msg(inner, "setFrame:", &[0, 0, 180f32.to_bits(), 50f32.to_bits()]);
        assert_eq!(laid_out(&mut b, window, dot), Rect::new(150.0, 5.0, 20.0, 20.0));
    }

    #[test]
    fn layout_guides_take_part_in_constraints() {
        let mut b = Bench::new();
        let root = new_view(&mut b, 320.0, 480.0);
        let guide = b.class_msg("UILayoutGuide", "new", &[]);
        b.msg(root, "addLayoutGuide:", &[guide]);
        assert_eq!(b.msg(guide, "owningView", &[]), root);
        pin(&mut b, root, guide, 1, root, 1, 20.0);
        pin(&mut b, root, guide, 3, root, 3, 10.0);
        pin(&mut b, root, guide, 7, NIL, 0, 100.0);
        pin(&mut b, root, guide, 8, NIL, 0, 50.0);
        let panel = new_view(&mut b, 1.0, 1.0);
        b.msg(root, "addSubview:", &[panel]);
        b.msg(panel, "setTranslatesAutoresizingMaskIntoConstraints:", &[0]);
        let right = b.msg(guide, "rightAnchor", &[]);
        let left = b.msg(panel, "leftAnchor", &[]);
        let c = b.msg(left, "constraintEqualToAnchor:", &[right]);
        b.msg(c, "setActive:", &[1]);
        pin(&mut b, root, panel, 3, guide, 4, 0.0);
        pin(&mut b, root, panel, 7, NIL, 0, 10.0);
        pin(&mut b, root, panel, 8, NIL, 0, 10.0);
        assert_eq!(laid_out(&mut b, root, panel), Rect::new(120.0, 60.0, 10.0, 10.0));
        assert_eq!(super::super::layout_guide::guide_layout(&mut b.m, guide).map(|g| g.1), Some(Rect::new(20.0, 10.0, 100.0, 50.0)));
        let margins = b.msg(root, "layoutMarginsGuide", &[]);
        let dot = new_view(&mut b, 1.0, 1.0);
        b.msg(root, "addSubview:", &[dot]);
        b.msg(dot, "setTranslatesAutoresizingMaskIntoConstraints:", &[0]);
        pin(&mut b, root, dot, 2, margins, 2, 0.0);
        pin(&mut b, root, dot, 4, margins, 4, 0.0);
        pin(&mut b, root, dot, 7, NIL, 0, 4.0);
        pin(&mut b, root, dot, 8, NIL, 0, 4.0);
        assert_eq!(laid_out(&mut b, root, dot), Rect::new(308.0, 468.0, 4.0, 4.0));
    }

    #[test]
    fn fitting_priorities_decide_between_target_and_content() {
        let mut b = Bench::new();
        let content = new_view(&mut b, 10.0, 10.0);
        let sub = new_view(&mut b, 1.0, 1.0);
        b.msg(content, "addSubview:", &[sub]);
        b.msg(sub, "setTranslatesAutoresizingMaskIntoConstraints:", &[0]);
        for attr in [1, 2, 3, 4] {
            pin(&mut b, content, sub, attr, content, attr, 0.0);
        }
        pin(&mut b, content, sub, 8, NIL, 0, 30.0);
        let wide = b.class_msg("NSLayoutConstraint", "constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:", &[sub, 7, 0, NIL, 0, 1f32.to_bits(), 120f32.to_bits()]);
        b.msg(wide, "setPriority:", &[500f32.to_bits()]);
        b.msg(content, "addConstraint:", &[wide]);
        let target = Size { w: 200.0, h: 0.0 };
        assert_eq!(system_fitting_size(&mut b.m, content, target, Some((1000.0, 50.0))), Size { w: 200.0, h: 30.0 });
        assert_eq!(system_fitting_size(&mut b.m, content, target, Some((50.0, 50.0))), Size { w: 120.0, h: 30.0 });
    }
}

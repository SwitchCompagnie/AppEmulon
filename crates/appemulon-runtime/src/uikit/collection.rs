use super::geometry::{Insets, Point, Rect, Size};
use super::scroll;
use super::table::{ask_f32, ask_u32, index_path, path_of};
use super::view::{add_subview, bounds_of, remove_from_superview, set_frame, set_needs_layout, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::array::{items_of, new_array_autoreleased};
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, autorelease, free_object, msg, msg_class, responds_to, Class, ClassTemplate, Id, Sel, NIL};
use crate::{GuestStruct, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

type Key = (u32, u32);

pub const HEADER_KIND: &str = "UICollectionElementKindSectionHeader";
pub const FOOTER_KIND: &str = "UICollectionElementKindSectionFooter";

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Source {
    Class(Class),
    Nib(Id),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CollectionData {
    layout: Id,
    data_source: Id,
    delegate: Id,
    counts: Vec<u32>,
    items: Vec<(Key, Id)>,
    visible: Vec<(Key, Id)>,
    reuse: HashMap<String, Vec<Id>>,
    registered: HashMap<String, Source>,
    supplementary: Vec<(String, Key, Id)>,
    visible_supplementary: Vec<(String, Key, Id)>,
    supplementary_reuse: HashMap<(String, String), Vec<Id>>,
    supplementary_registered: HashMap<(String, String), Source>,
    selected: Vec<Key>,
    allows_selection: bool,
    allows_multiple: bool,
    loaded: bool,
    dirty: bool,
    laid_out: Size,
    pressed: Option<Key>,
}

impl Default for CollectionData {
    fn default() -> Self {
        CollectionData {
            layout: NIL,
            data_source: NIL,
            delegate: NIL,
            counts: Vec::new(),
            items: Vec::new(),
            visible: Vec::new(),
            reuse: HashMap::new(),
            registered: HashMap::new(),
            supplementary: Vec::new(),
            visible_supplementary: Vec::new(),
            supplementary_reuse: HashMap::new(),
            supplementary_registered: HashMap::new(),
            selected: Vec::new(),
            allows_selection: true,
            allows_multiple: false,
            loaded: false,
            dirty: false,
            laid_out: Size::default(),
            pressed: None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct LayoutData {
    collection_view: Id,
    item_size: Size,
    line: f32,
    interitem: f32,
    inset: Insets,
    horizontal: bool,
    header_size: Size,
    footer_size: Size,
    frames: Vec<Vec<Rect>>,
    headers: Vec<Rect>,
    footers: Vec<Rect>,
    content: Size,
}

impl Default for LayoutData {
    fn default() -> Self {
        LayoutData {
            collection_view: NIL,
            item_size: Size { w: 50.0, h: 50.0 },
            line: 10.0,
            interitem: 10.0,
            inset: Insets::default(),
            horizontal: false,
            header_size: Size::default(),
            footer_size: Size::default(),
            frames: Vec::new(),
            headers: Vec::new(),
            footers: Vec::new(),
            content: Size::default(),
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct AttrData {
    frame: Rect,
    index: Key,
    alpha: f32,
    hidden: bool,
    z: i32,
    category: u32,
    kind: Option<String>,
}

impl Default for AttrData {
    fn default() -> Self {
        AttrData { frame: Rect::default(), index: (0, 0), alpha: 1.0, hidden: false, z: 0, category: 0, kind: None }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ReusableData {
    reuse: Option<String>,
    content_view: Id,
    background_view: Id,
    selected_background_view: Id,
    selected: bool,
    highlighted: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlowSection {
    pub inset: Insets,
    pub line: f32,
    pub interitem: f32,
    pub header: f32,
    pub footer: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlowOut {
    pub items: Vec<Rect>,
    pub header: Rect,
    pub footer: Rect,
}

pub fn flow_frames(sections: &[(FlowSection, Vec<Size>)], extent: Size, horizontal: bool) -> (Vec<FlowOut>, Size) {
    let along = |s: Size| if horizontal { s.h } else { s.w };
    let across = |s: Size| if horizontal { s.w } else { s.h };
    let along_extent = if horizontal { extent.h } else { extent.w };
    let mut stack = 0.0f32;
    let mut out = Vec::with_capacity(sections.len());
    let band = |at: f32, thick: f32| if horizontal { Rect::new(at, 0.0, thick, extent.h) } else { Rect::new(0.0, at, extent.w, thick) };
    for (sec, sizes) in sections {
        let i = sec.inset;
        let (a0, a1, s0, s1) = if horizontal { (i.top, i.bottom, i.left, i.right) } else { (i.left, i.right, i.top, i.bottom) };
        let avail = (along_extent - a0 - a1).max(0.0);
        let header = band(stack, sec.header.max(0.0));
        stack += sec.header.max(0.0) + s0;
        let mut frames = vec![Rect::default(); sizes.len()];
        let mut start = 0;
        while start < sizes.len() {
            let mut end = start;
            let mut used = 0.0f32;
            while end < sizes.len() {
                let need = if end == start { along(sizes[end]) } else { used + sec.interitem + along(sizes[end]) };
                if end > start && need > avail + 0.001 {
                    break;
                }
                used = need;
                end += 1;
            }
            if start > 0 {
                stack += sec.line;
            }
            let thick = sizes[start..end].iter().map(|s| across(*s)).fold(0.0f32, f32::max);
            let total: f32 = sizes[start..end].iter().map(|s| along(*s)).sum();
            let n = end - start;
            let (mut a, gap) = if n == 1 { (a0 + ((avail - total) / 2.0).max(0.0), 0.0) } else { (a0, ((avail - total) / (n - 1) as f32).max(sec.interitem)) };
            for k in start..end {
                let s = sizes[k];
                let pos = stack + (thick - across(s)) / 2.0;
                frames[k] = if horizontal { Rect::new(pos, a, s.w, s.h) } else { Rect::new(a, pos, s.w, s.h) };
                a += along(s) + gap;
            }
            stack += thick;
            start = end;
        }
        stack += s1;
        let footer = band(stack, sec.footer.max(0.0));
        stack += sec.footer.max(0.0);
        out.push(FlowOut { items: frames, header, footer });
    }
    let content = if horizontal { Size { w: stack, h: extent.h } } else { Size { w: extent.w, h: stack } };
    (out, content)
}

fn cv(m: &mut Machine, v: Id) -> &mut CollectionData {
    ext::<CollectionData>(m, v)
}

fn layout(m: &mut Machine, l: Id) -> &mut LayoutData {
    ext::<LayoutData>(m, l)
}

fn attrs(m: &mut Machine, a: Id) -> &mut AttrData {
    ext::<AttrData>(m, a)
}

fn reusable(m: &mut Machine, v: Id) -> &mut ReusableData {
    ext::<ReusableData>(m, v)
}

fn rect_words(r: Rect) -> [u32; 4] {
    [r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]
}

fn intersects(a: Rect, b: Rect) -> bool {
    a.min_x() < b.max_x() && b.min_x() < a.max_x() && a.min_y() < b.max_y() && b.min_y() < a.max_y()
}

fn ask_struct<T: GuestStruct>(m: &mut Machine, target: Id, sel: &str, args: &[u32]) -> T {
    let tmp = m.heap.alloc(T::SIZE);
    let s = objc::sel(m, sel);
    objc::msg_send_stret(m, tmp, target, s, args);
    let r = <T as GuestStruct>::read(m.mem(), tmp);
    m.heap.free(tmp);
    r
}

fn frame_of_attrs(m: &Machine, a: Id) -> Rect {
    ext_get::<AttrData>(m, a).map(|d| d.frame).unwrap_or_default()
}

fn recycle(m: &mut Machine, this: Id, cell: Id) {
    remove_from_superview(m, cell);
    match ext_get::<ReusableData>(m, cell).and_then(|d| d.reuse.clone()) {
        Some(id) => cv(m, this).reuse.entry(id).or_default().push(cell),
        None => objc::release(m, cell),
    }
}

fn recycle_supplementary(m: &mut Machine, this: Id, kind: String, view: Id) {
    remove_from_superview(m, view);
    match ext_get::<ReusableData>(m, view).and_then(|d| d.reuse.clone()) {
        Some(id) => cv(m, this).supplementary_reuse.entry((kind, id)).or_default().push(view),
        None => objc::release(m, view),
    }
}

pub fn reload(m: &mut Machine, this: Id) {
    let ds = cv(m, this).data_source;
    let visible = std::mem::take(&mut cv(m, this).visible);
    for (_, c) in visible {
        recycle(m, this, c);
    }
    let shown = std::mem::take(&mut cv(m, this).visible_supplementary);
    for (kind, _, v) in shown {
        recycle_supplementary(m, this, kind, v);
    }
    let n = ask_u32(m, ds, "numberOfSectionsInCollectionView:", &[this], 1);
    let mut counts = Vec::with_capacity(n as usize);
    for s in 0..n {
        counts.push(ask_u32(m, ds, "collectionView:numberOfItemsInSection:", &[this, s], 0));
    }
    let d = cv(m, this);
    d.selected.retain(|k| counts.get(k.0 as usize).is_some_and(|c| k.1 < *c));
    d.counts = counts;
    d.loaded = true;
    relayout(m, this);
}

fn relayout(m: &mut Machine, this: Id) {
    let b = bounds_of(m, this);
    let lay = {
        let d = cv(m, this);
        d.laid_out = Size { w: b.w, h: b.h };
        d.dirty = false;
        d.layout
    };
    let old = std::mem::take(&mut cv(m, this).items);
    for (_, a) in old {
        objc::release(m, a);
    }
    let old = std::mem::take(&mut cv(m, this).supplementary);
    for (_, _, a) in old {
        objc::release(m, a);
    }
    if lay != NIL {
        msg(m, lay, "prepareLayout", &[]);
        let content: Size = ask_struct(m, lay, "collectionViewContentSize", &[]);
        scroll::data(m, this).content = content;
        let all = Rect::new(0.0, 0.0, content.w.max(b.w), content.h.max(b.h));
        let arr = msg(m, lay, "layoutAttributesForElementsInRect:", &rect_words(all));
        let list = if arr == NIL { Vec::new() } else { items_of(m, arr) };
        let mut items = Vec::with_capacity(list.len());
        let mut supplementary = Vec::new();
        for a in list {
            let Some(d) = ext_get::<AttrData>(m, a) else { continue };
            match (d.category, d.kind.clone()) {
                (0, _) => {
                    let key = d.index;
                    items.push((key, objc::retain(m, a)));
                }
                (1, Some(kind)) => {
                    let key = d.index;
                    supplementary.push((kind, key, objc::retain(m, a)));
                }
                _ => {}
            }
        }
        let d = cv(m, this);
        d.items = items;
        d.supplementary = supplementary;
    }
    layout_cells(m, this);
}

fn cell_selected(m: &Machine, c: Id) -> bool {
    ext_get::<ReusableData>(m, c).is_some_and(|d| d.selected)
}

pub fn layout_cells(m: &mut Machine, this: Id) {
    if !cv(m, this).loaded {
        reload(m, this);
        return;
    }
    let b = bounds_of(m, this);
    let (dirty, laid_out) = {
        let d = cv(m, this);
        (d.dirty, d.laid_out)
    };
    if dirty || laid_out != (Size { w: b.w, h: b.h }) {
        relayout(m, this);
        return;
    }
    let (ds, items, selected) = {
        let d = cv(m, this);
        (d.data_source, d.items.clone(), d.selected.clone())
    };
    let wanted: Vec<(Key, Id)> = items.into_iter().filter(|(_, a)| intersects(frame_of_attrs(m, *a), b)).collect();
    let visible = std::mem::take(&mut cv(m, this).visible);
    let mut keep = Vec::new();
    for (key, cell) in visible {
        if wanted.iter().any(|(k, _)| *k == key) {
            keep.push((key, cell));
        } else {
            recycle(m, this, cell);
        }
    }
    cv(m, this).visible = keep;
    for (key, a) in wanted {
        let existing = cv(m, this).visible.iter().find(|(k, _)| *k == key).map(|x| x.1);
        let cell = match existing {
            Some(c) => c,
            None => {
                let ip = index_path(m, key.0, key.1);
                let c = msg(m, ds, "collectionView:cellForItemAtIndexPath:", &[this, ip]);
                if c == NIL {
                    m.crash("UICollectionView dataSource returned a nil cell from collectionView:cellForItemAtIndexPath:");
                }
                let c = objc::retain(m, c);
                msg(m, c, "applyLayoutAttributes:", &[a]);
                let dl = cv(m, this).delegate;
                if dl != NIL && responds_to(m, dl, "collectionView:willDisplayCell:forItemAtIndexPath:") {
                    msg(m, dl, "collectionView:willDisplayCell:forItemAtIndexPath:", &[this, c, ip]);
                }
                cv(m, this).visible.push((key, c));
                c
            }
        };
        msg(m, cell, "applyLayoutAttributes:", &[a]);
        let s = selected.contains(&key);
        if cell_selected(m, cell) != s {
            msg(m, cell, "setSelected:", &[s as u32]);
        }
        add_subview(m, this, cell);
    }
    layout_supplementary(m, this, b);
}

fn layout_supplementary(m: &mut Machine, this: Id, b: Rect) {
    let (ds, all) = {
        let d = cv(m, this);
        (d.data_source, d.supplementary.clone())
    };
    let wanted: Vec<(String, Key, Id)> = all.into_iter().filter(|(_, _, a)| intersects(frame_of_attrs(m, *a), b)).collect();
    let shown = std::mem::take(&mut cv(m, this).visible_supplementary);
    let mut keep = Vec::new();
    for (kind, key, v) in shown {
        if wanted.iter().any(|(k, w, _)| *k == kind && *w == key) {
            keep.push((kind, key, v));
        } else {
            recycle_supplementary(m, this, kind, v);
        }
    }
    cv(m, this).visible_supplementary = keep;
    let ask = "collectionView:viewForSupplementaryElementOfKind:atIndexPath:";
    for (kind, key, a) in wanted {
        let existing = cv(m, this).visible_supplementary.iter().find(|(k, w, _)| *k == kind && *w == key).map(|x| x.2);
        let view = match existing {
            Some(v) => v,
            None => {
                if ds == NIL || !responds_to(m, ds, ask) {
                    continue;
                }
                let ip = index_path(m, key.0, key.1);
                let kind_str = new_autoreleased(m, &kind);
                let v = msg(m, ds, ask, &[this, kind_str, ip]);
                if v == NIL {
                    m.crash(&format!("UICollectionView dataSource returned a nil view from {ask} for kind {kind}"));
                }
                let v = objc::retain(m, v);
                let dl = cv(m, this).delegate;
                let will = "collectionView:willDisplaySupplementaryView:forElementKind:atIndexPath:";
                if dl != NIL && responds_to(m, dl, will) {
                    msg(m, dl, will, &[this, v, kind_str, ip]);
                }
                cv(m, this).visible_supplementary.push((kind, key, v));
                v
            }
        };
        msg(m, view, "applyLayoutAttributes:", &[a]);
        add_subview(m, this, view);
    }
}

fn set_selection(m: &mut Machine, this: Id, keys: Vec<Key>) {
    cv(m, this).selected = keys.clone();
    let vis = cv(m, this).visible.clone();
    for (k, c) in vis {
        let s = keys.contains(&k);
        if cell_selected(m, c) != s {
            msg(m, c, "setSelected:", &[s as u32]);
        }
    }
}

fn ask_bool(m: &mut Machine, target: Id, sel: &str, args: &[u32]) -> bool {
    ask_u32(m, target, sel, args, 1) & 0xff != 0
}

fn delegate_notify(m: &mut Machine, this: Id, sel: &str, key: Key) {
    let dl = cv(m, this).delegate;
    if dl != NIL && responds_to(m, dl, sel) {
        let ip = index_path(m, key.0, key.1);
        msg(m, dl, sel, &[this, ip]);
    }
}

fn user_select(m: &mut Machine, this: Id, key: Key) {
    if !cv(m, this).allows_selection {
        return;
    }
    let (dl, multiple, current) = {
        let d = cv(m, this);
        (d.delegate, d.allows_multiple, d.selected.clone())
    };
    let ip = index_path(m, key.0, key.1);
    if multiple && current.contains(&key) {
        if !ask_bool(m, dl, "collectionView:shouldDeselectItemAtIndexPath:", &[this, ip]) {
            return;
        }
        set_selection(m, this, current.iter().copied().filter(|k| *k != key).collect());
        delegate_notify(m, this, "collectionView:didDeselectItemAtIndexPath:", key);
        return;
    }
    if !ask_bool(m, dl, "collectionView:shouldSelectItemAtIndexPath:", &[this, ip]) {
        return;
    }
    if multiple {
        let mut next = current;
        next.push(key);
        set_selection(m, this, next);
    } else {
        let dropped: Vec<Key> = current.into_iter().filter(|k| *k != key).collect();
        set_selection(m, this, vec![key]);
        for k in dropped {
            delegate_notify(m, this, "collectionView:didDeselectItemAtIndexPath:", k);
        }
    }
    delegate_notify(m, this, "collectionView:didSelectItemAtIndexPath:", key);
}

fn item_at(m: &mut Machine, this: Id, p: Point) -> Option<Key> {
    let items = cv(m, this).items.clone();
    items.into_iter().find(|(_, a)| frame_of_attrs(m, *a).contains(p)).map(|x| x.0)
}

fn visible_cell(m: &mut Machine, this: Id, key: Key) -> Id {
    cv(m, this).visible.iter().find(|(k, _)| *k == key).map(|x| x.1).unwrap_or(NIL)
}

fn set_pressed_highlight(m: &mut Machine, this: Id, key: Key, on: bool) {
    let c = visible_cell(m, this, key);
    if c != NIL {
        msg(m, c, "setHighlighted:", &[on as u32]);
    }
    let sel = if on { "collectionView:didHighlightItemAtIndexPath:" } else { "collectionView:didUnhighlightItemAtIndexPath:" };
    delegate_notify(m, this, sel, key);
}

fn local(m: &mut Machine, this: Id, touches: Id) -> Option<Point> {
    let t = crate::foundation::set::items_of(m, touches).first().copied()?;
    let wp = m.objc.host::<super::touch::TouchData>(t).map(|d| d.location)?;
    Some(super::view::from_window(m, this, wp))
}

fn touches_began(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    let Some(p) = local(m, this, touches) else { return };
    let o = scroll::offset(m, this);
    scroll::begin_drag(m, this, Point { x: p.x - o.x, y: p.y - o.y });
    let key = item_at(m, this, p);
    let key = match key {
        Some(k) if cv(m, this).allows_selection => {
            let dl = cv(m, this).delegate;
            let ip = index_path(m, k.0, k.1);
            ask_bool(m, dl, "collectionView:shouldHighlightItemAtIndexPath:", &[this, ip]).then_some(k)
        }
        _ => None,
    };
    cv(m, this).pressed = key;
    if let Some(k) = key {
        set_pressed_highlight(m, this, k, true);
    }
}

fn touches_moved(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    let Some(p) = local(m, this, touches) else { return };
    let o = scroll::offset(m, this);
    if scroll::drag_to(m, this, Point { x: p.x - o.x, y: p.y - o.y }) {
        if let Some(k) = cv(m, this).pressed.take() {
            set_pressed_highlight(m, this, k, false);
        }
    }
}

fn touches_ended(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    let dragged = scroll::end_drag(m, this);
    if let Some(k) = cv(m, this).pressed.take() {
        set_pressed_highlight(m, this, k, false);
        if !dragged {
            user_select(m, this, k);
        }
    }
}

fn touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    scroll::end_drag(m, this);
    if let Some(k) = cv(m, this).pressed.take() {
        set_pressed_highlight(m, this, k, false);
    }
}

fn attach_layout(m: &mut Machine, this: Id, l: Id) {
    let l = objc::retain(m, l);
    let old = std::mem::replace(&mut cv(m, this).layout, l);
    if old != NIL && old != l {
        layout(m, old).collection_view = NIL;
    }
    objc::release(m, old);
    if l != NIL {
        layout(m, l).collection_view = this;
    }
    cv(m, this).dirty = true;
    set_needs_layout(m, this);
}

fn init_with_frame_layout(m: &mut Machine) {
    let (this, _sel, f, l): (Id, Sel, Rect, Id) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &rect_words(f));
    scroll::data(m, r);
    if let Some(d) = m.objc.host_mut::<ViewData>(r) {
        d.clips = true;
    }
    if m.objc.host::<ViewData>(r).is_some_and(|d| d.background == NIL) {
        let bg = super::color::new_color(m, super::color::ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 });
        if let Some(d) = m.objc.host_mut::<ViewData>(r) {
            d.background = bg;
        }
    }
    attach_layout(m, r, l);
    m.ret_u32(r);
}

fn collection_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cv(m, this).layout;
    m.ret_u32(r);
}

fn set_collection_layout(m: &mut Machine) {
    let (this, _sel, l): (Id, Sel, Id) = m.args();
    attach_layout(m, this, l);
}

fn set_collection_layout_animated(m: &mut Machine) {
    let (this, _sel, l, _animated): (Id, Sel, Id, bool) = m.args();
    attach_layout(m, this, l);
}

fn set_collection_layout_completion(m: &mut Machine) {
    let (this, _sel, l, _animated, completion): (Id, Sel, Id, bool, GuestPtr) = m.args();
    attach_layout(m, this, l);
    super::animation::schedule_completion(m, 0.0, completion);
}

fn perform_batch_updates(m: &mut Machine) {
    let (this, _sel, updates, completion): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    if updates != 0 {
        let invoke = m.mem().read_u32(updates + 12);
        m.call_guest(invoke, &[updates]);
    }
    reload(m, this);
    super::animation::schedule_completion(m, 0.0, completion);
}

fn reload_parts(m: &mut Machine) {
    let (this, _sel, _what): (Id, Sel, Id) = m.args();
    reload(m, this);
}

fn super_call(m: &mut Machine, class: &str, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, class);
    let imp = m.objc.lookup_imp(cls, s).unwrap_or_else(|| m.crash(&format!("{class} does not implement {sel}")));
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CollectionVcData {
    layout: Id,
    collection: Id,
}

fn cvc(m: &mut Machine, this: Id) -> &mut CollectionVcData {
    ext::<CollectionVcData>(m, this)
}

fn cvc_init_with_layout(m: &mut Machine) {
    let (this, _sel, l): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        let l = objc::retain(m, l);
        let old = std::mem::replace(&mut cvc(m, r).layout, l);
        objc::release(m, old);
    }
    m.ret_u32(r);
}

fn cvc_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let has_nib = m.objc.host::<super::view::ControllerData>(this).is_some_and(|c| c.nib_name != NIL) || super::nib::controller_nib_name(m, this).is_some();
    if has_nib {
        super_call(m, "UIViewController", this, "loadView", &[]);
        let v = m.objc.host::<super::view::ControllerData>(this).map(|c| c.view).unwrap_or(NIL);
        if v != NIL && objc::is_kind_of(m, v, "UICollectionView") && cvc(m, this).collection == NIL {
            let v = objc::retain(m, v);
            cvc(m, this).collection = v;
        }
        return;
    }
    let l = cvc(m, this).layout;
    if l == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "UICollectionView must be initialized with a non-nil layout parameter");
    }
    let frame = crate::uikit::screen_application_frame(m);
    let c = msg_class(m, "UICollectionView", "alloc", &[]);
    let mut args = rect_words(frame).to_vec();
    args.push(l);
    let c = msg(m, c, "initWithFrame:collectionViewLayout:", &args);
    msg(m, c, "setDataSource:", &[this]);
    msg(m, c, "setDelegate:", &[this]);
    msg(m, c, "setAutoresizingMask:", &[18]);
    msg(m, this, "setView:", &[c]);
    let old = std::mem::replace(&mut cvc(m, this).collection, c);
    objc::release(m, old);
}

fn cvc_collection_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if cvc(m, this).collection == NIL {
        msg(m, this, "view", &[]);
    }
    let r = cvc(m, this).collection;
    m.ret_u32(r);
}

fn cvc_set_collection_view(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut cvc(m, this).collection, c);
    objc::release(m, old);
    msg(m, this, "setView:", &[c]);
}

fn cvc_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = cvc(m, this).collection;
    let r = if c != NIL { msg(m, c, "collectionViewLayout", &[]) } else { cvc(m, this).layout };
    m.ret_u32(r);
}

fn cvc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<CollectionVcData>(m, this) {
        objc::release(m, d.collection);
        objc::release(m, d.layout);
    }
    super_call(m, "UIViewController", this, "dealloc", &[]);
}

fn data_source(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cv(m, this).data_source;
    m.ret_u32(r);
}

fn set_data_source(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    cv(m, this).data_source = v;
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cv(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    cv(m, this).delegate = v;
    scroll::data(m, this).delegate = v;
}

fn register(m: &mut Machine, this: Id, ident: Id, src: Option<Source>) {
    let key = to_rust(m, ident);
    let src = match src {
        Some(Source::Nib(n)) => Some(Source::Nib(objc::retain(m, n))),
        other => other,
    };
    let old = match src {
        Some(s) => cv(m, this).registered.insert(key, s),
        None => cv(m, this).registered.remove(&key),
    };
    if let Some(Source::Nib(n)) = old {
        objc::release(m, n);
    }
}

fn register_class(m: &mut Machine) {
    let (this, _sel, cls, ident): (Id, Sel, Class, Id) = m.args();
    register(m, this, ident, (cls != NIL).then_some(Source::Class(cls)));
}

fn register_nib(m: &mut Machine) {
    let (this, _sel, nib, ident): (Id, Sel, Id, Id) = m.args();
    register(m, this, ident, (nib != NIL).then_some(Source::Nib(nib)));
}

fn item_frame(m: &mut Machine, this: Id, key: Key) -> Option<Rect> {
    let a = cv(m, this).items.iter().find(|(k, _)| *k == key).map(|x| x.1)?;
    Some(frame_of_attrs(m, a))
}

fn dequeue(m: &mut Machine) {
    let (this, _sel, ident, ip): (Id, Sel, Id, Id) = m.args();
    let key = to_rust(m, ident);
    if let Some(c) = cv(m, this).reuse.get_mut(&key).and_then(|v| v.pop()) {
        msg(m, c, "prepareForReuse", &[]);
        let r = autorelease(m, c);
        m.ret_u32(r);
        return;
    }
    let frame = item_frame(m, this, path_of(m, ip)).unwrap_or_default();
    let src = cv(m, this).registered.get(&key).copied();
    let c = match src {
        Some(Source::Class(cls)) => {
            let o = msg(m, cls, "alloc", &[]);
            msg(m, o, "initWithFrame:", &rect_words(frame))
        }
        Some(Source::Nib(nib)) => {
            let arr = msg(m, nib, "instantiateWithOwner:options:", &[NIL, NIL]);
            let objs = if arr == NIL { Vec::new() } else { items_of(m, arr) };
            let found = objs.into_iter().find(|o| objc::is_kind_of(m, *o, "UICollectionReusableView"));
            match found {
                Some(c) => objc::retain(m, c),
                None => m.crash(&format!("UICollectionView nib registered for {key} holds no UICollectionReusableView")),
            }
        }
        None => m.crash(&format!("UICollectionView could not dequeue a cell with identifier {key}: no class or nib registered")),
    };
    reusable(m, c).reuse = Some(key);
    let r = autorelease(m, c);
    m.ret_u32(r);
}

fn register_supplementary(m: &mut Machine, this: Id, kind: Id, ident: Id, src: Option<Source>) {
    let key = (to_rust(m, kind), to_rust(m, ident));
    let src = match src {
        Some(Source::Nib(n)) => Some(Source::Nib(objc::retain(m, n))),
        other => other,
    };
    let old = match src {
        Some(s) => cv(m, this).supplementary_registered.insert(key, s),
        None => cv(m, this).supplementary_registered.remove(&key),
    };
    if let Some(Source::Nib(n)) = old {
        objc::release(m, n);
    }
}

fn register_supplementary_class(m: &mut Machine) {
    let (this, _sel, cls, kind, ident): (Id, Sel, Class, Id, Id) = m.args();
    register_supplementary(m, this, kind, ident, (cls != NIL).then_some(Source::Class(cls)));
}

fn register_supplementary_nib(m: &mut Machine) {
    let (this, _sel, nib, kind, ident): (Id, Sel, Id, Id, Id) = m.args();
    register_supplementary(m, this, kind, ident, (nib != NIL).then_some(Source::Nib(nib)));
}

fn supplementary_attrs(m: &mut Machine, this: Id, kind: &str, key: Key) -> Id {
    cv(m, this).supplementary.iter().find(|(k, w, _)| k == kind && *w == key).map(|x| x.2).unwrap_or(NIL)
}

fn dequeue_supplementary(m: &mut Machine) {
    let (this, _sel, kind, ident, ip): (Id, Sel, Id, Id, Id) = m.args();
    let key = (to_rust(m, kind), to_rust(m, ident));
    if let Some(v) = cv(m, this).supplementary_reuse.get_mut(&key).and_then(|v| v.pop()) {
        msg(m, v, "prepareForReuse", &[]);
        let r = autorelease(m, v);
        m.ret_u32(r);
        return;
    }
    let a = supplementary_attrs(m, this, &key.0, path_of(m, ip));
    let frame = if a == NIL { Rect::default() } else { frame_of_attrs(m, a) };
    let src = cv(m, this).supplementary_registered.get(&key).copied();
    let v = match src {
        Some(Source::Class(cls)) => {
            let o = msg(m, cls, "alloc", &[]);
            msg(m, o, "initWithFrame:", &rect_words(frame))
        }
        Some(Source::Nib(nib)) => {
            let arr = msg(m, nib, "instantiateWithOwner:options:", &[NIL, NIL]);
            let objs = if arr == NIL { Vec::new() } else { items_of(m, arr) };
            let found: Vec<Id> = objs.into_iter().filter(|o| objc::is_kind_of(m, *o, "UICollectionReusableView")).collect();
            if found.len() != 1 {
                let reason = format!("invalid nib registered for identifier ({}) - nib must contain exactly one top level object which must be a UICollectionReusableView instance", key.1);
                objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
            }
            objc::retain(m, found[0])
        }
        None => {
            let reason = format!("could not dequeue a view of kind: {} with identifier {} - must register a nib or a class for the identifier or connect a prototype cell in a storyboard", key.0, key.1);
            objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
        }
    };
    reusable(m, v).reuse = Some(key.1);
    let r = autorelease(m, v);
    m.ret_u32(r);
}

fn attrs_for_supplementary(m: &mut Machine) {
    let (this, _sel, kind, ip): (Id, Sel, Id, Id) = m.args();
    ensure_loaded(m, this);
    let kind = to_rust(m, kind);
    let key = path_of(m, ip);
    let r = supplementary_attrs(m, this, &kind, key);
    m.ret_u32(r);
}

fn supplementary_view(m: &mut Machine) {
    let (this, _sel, kind, ip): (Id, Sel, Id, Id) = m.args();
    let kind = to_rust(m, kind);
    let key = path_of(m, ip);
    let r = cv(m, this).visible_supplementary.iter().find(|(k, w, _)| *k == kind && *w == key).map(|x| x.2).unwrap_or(NIL);
    m.ret_u32(r);
}

fn visible_supplementary_views(m: &mut Machine) {
    let (this, _sel, kind): (Id, Sel, Id) = m.args();
    let kind = to_rust(m, kind);
    let views: Vec<Id> = cv(m, this).visible_supplementary.iter().filter(|(k, _, _)| *k == kind).map(|x| x.2).collect();
    let r = new_array_autoreleased(m, &views);
    m.ret_u32(r);
}

fn reload_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    reload(m, this);
}

fn layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    layout_cells(m, this);
}

fn ensure_loaded(m: &mut Machine, this: Id) {
    if !cv(m, this).loaded {
        reload(m, this);
    }
}

fn number_of_sections(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ensure_loaded(m, this);
    let r = cv(m, this).counts.len() as u32;
    m.ret_u32(r);
}

fn number_of_items(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, u32) = m.args();
    ensure_loaded(m, this);
    let r = cv(m, this).counts.get(s as usize).copied().unwrap_or(0);
    m.ret_u32(r);
}

fn cell_for_item(m: &mut Machine) {
    let (this, _sel, ip): (Id, Sel, Id) = m.args();
    let key = path_of(m, ip);
    let r = visible_cell(m, this, key);
    m.ret_u32(r);
}

fn visible_cells(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cells: Vec<Id> = cv(m, this).visible.iter().map(|x| x.1).collect();
    let r = new_array_autoreleased(m, &cells);
    m.ret_u32(r);
}

fn paths_array(m: &mut Machine, keys: &[Key]) -> Id {
    let paths: Vec<Id> = keys.iter().map(|k| index_path(m, k.0, k.1)).collect();
    new_array_autoreleased(m, &paths)
}

fn visible_paths(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys: Vec<Key> = cv(m, this).visible.iter().map(|x| x.0).collect();
    let r = paths_array(m, &keys);
    m.ret_u32(r);
}

fn selected_paths(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys = cv(m, this).selected.clone();
    let r = paths_array(m, &keys);
    m.ret_u32(r);
}

fn index_path_for_cell(m: &mut Machine) {
    let (this, _sel, cell): (Id, Sel, Id) = m.args();
    let key = cv(m, this).visible.iter().find(|(_, c)| *c == cell).map(|x| x.0);
    let r = match key {
        Some(k) => index_path(m, k.0, k.1),
        None => NIL,
    };
    m.ret_u32(r);
}

fn index_path_for_point(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let r = match item_at(m, this, p) {
        Some(k) => index_path(m, k.0, k.1),
        None => NIL,
    };
    m.ret_u32(r);
}

fn attrs_for_item(m: &mut Machine) {
    let (this, _sel, ip): (Id, Sel, Id) = m.args();
    let key = path_of(m, ip);
    let r = cv(m, this).items.iter().find(|(k, _)| *k == key).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

fn select_item(m: &mut Machine) {
    let (this, _sel, ip, _animated, position): (Id, Sel, Id, bool, u32) = m.args();
    if ip == NIL {
        set_selection(m, this, Vec::new());
        return;
    }
    let key = path_of(m, ip);
    let mut next = if cv(m, this).allows_multiple { cv(m, this).selected.clone() } else { Vec::new() };
    if !next.contains(&key) {
        next.push(key);
    }
    set_selection(m, this, next);
    if position != 0 {
        scroll_to(m, this, key, position);
    }
}

fn deselect_item(m: &mut Machine) {
    let (this, _sel, ip, _animated): (Id, Sel, Id, bool) = m.args();
    let key = path_of(m, ip);
    let next: Vec<Key> = cv(m, this).selected.iter().copied().filter(|k| *k != key).collect();
    set_selection(m, this, next);
}

fn scroll_to(m: &mut Machine, this: Id, key: Key, position: u32) {
    ensure_loaded(m, this);
    let Some(r) = item_frame(m, this, key) else { return };
    let b = bounds_of(m, this);
    let content = scroll::data(m, this).content;
    let y = if position & 1 != 0 {
        r.y
    } else if position & 2 != 0 {
        r.y + r.h / 2.0 - b.h / 2.0
    } else if position & 4 != 0 {
        r.y + r.h - b.h
    } else {
        b.y
    };
    let x = if position & 8 != 0 {
        r.x
    } else if position & 16 != 0 {
        r.x + r.w / 2.0 - b.w / 2.0
    } else if position & 32 != 0 {
        r.x + r.w - b.w
    } else {
        b.x
    };
    let p = Point { x: x.clamp(0.0, (content.w - b.w).max(0.0)), y: y.clamp(0.0, (content.h - b.h).max(0.0)) };
    scroll::set_offset(m, this, p);
    layout_cells(m, this);
}

fn scroll_to_item(m: &mut Machine) {
    let (this, _sel, ip, position, _animated): (Id, Sel, Id, u32, bool) = m.args();
    let key = path_of(m, ip);
    scroll_to(m, this, key, position);
}

fn allows_selection(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cv(m, this).allows_selection;
    m.ret_bool(r);
}

fn set_allows_selection(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    cv(m, this).allows_selection = v;
}

fn allows_multiple(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cv(m, this).allows_multiple;
    m.ret_bool(r);
}

fn set_allows_multiple(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    cv(m, this).allows_multiple = v;
}

fn collection_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<CollectionData>(m, this) {
        if d.layout != NIL {
            layout(m, d.layout).collection_view = NIL;
        }
        let mut all: Vec<Id> = d.visible.iter().map(|x| x.1).collect();
        all.extend(d.items.iter().map(|x| x.1));
        all.extend(d.supplementary.iter().map(|x| x.2));
        all.extend(d.visible_supplementary.iter().map(|x| x.2));
        for v in d.reuse.values().chain(d.supplementary_reuse.values()) {
            all.extend(v.iter().copied());
        }
        all.extend(d.registered.values().chain(d.supplementary_registered.values()).filter_map(|s| match s {
            Source::Nib(n) => Some(*n),
            Source::Class(_) => None,
        }));
        all.push(d.layout);
        crate::foundation::util::release_all(m, &all);
    }
    ext_take::<scroll::ScrollData>(m, this);
    scroll::call_view(m, this, "dealloc", &[]);
}

fn invalidate(m: &mut Machine, l: Id) {
    let c = layout(m, l).collection_view;
    if c != NIL {
        cv(m, c).dirty = true;
        set_needs_layout(m, c);
    }
}

fn layout_collection_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layout(m, this).collection_view;
    m.ret_u32(r);
}

fn layout_prepare(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn layout_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    invalidate(m, this);
}

fn layout_content_size(m: &mut Machine) {
    let (dest, (_this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    m.ret_struct(dest, Size::default());
}

fn layout_elements_in_rect(m: &mut Machine) {
    let (_this, _sel, _r): (Id, Sel, Rect) = m.args();
    m.ret_u32(NIL);
}

fn layout_item_attrs(m: &mut Machine) {
    let (_this, _sel, _ip): (Id, Sel, Id) = m.args();
    m.ret_u32(NIL);
}

fn layout_supplementary_attrs(m: &mut Machine) {
    let (_this, _sel, _kind, _ip): (Id, Sel, Id, Id) = m.args();
    m.ret_u32(NIL);
}

fn layout_should_invalidate(m: &mut Machine) {
    let (_this, _sel, _r): (Id, Sel, Rect) = m.args();
    m.ret_bool(false);
}

fn layout_attributes_class(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = objc::class_named(m, "UICollectionViewLayoutAttributes");
    m.ret_u32(r);
}

fn layout_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext_take::<LayoutData>(m, this);
    free_object(m, this);
}

fn ask_insets(m: &mut Machine, dl: Id, args: &[u32]) -> Option<Insets> {
    let sel = "collectionView:layout:insetForSectionAtIndex:";
    if dl != NIL && responds_to(m, dl, sel) {
        Some(ask_struct(m, dl, sel, args))
    } else {
        None
    }
}

fn prepare_flow(m: &mut Machine, this: Id) {
    let c = layout(m, this).collection_view;
    if c == NIL {
        return;
    }
    let (dl, counts) = {
        let d = cv(m, c);
        (d.delegate, d.counts.clone())
    };
    let (item, line, inter, inset, horizontal, header_size, footer_size) = {
        let l = layout(m, this);
        (l.item_size, l.line, l.interitem, l.inset, l.horizontal, l.header_size, l.footer_size)
    };
    let thickness = |s: Size| if horizontal { s.w } else { s.h };
    let per_item = dl != NIL && responds_to(m, dl, "collectionView:layout:sizeForItemAtIndexPath:");
    let mut sections = Vec::with_capacity(counts.len());
    for (s, n) in counts.iter().enumerate() {
        let s = s as u32;
        let sec = FlowSection {
            inset: ask_insets(m, dl, &[c, this, s]).unwrap_or(inset),
            line: ask_f32(m, dl, "collectionView:layout:minimumLineSpacingForSectionAtIndex:", &[c, this, s]).unwrap_or(line),
            interitem: ask_f32(m, dl, "collectionView:layout:minimumInteritemSpacingForSectionAtIndex:", &[c, this, s]).unwrap_or(inter),
            header: thickness(ask_size(m, dl, "collectionView:layout:referenceSizeForHeaderInSection:", &[c, this, s]).unwrap_or(header_size)),
            footer: thickness(ask_size(m, dl, "collectionView:layout:referenceSizeForFooterInSection:", &[c, this, s]).unwrap_or(footer_size)),
        };
        let mut sizes = Vec::with_capacity(*n as usize);
        for i in 0..*n {
            sizes.push(if per_item {
                let ip = index_path(m, s, i);
                ask_struct(m, dl, "collectionView:layout:sizeForItemAtIndexPath:", &[c, this, ip])
            } else {
                item
            });
        }
        sections.push((sec, sizes));
    }
    let b = bounds_of(m, c);
    let (out, content) = flow_frames(&sections, Size { w: b.w, h: b.h }, horizontal);
    let l = layout(m, this);
    l.headers = out.iter().map(|o| o.header).collect();
    l.footers = out.iter().map(|o| o.footer).collect();
    l.frames = out.into_iter().map(|o| o.items).collect();
    l.content = content;
}

fn ask_size(m: &mut Machine, dl: Id, sel: &str, args: &[u32]) -> Option<Size> {
    if dl != NIL && responds_to(m, dl, sel) {
        Some(ask_struct(m, dl, sel, args))
    } else {
        None
    }
}

fn new_supplementary_attrs(m: &mut Machine, lay: Id, kind: &str, section: u32, frame: Rect) -> Id {
    let lc = objc::isa(m, lay);
    let cls = msg(m, lc, "layoutAttributesClass", &[]);
    let ip = index_path(m, section, 0);
    let k = new_autoreleased(m, kind);
    let a = msg(m, cls, "layoutAttributesForSupplementaryViewOfKind:withIndexPath:", &[k, ip]);
    msg(m, a, "setFrame:", &rect_words(frame));
    a
}

fn section_bands(m: &mut Machine, lay: Id, kind: &str) -> Vec<Rect> {
    let l = layout(m, lay);
    match kind {
        HEADER_KIND => l.headers.clone(),
        FOOTER_KIND => l.footers.clone(),
        _ => Vec::new(),
    }
}

fn band_shown(r: Rect) -> bool {
    r.w > 0.0 && r.h > 0.0
}

fn new_attrs(m: &mut Machine, lay: Id, key: Key, frame: Rect) -> Id {
    let lc = objc::isa(m, lay);
    let cls = msg(m, lc, "layoutAttributesClass", &[]);
    let ip = index_path(m, key.0, key.1);
    let a = msg(m, cls, "layoutAttributesForCellWithIndexPath:", &[ip]);
    msg(m, a, "setFrame:", &rect_words(frame));
    a
}

fn flow_prepare(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    prepare_flow(m, this);
}

fn flow_content_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = layout(m, this).content;
    m.ret_struct(dest, r);
}

fn flow_elements_in_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let (frames, headers, footers) = {
        let l = layout(m, this);
        (l.frames.clone(), l.headers.clone(), l.footers.clone())
    };
    let mut out = Vec::new();
    for (s, sec) in frames.iter().enumerate() {
        if let Some(h) = headers.get(s).copied().filter(|h| band_shown(*h) && intersects(*h, r)) {
            out.push(new_supplementary_attrs(m, this, HEADER_KIND, s as u32, h));
        }
        for (i, f) in sec.iter().enumerate() {
            if intersects(*f, r) {
                out.push(new_attrs(m, this, (s as u32, i as u32), *f));
            }
        }
        if let Some(f) = footers.get(s).copied().filter(|f| band_shown(*f) && intersects(*f, r)) {
            out.push(new_supplementary_attrs(m, this, FOOTER_KIND, s as u32, f));
        }
    }
    let a = new_array_autoreleased(m, &out);
    m.ret_u32(a);
}

fn flow_item_attrs(m: &mut Machine) {
    let (this, _sel, ip): (Id, Sel, Id) = m.args();
    let key = path_of(m, ip);
    let f = layout(m, this).frames.get(key.0 as usize).and_then(|s| s.get(key.1 as usize)).copied();
    let r = match f {
        Some(f) => new_attrs(m, this, key, f),
        None => NIL,
    };
    m.ret_u32(r);
}

fn flow_supplementary_attrs(m: &mut Machine) {
    let (this, _sel, kind, ip): (Id, Sel, Id, Id) = m.args();
    let kind = to_rust(m, kind);
    let (section, _) = path_of(m, ip);
    let band = section_bands(m, this, &kind).get(section as usize).copied().filter(|b| band_shown(*b));
    let r = match band {
        Some(f) => new_supplementary_attrs(m, this, &kind, section, f),
        None => NIL,
    };
    m.ret_u32(r);
}

fn flow_header_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = layout(m, this).header_size;
    m.ret_struct(dest, r);
}

fn flow_set_header_size(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Size) = m.args();
    layout(m, this).header_size = v;
    invalidate(m, this);
}

fn flow_footer_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = layout(m, this).footer_size;
    m.ret_struct(dest, r);
}

fn flow_set_footer_size(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Size) = m.args();
    layout(m, this).footer_size = v;
    invalidate(m, this);
}

fn flow_should_invalidate(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let c = layout(m, this).collection_view;
    let b = if c == NIL { r } else { bounds_of(m, c) };
    m.ret_bool(b.w != r.w || b.h != r.h);
}

fn flow_item_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = layout(m, this).item_size;
    m.ret_struct(dest, r);
}

fn flow_set_item_size(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Size) = m.args();
    layout(m, this).item_size = v;
    invalidate(m, this);
}

fn flow_line(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layout(m, this).line;
    m.ret_f32(r);
}

fn flow_set_line(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    layout(m, this).line = v;
    invalidate(m, this);
}

fn flow_interitem(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layout(m, this).interitem;
    m.ret_f32(r);
}

fn flow_set_interitem(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    layout(m, this).interitem = v;
    invalidate(m, this);
}

fn flow_inset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = layout(m, this).inset;
    m.ret_struct(dest, r);
}

fn flow_set_inset(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Insets) = m.args();
    layout(m, this).inset = v;
    invalidate(m, this);
}

fn flow_direction(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = layout(m, this).horizontal as u32;
    m.ret_u32(r);
}

fn flow_set_direction(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    layout(m, this).horizontal = v == 1;
    invalidate(m, this);
}

fn attrs_for_cell(m: &mut Machine) {
    let (cls, _sel, ip): (Class, Sel, Id) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    let key = path_of(m, ip);
    attrs(m, o).index = key;
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn attrs_for_supplementary_kind(m: &mut Machine) {
    let (cls, _sel, kind, ip): (Class, Sel, Id, Id) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    let key = path_of(m, ip);
    let kind = to_rust(m, kind);
    let a = attrs(m, o);
    a.index = key;
    a.category = 1;
    a.kind = Some(kind);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn attrs_frame(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = attrs(m, this).frame;
    m.ret_struct(dest, r);
}

fn attrs_set_frame(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Rect) = m.args();
    attrs(m, this).frame = v;
}

fn attrs_center(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let f = attrs(m, this).frame;
    m.ret_struct(dest, Point { x: f.x + f.w / 2.0, y: f.y + f.h / 2.0 });
}

fn attrs_set_center(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let a = attrs(m, this);
    a.frame.x = p.x - a.frame.w / 2.0;
    a.frame.y = p.y - a.frame.h / 2.0;
}

fn attrs_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let f = attrs(m, this).frame;
    m.ret_struct(dest, Size { w: f.w, h: f.h });
}

fn attrs_set_size(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Size) = m.args();
    let a = attrs(m, this);
    let cx = a.frame.x + a.frame.w / 2.0;
    let cy = a.frame.y + a.frame.h / 2.0;
    a.frame = Rect::new(cx - s.w / 2.0, cy - s.h / 2.0, s.w, s.h);
}

fn attrs_index_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let k = attrs(m, this).index;
    let r = index_path(m, k.0, k.1);
    m.ret_u32(r);
}

fn attrs_set_index_path(m: &mut Machine) {
    let (this, _sel, ip): (Id, Sel, Id) = m.args();
    let k = path_of(m, ip);
    attrs(m, this).index = k;
}

fn attrs_alpha(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = attrs(m, this).alpha;
    m.ret_f32(r);
}

fn attrs_set_alpha(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    attrs(m, this).alpha = v;
}

fn attrs_hidden(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = attrs(m, this).hidden;
    m.ret_bool(r);
}

fn attrs_set_hidden(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    attrs(m, this).hidden = v;
}

fn attrs_z(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = attrs(m, this).z;
    m.ret_i32(r);
}

fn attrs_set_z(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    attrs(m, this).z = v;
}

fn attrs_category(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = attrs(m, this).category;
    m.ret_u32(r);
}

fn attrs_kind(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let k = attrs(m, this).kind.clone();
    let r = match k {
        Some(s) => new_autoreleased(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn attrs_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let d = attrs(m, this).clone();
    let cls = objc::isa(m, this);
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    *attrs(m, o) = d;
    m.ret_u32(o);
}

fn attrs_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext_take::<AttrData>(m, this);
    free_object(m, this);
}

fn reusable_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = ext_get::<ReusableData>(m, this).and_then(|d| d.reuse.clone());
    let r = match s {
        Some(s) => new_autoreleased(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn reusable_prepare(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn reusable_apply(m: &mut Machine) {
    let (this, _sel, a): (Id, Sel, Id) = m.args();
    let Some(d) = ext_get::<AttrData>(m, a).cloned() else { return };
    set_frame(m, this, d.frame);
    msg(m, this, "setAlpha:", &[d.alpha.to_bits()]);
    msg(m, this, "setHidden:", &[d.hidden as u32]);
}

fn reusable_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ReusableData>(m, this) {
        crate::foundation::util::release_all(m, &[d.content_view, d.background_view, d.selected_background_view]);
    }
    scroll::call_view(m, this, "dealloc", &[]);
}

fn add_content_view(m: &mut Machine, this: Id) {
    let b = bounds_of(m, this);
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &rect_words(b));
    msg(m, v, "setAutoresizingMask:", &[18]);
    add_subview(m, this, v);
    reusable(m, this).content_view = v;
}

fn cell_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &rect_words(f));
    add_content_view(m, r);
    m.ret_u32(r);
}

fn cell_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    let content = crate::foundation::coder::decode_object(m, c, "UIContentView");
    let reuse = crate::foundation::coder::decode_string(m, c, "UIReuseIdentifier");
    if content == NIL {
        add_content_view(m, this);
    } else {
        let content = objc::retain(m, content);
        reusable(m, this).content_view = content;
    }
    reusable(m, this).reuse = reuse;
    m.ret_u32(this);
}

fn cell_content_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reusable(m, this).content_view;
    m.ret_u32(r);
}

fn cell_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = bounds_of(m, this);
    let full = Rect::new(0.0, 0.0, b.w, b.h);
    let (content, bg, sbg, on) = {
        let d = reusable(m, this);
        (d.content_view, d.background_view, d.selected_background_view, d.selected || d.highlighted)
    };
    let mut index = 0u32;
    for v in [bg, sbg] {
        if v != NIL {
            set_frame(m, v, full);
            msg(m, this, "insertSubview:atIndex:", &[v, index]);
            index += 1;
        }
    }
    if sbg != NIL {
        msg(m, sbg, "setHidden:", &[!on as u32]);
    }
    if content != NIL {
        set_frame(m, content, full);
    }
}

fn set_cell_flag(m: &mut Machine, this: Id, selected: bool, v: bool) {
    let d = reusable(m, this);
    if selected {
        d.selected = v;
    } else {
        d.highlighted = v;
    }
    set_needs_layout(m, this);
}

fn cell_is_selected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reusable(m, this).selected;
    m.ret_bool(r);
}

fn cell_set_selected(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    set_cell_flag(m, this, true, v);
}

fn cell_is_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = reusable(m, this).highlighted;
    m.ret_bool(r);
}

fn cell_set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    set_cell_flag(m, this, false, v);
}

fn cell_prepare(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    set_cell_flag(m, this, true, false);
    set_cell_flag(m, this, false, false);
}

macro_rules! cell_view {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = reusable(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut reusable(m, this).$field, v);
            if old != NIL && old != v {
                remove_from_superview(m, old);
            }
            objc::release(m, old);
            set_needs_layout(m, this);
        }
    };
}

cell_view!(cell_background_view, cell_set_background_view, background_view);
cell_view!(cell_selected_background_view, cell_set_selected_background_view, selected_background_view);

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UICollectionView",
        superclass: Some("UIScrollView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:collectionViewLayout:", init_with_frame_layout),
            ("collectionViewLayout", collection_layout),
            ("setCollectionViewLayout:", set_collection_layout),
            ("setCollectionViewLayout:animated:", set_collection_layout_animated),
            ("setCollectionViewLayout:animated:completion:", set_collection_layout_completion),
            ("performBatchUpdates:completion:", perform_batch_updates),
            ("reloadItemsAtIndexPaths:", reload_parts),
            ("reloadSections:", reload_parts),
            ("insertItemsAtIndexPaths:", reload_parts),
            ("deleteItemsAtIndexPaths:", reload_parts),
            ("insertSections:", reload_parts),
            ("deleteSections:", reload_parts),
            ("dataSource", data_source),
            ("setDataSource:", set_data_source),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("registerClass:forCellWithReuseIdentifier:", register_class),
            ("registerNib:forCellWithReuseIdentifier:", register_nib),
            ("dequeueReusableCellWithReuseIdentifier:forIndexPath:", dequeue),
            ("registerClass:forSupplementaryViewOfKind:withReuseIdentifier:", register_supplementary_class),
            ("registerNib:forSupplementaryViewOfKind:withReuseIdentifier:", register_supplementary_nib),
            ("dequeueReusableSupplementaryViewOfKind:withReuseIdentifier:forIndexPath:", dequeue_supplementary),
            ("layoutAttributesForSupplementaryElementOfKind:atIndexPath:", attrs_for_supplementary),
            ("supplementaryViewForElementKind:atIndexPath:", supplementary_view),
            ("visibleSupplementaryViewsOfKind:", visible_supplementary_views),
            ("reloadData", reload_data),
            ("layoutSubviews", layout_subviews),
            ("numberOfSections", number_of_sections),
            ("numberOfItemsInSection:", number_of_items),
            ("cellForItemAtIndexPath:", cell_for_item),
            ("visibleCells", visible_cells),
            ("indexPathsForVisibleItems", visible_paths),
            ("indexPathsForSelectedItems", selected_paths),
            ("indexPathForCell:", index_path_for_cell),
            ("indexPathForItemAtPoint:", index_path_for_point),
            ("layoutAttributesForItemAtIndexPath:", attrs_for_item),
            ("selectItemAtIndexPath:animated:scrollPosition:", select_item),
            ("deselectItemAtIndexPath:animated:", deselect_item),
            ("scrollToItemAtIndexPath:atScrollPosition:animated:", scroll_to_item),
            ("allowsSelection", allows_selection),
            ("setAllowsSelection:", set_allows_selection),
            ("allowsMultipleSelection", allows_multiple),
            ("setAllowsMultipleSelection:", set_allows_multiple),
            ("touchesBegan:withEvent:", touches_began),
            ("touchesMoved:withEvent:", touches_moved),
            ("touchesEnded:withEvent:", touches_ended),
            ("touchesCancelled:withEvent:", touches_cancelled),
            ("dealloc", collection_dealloc),
        ],
    },
    ClassTemplate {
        name: "UICollectionReusableView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("reuseIdentifier", reusable_identifier),
            ("prepareForReuse", reusable_prepare),
            ("applyLayoutAttributes:", reusable_apply),
            ("dealloc", reusable_dealloc),
        ],
    },
    ClassTemplate {
        name: "UICollectionViewCell",
        superclass: Some("UICollectionReusableView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", cell_init_with_frame),
            ("initWithCoder:", cell_init_with_coder),
            ("contentView", cell_content_view),
            ("backgroundView", cell_background_view),
            ("setBackgroundView:", cell_set_background_view),
            ("selectedBackgroundView", cell_selected_background_view),
            ("setSelectedBackgroundView:", cell_set_selected_background_view),
            ("isSelected", cell_is_selected),
            ("setSelected:", cell_set_selected),
            ("isHighlighted", cell_is_highlighted),
            ("setHighlighted:", cell_set_highlighted),
            ("prepareForReuse", cell_prepare),
            ("layoutSubviews", cell_layout),
        ],
    },
    ClassTemplate {
        name: "UICollectionViewLayout",
        superclass: Some("NSObject"),
        class_methods: &[("layoutAttributesClass", layout_attributes_class)],
        instance_methods: &[
            ("collectionView", layout_collection_view),
            ("prepareLayout", layout_prepare),
            ("invalidateLayout", layout_invalidate),
            ("collectionViewContentSize", layout_content_size),
            ("layoutAttributesForElementsInRect:", layout_elements_in_rect),
            ("layoutAttributesForItemAtIndexPath:", layout_item_attrs),
            ("layoutAttributesForSupplementaryViewOfKind:atIndexPath:", layout_supplementary_attrs),
            ("shouldInvalidateLayoutForBoundsChange:", layout_should_invalidate),
            ("dealloc", layout_dealloc),
        ],
    },
    ClassTemplate {
        name: "UICollectionViewFlowLayout",
        superclass: Some("UICollectionViewLayout"),
        class_methods: &[],
        instance_methods: &[
            ("prepareLayout", flow_prepare),
            ("collectionViewContentSize", flow_content_size),
            ("layoutAttributesForElementsInRect:", flow_elements_in_rect),
            ("layoutAttributesForItemAtIndexPath:", flow_item_attrs),
            ("layoutAttributesForSupplementaryViewOfKind:atIndexPath:", flow_supplementary_attrs),
            ("shouldInvalidateLayoutForBoundsChange:", flow_should_invalidate),
            ("headerReferenceSize", flow_header_size),
            ("setHeaderReferenceSize:", flow_set_header_size),
            ("footerReferenceSize", flow_footer_size),
            ("setFooterReferenceSize:", flow_set_footer_size),
            ("itemSize", flow_item_size),
            ("setItemSize:", flow_set_item_size),
            ("minimumLineSpacing", flow_line),
            ("setMinimumLineSpacing:", flow_set_line),
            ("minimumInteritemSpacing", flow_interitem),
            ("setMinimumInteritemSpacing:", flow_set_interitem),
            ("sectionInset", flow_inset),
            ("setSectionInset:", flow_set_inset),
            ("scrollDirection", flow_direction),
            ("setScrollDirection:", flow_set_direction),
        ],
    },
    ClassTemplate {
        name: "UICollectionViewLayoutAttributes",
        superclass: Some("NSObject"),
        class_methods: &[("layoutAttributesForCellWithIndexPath:", attrs_for_cell), ("layoutAttributesForSupplementaryViewOfKind:withIndexPath:", attrs_for_supplementary_kind)],
        instance_methods: &[
            ("frame", attrs_frame),
            ("setFrame:", attrs_set_frame),
            ("center", attrs_center),
            ("setCenter:", attrs_set_center),
            ("size", attrs_size),
            ("setSize:", attrs_set_size),
            ("indexPath", attrs_index_path),
            ("setIndexPath:", attrs_set_index_path),
            ("alpha", attrs_alpha),
            ("setAlpha:", attrs_set_alpha),
            ("isHidden", attrs_hidden),
            ("setHidden:", attrs_set_hidden),
            ("zIndex", attrs_z),
            ("setZIndex:", attrs_set_z),
            ("representedElementCategory", attrs_category),
            ("representedElementKind", attrs_kind),
            ("copyWithZone:", attrs_copy),
            ("dealloc", attrs_dealloc),
        ],
    },
    ClassTemplate {
        name: "UICollectionViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCollectionViewLayout:", cvc_init_with_layout),
            ("loadView", cvc_load_view),
            ("collectionView", cvc_collection_view),
            ("setCollectionView:", cvc_set_collection_view),
            ("collectionViewLayout", cvc_layout),
            ("dealloc", cvc_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn flow_frames_wrap_and_justify_lines() {
        let sec = FlowSection { inset: Insets { top: 5.0, left: 10.0, bottom: 5.0, right: 10.0 }, line: 10.0, interitem: 10.0, ..Default::default() };
        let sizes = vec![Size { w: 50.0, h: 50.0 }; 5];
        let (frames, content) = flow_frames(&[(sec, sizes)], Size { w: 200.0, h: 400.0 }, false);
        assert_eq!(frames[0].items[0], Rect::new(10.0, 5.0, 50.0, 50.0));
        assert_eq!(frames[0].items[1], Rect::new(75.0, 5.0, 50.0, 50.0));
        assert_eq!(frames[0].items[2], Rect::new(140.0, 5.0, 50.0, 50.0));
        assert_eq!(frames[0].items[3], Rect::new(10.0, 65.0, 50.0, 50.0));
        assert_eq!(frames[0].items[4], Rect::new(140.0, 65.0, 50.0, 50.0));
        assert_eq!(content, Size { w: 200.0, h: 120.0 });
        let (h, hc) = flow_frames(&[(FlowSection { line: 10.0, interitem: 10.0, ..Default::default() }, vec![Size { w: 40.0, h: 60.0 }; 3])], Size { w: 300.0, h: 100.0 }, true);
        assert_eq!(h[0].items[0], Rect::new(0.0, 20.0, 40.0, 60.0));
        assert_eq!(h[0].items[2], Rect::new(100.0, 20.0, 40.0, 60.0));
        assert_eq!(hc, Size { w: 140.0, h: 100.0 });
    }

    #[test]
    fn flow_frames_put_headers_before_and_footers_after_each_section() {
        let sec = FlowSection { inset: Insets { top: 5.0, left: 0.0, bottom: 5.0, right: 0.0 }, line: 10.0, interitem: 10.0, header: 30.0, footer: 20.0 };
        let (out, content) = flow_frames(&[(sec, vec![Size { w: 50.0, h: 50.0 }; 2]), (sec, vec![Size { w: 50.0, h: 50.0 }])], Size { w: 200.0, h: 400.0 }, false);
        assert_eq!(out[0].header, Rect::new(0.0, 0.0, 200.0, 30.0));
        assert_eq!(out[0].items[0].y, 35.0);
        assert_eq!(out[0].footer, Rect::new(0.0, 90.0, 200.0, 20.0));
        assert_eq!(out[1].header, Rect::new(0.0, 110.0, 200.0, 30.0));
        assert_eq!(out[1].footer, Rect::new(0.0, 200.0, 200.0, 20.0));
        assert_eq!(content, Size { w: 200.0, h: 220.0 });
        let (side, _) = flow_frames(&[(FlowSection { header: 40.0, ..Default::default() }, vec![Size { w: 50.0, h: 50.0 }])], Size { w: 300.0, h: 100.0 }, true);
        assert_eq!(side[0].header, Rect::new(0.0, 0.0, 40.0, 100.0));
        assert_eq!(side[0].items[0].x, 40.0);
        assert_eq!(side[0].footer.w, 0.0);
    }

    #[test]
    fn collection_view_lays_out_and_selects_registered_cells() {
        let mut b = Bench::new();
        let ds = b.class_msg("NSObject", "new", &[]);
        let l = b.class_msg("UICollectionViewFlowLayout", "new", &[]);
        let v = b.class_msg("UICollectionView", "alloc", &[]);
        let v = b.msg(v, "initWithFrame:collectionViewLayout:", &[0, 0, 200f32.to_bits(), 100f32.to_bits(), l]);
        assert_eq!(b.msg(l, "collectionView", &[]), v);
        let cell_cls = objc::class_named(&b.m, "UICollectionViewCell");
        let ident = b.string("cell");
        b.msg(v, "registerClass:forCellWithReuseIdentifier:", &[cell_cls, ident]);
        let ip = index_path(&mut b.m, 0, 3);
        let c = b.msg(v, "dequeueReusableCellWithReuseIdentifier:forIndexPath:", &[ident, ip]);
        assert!(objc::is_kind_of(&b.m, c, "UICollectionViewCell"));
        assert_ne!(b.msg(c, "contentView", &[]), NIL);
        let rid = b.msg(c, "reuseIdentifier", &[]);
        assert_eq!(b.to_string(rid).as_deref(), Some("cell"));
        cv(&mut b.m, v).data_source = ds;
        cv(&mut b.m, v).counts = vec![7];
        b.msg(l, "prepareLayout", &[]);
        let frames = layout(&mut b.m, l).frames.clone();
        assert_eq!(frames[0].len(), 7);
        assert_eq!(layout(&mut b.m, l).headers, vec![Rect::new(0.0, 0.0, 200.0, 0.0)]);
        assert_eq!(frames[0][1], Rect::new(75.0, 0.0, 50.0, 50.0));
        assert_eq!(frames[0][6], Rect::new(75.0, 120.0, 50.0, 50.0));
        assert_eq!(layout(&mut b.m, l).content, Size { w: 200.0, h: 170.0 });
        let arr = b.msg(l, "layoutAttributesForElementsInRect:", &[0, 0, 200f32.to_bits(), 100f32.to_bits()]);
        let visible = items_of(&mut b.m, arr);
        assert_eq!(visible.len(), 6);
        assert_eq!(ext_get::<AttrData>(&b.m, visible[3]).map(|a| (a.index, a.frame)), Some(((0, 3), Rect::new(0.0, 60.0, 50.0, 50.0))));
        b.msg(l, "setHeaderReferenceSize:", &[0, 24f32.to_bits()]);
        b.msg(l, "prepareLayout", &[]);
        let head_kind = b.string(HEADER_KIND);
        let first = index_path(&mut b.m, 0, 0);
        let ha = b.msg(l, "layoutAttributesForSupplementaryViewOfKind:atIndexPath:", &[head_kind, first]);
        assert_eq!(ext_get::<AttrData>(&b.m, ha).map(|a| (a.category, a.kind.clone(), a.frame)), Some((1, Some(HEADER_KIND.to_string()), Rect::new(0.0, 0.0, 200.0, 24.0))));
        let foot_kind = b.string(FOOTER_KIND);
        assert_eq!(b.msg(l, "layoutAttributesForSupplementaryViewOfKind:atIndexPath:", &[foot_kind, first]), NIL);
        let all = b.msg(l, "layoutAttributesForElementsInRect:", &[0, 0, 200f32.to_bits(), 100f32.to_bits()]);
        let all = items_of(&mut b.m, all);
        assert_eq!(ext_get::<AttrData>(&b.m, all[0]).map(|a| a.category), Some(1));
        let view_cls = objc::class_named(&b.m, "UICollectionReusableView");
        let head_id = b.string("head");
        b.msg(v, "registerClass:forSupplementaryViewOfKind:withReuseIdentifier:", &[view_cls, head_kind, head_id]);
        let hv = b.msg(v, "dequeueReusableSupplementaryViewOfKind:withReuseIdentifier:forIndexPath:", &[head_kind, head_id, first]);
        assert!(objc::is_kind_of(&b.m, hv, "UICollectionReusableView"));
        let hid = b.msg(hv, "reuseIdentifier", &[]);
        assert_eq!(b.to_string(hid).as_deref(), Some("head"));
        let sel_ip = index_path(&mut b.m, 0, 2);
        b.msg(v, "selectItemAtIndexPath:animated:scrollPosition:", &[sel_ip, 0, 0]);
        assert_eq!(cv(&mut b.m, v).selected, vec![(0, 2)]);
        b.msg(v, "deselectItemAtIndexPath:animated:", &[sel_ip, 0]);
        assert!(cv(&mut b.m, v).selected.is_empty());
    }
}

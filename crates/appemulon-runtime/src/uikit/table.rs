use super::geometry::{Point, Rect, Size};
use super::scroll;
use super::view::{add_subview, bounds_of, remove_from_superview, set_frame, set_needs_display, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::coder;
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, alloc_object, autorelease, msg, msg_class, responds_to, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct IndexPathData(pub Vec<u32>);

fn new_index_path(m: &mut Machine, cls: Class, v: Vec<u32>) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, IndexPathData(v));
    autorelease(m, o)
}

pub fn index_path(m: &mut Machine, section: u32, row: u32) -> Id {
    let cls = objc::class_named(m, "NSIndexPath");
    new_index_path(m, cls, vec![section, row])
}

pub fn path_of(m: &Machine, p: Id) -> (u32, u32) {
    match m.objc.host::<IndexPathData>(p) {
        Some(d) => (d.0.first().copied().unwrap_or(0), d.0.get(1).copied().unwrap_or(0)),
        None => (0, 0),
    }
}

fn ip_for_row(m: &mut Machine) {
    let (cls, _sel, row, section): (Class, Sel, u32, u32) = m.args();
    let r = new_index_path(m, cls, vec![section, row]);
    m.ret_u32(r);
}

fn ip_with_index(m: &mut Machine) {
    let (cls, _sel, i): (Class, Sel, u32) = m.args();
    let r = new_index_path(m, cls, vec![i]);
    m.ret_u32(r);
}

fn ip_with_indexes(m: &mut Machine) {
    let (cls, _sel, p, n): (Class, Sel, GuestPtr, u32) = m.args();
    let v = (0..n).map(|i| m.mem().read_u32(p + i * 4)).collect();
    let r = new_index_path(m, cls, v);
    m.ret_u32(r);
}

fn ip_init_with_indexes(m: &mut Machine) {
    let (this, _sel, p, n): (Id, Sel, GuestPtr, u32) = m.args();
    let v = (0..n).map(|i| m.mem().read_u32(p + i * 4)).collect();
    m.objc.set_host(this, IndexPathData(v));
    m.ret_u32(this);
}

fn ip_init_with_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    m.objc.set_host(this, IndexPathData(vec![i]));
    m.ret_u32(this);
}

fn ip_by_adding_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let mut v = ip_values(m, this);
    v.push(i);
    let cls = objc::isa(m, this);
    let r = new_index_path(m, cls, v);
    m.ret_u32(r);
}

fn ip_by_removing_last_index(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut v = ip_values(m, this);
    v.pop();
    let cls = objc::isa(m, this);
    let r = new_index_path(m, cls, v);
    m.ret_u32(r);
}

fn ip_row(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = path_of(m, this).1;
    m.ret_u32(r);
}

fn ip_section(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = path_of(m, this).0;
    m.ret_u32(r);
}

fn ip_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<IndexPathData>(this).map(|d| d.0.len()).unwrap_or(0) as u32;
    m.ret_u32(r);
}

fn ip_index_at(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let r = m.objc.host::<IndexPathData>(this).and_then(|d| d.0.get(i as usize).copied()).unwrap_or(u32::MAX);
    m.ret_u32(r);
}

fn ip_values(m: &Machine, p: Id) -> Vec<u32> {
    m.objc.host::<IndexPathData>(p).map(|d| d.0.clone()).unwrap_or_default()
}

fn ip_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && m.objc.host::<IndexPathData>(other).is_some() && ip_values(m, this) == ip_values(m, other);
    m.ret_bool(r);
}

fn ip_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ip_values(m, this).iter().fold(17u32, |h, v| h.wrapping_mul(31).wrapping_add(*v));
    m.ret_u32(r);
}

fn ip_compare(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = match ip_values(m, this).cmp(&ip_values(m, other)) {
        std::cmp::Ordering::Less => -1i32,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    m.ret_i32(r);
}

fn ip_copy(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn ip_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let v = ip_values(m, this);
    let s = format!("<NSIndexPath {this:#x}> 2 indexes [{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "));
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Section {
    rows: u32,
    heights: Vec<f32>,
    header: f32,
    footer: f32,
    title: Option<String>,
    header_view: Id,
    footer_view: Id,
}

pub const AUTOMATIC_DIMENSION: f32 = -1.0;

fn default_header_height(style: i32) -> f32 {
    if style == 1 {
        44.0
    } else {
        22.0
    }
}

fn default_footer_height(style: i32) -> f32 {
    if style == 1 {
        10.0
    } else {
        0.0
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct TableData {
    style: i32,
    data_source: Id,
    delegate: Id,
    row_height: f32,
    header_height: f32,
    footer_height: f32,
    separator_style: i32,
    separator_color: Id,
    sections: Vec<Section>,
    visible: Vec<((u32, u32), Id)>,
    reuse: HashMap<String, Vec<Id>>,
    selected: Option<(u32, u32)>,
    table_header: Id,
    table_footer: Id,
    header_views: Vec<Id>,
    allows_selection: bool,
    loaded: bool,
    pressed: Option<(u32, u32)>,
}

impl Default for TableData {
    fn default() -> Self {
        TableData {
            style: 0,
            data_source: NIL,
            delegate: NIL,
            row_height: 44.0,
            header_height: 22.0,
            footer_height: 22.0,
            separator_style: 1,
            separator_color: NIL,
            sections: Vec::new(),
            visible: Vec::new(),
            reuse: HashMap::new(),
            selected: None,
            table_header: NIL,
            table_footer: NIL,
            header_views: Vec::new(),
            allows_selection: true,
            loaded: false,
            pressed: None,
        }
    }
}

fn table(m: &mut Machine, v: Id) -> &mut TableData {
    ext::<TableData>(m, v)
}

pub(super) fn ask_u32(m: &mut Machine, target: Id, sel: &str, args: &[u32], default: u32) -> u32 {
    if target != NIL && responds_to(m, target, sel) {
        msg(m, target, sel, args)
    } else {
        default
    }
}

pub(super) fn ask_f32(m: &mut Machine, target: Id, sel: &str, args: &[u32]) -> Option<f32> {
    if target != NIL && responds_to(m, target, sel) {
        let s = objc::sel(m, sel);
        let imp = {
            let cls = objc::isa(m, target);
            m.objc.lookup_imp(cls, s).unwrap_or(0)
        };
        let mut all = vec![target, s];
        all.extend_from_slice(args);
        Some(m.call_guest_f32(imp, &all))
    } else {
        None
    }
}

fn cell_reuse_id(m: &Machine, cell: Id) -> Option<String> {
    ext_get::<CellData>(m, cell).and_then(|c| c.reuse.clone())
}

fn recycle(m: &mut Machine, this: Id, cell: Id) {
    remove_from_superview(m, cell);
    match cell_reuse_id(m, cell) {
        Some(id) => table(m, this).reuse.entry(id).or_default().push(cell),
        None => objc::release(m, cell),
    }
}

pub fn reload(m: &mut Machine, this: Id) {
    let (ds, dl, rh, hh, fh, style) = {
        let t = table(m, this);
        (t.data_source, t.delegate, t.row_height, t.header_height, t.footer_height, t.style)
    };
    let visible = std::mem::take(&mut table(m, this).visible);
    for (_, c) in visible {
        recycle(m, this, c);
    }
    let headers = std::mem::take(&mut table(m, this).header_views);
    for h in headers {
        remove_from_superview(m, h);
        objc::release(m, h);
    }
    let old = std::mem::take(&mut table(m, this).sections);
    for s in old {
        super::header_footer::enqueue(m, this, s.header_view);
        super::header_footer::enqueue(m, this, s.footer_view);
    }
    let n = ask_u32(m, ds, "numberOfSectionsInTableView:", &[this], 1);
    let mut sections = Vec::new();
    for s in 0..n {
        let rows = ask_u32(m, ds, "tableView:numberOfRowsInSection:", &[this, s], 0);
        let mut heights = Vec::with_capacity(rows as usize);
        let per_row = dl != NIL && responds_to(m, dl, "tableView:heightForRowAtIndexPath:");
        for r in 0..rows {
            let h = if per_row {
                let ip = index_path(m, s, r);
                ask_f32(m, dl, "tableView:heightForRowAtIndexPath:", &[this, ip]).unwrap_or(rh)
            } else {
                rh
            };
            let h = if h == AUTOMATIC_DIMENSION { self_sized_row_height(m, this, ds, s, r) } else { h };
            heights.push(h);
        }
        let title = if ds != NIL && responds_to(m, ds, "tableView:titleForHeaderInSection:") {
            let t = msg(m, ds, "tableView:titleForHeaderInSection:", &[this, s]);
            if t == NIL { None } else { Some(to_rust(m, t)) }
        } else {
            None
        };
        let header_view = section_view(m, this, dl, "tableView:viewForHeaderInSection:", s);
        let footer_view = section_view(m, this, dl, "tableView:viewForFooterInSection:", s);
        let default_header = if title.is_some() || header_view != NIL { hh } else if style == 1 { 10.0 } else { 0.0 };
        let header = ask_f32(m, dl, "tableView:heightForHeaderInSection:", &[this, s]).unwrap_or(default_header);
        let header = if header != AUTOMATIC_DIMENSION {
            header
        } else if header_view != NIL {
            self_sized_height(m, this, header_view)
        } else if title.is_some() {
            default_header_height(style)
        } else {
            0.0
        };
        let default_footer = if footer_view != NIL { fh } else { default_footer_height(style) };
        let footer = ask_f32(m, dl, "tableView:heightForFooterInSection:", &[this, s]).unwrap_or(default_footer);
        let footer = if footer != AUTOMATIC_DIMENSION {
            footer
        } else if footer_view != NIL {
            self_sized_height(m, this, footer_view)
        } else {
            default_footer_height(style)
        };
        sections.push(Section { rows, heights, header, footer, title, header_view, footer_view });
    }
    table(m, this).sections = sections;
    table(m, this).loaded = true;
    let h = content_height(m, this);
    let w = bounds_of(m, this).w;
    scroll::data(m, this).content = Size { w, h };
    layout_cells(m, this);
}

fn section_view(m: &mut Machine, this: Id, dl: Id, sel: &str, section: u32) -> Id {
    if dl == NIL || !responds_to(m, dl, sel) {
        return NIL;
    }
    let v = msg(m, dl, sel, &[this, section]);
    let v = objc::retain(m, v);
    if v != NIL {
        super::header_footer::claim(m, this, v);
    }
    v
}

fn self_sized_height(m: &mut Machine, this: Id, v: Id) -> f32 {
    let w = bounds_of(m, this).w;
    let f = super::view::frame_of(m, v);
    set_frame(m, v, Rect::new(f.x, f.y, w, f.h));
    super::layout::fitting_size(m, v, Size { w, h: 0.0 }).h
}

fn self_sized_row_height(m: &mut Machine, this: Id, ds: Id, section: u32, row: u32) -> f32 {
    let ip = index_path(m, section, row);
    let cell = msg(m, ds, "tableView:cellForRowAtIndexPath:", &[this, ip]);
    if cell == NIL {
        m.crash("UITableView dataSource returned a nil cell from tableView:cellForRowAtIndexPath:");
    }
    let cell = objc::retain(m, cell);
    let w = bounds_of(m, this).w;
    let f = super::view::frame_of(m, cell);
    set_frame(m, cell, Rect::new(0.0, 0.0, w, f.h));
    let content = msg(m, cell, "contentView", &[]);
    let measured = if content == NIL { cell } else { content };
    let h = super::layout::fitting_size(m, measured, Size { w, h: 0.0 }).h;
    recycle(m, this, cell);
    h
}

fn header_height_of(m: &Machine, v: Id) -> f32 {
    if v == NIL {
        0.0
    } else {
        super::view::frame_of(m, v).h
    }
}

fn content_height(m: &mut Machine, this: Id) -> f32 {
    let (th, tf, secs) = {
        let t = table(m, this);
        (t.table_header, t.table_footer, t.sections.clone())
    };
    let mut h = header_height_of(m, th);
    for s in &secs {
        h += s.header + s.heights.iter().sum::<f32>() + s.footer;
    }
    h + header_height_of(m, tf)
}

fn row_rect(m: &mut Machine, this: Id, sec: u32, row: u32) -> Option<Rect> {
    let w = bounds_of(m, this).w;
    let (th, secs) = {
        let t = table(m, this);
        (t.table_header, t.sections.clone())
    };
    let mut y = header_height_of(m, th);
    for (si, s) in secs.iter().enumerate() {
        y += s.header;
        for (ri, h) in s.heights.iter().enumerate() {
            if si as u32 == sec && ri as u32 == row {
                return Some(Rect::new(0.0, y, w, *h));
            }
            y += h;
        }
        y += s.footer;
    }
    None
}

pub fn section_rects(header_top: f32, secs: &[(f32, &[f32], f32)], sec: usize) -> Option<(Rect, Rect, Rect)> {
    let mut y = header_top;
    for (si, (header, heights, footer)) in secs.iter().enumerate() {
        let rows: f32 = heights.iter().sum();
        if si == sec {
            let head = Rect::new(0.0, y, 0.0, *header);
            let foot = Rect::new(0.0, y + header + rows, 0.0, *footer);
            let whole = Rect::new(0.0, y, 0.0, header + rows + footer);
            return Some((whole, head, foot));
        }
        y += header + rows + footer;
    }
    None
}

fn section_rect(m: &mut Machine, this: Id, sec: u32, part: usize) -> Rect {
    let w = bounds_of(m, this).w;
    let (th, secs) = {
        let t = table(m, this);
        (t.table_header, t.sections.clone())
    };
    let top = header_height_of(m, th);
    let parts: Vec<(f32, &[f32], f32)> = secs.iter().map(|s| (s.header, s.heights.as_slice(), s.footer)).collect();
    match section_rects(top, &parts, sec as usize) {
        Some(r) => {
            let mut x = [r.0, r.1, r.2][part];
            x.w = w;
            x
        }
        None => Rect::default(),
    }
}

fn rect_for_section(m: &mut Machine) {
    let (dest, (this, _sel, sec)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let r = section_rect(m, this, sec, 0);
    m.ret_struct(dest, r);
}

fn rect_for_header(m: &mut Machine) {
    let (dest, (this, _sel, sec)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let r = section_rect(m, this, sec, 1);
    m.ret_struct(dest, r);
}

fn rect_for_footer(m: &mut Machine) {
    let (dest, (this, _sel, sec)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let r = section_rect(m, this, sec, 2);
    m.ret_struct(dest, r);
}

fn row_at(m: &mut Machine, this: Id, p: Point) -> Option<(u32, u32)> {
    let (th, secs) = {
        let t = table(m, this);
        (t.table_header, t.sections.clone())
    };
    let mut y = header_height_of(m, th);
    for (si, s) in secs.iter().enumerate() {
        y += s.header;
        for (ri, h) in s.heights.iter().enumerate() {
            if p.y >= y && p.y < y + h {
                return Some((si as u32, ri as u32));
            }
            y += h;
        }
        y += s.footer;
    }
    None
}

fn make_header(m: &mut Machine, title: &str, r: Rect) -> Id {
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]);
    let bg = msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[0.56f32.to_bits(), 0.62f32.to_bits(), 0.67f32.to_bits(), 1f32.to_bits()]);
    msg(m, l, "setBackgroundColor:", &[bg]);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, l, "setTextColor:", &[white]);
    let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[17f32.to_bits()]);
    msg(m, l, "setFont:", &[font]);
    let t = new_autoreleased(m, &format!("  {title}"));
    msg(m, l, "setText:", &[t]);
    l
}

pub fn layout_cells(m: &mut Machine, this: Id) {
    if !table(m, this).loaded {
        reload(m, this);
        return;
    }
    let b = bounds_of(m, this);
    let (ds, th, tf, secs, sep) = {
        let t = table(m, this);
        (t.data_source, t.table_header, t.table_footer, t.sections.clone(), t.separator_style)
    };
    let selected = selection(m, this);
    let mut y = 0.0;
    if th != NIL {
        let h = header_height_of(m, th);
        set_frame(m, th, Rect::new(0.0, 0.0, b.w, h));
        add_subview(m, this, th);
        y += h;
    }
    let mut wanted: Vec<((u32, u32), Rect)> = Vec::new();
    let mut headers: Vec<(Rect, Option<String>, Id)> = Vec::new();
    for (si, s) in secs.iter().enumerate() {
        if s.header > 0.0 && (s.title.is_some() || s.header_view != NIL) {
            headers.push((Rect::new(0.0, y, b.w, s.header), s.title.clone(), s.header_view));
        }
        y += s.header;
        for (ri, h) in s.heights.iter().enumerate() {
            let r = Rect::new(0.0, y, b.w, *h);
            if r.y + r.h > b.y && r.y < b.y + b.h {
                wanted.push(((si as u32, ri as u32), r));
            }
            y += h;
        }
        if s.footer > 0.0 && s.footer_view != NIL {
            headers.push((Rect::new(0.0, y, b.w, s.footer), None, s.footer_view));
        }
        y += s.footer;
    }
    if tf != NIL {
        let h = header_height_of(m, tf);
        set_frame(m, tf, Rect::new(0.0, y, b.w, h));
        add_subview(m, this, tf);
    }
    let visible = std::mem::take(&mut table(m, this).visible);
    let mut keep = Vec::new();
    for (key, cell) in visible {
        if wanted.iter().any(|(k, _)| *k == key) {
            keep.push((key, cell));
        } else {
            recycle(m, this, cell);
        }
    }
    table(m, this).visible = keep;
    for (key, r) in wanted {
        let existing = table(m, this).visible.iter().find(|(k, _)| *k == key).map(|x| x.1);
        let cell = match existing {
            Some(c) => c,
            None => {
                let ip = index_path(m, key.0, key.1);
                let c = msg(m, ds, "tableView:cellForRowAtIndexPath:", &[this, ip]);
                if c == NIL {
                    m.crash("UITableView dataSource returned a nil cell from tableView:cellForRowAtIndexPath:");
                }
                let c = objc::retain(m, c);
                let dl = table(m, this).delegate;
                if dl != NIL && responds_to(m, dl, "tableView:willDisplayCell:forRowAtIndexPath:") {
                    msg(m, dl, "tableView:willDisplayCell:forRowAtIndexPath:", &[this, c, ip]);
                }
                table(m, this).visible.push((key, c));
                c
            }
        };
        set_frame(m, cell, r);
        cell_data(m, cell).separator = sep != 0;
        let sel = selected.contains(&key);
        set_cell_selected(m, cell, sel);
        add_subview(m, this, cell);
    }
    for (r, title, view) in headers {
        let hv = if view != NIL {
            objc::retain(m, view)
        } else {
            make_header(m, title.as_deref().unwrap_or(""), r)
        };
        set_frame(m, hv, r);
        add_subview(m, this, hv);
        table(m, this).header_views.push(hv);
    }
}

fn set_cell_selected(m: &mut Machine, cell: Id, v: bool) {
    if cell_data(m, cell).selected != v {
        cell_data(m, cell).selected = v;
        set_needs_display(m, cell);
        let (t, d) = {
            let c = cell_data(m, cell);
            (c.text_label, c.detail_label)
        };
        for l in [t, d] {
            if l != NIL {
                msg(m, l, "setHighlighted:", &[v as u32]);
            }
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TableSelection {
    multiple: bool,
    multiple_during_editing: bool,
    rows: Vec<(u32, u32)>,
}

fn multiple(m: &mut Machine, this: Id) -> bool {
    ext::<TableSelection>(m, this).multiple
}

fn selection(m: &mut Machine, this: Id) -> Vec<(u32, u32)> {
    if multiple(m, this) {
        ext::<TableSelection>(m, this).rows.clone()
    } else {
        table(m, this).selected.into_iter().collect()
    }
}

fn set_selection(m: &mut Machine, this: Id, mut rows: Vec<(u32, u32)>) {
    rows.sort_unstable();
    rows.dedup();
    let old = selection(m, this);
    table(m, this).selected = rows.first().copied();
    ext::<TableSelection>(m, this).rows = rows.clone();
    let vis = table(m, this).visible.clone();
    for (k, c) in vis {
        let s = rows.contains(&k);
        if s != old.contains(&k) {
            set_cell_selected(m, c, s);
        }
    }
}

fn select_row(m: &mut Machine, this: Id, key: Option<(u32, u32)>) {
    let rows = match key {
        Some(k) if multiple(m, this) => {
            let mut rows = selection(m, this);
            rows.push(k);
            rows
        }
        Some(k) => vec![k],
        None => Vec::new(),
    };
    set_selection(m, this, rows);
}

fn deselect_row(m: &mut Machine, this: Id, key: (u32, u32)) {
    let mut rows = selection(m, this);
    if let Some(i) = rows.iter().position(|k| *k == key) {
        rows.remove(i);
        set_selection(m, this, rows);
    }
}

fn user_deselect(m: &mut Machine, this: Id, key: (u32, u32)) {
    let dl = table(m, this).delegate;
    let ip = index_path(m, key.0, key.1);
    let mut target = key;
    if dl != NIL && responds_to(m, dl, "tableView:willDeselectRowAtIndexPath:") {
        let r = msg(m, dl, "tableView:willDeselectRowAtIndexPath:", &[this, ip]);
        if r == NIL {
            return;
        }
        target = path_of(m, r);
    }
    deselect_row(m, this, target);
    let tip = index_path(m, target.0, target.1);
    if dl != NIL && responds_to(m, dl, "tableView:didDeselectRowAtIndexPath:") {
        msg(m, dl, "tableView:didDeselectRowAtIndexPath:", &[this, tip]);
    }
}

fn user_select(m: &mut Machine, this: Id, key: (u32, u32)) {
    if !table(m, this).allows_selection {
        return;
    }
    if multiple(m, this) && selection(m, this).contains(&key) {
        user_deselect(m, this, key);
        return;
    }
    let dl = table(m, this).delegate;
    let mut target = key;
    let ip = index_path(m, key.0, key.1);
    if dl != NIL && responds_to(m, dl, "tableView:willSelectRowAtIndexPath:") {
        let r = msg(m, dl, "tableView:willSelectRowAtIndexPath:", &[this, ip]);
        if r == NIL {
            return;
        }
        target = path_of(m, r);
    }
    if let Some(prev) = table(m, this).selected.filter(|p| *p != target && !multiple(m, this)) {
        let pip = index_path(m, prev.0, prev.1);
        if dl != NIL && responds_to(m, dl, "tableView:willDeselectRowAtIndexPath:") {
            msg(m, dl, "tableView:willDeselectRowAtIndexPath:", &[this, pip]);
        }
        select_row(m, this, None);
        if dl != NIL && responds_to(m, dl, "tableView:didDeselectRowAtIndexPath:") {
            msg(m, dl, "tableView:didDeselectRowAtIndexPath:", &[this, pip]);
        }
    }
    select_row(m, this, Some(target));
    let tip = index_path(m, target.0, target.1);
    if dl != NIL && responds_to(m, dl, "tableView:didSelectRowAtIndexPath:") {
        msg(m, dl, "tableView:didSelectRowAtIndexPath:", &[this, tip]);
    }
}

fn local(m: &mut Machine, this: Id, touches: Id) -> Option<Point> {
    let t = crate::foundation::set::items_of(m, touches).first().copied()?;
    let wp = m.objc.host::<super::touch::TouchData>(t).map(|d| d.location)?;
    Some(super::view::from_window(m, this, wp))
}

fn t_touches_began(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    if let Some(p) = local(m, this, touches) {
        let o = scroll::offset(m, this);
        scroll::begin_drag(m, this, Point { x: p.x - o.x, y: p.y - o.y });
        table(m, this).pressed = row_at(m, this, p);
    }
}

fn t_touches_moved(m: &mut Machine) {
    let (this, _sel, touches, _event): (Id, Sel, Id, Id) = m.args();
    if let Some(p) = local(m, this, touches) {
        let o = scroll::offset(m, this);
        if scroll::drag_to(m, this, Point { x: p.x - o.x, y: p.y - o.y }) {
            table(m, this).pressed = None;
        }
    }
}

fn t_touches_ended(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    let dragged = scroll::end_drag(m, this);
    let pressed = table(m, this).pressed.take();
    if !dragged {
        if let Some(k) = pressed {
            user_select(m, this, k);
        }
    }
}

fn t_touches_cancelled(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    scroll::end_drag(m, this);
    table(m, this).pressed = None;
}

fn init_table(m: &mut Machine, this: Id, style: i32) {
    let t = table(m, this);
    t.style = style;
    t.header_height = default_header_height(style);
    scroll::data(m, this);
    if let Some(d) = m.objc.host_mut::<ViewData>(this) {
        d.clips = true;
    }
    if style == 1 && m.objc.host::<ViewData>(this).is_some_and(|d| d.background == NIL) {
        let bg = super::color::new_color(m, super::color::ColorData { r: 0.84, g: 0.86, b: 0.9, a: 1.0 });
        if let Some(d) = m.objc.host_mut::<ViewData>(this) {
            d.background = bg;
        }
    } else if m.objc.host::<ViewData>(this).is_some_and(|d| d.background == NIL) {
        let bg = super::color::new_color(m, super::color::ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        if let Some(d) = m.objc.host_mut::<ViewData>(this) {
            d.background = bg;
        }
    }
}

fn init_with_frame_style(m: &mut Machine) {
    let (this, _sel, f, style): (Id, Sel, Rect, i32) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    init_table(m, r, style);
    m.ret_u32(r);
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    init_table(m, r, 0);
    m.ret_u32(r);
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    scroll::decode_scroll(m, this, c);
    let style = coder::decode_int(m, c, "UIStyle") as i32;
    init_table(m, this, style);
    let sep = coder::decode_int(m, c, "UISeparatorStyle") as i32;
    table(m, this).separator_style = sep;
    if coder::value(m, c, "UIRowHeight").is_some() {
        let rh = coder::decode_f64(m, c, "UIRowHeight") as f32;
        table(m, this).row_height = rh;
    }
    let ds = coder::decode_object(m, c, "UIDataSource");
    let dl = coder::decode_object(m, c, "UIDelegate");
    let t = table(m, this);
    t.data_source = ds;
    t.delegate = dl;
    scroll::data(m, this).delegate = dl;
    m.ret_u32(this);
}

fn reload_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    reload(m, this);
}

fn reload_with_animation(m: &mut Machine) {
    let (this, _sel, _a, _b): (Id, Sel, Id, i32) = m.args();
    reload(m, this);
}

fn end_updates(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    reload(m, this);
}

fn begin_updates(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    layout_cells(m, this);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum CellSource {
    Class(Class),
    Nib(Id),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CellRegistry(HashMap<String, CellSource>);

fn register_cell(m: &mut Machine, this: Id, ident: Id, src: Option<CellSource>) {
    let key = to_rust(m, ident);
    if let Some(CellSource::Nib(n)) = src {
        objc::retain(m, n);
    }
    let old = match src {
        Some(src) => ext::<CellRegistry>(m, this).0.insert(key, src),
        None => ext::<CellRegistry>(m, this).0.remove(&key),
    };
    if let Some(CellSource::Nib(n)) = old {
        objc::release(m, n);
    }
}

fn register_cell_class(m: &mut Machine) {
    let (this, _sel, cls, ident): (Id, Sel, Class, Id) = m.args();
    register_cell(m, this, ident, (cls != NIL).then_some(CellSource::Class(cls)));
}

fn register_cell_nib(m: &mut Machine) {
    let (this, _sel, nib, ident): (Id, Sel, Id, Id) = m.args();
    register_cell(m, this, ident, (nib != NIL).then_some(CellSource::Nib(nib)));
}

fn take_reusable(m: &mut Machine, this: Id, key: &str) -> Option<Id> {
    let c = table(m, this).reuse.get_mut(key).and_then(|v| v.pop())?;
    msg(m, c, "prepareForReuse", &[]);
    Some(c)
}

fn make_registered(m: &mut Machine, this: Id, key: &str, ident: Id) -> Option<Id> {
    let src = ext_get::<CellRegistry>(m, this).and_then(|r| r.0.get(key).copied())?;
    let c = match src {
        CellSource::Class(cls) => {
            let o = msg(m, cls, "alloc", &[]);
            msg(m, o, "initWithStyle:reuseIdentifier:", &[0, ident])
        }
        CellSource::Nib(nib) => {
            let arr = msg(m, nib, "instantiateWithOwner:options:", &[NIL, NIL]);
            let objs = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
            let cells: Vec<Id> = objs.into_iter().filter(|o| objc::is_kind_of(m, *o, "UITableViewCell")).collect();
            if cells.len() != 1 {
                let reason = format!("invalid nib registered for identifier ({key}) - nib must contain exactly one top level object which must be a UITableViewCell instance");
                objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
            }
            objc::retain(m, cells[0])
        }
    };
    if c != NIL && cell_data(m, c).reuse.is_none() {
        cell_data(m, c).reuse = Some(key.to_string());
    }
    Some(c)
}

fn dequeue(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    let key = to_rust(m, ident);
    let cell = match take_reusable(m, this, &key) {
        Some(c) => Some(c),
        None => make_registered(m, this, &key, ident),
    };
    let r = match cell {
        Some(c) => autorelease(m, c),
        None => NIL,
    };
    m.ret_u32(r);
}

fn dequeue_for_index_path(m: &mut Machine) {
    let (this, _sel, ident, ip): (Id, Sel, Id, Id) = m.args();
    let key = to_rust(m, ident);
    let cell = match take_reusable(m, this, &key) {
        Some(c) => Some(c),
        None => make_registered(m, this, &key, ident),
    };
    let Some(c) = cell else {
        let reason = format!("unable to dequeue a cell with identifier {key} - must register a nib or a class for the identifier or connect a prototype cell in a storyboard");
        objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
    };
    if ip != NIL {
        let (sec, row) = path_of(m, ip);
        if let Some(r) = row_rect(m, this, sec, row) {
            set_frame(m, c, Rect::new(0.0, 0.0, r.w, r.h));
        }
    }
    let r = autorelease(m, c);
    m.ret_u32(r);
}

fn rows_in_rect(m: &mut Machine, this: Id, area: Rect) -> Vec<(u32, u32)> {
    let w = bounds_of(m, this).w;
    let (th, secs) = {
        let t = table(m, this);
        (t.table_header, t.sections.clone())
    };
    let mut out = Vec::new();
    let mut y = header_height_of(m, th);
    for (si, s) in secs.iter().enumerate() {
        y += s.header;
        for (ri, h) in s.heights.iter().enumerate() {
            let r = Rect::new(0.0, y, w, *h);
            if r.x < area.x + area.w && area.x < r.x + r.w && r.y < area.y + area.h && area.y < r.y + r.h {
                out.push((si as u32, ri as u32));
            }
            y += h;
        }
        y += s.footer;
    }
    out
}

fn index_paths_in_rect(m: &mut Machine) {
    let (this, _sel, area): (Id, Sel, Rect) = m.args();
    let keys = rows_in_rect(m, this, area);
    if keys.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let paths: Vec<Id> = keys.iter().map(|k| index_path(m, k.0, k.1)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &paths);
    m.ret_u32(r);
}

fn selected_paths(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let rows = selection(m, this);
    let r = if rows.is_empty() {
        NIL
    } else {
        let paths: Vec<Id> = rows.iter().map(|k| index_path(m, k.0, k.1)).collect();
        crate::foundation::array::new_array_autoreleased(m, &paths)
    };
    m.ret_u32(r);
}

fn move_row(m: &mut Machine) {
    let (this, _sel, from, to): (Id, Sel, Id, Id) = m.args();
    let (f, t) = (path_of(m, from), path_of(m, to));
    let sel = selection(m, this);
    reload(m, this);
    if sel.contains(&f) {
        deselect_row(m, this, f);
        select_row(m, this, Some(t));
    }
}

fn allows_multiple_selection(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = multiple(m, this);
    m.ret_bool(r);
}

fn set_allows_multiple_selection(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    if v == multiple(m, this) {
        return;
    }
    let rows = selection(m, this);
    ext::<TableSelection>(m, this).multiple = v;
    let keep = if v { rows } else { rows.into_iter().take(1).collect() };
    set_selection(m, this, keep);
}

fn allows_multiple_selection_during_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<TableSelection>(m, this).multiple_during_editing;
    m.ret_bool(r);
}

fn set_allows_multiple_selection_during_editing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<TableSelection>(m, this).multiple_during_editing = v;
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TableExtras {
    selection_during_editing: bool,
    separator_inset: Option<[f32; 4]>,
    index_color: Id,
    index_background: Id,
    index_tracking_background: Id,
}

fn extras(m: &mut Machine, this: Id) -> &mut TableExtras {
    ext::<TableExtras>(m, this)
}

fn allows_selection_during_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = extras(m, this).selection_during_editing;
    m.ret_bool(r);
}

fn set_allows_selection_during_editing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    extras(m, this).selection_during_editing = v;
}

fn write_insets(m: &mut Machine, dest: GuestPtr, v: [f32; 4]) {
    for (k, x) in v.into_iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * k as u32, x);
    }
}

fn separator_inset_of(m: &Machine, v: Id) -> Option<[f32; 4]> {
    ext_get::<TableExtras>(m, v).and_then(|e| e.separator_inset)
}

fn effective_separator_inset(m: &Machine, cell: Id) -> [f32; 4] {
    if let Some(i) = separator_inset_of(m, cell) {
        return i;
    }
    let sup = m.objc.host::<ViewData>(cell).map(|d| d.superview).unwrap_or(NIL);
    separator_inset_of(m, sup).unwrap_or([0.0; 4])
}

fn separator_inset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = if objc::is_kind_of(m, this, "UITableViewCell") { effective_separator_inset(m, this) } else { separator_inset_of(m, this).unwrap_or([0.0; 4]) };
    write_insets(m, dest, v);
}

fn set_separator_inset(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    extras(m, this).separator_inset = Some([t, l, b, r]);
    if objc::is_kind_of(m, this, "UITableViewCell") {
        set_needs_display(m, this);
    } else {
        let cells: Vec<Id> = table(m, this).visible.iter().map(|x| x.1).collect();
        for c in cells {
            set_needs_display(m, c);
        }
    }
}

macro_rules! index_color {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = extras(m, this).$field;
            m.ret_u32(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, c): (Id, Sel, Id) = m.args();
            let c = objc::retain(m, c);
            let old = std::mem::replace(&mut extras(m, this).$field, c);
            objc::release(m, old);
        }
    };
}

index_color!(section_index_color, set_section_index_color, index_color);
index_color!(section_index_background, set_section_index_background, index_background);
index_color!(section_index_tracking_background, set_section_index_tracking_background, index_tracking_background);

fn forget_extras(m: &mut Machine, this: Id) {
    if let Some(e) = ext_take::<TableExtras>(m, this) {
        crate::foundation::util::release_all(m, &[e.index_color, e.index_background, e.index_tracking_background]);
    }
    if let Some(r) = ext_take::<CellRegistry>(m, this) {
        for src in r.0.into_values() {
            if let CellSource::Nib(n) = src {
                objc::release(m, n);
            }
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct NoIndentWhileEditing(bool);

fn should_indent_while_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !ext_get::<NoIndentWhileEditing>(m, this).is_some_and(|n| n.0);
    m.ret_bool(r);
}

fn set_should_indent_while_editing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ext::<NoIndentWhileEditing>(m, this).0 = v & 0xff == 0;
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Indentation {
    level: i32,
    width: f32,
}

impl Default for Indentation {
    fn default() -> Self {
        Indentation { level: 0, width: 10.0 }
    }
}

fn indentation_level(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<Indentation>(m, this).level;
    m.ret_i32(r);
}

fn set_indentation_level(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    ext::<Indentation>(m, this).level = v;
    if let Some(d) = m.objc.host_mut::<ViewData>(this) {
        d.needs_layout = true;
    }
}

fn indentation_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<Indentation>(m, this).width;
    m.ret_f32(r);
}

fn set_indentation_width(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    ext::<Indentation>(m, this).width = v;
    if let Some(d) = m.objc.host_mut::<ViewData>(this) {
        d.needs_layout = true;
    }
}

fn indentation_of(m: &Machine, cell: Id) -> f32 {
    ext_get::<Indentation>(m, cell).map(|i| i.level.max(0) as f32 * i.width).unwrap_or(0.0)
}

fn cell_for_row(m: &mut Machine) {
    let (this, _sel, ip): (Id, Sel, Id) = m.args();
    let key = path_of(m, ip);
    let r = table(m, this).visible.iter().find(|(k, _)| *k == key).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

fn index_path_for_cell(m: &mut Machine) {
    let (this, _sel, cell): (Id, Sel, Id) = m.args();
    let key = table(m, this).visible.iter().find(|(_, c)| *c == cell).map(|x| x.0);
    let r = match key {
        Some(k) => index_path(m, k.0, k.1),
        None => NIL,
    };
    m.ret_u32(r);
}

fn index_path_for_point(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    let r = match row_at(m, this, p) {
        Some(k) => index_path(m, k.0, k.1),
        None => NIL,
    };
    m.ret_u32(r);
}

fn selected_path(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match table(m, this).selected {
        Some(k) => index_path(m, k.0, k.1),
        None => NIL,
    };
    m.ret_u32(r);
}

fn select_row_at(m: &mut Machine) {
    let (this, _sel, ip, _animated, position): (Id, Sel, Id, bool, i32) = m.args();
    let key = if ip == NIL { None } else { Some(path_of(m, ip)) };
    select_row(m, this, key);
    if let (Some(k), true) = (key, position != 0) {
        scroll_to(m, this, k, position);
    }
}

fn deselect_row_at(m: &mut Machine) {
    let (this, _sel, ip, _animated): (Id, Sel, Id, bool) = m.args();
    let key = path_of(m, ip);
    deselect_row(m, this, key);
}

fn scroll_to(m: &mut Machine, this: Id, key: (u32, u32), position: i32) {
    let Some(r) = row_rect(m, this, key.0, key.1) else {
        return;
    };
    let b = bounds_of(m, this);
    let y = match position {
        1 => r.y,
        2 => r.y + r.h / 2.0 - b.h / 2.0,
        3 => r.y + r.h - b.h,
        _ => {
            if r.y < b.y {
                r.y
            } else if r.y + r.h > b.y + b.h {
                r.y + r.h - b.h
            } else {
                b.y
            }
        }
    };
    let maxy = (scroll::data(m, this).content.h - b.h).max(0.0);
    scroll::set_offset(m, this, Point { x: b.x, y: y.clamp(0.0, maxy) });
    layout_cells(m, this);
}

fn scroll_to_row(m: &mut Machine) {
    let (this, _sel, ip, position, _animated): (Id, Sel, Id, i32, bool) = m.args();
    let key = path_of(m, ip);
    scroll_to(m, this, key, position);
}

fn scroll_to_selected(m: &mut Machine) {
    let (this, _sel, position, _animated): (Id, Sel, i32, bool) = m.args();
    if let Some(key) = table(m, this).selected {
        scroll_to(m, this, key, position);
    }
}

fn visible_cells(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cells: Vec<Id> = table(m, this).visible.iter().map(|x| x.1).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &cells);
    m.ret_u32(r);
}

fn visible_paths(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let keys: Vec<(u32, u32)> = table(m, this).visible.iter().map(|x| x.0).collect();
    let paths: Vec<Id> = keys.iter().map(|k| index_path(m, k.0, k.1)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &paths);
    m.ret_u32(r);
}

fn number_of_sections(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = table(m, this).sections.len() as u32;
    m.ret_u32(r);
}

fn number_of_rows(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, u32) = m.args();
    let r = table(m, this).sections.get(s as usize).map(|x| x.rows).unwrap_or(0);
    m.ret_u32(r);
}

fn rect_for_row(m: &mut Machine) {
    let (dest, (this, _sel, ip)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let k = path_of(m, ip);
    let r = row_rect(m, this, k.0, k.1).unwrap_or_default();
    m.ret_struct(dest, r);
}

macro_rules! table_obj {
    ($get:ident, $set:ident, $field:ident, retain) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = table(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut table(m, this).$field, v);
            if old != NIL && old != v {
                remove_from_superview(m, old);
            }
            objc::release(m, old);
            if table(m, this).loaded {
                reload(m, this);
            }
        }
    };
    ($get:ident, $set:ident, $field:ident, weak) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = table(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            table(m, this).$field = v;
        }
    };
}

table_obj!(table_header, set_table_header, table_header, retain);
table_obj!(table_footer, set_table_footer, table_footer, retain);
table_obj!(data_source, set_data_source, data_source, weak);

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = table(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    table(m, this).delegate = d;
    scroll::data(m, this).delegate = d;
}

macro_rules! table_float {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = table(m, this).$field;
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            table(m, this).$field = v;
        }
    };
}

table_float!(row_height, set_row_height, row_height);
table_float!(section_header_height, set_section_header_height, header_height);
table_float!(section_footer_height, set_section_footer_height, footer_height);

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Estimates([Option<f32>; 3]);

fn estimate_default(m: &Machine) -> f32 {
    if super::linked_sdk_major(m) >= 11 {
        AUTOMATIC_DIMENSION
    } else {
        0.0
    }
}

fn estimate(m: &mut Machine, part: usize) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Estimates>(m, this).and_then(|e| e.0[part]).unwrap_or_else(|| estimate_default(m));
    m.ret_f32(r);
}

fn set_estimate(m: &mut Machine, part: usize) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    ext::<Estimates>(m, this).0[part] = Some(v);
}

fn estimated_row_height(m: &mut Machine) {
    estimate(m, 0);
}

fn set_estimated_row_height(m: &mut Machine) {
    set_estimate(m, 0);
}

fn estimated_header_height(m: &mut Machine) {
    estimate(m, 1);
}

fn set_estimated_header_height(m: &mut Machine) {
    set_estimate(m, 1);
}

fn estimated_footer_height(m: &mut Machine) {
    estimate(m, 2);
}

fn set_estimated_footer_height(m: &mut Machine) {
    set_estimate(m, 2);
}

fn separator_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = table(m, this).separator_style;
    m.ret_i32(r);
}

fn set_separator_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    table(m, this).separator_style = v;
}

fn separator_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = table(m, this).separator_color;
    m.ret_u32(r);
}

fn set_separator_color(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut table(m, this).separator_color, v);
    objc::release(m, old);
}

fn allows_selection(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = table(m, this).allows_selection;
    m.ret_bool(r);
}

fn set_allows_selection(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    table(m, this).allows_selection = v;
}

fn style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = table(m, this).style;
    m.ret_i32(r);
}

fn table_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    forget_extras(m, this);
    super::header_footer::forget_table(m, this);
    if let Some(t) = ext_take::<TableData>(m, this) {
        let mut all: Vec<Id> = t.visible.iter().map(|x| x.1).collect();
        for v in t.reuse.values() {
            all.extend(v.iter().copied());
        }
        all.extend(t.header_views.iter().copied());
        all.extend(t.sections.iter().flat_map(|s| [s.header_view, s.footer_view]));
        all.extend([t.table_header, t.table_footer, t.separator_color]);
        crate::foundation::util::release_all(m, &all);
    }
    ext_take::<scroll::ScrollData>(m, this);
    scroll::call_view(m, this, "dealloc", &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct CellData {
    style: i32,
    reuse: Option<String>,
    content_view: Id,
    text_label: Id,
    detail_label: Id,
    image_view: Id,
    accessory_type: i32,
    accessory_view: Id,
    selection_style: i32,
    selected: bool,
    highlighted: bool,
    background_view: Id,
    selected_background_view: Id,
    separator: bool,
    #[serde(default)]
    editing_accessory_type: i32,
    #[serde(default)]
    editing_accessory_view: Id,
}

fn cell_data(m: &mut Machine, c: Id) -> &mut CellData {
    ext::<CellData>(m, c)
}

fn new_view(m: &mut Machine, class: &str, r: Rect) -> Id {
    let v = msg_class(m, class, "alloc", &[]);
    msg(m, v, "initWithFrame:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()])
}

fn init_cell(m: &mut Machine, this: Id, style: i32, reuse: Id) {
    let b = bounds_of(m, this);
    let content = new_view(m, "UITableViewCellContentView", b);
    msg(m, content, "setAutoresizingMask:", &[18]);
    add_subview(m, this, content);
    let reuse = if reuse == NIL { None } else { Some(to_rust(m, reuse)) };
    let d = cell_data(m, this);
    d.style = style;
    d.reuse = reuse;
    d.content_view = content;
    d.selection_style = 1;
    let white = super::color::new_color(m, super::color::ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
    if let Some(v) = m.objc.host_mut::<ViewData>(this) {
        if v.background == NIL {
            v.background = white;
        } else {
            objc::release(m, white);
        }
    }
}

fn cell_init_with_style(m: &mut Machine) {
    let (this, _sel, style, reuse): (Id, Sel, i32, Id) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[0, 0, 320f32.to_bits(), 44f32.to_bits()]);
    init_cell(m, r, style, reuse);
    m.ret_u32(r);
}

fn cell_init_with_frame_reuse(m: &mut Machine) {
    let (this, _sel, f, reuse): (Id, Sel, Rect, Id) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    init_cell(m, r, 0, reuse);
    m.ret_u32(r);
}

fn cell_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = scroll::call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    init_cell(m, r, 0, NIL);
    m.ret_u32(r);
}

fn cell_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    let content = coder::decode_object(m, c, "UIContentView");
    let reuse = coder::decode_string(m, c, "UIReuseIdentifier");
    let accessory = coder::decode_int(m, c, "UIAccessoryType") as i32;
    let selection = if coder::value(m, c, "UISelectionStyle").is_some() { coder::decode_int(m, c, "UISelectionStyle") as i32 } else { 1 };
    let style = coder::decode_int(m, c, "UITableViewCellStyle") as i32;
    let tl = coder::decode_object(m, c, "UITextLabel");
    let dlab = coder::decode_object(m, c, "UIDetailTextLabel");
    let iv = coder::decode_object(m, c, "UIImageView");
    let content = objc::retain(m, content);
    let tl = objc::retain(m, tl);
    let dlab = objc::retain(m, dlab);
    let iv = objc::retain(m, iv);
    let d = cell_data(m, this);
    d.content_view = content;
    d.reuse = reuse;
    d.accessory_type = accessory;
    d.selection_style = selection;
    d.style = style;
    d.text_label = tl;
    d.detail_label = dlab;
    d.image_view = iv;
    m.ret_u32(this);
}

fn lazy_label(m: &mut Machine, this: Id, detail: bool) -> Id {
    let existing = if detail { cell_data(m, this).detail_label } else { cell_data(m, this).text_label };
    if existing != NIL {
        return existing;
    }
    let style = cell_data(m, this).style;
    if detail && style == 0 {
        return NIL;
    }
    let content = cell_data(m, this).content_view;
    let l = new_view(m, "UILabel", Rect::new(10.0, 0.0, 280.0, 44.0));
    let clear = msg_class(m, "UIColor", "clearColor", &[]);
    msg(m, l, "setBackgroundColor:", &[clear]);
    let (size, bold) = match (style, detail) {
        (_, false) if style == 2 => (12.0f32, true),
        (_, false) => (if style == 3 { 18.0 } else { 20.0 }, true),
        (3, true) => (14.0, false),
        (2, true) => (15.0, true),
        _ => (17.0, false),
    };
    let font = if bold { msg_class(m, "UIFont", "boldSystemFontOfSize:", &[size.to_bits()]) } else { msg_class(m, "UIFont", "systemFontOfSize:", &[size.to_bits()]) };
    msg(m, l, "setFont:", &[font]);
    let color = match (style, detail) {
        (1, true) | (2, false) => msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[0.22f32.to_bits(), 0.33f32.to_bits(), 0.53f32.to_bits(), 1f32.to_bits()]),
        (3, true) => msg_class(m, "UIColor", "grayColor", &[]),
        _ => msg_class(m, "UIColor", "blackColor", &[]),
    };
    msg(m, l, "setTextColor:", &[color]);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, l, "setHighlightedTextColor:", &[white]);
    if content != NIL {
        add_subview(m, content, l);
    }
    if detail {
        cell_data(m, this).detail_label = l;
    } else {
        cell_data(m, this).text_label = l;
    }
    if let Some(d) = m.objc.host_mut::<ViewData>(this) {
        d.needs_layout = true;
    }
    l
}

fn cell_text_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = lazy_label(m, this, false);
    m.ret_u32(r);
}

fn cell_detail_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = lazy_label(m, this, true);
    m.ret_u32(r);
}

fn cell_image_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if cell_data(m, this).image_view == NIL {
        let iv = new_view(m, "UIImageView", Rect::new(0.0, 0.0, 0.0, 0.0));
        let content = cell_data(m, this).content_view;
        if content != NIL {
            add_subview(m, content, iv);
        }
        cell_data(m, this).image_view = iv;
    }
    let r = cell_data(m, this).image_view;
    m.ret_u32(r);
}

fn cell_content_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cell_data(m, this).content_view;
    m.ret_u32(r);
}

fn cell_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = bounds_of(m, this);
    let (content, tl, dl, iv, acc, acc_view, style) = {
        let d = cell_data(m, this);
        (d.content_view, d.text_label, d.detail_label, d.image_view, d.accessory_type, d.accessory_view, d.style)
    };
    let acc_w = if acc_view != NIL {
        super::view::frame_of(m, acc_view).w + 10.0
    } else if acc != 0 {
        30.0
    } else {
        0.0
    };
    if acc_view != NIL {
        let f = super::view::frame_of(m, acc_view);
        set_frame(m, acc_view, Rect::new(b.w - f.w - 10.0, (b.h - f.h) / 2.0, f.w, f.h));
        add_subview(m, this, acc_view);
    }
    let cw = b.w - acc_w;
    if content != NIL {
        set_frame(m, content, Rect::new(0.0, 0.0, cw, b.h));
    }
    let mut x = 10.0 + indentation_of(m, this);
    if iv != NIL {
        let img = msg(m, iv, "image", &[]);
        if img != NIL {
            let s = super::image::cg_and_scale(m, img)
                .and_then(|(cg, sc)| crate::frameworks::cg::image_of(m, cg).map(|i| (i.width as f32 / sc, i.height as f32 / sc)))
                .unwrap_or((0.0, 0.0));
            let h = s.1.min(b.h);
            let w = if s.1 > 0.0 { s.0 * h / s.1 } else { 0.0 };
            set_frame(m, iv, Rect::new(x, (b.h - h) / 2.0, w, h));
            x += w + 10.0;
        }
    }
    let avail = (cw - x - 10.0).max(0.0);
    match style {
        1 => {
            if tl != NIL {
                set_frame(m, tl, Rect::new(x, 0.0, avail * 0.6, b.h));
            }
            if dl != NIL {
                set_frame(m, dl, Rect::new(x + avail * 0.4, 0.0, avail * 0.6, b.h));
                msg(m, dl, "setTextAlignment:", &[2]);
            }
        }
        2 => {
            if tl != NIL {
                set_frame(m, tl, Rect::new(x, 0.0, 70.0, b.h));
                msg(m, tl, "setTextAlignment:", &[2]);
            }
            if dl != NIL {
                set_frame(m, dl, Rect::new(x + 80.0, 0.0, (avail - 80.0).max(0.0), b.h));
            }
        }
        3 => {
            if tl != NIL {
                set_frame(m, tl, Rect::new(x, 2.0, avail, b.h * 0.55));
            }
            if dl != NIL {
                set_frame(m, dl, Rect::new(x, b.h * 0.55, avail, b.h * 0.42));
            }
        }
        _ => {
            if tl != NIL {
                set_frame(m, tl, Rect::new(x, 0.0, avail, b.h));
            }
        }
    }
}

fn cell_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let (selected, highlighted, sel_style, acc, sep) = {
        let d = cell_data(m, this);
        (d.selected, d.highlighted, d.selection_style, d.accessory_type, d.separator)
    };
    if (selected || highlighted) && sel_style != 0 {
        let (top, bottom) = if sel_style == 2 { ([0.75, 0.75, 0.75], [0.55, 0.55, 0.55]) } else { ([0.02, 0.55, 0.96], [0.01, 0.37, 0.9]) };
        let steps = 12;
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let c = [top[0] + (bottom[0] - top[0]) * t, top[1] + (bottom[1] - top[1]) * t, top[2] + (bottom[2] - top[2]) * t, 1.0];
            crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(b.x, b.y + b.h * i as f32 / steps as f32, b.w, b.h / steps as f32 + 0.5), c);
        }
    }
    let white = selected && sel_style != 0;
    let glyph = match acc {
        1 => Some((">", if white { [1.0, 1.0, 1.0, 1.0] } else { [0.5, 0.5, 0.5, 1.0] })),
        2 => Some(("\u{24d8}", [0.15, 0.45, 0.95, 1.0])),
        3 => Some(("\u{2713}", if white { [1.0, 1.0, 1.0, 1.0] } else { [0.2, 0.3, 0.55, 1.0] })),
        _ => None,
    };
    if let Some((g, c)) = glyph {
        crate::frameworks::cg::set_fill_rgba(m, ctx, c);
        let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[18f32.to_bits()]);
        super::strings::draw_text_block(m, ctx, g, font, Rect::new(b.w - 28.0, b.y, 20.0, b.h), (1, 1), true);
    }
    if sep {
        let inset = effective_separator_inset(m, this);
        let w = (b.w - inset[1] - inset[3]).max(0.0);
        crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(b.x + inset[1], b.y + b.h - 1.0, w, 1.0), [0.88, 0.88, 0.88, 1.0]);
    }
}

macro_rules! cell_int {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = cell_data(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            cell_data(m, this).$field = v;
            set_needs_display(m, this);
            if let Some(d) = m.objc.host_mut::<ViewData>(this) {
                d.needs_layout = true;
            }
        }
    };
}

cell_int!(accessory_type, set_accessory_type, accessory_type);
cell_int!(selection_style, set_selection_style, selection_style);
cell_int!(editing_accessory_type, set_editing_accessory_type, editing_accessory_type);

macro_rules! cell_obj {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = cell_data(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut cell_data(m, this).$field, v);
            if old != NIL && old != v {
                remove_from_superview(m, old);
            }
            objc::release(m, old);
            if let Some(d) = m.objc.host_mut::<ViewData>(this) {
                d.needs_layout = true;
            }
        }
    };
}

cell_obj!(accessory_view, set_accessory_view, accessory_view);
cell_obj!(background_view, set_background_view, background_view);
cell_obj!(selected_background_view, set_selected_background_view, selected_background_view);
cell_obj!(editing_accessory_view, set_editing_accessory_view, editing_accessory_view);

fn cell_reuse_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = cell_data(m, this).reuse.clone();
    let r = match s {
        Some(s) => new_autoreleased(m, &s),
        None => NIL,
    };
    m.ret_u32(r);
}

fn cell_is_selected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cell_data(m, this).selected;
    m.ret_bool(r);
}

fn cell_set_selected(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    set_cell_selected(m, this, v);
}

fn cell_set_selected_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, bool, bool) = m.args();
    set_cell_selected(m, this, v);
}

fn cell_is_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cell_data(m, this).highlighted;
    m.ret_bool(r);
}

fn cell_set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    cell_data(m, this).highlighted = v;
    set_needs_display(m, this);
}

fn cell_set_highlighted_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, bool, bool) = m.args();
    cell_data(m, this).highlighted = v;
    set_needs_display(m, this);
}

fn cell_prepare_for_reuse(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = cell_data(m, this);
    d.selected = false;
    d.highlighted = false;
}

fn cell_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<CellData>(m, this) {
        let all = [d.content_view, d.text_label, d.detail_label, d.image_view, d.accessory_view, d.background_view, d.selected_background_view, d.editing_accessory_view];
        crate::foundation::util::release_all(m, &all);
    }
    scroll::call_view(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSIndexPath",
        superclass: Some("NSObject"),
        class_methods: &[
            ("indexPathForRow:inSection:", ip_for_row),
            ("indexPathForItem:inSection:", ip_for_row),
            ("indexPathWithIndex:", ip_with_index),
            ("indexPathWithIndexes:length:", ip_with_indexes),
        ],
        instance_methods: &[
            ("initWithIndexes:length:", ip_init_with_indexes),
            ("initWithIndex:", ip_init_with_index),
            ("row", ip_row),
            ("item", ip_row),
            ("section", ip_section),
            ("length", ip_length),
            ("indexAtPosition:", ip_index_at),
            ("indexPathByAddingIndex:", ip_by_adding_index),
            ("indexPathByRemovingLastIndex", ip_by_removing_last_index),
            ("isEqual:", ip_is_equal),
            ("hash", ip_hash),
            ("compare:", ip_compare),
            ("copyWithZone:", ip_copy),
            ("description", ip_description),
        ],
    },
    ClassTemplate {
        name: "UITableView",
        superclass: Some("UIScrollView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", init_with_frame),
            ("initWithFrame:style:", init_with_frame_style),
            ("initWithCoder:", init_with_coder),
            ("style", style),
            ("dataSource", data_source),
            ("setDataSource:", set_data_source),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("setEditing:animated:", table_set_editing_animated),
            ("setEditing:", table_set_editing),
            ("isEditing", table_is_editing),
            ("sectionIndexMinimumDisplayRowCount", table_section_index_minimum),
            ("setSectionIndexMinimumDisplayRowCount:", table_set_section_index_minimum),
            ("editing", table_is_editing),
            ("reloadData", reload_data),
            ("reloadSections:withRowAnimation:", reload_with_animation),
            ("reloadRowsAtIndexPaths:withRowAnimation:", reload_with_animation),
            ("insertRowsAtIndexPaths:withRowAnimation:", reload_with_animation),
            ("deleteRowsAtIndexPaths:withRowAnimation:", reload_with_animation),
            ("insertSections:withRowAnimation:", reload_with_animation),
            ("deleteSections:withRowAnimation:", reload_with_animation),
            ("beginUpdates", begin_updates),
            ("endUpdates", end_updates),
            ("layoutSubviews", layout_subviews),
            ("dequeueReusableCellWithIdentifier:", dequeue),
            ("cellForRowAtIndexPath:", cell_for_row),
            ("indexPathForCell:", index_path_for_cell),
            ("indexPathForRowAtPoint:", index_path_for_point),
            ("indexPathForSelectedRow", selected_path),
            ("selectRowAtIndexPath:animated:scrollPosition:", select_row_at),
            ("deselectRowAtIndexPath:animated:", deselect_row_at),
            ("scrollToRowAtIndexPath:atScrollPosition:animated:", scroll_to_row),
            ("visibleCells", visible_cells),
            ("indexPathsForVisibleRows", visible_paths),
            ("numberOfSections", number_of_sections),
            ("numberOfRowsInSection:", number_of_rows),
            ("rectForRowAtIndexPath:", rect_for_row),
            ("rectForSection:", rect_for_section),
            ("rectForHeaderInSection:", rect_for_header),
            ("rectForFooterInSection:", rect_for_footer),
            ("scrollToNearestSelectedRowAtScrollPosition:animated:", scroll_to_selected),
            ("tableHeaderView", table_header),
            ("setTableHeaderView:", set_table_header),
            ("tableFooterView", table_footer),
            ("setTableFooterView:", set_table_footer),
            ("rowHeight", row_height),
            ("setRowHeight:", set_row_height),
            ("sectionHeaderHeight", section_header_height),
            ("setSectionHeaderHeight:", set_section_header_height),
            ("sectionFooterHeight", section_footer_height),
            ("setSectionFooterHeight:", set_section_footer_height),
            ("separatorStyle", separator_style),
            ("setSeparatorStyle:", set_separator_style),
            ("separatorColor", separator_color),
            ("setSeparatorColor:", set_separator_color),
            ("allowsSelection", allows_selection),
            ("setAllowsSelection:", set_allows_selection),
            ("touchesBegan:withEvent:", t_touches_began),
            ("touchesMoved:withEvent:", t_touches_moved),
            ("touchesEnded:withEvent:", t_touches_ended),
            ("touchesCancelled:withEvent:", t_touches_cancelled),
            ("dealloc", table_dealloc),
        ],
    },
    ClassTemplate {
        name: "UITableViewCell",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithStyle:reuseIdentifier:", cell_init_with_style),
            ("initWithFrame:reuseIdentifier:", cell_init_with_frame_reuse),
            ("initWithFrame:", cell_init_with_frame),
            ("initWithCoder:", cell_init_with_coder),
            ("textLabel", cell_text_label),
            ("text", legacy_text),
            ("setText:", legacy_set_text),
            ("font", legacy_font),
            ("setFont:", legacy_set_font),
            ("textColor", legacy_text_color),
            ("setTextColor:", legacy_set_text_color),
            ("selectedTextColor", legacy_selected_text_color),
            ("setSelectedTextColor:", legacy_set_selected_text_color),
            ("textAlignment", legacy_alignment),
            ("setTextAlignment:", legacy_set_alignment),
            ("lineBreakMode", legacy_line_break),
            ("setLineBreakMode:", legacy_set_line_break),
            ("image", legacy_image),
            ("setImage:", legacy_set_image),
            ("selectedImage", legacy_selected_image),
            ("setSelectedImage:", legacy_set_selected_image),
            ("detailTextLabel", cell_detail_label),
            ("imageView", cell_image_view),
            ("contentView", cell_content_view),
            ("reuseIdentifier", cell_reuse_identifier),
            ("accessoryType", accessory_type),
            ("setAccessoryType:", set_accessory_type),
            ("selectionStyle", selection_style),
            ("setSelectionStyle:", set_selection_style),
            ("accessoryView", accessory_view),
            ("setAccessoryView:", set_accessory_view),
            ("editingAccessoryType", editing_accessory_type),
            ("setEditingAccessoryType:", set_editing_accessory_type),
            ("editingAccessoryView", editing_accessory_view),
            ("setEditingAccessoryView:", set_editing_accessory_view),
            ("backgroundView", background_view),
            ("setBackgroundView:", set_background_view),
            ("selectedBackgroundView", selected_background_view),
            ("setSelectedBackgroundView:", set_selected_background_view),
            ("isSelected", cell_is_selected),
            ("setSelected:", cell_set_selected),
            ("setSelected:animated:", cell_set_selected_animated),
            ("isHighlighted", cell_is_highlighted),
            ("setHighlighted:", cell_set_highlighted),
            ("setHighlighted:animated:", cell_set_highlighted_animated),
            ("prepareForReuse", cell_prepare_for_reuse),
            ("layoutSubviews", cell_layout),
            ("drawRect:", cell_draw),
            ("dealloc", cell_dealloc),
        ],
    },
    ClassTemplate { name: "UITableViewCellContentView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    crate::objc::ClassTemplate {
    name: "UILocalizedIndexedCollation",
    superclass: Some("NSObject"),
    class_methods: &[("currentCollation", collation_current)],
    instance_methods: &[
        ("sectionTitles", collation_titles),
        ("sectionIndexTitles", collation_titles),
        ("sectionForSectionIndexTitleAtIndex:", collation_section_for_index_title),
        ("sectionForObject:collationStringSelector:", collation_section_for_object),
        ("sortedArrayFromArray:collationStringSelector:", collation_sorted),
    ],
},
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TableEditing(bool);

fn apply_editing(m: &mut Machine, this: Id, on: bool) {
    if on {
        m.crash("UITableView editing mode (delete and reorder controls) is not implemented");
    }
    super::ext::<TableEditing>(m, this).0 = false;
}

fn table_set_editing_animated(m: &mut Machine) {
    let (this, _sel, on, _animated): (Id, Sel, bool, bool) = m.args();
    apply_editing(m, this, on);
}

fn table_set_editing(m: &mut Machine) {
    let (this, _sel, on): (Id, Sel, bool) = m.args();
    apply_editing(m, this, on);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SectionIndexMinimum(i32);

fn table_section_index_minimum(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<SectionIndexMinimum>(m, this).map(|s| s.0).unwrap_or(0);
    m.ret_i32(r);
}

fn table_set_section_index_minimum(m: &mut Machine) {
    let (this, _sel, n): (Id, Sel, i32) = m.args();
    super::ext::<SectionIndexMinimum>(m, this).0 = n;
}

fn table_is_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<TableEditing>(m, this).is_some_and(|e| e.0);
    m.ret_bool(r);
}

fn legacy_get(m: &mut Machine, part: &str, sel: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let target = msg(m, this, part, &[]);
    let r = if target == NIL { NIL } else { msg(m, target, sel, &[]) };
    m.ret_u32(r);
}

fn legacy_set(m: &mut Machine, part: &str, sel: &str) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let target = msg(m, this, part, &[]);
    if target != NIL {
        msg(m, target, sel, &[v]);
    }
}

fn legacy_text(m: &mut Machine) {
    legacy_get(m, "textLabel", "text");
}

fn legacy_set_text(m: &mut Machine) {
    legacy_set(m, "textLabel", "setText:");
}

fn legacy_font(m: &mut Machine) {
    legacy_get(m, "textLabel", "font");
}

fn legacy_set_font(m: &mut Machine) {
    legacy_set(m, "textLabel", "setFont:");
}

fn legacy_text_color(m: &mut Machine) {
    legacy_get(m, "textLabel", "textColor");
}

fn legacy_set_text_color(m: &mut Machine) {
    legacy_set(m, "textLabel", "setTextColor:");
}

fn legacy_selected_text_color(m: &mut Machine) {
    legacy_get(m, "textLabel", "highlightedTextColor");
}

fn legacy_set_selected_text_color(m: &mut Machine) {
    legacy_set(m, "textLabel", "setHighlightedTextColor:");
}

fn legacy_alignment(m: &mut Machine) {
    legacy_get(m, "textLabel", "textAlignment");
}

fn legacy_set_alignment(m: &mut Machine) {
    legacy_set(m, "textLabel", "setTextAlignment:");
}

fn legacy_line_break(m: &mut Machine) {
    legacy_get(m, "textLabel", "lineBreakMode");
}

fn legacy_set_line_break(m: &mut Machine) {
    legacy_set(m, "textLabel", "setLineBreakMode:");
}

fn legacy_image(m: &mut Machine) {
    legacy_get(m, "imageView", "image");
}

fn legacy_set_image(m: &mut Machine) {
    legacy_set(m, "imageView", "setImage:");
}

fn legacy_selected_image(m: &mut Machine) {
    legacy_get(m, "imageView", "highlightedImage");
}

fn legacy_set_selected_image(m: &mut Machine) {
    legacy_set(m, "imageView", "setHighlightedImage:");
}

const SECTION_TITLES: [&str; 27] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "#"];

fn collation_current(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let key = objc::class_named(m, "UILocalizedIndexedCollation");
    if super::ext_get::<CollationSingleton>(m, key).is_none() {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        super::ext::<CollationSingleton>(m, key).0 = o;
    }
    let r = super::ext_get::<CollationSingleton>(m, key).map(|s| s.0).unwrap_or(NIL);
    m.ret_u32(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CollationSingleton(Id);

fn collation_titles(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let items: Vec<Id> = SECTION_TITLES.iter().map(|t| crate::foundation::string::get_or_constant(m, t)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn collation_section_for_index_title(m: &mut Machine) {
    let (_this, _sel, i): (Id, Sel, u32) = m.args();
    m.ret_u32(i.min(SECTION_TITLES.len() as u32 - 1));
}

fn section_of(text: &str) -> u32 {
    let first = text.trim_start().chars().next().map(|c| c.to_uppercase().next().unwrap_or(c));
    match first {
        Some(c) if c.is_ascii_uppercase() => c as u32 - 'A' as u32,
        Some(c) => match c {
            'À'..='Å' => 0,
            'Ç' => 2,
            'È'..='Ë' => 4,
            'Ì'..='Ï' => 8,
            'Ñ' => 13,
            'Ò'..='Ö' => 14,
            'Ù'..='Ü' => 20,
            _ => 26,
        },
        None => 26,
    }
}

fn collation_string(m: &mut Machine, o: Id, sel: Sel) -> String {
    let (s, _) = objc::msg_send(m, o, sel, &[]);
    if s == NIL { String::new() } else { crate::foundation::string::to_rust(m, s) }
}

fn collation_section_for_object(m: &mut Machine) {
    let (_this, _sel, o, s): (Id, Sel, Id, Sel) = m.args();
    let text = collation_string(m, o, s);
    m.ret_u32(section_of(&text));
}

fn collation_sorted(m: &mut Machine) {
    let (_this, _sel, arr, s): (Id, Sel, Id, Sel) = m.args();
    let items = crate::foundation::array::items_of(m, arr);
    let mut keyed: Vec<(String, Id)> = items.iter().map(|o| (collation_string(m, *o, s).to_lowercase(), *o)).collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    let sorted: Vec<Id> = keyed.into_iter().map(|(_, o)| o).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &sorted);
    m.ret_u32(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct CellAction(pub Sel);

fn cell_set_accessory_action(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    ext::<CellAction>(m, this).0 = s;
}

fn cell_accessory_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<CellAction>(m, this).map(|a| a.0).unwrap_or(0);
    m.ret_u32(r);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UITableViewCell",
        class_methods: &[],
        instance_methods: &[
            ("setAccessoryAction:", cell_set_accessory_action),
            ("accessoryAction", cell_accessory_action),
            ("separatorInset", separator_inset),
            ("setSeparatorInset:", set_separator_inset),
            ("indentationLevel", indentation_level),
            ("setIndentationLevel:", set_indentation_level),
            ("indentationWidth", indentation_width),
            ("setIndentationWidth:", set_indentation_width),
            ("shouldIndentWhileEditing", should_indent_while_editing),
            ("setShouldIndentWhileEditing:", set_should_indent_while_editing),
        ],
    },
    CategoryTemplate {
        class: "UITableView",
        class_methods: &[],
        instance_methods: &[
            ("registerClass:forCellReuseIdentifier:", register_cell_class),
            ("registerNib:forCellReuseIdentifier:", register_cell_nib),
            ("dequeueReusableCellWithIdentifier:forIndexPath:", dequeue_for_index_path),
            ("indexPathsForRowsInRect:", index_paths_in_rect),
            ("estimatedRowHeight", estimated_row_height),
            ("setEstimatedRowHeight:", set_estimated_row_height),
            ("estimatedSectionHeaderHeight", estimated_header_height),
            ("setEstimatedSectionHeaderHeight:", set_estimated_header_height),
            ("estimatedSectionFooterHeight", estimated_footer_height),
            ("setEstimatedSectionFooterHeight:", set_estimated_footer_height),
            ("indexPathsForSelectedRows", selected_paths),
            ("allowsMultipleSelection", allows_multiple_selection),
            ("setAllowsMultipleSelection:", set_allows_multiple_selection),
            ("allowsMultipleSelectionDuringEditing", allows_multiple_selection_during_editing),
            ("setAllowsMultipleSelectionDuringEditing:", set_allows_multiple_selection_during_editing),
            ("moveRowAtIndexPath:toIndexPath:", move_row),
            ("allowsSelectionDuringEditing", allows_selection_during_editing),
            ("setAllowsSelectionDuringEditing:", set_allows_selection_during_editing),
            ("separatorInset", separator_inset),
            ("setSeparatorInset:", set_separator_inset),
            ("sectionIndexColor", section_index_color),
            ("setSectionIndexColor:", set_section_index_color),
            ("sectionIndexBackgroundColor", section_index_background),
            ("setSectionIndexBackgroundColor:", set_section_index_background),
            ("sectionIndexTrackingBackgroundColor", section_index_tracking_background),
            ("setSectionIndexTrackingBackgroundColor:", set_section_index_tracking_background),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_rects_stack_headers_rows_and_footers() {
        let first = [44.0, 44.0];
        let second = [30.0];
        let secs: Vec<(f32, &[f32], f32)> = vec![(22.0, &first, 10.0), (22.0, &second, 0.0)];
        let (whole, head, foot) = section_rects(50.0, &secs, 1).expect("section");
        assert_eq!((whole.y, whole.h), (50.0 + 22.0 + 88.0 + 10.0, 52.0));
        assert_eq!((head.y, head.h), (170.0, 22.0));
        assert_eq!((foot.y, foot.h), (222.0, 0.0));
        assert!(section_rects(0.0, &secs, 2).is_none());
    }

    #[test]
    fn automatic_dimension_rows_size_themselves_from_their_constraints() {
        let mut b = crate::testbench::Bench::new();
        let cell = b.class_msg("UITableViewCell", "alloc", &[]);
        let cell = b.msg(cell, "initWithStyle:reuseIdentifier:", &[0, NIL]);
        let content = b.msg(cell, "contentView", &[]);
        let c = b.class_msg("NSLayoutConstraint", "constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:", &[content, 8, 0, NIL, 0, 1f32.to_bits(), 80f32.to_bits()]);
        b.msg(content, "addConstraint:", &[c]);
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchSelfSizingSource");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let one = crate::libc::thumb_code(&mut b.m, &[0x2001, 0x4770]);
        let give_cell = crate::libc::thumb_code(&mut b.m, &[0x4800, 0x4770, cell as u16, (cell >> 16) as u16]);
        for (sel, imp, types) in [("tableView:numberOfRowsInSection:", one, "i16@0:4@8i12"), ("tableView:cellForRowAtIndexPath:", give_cell, "@16@0:4@8@12")] {
            let s = objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        let ds = b.class_msg("BenchSelfSizingSource", "new", &[]);
        let t = b.class_msg("UITableView", "alloc", &[]);
        let t = b.msg(t, "initWithFrame:style:", &[0, 0, 320f32.to_bits(), 480f32.to_bits(), 0]);
        b.msg(t, "setRowHeight:", &[AUTOMATIC_DIMENSION.to_bits()]);
        b.msg(t, "setDataSource:", &[ds]);
        b.msg(t, "reloadData", &[]);
        let heights = ext_get::<TableData>(&b.m, t).map(|d| d.sections[0].heights.clone()).expect("table");
        assert_eq!(heights, vec![80.0]);
    }

    #[test]
    fn registered_cell_classes_are_dequeued_by_identifier() {
        let mut b = crate::testbench::Bench::new();
        let t = b.class_msg("UITableView", "alloc", &[]);
        let t = b.msg(t, "initWithFrame:style:", &[0, 0, 320f32.to_bits(), 480f32.to_bits(), 0]);
        let ident = b.string("cell");
        assert_eq!(b.msg(t, "dequeueReusableCellWithIdentifier:", &[ident]), NIL);
        let cls = objc::class_named(&b.m, "UITableViewCell");
        b.msg(t, "registerClass:forCellReuseIdentifier:", &[cls, ident]);
        let c = b.msg(t, "dequeueReusableCellWithIdentifier:", &[ident]);
        assert!(objc::is_kind_of(&b.m, c, "UITableViewCell"));
        let rid = b.msg(c, "reuseIdentifier", &[]);
        assert_eq!(b.string_of(rid).as_deref(), Some("cell"));
        assert_eq!(b.msg(t, "indexPathsForSelectedRows", &[]), NIL);
    }

    fn selected_keys(b: &mut crate::testbench::Bench, t: Id) -> Vec<(u32, u32)> {
        let list = b.msg(t, "indexPathsForSelectedRows", &[]);
        crate::foundation::array::items_of(&mut b.m, list).into_iter().map(|ip| path_of(&b.m, ip)).collect()
    }

    #[test]
    fn multiple_selection_keeps_every_row_and_taps_toggle_them() {
        let mut b = crate::testbench::Bench::new();
        let t = b.class_msg("UITableView", "alloc", &[]);
        let t = b.msg(t, "initWithFrame:style:", &[0, 0, 320f32.to_bits(), 480f32.to_bits(), 0]);
        assert_eq!(b.msg(t, "allowsMultipleSelection", &[]), 0);
        b.msg(t, "setAllowsMultipleSelection:", &[1]);
        assert_eq!(b.msg(t, "allowsMultipleSelection", &[]), 1);
        for row in [3, 1] {
            let ip = index_path(&mut b.m, 0, row);
            b.msg(t, "selectRowAtIndexPath:animated:scrollPosition:", &[ip, 0, 0]);
        }
        assert_eq!(selected_keys(&mut b, t), vec![(0, 1), (0, 3)]);
        let first = b.msg(t, "indexPathForSelectedRow", &[]);
        assert_eq!(path_of(&b.m, first), (0, 1));
        user_select(&mut b.m, t, (0, 3));
        assert_eq!(selected_keys(&mut b, t), vec![(0, 1)]);
        user_select(&mut b.m, t, (0, 2));
        assert_eq!(selected_keys(&mut b, t), vec![(0, 1), (0, 2)]);
        let ip = index_path(&mut b.m, 0, 1);
        b.msg(t, "deselectRowAtIndexPath:animated:", &[ip, 0]);
        assert_eq!(selected_keys(&mut b, t), vec![(0, 2)]);
        user_select(&mut b.m, t, (0, 4));
        b.msg(t, "setAllowsMultipleSelection:", &[0]);
        assert_eq!(selected_keys(&mut b, t), vec![(0, 2)]);
        user_select(&mut b.m, t, (0, 5));
        assert_eq!(selected_keys(&mut b, t), vec![(0, 5)]);
        b.msg(t, "setAllowsMultipleSelectionDuringEditing:", &[1]);
        assert_eq!(b.msg(t, "allowsMultipleSelectionDuringEditing", &[]), 1);
    }
}

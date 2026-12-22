use super::geometry::{Point, Rect, Size};
use super::view::{bounds_of, set_needs_display};
use super::{ext, ext_take};
use crate::abi::VaList;
use crate::foundation::coder;
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, msg, msg_class, responds_to, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const ROW: f32 = 44.0;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct PickerData {
    data_source: Id,
    delegate: Id,
    selected: Vec<i32>,
    offsets: Vec<f32>,
    shows_indicator: bool,
    drag: Option<(usize, f32, f32, bool)>,
    row_views: Vec<Vec<(i32, Id)>>,
}

fn picker(m: &mut Machine, v: Id) -> &mut PickerData {
    ext::<PickerData>(m, v)
}

fn components(m: &mut Machine, v: Id) -> usize {
    let ds = picker(m, v).data_source;
    if ds == NIL || !responds_to(m, ds, "numberOfComponentsInPickerView:") {
        return 0;
    }
    msg(m, ds, "numberOfComponentsInPickerView:", &[v]) as usize
}

fn rows(m: &mut Machine, v: Id, c: usize) -> i32 {
    let ds = picker(m, v).data_source;
    if ds == NIL || !responds_to(m, ds, "pickerView:numberOfRowsInComponent:") {
        return 0;
    }
    msg(m, ds, "pickerView:numberOfRowsInComponent:", &[v, c as u32]) as i32
}

fn ensure_state(m: &mut Machine, v: Id) -> usize {
    let n = components(m, v);
    let d = picker(m, v);
    d.selected.resize(n, 0);
    d.offsets.resize(n, 0.0);
    n
}

fn component_widths(m: &mut Machine, v: Id, n: usize) -> Vec<f32> {
    let b = bounds_of(m, v);
    let dl = picker(m, v).delegate;
    let avail = b.w - 18.0 - (n.saturating_sub(1)) as f32 * 4.0;
    let mut widths = Vec::with_capacity(n);
    let mut fixed = 0.0;
    let mut flexible = 0;
    for c in 0..n {
        let w = if dl != NIL && responds_to(m, dl, "pickerView:widthForComponent:") {
            let s = objc::sel(m, "pickerView:widthForComponent:");
            let cls = objc::isa(m, dl);
            let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
            Some(m.call_guest_f32(imp, &[dl, s, v, c as u32]))
        } else {
            None
        };
        if let Some(w) = w {
            fixed += w;
        } else {
            flexible += 1;
        }
        widths.push(w);
    }
    let flex_w = if flexible > 0 { ((avail - fixed) / flexible as f32).max(0.0) } else { 0.0 };
    widths.into_iter().map(|w| w.unwrap_or(flex_w)).collect()
}

fn uses_views(m: &mut Machine, v: Id) -> bool {
    let dl = picker(m, v).delegate;
    dl != NIL && responds_to(m, dl, "pickerView:viewForRow:forComponent:reusingView:")
}

fn layout_rows(m: &mut Machine, v: Id) {
    if !uses_views(m, v) {
        return;
    }
    let n = ensure_state(m, v);
    picker(m, v).row_views.resize_with(n, Vec::new);
    let b = bounds_of(m, v);
    let widths = component_widths(m, v, n);
    let dl = picker(m, v).delegate;
    let mid = b.y + b.h / 2.0;
    let mut x = b.x + 9.0;
    for (c, w) in widths.iter().enumerate() {
        let count = rows(m, v, c);
        let (sel, off) = {
            let d = picker(m, v);
            (d.selected[c], d.offsets[c])
        };
        let center_row = sel as f32 + off / ROW;
        let first = ((center_row - b.h / 2.0 / ROW) - 1.0).floor().max(0.0) as i32;
        let last = (((center_row + b.h / 2.0 / ROW) + 1.0).ceil() as i32).min(count - 1);
        let old = std::mem::take(&mut picker(m, v).row_views[c]);
        let mut spare: Vec<Id> = Vec::new();
        let mut kept: Vec<(i32, Id)> = Vec::new();
        for (r, view) in old {
            if r >= first && r <= last {
                kept.push((r, view));
            } else {
                super::view::remove_from_superview(m, view);
                spare.push(view);
            }
        }
        let mut next = Vec::new();
        for r in first..=last {
            let reuse = kept.iter().find(|(k, _)| *k == r).map(|x| x.1).or_else(|| spare.pop()).unwrap_or(NIL);
            let view = msg(m, dl, "pickerView:viewForRow:forComponent:reusingView:", &[v, r as u32, c as u32, reuse]);
            if view == NIL {
                continue;
            }
            if view != reuse {
                objc::retain(m, view);
                if reuse != NIL {
                    super::view::remove_from_superview(m, reuse);
                    objc::release(m, reuse);
                }
            }
            kept.retain(|(k, _)| *k != r);
            let f = super::view::frame_of(m, view);
            let y = mid + (r as f32 - center_row) * ROW - ROW / 2.0;
            let vw = if f.w > 0.0 { f.w.min(*w) } else { *w };
            let vh = if f.h > 0.0 { f.h } else { ROW };
            super::view::set_frame(m, view, Rect::new(x + (w - vw) / 2.0, y + (ROW - vh) / 2.0, vw, vh));
            super::view::add_subview(m, v, view);
            next.push((r, view));
        }
        for (_, stale) in kept {
            super::view::remove_from_superview(m, stale);
            objc::release(m, stale);
        }
        for s in spare {
            objc::release(m, s);
        }
        picker(m, v).row_views[c] = next;
        x += w + 4.0;
    }
}

fn picker_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    layout_rows(m, this);
}

fn title_for(m: &mut Machine, v: Id, row: i32, c: usize) -> String {
    let dl = picker(m, v).delegate;
    if dl != NIL && responds_to(m, dl, "pickerView:titleForRow:forComponent:") {
        let t = msg(m, dl, "pickerView:titleForRow:forComponent:", &[v, row as u32, c as u32]);
        if t != NIL {
            return to_rust(m, t);
        }
    }
    "?".to_string()
}

fn draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let n = ensure_state(m, this);
    let cg = crate::frameworks::cg::fill_rect_rgba;
    cg(m, ctx, b, [0.18, 0.18, 0.22, 1.0]);
    let widths = component_widths(m, this, n);
    let mid = b.y + b.h / 2.0;
    let mut x = b.x + 9.0;
    let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[20f32.to_bits()]);
    let views = uses_views(m, this);
    for (c, w) in widths.iter().enumerate() {
        cg(m, ctx, Rect::new(x, b.y + 9.0, *w, b.h - 18.0), [0.97, 0.97, 0.97, 1.0]);
        let count = rows(m, this, c);
        let (sel, off) = {
            let d = picker(m, this);
            (d.selected[c], d.offsets[c])
        };
        let center_row = sel as f32 + off / ROW;
        let first = (center_row - (b.h / 2.0 / ROW) - 1.0).floor() as i32;
        let last = (center_row + (b.h / 2.0 / ROW) + 1.0).ceil() as i32;
        for r in first.max(0)..=last.min(count - 1) {
            if views {
                break;
            }
            let y = mid + (r as f32 - center_row) * ROW - ROW / 2.0;
            if y + ROW < b.y + 9.0 || y > b.y + b.h - 9.0 {
                continue;
            }
            let t = title_for(m, this, r, c);
            crate::frameworks::cg::set_fill_rgba(m, ctx, [0.1, 0.1, 0.1, 1.0]);
            super::strings::draw_text_block(m, ctx, &t, font, Rect::new(x + 8.0, y, w - 16.0, ROW), (1, 1), true);
        }
        x += w + 4.0;
    }
    cg(m, ctx, Rect::new(b.x + 4.0, mid - ROW / 2.0, b.w - 8.0, ROW), [0.55, 0.6, 0.85, 0.35]);
    cg(m, ctx, Rect::new(b.x + 4.0, mid - ROW / 2.0, b.w - 8.0, 1.0), [0.4, 0.45, 0.7, 1.0]);
    cg(m, ctx, Rect::new(b.x + 4.0, mid + ROW / 2.0 - 1.0, b.w - 8.0, 1.0), [0.4, 0.45, 0.7, 1.0]);
}

fn local(m: &mut Machine, this: Id, touches: Id) -> Option<Point> {
    let t = crate::foundation::set::items_of(m, touches).first().copied()?;
    let wp = m.objc.host::<super::touch::TouchData>(t).map(|d| d.location)?;
    Some(super::view::from_window(m, this, wp))
}

fn component_at(m: &mut Machine, this: Id, x: f32) -> Option<usize> {
    let n = ensure_state(m, this);
    let widths = component_widths(m, this, n);
    let b = bounds_of(m, this);
    let mut cx = b.x + 9.0;
    for (c, w) in widths.iter().enumerate() {
        if x >= cx && x < cx + w + 4.0 {
            return Some(c);
        }
        cx += w + 4.0;
    }
    None
}

fn touches_began(m: &mut Machine) {
    let (this, _sel, touches, _e): (Id, Sel, Id, Id) = m.args();
    let Some(p) = local(m, this, touches) else {
        return;
    };
    if let Some(c) = component_at(m, this, p.x) {
        picker(m, this).drag = Some((c, p.y, p.y, false));
    }
}

fn touches_moved(m: &mut Machine) {
    let (this, _sel, touches, _e): (Id, Sel, Id, Id) = m.args();
    let Some(p) = local(m, this, touches) else {
        return;
    };
    let Some((c, start, _, moved)) = picker(m, this).drag else {
        return;
    };
    let dy = p.y - start;
    let moved = moved || dy.abs() > 6.0;
    let d = picker(m, this);
    d.drag = Some((c, start, p.y, moved));
    if moved {
        d.offsets[c] = -dy;
        set_needs_display(m, this);
        layout_rows(m, this);
    }
}

fn select(m: &mut Machine, this: Id, c: usize, row: i32, notify: bool) {
    let count = rows(m, this, c);
    let row = row.clamp(0, (count - 1).max(0));
    let d = picker(m, this);
    d.selected[c] = row;
    d.offsets[c] = 0.0;
    set_needs_display(m, this);
    layout_rows(m, this);
    if notify {
        let dl = picker(m, this).delegate;
        if dl != NIL && responds_to(m, dl, "pickerView:didSelectRow:inComponent:") {
            msg(m, dl, "pickerView:didSelectRow:inComponent:", &[this, row as u32, c as u32]);
        }
    }
}

fn touches_ended(m: &mut Machine) {
    let (this, _sel, touches, _e): (Id, Sel, Id, Id) = m.args();
    let Some((c, start, last, moved)) = picker(m, this).drag.take() else {
        return;
    };
    let cur = picker(m, this).selected[c];
    let target = if moved {
        cur + ((start - last) / ROW).round() as i32
    } else {
        let b = bounds_of(m, this);
        let p = local(m, this, touches).unwrap_or(Point { x: 0.0, y: last });
        cur + ((p.y - (b.y + b.h / 2.0)) / ROW).round() as i32
    };
    select(m, this, c, target, true);
}

fn touches_cancelled(m: &mut Machine) {
    let (this, _sel, _t, _e): (Id, Sel, Id, Id) = m.args();
    if let Some((c, _, _, _)) = picker(m, this).drag.take() {
        picker(m, this).offsets[c] = 0.0;
        set_needs_display(m, this);
    }
}

fn select_row(m: &mut Machine) {
    let (this, _sel, row, c, _animated): (Id, Sel, i32, u32, bool) = m.args();
    let n = ensure_state(m, this);
    if (c as usize) < n {
        select(m, this, c as usize, row, false);
    }
}

fn selected_row(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, u32) = m.args();
    let n = ensure_state(m, this);
    let r = if (c as usize) < n { picker(m, this).selected[c as usize] } else { -1 };
    m.ret_i32(r);
}

fn number_of_components(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = components(m, this) as u32;
    m.ret_u32(r);
}

fn number_of_rows(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, u32) = m.args();
    let r = rows(m, this, c as usize);
    m.ret_i32(r);
}

fn reload_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = ensure_state(m, this);
    for c in 0..n {
        let count = rows(m, this, c);
        let d = picker(m, this);
        d.selected[c] = d.selected[c].clamp(0, (count - 1).max(0));
    }
    set_needs_display(m, this);
    layout_rows(m, this);
}

fn reload_component(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, u32) = m.args();
    let n = ensure_state(m, this);
    if (c as usize) < n {
        let count = rows(m, this, c as usize);
        let d = picker(m, this);
        d.selected[c as usize] = d.selected[c as usize].clamp(0, (count - 1).max(0));
    }
    set_needs_display(m, this);
}

fn row_size(m: &mut Machine) {
    let (dest, (this, _sel, c)): (GuestPtr, (Id, Sel, u32)) = m.args_stret();
    let n = ensure_state(m, this);
    let w = component_widths(m, this, n).get(c as usize).copied().unwrap_or(0.0);
    m.ret_struct(dest, Size { w, h: ROW });
}

fn view_for_row(m: &mut Machine) {
    let (this, _sel, row, c): (Id, Sel, i32, u32) = m.args();
    let r = picker(m, this).row_views.get(c as usize).and_then(|v| v.iter().find(|(k, _)| *k == row).map(|x| x.1)).unwrap_or(NIL);
    m.ret_u32(r);
}

macro_rules! weak_prop {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = picker(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            picker(m, this).$field = v;
            set_needs_display(m, this);
        }
    };
}

weak_prop!(data_source, set_data_source, data_source);
weak_prop!(delegate, set_delegate, delegate);

fn shows_indicator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = picker(m, this).shows_indicator;
    m.ret_bool(r);
}

fn set_shows_indicator(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    picker(m, this).shows_indicator = v;
}

fn call_view(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let h = if f.h > 0.0 { 216.0 } else { f.h };
    let r = call_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), h.to_bits()]);
    picker(m, r);
    if let Some(v) = m.objc.host_mut::<super::view::ViewData>(r) {
        v.clips = true;
    }
    m.ret_u32(r);
}

fn init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    super::nib::decode_view(m, this, c);
    let ds = coder::decode_object(m, c, "UIDataSource");
    let dl = coder::decode_object(m, c, "UIDelegate");
    let shows = coder::decode_bool(m, c, "UIShowsSelectionIndicator");
    let d = picker(m, this);
    d.data_source = ds;
    d.delegate = dl;
    d.shows_indicator = shows;
    if let Some(v) = m.objc.host_mut::<super::view::ViewData>(this) {
        v.clips = true;
    }
    m.ret_u32(this);
}

fn picker_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PickerData>(m, this) {
        let all: Vec<Id> = d.row_views.iter().flatten().map(|x| x.1).collect();
        crate::foundation::util::release_all(m, &all);
    }
    call_view(m, this, "dealloc", &[]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SheetData {
    title: Id,
    delegate: Id,
    buttons: Vec<Id>,
    cancel: i32,
    destructive: i32,
    first_other: i32,
    style: i32,
    visible: bool,
}

fn sheet(m: &mut Machine, v: Id) -> &mut SheetData {
    ext::<SheetData>(m, v)
}

fn sheet_init(m: &mut Machine) {
    let (this, _sel, title, delegate, cancel, destructive, other, mut va): (Id, Sel, Id, Id, Id, Id, Id, VaList) = m.args();
    super::view::init_view(m, this, Rect::new(0.0, 0.0, 320.0, 200.0));
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    let mut buttons = Vec::new();
    let mut destructive_index = -1;
    if destructive != NIL {
        destructive_index = 0;
        buttons.push(msg(m, destructive, "copy", &[]));
    }
    let first_other = buttons.len() as i32;
    let mut o = other;
    while o != NIL {
        buttons.push(msg(m, o, "copy", &[]));
        o = va.next(m);
    }
    let mut cancel_index = -1;
    if cancel != NIL {
        cancel_index = buttons.len() as i32;
        buttons.push(msg(m, cancel, "copy", &[]));
    }
    let d = sheet(m, this);
    d.title = title;
    d.delegate = delegate;
    d.buttons = buttons;
    d.cancel = cancel_index;
    d.destructive = destructive_index;
    d.first_other = first_other;
    m.ret_u32(this);
}

fn sheet_add_button(m: &mut Machine) {
    let (this, _sel, title): (Id, Sel, Id) = m.args();
    let t = msg(m, title, "copy", &[]);
    let d = sheet(m, this);
    d.buttons.push(t);
    let r = d.buttons.len() as i32 - 1;
    m.ret_i32(r);
}

fn sheet_show(m: &mut Machine) {
    let (this, _sel, _view): (Id, Sel, Id) = m.args();
    if sheet(m, this).visible {
        return;
    }
    sheet(m, this).visible = true;
    objc::retain(m, this);
    let dl = sheet(m, this).delegate;
    if dl != NIL && responds_to(m, dl, "willPresentActionSheet:") {
        msg(m, dl, "willPresentActionSheet:", &[this]);
    }
    let (title, buttons, cancel, destructive) = {
        let d = sheet(m, this);
        (d.title, d.buttons.clone(), d.cancel, d.destructive)
    };
    let t = if title == NIL { String::new() } else { to_rust(m, title) };
    let labels: Vec<String> = buttons.iter().map(|b| to_rust(m, *b)).collect();
    let c = (cancel >= 0).then_some(cancel as usize);
    let dsx = (destructive >= 0).then_some(destructive as usize);
    super::alert_dialog::show_sheet(m, this, &t, &labels, c, dsx);
    if dl != NIL && responds_to(m, dl, "didPresentActionSheet:") {
        msg(m, dl, "didPresentActionSheet:", &[this]);
    }
}

fn sheet_show_from(m: &mut Machine) {
    let (this, _sel, _from, _animated): (Id, Sel, Id, bool) = m.args();
    let s = objc::sel(m, "showInView:");
    objc::msg_send(m, this, s, &[NIL]);
}

fn finish_sheet(m: &mut Machine, this: Id, index: i32) {
    if !sheet(m, this).visible {
        return;
    }
    let dl = sheet(m, this).delegate;
    if dl != NIL && responds_to(m, dl, "actionSheet:willDismissWithButtonIndex:") {
        msg(m, dl, "actionSheet:willDismissWithButtonIndex:", &[this, index as u32]);
    }
    sheet(m, this).visible = false;
    super::alert_dialog::remove(m, this);
    if dl != NIL && responds_to(m, dl, "actionSheet:didDismissWithButtonIndex:") {
        msg(m, dl, "actionSheet:didDismissWithButtonIndex:", &[this, index as u32]);
    }
    objc::release(m, this);
}

pub fn sheet_clicked(m: &mut Machine, this: Id, index: i32) {
    let dl = sheet(m, this).delegate;
    let cancel = sheet(m, this).cancel;
    if index == cancel && dl != NIL && responds_to(m, dl, "actionSheetCancel:") {
        msg(m, dl, "actionSheetCancel:", &[this]);
    }
    if dl != NIL && responds_to(m, dl, "actionSheet:clickedButtonAtIndex:") {
        msg(m, dl, "actionSheet:clickedButtonAtIndex:", &[this, index as u32]);
    }
    finish_sheet(m, this, index);
}

fn sheet_dismiss(m: &mut Machine) {
    let (this, _sel, index, _animated): (Id, Sel, i32, bool) = m.args();
    finish_sheet(m, this, index);
}

macro_rules! sheet_int {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = sheet(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            sheet(m, this).$field = v;
        }
    };
}

sheet_int!(sheet_cancel, sheet_set_cancel, cancel);
sheet_int!(sheet_destructive, sheet_set_destructive, destructive);
sheet_int!(sheet_style, sheet_set_style, style);

fn sheet_first_other(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = sheet(m, this);
    let r = if (d.first_other as usize) < d.buttons.len() && d.first_other != d.cancel { d.first_other } else { -1 };
    m.ret_i32(r);
}

fn sheet_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sheet(m, this).buttons.len() as i32;
    m.ret_i32(r);
}

fn sheet_button_title(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    let r = sheet(m, this).buttons.get(i as usize).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn sheet_title(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sheet(m, this).title;
    m.ret_u32(r);
}

fn sheet_set_title(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    let old = std::mem::replace(&mut sheet(m, this).title, t);
    objc::release(m, old);
}

fn sheet_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sheet(m, this).delegate;
    m.ret_u32(r);
}

fn sheet_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    sheet(m, this).delegate = d;
}

fn sheet_is_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sheet(m, this).visible;
    m.ret_bool(r);
}

fn sheet_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SheetData>(m, this) {
        let mut all = d.buttons.clone();
        all.push(d.title);
        crate::foundation::util::release_all(m, &all);
    }
    call_view(m, this, "dealloc", &[]);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ImagePickerData {
    source: i32,
    allows_editing: bool,
    media_types: Id,
    #[serde(default = "default_video_quality")]
    video_quality: i32,
    #[serde(default = "default_video_maximum")]
    video_maximum: f64,
}

const QUALITY_MEDIUM: i32 = 1;
const DEFAULT_VIDEO_MAXIMUM: f64 = 600.0;

fn default_video_quality() -> i32 {
    QUALITY_MEDIUM
}

fn default_video_maximum() -> f64 {
    DEFAULT_VIDEO_MAXIMUM
}

impl Default for ImagePickerData {
    fn default() -> Self {
        ImagePickerData { source: 0, allows_editing: false, media_types: NIL, video_quality: QUALITY_MEDIUM, video_maximum: DEFAULT_VIDEO_MAXIMUM }
    }
}

fn image_picker(m: &mut Machine, v: Id) -> &mut ImagePickerData {
    ext::<ImagePickerData>(m, v)
}

fn source_available(m: &mut Machine) {
    let (_cls, _sel, source): (Class, Sel, i32) = m.args();
    m.ret_bool(source == 0 || source == 2);
}

fn camera_available(m: &mut Machine) {
    let (_cls, _sel, _device): (Class, Sel, i32) = m.args();
    m.ret_bool(false);
}

fn flash_available(m: &mut Machine) {
    let (_cls, _sel, _device): (Class, Sel, i32) = m.args();
    m.ret_bool(false);
}

fn capture_modes(m: &mut Machine) {
    let (_cls, _sel, _device): (Class, Sel, i32) = m.args();
    m.ret_u32(NIL);
}

fn ip_camera_only(m: &mut Machine) {
    let (_this, sel): (Id, Sel) = m.args();
    let name = objc::sel_name(m, sel);
    let reason = format!("*** -[UIImagePickerController {name}]: Source type must be UIImagePickerControllerSourceTypeCamera");
    objc::raise_exception(m, "NSInvalidArgumentException", &reason);
}

fn available_media_types(m: &mut Machine) {
    let (_cls, _sel, source): (Class, Sel, i32) = m.args();
    let r = if source == 0 || source == 2 {
        let img = new_autoreleased(m, "public.image");
        crate::foundation::array::new_array_autoreleased(m, &[img])
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn ip_source(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = image_picker(m, this).source;
    m.ret_i32(r);
}

fn ip_set_source(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, i32) = m.args();
    if s != 0 && s != 2 {
        let reason = format!("Source type {s} not available");
        objc::raise_exception(m, "NSInvalidArgumentException", &reason);
    }
    image_picker(m, this).source = s;
}

fn ip_allows_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = image_picker(m, this).allows_editing;
    m.ret_bool(r);
}

fn ip_set_allows_editing(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    image_picker(m, this).allows_editing = v;
}

fn ip_media_types(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = image_picker(m, this).media_types;
    m.ret_u32(r);
}

fn ip_set_media_types(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut image_picker(m, this).media_types, v);
    objc::release(m, old);
}

fn ip_video_quality(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = image_picker(m, this).video_quality;
    m.ret_i32(r);
}

fn ip_set_video_quality(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    image_picker(m, this).video_quality = v;
}

fn ip_video_maximum(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = image_picker(m, this).video_maximum;
    m.ret_f64(r);
}

fn ip_set_video_maximum(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f64) = m.args();
    image_picker(m, this).video_maximum = v;
}

fn ip_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = objc::sel(m, "initWithNibName:bundle:");
    let cls = objc::class_named(m, "UINavigationController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, s, NIL, NIL]).0;
    let root = msg_class(m, "UIViewController", "alloc", &[]);
    let root = msg(m, root, "init", &[]);
    let v = msg_class(m, "UIView", "alloc", &[]);
    let b = super::screen_bounds();
    let v = msg(m, v, "initWithFrame:", &[0, 0, b.w.to_bits(), b.h.to_bits()]);
    let white = msg_class(m, "UIColor", "whiteColor", &[]);
    msg(m, v, "setBackgroundColor:", &[white]);
    let l = msg_class(m, "UILabel", "alloc", &[]);
    let l = msg(m, l, "initWithFrame:", &[0, (b.h / 2.0 - 60.0).to_bits(), b.w.to_bits(), 40f32.to_bits()]);
    let t = new_autoreleased(m, "No Photos or Videos");
    msg(m, l, "setText:", &[t]);
    msg(m, l, "setTextAlignment:", &[1]);
    let gray = msg_class(m, "UIColor", "grayColor", &[]);
    msg(m, l, "setTextColor:", &[gray]);
    msg(m, v, "addSubview:", &[l]);
    objc::release(m, l);
    msg(m, root, "setView:", &[v]);
    objc::release(m, v);
    let title = new_autoreleased(m, "Photos");
    msg(m, root, "setTitle:", &[title]);
    let item = msg(m, root, "navigationItem", &[]);
    let cancel = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let csel = objc::sel(m, "_appemulonCancel:");
    let cancel = msg(m, cancel, "initWithBarButtonSystemItem:target:action:", &[1, r, csel]);
    msg(m, item, "setRightBarButtonItem:", &[cancel]);
    objc::release(m, cancel);
    msg(m, r, "pushViewController:animated:", &[root, 0]);
    objc::release(m, root);
    image_picker(m, r);
    m.ret_u32(r);
}

fn ip_cancel(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let d = msg(m, this, "delegate", &[]);
    if d != NIL && responds_to(m, d, "imagePickerControllerDidCancel:") {
        msg(m, d, "imagePickerControllerDidCancel:", &[this]);
    } else {
        msg(m, this, "dismissModalViewControllerAnimated:", &[1]);
    }
}

fn ip_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<ImagePickerData>(m, this) {
        objc::release(m, d.media_types);
    }
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "UINavigationController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIPickerView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", init_with_frame),
            ("initWithCoder:", init_with_coder),
            ("dataSource", data_source),
            ("setDataSource:", set_data_source),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("showsSelectionIndicator", shows_indicator),
            ("setShowsSelectionIndicator:", set_shows_indicator),
            ("numberOfComponents", number_of_components),
            ("numberOfRowsInComponent:", number_of_rows),
            ("reloadAllComponents", reload_all),
            ("reloadComponent:", reload_component),
            ("selectRow:inComponent:animated:", select_row),
            ("selectedRowInComponent:", selected_row),
            ("rowSizeForComponent:", row_size),
            ("viewForRow:forComponent:", view_for_row),
            ("drawRect:", draw),
            ("layoutSubviews", picker_layout),
            ("touchesBegan:withEvent:", touches_began),
            ("touchesMoved:withEvent:", touches_moved),
            ("touchesEnded:withEvent:", touches_ended),
            ("touchesCancelled:withEvent:", touches_cancelled),
            ("dealloc", picker_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIActionSheet",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithTitle:delegate:cancelButtonTitle:destructiveButtonTitle:otherButtonTitles:", sheet_init),
            ("addButtonWithTitle:", sheet_add_button),
            ("showInView:", sheet_show),
            ("showFromTabBar:", sheet_show),
            ("showFromToolbar:", sheet_show),
            ("showFromBarButtonItem:animated:", sheet_show_from),
            ("showFromRect:inView:animated:", sheet_show),
            ("dismissWithClickedButtonIndex:animated:", sheet_dismiss),
            ("cancelButtonIndex", sheet_cancel),
            ("setCancelButtonIndex:", sheet_set_cancel),
            ("destructiveButtonIndex", sheet_destructive),
            ("setDestructiveButtonIndex:", sheet_set_destructive),
            ("firstOtherButtonIndex", sheet_first_other),
            ("actionSheetStyle", sheet_style),
            ("setActionSheetStyle:", sheet_set_style),
            ("numberOfButtons", sheet_count),
            ("buttonTitleAtIndex:", sheet_button_title),
            ("title", sheet_title),
            ("setTitle:", sheet_set_title),
            ("delegate", sheet_delegate),
            ("setDelegate:", sheet_set_delegate),
            ("isVisible", sheet_is_visible),
            ("dealloc", sheet_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIImagePickerController",
        superclass: Some("UINavigationController"),
        class_methods: &[
            ("isSourceTypeAvailable:", source_available),
            ("isCameraDeviceAvailable:", camera_available),
            ("availableMediaTypesForSourceType:", available_media_types),
            ("isFlashAvailableForCameraDevice:", flash_available),
            ("availableCaptureModesForCameraDevice:", capture_modes),
        ],
        instance_methods: &[
            ("init", ip_init),
            ("sourceType", ip_source),
            ("setSourceType:", ip_set_source),
            ("allowsEditing", ip_allows_editing),
            ("setAllowsEditing:", ip_set_allows_editing),
            ("allowsImageEditing", ip_allows_editing),
            ("setAllowsImageEditing:", ip_set_allows_editing),
            ("mediaTypes", ip_media_types),
            ("setMediaTypes:", ip_set_media_types),
            ("videoQuality", ip_video_quality),
            ("setVideoQuality:", ip_set_video_quality),
            ("videoMaximumDuration", ip_video_maximum),
            ("setVideoMaximumDuration:", ip_set_video_maximum),
            ("cameraDevice", ip_camera_only),
            ("setCameraDevice:", ip_camera_only),
            ("cameraCaptureMode", ip_camera_only),
            ("setCameraCaptureMode:", ip_camera_only),
            ("cameraFlashMode", ip_camera_only),
            ("setCameraFlashMode:", ip_camera_only),
            ("showsCameraControls", ip_camera_only),
            ("setShowsCameraControls:", ip_camera_only),
            ("cameraOverlayView", ip_camera_only),
            ("setCameraOverlayView:", ip_camera_only),
            ("takePicture", ip_camera_only),
            ("_appemulonCancel:", ip_cancel),
            ("dealloc", ip_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn video_quality_defaults_to_medium_and_round_trips() {
        let mut b = Bench::new();
        let p = b.class_msg("UIImagePickerController", "alloc", &[]);
        let p = b.msg(p, "init", &[]);
        assert_eq!(b.msg(p, "videoQuality", &[]), 1);
        b.msg(p, "setVideoQuality:", &[0]);
        assert_eq!(b.msg(p, "videoQuality", &[]), 0);
    }
}

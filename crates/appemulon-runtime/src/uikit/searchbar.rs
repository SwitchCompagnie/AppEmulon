use super::geometry::Rect;
use super::color::ColorData;
use super::{ext, ext_get};
use crate::objc::{self, msg, msg_send, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SearchBar {
    field: Id,
    delegate: Id,
    shows_cancel: bool,
    bar_style: u32,
    tint: Id,
    prompt: Id,
}

fn data(m: &mut Machine, this: Id) -> &mut SearchBar {
    ext::<SearchBar>(m, this)
}

fn field(m: &mut Machine, this: Id) -> Id {
    data(m, this).field
}

fn super_init_frame(m: &mut Machine, this: Id, r: Rect) -> Id {
    let cls = objc::class_named(m, "UIView");
    let sel = objc::sel(m, "initWithFrame:");
    let imp = objc::lookup_from_class(m, this, cls, sel);
    m.call_guest(imp, &[this, sel, r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]).0
}

fn setup(m: &mut Machine, this: Id, r: Rect) {
    let bg = super::color::new_color(m, ColorData { r: 0.73, g: 0.77, b: 0.80, a: 1.0 });
    msg(m, this, "setBackgroundColor:", &[bg]);
    objc::release(m, bg);
    let cls = objc::class_named(m, "UITextField");
    let f = msg(m, cls, "alloc", &[]);
    let fr = Rect::new(7.0, 7.0, (r.w - 14.0).max(0.0), (r.h - 14.0).max(0.0));
    let f = msg(m, f, "initWithFrame:", &[fr.x.to_bits(), fr.y.to_bits(), fr.w.to_bits(), fr.h.to_bits()]);
    msg(m, f, "setBorderStyle:", &[3]);
    msg(m, f, "setAutoresizingMask:", &[2]);
    msg(m, f, "setReturnKeyType:", &[6]);
    msg(m, f, "setDelegate:", &[this]);
    msg(m, this, "addSubview:", &[f]);
    data(m, this).field = f;
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let s = super_init_frame(m, this, r);
    if s != NIL {
        let r = if r.h <= 0.0 { Rect::new(r.x, r.y, r.w, 44.0) } else { r };
        setup(m, s, r);
    }
    m.ret_u32(s);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = Rect::new(0.0, 0.0, 320.0, 44.0);
    let s = super_init_frame(m, this, r);
    if s != NIL {
        setup(m, s, r);
    }
    m.ret_u32(s);
}

fn forward_get(m: &mut Machine, sel: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let f = field(m, this);
    let r = if f == NIL { 0 } else { msg(m, f, sel, &[]) };
    m.ret_u32(r);
}

fn forward_set(m: &mut Machine, sel: &str) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    let f = field(m, this);
    if f != NIL {
        msg(m, f, sel, &[v]);
    }
}

fn text(m: &mut Machine) {
    forward_get(m, "text")
}

fn set_text(m: &mut Machine) {
    forward_set(m, "setText:")
}

fn placeholder(m: &mut Machine) {
    forward_get(m, "placeholder")
}

fn set_placeholder(m: &mut Machine) {
    forward_set(m, "setPlaceholder:")
}

fn keyboard_type(m: &mut Machine) {
    forward_get(m, "keyboardType")
}

fn set_keyboard_type(m: &mut Machine) {
    forward_set(m, "setKeyboardType:")
}

fn autocorrection(m: &mut Machine) {
    forward_get(m, "autocorrectionType")
}

fn set_autocorrection(m: &mut Machine) {
    forward_set(m, "setAutocorrectionType:")
}

fn autocapitalization(m: &mut Machine) {
    forward_get(m, "autocapitalizationType")
}

fn set_autocapitalization(m: &mut Machine) {
    forward_set(m, "setAutocapitalizationType:")
}

fn become_first(m: &mut Machine) {
    forward_get(m, "becomeFirstResponder")
}

fn resign_first(m: &mut Machine) {
    forward_get(m, "resignFirstResponder")
}

fn is_first(m: &mut Machine) {
    forward_get(m, "isFirstResponder")
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    data(m, this).delegate = d;
}

fn shows_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).shows_cancel;
    m.ret_bool(r);
}

fn set_shows_cancel(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).shows_cancel = v & 0xff != 0;
}

fn set_shows_cancel_animated(m: &mut Machine) {
    let (this, _sel, v, _anim): (Id, Sel, u32, u32) = m.args();
    data(m, this).shows_cancel = v & 0xff != 0;
}

fn bar_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).bar_style;
    m.ret_u32(r);
}

fn set_bar_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).bar_style = v;
}

fn set_retained(m: &mut Machine, this: Id, v: Id, pick: fn(&mut SearchBar) -> &mut Id) {
    let v = objc::retain(m, v);
    let old = std::mem::replace(pick(data(m, this)), v);
    objc::release(m, old);
}

fn tint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).tint;
    m.ret_u32(r);
}

fn set_tint(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_retained(m, this, v, |d| &mut d.tint);
}

fn prompt(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).prompt;
    m.ret_u32(r);
}

fn set_prompt(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    set_retained(m, this, v, |d| &mut d.prompt);
    objc::release(m, v);
}

fn ask(m: &mut Machine, this: Id, sel: &str, args: &[u32], default: bool) -> bool {
    let d = ext_get::<SearchBar>(m, this).map(|d| d.delegate).unwrap_or(NIL);
    if d == NIL || !objc::responds_to(m, d, sel) {
        return default;
    }
    let s = objc::sel(m, sel);
    let mut all = vec![this];
    all.extend_from_slice(args);
    msg_send(m, d, s, &all).0 & 0xff != 0
}

fn tell(m: &mut Machine, this: Id, sel: &str, args: &[u32]) {
    ask(m, this, sel, args, false);
}

fn tf_should_begin(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    let r = ask(m, this, "searchBarShouldBeginEditing:", &[], true);
    m.ret_bool(r);
}

fn tf_did_begin(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    tell(m, this, "searchBarTextDidBeginEditing:", &[]);
}

fn tf_should_end(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    let r = ask(m, this, "searchBarShouldEndEditing:", &[], true);
    m.ret_bool(r);
}

fn tf_did_end(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    tell(m, this, "searchBarTextDidEndEditing:", &[]);
}

fn tf_should_return(m: &mut Machine) {
    let (this, _sel, _f): (Id, Sel, Id) = m.args();
    tell(m, this, "searchBarSearchButtonClicked:", &[]);
    m.ret_bool(true);
}

fn tf_should_change(m: &mut Machine) {
    let (this, _sel, _f, loc, len, repl): (Id, Sel, Id, u32, u32, Id) = m.args();
    let ok = ask(m, this, "searchBar:shouldChangeTextInRange:replacementText:", &[loc, len, repl], true);
    if ok {
        let s = objc::sel(m, "_appemulonSearchTextChanged:");
        crate::foundation::runloop::schedule_perform_current(m, this, s, NIL, 0.0);
    }
    m.ret_bool(ok);
}

fn text_changed(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let f = field(m, this);
    let t = if f == NIL { NIL } else { msg(m, f, "text", &[]) };
    tell(m, this, "searchBar:textDidChange:", &[t]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ScopeOptions {
    shows_scope: bool,
    shows_bookmark: bool,
    shows_results: bool,
    results_selected: bool,
    titles: Id,
    selected: i32,
}

fn scope(m: &mut Machine, this: Id) -> &mut ScopeOptions {
    ext::<ScopeOptions>(m, this)
}

macro_rules! scope_bool {
    ($get:ident, $set:ident, $animated:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = scope(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            scope(m, this).$field = v;
            super::view::set_needs_display(m, this);
        }
        fn $animated(m: &mut Machine) {
            let (this, _sel, v, _animated): (Id, Sel, bool, bool) = m.args();
            scope(m, this).$field = v;
            super::view::set_needs_display(m, this);
        }
    };
}

scope_bool!(shows_scope, set_shows_scope, set_shows_scope_animated, shows_scope);
scope_bool!(shows_bookmark, set_shows_bookmark, set_shows_bookmark_animated, shows_bookmark);
scope_bool!(shows_results, set_shows_results, set_shows_results_animated, shows_results);
scope_bool!(results_selected, set_results_selected, set_results_selected_animated, results_selected);

fn scope_titles(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = scope(m, this).titles;
    m.ret_u32(r);
}

fn set_scope_titles(m: &mut Machine) {
    let (this, _sel, titles): (Id, Sel, Id) = m.args();
    let titles = if titles == NIL { NIL } else { msg(m, titles, "copy", &[]) };
    let old = std::mem::replace(&mut scope(m, this).titles, titles);
    objc::release(m, old);
}

fn selected_scope(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = scope(m, this).selected;
    m.ret_i32(r);
}

fn set_selected_scope(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, i32) = m.args();
    let changed = scope(m, this).selected != i;
    scope(m, this).selected = i;
    if changed {
        tell(m, this, "searchBar:selectedScopeButtonIndexDidChange:", &[i as u32]);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct DisplayController {
    bar: Id,
    contents: Id,
    delegate: Id,
    data_source: Id,
    results_delegate: Id,
    table: Id,
    active: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct OwnedDisplay(Id);

fn sdc(m: &mut Machine, this: Id) -> &mut DisplayController {
    ext::<DisplayController>(m, this)
}

fn sdc_init(m: &mut Machine) {
    let (this, _sel, bar, contents): (Id, Sel, Id, Id) = m.args();
    let bar = objc::retain(m, bar);
    let d = sdc(m, this);
    d.bar = bar;
    d.contents = contents;
    if contents != NIL {
        ext::<OwnedDisplay>(m, contents).0 = this;
    }
    m.ret_u32(this);
}

fn sdc_bar(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sdc(m, this).bar;
    m.ret_u32(r);
}

fn sdc_contents(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sdc(m, this).contents;
    m.ret_u32(r);
}

macro_rules! sdc_weak {
    ($get:ident, $set:ident, $field:ident, $table_sel:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = sdc(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            sdc(m, this).$field = v;
            let table = sdc(m, this).table;
            if table != NIL && !$table_sel.is_empty() {
                msg(m, table, $table_sel, &[v]);
            }
        }
    };
}

sdc_weak!(sdc_delegate, sdc_set_delegate, delegate, "");
sdc_weak!(sdc_data_source, sdc_set_data_source, data_source, "setDataSource:");
sdc_weak!(sdc_results_delegate, sdc_set_results_delegate, results_delegate, "setDelegate:");

fn results_table(m: &mut Machine, this: Id) -> Id {
    let existing = sdc(m, this).table;
    if existing != NIL {
        return existing;
    }
    let contents = sdc(m, this).contents;
    let frame = if contents != NIL {
        let v = super::controller::view_of(m, contents);
        super::view::bounds_of(m, v)
    } else {
        super::screen_bounds()
    };
    let cls = objc::class_named(m, "UITableView");
    let t = msg(m, cls, "alloc", &[]);
    let t = msg(m, t, "initWithFrame:style:", &[frame.x.to_bits(), frame.y.to_bits(), frame.w.to_bits(), frame.h.to_bits(), 0]);
    let (ds, dl, delegate) = {
        let d = sdc(m, this);
        (d.data_source, d.results_delegate, d.delegate)
    };
    msg(m, t, "setDataSource:", &[ds]);
    msg(m, t, "setDelegate:", &[dl]);
    sdc(m, this).table = t;
    if delegate != NIL && objc::responds_to(m, delegate, "searchDisplayController:didLoadSearchResultsTableView:") {
        msg(m, delegate, "searchDisplayController:didLoadSearchResultsTableView:", &[this, t]);
    }
    t
}

fn sdc_table(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = results_table(m, this);
    m.ret_u32(r);
}

fn sdc_is_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sdc(m, this).active;
    m.ret_bool(r);
}

fn sdc_tell(m: &mut Machine, this: Id, sel: &str) {
    let delegate = sdc(m, this).delegate;
    if delegate != NIL && objc::responds_to(m, delegate, sel) {
        msg(m, delegate, sel, &[this]);
    }
}

fn set_active(m: &mut Machine, this: Id, on: bool) {
    if sdc(m, this).active == on {
        return;
    }
    let bar = sdc(m, this).bar;
    if on {
        sdc_tell(m, this, "searchDisplayControllerWillBeginSearch:");
        sdc(m, this).active = true;
        if bar != NIL {
            msg(m, bar, "setShowsCancelButton:", &[1]);
        }
        sdc_tell(m, this, "searchDisplayControllerDidBeginSearch:");
    } else {
        sdc_tell(m, this, "searchDisplayControllerWillEndSearch:");
        sdc(m, this).active = false;
        let table = sdc(m, this).table;
        if table != NIL {
            super::view::remove_from_superview(m, table);
        }
        if bar != NIL {
            msg(m, bar, "setShowsCancelButton:", &[0]);
            msg(m, bar, "resignFirstResponder", &[]);
        }
        sdc_tell(m, this, "searchDisplayControllerDidEndSearch:");
    }
}

fn sdc_set_active(m: &mut Machine) {
    let (this, _sel, on): (Id, Sel, bool) = m.args();
    set_active(m, this, on);
}

fn sdc_set_active_animated(m: &mut Machine) {
    let (this, _sel, on, _animated): (Id, Sel, bool, bool) = m.args();
    set_active(m, this, on);
}

fn sdc_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = super::ext_take::<DisplayController>(m, this) {
        if d.contents != NIL && ext_get::<OwnedDisplay>(m, d.contents).is_some_and(|o| o.0 == this) {
            super::ext_take::<OwnedDisplay>(m, d.contents);
        }
        crate::foundation::util::release_all(m, &[d.bar, d.table]);
    }
    let cls = objc::class_named(m, "NSObject");
    let imp = objc::lookup_from_class(m, this, cls, sel);
    m.call_guest(imp, &[this, sel]);
}

fn vc_search_display_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<OwnedDisplay>(m, this).map(|o| o.0).unwrap_or(NIL);
    m.ret_u32(r);
}

pub const CATEGORIES: &[crate::objc::CategoryTemplate] = &[crate::objc::CategoryTemplate {
    class: "UIViewController",
    class_methods: &[],
    instance_methods: &[("searchDisplayController", vc_search_display_controller)],
}];

const ICON_SEARCH: i32 = 0;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Looks {
    background: Id,
    background_view: Id,
    icons: Vec<(i32, u32, Id)>,
    adjustments: Vec<(i32, f32, f32)>,
    text_adjustment: (f32, f32),
    search_icon_view: Id,
}

fn looks(m: &mut Machine, this: Id) -> &mut Looks {
    ext::<Looks>(m, this)
}

fn new_view(m: &mut Machine, class: &str, r: Rect) -> Id {
    let v = crate::objc::msg_class(m, class, "alloc", &[]);
    msg(m, v, "initWithFrame:", &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()])
}

fn background_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Looks>(m, this).map(|l| l.background).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_background_image(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    let img = objc::retain(m, img);
    let old = std::mem::replace(&mut looks(m, this).background, img);
    objc::release(m, old);
    let mut v = looks(m, this).background_view;
    if v == NIL && img != NIL {
        let b = super::view::bounds_of(m, this);
        v = new_view(m, "UIImageView", Rect::new(0.0, 0.0, b.w, b.h));
        msg(m, v, "setAutoresizingMask:", &[18]);
        msg(m, this, "insertSubview:atIndex:", &[v, 0]);
        objc::release(m, v);
        looks(m, this).background_view = v;
    }
    if v != NIL {
        msg(m, v, "setImage:", &[img]);
        msg(m, v, "setHidden:", &[(img == NIL) as u32]);
    }
}

fn icon_image(m: &Machine, this: Id, icon: i32, state: u32) -> Id {
    let Some(l) = ext_get::<Looks>(m, this) else { return NIL };
    let exact = l.icons.iter().find(|(i, s, _)| *i == icon && *s == state).map(|x| x.2);
    exact.or_else(|| l.icons.iter().find(|(i, s, _)| *i == icon && *s == 0).map(|x| x.2)).unwrap_or(NIL)
}

fn adjustment(m: &Machine, this: Id, icon: i32) -> (f32, f32) {
    ext_get::<Looks>(m, this).and_then(|l| l.adjustments.iter().find(|a| a.0 == icon).map(|a| (a.1, a.2))).unwrap_or((0.0, 0.0))
}

fn refresh_search_icon(m: &mut Machine, this: Id) {
    let f = field(m, this);
    if f == NIL {
        return;
    }
    let img = icon_image(m, this, ICON_SEARCH, 0);
    let old = looks(m, this).search_icon_view;
    if img == NIL {
        if old != NIL {
            msg(m, f, "setLeftView:", &[NIL]);
            looks(m, this).search_icon_view = NIL;
        }
        return;
    }
    let size = super::image::point_size_pub(m, img);
    let (dx, dy) = adjustment(m, this, ICON_SEARCH);
    let holder = if old != NIL {
        msg(m, old, "setFrame:", &[0, 0, size.0.to_bits(), size.1.to_bits()]);
        old
    } else {
        let h = new_view(m, "UIView", Rect::new(0.0, 0.0, size.0, size.1));
        let icon = new_view(m, "UIImageView", Rect::default());
        msg(m, h, "addSubview:", &[icon]);
        objc::release(m, icon);
        msg(m, f, "setLeftView:", &[h]);
        msg(m, f, "setLeftViewMode:", &[3]);
        objc::release(m, h);
        looks(m, this).search_icon_view = h;
        h
    };
    let icon = super::view::view_data(m, holder).and_then(|d| d.subviews.first().copied()).unwrap_or(NIL);
    if icon != NIL {
        msg(m, icon, "setImage:", &[img]);
        msg(m, icon, "setFrame:", &[dx.to_bits(), dy.to_bits(), size.0.to_bits(), size.1.to_bits()]);
    }
}

fn image_for_icon(m: &mut Machine) {
    let (this, _sel, icon, state): (Id, Sel, i32, u32) = m.args();
    let r = icon_image(m, this, icon, state);
    m.ret_u32(r);
}

fn set_image_for_icon(m: &mut Machine) {
    let (this, _sel, img, icon, state): (Id, Sel, Id, i32, u32) = m.args();
    let img = objc::retain(m, img);
    let icons = &mut looks(m, this).icons;
    let old = icons.iter().position(|(i, s, _)| *i == icon && *s == state).map(|n| icons.remove(n).2).unwrap_or(NIL);
    if img != NIL {
        icons.push((icon, state, img));
    }
    objc::release(m, old);
    if icon == ICON_SEARCH {
        refresh_search_icon(m, this);
    }
}

fn position_adjustment(m: &mut Machine) {
    let (dest, (this, _sel, icon)): (appemulon_cpu::GuestPtr, (Id, Sel, i32)) = m.args_stret();
    let (dx, dy) = adjustment(m, this, icon);
    m.ret_struct(dest, super::geometry::Point { x: dx, y: dy });
}

fn set_position_adjustment(m: &mut Machine) {
    let (this, _sel, dx, dy, icon): (Id, Sel, f32, f32, i32) = m.args();
    let list = &mut looks(m, this).adjustments;
    list.retain(|a| a.0 != icon);
    list.push((icon, dx, dy));
    if icon == ICON_SEARCH {
        refresh_search_icon(m, this);
    }
}

fn search_text_adjustment(m: &mut Machine) {
    let (dest, (this, _sel)): (appemulon_cpu::GuestPtr, (Id, Sel)) = m.args_stret();
    let (dx, dy) = ext_get::<Looks>(m, this).map(|l| l.text_adjustment).unwrap_or((0.0, 0.0));
    m.ret_struct(dest, super::geometry::Point { x: dx, y: dy });
}

fn set_search_text_adjustment(m: &mut Machine) {
    let (this, _sel, dx, dy): (Id, Sel, f32, f32) = m.args();
    looks(m, this).text_adjustment = (dx, dy);
    let f = field(m, this);
    if f != NIL {
        super::textinput::set_text_offset(m, f, dx, dy);
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = super::ext_take::<ScopeOptions>(m, this) {
        objc::release(m, s.titles);
    }
    if let Some(l) = super::ext_take::<Looks>(m, this) {
        objc::release(m, l.background);
        let icons: Vec<Id> = l.icons.iter().map(|x| x.2).collect();
        crate::foundation::util::release_all(m, &icons);
    }
    if let Some(d) = super::ext_take::<SearchBar>(m, this) {
        if d.field != NIL {
            msg(m, d.field, "setDelegate:", &[NIL]);
        }
        crate::foundation::util::release_all(m, &[d.field, d.tint, d.prompt]);
    }
    let cls = objc::class_named(m, "UIView");
    let sel = objc::sel(m, "dealloc");
    let imp = objc::lookup_from_class(m, this, cls, sel);
    m.call_guest(imp, &[this, sel]);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UISearchBar",
    superclass: Some("UIView"),
    class_methods: &[],
    instance_methods: &[
        ("init", init),
        ("initWithFrame:", init_with_frame),
        ("text", text),
        ("setText:", set_text),
        ("placeholder", placeholder),
        ("setPlaceholder:", set_placeholder),
        ("keyboardType", keyboard_type),
        ("setKeyboardType:", set_keyboard_type),
        ("autocorrectionType", autocorrection),
        ("setAutocorrectionType:", set_autocorrection),
        ("autocapitalizationType", autocapitalization),
        ("setAutocapitalizationType:", set_autocapitalization),
        ("becomeFirstResponder", become_first),
        ("resignFirstResponder", resign_first),
        ("isFirstResponder", is_first),
        ("delegate", delegate),
        ("setDelegate:", set_delegate),
        ("showsCancelButton", shows_cancel),
        ("setShowsCancelButton:", set_shows_cancel),
        ("setShowsCancelButton:animated:", set_shows_cancel_animated),
        ("barStyle", bar_style),
        ("setBarStyle:", set_bar_style),
        ("tintColor", tint),
        ("setTintColor:", set_tint),
        ("prompt", prompt),
        ("setPrompt:", set_prompt),
        ("textFieldShouldBeginEditing:", tf_should_begin),
        ("textFieldDidBeginEditing:", tf_did_begin),
        ("textFieldShouldEndEditing:", tf_should_end),
        ("textFieldDidEndEditing:", tf_did_end),
        ("textFieldShouldReturn:", tf_should_return),
        ("textField:shouldChangeCharactersInRange:replacementString:", tf_should_change),
        ("_appemulonSearchTextChanged:", text_changed),
        ("showsScopeBar", shows_scope),
        ("setShowsScopeBar:", set_shows_scope),
        ("setShowsScopeBar:animated:", set_shows_scope_animated),
        ("showsBookmarkButton", shows_bookmark),
        ("setShowsBookmarkButton:", set_shows_bookmark),
        ("setShowsBookmarkButton:animated:", set_shows_bookmark_animated),
        ("showsSearchResultsButton", shows_results),
        ("setShowsSearchResultsButton:", set_shows_results),
        ("setShowsSearchResultsButton:animated:", set_shows_results_animated),
        ("isSearchResultsButtonSelected", results_selected),
        ("setSearchResultsButtonSelected:", set_results_selected),
        ("setSearchResultsButtonSelected:animated:", set_results_selected_animated),
        ("scopeButtonTitles", scope_titles),
        ("setScopeButtonTitles:", set_scope_titles),
        ("selectedScopeButtonIndex", selected_scope),
        ("setSelectedScopeButtonIndex:", set_selected_scope),
        ("backgroundImage", background_image),
        ("setBackgroundImage:", set_background_image),
        ("imageForSearchBarIcon:state:", image_for_icon),
        ("setImage:forSearchBarIcon:state:", set_image_for_icon),
        ("positionAdjustmentForSearchBarIcon:", position_adjustment),
        ("setPositionAdjustment:forSearchBarIcon:", set_position_adjustment),
        ("searchTextPositionAdjustment", search_text_adjustment),
        ("setSearchTextPositionAdjustment:", set_search_text_adjustment),
        ("dealloc", dealloc),
    ],
},
    ClassTemplate {
        name: "UISearchDisplayController",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithSearchBar:contentsController:", sdc_init),
            ("searchBar", sdc_bar),
            ("searchContentsController", sdc_contents),
            ("delegate", sdc_delegate),
            ("setDelegate:", sdc_set_delegate),
            ("searchResultsDataSource", sdc_data_source),
            ("setSearchResultsDataSource:", sdc_set_data_source),
            ("searchResultsDelegate", sdc_results_delegate),
            ("setSearchResultsDelegate:", sdc_set_results_delegate),
            ("searchResultsTableView", sdc_table),
            ("isActive", sdc_is_active),
            ("setActive:", sdc_set_active),
            ("setActive:animated:", sdc_set_active_animated),
            ("dealloc", sdc_dealloc),
        ],
    },
];



#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn image(b: &mut Bench, w: u32, h: u32) -> Id {
        let d = crate::uikit::png::Decoded { width: w, height: h, rgba: vec![255; (w * h * 4) as usize], has_alpha: true, gray: false };
        let cg = crate::frameworks::cg::new_image(&mut b.m, d);
        b.class_msg("UIImage", "imageWithCGImage:", &[cg])
    }

    #[test]
    fn custom_search_icon_and_offsets_land_in_the_field() {
        let mut b = Bench::new();
        let bar = b.class_msg("UISearchBar", "alloc", &[]);
        let bar = b.msg(bar, "initWithFrame:", &[0, 0, 320f32.to_bits(), 44f32.to_bits()]);
        let f = field(&mut b.m, bar);
        let icon = image(&mut b, 12, 10);
        b.msg(bar, "setImage:forSearchBarIcon:state:", &[icon, 0, 0]);
        assert_eq!(b.msg(bar, "imageForSearchBarIcon:state:", &[0, 1]), icon);
        assert_eq!(b.msg(bar, "imageForSearchBarIcon:state:", &[1, 0]), NIL);
        let holder = b.msg(f, "leftView", &[]);
        assert_ne!(holder, NIL);
        b.msg(bar, "setPositionAdjustment:forSearchBarIcon:", &[3f32.to_bits(), 1f32.to_bits(), 0]);
        let inner = crate::uikit::view::view_data(&b.m, holder).map(|d| d.subviews[0]).expect("icon view");
        assert_eq!(crate::uikit::view::frame_of(&b.m, inner), Rect::new(3.0, 1.0, 12.0, 10.0));
        b.msg(bar, "setSearchTextPositionAdjustment:", &[4f32.to_bits(), (-2f32).to_bits()]);
        assert_eq!(crate::uikit::textinput::text_offset(&b.m, f), (4.0, -2.0));
        b.msg(bar, "setImage:forSearchBarIcon:state:", &[NIL, 0, 0]);
        assert_eq!(b.msg(f, "leftView", &[]), NIL);
        let bg = image(&mut b, 4, 4);
        b.msg(bar, "setBackgroundImage:", &[bg]);
        assert_eq!(b.msg(bar, "backgroundImage", &[]), bg);
        let first = crate::uikit::view::view_data(&b.m, bar).map(|d| d.subviews[0]).expect("background view");
        assert_eq!(crate::uikit::imageview::displayed_image(&mut b.m, first), Some(bg));
    }
}

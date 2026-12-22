use super::controller;
use super::geometry::Rect;
use super::view::{add_subview, bounds_of, remove_from_superview, set_frame, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, autorelease, msg, msg_class, msg_send, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::foundation::coder;
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct BarItemData {
    pub title: Id,
    pub image: Id,
    pub tag: i32,
    pub disabled: bool,
    pub style: i32,
    pub target: Id,
    pub action: Sel,
    pub custom_view: Id,
    pub system: i32,
    pub width: f32,
    pub badge: Id,
    pub owner: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct NavItemData {
    pub title: Id,
    pub title_view: Id,
    pub left: Id,
    pub right: Id,
    pub back: Id,
    pub prompt: Id,
    pub hides_back: bool,
    pub bar: Id,
    #[serde(default)]
    pub left_more: Vec<Id>,
    #[serde(default)]
    pub right_more: Vec<Id>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct BarData {
    pub items: Vec<Id>,
    pub style: i32,
    pub tint: Id,
    pub translucent: bool,
    pub delegate: Id,
    pub controls: Vec<Id>,
    pub selected: Id,
    pub owner: Id,
    #[serde(default)]
    pub bar_tint: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct NavControllerData {
    pub stack: Vec<Id>,
    pub bar: Id,
    pub toolbar: Id,
    pub bar_hidden: bool,
    pub toolbar_hidden: bool,
    pub delegate: Id,
    pub shown: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct TabControllerData {
    pub controllers: Vec<Id>,
    pub selected: usize,
    pub bar: Id,
    pub delegate: Id,
    pub shown: Id,
    pub more: Id,
    pub customizable: Id,
}

fn rect(r: Rect) -> [u32; 4] {
    [r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]
}

fn nil_or_copy(m: &mut Machine, v: Id) -> Id {
    if v == NIL {
        NIL
    } else {
        msg(m, v, "copy", &[])
    }
}

fn bar_item(m: &mut Machine, this: Id) -> &mut BarItemData {
    ext::<BarItemData>(m, this)
}

pub fn item_changed(m: &mut Machine, item: Id) {
    let owner = ext_get::<BarItemData>(m, item).map(|d| d.owner).unwrap_or(NIL);
    if owner != NIL {
        relayout_bar(m, owner);
    }
}

macro_rules! item_object {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bar_item(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if $copy { nil_or_copy(m, v) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut bar_item(m, this).$field, v);
            objc::release(m, old);
            item_changed(m, this);
        }
    };
}

item_object!(item_title, item_set_title, title, true);
item_object!(item_image, item_set_image, image, false);
item_object!(item_custom_view, item_set_custom_view, custom_view, false);
item_object!(item_badge, item_set_badge, badge, true);

fn item_tag(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar_item(m, this).tag;
    m.ret_i32(r);
}

fn item_set_tag(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    bar_item(m, this).tag = v;
}

fn item_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !bar_item(m, this).disabled;
    m.ret_bool(r);
}

fn item_set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    bar_item(m, this).disabled = !v;
    item_changed(m, this);
}

fn item_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar_item(m, this).style;
    m.ret_i32(r);
}

fn item_set_style(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    bar_item(m, this).style = v;
}

fn item_target(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar_item(m, this).target;
    m.ret_u32(r);
}

fn item_set_target(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    bar_item(m, this).target = v;
}

fn item_action(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar_item(m, this).action;
    m.ret_u32(r);
}

fn item_set_action(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Sel) = m.args();
    bar_item(m, this).action = v;
}

fn item_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar_item(m, this).width;
    m.ret_f32(r);
}

fn item_set_width(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    bar_item(m, this).width = v;
    item_changed(m, this);
}

fn init_item(m: &mut Machine, this: Id, title: Id, image: Id, style: i32, target_action: (Id, Sel), system: i32) {
    let (target, action) = target_action;
    let title = nil_or_copy(m, title);
    let image = objc::retain(m, image);
    let d = bar_item(m, this);
    d.title = title;
    d.image = image;
    d.style = style;
    d.target = target;
    d.action = action;
    d.system = system;
}

fn item_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    init_item(m, this, NIL, NIL, 0, (NIL, 0), -1);
    m.ret_u32(this);
}

fn item_init_with_title(m: &mut Machine) {
    let (this, _sel, title, style, target, action): (Id, Sel, Id, i32, Id, Sel) = m.args();
    init_item(m, this, title, NIL, style, (target, action), -1);
    m.ret_u32(this);
}

fn item_init_with_image(m: &mut Machine) {
    let (this, _sel, image, style, target, action): (Id, Sel, Id, i32, Id, Sel) = m.args();
    init_item(m, this, NIL, image, style, (target, action), -1);
    m.ret_u32(this);
}

fn item_init_with_system(m: &mut Machine) {
    let (this, _sel, system, target, action): (Id, Sel, i32, Id, Sel) = m.args();
    init_item(m, this, NIL, NIL, 1, (target, action), system);
    m.ret_u32(this);
}

fn item_init_with_custom_view(m: &mut Machine) {
    let (this, _sel, view): (Id, Sel, Id) = m.args();
    init_item(m, this, NIL, NIL, 0, (NIL, 0), -1);
    let view = objc::retain(m, view);
    bar_item(m, this).custom_view = view;
    m.ret_u32(this);
}

fn item_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let title = coder::decode_object(m, c, "UITitle");
    let image = coder::decode_object(m, c, "UIImage");
    let style = coder::decode_int(m, c, "UIStyle") as i32;
    let system = if coder::decode_bool(m, c, "UIIsSystemItem") { coder::decode_int(m, c, "UISystemItem") as i32 } else { -1 };
    init_item(m, this, title, image, style, (NIL, 0), system);
    let view = coder::decode_object(m, c, "UICustomView");
    let view = objc::retain(m, view);
    let enabled = coder::value(m, c, "UIEnabled").is_none() || coder::decode_bool(m, c, "UIEnabled");
    let width = coder::decode_f64(m, c, "UIWidth") as f32;
    let tag = coder::decode_int(m, c, "UITag") as i32;
    let d = bar_item(m, this);
    d.custom_view = view;
    d.disabled = !enabled;
    d.width = width;
    d.tag = tag;
    m.ret_u32(this);
}

fn tab_item_init(m: &mut Machine) {
    let (this, _sel, title, image, tag): (Id, Sel, Id, Id, i32) = m.args();
    init_item(m, this, title, image, 0, (NIL, 0), -1);
    bar_item(m, this).tag = tag;
    m.ret_u32(this);
}

fn tab_item_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let tag = coder::decode_int(m, c, "UITag") as i32;
    if coder::contains_key(m, c, "UISystemItem") {
        let system = coder::decode_int(m, c, "UISystemItem") as i32;
        init_system_tab_item(m, this, system, tag);
    } else {
        let title = coder::decode_object(m, c, "UITitle");
        let image = coder::decode_object(m, c, "UIImage");
        init_item(m, this, title, image, 0, (NIL, 0), -1);
        bar_item(m, this).tag = tag;
    }
    let badge = coder::decode_object(m, c, "UIBadgeValue");
    if badge != NIL {
        msg(m, this, "setBadgeValue:", &[badge]);
    }
    m.ret_u32(this);
}

fn tab_item_init_system(m: &mut Machine) {
    let (this, _sel, system, tag): (Id, Sel, i32, i32) = m.args();
    init_system_tab_item(m, this, system, tag);
    m.ret_u32(this);
}

fn init_system_tab_item(m: &mut Machine, this: Id, system: i32, tag: i32) {
    let names = ["More", "Favorites", "Featured", "Top Rated", "Recents", "Contacts", "History", "Bookmarks", "Search", "Downloads", "Most Recent", "Most Viewed"];
    let t = names.get(system as usize).copied().unwrap_or("");
    let title = new_autoreleased(m, t);
    init_item(m, this, title, NIL, 0, (NIL, 0), system);
    bar_item(m, this).tag = tag;
}

fn item_fire(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let (target, action) = {
        let d = bar_item(m, this);
        (d.target, d.action)
    };
    if action == 0 {
        return;
    }
    let argc = objc::sel_name(m, action).matches(':').count();
    let target = if target == NIL { first_responder_for(m, action) } else { target };
    if target == NIL {
        return;
    }
    if argc == 0 {
        msg_send(m, target, action, &[]);
    } else {
        msg_send(m, target, action, &[this]);
    }
}

fn first_responder_for(m: &mut Machine, action: Sel) -> Id {
    let mut cur = m.fw.uikit.first_responder;
    let name = objc::sel_name(m, action);
    while cur != NIL {
        if responds_to(m, cur, &name) {
            return cur;
        }
        cur = msg(m, cur, "nextResponder", &[]);
    }
    let app = m.fw.uikit.application;
    if responds_to(m, app, &name) {
        return app;
    }
    let d = m.fw.uikit.delegate;
    if responds_to(m, d, &name) {
        return d;
    }
    NIL
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ItemExtras {
    landscape_image: Id,
    backgrounds: Vec<((u32, i32), Id)>,
    image_insets: [f32; 4],
}

fn item_image_for_metrics(m: &Machine, item: Id, image: Id) -> Id {
    let landscape = super::ext_get::<ItemExtras>(m, item).map(|e| e.landscape_image).unwrap_or(NIL);
    if landscape != NIL && bar_metrics(m) == 1 && super::device() != super::Device::IPad {
        landscape
    } else {
        image
    }
}

fn apply_item_extras(m: &mut Machine, item: Id, button: Id) {
    let Some((insets, backgrounds)) = super::ext_get::<ItemExtras>(m, item).map(|e| (e.image_insets, e.backgrounds.clone())) else {
        return;
    };
    if insets != [0.0; 4] {
        let words: Vec<u32> = insets.iter().map(|v| v.to_bits()).collect();
        msg(m, button, "setImageEdgeInsets:", &words);
    }
    let metrics = bar_metrics(m);
    for state in [0u32, 1, 2, 4] {
        let find = |k: i32| backgrounds.iter().find(|((s, x), _)| *s == state && *x == k).map(|(_, v)| *v);
        if let Some(img) = find(metrics).or_else(|| find(0)) {
            msg(m, button, "setBackgroundImage:forState:", &[img, state]);
        }
    }
}

fn item_init_with_landscape_image(m: &mut Machine) {
    let (this, _sel, image, landscape, style, target, action): (Id, Sel, Id, Id, i32, Id, Sel) = m.args();
    init_item(m, this, NIL, image, style, (target, action), -1);
    let landscape = objc::retain(m, landscape);
    let old = std::mem::replace(&mut ext::<ItemExtras>(m, this).landscape_image, landscape);
    objc::release(m, old);
    m.ret_u32(this);
}

fn item_landscape_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ItemExtras>(m, this).map(|e| e.landscape_image).unwrap_or(NIL);
    m.ret_u32(r);
}

fn item_set_landscape_image(m: &mut Machine) {
    let (this, _sel, image): (Id, Sel, Id) = m.args();
    let image = objc::retain(m, image);
    let old = std::mem::replace(&mut ext::<ItemExtras>(m, this).landscape_image, image);
    objc::release(m, old);
    item_changed(m, this);
}

fn item_background_image(m: &mut Machine) {
    let (this, _sel, state, metrics): (Id, Sel, u32, i32) = m.args();
    let r = super::ext_get::<ItemExtras>(m, this)
        .and_then(|e| e.backgrounds.iter().find(|(k, _)| *k == (state, metrics)).map(|(_, v)| *v))
        .unwrap_or(NIL);
    m.ret_u32(r);
}

fn item_set_background_image(m: &mut Machine) {
    let (this, _sel, image, state, metrics): (Id, Sel, Id, u32, i32) = m.args();
    let image = objc::retain(m, image);
    let d = ext::<ItemExtras>(m, this);
    let old: Vec<Id> = d.backgrounds.iter().filter(|(k, _)| *k == (state, metrics)).map(|(_, v)| *v).collect();
    d.backgrounds.retain(|(k, _)| *k != (state, metrics));
    if image != NIL {
        d.backgrounds.push(((state, metrics), image));
    }
    crate::foundation::util::release_all(m, &old);
    item_changed(m, this);
}

fn item_image_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = super::ext_get::<ItemExtras>(m, this).map(|e| e.image_insets).unwrap_or([0.0; 4]);
    for (i, x) in v.into_iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, x);
    }
}

fn item_set_image_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    ext::<ItemExtras>(m, this).image_insets = [t, l, b, r];
    item_changed(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ShadowImage(Id);

fn bar_shadow_image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ShadowImage>(m, this).map(|s| s.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn bar_set_shadow_image(m: &mut Machine) {
    let (this, _sel, image): (Id, Sel, Id) = m.args();
    let image = objc::retain(m, image);
    let old = std::mem::replace(&mut ext::<ShadowImage>(m, this).0, image);
    objc::release(m, old);
}

fn item_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(e) = ext_take::<ItemExtras>(m, this) {
        let mut all: Vec<Id> = e.backgrounds.iter().map(|(_, v)| *v).collect();
        all.push(e.landscape_image);
        crate::foundation::util::release_all(m, &all);
    }
    if let Some(d) = ext_take::<BarItemData>(m, this) {
        crate::foundation::util::release_all(m, &[d.title, d.image, d.custom_view, d.badge]);
    }
    super::text_attributes::release(m, this);
    objc::free_object(m, this);
}

fn system_title(system: i32) -> &'static str {
    match system {
        0 => "Done",
        1 => "Cancel",
        2 => "Edit",
        3 => "Save",
        4 => "+",
        7 => "\u{270e}",
        8 => "\u{21a9}",
        9 => "\u{21e7}",
        10 => "\u{2630}",
        11 => "\u{2605}",
        12 => "\u{2315}",
        13 => "\u{21bb}",
        14 => "\u{2715}",
        15 => "\u{25c9}",
        16 => "\u{2716}",
        17 => "\u{25b6}",
        18 => "\u{275a}\u{275a}",
        19 => "\u{25c0}\u{25c0}",
        20 => "\u{25b6}\u{25b6}",
        21 => "Undo",
        22 => "Redo",
        _ => "",
    }
}

fn button_for_item(m: &mut Machine, item: Id, frame_h: f32) -> Option<(Id, f32)> {
    let owner = bar_item(m, item).owner;
    super::appearance::apply_to(m, item, &[owner]);
    let (title, image, custom, system, width, disabled) = {
        let d = bar_item(m, item);
        (d.title, d.image, d.custom_view, d.system, d.width, d.disabled)
    };
    if custom != NIL {
        let f = super::view::frame_of(m, custom);
        return Some((custom, f.w));
    }
    if system == 5 || system == 6 {
        return None;
    }
    let text = if title != NIL { to_rust(m, title) } else { system_title(system).to_string() };
    let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[12f32.to_bits()]);
    let ts = super::strings::text_size(m, &text, font);
    let mut w = if width > 0.0 { width } else { (ts.w + 20.0).max(32.0) };
    let b = msg_class(m, "UIButton", "buttonWithType:", &[1]);
    let image = item_image_for_metrics(m, item, image);
    apply_item_extras(m, item, b);
    if image != NIL {
        msg(m, b, "setImage:forState:", &[image, 0]);
        if width <= 0.0 {
            w = w.max(40.0);
        }
    }
    if !text.is_empty() {
        let t = new_autoreleased(m, &text);
        msg(m, b, "setTitle:forState:", &[t, 0]);
    }
    let label = msg(m, b, "titleLabel", &[]);
    let normal = super::text_attributes::exact(m, item, 0);
    let custom_font = super::text_attributes::font_of(m, normal);
    msg(m, label, "setFont:", &[if custom_font != NIL { custom_font } else { font }]);
    for state in [0u32, 1, 2] {
        let attrs = super::text_attributes::exact(m, item, state);
        let color = super::text_attributes::color_of(m, attrs);
        if color != NIL {
            msg(m, b, "setTitleColor:forState:", &[color, state]);
        }
    }
    msg(m, b, "setFrame:", &rect(Rect::new(0.0, 0.0, w, frame_h)));
    msg(m, b, "setEnabled:", &[!disabled as u32]);
    let s = objc::sel(m, "_appemulonFire:");
    msg(m, b, "addTarget:action:forControlEvents:", &[item, s, 1 << 6]);
    Some((b, w))
}

fn bar(m: &mut Machine, this: Id) -> &mut BarData {
    ext::<BarData>(m, this)
}

fn clear_controls(m: &mut Machine, this: Id) {
    let controls = std::mem::take(&mut bar(m, this).controls);
    for c in controls {
        remove_from_superview(m, c);
        objc::release(m, c);
    }
}

fn add_control(m: &mut Machine, this: Id, c: Id, frame: Rect) {
    set_frame(m, c, frame);
    add_subview(m, this, c);
    let c = objc::retain(m, c);
    bar(m, this).controls.push(c);
}

fn tint_or(m: &mut Machine, this: Id, default: [f32; 3]) -> [f32; 3] {
    let tint = bar(m, this).tint;
    if tint == NIL {
        return default;
    }
    let c = super::color::color_of(m, tint);
    [c.r, c.g, c.b]
}

fn draw_bar_background(m: &mut Machine, this: Id, base: [f32; 3]) {
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let (style, bar_tint) = (bar(m, this).style, bar(m, this).bar_tint);
    let base = if bar_tint != NIL {
        let c = super::color::color_of(m, bar_tint);
        [c.r, c.g, c.b]
    } else if style == 1 || style == 2 {
        [0.08, 0.08, 0.08]
    } else {
        tint_or(m, this, base)
    };
    let b = bounds_of(m, this);
    let steps = 16;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let k = 1.25 - 0.35 * t;
        let c = [(base[0] * k).min(1.0), (base[1] * k).min(1.0), (base[2] * k).min(1.0), 1.0];
        let y0 = b.y + b.h * i as f32 / steps as f32;
        crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(b.x, y0, b.w, b.h / steps as f32 + 0.5), c);
    }
    crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(b.x, b.y + b.h - 1.0, b.w, 1.0), [0.18, 0.21, 0.27, 1.0]);
}

fn relayout_bar(m: &mut Machine, this: Id) {
    if objc::is_kind_of(m, this, "UINavigationBar") {
        layout_navigation_bar(m, this);
    } else if objc::is_kind_of(m, this, "UIToolbar") {
        layout_toolbar(m, this);
    } else if objc::is_kind_of(m, this, "UITabBar") {
        layout_tab_bar(m, this);
    }
    super::view::set_needs_display(m, this);
}

fn nav_item(m: &mut Machine, this: Id) -> &mut NavItemData {
    ext::<NavItemData>(m, this)
}

fn nav_item_changed(m: &mut Machine, item: Id) {
    let b = ext_get::<NavItemData>(m, item).map(|d| d.bar).unwrap_or(NIL);
    if b != NIL {
        relayout_bar(m, b);
    }
}

fn adopt_item(m: &mut Machine, item: Id, owner: Id) {
    if item != NIL {
        bar_item(m, item).owner = owner;
    }
}

macro_rules! nav_object {
    ($get:ident, $set:ident, $field:ident, $copy:expr, $is_item:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = nav_item(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if $copy { nil_or_copy(m, v) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut nav_item(m, this).$field, v);
            objc::release(m, old);
            if $is_item {
                let b = nav_item(m, this).bar;
                adopt_item(m, v, b);
            }
            nav_item_changed(m, this);
        }
    };
}

nav_object!(nav_title, nav_set_title, title, true, false);
nav_object!(nav_title_view, nav_set_title_view, title_view, false, false);
fn side_items(m: &mut Machine, this: Id, left: bool) -> Vec<Id> {
    let d = nav_item(m, this);
    let (first, more) = if left { (d.left, d.left_more.clone()) } else { (d.right, d.right_more.clone()) };
    if first == NIL {
        return Vec::new();
    }
    let mut all = vec![first];
    all.extend(more);
    all
}

fn set_side_items(m: &mut Machine, this: Id, left: bool, items: &[Id]) {
    let items: Vec<Id> = items.iter().filter(|i| **i != NIL).map(|i| objc::retain(m, *i)).collect();
    let b = nav_item(m, this).bar;
    for i in &items {
        adopt_item(m, *i, b);
    }
    let first = items.first().copied().unwrap_or(NIL);
    let more = items.iter().skip(1).copied().collect();
    let d = nav_item(m, this);
    let (old_first, old_more) = if left {
        (std::mem::replace(&mut d.left, first), std::mem::replace(&mut d.left_more, more))
    } else {
        (std::mem::replace(&mut d.right, first), std::mem::replace(&mut d.right_more, more))
    };
    objc::release(m, old_first);
    crate::foundation::util::release_all(m, &old_more);
    nav_item_changed(m, this);
}

fn nav_left(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nav_item(m, this).left;
    m.ret_u32(r);
}

fn nav_right(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nav_item(m, this).right;
    m.ret_u32(r);
}

fn nav_set_left(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_side_items(m, this, true, &[v]);
}

fn nav_set_right(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_side_items(m, this, false, &[v]);
}

fn side_items_array(m: &mut Machine, this: Id, left: bool) -> Id {
    let items = side_items(m, this, left);
    if items.is_empty() {
        NIL
    } else {
        crate::foundation::array::new_array_autoreleased(m, &items)
    }
}

fn nav_left_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = side_items_array(m, this, true);
    m.ret_u32(r);
}

fn nav_right_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = side_items_array(m, this, false);
    m.ret_u32(r);
}

fn items_or_empty(m: &mut Machine, arr: Id) -> Vec<Id> {
    if arr == NIL {
        Vec::new()
    } else {
        crate::foundation::array::items_of(m, arr)
    }
}

fn nav_set_left_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = items_or_empty(m, arr);
    set_side_items(m, this, true, &items);
}

fn nav_set_right_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = items_or_empty(m, arr);
    set_side_items(m, this, false, &items);
}

fn nav_set_left_items_animated(m: &mut Machine) {
    let (this, _sel, arr, _animated): (Id, Sel, Id, bool) = m.args();
    let items = items_or_empty(m, arr);
    set_side_items(m, this, true, &items);
}

fn nav_set_right_items_animated(m: &mut Machine) {
    let (this, _sel, arr, _animated): (Id, Sel, Id, bool) = m.args();
    let items = items_or_empty(m, arr);
    set_side_items(m, this, false, &items);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct BackWithLeft(bool);

fn nav_supplements_back(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<BackWithLeft>(m, this).is_some_and(|b| b.0);
    m.ret_bool(r);
}

fn nav_set_supplements_back(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<BackWithLeft>(m, this).0 = v;
    nav_item_changed(m, this);
}
nav_object!(nav_back, nav_set_back, back, false, true);
nav_object!(nav_prompt, nav_set_prompt, prompt, true, false);

fn nav_set_left_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, Id, bool) = m.args();
    set_side_items(m, this, true, &[v]);
}

fn nav_set_right_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, Id, bool) = m.args();
    set_side_items(m, this, false, &[v]);
}

fn nav_hides_back(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nav_item(m, this).hides_back;
    m.ret_bool(r);
}

fn nav_set_hides_back(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    nav_item(m, this).hides_back = v;
    nav_item_changed(m, this);
}

fn nav_set_hides_back_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, bool, bool) = m.args();
    nav_item(m, this).hides_back = v;
    nav_item_changed(m, this);
}

fn nav_item_init_with_title(m: &mut Machine) {
    let (this, _sel, title): (Id, Sel, Id) = m.args();
    let t = nil_or_copy(m, title);
    nav_item(m, this).title = t;
    m.ret_u32(this);
}

fn nav_item_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    nav_item(m, this);
    m.ret_u32(this);
}

fn decode_bar_buttons(m: &mut Machine, c: Id, single: &str, many: &str) -> Vec<Id> {
    let o = coder::decode_object(m, c, single);
    if o != NIL {
        return vec![o];
    }
    let arr = coder::decode_object(m, c, many);
    items_or_empty(m, arr)
}

fn nav_item_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let title = coder::decode_object(m, c, "UITitle");
    let title = nil_or_copy(m, title);
    let prompt = coder::decode_object(m, c, "UIPrompt");
    let prompt = nil_or_copy(m, prompt);
    let view = coder::decode_object(m, c, "UITitleView");
    let back = coder::decode_object(m, c, "UIBackBarButtonItem");
    let lefts = decode_bar_buttons(m, c, "UILeftBarButtonItem", "UILeftBarButtonItems");
    let rights = decode_bar_buttons(m, c, "UIRightBarButtonItem", "UIRightBarButtonItems");
    let objs = [objc::retain(m, view), objc::retain(m, back)];
    let hides = coder::decode_bool(m, c, "UIHidesBackButton");
    let d = nav_item(m, this);
    d.title = title;
    d.prompt = prompt;
    d.title_view = objs[0];
    d.back = objs[1];
    d.hides_back = hides;
    set_side_items(m, this, true, &lefts);
    set_side_items(m, this, false, &rights);
    m.ret_u32(this);
}

fn nav_item_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<NavItemData>(m, this) {
        crate::foundation::util::release_all(m, &[d.title, d.title_view, d.left, d.right, d.back, d.prompt]);
        crate::foundation::util::release_all(m, &d.left_more);
        crate::foundation::util::release_all(m, &d.right_more);
    }
    objc::free_object(m, this);
}

fn bar_height(m: &Machine) -> f32 {
    if super::is_landscape(m) {
        32.0
    } else {
        44.0
    }
}

fn layout_navigation_bar(m: &mut Machine, this: Id) {
    clear_controls(m, this);
    let b = bounds_of(m, this);
    let items = bar(m, this).items.clone();
    let Some(top) = items.last().copied() else {
        return;
    };
    let back_item = if items.len() >= 2 { items[items.len() - 2] } else { NIL };
    let (title, title_view, hides_back) = {
        let d = nav_item(m, top);
        (d.title, d.title_view, d.hides_back)
    };
    let lefts = side_items(m, top, true);
    let rights = side_items(m, top, false);
    let with_back = ext_get::<BackWithLeft>(m, top).is_some_and(|b| b.0);
    let bh = (b.h - 14.0).clamp(24.0, 30.0);
    let by = b.y + (b.h - bh) / 2.0;
    let mut left_edge = b.x + 5.0;
    let mut right_edge = b.x + b.w - 5.0;
    if (lefts.is_empty() || with_back) && back_item != NIL && !hides_back {
        let (back_title, back_custom) = {
            let d = nav_item(m, back_item);
            (d.back, d.title)
        };
        let text = if back_title != NIL {
            let t = bar_item(m, back_title).title;
            if t != NIL { to_rust(m, t) } else { "Back".into() }
        } else if back_custom != NIL {
            to_rust(m, back_custom)
        } else {
            "Back".into()
        };
        let btn = msg_class(m, "UIButton", "buttonWithType:", &[1]);
        let t = new_autoreleased(m, &text);
        msg(m, btn, "setTitle:forState:", &[t, 0]);
        let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[12f32.to_bits()]);
        let label = msg(m, btn, "titleLabel", &[]);
        msg(m, label, "setFont:", &[font]);
        let w = (super::strings::text_size(m, &text, font).w + 24.0).min(b.w / 3.0);
        let s = objc::sel(m, "_appemulonBack:");
        msg(m, btn, "addTarget:action:forControlEvents:", &[this, s, 1 << 6]);
        add_control(m, this, btn, Rect::new(left_edge, by, w, bh));
        left_edge += w + 5.0;
    }
    for left in lefts {
        adopt_item(m, left, this);
        if let Some((c, w)) = button_for_item(m, left, bh) {
            add_control(m, this, c, Rect::new(left_edge, by, w, bh));
            left_edge += w + 5.0;
        }
    }
    for right in rights {
        adopt_item(m, right, this);
        if let Some((c, w)) = button_for_item(m, right, bh) {
            right_edge -= w;
            add_control(m, this, c, Rect::new(right_edge, by, w, bh));
            right_edge -= 5.0;
        }
    }
    let span = (left_edge - b.x).max(b.x + b.w - right_edge);
    let title_rect = Rect::new(b.x + span, b.y + current_title_adjustment(m, this), (b.w - 2.0 * span).max(0.0), b.h);
    if title_view != NIL {
        let f = super::view::frame_of(m, title_view);
        let r = Rect::new(title_rect.x + (title_rect.w - f.w) / 2.0, b.y + (b.h - f.h) / 2.0, f.w, f.h);
        add_control(m, this, title_view, r);
    } else if title != NIL {
        let l = msg_class(m, "UILabel", "alloc", &[]);
        let l = msg(m, l, "initWithFrame:", &rect(title_rect));
        let clear = msg_class(m, "UIColor", "clearColor", &[]);
        msg(m, l, "setBackgroundColor:", &[clear]);
        let white = msg_class(m, "UIColor", "whiteColor", &[]);
        msg(m, l, "setTextColor:", &[white]);
        let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[if super::is_landscape(m) { 16f32 } else { 20f32 }.to_bits()]);
        msg(m, l, "setFont:", &[font]);
        msg(m, l, "setTextAlignment:", &[1]);
        msg(m, l, "setText:", &[title]);
        apply_title_attributes(m, this, l);
        add_control(m, this, l, title_rect);
        objc::release(m, l);
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct BarAppearance {
    attributes: Id,
    adjustments: Vec<(i32, f32)>,
    backgrounds: Vec<(i32, Id)>,
}

fn bar_metrics(m: &Machine) -> i32 {
    if super::is_landscape(m) {
        1
    } else {
        0
    }
}

fn bar_title_adjustment(m: &mut Machine) {
    let (this, _sel, metrics): (Id, Sel, i32) = m.args();
    let r = ext::<BarAppearance>(m, this).adjustments.iter().find(|(k, _)| *k == metrics).map(|(_, v)| *v).unwrap_or(0.0);
    m.ret_f32(r);
}

fn bar_set_title_adjustment(m: &mut Machine) {
    let (this, _sel, adjustment, metrics): (Id, Sel, f32, i32) = m.args();
    let d = ext::<BarAppearance>(m, this);
    d.adjustments.retain(|(k, _)| *k != metrics);
    d.adjustments.push((metrics, adjustment));
    relayout_bar(m, this);
}

fn current_title_adjustment(m: &Machine, bar_obj: Id) -> f32 {
    let metrics = bar_metrics(m);
    let Some(d) = super::ext_get::<BarAppearance>(m, bar_obj) else { return 0.0 };
    let find = |k: i32| d.adjustments.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
    find(metrics).or_else(|| find(0)).unwrap_or(0.0)
}

fn bar_background_image(m: &mut Machine) {
    let (this, _sel, metrics): (Id, Sel, i32) = m.args();
    let r = ext::<BarAppearance>(m, this).backgrounds.iter().find(|(k, _)| *k == metrics).map(|(_, v)| *v).unwrap_or(NIL);
    m.ret_u32(r);
}

fn bar_set_background_image(m: &mut Machine) {
    let (this, _sel, image, metrics): (Id, Sel, Id, i32) = m.args();
    let image = objc::retain(m, image);
    let d = ext::<BarAppearance>(m, this);
    let old: Vec<Id> = d.backgrounds.iter().filter(|(k, _)| *k == metrics).map(|(_, v)| *v).collect();
    d.backgrounds.retain(|(k, _)| *k != metrics);
    if image != NIL {
        d.backgrounds.push((metrics, image));
    }
    for o in old {
        objc::release(m, o);
    }
    super::view::set_needs_display(m, this);
}

fn bar_title_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<BarAppearance>(m, this).attributes;
    m.ret_u32(r);
}

fn bar_set_title_attributes(m: &mut Machine) {
    let (this, _sel, attrs): (Id, Sel, Id) = m.args();
    let attrs = if attrs == NIL { NIL } else { msg(m, attrs, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<BarAppearance>(m, this).attributes, attrs);
    objc::release(m, old);
    relayout_bar(m, this);
}

fn title_attribute(m: &mut Machine, attrs: Id, keys: &[&str]) -> Id {
    for k in keys {
        let v = crate::foundation::dictionary::get_str(m, attrs, k);
        if v != NIL {
            return v;
        }
    }
    NIL
}

fn apply_title_attributes(m: &mut Machine, bar_obj: Id, label: Id) {
    let attrs = super::ext_get::<BarAppearance>(m, bar_obj).map(|t| t.attributes).unwrap_or(NIL);
    if attrs == NIL {
        return;
    }
    let font = title_attribute(m, attrs, &["UITextAttributeFont", "NSFont"]);
    if font != NIL {
        msg(m, label, "setFont:", &[font]);
    }
    let color = title_attribute(m, attrs, &["UITextAttributeTextColor", "NSColor"]);
    if color != NIL {
        msg(m, label, "setTextColor:", &[color]);
    }
    let shadow = title_attribute(m, attrs, &["UITextAttributeTextShadowColor"]);
    if shadow != NIL {
        msg(m, label, "setShadowColor:", &[shadow]);
    }
    let offset = title_attribute(m, attrs, &["UITextAttributeTextShadowOffset"]);
    if offset != NIL {
        let buf = m.heap.alloc(8);
        msg(m, offset, "getValue:", &[buf]);
        let (h, v) = (m.mem().read_u32(buf), m.mem().read_u32(buf + 4));
        m.heap.free(buf);
        msg(m, label, "setShadowOffset:", &[h, v]);
    }
}

fn nav_bar_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = call_view(m, this, "initWithFrame:", &rect(f));
    bar(m, r).style = 0;
    m.ret_u32(r);
}

fn nav_bar_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = call_view(m, this, "initWithCoder:", &[c]);
    let style = coder::decode_int(m, c, "UIBarStyle") as i32;
    let translucent = coder::decode_bool(m, c, "UIBarTranslucent");
    let tint = coder::decode_object(m, c, "UITintColor");
    let tint = objc::retain(m, tint);
    let d = bar(m, r);
    d.style = style;
    d.translucent = translucent;
    d.tint = tint;
    let items = coder::decode_object(m, c, "UIItems");
    set_items_list(m, r, items);
    m.ret_u32(r);
}

fn call_view(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn call_vc(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIViewController");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn bar_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = bar(m, this).items.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn set_items_list(m: &mut Machine, this: Id, arr: Id) {
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    crate::foundation::util::retain_all(m, &items);
    let is_nav = objc::is_kind_of(m, this, "UINavigationBar");
    for i in &items {
        if is_nav {
            nav_item(m, *i).bar = this;
        } else {
            bar_item(m, *i).owner = this;
        }
    }
    let old = std::mem::replace(&mut bar(m, this).items, items);
    crate::foundation::util::release_all(m, &old);
    relayout_bar(m, this);
}

fn bar_set_items(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    set_items_list(m, this, arr);
}

fn bar_set_items_animated(m: &mut Machine) {
    let (this, _sel, arr, _a): (Id, Sel, Id, bool) = m.args();
    set_items_list(m, this, arr);
}

fn nav_bar_push_item(m: &mut Machine, this: Id, item: Id) {
    let d = bar(m, this).delegate;
    if d != NIL && responds_to(m, d, "navigationBar:shouldPushItem:") && msg(m, d, "navigationBar:shouldPushItem:", &[this, item]) & 0xff == 0 {
        return;
    }
    let item = objc::retain(m, item);
    nav_item(m, item).bar = this;
    bar(m, this).items.push(item);
    relayout_bar(m, this);
    if d != NIL && responds_to(m, d, "navigationBar:didPushItem:") {
        msg(m, d, "navigationBar:didPushItem:", &[this, item]);
    }
}

fn nav_bar_pop_item(m: &mut Machine, this: Id) -> Id {
    let Some(top) = bar(m, this).items.last().copied() else {
        return NIL;
    };
    let d = bar(m, this).delegate;
    if d != NIL && responds_to(m, d, "navigationBar:shouldPopItem:") && msg(m, d, "navigationBar:shouldPopItem:", &[this, top]) & 0xff == 0 {
        return NIL;
    }
    bar(m, this).items.pop();
    relayout_bar(m, this);
    if d != NIL && responds_to(m, d, "navigationBar:didPopItem:") {
        msg(m, d, "navigationBar:didPopItem:", &[this, top]);
    }
    autorelease(m, top)
}

fn push_navigation_item(m: &mut Machine) {
    let (this, _sel, item, _a): (Id, Sel, Id, bool) = m.args();
    nav_bar_push_item(m, this, item);
}

fn pop_navigation_item(m: &mut Machine) {
    let (this, _sel, _a): (Id, Sel, bool) = m.args();
    let r = nav_bar_pop_item(m, this);
    m.ret_u32(r);
}

fn top_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar(m, this).items.last().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn back_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let items = bar(m, this).items.clone();
    let r = if items.len() >= 2 { items[items.len() - 2] } else { NIL };
    m.ret_u32(r);
}

fn nav_bar_back(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let owner = bar(m, this).owner;
    if owner != NIL {
        msg(m, owner, "popViewControllerAnimated:", &[1]);
    } else {
        nav_bar_pop_item(m, this);
    }
}

macro_rules! bar_prop {
    ($get:ident, $set:ident, $field:ident, int) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bar(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            bar(m, this).$field = v;
            super::view::set_needs_display(m, this);
        }
    };
    ($get:ident, $set:ident, $field:ident, obj) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = bar(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = objc::retain(m, v);
            let old = std::mem::replace(&mut bar(m, this).$field, v);
            objc::release(m, old);
            super::view::set_needs_display(m, this);
        }
    };
}

bar_prop!(bar_style, bar_set_style, style, int);
bar_prop!(bar_tint, bar_set_tint, tint, obj);
bar_prop!(bar_bar_tint, bar_set_bar_tint, bar_tint, obj);

fn bar_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar(m, this).delegate;
    m.ret_u32(r);
}

fn bar_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    bar(m, this).delegate = d;
}

fn bar_translucent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar(m, this).translucent;
    m.ret_bool(r);
}

fn bar_set_translucent(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    bar(m, this).translucent = v;
}

fn nav_bar_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let metrics = bar_metrics(m);
    let image = super::ext_get::<BarAppearance>(m, this).and_then(|d| {
        let find = |k: i32| d.backgrounds.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
        find(metrics).or_else(|| find(0))
    });
    match image {
        Some(img) => {
            let b = bounds_of(m, this);
            msg(m, img, "drawInRect:", &rect(b));
        }
        None => draw_bar_background(m, this, [0.43, 0.52, 0.64]),
    }
}

fn bar_layout_subviews(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    relayout_bar(m, this);
}

fn bar_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    clear_controls(m, this);
    if let Some(d) = ext_take::<BarData>(m, this) {
        crate::foundation::util::release_all(m, &d.items);
        objc::release(m, d.tint);
        objc::release(m, d.bar_tint);
    }
    if let Some(s) = ext_take::<ShadowImage>(m, this) {
        objc::release(m, s.0);
    }
    if let Some(t) = ext_take::<TabBarImages>(m, this) {
        crate::foundation::util::release_all(m, &[t.selection_indicator, t.background]);
    }
    if let Some(t) = ext_take::<BarAppearance>(m, this) {
        objc::release(m, t.attributes);
        for (_, img) in t.backgrounds {
            objc::release(m, img);
        }
    }
    call_view(m, this, "dealloc", &[]);
}

fn layout_toolbar(m: &mut Machine, this: Id) {
    clear_controls(m, this);
    let b = bounds_of(m, this);
    let items = bar(m, this).items.clone();
    let bh = (b.h - 14.0).clamp(24.0, 30.0);
    let by = b.y + (b.h - bh) / 2.0;
    let mut built = Vec::new();
    let mut fixed = 0.0;
    let mut flex = 0;
    for it in &items {
        let (system, width) = {
            let d = bar_item(m, *it);
            (d.system, d.width)
        };
        match system {
            5 => {
                flex += 1;
                built.push((None, 0.0, true));
            }
            6 => {
                fixed += width;
                built.push((None, width, false));
            }
            _ => {
                let r = button_for_item(m, *it, bh);
                let w = r.as_ref().map(|x| x.1).unwrap_or(0.0);
                fixed += w;
                built.push((r.map(|x| x.0), w, false));
            }
        }
    }
    let gaps = built.len().saturating_sub(1) as f32 * 10.0;
    let free = (b.w - 12.0 - fixed - gaps).max(0.0);
    let flex_w = if flex > 0 { free / flex as f32 } else { 0.0 };
    let mut x = b.x + 6.0;
    for (c, w, is_flex) in built {
        let w = if is_flex { flex_w } else { w };
        if let Some(c) = c {
            add_control(m, this, c, Rect::new(x, by, w, bh));
        }
        x += w + 10.0;
    }
}

fn toolbar_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    draw_bar_background(m, this, [0.43, 0.52, 0.64]);
}

fn layout_tab_bar(m: &mut Machine, this: Id) {
    clear_controls(m, this);
    let b = bounds_of(m, this);
    let items = bar(m, this).items.clone();
    if items.is_empty() {
        return;
    }
    let selected = bar(m, this).selected;
    let w = b.w / items.len() as f32;
    for (i, it) in items.iter().enumerate() {
        let (title, image) = {
            let d = bar_item(m, *it);
            (d.title, d.image)
        };
        let btn = msg_class(m, "UIButton", "buttonWithType:", &[0]);
        if image != NIL {
            msg(m, btn, "setImage:forState:", &[image, 0]);
        }
        if title != NIL {
            msg(m, btn, "setTitle:forState:", &[title, 0]);
        }
        let color = if *it == selected {
            msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[0.2f32.to_bits(), 0.6f32.to_bits(), 1f32.to_bits(), 1f32.to_bits()])
        } else {
            msg_class(m, "UIColor", "colorWithWhite:alpha:", &[0.6f32.to_bits(), 1f32.to_bits()])
        };
        msg(m, btn, "setTitleColor:forState:", &[color, 0]);
        let indicator = ext_get::<TabBarImages>(m, this).map(|t| t.selection_indicator).unwrap_or(NIL);
        if *it == selected && indicator != NIL {
            msg(m, btn, "setBackgroundImage:forState:", &[indicator, 0]);
        }
        let font = msg_class(m, "UIFont", "boldSystemFontOfSize:", &[10f32.to_bits()]);
        let label = msg(m, btn, "titleLabel", &[]);
        msg(m, label, "setFont:", &[font]);
        msg(m, btn, "setTag:", &[i as u32]);
        let s = objc::sel(m, "_appemulonSelectTab:");
        msg(m, btn, "addTarget:action:forControlEvents:", &[this, s, 1 << 6]);
        add_control(m, this, btn, Rect::new(b.x + w * i as f32, b.y, w, b.h));
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TabBarImages {
    selection_indicator: Id,
    background: Id,
}

fn tab_bar_image(m: &mut Machine, this: Id, background: bool) -> Id {
    ext_get::<TabBarImages>(m, this).map(|t| if background { t.background } else { t.selection_indicator }).unwrap_or(NIL)
}

fn tab_bar_set_image(m: &mut Machine, this: Id, img: Id, background: bool) {
    let img = objc::retain(m, img);
    let t = ext::<TabBarImages>(m, this);
    let old = std::mem::replace(if background { &mut t.background } else { &mut t.selection_indicator }, img);
    objc::release(m, old);
    if background {
        super::view::set_needs_display(m, this);
    } else {
        relayout_bar(m, this);
    }
}

fn tab_bar_selection_indicator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tab_bar_image(m, this, false);
    m.ret_u32(r);
}

fn tab_bar_set_selection_indicator(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    tab_bar_set_image(m, this, img, false);
}

fn tab_bar_background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tab_bar_image(m, this, true);
    m.ret_u32(r);
}

fn tab_bar_set_background(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    tab_bar_set_image(m, this, img, true);
}

fn tab_bar_draw(m: &mut Machine) {
    let (this, _sel, _r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    if ctx == NIL {
        return;
    }
    let b = bounds_of(m, this);
    let background = tab_bar_image(m, this, true);
    if background != NIL {
        msg(m, background, "drawInRect:", &rect(b));
        return;
    }
    let bar_tint = bar(m, this).bar_tint;
    if bar_tint != NIL {
        let c = super::color::color_of(m, bar_tint);
        crate::frameworks::cg::fill_rect_rgba(m, ctx, b, [c.r, c.g, c.b, 1.0]);
        return;
    }
    crate::frameworks::cg::fill_rect_rgba(m, ctx, b, [0.1, 0.1, 0.1, 1.0]);
    crate::frameworks::cg::fill_rect_rgba(m, ctx, Rect::new(b.x, b.y, b.w, b.h / 2.0), [0.2, 0.2, 0.2, 1.0]);
}

fn tab_bar_select(m: &mut Machine) {
    let (this, _sel, sender): (Id, Sel, Id) = m.args();
    let idx = msg(m, sender, "tag", &[]) as usize;
    let Some(item) = bar(m, this).items.get(idx).copied() else {
        return;
    };
    let owner = bar(m, this).owner;
    if owner != NIL {
        select_tab(m, owner, idx, true);
        return;
    }
    bar(m, this).selected = item;
    relayout_bar(m, this);
    let d = bar(m, this).delegate;
    if d != NIL && responds_to(m, d, "tabBar:didSelectItem:") {
        msg(m, d, "tabBar:didSelectItem:", &[this, item]);
    }
}

fn tab_bar_selected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = bar(m, this).selected;
    m.ret_u32(r);
}

fn tab_bar_set_selected(m: &mut Machine) {
    let (this, _sel, item): (Id, Sel, Id) = m.args();
    bar(m, this).selected = item;
    relayout_bar(m, this);
}

fn nav(m: &mut Machine, this: Id) -> &mut NavControllerData {
    ext::<NavControllerData>(m, this)
}

fn ensure_nav_view(m: &mut Machine, this: Id) {
    ensure_nav_view_with(m, this, NIL, NIL);
}

fn ensure_nav_view_with(m: &mut Machine, this: Id, bar_class: Id, toolbar_class: Id) {
    if nav(m, this).bar != NIL {
        return;
    }
    let bar_class = if bar_class == NIL { objc::class_named(m, "UINavigationBar") } else { bar_class };
    let toolbar_class = if toolbar_class == NIL { objc::class_named(m, "UIToolbar") } else { toolbar_class };
    let bar_obj = msg(m, bar_class, "alloc", &[]);
    let bar_obj = msg(m, bar_obj, "initWithFrame:", &rect(Rect::new(0.0, 0.0, 320.0, 44.0)));
    bar(m, bar_obj).owner = this;
    nav(m, this).bar = bar_obj;
    let tb = msg(m, toolbar_class, "alloc", &[]);
    let tb = msg(m, tb, "initWithFrame:", &rect(Rect::new(0.0, 0.0, 320.0, 44.0)));
    nav(m, this).toolbar = tb;
    nav(m, this).toolbar_hidden = true;
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct InteractivePop(Id);

pub fn can_pop_interactively(m: &Machine, nav_controller: Id) -> bool {
    ext_get::<NavControllerData>(m, nav_controller).is_some_and(|d| d.stack.len() > 1)
}

fn attach_interactive_pop(m: &mut Machine, this: Id, v: Id) {
    let g = ext_get::<InteractivePop>(m, this).map(|p| p.0).unwrap_or(NIL);
    if g != NIL && v != NIL {
        msg(m, v, "addGestureRecognizer:", &[g]);
    }
}

fn nav_interactive_pop(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let mut g = ext_get::<InteractivePop>(m, this).map(|p| p.0).unwrap_or(NIL);
    if g == NIL {
        g = super::gesture::new_recognizer(m, "UIScreenEdgePanGestureRecognizer", this, "_handleInteractivePopGesture:", true);
        msg(m, g, "setEdges:", &[2]);
        super::gesture::set_pops(m, g, this);
        ext::<InteractivePop>(m, this).0 = g;
        let v = controller::loaded_view(m, this);
        attach_interactive_pop(m, this, v);
    }
    m.ret_u32(g);
}

fn nav_handle_interactive_pop(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    if msg(m, g, "state", &[]) as i32 != super::gesture::ENDED || !can_pop_interactively(m, this) {
        return;
    }
    let (t, v) = super::gesture::translation_and_velocity(m, g);
    let width = {
        let view = controller::loaded_view(m, this);
        if view == NIL { super::screen_bounds().w } else { bounds_of(m, view).w }
    };
    if t.x > width / 2.0 || (t.x > 0.0 && v.x > 500.0) {
        msg(m, this, "popViewControllerAnimated:", &[1]);
    }
}

fn nav_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ensure_nav_view(m, this);
    let b = super::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &rect(b));
    msg(m, v, "setAutoresizingMask:", &[18]);
    attach_interactive_pop(m, this, v);
    msg(m, this, "setView:", &[v]);
    objc::release(m, v);
    place_children(m, this, false);
    super::view::set_needs_layout(m, v);
}

fn bar_view_hidden(m: &Machine, bar: Id) -> bool {
    bar != NIL && m.objc.host::<ViewData>(bar).is_some_and(|d| d.hidden)
}

pub fn relayout_container(m: &mut Machine, vc: Id) {
    if objc::is_kind_of(m, vc, "UINavigationController") {
        nav_layout(m, vc);
    } else if objc::is_kind_of(m, vc, "UITabBarController") {
        tab_layout(m, vc);
    }
}

pub fn nav_layout(m: &mut Machine, this: Id) {
    place_children(m, this, true);
}

fn place_children(m: &mut Machine, this: Id, load: bool) {
    let v = controller::loaded_view(m, this);
    if v == NIL {
        return;
    }
    ensure_nav_view(m, this);
    let b = bounds_of(m, v);
    let (bar_obj, tb, hidden, tb_hidden, top) = {
        let d = nav(m, this);
        (d.bar, d.toolbar, d.bar_hidden, d.toolbar_hidden, d.stack.last().copied().unwrap_or(NIL))
    };
    let hidden = hidden || bar_view_hidden(m, bar_obj);
    let bh = bar_height(m);
    let mut content = b;
    if hidden {
        remove_from_superview(m, bar_obj);
    } else {
        set_frame(m, bar_obj, Rect::new(b.x, b.y, b.w, bh));
        add_subview(m, v, bar_obj);
        content.y += bh;
        content.h -= bh;
    }
    if tb_hidden {
        remove_from_superview(m, tb);
    } else {
        set_frame(m, tb, Rect::new(b.x, b.y + b.h - bh, b.w, bh));
        add_subview(m, v, tb);
        content.h -= bh;
    }
    let shown = nav(m, this).shown;
    if shown != top {
        let old_view = if shown != NIL { controller::loaded_view(m, shown) } else { NIL };
        if old_view != NIL {
            remove_from_superview(m, old_view);
        }
        nav(m, this).shown = top;
    }
    if top != NIL {
        let tv = if load { controller::view_of(m, top) } else { controller::loaded_view(m, top) };
        if tv != NIL {
            set_frame(m, tv, content);
            if let Some(d) = m.objc.host_mut::<ViewData>(tv) {
                d.transform = super::geometry::Affine::IDENTITY;
            }
            add_subview(m, v, tv);
        }
    }
    if !hidden {
        add_subview(m, v, bar_obj);
    }
}

fn nav_init_with_root(m: &mut Machine) {
    let (this, _sel, root): (Id, Sel, Id) = m.args();
    let r = call_vc(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if root != NIL {
        push(m, r, root, false);
    }
    m.ret_u32(r);
}

fn nav_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = call_vc(m, this, "initWithCoder:", &[c]);
    nav(m, r);
    let nib_bar = coder::decode_object(m, c, "UINavigationBar");
    if nib_bar != NIL {
        ensure_nav_view(m, r);
        let (style, translucent, tint) = {
            let d = bar(m, nib_bar);
            (d.style, d.translucent, d.tint)
        };
        let tint = objc::retain(m, tint);
        let b = nav(m, r).bar;
        let d = bar(m, b);
        d.style = style;
        d.translucent = translucent;
        let old = std::mem::replace(&mut d.tint, tint);
        objc::release(m, old);
    }
    let vcs = coder::decode_object(m, c, "UIViewControllers");
    if vcs != NIL {
        for vc in crate::foundation::array::items_of(m, vcs) {
            push(m, r, vc, false);
        }
    }
    m.ret_u32(r);
}

fn nav_init_with_bar_classes(m: &mut Machine) {
    let (this, _sel, bar_class, toolbar_class): (Id, Sel, Id, Id) = m.args();
    let r = call_vc(m, this, "initWithNibName:bundle:", &[NIL, NIL]);
    if r != NIL {
        ensure_nav_view_with(m, r, bar_class, toolbar_class);
    }
    m.ret_u32(r);
}

fn nav_init_with_nib(m: &mut Machine) {
    let (this, _sel, nib, bundle): (Id, Sel, Id, Id) = m.args();
    let r = call_vc(m, this, "initWithNibName:bundle:", &[nib, bundle]);
    nav(m, r);
    m.ret_u32(r);
}

fn delegate_show(m: &mut Machine, this: Id, vc: Id, will: bool, animated: bool) {
    let d = nav(m, this).delegate;
    let s = if will { "navigationController:willShowViewController:animated:" } else { "navigationController:didShowViewController:animated:" };
    if d != NIL && responds_to(m, d, s) {
        msg(m, d, s, &[this, vc, animated as u32]);
    }
}

fn is_visible(m: &mut Machine, this: Id) -> bool {
    let v = controller::loaded_view(m, this);
    v != NIL && super::view::window_of(m, v) != NIL
}

fn push(m: &mut Machine, this: Id, vc: Id, animated: bool) {
    if vc == NIL || nav(m, this).stack.contains(&vc) {
        return;
    }
    let visible = is_visible(m, this);
    let prev = nav(m, this).stack.last().copied().unwrap_or(NIL);
    let vc = objc::retain(m, vc);
    nav(m, this).stack.push(vc);
    controller::set_parent(m, vc, this);
    ensure_nav_view(m, this);
    let item = controller::navigation_item_of(m, vc);
    let bar_obj = nav(m, this).bar;
    let item = objc::retain(m, item);
    nav_item(m, item).bar = bar_obj;
    bar(m, bar_obj).items.push(item);
    relayout_bar(m, bar_obj);
    let coordinator = if visible {
        let container = controller::loaded_view(m, this);
        super::transition::begin(m, prev, vc, container, &[this], false, Rect::default())
    } else {
        NIL
    };
    controller::set_moving(m, vc, false, true);
    if visible {
        delegate_show(m, this, vc, true, animated);
        if prev != NIL {
            msg(m, prev, "viewWillDisappear:", &[animated as u32]);
        }
        msg(m, vc, "viewWillAppear:", &[animated as u32]);
    }
    nav_layout(m, this);
    super::transition::finish(m, coordinator, false);
    if visible {
        if prev != NIL {
            msg(m, prev, "viewDidDisappear:", &[animated as u32]);
        }
        msg(m, vc, "viewDidAppear:", &[animated as u32]);
        delegate_show(m, this, vc, false, animated);
    }
    controller::set_moving(m, vc, false, false);
    super::orientation::reorient_root(m, this);
}

fn pop_to(m: &mut Machine, this: Id, keep: usize, animated: bool) -> Vec<Id> {
    let len = nav(m, this).stack.len();
    if keep >= len || keep == 0 {
        return Vec::new();
    }
    let visible = is_visible(m, this);
    let old_top = nav(m, this).stack.last().copied().unwrap_or(NIL);
    let popped: Vec<Id> = nav(m, this).stack.drain(keep..).collect();
    let new_top = nav(m, this).stack.last().copied().unwrap_or(NIL);
    let bar_obj = nav(m, this).bar;
    let removed: Vec<Id> = {
        let b = bar(m, bar_obj);
        let n = b.items.len().saturating_sub(popped.len());
        b.items.drain(n..).collect()
    };
    crate::foundation::util::release_all(m, &removed);
    relayout_bar(m, bar_obj);
    let coordinator = if visible {
        let container = controller::loaded_view(m, this);
        super::transition::begin(m, old_top, new_top, container, &[this], false, Rect::default())
    } else {
        NIL
    };
    controller::set_moving(m, old_top, true, false);
    if visible {
        delegate_show(m, this, new_top, true, animated);
        msg(m, old_top, "viewWillDisappear:", &[animated as u32]);
        msg(m, new_top, "viewWillAppear:", &[animated as u32]);
    }
    nav_layout(m, this);
    super::transition::finish(m, coordinator, false);
    for p in &popped {
        let pv = controller::loaded_view(m, *p);
        if pv != NIL {
            remove_from_superview(m, pv);
        }
        controller::set_parent(m, *p, NIL);
    }
    if visible {
        msg(m, old_top, "viewDidDisappear:", &[animated as u32]);
        msg(m, new_top, "viewDidAppear:", &[animated as u32]);
        delegate_show(m, this, new_top, false, animated);
    }
    controller::set_moving(m, old_top, false, false);
    super::orientation::reorient_root(m, this);
    popped.into_iter().map(|p| autorelease(m, p)).collect()
}

fn nav_push(m: &mut Machine) {
    let (this, _sel, vc, animated): (Id, Sel, Id, bool) = m.args();
    push(m, this, vc, animated);
}

fn nav_pop(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    let len = nav(m, this).stack.len();
    let r = pop_to(m, this, len.saturating_sub(1), animated);
    m.ret_u32(r.first().copied().unwrap_or(NIL));
}

fn nav_pop_to_root(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    let r = pop_to(m, this, 1, animated);
    let a = crate::foundation::array::new_array_autoreleased(m, &r);
    m.ret_u32(a);
}

fn nav_pop_to(m: &mut Machine) {
    let (this, _sel, vc, animated): (Id, Sel, Id, bool) = m.args();
    let idx = nav(m, this).stack.iter().position(|x| *x == vc);
    let r = match idx {
        Some(i) => pop_to(m, this, i + 1, animated),
        None => Vec::new(),
    };
    let a = crate::foundation::array::new_array_autoreleased(m, &r);
    m.ret_u32(a);
}

fn nav_view_controllers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = nav(m, this).stack.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &s);
    m.ret_u32(r);
}

fn nav_set_view_controllers(m: &mut Machine, this: Id, arr: Id) {
    let items = crate::foundation::array::items_of(m, arr);
    let len = nav(m, this).stack.len();
    if len > 0 {
        let first = nav(m, this).stack[0];
        pop_to(m, this, 1, false);
        let old = std::mem::take(&mut nav(m, this).stack);
        let bar_obj = nav(m, this).bar;
        let removed: Vec<Id> = std::mem::take(&mut bar(m, bar_obj).items);
        crate::foundation::util::release_all(m, &removed);
        let fv = controller::loaded_view(m, first);
        if fv != NIL {
            remove_from_superview(m, fv);
        }
        nav(m, this).shown = NIL;
        for o in old {
            controller::set_parent(m, o, NIL);
            objc::release(m, o);
        }
    }
    for vc in items {
        push(m, this, vc, false);
    }
}

fn nav_set_vcs(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    nav_set_view_controllers(m, this, arr);
}

fn nav_set_vcs_animated(m: &mut Machine) {
    let (this, _sel, arr, _a): (Id, Sel, Id, bool) = m.args();
    nav_set_view_controllers(m, this, arr);
}

fn nav_top(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nav(m, this).stack.last().copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn nav_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let top = nav(m, this).stack.last().copied().unwrap_or(NIL);
    let presented = msg(m, this, "presentedViewController", &[]);
    m.ret_u32(if presented != NIL { presented } else { top });
}

fn nav_bar_getter(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ensure_nav_view(m, this);
    let r = nav(m, this).bar;
    m.ret_u32(r);
}

fn nav_toolbar_getter(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ensure_nav_view(m, this);
    let r = nav(m, this).toolbar;
    m.ret_u32(r);
}

fn nav_bar_hidden(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = nav(m, this).bar;
    let r = nav(m, this).bar_hidden || bar_view_hidden(m, b);
    m.ret_bool(r);
}

fn nav_set_bar_hidden(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    nav(m, this).bar_hidden = v;
    let b = nav(m, this).bar;
    if b != NIL {
        msg(m, b, "setHidden:", &[v as u32]);
    }
    nav_layout(m, this);
}

fn nav_set_bar_hidden_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, bool, bool) = m.args();
    nav(m, this).bar_hidden = v;
    let b = nav(m, this).bar;
    if b != NIL {
        msg(m, b, "setHidden:", &[v as u32]);
    }
    nav_layout(m, this);
}

fn nav_toolbar_hidden(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nav(m, this).toolbar_hidden;
    m.ret_bool(r);
}

fn nav_set_toolbar_hidden(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    nav(m, this).toolbar_hidden = v;
    nav_layout(m, this);
}

fn nav_set_toolbar_hidden_animated(m: &mut Machine) {
    let (this, _sel, v, _a): (Id, Sel, bool, bool) = m.args();
    nav(m, this).toolbar_hidden = v;
    nav_layout(m, this);
}

fn nav_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = nav(m, this).delegate;
    m.ret_u32(r);
}

fn nav_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    nav(m, this).delegate = d;
}

fn nav_should_autorotate(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, i32) = m.args();
    let top = nav(m, this).stack.last().copied().unwrap_or(NIL);
    let r = if top == NIL { o == 1 } else { msg(m, top, "shouldAutorotateToInterfaceOrientation:", &[o as u32]) & 0xff != 0 };
    m.ret_bool(r);
}

fn nav_appearance(m: &mut Machine) {
    let (this, s, animated): (Id, Sel, bool) = m.args();
    if s == objc::sel(m, "viewWillAppear:") {
        nav_layout(m, this);
    }
    let top = nav(m, this).stack.last().copied().unwrap_or(NIL);
    if top != NIL {
        msg_send(m, top, s, &[animated as u32]);
    }
}

fn nav_view_will_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    nav_layout(m, this);
}

fn nav_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<NavControllerData>(m, this) {
        for vc in &d.stack {
            controller::set_parent(m, *vc, NIL);
        }
        crate::foundation::util::release_all(m, &d.stack);
        crate::foundation::util::release_all(m, &[d.bar, d.toolbar]);
    }
    if let Some(p) = ext_take::<InteractivePop>(m, this) {
        super::gesture::set_pops(m, p.0, NIL);
        msg(m, p.0, "removeTarget:action:", &[this, 0]);
        objc::release(m, p.0);
    }
    call_vc(m, this, "dealloc", &[]);
}

fn tabs(m: &mut Machine, this: Id) -> &mut TabControllerData {
    ext::<TabControllerData>(m, this)
}

fn ensure_tab_bar(m: &mut Machine, this: Id) -> Id {
    if tabs(m, this).bar == NIL {
        let b = msg_class(m, "UITabBar", "alloc", &[]);
        let b = msg(m, b, "initWithFrame:", &rect(Rect::new(0.0, 0.0, 320.0, 49.0)));
        bar(m, b).owner = this;
        tabs(m, this).bar = b;
    }
    tabs(m, this).bar
}

fn tab_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = super::screen_bounds();
    let v = msg_class(m, "UIView", "alloc", &[]);
    let v = msg(m, v, "initWithFrame:", &rect(b));
    msg(m, this, "setView:", &[v]);
    objc::release(m, v);
    tab_layout(m, this);
}

fn tab_layout(m: &mut Machine, this: Id) {
    let v = controller::loaded_view(m, this);
    if v == NIL {
        return;
    }
    let tb = ensure_tab_bar(m, this);
    let b = bounds_of(m, v);
    set_frame(m, tb, Rect::new(b.x, b.y + b.h - 49.0, b.w, 49.0));
    add_subview(m, v, tb);
    let (cur, shown) = {
        let d = tabs(m, this);
        (d.controllers.get(d.selected).copied().unwrap_or(NIL), d.shown)
    };
    if shown != cur && shown != NIL {
        let ov = controller::loaded_view(m, shown);
        if ov != NIL {
            remove_from_superview(m, ov);
        }
    }
    tabs(m, this).shown = cur;
    if cur != NIL {
        let cv = controller::view_of(m, cur);
        set_frame(m, cv, Rect::new(b.x, b.y, b.w, b.h - 49.0));
        add_subview(m, v, cv);
    }
    add_subview(m, v, tb);
}

fn select_tab(m: &mut Machine, this: Id, idx: usize, from_user: bool) {
    let Some(vc) = tabs(m, this).controllers.get(idx).copied() else {
        return;
    };
    let d = tabs(m, this).delegate;
    if from_user && d != NIL && responds_to(m, d, "tabBarController:shouldSelectViewController:") && msg(m, d, "tabBarController:shouldSelectViewController:", &[this, vc]) & 0xff == 0 {
        return;
    }
    let old = {
        let d = tabs(m, this);
        d.controllers.get(d.selected).copied().unwrap_or(NIL)
    };
    let visible = is_visible(m, this);
    tabs(m, this).selected = idx;
    let tb = ensure_tab_bar(m, this);
    let item = msg(m, vc, "tabBarItem", &[]);
    bar(m, tb).selected = item;
    relayout_bar(m, tb);
    if visible && old != vc {
        msg(m, old, "viewWillDisappear:", &[0]);
        msg(m, vc, "viewWillAppear:", &[0]);
    }
    tab_layout(m, this);
    if visible && old != vc {
        msg(m, old, "viewDidDisappear:", &[0]);
        msg(m, vc, "viewDidAppear:", &[0]);
    }
    if from_user && d != NIL && responds_to(m, d, "tabBarController:didSelectViewController:") {
        msg(m, d, "tabBarController:didSelectViewController:", &[this, vc]);
    }
}

fn tab_set_controllers(m: &mut Machine, this: Id, arr: Id) {
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    crate::foundation::util::retain_all(m, &items);
    for vc in &items {
        controller::set_parent(m, *vc, this);
    }
    let old = std::mem::replace(&mut tabs(m, this).controllers, items.clone());
    for o in &old {
        if !items.contains(o) {
            controller::set_parent(m, *o, NIL);
        }
    }
    crate::foundation::util::release_all(m, &old);
    let tb = ensure_tab_bar(m, this);
    let bar_items: Vec<Id> = items.iter().map(|vc| msg(m, *vc, "tabBarItem", &[])).collect();
    let arr = crate::foundation::array::new_array_autoreleased(m, &bar_items);
    set_items_list(m, tb, arr);
    let sel = tabs(m, this).selected.min(items.len().saturating_sub(1));
    select_tab(m, this, sel, false);
}

fn tab_set_vcs(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    tab_set_controllers(m, this, arr);
}

fn tab_set_vcs_animated(m: &mut Machine) {
    let (this, _sel, arr, _a): (Id, Sel, Id, bool) = m.args();
    tab_set_controllers(m, this, arr);
}

fn tab_vcs(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = tabs(m, this).controllers.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &c);
    m.ret_u32(r);
}

fn tab_selected_index(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tabs(m, this).selected as u32;
    m.ret_u32(r);
}

fn tab_set_selected_index(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    select_tab(m, this, i as usize, false);
}

fn tab_selected_vc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = tabs(m, this);
    let r = d.controllers.get(d.selected).copied().unwrap_or(NIL);
    m.ret_u32(r);
}

fn tab_set_selected_vc(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    if let Some(i) = tabs(m, this).controllers.iter().position(|x| *x == vc) {
        select_tab(m, this, i, false);
    }
}

fn tab_bar_getter(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ensure_tab_bar(m, this);
    m.ret_u32(r);
}

fn tab_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tabs(m, this).delegate;
    m.ret_u32(r);
}

fn tab_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    tabs(m, this).delegate = d;
}

fn tab_should_autorotate(m: &mut Machine) {
    let (this, _sel, o): (Id, Sel, i32) = m.args();
    let vcs = tabs(m, this).controllers.clone();
    let mut r = !vcs.is_empty() || o == 1;
    for vc in vcs {
        if msg(m, vc, "shouldAutorotateToInterfaceOrientation:", &[o as u32]) & 0xff == 0 {
            r = false;
        }
    }
    m.ret_bool(r);
}

fn tab_more_navigation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if tabs(m, this).more == NIL {
        let n = msg_class(m, "UINavigationController", "alloc", &[]);
        let n = msg(m, n, "initWithNibName:bundle:", &[NIL, NIL]);
        tabs(m, this).more = n;
    }
    let r = tabs(m, this).more;
    m.ret_u32(r);
}

fn tab_customizable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = tabs(m, this).customizable;
    m.ret_u32(r);
}

fn tab_set_customizable(m: &mut Machine) {
    let (this, _sel, arr): (Id, Sel, Id) = m.args();
    let arr = if arr == NIL { NIL } else { msg(m, arr, "copy", &[]) };
    let old = std::mem::replace(&mut tabs(m, this).customizable, arr);
    objc::release(m, old);
}

fn tab_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<TabControllerData>(m, this) {
        for vc in &d.controllers {
            controller::set_parent(m, *vc, NIL);
        }
        crate::foundation::util::release_all(m, &d.controllers);
        objc::release(m, d.bar);
        objc::release(m, d.more);
        objc::release(m, d.customizable);
    }
    call_vc(m, this, "dealloc", &[]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIBarItem",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("imageInsets", item_image_insets),
            ("setImageInsets:", item_set_image_insets),
            ("init", item_init),
            ("title", item_title),
            ("setTitle:", item_set_title),
            ("image", item_image),
            ("setImage:", item_set_image),
            ("tag", item_tag),
            ("setTag:", item_set_tag),
            ("isEnabled", item_enabled),
            ("setEnabled:", item_set_enabled),
            ("dealloc", item_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIBarButtonItem",
        superclass: Some("UIBarItem"),
        class_methods: &[],
        instance_methods: &[
            ("initWithTitle:style:target:action:", item_init_with_title),
            ("initWithImage:style:target:action:", item_init_with_image),
            ("initWithImage:landscapeImagePhone:style:target:action:", item_init_with_landscape_image),
            ("landscapeImagePhone", item_landscape_image),
            ("setLandscapeImagePhone:", item_set_landscape_image),
            ("backgroundImageForState:barMetrics:", item_background_image),
            ("setBackgroundImage:forState:barMetrics:", item_set_background_image),
            ("initWithBarButtonSystemItem:target:action:", item_init_with_system),
            ("initWithCustomView:", item_init_with_custom_view),
            ("initWithCoder:", item_init_with_coder),
            ("style", item_style),
            ("setStyle:", item_set_style),
            ("target", item_target),
            ("setTarget:", item_set_target),
            ("action", item_action),
            ("setAction:", item_set_action),
            ("customView", item_custom_view),
            ("setCustomView:", item_set_custom_view),
            ("width", item_width),
            ("setWidth:", item_set_width),
            ("_appemulonFire:", item_fire),
        ],
    },
    ClassTemplate {
        name: "UITabBarItem",
        superclass: Some("UIBarItem"),
        class_methods: &[],
        instance_methods: &[
            ("initWithTitle:image:tag:", tab_item_init),
            ("initWithTabBarSystemItem:tag:", tab_item_init_system),
            ("initWithCoder:", tab_item_init_with_coder),
            ("badgeValue", item_badge),
            ("setBadgeValue:", item_set_badge),
        ],
    },
    ClassTemplate {
        name: "UINavigationItem",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", nav_item_init),
            ("initWithTitle:", nav_item_init_with_title),
            ("initWithCoder:", nav_item_init_with_coder),
            ("title", nav_title),
            ("setTitle:", nav_set_title),
            ("titleView", nav_title_view),
            ("setTitleView:", nav_set_title_view),
            ("leftBarButtonItem", nav_left),
            ("setLeftBarButtonItem:", nav_set_left),
            ("setLeftBarButtonItem:animated:", nav_set_left_animated),
            ("rightBarButtonItem", nav_right),
            ("setRightBarButtonItem:", nav_set_right),
            ("setRightBarButtonItem:animated:", nav_set_right_animated),
            ("leftBarButtonItems", nav_left_items),
            ("setLeftBarButtonItems:", nav_set_left_items),
            ("setLeftBarButtonItems:animated:", nav_set_left_items_animated),
            ("rightBarButtonItems", nav_right_items),
            ("setRightBarButtonItems:", nav_set_right_items),
            ("setRightBarButtonItems:animated:", nav_set_right_items_animated),
            ("leftItemsSupplementBackButton", nav_supplements_back),
            ("setLeftItemsSupplementBackButton:", nav_set_supplements_back),
            ("backBarButtonItem", nav_back),
            ("setBackBarButtonItem:", nav_set_back),
            ("prompt", nav_prompt),
            ("setPrompt:", nav_set_prompt),
            ("hidesBackButton", nav_hides_back),
            ("setHidesBackButton:", nav_set_hides_back),
            ("setHidesBackButton:animated:", nav_set_hides_back_animated),
            ("dealloc", nav_item_dealloc),
        ],
    },
    ClassTemplate {
        name: "UINavigationBar",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithFrame:", nav_bar_init_with_frame),
            ("initWithCoder:", nav_bar_init_with_coder),
            ("items", bar_items),
            ("setItems:", bar_set_items),
            ("setItems:animated:", bar_set_items_animated),
            ("pushNavigationItem:animated:", push_navigation_item),
            ("popNavigationItemAnimated:", pop_navigation_item),
            ("topItem", top_item),
            ("backItem", back_item),
            ("barStyle", bar_style),
            ("setBarStyle:", bar_set_style),
            ("tintColor", bar_tint),
            ("setTintColor:", bar_set_tint),
            ("barTintColor", bar_bar_tint),
            ("setBarTintColor:", bar_set_bar_tint),
            ("isTranslucent", bar_translucent),
            ("setTranslucent:", bar_set_translucent),
            ("delegate", bar_delegate),
            ("setDelegate:", bar_set_delegate),
            ("drawRect:", nav_bar_draw),
            ("titleTextAttributes", bar_title_attributes),
            ("setTitleTextAttributes:", bar_set_title_attributes),
            ("titleVerticalPositionAdjustmentForBarMetrics:", bar_title_adjustment),
            ("setTitleVerticalPositionAdjustment:forBarMetrics:", bar_set_title_adjustment),
            ("backgroundImageForBarMetrics:", bar_background_image),
            ("setBackgroundImage:forBarMetrics:", bar_set_background_image),
            ("shadowImage", bar_shadow_image),
            ("setShadowImage:", bar_set_shadow_image),
            ("layoutSubviews", bar_layout_subviews),
            ("_appemulonBack:", nav_bar_back),
            ("dealloc", bar_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIToolbar",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("items", bar_items),
            ("setItems:", bar_set_items),
            ("setItems:animated:", bar_set_items_animated),
            ("barStyle", bar_style),
            ("setBarStyle:", bar_set_style),
            ("tintColor", bar_tint),
            ("setTintColor:", bar_set_tint),
            ("barTintColor", bar_bar_tint),
            ("setBarTintColor:", bar_set_bar_tint),
            ("isTranslucent", bar_translucent),
            ("setTranslucent:", bar_set_translucent),
            ("drawRect:", toolbar_draw),
            ("layoutSubviews", bar_layout_subviews),
            ("dealloc", bar_dealloc),
        ],
    },
    ClassTemplate {
        name: "UITabBar",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("items", bar_items),
            ("setItems:", bar_set_items),
            ("setItems:animated:", bar_set_items_animated),
            ("selectedItem", tab_bar_selected),
            ("setSelectedItem:", tab_bar_set_selected),
            ("barTintColor", bar_bar_tint),
            ("setBarTintColor:", bar_set_bar_tint),
            ("delegate", bar_delegate),
            ("setDelegate:", bar_set_delegate),
            ("selectionIndicatorImage", tab_bar_selection_indicator),
            ("setSelectionIndicatorImage:", tab_bar_set_selection_indicator),
            ("backgroundImage", tab_bar_background),
            ("setBackgroundImage:", tab_bar_set_background),
            ("drawRect:", tab_bar_draw),
            ("layoutSubviews", bar_layout_subviews),
            ("_appemulonSelectTab:", tab_bar_select),
            ("dealloc", bar_dealloc),
        ],
    },
    ClassTemplate {
        name: "UINavigationController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("initWithRootViewController:", nav_init_with_root),
            ("initWithCoder:", nav_init_with_coder),
            ("initWithNibName:bundle:", nav_init_with_nib),
            ("initWithNavigationBarClass:toolbarClass:", nav_init_with_bar_classes),
            ("loadView", nav_load_view),
            ("pushViewController:animated:", nav_push),
            ("popViewControllerAnimated:", nav_pop),
            ("interactivePopGestureRecognizer", nav_interactive_pop),
            ("_handleInteractivePopGesture:", nav_handle_interactive_pop),
            ("popToRootViewControllerAnimated:", nav_pop_to_root),
            ("popToViewController:animated:", nav_pop_to),
            ("viewControllers", nav_view_controllers),
            ("setViewControllers:", nav_set_vcs),
            ("setViewControllers:animated:", nav_set_vcs_animated),
            ("topViewController", nav_top),
            ("visibleViewController", nav_visible),
            ("navigationBar", nav_bar_getter),
            ("toolbar", nav_toolbar_getter),
            ("isNavigationBarHidden", nav_bar_hidden),
            ("setNavigationBarHidden:", nav_set_bar_hidden),
            ("setNavigationBarHidden:animated:", nav_set_bar_hidden_animated),
            ("isToolbarHidden", nav_toolbar_hidden),
            ("setToolbarHidden:", nav_set_toolbar_hidden),
            ("setToolbarHidden:animated:", nav_set_toolbar_hidden_animated),
            ("delegate", nav_delegate),
            ("setDelegate:", nav_set_delegate),
            ("shouldAutorotateToInterfaceOrientation:", nav_should_autorotate),
            ("viewWillAppear:", nav_appearance),
            ("viewDidAppear:", nav_appearance),
            ("viewWillDisappear:", nav_appearance),
            ("viewDidDisappear:", nav_appearance),
            ("viewWillLayoutSubviews", nav_view_will_layout),
            ("dealloc", nav_dealloc),
        ],
    },
    ClassTemplate {
        name: "UITabBarController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("loadView", tab_load_view),
            ("viewControllers", tab_vcs),
            ("setViewControllers:", tab_set_vcs),
            ("setViewControllers:animated:", tab_set_vcs_animated),
            ("selectedIndex", tab_selected_index),
            ("setSelectedIndex:", tab_set_selected_index),
            ("selectedViewController", tab_selected_vc),
            ("setSelectedViewController:", tab_set_selected_vc),
            ("tabBar", tab_bar_getter),
            ("moreNavigationController", tab_more_navigation),
            ("customizableViewControllers", tab_customizable),
            ("setCustomizableViewControllers:", tab_set_customizable),
            ("delegate", tab_delegate),
            ("setDelegate:", tab_set_delegate),
            ("shouldAutorotateToInterfaceOrientation:", tab_should_autorotate),
            ("dealloc", tab_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;
    use crate::uikit::geometry::Point;
    use crate::uikit::gesture;

    #[test]
    fn interactive_pop_recognizer_pops_after_a_long_edge_swipe() {
        let mut b = Bench::new();
        let root = b.class_msg("UIViewController", "new", &[]);
        let nav_vc = b.class_msg("UINavigationController", "alloc", &[]);
        let nav_vc = b.msg(nav_vc, "initWithRootViewController:", &[root]);
        let g = b.msg(nav_vc, "interactivePopGestureRecognizer", &[]);
        assert!(objc::is_kind_of(&b.m, g, "UIScreenEdgePanGestureRecognizer"));
        assert_eq!(b.msg(g, "edges", &[]), 2);
        assert_eq!(b.msg(nav_vc, "interactivePopGestureRecognizer", &[]), g);
        let v = b.msg(nav_vc, "view", &[]);
        assert_eq!(b.msg(g, "view", &[]), v);
        gesture::transition(&mut b.m, g, gesture::BEGAN);
        assert_eq!(b.msg(g, "state", &[]) as i32, gesture::FAILED);
        b.msg(g, "setState:", &[0]);
        let second = b.class_msg("UIViewController", "new", &[]);
        b.msg(nav_vc, "pushViewController:animated:", &[second, 0]);
        b.msg(g, "setTranslation:inView:", &[40f32.to_bits(), 0, v]);
        gesture::transition(&mut b.m, g, gesture::ENDED);
        assert_eq!(nav(&mut b.m, nav_vc).stack.len(), 2);
        b.msg(g, "setState:", &[0]);
        b.msg(g, "setTranslation:inView:", &[200f32.to_bits(), 0, v]);
        gesture::transition(&mut b.m, g, gesture::ENDED);
        assert_eq!(nav(&mut b.m, nav_vc).stack, vec![root]);
    }

    #[test]
    fn the_selection_indicator_backs_only_the_selected_tab() {
        let mut b = Bench::new();
        let tab_bar = b.class_msg("UITabBar", "alloc", &[]);
        let tab_bar = b.msg(tab_bar, "initWithFrame:", &rect(Rect::new(0.0, 0.0, 320.0, 49.0)));
        let items: Vec<Id> = (0..2).map(|_| b.class_msg("UITabBarItem", "new", &[])).collect();
        let list = crate::foundation::array::new_array_autoreleased(&mut b.m, &items);
        b.msg(tab_bar, "setItems:", &[list]);
        b.msg(tab_bar, "setSelectedItem:", &[items[1]]);
        let d = crate::uikit::png::Decoded { width: 2, height: 2, rgba: vec![255; 16], has_alpha: true, gray: false };
        let cg = crate::frameworks::cg::new_image(&mut b.m, d);
        let img = b.class_msg("UIImage", "imageWithCGImage:", &[cg]);
        b.msg(tab_bar, "setSelectionIndicatorImage:", &[img]);
        assert_eq!(b.msg(tab_bar, "selectionIndicatorImage", &[]), img);
        let buttons = bar(&mut b.m, tab_bar).controls.clone();
        assert_eq!(buttons.len(), 2);
        assert_eq!(b.msg(buttons[0], "currentBackgroundImage", &[]), NIL);
        assert_eq!(b.msg(buttons[1], "currentBackgroundImage", &[]), img);
    }

    #[test]
    fn edge_pans_only_start_near_their_edges() {
        let b = Bench::new();
        assert!(gesture::starts_at_edge(&b.m, 2, Point { x: 5.0, y: 200.0 }));
        assert!(!gesture::starts_at_edge(&b.m, 2, Point { x: 60.0, y: 200.0 }));
        assert!(gesture::starts_at_edge(&b.m, 8, Point { x: super::super::screen_bounds().w - 10.0, y: 200.0 }));
        assert!(!gesture::starts_at_edge(&b.m, 0, Point { x: 0.0, y: 0.0 }));
    }
}

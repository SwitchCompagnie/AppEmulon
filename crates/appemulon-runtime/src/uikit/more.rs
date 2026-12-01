use super::image::UIImageData;
use crate::objc::{self, alloc_object, autorelease, msg, CategoryTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Accessibility {
    label: Id,
    hint: Id,
    value: Id,
    element: Option<bool>,
    traits: u64,
    language: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct StatusBar {
    style: u32,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct IndicatorInsets([f32; 4]);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ControllerExtras {
    toolbar_items: Id,
    popover_size: Option<(f32, f32)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Baseline(u32);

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

fn acc(m: &mut Machine, this: Id) -> &mut Accessibility {
    super::ext::<Accessibility>(m, this)
}

fn set_acc_obj(m: &mut Machine, this: Id, v: Id, pick: fn(&mut Accessibility) -> &mut Id) {
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(pick(acc(m, this)), v);
    objc::release(m, old);
}

fn set_acc_language(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.language);
}

fn acc_language(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.language).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_label(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.label);
}

fn acc_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.label).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_hint(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.hint);
}

fn acc_hint(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.hint).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_value(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    set_acc_obj(m, this, v, |a| &mut a.value);
}

fn acc_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.value).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_acc_element(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    acc(m, this).element = Some(v);
}

fn acc_element(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let explicit = super::ext_get::<Accessibility>(m, this).and_then(|a| a.element);
    let r = explicit.unwrap_or_else(|| objc::is_kind_of(m, this, "UIControl") || objc::is_kind_of(m, this, "UILabel"));
    m.ret_bool(r);
}

fn set_acc_traits(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u64) = m.args();
    acc(m, this).traits = v;
}

fn acc_traits(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Accessibility>(m, this).map(|a| a.traits).unwrap_or(0);
    m.ret_u64(r);
}

pub fn view_forget(m: &mut Machine, v: Id) {
    if let Some(a) = super::ext_take::<Accessibility>(m, v) {
        objc::release(m, a.label);
        objc::release(m, a.hint);
        objc::release(m, a.value);
    }
}

pub fn controller_forget(m: &mut Machine, vc: Id) {
    if let Some(c) = super::ext_take::<ControllerExtras>(m, vc) {
        objc::release(m, c.toolbar_items);
    }
}

fn font_label_size(m: &mut Machine) {
    m.ret_f32(17.0);
}

fn font_button_size(m: &mut Machine) {
    m.ret_f32(18.0);
}

fn font_small_size(m: &mut Machine) {
    m.ret_f32(12.0);
}

fn font_system_size(m: &mut Machine) {
    m.ret_f32(14.0);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Oriented {
    pub original: Id,
    pub orientation: u32,
}

fn oriented_cg(m: &mut Machine, cg: Id, orientation: u32) -> Id {
    if orientation > 7 {
        m.crash(&format!("UIImage with invalid UIImageOrientation {orientation}"));
    }
    if orientation == 0 {
        return objc::retain(m, cg);
    }
    let Some(src) = crate::frameworks::cg::image_of(m, cg) else {
        m.crash("UIImage orientation applied to an invalid CGImage");
    };
    let (w, h) = (src.width as usize, src.height as usize);
    let (has_alpha, gray) = (src.has_alpha, src.gray);
    let rgba = src.rgba.clone();
    let base = orientation & 3;
    let mirrored = orientation >= 4;
    let (ow, oh) = if base >= 2 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; ow * oh * 4];
    for dy in 0..oh {
        for dx in 0..ow {
            let ex = if mirrored { ow - 1 - dx } else { dx };
            let (sx, sy) = match base {
                0 => (ex, dy),
                1 => (w - 1 - ex, h - 1 - dy),
                2 => (w - 1 - dy, ex),
                _ => (dy, h - 1 - ex),
            };
            let s = (sy * w + sx) * 4;
            let d = (dy * ow + dx) * 4;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    crate::frameworks::cg::new_image(m, super::png::Decoded { width: ow as u32, height: oh as u32, rgba: out, has_alpha, gray })
}

fn attach_orientation(m: &mut Machine, img: Id, original: Id, orientation: u32) {
    if orientation != 0 {
        let original = objc::retain(m, original);
        *super::ext::<Option<Oriented>>(m, img) = Some(Oriented { original, orientation });
    }
}

pub fn orientation_of(m: &Machine, img: Id) -> Option<(Id, u32)> {
    super::ext_get::<Option<Oriented>>(m, img).and_then(|o| o.as_ref().map(|o| (o.original, o.orientation)))
}

pub fn forget_orientation(m: &mut Machine, img: Id) {
    if let Some(Some(o)) = super::ext_take::<Option<Oriented>>(m, img) {
        objc::release(m, o.original);
    }
}

fn image_with_cg_scale(m: &mut Machine) {
    let (cls, _sel, cg, scale, orientation): (Class, Sel, Id, f32, u32) = m.args();
    if cg == NIL {
        m.ret_u32(NIL);
        return;
    }
    let shown = oriented_cg(m, cg, orientation);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, UIImageData { cg: shown, scale: if scale > 0.0 { scale } else { 1.0 } });
    attach_orientation(m, o, cg, orientation);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_cg(m: &mut Machine) {
    let (this, _sel, cg): (Id, Sel, Id) = m.args();
    if cg == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    let cg = objc::retain(m, cg);
    m.objc.set_host(this, UIImageData { cg, scale: 1.0 });
    m.ret_u32(this);
}

fn init_with_cg_scale(m: &mut Machine) {
    let (this, _sel, cg, scale, orientation): (Id, Sel, Id, f32, u32) = m.args();
    if cg == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    let shown = oriented_cg(m, cg, orientation);
    m.objc.set_host(this, UIImageData { cg: shown, scale: if scale > 0.0 { scale } else { 1.0 } });
    attach_orientation(m, this, cg, orientation);
    m.ret_u32(this);
}

fn image_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = orientation_of(m, this).map(|o| o.1).unwrap_or(0);
    m.ret_u32(r);
}

fn status_bar_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<StatusBar>(m, this).map(|s| s.style).unwrap_or(0);
    m.ret_u32(r);
}

fn set_status_bar_style(m: &mut Machine) {
    let (this, _sel, style): (Id, Sel, u32) = m.args();
    super::ext::<StatusBar>(m, this).style = style;
}

fn set_status_bar_style_animated(m: &mut Machine) {
    let (this, _sel, style, _animated): (Id, Sel, u32, bool) = m.args();
    super::ext::<StatusBar>(m, this).style = style;
}

fn set_indicator_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<IndicatorInsets>(m, this).0 = [t, l, b, r];
}

fn indicator_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = super::ext_get::<IndicatorInsets>(m, this).copied().unwrap_or_default().0;
    for (i, f) in v.iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, *f);
    }
}

fn set_toolbar_items_inner(m: &mut Machine, this: Id, items: Id) {
    let items = if items == NIL { NIL } else { msg(m, items, "copy", &[]) };
    let old = std::mem::replace(&mut super::ext::<ControllerExtras>(m, this).toolbar_items, items);
    objc::release(m, old);
    let nav = msg(m, this, "navigationController", &[]);
    if nav != NIL && objc::responds_to(m, nav, "topViewController") && msg(m, nav, "topViewController", &[]) == this {
        let bar = if objc::responds_to(m, nav, "toolbar") { msg(m, nav, "toolbar", &[]) } else { NIL };
        if bar != NIL && objc::responds_to(m, bar, "setItems:animated:") {
            msg(m, bar, "setItems:animated:", &[items, 0]);
        }
    }
}

fn set_toolbar_items(m: &mut Machine) {
    let (this, _sel, items): (Id, Sel, Id) = m.args();
    set_toolbar_items_inner(m, this, items);
}

fn set_toolbar_items_animated(m: &mut Machine) {
    let (this, _sel, items, _animated): (Id, Sel, Id, bool) = m.args();
    set_toolbar_items_inner(m, this, items);
}

fn toolbar_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ControllerExtras>(m, this).map(|c| c.toolbar_items).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_popover_size(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    super::ext::<ControllerExtras>(m, this).popover_size = Some((w, h));
}

fn popover_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = super::ext_get::<ControllerExtras>(m, this).and_then(|c| c.popover_size).unwrap_or((320.0, 1100.0));
    m.mem_mut().write_f32(dest, w);
    m.mem_mut().write_f32(dest + 4, h);
}

fn set_baseline(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    super::ext::<Baseline>(m, this).0 = v;
}

fn baseline(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Baseline>(m, this).map(|b| b.0).unwrap_or(0);
    m.ret_u32(r);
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
    CategoryTemplate {
        class: "NSObject",
        class_methods: &[],
        instance_methods: &[
            ("setAccessibilityLanguage:", set_acc_language),
            ("accessibilityLanguage", acc_language),
            ("setAccessibilityLabel:", set_acc_label),
            ("accessibilityLabel", acc_label),
            ("setAccessibilityHint:", set_acc_hint),
            ("accessibilityHint", acc_hint),
            ("setAccessibilityValue:", set_acc_value),
            ("accessibilityValue", acc_value),
            ("setIsAccessibilityElement:", set_acc_element),
            ("isAccessibilityElement", acc_element),
            ("setAccessibilityTraits:", set_acc_traits),
            ("accessibilityTraits", acc_traits),
        ],
    },
    CategoryTemplate {
        class: "UIFont",
        class_methods: &[("labelFontSize", font_label_size), ("buttonFontSize", font_button_size), ("smallSystemFontSize", font_small_size), ("systemFontSize", font_system_size)],
        instance_methods: &[],
    },
    CategoryTemplate {
        class: "UIImage",
        class_methods: &[("imageWithCGImage:scale:orientation:", image_with_cg_scale)],
        instance_methods: &[("initWithCGImage:", init_with_cg), ("initWithCGImage:scale:orientation:", init_with_cg_scale), ("imageOrientation", image_orientation)],
    },
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[("statusBarStyle", status_bar_style), ("setStatusBarStyle:", set_status_bar_style), ("setStatusBarStyle:animated:", set_status_bar_style_animated)],
    },
    CategoryTemplate {
        class: "UIScrollView",
        class_methods: &[],
        instance_methods: &[("setScrollIndicatorInsets:", set_indicator_insets), ("scrollIndicatorInsets", indicator_insets)],
    },
    CategoryTemplate {
        class: "UIViewController",
        class_methods: &[],
        instance_methods: &[
            ("setToolbarItems:", set_toolbar_items),
            ("setToolbarItems:animated:", set_toolbar_items_animated),
            ("toolbarItems", toolbar_items),
            ("setContentSizeForViewInPopover:", set_popover_size),
            ("contentSizeForViewInPopover", popover_size),
        ],
    },
    CategoryTemplate { class: "UILabel", class_methods: &[], instance_methods: &[("setBaselineAdjustment:", set_baseline), ("baselineAdjustment", baseline)] },
];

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

pub const CLASSES: &[crate::objc::ClassTemplate] = &[crate::objc::ClassTemplate {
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
}];

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct ButtonLayout {
    pub insets: [f32; 4],
    pub halign: i32,
    pub valign: i32,
    pub shadow_colors: Vec<(u32, Id)>,
}

pub fn button_layout(m: &Machine, b: Id) -> ButtonLayout {
    super::ext_get::<ButtonLayout>(m, b).cloned().unwrap_or_default()
}

fn set_content_insets(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    super::ext::<ButtonLayout>(m, this).insets = [t, l, b, r];
}

fn content_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = button_layout(m, this).insets;
    for (i, f) in v.iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, *f);
    }
}

fn set_halign(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    super::ext::<ButtonLayout>(m, this).halign = v;
}

fn halign(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = button_layout(m, this).halign;
    m.ret_i32(r);
}

fn set_valign(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    super::ext::<ButtonLayout>(m, this).valign = v;
}

fn valign(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = button_layout(m, this).valign;
    m.ret_i32(r);
}

fn set_title_shadow_color(m: &mut Machine) {
    let (this, _sel, color, state): (Id, Sel, Id, u32) = m.args();
    let c = objc::retain(m, color);
    let list = &mut super::ext::<ButtonLayout>(m, this).shadow_colors;
    let old = match list.iter_mut().find(|(s, _)| *s == state) {
        Some(e) => Some(std::mem::replace(&mut e.1, c)),
        None => {
            list.push((state, c));
            None
        }
    };
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn title_shadow_color(m: &mut Machine) {
    let (this, _sel, state): (Id, Sel, u32) = m.args();
    let l = button_layout(m, this).shadow_colors;
    let r = l.iter().find(|(s, v)| *s == state && *v != NIL).or_else(|| l.iter().find(|(s, v)| *s == 0 && *v != NIL)).map(|x| x.1).unwrap_or(NIL);
    m.ret_u32(r);
}

pub fn button_forget(m: &mut Machine, b: Id) {
    if let Some(l) = super::ext_take::<ButtonLayout>(m, b) {
        for (_, c) in l.shadow_colors {
            objc::release(m, c);
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ShakeToEdit(Option<bool>);

fn supports_shake(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ShakeToEdit>(m, this).and_then(|s| s.0).unwrap_or(true);
    m.ret_bool(r);
}

fn set_supports_shake(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    super::ext::<ShakeToEdit>(m, this).0 = Some(v);
}

fn unregister_remote(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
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

fn is_key_window(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.fw.uikit.key_window == this;
    m.ret_bool(r);
}

fn set_screen(m: &mut Machine) {
    let (_this, _sel, screen): (Id, Sel, Id) = m.args();
    let cls = objc::class_named(m, "UIScreen");
    let main = msg(m, cls, "mainScreen", &[]);
    if screen != main {
        m.crash("-[UIWindow setScreen:] with a screen other than the main screen (external displays) is not implemented yet");
    }
}

fn control_send_action(m: &mut Machine) {
    let (this, _sel, action, target, event): (Id, Sel, Sel, Id, Id) = m.args();
    let app = m.fw.uikit.application;
    let s = objc::sel(m, "sendAction:to:from:forEvent:");
    objc::msg_send(m, app, s, &[action, target, this, event]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct LineBreak(i32);

fn set_line_break(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    super::ext::<LineBreak>(m, this).0 = v;
}

fn line_break(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<LineBreak>(m, this).map(|l| l.0).unwrap_or(4);
    m.ret_i32(r);
}

pub const CATEGORIES2: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIButton",
        class_methods: &[],
        instance_methods: &[
            ("setContentEdgeInsets:", set_content_insets),
            ("contentEdgeInsets", content_insets),
            ("setTitleShadowColor:forState:", set_title_shadow_color),
            ("titleShadowColorForState:", title_shadow_color),
        ],
    },
    CategoryTemplate {
        class: "UIControl",
        class_methods: &[],
        instance_methods: &[
            ("setContentHorizontalAlignment:", set_halign),
            ("contentHorizontalAlignment", halign),
            ("setContentVerticalAlignment:", set_valign),
            ("contentVerticalAlignment", valign),
            ("sendAction:to:forEvent:", control_send_action),
        ],
    },
    CategoryTemplate {
        class: "UIApplication",
        class_methods: &[],
        instance_methods: &[("applicationSupportsShakeToEdit", supports_shake), ("setApplicationSupportsShakeToEdit:", set_supports_shake), ("unregisterForRemoteNotifications", unregister_remote)],
    },
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: &[("convertRect:fromView:", convert_rect_from)] },
    CategoryTemplate { class: "UIWindow", class_methods: &[], instance_methods: &[("isKeyWindow", is_key_window), ("setScreen:", set_screen)] },
    CategoryTemplate { class: "UILabel", class_methods: &[], instance_methods: &[("setLineBreakMode:", set_line_break), ("lineBreakMode", line_break)] },
];

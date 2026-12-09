use super::geometry::Rect;
use appemulon_cpu::GuestPtr;
use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::msg_send;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;
use super::color::ColorData;
use super::font::FontData;
use super::color::color_of;
use super::font::make_font;
use super::color::new_color;
use crate::objc::CategoryTemplate;

macro_rules! label_obj_prop {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = label(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if $copy { objc::msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut label(m, this).$field, v);
            objc::release(m, old);
            super::view::set_needs_display(m, this);
        }
    };
}

pub fn font_metrics(m: &Machine, font: Id) -> (f32, bool) {
    m.objc.host::<FontData>(font).map(|f| (f.size, f.bold)).unwrap_or((12.0, false))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct LabelData {
    pub text: Id,
    pub font: Id,
    pub color: Id,
    pub alignment: i32,
    pub lines: i32,
    pub highlighted: bool,
    pub highlighted_color: Id,
    pub shadow_color: Id,
    pub shadow_offset: (f32, f32),
    pub adjusts: bool,
    pub min_font: f32,
    #[serde(default)]
    pub attributed: Id,
}

pub(crate) fn label(m: &mut Machine, this: Id) -> &mut LabelData {
    if !m.fw.uikit.label_data.contains_key(&this) {
        m.fw.uikit.label_data.insert(this, LabelData { text: NIL, font: NIL, color: NIL, alignment: 0, lines: 1, highlighted: false, highlighted_color: NIL, shadow_color: NIL, shadow_offset: (0.0, -1.0), adjusts: false, min_font: 0.0, attributed: NIL });
    }
    m.fw.uikit.label_data.get_mut(&this).expect("label")
}

label_obj_prop!(label_text, label_set_text, text, true);

label_obj_prop!(label_font, label_set_font, font, false);

fn label_set_color(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut label(m, this).color, v);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn label_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if label(m, this).color == NIL {
        let black = new_color(m, ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 });
        label(m, this).color = black;
    }
    let r = label(m, this).color;
    m.ret_u32(r);
}

fn label_attributed_text(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let a = label(m, this).attributed;
    let r = if a != NIL {
        a
    } else {
        let text = label(m, this).text;
        if text == NIL {
            NIL
        } else {
            let cls = objc::class_named(m, "NSAttributedString");
            let o = objc::msg(m, cls, "alloc", &[]);
            let o = objc::msg(m, o, "initWithString:", &[text]);
            objc::autorelease(m, o)
        }
    };
    m.ret_u32(r);
}

fn label_set_attributed_text(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let copy = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
    let text = if copy == NIL { NIL } else {
        let s = objc::msg(m, copy, "string", &[]);
        objc::msg(m, s, "copy", &[])
    };
    let attrs = if copy != NIL && objc::msg(m, copy, "length", &[]) > 0 { objc::msg(m, copy, "attributesAtIndex:effectiveRange:", &[0, 0]) } else { NIL };
    let font = if attrs == NIL { NIL } else { crate::foundation::dictionary::get_str(m, attrs, "NSFont") };
    let color = if attrs == NIL { NIL } else { crate::foundation::dictionary::get_str(m, attrs, "NSColor") };
    let para = if attrs == NIL { NIL } else { crate::foundation::dictionary::get_str(m, attrs, "NSParagraphStyle") };
    let align = if para == NIL { None } else { Some(objc::msg(m, para, "alignment", &[]) as i32) };
    let font = objc::retain(m, font);
    let color = objc::retain(m, color);
    let d = label(m, this);
    let old_attr = std::mem::replace(&mut d.attributed, copy);
    let old_text = std::mem::replace(&mut d.text, text);
    let old_font = if font != NIL { std::mem::replace(&mut d.font, font) } else { NIL };
    let old_color = if color != NIL { std::mem::replace(&mut d.color, color) } else { NIL };
    if let Some(a) = align {
        d.alignment = a;
    }
    crate::foundation::util::release_all(m, &[old_attr, old_text, old_font, old_color]);
    super::view::set_needs_display(m, this);
}

fn label_set_alignment(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    label(m, this).alignment = v;
    super::view::set_needs_display(m, this);
}

fn label_set_lines(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    label(m, this).lines = v;
    super::view::set_needs_display(m, this);
}

fn label_set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    label(m, this).highlighted = v;
    super::view::set_needs_display(m, this);
}

fn label_is_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).highlighted;
    m.ret_bool(r);
}

fn label_set_highlighted_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut label(m, this).highlighted_color, c);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn label_highlighted_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).highlighted_color;
    m.ret_u32(r);
}

fn label_set_shadow_color(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut label(m, this).shadow_color, c);
    objc::release(m, old);
    super::view::set_needs_display(m, this);
}

fn label_shadow_color(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).shadow_color;
    m.ret_u32(r);
}

fn label_shadow_offset_getter(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = label(m, this).shadow_offset;
    m.mem_mut().write_f32(dest, w);
    m.mem_mut().write_f32(dest + 4, h);
}

fn label_set_shadow_offset(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    label(m, this).shadow_offset = (w, h);
    super::view::set_needs_display(m, this);
}

fn label_alignment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).alignment;
    m.ret_i32(r);
}

fn label_lines(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).lines;
    m.ret_i32(r);
}

pub fn set_label_fields(m: &mut Machine, this: Id, text: Id, font: Id, color: Id, align: i32, lines: i32) {
    let d = label(m, this);
    let old = [d.text, d.font, d.color];
    d.text = text;
    d.font = font;
    d.color = color;
    d.alignment = align;
    d.lines = lines;
    crate::foundation::util::release_all(m, &old);
    super::view::set_needs_display(m, this);
}

fn label_init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let s = objc::sel(m, "initWithFrame:");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, s, f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]).0;
    if r != NIL {
        label(m, r);
        let white = new_color(m, ColorData { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        if let Some(d) = m.objc.host_mut::<super::view::ViewData>(r) {
            d.background = white;
            d.content_mode = 3;
            d.interaction = false;
        }
    }
    m.ret_u32(r);
}

fn label_draw_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let s = objc::sel(m, "drawTextInRect:");
    msg_send(m, this, s, &[r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()]);
}

fn label_draw_text_in_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    let ctx = m.fw.uikit.graphics_stack.last().copied().unwrap_or(NIL);
    let (text, font, color, align, lines, hl, hl_color, shadow, shadow_off) = {
        let d = label(m, this);
        (d.text, d.font, d.color, d.alignment, d.lines, d.highlighted, d.highlighted_color, d.shadow_color, d.shadow_offset)
    };
    if ctx == NIL || text == NIL {
        return;
    }
    let s = to_rust(m, text);
    let font = fitted_font(m, this, &s, font, r.w);
    if shadow != NIL {
        let sc = color_of(m, shadow);
        crate::frameworks::cg::set_fill_rgba(m, ctx, [sc.r, sc.g, sc.b, sc.a]);
        let sr = Rect::new(r.x + shadow_off.0, r.y + shadow_off.1, r.w, r.h);
        super::strings::draw_text_block(m, ctx, &s, font, sr, align, lines, true);
    }
    let color = if hl && hl_color != NIL { hl_color } else { color };
    let c = if color == NIL { ColorData { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } } else { color_of(m, color) };
    crate::frameworks::cg::set_fill_rgba(m, ctx, [c.r, c.g, c.b, c.a]);
    super::strings::draw_text_block(m, ctx, &s, font, r, align, lines, true);
}

fn label_size_that_fits(m: &mut Machine) {
    let (dest, (this, _sel, _s)): (GuestPtr, (Id, Sel, super::geometry::Size)) = m.args_stret();
    let (text, font) = {
        let d = label(m, this);
        (d.text, d.font)
    };
    let s = if text == NIL { String::new() } else { to_rust(m, text) };
    let mut r = super::strings::text_size(m, &s, font);
    r.w = r.w.ceil();
    r.h = r.h.ceil();
    m.ret_struct(dest, r);
}

fn label_text_rect(m: &mut Machine) {
    let (dest, (this, _sel, bounds, lines)): (GuestPtr, (Id, Sel, Rect, i32)) = m.args_stret();
    let (text, font) = {
        let d = label(m, this);
        (d.text, d.font)
    };
    let s = if text == NIL { String::new() } else { to_rust(m, text) };
    let one = super::strings::text_size(m, "M", font).h.max(1.0);
    let max_h = if lines > 0 { (one * lines as f32).min(bounds.h) } else { bounds.h };
    let size = super::strings::measure_text_block(m, &s, font, bounds.w, max_h);
    let r = Rect::new(bounds.x, bounds.y, size.w.ceil().min(bounds.w), size.h.ceil().min(max_h));
    m.ret_struct(dest, r);
}

fn label_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.uikit.label_data.remove(&this) {
        crate::foundation::util::release_all(m, &[d.text, d.font, d.color, d.highlighted_color, d.shadow_color, d.attributed]);
    }
    let s = objc::sel(m, "dealloc");
    let view_cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(view_cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]);
}

fn label_adjusts(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).adjusts;
    m.ret_bool(r);
}

fn label_set_adjusts(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    label(m, this).adjusts = v;
    super::view::set_needs_display(m, this);
}

fn label_min_font(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = label(m, this).min_font;
    m.ret_f32(r);
}

fn label_set_min_font(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    label(m, this).min_font = v;
    super::view::set_needs_display(m, this);
}

fn fitted_font(m: &mut Machine, this: Id, text: &str, font: Id, width: f32) -> Id {
    let (adjusts, min_font, lines) = {
        let d = label(m, this);
        (d.adjusts, d.min_font, d.lines)
    };
    if !adjusts || lines != 1 || font == NIL {
        return font;
    }
    let w = super::strings::text_size(m, text, font).w;
    if w <= width || w <= 0.0 {
        return font;
    }
    let (size, bold) = font_metrics(m, font);
    let scale = super::ext_get::<MinimumScale>(m, this).map(|s| s.0).unwrap_or(0.0);
    let target = (size * width / w).floor().max(min_font).max(size * scale).min(size);
    let name = m.objc.host::<FontData>(font).map(|f| f.name.clone()).unwrap_or_else(|| "Helvetica".to_string());
    let cls = objc::isa(m, font);
    make_font(m, cls, target, bold, &name)
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UILabel",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[
            ("initWithCoder:", super::nib::label_init_with_coder),
            ("text", label_text),
            ("setText:", label_set_text),
            ("attributedText", label_attributed_text),
            ("setAttributedText:", label_set_attributed_text),
            ("font", label_font),
            ("setFont:", label_set_font),
            ("textColor", label_color),
            ("setTextColor:", label_set_color),
            ("initWithFrame:", label_init_with_frame),
            ("setTextAlignment:", label_set_alignment),
            ("textAlignment", label_alignment),
            ("setNumberOfLines:", label_set_lines),
            ("numberOfLines", label_lines),
            ("drawRect:", label_draw_rect),
            ("drawTextInRect:", label_draw_text_in_rect),
            ("sizeThatFits:", label_size_that_fits),
            ("textRectForBounds:limitedToNumberOfLines:", label_text_rect),
            ("adjustsFontSizeToFitWidth", label_adjusts),
            ("setAdjustsFontSizeToFitWidth:", label_set_adjusts),
            ("minimumFontSize", label_min_font),
            ("setMinimumFontSize:", label_set_min_font),
            ("setShadowColor:", label_set_shadow_color),
            ("shadowColor", label_shadow_color),
            ("setShadowOffset:", label_set_shadow_offset),
            ("shadowOffset", label_shadow_offset_getter),
            ("setHighlighted:", label_set_highlighted),
            ("isHighlighted", label_is_highlighted),
            ("setHighlightedTextColor:", label_set_highlighted_color),
            ("highlightedTextColor", label_highlighted_color),
            ("dealloc", label_dealloc),
        ],
    },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Baseline(u32);

fn set_baseline(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    super::ext::<Baseline>(m, this).0 = v;
}

fn baseline(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<Baseline>(m, this).map(|b| b.0).unwrap_or(0);
    m.ret_u32(r);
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

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UILabel", class_methods: &[], instance_methods: &[("setBaselineAdjustment:", set_baseline), ("baselineAdjustment", baseline)] },
    CategoryTemplate { class: "UILabel", class_methods: &[], instance_methods: &[("setLineBreakMode:", set_line_break), ("lineBreakMode", line_break)] },
    CategoryTemplate {
        class: "UILabel",
        class_methods: &[],
        instance_methods: &[("setMinimumScaleFactor:", label_set_min_scale), ("minimumScaleFactor", label_min_scale)],
    },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MinimumScale(f32);

fn label_set_min_scale(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    super::ext::<MinimumScale>(m, this).0 = v;
    super::view::set_needs_display(m, this);
}

fn label_min_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<MinimumScale>(m, this).map(|s| s.0).unwrap_or(0.0);
    m.ret_f32(r);
}

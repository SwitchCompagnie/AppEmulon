use super::geometry::Size;
use super::view::set_needs_display;
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub const DEFAULT_PADDING: f32 = 5.0;
const DEFAULT_INSET: [f32; 4] = [8.0, 0.0, 8.0, 0.0];

#[derive(serde::Serialize, serde::Deserialize)]
struct ContainerData {
    size: Size,
    padding: Option<f32>,
    max_lines: u32,
    line_break: i32,
    width_tracks: bool,
    height_tracks: bool,
    text_view: Id,
    #[serde(default)]
    layout_manager: Id,
}

fn container(m: &mut Machine, this: Id) -> &mut ContainerData {
    if m.objc.host::<ContainerData>(this).is_none() {
        m.objc.set_host(
            this,
            ContainerData { size: Size::default(), padding: None, max_lines: 0, line_break: 0, width_tracks: false, height_tracks: false, text_view: NIL, layout_manager: NIL },
        );
    }
    m.objc.host_mut::<ContainerData>(this).expect("text container")
}

fn container_changed(m: &mut Machine, this: Id) {
    let (v, lm) = {
        let c = container(m, this);
        (c.text_view, c.layout_manager)
    };
    if lm != NIL {
        super::layout_manager::invalidate(m, lm);
    }
    if v != NIL {
        super::textinput::text_geometry_changed(m, v);
    }
}

pub fn container_frame(m: &mut Machine, c: Id) -> super::layout_manager::Frame {
    let d = container(m, c);
    super::layout_manager::Frame { w: d.size.w, h: d.size.h, padding: d.padding.unwrap_or(DEFAULT_PADDING), max_lines: d.max_lines }
}

pub fn set_container_layout_manager(m: &mut Machine, c: Id, lm: Id) {
    container(m, c).layout_manager = lm;
}

pub fn container_view(m: &Machine, c: Id) -> Id {
    m.objc.host::<ContainerData>(c).map(|d| d.text_view).unwrap_or(NIL)
}

fn container_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    container(m, this);
    m.ret_u32(this);
}

fn container_init_with_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, Size) = m.args();
    container(m, this).size = size;
    m.ret_u32(this);
}

fn container_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = container(m, this).size;
    m.ret_struct(dest, r);
}

fn container_set_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, Size) = m.args();
    container(m, this).size = size;
    container_changed(m, this);
}

fn container_padding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).padding.unwrap_or(DEFAULT_PADDING);
    m.ret_f32(r);
}

fn container_set_padding(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    container(m, this).padding = Some(v);
    container_changed(m, this);
}

fn container_max_lines(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).max_lines;
    m.ret_u32(r);
}

fn container_set_max_lines(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    container(m, this).max_lines = v;
    container_changed(m, this);
}

fn container_line_break(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).line_break;
    m.ret_i32(r);
}

fn container_set_line_break(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    container(m, this).line_break = v;
    container_changed(m, this);
}

fn container_width_tracks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).width_tracks;
    m.ret_bool(r);
}

fn container_set_width_tracks(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    container(m, this).width_tracks = v;
}

fn container_height_tracks(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).height_tracks;
    m.ret_bool(r);
}

fn container_set_height_tracks(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    container(m, this).height_tracks = v;
}

fn container_text_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).text_view;
    m.ret_u32(r);
}

fn container_layout_manager(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = container(m, this).layout_manager;
    m.ret_u32(r);
}

fn container_set_layout_manager(m: &mut Machine) {
    let (this, _sel, lm): (Id, Sel, Id) = m.args();
    container(m, this).layout_manager = lm;
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TextViewKit {
    container: Id,
    inset: Option<[f32; 4]>,
    link_attributes: Id,
    selectable: bool,
    #[serde(default)]
    storage: Id,
}

impl Default for TextViewKit {
    fn default() -> Self {
        TextViewKit { container: NIL, inset: None, link_attributes: NIL, selectable: true, storage: NIL }
    }
}

fn kit(m: &mut Machine, v: Id) -> &mut TextViewKit {
    ext::<TextViewKit>(m, v)
}

pub fn text_insets(m: &Machine, v: Id) -> Option<[f32; 4]> {
    let k = ext_get::<TextViewKit>(m, v)?;
    let padding = if k.container == NIL { None } else { m.objc.host::<ContainerData>(k.container).and_then(|c| c.padding) };
    if k.inset.is_none() && padding.is_none() {
        return None;
    }
    let i = k.inset.unwrap_or(DEFAULT_INSET);
    let p = padding.unwrap_or(DEFAULT_PADDING);
    Some([i[0], i[1] + p, i[2], i[3] + p])
}

fn view_container(m: &mut Machine, v: Id) -> Id {
    if kit(m, v).container == NIL {
        let w = super::view::bounds_of(m, v).w;
        let c = objc::msg_class(m, "NSTextContainer", "alloc", &[]);
        let c = msg(m, c, "init", &[]);
        let d = container(m, c);
        d.size = Size { w, h: 10_000_000.0 };
        d.width_tracks = true;
        d.text_view = v;
        kit(m, v).container = c;
    }
    kit(m, v).container
}

fn text_container(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_container(m, this);
    m.ret_u32(r);
}

fn typing_dict(m: &mut Machine, v: Id) -> Id {
    let (font, color) = super::textinput::font_and_color(m, v);
    let fk = crate::foundation::string::get_or_constant(m, "NSFont");
    let ck = crate::foundation::string::get_or_constant(m, "NSColor");
    crate::foundation::dictionary::new_dict(m, &[(fk, font), (ck, color)])
}

fn storage_of(m: &mut Machine, c: Id) -> Id {
    let lm = container(m, c).layout_manager;
    if lm == NIL {
        NIL
    } else {
        msg(m, lm, "textStorage", &[])
    }
}

fn view_storage(m: &mut Machine, v: Id) -> Id {
    let c = view_container(m, v);
    let existing = storage_of(m, c);
    if existing != NIL {
        return existing;
    }
    let mut lm = container(m, c).layout_manager;
    if lm == NIL {
        lm = objc::msg_class(m, "NSLayoutManager", "alloc", &[]);
        lm = msg(m, lm, "init", &[]);
        msg(m, lm, "addTextContainer:", &[c]);
    } else {
        objc::retain(m, lm);
    }
    let text = super::textinput::text_of(m, v);
    let t = crate::foundation::string::new_autoreleased(m, &text);
    let attrs = typing_dict(m, v);
    let s = objc::msg_class(m, "NSTextStorage", "alloc", &[]);
    let s = msg(m, s, "initWithString:attributes:", &[t, attrs]);
    objc::release(m, attrs);
    msg(m, s, "addLayoutManager:", &[lm]);
    objc::release(m, lm);
    let old = std::mem::replace(&mut kit(m, v).storage, s);
    objc::release(m, old);
    s
}

fn live_storage(m: &mut Machine, v: Id) -> Id {
    let c = ext_get::<TextViewKit>(m, v).map(|k| k.container).unwrap_or(NIL);
    if c == NIL {
        NIL
    } else {
        storage_of(m, c)
    }
}

fn storage_text(m: &mut Machine, s: Id) -> String {
    let t = msg(m, s, "string", &[]);
    if t == NIL {
        String::new()
    } else {
        crate::foundation::string::to_rust(m, t)
    }
}

fn reset_storage(m: &mut Machine, v: Id, s: Id) {
    let text = super::textinput::text_of(m, v);
    let len = msg(m, s, "length", &[]);
    let t = crate::foundation::string::new_autoreleased(m, &text);
    let attrs = typing_dict(m, v);
    msg(m, s, "beginEditing", &[]);
    msg(m, s, "replaceCharactersInRange:withString:", &[0, len, t]);
    msg(m, s, "setAttributes:range:", &[attrs, 0, super::textinput::utf16_len(&text)]);
    msg(m, s, "endEditing", &[]);
    objc::release(m, attrs);
}

pub fn view_text_replaced(m: &mut Machine, v: Id, start: u32, len: u32, with: &str) {
    let s = live_storage(m, v);
    if s == NIL {
        return;
    }
    let total = msg(m, s, "length", &[]);
    if start + len <= total {
        let t = crate::foundation::string::new_autoreleased(m, with);
        let attrs = typing_dict(m, v);
        msg(m, s, "beginEditing", &[]);
        msg(m, s, "replaceCharactersInRange:withString:", &[start, len, t]);
        msg(m, s, "setAttributes:range:", &[attrs, start, super::textinput::utf16_len(with)]);
        msg(m, s, "endEditing", &[]);
        objc::release(m, attrs);
    }
    let text = super::textinput::text_of(m, v);
    if storage_text(m, s) != text {
        reset_storage(m, v, s);
    }
}

pub fn view_text_set(m: &mut Machine, v: Id) {
    let s = live_storage(m, v);
    if s != NIL {
        reset_storage(m, v, s);
    }
}

pub fn view_style_changed(m: &mut Machine, v: Id) {
    let s = live_storage(m, v);
    if s == NIL {
        return;
    }
    let len = msg(m, s, "length", &[]);
    let attrs = typing_dict(m, v);
    msg(m, s, "setAttributes:range:", &[attrs, 0, len]);
    objc::release(m, attrs);
}

fn text_storage(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = view_storage(m, this);
    m.ret_u32(r);
}

fn layout_manager(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    view_storage(m, this);
    let c = view_container(m, this);
    let r = container(m, c).layout_manager;
    m.ret_u32(r);
}

fn init_with_frame_container(m: &mut Machine) {
    let (this, _sel, f, c): (Id, Sel, super::geometry::Rect, Id) = m.args();
    let s = objc::sel(m, "initWithFrame:");
    let cls = objc::class_named(m, "UITextView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, s, f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]).0;
    if r != NIL && c != NIL {
        objc::retain(m, c);
        container(m, c).text_view = r;
        let old = std::mem::replace(&mut kit(m, r).container, c);
        objc::release(m, old);
        let storage = storage_of(m, c);
        if storage != NIL {
            let text = storage_text(m, storage);
            super::textinput::adopt_storage_text(m, r, &text);
        }
    }
    m.ret_u32(r);
}

fn text_container_inset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let v = ext_get::<TextViewKit>(m, this).and_then(|k| k.inset).unwrap_or(DEFAULT_INSET);
    for (i, x) in v.into_iter().enumerate() {
        m.mem_mut().write_f32(dest + 4 * i as u32, x);
    }
}

fn set_text_container_inset(m: &mut Machine) {
    let (this, _sel, t, l, b, r): (Id, Sel, f32, f32, f32, f32) = m.args();
    kit(m, this).inset = Some([t, l, b, r]);
    super::textinput::text_geometry_changed(m, this);
}

fn typing_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = typing_dict(m, this);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

fn link_text_attributes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = kit(m, this).link_attributes;
    m.ret_u32(r);
}

fn set_link_text_attributes(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut kit(m, this).link_attributes, v);
    objc::release(m, old);
    set_needs_display(m, this);
}

fn is_selectable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = kit(m, this).selectable;
    m.ret_bool(r);
}

fn set_selectable(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    kit(m, this).selectable = v;
}

pub fn forget(m: &mut Machine, v: Id) {
    if let Some(k) = ext_take::<TextViewKit>(m, v) {
        if k.container != NIL {
            if let Some(c) = m.objc.host_mut::<ContainerData>(k.container) {
                c.text_view = NIL;
            }
        }
        crate::foundation::util::release_all(m, &[k.container, k.link_attributes, k.storage]);
    }
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSTextContainer",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("init", container_init),
        ("initWithSize:", container_init_with_size),
        ("size", container_size),
        ("setSize:", container_set_size),
        ("lineFragmentPadding", container_padding),
        ("setLineFragmentPadding:", container_set_padding),
        ("maximumNumberOfLines", container_max_lines),
        ("setMaximumNumberOfLines:", container_set_max_lines),
        ("lineBreakMode", container_line_break),
        ("setLineBreakMode:", container_set_line_break),
        ("widthTracksTextView", container_width_tracks),
        ("setWidthTracksTextView:", container_set_width_tracks),
        ("heightTracksTextView", container_height_tracks),
        ("setHeightTracksTextView:", container_set_height_tracks),
        ("textView", container_text_view),
        ("layoutManager", container_layout_manager),
        ("setLayoutManager:", container_set_layout_manager),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UITextView",
    class_methods: &[],
    instance_methods: &[
        ("textContainer", text_container),
        ("textStorage", text_storage),
        ("layoutManager", layout_manager),
        ("initWithFrame:textContainer:", init_with_frame_container),
        ("textContainerInset", text_container_inset),
        ("setTextContainerInset:", set_text_container_inset),
        ("typingAttributes", typing_attributes),
        ("linkTextAttributes", link_text_attributes),
        ("setLinkTextAttributes:", set_link_text_attributes),
        ("isSelectable", is_selectable),
        ("setSelectable:", set_selectable),
    ],
}];

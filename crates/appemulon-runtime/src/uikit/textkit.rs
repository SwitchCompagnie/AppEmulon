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
}

fn container(m: &mut Machine, this: Id) -> &mut ContainerData {
    if m.objc.host::<ContainerData>(this).is_none() {
        m.objc.set_host(
            this,
            ContainerData { size: Size::default(), padding: None, max_lines: 0, line_break: 0, width_tracks: false, height_tracks: false, text_view: NIL },
        );
    }
    m.objc.host_mut::<ContainerData>(this).expect("text container")
}

fn container_changed(m: &mut Machine, this: Id) {
    let v = container(m, this).text_view;
    if v != NIL {
        super::textinput::text_geometry_changed(m, v);
    }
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
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TextViewKit {
    container: Id,
    inset: Option<[f32; 4]>,
    link_attributes: Id,
    selectable: bool,
}

impl Default for TextViewKit {
    fn default() -> Self {
        TextViewKit { container: NIL, inset: None, link_attributes: NIL, selectable: true }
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

fn text_container(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if kit(m, this).container == NIL {
        let w = super::view::bounds_of(m, this).w;
        let c = objc::msg_class(m, "NSTextContainer", "alloc", &[]);
        let c = msg(m, c, "init", &[]);
        let d = container(m, c);
        d.size = Size { w, h: 10_000_000.0 };
        d.width_tracks = true;
        d.text_view = this;
        kit(m, this).container = c;
    }
    let r = kit(m, this).container;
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
    let (font, color) = super::textinput::font_and_color(m, this);
    let fk = crate::foundation::string::get_or_constant(m, "NSFont");
    let ck = crate::foundation::string::get_or_constant(m, "NSColor");
    let d = crate::foundation::dictionary::new_dict(m, &[(fk, font), (ck, color)]);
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
        crate::foundation::util::release_all(m, &[k.container, k.link_attributes]);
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
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UITextView",
    class_methods: &[],
    instance_methods: &[
        ("textContainer", text_container),
        ("textContainerInset", text_container_inset),
        ("setTextContainerInset:", set_text_container_inset),
        ("typingAttributes", typing_attributes),
        ("linkTextAttributes", link_text_attributes),
        ("setLinkTextAttributes:", set_link_text_attributes),
        ("isSelectable", is_selectable),
        ("setSelectable:", set_selectable),
    ],
}];

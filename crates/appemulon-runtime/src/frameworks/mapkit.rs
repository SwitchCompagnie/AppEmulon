use crate::objc::{self, msg, ClassTemplate, Id, Sel, NIL};
use crate::uikit::geometry::{Point, Rect};
use crate::uikit::{ext, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct AnnotationViewData {
    annotation: Id,
    reuse_id: Id,
    image: Id,
    left_accessory: Id,
    right_accessory: Id,
    center_offset: Point,
    callout_offset: Point,
    disabled: bool,
    highlighted: bool,
    selected: bool,
    shows_callout: bool,
    draggable: bool,
    drag_state: u32,
}

fn data(m: &mut Machine, v: Id) -> &mut AnnotationViewData {
    ext::<AnnotationViewData>(m, v)
}

fn super_view(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn init_with_annotation(m: &mut Machine) {
    let (this, _sel, annotation, reuse_id): (Id, Sel, Id, Id) = m.args();
    let r = super_view(m, this, "initWithFrame:", &[0, 0, 0, 0]);
    if r != NIL {
        let annotation = objc::retain(m, annotation);
        let reuse_id = if reuse_id == NIL { NIL } else { msg(m, reuse_id, "copy", &[]) };
        let d = data(m, r);
        d.annotation = annotation;
        d.reuse_id = reuse_id;
        d.disabled = false;
    }
    m.ret_u32(r);
}

fn init_with_frame(m: &mut Machine) {
    let (this, _sel, f): (Id, Sel, Rect) = m.args();
    let r = super_view(m, this, "initWithFrame:", &[f.x.to_bits(), f.y.to_bits(), f.w.to_bits(), f.h.to_bits()]);
    if r != NIL {
        data(m, r);
    }
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<AnnotationViewData>(m, this) {
        crate::foundation::util::release_all(m, &[d.annotation, d.reuse_id, d.image, d.left_accessory, d.right_accessory]);
    }
    super_view(m, this, "dealloc", &[]);
}

fn prepare_for_reuse(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data(m, this);
    d.selected = false;
    d.highlighted = false;
    d.drag_state = 0;
}

fn replace_obj(m: &mut Machine, this: Id, v: Id, field: fn(&mut AnnotationViewData) -> &mut Id) {
    let v = objc::retain(m, v);
    let old = std::mem::replace(field(data(m, this)), v);
    objc::release(m, old);
}

fn annotation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).annotation;
    m.ret_u32(r);
}

fn set_annotation(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    replace_obj(m, this, v, |d| &mut d.annotation);
}

fn reuse_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).reuse_id;
    m.ret_u32(r);
}

fn image(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).image;
    m.ret_u32(r);
}

fn set_image(m: &mut Machine) {
    let (this, _sel, img): (Id, Sel, Id) = m.args();
    replace_obj(m, this, img, |d| &mut d.image);
    let layer = msg(m, this, "layer", &[]);
    let contents = if img == NIL { NIL } else { crate::uikit::image::cg_and_scale(m, img).map(|(cg, _)| cg).unwrap_or(NIL) };
    crate::uikit::view::set_layer_contents(m, layer, contents);
    if img != NIL {
        let (w, h) = crate::uikit::image::point_size_pub(m, img);
        let f = crate::uikit::view::frame_of(m, this);
        let cx = f.x + f.w / 2.0;
        let cy = f.y + f.h / 2.0;
        crate::uikit::view::set_frame(m, this, Rect::new(cx - w / 2.0, cy - h / 2.0, w, h));
    }
}

fn left_accessory(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).left_accessory;
    m.ret_u32(r);
}

fn set_left_accessory(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    replace_obj(m, this, v, |d| &mut d.left_accessory);
}

fn right_accessory(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).right_accessory;
    m.ret_u32(r);
}

fn set_right_accessory(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    replace_obj(m, this, v, |d| &mut d.right_accessory);
}

fn center_offset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = data(m, this).center_offset;
    m.ret_struct(dest, p);
}

fn set_center_offset(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    data(m, this).center_offset = p;
}

fn callout_offset(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let p = data(m, this).callout_offset;
    m.ret_struct(dest, p);
}

fn set_callout_offset(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, Point) = m.args();
    data(m, this).callout_offset = p;
}

fn is_enabled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = !data(m, this).disabled;
    m.ret_bool(r);
}

fn set_enabled(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).disabled = !v;
}

fn is_highlighted(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).highlighted;
    m.ret_bool(r);
}

fn set_highlighted(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).highlighted = v;
}

fn is_selected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).selected;
    m.ret_bool(r);
}

fn set_selected(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    msg(m, this, "setSelected:animated:", &[v as u32, 0]);
}

fn set_selected_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, bool, bool) = m.args();
    data(m, this).selected = v;
}

fn can_show_callout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).shows_callout;
    m.ret_bool(r);
}

fn set_can_show_callout(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).shows_callout = v;
}

fn is_draggable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).draggable;
    m.ret_bool(r);
}

fn set_draggable(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    data(m, this).draggable = v;
}

fn drag_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).drag_state;
    m.ret_u32(r);
}

fn set_drag_state(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    data(m, this).drag_state = v;
}

fn set_drag_state_animated(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, u32, bool) = m.args();
    data(m, this).drag_state = v;
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "MKAnnotationView",
    superclass: Some("UIView"),
    class_methods: &[],
    instance_methods: &[
        ("initWithAnnotation:reuseIdentifier:", init_with_annotation),
        ("initWithFrame:", init_with_frame),
        ("dealloc", dealloc),
        ("prepareForReuse", prepare_for_reuse),
        ("annotation", annotation),
        ("setAnnotation:", set_annotation),
        ("reuseIdentifier", reuse_identifier),
        ("image", image),
        ("setImage:", set_image),
        ("leftCalloutAccessoryView", left_accessory),
        ("setLeftCalloutAccessoryView:", set_left_accessory),
        ("rightCalloutAccessoryView", right_accessory),
        ("setRightCalloutAccessoryView:", set_right_accessory),
        ("centerOffset", center_offset),
        ("setCenterOffset:", set_center_offset),
        ("calloutOffset", callout_offset),
        ("setCalloutOffset:", set_callout_offset),
        ("isEnabled", is_enabled),
        ("setEnabled:", set_enabled),
        ("isHighlighted", is_highlighted),
        ("setHighlighted:", set_highlighted),
        ("isSelected", is_selected),
        ("setSelected:", set_selected),
        ("setSelected:animated:", set_selected_animated),
        ("canShowCallout", can_show_callout),
        ("setCanShowCallout:", set_can_show_callout),
        ("isDraggable", is_draggable),
        ("setDraggable:", set_draggable),
        ("dragState", drag_state),
        ("setDragState:", set_drag_state),
        ("setDragState:animated:", set_drag_state_animated),
    ],
}];

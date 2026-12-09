use super::geometry::{Point, Rect};
use super::view::{add_subview, bounds_of, frame_of, remove_from_superview, set_frame, to_window};
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const MARGIN: f32 = 10.0;
const GAP: f32 = 8.0;
const BORDER: f32 = 8.0;
const ARROW_UP: u32 = 1;
const ARROW_DOWN: u32 = 2;
const ARROW_LEFT: u32 = 4;
const ARROW_RIGHT: u32 = 8;
const ARROW_UNKNOWN: u32 = u32::MAX;

#[derive(serde::Serialize, serde::Deserialize)]
struct PopoverData {
    content: Id,
    delegate: Id,
    size: Option<(f32, f32)>,
    passthrough: Id,
    arrow: u32,
    container: Id,
    catcher: Id,
    #[serde(default)]
    presentation: Id,
}

impl Default for PopoverData {
    fn default() -> Self {
        PopoverData { content: NIL, delegate: NIL, size: None, passthrough: NIL, arrow: ARROW_UNKNOWN, container: NIL, catcher: NIL, presentation: NIL }
    }
}

const ARROW_ANY: u32 = ARROW_UP | ARROW_DOWN | ARROW_LEFT | ARROW_RIGHT;
const STYLE_FULL_SCREEN: i32 = 0;
const STYLE_POPOVER: i32 = 7;
const STYLE_NONE: i32 = -1;

#[derive(serde::Serialize, serde::Deserialize)]
struct PresentationData {
    presented: Id,
    presenting: Id,
    delegate: Id,
    source_view: Id,
    source_rect: Rect,
    bar_item: Id,
    arrows: u32,
    arrow: u32,
    passthrough: Id,
    background: Id,
    popover: Id,
}

impl Default for PresentationData {
    fn default() -> Self {
        PresentationData { presented: NIL, presenting: NIL, delegate: NIL, source_view: NIL, source_rect: Rect::default(), bar_item: NIL, arrows: ARROW_ANY, arrow: ARROW_UNKNOWN, passthrough: NIL, background: NIL, popover: NIL }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PresentationOf(Id);

fn pres(m: &mut Machine, this: Id) -> &mut PresentationData {
    ext::<PresentationData>(m, this)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct CatcherData {
    popover: Id,
}

fn data(m: &mut Machine, this: Id) -> &mut PopoverData {
    ext::<PopoverData>(m, this)
}

fn require_pad(m: &mut Machine, sel: &str) {
    if super::device() != super::Device::IPad {
        objc::raise_exception(m, "NSInvalidArgumentException", &format!("-[UIPopoverController {sel}] called when not running under UIUserInterfaceIdiomPad."));
    }
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    require_pad(m, "init");
    data(m, this);
    m.ret_u32(this);
}

fn init_with_content(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    require_pad(m, "initWithContentViewController:");
    let vc = objc::retain(m, vc);
    data(m, this).content = vc;
    m.ret_u32(this);
}

fn content(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).content;
    m.ret_u32(r);
}

fn replace_content(m: &mut Machine, this: Id, vc: Id) {
    let vc = objc::retain(m, vc);
    let (old, container) = {
        let d = data(m, this);
        (std::mem::replace(&mut d.content, vc), d.container)
    };
    if container != NIL {
        if old != NIL {
            let v = msg(m, old, "view", &[]);
            remove_from_superview(m, v);
        }
        if vc != NIL {
            let (w, h) = content_size(m, this);
            let v = msg(m, vc, "view", &[]);
            set_frame(m, v, Rect::new(BORDER, BORDER, w, h));
            add_subview(m, container, v);
        }
    }
    objc::release(m, old);
}

fn set_content(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    replace_content(m, this, vc);
}

fn set_content_animated(m: &mut Machine) {
    let (this, _sel, vc, _animated): (Id, Sel, Id, bool) = m.args();
    replace_content(m, this, vc);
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

fn content_size(m: &mut Machine, this: Id) -> (f32, f32) {
    let (size, vc) = {
        let d = data(m, this);
        (d.size, d.content)
    };
    if let Some(s) = size {
        return s;
    }
    if vc == NIL {
        return (320.0, 1100.0);
    }
    let tmp = m.heap.alloc(8);
    let s = objc::sel(m, "contentSizeForViewInPopover");
    objc::msg_send_stret(m, tmp, vc, s, &[]);
    let r = (m.mem().read_f32(tmp), m.mem().read_f32(tmp + 4));
    m.heap.free(tmp);
    r
}

fn popover_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = content_size(m, this);
    m.mem_mut().write_f32(dest, w);
    m.mem_mut().write_f32(dest + 4, h);
}

fn resize(m: &mut Machine, this: Id, w: f32, h: f32) {
    data(m, this).size = Some((w, h));
    let (container, vc) = {
        let d = data(m, this);
        (d.container, d.content)
    };
    if container != NIL {
        let f = frame_of(m, container);
        set_frame(m, container, Rect::new(f.x, f.y, w + 2.0 * BORDER, h + 2.0 * BORDER));
        if vc != NIL {
            let v = msg(m, vc, "view", &[]);
            set_frame(m, v, Rect::new(BORDER, BORDER, w, h));
        }
    }
}

fn set_popover_size(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    resize(m, this, w, h);
}

fn set_popover_size_animated(m: &mut Machine) {
    let (this, _sel, w, h, _animated): (Id, Sel, f32, f32, bool) = m.args();
    resize(m, this, w, h);
}

fn is_visible(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).container != NIL;
    m.ret_bool(r);
}

fn arrow_direction(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).arrow;
    m.ret_u32(r);
}

fn passthrough(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).passthrough;
    m.ret_u32(r);
}

fn set_passthrough(m: &mut Machine) {
    let (this, _sel, views): (Id, Sel, Id) = m.args();
    let v = if views == NIL { NIL } else { msg(m, views, "copy", &[]) };
    let old = std::mem::replace(&mut data(m, this).passthrough, v);
    objc::release(m, old);
}

fn place(anchor: Rect, screen: Rect, fw: f32, fh: f32, dirs: u32) -> (f32, f32, u32) {
    let fits = |dir: u32| match dir {
        ARROW_UP => anchor.y + anchor.h + GAP + fh <= screen.h - MARGIN,
        ARROW_DOWN => anchor.y - GAP - fh >= MARGIN,
        ARROW_LEFT => anchor.x + anchor.w + GAP + fw <= screen.w - MARGIN,
        _ => anchor.x - GAP - fw >= MARGIN,
    };
    let order = [ARROW_UP, ARROW_DOWN, ARROW_LEFT, ARROW_RIGHT];
    let allowed: Vec<u32> = order.iter().copied().filter(|d| dirs & d != 0).collect();
    let dir = allowed.iter().copied().find(|d| fits(*d)).or_else(|| allowed.first().copied()).unwrap_or(ARROW_UP);
    let clamp_x = |x: f32| x.clamp(MARGIN, (screen.w - MARGIN - fw).max(MARGIN));
    let clamp_y = |y: f32| y.clamp(MARGIN, (screen.h - MARGIN - fh).max(MARGIN));
    let mid = (anchor.x + anchor.w / 2.0, anchor.y + anchor.h / 2.0);
    let (x, y) = match dir {
        ARROW_UP => (clamp_x(mid.0 - fw / 2.0), clamp_y(anchor.y + anchor.h + GAP)),
        ARROW_DOWN => (clamp_x(mid.0 - fw / 2.0), clamp_y(anchor.y - GAP - fh)),
        ARROW_LEFT => (clamp_x(anchor.x + anchor.w + GAP), clamp_y(mid.1 - fh / 2.0)),
        _ => (clamp_x(anchor.x - GAP - fw), clamp_y(mid.1 - fh / 2.0)),
    };
    (x, y, dir)
}

fn present(m: &mut Machine, this: Id, anchor: Rect, dirs: u32) {
    let window = m.fw.uikit.key_window;
    if window == NIL {
        m.crash("UIPopoverController presented while the app has no key window");
    }
    let vc = data(m, this).content;
    if vc == NIL {
        objc::raise_exception(m, "NSInternalInconsistencyException", "-[UIPopoverController presentPopover...] must not be called without a content view controller.");
    }
    dismiss(m, this, false);
    let screen = bounds_of(m, window);
    let (w, h) = content_size(m, this);
    let (w, h) = (w.min(screen.w - 2.0 * (MARGIN + BORDER)), h.min(screen.h - 2.0 * (MARGIN + BORDER)));
    let (fw, fh) = (w + 2.0 * BORDER, h + 2.0 * BORDER);
    let (x, y, dir) = place(anchor, screen, fw, fh, dirs);
    let catcher = msg_class(m, "_UIPopoverDismissView", "alloc", &[]);
    let catcher = msg(m, catcher, "initWithFrame:", &[screen.x.to_bits(), screen.y.to_bits(), screen.w.to_bits(), screen.h.to_bits()]);
    ext::<CatcherData>(m, catcher).popover = this;
    add_subview(m, window, catcher);
    let container = msg_class(m, "UIView", "alloc", &[]);
    let container = msg(m, container, "initWithFrame:", &[x.to_bits(), y.to_bits(), fw.to_bits(), fh.to_bits()]);
    let color = msg_class(m, "UIColor", "colorWithRed:green:blue:alpha:", &[0.11f32.to_bits(), 0.13f32.to_bits(), 0.18f32.to_bits(), 0.97f32.to_bits()]);
    msg(m, container, "setBackgroundColor:", &[color]);
    let v = msg(m, vc, "view", &[]);
    set_frame(m, v, Rect::new(BORDER, BORDER, w, h));
    msg(m, vc, "viewWillAppear:", &[0]);
    add_subview(m, container, v);
    add_subview(m, window, container);
    msg(m, vc, "viewDidAppear:", &[0]);
    let d = data(m, this);
    d.container = container;
    d.catcher = catcher;
    d.arrow = dir;
}

fn present_from_rect(m: &mut Machine) {
    let (this, _sel, x, y, w, h, view, dirs, _animated): (Id, Sel, f32, f32, f32, f32, Id, u32, bool) = m.args();
    let window = m.fw.uikit.key_window;
    let anchor = if view == NIL || view == window {
        Rect::new(x, y, w, h)
    } else {
        let p = to_window(m, view, Point { x, y });
        Rect::new(p.x, p.y, w, h)
    };
    present(m, this, anchor, dirs);
}

fn present_from_item(m: &mut Machine) {
    let (this, _sel, item, dirs, _animated): (Id, Sel, Id, u32, bool) = m.args();
    let v = ext_get::<super::navigation::BarItemData>(m, item).map(|d| d.custom_view).unwrap_or(NIL);
    if v == NIL {
        m.crash("presenting a UIPopoverController from a UIBarButtonItem without a custom view is not implemented yet");
    }
    let f = frame_of(m, v);
    let sup = super::view::view_data(m, v).map(|d| d.superview).unwrap_or(NIL);
    let p = if sup == NIL { Point { x: f.x, y: f.y } } else { to_window(m, sup, Point { x: f.x, y: f.y }) };
    present(m, this, Rect::new(p.x, p.y, f.w, f.h), dirs);
}

fn dismiss(m: &mut Machine, this: Id, notify: bool) {
    let (container, catcher, vc, delegate) = {
        let d = data(m, this);
        let r = (d.container, d.catcher, d.content, d.delegate);
        d.container = NIL;
        d.catcher = NIL;
        d.arrow = ARROW_UNKNOWN;
        r
    };
    if container == NIL {
        return;
    }
    if vc != NIL {
        msg(m, vc, "viewWillDisappear:", &[0]);
        let v = msg(m, vc, "view", &[]);
        remove_from_superview(m, v);
        msg(m, vc, "viewDidDisappear:", &[0]);
    }
    remove_from_superview(m, container);
    remove_from_superview(m, catcher);
    objc::release(m, container);
    objc::release(m, catcher);
    if notify && delegate != NIL && objc::responds_to(m, delegate, "popoverControllerDidDismissPopover:") {
        msg(m, delegate, "popoverControllerDidDismissPopover:", &[this]);
    }
    let ppc = std::mem::replace(&mut data(m, this).presentation, NIL);
    if ppc != NIL {
        end_presentation(m, ppc, this, notify);
    }
}

fn end_presentation(m: &mut Machine, ppc: Id, popover: Id, notify: bool) {
    let (presented, presenting, delegate) = {
        let d = pres(m, ppc);
        d.popover = NIL;
        d.arrow = ARROW_UNKNOWN;
        (d.presented, d.presenting, d.delegate)
    };
    if presenting != NIL {
        super::controller::links(m, presenting).presented = NIL;
    }
    if presented != NIL {
        super::controller::links(m, presented).presenting = NIL;
    }
    if notify && delegate != NIL && objc::responds_to(m, delegate, "popoverPresentationControllerDidDismissPopover:") {
        msg(m, delegate, "popoverPresentationControllerDidDismissPopover:", &[ppc]);
    }
    objc::release(m, popover);
    objc::release(m, presented);
}

pub fn presentation_controller_of(m: &mut Machine, vc: Id) -> Id {
    let existing = ext_get::<PresentationOf>(m, vc).map(|p| p.0).unwrap_or(NIL);
    if existing != NIL {
        return existing;
    }
    let cls = objc::class_named(m, "UIPopoverPresentationController");
    let ppc = objc::alloc_object(m, cls);
    pres(m, ppc).presented = vc;
    ext::<PresentationOf>(m, vc).0 = ppc;
    ppc
}

pub fn forget_controller(m: &mut Machine, vc: Id) {
    if let Some(p) = ext_take::<PresentationOf>(m, vc) {
        if p.0 != NIL {
            pres(m, p.0).presented = NIL;
            objc::release(m, p.0);
        }
    }
}

fn adaptive_style(m: &mut Machine, ppc: Id) -> i32 {
    if super::device() == super::Device::IPad {
        return STYLE_POPOVER;
    }
    let d = pres(m, ppc).delegate;
    if d != NIL && objc::responds_to(m, d, "adaptivePresentationStyleForPresentationController:traitCollection:") {
        let t = super::traits::current_screen_traits(m);
        let tc = super::traits::new_collection(m, t);
        return msg(m, d, "adaptivePresentationStyleForPresentationController:traitCollection:", &[ppc, tc]) as i32;
    }
    if d != NIL && objc::responds_to(m, d, "adaptivePresentationStyleForPresentationController:") {
        return msg(m, d, "adaptivePresentationStyleForPresentationController:", &[ppc]) as i32;
    }
    STYLE_FULL_SCREEN
}

fn item_anchor(m: &mut Machine, item: Id) -> Rect {
    let v = ext_get::<super::navigation::BarItemData>(m, item).map(|d| d.custom_view).unwrap_or(NIL);
    if v == NIL {
        m.crash("presenting a popover from a UIBarButtonItem without a custom view is not implemented yet");
    }
    let f = frame_of(m, v);
    let sup = super::view::view_data(m, v).map(|d| d.superview).unwrap_or(NIL);
    let p = if sup == NIL { Point { x: f.x, y: f.y } } else { to_window(m, sup, Point { x: f.x, y: f.y }) };
    Rect::new(p.x, p.y, f.w, f.h)
}

pub fn present_adapted(m: &mut Machine, presenting: Id, vc: Id) -> bool {
    let ppc = presentation_controller_of(m, vc);
    pres(m, ppc).presenting = presenting;
    let style = adaptive_style(m, ppc);
    if style != STYLE_POPOVER && style != STYLE_NONE {
        return false;
    }
    let delegate = pres(m, ppc).delegate;
    if delegate != NIL && objc::responds_to(m, delegate, "prepareForPopoverPresentation:") {
        msg(m, delegate, "prepareForPopoverPresentation:", &[ppc]);
    }
    let (source, rect, item, arrows) = {
        let d = pres(m, ppc);
        (d.source_view, d.source_rect, d.bar_item, d.arrows)
    };
    if source == NIL && item == NIL {
        let desc = format!("UIPopoverPresentationController ({ppc:#x}) should have a non-nil sourceView or barButtonItem set before the presentation occurs.");
        objc::raise_exception(m, "NSGenericException", &desc);
    }
    let anchor = if item != NIL {
        item_anchor(m, item)
    } else {
        let p = to_window(m, source, Point { x: rect.x, y: rect.y });
        Rect::new(p.x, p.y, rect.w, rect.h)
    };
    let cls = objc::class_named(m, "UIPopoverController");
    let pc = objc::alloc_object(m, cls);
    let content = objc::retain(m, vc);
    {
        let d = data(m, pc);
        d.content = content;
        d.presentation = ppc;
    }
    let passthrough = pres(m, ppc).passthrough;
    if passthrough != NIL {
        let pv = msg(m, passthrough, "copy", &[]);
        data(m, pc).passthrough = pv;
    }
    present(m, pc, anchor, if arrows == 0 { ARROW_ANY } else { arrows });
    let arrow = data(m, pc).arrow;
    let d = pres(m, ppc);
    d.popover = pc;
    d.arrow = arrow;
    true
}

pub fn dismiss_adapted(m: &mut Machine, vc: Id) -> bool {
    let ppc = ext_get::<PresentationOf>(m, vc).map(|p| p.0).unwrap_or(NIL);
    if ppc == NIL {
        return false;
    }
    let pc = pres(m, ppc).popover;
    if pc == NIL {
        return false;
    }
    dismiss(m, pc, false);
    true
}

fn pc_init(m: &mut Machine) {
    let (this, _sel, presented, presenting): (Id, Sel, Id, Id) = m.args();
    let d = pres(m, this);
    d.presented = presented;
    d.presenting = presenting;
    m.ret_u32(this);
}

fn pc_presented(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).presented;
    m.ret_u32(r);
}

fn pc_presenting(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).presenting;
    m.ret_u32(r);
}

fn pc_presented_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc = pres(m, this).presented;
    let r = if vc == NIL { NIL } else { super::controller::loaded_view(m, vc) };
    m.ret_u32(r);
}

fn pc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).delegate;
    m.ret_u32(r);
}

fn pc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    pres(m, this).delegate = d;
}

fn pc_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc = pres(m, this).presented;
    let r = if vc == NIL { STYLE_FULL_SCREEN } else { msg(m, vc, "modalPresentationStyle", &[]) as i32 };
    m.ret_i32(r);
}

fn pc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PresentationData>(m, this) {
        objc::release(m, d.source_view);
        objc::release(m, d.bar_item);
        objc::release(m, d.passthrough);
        objc::release(m, d.background);
    }
    objc::free_object(m, this);
}

fn ppc_source_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).source_view;
    m.ret_u32(r);
}

fn ppc_set_source_view(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut pres(m, this).source_view, v);
    objc::release(m, old);
}

fn ppc_source_rect(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = pres(m, this).source_rect;
    m.ret_struct(dest, r);
}

fn ppc_set_source_rect(m: &mut Machine) {
    let (this, _sel, r): (Id, Sel, Rect) = m.args();
    pres(m, this).source_rect = r;
}

fn ppc_bar_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).bar_item;
    m.ret_u32(r);
}

fn ppc_set_bar_item(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut pres(m, this).bar_item, v);
    objc::release(m, old);
}

fn ppc_arrows(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).arrows;
    m.ret_u32(r);
}

fn ppc_set_arrows(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    pres(m, this).arrows = v;
}

fn ppc_arrow(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).arrow;
    m.ret_u32(r);
}

fn ppc_passthrough(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).passthrough;
    m.ret_u32(r);
}

fn ppc_set_passthrough(m: &mut Machine) {
    let (this, _sel, views): (Id, Sel, Id) = m.args();
    let v = if views == NIL { NIL } else { msg(m, views, "copy", &[]) };
    let old = std::mem::replace(&mut pres(m, this).passthrough, v);
    objc::release(m, old);
}

fn ppc_background(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = pres(m, this).background;
    m.ret_u32(r);
}

fn ppc_set_background(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut pres(m, this).background, c);
    objc::release(m, old);
}

fn vc_popover_presentation_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let style = msg(m, this, "modalPresentationStyle", &[]) as i32;
    let r = if style == STYLE_POPOVER { presentation_controller_of(m, this) } else { NIL };
    m.ret_u32(r);
}

pub const CATEGORIES: &[crate::objc::CategoryTemplate] = &[crate::objc::CategoryTemplate {
    class: "UIViewController",
    class_methods: &[],
    instance_methods: &[("popoverPresentationController", vc_popover_presentation_controller)],
}];

fn dismiss_animated(m: &mut Machine) {
    let (this, _sel, _animated): (Id, Sel, bool) = m.args();
    dismiss(m, this, false);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    dismiss(m, this, false);
    if let Some(d) = ext_take::<PopoverData>(m, this) {
        objc::release(m, d.content);
        objc::release(m, d.passthrough);
    }
    objc::free_object(m, this);
}

fn catcher_touches_began(m: &mut Machine) {
    let (_this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
}

fn catcher_touches_ended(m: &mut Machine) {
    let (this, _sel, _touches, _event): (Id, Sel, Id, Id) = m.args();
    let Some(popover) = ext_get::<CatcherData>(m, this).map(|c| c.popover) else { return };
    let ppc = data(m, popover).presentation;
    if ppc != NIL {
        let d = pres(m, ppc).delegate;
        if d != NIL && objc::responds_to(m, d, "popoverPresentationControllerShouldDismissPopover:") && msg(m, d, "popoverPresentationControllerShouldDismissPopover:", &[ppc]) & 0xff == 0 {
            return;
        }
    }
    let delegate = data(m, popover).delegate;
    if delegate != NIL && objc::responds_to(m, delegate, "popoverControllerShouldDismissPopover:") && msg(m, delegate, "popoverControllerShouldDismissPopover:", &[popover]) & 0xff == 0 {
        return;
    }
    let keep = objc::retain(m, popover);
    dismiss(m, popover, true);
    objc::release(m, keep);
}

fn catcher_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ext_take::<CatcherData>(m, this);
    let s = objc::sel(m, "dealloc");
    let cls = objc::class_named(m, "UIView");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or_else(|| m.crash("UIView does not implement dealloc"));
    objc::call_imp(m, imp, &[this, s]);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIPopoverController",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", init),
            ("initWithContentViewController:", init_with_content),
            ("contentViewController", content),
            ("setContentViewController:", set_content),
            ("setContentViewController:animated:", set_content_animated),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("popoverContentSize", popover_size),
            ("setPopoverContentSize:", set_popover_size),
            ("setPopoverContentSize:animated:", set_popover_size_animated),
            ("isPopoverVisible", is_visible),
            ("popoverArrowDirection", arrow_direction),
            ("passthroughViews", passthrough),
            ("setPassthroughViews:", set_passthrough),
            ("presentPopoverFromRect:inView:permittedArrowDirections:animated:", present_from_rect),
            ("presentPopoverFromBarButtonItem:permittedArrowDirections:animated:", present_from_item),
            ("dismissPopoverAnimated:", dismiss_animated),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "UIPresentationController",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPresentedViewController:presentingViewController:", pc_init),
            ("presentedViewController", pc_presented),
            ("presentingViewController", pc_presenting),
            ("presentedView", pc_presented_view),
            ("delegate", pc_delegate),
            ("setDelegate:", pc_set_delegate),
            ("presentationStyle", pc_style),
            ("dealloc", pc_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIPopoverPresentationController",
        superclass: Some("UIPresentationController"),
        class_methods: &[],
        instance_methods: &[
            ("sourceView", ppc_source_view),
            ("setSourceView:", ppc_set_source_view),
            ("sourceRect", ppc_source_rect),
            ("setSourceRect:", ppc_set_source_rect),
            ("barButtonItem", ppc_bar_item),
            ("setBarButtonItem:", ppc_set_bar_item),
            ("permittedArrowDirections", ppc_arrows),
            ("setPermittedArrowDirections:", ppc_set_arrows),
            ("arrowDirection", ppc_arrow),
            ("passthroughViews", ppc_passthrough),
            ("setPassthroughViews:", ppc_set_passthrough),
            ("backgroundColor", ppc_background),
            ("setBackgroundColor:", ppc_set_background),
        ],
    },
    ClassTemplate {
        name: "_UIPopoverDismissView",
        superclass: Some("UIView"),
        class_methods: &[],
        instance_methods: &[("touchesBegan:withEvent:", catcher_touches_began), ("touchesEnded:withEvent:", catcher_touches_ended), ("dealloc", catcher_dealloc)],
    },
];

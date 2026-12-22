use super::geometry::{Affine, Point, Rect};
use super::view::{add_subview, bounds_of, frame_of, remove_from_superview, set_geometry, view_data, window_of};
use super::{ext, ext_get, ext_take};
use crate::objc::{self, msg, msg_class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::CategoryTemplate;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct VcLinks {
    pub parent: Id,
    pub presented: Id,
    pub presenting: Id,
    pub nav_item: Id,
    pub tab_item: Id,
    pub children: Vec<Id>,
    pub full_screen: bool,
    pub hides_bottom: bool,
    pub transition: i32,
    pub presentation: i32,
    pub editing: bool,
    pub orientation: i32,
}

pub fn links(m: &mut Machine, vc: Id) -> &mut VcLinks {
    ext::<VcLinks>(m, vc)
}

pub fn view_of(m: &mut Machine, vc: Id) -> Id {
    msg(m, vc, "view", &[])
}

pub fn loaded_view(m: &Machine, vc: Id) -> Id {
    m.objc.host::<super::view::ControllerData>(vc).map(|c| c.view).unwrap_or(NIL)
}

fn overrides(m: &mut Machine, vc: Id, name: &str) -> bool {
    let s = objc::sel(m, name);
    let cls = objc::class_of_receiver(m, vc);
    let base = objc::class_named(m, "UIViewController");
    let own = m.objc.lookup_imp(cls, s);
    own.is_some() && own != m.objc.lookup_imp(base, s)
}

pub fn supports(m: &mut Machine, vc: Id, o: i32) -> bool {
    if overrides(m, vc, "supportedInterfaceOrientations") {
        return msg(m, vc, "supportedInterfaceOrientations", &[]) & (1 << o) != 0;
    }
    msg(m, vc, "shouldAutorotateToInterfaceOrientation:", &[o as u32]) & 0xff != 0
}

pub fn interface_rect(m: &Machine, full_screen: bool, landscape: bool) -> Rect {
    let b = super::screen_bounds();
    let (w, h) = if landscape { (b.h, b.w) } else { (b.w, b.h) };
    let top = if m.fw.uikit.status_bar_hidden || full_screen { 0.0 } else { 20.0 };
    Rect::new(0.0, top, w, h - top)
}

pub fn place_in_interface(m: &mut Machine, v: Id, r: Rect, orientation: i32, within: Rect) {
    let landscape = matches!(orientation, 3 | 4);
    let (iw, ih) = if landscape { (within.h, within.w) } else { (within.w, within.h) };
    let angle = super::orientation_angle(orientation);
    let t = if orientation == 1 { Affine::IDENTITY } else { Affine::rotate(angle) };
    let (dx, dy) = (r.x + r.w / 2.0 - iw / 2.0, r.y + r.h / 2.0 - ih / 2.0);
    let (ox, oy) = t.apply(dx, dy);
    let center = Point { x: within.x + within.w / 2.0 + ox, y: within.y + within.h / 2.0 + oy };
    set_geometry(m, v, Rect::new(0.0, 0.0, r.w, r.h), center, t);
}

pub fn fit_to_window(m: &mut Machine, vc: Id, win: Id) {
    let v = view_of(m, vc);
    if v == NIL {
        return;
    }
    let o = m.fw.uikit.status_bar_orientation;
    let o = if o != 1 && supports(m, vc, o) { o } else { 1 };
    links(m, vc).orientation = o;
    let full = links(m, vc).full_screen;
    let r = interface_rect(m, full, matches!(o, 3 | 4));
    let within = if win != NIL { bounds_of(m, win) } else { super::screen_bounds() };
    place_in_interface(m, v, r, o, within);
    super::navigation::relayout_container(m, vc);
}

const FLEXIBLE_SIZE: u32 = 2 | 16;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct NibFrame(Option<Rect>);

pub fn remember_nib_frame(m: &mut Machine, vc: Id) {
    let v = loaded_view(m, vc);
    if v != NIL {
        let f = frame_of(m, v);
        ext::<NibFrame>(m, vc).0 = Some(f);
    }
}

pub fn keeps_nib_frame(m: &mut Machine, vc: Id) -> bool {
    let Some(f) = ext::<NibFrame>(m, vc).0 else { return false };
    let v = loaded_view(m, vc);
    let resizable = view_data(m, v).is_some_and(|d| d.autoresizing & FLEXIBLE_SIZE == FLEXIBLE_SIZE);
    resizable && frame_of(m, v) == f
}

pub fn appear(m: &mut Machine, vc: Id, will: bool, animated: bool) {
    let s = if will { "viewWillAppear:" } else { "viewDidAppear:" };
    msg(m, vc, s, &[animated as u32]);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct AppearanceTransition(Option<(bool, bool)>);

fn begin_appearance_transition(m: &mut Machine) {
    let (this, _sel, appearing, animated): (Id, Sel, bool, bool) = m.args();
    ext::<AppearanceTransition>(m, this).0 = Some((appearing, animated));
    if appearing {
        appear(m, this, true, animated);
    } else {
        disappear(m, this, true, animated);
    }
}

fn end_appearance_transition(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((appearing, animated)) = ext::<AppearanceTransition>(m, this).0.take() else { return };
    if appearing {
        appear(m, this, false, animated);
    } else {
        disappear(m, this, false, animated);
    }
}

fn disappear(m: &mut Machine, vc: Id, will: bool, animated: bool) {
    let s = if will { "viewWillDisappear:" } else { "viewDidDisappear:" };
    msg(m, vc, s, &[animated as u32]);
}

pub fn install_root(m: &mut Machine, win: Id, vc: Id) {
    let v = view_of(m, vc);
    if v == NIL {
        return;
    }
    appear(m, vc, true, false);
    fit_to_window(m, vc, win);
    add_subview(m, win, v);
    m.fw.uikit.root_views.insert(win, v);
    appear(m, vc, false, false);
}

pub fn attach_root(m: &mut Machine, win: Id, vc: Id) {
    let v = view_of(m, vc);
    if v == NIL {
        return;
    }
    fit_to_window(m, vc, win);
    add_subview(m, win, v);
    m.fw.uikit.root_views.insert(win, v);
}

pub fn adopt_replaced_root_view(m: &mut Machine, win: Id) {
    let vc = m.fw.uikit.root_controllers.get(&win).copied().unwrap_or(NIL);
    let old = m.fw.uikit.root_views.get(&win).copied().unwrap_or(NIL);
    if vc == NIL || old == NIL {
        return;
    }
    let v = loaded_view(m, vc);
    let superview = |m: &Machine, x: Id| view_data(m, x).map(|d| d.superview).unwrap_or(NIL);
    if v == NIL || v == old || superview(m, v) != NIL || superview(m, old) != win {
        return;
    }
    remove_from_superview(m, old);
    fit_to_window(m, vc, win);
    add_subview(m, win, v);
    m.fw.uikit.root_views.insert(win, v);
}

fn present(m: &mut Machine, this: Id, vc: Id, animated: bool, completion: GuestPtr) {
    if vc == NIL || links(m, this).presented != NIL {
        return;
    }
    let vc = objc::retain(m, vc);
    links(m, this).presented = vc;
    links(m, vc).presenting = this;
    if objc::is_kind_of(m, vc, "UIAlertController") {
        super::alertcontroller::show(m, vc);
        crate::foundation::runloop::call_block_later(m, completion, &[]);
        return;
    }
    if links(m, vc).presentation == 7 && super::popover::present_adapted(m, this, vc) {
        crate::foundation::runloop::call_block_later(m, completion, &[]);
        return;
    }
    let mine = loaded_view(m, this);
    let win = if mine != NIL { window_of(m, mine) } else { NIL };
    let win = if win == NIL { m.fw.uikit.key_window } else { win };
    let (animator, interactor) = super::transition::animator_for(m, vc, this, true);
    if animator != NIL {
        super::transition::present_custom(m, this, vc, win, (animator, interactor), animated, completion);
        return;
    }
    let v = view_of(m, vc);
    let coordinator = super::transition::begin(m, this, vc, win, &[], false, Rect::default());
    appear(m, vc, true, animated);
    disappear(m, this, true, animated);
    if win != NIL && v != NIL {
        fit_to_window(m, vc, win);
        add_subview(m, win, v);
    }
    super::transition::finish(m, coordinator, false);
    disappear(m, this, false, animated);
    appear(m, vc, false, animated);
    crate::foundation::runloop::call_block_later(m, completion, &[]);
}

pub fn dismiss_presented(m: &mut Machine, this: Id, animated: bool, completion: GuestPtr) {
    dismiss(m, this, animated, completion);
}

fn dismiss(m: &mut Machine, this: Id, animated: bool, completion: GuestPtr) {
    let target = if links(m, this).presented != NIL { this } else { links(m, this).presenting };
    if target == NIL {
        return;
    }
    let p = links(m, target).presented;
    if p == NIL {
        return;
    }
    if links(m, p).presented != NIL {
        dismiss(m, p, false, 0);
    }
    if super::popover::dismiss_adapted(m, p) {
        crate::foundation::runloop::call_block_later(m, completion, &[]);
        return;
    }
    if objc::is_kind_of(m, p, "UIAlertController") {
        super::alertcontroller::resign_fields(m, p);
        super::alert_dialog::remove(m, p);
        links(m, p).presenting = NIL;
        links(m, target).presented = NIL;
        objc::release(m, p);
        crate::foundation::runloop::call_block_later(m, completion, &[]);
        return;
    }
    let (animator, interactor) = super::transition::animator_for(m, p, target, false);
    if animator != NIL {
        super::transition::dismiss_custom(m, target, p, animator, interactor, animated, completion);
        return;
    }
    let v = loaded_view(m, p);
    let container = if v != NIL { m.objc.host::<super::view::ViewData>(v).map(|d| d.superview).unwrap_or(NIL) } else { NIL };
    let coordinator = super::transition::begin(m, p, target, container, &[], false, Rect::default());
    disappear(m, p, true, animated);
    appear(m, target, true, animated);
    if v != NIL {
        remove_from_superview(m, v);
    }
    super::transition::finish(m, coordinator, false);
    links(m, p).presenting = NIL;
    links(m, target).presented = NIL;
    disappear(m, p, false, animated);
    appear(m, target, false, animated);
    objc::release(m, p);
    crate::foundation::runloop::call_block_later(m, completion, &[]);
}

fn present_modal(m: &mut Machine) {
    let (this, _sel, vc, animated): (Id, Sel, Id, bool) = m.args();
    present(m, this, vc, animated, 0);
}

fn present_with_completion(m: &mut Machine) {
    let (this, _sel, vc, animated, completion): (Id, Sel, Id, bool, GuestPtr) = m.args();
    present(m, this, vc, animated, completion);
}

fn dismiss_modal(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    dismiss(m, this, animated, 0);
}

fn dismiss_with_completion(m: &mut Machine) {
    let (this, _sel, animated, completion): (Id, Sel, bool, GuestPtr) = m.args();
    dismiss(m, this, animated, completion);
}

fn presented(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<VcLinks>(m, this).map(|l| l.presented).unwrap_or(NIL);
    m.ret_u32(r);
}

fn presenting(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<VcLinks>(m, this).map(|l| l.presenting).unwrap_or(NIL);
    m.ret_u32(r);
}

fn parent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<VcLinks>(m, this).map(|l| if l.parent != NIL { l.parent } else { l.presenting }).unwrap_or(NIL);
    m.ret_u32(r);
}

fn ancestor_of_kind(m: &mut Machine, vc: Id, class: &str) -> Id {
    let mut cur = ext_get::<VcLinks>(m, vc).map(|l| l.parent).unwrap_or(NIL);
    while cur != NIL {
        if objc::is_kind_of(m, cur, class) {
            return cur;
        }
        cur = ext_get::<VcLinks>(m, cur).map(|l| l.parent).unwrap_or(NIL);
    }
    NIL
}

fn navigation_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ancestor_of_kind(m, this, "UINavigationController");
    m.ret_u32(r);
}

fn tab_bar_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ancestor_of_kind(m, this, "UITabBarController");
    m.ret_u32(r);
}

pub fn navigation_item_of(m: &mut Machine, vc: Id) -> Id {
    if links(m, vc).nav_item == NIL {
        let title = m.objc.host::<super::view::ControllerData>(vc).map(|c| c.title).unwrap_or(NIL);
        let item = msg_class(m, "UINavigationItem", "alloc", &[]);
        let item = msg(m, item, "initWithTitle:", &[title]);
        links(m, vc).nav_item = item;
    }
    links(m, vc).nav_item
}

fn navigation_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = navigation_item_of(m, this);
    m.ret_u32(r);
}

fn tab_bar_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if links(m, this).tab_item == NIL {
        let title = m.objc.host::<super::view::ControllerData>(this).map(|c| c.title).unwrap_or(NIL);
        let item = msg_class(m, "UITabBarItem", "alloc", &[]);
        let item = msg(m, item, "initWithTitle:image:tag:", &[title, NIL, 0]);
        links(m, this).tab_item = item;
    }
    let r = links(m, this).tab_item;
    m.ret_u32(r);
}

fn set_tab_bar_item(m: &mut Machine) {
    let (this, _sel, item): (Id, Sel, Id) = m.args();
    let item = objc::retain(m, item);
    let old = std::mem::replace(&mut links(m, this).tab_item, item);
    objc::release(m, old);
}

fn interface_orientation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let o = ext_get::<VcLinks>(m, this).map(|l| l.orientation).filter(|o| *o != 0);
    let r = match o {
        Some(o) => o,
        None => {
            let cur = m.fw.uikit.status_bar_orientation;
            if cur != 1 && supports(m, this, cur) {
                cur
            } else {
                1
            }
        }
    };
    m.ret_i32(r);
}

fn supported_orientations(m: &mut Machine) {
    let r = if super::device() == super::Device::IPad { 30 } else { 26 };
    m.ret_u32(r);
}

fn should_autorotate(m: &mut Machine) {
    let (_this, _sel, o): (Id, Sel, i32) = m.args();
    m.ret_bool(o == 1);
}

fn add_child(m: &mut Machine) {
    let (this, _sel, child): (Id, Sel, Id) = m.args();
    if child == NIL || links(m, this).children.contains(&child) {
        return;
    }
    let old_parent = links(m, child).parent;
    if old_parent != NIL {
        links(m, old_parent).children.retain(|c| *c != child);
        objc::release(m, child);
    }
    msg(m, child, "willMoveToParentViewController:", &[this]);
    let child = objc::retain(m, child);
    links(m, this).children.push(child);
    links(m, child).parent = this;
}

fn remove_from_parent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = links(m, this).parent;
    if p == NIL {
        return;
    }
    links(m, p).children.retain(|c| *c != this);
    links(m, this).parent = NIL;
    msg(m, this, "didMoveToParentViewController:", &[NIL]);
    objc::release(m, this);
}

pub fn set_parent(m: &mut Machine, child: Id, parent: Id) {
    links(m, child).parent = parent;
}

fn children(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = links(m, this).children.clone();
    let r = crate::foundation::array::new_array_autoreleased(m, &c);
    m.ret_u32(r);
}

fn will_transition_to_size(m: &mut Machine) {
    let (this, _sel, _size, coordinator): (Id, Sel, super::geometry::Size, Id) = m.args();
    if let Some(o) = super::transition::enter_legacy_rotation(m, coordinator) {
        msg(m, this, "willRotateToInterfaceOrientation:duration:", &[o as u32, 0, 0]);
    }
}

fn noop1(m: &mut Machine) {
    let (_this, _sel, _a): (Id, Sel, u32) = m.args();
}

fn noop3(m: &mut Machine) {
    let (_this, _sel, _a, _b): (Id, Sel, u32, u32) = m.args();
}

macro_rules! link_bool {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = links(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            links(m, this).$field = v;
        }
    };
}

macro_rules! link_int {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = links(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            links(m, this).$field = v;
        }
    };
}

link_bool!(wants_full_screen, set_wants_full_screen, full_screen);
link_bool!(hides_bottom, set_hides_bottom, hides_bottom);
fn is_editing(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = links(m, this).editing;
    m.ret_bool(r);
}

fn set_editing_forward(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    msg(m, this, "setEditing:animated:", &[v as u32, 0]);
}
link_int!(transition_style, set_transition_style, transition);
link_int!(presentation_style, set_presentation_style, presentation);

fn set_editing(m: &mut Machine) {
    let (this, _sel, v, _animated): (Id, Sel, bool, bool) = m.args();
    links(m, this).editing = v;
    editing_changed(m, this, v);
}

pub fn title_changed(m: &mut Machine, vc: Id, title: Id) {
    let item = ext_get::<VcLinks>(m, vc).map(|l| l.nav_item).unwrap_or(NIL);
    if item != NIL {
        msg(m, item, "setTitle:", &[title]);
    }
}

pub fn release_links(m: &mut Machine, vc: Id) {
    super::layout_guide::release(m, vc);
    if let Some(l) = ext_take::<VcLinks>(m, vc) {
        for c in &l.children {
            if let Some(cl) = m.fw.uikit.ext.get_mut(&(*c, std::any::TypeId::of::<VcLinks>())).and_then(|b| b.downcast_mut::<VcLinks>()) {
                cl.parent = NIL;
            }
        }
        let mut all = l.children.clone();
        all.extend([l.presented, l.nav_item, l.tab_item]);
        crate::foundation::util::release_all(m, &all);
    }
}

fn next_responder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let view = m.objc.host::<super::view::ControllerData>(this).map(|c| c.view).unwrap_or(NIL);
    let sup = if view == NIL { NIL } else { super::view::view_data(m, view).map(|d| d.superview).unwrap_or(NIL) };
    let r = if sup != NIL {
        sup
    } else {
        let links = ext_get::<VcLinks>(m, this).map(|l| (l.parent, l.presenting)).unwrap_or((NIL, NIL));
        if links.0 != NIL {
            links.0
        } else {
            links.1
        }
    };
    m.ret_u32(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ModalInPopover(bool);

fn modal_in_popover(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext_get::<ModalInPopover>(m, this).is_some_and(|x| x.0);
    m.ret_bool(r);
}

fn set_modal_in_popover(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    super::ext::<ModalInPopover>(m, this).0 = v;
}

pub const METHODS: &[(&str, crate::HostFn)] = &[
    ("nextResponder", next_responder),
    ("isModalInPopover", modal_in_popover),
    ("setModalInPopover:", set_modal_in_popover),
    ("presentModalViewController:animated:", present_modal),
    ("presentViewController:animated:completion:", present_with_completion),
    ("dismissModalViewControllerAnimated:", dismiss_modal),
    ("dismissViewControllerAnimated:completion:", dismiss_with_completion),
    ("modalViewController", presented),
    ("presentedViewController", presented),
    ("presentingViewController", presenting),
    ("parentViewController", parent),
    ("navigationController", navigation_controller),
    ("tabBarController", tab_bar_controller),
    ("navigationItem", navigation_item),
    ("tabBarItem", tab_bar_item),
    ("setTabBarItem:", set_tab_bar_item),
    ("interfaceOrientation", interface_orientation),
    ("shouldAutorotateToInterfaceOrientation:", should_autorotate),
    ("supportedInterfaceOrientations", supported_orientations),
    ("willRotateToInterfaceOrientation:duration:", noop3),
    ("willAnimateRotationToInterfaceOrientation:duration:", noop3),
    ("didRotateFromInterfaceOrientation:", noop1),
    ("viewWillTransitionToSize:withTransitionCoordinator:", will_transition_to_size),
    ("addChildViewController:", add_child),
    ("removeFromParentViewController", remove_from_parent),
    ("childViewControllers", children),
    ("willMoveToParentViewController:", noop1),
    ("didMoveToParentViewController:", noop1),
    ("beginAppearanceTransition:animated:", begin_appearance_transition),
    ("endAppearanceTransition", end_appearance_transition),
    ("wantsFullScreenLayout", wants_full_screen),
    ("setWantsFullScreenLayout:", set_wants_full_screen),
    ("hidesBottomBarWhenPushed", hides_bottom),
    ("setHidesBottomBarWhenPushed:", set_hides_bottom),
    ("isEditing", is_editing),
    ("setEditing:", set_editing_forward),
    ("setEditing:animated:", set_editing),
    ("modalTransitionStyle", transition_style),
    ("setModalTransitionStyle:", set_transition_style),
    ("modalPresentationStyle", presentation_style),
    ("setModalPresentationStyle:", set_presentation_style),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ControllerExtras {
    toolbar_items: Id,
    popover_size: Option<(f32, f32)>,
    #[serde(default)]
    preferred_size: Option<(f32, f32)>,
    #[serde(default)]
    edit_item: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PresentationFlags {
    extended_opaque: bool,
    defines_context: bool,
    provides_transition_style: bool,
    adjusts_insets: bool,
    moving_from: bool,
    moving_to: bool,
}

impl Default for PresentationFlags {
    fn default() -> Self {
        PresentationFlags { extended_opaque: false, defines_context: false, provides_transition_style: false, adjusts_insets: true, moving_from: false, moving_to: false }
    }
}

fn flags(m: &mut Machine, vc: Id) -> &mut PresentationFlags {
    super::ext::<PresentationFlags>(m, vc)
}

pub fn set_moving(m: &mut Machine, vc: Id, from: bool, to: bool) {
    if vc != NIL {
        let f = flags(m, vc);
        f.moving_from = from;
        f.moving_to = to;
    }
}

pub fn controller_forget(m: &mut Machine, vc: Id) {
    super::popover::forget_controller(m, vc);
    if let Some(c) = super::ext_take::<ControllerExtras>(m, vc) {
        objc::release(m, c.toolbar_items);
        if c.edit_item != NIL {
            msg(m, c.edit_item, "setTarget:", &[NIL]);
            objc::release(m, c.edit_item);
        }
    }
}

macro_rules! flag_accessors {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = flags(m, this).$field;
            m.ret_bool(r);
        }

        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            flags(m, this).$field = v;
        }
    };
}

flag_accessors!(extended_opaque, set_extended_opaque, extended_opaque);
flag_accessors!(defines_context, set_defines_context, defines_context);
flag_accessors!(provides_transition_style, set_provides_transition_style, provides_transition_style);
flag_accessors!(adjusts_insets, set_adjusts_insets, adjusts_insets);

fn moving_from_parent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = flags(m, this).moving_from;
    m.ret_bool(r);
}

fn moving_to_parent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = flags(m, this).moving_to;
    m.ret_bool(r);
}

fn preferred_content_size(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let (w, h) = super::ext_get::<ControllerExtras>(m, this).and_then(|c| c.preferred_size).unwrap_or((0.0, 0.0));
    m.mem_mut().write_f32(dest, w);
    m.mem_mut().write_f32(dest + 4, h);
}

fn set_preferred_content_size(m: &mut Machine) {
    let (this, _sel, w, h): (Id, Sel, f32, f32) = m.args();
    let e = super::ext::<ControllerExtras>(m, this);
    let changed = e.preferred_size != Some((w, h));
    e.preferred_size = Some((w, h));
    e.popover_size = Some((w, h));
    let parent = ext_get::<VcLinks>(m, this).map(|l| l.parent).unwrap_or(NIL);
    if changed && parent != NIL && objc::responds_to(m, parent, "preferredContentSizeDidChangeForChildContentContainer:") {
        msg(m, parent, "preferredContentSizeDidChangeForChildContentContainer:", &[this]);
    }
}

fn edit_item_title(m: &mut Machine, editing: bool) -> Id {
    crate::foundation::string::get_or_constant(m, if editing { "Done" } else { "Edit" })
}

fn edit_button_item(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let existing = super::ext_get::<ControllerExtras>(m, this).map(|c| c.edit_item).unwrap_or(NIL);
    if existing != NIL {
        m.ret_u32(existing);
        return;
    }
    let editing = links(m, this).editing;
    let title = edit_item_title(m, editing);
    let action = objc::sel(m, "_toggleEditing:");
    let item = msg_class(m, "UIBarButtonItem", "alloc", &[]);
    let item = msg(m, item, "initWithTitle:style:target:action:", &[title, if editing { 2 } else { 1 }, this, action]);
    super::ext::<ControllerExtras>(m, this).edit_item = item;
    m.ret_u32(item);
}

fn toggle_editing(m: &mut Machine) {
    let (this, _sel, _sender): (Id, Sel, Id) = m.args();
    let editing = links(m, this).editing;
    msg(m, this, "setEditing:animated:", &[(!editing) as u32, 1]);
}

pub fn editing_changed(m: &mut Machine, vc: Id, editing: bool) {
    let item = super::ext_get::<ControllerExtras>(m, vc).map(|c| c.edit_item).unwrap_or(NIL);
    if item != NIL {
        let title = edit_item_title(m, editing);
        msg(m, item, "setTitle:", &[title]);
        msg(m, item, "setStyle:", &[if editing { 2 } else { 1 }]);
    }
}

fn transition_between(m: &mut Machine) {
    let (this, _sel, from, to, duration, options, animations, completion): (Id, Sel, Id, Id, f64, u32, GuestPtr, GuestPtr) = m.args();
    let is_child = |m: &mut Machine, c: Id| c != NIL && ext_get::<VcLinks>(m, c).is_some_and(|l| l.parent == this);
    if !is_child(m, from) || !is_child(m, to) {
        objc::raise_exception(m, "NSInvalidArgumentException", "Children view controllers must have a common parent view controller when calling -[UIViewController transitionFromViewController:toViewController:duration:options:animations:completion:]");
    }
    let fv = view_of(m, from);
    let container = super::view::view_data(m, fv).map(|d| d.superview).unwrap_or(NIL);
    let tv = view_of(m, to);
    let visible = container != NIL && window_of(m, container) != NIL;
    if visible {
        appear(m, to, true, duration > 0.0);
        disappear(m, from, true, duration > 0.0);
    }
    if container != NIL {
        msg(m, container, "insertSubview:aboveSubview:", &[tv, fv]);
    }
    super::animation::run_block_animations(m, duration, 0.0, options, animations, 0);
    remove_from_superview(m, fv);
    if visible {
        disappear(m, from, false, duration > 0.0);
        appear(m, to, false, duration > 0.0);
    }
    super::animation::schedule_completion(m, duration, completion);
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

#[derive(serde::Serialize, serde::Deserialize)]
struct ExtendedLayout(u32);

impl Default for ExtendedLayout {
    fn default() -> Self {
        ExtendedLayout(15)
    }
}

fn vc_edges_for_extended_layout(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = super::ext::<ExtendedLayout>(m, this).0;
    m.ret_u32(r);
}

fn vc_set_edges_for_extended_layout(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    super::ext::<ExtendedLayout>(m, this).0 = v;
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: &[("edgesForExtendedLayout", vc_edges_for_extended_layout), ("setEdgesForExtendedLayout:", vc_set_edges_for_extended_layout)] },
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
    CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: &[("nibName", vc_nib_name), ("nibBundle", vc_nib_bundle)] },
    CategoryTemplate {
        class: "UIViewController",
        class_methods: &[],
        instance_methods: &[
            ("extendedLayoutIncludesOpaqueBars", extended_opaque),
            ("setExtendedLayoutIncludesOpaqueBars:", set_extended_opaque),
            ("definesPresentationContext", defines_context),
            ("setDefinesPresentationContext:", set_defines_context),
            ("providesPresentationContextTransitionStyle", provides_transition_style),
            ("setProvidesPresentationContextTransitionStyle:", set_provides_transition_style),
            ("automaticallyAdjustsScrollViewInsets", adjusts_insets),
            ("setAutomaticallyAdjustsScrollViewInsets:", set_adjusts_insets),
            ("isMovingFromParentViewController", moving_from_parent),
            ("isMovingToParentViewController", moving_to_parent),
            ("preferredContentSize", preferred_content_size),
            ("setPreferredContentSize:", set_preferred_content_size),
            ("editButtonItem", edit_button_item),
            ("_toggleEditing:", toggle_editing),
            ("transitionFromViewController:toViewController:duration:options:animations:completion:", transition_between),
        ],
    },
];

fn vc_nib_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<super::view::ControllerData>(this).map(|c| c.nib_name).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_nib_bundle(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "NSBundle");
    let r = msg(m, cls, "mainBundle", &[]);
    m.ret_u32(r);
}

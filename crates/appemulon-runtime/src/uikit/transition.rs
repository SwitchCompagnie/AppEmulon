use super::controller::{self, links};
use super::geometry::{Affine, Point, Rect};
use super::view::{add_subview, remove_from_superview, ViewData};
use super::{ext, ext_get, ext_take};
use crate::foundation::string::to_rust;
use crate::libc::blocks::{copy_block, release_block};
use crate::objc::{self, msg, responds_to, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Restore {
    view: Id,
    parent: Id,
    index: usize,
    bounds: Rect,
    center: Point,
    transform: Affine,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Custom {
    animator: Id,
    interactor: Id,
    presenting: bool,
    presenter: Id,
    presented: Id,
    completion: GuestPtr,
    restore: Option<Restore>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Transition {
    from: Id,
    to: Id,
    container: Id,
    actors: Vec<Id>,
    animated: bool,
    interactive: bool,
    initially_interactive: bool,
    cancelled: bool,
    done: bool,
    style: i32,
    duration: f64,
    percent: f32,
    alongside: Vec<(GuestPtr, GuestPtr)>,
    ran_alongside: bool,
    interaction_blocks: Vec<GuestPtr>,
    frame: Rect,
    custom: Option<Custom>,
    #[serde(default)]
    rotation: Option<(i32, bool)>,
    #[serde(default)]
    target: Option<Affine>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Active(Id);

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PresentedContainer(Id);

fn state(m: &mut Machine, t: Id) -> &mut Transition {
    if m.objc.host::<Transition>(t).is_none() {
        m.objc.set_host(t, Transition::default());
    }
    m.objc.host_mut::<Transition>(t).expect("transition")
}

pub fn begin(m: &mut Machine, from: Id, to: Id, container: Id, actors: &[Id], animated: bool, frame: Rect) -> Id {
    let cls = objc::class_named(m, "_UIViewControllerTransitionCoordinator");
    let t = objc::alloc_object(m, cls);
    for id in [from, to, container] {
        objc::retain(m, id);
    }
    let style = if to != NIL { links(m, to).presentation } else { 0 };
    let mut actors_all = vec![from, to];
    actors_all.extend_from_slice(actors);
    actors_all.retain(|a| *a != NIL);
    for a in &actors_all {
        ext::<Active>(m, *a).0 = t;
    }
    m.objc.set_host(t, Transition { from, to, container, actors: actors_all, animated, style, frame, ..Transition::default() });
    t
}

fn quarter_turns(o: i32) -> i32 {
    match o {
        3 => 1,
        2 => 2,
        4 => 3,
        _ => 0,
    }
}

pub fn rotation_transform(from: i32, to: i32) -> Affine {
    let turns = (quarter_turns(to) - quarter_turns(from)).rem_euclid(4);
    let turns = if turns == 3 { -1 } else { turns };
    if turns == 0 {
        Affine::IDENTITY
    } else {
        Affine::rotate(turns as f32 * std::f32::consts::FRAC_PI_2)
    }
}

pub fn begin_rotation(m: &mut Machine, vc: Id, from: i32, to: i32) -> Id {
    let t = begin(m, NIL, NIL, NIL, &[vc], false, Rect::default());
    let d = state(m, t);
    d.rotation = Some((to, false));
    d.target = Some(rotation_transform(from, to));
    t
}

pub fn enter_legacy_rotation(m: &mut Machine, t: Id) -> Option<i32> {
    let d = m.objc.host_mut::<Transition>(t)?;
    let (o, _) = d.rotation?;
    d.rotation = Some((o, true));
    Some(o)
}

pub fn used_legacy_rotation(m: &Machine, t: Id) -> bool {
    m.objc.host::<Transition>(t).and_then(|d| d.rotation).is_some_and(|(_, legacy)| legacy)
}

fn call_block(m: &mut Machine, b: GuestPtr, arg: Id) {
    if b == 0 {
        return;
    }
    let invoke = m.mem().read_u32(b + 12);
    m.call_guest(invoke, &[b, arg]);
}

fn run_alongside(m: &mut Machine, t: Id) {
    if state(m, t).ran_alongside {
        return;
    }
    state(m, t).ran_alongside = true;
    let (animated, duration) = (state(m, t).animated, state(m, t).duration);
    let blocks: Vec<GuestPtr> = state(m, t).alongside.iter().map(|(a, _)| *a).collect();
    if animated && duration > 0.0 {
        super::animation::begin_transaction(m, duration);
    }
    for b in blocks {
        call_block(m, b, t);
    }
    if animated && duration > 0.0 {
        super::animation::end_transaction(m);
    }
}

pub fn finish(m: &mut Machine, t: Id, cancelled: bool) {
    if t == NIL || state(m, t).done {
        return;
    }
    run_alongside(m, t);
    state(m, t).cancelled = cancelled;
    state(m, t).done = true;
    let actors = state(m, t).actors.clone();
    for a in actors {
        if ext_get::<Active>(m, a).is_some_and(|x| x.0 == t) {
            ext_take::<Active>(m, a);
        }
    }
    let pairs = std::mem::take(&mut state(m, t).alongside);
    for (_, done) in &pairs {
        call_block(m, *done, t);
    }
    for (a, b) in pairs {
        release_block(m, a);
        release_block(m, b);
    }
    let waiting = std::mem::take(&mut state(m, t).interaction_blocks);
    for b in waiting {
        release_block(m, b);
    }
    let (from, to, container) = (state(m, t).from, state(m, t).to, state(m, t).container);
    crate::foundation::util::release_all(m, &[from, to, container]);
    let d = state(m, t);
    d.from = NIL;
    d.to = NIL;
    d.container = NIL;
    objc::release(m, t);
}

pub fn coordinator_of(m: &Machine, vc: Id) -> Id {
    let mut cur = vc;
    for _ in 0..64 {
        if cur == NIL {
            break;
        }
        if let Some(a) = ext_get::<Active>(m, cur) {
            return a.0;
        }
        cur = ext_get::<controller::VcLinks>(m, cur).map(|l| l.parent).unwrap_or(NIL);
    }
    NIL
}

fn transition_coordinator(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = coordinator_of(m, this);
    m.ret_u32(r);
}

fn animate_alongside(m: &mut Machine, t: Id, animation: GuestPtr, completion: GuestPtr) -> bool {
    if state(m, t).done {
        return false;
    }
    let a = copy_block(m, animation);
    let c = copy_block(m, completion);
    state(m, t).alongside.push((a, c));
    if state(m, t).ran_alongside {
        call_block(m, a, t);
    }
    true
}

fn alongside(m: &mut Machine) {
    let (this, _sel, animation, completion): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let r = animate_alongside(m, this, animation, completion);
    m.ret_bool(r);
}

fn alongside_in_view(m: &mut Machine) {
    let (this, _sel, _view, animation, completion): (Id, Sel, Id, GuestPtr, GuestPtr) = m.args();
    let r = animate_alongside(m, this, animation, completion);
    m.ret_bool(r);
}

fn notify_interaction(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    if state(m, this).interactive && !state(m, this).done {
        let b = copy_block(m, block);
        state(m, this).interaction_blocks.push(b);
    }
}

fn end_interaction(m: &mut Machine, t: Id, cancelled: bool) {
    let d = state(m, t);
    if !d.interactive {
        return;
    }
    d.interactive = false;
    d.cancelled = cancelled;
    let blocks = std::mem::take(&mut d.interaction_blocks);
    for b in blocks {
        call_block(m, b, t);
        release_block(m, b);
    }
}

macro_rules! bool_getter {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = state(m, this).$field;
            m.ret_bool(r);
        }
    };
}

bool_getter!(is_animated, animated);
bool_getter!(is_interactive, interactive);
bool_getter!(initially_interactive, initially_interactive);
bool_getter!(is_cancelled, cancelled);

fn not_interruptible(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn presentation_style(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state(m, this).style;
    m.ret_i32(r);
}

fn duration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state(m, this).duration;
    m.ret_f64(r);
}

fn percent(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state(m, this).percent;
    m.ret_f32(r);
}

fn velocity(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_f32(1.0);
}

fn curve(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn container_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = state(m, this).container;
    m.ret_u32(r);
}

fn key_side(m: &mut Machine, key: Id) -> Option<bool> {
    if key == NIL {
        return None;
    }
    let k = to_rust(m, key);
    match k.as_str() {
        "UITransitionContextFromViewControllerKey" | "UITransitionContextFromViewKey" => Some(true),
        "UITransitionContextToViewControllerKey" | "UITransitionContextToViewKey" => Some(false),
        _ => None,
    }
}

fn vc_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = match key_side(m, key) {
        Some(true) => state(m, this).from,
        Some(false) => state(m, this).to,
        None => NIL,
    };
    m.ret_u32(r);
}

fn view_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let vc = match key_side(m, key) {
        Some(true) => state(m, this).from,
        Some(false) => state(m, this).to,
        None => NIL,
    };
    let r = if vc == NIL { NIL } else { controller::view_of(m, vc) };
    m.ret_u32(r);
}

fn target_transform(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = state(m, this).target.unwrap_or(Affine::IDENTITY);
    m.ret_struct(dest, r);
}

fn initial_frame(m: &mut Machine) {
    let (dest, (this, _sel, vc)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let d = state(m, this);
    let r = if vc != NIL && vc == d.from { d.frame } else { Rect::default() };
    m.ret_struct(dest, r);
}

fn final_frame(m: &mut Machine) {
    let (dest, (this, _sel, vc)): (GuestPtr, (Id, Sel, Id)) = m.args_stret();
    let d = state(m, this);
    let r = if vc != NIL && vc == d.to { d.frame } else { Rect::default() };
    m.ret_struct(dest, r);
}

fn update_interactive(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, f32) = m.args();
    state(m, this).percent = p.clamp(0.0, 1.0);
}

fn finish_interactive(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    state(m, this).percent = 1.0;
    end_interaction(m, this, false);
}

fn cancel_interactive(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    end_interaction(m, this, true);
}

fn complete_transition(m: &mut Machine) {
    let (this, _sel, did_complete): (Id, Sel, bool) = m.args();
    if state(m, this).done {
        return;
    }
    let Some(custom) = state(m, this).custom.take() else {
        finish(m, this, !did_complete);
        return;
    };
    objc::retain(m, this);
    let animated = state(m, this).animated;
    let container = state(m, this).container;
    if custom.presenting {
        conclude_presentation(m, &custom, container, animated, did_complete);
    } else {
        conclude_dismissal(m, &custom, container, animated, did_complete);
    }
    if responds_to(m, custom.animator, "animationEnded:") {
        msg(m, custom.animator, "animationEnded:", &[did_complete as u32]);
    }
    finish(m, this, !did_complete);
    if did_complete {
        crate::foundation::runloop::call_block_later(m, custom.completion, &[]);
    }
    release_block(m, custom.completion);
    crate::foundation::util::release_all(m, &[custom.animator, custom.interactor, custom.presenter, custom.presented]);
    objc::release(m, this);
}

fn conclude_presentation(m: &mut Machine, c: &Custom, container: Id, animated: bool, did_complete: bool) {
    if did_complete {
        disappear(m, c.presenter, false, animated);
        appear(m, c.presented, false, animated);
        return;
    }
    let v = controller::loaded_view(m, c.presented);
    if v != NIL {
        remove_from_superview(m, v);
    }
    remove_container(m, c.presented, container);
    links(m, c.presented).presenting = NIL;
    links(m, c.presenter).presented = NIL;
    disappear(m, c.presented, false, animated);
    appear(m, c.presenter, false, animated);
    objc::release(m, c.presented);
}

fn conclude_dismissal(m: &mut Machine, c: &Custom, container: Id, animated: bool, did_complete: bool) {
    if let Some(r) = c.restore {
        put_back(m, r);
    }
    if !did_complete {
        return;
    }
    let v = controller::loaded_view(m, c.presented);
    if v != NIL {
        remove_from_superview(m, v);
    }
    remove_container(m, c.presented, container);
    links(m, c.presented).presenting = NIL;
    links(m, c.presenter).presented = NIL;
    disappear(m, c.presented, false, animated);
    appear(m, c.presenter, false, animated);
    objc::release(m, c.presented);
}

fn remove_container(m: &mut Machine, presented: Id, container: Id) {
    if let Some(p) = ext_take::<PresentedContainer>(m, presented) {
        if p.0 == container {
            remove_from_superview(m, container);
        }
        objc::release(m, p.0);
    }
}

fn snapshot_place(m: &Machine, v: Id) -> Option<Restore> {
    let d = m.objc.host::<ViewData>(v)?;
    let parent = d.superview;
    let index = m.objc.host::<ViewData>(parent).and_then(|p| p.subviews.iter().position(|s| *s == v)).unwrap_or(0);
    Some(Restore { view: v, parent, index, bounds: d.bounds, center: d.center, transform: d.transform })
}

fn put_back(m: &mut Machine, r: Restore) {
    let now = m.objc.host::<ViewData>(r.view).map(|d| d.superview).unwrap_or(NIL);
    if now == r.parent || r.parent == NIL {
        return;
    }
    add_subview(m, r.parent, r.view);
    if let Some(p) = m.objc.host_mut::<ViewData>(r.parent) {
        if let Some(pos) = p.subviews.iter().position(|s| *s == r.view) {
            p.subviews.remove(pos);
            let i = r.index.min(p.subviews.len());
            p.subviews.insert(i, r.view);
        }
    }
    super::view::set_geometry(m, r.view, r.bounds, r.center, r.transform);
}

fn appear(m: &mut Machine, vc: Id, will: bool, animated: bool) {
    controller::appear(m, vc, will, animated);
}

fn disappear(m: &mut Machine, vc: Id, will: bool, animated: bool) {
    let s = if will { "viewWillDisappear:" } else { "viewDidDisappear:" };
    msg(m, vc, s, &[animated as u32]);
}

pub fn animator_for(m: &mut Machine, presented: Id, presenter: Id, presenting: bool) -> (Id, Id) {
    let d = msg(m, presented, "transitioningDelegate", &[]);
    if d == NIL {
        return (NIL, NIL);
    }
    let animator = if presenting {
        if !responds_to(m, d, "animationControllerForPresentedController:presentingController:sourceController:") {
            return (NIL, NIL);
        }
        msg(m, d, "animationControllerForPresentedController:presentingController:sourceController:", &[presented, presenter, presenter])
    } else {
        if !responds_to(m, d, "animationControllerForDismissedController:") {
            return (NIL, NIL);
        }
        msg(m, d, "animationControllerForDismissedController:", &[presented])
    };
    if animator == NIL {
        return (NIL, NIL);
    }
    let sel = if presenting { "interactionControllerForPresentation:" } else { "interactionControllerForDismissal:" };
    let interactor = if responds_to(m, d, sel) { msg(m, d, sel, &[animator]) } else { NIL };
    (animator, interactor)
}

fn new_container(m: &mut Machine, win: Id, presenter: Id) -> (Id, Rect) {
    let o = match links(m, presenter).orientation {
        0 => m.fw.uikit.status_bar_orientation,
        o => o,
    };
    let o = if super::orientation::is_valid(o) { o } else { 1 };
    let landscape = super::orientation::is_landscape(o);
    let full = controller::interface_rect(m, true, landscape);
    let frame = controller::interface_rect(m, false, landscape);
    let cls = objc::class_named(m, "UIView");
    let c = msg(m, cls, "alloc", &[]);
    let c = msg(m, c, "initWithFrame:", &[0, 0, full.w.to_bits(), full.h.to_bits()]);
    let within = if win != NIL { super::view::bounds_of(m, win) } else { super::screen_bounds() };
    controller::place_in_interface(m, c, full, o, within);
    if win != NIL {
        add_subview(m, win, c);
    }
    (c, frame)
}

fn start(m: &mut Machine, t: Id, animator: Id, interactor: Id) {
    let s = objc::sel(m, "transitionDuration:");
    let (lo, hi) = objc::msg_send(m, animator, s, &[t]);
    let duration = f64::from_bits(((hi as u64) << 32) | lo as u64);
    state(m, t).duration = if duration.is_finite() { duration.max(0.0) } else { 0.0 };
    if interactor != NIL {
        let d = state(m, t);
        d.interactive = true;
        d.initially_interactive = true;
        msg(m, interactor, "startInteractiveTransition:", &[t]);
    } else {
        msg(m, animator, "animateTransition:", &[t]);
    }
    if !state(m, t).done {
        run_alongside(m, t);
    }
}

pub fn present_custom(m: &mut Machine, presenter: Id, presented: Id, win: Id, (animator, interactor): (Id, Id), animated: bool, completion: GuestPtr) {
    let (container, frame) = new_container(m, win, presenter);
    let t = begin(m, presenter, presented, container, &[], animated, frame);
    objc::release(m, container);
    let held = [objc::retain(m, animator), objc::retain(m, interactor), objc::retain(m, presenter), objc::retain(m, presented)];
    let completion = copy_block(m, completion);
    state(m, t).custom = Some(Custom { animator: held[0], interactor: held[1], presenting: true, presenter: held[2], presented: held[3], completion, restore: None });
    let container = objc::retain(m, container);
    ext::<PresentedContainer>(m, presented).0 = container;
    let v = controller::view_of(m, presented);
    if v != NIL {
        super::view::set_frame(m, v, frame);
    }
    appear(m, presented, true, animated);
    disappear(m, presenter, true, animated);
    start(m, t, animator, interactor);
}

pub fn dismiss_custom(m: &mut Machine, presenter: Id, presented: Id, animator: Id, interactor: Id, animated: bool, completion: GuestPtr) {
    let recorded = ext_get::<PresentedContainer>(m, presented).map(|c| c.0).unwrap_or(NIL);
    let pv = controller::loaded_view(m, presented);
    let container = if recorded != NIL { recorded } else { m.objc.host::<ViewData>(pv).map(|d| d.superview).unwrap_or(NIL) };
    let frame = super::view::frame_of(m, pv);
    let t = begin(m, presented, presenter, container, &[], animated, frame);
    let target_view = controller::loaded_view(m, presenter);
    let restore = if target_view != NIL { snapshot_place(m, target_view) } else { None };
    let held = [objc::retain(m, animator), objc::retain(m, interactor), objc::retain(m, presenter), objc::retain(m, presented)];
    let completion = copy_block(m, completion);
    state(m, t).custom = Some(Custom { animator: held[0], interactor: held[1], presenting: false, presenter: held[2], presented: held[3], completion, restore });
    disappear(m, presented, true, animated);
    appear(m, presenter, true, animated);
    start(m, t, animator, interactor);
}

fn coordinator_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<Transition>(this) {
        let blocks: Vec<GuestPtr> = d.alongside.iter().flat_map(|(a, b)| [*a, *b]).chain(d.interaction_blocks.iter().copied()).collect();
        let ids = [d.from, d.to, d.container];
        for b in blocks {
            release_block(m, b);
        }
        crate::foundation::util::release_all(m, &ids);
    }
    let sup = objc::class_named(m, "NSObject");
    let imp = objc::lookup_from_class(m, this, sup, sel);
    m.call_guest(imp, &[this, sel]);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "_UIViewControllerTransitionCoordinator",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("animateAlongsideTransition:completion:", alongside),
        ("animateAlongsideTransitionInView:animation:completion:", alongside_in_view),
        ("notifyWhenInteractionEndsUsingBlock:", notify_interaction),
        ("notifyWhenInteractionChangesUsingBlock:", notify_interaction),
        ("isAnimated", is_animated),
        ("isInteractive", is_interactive),
        ("initiallyInteractive", initially_interactive),
        ("isCancelled", is_cancelled),
        ("transitionWasCancelled", is_cancelled),
        ("isInterruptible", not_interruptible),
        ("presentationStyle", presentation_style),
        ("transitionDuration", duration),
        ("percentComplete", percent),
        ("completionVelocity", velocity),
        ("completionCurve", curve),
        ("containerView", container_view),
        ("viewControllerForKey:", vc_for_key),
        ("viewForKey:", view_for_key),
        ("targetTransform", target_transform),
        ("initialFrameForViewController:", initial_frame),
        ("finalFrameForViewController:", final_frame),
        ("updateInteractiveTransition:", update_interactive),
        ("finishInteractiveTransition", finish_interactive),
        ("cancelInteractiveTransition", cancel_interactive),
        ("completeTransition:", complete_transition),
        ("dealloc", coordinator_dealloc),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[CategoryTemplate {
    class: "UIViewController",
    class_methods: &[],
    instance_methods: &[("transitionCoordinator", transition_coordinator)],
}];

#[cfg(test)]
mod tests {
    use super::*;

    fn degrees(a: Affine) -> i32 {
        a.b.atan2(a.a).to_degrees().round() as i32
    }

    #[test]
    fn rotation_target_transform_turns_from_the_old_orientation_to_the_new_one() {
        assert_eq!(rotation_transform(1, 1), Affine::IDENTITY);
        assert_eq!(degrees(rotation_transform(1, 3)), 90);
        assert_eq!(degrees(rotation_transform(1, 4)), -90);
        assert_eq!(degrees(rotation_transform(3, 1)), -90);
        assert_eq!(degrees(rotation_transform(4, 1)), 90);
        assert_eq!(degrees(rotation_transform(3, 4)).abs(), 180);
        assert_eq!(degrees(rotation_transform(2, 3)), -90);
    }
}

use super::ext;
use super::ext_get;
use crate::objc::msg;
use crate::objc::ClassTemplate;
use crate::objc;
use crate::objc::CategoryTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ControllerExtras {
    transitioning_delegate: Id,
    captures_status_bar: bool,
}

fn vc_attempt_rotation(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn vc_status_bar_update(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vc_based = m.bundle.info.get("UIViewControllerBasedStatusBarAppearance").and_then(|v| v.as_boolean()).unwrap_or(true);
    if !vc_based {
        return;
    }
    let hidden = msg(m, this, "prefersStatusBarHidden", &[]) & 0xff != 0;
    m.fw.uikit.status_bar_hidden = hidden;
}

fn vc_nil(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn vc_zero(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn vc_status_bar_animation(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(1);
}

fn vc_false(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(false);
}

fn vc_set_transitioning_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    ext::<ControllerExtras>(m, this).transitioning_delegate = d;
}

fn vc_transitioning_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ControllerExtras>(m, this).map(|e| e.transitioning_delegate).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_set_captures_status_bar(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    ext::<ControllerExtras>(m, this).captures_status_bar = v;
}

fn vc_captures_status_bar(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<ControllerExtras>(m, this).is_some_and(|e| e.captures_status_bar);
    m.ret_bool(r);
}

fn vc_no_system_gesture_update(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Restoration {
    identifier: Id,
    class: Id,
}

fn vc_restoration_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Restoration>(m, this).map(|r| r.identifier).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_set_restoration_identifier(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut ext::<Restoration>(m, this).identifier, v);
    objc::release(m, old);
}

fn vc_restoration_class(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<Restoration>(m, this).map(|r| r.class).unwrap_or(NIL);
    m.ret_u32(r);
}

fn vc_set_restoration_class(m: &mut Machine) {
    let (this, _sel, cls): (Id, Sel, Id) = m.args();
    ext::<Restoration>(m, this).class = cls;
}

pub fn forget_controller(m: &mut Machine, vc: Id) {
    if let Some(r) = super::ext_take::<Restoration>(m, vc) {
        objc::release(m, r.identifier);
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIViewController",
        class_methods: &[("attemptRotationToDeviceOrientation", vc_attempt_rotation)],
        instance_methods: &[
            ("setNeedsStatusBarAppearanceUpdate", vc_status_bar_update),
            ("prefersStatusBarHidden", vc_false),
            ("preferredStatusBarStyle", vc_zero),
            ("preferredStatusBarUpdateAnimation", vc_status_bar_animation),
            ("childViewControllerForStatusBarHidden", vc_nil),
            ("childViewControllerForStatusBarStyle", vc_nil),
            ("isBeingPresented", vc_false),
            ("isBeingDismissed", vc_false),
            ("setTransitioningDelegate:", vc_set_transitioning_delegate),
            ("transitioningDelegate", vc_transitioning_delegate),
            ("setModalPresentationCapturesStatusBarAppearance:", vc_set_captures_status_bar),
            ("modalPresentationCapturesStatusBarAppearance", vc_captures_status_bar),
            ("setNeedsUpdateOfHomeIndicatorAutoHidden", vc_no_system_gesture_update),
            ("setNeedsUpdateOfScreenEdgesDeferringSystemGestures", vc_no_system_gesture_update),
            ("prefersHomeIndicatorAutoHidden", vc_false),
            ("preferredScreenEdgesDeferringSystemGestures", vc_zero),
            ("childViewControllerForHomeIndicatorAutoHidden", vc_nil),
            ("childViewControllerForScreenEdgesDeferringSystemGestures", vc_nil),
            ("restorationIdentifier", vc_restoration_identifier),
            ("setRestorationIdentifier:", vc_set_restoration_identifier),
            ("restorationClass", vc_restoration_class),
            ("setRestorationClass:", vc_set_restoration_class),
        ],
    },
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Proxies {
    list: Vec<(Class, Vec<Class>, Id)>,
    seq: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Recorded {
    sel: Sel,
    key: Vec<Vec<u8>>,
    invocation: Id,
    seq: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProxyData {
    class: Class,
    containers: Vec<Class>,
    recorded: Vec<Recorded>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Applied(bool);

fn proxy_for(m: &mut Machine, class: Class, containers: Vec<Class>) -> Id {
    if let Some(p) = m.fw.uikit.appearance.list.iter().find(|(c, k, _)| *c == class && *k == containers).map(|(_, _, p)| *p) {
        return p;
    }
    let cls = objc::class_named(m, "_UIAppearance");
    let p = objc::alloc_object(m, cls);
    m.objc.set_host(p, ProxyData { class, containers: containers.clone(), recorded: Vec::new() });
    m.fw.uikit.appearance.list.push((class, containers, p));
    p
}

fn appearance(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = proxy_for(m, cls, Vec::new());
    m.ret_u32(r);
}

fn appearance_when_contained_in(m: &mut Machine) {
    let (cls, _sel, first): (Class, Sel, Class) = m.args();
    let mut containers = Vec::new();
    let mut cursor = crate::abi::ArgCursor::new(m, 3);
    let mut next = first;
    while next != NIL && containers.len() < 32 {
        containers.push(next);
        next = cursor.word(m);
    }
    let r = proxy_for(m, cls, containers);
    m.ret_u32(r);
}

fn fallback_types(name: &str) -> String {
    let n = name.matches(':').count();
    if n == 0 {
        "@@:".to_string()
    } else {
        format!("v@:{}", "@".repeat(n))
    }
}

fn proxy_signature(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let class = m.objc.host::<ProxyData>(this).map(|p| p.class).unwrap_or(NIL);
    let r = match crate::foundation::invocation::signature_for(m, class, s) {
        Some(sig) => sig,
        None => {
            let name = objc::sel_name(m, s);
            crate::foundation::invocation::new_signature(m, &fallback_types(&name))
        }
    };
    m.ret_u32(r);
}

fn proxy_responds(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let class = m.objc.host::<ProxyData>(this).map(|p| p.class).unwrap_or(NIL);
    let own = objc::isa(m, this);
    let r = m.objc.lookup_imp(class, s).is_some() || m.objc.lookup_imp(own, s).is_some();
    m.ret_bool(r);
}

pub fn setter_for_getter(getter: &str) -> Option<String> {
    let mut chars = getter.chars();
    let first = chars.next()?;
    if getter.contains(':') {
        return None;
    }
    Some(format!("set{}{}:", first.to_ascii_uppercase(), chars.as_str()))
}

fn proxy_forward(m: &mut Machine) {
    let (this, _sel, inv): (Id, Sel, Id) = m.args();
    let s = msg(m, inv, "selector", &[]);
    let name = objc::sel_name(m, s);
    if let Some(setter) = setter_for_getter(&name) {
        let value = m.objc.host::<ProxyData>(this).and_then(|p| {
            p.recorded.iter().rev().find(|r| m.objc.sel_name(r.sel) == Some(setter.as_str()) && r.key.is_empty()).map(|r| r.invocation)
        });
        if let Some(rec) = value {
            let args = crate::foundation::invocation::arguments_of(m, rec);
            if let Some(v) = args.get(2) {
                crate::foundation::invocation::set_return_bytes(m, inv, v);
            }
        }
        return;
    }
    msg(m, inv, "retainArguments", &[]);
    let inv = objc::retain(m, inv);
    let args = crate::foundation::invocation::arguments_of(m, inv);
    let key: Vec<Vec<u8>> = args.iter().skip(3).cloned().collect();
    m.fw.uikit.appearance.seq += 1;
    let seq = m.fw.uikit.appearance.seq;
    let old = m.objc.host_mut::<ProxyData>(this).and_then(|p| {
        let old = p.recorded.iter().position(|r| r.sel == s && r.key == key).map(|i| p.recorded.remove(i).invocation);
        p.recorded.push(Recorded { sel: s, key, invocation: inv, seq });
        old
    });
    objc::release(m, old.unwrap_or(NIL));
}

fn class_depth(m: &Machine, mut c: Class) -> usize {
    let mut n = 0;
    while c != NIL && n < 256 {
        c = m.objc.superclass_of(c);
        n += 1;
    }
    n
}

fn containment_chain(m: &Machine, obj: Id, containers: &[Id]) -> Vec<Id> {
    let mut chain: Vec<Id> = containers.to_vec();
    let mut v = match m.objc.host::<super::view::ViewData>(obj) {
        Some(d) => d.superview,
        None => containers.last().and_then(|c| m.objc.host::<super::view::ViewData>(*c)).map(|d| d.superview).unwrap_or(NIL),
    };
    for _ in 0..256 {
        if v == NIL {
            break;
        }
        let Some(d) = m.objc.host::<super::view::ViewData>(v) else { break };
        chain.push(v);
        if d.controller != NIL {
            chain.push(d.controller);
        }
        v = d.superview;
    }
    chain
}

pub fn contained(m: &Machine, chain: &[Id], wanted: &[Class]) -> bool {
    let mut i = 0;
    for o in chain {
        if i == wanted.len() {
            break;
        }
        let cls = objc::isa(m, *o);
        if m.objc.is_subclass(cls, wanted[i]) {
            i += 1;
        }
    }
    i == wanted.len()
}

pub fn apply_to(m: &mut Machine, obj: Id, containers: &[Id]) {
    if obj == NIL || m.fw.uikit.appearance.list.is_empty() || ext_get::<Applied>(m, obj).is_some() {
        return;
    }
    ext::<Applied>(m, obj).0 = true;
    let cls = objc::isa(m, obj);
    let chain = containment_chain(m, obj, containers);
    let mut matching: Vec<(usize, usize, Id)> = Vec::new();
    for (k, wanted, proxy) in m.fw.uikit.appearance.list.clone() {
        if m.objc.is_subclass(cls, k) && contained(m, &chain, &wanted) {
            matching.push((class_depth(m, k), wanted.len(), proxy));
        }
    }
    let mut calls: Vec<(usize, usize, u64, Sel, Id)> = Vec::new();
    for (depth, n, proxy) in matching {
        if let Some(p) = m.objc.host::<ProxyData>(proxy) {
            calls.extend(p.recorded.iter().map(|r| (depth, n, r.seq, r.sel, r.invocation)));
        }
    }
    calls.sort_by_key(|c| (c.0, c.1, c.2));
    for (_, _, _, s, inv) in calls {
        if m.objc.lookup_imp(cls, s).is_none() {
            continue;
        }
        let args = crate::foundation::invocation::arguments_of(m, inv);
        let mut words = vec![obj, s];
        for a in args.iter().skip(2) {
            let mut b = a.clone();
            b.resize(b.len().div_ceil(4).max(1) * 4, 0);
            words.extend(b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])));
        }
        let imp = objc::receiver_lookup(m, obj, s);
        objc::call_imp(m, imp, &words);
    }
}

pub fn apply_to_tree(m: &mut Machine, v: Id) {
    if m.fw.uikit.appearance.list.is_empty() {
        return;
    }
    apply_to(m, v, &[]);
    let subs = m.objc.host::<super::view::ViewData>(v).map(|d| d.subviews.clone()).unwrap_or_default();
    for s in subs {
        apply_to_tree(m, s);
    }
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "_UIAppearance",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("methodSignatureForSelector:", proxy_signature),
        ("forwardInvocation:", proxy_forward),
        ("respondsToSelector:", proxy_responds),
    ],
}];

pub const PROXY_CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIView", class_methods: &[("appearance", appearance), ("appearanceWhenContainedIn:", appearance_when_contained_in)], instance_methods: &[] },
    CategoryTemplate { class: "UIBarItem", class_methods: &[("appearance", appearance), ("appearanceWhenContainedIn:", appearance_when_contained_in)], instance_methods: &[] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objc::msg_class;

    #[test]
    fn getters_map_to_setters() {
        assert_eq!(setter_for_getter("tintColor").as_deref(), Some("setTintColor:"));
        assert_eq!(setter_for_getter("setTintColor:"), None);
        assert_eq!(setter_for_getter(""), None);
    }

    #[test]
    fn appearance_proxies_style_views_entering_a_window() {
        let mut b = crate::testbench::Bench::new();
        let m = &mut b.m;
        let red = msg_class(m, "UIColor", "redColor", &[]);
        let proxy = msg_class(m, "UIView", "appearance", &[]);
        assert_eq!(proxy, msg_class(m, "UIView", "appearance", &[]));
        msg(m, proxy, "setBackgroundColor:", &[red]);
        let win = msg_class(m, "UIWindow", "alloc", &[]);
        let win = msg(m, win, "init", &[]);
        let v = msg_class(m, "UIView", "alloc", &[]);
        let v = msg(m, v, "init", &[]);
        assert_eq!(msg(m, v, "backgroundColor", &[]), NIL);
        msg(m, win, "addSubview:", &[v]);
        assert_eq!(msg(m, v, "backgroundColor", &[]), red);
        assert_eq!(msg(m, proxy, "backgroundColor", &[]), red);
    }
}

use super::{ext, ext_get, ext_take};
use crate::foundation::string::to_rust;
use crate::objc::{self, alloc_object, free_object, msg, msg_class, responds_to, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct StoryboardData {
    dir: String,
    nibs: Vec<(String, String)>,
    initial: Option<String>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct StoryboardLink {
    storyboard: Id,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SceneData {
    controller: Id,
}

fn storyboard_dir(m: &Machine, name: &str) -> Option<String> {
    let suffix = match super::device() {
        super::Device::IPad => "~ipad",
        super::Device::IPhone4S => "~iphone",
    };
    for candidate in [format!("{name}{suffix}"), name.to_string()] {
        if let Some(p) = crate::foundation::bundle::find_resource(m, &candidate, "storyboardc", "") {
            return Some(p);
        }
    }
    None
}

pub fn open(m: &mut Machine, name: &str) -> Option<Id> {
    let dir = storyboard_dir(m, name)?;
    let info_path = format!("{}/Info.plist", dir.trim_end_matches('/'));
    let info = m.fs.resolve(&info_path).and_then(|h| plist::Value::from_file(h.host).ok());
    let Some(plist::Value::Dictionary(info)) = info else {
        m.crash(&format!("storyboard {name} has no readable Info.plist"));
    };
    let nibs = match info.get("UIViewControllerIdentifiersToNibNames") {
        Some(plist::Value::Dictionary(d)) => d.iter().filter_map(|(k, v)| v.as_string().map(|s| (k.clone(), s.to_string()))).collect(),
        _ => Vec::new(),
    };
    let initial = info.get("UIStoryboardDesignatedEntryPointIdentifier").and_then(|v| v.as_string()).map(str::to_string);
    let dir_name = dir.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
    let cls = objc::class_named(m, "UIStoryboard");
    let sb = alloc_object(m, cls);
    m.objc.set_host(sb, StoryboardData { dir: dir_name, nibs, initial });
    Some(sb)
}

fn storyboard_with_name(m: &mut Machine) {
    let (_cls, _sel, name, _bundle): (Class, Sel, Id, Id) = m.args();
    let n = to_rust(m, name);
    let Some(sb) = open(m, &n) else {
        let reason = format!("Could not find a storyboard named '{n}' in bundle");
        objc::raise_exception(m, "NSInvalidArgumentException", &reason);
    };
    let r = objc::autorelease(m, sb);
    m.ret_u32(r);
}

pub fn instantiate(m: &mut Machine, sb: Id, ident: &str) -> Id {
    let Some((dir, nib)) = m.objc.host::<StoryboardData>(sb).map(|d| (d.dir.clone(), d.nibs.iter().find(|(k, _)| k == ident).map(|(_, v)| v.clone()))) else {
        return NIL;
    };
    let Some(nib) = nib else {
        let reason = format!("Storyboard doesn't contain a view controller with identifier '{ident}'");
        objc::raise_exception(m, "NSInvalidArgumentException", &reason);
    };
    let Some(bytes) = super::nib::nib_bytes_in(m, &nib, &dir) else {
        m.crash(&format!("storyboard nib {nib} was not found in {dir}"));
    };
    let scene_cls = objc::class_named(m, "UIStoryboardScene");
    let scene = alloc_object(m, scene_cls);
    let strings = super::nib::strings_table(m, NIL, &nib, &dir);
    let objs = super::nib::instantiate(m, &bytes, scene, vec![("UIStoryboardPlaceholder".to_string(), sb)], strings);
    let vc = ext_get::<SceneData>(m, scene).map(|d| d.controller).unwrap_or(NIL);
    let vc = if vc != NIL {
        objc::retain(m, vc)
    } else {
        match objs.iter().copied().find(|o| objc::is_kind_of(m, *o, "UIViewController")) {
            Some(o) => objc::retain(m, o),
            None => m.crash(&format!("storyboard nib {nib} has no view controller")),
        }
    };
    for o in objs {
        objc::release(m, o);
    }
    objc::release(m, scene);
    if link(m, vc) == NIL {
        set_link(m, vc, sb);
    }
    vc
}

fn instantiate_initial(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some(initial) = m.objc.host::<StoryboardData>(this).and_then(|d| d.initial.clone()) else {
        m.ret_u32(NIL);
        return;
    };
    let vc = instantiate(m, this, &initial);
    let r = objc::autorelease(m, vc);
    m.ret_u32(r);
}

fn instantiate_with_identifier(m: &mut Machine) {
    let (this, _sel, ident): (Id, Sel, Id) = m.args();
    let i = to_rust(m, ident);
    let vc = instantiate(m, this, &i);
    let r = objc::autorelease(m, vc);
    m.ret_u32(r);
}

fn scene_set_controller(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    let vc = objc::retain(m, vc);
    let old = std::mem::replace(&mut ext::<SceneData>(m, this).controller, vc);
    objc::release(m, old);
}

fn scene_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext_get::<SceneData>(m, this).map(|d| d.controller).unwrap_or(NIL);
    m.ret_u32(r);
}

fn scene_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SceneData>(m, this) {
        objc::release(m, d.controller);
    }
    free_object(m, this);
}

fn link(m: &Machine, vc: Id) -> Id {
    ext_get::<StoryboardLink>(m, vc).map(|l| l.storyboard).unwrap_or(NIL)
}

fn set_link(m: &mut Machine, vc: Id, sb: Id) {
    let sb = objc::retain(m, sb);
    let old = std::mem::replace(&mut ext::<StoryboardLink>(m, vc).storyboard, sb);
    objc::release(m, old);
}

pub fn forget_controller(m: &mut Machine, vc: Id) {
    if let Some(l) = ext_take::<StoryboardLink>(m, vc) {
        objc::release(m, l.storyboard);
    }
    if let Some(s) = ext_take::<ControllerSegues>(m, vc) {
        objc::release(m, s.templates);
        objc::release(m, s.externals);
    }
}

pub fn nib_dir_of(m: &Machine, vc: Id) -> Option<String> {
    let sb = link(m, vc);
    m.objc.host::<StoryboardData>(sb).map(|d| d.dir.clone())
}

fn vc_storyboard(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = link(m, this);
    m.ret_u32(r);
}

fn vc_set_storyboard(m: &mut Machine) {
    let (this, _sel, sb): (Id, Sel, Id) = m.args();
    set_link(m, this, sb);
}

pub fn main_storyboard_name(m: &Machine) -> Option<String> {
    let keys: &[&str] = match super::device() {
        super::Device::IPad => &["UIMainStoryboardFile~ipad", "UIMainStoryboardFile"],
        super::Device::IPhone4S => &["UIMainStoryboardFile~iphone", "UIMainStoryboardFile"],
    };
    keys.iter().find_map(|k| m.bundle.string(k)).map(str::to_string)
}

pub fn load_main_interface(m: &mut Machine, name: &str, delegate: Id) -> Id {
    let Some(sb) = open(m, name) else {
        m.crash(&format!("main storyboard {name} (UIMainStoryboardFile) was not found in the bundle"));
    };
    let initial = m.objc.host::<StoryboardData>(sb).and_then(|d| d.initial.clone());
    let Some(initial) = initial else {
        m.crash(&format!("main storyboard {name} has no initial view controller"));
    };
    let vc = instantiate(m, sb, &initial);
    let mut window = if responds_to(m, delegate, "window") { msg(m, delegate, "window", &[]) } else { NIL };
    if window == NIL {
        let b = super::screen_bounds();
        let w = msg_class(m, "UIWindow", "alloc", &[]);
        let w = msg(m, w, "initWithFrame:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        if !responds_to(m, delegate, "setWindow:") {
            m.crash("the application delegate does not implement setWindow:, which the main storyboard needs");
        }
        msg(m, delegate, "setWindow:", &[w]);
        objc::release(m, w);
        window = msg(m, delegate, "window", &[]);
    }
    msg(m, window, "setRootViewController:", &[vc]);
    objc::release(m, vc);
    objc::release(m, sb);
    window
}

fn storyboard_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ControllerSegues {
    templates: Id,
    externals: Id,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct TemplateData {
    identifier: Id,
    destination: Id,
    segue_class: String,
    action: Option<String>,
    controller: Id,
    animates: bool,
    presentation: Option<u32>,
    transition: Option<u32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SegueData {
    identifier: Id,
    source: Id,
    destination: Id,
    handler: GuestPtr,
    animates: bool,
    action: Option<String>,
}

pub fn decode_controller(m: &mut Machine, vc: Id, c: Id) {
    let templates = crate::foundation::coder::decode_object(m, c, "UIStoryboardSegueTemplates");
    let externals = crate::foundation::coder::decode_object(m, c, "UIExternalObjectsTableForViewLoading");
    if templates == NIL && externals == NIL {
        return;
    }
    let templates = objc::retain(m, templates);
    let externals = objc::retain(m, externals);
    let d = ext::<ControllerSegues>(m, vc);
    let old = std::mem::replace(d, ControllerSegues { templates, externals });
    objc::release(m, old.templates);
    objc::release(m, old.externals);
}

pub fn view_externals(m: &mut Machine, vc: Id) -> Vec<(String, Id)> {
    let table = ext_get::<ControllerSegues>(m, vc).map(|d| d.externals).unwrap_or(NIL);
    if table == NIL {
        return Vec::new();
    }
    let keys = msg(m, table, "allKeys", &[]);
    let keys = crate::foundation::array::items_of(m, keys);
    keys.into_iter()
        .map(|k| {
            let v = msg(m, table, "objectForKey:", &[k]);
            (to_rust(m, k), v)
        })
        .collect()
}

fn template(m: &mut Machine, t: Id) -> &mut TemplateData {
    ext::<TemplateData>(m, t)
}

fn decoded_copy(m: &mut Machine, c: Id, key: &str) -> Id {
    let o = crate::foundation::coder::decode_object(m, c, key);
    if o == NIL { NIL } else { msg(m, o, "copy", &[]) }
}

fn default_segue_class(m: &Machine, t: Id) -> &'static str {
    for (template, segue) in [
        ("UIStoryboardShowSegueTemplate", "UIStoryboardShowSegue"),
        ("UIStoryboardPresentationSegueTemplate", "UIStoryboardPresentationSegue"),
        ("UIStoryboardModalSegueTemplate", "UIStoryboardModalSegue"),
        ("UIStoryboardPushSegueTemplate", "UIStoryboardPushSegue"),
        ("UIStoryboardUnwindSegueTemplate", "UIStoryboardUnwindSegue"),
    ] {
        if objc::is_kind_of(m, t, template) {
            return segue;
        }
    }
    "UIStoryboardSegue"
}

fn template_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    use crate::foundation::coder;
    let identifier = decoded_copy(m, c, "UIIdentifier");
    let destination = decoded_copy(m, c, "UIDestinationViewControllerIdentifier");
    let segue_class = coder::decode_string(m, c, "UISegueClassName").unwrap_or_else(|| default_segue_class(m, this).to_string());
    let action = coder::decode_string(m, c, "UIActionName").or_else(|| coder::decode_string(m, c, "UIAction"));
    let animates = !coder::contains_key(m, c, "UIAnimates") || coder::decode_bool(m, c, "UIAnimates");
    let presentation = coder::contains_key(m, c, "UIModalPresentationStyle").then(|| coder::decode_int(m, c, "UIModalPresentationStyle") as u32);
    let transition = coder::contains_key(m, c, "UIModalTransitionStyle").then(|| coder::decode_int(m, c, "UIModalTransitionStyle") as u32);
    *template(m, this) = TemplateData { identifier, destination, segue_class, action, controller: NIL, animates, presentation, transition };
    m.ret_u32(this);
}

fn template_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = template(m, this).identifier;
    m.ret_u32(r);
}

fn template_controller(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = template(m, this).controller;
    m.ret_u32(r);
}

fn template_set_controller(m: &mut Machine) {
    let (this, _sel, vc): (Id, Sel, Id) = m.args();
    template(m, this).controller = vc;
}

fn template_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<TemplateData>(m, this) {
        objc::release(m, d.identifier);
        objc::release(m, d.destination);
    }
    free_object(m, this);
}

fn template_perform(m: &mut Machine) {
    let (this, _sel, sender): (Id, Sel, Id) = m.args();
    let (vc, ident) = {
        let d = template(m, this);
        (d.controller, d.identifier)
    };
    if vc == NIL {
        return;
    }
    if msg(m, vc, "shouldPerformSegueWithIdentifier:sender:", &[ident, sender]) & 0xff == 0 {
        return;
    }
    perform_template(m, this, sender);
}

fn perform_template(m: &mut Machine, t: Id, sender: Id) {
    let d = template(m, t).clone();
    if objc::is_kind_of(m, t, "UIStoryboardUnwindSegueTemplate") {
        perform_unwind(m, &d, sender);
        return;
    }
    let sb = link(m, d.controller);
    if sb == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "Could not perform segue: the source view controller was not loaded from a storyboard");
    }
    let ident = if d.destination == NIL { String::new() } else { to_rust(m, d.destination) };
    let dest = instantiate(m, sb, &ident);
    if let Some(p) = d.presentation {
        msg(m, dest, "setModalPresentationStyle:", &[p]);
    }
    if let Some(t) = d.transition {
        msg(m, dest, "setModalTransitionStyle:", &[t]);
    }
    let Some(cls) = m.objc.class_named(&d.segue_class) else {
        m.crash(&format!("storyboard segue class {} does not exist", d.segue_class));
    };
    let segue = msg(m, cls, "alloc", &[]);
    let segue = msg(m, segue, "initWithIdentifier:source:destination:", &[d.identifier, d.controller, dest]);
    {
        let s = ext::<SegueData>(m, segue);
        s.animates = d.animates;
        s.action = d.action.clone();
    }
    msg(m, d.controller, "prepareForSegue:sender:", &[segue, sender]);
    msg(m, segue, "perform", &[]);
    objc::release(m, segue);
    objc::release(m, dest);
}

fn real_parent(m: &mut Machine, vc: Id) -> Id {
    super::controller::links(m, vc).parent
}

fn up(m: &mut Machine, vc: Id) -> Id {
    let l = super::controller::links(m, vc);
    if l.parent != NIL { l.parent } else { l.presenting }
}

fn search_children(m: &mut Machine, node: Id) -> Vec<Id> {
    let children = if objc::is_kind_of(m, node, "UINavigationController") || objc::is_kind_of(m, node, "UITabBarController") {
        let a = msg(m, node, "viewControllers", &[]);
        crate::foundation::array::items_of(m, a)
    } else {
        super::controller::links(m, node).children.clone()
    };
    children.into_iter().rev().collect()
}

fn can_unwind(m: &mut Machine, node: Id, action: Sel, source: Id, sender: Id) -> bool {
    node != source && msg(m, node, "canPerformUnwindSegueAction:fromViewController:withSender:", &[action, source, sender]) & 0xff != 0
}

fn search_subtree(m: &mut Machine, node: Id, skip: Id, action: Sel, source: Id, sender: Id, depth: u32) -> Id {
    if node == skip || depth > 32 {
        return NIL;
    }
    for c in search_children(m, node) {
        let r = search_subtree(m, c, skip, action, source, sender, depth + 1);
        if r != NIL {
            return r;
        }
    }
    if can_unwind(m, node, action, source, sender) { node } else { NIL }
}

fn unwind_target(m: &mut Machine, source: Id, action: Sel, sender: Id) -> Id {
    let mut from = source;
    let mut node = up(m, source);
    let mut guard = 0;
    while node != NIL && guard < 64 {
        for c in search_children(m, node) {
            let r = search_subtree(m, c, from, action, source, sender, 0);
            if r != NIL {
                return r;
            }
        }
        if can_unwind(m, node, action, source, sender) {
            return node;
        }
        from = node;
        node = up(m, node);
        guard += 1;
    }
    NIL
}

fn perform_unwind(m: &mut Machine, d: &TemplateData, sender: Id) {
    let Some(action_name) = d.action.clone() else {
        m.crash("unwind segue template without an action");
    };
    let source = d.controller;
    let action = objc::sel(m, &action_name);
    let target = unwind_target(m, source, action, sender);
    if target == NIL {
        return;
    }
    let parent = real_parent(m, target);
    let container = if parent != NIL { parent } else { target };
    let segue = msg(m, container, "segueForUnwindingToViewController:fromViewController:identifier:", &[target, source, d.identifier]);
    if segue == NIL {
        return;
    }
    let segue = objc::retain(m, segue);
    msg(m, source, "prepareForSegue:sender:", &[segue, sender]);
    msg(m, target, &action_name, &[segue]);
    msg(m, segue, "perform", &[]);
    objc::release(m, segue);
}

fn segue(m: &mut Machine, s: Id) -> &mut SegueData {
    ext::<SegueData>(m, s)
}

fn segue_init(m: &mut Machine) {
    let (this, _sel, ident, source, dest): (Id, Sel, Id, Id, Id) = m.args();
    let ident = if ident == NIL { NIL } else { msg(m, ident, "copy", &[]) };
    let source = objc::retain(m, source);
    let dest = objc::retain(m, dest);
    *segue(m, this) = SegueData { identifier: ident, source, destination: dest, handler: 0, animates: true, action: None };
    m.ret_u32(this);
}

fn segue_with_handler(m: &mut Machine) {
    let (cls, _sel, ident, source, dest, handler): (Class, Sel, Id, Id, Id, GuestPtr) = m.args();
    let s = msg(m, cls, "alloc", &[]);
    let s = msg(m, s, "initWithIdentifier:source:destination:", &[ident, source, dest]);
    let block = if handler == 0 { 0 } else { crate::libc::blocks::copy_block(m, handler) };
    segue(m, s).handler = block;
    let r = objc::autorelease(m, s);
    m.ret_u32(r);
}

fn segue_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = segue(m, this).identifier;
    m.ret_u32(r);
}

fn segue_source(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = segue(m, this).source;
    m.ret_u32(r);
}

fn segue_destination(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = segue(m, this).destination;
    m.ret_u32(r);
}

fn segue_perform(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let handler = segue(m, this).handler;
    if handler != 0 {
        let invoke = m.mem().read_u32(handler + 12);
        m.call_guest(invoke, &[handler]);
    }
}

fn segue_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<SegueData>(m, this) {
        objc::release(m, d.identifier);
        objc::release(m, d.source);
        objc::release(m, d.destination);
        if d.handler != 0 {
            crate::libc::blocks::release_block(m, d.handler);
        }
    }
    free_object(m, this);
}

fn show_perform(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (source, dest, action) = {
        let d = segue(m, this);
        (d.source, d.destination, d.action.clone())
    };
    let action = action.unwrap_or_else(|| "showViewController:sender:".to_string());
    msg(m, source, &action, &[dest, source]);
}

fn modal_perform(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (source, dest, animated) = {
        let d = segue(m, this);
        (d.source, d.destination, d.animates)
    };
    msg(m, source, "presentViewController:animated:completion:", &[dest, animated as u32, 0]);
}

fn push_perform(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (source, dest, animated) = {
        let d = segue(m, this);
        (d.source, d.destination, d.animates)
    };
    let nav = msg(m, source, "navigationController", &[]);
    if nav == NIL {
        objc::raise_exception(m, "NSGenericException", "Push segues can only be used when the source controller is managed by an instance of UINavigationController.");
    }
    msg(m, nav, "pushViewController:animated:", &[dest, animated as u32]);
}

fn top_of(m: &mut Machine, vc: Id) -> Id {
    let mut cur = vc;
    loop {
        let p = real_parent(m, cur);
        if p == NIL {
            return cur;
        }
        cur = p;
    }
}

fn unwind_perform(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (source, dest) = {
        let d = segue(m, this);
        (d.source, d.destination)
    };
    if top_of(m, source) != top_of(m, dest) {
        let mut presenter = dest;
        while presenter != NIL && super::controller::links(m, presenter).presented == NIL {
            presenter = real_parent(m, presenter);
        }
        if presenter != NIL {
            msg(m, presenter, "dismissViewControllerAnimated:completion:", &[1, 0]);
        }
    }
    let nav = if objc::is_kind_of(m, dest, "UINavigationController") { NIL } else { msg(m, dest, "navigationController", &[]) };
    if nav != NIL {
        let top = msg(m, nav, "topViewController", &[]);
        if top != dest {
            msg(m, nav, "popToViewController:animated:", &[dest, 1]);
        }
    }
}

fn vc_perform_segue(m: &mut Machine) {
    let (this, _sel, ident, sender): (Id, Sel, Id, Id) = m.args();
    let wanted = if ident == NIL { String::new() } else { to_rust(m, ident) };
    let list = ext_get::<ControllerSegues>(m, this).map(|d| d.templates).unwrap_or(NIL);
    let items = if list == NIL { Vec::new() } else { crate::foundation::array::items_of(m, list) };
    for t in items {
        let id = template(m, t).identifier;
        if id != NIL && to_rust(m, id) == wanted {
            perform_template(m, t, sender);
            return;
        }
    }
    let cls = objc::isa(m, this);
    let name = m.objc.class_name(cls).to_string();
    let reason = format!("Receiver (<{name}: {this:#x}>) has no segue with identifier '{wanted}'");
    objc::raise_exception(m, "NSInvalidArgumentException", &reason);
}

fn vc_should_perform(m: &mut Machine) {
    m.ret_bool(true);
}

fn vc_prepare_for_segue(_m: &mut Machine) {}

fn vc_unwind_for_segue(_m: &mut Machine) {}

fn vc_can_unwind(m: &mut Machine) {
    let (this, _sel, action, from, _sender): (Id, Sel, Sel, Id, Id) = m.args();
    let cls = objc::isa(m, this);
    let r = this != from && m.objc.lookup_imp(cls, action).is_some();
    m.ret_bool(r);
}

fn vc_segue_for_unwinding(m: &mut Machine) {
    let (_this, _sel, dest, from, ident): (Id, Sel, Id, Id, Id) = m.args();
    let cls = objc::class_named(m, "UIStoryboardUnwindSegue");
    let s = msg(m, cls, "alloc", &[]);
    let s = msg(m, s, "initWithIdentifier:source:destination:", &[ident, from, dest]);
    let r = objc::autorelease(m, s);
    m.ret_u32(r);
}

fn overrides(m: &mut Machine, vc: Id, action: Sel) -> bool {
    let cls = objc::isa(m, vc);
    let base = objc::class_named(m, "UIViewController");
    match m.objc.lookup_imp(cls, action) {
        Some(imp) => m.objc.lookup_imp(base, action) != Some(imp),
        None => false,
    }
}

fn vc_target_for_action(m: &mut Machine) {
    let (this, _sel, action, _sender): (Id, Sel, Sel, Id) = m.args();
    let mut node = this;
    let mut guard = 0;
    while node != NIL && guard < 64 {
        if overrides(m, node, action) {
            m.ret_u32(node);
            return;
        }
        node = up(m, node);
        guard += 1;
    }
    m.ret_u32(NIL);
}

fn show_via_target(m: &mut Machine, action: &str) {
    let (this, _sel, vc, sender): (Id, Sel, Id, Id) = m.args();
    let next = up(m, this);
    let s = objc::sel(m, action);
    let target = if next == NIL { NIL } else { msg(m, next, "targetViewControllerForAction:sender:", &[s, sender]) };
    if target != NIL {
        msg(m, target, action, &[vc, sender]);
    } else {
        msg(m, this, "presentViewController:animated:completion:", &[vc, 1, 0]);
    }
}

fn vc_show(m: &mut Machine) {
    show_via_target(m, "showViewController:sender:");
}

fn vc_show_detail(m: &mut Machine) {
    show_via_target(m, "showDetailViewController:sender:");
}

fn nav_show(m: &mut Machine) {
    let (this, _sel, vc, _sender): (Id, Sel, Id, Id) = m.args();
    msg(m, this, "pushViewController:animated:", &[vc, 1]);
}

const TEMPLATE_METHODS: &[(&str, crate::HostFn)] = &[
    ("initWithCoder:", template_init_with_coder),
    ("identifier", template_identifier),
    ("viewController", template_controller),
    ("setViewController:", template_set_controller),
    ("perform:", template_perform),
    ("dealloc", template_dealloc),
];

pub const SEGUE_CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "UIStoryboardSegueTemplate", superclass: Some("NSObject"), class_methods: &[], instance_methods: TEMPLATE_METHODS },
    ClassTemplate { name: "UIStoryboardShowSegueTemplate", superclass: Some("UIStoryboardSegueTemplate"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIStoryboardModalSegueTemplate", superclass: Some("UIStoryboardSegueTemplate"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIStoryboardPresentationSegueTemplate", superclass: Some("UIStoryboardSegueTemplate"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIStoryboardPushSegueTemplate", superclass: Some("UIStoryboardSegueTemplate"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIStoryboardUnwindSegueTemplate", superclass: Some("UIStoryboardSegueTemplate"), class_methods: &[], instance_methods: &[] },
    ClassTemplate {
        name: "UIStoryboardSegue",
        superclass: Some("NSObject"),
        class_methods: &[("segueWithIdentifier:source:destination:performHandler:", segue_with_handler)],
        instance_methods: &[
            ("initWithIdentifier:source:destination:", segue_init),
            ("identifier", segue_identifier),
            ("sourceViewController", segue_source),
            ("destinationViewController", segue_destination),
            ("perform", segue_perform),
            ("dealloc", segue_dealloc),
        ],
    },
    ClassTemplate { name: "UIStoryboardShowSegue", superclass: Some("UIStoryboardSegue"), class_methods: &[], instance_methods: &[("perform", show_perform)] },
    ClassTemplate { name: "UIStoryboardModalSegue", superclass: Some("UIStoryboardSegue"), class_methods: &[], instance_methods: &[("perform", modal_perform)] },
    ClassTemplate { name: "UIStoryboardPresentationSegue", superclass: Some("UIStoryboardSegue"), class_methods: &[], instance_methods: &[("perform", modal_perform)] },
    ClassTemplate { name: "UIStoryboardPushSegue", superclass: Some("UIStoryboardSegue"), class_methods: &[], instance_methods: &[("perform", push_perform)] },
    ClassTemplate { name: "UIStoryboardUnwindSegue", superclass: Some("UIStoryboardSegue"), class_methods: &[], instance_methods: &[("perform", unwind_perform)] },
];

pub const SEGUE_VC_METHODS: &[(&str, crate::HostFn)] = &[
    ("performSegueWithIdentifier:sender:", vc_perform_segue),
    ("shouldPerformSegueWithIdentifier:sender:", vc_should_perform),
    ("prepareForSegue:sender:", vc_prepare_for_segue),
    ("canPerformUnwindSegueAction:fromViewController:withSender:", vc_can_unwind),
    ("segueForUnwindingToViewController:fromViewController:identifier:", vc_segue_for_unwinding),
    ("unwindForSegue:towardsViewController:", vc_unwind_for_segue),
    ("targetViewControllerForAction:sender:", vc_target_for_action),
    ("showViewController:sender:", vc_show),
    ("showDetailViewController:sender:", vc_show_detail),
];

pub const SEGUE_NAV_METHODS: &[(&str, crate::HostFn)] = &[("showViewController:sender:", nav_show)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIStoryboard",
        superclass: Some("NSObject"),
        class_methods: &[("storyboardWithName:bundle:", storyboard_with_name)],
        instance_methods: &[
            ("instantiateInitialViewController", instantiate_initial),
            ("instantiateViewControllerWithIdentifier:", instantiate_with_identifier),
            ("dealloc", storyboard_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIStoryboardScene",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("sceneViewController", scene_controller), ("setSceneViewController:", scene_set_controller), ("dealloc", scene_dealloc)],
    },
];

pub const VC_METHODS: &[(&str, crate::HostFn)] = &[("storyboard", vc_storyboard), ("setStoryboard:", vc_set_storyboard)];

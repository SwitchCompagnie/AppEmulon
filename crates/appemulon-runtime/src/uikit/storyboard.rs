use super::{ext, ext_get, ext_take};
use crate::foundation::string::to_rust;
use crate::objc::{self, alloc_object, free_object, msg, msg_class, responds_to, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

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
    let objs = super::nib::instantiate(m, &bytes, scene, vec![("UIStoryboardPlaceholder".to_string(), sb)]);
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

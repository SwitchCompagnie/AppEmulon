use super::geometry::Rect;
use super::color::ColorData;
use super::font::FontData;
use super::view::{self, ViewData};
use crate::foundation::coder;
use crate::foundation::string::to_rust;
use crate::objc::{self, free_object, isa, msg, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NibData {
    pub bytes: Vec<u8>,
    #[serde(default)]
    pub strings: Option<(Id, String)>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct ButtonContentData {
    pub title: Id,
    pub image: Id,
    pub background: Id,
    pub title_color: Id,
    pub shadow_color: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ConnectionData {
    pub source: Id,
    pub destination: Id,
    pub label: String,
    pub mask: u32,
    pub event: bool,
}

pub fn nib_bytes(m: &Machine, name: &str) -> Option<Vec<u8>> {
    nib_bytes_in(m, name, "")
}

pub fn nib_bytes_in(m: &Machine, name: &str, dir: &str) -> Option<Vec<u8>> {
    let base = m.fs.guest_bundle_path().to_string();
    nib_bytes_under(m, &base, name, dir)
}

fn nib_bytes_under(m: &Machine, base: &str, name: &str, dir: &str) -> Option<Vec<u8>> {
    let stem = name.strip_suffix(".nib").unwrap_or(name);
    for candidate in [format!("{stem}{}", crate::uikit::device_modifier()), stem.to_string()] {
        let Some(path) = crate::foundation::bundle::find_resource_under(m, base, &candidate, "nib", dir) else {
            continue;
        };
        let Some(host) = m.fs.resolve(&path).map(|h| h.host) else {
            continue;
        };
        if host.is_dir() {
            for inner in ["runtime.nib", "objects.nib"] {
                if let Ok(b) = std::fs::read(host.join(inner)) {
                    return Some(b);
                }
            }
            continue;
        }
        if let Ok(b) = std::fs::read(&host) {
            return Some(b);
        }
    }
    None
}

pub fn strings_table(m: &mut Machine, bundle: Id, name: &str, dir: &str) -> Option<(Id, String)> {
    let bundle = if bundle != NIL { bundle } else { objc::msg_class(m, "NSBundle", "mainBundle", &[]) };
    let last = dir.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let table = match last.strip_suffix(".storyboardc") {
        Some(storyboard) => storyboard.to_string(),
        None => {
            let file = name.rsplit('/').next().unwrap_or(name);
            let file = file.strip_suffix(".nib").unwrap_or(file);
            file.split('~').next().unwrap_or(file).to_string()
        }
    };
    (bundle != NIL && !table.is_empty()).then_some((bundle, table))
}

pub fn instantiate(m: &mut Machine, bytes: &[u8], owner: Id, externals: Vec<(String, Id)>, strings: Option<(Id, String)>) -> Vec<Id> {
    let archive = match coder::parse_archive(bytes) {
        Ok(a) => a,
        Err(e) => m.crash(&format!("cannot load nib: {e}")),
    };
    let c = coder::new_coder(m, "UINibDecoder", archive, owner, externals.clone());
    if let Some((bundle, table)) = &strings {
        coder::set_strings_table(m, c, *bundle, table);
    }
    let objects_arr = coder::decode_object(m, c, "UINibObjectsKey");
    let objects = crate::foundation::array::items_of(m, objects_arr);
    let top_arr = coder::decode_object(m, c, "UINibTopLevelObjectsKey");
    let top = crate::foundation::array::items_of(m, top_arr);
    let conns_arr = coder::decode_object(m, c, "UINibConnectionsKey");
    let conns = crate::foundation::array::items_of(m, conns_arr);
    for conn in conns {
        msg(m, conn, "connect", &[]);
    }
    let proxies: Vec<Id> = std::iter::once(owner).chain(externals.iter().map(|x| x.1)).collect();
    let mut seen = Vec::new();
    for o in objects.iter().chain(top.iter()) {
        if *o == NIL || proxies.contains(o) || seen.contains(o) {
            continue;
        }
        seen.push(*o);
    }
    for o in &seen {
        if responds_to(m, *o, "awakeFromNib") {
            msg(m, *o, "awakeFromNib", &[]);
        }
    }
    let visible_arr = coder::decode_object(m, c, "UINibVisibleWindowsKey");
    if visible_arr != NIL {
        for w in crate::foundation::array::items_of(m, visible_arr) {
            if w != NIL && objc::is_kind_of(m, w, "UIWindow") {
                msg(m, w, "makeKeyAndVisible", &[]);
            }
        }
    }
    let result: Vec<Id> = top.into_iter().filter(|o| *o != NIL && !proxies.contains(o)).collect();
    for o in &result {
        objc::retain(m, *o);
    }
    objc::release(m, c);
    result
}

fn externals_of(m: &mut Machine, options: Id) -> Vec<(String, Id)> {
    if options == NIL {
        return Vec::new();
    }
    let key = crate::foundation::string::new_autoreleased(m, "UINibExternalObjects");
    let ext = msg(m, options, "objectForKey:", &[key]);
    if ext == NIL {
        return Vec::new();
    }
    let keys_arr = msg(m, ext, "allKeys", &[]);
    let keys = crate::foundation::array::items_of(m, keys_arr);
    keys.into_iter()
        .map(|k| {
            let v = msg(m, ext, "objectForKey:", &[k]);
            (to_rust(m, k), v)
        })
        .collect()
}

fn autoreleased_array(m: &mut Machine, items: Vec<Id>) -> Id {
    let a = crate::foundation::array::new_array_autoreleased(m, &items);
    for o in items {
        objc::release(m, o);
    }
    a
}

pub fn load_into_owner_from(m: &mut Machine, bundle: Id, name: &str, dir: &str, owner: Id, externals: Vec<(String, Id)>) -> bool {
    let base = crate::foundation::bundle::resource_root(m, bundle);
    let Some(bytes) = nib_bytes_under(m, &base, name, dir) else {
        return false;
    };
    let strings = strings_table(m, bundle, name, dir);
    let objs = instantiate(m, &bytes, owner, externals, strings);
    for o in objs {
        objc::release(m, o);
    }
    true
}


pub fn load_main_nib(m: &mut Machine, name: &str, owner: Id) {
    let Some(bytes) = nib_bytes(m, name) else {
        m.crash(&format!("main nib {name} (NSMainNibFile) was not found in the bundle"));
    };
    let strings = strings_table(m, NIL, name, "");
    let objs = instantiate(m, &bytes, owner, Vec::new(), strings);
    m.fw.uikit.main_nib_objects.extend(objs);
}

pub fn bundle_load_nib(m: &mut Machine) {
    let (this, _sel, name, owner, options): (Id, Sel, Id, Id, Id) = m.args();
    let n = to_rust(m, name);
    let base = crate::foundation::bundle::resource_root(m, this);
    let Some(bytes) = nib_bytes_under(m, &base, &n, "") else {
        let reason = format!("Could not load NIB in bundle with name '{n}'");
        objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
    };
    let ext = externals_of(m, options);
    let strings = strings_table(m, this, &n, "");
    let objs = instantiate(m, &bytes, owner, ext, strings);
    let r = autoreleased_array(m, objs);
    m.ret_u32(r);
}

fn nib_with_name(m: &mut Machine) {
    let (cls, _sel, name, bundle): (Id, Sel, Id, Id) = m.args();
    let n = to_rust(m, name);
    let base = crate::foundation::bundle::resource_root(m, bundle);
    let Some(bytes) = nib_bytes_under(m, &base, &n, "") else {
        m.ret_u32(NIL);
        return;
    };
    let strings = strings_table(m, bundle, &n, "");
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, NibData { bytes, strings });
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn nib_with_data(m: &mut Machine) {
    let (cls, _sel, data, _bundle): (Id, Sel, Id, Id) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, data);
    let o = objc::alloc_object(m, cls);
    m.objc.set_host(o, NibData { bytes, strings: None });
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn nib_instantiate(m: &mut Machine) {
    let (this, _sel, owner, options): (Id, Sel, Id, Id) = m.args();
    let Some((bytes, strings)) = m.objc.host::<NibData>(this).map(|d| (d.bytes.clone(), d.strings.clone())) else {
        m.crash("-[UINib instantiateWithOwner:options:] on an uninitialised UINib");
    };
    let ext = externals_of(m, options);
    let objs = instantiate(m, &bytes, owner, ext, strings);
    let r = autoreleased_array(m, objs);
    m.ret_u32(r);
}

fn retained(m: &mut Machine, c: Id, key: &str) -> Id {
    let o = coder::decode_object(m, c, key);
    objc::retain(m, o)
}

pub fn decode_view(m: &mut Machine, this: Id, c: Id) {
    let b = coder::decode_rect(m, c, "UIBounds");
    let center = coder::decode_point(m, c, "UICenter");
    view::init_view(m, this, Rect::new(center.x - b.w / 2.0, center.y - b.h / 2.0, b.w, b.h));
    let transform = coder::decode_transform(m, c, "UITransform");
    let background = retained(m, c, "UIBackgroundColor");
    let opaque = coder::decode_bool(m, c, "UIOpaque");
    let hidden = coder::decode_bool(m, c, "UIHidden");
    let alpha = if coder::value(m, c, "UIAlpha").is_some() { coder::decode_f64(m, c, "UIAlpha") as f32 } else { 1.0 };
    let mask = coder::decode_int(m, c, "UIAutoresizingMask") as u32;
    let autoresizes = coder::value(m, c, "UIAutoresizeSubviews").is_none() || coder::decode_bool(m, c, "UIAutoresizeSubviews");
    let clips = coder::decode_bool(m, c, "UIClipsToBounds");
    let mode = coder::decode_int(m, c, "UIContentMode") as i32;
    let tag = coder::decode_int(m, c, "UITag") as i32;
    let interaction = !coder::decode_bool(m, c, "UIUserInteractionDisabled");
    let multitouch = coder::decode_bool(m, c, "UIMultipleTouchEnabled");
    if let Some(d) = m.objc.host_mut::<ViewData>(this) {
        d.bounds = Rect::new(b.x, b.y, b.w, b.h);
        d.transform = transform;
        d.background = background;
        d.opaque = opaque;
        d.hidden = hidden;
        d.alpha = alpha;
        d.autoresizing = mask;
        d.autoresizes = autoresizes;
        d.clips = clips;
        d.content_mode = mode;
        d.tag = tag;
        d.interaction = interaction;
        d.multitouch = multitouch;
    }
    let subs_arr = coder::decode_object(m, c, "UISubviews");
    let subs = crate::foundation::array::items_of(m, subs_arr);
    for s in subs {
        if s != NIL {
            view::add_subview(m, this, s);
        }
    }
    super::layout::decode_view_layout(m, this, c);
}

pub fn view_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_view(m, this, c);
    m.ret_u32(this);
}

pub fn window_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_view(m, this, c);
    if coder::decode_bool(m, c, "UIResizesToFullScreen") {
        view::set_frame(m, this, super::screen_bounds());
    }
    m.ret_u32(this);
}

pub fn label_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_view(m, this, c);
    let text = coder::decode_object(m, c, "UIText");
    let text = if text == NIL { NIL } else { msg(m, text, "copy", &[]) };
    let font = retained(m, c, "UIFont");
    let color = retained(m, c, "UITextColor");
    let align = coder::decode_int(m, c, "UITextAlignment") as i32;
    let lines = if coder::value(m, c, "UINumberOfLines").is_some() { coder::decode_int(m, c, "UINumberOfLines") as i32 } else { 1 };
    super::label::set_label_fields(m, this, text, font, color, align, lines);
    if let Some(d) = m.objc.host_mut::<ViewData>(this) {
        d.content_mode = 3;
    }
    m.ret_u32(this);
}

fn decode_control(m: &mut Machine, this: Id, c: Id) {
    decode_view(m, this, c);
    let enabled = !coder::decode_bool(m, c, "UIDisabled");
    let selected = coder::decode_bool(m, c, "UISelected");
    let highlighted = coder::decode_bool(m, c, "UIHighlighted");
    super::controls::set_control_state(m, this, enabled, selected, highlighted);
}

pub fn control_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_control(m, this, c);
    m.ret_u32(this);
}

pub fn button_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_control(m, this, c);
    let rounded = objc::is_kind_of(m, this, "UIRoundedRectButton");
    let ty = if coder::value(m, c, "UIButtonType").is_some() { coder::decode_int(m, c, "UIButtonType") as i32 } else if rounded { 1 } else { 0 };
    let content = coder::decode_object(m, c, "UIButtonStatefulContent");
    let mut states = Vec::new();
    if content != NIL {
        let keys_arr = msg(m, content, "allKeys", &[]);
        for k in crate::foundation::array::items_of(m, keys_arr) {
            let state = msg(m, k, "unsignedIntValue", &[]);
            let v = msg(m, content, "objectForKey:", &[k]);
            if let Some(d) = m.objc.host::<ButtonContentData>(v) {
                states.push((state, d.title, d.image, d.background, d.title_color));
            }
        }
    }
    let font = coder::decode_object(m, c, "UIFont");
    super::controls::set_button_contents(m, this, ty, &states, font);
    m.ret_u32(this);
}

fn button_content_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let d = ButtonContentData {
        title: retained(m, c, "UITitle"),
        image: retained(m, c, "UIImage"),
        background: retained(m, c, "UIBackgroundImage"),
        title_color: retained(m, c, "UITitleColor"),
        shadow_color: retained(m, c, "UIShadowColor"),
    };
    m.objc.set_host(this, d);
    m.ret_u32(this);
}

fn button_content_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ButtonContentData>(this) {
        let all = [d.title, d.image, d.background, d.title_color, d.shadow_color];
        crate::foundation::util::release_all(m, &all);
    }
    free_object(m, this);
}

pub fn image_view_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_view(m, this, c);
    let img = coder::decode_object(m, c, "UIImage");
    let hi = coder::decode_object(m, c, "UIHighlightedImage");
    if img != NIL {
        msg(m, this, "setImage:", &[img]);
    }
    if hi != NIL {
        msg(m, this, "setHighlightedImage:", &[hi]);
    }
    m.ret_u32(this);
}

pub fn spinner_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    decode_view(m, this, c);
    let style = coder::decode_int(m, c, "UIActivityIndicatorViewStyle") as i32;
    let animating = coder::decode_bool(m, c, "UIAnimating");
    let hides = coder::value(m, c, "UIHidesWhenStopped").is_none() || coder::decode_bool(m, c, "UIHidesWhenStopped");
    super::spinner::set_spinner_state(m, this, style, animating, hides);
    m.ret_u32(this);
}

fn image_placeholder_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let name = coder::decode_object(m, c, "UIResourceName");
    free_object(m, this);
    let img = if name == NIL { NIL } else { objc::msg_class(m, "UIImage", "imageNamed:", &[name]) };
    let r = objc::retain(m, img);
    m.ret_u32(r);
}

pub fn color_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let a = coder::decode_f64(m, c, "UIAlpha") as f32;
    let data = if coder::value(m, c, "UIRed").is_some() {
        ColorData {
            r: coder::decode_f64(m, c, "UIRed") as f32,
            g: coder::decode_f64(m, c, "UIGreen") as f32,
            b: coder::decode_f64(m, c, "UIBlue") as f32,
            a,
        }
    } else {
        let w = coder::decode_f64(m, c, "UIWhite") as f32;
        ColorData { r: w, g: w, b: w, a }
    };
    m.objc.set_host(this, data);
    m.ret_u32(this);
}

pub fn font_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let name = coder::decode_string(m, c, "UIFontName").unwrap_or_else(|| "Helvetica".to_string());
    let size = coder::decode_f64(m, c, "UIFontPointSize") as f32;
    let traits = coder::decode_int(m, c, "UIFontTraits");
    let bold = traits & 2 != 0 || name.contains("Bold");
    m.objc.set_host(this, FontData { size: if size > 0.0 { size } else { 12.0 }, bold, name });
    m.ret_u32(this);
}

fn proxy_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let ident = coder::decode_string(m, c, "UIProxiedObjectIdentifier").unwrap_or_default();
    free_object(m, this);
    let target = match ident.as_str() {
        "IBFilesOwner" => coder::owner(m, c),
        "IBFirstResponder" => NIL,
        other => match coder::external(m, c, other) {
            Some(o) => o,
            None => {
                let reason = format!("This coder is expecting the replaced object {other} to be returned from UIProxyObject initWithCoder:");
                objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
            }
        },
    };
    let r = objc::retain(m, target);
    m.ret_u32(r);
}

fn class_swapper_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let name = coder::decode_string(m, c, "UIClassName").unwrap_or_default();
    let original = coder::decode_string(m, c, "UIOriginalClassName").unwrap_or_default();
    free_object(m, this);
    let cls = match m.objc.class_named(&name).or_else(|| m.objc.class_named(&original)) {
        Some(c) => c,
        None => m.crash(&format!("nib references class {name} (originally {original}) which does not exist")),
    };
    let o = msg(m, cls, "alloc", &[]);
    coder::replace_current(m, c, o);
    let r = if original == "UICustomObject" { msg(m, o, "init", &[]) } else { msg(m, o, "initWithCoder:", &[c]) };
    m.ret_u32(r);
}

fn connection_init(m: &mut Machine, event: bool) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let source = coder::decode_object(m, c, "UISource");
    let destination = coder::decode_object(m, c, "UIDestination");
    let label = coder::decode_string(m, c, "UILabel").unwrap_or_default();
    let mask = coder::decode_int(m, c, "UIEventMask") as u32;
    m.objc.set_host(this, ConnectionData { source, destination, label, mask, event });
    m.ret_u32(this);
}

fn generic_connection_init_with_coder(m: &mut Machine) {
    let (_this, _sel, c): (Id, Sel, Id) = m.args();
    let event = coder::contains_key(m, c, "UIEventMask");
    connection_init(m, event)
}

fn outlet_init_with_coder(m: &mut Machine) {
    connection_init(m, false)
}

fn event_init_with_coder(m: &mut Machine) {
    connection_init(m, true)
}

fn connection_connect(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let Some((source, dest, label, mask, event)) =
        m.objc.host::<ConnectionData>(this).map(|d| (d.source, d.destination, d.label.clone(), d.mask, d.event))
    else {
        return;
    };
    if source == NIL {
        return;
    }
    if event {
        let s = objc::sel(m, &label);
        if !responds_to(m, source, "addTarget:action:forControlEvents:") && responds_to(m, source, "setAction:") {
            msg(m, source, "setTarget:", &[dest]);
            msg(m, source, "setAction:", &[s]);
            return;
        }
        msg(m, source, "addTarget:action:forControlEvents:", &[dest, s, mask]);
    } else {
        let key = crate::foundation::string::new_autoreleased(m, &label);
        msg(m, source, "setValue:forKey:", &[dest, key]);
    }
}

pub fn vc_init_with_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let nib = coder::decode_object(m, c, "UINibName");
    let nib = if nib == NIL { NIL } else { msg(m, nib, "copy", &[]) };
    let title = coder::decode_object(m, c, "UITitle");
    let title = if title == NIL { NIL } else { msg(m, title, "copy", &[]) };
    m.objc.set_host(this, view::ControllerData { view: NIL, nib_name: nib, title, nib_bundle: NIL, nib_view_pending: false });
    super::controller::links(m, this).full_screen = coder::decode_bool(m, c, "UIWantsFullScreenLayout");
    super::storyboard::decode_controller(m, this, c);
    let v = coder::decode_object(m, c, "UIView");
    if v != NIL {
        view::set_vc_view(m, this, v);
        if let Some(d) = m.objc.host_mut::<view::ControllerData>(this) {
            d.nib_view_pending = true;
        }
    }
    m.ret_u32(this);
}

pub fn controller_nib_name(m: &mut Machine, vc: Id) -> Option<String> {
    let cls = isa(m, vc);
    let cls_name = m.objc.class_name(cls).to_string();
    if nib_bytes(m, &cls_name).is_some() {
        return Some(cls_name);
    }
    let stripped = cls_name.strip_suffix("Controller")?;
    if nib_bytes(m, stripped).is_some() {
        return Some(stripped.to_string());
    }
    None
}

fn connection_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UINib",
        superclass: Some("NSObject"),
        class_methods: &[("nibWithNibName:bundle:", nib_with_name), ("nibWithData:bundle:", nib_with_data)],
        instance_methods: &[("instantiateWithOwner:options:", nib_instantiate)],
    },
    ClassTemplate {
        name: "UIProxyObject",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", proxy_init_with_coder)],
    },
    ClassTemplate {
        name: "UIClassSwapper",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", class_swapper_init_with_coder)],
    },
    ClassTemplate {
        name: "UIImageNibPlaceholder",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", image_placeholder_init_with_coder)],
    },
    ClassTemplate {
        name: "UIButtonContent",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", button_content_init_with_coder), ("dealloc", button_content_dealloc)],
    },
    ClassTemplate {
        name: "UIRuntimeConnection",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", generic_connection_init_with_coder), ("connect", connection_connect), ("dealloc", connection_dealloc)],
    },
    ClassTemplate {
        name: "UIRuntimeOutletConnection",
        superclass: Some("UIRuntimeConnection"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", outlet_init_with_coder)],
    },
    ClassTemplate {
        name: "UIRuntimeEventConnection",
        superclass: Some("UIRuntimeConnection"),
        class_methods: &[],
        instance_methods: &[("initWithCoder:", event_init_with_coder)],
    },
    ClassTemplate {
        name: "UIRoundedRectButton",
        superclass: Some("UIButton"),
        class_methods: &[],
        instance_methods: &[],
    },
];

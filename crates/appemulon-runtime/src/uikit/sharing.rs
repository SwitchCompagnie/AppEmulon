use super::{ext, ext_take};
use crate::foundation::error::new_error;
use crate::foundation::string::new_autoreleased;
use crate::objc::{self, msg, msg_class, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const NOT_AVAILABLE: i32 = 1;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PrintController {
    info: Id,
    item: Id,
    items: Id,
    formatter: Id,
    renderer: Id,
    delegate: Id,
    shows_range: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PrintInfo {
    job_name: Id,
    output: i32,
    orientation: i32,
    duplex: i32,
    printer: Id,
}

fn printing_available(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(false);
}

fn shared_print_controller(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(NIL);
}

fn printable_utis(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let s = crate::foundation::set::new_set(m, &[]);
    let r = objc::autorelease(m, s);
    m.ret_u32(r);
}

fn can_print(m: &mut Machine) {
    let (_cls, _sel, _what): (Class, Sel, Id) = m.args();
    m.ret_bool(false);
}

fn controller(m: &mut Machine, this: Id) -> &mut PrintController {
    ext::<PrintController>(m, this)
}

macro_rules! retained_prop {
    ($get:ident, $set:ident, $field:ident, $copy:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = controller(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else if $copy { msg(m, v, "copy", &[]) } else { objc::retain(m, v) };
            let old = std::mem::replace(&mut controller(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

retained_prop!(print_info, set_print_info, info, true);
retained_prop!(printing_item, set_printing_item, item, false);
retained_prop!(printing_items, set_printing_items, items, true);
retained_prop!(print_formatter, set_print_formatter, formatter, false);
retained_prop!(print_page_renderer, set_print_page_renderer, renderer, false);

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = controller(m, this).delegate;
    m.ret_u32(r);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    controller(m, this).delegate = d;
}

fn shows_page_range(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = controller(m, this).shows_range;
    m.ret_bool(r);
}

fn set_shows_page_range(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    controller(m, this).shows_range = v;
}

fn refuse(m: &mut Machine, this: Id, completion: GuestPtr) {
    if completion != 0 {
        let e = new_error(m, "UIPrintErrorDomain", NOT_AVAILABLE, "Printing is not available");
        crate::foundation::runloop::call_block_later(m, completion, &[this, 0, e]);
    }
    m.ret_bool(false);
}

fn present_animated(m: &mut Machine) {
    let (this, _sel, _animated, completion): (Id, Sel, bool, GuestPtr) = m.args();
    refuse(m, this, completion);
}

fn present_from_rect(m: &mut Machine) {
    let (this, _sel, _rect, _view, _animated, completion): (Id, Sel, super::geometry::Rect, Id, bool, GuestPtr) = m.args();
    refuse(m, this, completion);
}

fn present_from_item(m: &mut Machine) {
    let (this, _sel, _item, _animated, completion): (Id, Sel, Id, bool, GuestPtr) = m.args();
    refuse(m, this, completion);
}

fn dismiss_animated(m: &mut Machine) {
    let (_this, _sel, _animated): (Id, Sel, bool) = m.args();
}

fn controller_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PrintController>(m, this) {
        crate::foundation::util::release_all(m, &[d.info, d.item, d.items, d.formatter, d.renderer]);
    }
    object_dealloc(m, this, sel);
}

fn object_dealloc(m: &mut Machine, this: Id, sel: Sel) {
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, sel).unwrap_or(0);
    objc::call_imp(m, imp, &[this, sel]);
}

fn info(m: &mut Machine, this: Id) -> &mut PrintInfo {
    ext::<PrintInfo>(m, this)
}

fn new_info(m: &mut Machine, cls: Class) -> Id {
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    let app = super::app::display_name(m);
    let name = crate::foundation::string::new_string(m, &app);
    info(m, o).job_name = name;
    o
}

fn print_info_class(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = new_info(m, cls);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn number_for(m: &mut Machine, dict: Id, key: &str) -> Option<i32> {
    let v = crate::foundation::dictionary::get_str(m, dict, key);
    (v != NIL).then(|| msg(m, v, "intValue", &[]) as i32)
}

fn print_info_with_dictionary(m: &mut Machine) {
    let (cls, _sel, dict): (Class, Sel, Id) = m.args();
    let o = new_info(m, cls);
    if dict != NIL {
        let name = crate::foundation::dictionary::get_str(m, dict, "jobName");
        if name != NIL {
            let name = msg(m, name, "copy", &[]);
            let old = std::mem::replace(&mut info(m, o).job_name, name);
            objc::release(m, old);
        }
        let printer = crate::foundation::dictionary::get_str(m, dict, "printerID");
        if printer != NIL {
            info(m, o).printer = msg(m, printer, "copy", &[]);
        }
        let output = number_for(m, dict, "outputType");
        let orientation = number_for(m, dict, "orientation");
        let duplex = number_for(m, dict, "duplex");
        let d = info(m, o);
        d.output = output.unwrap_or(d.output);
        d.orientation = orientation.unwrap_or(d.orientation);
        d.duplex = duplex.unwrap_or(d.duplex);
    }
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn dictionary_representation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (name, printer, output, orientation, duplex) = {
        let d = info(m, this);
        (d.job_name, d.printer, d.output, d.orientation, d.duplex)
    };
    let mut pairs = Vec::new();
    for (k, v) in [("outputType", output), ("orientation", orientation), ("duplex", duplex)] {
        let key = crate::foundation::string::get_or_constant(m, k);
        let n = crate::objc::msg_class(m, "NSNumber", "numberWithInt:", &[v as u32]);
        pairs.push((key, n));
    }
    for (k, v) in [("jobName", name), ("printerID", printer)] {
        if v != NIL {
            let key = crate::foundation::string::get_or_constant(m, k);
            pairs.push((key, v));
        }
    }
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    let r = objc::autorelease(m, d);
    m.ret_u32(r);
}

macro_rules! info_int {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = info(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            info(m, this).$field = v;
        }
    };
}

info_int!(output_type, set_output_type, output);
info_int!(orientation, set_orientation, orientation);
info_int!(duplex, set_duplex, duplex);

macro_rules! info_string {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = info(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut info(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

info_string!(job_name, set_job_name, job_name);
info_string!(printer_id, set_printer_id, printer);

fn info_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let cls = objc::isa(m, this);
    let o = new_info(m, cls);
    let (name, printer, output, orientation, duplex) = {
        let d = info(m, this);
        (d.job_name, d.printer, d.output, d.orientation, d.duplex)
    };
    let name = objc::retain(m, name);
    let printer = objc::retain(m, printer);
    let d = info(m, o);
    let old = std::mem::replace(&mut d.job_name, name);
    d.printer = printer;
    d.output = output;
    d.orientation = orientation;
    d.duplex = duplex;
    objc::release(m, old);
    m.ret_u32(o);
}

fn info_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PrintInfo>(m, this) {
        crate::foundation::util::release_all(m, &[d.job_name, d.printer]);
    }
    object_dealloc(m, this, sel);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PrintFormatter {
    view: Id,
    start_page: i32,
    max_height: f32,
    max_width: f32,
    insets: super::geometry::Insets,
}

fn formatter(m: &mut Machine, this: Id) -> &mut PrintFormatter {
    ext::<PrintFormatter>(m, this)
}

fn view_print_formatter(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let cls = objc::class_named(m, "UIViewPrintFormatter");
    let f = msg(m, cls, "alloc", &[]);
    let f = msg(m, f, "init", &[]);
    let view = objc::retain(m, this);
    formatter(m, f).view = view;
    let r = objc::autorelease(m, f);
    m.ret_u32(r);
}

fn formatter_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).view;
    m.ret_u32(r);
}

fn formatter_start_page(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).start_page;
    m.ret_i32(r);
}

fn formatter_set_start_page(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    formatter(m, this).start_page = v;
}

fn formatter_max_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).max_height;
    m.ret_f32(r);
}

fn formatter_set_max_height(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    formatter(m, this).max_height = v;
}

fn formatter_max_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = formatter(m, this).max_width;
    m.ret_f32(r);
}

fn formatter_set_max_width(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, f32) = m.args();
    formatter(m, this).max_width = v;
}

fn formatter_insets(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let r = formatter(m, this).insets;
    m.ret_struct(dest, r);
}

fn formatter_set_insets(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, super::geometry::Insets) = m.args();
    formatter(m, this).insets = v;
}

fn formatter_renderer(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn formatter_page_count(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_i32(0);
}

fn formatter_remove_from_renderer(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn formatter_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<PrintFormatter>(m, this) {
        objc::release(m, d.view);
    }
    object_dealloc(m, this, sel);
}

pub const VIEW_METHODS: &[(&str, crate::HostFn)] = &[("viewPrintFormatter", view_print_formatter)];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ItemProvider(Id);

fn operation_super(m: &mut Machine, this: Id, sel: &str) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, "NSOperation");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    objc::call_imp(m, imp, &[this, s]).0
}

fn provider_init(m: &mut Machine) {
    let (this, _sel, placeholder): (Id, Sel, Id) = m.args();
    let r = operation_super(m, this, "init");
    if r != NIL {
        let p = objc::retain(m, placeholder);
        let old = std::mem::replace(&mut ext::<ItemProvider>(m, r).0, p);
        objc::release(m, old);
    }
    m.ret_u32(r);
}

fn provider_placeholder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = ext::<ItemProvider>(m, this).0;
    m.ret_u32(r);
}

fn provider_placeholder_for(m: &mut Machine) {
    let (this, _sel, _controller): (Id, Sel, Id) = m.args();
    let r = ext::<ItemProvider>(m, this).0;
    m.ret_u32(r);
}

fn provider_item(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn provider_activity_type(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_u32(NIL);
}

fn provider_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = ext_take::<ItemProvider>(m, this) {
        objc::release(m, p.0);
    }
    operation_super(m, this, "dealloc");
}

const DOC_ICON_SIZES_PHONE: [(f32, f32); 2] = [(22.0, 29.0), (44.0, 58.0)];
const DOC_ICON_SIZES_PAD: [(f32, f32); 2] = [(64.0, 64.0), (320.0, 320.0)];
const GESTURE_RECOGNIZED: i32 = 3;
const PAGE_EDGE: [u8; 4] = [150, 156, 166, 255];
const PAGE_FLAP: [u8; 4] = [222, 226, 232, 255];
const PAGE_FILL: [u8; 4] = [255, 255, 255, 255];
const PAGE_LINE: [u8; 4] = [190, 196, 206, 255];
const GESTURE_BEGAN: i32 = 1;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
enum MenuAction {
    QuickLook,
    Copy,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct DocumentInteraction {
    url: Id,
    uti: Id,
    name: Id,
    annotation: Id,
    delegate: Id,
    gestures: Id,
    preview: Id,
    presenter: Id,
    menu: Id,
    menu_actions: Vec<MenuAction>,
    chosen: Option<MenuAction>,
}

fn doc(m: &mut Machine, this: Id) -> &mut DocumentInteraction {
    ext::<DocumentInteraction>(m, this)
}

fn doc_delegate_call(m: &mut Machine, this: Id, sel: &str, args: &[u32]) -> Option<u32> {
    let d = doc(m, this).delegate;
    if d == NIL || !objc::responds_to(m, d, sel) {
        return None;
    }
    let mut all = vec![this];
    all.extend_from_slice(args);
    Some(msg(m, d, sel, &all))
}

fn url_extension(m: &mut Machine, url: Id) -> Option<String> {
    if url == NIL {
        return None;
    }
    let e = msg(m, url, "pathExtension", &[]);
    Some(if e == NIL { String::new() } else { crate::foundation::string::to_rust(m, e) })
}

fn tag_list(v: Option<&plist::Value>) -> Vec<String> {
    match v {
        Some(plist::Value::String(s)) => vec![s.clone()],
        Some(plist::Value::Array(a)) => a.iter().filter_map(|x| x.as_string().map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

fn declared_uti(info: &plist::Dictionary, ext: &str) -> Option<String> {
    for key in ["UTExportedTypeDeclarations", "UTImportedTypeDeclarations"] {
        let Some(list) = info.get(key).and_then(|v| v.as_array()) else { continue };
        for decl in list.iter().filter_map(|d| d.as_dictionary()) {
            let tags = decl.get("UTTypeTagSpecification").and_then(|v| v.as_dictionary());
            let exts = tag_list(tags.and_then(|t| t.get("public.filename-extension")));
            if exts.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
                if let Some(id) = decl.get("UTTypeIdentifier").and_then(|v| v.as_string()) {
                    return Some(id.to_string());
                }
            }
        }
    }
    None
}

fn uti_for(info: &plist::Dictionary, ext: &str) -> String {
    if ext.is_empty() {
        return "public.data".to_string();
    }
    declared_uti(info, ext).unwrap_or_else(|| crate::frameworks::security::uti_for_extension(ext))
}

fn document_type<'a>(info: &'a plist::Dictionary, uti: &str, ext: &str) -> Option<&'a plist::Dictionary> {
    let list = info.get("CFBundleDocumentTypes")?.as_array()?;
    list.iter().filter_map(|d| d.as_dictionary()).find(|d| {
        let utis = tag_list(d.get("LSItemContentTypes"));
        let exts = tag_list(d.get("CFBundleTypeExtensions"));
        utis.iter().any(|u| u == uti) || (!ext.is_empty() && exts.iter().any(|e| e == "*" || e.eq_ignore_ascii_case(ext)))
    })
}

fn current_uti(m: &mut Machine, this: Id) -> Option<String> {
    let (uti, url) = {
        let d = doc(m, this);
        (d.uti, d.url)
    };
    if uti != NIL {
        return Some(crate::foundation::string::to_rust(m, uti));
    }
    let ext = url_extension(m, url)?;
    Some(uti_for(&m.bundle.info, &ext))
}

pub fn document_page(w: u32, h: u32, emblem: Option<&super::png::Decoded>) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let unit = (w.min(h) as f32 / 22.0).max(1.0);
    let left = (2.0 * unit).round() as i32;
    let right = w as i32 - left;
    let top = unit.round() as i32;
    let bottom = h as i32 - top;
    let fold = ((right - left) as f32 * 0.3).round() as i32;
    let border = unit.round().max(1.0) as i32;
    let put = |px: &mut Vec<u8>, x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let o = ((y as u32 * w + x as u32) * 4) as usize;
            px[o..o + 4].copy_from_slice(&c);
        }
    };
    for y in top..bottom {
        for x in left..right {
            let dx = right - x;
            let dy = y - top;
            let c = if dx <= fold && dy < fold {
                if dx + dy < fold {
                    continue;
                }
                let edge = dx + dy < fold + border || dy >= fold - border || dx > fold - border;
                if edge { PAGE_EDGE } else { PAGE_FLAP }
            } else {
                let edge = x < left + border || x >= right - border || y < top + border || y >= bottom - border;
                if edge { PAGE_EDGE } else { PAGE_FILL }
            };
            put(&mut px, x, y, c);
        }
    }
    let inner_l = left + (2.0 * unit) as i32;
    let inner_r = right - (2.0 * unit) as i32;
    match emblem {
        Some(icon) => {
            let side = ((inner_r - inner_l).min(bottom - top - fold) as u32).max(1);
            let scaled = super::icon::downscale(icon, side.min(icon.width));
            let n = side.min(icon.width);
            let ox = (left + right - n as i32) / 2;
            let oy = top + fold + ((bottom - top - fold) - n as i32) / 2;
            for y in 0..n {
                for x in 0..n {
                    let o = ((y * n + x) * 4) as usize;
                    let a = scaled[o + 3] as u32;
                    if a == 0 {
                        continue;
                    }
                    let dst = ((((oy + y as i32) as u32) * w + (ox + x as i32) as u32) * 4) as usize;
                    for k in 0..3 {
                        px[dst + k] = ((scaled[o + k] as u32 * a + px[dst + k] as u32 * (255 - a)) / 255) as u8;
                    }
                    px[dst + 3] = 255;
                }
            }
        }
        None => {
            let line = (unit * 0.75).round().max(1.0) as i32;
            let mut y = top + fold + (2.0 * unit) as i32;
            let mut i = 0;
            while y + line < bottom - (2.0 * unit) as i32 {
                let end = if i % 3 == 2 { inner_l + (inner_r - inner_l) * 2 / 3 } else { inner_r };
                for yy in y..y + line {
                    for x in inner_l..end {
                        put(&mut px, x, yy, PAGE_LINE);
                    }
                }
                y += line * 3;
                i += 1;
            }
        }
    }
    px
}

fn image_from_rgba(m: &mut Machine, w: u32, h: u32, rgba: &[u8], scale: f32) -> Option<Id> {
    let cls = objc::class_named(m, "UIImage");
    let o = super::image::image_from_bytes(m, cls, &super::png::encode(w, h, rgba), scale)?;
    Some(objc::autorelease(m, o))
}

fn bundle_image(m: &mut Machine, name: &str) -> Vec<(u32, Id)> {
    let stem = name.strip_suffix(".png").unwrap_or(name).to_string();
    let mut files = vec![name.to_string()];
    for suffix in [".png", "@2x.png", "~iphone.png", "@2x~iphone.png", "~ipad.png", "@2x~ipad.png"] {
        files.push(format!("{stem}{suffix}"));
    }
    files.dedup();
    let cls = objc::class_named(m, "UIImage");
    let mut out = Vec::new();
    for f in files {
        let path = m.bundle.root.join(&f);
        crate::payload::ensure(&path);
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let scale = if f.contains("@2x") { 2.0 } else { 1.0 };
        let Ok(d) = super::image::decode_image(&bytes) else { continue };
        if out.iter().any(|(w, _)| *w == d.width) {
            continue;
        }
        if let Some(img) = super::image::image_from_bytes(m, cls, &bytes, scale) {
            let img = objc::autorelease(m, img);
            out.push((d.width, img));
        }
    }
    out
}

fn document_icons(m: &mut Machine, uti: &str, ext: &str) -> Vec<Id> {
    let info = m.bundle.info.clone();
    let declared = document_type(&info, uti, ext);
    if let Some(t) = declared {
        let mut found = Vec::new();
        for name in tag_list(t.get("CFBundleTypeIconFiles")) {
            for item in bundle_image(m, &name) {
                if !found.iter().any(|(w, _)| *w == item.0) {
                    found.push(item);
                }
            }
        }
        if !found.is_empty() {
            found.sort_by_key(|(w, _)| *w);
            return found.into_iter().map(|(_, i)| i).collect();
        }
    }
    let emblem = if declared.is_some() { super::icon::find_app_icon(m) } else { None };
    let scale = super::screen_scale();
    let sizes = match super::device() {
        super::Device::IPad => DOC_ICON_SIZES_PAD,
        super::Device::IPhone4S => DOC_ICON_SIZES_PHONE,
    };
    let mut out = Vec::new();
    for (w, h) in sizes {
        let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
        let rgba = document_page(pw, ph, emblem.as_ref());
        if let Some(img) = image_from_rgba(m, pw, ph, &rgba, scale) {
            out.push(img);
        }
    }
    out
}

fn doc_class_with_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let o = msg(m, o, "initWithURL:", &[url]);
    let r = objc::autorelease(m, o);
    m.ret_u32(r);
}

fn doc_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = objc::sel(m, "init");
    let cls = objc::class_named(m, "NSObject");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    let r = objc::call_imp(m, imp, &[this, s]).0;
    if r != NIL {
        doc(m, r);
    }
    m.ret_u32(r);
}

fn doc_init_with_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let r = msg(m, this, "init", &[]);
    if r != NIL {
        msg(m, r, "setURL:", &[url]);
    }
    m.ret_u32(r);
}

macro_rules! doc_copied {
    ($get:ident, $set:ident, $field:ident) => {
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut doc(m, this).$field, v);
            objc::release(m, old);
        }
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = doc(m, this).$field;
            m.ret_u32(r);
        }
    };
}

doc_copied!(doc_url, doc_set_url, url);

fn doc_uti(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match current_uti(m, this) {
        Some(u) => new_autoreleased(m, &u),
        None => NIL,
    };
    m.ret_u32(r);
}

fn doc_set_uti(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut doc(m, this).uti, v);
    objc::release(m, old);
}

fn doc_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (name, url) = {
        let d = doc(m, this);
        (d.name, d.url)
    };
    let r = if name != NIL {
        name
    } else if url != NIL {
        msg(m, url, "lastPathComponent", &[])
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn doc_set_name(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut doc(m, this).name, v);
    objc::release(m, old);
}

fn doc_annotation(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = doc(m, this).annotation;
    m.ret_u32(r);
}

fn doc_set_annotation(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = objc::retain(m, v);
    let old = std::mem::replace(&mut doc(m, this).annotation, v);
    objc::release(m, old);
}

fn doc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = doc(m, this).delegate;
    m.ret_u32(r);
}

fn doc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    doc(m, this).delegate = d;
}

fn doc_icons(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let uti = current_uti(m, this).unwrap_or_else(|| "public.data".to_string());
    let url = doc(m, this).url;
    let ext = url_extension(m, url).unwrap_or_default();
    let icons = document_icons(m, &uti, &ext);
    let r = crate::foundation::array::new_array_autoreleased(m, &icons);
    m.ret_u32(r);
}

fn doc_open_in_from_rect(m: &mut Machine) {
    let (_this, _sel, _rect, _view, _animated): (Id, Sel, super::geometry::Rect, Id, bool) = m.args();
    m.ret_bool(false);
}

fn doc_open_in_from_item(m: &mut Machine) {
    let (_this, _sel, _item, _animated): (Id, Sel, Id, bool) = m.args();
    m.ret_bool(false);
}

fn previewable(m: &mut Machine, this: Id) -> bool {
    let url = doc(m, this).url;
    if url == NIL {
        return false;
    }
    msg_class(m, "QLPreviewController", "canPreviewItem:", &[url]) & 0xff != 0
}

fn menu_actions(m: &mut Machine, this: Id) -> Vec<MenuAction> {
    let mut actions = Vec::new();
    let d = doc(m, this).delegate;
    if d != NIL && objc::responds_to(m, d, "documentInteractionControllerViewControllerForPreview:") && previewable(m, this) {
        actions.push(MenuAction::QuickLook);
    }
    let copy = objc::sel(m, "copy:");
    if doc_delegate_call(m, this, "documentInteractionController:canPerformAction:", &[copy]).is_some_and(|r| r & 0xff != 0) {
        actions.push(MenuAction::Copy);
    }
    actions
}

fn present_options(m: &mut Machine, this: Id, show: impl FnOnce(&mut Machine, Id)) -> bool {
    if doc(m, this).menu != NIL {
        return false;
    }
    let actions = menu_actions(m, this);
    if actions.is_empty() {
        return false;
    }
    let sheet = msg_class(m, "UIActionSheet", "alloc", &[]);
    let sheet = msg(m, sheet, "initWithTitle:delegate:cancelButtonTitle:destructiveButtonTitle:otherButtonTitles:", &[NIL, this, NIL, NIL, NIL]);
    for a in &actions {
        let label = match a {
            MenuAction::QuickLook => "Quick Look",
            MenuAction::Copy => "Copy",
        };
        let t = new_autoreleased(m, label);
        msg(m, sheet, "addButtonWithTitle:", &[t]);
    }
    let cancel = new_autoreleased(m, "Cancel");
    let ci = msg(m, sheet, "addButtonWithTitle:", &[cancel]);
    msg(m, sheet, "setCancelButtonIndex:", &[ci]);
    {
        let d = doc(m, this);
        d.menu = sheet;
        d.menu_actions = actions;
        d.chosen = None;
    }
    objc::retain(m, this);
    doc_delegate_call(m, this, "documentInteractionControllerWillPresentOptionsMenu:", &[]);
    show(m, sheet);
    true
}

fn doc_options_from_rect(m: &mut Machine) {
    let (this, _sel, rect, view, animated): (Id, Sel, super::geometry::Rect, Id, bool) = m.args();
    let r = present_options(m, this, |m, sheet| {
        msg(m, sheet, "showFromRect:inView:animated:", &[rect.x.to_bits(), rect.y.to_bits(), rect.w.to_bits(), rect.h.to_bits(), view, animated as u32]);
    });
    m.ret_bool(r);
}

fn doc_options_from_item(m: &mut Machine) {
    let (this, _sel, item, animated): (Id, Sel, Id, bool) = m.args();
    let r = present_options(m, this, |m, sheet| {
        msg(m, sheet, "showFromBarButtonItem:animated:", &[item, animated as u32]);
    });
    m.ret_bool(r);
}

fn doc_sheet_clicked(m: &mut Machine) {
    let (this, _sel, _sheet, index): (Id, Sel, Id, i32) = m.args();
    let d = doc(m, this);
    d.chosen = usize::try_from(index).ok().and_then(|i| d.menu_actions.get(i).copied());
}

fn doc_sheet_dismissed(m: &mut Machine) {
    let (this, _sel, sheet, _index): (Id, Sel, Id, i32) = m.args();
    if doc(m, this).menu != sheet {
        return;
    }
    let chosen = {
        let d = doc(m, this);
        d.menu = NIL;
        d.menu_actions.clear();
        d.chosen.take()
    };
    doc_delegate_call(m, this, "documentInteractionControllerDidDismissOptionsMenu:", &[]);
    match chosen {
        Some(MenuAction::QuickLook) => {
            msg(m, this, "presentPreviewAnimated:", &[1]);
        }
        Some(MenuAction::Copy) => copy_document(m, this),
        None => {}
    }
    objc::release(m, sheet);
    objc::release(m, this);
}

fn copy_document(m: &mut Machine, this: Id) {
    let copy = objc::sel(m, "copy:");
    if doc_delegate_call(m, this, "documentInteractionController:performAction:", &[copy]).is_some_and(|r| r & 0xff != 0) {
        return;
    }
    let url = doc(m, this).url;
    let Some(uti) = current_uti(m, this) else { return };
    let data = msg_class(m, "NSData", "dataWithContentsOfURL:", &[url]);
    if data == NIL {
        return;
    }
    let board = msg_class(m, "UIPasteboard", "generalPasteboard", &[]);
    let kind = new_autoreleased(m, &uti);
    msg(m, board, "setData:forPasteboardType:", &[data, kind]);
}

fn doc_dismiss_menu(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    let sheet = doc(m, this).menu;
    if sheet != NIL {
        let cancel = msg(m, sheet, "cancelButtonIndex", &[]);
        msg(m, sheet, "dismissWithClickedButtonIndex:animated:", &[cancel, animated as u32]);
    }
}

fn doc_present_preview(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    if doc(m, this).preview != NIL || !previewable(m, this) {
        m.ret_bool(false);
        return;
    }
    let vc = doc_delegate_call(m, this, "documentInteractionControllerViewControllerForPreview:", &[]).unwrap_or(NIL);
    if vc == NIL {
        m.ret_bool(false);
        return;
    }
    let ql = msg_class(m, "QLPreviewController", "alloc", &[]);
    let ql = msg(m, ql, "init", &[]);
    msg(m, ql, "setDataSource:", &[this]);
    msg(m, ql, "setDelegate:", &[this]);
    let vc = objc::retain(m, vc);
    {
        let d = doc(m, this);
        d.preview = ql;
        d.presenter = vc;
    }
    objc::retain(m, this);
    doc_delegate_call(m, this, "documentInteractionControllerWillBeginPreview:", &[]);
    msg(m, vc, "presentModalViewController:animated:", &[ql, animated as u32]);
    m.ret_bool(true);
}

fn end_preview(m: &mut Machine, this: Id) {
    let (ql, vc) = {
        let d = doc(m, this);
        (std::mem::take(&mut d.preview), std::mem::take(&mut d.presenter))
    };
    if ql == NIL {
        return;
    }
    msg(m, ql, "setDataSource:", &[NIL]);
    msg(m, ql, "setDelegate:", &[NIL]);
    doc_delegate_call(m, this, "documentInteractionControllerDidEndPreview:", &[]);
    crate::foundation::util::release_all(m, &[ql, vc]);
    objc::release(m, this);
}

fn doc_dismiss_preview(m: &mut Machine) {
    let (this, _sel, animated): (Id, Sel, bool) = m.args();
    let vc = doc(m, this).presenter;
    if vc == NIL {
        return;
    }
    msg(m, vc, "dismissModalViewControllerAnimated:", &[animated as u32]);
    end_preview(m, this);
}

fn doc_preview_count(m: &mut Machine) {
    let (this, _sel, _ql): (Id, Sel, Id) = m.args();
    let r = (doc(m, this).url != NIL) as i32;
    m.ret_i32(r);
}

fn doc_preview_item(m: &mut Machine) {
    let (this, _sel, _ql, index): (Id, Sel, Id, i32) = m.args();
    let r = if index == 0 { doc(m, this).url } else { NIL };
    m.ret_u32(r);
}

fn doc_preview_dismissed(m: &mut Machine) {
    let (this, _sel, ql): (Id, Sel, Id) = m.args();
    if doc(m, this).preview == ql {
        end_preview(m, this);
    }
}

fn doc_gestures(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if doc(m, this).gestures == NIL {
        let tap = msg_class(m, "UITapGestureRecognizer", "alloc", &[]);
        let s = objc::sel(m, "_appemulonPreviewGesture:");
        let tap = msg(m, tap, "initWithTarget:action:", &[this, s]);
        let hold = msg_class(m, "UILongPressGestureRecognizer", "alloc", &[]);
        let s = objc::sel(m, "_appemulonOptionsGesture:");
        let hold = msg(m, hold, "initWithTarget:action:", &[this, s]);
        let list = crate::foundation::array::new_array(m, &[hold, tap]);
        crate::foundation::util::release_all(m, &[tap, hold]);
        doc(m, this).gestures = list;
    }
    let r = doc(m, this).gestures;
    m.ret_u32(r);
}

fn doc_preview_gesture(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    if msg(m, g, "state", &[]) as i32 == GESTURE_RECOGNIZED {
        msg(m, this, "presentPreviewAnimated:", &[1]);
    }
}

fn doc_options_gesture(m: &mut Machine) {
    let (this, _sel, g): (Id, Sel, Id) = m.args();
    if msg(m, g, "state", &[]) as i32 != GESTURE_BEGAN {
        return;
    }
    let view = msg(m, g, "view", &[]);
    if view == NIL {
        return;
    }
    let b = super::view::bounds_of(m, view);
    msg(m, this, "presentOptionsMenuFromRect:inView:animated:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits(), view, 1]);
}

fn doc_dealloc(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    if let Some(d) = ext_take::<DocumentInteraction>(m, this) {
        crate::foundation::util::release_all(m, &[d.url, d.uti, d.name, d.annotation, d.gestures, d.preview, d.presenter, d.menu]);
    }
    object_dealloc(m, this, sel);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIPrintFormatter",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("startPage", formatter_start_page),
            ("setStartPage:", formatter_set_start_page),
            ("maximumContentHeight", formatter_max_height),
            ("setMaximumContentHeight:", formatter_set_max_height),
            ("maximumContentWidth", formatter_max_width),
            ("setMaximumContentWidth:", formatter_set_max_width),
            ("contentInsets", formatter_insets),
            ("setContentInsets:", formatter_set_insets),
            ("perPageContentInsets", formatter_insets),
            ("setPerPageContentInsets:", formatter_set_insets),
            ("printPageRenderer", formatter_renderer),
            ("pageCount", formatter_page_count),
            ("removeFromPrintPageRenderer", formatter_remove_from_renderer),
            ("dealloc", formatter_dealloc),
        ],
    },
    ClassTemplate { name: "UIViewPrintFormatter", superclass: Some("UIPrintFormatter"), class_methods: &[], instance_methods: &[("view", formatter_view)] },
    ClassTemplate {
        name: "UIPrintInteractionController",
        superclass: Some("NSObject"),
        class_methods: &[
            ("isPrintingAvailable", printing_available),
            ("sharedPrintController", shared_print_controller),
            ("printableUTIs", printable_utis),
            ("canPrintURL:", can_print),
            ("canPrintData:", can_print),
        ],
        instance_methods: &[
            ("printInfo", print_info),
            ("setPrintInfo:", set_print_info),
            ("printingItem", printing_item),
            ("setPrintingItem:", set_printing_item),
            ("printingItems", printing_items),
            ("setPrintingItems:", set_printing_items),
            ("printFormatter", print_formatter),
            ("setPrintFormatter:", set_print_formatter),
            ("printPageRenderer", print_page_renderer),
            ("setPrintPageRenderer:", set_print_page_renderer),
            ("delegate", delegate),
            ("setDelegate:", set_delegate),
            ("showsPageRange", shows_page_range),
            ("setShowsPageRange:", set_shows_page_range),
            ("presentAnimated:completionHandler:", present_animated),
            ("presentFromRect:inView:animated:completionHandler:", present_from_rect),
            ("presentFromBarButtonItem:animated:completionHandler:", present_from_item),
            ("dismissAnimated:", dismiss_animated),
            ("dealloc", controller_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIPrintInfo",
        superclass: Some("NSObject"),
        class_methods: &[("printInfo", print_info_class), ("printInfoWithDictionary:", print_info_with_dictionary)],
        instance_methods: &[
            ("jobName", job_name),
            ("setJobName:", set_job_name),
            ("printerID", printer_id),
            ("setPrinterID:", set_printer_id),
            ("outputType", output_type),
            ("setOutputType:", set_output_type),
            ("orientation", orientation),
            ("setOrientation:", set_orientation),
            ("duplex", duplex),
            ("setDuplex:", set_duplex),
            ("dictionaryRepresentation", dictionary_representation),
            ("copyWithZone:", info_copy),
            ("dealloc", info_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIActivityItemProvider",
        superclass: Some("NSOperation"),
        class_methods: &[],
        instance_methods: &[
            ("initWithPlaceholderItem:", provider_init),
            ("placeholderItem", provider_placeholder),
            ("activityViewControllerPlaceholderItem:", provider_placeholder_for),
            ("item", provider_item),
            ("activityType", provider_activity_type),
            ("dealloc", provider_dealloc),
        ],
    },
    ClassTemplate {
        name: "UIDocumentInteractionController",
        superclass: Some("NSObject"),
        class_methods: &[("interactionControllerWithURL:", doc_class_with_url)],
        instance_methods: &[
            ("init", doc_init),
            ("initWithURL:", doc_init_with_url),
            ("URL", doc_url),
            ("setURL:", doc_set_url),
            ("UTI", doc_uti),
            ("setUTI:", doc_set_uti),
            ("name", doc_name),
            ("setName:", doc_set_name),
            ("annotation", doc_annotation),
            ("setAnnotation:", doc_set_annotation),
            ("delegate", doc_delegate),
            ("setDelegate:", doc_set_delegate),
            ("icons", doc_icons),
            ("gestureRecognizers", doc_gestures),
            ("presentOpenInMenuFromRect:inView:animated:", doc_open_in_from_rect),
            ("presentOpenInMenuFromBarButtonItem:animated:", doc_open_in_from_item),
            ("presentOptionsMenuFromRect:inView:animated:", doc_options_from_rect),
            ("presentOptionsMenuFromBarButtonItem:animated:", doc_options_from_item),
            ("dismissMenuAnimated:", doc_dismiss_menu),
            ("presentPreviewAnimated:", doc_present_preview),
            ("dismissPreviewAnimated:", doc_dismiss_preview),
            ("actionSheet:clickedButtonAtIndex:", doc_sheet_clicked),
            ("actionSheet:didDismissWithButtonIndex:", doc_sheet_dismissed),
            ("numberOfPreviewItemsInPreviewController:", doc_preview_count),
            ("previewController:previewItemAtIndex:", doc_preview_item),
            ("previewControllerDidDismiss:", doc_preview_dismissed),
            ("_appemulonPreviewGesture:", doc_preview_gesture),
            ("_appemulonOptionsGesture:", doc_options_gesture),
            ("dealloc", doc_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::{doc, document_page};
    use crate::objc::{Id, NIL};
    use crate::testbench::Bench;

    fn file_url(b: &mut Bench, path: &str) -> Id {
        let p = b.string(path);
        b.class_msg("NSURL", "fileURLWithPath:", &[p])
    }

    fn string_of(b: &mut Bench, o: Id) -> Option<String> {
        b.string_of(o)
    }

    fn declare(b: &mut Bench, key: &str, value: plist::Value) {
        b.m.bundle.info.insert(key.into(), value);
    }

    #[test]
    fn type_and_name_follow_the_url_until_set() {
        let mut b = Bench::new();
        let url = file_url(&mut b, "/var/mobile/Report.PNG");
        let c = b.class_msg("UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
        let uti = b.msg(c, "UTI", &[]);
        assert_eq!(string_of(&mut b, uti).as_deref(), Some("public.png"));
        let name = b.msg(c, "name", &[]);
        assert_eq!(string_of(&mut b, name).as_deref(), Some("Report.PNG"));
        let other = file_url(&mut b, "/var/mobile/level.weird");
        b.msg(c, "setURL:", &[other]);
        let uti = b.msg(c, "UTI", &[]);
        assert!(string_of(&mut b, uti).is_some_and(|u| u.starts_with("dyn.a")));
        let pdf = b.string("com.adobe.pdf");
        b.msg(c, "setUTI:", &[pdf]);
        let n = b.string("Saved Game");
        b.msg(c, "setName:", &[n]);
        let uti = b.msg(c, "UTI", &[]);
        assert_eq!(string_of(&mut b, uti).as_deref(), Some("com.adobe.pdf"));
        let name = b.msg(c, "name", &[]);
        assert_eq!(string_of(&mut b, name).as_deref(), Some("Saved Game"));
        let empty = b.class_msg("UIDocumentInteractionController", "new", &[]);
        assert_eq!(b.msg(empty, "UTI", &[]), NIL);
        assert_eq!(b.msg(empty, "name", &[]), NIL);
    }

    #[test]
    fn types_exported_by_the_app_name_its_files() {
        let mut b = Bench::new();
        let mut tags = plist::Dictionary::new();
        tags.insert("public.filename-extension".into(), plist::Value::Array(vec!["benchsave".into()]));
        let mut decl = plist::Dictionary::new();
        decl.insert("UTTypeIdentifier".into(), "com.bench.save".into());
        decl.insert("UTTypeTagSpecification".into(), plist::Value::Dictionary(tags));
        declare(&mut b, "UTExportedTypeDeclarations", plist::Value::Array(vec![plist::Value::Dictionary(decl)]));
        let url = file_url(&mut b, "/var/mobile/slot1.BenchSave");
        let c = b.class_msg("UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
        let uti = b.msg(c, "UTI", &[]);
        assert_eq!(string_of(&mut b, uti).as_deref(), Some("com.bench.save"));
    }

    #[test]
    fn undeclared_types_get_generic_document_icons() {
        let mut b = Bench::new();
        let url = file_url(&mut b, "/var/mobile/crash.log");
        let c = b.class_msg("UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
        let icons = b.msg(c, "icons", &[]);
        assert_eq!(b.msg(icons, "count", &[]), 2);
        let expected = match crate::uikit::device() {
            crate::uikit::Device::IPad => super::DOC_ICON_SIZES_PAD,
            crate::uikit::Device::IPhone4S => super::DOC_ICON_SIZES_PHONE,
        };
        for (i, size) in expected.iter().enumerate() {
            let img = b.msg(icons, "objectAtIndex:", &[i as u32]);
            assert_eq!(crate::uikit::image::point_size_pub(&b.m, img), *size);
        }
    }

    #[test]
    fn declared_document_types_use_their_icon_files() {
        let mut b = Bench::new();
        let root = b.m.bundle.root.clone();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("SaveIcon.png"), crate::uikit::png::encode(32, 32, &[200; 32 * 32 * 4])).unwrap();
        std::fs::write(root.join("SaveIcon@2x.png"), crate::uikit::png::encode(64, 64, &[200; 64 * 64 * 4])).unwrap();
        let mut t = plist::Dictionary::new();
        t.insert("CFBundleTypeName".into(), "Save".into());
        t.insert("CFBundleTypeExtensions".into(), plist::Value::Array(vec!["sav".into()]));
        t.insert("CFBundleTypeIconFiles".into(), plist::Value::Array(vec!["SaveIcon.png".into()]));
        declare(&mut b, "CFBundleDocumentTypes", plist::Value::Array(vec![plist::Value::Dictionary(t)]));
        let url = file_url(&mut b, "/var/mobile/game.sav");
        let c = b.class_msg("UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
        let icons = b.msg(c, "icons", &[]);
        assert_eq!(b.msg(icons, "count", &[]), 2);
        for i in 0..2 {
            let img = b.msg(icons, "objectAtIndex:", &[i]);
            assert_eq!(crate::uikit::image::point_size_pub(&b.m, img), (32.0, 32.0));
            let scale = f32::from_bits(b.msg(img, "scale", &[]));
            assert_eq!(scale, (i + 1) as f32);
        }
    }

    #[test]
    fn generic_page_has_a_folded_corner_on_a_transparent_background() {
        let (w, h) = (44, 58);
        let px = document_page(w, h, None);
        let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize].to_vec();
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(w / 2, 45), super::PAGE_FILL.to_vec());
        assert_eq!(at(w / 2, 48), super::PAGE_LINE.to_vec());
        assert_eq!(at(w - 5, 2)[3], 0);
        assert_eq!(at(34, 10), super::PAGE_FLAP.to_vec());
        let emblem = crate::uikit::png::Decoded { width: 8, height: 8, rgba: [255, 0, 0, 255].repeat(64), has_alpha: true, gray: false };
        let px = document_page(w, h, Some(&emblem));
        assert!(px.chunks(4).any(|p| p == [255, 0, 0, 255]));
    }

    fn performer(b: &mut Bench) -> Id {
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchDocumentDelegate");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let imp = crate::libc::thumb_code(&mut b.m, &[0x2001, 0x4770]);
        let s = crate::objc::sel(&mut b.m, "documentInteractionController:canPerformAction:");
        let t = b.cstr("c16@0:4@8:12");
        b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        b.call_u32("_objc_registerClassPair", &[cls]);
        b.class_msg("BenchDocumentDelegate", "new", &[])
    }

    #[test]
    fn menus_only_show_when_something_can_handle_the_file() {
        let mut b = Bench::new();
        let view = b.class_msg("UIView", "new", &[]);
        let url = file_url(&mut b, "/var/mobile/notes.txt");
        let c = b.class_msg("UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
        assert_eq!(b.msg(c, "presentOpenInMenuFromRect:inView:animated:", &[0, 0, 0, 0, view, 1]) & 0xff, 0);
        assert_eq!(b.msg(c, "presentOptionsMenuFromRect:inView:animated:", &[0, 0, 0, 0, view, 1]) & 0xff, 0);
        assert_eq!(b.msg(c, "presentPreviewAnimated:", &[1]) & 0xff, 0);
        let d = performer(&mut b);
        b.msg(c, "setDelegate:", &[d]);
        assert_eq!(b.msg(c, "presentOptionsMenuFromRect:inView:animated:", &[0, 0, 0, 0, view, 1]) & 0xff, 1);
        let sheet = doc(&mut b.m, c).menu;
        assert_ne!(sheet, NIL);
        let shown = b.m.fw.uikit.overlay.queue.iter().find(|p| p.alert == sheet).map(|p| p.buttons.clone());
        assert_eq!(shown, Some(vec!["Copy".to_string(), "Cancel".to_string()]));
        b.msg(c, "dismissMenuAnimated:", &[1]);
        assert_eq!(doc(&mut b.m, c).menu, NIL);
        assert!(!b.m.fw.uikit.overlay.queue.iter().any(|p| p.alert == sheet));
    }

    fn previewer(b: &mut Bench, vc: Id) -> Id {
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchPreviewDelegate");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let n = b.cstr("_ended");
        let ty = b.cstr("@");
        b.call_u32("_class_addIvar", &[cls, n, 4, 2, ty]);
        let methods: [(&str, Vec<u16>, &str); 2] = [
            ("documentInteractionControllerViewControllerForPreview:", vec![0x4800, 0x4770, vc as u16, (vc >> 16) as u16], "@12@0:4@8"),
            ("documentInteractionControllerDidEndPreview:", vec![0x6042, 0x4770], "v12@0:4@8"),
        ];
        for (sel, code, types) in methods {
            let imp = crate::libc::thumb_code(&mut b.m, &code);
            let s = crate::objc::sel(&mut b.m, sel);
            let t = b.cstr(types);
            b.call_u32("_class_addMethod", &[cls, s, imp, t]);
        }
        b.call_u32("_objc_registerClassPair", &[cls]);
        b.class_msg("BenchPreviewDelegate", "new", &[])
    }

    fn find_text_view(b: &mut Bench, v: Id) -> Option<Id> {
        if crate::objc::is_kind_of(&b.m, v, "UITextView") {
            return Some(v);
        }
        let subs = b.msg(v, "subviews", &[]);
        let n = b.msg(subs, "count", &[]);
        (0..n).find_map(|i| {
            let s = b.msg(subs, "objectAtIndex:", &[i]);
            find_text_view(b, s)
        })
    }

    #[test]
    fn preview_shows_the_document_in_quick_look_until_done() {
        let mut b = Bench::new();
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.string_of(home).expect("home");
        let guest = format!("{home}/Documents/notes.txt");
        let host = b.m.fs.resolve(&guest).expect("sandbox path").host;
        std::fs::create_dir_all(host.parent().unwrap()).unwrap();
        std::fs::write(&host, "level 3 unlocked").unwrap();
        let url = file_url(&mut b, &guest);
        let vc = b.class_msg("UIViewController", "new", &[]);
        let d = previewer(&mut b, vc);
        let c = b.class_msg("UIDocumentInteractionController", "interactionControllerWithURL:", &[url]);
        b.msg(c, "setDelegate:", &[d]);
        assert_eq!(b.msg(c, "presentPreviewAnimated:", &[0]) & 0xff, 1);
        let ql = doc(&mut b.m, c).preview;
        assert!(crate::objc::is_kind_of(&b.m, ql, "QLPreviewController"));
        assert_eq!(b.msg(vc, "modalViewController", &[]), ql);
        assert_eq!(b.msg(c, "presentPreviewAnimated:", &[0]) & 0xff, 0);
        let view = b.msg(ql, "view", &[]);
        let text = find_text_view(&mut b, view).expect("text preview");
        let shown = b.msg(text, "text", &[]);
        assert_eq!(b.string_of(shown).as_deref(), Some("level 3 unlocked"));
        b.msg(ql, "_appemulonDone:", &[NIL]);
        assert_eq!(b.read_u32(d + 4), c);
        assert_eq!(doc(&mut b.m, c).preview, NIL);
    }

    #[test]
    fn gesture_recognizers_are_created_once() {
        let mut b = Bench::new();
        let c = b.class_msg("UIDocumentInteractionController", "new", &[]);
        let g = b.msg(c, "gestureRecognizers", &[]);
        assert_eq!(b.msg(g, "count", &[]), 2);
        assert_eq!(b.msg(c, "gestureRecognizers", &[]), g);
        let hold = b.msg(g, "objectAtIndex:", &[0]);
        assert!(crate::objc::is_kind_of(&b.m, hold, "UILongPressGestureRecognizer"));
        let tap = b.msg(g, "objectAtIndex:", &[1]);
        assert!(crate::objc::is_kind_of(&b.m, tap, "UITapGestureRecognizer"));
    }
}

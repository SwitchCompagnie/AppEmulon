use crate::foundation::number::{new_number, number_of, NumberData};
use crate::foundation::string::{get_or_constant, new_string, to_rust};
use crate::frameworks::{cg, DataFn};
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::uikit::geometry::Rect;
use crate::{GuestStruct, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    registered: HashMap<String, Rc<Vec<u8>>>,
    app_faces: Vec<(Rc<Vec<u8>>, Option<String>)>,
    app_fonts_loaded: bool,
    system: [Option<Rc<Vec<u8>>>; 2],
    default_font: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CtFont {
    bytes: Rc<Vec<u8>>,
    size: f32,
    name: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CtDescriptor {
    attrs: Id,
}

const ITALIC: u32 = 1;
const BOLD: u32 = 2;
const EXPANDED: u32 = 1 << 5;
const CONDENSED: u32 = 1 << 6;
const MONOSPACE: u32 = 1 << 10;

pub const K_NAME: &str = "NSFontNameAttribute";
pub const K_FAMILY: &str = "NSFontFamilyAttribute";
pub const K_STYLE: &str = "NSFontFaceAttribute";
pub const K_DISPLAY: &str = "NSFontVisibleNameAttribute";
pub const K_SIZE: &str = "NSFontSizeAttribute";
pub const K_TRAITS: &str = "NSCTFontTraitsAttribute";
pub const K_URL: &str = "NSCTFontFileURLAttribute";
pub const K_MATRIX: &str = "NSFontMatrixAttribute";
pub const K_SYMBOLIC: &str = "NSCTFontSymbolicTrait";
pub const K_WEIGHT: &str = "NSCTFontWeightTrait";
pub const K_WIDTH: &str = "NSCTFontProportionTrait";
pub const K_SLANT: &str = "NSCTFontSlantTrait";
pub const K_CASCADE: &str = "NSCTFontCascadeListAttribute";

const SYSTEM_FONTS: &[(&str, &[&str])] = &[
    ("Helvetica", &["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique", "Helvetica-Light", "Helvetica-LightOblique"]),
    (
        "Helvetica Neue",
        &[
            "HelveticaNeue",
            "HelveticaNeue-Bold",
            "HelveticaNeue-Italic",
            "HelveticaNeue-BoldItalic",
            "HelveticaNeue-Light",
            "HelveticaNeue-LightItalic",
            "HelveticaNeue-Medium",
            "HelveticaNeue-UltraLight",
            "HelveticaNeue-UltraLightItalic",
            "HelveticaNeue-CondensedBold",
            "HelveticaNeue-CondensedBlack",
        ],
    ),
    ("Arial", &["ArialMT", "Arial-BoldMT", "Arial-ItalicMT", "Arial-BoldItalicMT"]),
    ("Arial Rounded MT Bold", &["ArialRoundedMTBold"]),
    ("Courier", &["Courier", "Courier-Bold", "Courier-Oblique", "Courier-BoldOblique"]),
    ("Courier New", &["CourierNewPSMT", "CourierNewPS-BoldMT", "CourierNewPS-ItalicMT", "CourierNewPS-BoldItalicMT"]),
    ("Georgia", &["Georgia", "Georgia-Bold", "Georgia-Italic", "Georgia-BoldItalic"]),
    ("Times New Roman", &["TimesNewRomanPSMT", "TimesNewRomanPS-BoldMT", "TimesNewRomanPS-ItalicMT", "TimesNewRomanPS-BoldItalicMT"]),
    ("Verdana", &["Verdana", "Verdana-Bold", "Verdana-Italic", "Verdana-BoldItalic"]),
    ("Trebuchet MS", &["TrebuchetMS", "TrebuchetMS-Bold", "TrebuchetMS-Italic", "Trebuchet-BoldItalic"]),
    ("Marker Felt", &["MarkerFelt-Thin", "MarkerFelt-Wide"]),
    ("Gill Sans", &["GillSans", "GillSans-Bold", "GillSans-Italic", "GillSans-BoldItalic", "GillSans-Light", "GillSans-LightItalic"]),
    ("Futura", &["Futura-Medium", "Futura-MediumItalic", "Futura-CondensedMedium", "Futura-CondensedExtraBold"]),
    ("Avenir", &["Avenir-Book", "Avenir-Roman", "Avenir-Light", "Avenir-Medium", "Avenir-Heavy", "Avenir-Black", "Avenir-Oblique", "Avenir-HeavyOblique"]),
    ("Avenir Next", &["AvenirNext-Regular", "AvenirNext-Medium", "AvenirNext-DemiBold", "AvenirNext-Bold", "AvenirNext-Heavy", "AvenirNext-Italic", "AvenirNext-BoldItalic"]),
    ("Chalkboard SE", &["ChalkboardSE-Light", "ChalkboardSE-Regular", "ChalkboardSE-Bold"]),
    ("Chalkduster", &["Chalkduster"]),
    ("American Typewriter", &["AmericanTypewriter", "AmericanTypewriter-Bold", "AmericanTypewriter-Light", "AmericanTypewriter-Condensed", "AmericanTypewriter-CondensedBold"]),
    ("Noteworthy", &["Noteworthy-Light", "Noteworthy-Bold"]),
    ("Optima", &["Optima-Regular", "Optima-Bold", "Optima-Italic", "Optima-BoldItalic", "Optima-ExtraBlack"]),
    ("Palatino", &["Palatino-Roman", "Palatino-Bold", "Palatino-Italic", "Palatino-BoldItalic"]),
    ("Baskerville", &["Baskerville", "Baskerville-Bold", "Baskerville-Italic", "Baskerville-BoldItalic", "Baskerville-SemiBold"]),
    ("Didot", &["Didot", "Didot-Bold", "Didot-Italic"]),
    ("Cochin", &["Cochin", "Cochin-Bold", "Cochin-Italic", "Cochin-BoldItalic"]),
    ("Copperplate", &["Copperplate", "Copperplate-Bold", "Copperplate-Light"]),
    ("Hoefler Text", &["HoeflerText-Regular", "HoeflerText-Black", "HoeflerText-Italic", "HoeflerText-BlackItalic"]),
    ("Papyrus", &["Papyrus", "Papyrus-Condensed"]),
    ("Zapfino", &["Zapfino"]),
    ("Snell Roundhand", &["SnellRoundhand", "SnellRoundhand-Bold", "SnellRoundhand-Black"]),
    ("Party LET", &["PartyLetPlain"]),
    ("Bradley Hand", &["BradleyHandITCTT-Bold"]),
    ("Menlo", &["Menlo-Regular", "Menlo-Bold", "Menlo-Italic", "Menlo-BoldItalic"]),
];

#[derive(Clone)]
pub struct FontEntry {
    pub ps: String,
    pub family: String,
    pub style: String,
    pub traits: u32,
    pub app: Option<(Rc<Vec<u8>>, Option<String>)>,
}

impl FontEntry {
    fn full(&self) -> String {
        if self.style.eq_ignore_ascii_case("regular") {
            self.family.clone()
        } else {
            format!("{} {}", self.family, self.style)
        }
    }
}

fn split_words(s: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        out.push(c);
    }
    out
}

fn style_from_ps(ps: &str) -> String {
    let Some((_, suffix)) = ps.split_once('-') else {
        return "Regular".to_string();
    };
    let s = suffix.trim_end_matches("PSMT").trim_end_matches("MT").trim_end_matches("PS");
    if s.is_empty() || s == "Regular" || s == "Roman" {
        return "Regular".to_string();
    }
    split_words(s)
}

fn traits_from_style(style: &str, family: &str) -> u32 {
    let mut t = 0;
    for w in style.split(' ') {
        match w {
            "Bold" | "Black" | "Heavy" | "ExtraBold" | "DemiBold" | "SemiBold" | "ExtraBlack" | "Wide" => t |= BOLD,
            "Italic" | "Oblique" | "BoldItalic" | "BoldOblique" => t |= ITALIC,
            "Condensed" | "CondensedBold" | "CondensedBlack" | "CondensedMedium" | "CondensedExtraBold" => t |= CONDENSED,
            "Expanded" => t |= EXPANDED,
            _ => {}
        }
        if w.contains("Bold") || w.contains("Black") {
            t |= BOLD;
        }
        if w.contains("Italic") || w.contains("Oblique") {
            t |= ITALIC;
        }
        if w.contains("Condensed") {
            t |= CONDENSED;
        }
    }
    if family.starts_with("Courier") || family == "Menlo" {
        t |= MONOSPACE;
    }
    t
}

fn face_entry(bytes: &Rc<Vec<u8>>, file: Option<String>) -> Option<FontEntry> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let ps = cg::face_name(&face, ttf_parser::name_id::POST_SCRIPT_NAME).or_else(|| cg::face_name(&face, ttf_parser::name_id::FULL_NAME))?;
    let family = cg::face_name(&face, ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| cg::face_name(&face, ttf_parser::name_id::FAMILY)).unwrap_or_else(|| ps.clone());
    let style = cg::face_name(&face, ttf_parser::name_id::TYPOGRAPHIC_SUBFAMILY).or_else(|| cg::face_name(&face, ttf_parser::name_id::SUBFAMILY)).unwrap_or_else(|| "Regular".to_string());
    let mut traits = traits_from_style(&style, &family);
    if face.is_bold() {
        traits |= BOLD;
    }
    if face.is_italic() || face.is_oblique() {
        traits |= ITALIC;
    }
    if face.is_monospaced() {
        traits |= MONOSPACE;
    }
    Some(FontEntry { ps, family, style, traits, app: Some((bytes.clone(), file)) })
}

fn system_entry(family: &str, ps: &str) -> FontEntry {
    let style = style_from_ps(ps);
    let traits = traits_from_style(&style, family) | if ps.ends_with("Bold") { BOLD } else { 0 };
    FontEntry { ps: ps.to_string(), family: family.to_string(), style, traits, app: None }
}

pub fn catalog(m: &mut Machine) -> Vec<FontEntry> {
    load_app_fonts(m);
    let mut out: Vec<FontEntry> = Vec::new();
    for (b, file) in m.fw.coretext.app_faces.clone() {
        if let Some(e) = face_entry(&b, file) {
            if !out.iter().any(|x| x.ps == e.ps) {
                out.push(e);
            }
        }
    }
    for (family, names) in SYSTEM_FONTS {
        for ps in names.iter() {
            if !out.iter().any(|x| x.ps == *ps) {
                out.push(system_entry(family, ps));
            }
        }
    }
    out
}

fn entry_for_name(m: &mut Machine, name: &str) -> Option<FontEntry> {
    let all = catalog(m);
    all.iter().find(|e| e.ps == name).or_else(|| all.iter().find(|e| e.full() == name)).cloned()
}

fn info_of(m: &mut Machine, name: &str, bytes: &Rc<Vec<u8>>) -> FontEntry {
    if let Some(e) = entry_for_name(m, name) {
        return e;
    }
    let app = m.fw.coretext.app_faces.iter().find(|(b, _)| Rc::ptr_eq(b, bytes)).cloned();
    if let Some((b, file)) = app {
        if let Some(e) = face_entry(&b, file) {
            return FontEntry { ps: name.to_string(), ..e };
        }
    }
    let family = name.split('-').next().unwrap_or(name);
    let family = split_words(family.trim_end_matches("PSMT").trim_end_matches("MT"));
    system_entry(&family, name)
}

fn face_metrics(bytes: &[u8], size: f32) -> (f32, f32, f32) {
    match ttf_parser::Face::parse(bytes, 0) {
        Ok(f) => {
            let s = size / f.units_per_em().max(1) as f32;
            (f.ascender() as f32 * s, -(f.descender() as f32) * s, f.line_gap() as f32 * s)
        }
        Err(_) => (size * 0.8, size * 0.2, 0.0),
    }
}

pub fn metrics(bytes: &[u8], size: f32) -> (f32, f32, f32) {
    face_metrics(bytes, size)
}

fn font_names(bytes: &[u8]) -> Vec<String> {
    let Ok(face) = ttf_parser::Face::parse(bytes, 0) else {
        return Vec::new();
    };
    [ttf_parser::name_id::POST_SCRIPT_NAME, ttf_parser::name_id::FULL_NAME, ttf_parser::name_id::FAMILY]
        .iter()
        .filter_map(|id| cg::face_name(&face, *id))
        .collect()
}

fn register_bytes(m: &mut Machine, bytes: Vec<u8>, file: Option<String>) -> bool {
    let names = font_names(&bytes);
    if names.is_empty() {
        return false;
    }
    let rc = Rc::new(bytes);
    let mut used = false;
    for n in names {
        if let std::collections::hash_map::Entry::Vacant(e) = m.fw.coretext.registered.entry(n) {
            e.insert(rc.clone());
            used = true;
        }
    }
    if used {
        m.fw.coretext.app_faces.push((rc, file));
    }
    true
}

fn load_app_fonts(m: &mut Machine) {
    if m.fw.coretext.app_fonts_loaded {
        return;
    }
    m.fw.coretext.app_fonts_loaded = true;
    let files: Vec<String> = m
        .bundle
        .info
        .get("UIAppFonts")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_string().map(str::to_string)).collect())
        .unwrap_or_default();
    for f in files {
        let path = m.bundle.root.join(&f);
        crate::payload::ensure(&path);
        if let Ok(bytes) = std::fs::read(&path) {
            register_bytes(m, bytes, Some(f));
        }
    }
}

fn system_bytes(m: &mut Machine, bold: bool, name: &str) -> Rc<Vec<u8>> {
    let slot = bold as usize;
    if let Some(b) = &m.fw.coretext.system[slot] {
        return b.clone();
    }
    match crate::uikit::text::font_data(bold) {
        Some(b) => {
            let rc = Rc::new(b.to_vec());
            m.fw.coretext.system[slot] = Some(rc.clone());
            rc
        }
        None => m.crash(&format!("CoreText: no font file is available for {name}")),
    }
}

pub fn font_for_name(m: &mut Machine, name: &str) -> Rc<Vec<u8>> {
    load_app_fonts(m);
    if let Some(b) = m.fw.coretext.registered.get(name) {
        return b.clone();
    }
    let bold = name.contains("Bold") || name.contains("Black") || name.contains("Heavy");
    system_bytes(m, bold, name)
}

fn entry_bytes(m: &mut Machine, e: &FontEntry) -> Rc<Vec<u8>> {
    match &e.app {
        Some((b, _)) => b.clone(),
        None => system_bytes(m, e.traits & BOLD != 0, &e.ps),
    }
}

fn new_ct_font(m: &mut Machine, bytes: Rc<Vec<u8>>, size: f32, name: String) -> Id {
    let cls = objc::class_named(m, "CTFont");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtFont { bytes, size, name });
    o
}

pub fn default_font(m: &mut Machine) -> Id {
    if m.fw.coretext.default_font != NIL {
        return m.fw.coretext.default_font;
    }
    let bytes = font_for_name(m, "Helvetica");
    let o = new_ct_font(m, bytes, 12.0, "Helvetica".to_string());
    m.objc.refcounts.remove(&o);
    m.fw.coretext.default_font = o;
    o
}

fn font_create_with_name(m: &mut Machine) {
    let (name, size, matrix): (Id, f32, GuestPtr) = m.args();
    require_identity(m, matrix, "CTFontCreateWithName");
    let n = if name == NIL { "Helvetica".to_string() } else { to_rust(m, name) };
    let n = entry_for_name(m, &n).map(|e| e.ps).unwrap_or(n);
    let size = if size <= 0.0 { 12.0 } else { size };
    let bytes = font_for_name(m, &n);
    let o = new_ct_font(m, bytes, size, n);
    m.ret_u32(o);
}

fn font_create_ui_font_for_language(m: &mut Machine) {
    let (kind, size, _language): (i32, f32, Id) = m.args();
    let name = match kind {
        1 => "Courier",
        3 | 5 | 7 => "Helvetica-Bold",
        _ => "Helvetica",
    };
    let n = entry_for_name(m, name).map(|e| e.ps).unwrap_or_else(|| name.to_string());
    let size = if size <= 0.0 { 12.0 } else { size };
    let bytes = font_for_name(m, &n);
    let o = new_ct_font(m, bytes, size, n);
    m.ret_u32(o);
}

const FONT_MANAGER_ERROR_DOMAIN: &str = "com.apple.CoreText.CTFontManagerErrorDomain";
const ERR_FILE_NOT_FOUND: i32 = 101;
const ERR_UNRECOGNIZED_FORMAT: i32 = 103;
const ERR_ALREADY_REGISTERED: i32 = 105;

fn write_font_manager_error(m: &mut Machine, err: GuestPtr, code: i32, desc: &str) {
    if err != 0 {
        let e = crate::foundation::error::new_error(m, FONT_MANAGER_ERROR_DOMAIN, code, desc);
        let e = objc::retain(m, e);
        m.mem_mut().write_u32(err, e);
    }
}

fn font_manager_register_graphics_font(m: &mut Machine) {
    let (font, err): (Id, GuestPtr) = m.args();
    let ok = match cg::font_bytes(m, font) {
        Some(b) => register_bytes(m, b, None),
        None => false,
    };
    if !ok {
        write_font_manager_error(m, err, ERR_ALREADY_REGISTERED, "The font could not be registered");
    }
    m.ret_bool(ok);
}

fn font_manager_register_fonts_for_url(m: &mut Machine) {
    let (url, _scope, err): (Id, u32, GuestPtr) = m.args();
    load_app_fonts(m);
    let is_file = url != NIL && msg(m, url, "isFileURL", &[]) & 0xff != 0;
    let data = if is_file { objc::msg_class(m, "NSData", "dataWithContentsOfURL:", &[url]) } else { NIL };
    if data == NIL {
        write_font_manager_error(m, err, ERR_FILE_NOT_FOUND, "The file could not be found");
        m.ret_bool(false);
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    let names = font_names(&bytes);
    let Some(first) = names.first() else {
        write_font_manager_error(m, err, ERR_UNRECOGNIZED_FORMAT, "The file is not a recognized or supported font file format");
        m.ret_bool(false);
        return;
    };
    if m.fw.coretext.registered.contains_key(first) {
        write_font_manager_error(m, err, ERR_ALREADY_REGISTERED, "The file has already been registered in the specified scope");
        m.ret_bool(false);
        return;
    }
    let path = msg(m, url, "path", &[]);
    let path = to_rust(m, path);
    let ok = register_bytes(m, bytes, Some(path));
    m.ret_bool(ok);
}

fn ct_font_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

fn ct_font_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = m.objc.host::<CtFont>(this).map(|f| f.name.clone()).unwrap_or_default();
    let r = crate::foundation::string::new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn ct_font_point_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = m.objc.host::<CtFont>(this).map(|f| f.size).unwrap_or(0.0);
    m.ret_f32(s);
}

pub fn font_of(m: &mut Machine, f: Id) -> (Rc<Vec<u8>>, f32) {
    if f != NIL {
        if let Some(cf) = m.objc.host::<CtFont>(f) {
            return (cf.bytes.clone(), cf.size);
        }
        if let Some(uf) = m.objc.host::<crate::uikit::font::FontData>(f) {
            let (size, bold, name) = (uf.size, uf.bold, uf.name.clone());
            let bytes = if m.fw.coretext.registered.contains_key(&name) {
                font_for_name(m, &name)
            } else {
                font_for_name(m, if bold { "Helvetica-Bold" } else { "Helvetica" })
            };
            return (bytes, size);
        }
        let cls = m.objc.class_name(objc::isa(m, f)).to_string();
        m.crash(&format!("CoreText: a {cls} used as the font attribute is not implemented"));
    }
    let d = default_font(m);
    font_of(m, d)
}

fn require_identity(m: &mut Machine, matrix: GuestPtr, what: &str) {
    if matrix != 0 {
        let t = crate::uikit::geometry::Affine::read(m.mem(), matrix);
        if !t.is_identity() {
            m.crash(&format!("{what} with a non-identity font matrix is not implemented"));
        }
    }
}

fn ct_font(m: &Machine, f: Id) -> (Rc<Vec<u8>>, f32, String) {
    match m.objc.host::<CtFont>(f) {
        Some(x) => (x.bytes.clone(), x.size, x.name.clone()),
        None => m.crash(&format!("{f:#x} is not a CTFont")),
    }
}

fn font_create_with_graphics_font(m: &mut Machine) {
    let (font, size, matrix, _attrs): (Id, f32, GuestPtr, Id) = m.args();
    require_identity(m, matrix, "CTFontCreateWithGraphicsFont");
    let Some(bytes) = cg::font_bytes(m, font) else {
        m.crash(&format!("CTFontCreateWithGraphicsFont with {font:#x}, which is not a CGFont"));
    };
    let name = ttf_parser::Face::parse(&bytes, 0).ok().and_then(|f| cg::face_name(&f, ttf_parser::name_id::POST_SCRIPT_NAME)).unwrap_or_default();
    let size = if size <= 0.0 { 12.0 } else { size };
    let rc = match m.fw.coretext.registered.get(&name) {
        Some(b) if b.as_slice() == bytes.as_slice() => b.clone(),
        _ => Rc::new(bytes),
    };
    let o = new_ct_font(m, rc, size, name);
    m.ret_u32(o);
}

fn font_create_copy_with_attributes(m: &mut Machine) {
    let (font, size, matrix, attrs): (Id, f32, GuestPtr, Id) = m.args();
    require_identity(m, matrix, "CTFontCreateCopyWithAttributes");
    let (bytes, old, name) = ct_font(m, font);
    let size = if size <= 0.0 { old } else { size };
    if attrs != NIL {
        let base = font_descriptor_dict(m, font, size);
        let merged = msg(m, base, "mutableCopy", &[]);
        objc::release(m, base);
        let extra = descriptor_attrs(m, attrs);
        msg(m, merged, "addEntriesFromDictionary:", &[extra]);
        let o = font_from_attrs(m, merged, size);
        objc::release(m, merged);
        m.ret_u32(o);
        return;
    }
    let o = new_ct_font(m, bytes, size, name);
    m.ret_u32(o);
}

fn font_copy_table(m: &mut Machine) {
    let (font, tag, _options): (Id, u32, u32) = m.args();
    let (bytes, _, _) = ct_font(m, font);
    let table = ttf_parser::RawFace::parse(&bytes, 0).ok().and_then(|f| f.table(ttf_parser::Tag(tag)).map(|t| t.to_vec()));
    let r = match table {
        Some(t) => crate::foundation::data::new_data(m, &t),
        None => NIL,
    };
    m.ret_u32(r);
}

fn font_copy_graphics_font(m: &mut Machine) {
    let (font, attrs): (Id, GuestPtr) = m.args();
    if attrs != 0 {
        m.mem_mut().write_u32(attrs, 0);
    }
    let (bytes, _, _) = ct_font(m, font);
    let o = cg::new_font(m, bytes.to_vec());
    m.ret_u32(o);
}

fn font_get_size(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let (_, size, _) = ct_font(m, font);
    m.ret_f32(size);
}

fn font_get_units_per_em(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let (bytes, _, _) = ct_font(m, font);
    let r = ttf_parser::Face::parse(&bytes, 0).map(|f| f.units_per_em() as u32).unwrap_or(1000);
    m.ret_u32(r);
}

fn with_ct_face<T>(m: &Machine, font: Id, f: impl FnOnce(&ttf_parser::Face, f32) -> T) -> T {
    let (bytes, size, _) = ct_font(m, font);
    match ttf_parser::Face::parse(&bytes, 0) {
        Ok(face) => {
            let scale = size / face.units_per_em().max(1) as f32;
            f(&face, scale)
        }
        Err(_) => m.crash(&format!("CTFont {font:#x} holds font data that cannot be parsed")),
    }
}

fn font_get_bounding_box(m: &mut Machine) {
    let (dest, (font,)): (GuestPtr, (Id,)) = m.args_stret();
    let r = with_ct_face(m, font, |face, s| {
        let b = face.global_bounding_box();
        Rect::new(b.x_min as f32 * s, b.y_min as f32 * s, (b.x_max - b.x_min) as f32 * s, (b.y_max - b.y_min) as f32 * s)
    });
    m.ret_struct(dest, r);
}

fn font_get_glyphs_for_characters(m: &mut Machine) {
    let (font, chars, glyphs, count): (Id, GuestPtr, GuestPtr, u32) = m.args();
    let units: Vec<u16> = (0..count).map(|i| m.mem().read_u16(chars + i * 2)).collect();
    let mut ids: Vec<u16> = Vec::new();
    let mut all = true;
    with_ct_face(m, font, |face, _| {
        for c in char::decode_utf16(units.iter().copied()) {
            let (g, n) = match c {
                Ok(c) => (face.glyph_index(c).map(|g| g.0).unwrap_or(0), c.len_utf16()),
                Err(_) => (0, 1),
            };
            all &= g != 0;
            ids.push(g);
            if n == 2 {
                ids.push(0);
            }
        }
    });
    for (i, g) in ids.iter().enumerate().take(count as usize) {
        m.mem_mut().write_u16(glyphs + i as u32 * 2, *g);
    }
    m.ret_bool(all);
}

fn font_get_advances_for_glyphs(m: &mut Machine) {
    let (font, orientation, glyphs, out, count): (Id, u32, GuestPtr, GuestPtr, u32) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let vertical = orientation == 2;
    let adv: Vec<f32> = with_ct_face(m, font, |face, s| {
        ids.iter()
            .map(|g| {
                let id = ttf_parser::GlyphId(*g);
                let a = if vertical { face.glyph_ver_advance(id) } else { face.glyph_hor_advance(id) };
                a.unwrap_or(0) as f32 * s
            })
            .collect()
    });
    if out != 0 {
        for (i, a) in adv.iter().enumerate() {
            let size = if vertical { crate::uikit::geometry::Size { w: 0.0, h: *a } } else { crate::uikit::geometry::Size { w: *a, h: 0.0 } };
            size.write(m.mem_mut(), out + i as u32 * 8);
        }
    }
    m.ret_f64(adv.iter().map(|a| *a as f64).sum());
}

pub fn glyph_rect(face: &ttf_parser::Face, g: u16, s: f32) -> Option<Rect> {
    face.glyph_bounding_box(ttf_parser::GlyphId(g)).map(|b| Rect::new(b.x_min as f32 * s, b.y_min as f32 * s, (b.x_max - b.x_min) as f32 * s, (b.y_max - b.y_min) as f32 * s))
}

pub fn union(a: Option<Rect>, r: Rect) -> Option<Rect> {
    Some(match a {
        None => r,
        Some(t) => {
            let x0 = t.x.min(r.x);
            let y0 = t.y.min(r.y);
            let x1 = (t.x + t.w).max(r.x + r.w);
            let y1 = (t.y + t.h).max(r.y + r.h);
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        }
    })
}

fn font_get_bounding_rects_for_glyphs(m: &mut Machine) {
    let (dest, (font, _orientation, glyphs, out, count)): (GuestPtr, (Id, u32, GuestPtr, GuestPtr, u32)) = m.args_stret();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let rects: Vec<Rect> = with_ct_face(m, font, |face, s| ids.iter().map(|g| glyph_rect(face, *g, s).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))).collect());
    if out != 0 {
        for (i, r) in rects.iter().enumerate() {
            r.write(m.mem_mut(), out + i as u32 * 16);
        }
    }
    let mut total: Option<Rect> = None;
    for r in rects.iter().filter(|r| r.w > 0.0 || r.h > 0.0) {
        total = union(total, *r);
    }
    m.ret_struct(dest, total.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)));
}

fn font_create_for_string(m: &mut Machine) {
    let (font, _string, _loc, _len): (Id, Id, u32, u32) = m.args();
    let (bytes, size, name) = ct_font(m, font);
    let o = new_ct_font(m, bytes, size, name);
    m.ret_u32(o);
}

fn font_info(m: &mut Machine, font: Id) -> FontEntry {
    let (bytes, _, name) = ct_font(m, font);
    info_of(m, &name, &bytes)
}

fn ret_new_string(m: &mut Machine, s: &str) {
    let o = new_string(m, s);
    m.ret_u32(o);
}

fn font_copy_family_name(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let e = font_info(m, font);
    ret_new_string(m, &e.family);
}

fn font_copy_postscript_name(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let e = font_info(m, font);
    ret_new_string(m, &e.ps);
}

fn font_copy_full_name(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let e = font_info(m, font);
    ret_new_string(m, &e.full());
}

fn font_copy_name(m: &mut Machine) {
    let (font, key): (Id, Id) = m.args();
    let e = font_info(m, font);
    let k = to_rust(m, key);
    let v = match k.as_str() {
        "CTFontFamilyName" => Some(e.family.clone()),
        "CTFontSubFamilyName" | "CTFontStyleName" => Some(e.style.clone()),
        "CTFontFullName" | "CTFontUniqueName" => Some(e.full()),
        "CTFontPostScriptName" => Some(e.ps.clone()),
        _ => {
            let (bytes, _, _) = ct_font(m, font);
            let id = match k.as_str() {
                "CTFontCopyrightName" => ttf_parser::name_id::COPYRIGHT_NOTICE,
                "CTFontVersionName" => ttf_parser::name_id::VERSION,
                "CTFontTrademarkName" => ttf_parser::name_id::TRADEMARK,
                "CTFontManufacturerName" => ttf_parser::name_id::MANUFACTURER,
                "CTFontDesignerName" => ttf_parser::name_id::DESIGNER,
                "CTFontDescriptionName" => ttf_parser::name_id::DESCRIPTION,
                "CTFontVendorURLName" => ttf_parser::name_id::VENDOR_URL,
                "CTFontDesignerURLName" => ttf_parser::name_id::DESIGNER_URL,
                "CTFontLicenseName" => ttf_parser::name_id::LICENSE,
                "CTFontLicenseURLName" => ttf_parser::name_id::LICENSE_URL,
                "CTFontSampleTextName" => ttf_parser::name_id::SAMPLE_TEXT,
                "CTFontPostScriptCIDName" => ttf_parser::name_id::POST_SCRIPT_CID,
                other => m.crash(&format!("CTFontCopyName with key {other} is not implemented")),
            };
            ttf_parser::Face::parse(&bytes, 0).ok().and_then(|f| cg::face_name(&f, id))
        }
    };
    match v {
        Some(s) => ret_new_string(m, &s),
        None => m.ret_u32(NIL),
    }
}

fn font_get_symbolic_traits(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let e = font_info(m, font);
    m.ret_u32(e.traits);
}

fn weight_of(e: &FontEntry) -> f32 {
    let s = e.style.as_str();
    if s.contains("UltraLight") || s.contains("Thin") {
        -0.8
    } else if s.contains("Light") {
        -0.4
    } else if s.contains("Medium") {
        0.23
    } else if s.contains("DemiBold") || s.contains("SemiBold") {
        0.3
    } else if s.contains("Black") || s.contains("Heavy") {
        0.62
    } else if e.traits & BOLD != 0 {
        0.4
    } else {
        0.0
    }
}

fn traits_dict(m: &mut Machine, e: &FontEntry) -> Id {
    let pairs = [
        (K_SYMBOLIC, NumberData::UInt(e.traits as u64)),
        (K_WEIGHT, NumberData::Double(weight_of(e) as f64)),
        (K_WIDTH, NumberData::Double(if e.traits & CONDENSED != 0 { -0.2 } else if e.traits & EXPANDED != 0 { 0.2 } else { 0.0 })),
        (K_SLANT, NumberData::Double(if e.traits & ITALIC != 0 { 0.07 } else { 0.0 })),
    ];
    let mut kv = Vec::new();
    let mut made = Vec::new();
    for (k, v) in pairs {
        let key = get_or_constant(m, k);
        let n = new_number(m, v);
        made.push(n);
        kv.push((key, n));
    }
    let d = crate::foundation::dictionary::new_dict(m, &kv);
    for n in made {
        objc::release(m, n);
    }
    d
}

fn font_copy_traits(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let e = font_info(m, font);
    let d = traits_dict(m, &e);
    m.ret_u32(d);
}

fn font_metric(m: &mut Machine, op: impl FnOnce(&ttf_parser::Face, f32) -> f32) {
    let (font,): (Id,) = m.args();
    let v = with_ct_face(m, font, op);
    m.ret_f32(v);
}

fn font_get_ascent(m: &mut Machine) {
    font_metric(m, |f, s| f.ascender() as f32 * s);
}

fn font_get_descent(m: &mut Machine) {
    font_metric(m, |f, s| -(f.descender() as f32) * s);
}

fn font_get_leading(m: &mut Machine) {
    font_metric(m, |f, s| f.line_gap() as f32 * s);
}

fn font_get_underline_position(m: &mut Machine) {
    font_metric(m, |f, s| f.underline_metrics().map(|u| u.position as f32 * s).unwrap_or(-(f.units_per_em() as f32) * 0.1 * s));
}

fn font_get_underline_thickness(m: &mut Machine) {
    font_metric(m, |f, s| f.underline_metrics().map(|u| u.thickness as f32 * s).unwrap_or(f.units_per_em() as f32 * 0.05 * s));
}

fn font_get_cap_height(m: &mut Machine) {
    font_metric(m, |f, s| f.capital_height().map(|v| v as f32 * s).unwrap_or(f.ascender() as f32 * 0.7 * s));
}

fn font_get_x_height(m: &mut Machine) {
    font_metric(m, |f, s| f.x_height().map(|v| v as f32 * s).unwrap_or(f.ascender() as f32 * 0.5 * s));
}

fn font_get_slant_angle(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let v = with_ct_face(m, font, |f, _| f.italic_angle());
    m.ret_f64(v as f64);
}

fn font_get_glyph_count(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let v = with_ct_face(m, font, |f, _| f.number_of_glyphs() as u32);
    m.ret_u32(v);
}

fn font_get_glyph_with_name(m: &mut Machine) {
    let (font, name): (Id, Id) = m.args();
    let n = to_rust(m, name);
    let v = with_ct_face(m, font, |f, _| f.glyph_index_by_name(&n).map(|g| g.0).unwrap_or(0));
    m.ret_u32(v as u32);
}

fn font_draw_glyphs(m: &mut Machine) {
    let (font, glyphs, positions, count, ctx): (Id, GuestPtr, GuestPtr, u32, Id) = m.args();
    let (bytes, size, _) = ct_font(m, font);
    let items: Vec<(u16, f32, f32)> = (0..count).map(|i| (m.mem().read_u16(glyphs + i * 2), m.mem().read_f32(positions + i * 8), m.mem().read_f32(positions + i * 8 + 4))).collect();
    let color = cg::context_fill_rgba(m, ctx);
    cg::fill_glyph_run(m, ctx, &bytes, size, &items, (0.0, 0.0), color);
}

fn number_f32(m: &mut Machine, n: Id) -> Option<f32> {
    number_of(m, n).map(|v| v.as_f64() as f32)
}

fn dict_get(m: &mut Machine, d: Id, key: &str) -> Id {
    if d == NIL {
        return NIL;
    }
    let k = get_or_constant(m, key);
    msg(m, d, "objectForKey:", &[k])
}

fn dict_string(m: &mut Machine, d: Id, key: &str) -> Option<String> {
    let v = dict_get(m, d, key);
    (v != NIL).then(|| to_rust(m, v))
}

fn requested_traits(m: &mut Machine, d: Id) -> Option<u32> {
    let t = dict_get(m, d, K_TRAITS);
    if t == NIL {
        return None;
    }
    let s = dict_get(m, t, K_SYMBOLIC);
    number_of(m, s).map(|v| v.as_f64() as i64 as u32 & 0xffff)
}

fn matches(m: &mut Machine, attrs: Id, e: &FontEntry, keys: Option<Id>) -> bool {
    let wanted = |m: &mut Machine, k: &str| -> bool {
        match keys {
            None => true,
            Some(set) => {
                let key = get_or_constant(m, k);
                msg(m, set, "containsObject:", &[key]) & 0xff != 0
            }
        }
    };
    if wanted(m, K_NAME) {
        if let Some(n) = dict_string(m, attrs, K_NAME) {
            if n != e.ps && n != e.full() {
                return false;
            }
        }
    }
    if wanted(m, K_FAMILY) {
        if let Some(f) = dict_string(m, attrs, K_FAMILY) {
            if !f.eq_ignore_ascii_case(&e.family) {
                return false;
            }
        }
    }
    if wanted(m, K_STYLE) {
        if let Some(s) = dict_string(m, attrs, K_STYLE) {
            if !s.eq_ignore_ascii_case(&e.style) {
                return false;
            }
        }
    }
    if wanted(m, K_DISPLAY) {
        if let Some(s) = dict_string(m, attrs, K_DISPLAY) {
            if s != e.full() {
                return false;
            }
        }
    }
    if wanted(m, K_TRAITS) {
        if let Some(t) = requested_traits(m, attrs) {
            if e.traits & t != t {
                return false;
            }
        }
    }
    true
}

fn matching_entries(m: &mut Machine, attrs: Id, mandatory: Option<Id>) -> Vec<FontEntry> {
    let all = catalog(m);
    let mut out = Vec::new();
    for e in all {
        if matches(m, attrs, &e, mandatory) {
            out.push(e);
        }
    }
    let want = requested_traits(m, attrs).unwrap_or(0);
    out.sort_by_key(|e| ((e.traits & 0xffff) ^ want).count_ones());
    out
}

fn best_entry(m: &mut Machine, attrs: Id) -> Option<FontEntry> {
    let n = dict_string(m, attrs, K_NAME);
    let f = dict_string(m, attrs, K_FAMILY);
    let s = dict_string(m, attrs, K_STYLE);
    let d = dict_string(m, attrs, K_DISPLAY);
    if n.is_none() && f.is_none() && s.is_none() && d.is_none() {
        return None;
    }
    matching_entries(m, attrs, None).into_iter().next()
}

fn descriptor_attrs(m: &Machine, d: Id) -> Id {
    match m.objc.host::<CtDescriptor>(d) {
        Some(x) => x.attrs,
        None => m.crash(&format!("{d:#x} is not a CTFontDescriptor")),
    }
}

fn new_descriptor(m: &mut Machine, attrs: Id) -> Id {
    let cls = objc::class_named(m, "CTFontDescriptor");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CtDescriptor { attrs });
    o
}

fn entry_dict(m: &mut Machine, e: &FontEntry, size: Option<f32>) -> Id {
    let name_k = get_or_constant(m, K_NAME);
    let name_v = new_string(m, &e.ps);
    let mut pairs = vec![(name_k, name_v)];
    let mut made = vec![name_v];
    if let Some(s) = size {
        let k = get_or_constant(m, K_SIZE);
        let v = new_number(m, NumberData::Double(s as f64));
        pairs.push((k, v));
        made.push(v);
    }
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    for o in made {
        objc::release(m, o);
    }
    d
}

fn font_descriptor_dict(m: &mut Machine, font: Id, size: f32) -> Id {
    let e = font_info(m, font);
    entry_dict(m, &e, Some(size))
}

fn font_from_attrs(m: &mut Machine, attrs: Id, size: f32) -> Id {
    let size = if size > 0.0 {
        size
    } else {
        let v = dict_get(m, attrs, K_SIZE);
        number_f32(m, v).filter(|s| *s > 0.0).unwrap_or(12.0)
    };
    let mx = dict_get(m, attrs, K_MATRIX);
    if mx != NIL {
        m.crash("CTFontDescriptor with kCTFontMatrixAttribute is not implemented");
    }
    match best_entry(m, attrs) {
        Some(e) => {
            let bytes = entry_bytes(m, &e);
            new_ct_font(m, bytes, size, e.ps)
        }
        None => {
            let name = dict_string(m, attrs, K_NAME).unwrap_or_else(|| "Helvetica".to_string());
            let bytes = font_for_name(m, &name);
            new_ct_font(m, bytes, size, name)
        }
    }
}

fn descriptor_create_with_attributes(m: &mut Machine) {
    let (attrs,): (Id,) = m.args();
    let d = if attrs == NIL { crate::foundation::dictionary::new_dict(m, &[]) } else { msg(m, attrs, "copy", &[]) };
    let o = new_descriptor(m, d);
    m.ret_u32(o);
}

fn descriptor_create_with_name_and_size(m: &mut Machine) {
    let (name, size): (Id, f32) = m.args();
    let k = get_or_constant(m, K_NAME);
    let mut pairs = vec![(k, name)];
    let mut made = Vec::new();
    if size != 0.0 {
        let sk = get_or_constant(m, K_SIZE);
        let v = new_number(m, NumberData::Double(size as f64));
        pairs.push((sk, v));
        made.push(v);
    }
    let d = crate::foundation::dictionary::new_dict(m, &pairs);
    for o in made {
        objc::release(m, o);
    }
    let o = new_descriptor(m, d);
    m.ret_u32(o);
}

fn descriptor_with_merged(m: &mut Machine, desc: Id, f: impl FnOnce(&mut Machine, Id)) -> Id {
    let attrs = descriptor_attrs(m, desc);
    let merged = msg(m, attrs, "mutableCopy", &[]);
    f(m, merged);
    let d = msg(m, merged, "copy", &[]);
    objc::release(m, merged);
    new_descriptor(m, d)
}

fn descriptor_create_copy_with_attributes(m: &mut Machine) {
    let (desc, extra): (Id, Id) = m.args();
    let o = descriptor_with_merged(m, desc, |m, d| {
        if extra != NIL {
            msg(m, d, "addEntriesFromDictionary:", &[extra]);
        }
    });
    m.ret_u32(o);
}

fn set_key(m: &mut Machine, d: Id, key: &str, value: Id) {
    let k = get_or_constant(m, key);
    msg(m, d, "setObject:forKey:", &[value, k]);
}

fn remove_key(m: &mut Machine, d: Id, key: &str) {
    let k = get_or_constant(m, key);
    msg(m, d, "removeObjectForKey:", &[k]);
}

fn resolved_entry(m: &mut Machine, desc: Id) -> Option<FontEntry> {
    let attrs = descriptor_attrs(m, desc);
    best_entry(m, attrs)
}

fn descriptor_create_copy_with_family(m: &mut Machine) {
    let (desc, family): (Id, Id) = m.args();
    let fam = to_rust(m, family);
    let traits = resolved_entry(m, desc).map(|e| e.traits & 0xffff).unwrap_or(0);
    let all = catalog(m);
    let mut cands: Vec<FontEntry> = all.into_iter().filter(|e| e.family.eq_ignore_ascii_case(&fam)).collect();
    cands.sort_by_key(|e| ((e.traits & 0xffff) ^ traits).count_ones());
    let Some(e) = cands.into_iter().next() else {
        m.ret_u32(NIL);
        return;
    };
    let o = descriptor_with_merged(m, desc, |m, d| {
        remove_key(m, d, K_FAMILY);
        remove_key(m, d, K_STYLE);
        remove_key(m, d, K_DISPLAY);
        let n = new_string(m, &e.ps);
        set_key(m, d, K_NAME, n);
        objc::release(m, n);
    });
    m.ret_u32(o);
}

fn descriptor_create_copy_with_symbolic_traits(m: &mut Machine) {
    let (desc, value, mask): (Id, u32, u32) = m.args();
    let base = resolved_entry(m, desc);
    let current = base.as_ref().map(|e| e.traits).unwrap_or(0);
    let want = (current & !mask) | (value & mask);
    let family = match &base {
        Some(e) => Some(e.family.clone()),
        None => {
            let attrs = descriptor_attrs(m, desc);
            dict_string(m, attrs, K_FAMILY)
        }
    };
    let all = catalog(m);
    let pick = all.into_iter().filter(|e| family.as_ref().is_none_or(|f| e.family.eq_ignore_ascii_case(f))).filter(|e| e.traits & want & 0xffff == want & 0xffff).min_by_key(|e| ((e.traits & 0xffff) ^ (want & 0xffff)).count_ones());
    let Some(e) = pick else {
        m.ret_u32(NIL);
        return;
    };
    let o = descriptor_with_merged(m, desc, |m, d| {
        remove_key(m, d, K_STYLE);
        remove_key(m, d, K_DISPLAY);
        remove_key(m, d, K_TRAITS);
        let n = new_string(m, &e.ps);
        set_key(m, d, K_NAME, n);
        objc::release(m, n);
        let f = new_string(m, &e.family);
        set_key(m, d, K_FAMILY, f);
        objc::release(m, f);
    });
    m.ret_u32(o);
}

fn entry_attribute(m: &mut Machine, e: &FontEntry, key: &str) -> Id {
    match key {
        K_NAME => new_string(m, &e.ps),
        K_FAMILY => new_string(m, &e.family),
        K_STYLE => new_string(m, &e.style),
        K_DISPLAY => new_string(m, &e.full()),
        K_TRAITS => traits_dict(m, e),
        K_URL => match &e.app {
            Some((_, Some(file))) => {
                let path = if file.starts_with('/') { file.clone() } else { format!("{}/{}", m.fs.guest_bundle_path(), file) };
                let u = crate::foundation::url::new_file_url(m, &path);
                objc::retain(m, u)
            }
            Some((_, None)) => NIL,
            None => {
                let bold = e.traits & BOLD != 0;
                let Some(host) = crate::uikit::text::font_path(bold) else {
                    m.crash(&format!("CoreText: no font file is available for {}", e.ps));
                };
                let ext = host.extension().and_then(|x| x.to_str()).unwrap_or("ttf").to_ascii_lowercase();
                let path = format!("/System/Library/Fonts/Cache/{}.{ext}", e.ps);
                m.fs.add_system_file(&path, host.to_path_buf());
                let u = crate::foundation::url::new_file_url(m, &path);
                objc::retain(m, u)
            }
        },
        "NSCTFontFormatAttribute" => {
            let otf = e.app.as_ref().map(|(b, _)| b.starts_with(b"OTTO")).unwrap_or(false);
            new_number(m, NumberData::UInt(if otf { 2 } else { 3 }))
        }
        _ => NIL,
    }
}

fn descriptor_copy_attribute(m: &mut Machine) {
    let (desc, key): (Id, Id) = m.args();
    let attrs = descriptor_attrs(m, desc);
    let v = msg(m, attrs, "objectForKey:", &[key]);
    if v != NIL {
        let r = objc::retain(m, v);
        m.ret_u32(r);
        return;
    }
    let k = to_rust(m, key);
    let r = match resolved_entry(m, desc) {
        Some(e) => entry_attribute(m, &e, &k),
        None => NIL,
    };
    m.ret_u32(r);
}

fn descriptor_copy_attributes(m: &mut Machine) {
    let (desc,): (Id,) = m.args();
    let attrs = descriptor_attrs(m, desc);
    let r = msg(m, attrs, "copy", &[]);
    m.ret_u32(r);
}

fn mandatory_set(m: &mut Machine, keys: Id) -> Option<Id> {
    (keys != NIL).then(|| {
        let s = objc::class_named(m, "NSSet");
        msg(m, s, "setWithSet:", &[keys])
    })
}

fn descriptor_create_matching_descriptors(m: &mut Machine) {
    let (desc, mandatory): (Id, Id) = m.args();
    let attrs = descriptor_attrs(m, desc);
    let set = mandatory_set(m, mandatory);
    let found = matching_entries(m, attrs, set);
    if found.is_empty() {
        m.ret_u32(NIL);
        return;
    }
    let size = dict_get(m, attrs, K_SIZE);
    let size = number_f32(m, size);
    let mut items = Vec::new();
    for e in &found {
        let d = entry_dict(m, e, size);
        items.push(new_descriptor(m, d));
    }
    let arr = crate::foundation::array::new_array(m, &items);
    for o in items {
        objc::release(m, o);
    }
    m.ret_u32(arr);
}

fn descriptor_create_matching_descriptor(m: &mut Machine) {
    let (desc, mandatory): (Id, Id) = m.args();
    let attrs = descriptor_attrs(m, desc);
    let set = mandatory_set(m, mandatory);
    let found = matching_entries(m, attrs, set);
    let Some(e) = found.into_iter().next() else {
        m.ret_u32(NIL);
        return;
    };
    let size = dict_get(m, attrs, K_SIZE);
    let size = number_f32(m, size);
    let d = entry_dict(m, &e, size);
    let o = new_descriptor(m, d);
    m.ret_u32(o);
}

fn font_create_with_font_descriptor(m: &mut Machine) {
    let (desc, size, matrix): (Id, f32, GuestPtr) = m.args();
    require_identity(m, matrix, "CTFontCreateWithFontDescriptor");
    let attrs = descriptor_attrs(m, desc);
    let o = font_from_attrs(m, attrs, size);
    m.ret_u32(o);
}

fn font_copy_font_descriptor(m: &mut Machine) {
    let (font,): (Id,) = m.args();
    let (_, size, _) = ct_font(m, font);
    let d = font_descriptor_dict(m, font, size);
    let o = new_descriptor(m, d);
    m.ret_u32(o);
}

fn font_copy_attribute(m: &mut Machine) {
    let (font, key): (Id, Id) = m.args();
    let k = to_rust(m, key);
    let (_, size, _) = ct_font(m, font);
    let r = if k == K_SIZE {
        new_number(m, NumberData::Double(size as f64))
    } else {
        let e = font_info(m, font);
        entry_attribute(m, &e, &k)
    };
    m.ret_u32(r);
}

fn font_create_copy_with_symbolic_traits(m: &mut Machine) {
    let (font, size, matrix, value, mask): (Id, f32, GuestPtr, u32, u32) = m.args();
    require_identity(m, matrix, "CTFontCreateCopyWithSymbolicTraits");
    let e = font_info(m, font);
    let (_, old, _) = ct_font(m, font);
    let size = if size <= 0.0 { old } else { size };
    let want = ((e.traits & !mask) | (value & mask)) & 0xffff;
    let all = catalog(m);
    let pick = all.into_iter().filter(|x| x.family.eq_ignore_ascii_case(&e.family)).filter(|x| x.traits & want == want).min_by_key(|x| ((x.traits & 0xffff) ^ want).count_ones());
    let r = match pick {
        Some(x) => {
            let bytes = entry_bytes(m, &x);
            new_ct_font(m, bytes, size, x.ps)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn font_create_copy_with_family(m: &mut Machine) {
    let (font, size, matrix, family): (Id, f32, GuestPtr, Id) = m.args();
    require_identity(m, matrix, "CTFontCreateCopyWithFamily");
    let e = font_info(m, font);
    let (_, old, _) = ct_font(m, font);
    let size = if size <= 0.0 { old } else { size };
    let fam = to_rust(m, family);
    let want = e.traits & 0xffff;
    let all = catalog(m);
    let pick = all.into_iter().filter(|x| x.family.eq_ignore_ascii_case(&fam)).min_by_key(|x| ((x.traits & 0xffff) ^ want).count_ones());
    let r = match pick {
        Some(x) => {
            let bytes = entry_bytes(m, &x);
            new_ct_font(m, bytes, size, x.ps)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn descriptor_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(a) = m.objc.host::<CtDescriptor>(this).map(|d| d.attrs) {
        objc::release(m, a);
    }
    free_object(m, this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CTFontCreateWithName", font_create_with_name),
    ("_CTFontCreateUIFontForLanguage", font_create_ui_font_for_language),
    ("_CTFontCreateWithGraphicsFont", font_create_with_graphics_font),
    ("_CTFontCreateCopyWithAttributes", font_create_copy_with_attributes),
    ("_CTFontCreateCopyWithSymbolicTraits", font_create_copy_with_symbolic_traits),
    ("_CTFontCreateCopyWithFamily", font_create_copy_with_family),
    ("_CTFontCreateWithFontDescriptor", font_create_with_font_descriptor),
    ("_CTFontCopyFontDescriptor", font_copy_font_descriptor),
    ("_CTFontCopyAttribute", font_copy_attribute),
    ("_CTFontCopyGraphicsFont", font_copy_graphics_font),
    ("_CTFontCopyTable", font_copy_table),
    ("_CTFontCopyFamilyName", font_copy_family_name),
    ("_CTFontCopyPostScriptName", font_copy_postscript_name),
    ("_CTFontCopyFullName", font_copy_full_name),
    ("_CTFontCopyDisplayName", font_copy_full_name),
    ("_CTFontCopyName", font_copy_name),
    ("_CTFontCopyTraits", font_copy_traits),
    ("_CTFontGetSymbolicTraits", font_get_symbolic_traits),
    ("_CTFontGetSize", font_get_size),
    ("_CTFontGetAscent", font_get_ascent),
    ("_CTFontGetDescent", font_get_descent),
    ("_CTFontGetLeading", font_get_leading),
    ("_CTFontGetUnderlinePosition", font_get_underline_position),
    ("_CTFontGetUnderlineThickness", font_get_underline_thickness),
    ("_CTFontGetCapHeight", font_get_cap_height),
    ("_CTFontGetXHeight", font_get_x_height),
    ("_CTFontGetSlantAngle", font_get_slant_angle),
    ("_CTFontGetGlyphCount", font_get_glyph_count),
    ("_CTFontGetGlyphWithName", font_get_glyph_with_name),
    ("_CTFontGetUnitsPerEm", font_get_units_per_em),
    ("_CTFontGetBoundingBox", font_get_bounding_box),
    ("_CTFontGetGlyphsForCharacters", font_get_glyphs_for_characters),
    ("_CTFontGetAdvancesForGlyphs", font_get_advances_for_glyphs),
    ("_CTFontGetBoundingRectsForGlyphs", font_get_bounding_rects_for_glyphs),
    ("_CTFontCreateForString", font_create_for_string),
    ("_CTFontDrawGlyphs", font_draw_glyphs),
    ("_CTFontManagerRegisterGraphicsFont", font_manager_register_graphics_font),
    ("_CTFontManagerRegisterFontsForURL", font_manager_register_fonts_for_url),
    ("_CTFontDescriptorCreateWithAttributes", descriptor_create_with_attributes),
    ("_CTFontDescriptorCreateWithNameAndSize", descriptor_create_with_name_and_size),
    ("_CTFontDescriptorCreateCopyWithAttributes", descriptor_create_copy_with_attributes),
    ("_CTFontDescriptorCreateCopyWithFamily", descriptor_create_copy_with_family),
    ("_CTFontDescriptorCreateCopyWithSymbolicTraits", descriptor_create_copy_with_symbolic_traits),
    ("_CTFontDescriptorCopyAttribute", descriptor_copy_attribute),
    ("_CTFontDescriptorCopyAttributes", descriptor_copy_attributes),
    ("_CTFontDescriptorCreateMatchingFontDescriptors", descriptor_create_matching_descriptors),
    ("_CTFontDescriptorCreateMatchingFontDescriptor", descriptor_create_matching_descriptor),
];

fn string_cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! ct_strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_cell(m, $v) })*
    };
}

ct_strings! {
    k_name => K_NAME,
    k_family => K_FAMILY,
    k_style => K_STYLE,
    k_display => K_DISPLAY,
    k_size => K_SIZE,
    k_traits => K_TRAITS,
    k_url => K_URL,
    k_matrix => K_MATRIX,
    k_symbolic => K_SYMBOLIC,
    k_weight => K_WEIGHT,
    k_width => K_WIDTH,
    k_slant => K_SLANT,
    k_cascade => K_CASCADE,
    k_format => "NSCTFontFormatAttribute",
    k_n_family => "CTFontFamilyName",
    k_n_subfamily => "CTFontSubFamilyName",
    k_n_style => "CTFontStyleName",
    k_n_full => "CTFontFullName",
    k_n_unique => "CTFontUniqueName",
    k_n_postscript => "CTFontPostScriptName",
    k_n_copyright => "CTFontCopyrightName",
    k_n_version => "CTFontVersionName",
    k_fg_from_context => "CTForegroundColorFromContext",
    k_superscript => "NSSuperScript",
    k_kern => "NSKern",
    k_underline_color => "CTUnderlineColor",
    k_vertical_forms => "CTVerticalForms",
    k_glyph_info => "NSGlyphInfo",
    k_run_delegate => "CTRunDelegate",
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCTFontNameAttribute", k_name),
    ("_kCTFontFamilyNameAttribute", k_family),
    ("_kCTFontStyleNameAttribute", k_style),
    ("_kCTFontDisplayNameAttribute", k_display),
    ("_kCTFontSizeAttribute", k_size),
    ("_kCTFontTraitsAttribute", k_traits),
    ("_kCTFontURLAttribute", k_url),
    ("_kCTFontMatrixAttribute", k_matrix),
    ("_kCTFontSymbolicTrait", k_symbolic),
    ("_kCTFontWeightTrait", k_weight),
    ("_kCTFontWidthTrait", k_width),
    ("_kCTFontSlantTrait", k_slant),
    ("_kCTFontCascadeListAttribute", k_cascade),
    ("_kCTFontFormatAttribute", k_format),
    ("_kCTFontFamilyNameKey", k_n_family),
    ("_kCTFontSubFamilyNameKey", k_n_subfamily),
    ("_kCTFontStyleNameKey", k_n_style),
    ("_kCTFontFullNameKey", k_n_full),
    ("_kCTFontUniqueNameKey", k_n_unique),
    ("_kCTFontPostScriptNameKey", k_n_postscript),
    ("_kCTFontCopyrightNameKey", k_n_copyright),
    ("_kCTFontVersionNameKey", k_n_version),
    ("_kCTForegroundColorFromContextAttributeName", k_fg_from_context),
    ("_kCTSuperscriptAttributeName", k_superscript),
    ("_kCTKernAttributeName", k_kern),
    ("_kCTUnderlineColorAttributeName", k_underline_color),
    ("_kCTVerticalFormsAttributeName", k_vertical_forms),
    ("_kCTGlyphInfoAttributeName", k_glyph_info),
    ("_kCTRunDelegateAttributeName", k_run_delegate),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "CTFont", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("fontName", ct_font_name), ("pointSize", ct_font_point_size), ("dealloc", ct_font_dealloc)] },
    ClassTemplate { name: "CTFontDescriptor", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", descriptor_dealloc)] },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn font_copy_table_returns_sfnt_tables() {
        let mut b = Bench::new();
        let name = b.string("Helvetica");
        let font = b.call_u32("_CTFontCreateWithName", &[name, 12.0f32.to_bits(), 0]);
        assert_ne!(font, 0);
        let head = u32::from_be_bytes(*b"head");
        let t = b.call_u32("_CTFontCopyTable", &[font, head, 0]);
        let bytes = b.data_bytes(t).expect("head table");
        assert_eq!(bytes.len(), 54);
        assert_eq!(&bytes[12..16], &[0x5f, 0x0f, 0x3c, 0xf5]);
        let none = u32::from_be_bytes(*b"zzzz");
        assert_eq!(b.call_u32("_CTFontCopyTable", &[font, none, 0]), 0);
    }

    #[test]
    fn fonts_for_url_are_registered_by_name() {
        let mut b = Bench::new();
        let bytes = crate::uikit::text::font_data(false).expect("system font").to_vec();
        let ps = super::font_names(&bytes).into_iter().next().expect("font name");
        std::fs::create_dir_all(&b.m.bundle.root).unwrap();
        std::fs::write(b.m.bundle.root.join("Custom.ttf"), &bytes).unwrap();
        let path = format!("{}/Custom.ttf", b.m.fs.guest_bundle_path());
        let url = crate::foundation::url::new_file_url(&mut b.m, &path);
        let err = b.alloc(4);
        assert_eq!(b.call_u32("_CTFontManagerRegisterFontsForURL", &[url, 1, err]) & 0xff, 1);
        assert!(b.m.fw.coretext.registered.contains_key(&ps));
        let name = b.string(&ps);
        let font = b.call_u32("_CTFontCreateWithName", &[name, 12.0f32.to_bits(), 0]);
        let created = b.m.objc.host::<super::CtFont>(font).map(|f| f.bytes.clone()).expect("font");
        assert_eq!(created.as_slice(), bytes.as_slice());
        b.write(err, &[0; 4]);
        assert_eq!(b.call_u32("_CTFontManagerRegisterFontsForURL", &[url, 1, err]) & 0xff, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]), 105);
        let missing = format!("{}/Missing.ttf", b.m.fs.guest_bundle_path());
        let missing = crate::foundation::url::new_file_url(&mut b.m, &missing);
        assert_eq!(b.call_u32("_CTFontManagerRegisterFontsForURL", &[missing, 1, err]) & 0xff, 0);
        let e = b.read_u32(err);
        assert_eq!(b.msg(e, "code", &[]), 101);
    }
}

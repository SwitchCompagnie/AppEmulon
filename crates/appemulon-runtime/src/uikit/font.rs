use crate::foundation::string::new_autoreleased;
use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::ClassTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::Machine;
use crate::objc::CategoryTemplate;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct FontData {
    pub size: f32,
    pub bold: bool,
    pub name: String,
}

pub(crate) fn make_font(m: &mut Machine, cls: Class, size: f32, bold: bool, name: &str) -> Id {
    let key = (cls, name.to_string(), size.to_bits(), bold);
    if let Some(f) = m.fw.uikit.font_cache.get(&key) {
        return *f;
    }
    let o = alloc_object(m, cls);
    m.objc.refcounts.remove(&o);
    m.objc.set_host(o, FontData { size, bold, name: name.to_string() });
    m.fw.uikit.font_cache.insert(key, o);
    o
}

fn font_with_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, f32) = m.args();
    let (bold, name) = m.objc.host::<FontData>(this).map(|f| (f.bold, f.name.clone())).unwrap_or((false, "Helvetica".to_string()));
    let cls = objc::isa(m, this);
    let r = make_font(m, cls, size, bold, &name);
    m.ret_u32(r);
}

fn system_font(m: &mut Machine) {
    let (cls, _sel, size): (Class, Sel, f32) = m.args();
    let r = make_font(m, cls, size, false, "Helvetica");
    m.ret_u32(r);
}

fn bold_system_font(m: &mut Machine) {
    let (cls, _sel, size): (Class, Sel, f32) = m.args();
    let r = make_font(m, cls, size, true, "Helvetica-Bold");
    m.ret_u32(r);
}

fn italic_system_font(m: &mut Machine) {
    let (cls, _sel, size): (Class, Sel, f32) = m.args();
    let r = make_font(m, cls, size, false, "Helvetica-Oblique");
    m.ret_u32(r);
}

fn font_with_name(m: &mut Machine) {
    let (cls, _sel, name, size): (Class, Sel, Id, f32) = m.args();
    let n = to_rust(m, name);
    let bold = n.contains("Bold");
    let r = make_font(m, cls, size, bold, &n);
    m.ret_u32(r);
}

fn font_point_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| f.size).unwrap_or(12.0);
    m.ret_f32(r);
}

fn font_line_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| (f.size * 1.2).ceil()).unwrap_or(14.0);
    m.ret_f32(r);
}

fn font_ascender(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| f.size * 0.77).unwrap_or(9.0);
    m.ret_f32(r);
}

fn font_descender(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<FontData>(this).map(|f| -f.size * 0.23).unwrap_or(-3.0);
    m.ret_f32(r);
}

fn font_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let n = m.objc.host::<FontData>(this).map(|f| f.name.clone()).unwrap_or_default();
    let r = new_autoreleased(m, &n);
    m.ret_u32(r);
}

fn family_names(m: &mut Machine) {
    let mut families: Vec<String> = crate::frameworks::coretext::catalog(m).into_iter().map(|e| e.family).collect();
    families.sort();
    families.dedup();
    let items: Vec<Id> = families.iter().map(|f| crate::foundation::string::new_autoreleased(m, f)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn font_names_for_family(m: &mut Machine) {
    let (_cls, _sel, family): (Class, Sel, Id) = m.args();
    let f = to_rust(m, family);
    let names: Vec<String> = crate::frameworks::coretext::catalog(m).into_iter().filter(|e| e.family == f).map(|e| e.ps).collect();
    let items: Vec<Id> = names.iter().map(|n| crate::foundation::string::new_autoreleased(m, n)).collect();
    let r = crate::foundation::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "UIFont",
        superclass: Some("NSObject"),
        class_methods: &[
            ("systemFontOfSize:", system_font),
            ("boldSystemFontOfSize:", bold_system_font),
            ("italicSystemFontOfSize:", italic_system_font),
            ("fontWithName:size:", font_with_name),
            ("familyNames", family_names),
            ("fontNamesForFamilyName:", font_names_for_family),
        ],
        instance_methods: &[
            ("fontWithSize:", font_with_size),
            ("initWithCoder:", super::nib::font_init_with_coder),
            ("pointSize", font_point_size),
            ("lineHeight", font_line_height),
            ("leading", font_line_height),
            ("ascender", font_ascender),
            ("descender", font_descender),
            ("fontName", font_name),
            ("familyName", font_name),
        ],
    },
    ClassTemplate {
        name: "UIFontDescriptor",
        superclass: Some("NSObject"),
        class_methods: &[
            ("fontDescriptorWithName:size:", descriptor_with_name_size),
            ("preferredFontDescriptorWithTextStyle:", preferred_descriptor),
        ],
        instance_methods: &[
            ("fontDescriptorWithSymbolicTraits:", descriptor_with_traits),
            ("fontDescriptorWithSize:", descriptor_with_size),
            ("pointSize", descriptor_point_size),
            ("symbolicTraits", descriptor_traits),
            ("postscriptName", descriptor_postscript_name),
            ("copyWithZone:", descriptor_copy),
        ],
    },
];

const TRAIT_ITALIC: u32 = 1;
const TRAIT_BOLD: u32 = 2;

const TEXT_STYLES: &[(&str, f32, bool)] = &[
    ("UICTFontTextStyleHeadline", 17.0, true),
    ("UICTFontTextStyleBody", 17.0, false),
    ("UICTFontTextStyleSubhead", 15.0, false),
    ("UICTFontTextStyleFootnote", 13.0, false),
    ("UICTFontTextStyleCaption1", 12.0, false),
    ("UICTFontTextStyleCaption2", 11.0, false),
    ("UICTFontTextStyleCallout", 16.0, false),
    ("UICTFontTextStyleTitle1", 28.0, false),
    ("UICTFontTextStyleTitle2", 22.0, false),
    ("UICTFontTextStyleTitle3", 20.0, false),
    ("UICTFontTextStyleLargeTitle", 34.0, false),
];

pub fn text_style_metrics(style: &str) -> (f32, bool) {
    TEXT_STYLES.iter().find(|(n, _, _)| *n == style).map(|(_, s, b)| (*s, *b)).unwrap_or((17.0, false))
}

pub fn traits_of_name(name: &str) -> u32 {
    let mut t = 0;
    if name.contains("Bold") || name.contains("Black") || name.contains("Heavy") {
        t |= TRAIT_BOLD;
    }
    if name.contains("Italic") || name.contains("Oblique") {
        t |= TRAIT_ITALIC;
    }
    t
}

pub fn face_with_traits(faces: &[(String, u32)], family_of: &str, wanted: u32) -> Option<String> {
    let mask = TRAIT_BOLD | TRAIT_ITALIC;
    faces
        .iter()
        .filter(|(ps, t)| *t & mask == wanted & mask && ps.starts_with(family_of))
        .filter(|(ps, _)| !ps.contains("Light") && !ps.contains("Thin") && !ps.contains("Medium") && !ps.contains("Condensed"))
        .min_by_key(|(ps, _)| ps.len())
        .map(|(ps, _)| ps.clone())
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Descriptor {
    name: String,
    size: f32,
    traits: u32,
    text_style: Option<String>,
}

fn new_descriptor(m: &mut Machine, d: Descriptor) -> Id {
    let cls = objc::class_named(m, "UIFontDescriptor");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, d);
    objc::autorelease(m, o)
}

fn descriptor(m: &Machine, d: Id) -> Option<Descriptor> {
    m.objc.host::<Descriptor>(d).cloned()
}

fn name_traits(m: &mut Machine, name: &str) -> u32 {
    crate::frameworks::coretext::catalog(m).into_iter().find(|e| e.ps == name).map(|e| e.traits & (TRAIT_BOLD | TRAIT_ITALIC)).unwrap_or_else(|| traits_of_name(name))
}

fn descriptor_with_name_size(m: &mut Machine) {
    let (_cls, _sel, name, size): (Class, Sel, Id, f32) = m.args();
    let n = if name == crate::objc::NIL { String::new() } else { to_rust(m, name) };
    let traits = name_traits(m, &n);
    let r = new_descriptor(m, Descriptor { name: n, size, traits, text_style: None });
    m.ret_u32(r);
}

fn style_descriptor(style: &str) -> Descriptor {
    let (size, bold) = text_style_metrics(style);
    let name = if bold { "Helvetica-Bold" } else { "Helvetica" };
    Descriptor { name: name.to_string(), size, traits: if bold { TRAIT_BOLD } else { 0 }, text_style: Some(style.to_string()) }
}

fn preferred_descriptor(m: &mut Machine) {
    let (_cls, _sel, style): (Class, Sel, Id) = m.args();
    let s = if style == crate::objc::NIL { String::new() } else { to_rust(m, style) };
    let d = style_descriptor(&s);
    let r = new_descriptor(m, d);
    m.ret_u32(r);
}

fn descriptor_with_traits(m: &mut Machine) {
    let (this, _sel, traits): (Id, Sel, u32) = m.args();
    let Some(d) = descriptor(m, this) else {
        m.ret_u32(crate::objc::NIL);
        return;
    };
    let mask = TRAIT_BOLD | TRAIT_ITALIC;
    if d.traits & mask == traits & mask {
        let r = new_descriptor(m, Descriptor { traits, ..d });
        m.ret_u32(r);
        return;
    }
    let catalog = crate::frameworks::coretext::catalog(m);
    let family = catalog.iter().find(|e| e.ps == d.name).map(|e| e.family.clone());
    let r = match family {
        Some(f) => {
            let faces: Vec<(String, u32)> = catalog.iter().filter(|e| e.family == f).map(|e| (e.ps.clone(), e.traits)).collect();
            let base = d.name.split('-').next().unwrap_or("").to_string();
            match face_with_traits(&faces, &base, traits) {
                Some(ps) => new_descriptor(m, Descriptor { name: ps, size: d.size, traits, text_style: None }),
                None => crate::objc::NIL,
            }
        }
        None => crate::objc::NIL,
    };
    m.ret_u32(r);
}

fn descriptor_with_size(m: &mut Machine) {
    let (this, _sel, size): (Id, Sel, f32) = m.args();
    let r = match descriptor(m, this) {
        Some(d) => new_descriptor(m, Descriptor { size, ..d }),
        None => crate::objc::NIL,
    };
    m.ret_u32(r);
}

fn descriptor_point_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = descriptor(m, this).map(|d| d.size).unwrap_or(0.0);
    m.ret_f32(r);
}

fn descriptor_traits(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = descriptor(m, this).map(|d| d.traits).unwrap_or(0);
    m.ret_u32(r);
}

fn descriptor_postscript_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = match descriptor(m, this) {
        Some(d) => new_autoreleased(m, &d.name),
        None => crate::objc::NIL,
    };
    m.ret_u32(r);
}

fn descriptor_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, Id) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn font_with_descriptor(m: &mut Machine) {
    let (cls, _sel, desc, size): (Class, Sel, Id, f32) = m.args();
    let Some(d) = descriptor(m, desc) else {
        m.ret_u32(crate::objc::NIL);
        return;
    };
    let size = if size > 0.0 { size } else if d.size > 0.0 { d.size } else { 12.0 };
    let r = make_font(m, cls, size, d.traits & TRAIT_BOLD != 0, &d.name);
    m.ret_u32(r);
}

fn preferred_font(m: &mut Machine) {
    let (cls, _sel, style): (Class, Sel, Id) = m.args();
    let s = if style == crate::objc::NIL { String::new() } else { to_rust(m, style) };
    let d = style_descriptor(&s);
    let r = make_font(m, cls, d.size, d.traits & TRAIT_BOLD != 0, &d.name);
    m.ret_u32(r);
}

fn font_descriptor(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (size, bold, name) = m.objc.host::<FontData>(this).map(|f| (f.size, f.bold, f.name.clone())).unwrap_or((12.0, false, "Helvetica".to_string()));
    let traits = name_traits(m, &name) | if bold { TRAIT_BOLD } else { 0 };
    let r = new_descriptor(m, Descriptor { name, size, traits, text_style: None });
    m.ret_u32(r);
}

fn font_label_size(m: &mut Machine) {
    m.ret_f32(17.0);
}

fn font_button_size(m: &mut Machine) {
    m.ret_f32(18.0);
}

fn font_small_size(m: &mut Machine) {
    m.ret_f32(12.0);
}

fn font_system_size(m: &mut Machine) {
    m.ret_f32(14.0);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "UIFont",
        class_methods: &[
            ("labelFontSize", font_label_size),
            ("buttonFontSize", font_button_size),
            ("smallSystemFontSize", font_small_size),
            ("systemFontSize", font_system_size),
            ("fontWithDescriptor:size:", font_with_descriptor),
            ("preferredFontForTextStyle:", preferred_font),
        ],
        instance_methods: &[("fontDescriptor", font_descriptor)],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn symbolic_traits_pick_the_matching_face() {
        let faces: Vec<(String, u32)> = vec![
            ("Helvetica".to_string(), 0),
            ("Helvetica-Bold".to_string(), 2),
            ("Helvetica-Oblique".to_string(), 1),
            ("Helvetica-BoldOblique".to_string(), 3),
            ("Helvetica-Light".to_string(), 0),
        ];
        assert_eq!(super::face_with_traits(&faces, "Helvetica", 2).as_deref(), Some("Helvetica-Bold"));
        assert_eq!(super::face_with_traits(&faces, "Helvetica", 0).as_deref(), Some("Helvetica"));
        assert_eq!(super::face_with_traits(&faces, "Helvetica", 3).as_deref(), Some("Helvetica-BoldOblique"));
        assert!(super::face_with_traits(&faces[..1], "Helvetica", 2).is_none());
        assert_eq!(super::text_style_metrics("UICTFontTextStyleHeadline"), (17.0, true));
    }

    #[test]
    fn italic_system_font_has_an_oblique_name() {
        let mut b = Bench::new();
        let f = b.class_msg("UIFont", "italicSystemFontOfSize:", &[14f32.to_bits()]);
        let n = b.msg(f, "fontName", &[]);
        assert_eq!(b.to_string(n).as_deref(), Some("Helvetica-Oblique"));
    }
}

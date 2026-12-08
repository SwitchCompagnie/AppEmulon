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
    ClassTemplate { name: "UIFontDescriptor", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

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
        class_methods: &[("labelFontSize", font_label_size), ("buttonFontSize", font_button_size), ("smallSystemFontSize", font_small_size), ("systemFontSize", font_system_size)],
        instance_methods: &[],
    },
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn italic_system_font_has_an_oblique_name() {
        let mut b = Bench::new();
        let f = b.class_msg("UIFont", "italicSystemFontOfSize:", &[14f32.to_bits()]);
        let n = b.msg(f, "fontName", &[]);
        assert_eq!(b.to_string(n).as_deref(), Some("Helvetica-Oblique"));
    }
}

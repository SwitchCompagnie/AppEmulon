use crate::foundation::string;
use crate::objc::{self, alloc_object, autorelease, CategoryTemplate, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

pub const SIZE_CLASS_UNSPECIFIED: i32 = 0;
pub const SIZE_CLASS_COMPACT: i32 = 1;
pub const SIZE_CLASS_REGULAR: i32 = 2;
const FORCE_TOUCH_UNKNOWN: i32 = 0;
const FORCE_TOUCH_UNAVAILABLE: i32 = 1;
const UNSPECIFIED: i32 = -1;
const GAMUT_SRGB: i32 = 0;
const LAYOUT_LEFT_TO_RIGHT: i32 = 0;
const CONTENT_SIZE_UNSPECIFIED: &str = "_UICTContentSizeCategoryUnspecified";
const CONTENT_SIZE_LARGE: &str = "UICTContentSizeCategoryL";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Traits {
    pub idiom: i32,
    pub scale: f32,
    pub horizontal: i32,
    pub vertical: i32,
    pub force_touch: i32,
    pub gamut: i32,
    pub layout_direction: i32,
    pub content_size: Option<String>,
}

impl Default for Traits {
    fn default() -> Traits {
        Traits {
            idiom: UNSPECIFIED,
            scale: 0.0,
            horizontal: SIZE_CLASS_UNSPECIFIED,
            vertical: SIZE_CLASS_UNSPECIFIED,
            force_touch: FORCE_TOUCH_UNKNOWN,
            gamut: UNSPECIFIED,
            layout_direction: UNSPECIFIED,
            content_size: None,
        }
    }
}

impl Traits {
    pub fn screen(ipad: bool, landscape: bool, scale: f32) -> Traits {
        let (horizontal, vertical) = match (ipad, landscape) {
            (true, _) => (SIZE_CLASS_REGULAR, SIZE_CLASS_REGULAR),
            (false, false) => (SIZE_CLASS_COMPACT, SIZE_CLASS_REGULAR),
            (false, true) => (SIZE_CLASS_COMPACT, SIZE_CLASS_COMPACT),
        };
        Traits {
            idiom: if ipad { 1 } else { 0 },
            scale,
            horizontal,
            vertical,
            force_touch: FORCE_TOUCH_UNAVAILABLE,
            gamut: GAMUT_SRGB,
            layout_direction: LAYOUT_LEFT_TO_RIGHT,
            content_size: Some(CONTENT_SIZE_LARGE.to_string()),
        }
    }

    pub fn merged(&self, over: &Traits) -> Traits {
        Traits {
            idiom: if over.idiom != UNSPECIFIED { over.idiom } else { self.idiom },
            scale: if over.scale != 0.0 { over.scale } else { self.scale },
            horizontal: if over.horizontal != SIZE_CLASS_UNSPECIFIED { over.horizontal } else { self.horizontal },
            vertical: if over.vertical != SIZE_CLASS_UNSPECIFIED { over.vertical } else { self.vertical },
            force_touch: if over.force_touch != FORCE_TOUCH_UNKNOWN { over.force_touch } else { self.force_touch },
            gamut: if over.gamut != UNSPECIFIED { over.gamut } else { self.gamut },
            layout_direction: if over.layout_direction != UNSPECIFIED { over.layout_direction } else { self.layout_direction },
            content_size: over.content_size.clone().or_else(|| self.content_size.clone()),
        }
    }

    pub fn contains(&self, other: &Traits) -> bool {
        (other.idiom == UNSPECIFIED || other.idiom == self.idiom)
            && (other.scale == 0.0 || other.scale == self.scale)
            && (other.horizontal == SIZE_CLASS_UNSPECIFIED || other.horizontal == self.horizontal)
            && (other.vertical == SIZE_CLASS_UNSPECIFIED || other.vertical == self.vertical)
            && (other.force_touch == FORCE_TOUCH_UNKNOWN || other.force_touch == self.force_touch)
            && (other.gamut == UNSPECIFIED || other.gamut == self.gamut)
            && (other.layout_direction == UNSPECIFIED || other.layout_direction == self.layout_direction)
            && (other.content_size.is_none() || other.content_size == self.content_size)
    }

    fn hash(&self) -> u32 {
        let mut h: u32 = 17;
        for v in [self.idiom, self.scale.to_bits() as i32, self.horizontal, self.vertical, self.force_touch, self.gamut, self.layout_direction] {
            h = h.wrapping_mul(31).wrapping_add(v as u32);
        }
        if let Some(c) = &self.content_size {
            for b in c.bytes() {
                h = h.wrapping_mul(31).wrapping_add(b as u32);
            }
        }
        h
    }
}

pub fn current_screen_traits(m: &Machine) -> Traits {
    let o = m.fw.uikit.status_bar_orientation;
    let landscape = super::orientation::is_landscape(o);
    Traits::screen(super::device() == super::Device::IPad, landscape, super::screen_scale())
}

fn traits_of(m: &Machine, id: Id) -> Traits {
    m.objc.host::<Traits>(id).cloned().unwrap_or_default()
}

pub fn new_collection(m: &mut Machine, t: Traits) -> Id {
    let cls = objc::class_named(m, "UITraitCollection");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, t);
    autorelease(m, o)
}

fn tc_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if this != NIL {
        m.objc.set_host(this, Traits::default());
    }
    m.ret_u32(this);
}

fn tc_with(m: &mut Machine, f: impl FnOnce(&mut Traits)) {
    let mut t = Traits::default();
    f(&mut t);
    let r = new_collection(m, t);
    m.ret_u32(r);
}

fn tc_with_horizontal(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, i32) = m.args();
    tc_with(m, |t| t.horizontal = v);
}

fn tc_with_vertical(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, i32) = m.args();
    tc_with(m, |t| t.vertical = v);
}

fn tc_with_scale(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, f32) = m.args();
    tc_with(m, |t| t.scale = v);
}

fn tc_with_idiom(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, i32) = m.args();
    tc_with(m, |t| t.idiom = v);
}

fn tc_with_force_touch(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, i32) = m.args();
    tc_with(m, |t| t.force_touch = v);
}

fn tc_with_gamut(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, i32) = m.args();
    tc_with(m, |t| t.gamut = v);
}

fn tc_with_layout_direction(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, i32) = m.args();
    tc_with(m, |t| t.layout_direction = v);
}

fn tc_with_content_size(m: &mut Machine) {
    let (_this, _sel, v): (Id, Sel, Id) = m.args();
    let s = if v == NIL { None } else { Some(string::to_rust(m, v)) }.filter(|s| s != CONTENT_SIZE_UNSPECIFIED);
    tc_with(m, |t| t.content_size = s);
}

fn tc_with_traits_from(m: &mut Machine) {
    let (_this, _sel, arr): (Id, Sel, Id) = m.args();
    let items = if arr == NIL { Vec::new() } else { crate::foundation::array::items_of(m, arr) };
    let mut t = Traits::default();
    for i in items {
        let o = traits_of(m, i);
        t = t.merged(&o);
    }
    let r = new_collection(m, t);
    m.ret_u32(r);
}

fn tc_horizontal(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).horizontal;
    m.ret_i32(r);
}

fn tc_vertical(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).vertical;
    m.ret_i32(r);
}

fn tc_scale(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).scale;
    m.ret_f32(r);
}

fn tc_idiom(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).idiom;
    m.ret_i32(r);
}

fn tc_force_touch(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).force_touch;
    m.ret_i32(r);
}

fn tc_gamut(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).gamut;
    m.ret_i32(r);
}

fn tc_layout_direction(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).layout_direction;
    m.ret_i32(r);
}

fn tc_content_size(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = traits_of(m, this).content_size.unwrap_or_else(|| CONTENT_SIZE_UNSPECIFIED.to_string());
    let r = string::get_or_constant(m, &s);
    m.ret_u32(r);
}

fn tc_contains(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let mine = traits_of(m, this);
    let theirs = if other == NIL { Traits::default() } else { traits_of(m, other) };
    m.ret_bool(mine.contains(&theirs));
}

fn tc_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let same = other != NIL && objc::is_kind_of(m, other, "UITraitCollection") && traits_of(m, this) == traits_of(m, other);
    m.ret_bool(same);
}

fn tc_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = traits_of(m, this).hash();
    m.ret_u32(r);
}

fn tc_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn environment_traits(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let t = current_screen_traits(m);
    let r = new_collection(m, t);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UITraitCollection",
    superclass: Some("NSObject"),
    class_methods: &[
        ("traitCollectionWithHorizontalSizeClass:", tc_with_horizontal),
        ("traitCollectionWithVerticalSizeClass:", tc_with_vertical),
        ("traitCollectionWithDisplayScale:", tc_with_scale),
        ("traitCollectionWithUserInterfaceIdiom:", tc_with_idiom),
        ("traitCollectionWithForceTouchCapability:", tc_with_force_touch),
        ("traitCollectionWithDisplayGamut:", tc_with_gamut),
        ("traitCollectionWithLayoutDirection:", tc_with_layout_direction),
        ("traitCollectionWithPreferredContentSizeCategory:", tc_with_content_size),
        ("traitCollectionWithTraitsFromCollections:", tc_with_traits_from),
    ],
    instance_methods: &[
        ("init", tc_init),
        ("horizontalSizeClass", tc_horizontal),
        ("verticalSizeClass", tc_vertical),
        ("displayScale", tc_scale),
        ("userInterfaceIdiom", tc_idiom),
        ("forceTouchCapability", tc_force_touch),
        ("displayGamut", tc_gamut),
        ("layoutDirection", tc_layout_direction),
        ("preferredContentSizeCategory", tc_content_size),
        ("containsTraitsInCollection:", tc_contains),
        ("isEqual:", tc_is_equal),
        ("hash", tc_hash),
        ("copyWithZone:", tc_copy),
    ],
}];

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate { class: "UIView", class_methods: &[], instance_methods: &[("traitCollection", environment_traits)] },
    CategoryTemplate { class: "UIViewController", class_methods: &[], instance_methods: &[("traitCollection", environment_traits)] },
    CategoryTemplate { class: "UIScreen", class_methods: &[], instance_methods: &[("traitCollection", environment_traits)] },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    #[test]
    fn screen_traits_follow_the_device_and_orientation() {
        let phone = Traits::screen(false, false, 2.0);
        assert_eq!((phone.horizontal, phone.vertical, phone.idiom), (SIZE_CLASS_COMPACT, SIZE_CLASS_REGULAR, 0));
        let wide = Traits::screen(false, true, 2.0);
        assert_eq!((wide.horizontal, wide.vertical), (SIZE_CLASS_COMPACT, SIZE_CLASS_COMPACT));
        let pad = Traits::screen(true, true, 1.0);
        assert_eq!((pad.horizontal, pad.vertical, pad.idiom), (SIZE_CLASS_REGULAR, SIZE_CLASS_REGULAR, 1));
        assert_eq!(phone.force_touch, FORCE_TOUCH_UNAVAILABLE);
    }

    #[test]
    fn collections_merge_and_contain() {
        let mut b = Bench::new();
        let h = b.class_msg("UITraitCollection", "traitCollectionWithHorizontalSizeClass:", &[SIZE_CLASS_COMPACT as u32]);
        let s = b.class_msg("UITraitCollection", "traitCollectionWithDisplayScale:", &[2f32.to_bits()]);
        let arr = crate::foundation::array::new_array_autoreleased(&mut b.m, &[h, s]);
        let both = b.class_msg("UITraitCollection", "traitCollectionWithTraitsFromCollections:", &[arr]);
        assert_eq!(b.msg(both, "horizontalSizeClass", &[]), SIZE_CLASS_COMPACT as u32);
        assert_eq!(f32::from_bits(b.msg(both, "displayScale", &[])), 2.0);
        assert_eq!(b.msg(both, "verticalSizeClass", &[]), SIZE_CLASS_UNSPECIFIED as u32);
        assert_eq!(b.msg(both, "containsTraitsInCollection:", &[h]), 1);
        let r = b.class_msg("UITraitCollection", "traitCollectionWithHorizontalSizeClass:", &[SIZE_CLASS_REGULAR as u32]);
        assert_eq!(b.msg(both, "containsTraitsInCollection:", &[r]), 0);
        let h2 = b.class_msg("UITraitCollection", "traitCollectionWithHorizontalSizeClass:", &[SIZE_CLASS_COMPACT as u32]);
        assert_eq!(b.msg(h, "isEqual:", &[h2]), 1);
        assert_eq!(b.msg(h, "hash", &[]), b.msg(h2, "hash", &[]));
        let screen = b.class_msg("UIScreen", "mainScreen", &[]);
        let st = b.msg(screen, "traitCollection", &[]);
        assert_eq!(b.msg(st, "forceTouchCapability", &[]), FORCE_TOUCH_UNAVAILABLE as u32);
        assert_eq!(b.msg(st, "userInterfaceIdiom", &[]), 0);
    }
}

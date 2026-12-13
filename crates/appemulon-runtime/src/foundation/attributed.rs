use super::string::{new_autoreleased, to_rust, utf16};
use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
struct Attributed {
    text: Vec<u16>,
    attrs: Vec<Id>,
}

fn data(m: &Machine, o: Id) -> (Vec<u16>, Vec<Id>) {
    m.objc.host::<Attributed>(o).map(|d| (d.text.clone(), d.attrs.clone())).unwrap_or_default()
}

pub fn contents(m: &Machine, o: Id) -> Option<(Vec<u16>, Vec<Id>)> {
    m.objc.host::<Attributed>(o).map(|d| (d.text.clone(), d.attrs.clone()))
}

pub fn set_contents(m: &mut Machine, o: Id, text: Vec<u16>, attrs: Vec<Id>) {
    store(m, o, text, attrs);
}

fn empty_dict(m: &mut Machine) -> Id {
    super::dictionary::new_dict(m, &[])
}

fn store(m: &mut Machine, o: Id, text: Vec<u16>, attrs: Vec<Id>) {
    for a in &attrs {
        objc::retain(m, *a);
    }
    let old = m.objc.host::<Attributed>(o).map(|d| d.attrs.clone()).unwrap_or_default();
    m.objc.set_host(o, Attributed { text, attrs });
    for a in old {
        objc::release(m, a);
    }
}

fn init_with(m: &mut Machine, o: Id, s: &str, attrs: Id) {
    let text = utf16(s);
    let a = if attrs == NIL { empty_dict(m) } else { msg(m, attrs, "copy", &[]) };
    let v = vec![a; text.len()];
    store(m, o, text, v);
    objc::release(m, a);
}

fn check_range(m: &mut Machine, o: Id, loc: u32, len: u32, what: &str) {
    let n = m.objc.host::<Attributed>(o).map(|d| d.text.len()).unwrap_or(0);
    if loc as usize + len as usize > n {
        objc::raise_exception(m, "NSRangeException", &format!("{what}: Range or index out of bounds ({{{loc}, {len}}} in length {n})"));
    }
}

fn i_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    init_with(m, this, "", NIL);
    m.ret_u32(this);
}

fn i_init_string(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    if s == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "NSConcreteAttributedString initWithString:: nil value");
    }
    let t = to_rust(m, s);
    init_with(m, this, &t, NIL);
    m.ret_u32(this);
}

fn i_init_string_attrs(m: &mut Machine) {
    let (this, _sel, s, attrs): (Id, Sel, Id, Id) = m.args();
    if s == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "NSConcreteAttributedString initWithString:attributes:: nil value");
    }
    let t = to_rust(m, s);
    init_with(m, this, &t, attrs);
    m.ret_u32(this);
}

fn i_init_attributed(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let (t, a) = data(m, other);
    store(m, this, t, a);
    m.ret_u32(this);
}

fn i_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (_, a) = data(m, this);
    for x in a {
        objc::release(m, x);
    }
    free_object(m, this);
}

fn i_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, _) = data(m, this);
    let s = String::from_utf16_lossy(&t);
    let r = new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn i_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data(m, this).0.len() as u32;
    m.ret_u32(r);
}

fn effective(attrs: &[Id], i: usize) -> (u32, u32) {
    let a = attrs[i];
    let mut s = i;
    while s > 0 && attrs[s - 1] == a {
        s -= 1;
    }
    let mut e = i + 1;
    while e < attrs.len() && attrs[e] == a {
        e += 1;
    }
    (s as u32, (e - s) as u32)
}

fn i_attributes_at(m: &mut Machine) {
    let (this, _sel, idx, range): (Id, Sel, u32, GuestPtr) = m.args();
    let (_, a) = data(m, this);
    if idx as usize >= a.len() {
        objc::raise_exception(m, "NSRangeException", &format!("NSConcreteAttributedString attributesAtIndex:effectiveRange:: index {idx} out of bounds"));
    }
    if range != 0 {
        let (s, l) = effective(&a, idx as usize);
        m.mem_mut().write_u32(range, s);
        m.mem_mut().write_u32(range + 4, l);
    }
    m.ret_u32(a[idx as usize]);
}

fn i_attribute_at(m: &mut Machine) {
    let (this, _sel, name, idx, range): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let (_, a) = data(m, this);
    if idx as usize >= a.len() {
        objc::raise_exception(m, "NSRangeException", &format!("NSConcreteAttributedString attribute:atIndex:effectiveRange:: index {idx} out of bounds"));
    }
    let v = super::dictionary::get(m, a[idx as usize], name);
    if range != 0 {
        let mut s = idx as usize;
        while s > 0 && {
            let p = super::dictionary::get(m, a[s - 1], name);
            p == v || (p != NIL && v != NIL && super::util::obj_equal(m, p, v))
        } {
            s -= 1;
        }
        let mut e = idx as usize + 1;
        while e < a.len() && {
            let p = super::dictionary::get(m, a[e], name);
            p == v || (p != NIL && v != NIL && super::util::obj_equal(m, p, v))
        } {
            e += 1;
        }
        m.mem_mut().write_u32(range, s as u32);
        m.mem_mut().write_u32(range + 4, (e - s) as u32);
    }
    m.ret_u32(v);
}

fn make(m: &mut Machine, cls: &str, t: Vec<u16>, a: Vec<Id>) -> Id {
    let c = objc::class_named(m, cls);
    let o = alloc_object(m, c);
    store(m, o, t, a);
    o
}

fn i_substring(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    check_range(m, this, loc, len, "attributedSubstringFromRange:");
    let (t, a) = data(m, this);
    let r = loc as usize..(loc + len) as usize;
    let o = make(m, "NSAttributedString", t[r.clone()].to_vec(), a[r].to_vec());
    let o = autorelease(m, o);
    m.ret_u32(o);
}

fn i_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, a) = data(m, this);
    let o = make(m, "NSAttributedString", t, a);
    m.ret_u32(o);
}

fn i_mutable_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, a) = data(m, this);
    let o = make(m, "NSMutableAttributedString", t, a);
    m.ret_u32(o);
}

fn i_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL || !objc::is_kind_of(m, other, "NSAttributedString") {
        m.ret_bool(false);
        return;
    }
    let (ta, aa) = data(m, this);
    let (tb, ab) = data(m, other);
    let mut eq = ta == tb;
    if eq {
        for (x, y) in aa.iter().zip(ab.iter()) {
            if x != y && !super::util::obj_equal(m, *x, *y) {
                eq = false;
                break;
            }
        }
    }
    m.ret_bool(eq);
}

fn i_hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, _) = data(m, this);
    let r = super::string::hash_str(&String::from_utf16_lossy(&t));
    m.ret_u32(r);
}

fn i_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (t, a) = data(m, this);
    let mut out = String::new();
    let mut i = 0;
    while i < t.len() {
        let (s, l) = effective(&a, i);
        let part = String::from_utf16_lossy(&t[s as usize..(s + l) as usize]);
        let d = super::util::describe(m, a[i]);
        out.push_str(&format!("{part}{d}"));
        i = (s + l) as usize;
    }
    let r = new_autoreleased(m, &out);
    m.ret_u32(r);
}

fn enumerate(m: &mut Machine, this: Id, name: Option<Id>, loc: u32, len: u32, opts: u32, block: GuestPtr) {
    check_range(m, this, loc, len, "enumerateAttributes");
    let (_, a) = data(m, this);
    let end = (loc + len) as usize;
    let mut runs: Vec<(u32, u32, Id)> = Vec::new();
    let mut i = loc as usize;
    while i < end {
        let v = match name {
            Some(n) => super::dictionary::get(m, a[i], n),
            None => a[i],
        };
        let mut e = i + 1;
        while e < end {
            let w = match name {
                Some(n) => super::dictionary::get(m, a[e], n),
                None => a[e],
            };
            if w != v && !(w != NIL && v != NIL && super::util::obj_equal(m, w, v)) {
                break;
            }
            e += 1;
        }
        runs.push((i as u32, (e - i) as u32, v));
        i = e;
    }
    if opts & 2 != 0 {
        runs.reverse();
    }
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    for (s, l, v) in runs {
        m.call_guest(invoke, &[block, v, s, l, stop]);
        if m.mem().read_u8(stop) != 0 {
            break;
        }
    }
    m.heap.free(stop);
}

fn i_enumerate_attributes(m: &mut Machine) {
    let (this, _sel, loc, len, opts, block): (Id, Sel, u32, u32, u32, GuestPtr) = m.args();
    enumerate(m, this, None, loc, len, opts, block);
}

fn i_enumerate_attribute(m: &mut Machine) {
    let (this, _sel, name, loc, len, opts, block): (Id, Sel, Id, u32, u32, u32, GuestPtr) = m.args();
    enumerate(m, this, Some(name), loc, len, opts, block);
}

fn update_range(m: &mut Machine, this: Id, loc: u32, len: u32, what: &str, f: &mut dyn FnMut(&mut Machine, Id) -> Id) {
    check_range(m, this, loc, len, what);
    let (t, mut a) = data(m, this);
    let mut cache: Vec<(Id, Id)> = Vec::new();
    let mut fresh = Vec::new();
    for x in a.iter_mut().skip(loc as usize).take(len as usize) {
        let n = match cache.iter().find(|(o, _)| *o == *x) {
            Some((_, n)) => *n,
            None => {
                let n = f(m, *x);
                cache.push((*x, n));
                fresh.push(n);
                n
            }
        };
        *x = n;
    }
    store(m, this, t, a);
    for n in fresh {
        objc::release(m, n);
    }
}

fn i_set_attributes(m: &mut Machine) {
    let (this, _sel, attrs, loc, len): (Id, Sel, Id, u32, u32) = m.args();
    update_range(m, this, loc, len, "setAttributes:range:", &mut |m, _old| if attrs == NIL { empty_dict(m) } else { msg(m, attrs, "copy", &[]) });
}

fn i_add_attribute(m: &mut Machine) {
    let (this, _sel, name, value, loc, len): (Id, Sel, Id, Id, u32, u32) = m.args();
    if value == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "NSConcreteMutableAttributedString addAttribute:value:range:: nil value");
    }
    update_range(m, this, loc, len, "addAttribute:value:range:", &mut |m, old| {
        let d = msg(m, old, "mutableCopy", &[]);
        msg(m, d, "setObject:forKey:", &[value, name]);
        d
    });
}

fn i_add_attributes(m: &mut Machine) {
    let (this, _sel, attrs, loc, len): (Id, Sel, Id, u32, u32) = m.args();
    update_range(m, this, loc, len, "addAttributes:range:", &mut |m, old| {
        let d = msg(m, old, "mutableCopy", &[]);
        if attrs != NIL {
            msg(m, d, "addEntriesFromDictionary:", &[attrs]);
        }
        d
    });
}

fn i_remove_attribute(m: &mut Machine) {
    let (this, _sel, name, loc, len): (Id, Sel, Id, u32, u32) = m.args();
    update_range(m, this, loc, len, "removeAttribute:range:", &mut |m, old| {
        let d = msg(m, old, "mutableCopy", &[]);
        msg(m, d, "removeObjectForKey:", &[name]);
        d
    });
}

fn replace(m: &mut Machine, this: Id, loc: u32, len: u32, text: Vec<u16>, attrs: Vec<Id>, what: &str) {
    check_range(m, this, loc, len, what);
    let (mut t, mut a) = data(m, this);
    let r = loc as usize..(loc + len) as usize;
    t.splice(r.clone(), text);
    a.splice(r, attrs);
    store(m, this, t, a);
}

fn i_replace_characters(m: &mut Machine) {
    let (this, _sel, loc, len, s): (Id, Sel, u32, u32, Id) = m.args();
    let text = utf16(&to_rust(m, s));
    let (_, a) = data(m, this);
    let inherit = if len > 0 && (loc as usize) < a.len() {
        a[loc as usize]
    } else if loc > 0 && (loc as usize) <= a.len() {
        a[loc as usize - 1]
    } else if (loc as usize) < a.len() {
        a[loc as usize]
    } else {
        NIL
    };
    let fresh = inherit == NIL;
    let attr = if fresh { empty_dict(m) } else { inherit };
    let v = vec![attr; text.len()];
    replace(m, this, loc, len, text, v, "replaceCharactersInRange:withString:");
    if fresh {
        objc::release(m, attr);
    }
}

fn i_replace_attributed(m: &mut Machine) {
    let (this, _sel, loc, len, other): (Id, Sel, u32, u32, Id) = m.args();
    let (t, a) = data(m, other);
    replace(m, this, loc, len, t, a, "replaceCharactersInRange:withAttributedString:");
}

fn i_append(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let (t, a) = data(m, other);
    let n = data(m, this).0.len() as u32;
    replace(m, this, n, 0, t, a, "appendAttributedString:");
}

fn i_insert(m: &mut Machine) {
    let (this, _sel, other, idx): (Id, Sel, Id, u32) = m.args();
    let (t, a) = data(m, other);
    replace(m, this, idx, 0, t, a, "insertAttributedString:atIndex:");
}

fn i_delete(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    replace(m, this, loc, len, Vec::new(), Vec::new(), "deleteCharactersInRange:");
}

fn i_set_attributed(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let (t, a) = data(m, other);
    store(m, this, t, a);
}

fn i_editing(_m: &mut Machine) {}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Paragraph {
    alignment: u32,
    line_break: u32,
    direction: i32,
    floats: [f32; 10],
}

const F_LINE_SPACING: usize = 0;
const F_PARAGRAPH_SPACING: usize = 1;
const F_FIRST_HEAD: usize = 2;
const F_HEAD: usize = 3;
const F_TAIL: usize = 4;
const F_MIN_LINE: usize = 5;
const F_MAX_LINE: usize = 6;
const F_MULTIPLE: usize = 7;
const F_SPACING_BEFORE: usize = 8;
const F_HYPHENATION: usize = 9;

fn para(m: &Machine, o: Id) -> Paragraph {
    m.objc.host::<Paragraph>(o).copied().unwrap_or(Paragraph { alignment: 4, line_break: 0, direction: -1, floats: [0.0; 10] })
}

fn ensure_para(m: &mut Machine, o: Id) {
    if m.objc.host::<Paragraph>(o).is_none() {
        let p = para(m, o);
        m.objc.set_host(o, p);
    }
}

fn c_default_style(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    ensure_para(m, o);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn p_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    ensure_para(m, this);
    m.ret_u32(this);
}

fn p_copy_as(m: &mut Machine, cls: &str) {
    let (this, _sel): (Id, Sel) = m.args();
    let p = para(m, this);
    let c = objc::class_named(m, cls);
    let o = alloc_object(m, c);
    m.objc.set_host(o, p);
    m.ret_u32(o);
}

fn p_copy(m: &mut Machine) {
    p_copy_as(m, "NSParagraphStyle")
}

fn p_mutable_copy(m: &mut Machine) {
    p_copy_as(m, "NSMutableParagraphStyle")
}

fn p_alignment(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = para(m, this).alignment;
    m.ret_u32(r);
}

fn p_set_alignment(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ensure_para(m, this);
    if let Some(p) = m.objc.host_mut::<Paragraph>(this) {
        p.alignment = v;
    }
}

fn p_line_break(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = para(m, this).line_break;
    m.ret_u32(r);
}

fn p_set_line_break(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    ensure_para(m, this);
    if let Some(p) = m.objc.host_mut::<Paragraph>(this) {
        p.line_break = v;
    }
}

fn p_direction(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = para(m, this).direction;
    m.ret_i32(r);
}

fn p_set_direction(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    ensure_para(m, this);
    if let Some(p) = m.objc.host_mut::<Paragraph>(this) {
        p.direction = v;
    }
}

macro_rules! float_prop {
    ($get:ident, $set:ident, $idx:expr) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = para(m, this).floats[$idx];
            m.ret_f32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f32) = m.args();
            ensure_para(m, this);
            if let Some(p) = m.objc.host_mut::<Paragraph>(this) {
                p.floats[$idx] = v;
            }
        }
    };
}

float_prop!(p_line_spacing, p_set_line_spacing, F_LINE_SPACING);
float_prop!(p_paragraph_spacing, p_set_paragraph_spacing, F_PARAGRAPH_SPACING);
float_prop!(p_first_head, p_set_first_head, F_FIRST_HEAD);
float_prop!(p_head, p_set_head, F_HEAD);
float_prop!(p_tail, p_set_tail, F_TAIL);
float_prop!(p_min_line, p_set_min_line, F_MIN_LINE);
float_prop!(p_max_line, p_set_max_line, F_MAX_LINE);
float_prop!(p_multiple, p_set_multiple, F_MULTIPLE);
float_prop!(p_spacing_before, p_set_spacing_before, F_SPACING_BEFORE);
float_prop!(p_hyphenation, p_set_hyphenation, F_HYPHENATION);

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSAttributedString",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("init", i_init),
            ("initWithString:", i_init_string),
            ("initWithString:attributes:", i_init_string_attrs),
            ("initWithAttributedString:", i_init_attributed),
            ("dealloc", i_dealloc),
            ("string", i_string),
            ("length", i_length),
            ("attributesAtIndex:effectiveRange:", i_attributes_at),
            ("attribute:atIndex:effectiveRange:", i_attribute_at),
            ("attributedSubstringFromRange:", i_substring),
            ("copyWithZone:", i_copy),
            ("mutableCopyWithZone:", i_mutable_copy),
            ("isEqualToAttributedString:", i_is_equal),
            ("isEqual:", i_is_equal),
            ("hash", i_hash),
            ("description", i_description),
            ("enumerateAttributesInRange:options:usingBlock:", i_enumerate_attributes),
            ("enumerateAttribute:inRange:options:usingBlock:", i_enumerate_attribute),
            ("boundingRectWithSize:options:context:", crate::uikit::strings::attributed_bounding_rect),
        ],
    },
    ClassTemplate {
        name: "NSMutableAttributedString",
        superclass: Some("NSAttributedString"),
        class_methods: &[],
        instance_methods: &[
            ("setAttributes:range:", i_set_attributes),
            ("addAttribute:value:range:", i_add_attribute),
            ("addAttributes:range:", i_add_attributes),
            ("removeAttribute:range:", i_remove_attribute),
            ("replaceCharactersInRange:withString:", i_replace_characters),
            ("replaceCharactersInRange:withAttributedString:", i_replace_attributed),
            ("appendAttributedString:", i_append),
            ("insertAttributedString:atIndex:", i_insert),
            ("deleteCharactersInRange:", i_delete),
            ("setAttributedString:", i_set_attributed),
            ("beginEditing", i_editing),
            ("endEditing", i_editing),
        ],
    },
    ClassTemplate {
        name: "NSParagraphStyle",
        superclass: Some("NSObject"),
        class_methods: &[("defaultParagraphStyle", c_default_style)],
        instance_methods: &[
            ("init", p_init),
            ("copyWithZone:", p_copy),
            ("mutableCopyWithZone:", p_mutable_copy),
            ("alignment", p_alignment),
            ("lineBreakMode", p_line_break),
            ("baseWritingDirection", p_direction),
            ("lineSpacing", p_line_spacing),
            ("paragraphSpacing", p_paragraph_spacing),
            ("firstLineHeadIndent", p_first_head),
            ("headIndent", p_head),
            ("tailIndent", p_tail),
            ("minimumLineHeight", p_min_line),
            ("maximumLineHeight", p_max_line),
            ("lineHeightMultiple", p_multiple),
            ("paragraphSpacingBefore", p_spacing_before),
            ("hyphenationFactor", p_hyphenation),
        ],
    },
    ClassTemplate {
        name: "NSMutableParagraphStyle",
        superclass: Some("NSParagraphStyle"),
        class_methods: &[],
        instance_methods: &[
            ("setAlignment:", p_set_alignment),
            ("setLineBreakMode:", p_set_line_break),
            ("setBaseWritingDirection:", p_set_direction),
            ("setLineSpacing:", p_set_line_spacing),
            ("setParagraphSpacing:", p_set_paragraph_spacing),
            ("setFirstLineHeadIndent:", p_set_first_head),
            ("setHeadIndent:", p_set_head),
            ("setTailIndent:", p_set_tail),
            ("setMinimumLineHeight:", p_set_min_line),
            ("setMaximumLineHeight:", p_set_max_line),
            ("setLineHeightMultiple:", p_set_multiple),
            ("setParagraphSpacingBefore:", p_set_spacing_before),
            ("setHyphenationFactor:", p_set_hyphenation),
        ],
    },
];

use crate::foundation::attributed::contents;
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
struct CfAllocator {
    info: u32,
    release: u32,
    allocate: u32,
    deallocate: u32,
}

fn allocator_create(m: &mut Machine) {
    let (_alloc, ctx): (GuestPtr, GuestPtr) = m.args();
    if ctx == 0 {
        m.crash("CFAllocatorCreate with a NULL context");
    }
    let w: Vec<u32> = (0..9).map(|i| m.mem().read_u32(ctx + i * 4)).collect();
    let (mut info, retain, release, allocate, deallocate) = (w[1], w[2], w[3], w[5], w[7]);
    if retain != 0 {
        info = m.call_guest(retain, &[info]).0;
    }
    let cls = objc::class_named(m, "__CFAllocator");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, CfAllocator { info, release, allocate, deallocate });
    m.ret_u32(o);
}

fn custom(m: &Machine, a: GuestPtr) -> Option<(u32, u32, u32)> {
    m.objc.host::<CfAllocator>(a).map(|x| (x.info, x.allocate, x.deallocate))
}

pub fn custom_deallocate(m: &mut Machine, a: GuestPtr, p: GuestPtr) -> bool {
    match custom(m, a) {
        Some((info, _, dealloc)) => {
            if dealloc != 0 && p != 0 {
                m.call_guest(dealloc, &[p, info]);
            }
            true
        }
        None => false,
    }
}

fn allocator_allocate(m: &mut Machine) {
    let (a, size, hint): (GuestPtr, u32, u32) = m.args();
    let p = match custom(m, a) {
        Some((info, alloc, _)) => {
            if alloc == 0 {
                0
            } else {
                m.call_guest(alloc, &[size, hint, info]).0
            }
        }
        None => crate::libc::stdlib::guest_alloc(m, size.max(1)),
    };
    m.ret_u32(p);
}

fn allocator_deallocate(m: &mut Machine) {
    let (a, p): (GuestPtr, GuestPtr) = m.args();
    if !custom_deallocate(m, a, p) && p != 0 && m.heap.is_live(p) {
        m.heap.free(p);
    }
}

fn allocator_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((info, release)) = m.objc.host::<CfAllocator>(this).map(|x| (x.info, x.release)) {
        if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

fn new_attributed(m: &mut Machine, cls: &str, s: Id, attrs: Id) -> Id {
    let c = objc::class_named(m, cls);
    let o = msg(m, c, "alloc", &[]);
    msg(m, o, "initWithString:attributes:", &[s, attrs])
}

fn check(m: &mut Machine, a: Id, what: &str) -> usize {
    if a == NIL {
        m.crash(&format!("{what} called with NULL"));
    }
    match contents(m, a) {
        Some((t, _)) => t.len(),
        None => {
            let cls = m.objc.class_name(objc::isa(m, a)).to_string();
            m.crash(&format!("{what} called with a {cls}, which is not an attributed string"))
        }
    }
}

fn check_range(m: &mut Machine, a: Id, loc: u32, len: u32, what: &str) {
    let n = check(m, a, what);
    if loc as usize + len as usize > n {
        m.crash(&format!("{what}: range {{{loc}, {len}}} beyond length {n}"));
    }
}

fn create(m: &mut Machine) {
    let (_alloc, s, attrs): (GuestPtr, Id, Id) = m.args();
    let o = new_attributed(m, "NSAttributedString", s, attrs);
    m.ret_u32(o);
}

fn create_copy(m: &mut Machine) {
    let (_alloc, a): (GuestPtr, Id) = m.args();
    check(m, a, "CFAttributedStringCreateCopy");
    let o = msg(m, a, "copy", &[]);
    m.ret_u32(o);
}

fn create_mutable(m: &mut Machine) {
    let (_alloc, _max): (GuestPtr, u32) = m.args();
    let c = objc::class_named(m, "NSMutableAttributedString");
    let o = msg(m, c, "alloc", &[]);
    let o = msg(m, o, "init", &[]);
    m.ret_u32(o);
}

fn create_mutable_copy(m: &mut Machine) {
    let (_alloc, _max, a): (GuestPtr, u32, Id) = m.args();
    check(m, a, "CFAttributedStringCreateMutableCopy");
    let o = msg(m, a, "mutableCopy", &[]);
    m.ret_u32(o);
}

fn create_with_substring(m: &mut Machine) {
    let (_alloc, a, loc, len): (GuestPtr, Id, u32, u32) = m.args();
    check_range(m, a, loc, len, "CFAttributedStringCreateWithSubstring");
    let sub = msg(m, a, "attributedSubstringFromRange:", &[loc, len]);
    let o = objc::retain(m, sub);
    m.ret_u32(o);
}

fn get_length(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    let n = check(m, a, "CFAttributedStringGetLength");
    m.ret_u32(n as u32);
}

fn get_string(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    check(m, a, "CFAttributedStringGetString");
    let s = msg(m, a, "string", &[]);
    m.ret_u32(s);
}

fn check_index(m: &mut Machine, a: Id, loc: u32, what: &str) {
    let n = check(m, a, what);
    if loc as usize >= n {
        m.crash(&format!("{what}: index {loc} beyond length {n}"));
    }
}

fn get_attributes(m: &mut Machine) {
    let (a, loc, range): (Id, u32, GuestPtr) = m.args();
    check_index(m, a, loc, "CFAttributedStringGetAttributes");
    let r = msg(m, a, "attributesAtIndex:effectiveRange:", &[loc, range]);
    m.ret_u32(r);
}

fn get_attribute(m: &mut Machine) {
    let (a, loc, name, range): (Id, u32, Id, GuestPtr) = m.args();
    check_index(m, a, loc, "CFAttributedStringGetAttribute");
    let r = msg(m, a, "attribute:atIndex:effectiveRange:", &[name, loc, range]);
    m.ret_u32(r);
}

fn same(m: &mut Machine, x: Id, y: Id) -> bool {
    x == y || (x != NIL && y != NIL && crate::foundation::util::obj_equal(m, x, y))
}

fn longest(m: &mut Machine, a: Id, loc: u32, within: (u32, u32), out: GuestPtr, value: &mut dyn FnMut(&mut Machine, Id) -> Id, what: &str) -> Id {
    let (in_loc, in_len) = within;
    check_index(m, a, loc, what);
    check_range(m, a, in_loc, in_len, what);
    if loc < in_loc || loc >= in_loc + in_len {
        m.crash(&format!("{what}: index {loc} outside the range {{{in_loc}, {in_len}}}"));
    }
    let attrs = contents(m, a).map(|x| x.1).unwrap_or_default();
    let v = value(m, attrs[loc as usize]);
    if out != 0 {
        let mut s = loc as usize;
        while s > in_loc as usize {
            let p = value(m, attrs[s - 1]);
            if !same(m, p, v) {
                break;
            }
            s -= 1;
        }
        let mut e = loc as usize + 1;
        while e < (in_loc + in_len) as usize {
            let p = value(m, attrs[e]);
            if !same(m, p, v) {
                break;
            }
            e += 1;
        }
        m.mem_mut().write_u32(out, s as u32);
        m.mem_mut().write_u32(out + 4, (e - s) as u32);
    }
    v
}

fn get_attributes_longest(m: &mut Machine) {
    let (a, loc, in_loc, in_len, out): (Id, u32, u32, u32, GuestPtr) = m.args();
    let r = longest(m, a, loc, (in_loc, in_len), out, &mut |_, d| d, "CFAttributedStringGetAttributesAndLongestEffectiveRange");
    m.ret_u32(r);
}

fn get_attribute_longest(m: &mut Machine) {
    let (a, loc, name, in_loc, in_len, out): (Id, u32, Id, u32, u32, GuestPtr) = m.args();
    let r = longest(m, a, loc, (in_loc, in_len), out, &mut |m, d| crate::foundation::dictionary::get(m, d, name), "CFAttributedStringGetAttributeAndLongestEffectiveRange");
    m.ret_u32(r);
}

fn replace_string(m: &mut Machine) {
    let (a, loc, len, s): (Id, u32, u32, Id) = m.args();
    check_range(m, a, loc, len, "CFAttributedStringReplaceString");
    msg(m, a, "replaceCharactersInRange:withString:", &[loc, len, s]);
}

fn replace_attributed_string(m: &mut Machine) {
    let (a, loc, len, r): (Id, u32, u32, Id) = m.args();
    check_range(m, a, loc, len, "CFAttributedStringReplaceAttributedString");
    check(m, r, "CFAttributedStringReplaceAttributedString");
    msg(m, a, "replaceCharactersInRange:withAttributedString:", &[loc, len, r]);
}

fn set_attributes(m: &mut Machine) {
    let (a, loc, len, attrs, clear): (Id, u32, u32, Id, u8) = m.args();
    check_range(m, a, loc, len, "CFAttributedStringSetAttributes");
    let sel = if clear != 0 { "setAttributes:range:" } else { "addAttributes:range:" };
    msg(m, a, sel, &[attrs, loc, len]);
}

fn set_attribute(m: &mut Machine) {
    let (a, loc, len, name, value): (Id, u32, u32, Id, Id) = m.args();
    check_range(m, a, loc, len, "CFAttributedStringSetAttribute");
    if value == NIL {
        m.crash("CFAttributedStringSetAttribute with a NULL value");
    }
    msg(m, a, "addAttribute:value:range:", &[name, value, loc, len]);
}

fn remove_attribute(m: &mut Machine) {
    let (a, loc, len, name): (Id, u32, u32, Id) = m.args();
    check_range(m, a, loc, len, "CFAttributedStringRemoveAttribute");
    msg(m, a, "removeAttribute:range:", &[name, loc, len]);
}

fn editing(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    check(m, a, "CFAttributedStringBeginEditing");
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFAllocatorCreate", allocator_create),
    ("_CFAllocatorAllocate", allocator_allocate),
    ("_CFAllocatorDeallocate", allocator_deallocate),
    ("_CFAttributedStringCreate", create),
    ("_CFAttributedStringCreateCopy", create_copy),
    ("_CFAttributedStringCreateMutable", create_mutable),
    ("_CFAttributedStringCreateMutableCopy", create_mutable_copy),
    ("_CFAttributedStringCreateWithSubstring", create_with_substring),
    ("_CFAttributedStringGetLength", get_length),
    ("_CFAttributedStringGetString", get_string),
    ("_CFAttributedStringGetAttributes", get_attributes),
    ("_CFAttributedStringGetAttribute", get_attribute),
    ("_CFAttributedStringGetAttributesAndLongestEffectiveRange", get_attributes_longest),
    ("_CFAttributedStringGetAttributeAndLongestEffectiveRange", get_attribute_longest),
    ("_CFAttributedStringReplaceString", replace_string),
    ("_CFAttributedStringReplaceAttributedString", replace_attributed_string),
    ("_CFAttributedStringSetAttributes", set_attributes),
    ("_CFAttributedStringSetAttribute", set_attribute),
    ("_CFAttributedStringRemoveAttribute", remove_attribute),
    ("_CFAttributedStringBeginEditing", editing),
    ("_CFAttributedStringEndEditing", editing),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate { name: "__CFAllocator", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", allocator_dealloc)] }];

use super::{
    alloc_method_handle, autorelease, dispatch_imp, isa, lookup_from_class, msg, raise_exception,
    receiver_lookup, register_sel, release, retain, throw_objc_exception, Class, Id, Method, Sel,
    NIL,
};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn objc_msg_send(m: &mut Machine) {
    let (recv, sel): (Id, Sel) = m.args();
    if recv == NIL {
        m.cpu.set_reg(0, 0);
        m.cpu.set_reg(1, 0);
        return;
    }
    let imp = receiver_lookup(m, recv, sel);
    dispatch_imp(m, imp);
}

fn objc_msg_send_stret(m: &mut Machine) {
    let (_dest, recv, sel): (GuestPtr, Id, Sel) = m.args();
    if recv == NIL {
        return;
    }
    let imp = receiver_lookup(m, recv, sel);
    dispatch_imp(m, imp);
}

fn objc_msg_send_super2(m: &mut Machine) {
    let (sup, sel): (GuestPtr, Sel) = m.args();
    let recv = m.mem().read_u32(sup);
    let current = m.mem().read_u32(sup + 4);
    if recv == NIL {
        m.cpu.set_reg(0, 0);
        m.cpu.set_reg(1, 0);
        return;
    }
    let start = m.objc.superclass_of(current);
    let imp = lookup_from_class(m, recv, start, sel);
    m.cpu.set_reg(0, recv);
    dispatch_imp(m, imp);
}

fn objc_msg_send_super2_stret(m: &mut Machine) {
    let (_dest, sup, sel): (GuestPtr, GuestPtr, Sel) = m.args();
    let recv = m.mem().read_u32(sup);
    let current = m.mem().read_u32(sup + 4);
    if recv == NIL {
        return;
    }
    let start = m.objc.superclass_of(current);
    let imp = lookup_from_class(m, recv, start, sel);
    m.cpu.set_reg(1, recv);
    dispatch_imp(m, imp);
}

fn objc_retain(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let r = retain(m, obj);
    m.ret_u32(r);
}

fn objc_release(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    release(m, obj);
}

fn objc_autorelease(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let r = autorelease(m, obj);
    m.ret_u32(r);
}

fn objc_root_autorelease(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj != NIL {
        super::raw_autorelease(m, obj);
    }
    m.ret_u32(obj);
}

fn objc_retain_autorelease(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let r = retain(m, obj);
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn objc_unsafe_claim_autoreleased_return_value(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    m.ret_u32(obj);
}

fn objc_retain_autoreleased_return_value(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let r = retain(m, obj);
    m.ret_u32(r);
}

fn objc_store_strong(m: &mut Machine) {
    let (location, obj): (GuestPtr, Id) = m.args();
    let old = m.mem().read_u32(location);
    if old == obj {
        return;
    }
    let new = retain(m, obj);
    m.mem_mut().write_u32(location, new);
    release(m, old);
}

fn objc_get_property(m: &mut Machine) {
    let (this, _cmd, offset, atomic): (Id, Sel, i32, bool) = m.args();
    let slot = (this as i32 + offset) as u32;
    let v = m.mem().read_u32(slot);
    if !atomic {
        m.ret_u32(v);
        return;
    }
    let v = retain(m, v);
    let v = autorelease(m, v);
    m.ret_u32(v);
}

fn objc_set_property(m: &mut Machine) {
    let (this, _cmd, offset, new_value, _atomic, should_copy): (Id, Sel, i32, Id, bool, i8) =
        m.args();
    let slot = (this as i32 + offset) as u32;
    let new = match should_copy {
        0 => retain(m, new_value),
        2 => msg(m, new_value, "mutableCopy", &[]),
        _ => msg(m, new_value, "copy", &[]),
    };
    let old = m.mem().read_u32(slot);
    m.mem_mut().write_u32(slot, new);
    release(m, old);
}

fn objc_copy_struct(m: &mut Machine) {
    let (dest, src, size): (GuestPtr, GuestPtr, u32) = m.args();
    m.mem_mut().copy_within(src, dest, size);
}

fn objc_enumeration_mutation(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let reason = format!("Collection <{:#x}> was mutated while being enumerated.", obj);
    raise_exception(m, "NSGenericException", &reason);
}

fn objc_exception_throw(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    throw_objc_exception(m, obj);
}

fn objc_exception_rethrow(m: &mut Machine) {
    super::exceptions::rethrow(m, "objc_exception_rethrow");
}

fn objc_begin_catch(m: &mut Machine) {
    let (block,): (GuestPtr,) = m.args();
    let r = super::exceptions::begin_catch(m, block);
    m.ret_u32(r);
}

fn objc_end_catch(m: &mut Machine) {
    super::exceptions::end_catch(m);
}

fn object_get_class(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let r = if obj == NIL { 0 } else { isa(m, obj) };
    m.ret_u32(r);
}

fn find_ivar(m: &Machine, mut cls: Class, name: &str) -> Option<super::Ivar> {
    while cls != 0 {
        let info = m.objc.classes.get(&cls)?;
        if let Some(iv) = info.ivars.iter().find(|i| i.name == name) {
            return Some(iv.clone());
        }
        cls = info.superclass;
    }
    None
}

fn ivar_by_handle(m: &Machine, handle: GuestPtr) -> Option<super::Ivar> {
    m.objc
        .classes
        .values()
        .flat_map(|c| c.ivars.iter())
        .find(|i| i.handle == handle)
        .cloned()
}

fn object_set_ivar(m: &mut Machine) {
    let (obj, ivar, value): (Id, GuestPtr, Id) = m.args();
    if obj == NIL || ivar == 0 {
        return;
    }
    let off = m.mem().read_u32(m.mem().read_u32(ivar));
    m.mem_mut().write_u32(obj + off, value);
}

fn class_add_method(m: &mut Machine) {
    let (cls, sel, imp, types): (Class, Sel, GuestPtr, GuestPtr) = m.args();
    let exists = m
        .objc
        .classes
        .get(&cls)
        .map(|c| c.methods.contains_key(&sel))
        .unwrap_or(true);
    if exists {
        m.ret_bool(false);
        return;
    }
    let handle = alloc_method_handle(m, sel, imp);
    m.mem_mut().write_u32(handle + 4, types);
    if let Some(c) = m.objc.classes.get_mut(&cls) {
        c.methods.insert(sel, Method { imp, handle });
    }
    crate::objc::invalidate_caches(m);
    m.ret_bool(true);
}

fn class_add_ivar(m: &mut Machine) {
    let (cls, name, size, align_log2, types): (Class, GuestPtr, u32, u32, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    let ok = match m.objc.classes.get(&cls) {
        Some(c) => !c.is_meta && m.objc.class_by_name.get(&c.name) != Some(&cls) && !c.ivars.iter().any(|i| i.name == n) && align_log2 < 16,
        None => false,
    };
    if !ok {
        m.ret_bool(false);
        return;
    }
    let align = 1u32 << align_log2;
    let (start, ro) = m.objc.classes.get(&cls).map(|c| (c.instance_size, c.ro)).unwrap_or((4, 0));
    let offset = (start + align - 1) & !(align - 1);
    let offset_ptr = m.alloc_static(4);
    m.mem_mut().write_u32(offset_ptr, offset);
    let name_ptr = m.alloc_static_cstr(&n);
    let t = if types == 0 { String::new() } else { m.mem().cstr(types) };
    let type_ptr = m.alloc_static_cstr(&t);
    let handle = m.alloc_static(20);
    for (i, v) in [offset_ptr, name_ptr, type_ptr, align_log2, size].iter().enumerate() {
        m.mem_mut().write_u32(handle + i as u32 * 4, *v);
    }
    if let Some(c) = m.objc.classes.get_mut(&cls) {
        c.ivars.push(super::Ivar { name: n, offset_ptr, handle });
        c.instance_size = offset + size;
    }
    if ro != 0 {
        m.mem_mut().write_u32(ro + 8, offset + size);
    }
    m.ret_bool(true);
}

fn dealloc_on_main_thread_helper(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj != 0 {
        super::msg(m, obj, "dealloc", &[]);
    }
}

fn class_get_instance_method(m: &mut Machine) {
    let (cls, sel): (Class, Sel) = m.args();
    let r = m.objc.find_method(cls, sel).map(|x| x.handle).unwrap_or(0);
    m.ret_u32(r);
}

fn guest_array(m: &mut Machine, items: &[GuestPtr], out_count: GuestPtr) -> GuestPtr {
    if out_count != 0 {
        m.mem_mut().write_u32(out_count, items.len() as u32);
    }
    if items.is_empty() {
        return 0;
    }
    let p = m.heap.alloc(items.len() as u32 * 4 + 4);
    for (i, x) in items.iter().enumerate() {
        m.mem_mut().write_u32(p + i as u32 * 4, *x);
    }
    m.mem_mut().write_u32(p + items.len() as u32 * 4, 0);
    p
}

fn class_copy_method_list(m: &mut Machine) {
    let (cls, out): (Class, GuestPtr) = m.args();
    let mut items: Vec<GuestPtr> = m.objc.classes.get(&cls).map(|c| c.methods.values().map(|x| x.handle).collect()).unwrap_or_default();
    items.sort_unstable();
    let r = guest_array(m, &items, out);
    m.ret_u32(r);
}

fn class_copy_protocol_list(m: &mut Machine) {
    let (cls, out): (Class, GuestPtr) = m.args();
    let items: Vec<GuestPtr> = m.objc.classes.get(&cls).map(|c| c.protocols.clone()).unwrap_or_default();
    let r = guest_array(m, &items, out);
    m.ret_u32(r);
}

fn class_add_protocol(m: &mut Machine) {
    let (cls, proto): (Class, GuestPtr) = m.args();
    if cls == 0 || proto == 0 || class_conforms_to_protocol(m, cls, proto) {
        m.ret_bool(false);
        return;
    }
    let added = match m.objc.classes.get_mut(&cls) {
        Some(c) => {
            c.protocols.push(proto);
            true
        }
        None => false,
    };
    m.ret_bool(added);
}

fn class_copy_ivar_list(m: &mut Machine) {
    let (cls, out): (Class, GuestPtr) = m.args();
    let items: Vec<GuestPtr> = m.objc.classes.get(&cls).map(|c| c.ivars.iter().map(|i| i.handle).collect()).unwrap_or_default();
    let r = guest_array(m, &items, out);
    m.ret_u32(r);
}

pub(super) fn property_entries(m: &Machine, list: GuestPtr) -> Vec<GuestPtr> {
    if list == 0 || !m.mem().is_valid(list, 8) {
        return Vec::new();
    }
    let entsize = (m.mem().read_u32(list) & 0xffff).max(8);
    let count = m.mem().read_u32(list + 4);
    (0..count).map(|i| list + 8 + i * entsize).take_while(|e| m.mem().is_valid(*e, 8)).collect()
}

pub(super) fn property_list(m: &Machine, cls: Class) -> Vec<GuestPtr> {
    let Some(c) = m.objc.classes.get(&cls) else { return Vec::new() };
    let mut out = Vec::new();
    if c.ro != 0 && !c.host {
        out.extend(property_entries(m, m.mem().read_u32(c.ro + 36)));
    }
    if let Some(added) = m.objc.added_properties.get(&cls) {
        out.extend(added.iter().copied());
    }
    out
}

fn find_property(m: &Machine, cls: Class, want: &[u8]) -> GuestPtr {
    let mut c = cls;
    while c != 0 {
        for p in property_list(m, c) {
            let n = m.mem().read_u32(p);
            if m.mem().cstr_bytes(n) == want {
                return p;
            }
        }
        c = m.objc.classes.get(&c).map(|i| i.superclass).unwrap_or(0);
    }
    0
}

fn guest_cstr(m: &mut Machine, bytes: &[u8]) -> GuestPtr {
    let p = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_cstr(p, bytes);
    p
}

fn attribute_string(m: &Machine, attrs: GuestPtr, count: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..count {
        let (n, v) = (m.mem().read_u32(attrs + i * 8), m.mem().read_u32(attrs + i * 8 + 4));
        if n == 0 {
            continue;
        }
        let name = m.mem().cstr_bytes(n).to_vec();
        if name.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(b',');
        }
        if name.len() > 1 {
            out.push(b'"');
            out.extend_from_slice(&name);
            out.push(b'"');
        } else {
            out.extend_from_slice(&name);
        }
        if v != 0 {
            out.extend_from_slice(m.mem().cstr_bytes(v));
        }
    }
    out
}

pub(super) fn parse_attributes(s: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        while i < s.len() && s[i] == b',' {
            i += 1;
        }
        if i >= s.len() {
            break;
        }
        let name = if s[i] == b'"' {
            let start = i + 1;
            let end = s[start..].iter().position(|c| *c == b'"').map(|e| start + e).unwrap_or(s.len());
            i = (end + 1).min(s.len());
            s[start..end].to_vec()
        } else {
            i += 1;
            s[i - 1..i].to_vec()
        };
        let start = i;
        while i < s.len() && s[i] != b',' {
            i += 1;
        }
        out.push((name, s[start..i].to_vec()));
    }
    out
}

fn add_property(m: &mut Machine, cls: Class, name: GuestPtr, attrs: GuestPtr, count: u32) -> bool {
    if cls == 0 || name == 0 || !m.objc.classes.contains_key(&cls) {
        return false;
    }
    let n = m.mem().cstr_bytes(name).to_vec();
    let existing = find_property(m, cls, &n);
    if existing != 0 {
        return false;
    }
    let a = attribute_string(m, attrs, count);
    let np = guest_cstr(m, &n);
    let ap = guest_cstr(m, &a);
    let prop = m.heap.alloc(8);
    m.mem_mut().write_u32(prop, np);
    m.mem_mut().write_u32(prop + 4, ap);
    m.objc.added_properties.entry(cls).or_default().push(prop);
    true
}

fn class_add_property(m: &mut Machine) {
    let (cls, name, attrs, count): (Class, GuestPtr, GuestPtr, u32) = m.args();
    let r = add_property(m, cls, name, attrs, count);
    m.ret_bool(r);
}

fn class_replace_property(m: &mut Machine) {
    let (cls, name, attrs, count): (Class, GuestPtr, GuestPtr, u32) = m.args();
    if cls == 0 || name == 0 || !m.objc.classes.contains_key(&cls) {
        return;
    }
    let n = m.mem().cstr_bytes(name).to_vec();
    let prop = find_property(m, cls, &n);
    if prop == 0 {
        add_property(m, cls, name, attrs, count);
        return;
    }
    let a = attribute_string(m, attrs, count);
    let ap = guest_cstr(m, &a);
    m.mem_mut().write_u32(prop + 4, ap);
}

fn property_attributes(m: &Machine, prop: GuestPtr) -> Vec<(Vec<u8>, Vec<u8>)> {
    if prop == 0 {
        return Vec::new();
    }
    let a = m.mem().read_u32(prop + 4);
    if a == 0 {
        return Vec::new();
    }
    parse_attributes(m.mem().cstr_bytes(a))
}

fn property_copy_attribute_list(m: &mut Machine) {
    let (prop, out_count): (GuestPtr, GuestPtr) = m.args();
    let list = property_attributes(m, prop);
    if out_count != 0 {
        m.mem_mut().write_u32(out_count, list.len() as u32);
    }
    if list.is_empty() {
        m.ret_u32(0);
        return;
    }
    let head = (list.len() as u32 + 1) * 8;
    let strings: u32 = list.iter().map(|(n, v)| n.len() as u32 + v.len() as u32 + 2).sum();
    let p = m.heap.alloc(head + strings);
    let mut s = p + head;
    for (i, (n, v)) in list.iter().enumerate() {
        let e = p + i as u32 * 8;
        m.mem_mut().write_cstr(s, n);
        m.mem_mut().write_u32(e, s);
        s += n.len() as u32 + 1;
        m.mem_mut().write_cstr(s, v);
        m.mem_mut().write_u32(e + 4, s);
        s += v.len() as u32 + 1;
    }
    m.mem_mut().write_u32(p + list.len() as u32 * 8, 0);
    m.mem_mut().write_u32(p + list.len() as u32 * 8 + 4, 0);
    m.ret_u32(p);
}

fn property_copy_attribute_value(m: &mut Machine) {
    let (prop, name): (GuestPtr, GuestPtr) = m.args();
    if name == 0 {
        m.ret_u32(0);
        return;
    }
    let want = m.mem().cstr_bytes(name).to_vec();
    let found = property_attributes(m, prop).into_iter().find(|(n, _)| *n == want).map(|(_, v)| v);
    let r = match found {
        Some(v) => guest_cstr(m, &v),
        None => 0,
    };
    m.ret_u32(r);
}

fn class_copy_property_list(m: &mut Machine) {
    let (cls, out): (Class, GuestPtr) = m.args();
    let items = property_list(m, cls);
    let r = guest_array(m, &items, out);
    m.ret_u32(r);
}

fn class_get_property(m: &mut Machine) {
    let (cls, name): (Class, GuestPtr) = m.args();
    let r = if name == 0 {
        0
    } else {
        let want = m.mem().cstr_bytes(name).to_vec();
        find_property(m, cls, &want)
    };
    m.ret_u32(r);
}

fn property_get_name(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let r = m.mem().read_u32(p);
    m.ret_u32(r);
}

fn property_get_attributes(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let r = m.mem().read_u32(p + 4);
    m.ret_u32(r);
}

fn class_get_class_method(m: &mut Machine) {
    let (cls, sel): (Class, Sel) = m.args();
    let meta = if cls == 0 { 0 } else { isa(m, cls) };
    let r = m.objc.find_method(meta, sel).map(|x| x.handle).unwrap_or(0);
    m.ret_u32(r);
}

fn method_get_name(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = if h == 0 { 0 } else { m.mem().read_u32(h) };
    m.ret_u32(r);
}

fn method_get_description(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    m.ret_u32(h);
}

fn method_get_type_encoding(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = if h == 0 { 0 } else { m.mem().read_u32(h + 4) };
    m.ret_u32(r);
}

fn method_get_number_of_arguments(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let types = if h == 0 { Vec::new() } else { m.mem().cstr_bytes(m.mem().read_u32(h + 4)).to_vec() };
    m.ret_u32(encoded_argument_count(&types));
}

fn encoded_argument_count(t: &[u8]) -> u32 {
    (encoded_types(t).len() as u32).saturating_sub(1)
}

fn skip_type(t: &[u8], i: usize) -> usize {
    let close = |open: u8| match open {
        b'{' => b'}',
        b'(' => b')',
        _ => b']',
    };
    match t[i] {
        b'^' => if i + 1 < t.len() { skip_type(t, i + 1) } else { i + 1 },
        b'@' if t.get(i + 1) == Some(&b'"') => t[i + 2..].iter().position(|c| *c == b'"').map(|p| i + 3 + p).unwrap_or(t.len()),
        b'@' if t.get(i + 1) == Some(&b'?') => i + 2,
        open @ (b'{' | b'(' | b'[') => {
            let mut depth = 0;
            let mut j = i;
            while j < t.len() {
                if t[j] == open {
                    depth += 1;
                } else if t[j] == close(open) {
                    depth -= 1;
                    if depth == 0 {
                        return j + 1;
                    }
                }
                j += 1;
            }
            t.len()
        }
        _ => i + 1,
    }
}

fn ns_copy_object(m: &mut Machine) {
    let (obj, extra, _zone): (Id, u32, u32) = m.args();
    if obj == 0 {
        m.ret_u32(0);
        return;
    }
    let cls = isa(m, obj);
    let size = m.objc.classes.get(&cls).map(|c| c.instance_size).unwrap_or(4);
    let copy = super::alloc_object_extra(m, cls, extra);
    if size > 4 {
        let bytes = m.mem().bytes(obj + 4, size - 4).to_vec();
        m.mem_mut().write_bytes(copy + 4, &bytes);
    }
    m.ret_u32(copy);
}

fn copy_type_to(m: &mut Machine, t: &[u8], out: GuestPtr, len: u32) {
    if out == 0 || len == 0 {
        return;
    }
    let n = t.len().min(len as usize - 1);
    m.mem_mut().write_bytes(out, &t[..n]);
    m.mem_mut().fill(out + n as u32, 0, len - n as u32);
}

fn encoded_types(t: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let start = i;
        while i < t.len() && b"rnNoORV".contains(&t[i]) {
            i += 1;
        }
        if i >= t.len() {
            break;
        }
        i = skip_type(t, i);
        out.push(t[start..i].to_vec());
        while i < t.len() && (t[i].is_ascii_digit() || t[i] == b'-' || t[i] == b'+') {
            i += 1;
        }
    }
    out
}

fn method_get_return_type(m: &mut Machine) {
    let (h, out, len): (GuestPtr, GuestPtr, u32) = m.args();
    let types = if h == 0 { Vec::new() } else { m.mem().cstr_bytes(m.mem().read_u32(h + 4)).to_vec() };
    let t = encoded_types(&types).into_iter().next().unwrap_or_default();
    copy_type_to(m, &t, out, len);
}

fn method_get_argument_type(m: &mut Machine) {
    let (h, index, out, len): (GuestPtr, u32, GuestPtr, u32) = m.args();
    let types = if h == 0 { Vec::new() } else { m.mem().cstr_bytes(m.mem().read_u32(h + 4)).to_vec() };
    let t = encoded_types(&types).into_iter().nth(index as usize + 1).unwrap_or_default();
    copy_type_to(m, &t, out, len);
}

fn method_get_implementation(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let r = if h == 0 { 0 } else { m.mem().read_u32(h + 8) };
    m.ret_u32(r);
}

fn method_set_implementation(m: &mut Machine) {
    let (h, imp): (GuestPtr, GuestPtr) = m.args();
    if h == 0 {
        m.ret_u32(0);
        return;
    }
    let old = m.mem().read_u32(h + 8);
    m.mem_mut().write_u32(h + 8, imp);
    for c in m.objc.classes.values_mut() {
        for meth in c.methods.values_mut() {
            if meth.handle == h {
                meth.imp = imp;
            }
        }
    }
    crate::objc::invalidate_caches(m);
    m.ret_u32(old);
}

fn objc_get_class_list(m: &mut Machine) {
    let (buf, count): (GuestPtr, i32) = m.args();
    let mut all: Vec<Class> = m.objc.classes.iter().filter(|(_, c)| !c.is_meta).map(|(k, _)| *k).collect();
    all.sort_unstable();
    if buf != 0 {
        for (i, c) in all.iter().take(count.max(0) as usize).enumerate() {
            m.mem_mut().write_u32(buf + i as u32 * 4, *c);
        }
    }
    m.ret_i32(all.len() as i32);
}

fn objc_copy_class_list(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let mut all: Vec<Class> = m.objc.classes.iter().filter(|(_, c)| !c.is_meta).map(|(k, _)| *k).collect();
    all.sort_unstable();
    let r = guest_array(m, &all, out);
    m.ret_u32(r);
}

fn objc_copy_image_names(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let exe = m.fs.guest_executable_path();
    let p = m.alloc_static_cstr(&exe);
    let r = guest_array(m, &[p], out);
    m.ret_u32(r);
}

fn objc_copy_class_names_for_image(m: &mut Machine) {
    let (image, out): (GuestPtr, GuestPtr) = m.args();
    let exe = m.fs.guest_executable_path();
    let wanted = if image == 0 { String::new() } else { m.mem().cstr(image) };
    let same_file = |a: &str, b: &str| a.rsplit('/').next() == b.rsplit('/').next();
    let mut classes: Vec<Class> = if !wanted.is_empty() && (wanted == exe || same_file(&wanted, &exe)) {
        m.objc.classes.iter().filter(|(_, c)| !c.is_meta && !c.host).map(|(k, _)| *k).collect()
    } else {
        Vec::new()
    };
    classes.sort_unstable();
    let names: Vec<GuestPtr> = classes.into_iter().map(|c| class_name_cstr(m, c)).collect();
    let r = guest_array(m, &names, out);
    m.ret_u32(r);
}

fn object_get_class_name(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj == NIL {
        let p = m.alloc_static_cstr("nil");
        m.ret_u32(p);
        return;
    }
    let cls = isa(m, obj);
    let r = class_name_cstr(m, cls);
    m.ret_u32(r);
}

pub fn class_name_cstr(m: &mut Machine, cls: Class) -> GuestPtr {
    if let Some(p) = m.objc.class_name_cstrs.get(&cls) {
        return *p;
    }
    let name = m.objc.class_name(cls).to_string();
    let p = m.alloc_static_cstr(&name);
    m.objc.class_name_cstrs.insert(cls, p);
    p
}

fn ns_allocate_object(m: &mut Machine) {
    let (cls, extra, _zone): (Class, u32, GuestPtr) = m.args();
    let r = super::alloc_object_extra(m, cls, extra);
    m.ret_u32(r);
}

fn class_create_instance(m: &mut Machine) {
    let (cls, extra): (Class, u32) = m.args();
    if cls == 0 {
        m.ret_u32(0);
        return;
    }
    let r = super::alloc_object_extra(m, cls, extra);
    m.ret_u32(r);
}

fn construct_instance(m: &mut Machine) {
    let (cls, bytes): (Class, GuestPtr) = m.args();
    if cls == 0 || bytes == 0 {
        m.ret_u32(0);
        return;
    }
    let r = super::construct_instance(m, cls, bytes);
    m.ret_u32(r);
}

fn destruct_instance(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj != 0 {
        super::destruct_instance(m, obj);
    }
    m.ret_u32(obj);
}

fn object_dispose(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj != NIL {
        super::free_object(m, obj);
    }
    m.ret_u32(NIL);
}

fn class_get_instance_size(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    let r = m.objc.classes.get(&cls).map(|c| c.instance_size).unwrap_or(0);
    m.ret_u32(r);
}

fn class_get_instance_variable(m: &mut Machine) {
    let (cls, name): (Class, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    let r = find_ivar(m, cls, &n).map(|i| i.handle).unwrap_or(0);
    m.ret_u32(r);
}

fn class_get_ivar_layout(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    let r = match m.objc.classes.get(&cls) {
        Some(c) => m.mem().read_u32(c.ro + 12),
        None => 0,
    };
    m.ret_u32(r);
}

fn class_get_superclass(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    let r = m.objc.superclass_of(cls);
    m.ret_u32(r);
}

fn class_get_name(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    let r = match m.objc.classes.get(&cls) {
        Some(c) => m.mem().read_u32(c.ro + 16),
        None => 0,
    };
    m.ret_u32(r);
}

fn objc_get_class(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let r = m.objc.class_named(&n).unwrap_or(0);
    m.ret_u32(r);
}

fn sel_register_name(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let r = register_sel(m, &n);
    m.ret_u32(r);
}

fn sel_get_name(m: &mut Machine) {
    let (s,): (Sel,) = m.args();
    m.ret_u32(s);
}

fn ivar_get_name(m: &mut Machine) {
    let (ivar,): (GuestPtr,) = m.args();
    let r = if ivar == 0 { 0 } else { m.mem().read_u32(ivar + 4) };
    m.ret_u32(r);
}

fn ivar_get_type_encoding(m: &mut Machine) {
    let (ivar,): (GuestPtr,) = m.args();
    let r = if ivar == 0 { 0 } else { m.mem().read_u32(ivar + 8) };
    m.ret_u32(r);
}

fn sel_is_equal(m: &mut Machine) {
    let (a, b): (Sel, Sel) = m.args();
    m.ret_u32((a == b) as u32);
}

fn ivar_get_offset(m: &mut Machine) {
    let (ivar,): (GuestPtr,) = m.args();
    let r = match ivar_by_handle(m, ivar) {
        Some(i) if i.offset_ptr != 0 => m.mem().read_u32(i.offset_ptr),
        _ => 0,
    };
    m.ret_u32(r);
}

fn protocol_name(m: &Machine, p: GuestPtr) -> String {
    m.mem().cstr(m.mem().read_u32(p + 4))
}

fn protocol_conforms(m: &Machine, p: GuestPtr, other: GuestPtr, depth: u32) -> bool {
    if p == 0 || other == 0 || depth > 64 {
        return false;
    }
    if p == other || protocol_name(m, p) == protocol_name(m, other) {
        return true;
    }
    let list = m.mem().read_u32(p + 8);
    if list == 0 {
        return false;
    }
    let count = m.mem().read_u32(list);
    (0..count).any(|i| protocol_conforms(m, m.mem().read_u32(list + 4 + i * 4), other, depth + 1))
}

pub fn class_conforms_to_protocol(m: &Machine, mut cls: Class, proto: GuestPtr) -> bool {
    while cls != 0 {
        let Some(info) = m.objc.classes.get(&cls) else {
            return false;
        };
        if info.protocols.iter().any(|p| protocol_conforms(m, *p, proto, 0)) {
            return true;
        }
        cls = info.superclass;
    }
    false
}

fn protocol_conforms_to_protocol(m: &mut Machine) {
    let (p, other): (GuestPtr, GuestPtr) = m.args();
    let r = protocol_conforms(m, p, other, 0);
    m.ret_bool(r);
}

fn method_list_offset(required: bool, instance: bool) -> u32 {
    match (required, instance) {
        (true, true) => 12,
        (true, false) => 16,
        (false, true) => 20,
        (false, false) => 24,
    }
}

fn protocol_copy_method_description_list(m: &mut Machine) {
    let (p, required, instance, out_count): (GuestPtr, bool, bool, GuestPtr) = m.args();
    let list = if p == 0 {
        0
    } else {
        m.mem().read_u32(p + method_list_offset(required, instance))
    };
    let count = if list == 0 { 0 } else { m.mem().read_u32(list + 4) };
    if out_count != 0 {
        m.mem_mut().write_u32(out_count, count);
    }
    if count == 0 {
        m.ret_u32(0);
        return;
    }
    let entsize = (m.mem().read_u32(list) & !3).max(12);
    let buf = m.heap.alloc(count * 8);
    for i in 0..count {
        let e = list + 8 + i * entsize;
        let name = m.mem().read_u32(e);
        let types = m.mem().read_u32(e + 4);
        m.mem_mut().write_u32(buf + i * 8, name);
        m.mem_mut().write_u32(buf + i * 8 + 4, types);
    }
    m.ret_u32(buf);
}

fn protocol_get_method_description(m: &mut Machine) {
    let (dest, p, sel, required, instance): (GuestPtr, GuestPtr, Sel, bool, bool) = m.args();
    let mut found = (0u32, 0u32);
    if p != 0 {
        let list = m.mem().read_u32(p + method_list_offset(required, instance));
        if list != 0 {
            let entsize = (m.mem().read_u32(list) & !3).max(12);
            let count = m.mem().read_u32(list + 4);
            for i in 0..count {
                let e = list + 8 + i * entsize;
                if m.mem().read_u32(e) == sel {
                    found = (sel, m.mem().read_u32(e + 4));
                    break;
                }
            }
        }
    }
    m.mem_mut().write_u32(dest, found.0);
    m.mem_mut().write_u32(dest + 4, found.1);
}

fn protocol_copy_protocol_list(m: &mut Machine) {
    let (p, out_count): (GuestPtr, GuestPtr) = m.args();
    let list = if p == 0 { 0 } else { m.mem().read_u32(p + 8) };
    let count = if list == 0 { 0 } else { m.mem().read_u32(list) };
    if out_count != 0 {
        m.mem_mut().write_u32(out_count, count);
    }
    if count == 0 {
        m.ret_u32(0);
        return;
    }
    let buf = m.heap.alloc((count + 1) * 4);
    for i in 0..count {
        let v = m.mem().read_u32(list + 4 + i * 4);
        m.mem_mut().write_u32(buf + i * 4, v);
    }
    m.mem_mut().write_u32(buf + count * 4, 0);
    m.ret_u32(buf);
}

fn objc_personality_v0(m: &mut Machine) {
    m.crash("___objc_personality_v0 must only be driven by the SjLj unwinder");
}

fn objc_msg_send_super(m: &mut Machine) {
    let (sup, sel): (GuestPtr, Sel) = m.args();
    let recv = m.mem().read_u32(sup);
    let start = m.mem().read_u32(sup + 4);
    if recv == NIL {
        m.cpu.set_reg(0, 0);
        m.cpu.set_reg(1, 0);
        return;
    }
    let imp = lookup_from_class(m, recv, start, sel);
    m.cpu.set_reg(0, recv);
    dispatch_imp(m, imp);
}

fn objc_msg_send_super_stret(m: &mut Machine) {
    let (_dest, sup, sel): (GuestPtr, GuestPtr, Sel) = m.args();
    let recv = m.mem().read_u32(sup);
    let start = m.mem().read_u32(sup + 4);
    if recv == NIL {
        return;
    }
    let imp = lookup_from_class(m, recv, start, sel);
    m.cpu.set_reg(1, recv);
    dispatch_imp(m, imp);
}

fn objc_pool_push(m: &mut Machine) {
    let depth = m.objc.pools.len() as u32 + 1;
    super::push_pool(m);
    m.ret_u32(depth);
}

fn objc_pool_pop(m: &mut Machine) {
    let (token,): (u32,) = m.args();
    while m.objc.pools.len() as u32 >= token.max(1) {
        super::pop_pool(m);
    }
}

fn objc_set_associated(m: &mut Machine) {
    let (obj, key, value, policy): (Id, GuestPtr, Id, u32) = m.args();
    if obj == NIL {
        return;
    }
    let (v, retained) = match policy & 0xff {
        0 => (value, false),
        1 => (retain(m, value), true),
        3 => (if value == NIL { NIL } else { msg(m, value, "copy", &[]) }, true),
        other => m.crash(&format!("objc_setAssociatedObject with policy {other:#x} is not a valid association policy")),
    };
    let old = if v == NIL {
        m.objc.associated.get_mut(&obj).and_then(|a| a.remove(&key))
    } else {
        m.objc.associated.entry(obj).or_default().insert(key, (v, retained))
    };
    if let Some((o, true)) = old {
        release(m, o);
    }
}

fn objc_get_associated(m: &mut Machine) {
    let (obj, key): (Id, GuestPtr) = m.args();
    let r = m.objc.associated.get(&obj).and_then(|a| a.get(&key)).map(|x| x.0).unwrap_or(NIL);
    m.ret_u32(r);
}

fn objc_remove_associated(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if let Some(a) = m.objc.associated.remove(&obj) {
        for (v, retained) in a.into_values() {
            if retained {
                release(m, v);
            }
        }
    }
}

fn weak_unregister(m: &mut Machine, slot: GuestPtr) {
    let old = m.mem().read_u32(slot);
    if old != NIL {
        if let Some(v) = m.objc.weak_refs.get_mut(&old) {
            v.retain(|s| *s != slot);
        }
    }
}

fn weak_register(m: &mut Machine, slot: GuestPtr, obj: Id) {
    m.mem_mut().write_u32(slot, obj);
    if obj != NIL {
        m.objc.weak_refs.entry(obj).or_default().push(slot);
    }
}

fn objc_init_weak(m: &mut Machine) {
    let (slot, obj): (GuestPtr, Id) = m.args();
    weak_register(m, slot, obj);
    m.ret_u32(obj);
}

fn objc_store_weak(m: &mut Machine) {
    let (slot, obj): (GuestPtr, Id) = m.args();
    weak_unregister(m, slot);
    weak_register(m, slot, obj);
    m.ret_u32(obj);
}

fn objc_load_weak_retained(m: &mut Machine) {
    let (slot,): (GuestPtr,) = m.args();
    let v = m.mem().read_u32(slot);
    let r = retain(m, v);
    m.ret_u32(r);
}

fn objc_load_weak(m: &mut Machine) {
    let (slot,): (GuestPtr,) = m.args();
    let v = m.mem().read_u32(slot);
    let v = retain(m, v);
    let r = autorelease(m, v);
    m.ret_u32(r);
}

fn objc_destroy_weak(m: &mut Machine) {
    let (slot,): (GuestPtr,) = m.args();
    weak_unregister(m, slot);
    m.mem_mut().write_u32(slot, 0);
}

fn objc_copy_weak(m: &mut Machine) {
    let (to, from): (GuestPtr, GuestPtr) = m.args();
    let v = m.mem().read_u32(from);
    weak_register(m, to, v);
}

fn objc_move_weak(m: &mut Machine) {
    let (to, from): (GuestPtr, GuestPtr) = m.args();
    let v = m.mem().read_u32(from);
    weak_unregister(m, from);
    m.mem_mut().write_u32(from, 0);
    weak_register(m, to, v);
}

fn set_property_with(m: &mut Machine, copy: bool) {
    let (this, _cmd, new_value, offset): (Id, Sel, Id, i32) = m.args();
    let slot = (this as i32 + offset) as u32;
    let new = if copy { if new_value == NIL { NIL } else { msg(m, new_value, "copy", &[]) } } else { retain(m, new_value) };
    let old = m.mem().read_u32(slot);
    m.mem_mut().write_u32(slot, new);
    release(m, old);
}

fn objc_set_property_plain(m: &mut Machine) {
    set_property_with(m, false)
}

fn objc_set_property_copy(m: &mut Machine) {
    set_property_with(m, true)
}

fn objc_copy_cpp_object_atomic(m: &mut Machine) {
    let (dest, src, helper): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    m.call_guest(helper, &[dest, src]);
}

fn class_replace_method(m: &mut Machine) {
    let (cls, sel, imp, _types): (Class, Sel, GuestPtr, GuestPtr) = m.args();
    let existing = m.objc.classes.get(&cls).and_then(|c| c.methods.get(&sel).copied());
    match existing {
        Some(meth) => {
            if meth.handle != 0 {
                m.mem_mut().write_u32(meth.handle + 8, imp);
            }
            if let Some(c) = m.objc.classes.get_mut(&cls) {
                c.methods.insert(sel, super::Method { imp, handle: meth.handle });
            }
            crate::objc::invalidate_caches(m);
            m.ret_u32(meth.imp);
        }
        None => {
            if !m.objc.classes.contains_key(&cls) {
                m.ret_u32(0);
                return;
            }
            let handle = super::alloc_method_handle(m, sel, imp);
            if let Some(c) = m.objc.classes.get_mut(&cls) {
                c.methods.insert(sel, super::Method { imp, handle });
            }
            crate::objc::invalidate_caches(m);
            m.ret_u32(0);
        }
    }
}

fn msg_forward(m: &mut Machine) {
    let (recv, sel): (Id, Sel) = m.args();
    if recv == NIL {
        m.cpu.set_reg(0, 0);
        m.cpu.set_reg(1, 0);
        return;
    }
    let cls = super::isa(m, recv);
    let imp = super::forward_message(m, recv, cls, sel, false);
    dispatch_imp(m, imp);
}

fn msg_forward_stret(m: &mut Machine) {
    let (_dest, recv, sel): (GuestPtr, Id, Sel) = m.args();
    if recv == NIL {
        return;
    }
    let cls = super::isa(m, recv);
    let imp = super::forward_message(m, recv, cls, sel, true);
    dispatch_imp(m, imp);
}

fn class_get_method_implementation(m: &mut Machine) {
    let (cls, sel): (Class, Sel) = m.args();
    let r = match m.objc.lookup_imp(cls, sel) {
        Some(imp) => imp,
        None => crate::dyld::resolve_symbol(m, "__objc_msgForward").unwrap_or(0),
    };
    m.ret_u32(r);
}

fn class_conforms_fn(m: &mut Machine) {
    let (cls, proto): (Class, GuestPtr) = m.args();
    let r = cls != 0 && proto != 0 && class_conforms_to_protocol(m, cls, proto);
    m.ret_bool(r);
}

fn ns_string_from_protocol(m: &mut Machine) {
    let (proto,): (GuestPtr,) = m.args();
    if proto == 0 {
        m.ret_u32(NIL);
        return;
    }
    let name = m.mem().cstr(m.mem().read_u32(proto + 4));
    let r = crate::foundation::string::new_autoreleased(m, &name);
    m.ret_u32(r);
}

fn class_responds_to_selector(m: &mut Machine) {
    let (cls, sel): (Class, Sel) = m.args();
    let r = cls != 0 && sel != 0 && m.objc.lookup_imp(cls, sel).is_some();
    m.ret_bool(r);
}

fn class_is_meta_class(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    let r = m.objc.classes.get(&cls).is_some_and(|c| c.is_meta);
    m.ret_bool(r);
}

fn objc_get_meta_class(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let r = m.objc.class_named(&n).map(|c| m.objc.metaclass_of(c)).unwrap_or(0);
    m.ret_u32(r);
}

fn objc_get_required_class(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    match m.objc.class_named(&n) {
        Some(c) => m.ret_u32(c),
        None => m.crash(&format!("objc_getRequiredClass: class {n} does not exist")),
    }
}

fn objc_allocate_class_pair(m: &mut Machine) {
    let (superclass, name_ptr, _extra): (Class, GuestPtr, u32) = m.args();
    if superclass != 0 && !m.objc.classes.contains_key(&superclass) {
        m.crash(&format!("objc_allocateClassPair with invalid superclass {superclass:#x}"));
    }
    let name = m.mem().cstr(name_ptr);
    let taken = m.objc.class_by_name.contains_key(&name) || m.objc.classes.values().any(|c| !c.is_meta && c.name == name);
    if taken {
        m.ret_u32(0);
        return;
    }
    let r = super::allocate_class_pair(m, superclass, &name);
    m.ret_u32(r);
}

fn objc_initialize_class_pair(m: &mut Machine) {
    let (superclass, name_ptr, cls, meta): (Class, GuestPtr, Class, Class) = m.args();
    if superclass != 0 && !m.objc.classes.contains_key(&superclass) {
        m.crash(&format!("objc_initializeClassPair with invalid superclass {superclass:#x}"));
    }
    let name = m.mem().cstr(name_ptr);
    let taken = m.objc.class_by_name.contains_key(&name) || m.objc.classes.contains_key(&cls) || m.objc.classes.contains_key(&meta);
    if taken {
        m.ret_u32(0);
        return;
    }
    let r = super::initialize_class_pair(m, superclass, &name, cls, meta);
    m.ret_u32(r);
}

fn objc_read_class_pair(m: &mut Machine) {
    let (cls, _info): (Class, GuestPtr) = m.args();
    let r = super::load::read_class_pair(m, cls);
    m.ret_u32(r);
}

fn objc_register_class_pair(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    if !super::register_class_pair(m, cls) {
        m.crash(&format!("objc_registerClassPair with a class that was not allocated by objc_allocateClassPair ({cls:#x})"));
    }
}

fn objc_dispose_class_pair(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    let Some(info) = m.objc.classes.get(&cls).filter(|c| !c.is_meta && !c.host) else {
        m.crash(&format!("objc_disposeClassPair with a class that was not allocated by objc_allocateClassPair ({cls:#x})"));
    };
    let (name, meta) = (info.name.clone(), info.metaclass);
    if m.objc.classes.iter().any(|(k, c)| *k != cls && *k != meta && (c.superclass == cls || c.superclass == meta)) {
        crate::libc::write_stderr(format!("objc[{}]: objc_disposeClassPair: class '{name}' still has subclasses; not disposing\n", std::process::id()).as_bytes());
        return;
    }
    m.objc.classes.remove(&cls);
    m.objc.classes.remove(&meta);
    m.objc.class_of_meta.remove(&meta);
    if m.objc.class_by_name.get(&name) == Some(&cls) {
        m.objc.class_by_name.remove(&name);
    }
    super::invalidate_caches(m);
}

fn object_set_class(m: &mut Machine) {
    let (obj, cls): (Id, Class) = m.args();
    if obj == NIL {
        m.ret_u32(0);
        return;
    }
    if !m.objc.classes.contains_key(&cls) {
        m.crash(&format!("object_setClass with invalid class {cls:#x}"));
    }
    let old = m.mem().read_u32(obj);
    m.mem_mut().write_u32(obj, cls);
    m.ret_u32(old);
}

fn object_get_ivar(m: &mut Machine) {
    let (obj, ivar): (Id, GuestPtr) = m.args();
    if obj == NIL || ivar == 0 {
        m.ret_u32(0);
        return;
    }
    let off = m.mem().read_u32(m.mem().read_u32(ivar));
    let r = m.mem().read_u32(obj + off);
    m.ret_u32(r);
}

fn object_get_instance_variable(m: &mut Machine) {
    let (obj, name, out): (Id, GuestPtr, GuestPtr) = m.args();
    if obj == NIL || name == 0 {
        m.ret_u32(0);
        return;
    }
    let n = m.mem().cstr(name);
    let cls = isa(m, obj);
    let Some(iv) = find_ivar(m, cls, &n) else {
        m.ret_u32(0);
        return;
    };
    if out != 0 {
        let off = m.mem().read_u32(m.mem().read_u32(iv.handle));
        let v = m.mem().read_u32(obj + off);
        m.mem_mut().write_u32(out, v);
    }
    m.ret_u32(iv.handle);
}

fn object_set_instance_variable(m: &mut Machine) {
    let (obj, name, value): (Id, GuestPtr, u32) = m.args();
    if obj == NIL || name == 0 {
        m.ret_u32(0);
        return;
    }
    let n = m.mem().cstr(name);
    let cls = isa(m, obj);
    let Some(iv) = find_ivar(m, cls, &n) else {
        m.ret_u32(0);
        return;
    };
    let off = m.mem().read_u32(m.mem().read_u32(iv.handle));
    m.mem_mut().write_u32(obj + off, value);
    m.ret_u32(iv.handle);
}

fn object_get_indexed_ivars(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    if obj == NIL {
        m.ret_u32(0);
        return;
    }
    let cls = isa(m, obj);
    let size = m.objc.classes.get(&cls).map(|c| c.instance_size).unwrap_or(4);
    m.ret_u32(obj + ((size + 7) & !7));
}

fn method_exchange_implementations(m: &mut Machine) {
    let (a, b): (GuestPtr, GuestPtr) = m.args();
    if a == 0 || b == 0 {
        return;
    }
    let ia = m.mem().read_u32(a + 8);
    let ib = m.mem().read_u32(b + 8);
    m.mem_mut().write_u32(a + 8, ib);
    m.mem_mut().write_u32(b + 8, ia);
    for c in m.objc.classes.values_mut() {
        for meth in c.methods.values_mut() {
            if meth.handle == a {
                meth.imp = ib;
            } else if meth.handle == b {
                meth.imp = ia;
            }
        }
    }
    crate::objc::invalidate_caches(m);
}

fn objc_get_protocol(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let r = m.objc.protocols.get(&n).copied().unwrap_or(0);
    m.ret_u32(r);
}

fn protocol_get_name(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let r = if p == 0 { 0 } else { m.mem().read_u32(p + 4) };
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_objc_msgSend", objc_msg_send),
    ("_objc_msgSend_stret", objc_msg_send_stret),
    ("__objc_msgForward", msg_forward),
    ("__objc_msgForward_stret", msg_forward_stret),
    ("_objc_msgSendSuper2", objc_msg_send_super2),
    ("_objc_msgSendSuper", objc_msg_send_super),
    ("_objc_msgSendSuper_stret", objc_msg_send_super_stret),
    ("_objc_autoreleasePoolPush", objc_pool_push),
    ("_objc_autoreleasePoolPop", objc_pool_pop),
    ("_objc_setAssociatedObject", objc_set_associated),
    ("_objc_getAssociatedObject", objc_get_associated),
    ("_objc_removeAssociatedObjects", objc_remove_associated),
    ("_objc_initWeak", objc_init_weak),
    ("_objc_storeWeak", objc_store_weak),
    ("_objc_loadWeakRetained", objc_load_weak_retained),
    ("_objc_loadWeak", objc_load_weak),
    ("_objc_destroyWeak", objc_destroy_weak),
    ("_objc_copyWeak", objc_copy_weak),
    ("_objc_moveWeak", objc_move_weak),
    ("_objc_setProperty_atomic", objc_set_property_plain),
    ("_objc_setProperty_nonatomic", objc_set_property_plain),
    ("_objc_setProperty_atomic_copy", objc_set_property_copy),
    ("_objc_setProperty_nonatomic_copy", objc_set_property_copy),
    ("_objc_copyCppObjectAtomic", objc_copy_cpp_object_atomic),
    ("_class_replaceMethod", class_replace_method),
    ("_class_getMethodImplementation", class_get_method_implementation),
    ("_class_conformsToProtocol", class_conforms_fn),
    ("_NSStringFromProtocol", ns_string_from_protocol),
    ("_objc_msgSendSuper2_stret", objc_msg_send_super2_stret),
    ("_objc_retain", objc_retain),
    ("_objc_release", objc_release),
    ("_objc_autorelease", objc_autorelease),
    ("__objc_rootAutorelease", objc_root_autorelease),
    ("_objc_retainAutorelease", objc_retain_autorelease),
    ("_objc_autoreleaseReturnValue", objc_autorelease),
    ("_objc_retainAutoreleaseReturnValue", objc_retain_autorelease),
    (
        "_objc_retainAutoreleasedReturnValue",
        objc_retain_autoreleased_return_value,
    ),
    ("_objc_storeStrong", objc_store_strong),
    ("_class_addIvar", class_add_ivar),
    ("__objc_deallocOnMainThreadHelper", dealloc_on_main_thread_helper),
    ("_objc_unsafeClaimAutoreleasedReturnValue", objc_unsafe_claim_autoreleased_return_value),
    ("_objc_getProperty", objc_get_property),
    ("_objc_setProperty", objc_set_property),
    ("_objc_copyStruct", objc_copy_struct),
    ("_objc_enumerationMutation", objc_enumeration_mutation),
    ("_objc_exception_throw", objc_exception_throw),
    ("_objc_exception_rethrow", objc_exception_rethrow),
    ("_objc_begin_catch", objc_begin_catch),
    ("_objc_end_catch", objc_end_catch),
    ("_object_getClass", object_get_class),
    ("_object_setIvar", object_set_ivar),
    ("_class_addMethod", class_add_method),
    ("_objc_allocateClassPair", objc_allocate_class_pair),
    ("_objc_registerClassPair", objc_register_class_pair),
    ("_objc_disposeClassPair", objc_dispose_class_pair),
    ("_objc_initializeClassPair", objc_initialize_class_pair),
    ("_objc_readClassPair", objc_read_class_pair),
    ("_class_getInstanceMethod", class_get_instance_method),
    ("_class_getInstanceSize", class_get_instance_size),
    ("_class_getInstanceVariable", class_get_instance_variable),
    ("_class_getIvarLayout", class_get_ivar_layout),
    ("_class_getSuperclass", class_get_superclass),
    ("_class_getName", class_get_name),
    ("_objc_getClass", objc_get_class),
    ("_objc_lookUpClass", objc_get_class),
    ("_objc_getClassList", objc_get_class_list),
    ("_objc_copyClassList", objc_copy_class_list),
    ("_objc_copyClassNamesForImage", objc_copy_class_names_for_image),
    ("_objc_copyImageNames", objc_copy_image_names),
    ("_object_getClassName", object_get_class_name),
    ("_class_copyMethodList", class_copy_method_list),
    ("_class_copyProtocolList", class_copy_protocol_list),
    ("_class_addProtocol", class_add_protocol),
    ("_class_copyIvarList", class_copy_ivar_list),
    ("_class_copyPropertyList", class_copy_property_list),
    ("_class_getProperty", class_get_property),
    ("_class_getClassMethod", class_get_class_method),
    ("_property_getName", property_get_name),
    ("_property_getAttributes", property_get_attributes),
    ("_class_addProperty", class_add_property),
    ("_class_replaceProperty", class_replace_property),
    ("_property_copyAttributeList", property_copy_attribute_list),
    ("_property_copyAttributeValue", property_copy_attribute_value),
    ("_method_getName", method_get_name),
    ("_method_getDescription", method_get_description),
    ("_method_getTypeEncoding", method_get_type_encoding),
    ("_method_getReturnType", method_get_return_type),
    ("_method_getArgumentType", method_get_argument_type),
    ("_NSCopyObject", ns_copy_object),
    ("_method_getNumberOfArguments", method_get_number_of_arguments),
    ("_method_getImplementation", method_get_implementation),
    ("_method_setImplementation", method_set_implementation),
    ("_NSAllocateObject", ns_allocate_object),
    ("_class_createInstance", class_create_instance),
    ("_objc_constructInstance", construct_instance),
    ("_objc_destructInstance", destruct_instance),
    ("_object_dispose", object_dispose),
    ("_sel_registerName", sel_register_name),
    ("_sel_getUid", sel_register_name),
    ("_class_respondsToSelector", class_responds_to_selector),
    ("_class_isMetaClass", class_is_meta_class),
    ("_objc_getMetaClass", objc_get_meta_class),
    ("_objc_getRequiredClass", objc_get_required_class),
    ("_object_setClass", object_set_class),
    ("_object_getIvar", object_get_ivar),
    ("_object_getInstanceVariable", object_get_instance_variable),
    ("_object_setInstanceVariable", object_set_instance_variable),
    ("_object_getIndexedIvars", object_get_indexed_ivars),
    ("_method_exchangeImplementations", method_exchange_implementations),
    ("_objc_getProtocol", objc_get_protocol),
    ("_protocol_getName", protocol_get_name),
    ("_sel_getName", sel_get_name),
    ("_ivar_getName", ivar_get_name),
    ("_ivar_getTypeEncoding", ivar_get_type_encoding),
    ("_sel_isEqual", sel_is_equal),
    ("_ivar_getOffset", ivar_get_offset),
    ("_protocol_conformsToProtocol", protocol_conforms_to_protocol),
    (
        "_protocol_copyMethodDescriptionList",
        protocol_copy_method_description_list,
    ),
    ("_protocol_getMethodDescription", protocol_get_method_description),
    ("_protocol_copyProtocolList", protocol_copy_protocol_list),
    ("___objc_personality_v0", objc_personality_v0),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn counts_arguments_in_type_encodings() {
        assert_eq!(super::encoded_argument_count(b"v8@0:4"), 2);
        assert_eq!(super::encoded_argument_count(b"v24@0:4{CGRect={CGPoint=ff}{CGSize=ff}}8"), 3);
        assert_eq!(super::encoded_argument_count(b"@16@0:4r^v8@\"NSString\"12"), 4);
        let t = super::encoded_types(b"v24@0:4{CGRect={CGPoint=ff}{CGSize=ff}}8");
        assert_eq!(t[0], b"v".to_vec());
        assert_eq!(t[3], b"{CGRect={CGPoint=ff}{CGSize=ff}}".to_vec());
    }

    fn forward_to_constant(m: &mut crate::Machine) {
        let r = crate::foundation::string::get_or_constant(m, "forwarded");
        m.ret_u32(r);
    }

    #[test]
    fn msg_forward_runs_the_forwarding_path() {
        let mut b = Bench::new();
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchForwarder");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let fwd = crate::objc::sel(&mut b.m, "forwardingTargetForSelector:");
        let imp = crate::dyld::host_fn_trampoline(&mut b.m, "BenchForwarder forwardingTargetForSelector:", forward_to_constant);
        let types = b.cstr("@@::");
        assert_eq!(b.call_u32("_class_addMethod", &[cls, fwd, imp, types]) & 0xff, 1);
        b.call_u32("_objc_registerClassPair", &[cls]);
        let obj = b.call_u32("_class_createInstance", &[cls, 0]);
        let length = crate::objc::sel(&mut b.m, "length");
        let unknown = b.call_u32("_class_getMethodImplementation", &[cls, length]);
        assert_eq!(b.call_u32("__objc_msgForward", &[obj, length]), 9);
        assert_eq!(b.call_u32("__objc_msgForward", &[0, length]), 0);
        let forward = crate::dyld::resolve_symbol(&mut b.m, "__objc_msgForward").expect("__objc_msgForward");
        assert_eq!(unknown, forward);
    }

    #[test]
    fn class_add_ivar_before_registration() {
        let mut b = Bench::new();
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchIvarHolder");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let iv = b.cstr("_score");
        let ty = b.cstr("d");
        assert_eq!(b.call_u32("_class_addIvar", &[cls, iv, 8, 3, ty]) & 0xff, 1);
        assert_eq!(b.call_u32("_class_addIvar", &[cls, iv, 8, 3, ty]) & 0xff, 0);
        b.call_u32("_objc_registerClassPair", &[cls]);
        let other = b.cstr("_late");
        assert_eq!(b.call_u32("_class_addIvar", &[cls, other, 4, 2, ty]) & 0xff, 0);
        let h = b.call_u32("_class_getInstanceVariable", &[cls, iv]);
        assert_eq!(b.call_u32("_ivar_getOffset", &[h]), 8);
        assert_eq!(b.call_u32("_class_getInstanceSize", &[cls]), 16);
    }

    #[test]
    fn initialize_and_read_class_pairs() {
        let mut b = Bench::new();
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let base_meta = b.call_u32("_object_getClass", &[base]);
        let cls = b.alloc(20);
        let meta = b.alloc(20);
        let cname = b.cstr("BenchInitializedPair");
        assert_eq!(b.call_u32("_objc_initializeClassPair", &[base, cname, cls, meta]), cls);
        b.call_u32("_objc_registerClassPair", &[cls]);
        assert_eq!(b.call_u32("_objc_getClass", &[cname]), cls);
        assert_eq!(b.call_u32("_class_getSuperclass", &[cls]), base);
        let (again, again_meta) = (b.alloc(20), b.alloc(20));
        assert_eq!(b.call_u32("_objc_initializeClassPair", &[base, cname, again, again_meta]), 0);

        let rname = b.cstr("BenchReadPair");
        let (rcls, rmeta, ro, mro) = (b.alloc(20), b.alloc(20), b.alloc(40), b.alloc(40));
        let words = |cls_isa: u32, sup: u32, ro: u32| [cls_isa, sup, 0, 0, ro].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        b.write(rcls, &words(rmeta, base, ro));
        b.write(rmeta, &words(base_meta, base_meta, mro));
        let ro_words = |flags: u32, size: u32| [flags, size, size, 0, rname, 0, 0, 0, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        b.write(ro, &ro_words(0, 4));
        b.write(mro, &ro_words(1, 20));
        assert_eq!(b.call_u32("_objc_readClassPair", &[rcls, 0]), rcls);
        assert_eq!(b.call_u32("_objc_getClass", &[rname]), rcls);
        assert_eq!(b.call_u32("_class_getSuperclass", &[rcls]), base);
        let obj = b.call_u32("_class_createInstance", &[rcls, 0]);
        assert_eq!(b.call_u32("_object_getClass", &[obj]), rcls);
    }

    #[test]
    fn root_autorelease_and_object_dispose() {
        let mut b = Bench::new();
        let name = b.cstr("NSObject");
        let cls = b.call_u32("_objc_getClass", &[name]);
        let pool = b.call_u32("_objc_autoreleasePoolPush", &[]);
        let obj = b.call_u32("_class_createInstance", &[cls, 0]);
        assert_eq!(b.call_u32("__objc_rootAutorelease", &[obj]), obj);
        assert_eq!(b.call_u32("__objc_rootAutorelease", &[0]), 0);
        assert_eq!(super::super::retain_count(&b.m, obj), 1);
        b.call_u32("_objc_autoreleasePoolPop", &[pool]);
        assert_eq!(super::super::retain_count(&b.m, obj), u32::MAX);

        let obj = b.call_u32("_class_createInstance", &[cls, 0]);
        let slot = b.alloc(4);
        b.call_u32("_objc_initWeak", &[slot, obj]);
        assert_eq!(b.read_u32(slot), obj);
        assert_eq!(b.call_u32("_object_dispose", &[obj]), 0);
        assert_eq!(b.read_u32(slot), 0);
        assert_eq!(super::super::retain_count(&b.m, obj), u32::MAX);
        assert_eq!(b.call_u32("_object_dispose", &[0]), 0);
    }

    #[test]
    fn class_add_property_and_attribute_lists() {
        let mut b = Bench::new();
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let cname = b.cstr("BenchPropertyHolder");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, cname, 0]);
        b.call_u32("_objc_registerClassPair", &[cls]);
        let strs: Vec<u32> = ["T", "@\"NSString\"", "C", "", "N", "", "V", "_title"].iter().map(|s| b.cstr(s)).collect();
        let attrs = b.alloc(32);
        for (i, s) in strs.iter().enumerate() {
            b.write(attrs + i as u32 * 4, &s.to_le_bytes());
        }
        let name = b.cstr("title");
        assert_eq!(b.call_u32("_class_addProperty", &[cls, name, attrs, 4]) & 0xff, 1);
        assert_eq!(b.call_u32("_class_addProperty", &[cls, name, attrs, 4]) & 0xff, 0);
        let prop = b.call_u32("_class_getProperty", &[cls, name]);
        assert_ne!(prop, 0);
        let a = b.call_u32("_property_getAttributes", &[prop]);
        assert_eq!(b.read_cstr(a), "T@\"NSString\",C,N,V_title");
        let count = b.alloc(4);
        let list = b.call_u32("_class_copyPropertyList", &[cls, count]);
        assert_eq!(b.read_u32(count), 1);
        assert_eq!(b.read_u32(list), prop);
        let al = b.call_u32("_property_copyAttributeList", &[prop, count]);
        assert_eq!(b.read_u32(count), 4);
        let pairs: Vec<(String, String)> = (0..4).map(|i| (b.read_cstr(b.read_u32(al + i * 8)), b.read_cstr(b.read_u32(al + i * 8 + 4)))).collect();
        let want: Vec<(String, String)> = [("T", "@\"NSString\""), ("C", ""), ("N", ""), ("V", "_title")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(pairs, want);
        assert_eq!(b.read_u32(al + 32), 0);
        let v = b.cstr("V");
        let val = b.call_u32("_property_copyAttributeValue", &[prop, v]);
        assert_eq!(b.read_cstr(val), "_title");
        let r = b.cstr("R");
        assert_eq!(b.call_u32("_property_copyAttributeValue", &[prop, r]), 0);
        b.call_u32("_class_replaceProperty", &[cls, name, attrs, 1]);
        let a = b.call_u32("_property_getAttributes", &[prop]);
        assert_eq!(b.read_cstr(a), "T@\"NSString\"");
    }

    #[test]
    fn instance_variables_read_and_write_by_name() {
        let mut b = Bench::new();
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchNamedIvars");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let iv = b.cstr("_count");
        let ty = b.cstr("i");
        b.call_u32("_class_addIvar", &[cls, iv, 4, 2, ty]);
        b.call_u32("_objc_registerClassPair", &[cls]);
        let obj = b.call_u32("_class_createInstance", &[cls, 0]);
        let handle = b.call_u32("_class_getInstanceVariable", &[cls, iv]);
        assert_eq!(b.call_u32("_object_setInstanceVariable", &[obj, iv, 42]), handle);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_object_getInstanceVariable", &[obj, iv, out]), handle);
        assert_eq!(b.read_u32(out), 42);
        assert_eq!(b.call_u32("_object_getIvar", &[obj, handle]), 42);
        let missing = b.cstr("_missing");
        assert_eq!(b.call_u32("_object_getInstanceVariable", &[obj, missing, out]), 0);
        assert_eq!(b.read_u32(out), 42);
    }
}

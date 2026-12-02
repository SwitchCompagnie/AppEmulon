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

fn objc_retain_autorelease(m: &mut Machine) {
    let (obj,): (Id,) = m.args();
    let r = retain(m, obj);
    let r = autorelease(m, r);
    m.ret_u32(r);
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
    let (cls, sel, imp, _types): (Class, Sel, GuestPtr, GuestPtr) = m.args();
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
    if let Some(c) = m.objc.classes.get_mut(&cls) {
        c.methods.insert(sel, Method { imp, handle });
    }
    crate::objc::invalidate_caches(m);
    m.ret_bool(true);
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

fn property_list(m: &Machine, cls: Class) -> Vec<GuestPtr> {
    let Some(c) = m.objc.classes.get(&cls) else { return Vec::new() };
    if c.ro == 0 || c.host {
        return Vec::new();
    }
    let list = m.mem().read_u32(c.ro + 36);
    if list == 0 {
        return Vec::new();
    }
    let entsize = m.mem().read_u32(list) & 0xffff;
    let count = m.mem().read_u32(list + 4);
    (0..count).map(|i| list + 8 + i * entsize.max(8)).collect()
}

fn class_copy_property_list(m: &mut Machine) {
    let (cls, out): (Class, GuestPtr) = m.args();
    let items = property_list(m, cls);
    let r = guest_array(m, &items, out);
    m.ret_u32(r);
}

fn class_get_property(m: &mut Machine) {
    let (cls, name): (Class, GuestPtr) = m.args();
    let want = m.mem().cstr(name);
    let mut c = cls;
    while c != 0 {
        for p in property_list(m, c) {
            let n = m.mem().read_u32(p);
            if m.mem().cstr(n) == want {
                m.ret_u32(p);
                return;
            }
        }
        c = m.objc.classes.get(&c).map(|i| i.superclass).unwrap_or(0);
    }
    m.ret_u32(0);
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
    let target = crate::dyld::lookup_existing(m, "_objc_msgSend").unwrap_or(0);
    m.cpu.set_pc_with_thumb(target);
}

fn class_get_method_implementation(m: &mut Machine) {
    let (cls, sel): (Class, Sel) = m.args();
    let r = match m.objc.lookup_imp(cls, sel) {
        Some(imp) => imp,
        None => crate::dyld::host_fn_trampoline(m, "_objc_msgForward", msg_forward),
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

fn objc_register_class_pair(m: &mut Machine) {
    let (cls,): (Class,) = m.args();
    if !super::register_class_pair(m, cls) {
        m.crash(&format!("objc_registerClassPair with a class that was not allocated by objc_allocateClassPair ({cls:#x})"));
    }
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
    ("_objc_retainAutorelease", objc_retain_autorelease),
    ("_objc_autoreleaseReturnValue", objc_autorelease),
    ("_objc_retainAutoreleaseReturnValue", objc_retain_autorelease),
    (
        "_objc_retainAutoreleasedReturnValue",
        objc_retain_autoreleased_return_value,
    ),
    ("_objc_storeStrong", objc_store_strong),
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
    ("_method_getName", method_get_name),
    ("_method_getDescription", method_get_description),
    ("_method_getTypeEncoding", method_get_type_encoding),
    ("_method_getImplementation", method_get_implementation),
    ("_method_setImplementation", method_set_implementation),
    ("_NSAllocateObject", ns_allocate_object),
    ("_class_createInstance", class_create_instance),
    ("_objc_constructInstance", construct_instance),
    ("_objc_destructInstance", destruct_instance),
    ("_sel_registerName", sel_register_name),
    ("_sel_getUid", sel_register_name),
    ("_class_respondsToSelector", class_responds_to_selector),
    ("_class_isMetaClass", class_is_meta_class),
    ("_objc_getMetaClass", objc_get_meta_class),
    ("_objc_getRequiredClass", objc_get_required_class),
    ("_object_setClass", object_set_class),
    ("_object_getIvar", object_get_ivar),
    ("_object_getIndexedIvars", object_get_indexed_ivars),
    ("_method_exchangeImplementations", method_exchange_implementations),
    ("_objc_getProtocol", objc_get_protocol),
    ("_protocol_getName", protocol_get_name),
    ("_sel_getName", sel_get_name),
    ("_ivar_getName", ivar_get_name),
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

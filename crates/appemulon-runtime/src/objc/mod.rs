pub mod exceptions;
pub mod host_types;
mod functions;
pub mod guest_cache;
mod load;
mod missing;
mod sdk;

pub use exceptions::{
    ehtype_symbol, raise_exception, throw_objc_exception, thrown_ptr as exceptions_thrown_ptr,
    unwind as unwind_exception,
};
pub use functions::{class_conforms_to_protocol, FUNCTIONS};
pub use load::{load_image, run_load_methods};
pub use missing::unimplemented_selectors;

use crate::dyld::{host_fn_trampoline, Dyld};
use crate::{frameworks, HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

pub type Id = u32;
pub type Class = u32;
pub type Sel = u32;
pub const NIL: Id = 0;

pub const CLASS_T_SIZE: u32 = 20;
pub const CLASS_RO_SIZE: u32 = 40;
pub const RO_META: u32 = 1;
pub const RO_ROOT: u32 = 2;

pub struct ClassTemplate {
    pub name: &'static str,
    pub superclass: Option<&'static str>,
    pub class_methods: &'static [(&'static str, HostFn)],
    pub instance_methods: &'static [(&'static str, HostFn)],
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Method {
    pub imp: GuestPtr,
    pub handle: GuestPtr,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Ivar {
    pub name: String,
    pub offset_ptr: GuestPtr,
    pub handle: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ClassInfo {
    pub name: String,
    pub is_meta: bool,
    pub superclass: Class,
    pub metaclass: Class,
    pub instance_size: u32,
    pub methods: HashMap<Sel, Method>,
    pub ivars: Vec<Ivar>,
    pub protocols: Vec<GuestPtr>,
    pub ro: GuestPtr,
    pub initialized: bool,
    pub host: bool,
}

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ObjC {
    pub classes: HashMap<Class, ClassInfo>,
    pub class_by_name: HashMap<String, Class>,
    pub class_name_cstrs: HashMap<Class, GuestPtr>,
    sels: HashMap<String, Sel>,
    sel_names: HashMap<Sel, String>,
    cache: HashMap<(Class, Sel), GuestPtr>,
    pub refcounts: HashMap<Id, u32>,
    pub deallocating: std::collections::HashSet<Id>,
    pub host_data: HashMap<Id, crate::savestate::HostBox>,
    pub pools: Vec<Vec<Id>>,
    pub protocols: HashMap<String, GuestPtr>,
    pub empty_cache: GuestPtr,
    pub empty_vtable: GuestPtr,
    pub weak_refs: HashMap<Id, Vec<GuestPtr>>,
    pub unimplemented: std::collections::HashSet<Class>,
    pub pending_forward: Option<(Id, Sel, bool)>,
    pub class_of_meta: HashMap<Class, Class>,
    pub associated: HashMap<Id, HashMap<GuestPtr, (Id, bool)>>,
    cxx_chains: HashMap<Class, (Vec<GuestPtr>, Vec<GuestPtr>)>,
    pub guest_cache: guest_cache::State,
    pub added_properties: HashMap<Class, Vec<GuestPtr>>,
}

impl ObjC {
    pub fn sel_name(&self, sel: Sel) -> Option<&str> {
        self.sel_names.get(&sel).map(|s| s.as_str())
    }

    pub fn sel_lookup(&self, name: &str) -> Option<Sel> {
        self.sels.get(name).copied()
    }

    pub fn class_named(&self, name: &str) -> Option<Class> {
        self.class_by_name.get(name).copied()
    }

    pub fn is_class(&self, ptr: GuestPtr) -> bool {
        self.classes.contains_key(&ptr)
    }

    pub fn class_name(&self, cls: Class) -> &str {
        self.classes.get(&cls).map(|c| c.name.as_str()).unwrap_or("?")
    }

    pub fn host<T: 'static>(&self, id: Id) -> Option<&T> {
        self.host_data.get(&id).and_then(|b| b.downcast_ref::<T>())
    }

    pub fn host_mut<T: 'static>(&mut self, id: Id) -> Option<&mut T> {
        self.host_data.get_mut(&id).and_then(|b| b.downcast_mut::<T>())
    }

    pub fn set_host<T: 'static + serde::Serialize + serde::de::DeserializeOwned>(&mut self, id: Id, v: T) {
        self.host_data.insert(id, crate::savestate::HostBox::new(v));
    }

    pub fn invalidate_cache(&mut self) {
        self.cache.clear();
    }

    pub fn superclass_of(&self, cls: Class) -> Class {
        self.classes.get(&cls).map(|c| c.superclass).unwrap_or(0)
    }

    pub fn metaclass_of(&self, cls: Class) -> Class {
        self.classes.get(&cls).map(|c| c.metaclass).unwrap_or(0)
    }

    pub fn is_subclass(&self, mut cls: Class, ancestor: Class) -> bool {
        while cls != 0 {
            if cls == ancestor {
                return true;
            }
            cls = self.superclass_of(cls);
        }
        false
    }

    pub fn find_method(&self, cls: Class, sel: Sel) -> Option<Method> {
        let mut c = cls;
        while c != 0 {
            let info = self.classes.get(&c)?;
            if let Some(m) = info.methods.get(&sel) {
                return Some(*m);
            }
            c = info.superclass;
        }
        None
    }

    pub fn lookup_imp(&mut self, cls: Class, sel: Sel) -> Option<GuestPtr> {
        if let Some(imp) = self.cache.get(&(cls, sel)) {
            return Some(*imp);
        }
        let m = self.find_method(cls, sel)?;
        self.cache.insert((cls, sel), m.imp);
        Some(m.imp)
    }
}

pub fn register_sel(m: &mut Machine, name: &str) -> Sel {
    if let Some(s) = m.objc.sels.get(name) {
        return *s;
    }
    let p = m.alloc_static_cstr(name);
    m.objc.sels.insert(name.to_string(), p);
    m.objc.sel_names.insert(p, name.to_string());
    p
}

pub fn register_sel_at(m: &mut Machine, name: &str, ptr: GuestPtr) -> Sel {
    if let Some(s) = m.objc.sels.get(name) {
        return *s;
    }
    m.objc.sels.insert(name.to_string(), ptr);
    m.objc.sel_names.insert(ptr, name.to_string());
    ptr
}

pub fn sel(m: &mut Machine, name: &str) -> Sel {
    register_sel(m, name)
}

pub fn sel_name(m: &Machine, s: Sel) -> String {
    match m.objc.sel_name(s) {
        Some(n) => n.to_string(),
        None if m.mem().is_valid(s, 1) => m.mem().cstr(s),
        None => format!("<sel {s:#x}>"),
    }
}

pub fn isa(m: &Machine, obj: Id) -> Class {
    m.mem().read_u32(obj)
}

pub fn class_of_receiver(m: &Machine, obj: Id) -> Class {
    isa(m, obj)
}

pub fn class_symbol(m: &mut Machine, name: &str, meta: bool) -> Option<GuestPtr> {
    let cls = m.objc.class_named(name)?;
    Some(if meta { m.objc.metaclass_of(cls) } else { cls })
}

fn write_class_struct(
    m: &mut Machine,
    addr: GuestPtr,
    isa: Class,
    superclass: Class,
    name: &str,
    flags: u32,
    instance_size: u32,
) -> GuestPtr {
    let ro = m.alloc_static(CLASS_RO_SIZE);
    let name_ptr = m.alloc_static_cstr(name);
    let cache = m.objc.empty_cache;
    let vtable = m.objc.empty_vtable;
    let mem = m.mem_mut();
    mem.write_u32(addr, isa);
    mem.write_u32(addr + 4, superclass);
    mem.write_u32(addr + 8, cache);
    mem.write_u32(addr + 12, vtable);
    mem.write_u32(addr + 16, ro);
    mem.write_u32(ro, flags);
    mem.write_u32(ro + 4, instance_size);
    mem.write_u32(ro + 8, instance_size);
    mem.write_u32(ro + 16, name_ptr);
    ro
}

pub fn alloc_method_handle(m: &mut Machine, sel: Sel, imp: GuestPtr) -> GuestPtr {
    let h = m.alloc_static(12);
    let mem = m.mem_mut();
    mem.write_u32(h, sel);
    mem.write_u32(h + 4, 0);
    mem.write_u32(h + 8, imp);
    h
}

fn add_host_methods(m: &mut Machine, cls: Class, class_name: &str, list: &[(&str, HostFn)], meta: bool) {
    for (sel_str, f) in list {
        let s = register_sel(m, sel_str);
        let label = format!("{}[{} {}]", if meta { "+" } else { "-" }, class_name, sel_str);
        let imp = host_fn_trampoline(m, &label, *f);
        let handle = alloc_method_handle(m, s, imp);
        m.objc
            .classes
            .get_mut(&cls)
            .expect("class registered")
            .methods
            .insert(s, Method { imp, handle });
    }
}

fn register_template(m: &mut Machine, t: &ClassTemplate, by_name: &HashMap<&str, &ClassTemplate>) -> Class {
    if let Some(c) = m.objc.class_named(t.name) {
        return c;
    }
    let superclass = match t.superclass {
        Some(sn) => {
            let st = by_name
                .get(sn)
                .unwrap_or_else(|| panic!("host class {} has unknown superclass {sn}", t.name));
            register_template(m, st, by_name)
        }
        None => 0,
    };
    let cls = m.alloc_static(CLASS_T_SIZE);
    let meta = m.alloc_static(CLASS_T_SIZE);
    let (super_meta, root_meta) = if superclass == 0 {
        (cls, meta)
    } else {
        let sm = m.objc.metaclass_of(superclass);
        let rm = isa(m, sm);
        (sm, rm)
    };
    let super_size = m
        .objc
        .classes
        .get(&superclass)
        .map(|c| c.instance_size)
        .unwrap_or(4);
    let root_flag = if superclass == 0 { RO_ROOT } else { 0 };
    let ro = write_class_struct(m, cls, meta, superclass, t.name, root_flag, super_size);
    let meta_ro = write_class_struct(
        m,
        meta,
        root_meta,
        super_meta,
        t.name,
        RO_META | root_flag,
        CLASS_T_SIZE,
    );
    m.objc.classes.insert(
        cls,
        ClassInfo {
            name: t.name.to_string(),
            is_meta: false,
            superclass,
            metaclass: meta,
            instance_size: super_size,
            methods: HashMap::new(),
            ivars: Vec::new(),
            protocols: Vec::new(),
            ro,
            initialized: false,
            host: true,
        },
    );
    m.objc.classes.insert(
        meta,
        ClassInfo {
            name: t.name.to_string(),
            is_meta: true,
            superclass: super_meta,
            metaclass: root_meta,
            instance_size: CLASS_T_SIZE,
            methods: HashMap::new(),
            ivars: Vec::new(),
            protocols: Vec::new(),
            ro: meta_ro,
            initialized: false,
            host: true,
        },
    );
    m.objc.class_by_name.insert(t.name.to_string(), cls);
    m.objc.class_of_meta.insert(meta, cls);
    add_host_methods(m, cls, t.name, t.instance_methods, false);
    add_host_methods(m, meta, t.name, t.class_methods, true);
    cls
}

pub fn allocate_class_pair(m: &mut Machine, superclass: Class, name: &str) -> Class {
    let cls = m.alloc_static(CLASS_T_SIZE);
    let meta = m.alloc_static(CLASS_T_SIZE);
    initialize_class_pair(m, superclass, name, cls, meta)
}

pub fn initialize_class_pair(m: &mut Machine, superclass: Class, name: &str, cls: Class, meta: Class) -> Class {
    let (super_meta, root_meta) = if superclass == 0 {
        (cls, meta)
    } else {
        let sm = m.objc.metaclass_of(superclass);
        let rm = isa(m, sm);
        (sm, rm)
    };
    let super_size = m.objc.classes.get(&superclass).map(|c| c.instance_size).unwrap_or(4);
    let root_flag = if superclass == 0 { RO_ROOT } else { 0 };
    let ro = write_class_struct(m, cls, meta, superclass, name, root_flag, super_size);
    let meta_ro = write_class_struct(m, meta, root_meta, super_meta, name, RO_META | root_flag, CLASS_T_SIZE);
    let info = |is_meta: bool, superclass: Class, metaclass: Class, instance_size: u32, ro: GuestPtr| ClassInfo {
        name: name.to_string(),
        is_meta,
        superclass,
        metaclass,
        instance_size,
        methods: HashMap::new(),
        ivars: Vec::new(),
        protocols: Vec::new(),
        ro,
        initialized: false,
        host: false,
    };
    m.objc.classes.insert(cls, info(false, superclass, meta, super_size, ro));
    m.objc.classes.insert(meta, info(true, super_meta, root_meta, CLASS_T_SIZE, meta_ro));
    m.objc.class_of_meta.insert(meta, cls);
    cls
}

pub fn register_class_pair(m: &mut Machine, cls: Class) -> bool {
    let Some(name) = m.objc.classes.get(&cls).filter(|c| !c.is_meta).map(|c| c.name.clone()) else {
        return false;
    };
    if m.objc.class_by_name.contains_key(&name) {
        return false;
    }
    m.objc.class_by_name.insert(name, cls);
    invalidate_caches(m);
    true
}

pub fn unimplemented_class(m: &mut Machine, name: &str) -> Class {
    if let Some(c) = m.objc.class_named(name) {
        return c;
    }
    let t: &'static ClassTemplate = Box::leak(Box::new(ClassTemplate {
        name: Box::leak(name.to_string().into_boxed_str()),
        superclass: None,
        class_methods: &[],
        instance_methods: &[],
    }));
    let cls = register_template(m, t, &HashMap::new());
    let meta = m.objc.metaclass_of(cls);
    m.objc.unimplemented.insert(cls);
    m.objc.unimplemented.insert(meta);
    cls
}

pub fn register_host_classes(m: &mut Machine) {
    m.objc.empty_cache = m.alloc_static(16);
    m.objc.empty_vtable = m.alloc_static(64);
    let mut by_name: HashMap<&str, &ClassTemplate> = HashMap::new();
    let lists = frameworks::class_lists();
    for list in &lists {
        for t in list.iter() {
            if by_name.insert(t.name, t).is_some() {
                panic!("host class {} defined twice", t.name);
            }
        }
    }
    for list in &lists {
        for t in list.iter() {
            register_template(m, t, &by_name);
        }
    }
    for cat in frameworks::category_lists().iter().flat_map(|l| l.iter()) {
        let cls = m.objc.class_named(cat.class).unwrap_or_else(|| panic!("host category on unknown class {}", cat.class));
        let meta = m.objc.metaclass_of(cls);
        for (list, target, is_meta) in [(cat.instance_methods, cls, false), (cat.class_methods, meta, true)] {
            for (sel_str, _) in list.iter() {
                let s = register_sel(m, sel_str);
                if m.objc.classes.get(&target).is_some_and(|c| c.methods.contains_key(&s)) {
                    panic!("host category redefines {}[{} {}]", if is_meta { "+" } else { "-" }, cat.class, sel_str);
                }
            }
            add_host_methods(m, target, cat.class, list, is_meta);
        }
    }
}

#[derive(Clone, Copy)]
pub struct CategoryTemplate {
    pub class: &'static str,
    pub class_methods: &'static [(&'static str, HostFn)],
    pub instance_methods: &'static [(&'static str, HostFn)],
}

fn cxx_chain(m: &mut Machine, cls: Class) -> (Vec<GuestPtr>, Vec<GuestPtr>) {
    if let Some(c) = m.objc.cxx_chains.get(&cls) {
        return c.clone();
    }
    let ctor = register_sel(m, ".cxx_construct");
    let dtor = register_sel(m, ".cxx_destruct");
    let mut ctors = Vec::new();
    let mut dtors = Vec::new();
    let mut c = cls;
    while let Some(info) = m.objc.classes.get(&c) {
        if !info.host {
            if let Some(x) = info.methods.get(&ctor) {
                ctors.push(x.imp);
            }
            if let Some(x) = info.methods.get(&dtor) {
                dtors.push(x.imp);
            }
        }
        if info.superclass == 0 || info.superclass == c {
            break;
        }
        c = info.superclass;
    }
    ctors.reverse();
    m.objc.cxx_chains.insert(cls, (ctors.clone(), dtors.clone()));
    (ctors, dtors)
}

fn cxx_construct(m: &mut Machine, obj: Id, cls: Class) {
    let (ctors, _) = cxx_chain(m, cls);
    if ctors.is_empty() {
        return;
    }
    let s = register_sel(m, ".cxx_construct");
    for imp in ctors {
        m.call_guest(imp, &[obj, s]);
    }
}

fn cxx_destruct(m: &mut Machine, obj: Id) {
    let cls = isa(m, obj);
    if !m.objc.classes.contains_key(&cls) {
        return;
    }
    let (_, dtors) = cxx_chain(m, cls);
    if dtors.is_empty() {
        return;
    }
    let s = register_sel(m, ".cxx_destruct");
    for imp in dtors {
        m.call_guest(imp, &[obj, s]);
    }
}

pub fn alloc_object(m: &mut Machine, cls: Class) -> Id {
    let size = m
        .objc
        .classes
        .get(&cls)
        .map(|c| c.instance_size)
        .unwrap_or_else(|| m.crash(&format!("alloc of unknown class {cls:#x}")))
        .max(4);
    let obj = m.heap.alloc(size);
    m.mem_mut().fill(obj, 0, size);
    m.mem_mut().write_u32(obj, cls);
    m.objc.refcounts.insert(obj, 1);
    cxx_construct(m, obj, cls);
    obj
}

pub fn construct_instance(m: &mut Machine, cls: Class, obj: Id) -> Id {
    m.mem_mut().write_u32(obj, cls);
    m.objc.refcounts.insert(obj, 1);
    cxx_construct(m, obj, cls);
    obj
}

pub fn destruct_instance(m: &mut Machine, obj: Id) {
    cxx_destruct(m, obj);
    m.objc.refcounts.remove(&obj);
    m.objc.host_data.remove(&obj);
    if let Some(assoc) = m.objc.associated.remove(&obj) {
        for (v, retained) in assoc.into_values() {
            if retained {
                release(m, v);
            }
        }
    }
}

pub fn alloc_object_extra(m: &mut Machine, cls: Class, extra: u32) -> Id {
    let size = m.objc.classes.get(&cls).map(|c| c.instance_size).unwrap_or(4).max(4) + extra;
    let obj = m.heap.alloc(size);
    m.mem_mut().fill(obj, 0, size);
    m.mem_mut().write_u32(obj, cls);
    m.objc.refcounts.insert(obj, 1);
    cxx_construct(m, obj, cls);
    obj
}

pub fn free_object(m: &mut Machine, obj: Id) {
    if m.options.trace {
        let name = m.objc.classes.get(&isa(m, obj)).map(|c| c.name.clone()).unwrap_or_default();
        crate::libc::write_stderr(format!("[trace] free {name} {obj:#x}
").as_bytes());
    }
    cxx_destruct(m, obj);
    m.objc.refcounts.remove(&obj);
    m.objc.host_data.remove(&obj);
    if let Some(assoc) = m.objc.associated.remove(&obj) {
        for (v, retained) in assoc.into_values() {
            if retained {
                release(m, v);
            }
        }
    }
    if let Some(slots) = m.objc.weak_refs.remove(&obj) {
        for s in slots {
            if m.mem().read_u32(s) == obj {
                m.mem_mut().write_u32(s, 0);
            }
        }
    }
    m.heap.free(obj);
}

pub fn ensure_initialized(m: &mut Machine, cls: Class) {
    let Some(info) = m.objc.classes.get(&cls) else {
        return;
    };
    let target = if info.is_meta {
        match find_class_for_meta(m, cls) {
            Some(c) => c,
            None => return,
        }
    } else {
        cls
    };
    let Some(info) = m.objc.classes.get_mut(&target) else {
        return;
    };
    if info.initialized {
        return;
    }
    info.initialized = true;
    let superclass = info.superclass;
    if superclass != 0 {
        ensure_initialized(m, superclass);
    }
    let s = register_sel(m, "initialize");
    let meta = m.objc.metaclass_of(target);
    if m.objc.lookup_imp(meta, s).is_some() {
        let saved: Vec<u32> = (0..4).map(|i| m.cpu.reg(i)).collect();
        msg_send(m, target, s, &[]);
        for (i, v) in saved.iter().enumerate() {
            m.cpu.set_reg(i, *v);
        }
    }
}

fn find_class_for_meta(m: &Machine, meta: Class) -> Option<Class> {
    m.objc.class_of_meta.get(&meta).copied()
}

pub fn receiver_lookup(m: &mut Machine, recv: Id, sel: Sel) -> GuestPtr {
    if let Some(name) = crate::dyld::missing_constant(m, recv) {
        if crate::dyld::skip_unimplemented(m, &format!("constant {name}"), &name) {
            return crate::dyld::zero_imp(m);
        }
        m.crash(&format!("the app used the constant {name}, which is not implemented yet"));
    }
    if !m.mem().is_valid(recv, 4) {
        let name = if m.mem().is_valid(sel, 1) { sel_name(m, sel) } else { format!("{sel:#x}") };
        m.crash(&format!("message {name} sent to invalid object pointer {recv:#x}"));
    }
    let cls = isa(m, recv);
    if !m.objc.classes.contains_key(&cls) {
        m.crash(&format!(
            "message {} sent to invalid object {recv:#x} (isa {cls:#x})",
            sel_name(m, sel)
        ));
    }
    if m.objc.classes.get(&cls).is_some_and(|c| c.is_meta) {
        ensure_initialized(m, recv);
    } else {
        ensure_initialized(m, cls);
    }
    if let Some(imp) = m.objc.lookup_imp(cls, sel) {
        guest_cache::remember(m, cls, sel, imp);
        return imp;
    }
    forward_or_fail(m, recv, cls, sel)
}

pub fn invalidate_caches(m: &mut Machine) {
    m.objc.invalidate_cache();
    guest_cache::forget_all(m);
}

pub fn lookup_from_class(m: &mut Machine, recv: Id, cls: Class, sel: Sel) -> GuestPtr {
    if let Some(imp) = m.objc.lookup_imp(cls, sel) {
        return imp;
    }
    forward_or_fail(m, recv, cls, sel)
}

pub fn lookup_or_resolve(m: &mut Machine, cls: Class, sel: Sel) -> Option<GuestPtr> {
    if let Some(imp) = m.objc.lookup_imp(cls, sel) {
        return Some(imp);
    }
    let meta = m.objc.classes.get(&cls).is_some_and(|c| c.is_meta);
    let (class, metaclass) = if meta { (find_class_for_meta(m, cls)?, cls) } else { (cls, m.objc.metaclass_of(cls)) };
    let resolver = register_sel(m, if meta { "resolveClassMethod:" } else { "resolveInstanceMethod:" });
    if sel == resolver || m.objc.lookup_imp(metaclass, resolver).is_none() {
        return None;
    }
    let saved = m.cpu.save();
    msg_send(m, class, resolver, &[sel]);
    m.cpu.restore(&saved);
    m.objc.lookup_imp(cls, sel)
}

fn forward_or_fail(m: &mut Machine, recv: Id, cls: Class, sel: Sel) -> GuestPtr {
    let meta = m.objc.classes.get(&cls).is_some_and(|c| c.is_meta);
    let mut c = cls;
    for _ in 0..64 {
        if c == 0 {
            break;
        }
        if m.objc.unimplemented.contains(&c) {
            let missing = m.objc.class_name(c).to_string();
            let selname = sel_name(m, sel);
            if crate::dyld::skip_unimplemented(m, &format!("class {missing}"), &missing) {
                return crate::dyld::zero_imp(m);
            }
            m.crash(&format!(
                "Objective-C class {missing} is not implemented (the app called {}[{} {selname}])",
                if meta { "+" } else { "-" },
                m.objc.class_name(cls)
            ));
        }
        c = m.objc.superclass_of(c);
    }
    if let Some(imp) = lookup_or_resolve(m, cls, sel) {
        return imp;
    }
    let stret = !(m.cpu.reg(0) == recv && m.cpu.reg(1) == sel) && m.cpu.reg(1) == recv && m.cpu.reg(2) == sel;
    forward_message(m, recv, cls, sel, stret)
}

pub fn forward_message(m: &mut Machine, recv: Id, cls: Class, sel: Sel, stret: bool) -> GuestPtr {
    let meta = m.objc.classes.get(&cls).is_some_and(|c| c.is_meta);
    let fwd_target = self::sel(m, "forwardingTargetForSelector:");
    if sel != fwd_target && !meta && m.objc.lookup_imp(cls, fwd_target).is_some() {
        let saved = m.cpu.save();
        let (t, _) = msg_send(m, recv, fwd_target, &[sel]);
        m.cpu.restore(&saved);
        if t != NIL && t != recv {
            m.cpu.set_reg(if stret { 1 } else { 0 }, t);
            return receiver_lookup(m, t, sel);
        }
    }
    let fwd_inv = self::sel(m, "forwardInvocation:");
    let sig_sel = self::sel(m, "methodSignatureForSelector:");
    if sel != fwd_inv && sel != sig_sel && !meta && m.objc.lookup_imp(cls, fwd_inv).is_some() {
        m.objc.pending_forward = Some((recv, sel, stret));
        return crate::dyld::host_fn_trampoline(m, "<forwardInvocation>", crate::foundation::invocation::forward_entry);
    }
    let name = m.objc.class_name(cls).to_string();
    let selname = sel_name(m, sel);
    let class = if meta { find_class_for_meta(m, cls).unwrap_or(cls) } else { cls };
    if m.objc.classes.get(&class).is_some_and(|c| c.host) {
        let method = format!("{}[{name} {selname}]", if meta { "+" } else { "-" });
        if crate::dyld::skip_unimplemented(m, &format!("method {method}"), &method) {
            return crate::dyld::zero_imp(m);
        }
    }
    let reason = format!(
        "{}[{name} {selname}]: unrecognized selector sent to {} {recv:#x}",
        if meta { "+" } else { "-" },
        if meta { "class" } else { "instance" }
    );
    raise_exception(m, "NSInvalidArgumentException", &reason)
}

pub fn dispatch_imp(m: &mut Machine, imp: GuestPtr) {
    if let Some(idx) = Dyld::host_fn_index(imp) {
        m.call_host_fn_index(idx);
    } else {
        m.cpu.set_pc_with_thumb(imp);
    }
}

pub fn call_imp(m: &mut Machine, imp: GuestPtr, args: &[u32]) -> (u32, u32) {
    if let Some(idx) = Dyld::host_fn_index(imp) {
        let saved = m.cpu.save();
        let stack_words = args.len().saturating_sub(4) as u32;
        let sp = (saved.regs[13] - 64 - stack_words * 4) & !7;
        for (i, w) in args.iter().enumerate() {
            if i < 4 {
                m.cpu.set_reg(i, *w);
            } else {
                m.mem_mut().write_u32(sp + (i as u32 - 4) * 4, *w);
            }
        }
        m.cpu.set_reg(13, sp);
        let ret = m.dyld.return_trampoline;
        m.cpu.set_reg(14, ret);
        let before = m.cpu.pc_with_thumb();
        m.call_host_fn_index(idx);
        let after = m.cpu.pc_with_thumb();
        let r = if after != before {
            m.continue_guest(saved.regs[13])
        } else {
            (m.cpu.reg(0), m.cpu.reg(1))
        };
        let mut restore = saved;
        restore.regs[0] = r.0;
        restore.regs[1] = r.1;
        m.cpu.restore(&restore);
        r
    } else {
        m.call_guest(imp, args)
    }
}

fn host_lookup(m: &mut Machine, regs: &[u32], recv_reg: usize) -> (GuestPtr, Id) {
    let saved: Vec<u32> = (0..regs.len()).map(|i| m.cpu.reg(i)).collect();
    for (i, v) in regs.iter().enumerate() {
        m.cpu.set_reg(i, *v);
    }
    let imp = receiver_lookup(m, regs[recv_reg], regs[recv_reg + 1]);
    let recv = m.cpu.reg(recv_reg);
    for (i, v) in saved.into_iter().enumerate() {
        m.cpu.set_reg(i, v);
    }
    (imp, recv)
}

pub fn msg_send(m: &mut Machine, recv: Id, sel: Sel, args: &[u32]) -> (u32, u32) {
    if recv == NIL {
        return (0, 0);
    }
    let (imp, recv) = host_lookup(m, &[recv, sel], 0);
    let mut all = Vec::with_capacity(args.len() + 2);
    all.push(recv);
    all.push(sel);
    all.extend_from_slice(args);
    call_imp(m, imp, &all)
}

pub fn msg_send_stret(m: &mut Machine, dest: GuestPtr, recv: Id, sel: Sel, args: &[u32]) {
    if recv == NIL {
        return;
    }
    let (imp, recv) = host_lookup(m, &[dest, recv, sel], 1);
    let mut all = Vec::with_capacity(args.len() + 3);
    all.push(dest);
    all.push(recv);
    all.push(sel);
    all.extend_from_slice(args);
    call_imp(m, imp, &all);
}

pub fn msg(m: &mut Machine, recv: Id, sel_str: &str, args: &[u32]) -> u32 {
    let s = register_sel(m, sel_str);
    msg_send(m, recv, s, args).0
}

pub fn msg_class(m: &mut Machine, class: &str, sel_str: &str, args: &[u32]) -> u32 {
    let cls = m
        .objc
        .class_named(class)
        .unwrap_or_else(|| m.crash(&format!("host referenced missing class {class}")));
    msg(m, cls, sel_str, args)
}

pub fn responds_to(m: &mut Machine, recv: Id, sel_str: &str) -> bool {
    if recv == NIL {
        return false;
    }
    let s = register_sel(m, sel_str);
    let cls = isa(m, recv);
    m.objc.lookup_imp(cls, s).is_some()
}

pub fn class_named(m: &Machine, name: &str) -> Class {
    m.objc
        .class_named(name)
        .unwrap_or_else(|| m.crash(&format!("host referenced missing class {name}")))
}

pub fn is_kind_of(m: &Machine, obj: Id, class: &str) -> bool {
    if obj == NIL {
        return false;
    }
    let Some(target) = m.objc.class_named(class) else {
        return false;
    };
    m.objc.is_subclass(isa(m, obj), target)
}

pub fn retain(m: &mut Machine, obj: Id) -> Id {
    if obj == NIL {
        return NIL;
    }
    msg(m, obj, "retain", &[])
}

pub fn release(m: &mut Machine, obj: Id) {
    if obj != NIL {
        msg(m, obj, "release", &[]);
    }
}

pub fn autorelease(m: &mut Machine, obj: Id) -> Id {
    if obj == NIL {
        return NIL;
    }
    msg(m, obj, "autorelease", &[])
}

pub fn raw_retain(m: &mut Machine, obj: Id) {
    if let Some(rc) = m.objc.refcounts.get_mut(&obj) {
        *rc += 1;
    }
}

pub fn raw_release(m: &mut Machine, obj: Id) {
    if m.objc.deallocating.contains(&obj) {
        if let Some(rc) = m.objc.refcounts.get_mut(&obj) {
            *rc = rc.saturating_sub(1);
        }
        return;
    }
    let done = match m.objc.refcounts.get_mut(&obj) {
        Some(rc) if *rc > 1 => {
            *rc -= 1;
            false
        }
        Some(_) => true,
        None => false,
    };
    if done {
        m.objc.refcounts.insert(obj, 0);
        m.objc.deallocating.insert(obj);
        msg(m, obj, "dealloc", &[]);
        m.objc.deallocating.remove(&obj);
    }
}

pub fn raw_autorelease(m: &mut Machine, obj: Id) {
    if let Some(pool) = m.objc.pools.last_mut() {
        pool.push(obj);
    }
}

pub fn push_pool(m: &mut Machine) {
    m.objc.pools.push(Vec::new());
}

pub fn pop_pool(m: &mut Machine) {
    if let Some(pool) = m.objc.pools.pop() {
        for obj in pool {
            release(m, obj);
        }
    }
}

pub fn retain_count(m: &Machine, obj: Id) -> u32 {
    m.objc.refcounts.get(&obj).copied().unwrap_or(u32::MAX)
}

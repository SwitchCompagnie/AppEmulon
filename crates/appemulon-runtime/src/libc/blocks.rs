use crate::frameworks::DataFn;
use crate::objc::{self, ClassTemplate, Id, Sel};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const BLOCK_DEALLOCATING: u32 = 0x0001;
const BLOCK_REFCOUNT_MASK: u32 = 0xfffe;
const BLOCK_NEEDS_FREE: u32 = 1 << 24;
const BLOCK_HAS_COPY_DISPOSE: u32 = 1 << 25;
const BLOCK_IS_GLOBAL: u32 = 1 << 28;

const FIELD_IS_OBJECT: u32 = 3;
const FIELD_IS_BLOCK: u32 = 7;
const FIELD_IS_BYREF: u32 = 8;
const FIELD_IS_WEAK: u32 = 16;
const BYREF_CALLER: u32 = 128;

const BYREF_NEEDS_FREE: u32 = 1 << 24;
const BYREF_HAS_COPY_DISPOSE: u32 = 1 << 25;

fn malloc_block_class(m: &Machine) -> GuestPtr {
    objc::class_named(m, "__NSMallocBlock__")
}

pub fn copy_block(m: &mut Machine, b: GuestPtr) -> GuestPtr {
    if b == 0 {
        return 0;
    }
    let flags = m.mem().read_u32(b + 4);
    if flags & BLOCK_IS_GLOBAL != 0 {
        return b;
    }
    if flags & BLOCK_NEEDS_FREE != 0 {
        let rc = (flags & BLOCK_REFCOUNT_MASK) + 2;
        m.mem_mut().write_u32(b + 4, (flags & !BLOCK_REFCOUNT_MASK) | (rc & BLOCK_REFCOUNT_MASK));
        return b;
    }
    let desc = m.mem().read_u32(b + 16);
    let size = m.mem().read_u32(desc + 4);
    let nb = m.heap.alloc(size);
    m.mem_mut().copy_within(b, nb, size);
    let cls = malloc_block_class(m);
    m.mem_mut().write_u32(nb, cls);
    let nflags = (flags & !(BLOCK_REFCOUNT_MASK | BLOCK_DEALLOCATING)) | BLOCK_NEEDS_FREE | 2;
    m.mem_mut().write_u32(nb + 4, nflags);
    if flags & BLOCK_HAS_COPY_DISPOSE != 0 {
        let copy = m.mem().read_u32(desc + 8);
        if copy != 0 {
            m.call_guest(copy, &[nb, b]);
        }
    }
    nb
}

pub const BLOCK_HEADER_SIZE: u32 = 20;

pub fn new_block_descriptor(m: &mut Machine, size: u32, copy: GuestPtr, dispose: GuestPtr) -> GuestPtr {
    let d = m.alloc_static(16);
    for (i, w) in [0, size, copy, dispose].iter().enumerate() {
        m.mem_mut().write_u32(d + i as u32 * 4, *w);
    }
    d
}

pub fn new_heap_block(m: &mut Machine, invoke: GuestPtr, descriptor: GuestPtr, captures: &[u32]) -> GuestPtr {
    let size = m.mem().read_u32(descriptor + 4).max(BLOCK_HEADER_SIZE + captures.len() as u32 * 4);
    let helpers = m.mem().read_u32(descriptor + 8) != 0 || m.mem().read_u32(descriptor + 12) != 0;
    let flags = BLOCK_NEEDS_FREE | 2 | if helpers { BLOCK_HAS_COPY_DISPOSE } else { 0 };
    let isa = malloc_block_class(m);
    let b = m.heap.alloc(size);
    for (i, w) in [isa, flags, 0, invoke, descriptor].iter().chain(captures).enumerate() {
        m.mem_mut().write_u32(b + i as u32 * 4, *w);
    }
    b
}

pub fn release_block(m: &mut Machine, b: GuestPtr) {
    if b == 0 {
        return;
    }
    let flags = m.mem().read_u32(b + 4);
    if flags & BLOCK_NEEDS_FREE == 0 {
        return;
    }
    let rc = flags & BLOCK_REFCOUNT_MASK;
    if rc > 2 {
        m.mem_mut().write_u32(b + 4, (flags & !BLOCK_REFCOUNT_MASK) | (rc - 2));
        return;
    }
    m.mem_mut().write_u32(b + 4, (flags & !BLOCK_REFCOUNT_MASK) | BLOCK_DEALLOCATING);
    if flags & BLOCK_HAS_COPY_DISPOSE != 0 {
        let desc = m.mem().read_u32(b + 16);
        let dispose = m.mem().read_u32(desc + 12);
        if dispose != 0 {
            m.call_guest(dispose, &[b]);
        }
    }
    m.heap.free(b);
}

fn imp_implementation_with_block(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let block = copy_block(m, b);
    let imp = m.heap.alloc(16);
    let code = [0xE1A0_1000u32, 0xE59F_0000, 0xE590_F00C, block];
    for (i, w) in code.iter().enumerate() {
        m.mem_mut().write_u32(imp + i as u32 * 4, *w);
    }
    m.fw.libc.block_imps.insert(imp, block);
    m.ret_u32(imp);
}

fn imp_get_block(m: &mut Machine) {
    let (imp,): (GuestPtr,) = m.args();
    let r = m.fw.libc.block_imps.get(&imp).copied().unwrap_or(0);
    m.ret_u32(r);
}

fn imp_remove_block(m: &mut Machine) {
    let (imp,): (GuestPtr,) = m.args();
    let Some(block) = m.fw.libc.block_imps.remove(&imp) else {
        m.ret_bool(false);
        return;
    };
    release_block(m, block);
    m.heap.free(imp);
    m.ret_bool(true);
}

fn block_copy(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let r = copy_block(m, b);
    m.ret_u32(r);
}

fn block_release(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    release_block(m, b);
}

fn byref_copy(m: &mut Machine, src: GuestPtr) -> GuestPtr {
    let fwd = m.mem().read_u32(src + 4);
    let flags = m.mem().read_u32(fwd + 8);
    if flags & BYREF_NEEDS_FREE != 0 {
        let rc = (flags & BLOCK_REFCOUNT_MASK) + 2;
        m.mem_mut().write_u32(fwd + 8, (flags & !BLOCK_REFCOUNT_MASK) | rc);
        return fwd;
    }
    let size = m.mem().read_u32(src + 12);
    let copy = m.heap.alloc(size);
    m.mem_mut().copy_within(src, copy, size);
    m.mem_mut().write_u32(copy + 4, copy);
    m.mem_mut().write_u32(src + 4, copy);
    m.mem_mut().write_u32(copy + 8, (flags & !BLOCK_REFCOUNT_MASK) | BYREF_NEEDS_FREE | 4);
    if flags & BYREF_HAS_COPY_DISPOSE != 0 {
        let keep = m.mem().read_u32(src + 16);
        if keep != 0 {
            m.call_guest(keep, &[copy, src]);
        }
    }
    copy
}

fn byref_release(m: &mut Machine, p: GuestPtr) {
    let fwd = m.mem().read_u32(p + 4);
    let flags = m.mem().read_u32(fwd + 8);
    if flags & BYREF_NEEDS_FREE == 0 {
        return;
    }
    let rc = flags & BLOCK_REFCOUNT_MASK;
    if rc > 2 {
        m.mem_mut().write_u32(fwd + 8, (flags & !BLOCK_REFCOUNT_MASK) | (rc - 2));
        return;
    }
    if flags & BYREF_HAS_COPY_DISPOSE != 0 {
        let destroy = m.mem().read_u32(fwd + 20);
        if destroy != 0 {
            m.call_guest(destroy, &[fwd]);
        }
    }
    m.heap.free(fwd);
}

fn block_object_assign(m: &mut Machine) {
    let (dst, obj, flags): (GuestPtr, GuestPtr, u32) = m.args();
    let kind = flags & (FIELD_IS_OBJECT | FIELD_IS_BLOCK | FIELD_IS_BYREF | FIELD_IS_WEAK | BYREF_CALLER);
    let value = if kind & BYREF_CALLER != 0 {
        if kind & FIELD_IS_BLOCK == FIELD_IS_BLOCK && kind & FIELD_IS_WEAK == 0 {
            copy_block(m, obj)
        } else if kind & FIELD_IS_WEAK == 0 && kind & 0x7f == FIELD_IS_OBJECT {
            objc::retain(m, obj)
        } else {
            obj
        }
    } else if kind & FIELD_IS_BYREF == FIELD_IS_BYREF {
        byref_copy(m, obj)
    } else if kind & FIELD_IS_BLOCK == FIELD_IS_BLOCK {
        copy_block(m, obj)
    } else if kind & FIELD_IS_OBJECT == FIELD_IS_OBJECT {
        objc::retain(m, obj)
    } else {
        obj
    };
    m.mem_mut().write_u32(dst, value);
}

fn block_object_dispose(m: &mut Machine) {
    let (obj, flags): (GuestPtr, u32) = m.args();
    let kind = flags & (FIELD_IS_OBJECT | FIELD_IS_BLOCK | FIELD_IS_BYREF | FIELD_IS_WEAK | BYREF_CALLER);
    if kind & BYREF_CALLER != 0 {
        if kind & FIELD_IS_BLOCK == FIELD_IS_BLOCK && kind & FIELD_IS_WEAK == 0 {
            release_block(m, obj);
        } else if kind & FIELD_IS_WEAK == 0 && kind & 0x7f == FIELD_IS_OBJECT {
            objc::release(m, obj);
        }
    } else if kind & FIELD_IS_BYREF == FIELD_IS_BYREF {
        byref_release(m, obj);
    } else if kind & FIELD_IS_BLOCK == FIELD_IS_BLOCK {
        release_block(m, obj);
    } else if kind & FIELD_IS_OBJECT == FIELD_IS_OBJECT {
        objc::release(m, obj);
    }
}

fn objc_retain_block(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let r = copy_block(m, b);
    m.ret_u32(r);
}

fn block_m_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = copy_block(m, this);
    m.ret_u32(r);
}

fn block_m_release(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_block(m, this);
}

fn block_m_autorelease(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::raw_autorelease(m, this);
    m.ret_u32(this);
}

fn block_m_retain_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let f = m.mem().read_u32(this + 4);
    m.ret_u32(if f & BLOCK_NEEDS_FREE != 0 { (f & BLOCK_REFCOUNT_MASK) / 2 } else { u32::MAX });
}

fn block_m_self(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn global_block_class(m: &mut Machine) -> GuestPtr {
    objc::class_named(m, "__NSGlobalBlock__")
}

fn stack_block_class(m: &mut Machine) -> GuestPtr {
    objc::class_named(m, "__NSStackBlock__")
}

fn malloc_block_class_sym(m: &mut Machine) -> GuestPtr {
    objc::class_named(m, "__NSMallocBlock__")
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__Block_copy", block_copy),
    ("_imp_implementationWithBlock", imp_implementation_with_block),
    ("_imp_getBlock", imp_get_block),
    ("_imp_removeBlock", imp_remove_block),
    ("__Block_release", block_release),
    ("__Block_object_assign", block_object_assign),
    ("__Block_object_dispose", block_object_dispose),
    ("_objc_retainBlock", objc_retain_block),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("__NSConcreteGlobalBlock", global_block_class),
    ("__NSConcreteStackBlock", stack_block_class),
    ("__NSConcreteMallocBlock", malloc_block_class_sym),
];

const BLOCK_METHODS: &[(&str, HostFn)] = &[
    ("copy", block_m_copy),
    ("copyWithZone:", block_m_copy),
    ("retain", block_m_copy),
    ("release", block_m_release),
    ("autorelease", block_m_autorelease),
    ("retainCount", block_m_retain_count),
    ("self", block_m_self),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSBlock",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: BLOCK_METHODS,
    },
    ClassTemplate {
        name: "__NSGlobalBlock__",
        superclass: Some("NSBlock"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "__NSStackBlock__",
        superclass: Some("NSBlock"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "__NSMallocBlock__",
        superclass: Some("NSBlock"),
        class_methods: &[],
        instance_methods: &[],
    },
];

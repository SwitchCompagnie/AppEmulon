use super::{add_vm, context_data, default_handler, drain_released, new_realm, new_value, opaque, set_exception, value_or_exception, with_context, with_realm, ContextData};
use crate::foundation::string::to_rust;
use crate::objc::{self, free_object, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use boa_engine::{js_string, JsValue, Source};
use std::collections::HashMap;

fn vm_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if !m.fw.jscore.vms.contains_key(&this) {
        add_vm(m, this);
    }
    m.ret_u32(this);
}

fn vm_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.fw.jscore.vms.remove(&this).is_some() {
        boa_engine::gc::force_collect();
        drain_released(m);
    }
    free_object(m, this);
}

fn context_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let vm = objc::msg_class(m, "JSVirtualMachine", "alloc", &[]);
    let vm = objc::msg(m, vm, "init", &[]);
    setup(m, this, vm);
    objc::release(m, vm);
    m.ret_u32(this);
}

fn context_init_with_vm(m: &mut Machine) {
    let (this, _sel, vm): (Id, Sel, Id) = m.args();
    if vm == NIL {
        objc::release(m, this);
        m.ret_u32(NIL);
        return;
    }
    setup(m, this, vm);
    m.ret_u32(this);
}

fn setup(m: &mut Machine, this: Id, vm: Id) {
    if !m.fw.jscore.vms.contains_key(&vm) {
        add_vm(m, vm);
    }
    objc::retain(m, vm);
    let realm = new_realm(m, vm);
    let deref = with_realm(m, vm, realm.clone(), |m, cx| {
        let proto = cx.intrinsics().constructors().weak_ref().prototype();
        match proto.get(js_string!("deref"), cx).ok().and_then(|f| f.as_callable()) {
            Some(f) => f,
            None => m.crash("JavaScriptCore: WeakRef.prototype.deref is missing"),
        }
    });
    let handler = default_handler(m);
    m.fw.jscore.contexts.insert(this, ContextData { vm, realm, name: NIL, exception: NIL, handler, wrappers: HashMap::new(), prune_at: 64, deref });
}

fn context_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.jscore.contexts.remove(&this) {
        objc::release(m, d.exception);
        objc::release(m, d.name);
        crate::libc::blocks::release_block(m, d.handler);
        objc::release(m, d.vm);
        drain_released(m);
    }
    free_object(m, this);
}

fn evaluate(m: &mut Machine, this: Id, script: Id, url: Id) -> Id {
    let src = if script == NIL { String::new() } else { to_rust(m, script) };
    let path = if url == NIL {
        None
    } else {
        let s = objc::msg(m, url, "absoluteString", &[]);
        (s != NIL).then(|| to_rust(m, s))
    };
    let r = with_context(m, this, |_, cx| {
        let source = Source::from_bytes(src.as_bytes());
        let r = match &path {
            Some(p) => cx.eval(source.with_path(std::path::Path::new(p))),
            None => cx.eval(source),
        };
        r.map_err(|e| opaque(e, cx))
    });
    value_or_exception(m, this, r)
}

fn evaluate_script(m: &mut Machine) {
    let (this, _sel, script): (Id, Sel, Id) = m.args();
    let r = evaluate(m, this, script, NIL);
    m.ret_u32(r);
}

fn evaluate_script_with_url(m: &mut Machine) {
    let (this, _sel, script, url): (Id, Sel, Id, Id) = m.args();
    let r = evaluate(m, this, script, url);
    m.ret_u32(r);
}

fn global(m: &mut Machine, this: Id) -> JsValue {
    with_context(m, this, |_, cx| JsValue::from(cx.global_object()))
}

fn global_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let g = global(m, this);
    let r = new_value(m, this, g);
    m.ret_u32(r);
}

fn object_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let g = global(m, this);
    let r = super::value::get_in(m, this, g, key);
    m.ret_u32(r);
}

fn set_object_for_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    let g = global(m, this);
    super::value::set_in(m, this, g, key, value);
}

fn exception(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = context_data(m, this).exception;
    m.ret_u32(r);
}

fn context_set_exception(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    context_data(m, this);
    set_exception(m, this, v);
}

fn exception_handler(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = context_data(m, this).handler;
    m.ret_u32(r);
}

fn set_exception_handler(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    context_data(m, this);
    let b = crate::libc::blocks::copy_block(m, block);
    let old = match m.fw.jscore.contexts.get_mut(&this) {
        Some(d) => std::mem::replace(&mut d.handler, b),
        None => 0,
    };
    crate::libc::blocks::release_block(m, old);
}

fn name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = context_data(m, this).name;
    m.ret_u32(r);
}

fn set_name(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    context_data(m, this);
    let v = if v == NIL { NIL } else { objc::msg(m, v, "copy", &[]) };
    let old = match m.fw.jscore.contexts.get_mut(&this) {
        Some(d) => std::mem::replace(&mut d.name, v),
        None => NIL,
    };
    objc::release(m, old);
}

fn virtual_machine(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = context_data(m, this).vm;
    m.ret_u32(r);
}

fn c_current_context(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = m.fw.jscore.frames.last().map(|f| f.context).unwrap_or(NIL);
    m.ret_u32(r);
}

fn c_current_this(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = match m.fw.jscore.frames.last().map(|f| (f.context, f.this.clone())) {
        Some((c, v)) => new_value(m, c, v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn c_current_callee(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = match m.fw.jscore.frames.last().map(|f| (f.context, f.callee.clone())) {
        Some((c, v)) => new_value(m, c, v),
        None => NIL,
    };
    m.ret_u32(r);
}

fn c_current_arguments(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = match m.fw.jscore.frames.last().map(|f| (f.context, f.args.clone())) {
        Some((c, args)) => {
            let ids: Vec<Id> = args.into_iter().map(|a| new_value(m, c, a)).collect();
            crate::foundation::array::new_array_autoreleased(m, &ids)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

pub const VM_CLASS: ClassTemplate = ClassTemplate {
    name: "JSVirtualMachine",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("init", vm_init), ("dealloc", vm_dealloc)],
};

pub const CONTEXT_CLASS: ClassTemplate = ClassTemplate {
    name: "JSContext",
    superclass: Some("NSObject"),
    class_methods: &[
        ("currentContext", c_current_context),
        ("currentThis", c_current_this),
        ("currentCallee", c_current_callee),
        ("currentArguments", c_current_arguments),
    ],
    instance_methods: &[
        ("init", context_init),
        ("initWithVirtualMachine:", context_init_with_vm),
        ("evaluateScript:", evaluate_script),
        ("evaluateScript:withSourceURL:", evaluate_script_with_url),
        ("globalObject", global_object),
        ("objectForKeyedSubscript:", object_for_key),
        ("setObject:forKeyedSubscript:", set_object_for_key),
        ("exception", exception),
        ("setException:", context_set_exception),
        ("exceptionHandler", exception_handler),
        ("setExceptionHandler:", set_exception_handler),
        ("name", name),
        ("setName:", set_name),
        ("virtualMachine", virtual_machine),
        ("dealloc", context_dealloc),
    ],
};

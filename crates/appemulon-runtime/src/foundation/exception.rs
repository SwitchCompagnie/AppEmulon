use crate::abi::VaList;
use crate::objc::{self, alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ExceptionData {
    pub name: Id,
    pub reason: Id,
    pub user_info: Id,
}

pub fn new_exception(m: &mut Machine, name: &str, reason: &str) -> Id {
    let cls = objc::class_named(m, "NSException");
    let n = super::string::new_string(m, name);
    let r = super::string::new_string(m, reason);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ExceptionData { name: n, reason: r, user_info: NIL });
    autorelease(m, o)
}

fn init_fields(m: &mut Machine, this: Id, name: Id, reason: Id, info: Id) {
    let name = objc::retain(m, name);
    let reason = objc::retain(m, reason);
    let info = objc::retain(m, info);
    m.objc.set_host(this, ExceptionData { name, reason, user_info: info });
}

fn exception_with_name(m: &mut Machine) {
    let (cls, _sel, name, reason, info): (Class, Sel, Id, Id, Id) = m.args();
    let o = alloc_object(m, cls);
    init_fields(m, o, name, reason, info);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn init_with_name(m: &mut Machine) {
    let (this, _sel, name, reason, info): (Id, Sel, Id, Id, Id) = m.args();
    init_fields(m, this, name, reason, info);
    m.ret_u32(this);
}

fn raise_format(m: &mut Machine) {
    let (_cls, _sel, name, fmt, mut va): (Class, Sel, Id, Id, VaList) = m.args();
    let reason = super::string::format_objc(m, fmt, &mut va);
    let n = super::string::to_rust(m, name);
    objc::raise_exception(m, &n, &reason);
}

fn raise(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::throw_objc_exception(m, this);
}

fn field(m: &mut Machine, f: fn(&ExceptionData) -> Id) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ExceptionData>(this).map(f).unwrap_or(0);
    m.ret_u32(r);
}

fn name(m: &mut Machine) {
    field(m, |d| d.name)
}

fn reason(m: &mut Machine) {
    field(m, |d| d.reason)
}

fn user_info(m: &mut Machine) {
    field(m, |d| d.user_info)
}

fn description(m: &mut Machine) {
    field(m, |d| d.reason)
}

fn call_stack(m: &mut Machine) {
    let r = super::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<ExceptionData>(this) {
        let (a, b, c) = (d.name, d.reason, d.user_info);
        objc::release(m, a);
        objc::release(m, b);
        objc::release(m, c);
    }
    free_object(m, this);
}

fn current_handler(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.assertion_handler == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.assertion_handler = o;
    }
    let r = m.fw.foundation.assertion_handler;
    m.ret_u32(r);
}

fn handle_failure_in_method(m: &mut Machine) {
    let (_this, _sel, s, obj, file, line, fmt, mut va): (Id, Sel, Sel, Id, Id, i32, Id, VaList) =
        m.args();
    let desc = if fmt == NIL {
        String::new()
    } else {
        super::string::format_objc(m, fmt, &mut va)
    };
    let file = super::string::to_rust(m, file);
    let cls = objc::isa(m, obj);
    let reason = format!(
        "*** Assertion failure in -[{} {}], {file}:{line}: {desc}",
        m.objc.class_name(cls),
        objc::sel_name(m, s)
    );
    objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
}

fn handle_failure_in_function(m: &mut Machine) {
    let (_this, _sel, func, file, line, fmt, mut va): (Id, Sel, Id, Id, i32, Id, VaList) = m.args();
    let desc = if fmt == NIL {
        String::new()
    } else {
        super::string::format_objc(m, fmt, &mut va)
    };
    let func = super::string::to_rust(m, func);
    let file = super::string::to_rust(m, file);
    let reason = format!("*** Assertion failure in {func}, {file}:{line}: {desc}");
    objc::raise_exception(m, "NSInternalInconsistencyException", &reason);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSException",
        superclass: Some("NSObject"),
        class_methods: &[
            ("exceptionWithName:reason:userInfo:", exception_with_name),
            ("raise:format:", raise_format),
        ],
        instance_methods: &[
            ("initWithName:reason:userInfo:", init_with_name),
            ("raise", raise),
            ("name", name),
            ("reason", reason),
            ("userInfo", user_info),
            ("description", description),
            ("callStackSymbols", call_stack),
            ("callStackReturnAddresses", call_stack),
            ("dealloc", dealloc),
        ],
    },
    ClassTemplate {
        name: "NSAssertionHandler",
        superclass: Some("NSObject"),
        class_methods: &[("currentHandler", current_handler)],
        instance_methods: &[
            (
                "handleFailureInMethod:object:file:lineNumber:description:",
                handle_failure_in_method,
            ),
            (
                "handleFailureInFunction:file:lineNumber:description:",
                handle_failure_in_function,
            ),
        ],
    },
];

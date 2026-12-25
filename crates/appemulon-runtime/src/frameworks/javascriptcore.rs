use crate::objc::{self, alloc_object, autorelease, ClassTemplate, Id, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use boa_engine::context::time::JsInstant;
use boa_engine::context::{Clock, ContextBuilder, HostHooks};
use boa_engine::gc::{empty_trace, Finalize, Trace};
use boa_engine::object::{JsData, JsObject, ObjectInitializer};
use boa_engine::property::Attribute;
use boa_engine::realm::Realm;
use boa_engine::{js_string, Context, JsError, JsNativeError, JsResult, JsString, JsSymbol, JsValue, NativeFunction};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

mod context;
mod convert;
mod value;

const WEB: Id = NIL;

static SERIALS: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct State {
    serial: u64,
    vms: HashMap<Id, Vm>,
    contexts: HashMap<Id, ContextData>,
    values: HashMap<Id, ValueData>,
    pages: HashMap<Id, Realm>,
    frames: Vec<Frame>,
    default_handler: GuestPtr,
}

struct Vm {
    engine: Option<Box<Context>>,
    tag: JsSymbol,
    fresh: bool,
}

struct ContextData {
    vm: Id,
    realm: Realm,
    name: Id,
    exception: Id,
    handler: GuestPtr,
    wrappers: HashMap<Id, JsObject>,
    prune_at: usize,
    deref: JsObject,
}

struct ValueData {
    context: Id,
    value: JsValue,
}

struct Frame {
    context: Id,
    this: JsValue,
    args: Vec<JsValue>,
    callee: JsValue,
}

impl serde::Serialize for State {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.vms.keys().any(|k| *k != WEB) || !self.contexts.is_empty() {
            return crate::savestate::refuse::<S>("a JavaScriptCore virtual machine is alive");
        }
        s.serialize_unit()
    }
}

impl<'de> serde::Deserialize<'de> for State {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        <()>::deserialize(d)?;
        Ok(State::default())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owned {
    Object,
    Block,
}

struct Handle {
    serial: u64,
    id: Id,
    owned: Owned,
    vm: Id,
    context: Id,
}

impl Finalize for Handle {
    fn finalize(&self) {
        let _ = RELEASED.try_with(|r| r.borrow_mut().push((self.serial, self.id, self.owned)));
    }
}

unsafe impl Trace for Handle {
    empty_trace!();
}

impl JsData for Handle {}

type Payload = Box<dyn std::any::Any + Send>;

thread_local! {
    static MACHINES: RefCell<Vec<*mut Machine>> = const { RefCell::new(Vec::new()) };
    static LENT: RefCell<Vec<(u64, Id, *mut Context)>> = const { RefCell::new(Vec::new()) };
    static RELEASED: RefCell<Vec<(u64, Id, Owned)>> = const { RefCell::new(Vec::new()) };
    static PENDING: RefCell<Vec<Option<Payload>>> = const { RefCell::new(Vec::new()) };
}

struct Hooks(crate::foundation::timezone::TimeZoneData);

impl HostHooks for Hooks {
    fn local_timezone_offset_seconds(&self, unix_time_seconds: i64) -> i32 {
        self.0.offset_at(unix_time_seconds as f64 - crate::foundation::date::REFERENCE_EPOCH)
    }
}

struct EmulatedClock;

impl Clock for EmulatedClock {
    fn now(&self) -> JsInstant {
        let t = crate::clock::now().max(0.0);
        JsInstant::new(t.trunc() as u64, (t.fract() * 1e9) as u32)
    }

    fn system_time_millis(&self) -> i64 {
        (crate::clock::unix_now() * 1000.0) as i64
    }
}

fn serial(m: &mut Machine) -> u64 {
    if m.fw.jscore.serial == 0 {
        m.fw.jscore.serial = SERIALS.fetch_add(1, Ordering::Relaxed);
    }
    m.fw.jscore.serial
}

fn new_engine(m: &mut Machine) -> Vm {
    let zone = crate::foundation::timezone::system_data(m);
    let engine = match ContextBuilder::new().host_hooks(Rc::new(Hooks(zone))).clock(Rc::new(EmulatedClock)).build() {
        Ok(c) => c,
        Err(e) => m.crash(&format!("JavaScriptCore: the JavaScript engine failed to start: {e}")),
    };
    let Some(tag) = JsSymbol::new(Some(js_string!("JSWrappedObjCObject"))) else {
        m.crash("JavaScriptCore: the JavaScript engine ran out of symbols");
    };
    Vm { engine: Some(Box::new(engine)), tag, fresh: true }
}

fn add_vm(m: &mut Machine, vm: Id) {
    let v = new_engine(m);
    m.fw.jscore.vms.insert(vm, v);
}

fn lent(serial: u64, vm: Id) -> Option<*mut Context> {
    LENT.with(|l| l.borrow().iter().rev().find(|(s, v, _)| *s == serial && *v == vm).map(|(_, _, p)| *p))
}

fn top_machine() -> Option<*mut Machine> {
    MACHINES.with(|s| s.borrow().last().copied())
}

struct Entered {
    machine: *mut Machine,
    vm: Id,
    engine: Option<Box<Context>>,
}

impl Drop for Entered {
    fn drop(&mut self) {
        MACHINES.with(|s| s.borrow_mut().pop());
        PENDING.with(|p| p.borrow_mut().pop());
        if let Some(engine) = self.engine.take() {
            LENT.with(|l| l.borrow_mut().pop());
            let m = unsafe { &mut *self.machine };
            if let Some(v) = m.fw.jscore.vms.get_mut(&self.vm) {
                v.engine = Some(engine);
            }
        }
    }
}

fn stash_unwind(payload: Payload) {
    PENDING.with(|p| {
        if let Some(slot) = p.borrow_mut().last_mut() {
            if slot.is_none() {
                *slot = Some(payload);
            }
        }
    });
}

fn with_engine<R>(m: &mut Machine, vm: Id, f: impl FnOnce(&mut Machine, &mut Context) -> R) -> R {
    let serial = serial(m);
    let mp: *mut Machine = m;
    let mut guard = Entered { machine: mp, vm, engine: None };
    let p = match lent(serial, vm) {
        Some(p) => p,
        None => {
            let Some(mut engine) = m.fw.jscore.vms.get_mut(&vm).and_then(|v| v.engine.take()) else {
                m.crash(&format!("JavaScriptCore: virtual machine {vm:#x} has no engine"));
            };
            let p: *mut Context = &mut *engine;
            guard.engine = Some(engine);
            LENT.with(|l| l.borrow_mut().push((serial, vm, p)));
            p
        }
    };
    MACHINES.with(|s| s.borrow_mut().push(mp));
    PENDING.with(|s| s.borrow_mut().push(None));
    let r = f(m, unsafe { &mut *p });
    if guard.engine.is_some() {
        let cx = unsafe { &mut *p };
        if let Err(e) = cx.run_jobs() {
            eprintln!("appemulon: JavaScriptCore: a promise job threw {e}");
        }
        cx.clear_kept_objects();
    }
    let pending = PENDING.with(|s| s.borrow_mut().last_mut().and_then(Option::take));
    drop(guard);
    drain_released(m);
    if let Some(payload) = pending {
        std::panic::resume_unwind(payload);
    }
    r
}

fn with_realm<R>(m: &mut Machine, vm: Id, realm: Realm, f: impl FnOnce(&mut Machine, &mut Context) -> R) -> R {
    with_engine(m, vm, |m, cx| {
        let old = cx.enter_realm(realm);
        let r = f(m, cx);
        cx.enter_realm(old);
        r
    })
}

fn context_data(m: &Machine, c: Id) -> &ContextData {
    match m.fw.jscore.contexts.get(&c) {
        Some(d) => d,
        None => m.crash(&format!("{c:#x} is not an initialized JSContext")),
    }
}

fn with_context<R>(m: &mut Machine, c: Id, f: impl FnOnce(&mut Machine, &mut Context) -> R) -> R {
    let d = context_data(m, c);
    let (vm, realm) = (d.vm, d.realm.clone());
    with_realm(m, vm, realm, f)
}

fn drain_released(m: &mut Machine) {
    let serial = m.fw.jscore.serial;
    loop {
        let batch: Vec<(Id, Owned)> = RELEASED.with(|r| {
            let mut r = r.borrow_mut();
            let mine: Vec<(Id, Owned)> = r.iter().filter(|(s, _, _)| *s == serial).map(|(_, id, o)| (*id, *o)).collect();
            r.retain(|(s, _, _)| *s != serial);
            mine
        });
        if batch.is_empty() {
            return;
        }
        for (id, owned) in batch {
            match owned {
                Owned::Object => objc::release(m, id),
                Owned::Block => crate::libc::blocks::release_block(m, id),
            }
        }
    }
}

fn opaque(e: JsError, cx: &mut Context) -> JsValue {
    match e.into_opaque(cx) {
        Ok(v) => v,
        Err(e) => JsNativeError::range().with_message(e.to_string()).into_opaque(cx).into(),
    }
}

fn type_error(msg: &str) -> JsError {
    JsNativeError::typ().with_message(msg.to_string()).into()
}

fn js_text(v: &JsValue, cx: &mut Context) -> String {
    match v.to_string(cx) {
        Ok(s) => s.to_std_string_lossy(),
        Err(_) => String::new(),
    }
}

fn console_method(level: &'static str) -> NativeFunction {
    let f = match level {
        "log" => console_log as fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>,
        "info" => console_info,
        "warn" => console_warn,
        "error" => console_error,
        _ => console_debug,
    };
    NativeFunction::from_fn_ptr(f)
}

fn console_print(level: &str, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let mut parts = Vec::with_capacity(args.len());
    for a in args {
        parts.push(a.to_string(cx)?.to_std_string_lossy());
    }
    eprintln!("appemulon: JavaScript console.{level}: {}", parts.join(" "));
    Ok(JsValue::undefined())
}

fn console_log(_this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    console_print("log", args, cx)
}

fn console_info(_this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    console_print("info", args, cx)
}

fn console_warn(_this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    console_print("warn", args, cx)
}

fn console_error(_this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    console_print("error", args, cx)
}

fn console_debug(_this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    console_print("debug", args, cx)
}

fn install_console(cx: &mut Context) {
    let mut b = ObjectInitializer::new(cx);
    for level in ["log", "info", "warn", "error", "debug"] {
        b.function(console_method(level), JsString::from(level), 0);
    }
    let console = b.build();
    let global = cx.global_object();
    let _ = global.define_property_or_throw(
        js_string!("console"),
        boa_engine::property::PropertyDescriptor::builder().value(console).writable(true).enumerable(false).configurable(true),
        cx,
    );
}

fn new_realm(m: &mut Machine, vm: Id) -> Realm {
    let first = m.fw.jscore.vms.get_mut(&vm).is_some_and(|v| std::mem::replace(&mut v.fresh, false));
    with_engine(m, vm, |m, cx| {
        let realm = if first {
            cx.realm().clone()
        } else {
            match cx.create_realm() {
                Ok(r) => r,
                Err(e) => m.crash(&format!("JavaScriptCore: could not create a global object: {e}")),
            }
        };
        let old = cx.enter_realm(realm.clone());
        install_console(cx);
        cx.enter_realm(old);
        realm
    })
}

fn new_value(m: &mut Machine, c: Id, value: JsValue) -> Id {
    let cls = objc::class_named(m, "JSValue");
    let o = alloc_object(m, cls);
    objc::retain(m, c);
    m.fw.jscore.values.insert(o, ValueData { context: c, value });
    autorelease(m, o)
}

fn value_data(m: &Machine, v: Id) -> &ValueData {
    match m.fw.jscore.values.get(&v) {
        Some(d) => d,
        None => m.crash(&format!("{v:#x} is not an initialized JSValue")),
    }
}

fn js_value_of(m: &Machine, v: Id) -> Option<JsValue> {
    m.fw.jscore.values.get(&v).map(|d| d.value.clone())
}

fn undefined_value(m: &mut Machine, c: Id) -> Id {
    new_value(m, c, JsValue::undefined())
}

fn notify_exception(m: &mut Machine, c: Id, exception: JsValue) {
    let ev = new_value(m, c, exception);
    let handler = context_data(m, c).handler;
    if handler == 0 {
        return;
    }
    let h = crate::libc::blocks::copy_block(m, handler);
    crate::foundation::util::call_block(m, h, &[c, ev]);
    crate::libc::blocks::release_block(m, h);
}

fn value_or_exception(m: &mut Machine, c: Id, r: Result<JsValue, JsValue>) -> Id {
    match r {
        Ok(v) => new_value(m, c, v),
        Err(e) => {
            notify_exception(m, c, e);
            undefined_value(m, c)
        }
    }
}

fn set_exception(m: &mut Machine, c: Id, v: Id) {
    let v = objc::retain(m, v);
    let old = match m.fw.jscore.contexts.get_mut(&c) {
        Some(d) => std::mem::replace(&mut d.exception, v),
        None => NIL,
    };
    objc::release(m, old);
}

fn take_exception(m: &mut Machine, c: Id) -> Id {
    match m.fw.jscore.contexts.get_mut(&c) {
        Some(d) => std::mem::replace(&mut d.exception, NIL),
        None => NIL,
    }
}

fn default_exception_handler(m: &mut Machine) {
    let (_block, c, exception): (GuestPtr, Id, Id) = m.args();
    if m.fw.jscore.contexts.contains_key(&c) {
        set_exception(m, c, exception);
    }
}

fn default_handler(m: &mut Machine) -> GuestPtr {
    if m.fw.jscore.default_handler == 0 {
        let invoke = crate::dyld::host_fn_trampoline(m, "<JSContext default exception handler>", default_exception_handler);
        let sig = m.alloc_static_cstr("v12@?0@\"JSContext\"4@\"JSValue\"8");
        let desc = m.alloc_static(12);
        let b = m.alloc_static(20);
        let cls = objc::class_named(m, "__NSGlobalBlock__");
        let mem = m.mem_mut();
        mem.write_u32(desc, 0);
        mem.write_u32(desc + 4, 20);
        mem.write_u32(desc + 8, sig);
        mem.write_u32(b, cls);
        mem.write_u32(b + 4, (1 << 28) | (1 << 30));
        mem.write_u32(b + 8, 0);
        mem.write_u32(b + 12, invoke);
        mem.write_u32(b + 16, desc);
        m.fw.jscore.default_handler = b;
    }
    m.fw.jscore.default_handler
}

fn page_realm(m: &mut Machine, page: Id) -> Realm {
    if !m.fw.jscore.vms.contains_key(&WEB) {
        add_vm(m, WEB);
    }
    if let Some(r) = m.fw.jscore.pages.get(&page) {
        return r.clone();
    }
    let realm = new_realm(m, WEB);
    with_realm(m, WEB, realm.clone(), |_, cx| {
        let global = cx.global_object();
        for name in ["window", "self", "frames"] {
            let _ = global.set(JsString::from(name), global.clone(), false, cx);
        }
    });
    m.fw.jscore.pages.insert(page, realm.clone());
    realm
}

fn set_navigator(cx: &mut Context, user_agent: &str) {
    let platform = if crate::uikit::device() == crate::uikit::Device::IPad { "iPad" } else { "iPhone" };
    let version = user_agent.strip_prefix("Mozilla/").unwrap_or(user_agent);
    let mut b = ObjectInitializer::new(cx);
    for (k, v) in [
        ("userAgent", user_agent),
        ("appVersion", version),
        ("appName", "Netscape"),
        ("appCodeName", "Mozilla"),
        ("platform", platform),
        ("product", "Gecko"),
        ("vendor", "Apple Computer, Inc."),
    ] {
        b.property(JsString::from(k), JsString::from(v), Attribute::ENUMERABLE);
    }
    let navigator = b.build();
    let global = cx.global_object();
    let _ = global.define_property_or_throw(
        js_string!("navigator"),
        boa_engine::property::PropertyDescriptor::builder().value(navigator).writable(false).enumerable(true).configurable(true),
        cx,
    );
}

pub enum PageError {
    Exception(String),
    Unsupported,
}

fn eval_in_page(m: &mut Machine, page: Id, user_agent: &str, src: &str) -> Result<JsValue, String> {
    let realm = page_realm(m, page);
    with_realm(m, WEB, realm, |_, cx| {
        set_navigator(cx, user_agent);
        match cx.eval(boa_engine::Source::from_bytes(src)) {
            Ok(v) => Ok(v),
            Err(e) => {
                let v = opaque(e, cx);
                Err(exception_message(&v, cx))
            }
        }
    })
}

fn exception_message(v: &JsValue, cx: &mut Context) -> String {
    if let Some(o) = v.as_object() {
        if let Ok(msg) = o.get(js_string!("message"), cx) {
            if !msg.is_undefined() {
                let name = o.get(js_string!("name"), cx).ok().filter(|n| !n.is_undefined()).map(|n| js_text(&n, cx)).unwrap_or_else(|| "Error".to_string());
                return format!("{name}: {}", js_text(&msg, cx));
            }
        }
    }
    js_text(v, cx)
}

pub fn page_string(m: &mut Machine, page: Id, user_agent: &str, src: &str) -> String {
    match eval_in_page(m, page, user_agent, src) {
        Ok(v) if v.is_boolean() || v.is_number() || v.is_string() => with_engine(m, WEB, |_, cx| js_text(&v, cx)),
        _ => String::new(),
    }
}

pub fn page_object(m: &mut Machine, page: Id, user_agent: &str, src: &str) -> Result<Id, PageError> {
    let v = eval_in_page(m, page, user_agent, src).map_err(PageError::Exception)?;
    let realm = page_realm(m, page);
    with_realm(m, WEB, realm, |m, cx| {
        if !convert::serializable(&v, cx) {
            return Err(PageError::Unsupported);
        }
        convert::to_objc_plain(m, cx, &v).map_err(|e| {
            let v = opaque(e, cx);
            PageError::Exception(exception_message(&v, cx))
        })
    })
}

pub fn drop_page(m: &mut Machine, page: Id) {
    m.fw.jscore.pages.remove(&page);
}

pub const CLASSES: &[ClassTemplate] = &[context::VM_CLASS, context::CONTEXT_CLASS, value::VALUE_CLASS];

#[cfg(test)]
mod tests;

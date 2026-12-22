use crate::objc::{
    self, alloc_object, free_object, isa, msg, pop_pool, push_pool, raw_autorelease,
    raw_release, raw_retain, retain_count, ClassTemplate, Class, Id, Sel, NIL,
};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::string::to_rust;
use crate::objc::CategoryTemplate;

fn class_alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let zone_sel = objc::sel(m, "allocWithZone:");
    let meta = isa(m, cls);
    let root = objc::class_named(m, "NSObject");
    let root_meta = isa(m, root);
    let ours = m.objc.lookup_imp(root_meta, zone_sel);
    let theirs = m.objc.lookup_imp(meta, zone_sel);
    if theirs.is_some() && theirs != ours {
        super::thread::tail_send(m, cls, zone_sel, &[0]);
        return;
    }
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn class_alloc_with_zone(m: &mut Machine) {
    let (cls, _sel, _zone): (Class, Sel, u32) = m.args();
    let o = alloc_object(m, cls);
    m.ret_u32(o);
}

fn class_new(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = msg(m, cls, "alloc", &[]);
    let r = msg(m, o, "init", &[]);
    m.ret_u32(r);
}

fn class_self(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(cls);
}

fn class_superclass(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = m.objc.superclass_of(cls);
    m.ret_u32(r);
}

fn class_description(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let name = m.objc.class_name(cls).to_string();
    let s = super::string::new_autoreleased(m, &name);
    m.ret_u32(s);
}

fn class_instances_respond(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Sel) = m.args();
    let r = objc::lookup_or_resolve(m, cls, s).is_some();
    m.ret_bool(r);
}

fn class_is_subclass_of(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Class) = m.args();
    let r = m.objc.is_subclass(cls, other);
    m.ret_bool(r);
}

fn class_conforms(m: &mut Machine) {
    let (cls, _sel, proto): (Class, Sel, GuestPtr) = m.args();
    let r = objc::class_conforms_to_protocol(m, cls, proto);
    m.ret_bool(r);
}

fn class_noop_initialize(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn class_instance_method_for(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Sel) = m.args();
    let r = m.objc.lookup_imp(cls, s).unwrap_or(0);
    m.ret_u32(r);
}

fn class_retain(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    m.ret_u32(cls);
}

fn class_release(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

fn retain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    raw_retain(m, this);
    m.ret_u32(this);
}

fn release(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    raw_release(m, this);
}

fn autorelease_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    raw_autorelease(m, this);
    m.ret_u32(this);
}

fn retain_count_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = retain_count(m, this);
    m.ret_u32(r);
}

fn self_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn class_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = isa(m, this);
    m.ret_u32(r);
}

fn superclass_m(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = isa(m, this);
    let r = m.objc.superclass_of(c);
    m.ret_u32(r);
}

fn zone_m(m: &mut Machine) {
    m.ret_u32(0);
}

fn is_kind_of_class(m: &mut Machine) {
    let (this, _sel, cls): (Id, Sel, Class) = m.args();
    let c = isa(m, this);
    let r = m.objc.is_subclass(c, cls);
    m.ret_bool(r);
}

fn is_member_of_class(m: &mut Machine) {
    let (this, _sel, cls): (Id, Sel, Class) = m.args();
    let r = isa(m, this) == cls;
    m.ret_bool(r);
}

fn responds_to_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let c = isa(m, this);
    let r = objc::lookup_or_resolve(m, c, s).is_some();
    m.ret_bool(r);
}

fn conforms_to_protocol(m: &mut Machine) {
    let (this, _sel, proto): (Id, Sel, GuestPtr) = m.args();
    let c = isa(m, this);
    let r = objc::class_conforms_to_protocol(m, c, proto);
    m.ret_bool(r);
}

fn method_for_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let c = isa(m, this);
    let r = m.objc.lookup_imp(c, s).unwrap_or(0);
    m.ret_u32(r);
}

fn perform_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    super::thread::tail_send(m, this, s, &[]);
}

fn perform_selector_with(m: &mut Machine) {
    let (this, _sel, s, a): (Id, Sel, Sel, Id) = m.args();
    super::thread::tail_send(m, this, s, &[a]);
}

fn perform_selector_with_with(m: &mut Machine) {
    let (this, _sel, s, a, b): (Id, Sel, Sel, Id, Id) = m.args();
    super::thread::tail_send(m, this, s, &[a, b]);
}

fn perform_after_delay(m: &mut Machine) {
    let (this, _sel, s, arg, delay): (Id, Sel, Sel, Id, f64) = m.args();
    super::runloop::schedule_perform_current(m, this, s, arg, delay);
}

fn perform_after_delay_in_modes(m: &mut Machine) {
    let (this, _sel, s, arg, delay, modes): (Id, Sel, Sel, Id, f64, Id) = m.args();
    if modes != NIL && super::array::items_of(m, modes).is_empty() {
        return;
    }
    super::runloop::schedule_perform_current(m, this, s, arg, delay);
}

fn perform_on_main_thread(m: &mut Machine) {
    let (this, _sel, s, arg, wait): (Id, Sel, Sel, Id, bool) = m.args();
    if !wait {
        super::runloop::schedule_perform(m, this, s, arg, 0.0);
        return;
    }
    perform_on(m, this, s, 0, arg, wait);
}

fn perform_on_thread(m: &mut Machine) {
    let (this, _sel, s, thread_obj, arg, wait): (Id, Sel, Sel, Id, Id, bool) = m.args();
    let main_ns = crate::thread::main_nsthread(m);
    let tid = if thread_obj == main_ns || thread_obj == NIL { 0 } else { crate::thread::tid_of_nsthread(m, thread_obj).unwrap_or(u32::MAX) };
    if tid == u32::MAX {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSObject performSelector:onThread:withObject:waitUntilDone:]: target thread exited while waiting for the perform");
    }
    perform_on(m, this, s, tid, arg, wait);
}

fn perform_on(m: &mut Machine, this: Id, s: Sel, tid: u32, arg: Id, wait: bool) {
    let me = crate::thread::current_id(m);
    if wait && tid == me {
        super::thread::tail_send(m, this, s, &[arg]);
        return;
    }
    let key = (me, this, s);
    let seq = match m.fw.foundation.pending_waits.get(&key) {
        Some(q) => *q,
        None => {
            let q = super::runloop::schedule_perform_on(m, tid, this, s, arg, 0.0);
            if wait {
                m.fw.foundation.pending_waits.insert(key, q);
            }
            q
        }
    };
    if !wait {
        return;
    }
    if !crate::thread::wait_until_held(m, "performSelector:onThread:waitUntilDone:", move |m| super::runloop::perform_done(m, seq), move |_| Some(tid)) {
        return;
    }
    m.fw.foundation.pending_waits.remove(&key);
}

fn perform_in_background(m: &mut Machine) {
    let (this, _sel, s, arg): (Id, Sel, Sel, Id) = m.args();
    super::thread::spawn_selector(m, this, s, arg);
}

fn cancel_previous_perform(m: &mut Machine) {
    let (this, _sel, s, arg): (Id, Sel, Sel, Id) = m.args();
    super::runloop::cancel_perform(m, this, Some((s, arg)));
}

fn cancel_previous_perform_all(m: &mut Machine) {
    let (target, _sel): (Id, Sel) = m.args();
    super::runloop::cancel_perform(m, target, None);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = isa(m, this);
    let c = super::kvo::visible_class(m, c);
    let name = m.objc.class_name(c).to_string();
    let s = super::string::new_autoreleased(m, &format!("<{name}: {this:#x}>"));
    m.ret_u32(s);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    m.ret_bool(this == other);
}

fn copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "copyWithZone:", &[0]);
    m.ret_u32(r);
}

fn mutable_copy(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "mutableCopyWithZone:", &[0]);
    m.ret_u32(r);
}

fn class_copy_with_zone(m: &mut Machine) {
    let (cls, _sel, _zone): (Class, Sel, u32) = m.args();
    m.ret_u32(cls);
}

fn awake_from_nib(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

fn does_not_recognize(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let c = isa(m, this);
    let reason = format!(
        "-[{} {}]: unrecognized selector sent to instance {this:#x}",
        m.objc.class_name(c),
        objc::sel_name(m, s)
    );
    objc::raise_exception(m, "NSInvalidArgumentException", &reason);
}

fn will_change_value(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    super::kvo::will_notify(m, this, key);
}

fn class_automatically_notifies(m: &mut Machine) {
    let (cls, _sel, key): (Class, Sel, Id) = m.args();
    let k = to_rust(m, key);
    let mut c = k.chars();
    let cap = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    let s = objc::sel(m, &format!("automaticallyNotifiesObserversOf{cap}"));
    let meta = m.objc.metaclass_of(cls);
    let r = if m.objc.lookup_imp(meta, s).is_some() { objc::msg_send(m, cls, s, &[]).0 & 0xff != 0 } else { true };
    m.ret_bool(r);
}

fn did_change_value(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    super::kvo::notify(m, this, key);
}

fn indexed_change(m: &mut Machine) -> (Id, String, super::kvo::ToMany) {
    let (this, _sel, kind, indexes, key): (Id, Sel, u32, Id, Id) = m.args();
    (this, to_rust(m, key), super::kvo::ToMany { kind, indexes })
}

fn will_change_indexes(m: &mut Machine) {
    let (this, key, many) = indexed_change(m);
    super::kvo::will_change_many(m, this, &key, Some(many));
}

fn did_change_indexes(m: &mut Machine) {
    let (this, key, many) = indexed_change(m);
    super::kvo::did_change_many(m, this, &key, Some(many));
}

fn set_change(m: &mut Machine) -> (Id, String, super::kvo::ToMany) {
    let (this, _sel, key, mutation, _objects): (Id, Sel, Id, u32, Id) = m.args();
    let kind = match mutation {
        1 => super::kvo::INSERTION,
        2 | 3 => super::kvo::REMOVAL,
        _ => super::kvo::REPLACEMENT,
    };
    (this, to_rust(m, key), super::kvo::ToMany { kind, indexes: NIL })
}

fn will_change_set(m: &mut Machine) {
    let (this, key, many) = set_change(m);
    super::kvo::will_change_many(m, this, &key, Some(many));
}

fn did_change_set(m: &mut Machine) {
    let (this, key, many) = set_change(m);
    super::kvo::did_change_many(m, this, &key, Some(many));
}

fn add_observer(m: &mut Machine) {
    let (this, _sel, observer, key, options, context): (Id, Sel, Id, Id, u32, GuestPtr) = m.args();
    super::kvo::add(m, this, observer, key, options, context);
}

fn remove_observer(m: &mut Machine) {
    let (this, _sel, observer, key): (Id, Sel, Id, Id) = m.args();
    super::kvo::remove(m, this, observer, key);
}

fn value_for_key(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = super::kvo::value_for_key(m, this, key);
    m.ret_u32(r);
}

fn set_value_for_key(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    super::kvo::set_value_for_key(m, this, value, key);
}

fn pool_init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    push_pool(m);
    let tid = crate::thread::current_id(m);
    m.fw.foundation.pool_objects.entry(tid).or_default().push(this);
    m.ret_u32(this);
}

fn pool_drain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let tid = crate::thread::current_id(m);
    let owned = m.fw.foundation.pool_objects.get(&tid).is_some_and(|s| s.contains(&this));
    if !owned {
        m.crash(&format!("-[NSAutoreleasePool drain] on pool {this:#x} that is not in the current thread's pool stack"));
    }
    while let Some(top) = m.fw.foundation.pool_objects.get_mut(&tid).and_then(|s| s.pop()) {
        pop_pool(m);
        if top == this {
            break;
        }
    }
    free_object(m, this);
}

fn pool_retain(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.crash("-[NSAutoreleasePool retain] is not allowed");
}

fn pool_autorelease(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.crash("-[NSAutoreleasePool autorelease] is not allowed");
}

fn pool_add_object(m: &mut Machine) {
    let (_cls, _sel, obj): (Class, Sel, Id) = m.args();
    raw_autorelease(m, obj);
}

pub fn send_init(m: &mut Machine, cls_name: &str) -> Id {
    let cls = objc::class_named(m, cls_name);
    let o = msg(m, cls, "alloc", &[]);
    msg(m, o, "init", &[])
}

fn proxy_is_proxy(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    m.ret_bool(true);
}

fn proxy_abstract(m: &mut Machine) {
    let (this, sel, _arg): (Id, Sel, u32) = m.args();
    let c = isa(m, this);
    let reason = format!("*** -[{} {}] called!", m.objc.class_name(c), objc::sel_name(m, sel));
    objc::raise_exception(m, "NSInvalidArgumentException", &reason);
}

fn class_resolve_nothing(m: &mut Machine) {
    let (_cls, _sel, _wanted): (Class, Sel, Sel) = m.args();
    m.ret_bool(false);
}

fn class_for_coder(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = msg(m, this, "class", &[]);
    m.ret_u32(r);
}

pub fn validator_selector(key: &str) -> String {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) => format!("validate{}{}:error:", c.to_uppercase(), chars.as_str()),
        None => "validate:error:".to_string(),
    }
}

pub fn custom_validation(m: &mut Machine, this: Id, io: GuestPtr, key: &str, err: GuestPtr) -> bool {
    let name = validator_selector(key);
    if !objc::responds_to(m, this, &name) {
        return true;
    }
    let s = objc::sel(m, &name);
    objc::msg_send(m, this, s, &[io, err]).0 & 0xff != 0
}

fn validate_value_for_key(m: &mut Machine) {
    let (this, _sel, io, key, err): (Id, Sel, GuestPtr, Id, GuestPtr) = m.args();
    let k = to_rust(m, key);
    let r = custom_validation(m, this, io, &k, err);
    m.ret_bool(r);
}

fn validate_value_for_key_path(m: &mut Machine) {
    let (this, _sel, io, path, err): (Id, Sel, GuestPtr, Id, GuestPtr) = m.args();
    let p = to_rust(m, path);
    let (target, last) = match p.rsplit_once('.') {
        Some((head, last)) => {
            let h = super::string::new_autoreleased(m, head);
            (msg(m, this, "valueForKeyPath:", &[h]), last.to_string())
        }
        None => (this, p),
    };
    let k = super::string::new_autoreleased(m, &last);
    let r = if target == NIL { true } else { msg(m, target, "validateValue:forKey:error:", &[io, k, err]) & 0xff != 0 };
    m.ret_bool(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSProxy",
        superclass: None,
        class_methods: &[
            ("alloc", class_alloc),
            ("allocWithZone:", class_alloc_with_zone),
            ("class", class_self),
            ("self", class_self),
            ("description", class_description),
            ("retain", class_retain),
            ("release", class_release),
            ("autorelease", class_retain),
            ("initialize", class_noop_initialize),
            ("load", class_noop_initialize),
            ("instancesRespondToSelector:", class_instances_respond),
            ("conformsToProtocol:", class_conforms),
        ],
        instance_methods: &[
            ("dealloc", dealloc),
            ("finalize", init),
            ("retain", retain),
            ("release", release),
            ("autorelease", autorelease_m),
            ("retainCount", retain_count_m),
            ("self", self_m),
            ("class", class_m),
            ("superclass", superclass_m),
            ("zone", zone_m),
            ("hash", hash),
            ("isEqual:", is_equal),
            ("isProxy", proxy_is_proxy),
            ("description", description),
            ("debugDescription", description),
            ("methodSignatureForSelector:", proxy_abstract),
            ("forwardInvocation:", proxy_abstract),
        ],
    },
    ClassTemplate {
        name: "NSObject",
        superclass: None,
        class_methods: &[
            ("instanceMethodSignatureForSelector:", super::invocation::instance_signature),
            ("methodSignatureForSelector:", super::invocation::object_signature),
            ("alloc", class_alloc),
            ("allocWithZone:", class_alloc_with_zone),
            ("new", class_new),
            ("self", class_self),
            ("class", class_self),
            ("superclass", class_superclass),
            ("description", class_description),
            ("instancesRespondToSelector:", class_instances_respond),
            ("isSubclassOfClass:", class_is_subclass_of),
            ("conformsToProtocol:", class_conforms),
            ("initialize", class_noop_initialize),
            ("load", class_noop_initialize),
            ("instanceMethodForSelector:", class_instance_method_for),
            ("retain", class_retain),
            ("release", class_release),
            ("autorelease", class_retain),
            ("copyWithZone:", class_copy_with_zone),
            ("resolveClassMethod:", class_resolve_nothing),
            ("resolveInstanceMethod:", class_resolve_nothing),
            ("automaticallyNotifiesObserversForKey:", class_automatically_notifies),
            ("cancelPreviousPerformRequestsWithTarget:", cancel_previous_perform_all),
            (
                "cancelPreviousPerformRequestsWithTarget:selector:object:",
                cancel_previous_perform,
            ),
        ],
        instance_methods: &[
            ("methodSignatureForSelector:", super::invocation::object_signature),
            ("init", init),
            ("dealloc", dealloc),
            ("finalize", init),
            ("retain", retain),
            ("release", release),
            ("autorelease", autorelease_m),
            ("retainCount", retain_count_m),
            ("self", self_m),
            ("class", class_m),
            ("superclass", superclass_m),
            ("zone", zone_m),
            ("isKindOfClass:", is_kind_of_class),
            ("isMemberOfClass:", is_member_of_class),
            ("respondsToSelector:", responds_to_selector),
            ("conformsToProtocol:", conforms_to_protocol),
            ("methodForSelector:", method_for_selector),
            ("performSelector:", perform_selector),
            ("performSelector:withObject:", perform_selector_with),
            ("performSelector:withObject:withObject:", perform_selector_with_with),
            ("performSelector:withObject:afterDelay:", perform_after_delay),
            ("performSelector:withObject:afterDelay:inModes:", perform_after_delay_in_modes),
            ("performSelector:onThread:withObject:waitUntilDone:", perform_on_thread),
            (
                "performSelectorOnMainThread:withObject:waitUntilDone:",
                perform_on_main_thread,
            ),
            ("performSelectorOnMainThread:withObject:waitUntilDone:modes:", perform_on_main_thread),
            ("performSelectorInBackground:withObject:", perform_in_background),
            ("description", description),
            ("debugDescription", description),
            ("hash", hash),
            ("isEqual:", is_equal),
            ("copy", copy),
            ("mutableCopy", mutable_copy),
            ("doesNotRecognizeSelector:", does_not_recognize),
            ("awakeFromNib", awake_from_nib),
            ("isProxy", zone_m),
            ("willChangeValueForKey:", will_change_value),
            ("didChangeValueForKey:", did_change_value),
            ("willChange:valuesAtIndexes:forKey:", will_change_indexes),
            ("didChange:valuesAtIndexes:forKey:", did_change_indexes),
            ("willChangeValueForKey:withSetMutation:usingObjects:", will_change_set),
            ("didChangeValueForKey:withSetMutation:usingObjects:", did_change_set),
            (
                "addObserver:forKeyPath:options:context:",
                add_observer,
            ),
            ("removeObserver:forKeyPath:", remove_observer),
            ("valueForKey:", value_for_key),
            ("setValue:forKey:", set_value_for_key),
            ("classForCoder", class_for_coder),
            ("validateValue:forKey:error:", validate_value_for_key),
            ("validateValue:forKeyPath:error:", validate_value_for_key_path),
        ],
    },
    ClassTemplate {
        name: "Protocol",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "NSAutoreleasePool",
        superclass: Some("NSObject"),
        class_methods: &[("addObject:", pool_add_object)],
        instance_methods: &[
            ("init", pool_init),
            ("drain", pool_drain),
            ("release", pool_drain),
            ("retain", pool_retain),
            ("autorelease", pool_autorelease),
        ],
    },
];

fn perform_on_thread_modes(m: &mut Machine) {
    let (this, _sel, s, thread, arg, wait, _modes): (Id, Sel, Sel, Id, Id, bool, Id) = m.args();
    let sel = objc::sel(m, "performSelector:onThread:withObject:waitUntilDone:");
    super::thread::tail_send(m, this, sel, &[s, thread, arg, wait as u32]);
}

fn remove_observer_context(m: &mut Machine) {
    let (this, _sel, observer, path, _ctx): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let sel = objc::sel(m, "removeObserver:forKeyPath:");
    super::thread::tail_send(m, this, sel, &[observer, path]);
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSObject",
        class_methods: &[],
        instance_methods: &[("performSelector:onThread:withObject:waitUntilDone:modes:", perform_on_thread_modes), ("removeObserver:forKeyPath:context:", remove_observer_context), ("observationInfo", super::kvo::observation_info), ("setObservationInfo:", super::kvo::set_observation_info)],
    },
    CategoryTemplate { class: "NSObject", class_methods: &[], instance_methods: &[("valueForUndefinedKey:", value_for_undefined), ("setValue:forUndefinedKey:", set_value_for_undefined)] },
];

fn undefined_key(m: &mut Machine, this: Id, key: Id, setter: bool) -> ! {
    let cls = m.objc.class_name(objc::isa(m, this)).to_string();
    let k = if key == NIL { "(null)".to_string() } else { to_rust(m, key) };
    let what = if setter { "setValue:forUndefinedKey:" } else { "valueForUndefinedKey:" };
    objc::raise_exception(m, "NSUnknownKeyException", &format!("[<{cls} {this:#x}> {what}]: this class is not key value coding-compliant for the key {k}."))
}

fn value_for_undefined(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    undefined_key(m, this, key, false);
}

fn set_value_for_undefined(m: &mut Machine) {
    let (this, _sel, _v, key): (Id, Sel, Id, Id) = m.args();
    undefined_key(m, this, key, true);
}

use super::*;
use crate::dyld::host_fn_trampoline;
use crate::foundation::number::{new_number_autoreleased, number_of, NumberData};
use crate::testbench::Bench;
use crate::HostFn;

thread_local! {
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn record_exception(m: &mut Machine) {
    let (_block, c, exc): (GuestPtr, Id, Id) = m.args();
    let s = objc::msg(m, exc, "toString", &[]);
    let text = crate::foundation::string::to_rust(m, s);
    let current = m.fw.jscore.contexts.contains_key(&c);
    SEEN.with(|v| v.borrow_mut().push(format!("{current}:{text}")));
}

fn add_ints(m: &mut Machine) {
    let (_block, a, b): (GuestPtr, i32, i32) = m.args();
    m.ret_u32(a.wrapping_add(b) as u32);
}

fn describe_this(m: &mut Machine) {
    let (_block, s): (GuestPtr, Id) = m.args();
    let this = objc::msg_class(m, "JSContext", "currentThis", &[]);
    let args = objc::msg_class(m, "JSContext", "currentArguments", &[]);
    let n = crate::foundation::array::items_of(m, args).len();
    let name = objc::msg(m, this, "objectForKeyedSubscript:", &[s]);
    let name = objc::msg(m, name, "toString", &[]);
    let text = format!("{}/{n}", crate::foundation::string::to_rust(m, name));
    let r = crate::foundation::string::new_autoreleased(m, &text);
    m.ret_u32(r);
}

fn throw_from_block(m: &mut Machine) {
    let (_block,): (GuestPtr,) = m.args();
    let c = objc::msg_class(m, "JSContext", "currentContext", &[]);
    let msg = crate::foundation::string::new_autoreleased(m, "from native");
    let e = objc::msg_class(m, "JSValue", "valueWithNewErrorFromMessage:inContext:", &[msg, c]);
    objc::msg(m, c, "setException:", &[e]);
}

fn block(b: &mut Bench, name: &'static str, f: HostFn, sig: &str) -> GuestPtr {
    let invoke = host_fn_trampoline(&mut b.m, name, f);
    let sig = b.cstr(sig);
    let desc = b.alloc(12);
    let d: Vec<u8> = [0u32, 20, sig].iter().flat_map(|w| w.to_le_bytes()).collect();
    b.write(desc, &d);
    let blk = b.alloc(20);
    let isa = objc::class_named(&b.m, "__NSGlobalBlock__");
    let words = [isa, (1 << 28) | (1 << 30), 0, invoke, desc];
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    b.write(blk, &bytes);
    blk
}

fn context(b: &mut Bench) -> Id {
    let c = b.class_msg("JSContext", "alloc", &[]);
    b.msg(c, "init", &[])
}

fn eval(b: &mut Bench, c: Id, src: &str) -> Id {
    let s = b.string(src);
    b.msg(c, "evaluateScript:", &[s])
}

fn text(b: &mut Bench, v: Id) -> String {
    let s = b.msg(v, "toString", &[]);
    b.string_of(s).unwrap_or_default()
}

fn number(b: &mut Bench, n: f64) -> Id {
    new_number_autoreleased(&mut b.m, NumberData::Double(n))
}

#[test]
fn scripts_evaluate_and_convert_to_objc() {
    let mut b = Bench::new();
    let c = context(&mut b);
    let v = eval(&mut b, c, "var x = 20; x * 2 + 2");
    assert_eq!(b.msg(v, "toInt32", &[]), 42);
    assert_eq!(b.msg(v, "isNumber", &[]) & 0xff, 1);
    assert_eq!(b.msg(v, "isString", &[]) & 0xff, 0);
    let v = eval(&mut b, c, "'Hello, ' + ['wor', 'ld'].join('')");
    assert_eq!(text(&mut b, v), "Hello, world");
    let v = eval(&mut b, c, "x");
    assert_eq!(b.msg(v, "toUInt32", &[]), 20);
    let v = eval(&mut b, c, "({a: 1.5, b: [true, null, 'z'], c: undefined})");
    assert_eq!(b.msg(v, "isObject", &[]) & 0xff, 1);
    let d = b.msg(v, "toDictionary", &[]);
    assert_eq!(b.msg(d, "count", &[]), 2);
    let ka = b.string("a");
    let a = b.msg(d, "objectForKey:", &[ka]);
    assert!(matches!(number_of(&mut b.m, a), Some(NumberData::Double(x)) if x == 1.5));
    let kb = b.string("b");
    let arr = b.msg(d, "objectForKey:", &[kb]);
    let items = crate::foundation::array::items_of(&mut b.m, arr);
    assert_eq!(items.len(), 3);
    assert!(matches!(number_of(&mut b.m, items[0]), Some(NumberData::Bool(true))));
    let null = b.class_msg("NSNull", "null", &[]);
    assert_eq!(items[1], null);
    assert_eq!(b.string_of(items[2]).as_deref(), Some("z"));
    let v = eval(&mut b, c, "[1, 2, 3]");
    assert_eq!(b.msg(v, "isArray", &[]) & 0xff, 1);
    let third = b.msg(v, "objectAtIndexedSubscript:", &[2]);
    assert_eq!(b.msg(third, "toInt32", &[]), 3);
    let v = eval(&mut b, c, "'text'");
    assert_eq!(b.msg(v, "toArray", &[]), NIL);
    assert_ne!(b.msg(c, "exception", &[]), NIL);
}

#[test]
fn objc_values_cross_into_javascript() {
    let mut b = Bench::new();
    let c = context(&mut b);
    let dict = b.dict(&[("name", "galaga"), ("kind", "shooter")]);
    let key = b.string("game");
    b.msg(c, "setObject:forKeyedSubscript:", &[dict, key]);
    let v = eval(&mut b, c, "game.name + '/' + Object.keys(game).length");
    assert_eq!(text(&mut b, v), "galaga/2");
    let obj = b.class_msg("NSObject", "new", &[]);
    let k1 = b.string("o1");
    let k2 = b.string("o2");
    b.msg(c, "setObject:forKeyedSubscript:", &[obj, k1]);
    b.msg(c, "setObject:forKeyedSubscript:", &[obj, k2]);
    let v = eval(&mut b, c, "o1 === o2 && typeof o1");
    assert_eq!(text(&mut b, v), "object");
    let back = b.msg(c, "objectForKeyedSubscript:", &[k1]);
    assert_eq!(b.msg(back, "toObject", &[]), obj);
    let n = number(&mut b, 2.25);
    let v = b.class_msg("JSValue", "valueWithObject:inContext:", &[n, c]);
    assert_eq!(text(&mut b, v), "2.25");
    let t = b.class_msg("JSValue", "valueWithBool:inContext:", &[1, c]);
    assert_eq!(b.msg(t, "isBoolean", &[]) & 0xff, 1);
    let u = b.class_msg("JSValue", "valueWithUndefinedInContext:", &[c]);
    assert_eq!(b.msg(u, "isUndefined", &[]) & 0xff, 1);
    let nl = b.class_msg("JSValue", "valueWithNullInContext:", &[c]);
    assert_eq!(b.msg(nl, "isNull", &[]) & 0xff, 1);
    assert_eq!(b.msg(nl, "toObject", &[]), b.class_msg("NSNull", "null", &[]));
}

#[test]
fn values_call_construct_and_edit_properties() {
    let mut b = Bench::new();
    let c = context(&mut b);
    let f = eval(&mut b, c, "(function (a, b) { return a * b; })");
    let six = number(&mut b, 6.0);
    let seven = number(&mut b, 7.0);
    let args = crate::foundation::array::new_array_autoreleased(&mut b.m, &[six, seven]);
    let r = b.msg(f, "callWithArguments:", &[args]);
    assert_eq!(b.msg(r, "toInt32", &[]), 42);
    let math = eval(&mut b, c, "Math");
    let max = b.string("max");
    let r = b.msg(math, "invokeMethod:withArguments:", &[max, args]);
    assert_eq!(b.msg(r, "toInt32", &[]), 7);
    let ctor = eval(&mut b, c, "(function Pair(a, b) { this.sum = a + b; })");
    let r = b.msg(ctor, "constructWithArguments:", &[args]);
    let sum = b.string("sum");
    let s = b.msg(r, "objectForKeyedSubscript:", &[sum]);
    assert_eq!(b.msg(s, "toInt32", &[]), 13);
    assert_eq!(b.msg(r, "isInstanceOf:", &[ctor]) & 0xff, 1);
    let o = b.class_msg("JSValue", "valueWithNewObjectInContext:", &[c]);
    let key = b.string("level");
    let lvl = number(&mut b, 3.0);
    b.msg(o, "setObject:forKeyedSubscript:", &[lvl, key]);
    assert_eq!(b.msg(o, "hasProperty:", &[key]) & 0xff, 1);
    assert_eq!(b.msg(o, "deleteProperty:", &[key]) & 0xff, 1);
    assert_eq!(b.msg(o, "hasProperty:", &[key]) & 0xff, 0);
    let a = b.class_msg("JSValue", "valueWithNewArrayInContext:", &[c]);
    b.msg(a, "setObject:atIndexedSubscript:", &[lvl, 4]);
    let len = b.string("length");
    let l = b.msg(a, "objectForKeyedSubscript:", &[len]);
    assert_eq!(b.msg(l, "toInt32", &[]), 5);
    let i = b.class_msg("JSValue", "valueWithInt32:inContext:", &[3, c]);
    assert_eq!(b.msg(i, "isEqualToObject:", &[lvl]) & 0xff, 1);
    let s3 = b.string("3");
    assert_eq!(b.msg(i, "isEqualToObject:", &[s3]) & 0xff, 0);
    assert_eq!(b.msg(i, "isEqualWithTypeCoercionToObject:", &[s3]) & 0xff, 1);
    assert_eq!(b.msg(f, "context", &[]), c);
}

#[test]
fn exceptions_reach_the_context_and_its_handler() {
    let mut b = Bench::new();
    SEEN.with(|v| v.borrow_mut().clear());
    let c = context(&mut b);
    let v = eval(&mut b, c, "throw new TypeError('boom')");
    assert_eq!(b.msg(v, "isUndefined", &[]) & 0xff, 1);
    let e = b.msg(c, "exception", &[]);
    assert_ne!(e, NIL);
    assert_eq!(text(&mut b, e), "TypeError: boom");
    b.msg(c, "setException:", &[NIL]);
    assert_eq!(b.msg(c, "exception", &[]), NIL);
    let h = block(&mut b, "record_exception", record_exception, "v12@?0@\"JSContext\"4@\"JSValue\"8");
    b.msg(c, "setExceptionHandler:", &[h]);
    assert_ne!(b.msg(c, "exceptionHandler", &[]), 0);
    eval(&mut b, c, "null.field");
    assert_eq!(b.msg(c, "exception", &[]), NIL);
    let seen = SEEN.with(|v| v.borrow().clone());
    assert_eq!(seen.len(), 1);
    assert!(seen[0].starts_with("true:TypeError"), "{seen:?}");
}

#[test]
fn blocks_become_javascript_functions() {
    let mut b = Bench::new();
    let c = context(&mut b);
    let add = block(&mut b, "add_ints", add_ints, "i12@?0i4i8");
    let key = b.string("add");
    b.msg(c, "setObject:forKeyedSubscript:", &[add, key]);
    let v = eval(&mut b, c, "typeof add + ':' + add(40, 2) + ':' + add.length");
    assert_eq!(text(&mut b, v), "function:42:2");
    let d = block(&mut b, "describe_this", describe_this, "@8@?0@\"NSString\"4");
    let key = b.string("describe");
    b.msg(c, "setObject:forKeyedSubscript:", &[d, key]);
    let v = eval(&mut b, c, "({title: 'galaga', describe: describe}).describe('title', 1, 2)");
    assert_eq!(text(&mut b, v), "galaga/3");
    assert_eq!(b.class_msg("JSContext", "currentContext", &[]), NIL);
    let t = block(&mut b, "throw_from_block", throw_from_block, "v4@?0");
    let key = b.string("fail");
    b.msg(c, "setObject:forKeyedSubscript:", &[t, key]);
    let v = eval(&mut b, c, "var caught = 'none'; try { fail(); } catch (e) { caught = e.message; } caught");
    assert_eq!(text(&mut b, v), "from native");
    assert_eq!(b.msg(c, "exception", &[]), NIL);
    let back = b.msg(c, "objectForKeyedSubscript:", &[key]);
    assert_eq!(b.msg(back, "isObject", &[]) & 0xff, 1);
}

#[test]
fn contexts_share_a_virtual_machine_but_not_globals() {
    let mut b = Bench::new();
    let vm = b.class_msg("JSVirtualMachine", "alloc", &[]);
    let vm = b.msg(vm, "init", &[]);
    let c1 = b.class_msg("JSContext", "alloc", &[]);
    let c1 = b.msg(c1, "initWithVirtualMachine:", &[vm]);
    let c2 = b.class_msg("JSContext", "alloc", &[]);
    let c2 = b.msg(c2, "initWithVirtualMachine:", &[vm]);
    assert_eq!(b.msg(c1, "virtualMachine", &[]), vm);
    eval(&mut b, c1, "var shared = 'one'");
    let v = eval(&mut b, c2, "typeof shared");
    assert_eq!(text(&mut b, v), "undefined");
    let name = b.string("Ads");
    b.msg(c1, "setName:", &[name]);
    let n = b.msg(c1, "name", &[]);
    assert_eq!(b.string_of(n).as_deref(), Some("Ads"));
    let g = b.msg(c1, "globalObject", &[]);
    let k = b.string("shared");
    let s = b.msg(g, "objectForKeyedSubscript:", &[k]);
    assert_eq!(text(&mut b, s), "one");
    let d = eval(&mut b, c1, "new Date(Date.UTC(2001, 0, 1, 0, 0, 10))");
    assert_eq!(b.msg(d, "isDate", &[]) & 0xff, 1);
    let date = b.msg(d, "toDate", &[]);
    let secs = crate::foundation::date::interval_of(&mut b.m, date);
    assert_eq!(secs, 10.0);
    assert!(bincode::serde::encode_to_vec(&b.m.fw.jscore, bincode::config::standard()).is_err());
}

#[test]
fn web_pages_evaluate_with_their_user_agent() {
    let mut b = Bench::new();
    let page = b.class_msg("NSObject", "new", &[]);
    let ua = "Mozilla/5.0 (iPhone; CPU iPhone OS 9_3 like Mac OS X) Mobile/13E233";
    assert_eq!(page_string(&mut b.m, page, ua, "navigator.userAgent"), ua);
    assert_eq!(page_string(&mut b.m, page, ua, "window.counter = 4; counter * 2"), "8");
    assert_eq!(page_string(&mut b.m, page, ua, "counter + 1"), "5");
    assert_eq!(page_string(&mut b.m, page, ua, "({})"), "");
    assert_eq!(page_string(&mut b.m, page, ua, "throw 1"), "");
    let r = page_object(&mut b.m, page, ua, "[navigator.appName, 1, null]").unwrap_or(NIL);
    let items = crate::foundation::array::items_of(&mut b.m, r);
    assert_eq!(items.len(), 3);
    assert_eq!(b.string_of(items[0]).as_deref(), Some("Netscape"));
    assert!(matches!(page_object(&mut b.m, page, ua, "undefinedName"), Err(PageError::Exception(t)) if t.starts_with("ReferenceError")));
    assert!(matches!(page_object(&mut b.m, page, ua, "(function () {})"), Err(PageError::Unsupported)));
    drop_page(&mut b.m, page);
    assert_eq!(page_string(&mut b.m, page, ua, "typeof counter"), "undefined");
    assert!(bincode::serde::encode_to_vec(&b.m.fw.jscore, bincode::config::standard()).is_ok());
}

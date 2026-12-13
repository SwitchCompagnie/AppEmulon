use super::{context_data, js_value_of, new_value, serial, stash_unwind, top_machine, type_error, Frame, Handle, Owned, LENT};
use crate::foundation::number::{new_number_autoreleased, number_of, NumberData};
use crate::foundation::string::{new_autoreleased, to_rust};
use crate::objc::{self, autorelease, msg, Id, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use boa_engine::builtins::object::OrdinaryObject;
use boa_engine::object::builtins::{JsArray, JsDate};
use boa_engine::object::{FunctionObjectBuilder, JsObject};
use boa_engine::property::{PropertyDescriptor, PropertyKey};
use boa_engine::{js_string, Context, JsError, JsResult, JsString, JsSymbol, JsValue, NativeFunction};
use std::collections::{HashMap, HashSet};

const BLOCK_HAS_COPY_DISPOSE: u32 = 1 << 25;
const BLOCK_HAS_SIGNATURE: u32 = 1 << 30;

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Kind {
    Void,
    Value,
    Object,
    Str,
    Number,
    Date,
    Array,
    Dict,
    OfClass(String),
    ClassObject,
    Bool,
    Int(u8),
    Float,
    Double,
    Point,
    Size,
    Rect,
    Range,
}

pub(super) fn kind_of(t: &str) -> Option<Kind> {
    let t = t.trim_start_matches(|c| "rnNoORV".contains(c));
    let k = match *t.as_bytes().first()? {
        b'v' => Kind::Void,
        b'@' => match t.strip_prefix("@\"").and_then(|r| r.strip_suffix('"')) {
            Some(name) => match name.split('<').next().unwrap_or("") {
                "" => Kind::Object,
                "JSValue" => Kind::Value,
                "NSString" => Kind::Str,
                "NSNumber" => Kind::Number,
                "NSDate" => Kind::Date,
                "NSArray" => Kind::Array,
                "NSDictionary" => Kind::Dict,
                other => Kind::OfClass(other.to_string()),
            },
            None => Kind::Object,
        },
        b'#' => Kind::ClassObject,
        b'B' => Kind::Bool,
        c @ (b'c' | b'C' | b's' | b'S' | b'i' | b'I' | b'l' | b'L' | b'q' | b'Q') => Kind::Int(c),
        b'f' => Kind::Float,
        b'd' => Kind::Double,
        b'{' => {
            let name = t[1..].split('=').next().unwrap_or("");
            match name {
                "CGPoint" => Kind::Point,
                "CGSize" => Kind::Size,
                "CGRect" => Kind::Rect,
                "_NSRange" => Kind::Range,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(k)
}

pub(super) fn block_types(m: &Machine, block: GuestPtr) -> Option<Vec<String>> {
    if block == 0 || !m.mem().is_valid(block, 20) {
        return None;
    }
    let flags = m.mem().read_u32(block + 4);
    if flags & BLOCK_HAS_SIGNATURE == 0 {
        return None;
    }
    let desc = m.mem().read_u32(block + 16);
    let off = if flags & BLOCK_HAS_COPY_DISPOSE != 0 { 16 } else { 8 };
    if !m.mem().is_valid(desc, off + 4) {
        return None;
    }
    let sig = m.mem().read_u32(desc + off);
    if sig == 0 {
        return None;
    }
    let types = crate::foundation::invocation::split_types(&m.mem().cstr(sig));
    (types.len() >= 2).then_some(types)
}

fn block_kinds(m: &Machine, block: GuestPtr) -> Option<(Kind, Vec<Kind>)> {
    let types = block_types(m, block)?;
    let ret = kind_of(&types[0])?;
    let args = types[2..].iter().map(|t| kind_of(t).filter(|k| *k != Kind::Void)).collect::<Option<Vec<Kind>>>()?;
    Some((ret, args))
}

pub(super) fn tag(m: &Machine, vm: Id) -> Option<JsSymbol> {
    m.fw.jscore.vms.get(&vm).map(|v| v.tag.clone())
}

pub(super) fn wrapped(m: &Machine, cx: &mut Context, vm: Id, v: &JsValue) -> JsResult<Option<Id>> {
    let Some(o) = v.as_object() else {
        return Ok(None);
    };
    if let Some(h) = o.downcast_ref::<Handle>() {
        return Ok(Some(h.id));
    }
    if !o.is_callable() {
        return Ok(None);
    }
    let Some(tag) = tag(m, vm) else {
        return Ok(None);
    };
    if !o.has_own_property(tag.clone(), cx)? {
        return Ok(None);
    }
    let h = o.get(tag, cx)?;
    Ok(h.as_object().and_then(|h| h.downcast_ref::<Handle>().map(|h| h.id)))
}

pub(super) fn to_js(m: &mut Machine, cx: &mut Context, c: Id, obj: Id) -> JsResult<JsValue> {
    let mut seen = HashMap::new();
    objc_value(m, cx, c, obj, &mut seen)
}

fn objc_value(m: &mut Machine, cx: &mut Context, c: Id, obj: Id, seen: &mut HashMap<Id, JsValue>) -> JsResult<JsValue> {
    if obj == NIL {
        return Ok(JsValue::undefined());
    }
    if let Some(v) = seen.get(&obj) {
        return Ok(v.clone());
    }
    if let Some(v) = js_value_of(m, obj) {
        return Ok(v);
    }
    if objc::is_kind_of(m, obj, "NSArray") {
        let items = crate::foundation::array::items_of(m, obj);
        let arr = JsArray::from_iter(std::iter::empty::<JsValue>(), cx);
        seen.insert(obj, arr.clone().into());
        for (i, it) in items.iter().enumerate() {
            let v = objc_value(m, cx, c, *it, seen)?;
            arr.create_data_property_or_throw(i, v, cx)?;
        }
        return Ok(arr.into());
    }
    if objc::is_kind_of(m, obj, "NSDictionary") {
        let entries = crate::foundation::dictionary::entries(m, obj);
        let o = JsObject::with_object_proto(cx.intrinsics());
        seen.insert(obj, o.clone().into());
        for (k, v) in entries {
            if !objc::is_kind_of(m, k, "NSString") {
                continue;
            }
            let key = to_rust(m, k);
            let jv = objc_value(m, cx, c, v, seen)?;
            o.set(JsString::from(key.as_str()), jv, false, cx)?;
        }
        return Ok(o.into());
    }
    if objc::is_kind_of(m, obj, "NSNull") {
        return Ok(JsValue::null());
    }
    if objc::is_kind_of(m, obj, "NSString") {
        let s = to_rust(m, obj);
        return Ok(JsString::from(s.as_str()).into());
    }
    if objc::is_kind_of(m, obj, "NSNumber") {
        return Ok(match number_of(m, obj) {
            Some(NumberData::Bool(b)) => JsValue::from(b),
            Some(n) => JsValue::from(n.as_f64()),
            None => {
                let s = objc::sel(m, "doubleValue");
                let (lo, hi) = objc::msg_send(m, obj, s, &[]);
                JsValue::from(f64::from_bits((hi as u64) << 32 | lo as u64))
            }
        });
    }
    if objc::is_kind_of(m, obj, "NSDate") {
        let t = crate::foundation::date::interval_of(m, obj);
        return new_date(cx, (t + crate::foundation::date::REFERENCE_EPOCH) * 1000.0);
    }
    wrapper(m, cx, c, obj)
}

pub(super) fn new_date(cx: &mut Context, ms: f64) -> JsResult<JsValue> {
    let d = JsDate::new(cx);
    d.set_time(ms, cx)?;
    Ok(d.into())
}

fn deref(m: &Machine, c: Id, weak: &JsObject, cx: &mut Context) -> JsResult<JsValue> {
    let f = context_data(m, c).deref.clone();
    f.call(&weak.clone().into(), &[], cx)
}

fn wrapper(m: &mut Machine, cx: &mut Context, c: Id, obj: Id) -> JsResult<JsValue> {
    if let Some(weak) = context_data(m, c).wrappers.get(&obj).cloned() {
        let v = deref(m, c, &weak, cx)?;
        if v.is_object() {
            return Ok(v);
        }
    }
    let vm = context_data(m, c).vm;
    let serial = serial(m);
    let function = if objc::is_kind_of(m, obj, "NSBlock") && block_kinds(m, obj).is_some() { block_function(m, cx, c, vm, serial, obj) } else { None };
    let target = match function {
        Some(f) => f,
        None => {
            objc::retain(m, obj);
            let proto = cx.intrinsics().constructors().object().prototype();
            JsObject::from_proto_and_data(Some(proto), Handle { serial, id: obj, owned: Owned::Object, vm, context: c })
        }
    };
    let weak = cx.intrinsics().constructors().weak_ref().constructor().construct(&[target.clone().into()], None, cx)?;
    prune(m, cx, c)?;
    if let Some(d) = m.fw.jscore.contexts.get_mut(&c) {
        d.wrappers.insert(obj, weak);
    }
    Ok(target.into())
}

fn prune(m: &mut Machine, cx: &mut Context, c: Id) -> JsResult<()> {
    let d = context_data(m, c);
    if d.wrappers.len() < d.prune_at {
        return Ok(());
    }
    let all: Vec<(Id, JsObject)> = d.wrappers.iter().map(|(k, v)| (*k, v.clone())).collect();
    let mut dead = Vec::new();
    for (k, w) in all {
        if !deref(m, c, &w, cx)?.is_object() {
            dead.push(k);
        }
    }
    if let Some(d) = m.fw.jscore.contexts.get_mut(&c) {
        for k in dead {
            d.wrappers.remove(&k);
        }
        d.prune_at = (d.wrappers.len() * 2).max(64);
    }
    Ok(())
}

fn block_function(m: &mut Machine, cx: &mut Context, c: Id, vm: Id, serial: u64, block: GuestPtr) -> Option<JsObject> {
    let tag = tag(m, vm)?;
    let (_, args) = block_kinds(m, block)?;
    let copy = crate::libc::blocks::copy_block(m, block);
    let handle = JsObject::from_proto_and_data(None::<JsObject>, Handle { serial, id: copy, owned: Owned::Block, vm, context: c });
    let realm = cx.realm().clone();
    let f = FunctionObjectBuilder::new(&realm, NativeFunction::from_copy_closure_with_captures(call_block, handle.clone())).length(args.len()).build();
    let desc = PropertyDescriptor::builder().value(handle.clone()).writable(false).enumerable(false).configurable(false);
    let f: JsObject = f.into();
    let back = PropertyDescriptor::builder().value(f.clone()).writable(false).enumerable(false).configurable(false);
    match (f.define_property_or_throw(tag.clone(), desc, cx), handle.define_property_or_throw(tag, back, cx)) {
        (Ok(_), Ok(_)) => Some(f),
        _ => None,
    }
}

fn call_block(this: &JsValue, args: &[JsValue], handle: &JsObject, cx: &mut Context) -> JsResult<JsValue> {
    let Some((serial, block, vm, c)) = handle.downcast_ref::<Handle>().map(|h| (h.serial, h.id, h.vm, h.context)) else {
        return Err(type_error("Objective-C block wrapper is broken"));
    };
    let Some(mp) = top_machine() else {
        return Err(type_error("Objective-C block called outside of JavaScriptCore"));
    };
    let m = unsafe { &mut *mp };
    if m.fw.jscore.serial != serial || !m.fw.jscore.contexts.contains_key(&c) {
        return Err(type_error("the JSContext of this Objective-C block no longer exists"));
    }
    let p: *mut Context = cx;
    LENT.with(|l| l.borrow_mut().push((serial, vm, p)));
    let callee = match tag(m, vm) {
        Some(t) => handle.get(t, cx).unwrap_or_default(),
        None => JsValue::undefined(),
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| invoke_block(m, c, vm, block, this, args, callee)));
    LENT.with(|l| l.borrow_mut().pop());
    match r {
        Ok(r) => r,
        Err(payload) => {
            stash_unwind(payload);
            Err(type_error("an Objective-C exception was thrown by a block called from JavaScript"))
        }
    }
}

fn invoke_block(m: &mut Machine, c: Id, vm: Id, block: GuestPtr, this: &JsValue, args: &[JsValue], callee: JsValue) -> JsResult<JsValue> {
    let Some((ret, kinds)) = block_kinds(m, block) else {
        return Err(type_error("Objective-C block has an unsupported signature"));
    };
    let sret = struct_size(&ret).filter(|s| *s > 4).map(|s| m.heap.alloc(s));
    let mut words: Vec<u32> = sret.into_iter().collect();
    words.push(block);
    let converted = super::with_context(m, c, |m, cx| -> JsResult<Vec<u32>> {
        let mut out = Vec::new();
        for (i, k) in kinds.iter().enumerate() {
            let a = args.get(i).cloned().unwrap_or_default();
            out.extend(arg_words(m, cx, c, vm, k, &a)?);
        }
        Ok(out)
    });
    let converted = match converted {
        Ok(w) => w,
        Err(e) => {
            if let Some(b) = sret {
                m.heap.free(b);
            }
            return Err(e);
        }
    };
    words.extend(converted);
    let saved = super::take_exception(m, c);
    m.fw.jscore.frames.push(Frame { context: c, this: this.clone(), args: args.to_vec(), callee });
    let invoke = m.mem().read_u32(block + 12);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.call_guest(invoke, &words)));
    m.fw.jscore.frames.pop();
    let thrown = super::take_exception(m, c);
    if let Some(d) = m.fw.jscore.contexts.get_mut(&c) {
        d.exception = saved;
    }
    let (r0, r1) = match r {
        Ok(v) => v,
        Err(payload) => {
            objc::release(m, thrown);
            std::panic::resume_unwind(payload);
        }
    };
    if thrown != NIL {
        let v = js_value_of(m, thrown).unwrap_or_default();
        objc::release(m, thrown);
        if let Some(b) = sret {
            m.heap.free(b);
        }
        return Err(JsError::from_opaque(v));
    }
    let r = super::with_context(m, c, |m, cx| ret_value(m, cx, c, &ret, r0, r1, sret));
    if let Some(b) = sret {
        m.heap.free(b);
    }
    r
}

fn struct_size(k: &Kind) -> Option<u32> {
    match k {
        Kind::Point | Kind::Size | Kind::Range => Some(8),
        Kind::Rect => Some(16),
        _ => None,
    }
}

fn field(cx: &mut Context, v: &JsValue, name: &str) -> JsResult<f64> {
    match v.as_object() {
        Some(o) => o.get(JsString::from(name), cx)?.to_number(cx),
        None => Ok(f64::NAN),
    }
}

pub(super) fn struct_words(cx: &mut Context, k: &Kind, v: &JsValue) -> JsResult<Vec<u32>> {
    let names: &[&str] = match k {
        Kind::Point => &["x", "y"],
        Kind::Size => &["width", "height"],
        Kind::Rect => &["x", "y", "width", "height"],
        Kind::Range => &["location", "length"],
        _ => &[],
    };
    let mut out = Vec::new();
    for n in names {
        let f = field(cx, v, n)?;
        out.push(if *k == Kind::Range { f as u32 } else { (f as f32).to_bits() });
    }
    Ok(out)
}

pub(super) fn struct_value(cx: &mut Context, k: &Kind, words: &[u32]) -> JsValue {
    let names: &[&str] = match k {
        Kind::Point => &["x", "y"],
        Kind::Size => &["width", "height"],
        Kind::Rect => &["x", "y", "width", "height"],
        Kind::Range => &["location", "length"],
        _ => &[],
    };
    let o = JsObject::with_object_proto(cx.intrinsics());
    for (n, w) in names.iter().zip(words) {
        let v = if *k == Kind::Range { *w as f64 } else { f32::from_bits(*w) as f64 };
        let _ = o.create_data_property_or_throw(JsString::from(*n), v, cx);
    }
    o.into()
}

fn int_words(code: u8, n: f64) -> Vec<u32> {
    match code {
        b'c' => vec![(n as i32) as i8 as i32 as u32],
        b'C' => vec![(n as u32) as u8 as u32],
        b's' => vec![(n as i32) as i16 as i32 as u32],
        b'S' => vec![(n as u32) as u16 as u32],
        b'i' | b'l' => vec![(n as i32) as u32],
        b'I' | b'L' => vec![n as u32],
        b'q' => {
            let v = n as i64 as u64;
            vec![v as u32, (v >> 32) as u32]
        }
        _ => {
            let v = n as u64;
            vec![v as u32, (v >> 32) as u32]
        }
    }
}

fn arg_words(m: &mut Machine, cx: &mut Context, c: Id, vm: Id, k: &Kind, v: &JsValue) -> JsResult<Vec<u32>> {
    let w = match k {
        Kind::Void => Vec::new(),
        Kind::Value => vec![new_value(m, c, v.clone())],
        Kind::Object => vec![to_objc(m, cx, vm, v)?],
        Kind::Str => vec![to_ns_string(m, cx, vm, v)?],
        Kind::Number => vec![to_ns_number(m, cx, vm, v)?],
        Kind::Date => vec![to_ns_date(m, cx, vm, v)?],
        Kind::Array => vec![to_container(m, cx, vm, v, true)?.unwrap_or(NIL)],
        Kind::Dict => vec![to_container(m, cx, vm, v, false)?.unwrap_or(NIL)],
        Kind::OfClass(name) => {
            let o = wrapped(m, cx, vm, v)?.unwrap_or(NIL);
            vec![if o != NIL && objc::is_kind_of(m, o, name) { o } else { NIL }]
        }
        Kind::ClassObject => {
            let o = wrapped(m, cx, vm, v)?.unwrap_or(NIL);
            vec![if m.objc.is_class(o) { o } else { NIL }]
        }
        Kind::Bool => vec![v.to_boolean() as u32],
        Kind::Int(code) => int_words(*code, v.to_number(cx)?),
        Kind::Float => vec![(v.to_number(cx)? as f32).to_bits()],
        Kind::Double => {
            let b = v.to_number(cx)?.to_bits();
            vec![b as u32, (b >> 32) as u32]
        }
        Kind::Point | Kind::Size | Kind::Rect | Kind::Range => struct_words(cx, k, v)?,
    };
    Ok(w)
}

fn ret_value(m: &mut Machine, cx: &mut Context, c: Id, k: &Kind, r0: u32, r1: u32, sret: Option<GuestPtr>) -> JsResult<JsValue> {
    let wide = (r1 as u64) << 32 | r0 as u64;
    Ok(match k {
        Kind::Void => JsValue::undefined(),
        Kind::Value | Kind::Object | Kind::Str | Kind::Number | Kind::Date | Kind::Array | Kind::Dict | Kind::OfClass(_) | Kind::ClassObject => to_js(m, cx, c, r0)?,
        Kind::Bool => JsValue::from(r0 & 0xff != 0),
        Kind::Int(code) => JsValue::from(match code {
            b'c' => r0 as u8 as i8 as f64,
            b'C' => (r0 & 0xff) as f64,
            b's' => r0 as u16 as i16 as f64,
            b'S' => (r0 & 0xffff) as f64,
            b'i' | b'l' => r0 as i32 as f64,
            b'I' | b'L' => r0 as f64,
            b'q' => wide as i64 as f64,
            _ => wide as f64,
        }),
        Kind::Float => JsValue::from(f32::from_bits(r0) as f64),
        Kind::Double => JsValue::from(f64::from_bits(wide)),
        Kind::Point | Kind::Size | Kind::Rect | Kind::Range => {
            let words: Vec<u32> = match sret {
                Some(b) => (0..struct_size(k).unwrap_or(0) / 4).map(|i| m.mem().read_u32(b + i * 4)).collect(),
                None => vec![r0, r1],
            };
            struct_value(cx, k, &words)
        }
    })
}

pub(super) fn to_ns_string(m: &mut Machine, cx: &mut Context, vm: Id, v: &JsValue) -> JsResult<Id> {
    if let Some(o) = wrapped(m, cx, vm, v)? {
        if objc::is_kind_of(m, o, "NSString") {
            return Ok(o);
        }
    }
    let s = v.to_string(cx)?.to_std_string_lossy();
    Ok(new_autoreleased(m, &s))
}

pub(super) fn to_ns_number(m: &mut Machine, cx: &mut Context, vm: Id, v: &JsValue) -> JsResult<Id> {
    if let Some(o) = wrapped(m, cx, vm, v)? {
        if objc::is_kind_of(m, o, "NSNumber") {
            return Ok(o);
        }
    }
    let n = v.to_number(cx)?;
    Ok(new_number_autoreleased(m, NumberData::Double(n)))
}

fn date_from_ms(m: &mut Machine, ms: f64) -> Id {
    let d = crate::foundation::date::new_date(m, ms / 1000.0 - crate::foundation::date::REFERENCE_EPOCH);
    autorelease(m, d)
}

pub(super) fn to_ns_date(m: &mut Machine, cx: &mut Context, vm: Id, v: &JsValue) -> JsResult<Id> {
    if let Some(o) = wrapped(m, cx, vm, v)? {
        if objc::is_kind_of(m, o, "NSDate") {
            return Ok(o);
        }
    }
    let ms = v.to_number(cx)?;
    Ok(date_from_ms(m, ms))
}

pub(super) fn to_container(m: &mut Machine, cx: &mut Context, vm: Id, v: &JsValue, array: bool) -> JsResult<Option<Id>> {
    let class = if array { "NSArray" } else { "NSDictionary" };
    if let Some(o) = wrapped(m, cx, vm, v)? {
        if objc::is_kind_of(m, o, class) {
            return Ok(Some(o));
        }
    }
    let Some(o) = v.as_object() else {
        if v.is_null_or_undefined() {
            return Ok(None);
        }
        return Err(type_error(&format!("Cannot convert primitive to {class}")));
    };
    let mut seen = HashMap::new();
    let r = if array { array_of(m, cx, vm, &o, &mut seen)? } else { dictionary_of(m, cx, vm, &o, &mut seen)? };
    Ok(Some(r))
}

pub(super) fn to_objc(m: &mut Machine, cx: &mut Context, vm: Id, v: &JsValue) -> JsResult<Id> {
    let mut seen = HashMap::new();
    js_object(m, cx, vm, v, &mut seen)
}

fn js_object(m: &mut Machine, cx: &mut Context, vm: Id, v: &JsValue, seen: &mut HashMap<JsObject, Id>) -> JsResult<Id> {
    if v.is_undefined() {
        return Ok(NIL);
    }
    if v.is_null() {
        return Ok(objc::msg_class(m, "NSNull", "null", &[]));
    }
    if let Some(b) = v.as_boolean() {
        return Ok(new_number_autoreleased(m, NumberData::Bool(b)));
    }
    if let Some(n) = v.as_number() {
        return Ok(new_number_autoreleased(m, NumberData::Double(n)));
    }
    if let Some(s) = v.as_string() {
        let s = s.to_std_string_lossy();
        return Ok(new_autoreleased(m, &s));
    }
    let Some(o) = v.as_object() else {
        return Ok(NIL);
    };
    if let Some(id) = wrapped(m, cx, vm, v)? {
        return Ok(id);
    }
    if let Some(id) = seen.get(&o) {
        return Ok(*id);
    }
    if let Ok(d) = JsDate::from_object(o.clone()) {
        let ms = d.get_time(cx)?.to_number(cx)?;
        return Ok(date_from_ms(m, ms));
    }
    if o.is_array() {
        return array_of(m, cx, vm, &o, seen);
    }
    dictionary_of(m, cx, vm, &o, seen)
}

fn array_of(m: &mut Machine, cx: &mut Context, vm: Id, o: &JsObject, seen: &mut HashMap<JsObject, Id>) -> JsResult<Id> {
    let arr = crate::foundation::array::new_mutable_array(m, &[]);
    let arr = autorelease(m, arr);
    seen.insert(o.clone(), arr);
    let len = o.get(js_string!("length"), cx)?.to_u32(cx)?;
    for i in 0..len {
        let item = o.get(i, cx)?;
        let mut x = js_object(m, cx, vm, &item, seen)?;
        if x == NIL {
            x = objc::msg_class(m, "NSNull", "null", &[]);
        }
        msg(m, arr, "addObject:", &[x]);
    }
    Ok(arr)
}

pub(super) fn enumerable_names(o: &JsObject, cx: &mut Context) -> JsResult<Vec<JsString>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut cur = Some(o.clone());
    while let Some(obj) = cur {
        for key in obj.own_property_keys(cx)? {
            let name = match &key {
                PropertyKey::String(s) => s.clone(),
                PropertyKey::Index(i) => JsString::from(i.get().to_string().as_str()),
                PropertyKey::Symbol(_) => continue,
            };
            if !seen.insert(name.clone()) {
                continue;
            }
            let enumerable = OrdinaryObject::property_is_enumerable(&obj.clone().into(), &[name.clone().into()], cx)?;
            if enumerable.to_boolean() {
                out.push(name);
            }
        }
        cur = obj.prototype();
    }
    Ok(out)
}

fn dictionary_of(m: &mut Machine, cx: &mut Context, vm: Id, o: &JsObject, seen: &mut HashMap<JsObject, Id>) -> JsResult<Id> {
    let d = objc::msg_class(m, "NSMutableDictionary", "dictionary", &[]);
    seen.insert(o.clone(), d);
    for name in enumerable_names(o, cx)? {
        let item = o.get(name.clone(), cx)?;
        let x = js_object(m, cx, vm, &item, seen)?;
        if x != NIL {
            let k = new_autoreleased(m, &name.to_std_string_lossy());
            msg(m, d, "setObject:forKey:", &[x, k]);
        }
    }
    Ok(d)
}

pub(super) fn serializable(v: &JsValue, cx: &mut Context) -> bool {
    let mut seen = HashSet::new();
    serializable_inner(v, cx, &mut seen)
}

fn serializable_inner(v: &JsValue, cx: &mut Context, seen: &mut HashSet<JsObject>) -> bool {
    if v.is_symbol() || v.is_bigint() {
        return false;
    }
    let Some(o) = v.as_object() else {
        return true;
    };
    if o.is_callable() {
        return false;
    }
    if !seen.insert(o.clone()) {
        return true;
    }
    if JsDate::from_object(o.clone()).is_ok() {
        return true;
    }
    let Ok(names) = enumerable_names(&o, cx) else {
        return false;
    };
    for name in names {
        match o.get(name, cx) {
            Ok(item) => {
                if !serializable_inner(&item, cx, seen) {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    true
}

pub(super) fn to_objc_plain(m: &mut Machine, cx: &mut Context, v: &JsValue) -> JsResult<Id> {
    to_objc(m, cx, super::WEB, v)
}

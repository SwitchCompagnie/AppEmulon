use super::convert::{self, Kind};
use super::{context_data, new_value, notify_exception, opaque, type_error, undefined_value, value_data, with_context};
use crate::objc::{self, free_object, Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use boa_engine::builtins::object::OrdinaryObject;
use boa_engine::object::builtins::{JsDate, JsRegExp};
use boa_engine::object::JsObject;
use boa_engine::property::PropertyKey;
use boa_engine::{js_string, Context, JsResult, JsString, JsValue};

fn run<T>(m: &mut Machine, this: Id, f: impl FnOnce(&mut Machine, &mut Context, Id, Id, JsValue) -> JsResult<T>) -> Option<T> {
    let d = value_data(m, this);
    let (c, v) = (d.context, d.value.clone());
    let vm = context_data(m, c).vm;
    let r = with_context(m, c, |m, cx| f(m, cx, c, vm, v).map_err(|e| opaque(e, cx)));
    match r {
        Ok(t) => Some(t),
        Err(e) => {
            notify_exception(m, c, e);
            None
        }
    }
}

fn run_value(m: &mut Machine, this: Id, f: impl FnOnce(&mut Machine, &mut Context, Id, Id, JsValue) -> JsResult<JsValue>) -> Id {
    let c = value_data(m, this).context;
    match run(m, this, f) {
        Some(v) => new_value(m, c, v),
        None => undefined_value(m, c),
    }
}

fn in_context(m: &mut Machine, c: Id, f: impl FnOnce(&mut Machine, &mut Context, Id) -> JsResult<JsValue>) -> Id {
    let vm = context_data(m, c).vm;
    let r = with_context(m, c, |m, cx| f(m, cx, vm).map_err(|e| opaque(e, cx)));
    super::value_or_exception(m, c, r)
}

fn key_of(m: &mut Machine, cx: &mut Context, c: Id, key: Id) -> JsResult<PropertyKey> {
    let k = convert::to_js(m, cx, c, key)?;
    k.to_property_key(cx)
}

fn arguments(m: &mut Machine, cx: &mut Context, c: Id, list: Id) -> JsResult<Vec<JsValue>> {
    if list == NIL {
        return Ok(Vec::new());
    }
    let items = crate::foundation::array::items_of(m, list);
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        out.push(convert::to_js(m, cx, c, it)?);
    }
    Ok(out)
}

fn c_value_with_object(m: &mut Machine) {
    let (_cls, _sel, obj, c): (Class, Sel, Id, Id) = m.args();
    let r = in_context(m, c, |m, cx, _| convert::to_js(m, cx, c, obj));
    m.ret_u32(r);
}

fn c_value_with_bool(m: &mut Machine) {
    let (_cls, _sel, b, c): (Class, Sel, bool, Id) = m.args();
    let r = new_value(m, c, JsValue::from(b));
    m.ret_u32(r);
}

fn c_value_with_double(m: &mut Machine) {
    let (_cls, _sel, d, c): (Class, Sel, f64, Id) = m.args();
    let r = new_value(m, c, JsValue::from(d));
    m.ret_u32(r);
}

fn c_value_with_int32(m: &mut Machine) {
    let (_cls, _sel, i, c): (Class, Sel, i32, Id) = m.args();
    let r = new_value(m, c, JsValue::from(i));
    m.ret_u32(r);
}

fn c_value_with_uint32(m: &mut Machine) {
    let (_cls, _sel, i, c): (Class, Sel, u32, Id) = m.args();
    let r = new_value(m, c, JsValue::from(i));
    m.ret_u32(r);
}

fn c_value_with_new_object(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Id) = m.args();
    let r = in_context(m, c, |_, cx, _| Ok(JsObject::with_object_proto(cx.intrinsics()).into()));
    m.ret_u32(r);
}

fn c_value_with_new_array(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Id) = m.args();
    let r = in_context(m, c, |_, cx, _| Ok(boa_engine::object::builtins::JsArray::from_iter(std::iter::empty::<JsValue>(), cx).into()));
    m.ret_u32(r);
}

fn c_value_with_null(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Id) = m.args();
    let r = new_value(m, c, JsValue::null());
    m.ret_u32(r);
}

fn c_value_with_undefined(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Id) = m.args();
    let r = undefined_value(m, c);
    m.ret_u32(r);
}

fn c_value_with_error(m: &mut Machine) {
    let (_cls, _sel, message, c): (Class, Sel, Id, Id) = m.args();
    let r = in_context(m, c, |m, cx, _| {
        let msg = convert::to_js(m, cx, c, message)?;
        let ctor = cx.intrinsics().constructors().error().constructor();
        Ok(ctor.construct(&[msg], None, cx)?.into())
    });
    m.ret_u32(r);
}

fn c_value_with_regexp(m: &mut Machine) {
    let (_cls, _sel, pattern, flags, c): (Class, Sel, Id, Id, Id) = m.args();
    let r = in_context(m, c, |m, cx, _| {
        let p = convert::to_js(m, cx, c, pattern)?.to_string(cx)?;
        let f = if flags == NIL { JsString::from("") } else { convert::to_js(m, cx, c, flags)?.to_string(cx)? };
        Ok(JsRegExp::new(p, f, cx)?.into())
    });
    m.ret_u32(r);
}

fn struct_in_context(m: &mut Machine, c: Id, k: Kind, words: Vec<u32>) -> Id {
    in_context(m, c, |_, cx, _| Ok(convert::struct_value(cx, &k, &words)))
}

fn c_value_with_point(m: &mut Machine) {
    let (_cls, _sel, x, y, c): (Class, Sel, u32, u32, Id) = m.args();
    let r = struct_in_context(m, c, Kind::Point, vec![x, y]);
    m.ret_u32(r);
}

fn c_value_with_size(m: &mut Machine) {
    let (_cls, _sel, w, h, c): (Class, Sel, u32, u32, Id) = m.args();
    let r = struct_in_context(m, c, Kind::Size, vec![w, h]);
    m.ret_u32(r);
}

fn c_value_with_rect(m: &mut Machine) {
    let (_cls, _sel, x, y, w, h, c): (Class, Sel, u32, u32, u32, u32, Id) = m.args();
    let r = struct_in_context(m, c, Kind::Rect, vec![x, y, w, h]);
    m.ret_u32(r);
}

fn c_value_with_range(m: &mut Machine) {
    let (_cls, _sel, loc, len, c): (Class, Sel, u32, u32, Id) = m.args();
    let r = struct_in_context(m, c, Kind::Range, vec![loc, len]);
    m.ret_u32(r);
}

fn value_context(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = value_data(m, this).context;
    m.ret_u32(r);
}

fn to_object(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |m, cx, _, vm, v| convert::to_objc(m, cx, vm, &v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn to_object_of_class(m: &mut Machine) {
    let (this, _sel, cls): (Id, Sel, Class) = m.args();
    let o = run(m, this, |m, cx, _, vm, v| convert::to_objc(m, cx, vm, &v)).unwrap_or(NIL);
    let r = if o != NIL && cls != NIL && m.objc.is_subclass(objc::isa(m, o), cls) { o } else { NIL };
    m.ret_u32(r);
}

fn to_bool(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = value_data(m, this).value.to_boolean();
    m.ret_bool(r);
}

fn to_double(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |_, cx, _, _, v| v.to_number(cx)).unwrap_or(f64::NAN);
    m.ret_f64(r);
}

fn to_int32(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |_, cx, _, _, v| v.to_i32(cx)).unwrap_or(0);
    m.ret_i32(r);
}

fn to_uint32(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |_, cx, _, _, v| v.to_u32(cx)).unwrap_or(0);
    m.ret_u32(r);
}

fn to_number(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |m, cx, _, vm, v| convert::to_ns_number(m, cx, vm, &v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn to_string(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |m, cx, _, vm, v| convert::to_ns_string(m, cx, vm, &v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn to_date(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |m, cx, _, vm, v| convert::to_ns_date(m, cx, vm, &v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn to_array(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |m, cx, _, vm, v| convert::to_container(m, cx, vm, &v, true)).flatten().unwrap_or(NIL);
    m.ret_u32(r);
}

fn to_dictionary(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = run(m, this, |m, cx, _, vm, v| convert::to_container(m, cx, vm, &v, false)).flatten().unwrap_or(NIL);
    m.ret_u32(r);
}

fn to_struct(m: &mut Machine, k: Kind) {
    let (dest, (this, _sel)): (u32, (Id, Sel)) = m.args_stret();
    let fallback = vec![f32::NAN.to_bits(); 4];
    let words = run(m, this, |_, cx, _, _, v| convert::struct_words(cx, &k, &v)).unwrap_or(fallback);
    let n = match k {
        Kind::Rect => 4,
        _ => 2,
    };
    m.ret_words(dest, &words[..n]);
}

fn to_point(m: &mut Machine) {
    to_struct(m, Kind::Point);
}

fn to_size(m: &mut Machine) {
    to_struct(m, Kind::Size);
}

fn to_rect(m: &mut Machine) {
    to_struct(m, Kind::Rect);
}

fn to_range(m: &mut Machine) {
    to_struct(m, Kind::Range);
}

fn check(m: &mut Machine, f: fn(&JsValue) -> bool) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = f(&value_data(m, this).value);
    m.ret_bool(r);
}

fn is_undefined(m: &mut Machine) {
    check(m, JsValue::is_undefined);
}

fn is_null(m: &mut Machine) {
    check(m, JsValue::is_null);
}

fn is_boolean(m: &mut Machine) {
    check(m, JsValue::is_boolean);
}

fn is_number(m: &mut Machine) {
    check(m, JsValue::is_number);
}

fn is_string(m: &mut Machine) {
    check(m, JsValue::is_string);
}

fn is_object(m: &mut Machine) {
    check(m, JsValue::is_object);
}

fn is_array(m: &mut Machine) {
    check(m, |v| v.as_object().is_some_and(|o| o.is_array()));
}

fn is_date(m: &mut Machine) {
    check(m, |v| v.as_object().is_some_and(|o| JsDate::from_object(o).is_ok()));
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = run(m, this, |m, cx, c, _, v| Ok(v.strict_equals(&convert::to_js(m, cx, c, other)?))).unwrap_or(false);
    m.ret_bool(r);
}

fn is_equal_coercing(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = run(m, this, |m, cx, c, _, v| {
        let o = convert::to_js(m, cx, c, other)?;
        v.equals(&o, cx)
    })
    .unwrap_or(false);
    m.ret_bool(r);
}

fn is_instance_of(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = run(m, this, |m, cx, c, _, v| {
        let o = convert::to_js(m, cx, c, other)?;
        v.instance_of(&o, cx)
    })
    .unwrap_or(false);
    m.ret_bool(r);
}

fn call_with_arguments(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    let r = run_value(m, this, |m, cx, c, _, v| {
        let args = arguments(m, cx, c, list)?;
        let f = v.as_callable().ok_or_else(|| type_error("Value is not a function"))?;
        f.call(&JsValue::undefined(), &args, cx)
    });
    m.ret_u32(r);
}

fn construct_with_arguments(m: &mut Machine) {
    let (this, _sel, list): (Id, Sel, Id) = m.args();
    let r = run_value(m, this, |m, cx, c, _, v| {
        let args = arguments(m, cx, c, list)?;
        let f = v.as_constructor().ok_or_else(|| type_error("Value is not a constructor"))?;
        Ok(f.construct(&args, None, cx)?.into())
    });
    m.ret_u32(r);
}

fn invoke_method(m: &mut Machine) {
    let (this, _sel, name, list): (Id, Sel, Id, Id) = m.args();
    let r = run_value(m, this, |m, cx, c, _, v| {
        let args = arguments(m, cx, c, list)?;
        let key = key_of(m, cx, c, name)?;
        let o = v.to_object(cx)?;
        let f = o.get(key, cx)?;
        let f = f.as_callable().ok_or_else(|| type_error("Property is not a function"))?;
        f.call(&o.into(), &args, cx)
    });
    m.ret_u32(r);
}

fn property(m: &mut Machine, this: Id, key: Id) -> Id {
    run_value(m, this, |m, cx, c, _, v| {
        let key = key_of(m, cx, c, key)?;
        v.to_object(cx)?.get(key, cx)
    })
}

fn set_property(m: &mut Machine, this: Id, key: Id, value: Id) {
    run(m, this, |m, cx, c, _, v| {
        let key = key_of(m, cx, c, key)?;
        let x = convert::to_js(m, cx, c, value)?;
        v.to_object(cx)?.set(key, x, false, cx)
    });
}

fn index_property(m: &mut Machine, this: Id, index: u32) -> Id {
    run_value(m, this, |_, cx, _, _, v| v.to_object(cx)?.get(index, cx))
}

fn set_index_property(m: &mut Machine, this: Id, index: u32, value: Id) {
    run(m, this, |m, cx, c, _, v| {
        let x = convert::to_js(m, cx, c, value)?;
        v.to_object(cx)?.set(index, x, false, cx)
    });
}

pub(super) fn get_in(m: &mut Machine, c: Id, target: JsValue, key: Id) -> Id {
    in_context(m, c, |m, cx, _| {
        let key = key_of(m, cx, c, key)?;
        target.to_object(cx)?.get(key, cx)
    })
}

fn assign(m: &mut Machine, cx: &mut Context, c: Id, target: &JsValue, key: Id, value: Id) -> JsResult<bool> {
    let k = key_of(m, cx, c, key)?;
    let x = convert::to_js(m, cx, c, value)?;
    target.to_object(cx)?.set(k, x, false, cx)
}

pub(super) fn set_in(m: &mut Machine, c: Id, target: JsValue, key: Id, value: Id) {
    let r = with_context(m, c, |m, cx| assign(m, cx, c, &target, key, value).map_err(|e| opaque(e, cx)));
    if let Err(e) = r {
        notify_exception(m, c, e);
    }
}

fn value_for_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = property(m, this, key);
    m.ret_u32(r);
}

fn set_value_for_property(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    set_property(m, this, key, value);
}

fn value_at_index(m: &mut Machine) {
    let (this, _sel, index): (Id, Sel, u32) = m.args();
    let r = index_property(m, this, index);
    m.ret_u32(r);
}

fn set_value_at_index(m: &mut Machine) {
    let (this, _sel, value, index): (Id, Sel, Id, u32) = m.args();
    set_index_property(m, this, index, value);
}

fn has_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = run(m, this, |m, cx, c, _, v| {
        let key = key_of(m, cx, c, key)?;
        v.to_object(cx)?.has_property(key, cx)
    })
    .unwrap_or(false);
    m.ret_bool(r);
}

fn delete_property(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = run(m, this, |m, cx, c, _, v| {
        let key = key_of(m, cx, c, key)?;
        let o = v.to_object(cx)?;
        let name: JsValue = match &key {
            PropertyKey::String(s) => s.clone().into(),
            PropertyKey::Index(i) => JsValue::from(i.get()),
            PropertyKey::Symbol(s) => s.clone().into(),
        };
        let desc = OrdinaryObject::get_own_property_descriptor(&JsValue::undefined(), &[o.clone().into(), name], cx)?;
        if let Some(d) = desc.as_object() {
            if !d.get(js_string!("configurable"), cx)?.to_boolean() {
                return Ok(false);
            }
        }
        o.delete_property_or_throw(key, cx)
    })
    .unwrap_or(false);
    m.ret_bool(r);
}

fn define_property(m: &mut Machine) {
    let (this, _sel, key, descriptor): (Id, Sel, Id, Id) = m.args();
    run(m, this, |m, cx, c, _, v| {
        let k = convert::to_js(m, cx, c, key)?;
        let d = convert::to_js(m, cx, c, descriptor)?;
        OrdinaryObject::define_property(&JsValue::undefined(), &[v, k, d], cx)
    });
}

fn object_for_keyed_subscript(m: &mut Machine) {
    let (this, _sel, key): (Id, Sel, Id) = m.args();
    let r = property(m, this, key);
    m.ret_u32(r);
}

fn set_object_for_keyed_subscript(m: &mut Machine) {
    let (this, _sel, value, key): (Id, Sel, Id, Id) = m.args();
    set_property(m, this, key, value);
}

fn object_at_indexed_subscript(m: &mut Machine) {
    let (this, _sel, index): (Id, Sel, u32) = m.args();
    let r = index_property(m, this, index);
    m.ret_u32(r);
}

fn set_object_at_indexed_subscript(m: &mut Machine) {
    let (this, _sel, value, index): (Id, Sel, Id, u32) = m.args();
    set_index_property(m, this, index, value);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let wrapped = run(m, this, |m, cx, _, vm, v| convert::wrapped(m, cx, vm, &v)).flatten();
    let r = match wrapped {
        Some(o) => objc::msg(m, o, "description", &[]),
        None => run(m, this, |m, cx, _, vm, v| convert::to_ns_string(m, cx, vm, &v)).unwrap_or(NIL),
    };
    m.ret_u32(r);
}

fn value_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.fw.jscore.values.remove(&this) {
        objc::release(m, d.context);
    }
    free_object(m, this);
}

pub const VALUE_CLASS: ClassTemplate = ClassTemplate {
    name: "JSValue",
    superclass: Some("NSObject"),
    class_methods: &[
        ("valueWithObject:inContext:", c_value_with_object),
        ("valueWithBool:inContext:", c_value_with_bool),
        ("valueWithDouble:inContext:", c_value_with_double),
        ("valueWithInt32:inContext:", c_value_with_int32),
        ("valueWithUInt32:inContext:", c_value_with_uint32),
        ("valueWithNewObjectInContext:", c_value_with_new_object),
        ("valueWithNewArrayInContext:", c_value_with_new_array),
        ("valueWithNullInContext:", c_value_with_null),
        ("valueWithUndefinedInContext:", c_value_with_undefined),
        ("valueWithNewErrorFromMessage:inContext:", c_value_with_error),
        ("valueWithNewRegularExpressionFromPattern:flags:inContext:", c_value_with_regexp),
        ("valueWithPoint:inContext:", c_value_with_point),
        ("valueWithSize:inContext:", c_value_with_size),
        ("valueWithRect:inContext:", c_value_with_rect),
        ("valueWithRange:inContext:", c_value_with_range),
    ],
    instance_methods: &[
        ("context", value_context),
        ("toObject", to_object),
        ("toObjectOfClass:", to_object_of_class),
        ("toBool", to_bool),
        ("toDouble", to_double),
        ("toInt32", to_int32),
        ("toUInt32", to_uint32),
        ("toNumber", to_number),
        ("toString", to_string),
        ("toDate", to_date),
        ("toArray", to_array),
        ("toDictionary", to_dictionary),
        ("toPoint", to_point),
        ("toSize", to_size),
        ("toRect", to_rect),
        ("toRange", to_range),
        ("isUndefined", is_undefined),
        ("isNull", is_null),
        ("isBoolean", is_boolean),
        ("isNumber", is_number),
        ("isString", is_string),
        ("isObject", is_object),
        ("isArray", is_array),
        ("isDate", is_date),
        ("isEqualToObject:", is_equal),
        ("isEqualWithTypeCoercionToObject:", is_equal_coercing),
        ("isInstanceOf:", is_instance_of),
        ("callWithArguments:", call_with_arguments),
        ("constructWithArguments:", construct_with_arguments),
        ("invokeMethod:withArguments:", invoke_method),
        ("valueForProperty:", value_for_property),
        ("setValue:forProperty:", set_value_for_property),
        ("valueAtIndex:", value_at_index),
        ("setValue:atIndex:", set_value_at_index),
        ("hasProperty:", has_property),
        ("deleteProperty:", delete_property),
        ("defineProperty:descriptor:", define_property),
        ("objectForKeyedSubscript:", object_for_keyed_subscript),
        ("setObject:forKeyedSubscript:", set_object_for_keyed_subscript),
        ("objectAtIndexedSubscript:", object_at_indexed_subscript),
        ("setObject:atIndexedSubscript:", set_object_at_indexed_subscript),
        ("description", description),
        ("dealloc", value_dealloc),
    ],
};

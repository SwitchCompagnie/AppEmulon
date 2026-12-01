use super::number::NumberData;
use crate::objc::{self, isa, msg, Id, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Observer {
    pub target: Id,
    pub observer: Id,
    pub key: String,
    pub options: u32,
    pub context: GuestPtr,
}

pub fn add(m: &mut Machine, target: Id, observer: Id, key: Id, options: u32, context: GuestPtr) {
    let key = super::string::to_rust(m, key);
    m.fw.foundation.observers.push(Observer {
        target,
        observer,
        key: key.clone(),
        options,
        context,
    });
    if options & 4 != 0 {
        deliver(m, target, observer, &key, options, context, true);
    }
}

pub fn remove(m: &mut Machine, target: Id, observer: Id, key: Id) {
    let key = super::string::to_rust(m, key);
    m.fw
        .foundation
        .observers
        .retain(|o| !(o.target == target && o.observer == observer && o.key == key));
}

fn path_value(m: &mut Machine, target: Id, path: &str) -> Id {
    let mut cur = target;
    for part in path.split('.') {
        if cur == NIL {
            return NIL;
        }
        cur = value_for_key_default(m, cur, part);
    }
    cur
}

fn deliver(m: &mut Machine, target: Id, observer: Id, path: &str, options: u32, context: GuestPtr, initial: bool) {
    let kind_key = super::string::get_or_constant(m, "kind");
    let kind = super::number::new_number_autoreleased(m, NumberData::Int(1));
    let mut pairs = vec![(kind_key, kind)];
    if options & 1 != 0 || initial {
        let v = path_value(m, target, path);
        if v != NIL {
            let nk = super::string::get_or_constant(m, "new");
            pairs.push((nk, v));
        }
    }
    let change = super::dictionary::new_dict(m, &pairs);
    let change = objc::autorelease(m, change);
    let key_obj = super::string::new_autoreleased(m, path);
    msg(
        m,
        observer,
        "observeValueForKeyPath:ofObject:change:context:",
        &[key_obj, target, change, context],
    );
}

fn send(m: &mut Machine, target: Id, key: &str) {
    let prefix = format!("{key}.");
    let suffix = format!(".{key}");
    let list: Vec<(Id, Id, String, u32, GuestPtr, bool)> = m
        .fw
        .foundation
        .observers
        .iter()
        .filter(|o| (o.target == target && (o.key == key || o.key.starts_with(&prefix))) || (o.target != target && o.key.ends_with(&suffix)))
        .map(|o| (o.target, o.observer, o.key.clone(), o.options, o.context, o.target == target))
        .collect();
    for (owner, observer, path, options, context, direct) in list {
        if !direct {
            let parent = &path[..path.len() - suffix.len()];
            if path_value(m, owner, parent) != target {
                continue;
            }
        }
        deliver(m, owner, observer, &path, options, context, false);
    }
}

pub fn notify(m: &mut Machine, target: Id, key: Id) {
    let k = super::string::to_rust(m, key);
    send(m, target, &k);
}

fn method_return_type(m: &mut Machine, cls: u32, sel: u32) -> Option<u8> {
    let meth = m.objc.find_method(cls, sel)?;
    let types = m.mem().read_u32(meth.handle + 4);
    let raw = if types == 0 {
        let name = objc::sel_name(m, sel);
        super::invocation::host_types(m, cls, &name).into_bytes()
    } else {
        m.mem().cstr(types).into_bytes()
    };
    raw.into_iter().find(|c| !b"rnNoORV".contains(c))
}

fn box_scalar(m: &mut Machine, t: u8, lo: u32, hi: u32) -> Id {
    let n = match t {
        b'c' => NumberData::Int(lo as i8 as i64),
        b'C' => NumberData::UInt(lo as u8 as u64),
        b'B' => NumberData::Bool(lo & 0xff != 0),
        b's' => NumberData::Int(lo as i16 as i64),
        b'S' => NumberData::UInt(lo as u16 as u64),
        b'i' | b'l' => NumberData::Int(lo as i32 as i64),
        b'I' | b'L' => NumberData::UInt(lo as u64),
        b'q' => NumberData::Int(((hi as u64) << 32 | lo as u64) as i64),
        b'Q' => NumberData::UInt((hi as u64) << 32 | lo as u64),
        b'f' => NumberData::Float(f32::from_bits(lo)),
        b'd' => NumberData::Double(f64::from_bits((hi as u64) << 32 | lo as u64)),
        _ => return lo,
    };
    super::number::new_number_autoreleased(m, n)
}

fn capitalized(key: &str) -> String {
    let mut c = key.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn find_ivar(m: &Machine, mut cls: u32, names: &[String]) -> Option<(u32, String)> {
    while cls != 0 {
        let info = m.objc.classes.get(&cls)?;
        for iv in &info.ivars {
            if names.contains(&iv.name) && iv.offset_ptr != 0 {
                return Some((m.mem().read_u32(iv.offset_ptr), iv.name.clone()));
            }
        }
        cls = info.superclass;
    }
    None
}

fn ivar_type(m: &Machine, mut cls: u32, name: &str) -> u8 {
    while cls != 0 {
        let Some(info) = m.objc.classes.get(&cls) else {
            return b'@';
        };
        if let Some(iv) = info.ivars.iter().find(|i| i.name == name) {
            let tp = m.mem().read_u32(iv.handle + 8);
            return if tp == 0 { b'@' } else { m.mem().read_u8(tp) };
        }
        cls = info.superclass;
    }
    b'@'
}

pub fn value_for_key_default(m: &mut Machine, this: Id, key: &str) -> Id {
    let cls = isa(m, this);
    for getter in [key.to_string(), format!("is{}", capitalized(key))] {
        let s = objc::sel(m, &getter);
        if m.objc.lookup_imp(cls, s).is_some() {
            let t = method_return_type(m, cls, s).unwrap_or(b'@');
            let (lo, hi) = objc::msg_send(m, this, s, &[]);
            return if t == b'@' || t == b'#' { lo } else { box_scalar(m, t, lo, hi) };
        }
    }
    let names = vec![format!("_{key}"), key.to_string()];
    if let Some((off, name)) = find_ivar(m, cls, &names) {
        let t = ivar_type(m, cls, &name);
        let lo = m.mem().read_u32(this + off);
        let hi = if matches!(t, b'q' | b'Q' | b'd') { m.mem().read_u32(this + off + 4) } else { 0 };
        let lo = match t {
            b'c' | b'C' | b'B' => m.mem().read_u8(this + off) as u32,
            b's' | b'S' => m.mem().read_u16(this + off) as u32,
            _ => lo,
        };
        return if t == b'@' { lo } else { box_scalar(m, t, lo, hi) };
    }
    let k = super::string::new_autoreleased(m, key);
    msg(m, this, "valueForUndefinedKey:", &[k])
}

pub fn value_for_key(m: &mut Machine, this: Id, key: Id) -> Id {
    let k = super::string::to_rust(m, key);
    value_for_key_default(m, this, &k)
}

fn unbox_words(m: &mut Machine, t: u8, value: Id) -> Vec<u32> {
    let n = super::number::number_of(m, value).unwrap_or(NumberData::Int(0));
    match t {
        b'f' => vec![(n.as_f64() as f32).to_bits()],
        b'd' => {
            let b = n.as_f64().to_bits();
            vec![b as u32, (b >> 32) as u32]
        }
        b'q' | b'Q' => {
            let v = n.as_i64() as u64;
            vec![v as u32, (v >> 32) as u32]
        }
        _ => vec![n.as_i64() as u32],
    }
}

pub fn set_value_for_key(m: &mut Machine, this: Id, value: Id, key: Id) {
    let k = super::string::to_rust(m, key);
    let cls = isa(m, this);
    let setter = format!("set{}:", capitalized(&k));
    let s = objc::sel(m, &setter);
    if let Some(meth) = m.objc.find_method(cls, s) {
        let types = m.mem().read_u32(meth.handle + 4);
        let arg_type = if types == 0 {
            b'@'
        } else {
            let t = m.mem().cstr(types);
            let mut parts = t
                .split(|c: char| c.is_ascii_digit())
                .filter(|p| !p.is_empty());
            parts.nth(3).and_then(|p| p.bytes().next()).unwrap_or(b'@')
        };
        let words = if arg_type == b'@' { vec![value] } else { unbox_words(m, arg_type, value) };
        objc::msg_send(m, this, s, &words);
        send(m, this, &k);
        return;
    }
    let names = vec![format!("_{k}"), k.clone()];
    if let Some((off, name)) = find_ivar(m, cls, &names) {
        let t = ivar_type(m, cls, &name);
        if t == b'@' {
            let old = m.mem().read_u32(this + off);
            let new = objc::retain(m, value);
            m.mem_mut().write_u32(this + off, new);
            objc::release(m, old);
        } else {
            let words = unbox_words(m, t, value);
            for (i, w) in words.iter().enumerate() {
                m.mem_mut().write_u32(this + off + i as u32 * 4, *w);
            }
        }
        send(m, this, &k);
        return;
    }
    msg(m, this, "setValue:forUndefinedKey:", &[value, key]);
}

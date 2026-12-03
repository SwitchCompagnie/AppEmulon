use crate::foundation::string::to_rust;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn uuid_create_from_string(m: &mut Machine) {
    let (_alloc, s): (GuestPtr, Id) = m.args();
    if s == NIL {
        m.ret_u32(NIL);
        return;
    }
    let mut text: String = to_rust(m, s).chars().take(100).filter(|c| c.is_ascii_hexdigit()).take(32).collect();
    while text.len() < 32 {
        text.push('0');
    }
    let mut b = [0u8; 16];
    for (i, v) in b.iter_mut().enumerate() {
        *v = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap_or(0);
    }
    let cls = objc::class_named(m, "__NSCFUUID");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, super::cf::UuidData(b));
    m.ret_u32(o);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFUUIDCreateFromString", uuid_create_from_string),
    ("_CFUUIDGetUUIDBytes", uuid_get_bytes),
    ("_CFUUIDCreateFromUUIDBytes", uuid_create_from_uuid_bytes),
    ("_CFUUIDCreateWithBytes", uuid_create_with_bytes),
    ("_CFUUIDGetConstantUUIDWithBytes", uuid_constant_with_bytes),
];

fn uuid_get_bytes(m: &mut Machine) {
    let (dest, u): (GuestPtr, Id) = m.args();
    match m.objc.host::<super::cf::UuidData>(u).map(|d| d.0) {
        Some(b) => m.mem_mut().write_bytes(dest, &b),
        None if objc::is_kind_of(m, u, "NSUUID") => {
            msg(m, u, "getUUIDBytes:", &[dest]);
        }
        None => m.crash(&format!("CFUUIDGetUUIDBytes on non-UUID {u:#x}")),
    }
}

fn uuid_arg_bytes(m: &Machine) -> [u8; 16] {
    let sp = m.cpu.sp();
    let words = [m.cpu.reg(1), m.cpu.reg(2), m.cpu.reg(3), m.mem().read_u32(sp)];
    let mut b = [0u8; 16];
    for (i, w) in words.iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    b
}

fn uuid_byte_args(m: &Machine) -> [u8; 16] {
    let sp = m.cpu.sp();
    let mut b = [0u8; 16];
    for (i, v) in b.iter_mut().enumerate() {
        *v = if i < 3 { m.cpu.reg(i + 1) } else { m.mem().read_u32(sp + (i as u32 - 3) * 4) } as u8;
    }
    b
}

fn new_uuid(m: &mut Machine, b: [u8; 16]) -> Id {
    let cls = objc::class_named(m, "__NSCFUUID");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, super::cf::UuidData(b));
    o
}

fn uuid_create_from_uuid_bytes(m: &mut Machine) {
    let b = uuid_arg_bytes(m);
    let r = new_uuid(m, b);
    m.ret_u32(r);
}

fn uuid_create_with_bytes(m: &mut Machine) {
    let b = uuid_byte_args(m);
    let r = new_uuid(m, b);
    m.ret_u32(r);
}

fn uuid_constant_with_bytes(m: &mut Machine) {
    let b = uuid_byte_args(m);
    if let Some(o) = m.fw.cf5.constant_uuids.get(&b) {
        let o = *o;
        m.ret_u32(o);
        return;
    }
    let o = new_uuid(m, b);
    m.objc.refcounts.remove(&o);
    m.fw.cf5.constant_uuids.insert(b, o);
    m.ret_u32(o);
}

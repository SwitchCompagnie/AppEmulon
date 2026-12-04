use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfstring::null_allocator_value;

fn data_create(m: &mut Machine) {
    let (_alloc, bytes, n): (GuestPtr, GuestPtr, i32) = m.args();
    let v = if bytes == 0 { Vec::new() } else { m.mem().bytes(bytes, n.max(0) as u32).to_vec() };
    let r = crate::foundation::data::new_data(m, &v);
    m.ret_u32(r);
}

fn data_get_byte_ptr(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "bytes", &[]);
    m.ret_u32(r);
}

fn data_get_length(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "length", &[]);
    m.ret_u32(r);
}

fn data_get_bytes(m: &mut Machine) {
    let (d, loc, len, out): (Id, u32, u32, GuestPtr) = m.args();
    let bytes = crate::foundation::data::bytes_of(m, d);
    let s = (loc as usize).min(bytes.len());
    let e = (s + len as usize).min(bytes.len());
    m.mem_mut().write_bytes(out, &bytes[s..e]);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFDataDeleteBytes", data_delete_bytes),
    ("_CFDataCreate", data_create),
    ("_CFDataGetBytePtr", data_get_byte_ptr),
    ("_CFDataGetLength", data_get_length),
    ("_CFDataGetBytes", data_get_bytes),
    ("_CFDataCreateMutable", data_create_mutable),
    ("_CFDataAppendBytes", data_append_bytes),
    ("_CFDataCreateWithBytesNoCopy", data_create_no_copy),
    ("_CFDataGetMutableBytePtr", data_get_mutable_byte_ptr),
    ("_CFDataSetLength", data_set_length),
];

fn data_create_mutable(m: &mut Machine) {
    let (_alloc, cap): (GuestPtr, u32) = m.args();
    let cls = objc::class_named(m, "NSMutableData");
    let o = msg(m, cls, "alloc", &[]);
    let r = msg(m, o, "initWithCapacity:", &[cap]);
    m.ret_u32(r);
}

fn data_delete_bytes(m: &mut Machine) {
    let (d, loc, len): (Id, u32, u32) = m.args();
    msg(m, d, "replaceBytesInRange:withBytes:length:", &[loc, len, 0, 0]);
}

fn data_append_bytes(m: &mut Machine) {
    let (d, bytes, n): (Id, GuestPtr, u32) = m.args();
    msg(m, d, "appendBytes:length:", &[bytes, n]);
}

fn data_create_no_copy(m: &mut Machine) {
    let (_alloc, p, n, dealloc): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let bytes = if p == 0 || n <= 0 { Vec::new() } else { m.mem().bytes(p, n as u32).to_vec() };
    let r = crate::foundation::data::new_data(m, &bytes);
    let null = null_allocator_value(m);
    if dealloc != null && p != 0 && !crate::frameworks::cfattributed::custom_deallocate(m, dealloc, p) && m.heap.is_live(p) {
        m.heap.free(p);
    }
    m.ret_u32(r);
}

fn data_get_mutable_byte_ptr(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = msg(m, d, "mutableBytes", &[]);
    m.ret_u32(r);
}

fn data_set_length(m: &mut Machine) {
    let (d, n): (Id, u32) = m.args();
    msg(m, d, "setLength:", &[n]);
}

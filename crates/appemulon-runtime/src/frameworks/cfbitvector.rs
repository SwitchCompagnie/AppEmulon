use crate::objc;
use crate::objc::alloc_object;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BitVector(pub Vec<bool>);

fn bit_vector_create(m: &mut Machine) {
    let (_alloc, bytes, n): (GuestPtr, GuestPtr, i32) = m.args();
    let n = n.max(0) as u32;
    let bits: Vec<bool> = (0..n).map(|i| bytes != 0 && m.mem().read_u8(bytes + i / 8) & (0x80 >> (i % 8)) != 0).collect();
    let cls = objc::class_named(m, "__CFBitVector");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, BitVector(bits));
    m.ret_u32(o);
}

fn bit_vector_create_mutable_copy(m: &mut Machine) {
    let (_alloc, cap, src): (GuestPtr, i32, Id) = m.args();
    let mut bits = m.objc.host::<BitVector>(src).map(|b| b.0.clone()).unwrap_or_default();
    if cap > 0 && (cap as usize) > bits.len() {
        bits.reserve(cap as usize - bits.len());
    }
    let cls = objc::class_named(m, "__CFBitVector");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, BitVector(bits));
    m.ret_u32(o);
}

fn bit_vector_get(m: &mut Machine) {
    let (bv, i): (Id, u32) = m.args();
    let r = m.objc.host::<BitVector>(bv).and_then(|b| b.0.get(i as usize).copied()).unwrap_or(false);
    m.ret_u32(r as u32);
}

fn bit_vector_set(m: &mut Machine) {
    let (bv, i, v): (Id, u32, u32) = m.args();
    if let Some(b) = m.objc.host_mut::<BitVector>(bv) {
        if (i as usize) < b.0.len() {
            b.0[i as usize] = v != 0;
        }
    }
}

fn bit_vector_count(m: &mut Machine) {
    let (bv,): (Id,) = m.args();
    let r = m.objc.host::<BitVector>(bv).map(|b| b.0.len()).unwrap_or(0) as u32;
    m.ret_u32(r);
}

fn bit_vector_set_count(m: &mut Machine) {
    let (bv, n): (Id, i32) = m.args();
    if let Some(b) = m.objc.host_mut::<BitVector>(bv) {
        b.0.resize(n.max(0) as usize, false);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFBitVectorCreate", bit_vector_create),
    ("_CFBitVectorCreateMutableCopy", bit_vector_create_mutable_copy),
    ("_CFBitVectorGetBitAtIndex", bit_vector_get),
    ("_CFBitVectorSetBitAtIndex", bit_vector_set),
    ("_CFBitVectorGetCount", bit_vector_count),
    ("_CFBitVectorSetCount", bit_vector_set_count),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "__CFBitVector", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];

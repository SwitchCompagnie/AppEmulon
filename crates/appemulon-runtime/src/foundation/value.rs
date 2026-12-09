use crate::objc::{alloc_object, autorelease, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ValueData {
    pub bytes: Vec<u8>,
    pub objc_type: String,
}

fn make(m: &mut Machine, cls: Class, bytes: Vec<u8>, ty: &str) -> Id {
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ValueData { bytes, objc_type: ty.to_string() });
    autorelease(m, o)
}

fn words_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn value_with_cgpoint(m: &mut Machine) {
    let (cls, _sel, x, y): (Class, Sel, u32, u32) = m.args();
    let r = make(m, cls, words_bytes(&[x, y]), "{CGPoint=ff}");
    m.ret_u32(r);
}

fn value_with_cgsize(m: &mut Machine) {
    let (cls, _sel, w, h): (Class, Sel, u32, u32) = m.args();
    let r = make(m, cls, words_bytes(&[w, h]), "{CGSize=ff}");
    m.ret_u32(r);
}

fn value_with_cgrect(m: &mut Machine) {
    let (cls, _sel, a, b, c, d): (Class, Sel, u32, u32, u32, u32) = m.args();
    let r = make(m, cls, words_bytes(&[a, b, c, d]), "{CGRect={CGPoint=ff}{CGSize=ff}}");
    m.ret_u32(r);
}

fn value_with_edge_insets(m: &mut Machine) {
    let (cls, _sel, a, b, c, d): (Class, Sel, u32, u32, u32, u32) = m.args();
    let r = make(m, cls, words_bytes(&[a, b, c, d]), "{UIEdgeInsets=ffff}");
    m.ret_u32(r);
}

fn value_with_offset(m: &mut Machine) {
    let (cls, _sel, h, v): (Class, Sel, u32, u32) = m.args();
    let r = make(m, cls, words_bytes(&[h, v]), "{UIOffset=ff}");
    m.ret_u32(r);
}

pub(crate) fn struct_arg_words(m: &Machine, n: usize) -> Vec<u32> {
    let sp = m.cpu.sp();
    (0..n).map(|i| if i < 2 { m.cpu.reg(2 + i) } else { m.mem().read_u32(sp + (i as u32 - 2) * 4) }).collect()
}

fn value_with_transform3d(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let w = struct_arg_words(m, 16);
    let r = make(m, cls, words_bytes(&w), "{CATransform3D=ffffffffffffffff}");
    m.ret_u32(r);
}

fn value_with_affine(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let w = struct_arg_words(m, 6);
    let r = make(m, cls, words_bytes(&w), "{CGAffineTransform=ffffff}");
    m.ret_u32(r);
}

fn value_with_range(m: &mut Machine) {
    let (cls, _sel, a, b): (Class, Sel, u32, u32) = m.args();
    let r = make(m, cls, words_bytes(&[a, b]), "{_NSRange=II}");
    m.ret_u32(r);
}

fn value_with_pointer(m: &mut Machine) {
    let (cls, _sel, p): (Class, Sel, u32) = m.args();
    let r = make(m, cls, words_bytes(&[p]), "^v");
    m.ret_u32(r);
}

fn value_with_nonretained(m: &mut Machine) {
    let (cls, _sel, p): (Class, Sel, u32) = m.args();
    let r = make(m, cls, words_bytes(&[p]), "@");
    m.ret_u32(r);
}

pub fn parse_type(t: &[u8], i: &mut usize) -> (u32, u32) {
    while *i < t.len() && matches!(t[*i], b'r' | b'n' | b'N' | b'o' | b'O' | b'R' | b'V') {
        *i += 1;
    }
    if *i >= t.len() {
        return (0, 1);
    }
    let c = t[*i];
    *i += 1;
    let r = match c {
        b'c' | b'C' | b'B' => (1, 1),
        b's' | b'S' => (2, 2),
        b'i' | b'I' | b'l' | b'L' | b'f' | b'@' | b'#' | b':' | b'*' => (4, 4),
        b'q' | b'Q' | b'd' => (8, 4),
        b'v' => (0, 1),
        b'^' => {
            parse_type(t, i);
            (4, 4)
        }
        b'{' | b'(' => {
            let close = if c == b'{' { b'}' } else { b')' };
            while *i < t.len() && t[*i] != b'=' && t[*i] != close {
                *i += 1;
            }
            if *i < t.len() && t[*i] == b'=' {
                *i += 1;
            }
            let mut size = 0u32;
            let mut align = 1u32;
            while *i < t.len() && t[*i] != close {
                let (fs, fa) = parse_type(t, i);
                align = align.max(fa);
                if c == b'{' {
                    size = size.div_ceil(fa) * fa + fs;
                } else {
                    size = size.max(fs);
                }
            }
            *i += 1;
            (size.div_ceil(align) * align, align)
        }
        b'[' => {
            let mut n = 0u32;
            while *i < t.len() && t[*i].is_ascii_digit() {
                n = n * 10 + (t[*i] - b'0') as u32;
                *i += 1;
            }
            let (es, ea) = parse_type(t, i);
            *i += 1;
            (es * n, ea)
        }
        _ => (4, 4),
    };
    while *i < t.len() && t[*i].is_ascii_digit() {
        *i += 1;
    }
    r
}

fn type_size(ty: &[u8]) -> u32 {
    let mut i = 0;
    parse_type(ty, &mut i).0
}

fn value_with_bytes_objc_type(m: &mut Machine) {
    let (cls, _sel, p, ty): (Class, Sel, GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr(ty);
    let size = type_size(t.as_bytes()).max(4);
    let bytes = m.mem().bytes(p, size).to_vec();
    let r = make(m, cls, bytes, &t);
    m.ret_u32(r);
}

fn init_with_bytes_objc_type(m: &mut Machine) {
    let (this, _sel, p, ty): (Id, Sel, GuestPtr, GuestPtr) = m.args();
    let t = m.mem().cstr(ty);
    let size = type_size(t.as_bytes()).max(4);
    let bytes = m.mem().bytes(p, size).to_vec();
    m.objc.set_host(this, ValueData { bytes, objc_type: t });
    m.ret_u32(this);
}

fn get_value(m: &mut Machine) {
    let (this, _sel, dest): (Id, Sel, GuestPtr) = m.args();
    let b = m.objc.host::<ValueData>(this).map(|d| d.bytes.clone()).unwrap_or_default();
    m.mem_mut().write_bytes(dest, &b);
}

fn word(m: &Machine, this: Id, i: usize) -> u32 {
    m.objc
        .host::<ValueData>(this)
        .and_then(|d| d.bytes.get(i * 4..i * 4 + 4))
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .unwrap_or(0)
}

fn stret_words(m: &mut Machine, n: usize) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    for i in 0..n {
        let w = word(m, this, i);
        m.mem_mut().write_u32(dest + i as u32 * 4, w);
    }
}

fn cgpoint_value(m: &mut Machine) {
    stret_words(m, 2)
}

fn cgrect_value(m: &mut Machine) {
    stret_words(m, 4)
}

fn transform3d_value(m: &mut Machine) {
    stret_words(m, 16)
}

fn affine_value(m: &mut Machine) {
    stret_words(m, 6)
}

fn pointer_value(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = word(m, this, 0);
    m.ret_u32(r);
}

fn objc_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = m.objc.host::<ValueData>(this).map(|d| d.objc_type.clone()).unwrap_or_default();
    let p = m.alloc_static_cstr(&t);
    m.ret_u32(p);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let a = m.objc.host::<ValueData>(this).map(|d| (d.bytes.clone(), d.objc_type.clone()));
    let b = if other == NIL { None } else { m.objc.host::<ValueData>(other).map(|d| (d.bytes.clone(), d.objc_type.clone())) };
    m.ret_bool(a.is_some() && a == b);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ValueData>(this).map(|d| d.bytes.iter().fold(0x811c_9dc5u32, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))).unwrap_or(this);
    m.ret_u32(r);
}

fn null(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.null_object == 0 {
        let o = alloc_object(m, cls);
        m.objc.refcounts.remove(&o);
        m.fw.foundation.null_object = o;
    }
    let r = m.fw.foundation.null_object;
    m.ret_u32(r);
}

fn null_init_with_coder(m: &mut Machine) {
    let (this, _sel, _coder): (Id, Sel, Id) = m.args();
    let single = m.fw.foundation.null_object;
    if single == 0 {
        m.objc.refcounts.remove(&this);
        m.fw.foundation.null_object = this;
        m.ret_u32(this);
        return;
    }
    if this != single {
        free_object(m, this);
    }
    m.ret_u32(single);
}

fn null_encode_with_coder(m: &mut Machine) {
    let (_this, _sel, _coder): (Id, Sel, Id) = m.args();
}

fn null_description(m: &mut Machine) {
    let r = super::string::get_or_constant(m, "<null>");
    m.ret_u32(r);
}

fn null_retain(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.ret_u32(this);
}

fn null_release(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSNull",
        superclass: Some("NSObject"),
        class_methods: &[("null", null)],
        instance_methods: &[
            ("description", null_description),
            ("retain", null_retain),
            ("release", null_release),
            ("autorelease", null_retain),
            ("copyWithZone:", null_retain),
            ("initWithCoder:", null_init_with_coder),
            ("encodeWithCoder:", null_encode_with_coder),
        ],
    },
];

pub const VALUE_CLASS_METHODS: &[(&str, crate::HostFn)] = &[
    ("valueWithCGPoint:", value_with_cgpoint),
    ("valueWithCGSize:", value_with_cgsize),
    ("valueWithCGRect:", value_with_cgrect),
    ("valueWithUIEdgeInsets:", value_with_edge_insets),
    ("valueWithUIOffset:", value_with_offset),
    ("valueWithCATransform3D:", value_with_transform3d),
    ("valueWithCGAffineTransform:", value_with_affine),
    ("valueWithRange:", value_with_range),
    ("valueWithPointer:", value_with_pointer),
    ("valueWithNonretainedObject:", value_with_nonretained),
    ("valueWithBytes:objCType:", value_with_bytes_objc_type),
    ("value:withObjCType:", value_with_bytes_objc_type),
];

pub const VALUE_INSTANCE_METHODS: &[(&str, crate::HostFn)] = &[
    ("initWithBytes:objCType:", init_with_bytes_objc_type),
    ("getValue:", get_value),
    ("CGPointValue", cgpoint_value),
    ("CGSizeValue", cgpoint_value),
    ("CGRectValue", cgrect_value),
    ("UIEdgeInsetsValue", cgrect_value),
    ("UIOffsetValue", cgpoint_value),
    ("CATransform3DValue", transform3d_value),
    ("CGAffineTransformValue", affine_value),
    ("rangeValue", cgpoint_value),
    ("pointerValue", pointer_value),
    ("nonretainedObjectValue", pointer_value),
    ("objCType", objc_type),
    ("CMTimeValue", cmtime_value),
    ("CMTimeRangeValue", cmtime_range_value),
    ("isEqual:", is_equal),
    ("isEqualToValue:", is_equal),
    ("hash", hash),
    ("copyWithZone:", copy_with_zone),
];

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _zone): (crate::objc::Id, crate::objc::Sel, GuestPtr) = m.args();
    let r = crate::objc::retain(m, this);
    m.ret_u32(r);
}

pub fn new_value_bytes(m: &mut Machine, bytes: Vec<u8>, ty: &str) -> Id {
    let cls = crate::objc::class_named(m, "NSValue");
    make(m, cls, bytes, ty)
}

fn struct_value(m: &mut Machine, len: usize) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let mut b = m.objc.host::<ValueData>(this).map(|d| d.bytes.clone()).unwrap_or_default();
    b.resize(len, 0);
    m.mem_mut().write_bytes(dest, &b);
}

fn cmtime_value(m: &mut Machine) {
    struct_value(m, 24);
}

fn cmtime_range_value(m: &mut Machine) {
    struct_value(m, 48);
}

pub fn new_value(m: &mut Machine, floats: &[f32], ty: &str) -> Id {
    let cls = crate::objc::class_named(m, "NSValue");
    let bytes = floats.iter().flat_map(|f| f.to_le_bytes()).collect();
    make(m, cls, bytes, ty)
}

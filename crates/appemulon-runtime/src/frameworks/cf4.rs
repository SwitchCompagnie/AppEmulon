use crate::foundation::string::{get_or_constant, to_rust};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, msg, ClassTemplate, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn array_sort_values(m: &mut Machine) {
    let (arr, loc, len, cmp, ctx): (Id, u32, u32, GuestPtr, GuestPtr) = m.args();
    let items = crate::foundation::array::items_of(m, arr);
    let end = loc as usize + len as usize;
    if end > items.len() {
        objc::raise_exception(m, "NSRangeException", &format!("CFArraySortValues: range {{{loc}, {len}}} beyond bounds {}", items.len()));
    }
    let mut part: Vec<Id> = items[loc as usize..end].to_vec();
    let mut width = 1;
    let n = part.len();
    let mut buf = part.clone();
    while width < n {
        let mut i = 0;
        while i < n {
            let mid = (i + width).min(n);
            let hi = (i + 2 * width).min(n);
            let (mut a, mut b, mut k) = (i, mid, i);
            while a < mid && b < hi {
                let r = m.call_guest(cmp, &[part[a], part[b], ctx]).0 as i32;
                if r <= 0 {
                    buf[k] = part[a];
                    a += 1;
                } else {
                    buf[k] = part[b];
                    b += 1;
                }
                k += 1;
            }
            while a < mid {
                buf[k] = part[a];
                a += 1;
                k += 1;
            }
            while b < hi {
                buf[k] = part[b];
                b += 1;
                k += 1;
            }
            i += 2 * width;
        }
        std::mem::swap(&mut part, &mut buf);
        width *= 2;
    }
    for (i, o) in part.into_iter().enumerate() {
        objc::retain(m, o);
        msg(m, arr, "replaceObjectAtIndex:withObject:", &[loc + i as u32, o]);
        objc::release(m, o);
    }
}

fn data_create_mutable(m: &mut Machine) {
    let (_alloc, cap): (GuestPtr, u32) = m.args();
    let cls = objc::class_named(m, "NSMutableData");
    let o = msg(m, cls, "alloc", &[]);
    let r = msg(m, o, "initWithCapacity:", &[cap]);
    m.ret_u32(r);
}

fn data_append_bytes(m: &mut Machine) {
    let (d, bytes, n): (Id, GuestPtr, u32) = m.args();
    msg(m, d, "appendBytes:length:", &[bytes, n]);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct HostData {
    name: String,
    addresses: Id,
    resolved: bool,
}

pub fn host_name(m: &Machine, h: Id) -> Option<String> {
    m.objc.host::<HostData>(h).map(|d| d.name.clone())
}

fn host_create_with_name(m: &mut Machine) {
    let (_alloc, name): (GuestPtr, Id) = m.args();
    let n = to_rust(m, name);
    let cls = objc::class_named(m, "CFHost");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HostData { name: n, addresses: NIL, resolved: false });
    m.ret_u32(o);
}

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        out[i] = p.parse().ok()?;
    }
    Some(out)
}

fn host_start_resolution(m: &mut Machine) {
    let (h, kind, err): (Id, u32, GuestPtr) = m.args();
    let Some(name) = m.objc.host::<HostData>(h).map(|d| d.name.clone()) else {
        m.ret_bool(false);
        return;
    };
    if kind != 0 {
        m.crash(&format!("CFHostStartInfoResolution with info type {kind} (only kCFHostAddresses is implemented)"));
    }
    let addr = if name == "localhost" { Some([127, 0, 0, 1]) } else { parse_ipv4(&name) };
    match addr {
        Some(a) => {
            let mut sa = vec![16u8, 2, 0, 0];
            sa.extend_from_slice(&a);
            sa.extend_from_slice(&[0; 8]);
            let d = crate::foundation::data::new_data_autoreleased(m, &sa);
            let arr = crate::foundation::array::new_array_autoreleased(m, &[d]);
            let arr = objc::retain(m, arr);
            let old = m.objc.host_mut::<HostData>(h).map(|x| {
                x.resolved = true;
                std::mem::replace(&mut x.addresses, arr)
            });
            if let Some(o) = old {
                objc::release(m, o);
            }
            m.ret_bool(true);
        }
        None => {
            if err != 0 {
                m.mem_mut().write_u32(err, 12);
                m.mem_mut().write_u32(err + 4, 8);
            }
            m.ret_bool(false);
        }
    }
}

fn host_get_addressing(m: &mut Machine) {
    let (h, resolved): (Id, GuestPtr) = m.args();
    let (addrs, ok) = m.objc.host::<HostData>(h).map(|d| (d.addresses, d.resolved)).unwrap_or((NIL, false));
    if resolved != 0 {
        m.mem_mut().write_u8(resolved, ok as u8);
    }
    m.ret_u32(if ok { addrs } else { NIL });
}

fn host_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, crate::objc::Sel) = m.args();
    if let Some(a) = m.objc.host::<HostData>(this).map(|d| d.addresses) {
        objc::release(m, a);
    }
    objc::free_object(m, this);
}

fn url_create_with_string(m: &mut Machine) {
    let (_alloc, s, base): (GuestPtr, Id, Id) = m.args();
    let cls = objc::class_named(m, "NSURL");
    let u = if base == NIL { msg(m, cls, "URLWithString:", &[s]) } else { msg(m, cls, "URLWithString:relativeToURL:", &[s, base]) };
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn url_create_with_bytes(m: &mut Machine) {
    let (_alloc, bytes, len, enc, base): (GuestPtr, GuestPtr, u32, u32, Id) = m.args();
    let raw = m.mem().bytes(bytes, len).to_vec();
    let text = match enc {
        0x0600 | 0x0201 | 0x0500 | 0x08000100 => String::from_utf8_lossy(&raw).into_owned(),
        _ => m.crash(&format!("CFURLCreateWithBytes with string encoding {enc:#x} is not implemented")),
    };
    let s = crate::foundation::string::new_autoreleased(m, &text);
    let cls = objc::class_named(m, "NSURL");
    let u = if base == NIL { msg(m, cls, "URLWithString:", &[s]) } else { msg(m, cls, "URLWithString:relativeToURL:", &[s, base]) };
    let r = objc::retain(m, u);
    m.ret_u32(r);
}

fn make_constant_string(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let s = m.mem().cstr(p);
    let r = get_or_constant(m, &s);
    m.ret_u32(r);
}

fn bundle_copy_localizations(m: &mut Machine) {
    let (bundle,): (Id,) = m.args();
    let a = msg(m, bundle, "localizations", &[]);
    let r = objc::retain(m, a);
    m.ret_u32(r);
}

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

fn string_cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = get_or_constant(m, s);
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, o);
    p
}

fn fs_size(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileSystemSize")
}

fn fs_free(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileSystemFreeSize")
}

fn locale_currency_symbol(m: &mut Machine) -> GuestPtr {
    string_cell(m, "locale:currencySymbol")
}

fn foundation_version(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().write_f64(p, 890.1);
    p
}

fn transform3d_identity(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(64);
    for i in 0..16u32 {
        m.mem_mut().write_f32(p + i * 4, if i % 5 == 0 { 1.0 } else { 0.0 });
    }
    p
}

type Mat4 = [f32; 16];

fn read_t3d_args(m: &Machine, extra: usize) -> (GuestPtr, Mat4, Vec<f32>) {
    let dest = m.cpu.reg(0);
    let mut c = crate::abi::ArgCursor::new(m, 1);
    let mut t = [0f32; 16];
    for v in t.iter_mut() {
        *v = f32::from_bits(c.word(m));
    }
    let rest = (0..extra).map(|_| f32::from_bits(c.word(m))).collect();
    (dest, t, rest)
}

fn write_t3d(m: &mut Machine, dest: GuestPtr, t: &Mat4) {
    for (i, v) in t.iter().enumerate() {
        m.mem_mut().write_f32(dest + i as u32 * 4, *v);
    }
}

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            r[i * 4 + j] = (0..4).map(|k| a[i * 4 + k] * b[k * 4 + j]).sum();
        }
    }
    r
}

fn rotation(angle: f32, x: f32, y: f32, z: f32) -> Option<Mat4> {
    let len = (x * x + y * y + z * z).sqrt();
    if len == 0.0 {
        return None;
    }
    let (x, y, z) = (x / len, y / len, z / len);
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    Some([
        c + x * x * t, x * y * t + z * s, x * z * t - y * s, 0.0,
        x * y * t - z * s, c + y * y * t, y * z * t + x * s, 0.0,
        x * z * t + y * s, y * z * t - x * s, c + z * z * t, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ])
}

const IDENTITY4: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

fn t3d_make_scale(m: &mut Machine) {
    let (dest, (sx, sy, sz)): (GuestPtr, (f32, f32, f32)) = m.args_stret();
    let mut t = IDENTITY4;
    t[0] = sx;
    t[5] = sy;
    t[10] = sz;
    write_t3d(m, dest, &t);
}

fn t3d_make_translation(m: &mut Machine) {
    let (dest, (tx, ty, tz)): (GuestPtr, (f32, f32, f32)) = m.args_stret();
    let mut t = IDENTITY4;
    t[12] = tx;
    t[13] = ty;
    t[14] = tz;
    write_t3d(m, dest, &t);
}

fn t3d_make_rotation(m: &mut Machine) {
    let (dest, (a, x, y, z)): (GuestPtr, (f32, f32, f32, f32)) = m.args_stret();
    let t = rotation(a, x, y, z).unwrap_or(IDENTITY4);
    write_t3d(m, dest, &t);
}

fn t3d_rotate(m: &mut Machine) {
    let (dest, t, a) = read_t3d_args(m, 4);
    let r = match rotation(a[0], a[1], a[2], a[3]) {
        Some(rot) => mat_mul(&rot, &t),
        None => t,
    };
    write_t3d(m, dest, &r);
}

fn t3d_scale(m: &mut Machine) {
    let (dest, mut t, a) = read_t3d_args(m, 3);
    for row in 0..3 {
        for col in 0..4 {
            t[row * 4 + col] *= a[row];
        }
    }
    write_t3d(m, dest, &t);
}

fn t3d_translate(m: &mut Machine) {
    let (dest, mut t, a) = read_t3d_args(m, 3);
    for col in 0..4 {
        t[12 + col] += a[0] * t[col] + a[1] * t[4 + col] + a[2] * t[8 + col];
    }
    write_t3d(m, dest, &t);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CATransform3DRotate", t3d_rotate),
    ("_CATransform3DScale", t3d_scale),
    ("_CATransform3DConcat", t3d_concat),
    ("_CATransform3DInvert", t3d_invert),
    ("_CATransform3DMakeScale", t3d_make_scale),
    ("_CATransform3DMakeTranslation", t3d_make_translation),
    ("_CATransform3DMakeRotation", t3d_make_rotation),
    ("_CATransform3DTranslate", t3d_translate),
    ("_CFArraySortValues", array_sort_values),
    ("_CFDataCreateMutable", data_create_mutable),
    ("_CFDataAppendBytes", data_append_bytes),
    ("_CFHostCreateWithName", host_create_with_name),
    ("_CFHostStartInfoResolution", host_start_resolution),
    ("_CFHostGetAddressing", host_get_addressing),
    ("_CFURLCreateWithString", url_create_with_string),
    ("_CFURLCreateWithBytes", url_create_with_bytes),
    ("___CFStringMakeConstantString", make_constant_string),
    ("_CFBundleCopyBundleLocalizations", bundle_copy_localizations),
    ("_CFUUIDCreateFromString", uuid_create_from_string),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSFileSystemSize", fs_size),
    ("_NSFileSystemFreeSize", fs_free),
    ("_NSLocaleCurrencySymbol", locale_currency_symbol),
    ("_NSFoundationVersionNumber", foundation_version),
    ("_CATransform3DIdentity", transform3d_identity),
];

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "CFHost",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("dealloc", host_dealloc)],
}];

fn t3d_concat(m: &mut Machine) {
    let (dest, a, rest) = read_t3d_args(m, 16);
    let mut b = [0f32; 16];
    b.copy_from_slice(&rest);
    let r = mat_mul(&a, &b);
    write_t3d(m, dest, &r);
}

fn invert4(a: &Mat4) -> Option<Mat4> {
    let mut aug = [[0f64; 8]; 4];
    for (i, row) in aug.iter_mut().enumerate() {
        for j in 0..4 {
            row[j] = a[i * 4 + j] as f64;
        }
        row[4 + i] = 1.0;
    }
    for col in 0..4 {
        let pivot = (col..4).max_by(|x, y| aug[*x][col].abs().total_cmp(&aug[*y][col].abs()))?;
        if aug[pivot][col].abs() < 1e-12 {
            return None;
        }
        aug.swap(col, pivot);
        let p = aug[col][col];
        for v in aug[col].iter_mut() {
            *v /= p;
        }
        for r in 0..4 {
            if r != col {
                let f = aug[r][col];
                let pivot_row = aug[col];
                for (v, pv) in aug[r].iter_mut().zip(pivot_row.iter()) {
                    *v -= f * pv;
                }
            }
        }
    }
    let mut out = [0f32; 16];
    for i in 0..4 {
        for j in 0..4 {
            out[i * 4 + j] = aug[i][4 + j] as f32;
        }
    }
    Some(out)
}

fn t3d_invert(m: &mut Machine) {
    let (dest, a, _) = read_t3d_args(m, 0);
    let r = invert4(&a).unwrap_or(a);
    write_t3d(m, dest, &r);
}

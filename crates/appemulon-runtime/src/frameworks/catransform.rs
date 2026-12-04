use crate::frameworks::DataFn;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

const IDENTITY4: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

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

fn t3d_make_affine(m: &mut Machine) {
    let (dest, (a, b, c, d, tx, ty)): (GuestPtr, (f32, f32, f32, f32, f32, f32)) = m.args_stret();
    let mut t = IDENTITY4;
    t[0] = a;
    t[1] = b;
    t[4] = c;
    t[5] = d;
    t[12] = tx;
    t[13] = ty;
    write_t3d(m, dest, &t);
}

fn t3d_get_affine(m: &mut Machine) {
    let (dest, t, _) = read_t3d_args(m, 0);
    for (i, v) in [t[0], t[1], t[4], t[5], t[12], t[13]].iter().enumerate() {
        m.mem_mut().write_f32(dest + i as u32 * 4, *v);
    }
}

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

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CATransform3DRotate", t3d_rotate),
    ("_CATransform3DScale", t3d_scale),
    ("_CATransform3DConcat", t3d_concat),
    ("_CATransform3DInvert", t3d_invert),
    ("_CATransform3DMakeScale", t3d_make_scale),
    ("_CATransform3DGetAffineTransform", t3d_get_affine),
    ("_CATransform3DMakeAffineTransform", t3d_make_affine),
    ("_CATransform3DMakeTranslation", t3d_make_translation),
    ("_CATransform3DMakeRotation", t3d_make_rotation),
    ("_CATransform3DTranslate", t3d_translate),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_CATransform3DIdentity", transform3d_identity),
];

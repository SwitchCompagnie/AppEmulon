use super::{es1, host_gl, is_es1, require_context, scale, ES2};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;

pub enum Vals {
    Int(Vec<i32>),
    Float(Vec<f32>),
    Color(Vec<f32>),
}

const PVRTC: [i32; 4] = [0x8C00, 0x8C01, 0x8C02, 0x8C03];
const ES3_ONLY: [u32; 2] = [0x87FE, 0x87FF];
const PALETTED: [i32; 10] = [0x8B90, 0x8B91, 0x8B92, 0x8B93, 0x8B94, 0x8B95, 0x8B96, 0x8B97, 0x8B98, 0x8B99];

fn compressed_formats(m: &Machine) -> Vec<i32> {
    let mut v = PVRTC.to_vec();
    if is_es1(m) {
        v.extend_from_slice(&PALETTED);
    }
    v
}

fn own_values(m: &mut Machine, pname: u32) -> Option<Vals> {
    if is_es1(m) {
        if let Some(v) = es1::get(m, pname) {
            return Some(v);
        }
    }
    let es2 = m.fw.gles.api == ES2;
    let i = |v: i32| Some(Vals::Int(vec![v]));
    match pname {
        gl::MAX_TEXTURE_SIZE | gl::MAX_RENDERBUFFER_SIZE | gl::MAX_CUBE_MAP_TEXTURE_SIZE => i(4096),
        gl::MAX_VIEWPORT_DIMS => Some(Vals::Int(vec![4096, 4096])),
        gl::MAX_TEXTURE_IMAGE_UNITS | gl::MAX_COMBINED_TEXTURE_IMAGE_UNITS | gl::MAX_VERTEX_TEXTURE_IMAGE_UNITS if es2 => i(8),
        gl::MAX_VERTEX_UNIFORM_VECTORS if es2 => i(128),
        gl::MAX_FRAGMENT_UNIFORM_VECTORS if es2 => i(64),
        gl::MAX_VARYING_VECTORS if es2 => i(8),
        gl::MAX_VERTEX_ATTRIBS if es2 => i(16),
        0x8D57 => i(4),
        gl::NUM_COMPRESSED_TEXTURE_FORMATS => i(compressed_formats(m).len() as i32),
        gl::COMPRESSED_TEXTURE_FORMATS => Some(Vals::Int(compressed_formats(m))),
        gl::NUM_SHADER_BINARY_FORMATS if es2 => i(0),
        gl::SHADER_BINARY_FORMATS if es2 => Some(Vals::Int(vec![])),
        gl::SHADER_COMPILER if es2 => i(1),
        gl::IMPLEMENTATION_COLOR_READ_FORMAT => i(gl::BGRA_EXT as i32),
        gl::IMPLEMENTATION_COLOR_READ_TYPE => i(gl::UNSIGNED_BYTE as i32),
        gl::VERTEX_ARRAY_BINDING => i(m.fw.gles.vao as i32),
        gl::ELEMENT_ARRAY_BUFFER_BINDING => i(m.fw.gles.element_buffer() as i32),
        gl::ARRAY_BUFFER_BINDING => i(m.fw.gles.array_buffer as i32),
        super::sso::PIPELINE_BINDING if es2 => i(m.fw.gles.sso.bound as i32),
        gl::ALIASED_POINT_SIZE_RANGE => Some(Vals::Float(vec![1.0, 511.0])),
        gl::VIEWPORT | gl::SCISSOR_BOX if scale::render_scale() > 1 => Some(Vals::Int(scale::guest_box(m, pname))),
        gl::LINE_WIDTH | gl::POLYGON_OFFSET_FACTOR if scale::render_scale() > 1 => Some(Vals::Float(vec![scale::unscaled_float(m, pname)])),
        _ => None,
    }
}

fn host_count(pname: u32) -> usize {
    match pname {
        gl::VIEWPORT | gl::SCISSOR_BOX | gl::COLOR_CLEAR_VALUE | gl::COLOR_WRITEMASK | gl::BLEND_COLOR => 4,
        gl::DEPTH_RANGE | gl::ALIASED_LINE_WIDTH_RANGE | gl::MAX_VIEWPORT_DIMS => 2,
        0x0B12 | 0x0B22 => 2,
        _ => 1,
    }
}

fn is_color(pname: u32) -> bool {
    matches!(pname, gl::COLOR_CLEAR_VALUE | gl::BLEND_COLOR | gl::DEPTH_RANGE | gl::DEPTH_CLEAR_VALUE)
}

fn host_values(m: &Machine, pname: u32, as_int: bool) -> Vals {
    let n = host_count(pname);
    let g = host_gl(m);
    let host_pname = match pname {
        0x0B12 => gl::ALIASED_POINT_SIZE_RANGE,
        0x0B22 => gl::ALIASED_LINE_WIDTH_RANGE,
        p => p,
    };
    if as_int && !is_color(pname) {
        let mut v = [0i32; 16];
        unsafe { g.GetIntegerv(host_pname, v.as_mut_ptr()) };
        Vals::Int(v[..n].to_vec())
    } else {
        let mut v = [0f32; 16];
        unsafe { g.GetFloatv(host_pname, v.as_mut_ptr()) };
        if is_color(pname) {
            Vals::Color(v[..n].to_vec())
        } else {
            Vals::Float(v[..n].to_vec())
        }
    }
}

fn values(m: &mut Machine, pname: u32, as_int: bool) -> Vals {
    if !require_context(m) {
        return Vals::Int(Vec::new());
    }
    if ES3_ONLY.contains(&pname) {
        super::set_error(m, gl::INVALID_ENUM);
        return Vals::Int(Vec::new());
    }
    if let Some(v) = own_values(m, pname) {
        return v;
    }
    host_values(m, pname, as_int)
}

pub fn get_integerv(m: &mut Machine) {
    let (pname, out): (u32, GuestPtr) = m.args();
    let v: Vec<i32> = match values(m, pname, true) {
        Vals::Int(v) => v,
        Vals::Float(v) => v.iter().map(|x| x.round() as i32).collect(),
        Vals::Color(v) => v.iter().map(|x| ((x.clamp(-1.0, 1.0) as f64) * 2147483647.0).round() as i32).collect(),
    };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x as u32);
    }
}

pub fn get_floatv(m: &mut Machine) {
    let (pname, out): (u32, GuestPtr) = m.args();
    let v: Vec<f32> = match values(m, pname, false) {
        Vals::Int(v) => v.iter().map(|x| *x as f32).collect(),
        Vals::Float(v) | Vals::Color(v) => v,
    };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_f32(out + i as u32 * 4, *x);
    }
}

pub fn get_fixedv(m: &mut Machine) {
    let (pname, out): (u32, GuestPtr) = m.args();
    let v: Vec<i32> = match values(m, pname, false) {
        Vals::Int(v) => v.iter().map(|x| x.wrapping_shl(16)).collect(),
        Vals::Float(v) | Vals::Color(v) => v.iter().map(|x| (*x as f64 * 65536.0) as i32).collect(),
    };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x as u32);
    }
}

pub fn get_booleanv(m: &mut Machine) {
    let (pname, out): (u32, GuestPtr) = m.args();
    let v: Vec<bool> = match values(m, pname, true) {
        Vals::Int(v) => v.iter().map(|x| *x != 0).collect(),
        Vals::Float(v) | Vals::Color(v) => v.iter().map(|x| *x != 0.0).collect(),
    };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u8(out + i as u32, *x as u8);
    }
}

pub fn enable(m: &mut Machine) {
    let (cap,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if is_es1(m) && es1::set_cap(m, cap, true) {
        return;
    }
    unsafe { host_gl(m).Enable(cap) };
}

pub fn disable(m: &mut Machine) {
    let (cap,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if is_es1(m) && es1::set_cap(m, cap, false) {
        return;
    }
    unsafe { host_gl(m).Disable(cap) };
}

pub fn is_enabled(m: &mut Machine) {
    let (cap,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if is_es1(m) {
        if let Some(v) = es1::cap(m, cap) {
            m.ret_bool(v);
            return;
        }
    }
    let r = unsafe { host_gl(m).IsEnabled(cap) };
    m.ret_bool(r != 0);
}

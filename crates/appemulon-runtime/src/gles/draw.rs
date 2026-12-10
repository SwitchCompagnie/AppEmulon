use super::{es1, host_gl, is_es1, require_context, set_error, MAX_ATTRIBS};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;
use std::ffi::c_void;

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Attrib {
    pub enabled: bool,
    pub size: i32,
    pub ty: u32,
    pub normalized: bool,
    pub stride: i32,
    pub ptr: u32,
    pub buffer: u32,
}

impl Attrib {
    pub fn elem_size(&self) -> u32 {
        self.size.max(0) as u32 * type_size(self.ty)
    }

    pub fn step(&self) -> u32 {
        if self.stride > 0 {
            self.stride as u32
        } else {
            self.elem_size()
        }
    }
}

pub enum Call {
    Arrays { first: i32, count: i32 },
    Elements { count: i32, ty: u32, indices: GuestPtr },
}

pub fn type_size(ty: u32) -> u32 {
    match ty {
        gl::BYTE | gl::UNSIGNED_BYTE => 1,
        gl::SHORT | gl::UNSIGNED_SHORT | gl::HALF_FLOAT | 0x8D61 => 2,
        _ => 4,
    }
}

fn host_type(ty: u32) -> u32 {
    if ty == 0x8D61 {
        gl::HALF_FLOAT
    } else {
        ty
    }
}

fn index_size(ty: u32) -> u32 {
    match ty {
        gl::UNSIGNED_BYTE => 1,
        gl::UNSIGNED_SHORT => 2,
        _ => 4,
    }
}

fn guest_ptr(m: &Machine, p: GuestPtr, len: u32) -> *const c_void {
    if p == 0 {
        m.crash(&format!("{} reads a client array at address 0", m.current_fn_name()));
    }
    m.mem().bytes(p, len.max(1)).as_ptr().cast()
}

fn set_pointer(m: &Machine, loc: u32, a: &Attrib, p: *const c_void) {
    unsafe { host_gl(m).VertexAttribPointer(loc, a.size, host_type(a.ty), a.normalized as u8, a.stride, p) };
}

pub fn vertex_attrib_pointer(m: &mut Machine) {
    let (i, size, ty, norm, stride, ptr): (u32, i32, u32, u8, i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if i as usize >= MAX_ATTRIBS || !(1..=4).contains(&size) || stride < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    let buffer = m.fw.gles.array_buffer;
    let vao = m.fw.gles.vao;
    let slot = &mut m.fw.gles.vao_mut().attribs[i as usize];
    let a = Attrib { enabled: slot.enabled, size, ty, normalized: norm != 0, stride, ptr, buffer };
    *slot = a;
    if buffer != 0 {
        set_pointer(m, i, &a, ptr as usize as *const c_void);
    } else if vao == 0 {
        let p = if ptr == 0 { std::ptr::null() } else { m.mem().bytes(ptr, 1).as_ptr().cast() };
        set_pointer(m, i, &a, p);
    }
}

pub fn vertex_attrib_divisor(m: &mut Machine) {
    let (i, divisor): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    if i as usize >= MAX_ATTRIBS {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    unsafe { host_gl(m).VertexAttribDivisor(i, divisor) };
}

pub fn enable_vertex_attrib_array(m: &mut Machine) {
    let (i,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if i as usize >= MAX_ATTRIBS {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    m.fw.gles.vao_mut().attribs[i as usize].enabled = true;
    unsafe { host_gl(m).EnableVertexAttribArray(i) };
}

pub fn disable_vertex_attrib_array(m: &mut Machine) {
    let (i,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if i as usize >= MAX_ATTRIBS {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    m.fw.gles.vao_mut().attribs[i as usize].enabled = false;
    unsafe { host_gl(m).DisableVertexAttribArray(i) };
}

fn attrib_value(m: &mut Machine, i: u32, pname: u32) -> Option<[f32; 4]> {
    if i as usize >= MAX_ATTRIBS {
        set_error(m, gl::INVALID_VALUE);
        return None;
    }
    let a = m.fw.gles.vao_mut().attribs[i as usize];
    let v = match pname {
        0x8622 => a.enabled as i32 as f32,
        0x8623 => if a.size == 0 { 4.0 } else { a.size as f32 },
        0x8624 => a.stride as f32,
        0x8625 => if a.ty == 0 { gl::FLOAT as f32 } else { a.ty as f32 },
        0x886A => a.normalized as i32 as f32,
        0x889F => a.buffer as f32,
        0x8626 => {
            let mut v = [0f32; 4];
            unsafe { host_gl(m).GetVertexAttribfv(i, pname, v.as_mut_ptr()) };
            return Some(v);
        }
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return None;
        }
    };
    Some([v, 0.0, 0.0, 0.0])
}

pub fn get_vertex_attribfv(m: &mut Machine) {
    let (i, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if let Some(v) = attrib_value(m, i, pname) {
        let n = if pname == 0x8626 { 4 } else { 1 };
        for (k, x) in v.iter().take(n).enumerate() {
            m.mem_mut().write_f32(out + k as u32 * 4, *x);
        }
    }
}

pub fn get_vertex_attribiv(m: &mut Machine) {
    let (i, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if let Some(v) = attrib_value(m, i, pname) {
        let n = if pname == 0x8626 { 4 } else { 1 };
        for (k, x) in v.iter().take(n).enumerate() {
            m.mem_mut().write_u32(out + k as u32 * 4, *x as i32 as u32);
        }
    }
}

pub fn get_vertex_attrib_pointerv(m: &mut Machine) {
    let (i, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if i as usize >= MAX_ATTRIBS || pname != 0x8645 {
        set_error(m, if pname != 0x8645 { gl::INVALID_ENUM } else { gl::INVALID_VALUE });
        return;
    }
    let p = m.fw.gles.vao_mut().attribs[i as usize].ptr;
    m.mem_mut().write_u32(out, p);
}

fn max_index(m: &Machine, count: i32, ty: u32, indices: GuestPtr, elem_buf: u32) -> u32 {
    let n = count.max(0) as u32;
    let size = index_size(ty);
    let bytes: Vec<u8> = if elem_buf != 0 {
        let g = host_gl(m);
        unsafe {
            let p = g.MapBufferRange(gl::ELEMENT_ARRAY_BUFFER, indices as isize, (n * size) as isize, gl::MAP_READ_BIT);
            if p.is_null() {
                m.crash("unable to read the element array buffer to size client vertex arrays");
            }
            let v = std::slice::from_raw_parts(p as *const u8, (n * size) as usize).to_vec();
            g.UnmapBuffer(gl::ELEMENT_ARRAY_BUFFER);
            v
        }
    } else {
        m.mem().bytes(indices, n * size).to_vec()
    };
    let mut max = 0u32;
    for c in bytes.chunks_exact(size as usize) {
        let v = match size {
            1 => c[0] as u32,
            2 => u16::from_le_bytes([c[0], c[1]]) as u32,
            _ => u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
        };
        max = max.max(v);
    }
    max
}

fn stream_buffer(m: &mut Machine, element: bool) -> u32 {
    let cur = if element { m.fw.gles.stream_ibo } else { m.fw.gles.stream_vbo };
    if cur != 0 {
        return cur;
    }
    let mut b = 0;
    unsafe { host_gl(m).GenBuffers(1, &mut b) };
    if element {
        m.fw.gles.stream_ibo = b;
    } else {
        m.fw.gles.stream_vbo = b;
    }
    b
}

pub fn upload_stream(m: &mut Machine, data: &[u8]) -> u32 {
    let b = stream_buffer(m, false);
    unsafe {
        let g = host_gl(m);
        g.BindBuffer(gl::ARRAY_BUFFER, b);
        g.BufferData(gl::ARRAY_BUFFER, data.len() as isize, data.as_ptr().cast(), gl::STREAM_DRAW);
    }
    b
}

fn fixed_to_float(m: &Machine, a: &Attrib, vertices: u32) -> Vec<f32> {
    let n = a.size.max(0) as u32;
    let mut out = Vec::with_capacity((vertices * n) as usize);
    for v in 0..vertices {
        let base = a.ptr + v * a.step();
        for c in 0..n {
            out.push(m.mem().read_u32(base + c * 4) as i32 as f32 / 65536.0);
        }
    }
    out
}

pub fn issue(m: &mut Machine, mode: u32, call: &Call, attribs: &[(u32, Attrib)]) {
    let streaming = m.fw.gles.vao != 0;
    let elem_buf = m.fw.gles.element_buffer();
    let needs_stream = streaming && attribs.iter().any(|(_, a)| a.buffer == 0);
    let has_fixed = attribs.iter().any(|(_, a)| a.buffer == 0 && a.ty == gl::FIXED);
    let vertices = if needs_stream || has_fixed {
        match call {
            Call::Arrays { first, count } => (*first + *count).max(0) as u32,
            Call::Elements { count, ty, indices } => max_index(m, *count, *ty, *indices, elem_buf) + 1,
        }
    } else {
        0
    };
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    if needs_stream {
        for (_, a) in attribs.iter().filter(|(_, a)| a.buffer == 0) {
            while data.len() % 4 != 0 {
                data.push(0);
            }
            offsets.push(data.len());
            if a.ty == gl::FIXED {
                for f in fixed_to_float(m, a, vertices) {
                    data.extend_from_slice(&f.to_le_bytes());
                }
                continue;
            }
            let len = if vertices == 0 { 0 } else { a.step() * (vertices - 1) + a.elem_size() };
            if len > 0 {
                data.extend_from_slice(m.mem().bytes(a.ptr, len));
            }
        }
    }
    let vbo = if needs_stream { upload_stream(m, &data) } else { 0 };
    let mut next = offsets.into_iter();
    let mut converted: Vec<Vec<f32>> = Vec::new();
    for (loc, a) in attribs {
        let as_float = Attrib { ty: gl::FLOAT, stride: 0, normalized: false, ..*a };
        if a.buffer != 0 {
            if a.ty == gl::FIXED {
                m.crash("GL_FIXED vertex attributes stored in a buffer object are not implemented yet");
            }
            unsafe { host_gl(m).BindBuffer(gl::ARRAY_BUFFER, a.buffer) };
            set_pointer(m, *loc, a, a.ptr as usize as *const c_void);
        } else if streaming {
            let off = next.next().unwrap_or(0);
            unsafe { host_gl(m).BindBuffer(gl::ARRAY_BUFFER, vbo) };
            set_pointer(m, *loc, if a.ty == gl::FIXED { &as_float } else { a }, off as *const c_void);
        } else if a.ty == gl::FIXED {
            unsafe { host_gl(m).BindBuffer(gl::ARRAY_BUFFER, 0) };
            converted.push(fixed_to_float(m, a, vertices));
            let p = converted.last().map(|v| v.as_ptr().cast::<c_void>()).unwrap_or(std::ptr::null());
            set_pointer(m, *loc, &as_float, p);
        } else {
            unsafe { host_gl(m).BindBuffer(gl::ARRAY_BUFFER, 0) };
            let p = guest_ptr(m, a.ptr, 1);
            set_pointer(m, *loc, a, p);
        }
    }
    let array_buffer = m.fw.gles.array_buffer;
    unsafe { host_gl(m).BindBuffer(gl::ARRAY_BUFFER, array_buffer) };
    match call {
        Call::Arrays { first, count } => unsafe { host_gl(m).DrawArrays(mode, *first, *count) },
        Call::Elements { count, ty, indices } => {
            if elem_buf != 0 {
                unsafe { host_gl(m).DrawElements(mode, *count, *ty, *indices as usize as *const c_void) };
            } else if streaming {
                let bytes = m.mem().bytes(*indices, *count as u32 * index_size(*ty)).to_vec();
                let ibo = stream_buffer(m, true);
                let g = host_gl(m);
                unsafe {
                    g.BindBuffer(gl::ELEMENT_ARRAY_BUFFER, ibo);
                    g.BufferData(gl::ELEMENT_ARRAY_BUFFER, bytes.len() as isize, bytes.as_ptr().cast(), gl::STREAM_DRAW);
                    g.DrawElements(mode, *count, *ty, std::ptr::null());
                    g.BindBuffer(gl::ELEMENT_ARRAY_BUFFER, 0);
                }
            } else {
                let p = guest_ptr(m, *indices, *count as u32 * index_size(*ty));
                unsafe { host_gl(m).DrawElements(mode, *count, *ty, p) };
            }
        }
    }
}

fn location_span(size: i32, ty: u32) -> u32 {
    let columns = match ty {
        gl::FLOAT_MAT2 | gl::FLOAT_MAT2x3 | gl::FLOAT_MAT2x4 => 2,
        gl::FLOAT_MAT3 | gl::FLOAT_MAT3x2 | gl::FLOAT_MAT3x4 => 3,
        gl::FLOAT_MAT4 | gl::FLOAT_MAT4x2 | gl::FLOAT_MAT4x3 => 4,
        _ => 1,
    };
    size.max(1) as u32 * columns
}

fn program_reads_attrib(m: &Machine, loc: u32) -> bool {
    let g = host_gl(m);
    unsafe {
        let mut p = 0;
        g.GetIntegerv(gl::CURRENT_PROGRAM, &mut p);
        if p <= 0 {
            return false;
        }
        let p = p as u32;
        let (mut n, mut max) = (0, 0);
        g.GetProgramiv(p, gl::ACTIVE_ATTRIBUTES, &mut n);
        g.GetProgramiv(p, gl::ACTIVE_ATTRIBUTE_MAX_LENGTH, &mut max);
        for i in 0..n.max(0) as u32 {
            let mut buf = vec![0u8; max.max(1) as usize + 1];
            let (mut len, mut size, mut ty) = (0, 0, 0);
            g.GetActiveAttrib(p, i, buf.len() as i32, &mut len, &mut size, &mut ty, buf.as_mut_ptr().cast());
            buf.truncate(len.max(0) as usize);
            let Ok(name) = std::ffi::CString::new(buf) else { continue };
            let first = g.GetAttribLocation(p, name.as_ptr());
            if first >= 0 && (first as u32..first as u32 + location_span(size, ty)).contains(&loc) {
                return true;
            }
        }
    }
    false
}

fn es2_draw(m: &mut Machine, mode: u32, call: Call) {
    let vao = m.fw.gles.vao;
    let enabled: Vec<(u32, Attrib)> = m
        .fw
        .gles
        .vao_mut()
        .attribs
        .iter()
        .enumerate()
        .filter(|(_, a)| a.enabled && a.buffer == 0)
        .map(|(i, a)| (i as u32, *a))
        .collect();
    let unread: Vec<u32> = enabled.iter().filter(|(_, a)| a.ptr == 0).map(|(i, _)| *i).filter(|i| !program_reads_attrib(m, *i)).collect();
    let attribs: Vec<(u32, Attrib)> = enabled.into_iter().filter(|(i, _)| !unread.contains(i)).collect();
    if vao == 0 {
        if let Some((i, _)) = attribs.iter().find(|(_, a)| a.ptr == 0) {
            m.crash(&format!("{} with vertex attribute {i} enabled on a null client pointer", m.current_fn_name()));
        }
    }
    for i in &unread {
        unsafe { host_gl(m).DisableVertexAttribArray(*i) };
    }
    issue(m, mode, &call, if vao == 0 { &[] } else { &attribs });
    for i in &unread {
        unsafe { host_gl(m).EnableVertexAttribArray(*i) };
    }
}

fn pipeline_draw(m: &mut Machine, mode: u32, call: Call) {
    match super::sso::prepare_draw(m) {
        super::sso::Draw::Program => es2_draw(m, mode, call),
        super::sso::Draw::Pipeline => {
            es2_draw(m, mode, call);
            super::sso::finish_draw(m);
        }
        super::sso::Draw::Invalid => {}
    }
}

fn instanced_ready(m: &mut Machine, elements: bool) -> bool {
    if !matches!(super::sso::prepare_draw(m), super::sso::Draw::Program) {
        m.crash(&format!("{} with a separable program pipeline is not implemented yet", m.current_fn_name()));
    }
    let client = m.fw.gles.vao_mut().attribs.iter().any(|a| a.enabled && a.buffer == 0);
    if client || (elements && m.fw.gles.element_buffer() == 0) {
        m.crash(&format!("{} with client-side arrays (no buffer bound) is not implemented yet", m.current_fn_name()));
    }
    true
}

pub fn draw_arrays_instanced(m: &mut Machine) {
    let (mode, first, count, instances): (u32, i32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if count < 0 || first < 0 || instances < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if instanced_ready(m, false) {
        unsafe { host_gl(m).DrawArraysInstanced(mode, first, count, instances) };
    }
}

pub fn draw_elements_instanced(m: &mut Machine) {
    let (mode, count, ty, indices, instances): (u32, i32, u32, GuestPtr, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if count < 0 || instances < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if instanced_ready(m, true) {
        unsafe { host_gl(m).DrawElementsInstanced(mode, count, ty, indices as usize as *const c_void, instances) };
    }
}

pub fn draw_arrays(m: &mut Machine) {
    let (mode, first, count): (u32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if count < 0 || first < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if count == 0 {
        return;
    }
    let call = Call::Arrays { first, count };
    if is_es1(m) {
        es1::draw(m, mode, call);
    } else {
        pipeline_draw(m, mode, call);
    }
}

pub fn draw_elements(m: &mut Machine) {
    let (mode, count, ty, indices): (u32, i32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if count < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if !matches!(ty, gl::UNSIGNED_BYTE | gl::UNSIGNED_SHORT | gl::UNSIGNED_INT) {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    if count == 0 {
        return;
    }
    let call = Call::Elements { count, ty, indices };
    if is_es1(m) {
        es1::draw(m, mode, call);
    } else {
        pipeline_draw(m, mode, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_attributes_span_one_location_per_column() {
        assert_eq!(location_span(1, gl::FLOAT_VEC4), 1);
        assert_eq!(location_span(1, gl::FLOAT_MAT4), 4);
        assert_eq!(location_span(1, gl::FLOAT_MAT3x2), 3);
        assert_eq!(location_span(2, gl::FLOAT_MAT2), 4);
        assert_eq!(location_span(0, gl::FLOAT), 1);
    }
}

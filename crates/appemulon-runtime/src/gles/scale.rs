use super::{current_binding, host_gl, require_context, set_error};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering};

static RENDER_SCALE: AtomicU8 = AtomicU8::new(1);

pub const MAX_RENDER_SCALE: u32 = 4;

pub fn set_render_scale(s: u32) {
    RENDER_SCALE.store(s.clamp(1, MAX_RENDER_SCALE) as u8, Ordering::Relaxed);
}

pub fn render_scale() -> i32 {
    RENDER_SCALE.load(Ordering::Relaxed) as i32
}

pub fn framebuffer_scale(m: &Machine, binding: u32) -> i32 {
    let rs = render_scale();
    if rs == 1 {
        return 1;
    }
    let fbo = current_binding(m, binding);
    if fbo == 0 {
        return 1;
    }
    let target = if binding == gl::READ_FRAMEBUFFER_BINDING { gl::READ_FRAMEBUFFER } else { gl::DRAW_FRAMEBUFFER };
    let g = host_gl(m);
    for att in [gl::COLOR_ATTACHMENT0, gl::DEPTH_ATTACHMENT, gl::STENCIL_ATTACHMENT] {
        let (mut ty, mut name) = (0i32, 0i32);
        unsafe { g.GetFramebufferAttachmentParameteriv(target, att, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE, &mut ty) };
        match ty as u32 {
            gl::RENDERBUFFER => return rs,
            gl::TEXTURE => {
                unsafe { g.GetFramebufferAttachmentParameteriv(target, att, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_NAME, &mut name) };
                return m.fw.gles.textures.get(&(name as u32)).map(|t| t.scale.max(1)).unwrap_or(1);
            }
            _ => {}
        }
    }
    1
}

pub fn draw_scale(m: &Machine) -> i32 {
    m.fw.gles.draw_scale.max(1)
}

fn attached_color_texture(m: &Machine) -> Option<u32> {
    let g = host_gl(m);
    let (mut ty, mut name) = (0i32, 0i32);
    unsafe {
        g.GetFramebufferAttachmentParameteriv(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE, &mut ty);
        if ty as u32 != gl::TEXTURE {
            return None;
        }
        g.GetFramebufferAttachmentParameteriv(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_NAME, &mut name);
    }
    Some(name as u32).filter(|n| *n != 0)
}

pub fn apply_draw_scale(m: &mut Machine) {
    if render_scale() == 1 {
        return;
    }
    if current_binding(m, gl::DRAW_FRAMEBUFFER_BINDING) != 0 {
        if let Some(tex) = attached_color_texture(m).filter(|t| m.fw.gles.textures.get(t).is_some_and(|i| i.scale == 1)) {
            promote_texture(m, tex);
        }
    }
    let s = framebuffer_scale(m, gl::DRAW_FRAMEBUFFER_BINDING);
    m.fw.gles.draw_scale = s;
    let (vp, sc) = (m.fw.gles.viewport, m.fw.gles.scissor);
    let g = host_gl(m);
    unsafe {
        if let Some(v) = vp {
            g.Viewport(v[0] * s, v[1] * s, v[2] * s, v[3] * s);
        }
        if let Some(v) = sc {
            g.Scissor(v[0] * s, v[1] * s, v[2] * s, v[3] * s);
        }
    }
}

pub fn set_viewport(m: &mut Machine, v: [i32; 4]) {
    if v[2] >= 0 && v[3] >= 0 {
        m.fw.gles.viewport = Some(v);
    }
    let s = draw_scale(m);
    unsafe { host_gl(m).Viewport(v[0] * s, v[1] * s, v[2] * s, v[3] * s) };
}

pub fn set_drawable_viewport(m: &mut Machine, v: [i32; 4]) {
    apply_draw_scale(m);
    set_viewport(m, v);
}

pub fn viewport(m: &mut Machine) {
    let (x, y, w, h): (i32, i32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    set_viewport(m, [x, y, w, h]);
}

pub fn scissor(m: &mut Machine) {
    let (x, y, w, h): (i32, i32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if w >= 0 && h >= 0 {
        m.fw.gles.scissor = Some([x, y, w, h]);
    }
    let s = draw_scale(m);
    unsafe { host_gl(m).Scissor(x * s, y * s, w * s, h * s) };
}

pub fn guest_box(m: &Machine, pname: u32) -> Vec<i32> {
    let own = if pname == gl::VIEWPORT { m.fw.gles.viewport } else { m.fw.gles.scissor };
    if let Some(v) = own {
        return v.to_vec();
    }
    let mut v = [0i32; 4];
    unsafe { host_gl(m).GetIntegerv(pname, v.as_mut_ptr()) };
    let s = draw_scale(m);
    v.iter().map(|x| x / s).collect()
}

pub fn line_width(m: &mut Machine, w: f32) {
    unsafe { host_gl(m).LineWidth(w * render_scale() as f32) };
}

pub fn polygon_offset(m: &mut Machine, factor: f32, units: f32) {
    unsafe { host_gl(m).PolygonOffset(factor * render_scale() as f32, units) };
}

pub fn unscaled_float(m: &Machine, pname: u32) -> f32 {
    let mut v = 0f32;
    unsafe { host_gl(m).GetFloatv(pname, &mut v) };
    v / render_scale() as f32
}

struct Saved {
    read: u32,
    draw: u32,
    rb: u32,
    scissor: bool,
    mask: [u8; 4],
}

unsafe fn save(g: &gl::Gles2) -> Saved {
    let (mut read, mut draw, mut rb) = (0i32, 0i32, 0i32);
    let mut mask = [0u8; 4];
    g.GetIntegerv(gl::READ_FRAMEBUFFER_BINDING, &mut read);
    g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
    g.GetIntegerv(gl::RENDERBUFFER_BINDING, &mut rb);
    g.GetBooleanv(gl::COLOR_WRITEMASK, mask.as_mut_ptr());
    let scissor = g.IsEnabled(gl::SCISSOR_TEST) != 0;
    g.Disable(gl::SCISSOR_TEST);
    g.ColorMask(1, 1, 1, 1);
    Saved { read: read as u32, draw: draw as u32, rb: rb as u32, scissor, mask }
}

unsafe fn restore(g: &gl::Gles2, s: &Saved) {
    g.BindFramebuffer(gl::READ_FRAMEBUFFER, s.read);
    g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, s.draw);
    g.BindRenderbuffer(gl::RENDERBUFFER, s.rb);
    if s.scissor {
        g.Enable(gl::SCISSOR_TEST);
    }
    g.ColorMask(s.mask[0], s.mask[1], s.mask[2], s.mask[3]);
}

fn is_depth(format: u32) -> bool {
    matches!(format, gl::DEPTH_COMPONENT | gl::DEPTH_STENCIL)
}

fn renderable(format: u32, ty: u32) -> bool {
    is_depth(format) || (matches!(format, gl::RGBA | gl::RGB) && matches!(ty, gl::UNSIGNED_BYTE | gl::UNSIGNED_SHORT_5_6_5 | gl::UNSIGNED_SHORT_4_4_4_4 | gl::UNSIGNED_SHORT_5_5_5_1))
}

fn blit_kind(format: u32) -> (u32, u32, u32) {
    match format {
        gl::DEPTH_COMPONENT => (gl::DEPTH_ATTACHMENT, gl::DEPTH_BUFFER_BIT, gl::NEAREST),
        gl::DEPTH_STENCIL => (gl::DEPTH_STENCIL_ATTACHMENT, gl::DEPTH_BUFFER_BIT | gl::STENCIL_BUFFER_BIT, gl::NEAREST),
        _ => (gl::COLOR_ATTACHMENT0, gl::COLOR_BUFFER_BIT, gl::LINEAR),
    }
}

unsafe fn texture_fbo(g: &gl::Gles2, target: u32, tex: u32, level: i32, format: u32) -> u32 {
    let mut f = 0u32;
    g.GenFramebuffers(1, &mut f);
    g.BindFramebuffer(target, f);
    g.FramebufferTexture2D(target, blit_kind(format).0, gl::TEXTURE_2D, tex, level);
    f
}

unsafe fn rgba_target(g: &gl::Gles2, w: i32, h: i32) -> (u32, u32) {
    let (mut f, mut rb) = (0u32, 0u32);
    g.GenRenderbuffers(1, &mut rb);
    g.BindRenderbuffer(gl::RENDERBUFFER, rb);
    g.RenderbufferStorage(gl::RENDERBUFFER, gl::RGBA8, w.max(1), h.max(1));
    g.GenFramebuffers(1, &mut f);
    g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, f);
    g.FramebufferRenderbuffer(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::RENDERBUFFER, rb);
    (f, rb)
}

unsafe fn drop_target(g: &gl::Gles2, t: (u32, u32)) {
    g.DeleteFramebuffers(1, &t.0);
    g.DeleteRenderbuffers(1, &t.1);
}

fn bound_texture(m: &Machine) -> u32 {
    m.fw.gles.bound_2d[m.fw.gles.active_unit]
}

pub fn promote_texture(m: &mut Machine, name: u32) {
    let s = render_scale();
    let Some(t) = m.fw.gles.textures.get(&name).cloned() else {
        return;
    };
    let Some((internal, format, ty)) = t.host_fmt else {
        return;
    };
    if s == 1 || t.scale != 1 || t.width <= 0 || t.height <= 0 || !renderable(format, ty) {
        return;
    }
    let (w, h) = (t.width, t.height);
    let bound = bound_texture(m);
    let (_, mask, _) = blit_kind(format);
    let g = host_gl(m);
    unsafe {
        let saved = save(g);
        let mut tmp = 0u32;
        if !is_depth(format) {
            tmp = appemulon_host::reserved_texture(g);
            g.BindTexture(gl::TEXTURE_2D, tmp);
            g.TexImage2D(gl::TEXTURE_2D, 0, internal, w, h, 0, format, ty, std::ptr::null());
            let src = texture_fbo(g, gl::READ_FRAMEBUFFER, name, 0, format);
            let dst = texture_fbo(g, gl::DRAW_FRAMEBUFFER, tmp, 0, format);
            g.BlitFramebuffer(0, 0, w, h, 0, 0, w, h, mask, gl::NEAREST);
            g.DeleteFramebuffers(1, &src);
            g.DeleteFramebuffers(1, &dst);
        }
        g.BindTexture(gl::TEXTURE_2D, name);
        g.TexImage2D(gl::TEXTURE_2D, 0, internal, w * s, h * s, 0, format, ty, std::ptr::null());
        if tmp != 0 {
            let src = texture_fbo(g, gl::READ_FRAMEBUFFER, tmp, 0, format);
            let dst = texture_fbo(g, gl::DRAW_FRAMEBUFFER, name, 0, format);
            g.BlitFramebuffer(0, 0, w, h, 0, 0, w * s, h * s, mask, gl::LINEAR);
            g.DeleteFramebuffers(1, &src);
            g.DeleteFramebuffers(1, &dst);
            g.DeleteTextures(1, &tmp);
        }
        if t.levels & !1 != 0 {
            g.GenerateMipmap(gl::TEXTURE_2D);
        }
        g.BindTexture(gl::TEXTURE_2D, bound);
        restore(g, &saved);
    }
    if let Some(t) = m.fw.gles.textures.get_mut(&name) {
        t.scale = s;
    }
}

pub unsafe fn scaled_image(m: &Machine, sub: bool, level: i32, rect: (i32, i32, i32, i32), fmt: (i32, u32, u32), pixels: *const c_void, s: i32) {
    let (x, y, w, h) = rect;
    let (internal, format, ty) = fmt;
    let g = host_gl(m);
    if !sub {
        g.TexImage2D(gl::TEXTURE_2D, level, internal, w * s, h * s, 0, format, ty, std::ptr::null());
    }
    if pixels.is_null() || w <= 0 || h <= 0 {
        return;
    }
    let name = bound_texture(m);
    let (_, mask, filter) = blit_kind(format);
    let saved = save(g);
    let tmp = appemulon_host::reserved_texture(g);
    g.BindTexture(gl::TEXTURE_2D, tmp);
    g.TexImage2D(gl::TEXTURE_2D, 0, internal, w, h, 0, format, ty, pixels);
    let src = texture_fbo(g, gl::READ_FRAMEBUFFER, tmp, 0, format);
    let dst = texture_fbo(g, gl::DRAW_FRAMEBUFFER, name, level, format);
    g.BlitFramebuffer(0, 0, w, h, x * s, y * s, (x + w) * s, (y + h) * s, mask, filter);
    g.DeleteFramebuffers(1, &src);
    g.DeleteFramebuffers(1, &dst);
    g.BindTexture(gl::TEXTURE_2D, name);
    g.DeleteTextures(1, &tmp);
    restore(g, &saved);
}

pub fn texture_scale(m: &Machine, target: u32) -> i32 {
    if target != gl::TEXTURE_2D {
        return 1;
    }
    m.fw.gles.textures.get(&bound_texture(m)).map(|t| t.scale.max(1)).unwrap_or(1)
}

pub fn copy_tex_image(m: &mut Machine, target: u32, level: i32, internal: u32, rect: (i32, i32, i32, i32), border: i32) -> i32 {
    let (x, y, w, h) = rect;
    let rs = framebuffer_scale(m, gl::READ_FRAMEBUFFER_BINDING);
    let ts = if target != gl::TEXTURE_2D || !matches!(internal, gl::RGB | gl::RGBA) {
        1
    } else if level == 0 {
        rs
    } else {
        texture_scale(m, target)
    };
    let g = host_gl(m);
    unsafe {
        if ts == rs {
            g.CopyTexImage2D(target, level, internal, x * rs, y * rs, w * rs, h * rs, border);
        } else {
            let saved = save(g);
            let t = rgba_target(g, w * ts, h * ts);
            g.BlitFramebuffer(x * rs, y * rs, (x + w) * rs, (y + h) * rs, 0, 0, w * ts, h * ts, gl::COLOR_BUFFER_BIT, gl::LINEAR);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, t.0);
            g.CopyTexImage2D(target, level, internal, 0, 0, w * ts, h * ts, border);
            restore(g, &saved);
            drop_target(g, t);
        }
    }
    ts
}

pub fn copy_tex_sub_image(m: &mut Machine, target: u32, level: i32, offset: (i32, i32), rect: (i32, i32, i32, i32)) {
    let (xo, yo) = offset;
    let (x, y, w, h) = rect;
    let rs = framebuffer_scale(m, gl::READ_FRAMEBUFFER_BINDING);
    let ts = texture_scale(m, target);
    let g = host_gl(m);
    unsafe {
        if ts == rs {
            g.CopyTexSubImage2D(target, level, xo * ts, yo * ts, x * rs, y * rs, w * rs, h * rs);
        } else {
            let saved = save(g);
            let t = rgba_target(g, w * ts, h * ts);
            g.BlitFramebuffer(x * rs, y * rs, (x + w) * rs, (y + h) * rs, 0, 0, w * ts, h * ts, gl::COLOR_BUFFER_BIT, gl::LINEAR);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, t.0);
            g.CopyTexSubImage2D(target, level, xo * ts, yo * ts, 0, 0, w * ts, h * ts);
            restore(g, &saved);
            drop_target(g, t);
        }
    }
}

fn pack_pixel(p: &[u8], format: u32, ty: u32, out: &mut [u8]) {
    let short = |v: u32, out: &mut [u8]| out[..2].copy_from_slice(&(v as u16).to_le_bytes());
    let (r, g, b, a) = (p[0] as u32, p[1] as u32, p[2] as u32, p[3] as u32);
    match (format, ty) {
        (_, gl::UNSIGNED_SHORT_5_6_5) => short((r >> 3) << 11 | (g >> 2) << 5 | (b >> 3), out),
        (_, gl::UNSIGNED_SHORT_4_4_4_4) => short((r >> 4) << 12 | (g >> 4) << 8 | (b >> 4) << 4 | (a >> 4), out),
        (_, gl::UNSIGNED_SHORT_5_5_5_1) => short((r >> 3) << 11 | (g >> 3) << 6 | (b >> 3) << 1 | (a >> 7), out),
        (gl::BGRA_EXT, _) => out[..4].copy_from_slice(&[p[2], p[1], p[0], p[3]]),
        (gl::RGB, _) => out[..3].copy_from_slice(&p[..3]),
        (gl::ALPHA, _) => out[0] = p[3],
        _ => out[..4].copy_from_slice(&p[..4]),
    }
}

pub fn read_pixels(m: &mut Machine, s: i32, rect: (i32, i32, i32, i32), format: u32, ty: u32, out: GuestPtr) {
    let (x, y, w, h) = rect;
    let bpp: usize = match (format, ty) {
        (gl::RGBA | gl::BGRA_EXT, gl::UNSIGNED_BYTE) => 4,
        (gl::RGB, gl::UNSIGNED_BYTE) => 3,
        (gl::ALPHA, gl::UNSIGNED_BYTE) => 1,
        (_, gl::UNSIGNED_SHORT_5_6_5 | gl::UNSIGNED_SHORT_4_4_4_4 | gl::UNSIGNED_SHORT_5_5_5_1) => 2,
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return;
        }
    };
    let (wu, hu) = (w as usize, h as usize);
    let mut rgba = vec![0u8; wu * hu * 4];
    let mut align = 4i32;
    let g = host_gl(m);
    unsafe {
        g.GetIntegerv(gl::PACK_ALIGNMENT, &mut align);
        let saved = save(g);
        let t = rgba_target(g, w, h);
        g.BlitFramebuffer(x * s, y * s, (x + w) * s, (y + h) * s, 0, 0, w, h, gl::COLOR_BUFFER_BIT, gl::NEAREST);
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, t.0);
        g.PixelStorei(gl::PACK_ALIGNMENT, 1);
        g.ReadPixels(0, 0, w, h, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_mut_ptr().cast());
        g.PixelStorei(gl::PACK_ALIGNMENT, align);
        restore(g, &saved);
        drop_target(g, t);
    }
    let align = align.max(1) as usize;
    let row = (wu * bpp).div_ceil(align) * align;
    let mut buf = vec![0u8; row * (hu - 1) + wu * bpp];
    for r in 0..hu {
        for c in 0..wu {
            let o = r * row + c * bpp;
            pack_pixel(&rgba[(r * wu + c) * 4..(r * wu + c) * 4 + 4], format, ty, &mut buf[o..o + bpp]);
        }
    }
    m.mem_mut().write_bytes(out, &buf);
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn has_word(src: &[u8], word: &[u8]) -> bool {
    (0..src.len()).any(|i| src[i..].starts_with(word) && (i == 0 || !is_ident(src[i - 1])) && !src.get(i + word.len()).is_some_and(|c| is_ident(*c)))
}

fn replace_word(src: &[u8], word: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() + with.len());
    let mut i = 0;
    while i < src.len() {
        if src[i..].starts_with(word) && (i == 0 || !is_ident(src[i - 1])) && !src.get(i + word.len()).is_some_and(|c| is_ident(*c)) {
            out.extend_from_slice(with);
            i += word.len();
        } else {
            out.push(src[i]);
            i += 1;
        }
    }
    out
}

fn scaled_source(kind: u32, rs: i32, src: Vec<u8>) -> Vec<u8> {
    let inv = 1.0 / rs as f32;
    if kind == gl::FRAGMENT_SHADER && has_word(&src, b"gl_FragCoord") {
        let with = format!("(gl_FragCoord * vec4({inv:?}, {inv:?}, 1.0, 1.0))");
        return replace_word(&src, b"gl_FragCoord", with.as_bytes());
    }
    if kind == gl::VERTEX_SHADER && has_word(&src, b"gl_PointSize") {
        let mut out = replace_word(&src, b"main", b"ae_scaled_main");
        out.extend_from_slice(format!("\nvoid main() {{ ae_scaled_main(); gl_PointSize *= {:?}; }}\n", rs as f32).as_bytes());
        return out;
    }
    src
}

pub fn rewrite_shader(m: &Machine, shader: u32, src: Vec<u8>) -> Vec<u8> {
    let rs = render_scale();
    if rs == 1 {
        return src;
    }
    let mut kind = 0i32;
    unsafe { host_gl(m).GetShaderiv(shader, gl::SHADER_TYPE, &mut kind) };
    scaled_source(kind as u32, rs, src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frag_coord_is_rescaled_as_a_whole_word() {
        let src = b"void main() { vec2 p = gl_FragCoord.xy; float my_gl_FragCoordX = 1.0; gl_FragColor = vec4(p, 0.0, 1.0); }".to_vec();
        let out = String::from_utf8(scaled_source(gl::FRAGMENT_SHADER, 2, src)).unwrap();
        assert!(out.contains("vec2 p = (gl_FragCoord * vec4(0.5, 0.5, 1.0, 1.0)).xy;"));
        assert!(out.contains("my_gl_FragCoordX"));
    }

    #[test]
    fn point_size_is_scaled_after_the_guest_main() {
        let src = b"attribute vec4 a; void main() { gl_Position = a; gl_PointSize = 4.0; }".to_vec();
        let out = String::from_utf8(scaled_source(gl::VERTEX_SHADER, 3, src)).unwrap();
        assert!(out.contains("void ae_scaled_main() { gl_Position = a; gl_PointSize = 4.0; }"));
        assert!(out.ends_with("\nvoid main() { ae_scaled_main(); gl_PointSize *= 3.0; }\n"));
    }

    #[test]
    fn shaders_without_size_dependent_builtins_are_untouched() {
        let src = b"void main() { gl_Position = vec4(0.0); }".to_vec();
        assert_eq!(scaled_source(gl::VERTEX_SHADER, 2, src.clone()), src);
    }

    #[test]
    fn read_pixels_packing_matches_the_guest_format() {
        let p = [255u8, 128, 64, 32];
        let mut out = [0u8; 4];
        pack_pixel(&p, gl::RGB, gl::UNSIGNED_SHORT_5_6_5, &mut out);
        assert_eq!(u16::from_le_bytes([out[0], out[1]]), (31 << 11) | (32 << 5) | 8);
        pack_pixel(&p, gl::BGRA_EXT, gl::UNSIGNED_BYTE, &mut out);
        assert_eq!(out, [64, 128, 255, 32]);
        pack_pixel(&p, gl::RGBA, gl::UNSIGNED_SHORT_4_4_4_4, &mut out);
        assert_eq!(u16::from_le_bytes([out[0], out[1]]), 0xF842);
    }
}

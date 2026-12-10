use super::geometry::{Affine, Rect};
use super::color::ColorData;
use super::view::{LayerData, ViewData};
use crate::frameworks::cg;
use crate::gles::host_gl;
use crate::objc::{self, Id, NIL};
use crate::Machine;
use appemulon_host::gl;
use std::cell::Cell;
use std::collections::HashMap;

const VS: &str = "attribute vec2 a_pos; attribute vec2 a_uv; varying vec2 v_uv; void main() { v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }";
const FS: &str = "precision mediump float; varying vec2 v_uv; uniform sampler2D u_tex; uniform vec4 u_color; uniform float u_opaque; uniform float u_srgb; void main() { vec4 t = texture2D(u_tex, v_uv); vec3 lo = t.rgb * 12.92; vec3 hi = 1.055 * pow(t.rgb, vec3(1.0 / 2.4)) - 0.055; t.rgb = mix(t.rgb, mix(lo, hi, step(vec3(0.0031308), t.rgb)), u_srgb); t.a = mix(t.a, 1.0, u_opaque); gl_FragColor = t * u_color; }";

#[derive(serde::Serialize, serde::Deserialize)]
struct Content {
    tex: u32,
    w: u32,
    h: u32,
    source: Id,
    size: (f32, f32),
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct GlLayer {
    tex: u32,
    fbo: u32,
    w: i32,
    h: i32,
    #[serde(default)]
    srgb: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Compositor {
    #[serde(skip)]
    program: u32,
    #[serde(skip)]
    vao: u32,
    #[serde(skip)]
    vbo: u32,
    #[serde(skip)]
    white: u32,
    #[serde(skip)]
    u_color: i32,
    #[serde(skip)]
    u_opaque: i32,
    #[serde(skip)]
    u_tex: i32,
    #[serde(skip)]
    u_srgb: i32,
    #[serde(skip)]
    views: HashMap<Id, Content>,
    #[serde(skip)]
    patterns: HashMap<Id, (u32, f32, f32)>,
    #[serde(skip)]
    videos: HashMap<Id, (u32, u32, u32, i32)>,
    #[serde(skip)]
    gradients: HashMap<Id, (u32, u32, u32, u32)>,
    dirty_layers: std::collections::HashSet<Id>,
    #[serde(skip)]
    gl_layers: HashMap<Id, GlLayer>,
    pub rb_layer: HashMap<u32, Id>,
    last_compose: f64,
    last_present: f64,
    view_draw_imp: u32,
    #[serde(skip)]
    last_frame: u32,
    #[serde(skip)]
    last_frame_size: (u32, u32),
    #[serde(skip)]
    transition_shots: HashMap<Id, (u32, [i32; 4], (u32, u32))>,
    #[serde(skip)]
    tint: Option<[f32; 4]>,
    #[serde(skip)]
    time_shift: f64,
    #[serde(skip)]
    groups: Vec<(u32, u32, (u32, u32))>,
    #[serde(skip)]
    group_depth: usize,
    #[serde(skip)]
    drawn: Cell<Option<[f32; 4]>>,
}

pub fn time_shift(m: &Machine) -> f64 {
    m.fw.uikit.compositor.time_shift
}

fn track(c: &Compositor, data: &[f32; 16]) {
    let mut b = c.drawn.get().unwrap_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
    for i in 0..4 {
        let (x, y) = (data[i * 4], data[i * 4 + 1]);
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    c.drawn.set(Some(b));
}

unsafe fn compile(g: &gl::Gles2, kind: u32, src: &str) -> u32 {
    let s = g.CreateShader(kind);
    let p = src.as_ptr() as *const gl::types::GLchar;
    let l = src.len() as i32;
    g.ShaderSource(s, 1, &p, &l);
    g.CompileShader(s);
    s
}

fn ensure_gl(m: &mut Machine) {
    if m.fw.uikit.compositor.program != 0 {
        return;
    }
    let g = host_gl(m);
    let (program, vao, vbo, white, uc, uo, ut, us) = unsafe {
        let vs = compile(g, gl::VERTEX_SHADER, VS);
        let fs = compile(g, gl::FRAGMENT_SHADER, FS);
        let p = g.CreateProgram();
        g.AttachShader(p, vs);
        g.AttachShader(p, fs);
        g.BindAttribLocation(p, 0, c"a_pos".as_ptr());
        g.BindAttribLocation(p, 1, c"a_uv".as_ptr());
        g.LinkProgram(p);
        g.DeleteShader(vs);
        g.DeleteShader(fs);
        let uc = g.GetUniformLocation(p, c"u_color".as_ptr());
        let uo = g.GetUniformLocation(p, c"u_opaque".as_ptr());
        let ut = g.GetUniformLocation(p, c"u_tex".as_ptr());
        let us = g.GetUniformLocation(p, c"u_srgb".as_ptr());
        let mut vao = 0;
        g.GenVertexArrays(1, &mut vao);
        let mut vbo = 0;
        g.GenBuffers(1, &mut vbo);
        g.BindVertexArray(vao);
        g.BindBuffer(gl::ARRAY_BUFFER, vbo);
        g.EnableVertexAttribArray(0);
        g.EnableVertexAttribArray(1);
        g.VertexAttribPointer(0, 2, gl::FLOAT, 0, 16, std::ptr::null());
        g.VertexAttribPointer(1, 2, gl::FLOAT, 0, 16, 8 as *const _);
        let white = appemulon_host::reserved_texture(g);
        g.BindTexture(gl::TEXTURE_2D, white);
        let px = [255u8; 4];
        g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, 1, 1, 0, gl::RGBA, gl::UNSIGNED_BYTE, px.as_ptr().cast());
        set_filters(g);
        (p, vao, vbo, white, uc, uo, ut, us)
    };
    let c = &mut m.fw.uikit.compositor;
    c.program = program;
    c.vao = vao;
    c.vbo = vbo;
    c.white = white;
    c.u_color = uc;
    c.u_opaque = uo;
    c.u_tex = ut;
    c.u_srgb = us;
}

unsafe fn set_filters(g: &gl::Gles2) {
    g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
    g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
    g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
    g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as i32);
}

struct Saved {
    ints: Vec<(u32, [i32; 4])>,
    caps: Vec<(u32, bool)>,
    clear: [f32; 4],
}

const SAVED_INTS: &[u32] = &[
    gl::CURRENT_PROGRAM,
    gl::VERTEX_ARRAY_BINDING,
    gl::ARRAY_BUFFER_BINDING,
    gl::ACTIVE_TEXTURE,
    gl::DRAW_FRAMEBUFFER_BINDING,
    gl::READ_FRAMEBUFFER_BINDING,
    gl::VIEWPORT,
    gl::SCISSOR_BOX,
    gl::BLEND_SRC_RGB,
    gl::BLEND_DST_RGB,
    gl::BLEND_SRC_ALPHA,
    gl::BLEND_DST_ALPHA,
    gl::BLEND_EQUATION_RGB,
    gl::BLEND_EQUATION_ALPHA,
    gl::COLOR_WRITEMASK,
    gl::UNPACK_ALIGNMENT,
];

const SAVED_CAPS: &[u32] = &[gl::BLEND, gl::SCISSOR_TEST, gl::DEPTH_TEST, gl::STENCIL_TEST, gl::CULL_FACE, gl::DITHER];

fn save(g: &gl::Gles2) -> Saved {
    let mut ints = Vec::new();
    let mut tex0 = [0i32; 4];
    let mut sampler0 = [0i32; 4];
    unsafe {
        for p in SAVED_INTS {
            let mut v = [0i32; 4];
            g.GetIntegerv(*p, v.as_mut_ptr());
            ints.push((*p, v));
        }
        g.ActiveTexture(gl::TEXTURE0);
        g.GetIntegerv(gl::TEXTURE_BINDING_2D, tex0.as_mut_ptr());
        g.GetIntegerv(gl::SAMPLER_BINDING, sampler0.as_mut_ptr());
    }
    ints.push((gl::TEXTURE_BINDING_2D, tex0));
    ints.push((gl::SAMPLER_BINDING, sampler0));
    let caps = SAVED_CAPS.iter().map(|c| (*c, unsafe { g.IsEnabled(*c) } != 0)).collect();
    let mut clear = [0f32; 4];
    unsafe { g.GetFloatv(gl::COLOR_CLEAR_VALUE, clear.as_mut_ptr()) };
    Saved { ints, caps, clear }
}

fn restore(g: &gl::Gles2, s: &Saved) {
    let get = |p: u32| s.ints.iter().find(|(k, _)| *k == p).map(|x| x.1).unwrap_or([0; 4]);
    unsafe {
        for (c, on) in &s.caps {
            if *on {
                g.Enable(*c);
            } else {
                g.Disable(*c);
            }
        }
        g.UseProgram(get(gl::CURRENT_PROGRAM)[0] as u32);
        g.BindVertexArray(get(gl::VERTEX_ARRAY_BINDING)[0] as u32);
        g.BindBuffer(gl::ARRAY_BUFFER, get(gl::ARRAY_BUFFER_BINDING)[0] as u32);
        g.ActiveTexture(gl::TEXTURE0);
        g.BindTexture(gl::TEXTURE_2D, get(gl::TEXTURE_BINDING_2D)[0] as u32);
        g.BindSampler(0, get(gl::SAMPLER_BINDING)[0] as u32);
        g.ActiveTexture(get(gl::ACTIVE_TEXTURE)[0] as u32);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, get(gl::DRAW_FRAMEBUFFER_BINDING)[0] as u32);
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, get(gl::READ_FRAMEBUFFER_BINDING)[0] as u32);
        let v = get(gl::VIEWPORT);
        g.Viewport(v[0], v[1], v[2], v[3]);
        let sb = get(gl::SCISSOR_BOX);
        g.Scissor(sb[0], sb[1], sb[2], sb[3]);
        g.BlendFuncSeparate(
            get(gl::BLEND_SRC_RGB)[0] as u32,
            get(gl::BLEND_DST_RGB)[0] as u32,
            get(gl::BLEND_SRC_ALPHA)[0] as u32,
            get(gl::BLEND_DST_ALPHA)[0] as u32,
        );
        g.BlendEquationSeparate(get(gl::BLEND_EQUATION_RGB)[0] as u32, get(gl::BLEND_EQUATION_ALPHA)[0] as u32);
        let cm = get(gl::COLOR_WRITEMASK);
        g.ColorMask(cm[0] as u8, cm[1] as u8, cm[2] as u8, cm[3] as u8);
        g.PixelStorei(gl::UNPACK_ALIGNMENT, get(gl::UNPACK_ALIGNMENT)[0]);
        g.ClearColor(s.clear[0], s.clear[1], s.clear[2], s.clear[3]);
    }
}

pub fn register_drawable(m: &mut Machine, rb: u32, layer: Id) {
    m.fw.uikit.compositor.rb_layer.retain(|_, l| *l != layer);
    m.fw.uikit.compositor.rb_layer.insert(rb, layer);
}

pub fn present_gl(m: &mut Machine, rb: u32, fbo: u32, w: i32, h: i32) -> bool {
    let Some(layer) = m.fw.uikit.compositor.rb_layer.get(&rb).copied() else {
        return false;
    };
    let existing = m.fw.uikit.compositor.gl_layers.get(&layer).map(|l| (l.tex, l.fbo, l.w, l.h, l.srgb));
    let g = host_gl(m);
    let saved = save(g);
    let entry = unsafe {
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, fbo);
        let mut encoding = 0i32;
        g.GetFramebufferAttachmentParameteriv(gl::READ_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING, &mut encoding);
        let srgb = encoding as u32 == gl::SRGB;
        let (tex, fbo_dst) = match existing {
            Some((t, f, lw, lh, ls)) if lw == w && lh == h && ls == srgb => (t, f),
            other => {
                let (mut t, mut f) = other.map(|(t, f, _, _, _)| (t, f)).unwrap_or((0, 0));
                if t == 0 {
                    t = appemulon_host::reserved_texture(g);
                    g.GenFramebuffers(1, &mut f);
                }
                g.ActiveTexture(gl::TEXTURE0);
                g.BindTexture(gl::TEXTURE_2D, t);
                let internal = if srgb { gl::SRGB8_ALPHA8 } else { gl::RGBA8 };
                g.TexImage2D(gl::TEXTURE_2D, 0, internal as i32, w, h, 0, gl::RGBA, gl::UNSIGNED_BYTE, std::ptr::null());
                set_filters(g);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, f);
                g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, t, 0);
                (t, f)
            }
        };
        g.Disable(gl::SCISSOR_TEST);
        g.ColorMask(1, 1, 1, 1);
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, fbo);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fbo_dst);
        g.BlitFramebuffer(0, 0, w, h, 0, 0, w, h, gl::COLOR_BUFFER_BIT, gl::NEAREST);
        GlLayer { tex, fbo: fbo_dst, w, h, srgb }
    };
    restore(g, &saved);
    m.fw.uikit.compositor.gl_layers.insert(layer, entry);
    m.fw.uikit.compositor.last_present = m.now_seconds();
    frame(m);
    true
}

pub fn tick(m: &mut Machine) {
    if m.fw.uikit.host.is_none() || m.fw.uikit.windows.is_empty() {
        return;
    }
    let now = m.now_seconds();
    let c = &m.fw.uikit.compositor;
    if now - c.last_present < 0.1 || now - c.last_compose < 1.0 / 60.0 {
        return;
    }
    frame(m);
}

fn frame(m: &mut Machine) {
    compose(m);
    super::alert_dialog::draw(m);
    crate::gles::capture_frame(m);
    let p = m.phase_start();
    if let Some(h) = m.fw.uikit.host.as_mut() {
        h.swap();
    }
    m.phase_end(9, p);
}

fn compose(m: &mut Machine) {
    let saved = save(host_gl(m));
    ensure_gl(m);
    super::spinner::animate_spinners(m);
    m.fw.uikit.compositor.last_compose = m.now_seconds();
    remember_view_draw_imp(m);
    let (hw, hh) = m.fw.uikit.host.as_ref().map(|h| h.framebuffer_size()).unwrap_or((0, 0));
    let c = &m.fw.uikit.compositor;
    let (program, vao, vbo, ut) = (c.program, c.vao, c.vbo, c.u_tex);
    let fb = super::game_framebuffer(m);
    let g = host_gl(m);
    unsafe {
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fb);
        g.Viewport(0, 0, hw as i32, hh as i32);
        for cap in [gl::DEPTH_TEST, gl::STENCIL_TEST, gl::CULL_FACE, gl::SCISSOR_TEST, gl::DITHER] {
            g.Disable(cap);
        }
        g.ColorMask(1, 1, 1, 1);
        g.ClearColor(0.0, 0.0, 0.0, 1.0);
        g.Clear(gl::COLOR_BUFFER_BIT);
        g.Enable(gl::BLEND);
        g.BlendFuncSeparate(gl::ONE, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
        g.BlendEquationSeparate(gl::FUNC_ADD, gl::FUNC_ADD);
        g.UseProgram(program);
        g.Uniform1i(ut, 0);
        g.BindVertexArray(vao);
        g.BindBuffer(gl::ARRAY_BUFFER, vbo);
        g.ActiveTexture(gl::TEXTURE0);
        g.BindSampler(0, 0);
        g.PixelStorei(gl::UNPACK_ALIGNMENT, 1);
    }
    let windows = m.fw.uikit.windows.clone();
    for w in windows {
        draw_view(m, w, &Affine::IDENTITY, 1.0, None, (hw as f32, hh as f32));
    }
    keep_frame(m, hw, hh);
    restore(host_gl(m), &saved);
}

fn keep_frame(m: &mut Machine, w: u32, h: u32) {
    if w == 0 || h == 0 {
        return;
    }
    let (mut tex, size) = (m.fw.uikit.compositor.last_frame, m.fw.uikit.compositor.last_frame_size);
    let fb = super::game_framebuffer(m);
    let g = host_gl(m);
    unsafe {
        g.Disable(gl::SCISSOR_TEST);
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, fb);
        if tex == 0 {
            tex = appemulon_host::reserved_texture(g);
        }
        g.BindTexture(gl::TEXTURE_2D, tex);
        if size != (w, h) || m.fw.uikit.compositor.last_frame == 0 {
            g.CopyTexImage2D(gl::TEXTURE_2D, 0, gl::RGBA, 0, 0, w as i32, h as i32, 0);
            set_filters(g);
        } else {
            g.CopyTexSubImage2D(gl::TEXTURE_2D, 0, 0, 0, 0, 0, w as i32, h as i32);
        }
    }
    m.fw.uikit.compositor.last_frame = tex;
    m.fw.uikit.compositor.last_frame_size = (w, h);
}

pub fn forget_transition(m: &mut Machine, layer: Id) {
    if let Some((tex, _, _)) = m.fw.uikit.compositor.transition_shots.remove(&layer) {
        if m.fw.uikit.host.is_some() {
            let g = host_gl(m);
            unsafe {
                g.DeleteTextures(1, &tex);
            }
        }
    }
}

fn transition_shot(m: &mut Machine, layer: Id, bbox: [i32; 4]) -> Option<(u32, [i32; 4], (u32, u32))> {
    if let Some(s) = m.fw.uikit.compositor.transition_shots.get(&layer).copied() {
        return Some(s);
    }
    let tex = std::mem::replace(&mut m.fw.uikit.compositor.last_frame, 0);
    if tex == 0 {
        return None;
    }
    let shot = (tex, bbox, m.fw.uikit.compositor.last_frame_size);
    m.fw.uikit.compositor.transition_shots.insert(layer, shot);
    Some(shot)
}

fn to_px(m: &Machine, mx: &Affine, x: f32, y: f32, px: (f32, f32)) -> (f32, f32) {
    let (dw, dh) = super::display_size(m);
    let (ax, ay) = mx.apply(x, y);
    let (wx, wy) = super::screen_to_display(m, ax, ay);
    (wx / dw * px.0, px.1 - wy / dh * px.1)
}

fn draw_shot(m: &Machine, shot: (u32, [i32; 4], (u32, u32)), offset: (f32, f32), alpha: f32, px: (f32, f32), opaque: bool) {
    let (tex, bb, (fw, fh)) = shot;
    if fw == 0 || fh == 0 || alpha <= 0.0 {
        return;
    }
    let (x0, y0, x1, y1) = (bb[0] as f32 + offset.0, bb[1] as f32 + offset.1, bb[2] as f32 + offset.0, bb[3] as f32 + offset.1);
    let (u0, v0, u1, v1) = (bb[0] as f32 / fw as f32, bb[1] as f32 / fh as f32, bb[2] as f32 / fw as f32, bb[3] as f32 / fh as f32);
    let corners = [(x0, y1, u0, v1), (x1, y1, u1, v1), (x0, y0, u0, v0), (x1, y0, u1, v0)];
    let mut data = [0f32; 16];
    for (i, (x, y, u, v)) in corners.iter().enumerate() {
        data[i * 4] = x / px.0 * 2.0 - 1.0;
        data[i * 4 + 1] = y / px.1 * 2.0 - 1.0;
        data[i * 4 + 2] = *u;
        data[i * 4 + 3] = *v;
    }
    let c = &m.fw.uikit.compositor;
    track(c, &data);
    let color = [alpha, alpha, alpha, alpha];
    let g = host_gl(m);
    unsafe {
        g.BufferData(gl::ARRAY_BUFFER, 64, data.as_ptr().cast(), gl::STREAM_DRAW);
        g.Uniform4fv(c.u_color, 1, color.as_ptr());
        g.Uniform1f(c.u_opaque, if opaque { 1.0 } else { 0.0 });
        g.BindTexture(gl::TEXTURE_2D, tex);
        g.DrawArrays(gl::TRIANGLE_STRIP, 0, 4);
    }
}

fn premultiplied(c: &ColorData, alpha: f32) -> [f32; 4] {
    let a = c.a * alpha;
    [c.r * a, c.g * a, c.b * a, a]
}

fn quad(m: &Machine, mx: &Affine, r: Rect, tex: u32, color: [f32; 4], uv: [f32; 4], opaque: bool) {
    let (dw, dh) = super::display_size(m);
    let c = &m.fw.uikit.compositor;
    let corners = [(r.x, r.y, uv[0], uv[1]), (r.x + r.w, r.y, uv[2], uv[1]), (r.x, r.y + r.h, uv[0], uv[3]), (r.x + r.w, r.y + r.h, uv[2], uv[3])];
    let mut data = [0f32; 16];
    for (i, (x, y, u, v)) in corners.iter().enumerate() {
        let (sx, sy) = mx.apply(*x, *y);
        let (wx, wy) = super::screen_to_display(m, sx, sy);
        data[i * 4] = wx / dw * 2.0 - 1.0;
        data[i * 4 + 1] = 1.0 - wy / dh * 2.0;
        data[i * 4 + 2] = *u;
        data[i * 4 + 3] = *v;
    }
    track(c, &data);
    let color = match c.tint {
        Some(t) => [color[0] * t[0], color[1] * t[1], color[2] * t[2], color[3] * t[3]],
        None => color,
    };
    let g = host_gl(m);
    unsafe {
        g.BufferData(gl::ARRAY_BUFFER, 64, data.as_ptr().cast(), gl::STREAM_DRAW);
        g.Uniform4fv(c.u_color, 1, color.as_ptr());
        g.Uniform1f(c.u_opaque, if opaque { 1.0 } else { 0.0 });
        g.BindTexture(gl::TEXTURE_2D, tex);
        g.DrawArrays(gl::TRIANGLE_STRIP, 0, 4);
    }
}

pub fn draw_quad(m: &Machine, mx: &Affine, r: Rect, tex: u32, color: [f32; 4], uv: [f32; 4]) {
    quad(m, mx, r, tex, color, uv, false);
}

pub fn set_additive(m: &Machine, on: bool) {
    let g = host_gl(m);
    unsafe {
        if on {
            g.BlendFuncSeparate(gl::ONE, gl::ONE, gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
        } else {
            g.BlendFuncSeparate(gl::ONE, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
        }
    }
}

pub fn contents_texture(m: &mut Machine, owner: Id, img: Id) -> Option<(u32, u32, u32)> {
    let (w, h) = cg::image_of(m, img).map(|i| (i.width, i.height))?;
    let tex = layer_image_texture(m, owner, img, Rect::new(0.0, 0.0, w as f32, h as f32))?;
    Some((tex, w, h))
}

fn pixel_bbox(m: &Machine, mx: &Affine, r: Rect, px: (f32, f32)) -> [i32; 4] {
    let (dw, dh) = super::display_size(m);
    let pts = [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)];
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in pts {
        let (ax, ay) = mx.apply(x, y);
        let (wx, wy) = super::screen_to_display(m, ax, ay);
        let (sx, sy) = (wx / dw * px.0, px.1 - wy / dh * px.1);
        x0 = x0.min(sx);
        x1 = x1.max(sx);
        y0 = y0.min(sy);
        y1 = y1.max(sy);
    }
    [x0.floor() as i32, y0.floor() as i32, x1.ceil() as i32, y1.ceil() as i32]
}

fn intersect(a: Option<[i32; 4]>, b: [i32; 4]) -> [i32; 4] {
    match a {
        Some(a) => [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])],
        None => b,
    }
}

fn apply_clip(m: &Machine, clip: Option<[i32; 4]>) {
    let g = host_gl(m);
    unsafe {
        match clip {
            Some(c) => {
                g.Enable(gl::SCISSOR_TEST);
                g.Scissor(c[0], c[1], (c[2] - c[0]).max(0), (c[3] - c[1]).max(0));
            }
            None => g.Disable(gl::SCISSOR_TEST),
        }
    }
}

fn group_target(m: &mut Machine, depth: usize, w: u32, h: u32) -> u32 {
    let existing = m.fw.uikit.compositor.groups.get(depth).copied();
    if let Some((fbo, _, size)) = existing {
        if size == (w, h) {
            return fbo;
        }
    }
    let g = host_gl(m);
    let (fbo, tex) = unsafe {
        let (mut fbo, mut tex) = existing.map(|(f, t, _)| (f, t)).unwrap_or((0, 0));
        if tex == 0 {
            tex = appemulon_host::reserved_texture(g);
            g.GenFramebuffers(1, &mut fbo);
        }
        g.BindTexture(gl::TEXTURE_2D, tex);
        g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, std::ptr::null());
        set_filters(g);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fbo);
        g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tex, 0);
        (fbo, tex)
    };
    let groups = &mut m.fw.uikit.compositor.groups;
    if depth < groups.len() {
        groups[depth] = (fbo, tex, (w, h));
    } else {
        groups.push((fbo, tex, (w, h)));
    }
    fbo
}

fn current_target(m: &mut Machine) -> u32 {
    let depth = m.fw.uikit.compositor.group_depth;
    if depth == 0 {
        super::game_framebuffer(m)
    } else {
        m.fw.uikit.compositor.groups[depth - 1].0
    }
}

struct Group {
    outer: Option<[f32; 4]>,
}

fn begin_group(m: &mut Machine, clip: Option<[i32; 4]>, px: (f32, f32)) -> Option<Group> {
    let (w, h) = (px.0 as u32, px.1 as u32);
    if w == 0 || h == 0 {
        return None;
    }
    let depth = m.fw.uikit.compositor.group_depth;
    let fbo = group_target(m, depth, w, h);
    let g = host_gl(m);
    unsafe {
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fbo);
        g.Disable(gl::SCISSOR_TEST);
        g.ClearColor(0.0, 0.0, 0.0, 0.0);
        g.Clear(gl::COLOR_BUFFER_BIT);
    }
    apply_clip(m, clip);
    let c = &mut m.fw.uikit.compositor;
    c.group_depth += 1;
    Some(Group { outer: c.drawn.replace(None) })
}

fn end_group(m: &mut Machine, group: Group, alpha: f32, clip: Option<[i32; 4]>, px: (f32, f32)) {
    let c = &mut m.fw.uikit.compositor;
    c.group_depth -= 1;
    let (_, tex, size) = c.groups[c.group_depth];
    let inner = c.drawn.replace(group.outer);
    let fb = current_target(m);
    unsafe { host_gl(m).BindFramebuffer(gl::DRAW_FRAMEBUFFER, fb) };
    let Some(b) = inner else { return };
    let to_px = |v: f32, len: f32| (v + 1.0) / 2.0 * len;
    let bbox = [
        to_px(b[0], px.0).floor().max(0.0) as i32,
        to_px(b[1], px.1).floor().max(0.0) as i32,
        to_px(b[2], px.0).ceil().min(px.0) as i32,
        to_px(b[3], px.1).ceil().min(px.1) as i32,
    ];
    if bbox[0] >= bbox[2] || bbox[1] >= bbox[3] {
        return;
    }
    apply_clip(m, clip);
    draw_shot(m, (tex, bbox, size), (0.0, 0.0), alpha, px, false);
}

fn replicate(m: &mut Machine, r: &super::replicator::Instances, mx: &Affine, mut f: impl FnMut(&mut Machine, &Affine)) {
    let (saved_tint, saved_shift) = (m.fw.uikit.compositor.tint, m.fw.uikit.compositor.time_shift);
    let mut acc = Affine::IDENTITY;
    for k in 0..r.count {
        let t = r.tint_of(k);
        if t[3] > 0.0 {
            let tint = match saved_tint {
                Some(o) => [o[0] * t[0], o[1] * t[1], o[2] * t[2], o[3] * t[3]],
                None => t,
            };
            m.fw.uikit.compositor.tint = Some(tint);
            m.fw.uikit.compositor.time_shift = saved_shift + r.delay * k as f64;
            f(m, &acc.concat(mx));
        }
        acc = acc.concat(&r.step);
    }
    m.fw.uikit.compositor.tint = saved_tint;
    m.fw.uikit.compositor.time_shift = saved_shift;
}

struct Snapshot {
    color: Option<[f32; 4]>,
    bounds: Rect,
    center: (f32, f32),
    transform: Affine,
    alpha: f32,
    background: Id,
    layer: Id,
    subviews: Vec<Id>,
    clips: bool,
    content_mode: i32,
}

fn snapshot(m: &Machine, v: Id) -> Option<Snapshot> {
    let d: &ViewData = m.objc.host::<ViewData>(v)?;
    if d.hidden {
        return None;
    }
    let p = super::animation::presentation(m, v);
    let bounds = p.as_ref().map(|p| super::animation::presented_bounds(d.bounds, p)).unwrap_or(d.bounds);
    let center = p.as_ref().and_then(|p| p.center).unwrap_or(d.center);
    Some(Snapshot {
        bounds,
        center: (center.x, center.y),
        transform: p.as_ref().and_then(|p| p.transform).unwrap_or(d.transform),
        alpha: p.as_ref().and_then(|p| p.alpha).unwrap_or(d.alpha).clamp(0.0, 1.0),
        color: p.as_ref().and_then(|p| p.color),
        background: d.background,
        layer: d.layer,
        subviews: d.subviews.clone(),
        clips: d.clips,
        content_mode: d.content_mode,
    })
}

fn draw_view(m: &mut Machine, v: Id, parent: &Affine, alpha: f32, clip: Option<[i32; 4]>, px: (f32, f32)) {
    let Some(mut s) = snapshot(m, v) else {
        return;
    };
    super::quartz::apply_view(m, s.layer, &mut s.bounds, &mut s.center, &mut s.alpha, &mut s.transform);
    let a = alpha * s.alpha;
    if a <= 0.0 {
        return;
    }
    let b = s.bounds;
    let local = Affine::translate(-(b.x + b.w / 2.0), -(b.y + b.h / 2.0))
        .concat(&s.transform)
        .concat(&Affine::translate(s.center.0, s.center.1));
    let mut mx = local.concat(parent);
    apply_clip(m, clip);
    let transition = super::quartz::transition_view(m, s.layer).and_then(|t| {
        let bbox = pixel_bbox(m, &mx, b, px);
        transition_shot(m, s.layer, bbox).map(|shot| (t, shot))
    });
    let mut after_shot: Option<((u32, [i32; 4], (u32, u32)), (f32, f32), f32)> = None;
    if let Some((t, shot)) = transition {
        let p = t.progress.clamp(0.0, 1.0);
        let (vx, vy) = match t.dir {
            0 => (b.w, 0.0),
            1 => (-b.w, 0.0),
            2 => (0.0, -b.h),
            _ => (0.0, b.h),
        };
        let origin = to_px(m, &mx, b.x, b.y, px);
        let moved = to_px(m, &mx, b.x + vx, b.y + vy, px);
        let (pvx, pvy) = (moved.0 - origin.0, moved.1 - origin.1);
        match t.kind {
            0 => after_shot = Some((shot, (0.0, 0.0), (1.0 - p) * alpha)),
            1 => {
                draw_shot(m, shot, (0.0, 0.0), alpha, px, true);
                mx = Affine::translate(vx * (1.0 - p), vy * (1.0 - p)).concat(&mx);
            }
            2 => {
                draw_shot(m, shot, (-pvx * p, -pvy * p), alpha, px, true);
                mx = Affine::translate(vx * (1.0 - p), vy * (1.0 - p)).concat(&mx);
            }
            _ => after_shot = Some((shot, (-pvx * p, -pvy * p), alpha)),
        }
    }
    let geom = super::layer::geom(m, s.layer).cloned();
    let has_children = !s.subviews.is_empty() || geom.as_ref().is_some_and(|g| !g.sublayers.is_empty());
    let group = if s.alpha < 1.0 && has_children && super::layer::allows_group_opacity(m, s.layer) { begin_group(m, clip, px) } else { None };
    let outer_alpha = a;
    let a = if group.is_some() { 1.0 } else { a };
    let facing = geom.as_ref().is_none_or(|g| g.double_sided || mx.a * mx.d - mx.b * mx.c >= 0.0);
    if facing {
        draw_view_content(m, v, &s, &mx, a);
        super::emitter::draw(m, s.layer, &mx, a);
    }
    if let Some(g) = geom.as_ref().filter(|_| facing) {
        draw_border(m, &mx, b, g, a);
    }
    let masks = geom.as_ref().is_some_and(|g| g.masks);
    let child_clip = if s.clips || masks { Some(intersect(clip, pixel_bbox(m, &mx, b, px))) } else { clip };
    let mx = match geom.as_ref().and_then(|g| super::layer::sublayer_affine(b, g.anchor, &g.sublayer_transform)) {
        Some(st) => st.concat(&mx),
        None => mx,
    };
    let mut extra: Vec<(Id, usize, f32)> = Vec::new();
    if let Some(g) = &geom {
        for (l, pos) in &g.sublayers {
            let z = super::layer::geom(m, *l).map(|x| x.z).unwrap_or(0.0);
            extra.push((*l, *pos, z));
        }
    }
    extra.sort_by(|x, y| x.2.total_cmp(&y.2));
    match super::replicator::instances(m, s.layer, b) {
        Some(r) => replicate(m, &r, &mx, |m, mx| draw_view_children(m, &s.subviews, &extra, mx, a, child_clip, px)),
        None => draw_view_children(m, &s.subviews, &extra, &mx, a, child_clip, px),
    }
    if let Some(gr) = group {
        end_group(m, gr, outer_alpha, clip, px);
    }
    if let Some((shot, offset, shot_alpha)) = after_shot {
        apply_clip(m, clip);
        draw_shot(m, shot, offset, shot_alpha, px, true);
    }
}

fn draw_view_children(m: &mut Machine, subviews: &[Id], extra: &[(Id, usize, f32)], mx: &Affine, a: f32, clip: Option<[i32; 4]>, px: (f32, f32)) {
    for (i, sub) in subviews.iter().enumerate() {
        for (l, pos, _) in extra {
            if *pos == i {
                draw_layer(m, *l, mx, a, clip, px, 0);
            }
        }
        draw_view(m, *sub, mx, a, clip, px);
    }
    for (l, pos, _) in extra {
        if *pos >= subviews.len() {
            draw_layer(m, *l, mx, a, clip, px, 0);
        }
    }
}

fn draw_view_content(m: &mut Machine, v: Id, s: &Snapshot, mx: &Affine, a: f32) {
    let b = s.bounds;
    let white = m.fw.uikit.compositor.white;
    let animated_bg = s.color.map(|c| ColorData { r: c[0], g: c[1], b: c[2], a: c[3] });
    if let Some(c) = animated_bg.or_else(|| m.objc.host::<ColorData>(s.background).copied()) {
        if c.a > 0.0 {
            quad(m, mx, b, white, premultiplied(&c, a), [0.0, 0.0, 1.0, 1.0], false);
        }
    } else if let Some((tex, tw, th)) = pattern(m, s.background) {
        quad(m, mx, b, tex, [a, a, a, a], [b.x / tw, b.y / th, (b.x + b.w) / tw, (b.y + b.h) / th], false);
    }
    if let Some((tex, w, h, mode)) = m.fw.uikit.compositor.videos.get(&v).or_else(|| m.fw.uikit.compositor.videos.get(&s.layer)).copied() {
        quad(m, mx, content_rect(mode, b, w as f32, h as f32), tex, [a, a, a, a], [0.0, 0.0, 1.0, 1.0], true);
    }
    if let Some((gl_layer, srgb)) = m.fw.uikit.compositor.gl_layers.get(&s.layer).map(|l| (l.tex, l.srgb)) {
        let opaque = m.objc.host::<LayerData>(s.layer).map(|l| l.opaque).unwrap_or(false);
        let us = m.fw.uikit.compositor.u_srgb;
        if srgb {
            unsafe { host_gl(m).Uniform1f(us, 1.0) };
        }
        quad(m, mx, b, gl_layer, [a, a, a, a], [0.0, 1.0, 1.0, 0.0], opaque);
        if srgb {
            unsafe { host_gl(m).Uniform1f(us, 0.0) };
        }
    } else if is_gl_layer(m, s.layer) {
    } else if let Some((tex, r, natural)) = content(m, v, s) {
        let stretch = super::view::content_stretch(m, v);
        if s.content_mode == 0 && natural != (r.w, r.h) && stretch != super::view::FULL_STRETCH {
            for (piece, uv) in stretch_slices(r, natural, stretch) {
                quad(m, mx, piece, tex, [a, a, a, a], uv, false);
            }
        } else {
            let uv = super::layer::contents_uv(super::layer::contents_rect_of(m, s.layer));
            quad(m, mx, r, tex, [a, a, a, a], uv, false);
        }
    }
}

fn draw_border(m: &mut Machine, mx: &Affine, b: Rect, g: &super::layer::Geom, a: f32) {
    if g.border_width <= 0.0 || g.border_color == NIL {
        return;
    }
    let c = super::color::color_of(m, g.border_color);
    if c.a <= 0.0 {
        return;
    }
    let w = g.border_width.min(b.w / 2.0).min(b.h / 2.0);
    let white = m.fw.uikit.compositor.white;
    let col = premultiplied(&c, a);
    let uv = [0.0, 0.0, 1.0, 1.0];
    quad(m, mx, Rect::new(b.x, b.y, b.w, w), white, col, uv, false);
    quad(m, mx, Rect::new(b.x, b.y + b.h - w, b.w, w), white, col, uv, false);
    quad(m, mx, Rect::new(b.x, b.y + w, w, b.h - 2.0 * w), white, col, uv, false);
    quad(m, mx, Rect::new(b.x + b.w - w, b.y + w, w, b.h - 2.0 * w), white, col, uv, false);
}

pub fn invalidate_layer(m: &mut Machine, layer: Id) {
    m.fw.uikit.compositor.dirty_layers.insert(layer);
}

fn gradient_texture(m: &mut Machine, layer: Id, g: &super::layer::Gradient, b: Rect) -> Option<u32> {
    let s = super::raster_scale(b.w, b.h);
    let w = ((b.w * s).ceil() as u32).clamp(1, 1024);
    let h = ((b.h * s).ceil() as u32).clamp(1, 1024);
    if let Some((tex, gen, cw, ch)) = m.fw.uikit.compositor.gradients.get(&layer).copied() {
        if gen == g.generation && cw == w && ch == h {
            return Some(tex);
        }
    }
    let straight = gradient_pixels(m, g, w, h)?;
    let rgba: Vec<u8> = straight
        .chunks_exact(4)
        .flat_map(|p| {
            let f = |x: u8| ((x as u32 * p[3] as u32 + 127) / 255) as u8;
            [f(p[0]), f(p[1]), f(p[2]), p[3]]
        })
        .collect();
    let old = m.fw.uikit.compositor.gradients.get(&layer).map(|x| x.0).unwrap_or(0);
    let gl = host_gl(m);
    let mut t = old;
    unsafe {
        if t == 0 {
            t = appemulon_host::reserved_texture(gl);
        }
        gl.BindTexture(gl::TEXTURE_2D, t);
        gl.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr().cast());
        set_filters(gl);
    }
    m.fw.uikit.compositor.gradients.insert(layer, (t, g.generation, w, h));
    Some(t)
}

pub fn gradient_pixels(m: &mut Machine, g: &super::layer::Gradient, w: u32, h: u32) -> Option<Vec<u8>> {
    let mut stops = super::layer::gradient_stops(m, g);
    if stops.is_empty() {
        return None;
    }
    stops.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (sx, sy, ex, ey) = (g.start.x, g.start.y, g.end.x, g.end.y);
    let (dx, dy) = (ex - sx, ey - sy);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for j in 0..h {
        for i in 0..w {
            let u = (i as f32 + 0.5) / w as f32;
            let v = (j as f32 + 0.5) / h as f32;
            let t = (((u - sx) * dx + (v - sy) * dy) / len2).clamp(0.0, 1.0);
            let c = if t <= stops[0].0 {
                stops[0].1
            } else if t >= stops[stops.len() - 1].0 {
                stops[stops.len() - 1].1
            } else {
                let k = stops.windows(2).position(|p| t >= p[0].0 && t <= p[1].0).unwrap_or(0);
                let (t0, c0) = stops[k];
                let (t1, c1) = stops[k + 1];
                let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
                [c0[0] + (c1[0] - c0[0]) * f, c0[1] + (c1[1] - c0[1]) * f, c0[2] + (c1[2] - c0[2]) * f, c0[3] + (c1[3] - c0[3]) * f]
            };
            let o = ((j * w + i) * 4) as usize;
            for k in 0..4 {
                rgba[o + k] = (c[k].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }
    Some(rgba)
}

pub fn gl_layer_pixels(m: &mut Machine, layer: Id) -> Option<(Vec<u8>, u32, u32)> {
    let (fbo, w, h) = m.fw.uikit.compositor.gl_layers.get(&layer).map(|l| (l.fbo, l.w, l.h))?;
    if m.fw.uikit.host.is_none() || w <= 0 || h <= 0 {
        return None;
    }
    let g = host_gl(m);
    let saved = save(g);
    let row = (w * 4) as usize;
    let mut px = vec![0u8; row * h as usize];
    unsafe {
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, fbo);
        g.ReadPixels(0, 0, w, h, gl::RGBA, gl::UNSIGNED_BYTE, px.as_mut_ptr().cast());
    }
    restore(g, &saved);
    let mut out = Vec::with_capacity(px.len());
    for line in px.chunks_exact(row).rev() {
        out.extend_from_slice(line);
    }
    Some((out, w as u32, h as u32))
}

fn layer_image_texture(m: &mut Machine, layer: Id, img: Id, b: Rect) -> Option<u32> {
    if let Some(t) = m.fw.uikit.compositor.views.get(&layer).filter(|c| c.source == img).map(|c| c.tex) {
        return Some(t);
    }
    let (iw, ih) = cg::image_of(m, img).map(|i| (i.width, i.height))?;
    let rgba: Vec<u8> = cg::image_of(m, img)
        .map(|i| {
            i.rgba
                .chunks_exact(4)
                .flat_map(|p| {
                    let a = if i.has_alpha { p[3] as u32 } else { 255 };
                    let f = |x: u8| ((x as u32 * a + 127) / 255) as u8;
                    [f(p[0]), f(p[1]), f(p[2]), a as u8]
                })
                .collect()
        })
        .unwrap_or_default();
    if iw == 0 || ih == 0 || rgba.len() < (iw * ih * 4) as usize {
        return None;
    }
    Some(upload(m, layer, &rgba, iw, ih, img, (b.w, b.h)))
}

fn custom_layer_texture(m: &mut Machine, layer: Id, b: Rect) -> Option<u32> {
    let delegate = super::layer::geom(m, layer).map(|g| g.delegate).unwrap_or(NIL);
    let own = objc::responds_to(m, layer, "drawInContext:");
    let del = delegate != NIL && objc::responds_to(m, delegate, "drawLayer:inContext:");
    if !own && !del {
        return None;
    }
    let dirty = m.fw.uikit.compositor.dirty_layers.remove(&layer);
    let cached = m.fw.uikit.compositor.views.get(&layer).filter(|c| c.source == NIL).map(|c| (c.tex, c.size));
    let redraw_on_resize = super::layer::geom(m, layer).is_some_and(|g| g.needs_display_on_bounds);
    if let Some((t, sz)) = cached {
        if !dirty && (sz == (b.w, b.h) || !redraw_on_resize) {
            return Some(t);
        }
    }
    let scale = super::raster_scale(b.w, b.h);
    let w = (b.w * scale).ceil();
    let h = (b.h * scale).ceil();
    if w < 1.0 || h < 1.0 || w > 4096.0 || h > 4096.0 {
        return None;
    }
    let ctx = cg::new_bitmap_context(m, w as u32, h as u32);
    cg::set_ctm(m, ctx, Affine { a: scale, b: 0.0, c: 0.0, d: -scale, tx: -scale * b.x, ty: h + scale * b.y });
    m.fw.uikit.graphics_stack.push(ctx);
    if own {
        objc::msg(m, layer, "drawInContext:", &[ctx]);
    } else {
        objc::msg(m, delegate, "drawLayer:inContext:", &[layer, ctx]);
    }
    if let Some(pos) = m.fw.uikit.graphics_stack.iter().rposition(|c| *c == ctx) {
        m.fw.uikit.graphics_stack.remove(pos);
    }
    let out = cg::context_premultiplied_rgba(m, ctx);
    objc::release(m, ctx);
    let (rgba, pw, ph) = out?;
    Some(upload(m, layer, &rgba, pw, ph, NIL, (b.w, b.h)))
}

fn draw_layer(m: &mut Machine, layer: Id, parent: &Affine, alpha: f32, clip: Option<[i32; 4]>, px: (f32, f32), depth: u32) {
    if depth > 32 {
        return;
    }
    let Some(mut g) = super::layer::geom(m, layer).cloned() else {
        return;
    };
    super::quartz::apply(m, layer, &mut g);
    if g.hidden {
        return;
    }
    let a = alpha * g.opacity.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let b = g.bounds;
    let local = Affine::translate(-(b.x + g.anchor.x * b.w), -(b.y + g.anchor.y * b.h)).concat(&g.transform).concat(&Affine::translate(g.position.x, g.position.y));
    let mx = local.concat(parent);
    apply_clip(m, clip);
    let group = if g.opacity < 1.0 && !g.sublayers.is_empty() && super::layer::allows_group_opacity(m, layer) { begin_group(m, clip, px) } else { None };
    let outer_alpha = a;
    let a = if group.is_some() { 1.0 } else { a };
    let facing = g.double_sided || mx.a * mx.d - mx.b * mx.c >= 0.0;
    if facing {
        draw_layer_content(m, layer, &g, &mx, a, clip);
    }
    let child_clip = if g.masks { Some(intersect(clip, pixel_bbox(m, &mx, b, px))) } else { clip };
    let mx = match super::layer::sublayer_affine(b, g.anchor, &g.sublayer_transform) {
        Some(st) => st.concat(&mx),
        None => mx,
    };
    let mut subs: Vec<(Id, f32)> = Vec::new();
    for (l, _) in &g.sublayers {
        let z = super::layer::geom(m, *l).map(|x| x.z).unwrap_or(0.0);
        subs.push((*l, z));
    }
    subs.sort_by(|x, y| x.1.total_cmp(&y.1));
    let draw_subs = |m: &mut Machine, mx: &Affine| {
        for (l, _) in &subs {
            draw_layer(m, *l, mx, a, child_clip, px, depth + 1);
        }
    };
    match super::replicator::instances(m, layer, b) {
        Some(r) => replicate(m, &r, &mx, draw_subs),
        None => draw_subs(m, &mx),
    }
    if let Some(gr) = group {
        end_group(m, gr, outer_alpha, clip, px);
    }
}

fn draw_layer_content(m: &mut Machine, layer: Id, g: &super::layer::Geom, mx: &Affine, a: f32, clip: Option<[i32; 4]>) {
    let b = g.bounds;
    let white = m.fw.uikit.compositor.white;
    if g.background != NIL {
        let c = super::color::color_of(m, g.background);
        if c.a > 0.0 {
            quad(m, mx, b, white, premultiplied(&c, a), [0.0, 0.0, 1.0, 1.0], false);
        }
    }
    if let Some(gr) = &g.gradient {
        if let Some(tex) = gradient_texture(m, layer, gr, b) {
            apply_clip(m, clip);
            quad(m, mx, b, tex, [a, a, a, a], [0.0, 0.0, 1.0, 1.0], false);
        }
    }
    if let Some((tex, w, h, mode)) = m.fw.uikit.compositor.videos.get(&layer).copied() {
        apply_clip(m, clip);
        quad(m, mx, content_rect(mode, b, w as f32, h as f32), tex, [a, a, a, a], [0.0, 0.0, 1.0, 1.0], true);
    }
    let contents = m.objc.host::<LayerData>(layer).map(|l| l.contents).unwrap_or(NIL);
    let uv = super::layer::contents_uv(g.contents_rect);
    if contents != NIL {
        if let Some(tex) = layer_image_texture(m, layer, contents, b) {
            apply_clip(m, clip);
            let r = gravity_rect(m, layer, contents, b);
            apply_layer_filters(m, layer, tex);
            quad(m, mx, r, tex, [a, a, a, a], uv, false);
        }
    } else if let Some(tex) = custom_layer_texture(m, layer, b) {
        apply_clip(m, clip);
        quad(m, mx, b, tex, [a, a, a, a], uv, false);
    }
    apply_clip(m, clip);
    super::emitter::draw(m, layer, mx, a);
    draw_border(m, mx, b, g, a);
}

fn apply_layer_filters(m: &mut Machine, layer: Id, tex: u32) {
    let (min, mag) = super::layer::geom(m, layer).map(|g| (g.min_filter, g.mag_filter)).unwrap_or((NIL, NIL));
    let nearest = |m: &mut Machine, f: Id| f != NIL && crate::foundation::string::to_rust(m, f) == "nearest";
    let min_n = nearest(m, min);
    let mag_n = nearest(m, mag);
    let g = host_gl(m);
    unsafe {
        let mut prev = 0i32;
        g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut prev);
        g.BindTexture(gl::TEXTURE_2D, tex);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, if min_n { gl::NEAREST } else { gl::LINEAR } as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, if mag_n { gl::NEAREST } else { gl::LINEAR } as i32);
        g.BindTexture(gl::TEXTURE_2D, prev as u32);
    }
}

pub fn gravity_rect(m: &mut Machine, layer: Id, img: Id, b: Rect) -> Rect {
    let gravity = super::layer::geom(m, layer).map(|g| g.gravity).unwrap_or(NIL);
    let scale = m.objc.host::<LayerData>(layer).map(|l| l.contents_scale.max(0.01)).unwrap_or(1.0);
    if gravity == NIL {
        return b;
    }
    let mode = match crate::foundation::string::to_rust(m, gravity).as_str() {
        "resizeAspect" => 1,
        "resizeAspectFill" => 2,
        "center" => 4,
        "top" => 6,
        "bottom" => 5,
        "left" => 7,
        "right" => 8,
        "topLeft" => 11,
        "topRight" => 12,
        "bottomLeft" => 9,
        "bottomRight" => 10,
        _ => 0,
    };
    if mode == 0 {
        return b;
    }
    let Some((iw, ih)) = cg::image_of(m, img).map(|i| (i.width as f32 / scale, i.height as f32 / scale)) else {
        return b;
    };
    let cr = super::layer::contents_rect_of(m, layer);
    content_rect(mode, b, iw * cr.w, ih * cr.h)
}

fn stretch_axis(start: f32, len: f32, natural: f32, s0: f32, slen: f32) -> Vec<(f32, f32, f32, f32)> {
    let s0 = s0.clamp(0.0, 1.0);
    let s1 = (s0 + slen.max(0.0)).min(1.0);
    let (mut lead, mut trail) = (s0 * natural, (1.0 - s1) * natural);
    let fixed = lead + trail;
    if fixed > len && fixed > 0.0 {
        lead *= len / fixed;
        trail *= len / fixed;
    }
    let mid = (len - lead - trail).max(0.0);
    [(start, lead, 0.0, s0), (start + lead, mid, s0, s1), (start + lead + mid, trail, s1, 1.0)].into_iter().filter(|p| p.1 > 0.0).collect()
}

pub fn stretch_slices(dest: Rect, natural: (f32, f32), stretch: Rect) -> Vec<(Rect, [f32; 4])> {
    let cols = stretch_axis(dest.x, dest.w, natural.0, stretch.x, stretch.w);
    let rows = stretch_axis(dest.y, dest.h, natural.1, stretch.y, stretch.h);
    let mut out = Vec::new();
    for (y, h, v0, v1) in &rows {
        for (x, w, u0, u1) in &cols {
            out.push((Rect::new(*x, *y, *w, *h), [*u0, *v0, *u1, *v1]));
        }
    }
    out
}

pub fn content_rect(mode: i32, b: Rect, iw: f32, ih: f32) -> Rect {
    let cx = b.x + (b.w - iw) / 2.0;
    let cy = b.y + (b.h - ih) / 2.0;
    let right = b.x + b.w - iw;
    let bottom = b.y + b.h - ih;
    match mode {
        1 | 2 if iw > 0.0 && ih > 0.0 => {
            let s = if mode == 1 { (b.w / iw).min(b.h / ih) } else { (b.w / iw).max(b.h / ih) };
            let (w, h) = (iw * s, ih * s);
            Rect::new(b.x + (b.w - w) / 2.0, b.y + (b.h - h) / 2.0, w, h)
        }
        4 => Rect::new(cx, cy, iw, ih),
        5 => Rect::new(cx, b.y, iw, ih),
        6 => Rect::new(cx, bottom, iw, ih),
        7 => Rect::new(b.x, cy, iw, ih),
        8 => Rect::new(right, cy, iw, ih),
        9 => Rect::new(b.x, b.y, iw, ih),
        10 => Rect::new(right, b.y, iw, ih),
        11 => Rect::new(b.x, bottom, iw, ih),
        12 => Rect::new(right, bottom, iw, ih),
        _ => b,
    }
}

fn upload(m: &mut Machine, v: Id, rgba: &[u8], w: u32, h: u32, source: Id, size: (f32, f32)) -> u32 {
    let existing = m.fw.uikit.compositor.views.get(&v).map(|c| (c.tex, c.w, c.h));
    let g = host_gl(m);
    let tex = unsafe {
        match existing {
            Some((t, cw, ch)) if cw == w && ch == h => {
                g.BindTexture(gl::TEXTURE_2D, t);
                g.TexSubImage2D(gl::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr().cast());
                t
            }
            other => {
                let mut t = other.map(|x| x.0).unwrap_or(0);
                if t == 0 {
                    t = appemulon_host::reserved_texture(g);
                }
                g.BindTexture(gl::TEXTURE_2D, t);
                g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr().cast());
                set_filters(g);
                t
            }
        }
    };
    m.fw.uikit.compositor.views.insert(v, Content { tex, w, h, source, size });
    tex
}

fn template_tint(m: &Machine, v: Id, img: Id) -> Option<ColorData> {
    (super::image::rendering_mode_of(m, img) == super::image::RENDERING_ALWAYS_TEMPLATE).then(|| super::tint::effective_color(m, v))
}

fn displayed_image(m: &mut Machine, v: Id, layer: Id) -> Option<(Id, f32)> {
    if let Some(img) = super::imageview::displayed_image(m, v) {
        let ui = super::image::cg_and_scale(m, img)?;
        if let Some(c) = template_tint(m, v, img) {
            return Some((super::image::template_cg(m, img, c)?, ui.1));
        }
        return Some(ui);
    }
    let l = m.objc.host::<LayerData>(layer)?;
    if l.contents == NIL {
        return None;
    }
    Some((l.contents, l.contents_scale.max(0.01)))
}

pub fn is_gl_layer(m: &mut Machine, layer: Id) -> bool {
    if layer == NIL {
        return false;
    }
    let eagl = objc::class_named(m, "CAEAGLLayer");
    let cls = objc::isa(m, layer);
    m.objc.is_subclass(cls, eagl)
}

fn remember_view_draw_imp(m: &mut Machine) {
    if m.fw.uikit.compositor.view_draw_imp == 0 {
        let cls = objc::class_named(m, "UIView");
        let s = objc::sel(m, "drawRect:");
        m.fw.uikit.compositor.view_draw_imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    }
}

pub fn draws(m: &mut Machine, v: Id) -> bool {
    remember_view_draw_imp(m);
    let cls = objc::isa(m, v);
    let s = objc::sel(m, "drawRect:");
    let imp = m.objc.lookup_imp(cls, s).unwrap_or(0);
    imp != 0 && imp != m.fw.uikit.compositor.view_draw_imp
}

fn content(m: &mut Machine, v: Id, s: &Snapshot) -> Option<(u32, Rect, (f32, f32))> {
    let b = s.bounds;
    if s.content_mode == 0 {
        if let Some(ui) = super::imageview::displayed_image(m, v).filter(|i| super::image::caps_of(m, *i).is_some()) {
            let tint = template_tint(m, v, ui);
            let key = match tint {
                Some(c) => super::image::template_cg(m, ui, c).unwrap_or(ui),
                None => ui,
            };
            let cached = m.fw.uikit.compositor.views.get(&v).filter(|c| c.source == key && c.size == (b.w, b.h)).map(|c| c.tex);
            if let Some(t) = cached {
                return Some((t, b, (b.w, b.h)));
            }
            let px = super::raster_scale(b.w, b.h);
            let mut d = super::image::stretched(m, ui, (b.w * px).round().max(1.0) as u32, (b.h * px).round().max(1.0) as u32)?;
            if let Some(c) = tint {
                super::image::tint_pixels(&mut d.rgba, d.has_alpha, super::image::color_bytes(c));
                d.has_alpha = true;
            }
            let rgba: Vec<u8> = d
                .rgba
                .chunks_exact(4)
                .flat_map(|p| {
                    let a = if d.has_alpha { p[3] as u32 } else { 255 };
                    let f = |x: u8| ((x as u32 * a + 127) / 255) as u8;
                    [f(p[0]), f(p[1]), f(p[2]), a as u8]
                })
                .collect();
            let tex = upload(m, v, &rgba, d.width, d.height, key, (b.w, b.h));
            return Some((tex, b, (b.w, b.h)));
        }
    }
    if let Some((img, scale)) = displayed_image(m, v, s.layer) {
        let (iw, ih) = cg::image_of(m, img).map(|i| (i.width, i.height))?;
        let cached = m.fw.uikit.compositor.views.get(&v).filter(|c| c.source == img).map(|c| c.tex);
        let tex = match cached {
            Some(t) => t,
            None => {
                let rgba: Vec<u8> = cg::image_of(m, img)
                    .map(|i| {
                        i.rgba
                            .chunks_exact(4)
                            .flat_map(|p| {
                                let a = if i.has_alpha { p[3] as u32 } else { 255 };
                                let f = |x: u8| ((x as u32 * a + 127) / 255) as u8;
                                [f(p[0]), f(p[1]), f(p[2]), a as u8]
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if rgba.len() < (iw * ih * 4) as usize || iw == 0 || ih == 0 {
                    return None;
                }
                upload(m, v, &rgba, iw, ih, img, (b.w, b.h))
            }
        };
        let cr = super::layer::contents_rect_of(m, s.layer);
        let natural = (iw as f32 / scale * cr.w, ih as f32 / scale * cr.h);
        return Some((tex, content_rect(s.content_mode, b, natural.0, natural.1), natural));
    }
    if !draws(m, v) {
        return None;
    }
    let needs = m.objc.host::<ViewData>(v).map(|d| d.needs_display).unwrap_or(false);
    let cached = m.fw.uikit.compositor.views.get(&v).filter(|c| c.source == NIL).map(|c| (c.tex, c.size));
    let resized = cached.is_some_and(|(_, sz)| s.content_mode == 3 && (sz.0 != b.w || sz.1 != b.h));
    let (tex, natural) = match cached {
        Some((t, size)) if !needs && !resized => (t, size),
        _ => {
            let (rgba, w, h) = render_drawn(m, v, b)?;
            (upload(m, v, &rgba, w, h, NIL, (b.w, b.h)), (b.w, b.h))
        }
    };
    Some((tex, b, natural))
}

fn render_drawn(m: &mut Machine, v: Id, b: Rect) -> Option<(Vec<u8>, u32, u32)> {
    if let Some(d) = m.objc.host_mut::<ViewData>(v) {
        d.needs_display = false;
    }
    let scale = super::raster_scale(b.w, b.h);
    let w = (b.w * scale).ceil();
    let h = (b.h * scale).ceil();
    if w < 1.0 || h < 1.0 || w > 4096.0 || h > 4096.0 {
        return None;
    }
    let ctx = cg::new_bitmap_context(m, w as u32, h as u32);
    cg::set_ctm(m, ctx, Affine { a: scale, b: 0.0, c: 0.0, d: -scale, tx: -scale * b.x, ty: h + scale * b.y });
    m.fw.uikit.graphics_stack.push(ctx);
    objc::msg(m, v, "drawRect:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
    if let Some(pos) = m.fw.uikit.graphics_stack.iter().rposition(|c| *c == ctx) {
        m.fw.uikit.graphics_stack.remove(pos);
    }
    let out = cg::context_premultiplied_rgba(m, ctx);
    objc::release(m, ctx);
    out
}

fn pattern(m: &mut Machine, color: Id) -> Option<(u32, f32, f32)> {
    if let Some(p) = m.fw.uikit.compositor.patterns.get(&color) {
        return Some(*p);
    }
    let img = m.objc.host::<super::color::PatternColor>(color)?.image;
    let (cgi, scale) = m.objc.host::<super::image::UIImageData>(img).map(|d| (d.cg, d.scale))?;
    let i = cg::image_of(m, cgi)?;
    let (w, h) = (i.width, i.height);
    if w == 0 || h == 0 || i.rgba.len() < (w * h * 4) as usize {
        return None;
    }
    let rgba: Vec<u8> = i
        .rgba
        .chunks_exact(4)
        .flat_map(|p| {
            let a = if i.has_alpha { p[3] as u32 } else { 255 };
            let f = |x: u8| ((x as u32 * a + 127) / 255) as u8;
            [f(p[0]), f(p[1]), f(p[2]), a as u8]
        })
        .collect();
    let g = host_gl(m);
    let t;
    unsafe {
        t = appemulon_host::reserved_texture(g);
        g.BindTexture(gl::TEXTURE_2D, t);
        g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr().cast());
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::REPEAT as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::REPEAT as i32);
    }
    let s = if scale > 0.0 { scale } else { 1.0 };
    let r = (t, w as f32 / s, h as f32 / s);
    m.fw.uikit.compositor.patterns.insert(color, r);
    Some(r)
}

pub fn set_video_frame(m: &mut Machine, v: Id, rgba: &[u8], w: u32, h: u32, mode: i32) {
    if m.fw.uikit.host.is_none() || rgba.len() < (w * h * 4) as usize {
        return;
    }
    let existing = m.fw.uikit.compositor.videos.get(&v).copied();
    let g = host_gl(m);
    let tex = unsafe {
        match existing {
            Some((t, cw, ch, _)) if cw == w && ch == h => {
                g.BindTexture(gl::TEXTURE_2D, t);
                g.TexSubImage2D(gl::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr().cast());
                t
            }
            other => {
                let mut t = other.map(|x| x.0).unwrap_or(0);
                if t == 0 {
                    t = appemulon_host::reserved_texture(g);
                }
                g.BindTexture(gl::TEXTURE_2D, t);
                g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, rgba.as_ptr().cast());
                set_filters(g);
                t
            }
        }
    };
    m.fw.uikit.compositor.videos.insert(v, (tex, w, h, mode));
}

pub fn forget_video(m: &mut Machine, v: Id) {
    if let Some((t, _, _, _)) = m.fw.uikit.compositor.videos.remove(&v) {
        if m.fw.uikit.host.is_some() {
            unsafe { host_gl(m).DeleteTextures(1, &t) };
        }
    }
}

pub fn forget_pattern(m: &mut Machine, color: Id) {
    if let Some((t, _, _)) = m.fw.uikit.compositor.patterns.remove(&color) {
        if m.fw.uikit.host.is_some() {
            unsafe { host_gl(m).DeleteTextures(1, &t) };
        }
    }
}

pub fn contents_replaced(m: &mut Machine, layer: Id) {
    if let Some(c) = m.fw.uikit.compositor.views.get_mut(&layer) {
        c.source = u32::MAX;
    }
}

pub fn forget_view(m: &mut Machine, v: Id) {
    forget_video(m, v);
    if let Some(c) = m.fw.uikit.compositor.views.remove(&v) {
        if m.fw.uikit.host.is_some() {
            unsafe { host_gl(m).DeleteTextures(1, &c.tex) };
        }
    }
}

pub fn forget_layer(m: &mut Machine, layer: Id) {
    m.fw.uikit.compositor.dirty_layers.remove(&layer);
    if let Some((t, _, _, _)) = m.fw.uikit.compositor.gradients.remove(&layer) {
        if m.fw.uikit.host.is_some() {
            unsafe { host_gl(m).DeleteTextures(1, &t) };
        }
    }
    forget_view(m, layer);
    m.fw.uikit.compositor.rb_layer.retain(|_, l| *l != layer);
    if let Some(l) = m.fw.uikit.compositor.gl_layers.remove(&layer) {
        if m.fw.uikit.host.is_some() {
            let g = host_gl(m);
            unsafe {
                g.DeleteTextures(1, &l.tex);
                g.DeleteFramebuffers(1, &l.fbo);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_stretch_is_one_slice() {
        let s = stretch_slices(Rect::new(0.0, 0.0, 200.0, 50.0), (20.0, 10.0), Rect::new(0.0, 0.0, 1.0, 1.0));
        assert_eq!(s, vec![(Rect::new(0.0, 0.0, 200.0, 50.0), [0.0, 0.0, 1.0, 1.0])]);
    }

    #[test]
    fn centre_stretch_keeps_the_edges() {
        let s = stretch_slices(Rect::new(0.0, 0.0, 100.0, 10.0), (20.0, 10.0), Rect::new(0.5, 0.0, 0.0, 1.0));
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], (Rect::new(0.0, 0.0, 10.0, 10.0), [0.0, 0.0, 0.5, 1.0]));
        assert_eq!(s[1], (Rect::new(10.0, 0.0, 80.0, 10.0), [0.5, 0.0, 0.5, 1.0]));
        assert_eq!(s[2], (Rect::new(90.0, 0.0, 10.0, 10.0), [0.5, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn edges_shrink_when_the_view_is_smaller() {
        let s = stretch_slices(Rect::new(0.0, 0.0, 10.0, 10.0), (20.0, 10.0), Rect::new(0.5, 0.0, 0.0, 1.0));
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].0, Rect::new(0.0, 0.0, 5.0, 10.0));
        assert_eq!(s[1].0, Rect::new(5.0, 0.0, 5.0, 10.0));
    }

    #[test]
    fn replication_accumulates_the_step_tint_and_delay() {
        let mut b = crate::testbench::Bench::new();
        let r = super::super::replicator::Instances {
            count: 3,
            step: Affine::translate(10.0, 0.0),
            delay: 0.5,
            color: [1.0, 1.0, 1.0, 1.0],
            offsets: [0.0, -0.5, 0.0, -0.25],
        };
        let mut seen = Vec::new();
        replicate(&mut b.m, &r, &Affine::translate(0.0, 7.0), |m, mx| {
            let c = &m.fw.uikit.compositor;
            seen.push((mx.apply(0.0, 0.0), c.tint, c.time_shift));
        });
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0], ((0.0, 7.0), Some([1.0, 1.0, 1.0, 1.0]), 0.0));
        assert_eq!(seen[1].0, (10.0, 7.0));
        assert_eq!(seen[1].2, 0.5);
        assert_eq!(seen[2].0, (20.0, 7.0));
        assert_eq!(seen[2].1, Some([0.5, 0.0, 0.5, 0.5]));
        assert_eq!(seen[2].2, 1.0);
        assert_eq!(b.m.fw.uikit.compositor.tint, None);
        assert_eq!(time_shift(&b.m), 0.0);
    }

    #[test]
    fn drawn_bounds_cover_every_tracked_quad() {
        let c = Compositor::default();
        let quad_at = |x0: f32, y0: f32, x1: f32, y1: f32| [x0, y0, 0.0, 0.0, x1, y0, 0.0, 0.0, x0, y1, 0.0, 0.0, x1, y1, 0.0, 0.0];
        track(&c, &quad_at(-0.5, -0.5, 0.0, 0.0));
        track(&c, &quad_at(0.25, -0.75, 0.5, 0.1));
        assert_eq!(c.drawn.get(), Some([-0.5, -0.75, 0.5, 0.1]));
    }
}

mod draw;
mod eagl;
mod es1;
mod es1_shader;
mod pvrtc;
mod query;
mod scale;
mod sso;
mod watch;
pub use watch::ScreenWatch;
pub(crate) mod tex;

use crate::frameworks::DataFn;
use crate::objc::ClassTemplate;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;
use appemulon_host::gl::types::*;
use std::collections::HashMap;

pub use draw::Attrib;
pub use eagl::capture as capture_frame;
pub use scale::{render_scale, set_drawable_viewport, set_render_scale, MAX_RENDER_SCALE};

pub const ES1: u32 = 1;
pub const ES2: u32 = 2;
pub const MAX_ATTRIBS: usize = 16;
pub const MAX_UNITS: usize = 8;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Vao {
    pub attribs: [Attrib; MAX_ATTRIBS],
    pub element_buffer: u32,
}

impl Default for Vao {
    fn default() -> Self {
        Vao { attribs: [Attrib::default(); MAX_ATTRIBS], element_buffer: 0 }
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Mapped {
    pub ptr: GuestPtr,
    pub size: u32,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RangeMap {
    pub ptr: GuestPtr,
    pub offset: u32,
    pub length: u32,
    pub access: u32,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub last_vsync: f64,
    pub array_buffer: u32,
    pub vao: u32,
    pub vaos: HashMap<u32, Vao>,
    #[serde(skip)]
    pub syncs: HashMap<u32, usize>,
    #[serde(skip)]
    pub next_sync: u32,
    #[serde(skip)]
    pub stream_vbo: u32,
    #[serde(skip)]
    pub stream_ibo: u32,
    pub unpack_alignment: i32,
    pub rb_attachment: HashMap<u32, u32>,
    pub rb_size: HashMap<u32, (i32, i32)>,
    pub strings: HashMap<(u32, u32), GuestPtr>,
    pub current_context: u32,
    pub api: u32,
    pub active_unit: usize,
    pub bound_2d: [u32; MAX_UNITS],
    pub textures: HashMap<u32, tex::TexInfo>,
    pub mapped: HashMap<u32, Mapped>,
    pub shadows: HashMap<u32, Mapped>,
    pub error: u32,
    pub es1: HashMap<u32, Box<es1::Es1>>,
    pub live_context: u32,
    pub snapshots: HashMap<u32, Snapshot>,
    pub viewport: Option<[i32; 4]>,
    pub scissor: Option<[i32; 4]>,
    pub draw_scale: i32,
    pub objects: Objects,
    pub links: HashMap<u32, LinkRecord>,
    #[serde(default)]
    pub program: u32,
    #[serde(default)]
    pub sso: sso::Sso,
    #[serde(default)]
    pub ranges: HashMap<u32, RangeMap>,
    #[serde(default)]
    pub samplers: HashMap<u32, u32>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    #[default]
    Texture,
    Buffer,
    Framebuffer,
    Renderbuffer,
    VertexArray,
    Program,
    Shader,
    Query,
    TransformFeedback,
    Sampler,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Objects {
    pub names: std::collections::BTreeMap<Kind, std::collections::BTreeSet<u32>>,
}

impl Objects {
    pub fn of(&self, k: Kind) -> Vec<u32> {
        self.names.get(&k).map(|s| s.iter().copied().collect()).unwrap_or_default()
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct LinkRecord {
    pub shaders: Vec<(u32, String)>,
    pub attribs: Vec<(String, u32)>,
}

pub fn track(m: &mut Machine, k: Kind, name: u32) {
    if name != 0 {
        m.fw.gles.objects.names.entry(k).or_default().insert(name);
    }
}

pub fn untrack(m: &mut Machine, k: Kind, name: u32) {
    if let Some(s) = m.fw.gles.objects.names.get_mut(&k) {
        s.remove(&name);
    }
    if k == Kind::Program {
        m.fw.gles.links.remove(&name);
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    array_buffer: u32,
    vao: u32,
    active_unit: usize,
    bound_2d: [u32; MAX_UNITS],
    unpack_alignment: i32,
    framebuffer: i32,
    renderbuffer: i32,
    program: i32,
    viewport: [i32; 4],
    guest_viewport: Option<[i32; 4]>,
    guest_scissor: Option<[i32; 4]>,
    #[serde(default)]
    pipeline: u32,
    #[serde(default)]
    samplers: HashMap<u32, u32>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Snapshot { array_buffer: 0, vao: 0, active_unit: 0, bound_2d: [0; MAX_UNITS], unpack_alignment: 4, framebuffer: 0, renderbuffer: 0, program: 0, viewport: [0, 0, 0, 0], guest_viewport: None, guest_scissor: None, pipeline: 0, samplers: HashMap::new() }
    }
}

fn save_snapshot(m: &Machine) -> Snapshot {
    let g = host_gl(m);
    let mut fb = 0;
    let mut rb = 0;
    let mut prog = 0;
    let mut vp = [0i32; 4];
    unsafe {
        g.GetIntegerv(gl::FRAMEBUFFER_BINDING, &mut fb);
        g.GetIntegerv(gl::RENDERBUFFER_BINDING, &mut rb);
        g.GetIntegerv(gl::CURRENT_PROGRAM, &mut prog);
        g.GetIntegerv(gl::VIEWPORT, vp.as_mut_ptr());
    }
    let st = &m.fw.gles;
    Snapshot { array_buffer: st.array_buffer, vao: st.vao, active_unit: st.active_unit, bound_2d: st.bound_2d, unpack_alignment: st.unpack_alignment, framebuffer: fb, renderbuffer: rb, program: prog, viewport: vp, guest_viewport: st.viewport, guest_scissor: st.scissor, pipeline: st.sso.bound, samplers: st.samplers.clone() }
}

fn restore_snapshot(m: &mut Machine, s: &Snapshot) {
    {
        let mut units: Vec<u32> = m.fw.gles.samplers.keys().chain(s.samplers.keys()).copied().collect();
        units.sort_unstable();
        units.dedup();
        let g = host_gl(m);
        unsafe {
            for u in units {
                g.BindSampler(u, s.samplers.get(&u).copied().unwrap_or(0));
            }
            g.BindVertexArray(s.vao);
            g.BindBuffer(gl::ARRAY_BUFFER, s.array_buffer);
            for (i, t) in s.bound_2d.iter().enumerate() {
                g.ActiveTexture(gl::TEXTURE0 + i as u32);
                g.BindTexture(gl::TEXTURE_2D, *t);
            }
            g.ActiveTexture(gl::TEXTURE0 + s.active_unit as u32);
            g.PixelStorei(gl::UNPACK_ALIGNMENT, s.unpack_alignment);
            g.BindFramebuffer(gl::FRAMEBUFFER, s.framebuffer as u32);
            g.BindRenderbuffer(gl::RENDERBUFFER, s.renderbuffer as u32);
            g.UseProgram(s.program as u32);
            if s.viewport[2] > 0 && s.viewport[3] > 0 {
                g.Viewport(s.viewport[0], s.viewport[1], s.viewport[2], s.viewport[3]);
            }
        }
    }
    let st = &mut m.fw.gles;
    st.array_buffer = s.array_buffer;
    st.vao = s.vao;
    st.active_unit = s.active_unit;
    st.bound_2d = s.bound_2d;
    st.unpack_alignment = s.unpack_alignment;
    st.viewport = s.guest_viewport;
    st.scissor = s.guest_scissor;
    st.program = s.program as u32;
    st.sso.bound = s.pipeline;
    st.samplers = s.samplers.clone();
    scale::apply_draw_scale(m);
}

pub fn sync_context(m: &mut Machine) {
    let want = m.fw.gles.current_context;
    let live = m.fw.gles.live_context;
    if want == live || want == 0 {
        return;
    }
    if live != 0 {
        let snap = save_snapshot(m);
        m.fw.gles.snapshots.insert(live, snap);
    }
    let target = m.fw.gles.snapshots.remove(&want).unwrap_or_default();
    restore_snapshot(m, &target);
    m.fw.gles.live_context = want;
}

pub fn forget_context(m: &mut Machine, ctx: u32) {
    m.fw.gles.snapshots.remove(&ctx);
    if m.fw.gles.live_context == ctx {
        m.fw.gles.live_context = 0;
    }
}

impl State {
    pub fn vao_mut(&mut self) -> &mut Vao {
        self.vaos.entry(self.vao).or_default()
    }

    pub fn element_buffer(&self) -> u32 {
        self.vaos.get(&self.vao).map(|v| v.element_buffer).unwrap_or(0)
    }
}

pub fn host_gl(m: &Machine) -> &gl::Gles2 {
    match m.fw.uikit.host.as_ref() {
        Some(h) => &h.gl,
        None => m.crash("OpenGL ES call without a host GL context"),
    }
}

#[must_use]
pub fn require_context(m: &mut Machine) -> bool {
    if m.fw.gles.current_context == 0 {
        m.cpu.set_reg(0, 0);
        m.cpu.set_reg(1, 0);
        return false;
    }
    sync_context(m);
    true
}

pub fn set_error(m: &mut Machine, e: u32) {
    if m.fw.gles.error == 0 {
        m.fw.gles.error = e;
    }
}

pub fn is_es1(m: &Machine) -> bool {
    m.fw.gles.api == ES1
}

macro_rules! gl_fn {
    ($name:ident, ($($arg:ident : $t:ty),*), $call:ident) => {
        fn $name(m: &mut Machine) {
            let ($($arg,)*): ($($t,)*) = m.args();
            if !require_context(m) {
                return;
            }
            unsafe { host_gl(m).$call($($arg as _),*) };
        }
    };
}

macro_rules! gl_fn_ret {
    ($name:ident, ($($arg:ident : $t:ty),*), $call:ident) => {
        fn $name(m: &mut Machine) {
            let ($($arg,)*): ($($t,)*) = m.args();
            if !require_context(m) {
                return;
            }
            let r = unsafe { host_gl(m).$call($($arg as _),*) };
            m.ret_u32(r as u32);
        }
    };
}

gl_fn!(attach_shader, (p: u32, s: u32), AttachShader);
fn bind_renderbuffer(m: &mut Machine) {
    let (t, r): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindRenderbuffer(t, r) };
    track(m, Kind::Renderbuffer, r);
}
gl_fn!(blend_color, (r: f32, g: f32, b: f32, a: f32), BlendColor);
gl_fn!(blend_equation, (e: u32), BlendEquation);
gl_fn!(blend_equation_separate, (a: u32, b: u32), BlendEquationSeparate);
gl_fn!(blend_func, (s: u32, d: u32), BlendFunc);
gl_fn!(blend_func_separate, (a: u32, b: u32, c: u32, d: u32), BlendFuncSeparate);
gl_fn_ret!(check_framebuffer_status, (t: u32), CheckFramebufferStatus);
gl_fn!(clear, (mask: u32), Clear);
gl_fn!(clear_color, (r: f32, g: f32, b: f32, a: f32), ClearColor);
gl_fn!(clear_depthf, (d: f32), ClearDepthf);
gl_fn!(clear_stencil, (s: i32), ClearStencil);
gl_fn!(color_mask, (r: u8, g: u8, b: u8, a: u8), ColorMask);
gl_fn!(compile_shader, (s: u32), CompileShader);
fn create_program(m: &mut Machine) {
    if !require_context(m) {
        return;
    }
    let p = unsafe { host_gl(m).CreateProgram() };
    track(m, Kind::Program, p);
    m.ret_u32(p);
}

fn create_shader(m: &mut Machine) {
    let (t,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    let s = unsafe { host_gl(m).CreateShader(t) };
    track(m, Kind::Shader, s);
    m.ret_u32(s);
}
gl_fn!(cull_face, (mode: u32), CullFace);
fn delete_program(m: &mut Machine) {
    let (p,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).DeleteProgram(p) };
    if p != 0 && unsafe { host_gl(m).IsProgram(p) } == 0 {
        untrack(m, Kind::Program, p);
        sso::program_deleted(m, p);
    }
}

fn delete_shader(m: &mut Machine) {
    let (s,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).DeleteShader(s) };
    untrack(m, Kind::Shader, s);
}
gl_fn!(depth_func, (f: u32), DepthFunc);
gl_fn!(depth_mask, (f: u8), DepthMask);
gl_fn!(depth_rangef, (n: f32, f: f32), DepthRangef);
gl_fn!(detach_shader, (p: u32, s: u32), DetachShader);
gl_fn!(finish, (), Finish);
gl_fn!(flush, (), Flush);
gl_fn!(front_face, (mode: u32), FrontFace);
fn link_program(m: &mut Machine) {
    let (p,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if m.fw.gles.sso.is_separable(p) {
        sso::link_separable(m, p);
        return;
    }
    let g = host_gl(m);
    unsafe { g.LinkProgram(p) };
    let record = unsafe { link_record(g, p) };
    if let Some(r) = record {
        m.fw.gles.links.insert(p, r);
    }
}

unsafe fn link_record(g: &gl::Gles2, p: u32) -> Option<LinkRecord> {
    let mut linked = 0;
    g.GetProgramiv(p, gl::LINK_STATUS, &mut linked);
    if linked == 0 {
        return None;
    }
    let mut count = 0;
    g.GetProgramiv(p, gl::ATTACHED_SHADERS, &mut count);
    let mut names = vec![0u32; count.max(0) as usize];
    let mut got = 0;
    g.GetAttachedShaders(p, count, &mut got, names.as_mut_ptr());
    names.truncate(got.max(0) as usize);
    let mut shaders = Vec::new();
    for sh in names {
        let mut kind = 0;
        g.GetShaderiv(sh, gl::SHADER_TYPE, &mut kind);
        let mut len = 0;
        g.GetShaderiv(sh, gl::SHADER_SOURCE_LENGTH, &mut len);
        let mut buf = vec![0u8; len.max(1) as usize];
        let mut written = 0;
        g.GetShaderSource(sh, buf.len() as i32, &mut written, buf.as_mut_ptr().cast());
        buf.truncate(written.max(0) as usize);
        shaders.push((kind as u32, String::from_utf8_lossy(&buf).into_owned()));
    }
    let mut n = 0;
    g.GetProgramiv(p, gl::ACTIVE_ATTRIBUTES, &mut n);
    let mut max = 0;
    g.GetProgramiv(p, gl::ACTIVE_ATTRIBUTE_MAX_LENGTH, &mut max);
    let mut attribs = Vec::new();
    for i in 0..n.max(0) as u32 {
        let mut buf = vec![0u8; max.max(1) as usize + 1];
        let (mut len, mut size, mut ty) = (0, 0, 0);
        g.GetActiveAttrib(p, i, buf.len() as i32, &mut len, &mut size, &mut ty, buf.as_mut_ptr().cast());
        buf.truncate(len.max(0) as usize);
        let name = String::from_utf8_lossy(&buf).into_owned();
        if name.starts_with("gl_") {
            continue;
        }
        let Ok(c) = std::ffi::CString::new(name.clone()) else { continue };
        let loc = g.GetAttribLocation(p, c.as_ptr());
        if loc >= 0 {
            attribs.push((name, loc as u32));
        }
    }
    Some(LinkRecord { shaders, attribs })
}
gl_fn!(release_shader_compiler, (), ReleaseShaderCompiler);
gl_fn!(sample_coverage, (v: f32, i: u8), SampleCoverage);
gl_fn!(stencil_func, (f: u32, r: i32, mk: u32), StencilFunc);
gl_fn!(stencil_func_separate, (face: u32, f: u32, r: i32, mk: u32), StencilFuncSeparate);
gl_fn!(stencil_mask, (mk: u32), StencilMask);
gl_fn!(stencil_mask_separate, (face: u32, mk: u32), StencilMaskSeparate);
gl_fn!(stencil_op, (a: u32, b: u32, c: u32), StencilOp);
gl_fn!(stencil_op_separate, (face: u32, a: u32, b: u32, c: u32), StencilOpSeparate);
fn use_program(m: &mut Machine) {
    let (p,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).UseProgram(p) };
    if p == 0 || unsafe { host_gl(m).IsProgram(p) } != 0 {
        m.fw.gles.program = p;
    }
}
gl_fn!(validate_program, (p: u32), ValidateProgram);
gl_fn!(vertex_attrib1f, (i: u32, x: f32), VertexAttrib1f);
gl_fn!(vertex_attrib2f, (i: u32, x: f32, y: f32), VertexAttrib2f);
gl_fn!(vertex_attrib3f, (i: u32, x: f32, y: f32, z: f32), VertexAttrib3f);
gl_fn!(vertex_attrib4f, (i: u32, x: f32, y: f32, z: f32, w: f32), VertexAttrib4f);
gl_fn_ret!(is_buffer, (b: u32), IsBuffer);
gl_fn_ret!(is_framebuffer, (b: u32), IsFramebuffer);
gl_fn_ret!(is_program, (b: u32), IsProgram);
gl_fn_ret!(is_renderbuffer, (b: u32), IsRenderbuffer);
gl_fn_ret!(is_shader, (b: u32), IsShader);
gl_fn_ret!(is_texture, (b: u32), IsTexture);
gl_fn_ret!(is_vertex_array, (b: u32), IsVertexArray);

fn bind_framebuffer(m: &mut Machine) {
    let (t, f): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindFramebuffer(t, f) };
    track(m, Kind::Framebuffer, f);
    if t != gl::READ_FRAMEBUFFER {
        scale::apply_draw_scale(m);
    }
}

fn framebuffer_texture_2d(m: &mut Machine) {
    let (t, a, tt, tex, l): (u32, u32, u32, u32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if tt == gl::TEXTURE_2D && l == 0 && tex != 0 {
        scale::promote_texture(m, tex);
    }
    unsafe { host_gl(m).FramebufferTexture2D(t, a, tt, tex, l) };
    scale::apply_draw_scale(m);
}

fn line_width(m: &mut Machine) {
    let (w,): (f32,) = m.args();
    if !require_context(m) {
        return;
    }
    scale::line_width(m, w);
}

fn polygon_offset(m: &mut Machine) {
    let (f, u): (f32, f32) = m.args();
    if !require_context(m) {
        return;
    }
    scale::polygon_offset(m, f, u);
}

fn get_error(m: &mut Machine) {
    if !require_context(m) {
        return;
    }
    let own = std::mem::take(&mut m.fw.gles.error);
    let r = if own != 0 { own } else { unsafe { host_gl(m).GetError() } };
    m.ret_u32(r);
}

fn bind_buffer(m: &mut Machine) {
    let (target, buf): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    match target {
        gl::ARRAY_BUFFER => m.fw.gles.array_buffer = buf,
        gl::ELEMENT_ARRAY_BUFFER => m.fw.gles.vao_mut().element_buffer = buf,
        _ => {}
    }
    unsafe { host_gl(m).BindBuffer(target, buf) };
    track(m, Kind::Buffer, buf);
}

fn buffer_data(m: &mut Machine) {
    let (target, size, data, usage): (u32, i32, GuestPtr, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let ptr = if data == 0 || size <= 0 { std::ptr::null() } else { m.mem().bytes(data, size as u32).as_ptr() };
    unsafe { host_gl(m).BufferData(target, size as isize, ptr.cast(), usage) };
    let b = bound_buffer(m, target);
    let Some(sh) = m.fw.gles.shadows.remove(&b) else {
        return;
    };
    if m.fw.gles.mapped.contains_key(&b) {
        return;
    }
    if data == 0 || size <= 0 {
        m.heap.free(sh.ptr);
        return;
    }
    let ptr = if sh.size == size as u32 {
        sh.ptr
    } else {
        m.heap.free(sh.ptr);
        m.heap.alloc(size as u32)
    };
    m.mem_mut().copy_within(data, ptr, size as u32);
    m.fw.gles.shadows.insert(b, Mapped { ptr, size: size as u32 });
}

fn buffer_sub_data(m: &mut Machine) {
    let (target, offset, size, data): (u32, i32, i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if size <= 0 {
        return;
    }
    let ptr = m.mem().bytes(data, size as u32).as_ptr();
    unsafe { host_gl(m).BufferSubData(target, offset as isize, size as isize, ptr.cast()) };
    let b = bound_buffer(m, target);
    if m.fw.gles.mapped.contains_key(&b) {
        return;
    }
    if let Some(sh) = m.fw.gles.shadows.get(&b).copied() {
        if offset >= 0 && offset as u64 + size as u64 <= sh.size as u64 {
            m.mem_mut().copy_within(data, sh.ptr + offset as u32, size as u32);
        }
    }
}

fn gen_names(m: &mut Machine, f: unsafe fn(&gl::Gles2, GLsizei, *mut GLuint), kind: Kind) {
    let (n, out): (i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if n <= 0 {
        return;
    }
    let mut v = vec![0u32; n as usize];
    unsafe { f(host_gl(m), n, v.as_mut_ptr()) };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x);
        track(m, kind, *x);
    }
}

fn read_names(m: &mut Machine) -> Vec<u32> {
    let (n, ptr): (i32, GuestPtr) = m.args();
    if !require_context(m) {
        return Vec::new();
    }
    (0..n.max(0) as u32).map(|i| m.mem().read_u32(ptr + i * 4)).collect()
}

unsafe fn gl_gen_textures(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenTextures(n, p)
}
unsafe fn gl_gen_framebuffers(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenFramebuffers(n, p)
}
unsafe fn gl_gen_renderbuffers(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenRenderbuffers(n, p)
}
unsafe fn gl_gen_buffers(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenBuffers(n, p)
}
unsafe fn gl_gen_vertex_arrays(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenVertexArrays(n, p)
}

fn gen_textures(m: &mut Machine) {
    gen_names(m, gl_gen_textures, Kind::Texture)
}
fn gen_framebuffers(m: &mut Machine) {
    gen_names(m, gl_gen_framebuffers, Kind::Framebuffer)
}
fn gen_renderbuffers(m: &mut Machine) {
    gen_names(m, gl_gen_renderbuffers, Kind::Renderbuffer)
}
fn gen_buffers(m: &mut Machine) {
    gen_names(m, gl_gen_buffers, Kind::Buffer)
}
fn gen_vertex_arrays(m: &mut Machine) {
    gen_names(m, gl_gen_vertex_arrays, Kind::VertexArray)
}
unsafe fn gl_gen_queries(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenQueries(n, p)
}
unsafe fn gl_gen_transform_feedbacks(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenTransformFeedbacks(n, p)
}
fn gen_queries(m: &mut Machine) {
    gen_names(m, gl_gen_queries, Kind::Query)
}
fn gen_transform_feedbacks(m: &mut Machine) {
    gen_names(m, gl_gen_transform_feedbacks, Kind::TransformFeedback)
}

fn delete_queries(m: &mut Machine) {
    let v = read_names(m);
    if v.is_empty() {
        return;
    }
    unsafe { host_gl(m).DeleteQueries(v.len() as i32, v.as_ptr()) };
    for q in v {
        untrack(m, Kind::Query, q);
    }
}

fn delete_transform_feedbacks(m: &mut Machine) {
    let v = read_names(m);
    if v.is_empty() {
        return;
    }
    unsafe { host_gl(m).DeleteTransformFeedbacks(v.len() as i32, v.as_ptr()) };
    for t in v {
        untrack(m, Kind::TransformFeedback, t);
    }
}

fn begin_query(m: &mut Machine) {
    let (target, q): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BeginQuery(target, q) };
    track(m, Kind::Query, q);
}
gl_fn!(end_query, (target: u32), EndQuery);

fn get_query_objectuiv(m: &mut Machine) {
    let (q, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = 0u32;
    unsafe { host_gl(m).GetQueryObjectuiv(q, pname, &mut v) };
    if out != 0 {
        m.mem_mut().write_u32(out, v);
    }
}

fn get_queryiv(m: &mut Machine) {
    let (target, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = 0i32;
    unsafe { host_gl(m).GetQueryiv(target, pname, &mut v) };
    if out != 0 {
        m.mem_mut().write_u32(out, v as u32);
    }
}

gl_fn!(begin_transform_feedback, (mode: u32), BeginTransformFeedback);
gl_fn!(end_transform_feedback, (), EndTransformFeedback);

fn bind_transform_feedback(m: &mut Machine) {
    let (target, t): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindTransformFeedback(target, t) };
    track(m, Kind::TransformFeedback, t);
}

fn bind_buffer_base(m: &mut Machine) {
    let (target, index, b): (u32, u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindBufferBase(target, index, b) };
    track(m, Kind::Buffer, b);
}

fn draw_buffers(m: &mut Machine) {
    let v = read_names(m);
    unsafe { host_gl(m).DrawBuffers(v.len() as i32, v.as_ptr()) };
}

fn delete_framebuffers(m: &mut Machine) {
    let v = read_names(m);
    unsafe { host_gl(m).DeleteFramebuffers(v.len() as i32, v.as_ptr()) };
    m.fw.gles.rb_attachment.retain(|_, f| !v.contains(f));
    for f in &v {
        untrack(m, Kind::Framebuffer, *f);
    }
}

fn delete_renderbuffers(m: &mut Machine) {
    let v = read_names(m);
    unsafe { host_gl(m).DeleteRenderbuffers(v.len() as i32, v.as_ptr()) };
    for r in v {
        untrack(m, Kind::Renderbuffer, r);
        m.fw.gles.rb_attachment.remove(&r);
        m.fw.gles.rb_size.remove(&r);
    }
}

fn delete_buffers(m: &mut Machine) {
    let v = read_names(m);
    unsafe { host_gl(m).DeleteBuffers(v.len() as i32, v.as_ptr()) };
    for b in &v {
        untrack(m, Kind::Buffer, *b);
    }
    let g = &mut m.fw.gles;
    for b in v.iter().copied().filter(|b| *b != 0) {
        if g.array_buffer == b {
            g.array_buffer = 0;
        }
        let vao = g.vao_mut();
        if vao.element_buffer == b {
            vao.element_buffer = 0;
        }
        for a in vao.attribs.iter_mut() {
            if a.buffer == b {
                a.buffer = 0;
            }
        }
        if let Some(r) = g.ranges.remove(&b) {
            m.heap.free(r.ptr);
        }
        let mapped = g.mapped.remove(&b);
        let shadow = g.shadows.remove(&b);
        if let Some(mp) = mapped.filter(|mp| shadow.is_none_or(|sh| sh.ptr != mp.ptr)) {
            m.heap.free(mp.ptr);
        }
        if let Some(sh) = shadow {
            m.heap.free(sh.ptr);
        }
    }
    es1::buffers_deleted(m, &v);
}

fn delete_vertex_arrays(m: &mut Machine) {
    let v = read_names(m);
    unsafe { host_gl(m).DeleteVertexArrays(v.len() as i32, v.as_ptr()) };
    for a in &v {
        untrack(m, Kind::VertexArray, *a);
    }
    let old = m.fw.gles.vao;
    for a in v.iter().copied().filter(|a| *a != 0) {
        m.fw.gles.vaos.remove(&a);
        if m.fw.gles.vao == a {
            m.fw.gles.vao = 0;
        }
    }
    if is_es1(m) {
        let now = m.fw.gles.vao;
        es1::vertex_array_bound(m, old, now);
        es1::vertex_arrays_deleted(m, &v);
    }
}

fn bind_vertex_array(m: &mut Machine) {
    let (a,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindVertexArray(a) };
    let old = m.fw.gles.vao;
    m.fw.gles.vao = a;
    m.fw.gles.vao_mut();
    if is_es1(m) {
        es1::vertex_array_bound(m, old, a);
    }
}

pub fn current_binding(m: &Machine, pname: GLenum) -> i32 {
    let mut v = 0i32;
    unsafe { host_gl(m).GetIntegerv(pname, &mut v) };
    v
}

fn framebuffer_renderbuffer(m: &mut Machine) {
    let (target, attachment, rbtarget, rb): (u32, u32, u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).FramebufferRenderbuffer(target, attachment, rbtarget, rb) };
    scale::apply_draw_scale(m);
    if attachment == gl::COLOR_ATTACHMENT0 {
        let pname = if target == gl::READ_FRAMEBUFFER { gl::READ_FRAMEBUFFER_BINDING } else { gl::DRAW_FRAMEBUFFER_BINDING };
        let fbo = current_binding(m, pname) as u32;
        m.fw.gles.rb_attachment.retain(|_, f| *f != fbo);
        if rb != 0 {
            m.fw.gles.rb_attachment.insert(rb, fbo);
        }
    }
}

fn renderbuffer_storage(m: &mut Machine) {
    let (target, fmt, w, h): (u32, u32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    let s = render_scale();
    unsafe { host_gl(m).RenderbufferStorage(target, fmt, w * s, h * s) };
    let rb = current_binding(m, gl::RENDERBUFFER_BINDING) as u32;
    m.fw.gles.rb_size.insert(rb, (w, h));
}

fn renderbuffer_storage_multisample(m: &mut Machine) {
    let (target, samples, fmt, w, h): (u32, i32, u32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    let mut max = 0;
    unsafe { host_gl(m).GetIntegerv(gl::MAX_SAMPLES, &mut max) };
    let host_fmt = match fmt {
        0x8056 | 0x8057 | 0x8D62 | 0x8051 => gl::RGBA8,
        other => other,
    };
    unsafe { host_gl(m).RenderbufferStorageMultisample(target, samples.min(max).min(4), host_fmt, w * render_scale(), h * render_scale()) };
    let rb = current_binding(m, gl::RENDERBUFFER_BINDING) as u32;
    m.fw.gles.rb_size.insert(rb, (w, h));
}

fn framebuffer_size(m: &Machine, binding: u32) -> (i32, i32) {
    let g = host_gl(m);
    let fbo = current_binding(m, binding) as u32;
    let target = if binding == gl::READ_FRAMEBUFFER_BINDING { gl::READ_FRAMEBUFFER } else { gl::DRAW_FRAMEBUFFER };
    if fbo == 0 {
        let (w, h) = m.fw.uikit.host.as_ref().map(|h| h.size()).unwrap_or((0, 0));
        return (w as i32, h as i32);
    }
    let (mut ty, mut name) = (0i32, 0i32);
    unsafe {
        g.GetFramebufferAttachmentParameteriv(target, gl::COLOR_ATTACHMENT0, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE, &mut ty);
        g.GetFramebufferAttachmentParameteriv(target, gl::COLOR_ATTACHMENT0, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_NAME, &mut name);
    }
    if ty as u32 == gl::RENDERBUFFER {
        return m.fw.gles.rb_size.get(&(name as u32)).copied().unwrap_or((0, 0));
    }
    m.fw.gles.textures.get(&(name as u32)).map(|t| (t.width, t.height)).unwrap_or((0, 0))
}

fn resolve_multisample_framebuffer(m: &mut Machine) {
    if !require_context(m) {
        return;
    }
    let (rw, rh) = framebuffer_size(m, gl::READ_FRAMEBUFFER_BINDING);
    let (dw, dh) = framebuffer_size(m, gl::DRAW_FRAMEBUFFER_BINDING);
    let (rs, ds) = (scale::framebuffer_scale(m, gl::READ_FRAMEBUFFER_BINDING), scale::framebuffer_scale(m, gl::DRAW_FRAMEBUFFER_BINDING));
    let (w, h) = ((rw * rs).min(dw * ds), (rh * rs).min(dh * ds));
    let g = host_gl(m);
    unsafe {
        let scissor = g.IsEnabled(gl::SCISSOR_TEST) != 0;
        if scissor {
            g.Disable(gl::SCISSOR_TEST);
        }
        g.BlitFramebuffer(0, 0, w, h, 0, 0, w, h, gl::COLOR_BUFFER_BIT, gl::NEAREST);
        if scissor {
            g.Enable(gl::SCISSOR_TEST);
        }
    }
}

fn blit_framebuffer(m: &mut Machine) {
    let (sx0, sy0, sx1, sy1, dx0, dy0, dx1, dy1, mask, filter): (i32, i32, i32, i32, i32, i32, i32, i32, u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let rs = scale::framebuffer_scale(m, gl::READ_FRAMEBUFFER_BINDING);
    let ds = scale::framebuffer_scale(m, gl::DRAW_FRAMEBUFFER_BINDING);
    unsafe { host_gl(m).BlitFramebuffer(sx0 * rs, sy0 * rs, sx1 * rs, sy1 * rs, dx0 * ds, dy0 * ds, dx1 * ds, dy1 * ds, mask, filter) };
}

fn discard_framebuffer(m: &mut Machine) {
    let (target, n, list): (u32, i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if n <= 0 {
        return;
    }
    let v: Vec<u32> = (0..n as u32).map(|i| m.mem().read_u32(list + i * 4)).filter(|a| !retains_on_discard(*a)).collect();
    if v.is_empty() {
        return;
    }
    let target = if target == 0x8CA8 { gl::READ_FRAMEBUFFER } else if target == 0x8CA9 { gl::DRAW_FRAMEBUFFER } else { target };
    unsafe { host_gl(m).InvalidateFramebuffer(target, v.len() as i32, v.as_ptr()) };
}

fn retains_on_discard(attachment: u32) -> bool {
    attachment == gl::COLOR || (gl::COLOR_ATTACHMENT0..gl::COLOR_ATTACHMENT0 + 16).contains(&attachment)
}

fn get_framebuffer_attachment_parameteriv(m: &mut Machine) {
    let (target, att, pname, out): (u32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = 0i32;
    unsafe { host_gl(m).GetFramebufferAttachmentParameteriv(target, att, pname, &mut v) };
    m.mem_mut().write_u32(out, v as u32);
}

fn get_renderbuffer_parameteriv(m: &mut Machine) {
    let (target, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = 0i32;
    unsafe { host_gl(m).GetRenderbufferParameteriv(target, pname, &mut v) };
    if matches!(pname, gl::RENDERBUFFER_WIDTH | gl::RENDERBUFFER_HEIGHT) {
        v /= render_scale();
    }
    m.mem_mut().write_u32(out, v as u32);
}

fn get_buffer_parameteriv(m: &mut Machine) {
    let (target, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = 0i32;
    if pname == 0x88BC {
        let b = current_binding(m, if target == gl::ARRAY_BUFFER { gl::ARRAY_BUFFER_BINDING } else { gl::ELEMENT_ARRAY_BUFFER_BINDING });
        v = m.fw.gles.mapped.contains_key(&(b as u32)) as i32;
    } else if pname == 0x88BB {
        v = 0x88B9;
    } else {
        unsafe { host_gl(m).GetBufferParameteriv(target, pname, &mut v) };
    }
    m.mem_mut().write_u32(out, v as u32);
}

fn bound_buffer(m: &Machine, target: u32) -> u32 {
    let pname = match target {
        gl::ARRAY_BUFFER => return m.fw.gles.array_buffer,
        gl::ELEMENT_ARRAY_BUFFER => return m.fw.gles.element_buffer(),
        gl::COPY_READ_BUFFER => gl::COPY_READ_BUFFER_BINDING,
        gl::COPY_WRITE_BUFFER => gl::COPY_WRITE_BUFFER_BINDING,
        gl::PIXEL_PACK_BUFFER => gl::PIXEL_PACK_BUFFER_BINDING,
        gl::PIXEL_UNPACK_BUFFER => gl::PIXEL_UNPACK_BUFFER_BINDING,
        gl::TRANSFORM_FEEDBACK_BUFFER => gl::TRANSFORM_FEEDBACK_BUFFER_BINDING,
        gl::UNIFORM_BUFFER => gl::UNIFORM_BUFFER_BINDING,
        _ => return 0,
    };
    current_binding(m, pname) as u32
}

fn map_range_error(m: &Machine, b: u32, size: i32, offset: i32, length: i32, access: u32) -> Option<u32> {
    let read = access & gl::MAP_READ_BIT != 0;
    let write = access & gl::MAP_WRITE_BIT != 0;
    let invalidate = access & (gl::MAP_INVALIDATE_RANGE_BIT | gl::MAP_INVALIDATE_BUFFER_BIT) != 0;
    if b == 0 || m.fw.gles.mapped.contains_key(&b) || m.fw.gles.ranges.contains_key(&b) {
        return Some(gl::INVALID_OPERATION);
    }
    if offset < 0 || length <= 0 || offset as i64 + length as i64 > size as i64 {
        return Some(gl::INVALID_VALUE);
    }
    let bad_read = read && (invalidate || access & gl::MAP_UNSYNCHRONIZED_BIT != 0);
    let bad_flush = !write && access & gl::MAP_FLUSH_EXPLICIT_BIT != 0;
    if !(read || write) || bad_read || bad_flush {
        return Some(gl::INVALID_OPERATION);
    }
    None
}

fn map_buffer_range(m: &mut Machine) {
    let (target, offset, length, access): (u32, i32, i32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let b = bound_buffer(m, target);
    let mut size = 0i32;
    if b != 0 {
        unsafe { host_gl(m).GetBufferParameteriv(target, gl::BUFFER_SIZE, &mut size) };
    }
    if let Some(e) = map_range_error(m, b, size, offset, length, access) {
        set_error(m, e);
        m.ret_u32(0);
        return;
    }
    if access & gl::MAP_INVALIDATE_BUFFER_BIT != 0 {
        let mut usage = 0i32;
        unsafe {
            host_gl(m).GetBufferParameteriv(target, gl::BUFFER_USAGE, &mut usage);
            host_gl(m).BufferData(target, size as isize, std::ptr::null(), usage as u32);
        }
    }
    let invalidate = access & (gl::MAP_INVALIDATE_RANGE_BIT | gl::MAP_INVALIDATE_BUFFER_BIT) != 0;
    let mut data = vec![0u8; length as usize];
    if !invalidate {
        let src = unsafe { host_gl(m).MapBufferRange(target, offset as isize, length as isize, gl::MAP_READ_BIT) };
        if !src.is_null() {
            data.copy_from_slice(unsafe { std::slice::from_raw_parts(src as *const u8, length as usize) });
            unsafe { host_gl(m).UnmapBuffer(target) };
        }
    }
    let ptr = m.heap.alloc(length as u32);
    m.mem_mut().write_bytes(ptr, &data);
    m.fw.gles.ranges.insert(b, RangeMap { ptr, offset: offset as u32, length: length as u32, access });
    m.ret_u32(ptr);
}

fn unmap_range(m: &mut Machine, target: u32, b: u32, r: RangeMap) {
    if r.access & gl::MAP_WRITE_BIT != 0 {
        let data = m.mem().bytes(r.ptr, r.length).to_vec();
        unsafe { host_gl(m).BufferSubData(target, r.offset as isize, r.length as isize, data.as_ptr().cast()) };
        if let Some(sh) = m.fw.gles.shadows.get(&b).copied() {
            if r.offset + r.length <= sh.size {
                m.mem_mut().write_bytes(sh.ptr + r.offset, &data);
            }
        }
    }
    m.heap.free(r.ptr);
    m.ret_bool(true);
}

fn map_buffer(m: &mut Machine) {
    let (target, access): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let b = bound_buffer(m, target);
    if b == 0 || access != 0x88B9 || m.fw.gles.mapped.contains_key(&b) || m.fw.gles.ranges.contains_key(&b) {
        set_error(m, if access != 0x88B9 { gl::INVALID_ENUM } else { gl::INVALID_OPERATION });
        m.ret_u32(0);
        return;
    }
    if let Some(sh) = m.fw.gles.shadows.get(&b).copied() {
        m.fw.gles.mapped.insert(b, sh);
        m.ret_u32(sh.ptr);
        return;
    }
    let mut size = 0i32;
    unsafe { host_gl(m).GetBufferParameteriv(target, gl::BUFFER_SIZE, &mut size) };
    if size <= 0 {
        set_error(m, gl::INVALID_OPERATION);
        m.ret_u32(0);
        return;
    }
    let ptr = m.heap.alloc(size as u32);
    let src = unsafe { host_gl(m).MapBufferRange(target, 0, size as isize, gl::MAP_READ_BIT) };
    if !src.is_null() {
        let data = unsafe { std::slice::from_raw_parts(src as *const u8, size as usize) }.to_vec();
        unsafe { host_gl(m).UnmapBuffer(target) };
        m.mem_mut().write_bytes(ptr, &data);
    }
    m.fw.gles.mapped.insert(b, Mapped { ptr, size: size as u32 });
    m.fw.gles.shadows.insert(b, Mapped { ptr, size: size as u32 });
    m.ret_u32(ptr);
}

fn unmap_buffer(m: &mut Machine) {
    let (target,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    let b = bound_buffer(m, target);
    if let Some(r) = m.fw.gles.ranges.remove(&b) {
        unmap_range(m, target, b, r);
        return;
    }
    let Some(mp) = m.fw.gles.mapped.remove(&b) else {
        set_error(m, gl::INVALID_OPERATION);
        m.ret_bool(false);
        return;
    };
    let data = m.mem().bytes(mp.ptr, mp.size).as_ptr();
    unsafe { host_gl(m).BufferSubData(target, 0, mp.size as isize, data.cast()) };
    if m.fw.gles.shadows.get(&b).is_none_or(|sh| sh.ptr != mp.ptr) {
        m.heap.free(mp.ptr);
    }
    m.ret_bool(true);
}

fn get_buffer_pointerv(m: &mut Machine) {
    let (target, _pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let b = bound_buffer(m, target);
    let p = m.fw.gles.mapped.get(&b).map(|x| x.ptr).or_else(|| m.fw.gles.ranges.get(&b).map(|r| r.ptr)).unwrap_or(0);
    m.mem_mut().write_u32(out, p);
}

fn write_i32s(m: &mut Machine, out: GuestPtr, v: &[i32]) {
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x as u32);
    }
}

fn get_shaderiv(m: &mut Machine) {
    let (s, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = 0i32;
    unsafe { host_gl(m).GetShaderiv(s, pname, &mut v) };
    m.mem_mut().write_u32(out, v as u32);
}

const PROGRAM_BINARY_RETRIEVABLE_HINT: u32 = 0x8257;
const PROGRAM_BINARY_LENGTH: u32 = 0x8741;

fn get_program_binary(m: &mut Machine) {
    let (_p, _size, len_out, _format_out, _binary): (u32, i32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if len_out != 0 {
        m.mem_mut().write_u32(len_out, 0);
    }
    set_error(m, gl::INVALID_OPERATION);
}

fn program_binary(m: &mut Machine) {
    let (_p, _format, _binary, _len): (u32, u32, GuestPtr, i32) = m.args();
    if !require_context(m) {
        return;
    }
    set_error(m, gl::INVALID_OPERATION);
}

fn get_programiv(m: &mut Machine) {
    let (p, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if matches!(pname, PROGRAM_BINARY_LENGTH | PROGRAM_BINARY_RETRIEVABLE_HINT) {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    let mut v = 0i32;
    match sso::programiv(m, p, pname) {
        Some(x) => v = x,
        None => unsafe { host_gl(m).GetProgramiv(p, pname, &mut v) },
    }
    m.mem_mut().write_u32(out, v as u32);
}

fn copy_out_string(m: &mut Machine, tmp: &[u8], len: i32, size: i32, len_out: GuestPtr, buf: GuestPtr) {
    let n = if size > 0 { (len.max(0) as usize).min(size as usize - 1) } else { 0 };
    if len_out != 0 {
        m.mem_mut().write_u32(len_out, n as u32);
    }
    if size > 0 && buf != 0 {
        m.mem_mut().write_cstr(buf, &tmp[..n]);
    }
}

fn info_log(m: &mut Machine, kind: u8) {
    let (obj, size, len_out, buf): (u32, i32, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if kind == 1 {
        if let Some(log) = sso::program_log_override(m, obj) {
            let b = log.into_bytes();
            copy_out_string(m, &b, b.len() as i32, size, len_out, buf);
            return;
        }
    }
    let mut tmp = vec![0u8; size.max(1) as usize];
    let mut len = 0i32;
    unsafe {
        let g = host_gl(m);
        match kind {
            0 => g.GetShaderInfoLog(obj, size, &mut len, tmp.as_mut_ptr().cast()),
            1 => g.GetProgramInfoLog(obj, size, &mut len, tmp.as_mut_ptr().cast()),
            _ => g.GetShaderSource(obj, size, &mut len, tmp.as_mut_ptr().cast()),
        }
    }
    copy_out_string(m, &tmp, len, size, len_out, buf);
}

fn get_shader_info_log(m: &mut Machine) {
    info_log(m, 0)
}

fn get_program_info_log(m: &mut Machine) {
    info_log(m, 1)
}

fn get_shader_source(m: &mut Machine) {
    info_log(m, 2)
}

fn get_active(m: &mut Machine, uniform: bool) {
    let (p, index, size, len_out, size_out, type_out, buf): (u32, u32, i32, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut tmp = vec![0u8; size.max(1) as usize];
    let (mut len, mut sz, mut ty) = (0i32, 0i32, 0u32);
    unsafe {
        let g = host_gl(m);
        if uniform {
            g.GetActiveUniform(p, index, size, &mut len, &mut sz, &mut ty, tmp.as_mut_ptr().cast());
        } else {
            g.GetActiveAttrib(p, index, size, &mut len, &mut sz, &mut ty, tmp.as_mut_ptr().cast());
        }
    }
    copy_out_string(m, &tmp, len, size, len_out, buf);
    if size_out != 0 {
        m.mem_mut().write_u32(size_out, sz as u32);
    }
    if type_out != 0 {
        m.mem_mut().write_u32(type_out, ty);
    }
}

fn get_active_attrib(m: &mut Machine) {
    get_active(m, false)
}

fn get_active_uniform(m: &mut Machine) {
    get_active(m, true)
}

fn get_attached_shaders(m: &mut Machine) {
    let (p, max, count_out, out): (u32, i32, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut v = vec![0u32; max.max(0) as usize];
    let mut n = 0i32;
    unsafe { host_gl(m).GetAttachedShaders(p, max, &mut n, v.as_mut_ptr()) };
    if count_out != 0 {
        m.mem_mut().write_u32(count_out, n as u32);
    }
    for (i, s) in v.iter().take(n.max(0) as usize).enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *s);
    }
}

fn guest_cstring(m: &Machine, p: GuestPtr) -> Vec<u8> {
    let mut v = m.mem().cstr_bytes(p).to_vec();
    v.push(0);
    v
}

fn get_uniform_block_index(m: &mut Machine) {
    let (p, name): (u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let s = guest_cstring(m, name);
    let r = unsafe { host_gl(m).GetUniformBlockIndex(p, s.as_ptr().cast()) };
    m.ret_u32(r);
}

gl_fn!(uniform_block_binding, (p: u32, index: u32, binding: u32), UniformBlockBinding);
gl_fn!(read_buffer, (src: u32), ReadBuffer);

fn get_active_uniform_blockiv(m: &mut Machine) {
    let (p, index, pname, out): (u32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) || out == 0 {
        return;
    }
    let g = host_gl(m);
    let n = if pname == gl::UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES {
        let mut c = 0i32;
        unsafe { g.GetActiveUniformBlockiv(p, index, gl::UNIFORM_BLOCK_ACTIVE_UNIFORMS, &mut c) };
        c.max(0) as usize
    } else {
        1
    };
    let mut v = vec![0i32; n.max(1)];
    unsafe { g.GetActiveUniformBlockiv(p, index, pname, v.as_mut_ptr()) };
    for (i, x) in v.iter().take(n).enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x as u32);
    }
}

fn get_active_uniform_block_name(m: &mut Machine) {
    let (p, index, size, len_out, name_out): (u32, u32, i32, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut buf = vec![0u8; size.max(1) as usize];
    let mut len = 0i32;
    unsafe { host_gl(m).GetActiveUniformBlockName(p, index, size.max(1), &mut len, buf.as_mut_ptr().cast()) };
    let len = len.clamp(0, size.max(1) - 1) as usize;
    if name_out != 0 && size > 0 {
        m.mem_mut().write_bytes(name_out, &buf[..len]);
        m.mem_mut().write_u8(name_out + len as u32, 0);
    }
    if len_out != 0 {
        m.mem_mut().write_u32(len_out, len as u32);
    }
}

fn get_active_uniformsiv(m: &mut Machine) {
    let (p, count, indices, pname, out): (u32, i32, GuestPtr, u32, GuestPtr) = m.args();
    if !require_context(m) || count <= 0 {
        return;
    }
    let idx: Vec<u32> = (0..count as u32).map(|i| m.mem().read_u32(indices + i * 4)).collect();
    let mut v = vec![0i32; count as usize];
    unsafe { host_gl(m).GetActiveUniformsiv(p, count, idx.as_ptr(), pname, v.as_mut_ptr()) };
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x as u32);
    }
}

fn flush_mapped_buffer_range(m: &mut Machine) {
    let (target, offset, length): (u32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    let b = bound_buffer(m, target);
    let Some(r) = m.fw.gles.ranges.get(&b).copied() else {
        set_error(m, gl::INVALID_OPERATION);
        return;
    };
    if r.access & gl::MAP_FLUSH_EXPLICIT_BIT == 0 || offset < 0 || length < 0 || (offset + length) as u32 > r.length {
        set_error(m, if offset < 0 || length < 0 || (offset + length) as u32 > r.length { gl::INVALID_VALUE } else { gl::INVALID_OPERATION });
        return;
    }
    let data = m.mem().bytes(r.ptr + offset as u32, length as u32).to_vec();
    unsafe { host_gl(m).BufferSubData(target, (r.offset + offset as u32) as isize, length as isize, data.as_ptr().cast()) };
}

fn transform_feedback_varyings(m: &mut Machine) {
    let (p, count, names, mode): (u32, i32, GuestPtr, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let owned: Vec<Vec<u8>> = (0..count.max(0) as u32).map(|i| guest_cstring(m, m.mem().read_u32(names + i * 4))).collect();
    let ptrs: Vec<*const GLchar> = owned.iter().map(|s| s.as_ptr().cast()).collect();
    unsafe { host_gl(m).TransformFeedbackVaryings(p, ptrs.len() as i32, ptrs.as_ptr(), mode) };
}

fn vertex_attrib_i_pointer(m: &mut Machine) {
    let (i, size, ty, stride, ptr): (u32, i32, u32, i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if m.fw.gles.array_buffer == 0 {
        m.crash("glVertexAttribIPointer with a client-side array (no buffer bound) is not implemented yet");
    }
    unsafe { host_gl(m).VertexAttribIPointer(i, size, ty, stride, ptr as usize as *const std::ffi::c_void) };
}

fn fence_sync(m: &mut Machine) {
    let (condition, flags): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let s = unsafe { host_gl(m).FenceSync(condition, flags) };
    if s.is_null() {
        m.ret_u32(0);
        return;
    }
    m.fw.gles.next_sync += 1;
    let id = m.fw.gles.next_sync;
    m.fw.gles.syncs.insert(id, s as usize);
    m.ret_u32(id);
}

fn client_wait_sync(m: &mut Machine) {
    let (id, flags, timeout): (u32, u32, u64) = m.args();
    if !require_context(m) {
        return;
    }
    let Some(s) = m.fw.gles.syncs.get(&id).copied() else {
        set_error(m, gl::INVALID_VALUE);
        m.ret_u32(gl::WAIT_FAILED);
        return;
    };
    let r = unsafe { host_gl(m).ClientWaitSync(s as gl::types::GLsync, flags, timeout) };
    m.ret_u32(r);
}

fn delete_sync(m: &mut Machine) {
    let (id,): (u32,) = m.args();
    if !require_context(m) || id == 0 {
        return;
    }
    match m.fw.gles.syncs.remove(&id) {
        Some(s) => unsafe { host_gl(m).DeleteSync(s as gl::types::GLsync) },
        None => set_error(m, gl::INVALID_VALUE),
    }
}

fn wait_sync(m: &mut Machine) {
    let (id, flags, timeout): (u32, u32, u64) = m.args();
    if !require_context(m) {
        return;
    }
    let Some(s) = m.fw.gles.syncs.get(&id).copied() else {
        set_error(m, gl::INVALID_VALUE);
        return;
    };
    unsafe { host_gl(m).WaitSync(s as gl::types::GLsync, flags, timeout) };
}

unsafe fn gl_gen_samplers(g: &gl::Gles2, n: GLsizei, p: *mut GLuint) {
    g.GenSamplers(n, p)
}

fn gen_samplers(m: &mut Machine) {
    gen_names(m, gl_gen_samplers, Kind::Sampler)
}

fn delete_samplers(m: &mut Machine) {
    let v = read_names(m);
    if v.is_empty() {
        return;
    }
    unsafe { host_gl(m).DeleteSamplers(v.len() as i32, v.as_ptr()) };
    m.fw.gles.samplers.retain(|_, s| !v.contains(s));
    for s in v {
        untrack(m, Kind::Sampler, s);
    }
}

fn bind_sampler(m: &mut Machine) {
    let (unit, s): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let units = current_binding(m, gl::MAX_COMBINED_TEXTURE_IMAGE_UNITS).max(0) as u32;
    unsafe { host_gl(m).BindSampler(unit, s) };
    if unit >= units || (s != 0 && unsafe { host_gl(m).IsSampler(s) } == 0) {
        return;
    }
    if s == 0 {
        m.fw.gles.samplers.remove(&unit);
    } else {
        m.fw.gles.samplers.insert(unit, s);
    }
    track(m, Kind::Sampler, s);
}

gl_fn_ret!(is_sampler, (s: u32), IsSampler);
gl_fn!(sampler_parameteri, (s: u32, pname: u32, v: i32), SamplerParameteri);
gl_fn!(sampler_parameterf, (s: u32, pname: u32, v: f32), SamplerParameterf);

fn sampler_parameteriv(m: &mut Machine) {
    let (s, pname, p): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let v = m.mem().read_i32(p);
    unsafe { host_gl(m).SamplerParameteriv(s, pname, &v) };
}

fn sampler_parameterfv(m: &mut Machine) {
    let (s, pname, p): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let v = f32::from_bits(m.mem().read_u32(p));
    unsafe { host_gl(m).SamplerParameterfv(s, pname, &v) };
}

fn get_sampler_parameteriv(m: &mut Machine) {
    let (s, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) || out == 0 {
        return;
    }
    let mut v = 0i32;
    unsafe { host_gl(m).GetSamplerParameteriv(s, pname, &mut v) };
    m.mem_mut().write_u32(out, v as u32);
}

fn get_sampler_parameterfv(m: &mut Machine) {
    let (s, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) || out == 0 {
        return;
    }
    let mut v = 0f32;
    unsafe { host_gl(m).GetSamplerParameterfv(s, pname, &mut v) };
    m.mem_mut().write_f32(out, v);
}

fn clear_buffer_len(buffer: u32) -> Option<u32> {
    match buffer {
        gl::COLOR => Some(4),
        gl::DEPTH | gl::STENCIL => Some(1),
        _ => None,
    }
}

fn clear_buffer_words(m: &mut Machine, buffer: u32, p: GuestPtr) -> Option<[u32; 4]> {
    if !require_context(m) {
        return None;
    }
    let Some(n) = clear_buffer_len(buffer) else {
        set_error(m, gl::INVALID_ENUM);
        return None;
    };
    let mut v = [0u32; 4];
    for i in 0..n {
        v[i as usize] = m.mem().read_u32(p + i * 4);
    }
    Some(v)
}

fn clear_bufferfv(m: &mut Machine) {
    let (buffer, draw, p): (u32, i32, GuestPtr) = m.args();
    if let Some(w) = clear_buffer_words(m, buffer, p) {
        let v = w.map(f32::from_bits);
        unsafe { host_gl(m).ClearBufferfv(buffer, draw, v.as_ptr()) };
    }
}

fn clear_bufferiv(m: &mut Machine) {
    let (buffer, draw, p): (u32, i32, GuestPtr) = m.args();
    if let Some(w) = clear_buffer_words(m, buffer, p) {
        let v = w.map(|x| x as i32);
        unsafe { host_gl(m).ClearBufferiv(buffer, draw, v.as_ptr()) };
    }
}

fn clear_bufferuiv(m: &mut Machine) {
    let (buffer, draw, p): (u32, i32, GuestPtr) = m.args();
    if let Some(v) = clear_buffer_words(m, buffer, p) {
        unsafe { host_gl(m).ClearBufferuiv(buffer, draw, v.as_ptr()) };
    }
}

gl_fn!(clear_bufferfi, (buffer: u32, draw: i32, depth: f32, stencil: i32), ClearBufferfi);

fn bind_buffer_range(m: &mut Machine) {
    let (target, index, b, offset, size): (u32, u32, u32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindBufferRange(target, index, b, offset as isize, size as isize) };
    track(m, Kind::Buffer, b);
}

fn get_transform_feedback_varying(m: &mut Machine) {
    let (p, index, size, len_out, size_out, type_out, name_out): (u32, u32, i32, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let mut buf = vec![0u8; size.max(1) as usize];
    let (mut len, mut n, mut ty) = (0i32, 0i32, 0u32);
    unsafe { host_gl(m).GetTransformFeedbackVarying(p, index, size.max(1), &mut len, &mut n, &mut ty, buf.as_mut_ptr().cast()) };
    let len = len.clamp(0, size.max(1) - 1) as usize;
    if name_out != 0 && size > 0 {
        m.mem_mut().write_bytes(name_out, &buf[..len]);
        m.mem_mut().write_u8(name_out + len as u32, 0);
    }
    for (out, v) in [(len_out, len as u32), (size_out, n as u32), (type_out, ty)] {
        if out != 0 {
            m.mem_mut().write_u32(out, v);
        }
    }
}

gl_fn!(tex_storage_2d, (target: u32, levels: i32, internal: u32, w: i32, h: i32), TexStorage2D);
gl_fn!(tex_storage_3d, (target: u32, levels: i32, internal: u32, w: i32, h: i32, d: i32), TexStorage3D);

fn compressed_tex_image_3d(m: &mut Machine) {
    let (target, level, internal, w, h, d, _border, size, data): (u32, i32, u32, i32, i32, i32, i32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let ptr = if data == 0 { std::ptr::null() } else { m.mem().bytes(data, size).as_ptr() as *const std::ffi::c_void };
    unsafe { host_gl(m).CompressedTexImage3D(target, level, internal, w, h, d, 0, size as i32, ptr) };
}

fn compressed_tex_sub_image_3d(m: &mut Machine) {
    let (target, level, x, y, z, w, h, d, format, size, data): (u32, i32, i32, i32, i32, i32, i32, i32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if data == 0 {
        set_error(m, gl::INVALID_OPERATION);
        return;
    }
    let ptr = m.mem().bytes(data, size).as_ptr() as *const std::ffi::c_void;
    unsafe { host_gl(m).CompressedTexSubImage3D(target, level, x, y, z, w, h, d, format, size as i32, ptr) };
}

fn bind_attrib_location(m: &mut Machine) {
    let (p, i, name): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let s = guest_cstring(m, name);
    unsafe { host_gl(m).BindAttribLocation(p, i, s.as_ptr().cast()) };
}

fn get_uniform_location(m: &mut Machine) {
    let (p, name): (u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let s = guest_cstring(m, name);
    let r = unsafe { host_gl(m).GetUniformLocation(p, s.as_ptr().cast()) };
    m.ret_i32(r);
}

fn get_attrib_location(m: &mut Machine) {
    let (p, name): (u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let s = guest_cstring(m, name);
    let r = unsafe { host_gl(m).GetAttribLocation(p, s.as_ptr().cast()) };
    m.ret_i32(r);
}

fn uniform_type_size(ty: u32) -> u32 {
    match ty {
        gl::FLOAT | gl::INT | gl::BOOL | gl::SAMPLER_2D | gl::SAMPLER_CUBE => 1,
        gl::FLOAT_VEC2 | gl::INT_VEC2 | gl::BOOL_VEC2 => 2,
        gl::FLOAT_VEC3 | gl::INT_VEC3 | gl::BOOL_VEC3 => 3,
        gl::FLOAT_VEC4 | gl::INT_VEC4 | gl::BOOL_VEC4 | gl::FLOAT_MAT2 => 4,
        gl::FLOAT_MAT3 => 9,
        gl::FLOAT_MAT4 => 16,
        _ => 16,
    }
}

fn uniform_components(m: &Machine, p: u32, loc: i32) -> u32 {
    let g = host_gl(m);
    let mut count = 0;
    unsafe { g.GetProgramiv(p, gl::ACTIVE_UNIFORMS, &mut count) };
    let mut buf = [0u8; 256];
    for i in 0..count.max(0) as u32 {
        let (mut len, mut sz, mut ty) = (0, 0, 0);
        unsafe { g.GetActiveUniform(p, i, 255, &mut len, &mut sz, &mut ty, buf.as_mut_ptr().cast()) };
        let name = &buf[..len.max(0) as usize];
        let base = name.strip_suffix(b"[0]").unwrap_or(name);
        for e in 0..sz.max(1) {
            let mut n = base.to_vec();
            if sz > 1 {
                n.extend_from_slice(format!("[{e}]").as_bytes());
            }
            n.push(0);
            if unsafe { g.GetUniformLocation(p, n.as_ptr().cast()) } == loc {
                return uniform_type_size(ty);
            }
        }
    }
    16
}

fn get_uniform(m: &mut Machine, float: bool) {
    let (p, loc, out): (u32, i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if let Some((kind, words)) = sso::stored_uniform(m, p, loc) {
        for (i, w) in words.iter().enumerate() {
            let x = match (float, kind == 1) {
                (true, true) => (*w as i32 as f32).to_bits(),
                (false, false) => f32::from_bits(*w).round() as i32 as u32,
                _ => *w,
            };
            m.mem_mut().write_u32(out + i as u32 * 4, x);
        }
        return;
    }
    let n = uniform_components(m, p, loc);
    let mut v = [0u32; 16];
    unsafe {
        if float {
            host_gl(m).GetUniformfv(p, loc, v.as_mut_ptr().cast());
        } else {
            host_gl(m).GetUniformiv(p, loc, v.as_mut_ptr().cast());
        }
    }
    for (i, x) in v.iter().take(n as usize).enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *x);
    }
}

fn get_uniformfv(m: &mut Machine) {
    get_uniform(m, true)
}

fn get_uniformiv(m: &mut Machine) {
    get_uniform(m, false)
}

fn get_shader_precision_format(m: &mut Machine) {
    let (shader, prec, range, precision): (u32, u32, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let (r, p) = match prec {
        gl::LOW_FLOAT => ([8, 8], 8),
        gl::MEDIUM_FLOAT => ([14, 14], 10),
        gl::HIGH_FLOAT => ([127, 127], 23),
        gl::LOW_INT | gl::MEDIUM_INT => ([16, 16], 0),
        gl::HIGH_INT => ([31, 30], 0),
        _ => {
            let _ = shader;
            set_error(m, gl::INVALID_ENUM);
            return;
        }
    };
    write_i32s(m, range, &r);
    m.mem_mut().write_u32(precision, p as u32);
}

fn shader_binary(m: &mut Machine) {
    let _: (i32, GuestPtr, u32, GuestPtr, i32) = m.args();
    if !require_context(m) {
        return;
    }
    set_error(m, gl::INVALID_ENUM);
}

fn shader_source(m: &mut Machine) {
    let (shader, count, strings, lengths): (u32, i32, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let src = gather_source(m, count, strings, lengths);
    let src = scale::rewrite_shader(m, shader, src);
    let ptr = src.as_ptr() as *const GLchar;
    let len = src.len() as i32;
    unsafe { host_gl(m).ShaderSource(shader, 1, &ptr, &len) };
}

fn gather_source(m: &Machine, count: i32, strings: GuestPtr, lengths: GuestPtr) -> Vec<u8> {
    let mut src = Vec::new();
    for i in 0..count.max(0) as u32 {
        let p = m.mem().read_u32(strings + i * 4);
        let len = if lengths != 0 { m.mem().read_i32(lengths + i * 4) } else { -1 };
        if len < 0 {
            src.extend_from_slice(m.mem().cstr_bytes(p));
        } else {
            src.extend_from_slice(m.mem().bytes(p, len as u32));
        }
    }
    src
}

fn get_string(m: &mut Machine) {
    let (name,): (u32,) = m.args();
    let api = m.fw.gles.api;
    if let Some(p) = m.fw.gles.strings.get(&(api, name)) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let s = match (api, name) {
        (_, gl::VENDOR) => "Imagination Technologies",
        (_, gl::RENDERER) => "PowerVR SGX 543",
        (ES1, gl::VERSION) => "OpenGL ES-CM 1.1 IMGSGX543-63.24",
        (_, gl::VERSION) => "OpenGL ES 2.0 IMGSGX543-63.24",
        (ES2, gl::SHADING_LANGUAGE_VERSION) => "OpenGL ES GLSL ES 1.00",
        (ES1, gl::EXTENSIONS) => "GL_APPLE_framebuffer_multisample GL_APPLE_texture_format_BGRA8888 GL_APPLE_texture_max_level GL_EXT_blend_minmax GL_EXT_discard_framebuffer GL_EXT_read_format_bgra GL_IMG_read_format GL_IMG_texture_compression_pvrtc GL_OES_blend_equation_separate GL_OES_blend_func_separate GL_OES_blend_subtract GL_OES_compressed_paletted_texture GL_OES_depth24 GL_OES_draw_texture GL_OES_fbo_render_mipmap GL_OES_framebuffer_object GL_OES_mapbuffer GL_OES_packed_depth_stencil GL_OES_point_size_array GL_OES_point_sprite GL_OES_read_format GL_OES_rgb8_rgba8 GL_OES_stencil8 GL_OES_stencil_wrap GL_OES_texture_mirrored_repeat GL_OES_vertex_array_object",
        (_, gl::EXTENSIONS) => "GL_APPLE_framebuffer_multisample GL_APPLE_rgb_422 GL_APPLE_texture_format_BGRA8888 GL_APPLE_texture_max_level GL_EXT_blend_minmax GL_EXT_discard_framebuffer GL_EXT_read_format_bgra GL_EXT_separate_shader_objects GL_EXT_shader_texture_lod GL_IMG_read_format GL_IMG_texture_compression_pvrtc GL_OES_depth24 GL_OES_depth_texture GL_OES_element_index_uint GL_OES_fbo_render_mipmap GL_OES_mapbuffer GL_OES_packed_depth_stencil GL_OES_rgb8_rgba8 GL_OES_standard_derivatives GL_OES_texture_float GL_OES_texture_half_float GL_OES_vertex_array_object",
        _ => {
            set_error(m, gl::INVALID_ENUM);
            m.ret_u32(0);
            return;
        }
    };
    let p = m.alloc_static_cstr(s);
    m.fw.gles.strings.insert((api, name), p);
    m.ret_u32(p);
}

fn pixel_storei(m: &mut Machine) {
    let (pname, v): (u32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if pname == gl::UNPACK_ALIGNMENT {
        m.fw.gles.unpack_alignment = v;
    }
    unsafe { host_gl(m).PixelStorei(pname, v) };
}

fn read_pixels(m: &mut Machine) {
    let (x, y, w, h, format, ty, out): (i32, i32, i32, i32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if w <= 0 || h <= 0 {
        return;
    }
    let s = scale::framebuffer_scale(m, gl::READ_FRAMEBUFFER_BINDING);
    if s > 1 {
        scale::read_pixels(m, s, (x, y, w, h), format, ty, out);
        return;
    }
    let mut align = 4;
    unsafe { host_gl(m).GetIntegerv(gl::PACK_ALIGNMENT, &mut align) };
    let bpp = match (format, ty) {
        (gl::RGBA | gl::BGRA_EXT, gl::UNSIGNED_BYTE) => 4,
        (gl::RGB, gl::UNSIGNED_BYTE) => 3,
        (gl::ALPHA, gl::UNSIGNED_BYTE) => 1,
        (_, gl::UNSIGNED_SHORT_5_6_5 | gl::UNSIGNED_SHORT_4_4_4_4 | gl::UNSIGNED_SHORT_5_5_5_1) => 2,
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return;
        }
    };
    let row = (w as u32 * bpp).div_ceil(align as u32) * align as u32;
    let size = row * (h as u32 - 1) + w as u32 * bpp;
    let host_format = if format == gl::BGRA_EXT { gl::RGBA } else { format };
    let mut tmp = vec![0u8; size as usize];
    unsafe { host_gl(m).ReadPixels(x, y, w, h, host_format, ty, tmp.as_mut_ptr().cast()) };
    if format == gl::BGRA_EXT {
        for r in 0..h as usize {
            let s = r * row as usize;
            for p in tmp[s..s + w as usize * 4].as_chunks_mut::<4>().0.iter_mut() {
                p.swap(0, 2);
            }
        }
    }
    m.mem_mut().write_bytes(out, &tmp);
}

fn hint(m: &mut Machine) {
    let (target, mode): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    if is_es1(m) && es1::hint(m, target, mode) {
        return;
    }
    unsafe { host_gl(m).Hint(target, mode) };
}

fn set_uniform(m: &mut Machine, prog: Option<u32>, loc: i32, v: sso::UVal) {
    let target = prog.unwrap_or_else(|| sso::active_target(m));
    if sso::store(m, target, loc, &v) {
        return;
    }
    let cur = m.fw.gles.program;
    let g = host_gl(m);
    unsafe {
        if target != 0 && target != cur {
            g.UseProgram(target);
            v.apply(g, loc);
            g.UseProgram(cur);
        } else {
            v.apply(g, loc);
        }
    }
}

fn uniform_scalar(m: &mut Machine, comps: u32, kind: u8, program: bool) {
    let a: (u32, u32, u32, u32, u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let w = [a.0, a.1, a.2, a.3, a.4, a.5];
    let (prog, rest) = if program { (Some(w[0]), &w[1..]) } else { (None, &w[..]) };
    let v = sso::UVal { kind, comps, count: 1, words: rest[1..1 + comps as usize].to_vec() };
    set_uniform(m, prog, rest[0] as i32, v);
}

fn uniform_v(m: &mut Machine, comps: u32, kind: u8, program: bool) {
    let a: (u32, u32, u32, u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    let w = [a.0, a.1, a.2, a.3, a.4];
    let (prog, rest) = if program { (Some(w[0]), &w[1..]) } else { (None, &w[..]) };
    let (loc, count) = (rest[0] as i32, rest[1] as i32);
    let transpose = kind == 2 && rest[2] & 0xFF != 0;
    let ptr = if kind == 2 { rest[3] } else { rest[2] };
    if count < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if count == 0 {
        return;
    }
    if transpose {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    let per = if kind == 2 { comps * comps } else { comps };
    let words: Vec<u32> = (0..count as u32 * per).map(|i| m.mem().read_u32(ptr + i * 4)).collect();
    set_uniform(m, prog, loc, sso::UVal { kind, comps, count, words });
}

macro_rules! uniform_fns {
    ($($name:ident = $f:ident($c:expr, $k:expr, $p:expr);)*) => {
        $(fn $name(m: &mut Machine) {
            $f(m, $c, $k, $p)
        })*
    };
}

uniform_fns! {
    uniform1f = uniform_scalar(1, 0, false);
    uniform2f = uniform_scalar(2, 0, false);
    uniform3f = uniform_scalar(3, 0, false);
    uniform4f = uniform_scalar(4, 0, false);
    uniform1i = uniform_scalar(1, 1, false);
    uniform2i = uniform_scalar(2, 1, false);
    uniform3i = uniform_scalar(3, 1, false);
    uniform4i = uniform_scalar(4, 1, false);
    uniform1fv = uniform_v(1, 0, false);
    uniform2fv = uniform_v(2, 0, false);
    uniform3fv = uniform_v(3, 0, false);
    uniform4fv = uniform_v(4, 0, false);
    uniform1iv = uniform_v(1, 1, false);
    uniform2iv = uniform_v(2, 1, false);
    uniform3iv = uniform_v(3, 1, false);
    uniform4iv = uniform_v(4, 1, false);
    uniform_matrix2fv = uniform_v(2, 2, false);
    uniform_matrix3fv = uniform_v(3, 2, false);
    uniform_matrix4fv = uniform_v(4, 2, false);
    program_uniform1f = uniform_scalar(1, 0, true);
    program_uniform2f = uniform_scalar(2, 0, true);
    program_uniform3f = uniform_scalar(3, 0, true);
    program_uniform4f = uniform_scalar(4, 0, true);
    program_uniform1i = uniform_scalar(1, 1, true);
    program_uniform2i = uniform_scalar(2, 1, true);
    program_uniform3i = uniform_scalar(3, 1, true);
    program_uniform4i = uniform_scalar(4, 1, true);
    program_uniform1fv = uniform_v(1, 0, true);
    program_uniform2fv = uniform_v(2, 0, true);
    program_uniform3fv = uniform_v(3, 0, true);
    program_uniform4fv = uniform_v(4, 0, true);
    program_uniform1iv = uniform_v(1, 1, true);
    program_uniform2iv = uniform_v(2, 1, true);
    program_uniform3iv = uniform_v(3, 1, true);
    program_uniform4iv = uniform_v(4, 1, true);
    program_uniform_matrix2fv = uniform_v(2, 2, true);
    program_uniform_matrix3fv = uniform_v(3, 2, true);
    program_uniform_matrix4fv = uniform_v(4, 2, true);
}

fn vertex_attrib_v(m: &mut Machine, n: u32) {
    let (i, ptr): (u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let p = m.mem().bytes(ptr, n * 4).as_ptr().cast();
    let g = host_gl(m);
    unsafe {
        match n {
            1 => g.VertexAttrib1fv(i, p),
            2 => g.VertexAttrib2fv(i, p),
            3 => g.VertexAttrib3fv(i, p),
            _ => g.VertexAttrib4fv(i, p),
        }
    }
}

fn vertex_attrib1fv(m: &mut Machine) {
    vertex_attrib_v(m, 1)
}
fn vertex_attrib2fv(m: &mut Machine) {
    vertex_attrib_v(m, 2)
}
fn vertex_attrib3fv(m: &mut Machine) {
    vertex_attrib_v(m, 3)
}
fn vertex_attrib4fv(m: &mut Machine) {
    vertex_attrib_v(m, 4)
}

fn debug_marker(m: &mut Machine) {
    if !require_context(m) {
    }
}

fn label_object(m: &mut Machine) {
    if !require_context(m) {
    }
}

fn eagl_get_version(m: &mut Machine) {
    let (major, minor): (GuestPtr, GuestPtr) = m.args();
    if major != 0 {
        m.mem_mut().write_u32(major, 1);
    }
    if minor != 0 {
        m.mem_mut().write_u32(minor, 0);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_EAGLGetVersion", eagl_get_version),
    ("_glActiveTexture", tex::active_texture),
    ("_glAttachShader", attach_shader),
    ("_glBindAttribLocation", bind_attrib_location),
    ("_glBindBuffer", bind_buffer),
    ("_glBindFramebuffer", bind_framebuffer),
    ("_glBindFramebufferOES", bind_framebuffer),
    ("_glBindRenderbuffer", bind_renderbuffer),
    ("_glBindRenderbufferOES", bind_renderbuffer),
    ("_glBindTexture", tex::bind_texture),
    ("_glBindVertexArrayOES", bind_vertex_array),
    ("_glBlendColor", blend_color),
    ("_glBlendEquation", blend_equation),
    ("_glBlendEquationOES", blend_equation),
    ("_glBlendEquationSeparate", blend_equation_separate),
    ("_glBlendEquationSeparateOES", blend_equation_separate),
    ("_glBlendFunc", blend_func),
    ("_glBlendFuncSeparate", blend_func_separate),
    ("_glBlendFuncSeparateOES", blend_func_separate),
    ("_glBlitFramebuffer", blit_framebuffer),
    ("_glBufferData", buffer_data),
    ("_glBufferSubData", buffer_sub_data),
    ("_glCheckFramebufferStatus", check_framebuffer_status),
    ("_glCheckFramebufferStatusOES", check_framebuffer_status),
    ("_glClear", clear),
    ("_glClearColor", clear_color),
    ("_glClearDepthf", clear_depthf),
    ("_glClearStencil", clear_stencil),
    ("_glColorMask", color_mask),
    ("_glCompileShader", compile_shader),
    ("_glCompressedTexImage2D", tex::compressed_tex_image_2d),
    ("_glCompressedTexSubImage2D", tex::compressed_tex_sub_image_2d),
    ("_glCopyTexImage2D", tex::copy_tex_image_2d),
    ("_glCopyTexSubImage2D", tex::copy_tex_sub_image_2d),
    ("_glCreateProgram", create_program),
    ("_glCreateShader", create_shader),
    ("_glCullFace", cull_face),
    ("_glDeleteBuffers", delete_buffers),
    ("_glDeleteFramebuffers", delete_framebuffers),
    ("_glDeleteFramebuffersOES", delete_framebuffers),
    ("_glDeleteProgram", delete_program),
    ("_glDeleteRenderbuffers", delete_renderbuffers),
    ("_glDeleteRenderbuffersOES", delete_renderbuffers),
    ("_glDeleteShader", delete_shader),
    ("_glDeleteTextures", tex::delete_textures),
    ("_glDeleteVertexArraysOES", delete_vertex_arrays),
    ("_glDepthFunc", depth_func),
    ("_glDepthMask", depth_mask),
    ("_glDepthRangef", depth_rangef),
    ("_glDetachShader", detach_shader),
    ("_glDisable", query::disable),
    ("_glDisableVertexAttribArray", draw::disable_vertex_attrib_array),
    ("_glDiscardFramebufferEXT", discard_framebuffer),
    ("_glInvalidateFramebuffer", discard_framebuffer),
    ("_glDrawArrays", draw::draw_arrays),
    ("_glDrawElements", draw::draw_elements),
    ("_glEnable", query::enable),
    ("_glEnableVertexAttribArray", draw::enable_vertex_attrib_array),
    ("_glFinish", finish),
    ("_glFlush", flush),
    ("_glFramebufferRenderbuffer", framebuffer_renderbuffer),
    ("_glFramebufferRenderbufferOES", framebuffer_renderbuffer),
    ("_glFramebufferTexture2D", framebuffer_texture_2d),
    ("_glFramebufferTexture2DOES", framebuffer_texture_2d),
    ("_glFrontFace", front_face),
    ("_glGenBuffers", gen_buffers),
    ("_glGenFramebuffers", gen_framebuffers),
    ("_glGenFramebuffersOES", gen_framebuffers),
    ("_glGenRenderbuffers", gen_renderbuffers),
    ("_glGenRenderbuffersOES", gen_renderbuffers),
    ("_glGenTextures", gen_textures),
    ("_glGenVertexArraysOES", gen_vertex_arrays),
    ("_glGenerateMipmap", tex::generate_mipmap),
    ("_glGenerateMipmapOES", tex::generate_mipmap),
    ("_glGetActiveAttrib", get_active_attrib),
    ("_glGetActiveUniform", get_active_uniform),
    ("_glGetAttachedShaders", get_attached_shaders),
    ("_glGetAttribLocation", get_attrib_location),
    ("_glGetBooleanv", query::get_booleanv),
    ("_glGetBufferParameteriv", get_buffer_parameteriv),
    ("_glGetBufferPointervOES", get_buffer_pointerv),
    ("_glGetError", get_error),
    ("_glGetFixedv", query::get_fixedv),
    ("_glGetFloatv", query::get_floatv),
    ("_glGetFramebufferAttachmentParameteriv", get_framebuffer_attachment_parameteriv),
    ("_glGetFramebufferAttachmentParameterivOES", get_framebuffer_attachment_parameteriv),
    ("_glGetIntegerv", query::get_integerv),
    ("_glGetProgramInfoLog", get_program_info_log),
    ("_glGetProgramiv", get_programiv),
    ("_glGetProgramBinary", get_program_binary),
    ("_glProgramBinary", program_binary),
    ("_glGetRenderbufferParameteriv", get_renderbuffer_parameteriv),
    ("_glGetRenderbufferParameterivOES", get_renderbuffer_parameteriv),
    ("_glGetShaderInfoLog", get_shader_info_log),
    ("_glGetShaderPrecisionFormat", get_shader_precision_format),
    ("_glGetShaderSource", get_shader_source),
    ("_glGetShaderiv", get_shaderiv),
    ("_glGetString", get_string),
    ("_glGetTexParameterfv", tex::get_tex_parameterfv),
    ("_glGetTexParameteriv", tex::get_tex_parameteriv),
    ("_glGetTexParameterxv", tex::get_tex_parameterxv),
    ("_glGetUniformLocation", get_uniform_location),
    ("_glGetUniformfv", get_uniformfv),
    ("_glGetUniformiv", get_uniformiv),
    ("_glGetVertexAttribPointerv", draw::get_vertex_attrib_pointerv),
    ("_glGetVertexAttribfv", draw::get_vertex_attribfv),
    ("_glGetVertexAttribiv", draw::get_vertex_attribiv),
    ("_glHint", hint),
    ("_glInsertEventMarkerEXT", debug_marker),
    ("_glIsBuffer", is_buffer),
    ("_glIsEnabled", query::is_enabled),
    ("_glIsFramebuffer", is_framebuffer),
    ("_glIsFramebufferOES", is_framebuffer),
    ("_glIsProgram", is_program),
    ("_glIsRenderbuffer", is_renderbuffer),
    ("_glIsRenderbufferOES", is_renderbuffer),
    ("_glIsShader", is_shader),
    ("_glIsTexture", is_texture),
    ("_glIsVertexArrayOES", is_vertex_array),
    ("_glLabelObjectEXT", label_object),
    ("_glLineWidth", line_width),
    ("_glLinkProgram", link_program),
    ("_glMapBufferOES", map_buffer),
    ("_glPixelStorei", pixel_storei),
    ("_glPolygonOffset", polygon_offset),
    ("_glPopGroupMarkerEXT", debug_marker),
    ("_glPushGroupMarkerEXT", debug_marker),
    ("_glReadPixels", read_pixels),
    ("_glReleaseShaderCompiler", release_shader_compiler),
    ("_glRenderbufferStorage", renderbuffer_storage),
    ("_glRenderbufferStorageMultisampleAPPLE", renderbuffer_storage_multisample),
    ("_glRenderbufferStorageMultisample", renderbuffer_storage_multisample),
    ("_glRenderbufferStorageOES", renderbuffer_storage),
    ("_glResolveMultisampleFramebufferAPPLE", resolve_multisample_framebuffer),
    ("_glSampleCoverage", sample_coverage),
    ("_glScissor", scale::scissor),
    ("_glShaderBinary", shader_binary),
    ("_glShaderSource", shader_source),
    ("_glStencilFunc", stencil_func),
    ("_glStencilFuncSeparate", stencil_func_separate),
    ("_glStencilMask", stencil_mask),
    ("_glStencilMaskSeparate", stencil_mask_separate),
    ("_glStencilOp", stencil_op),
    ("_glStencilOpSeparate", stencil_op_separate),
    ("_glTexImage2D", tex::tex_image_2d),
    ("_glTexParameterf", tex::tex_parameterf),
    ("_glTexParameterfv", tex::tex_parameterfv),
    ("_glTexParameteri", tex::tex_parameteri),
    ("_glTexParameteriv", tex::tex_parameteriv),
    ("_glTexParameterx", tex::tex_parameterx),
    ("_glTexParameterxv", tex::tex_parameterxv),
    ("_glTexSubImage2D", tex::tex_sub_image_2d),
    ("_glUniform1f", uniform1f),
    ("_glUniform1fv", uniform1fv),
    ("_glUniform1i", uniform1i),
    ("_glUniform1iv", uniform1iv),
    ("_glUniform2f", uniform2f),
    ("_glUniform2fv", uniform2fv),
    ("_glUniform2i", uniform2i),
    ("_glUniform2iv", uniform2iv),
    ("_glUniform3f", uniform3f),
    ("_glUniform3fv", uniform3fv),
    ("_glUniform3i", uniform3i),
    ("_glUniform3iv", uniform3iv),
    ("_glUniform4f", uniform4f),
    ("_glUniform4fv", uniform4fv),
    ("_glUniform4i", uniform4i),
    ("_glUniform4iv", uniform4iv),
    ("_glUniformMatrix2fv", uniform_matrix2fv),
    ("_glUniformMatrix3fv", uniform_matrix3fv),
    ("_glUniformMatrix4fv", uniform_matrix4fv),
    ("_glUnmapBufferOES", unmap_buffer),
    ("_glUseProgram", use_program),
    ("_glValidateProgram", validate_program),
    ("_glVertexAttrib1f", vertex_attrib1f),
    ("_glVertexAttrib1fv", vertex_attrib1fv),
    ("_glVertexAttrib2f", vertex_attrib2f),
    ("_glVertexAttrib2fv", vertex_attrib2fv),
    ("_glVertexAttrib3f", vertex_attrib3f),
    ("_glVertexAttrib3fv", vertex_attrib3fv),
    ("_glVertexAttrib4f", vertex_attrib4f),
    ("_glVertexAttrib4fv", vertex_attrib4fv),
    ("_glVertexAttribPointer", draw::vertex_attrib_pointer),
    ("_glViewport", scale::viewport),
    ("_glActiveShaderProgramEXT", sso::active_shader_program),
    ("_glBindProgramPipelineEXT", sso::bind_program_pipeline),
    ("_glCreateShaderProgramvEXT", sso::create_shader_programv),
    ("_glDeleteProgramPipelinesEXT", sso::delete_program_pipelines),
    ("_glGenProgramPipelinesEXT", sso::gen_program_pipelines),
    ("_glGetProgramPipelineInfoLogEXT", sso::get_program_pipeline_info_log),
    ("_glGetProgramPipelineivEXT", sso::get_program_pipelineiv),
    ("_glIsProgramPipelineEXT", sso::is_program_pipeline),
    ("_glProgramParameteriEXT", sso::program_parameteri),
    ("_glUseProgramStagesEXT", sso::use_program_stages),
    ("_glValidateProgramPipelineEXT", sso::validate_program_pipeline),
    ("_glProgramUniform1fEXT", program_uniform1f),
    ("_glProgramUniform1fvEXT", program_uniform1fv),
    ("_glProgramUniform1iEXT", program_uniform1i),
    ("_glProgramUniform1ivEXT", program_uniform1iv),
    ("_glProgramUniform2fEXT", program_uniform2f),
    ("_glProgramUniform2fvEXT", program_uniform2fv),
    ("_glProgramUniform2iEXT", program_uniform2i),
    ("_glProgramUniform2ivEXT", program_uniform2iv),
    ("_glProgramUniform3fEXT", program_uniform3f),
    ("_glProgramUniform3fvEXT", program_uniform3fv),
    ("_glProgramUniform3iEXT", program_uniform3i),
    ("_glProgramUniform3ivEXT", program_uniform3iv),
    ("_glProgramUniform4fEXT", program_uniform4f),
    ("_glProgramUniform4fvEXT", program_uniform4fv),
    ("_glProgramUniform4iEXT", program_uniform4i),
    ("_glProgramUniform4ivEXT", program_uniform4iv),
    ("_glProgramUniformMatrix2fvEXT", program_uniform_matrix2fv),
    ("_glProgramUniformMatrix3fvEXT", program_uniform_matrix3fv),
    ("_glProgramUniformMatrix4fvEXT", program_uniform_matrix4fv),
    ("_glBeginQuery", begin_query),
    ("_glBeginQueryEXT", begin_query),
    ("_glBeginTransformFeedback", begin_transform_feedback),
    ("_glBindBufferBase", bind_buffer_base),
    ("_glBindTransformFeedback", bind_transform_feedback),
    ("_glBindVertexArray", bind_vertex_array),
    ("_glDeleteQueries", delete_queries),
    ("_glDeleteQueriesEXT", delete_queries),
    ("_glDeleteTransformFeedbacks", delete_transform_feedbacks),
    ("_glDeleteVertexArrays", delete_vertex_arrays),
    ("_glDrawBuffers", draw_buffers),
    ("_glEndQuery", end_query),
    ("_glEndQueryEXT", end_query),
    ("_glEndTransformFeedback", end_transform_feedback),
    ("_glGenQueries", gen_queries),
    ("_glGenQueriesEXT", gen_queries),
    ("_glGenTransformFeedbacks", gen_transform_feedbacks),
    ("_glGenVertexArrays", gen_vertex_arrays),
    ("_glGetBufferPointerv", get_buffer_pointerv),
    ("_glGetQueryObjectuiv", get_query_objectuiv),
    ("_glGetQueryObjectuivEXT", get_query_objectuiv),
    ("_glGetQueryiv", get_queryiv),
    ("_glGetQueryivEXT", get_queryiv),
    ("_glIsVertexArray", is_vertex_array),
    ("_glMapBufferRange", map_buffer_range),
    ("_glFlushMappedBufferRange", flush_mapped_buffer_range),
    ("_glFlushMappedBufferRangeEXT", flush_mapped_buffer_range),
    ("_glGetUniformBlockIndex", get_uniform_block_index),
    ("_glUniformBlockBinding", uniform_block_binding),
    ("_glGetActiveUniformBlockiv", get_active_uniform_blockiv),
    ("_glGetActiveUniformBlockName", get_active_uniform_block_name),
    ("_glGetActiveUniformsiv", get_active_uniformsiv),
    ("_glReadBuffer", read_buffer),
    ("_glFenceSync", fence_sync),
    ("_glFenceSyncAPPLE", fence_sync),
    ("_glClientWaitSync", client_wait_sync),
    ("_glClientWaitSyncAPPLE", client_wait_sync),
    ("_glDeleteSync", delete_sync),
    ("_glDeleteSyncAPPLE", delete_sync),
    ("_glBindBufferRange", bind_buffer_range),
    ("_glGetTransformFeedbackVarying", get_transform_feedback_varying),
    ("_glTexStorage2D", tex_storage_2d),
    ("_glTexStorage2DEXT", tex_storage_2d),
    ("_glTexStorage3D", tex_storage_3d),
    ("_glCompressedTexImage3D", compressed_tex_image_3d),
    ("_glCompressedTexSubImage3D", compressed_tex_sub_image_3d),
    ("_glDrawArraysInstanced", draw::draw_arrays_instanced),
    ("_glDrawArraysInstancedEXT", draw::draw_arrays_instanced),
    ("_glDrawElementsInstanced", draw::draw_elements_instanced),
    ("_glDrawElementsInstancedEXT", draw::draw_elements_instanced),
    ("_glVertexAttribDivisor", draw::vertex_attrib_divisor),
    ("_glVertexAttribDivisorEXT", draw::vertex_attrib_divisor),
    ("_glTexImage3D", tex::tex_image_3d),
    ("_glTexSubImage3D", tex::tex_sub_image_3d),
    ("_glTransformFeedbackVaryings", transform_feedback_varyings),
    ("_glVertexAttribIPointer", vertex_attrib_i_pointer),
    ("_glMapBufferRangeEXT", map_buffer_range),
    ("_glUnmapBuffer", unmap_buffer),
    ("_glWaitSync", wait_sync),
    ("_glWaitSyncAPPLE", wait_sync),
    ("_glGenSamplers", gen_samplers),
    ("_glDeleteSamplers", delete_samplers),
    ("_glBindSampler", bind_sampler),
    ("_glIsSampler", is_sampler),
    ("_glSamplerParameteri", sampler_parameteri),
    ("_glSamplerParameterf", sampler_parameterf),
    ("_glSamplerParameteriv", sampler_parameteriv),
    ("_glSamplerParameterfv", sampler_parameterfv),
    ("_glGetSamplerParameteriv", get_sampler_parameteriv),
    ("_glGetSamplerParameterfv", get_sampler_parameterfv),
    ("_glClearBufferfv", clear_bufferfv),
    ("_glClearBufferiv", clear_bufferiv),
    ("_glClearBufferuiv", clear_bufferuiv),
    ("_glClearBufferfi", clear_bufferfi),
];

pub const DATA: &[(&str, DataFn)] = eagl::DATA;
pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[eagl::CLASSES];
pub const ES1_FUNCTIONS: &[(&str, HostFn)] = es1::FUNCTIONS;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discard_keeps_colour_and_drops_depth_and_stencil() {
        assert!(retains_on_discard(gl::COLOR_ATTACHMENT0));
        assert!(retains_on_discard(gl::COLOR_ATTACHMENT0 + 3));
        assert!(retains_on_discard(gl::COLOR));
        assert!(!retains_on_discard(gl::DEPTH_ATTACHMENT));
        assert!(!retains_on_discard(gl::STENCIL_ATTACHMENT));
        assert!(!retains_on_discard(gl::DEPTH));
    }
}

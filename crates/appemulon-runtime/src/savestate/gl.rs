use super::serial::Bytes;
use crate::gles::{Kind, LinkRecord, Objects};
use appemulon_host::gl;
use appemulon_host::gl::types::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{c_void, CString};

type TexLevelParameteriv = unsafe extern "system" fn(GLenum, GLint, GLenum, *mut GLint);

const MAX_ANISOTROPY: u32 = 0x84FE;
const TEXTURE_WIDTH: u32 = 0x1000;
const TEXTURE_HEIGHT: u32 = 0x1001;
const TEXTURE_INTERNAL_FORMAT: u32 = 0x1003;
const CUBE_FACES: [u32; 6] = [
    gl::TEXTURE_CUBE_MAP_POSITIVE_X,
    gl::TEXTURE_CUBE_MAP_NEGATIVE_X,
    gl::TEXTURE_CUBE_MAP_POSITIVE_Y,
    gl::TEXTURE_CUBE_MAP_NEGATIVE_Y,
    gl::TEXTURE_CUBE_MAP_POSITIVE_Z,
    gl::TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

#[derive(Default, Serialize, Deserialize)]
pub struct GlSnapshot {
    textures: Vec<TexObj>,
    buffers: Vec<BufObj>,
    renderbuffers: Vec<RbObj>,
    framebuffers: Vec<FbObj>,
    vaos: Vec<VaoObj>,
    default_vao: VaoState,
    shaders: Vec<ShaderObj>,
    programs: Vec<ProgObj>,
    state: Global,
}

#[derive(Serialize, Deserialize)]
struct TexObj {
    name: u32,
    target: u32,
    immutable: i32,
    levels: Vec<TexLevel>,
    params: Vec<(u32, i32)>,
    lods: (f32, f32),
    anisotropy: Option<f32>,
}

#[derive(Serialize, Deserialize)]
struct TexLevel {
    face: u32,
    level: i32,
    internal: i32,
    width: i32,
    height: i32,
    read: Readback,
    data: Bytes,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Readback {
    None,
    Unorm,
    Float,
    Depth,
}

#[derive(Serialize, Deserialize)]
struct BufObj {
    name: u32,
    store: Option<(u32, Bytes)>,
}

#[derive(Serialize, Deserialize)]
struct RbObj {
    name: u32,
    store: Option<RbStore>,
}

#[derive(Serialize, Deserialize)]
struct RbStore {
    internal: u32,
    width: i32,
    height: i32,
    samples: i32,
    read: Readback,
    data: Bytes,
}

#[derive(Serialize, Deserialize)]
struct FbObj {
    name: u32,
    created: bool,
    attachments: Vec<Attachment>,
}

#[derive(Serialize, Deserialize)]
struct Attachment {
    point: u32,
    kind: u32,
    object: u32,
    level: i32,
    face: u32,
}

#[derive(Serialize, Deserialize)]
struct VaoObj {
    name: u32,
    created: bool,
    state: VaoState,
}

#[derive(Default, Serialize, Deserialize)]
struct VaoState {
    attribs: Vec<AttribState>,
    element: u32,
}

#[derive(Serialize, Deserialize)]
struct AttribState {
    enabled: bool,
    size: i32,
    ty: u32,
    normalized: bool,
    integer: bool,
    stride: i32,
    offset: u64,
    buffer: u32,
    divisor: u32,
}

#[derive(Serialize, Deserialize)]
struct ShaderObj {
    name: u32,
    kind: u32,
    source: String,
    compiled: bool,
}

#[derive(Serialize, Deserialize)]
struct ProgObj {
    name: u32,
    link: Option<LinkRecord>,
    attached: Vec<u32>,
    uniforms: Vec<Uniform>,
}

#[derive(Serialize, Deserialize)]
struct Uniform {
    name: String,
    location: i32,
    ty: u32,
    values: Vec<u32>,
}

#[derive(Default, Serialize, Deserialize)]
struct Global {
    ints: Vec<(u32, Vec<i32>)>,
    floats: Vec<(u32, Vec<f32>)>,
    enables: Vec<(u32, bool)>,
    units: Vec<(u32, u32)>,
    current_attribs: Vec<[f32; 4]>,
}

const ENABLES: [u32; 11] = [
    gl::BLEND,
    gl::CULL_FACE,
    gl::DEPTH_TEST,
    gl::DITHER,
    gl::POLYGON_OFFSET_FILL,
    gl::SAMPLE_ALPHA_TO_COVERAGE,
    gl::SAMPLE_COVERAGE,
    gl::SCISSOR_TEST,
    gl::STENCIL_TEST,
    gl::PRIMITIVE_RESTART_FIXED_INDEX,
    gl::RASTERIZER_DISCARD,
];

const INTS: [(u32, usize); 38] = [
    (gl::ACTIVE_TEXTURE, 1),
    (gl::ARRAY_BUFFER_BINDING, 1),
    (gl::VERTEX_ARRAY_BINDING, 1),
    (gl::DRAW_FRAMEBUFFER_BINDING, 1),
    (gl::READ_FRAMEBUFFER_BINDING, 1),
    (gl::RENDERBUFFER_BINDING, 1),
    (gl::CURRENT_PROGRAM, 1),
    (gl::COPY_READ_BUFFER_BINDING, 1),
    (gl::COPY_WRITE_BUFFER_BINDING, 1),
    (gl::PIXEL_PACK_BUFFER_BINDING, 1),
    (gl::PIXEL_UNPACK_BUFFER_BINDING, 1),
    (gl::BLEND_SRC_RGB, 1),
    (gl::BLEND_DST_RGB, 1),
    (gl::BLEND_SRC_ALPHA, 1),
    (gl::BLEND_DST_ALPHA, 1),
    (gl::BLEND_EQUATION_RGB, 1),
    (gl::BLEND_EQUATION_ALPHA, 1),
    (gl::COLOR_WRITEMASK, 4),
    (gl::DEPTH_WRITEMASK, 1),
    (gl::DEPTH_FUNC, 1),
    (gl::STENCIL_CLEAR_VALUE, 1),
    (gl::CULL_FACE_MODE, 1),
    (gl::FRONT_FACE, 1),
    (gl::SCISSOR_BOX, 4),
    (gl::VIEWPORT, 4),
    (gl::STENCIL_FUNC, 1),
    (gl::STENCIL_REF, 1),
    (gl::STENCIL_VALUE_MASK, 1),
    (gl::STENCIL_WRITEMASK, 1),
    (gl::STENCIL_FAIL, 1),
    (gl::STENCIL_PASS_DEPTH_FAIL, 1),
    (gl::STENCIL_PASS_DEPTH_PASS, 1),
    (gl::STENCIL_BACK_FUNC, 1),
    (gl::STENCIL_BACK_REF, 1),
    (gl::STENCIL_BACK_VALUE_MASK, 1),
    (gl::STENCIL_BACK_WRITEMASK, 1),
    (gl::STENCIL_BACK_FAIL, 1),
    (gl::STENCIL_BACK_PASS_DEPTH_FAIL, 1),
];

const MORE_INTS: [(u32, usize); 14] = [
    (gl::STENCIL_BACK_PASS_DEPTH_PASS, 1),
    (gl::PACK_ALIGNMENT, 1),
    (gl::UNPACK_ALIGNMENT, 1),
    (gl::PACK_ROW_LENGTH, 1),
    (gl::PACK_SKIP_ROWS, 1),
    (gl::PACK_SKIP_PIXELS, 1),
    (gl::UNPACK_ROW_LENGTH, 1),
    (gl::UNPACK_IMAGE_HEIGHT, 1),
    (gl::UNPACK_SKIP_ROWS, 1),
    (gl::UNPACK_SKIP_PIXELS, 1),
    (gl::UNPACK_SKIP_IMAGES, 1),
    (gl::SAMPLE_COVERAGE_INVERT, 1),
    (gl::GENERATE_MIPMAP_HINT, 1),
    (gl::FRAGMENT_SHADER_DERIVATIVE_HINT, 1),
];

const FLOATS: [(u32, usize); 8] = [
    (gl::BLEND_COLOR, 4),
    (gl::DEPTH_RANGE, 2),
    (gl::COLOR_CLEAR_VALUE, 4),
    (gl::DEPTH_CLEAR_VALUE, 1),
    (gl::LINE_WIDTH, 1),
    (gl::POLYGON_OFFSET_FACTOR, 1),
    (gl::POLYGON_OFFSET_UNITS, 1),
    (gl::SAMPLE_COVERAGE_VALUE, 1),
];

const TEX_PARAMS: [u32; 12] = [
    gl::TEXTURE_MIN_FILTER,
    gl::TEXTURE_MAG_FILTER,
    gl::TEXTURE_WRAP_S,
    gl::TEXTURE_WRAP_T,
    gl::TEXTURE_WRAP_R,
    gl::TEXTURE_SWIZZLE_R,
    gl::TEXTURE_SWIZZLE_G,
    gl::TEXTURE_SWIZZLE_B,
    gl::TEXTURE_SWIZZLE_A,
    gl::TEXTURE_BASE_LEVEL,
    gl::TEXTURE_MAX_LEVEL,
    gl::TEXTURE_COMPARE_MODE,
];

struct Gl<'a> {
    g: &'a gl::Gles2,
    level_param: TexLevelParameteriv,
    anisotropy: bool,
}

fn level_query(host: &appemulon_host::Host) -> Result<TexLevelParameteriv, String> {
    let p = host.proc_address(c"glGetTexLevelParameteriv");
    if p.is_null() {
        return Err("the GPU driver lacks glGetTexLevelParameteriv (OpenGL ES 3.1), which save states need to read textures".to_string());
    }
    Ok(unsafe { std::mem::transmute::<*const c_void, TexLevelParameteriv>(p) })
}

unsafe fn has_extension(g: &gl::Gles2, name: &str) -> bool {
    let mut n = 0;
    g.GetIntegerv(gl::NUM_EXTENSIONS, &mut n);
    for i in 0..n.max(0) as u32 {
        let s = g.GetStringi(gl::EXTENSIONS, i);
        if !s.is_null() && std::ffi::CStr::from_ptr(s.cast()).to_bytes() == name.as_bytes() {
            return true;
        }
    }
    false
}

fn context<'a>(host: &'a appemulon_host::Host) -> Result<Gl<'a>, String> {
    let level_param = level_query(host)?;
    let anisotropy = unsafe { has_extension(&host.gl, "GL_EXT_texture_filter_anisotropic") };
    Ok(Gl { g: &host.gl, level_param, anisotropy })
}

unsafe fn drain_errors(g: &gl::Gles2) {
    for _ in 0..32 {
        if g.GetError() == gl::NO_ERROR {
            break;
        }
    }
}

unsafe fn int(g: &gl::Gles2, pname: u32) -> i32 {
    let mut v = [0i32; 4];
    g.GetIntegerv(pname, v.as_mut_ptr());
    v[0]
}

fn classify(internal: u32) -> Readback {
    match internal {
        gl::DEPTH_COMPONENT16 | gl::DEPTH_COMPONENT24 | gl::DEPTH_COMPONENT32F | gl::DEPTH24_STENCIL8 | gl::DEPTH32F_STENCIL8 | gl::DEPTH_COMPONENT | gl::DEPTH_STENCIL => Readback::Depth,
        gl::R16F | gl::R32F | gl::RG16F | gl::RG32F | gl::RGB16F | gl::RGB32F | gl::RGBA16F | gl::RGBA32F | gl::R11F_G11F_B10F | gl::RGB9_E5 => Readback::Float,
        gl::R8UI | gl::R8I | gl::R16UI | gl::R16I | gl::R32UI | gl::R32I | gl::RG8UI | gl::RG8I | gl::RG16UI | gl::RG16I | gl::RG32UI | gl::RG32I | gl::RGB8UI | gl::RGB8I | gl::RGB16UI | gl::RGB16I | gl::RGB32UI | gl::RGB32I | gl::RGBA8UI | gl::RGBA8I | gl::RGB10_A2UI | gl::RGBA16UI | gl::RGBA16I | gl::RGBA32UI | gl::RGBA32I | gl::STENCIL_INDEX8 => Readback::None,
        _ => Readback::Unorm,
    }
}

fn upload_layout(internal: u32, read: Readback) -> (u32, u32, usize) {
    match read {
        Readback::Depth => match internal {
            gl::DEPTH_COMPONENT32F => (gl::DEPTH_COMPONENT, gl::FLOAT, 4),
            gl::DEPTH24_STENCIL8 | gl::DEPTH_STENCIL => (gl::DEPTH_STENCIL, gl::UNSIGNED_INT_24_8, 4),
            gl::DEPTH32F_STENCIL8 => (gl::DEPTH_STENCIL, gl::FLOAT_32_UNSIGNED_INT_24_8_REV, 8),
            _ => (gl::DEPTH_COMPONENT, gl::UNSIGNED_INT, 4),
        },
        Readback::Float => match internal {
            gl::R16F | gl::R32F => (gl::RED, gl::FLOAT, 4),
            gl::RG16F | gl::RG32F => (gl::RG, gl::FLOAT, 8),
            gl::RGB16F | gl::RGB32F | gl::R11F_G11F_B10F | gl::RGB9_E5 => (gl::RGB, gl::FLOAT, 12),
            _ => (gl::RGBA, gl::FLOAT, 16),
        },
        _ => match internal {
            gl::LUMINANCE => (gl::LUMINANCE, gl::UNSIGNED_BYTE, 1),
            gl::ALPHA => (gl::ALPHA, gl::UNSIGNED_BYTE, 1),
            gl::LUMINANCE_ALPHA => (gl::LUMINANCE_ALPHA, gl::UNSIGNED_BYTE, 2),
            gl::R8 => (gl::RED, gl::UNSIGNED_BYTE, 1),
            gl::RG8 => (gl::RG, gl::UNSIGNED_BYTE, 2),
            gl::RGB | gl::RGB8 | gl::RGB565 | gl::SRGB8 => (gl::RGB, gl::UNSIGNED_BYTE, 3),
            _ => (gl::RGBA, gl::UNSIGNED_BYTE, 4),
        },
    }
}

fn pack(internal: u32, read: Readback, rgba: &[u8], texels: usize) -> Vec<u8> {
    let (_, _, bpp) = upload_layout(internal, read);
    let mut out = Vec::with_capacity(texels * bpp);
    match read {
        Readback::Unorm => {
            for px in rgba.as_chunks::<4>().0.iter().take(texels) {
                match bpp {
                    1 if internal == gl::ALPHA => out.push(px[3]),
                    1 => out.push(px[0]),
                    2 if internal == gl::LUMINANCE_ALPHA => out.extend_from_slice(&[px[0], px[3]]),
                    2 => out.extend_from_slice(&px[..2]),
                    3 => out.extend_from_slice(&px[..3]),
                    _ => out.extend_from_slice(px),
                }
            }
        }
        Readback::Float => {
            let n = bpp / 4;
            for px in rgba.as_chunks::<16>().0.iter().take(texels) {
                out.extend_from_slice(&px[..n * 4]);
            }
        }
        Readback::Depth => {
            for px in rgba.as_chunks::<16>().0.iter().take(texels) {
                let d = f32::from_le_bytes([px[0], px[1], px[2], px[3]]).clamp(0.0, 1.0);
                match internal {
                    gl::DEPTH_COMPONENT32F => out.extend_from_slice(&d.to_le_bytes()),
                    gl::DEPTH24_STENCIL8 | gl::DEPTH_STENCIL => out.extend_from_slice(&((((d as f64) * 16777215.0).round() as u32) << 8).to_le_bytes()),
                    gl::DEPTH32F_STENCIL8 => {
                        out.extend_from_slice(&d.to_le_bytes());
                        out.extend_from_slice(&0u32.to_le_bytes());
                    }
                    _ => out.extend_from_slice(&(((d as f64) * 4294967295.0).round() as u32).to_le_bytes()),
                }
            }
        }
        Readback::None => {}
    }
    out
}

const READ_VS: &str = "#version 300 es
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

const READ_2D_FS: &str = "#version 300 es
precision highp float;
uniform highp sampler2D t;
out vec4 o;
void main() {
    o = texelFetch(t, ivec2(gl_FragCoord.xy), 0);
}
";

const READ_CUBE_FS: &str = "#version 300 es
precision highp float;
uniform highp samplerCube t;
uniform int face;
uniform vec2 size;
out vec4 o;
void main() {
    vec2 uv = gl_FragCoord.xy / size * 2.0 - 1.0;
    float s = uv.x;
    float r = uv.y;
    vec3 d;
    if (face == 0) d = vec3(1.0, -r, -s);
    else if (face == 1) d = vec3(-1.0, -r, s);
    else if (face == 2) d = vec3(s, 1.0, r);
    else if (face == 3) d = vec3(s, -1.0, -r);
    else if (face == 4) d = vec3(s, -r, 1.0);
    else d = vec3(-s, -r, -1.0);
    o = textureLod(t, d, 0.0);
}
";

unsafe fn compile(g: &gl::Gles2, vs: &str, fs: &str) -> Result<u32, String> {
    let p = g.CreateProgram();
    for (kind, src) in [(gl::VERTEX_SHADER, vs), (gl::FRAGMENT_SHADER, fs)] {
        let sh = g.CreateShader(kind);
        let ptr = src.as_ptr() as *const GLchar;
        let len = src.len() as i32;
        g.ShaderSource(sh, 1, &ptr, &len);
        g.CompileShader(sh);
        g.AttachShader(p, sh);
        g.DeleteShader(sh);
    }
    g.LinkProgram(p);
    let mut ok = 0;
    g.GetProgramiv(p, gl::LINK_STATUS, &mut ok);
    if ok == 0 {
        g.DeleteProgram(p);
        return Err("the save state texture reader shader did not link".to_string());
    }
    Ok(p)
}

struct Reader {
    p2d: u32,
    pcube: u32,
    vao: u32,
    fbo: u32,
    float_ok: bool,
}

impl Reader {
    unsafe fn new(g: &gl::Gles2) -> Result<Reader, String> {
        let p2d = compile(g, READ_VS, READ_2D_FS)?;
        let pcube = compile(g, READ_VS, READ_CUBE_FS)?;
        let (mut vao, mut fbo) = (0, 0);
        g.GenVertexArrays(1, &mut vao);
        g.GenFramebuffers(1, &mut fbo);
        let float_ok = has_extension(g, "GL_EXT_color_buffer_float");
        for c in ENABLES {
            g.Disable(c);
        }
        g.ColorMask(1, 1, 1, 1);
        g.PixelStorei(gl::PACK_ALIGNMENT, 1);
        g.PixelStorei(gl::PACK_ROW_LENGTH, 0);
        g.PixelStorei(gl::PACK_SKIP_ROWS, 0);
        g.PixelStorei(gl::PACK_SKIP_PIXELS, 0);
        g.BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
        Ok(Reader { p2d, pcube, vao, fbo, float_ok })
    }

    unsafe fn finish(&self, g: &gl::Gles2) {
        g.DeleteProgram(self.p2d);
        g.DeleteProgram(self.pcube);
        g.DeleteVertexArrays(1, &self.vao);
        g.DeleteFramebuffers(1, &self.fbo);
    }

    unsafe fn draw_read(&self, g: &gl::Gles2, tex: u32, target: u32, face: usize, size: (i32, i32), float: bool) -> Result<Vec<u8>, String> {
        let (w, h) = size;
        if float && !self.float_ok {
            return Err("the GPU driver cannot render to float textures (GL_EXT_color_buffer_float), so a float or depth texture cannot be saved".to_string());
        }
        let dst = appemulon_host::reserved_texture(g);
        g.ActiveTexture(gl::TEXTURE1);
        g.BindTexture(gl::TEXTURE_2D, dst);
        let (internal, ty, bpp) = if float { (gl::RGBA32F, gl::FLOAT, 16) } else { (gl::RGBA8, gl::UNSIGNED_BYTE, 4) };
        g.TexStorage2D(gl::TEXTURE_2D, 1, internal, w, h);
        g.BindFramebuffer(gl::FRAMEBUFFER, self.fbo);
        g.FramebufferTexture2D(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, dst, 0);
        let status = g.CheckFramebufferStatus(gl::FRAMEBUFFER);
        let mut out = vec![0u8; w as usize * h as usize * bpp];
        let result = if status != gl::FRAMEBUFFER_COMPLETE {
            Err(format!("a texture of {w}x{h} could not be read back (framebuffer status {status:#x})"))
        } else {
            g.ActiveTexture(gl::TEXTURE0);
            g.BindTexture(target, tex);
            let p = if target == gl::TEXTURE_CUBE_MAP { self.pcube } else { self.p2d };
            g.UseProgram(p);
            g.Uniform1i(g.GetUniformLocation(p, c"t".as_ptr()), 0);
            if target == gl::TEXTURE_CUBE_MAP {
                g.Uniform1i(g.GetUniformLocation(p, c"face".as_ptr()), face as i32);
                g.Uniform2f(g.GetUniformLocation(p, c"size".as_ptr()), w as f32, h as f32);
            }
            g.BindVertexArray(self.vao);
            g.Viewport(0, 0, w, h);
            g.DrawArrays(gl::TRIANGLES, 0, 3);
            g.ReadPixels(0, 0, w, h, gl::RGBA, ty, out.as_mut_ptr().cast());
            Ok(std::mem::take(&mut out))
        };
        g.FramebufferTexture2D(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, 0, 0);
        g.DeleteTextures(1, &dst);
        result
    }

    unsafe fn read_renderbuffer(&self, g: &gl::Gles2, rb: u32, w: i32, h: i32, float: bool) -> Result<Vec<u8>, String> {
        g.BindFramebuffer(gl::FRAMEBUFFER, self.fbo);
        g.FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::RENDERBUFFER, rb);
        let status = g.CheckFramebufferStatus(gl::FRAMEBUFFER);
        let (ty, bpp) = if float { (gl::FLOAT, 16) } else { (gl::UNSIGNED_BYTE, 4) };
        let mut out = vec![0u8; w as usize * h as usize * bpp];
        let r = if status == gl::FRAMEBUFFER_COMPLETE {
            g.ReadPixels(0, 0, w, h, gl::RGBA, ty, out.as_mut_ptr().cast());
            Ok(out)
        } else {
            Err(format!("a renderbuffer of {w}x{h} could not be read back (framebuffer status {status:#x})"))
        };
        g.FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::RENDERBUFFER, 0);
        r
    }
}

unsafe fn texture_target(g: &gl::Gles2, name: u32) -> u32 {
    if g.IsTexture(name) == 0 {
        return 0;
    }
    drain_errors(g);
    g.ActiveTexture(gl::TEXTURE0);
    g.BindTexture(gl::TEXTURE_2D, name);
    if g.GetError() == gl::NO_ERROR {
        return gl::TEXTURE_2D;
    }
    g.BindTexture(gl::TEXTURE_CUBE_MAP, name);
    if g.GetError() == gl::NO_ERROR {
        return gl::TEXTURE_CUBE_MAP;
    }
    for t in [gl::TEXTURE_3D, gl::TEXTURE_2D_ARRAY] {
        g.BindTexture(t, name);
        if g.GetError() == gl::NO_ERROR {
            return t;
        }
    }
    u32::MAX
}

unsafe fn capture_texture(c: &Gl, r: &Reader, name: u32) -> Result<TexObj, String> {
    let g = c.g;
    let target = texture_target(g, name);
    let mut t = TexObj { name, target, immutable: 0, levels: Vec::new(), params: Vec::new(), lods: (-1000.0, 1000.0), anisotropy: None };
    if target == 0 {
        return Ok(t);
    }
    if target != gl::TEXTURE_2D && target != gl::TEXTURE_CUBE_MAP {
        return Err(format!("texture {name} is a 3D or array texture, which save states do not support"));
    }
    g.ActiveTexture(gl::TEXTURE0);
    g.BindTexture(target, name);
    for p in TEX_PARAMS {
        let mut v = 0;
        g.GetTexParameteriv(target, p, &mut v);
        t.params.push((p, v));
    }
    let mut v = 0;
    g.GetTexParameteriv(target, gl::TEXTURE_COMPARE_FUNC, &mut v);
    t.params.push((gl::TEXTURE_COMPARE_FUNC, v));
    let (mut lo, mut hi) = (0f32, 0f32);
    g.GetTexParameterfv(target, gl::TEXTURE_MIN_LOD, &mut lo);
    g.GetTexParameterfv(target, gl::TEXTURE_MAX_LOD, &mut hi);
    t.lods = (lo, hi);
    if c.anisotropy {
        let mut a = 1f32;
        g.GetTexParameterfv(target, MAX_ANISOTROPY, &mut a);
        t.anisotropy = Some(a);
    }
    let mut imm = 0;
    g.GetTexParameteriv(target, gl::TEXTURE_IMMUTABLE_FORMAT, &mut imm);
    if imm != 0 {
        g.GetTexParameteriv(target, gl::TEXTURE_IMMUTABLE_LEVELS, &mut t.immutable);
    }
    let faces: Vec<u32> = if target == gl::TEXTURE_CUBE_MAP { CUBE_FACES.to_vec() } else { vec![gl::TEXTURE_2D] };
    let mut defined = Vec::new();
    for (fi, face) in faces.iter().enumerate() {
        for level in 0..16 {
            let (mut w, mut h, mut internal) = (0, 0, 0);
            (c.level_param)(*face, level, TEXTURE_WIDTH, &mut w);
            (c.level_param)(*face, level, TEXTURE_HEIGHT, &mut h);
            (c.level_param)(*face, level, TEXTURE_INTERNAL_FORMAT, &mut internal);
            if w > 0 && h > 0 {
                defined.push((fi, *face, level, w, h, internal as u32));
            }
        }
    }
    for (fi, face, level, w, h, internal) in defined {
        let read = classify(internal);
        let data = if read == Readback::None {
            return Err(format!("texture {name} uses the integer format {internal:#x}, which save states cannot read back"));
        } else {
            g.BindTexture(target, name);
            g.TexParameteri(target, gl::TEXTURE_BASE_LEVEL, level);
            g.TexParameteri(target, gl::TEXTURE_MAX_LEVEL, level);
            g.TexParameteri(target, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
            g.TexParameteri(target, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
            g.TexParameteri(target, gl::TEXTURE_COMPARE_MODE, gl::NONE as i32);
            g.TexParameteri(target, gl::TEXTURE_SWIZZLE_R, gl::RED as i32);
            g.TexParameteri(target, gl::TEXTURE_SWIZZLE_G, gl::GREEN as i32);
            g.TexParameteri(target, gl::TEXTURE_SWIZZLE_B, gl::BLUE as i32);
            g.TexParameteri(target, gl::TEXTURE_SWIZZLE_A, gl::ALPHA as i32);
            let raw = r.draw_read(g, name, target, fi, (w, h), read != Readback::Unorm)?;
            pack(internal, read, &raw, w as usize * h as usize)
        };
        t.levels.push(TexLevel { face, level, internal: internal as i32, width: w, height: h, read, data: Bytes(data) });
    }
    g.ActiveTexture(gl::TEXTURE0);
    g.BindTexture(target, name);
    for (p, v) in &t.params {
        g.TexParameteri(target, *p, *v);
    }
    Ok(t)
}

unsafe fn capture_buffer(g: &gl::Gles2, name: u32) -> Result<BufObj, String> {
    if g.IsBuffer(name) == 0 {
        return Ok(BufObj { name, store: None });
    }
    g.BindBuffer(gl::COPY_READ_BUFFER, name);
    let (mut size, mut usage, mut mapped) = (0, 0, 0);
    g.GetBufferParameteriv(gl::COPY_READ_BUFFER, gl::BUFFER_SIZE, &mut size);
    g.GetBufferParameteriv(gl::COPY_READ_BUFFER, gl::BUFFER_USAGE, &mut usage);
    g.GetBufferParameteriv(gl::COPY_READ_BUFFER, gl::BUFFER_MAPPED, &mut mapped);
    if mapped != 0 {
        return Err(format!("buffer {name} is mapped by the game"));
    }
    let mut data = vec![0u8; size.max(0) as usize];
    if size > 0 {
        let p = g.MapBufferRange(gl::COPY_READ_BUFFER, 0, size as isize, gl::MAP_READ_BIT);
        if p.is_null() {
            return Err(format!("buffer {name} could not be read back"));
        }
        std::ptr::copy_nonoverlapping(p as *const u8, data.as_mut_ptr(), size as usize);
        g.UnmapBuffer(gl::COPY_READ_BUFFER);
    }
    Ok(BufObj { name, store: Some((usage as u32, Bytes(data))) })
}

unsafe fn capture_renderbuffer(g: &gl::Gles2, r: &Reader, name: u32) -> Result<RbObj, String> {
    if g.IsRenderbuffer(name) == 0 {
        return Ok(RbObj { name, store: None });
    }
    g.BindRenderbuffer(gl::RENDERBUFFER, name);
    let (mut w, mut h, mut internal, mut samples) = (0, 0, 0, 0);
    g.GetRenderbufferParameteriv(gl::RENDERBUFFER, gl::RENDERBUFFER_WIDTH, &mut w);
    g.GetRenderbufferParameteriv(gl::RENDERBUFFER, gl::RENDERBUFFER_HEIGHT, &mut h);
    g.GetRenderbufferParameteriv(gl::RENDERBUFFER, gl::RENDERBUFFER_INTERNAL_FORMAT, &mut internal);
    g.GetRenderbufferParameteriv(gl::RENDERBUFFER, gl::RENDERBUFFER_SAMPLES, &mut samples);
    if w <= 0 || h <= 0 {
        return Ok(RbObj { name, store: None });
    }
    let read = match classify(internal as u32) {
        Readback::Unorm if samples == 0 => Readback::Unorm,
        Readback::Float if samples == 0 && r.float_ok => Readback::Float,
        _ => Readback::None,
    };
    let data = if read == Readback::None { Vec::new() } else { r.read_renderbuffer(g, name, w, h, read == Readback::Float)? };
    Ok(RbObj { name, store: Some(RbStore { internal: internal as u32, width: w, height: h, samples, read, data: Bytes(data) }) })
}

unsafe fn capture_framebuffer(g: &gl::Gles2, name: u32) -> FbObj {
    if g.IsFramebuffer(name) == 0 {
        return FbObj { name, created: false, attachments: Vec::new() };
    }
    g.BindFramebuffer(gl::FRAMEBUFFER, name);
    let mut attachments = Vec::new();
    let mut max = 1;
    g.GetIntegerv(gl::MAX_COLOR_ATTACHMENTS, &mut max);
    let mut points: Vec<u32> = (0..max.clamp(1, 8) as u32).map(|i| gl::COLOR_ATTACHMENT0 + i).collect();
    points.push(gl::DEPTH_ATTACHMENT);
    points.push(gl::STENCIL_ATTACHMENT);
    for point in points {
        let mut kind = 0;
        g.GetFramebufferAttachmentParameteriv(gl::FRAMEBUFFER, point, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE, &mut kind);
        if kind == gl::NONE as i32 {
            continue;
        }
        let (mut object, mut level, mut face) = (0, 0, 0);
        g.GetFramebufferAttachmentParameteriv(gl::FRAMEBUFFER, point, gl::FRAMEBUFFER_ATTACHMENT_OBJECT_NAME, &mut object);
        if kind == gl::TEXTURE as i32 {
            g.GetFramebufferAttachmentParameteriv(gl::FRAMEBUFFER, point, gl::FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL, &mut level);
            g.GetFramebufferAttachmentParameteriv(gl::FRAMEBUFFER, point, gl::FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE, &mut face);
        }
        attachments.push(Attachment { point, kind: kind as u32, object: object as u32, level, face: face as u32 });
    }
    FbObj { name, created: true, attachments }
}

unsafe fn capture_vao_state(g: &gl::Gles2) -> VaoState {
    let mut n = 0;
    g.GetIntegerv(gl::MAX_VERTEX_ATTRIBS, &mut n);
    let mut attribs = Vec::new();
    for i in 0..n.clamp(0, 32) as u32 {
        let q = |p: u32| {
            let mut v = 0;
            g.GetVertexAttribiv(i, p, &mut v);
            v
        };
        let ptr: *mut c_void = std::ptr::null_mut();
        g.GetVertexAttribPointerv(i, gl::VERTEX_ATTRIB_ARRAY_POINTER, &ptr);
        attribs.push(AttribState {
            enabled: q(gl::VERTEX_ATTRIB_ARRAY_ENABLED) != 0,
            size: q(gl::VERTEX_ATTRIB_ARRAY_SIZE),
            ty: q(gl::VERTEX_ATTRIB_ARRAY_TYPE) as u32,
            normalized: q(gl::VERTEX_ATTRIB_ARRAY_NORMALIZED) != 0,
            integer: q(gl::VERTEX_ATTRIB_ARRAY_INTEGER) != 0,
            stride: q(gl::VERTEX_ATTRIB_ARRAY_STRIDE),
            offset: ptr as u64,
            buffer: q(gl::VERTEX_ATTRIB_ARRAY_BUFFER_BINDING) as u32,
            divisor: q(gl::VERTEX_ATTRIB_ARRAY_DIVISOR) as u32,
        });
    }
    VaoState { attribs, element: int(g, gl::ELEMENT_ARRAY_BUFFER_BINDING) as u32 }
}

unsafe fn read_string(len: i32, f: impl FnOnce(i32, *mut i32, *mut GLchar)) -> String {
    let mut buf = vec![0u8; len.max(1) as usize + 1];
    let mut written = 0;
    f(buf.len() as i32, &mut written, buf.as_mut_ptr().cast());
    buf.truncate(written.clamp(0, buf.len() as i32) as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

unsafe fn capture_shader(g: &gl::Gles2, name: u32) -> Option<ShaderObj> {
    if g.IsShader(name) == 0 {
        return None;
    }
    let (mut kind, mut len, mut compiled) = (0, 0, 0);
    g.GetShaderiv(name, gl::SHADER_TYPE, &mut kind);
    g.GetShaderiv(name, gl::SHADER_SOURCE_LENGTH, &mut len);
    g.GetShaderiv(name, gl::COMPILE_STATUS, &mut compiled);
    let source = read_string(len, |n, w, p| g.GetShaderSource(name, n, w, p));
    Some(ShaderObj { name, kind: kind as u32, source, compiled: compiled != 0 })
}

fn components(ty: u32) -> Option<usize> {
    Some(match ty {
        gl::FLOAT | gl::INT | gl::UNSIGNED_INT | gl::BOOL => 1,
        gl::FLOAT_VEC2 | gl::INT_VEC2 | gl::UNSIGNED_INT_VEC2 | gl::BOOL_VEC2 => 2,
        gl::FLOAT_VEC3 | gl::INT_VEC3 | gl::UNSIGNED_INT_VEC3 | gl::BOOL_VEC3 => 3,
        gl::FLOAT_VEC4 | gl::INT_VEC4 | gl::UNSIGNED_INT_VEC4 | gl::BOOL_VEC4 | gl::FLOAT_MAT2 => 4,
        gl::FLOAT_MAT3 => 9,
        gl::FLOAT_MAT4 => 16,
        gl::FLOAT_MAT2x3 | gl::FLOAT_MAT3x2 => 6,
        gl::FLOAT_MAT2x4 | gl::FLOAT_MAT4x2 => 8,
        gl::FLOAT_MAT3x4 | gl::FLOAT_MAT4x3 => 12,
        gl::SAMPLER_2D | gl::SAMPLER_3D | gl::SAMPLER_CUBE | gl::SAMPLER_2D_SHADOW | gl::SAMPLER_2D_ARRAY | gl::SAMPLER_2D_ARRAY_SHADOW | gl::SAMPLER_CUBE_SHADOW | gl::INT_SAMPLER_2D | gl::INT_SAMPLER_3D | gl::INT_SAMPLER_CUBE | gl::INT_SAMPLER_2D_ARRAY | gl::UNSIGNED_INT_SAMPLER_2D | gl::UNSIGNED_INT_SAMPLER_3D | gl::UNSIGNED_INT_SAMPLER_CUBE | gl::UNSIGNED_INT_SAMPLER_2D_ARRAY => 1,
        _ => return None,
    })
}

fn is_float_type(ty: u32) -> bool {
    matches!(ty, gl::FLOAT | gl::FLOAT_VEC2 | gl::FLOAT_VEC3 | gl::FLOAT_VEC4 | gl::FLOAT_MAT2 | gl::FLOAT_MAT3 | gl::FLOAT_MAT4 | gl::FLOAT_MAT2x3 | gl::FLOAT_MAT3x2 | gl::FLOAT_MAT2x4 | gl::FLOAT_MAT4x2 | gl::FLOAT_MAT3x4 | gl::FLOAT_MAT4x3)
}

fn is_unsigned_type(ty: u32) -> bool {
    matches!(ty, gl::UNSIGNED_INT | gl::UNSIGNED_INT_VEC2 | gl::UNSIGNED_INT_VEC3 | gl::UNSIGNED_INT_VEC4)
}

unsafe fn capture_program(g: &gl::Gles2, name: u32, link: Option<&LinkRecord>) -> Result<Option<ProgObj>, String> {
    if g.IsProgram(name) == 0 {
        return Ok(None);
    }
    let mut count = 0;
    g.GetProgramiv(name, gl::ATTACHED_SHADERS, &mut count);
    let mut attached = vec![0u32; count.max(0) as usize];
    let mut got = 0;
    g.GetAttachedShaders(name, count, &mut got, attached.as_mut_ptr());
    attached.truncate(got.max(0) as usize);
    let mut linked = 0;
    g.GetProgramiv(name, gl::LINK_STATUS, &mut linked);
    let mut uniforms = Vec::new();
    if linked != 0 {
        let Some(_) = link else {
            return Err(format!("program {name} was linked before save states could record its shaders"));
        };
        let (mut n, mut max) = (0, 0);
        g.GetProgramiv(name, gl::ACTIVE_UNIFORMS, &mut n);
        g.GetProgramiv(name, gl::ACTIVE_UNIFORM_MAX_LENGTH, &mut max);
        for i in 0..n.max(0) as u32 {
            let (mut size, mut ty) = (0, 0u32);
            let uname = read_string(max, |len, w, p| g.GetActiveUniform(name, i, len, w, &mut size, &mut ty, p));
            let Some(comps) = components(ty) else {
                return Err(format!("program {name} has uniform {uname} of unsupported type {ty:#x}"));
            };
            let base = uname.strip_suffix("[0]").unwrap_or(&uname).to_string();
            for k in 0..size.max(1) {
                let elem = if size > 1 || uname.ends_with("[0]") { format!("{base}[{k}]") } else { base.clone() };
                let Ok(cname) = CString::new(elem.clone()) else { continue };
                let location = g.GetUniformLocation(name, cname.as_ptr());
                if location < 0 {
                    continue;
                }
                let mut values = vec![0u32; comps];
                if is_float_type(ty) {
                    g.GetUniformfv(name, location, values.as_mut_ptr().cast());
                } else if is_unsigned_type(ty) {
                    g.GetUniformuiv(name, location, values.as_mut_ptr());
                } else {
                    g.GetUniformiv(name, location, values.as_mut_ptr().cast());
                }
                uniforms.push(Uniform { name: elem, location, ty, values });
            }
        }
    }
    Ok(Some(ProgObj { name, link: if linked != 0 { link.cloned() } else { None }, attached, uniforms }))
}

unsafe fn capture_global(g: &gl::Gles2) -> Global {
    let mut s = Global::default();
    for (p, n) in INTS.iter().chain(MORE_INTS.iter()) {
        let mut v = vec![0i32; 4];
        g.GetIntegerv(*p, v.as_mut_ptr());
        v.truncate(*n);
        s.ints.push((*p, v));
    }
    for (p, n) in FLOATS {
        let mut v = vec![0f32; 4];
        g.GetFloatv(p, v.as_mut_ptr());
        v.truncate(n);
        s.floats.push((p, v));
    }
    for e in ENABLES {
        s.enables.push((e, g.IsEnabled(e) != 0));
    }
    let active = int(g, gl::ACTIVE_TEXTURE);
    let mut units = 0;
    g.GetIntegerv(gl::MAX_COMBINED_TEXTURE_IMAGE_UNITS, &mut units);
    for u in 0..units.clamp(0, 32) as u32 {
        g.ActiveTexture(gl::TEXTURE0 + u);
        s.units.push((int(g, gl::TEXTURE_BINDING_2D) as u32, int(g, gl::TEXTURE_BINDING_CUBE_MAP) as u32));
    }
    g.ActiveTexture(active as u32);
    let mut n = 0;
    g.GetIntegerv(gl::MAX_VERTEX_ATTRIBS, &mut n);
    for i in 0..n.clamp(0, 32) as u32 {
        let mut v = [0f32; 4];
        g.GetVertexAttribfv(i, gl::CURRENT_VERTEX_ATTRIB, v.as_mut_ptr());
        s.current_attribs.push(v);
    }
    s
}

unsafe fn apply_global(g: &gl::Gles2, s: &Global, live: &Live) {
    let ints: HashMap<u32, &Vec<i32>> = s.ints.iter().map(|(k, v)| (*k, v)).collect();
    let i1 = |p: u32| ints.get(&p).and_then(|v| v.first()).copied().unwrap_or(0);
    let i4 = |p: u32| ints.get(&p).map(|v| [v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), v.get(2).copied().unwrap_or(0), v.get(3).copied().unwrap_or(0)]).unwrap_or([0; 4]);
    let floats: HashMap<u32, &Vec<f32>> = s.floats.iter().map(|(k, v)| (*k, v)).collect();
    let f = |p: u32, i: usize| floats.get(&p).and_then(|v| v.get(i)).copied().unwrap_or(0.0);
    for (e, on) in &s.enables {
        if *on {
            g.Enable(*e);
        } else {
            g.Disable(*e);
        }
    }
    for (u, (t2, tc)) in s.units.iter().enumerate() {
        g.ActiveTexture(gl::TEXTURE0 + u as u32);
        g.BindTexture(gl::TEXTURE_2D, live.keep(Kind::Texture, *t2));
        g.BindTexture(gl::TEXTURE_CUBE_MAP, live.keep(Kind::Texture, *tc));
    }
    g.ActiveTexture(i1(gl::ACTIVE_TEXTURE) as u32);
    for (i, v) in s.current_attribs.iter().enumerate() {
        g.VertexAttrib4fv(i as u32, v.as_ptr());
    }
    let keep = |k: Kind, p: u32| live.keep(k, i1(p) as u32);
    g.BindVertexArray(keep(Kind::VertexArray, gl::VERTEX_ARRAY_BINDING));
    g.BindBuffer(gl::ARRAY_BUFFER, keep(Kind::Buffer, gl::ARRAY_BUFFER_BINDING));
    g.BindBuffer(gl::COPY_READ_BUFFER, keep(Kind::Buffer, gl::COPY_READ_BUFFER_BINDING));
    g.BindBuffer(gl::COPY_WRITE_BUFFER, keep(Kind::Buffer, gl::COPY_WRITE_BUFFER_BINDING));
    g.BindBuffer(gl::PIXEL_PACK_BUFFER, keep(Kind::Buffer, gl::PIXEL_PACK_BUFFER_BINDING));
    g.BindBuffer(gl::PIXEL_UNPACK_BUFFER, keep(Kind::Buffer, gl::PIXEL_UNPACK_BUFFER_BINDING));
    g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, keep(Kind::Framebuffer, gl::DRAW_FRAMEBUFFER_BINDING));
    g.BindFramebuffer(gl::READ_FRAMEBUFFER, keep(Kind::Framebuffer, gl::READ_FRAMEBUFFER_BINDING));
    g.BindRenderbuffer(gl::RENDERBUFFER, keep(Kind::Renderbuffer, gl::RENDERBUFFER_BINDING));
    g.UseProgram(keep(Kind::Program, gl::CURRENT_PROGRAM));
    g.BlendFuncSeparate(i1(gl::BLEND_SRC_RGB) as u32, i1(gl::BLEND_DST_RGB) as u32, i1(gl::BLEND_SRC_ALPHA) as u32, i1(gl::BLEND_DST_ALPHA) as u32);
    g.BlendEquationSeparate(i1(gl::BLEND_EQUATION_RGB) as u32, i1(gl::BLEND_EQUATION_ALPHA) as u32);
    g.BlendColor(f(gl::BLEND_COLOR, 0), f(gl::BLEND_COLOR, 1), f(gl::BLEND_COLOR, 2), f(gl::BLEND_COLOR, 3));
    let cm = i4(gl::COLOR_WRITEMASK);
    g.ColorMask(cm[0] as u8, cm[1] as u8, cm[2] as u8, cm[3] as u8);
    g.DepthMask(i1(gl::DEPTH_WRITEMASK) as u8);
    g.DepthFunc(i1(gl::DEPTH_FUNC) as u32);
    g.DepthRangef(f(gl::DEPTH_RANGE, 0), f(gl::DEPTH_RANGE, 1));
    g.ClearColor(f(gl::COLOR_CLEAR_VALUE, 0), f(gl::COLOR_CLEAR_VALUE, 1), f(gl::COLOR_CLEAR_VALUE, 2), f(gl::COLOR_CLEAR_VALUE, 3));
    g.ClearDepthf(f(gl::DEPTH_CLEAR_VALUE, 0));
    g.ClearStencil(i1(gl::STENCIL_CLEAR_VALUE));
    g.CullFace(i1(gl::CULL_FACE_MODE) as u32);
    g.FrontFace(i1(gl::FRONT_FACE) as u32);
    g.LineWidth(f(gl::LINE_WIDTH, 0).max(1.0));
    g.PolygonOffset(f(gl::POLYGON_OFFSET_FACTOR, 0), f(gl::POLYGON_OFFSET_UNITS, 0));
    let sb = i4(gl::SCISSOR_BOX);
    g.Scissor(sb[0], sb[1], sb[2], sb[3]);
    let vp = i4(gl::VIEWPORT);
    g.Viewport(vp[0], vp[1], vp[2], vp[3]);
    g.StencilFuncSeparate(gl::FRONT, i1(gl::STENCIL_FUNC) as u32, i1(gl::STENCIL_REF), i1(gl::STENCIL_VALUE_MASK) as u32);
    g.StencilFuncSeparate(gl::BACK, i1(gl::STENCIL_BACK_FUNC) as u32, i1(gl::STENCIL_BACK_REF), i1(gl::STENCIL_BACK_VALUE_MASK) as u32);
    g.StencilMaskSeparate(gl::FRONT, i1(gl::STENCIL_WRITEMASK) as u32);
    g.StencilMaskSeparate(gl::BACK, i1(gl::STENCIL_BACK_WRITEMASK) as u32);
    g.StencilOpSeparate(gl::FRONT, i1(gl::STENCIL_FAIL) as u32, i1(gl::STENCIL_PASS_DEPTH_FAIL) as u32, i1(gl::STENCIL_PASS_DEPTH_PASS) as u32);
    g.StencilOpSeparate(gl::BACK, i1(gl::STENCIL_BACK_FAIL) as u32, i1(gl::STENCIL_BACK_PASS_DEPTH_FAIL) as u32, i1(gl::STENCIL_BACK_PASS_DEPTH_PASS) as u32);
    for p in [gl::PACK_ALIGNMENT, gl::UNPACK_ALIGNMENT, gl::PACK_ROW_LENGTH, gl::PACK_SKIP_ROWS, gl::PACK_SKIP_PIXELS, gl::UNPACK_ROW_LENGTH, gl::UNPACK_IMAGE_HEIGHT, gl::UNPACK_SKIP_ROWS, gl::UNPACK_SKIP_PIXELS, gl::UNPACK_SKIP_IMAGES] {
        if ints.contains_key(&p) {
            g.PixelStorei(p, i1(p));
        }
    }
    g.SampleCoverage(f(gl::SAMPLE_COVERAGE_VALUE, 0), i1(gl::SAMPLE_COVERAGE_INVERT) as u8);
    g.Hint(gl::GENERATE_MIPMAP_HINT, i1(gl::GENERATE_MIPMAP_HINT) as u32);
    g.Hint(gl::FRAGMENT_SHADER_DERIVATIVE_HINT, i1(gl::FRAGMENT_SHADER_DERIVATIVE_HINT) as u32);
}

pub fn capture(host: &appemulon_host::Host, objects: &Objects, links: &HashMap<u32, LinkRecord>) -> Result<GlSnapshot, String> {
    let c = context(host)?;
    let g = c.g;
    unsafe {
        drain_errors(g);
        let state = capture_global(g);
        let mut snap = GlSnapshot { state, ..Default::default() };
        let default_vao = {
            g.BindVertexArray(0);
            capture_vao_state(g)
        };
        snap.default_vao = default_vao;
        for name in objects.of(Kind::VertexArray) {
            let created = g.IsVertexArray(name) != 0;
            let state = if created {
                g.BindVertexArray(name);
                capture_vao_state(g)
            } else {
                VaoState::default()
            };
            snap.vaos.push(VaoObj { name, created, state });
        }
        g.BindVertexArray(0);
        for name in objects.of(Kind::Buffer) {
            snap.buffers.push(capture_buffer(g, name)?);
        }
        for name in objects.of(Kind::Shader) {
            if let Some(s) = capture_shader(g, name) {
                snap.shaders.push(s);
            }
        }
        for name in objects.of(Kind::Program) {
            if let Some(p) = capture_program(g, name, links.get(&name))? {
                snap.programs.push(p);
            }
        }
        for name in objects.of(Kind::Framebuffer) {
            snap.framebuffers.push(capture_framebuffer(g, name));
        }
        let reader = Reader::new(g)?;
        let mut result = Ok(());
        for name in objects.of(Kind::Renderbuffer) {
            match capture_renderbuffer(g, &reader, name) {
                Ok(r) => snap.renderbuffers.push(r),
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        if result.is_ok() {
            for name in objects.of(Kind::Texture) {
                match capture_texture(&c, &reader, name) {
                    Ok(t) => snap.textures.push(t),
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
        }
        reader.finish(g);
        apply_global(g, &snap.state, &Live::all());
        drain_errors(g);
        result.map(|_| snap)
    }
}

unsafe fn claim(names: &[u32], what: &str, mut make: impl FnMut() -> u32, mut drop_filler: impl FnMut(u32)) -> Result<(), String> {
    let mut fillers = Vec::new();
    let mut result = Ok(());
    for want in names.iter().copied() {
        loop {
            let got = make();
            if got == want {
                break;
            }
            if got == 0 || got > want {
                fillers.push(got);
                result = Err(format!("the GPU driver did not hand out {what} name {want} again"));
                break;
            }
            fillers.push(got);
        }
        if result.is_err() {
            break;
        }
    }
    for f in fillers {
        if f != 0 {
            drop_filler(f);
        }
    }
    result
}

unsafe fn claim_gen(g: &gl::Gles2, names: &[u32], what: &str, gen: unsafe fn(&gl::Gles2, &mut u32), del: unsafe fn(&gl::Gles2, u32)) -> Result<(), String> {
    claim(
        names,
        what,
        || {
            let mut n = 0;
            gen(g, &mut n);
            n
        },
        |n| del(g, n),
    )
}

unsafe fn gen_texture(g: &gl::Gles2, n: &mut u32) {
    g.GenTextures(1, n)
}
unsafe fn del_texture(g: &gl::Gles2, n: u32) {
    g.DeleteTextures(1, &n)
}
unsafe fn gen_buffer(g: &gl::Gles2, n: &mut u32) {
    g.GenBuffers(1, n)
}
unsafe fn del_buffer(g: &gl::Gles2, n: u32) {
    g.DeleteBuffers(1, &n)
}
unsafe fn gen_framebuffer(g: &gl::Gles2, n: &mut u32) {
    g.GenFramebuffers(1, n)
}
unsafe fn del_framebuffer(g: &gl::Gles2, n: u32) {
    g.DeleteFramebuffers(1, &n)
}
unsafe fn gen_renderbuffer(g: &gl::Gles2, n: &mut u32) {
    g.GenRenderbuffers(1, n)
}
unsafe fn del_renderbuffer(g: &gl::Gles2, n: u32) {
    g.DeleteRenderbuffers(1, &n)
}
unsafe fn gen_vao(g: &gl::Gles2, n: &mut u32) {
    g.GenVertexArrays(1, n)
}
unsafe fn del_vao(g: &gl::Gles2, n: u32) {
    g.DeleteVertexArrays(1, &n)
}

unsafe fn apply_vao_state(g: &gl::Gles2, s: &VaoState, live: &Live) {
    for (i, a) in s.attribs.iter().enumerate() {
        let i = i as u32;
        let buffer = live.keep(Kind::Buffer, a.buffer);
        g.BindBuffer(gl::ARRAY_BUFFER, buffer);
        if buffer != 0 && a.size > 0 {
            let ptr = a.offset as usize as *const c_void;
            if a.integer {
                g.VertexAttribIPointer(i, a.size, a.ty, a.stride, ptr);
            } else {
                g.VertexAttribPointer(i, a.size, a.ty, a.normalized as u8, a.stride, ptr);
            }
        }
        g.VertexAttribDivisor(i, a.divisor);
        if a.enabled {
            g.EnableVertexAttribArray(i);
        } else {
            g.DisableVertexAttribArray(i);
        }
    }
    g.BindBuffer(gl::ELEMENT_ARRAY_BUFFER, live.keep(Kind::Buffer, s.element));
}

struct Live {
    names: Option<HashMap<Kind, std::collections::HashSet<u32>>>,
}

impl Live {
    fn all() -> Live {
        Live { names: None }
    }

    fn of(snap: &GlSnapshot) -> Live {
        let mut names: HashMap<Kind, std::collections::HashSet<u32>> = HashMap::new();
        names.entry(Kind::Texture).or_default().extend(snap.textures.iter().map(|t| t.name));
        names.entry(Kind::Buffer).or_default().extend(snap.buffers.iter().map(|b| b.name));
        names.entry(Kind::Renderbuffer).or_default().extend(snap.renderbuffers.iter().map(|r| r.name));
        names.entry(Kind::Framebuffer).or_default().extend(snap.framebuffers.iter().map(|f| f.name));
        names.entry(Kind::VertexArray).or_default().extend(snap.vaos.iter().map(|v| v.name));
        names.entry(Kind::Program).or_default().extend(snap.programs.iter().map(|p| p.name));
        Live { names: Some(names) }
    }

    fn keep(&self, k: Kind, n: u32) -> u32 {
        match &self.names {
            None => n,
            Some(m) if m.get(&k).is_some_and(|s| s.contains(&n)) => n,
            Some(_) => 0,
        }
    }
}

unsafe fn shader(g: &gl::Gles2, kind: u32, src: &str) -> u32 {
    let sh = g.CreateShader(kind);
    let ptr = src.as_ptr() as *const GLchar;
    let len = src.len() as i32;
    g.ShaderSource(sh, 1, &ptr, &len);
    g.CompileShader(sh);
    sh
}

unsafe fn set_uniform(g: &gl::Gles2, u: &Uniform) {
    let l = u.location;
    let f = u.values.as_ptr() as *const f32;
    let i = u.values.as_ptr() as *const i32;
    let ui = u.values.as_ptr();
    match u.ty {
        gl::FLOAT => g.Uniform1fv(l, 1, f),
        gl::FLOAT_VEC2 => g.Uniform2fv(l, 1, f),
        gl::FLOAT_VEC3 => g.Uniform3fv(l, 1, f),
        gl::FLOAT_VEC4 => g.Uniform4fv(l, 1, f),
        gl::FLOAT_MAT2 => g.UniformMatrix2fv(l, 1, 0, f),
        gl::FLOAT_MAT3 => g.UniformMatrix3fv(l, 1, 0, f),
        gl::FLOAT_MAT4 => g.UniformMatrix4fv(l, 1, 0, f),
        gl::FLOAT_MAT2x3 => g.UniformMatrix2x3fv(l, 1, 0, f),
        gl::FLOAT_MAT3x2 => g.UniformMatrix3x2fv(l, 1, 0, f),
        gl::FLOAT_MAT2x4 => g.UniformMatrix2x4fv(l, 1, 0, f),
        gl::FLOAT_MAT4x2 => g.UniformMatrix4x2fv(l, 1, 0, f),
        gl::FLOAT_MAT3x4 => g.UniformMatrix3x4fv(l, 1, 0, f),
        gl::FLOAT_MAT4x3 => g.UniformMatrix4x3fv(l, 1, 0, f),
        gl::UNSIGNED_INT => g.Uniform1uiv(l, 1, ui),
        gl::UNSIGNED_INT_VEC2 => g.Uniform2uiv(l, 1, ui),
        gl::UNSIGNED_INT_VEC3 => g.Uniform3uiv(l, 1, ui),
        gl::UNSIGNED_INT_VEC4 => g.Uniform4uiv(l, 1, ui),
        gl::INT_VEC2 | gl::BOOL_VEC2 => g.Uniform2iv(l, 1, i),
        gl::INT_VEC3 | gl::BOOL_VEC3 => g.Uniform3iv(l, 1, i),
        gl::INT_VEC4 | gl::BOOL_VEC4 => g.Uniform4iv(l, 1, i),
        _ => g.Uniform1iv(l, 1, i),
    }
}

unsafe fn check(g: &gl::Gles2, what: &str, name: u32) -> Result<(), String> {
    let e = g.GetError();
    if e == gl::NO_ERROR {
        return Ok(());
    }
    drain_errors(g);
    Err(format!("OpenGL error {e:#x} while restoring {what} {name}"))
}

unsafe fn restore_texture(g: &gl::Gles2, t: &TexObj) -> Result<(), String> {
    if t.target == 0 {
        return Ok(());
    }
    g.ActiveTexture(gl::TEXTURE0);
    g.BindTexture(t.target, t.name);
    if t.immutable > 0 {
        let Some(first) = t.levels.iter().find(|l| l.level == 0).or(t.levels.first()) else {
            return Err(format!("immutable texture {} has no level", t.name));
        };
        g.TexStorage2D(t.target, t.immutable, first.internal as u32, first.width << first.level, first.height << first.level);
    }
    for l in &t.levels {
        let (format, ty, _) = upload_layout(l.internal as u32, l.read);
        let ptr: *const c_void = if l.data.0.is_empty() { std::ptr::null() } else { l.data.0.as_ptr().cast() };
        if t.immutable > 0 {
            if !ptr.is_null() {
                g.TexSubImage2D(l.face, l.level, 0, 0, l.width, l.height, format, ty, ptr);
            }
        } else {
            g.TexImage2D(l.face, l.level, l.internal, l.width, l.height, 0, format, ty, ptr);
        }
    }
    for (p, v) in &t.params {
        g.TexParameteri(t.target, *p, *v);
    }
    g.TexParameterf(t.target, gl::TEXTURE_MIN_LOD, t.lods.0);
    g.TexParameterf(t.target, gl::TEXTURE_MAX_LOD, t.lods.1);
    if let Some(a) = t.anisotropy {
        g.TexParameterf(t.target, MAX_ANISOTROPY, a);
    }
    Ok(())
}

pub fn restore(host: &appemulon_host::Host, snap: &GlSnapshot) -> Result<(), String> {
    let g = &host.gl;
    unsafe {
        drain_errors(g);
        let names = |v: Vec<u32>| v;
        claim_gen(g, &names(snap.textures.iter().map(|t| t.name).collect()), "texture", gen_texture, del_texture)?;
        claim_gen(g, &names(snap.buffers.iter().map(|b| b.name).collect()), "buffer", gen_buffer, del_buffer)?;
        claim_gen(g, &names(snap.renderbuffers.iter().map(|r| r.name).collect()), "renderbuffer", gen_renderbuffer, del_renderbuffer)?;
        claim_gen(g, &names(snap.framebuffers.iter().map(|f| f.name).collect()), "framebuffer", gen_framebuffer, del_framebuffer)?;
        claim_gen(g, &names(snap.vaos.iter().map(|v| v.name).collect()), "vertex array", gen_vao, del_vao)?;
        let mut programs: Vec<(u32, Option<u32>)> = snap.shaders.iter().map(|s| (s.name, Some(s.kind))).chain(snap.programs.iter().map(|p| (p.name, None))).collect();
        programs.sort_by_key(|p| p.0);
        let wanted: Vec<u32> = programs.iter().map(|p| p.0).collect();
        let kinds: HashMap<u32, Option<u32>> = programs.into_iter().collect();
        let mut next = 0usize;
        claim(
            &wanted,
            "shader or program",
            || {
                let want = wanted.get(next).copied().unwrap_or(0);
                let n = match kinds.get(&want).copied().flatten() {
                    Some(kind) => g.CreateShader(kind),
                    None => g.CreateProgram(),
                };
                if n == want {
                    next += 1;
                }
                n
            },
            |n| {
                if g.IsProgram(n) != 0 {
                    g.DeleteProgram(n);
                } else {
                    g.DeleteShader(n);
                }
            },
        )?;
        for b in &snap.buffers {
            if let Some((usage, data)) = &b.store {
                g.BindBuffer(gl::COPY_WRITE_BUFFER, b.name);
                let ptr: *const c_void = if data.0.is_empty() { std::ptr::null() } else { data.0.as_ptr().cast() };
                g.BufferData(gl::COPY_WRITE_BUFFER, data.0.len() as isize, ptr, *usage);
            }
        }
        g.BindBuffer(gl::COPY_WRITE_BUFFER, 0);
        for p in [gl::UNPACK_ALIGNMENT, gl::UNPACK_ROW_LENGTH, gl::UNPACK_IMAGE_HEIGHT, gl::UNPACK_SKIP_ROWS, gl::UNPACK_SKIP_PIXELS, gl::UNPACK_SKIP_IMAGES] {
            g.PixelStorei(p, if p == gl::UNPACK_ALIGNMENT { 1 } else { 0 });
        }
        g.BindBuffer(gl::PIXEL_UNPACK_BUFFER, 0);
        check(g, "buffers", 0)?;
        for t in &snap.textures {
            restore_texture(g, t)?;
            check(g, "texture", t.name)?;
        }
        let blit = {
            let mut f = 0;
            g.GenFramebuffers(1, &mut f);
            f
        };
        for r in &snap.renderbuffers {
            g.BindRenderbuffer(gl::RENDERBUFFER, r.name);
            let Some(st) = &r.store else { continue };
            if st.samples > 0 {
                g.RenderbufferStorageMultisample(gl::RENDERBUFFER, st.samples, st.internal, st.width, st.height);
            } else {
                g.RenderbufferStorage(gl::RENDERBUFFER, st.internal, st.width, st.height);
            }
            if st.read != Readback::None && !st.data.0.is_empty() {
                let tmp = appemulon_host::reserved_texture(g);
                g.BindTexture(gl::TEXTURE_2D, tmp);
                let float = st.read == Readback::Float;
                g.TexImage2D(gl::TEXTURE_2D, 0, if float { gl::RGBA32F as i32 } else { gl::RGBA8 as i32 }, st.width, st.height, 0, gl::RGBA, if float { gl::FLOAT } else { gl::UNSIGNED_BYTE }, st.data.0.as_ptr().cast());
                g.BindFramebuffer(gl::READ_FRAMEBUFFER, blit);
                g.FramebufferTexture2D(gl::READ_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tmp, 0);
                let mut draw = 0;
                g.GenFramebuffers(1, &mut draw);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw);
                g.FramebufferRenderbuffer(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::RENDERBUFFER, r.name);
                g.Disable(gl::SCISSOR_TEST);
                g.BlitFramebuffer(0, 0, st.width, st.height, 0, 0, st.width, st.height, gl::COLOR_BUFFER_BIT, gl::NEAREST);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, 0);
                g.BindFramebuffer(gl::READ_FRAMEBUFFER, 0);
                g.DeleteFramebuffers(1, &draw);
                g.DeleteTextures(1, &tmp);
            }
        }
        g.DeleteFramebuffers(1, &blit);
        g.BindRenderbuffer(gl::RENDERBUFFER, 0);
        check(g, "renderbuffers", 0)?;
        for f in snap.framebuffers.iter().filter(|f| f.created) {
            g.BindFramebuffer(gl::FRAMEBUFFER, f.name);
            for a in &f.attachments {
                if a.kind == gl::RENDERBUFFER {
                    g.FramebufferRenderbuffer(gl::FRAMEBUFFER, a.point, gl::RENDERBUFFER, a.object);
                } else if a.kind == gl::TEXTURE {
                    let target = if a.face != 0 { a.face } else { gl::TEXTURE_2D };
                    g.FramebufferTexture2D(gl::FRAMEBUFFER, a.point, target, a.object, a.level);
                }
            }
        }
        g.BindFramebuffer(gl::FRAMEBUFFER, 0);
        check(g, "framebuffers", 0)?;
        let live = Live::of(snap);
        for v in &snap.vaos {
            if v.created {
                g.BindVertexArray(v.name);
                apply_vao_state(g, &v.state, &live);
            }
        }
        g.BindVertexArray(0);
        apply_vao_state(g, &snap.default_vao, &live);
        check(g, "vertex arrays", 0)?;
        for s in &snap.shaders {
            let ptr = s.source.as_ptr() as *const GLchar;
            let len = s.source.len() as i32;
            g.ShaderSource(s.name, 1, &ptr, &len);
            if s.compiled {
                g.CompileShader(s.name);
            }
        }
        for p in &snap.programs {
            if let Some(link) = &p.link {
                let temps: Vec<u32> = link.shaders.iter().map(|(k, src)| shader(g, *k, src)).collect();
                for t in &temps {
                    g.AttachShader(p.name, *t);
                }
                for (name, loc) in &link.attribs {
                    if let Ok(c) = CString::new(name.as_str()) {
                        g.BindAttribLocation(p.name, *loc, c.as_ptr());
                    }
                }
                g.LinkProgram(p.name);
                for t in &temps {
                    g.DetachShader(p.name, *t);
                    g.DeleteShader(*t);
                }
                let mut ok = 0;
                g.GetProgramiv(p.name, gl::LINK_STATUS, &mut ok);
                if ok == 0 {
                    return Err(format!("program {} did not link again", p.name));
                }
                g.UseProgram(p.name);
                for u in &p.uniforms {
                    let Ok(c) = CString::new(u.name.as_str()) else { continue };
                    let now = g.GetUniformLocation(p.name, c.as_ptr());
                    if now != u.location {
                        return Err(format!("uniform {} of program {} moved from location {} to {} when the program was linked again", u.name, p.name, u.location, now));
                    }
                    set_uniform(g, u);
                }
            }
            for s in p.attached.iter().filter(|s| snap.shaders.iter().any(|x| x.name == **s)) {
                g.AttachShader(p.name, *s);
            }
        }
        g.UseProgram(0);
        check(g, "programs", 0)?;
        apply_global(g, &snap.state, &live);
        let err = g.GetError();
        drain_errors(g);
        if err != gl::NO_ERROR {
            return Err(format!("OpenGL reported error {err:#x} while the saved graphics were rebuilt"));
        }
    }
    Ok(())
}

use super::{host_gl, is_es1, pvrtc, require_context, scale, set_error, MAX_UNITS};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;
use std::ffi::c_void;

pub const GENERATE_MIPMAP: u32 = 0x8191;
pub const CROP_RECT: u32 = 0x8B9D;
const MAX_ANISOTROPY: u32 = 0x84FE;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct TexInfo {
    pub base: u32,
    pub width: i32,
    pub height: i32,
    pub levels: u32,
    pub min_filter: u32,
    pub max_level: i32,
    pub generate_mipmap: bool,
    pub crop: [i32; 4],
    pub swizzled: bool,
    pub scale: i32,
    pub host_fmt: Option<(i32, u32, u32)>,
}

impl Default for TexInfo {
    fn default() -> Self {
        TexInfo {
            base: 0,
            width: 0,
            height: 0,
            levels: 0,
            min_filter: gl::NEAREST_MIPMAP_LINEAR,
            max_level: 1000,
            generate_mipmap: false,
            crop: [0; 4],
            swizzled: false,
            scale: 1,
            host_fmt: None,
        }
    }
}

impl TexInfo {
    pub fn complete(&self) -> bool {
        if self.levels & 1 == 0 || self.width <= 0 || self.height <= 0 {
            return false;
        }
        if matches!(self.min_filter, gl::NEAREST | gl::LINEAR) {
            return true;
        }
        let top = 31 - (self.width.max(self.height) as u32).leading_zeros();
        let last = top.min(self.max_level.max(0) as u32).min(31);
        (0..=last).all(|l| self.levels & (1 << l) != 0)
    }

    fn all_levels(&mut self) {
        let top = 31 - (self.width.max(self.height).max(1) as u32).leading_zeros();
        self.levels = if top >= 31 { u32::MAX } else { (1u32 << (top + 1)) - 1 };
    }
}

pub fn complete_base(m: &Machine, unit: usize) -> Option<u32> {
    let name = m.fw.gles.bound_2d.get(unit).copied().unwrap_or(0);
    m.fw.gles.textures.get(&name).filter(|t| t.complete()).map(|t| t.base)
}

fn bound_mut(m: &mut Machine, target: u32) -> Option<&mut TexInfo> {
    if target != gl::TEXTURE_2D {
        return None;
    }
    let name = m.fw.gles.bound_2d[m.fw.gles.active_unit];
    Some(m.fw.gles.textures.entry(name).or_default())
}

pub fn active_texture(m: &mut Machine) {
    let (t,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    let unit = t.wrapping_sub(gl::TEXTURE0) as usize;
    if unit >= MAX_UNITS {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    m.fw.gles.active_unit = unit;
    unsafe { host_gl(m).ActiveTexture(t) };
}

pub fn bind_texture(m: &mut Machine) {
    let (target, name): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).BindTexture(target, name) };
    super::track(m, super::Kind::Texture, name);
    if target == gl::TEXTURE_2D {
        let u = m.fw.gles.active_unit;
        m.fw.gles.bound_2d[u] = name;
        m.fw.gles.textures.entry(name).or_default();
    }
}

pub fn delete_textures(m: &mut Machine) {
    let (n, ptr): (i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let v: Vec<u32> = (0..n.max(0) as u32).map(|i| m.mem().read_u32(ptr + i * 4)).collect();
    unsafe { host_gl(m).DeleteTextures(v.len() as i32, v.as_ptr()) };
    for t in v.into_iter().filter(|t| *t != 0) {
        super::untrack(m, super::Kind::Texture, t);
        m.fw.gles.textures.remove(&t);
        for b in m.fw.gles.bound_2d.iter_mut() {
            if *b == t {
                *b = 0;
            }
        }
    }
}

fn bytes_per_pixel(format: u32, ty: u32) -> Option<u32> {
    let comps = match format {
        gl::RGBA | gl::BGRA_EXT => 4,
        gl::RGB => 3,
        gl::LUMINANCE_ALPHA => 2,
        gl::LUMINANCE | gl::ALPHA | gl::DEPTH_COMPONENT | gl::DEPTH_STENCIL => 1,
        _ => return None,
    };
    match ty {
        gl::UNSIGNED_BYTE => Some(comps),
        gl::UNSIGNED_SHORT_5_6_5 | gl::UNSIGNED_SHORT_4_4_4_4 | gl::UNSIGNED_SHORT_5_5_5_1 => Some(2),
        gl::UNSIGNED_SHORT => Some(comps * 2),
        gl::FLOAT | gl::UNSIGNED_INT | gl::UNSIGNED_INT_24_8 => Some(comps * 4),
        0x8D61 | gl::HALF_FLOAT => Some(comps * 2),
        _ => None,
    }
}

fn image_size(m: &Machine, w: i32, h: i32, format: u32, ty: u32) -> Option<u32> {
    let bpp = bytes_per_pixel(format, ty)?;
    let align = if m.fw.gles.unpack_alignment <= 0 { 4 } else { m.fw.gles.unpack_alignment as u32 };
    if w <= 0 || h <= 0 {
        return Some(0);
    }
    let row = (w as u32 * bpp).div_ceil(align) * align;
    Some(row * (h as u32 - 1) + w as u32 * bpp)
}

struct HostFormat {
    internal: i32,
    format: u32,
    ty: u32,
    swizzle: Option<[u32; 4]>,
}

fn host_format(internal: i32, format: u32, ty: u32) -> HostFormat {
    let ty = if ty == 0x8D61 { gl::HALF_FLOAT } else { ty };
    let f32ty = ty == gl::FLOAT;
    let pick = |a: u32, b: u32| if f32ty { a as i32 } else { b as i32 };
    let plain = |internal: i32, format: u32| HostFormat { internal, format, ty, swizzle: None };
    match (format, ty) {
        (gl::BGRA_EXT, _) => plain(gl::RGBA as i32, gl::RGBA),
        (gl::RGBA, gl::FLOAT | gl::HALF_FLOAT) => plain(pick(gl::RGBA32F, gl::RGBA16F), gl::RGBA),
        (gl::RGB, gl::FLOAT | gl::HALF_FLOAT) => plain(pick(gl::RGB32F, gl::RGB16F), gl::RGB),
        (gl::LUMINANCE, gl::FLOAT | gl::HALF_FLOAT) => HostFormat {
            internal: pick(gl::R32F, gl::R16F),
            format: gl::RED,
            ty,
            swizzle: Some([gl::RED, gl::RED, gl::RED, gl::ONE]),
        },
        (gl::ALPHA, gl::FLOAT | gl::HALF_FLOAT) => HostFormat {
            internal: pick(gl::R32F, gl::R16F),
            format: gl::RED,
            ty,
            swizzle: Some([gl::ZERO, gl::ZERO, gl::ZERO, gl::RED]),
        },
        (gl::LUMINANCE_ALPHA, gl::FLOAT | gl::HALF_FLOAT) => HostFormat {
            internal: pick(gl::RG32F, gl::RG16F),
            format: gl::RG,
            ty,
            swizzle: Some([gl::RED, gl::RED, gl::RED, gl::GREEN]),
        },
        (gl::DEPTH_COMPONENT, gl::UNSIGNED_SHORT) => plain(gl::DEPTH_COMPONENT16 as i32, format),
        (gl::DEPTH_COMPONENT, gl::UNSIGNED_INT) => plain(gl::DEPTH_COMPONENT24 as i32, format),
        (gl::DEPTH_STENCIL, gl::UNSIGNED_INT_24_8) => plain(gl::DEPTH24_STENCIL8 as i32, format),
        _ => plain(internal, format),
    }
}

fn apply_swizzle(m: &mut Machine, swizzle: Option<[u32; 4]>) {
    let had = bound_mut(m, gl::TEXTURE_2D).map(|t| t.swizzled).unwrap_or(false);
    if swizzle.is_none() && !had {
        return;
    }
    let s = swizzle.unwrap_or([gl::RED, gl::GREEN, gl::BLUE, gl::ALPHA]);
    let g = host_gl(m);
    unsafe {
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_SWIZZLE_R, s[0] as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_SWIZZLE_G, s[1] as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_SWIZZLE_B, s[2] as i32);
        g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_SWIZZLE_A, s[3] as i32);
    }
    if let Some(t) = bound_mut(m, gl::TEXTURE_2D) {
        t.swizzled = swizzle.is_some();
    }
}

fn base_of(format: u32) -> u32 {
    if format == gl::BGRA_EXT {
        gl::RGBA
    } else {
        format
    }
}

fn record_level(m: &mut Machine, target: u32, level: i32, base: u32, w: i32, h: i32) {
    if let Some(t) = bound_mut(m, target) {
        if level == 0 {
            if t.width != w || t.height != h {
                t.levels = 0;
            }
            t.width = w;
            t.height = h;
            t.base = base;
        }
        if (0..32).contains(&level) {
            t.levels |= 1 << level;
        }
    }
}

fn record_storage(m: &mut Machine, target: u32, level: i32, fmt: (i32, u32, u32)) {
    if let Some(t) = bound_mut(m, target).filter(|_| level == 0) {
        t.host_fmt = Some(fmt);
    }
}

fn after_level0_change(m: &mut Machine, target: u32, level: i32) {
    if level != 0 || !is_es1(m) {
        return;
    }
    let gen = bound_mut(m, target).map(|t| t.generate_mipmap).unwrap_or(false);
    if gen {
        unsafe { host_gl(m).GenerateMipmap(target) };
        if let Some(t) = bound_mut(m, target) {
            t.all_levels();
        }
    }
}

fn upload(m: &mut Machine, sub: bool, target: u32, level: i32, rect: (i32, i32, i32, i32), fmt: (i32, u32, u32), pixels: GuestPtr) {
    let (x, y, w, h) = rect;
    let (internal, format, ty) = fmt;
    if !require_context(m) {
        return;
    }
    if m.options.trace {
        let name = m.fw.gles.bound_2d[m.fw.gles.active_unit];
        crate::libc::write_stderr(format!("[trace]   tex {} name={name} level={level} {x},{y} {w}x{h} internal={internal:#x} format={format:#x} type={ty:#x} pixels={pixels:#x}
", if sub { "sub" } else { "image" }).as_bytes());
    }
    let Some(size) = image_size(m, w, h, format, ty) else {
        set_error(m, gl::INVALID_ENUM);
        return;
    };
    let hf = host_format(internal, format, ty);
    let converted: Vec<u8>;
    let ptr: *const c_void = if pixels == 0 || size == 0 {
        std::ptr::null()
    } else if format == gl::BGRA_EXT {
        let mut data = m.mem().bytes(pixels, size).to_vec();
        for px in data.as_chunks_mut::<4>().0.iter_mut() {
            px.swap(0, 2);
        }
        converted = data;
        converted.as_ptr().cast()
    } else {
        m.mem().bytes(pixels, size).as_ptr().cast()
    };
    let s = scale::texture_scale(m, target);
    unsafe {
        if s > 1 {
            scale::scaled_image(m, sub, level, rect, (hf.internal, hf.format, hf.ty), ptr, s);
        } else if sub {
            host_gl(m).TexSubImage2D(target, level, x, y, w, h, hf.format, hf.ty, ptr);
        } else {
            host_gl(m).TexImage2D(target, level, hf.internal, w, h, 0, hf.format, hf.ty, ptr);
        }
    }
    if !sub {
        record_storage(m, target, level, (hf.internal, hf.format, hf.ty));
        record_level(m, target, level, base_of(format), w, h);
        if level == 0 && target == gl::TEXTURE_2D {
            apply_swizzle(m, hf.swizzle);
        }
    }
    after_level0_change(m, target, level);
}

pub fn create_texture(m: &mut Machine, target: u32, size: (i32, i32), fmt: (i32, u32, u32), pixels: GuestPtr) -> u32 {
    let (w, h) = size;
    if !require_context(m) {
        return 0;
    }
    let mut name = 0u32;
    unsafe { host_gl(m).GenTextures(1, &mut name) };
    super::track(m, super::Kind::Texture, name);
    let unit = m.fw.gles.active_unit;
    let prev = if target == gl::TEXTURE_2D { m.fw.gles.bound_2d[unit] } else { super::current_binding(m, gl::TEXTURE_BINDING_CUBE_MAP) as u32 };
    unsafe { host_gl(m).BindTexture(target, name) };
    if target == gl::TEXTURE_2D {
        m.fw.gles.bound_2d[unit] = name;
        m.fw.gles.textures.entry(name).or_default();
    }
    let align = m.fw.gles.unpack_alignment;
    unsafe { host_gl(m).PixelStorei(gl::UNPACK_ALIGNMENT, 4) };
    upload(m, false, target, 0, (0, 0, w, h), fmt, pixels);
    unsafe {
        host_gl(m).PixelStorei(gl::UNPACK_ALIGNMENT, if align <= 0 { 4 } else { align });
        host_gl(m).BindTexture(target, prev);
    }
    if target == gl::TEXTURE_2D {
        m.fw.gles.bound_2d[unit] = prev;
    }
    name
}

pub fn delete_texture(m: &mut Machine, name: u32) {
    if name == 0 || !require_context(m) {
        return;
    }
    unsafe { host_gl(m).DeleteTextures(1, &name) };
    super::untrack(m, super::Kind::Texture, name);
    m.fw.gles.textures.remove(&name);
    for b in m.fw.gles.bound_2d.iter_mut() {
        if *b == name {
            *b = 0;
        }
    }
}

pub fn tex_image_3d(m: &mut Machine) {
    let (target, level, internal, w, h, d, _border, format, ty, pixels): (u32, i32, i32, i32, i32, i32, i32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let ptr = match image_size(m, w, h.saturating_mul(d), format, ty) {
        Some(size) if pixels != 0 && size > 0 => m.mem().bytes(pixels, size).as_ptr() as *const c_void,
        Some(_) => std::ptr::null(),
        None => {
            set_error(m, gl::INVALID_ENUM);
            return;
        }
    };
    unsafe { host_gl(m).TexImage3D(target, level, internal, w, h, d, 0, format, ty, ptr) };
}

pub fn tex_sub_image_3d(m: &mut Machine) {
    let (target, level, x, y, z, w, h, d, format, ty, pixels): (u32, i32, i32, i32, i32, i32, i32, i32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let Some(size) = image_size(m, w, h.saturating_mul(d), format, ty) else {
        set_error(m, gl::INVALID_ENUM);
        return;
    };
    if pixels == 0 || size == 0 {
        return;
    }
    let ptr = m.mem().bytes(pixels, size).as_ptr() as *const c_void;
    unsafe { host_gl(m).TexSubImage3D(target, level, x, y, z, w, h, d, format, ty, ptr) };
}

pub fn tex_image_2d(m: &mut Machine) {
    let (target, level, internal, w, h, _border, format, ty, pixels): (u32, i32, i32, i32, i32, i32, u32, u32, GuestPtr) =
        m.args();
    upload(m, false, target, level, (0, 0, w, h), (internal, format, ty), pixels);
}

pub fn tex_sub_image_2d(m: &mut Machine) {
    let (target, level, x, y, w, h, format, ty, pixels): (u32, i32, i32, i32, i32, i32, u32, u32, GuestPtr) = m.args();
    upload(m, true, target, level, (x, y, w, h), (0, format, ty), pixels);
}

fn upload_rgba(m: &mut Machine, target: u32, level: i32, w: i32, h: i32, rgba: &[u8]) {
    let prev_align = m.fw.gles.unpack_alignment;
    let s = scale::texture_scale(m, target);
    let fmt = (gl::RGBA as i32, gl::RGBA, gl::UNSIGNED_BYTE);
    unsafe {
        host_gl(m).PixelStorei(gl::UNPACK_ALIGNMENT, 1);
        if s > 1 {
            scale::scaled_image(m, false, level, (0, 0, w, h), fmt, rgba.as_ptr().cast(), s);
        } else {
            host_gl(m).TexImage2D(target, level, fmt.0, w, h, 0, fmt.1, fmt.2, rgba.as_ptr().cast());
        }
        host_gl(m).PixelStorei(gl::UNPACK_ALIGNMENT, if prev_align <= 0 { 4 } else { prev_align });
    }
    record_storage(m, target, level, fmt);
}

fn pvrtc_size(w: i32, h: i32, two: bool) -> u32 {
    let (bw, bh) = if two { (8, 4) } else { (4, 4) };
    let bx = (w.max(1) as u32).div_ceil(bw).max(2);
    let by = (h.max(1) as u32).div_ceil(bh).max(2);
    bx * by * 8
}

fn palette_entry(format: u32, pal: &[u8], i: usize) -> [u8; 4] {
    match format {
        0x8B90 | 0x8B95 => [pal[i * 3], pal[i * 3 + 1], pal[i * 3 + 2], 255],
        0x8B91 | 0x8B96 => [pal[i * 4], pal[i * 4 + 1], pal[i * 4 + 2], pal[i * 4 + 3]],
        _ => {
            let v = u16::from_le_bytes([pal[i * 2], pal[i * 2 + 1]]) as u32;
            let x = |v: u32, bits: u32| ((v * 255 + ((1 << bits) - 1) / 2) / ((1 << bits) - 1)) as u8;
            match format {
                0x8B92 | 0x8B97 => [x(v >> 11, 5), x((v >> 5) & 63, 6), x(v & 31, 5), 255],
                0x8B93 | 0x8B98 => [x(v >> 12, 4), x((v >> 8) & 15, 4), x((v >> 4) & 15, 4), x(v & 15, 4)],
                _ => [x(v >> 11, 5), x((v >> 6) & 31, 5), x((v >> 1) & 31, 5), if v & 1 != 0 { 255 } else { 0 }],
            }
        }
    }
}

fn paletted(m: &mut Machine, target: u32, level: i32, format: u32, w: i32, h: i32, data: &[u8]) {
    if level > 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    let four = format <= 0x8B94;
    let entries = if four { 16 } else { 256 };
    let entry_size = match format {
        0x8B90 | 0x8B95 => 3,
        0x8B91 | 0x8B96 => 4,
        _ => 2,
    };
    let pal_len = entries * entry_size;
    let levels = (-level) as u32 + 1;
    let mut off = pal_len;
    let mut need = pal_len;
    for l in 0..levels {
        let (lw, lh) = ((w >> l).max(1) as usize, (h >> l).max(1) as usize);
        need += if four { (lw * lh).div_ceil(2) } else { lw * lh };
    }
    if data.len() < need {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    let pal = &data[..pal_len];
    let base = if matches!(format, 0x8B90 | 0x8B95 | 0x8B92 | 0x8B97) { gl::RGB } else { gl::RGBA };
    for l in 0..levels {
        let (lw, lh) = ((w >> l).max(1) as usize, (h >> l).max(1) as usize);
        let mut rgba = Vec::with_capacity(lw * lh * 4);
        for p in 0..lw * lh {
            let idx = if four {
                let b = data[off + p / 2];
                if p % 2 == 0 { b >> 4 } else { b & 15 }
            } else {
                data[off + p]
            };
            rgba.extend_from_slice(&palette_entry(format, pal, idx as usize));
        }
        off += if four { (lw * lh).div_ceil(2) } else { lw * lh };
        upload_rgba(m, target, l as i32, lw as i32, lh as i32, &rgba);
        record_level(m, target, l as i32, base, lw as i32, lh as i32);
    }
    after_level0_change(m, target, 0);
}

pub fn compressed_tex_image_2d(m: &mut Machine) {
    let (target, level, internal, w, h, _border, size, data): (u32, i32, u32, i32, i32, i32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if is_etc2(internal) {
        let ptr = if data == 0 { std::ptr::null() } else { m.mem().bytes(data, size).as_ptr() as *const c_void };
        unsafe { host_gl(m).CompressedTexImage2D(target, level, internal, w, h, 0, size as i32, ptr) };
        let base = if matches!(internal, 0x9276..=0x9279) { gl::RGBA } else { gl::RGB };
        record_level(m, target, level, base, w, h);
        after_level0_change(m, target, level);
        return;
    }
    let bytes = if data == 0 { vec![0u8; size as usize] } else { m.mem().bytes(data, size).to_vec() };
    match internal {
        0x8C00..=0x8C03 => {
            let two = internal & 1 != 0;
            if level < 0 || bytes.len() < pvrtc_size(w, h, two) as usize || w <= 0 || h <= 0 || (w & (w - 1)) != 0 || (h & (h - 1)) != 0 {
                set_error(m, gl::INVALID_VALUE);
                return;
            }
            let Some(mut rgba) = pvrtc::decode(&bytes, w as u32, h as u32, two) else {
                set_error(m, gl::INVALID_VALUE);
                return;
            };
            let base = if internal < 0x8C02 { gl::RGB } else { gl::RGBA };
            if base == gl::RGB {
                for p in rgba.as_chunks_mut::<4>().0.iter_mut() {
                    p[3] = 255;
                }
            }
            upload_rgba(m, target, level, w, h, &rgba);
            record_level(m, target, level, base, w, h);
            after_level0_change(m, target, level);
        }
        0x8B90..=0x8B99 if is_es1(m) => paletted(m, target, level, internal, w, h, &bytes),
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn is_etc2(internal: u32) -> bool {
    (0x9270..=0x9279).contains(&internal)
}

pub fn compressed_tex_sub_image_2d(m: &mut Machine) {
    let (target, level, x, y, w, h, format, size, data): (u32, i32, i32, i32, i32, i32, u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if !is_etc2(format) || data == 0 {
        set_error(m, gl::INVALID_OPERATION);
        return;
    }
    let ptr = m.mem().bytes(data, size).as_ptr() as *const c_void;
    unsafe { host_gl(m).CompressedTexSubImage2D(target, level, x, y, w, h, format, size as i32, ptr) };
}

pub fn copy_tex_image_2d(m: &mut Machine) {
    let (target, level, internal, x, y, w, h, border): (u32, i32, u32, i32, i32, i32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    let s = if scale::render_scale() > 1 {
        scale::copy_tex_image(m, target, level, internal, (x, y, w, h), border)
    } else {
        unsafe { host_gl(m).CopyTexImage2D(target, level, internal, x, y, w, h, border) };
        1
    };
    record_level(m, target, level, internal, w, h);
    record_storage(m, target, level, (internal as i32, internal, gl::UNSIGNED_BYTE));
    if level == 0 {
        if let Some(t) = bound_mut(m, target) {
            t.scale = s;
        }
    }
    after_level0_change(m, target, level);
}

pub fn copy_tex_sub_image_2d(m: &mut Machine) {
    let (target, level, xo, yo, x, y, w, h): (u32, i32, i32, i32, i32, i32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if scale::render_scale() > 1 {
        scale::copy_tex_sub_image(m, target, level, (xo, yo), (x, y, w, h));
    } else {
        unsafe { host_gl(m).CopyTexSubImage2D(target, level, xo, yo, x, y, w, h) };
    }
    after_level0_change(m, target, level);
}

pub fn generate_mipmap(m: &mut Machine) {
    let (target,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).GenerateMipmap(target) };
    if let Some(t) = bound_mut(m, target) {
        t.all_levels();
    }
}

fn tex_param(m: &mut Machine, target: u32, pname: u32, vals: &[f32], ints: &[i32]) {
    if !require_context(m) {
        return;
    }
    match pname {
        GENERATE_MIPMAP if is_es1(m) => {
            if let Some(t) = bound_mut(m, target) {
                t.generate_mipmap = ints[0] != 0;
            }
            return;
        }
        CROP_RECT if is_es1(m) => {
            if ints.len() < 4 {
                set_error(m, gl::INVALID_ENUM);
                return;
            }
            if let Some(t) = bound_mut(m, target) {
                t.crop = [ints[0], ints[1], ints[2], ints[3]];
            }
            return;
        }
        gl::TEXTURE_MIN_FILTER => {
            if let Some(t) = bound_mut(m, target) {
                t.min_filter = ints[0] as u32;
            }
        }
        gl::TEXTURE_MAX_LEVEL => {
            if let Some(t) = bound_mut(m, target) {
                t.max_level = ints[0];
            }
        }
        _ => {}
    }
    unsafe {
        if pname == MAX_ANISOTROPY {
            host_gl(m).TexParameterf(target, pname, vals[0]);
        } else {
            host_gl(m).TexParameteri(target, pname, ints[0]);
        }
    }
}

fn param_count(pname: u32) -> u32 {
    if pname == CROP_RECT {
        4
    } else {
        1
    }
}

pub fn tex_parameteri(m: &mut Machine) {
    let (target, pname, v): (u32, u32, i32) = m.args();
    tex_param(m, target, pname, &[v as f32], &[v]);
}

pub fn tex_parameterf(m: &mut Machine) {
    let (target, pname, v): (u32, u32, f32) = m.args();
    tex_param(m, target, pname, &[v], &[v as i32]);
}

pub fn tex_parameterx(m: &mut Machine) {
    let (target, pname, v): (u32, u32, i32) = m.args();
    let f = if pname == MAX_ANISOTROPY { v as f32 / 65536.0 } else { v as f32 };
    tex_param(m, target, pname, &[f], &[f as i32]);
}

fn read_vec(m: &Machine, p: GuestPtr, n: u32) -> Vec<u32> {
    (0..n).map(|i| m.mem().read_u32(p + i * 4)).collect()
}

pub fn tex_parameteriv(m: &mut Machine) {
    let (target, pname, p): (u32, u32, GuestPtr) = m.args();
    let v: Vec<i32> = read_vec(m, p, param_count(pname)).into_iter().map(|x| x as i32).collect();
    let f: Vec<f32> = v.iter().map(|x| *x as f32).collect();
    tex_param(m, target, pname, &f, &v);
}

pub fn tex_parameterfv(m: &mut Machine) {
    let (target, pname, p): (u32, u32, GuestPtr) = m.args();
    let f: Vec<f32> = read_vec(m, p, param_count(pname)).into_iter().map(f32::from_bits).collect();
    let v: Vec<i32> = f.iter().map(|x| *x as i32).collect();
    tex_param(m, target, pname, &f, &v);
}

pub fn tex_parameterxv(m: &mut Machine) {
    let (target, pname, p): (u32, u32, GuestPtr) = m.args();
    let raw: Vec<i32> = read_vec(m, p, param_count(pname)).into_iter().map(|x| x as i32).collect();
    let f: Vec<f32> = raw.iter().map(|x| if pname == MAX_ANISOTROPY { *x as f32 / 65536.0 } else { *x as f32 }).collect();
    let v: Vec<i32> = f.iter().map(|x| *x as i32).collect();
    tex_param(m, target, pname, &f, &v);
}

fn tex_param_values(m: &mut Machine, target: u32, pname: u32) -> Option<Vec<f32>> {
    if !require_context(m) {
        return None;
    }
    match pname {
        GENERATE_MIPMAP if is_es1(m) => bound_mut(m, target).map(|t| vec![t.generate_mipmap as i32 as f32]),
        CROP_RECT if is_es1(m) => bound_mut(m, target).map(|t| t.crop.iter().map(|x| *x as f32).collect()),
        _ => {
            let mut v = [0f32; 4];
            unsafe { host_gl(m).GetTexParameterfv(target, pname, v.as_mut_ptr()) };
            Some(vec![v[0]])
        }
    }
}

pub fn get_tex_parameteriv(m: &mut Machine) {
    let (target, pname, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = tex_param_values(m, target, pname) {
        for (i, x) in v.iter().enumerate() {
            m.mem_mut().write_u32(out + i as u32 * 4, *x as i32 as u32);
        }
    }
}

pub fn get_tex_parameterfv(m: &mut Machine) {
    let (target, pname, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = tex_param_values(m, target, pname) {
        for (i, x) in v.iter().enumerate() {
            m.mem_mut().write_f32(out + i as u32 * 4, *x);
        }
    }
}

pub fn get_tex_parameterxv(m: &mut Machine) {
    let (target, pname, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = tex_param_values(m, target, pname) {
        for (i, x) in v.iter().enumerate() {
            let fx = if pname == MAX_ANISOTROPY { (*x * 65536.0) as i32 } else { *x as i32 };
            m.mem_mut().write_u32(out + i as u32 * 4, fx as u32);
        }
    }
}

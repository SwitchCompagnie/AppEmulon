use super::{current_binding, host_gl};
use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ContextData {
    pub api: u32,
    pub sharegroup: Id,
    #[serde(default)]
    pub multi_threaded: bool,
    #[serde(default)]
    pub debug_label: Id,
}

fn init_with_api(m: &mut Machine) {
    let (this, _sel, api): (Id, Sel, u32) = m.args();
    if api != super::ES1 && api != super::ES2 {
        free_object(m, this);
        m.ret_u32(0);
        return;
    }
    let group = msg_new_sharegroup(m);
    m.objc.set_host(this, ContextData { api, sharegroup: group, multi_threaded: false, debug_label: NIL });
    m.ret_u32(this);
}

fn init_with_api_sharegroup(m: &mut Machine) {
    let (this, _sel, api, group): (Id, Sel, u32, Id) = m.args();
    if api != super::ES1 && api != super::ES2 {
        free_object(m, this);
        m.ret_u32(0);
        return;
    }
    let group = if group == NIL { msg_new_sharegroup(m) } else { objc::retain(m, group) };
    m.objc.set_host(this, ContextData { api, sharegroup: group, multi_threaded: false, debug_label: NIL });
    m.ret_u32(this);
}

fn msg_new_sharegroup(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "EAGLSharegroup");
    alloc_object(m, cls)
}

fn api(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ContextData>(this).map(|c| c.api).unwrap_or(0);
    m.ret_u32(r);
}

fn sharegroup(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ContextData>(this).map(|c| c.sharegroup).unwrap_or(NIL);
    m.ret_u32(r);
}

fn multi_threaded(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ContextData>(this).is_some_and(|c| c.multi_threaded);
    m.ret_bool(r);
}

fn set_multi_threaded(m: &mut Machine) {
    let (this, _sel, on): (Id, Sel, u32) = m.args();
    if let Some(c) = m.objc.host_mut::<ContextData>(this) {
        c.multi_threaded = on & 0xff != 0;
    }
}

fn debug_label(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ContextData>(this).map(|c| c.debug_label).unwrap_or(NIL);
    m.ret_u32(r);
}

fn set_debug_label(m: &mut Machine) {
    let (this, _sel, label): (Id, Sel, Id) = m.args();
    if m.objc.host::<ContextData>(this).is_none() {
        return;
    }
    let label = if label == NIL { NIL } else { objc::msg(m, label, "copy", &[]) };
    let old = m.objc.host_mut::<ContextData>(this).map(|c| std::mem::replace(&mut c.debug_label, label)).unwrap_or(NIL);
    objc::release(m, old);
}

fn set_current_context(m: &mut Machine) {
    let (_cls, _sel, ctx): (Class, Sel, Id) = m.args();
    let old = m.fw.gles.current_context;
    if old != ctx {
        let ctx = objc::retain(m, ctx);
        m.fw.gles.current_context = ctx;
        m.fw.gles.api = m.objc.host::<ContextData>(ctx).map(|c| c.api).unwrap_or(0);
        objc::release(m, old);
    }
    if ctx != NIL && m.fw.uikit.host.is_some() {
        super::sync_context(m);
    }
    if m.fw.uikit.host.is_none() {
        m.crash("EAGLContext setCurrentContext: before the host window exists");
    }
    m.ret_bool(true);
}

fn current_context(m: &mut Machine) {
    let r = m.fw.gles.current_context;
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((g, label)) = m.objc.host::<ContextData>(this).map(|c| (c.sharegroup, c.debug_label)) {
        objc::release(m, g);
        objc::release(m, label);
    }
    super::forget_context(m, this);
    if let Some(state) = m.fw.gles.es1.remove(&this) {
        if m.fw.uikit.host.is_some() {
            for p in state.program_ids() {
                unsafe { host_gl(m).DeleteProgram(p) };
            }
        }
    }
    free_object(m, this);
}

fn renderbuffer_storage_from_drawable(m: &mut Machine) {
    let (_this, _sel, target, drawable): (Id, Sel, u32, Id) = m.args();
    if m.fw.gles.current_context == 0 {
        m.crash("renderbufferStorage:fromDrawable: without a current context");
    }
    super::sync_context(m);
    let layer_cls = objc::class_named(m, "CAEAGLLayer");
    if drawable == NIL || !m.objc.is_subclass(objc::isa(m, drawable), layer_cls) {
        m.ret_bool(false);
        return;
    }
    let (view, scale, props) = m
        .objc
        .host::<crate::uikit::view::LayerData>(drawable)
        .map(|l| (l.view, l.contents_scale, l.drawable_properties))
        .unwrap_or((NIL, 1.0, NIL));
    let b = crate::uikit::view::bounds_of(m, view);
    let w = (b.w * scale).round() as i32;
    let h = (b.h * scale).round() as i32;
    let mut fmt = gl::RGBA8;
    if props != NIL {
        let v = crate::foundation::dictionary::get_str(m, props, "EAGLDrawablePropertyColorFormat");
        if v != NIL {
            match crate::foundation::string::to_rust(m, v).as_str() {
                "EAGLColorFormatRGB565" => fmt = gl::RGB565,
                "EAGLColorFormatSRGBA8" => fmt = gl::SRGB8_ALPHA8,
                _ => {}
            }
        }
    }
    let s = super::render_scale();
    unsafe { host_gl(m).RenderbufferStorage(target, fmt, w * s, h * s) };
    let rb = current_binding(m, gl::RENDERBUFFER_BINDING) as u32;
    m.fw.gles.rb_size.insert(rb, (w, h));
    crate::uikit::compositor::register_drawable(m, rb, drawable);
    m.ret_bool(w > 0 && h > 0);
}

pub fn capture(m: &mut Machine) {
    m.options.frames_presented += 1;
    let wall = m.script_time().unwrap_or(0.0);
    if let Some(i) = m.options.shots.iter().position(|(t, _)| wall >= *t) {
        let (_, path) = m.options.shots.remove(i);
        write_screenshot(m, &path);
    }
    if let Some(i) = m.options.window_shots.iter().position(|(t, _)| wall >= *t) {
        let (_, path) = m.options.window_shots.remove(i);
        match m.fw.uikit.host.as_mut().and_then(|h| h.read_window()) {
            Some((w, h, px)) => {
                if let Err(e) = std::fs::write(&path, crate::uikit::png::encode(w, h, &px)) {
                    eprintln!("[shot] cannot write {}: {e}", path.display());
                }
            }
            None => eprintln!("[shot] the window cannot be read for {}", path.display()),
        }
    }
    first_content(m);
    let Some(path) = m.options.screenshot.clone() else {
        return;
    };
    if m.options.frames_presented != m.options.screenshot_after_frames.max(1) {
        return;
    }
    write_screenshot(m, &path);
}

const FIRST_CONTENT_FRAMES: u64 = 900;

fn first_content(m: &mut Machine) {
    if m.options.first_content_shot.is_none() {
        return;
    }
    if m.options.frames_presented > FIRST_CONTENT_FRAMES {
        m.options.first_content_shot = None;
        return;
    }
    let (w, h, px) = read_frame(m);
    if !crate::uikit::png::has_content(&px) {
        return;
    }
    if let Some(path) = m.options.first_content_shot.take() {
        let _ = std::fs::write(path, crate::uikit::png::encode(w, h, &px));
    }
}

fn write_screenshot(m: &mut Machine, path: &std::path::Path) {
    let (w, h, px) = read_frame(m);
    let _ = std::fs::write(path, crate::uikit::png::encode(w, h, &px));
    if m.options.trace {
        crate::uikit::view::dump_tree(m);
    }
}

fn read_frame(m: &mut Machine) -> (u32, u32, Vec<u8>) {
    let (w, h) = m.fw.uikit.host.as_ref().map(|h| h.framebuffer_size()).unwrap_or((0, 0));
    let mut px = vec![0u8; (w * h * 4) as usize];
    let fb = crate::uikit::game_framebuffer(m);
    let g = host_gl(m);
    unsafe {
        let mut prev = 0i32;
        g.GetIntegerv(gl::READ_FRAMEBUFFER_BINDING, &mut prev);
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, fb);
        g.PixelStorei(gl::PACK_ALIGNMENT, 1);
        g.ReadPixels(0, 0, w as i32, h as i32, gl::RGBA, gl::UNSIGNED_BYTE, px.as_mut_ptr().cast());
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, prev as u32);
    }
    let mut flipped = Vec::with_capacity(px.len());
    for row in (0..h as usize).rev() {
        flipped.extend_from_slice(&px[row * w as usize * 4..(row + 1) * w as usize * 4]);
    }
    for p in flipped.chunks_exact_mut(4) {
        p[3] = 255;
    }
    (w, h, flipped)
}

const VSYNC: f64 = 1.0 / 60.0;

fn wait_for_vsync(m: &mut Machine) {
    let last = m.fw.gles.last_vsync;
    let now = m.now_seconds();
    let next = last + VSYNC;
    if last > 0.0 && now < next {
        crate::foundation::runloop::wait_host(m, std::time::Duration::from_secs_f64(next - now));
        m.fw.gles.last_vsync = next;
    } else {
        m.fw.gles.last_vsync = now;
    }
}

fn present_renderbuffer(m: &mut Machine) {
    let (_this, _sel, _target): (Id, Sel, u32) = m.args();
    if m.fw.gles.current_context == 0 {
        m.ret_bool(false);
        return;
    }
    let rb = current_binding(m, gl::RENDERBUFFER_BINDING) as u32;
    let Some(&fbo) = m.fw.gles.rb_attachment.get(&rb) else {
        m.ret_bool(false);
        return;
    };
    let (w, h) = m.fw.gles.rb_size.get(&rb).copied().unwrap_or((0, 0));
    let p = m.phase_start();
    wait_for_vsync(m);
    m.phase_end(7, p);
    let s = super::render_scale();
    let p = m.phase_start();
    let r = crate::uikit::compositor::present_gl(m, rb, fbo, w * s, h * s);
    m.phase_end(8, p);
    m.ret_bool(r);
}

fn string_cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, s);
    let cell = m.alloc_static(4);
    m.mem_mut().write_u32(cell, o);
    cell
}

fn k_color_format(m: &mut Machine) -> GuestPtr {
    string_cell(m, "EAGLDrawablePropertyColorFormat")
}

fn k_retained_backing(m: &mut Machine) -> GuestPtr {
    string_cell(m, "EAGLDrawablePropertyRetainedBacking")
}

fn k_rgba8(m: &mut Machine) -> GuestPtr {
    string_cell(m, "EAGLColorFormatRGBA8")
}

fn k_rgb565(m: &mut Machine) -> GuestPtr {
    string_cell(m, "EAGLColorFormatRGB565")
}

fn k_srgba8(m: &mut Machine) -> GuestPtr {
    string_cell(m, "EAGLColorFormatSRGBA8")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kEAGLDrawablePropertyColorFormat", k_color_format),
    ("_kEAGLDrawablePropertyRetainedBacking", k_retained_backing),
    ("_kEAGLColorFormatRGBA8", k_rgba8),
    ("_kEAGLColorFormatRGB565", k_rgb565),
    ("_kEAGLColorFormatSRGBA8", k_srgba8),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "EAGLSharegroup",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "EAGLContext",
        superclass: Some("NSObject"),
        class_methods: &[
            ("setCurrentContext:", set_current_context),
            ("currentContext", current_context),
        ],
        instance_methods: &[
            ("initWithAPI:", init_with_api),
            ("initWithAPI:sharegroup:", init_with_api_sharegroup),
            ("API", api),
            ("sharegroup", sharegroup),
            ("isMultiThreaded", multi_threaded),
            ("multiThreaded", multi_threaded),
            ("setMultiThreaded:", set_multi_threaded),
            ("debugLabel", debug_label),
            ("setDebugLabel:", set_debug_label),
            ("renderbufferStorage:fromDrawable:", renderbuffer_storage_from_drawable),
            ("presentRenderbuffer:", present_renderbuffer),
            ("dealloc", dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use crate::objc::NIL;
    use crate::testbench::Bench;

    #[test]
    fn context_debug_label_is_copied() {
        let mut b = Bench::new();
        let ctx = b.class_msg("EAGLContext", "alloc", &[]);
        let ctx = b.msg(ctx, "initWithAPI:", &[2]);
        assert_eq!(b.msg(ctx, "debugLabel", &[]), NIL);
        let label = b.class_msg("NSMutableString", "string", &[]);
        let part = b.string("Main");
        b.msg(label, "appendString:", &[part]);
        b.msg(ctx, "setDebugLabel:", &[label]);
        let tail = b.string(" view");
        b.msg(label, "appendString:", &[tail]);
        let got = b.msg(ctx, "debugLabel", &[]);
        assert_eq!(b.to_string(got).as_deref(), Some("Main"));
        b.msg(ctx, "setDebugLabel:", &[NIL]);
        assert_eq!(b.msg(ctx, "debugLabel", &[]), NIL);
    }
}

use super::view::{bounds_of, window_of, LayerData};
use super::{ext, ext_get, ext_take};
use crate::gles::host_gl;
use crate::objc::{self, msg, msg_class, responds_to, ClassTemplate, Id, Sel, NIL};
use crate::frameworks::DataFn;
use crate::Machine;
use appemulon_host::gl;

const GL_RENDERBUFFER: u32 = 0x8D41;

#[derive(serde::Serialize, serde::Deserialize)]
struct GlkViewData {
    context: Id,
    delegate: Id,
    color_format: i32,
    depth_format: i32,
    stencil_format: i32,
    multisample: i32,
    enable_set_needs_display: bool,
    fbo: u32,
    color: u32,
    depth: u32,
    width: i32,
    height: i32,
}

impl Default for GlkViewData {
    fn default() -> Self {
        GlkViewData { context: NIL, delegate: NIL, color_format: 0, depth_format: 0, stencil_format: 0, multisample: 0, enable_set_needs_display: true, fbo: 0, color: 0, depth: 0, width: 0, height: 0 }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct GlkControllerData {
    delegate: Id,
    preferred_fps: i32,
    paused: bool,
    pause_on_resign: bool,
    resume_on_active: bool,
    frames_displayed: i32,
    first_resume: f64,
    last_resume: f64,
    last_update: f64,
    last_draw: f64,
    since_update: f64,
    since_draw: f64,
    next: f64,
}

impl Default for GlkControllerData {
    fn default() -> Self {
        GlkControllerData { delegate: NIL, preferred_fps: 30, paused: false, pause_on_resign: true, resume_on_active: true, frames_displayed: 0, first_resume: -1.0, last_resume: -1.0, last_update: -1.0, last_draw: -1.0, since_update: 0.0, since_draw: 0.0, next: 0.0 }
    }
}

fn super_call(m: &mut Machine, class: &str, this: Id, sel: &str, args: &[u32]) -> u32 {
    let s = objc::sel(m, sel);
    let cls = objc::class_named(m, class);
    let imp = m.objc.lookup_imp(cls, s).unwrap_or_else(|| m.crash(&format!("{class} does not implement {sel}")));
    let mut all = vec![this, s];
    all.extend_from_slice(args);
    objc::call_imp(m, imp, &all).0
}

fn gv(m: &mut Machine, v: Id) -> &mut GlkViewData {
    ext::<GlkViewData>(m, v)
}

fn setup_view(m: &mut Machine, v: Id) {
    gv(m, v);
    let scale = super::screen_scale();
    msg(m, v, "setContentScaleFactor:", &[scale.to_bits()]);
}

fn layer_class(m: &mut Machine) {
    let c = objc::class_named(m, "CAEAGLLayer");
    m.ret_u32(c);
}

fn view_init_frame(m: &mut Machine) {
    let (this, _sel, x, y, w, h): (Id, Sel, u32, u32, u32, u32) = m.args();
    let r = super_call(m, "UIView", this, "initWithFrame:", &[x, y, w, h]);
    if r != NIL {
        setup_view(m, r);
    }
    m.ret_u32(r);
}

fn view_init_frame_context(m: &mut Machine) {
    let (this, _sel, x, y, w, h, ctx): (Id, Sel, u32, u32, u32, u32, Id) = m.args();
    let r = super_call(m, "UIView", this, "initWithFrame:", &[x, y, w, h]);
    if r != NIL {
        setup_view(m, r);
        let ctx = objc::retain(m, ctx);
        gv(m, r).context = ctx;
    }
    m.ret_u32(r);
}

fn view_init_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = super_call(m, "UIView", this, "initWithCoder:", &[c]);
    if r != NIL {
        setup_view(m, r);
    }
    m.ret_u32(r);
}

fn delete_drawable(m: &mut Machine, v: Id) {
    let Some((fbo, color, depth)) = ext_get::<GlkViewData>(m, v).map(|d| (d.fbo, d.color, d.depth)) else {
        return;
    };
    if fbo == 0 && color == 0 && depth == 0 {
        return;
    }
    let g = host_gl(m);
    unsafe {
        if fbo != 0 {
            g.DeleteFramebuffers(1, &fbo);
        }
        if color != 0 {
            g.DeleteRenderbuffers(1, &color);
        }
        if depth != 0 {
            g.DeleteRenderbuffers(1, &depth);
        }
    }
    m.fw.gles.rb_attachment.remove(&color);
    m.fw.gles.rb_size.remove(&color);
    m.fw.gles.rb_size.remove(&depth);
    crate::gles::untrack(m, crate::gles::Kind::Framebuffer, fbo);
    crate::gles::untrack(m, crate::gles::Kind::Renderbuffer, color);
    crate::gles::untrack(m, crate::gles::Kind::Renderbuffer, depth);
    let d = gv(m, v);
    d.fbo = 0;
    d.color = 0;
    d.depth = 0;
    d.width = 0;
    d.height = 0;
}

fn pixel_size(m: &mut Machine, v: Id) -> (i32, i32) {
    let b = bounds_of(m, v);
    let layer = super::view::view_data(m, v).map(|d| d.layer).unwrap_or(NIL);
    let scale = m.objc.host::<LayerData>(layer).map(|l| l.contents_scale).unwrap_or(1.0);
    ((b.w * scale).round() as i32, (b.h * scale).round() as i32)
}

fn make_current(m: &mut Machine, v: Id) -> bool {
    let ctx = ext_get::<GlkViewData>(m, v).map(|d| d.context).unwrap_or(NIL);
    if ctx == NIL {
        return false;
    }
    if m.fw.gles.current_context != ctx {
        msg_class(m, "EAGLContext", "setCurrentContext:", &[ctx]);
    }
    true
}

fn ensure_drawable(m: &mut Machine, v: Id) -> bool {
    if !make_current(m, v) {
        return false;
    }
    let (w, h) = pixel_size(m, v);
    let d = gv(m, v);
    if d.fbo != 0 && d.width == w && d.height == h {
        return true;
    }
    let (color_format, depth_format, stencil_format, multisample, ctx) = (d.color_format, d.depth_format, d.stencil_format, d.multisample, d.context);
    if multisample != 0 {
        m.crash("GLKView drawableMultisample (multisampled drawables) is not implemented yet");
    }
    delete_drawable(m, v);
    if w <= 0 || h <= 0 {
        return false;
    }
    let layer = super::view::view_data(m, v).map(|d| d.layer).unwrap_or(NIL);
    if color_format == 1 {
        let key = crate::foundation::string::new_autoreleased(m, "EAGLDrawablePropertyColorFormat");
        let val = crate::foundation::string::new_autoreleased(m, "EAGLColorFormatRGB565");
        let dict = msg_class(m, "NSDictionary", "dictionaryWithObject:forKey:", &[val, key]);
        msg(m, layer, "setDrawableProperties:", &[dict]);
    } else if color_format != 0 {
        m.crash(&format!("GLKView drawableColorFormat {color_format} is not implemented yet"));
    }
    let (mut fbo, mut color, mut depth) = (0u32, 0u32, 0u32);
    unsafe {
        let g = host_gl(m);
        g.GenFramebuffers(1, &mut fbo);
        g.BindFramebuffer(gl::FRAMEBUFFER, fbo);
        g.GenRenderbuffers(1, &mut color);
        g.BindRenderbuffer(gl::RENDERBUFFER, color);
    }
    crate::gles::track(m, crate::gles::Kind::Framebuffer, fbo);
    crate::gles::track(m, crate::gles::Kind::Renderbuffer, color);
    let ok = msg(m, ctx, "renderbufferStorage:fromDrawable:", &[GL_RENDERBUFFER, layer]) & 0xff != 0;
    if !ok {
        m.crash("GLKView could not allocate storage for its drawable");
    }
    let depth_internal = match (depth_format, stencil_format) {
        (0, 0) => None,
        (_, 1) => Some((gl::DEPTH24_STENCIL8, true)),
        (1, 0) => Some((gl::DEPTH_COMPONENT16, false)),
        (2, 0) => Some((gl::DEPTH_COMPONENT24, false)),
        (df, sf) => m.crash(&format!("GLKView depth format {df} with stencil format {sf} is not implemented yet")),
    };
    unsafe {
        let g = host_gl(m);
        g.FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::RENDERBUFFER, color);
        if let Some((fmt, stencil)) = depth_internal {
            g.GenRenderbuffers(1, &mut depth);
            g.BindRenderbuffer(gl::RENDERBUFFER, depth);
            g.RenderbufferStorage(gl::RENDERBUFFER, fmt, w * crate::gles::render_scale(), h * crate::gles::render_scale());
            if stencil && depth_format != 0 {
                g.FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::DEPTH_STENCIL_ATTACHMENT, gl::RENDERBUFFER, depth);
            } else if stencil {
                g.FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::STENCIL_ATTACHMENT, gl::RENDERBUFFER, depth);
            } else {
                g.FramebufferRenderbuffer(gl::FRAMEBUFFER, gl::DEPTH_ATTACHMENT, gl::RENDERBUFFER, depth);
            }
            g.BindRenderbuffer(gl::RENDERBUFFER, color);
        }
    }
    crate::gles::track(m, crate::gles::Kind::Renderbuffer, depth);
    m.fw.gles.rb_attachment.insert(color, fbo);
    if depth != 0 {
        m.fw.gles.rb_size.insert(depth, (w, h));
    }
    let d = gv(m, v);
    d.fbo = fbo;
    d.color = color;
    d.depth = depth;
    d.width = w;
    d.height = h;
    true
}

fn bind(m: &mut Machine, v: Id) -> bool {
    if !ensure_drawable(m, v) {
        return false;
    }
    let (fbo, w, h) = ext_get::<GlkViewData>(m, v).map(|d| (d.fbo, d.width, d.height)).unwrap_or((0, 0, 0));
    unsafe { host_gl(m).BindFramebuffer(gl::FRAMEBUFFER, fbo) };
    crate::gles::set_drawable_viewport(m, [0, 0, w, h]);
    true
}

fn view_bind_drawable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    bind(m, this);
}

fn view_delete_drawable(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    delete_drawable(m, this);
}

pub fn display(m: &mut Machine, v: Id) {
    if !bind(m, v) {
        return;
    }
    let b = bounds_of(m, v);
    let rect = [b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()];
    let delegate = ext_get::<GlkViewData>(m, v).map(|d| d.delegate).unwrap_or(NIL);
    objc::retain(m, v);
    if delegate != NIL {
        msg(m, delegate, "glkView:drawInRect:", &[v, rect[0], rect[1], rect[2], rect[3]]);
    } else {
        msg(m, v, "drawRect:", &rect);
    }
    if make_current(m, v) {
        let (color, ctx) = ext_get::<GlkViewData>(m, v).map(|d| (d.color, d.context)).unwrap_or((0, NIL));
        if color != 0 {
            unsafe { host_gl(m).BindRenderbuffer(gl::RENDERBUFFER, color) };
            msg(m, ctx, "presentRenderbuffer:", &[GL_RENDERBUFFER]);
        }
    }
    m.fw.uikit.glk_pending.retain(|x| *x != v);
    objc::release(m, v);
}

fn view_display(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    display(m, this);
}

fn view_draw_rect(m: &mut Machine) {
    let (_this, _sel, _x, _y, _w, _h): (Id, Sel, u32, u32, u32, u32) = m.args();
}

fn view_set_needs_display(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if gv(m, this).enable_set_needs_display && !m.fw.uikit.glk_pending.contains(&this) {
        m.fw.uikit.glk_pending.push(this);
    }
}

fn view_context(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gv(m, this).context;
    m.ret_u32(r);
}

fn view_set_context(m: &mut Machine) {
    let (this, _sel, ctx): (Id, Sel, Id) = m.args();
    if gv(m, this).context == ctx {
        return;
    }
    if make_current(m, this) {
        delete_drawable(m, this);
    }
    let ctx = objc::retain(m, ctx);
    let old = std::mem::replace(&mut gv(m, this).context, ctx);
    objc::release(m, old);
}

fn view_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gv(m, this).delegate;
    m.ret_u32(r);
}

fn view_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    gv(m, this).delegate = d;
}

macro_rules! view_format {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = gv(m, this).$field;
            m.ret_i32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, i32) = m.args();
            if gv(m, this).$field != v {
                gv(m, this).$field = v;
                if make_current(m, this) {
                    delete_drawable(m, this);
                }
            }
        }
    };
}

view_format!(view_color_format, view_set_color_format, color_format);
view_format!(view_depth_format, view_set_depth_format, depth_format);
view_format!(view_stencil_format, view_set_stencil_format, stencil_format);
view_format!(view_multisample, view_set_multisample, multisample);

fn view_enable_snd(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gv(m, this).enable_set_needs_display;
    m.ret_bool(r);
}

fn view_set_enable_snd(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    gv(m, this).enable_set_needs_display = v;
}

fn view_drawable_width(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (fbo, w) = { let d = gv(m, this); (d.fbo, d.width) };
    let r = if fbo != 0 { w } else { pixel_size(m, this).0 };
    m.ret_i32(r);
}

fn view_drawable_height(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (fbo, h) = { let d = gv(m, this); (d.fbo, d.height) };
    let r = if fbo != 0 { h } else { pixel_size(m, this).1 };
    m.ret_i32(r);
}

fn view_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if make_current(m, this) {
        delete_drawable(m, this);
    }
    m.fw.uikit.glk_pending.retain(|x| *x != this);
    if let Some(d) = ext_take::<GlkViewData>(m, this) {
        objc::release(m, d.context);
    }
    super_call(m, "UIView", this, "dealloc", &[]);
}

fn gc(m: &mut Machine, vc: Id) -> &mut GlkControllerData {
    ext::<GlkControllerData>(m, vc)
}

fn register(m: &mut Machine, vc: Id) {
    gc(m, vc);
    if !m.fw.uikit.glk_controllers.contains(&vc) {
        m.fw.uikit.glk_controllers.push(vc);
    }
}

fn controller_view(m: &Machine, vc: Id) -> Id {
    m.objc.host::<super::view::ControllerData>(vc).map(|c| c.view).unwrap_or(NIL)
}

fn vc_init_nib(m: &mut Machine) {
    let (this, _sel, nib, bundle): (Id, Sel, Id, Id) = m.args();
    let r = super_call(m, "UIViewController", this, "initWithNibName:bundle:", &[nib, bundle]);
    if r != NIL {
        register(m, r);
    }
    m.ret_u32(r);
}

fn vc_init_coder(m: &mut Machine) {
    let (this, _sel, c): (Id, Sel, Id) = m.args();
    let r = super_call(m, "UIViewController", this, "initWithCoder:", &[c]);
    if r != NIL {
        register(m, r);
    }
    m.ret_u32(r);
}

fn vc_load_view(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    register(m, this);
    let has_nib = m.objc.host::<super::view::ControllerData>(this).is_some_and(|c| c.nib_name != NIL) || super::nib::controller_nib_name(m, this).is_some();
    if has_nib {
        super_call(m, "UIViewController", this, "loadView", &[]);
    } else {
        let b = super::screen_bounds();
        let v = msg_class(m, "GLKView", "alloc", &[]);
        let v = msg(m, v, "initWithFrame:", &[b.x.to_bits(), b.y.to_bits(), b.w.to_bits(), b.h.to_bits()]);
        msg(m, this, "setView:", &[v]);
        objc::release(m, v);
    }
    let v = controller_view(m, this);
    if v != NIL && objc::is_kind_of(m, v, "GLKView") && gv(m, v).delegate == NIL {
        gv(m, v).delegate = this;
    }
}

fn frames_per_second(preferred: i32) -> i32 {
    let p = preferred.clamp(1, 60);
    let interval = (60.0 / p as f64).round().max(1.0) as i32;
    60 / interval
}

pub fn tick(m: &mut Machine) {
    let pending = m.fw.uikit.glk_pending.clone();
    for v in pending {
        if m.fw.uikit.glk_pending.contains(&v) && window_of(m, v) != NIL {
            display(m, v);
        }
    }
    let now = m.now_seconds();
    let list = m.fw.uikit.glk_controllers.clone();
    for vc in list {
        if !m.fw.uikit.glk_controllers.contains(&vc) {
            continue;
        }
        let v = controller_view(m, vc);
        if v == NIL || window_of(m, v) == NIL {
            continue;
        }
        let d = gc(m, vc);
        if d.paused {
            continue;
        }
        let period = 1.0 / frames_per_second(d.preferred_fps) as f64;
        if d.first_resume < 0.0 {
            d.first_resume = now;
            d.last_resume = now;
            d.next = now;
        }
        if now < d.next - 0.002 {
            continue;
        }
        d.next = if now - d.next > period * 3.0 { now + period } else { d.next + period };
        d.since_update = if d.last_update < 0.0 { 0.0 } else { now - d.last_update };
        d.last_update = now;
        let delegate = d.delegate;
        objc::retain(m, vc);
        if delegate != NIL && responds_to(m, delegate, "glkViewControllerUpdate:") {
            msg(m, delegate, "glkViewControllerUpdate:", &[vc]);
        } else if responds_to(m, vc, "update") {
            msg(m, vc, "update", &[]);
        }
        let v = controller_view(m, vc);
        if v != NIL && objc::is_kind_of(m, v, "GLKView") {
            let now = m.now_seconds();
            let d = gc(m, vc);
            d.since_draw = if d.last_draw < 0.0 { 0.0 } else { now - d.last_draw };
            d.last_draw = now;
            msg(m, v, "display", &[]);
            gc(m, vc).frames_displayed += 1;
        }
        objc::release(m, vc);
    }
}

pub fn next_time(m: &Machine) -> Option<f64> {
    let mut best: Option<f64> = None;
    if m.fw.uikit.glk_pending.iter().any(|v| window_of(m, *v) != NIL) {
        best = Some(m.now_seconds());
    }
    for vc in &m.fw.uikit.glk_controllers {
        let Some(d) = ext_get::<GlkControllerData>(m, *vc) else { continue };
        let v = controller_view(m, *vc);
        if d.paused || v == NIL || window_of(m, v) == NIL {
            continue;
        }
        let t = if d.first_resume < 0.0 { m.now_seconds() } else { d.next };
        best = Some(best.map_or(t, |b| b.min(t)));
    }
    best
}

fn vc_set_paused(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, bool) = m.args();
    if gc(m, this).paused == p {
        return;
    }
    let delegate = gc(m, this).delegate;
    if delegate != NIL && responds_to(m, delegate, "glkViewController:willPause:") {
        msg(m, delegate, "glkViewController:willPause:", &[this, p as u32]);
    }
    let now = m.now_seconds();
    let d = gc(m, this);
    d.paused = p;
    if !p {
        if d.first_resume < 0.0 {
            d.first_resume = now;
        }
        d.last_resume = now;
        d.next = now;
    }
}

fn vc_paused(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).paused;
    m.ret_bool(r);
}

fn vc_preferred_fps(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).preferred_fps;
    m.ret_i32(r);
}

fn vc_set_preferred_fps(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i32) = m.args();
    gc(m, this).preferred_fps = v;
}

fn vc_fps(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = frames_per_second(gc(m, this).preferred_fps);
    m.ret_i32(r);
}

fn vc_frames_displayed(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).frames_displayed;
    m.ret_i32(r);
}

fn since(m: &mut Machine, t: f64) -> f64 {
    if t < 0.0 {
        0.0
    } else {
        m.now_seconds() - t
    }
}

fn vc_since_first_resume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = gc(m, this).first_resume;
    let r = since(m, t);
    m.ret_f64(r);
}

fn vc_since_last_resume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let t = gc(m, this).last_resume;
    let r = since(m, t);
    m.ret_f64(r);
}

fn vc_since_last_update(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).since_update;
    m.ret_f64(r);
}

fn vc_since_last_draw(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).since_draw;
    m.ret_f64(r);
}

fn vc_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).delegate;
    m.ret_u32(r);
}

fn vc_set_delegate(m: &mut Machine) {
    let (this, _sel, d): (Id, Sel, Id) = m.args();
    gc(m, this).delegate = d;
}

fn vc_pause_on_resign(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).pause_on_resign;
    m.ret_bool(r);
}

fn vc_set_pause_on_resign(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    gc(m, this).pause_on_resign = v;
}

fn vc_resume_on_active(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = gc(m, this).resume_on_active;
    m.ret_bool(r);
}

fn vc_set_resume_on_active(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    gc(m, this).resume_on_active = v;
}

fn vc_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.fw.uikit.glk_controllers.retain(|x| *x != this);
    ext_take::<GlkControllerData>(m, this);
    super_call(m, "UIViewController", this, "dealloc", &[]);
}

fn matrix4_identity(m: &mut Machine) -> appemulon_cpu::GuestPtr {
    let p = m.alloc_static(64);
    for i in 0..4 {
        m.mem_mut().write_f32(p + i * 20, 1.0);
    }
    p
}

pub const DATA: &[(&str, DataFn)] = &[("_GLKMatrix4Identity", matrix4_identity)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GLKView",
        superclass: Some("UIView"),
        class_methods: &[("layerClass", layer_class)],
        instance_methods: &[
            ("initWithFrame:", view_init_frame),
            ("initWithFrame:context:", view_init_frame_context),
            ("initWithCoder:", view_init_coder),
            ("context", view_context),
            ("setContext:", view_set_context),
            ("delegate", view_delegate),
            ("setDelegate:", view_set_delegate),
            ("drawableColorFormat", view_color_format),
            ("setDrawableColorFormat:", view_set_color_format),
            ("drawableDepthFormat", view_depth_format),
            ("setDrawableDepthFormat:", view_set_depth_format),
            ("drawableStencilFormat", view_stencil_format),
            ("setDrawableStencilFormat:", view_set_stencil_format),
            ("drawableMultisample", view_multisample),
            ("setDrawableMultisample:", view_set_multisample),
            ("enableSetNeedsDisplay", view_enable_snd),
            ("setEnableSetNeedsDisplay:", view_set_enable_snd),
            ("drawableWidth", view_drawable_width),
            ("drawableHeight", view_drawable_height),
            ("bindDrawable", view_bind_drawable),
            ("deleteDrawable", view_delete_drawable),
            ("display", view_display),
            ("drawRect:", view_draw_rect),
            ("setNeedsDisplay", view_set_needs_display),
            ("dealloc", view_dealloc),
        ],
    },
    ClassTemplate {
        name: "GLKViewController",
        superclass: Some("UIViewController"),
        class_methods: &[],
        instance_methods: &[
            ("initWithNibName:bundle:", vc_init_nib),
            ("initWithCoder:", vc_init_coder),
            ("loadView", vc_load_view),
            ("delegate", vc_delegate),
            ("setDelegate:", vc_set_delegate),
            ("preferredFramesPerSecond", vc_preferred_fps),
            ("setPreferredFramesPerSecond:", vc_set_preferred_fps),
            ("framesPerSecond", vc_fps),
            ("framesDisplayed", vc_frames_displayed),
            ("isPaused", vc_paused),
            ("paused", vc_paused),
            ("setPaused:", vc_set_paused),
            ("pauseOnWillResignActive", vc_pause_on_resign),
            ("setPauseOnWillResignActive:", vc_set_pause_on_resign),
            ("resumeOnDidBecomeActive", vc_resume_on_active),
            ("setResumeOnDidBecomeActive:", vc_set_resume_on_active),
            ("timeSinceFirstResume", vc_since_first_resume),
            ("timeSinceLastResume", vc_since_last_resume),
            ("timeSinceLastUpdate", vc_since_last_update),
            ("timeSinceLastDraw", vc_since_last_draw),
            ("dealloc", vc_dealloc),
        ],
    },
];

use khronos_egl as egl;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use winit::dpi::PhysicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

const EGL_LIBRARIES: [&str; 2] = ["libEGL.dylib", "liblibEGL_angle.dylib"];
const GLES_LIBRARIES: [&str; 2] = ["libGLESv2.dylib", "liblibGLESv2_angle.dylib"];

type Egl = egl::DynamicInstance<egl::EGL1_4>;

pub struct Gfx {
    pub window: Window,
    egl: Egl,
    gles: libloading::Library,
    display: egl::Display,
    surface: egl::Surface,
    layer: *mut c_void,
    config: egl::Config,
    context: egl::Context,
}

#[link(name = "objc", kind = "dylib")]
extern "C" {
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

unsafe fn set_contents_scale(layer: *mut c_void, scale: f64) {
    let send = std::mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(*mut c_void, *mut c_void, f64)>(objc_msgSend);
    send(layer, sel_registerName(c"setContentsScale:".as_ptr()), scale);
}

unsafe fn view_layer(view: *mut c_void, scale: f64) -> *mut c_void {
    let set_bool = std::mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(*mut c_void, *mut c_void, bool)>(objc_msgSend);
    let get_id = std::mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void>(objc_msgSend);
    set_bool(view, sel_registerName(c"setWantsLayer:".as_ptr()), true);
    let layer = get_id(view, sel_registerName(c"layer".as_ptr()));
    if !layer.is_null() {
        set_contents_scale(layer, scale);
    }
    layer
}

fn library_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn library_path(dir: &Path, names: &[&str]) -> PathBuf {
    names.iter().map(|n| dir.join(n)).find(|p| p.exists()).unwrap_or_else(|| dir.join(names[0]))
}

fn egl_err(what: &str, e: egl::Error) -> String {
    format!("ANGLE {what}: {e}")
}

fn new_context(egl: &Egl, display: egl::Display, config: egl::Config) -> Result<egl::Context, String> {
    let ctx_attrs = [egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE];
    egl.create_context(display, config, None, &ctx_attrs).map_err(|e| format!("OpenGL ES 3.0 context unavailable through ANGLE: {e}"))
}

impl Gfx {
    pub fn create(el: &ActiveEventLoop, attrs: WindowAttributes) -> Result<Gfx, String> {
        let dir = library_dir();
        let missing = |path: &Path, e: String| {
            format!(
                "OpenGL ES 3.0 on macOS is provided by ANGLE: {} could not be loaded ({e}); place ANGLE's libEGL.dylib and libGLESv2.dylib (or vcpkg's liblibEGL_angle.dylib and liblibGLESv2_angle.dylib) next to the appemulon executable",
                path.display()
            )
        };
        let gles_path = library_path(&dir, &GLES_LIBRARIES);
        let egl_path = library_path(&dir, &EGL_LIBRARIES);
        let gles = unsafe { libloading::Library::new(&gles_path) }.map_err(|e| missing(&gles_path, e.to_string()))?;
        let egl = unsafe { Egl::load_required_from_filename(&egl_path) }.map_err(|e| missing(&egl_path, e.to_string()))?;
        let window = el.create_window(attrs).map_err(|e| format!("window creation failed: {e}"))?;
        let view = match window.window_handle().map_err(|e| format!("window handle: {e}"))?.as_raw() {
            RawWindowHandle::AppKit(h) => h.ns_view.as_ptr(),
            other => return Err(format!("unexpected window handle on macOS: {other:?}")),
        };
        let layer = unsafe { view_layer(view, window.scale_factor()) };
        if layer.is_null() {
            return Err("the window's NSView has no CALayer for ANGLE to render into".into());
        }
        let display = unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.ok_or("ANGLE returned no EGL display")?;
        egl.initialize(display).map_err(|e| egl_err("initialize", e))?;
        egl.bind_api(egl::OPENGL_ES_API).map_err(|e| egl_err("bind OpenGL ES", e))?;
        let config_attrs = [
            egl::RED_SIZE, 8,
            egl::GREEN_SIZE, 8,
            egl::BLUE_SIZE, 8,
            egl::ALPHA_SIZE, 8,
            egl::DEPTH_SIZE, 24,
            egl::STENCIL_SIZE, 8,
            egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT,
            egl::SURFACE_TYPE, egl::WINDOW_BIT,
            egl::NONE,
        ];
        let config = egl
            .choose_first_config(display, &config_attrs)
            .map_err(|e| egl_err("choose config", e))?
            .ok_or("ANGLE has no RGBA8 / depth 24 / stencil 8 OpenGL ES 3.0 configuration")?;
        let surface = unsafe { egl.create_window_surface(display, config, layer, None) }.map_err(|e| egl_err("window surface", e))?;
        let context = new_context(&egl, display, config)?;
        egl.make_current(display, Some(surface), Some(surface), Some(context)).map_err(|e| egl_err("make current", e))?;
        let _ = egl.swap_interval(display, 1);
        Ok(Gfx { window, egl, gles, display, surface, layer, config, context })
    }

    pub fn reset_context(&mut self) -> Result<(), String> {
        let fresh = new_context(&self.egl, self.display, self.config)?;
        self.egl.make_current(self.display, Some(self.surface), Some(self.surface), Some(fresh)).map_err(|e| egl_err("make current", e))?;
        let _ = self.egl.destroy_context(self.display, self.context);
        self.context = fresh;
        let _ = self.egl.swap_interval(self.display, 1);
        Ok(())
    }

    pub fn proc_address(&self, name: &CStr) -> *const c_void {
        if let Ok(sym) = unsafe { self.gles.get::<unsafe extern "C" fn()>(name.to_bytes_with_nul()) } {
            return *sym as *const c_void;
        }
        let Ok(s) = name.to_str() else { return std::ptr::null() };
        self.egl.get_proc_address(s).map_or(std::ptr::null(), |f| f as *const c_void)
    }

    pub fn swap(&self) {
        let _ = self.egl.swap_buffers(self.display, self.surface);
    }

    pub fn set_vsync(&self, on: bool) {
        let _ = self.egl.swap_interval(self.display, on as i32);
    }

    pub fn resize(&self, _size: PhysicalSize<u32>) {
        unsafe { set_contents_scale(self.layer, self.window.scale_factor()) };
    }
}

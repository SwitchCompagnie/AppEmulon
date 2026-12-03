use glutin::config::{ConfigTemplateBuilder, GlConfig};
use glutin::context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::prelude::{GlSurface, NotCurrentGlContext};
use glutin::surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::{ApiPreference, DisplayBuilder};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{c_void, CStr};
use std::num::NonZeroU32;
use winit::dpi::PhysicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

pub struct Gfx {
    pub window: Window,
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    config: glutin::config::Config,
}

const PREFERENCE: ApiPreference = if cfg!(windows) { ApiPreference::FallbackEgl } else { ApiPreference::PreferEgl };

fn new_context(config: &glutin::config::Config, handle: RawWindowHandle) -> Result<glutin::context::NotCurrentContext, String> {
    let ctx_attrs = ContextAttributesBuilder::new()
        .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
        .build(Some(handle));
    unsafe { config.display().create_context(config, &ctx_attrs) }.map_err(|e| format!("OpenGL ES 3.0 context unavailable on this GPU driver: {e}"))
}

impl Gfx {
    pub fn create(el: &ActiveEventLoop, attrs: WindowAttributes) -> Result<Gfx, String> {
        let template = ConfigTemplateBuilder::new().with_alpha_size(8).with_depth_size(24).with_stencil_size(8);
        let (window, config) = DisplayBuilder::new()
            .with_preference(PREFERENCE)
            .with_window_attributes(Some(attrs))
            .build(el, template, |configs| {
                configs
                    .reduce(|a, b| if b.num_samples() < a.num_samples() { b } else { a })
                    .expect("no OpenGL configuration available")
            })
            .map_err(|e| format!("display: {e}"))?;
        let window = window.ok_or("window creation failed")?;
        let handle = window
            .window_handle()
            .map_err(|e| format!("window handle: {e}"))?
            .as_raw();
        let display = config.display();
        let not_current = new_context(&config, handle)?;
        let size = window.inner_size();
        let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
            handle,
            NonZeroU32::new(size.width.max(1)).expect("width"),
            NonZeroU32::new(size.height.max(1)).expect("height"),
        );
        let surface = unsafe { display.create_window_surface(&config, &surf_attrs) }
            .map_err(|e| format!("surface: {e}"))?;
        let context = not_current
            .make_current(&surface)
            .map_err(|e| format!("make current: {e}"))?;
        let interval = match handle {
            RawWindowHandle::Wayland(_) => SwapInterval::DontWait,
            _ => SwapInterval::Wait(NonZeroU32::new(1).expect("one")),
        };
        let _ = surface.set_swap_interval(&context, interval);
        Ok(Gfx {
            window,
            surface,
            context,
            config,
        })
    }

    pub fn reset_context(&mut self) -> Result<(), String> {
        let handle = self
            .window
            .window_handle()
            .map_err(|e| format!("window handle: {e}"))?
            .as_raw();
        let fresh = new_context(&self.config, handle)?
            .make_current(&self.surface)
            .map_err(|e| format!("make current: {e}"))?;
        let interval = match handle {
            RawWindowHandle::Wayland(_) => SwapInterval::DontWait,
            _ => SwapInterval::Wait(NonZeroU32::new(1).expect("one")),
        };
        let _ = self.surface.set_swap_interval(&fresh, interval);
        self.context = fresh;
        Ok(())
    }

    pub fn proc_address(&self, name: &CStr) -> *const c_void {
        self.context.display().get_proc_address(name)
    }

    pub fn swap(&self) {
        let _ = self.surface.swap_buffers(&self.context);
    }

    pub fn set_vsync(&self, on: bool) {
        let interval = if on { SwapInterval::Wait(NonZeroU32::new(1).expect("one")) } else { SwapInterval::DontWait };
        let _ = self.surface.set_swap_interval(&self.context, interval);
    }

    pub fn resize(&self, size: PhysicalSize<u32>) {
        self.surface.resize(&self.context, NonZeroU32::new(size.width.max(1)).expect("width"), NonZeroU32::new(size.height.max(1)).expect("height"));
    }
}

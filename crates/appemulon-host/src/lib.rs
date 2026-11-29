pub mod gl {
    #![allow(clippy::all, non_upper_case_globals, non_camel_case_types, non_snake_case, unused, unsafe_op_in_unsafe_fn)]
    include!(concat!(env!("OUT_DIR"), "/gles_bindings.rs"));
}

use glutin::config::{ConfigTemplateBuilder, GlConfig};
use glutin::context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::prelude::{GlSurface, NotCurrentGlContext};
use glutin::surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::DisplayBuilder;
use raw_window_handle::HasWindowHandle;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::time::Duration;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{Icon, Window, WindowAttributes, WindowId};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TouchPhase {
    Began,
    Moved,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HostKey {
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    Left,
    Right,
    Home,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    Touch { phase: TouchPhase, x: f32, y: f32 },
    Text(String),
    Key(HostKey),
    RotateDevice,
    Quit,
}

struct Gfx {
    window: Window,
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
}

struct App {
    title: String,
    width: u32,
    height: u32,
    gfx: Option<Gfx>,
    error: Option<String>,
    events: Vec<HostEvent>,
    cursor: PhysicalPosition<f64>,
    pressed: bool,
    focused: bool,
}

impl App {
    fn create(&mut self, el: &ActiveEventLoop) -> Result<Gfx, String> {
        let attrs = WindowAttributes::default()
            .with_title(self.title.clone())
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(self.width, self.height));
        let template = ConfigTemplateBuilder::new().with_alpha_size(8).with_depth_size(24).with_stencil_size(8);
        let (window, config) = DisplayBuilder::new()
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
        let ctx_attrs = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
            .build(Some(handle));
        let not_current = unsafe { display.create_context(&config, &ctx_attrs) }
            .map_err(|e| format!("OpenGL ES 3.0 context unavailable on this GPU driver: {e}"))?;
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
        let _ = surface.set_swap_interval(&context, SwapInterval::Wait(NonZeroU32::new(1).expect("one")));
        Ok(Gfx {
            window,
            surface,
            context,
        })
    }

    fn touch(&mut self, phase: TouchPhase) {
        let (w, h) = (self.width as f64, self.height as f64);
        let x = self.cursor.x.clamp(0.0, w - 1.0);
        let y = self.cursor.y.clamp(0.0, h - 1.0);
        self.events.push(HostEvent::Touch {
            phase,
            x: (x / w) as f32,
            y: (y / h) as f32,
        });
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_none() && self.error.is_none() {
            match self.create(el) {
                Ok(g) => self.gfx = Some(g),
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.events.push(HostEvent::Quit),
            WindowEvent::Focused(f) => self.focused = f,
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                if self.pressed {
                    self.touch(TouchPhase::Moved);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed if !self.pressed => {
                    self.pressed = true;
                    self.touch(TouchPhase::Began);
                }
                ElementState::Released if self.pressed => {
                    self.pressed = false;
                    self.touch(TouchPhase::Ended);
                }
                _ => {}
            },
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::F2) => {
                self.events.push(HostEvent::RotateDevice);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                use winit::keyboard::{Key, NamedKey};
                let key = match &event.logical_key {
                    Key::Named(NamedKey::Backspace) => Some(HostKey::Backspace),
                    Key::Named(NamedKey::Delete) => Some(HostKey::Delete),
                    Key::Named(NamedKey::Enter) => Some(HostKey::Enter),
                    Key::Named(NamedKey::Escape) => Some(HostKey::Escape),
                    Key::Named(NamedKey::Tab) => Some(HostKey::Tab),
                    Key::Named(NamedKey::ArrowLeft) => Some(HostKey::Left),
                    Key::Named(NamedKey::ArrowRight) => Some(HostKey::Right),
                    Key::Named(NamedKey::Home) => Some(HostKey::Home),
                    Key::Named(NamedKey::End) => Some(HostKey::End),
                    _ => None,
                };
                match key {
                    Some(k) => self.events.push(HostEvent::Key(k)),
                    None => {
                        if let Some(t) = event.text.as_ref().filter(|t| t.chars().all(|c| !c.is_control())) {
                            self.events.push(HostEvent::Text(t.to_string()));
                        }
                    }
                }
            }
            WindowEvent::CursorLeft { .. } if self.pressed => {
                self.pressed = false;
                self.touch(TouchPhase::Ended);
            }
            _ => {}
        }
    }
}

pub struct Host {
    event_loop: EventLoop<()>,
    app: App,
    pub gl: gl::Gles2,
}

impl Host {
    pub fn new(title: &str, width: u32, height: u32) -> Result<Self, String> {
        let mut event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
        let mut app = App {
            title: title.to_string(),
            width,
            height,
            gfx: None,
            error: None,
            events: Vec::new(),
            cursor: PhysicalPosition::new(0.0, 0.0),
            pressed: false,
            focused: true,
        };
        for _ in 0..200 {
            if app.gfx.is_some() || app.error.is_some() {
                break;
            }
            if let PumpStatus::Exit(_) = event_loop.pump_app_events(Some(Duration::from_millis(5)), &mut app) {
                break;
            }
        }
        if let Some(e) = app.error.take() {
            return Err(e);
        }
        let gfx = app.gfx.as_ref().ok_or("window did not open")?;
        let display = gfx.context.display();
        let gl = gl::Gles2::load_with(|name| {
            let c = CString::new(name).expect("gl symbol name");
            display.get_proc_address(c.as_c_str()).cast()
        });
        Ok(Host { event_loop, app, gl })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.app.width, self.app.height)
    }

    pub fn set_size(&mut self, width: u32, height: u32) {
        if (width, height) == (self.app.width, self.app.height) {
            return;
        }
        self.app.width = width;
        self.app.height = height;
        if let Some(g) = &self.app.gfx {
            let _ = g.window.request_inner_size(PhysicalSize::new(width, height));
            g.surface.resize(&g.context, NonZeroU32::new(width.max(1)).expect("width"), NonZeroU32::new(height.max(1)).expect("height"));
        }
    }

    pub fn pump(&mut self) -> Vec<HostEvent> {
        if let PumpStatus::Exit(_) = self.event_loop.pump_app_events(Some(Duration::ZERO), &mut self.app) {
            self.app.events.push(HostEvent::Quit);
        }
        std::mem::take(&mut self.app.events)
    }

    pub fn swap(&mut self) {
        if let Some(g) = &self.app.gfx {
            let _ = g.surface.swap_buffers(&g.context);
            g.window.request_redraw();
        }
    }

    pub fn is_focused(&self) -> bool {
        self.app.focused
    }

    pub fn set_icon(&self, rgba: Vec<u8>, width: u32, height: u32) -> Result<(), String> {
        let icon = Icon::from_rgba(rgba, width, height).map_err(|e| e.to_string())?;
        if let Some(g) = &self.app.gfx {
            g.window.set_window_icon(Some(icon));
        }
        Ok(())
    }

    pub fn set_title(&self, title: &str) {
        if let Some(g) = &self.app.gfx {
            g.window.set_title(title);
        }
    }
}

pub fn system_notification(app_name: &str, title: &str, body: &str, icon: Option<&std::path::Path>) {
    let app_name = app_name.to_string();
    let title = title.to_string();
    let body = body.to_string();
    let icon = icon.map(|p| {
        let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let s = abs.to_string_lossy().into_owned();
        if cfg!(windows) {
            s.replace('/', "\\")
        } else {
            s
        }
    });
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname(&app_name).summary(&title).body(&body);
        if let Some(path) = &icon {
            n.icon(path).image_path(path);
        }
        let _ = n.show();
    });
}

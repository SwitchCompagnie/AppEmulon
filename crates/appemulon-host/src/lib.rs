pub mod gl {
    #![allow(clippy::all, non_upper_case_globals, non_camel_case_types, non_snake_case, unused, unsafe_op_in_unsafe_fn)]
    include!(concat!(env!("OUT_DIR"), "/gles_bindings.rs"));
}

pub mod controls;
mod overlay;
mod pad;

pub use controls::{parse_pad_script, PadAxis, PadButton, PadInput};

#[cfg(not(target_os = "macos"))]
#[path = "context_glutin.rs"]
mod context;
#[cfg(target_os = "macos")]
#[path = "context_angle.rs"]
mod context;

use context::Gfx;
use std::ffi::CString;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{Icon, WindowAttributes, WindowId};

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StateRequest {
    Save(u32),
    Load(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    Touch { phase: TouchPhase, x: f32, y: f32 },
    Finger { id: u32, phase: TouchPhase, x: f32, y: f32 },
    Lean { x: f32, y: f32 },
    Text(String),
    Key(HostKey),
    Tilt(f32),
    RotateDevice,
    Quit,
}

const SIDEBAR: u32 = 56;
const ICON: u32 = 40;
const ICON_TOP: u32 = 14;
const SIDEBAR_BG: [u8; 3] = [16, 16, 26];

fn icon_hit(x: f64, y: f64) -> bool {
    let x0 = ((SIDEBAR - ICON) / 2) as f64;
    x >= x0 && x < x0 + ICON as f64 && y >= ICON_TOP as f64 && y < (ICON_TOP + ICON) as f64
}

fn rotate_icon(size: u32) -> Vec<u8> {
    let s = size as f32;
    let c = s / 2.0;
    let r = s * 0.34;
    let t = s * 0.08;
    let end = 230f32.to_radians();
    let p = (c + r * end.cos(), c + r * end.sin());
    let tangent = (-end.sin(), end.cos());
    let radial = (end.cos(), end.sin());
    let half = r * 0.42;
    let tri = [
        (p.0 + radial.0 * half, p.1 + radial.1 * half),
        (p.0 - radial.0 * half, p.1 - radial.1 * half),
        (p.0 + tangent.0 * r * 0.55, p.1 + tangent.1 * r * 0.55),
    ];
    let side = |a: (f32, f32), b: (f32, f32), q: (f32, f32)| (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0);
    let in_tri = |q: (f32, f32)| {
        let (d1, d2, d3) = (side(tri[0], tri[1], q), side(tri[1], tri[2], q), side(tri[2], tri[0], q));
        !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
    };
    let (pw, ph, pt) = (s * 0.13, s * 0.19, s * 0.055);
    let covered = |x: f32, y: f32| {
        let (dx, dy) = (x - c, y - c);
        let d = (dx * dx + dy * dy).sqrt();
        let a = dy.atan2(dx).to_degrees();
        let on_arc = (d - r).abs() <= t / 2.0 && !(-130.0..-50.0).contains(&a);
        let in_phone = dx.abs() <= pw && dy.abs() <= ph && !(dx.abs() <= pw - pt && dy.abs() <= ph - pt);
        on_arc || in_tri((x, y)) || in_phone
    };
    let mut out = vec![0u8; (size * size * 4) as usize];
    for py in 0..size {
        for px in 0..size {
            let mut n = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    if covered(px as f32 + (sx as f32 + 0.5) / 4.0, py as f32 + (sy as f32 + 0.5) / 4.0) {
                        n += 1;
                    }
                }
            }
            let a = n * 255 / 16;
            let o = ((py * size + px) * 4) as usize;
            for k in 0..3 {
                out[o + k] = ((255 * a + SIDEBAR_BG[k] as u32 * (255 - a)) / 255) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}

#[derive(Default)]
struct Chrome {
    game_fbo: u32,
    game_tex: u32,
    game_size: (u32, u32),
    icon_fbo: u32,
    icon_tex: u32,
    filter: Option<Filter>,
    filter_tried: bool,
}

struct Filter {
    program: u32,
    vao: u32,
    ratio: i32,
    origin: i32,
}

const FILTER_VS: &str = "#version 300 es
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

const FILTER_FS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D u_tex;
uniform vec2 u_ratio;
uniform vec2 u_origin;
out vec4 o_color;
void main() {
    vec2 p = gl_FragCoord.xy - u_origin;
    vec2 lo = (p - 0.5) * u_ratio;
    vec2 hi = (p + 0.5) * u_ratio;
    ivec2 size = textureSize(u_tex, 0);
    ivec2 a = ivec2(floor(lo));
    ivec2 b = ivec2(ceil(hi)) - 1;
    vec3 sum = vec3(0.0);
    float total = 0.0;
    for (int y = a.y; y <= b.y; y++) {
        float wy = min(hi.y, float(y + 1)) - max(lo.y, float(y));
        for (int x = a.x; x <= b.x; x++) {
            float wx = min(hi.x, float(x + 1)) - max(lo.x, float(x));
            sum += texelFetch(u_tex, clamp(ivec2(x, y), ivec2(0), size - 1), 0).rgb * (wx * wy);
            total += wx * wy;
        }
    }
    o_color = vec4(sum / max(total, 1e-6), 1.0);
}
";

unsafe fn compile_filter(g: &gl::Gles2) -> Option<Filter> {
    let program = g.CreateProgram();
    for (kind, src) in [(gl::VERTEX_SHADER, FILTER_VS), (gl::FRAGMENT_SHADER, FILTER_FS)] {
        let sh = g.CreateShader(kind);
        let ptr = src.as_ptr() as *const gl::types::GLchar;
        let len = src.len() as i32;
        g.ShaderSource(sh, 1, &ptr, &len);
        g.CompileShader(sh);
        g.AttachShader(program, sh);
        g.DeleteShader(sh);
    }
    g.LinkProgram(program);
    let mut linked = 0;
    g.GetProgramiv(program, gl::LINK_STATUS, &mut linked);
    if linked == 0 {
        g.DeleteProgram(program);
        return None;
    }
    let mut vao = 0;
    g.GenVertexArrays(1, &mut vao);
    let ratio = g.GetUniformLocation(program, c"u_ratio".as_ptr());
    let origin = g.GetUniformLocation(program, c"u_origin".as_ptr());
    let tex = g.GetUniformLocation(program, c"u_tex".as_ptr());
    let mut prev = 0i32;
    g.GetIntegerv(gl::CURRENT_PROGRAM, &mut prev);
    g.UseProgram(program);
    g.Uniform1i(tex, 0);
    g.UseProgram(prev as u32);
    Some(Filter { program, vao, ratio, origin })
}

const FILTER_CAPS: [u32; 8] = [gl::BLEND, gl::DEPTH_TEST, gl::STENCIL_TEST, gl::CULL_FACE, gl::SCISSOR_TEST, gl::RASTERIZER_DISCARD, gl::SAMPLE_ALPHA_TO_COVERAGE, gl::SAMPLE_COVERAGE];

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
    tilt_left: bool,
    tilt_right: bool,
    monitor: Option<PhysicalSize<u32>>,
    redraw: bool,
    controls: controls::Controls,
    render_scale: u32,
    shift: bool,
    state_requests: Vec<StateRequest>,
}

const SCREEN_MARGIN_W: u32 = 40;
const SCREEN_MARGIN_H: u32 = 110;

impl App {
    fn scale(&self) -> f64 {
        let Some(m) = self.monitor else { return 1.0 };
        let avail_w = m.width.saturating_sub(SCREEN_MARGIN_W + SIDEBAR).max(100) as f64;
        let avail_h = m.height.saturating_sub(SCREEN_MARGIN_H).max(100) as f64;
        (avail_w / self.width.max(1) as f64).min(avail_h / self.height.max(1) as f64).min(self.render_scale.max(1) as f64)
    }

    fn game_area(&self) -> (u32, u32) {
        let k = self.scale();
        (((self.width as f64 * k).round() as u32).max(1), ((self.height as f64 * k).round() as u32).max(1))
    }

    fn window_size(&self) -> PhysicalSize<u32> {
        let (w, h) = self.game_area();
        PhysicalSize::new(w + SIDEBAR, h)
    }

    fn create(&mut self, el: &ActiveEventLoop) -> Result<Gfx, String> {
        self.monitor = el.primary_monitor().map(|m| m.size()).filter(|s| s.width > 0 && s.height > 0);
        let attrs = WindowAttributes::default()
            .with_title(self.title.clone())
            .with_resizable(false)
            .with_inner_size(self.window_size());
        Gfx::create(el, attrs)
    }

    fn normalized_cursor(&self) -> (f32, f32) {
        let (aw, ah) = self.game_area();
        let (w, h) = (aw as f64, ah as f64);
        let x = (self.cursor.x - SIDEBAR as f64).clamp(0.0, w - 1.0);
        let y = self.cursor.y.clamp(0.0, h - 1.0);
        ((x / w) as f32, (y / h) as f32)
    }

    fn touch(&mut self, phase: TouchPhase) {
        let (x, y) = self.normalized_cursor();
        self.events.push(HostEvent::Touch { phase, x, y });
    }

    fn mapping_event(&mut self, event: &WindowEvent) -> bool {
        use winit::keyboard::{Key, NamedKey};
        match event {
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat && event.logical_key == Key::Named(NamedKey::F3) => {
                if self.pressed {
                    self.pressed = false;
                    self.touch(TouchPhase::Ended);
                }
                self.controls.toggle_mapping(&mut self.events);
            }
            _ if !self.controls.is_mapping() => return false,
            WindowEvent::KeyboardInput { event, .. } if event.logical_key == Key::Named(NamedKey::Escape) => {
                if event.state == ElementState::Pressed && !event.repeat {
                    self.controls.mapping_escape(&mut self.events);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if self.cursor.x >= SIDEBAR as f64 => {
                let (x, y) = self.normalized_cursor();
                self.controls.mapping_click(x, y);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => self.controls.mapping_remove(),
            WindowEvent::MouseInput { button: MouseButton::Left | MouseButton::Right, .. } if self.cursor.x >= SIDEBAR as f64 => {}
            _ => return false,
        }
        self.redraw = true;
        true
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
        if self.mapping_event(&event) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.events.push(HostEvent::Quit),
            WindowEvent::RedrawRequested | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(false) => self.redraw = true,
            WindowEvent::Focused(f) => self.focused = f,
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                if self.pressed {
                    self.touch(TouchPhase::Moved);
                    self.redraw = true;
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed if self.cursor.x < SIDEBAR as f64 => {
                    if icon_hit(self.cursor.x, self.cursor.y) {
                        self.events.push(HostEvent::RotateDevice);
                    }
                }
                ElementState::Pressed if !self.pressed => {
                    self.pressed = true;
                    self.touch(TouchPhase::Began);
                    self.redraw = true;
                }
                ElementState::Released if self.pressed => {
                    self.pressed = false;
                    self.touch(TouchPhase::Ended);
                    self.redraw = true;
                }
                _ => {}
            },
            WindowEvent::ModifiersChanged(m) => self.shift = m.state().shift_key(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat && state_key(&event.logical_key, self.shift).is_some() => {
                if let Some(r) = state_key(&event.logical_key, self.shift) {
                    self.state_requests.push(r);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::F2) => {
                self.events.push(HostEvent::RotateDevice);
            }
            WindowEvent::KeyboardInput { event, .. }
                if !event.repeat && matches!(event.logical_key, winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowLeft | winit::keyboard::NamedKey::ArrowRight)) =>
            {
                let down = event.state == ElementState::Pressed;
                let left = event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowLeft);
                if left {
                    self.tilt_left = down;
                } else {
                    self.tilt_right = down;
                }
                self.events.push(HostEvent::Tilt(self.tilt_right as i32 as f32 - self.tilt_left as i32 as f32));
                if down {
                    self.events.push(HostEvent::Key(if left { HostKey::Left } else { HostKey::Right }));
                }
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
                self.redraw = true;
            }
            _ => {}
        }
    }
}

fn state_key(key: &winit::keyboard::Key, shift: bool) -> Option<StateRequest> {
    use winit::keyboard::{Key, NamedKey};
    let Key::Named(k) = key else { return None };
    match (k, shift) {
        (NamedKey::F5, _) => Some(StateRequest::Save(1)),
        (NamedKey::F6, true) => Some(StateRequest::Save(2)),
        (NamedKey::F7, true) => Some(StateRequest::Save(3)),
        (NamedKey::F8, true) => Some(StateRequest::Save(4)),
        (NamedKey::F9, _) => Some(StateRequest::Load(1)),
        (NamedKey::F10, true) => Some(StateRequest::Load(2)),
        (NamedKey::F11, true) => Some(StateRequest::Load(3)),
        (NamedKey::F12, true) => Some(StateRequest::Load(4)),
        _ => None,
    }
}

const NOTICE_TIME: f64 = 3.0;

pub struct Host {
    event_loop: EventLoop<()>,
    app: App,
    pub gl: gl::Gles2,
    chrome: Chrome,
    last_pump: Instant,
    last_swap: Instant,
    quit_since: Option<Instant>,
    splash: Option<(u32, u32, Vec<u8>)>,
    pads: pad::Pads,
    overlay: overlay::Overlay,
    start: Instant,
    notice: Option<(String, f64)>,
    touch_points: Vec<(f32, f32)>,
}

const KEEP_ALIVE_PERIOD: Duration = Duration::from_millis(25);
const STALE_FRAME: Duration = Duration::from_millis(200);
const QUIT_GRACE: Duration = Duration::from_millis(1500);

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
            tilt_left: false,
            tilt_right: false,
            monitor: None,
            redraw: false,
            controls: controls::Controls::default(),
            render_scale: 1,
            shift: false,
            state_requests: Vec::new(),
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
        let gl = gl::Gles2::load_with(|name| {
            let c = CString::new(name).expect("gl symbol name");
            gfx.proc_address(c.as_c_str())
        });
        let now = Instant::now();
        let black: Vec<u8> = [0u8, 0, 0, 255].repeat((width * height) as usize);
        let mut host = Host { event_loop, app, gl, chrome: Chrome::default(), last_pump: now, last_swap: now, quit_since: None, splash: None, pads: pad::Pads::new(), overlay: overlay::Overlay::new(), start: now, notice: None, touch_points: Vec::new() };
        host.show_image(&black);
        Ok(host)
    }

    pub fn keep_alive_period() -> Duration {
        KEEP_ALIVE_PERIOD
    }

    pub fn take_state_request(&mut self) -> Option<StateRequest> {
        if self.app.state_requests.is_empty() {
            None
        } else {
            Some(self.app.state_requests.remove(0))
        }
    }

    pub fn set_touch_points(&mut self, points: Vec<(f32, f32)>) {
        if points != self.touch_points {
            self.touch_points = points;
            self.app.redraw = true;
        }
    }

    pub fn notify(&mut self, text: &str) {
        let now = self.start.elapsed().as_secs_f64();
        self.notice = Some((text.to_string(), now + NOTICE_TIME));
        self.app.redraw = true;
        self.last_swap = Instant::now() - STALE_FRAME;
    }

    pub fn proc_address(&self, name: &std::ffi::CStr) -> *const std::ffi::c_void {
        match &self.app.gfx {
            Some(g) => g.proc_address(name),
            None => std::ptr::null(),
        }
    }

    pub fn reset_gl(&mut self) -> Result<(), String> {
        let gfx = self.app.gfx.as_mut().ok_or("the window has no OpenGL context")?;
        gfx.reset_context()?;
        let gfx = self.app.gfx.as_ref().ok_or("the window has no OpenGL context")?;
        self.gl = gl::Gles2::load_with(|name| {
            let c = CString::new(name).expect("gl symbol name");
            gfx.proc_address(c.as_c_str())
        });
        self.chrome = Chrome::default();
        self.overlay = overlay::Overlay::new();
        Ok(())
    }

    pub fn show_image(&mut self, rgba: &[u8]) {
        let (w, h) = (self.app.width, self.app.height);
        let row = w as usize * 4;
        if w == 0 || h == 0 || rgba.len() < row * h as usize {
            return;
        }
        let mut flipped = Vec::with_capacity(row * h as usize);
        for r in (0..h as usize).rev() {
            flipped.extend_from_slice(&rgba[r * row..(r + 1) * row]);
        }
        self.splash = Some((w, h, flipped));
        self.present_splash();
    }

    pub fn showing_splash(&self) -> bool {
        self.splash.is_some()
    }

    fn present_splash(&mut self) {
        let (w, h) = (self.app.width, self.app.height);
        let Some((sw, sh, px)) = self.splash.as_ref() else {
            return;
        };
        if (*sw, *sh) != (w, h) {
            return;
        }
        let g = &self.gl;
        let (mut tex, mut fbo) = (0u32, 0u32);
        unsafe {
            let (mut bound, mut draw, mut align) = (0i32, 0i32, 4i32);
            g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
            g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
            g.GetIntegerv(gl::UNPACK_ALIGNMENT, &mut align);
            g.GenTextures(1, &mut tex);
            g.BindTexture(gl::TEXTURE_2D, tex);
            g.PixelStorei(gl::UNPACK_ALIGNMENT, 4);
            g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, px.as_ptr().cast());
            g.PixelStorei(gl::UNPACK_ALIGNMENT, align);
            g.GenFramebuffers(1, &mut fbo);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fbo);
            g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tex, 0);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
            g.BindTexture(gl::TEXTURE_2D, bound as u32);
        }
        let own_icon = self.chrome.icon_fbo == 0;
        let (icon_tex, icon_fbo) = if own_icon { self.make_icon() } else { (self.chrome.icon_tex, self.chrome.icon_fbo) };
        self.blit_window(fbo, 0, (w, h), icon_fbo);
        let g = &self.gl;
        unsafe {
            g.DeleteFramebuffers(1, &fbo);
            g.DeleteTextures(1, &tex);
            if own_icon {
                g.DeleteFramebuffers(1, &icon_fbo);
                g.DeleteTextures(1, &icon_tex);
            }
        }
        if let Some(g) = &self.app.gfx {
            g.swap();
        }
    }

    pub fn keep_alive(&mut self) -> bool {
        let now = Instant::now();
        if now.duration_since(self.last_pump) < KEEP_ALIVE_PERIOD {
            return false;
        }
        self.last_pump = now;
        if let PumpStatus::Exit(_) = self.event_loop.pump_app_events(Some(Duration::ZERO), &mut self.app) {
            self.app.events.push(HostEvent::Quit);
        }
        self.poll_pads();
        if self.app.events.contains(&HostEvent::Quit) {
            let since = *self.quit_since.get_or_insert(now);
            if now.duration_since(since) >= QUIT_GRACE {
                return true;
            }
        }
        if self.app.redraw && now.duration_since(self.last_swap) >= STALE_FRAME {
            self.app.redraw = false;
            if self.chrome.game_fbo == 0 {
                self.present_splash();
            } else {
                self.draw_chrome();
                if let Some(g) = &self.app.gfx {
                    g.swap();
                }
            }
        }
        false
    }


    pub fn set_render_scale(&mut self, scale: u32) {
        if scale.max(1) == self.app.render_scale {
            return;
        }
        self.app.render_scale = scale.max(1);
        self.resize_window();
    }

    pub fn framebuffer_size(&self) -> (u32, u32) {
        (self.app.width * self.app.render_scale, self.app.height * self.app.render_scale)
    }

    pub fn game_framebuffer(&mut self) -> u32 {
        let (w, h) = self.framebuffer_size();
        let g = &self.gl;
        let c = &mut self.chrome;
        if c.game_size != (w, h) && w > 0 && h > 0 {
            unsafe {
                let (mut draw, mut tex) = (0i32, 0i32);
                g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
                g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut tex);
                if c.game_tex == 0 {
                    g.GenTextures(1, &mut c.game_tex);
                    g.GenFramebuffers(1, &mut c.game_fbo);
                }
                g.BindTexture(gl::TEXTURE_2D, c.game_tex);
                g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, std::ptr::null());
                g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
                g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, c.game_fbo);
                g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, c.game_tex, 0);
                g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
                g.BindTexture(gl::TEXTURE_2D, tex as u32);
            }
            c.game_size = (w, h);
        }
        c.game_fbo
    }


    fn make_icon(&self) -> (u32, u32) {
        let g = &self.gl;
        let icon = ICON as i32;
        let px = rotate_icon(ICON);
        let (mut tex, mut fbo) = (0u32, 0u32);
        unsafe {
            let (mut bound, mut draw, mut align) = (0i32, 0i32, 4i32);
            g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
            g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
            g.GetIntegerv(gl::UNPACK_ALIGNMENT, &mut align);
            g.GenTextures(1, &mut tex);
            g.BindTexture(gl::TEXTURE_2D, tex);
            g.PixelStorei(gl::UNPACK_ALIGNMENT, 1);
            g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, icon, icon, 0, gl::RGBA, gl::UNSIGNED_BYTE, px.as_ptr().cast());
            g.PixelStorei(gl::UNPACK_ALIGNMENT, align);
            g.GenFramebuffers(1, &mut fbo);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fbo);
            g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tex, 0);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
            g.BindTexture(gl::TEXTURE_2D, bound as u32);
        }
        (tex, fbo)
    }

    fn draw_chrome(&mut self) {
        if self.app.width == 0 || self.app.height == 0 {
            return;
        }
        let game = self.game_framebuffer();
        if self.chrome.icon_fbo == 0 {
            (self.chrome.icon_tex, self.chrome.icon_fbo) = self.make_icon();
        }
        if !self.chrome.filter_tried {
            self.chrome.filter_tried = true;
            self.chrome.filter = unsafe { compile_filter(&self.gl) };
        }
        let (tex, size, icon) = (self.chrome.game_tex, self.framebuffer_size(), self.chrome.icon_fbo);
        self.blit_window(game, tex, size, icon);
        let (aw, ah) = self.app.game_area();
        self.app.controls.set_aspect(aw as f32 / ah as f32);
        let now = self.start.elapsed().as_secs_f64();
        let mut items = self.app.controls.overlay(now);
        if let Some((text, until)) = self.notice.as_ref() {
            if now <= *until {
                items.push(controls::OverlayItem::Banner(text.clone()));
            } else {
                self.notice = None;
            }
        }
        self.overlay.draw(&self.gl, &items, SIDEBAR as i32, (aw as i32, ah as i32));
        let mut points = self.touch_points.clone();
        if self.app.pressed && !self.app.controls.is_mapping() {
            points.push(self.app.normalized_cursor());
        }
        overlay::dots(&self.gl, &points, SIDEBAR as i32, (aw as i32, ah as i32));
    }

    fn poll_pads(&mut self) {
        let mut inputs = Vec::new();
        self.pads.poll(&mut inputs);
        let now = self.start.elapsed().as_secs_f64();
        for input in inputs {
            self.app.controls.input(input, now, &mut self.app.events);
        }
        self.app.controls.tick(now, &mut self.app.events);
    }

    pub fn inject_pad(&mut self, input: PadInput) {
        let now = self.start.elapsed().as_secs_f64();
        self.app.controls.input(input, now, &mut self.app.events);
    }

    pub fn set_controls_file(&mut self, path: &std::path::Path) {
        self.app.controls.load(path);
    }

    fn filter_game(&self, tex: u32, src: (i32, i32), dst: (i32, i32, i32, i32)) {
        let Some(f) = self.chrome.filter.as_ref() else {
            return;
        };
        let g = &self.gl;
        unsafe {
            let (mut program, mut vao, mut active, mut bound) = (0i32, 0i32, 0i32, 0i32);
            let mut viewport = [0i32; 4];
            g.GetIntegerv(gl::CURRENT_PROGRAM, &mut program);
            g.GetIntegerv(gl::VERTEX_ARRAY_BINDING, &mut vao);
            g.GetIntegerv(gl::ACTIVE_TEXTURE, &mut active);
            g.GetIntegerv(gl::VIEWPORT, viewport.as_mut_ptr());
            g.ActiveTexture(gl::TEXTURE0);
            g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
            let caps: Vec<bool> = FILTER_CAPS.iter().map(|c| g.IsEnabled(*c) != 0).collect();
            for c in FILTER_CAPS {
                g.Disable(c);
            }
            g.UseProgram(f.program);
            g.BindVertexArray(f.vao);
            g.BindTexture(gl::TEXTURE_2D, tex);
            g.Viewport(dst.0, dst.1, dst.2, dst.3);
            g.Uniform2f(f.ratio, src.0 as f32 / dst.2.max(1) as f32, src.1 as f32 / dst.3.max(1) as f32);
            g.Uniform2f(f.origin, dst.0 as f32, dst.1 as f32);
            g.DrawArrays(gl::TRIANGLES, 0, 3);
            for (c, on) in FILTER_CAPS.iter().zip(caps) {
                if on {
                    g.Enable(*c);
                }
            }
            g.BindTexture(gl::TEXTURE_2D, bound as u32);
            g.ActiveTexture(active as u32);
            g.BindVertexArray(vao as u32);
            g.UseProgram(program as u32);
            g.Viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        }
    }

    fn blit_window(&self, game: u32, game_tex: u32, src: (u32, u32), icon_fbo: u32) {
        let (w, h) = (src.0 as i32, src.1 as i32);
        if w <= 0 || h <= 0 {
            return;
        }
        let (aw, ah) = self.app.game_area();
        let (aw, ah) = (aw as i32, ah as i32);
        let s = SIDEBAR as i32;
        let icon = ICON as i32;
        let g = &self.gl;
        unsafe {
            let (mut read, mut draw) = (0i32, 0i32);
            g.GetIntegerv(gl::READ_FRAMEBUFFER_BINDING, &mut read);
            g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
            let scissor_on = g.IsEnabled(gl::SCISSOR_TEST) != 0;
            let mut scissor = [0i32; 4];
            g.GetIntegerv(gl::SCISSOR_BOX, scissor.as_mut_ptr());
            let mut clear = [0f32; 4];
            g.GetFloatv(gl::COLOR_CLEAR_VALUE, clear.as_mut_ptr());
            let mut mask = [0u8; 4];
            g.GetBooleanv(gl::COLOR_WRITEMASK, mask.as_mut_ptr());
            g.Disable(gl::SCISSOR_TEST);
            g.ColorMask(1, 1, 1, 1);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, game);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, 0);
            if game_tex != 0 && self.chrome.filter.is_some() {
                self.filter_game(game_tex, (w, h), (s, 0, aw, ah));
            } else {
                let filter = if (aw, ah) == (w, h) { gl::NEAREST } else { gl::LINEAR };
                g.BlitFramebuffer(0, 0, w, h, s, 0, s + aw, ah, gl::COLOR_BUFFER_BIT, filter);
            }
            g.Enable(gl::SCISSOR_TEST);
            g.Scissor(0, 0, s, ah);
            g.ClearColor(SIDEBAR_BG[0] as f32 / 255.0, SIDEBAR_BG[1] as f32 / 255.0, SIDEBAR_BG[2] as f32 / 255.0, 1.0);
            g.Clear(gl::COLOR_BUFFER_BIT);
            g.Disable(gl::SCISSOR_TEST);
            let (x0, y0) = ((s - icon) / 2, ah - ICON_TOP as i32 - icon);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, icon_fbo);
            g.BlitFramebuffer(0, 0, icon, icon, x0, y0, x0 + icon, y0 + icon, gl::COLOR_BUFFER_BIT, gl::NEAREST);
            g.BindFramebuffer(gl::READ_FRAMEBUFFER, read as u32);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
            if scissor_on {
                g.Enable(gl::SCISSOR_TEST);
            }
            g.Scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
            g.ClearColor(clear[0], clear[1], clear[2], clear[3]);
            g.ColorMask(mask[0], mask[1], mask[2], mask[3]);
        }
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
        self.resize_window();
    }

    fn resize_window(&mut self) {
        if let Some(m) = self.app.gfx.as_ref().and_then(|g| g.window.current_monitor()).map(|m| m.size()).filter(|s| s.width > 0 && s.height > 0) {
            self.app.monitor = Some(m);
        }
        let size = self.app.window_size();
        if let Some(g) = &self.app.gfx {
            let _ = g.window.request_inner_size(size);
            g.resize(size);
        }
    }

    pub fn pump(&mut self) -> Vec<HostEvent> {
        if let PumpStatus::Exit(_) = self.event_loop.pump_app_events(Some(Duration::ZERO), &mut self.app) {
            self.app.events.push(HostEvent::Quit);
        }
        self.poll_pads();
        self.last_pump = Instant::now();
        self.app.redraw = false;
        self.quit_since = None;
        std::mem::take(&mut self.app.events)
    }

    pub fn swap(&mut self) {
        self.draw_chrome();
        self.last_swap = Instant::now();
        self.splash = None;
        if let Some(g) = &self.app.gfx {
            g.swap();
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

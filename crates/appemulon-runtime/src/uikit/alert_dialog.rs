use crate::objc::Id;
use crate::Machine;
use appemulon_host::gl;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub alert: Id,
    pub title: String,
    pub message: String,
    pub buttons: Vec<String>,
    pub sheet: bool,
    pub cancel: Option<usize>,
    pub destructive: Option<usize>,
    #[serde(default)]
    pub fields: Vec<Id>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Overlay {
    pub queue: Vec<Pending>,
    pub buttons: Vec<(f32, f32, f32, f32)>,
    pub pressed: Option<usize>,
    #[serde(default)]
    pub field_rects: Vec<(f32, f32, f32, f32)>,
    #[serde(skip)]
    pub program: u32,
    #[serde(skip)]
    pub vao: u32,
    #[serde(skip)]
    pub vbo: u32,
    #[serde(skip)]
    pub texture: u32,
    pub dirty: bool,
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn log_shown(kind: &str, id: Id, title: &str, message: &str, buttons: &[String]) {
    let labels: Vec<String> = buttons.iter().map(|b| json_str(b)).collect();
    println!(
        "[alert] {{\"event\":\"show\",\"kind\":\"{kind}\",\"id\":{id},\"title\":{},\"message\":{},\"buttons\":[{}]}}",
        json_str(title),
        json_str(message),
        labels.join(",")
    );
}

fn log_dismissed(id: Id) {
    println!("[alert] {{\"event\":\"dismiss\",\"id\":{id}}}");
}

pub fn show(m: &mut Machine, alert: Id, title: &str, message: &str, buttons: &[String]) {
    show_styled(m, alert, title, message, buttons, None, None);
}

pub fn show_styled(m: &mut Machine, alert: Id, title: &str, message: &str, buttons: &[String], emphasized: Option<usize>, destructive: Option<usize>) {
    log_shown("alert", alert, title, message, buttons);
    m.fw.uikit.overlay.queue.push(Pending {
        alert,
        title: title.to_string(),
        message: message.to_string(),
        buttons: buttons.to_vec(),
        sheet: false,
        cancel: emphasized,
        destructive,
        fields: Vec::new(),
    });
    m.fw.uikit.overlay.dirty = true;
}

pub fn attach_fields(m: &mut Machine, alert: Id, fields: &[Id]) {
    if let Some(p) = m.fw.uikit.overlay.queue.iter_mut().find(|p| p.alert == alert) {
        p.fields = fields.to_vec();
    }
    m.fw.uikit.overlay.dirty = true;
}

pub fn wants_keyboard(m: &Machine) -> bool {
    m.fw.uikit.overlay.queue.first().is_some_and(|p| !p.fields.is_empty())
}

pub fn show_sheet(m: &mut Machine, sheet: Id, title: &str, buttons: &[String], cancel: Option<usize>, destructive: Option<usize>) {
    log_shown("sheet", sheet, title, "", buttons);
    m.fw.uikit.overlay.queue.push(Pending {
        alert: sheet,
        title: title.to_string(),
        message: String::new(),
        buttons: buttons.to_vec(),
        sheet: true,
        cancel,
        destructive,
        fields: Vec::new(),
    });
    m.fw.uikit.overlay.dirty = true;
}

pub fn remove(m: &mut Machine, id: Id) {
    let before = m.fw.uikit.overlay.queue.len();
    m.fw.uikit.overlay.queue.retain(|p| p.alert != id);
    if m.fw.uikit.overlay.queue.len() != before {
        log_dismissed(id);
        m.fw.uikit.overlay.dirty = true;
        m.fw.uikit.overlay.buttons.clear();
        m.fw.uikit.overlay.field_rects.clear();
    }
}

pub fn active(m: &Machine) -> bool {
    !m.fw.uikit.overlay.queue.is_empty()
}

pub fn touch(m: &mut Machine, phase: appemulon_host::TouchPhase, nx: f32, ny: f32) {
    let (dw, dh) = super::display_size(m);
    let (x, y) = (nx * dw, ny * dh);
    let hit = m
        .fw
        .uikit
        .overlay
        .buttons
        .iter()
        .position(|(bx, by, bw, bh)| x >= *bx && x < bx + bw && y >= *by && y < by + bh);
    if matches!(phase, appemulon_host::TouchPhase::Began) {
        let field = m.fw.uikit.overlay.field_rects.iter().position(|(fx, fy, fw, fh)| x >= *fx && x < fx + fw && y >= *fy && y < fy + fh);
        let target = field.and_then(|i| m.fw.uikit.overlay.queue.first().and_then(|p| p.fields.get(i).copied()));
        if let Some(f) = target {
            super::textinput::begin_editing(m, f);
            m.fw.uikit.overlay.dirty = true;
            return;
        }
    }
    match phase {
        appemulon_host::TouchPhase::Began => m.fw.uikit.overlay.pressed = hit,
        appemulon_host::TouchPhase::Moved => {}
        appemulon_host::TouchPhase::Ended => {
            let pressed = m.fw.uikit.overlay.pressed.take();
            if let (Some(p), Some(h)) = (pressed, hit) {
                if p == h && !m.fw.uikit.overlay.queue.is_empty() {
                    let cur = m.fw.uikit.overlay.queue.remove(0);
                    log_dismissed(cur.alert);
                    m.fw.uikit.overlay.dirty = true;
                    m.fw.uikit.overlay.buttons.clear();
                    m.fw.uikit.overlay.field_rects.clear();
                    if crate::objc::is_kind_of(m, cur.alert, "UIAlertController") {
                        super::alertcontroller::clicked(m, cur.alert, h as i32);
                    } else if cur.sheet {
                        super::picker::sheet_clicked(m, cur.alert, h as i32);
                    } else {
                        super::alertview::dismiss_alert(m, cur.alert, h as i32);
                    }
                }
            }
        }
    }
}

fn wrap(text: &str, size: f32, bold: bool, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for word in para.split(' ') {
            let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            let w = super::text::measure(&trial, size, bold).map(|x| x.0).unwrap_or(0.0);
            if w > max_w && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = trial;
            }
        }
        lines.push(cur);
    }
    lines
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: [u8; 4]) {
        let x0 = x.max(0.0) as usize;
        let y0 = y.max(0.0) as usize;
        let x1 = ((x + w) as usize).min(self.w);
        let y1 = ((y + h) as usize).min(self.h);
        for yy in y0..y1 {
            for xx in x0..x1 {
                let o = (yy * self.w + xx) * 4;
                self.px[o..o + 4].copy_from_slice(&c);
            }
        }
    }

    fn polygon(&mut self, pts: &[(f32, f32)], c: [u8; 3]) {
        let inside = |x: f32, y: f32| {
            let mut hit = false;
            let mut j = pts.len() - 1;
            for i in 0..pts.len() {
                let (xi, yi) = pts[i];
                let (xj, yj) = pts[j];
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                    hit = !hit;
                }
                j = i;
            }
            hit
        };
        let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let x1 = (pts.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(self.w);
        let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = (pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(self.h);
        for py in y0..y1 {
            for px in x0..x1 {
                let mut cover = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if inside(px as f32 + (sx as f32 + 0.5) / 4.0, py as f32 + (sy as f32 + 0.5) / 4.0) {
                            cover += 1;
                        }
                    }
                }
                if cover == 0 {
                    continue;
                }
                let a = cover * 255 / 16;
                let o = (py * self.w + px) * 4;
                for k in 0..3 {
                    let d = self.px[o + k] as u32;
                    self.px[o + k] = ((c[k] as u32 * a + d * (255 - a)) / 255) as u8;
                }
                self.px[o + 3] = self.px[o + 3].max(a as u8);
            }
        }
    }

    fn shift_icon(&mut self, cx: f32, cy: f32, u: f32, c: [u8; 3]) {
        self.polygon(&[(cx, cy - 1.1 * u), (cx + 1.1 * u, cy), (cx + 0.45 * u, cy), (cx + 0.45 * u, cy + 0.9 * u), (cx - 0.45 * u, cy + 0.9 * u), (cx - 0.45 * u, cy), (cx - 1.1 * u, cy)], c);
    }

    fn backspace_icon(&mut self, cx: f32, cy: f32, u: f32, c: [u8; 3], hole: [u8; 3]) {
        self.polygon(&[(cx - 1.5 * u, cy), (cx - 0.7 * u, cy - 0.85 * u), (cx + 1.3 * u, cy - 0.85 * u), (cx + 1.3 * u, cy + 0.85 * u), (cx - 0.7 * u, cy + 0.85 * u)], c);
        let (xc, t, k) = (cx + 0.3 * u, 0.12 * u, 0.42 * u);
        self.polygon(&[(xc - k - t, cy - k + t), (xc - k + t, cy - k - t), (xc + k + t, cy + k - t), (xc + k - t, cy + k + t)], hole);
        self.polygon(&[(xc + k - t, cy - k - t), (xc + k + t, cy - k + t), (xc - k + t, cy + k + t), (xc - k - t, cy + k - t)], hole);
    }

    fn text(&mut self, s: &str, size: f32, bold: bool, cx: f32, y: f32, c: [u8; 3]) -> f32 {
        let Some(r) = super::text::render(s, size, bold) else {
            return size * 1.2;
        };
        let x0 = cx - r.w as f32 / 2.0;
        for ty in 0..r.h {
            for tx in 0..r.w {
                let a = r.alpha[ty * r.w + tx] as u32;
                if a == 0 {
                    continue;
                }
                let px = (x0 as i32 + tx as i32) as usize;
                let py = (y as i32 + ty as i32) as usize;
                if px >= self.w || py >= self.h {
                    continue;
                }
                let o = (py * self.w + px) * 4;
                for k in 0..3 {
                    let d = self.px[o + k] as u32;
                    self.px[o + k] = ((c[k] as u32 * a + d * (255 - a)) / 255) as u8;
                }
                self.px[o + 3] = self.px[o + 3].max(a as u8);
            }
        }
        r.h as f32
    }
}

fn compose(m: &mut Machine, w: usize, h: usize) -> Vec<u8> {
    let s = super::screen_scale();
    let mut c = Canvas { w, h, px: vec![0; w * h * 4] };
    let keyboard_on_top = wants_keyboard(m);
    if m.fw.uikit.keyboard.visible && !keyboard_on_top {
        draw_keyboard(m, &mut c, s);
    }
    if m.fw.uikit.overlay.queue.is_empty() {
        return c.px;
    }
    let px = compose_alert(m, c, s);
    let mut c = Canvas { w, h, px };
    if m.fw.uikit.keyboard.visible && keyboard_on_top {
        draw_keyboard(m, &mut c, s);
    }
    c.px
}

fn compose_alert(m: &mut Machine, mut c: Canvas, s: f32) -> Vec<u8> {
    let (w, h) = (c.w, c.h);
    c.fill(0.0, 0.0, w as f32, h as f32, [0, 0, 0, 110]);
    let Some(cur) = m.fw.uikit.overlay.queue.first() else {
        return c.px;
    };
    if cur.sheet {
        let title = cur.title.clone();
        let labels = cur.buttons.clone();
        let (cancel, destructive) = (cur.cancel, cur.destructive);
        let rects = compose_sheet(&mut c, s, &title, &labels, cancel, destructive);
        m.fw.uikit.overlay.buttons = rects;
        return c.px;
    }
    let box_w = 270.0 * s;
    let inner = box_w - 32.0 * s;
    let title_lines = wrap(&cur.title, 17.0 * s, true, inner);
    let msg_lines = if cur.message.is_empty() { Vec::new() } else { wrap(&cur.message, 14.0 * s, false, inner) };
    let line_t = 22.0 * s;
    let line_m = 18.0 * s;
    let btn_h = 44.0 * s;
    let side = cur.buttons.len() == 2;
    let rows = if side { 1 } else { cur.buttons.len().max(1) };
    let fields = cur.fields.clone();
    let labels = cur.buttons.clone();
    let (emphasized, destructive) = (cur.cancel, cur.destructive);
    let field_h = 30.0 * s;
    let fields_h = if fields.is_empty() { 0.0 } else { fields.len() as f32 * field_h + 8.0 * s };
    let body_h = 20.0 * s + title_lines.len() as f32 * line_t + msg_lines.len() as f32 * line_m + fields_h + 16.0 * s;
    let box_h = body_h + rows as f32 * btn_h;
    let bx = (w as f32 - box_w) / 2.0;
    let centred = (h as f32 - box_h) / 2.0;
    let by = if !fields.is_empty() && m.fw.uikit.keyboard.visible {
        let top = super::textinput::keyboard_display_rect(m).y * s;
        centred.min(top - box_h - 8.0 * s).max(0.0)
    } else {
        centred
    };
    c.fill(bx, by, box_w, box_h, [242, 242, 242, 250]);
    let cx = bx + box_w / 2.0;
    let mut y = by + 20.0 * s;
    let title_lines: Vec<String> = title_lines;
    for l in &title_lines {
        c.text(l, 17.0 * s, true, cx, y, [0, 0, 0]);
        y += line_t;
    }
    for l in &msg_lines {
        c.text(l, 14.0 * s, false, cx, y, [0, 0, 0]);
        y += line_m;
    }
    let mut field_rects = Vec::new();
    if !fields.is_empty() {
        y += 8.0 * s;
    }
    for f in &fields {
        let (fx, fw) = (bx + 16.0 * s, box_w - 32.0 * s);
        let (text, placeholder, editing) = super::textinput::shown_line(m, *f);
        let border = if editing { [0, 122, 255, 255] } else { [180, 180, 180, 255] };
        c.fill(fx, y, fw, field_h - 4.0 * s, border);
        c.fill(fx + 1.0 * s, y + 1.0 * s, fw - 2.0 * s, field_h - 6.0 * s, [255, 255, 255, 255]);
        let color = if placeholder { [160, 160, 160] } else { [0, 0, 0] };
        let shown = fit_tail(&text, 14.0 * s, fw - 12.0 * s);
        let tw = super::text::measure(&shown, 14.0 * s, false).map_or(0.0, |x| x.0);
        c.text(&shown, 14.0 * s, false, fx + 6.0 * s + tw / 2.0, y + 6.0 * s, color);
        field_rects.push((fx / s, y / s, fw / s, (field_h - 4.0 * s) / s));
        y += field_h;
    }
    m.fw.uikit.overlay.field_rects = field_rects;
    let mut rects = Vec::new();
    let top = by + body_h;
    c.fill(bx, top - 1.0, box_w, 1.0 * s, [200, 200, 200, 255]);
    for (i, label) in labels.iter().enumerate() {
        let (rx, ry, rw) = if side {
            (bx + i as f32 * box_w / 2.0, top, box_w / 2.0)
        } else {
            (bx, top + i as f32 * btn_h, box_w)
        };
        if i > 0 {
            if side {
                c.fill(rx, ry, 1.0 * s, btn_h, [200, 200, 200, 255]);
            } else {
                c.fill(rx, ry, rw, 1.0 * s, [200, 200, 200, 255]);
            }
        }
        let bold = match emphasized {
            Some(e) => i == e,
            None => i == 0 && labels.len() > 1,
        };
        let color = if Some(i) == destructive { [255, 59, 48] } else { [0, 122, 255] };
        c.text(label, 17.0 * s, bold, rx + rw / 2.0, ry + 11.0 * s, color);
        rects.push((rx / s, ry / s, rw / s, btn_h / s));
    }
    m.fw.uikit.overlay.buttons = rects;
    c.px
}

fn fit_tail(text: &str, size: f32, max_w: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0;
    while start < chars.len() {
        let s: String = chars[start..].iter().collect();
        if super::text::measure(&s, size, false).map_or(0.0, |x| x.0) <= max_w {
            return s;
        }
        start += 1;
    }
    String::new()
}

fn draw_keyboard(m: &mut Machine, c: &mut Canvas, s: f32) {
    let r = super::textinput::keyboard_display_rect(m);
    c.fill(r.x * s, r.y * s, r.w * s, r.h * s, [172, 179, 190, 255]);
    let keys = super::textinput::keyboard_keys(m);
    let pressed = m.fw.uikit.keyboard.pressed;
    for (i, k) in keys.iter().enumerate() {
        let (x, y, w, h) = k.rect;
        let special = !matches!(k.kind, super::textinput::KeyKind::Char(_) | super::textinput::KeyKind::Space);
        let shift_on = matches!(k.kind, super::textinput::KeyKind::Shift) && k.label != "#" && m.fw.uikit.keyboard.shift;
        let color = if pressed == Some(i) {
            [120, 130, 150, 255]
        } else if special && !shift_on {
            [138, 147, 162, 255]
        } else {
            [252, 252, 252, 255]
        };
        c.fill((x + 3.0) * s, (y + 5.0) * s, (w - 6.0) * s, (h - 10.0) * s, color);
        let tc = if special { [255, 255, 255] } else { [20, 20, 20] };
        let (cx, cy) = ((x + w / 2.0) * s, (y + h / 2.0) * s);
        match k.kind {
            super::textinput::KeyKind::Shift if k.label != "#" => {
                let on = m.fw.uikit.keyboard.shift;
                c.shift_icon(cx, cy, 8.0 * s, if on { [20, 20, 20] } else { tc });
                continue;
            }
            super::textinput::KeyKind::Backspace => {
                c.backspace_icon(cx, cy, 8.0 * s, tc, [color[0], color[1], color[2]]);
                continue;
            }
            _ => {}
        }
        let size = if k.label.chars().count() > 1 { 13.0 } else { 20.0 };
        let th = super::text::measure(&k.label, size * s, false).map(|x| x.1).unwrap_or(size * s);
        c.text(&k.label, size * s, false, (x + w / 2.0) * s, (y + h / 2.0) * s - th / 2.0, tc);
    }
}

fn compose_sheet(c: &mut Canvas, s: f32, title: &str, labels: &[String], cancel: Option<usize>, destructive: Option<usize>) -> Vec<(f32, f32, f32, f32)> {
    let (w, h) = (c.w as f32, c.h as f32);
    let margin = 20.0 * s;
    let btn_h = 46.0 * s;
    let gap = 8.0 * s;
    let title_lines = if title.is_empty() { Vec::new() } else { wrap(title, 13.0 * s, false, w - 2.0 * margin) };
    let title_h = if title_lines.is_empty() { 0.0 } else { title_lines.len() as f32 * 18.0 * s + 14.0 * s };
    let mut order: Vec<usize> = (0..labels.len()).filter(|i| Some(*i) != cancel).collect();
    if let Some(ci) = cancel {
        order.push(ci);
    }
    let extra = if cancel.is_some() { 6.0 * s } else { 0.0 };
    let total = 14.0 * s + title_h + order.len() as f32 * (btn_h + gap) + extra + 6.0 * s;
    let top = h - total;
    c.fill(0.0, top, w, total, [40, 45, 55, 235]);
    let mut y = top + 14.0 * s;
    for l in &title_lines {
        c.text(l, 13.0 * s, false, w / 2.0, y, [220, 220, 225]);
        y += 18.0 * s;
    }
    if !title_lines.is_empty() {
        y += 14.0 * s;
    }
    let mut rects = vec![(0.0, 0.0, 0.0, 0.0); labels.len()];
    for (k, i) in order.iter().enumerate() {
        if Some(*i) == cancel && k > 0 {
            y += extra;
        }
        let color = if Some(*i) == destructive {
            [190, 30, 30, 255]
        } else if Some(*i) == cancel {
            [70, 70, 75, 255]
        } else {
            [235, 235, 238, 255]
        };
        c.fill(margin, y, w - 2.0 * margin, btn_h, color);
        let tc = if Some(*i) == destructive || Some(*i) == cancel { [255, 255, 255] } else { [20, 20, 25] };
        c.text(&labels[*i], 18.0 * s, true, w / 2.0, y + 12.0 * s, tc);
        rects[*i] = (margin / s, y / s, (w - 2.0 * margin) / s, btn_h / s);
        y += btn_h + gap;
    }
    rects
}

const VS: &str = "attribute vec2 a_pos; attribute vec2 a_uv; varying vec2 v_uv; void main() { v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }";
const FS: &str = "precision mediump float; varying vec2 v_uv; uniform sampler2D u_tex; void main() { gl_FragColor = texture2D(u_tex, v_uv); }";

unsafe fn compile(g: &gl::Gles2, kind: u32, src: &str) -> u32 {
    let s = g.CreateShader(kind);
    let p = src.as_ptr() as *const gl::types::GLchar;
    let l = src.len() as i32;
    g.ShaderSource(s, 1, &p, &l);
    g.CompileShader(s);
    s
}

fn ensure_gl(m: &mut Machine) {
    if m.fw.uikit.overlay.program != 0 {
        return;
    }
    let g = crate::gles::host_gl(m);
    let (program, vao, vbo, tex) = unsafe {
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
        let mut vao = 0;
        g.GenVertexArrays(1, &mut vao);
        let mut vbo = 0;
        g.GenBuffers(1, &mut vbo);
        let tex = appemulon_host::reserved_texture(g);
        (p, vao, vbo, tex)
    };
    let o = &mut m.fw.uikit.overlay;
    o.program = program;
    o.vao = vao;
    o.vbo = vbo;
    o.texture = tex;
    o.dirty = true;
}

pub fn draw(m: &mut Machine) {
    if !active(m) && !m.fw.uikit.keyboard.visible {
        return;
    }
    ensure_gl(m);
    let (w, h) = m.fw.uikit.host.as_ref().map(|h| h.size()).unwrap_or((0, 0));
    let (fw, fh) = m.fw.uikit.host.as_ref().map(|h| h.framebuffer_size()).unwrap_or((0, 0));
    if wants_keyboard(m) {
        m.fw.uikit.overlay.dirty = true;
    }
    let pixels = if m.fw.uikit.overlay.dirty {
        m.fw.uikit.overlay.dirty = false;
        Some(compose(m, w as usize, h as usize))
    } else {
        None
    };
    let o = &m.fw.uikit.overlay;
    let (program, vao, vbo, tex) = (o.program, o.vao, o.vbo, o.texture);
    let fb = super::game_framebuffer(m);
    let g = crate::gles::host_gl(m);
    unsafe {
        let mut saved = [0i32; 12];
        let names = [
            gl::CURRENT_PROGRAM,
            gl::ACTIVE_TEXTURE,
            gl::VERTEX_ARRAY_BINDING,
            gl::ARRAY_BUFFER_BINDING,
            gl::BLEND_SRC_RGB,
            gl::BLEND_DST_RGB,
            gl::BLEND_SRC_ALPHA,
            gl::BLEND_DST_ALPHA,
            gl::UNPACK_ALIGNMENT,
            gl::DRAW_FRAMEBUFFER_BINDING,
            gl::TEXTURE_BINDING_2D,
            gl::FRONT_FACE,
        ];
        for (i, n) in names.iter().enumerate() {
            if *n == gl::TEXTURE_BINDING_2D {
                g.ActiveTexture(gl::TEXTURE0);
            }
            g.GetIntegerv(*n, &mut saved[i]);
        }
        let mut sampler0 = 0i32;
        g.GetIntegerv(gl::SAMPLER_BINDING, &mut sampler0);
        let mut viewport = [0i32; 4];
        g.GetIntegerv(gl::VIEWPORT, viewport.as_mut_ptr());
        let caps = [gl::BLEND, gl::DEPTH_TEST, gl::CULL_FACE, gl::STENCIL_TEST, gl::SCISSOR_TEST];
        let enabled: Vec<bool> = caps.iter().map(|c| g.IsEnabled(*c) != 0).collect();
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, fb);
        g.Viewport(0, 0, fw as i32, fh as i32);
        for c in &caps[1..] {
            g.Disable(*c);
        }
        g.Enable(gl::BLEND);
        g.BlendFuncSeparate(gl::SRC_ALPHA, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
        g.UseProgram(program);
        g.ActiveTexture(gl::TEXTURE0);
        g.BindTexture(gl::TEXTURE_2D, tex);
        g.BindSampler(0, 0);
        if let Some(px) = &pixels {
            g.PixelStorei(gl::UNPACK_ALIGNMENT, 1);
            g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, px.as_ptr().cast());
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as i32);
        }
        let loc = g.GetUniformLocation(program, c"u_tex".as_ptr());
        g.Uniform1i(loc, 0);
        g.BindVertexArray(vao);
        g.BindBuffer(gl::ARRAY_BUFFER, vbo);
        let quad: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0];
        g.BufferData(gl::ARRAY_BUFFER, 64, quad.as_ptr().cast(), gl::STREAM_DRAW);
        g.EnableVertexAttribArray(0);
        g.EnableVertexAttribArray(1);
        g.VertexAttribPointer(0, 2, gl::FLOAT, 0, 16, std::ptr::null());
        g.VertexAttribPointer(1, 2, gl::FLOAT, 0, 16, 8 as *const _);
        g.DrawArrays(gl::TRIANGLE_STRIP, 0, 4);
        g.BindVertexArray(saved[2] as u32);
        g.BindBuffer(gl::ARRAY_BUFFER, saved[3] as u32);
        g.BindTexture(gl::TEXTURE_2D, saved[10] as u32);
        g.BindSampler(0, sampler0 as u32);
        g.ActiveTexture(saved[1] as u32);
        g.UseProgram(saved[0] as u32);
        g.BlendFuncSeparate(saved[4] as u32, saved[5] as u32, saved[6] as u32, saved[7] as u32);
        g.PixelStorei(gl::UNPACK_ALIGNMENT, saved[8]);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, saved[9] as u32);
        g.FrontFace(saved[11] as u32);
        g.Viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        for (c, e) in caps.iter().zip(enabled) {
            if e {
                g.Enable(*c);
            } else {
                g.Disable(*c);
            }
        }
    }
}

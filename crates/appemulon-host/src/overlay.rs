use crate::canvas::{faded, solid, Image, BG, FG, LINE, MUTED, OUTLINE, SURFACE};
use crate::controls::OverlayItem;
use crate::gl;
use crate::text::{body, caps, ellipsize, measure};

const EDGE: f32 = 12.0;

fn toast(text: &str, area_w: usize, u: f32) -> Image {
    let style = body(13.5 * u);
    let hpad = (18.0 * u).round();
    let vpad = (10.0 * u).round();
    let line_h = (21.0 * u).round();
    let max = (area_w as f32 - 2.0 * EDGE * u - 2.0 * hpad).max(8.0);
    let lines: Vec<String> = text.lines().map(|l| ellipsize(style, l, max)).collect();
    let lines = if lines.is_empty() { vec![String::new()] } else { lines };
    let widest = lines.iter().map(|l| measure(style, l)).fold(0.0f32, f32::max);
    let w = (widest + 2.0 * hpad).ceil();
    let h = lines.len() as f32 * line_h + 2.0 * vpad;
    let mut img = Image::new(w as usize, h as usize);
    let r = (h / 2.0).min(14.0 * u);
    img.fill_round(0.0, 0.0, w, h, r, faded(SURFACE, 0.95));
    img.stroke_round((0.0, 0.0, w, h), r, u.round().max(1.0), solid(LINE));
    for (i, line) in lines.iter().enumerate() {
        let lw = measure(style, line);
        let mid = vpad + line_h * (i as f32 + 0.5);
        img.text(((w - lw) / 2.0).round(), mid, style, line, solid(if i == 0 { FG } else { MUTED }));
    }
    img
}

fn marker(text: &str, u: f32) -> Image {
    let style = caps(10.0 * u);
    let h = (22.0 * u).round();
    let tw = measure(style, text);
    let w = (tw + 2.0 * (9.0 * u).round()).ceil().max(h);
    let mut img = Image::new(w as usize, h as usize);
    img.fill_round(0.0, 0.0, w, h, h / 2.0, faded(SURFACE, 0.92));
    img.stroke_round((0.0, 0.0, w, h), h / 2.0, u.round().max(1.0), solid(OUTLINE));
    img.text(((w - tw) / 2.0).round(), h / 2.0, style, text, solid(FG));
    img
}

fn cursor(pressed: bool, u: f32) -> Image {
    let size = (22.0 * u).ceil();
    let c = size / 2.0;
    let r = 7.0 * u;
    let mut img = Image::new(size as usize, size as usize);
    img.ring(c, c, r + 1.25 * u, 1.5 * u, faded(BG, 0.6));
    img.circle(c, c, r, faded(FG, if pressed { 1.0 } else { 0.22 }));
    img.ring(c, c, r - 0.75 * u, 1.5 * u, solid(FG));
    img
}

fn item_image(item: &OverlayItem, area: (usize, usize), u: f32) -> (Image, Option<(usize, usize)>) {
    match item {
        OverlayItem::Banner(t) | OverlayItem::Hint(t) => (toast(t, area.0, u), None),
        OverlayItem::Marker(t, _, _) => (marker(t, u), None),
        OverlayItem::Cursor(_, _, p) => (cursor(*p, u), None),
        OverlayItem::Panel(v) => {
            let (img, x, y) = crate::panel::render(v, area, u);
            (img, Some((x, y)))
        }
    }
}

fn item_key(item: &OverlayItem) -> String {
    match item {
        OverlayItem::Banner(t) => format!("b{t}"),
        OverlayItem::Hint(t) => format!("h{t}"),
        OverlayItem::Marker(t, _, _) => format!("m{t}"),
        OverlayItem::Cursor(_, _, p) => format!("c{p}"),
        OverlayItem::Panel(v) => format!("p{v:?}"),
    }
}

const QUAD_FS: &str = "#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D u_tex;
uniform vec2 u_origin;
uniform vec2 u_src;
out vec4 o_color;
void main() {
    o_color = texelFetch(u_tex, ivec2(floor(gl_FragCoord.xy - u_origin + u_src)), 0);
}
";

struct Quad {
    program: u32,
    vao: u32,
    origin: i32,
    src: i32,
}

unsafe fn compile_quad(g: &gl::Gles2) -> Option<Quad> {
    let program = crate::link_program(g, crate::FILTER_VS, QUAD_FS)?;
    let mut vao = 0;
    g.GenVertexArrays(1, &mut vao);
    let origin = g.GetUniformLocation(program, c"u_origin".as_ptr());
    let src = g.GetUniformLocation(program, c"u_src".as_ptr());
    let tex = g.GetUniformLocation(program, c"u_tex".as_ptr());
    let mut prev = 0i32;
    g.GetIntegerv(gl::CURRENT_PROGRAM, &mut prev);
    g.UseProgram(program);
    g.Uniform1i(tex, 0);
    g.UseProgram(prev as u32);
    Some(Quad { program, vao, origin, src })
}

struct Slot {
    y: usize,
    w: usize,
    h: usize,
    origin: Option<(usize, usize)>,
}

pub struct Overlay {
    tex: u32,
    fbo: u32,
    key: Vec<String>,
    slots: Vec<Slot>,
    quad: Option<Quad>,
    quad_tried: bool,
}

impl Overlay {
    pub fn new() -> Overlay {
        Overlay { tex: 0, fbo: 0, key: Vec::new(), slots: Vec::new(), quad: None, quad_tried: false }
    }

    fn build(&mut self, g: &gl::Gles2, items: &[OverlayItem], area: (usize, usize), u: f32) {
        let mut key: Vec<String> = items.iter().map(item_key).collect();
        key.push(format!("{}x{}@{u}", area.0, area.1));
        if key == self.key {
            return;
        }
        let images: Vec<(Image, Option<(usize, usize)>)> = items.iter().map(|i| item_image(i, area, u)).collect();
        let w = images.iter().map(|i| i.0.w).max().unwrap_or(1).max(1);
        let h = images.iter().map(|i| i.0.h).sum::<usize>().max(1);
        let mut atlas = vec![0u8; w * h * 4];
        let mut y0 = 0;
        self.slots.clear();
        for (img, origin) in &images {
            let rows = img.flipped();
            let base = h - y0 - img.h;
            for y in 0..img.h {
                let d = ((base + y) * w) * 4;
                atlas[d..d + img.w * 4].copy_from_slice(&rows[y * img.w * 4..(y + 1) * img.w * 4]);
            }
            self.slots.push(Slot { y: base, w: img.w, h: img.h, origin: *origin });
            y0 += img.h;
        }
        unsafe {
            let (mut bound, mut draw, mut align, mut row_length, mut unpack) = (0i32, 0i32, 4i32, 0i32, 0i32);
            g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
            g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
            g.GetIntegerv(gl::UNPACK_ALIGNMENT, &mut align);
            g.GetIntegerv(gl::UNPACK_ROW_LENGTH, &mut row_length);
            g.GetIntegerv(gl::PIXEL_UNPACK_BUFFER_BINDING, &mut unpack);
            if self.tex == 0 {
                self.tex = crate::reserved_texture(g);
                g.GenFramebuffers(1, &mut self.fbo);
            }
            g.BindBuffer(gl::PIXEL_UNPACK_BUFFER, 0);
            g.BindTexture(gl::TEXTURE_2D, self.tex);
            g.PixelStorei(gl::UNPACK_ALIGNMENT, 4);
            g.PixelStorei(gl::UNPACK_ROW_LENGTH, 0);
            g.TexImage2D(gl::TEXTURE_2D, 0, gl::RGBA8 as i32, w as i32, h as i32, 0, gl::RGBA, gl::UNSIGNED_BYTE, atlas.as_ptr().cast());
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
            g.TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
            g.PixelStorei(gl::UNPACK_ALIGNMENT, align);
            g.PixelStorei(gl::UNPACK_ROW_LENGTH, row_length);
            g.BindBuffer(gl::PIXEL_UNPACK_BUFFER, unpack as u32);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, self.fbo);
            g.FramebufferTexture2D(gl::DRAW_FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, self.tex, 0);
            g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
            g.BindTexture(gl::TEXTURE_2D, bound as u32);
        }
        self.key = key;
    }

    fn places(&self, items: &[OverlayItem], left: i32, area: (i32, i32), u: f32) -> Vec<(i32, i32, i32, i32, i32)> {
        let (aw, ah) = area;
        let edge = (EDGE * u).round() as i32;
        items
            .iter()
            .zip(&self.slots)
            .map(|(item, s)| {
                let (w, h) = (s.w as i32, s.h as i32);
                let (x, y) = match (item, s.origin) {
                    (_, Some((px, py))) => (left + px as i32, ah - py as i32 - h),
                    (OverlayItem::Banner(_), _) => (left + (aw - w) / 2, ah - edge - h),
                    (OverlayItem::Hint(_), _) => (left + (aw - w) / 2, edge),
                    (OverlayItem::Marker(_, nx, ny) | OverlayItem::Cursor(nx, ny, _), _) => (
                        (left + (nx * aw as f32) as i32 - w / 2).clamp(left, (left + aw - w).max(left)),
                        (ah - (ny * ah as f32) as i32 - h / 2).clamp(0, (ah - h).max(0)),
                    ),
                    (OverlayItem::Panel(_), None) => (left + (aw - w) / 2, (ah - h) / 2),
                };
                (s.y as i32, w, h, x, y)
            })
            .collect()
    }

    pub fn draw(&mut self, g: &gl::Gles2, items: &[OverlayItem], left: i32, area: (i32, i32), scale: f32) {
        if items.is_empty() {
            return;
        }
        let u = scale.clamp(0.5, 4.0);
        let (aw, ah) = area;
        self.build(g, items, (aw.max(1) as usize, ah.max(1) as usize), u);
        if !self.quad_tried {
            self.quad_tried = true;
            self.quad = unsafe { compile_quad(g) };
        }
        let places = self.places(items, left, area, u);
        match &self.quad {
            Some(q) => unsafe { self.blend_quads(g, q, &places) },
            None => unsafe { self.blit(g, &places) },
        }
    }

    unsafe fn blend_quads(&self, g: &gl::Gles2, q: &Quad, places: &[(i32, i32, i32, i32, i32)]) {
        let (mut program, mut vao, mut active, mut bound, mut sampler, mut draw) = (0i32, 0i32, 0i32, 0i32, 0i32, 0i32);
        let mut viewport = [0i32; 4];
        let mut func = [0i32; 4];
        let mut eq = [0i32; 2];
        let mut mask = [0u8; 4];
        g.GetIntegerv(gl::CURRENT_PROGRAM, &mut program);
        g.GetIntegerv(gl::VERTEX_ARRAY_BINDING, &mut vao);
        g.GetIntegerv(gl::ACTIVE_TEXTURE, &mut active);
        g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
        g.GetIntegerv(gl::VIEWPORT, viewport.as_mut_ptr());
        for (slot, name) in func.iter_mut().zip([gl::BLEND_SRC_RGB, gl::BLEND_DST_RGB, gl::BLEND_SRC_ALPHA, gl::BLEND_DST_ALPHA]) {
            g.GetIntegerv(name, slot);
        }
        g.GetIntegerv(gl::BLEND_EQUATION_RGB, &mut eq[0]);
        g.GetIntegerv(gl::BLEND_EQUATION_ALPHA, &mut eq[1]);
        g.GetBooleanv(gl::COLOR_WRITEMASK, mask.as_mut_ptr());
        g.ActiveTexture(gl::TEXTURE0);
        g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
        g.GetIntegerv(gl::SAMPLER_BINDING, &mut sampler);
        let caps: Vec<bool> = crate::FILTER_CAPS.iter().map(|c| g.IsEnabled(*c) != 0).collect();
        for c in crate::FILTER_CAPS {
            g.Disable(c);
        }
        g.Enable(gl::BLEND);
        g.BlendFuncSeparate(gl::ONE, gl::ONE_MINUS_SRC_ALPHA, gl::ONE, gl::ONE_MINUS_SRC_ALPHA);
        g.BlendEquationSeparate(gl::FUNC_ADD, gl::FUNC_ADD);
        g.ColorMask(1, 1, 1, 1);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, 0);
        g.UseProgram(q.program);
        g.BindVertexArray(q.vao);
        g.BindTexture(gl::TEXTURE_2D, self.tex);
        g.BindSampler(0, 0);
        for (sy, w, h, x, y) in places {
            g.Viewport(*x, *y, *w, *h);
            g.Uniform2f(q.origin, *x as f32, *y as f32);
            g.Uniform2f(q.src, 0.0, *sy as f32);
            g.DrawArrays(gl::TRIANGLES, 0, 3);
        }
        g.Disable(gl::BLEND);
        for (c, on) in crate::FILTER_CAPS.iter().zip(caps) {
            if on {
                g.Enable(*c);
            }
        }
        g.BlendFuncSeparate(func[0] as u32, func[1] as u32, func[2] as u32, func[3] as u32);
        g.BlendEquationSeparate(eq[0] as u32, eq[1] as u32);
        g.ColorMask(mask[0], mask[1], mask[2], mask[3]);
        g.BindSampler(0, sampler as u32);
        g.BindTexture(gl::TEXTURE_2D, bound as u32);
        g.ActiveTexture(active as u32);
        g.BindVertexArray(vao as u32);
        g.UseProgram(program as u32);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
        g.Viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
    }

    unsafe fn blit(&self, g: &gl::Gles2, places: &[(i32, i32, i32, i32, i32)]) {
        let (mut read, mut draw) = (0i32, 0i32);
        g.GetIntegerv(gl::READ_FRAMEBUFFER_BINDING, &mut read);
        g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
        let scissor_on = g.IsEnabled(gl::SCISSOR_TEST) != 0;
        g.Disable(gl::SCISSOR_TEST);
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, self.fbo);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, 0);
        for (sy, w, h, x, y) in places {
            g.BlitFramebuffer(0, *sy, *w, sy + h, *x, *y, x + w, y + h, gl::COLOR_BUFFER_BIT, gl::NEAREST);
        }
        g.BindFramebuffer(gl::READ_FRAMEBUFFER, read as u32);
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
        if scissor_on {
            g.Enable(gl::SCISSOR_TEST);
        }
    }
}

const DOT_RADIUS: f32 = 7.0;
const DOT_RING: f32 = 1.5;
const DOT_EDGE: [u8; 3] = BG;
const DOT_FILL: [u8; 3] = FG;

fn dot_spans(radius: f32) -> Vec<(i32, i32)> {
    let r = radius.ceil() as i32;
    (-r..=r)
        .filter_map(|dy| {
            let y = dy as f32;
            let half = (radius * radius - y * y).max(0.0).sqrt();
            (half >= 0.5).then(|| (dy, half.round() as i32))
        })
        .collect()
}

pub fn dots(g: &gl::Gles2, points: &[(f32, f32)], left: i32, area: (i32, i32)) {
    if points.is_empty() {
        return;
    }
    let (aw, ah) = area;
    let layers = [(dot_spans(DOT_RADIUS), DOT_EDGE), (dot_spans(DOT_RADIUS - DOT_RING), DOT_FILL)];
    unsafe {
        let mut draw = 0i32;
        g.GetIntegerv(gl::DRAW_FRAMEBUFFER_BINDING, &mut draw);
        let scissor_on = g.IsEnabled(gl::SCISSOR_TEST) != 0;
        let mut scissor = [0i32; 4];
        g.GetIntegerv(gl::SCISSOR_BOX, scissor.as_mut_ptr());
        let mut clear = [0f32; 4];
        g.GetFloatv(gl::COLOR_CLEAR_VALUE, clear.as_mut_ptr());
        let mut mask = [0u8; 4];
        g.GetBooleanv(gl::COLOR_WRITEMASK, mask.as_mut_ptr());
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, 0);
        g.ColorMask(1, 1, 1, 1);
        g.Enable(gl::SCISSOR_TEST);
        for (nx, ny) in points {
            let cx = left + (nx.clamp(0.0, 1.0) * aw as f32).round() as i32;
            let cy = ah - (ny.clamp(0.0, 1.0) * ah as f32).round() as i32;
            for (spans, c) in &layers {
                g.ClearColor(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0);
                for (dy, half) in spans {
                    let x0 = (cx - half).max(left);
                    let x1 = (cx + half).min(left + aw);
                    let y = cy + dy;
                    if x1 > x0 && (0..ah).contains(&y) {
                        g.Scissor(x0, y, x1 - x0, 1);
                        g.Clear(gl::COLOR_BUFFER_BIT);
                    }
                }
            }
        }
        g.BindFramebuffer(gl::DRAW_FRAMEBUFFER, draw as u32);
        if !scissor_on {
            g.Disable(gl::SCISSOR_TEST);
        }
        g.Scissor(scissor[0], scissor[1], scissor[2], scissor[3]);
        g.ClearColor(clear[0], clear[1], clear[2], clear[3]);
        g.ColorMask(mask[0], mask[1], mask[2], mask[3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_is_round_and_symmetric() {
        let spans = dot_spans(DOT_RADIUS);
        let widest = spans.iter().map(|s| s.1).max().unwrap_or(0);
        assert_eq!(widest, DOT_RADIUS.round() as i32);
        assert!(spans.iter().all(|(dy, h)| spans.contains(&(-dy, *h))));
        let top = spans.iter().find(|s| s.0 == spans[0].0).map(|s| s.1).unwrap_or(0);
        assert!(top < widest);
    }

    #[test]
    fn toast_is_rounded_with_smooth_text() {
        let img = toast("Saved state 1", 800, 1.0);
        assert!(img.w > 80 && img.w < 200 && img.h >= 40, "{}x{}", img.w, img.h);
        assert_eq!(img.pixel(0, 0)[3], 0);
        assert!(img.pixel(img.w / 2, 2)[3] > 200);
        let alphas: Vec<[u8; 4]> = (0..img.h).flat_map(|y| (0..img.w).map(move |x| (x, y))).map(|(x, y)| img.pixel(x, y)).collect();
        assert!(alphas.iter().any(|p| p[0] > 200));
        assert!(alphas.iter().any(|p| p[0] > 60 && p[0] < 180));
    }

    #[test]
    fn long_toast_is_shortened_to_the_area() {
        let text = format!("{}\nshort", "x".repeat(300));
        let img = toast(&text, 300, 1.0);
        assert!(img.w <= 300);
        assert_eq!(img.h, toast("a\nb", 300, 1.0).h);
        assert!(toast("a\nb", 300, 2.0).h > img.h);
    }

    #[test]
    fn marker_and_cursor_scale() {
        let small = marker("SPACE", 1.0);
        let big = marker("SPACE", 2.0);
        assert!(big.w > small.w && big.h == 2 * small.h);
        let idle = cursor(false, 1.0);
        let pressed = cursor(true, 1.0);
        let c = idle.w / 2;
        assert!(pressed.pixel(c, c)[0] > idle.pixel(c, c)[0]);
        assert_eq!(idle.pixel(0, 0)[3], 0);
    }

    #[test]
    fn keys_track_content() {
        assert_ne!(item_key(&OverlayItem::Banner("a".into())), item_key(&OverlayItem::Hint("a".into())));
        assert_eq!(item_key(&OverlayItem::Cursor(0.1, 0.2, false)), item_key(&OverlayItem::Cursor(0.5, 0.6, false)));
    }
}

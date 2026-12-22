use crate::frameworks::DataFn;
use crate::objc::{self, alloc_object, free_object, ClassTemplate, Id, Sel, NIL};
use crate::uikit::geometry::{Affine, Point, Rect};
use crate::uikit::text::Coverage;
use crate::{GuestStruct, HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub rgb_space: Id,
    pub gray_space: Id,
    pub image_providers: std::collections::HashMap<Id, Id>,
    layers: std::collections::HashMap<Id, Vec<LayerSave>>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LayerSave {
    data: GuestPtr,
    bpr: u32,
    components: u32,
    alpha_info: u32,
    little: bool,
    alpha: f32,
    blend: i32,
    shadow: Option<(f32, f32, f32, [f32; 4])>,
    buffer: GuestPtr,
    bounds: Option<(f32, f32, f32, f32)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub has_alpha: bool,
    pub gray: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ImageRendering {
    set: bool,
    interpolate: bool,
    intent: u32,
}

fn image_rendering(m: &Machine, i: Id) -> (bool, u32) {
    match crate::uikit::ext_get::<ImageRendering>(m, i).filter(|r| r.set) {
        Some(r) => (r.interpolate, r.intent),
        None => (true, 0),
    }
}

fn image_should_interpolate(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = image_rendering(m, i).0;
    m.ret_bool(r);
}

fn image_rendering_intent(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = image_rendering(m, i).1;
    m.ret_u32(r);
}

fn image_decode(m: &mut Machine) {
    let (_i,): (Id,) = m.args();
    m.ret_u32(0);
}

fn bitmap_context_bits_per_pixel(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = m.objc.host::<ContextData>(c).map(|d| match (d.components, d.alpha_info) {
        (0, _) => 8,
        (n, 0) => n * 8,
        (n, _) => (n + 1) * 8,
    });
    m.ret_u32(r.unwrap_or(0));
}

fn bitmap_context_bits_per_component(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = if m.objc.host::<ContextData>(c).is_some() { 8 } else { 0 };
    m.ret_u32(r);
}

fn bitmap_context_bitmap_info(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = m.objc.host::<ContextData>(c).map(|d| d.alpha_info | if d.little { 0x2000 } else { 0 });
    m.ret_u32(r.unwrap_or(0));
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ColorSpaceData {
    pub components: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct GState {
    ctm: Affine,
    fill: [f32; 4],
    stroke: [f32; 4],
    line_width: f32,
    line_join: u32,
    line_cap: u32,
    alpha: f32,
    fill_comps: u32,
    stroke_comps: u32,
    clip: Option<std::rc::Rc<Vec<u8>>>,
    shadow: Option<(f32, f32, f32, [f32; 4])>,
    font: Id,
    font_size: f32,
    text_matrix: Affine,
    char_spacing: f32,
    text_mode: u32,
    blend: i32,
    antialias: bool,
}

impl GState {
    fn initial(comps: u32) -> GState {
        GState {
            ctm: Affine::IDENTITY,
            fill: [0.0, 0.0, 0.0, 1.0],
            stroke: [0.0, 0.0, 0.0, 1.0],
            line_width: 1.0,
            line_join: 0,
            line_cap: 0,
            alpha: 1.0,
            fill_comps: comps,
            stroke_comps: comps,
            clip: None,
            shadow: None,
            font: NIL,
            font_size: 0.0,
            text_matrix: Affine::IDENTITY,
            char_spacing: 0.0,
            text_mode: 0,
            blend: 0,
            antialias: true,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ContextData {
    data: GuestPtr,
    owned: bool,
    width: u32,
    height: u32,
    bpr: u32,
    components: u32,
    alpha_info: u32,
    little: bool,
    gstack: Vec<GState>,
    path: Vec<Vec<(f32, f32)>>,
    current: Option<(f32, f32)>,
    space: Id,
    clip: Option<std::rc::Rc<Vec<u8>>>,
    blend: i32,
    allows_antialias: bool,
}

impl ContextData {
    fn g(&self) -> &GState {
        self.gstack.last().expect("gstate")
    }
    fn g_mut(&mut self) -> &mut GState {
        self.gstack.last_mut().expect("gstate")
    }
    fn bytes_per_pixel(&self) -> u32 {
        match (self.components, self.alpha_info) {
            (0, _) => 1,
            (1, 0) => 1,
            (1, _) => 2,
            _ => 4,
        }
    }
    fn has_alpha(&self) -> bool {
        matches!(self.alpha_info, 1..=4 | 7)
    }
    fn layout(&self) -> [usize; 4] {
        let first = matches!(self.alpha_info, 2 | 4 | 6);
        let order = if first { [1, 2, 3, 0] } else { [0, 1, 2, 3] };
        if self.little {
            [3 - order[0], 3 - order[1], 3 - order[2], 3 - order[3]]
        } else {
            order
        }
    }
}

pub fn image_of(m: &Machine, img: Id) -> Option<&ImageData> {
    m.objc.host::<ImageData>(img)
}

pub fn new_image(m: &mut Machine, d: crate::uikit::png::Decoded) -> Id {
    let cls = objc::class_named(m, "CGImage");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ImageData { width: d.width, height: d.height, rgba: d.rgba, has_alpha: d.has_alpha, gray: d.gray });
    o
}

fn color_space(m: &mut Machine, components: u32) -> Id {
    let cls = objc::class_named(m, "CGColorSpace");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ColorSpaceData { components });
    o
}

fn create_device_rgb(m: &mut Machine) {
    let o = color_space(m, 3);
    m.ret_u32(o);
}

const RGB_SPACE_NAMES: &[&str] = &["kCGColorSpaceSRGB", "kCGColorSpaceExtendedSRGB", "kCGColorSpaceExtendedLinearSRGB", "kCGColorSpaceGenericRGB", "kCGColorSpaceGenericRGBLinear"];
const GRAY_SPACE_NAMES: &[&str] = &["kCGColorSpaceGenericGray", "kCGColorSpaceGenericGrayGamma2_2", "kCGColorSpaceLinearGray", "kCGColorSpaceExtendedGray"];

fn create_with_name(m: &mut Machine) {
    let (name,): (Id,) = m.args();
    let n = if name == NIL { String::new() } else { crate::foundation::string::to_rust(m, name) };
    let r = if RGB_SPACE_NAMES.contains(&n.as_str()) {
        color_space(m, 3)
    } else if GRAY_SPACE_NAMES.contains(&n.as_str()) {
        color_space(m, 1)
    } else {
        NIL
    };
    m.ret_u32(r);
}

fn space_name_srgb(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "kCGColorSpaceSRGB")
}

fn space_name_extended_srgb(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "kCGColorSpaceExtendedSRGB")
}

fn space_name_extended_linear_srgb(m: &mut Machine) -> GuestPtr {
    super::cfbase::string_cell(m, "kCGColorSpaceExtendedLinearSRGB")
}

fn create_device_gray(m: &mut Machine) {
    let o = color_space(m, 1);
    m.ret_u32(o);
}

fn space_components(m: &mut Machine) {
    let (s,): (Id,) = m.args();
    let r = m.objc.host::<ColorSpaceData>(s).map(|c| c.components).unwrap_or(3);
    m.ret_u32(r);
}

fn cf_release_fn(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    if o != NIL {
        objc::release(m, o);
    }
}

fn cf_retain_fn(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    let r = if o != NIL { objc::retain(m, o) } else { NIL };
    m.ret_u32(r);
}

fn image_width(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = image_of(m, i).map(|d| d.width).unwrap_or(0);
    m.ret_u32(r);
}

fn image_height(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = image_of(m, i).map(|d| d.height).unwrap_or(0);
    m.ret_u32(r);
}

fn image_bpc(m: &mut Machine) {
    let (_i,): (Id,) = m.args();
    m.ret_u32(8);
}

fn image_pixel_bytes(d: &ImageData) -> u32 {
    match (d.gray, d.has_alpha) {
        (true, false) => 1,
        (true, true) => 2,
        _ => 4,
    }
}

fn image_bpp(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = image_of(m, i).map(|d| image_pixel_bytes(d) * 8).unwrap_or(32);
    m.ret_u32(r);
}

fn image_bpr(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = image_of(m, i).map(|d| d.width * image_pixel_bytes(d)).unwrap_or(0);
    m.ret_u32(r);
}

fn image_alpha_info(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let r = match image_of(m, i).map(|d| (d.gray, d.has_alpha)) {
        Some((_, true)) => 3,
        Some((true, false)) => 0,
        _ => 5,
    };
    m.ret_u32(r);
}

fn image_color_space(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    let gray = image_of(m, i).is_some_and(|d| d.gray);
    if m.fw.cg.rgb_space == NIL {
        let s = color_space(m, 3);
        m.objc.refcounts.remove(&s);
        m.fw.cg.rgb_space = s;
        let g = color_space(m, 1);
        m.objc.refcounts.remove(&g);
        m.fw.cg.gray_space = g;
    }
    let r = if gray { m.fw.cg.gray_space } else { m.fw.cg.rgb_space };
    m.ret_u32(r);
}

fn bitmap_context_create(m: &mut Machine) {
    let (data, w, h, bpc, bpr, space, info): (GuestPtr, u32, u32, u32, u32, Id, u32) = m.args();
    let components = if space == NIL { 0 } else { m.objc.host::<ColorSpaceData>(space).map(|c| c.components).unwrap_or(3) };
    let alpha_info = info & 0x1f;
    let byte_order = info & 0x7000;
    if bpc != 8 {
        m.crash(&format!("CGBitmapContextCreate with {bpc} bits per component is not supported"));
    }
    let mut ctx = ContextData {
        data,
        owned: false,
        width: w,
        height: h,
        bpr,
        components,
        alpha_info,
        little: byte_order == 0x2000,
        gstack: vec![GState::initial(components)],
        path: Vec::new(),
        current: None,
        space: NIL,
        clip: None,
        blend: 0,
        allows_antialias: true,
    };
    if components == 3 && alpha_info == 0 {
        m.ret_u32(0);
        return;
    }
    let bpp = ctx.bytes_per_pixel();
    if ctx.bpr == 0 {
        ctx.bpr = w * bpp;
    }
    if ctx.bpr < w * bpp {
        m.ret_u32(0);
        return;
    }
    if ctx.data == 0 {
        let size = ctx.bpr * h;
        let p = m.heap.alloc(size.max(1));
        m.mem_mut().fill(p, 0, size.max(1));
        ctx.data = p;
        ctx.owned = true;
    }
    if space != NIL {
        ctx.space = objc::retain(m, space);
    }
    let cls = objc::class_named(m, "CGContext");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ctx);
    m.ret_u32(o);
}

fn ctx_mut(m: &mut Machine, c: Id) -> &mut ContextData {
    if m.objc.host::<ContextData>(c).is_none() {
        m.crash(&format!("CGContext function on invalid context {c:#x}"));
    }
    m.objc.host_mut::<ContextData>(c).expect("context")
}

fn blend_pixel(m: &mut Machine, ctx: &ContextData, x: i32, y: i32, src: [f32; 4], cov: f32) {
    if x < 0 || y < 0 || x >= ctx.width as i32 || y >= ctx.height as i32 {
        return;
    }
    let row = ctx.height as i32 - 1 - y;
    let bpp = ctx.bytes_per_pixel();
    let addr = ctx.data + row as u32 * ctx.bpr + x as u32 * bpp;
    let clip = ctx.clip.as_ref().map(|c| c[y as usize * ctx.width as usize + x as usize] as f32 / 255.0).unwrap_or(1.0);
    if ctx.blend != 0 {
        let fmt = PixelFormat::of(ctx);
        let mut px = m.mem_mut().bytes_mut(addr, bpp);
        fmt.composite(&mut px, [src[0], src[1], src[2]], src[3].clamp(0.0, 1.0), (cov * clip).clamp(0.0, 1.0), ctx.blend);
        return;
    }
    let a = (src[3] * cov * clip).clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let mem = m.mem_mut();
    match bpp {
        1 if ctx.components == 0 => {
            let d = mem.read_u8(addr) as f32 / 255.0;
            mem.write_u8(addr, ((a + d * (1.0 - a)) * 255.0 + 0.5) as u8);
        }
        1 => {
            let lum = 0.299 * src[0] + 0.587 * src[1] + 0.114 * src[2];
            let d = mem.read_u8(addr) as f32 / 255.0;
            mem.write_u8(addr, ((lum * a + d * (1.0 - a)) * 255.0 + 0.5) as u8);
        }
        2 => {
            let lum = 0.299 * src[0] + 0.587 * src[1] + 0.114 * src[2];
            let dg = mem.read_u8(addr) as f32 / 255.0;
            let da = mem.read_u8(addr + 1) as f32 / 255.0;
            mem.write_u8(addr, ((lum * a + dg * (1.0 - a)) * 255.0 + 0.5) as u8);
            mem.write_u8(addr + 1, ((a + da * (1.0 - a)) * 255.0 + 0.5) as u8);
        }
        _ => {
            let l = ctx.layout();
            let premul = ctx.has_alpha() && matches!(ctx.alpha_info, 1 | 2 | 7);
            let mut d = [0f32; 4];
            for k in 0..4 {
                d[k] = mem.read_u8(addr + l[k] as u32) as f32 / 255.0;
            }
            let out_a = a + d[3] * (1.0 - a);
            let mut out = [0f32; 4];
            for k in 0..3 {
                out[k] = if premul {
                    src[k] * a + d[k] * (1.0 - a)
                } else if ctx.has_alpha() {
                    if out_a > 0.0 { (src[k] * a + d[k] * d[3] * (1.0 - a)) / out_a } else { 0.0 }
                } else {
                    src[k] * a + d[k] * (1.0 - a)
                };
            }
            out[3] = if ctx.has_alpha() { out_a } else { 1.0 };
            for k in 0..4 {
                mem.write_u8(addr + l[k] as u32, (out[k].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
    }
}

fn device_bbox(ctm: &Affine, r: Rect, w: u32, h: u32) -> (i32, i32, i32, i32) {
    let pts = [(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.min_x(), r.max_y()), (r.max_x(), r.max_y())];
    let mut minx = f32::MAX;
    let mut miny = f32::MAX;
    let mut maxx = f32::MIN;
    let mut maxy = f32::MIN;
    for (x, y) in pts {
        let (dx, dy) = ctm.apply(x, y);
        minx = minx.min(dx);
        maxx = maxx.max(dx);
        miny = miny.min(dy);
        maxy = maxy.max(dy);
    }
    (
        minx.floor().max(0.0) as i32,
        miny.floor().max(0.0) as i32,
        (maxx.ceil() as i32).min(w as i32),
        (maxy.ceil() as i32).min(h as i32),
    )
}

pub fn set_fill_rgba(m: &mut Machine, c: Id, rgba: [f32; 4]) {
    if let Some(ctx) = m.objc.host_mut::<ContextData>(c) {
        ctx.g_mut().fill = rgba;
    }
}

pub fn fill_rgba(m: &Machine, c: Id) -> Option<[f32; 4]> {
    m.objc.host::<ContextData>(c).map(|x| x.g().fill)
}

pub fn set_stroke_rgba(m: &mut Machine, c: Id, rgba: [f32; 4]) {
    if let Some(ctx) = m.objc.host_mut::<ContextData>(c) {
        ctx.g_mut().stroke = rgba;
    }
}

pub fn draw_text_line(m: &mut Machine, c: Id, text: &str, size: f32, bold: bool, origin: Point) {
    let Some((ctm, fill, alpha)) = m.objc.host::<ContextData>(c).map(|x| (x.g().ctm, x.g().fill, x.g().alpha)) else {
        return;
    };
    let scale = (ctm.a * ctm.d - ctm.b * ctm.c).abs().sqrt().max(0.01);
    let Some(r) = crate::uikit::text::render(text, size * scale, bold) else {
        return;
    };
    let snap = snapshot_ctx(m, c);
    let color = [fill[0], fill[1], fill[2], fill[3] * alpha];
    for j in 0..r.h {
        for i in 0..r.w {
            let a = r.alpha[j * r.w + i];
            if a == 0 {
                continue;
            }
            let (dx, dy) = ctm.apply(origin.x + (i as f32 + 0.5) / scale, origin.y + (j as f32 + 0.5) / scale);
            blend_pixel(m, &snap, dx.floor() as i32, dy.floor() as i32, color, a as f32 / 255.0);
        }
    }
}

struct PixelFormat {
    bpp: usize,
    components: u32,
    layout: [usize; 4],
    has_alpha: bool,
    premul: bool,
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    for v in out.iter_mut() {
        if n < 0.0 {
            *v = l + (*v - l) * l / (l - n);
        }
        if x > 1.0 {
            *v = l + (*v - l) * (1.0 - l) / (x - l);
        }
    }
    out
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|a, b| c[*a].total_cmp(&c[*b]));
    let (lo, mid, hi) = (idx[0], idx[1], idx[2]);
    let mut out = [0f32; 3];
    if c[hi] > c[lo] {
        out[mid] = (c[mid] - c[lo]) * s / (c[hi] - c[lo]);
        out[hi] = s;
    }
    out
}

fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 { b * 2.0 * s } else { let t = 2.0 * s - 1.0; b + t - b * t }
}

fn separable(mode: i32, b: f32, s: f32) -> f32 {
    match mode {
        1 => b * s,
        2 => b + s - b * s,
        3 => hard_light(s, b),
        4 => b.min(s),
        5 => b.max(s),
        6 => {
            if b <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        7 => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
        8 => {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }
        9 => hard_light(b, s),
        10 => (b - s).abs(),
        11 => b + s - 2.0 * b * s,
        _ => s,
    }
}

fn blend_colors(mode: i32, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        12 => set_lum(set_sat(s, sat(b)), lum(b)),
        13 => set_lum(set_sat(b, sat(s)), lum(b)),
        14 => set_lum(s, lum(b)),
        15 => set_lum(b, lum(s)),
        _ => [separable(mode, b[0], s[0]), separable(mode, b[1], s[1]), separable(mode, b[2], s[2])],
    }
}

fn composite_mode(mode: i32, s: [f32; 3], sa: f32, dp: [f32; 3], da: f32) -> ([f32; 3], f32) {
    let sp = [s[0] * sa, s[1] * sa, s[2] * sa];
    let pd = |fs: f32, fd: f32| -> ([f32; 3], f32) { ([0, 1, 2].map(|k| sp[k] * fs + dp[k] * fd), sa * fs + da * fd) };
    match mode {
        16 => ([0.0; 3], 0.0),
        17 => (sp, sa),
        18 => pd(da, 0.0),
        19 => pd(1.0 - da, 0.0),
        20 => pd(da, 1.0 - sa),
        21 => pd(1.0 - da, 1.0),
        22 => pd(0.0, sa),
        23 => pd(0.0, 1.0 - sa),
        24 => pd(1.0 - da, sa),
        25 => pd(1.0 - da, 1.0 - sa),
        26 => {
            let ra = (sa + da).min(1.0);
            ([0, 1, 2].map(|k| (ra - ((da - dp[k]) + (sa - sp[k]))).max(0.0)), ra)
        }
        27 => ([0, 1, 2].map(|k| (sp[k] + dp[k]).min(1.0)), (sa + da).min(1.0)),
        _ => {
            let d = if da > 0.0 { [dp[0] / da, dp[1] / da, dp[2] / da] } else { [0.0; 3] };
            let mixed = blend_colors(mode, d, s);
            let ra = sa + da * (1.0 - sa);
            ([0, 1, 2].map(|k| sa * (1.0 - da) * s[k] + sa * da * mixed[k] + (1.0 - sa) * dp[k]), ra)
        }
    }
}

impl PixelFormat {
    fn read_premul(&self, px: &[u8]) -> ([f32; 3], f32) {
        let f = |v: u8| v as f32 / 255.0;
        match (self.bpp, self.components) {
            (1, 0) => ([0.0; 3], f(px[0])),
            (1, _) => ([f(px[0]); 3], 1.0),
            (2, _) => ([f(px[0]); 3], f(px[1])),
            _ => {
                let l = self.layout;
                let a = if self.has_alpha { f(px[l[3]]) } else { 1.0 };
                let c = [f(px[l[0]]), f(px[l[1]]), f(px[l[2]])];
                if self.premul || !self.has_alpha { (c, a) } else { (c.map(|v| v * a), a) }
            }
        }
    }

    fn write_premul(&self, px: &mut [u8], c: [f32; 3], a: f32) {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        match (self.bpp, self.components) {
            (1, 0) => px[0] = q(a),
            (1, _) => px[0] = q(lum(c)),
            (2, _) => {
                px[0] = q(lum(c));
                px[1] = q(a);
            }
            _ => {
                let l = self.layout;
                let straight = self.has_alpha && !self.premul;
                for k in 0..3 {
                    px[l[k]] = q(if straight { if a > 0.0 { c[k] / a } else { 0.0 } } else { c[k] });
                }
                if self.has_alpha {
                    px[l[3]] = q(a);
                }
            }
        }
    }

    fn composite(&self, px: &mut [u8], s: [f32; 3], sa: f32, coverage: f32, mode: i32) {
        if coverage <= 0.0 {
            return;
        }
        let (dp, da) = self.read_premul(px);
        let (rp, ra) = composite_mode(mode, s, sa, dp, da);
        let out = [0, 1, 2].map(|k| dp[k] + (rp[k] - dp[k]) * coverage);
        let oa = da + (ra - da) * coverage;
        self.write_premul(px, out, oa);
    }

    fn of(c: &ContextData) -> Self {
        PixelFormat {
            bpp: c.bytes_per_pixel() as usize,
            components: c.components,
            layout: c.layout(),
            has_alpha: c.has_alpha(),
            premul: matches!(c.alpha_info, 1 | 2 | 7),
        }
    }

    #[inline]
    fn blend(&self, px: &mut [u8], s: [u8; 4]) {
        let a = s[3] as u32;
        if a == 0 {
            return;
        }
        let ia = 255 - a;
        let mix = |src: u32, dst: u8| ((src * a + dst as u32 * ia + 127) / 255) as u8;
        match (self.bpp, self.components) {
            (1, 0) => px[0] = (a + (px[0] as u32 * ia + 127) / 255) as u8,
            (1, _) => {
                let lum = (s[0] as u32 * 77 + s[1] as u32 * 150 + s[2] as u32 * 29) >> 8;
                px[0] = mix(lum, px[0]);
            }
            (2, _) => {
                let lum = (s[0] as u32 * 77 + s[1] as u32 * 150 + s[2] as u32 * 29) >> 8;
                px[0] = mix(lum, px[0]);
                px[1] = (a + (px[1] as u32 * ia + 127) / 255) as u8;
            }
            _ => {
                let l = self.layout;
                if !self.has_alpha || self.premul || px[l[3]] == 0 || a == 255 {
                    for k in 0..3 {
                        px[l[k]] = mix(s[k] as u32, px[l[k]]);
                    }
                    if self.has_alpha {
                        px[l[3]] = (a + (px[l[3]] as u32 * ia + 127) / 255) as u8;
                    } else {
                        px[l[3]] = 255;
                    }
                } else {
                    let da = px[l[3]] as u32;
                    let out_a = a + da * ia / 255;
                    for k in 0..3 {
                        let v = (s[k] as u32 * a + px[l[k]] as u32 * da * ia / 255) / out_a.max(1);
                        px[l[k]] = v.min(255) as u8;
                    }
                    px[l[3]] = out_a.min(255) as u8;
                }
            }
        }
    }
}

fn fetch(img: &ImageData, x: i32, y: i32) -> [u8; 4] {
    let x = x.clamp(0, img.width as i32 - 1) as usize;
    let y = y.clamp(0, img.height as i32 - 1) as usize;
    let o = (y * img.width as usize + x) * 4;
    let p = &img.rgba[o..o + 4];
    [p[0], p[1], p[2], if img.has_alpha { p[3] } else { 255 }]
}

fn fetch_bilinear(img: &ImageData, fx: f32, fy: f32) -> [u8; 4] {
    let x0 = fx.floor();
    let y0 = fy.floor();
    let tx = fx - x0;
    let ty = fy - y0;
    let (xi, yi) = (x0 as i32, y0 as i32);
    let p = [fetch(img, xi, yi), fetch(img, xi + 1, yi), fetch(img, xi, yi + 1), fetch(img, xi + 1, yi + 1)];
    let w = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
    let mut wa = [0f32; 4];
    let mut alpha = 0.0;
    for i in 0..4 {
        wa[i] = w[i] * p[i][3] as f32;
        alpha += wa[i];
    }
    let mut out = [0u8; 4];
    for k in 0..3 {
        let v: f32 = (0..4).map(|i| p[i][k] as f32 * wa[i]).sum::<f32>();
        out[k] = if alpha > 0.0 { (v / alpha).round().clamp(0.0, 255.0) as u8 } else { 0 };
    }
    out[3] = alpha.round().clamp(0.0, 255.0) as u8;
    out
}

fn draw_image(m: &mut Machine) {
    let (c, r, img): (Id, Rect, Id) = m.args();
    draw_image_in(m, c, r, img);
}

fn draw_tiled_image(m: &mut Machine) {
    let (c, r, img): (Id, Rect, Id) = m.args();
    let r = r.standardized();
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let (w, h, ctm, clip) = {
        let ctx = ctx_mut(m, c);
        (ctx.width as usize, ctx.height as usize, ctx.g().ctm, ctx.g().clip.clone())
    };
    let (mut x0, mut y0, mut x1, mut y1) = (0usize, 0usize, w, h);
    if let Some(mask) = clip {
        let (mut a, mut b, mut cx, mut d) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for y in 0..h {
            for x in 0..w {
                if mask[y * w + x] > 0 {
                    a = a.min(x);
                    b = b.min(y);
                    cx = cx.max(x + 1);
                    d = d.max(y + 1);
                }
            }
        }
        if a == usize::MAX {
            return;
        }
        (x0, y0, x1, y1) = (a, b, cx, d);
    }
    let Some(inv) = ctm.invert() else {
        return;
    };
    let pts = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| inv.apply(x as f32, y as f32));
    let ux0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let ux1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let uy0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let uy1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
    let i0 = ((ux0 - r.x) / r.w).floor() as i64;
    let i1 = ((ux1 - r.x) / r.w).ceil() as i64;
    let j0 = ((uy0 - r.y) / r.h).floor() as i64;
    let j1 = ((uy1 - r.y) / r.h).ceil() as i64;
    if (i1 - i0).saturating_mul(j1 - j0) > 4_000_000 {
        m.crash("CGContextDrawTiledImage: the tile is too small for the area to cover");
    }
    for j in j0..j1 {
        for i in i0..i1 {
            let t = Rect::new(r.x + i as f32 * r.w, r.y + j as f32 * r.h, r.w, r.h);
            draw_image_in(m, c, t, img);
        }
    }
}

fn begin_transparency_layer(m: &mut Machine) {
    let (c, _aux): (Id, Id) = m.args();
    begin_layer(m, c, None);
}

fn begin_transparency_layer_with_rect(m: &mut Machine) {
    let (c, r, _aux): (Id, Rect, Id) = m.args();
    let ctm = ctx_mut(m, c).g().ctm;
    let pts = rect_line(&ctm, r);
    let bounds = pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
    begin_layer(m, c, Some(bounds));
}

pub fn begin_transparency(m: &mut Machine, c: Id) {
    begin_layer(m, c, None);
}

fn begin_layer(m: &mut Machine, c: Id, bounds: Option<(f32, f32, f32, f32)>) {
    let (w, h) = {
        let ctx = ctx_mut(m, c);
        (ctx.width, ctx.height)
    };
    let size = (w * h * 4).max(4);
    let buffer = m.heap.alloc(size);
    m.mem_mut().fill(buffer, 0, size);
    let save = {
        let ctx = ctx_mut(m, c);
        let s = LayerSave {
            data: ctx.data,
            bpr: ctx.bpr,
            components: ctx.components,
            alpha_info: ctx.alpha_info,
            little: ctx.little,
            alpha: ctx.g().alpha,
            blend: ctx.g().blend,
            shadow: ctx.g().shadow,
            buffer,
            bounds,
        };
        ctx.data = buffer;
        ctx.bpr = w * 4;
        ctx.components = 3;
        ctx.alpha_info = 1;
        ctx.little = false;
        let g = ctx.g_mut();
        g.alpha = 1.0;
        g.blend = 0;
        g.shadow = None;
        s
    };
    m.fw.cg.layers.entry(c).or_default().push(save);
}

fn end_transparency_layer(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    end_transparency(m, c);
}

pub fn end_transparency(m: &mut Machine, c: Id) {
    let Some(save) = m.fw.cg.layers.get_mut(&c).and_then(|v| v.pop()) else {
        m.crash("CGContextEndTransparencyLayer without a matching CGContextBeginTransparencyLayer");
    };
    if save.shadow.is_some_and(|s| s.3[3] > 0.0) {
        m.crash("CGContextEndTransparencyLayer with a shadow set is not implemented");
    }
    let (w, h, clip) = {
        let ctx = ctx_mut(m, c);
        ctx.data = save.data;
        ctx.bpr = save.bpr;
        ctx.components = save.components;
        ctx.alpha_info = save.alpha_info;
        ctx.little = save.little;
        let g = ctx.g_mut();
        g.alpha = save.alpha;
        g.blend = save.blend;
        g.shadow = save.shadow;
        (ctx.width, ctx.height, ctx.g().clip.clone())
    };
    let fmt = PixelFormat::of(m.objc.host::<ContextData>(c).expect("context"));
    let layer = m.mem().bytes(save.buffer, w * h * 4).to_vec();
    for row in 0..h {
        for x in 0..w {
            let lo = (row * w + x) as usize * 4;
            let a = layer[lo + 3] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let dy = (h - 1 - row) as usize;
            if let Some((x0, y0, x1, y1)) = save.bounds {
                let (cx, cy) = (x as f32 + 0.5, dy as f32 + 0.5);
                if cx < x0 || cx > x1 || cy < y0 || cy > y1 {
                    continue;
                }
            }
            let cov = clip.as_ref().map(|k| k[dy * w as usize + x as usize] as f32 / 255.0).unwrap_or(1.0) * save.alpha;
            if cov <= 0.0 {
                continue;
            }
            let s = [layer[lo] as f32 / 255.0 / a, layer[lo + 1] as f32 / 255.0 / a, layer[lo + 2] as f32 / 255.0 / a];
            let addr = save.data + row * save.bpr + x * fmt.bpp as u32;
            let mut px = m.mem_mut().bytes_mut(addr, fmt.bpp as u32);
            fmt.composite(&mut px, s.map(|v| v.min(1.0)), a, cov, save.blend);
        }
    }
    m.heap.free(save.buffer);
}

pub fn new_bitmap_context(m: &mut Machine, w: u32, h: u32) -> Id {
    let size = (w * h * 4).max(4);
    let data = m.heap.alloc(size);
    m.mem_mut().fill(data, 0, size);
    let rgb = m.fw.cg.rgb_space;
    let space = if rgb != NIL { objc::retain(m, rgb) } else { NIL };
    let ctx = ContextData {
        data,
        owned: true,
        width: w,
        height: h,
        bpr: w * 4,
        components: 3,
        alpha_info: 1,
        little: false,
        gstack: vec![GState::initial(3)],
        path: Vec::new(),
        current: None,
        space,
        clip: None,
        blend: 0,
        allows_antialias: true,
    };
    let cls = objc::class_named(m, "CGContext");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ctx);
    o
}

pub fn set_ctm(m: &mut Machine, c: Id, ctm: Affine) {
    ctx_mut(m, c).g_mut().ctm = ctm;
}

pub fn ctm_of(m: &Machine, c: Id) -> Affine {
    m.objc.host::<ContextData>(c).map(|x| x.g().ctm).unwrap_or(Affine::IDENTITY)
}

pub fn is_context(m: &Machine, c: Id) -> bool {
    m.objc.host::<ContextData>(c).is_some()
}

pub fn push_gstate(m: &mut Machine, c: Id) {
    let ctx = ctx_mut(m, c);
    let top = ctx.g().clone();
    ctx.gstack.push(top);
}

pub fn pop_gstate(m: &mut Machine, c: Id) {
    let ctx = ctx_mut(m, c);
    if ctx.gstack.len() > 1 {
        ctx.gstack.pop();
    }
}

pub fn concat_ctm_with(m: &mut Machine, c: Id, t: Affine) {
    let g = ctx_mut(m, c).g_mut();
    g.ctm = t.concat(&g.ctm);
}

pub fn multiply_alpha(m: &mut Machine, c: Id, a: f32) {
    let g = ctx_mut(m, c).g_mut();
    g.alpha = (g.alpha * a).clamp(0.0, 1.0);
}

pub fn context_premultiplied_rgba(m: &Machine, c: Id) -> Option<(Vec<u8>, u32, u32)> {
    let x = m.objc.host::<ContextData>(c)?;
    if x.bytes_per_pixel() != 4 || x.components != 3 {
        return None;
    }
    let l = x.layout();
    let premul = matches!(x.alpha_info, 1 | 2 | 7);
    let alpha = x.has_alpha();
    let mut out = Vec::with_capacity((x.width * x.height * 4) as usize);
    for row in 0..x.height {
        let src = m.mem().bytes(x.data + row * x.bpr, x.width * 4);
        for p in src.as_chunks::<4>().0.iter() {
            let a = if alpha { p[l[3]] } else { 255 };
            let f = |v: u8| if premul { v } else { ((v as u32 * a as u32 + 127) / 255) as u8 };
            out.extend_from_slice(&[f(p[l[0]]), f(p[l[1]]), f(p[l[2]]), a]);
        }
    }
    Some((out, x.width, x.height))
}

pub fn image_from_context(m: &mut Machine, c: Id) -> Option<Id> {
    let (mut px, w, h) = context_premultiplied_rgba(m, c)?;
    for p in px.as_chunks_mut::<4>().0.iter_mut() {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for v in p.iter_mut().take(3) {
                *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let d = crate::uikit::png::Decoded { width: w, height: h, rgba: px, has_alpha: true, gray: false };
    Some(new_image(m, d))
}

pub fn draw_image_uikit(m: &mut Machine, c: Id, r: Rect, img: Id, alpha: f32) {
    let (old, old_alpha) = {
        let ctx = ctx_mut(m, c);
        (ctx.g().ctm, ctx.g().alpha)
    };
    let flip = Affine { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 2.0 * r.y + r.h };
    {
        let ctx = ctx_mut(m, c);
        ctx.g_mut().ctm = flip.concat(&old);
        ctx.g_mut().alpha = old_alpha * alpha;
    }
    draw_image_in(m, c, r, img);
    let ctx = ctx_mut(m, c);
    ctx.g_mut().ctm = old;
    ctx.g_mut().alpha = old_alpha;
}

pub fn fill_rect_rgba(m: &mut Machine, c: Id, r: Rect, rgba: [f32; 4]) {
    let ctx = ctx_mut(m, c);
    let ctm = ctx.g().ctm;
    let alpha = ctx.g().alpha;
    let poly: Vec<(f32, f32)> = [(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.max_x(), r.max_y()), (r.min_x(), r.max_y())]
        .iter()
        .map(|(x, y)| ctm.apply(*x, *y))
        .collect();
    fill_polys(m, c, &[poly], [rgba[0], rgba[1], rgba[2], rgba[3] * alpha]);
}

pub fn fill_polygon(m: &mut Machine, c: Id, pts: &[(f32, f32)], rgba: [f32; 4]) {
    let ctx = ctx_mut(m, c);
    let ctm = ctx.g().ctm;
    let alpha = ctx.g().alpha;
    let poly: Vec<(f32, f32)> = pts.iter().map(|(x, y)| ctm.apply(*x, *y)).collect();
    fill_polys(m, c, &[poly], [rgba[0], rgba[1], rgba[2], rgba[3] * alpha]);
}

pub fn draw_image_in(m: &mut Machine, c: Id, r: Rect, img: Id) {
    let Some(ctx) = m.objc.host::<ContextData>(c) else {
        m.crash("CGContextDrawImage on invalid context");
    };
    let (ctm, galpha, cw, ch, data, bpr) = (ctx.g().ctm, ctx.g().alpha, ctx.width, ctx.height, ctx.data, ctx.bpr);
    let clip = ctx.g().clip.clone();
    let mode = ctx.g().blend;
    let fmt = PixelFormat::of(ctx);
    let Some(image) = m.objc.host_data.remove(&img) else {
        return;
    };
    let Some(inv) = ctm.invert() else {
        m.objc.host_data.insert(img, image);
        return;
    };
    let Some(idata) = image.downcast_ref::<ImageData>() else {
        m.objc.host_data.insert(img, image);
        return;
    };
    let r = r.standardized();
    if r.w > 0.0 && r.h > 0.0 && idata.width > 0 && idata.height > 0 {
        let (x0, y0, x1, y1) = device_bbox(&ctm, r, cw, ch);
        let iw = idata.width as f32;
        let ih = idata.height as f32;
        let scale_x = (ctm.a * ctm.a + ctm.b * ctm.b).sqrt() * r.w / iw;
        let scale_y = (ctm.c * ctm.c + ctm.d * ctm.d).sqrt() * r.h / ih;
        let smooth = (scale_x - 1.0).abs() > 0.01 || (scale_y - 1.0).abs() > 0.01 || ctm.b != 0.0 || ctm.c != 0.0;
        let ga = (galpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        let mut buf = m.mem_mut().bytes_mut(data, bpr * ch);
        for dy in y0..y1 {
            let row = (ch as i32 - 1 - dy) as usize * bpr as usize;
            let (mut ux, mut uy) = inv.apply(x0 as f32 + 0.5, dy as f32 + 0.5);
            for dx in x0..x1 {
                if ux >= r.x && ux < r.x + r.w && uy >= r.y && uy < r.y + r.h {
                    let fx = (ux - r.x) / r.w * iw;
                    let fy = (r.y + r.h - uy) / r.h * ih;
                    let mut s = if smooth {
                        fetch_bilinear(idata, fx - 0.5, fy - 0.5)
                    } else {
                        fetch(idata, fx as i32, fy as i32)
                    };
                    if ga != 255 {
                        s[3] = ((s[3] as u32 * ga + 127) / 255) as u8;
                    }
                    if let Some(c) = &clip {
                        s[3] = ((s[3] as u32 * c[dy as usize * cw as usize + dx as usize] as u32 + 127) / 255) as u8;
                    }
                    let o = row + dx as usize * fmt.bpp;
                    if mode == 0 {
                        fmt.blend(&mut buf[o..o + fmt.bpp], s);
                    } else {
                        let f = |v: u8| v as f32 / 255.0;
                        fmt.composite(&mut buf[o..o + fmt.bpp], [f(s[0]), f(s[1]), f(s[2])], f(s[3]), 1.0, mode);
                    }
                }
                ux += inv.a;
                uy += inv.b;
            }
        }
    }
    m.objc.host_data.insert(img, image);
}

fn fill_rect(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    fill_rect_current(m, c, r);
}

pub fn fill_rect_current(m: &mut Machine, c: Id, r: Rect) {
    let ctx = ctx_mut(m, c);
    let mut poly = Vec::new();
    let ctm = ctx.g().ctm;
    for (x, y) in [(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.max_x(), r.max_y()), (r.min_x(), r.max_y())] {
        poly.push(ctm.apply(x, y));
    }
    let color = ctx.g().fill;
    let alpha = ctx.g().alpha;
    fill_polys(m, c, &[poly], [color[0], color[1], color[2], color[3] * alpha]);
}

fn clear_rect(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    let (ctm, w, h, data, bpr, bpp, clip) = {
        let ctx = ctx_mut(m, c);
        (ctx.g().ctm, ctx.width, ctx.height, ctx.data, ctx.bpr, ctx.bytes_per_pixel() as usize, ctx.g().clip.clone())
    };
    let (x0, y0, x1, y1) = device_bbox(&ctm, r, w, h);
    let Some(inv) = ctm.invert() else {
        return;
    };
    let mut buf = m.mem_mut().bytes_mut(data, bpr * h);
    for dy in y0..y1 {
        let row = (h as i32 - 1 - dy) as usize * bpr as usize;
        for dx in x0..x1 {
            let (ux, uy) = inv.apply(dx as f32 + 0.5, dy as f32 + 0.5);
            if r.contains(Point { x: ux, y: uy }) && clip.as_ref().is_none_or(|c| c[dy as usize * w as usize + dx as usize] >= 128) {
                let o = row + dx as usize * bpp;
                buf[o..o + bpp].fill(0);
            }
        }
    }
}

fn snapshot_ctx(m: &Machine, c: Id) -> ContextData {
    let x = m.objc.host::<ContextData>(c).expect("ctx");
    ContextData {
        data: x.data,
        owned: false,
        width: x.width,
        height: x.height,
        bpr: x.bpr,
        components: x.components,
        alpha_info: x.alpha_info,
        little: x.little,
        gstack: Vec::new(),
        path: Vec::new(),
        current: None,
        space: NIL,
        clip: x.g().clip.clone(),
        blend: x.g().blend,
        allows_antialias: x.allows_antialias,
    }
}

fn fill_polys(m: &mut Machine, c: Id, polys: &[Vec<(f32, f32)>], color: [f32; 4]) {
    fill_polys_rule(m, c, polys, color, false);
}

fn fill_polys_rule(m: &mut Machine, c: Id, polys: &[Vec<(f32, f32)>], color: [f32; 4], even_odd: bool) {
    if let Some((x0, y0, bw, bh, alpha)) = rasterize_rule(m, c, polys, even_odd) {
        paint_mask(m, c, x0, y0, bw, bh, &alpha, color);
    }
}

fn rasterize_rule(m: &Machine, c: Id, polys: &[Vec<(f32, f32)>], even_odd: bool) -> Option<(i32, i32, usize, usize, Vec<u8>)> {
    let snap = snapshot_ctx(m, c);
    let (w, h) = (snap.width as usize, snap.height as usize);
    let mut minx = f32::MAX;
    let mut miny = f32::MAX;
    let mut maxx = f32::MIN;
    let mut maxy = f32::MIN;
    for p in polys {
        for (x, y) in p {
            minx = minx.min(*x);
            miny = miny.min(*y);
            maxx = maxx.max(*x);
            maxy = maxy.max(*y);
        }
    }
    if minx > maxx {
        return None;
    }
    let x0 = minx.floor().max(0.0) as i32;
    let y0 = miny.floor().max(0.0) as i32;
    let x1 = (maxx.ceil() as i32 + 1).min(w as i32);
    let y1 = (maxy.ceil() as i32 + 1).min(h as i32);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let bw = (x1 - x0) as usize;
    let bh = (y1 - y0) as usize;
    let mut cov = Coverage::new(bw, bh);
    for p in polys {
        for i in 0..p.len() {
            let a = p[i];
            let b = p[(i + 1) % p.len()];
            cov.line(a.0 - x0 as f32, a.1 - y0 as f32, b.0 - x0 as f32, b.1 - y0 as f32);
        }
    }
    let mut mask = if even_odd { cov.finish_even_odd() } else { cov.finish() };
    let smooth = m.objc.host::<ContextData>(c).is_none_or(|d| d.allows_antialias && d.g().antialias);
    if !smooth {
        for v in mask.iter_mut() {
            *v = if *v >= 128 { 255 } else { 0 };
        }
    }
    Some((x0, y0, bw, bh, mask))
}

fn set_fill_color(m: &mut Machine) {
    let (c, comps): (Id, GuestPtr) = m.args();
    let n = ctx_mut(m, c).g().fill_comps;
    let v = read_components(m, comps, n);
    ctx_mut(m, c).g_mut().fill = v;
}

fn set_stroke_color(m: &mut Machine) {
    let (c, comps): (Id, GuestPtr) = m.args();
    let n = ctx_mut(m, c).g().stroke_comps;
    let v = read_components(m, comps, n);
    ctx_mut(m, c).g_mut().stroke = v;
}

fn read_components(m: &Machine, p: GuestPtr, n: u32) -> [f32; 4] {
    match n {
        0 => [0.0, 0.0, 0.0, m.mem().read_f32(p)],
        1 => {
            let g = m.mem().read_f32(p);
            [g, g, g, m.mem().read_f32(p + 4)]
        }
        _ => [m.mem().read_f32(p), m.mem().read_f32(p + 4), m.mem().read_f32(p + 8), m.mem().read_f32(p + 12)],
    }
}

fn space_comps(m: &Machine, space: Id) -> u32 {
    m.objc.host::<ColorSpaceData>(space).map(|s| s.components).unwrap_or(3)
}

fn set_stroke_color_space(m: &mut Machine) {
    let (c, space): (Id, Id) = m.args();
    let n = space_comps(m, space);
    ctx_mut(m, c).g_mut().stroke_comps = n;
}

fn set_fill_color_space(m: &mut Machine) {
    let (c, space): (Id, Id) = m.args();
    let n = space_comps(m, space);
    ctx_mut(m, c).g_mut().fill_comps = n;
}

fn set_line_width(m: &mut Machine) {
    let (c, w): (Id, f32) = m.args();
    ctx_mut(m, c).g_mut().line_width = w;
}

fn set_alpha(m: &mut Machine) {
    let (c, a): (Id, f32) = m.args();
    ctx_mut(m, c).g_mut().alpha = a.clamp(0.0, 1.0);
}

fn save_gstate(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let ctx = ctx_mut(m, c);
    let top = ctx.g().clone();
    ctx.gstack.push(top);
}

fn restore_gstate(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let ctx = ctx_mut(m, c);
    if ctx.gstack.len() > 1 {
        ctx.gstack.pop();
    }
}

fn translate_ctm(m: &mut Machine) {
    let (c, tx, ty): (Id, f32, f32) = m.args();
    let g = ctx_mut(m, c).g_mut();
    g.ctm = Affine::translate(tx, ty).concat(&g.ctm);
}

fn scale_ctm(m: &mut Machine) {
    let (c, sx, sy): (Id, f32, f32) = m.args();
    let g = ctx_mut(m, c).g_mut();
    g.ctm = Affine::scale(sx, sy).concat(&g.ctm);
}

fn rotate_ctm(m: &mut Machine) {
    let (c, a): (Id, f32) = m.args();
    let g = ctx_mut(m, c).g_mut();
    g.ctm = Affine::rotate(a).concat(&g.ctm);
}

fn concat_ctm(m: &mut Machine) {
    let (c, t): (Id, Affine) = m.args();
    let g = ctx_mut(m, c).g_mut();
    g.ctm = t.concat(&g.ctm);
}

fn is_path_empty(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let ctx = ctx_mut(m, c);
    let r = ctx.path.iter().all(|sp| sp.is_empty()) && ctx.current.is_none();
    m.ret_bool(r);
}

fn begin_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let ctx = ctx_mut(m, c);
    ctx.path.clear();
    ctx.current = None;
}

fn move_to(m: &mut Machine) {
    let (c, x, y): (Id, f32, f32) = m.args();
    let ctx = ctx_mut(m, c);
    let p = ctx.g().ctm.apply(x, y);
    ctx.path.push(vec![p]);
    ctx.current = Some((x, y));
}

fn line_to_user(ctx: &mut ContextData, x: f32, y: f32) {
    let p = ctx.g().ctm.apply(x, y);
    match ctx.path.last_mut() {
        Some(sp) => sp.push(p),
        None => ctx.path.push(vec![p]),
    }
    ctx.current = Some((x, y));
}

fn add_line_to(m: &mut Machine) {
    let (c, x, y): (Id, f32, f32) = m.args();
    line_to_user(ctx_mut(m, c), x, y);
}

fn add_rect(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    let ctx = ctx_mut(m, c);
    let ctm = ctx.g().ctm;
    let pts = vec![
        ctm.apply(r.min_x(), r.min_y()),
        ctm.apply(r.max_x(), r.min_y()),
        ctm.apply(r.max_x(), r.max_y()),
        ctm.apply(r.min_x(), r.max_y()),
    ];
    ctx.path.push(pts);
    ctx.current = Some((r.min_x(), r.min_y()));
}

fn arc_to_points(cur: (f32, f32), x1: f32, y1: f32, x2: f32, y2: f32, radius: f32) -> Vec<(f32, f32)> {
    let (x0, y0) = cur;
    let v1 = (x0 - x1, y0 - y1);
    let v2 = (x2 - x1, y2 - y1);
    let l1 = (v1.0 * v1.0 + v1.1 * v1.1).sqrt();
    let l2 = (v2.0 * v2.0 + v2.1 * v2.1).sqrt();
    if l1 < 1e-6 || l2 < 1e-6 || radius <= 0.0 {
        return vec![(x1, y1)];
    }
    let u1 = (v1.0 / l1, v1.1 / l1);
    let u2 = (v2.0 / l2, v2.1 / l2);
    let cos = (u1.0 * u2.0 + u1.1 * u2.1).clamp(-1.0, 1.0);
    let angle = cos.acos();
    if angle.abs() < 1e-4 || (std::f32::consts::PI - angle).abs() < 1e-4 {
        return vec![(x1, y1)];
    }
    let dist = radius / (angle / 2.0).tan();
    let t1 = (x1 + u1.0 * dist, y1 + u1.1 * dist);
    let t2 = (x1 + u2.0 * dist, y1 + u2.1 * dist);
    let bis = (u1.0 + u2.0, u1.1 + u2.1);
    let bl = (bis.0 * bis.0 + bis.1 * bis.1).sqrt();
    let cd = radius / (angle / 2.0).sin();
    let center = (x1 + bis.0 / bl * cd, y1 + bis.1 / bl * cd);
    let mut out = vec![t1];
    let a0 = (t1.1 - center.1).atan2(t1.0 - center.0);
    let mut a1 = (t2.1 - center.1).atan2(t2.0 - center.0);
    let cross = u1.0 * u2.1 - u1.1 * u2.0;
    if cross > 0.0 {
        while a1 > a0 {
            a1 -= 2.0 * std::f32::consts::PI;
        }
    } else {
        while a1 < a0 {
            a1 += 2.0 * std::f32::consts::PI;
        }
    }
    let steps = 12;
    for i in 1..=steps {
        let a = a0 + (a1 - a0) * i as f32 / steps as f32;
        out.push((center.0 + radius * a.cos(), center.1 + radius * a.sin()));
    }
    out
}

fn add_arc_to_point(m: &mut Machine) {
    let (c, x1, y1, x2, y2, radius): (Id, f32, f32, f32, f32, f32) = m.args();
    let ctx = ctx_mut(m, c);
    let cur = ctx.current.unwrap_or((x1, y1));
    for (x, y) in arc_to_points(cur, x1, y1, x2, y2, radius) {
        line_to_user(ctx, x, y);
    }
}

fn close_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let ctx = ctx_mut(m, c);
    if let Some(sp) = ctx.path.last_mut() {
        if let Some(first) = sp.first().copied() {
            if sp.len() > 1 && sp.last().copied() != Some(first) {
                sp.push(first);
            }
            let inv = ctx.g().ctm.invert().unwrap_or(Affine::IDENTITY);
            ctx.current = Some(inv.apply(first.0, first.1));
        }
    }
}

fn fill_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    fill_current_path(m, c, false);
}

fn eo_fill_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    fill_current_path(m, c, true);
}

fn fill_current_path(m: &mut Machine, c: Id, even_odd: bool) {
    let (polys, color) = {
        let ctx = ctx_mut(m, c);
        let polys = std::mem::take(&mut ctx.path);
        ctx.current = None;
        let f = ctx.g().fill;
        (polys, [f[0], f[1], f[2], f[3] * ctx.g().alpha])
    };
    fill_polys_rule(m, c, &polys, color, even_odd);
}

fn stroke_line_segments(m: &mut Machine) {
    let (c, pts, count): (Id, GuestPtr, u32) = m.args();
    let (ctm, lw, color) = {
        let ctx = ctx_mut(m, c);
        let s = ctx.g().stroke;
        (ctx.g().ctm, ctx.g().line_width, [s[0], s[1], s[2], s[3] * ctx.g().alpha])
    };
    let mut polys = Vec::new();
    for i in (0..count.saturating_sub(1)).step_by(2) {
        let a = Point::read(m.mem(), pts + i * 8);
        let b = Point::read(m.mem(), pts + i * 8 + 8);
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            continue;
        }
        let nx = -dy / len * lw / 2.0;
        let ny = dx / len * lw / 2.0;
        polys.push(vec![
            ctm.apply(a.x + nx, a.y + ny),
            ctm.apply(b.x + nx, b.y + ny),
            ctm.apply(b.x - nx, b.y - ny),
            ctm.apply(a.x - nx, a.y - ny),
        ]);
    }
    fill_polys(m, c, &polys, color);
}

fn context_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((data, owned, space)) = m.objc.host::<ContextData>(this).map(|c| (c.data, c.owned, c.space)) {
        if owned {
            m.heap.free(data);
        }
        objc::release(m, space);
    }
    free_object(m, this);
}

fn rect_fn(m: &mut Machine, f: fn(&Rect) -> f32) {
    let (r,): (Rect,) = m.args();
    m.ret_f32(f(&r.standardized()));
}

fn rect_get_height(m: &mut Machine) {
    rect_fn(m, |r| r.h)
}
fn rect_get_width(m: &mut Machine) {
    rect_fn(m, |r| r.w)
}
fn rect_get_mid_x(m: &mut Machine) {
    rect_fn(m, |r| r.x + r.w / 2.0)
}
fn rect_get_mid_y(m: &mut Machine) {
    rect_fn(m, |r| r.y + r.h / 2.0)
}
fn rect_get_min_x(m: &mut Machine) {
    rect_fn(m, |r| r.x)
}
fn rect_get_min_y(m: &mut Machine) {
    rect_fn(m, |r| r.y)
}
fn rect_get_max_x(m: &mut Machine) {
    rect_fn(m, |r| r.x + r.w)
}
fn rect_get_max_y(m: &mut Machine) {
    rect_fn(m, |r| r.y + r.h)
}

fn rect_inset(m: &mut Machine) {
    let (dest, (r, dx, dy)): (GuestPtr, (Rect, f32, f32)) = m.args_stret();
    let s = r.standardized();
    let out = Rect::new(s.x + dx, s.y + dy, s.w - 2.0 * dx, s.h - 2.0 * dy);
    let out = if out.w < 0.0 || out.h < 0.0 { Rect::new(f32::INFINITY, f32::INFINITY, 0.0, 0.0) } else { out };
    m.ret_struct(dest, out);
}

fn rect_offset(m: &mut Machine) {
    let (dest, (r, dx, dy)): (GuestPtr, (Rect, f32, f32)) = m.args_stret();
    let s = r.standardized();
    m.ret_struct(dest, Rect::new(s.x + dx, s.y + dy, s.w, s.h));
}

fn rect_contains_point(m: &mut Machine) {
    let (r, p): (Rect, Point) = m.args();
    m.ret_bool(r.contains(p));
}

fn rect_intersects(m: &mut Machine) {
    let (a, b): (Rect, Rect) = m.args();
    let r = a.min_x() < b.max_x() && b.min_x() < a.max_x() && a.min_y() < b.max_y() && b.min_y() < a.max_y();
    m.ret_bool(r);
}

fn affine_make_rotation(m: &mut Machine) {
    let (dest, (a,)): (GuestPtr, (f32,)) = m.args_stret();
    m.ret_struct(dest, Affine::rotate(a));
}

fn affine_make_scale(m: &mut Machine) {
    let (dest, (sx, sy)): (GuestPtr, (f32, f32)) = m.args_stret();
    m.ret_struct(dest, Affine::scale(sx, sy));
}

fn affine_make_translation(m: &mut Machine) {
    let (dest, (tx, ty)): (GuestPtr, (f32, f32)) = m.args_stret();
    m.ret_struct(dest, Affine::translate(tx, ty));
}

fn affine_scale(m: &mut Machine) {
    let (dest, (t, sx, sy)): (GuestPtr, (Affine, f32, f32)) = m.args_stret();
    m.ret_struct(dest, Affine::scale(sx, sy).concat(&t));
}

fn affine_rotate(m: &mut Machine) {
    let (dest, (t, a)): (GuestPtr, (Affine, f32)) = m.args_stret();
    m.ret_struct(dest, Affine::rotate(a).concat(&t));
}

fn affine_translate(m: &mut Machine) {
    let (dest, (t, tx, ty)): (GuestPtr, (Affine, f32, f32)) = m.args_stret();
    m.ret_struct(dest, Affine::translate(tx, ty).concat(&t));
}

fn affine_concat(m: &mut Machine) {
    let (dest, (a, b)): (GuestPtr, (Affine, Affine)) = m.args_stret();
    m.ret_struct(dest, a.concat(&b));
}

fn affine_identity(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(24);
    Affine::IDENTITY.write(m.mem_mut(), p);
    p
}

fn rect_zero(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(16);
    m.mem_mut().fill(p, 0, 16);
    p
}

fn rect_null(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(16);
    Rect::new(f32::INFINITY, f32::INFINITY, 0.0, 0.0).write(m.mem_mut(), p);
    p
}

const INFINITE_RECT: Rect = Rect { x: -f32::MAX / 2.0, y: -f32::MAX / 2.0, w: f32::MAX, h: f32::MAX };

fn rect_infinite(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(16);
    INFINITE_RECT.write(m.mem_mut(), p);
    p
}

fn point_zero(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    m.mem_mut().fill(p, 0, 8);
    p
}

fn global_alpha(m: &Machine, c: Id) -> f32 {
    m.objc.host::<ContextData>(c).map(|x| x.g().alpha).unwrap_or(1.0)
}

fn box_blur(buf: &mut [f32], w: usize, h: usize, k: usize) {
    let mut tmp = vec![0f32; buf.len()];
    let n = (2 * k + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let lo = x.saturating_sub(k);
            let hi = (x + k).min(w - 1);
            let s: f32 = buf[y * w + lo..=y * w + hi].iter().sum();
            tmp[y * w + x] = s / n;
        }
    }
    for x in 0..w {
        for y in 0..h {
            let lo = y.saturating_sub(k);
            let hi = (y + k).min(h - 1);
            let s: f32 = (lo..=hi).map(|yy| tmp[yy * w + x]).sum();
            buf[y * w + x] = s / n;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_mask(m: &mut Machine, c: Id, x0: i32, y0: i32, bw: usize, bh: usize, alpha: &[u8], color: [f32; 4]) {
    let snap = snapshot_ctx(m, c);
    let shadow = m.objc.host::<ContextData>(c).and_then(|x| x.g().shadow);
    if let Some((dx, dy, blur, sc)) = shadow {
        let galpha = global_alpha(m, c);
        if sc[3] > 0.0 {
            let r = (blur / 2.0).ceil().max(0.0) as usize;
            let pw = bw + 4 * r;
            let ph = bh + 4 * r;
            let pad = 2 * r;
            let mut buf = vec![0f32; pw * ph];
            for y in 0..bh {
                for x in 0..bw {
                    buf[(y + pad) * pw + x + pad] = alpha[y * bw + x] as f32 / 255.0;
                }
            }
            if r > 0 {
                let k = r.div_ceil(2).max(1);
                for _ in 0..3 {
                    box_blur(&mut buf, pw, ph, k);
                }
            }
            let ox = x0 - pad as i32 + dx.round() as i32;
            let oy = y0 - pad as i32 + dy.round() as i32;
            let col = [sc[0], sc[1], sc[2], sc[3] * galpha];
            for y in 0..ph {
                for x in 0..pw {
                    let a = buf[y * pw + x];
                    if a > 0.002 {
                        blend_pixel(m, &snap, ox + x as i32, oy + y as i32, col, a.min(1.0));
                    }
                }
            }
        }
    }
    for yy in 0..bh {
        for xx in 0..bw {
            let a = alpha[yy * bw + xx];
            if a > 0 {
                blend_pixel(m, &snap, x0 + xx as i32, y0 + yy as i32, color, a as f32 / 255.0);
            }
        }
    }
}

fn ctm_scale(t: &Affine) -> f32 {
    (t.a * t.d - t.b * t.c).abs().sqrt().max(1e-6)
}

fn disc(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    let n = 12;
    (0..n)
        .map(|i| {
            let a = -(i as f32) * std::f32::consts::TAU / n as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

fn join_polys(prev: (f32, f32), p: (f32, f32), next: (f32, f32), hw: f32, join: u32) -> Vec<Vec<(f32, f32)>> {
    if join == 1 {
        return vec![disc(p.0, p.1, hw)];
    }
    let d1 = (p.0 - prev.0, p.1 - prev.1);
    let d2 = (next.0 - p.0, next.1 - p.1);
    let l1 = (d1.0 * d1.0 + d1.1 * d1.1).sqrt();
    let l2 = (d2.0 * d2.0 + d2.1 * d2.1).sqrt();
    if l1 < 1e-6 || l2 < 1e-6 {
        return Vec::new();
    }
    let n1 = (-d1.1 / l1 * hw, d1.0 / l1 * hw);
    let n2 = (-d2.1 / l2 * hw, d2.0 / l2 * hw);
    let mut out = Vec::new();
    for s in [1.0f32, -1.0] {
        let a = (p.0 + n1.0 * s, p.1 + n1.1 * s);
        let b = (p.0 + n2.0 * s, p.1 + n2.1 * s);
        let mid = (n1.0 + n2.0, n1.1 + n2.1);
        let ml = (mid.0 * mid.0 + mid.1 * mid.1).sqrt();
        let cos_half = if ml > 1e-6 { (mid.0 * n1.0 + mid.1 * n1.1) / (ml * hw) } else { 0.0 };
        if join == 0 && cos_half > 0.1 {
            let len = hw / cos_half;
            let tip = (p.0 + mid.0 / ml * len * s, p.1 + mid.1 / ml * len * s);
            out.push(vec![p, a, tip, b]);
        } else {
            out.push(vec![p, a, b]);
        }
    }
    out
}

fn stroke_polys(lines: &[Vec<(f32, f32)>], width: f32, join: u32) -> Vec<Vec<(f32, f32)>> {
    let hw = (width / 2.0).max(0.5);
    let mut out = Vec::new();
    for line in lines {
        if line.len() == 1 {
            continue;
        }
        for i in 0..line.len() - 1 {
            let a = line[i];
            let b = line[i + 1];
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-6 {
                continue;
            }
            let nx = -dy / len * hw;
            let ny = dx / len * hw;
            out.push(vec![(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)]);
        }
        let closed = line.len() > 2 && line.first() == line.last();
        let joins = if closed { 0..line.len() - 1 } else { 1..line.len() - 1 };
        let n = line.len();
        for i in joins {
            let prev = if i == 0 { line[n - 2] } else { line[i - 1] };
            let next = line[i + 1];
            out.extend(join_polys(prev, line[i], next, hw, join));
        }
    }
    let mut fixed = Vec::with_capacity(out.len());
    for p in out {
        let area: f32 = (0..p.len()).map(|i| {
            let a = p[i];
            let b = p[(i + 1) % p.len()];
            a.0 * b.1 - b.0 * a.1
        }).sum();
        if area > 0.0 {
            fixed.push(p.into_iter().rev().collect());
        } else {
            fixed.push(p);
        }
    }
    fixed
}

fn stroke_device(m: &mut Machine, c: Id, lines: &[Vec<(f32, f32)>]) {
    let (lw, join, ctm, color) = {
        let ctx = ctx_mut(m, c);
        let s = ctx.g().stroke;
        (ctx.g().line_width, ctx.g().line_join, ctx.g().ctm, [s[0], s[1], s[2], s[3] * ctx.g().alpha])
    };
    let polys = stroke_polys(lines, lw * ctm_scale(&ctm), join);
    fill_polys(m, c, &polys, color);
}

fn affine_invert(m: &mut Machine) {
    let (dest, (t,)): (GuestPtr, (Affine,)) = m.args_stret();
    m.ret_struct(dest, t.invert().unwrap_or(t));
}

fn affine_equal(m: &mut Machine) {
    let (a, b): (Affine, Affine) = m.args();
    m.ret_bool(a == b);
}

fn affine_is_identity(m: &mut Machine) {
    let (t,): (Affine,) = m.args();
    m.ret_bool(t.is_identity());
}

fn null_rect() -> Rect {
    Rect::new(f32::INFINITY, f32::INFINITY, 0.0, 0.0)
}

fn is_null(r: &Rect) -> bool {
    r.x.is_infinite() || r.y.is_infinite()
}

fn rect_apply_affine(m: &mut Machine) {
    let (dest, (r, t)): (GuestPtr, (Rect, Affine)) = m.args_stret();
    if is_null(&r) {
        m.ret_struct(dest, r);
        return;
    }
    let s = r.standardized();
    let pts = [(s.min_x(), s.min_y()), (s.max_x(), s.min_y()), (s.min_x(), s.max_y()), (s.max_x(), s.max_y())].map(|(x, y)| t.apply(x, y));
    let minx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let maxx = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let miny = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
    m.ret_struct(dest, Rect::new(minx, miny, maxx - minx, maxy - miny));
}

fn rect_equal(m: &mut Machine) {
    let (a, b): (Rect, Rect) = m.args();
    let r = if is_null(&a) || is_null(&b) { is_null(&a) && is_null(&b) } else { a.standardized() == b.standardized() };
    m.ret_bool(r);
}

fn rect_intersection(m: &mut Machine) {
    let (dest, (a, b)): (GuestPtr, (Rect, Rect)) = m.args_stret();
    let out = if is_null(&a) || is_null(&b) {
        null_rect()
    } else {
        let (a, b) = (a.standardized(), b.standardized());
        let x0 = a.min_x().max(b.min_x());
        let y0 = a.min_y().max(b.min_y());
        let x1 = a.max_x().min(b.max_x());
        let y1 = a.max_y().min(b.max_y());
        if x1 < x0 || y1 < y0 { null_rect() } else { Rect::new(x0, y0, x1 - x0, y1 - y0) }
    };
    m.ret_struct(dest, out);
}

fn rect_union(m: &mut Machine) {
    let (dest, (a, b)): (GuestPtr, (Rect, Rect)) = m.args_stret();
    let out = if is_null(&a) {
        b
    } else if is_null(&b) {
        a
    } else {
        let (a, b) = (a.standardized(), b.standardized());
        let x0 = a.min_x().min(b.min_x());
        let y0 = a.min_y().min(b.min_y());
        let x1 = a.max_x().max(b.max_x());
        let y1 = a.max_y().max(b.max_y());
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    };
    m.ret_struct(dest, out);
}

fn rect_is_empty(m: &mut Machine) {
    let (r,): (Rect,) = m.args();
    m.ret_bool(is_null(&r) || r.w == 0.0 || r.h == 0.0);
}

fn rect_is_null(m: &mut Machine) {
    let (r,): (Rect,) = m.args();
    m.ret_bool(is_null(&r));
}

fn rect_is_infinite(m: &mut Machine) {
    let (r,): (Rect,) = m.args();
    m.ret_bool(r == INFINITE_RECT);
}

fn color_number_of_components(m: &mut Machine) {
    let (_color,): (Id,) = m.args();
    m.ret_u32(4);
}

fn color_get_space(m: &mut Machine) {
    let (_color,): (Id,) = m.args();
    let r = color_space(m, 3);
    m.ret_u32(r);
}

fn space_model(m: &mut Machine) {
    let (space,): (Id,) = m.args();
    let n = space_comps(m, space);
    m.ret_i32(match n {
        1 => 0,
        3 => 1,
        4 => 2,
        _ => -1,
    });
}

fn set_rgb_fill(m: &mut Machine) {
    let (c, r, g, b, a): (Id, f32, f32, f32, f32) = m.args();
    ctx_mut(m, c).g_mut().fill = [r, g, b, a];
}

fn set_rgb_stroke(m: &mut Machine) {
    let (c, r, g, b, a): (Id, f32, f32, f32, f32) = m.args();
    ctx_mut(m, c).g_mut().stroke = [r, g, b, a];
}

fn set_gray_fill(m: &mut Machine) {
    let (c, g, a): (Id, f32, f32) = m.args();
    ctx_mut(m, c).g_mut().fill = [g, g, g, a];
}

fn set_gray_stroke(m: &mut Machine) {
    let (c, g, a): (Id, f32, f32) = m.args();
    ctx_mut(m, c).g_mut().stroke = [g, g, g, a];
}

fn color_rgba(m: &Machine, color: Id) -> [f32; 4] {
    let k = crate::uikit::color::color_of(m, color);
    [k.r, k.g, k.b, k.a]
}

fn set_fill_with_color(m: &mut Machine) {
    let (c, color): (Id, Id) = m.args();
    if color == NIL {
        return;
    }
    let v = color_rgba(m, color);
    ctx_mut(m, c).g_mut().fill = v;
}

fn set_stroke_with_color(m: &mut Machine) {
    let (c, color): (Id, Id) = m.args();
    if color == NIL {
        return;
    }
    let v = color_rgba(m, color);
    ctx_mut(m, c).g_mut().stroke = v;
}

fn set_shadow_with_color(m: &mut Machine) {
    let (c, dx, dy, blur, color): (Id, f32, f32, f32, Id) = m.args();
    let v = if color == NIL { None } else { Some((dx, dy, blur.max(0.0), color_rgba(m, color))) };
    ctx_mut(m, c).g_mut().shadow = v;
}

fn set_shadow(m: &mut Machine) {
    let (c, dx, dy, blur): (Id, f32, f32, f32) = m.args();
    ctx_mut(m, c).g_mut().shadow = Some((dx, dy, blur.max(0.0), [0.0, 0.0, 0.0, 1.0 / 3.0]));
}

fn add_arc(m: &mut Machine) {
    let (c, x, y, r, a0, a1, clockwise): (Id, f32, f32, f32, f32, f32, i32) = m.args();
    let ctx = ctx_mut(m, c);
    let tau = std::f32::consts::TAU;
    let mut delta = a1 - a0;
    if clockwise != 0 {
        while delta > 0.0 {
            delta -= tau;
        }
        delta = delta.max(-tau);
    } else {
        while delta < 0.0 {
            delta += tau;
        }
        delta = delta.min(tau);
    }
    let start = (x + r * a0.cos(), y + r * a0.sin());
    if ctx.current.is_some() {
        line_to_user(ctx, start.0, start.1);
    } else {
        let p = ctx.g().ctm.apply(start.0, start.1);
        ctx.path.push(vec![p]);
        ctx.current = Some(start);
    }
    let steps = ((delta.abs() / (std::f32::consts::PI / 24.0)).ceil() as usize).max(2);
    for i in 1..=steps {
        let a = a0 + delta * i as f32 / steps as f32;
        line_to_user(ctx, x + r * a.cos(), y + r * a.sin());
    }
}

fn add_curve(m: &mut Machine) {
    let (c, x1, y1, x2, y2, x, y): (Id, f32, f32, f32, f32, f32, f32) = m.args();
    let ctx = ctx_mut(m, c);
    let (x0, y0) = ctx.current.unwrap_or((x1, y1));
    let n = 20;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1.0 - t;
        let px = mt * mt * mt * x0 + 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t * x;
        let py = mt * mt * mt * y0 + 3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t * y;
        line_to_user(ctx, px, py);
    }
}

fn add_quad_curve(m: &mut Machine) {
    let (c, cx, cy, x, y): (Id, f32, f32, f32, f32) = m.args();
    let ctx = ctx_mut(m, c);
    let (x0, y0) = ctx.current.unwrap_or((cx, cy));
    let n = 16;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1.0 - t;
        line_to_user(ctx, mt * mt * x0 + 2.0 * mt * t * cx + t * t * x, mt * mt * y0 + 2.0 * mt * t * cy + t * t * y);
    }
}

fn ellipse_points(r: Rect) -> Vec<(f32, f32)> {
    let r = r.standardized();
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let n = 64;
    let mut v: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / n as f32;
            (cx + r.w / 2.0 * a.cos(), cy + r.h / 2.0 * a.sin())
        })
        .collect();
    v.push(v[0]);
    v
}

fn add_ellipse(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    let ctx = ctx_mut(m, c);
    let ctm = ctx.g().ctm;
    let pts = ellipse_points(r);
    let first = pts[0];
    ctx.path.push(pts.iter().map(|(x, y)| ctm.apply(*x, *y)).collect());
    ctx.current = Some(first);
}

pub fn fill_ellipse_rgba(m: &mut Machine, c: Id, r: Rect, rgba: [f32; 4]) {
    let (ctm, alpha) = {
        let ctx = ctx_mut(m, c);
        (ctx.g().ctm, ctx.g().alpha)
    };
    let poly: Vec<(f32, f32)> = ellipse_points(r).iter().map(|(x, y)| ctm.apply(*x, *y)).collect();
    fill_polys(m, c, &[poly], [rgba[0], rgba[1], rgba[2], rgba[3] * alpha]);
}

fn fill_ellipse(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    let (ctm, color) = {
        let ctx = ctx_mut(m, c);
        let f = ctx.g().fill;
        (ctx.g().ctm, [f[0], f[1], f[2], f[3] * ctx.g().alpha])
    };
    let poly: Vec<(f32, f32)> = ellipse_points(r).iter().map(|(x, y)| ctm.apply(*x, *y)).collect();
    fill_polys(m, c, &[poly], color);
}

fn stroke_ellipse(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    let ctm = ctx_mut(m, c).g().ctm;
    let line: Vec<(f32, f32)> = ellipse_points(r).iter().map(|(x, y)| ctm.apply(*x, *y)).collect();
    stroke_device(m, c, &[line]);
}

fn rect_line(ctm: &Affine, r: Rect) -> Vec<(f32, f32)> {
    let r = r.standardized();
    [(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.max_x(), r.max_y()), (r.min_x(), r.max_y()), (r.min_x(), r.min_y())].iter().map(|(x, y)| ctm.apply(*x, *y)).collect()
}

fn stroke_rect(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    let ctm = ctx_mut(m, c).g().ctm;
    stroke_device(m, c, &[rect_line(&ctm, r)]);
}

fn stroke_rect_with_width(m: &mut Machine) {
    let (c, r, w): (Id, Rect, f32) = m.args();
    let (ctm, old) = {
        let ctx = ctx_mut(m, c);
        let old = ctx.g().line_width;
        ctx.g_mut().line_width = w;
        (ctx.g().ctm, old)
    };
    stroke_device(m, c, &[rect_line(&ctm, r)]);
    ctx_mut(m, c).g_mut().line_width = old;
}

fn take_path(m: &mut Machine, c: Id) -> Vec<Vec<(f32, f32)>> {
    let ctx = ctx_mut(m, c);
    ctx.current = None;
    std::mem::take(&mut ctx.path)
}

fn stroke_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let lines = take_path(m, c);
    stroke_device(m, c, &lines);
}

fn draw_path(m: &mut Machine) {
    let (c, mode): (Id, u32) = m.args();
    let lines = take_path(m, c);
    if matches!(mode, 0 | 1 | 3 | 4) {
        let color = {
            let ctx = ctx_mut(m, c);
            let f = ctx.g().fill;
            [f[0], f[1], f[2], f[3] * ctx.g().alpha]
        };
        fill_polys_rule(m, c, &lines, color, mode == 1 || mode == 4);
    }
    if matches!(mode, 2..=4) {
        stroke_device(m, c, &lines);
    }
}

fn clip_with(m: &mut Machine, c: Id, polys: &[Vec<(f32, f32)>]) {
    clip_with_rule(m, c, polys, false);
}

fn clip_with_rule(m: &mut Machine, c: Id, polys: &[Vec<(f32, f32)>], even_odd: bool) {
    let (w, h) = {
        let ctx = ctx_mut(m, c);
        (ctx.width as usize, ctx.height as usize)
    };
    let mut mask = vec![0u8; w * h];
    if let Some((x0, y0, bw, bh, a)) = rasterize_rule(m, c, polys, even_odd) {
        for yy in 0..bh {
            for xx in 0..bw {
                let (x, y) = (x0 as usize + xx, y0 as usize + yy);
                if x < w && y < h {
                    mask[y * w + x] = a[yy * bw + xx];
                }
            }
        }
    }
    let ctx = ctx_mut(m, c);
    if let Some(old) = &ctx.g().clip {
        for (v, o) in mask.iter_mut().zip(old.iter()) {
            *v = ((*v as u32 * *o as u32 + 127) / 255) as u8;
        }
    }
    ctx.g_mut().clip = Some(std::rc::Rc::new(mask));
}

fn clip_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let polys = take_path(m, c);
    clip_with(m, c, &polys);
}

fn eo_clip_path(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let polys = take_path(m, c);
    clip_with_rule(m, c, &polys, true);
}

fn clip_to_rect(m: &mut Machine) {
    let (c, r): (Id, Rect) = m.args();
    clip_context_to_rect(m, c, r);
}

pub fn clip_context_to_rect(m: &mut Machine, c: Id, r: Rect) {
    let ctm = ctx_mut(m, c).g().ctm;
    let mut line = rect_line(&ctm, r);
    line.pop();
    clip_with(m, c, &[line]);
}

fn clip_bounding_box(m: &mut Machine) {
    let (dest, (c,)): (GuestPtr, (Id,)) = m.args_stret();
    let (w, h, ctm, clip) = {
        let ctx = ctx_mut(m, c);
        (ctx.width as usize, ctx.height as usize, ctx.g().ctm, ctx.g().clip.clone())
    };
    let (mut x0, mut y0, mut x1, mut y1) = (0usize, 0usize, w, h);
    if let Some(mask) = clip {
        let (mut a, mut b, mut cx, mut d) = (usize::MAX, usize::MAX, 0usize, 0usize);
        for y in 0..h {
            for x in 0..w {
                if mask[y * w + x] > 0 {
                    a = a.min(x);
                    b = b.min(y);
                    cx = cx.max(x + 1);
                    d = d.max(y + 1);
                }
            }
        }
        if a == usize::MAX {
            m.ret_struct(dest, null_rect());
            return;
        }
        (x0, y0, x1, y1) = (a, b, cx, d);
    }
    let inv = ctm.invert().unwrap_or(Affine::IDENTITY);
    let pts = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| inv.apply(x as f32, y as f32));
    let minx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let maxx = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let miny = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
    m.ret_struct(dest, Rect::new(minx, miny, maxx - minx, maxy - miny));
}

fn get_ctm(m: &mut Machine) {
    let (dest, (c,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = ctx_mut(m, c).g().ctm;
    m.ret_struct(dest, t);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct GradientData {
    stops: Vec<(f32, [f32; 4])>,
}

fn gradient_create(m: &mut Machine) {
    let (space, comps, locs, count): (Id, GuestPtr, GuestPtr, u32) = m.args();
    let n = space_comps(m, space);
    let per = n + 1;
    let mut stops = Vec::new();
    for i in 0..count {
        let base = comps + i * per * 4;
        let v: Vec<f32> = (0..per).map(|k| m.mem().read_f32(base + k * 4)).collect();
        let rgba = match n {
            1 => [v[0], v[0], v[0], v[1]],
            3 => [v[0], v[1], v[2], v[3]],
            _ => m.crash(&format!("CGGradientCreateWithColorComponents with a {n}-component color space is not implemented yet")),
        };
        let loc = if locs == 0 { if count > 1 { i as f32 / (count - 1) as f32 } else { 0.0 } } else { m.mem().read_f32(locs + i * 4) };
        stops.push((loc, rgba));
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cls = objc::class_named(m, "CGGradient");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, GradientData { stops });
    m.ret_u32(o);
}

fn gradient_color(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let Some(first) = stops.first() else { return [0.0; 4] };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let f = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 1.0 };
            let mut out = [0f32; 4];
            for k in 0..4 {
                out[k] = a.1[k] + (b.1[k] - a.1[k]) * f;
            }
            return out;
        }
    }
    stops.last().map(|s| s.1).unwrap_or([0.0; 4])
}

fn paint_gradient(m: &mut Machine, c: Id, g: Id, f: &dyn Fn(f32, f32) -> Option<f32>) {
    let Some(stops) = m.objc.host::<GradientData>(g).map(|d| d.stops.clone()) else {
        return;
    };
    paint_colors(m, c, &|t| gradient_color(&stops, t), f);
}

fn paint_colors(m: &mut Machine, c: Id, color: &dyn Fn(f32) -> [f32; 4], f: &dyn Fn(f32, f32) -> Option<f32>) {
    let snap = snapshot_ctx(m, c);
    let (ctm, alpha) = {
        let ctx = ctx_mut(m, c);
        (ctx.g().ctm, ctx.g().alpha)
    };
    let Some(inv) = ctm.invert() else { return };
    for y in 0..snap.height as i32 {
        for x in 0..snap.width as i32 {
            if snap.clip.as_ref().is_some_and(|k| k[y as usize * snap.width as usize + x as usize] == 0) {
                continue;
            }
            let (ux, uy) = inv.apply(x as f32 + 0.5, y as f32 + 0.5);
            if let Some(t) = f(ux, uy) {
                let col = color(t.clamp(0.0, 1.0));
                blend_pixel(m, &snap, x, y, [col[0], col[1], col[2], col[3] * alpha], 1.0);
            }
        }
    }
}

fn axial_param(s: Point, e: Point, options: u32) -> Option<impl Fn(f32, f32) -> Option<f32>> {
    let (dx, dy) = (e.x - s.x, e.y - s.y);
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 {
        return None;
    }
    Some(move |x: f32, y: f32| {
        let t = ((x - s.x) * dx + (y - s.y) * dy) / len2;
        if (t < 0.0 && options & 1 == 0) || (t > 1.0 && options & 2 == 0) {
            None
        } else {
            Some(t)
        }
    })
}

fn radial_param(c0: Point, r0: f32, c1: Point, r1: f32, options: u32) -> impl Fn(f32, f32) -> Option<f32> {
    let (cdx, cdy, dr) = (c1.x - c0.x, c1.y - c0.y, r1 - r0);
    let a = cdx * cdx + cdy * cdy - dr * dr;
    move |x: f32, y: f32| {
        let (px, py) = (x - c0.x, y - c0.y);
        let b = px * cdx + py * cdy + r0 * dr;
        let cc = px * px + py * py - r0 * r0;
        let t = if a.abs() < 1e-6 {
            if b.abs() < 1e-6 {
                return None;
            }
            cc / (2.0 * b)
        } else {
            let disc = b * b - a * cc;
            if disc < 0.0 {
                return None;
            }
            let sq = disc.sqrt();
            let t1 = (b + sq) / a;
            let t2 = (b - sq) / a;
            let (hi, lo) = if t1 > t2 { (t1, t2) } else { (t2, t1) };
            if r0 + hi * dr >= 0.0 {
                hi
            } else if r0 + lo * dr >= 0.0 {
                lo
            } else {
                return None;
            }
        };
        if (t < 0.0 && options & 1 == 0) || (t > 1.0 && options & 2 == 0) {
            None
        } else {
            Some(t)
        }
    }
}

fn draw_linear_gradient(m: &mut Machine) {
    let (c, g, s, e, options): (Id, Id, Point, Point, u32) = m.args();
    if let Some(f) = axial_param(s, e, options) {
        paint_gradient(m, c, g, &f);
    }
}

fn draw_radial_gradient(m: &mut Machine) {
    let (c, g, c0, r0, c1, r1, options): (Id, Id, Point, f32, Point, f32, u32) = m.args();
    let f = radial_param(c0, r0, c1, r1, options);
    paint_gradient(m, c, g, &f);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FunctionData {
    info: GuestPtr,
    domain: Option<(f32, f32)>,
    range: Vec<(f32, f32)>,
    outputs: u32,
    evaluate: GuestPtr,
    release: GuestPtr,
}

fn function_create(m: &mut Machine) {
    let (info, din, domain, dout, range, callbacks): (GuestPtr, u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if callbacks == 0 {
        m.ret_u32(NIL);
        return;
    }
    if din > 1 {
        m.crash(&format!("CGFunctionCreate with a {din}-dimensional domain is not implemented yet"));
    }
    let version = m.mem().read_u32(callbacks);
    if version != 0 {
        m.crash(&format!("CGFunctionCallbacks version {version} is not implemented yet"));
    }
    let evaluate = m.mem().read_u32(callbacks + 4);
    let release = m.mem().read_u32(callbacks + 8);
    let domain = if domain == 0 || din == 0 { None } else { Some((m.mem().read_f32(domain), m.mem().read_f32(domain + 4))) };
    let range: Vec<(f32, f32)> = if range == 0 { Vec::new() } else { (0..dout).map(|i| (m.mem().read_f32(range + i * 8), m.mem().read_f32(range + i * 8 + 4))).collect() };
    let cls = objc::class_named(m, "CGFunction");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, FunctionData { info, domain, range, outputs: dout, evaluate, release });
    m.ret_u32(o);
}

fn function_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((info, release)) = m.objc.host::<FunctionData>(this).map(|d| (d.info, d.release)) {
        if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum ShadingGeometry {
    Axial { start: (f32, f32), end: (f32, f32) },
    Radial { start: (f32, f32), r0: f32, end: (f32, f32), r1: f32 },
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ShadingData {
    components: u32,
    function: Id,
    geometry: ShadingGeometry,
    options: u32,
}

fn new_shading(m: &mut Machine, space: Id, function: Id, geometry: ShadingGeometry, extend_start: bool, extend_end: bool) -> Id {
    if function == NIL || m.objc.host::<FunctionData>(function).is_none() {
        return NIL;
    }
    let components = space_comps(m, space);
    objc::retain(m, function);
    let cls = objc::class_named(m, "CGShading");
    let o = alloc_object(m, cls);
    let options = u32::from(extend_start) | (u32::from(extend_end) << 1);
    m.objc.set_host(o, ShadingData { components, function, geometry, options });
    o
}

fn shading_create_axial(m: &mut Machine) {
    let (space, s, e, function, extend_start, extend_end): (Id, Point, Point, Id, bool, bool) = m.args();
    let r = new_shading(m, space, function, ShadingGeometry::Axial { start: (s.x, s.y), end: (e.x, e.y) }, extend_start, extend_end);
    m.ret_u32(r);
}

fn shading_create_radial(m: &mut Machine) {
    let (space, s, r0, e, r1, function, extend_start, extend_end): (Id, Point, f32, Point, f32, Id, bool, bool) = m.args();
    let r = new_shading(m, space, function, ShadingGeometry::Radial { start: (s.x, s.y), r0, end: (e.x, e.y), r1 }, extend_start, extend_end);
    m.ret_u32(r);
}

fn shading_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(f) = m.objc.host::<ShadingData>(this).map(|d| d.function) {
        objc::release(m, f);
    }
    free_object(m, this);
}

const SHADING_SAMPLES: u32 = 256;

fn sample_function(m: &mut Machine, function: Id, components: u32) -> Vec<[f32; 4]> {
    let Some((info, domain, range, outputs, evaluate)) = m.objc.host::<FunctionData>(function).map(|d| (d.info, d.domain, d.range.clone(), d.outputs, d.evaluate)) else {
        return Vec::new();
    };
    if components != 1 && components != 3 {
        m.crash(&format!("CGContextDrawShading with a {components}-component color space is not implemented yet"));
    }
    let (d0, d1) = domain.unwrap_or((0.0, 1.0));
    let slots = outputs.max(components + 1);
    let input = m.heap.alloc(4);
    let output = m.heap.alloc(slots * 4);
    let mut table = Vec::with_capacity(SHADING_SAMPLES as usize);
    for i in 0..SHADING_SAMPLES {
        let t = i as f32 / (SHADING_SAMPLES - 1) as f32;
        m.mem_mut().write_f32(input, d0 + (d1 - d0) * t);
        for k in 0..slots {
            m.mem_mut().write_f32(output + k * 4, 0.0);
        }
        if evaluate != 0 {
            m.call_guest(evaluate, &[info, input, output]);
        }
        let v: Vec<f32> = (0..slots)
            .map(|k| {
                let x = m.mem().read_f32(output + k * 4);
                match range.get(k as usize) {
                    Some(&(lo, hi)) => x.clamp(lo.min(hi), hi.max(lo)),
                    None => x,
                }
            })
            .collect();
        let alpha = if outputs > components { v[components as usize] } else { 1.0 };
        table.push(if components == 1 { [v[0], v[0], v[0], alpha] } else { [v[0], v[1], v[2], alpha] });
    }
    m.heap.free(input);
    m.heap.free(output);
    table
}

fn draw_shading(m: &mut Machine) {
    let (c, sh): (Id, Id) = m.args();
    let Some((components, function, geometry, options)) = m.objc.host::<ShadingData>(sh).map(|d| (d.components, d.function, d.geometry, d.options)) else {
        return;
    };
    let table = sample_function(m, function, components);
    if table.is_empty() {
        return;
    }
    let last = (table.len() - 1) as f32;
    let color = |t: f32| table[(t * last).round() as usize];
    let pt = |p: (f32, f32)| Point { x: p.0, y: p.1 };
    match geometry {
        ShadingGeometry::Axial { start, end } => {
            if let Some(f) = axial_param(pt(start), pt(end), options) {
                paint_colors(m, c, &color, &f);
            }
        }
        ShadingGeometry::Radial { start, r0, end, r1 } => {
            let f = radial_param(pt(start), r0, pt(end), r1, options);
            paint_colors(m, c, &color, &f);
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProviderData {
    data: GuestPtr,
    size: u32,
    info: GuestPtr,
    release: GuestPtr,
    cfdata: Id,
}

fn provider_bytes(m: &Machine, p: Id) -> Option<Vec<u8>> {
    let d = m.objc.host::<ProviderData>(p)?;
    Some(m.mem().bytes(d.data, d.size).to_vec())
}

fn provider_create_with_data(m: &mut Machine) {
    let (info, data, size, release): (GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    let cls = objc::class_named(m, "CGDataProvider");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ProviderData { data, size, info, release, cfdata: NIL });
    m.ret_u32(o);
}

fn provider_create_with_cfdata(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let d = objc::retain(m, d);
    let (data, size) = crate::foundation::data::ptr_len(m, d);
    let cls = objc::class_named(m, "CGDataProvider");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ProviderData { data, size, info: 0, release: 0, cfdata: d });
    m.ret_u32(o);
}

fn provider_from_nsdata(m: &mut Machine, d: Id) -> Id {
    if d == NIL {
        return NIL;
    }
    let d = objc::retain(m, d);
    let (data, size) = crate::foundation::data::ptr_len(m, d);
    let cls = objc::class_named(m, "CGDataProvider");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ProviderData { data, size, info: 0, release: 0, cfdata: d });
    o
}

fn provider_create_with_url(m: &mut Machine) {
    let (url,): (Id,) = m.args();
    let d = if url == NIL { NIL } else { objc::msg_class(m, "NSData", "dataWithContentsOfURL:", &[url]) };
    let o = provider_from_nsdata(m, d);
    m.ret_u32(o);
}

fn provider_create_with_filename(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let path = if name == 0 { NIL } else { objc::msg_class(m, "NSString", "stringWithUTF8String:", &[name]) };
    let d = if path == NIL { NIL } else { objc::msg_class(m, "NSData", "dataWithContentsOfFile:", &[path]) };
    let o = provider_from_nsdata(m, d);
    m.ret_u32(o);
}

fn provider_create_sequential(m: &mut Machine) {
    let (info, callbacks): (GuestPtr, GuestPtr) = m.args();
    if callbacks == 0 {
        m.ret_u32(NIL);
        return;
    }
    let get_bytes = m.mem().read_u32(callbacks + 4);
    let release_info = m.mem().read_u32(callbacks + 16);
    let chunk = 1u32 << 16;
    let buf = m.heap.alloc(chunk);
    let mut bytes = Vec::new();
    if get_bytes != 0 {
        loop {
            let n = m.call_guest(get_bytes, &[info, buf, chunk]).0.min(chunk);
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(m.mem().bytes(buf, n));
            if bytes.len() > 512 << 20 {
                m.crash("CGDataProviderCreateSequential: the stream is larger than 512 MB");
            }
        }
    }
    m.heap.free(buf);
    let d = crate::foundation::data::new_data(m, &bytes);
    let (data, size) = crate::foundation::data::ptr_len(m, d);
    let cls = objc::class_named(m, "CGDataProvider");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ProviderData { data, size, info, release: release_info, cfdata: d });
    m.ret_u32(o);
}

fn image_from_provider(m: &mut Machine, what: &str) {
    let (p, decode, _interpolate, _intent): (Id, GuestPtr, u32, u32) = m.args();
    if decode != 0 {
        m.crash(&format!("{what} with a decode array is not implemented"));
    }
    let Some(bytes) = provider_bytes(m, p) else {
        m.ret_u32(NIL);
        return;
    };
    let r = match crate::uikit::image::decode_image(&bytes) {
        Ok(d) => new_image(m, d),
        Err(_) => NIL,
    };
    m.ret_u32(r);
}

fn image_create_with_png_provider(m: &mut Machine) {
    image_from_provider(m, "CGImageCreateWithPNGDataProvider");
}

fn image_create_with_jpeg_provider(m: &mut Machine) {
    image_from_provider(m, "CGImageCreateWithJPEGDataProvider");
}

fn provider_copy_data(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let r = match provider_bytes(m, p) {
        Some(b) => crate::foundation::data::new_data(m, &b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn image_pixel_data(d: &ImageData) -> Vec<u8> {
    let n = image_pixel_bytes(d) as usize;
    let mut out = Vec::with_capacity(d.width as usize * d.height as usize * n);
    for p in d.rgba.as_chunks::<4>().0.iter() {
        match (d.gray, d.has_alpha) {
            (true, false) => out.push(p[0]),
            (true, true) => out.extend_from_slice(&[p[0], p[3]]),
            (false, true) => out.extend_from_slice(p),
            (false, false) => out.extend_from_slice(&[p[0], p[1], p[2], 255]),
        }
    }
    out
}

fn image_get_data_provider(m: &mut Machine) {
    let (i,): (Id,) = m.args();
    if let Some(p) = m.fw.cg.image_providers.get(&i).copied() {
        m.ret_u32(p);
        return;
    }
    let Some(bytes) = image_of(m, i).map(image_pixel_data) else {
        m.ret_u32(NIL);
        return;
    };
    let d = crate::foundation::data::new_data(m, &bytes);
    let (data, size) = crate::foundation::data::ptr_len(m, d);
    let cls = objc::class_named(m, "CGDataProvider");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, ProviderData { data, size, info: 0, release: 0, cfdata: d });
    m.fw.cg.image_providers.insert(i, o);
    m.ret_u32(o);
}

fn image_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.fw.cg.image_providers.remove(&this) {
        objc::release(m, p);
    }
    crate::uikit::ext_take::<ImageRendering>(m, this);
    free_object(m, this);
}

fn provider_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((data, size, info, release, cfdata)) = m.objc.host::<ProviderData>(this).map(|d| (d.data, d.size, d.info, d.release, d.cfdata)) {
        if release != 0 {
            m.call_guest(release, &[info, data, size]);
        }
        objc::release(m, cfdata);
    }
    free_object(m, this);
}

#[allow(clippy::too_many_arguments)]
fn convert_pixels(m: &mut Machine, bytes: &[u8], w: u32, h: u32, bpc: u32, bpp: u32, bpr: u32, comps: u32, info: u32) -> crate::uikit::png::Decoded {
    if bpc != 8 {
        m.crash(&format!("CGImageCreate with {bpc} bits per component is not implemented yet"));
    }
    let alpha_info = info & 0x1f;
    let little = matches!(info & 0x7000, 0x1000 | 0x2000);
    let px = (bpp / 8) as usize;
    let first = matches!(alpha_info, 2 | 4 | 6);
    let has_alpha = matches!(alpha_info, 1..=4 | 7);
    let premul = matches!(alpha_info, 1 | 2);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let o = y * bpr as usize + x * px;
            let Some(p) = bytes.get(o..o + px) else {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            };
            let p: Vec<u8> = if little { p.iter().rev().copied().collect() } else { p.to_vec() };
            let (r, g, b, a) = match (comps, px) {
                (3, 4) => {
                    let (c, a) = if first { ([p[1], p[2], p[3]], p[0]) } else { ([p[0], p[1], p[2]], p[3]) };
                    (c[0], c[1], c[2], if has_alpha { a } else { 255 })
                }
                (3, 3) => (p[0], p[1], p[2], 255),
                (1, 1) => (p[0], p[0], p[0], 255),
                (1, 2) => {
                    let (g, a) = if first { (p[1], p[0]) } else { (p[0], p[1]) };
                    (g, g, g, if has_alpha { a } else { 255 })
                }
                (0, 1) => (0, 0, 0, p[0]),
                _ => m.crash(&format!("CGImageCreate with {comps} color components at {bpp} bits per pixel is not implemented yet")),
            };
            let un = |v: u8| if premul && a != 0 && a != 255 { ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8 } else { v };
            rgba.extend_from_slice(&[un(r), un(g), un(b), a]);
        }
    }
    crate::uikit::png::Decoded { width: w, height: h, rgba, has_alpha: has_alpha || comps == 0, gray: comps == 1 }
}

fn image_create(m: &mut Machine) {
    let (w, h, bpc, bpp, bpr, space, info, provider, decode, interp, intent): (u32, u32, u32, u32, u32, Id, u32, Id, GuestPtr, u32, u32) = m.args();
    if decode != 0 {
        m.crash("CGImageCreate with a decode array is not implemented yet");
    }
    let Some(bytes) = provider_bytes(m, provider) else {
        m.ret_u32(NIL);
        return;
    };
    let comps = if space == NIL { 0 } else { space_comps(m, space) };
    let d = convert_pixels(m, &bytes, w, h, bpc, bpp, bpr, comps, info);
    let r = new_image(m, d);
    *crate::uikit::ext::<ImageRendering>(m, r) = ImageRendering { set: true, interpolate: interp & 0xff != 0, intent };
    m.ret_u32(r);
}

fn image_create_in_rect(m: &mut Machine) {
    let (img, r): (Id, Rect) = m.args();
    let Some((iw, ih, src, has_alpha, gray)) = image_of(m, img).map(|d| (d.width, d.height, d.rgba.clone(), d.has_alpha, d.gray)) else {
        m.ret_u32(NIL);
        return;
    };
    let r = r.standardized();
    let x0 = r.x.floor().max(0.0) as u32;
    let y0 = r.y.floor().max(0.0) as u32;
    let x1 = (r.max_x().ceil() as u32).min(iw);
    let y1 = (r.max_y().ceil() as u32).min(ih);
    if x1 <= x0 || y1 <= y0 {
        m.ret_u32(NIL);
        return;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in y0..y1 {
        let o = ((y * iw + x0) * 4) as usize;
        rgba.extend_from_slice(&src[o..o + (w * 4) as usize]);
    }
    let o = new_image(m, crate::uikit::png::Decoded { width: w, height: h, rgba, has_alpha, gray });
    m.ret_u32(o);
}

fn image_create_copy(m: &mut Machine) {
    let (img,): (Id,) = m.args();
    let Some(d) = image_of(m, img).map(|d| crate::uikit::png::Decoded { width: d.width, height: d.height, rgba: d.rgba.clone(), has_alpha: d.has_alpha, gray: d.gray }) else {
        m.ret_u32(NIL);
        return;
    };
    let o = new_image(m, d);
    m.ret_u32(o);
}

fn image_create_with_mask(m: &mut Machine) {
    let (img, mask): (Id, Id) = m.args();
    let Some((w, h, mut rgba, gray)) = image_of(m, img).map(|d| (d.width, d.height, d.rgba.clone(), d.gray)) else {
        m.ret_u32(NIL);
        return;
    };
    let Some((mw, mh, mpx)) = image_of(m, mask).map(|d| (d.width, d.height, d.rgba.clone())) else {
        m.ret_u32(NIL);
        return;
    };
    if mw == 0 || mh == 0 {
        m.ret_u32(NIL);
        return;
    }
    for y in 0..h {
        let my = (y as u64 * mh as u64 / h.max(1) as u64) as u32;
        for x in 0..w {
            let mx = (x as u64 * mw as u64 / w.max(1) as u64) as u32;
            let mo = ((my * mw + mx) * 4) as usize;
            let s = (0.299 * mpx[mo] as f32 + 0.587 * mpx[mo + 1] as f32 + 0.114 * mpx[mo + 2] as f32) / 255.0;
            let o = ((y * w + x) * 4 + 3) as usize;
            rgba[o] = (rgba[o] as f32 * (1.0 - s) + 0.5) as u8;
        }
    }
    let o = new_image(m, crate::uikit::png::Decoded { width: w, height: h, rgba, has_alpha: true, gray });
    m.ret_u32(o);
}

fn bitmap_context_create_image(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    if let Some(img) = image_from_context(m, c) {
        m.ret_u32(img);
        return;
    }
    let Some((data, w, h, bpr, comps, info)) = m.objc.host::<ContextData>(c).map(|x| (x.data, x.width, x.height, x.bpr, x.components, x.alpha_info | if x.little { 0x2000 } else { 0 })) else {
        m.ret_u32(NIL);
        return;
    };
    let bpp = m.objc.host::<ContextData>(c).map(|x| x.bytes_per_pixel() * 8).unwrap_or(8);
    let bytes = m.mem().bytes(data, bpr * h).to_vec();
    let d = convert_pixels(m, &bytes, w, h, 8, bpp, bpr, comps, info);
    let r = new_image(m, d);
    m.ret_u32(r);
}

fn bitmap_context_get_data(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = m.objc.host::<ContextData>(c).map(|x| x.data).unwrap_or(0);
    m.ret_u32(r);
}

fn bitmap_context_get_width(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = m.objc.host::<ContextData>(c).map(|x| x.width).unwrap_or(0);
    m.ret_u32(r);
}

fn bitmap_context_get_height(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = m.objc.host::<ContextData>(c).map(|x| x.height).unwrap_or(0);
    m.ret_u32(r);
}

fn bitmap_context_get_bpr(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = m.objc.host::<ContextData>(c).map(|x| x.bpr).unwrap_or(0);
    m.ret_u32(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LayerData {
    ctx: Id,
    w: f32,
    h: f32,
}

fn layer_create(m: &mut Machine) {
    let (c, w, h, _aux): (Id, f32, f32, Id) = m.args();
    if m.objc.host::<ContextData>(c).is_none() || w <= 0.0 || h <= 0.0 {
        m.ret_u32(NIL);
        return;
    }
    let ctx = new_bitmap_context(m, w.ceil() as u32, h.ceil() as u32);
    let cls = objc::class_named(m, "CGLayer");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, LayerData { ctx, w, h });
    m.ret_u32(o);
}

fn layer_get_context(m: &mut Machine) {
    let (l,): (Id,) = m.args();
    let r = m.objc.host::<LayerData>(l).map(|d| d.ctx).unwrap_or(NIL);
    m.ret_u32(r);
}

fn layer_get_size(m: &mut Machine) {
    let (dest, (l,)): (GuestPtr, (Id,)) = m.args_stret();
    let (w, h) = m.objc.host::<LayerData>(l).map(|d| (d.w, d.h)).unwrap_or((0.0, 0.0));
    m.mem_mut().write_f32(dest, w);
    m.mem_mut().write_f32(dest + 4, h);
}

fn draw_layer(m: &mut Machine, c: Id, r: Rect, l: Id) {
    let Some(lctx) = m.objc.host::<LayerData>(l).map(|d| d.ctx) else { return };
    let Some(img) = image_from_context(m, lctx) else { return };
    draw_image_in(m, c, r, img);
    objc::release(m, img);
}

fn draw_layer_at_point(m: &mut Machine) {
    let (c, p, l): (Id, Point, Id) = m.args();
    let (w, h) = m.objc.host::<LayerData>(l).map(|d| (d.w, d.h)).unwrap_or((0.0, 0.0));
    draw_layer(m, c, Rect::new(p.x, p.y, w, h), l);
}

fn draw_layer_in_rect(m: &mut Machine) {
    let (c, r, l): (Id, Rect, Id) = m.args();
    draw_layer(m, c, r, l);
}

fn layer_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(ctx) = m.objc.host::<LayerData>(this).map(|d| d.ctx) {
        objc::release(m, ctx);
    }
    free_object(m, this);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FontFile {
    bytes: Vec<u8>,
}

pub fn font_bytes(m: &Machine, f: Id) -> Option<Vec<u8>> {
    m.objc.host::<FontFile>(f).map(|x| x.bytes.clone())
}

pub fn face_name(face: &ttf_parser::Face, id: u16) -> Option<String> {
    face.names().into_iter().filter(|n| n.name_id == id).find_map(|n| n.to_string())
}

fn font_copy_full_name(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let name = with_face(m, f, |x| face_name(x, ttf_parser::name_id::FULL_NAME).or_else(|| face_name(x, ttf_parser::name_id::POST_SCRIPT_NAME))).flatten();
    let r = match name {
        Some(n) => crate::foundation::string::new_string(m, &n),
        None => NIL,
    };
    m.ret_u32(r);
}

pub fn text_matrix(m: &Machine, c: Id) -> Affine {
    m.objc.host::<ContextData>(c).map(|x| x.g().text_matrix).unwrap_or(Affine::IDENTITY)
}

pub fn text_position(m: &Machine, c: Id) -> (f32, f32) {
    m.objc.host::<ContextData>(c).map(|x| (x.g().text_matrix.tx, x.g().text_matrix.ty)).unwrap_or((0.0, 0.0))
}

pub fn fill_glyph_run(m: &mut Machine, c: Id, bytes: &[u8], size: f32, glyphs: &[(u16, f32, f32)], origin: (f32, f32), color: [f32; 4]) {
    let Ok(face) = ttf_parser::Face::parse(bytes, 0) else {
        return;
    };
    let (tm, ctm, galpha) = {
        let ctx = ctx_mut(m, c);
        let g = ctx.g();
        (g.text_matrix, g.ctm, g.alpha)
    };
    let scale = size / face.units_per_em().max(1) as f32;
    let mut out = GlyphOutline { t: Affine::IDENTITY, polys: Vec::new(), cur: Vec::new() };
    for (g, x, y) in glyphs {
        let mut pen = tm;
        pen.tx = origin.0 + x * tm.a + y * tm.c;
        pen.ty = origin.1 + x * tm.b + y * tm.d;
        out.t = Affine::scale(scale, scale).concat(&pen).concat(&ctm);
        face.outline_glyph(ttf_parser::GlyphId(*g), &mut out);
        out.finish();
    }
    fill_polys(m, c, &out.polys, [color[0], color[1], color[2], color[3] * galpha]);
}

pub fn new_font(m: &mut Machine, bytes: Vec<u8>) -> Id {
    if ttf_parser::Face::parse(&bytes, 0).is_err() {
        return NIL;
    }
    let cls = objc::class_named(m, "CGFont");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, FontFile { bytes });
    o
}

fn font_create_with_provider(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let r = match provider_bytes(m, p) {
        Some(b) => new_font(m, b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn font_create_with_name(m: &mut Machine) {
    let (name,): (Id,) = m.args();
    let n = crate::foundation::string::to_rust(m, name);
    let bold = n.contains("Bold") || n.contains("Black") || n.contains("Heavy");
    let r = match crate::uikit::text::font_data(bold) {
        Some(b) => new_font(m, b.to_vec()),
        None => NIL,
    };
    m.ret_u32(r);
}

fn with_face<R>(m: &Machine, f: Id, op: impl FnOnce(&ttf_parser::Face) -> R) -> Option<R> {
    let bytes = &m.objc.host::<FontFile>(f)?.bytes;
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    Some(op(&face))
}

fn font_units_per_em(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.units_per_em() as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn font_ascent(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.ascender() as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn font_descent(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.descender() as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn font_leading(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.line_gap() as i32).unwrap_or(0);
    m.ret_i32(r);
}

fn font_number_of_glyphs(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.number_of_glyphs() as u32).unwrap_or(0);
    m.ret_u32(r);
}

fn font_glyph_advances(m: &mut Machine) {
    let (f, glyphs, count, out): (Id, GuestPtr, u32, GuestPtr) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let Some(adv) = with_face(m, f, |x| ids.iter().map(|g| x.glyph_hor_advance(ttf_parser::GlyphId(*g)).unwrap_or(0) as i32).collect::<Vec<i32>>()) else {
        m.ret_bool(false);
        return;
    };
    for (i, a) in adv.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, *a as u32);
    }
    m.ret_bool(true);
}

fn font_glyph_bboxes(m: &mut Machine) {
    let (f, glyphs, count, out): (Id, GuestPtr, u32, GuestPtr) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let Some(boxes) = with_face(m, f, |x| {
        ids.iter()
            .map(|g| match x.glyph_bounding_box(ttf_parser::GlyphId(*g)) {
                Some(b) => Rect::new(b.x_min as f32, b.y_min as f32, (b.x_max - b.x_min) as f32, (b.y_max - b.y_min) as f32),
                None => Rect::new(0.0, 0.0, 0.0, 0.0),
            })
            .collect::<Vec<Rect>>()
    }) else {
        m.ret_bool(false);
        return;
    };
    for (i, r) in boxes.iter().enumerate() {
        r.write(m.mem_mut(), out + i as u32 * 16);
    }
    m.ret_bool(true);
}

fn font_copy_table(m: &mut Machine) {
    let (f, tag): (Id, u32) = m.args();
    let bytes = with_face(m, f, |x| x.raw_face().table(ttf_parser::Tag(tag)).map(|t| t.to_vec())).flatten();
    let r = match bytes {
        Some(b) => crate::foundation::data::new_data(m, &b),
        None => NIL,
    };
    m.ret_u32(r);
}

fn table_tags(bytes: &[u8]) -> Option<Vec<u32>> {
    let be32 = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let base = if be32(0)? == u32::from_be_bytes(*b"ttcf") { be32(12)? as usize } else { 0 };
    let count = bytes.get(base + 4..base + 6).map(|b| u16::from_be_bytes([b[0], b[1]]))? as usize;
    (0..count).map(|i| be32(base + 12 + i * 16)).collect()
}

fn font_copy_table_tags(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let tags = m.objc.host::<FontFile>(f).and_then(|x| table_tags(&x.bytes));
    let r = match tags {
        Some(t) => crate::foundation::array::new_array_with_callbacks(m, false, &t, crate::foundation::array::ItemCallbacks { retain: 0, release: 0, equal: 0 }),
        None => NIL,
    };
    m.ret_u32(r);
}

fn set_font(m: &mut Machine) {
    let (c, f): (Id, Id) = m.args();
    let f = objc::retain(m, f);
    let (old, shared) = {
        let ctx = ctx_mut(m, c);
        let old = std::mem::replace(&mut ctx.g_mut().font, f);
        let shared = ctx.gstack.iter().any(|g| g.font == old);
        (old, shared)
    };
    if !shared {
        objc::release(m, old);
    }
}

fn select_font(m: &mut Machine) {
    let (c, name, size, encoding): (Id, GuestPtr, f32, u32) = m.args();
    if encoding > 1 {
        m.crash(&format!("CGContextSelectFont with text encoding {encoding} is not valid"));
    }
    let n = if name == 0 { String::new() } else { m.mem().cstr(name).to_string() };
    let bold = n.contains("Bold") || n.contains("Black") || n.contains("Heavy");
    let Some(bytes) = crate::uikit::text::font_data(bold) else {
        m.crash(&format!("CGContextSelectFont({n}): no system font file is available on this computer"));
    };
    let f = new_font(m, bytes.to_vec());
    let (old, shared) = {
        let ctx = ctx_mut(m, c);
        let g = ctx.g_mut();
        g.font_size = size;
        let old = std::mem::replace(&mut g.font, f);
        let shared = ctx.gstack.iter().any(|g| g.font == old);
        (old, shared)
    };
    if !shared {
        objc::release(m, old);
    }
}

fn set_font_size(m: &mut Machine) {
    let (c, s): (Id, f32) = m.args();
    ctx_mut(m, c).g_mut().font_size = s;
}

fn set_character_spacing(m: &mut Machine) {
    let (c, s): (Id, f32) = m.args();
    ctx_mut(m, c).g_mut().char_spacing = s;
}

fn set_text_matrix(m: &mut Machine) {
    let (c, t): (Id, Affine) = m.args();
    ctx_mut(m, c).g_mut().text_matrix = t;
}

fn get_text_matrix(m: &mut Machine) {
    let (dest, (c,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = ctx_mut(m, c).g().text_matrix;
    m.ret_struct(dest, t);
}

fn set_text_position(m: &mut Machine) {
    let (c, x, y): (Id, f32, f32) = m.args();
    let g = ctx_mut(m, c).g_mut();
    g.text_matrix.tx = x;
    g.text_matrix.ty = y;
}

fn get_text_position(m: &mut Machine) {
    let (dest, (c,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = ctx_mut(m, c).g().text_matrix;
    m.ret_struct(dest, Point { x: t.tx, y: t.ty });
}

fn set_text_mode(m: &mut Machine) {
    let (c, mode): (Id, u32) = m.args();
    if mode > 3 {
        m.crash(&format!("CGContextSetTextDrawingMode({mode}): text clipping modes are not implemented yet"));
    }
    ctx_mut(m, c).g_mut().text_mode = mode;
}

struct GlyphOutline {
    t: Affine,
    polys: Vec<Vec<(f32, f32)>>,
    cur: Vec<(f32, f32)>,
}

impl GlyphOutline {
    fn finish(&mut self) {
        if self.cur.len() > 1 {
            let first = self.cur[0];
            if self.cur.last().copied() != Some(first) {
                self.cur.push(first);
            }
            self.polys.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
    fn last(&self) -> (f32, f32) {
        self.cur.last().copied().unwrap_or((0.0, 0.0))
    }
}

impl ttf_parser::OutlineBuilder for GlyphOutline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push(self.t.apply(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.t.apply(x, y);
        self.cur.push(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let s = self.last();
        let c = self.t.apply(x1, y1);
        let p = self.t.apply(x, y);
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let mt = 1.0 - t;
            self.cur.push((mt * mt * s.0 + 2.0 * mt * t * c.0 + t * t * p.0, mt * mt * s.1 + 2.0 * mt * t * c.1 + t * t * p.1));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.last();
        let c1 = self.t.apply(x1, y1);
        let c2 = self.t.apply(x2, y2);
        let p = self.t.apply(x, y);
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let mt = 1.0 - t;
            self.cur.push((
                mt * mt * mt * s.0 + 3.0 * mt * mt * t * c1.0 + 3.0 * mt * t * t * c2.0 + t * t * t * p.0,
                mt * mt * mt * s.1 + 3.0 * mt * mt * t * c1.1 + 3.0 * mt * t * t * c2.1 + t * t * t * p.1,
            ));
        }
    }
    fn close(&mut self) {
        self.finish();
    }
}

fn show_glyphs_at_positions(m: &mut Machine) {
    let (c, glyphs, positions, count): (Id, GuestPtr, GuestPtr, u32) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let pos: Vec<(f32, f32)> = (0..count).map(|i| (m.mem().read_f32(positions + i * 8), m.mem().read_f32(positions + i * 8 + 4))).collect();
    let tm = ctx_mut(m, c).g().text_matrix;
    for (g, (x, y)) in ids.iter().zip(pos) {
        let mut t = tm;
        t.tx = tm.tx + x * tm.a + y * tm.c;
        t.ty = tm.ty + x * tm.b + y * tm.d;
        ctx_mut(m, c).g_mut().text_matrix = t;
        draw_glyphs(m, c, &[*g]);
    }
    ctx_mut(m, c).g_mut().text_matrix = tm;
}

fn show_glyphs_with_advances(m: &mut Machine) {
    let (c, glyphs, advances, count): (Id, GuestPtr, GuestPtr, u32) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    let adv: Vec<(f32, f32)> = (0..count).map(|i| (m.mem().read_f32(advances + i * 8), m.mem().read_f32(advances + i * 8 + 4))).collect();
    let mut tm = ctx_mut(m, c).g().text_matrix;
    for (g, (dx, dy)) in ids.iter().zip(adv) {
        ctx_mut(m, c).g_mut().text_matrix = tm;
        draw_glyphs(m, c, &[*g]);
        tm.tx += dx * tm.a + dy * tm.c;
        tm.ty += dx * tm.b + dy * tm.d;
    }
    ctx_mut(m, c).g_mut().text_matrix = tm;
}

fn draw_glyphs(m: &mut Machine, c: Id, glyphs: &[u16]) {
    let (font, size, tm, spacing, mode, ctm, fill, galpha) = {
        let ctx = ctx_mut(m, c);
        let g = ctx.g();
        (g.font, g.font_size, g.text_matrix, g.char_spacing, g.text_mode, g.ctm, g.fill, g.alpha)
    };
    let Some(bytes) = m.objc.host::<FontFile>(font).map(|f| f.bytes.clone()) else {
        return;
    };
    let Ok(face) = ttf_parser::Face::parse(&bytes, 0) else {
        return;
    };
    let scale = size / face.units_per_em().max(1) as f32;
    let mut pen = tm;
    let mut out = GlyphOutline { t: Affine::IDENTITY, polys: Vec::new(), cur: Vec::new() };
    for g in glyphs {
        out.t = Affine::scale(scale, scale).concat(&pen).concat(&ctm);
        face.outline_glyph(ttf_parser::GlyphId(*g), &mut out);
        out.finish();
        let adv = face.glyph_hor_advance(ttf_parser::GlyphId(*g)).unwrap_or(0) as f32 * scale + spacing;
        pen.tx += adv * pen.a;
        pen.ty += adv * pen.b;
    }
    ctx_mut(m, c).g_mut().text_matrix = pen;
    if mode == 0 || mode == 2 {
        fill_polys(m, c, &out.polys, [fill[0], fill[1], fill[2], fill[3] * galpha]);
    }
    if mode == 1 || mode == 2 {
        stroke_device(m, c, &out.polys);
    }
}

const MAC_ROMAN_HIGH: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü\u{2020}°¢£§\u{2022}¶ß®©\u{2122}´¨\u{2260}ÆØ\u{221e}±\u{2264}\u{2265}¥µ\u{2202}\u{2211}\u{220f}π\u{222b}ªºΩæø¿¡¬\u{221a}ƒ\u{2248}\u{2206}«»\u{2026}\u{a0}ÀÃÕŒœ\u{2013}\u{2014}\u{201c}\u{201d}\u{2018}\u{2019}÷\u{25ca}ÿŸ\u{2044}\u{20ac}\u{2039}\u{203a}\u{fb01}\u{fb02}\u{2021}·\u{201a}\u{201e}\u{2030}ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

fn text_glyphs(m: &mut Machine, c: Id, text: GuestPtr, len: u32) -> Vec<u16> {
    let bytes = m.mem().bytes(text, len).to_vec();
    let font = ctx_mut(m, c).g().font;
    if font == NIL {
        return Vec::new();
    }
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| if *b < 0x80 { *b as char } else { MAC_ROMAN_HIGH.chars().nth(*b as usize - 0x80).unwrap_or('?') })
        .collect();
    with_face(m, font, |f| chars.iter().map(|ch| f.glyph_index(*ch).map(|g| g.0).unwrap_or(0)).collect()).unwrap_or_default()
}

fn show_text(m: &mut Machine) {
    let (c, text, len): (Id, GuestPtr, u32) = m.args();
    let ids = text_glyphs(m, c, text, len);
    draw_glyphs(m, c, &ids);
}

fn show_text_at_point(m: &mut Machine) {
    let (c, x, y, text, len): (Id, f32, f32, GuestPtr, u32) = m.args();
    {
        let g = ctx_mut(m, c).g_mut();
        g.text_matrix.tx = x;
        g.text_matrix.ty = y;
    }
    let ids = text_glyphs(m, c, text, len);
    draw_glyphs(m, c, &ids);
}

fn glyph_top(f: &ttf_parser::Face, ch: char) -> i32 {
    f.glyph_index(ch).and_then(|g| f.glyph_bounding_box(g)).map(|b| b.y_max as i32).unwrap_or(0)
}

fn font_cap_height(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.capital_height().map(|v| v as i32).filter(|v| *v > 0).unwrap_or_else(|| glyph_top(x, 'H'))).unwrap_or(0);
    m.ret_i32(r);
}

fn font_x_height(m: &mut Machine) {
    let (f,): (Id,) = m.args();
    let r = with_face(m, f, |x| x.x_height().map(|v| v as i32).filter(|v| *v > 0).unwrap_or_else(|| glyph_top(x, 'x'))).unwrap_or(0);
    m.ret_i32(r);
}

fn show_glyphs(m: &mut Machine) {
    let (c, glyphs, count): (Id, GuestPtr, u32) = m.args();
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    draw_glyphs(m, c, &ids);
}

fn show_glyphs_at_point(m: &mut Machine) {
    let (c, x, y, glyphs, count): (Id, f32, f32, GuestPtr, u32) = m.args();
    {
        let g = ctx_mut(m, c).g_mut();
        g.text_matrix.tx = x;
        g.text_matrix.ty = y;
    }
    let ids: Vec<u16> = (0..count).map(|i| m.mem().read_u16(glyphs + i * 2)).collect();
    draw_glyphs(m, c, &ids);
}


#[derive(serde::Serialize, serde::Deserialize)]
pub struct PathData {
    subpaths: Vec<Vec<(f32, f32)>>,
    current: Option<(f32, f32)>,
}

fn path_of(m: &mut Machine, p: Id) -> &mut PathData {
    if m.objc.host::<PathData>(p).is_none() {
        m.crash(&format!("CGPath function on invalid path {p:#x}"));
    }
    m.objc.host_mut::<PathData>(p).expect("path")
}

fn path_transform(m: &Machine, t: GuestPtr) -> Affine {
    if t == 0 { Affine::IDENTITY } else { Affine::read(m.mem(), t) }
}

fn path_create_mutable(m: &mut Machine) {
    let cls = objc::class_named(m, "CGPath");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PathData { subpaths: Vec::new(), current: None });
    m.ret_u32(o);
}

fn path_move_to(m: &mut Machine) {
    let (p, t, x, y): (Id, GuestPtr, f32, f32) = m.args();
    let pt = path_transform(m, t).apply(x, y);
    let d = path_of(m, p);
    d.subpaths.push(vec![pt]);
    d.current = Some(pt);
}

fn path_line_to_point(d: &mut PathData, pt: (f32, f32)) {
    match d.subpaths.last_mut() {
        Some(sp) => sp.push(pt),
        None => d.subpaths.push(vec![pt]),
    }
    d.current = Some(pt);
}

fn path_add_line_to(m: &mut Machine) {
    let (p, t, x, y): (Id, GuestPtr, f32, f32) = m.args();
    let pt = path_transform(m, t).apply(x, y);
    if path_of(m, p).current.is_none() {
        m.crash("CGPathAddLineToPoint on a path with no current point");
    }
    path_line_to_point(path_of(m, p), pt);
}

fn path_add_arc_to(m: &mut Machine) {
    let (p, t, x1, y1, x2, y2, radius): (Id, GuestPtr, f32, f32, f32, f32, f32) = m.args();
    let tr = path_transform(m, t);
    let Some(cur) = path_of(m, p).current else {
        m.crash("CGPathAddArcToPoint on a path with no current point");
    };
    let inv = tr.invert().unwrap_or(Affine::IDENTITY);
    let local = inv.apply(cur.0, cur.1);
    let pts = arc_to_points(local, x1, y1, x2, y2, radius);
    let d = path_of(m, p);
    for (x, y) in pts {
        path_line_to_point(d, tr.apply(x, y));
    }
}

fn path_close(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let d = path_of(m, p);
    if let Some(sp) = d.subpaths.last_mut() {
        if let Some(first) = sp.first().copied() {
            if sp.len() > 1 && sp.last().copied() != Some(first) {
                sp.push(first);
            }
            d.current = Some(first);
        }
    }
}

fn path_add_path(m: &mut Machine) {
    let (p, t, other): (Id, GuestPtr, Id) = m.args();
    let tr = path_transform(m, t);
    let src: Vec<Vec<(f32, f32)>> = path_of(m, other).subpaths.clone();
    let d = path_of(m, p);
    for sp in src {
        let v: Vec<(f32, f32)> = sp.iter().map(|q| tr.apply(q.0, q.1)).collect();
        d.current = v.last().copied();
        d.subpaths.push(v);
    }
}

fn context_add_path(m: &mut Machine) {
    let (c, p): (Id, Id) = m.args();
    let src: Vec<Vec<(f32, f32)>> = path_of(m, p).subpaths.clone();
    let ctx = ctx_mut(m, c);
    let ctm = ctx.g().ctm;
    for sp in src {
        let v: Vec<(f32, f32)> = sp.iter().map(|q| ctm.apply(q.0, q.1)).collect();
        if let Some(last) = sp.last() {
            ctx.current = Some(*last);
        }
        ctx.path.push(v);
    }
}

fn context_add_lines(m: &mut Machine) {
    let (c, pts, count): (Id, GuestPtr, u32) = m.args();
    let points: Vec<(f32, f32)> = (0..count).map(|i| (m.mem().read_f32(pts + i * 8), m.mem().read_f32(pts + i * 8 + 4))).collect();
    let ctx = ctx_mut(m, c);
    for (i, (x, y)) in points.into_iter().enumerate() {
        if i == 0 {
            let p = ctx.g().ctm.apply(x, y);
            ctx.path.push(vec![p]);
            ctx.current = Some((x, y));
        } else {
            line_to_user(ctx, x, y);
        }
    }
}

fn set_line_join(m: &mut Machine) {
    let (c, j): (Id, u32) = m.args();
    if j > 2 {
        m.crash(&format!("CGContextSetLineJoin with invalid join {j}"));
    }
    ctx_mut(m, c).g_mut().line_join = j;
}

fn set_interpolation_quality(m: &mut Machine) {
    let (c, q): (Id, u32) = m.args();
    if q > 4 {
        m.crash(&format!("CGContextSetInterpolationQuality with invalid quality {q}"));
    }
    ctx_mut(m, c);
}

fn image_bitmap_info(m: &mut Machine) {
    image_alpha_info(m)
}

fn color_create_generic_rgb(m: &mut Machine) {
    let (r, g, b, a): (f32, f32, f32, f32) = m.args();
    let o = crate::uikit::color::new_color(m, crate::uikit::color::ColorData { r, g, b, a });
    m.ret_u32(o);
}

fn color_create_generic_gray(m: &mut Machine) {
    let (g, a): (f32, f32) = m.args();
    let o = crate::uikit::color::new_color(m, crate::uikit::color::ColorData { r: g, g, b: g, a });
    m.ret_u32(o);
}

fn color_create(m: &mut Machine) {
    let (space, comps): (Id, GuestPtr) = m.args();
    let n = space_comps(m, space);
    let v: Vec<f32> = (0..=n).map(|k| m.mem().read_f32(comps + k * 4)).collect();
    let c = match n {
        1 => crate::uikit::color::ColorData { r: v[0], g: v[0], b: v[0], a: v[1] },
        3 => crate::uikit::color::ColorData { r: v[0], g: v[1], b: v[2], a: v[3] },
        _ => m.crash(&format!("CGColorCreate with a {n}-component color space is not implemented")),
    };
    let o = crate::uikit::color::new_color(m, c);
    m.ret_u32(o);
}

fn color_create_copy_with_alpha(m: &mut Machine) {
    let (c, a): (Id, f32) = m.args();
    if c == NIL {
        m.ret_u32(0);
        return;
    }
    let mut d = crate::uikit::color::color_of(m, c);
    d.a = a.clamp(0.0, 1.0);
    let o = crate::uikit::color::new_color(m, d);
    m.ret_u32(o);
}

fn color_create_copy(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    if c == NIL {
        m.ret_u32(0);
        return;
    }
    let d = crate::uikit::color::color_of(m, c);
    let o = crate::uikit::color::new_color(m, d);
    m.ret_u32(o);
}

fn color_get_alpha(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let a = if c == NIL { 0.0 } else { crate::uikit::color::color_of(m, c).a };
    m.ret_f32(a);
}

fn color_retain(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    let r = objc::retain(m, c);
    m.ret_u32(r);
}

fn color_release(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    objc::release(m, c);
}

fn gradient_create_with_colors(m: &mut Machine) {
    let (_space, colors, locs): (Id, Id, GuestPtr) = m.args();
    let items = crate::foundation::array::items_of(m, colors);
    let count = items.len() as u32;
    let mut stops = Vec::new();
    for (i, c) in items.iter().enumerate() {
        let rgba = color_rgba(m, *c);
        let loc = if locs == 0 { if count > 1 { i as f32 / (count - 1) as f32 } else { 0.0 } } else { m.mem().read_f32(locs + i as u32 * 4) };
        stops.push((loc, rgba));
    }
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cls = objc::class_named(m, "CGGradient");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, GradientData { stops });
    m.ret_u32(o);
}

fn rect_standardize(m: &mut Machine) {
    let (dest, r): (GuestPtr, Rect) = m.args();
    let out = if is_null(&r) { r } else { r.standardized() };
    m.ret_struct(dest, out);
}

fn rect_integral(m: &mut Machine) {
    let (dest, r): (GuestPtr, Rect) = m.args();
    let out = if is_null(&r) {
        r
    } else {
        let s = r.standardized();
        let x0 = s.min_x().floor();
        let y0 = s.min_y().floor();
        let x1 = s.max_x().ceil();
        let y1 = s.max_y().ceil();
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    };
    m.ret_struct(dest, out);
}

fn rect_contains_rect(m: &mut Machine) {
    let (a, b): (Rect, Rect) = m.args();
    if is_null(&a) || is_null(&b) {
        m.ret_bool(false);
        return;
    }
    let a = a.standardized();
    let b = b.standardized();
    let r = b.min_x() >= a.min_x() && b.min_y() >= a.min_y() && b.max_x() <= a.max_x() && b.max_y() <= a.max_y();
    m.ret_bool(r);
}

pub fn path_new(m: &mut Machine) -> Id {
    let cls = objc::class_named(m, "CGPath");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PathData { subpaths: Vec::new(), current: None });
    o
}

pub fn path_subpaths(m: &mut Machine, p: Id) -> Vec<Vec<(f32, f32)>> {
    path_of(m, p).subpaths.clone()
}

pub fn path_current(m: &mut Machine, p: Id) -> Option<(f32, f32)> {
    path_of(m, p).current
}

pub fn path_clear(m: &mut Machine, p: Id) {
    let d = path_of(m, p);
    d.subpaths.clear();
    d.current = None;
}

pub fn path_push_move(m: &mut Machine, p: Id, x: f32, y: f32) {
    let d = path_of(m, p);
    d.subpaths.push(vec![(x, y)]);
    d.current = Some((x, y));
}

pub fn path_push_line(m: &mut Machine, p: Id, x: f32, y: f32) {
    path_line_to_point(path_of(m, p), (x, y));
}

fn arc_samples(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, clockwise: bool) -> Vec<(f32, f32)> {
    let tau = std::f32::consts::TAU;
    let mut delta = a1 - a0;
    if clockwise {
        while delta > 0.0 {
            delta -= tau;
        }
        delta = delta.max(-tau);
    } else {
        while delta < 0.0 {
            delta += tau;
        }
        delta = delta.min(tau);
    }
    let steps = ((delta.abs() / (std::f32::consts::PI / 24.0)).ceil() as usize).max(2);
    (0..=steps).map(|i| {
        let a = a0 + delta * i as f32 / steps as f32;
        (cx + r * a.cos(), cy + r * a.sin())
    }).collect()
}

pub fn path_push_arc(m: &mut Machine, p: Id, center: (f32, f32), r: f32, a0: f32, a1: f32, clockwise: bool) {
    let pts = arc_samples(center.0, center.1, r, a0, a1, clockwise);
    let d = path_of(m, p);
    for (i, pt) in pts.into_iter().enumerate() {
        if i == 0 && d.current.is_none() {
            d.subpaths.push(vec![pt]);
            d.current = Some(pt);
        } else {
            path_line_to_point(d, pt);
        }
    }
}

pub fn path_push_curve(m: &mut Machine, p: Id, c1: (f32, f32), c2: (f32, f32), end: (f32, f32)) {
    let d = path_of(m, p);
    let (x0, y0) = d.current.unwrap_or(c1);
    let n = 20;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1.0 - t;
        let px = mt * mt * mt * x0 + 3.0 * mt * mt * t * c1.0 + 3.0 * mt * t * t * c2.0 + t * t * t * end.0;
        let py = mt * mt * mt * y0 + 3.0 * mt * mt * t * c1.1 + 3.0 * mt * t * t * c2.1 + t * t * t * end.1;
        path_line_to_point(d, (px, py));
    }
}

pub fn path_push_quad(m: &mut Machine, p: Id, c: (f32, f32), end: (f32, f32)) {
    let d = path_of(m, p);
    let (x0, y0) = d.current.unwrap_or(c);
    let n = 16;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1.0 - t;
        path_line_to_point(d, (mt * mt * x0 + 2.0 * mt * t * c.0 + t * t * end.0, mt * mt * y0 + 2.0 * mt * t * c.1 + t * t * end.1));
    }
}

pub fn path_close_sub(m: &mut Machine, p: Id) {
    let d = path_of(m, p);
    if let Some(sp) = d.subpaths.last_mut() {
        if let Some(first) = sp.first().copied() {
            if sp.len() > 1 && sp.last().copied() != Some(first) {
                sp.push(first);
            }
            d.current = Some(first);
        }
    }
}

pub fn path_push_subpath(m: &mut Machine, p: Id, pts: Vec<(f32, f32)>) {
    let d = path_of(m, p);
    d.current = pts.last().copied();
    d.subpaths.push(pts);
}

pub fn path_push_rect(m: &mut Machine, p: Id, r: Rect) {
    let pts = vec![(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.max_x(), r.max_y()), (r.min_x(), r.max_y()), (r.min_x(), r.min_y())];
    path_push_subpath(m, p, pts);
}

pub fn path_push_ellipse(m: &mut Machine, p: Id, r: Rect) {
    let pts = ellipse_points(r);
    path_push_subpath(m, p, pts);
}

pub fn path_append(m: &mut Machine, p: Id, other: Id, t: Affine) {
    let src = path_of(m, other).subpaths.clone();
    for sp in src {
        let v: Vec<(f32, f32)> = sp.iter().map(|q| t.apply(q.0, q.1)).collect();
        path_push_subpath(m, p, v);
    }
}

pub fn path_apply_transform(m: &mut Machine, p: Id, t: Affine) {
    let d = path_of(m, p);
    for sp in &mut d.subpaths {
        for q in sp.iter_mut() {
            *q = t.apply(q.0, q.1);
        }
    }
    d.current = d.current.map(|q| t.apply(q.0, q.1));
}

pub fn path_copy(m: &mut Machine, p: Id) -> Id {
    let (subpaths, current) = {
        let d = path_of(m, p);
        (d.subpaths.clone(), d.current)
    };
    let o = path_new(m);
    let d = path_of(m, o);
    d.subpaths = subpaths;
    d.current = current;
    o
}

pub fn path_bounds(m: &mut Machine, p: Id) -> Rect {
    let d = path_of(m, p);
    let mut it = d.subpaths.iter().flatten();
    let Some(first) = it.next() else { return null_rect() };
    let (mut x0, mut y0, mut x1, mut y1) = (first.0, first.1, first.0, first.1);
    for q in it {
        x0 = x0.min(q.0);
        y0 = y0.min(q.1);
        x1 = x1.max(q.0);
        y1 = y1.max(q.1);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

pub fn path_contains(m: &mut Machine, p: Id, x: f32, y: f32, even_odd: bool) -> bool {
    let d = path_of(m, p);
    let mut winding = 0i32;
    let mut crossings = 0u32;
    for sp in &d.subpaths {
        let n = sp.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let a = sp[i];
            let b = sp[(i + 1) % n];
            if (a.1 <= y) != (b.1 <= y) {
                let t = (y - a.1) / (b.1 - a.1);
                if x < a.0 + t * (b.0 - a.0) {
                    crossings += 1;
                    winding += if b.1 > a.1 { 1 } else { -1 };
                }
            }
        }
    }
    if even_odd { crossings % 2 == 1 } else { winding != 0 }
}

fn add_path_to_context(m: &mut Machine, c: Id, p: Id) {
    let src = path_of(m, p).subpaths.clone();
    let ctx = ctx_mut(m, c);
    let ctm = ctx.g().ctm;
    for sp in src {
        let v: Vec<(f32, f32)> = sp.iter().map(|q| ctm.apply(q.0, q.1)).collect();
        ctx.path.push(v);
    }
}

pub fn context_fill_rgba(m: &mut Machine, c: Id) -> [f32; 4] {
    ctx_mut(m, c).g().fill
}

pub fn context_fill_path_obj(m: &mut Machine, c: Id, p: Id, rgba: Option<[f32; 4]>, even_odd: bool) {
    add_path_to_context(m, c, p);
    let lines = take_path(m, c);
    let color = {
        let ctx = ctx_mut(m, c);
        let f = rgba.unwrap_or(ctx.g().fill);
        [f[0], f[1], f[2], f[3] * ctx.g().alpha]
    };
    fill_polys_rule(m, c, &lines, color, even_odd);
}

pub fn context_stroke_path_obj(m: &mut Machine, c: Id, p: Id, rgba: Option<[f32; 4]>, width: f32, join: u32) {
    add_path_to_context(m, c, p);
    let lines = take_path(m, c);
    let saved = {
        let ctx = ctx_mut(m, c);
        let g = ctx.g_mut();
        let saved = (g.stroke, g.line_width, g.line_join);
        if let Some(col) = rgba {
            g.stroke = col;
        }
        g.line_width = width;
        g.line_join = join;
        saved
    };
    stroke_device(m, c, &lines);
    let g = ctx_mut(m, c).g_mut();
    g.stroke = saved.0;
    g.line_width = saved.1;
    g.line_join = saved.2;
}

pub fn context_clip_path_obj(m: &mut Machine, c: Id, p: Id, even_odd: bool) {
    add_path_to_context(m, c, p);
    let lines = take_path(m, c);
    clip_with_rule(m, c, &lines, even_odd);
}

fn cg_path_add_arc(m: &mut Machine) {
    let (p, t, cx, cy, r, a0, a1, cw): (Id, GuestPtr, f32, f32, f32, f32, f32, u32) = m.args();
    let tr = path_transform(m, t);
    let pts = arc_samples(cx, cy, r, a0, a1, cw & 0xff != 0);
    let d = path_of(m, p);
    for (i, q) in pts.into_iter().enumerate() {
        let q = tr.apply(q.0, q.1);
        if i == 0 && d.current.is_none() {
            d.subpaths.push(vec![q]);
            d.current = Some(q);
        } else {
            path_line_to_point(d, q);
        }
    }
}

fn cg_path_add_curve(m: &mut Machine) {
    let (p, t, x1, y1, x2, y2, x, y): (Id, GuestPtr, f32, f32, f32, f32, f32, f32) = m.args();
    let tr = path_transform(m, t);
    path_push_curve(m, p, tr.apply(x1, y1), tr.apply(x2, y2), tr.apply(x, y));
}

fn cg_path_add_quad(m: &mut Machine) {
    let (p, t, cx, cy, x, y): (Id, GuestPtr, f32, f32, f32, f32) = m.args();
    let tr = path_transform(m, t);
    path_push_quad(m, p, tr.apply(cx, cy), tr.apply(x, y));
}

fn cg_path_add_rect(m: &mut Machine) {
    let (p, t, r): (Id, GuestPtr, Rect) = m.args();
    let tr = path_transform(m, t);
    let pts: Vec<(f32, f32)> = [(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.max_x(), r.max_y()), (r.min_x(), r.max_y()), (r.min_x(), r.min_y())].iter().map(|q| tr.apply(q.0, q.1)).collect();
    path_push_subpath(m, p, pts);
}

fn cg_path_add_ellipse(m: &mut Machine) {
    let (p, t, r): (Id, GuestPtr, Rect) = m.args();
    let tr = path_transform(m, t);
    let pts: Vec<(f32, f32)> = ellipse_points(r).iter().map(|q| tr.apply(q.0, q.1)).collect();
    path_push_subpath(m, p, pts);
}

fn cg_path_bounding_box(m: &mut Machine) {
    let (dest, p): (GuestPtr, Id) = m.args();
    let r = path_bounds(m, p);
    m.ret_struct(dest, r);
}

fn cg_path_contains(m: &mut Machine) {
    let (p, t, pt, eo): (Id, GuestPtr, Point, u32) = m.args();
    let tr = path_transform(m, t);
    let (x, y) = tr.apply(pt.x, pt.y);
    let r = path_contains(m, p, x, y, eo & 0xff != 0);
    m.ret_bool(r);
}

fn cg_path_copy(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let r = path_copy(m, p);
    m.ret_u32(r);
}

fn cg_path_copy_transformed(m: &mut Machine) {
    let (p, t): (Id, GuestPtr) = m.args();
    if p == NIL {
        m.ret_u32(NIL);
        return;
    }
    let tr = path_transform(m, t);
    let r = path_copy(m, p);
    let d = path_of(m, r);
    for sp in d.subpaths.iter_mut() {
        for q in sp.iter_mut() {
            *q = tr.apply(q.0, q.1);
        }
    }
    d.current = d.current.map(|c| tr.apply(c.0, c.1));
    m.ret_u32(r);
}

fn geometry_dictionary(m: &mut Machine, pairs: &[(&str, f32)]) -> Id {
    let d = objc::msg_class(m, "NSMutableDictionary", "new", &[]);
    for (k, v) in pairs {
        let key = crate::foundation::string::get_or_constant(m, k);
        let n = crate::foundation::number::new_number(m, crate::foundation::number::NumberData::Double(*v as f64));
        objc::msg(m, d, "setObject:forKey:", &[n, key]);
        objc::release(m, n);
    }
    d
}

fn geometry_from_dictionary(m: &mut Machine, d: Id, keys: &[&str], out: GuestPtr) -> bool {
    if d == NIL || out == 0 {
        return false;
    }
    let mut vals = Vec::new();
    for k in keys {
        let key = crate::foundation::string::get_or_constant(m, k);
        let o = objc::msg(m, d, "objectForKey:", &[key]);
        let Some(n) = crate::foundation::number::number_of(m, o).filter(|_| o != NIL) else {
            return false;
        };
        vals.push(n.as_f64() as f32);
    }
    for (i, v) in vals.iter().enumerate() {
        m.mem_mut().write_f32(out + i as u32 * 4, *v);
    }
    true
}

fn point_create_dictionary(m: &mut Machine) {
    let (p,): (Point,) = m.args();
    let r = geometry_dictionary(m, &[("X", p.x), ("Y", p.y)]);
    m.ret_u32(r);
}

fn size_create_dictionary(m: &mut Machine) {
    let (w, h): (f32, f32) = m.args();
    let r = geometry_dictionary(m, &[("Width", w), ("Height", h)]);
    m.ret_u32(r);
}

fn rect_create_dictionary(m: &mut Machine) {
    let (r,): (Rect,) = m.args();
    let d = geometry_dictionary(m, &[("X", r.x), ("Y", r.y), ("Width", r.w), ("Height", r.h)]);
    m.ret_u32(d);
}

fn point_from_dictionary(m: &mut Machine) {
    let (d, out): (Id, GuestPtr) = m.args();
    let r = geometry_from_dictionary(m, d, &["X", "Y"], out);
    m.ret_bool(r);
}

fn size_from_dictionary(m: &mut Machine) {
    let (d, out): (Id, GuestPtr) = m.args();
    let r = geometry_from_dictionary(m, d, &["Width", "Height"], out);
    m.ret_bool(r);
}

fn rect_from_dictionary(m: &mut Machine) {
    let (d, out): (Id, GuestPtr) = m.args();
    let r = geometry_from_dictionary(m, d, &["X", "Y", "Width", "Height"], out);
    m.ret_bool(r);
}

fn cg_path_create_with_rounded_rect(m: &mut Machine) {
    let (r, cw, ch, t): (Rect, f32, f32, GuestPtr) = m.args();
    if cw < 0.0 || ch < 0.0 || cw * 2.0 > r.w || ch * 2.0 > r.h {
        m.crash("CGPathCreateWithRoundedRect with corner sizes that do not fit the rectangle");
    }
    let tr = path_transform(m, t);
    let o = path_new(m);
    let mut pts = Vec::new();
    let corners = [
        (r.max_x() - cw, r.min_y() + ch, -90.0f32),
        (r.max_x() - cw, r.max_y() - ch, 0.0),
        (r.min_x() + cw, r.max_y() - ch, 90.0),
        (r.min_x() + cw, r.min_y() + ch, 180.0),
    ];
    for (cx, cy, start) in corners {
        for i in 0..=8 {
            let a = (start + i as f32 * 90.0 / 8.0).to_radians();
            pts.push(tr.apply(cx + cw * a.cos(), cy + ch * a.sin()));
        }
    }
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    path_push_subpath(m, o, pts);
    m.ret_u32(o);
}

fn cg_path_copy_by_stroking(m: &mut Machine) {
    let (p, t, width, _cap, join, _miter): (Id, GuestPtr, f32, u32, u32, f32) = m.args();
    if p == NIL {
        m.ret_u32(NIL);
        return;
    }
    let tr = path_transform(m, t);
    let lines: Vec<Vec<(f32, f32)>> = path_of(m, p).subpaths.clone();
    let polys = stroke_polys(&lines, width, join);
    let o = path_new(m);
    for poly in polys {
        let mut pts: Vec<(f32, f32)> = poly.iter().map(|q| tr.apply(q.0, q.1)).collect();
        if let Some(first) = pts.first().copied() {
            pts.push(first);
        }
        path_push_subpath(m, o, pts);
    }
    m.ret_u32(o);
}

fn cg_path_is_empty(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    let r = p == NIL || path_of(m, p).subpaths.is_empty();
    m.ret_bool(r);
}

fn cg_path_create_with_rect(m: &mut Machine) {
    let (r, t): (Rect, GuestPtr) = m.args();
    let tr = path_transform(m, t);
    let o = path_new(m);
    let pts: Vec<(f32, f32)> = [(r.min_x(), r.min_y()), (r.max_x(), r.min_y()), (r.max_x(), r.max_y()), (r.min_x(), r.max_y()), (r.min_x(), r.min_y())].iter().map(|q| tr.apply(q.0, q.1)).collect();
    path_push_subpath(m, o, pts);
    m.ret_u32(o);
}

fn cg_path_get_current(m: &mut Machine) {
    let (dest, p): (GuestPtr, Id) = m.args();
    let c = path_of(m, p).current.unwrap_or((0.0, 0.0));
    m.ret_struct(dest, Point { x: c.0, y: c.1 });
}

fn set_should_antialias(m: &mut Machine) {
    let (c, on): (Id, bool) = m.args();
    ctx_mut(m, c).g_mut().antialias = on;
}

fn set_allows_antialiasing(m: &mut Machine) {
    let (c, on): (Id, bool) = m.args();
    ctx_mut(m, c).allows_antialias = on;
}

fn set_font_rendering_option(m: &mut Machine) {
    let (c, _on): (Id, bool) = m.args();
    ctx_mut(m, c);
}

fn context_flush(m: &mut Machine) {
    let (c,): (Id,) = m.args();
    ctx_mut(m, c);
}

fn set_line_cap(m: &mut Machine) {
    let (c, cap): (Id, u32) = m.args();
    if cap > 2 {
        m.crash(&format!("CGContextSetLineCap with invalid cap {cap}"));
    }
    ctx_mut(m, c).g_mut().line_cap = cap;
}

pub fn replace_blend_mode(m: &mut Machine, c: Id, mode: i32) -> i32 {
    if !(0..=27).contains(&mode) {
        m.crash(&format!("CGContextSetBlendMode: invalid blend mode {mode}"));
    }
    std::mem::replace(&mut ctx_mut(m, c).g_mut().blend, mode)
}

fn set_blend_mode(m: &mut Machine) {
    let (c, mode): (Id, i32) = m.args();
    replace_blend_mode(m, c, mode);
}

fn clip_to_mask(m: &mut Machine) {
    let (c, r, img): (Id, Rect, Id) = m.args();
    let (w, h, ctm) = {
        let ctx = ctx_mut(m, c);
        (ctx.width as usize, ctx.height as usize, ctx.g().ctm)
    };
    let Some(idata) = m.objc.host::<ImageData>(img) else {
        m.crash(&format!("CGContextClipToMask with an invalid image {img:#x}"));
    };
    let r = r.standardized();
    let mut mask = vec![0u8; w * h];
    if let Some(inv) = ctm.invert() {
        if r.w > 0.0 && r.h > 0.0 && idata.width > 0 && idata.height > 0 {
            let (iw, ih) = (idata.width as f32, idata.height as f32);
            let (x0, y0, x1, y1) = device_bbox(&ctm, r, w as u32, h as u32);
            for dy in y0..y1 {
                for dx in x0..x1 {
                    let (ux, uy) = inv.apply(dx as f32 + 0.5, dy as f32 + 0.5);
                    if ux < r.x || ux >= r.x + r.w || uy < r.y || uy >= r.y + r.h {
                        continue;
                    }
                    let fx = (ux - r.x) / r.w * iw;
                    let fy = (r.y + r.h - uy) / r.h * ih;
                    let p = fetch_bilinear(idata, fx - 0.5, fy - 0.5);
                    let v = if idata.has_alpha {
                        p[3]
                    } else if idata.gray {
                        p[0]
                    } else {
                        (lum([p[0] as f32, p[1] as f32, p[2] as f32])).round().clamp(0.0, 255.0) as u8
                    };
                    mask[dy as usize * w + dx as usize] = v;
                }
            }
        }
    }
    let ctx = ctx_mut(m, c);
    if let Some(old) = &ctx.g().clip {
        for (v, o) in mask.iter_mut().zip(old.iter()) {
            *v = ((*v as u32 * *o as u32 + 127) / 255) as u8;
        }
    }
    ctx.g_mut().clip = Some(std::rc::Rc::new(mask));
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CGContextSetBlendMode", set_blend_mode),
    ("_CGContextClipToMask", clip_to_mask),
    ("_CGContextDrawTiledImage", draw_tiled_image),
    ("_CGContextBeginTransparencyLayer", begin_transparency_layer),
    ("_CGContextBeginTransparencyLayerWithRect", begin_transparency_layer_with_rect),
    ("_CGContextEndTransparencyLayer", end_transparency_layer),
    ("_CGContextShowText", show_text),
    ("_CGContextShowTextAtPoint", show_text_at_point),
    ("_CGFontGetCapHeight", font_cap_height),
    ("_CGFontGetXHeight", font_x_height),
    ("_CGContextSetShouldAntialias", set_should_antialias),
    ("_CGContextSetAllowsAntialiasing", set_allows_antialiasing),
    ("_CGContextSetAllowsFontSmoothing", set_font_rendering_option),
    ("_CGContextSetShouldSmoothFonts", set_font_rendering_option),
    ("_CGContextSetAllowsFontSubpixelPositioning", set_font_rendering_option),
    ("_CGContextSetShouldSubpixelPositionFonts", set_font_rendering_option),
    ("_CGContextSetAllowsFontSubpixelQuantization", set_font_rendering_option),
    ("_CGContextSetShouldSubpixelQuantizeFonts", set_font_rendering_option),
    ("_CGContextFlush", context_flush),
    ("_CGContextSetLineCap", set_line_cap),
    ("_CGColorSpaceCreateDeviceRGB", create_device_rgb),
    ("_CGColorSpaceCreateDeviceGray", create_device_gray),
    ("_CGColorSpaceCreateWithName", create_with_name),
    ("_CGColorSpaceCreatePattern", create_pattern_space),
    ("_CGPatternCreate", pattern_create),
    ("_CGPatternRelease", cf_release_fn),
    ("_CGPatternRetain", cf_retain_fn),
    ("_CGColorSpaceGetNumberOfComponents", space_components),
    ("_CGColorSpaceRelease", cf_release_fn),
    ("_CGColorSpaceRetain", cf_retain_fn),
    ("_CGImageGetWidth", image_width),
    ("_CGImageGetHeight", image_height),
    ("_CGImageGetBitsPerComponent", image_bpc),
    ("_CGImageGetBitsPerPixel", image_bpp),
    ("_CGImageGetBytesPerRow", image_bpr),
    ("_CGImageGetDataProvider", image_get_data_provider),
    ("_CGImageGetAlphaInfo", image_alpha_info),
    ("_CGImageGetColorSpace", image_color_space),
    ("_CGImageRelease", cf_release_fn),
    ("_CGImageRetain", cf_retain_fn),
    ("_CGBitmapContextCreate", bitmap_context_create),
    ("_CGContextRelease", cf_release_fn),
    ("_CGContextRetain", cf_retain_fn),
    ("_CGContextDrawImage", draw_image),
    ("_CGContextFillRect", fill_rect),
    ("_CGContextClearRect", clear_rect),
    ("_CGContextSetFillColor", set_fill_color),
    ("_CGContextSetStrokeColor", set_stroke_color),
    ("_CGContextSetStrokeColorSpace", set_stroke_color_space),
    ("_CGContextSetFillColorSpace", set_fill_color_space),
    ("_CGContextSetLineWidth", set_line_width),
    ("_CGContextSetAlpha", set_alpha),
    ("_CGContextSaveGState", save_gstate),
    ("_CGContextRestoreGState", restore_gstate),
    ("_CGContextTranslateCTM", translate_ctm),
    ("_CGContextScaleCTM", scale_ctm),
    ("_CGContextRotateCTM", rotate_ctm),
    ("_CGContextConcatCTM", concat_ctm),
    ("_CGContextBeginPath", begin_path),
    ("_CGContextIsPathEmpty", is_path_empty),
    ("_CGContextMoveToPoint", move_to),
    ("_CGContextAddLineToPoint", add_line_to),
    ("_CGContextAddRect", add_rect),
    ("_CGContextAddArcToPoint", add_arc_to_point),
    ("_CGContextClosePath", close_path),
    ("_CGContextFillPath", fill_path),
    ("_CGContextStrokeLineSegments", stroke_line_segments),
    ("_CGRectGetHeight", rect_get_height),
    ("_CGRectGetWidth", rect_get_width),
    ("_CGRectGetMidX", rect_get_mid_x),
    ("_CGRectGetMidY", rect_get_mid_y),
    ("_CGRectGetMinX", rect_get_min_x),
    ("_CGRectGetMinY", rect_get_min_y),
    ("_CGRectGetMaxX", rect_get_max_x),
    ("_CGRectGetMaxY", rect_get_max_y),
    ("_CGRectInset", rect_inset),
    ("_CGRectDivide", rect_divide),
    ("_CGRectOffset", rect_offset),
    ("_CGRectContainsPoint", rect_contains_point),
    ("_CGRectIntersectsRect", rect_intersects),
    ("_CGAffineTransformMakeRotation", affine_make_rotation),
    ("_CGAffineTransformMakeScale", affine_make_scale),
    ("_CGAffineTransformMakeTranslation", affine_make_translation),
    ("_CGAffineTransformScale", affine_scale),
    ("_CGAffineTransformRotate", affine_rotate),
    ("_CGAffineTransformTranslate", affine_translate),
    ("_CGAffineTransformConcat", affine_concat),
    ("_CGAffineTransformIsIdentity", affine_is_identity),
    ("_CGAffineTransformEqualToTransform", affine_equal),
    ("_CGAffineTransformInvert", affine_invert),
    ("_CGRectApplyAffineTransform", rect_apply_affine),
    ("_CGRectEqualToRect", rect_equal),
    ("_CGRectIntersection", rect_intersection),
    ("_CGRectUnion", rect_union),
    ("_CGRectIsEmpty", rect_is_empty),
    ("_CGRectIsNull", rect_is_null),
    ("_CGRectIsInfinite", rect_is_infinite),
    ("_CGColorGetNumberOfComponents", color_number_of_components),
    ("_CGColorGetColorSpace", color_get_space),
    ("_CGColorSpaceGetModel", space_model),
    ("_CGContextSetRGBFillColor", set_rgb_fill),
    ("_CGContextSetRGBStrokeColor", set_rgb_stroke),
    ("_CGContextSetGrayFillColor", set_gray_fill),
    ("_CGContextSetGrayStrokeColor", set_gray_stroke),
    ("_CGContextSetFillColorWithColor", set_fill_with_color),
    ("_CGContextSetStrokeColorWithColor", set_stroke_with_color),
    ("_CGContextSetShadowWithColor", set_shadow_with_color),
    ("_CGContextSetShadow", set_shadow),
    ("_CGContextAddArc", add_arc),
    ("_CGContextAddCurveToPoint", add_curve),
    ("_CGContextAddQuadCurveToPoint", add_quad_curve),
    ("_CGContextAddEllipseInRect", add_ellipse),
    ("_CGContextFillEllipseInRect", fill_ellipse),
    ("_CGContextStrokeEllipseInRect", stroke_ellipse),
    ("_CGContextStrokeRect", stroke_rect),
    ("_CGContextStrokeRectWithWidth", stroke_rect_with_width),
    ("_CGContextStrokePath", stroke_path),
    ("_CGContextDrawPath", draw_path),
    ("_CGContextEOFillPath", eo_fill_path),
    ("_CGContextEOClip", eo_clip_path),
    ("_CGContextClip", clip_path),
    ("_CGContextClipToRect", clip_to_rect),
    ("_CGContextGetClipBoundingBox", clip_bounding_box),
    ("_CGContextGetCTM", get_ctm),
    ("_CGGradientCreateWithColorComponents", gradient_create),
    ("_CGGradientRelease", cf_release_fn),
    ("_CGGradientRetain", cf_retain_fn),
    ("_CGContextDrawLinearGradient", draw_linear_gradient),
    ("_CGContextDrawRadialGradient", draw_radial_gradient),
    ("_CGFunctionCreate", function_create),
    ("_CGFunctionRetain", cf_retain_fn),
    ("_CGFunctionRelease", cf_release_fn),
    ("_CGShadingCreateAxial", shading_create_axial),
    ("_CGShadingCreateRadial", shading_create_radial),
    ("_CGShadingRetain", cf_retain_fn),
    ("_CGShadingRelease", cf_release_fn),
    ("_CGContextDrawShading", draw_shading),
    ("_CGDataProviderCreateWithData", provider_create_with_data),
    ("_CGDataProviderCreateWithCFData", provider_create_with_cfdata),
    ("_CGDataProviderCreateSequential", provider_create_sequential),
    ("_CGDataProviderCreateWithURL", provider_create_with_url),
    ("_CGDataProviderCreateWithFilename", provider_create_with_filename),
    ("_CGImageCreateWithPNGDataProvider", image_create_with_png_provider),
    ("_CGImageCreateWithJPEGDataProvider", image_create_with_jpeg_provider),
    ("_CGDataProviderRelease", cf_release_fn),
    ("_CGDataProviderRetain", cf_retain_fn),
    ("_CGDataProviderCopyData", provider_copy_data),
    ("_CGImageCreate", image_create),
    ("_CGImageCreateWithImageInRect", image_create_in_rect),
    ("_CGImageCreateCopy", image_create_copy),
    ("_CGImageCreateWithMask", image_create_with_mask),
    ("_CGBitmapContextCreateImage", bitmap_context_create_image),
    ("_CGBitmapContextGetData", bitmap_context_get_data),
    ("_CGBitmapContextGetWidth", bitmap_context_get_width),
    ("_CGBitmapContextGetHeight", bitmap_context_get_height),
    ("_CGBitmapContextGetBytesPerRow", bitmap_context_get_bpr),
    ("_CGBitmapContextGetBitsPerPixel", bitmap_context_bits_per_pixel),
    ("_CGBitmapContextGetBitsPerComponent", bitmap_context_bits_per_component),
    ("_CGBitmapContextGetBitmapInfo", bitmap_context_bitmap_info),
    ("_CGImageGetShouldInterpolate", image_should_interpolate),
    ("_CGImageGetRenderingIntent", image_rendering_intent),
    ("_CGImageGetDecode", image_decode),
    ("_CGLayerCreateWithContext", layer_create),
    ("_CGLayerGetContext", layer_get_context),
    ("_CGLayerGetSize", layer_get_size),
    ("_CGLayerRelease", cf_release_fn),
    ("_CGLayerRetain", cf_retain_fn),
    ("_CGContextDrawLayerAtPoint", draw_layer_at_point),
    ("_CGContextDrawLayerInRect", draw_layer_in_rect),
    ("_CGFontCreateWithDataProvider", font_create_with_provider),
    ("_CGFontCreateWithFontName", font_create_with_name),
    ("_CGFontCopyFullName", font_copy_full_name),
    ("_CGFontRelease", cf_release_fn),
    ("_CGFontRetain", cf_retain_fn),
    ("_CGFontGetUnitsPerEm", font_units_per_em),
    ("_CGFontGetAscent", font_ascent),
    ("_CGFontGetDescent", font_descent),
    ("_CGFontGetLeading", font_leading),
    ("_CGFontGetNumberOfGlyphs", font_number_of_glyphs),
    ("_CGFontGetGlyphAdvances", font_glyph_advances),
    ("_CGFontGetGlyphBBoxes", font_glyph_bboxes),
    ("_CGFontCopyTableForTag", font_copy_table),
    ("_CGFontCopyTableTags", font_copy_table_tags),
    ("_CGContextSetFont", set_font),
    ("_CGContextSetFontSize", set_font_size),
    ("_CGContextSelectFont", select_font),
    ("_CGContextSetCharacterSpacing", set_character_spacing),
    ("_CGContextSetTextMatrix", set_text_matrix),
    ("_CGContextGetTextMatrix", get_text_matrix),
    ("_CGContextSetTextPosition", set_text_position),
    ("_CGContextGetTextPosition", get_text_position),
    ("_CGContextSetTextDrawingMode", set_text_mode),
    ("_CGContextShowGlyphs", show_glyphs),
    ("_CGContextShowGlyphsAtPoint", show_glyphs_at_point),
    ("_CGContextShowGlyphsAtPositions", show_glyphs_at_positions),
    ("_CGContextShowGlyphsWithAdvances", show_glyphs_with_advances),
    ("_CGPathCreateMutable", path_create_mutable),
    ("_CGPathMoveToPoint", path_move_to),
    ("_CGPathAddLineToPoint", path_add_line_to),
    ("_CGPathAddLines", path_add_lines),
    ("_CGPathAddArcToPoint", path_add_arc_to),
    ("_CGPathCloseSubpath", path_close),
    ("_CGPathAddPath", path_add_path),
    ("_CGPathRelease", color_release),
    ("_CGPathRetain", color_retain),
    ("_CGContextAddPath", context_add_path),
    ("_CGContextAddLines", context_add_lines),
    ("_CGContextSetLineJoin", set_line_join),
    ("_CGContextSetInterpolationQuality", set_interpolation_quality),
    ("_CGImageGetBitmapInfo", image_bitmap_info),
    ("_CGColorCreate", color_create),
    ("_CGColorCreateGenericRGB", color_create_generic_rgb),
    ("_CGColorCreateGenericGray", color_create_generic_gray),
    ("_CGColorCreateCopyWithAlpha", color_create_copy_with_alpha),
    ("_CGColorCreateCopy", color_create_copy),
    ("_CGColorGetAlpha", color_get_alpha),
    ("_CGColorRetain", color_retain),
    ("_CGColorRelease", color_release),
    ("_CGGradientCreateWithColors", gradient_create_with_colors),
    ("_CGRectStandardize", rect_standardize),
    ("_CGRectIntegral", rect_integral),
    ("_CGRectContainsRect", rect_contains_rect),
    ("_CGPathAddArc", cg_path_add_arc),
    ("_CGPathAddCurveToPoint", cg_path_add_curve),
    ("_CGPathAddQuadCurveToPoint", cg_path_add_quad),
    ("_CGPathAddRect", cg_path_add_rect),
    ("_CGPathAddEllipseInRect", cg_path_add_ellipse),
    ("_CGPathGetBoundingBox", cg_path_bounding_box),
    ("_CGPathGetPathBoundingBox", cg_path_bounding_box),
    ("_CGPathContainsPoint", cg_path_contains),
    ("_CGPathCreateCopy", cg_path_copy),
    ("_CGPathCreateCopyByStrokingPath", cg_path_copy_by_stroking),
    ("_CGPathCreateWithRoundedRect", cg_path_create_with_rounded_rect),
    ("_CGPointCreateDictionaryRepresentation", point_create_dictionary),
    ("_CGSizeCreateDictionaryRepresentation", size_create_dictionary),
    ("_CGRectCreateDictionaryRepresentation", rect_create_dictionary),
    ("_CGPointMakeWithDictionaryRepresentation", point_from_dictionary),
    ("_CGSizeMakeWithDictionaryRepresentation", size_from_dictionary),
    ("_CGRectMakeWithDictionaryRepresentation", rect_from_dictionary),
    ("_CGPathCreateCopyByTransformingPath", cg_path_copy_transformed),
    ("_CGPathCreateMutableCopy", cg_path_copy),
    ("_CGPathIsEmpty", cg_path_is_empty),
    ("_CGPathCreateWithRect", cg_path_create_with_rect),
    ("_CGPathGetCurrentPoint", cg_path_get_current),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCGColorSpaceSRGB", space_name_srgb),
    ("_kCGColorSpaceExtendedSRGB", space_name_extended_srgb),
    ("_kCGColorSpaceExtendedLinearSRGB", space_name_extended_linear_srgb),
    ("_CGAffineTransformIdentity", affine_identity),
    ("_CGRectZero", rect_zero),
    ("_CGRectNull", rect_null),
    ("_CGRectInfinite", rect_infinite),
    ("_CGPointZero", point_zero),
    ("_CGSizeZero", point_zero),
];

pub const CLASS_GROUPS: &[&[ClassTemplate]] = &[&[
    ClassTemplate {
        name: "CGImage",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", image_dealloc)],
    },
    ClassTemplate {
        name: "CGColorSpace",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[],
    },
    ClassTemplate {
        name: "CGPattern",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", pattern_dealloc)],
    },
    ClassTemplate {
        name: "CGContext",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("dealloc", context_dealloc)],
    },
    ClassTemplate { name: "CGGradient", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CGFunction", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", function_dealloc)] },
    ClassTemplate { name: "CGShading", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", shading_dealloc)] },
    ClassTemplate { name: "CGPath", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CGFont", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CGLayer", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", layer_dealloc)] },
    ClassTemplate { name: "CGDataProvider", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", provider_dealloc)] },
]];

fn rect_divide(m: &mut Machine) {
    let (r, slice, remainder, amount, edge): (Rect, GuestPtr, GuestPtr, f32, u32) = m.args();
    let (a, b) = if r.x.is_infinite() || r.y.is_infinite() {
        let null = Rect::new(f32::INFINITY, f32::INFINITY, 0.0, 0.0);
        (null, null)
    } else {
        let s = r.standardized();
        let along = if edge == 0 || edge == 2 { s.w } else { s.h };
        let d = amount.max(0.0).min(along);
        match edge {
            0 => (Rect::new(s.x, s.y, d, s.h), Rect::new(s.x + d, s.y, s.w - d, s.h)),
            1 => (Rect::new(s.x, s.y, s.w, d), Rect::new(s.x, s.y + d, s.w, s.h - d)),
            2 => (Rect::new(s.x + s.w - d, s.y, d, s.h), Rect::new(s.x, s.y, s.w - d, s.h)),
            3 => (Rect::new(s.x, s.y + s.h - d, s.w, d), Rect::new(s.x, s.y, s.w, s.h - d)),
            _ => m.crash(&format!("CGRectDivide: unknown edge {edge}")),
        }
    };
    if slice != 0 {
        a.write(m.mem_mut(), slice);
    }
    if remainder != 0 {
        b.write(m.mem_mut(), remainder);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PatternData {
    pub info: GuestPtr,
    pub bounds: Rect,
    pub matrix: Affine,
    pub step: (f32, f32),
    pub colored: bool,
    pub draw: GuestPtr,
    release: GuestPtr,
}

fn create_pattern_space(m: &mut Machine) {
    let (base,): (Id,) = m.args();
    let n = if base == NIL { 0 } else { space_comps(m, base) };
    let o = color_space(m, n);
    m.ret_u32(o);
}

fn pattern_create(m: &mut Machine) {
    let (info, bounds, matrix, xstep, ystep, _tiling, colored, callbacks): (GuestPtr, Rect, Affine, f32, f32, i32, bool, GuestPtr) = m.args();
    let (draw, release) = if callbacks == 0 { (0, 0) } else { (m.mem().read_u32(callbacks + 4), m.mem().read_u32(callbacks + 8)) };
    let cls = objc::class_named(m, "CGPattern");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, PatternData { info, bounds, matrix, step: (xstep, ystep), colored, draw, release });
    m.ret_u32(o);
}

fn pattern_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, crate::objc::Sel) = m.args();
    if let Some((info, release)) = m.objc.host::<PatternData>(this).map(|p| (p.info, p.release)) {
        if release != 0 {
            m.call_guest(release, &[info]);
        }
    }
    free_object(m, this);
}

fn path_add_lines(m: &mut Machine) {
    let (p, t, points, count): (Id, GuestPtr, GuestPtr, u32) = m.args();
    let tr = path_transform(m, t);
    for i in 0..count {
        let x = m.mem().read_f32(points + i * 8);
        let y = m.mem().read_f32(points + i * 8 + 4);
        let pt = tr.apply(x, y);
        let d = path_of(m, p);
        if i == 0 {
            d.subpaths.push(vec![pt]);
            d.current = Some(pt);
        } else {
            path_line_to_point(d, pt);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn font_copy_table_tags_lists_the_table_directory() {
        let mut b = Bench::new();
        let name = b.string("Helvetica");
        let f = b.call_u32("_CGFontCreateWithFontName", &[name]);
        if f == 0 {
            return;
        }
        let bytes = super::font_bytes(&b.m, f).expect("font bytes");
        let expected = super::table_tags(&bytes).expect("table directory");
        let tags = b.call_u32("_CGFontCopyTableTags", &[f]);
        assert_ne!(tags, 0);
        let n = b.call_u32("_CFArrayGetCount", &[tags]);
        assert_eq!(n as usize, expected.len());
        let got: Vec<u32> = (0..n).map(|i| b.call_u32("_CFArrayGetValueAtIndex", &[tags, i])).collect();
        assert_eq!(got, expected);
        assert!(got.contains(&u32::from_be_bytes(*b"head")));
        assert!(got.contains(&u32::from_be_bytes(*b"cmap")));
        let head = b.call_u32("_CGFontCopyTableForTag", &[f, u32::from_be_bytes(*b"head")]);
        assert_ne!(head, 0);
        b.call_u32("_CFRelease", &[tags]);
        b.call_u32("_CGFontRelease", &[f]);
    }

    #[test]
    fn infinite_rect_is_recognised_and_absorbs_unions() {
        let mut b = Bench::new();
        let p = crate::dyld::resolve_symbol(&mut b.m, "_CGRectInfinite").expect("CGRectInfinite");
        let words: Vec<u32> = (0..4).map(|i| b.read_u32(p + i * 4)).collect();
        let r: Vec<f32> = words.iter().map(|w| f32::from_bits(*w)).collect();
        assert_eq!(r, vec![-f32::MAX / 2.0, -f32::MAX / 2.0, f32::MAX, f32::MAX]);
        assert_eq!(b.call_u32("_CGRectIsInfinite", &words) & 0xff, 1);
        let small = [0, 0, 10f32.to_bits(), 10f32.to_bits()];
        assert_eq!(b.call_u32("_CGRectIsInfinite", &small) & 0xff, 0);
        let out = b.alloc(16);
        let args: Vec<u32> = std::iter::once(out).chain(small).chain(words.iter().copied()).collect();
        b.call("_CGRectUnion", &args);
        let union: Vec<u32> = (0..4).map(|i| b.read_u32(out + i * 4)).collect();
        assert_eq!(b.call_u32("_CGRectIsInfinite", &union) & 0xff, 1);
    }

    #[test]
    fn image_create_copy_duplicates_pixels() {
        let mut b = Bench::new();
        let rgba: Vec<u8> = (0..2 * 3 * 4).map(|i| i as u8).collect();
        let img = super::new_image(&mut b.m, crate::uikit::png::Decoded { width: 2, height: 3, rgba: rgba.clone(), has_alpha: true, gray: false });
        let copy = b.call_u32("_CGImageCreateCopy", &[img]);
        assert_ne!(copy, 0);
        assert_ne!(copy, img);
        assert_eq!(b.call_u32("_CGImageGetWidth", &[copy]), 2);
        assert_eq!(b.call_u32("_CGImageGetHeight", &[copy]), 3);
        assert_eq!(super::image_of(&b.m, copy).map(|d| d.rgba.clone()), Some(rgba));
        assert_eq!(b.call_u32("_CGImageCreateCopy", &[0]), 0);
    }

    fn ramp(m: &mut crate::Machine) {
        let (_info, input, out): (u32, u32, u32) = m.args();
        let t = m.mem().read_f32(input);
        m.mem_mut().write_f32(out, t);
        m.mem_mut().write_f32(out + 4, 0.0);
        m.mem_mut().write_f32(out + 8, 1.0 - t);
        m.mem_mut().write_f32(out + 12, 1.0);
    }

    fn release_info(m: &mut crate::Machine) {
        let (info,): (u32,) = m.args();
        m.mem_mut().write_u32(info, 1);
    }

    #[test]
    fn stroked_path_copy_covers_the_line_width() {
        let mut b = Bench::new();
        let f = |v: f32| v.to_bits();
        let p = b.call_u32("_CGPathCreateMutable", &[]);
        b.call("_CGPathMoveToPoint", &[p, 0, f(0.0), f(5.0)]);
        b.call("_CGPathAddLineToPoint", &[p, 0, f(10.0), f(5.0)]);
        let s = b.call_u32("_CGPathCreateCopyByStrokingPath", &[p, 0, f(2.0), 0, 0, f(10.0)]);
        let out = b.alloc(16);
        b.call("_CGPathGetBoundingBox", &[out, s]);
        let v: Vec<f32> = (0..4).map(|i| f32::from_bits(b.read_u32(out + i * 4))).collect();
        assert_eq!(v, vec![0.0, 4.0, 10.0, 2.0]);
    }

    #[test]
    fn even_odd_fill_leaves_the_inner_square_empty() {
        let mut b = Bench::new();
        let space = b.call_u32("_CGColorSpaceCreateDeviceRGB", &[]);
        let data = b.alloc(8 * 8 * 4);
        b.m.mem_mut().fill(data, 0, 256);
        let ctx = b.call_u32("_CGBitmapContextCreate", &[data, 8, 8, 8, 32, space, 1]);
        assert_eq!(b.call_u32("_CGBitmapContextGetBitsPerPixel", &[ctx]), 32);
        assert_eq!(b.call_u32("_CGBitmapContextGetBitmapInfo", &[ctx]), 1);
        let f = |v: f32| v.to_bits();
        b.call("_CGContextSetRGBFillColor", &[ctx, f(1.0), f(0.0), f(0.0), f(1.0)]);
        b.call("_CGContextAddRect", &[ctx, f(0.0), f(0.0), f(8.0), f(8.0)]);
        b.call("_CGContextAddRect", &[ctx, f(2.0), f(2.0), f(4.0), f(4.0)]);
        b.call("_CGContextEOFillPath", &[ctx]);
        let px = b.read(data, 256);
        assert_eq!(px[0], 255);
        assert_eq!(px[(4 * 8 + 4) * 4], 0);
        b.call("_CGContextAddRect", &[ctx, f(0.0), f(0.0), f(8.0), f(8.0)]);
        b.call("_CGContextAddRect", &[ctx, f(2.0), f(2.0), f(4.0), f(4.0)]);
        b.call("_CGContextFillPath", &[ctx]);
        let px = b.read(data, 256);
        assert_eq!(px[(4 * 8 + 4) * 4], 255);
    }

    #[test]
    fn axial_and_radial_shadings_evaluate_the_function() {
        let mut b = Bench::new();
        let space = b.call_u32("_CGColorSpaceCreateDeviceRGB", &[]);
        let data = b.alloc(4 * 4);
        b.m.mem_mut().fill(data, 0, 16);
        let ctx = b.call_u32("_CGBitmapContextCreate", &[data, 4, 1, 8, 16, space, 1]);
        let cbs = b.alloc(12);
        let eval = crate::dyld::host_fn_trampoline(&mut b.m, "test.ramp", ramp);
        let rel = crate::dyld::host_fn_trampoline(&mut b.m, "test.release_info", release_info);
        for (i, v) in [0, eval, rel].iter().enumerate() {
            b.m.mem_mut().write_u32(cbs + i as u32 * 4, *v);
        }
        let domain = b.alloc(8);
        b.m.mem_mut().write_f32(domain, 0.0);
        b.m.mem_mut().write_f32(domain + 4, 1.0);
        let info = b.alloc(4);
        b.m.mem_mut().write_u32(info, 0);
        let f = b.call_u32("_CGFunctionCreate", &[info, 1, domain, 4, 0, cbs]);
        assert_ne!(f, 0);
        let sh = b.call_u32("_CGShadingCreateAxial", &[space, 0f32.to_bits(), 0f32.to_bits(), 4f32.to_bits(), 0f32.to_bits(), f, 1, 1]);
        assert_ne!(sh, 0);
        b.call("_CGFunctionRelease", &[f]);
        b.call("_CGContextDrawShading", &[ctx, sh]);
        let px = b.read(data, 16);
        assert!(px[2] > 200 && px[0] < 50, "{px:?}");
        assert!(px[12] > 200 && px[14] < 50, "{px:?}");
        assert_eq!(px[3], 255);
        let rad = b.call_u32("_CGShadingCreateRadial", &[space, 0f32.to_bits(), 0f32.to_bits(), 0f32.to_bits(), 0f32.to_bits(), 0f32.to_bits(), 1f32.to_bits(), f, 0, 0]);
        b.m.mem_mut().fill(data, 0, 16);
        b.call("_CGContextDrawShading", &[ctx, rad]);
        let px = b.read(data, 16);
        assert_eq!(&px[4..16], &[0u8; 12]);
        assert!(px[0] > 0);
        b.call("_CGShadingRelease", &[sh]);
        assert_eq!(b.read_u32(info), 0);
        b.call("_CGShadingRelease", &[rad]);
        assert_eq!(b.read_u32(info), 1);
    }

    #[test]
    fn rect_dictionary_round_trip_and_day_of_week() {
        let mut b = crate::testbench::Bench::new();
        let d = b.call_u32("_CGRectCreateDictionaryRepresentation", &[1.5f32.to_bits(), 2.0f32.to_bits(), 30.0f32.to_bits(), 40.0f32.to_bits()]);
        let out = b.alloc(16);
        assert_eq!(b.call_u32("_CGRectMakeWithDictionaryRepresentation", &[d, out]) & 0xff, 1);
        let v: Vec<f32> = (0..4).map(|i| f32::from_bits(b.read_u32(out + i * 4))).collect();
        assert_eq!(v, vec![1.5, 2.0, 30.0, 40.0]);
        let p = b.call_u32("_CGPointCreateDictionaryRepresentation", &[3.0f32.to_bits(), 4.0f32.to_bits()]);
        assert_eq!(b.call_u32("_CGSizeMakeWithDictionaryRepresentation", &[p, out]) & 0xff, 0);
        let day = 86400.0f64.to_bits();
        assert_eq!(b.call_u32("_CFAbsoluteTimeGetDayOfWeek", &[day as u32, (day >> 32) as u32, 0]), 2);
        let packed = u32::from_le_bytes([1, 2, 0, 0]);
        let sec = 0f64.to_bits();
        let lo = b.call_u32("_CFGregorianDateGetAbsoluteTime", &[2001, packed, sec as u32, (sec >> 32) as u32, 0]);
        let hi = b.m.cpu.reg(1);
        assert_eq!(f64::from_bits(((hi as u64) << 32) | lo as u64), 86400.0);
    }
}

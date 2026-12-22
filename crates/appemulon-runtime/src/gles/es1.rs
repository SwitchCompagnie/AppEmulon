use super::draw::{issue, upload_stream, Attrib, Call};
use super::es1_shader::{self as sh, Key, UnitKey};
use super::query::Vals;
use super::{host_gl, require_context, set_error, tex, MAX_UNITS};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;
use std::collections::HashMap;
use std::ffi::CString;

type Mat = [f32; 16];

const IDENT: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
const STACK_DEPTH: usize = 16;
const LIGHTS: usize = 8;
const CLIP_PLANES: usize = 6;
const POINT_MAX: f32 = 511.0;

const MODELVIEW: u32 = 0x1700;
const PROJECTION: u32 = 0x1701;
const TEXTURE: u32 = 0x1702;

const VERTEX_ARRAY: u32 = 0x8074;
const MATRIX_PALETTE: u32 = 0x8840;
const MATRIX_INDEX_ARRAY: u32 = 0x8844;
const WEIGHT_ARRAY: u32 = 0x86AD;
const PALETTE_SIZE: usize = 11;
const VERTEX_UNITS: i32 = 4;
const MIDX_LOC: u32 = 4 + MAX_UNITS as u32;
const WEIGHT_LOC: u32 = 5 + MAX_UNITS as u32;
const NORMAL_ARRAY: u32 = 0x8075;
const COLOR_ARRAY: u32 = 0x8076;
const TEXTURE_COORD_ARRAY: u32 = 0x8078;
const POINT_SIZE_ARRAY: u32 = 0x8B9C;

const CAP_TEXTURE_2D: u32 = 0x0DE1;
const CAP_LIGHTING: u32 = 0x0B50;
const CAP_LIGHT0: u32 = 0x4000;
const CAP_ALPHA_TEST: u32 = 0x0BC0;
const CAP_FOG: u32 = 0x0B60;
const CAP_NORMALIZE: u32 = 0x0BA1;
const CAP_RESCALE_NORMAL: u32 = 0x803A;
const CAP_COLOR_MATERIAL: u32 = 0x0B57;
const CAP_CLIP_PLANE0: u32 = 0x3000;
const CAP_POINT_SMOOTH: u32 = 0x0B10;
const CAP_LINE_SMOOTH: u32 = 0x0B20;
const CAP_MULTISAMPLE: u32 = 0x809D;
const CAP_SAMPLE_ALPHA_TO_ONE: u32 = 0x809F;
const CAP_COLOR_LOGIC_OP: u32 = 0x0BF2;
const CAP_POINT_SPRITE: u32 = 0x8861;

const FRONT_AND_BACK: u32 = 0x0408;
const AMBIENT: u32 = 0x1200;
const DIFFUSE: u32 = 0x1201;
const SPECULAR: u32 = 0x1202;
const POSITION: u32 = 0x1203;
const SPOT_DIRECTION: u32 = 0x1204;
const SPOT_EXPONENT: u32 = 0x1205;
const SPOT_CUTOFF: u32 = 0x1206;
const CONSTANT_ATTENUATION: u32 = 0x1207;
const LINEAR_ATTENUATION: u32 = 0x1208;
const QUADRATIC_ATTENUATION: u32 = 0x1209;
const EMISSION: u32 = 0x1600;
const SHININESS: u32 = 0x1601;
const AMBIENT_AND_DIFFUSE: u32 = 0x1602;
const LIGHT_MODEL_TWO_SIDE: u32 = 0x0B52;
const LIGHT_MODEL_AMBIENT: u32 = 0x0B53;

const FOG_DENSITY: u32 = 0x0B62;
const FOG_START: u32 = 0x0B63;
const FOG_END: u32 = 0x0B64;
const FOG_MODE: u32 = 0x0B65;
const FOG_COLOR: u32 = 0x0B66;

const POINT_SIZE_MIN: u32 = 0x8126;
const POINT_SIZE_MAX: u32 = 0x8127;
const POINT_FADE_THRESHOLD: u32 = 0x8128;
const POINT_DISTANCE_ATTENUATION: u32 = 0x8129;

const TEXTURE_ENV: u32 = 0x2300;
const TEXTURE_ENV_MODE: u32 = 0x2200;
const TEXTURE_ENV_COLOR: u32 = 0x2201;
const COMBINE_RGB: u32 = 0x8571;
const COMBINE_ALPHA: u32 = 0x8572;
const RGB_SCALE: u32 = 0x8573;
const ALPHA_SCALE: u32 = 0x0D1C;
const COORD_REPLACE: u32 = 0x8862;

const SMOOTH: u32 = 0x1D01;
const FLAT: u32 = 0x1D00;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Light {
    ambient: [f32; 4],
    diffuse: [f32; 4],
    specular: [f32; 4],
    position: [f32; 4],
    spot_dir: [f32; 3],
    spot_exp: f32,
    spot_cutoff: f32,
    att: [f32; 3],
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Material {
    ambient: [f32; 4],
    diffuse: [f32; 4],
    specular: [f32; 4],
    emission: [f32; 4],
    shininess: f32,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct TexEnv {
    mode: u32,
    combine: [u32; 14],
    rgb_scale: f32,
    alpha_scale: f32,
    color: [f32; 4],
    coord_replace: bool,
}

impl Default for TexEnv {
    fn default() -> Self {
        TexEnv {
            mode: sh::MODULATE,
            combine: [
                sh::MODULATE,
                sh::MODULATE,
                sh::TEXTURE,
                sh::PREVIOUS,
                sh::CONSTANT,
                sh::TEXTURE,
                sh::PREVIOUS,
                sh::CONSTANT,
                sh::SRC_COLOR,
                sh::SRC_COLOR,
                sh::SRC_ALPHA,
                sh::SRC_ALPHA,
                sh::SRC_ALPHA,
                sh::SRC_ALPHA,
            ],
            rgb_scale: 1.0,
            alpha_scale: 1.0,
            color: [0.0; 4],
            coord_replace: false,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Program {
    id: u32,
    #[serde(with = "crate::savestate::static_keys")]
    loc: HashMap<&'static str, i32>,
    units: Vec<(u8, [i32; 4])>,
}

const UNIFORMS: &[&str] = &[
    "u_mvp", "u_mv", "u_nm", "u_nscale", "u_mat", "u_scene", "u_lamb", "u_ldif", "u_lspec", "u_lpos", "u_lsdir", "u_lspot",
    "u_latt", "u_psize", "u_patt", "u_fogc", "u_fogp", "u_aref", "u_clip", "u_pal", "u_proj",
];

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Es1 {
    matrix_mode: u32,
    modelview: Vec<Mat>,
    projection: Vec<Mat>,
    texture: [Vec<Mat>; MAX_UNITS],
    color: [f32; 4],
    normal: [f32; 3],
    texcoord: [[f32; 4]; MAX_UNITS],
    vertex_arr: Attrib,
    color_arr: Attrib,
    normal_arr: Attrib,
    psize_arr: Attrib,
    tex_arr: [Attrib; MAX_UNITS],
    midx_arr: Attrib,
    weight_arr: Attrib,
    palette: [Vec<Mat>; PALETTE_SIZE],
    cur_palette: usize,
    palette_on: bool,
    client_unit: usize,
    tex2d: [bool; MAX_UNITS],
    env: [TexEnv; MAX_UNITS],
    lighting: bool,
    light_on: [bool; LIGHTS],
    lights: [Light; LIGHTS],
    scene_ambient: [f32; 4],
    two_side: bool,
    material: Material,
    color_material: bool,
    normalize: bool,
    rescale: bool,
    fog: bool,
    fog_mode: u32,
    fog_density: f32,
    fog_start: f32,
    fog_end: f32,
    fog_color: [f32; 4],
    alpha_test: bool,
    alpha_func: u32,
    alpha_ref: f32,
    clip_on: [bool; CLIP_PLANES],
    clip: [[f32; 4]; CLIP_PLANES],
    point_smooth: bool,
    line_smooth: bool,
    point_sprite: bool,
    multisample: bool,
    alpha_to_one: bool,
    logic_op: bool,
    logic_mode: u32,
    point_size: f32,
    point_min: f32,
    point_max: f32,
    point_fade: f32,
    point_att: [f32; 3],
    shade: u32,
    hints: HashMap<u32, u32>,
    #[serde(skip)]
    programs: HashMap<Key, Program>,
    vao_arrays: HashMap<u32, ClientArrays>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct ClientArrays {
    vertex: Attrib,
    color: Attrib,
    normal: Attrib,
    psize: Attrib,
    tex: [Attrib; MAX_UNITS],
    midx: Attrib,
    weight: Attrib,
}

impl ClientArrays {
    fn initial() -> Self {
        ClientArrays {
            vertex: Attrib { size: 4, ty: gl::FLOAT, ..Default::default() },
            color: Attrib { size: 4, ty: gl::FLOAT, ..Default::default() },
            normal: Attrib { size: 3, ty: gl::FLOAT, ..Default::default() },
            psize: Attrib { size: 1, ty: gl::FLOAT, ..Default::default() },
            tex: [Attrib { size: 4, ty: gl::FLOAT, ..Default::default() }; MAX_UNITS],
            midx: Attrib::default(),
            weight: Attrib::default(),
        }
    }
}

impl Es1 {
    pub fn new() -> Self {
        let dark = Light {
            ambient: [0.0, 0.0, 0.0, 1.0],
            diffuse: [0.0, 0.0, 0.0, 1.0],
            specular: [0.0, 0.0, 0.0, 1.0],
            position: [0.0, 0.0, 1.0, 0.0],
            spot_dir: [0.0, 0.0, -1.0],
            spot_exp: 0.0,
            spot_cutoff: 180.0,
            att: [1.0, 0.0, 0.0],
        };
        let mut lights = [dark; LIGHTS];
        lights[0].diffuse = [1.0; 4];
        lights[0].specular = [1.0; 4];
        Es1 {
            matrix_mode: MODELVIEW,
            modelview: vec![IDENT],
            projection: vec![IDENT],
            texture: std::array::from_fn(|_| vec![IDENT]),
            color: [1.0; 4],
            normal: [0.0, 0.0, 1.0],
            midx_arr: Attrib::default(),
            weight_arr: Attrib::default(),
            palette: std::array::from_fn(|_| vec![IDENT]),
            cur_palette: 0,
            palette_on: false,
            texcoord: [[0.0, 0.0, 0.0, 1.0]; MAX_UNITS],
            vertex_arr: Attrib { size: 4, ty: gl::FLOAT, ..Default::default() },
            color_arr: Attrib { size: 4, ty: gl::FLOAT, ..Default::default() },
            normal_arr: Attrib { size: 3, ty: gl::FLOAT, ..Default::default() },
            psize_arr: Attrib { size: 1, ty: gl::FLOAT, ..Default::default() },
            tex_arr: [Attrib { size: 4, ty: gl::FLOAT, ..Default::default() }; MAX_UNITS],
            client_unit: 0,
            tex2d: [false; MAX_UNITS],
            env: [TexEnv::default(); MAX_UNITS],
            lighting: false,
            light_on: [false; LIGHTS],
            lights,
            scene_ambient: [0.2, 0.2, 0.2, 1.0],
            two_side: false,
            material: Material {
                ambient: [0.2, 0.2, 0.2, 1.0],
                diffuse: [0.8, 0.8, 0.8, 1.0],
                specular: [0.0, 0.0, 0.0, 1.0],
                emission: [0.0, 0.0, 0.0, 1.0],
                shininess: 0.0,
            },
            color_material: false,
            normalize: false,
            rescale: false,
            fog: false,
            fog_mode: sh::FOG_EXP,
            fog_density: 1.0,
            fog_start: 0.0,
            fog_end: 1.0,
            fog_color: [0.0; 4],
            alpha_test: false,
            alpha_func: 0x0207,
            alpha_ref: 0.0,
            clip_on: [false; CLIP_PLANES],
            clip: [[0.0; 4]; CLIP_PLANES],
            point_smooth: false,
            line_smooth: false,
            point_sprite: false,
            multisample: true,
            alpha_to_one: false,
            logic_op: false,
            logic_mode: 0x1503,
            point_size: 1.0,
            point_min: 0.0,
            point_max: POINT_MAX,
            point_fade: 1.0,
            point_att: [1.0, 0.0, 0.0],
            shade: SMOOTH,
            hints: HashMap::new(),
            programs: HashMap::new(),
            vao_arrays: HashMap::new(),
        }
    }

    fn stack(&mut self, unit: usize) -> &mut Vec<Mat> {
        match self.matrix_mode {
            PROJECTION => &mut self.projection,
            TEXTURE => &mut self.texture[unit],
            MATRIX_PALETTE => &mut self.palette[self.cur_palette],
            _ => &mut self.modelview,
        }
    }

    pub fn program_ids(&self) -> Vec<u32> {
        self.programs.values().map(|p| p.id).collect()
    }

    fn mv(&self) -> Mat {
        *self.modelview.last().unwrap_or(&IDENT)
    }
}

impl Default for Es1 {
    fn default() -> Self {
        Self::new()
    }
}

fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for row in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[k * 4 + row] * b[c * 4 + k];
            }
            r[c * 4 + row] = s;
        }
    }
    r
}

fn xform(m: &Mat, v: [f32; 4]) -> [f32; 4] {
    let mut r = [0.0; 4];
    for (row, out) in r.iter_mut().enumerate() {
        *out = m[row] * v[0] + m[4 + row] * v[1] + m[8 + row] * v[2] + m[12 + row] * v[3];
    }
    r
}

fn inverse(m: &Mat) -> Option<Mat> {
    let mut inv = [0.0f32; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if det == 0.0 {
        return None;
    }
    for v in inv.iter_mut() {
        *v /= det;
    }
    Some(inv)
}

fn normal_matrix(mv: &Mat) -> ([f32; 9], f32) {
    let e = |r: usize, c: usize| mv[c * 4 + r];
    let det = e(0, 0) * (e(1, 1) * e(2, 2) - e(1, 2) * e(2, 1)) - e(0, 1) * (e(1, 0) * e(2, 2) - e(1, 2) * e(2, 0))
        + e(0, 2) * (e(1, 0) * e(2, 1) - e(1, 1) * e(2, 0));
    if det == 0.0 {
        return ([0.0; 9], 1.0);
    }
    let inv = [
        (e(1, 1) * e(2, 2) - e(1, 2) * e(2, 1)) / det,
        (e(0, 2) * e(2, 1) - e(0, 1) * e(2, 2)) / det,
        (e(0, 1) * e(1, 2) - e(0, 2) * e(1, 1)) / det,
        (e(1, 2) * e(2, 0) - e(1, 0) * e(2, 2)) / det,
        (e(0, 0) * e(2, 2) - e(0, 2) * e(2, 0)) / det,
        (e(0, 2) * e(1, 0) - e(0, 0) * e(1, 2)) / det,
        (e(1, 0) * e(2, 1) - e(1, 1) * e(2, 0)) / det,
        (e(0, 1) * e(2, 0) - e(0, 0) * e(2, 1)) / det,
        (e(0, 0) * e(1, 1) - e(0, 1) * e(1, 0)) / det,
    ];
    let row = (inv[6] * inv[6] + inv[7] * inv[7] + inv[8] * inv[8]).sqrt();
    (inv, if row == 0.0 { 1.0 } else { 1.0 / row })
}

pub fn st(m: &mut Machine) -> &mut Es1 {
    let c = m.fw.gles.current_context;
    m.fw.gles.es1.entry(c).or_default()
}

fn ctx(m: &mut Machine) -> Option<&mut Es1> {
    if !require_context(m) {
        return None;
    }
    Some(st(m))
}

fn fx(v: i32) -> f32 {
    v as f32 / 65536.0
}

fn to_fx(v: f32) -> i32 {
    (v as f64 * 65536.0) as i32
}

fn read_f32s(m: &Machine, p: GuestPtr, n: usize) -> Vec<f32> {
    (0..n as u32).map(|i| m.mem().read_f32(p + i * 4)).collect()
}

fn read_fxs(m: &Machine, p: GuestPtr, n: usize) -> Vec<f32> {
    (0..n as u32).map(|i| fx(m.mem().read_i32(p + i * 4))).collect()
}

fn read_ints(m: &Machine, p: GuestPtr, n: usize) -> Vec<i32> {
    (0..n as u32).map(|i| m.mem().read_i32(p + i * 4)).collect()
}

pub fn vertex_array_bound(m: &mut Machine, old: u32, new: u32) {
    if old == new {
        return;
    }
    let s = st(m);
    let cur = ClientArrays { vertex: s.vertex_arr, color: s.color_arr, normal: s.normal_arr, psize: s.psize_arr, tex: s.tex_arr, midx: s.midx_arr, weight: s.weight_arr };
    s.vao_arrays.insert(old, cur);
    let next = s.vao_arrays.remove(&new).unwrap_or_else(ClientArrays::initial);
    s.vertex_arr = next.vertex;
    s.color_arr = next.color;
    s.normal_arr = next.normal;
    s.psize_arr = next.psize;
    s.tex_arr = next.tex;
    s.midx_arr = next.midx;
    s.weight_arr = next.weight;
}

pub fn vertex_arrays_deleted(m: &mut Machine, names: &[u32]) {
    let s = st(m);
    for n in names.iter().filter(|n| **n != 0) {
        s.vao_arrays.remove(n);
    }
}

pub fn buffers_deleted(m: &mut Machine, names: &[u32]) {
    for s in m.fw.gles.es1.values_mut() {
        let arrs = [&mut s.vertex_arr, &mut s.color_arr, &mut s.normal_arr, &mut s.psize_arr];
        for a in arrs.into_iter().chain(s.tex_arr.iter_mut()) {
            if a.buffer != 0 && names.contains(&a.buffer) {
                a.buffer = 0;
            }
        }
    }
}

pub fn hint(m: &mut Machine, target: u32, mode: u32) -> bool {
    if !matches!(target, 0x0C50 | 0x0C51 | 0x0C52 | 0x0C54) {
        return false;
    }
    if !matches!(mode, 0x1100..=0x1102) {
        set_error(m, gl::INVALID_ENUM);
        return true;
    }
    st(m).hints.insert(target, mode);
    true
}

pub fn set_cap(m: &mut Machine, cap: u32, on: bool) -> bool {
    let unit = m.fw.gles.active_unit;
    let s = st(m);
    match cap {
        CAP_TEXTURE_2D => s.tex2d[unit] = on,
        CAP_LIGHTING => s.lighting = on,
        c if (CAP_LIGHT0..CAP_LIGHT0 + LIGHTS as u32).contains(&c) => s.light_on[(c - CAP_LIGHT0) as usize] = on,
        CAP_ALPHA_TEST => s.alpha_test = on,
        CAP_FOG => s.fog = on,
        CAP_NORMALIZE => s.normalize = on,
        CAP_RESCALE_NORMAL => s.rescale = on,
        CAP_COLOR_MATERIAL => {
            s.color_material = on;
            if on {
                s.material.ambient = s.color;
                s.material.diffuse = s.color;
            }
        }
        c if (CAP_CLIP_PLANE0..CAP_CLIP_PLANE0 + CLIP_PLANES as u32).contains(&c) => s.clip_on[(c - CAP_CLIP_PLANE0) as usize] = on,
        CAP_POINT_SMOOTH => s.point_smooth = on,
        CAP_LINE_SMOOTH => s.line_smooth = on,
        CAP_MULTISAMPLE => s.multisample = on,
        CAP_SAMPLE_ALPHA_TO_ONE => s.alpha_to_one = on,
        CAP_COLOR_LOGIC_OP => s.logic_op = on,
        CAP_POINT_SPRITE => s.point_sprite = on,
        MATRIX_PALETTE => s.palette_on = on,
        VERTEX_ARRAY | NORMAL_ARRAY | COLOR_ARRAY | TEXTURE_COORD_ARRAY | POINT_SIZE_ARRAY => {
            set_error(m, gl::INVALID_ENUM);
        }
        _ => return false,
    }
    true
}

pub fn cap(m: &mut Machine, cap: u32) -> Option<bool> {
    let unit = m.fw.gles.active_unit;
    let s = st(m);
    let cu = s.client_unit;
    Some(match cap {
        CAP_TEXTURE_2D => s.tex2d[unit],
        CAP_LIGHTING => s.lighting,
        c if (CAP_LIGHT0..CAP_LIGHT0 + LIGHTS as u32).contains(&c) => s.light_on[(c - CAP_LIGHT0) as usize],
        CAP_ALPHA_TEST => s.alpha_test,
        CAP_FOG => s.fog,
        CAP_NORMALIZE => s.normalize,
        CAP_RESCALE_NORMAL => s.rescale,
        CAP_COLOR_MATERIAL => s.color_material,
        c if (CAP_CLIP_PLANE0..CAP_CLIP_PLANE0 + CLIP_PLANES as u32).contains(&c) => s.clip_on[(c - CAP_CLIP_PLANE0) as usize],
        CAP_POINT_SMOOTH => s.point_smooth,
        CAP_LINE_SMOOTH => s.line_smooth,
        CAP_MULTISAMPLE => s.multisample,
        CAP_SAMPLE_ALPHA_TO_ONE => s.alpha_to_one,
        CAP_COLOR_LOGIC_OP => s.logic_op,
        CAP_POINT_SPRITE => s.point_sprite,
        MATRIX_PALETTE => s.palette_on,
        MATRIX_INDEX_ARRAY => s.midx_arr.enabled,
        WEIGHT_ARRAY => s.weight_arr.enabled,
        VERTEX_ARRAY => s.vertex_arr.enabled,
        NORMAL_ARRAY => s.normal_arr.enabled,
        COLOR_ARRAY => s.color_arr.enabled,
        TEXTURE_COORD_ARRAY => s.tex_arr[cu].enabled,
        POINT_SIZE_ARRAY => s.psize_arr.enabled,
        _ => return None,
    })
}

fn array_info(a: &Attrib) -> [i32; 4] {
    [a.size, a.ty as i32, a.stride, a.buffer as i32]
}

pub fn get(m: &mut Machine, pname: u32) -> Option<Vals> {
    if let Some(b) = cap(m, pname) {
        return Some(Vals::Int(vec![b as i32]));
    }
    let unit = m.fw.gles.active_unit;
    let s = st(m);
    let cu = s.client_unit;
    let i = |v: i32| Some(Vals::Int(vec![v]));
    let f = |v: f32| Some(Vals::Float(vec![v]));
    match pname {
        0x0BA0 => i(s.matrix_mode as i32),
        0x0BA6 => Some(Vals::Float(s.mv().to_vec())),
        0x0BA7 => Some(Vals::Float(s.projection.last().unwrap_or(&IDENT).to_vec())),
        0x0BA8 => Some(Vals::Float(s.texture[unit].last().unwrap_or(&IDENT).to_vec())),
        0x0BA3 => i(s.modelview.len() as i32),
        0x0BA4 => i(s.projection.len() as i32),
        0x0BA5 => i(s.texture[unit].len() as i32),
        0x0D36 | 0x0D38 | 0x0D39 => i(STACK_DEPTH as i32),
        0x0D31 => i(LIGHTS as i32),
        0x0D32 => i(CLIP_PLANES as i32),
        0x84E2 => i(MAX_UNITS as i32),
        0x8842 => i(PALETTE_SIZE as i32),
        0x86A4 => i(VERTEX_UNITS),
        0x8843 => i(s.cur_palette as i32),
        0x84E1 => i((gl::TEXTURE0 + cu as u32) as i32),
        0x0B00 => Some(Vals::Color(s.color.to_vec())),
        0x0B02 => Some(Vals::Float(s.normal.to_vec())),
        0x0B03 => Some(Vals::Float(s.texcoord[unit].to_vec())),
        0x0B11 => f(s.point_size),
        POINT_SIZE_MIN => f(s.point_min),
        POINT_SIZE_MAX => f(s.point_max),
        POINT_FADE_THRESHOLD => f(s.point_fade),
        POINT_DISTANCE_ATTENUATION => Some(Vals::Float(s.point_att.to_vec())),
        0x0B12 => Some(Vals::Float(vec![1.0, POINT_MAX])),
        0x0B54 => i(s.shade as i32),
        FOG_MODE => i(s.fog_mode as i32),
        FOG_DENSITY => f(s.fog_density),
        FOG_START => f(s.fog_start),
        FOG_END => f(s.fog_end),
        FOG_COLOR => Some(Vals::Color(s.fog_color.to_vec())),
        LIGHT_MODEL_AMBIENT => Some(Vals::Color(s.scene_ambient.to_vec())),
        LIGHT_MODEL_TWO_SIDE => i(s.two_side as i32),
        0x0BC1 => i(s.alpha_func as i32),
        0x0BC2 => Some(Vals::Color(vec![s.alpha_ref])),
        0x0BF0 => i(s.logic_mode as i32),
        0x0C50 | 0x0C51 | 0x0C52 | 0x0C54 => i(s.hints.get(&pname).copied().unwrap_or(0x1100) as i32),
        0x807A => i(array_info(&s.vertex_arr)[0]),
        0x807B => i(array_info(&s.vertex_arr)[1]),
        0x807C => i(array_info(&s.vertex_arr)[2]),
        0x8896 => i(array_info(&s.vertex_arr)[3]),
        0x807E => i(array_info(&s.normal_arr)[1]),
        0x807F => i(array_info(&s.normal_arr)[2]),
        0x8897 => i(array_info(&s.normal_arr)[3]),
        0x8081 => i(array_info(&s.color_arr)[0]),
        0x8082 => i(array_info(&s.color_arr)[1]),
        0x8083 => i(array_info(&s.color_arr)[2]),
        0x8898 => i(array_info(&s.color_arr)[3]),
        0x8088 => i(array_info(&s.tex_arr[cu])[0]),
        0x8089 => i(array_info(&s.tex_arr[cu])[1]),
        0x808A => i(array_info(&s.tex_arr[cu])[2]),
        0x889A => i(array_info(&s.tex_arr[cu])[3]),
        0x898A => i(array_info(&s.psize_arr)[1]),
        0x898B => i(array_info(&s.psize_arr)[2]),
        0x8B9F => i(array_info(&s.psize_arr)[3]),
        _ => None,
    }
}

fn matrix_mode(m: &mut Machine) {
    let (mode,): (u32,) = m.args();
    if !matches!(mode, MODELVIEW | PROJECTION | TEXTURE | MATRIX_PALETTE) {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    if let Some(c) = ctx(m) {
        c.matrix_mode = mode;
    }
}

fn apply(m: &mut Machine, f: impl FnOnce(&Mat) -> Mat) {
    let unit = m.fw.gles.active_unit;
    let Some(s) = ctx(m).map(|c| c.stack(unit)) else {
        return;
    };
    if let Some(top) = s.last_mut() {
        *top = f(top);
    }
}

fn load_identity(m: &mut Machine) {
    apply(m, |_| IDENT);
}

fn mat_from(v: &[f32]) -> Mat {
    let mut r = [0.0; 16];
    r.copy_from_slice(&v[..16]);
    r
}

fn load_matrixf(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = mat_from(&read_f32s(m, p, 16));
    apply(m, |_| v);
}

fn load_matrixx(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = mat_from(&read_fxs(m, p, 16));
    apply(m, |_| v);
}

fn mult_matrixf(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = mat_from(&read_f32s(m, p, 16));
    apply(m, |t| mul(t, &v));
}

fn mult_matrixx(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = mat_from(&read_fxs(m, p, 16));
    apply(m, |t| mul(t, &v));
}

fn translate(m: &mut Machine, x: f32, y: f32, z: f32) {
    let mut t = IDENT;
    t[12] = x;
    t[13] = y;
    t[14] = z;
    apply(m, |c| mul(c, &t));
}

fn translatef(m: &mut Machine) {
    let (x, y, z): (f32, f32, f32) = m.args();
    translate(m, x, y, z);
}

fn translatex(m: &mut Machine) {
    let (x, y, z): (i32, i32, i32) = m.args();
    translate(m, fx(x), fx(y), fx(z));
}

fn scale(m: &mut Machine, x: f32, y: f32, z: f32) {
    let mut t = IDENT;
    t[0] = x;
    t[5] = y;
    t[10] = z;
    apply(m, |c| mul(c, &t));
}

fn scalef(m: &mut Machine) {
    let (x, y, z): (f32, f32, f32) = m.args();
    scale(m, x, y, z);
}

fn scalex(m: &mut Machine) {
    let (x, y, z): (i32, i32, i32) = m.args();
    scale(m, fx(x), fx(y), fx(z));
}

fn rotate(m: &mut Machine, angle: f32, x: f32, y: f32, z: f32) {
    let len = (x * x + y * y + z * z).sqrt();
    if len == 0.0 {
        if !require_context(m) {
            return;
        }
        return;
    }
    let (x, y, z) = (x / len, y / len, z / len);
    let (s, c) = angle.to_radians().sin_cos();
    let k = 1.0 - c;
    let r = [
        x * x * k + c,
        y * x * k + z * s,
        x * z * k - y * s,
        0.0,
        x * y * k - z * s,
        y * y * k + c,
        y * z * k + x * s,
        0.0,
        x * z * k + y * s,
        y * z * k - x * s,
        z * z * k + c,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    apply(m, |cur| mul(cur, &r));
}

fn rotatef(m: &mut Machine) {
    let (a, x, y, z): (f32, f32, f32, f32) = m.args();
    rotate(m, a, x, y, z);
}

fn rotatex(m: &mut Machine) {
    let (a, x, y, z): (i32, i32, i32, i32) = m.args();
    rotate(m, fx(a), fx(x), fx(y), fx(z));
}

fn ortho(m: &mut Machine, l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) {
    if l == r || b == t || n == f {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    let o = [
        2.0 / (r - l),
        0.0,
        0.0,
        0.0,
        0.0,
        2.0 / (t - b),
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 / (f - n),
        0.0,
        -(r + l) / (r - l),
        -(t + b) / (t - b),
        -(f + n) / (f - n),
        1.0,
    ];
    apply(m, |c| mul(c, &o));
}

fn orthof(m: &mut Machine) {
    let (l, r, b, t, n, f): (f32, f32, f32, f32, f32, f32) = m.args();
    ortho(m, l, r, b, t, n, f);
}

fn orthox(m: &mut Machine) {
    let (l, r, b, t, n, f): (i32, i32, i32, i32, i32, i32) = m.args();
    ortho(m, fx(l), fx(r), fx(b), fx(t), fx(n), fx(f));
}

fn frustum(m: &mut Machine, l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) {
    if n <= 0.0 || f <= 0.0 || l == r || b == t || n == f {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    let o = [
        2.0 * n / (r - l),
        0.0,
        0.0,
        0.0,
        0.0,
        2.0 * n / (t - b),
        0.0,
        0.0,
        (r + l) / (r - l),
        (t + b) / (t - b),
        -(f + n) / (f - n),
        -1.0,
        0.0,
        0.0,
        -2.0 * f * n / (f - n),
        0.0,
    ];
    apply(m, |c| mul(c, &o));
}

fn frustumf(m: &mut Machine) {
    let (l, r, b, t, n, f): (f32, f32, f32, f32, f32, f32) = m.args();
    frustum(m, l, r, b, t, n, f);
}

fn frustumx(m: &mut Machine) {
    let (l, r, b, t, n, f): (i32, i32, i32, i32, i32, i32) = m.args();
    frustum(m, fx(l), fx(r), fx(b), fx(t), fx(n), fx(f));
}

fn push_matrix(m: &mut Machine) {
    let unit = m.fw.gles.active_unit;
    let Some(s) = ctx(m).map(|c| c.stack(unit)) else {
        return;
    };
    if s.len() >= STACK_DEPTH {
        set_error(m, 0x0503);
        return;
    }
    let top = *s.last().unwrap_or(&IDENT);
    s.push(top);
}

fn pop_matrix(m: &mut Machine) {
    let unit = m.fw.gles.active_unit;
    let Some(s) = ctx(m).map(|c| c.stack(unit)) else {
        return;
    };
    if s.len() <= 1 {
        set_error(m, 0x0504);
        return;
    }
    s.pop();
}

fn set_color(m: &mut Machine, c: [f32; 4]) {
    let Some(s) = ctx(m) else {
        return;
    };
    s.color = c;
    if s.color_material {
        s.material.ambient = c;
        s.material.diffuse = c;
    }
}

fn color4f(m: &mut Machine) {
    let (r, g, b, a): (f32, f32, f32, f32) = m.args();
    set_color(m, [r, g, b, a]);
}

fn color4ub(m: &mut Machine) {
    let (r, g, b, a): (u8, u8, u8, u8) = m.args();
    set_color(m, [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0]);
}

fn color4x(m: &mut Machine) {
    let (r, g, b, a): (i32, i32, i32, i32) = m.args();
    set_color(m, [fx(r), fx(g), fx(b), fx(a)]);
}

fn normal3f(m: &mut Machine) {
    let (x, y, z): (f32, f32, f32) = m.args();
    if let Some(c) = ctx(m) {
        c.normal = [x, y, z];
    }
}

fn normal3x(m: &mut Machine) {
    let (x, y, z): (i32, i32, i32) = m.args();
    if let Some(c) = ctx(m) {
        c.normal = [fx(x), fx(y), fx(z)];
    }
}

fn multi_tex_coord(m: &mut Machine, target: u32, v: [f32; 4]) {
    let unit = target.wrapping_sub(gl::TEXTURE0) as usize;
    if unit >= MAX_UNITS {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    if let Some(c) = ctx(m) {
        c.texcoord[unit] = v;
    }
}

fn multi_tex_coord4f(m: &mut Machine) {
    let (t, s, tt, r, q): (u32, f32, f32, f32, f32) = m.args();
    multi_tex_coord(m, t, [s, tt, r, q]);
}

fn multi_tex_coord4x(m: &mut Machine) {
    let (t, s, tt, r, q): (u32, i32, i32, i32, i32) = m.args();
    multi_tex_coord(m, t, [fx(s), fx(tt), fx(r), fx(q)]);
}

fn client_active_texture(m: &mut Machine) {
    let (t,): (u32,) = m.args();
    let unit = t.wrapping_sub(gl::TEXTURE0) as usize;
    if unit >= MAX_UNITS {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    if let Some(c) = ctx(m) {
        c.client_unit = unit;
    }
}

fn client_state(m: &mut Machine, on: bool) {
    let (arr,): (u32,) = m.args();
    let Some(s) = ctx(m) else {
        return;
    };
    let cu = s.client_unit;
    match arr {
        VERTEX_ARRAY => s.vertex_arr.enabled = on,
        NORMAL_ARRAY => s.normal_arr.enabled = on,
        COLOR_ARRAY => s.color_arr.enabled = on,
        TEXTURE_COORD_ARRAY => s.tex_arr[cu].enabled = on,
        POINT_SIZE_ARRAY => s.psize_arr.enabled = on,
        MATRIX_INDEX_ARRAY => s.midx_arr.enabled = on,
        WEIGHT_ARRAY => s.weight_arr.enabled = on,
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn enable_client_state(m: &mut Machine) {
    client_state(m, true)
}

fn disable_client_state(m: &mut Machine) {
    client_state(m, false)
}

fn make_array(m: &mut Machine, size: i32, ty: u32, stride: i32, ptr: GuestPtr, allowed: (&[i32], &[u32]), normalized: bool) -> Option<Attrib> {
    let (sizes, types) = allowed;
    if !require_context(m) {
        return None;
    }
    if !sizes.contains(&size) || stride < 0 {
        set_error(m, gl::INVALID_VALUE);
        return None;
    }
    if !types.contains(&ty) {
        set_error(m, gl::INVALID_ENUM);
        return None;
    }
    let normalized = normalized && ty != gl::FIXED && ty != gl::FLOAT;
    Some(Attrib { enabled: false, size, ty, normalized, stride, ptr, buffer: m.fw.gles.array_buffer })
}

fn keep_enabled(old: &Attrib, mut a: Attrib) -> Attrib {
    a.enabled = old.enabled;
    a
}

fn vertex_pointer(m: &mut Machine) {
    let (size, ty, stride, ptr): (i32, u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, size, ty, stride, ptr, (&[2, 3, 4], &[gl::BYTE, gl::SHORT, gl::FIXED, gl::FLOAT]), false) {
        let s = st(m);
        s.vertex_arr = keep_enabled(&s.vertex_arr, a);
    }
}

fn color_pointer(m: &mut Machine) {
    let (size, ty, stride, ptr): (i32, u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, size, ty, stride, ptr, (&[4], &[gl::UNSIGNED_BYTE, gl::FIXED, gl::FLOAT]), true) {
        let s = st(m);
        s.color_arr = keep_enabled(&s.color_arr, a);
    }
}

fn matrix_index_pointer(m: &mut Machine) {
    let (size, ty, stride, ptr): (i32, u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, size, ty, stride, ptr, (&[1, 2, 3, 4], &[gl::UNSIGNED_BYTE]), false) {
        let s = st(m);
        s.midx_arr = keep_enabled(&s.midx_arr, a);
    }
}

fn weight_pointer(m: &mut Machine) {
    let (size, ty, stride, ptr): (i32, u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, size, ty, stride, ptr, (&[1, 2, 3, 4], &[gl::FIXED, gl::FLOAT]), false) {
        let s = st(m);
        s.weight_arr = keep_enabled(&s.weight_arr, a);
    }
}

fn current_palette_matrix(m: &mut Machine) {
    let (index,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if index as usize >= PALETTE_SIZE {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if let Some(c) = ctx(m) {
        c.cur_palette = index as usize;
    }
}

fn load_palette_from_modelview(m: &mut Machine) {
    if !require_context(m) {
        return;
    }
    let Some(s) = ctx(m) else {
        return;
    };
    let mv = s.mv();
    let cur = s.cur_palette;
    if let Some(top) = s.palette[cur].last_mut() {
        *top = mv;
    }
}

fn draw_texsv(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v: Vec<f32> = (0..5).map(|i| m.mem().read_u16(p + i * 2) as i16 as f32).collect();
    draw_tex(m, v[0], v[1], v[2], v[3], v[4]);
}

fn normal_pointer(m: &mut Machine) {
    let (ty, stride, ptr): (u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, 3, ty, stride, ptr, (&[3], &[gl::BYTE, gl::SHORT, gl::FIXED, gl::FLOAT]), true) {
        let s = st(m);
        s.normal_arr = keep_enabled(&s.normal_arr, a);
    }
}

fn tex_coord_pointer(m: &mut Machine) {
    let (size, ty, stride, ptr): (i32, u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, size, ty, stride, ptr, (&[2, 3, 4], &[gl::BYTE, gl::SHORT, gl::FIXED, gl::FLOAT]), false) {
        let s = st(m);
        let cu = s.client_unit;
        s.tex_arr[cu] = keep_enabled(&s.tex_arr[cu], a);
    }
}

fn point_size_pointer(m: &mut Machine) {
    let (ty, stride, ptr): (u32, i32, GuestPtr) = m.args();
    if let Some(a) = make_array(m, 1, ty, stride, ptr, (&[1], &[gl::FIXED, gl::FLOAT]), false) {
        let s = st(m);
        s.psize_arr = keep_enabled(&s.psize_arr, a);
    }
}

fn get_pointerv(m: &mut Machine) {
    let (pname, out): (u32, GuestPtr) = m.args();
    let Some(s) = ctx(m) else {
        return;
    };
    let cu = s.client_unit;
    let p = match pname {
        0x808E => s.vertex_arr.ptr,
        0x808F => s.normal_arr.ptr,
        0x8090 => s.color_arr.ptr,
        0x8092 => s.tex_arr[cu].ptr,
        0x898C => s.psize_arr.ptr,
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return;
        }
    };
    m.mem_mut().write_u32(out, p);
}

fn light_index(m: &mut Machine, light: u32) -> Option<usize> {
    if !require_context(m) {
        return None;
    }
    let i = light.wrapping_sub(CAP_LIGHT0) as usize;
    if i >= LIGHTS {
        set_error(m, gl::INVALID_ENUM);
        return None;
    }
    Some(i)
}

fn light_count(pname: u32) -> usize {
    match pname {
        AMBIENT | DIFFUSE | SPECULAR | POSITION => 4,
        SPOT_DIRECTION => 3,
        _ => 1,
    }
}

fn set_light(m: &mut Machine, light: u32, pname: u32, v: &[f32]) {
    let Some(i) = light_index(m, light) else {
        return;
    };
    let s = st(m);
    let mv = s.mv();
    let l = &mut s.lights[i];
    match pname {
        AMBIENT => l.ambient.copy_from_slice(&v[..4]),
        DIFFUSE => l.diffuse.copy_from_slice(&v[..4]),
        SPECULAR => l.specular.copy_from_slice(&v[..4]),
        POSITION => l.position = xform(&mv, [v[0], v[1], v[2], v[3]]),
        SPOT_DIRECTION => {
            let d = xform(&mv, [v[0], v[1], v[2], 0.0]);
            l.spot_dir = [d[0], d[1], d[2]];
        }
        SPOT_EXPONENT if (0.0..=128.0).contains(&v[0]) => l.spot_exp = v[0],
        SPOT_CUTOFF if (0.0..=90.0).contains(&v[0]) || v[0] == 180.0 => l.spot_cutoff = v[0],
        CONSTANT_ATTENUATION if v[0] >= 0.0 => l.att[0] = v[0],
        LINEAR_ATTENUATION if v[0] >= 0.0 => l.att[1] = v[0],
        QUADRATIC_ATTENUATION if v[0] >= 0.0 => l.att[2] = v[0],
        SPOT_EXPONENT | SPOT_CUTOFF | CONSTANT_ATTENUATION | LINEAR_ATTENUATION | QUADRATIC_ATTENUATION => set_error(m, gl::INVALID_VALUE),
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn lightf(m: &mut Machine) {
    let (l, p, v): (u32, u32, f32) = m.args();
    if light_count(p) != 1 {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    set_light(m, l, p, &[v]);
}

fn lightx(m: &mut Machine) {
    let (l, p, v): (u32, u32, i32) = m.args();
    if light_count(p) != 1 {
        if !require_context(m) {
            return;
        }
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    set_light(m, l, p, &[fx(v)]);
}

fn lightfv(m: &mut Machine) {
    let (l, p, ptr): (u32, u32, GuestPtr) = m.args();
    let v = read_f32s(m, ptr, light_count(p));
    set_light(m, l, p, &v);
}

fn lightxv(m: &mut Machine) {
    let (l, p, ptr): (u32, u32, GuestPtr) = m.args();
    let v = read_fxs(m, ptr, light_count(p));
    set_light(m, l, p, &v);
}

fn light_values(m: &mut Machine, light: u32, pname: u32) -> Option<Vec<f32>> {
    let i = light_index(m, light)?;
    let l = st(m).lights[i];
    Some(match pname {
        AMBIENT => l.ambient.to_vec(),
        DIFFUSE => l.diffuse.to_vec(),
        SPECULAR => l.specular.to_vec(),
        POSITION => l.position.to_vec(),
        SPOT_DIRECTION => l.spot_dir.to_vec(),
        SPOT_EXPONENT => vec![l.spot_exp],
        SPOT_CUTOFF => vec![l.spot_cutoff],
        CONSTANT_ATTENUATION => vec![l.att[0]],
        LINEAR_ATTENUATION => vec![l.att[1]],
        QUADRATIC_ATTENUATION => vec![l.att[2]],
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return None;
        }
    })
}

fn write_f32s(m: &mut Machine, out: GuestPtr, v: &[f32]) {
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_f32(out + i as u32 * 4, *x);
    }
}

fn write_fxs(m: &mut Machine, out: GuestPtr, v: &[f32]) {
    for (i, x) in v.iter().enumerate() {
        m.mem_mut().write_u32(out + i as u32 * 4, to_fx(*x) as u32);
    }
}

fn get_lightfv(m: &mut Machine) {
    let (l, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = light_values(m, l, p) {
        write_f32s(m, out, &v);
    }
}

fn get_lightxv(m: &mut Machine) {
    let (l, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = light_values(m, l, p) {
        write_fxs(m, out, &v);
    }
}

fn material_count(pname: u32) -> usize {
    if pname == SHININESS {
        1
    } else {
        4
    }
}

fn set_material(m: &mut Machine, face: u32, pname: u32, v: &[f32]) {
    if !require_context(m) {
        return;
    }
    if face != FRONT_AND_BACK {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    let s = st(m);
    let mt = &mut s.material;
    match pname {
        AMBIENT => mt.ambient.copy_from_slice(&v[..4]),
        DIFFUSE => mt.diffuse.copy_from_slice(&v[..4]),
        SPECULAR => mt.specular.copy_from_slice(&v[..4]),
        EMISSION => mt.emission.copy_from_slice(&v[..4]),
        AMBIENT_AND_DIFFUSE => {
            mt.ambient.copy_from_slice(&v[..4]);
            mt.diffuse.copy_from_slice(&v[..4]);
        }
        SHININESS if (0.0..=128.0).contains(&v[0]) => mt.shininess = v[0],
        SHININESS => set_error(m, gl::INVALID_VALUE),
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn materialf(m: &mut Machine) {
    let (f, p, v): (u32, u32, f32) = m.args();
    set_material(m, f, p, &[v; 4]);
}

fn materialx(m: &mut Machine) {
    let (f, p, v): (u32, u32, i32) = m.args();
    set_material(m, f, p, &[fx(v); 4]);
}

fn materialfv(m: &mut Machine) {
    let (f, p, ptr): (u32, u32, GuestPtr) = m.args();
    let mut v = read_f32s(m, ptr, material_count(p));
    v.resize(4, 0.0);
    set_material(m, f, p, &v);
}

fn materialxv(m: &mut Machine) {
    let (f, p, ptr): (u32, u32, GuestPtr) = m.args();
    let mut v = read_fxs(m, ptr, material_count(p));
    v.resize(4, 0.0);
    set_material(m, f, p, &v);
}

fn material_values(m: &mut Machine, face: u32, pname: u32) -> Option<Vec<f32>> {
    if !require_context(m) {
        return None;
    }
    if face != 0x0404 && face != 0x0405 {
        set_error(m, gl::INVALID_ENUM);
        return None;
    }
    let mt = st(m).material;
    Some(match pname {
        AMBIENT => mt.ambient.to_vec(),
        DIFFUSE => mt.diffuse.to_vec(),
        SPECULAR => mt.specular.to_vec(),
        EMISSION => mt.emission.to_vec(),
        SHININESS => vec![mt.shininess],
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return None;
        }
    })
}

fn get_materialfv(m: &mut Machine) {
    let (f, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = material_values(m, f, p) {
        write_f32s(m, out, &v);
    }
}

fn get_materialxv(m: &mut Machine) {
    let (f, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some(v) = material_values(m, f, p) {
        write_fxs(m, out, &v);
    }
}

fn set_light_model(m: &mut Machine, pname: u32, v: &[f32]) {
    let Some(s) = ctx(m) else {
        return;
    };
    match pname {
        LIGHT_MODEL_AMBIENT if v.len() >= 4 => s.scene_ambient.copy_from_slice(&v[..4]),
        LIGHT_MODEL_TWO_SIDE => s.two_side = v[0] != 0.0,
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn light_model_count(pname: u32) -> usize {
    if pname == LIGHT_MODEL_AMBIENT {
        4
    } else {
        1
    }
}

fn light_modelf(m: &mut Machine) {
    let (p, v): (u32, f32) = m.args();
    set_light_model(m, p, &[v]);
}

fn light_modelx(m: &mut Machine) {
    let (p, v): (u32, i32) = m.args();
    set_light_model(m, p, &[fx(v)]);
}

fn light_modelfv(m: &mut Machine) {
    let (p, ptr): (u32, GuestPtr) = m.args();
    let v = read_f32s(m, ptr, light_model_count(p));
    set_light_model(m, p, &v);
}

fn light_modelxv(m: &mut Machine) {
    let (p, ptr): (u32, GuestPtr) = m.args();
    let v = read_fxs(m, ptr, light_model_count(p));
    set_light_model(m, p, &v);
}

fn set_fog(m: &mut Machine, pname: u32, v: &[f32], raw_mode: i32) {
    let Some(s) = ctx(m) else {
        return;
    };
    match pname {
        FOG_MODE => {
            let mode = raw_mode as u32;
            if matches!(mode, sh::FOG_LINEAR | sh::FOG_EXP | sh::FOG_EXP2) {
                s.fog_mode = mode;
            } else {
                set_error(m, gl::INVALID_ENUM);
            }
        }
        FOG_DENSITY if v[0] >= 0.0 => s.fog_density = v[0],
        FOG_DENSITY => set_error(m, gl::INVALID_VALUE),
        FOG_START => s.fog_start = v[0],
        FOG_END => s.fog_end = v[0],
        FOG_COLOR if v.len() >= 4 => {
            for (d, x) in s.fog_color.iter_mut().zip(v) {
                *d = x.clamp(0.0, 1.0);
            }
        }
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn fog_count(pname: u32) -> usize {
    if pname == FOG_COLOR {
        4
    } else {
        1
    }
}

fn fogf(m: &mut Machine) {
    let (p, v): (u32, f32) = m.args();
    set_fog(m, p, &[v], v as i32);
}

fn fogx(m: &mut Machine) {
    let (p, v): (u32, i32) = m.args();
    set_fog(m, p, &[fx(v)], v);
}

fn fogfv(m: &mut Machine) {
    let (p, ptr): (u32, GuestPtr) = m.args();
    let v = read_f32s(m, ptr, fog_count(p));
    let raw = v[0] as i32;
    set_fog(m, p, &v, raw);
}

fn fogxv(m: &mut Machine) {
    let (p, ptr): (u32, GuestPtr) = m.args();
    let raw = read_ints(m, ptr, fog_count(p));
    let v: Vec<f32> = raw.iter().map(|x| fx(*x)).collect();
    set_fog(m, p, &v, raw[0]);
}

fn set_alpha_func(m: &mut Machine, func: u32, r: f32) {
    let Some(s) = ctx(m) else {
        return;
    };
    if !(0x0200..=0x0207).contains(&func) {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    s.alpha_func = func;
    s.alpha_ref = r.clamp(0.0, 1.0);
}

fn alpha_func(m: &mut Machine) {
    let (f, r): (u32, f32) = m.args();
    set_alpha_func(m, f, r);
}

fn alpha_funcx(m: &mut Machine) {
    let (f, r): (u32, i32) = m.args();
    set_alpha_func(m, f, fx(r));
}

fn shade_model(m: &mut Machine) {
    let (mode,): (u32,) = m.args();
    let Some(s) = ctx(m) else {
        return;
    };
    if mode == SMOOTH || mode == FLAT {
        s.shade = mode;
    } else {
        set_error(m, gl::INVALID_ENUM);
    }
}

fn logic_op(m: &mut Machine) {
    let (op,): (u32,) = m.args();
    let Some(s) = ctx(m) else {
        return;
    };
    if (0x1500..=0x150F).contains(&op) {
        s.logic_mode = op;
    } else {
        set_error(m, gl::INVALID_ENUM);
    }
}

fn set_point_size(m: &mut Machine, v: f32) {
    let Some(s) = ctx(m) else {
        return;
    };
    if v <= 0.0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    s.point_size = v;
}

fn point_size(m: &mut Machine) {
    let (v,): (f32,) = m.args();
    set_point_size(m, v);
}

fn point_sizex(m: &mut Machine) {
    let (v,): (i32,) = m.args();
    set_point_size(m, fx(v));
}

fn set_point_param(m: &mut Machine, pname: u32, v: &[f32]) {
    let Some(s) = ctx(m) else {
        return;
    };
    match pname {
        POINT_SIZE_MIN if v[0] >= 0.0 => s.point_min = v[0],
        POINT_SIZE_MAX if v[0] >= 0.0 => s.point_max = v[0],
        POINT_FADE_THRESHOLD if v[0] >= 0.0 => s.point_fade = v[0],
        POINT_DISTANCE_ATTENUATION if v.len() >= 3 => s.point_att.copy_from_slice(&v[..3]),
        POINT_SIZE_MIN | POINT_SIZE_MAX | POINT_FADE_THRESHOLD => set_error(m, gl::INVALID_VALUE),
        _ => set_error(m, gl::INVALID_ENUM),
    }
}

fn point_param_count(pname: u32) -> usize {
    if pname == POINT_DISTANCE_ATTENUATION {
        3
    } else {
        1
    }
}

fn point_parameterf(m: &mut Machine) {
    let (p, v): (u32, f32) = m.args();
    set_point_param(m, p, &[v]);
}

fn point_parameterx(m: &mut Machine) {
    let (p, v): (u32, i32) = m.args();
    set_point_param(m, p, &[fx(v)]);
}

fn point_parameterfv(m: &mut Machine) {
    let (p, ptr): (u32, GuestPtr) = m.args();
    let v = read_f32s(m, ptr, point_param_count(p));
    set_point_param(m, p, &v);
}

fn point_parameterxv(m: &mut Machine) {
    let (p, ptr): (u32, GuestPtr) = m.args();
    let v = read_fxs(m, ptr, point_param_count(p));
    set_point_param(m, p, &v);
}

fn set_clip_plane(m: &mut Machine, plane: u32, eq: &[f32]) {
    if !require_context(m) {
        return;
    }
    let i = plane.wrapping_sub(CAP_CLIP_PLANE0) as usize;
    if i >= CLIP_PLANES {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    let s = st(m);
    let inv = inverse(&s.mv()).unwrap_or(IDENT);
    let p = [eq[0], eq[1], eq[2], eq[3]];
    let mut r = [0.0; 4];
    for (c, out) in r.iter_mut().enumerate() {
        *out = p[0] * inv[c * 4] + p[1] * inv[c * 4 + 1] + p[2] * inv[c * 4 + 2] + p[3] * inv[c * 4 + 3];
    }
    s.clip[i] = r;
}

fn clip_planef(m: &mut Machine) {
    let (plane, ptr): (u32, GuestPtr) = m.args();
    let v = read_f32s(m, ptr, 4);
    set_clip_plane(m, plane, &v);
}

fn clip_planex(m: &mut Machine) {
    let (plane, ptr): (u32, GuestPtr) = m.args();
    let v = read_fxs(m, ptr, 4);
    set_clip_plane(m, plane, &v);
}

fn clip_values(m: &mut Machine, plane: u32) -> Option<[f32; 4]> {
    if !require_context(m) {
        return None;
    }
    let i = plane.wrapping_sub(CAP_CLIP_PLANE0) as usize;
    if i >= CLIP_PLANES {
        set_error(m, gl::INVALID_ENUM);
        return None;
    }
    Some(st(m).clip[i])
}

fn get_clip_planef(m: &mut Machine) {
    let (plane, out): (u32, GuestPtr) = m.args();
    if let Some(v) = clip_values(m, plane) {
        write_f32s(m, out, &v);
    }
}

fn get_clip_planex(m: &mut Machine) {
    let (plane, out): (u32, GuestPtr) = m.args();
    if let Some(v) = clip_values(m, plane) {
        write_fxs(m, out, &v);
    }
}

fn combine_slot(pname: u32) -> Option<usize> {
    Some(match pname {
        COMBINE_RGB => 0,
        COMBINE_ALPHA => 1,
        0x8580..=0x8582 => 2 + (pname - 0x8580) as usize,
        0x8588..=0x858A => 5 + (pname - 0x8588) as usize,
        0x8590..=0x8592 => 8 + (pname - 0x8590) as usize,
        0x8598..=0x859A => 11 + (pname - 0x8598) as usize,
        _ => return None,
    })
}

fn valid_combine(slot: usize, v: u32) -> bool {
    match slot {
        0 => matches!(v, sh::REPLACE | sh::MODULATE | sh::ADD | sh::ADD_SIGNED | sh::INTERPOLATE | sh::SUBTRACT | sh::DOT3_RGB | sh::DOT3_RGBA),
        1 => matches!(v, sh::REPLACE | sh::MODULATE | sh::ADD | sh::ADD_SIGNED | sh::INTERPOLATE | sh::SUBTRACT),
        2..=7 => matches!(v, sh::TEXTURE | sh::CONSTANT | sh::PRIMARY_COLOR | sh::PREVIOUS),
        8..=10 => matches!(v, sh::SRC_COLOR | sh::ONE_MINUS_SRC_COLOR | sh::SRC_ALPHA | sh::ONE_MINUS_SRC_ALPHA),
        _ => matches!(v, sh::SRC_ALPHA | sh::ONE_MINUS_SRC_ALPHA),
    }
}

fn set_tex_env(m: &mut Machine, target: u32, pname: u32, v: &[f32], raw: i32) {
    let unit = m.fw.gles.active_unit;
    let Some(s) = ctx(m) else {
        return;
    };
    let e = &mut s.env[unit];
    if target == CAP_POINT_SPRITE && pname == COORD_REPLACE {
        e.coord_replace = raw != 0;
        return;
    }
    if target != TEXTURE_ENV {
        set_error(m, gl::INVALID_ENUM);
        return;
    }
    match pname {
        TEXTURE_ENV_MODE => {
            let mode = raw as u32;
            if matches!(mode, sh::REPLACE | sh::MODULATE | sh::DECAL | sh::BLEND | sh::ADD | sh::COMBINE) {
                e.mode = mode;
            } else {
                set_error(m, gl::INVALID_ENUM);
            }
        }
        TEXTURE_ENV_COLOR if v.len() >= 4 => {
            for (d, x) in e.color.iter_mut().zip(v) {
                *d = x.clamp(0.0, 1.0);
            }
        }
        RGB_SCALE | ALPHA_SCALE => {
            if v[0] == 1.0 || v[0] == 2.0 || v[0] == 4.0 {
                if pname == RGB_SCALE {
                    e.rgb_scale = v[0];
                } else {
                    e.alpha_scale = v[0];
                }
            } else {
                set_error(m, gl::INVALID_VALUE);
            }
        }
        p => match combine_slot(p) {
            Some(slot) if valid_combine(slot, raw as u32) => e.combine[slot] = raw as u32,
            _ => set_error(m, gl::INVALID_ENUM),
        },
    }
}

fn env_count(pname: u32) -> usize {
    if pname == TEXTURE_ENV_COLOR {
        4
    } else {
        1
    }
}

fn tex_envf(m: &mut Machine) {
    let (t, p, v): (u32, u32, f32) = m.args();
    set_tex_env(m, t, p, &[v], v as i32);
}

fn tex_envi(m: &mut Machine) {
    let (t, p, v): (u32, u32, i32) = m.args();
    set_tex_env(m, t, p, &[v as f32], v);
}

fn tex_envx(m: &mut Machine) {
    let (t, p, v): (u32, u32, i32) = m.args();
    let f = if matches!(p, RGB_SCALE | ALPHA_SCALE) { fx(v) } else { v as f32 };
    set_tex_env(m, t, p, &[f], v);
}

fn tex_envfv(m: &mut Machine) {
    let (t, p, ptr): (u32, u32, GuestPtr) = m.args();
    let v = read_f32s(m, ptr, env_count(p));
    let raw = v[0] as i32;
    set_tex_env(m, t, p, &v, raw);
}

fn tex_enviv(m: &mut Machine) {
    let (t, p, ptr): (u32, u32, GuestPtr) = m.args();
    let raw = read_ints(m, ptr, env_count(p));
    let v: Vec<f32> = if p == TEXTURE_ENV_COLOR {
        raw.iter().map(|x| (*x as f64 / 2147483647.0) as f32).collect()
    } else {
        raw.iter().map(|x| *x as f32).collect()
    };
    set_tex_env(m, t, p, &v, raw[0]);
}

fn tex_envxv(m: &mut Machine) {
    let (t, p, ptr): (u32, u32, GuestPtr) = m.args();
    let raw = read_ints(m, ptr, env_count(p));
    let v: Vec<f32> = if matches!(p, TEXTURE_ENV_COLOR | RGB_SCALE | ALPHA_SCALE) {
        raw.iter().map(|x| fx(*x)).collect()
    } else {
        raw.iter().map(|x| *x as f32).collect()
    };
    set_tex_env(m, t, p, &v, raw[0]);
}

fn tex_env_values(m: &mut Machine, target: u32, pname: u32) -> Option<(Vec<f32>, bool)> {
    let unit = m.fw.gles.active_unit;
    let e = ctx(m).map(|c| c.env[unit])?;
    if target == CAP_POINT_SPRITE && pname == COORD_REPLACE {
        return Some((vec![e.coord_replace as i32 as f32], false));
    }
    if target != TEXTURE_ENV {
        set_error(m, gl::INVALID_ENUM);
        return None;
    }
    Some(match pname {
        TEXTURE_ENV_MODE => (vec![e.mode as f32], false),
        TEXTURE_ENV_COLOR => (e.color.to_vec(), true),
        RGB_SCALE => (vec![e.rgb_scale], true),
        ALPHA_SCALE => (vec![e.alpha_scale], true),
        p => match combine_slot(p) {
            Some(slot) => (vec![e.combine[slot] as f32], false),
            None => {
                set_error(m, gl::INVALID_ENUM);
                return None;
            }
        },
    })
}

fn get_tex_envfv(m: &mut Machine) {
    let (t, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some((v, _)) = tex_env_values(m, t, p) {
        write_f32s(m, out, &v);
    }
}

fn get_tex_enviv(m: &mut Machine) {
    let (t, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some((v, color)) = tex_env_values(m, t, p) {
        for (i, x) in v.iter().enumerate() {
            let iv = if color && p == TEXTURE_ENV_COLOR { (*x as f64 * 2147483647.0) as i32 } else { *x as i32 };
            m.mem_mut().write_u32(out + i as u32 * 4, iv as u32);
        }
    }
}

fn get_tex_envxv(m: &mut Machine) {
    let (t, p, out): (u32, u32, GuestPtr) = m.args();
    if let Some((v, scaled)) = tex_env_values(m, t, p) {
        for (i, x) in v.iter().enumerate() {
            let iv = if scaled { to_fx(*x) } else { *x as i32 };
            m.mem_mut().write_u32(out + i as u32 * 4, iv as u32);
        }
    }
}

fn clear_colorx(m: &mut Machine) {
    let (r, g, b, a): (i32, i32, i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).ClearColor(fx(r), fx(g), fx(b), fx(a)) };
}

fn clear_depthx(m: &mut Machine) {
    let (d,): (i32,) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).ClearDepthf(fx(d)) };
}

fn depth_rangex(m: &mut Machine) {
    let (n, f): (i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).DepthRangef(fx(n), fx(f)) };
}

fn line_widthx(m: &mut Machine) {
    let (w,): (i32,) = m.args();
    if !require_context(m) {
        return;
    }
    super::scale::line_width(m, fx(w));
}

fn polygon_offsetx(m: &mut Machine) {
    let (f, u): (i32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    super::scale::polygon_offset(m, fx(f), fx(u));
}

fn sample_coveragex(m: &mut Machine) {
    let (v, inv): (i32, u8) = m.args();
    if !require_context(m) {
        return;
    }
    unsafe { host_gl(m).SampleCoverage(fx(v), inv) };
}

fn build_key(m: &mut Machine, mode: u32, drawtex: bool) -> Key {
    let bases: Vec<Option<u32>> = (0..MAX_UNITS).map(|u| tex::complete_base(m, u)).collect();
    let points = mode == gl::POINTS && !drawtex;
    let samples = if points && st(m).multisample { super::current_binding(m, gl::SAMPLE_BUFFERS) } else { 0 };
    let s = st(m);
    let mut k = Key {
        lighting: s.lighting && !drawtex,
        two_side: s.two_side,
        color_material: s.color_material,
        normalize: s.normalize,
        rescale: s.rescale,
        flat: s.shade == FLAT,
        fog: if s.fog { s.fog_mode } else { 0 },
        alpha_func: if s.alpha_test { s.alpha_func } else { 0 },
        points,
        point_smooth: s.point_smooth,
        point_size_array: s.psize_arr.enabled,
        fade: samples > 0,
        drawtex,
        palette: if s.palette_on && !drawtex { s.weight_arr.size.clamp(1, VERTEX_UNITS) as u8 } else { 0 },
        ..Default::default()
    };
    if k.lighting {
        for (i, on) in s.light_on.iter().enumerate() {
            if *on {
                k.lights |= 1 << i;
            }
        }
    }
    if !drawtex {
        for (i, on) in s.clip_on.iter().enumerate() {
            if *on {
                k.clip |= 1 << i;
            }
        }
    }
    for u in 0..MAX_UNITS {
        if !s.tex2d[u] {
            continue;
        }
        let Some(base) = bases[u] else {
            continue;
        };
        let e = &s.env[u];
        k.units.push(UnitKey {
            unit: u as u8,
            base,
            mode: e.mode,
            combine: if e.mode == sh::COMBINE { e.combine } else { [0; 14] },
            coord_replace: s.point_sprite && e.coord_replace,
        });
    }
    k
}

unsafe fn compile(g: &gl::Gles2, kind: u32, src: &str) -> Result<u32, String> {
    let sh = g.CreateShader(kind);
    let p = src.as_ptr() as *const gl::types::GLchar;
    let l = src.len() as i32;
    g.ShaderSource(sh, 1, &p, &l);
    g.CompileShader(sh);
    let mut ok = 0;
    g.GetShaderiv(sh, gl::COMPILE_STATUS, &mut ok);
    if ok == 0 {
        let mut buf = vec![0u8; 4096];
        let mut len = 0;
        g.GetShaderInfoLog(sh, 4096, &mut len, buf.as_mut_ptr().cast());
        return Err(String::from_utf8_lossy(&buf[..len.max(0) as usize]).into_owned());
    }
    Ok(sh)
}

fn program_for(m: &mut Machine, key: &Key) -> u32 {
    if let Some(p) = st(m).programs.get(key) {
        return p.id;
    }
    let vs_src = sh::vertex_source(key);
    let fs_src = sh::fragment_source(key);
    let g = host_gl(m);
    let built = unsafe {
        compile(g, gl::VERTEX_SHADER, &vs_src).and_then(|vs| {
            compile(g, gl::FRAGMENT_SHADER, &fs_src).map(|fs| {
                let p = g.CreateProgram();
                g.AttachShader(p, vs);
                g.AttachShader(p, fs);
                for (i, name) in ["a_pos", "a_color", "a_normal", "a_psize"].iter().enumerate() {
                    let c = CString::new(*name).unwrap_or_default();
                    g.BindAttribLocation(p, i as u32, c.as_ptr());
                }
                for u in &key.units {
                    let c = CString::new(format!("a_tc{}", u.unit)).unwrap_or_default();
                    g.BindAttribLocation(p, 4 + u.unit as u32, c.as_ptr());
                }
                if key.palette > 0 {
                    let c = CString::new("a_midx").unwrap_or_default();
                    g.BindAttribLocation(p, MIDX_LOC, c.as_ptr());
                    let c = CString::new("a_weight").unwrap_or_default();
                    g.BindAttribLocation(p, WEIGHT_LOC, c.as_ptr());
                }
                g.LinkProgram(p);
                g.DeleteShader(vs);
                g.DeleteShader(fs);
                p
            })
        })
    };
    let id = match built {
        Ok(p) => p,
        Err(e) => m.crash(&format!("OpenGL ES 1.1 emulation shader failed to compile: {e}")),
    };
    let mut ok = 0;
    unsafe { g.GetProgramiv(id, gl::LINK_STATUS, &mut ok) };
    if ok == 0 {
        m.crash("OpenGL ES 1.1 emulation program failed to link");
    }
    let lookup = |name: &str| {
        let c = CString::new(name).unwrap_or_default();
        unsafe { g.GetUniformLocation(id, c.as_ptr()) }
    };
    let loc: HashMap<&'static str, i32> = UNIFORMS.iter().map(|n| (*n, lookup(n))).collect();
    let units = key
        .units
        .iter()
        .map(|u| {
            let n = u.unit;
            (n, [lookup(&format!("u_tex{n}")), lookup(&format!("u_tm{n}")), lookup(&format!("u_envc{n}")), lookup(&format!("u_scale{n}"))])
        })
        .collect();
    st(m).programs.insert(key.clone(), Program { id, loc, units });
    id
}

fn upload_uniforms(m: &mut Machine, key: &Key) {
    let s = st(m);
    let Some(p) = s.programs.get(key) else {
        return;
    };
    let mv = s.mv();
    let proj = *s.projection.last().unwrap_or(&IDENT);
    let mvp = mul(&proj, &mv);
    let (nm, nscale) = normal_matrix(&mv);
    let mt = s.material;
    let mat: Vec<f32> = [mt.ambient, mt.diffuse, mt.specular, mt.emission, [mt.shininess, 0.0, 0.0, 0.0]].concat();
    let lamb: Vec<f32> = s.lights.iter().flat_map(|l| l.ambient).collect();
    let ldif: Vec<f32> = s.lights.iter().flat_map(|l| l.diffuse).collect();
    let lspec: Vec<f32> = s.lights.iter().flat_map(|l| l.specular).collect();
    let lpos: Vec<f32> = s.lights.iter().flat_map(|l| l.position).collect();
    let lsdir: Vec<f32> = s.lights.iter().flat_map(|l| l.spot_dir).collect();
    let lspot: Vec<f32> = s
        .lights
        .iter()
        .flat_map(|l| [l.spot_exp, l.spot_cutoff.to_radians().cos(), if l.spot_cutoff == 180.0 { 0.0 } else { 1.0 }])
        .collect();
    let latt: Vec<f32> = s.lights.iter().flat_map(|l| l.att).collect();
    let clip: Vec<f32> = s.clip.iter().flatten().copied().collect();
    let tms: Vec<Mat> = p.units.iter().map(|(u, _)| *s.texture[*u as usize].last().unwrap_or(&IDENT)).collect();
    let envs: Vec<TexEnv> = p.units.iter().map(|(u, _)| s.env[*u as usize]).collect();
    let loc = p.loc.clone();
    let units = p.units.clone();
    let scene = s.scene_ambient;
    let psize = [s.point_size, s.point_min, s.point_max.min(POINT_MAX), s.point_fade];
    let patt = s.point_att;
    let fogc = s.fog_color;
    let fogp = [s.fog_density, s.fog_start, s.fog_end];
    let aref = s.alpha_ref;
    let pal: Vec<f32> = s.palette.iter().flat_map(|v| *v.last().unwrap_or(&IDENT)).collect();
    let id = p.id;
    let g = host_gl(m);
    let l = |n: &str| loc.get(n).copied().unwrap_or(-1);
    unsafe {
        g.UseProgram(id);
        g.UniformMatrix4fv(l("u_mvp"), 1, 0, mvp.as_ptr());
        g.UniformMatrix4fv(l("u_mv"), 1, 0, mv.as_ptr());
        if key.palette > 0 {
            g.UniformMatrix4fv(l("u_pal"), PALETTE_SIZE as i32, 0, pal.as_ptr());
            g.UniformMatrix4fv(l("u_proj"), 1, 0, proj.as_ptr());
        }
        if key.lighting {
            g.UniformMatrix3fv(l("u_nm"), 1, 0, nm.as_ptr());
            g.Uniform1f(l("u_nscale"), nscale);
            g.Uniform4fv(l("u_mat"), 5, mat.as_ptr());
            g.Uniform4fv(l("u_scene"), 1, scene.as_ptr());
            g.Uniform4fv(l("u_lamb"), LIGHTS as i32, lamb.as_ptr());
            g.Uniform4fv(l("u_ldif"), LIGHTS as i32, ldif.as_ptr());
            g.Uniform4fv(l("u_lspec"), LIGHTS as i32, lspec.as_ptr());
            g.Uniform4fv(l("u_lpos"), LIGHTS as i32, lpos.as_ptr());
            g.Uniform3fv(l("u_lsdir"), LIGHTS as i32, lsdir.as_ptr());
            g.Uniform3fv(l("u_lspot"), LIGHTS as i32, lspot.as_ptr());
            g.Uniform3fv(l("u_latt"), LIGHTS as i32, latt.as_ptr());
        }
        if key.points {
            g.Uniform4fv(l("u_psize"), 1, psize.as_ptr());
            g.Uniform3fv(l("u_patt"), 1, patt.as_ptr());
        }
        if key.fog != 0 {
            g.Uniform4fv(l("u_fogc"), 1, fogc.as_ptr());
            g.Uniform3fv(l("u_fogp"), 1, fogp.as_ptr());
        }
        if key.alpha_func != 0 {
            g.Uniform1f(l("u_aref"), aref);
        }
        if key.clip != 0 {
            g.Uniform4fv(l("u_clip"), CLIP_PLANES as i32, clip.as_ptr());
        }
        for (((u, locs), tm), e) in units.iter().zip(&tms).zip(&envs) {
            g.Uniform1i(locs[0], *u as i32);
            g.UniformMatrix4fv(locs[1], 1, 0, tm.as_ptr());
            g.Uniform4fv(locs[2], 1, e.color.as_ptr());
            g.Uniform2f(locs[3], e.rgb_scale, e.alpha_scale);
        }
    }
}

fn check_logic_op(m: &mut Machine) {
    let s = st(m);
    if s.logic_op && s.logic_mode != 0x1503 {
        let mode = s.logic_mode;
        m.crash(&format!("GL_COLOR_LOGIC_OP with operation {mode:#x} cannot be reproduced by the host OpenGL ES 3 renderer"));
    }
}

fn setup_constant_attribs(m: &mut Machine, key: &Key, arrays: &[(u32, Attrib)]) {
    let s = st(m);
    let color = s.color;
    let normal = s.normal;
    let psize = s.point_size;
    let texcoords = s.texcoord;
    let g = host_gl(m);
    let enabled: Vec<u32> = arrays.iter().map(|(l, _)| *l).collect();
    unsafe {
        for loc in 0..(6 + MAX_UNITS as u32) {
            if enabled.contains(&loc) {
                g.EnableVertexAttribArray(loc);
            } else {
                g.DisableVertexAttribArray(loc);
            }
        }
        if !enabled.contains(&1) {
            g.VertexAttrib4fv(1, color.as_ptr());
        }
        if !enabled.contains(&2) {
            g.VertexAttrib3fv(2, normal.as_ptr());
        }
        if !enabled.contains(&3) {
            g.VertexAttrib1f(3, psize);
        }
        for u in &key.units {
            let loc = 4 + u.unit as u32;
            if !enabled.contains(&loc) {
                g.VertexAttrib4fv(loc, texcoords[u.unit as usize].as_ptr());
            }
        }
        if key.palette > 0 {
            if !enabled.contains(&MIDX_LOC) {
                g.VertexAttrib4f(MIDX_LOC, 0.0, 0.0, 0.0, 0.0);
            }
            if !enabled.contains(&WEIGHT_LOC) {
                g.VertexAttrib4f(WEIGHT_LOC, 1.0, 0.0, 0.0, 0.0);
            }
        }
    }
}

pub fn draw(m: &mut Machine, mode: u32, call: Call) {
    check_logic_op(m);
    if !st(m).vertex_arr.enabled {
        return;
    }
    let key = build_key(m, mode, false);
    program_for(m, &key);
    upload_uniforms(m, &key);
    let s = st(m);
    let mut arrays = vec![(0u32, s.vertex_arr)];
    if s.color_arr.enabled {
        arrays.push((1, s.color_arr));
    }
    if s.normal_arr.enabled && key.lighting {
        arrays.push((2, s.normal_arr));
    }
    if s.psize_arr.enabled && key.points {
        arrays.push((3, s.psize_arr));
    }
    for u in &key.units {
        let a = s.tex_arr[u.unit as usize];
        if a.enabled {
            arrays.push((4 + u.unit as u32, a));
        }
    }
    if key.palette > 0 {
        if s.midx_arr.enabled {
            arrays.push((MIDX_LOC, s.midx_arr));
        }
        if s.weight_arr.enabled {
            arrays.push((WEIGHT_LOC, s.weight_arr));
        }
    }
    setup_constant_attribs(m, &key, &arrays);
    issue(m, mode, &call, &arrays);
}

fn draw_tex(m: &mut Machine, x: f32, y: f32, z: f32, w: f32, h: f32) {
    if !require_context(m) {
        return;
    }
    if w <= 0.0 || h <= 0.0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    check_logic_op(m);
    let mut vp = [0i32; 4];
    unsafe { host_gl(m).GetIntegerv(gl::VIEWPORT, vp.as_mut_ptr()) };
    if vp[2] <= 0 || vp[3] <= 0 {
        return;
    }
    let k = super::scale::draw_scale(m) as f32;
    let (x, y, w, h) = (x * k, y * k, w * k, h * k);
    let key = build_key(m, gl::TRIANGLE_STRIP, true);
    program_for(m, &key);
    upload_uniforms(m, &key);
    let nx = |px: f32| 2.0 * (px - vp[0] as f32) / vp[2] as f32 - 1.0;
    let ny = |py: f32| 2.0 * (py - vp[1] as f32) / vp[3] as f32 - 1.0;
    let nz = 2.0 * z.clamp(0.0, 1.0) - 1.0;
    let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
    let mut data: Vec<f32> = Vec::new();
    for (cx, cy) in corners {
        data.extend_from_slice(&[nx(cx), ny(cy), nz, 1.0]);
    }
    let mut tc_offsets = Vec::new();
    for u in &key.units {
        let name = m.fw.gles.bound_2d[u.unit as usize];
        let t = m.fw.gles.textures.get(&name).cloned().unwrap_or_default();
        let (tw, th) = (t.width.max(1) as f32, t.height.max(1) as f32);
        let c = t.crop.map(|v| v as f32);
        let s0 = c[0] / tw;
        let s1 = (c[0] + c[2]) / tw;
        let t0 = c[1] / th;
        let t1 = (c[1] + c[3]) / th;
        tc_offsets.push((u.unit, data.len() * 4));
        for (s, t) in [(s0, t0), (s1, t0), (s0, t1), (s1, t1)] {
            data.extend_from_slice(&[s, t, 0.0, 1.0]);
        }
    }
    let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
    let vbo = upload_stream(m, &bytes);
    let quad = |off: usize| Attrib { enabled: true, size: 4, ty: gl::FLOAT, normalized: false, stride: 16, ptr: off as u32, buffer: vbo };
    let mut arrays = vec![(0u32, quad(0))];
    for (u, off) in tc_offsets {
        arrays.push((4 + u as u32, quad(off)));
    }
    setup_constant_attribs(m, &key, &arrays);
    issue(m, gl::TRIANGLE_STRIP, &Call::Arrays { first: 0, count: 4 }, &arrays);
}

fn draw_texf(m: &mut Machine) {
    let (x, y, z, w, h): (f32, f32, f32, f32, f32) = m.args();
    draw_tex(m, x, y, z, w, h);
}

fn draw_texi(m: &mut Machine) {
    let (x, y, z, w, h): (i32, i32, i32, i32, i32) = m.args();
    draw_tex(m, x as f32, y as f32, z as f32, w as f32, h as f32);
}

fn draw_texs(m: &mut Machine) {
    let (x, y, z, w, h): (i16, i16, i16, i16, i16) = m.args();
    draw_tex(m, x as f32, y as f32, z as f32, w as f32, h as f32);
}

fn draw_texx(m: &mut Machine) {
    let (x, y, z, w, h): (i32, i32, i32, i32, i32) = m.args();
    draw_tex(m, fx(x), fx(y), fx(z), fx(w), fx(h));
}

fn draw_texfv(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = read_f32s(m, p, 5);
    draw_tex(m, v[0], v[1], v[2], v[3], v[4]);
}

fn draw_texiv(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = read_ints(m, p, 5);
    draw_tex(m, v[0] as f32, v[1] as f32, v[2] as f32, v[3] as f32, v[4] as f32);
}

fn draw_texxv(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let v = read_fxs(m, p, 5);
    draw_tex(m, v[0], v[1], v[2], v[3], v[4]);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_glAlphaFunc", alpha_func),
    ("_glAlphaFuncx", alpha_funcx),
    ("_glClearColorx", clear_colorx),
    ("_glClearDepthx", clear_depthx),
    ("_glClientActiveTexture", client_active_texture),
    ("_glClipPlanef", clip_planef),
    ("_glClipPlanex", clip_planex),
    ("_glColor4f", color4f),
    ("_glColor4ub", color4ub),
    ("_glColor4x", color4x),
    ("_glColorPointer", color_pointer),
    ("_glDepthRangex", depth_rangex),
    ("_glDisableClientState", disable_client_state),
    ("_glDrawTexsvOES", draw_texsv),
    ("_glMatrixIndexPointerOES", matrix_index_pointer),
    ("_glWeightPointerOES", weight_pointer),
    ("_glCurrentPaletteMatrixOES", current_palette_matrix),
    ("_glLoadPaletteFromModelViewMatrixOES", load_palette_from_modelview),
    ("_glDrawTexfOES", draw_texf),
    ("_glDrawTexfvOES", draw_texfv),
    ("_glDrawTexiOES", draw_texi),
    ("_glDrawTexivOES", draw_texiv),
    ("_glDrawTexsOES", draw_texs),
    ("_glDrawTexxOES", draw_texx),
    ("_glDrawTexxvOES", draw_texxv),
    ("_glEnableClientState", enable_client_state),
    ("_glFogf", fogf),
    ("_glFogfv", fogfv),
    ("_glFogx", fogx),
    ("_glFogxv", fogxv),
    ("_glFrustumf", frustumf),
    ("_glFrustumx", frustumx),
    ("_glGetClipPlanef", get_clip_planef),
    ("_glGetClipPlanex", get_clip_planex),
    ("_glGetLightfv", get_lightfv),
    ("_glGetLightxv", get_lightxv),
    ("_glGetMaterialfv", get_materialfv),
    ("_glGetMaterialxv", get_materialxv),
    ("_glGetPointerv", get_pointerv),
    ("_glGetTexEnvfv", get_tex_envfv),
    ("_glGetTexEnviv", get_tex_enviv),
    ("_glGetTexEnvxv", get_tex_envxv),
    ("_glLightModelf", light_modelf),
    ("_glLightModelfv", light_modelfv),
    ("_glLightModelx", light_modelx),
    ("_glLightModelxv", light_modelxv),
    ("_glLightf", lightf),
    ("_glLightfv", lightfv),
    ("_glLightx", lightx),
    ("_glLightxv", lightxv),
    ("_glLineWidthx", line_widthx),
    ("_glLoadIdentity", load_identity),
    ("_glLoadMatrixf", load_matrixf),
    ("_glLoadMatrixx", load_matrixx),
    ("_glLogicOp", logic_op),
    ("_glMaterialf", materialf),
    ("_glMaterialfv", materialfv),
    ("_glMaterialx", materialx),
    ("_glMaterialxv", materialxv),
    ("_glMatrixMode", matrix_mode),
    ("_glMultMatrixf", mult_matrixf),
    ("_glMultMatrixx", mult_matrixx),
    ("_glMultiTexCoord4f", multi_tex_coord4f),
    ("_glMultiTexCoord4x", multi_tex_coord4x),
    ("_glNormal3f", normal3f),
    ("_glNormal3x", normal3x),
    ("_glNormalPointer", normal_pointer),
    ("_glOrthof", orthof),
    ("_glOrthox", orthox),
    ("_glPointParameterf", point_parameterf),
    ("_glPointParameterfv", point_parameterfv),
    ("_glPointParameterx", point_parameterx),
    ("_glPointParameterxv", point_parameterxv),
    ("_glPointSize", point_size),
    ("_glPointSizePointerOES", point_size_pointer),
    ("_glPointSizex", point_sizex),
    ("_glPolygonOffsetx", polygon_offsetx),
    ("_glPopMatrix", pop_matrix),
    ("_glPushMatrix", push_matrix),
    ("_glRotatef", rotatef),
    ("_glRotatex", rotatex),
    ("_glSampleCoveragex", sample_coveragex),
    ("_glScalef", scalef),
    ("_glScalex", scalex),
    ("_glShadeModel", shade_model),
    ("_glTexCoordPointer", tex_coord_pointer),
    ("_glTexEnvf", tex_envf),
    ("_glTexEnvfv", tex_envfv),
    ("_glTexEnvi", tex_envi),
    ("_glTexEnviv", tex_enviv),
    ("_glTexEnvx", tex_envx),
    ("_glTexEnvxv", tex_envxv),
    ("_glTranslatef", translatef),
    ("_glTranslatex", translatex),
    ("_glVertexPointer", vertex_pointer),
];

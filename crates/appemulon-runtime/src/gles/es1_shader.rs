use std::fmt::Write;

pub const REPLACE: u32 = 0x1E01;
pub const MODULATE: u32 = 0x2100;
pub const DECAL: u32 = 0x2101;
pub const BLEND: u32 = 0x0BE2;
pub const ADD: u32 = 0x0104;
pub const COMBINE: u32 = 0x8570;
pub const ADD_SIGNED: u32 = 0x8574;
pub const INTERPOLATE: u32 = 0x8575;
pub const SUBTRACT: u32 = 0x84E7;
pub const DOT3_RGB: u32 = 0x86AE;
pub const DOT3_RGBA: u32 = 0x86AF;
pub const CONSTANT: u32 = 0x8576;
pub const PRIMARY_COLOR: u32 = 0x8577;
pub const PREVIOUS: u32 = 0x8578;
pub const TEXTURE: u32 = 0x1702;
pub const SRC_COLOR: u32 = 0x0300;
pub const ONE_MINUS_SRC_COLOR: u32 = 0x0301;
pub const SRC_ALPHA: u32 = 0x0302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;

pub const ALPHA: u32 = 0x1906;
pub const RGB: u32 = 0x1907;
pub const RGBA: u32 = 0x1908;
pub const LUMINANCE: u32 = 0x1909;
pub const LUMINANCE_ALPHA: u32 = 0x190A;

pub const FOG_LINEAR: u32 = 0x2601;
pub const FOG_EXP: u32 = 0x0800;
pub const FOG_EXP2: u32 = 0x0801;

#[derive(Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct UnitKey {
    pub unit: u8,
    pub base: u32,
    pub mode: u32,
    pub combine: [u32; 14],
    pub coord_replace: bool,
}

#[derive(Clone, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub struct Key {
    pub lighting: bool,
    pub lights: u8,
    pub two_side: bool,
    pub color_material: bool,
    pub normalize: bool,
    pub rescale: bool,
    pub flat: bool,
    pub fog: u32,
    pub alpha_func: u32,
    pub clip: u8,
    pub points: bool,
    pub point_smooth: bool,
    pub point_size_array: bool,
    pub fade: bool,
    pub drawtex: bool,
    pub palette: u8,
    pub units: Vec<UnitKey>,
}

pub fn vertex_source(k: &Key) -> String {
    let q = if k.flat { "flat " } else { "" };
    let mut s = String::from("#version 300 es\nprecision highp float;\n");
    s.push_str("in vec4 a_pos;\nin vec4 a_color;\nin vec3 a_normal;\nin float a_psize;\n");
    s.push_str("uniform mat4 u_mvp;\nuniform mat4 u_mv;\nuniform mat3 u_nm;\nuniform float u_nscale;\n");
    s.push_str("uniform vec4 u_mat[5];\nuniform vec4 u_scene;\n");
    s.push_str("uniform vec4 u_lamb[8];\nuniform vec4 u_ldif[8];\nuniform vec4 u_lspec[8];\nuniform vec4 u_lpos[8];\n");
    s.push_str("uniform vec3 u_lsdir[8];\nuniform vec3 u_lspot[8];\nuniform vec3 u_latt[8];\n");
    s.push_str("uniform vec4 u_psize;\nuniform vec3 u_patt;\n");
    let _ = writeln!(s, "{q}out vec4 v_color;\n{q}out vec4 v_back;\nout vec4 v_eye;\nout float v_fade;");
    for u in &k.units {
        let _ = writeln!(s, "in vec4 a_tc{0};\nuniform mat4 u_tm{0};\nout vec4 v_tc{0};", u.unit);
    }
    if k.lighting {
        s.push_str("vec4 light(vec3 n, vec3 v, vec4 amb, vec4 dif) {\n  vec4 c = u_mat[3] + amb * u_scene;\n");
        for i in 0..8 {
            if k.lights & (1 << i) == 0 {
                continue;
            }
            let _ = write!(
                s,
                "  {{\n    vec3 l;\n    float att = 1.0;\n    if (u_lpos[{i}].w != 0.0) {{\n      l = u_lpos[{i}].xyz / u_lpos[{i}].w - v;\n      float d = length(l);\n      l = l / max(d, 1e-20);\n      att = 1.0 / (u_latt[{i}].x + u_latt[{i}].y * d + u_latt[{i}].z * d * d);\n    }} else {{\n      l = normalize(u_lpos[{i}].xyz);\n    }}\n    if (u_lspot[{i}].z != 0.0) {{\n      float sd = dot(-l, normalize(u_lsdir[{i}]));\n      att *= sd >= u_lspot[{i}].y ? (u_lspot[{i}].x == 0.0 ? 1.0 : pow(max(sd, 0.0), u_lspot[{i}].x)) : 0.0;\n    }}\n    float ndl = max(dot(n, l), 0.0);\n    float ndh = max(dot(n, normalize(l + vec3(0.0, 0.0, 1.0))), 0.0);\n    float sp = ndl > 0.0 ? (u_mat[4].x == 0.0 ? 1.0 : pow(ndh, u_mat[4].x)) : 0.0;\n    c.rgb += att * (u_lamb[{i}].rgb * amb.rgb + ndl * u_ldif[{i}].rgb * dif.rgb + sp * u_lspec[{i}].rgb * u_mat[2].rgb);\n  }}\n"
            );
        }
        s.push_str("  c.a = dif.a;\n  return clamp(c, 0.0, 1.0);\n}\n");
    }
    if k.palette > 0 {
        s.push_str("in vec4 a_midx;\nin vec4 a_weight;\nuniform mat4 u_pal[11];\nuniform mat4 u_proj;\n");
        s.push_str("void main() {\n  vec4 eye = vec4(0.0);\n  vec3 pn = vec3(0.0);\n");
        for i in 0..k.palette {
            let _ = writeln!(s, "  {{\n    mat4 pm = u_pal[int(a_midx[{i}])];\n    eye += a_weight[{i}] * (pm * a_pos);\n    pn += a_weight[{i}] * (transpose(inverse(mat3(pm))) * a_normal);\n  }}");
        }
        s.push_str("  v_eye = eye;\n  gl_Position = u_proj * eye;\n");
    } else {
        s.push_str("void main() {\n  vec4 eye = u_mv * a_pos;\n  v_eye = eye;\n");
        if k.drawtex {
            s.push_str("  gl_Position = a_pos;\n");
        } else {
            s.push_str("  gl_Position = u_mvp * a_pos;\n");
        }
    }
    if k.lighting {
        if k.palette > 0 {
            s.push_str("  vec3 n = pn;\n");
        } else {
            s.push_str("  vec3 n = u_nm * a_normal;\n");
        }
        if k.normalize {
            s.push_str("  n = normalize(n);\n");
        } else if k.rescale {
            s.push_str("  n = n * u_nscale;\n");
        }
        if k.color_material {
            s.push_str("  vec4 amb = a_color;\n  vec4 dif = a_color;\n");
        } else {
            s.push_str("  vec4 amb = u_mat[0];\n  vec4 dif = u_mat[1];\n");
        }
        s.push_str("  vec3 v = eye.xyz / eye.w;\n  v_color = light(n, v, amb, dif);\n");
        if k.two_side {
            s.push_str("  v_back = light(-n, v, amb, dif);\n");
        } else {
            s.push_str("  v_back = v_color;\n");
        }
    } else {
        s.push_str("  v_color = a_color;\n  v_back = a_color;\n");
    }
    for u in &k.units {
        if k.drawtex {
            let _ = writeln!(s, "  v_tc{0} = a_tc{0};", u.unit);
        } else {
            let _ = writeln!(s, "  v_tc{0} = u_tm{0} * a_tc{0};", u.unit);
        }
    }
    if k.points {
        let size = if k.point_size_array { "a_psize" } else { "u_psize.x" };
        let _ = writeln!(
            s,
            "  float d = length(eye.xyz);\n  float sz = {size} * inversesqrt(u_patt.x + u_patt.y * d + u_patt.z * d * d);\n  float cs = clamp(sz, u_psize.y, u_psize.z);"
        );
        let rs = super::scale::render_scale() as f32;
        if k.fade {
            let _ = writeln!(s, "  v_fade = cs < u_psize.w ? (cs / u_psize.w) * (cs / u_psize.w) : 1.0;\n  gl_PointSize = max(cs, u_psize.w) * {rs:?};");
        } else {
            let _ = writeln!(s, "  v_fade = 1.0;\n  gl_PointSize = cs * {rs:?};");
        }
    } else {
        s.push_str("  v_fade = 1.0;\n");
    }
    s.push_str("}\n");
    s
}

fn source(src: u32, unit: u8) -> String {
    match src {
        TEXTURE => "t".into(),
        CONSTANT => format!("u_envc{unit}"),
        PRIMARY_COLOR => "prim".into(),
        _ => "c".into(),
    }
}

fn rgb_operand(src: &str, op: u32) -> String {
    match op {
        ONE_MINUS_SRC_COLOR => format!("(vec3(1.0) - {src}.rgb)"),
        SRC_ALPHA => format!("vec3({src}.a)"),
        ONE_MINUS_SRC_ALPHA => format!("vec3(1.0 - {src}.a)"),
        _ => format!("{src}.rgb"),
    }
}

fn alpha_operand(src: &str, op: u32) -> String {
    match op {
        ONE_MINUS_SRC_ALPHA => format!("(1.0 - {src}.a)"),
        _ => format!("{src}.a"),
    }
}

fn combine_fn(f: u32, a: &[String; 3], half: &str) -> String {
    match f {
        REPLACE => a[0].clone(),
        MODULATE => format!("({} * {})", a[0], a[1]),
        ADD => format!("({} + {})", a[0], a[1]),
        ADD_SIGNED => format!("({} + {} - {half})", a[0], a[1]),
        INTERPOLATE => format!("mix({}, {}, {})", a[1], a[0], a[2]),
        SUBTRACT => format!("({} - {})", a[0], a[1]),
        _ => format!("vec3(4.0 * dot({} - vec3(0.5), {} - vec3(0.5)))", a[0], a[1]),
    }
}

fn env(u: &UnitKey) -> String {
    let n = u.unit;
    let has_c = u.base != ALPHA;
    let has_a = matches!(u.base, ALPHA | LUMINANCE_ALPHA | RGBA);
    let pick = |yes: bool, a: &str, b: &str| if yes { a.to_string() } else { b.to_string() };
    match u.mode {
        REPLACE => format!("c = vec4({}, {});", pick(has_c, "t.rgb", "c.rgb"), pick(has_a, "t.a", "c.a")),
        MODULATE => format!("c = vec4({}, {});", pick(has_c, "c.rgb * t.rgb", "c.rgb"), pick(has_a, "c.a * t.a", "c.a")),
        DECAL => {
            if matches!(u.base, RGB | LUMINANCE) {
                "c = vec4(t.rgb, c.a);".into()
            } else {
                "c = vec4(mix(c.rgb, t.rgb, t.a), c.a);".into()
            }
        }
        BLEND => format!(
            "c = vec4({}, {});",
            pick(has_c, &format!("mix(c.rgb, u_envc{n}.rgb, t.rgb)"), "c.rgb"),
            pick(has_a, "c.a * t.a", "c.a")
        ),
        ADD => format!("c = vec4({}, {});", pick(has_c, "min(c.rgb + t.rgb, vec3(1.0))", "c.rgb"), pick(has_a, "c.a * t.a", "c.a")),
        _ => {
            let k = &u.combine;
            let rgb_args: [String; 3] = std::array::from_fn(|i| rgb_operand(&source(k[2 + i], n), k[8 + i]));
            let alpha_args: [String; 3] = std::array::from_fn(|i| alpha_operand(&source(k[5 + i], n), k[11 + i]));
            let rgb = combine_fn(k[0], &rgb_args, "vec3(0.5)");
            if k[0] == DOT3_RGBA {
                format!("{{ vec3 r = {rgb}; c = clamp(vec4(r, r.x) * u_scale{n}.x, 0.0, 1.0); }}")
            } else {
                let alpha = if matches!(k[1], DOT3_RGB | DOT3_RGBA) { alpha_args[0].clone() } else { combine_fn(k[1], &alpha_args, "0.5") };
                format!("{{ vec3 r = {rgb}; float a = {alpha}; c = clamp(vec4(r * u_scale{n}.x, a * u_scale{n}.y), 0.0, 1.0); }}")
            }
        }
    }
}

fn alpha_test(f: u32) -> Option<&'static str> {
    Some(match f {
        0x0200 => "true",
        0x0201 => "!(c.a < u_aref)",
        0x0202 => "!(c.a == u_aref)",
        0x0203 => "!(c.a <= u_aref)",
        0x0204 => "!(c.a > u_aref)",
        0x0205 => "!(c.a != u_aref)",
        0x0206 => "!(c.a >= u_aref)",
        _ => return None,
    })
}

pub fn fragment_source(k: &Key) -> String {
    let q = if k.flat { "flat " } else { "" };
    let mut s = String::from("#version 300 es\nprecision highp float;\n");
    let _ = writeln!(s, "{q}in vec4 v_color;\n{q}in vec4 v_back;\nin vec4 v_eye;\nin float v_fade;");
    s.push_str("uniform vec4 u_fogc;\nuniform vec3 u_fogp;\nuniform float u_aref;\nuniform vec4 u_clip[6];\nout vec4 o_color;\n");
    for u in &k.units {
        let _ = writeln!(s, "in vec4 v_tc{0};\nuniform sampler2D u_tex{0};\nuniform vec4 u_envc{0};\nuniform vec2 u_scale{0};", u.unit);
    }
    s.push_str("void main() {\n");
    for i in 0..6 {
        if k.clip & (1 << i) != 0 {
            let _ = writeln!(s, "  if (dot(u_clip[{i}], v_eye) < 0.0) discard;");
        }
    }
    if k.points && k.point_smooth {
        s.push_str("  if (length(gl_PointCoord - vec2(0.5)) > 0.5) discard;\n");
    }
    if k.lighting && k.two_side {
        s.push_str("  vec4 prim = gl_FrontFacing ? v_color : v_back;\n");
    } else {
        s.push_str("  vec4 prim = v_color;\n");
    }
    s.push_str("  vec4 c = prim;\n");
    for u in &k.units {
        let coord = if k.points && u.coord_replace { "gl_PointCoord".to_string() } else { format!("v_tc{0}.xy / v_tc{0}.w", u.unit) };
        let _ = writeln!(s, "  {{\n    vec4 t = texture(u_tex{}, {coord});\n    {}\n  }}", u.unit, env(u));
    }
    if k.points && k.fade {
        s.push_str("  c.a *= v_fade;\n");
    }
    if k.fog != 0 && !k.drawtex {
        let f = match k.fog {
            FOG_LINEAR => "(u_fogp.z - z) / (u_fogp.z - u_fogp.y)",
            FOG_EXP2 => "exp(-(u_fogp.x * z) * (u_fogp.x * z))",
            _ => "exp(-u_fogp.x * z)",
        };
        let _ = writeln!(s, "  float z = abs(v_eye.z / v_eye.w);\n  float f = clamp({f}, 0.0, 1.0);\n  c.rgb = mix(u_fogc.rgb, c.rgb, f);");
    }
    if let Some(cond) = alpha_test(k.alpha_func) {
        let _ = writeln!(s, "  if ({cond}) discard;");
    }
    s.push_str("  o_color = c;\n}\n");
    s
}

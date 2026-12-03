use super::{copy_out_string, host_gl, link_record, require_context, set_error, track, Kind};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_host::gl;
use std::collections::HashMap;

pub const PROGRAM_SEPARABLE: u32 = 0x8258;
pub const ACTIVE_PROGRAM: u32 = 0x8259;
pub const PIPELINE_BINDING: u32 = 0x825A;
const VERTEX_BIT: u32 = 1;
const FRAGMENT_BIT: u32 = 2;

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct UVal {
    pub kind: u8,
    pub comps: u32,
    pub count: i32,
    pub words: Vec<u32>,
}

impl UVal {
    pub fn elem_words(&self) -> usize {
        if self.kind == 2 {
            (self.comps * self.comps) as usize
        } else {
            self.comps as usize
        }
    }

    pub unsafe fn apply(&self, g: &gl::Gles2, loc: i32) {
        let p = self.words.as_ptr();
        let n = self.count;
        match (self.kind, self.comps) {
            (0, 1) => g.Uniform1fv(loc, n, p.cast()),
            (0, 2) => g.Uniform2fv(loc, n, p.cast()),
            (0, 3) => g.Uniform3fv(loc, n, p.cast()),
            (0, _) => g.Uniform4fv(loc, n, p.cast()),
            (1, 1) => g.Uniform1iv(loc, n, p.cast()),
            (1, 2) => g.Uniform2iv(loc, n, p.cast()),
            (1, 3) => g.Uniform3iv(loc, n, p.cast()),
            (1, _) => g.Uniform4iv(loc, n, p.cast()),
            (_, 2) => g.UniformMatrix2fv(loc, n, 0, p.cast()),
            (_, 3) => g.UniformMatrix3fv(loc, n, 0, p.cast()),
            (_, _) => g.UniformMatrix4fv(loc, n, 0, p.cast()),
        }
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct SepProgram {
    pub separable: bool,
    pub linked: bool,
    pub stages: Vec<(u32, String)>,
    pub attribs: Vec<(String, u32)>,
    pub names: HashMap<i32, String>,
    pub values: Vec<(i32, UVal)>,
    pub version: u64,
    pub log: Option<String>,
}

impl SepProgram {
    pub fn store(&mut self, loc: i32, v: UVal, version: u64) {
        self.values.retain(|(l, _)| *l != loc);
        self.values.push((loc, v));
        self.version = version;
    }

    pub fn stored_element(&self, loc: i32) -> Option<(u8, Vec<u32>)> {
        let name = self.names.get(&loc)?;
        let (base, k) = split_element(name);
        for (l, v) in self.values.iter().rev() {
            let Some(other) = self.names.get(l) else { continue };
            let (b2, j) = split_element(other);
            if b2 == base && j <= k && k < j + v.count.max(1) as u32 {
                let ew = v.elem_words();
                let s = (k - j) as usize * ew;
                return Some((v.kind, v.words.get(s..s + ew)?.to_vec()));
            }
        }
        None
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Pipeline {
    pub vertex: u32,
    pub fragment: u32,
    pub active: u32,
    pub valid: bool,
    pub log: String,
}

impl Pipeline {
    pub fn use_stages(&mut self, stages: u32, program: u32) {
        if stages & VERTEX_BIT != 0 {
            self.vertex = program;
        }
        if stages & FRAGMENT_BIT != 0 {
            self.fragment = program;
        }
    }
}

pub struct Combo {
    host: u32,
    linked: bool,
    log: String,
    uploaded: [u64; 2],
    locs: HashMap<(u32, i32), i32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Sso {
    pub programs: HashMap<u32, SepProgram>,
    pub pipelines: HashMap<u32, Pipeline>,
    pub next_pipeline: u32,
    pub bound: u32,
    pub next_version: u64,
    #[serde(skip)]
    pub combos: HashMap<(u32, u32), Combo>,
}

impl Sso {
    pub fn bump(&mut self) -> u64 {
        self.next_version += 1;
        self.next_version
    }

    pub fn is_separable(&self, p: u32) -> bool {
        self.programs.get(&p).is_some_and(|s| s.separable)
    }

    pub fn referenced(&self, p: u32) -> bool {
        self.pipelines.values().any(|pl| pl.vertex == p || pl.fragment == p || pl.active == p)
    }
}

pub fn split_element(name: &str) -> (&str, u32) {
    if let Some(open) = name.rfind('[') {
        if let Some(idx) = name[open + 1..].strip_suffix(']').and_then(|s| s.parse().ok()) {
            return (&name[..open], idx);
        }
    }
    (name, 0)
}

fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            out.push(' ');
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

fn is_es3(src: &str) -> bool {
    src.lines().any(|l| {
        let t: Vec<&str> = l.split_whitespace().collect();
        t.first() == Some(&"#version") && t.get(1) == Some(&"300")
    })
}

pub fn companion_vertex(fragment: &str) -> String {
    let es3 = is_es3(fragment);
    let text = strip_comments(fragment);
    let mut decls = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for line in text.lines() {
        if depth == 0 && line.trim_start().starts_with('#') {
            continue;
        }
        for c in line.chars().chain(std::iter::once('\n')) {
            match c {
                '{' => {
                    depth += 1;
                    cur.clear();
                }
                '}' => depth -= 1,
                ';' if depth == 0 => {
                    let toks: Vec<&str> = cur.split_whitespace().collect();
                    let key = if es3 { "in" } else { "varying" };
                    if toks.contains(&key) && !cur.contains('(') {
                        let rest: Vec<&str> = toks.iter().map(|t| if *t == "in" { "out" } else { t }).collect();
                        decls.push(rest.join(" "));
                    }
                    cur.clear();
                }
                _ if depth == 0 => cur.push(c),
                _ => {}
            }
        }
    }
    let mut s = String::from(if es3 { "#version 300 es\n" } else { "" });
    for d in decls {
        s.push_str(&d);
        s.push_str(";\n");
    }
    s.push_str("void main() { gl_Position = vec4(0.0); }\n");
    s
}

pub fn companion_fragment(vertex: &str) -> String {
    if is_es3(vertex) {
        "#version 300 es\nprecision mediump float;\nout vec4 appemulon_color;\nvoid main() { appemulon_color = vec4(0.0); }\n".to_string()
    } else {
        "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.0); }\n".to_string()
    }
}

unsafe fn compile(g: &gl::Gles2, kind: u32, src: &str) -> (u32, bool) {
    let s = g.CreateShader(kind);
    let ptr = src.as_ptr() as *const gl::types::GLchar;
    let len = src.len() as i32;
    g.ShaderSource(s, 1, &ptr, &len);
    g.CompileShader(s);
    let mut ok = 0;
    g.GetShaderiv(s, gl::COMPILE_STATUS, &mut ok);
    (s, ok != 0)
}

unsafe fn shader_log(g: &gl::Gles2, s: u32) -> String {
    let mut len = 0;
    g.GetShaderiv(s, gl::INFO_LOG_LENGTH, &mut len);
    let mut buf = vec![0u8; len.max(1) as usize];
    let mut w = 0;
    g.GetShaderInfoLog(s, buf.len() as i32, &mut w, buf.as_mut_ptr().cast());
    buf.truncate(w.max(0) as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

unsafe fn program_log(g: &gl::Gles2, p: u32) -> String {
    let mut len = 0;
    g.GetProgramiv(p, gl::INFO_LOG_LENGTH, &mut len);
    let mut buf = vec![0u8; len.max(1) as usize];
    let mut w = 0;
    g.GetProgramInfoLog(p, buf.len() as i32, &mut w, buf.as_mut_ptr().cast());
    buf.truncate(w.max(0) as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

unsafe fn shader_source(g: &gl::Gles2, s: u32) -> String {
    let mut len = 0;
    g.GetShaderiv(s, gl::SHADER_SOURCE_LENGTH, &mut len);
    let mut buf = vec![0u8; len.max(1) as usize];
    let mut w = 0;
    g.GetShaderSource(s, buf.len() as i32, &mut w, buf.as_mut_ptr().cast());
    buf.truncate(w.max(0) as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

unsafe fn uniform_names(g: &gl::Gles2, p: u32) -> HashMap<i32, String> {
    let mut out = HashMap::new();
    let mut count = 0;
    g.GetProgramiv(p, gl::ACTIVE_UNIFORMS, &mut count);
    let mut max = 0;
    g.GetProgramiv(p, gl::ACTIVE_UNIFORM_MAX_LENGTH, &mut max);
    for i in 0..count.max(0) as u32 {
        let mut buf = vec![0u8; max.max(1) as usize + 1];
        let (mut len, mut sz, mut ty) = (0, 0, 0);
        g.GetActiveUniform(p, i, buf.len() as i32, &mut len, &mut sz, &mut ty, buf.as_mut_ptr().cast());
        buf.truncate(len.max(0) as usize);
        let name = String::from_utf8_lossy(&buf).into_owned();
        let base = name.strip_suffix("[0]").unwrap_or(&name).to_string();
        for e in 0..sz.max(1) {
            let n = if sz > 1 || name.ends_with("[0]") { format!("{base}[{e}]") } else { base.clone() };
            let Ok(c) = std::ffi::CString::new(n.clone()) else { continue };
            let loc = g.GetUniformLocation(p, c.as_ptr());
            if loc >= 0 {
                out.insert(loc, n);
            }
        }
    }
    out
}

fn drop_combos(m: &mut Machine, p: u32) {
    let keys: Vec<(u32, u32)> = m.fw.gles.sso.combos.keys().copied().filter(|(v, f)| *v == p || *f == p).collect();
    for k in keys {
        if let Some(c) = m.fw.gles.sso.combos.remove(&k) {
            unsafe { host_gl(m).DeleteProgram(c.host) };
        }
    }
}

pub fn link_separable(m: &mut Machine, p: u32) {
    let g = host_gl(m);
    let mut count = 0;
    unsafe { g.GetProgramiv(p, gl::ATTACHED_SHADERS, &mut count) };
    let mut names = vec![0u32; count.max(0) as usize];
    let mut got = 0;
    unsafe { g.GetAttachedShaders(p, count, &mut got, names.as_mut_ptr()) };
    names.truncate(got.max(0) as usize);
    let mut vertex = None;
    let mut fragment = None;
    for s in &names {
        let mut kind = 0;
        unsafe { g.GetShaderiv(*s, gl::SHADER_TYPE, &mut kind) };
        if kind as u32 == gl::VERTEX_SHADER {
            vertex = Some(*s);
        } else if kind as u32 == gl::FRAGMENT_SHADER {
            fragment = Some(*s);
        }
    }
    let companion = match (vertex, fragment) {
        (Some(v), None) => Some(unsafe { compile(g, gl::FRAGMENT_SHADER, &companion_fragment(&shader_source(g, v))) }.0),
        (None, Some(f)) => Some(unsafe { compile(g, gl::VERTEX_SHADER, &companion_vertex(&shader_source(g, f))) }.0),
        _ => None,
    };
    unsafe {
        if let Some(c) = companion {
            g.AttachShader(p, c);
        }
        g.LinkProgram(p);
        if let Some(c) = companion {
            g.DetachShader(p, c);
            g.DeleteShader(c);
        }
    }
    let record = unsafe { link_record(g, p) };
    let names = if record.is_some() { unsafe { uniform_names(g, p) } } else { HashMap::new() };
    drop_combos(m, p);
    let version = m.fw.gles.sso.bump();
    let sp = m.fw.gles.sso.programs.entry(p).or_default();
    sp.separable = true;
    sp.linked = record.is_some();
    sp.values.clear();
    sp.names = names;
    sp.version = version;
    sp.log = None;
    match record {
        Some(r) => {
            sp.stages = r.shaders.clone();
            sp.attribs = r.attribs.clone();
            m.fw.gles.links.insert(p, r);
        }
        None => {
            sp.stages.clear();
            sp.attribs.clear();
        }
    }
}

pub fn program_deleted(m: &mut Machine, p: u32) {
    drop_combos(m, p);
    if !m.fw.gles.sso.referenced(p) {
        m.fw.gles.sso.programs.remove(&p);
    }
}

pub fn program_parameteri(m: &mut Machine) {
    let (p, pname, v): (u32, u32, i32) = m.args();
    if !require_context(m) {
        return;
    }
    if pname != PROGRAM_SEPARABLE {
        unsafe { host_gl(m).ProgramParameteri(p, pname, v) };
        return;
    }
    if unsafe { host_gl(m).IsProgram(p) } == 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    m.fw.gles.sso.programs.entry(p).or_default().separable = v != 0;
}

pub fn create_shader_programv(m: &mut Machine) {
    let (kind, count, strings): (u32, i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if kind != gl::VERTEX_SHADER && kind != gl::FRAGMENT_SHADER {
        set_error(m, gl::INVALID_ENUM);
        m.ret_u32(0);
        return;
    }
    let s = unsafe { host_gl(m).CreateShader(kind) };
    let src = super::gather_source(m, count, strings, 0);
    let src = super::scale::rewrite_shader(m, s, src);
    let g = host_gl(m);
    let p = unsafe {
        let ptr = src.as_ptr() as *const gl::types::GLchar;
        let len = src.len() as i32;
        g.ShaderSource(s, 1, &ptr, &len);
        g.CompileShader(s);
        g.CreateProgram()
    };
    track(m, Kind::Program, p);
    let mut ok = 0;
    unsafe { host_gl(m).GetShaderiv(s, gl::COMPILE_STATUS, &mut ok) };
    let slog = unsafe { shader_log(host_gl(m), s) };
    m.fw.gles.sso.programs.entry(p).or_default().separable = true;
    if ok != 0 {
        unsafe { host_gl(m).AttachShader(p, s) };
        link_separable(m, p);
        unsafe { host_gl(m).DetachShader(p, s) };
    }
    let plog = if ok != 0 { unsafe { program_log(host_gl(m), p) } } else { String::new() };
    unsafe { host_gl(m).DeleteShader(s) };
    if let Some(sp) = m.fw.gles.sso.programs.get_mut(&p) {
        sp.log = Some(plog + &slog);
    }
    m.ret_u32(p);
}

pub fn programiv(m: &Machine, p: u32, pname: u32) -> Option<i32> {
    let sp = m.fw.gles.sso.programs.get(&p)?;
    match pname {
        PROGRAM_SEPARABLE => Some(sp.separable as i32),
        gl::INFO_LOG_LENGTH => sp.log.as_ref().map(|l| if l.is_empty() { 0 } else { l.len() as i32 + 1 }),
        _ => None,
    }
}

pub fn program_log_override(m: &Machine, p: u32) -> Option<String> {
    m.fw.gles.sso.programs.get(&p)?.log.clone()
}

pub fn active_target(m: &Machine) -> u32 {
    if m.fw.gles.program != 0 {
        return m.fw.gles.program;
    }
    m.fw.gles.sso.pipelines.get(&m.fw.gles.sso.bound).map(|p| p.active).unwrap_or(0)
}

pub fn store(m: &mut Machine, target: u32, loc: i32, v: &UVal) -> bool {
    let Some(sp) = m.fw.gles.sso.programs.get(&target) else { return false };
    if !sp.separable || !sp.linked {
        return false;
    }
    if loc == -1 {
        return true;
    }
    if !sp.names.contains_key(&loc) {
        set_error(m, gl::INVALID_OPERATION);
        return true;
    }
    let version = m.fw.gles.sso.bump();
    if let Some(sp) = m.fw.gles.sso.programs.get_mut(&target) {
        sp.store(loc, v.clone(), version);
    }
    true
}

pub fn stored_uniform(m: &Machine, p: u32, loc: i32) -> Option<(u8, Vec<u32>)> {
    m.fw.gles.sso.programs.get(&p)?.stored_element(loc)
}

pub fn gen_program_pipelines(m: &mut Machine) {
    let (n, out): (i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    if n < 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    for i in 0..n as u32 {
        let st = &mut m.fw.gles.sso;
        st.next_pipeline += 1;
        let name = st.next_pipeline;
        st.pipelines.insert(name, Pipeline::default());
        m.mem_mut().write_u32(out + i * 4, name);
    }
}

pub fn delete_program_pipelines(m: &mut Machine) {
    let (n, list): (i32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    for i in 0..n.max(0) as u32 {
        let name = m.mem().read_u32(list + i * 4);
        if m.fw.gles.sso.pipelines.remove(&name).is_some() && m.fw.gles.sso.bound == name {
            m.fw.gles.sso.bound = 0;
        }
    }
    let orphans: Vec<u32> = m.fw.gles.sso.programs.keys().copied().filter(|p| unsafe { host_gl(m).IsProgram(*p) } == 0).collect();
    for p in orphans {
        if !m.fw.gles.sso.referenced(p) {
            m.fw.gles.sso.programs.remove(&p);
        }
    }
}

pub fn bind_program_pipeline(m: &mut Machine) {
    let (p,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    if p != 0 && !m.fw.gles.sso.pipelines.contains_key(&p) {
        set_error(m, gl::INVALID_OPERATION);
        return;
    }
    m.fw.gles.sso.bound = p;
}

pub fn is_program_pipeline(m: &mut Machine) {
    let (p,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    let r = m.fw.gles.sso.pipelines.contains_key(&p);
    m.ret_bool(r);
}

fn check_stage_program(m: &mut Machine, program: u32) -> bool {
    if program == 0 {
        return true;
    }
    if unsafe { host_gl(m).IsProgram(program) } == 0 {
        set_error(m, gl::INVALID_VALUE);
        return false;
    }
    let ok = m.fw.gles.sso.programs.get(&program).is_some_and(|s| s.separable && s.linked);
    if !ok {
        set_error(m, gl::INVALID_OPERATION);
    }
    ok
}

pub fn use_program_stages(m: &mut Machine) {
    let (pipeline, stages, program): (u32, u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    if !m.fw.gles.sso.pipelines.contains_key(&pipeline) {
        set_error(m, gl::INVALID_OPERATION);
        return;
    }
    if stages != 0xFFFF_FFFF && stages & !(VERTEX_BIT | FRAGMENT_BIT) != 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if !check_stage_program(m, program) {
        return;
    }
    if let Some(pl) = m.fw.gles.sso.pipelines.get_mut(&pipeline) {
        pl.use_stages(stages, program);
    }
}

pub fn active_shader_program(m: &mut Machine) {
    let (pipeline, program): (u32, u32) = m.args();
    if !require_context(m) {
        return;
    }
    if !m.fw.gles.sso.pipelines.contains_key(&pipeline) {
        set_error(m, gl::INVALID_OPERATION);
        return;
    }
    if program != 0 && unsafe { host_gl(m).IsProgram(program) } == 0 {
        set_error(m, gl::INVALID_VALUE);
        return;
    }
    if let Some(pl) = m.fw.gles.sso.pipelines.get_mut(&pipeline) {
        pl.active = program;
    }
}

fn stage_source(m: &Machine, p: u32, kind: u32) -> Option<String> {
    m.fw.gles.sso.programs.get(&p)?.stages.iter().find(|(k, _)| *k == kind).map(|(_, s)| s.clone())
}

fn combo(m: &mut Machine, v: u32, f: u32) -> bool {
    if let Some(c) = m.fw.gles.sso.combos.get(&(v, f)) {
        return c.linked;
    }
    let (Some(vs), Some(fs)) = (stage_source(m, v, gl::VERTEX_SHADER), stage_source(m, f, gl::FRAGMENT_SHADER)) else {
        return false;
    };
    let attribs = m.fw.gles.sso.programs.get(&v).map(|s| s.attribs.clone()).unwrap_or_default();
    let g = host_gl(m);
    let c = unsafe {
        let (a, aok) = compile(g, gl::VERTEX_SHADER, &vs);
        let (b, bok) = compile(g, gl::FRAGMENT_SHADER, &fs);
        let host = g.CreateProgram();
        g.AttachShader(host, a);
        g.AttachShader(host, b);
        for (name, loc) in &attribs {
            if let Ok(cn) = std::ffi::CString::new(name.as_str()) {
                g.BindAttribLocation(host, *loc, cn.as_ptr());
            }
        }
        g.LinkProgram(host);
        let mut linked = 0;
        g.GetProgramiv(host, gl::LINK_STATUS, &mut linked);
        let mut log = program_log(g, host);
        if !aok {
            log.push_str(&shader_log(g, a));
        }
        if !bok {
            log.push_str(&shader_log(g, b));
        }
        g.DetachShader(host, a);
        g.DetachShader(host, b);
        g.DeleteShader(a);
        g.DeleteShader(b);
        Combo { host, linked: linked != 0, log, uploaded: [0, 0], locs: HashMap::new() }
    };
    let ok = c.linked;
    m.fw.gles.sso.combos.insert((v, f), c);
    ok
}

pub fn validate_program_pipeline(m: &mut Machine) {
    let (pipeline,): (u32,) = m.args();
    if !require_context(m) {
        return;
    }
    let Some(pl) = m.fw.gles.sso.pipelines.get(&pipeline).cloned() else {
        set_error(m, gl::INVALID_OPERATION);
        return;
    };
    let (valid, log) = if pl.vertex == 0 || pl.fragment == 0 {
        (false, "program pipeline lacks a vertex or fragment stage".to_string())
    } else {
        let ok = combo(m, pl.vertex, pl.fragment);
        (ok, m.fw.gles.sso.combos.get(&(pl.vertex, pl.fragment)).map(|c| c.log.clone()).unwrap_or_default())
    };
    if let Some(p) = m.fw.gles.sso.pipelines.get_mut(&pipeline) {
        p.valid = valid;
        p.log = log;
    }
}

pub fn get_program_pipelineiv(m: &mut Machine) {
    let (pipeline, pname, out): (u32, u32, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let Some(pl) = m.fw.gles.sso.pipelines.get(&pipeline) else {
        set_error(m, gl::INVALID_OPERATION);
        return;
    };
    let v = match pname {
        ACTIVE_PROGRAM => pl.active as i32,
        gl::VERTEX_SHADER => pl.vertex as i32,
        gl::FRAGMENT_SHADER => pl.fragment as i32,
        gl::VALIDATE_STATUS => pl.valid as i32,
        gl::INFO_LOG_LENGTH => if pl.log.is_empty() { 0 } else { pl.log.len() as i32 + 1 },
        _ => {
            set_error(m, gl::INVALID_ENUM);
            return;
        }
    };
    m.mem_mut().write_u32(out, v as u32);
}

pub fn get_program_pipeline_info_log(m: &mut Machine) {
    let (pipeline, size, len_out, buf): (u32, i32, GuestPtr, GuestPtr) = m.args();
    if !require_context(m) {
        return;
    }
    let Some(pl) = m.fw.gles.sso.pipelines.get(&pipeline) else {
        set_error(m, gl::INVALID_VALUE);
        return;
    };
    let log = pl.log.clone().into_bytes();
    copy_out_string(m, &log, log.len() as i32, size, len_out, buf);
}

pub enum Draw {
    Program,
    Pipeline,
    Invalid,
}

pub fn prepare_draw(m: &mut Machine) -> Draw {
    if m.fw.gles.program != 0 || m.fw.gles.sso.bound == 0 {
        return Draw::Program;
    }
    let Some(pl) = m.fw.gles.sso.pipelines.get(&m.fw.gles.sso.bound).cloned() else {
        return Draw::Program;
    };
    if pl.vertex == 0 || pl.fragment == 0 || !combo(m, pl.vertex, pl.fragment) {
        set_error(m, gl::INVALID_OPERATION);
        return Draw::Invalid;
    }
    let key = (pl.vertex, pl.fragment);
    let Some(host) = m.fw.gles.sso.combos.get(&key).map(|c| c.host) else {
        return Draw::Invalid;
    };
    unsafe { host_gl(m).UseProgram(host) };
    let stages = if pl.vertex == pl.fragment { vec![(0, pl.vertex)] } else { vec![(0, pl.vertex), (1, pl.fragment)] };
    for (i, p) in stages {
        let Some(sp) = m.fw.gles.sso.programs.get(&p) else { continue };
        let Some(c) = m.fw.gles.sso.combos.get_mut(&key) else { continue };
        if c.uploaded[i] == sp.version {
            continue;
        }
        let Some(g) = m.fw.uikit.host.as_ref().map(|h| &h.gl) else { continue };
        let chost = c.host;
        for (loc, v) in &sp.values {
            let hl = *c.locs.entry((p, *loc)).or_insert_with(|| {
                let name = sp.names.get(loc).cloned().unwrap_or_default();
                std::ffi::CString::new(name).map(|cn| unsafe { g.GetUniformLocation(chost, cn.as_ptr()) }).unwrap_or(-1)
            });
            if hl >= 0 {
                unsafe { v.apply(g, hl) };
            }
        }
        c.uploaded[i] = sp.version;
        if pl.vertex == pl.fragment {
            c.uploaded[1] = sp.version;
        }
    }
    Draw::Pipeline
}

pub fn finish_draw(m: &mut Machine) {
    unsafe { host_gl(m).UseProgram(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fv(comps: u32, count: i32, vals: &[f32]) -> UVal {
        UVal { kind: 0, comps, count, words: vals.iter().map(|x| x.to_bits()).collect() }
    }

    #[test]
    fn element_names_split_into_base_and_index() {
        assert_eq!(split_element("a[3]"), ("a", 3));
        assert_eq!(split_element("s.v[0]"), ("s.v", 0));
        assert_eq!(split_element("color"), ("color", 0));
    }

    #[test]
    fn stored_values_keep_last_write_and_cover_array_elements() {
        let mut p = SepProgram { separable: true, linked: true, ..Default::default() };
        for i in 0..4 {
            p.names.insert(10 + i, format!("arr[{i}]"));
        }
        p.names.insert(3, "tint".into());
        p.store(10, fv(2, 4, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]), 1);
        p.store(3, fv(4, 1, &[1.0, 2.0, 3.0, 4.0]), 2);
        assert_eq!(p.stored_element(12), Some((0, vec![4.0f32.to_bits(), 5.0f32.to_bits()])));
        p.store(12, fv(2, 1, &[9.0, 9.5]), 3);
        assert_eq!(p.stored_element(12), Some((0, vec![9.0f32.to_bits(), 9.5f32.to_bits()])));
        assert_eq!(p.stored_element(13), Some((0, vec![6.0f32.to_bits(), 7.0f32.to_bits()])));
        p.store(10, fv(2, 4, &[0.0; 8]), 4);
        assert_eq!(p.stored_element(12), Some((0, vec![0, 0])));
        assert_eq!(p.values.len(), 3);
        assert_eq!(p.version, 4);
        assert_eq!(p.stored_element(99), None);
    }

    #[test]
    fn pipeline_stages_follow_bits() {
        let mut pl = Pipeline::default();
        pl.use_stages(0xFFFF_FFFF, 5);
        assert_eq!((pl.vertex, pl.fragment), (5, 5));
        pl.use_stages(FRAGMENT_BIT, 7);
        assert_eq!((pl.vertex, pl.fragment), (5, 7));
        pl.use_stages(VERTEX_BIT, 0);
        assert_eq!((pl.vertex, pl.fragment), (0, 7));
    }

    #[test]
    fn companion_vertex_declares_fragment_varyings() {
        let f = "precision mediump float;\n// varying vec2 dead;\nvarying lowp vec4 vColor;\nvarying highp vec2 uv[2], st;\nuniform sampler2D t;\nvec4 f(in vec2 a) { return vec4(a, 0.0, 1.0); }\nvoid main() { gl_FragColor = texture2D(t, uv[0]) * vColor; }\n";
        let v = companion_vertex(f);
        assert!(v.contains("varying lowp vec4 vColor;"));
        assert!(v.contains("varying highp vec2 uv[2], st;"));
        assert!(!v.contains("dead"));
        assert!(!v.contains("sampler2D"));
        assert!(!v.contains("in vec2 a"));
        let f3 = "#version 300 es\nprecision mediump float;\nflat in mediump vec3 n;\nout vec4 o;\nvoid main() { o = vec4(n, 1.0); }\n";
        let v3 = companion_vertex(f3);
        assert!(v3.starts_with("#version 300 es\n"));
        assert!(v3.contains("flat out mediump vec3 n;"));
        assert!(!v3.contains("out vec4 o"));
    }
}

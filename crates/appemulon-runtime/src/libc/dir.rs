use super::set_errno;
use super::user_path;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const ENOENT: i32 = 2;

const EBADF: i32 = 9;

const ENOTDIR: i32 = 20;

const DIRENT_SIZE: u32 = 1048;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DirStream {
    names: Vec<(String, u8)>,
    pos: usize,
    entry: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) dirs: HashMap<GuestPtr, DirStream>,
    pub(crate) named_sems: HashMap<String, GuestPtr>,
    pub(crate) sem_values: HashMap<GuestPtr, i64>,
    pub(crate) handlers: HashMap<i32, [u32; 3]>,
    pub fault_streak: (u32, u32),
    pub sigreturn: GuestPtr,
    pub signal_frames: Vec<(u32, GuestPtr)>,
    pub addrinfos: HashMap<GuestPtr, Vec<GuestPtr>>,
    pub(crate) arch_info: GuestPtr,
}

fn dir_entries(m: &Machine, p: &str) -> Result<Vec<(String, u8)>, i32> {
    if !m.fs.is_dir(p) {
        let exists = m.fs.resolve(p).is_some_and(|h| h.host.exists());
        return Err(if exists { ENOTDIR } else { ENOENT });
    }
    let mut names: Vec<(String, u8)> = vec![(".".into(), 4), ("..".into(), 4)];
    if let Some(hp) = m.fs.resolve(p) {
        if let Ok(rd) = crate::payload::read_dir(&hp.host) {
            let mut v: Vec<(String, u8)> = rd.flatten().map(|e| (crate::fs::guest_name(&e.file_name().to_string_lossy()), if e.path().is_dir() { 4 } else { 8 })).collect();
            v.sort();
            names.extend(v);
        }
    }
    if let Some(b) = m.fs.bundle_in(p) {
        if !names.iter().any(|(n, _)| *n == b) {
            names.push((b, 4));
        }
    }
    for l in m.fs.links_in(p) {
        names.push((l, 10));
    }
    Ok(names)
}

fn opendir(m: &mut Machine) {
    let (path,): (GuestPtr,) = m.args();
    let Some(p) = user_path(m, path) else {
        m.ret_u32(0);
        return;
    };
    let names = match dir_entries(m, &p) {
        Ok(n) => n,
        Err(e) => {
            set_errno(m, e);
            m.ret_u32(0);
            return;
        }
    };
    let d = m.heap.alloc(16);
    let entry = m.heap.alloc(DIRENT_SIZE);
    m.fw.libc.extra2.dirs.insert(d, DirStream { names, pos: 0, entry });
    m.ret_u32(d);
}

fn fill_dirent(m: &mut Machine, out: GuestPtr, name: &str, kind: u8, index: usize) {
    m.mem_mut().fill(out, 0, DIRENT_SIZE);
    let bytes = name.as_bytes();
    let n = bytes.len().min(1023);
    let mem = m.mem_mut();
    mem.write_u64(out, index as u64 + 2);
    mem.write_u64(out + 8, index as u64 + 1);
    mem.write_u16(out + 16, DIRENT_SIZE as u16);
    mem.write_u16(out + 18, n as u16);
    mem.write_u8(out + 20, kind);
    mem.write_bytes(out + 21, &bytes[..n]);
}

fn next_entry(m: &mut Machine, d: GuestPtr) -> Option<Option<(String, u8, usize)>> {
    let s = m.fw.libc.extra2.dirs.get_mut(&d)?;
    let r = s.names.get(s.pos).cloned().map(|(n, k)| (n, k, s.pos));
    if r.is_some() {
        s.pos += 1;
    }
    Some(r)
}

fn readdir(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    match next_entry(m, d) {
        None => {
            set_errno(m, EBADF);
            m.ret_u32(0);
        }
        Some(None) => m.ret_u32(0),
        Some(Some((name, kind, i))) => {
            let out = m.fw.libc.extra2.dirs[&d].entry;
            fill_dirent(m, out, &name, kind, i);
            m.ret_u32(out);
        }
    }
}

fn readdir_r(m: &mut Machine) {
    let (d, entry, result): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    match next_entry(m, d) {
        None => m.ret_i32(EBADF),
        Some(None) => {
            m.mem_mut().write_u32(result, 0);
            m.ret_i32(0);
        }
        Some(Some((name, kind, i))) => {
            fill_dirent(m, entry, &name, kind, i);
            m.mem_mut().write_u32(result, entry);
            m.ret_i32(0);
        }
    }
}

fn rewinddir(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    if let Some(s) = m.fw.libc.extra2.dirs.get_mut(&d) {
        s.pos = 0;
    }
}

fn closedir(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    match m.fw.libc.extra2.dirs.remove(&d) {
        Some(s) => {
            m.heap.free(s.entry);
            m.heap.free(d);
            m.ret_i32(0);
        }
        None => {
            set_errno(m, EBADF);
            m.ret_i32(-1);
        }
    }
}

const GLOB_APPEND: i32 = 0x0001;
const GLOB_DOOFFS: i32 = 0x0002;
const GLOB_ERR: i32 = 0x0004;
const GLOB_MARK: i32 = 0x0008;
const GLOB_NOCHECK: i32 = 0x0010;
const GLOB_NOSORT: i32 = 0x0020;
const GLOB_ALTDIRFUNC: i32 = 0x0040;
const GLOB_BRACE: i32 = 0x0080;
const GLOB_MAGCHAR: i32 = 0x0100;
const GLOB_NOMAGIC: i32 = 0x0200;
const GLOB_TILDE: i32 = 0x0800;
const GLOB_NOESCAPE: i32 = 0x2000;
const GLOB_LIMIT: i32 = 0x4000;
const GLOB_NOSPACE: i32 = -1;
const GLOB_ABORTED: i32 = -2;
const GLOB_NOMATCH: i32 = -3;
const GLOB_ARG_MAX: usize = 256 * 1024;
const S_IFMT: u32 = 0o170000;
const S_IFDIR: u32 = 0o040000;
const S_IFLNK: u32 = 0o120000;
const S_IFREG: u32 = 0o100000;
const STAT_SIZE: u32 = 144;

struct Globber {
    flags: i32,
    errfunc: GuestPtr,
    alt: Option<[GuestPtr; 5]>,
    found: Vec<Vec<u8>>,
    matched: i32,
    bytes: usize,
}

fn escaped(flags: i32) -> bool {
    flags & GLOB_NOESCAPE == 0
}

fn has_magic(comp: &[u8], flags: i32) -> bool {
    let mut i = 0;
    while i < comp.len() {
        match comp[i] {
            b'\\' if escaped(flags) => i += 1,
            b'*' | b'?' => return true,
            b'[' if comp[i + 1..].contains(&b']') => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

fn unescape(comp: &[u8], flags: i32) -> Vec<u8> {
    if !escaped(flags) {
        return comp.to_vec();
    }
    let mut out = Vec::with_capacity(comp.len());
    let mut i = 0;
    while i < comp.len() {
        if comp[i] == b'\\' && i + 1 < comp.len() {
            i += 1;
        }
        out.push(comp[i]);
        i += 1;
    }
    out
}

fn brace_alternatives(p: &[u8], flags: i32) -> Vec<Vec<u8>> {
    let esc = escaped(flags);
    let mut i = 0;
    let mut open = None;
    while i < p.len() {
        match p[i] {
            b'\\' if esc => i += 1,
            b'{' if p.get(i + 1) != Some(&b'}') => {
                open = Some(i);
                break;
            }
            _ => {}
        }
        i += 1;
    }
    let Some(start) = open else { return vec![p.to_vec()] };
    let mut depth = 0;
    let mut cuts = vec![start];
    let mut close = None;
    let mut j = start;
    while j < p.len() {
        match p[j] {
            b'\\' if esc => j += 1,
            b'[' => {
                if let Some(k) = p[j + 1..].iter().position(|c| *c == b']') {
                    j += k + 1;
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            b',' if depth == 1 => cuts.push(j),
            _ => {}
        }
        j += 1;
    }
    let Some(end) = close else { return vec![p.to_vec()] };
    cuts.push(end);
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let mut alt = p[..start].to_vec();
        alt.extend_from_slice(&p[w[0] + 1..w[1]]);
        alt.extend_from_slice(&p[end + 1..]);
        out.extend(brace_alternatives(&alt, flags));
    }
    out
}

fn expand_tilde(m: &Machine, p: &[u8]) -> Vec<u8> {
    if p.first() != Some(&b'~') {
        return p.to_vec();
    }
    let end = p.iter().position(|c| *c == b'/').unwrap_or(p.len());
    let user = &p[1..end];
    if !user.is_empty() && user != b"mobile" {
        return p.to_vec();
    }
    let mut out = m.fs.guest_home().as_bytes().to_vec();
    out.extend_from_slice(&p[end..]);
    out
}

fn guest_string(m: &mut Machine, bytes: &[u8]) -> GuestPtr {
    let p = m.heap.alloc(bytes.len() as u32 + 1);
    m.mem_mut().write_bytes(p, bytes);
    m.mem_mut().write_u8(p + bytes.len() as u32, 0);
    p
}

fn glob_list(m: &mut Machine, g: &Globber, dir: &[u8]) -> Result<Vec<Vec<u8>>, i32> {
    let Some(alt) = g.alt else {
        let d = String::from_utf8_lossy(dir).into_owned();
        return dir_entries(m, &d).map(|v| v.into_iter().map(|(n, _)| n.into_bytes()).collect());
    };
    let path = guest_string(m, dir);
    let d = m.call_guest(alt[2], &[path]).0;
    m.heap.free(path);
    if d == 0 {
        return Err(super::errno(m));
    }
    let mut names = Vec::new();
    loop {
        let e = m.call_guest(alt[1], &[d]).0;
        if e == 0 {
            break;
        }
        let len = m.mem().read_u16(e + 18) as u32;
        names.push(m.mem().bytes(e + 21, len).to_vec());
    }
    m.call_guest(alt[0], &[d]);
    Ok(names)
}

fn glob_mode(m: &mut Machine, g: &Globber, path: &[u8], follow: bool) -> Option<u32> {
    let Some(alt) = g.alt else {
        let p = String::from_utf8_lossy(path).into_owned();
        if !follow && m.fs.link_target(&p).is_some() {
            return Some(S_IFLNK);
        }
        if m.fs.is_dir(&p) {
            return Some(S_IFDIR);
        }
        if path.ends_with(b"/") {
            return None;
        }
        return m.fs.resolve(&p).filter(|h| h.host.exists()).map(|_| S_IFREG);
    };
    let p = guest_string(m, path);
    let st = m.heap.alloc(STAT_SIZE);
    let r = m.call_guest(if follow { alt[4] } else { alt[3] }, &[p, st]).0 as i32;
    let mode = m.mem().read_u16(st + 4) as u32;
    m.heap.free(st);
    m.heap.free(p);
    (r == 0).then_some(mode)
}

fn glob_add(g: &mut Globber, path: Vec<u8>) -> Result<(), i32> {
    g.bytes += path.len() + 1 + 4;
    if g.flags & GLOB_LIMIT != 0 && g.bytes > GLOB_ARG_MAX {
        return Err(GLOB_NOSPACE);
    }
    g.found.push(path);
    Ok(())
}

fn glob_walk(m: &mut Machine, g: &mut Globber, prefix: Vec<u8>, comps: &[Vec<u8>]) -> Result<(), i32> {
    let Some((comp, rest)) = comps.split_first() else {
        let Some(mode) = glob_mode(m, g, &prefix, false) else { return Ok(()) };
        let mut path = prefix;
        if g.flags & GLOB_MARK != 0 && !path.ends_with(b"/") {
            let dir = match mode & S_IFMT {
                S_IFDIR => true,
                S_IFLNK => glob_mode(m, g, &path, true).is_some_and(|t| t & S_IFMT == S_IFDIR),
                _ => false,
            };
            if dir {
                path.push(b'/');
            }
        }
        g.matched += 1;
        return glob_add(g, path);
    };
    let sep: &[u8] = if rest.is_empty() { b"" } else { b"/" };
    if !has_magic(comp, g.flags) {
        let mut next = prefix;
        next.extend_from_slice(&unescape(comp, g.flags));
        next.extend_from_slice(sep);
        return glob_walk(m, g, next, rest);
    }
    let dir = if prefix.is_empty() { b".".to_vec() } else { prefix.clone() };
    let names = match glob_list(m, g, &dir) {
        Ok(n) => n,
        Err(errno) => {
            if g.errfunc != 0 {
                let p = guest_string(m, &dir);
                let r = m.call_guest(g.errfunc, &[p, errno as u32]).0;
                m.heap.free(p);
                if r != 0 || g.flags & GLOB_ERR != 0 {
                    return Err(GLOB_ABORTED);
                }
            }
            return Ok(());
        }
    };
    let fnm = if escaped(g.flags) { 4 } else { 5 };
    for name in names {
        if name.first() == Some(&b'.') && comp.first() != Some(&b'.') {
            continue;
        }
        if !super::string::fnmatch_impl(comp, &name, fnm, true) {
            continue;
        }
        let mut next = prefix.clone();
        next.extend_from_slice(&name);
        next.extend_from_slice(sep);
        glob_walk(m, g, next, rest)?;
    }
    Ok(())
}

fn glob_pattern(m: &mut Machine, g: &mut Globber, pattern: &[u8]) -> i32 {
    let expanded = if g.flags & GLOB_TILDE != 0 { expand_tilde(m, pattern) } else { pattern.to_vec() };
    let before = g.found.len();
    let (prefix, body) = match expanded.strip_prefix(b"/") {
        Some(b) => (b"/".to_vec(), b),
        None => (Vec::new(), &expanded[..]),
    };
    let comps: Vec<Vec<u8>> = body.split(|c| *c == b'/').map(|c| c.to_vec()).collect();
    if comps.iter().any(|c| has_magic(c, g.flags)) {
        g.flags |= GLOB_MAGCHAR;
    }
    if let Err(e) = glob_walk(m, g, prefix, &comps) {
        return e;
    }
    if g.found.len() == before {
        if g.flags & GLOB_NOCHECK != 0 || (g.flags & GLOB_NOMAGIC != 0 && g.flags & GLOB_MAGCHAR == 0) {
            let literal = unescape(pattern, g.flags);
            return glob_add(g, literal).err().unwrap_or(0);
        }
        return GLOB_NOMATCH;
    }
    if g.flags & GLOB_NOSORT == 0 {
        g.found[before..].sort();
    }
    0
}

fn glob(m: &mut Machine) {
    let (pat, flags, errfunc, pglob): (GuestPtr, i32, GuestPtr, GuestPtr) = m.args();
    let pattern = m.mem().cstr_bytes(pat).to_vec();
    let mem = m.mem_mut();
    if flags & GLOB_APPEND == 0 {
        mem.write_u32(pglob, 0);
        mem.write_u32(pglob + 16, 0);
        if flags & GLOB_DOOFFS == 0 {
            mem.write_u32(pglob + 8, 0);
        }
    }
    mem.write_u32(pglob + 4, 0);
    mem.write_u32(pglob + 20, errfunc);
    let old_count = mem.read_u32(pglob);
    let offs = mem.read_u32(pglob + 8);
    let old_pathv = mem.read_u32(pglob + 16);
    let alt = (flags & GLOB_ALTDIRFUNC != 0).then(|| [mem.read_u32(pglob + 24), mem.read_u32(pglob + 28), mem.read_u32(pglob + 32), mem.read_u32(pglob + 36), mem.read_u32(pglob + 40)]);
    let mut g = Globber { flags: flags & !GLOB_MAGCHAR, errfunc, alt, found: Vec::new(), matched: 0, bytes: 0 };
    let alternatives = if flags & GLOB_BRACE != 0 { brace_alternatives(&pattern, flags) } else { vec![pattern] };
    let mut r = 0;
    for alt in alternatives {
        r = glob_pattern(m, &mut g, &alt);
        if r == GLOB_ABORTED || r == GLOB_NOSPACE {
            break;
        }
    }
    if !g.found.is_empty() {
        let total = offs + old_count + g.found.len() as u32 + 1;
        let pathv = m.heap.alloc(total * 4);
        for i in 0..offs + old_count {
            let v = if old_pathv != 0 && i >= offs { m.mem().read_u32(old_pathv + i * 4) } else { 0 };
            m.mem_mut().write_u32(pathv + i * 4, v);
        }
        for (i, path) in g.found.iter().enumerate() {
            let s = guest_string(m, path);
            m.mem_mut().write_u32(pathv + (offs + old_count + i as u32) * 4, s);
        }
        m.mem_mut().write_u32(pathv + (total - 1) * 4, 0);
        if old_pathv != 0 {
            m.heap.free(old_pathv);
        }
        let mem = m.mem_mut();
        mem.write_u32(pglob + 16, pathv);
        mem.write_u32(pglob, old_count + g.found.len() as u32);
    }
    let mem = m.mem_mut();
    mem.write_u32(pglob + 4, g.matched as u32);
    mem.write_u32(pglob + 12, g.flags as u32);
    m.ret_i32(r);
}

fn globfree(m: &mut Machine) {
    let (pglob,): (GuestPtr,) = m.args();
    let count = m.mem().read_u32(pglob);
    let offs = m.mem().read_u32(pglob + 8);
    let pathv = m.mem().read_u32(pglob + 16);
    if pathv != 0 {
        for i in offs..offs + count {
            let s = m.mem().read_u32(pathv + i * 4);
            if s != 0 {
                m.heap.free(s);
            }
        }
        m.heap.free(pathv);
    }
    m.mem_mut().write_u32(pglob + 16, 0);
}


pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_opendir", opendir),
    ("_readdir", readdir),
    ("_readdir_r", readdir_r),
    ("_rewinddir", rewinddir),
    ("_closedir", closedir),
    ("_glob", glob),
    ("_globfree", globfree),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn paths(b: &Bench, pglob: u32) -> Vec<String> {
        let n = b.read_u32(pglob);
        let offs = b.read_u32(pglob + 8);
        let v = b.read_u32(pglob + 16);
        (offs..offs + n).map(|i| b.read_cstr(b.read_u32(v + i * 4))).collect()
    }

    #[test]
    fn glob_matches_sorts_marks_and_appends() {
        let mut b = Bench::new();
        let home = b.fs.guest_home().to_string();
        let dir = format!("{home}/Documents/g");
        let host = b.fs.resolve(&dir).expect("resolved").host;
        std::fs::create_dir_all(host.join("sub")).unwrap();
        for f in ["b.txt", "a.txt", ".hidden.txt", "sub/c.txt", "notes.md"] {
            std::fs::write(host.join(f), b"x").unwrap();
        }
        let pglob = b.alloc(44);
        b.write(pglob, &[0; 44]);
        let pat = b.cstr(&format!("{dir}/*.txt"));
        assert_eq!(b.call_u32("_glob", &[pat, 0, 0, pglob]), 0);
        assert_eq!(paths(&b, pglob), vec![format!("{dir}/a.txt"), format!("{dir}/b.txt")]);
        assert_eq!(b.read_u32(pglob + 4), 2);
        assert_ne!(b.read_u32(pglob + 12) & 0x100, 0);
        b.call_u32("_globfree", &[pglob]);
        assert_eq!(b.read_u32(pglob + 16), 0);

        let pat = b.cstr(&format!("{dir}/*"));
        assert_eq!(b.call_u32("_glob", &[pat, 0x8, 0, pglob]), 0);
        assert_eq!(paths(&b, pglob), vec![format!("{dir}/a.txt"), format!("{dir}/b.txt"), format!("{dir}/notes.md"), format!("{dir}/sub/")]);
        let pat = b.cstr(&format!("{dir}/s?b/[a-c].txt"));
        assert_eq!(b.call_u32("_glob", &[pat, 0x1, 0, pglob]), 0);
        assert_eq!(b.read_u32(pglob), 5);
        assert_eq!(paths(&b, pglob)[4], format!("{dir}/sub/c.txt"));
        b.call_u32("_globfree", &[pglob]);

        let pat = b.cstr(&format!("{dir}/{{b,a}}.txt"));
        assert_eq!(b.call_u32("_glob", &[pat, 0x80, 0, pglob]), 0);
        assert_eq!(paths(&b, pglob), vec![format!("{dir}/b.txt"), format!("{dir}/a.txt")]);
        b.call_u32("_globfree", &[pglob]);

        let pat = b.cstr(&format!("{dir}/.*.txt"));
        assert_eq!(b.call_u32("_glob", &[pat, 0, 0, pglob]), 0);
        assert_eq!(paths(&b, pglob), vec![format!("{dir}/.hidden.txt")]);
        b.call_u32("_globfree", &[pglob]);

        let pat = b.cstr(&format!("{dir}/*.zip"));
        assert_eq!(b.call_u32("_glob", &[pat, 0, 0, pglob]) as i32, -3);
        assert_eq!(b.read_u32(pglob), 0);
        assert_eq!(b.call_u32("_glob", &[pat, 0x10 | 0x2, 0, pglob]), 0);
        assert_eq!(paths(&b, pglob), vec![format!("{dir}/*.zip")]);
        assert_eq!(b.read_u32(pglob + 4), 0);
        b.call_u32("_globfree", &[pglob]);

        let pat = b.cstr("~/Documents/g/a.t?t");
        assert_eq!(b.call_u32("_glob", &[pat, 0x800, 0, pglob]), 0);
        assert_eq!(paths(&b, pglob), vec![format!("{dir}/a.txt")]);
        b.call_u32("_globfree", &[pglob]);
    }
}

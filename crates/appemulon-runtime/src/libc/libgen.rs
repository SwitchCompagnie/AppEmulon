use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub(crate) fn basename_of(path: &[u8]) -> Vec<u8> {
    if path.is_empty() {
        return b".".to_vec();
    }
    let trimmed: &[u8] = {
        let mut end = path.len();
        while end > 1 && path[end - 1] == b'/' {
            end -= 1;
        }
        &path[..end]
    };
    if trimmed == b"/" {
        return b"/".to_vec();
    }
    match trimmed.iter().rposition(|c| *c == b'/') {
        Some(i) => trimmed[i + 1..].to_vec(),
        None => trimmed.to_vec(),
    }
}

fn basename(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let src = if p == 0 { Vec::new() } else { m.mem().cstr_bytes(p).to_vec() };
    let out = basename_of(&src);
    if m.fw.libc.basename_buf == 0 {
        m.fw.libc.basename_buf = m.alloc_static(1024);
    }
    let buf = m.fw.libc.basename_buf;
    let n = out.len().min(1023);
    m.mem_mut().write_cstr(buf, &out[..n]);
    m.ret_u32(buf);
}

fn dirname_of(path: &[u8]) -> Vec<u8> {
    let mut end = path.len();
    while end > 1 && path[end - 1] == b'/' {
        end -= 1;
    }
    let trimmed = &path[..end];
    match trimmed.iter().rposition(|c| *c == b'/') {
        None => b".".to_vec(),
        Some(i) => {
            let mut j = i;
            while j > 0 && trimmed[j - 1] == b'/' {
                j -= 1;
            }
            if j == 0 { b"/".to_vec() } else { trimmed[..j].to_vec() }
        }
    }
}

fn dirname(m: &mut Machine) {
    let (p,): (GuestPtr,) = m.args();
    let src = if p == 0 { Vec::new() } else { m.mem().cstr_bytes(p).to_vec() };
    let out = dirname_of(&src);
    if m.fw.libc.dirname_buf == 0 {
        m.fw.libc.dirname_buf = m.alloc_static(1024);
    }
    let buf = m.fw.libc.dirname_buf;
    let n = out.len().min(1023);
    m.mem_mut().write_cstr(buf, &out[..n]);
    m.ret_u32(buf);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_basename", basename),
    ("_dirname", dirname),
];

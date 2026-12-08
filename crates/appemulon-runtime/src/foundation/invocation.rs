use crate::objc::{self, alloc_object, autorelease, free_object, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SignatureData {
    pub types: Vec<String>,
    pub cstrs: Vec<GuestPtr>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct InvocationData {
    sig: Id,
    args: Vec<Vec<u8>>,
    ret: Vec<u8>,
    retained: bool,
}

fn skip_qualifiers(s: &[u8], i: &mut usize) {
    while *i < s.len() && b"rnNoORV".contains(&s[*i]) {
        *i += 1;
    }
}

fn skip_type(s: &[u8], i: &mut usize) {
    skip_qualifiers(s, i);
    if *i >= s.len() {
        return;
    }
    let c = s[*i];
    *i += 1;
    match c {
        b'^' => skip_type(s, i),
        b'@' => {
            if s.get(*i) == Some(&b'"') {
                *i += 1;
                while *i < s.len() && s[*i] != b'"' {
                    *i += 1;
                }
                *i += 1;
            } else if s.get(*i) == Some(&b'?') {
                *i += 1;
            }
        }
        b'{' | b'(' | b'[' => {
            let close = match c {
                b'{' => b'}',
                b'(' => b')',
                _ => b']',
            };
            let mut depth = 1;
            while *i < s.len() && depth > 0 {
                if s[*i] == c {
                    depth += 1;
                } else if s[*i] == close {
                    depth -= 1;
                }
                *i += 1;
            }
        }
        b'b' => {
            while *i < s.len() && s[*i].is_ascii_digit() {
                *i += 1;
            }
        }
        _ => {}
    }
}

pub fn split_types(raw: &str) -> Vec<String> {
    let s = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let start = i;
        skip_type(s, &mut i);
        if i == start {
            break;
        }
        out.push(String::from_utf8_lossy(&s[start..i]).into_owned());
        while i < s.len() && (s[i].is_ascii_digit() || s[i] == b'-' || s[i] == b'+') {
            i += 1;
        }
    }
    out
}

fn align_of(t: &[u8]) -> u32 {
    let mut i = 0;
    skip_qualifiers(t, &mut i);
    match t.get(i) {
        Some(b'c' | b'C' | b'B') => 1,
        Some(b's' | b'S') => 2,
        Some(b'q' | b'Q' | b'd') => 4,
        Some(b'{') => {
            let inner = struct_fields(&t[i..]);
            inner.iter().map(|f| align_of(f.as_bytes())).max().unwrap_or(1)
        }
        _ => 4,
    }
}

fn struct_fields(t: &[u8]) -> Vec<String> {
    let Some(eq) = t.iter().position(|c| *c == b'=') else {
        return Vec::new();
    };
    let body = &t[eq + 1..t.len().saturating_sub(1)];
    split_types(&String::from_utf8_lossy(body))
}

pub fn size_of(t: &str) -> u32 {
    let b = t.as_bytes();
    let mut i = 0;
    skip_qualifiers(b, &mut i);
    match b.get(i) {
        None | Some(b'v') => 0,
        Some(b'c' | b'C' | b'B') => 1,
        Some(b's' | b'S') => 2,
        Some(b'q' | b'Q' | b'd') => 8,
        Some(b'{') => {
            let mut off = 0u32;
            let mut max_align = 1;
            for f in struct_fields(&b[i..]) {
                let a = align_of(f.as_bytes());
                max_align = max_align.max(a);
                off = off.div_ceil(a) * a + size_of(&f);
            }
            off.div_ceil(max_align) * max_align
        }
        Some(b'(') => {
            let fields = struct_fields(&b[i..]);
            fields.iter().map(|f| size_of(f)).max().unwrap_or(0)
        }
        _ => 4,
    }
}

fn kind(t: &str) -> u8 {
    let b = t.as_bytes();
    let mut i = 0;
    skip_qualifiers(b, &mut i);
    b.get(i).copied().unwrap_or(b'v')
}

pub fn host_types(m: &Machine, cls: Class, name: &str) -> String {
    let mut c = cls;
    while c != 0 {
        let (class_name, meta) = match m.objc.classes.get(&c) {
            Some(info) => (info.name.clone(), info.is_meta),
            None => break,
        };
        let key = if meta { format!("{class_name}+") } else { class_name };
        if let Some((_, _, types)) = crate::objc::host_types::HOST_TYPES.iter().find(|(k, s, _)| *s == name && *k == key) {
            return types.to_string();
        }
        c = m.objc.superclass_of(c);
    }
    let n = name.matches(':').count();
    format!("@@:{}", "@".repeat(n))
}

pub fn signature_for(m: &mut Machine, cls: Class, sel: Sel) -> Option<Id> {
    let meth = m.objc.find_method(cls, sel)?;
    let types_ptr = m.mem().read_u32(meth.handle + 4);
    let raw = if types_ptr == 0 {
        let name = objc::sel_name(m, sel);
        host_types(m, cls, &name)
    } else {
        m.mem().cstr(types_ptr)
    };
    Some(new_signature(m, &raw))
}

pub fn new_signature(m: &mut Machine, raw: &str) -> Id {
    let cls = objc::class_named(m, "NSMethodSignature");
    let o = alloc_object(m, cls);
    let types = split_types(raw);
    let cstrs = types
        .iter()
        .map(|t| {
            let p = m.heap.alloc(t.len() as u32 + 1);
            m.mem_mut().write_cstr(p, t.as_bytes());
            p
        })
        .collect();
    m.objc.set_host(o, SignatureData { types, cstrs });
    autorelease(m, o)
}

fn sig(m: &mut Machine, s: Id) -> SignatureData {
    match m.objc.host::<SignatureData>(s) {
        Some(d) => d.clone(),
        None => m.crash("NSMethodSignature method on an invalid signature"),
    }
}

fn signature_with_types(m: &mut Machine) {
    let (_cls, _sel, p): (Class, Sel, GuestPtr) = m.args();
    let raw = m.mem().cstr(p);
    let r = new_signature(m, &raw);
    m.ret_u32(r);
}

fn number_of_arguments(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = sig(m, this).types.len().saturating_sub(1) as u32;
    m.ret_u32(r);
}

fn sig_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<SignatureData>(this) {
        for p in d.cstrs.clone() {
            m.heap.free(p);
        }
    }
    free_object(m, this);
}

fn argument_type(m: &mut Machine) {
    let (this, _sel, i): (Id, Sel, u32) = m.args();
    let s = sig(m, this);
    let Some(r) = s.cstrs.get(i as usize + 1).copied() else {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSMethodSignature getArgumentTypeAtIndex:]: index out of bounds");
    };
    m.ret_u32(r);
}

fn return_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = sig(m, this);
    let r = match s.cstrs.first() {
        Some(p) => *p,
        None => m.alloc_static_cstr("v"),
    };
    m.ret_u32(r);
}

fn return_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = sig(m, this);
    let r = s.types.first().map(|t| size_of(t)).unwrap_or(0);
    m.ret_u32(r);
}

fn frame_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = sig(m, this);
    let r: u32 = s.types.iter().skip(1).map(|t| size_of(t).div_ceil(4) * 4).sum();
    m.ret_u32(r);
}

fn is_oneway(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let s = sig(m, this);
    let r = s.types.first().is_some_and(|t| t.starts_with('V'));
    m.ret_bool(r);
}

fn sig_is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let r = other != NIL && m.objc.host::<SignatureData>(other).is_some() && sig(m, this).types == sig(m, other).types;
    m.ret_bool(r);
}

pub fn arguments_of(m: &Machine, this: Id) -> Vec<Vec<u8>> {
    m.objc.host::<InvocationData>(this).map(|d| d.args.clone()).unwrap_or_default()
}

pub fn set_return_bytes(m: &mut Machine, this: Id, bytes: &[u8]) {
    if let Some(d) = m.objc.host_mut::<InvocationData>(this) {
        let n = d.ret.len().min(bytes.len());
        d.ret[..n].copy_from_slice(&bytes[..n]);
    }
}

fn inv(m: &mut Machine, this: Id) -> &mut InvocationData {
    if m.objc.host::<InvocationData>(this).is_none() {
        m.crash("NSInvocation method on an invocation without a method signature");
    }
    m.objc.host_mut::<InvocationData>(this).expect("invocation")
}

fn invocation_with_signature(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Id) = m.args();
    if s == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "+[NSInvocation invocationWithMethodSignature:]: method signature argument cannot be nil");
    }
    let sd = sig(m, s);
    let args: Vec<Vec<u8>> = sd.types.iter().skip(1).map(|t| vec![0u8; size_of(t) as usize]).collect();
    let ret = vec![0u8; sd.types.first().map(|t| size_of(t)).unwrap_or(0) as usize];
    let o = alloc_object(m, cls);
    let s = objc::retain(m, s);
    m.objc.set_host(o, InvocationData { sig: s, args, ret, retained: false });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

pub fn forward_entry(m: &mut Machine) {
    let Some((recv, sel, stret)) = m.objc.pending_forward.take() else {
        m.crash("message forwarding entered without a pending message");
    };
    let dest = m.cpu.reg(0);
    let saved = m.cpu.save();
    let sig_sel = objc::sel(m, "methodSignatureForSelector:");
    let (s, _) = objc::msg_send(m, recv, sig_sel, &[sel]);
    m.cpu.restore(&saved);
    if s == NIL {
        let name = m.objc.class_name(isa(m, recv)).to_string();
        let reason = format!("-[{name} {}]: unrecognized selector sent to instance {recv:#x}", objc::sel_name(m, sel));
        objc::raise_exception(m, "NSInvalidArgumentException", &reason);
    }
    let sd = sig(m, s);
    let mut cursor = crate::abi::ArgCursor::new(m, if stret { 3 } else { 2 });
    let mut args: Vec<Vec<u8>> = vec![recv.to_le_bytes().to_vec(), sel.to_le_bytes().to_vec()];
    for t in sd.types.iter().skip(3) {
        let n = size_of(t) as usize;
        let mut bytes = Vec::with_capacity(n.div_ceil(4) * 4);
        for _ in 0..n.div_ceil(4).max(1) {
            bytes.extend_from_slice(&cursor.word(m).to_le_bytes());
        }
        bytes.truncate(n);
        args.push(bytes);
    }
    let ret = vec![0u8; sd.types.first().map(|t| size_of(t)).unwrap_or(0) as usize];
    let cls = objc::class_named(m, "NSInvocation");
    let o = alloc_object(m, cls);
    let s = objc::retain(m, s);
    m.objc.set_host(o, InvocationData { sig: s, args, ret, retained: false });
    let fwd = objc::sel(m, "forwardInvocation:");
    objc::msg_send(m, recv, fwd, &[o]);
    let mut bytes = m.objc.host::<InvocationData>(o).map(|d| d.ret.clone()).unwrap_or_default();
    objc::release(m, o);
    if stret {
        m.mem_mut().write_bytes(dest, &bytes);
        return;
    }
    bytes.resize(8, 0);
    m.cpu.set_reg(0, u32::from_le_bytes(bytes[0..4].try_into().unwrap()));
    m.cpu.set_reg(1, u32::from_le_bytes(bytes[4..8].try_into().unwrap()));
}

fn method_signature(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = inv(m, this).sig;
    m.ret_u32(r);
}

fn word_of(d: &InvocationData, i: usize) -> u32 {
    d.args.get(i).map(|a| {
        let mut w = [0u8; 4];
        let n = a.len().min(4);
        w[..n].copy_from_slice(&a[..n]);
        u32::from_le_bytes(w)
    }).unwrap_or(0)
}

fn set_word(m: &mut Machine, this: Id, i: usize, v: u32) {
    let retained = inv(m, this).retained;
    let old = word_of(inv(m, this), i);
    if retained && i == 0 {
        objc::retain(m, v);
        objc::release(m, old);
    }
    if let Some(a) = inv(m, this).args.get_mut(i) {
        a.clear();
        a.extend_from_slice(&v.to_le_bytes());
    }
}

fn target(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = word_of(inv(m, this), 0);
    m.ret_u32(r);
}

fn set_target(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    set_word(m, this, 0, t);
}

fn selector(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = word_of(inv(m, this), 1);
    m.ret_u32(r);
}

fn set_selector(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    set_word(m, this, 1, s);
}

fn arg_types(m: &mut Machine, this: Id) -> Vec<String> {
    let s = inv(m, this).sig;
    sig(m, s).types.into_iter().skip(1).collect()
}

fn check_index(m: &mut Machine, this: Id, i: i32) -> usize {
    let n = inv(m, this).args.len();
    if i < 0 || i as usize >= n {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSInvocation setArgument:atIndex:]: index out of bounds");
    }
    i as usize
}

fn set_argument(m: &mut Machine) {
    let (this, _sel, p, i): (Id, Sel, GuestPtr, i32) = m.args();
    let i = check_index(m, this, i);
    let len = inv(m, this).args[i].len() as u32;
    let bytes = m.mem().bytes(p, len).to_vec();
    let types = arg_types(m, this);
    let retained = inv(m, this).retained;
    if retained && i >= 2 && kind(&types[i]) == b'@' {
        let new = u32::from_le_bytes(bytes[..4].try_into().unwrap());
        let old = word_of(inv(m, this), i);
        objc::retain(m, new);
        objc::release(m, old);
    }
    inv(m, this).args[i] = bytes;
}

fn get_argument(m: &mut Machine) {
    let (this, _sel, p, i): (Id, Sel, GuestPtr, i32) = m.args();
    let i = check_index(m, this, i);
    let bytes = inv(m, this).args[i].clone();
    m.mem_mut().write_bytes(p, &bytes);
}

fn retain_arguments(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if inv(m, this).retained {
        return;
    }
    inv(m, this).retained = true;
    let types = arg_types(m, this);
    let target = word_of(inv(m, this), 0);
    objc::retain(m, target);
    for (i, t) in types.iter().enumerate().skip(2) {
        if kind(t) == b'@' {
            let o = word_of(inv(m, this), i);
            objc::retain(m, o);
        }
    }
}

fn arguments_retained(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = inv(m, this).retained;
    m.ret_bool(r);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct InvokeFrame {
    tid: u32,
    inv: Id,
    lr: u32,
    sp: u32,
    buf: GuestPtr,
    ret_len: u32,
}

fn start_invoke(m: &mut Machine, this: Id, target: Id) {
    let sel = word_of(inv(m, this), 1);
    if target == NIL {
        let n = inv(m, this).ret.len();
        inv(m, this).ret = vec![0; n];
        return;
    }
    let s = inv(m, this).sig;
    let ret_type = sig(m, s).types.first().cloned().unwrap_or_else(|| "v".into());
    let ret_len = size_of(&ret_type);
    let buf = if kind(&ret_type) == b'{' && ret_len > 4 { m.heap.alloc(ret_len) } else { 0 };
    let mut all = Vec::new();
    if buf != 0 {
        all.push(buf);
    }
    all.push(target);
    all.push(sel);
    for a in inv(m, this).args.iter().skip(2) {
        let mut b = a.clone();
        b.resize(b.len().div_ceil(4).max(1) * 4, 0);
        for c in b.chunks_exact(4) {
            all.push(u32::from_le_bytes(c.try_into().unwrap()));
        }
    }
    objc::retain(m, this);
    let imp = objc::receiver_lookup(m, target, sel);
    let lr = m.cpu.reg(14);
    let sp0 = m.cpu.reg(13);
    let stack_words = all.len().saturating_sub(4) as u32;
    let sp = (sp0 - stack_words * 4) & !7;
    for (i, w) in all.iter().enumerate() {
        if i < 4 {
            m.cpu.set_reg(i, *w);
        } else {
            m.mem_mut().write_u32(sp + (i as u32 - 4) * 4, *w);
        }
    }
    let tid = crate::thread::current_id(m);
    m.fw.foundation.invoke_frames.push(InvokeFrame { tid, inv: this, lr, sp: sp0, buf, ret_len });
    if m.fw.foundation.invoke_return == 0 {
        m.fw.foundation.invoke_return = crate::dyld::host_fn_trampoline(m, "<NSInvocation return>", invoke_return);
    }
    let ret = m.fw.foundation.invoke_return;
    m.cpu.set_reg(13, sp);
    m.cpu.set_reg(14, ret);
    m.cpu.set_pc_with_thumb(imp);
}

fn invoke_return(m: &mut Machine) {
    let tid = crate::thread::current_id(m);
    let Some(i) = m.fw.foundation.invoke_frames.iter().rposition(|f| f.tid == tid) else {
        m.crash("an NSInvocation call returned without a pending invocation frame");
    };
    let f = m.fw.foundation.invoke_frames.remove(i);
    let bytes = if f.buf != 0 {
        let b = m.mem().bytes(f.buf, f.ret_len).to_vec();
        m.heap.free(f.buf);
        b
    } else {
        let mut b = m.cpu.reg(0).to_le_bytes().to_vec();
        b.extend_from_slice(&m.cpu.reg(1).to_le_bytes());
        b.truncate(f.ret_len as usize);
        b
    };
    inv(m, f.inv).ret = bytes;
    objc::release(m, f.inv);
    m.cpu.set_reg(13, f.sp);
    m.cpu.set_pc_with_thumb(f.lr);
}

fn invoke(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let target = word_of(inv(m, this), 0);
    start_invoke(m, this, target);
}

fn invoke_with_target(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    set_word(m, this, 0, t);
    start_invoke(m, this, t);
}

fn get_return_value(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    let bytes = inv(m, this).ret.clone();
    m.mem_mut().write_bytes(p, &bytes);
}

fn set_return_value(m: &mut Machine) {
    let (this, _sel, p): (Id, Sel, GuestPtr) = m.args();
    let n = inv(m, this).ret.len() as u32;
    let bytes = m.mem().bytes(p, n).to_vec();
    inv(m, this).ret = bytes;
}

fn invocation_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((sig_id, retained, words)) = m.objc.host::<InvocationData>(this).map(|d| (d.sig, d.retained, (0..d.args.len()).map(|i| word_of(d, i)).collect::<Vec<u32>>())) {
        if retained {
            let types = sig(m, sig_id).types;
            for (i, w) in words.iter().enumerate() {
                if i == 0 || (i >= 2 && types.get(i + 1).is_some_and(|t| kind(t) == b'@')) {
                    objc::release(m, *w);
                }
            }
        }
        objc::release(m, sig_id);
    }
    free_object(m, this);
}

pub fn instance_signature(m: &mut Machine) {
    let (cls, _sel, s): (Class, Sel, Sel) = m.args();
    let r = signature_for(m, cls, s).unwrap_or(NIL);
    m.ret_u32(r);
}

pub fn object_signature(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Sel) = m.args();
    let cls = isa(m, this);
    let r = signature_for(m, cls, s).unwrap_or(NIL);
    m.ret_u32(r);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSMethodSignature",
        superclass: Some("NSObject"),
        class_methods: &[("signatureWithObjCTypes:", signature_with_types)],
        instance_methods: &[
            ("numberOfArguments", number_of_arguments),
            ("getArgumentTypeAtIndex:", argument_type),
            ("methodReturnType", return_type),
            ("methodReturnLength", return_length),
            ("frameLength", frame_length),
            ("isOneway", is_oneway),
            ("isEqual:", sig_is_equal),
            ("dealloc", sig_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSInvocation",
        superclass: Some("NSObject"),
        class_methods: &[("invocationWithMethodSignature:", invocation_with_signature)],
        instance_methods: &[
            ("methodSignature", method_signature),
            ("target", target),
            ("setTarget:", set_target),
            ("selector", selector),
            ("setSelector:", set_selector),
            ("setArgument:atIndex:", set_argument),
            ("getArgument:atIndex:", get_argument),
            ("retainArguments", retain_arguments),
            ("argumentsRetained", arguments_retained),
            ("invoke", invoke),
            ("invokeWithTarget:", invoke_with_target),
            ("getReturnValue:", get_return_value),
            ("setReturnValue:", set_return_value),
            ("dealloc", invocation_dealloc),
        ],
    },
];

use crate::objc::{self, alloc_object, autorelease, free_object, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DataData {
    pub ptr: GuestPtr,
    pub len: u32,
    pub cap: u32,
    pub owned: bool,
}

pub fn bytes_of(m: &mut Machine, d: Id) -> Vec<u8> {
    if d == NIL {
        return Vec::new();
    }
    if let Some(x) = m.objc.host::<DataData>(d) {
        let (p, l) = (x.ptr, x.len);
        return m.mem().bytes(p, l).to_vec();
    }
    let p = objc::msg(m, d, "bytes", &[]);
    let l = objc::msg(m, d, "length", &[]);
    m.mem().bytes(p, l).to_vec()
}

pub fn ptr_len(m: &Machine, d: Id) -> (GuestPtr, u32) {
    m.objc
        .host::<DataData>(d)
        .map(|x| (x.ptr, x.len))
        .unwrap_or((0, 0))
}

fn store(m: &mut Machine, o: Id, bytes: &[u8]) {
    let cap = (bytes.len() as u32).max(16);
    let p = m.heap.alloc(cap);
    m.mem_mut().write_bytes(p, bytes);
    release_buffer(m, o);
    m.objc.set_host(
        o,
        DataData {
            ptr: p,
            len: bytes.len() as u32,
            cap,
            owned: true,
        },
    );
}

fn release_buffer(m: &mut Machine, o: Id) {
    if let Some(x) = m.objc.host::<DataData>(o) {
        if x.owned && x.ptr != 0 {
            let p = x.ptr;
            m.heap.free(p);
        }
    }
}

pub fn new_data_of_class(m: &mut Machine, cls: Class, bytes: &[u8]) -> Id {
    let o = alloc_object(m, cls);
    store(m, o, bytes);
    o
}

pub fn new_data(m: &mut Machine, bytes: &[u8]) -> Id {
    let cls = objc::class_named(m, "NSData");
    new_data_of_class(m, cls, bytes)
}

pub fn new_data_autoreleased(m: &mut Machine, bytes: &[u8]) -> Id {
    let o = new_data(m, bytes);
    autorelease(m, o)
}

fn class_for(m: &Machine, recv: Id) -> Class {
    if m.objc.is_class(recv) {
        recv
    } else {
        isa(m, recv)
    }
}

fn make(m: &mut Machine, recv: Id, bytes: &[u8]) -> Id {
    let cls = class_for(m, recv);
    let o = new_data_of_class(m, cls, bytes);
    autorelease(m, o)
}

fn read_file(m: &mut Machine, path: Id) -> Option<Vec<u8>> {
    let p = super::string::to_rust(m, path);
    let hp = m.fs.resolve(&p)?;
    if hp.host.is_dir() {
        return None;
    }
    std::fs::read(hp.host).ok()
}

fn alloc(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let o = alloc_object(m, cls);
    store(m, o, &[]);
    m.ret_u32(o);
}

fn data(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = make(m, cls, &[]);
    m.ret_u32(r);
}

fn data_with_bytes_length(m: &mut Machine) {
    let (cls, _sel, p, len): (Class, Sel, GuestPtr, u32) = m.args();
    let b = m.mem().bytes(p, len).to_vec();
    let r = make(m, cls, &b);
    m.ret_u32(r);
}

fn data_with_bytes_no_copy(m: &mut Machine) {
    let (cls, _sel, p, len): (Class, Sel, GuestPtr, u32) = m.args();
    let c = class_for(m, cls);
    let o = alloc_object(m, c);
    m.objc.set_host(o, DataData { ptr: p, len, cap: len, owned: true });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn data_with_bytes_no_copy_free(m: &mut Machine) {
    let (cls, _sel, p, len, free): (Class, Sel, GuestPtr, u32, bool) = m.args();
    let c = class_for(m, cls);
    let o = alloc_object(m, c);
    m.objc.set_host(o, DataData { ptr: p, len, cap: len, owned: free });
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn data_with_data(m: &mut Machine) {
    let (cls, _sel, other): (Class, Sel, Id) = m.args();
    let b = bytes_of(m, other);
    let r = make(m, cls, &b);
    m.ret_u32(r);
}

fn data_with_contents_of_file(m: &mut Machine) {
    let (cls, _sel, path): (Class, Sel, Id) = m.args();
    let r = match read_file(m, path) {
        Some(b) => make(m, cls, &b),
        None => 0,
    };
    m.ret_u32(r);
}

fn data_with_contents_of_file_options(m: &mut Machine) {
    let (cls, _sel, path, _opts, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    let r = match read_file(m, path) {
        Some(b) => make(m, cls, &b),
        None => {
            if err != 0 {
                let e = super::error::new_error(m, "NSCocoaErrorDomain", 260, "The file couldn't be opened because there is no such file.");
                m.mem_mut().write_u32(err, e);
            }
            0
        }
    };
    m.ret_u32(r);
}

fn data_with_length(m: &mut Machine) {
    let (cls, _sel, len): (Class, Sel, u32) = m.args();
    let r = make(m, cls, &vec![0u8; len as usize]);
    m.ret_u32(r);
}

fn data_with_capacity(m: &mut Machine) {
    let (cls, _sel, _cap): (Class, Sel, u32) = m.args();
    let r = make(m, cls, &[]);
    m.ret_u32(r);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    store(m, this, &[]);
    m.ret_u32(this);
}

fn init_with_bytes_length(m: &mut Machine) {
    let (this, _sel, p, len): (Id, Sel, GuestPtr, u32) = m.args();
    let b = m.mem().bytes(p, len).to_vec();
    store(m, this, &b);
    m.ret_u32(this);
}

fn init_with_bytes_no_copy(m: &mut Machine) {
    let (this, _sel, p, len, free): (Id, Sel, GuestPtr, u32, bool) = m.args();
    release_buffer(m, this);
    m.objc.set_host(this, DataData { ptr: p, len, cap: len, owned: free });
    m.ret_u32(this);
}

fn init_with_data(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let b = bytes_of(m, other);
    store(m, this, &b);
    m.ret_u32(this);
}

fn init_with_contents_of_file(m: &mut Machine) {
    let (this, _sel, path): (Id, Sel, Id) = m.args();
    match read_file(m, path) {
        Some(b) => {
            store(m, this, &b);
            m.ret_u32(this);
        }
        None => {
            release_buffer(m, this);
            m.objc.host_data.remove(&this);
            free_object(m, this);
            m.ret_u32(0);
        }
    }
}

fn init_with_length(m: &mut Machine) {
    let (this, _sel, len): (Id, Sel, u32) = m.args();
    store(m, this, &vec![0u8; len as usize]);
    m.ret_u32(this);
}

fn init_with_capacity(m: &mut Machine) {
    let (this, _sel, cap): (Id, Sel, u32) = m.args();
    store(m, this, &[]);
    if cap > 0 {
        ensure_cap(m, this, cap);
    }
    m.ret_u32(this);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    release_buffer(m, this);
    free_object(m, this);
}

fn bytes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (p, _) = ptr_len(m, this);
    m.ret_u32(p);
}

fn length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (_, l) = ptr_len(m, this);
    m.ret_u32(l);
}

fn get_bytes_all(m: &mut Machine) {
    let (this, _sel, buf): (Id, Sel, GuestPtr) = m.args();
    let (p, l) = ptr_len(m, this);
    m.mem_mut().copy_within(p, buf, l);
}

fn get_bytes_length(m: &mut Machine) {
    let (this, _sel, buf, len): (Id, Sel, GuestPtr, u32) = m.args();
    let (p, l) = ptr_len(m, this);
    m.mem_mut().copy_within(p, buf, len.min(l));
}

fn get_bytes_range(m: &mut Machine) {
    let (this, _sel, buf, loc, len): (Id, Sel, GuestPtr, u32, u32) = m.args();
    let (p, l) = ptr_len(m, this);
    if loc + len > l {
        objc::raise_exception(m, "NSRangeException", "-[NSData getBytes:range:]: range out of bounds");
    }
    m.mem_mut().copy_within(p + loc, buf, len);
}

fn subdata_with_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let (p, l) = ptr_len(m, this);
    if loc + len > l {
        objc::raise_exception(m, "NSRangeException", "-[NSData subdataWithRange:]: range out of bounds");
    }
    let b = m.mem().bytes(p + loc, len).to_vec();
    let r = new_data_autoreleased(m, &b);
    m.ret_u32(r);
}

fn is_equal(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    if other == NIL || !objc::is_kind_of(m, other, "NSData") {
        m.ret_bool(false);
        return;
    }
    let a = bytes_of(m, this);
    let b = bytes_of(m, other);
    m.ret_bool(a == b);
}

fn hash(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = bytes_of(m, this);
    let mut h: u32 = b.len() as u32;
    for x in b.iter().take(80) {
        h = h.wrapping_mul(31).wrapping_add(*x as u32);
    }
    m.ret_u32(h);
}

fn write_to_file(m: &mut Machine) {
    let (this, _sel, path, _atomic): (Id, Sel, Id, bool) = m.args();
    let b = bytes_of(m, this);
    let p = super::string::to_rust(m, path);
    let ok = match m.fs.resolve(&p) {
        Some(hp) if hp.writable => std::fs::write(hp.host, b).is_ok(),
        _ => false,
    };
    m.ret_bool(ok);
}

fn write_to_file_options(m: &mut Machine) {
    let (this, _sel, path, _opts, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let b = bytes_of(m, this);
    let p = super::string::to_rust(m, path);
    let ok = match m.fs.resolve(&p) {
        Some(hp) if hp.writable => std::fs::write(hp.host, b).is_ok(),
        _ => false,
    };
    if !ok && err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 513, "You don't have permission to save the file.");
        m.mem_mut().write_u32(err, e);
    }
    m.ret_bool(ok);
}

fn description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let b = bytes_of(m, this);
    let mut s = String::from("<");
    for (i, x) in b.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            s.push(' ');
        }
        s.push_str(&format!("{x:02x}"));
    }
    s.push('>');
    let r = super::string::new_autoreleased(m, &s);
    m.ret_u32(r);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let mutable = objc::class_named(m, "NSMutableData");
    if m.objc.is_subclass(isa(m, this), mutable) {
        let b = bytes_of(m, this);
        let r = new_data(m, &b);
        m.ret_u32(r);
    } else {
        let r = objc::retain(m, this);
        m.ret_u32(r);
    }
}

fn mutable_copy_with_zone(m: &mut Machine) {
    let (this, _sel, _z): (Id, Sel, u32) = m.args();
    let b = bytes_of(m, this);
    let cls = objc::class_named(m, "NSMutableData");
    let r = new_data_of_class(m, cls, &b);
    m.ret_u32(r);
}

fn ensure_cap(m: &mut Machine, this: Id, needed: u32) {
    let (p, l, cap, owned) = match m.objc.host::<DataData>(this) {
        Some(x) => (x.ptr, x.len, x.cap, x.owned),
        None => (0, 0, 0, true),
    };
    if needed <= cap && owned {
        return;
    }
    let ncap = needed.max(cap * 2).max(16);
    let np = m.heap.alloc(ncap);
    if l > 0 {
        m.mem_mut().copy_within(p, np, l);
    }
    if owned && p != 0 {
        m.heap.free(p);
    }
    m.objc.set_host(this, DataData { ptr: np, len: l, cap: ncap, owned: true });
}

fn mutable_bytes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let (p, _) = ptr_len(m, this);
    m.ret_u32(p);
}

fn append_bytes(m: &mut Machine) {
    let (this, _sel, src, len): (Id, Sel, GuestPtr, u32) = m.args();
    let (_, l) = ptr_len(m, this);
    ensure_cap(m, this, l + len);
    let (p, _) = ptr_len(m, this);
    m.mem_mut().copy_within(src, p + l, len);
    if let Some(x) = m.objc.host_mut::<DataData>(this) {
        x.len = l + len;
    }
}

fn append_data(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let b = bytes_of(m, other);
    let (_, l) = ptr_len(m, this);
    ensure_cap(m, this, l + b.len() as u32);
    let (p, _) = ptr_len(m, this);
    m.mem_mut().write_bytes(p + l, &b);
    if let Some(x) = m.objc.host_mut::<DataData>(this) {
        x.len = l + b.len() as u32;
    }
}

fn set_length(m: &mut Machine) {
    let (this, _sel, len): (Id, Sel, u32) = m.args();
    let (_, l) = ptr_len(m, this);
    ensure_cap(m, this, len);
    let (p, _) = ptr_len(m, this);
    if len > l {
        m.mem_mut().fill(p + l, 0, len - l);
    }
    if let Some(x) = m.objc.host_mut::<DataData>(this) {
        x.len = len;
    }
}

fn increase_length(m: &mut Machine) {
    let (this, _sel, extra): (Id, Sel, u32) = m.args();
    let (_, l) = ptr_len(m, this);
    ensure_cap(m, this, l + extra);
    let (p, _) = ptr_len(m, this);
    m.mem_mut().fill(p + l, 0, extra);
    if let Some(x) = m.objc.host_mut::<DataData>(this) {
        x.len = l + extra;
    }
}

fn set_data(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let b = bytes_of(m, other);
    store(m, this, &b);
}

fn replace_bytes_in_range(m: &mut Machine) {
    let (this, _sel, loc, len, src): (Id, Sel, u32, u32, GuestPtr) = m.args();
    let (_, l) = ptr_len(m, this);
    if loc + len > l {
        ensure_cap(m, this, loc + len);
        if let Some(x) = m.objc.host_mut::<DataData>(this) {
            x.len = loc + len;
        }
    }
    let (p, _) = ptr_len(m, this);
    m.mem_mut().copy_within(src, p + loc, len);
}

fn replace_bytes_with_length(m: &mut Machine) {
    let (this, _sel, loc, len, src, n): (Id, Sel, u32, u32, GuestPtr, u32) = m.args();
    let mut b = bytes_of(m, this);
    if loc as usize > b.len() || (loc + len) as usize > b.len() {
        let total = b.len();
        objc::raise_exception(m, "NSRangeException", &format!("-[NSMutableData replaceBytesInRange:withBytes:length:]: range {{{loc}, {len}}} exceeds data length {total}"));
    }
    let new: Vec<u8> = if src == 0 { vec![0; n as usize] } else { m.mem().bytes(src, n).to_vec() };
    b.splice(loc as usize..(loc + len) as usize, new);
    store(m, this, &b);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSData",
        superclass: Some("NSObject"),
        class_methods: &[
            ("alloc", alloc),
            ("allocWithZone:", alloc),
            ("data", data),
            ("dataWithBytes:length:", data_with_bytes_length),
            ("dataWithBytesNoCopy:length:", data_with_bytes_no_copy),
            ("dataWithBytesNoCopy:length:freeWhenDone:", data_with_bytes_no_copy_free),
            ("dataWithData:", data_with_data),
            ("dataWithContentsOfFile:", data_with_contents_of_file),
            ("dataWithContentsOfFile:options:error:", data_with_contents_of_file_options),
        ],
        instance_methods: &[
            ("initWithCoder:", super::coder::data_init_with_coder),
            ("init", init),
            ("initWithBytes:length:", init_with_bytes_length),
            ("initWithBytesNoCopy:length:freeWhenDone:", init_with_bytes_no_copy),
            ("initWithData:", init_with_data),
            ("initWithContentsOfFile:", init_with_contents_of_file),
            ("dealloc", dealloc),
            ("bytes", bytes),
            ("length", length),
            ("getBytes:", get_bytes_all),
            ("getBytes:length:", get_bytes_length),
            ("getBytes:range:", get_bytes_range),
            ("subdataWithRange:", subdata_with_range),
            ("isEqual:", is_equal),
            ("isEqualToData:", is_equal),
            ("hash", hash),
            ("writeToFile:atomically:", write_to_file),
            ("writeToFile:options:error:", write_to_file_options),
            ("description", description),
            ("copyWithZone:", copy_with_zone),
            ("mutableCopyWithZone:", mutable_copy_with_zone),
        ],
    },
    ClassTemplate {
        name: "NSMutableData",
        superclass: Some("NSData"),
        class_methods: &[
            ("dataWithLength:", data_with_length),
            ("dataWithCapacity:", data_with_capacity),
        ],
        instance_methods: &[
            ("initWithLength:", init_with_length),
            ("initWithCapacity:", init_with_capacity),
            ("mutableBytes", mutable_bytes),
            ("appendBytes:length:", append_bytes),
            ("appendData:", append_data),
            ("setLength:", set_length),
            ("increaseLengthBy:", increase_length),
            ("setData:", set_data),
            ("replaceBytesInRange:withBytes:", replace_bytes_in_range),
            ("replaceBytesInRange:withBytes:length:", replace_bytes_with_length),
        ],
    },
];

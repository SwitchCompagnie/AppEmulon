use crate::objc::{self, alloc_object, autorelease, free_object, isa, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::string::new_autoreleased;
use super::string::to_rust;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use super::util::B64;
use super::util::data_write_url;
use super::util::file_path;
use super::util::set_error;
use super::util::url_path_on_disk;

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
    if let Some(block) = m.fw.foundation.data_deallocators.remove(&o) {
        let (p, l) = ptr_len(m, o);
        super::array::call_block(m, block, &[p, l]);
        crate::libc::blocks::release_block(m, block);
        return;
    }
    if let Some(x) = m.objc.host::<DataData>(o) {
        if x.owned && x.ptr != 0 {
            let p = x.ptr;
            m.heap.free(p);
        }
    }
}

fn init_with_bytes_no_copy_deallocator(m: &mut Machine) {
    let (this, _sel, p, len, block): (Id, Sel, GuestPtr, u32, GuestPtr) = m.args();
    release_buffer(m, this);
    m.objc.set_host(this, DataData { ptr: p, len, cap: len, owned: false });
    if block != 0 {
        let b = crate::libc::blocks::copy_block(m, block);
        m.fw.foundation.data_deallocators.insert(this, b);
    }
    m.ret_u32(this);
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

fn init_with_bytes_no_copy_owned(m: &mut Machine) {
    let (this, _sel, p, len): (Id, Sel, GuestPtr, u32) = m.args();
    release_buffer(m, this);
    m.objc.set_host(this, DataData { ptr: p, len, cap: len, owned: true });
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

pub fn find_bytes(hay: &[u8], needle: &[u8], backwards: bool, anchored: bool) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let at = |i: usize| hay[i..i + needle.len()] == *needle;
    match (backwards, anchored) {
        (false, true) => at(0).then_some(0),
        (true, true) => at(last).then_some(last),
        (false, false) => (0..=last).find(|&i| at(i)),
        (true, false) => (0..=last).rev().find(|&i| at(i)),
    }
}

fn range_of_data(m: &mut Machine) {
    let (dest, (this, _sel, other, opts, loc, len)): (GuestPtr, (Id, Sel, Id, u32, u32, u32)) = m.args_stret();
    if other == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSData rangeOfData:options:range:]: nil data argument");
    }
    let (p, l) = ptr_len(m, this);
    if loc.checked_add(len).is_none_or(|e| e > l) {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSData rangeOfData:options:range:]: range {{{loc}, {len}}} exceeds data length {l}"));
    }
    let hay = m.mem().bytes(p + loc, len).to_vec();
    let needle = bytes_of(m, other);
    let (rl, rn) = match find_bytes(&hay, &needle, opts & 1 != 0, opts & 2 != 0) {
        Some(i) => (loc + i as u32, needle.len() as u32),
        None => (0x7fff_ffff, 0),
    };
    m.mem_mut().write_u32(dest, rl);
    m.mem_mut().write_u32(dest + 4, rn);
}

fn enumerate_byte_ranges(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let (p, l) = ptr_len(m, this);
    let (p, l) = if m.objc.host::<DataData>(this).is_some() {
        (p, l)
    } else {
        (msg(m, this, "bytes", &[]), msg(m, this, "length", &[]))
    };
    if l == 0 {
        return;
    }
    let stop = m.heap.alloc(4);
    m.mem_mut().write_u32(stop, 0);
    let invoke = m.mem().read_u32(block + 12);
    m.call_guest(invoke, &[block, p, 0, l, stop]);
    m.heap.free(stop);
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
    if !owned {
        if let Some(block) = m.fw.foundation.data_deallocators.remove(&this) {
            super::array::call_block(m, block, &[p, l]);
            crate::libc::blocks::release_block(m, block);
        }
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

fn reset_bytes_in_range(m: &mut Machine) {
    let (this, _sel, loc, len): (Id, Sel, u32, u32) = m.args();
    let (_, l) = ptr_len(m, this);
    if loc > l {
        objc::raise_exception(m, "NSRangeException", &format!("-[NSMutableData resetBytesInRange:]: range {{{loc}, {len}}} exceeds data length {l}"));
    }
    if loc + len > l {
        ensure_cap(m, this, loc + len);
        if let Some(x) = m.objc.host_mut::<DataData>(this) {
            x.len = loc + len;
        }
    }
    let (p, _) = ptr_len(m, this);
    m.mem_mut().fill(p + loc, 0, len);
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
            ("initWithBytesNoCopy:length:", init_with_bytes_no_copy_owned),
            ("initWithBytesNoCopy:length:deallocator:", init_with_bytes_no_copy_deallocator),
            ("initWithData:", init_with_data),
            ("initWithContentsOfFile:", init_with_contents_of_file),
            ("dealloc", dealloc),
            ("bytes", bytes),
            ("length", length),
            ("getBytes:", get_bytes_all),
            ("getBytes:length:", get_bytes_length),
            ("getBytes:range:", get_bytes_range),
            ("subdataWithRange:", subdata_with_range),
            ("rangeOfData:options:range:", range_of_data),
            ("enumerateByteRangesUsingBlock:", enumerate_byte_ranges),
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
            ("resetBytesInRange:", reset_bytes_in_range),
            ("replaceBytesInRange:withBytes:length:", replace_bytes_with_length),
        ],
    },
];

fn read_url_bytes(m: &mut Machine, url: Id) -> Option<Vec<u8>> {
    if url == NIL {
        return None;
    }
    let s = super::url::url_string(m, url);
    if !s.starts_with("file:") {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    let path = to_rust(m, p);
    let hp = m.fs.resolve(&path)?;
    if hp.host.is_dir() {
        return None;
    }
    std::fs::read(hp.host).ok()
}

fn data_with_contents_of_url(m: &mut Machine) {
    let (cls, _sel, url): (Class, Sel, Id) = m.args();
    let remote = match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(r) => Some(r.ok()),
        crate::net::urlconn::Contents::NotRemote => None,
    };
    let bytes = match remote {
        Some(b) => b,
        None => read_url_bytes(m, url),
    };
    let r = match bytes {
        Some(b) => {
            let o = super::data::new_data_of_class(m, cls, &b);
            autorelease(m, o)
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn data_init_with_contents_of_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let remote = match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(r) => Some(r.ok()),
        crate::net::urlconn::Contents::NotRemote => None,
    };
    let bytes = match remote {
        Some(b) => b,
        None => read_url_bytes(m, url),
    };
    match bytes {
        Some(b) => {
            let cls = objc::isa(m, this);
            objc::free_object(m, this);
            let o = super::data::new_data_of_class(m, cls, &b);
            m.ret_u32(o);
        }
        None => {
            objc::release(m, this);
            m.ret_u32(NIL);
        }
    }
}

fn data_init_with_url_options(m: &mut Machine) {
    let (this, _sel, url, _opts, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let loaded = match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(Ok(b)) => Ok(b),
        crate::net::urlconn::Contents::Done(Err(f)) => Err(Some(f)),
        crate::net::urlconn::Contents::NotRemote => url_path_on_disk(m, url).and_then(|p| std::fs::read(p).ok()).ok_or(None),
    };
    match loaded {
        Ok(b) => {
            let cls = objc::isa(m, this);
            objc::free_object(m, this);
            let o = super::data::new_data_of_class(m, cls, &b);
            m.ret_u32(o);
        }
        Err(failure) => {
            if err != 0 {
                let e = match failure {
                    Some(f) => crate::net::urlconn::error_object(m, &f),
                    None => super::error::new_error(m, "NSCocoaErrorDomain", 260, "The file couldn\u{2019}t be opened because there is no such file."),
                };
                m.mem_mut().write_u32(err, e);
            }
            objc::release(m, this);
            m.ret_u32(NIL);
        }
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSData",
        class_methods: &[("dataWithContentsOfURL:", data_with_contents_of_url)],
        instance_methods: &[("initWithContentsOfURL:", data_init_with_contents_of_url), ("initWithContentsOfURL:options:error:", data_init_with_url_options)],
    },
    CategoryTemplate {
        class: "NSData",
        class_methods: &[],
        instance_methods: &[
            ("writeToURL:atomically:", data_write_url),
            ("writeToURL:options:error:", data_write_url_options),
            ("base64EncodedStringWithOptions:", data_b64_string),
            ("base64EncodedDataWithOptions:", data_b64_data),
            ("base64Encoding", data_b64_encoding),
            ("initWithBase64EncodedString:options:", data_init_b64_string),
            ("initWithBase64EncodedData:options:", data_init_b64_data),
            ("initWithBase64Encoding:", data_init_b64_encoding),
        ],
    },
    CategoryTemplate { class: "NSData", class_methods: &[], instance_methods: &[("initWithContentsOfFile:options:error:", data_init_contents_options)] },
    CategoryTemplate { class: "NSData", class_methods: &[("dataWithContentsOfURL:options:error:", data_with_url_options)], instance_methods: &[] },
];

fn data_write_url_options(m: &mut Machine) {
    let (this, _sel, url, opts, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let p = file_path(m, url, "writeToURL:options:error:");
    let r = msg(m, this, "writeToFile:options:error:", &[p, opts, err]);
    m.ret_bool(r & 0xff != 0);
}

fn b64_encode(data: &[u8], opts: u32) -> String {
    let mut raw = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        raw.push(B64[(n >> 18) as usize & 63] as char);
        raw.push(B64[(n >> 12) as usize & 63] as char);
        raw.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        raw.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    let line = if opts & 1 != 0 { 64 } else if opts & 2 != 0 { 76 } else { 0 };
    if line == 0 {
        return raw;
    }
    let sep = match (opts & 16 != 0, opts & 32 != 0) {
        (true, false) => "\r",
        (false, true) => "\n",
        _ => "\r\n",
    };
    let parts: Vec<&str> = raw.as_bytes().chunks(line).map(|c| std::str::from_utf8(c).unwrap_or("")).collect();
    parts.join(sep)
}

fn b64_decode(text: &[u8], ignore_unknown: bool) -> Option<Vec<u8>> {
    let mut vals = Vec::new();
    let mut pad = 0;
    for &c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            b'\r' | b'\n' if ignore_unknown => continue,
            _ if ignore_unknown => continue,
            _ => return None,
        };
        if pad > 0 {
            return None;
        }
        vals.push(v as u32);
    }
    if (vals.len() + pad) % 4 != 0 || pad > 2 {
        return None;
    }
    let mut out = Vec::new();
    for c in vals.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |acc, (i, v)| acc | v << (18 - 6 * i as u32));
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

fn data_b64_string(m: &mut Machine) {
    let (this, _sel, opts): (Id, Sel, u32) = m.args();
    let bytes = super::data::bytes_of(m, this);
    let r = new_autoreleased(m, &b64_encode(&bytes, opts));
    m.ret_u32(r);
}

fn data_b64_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let bytes = super::data::bytes_of(m, this);
    let r = new_autoreleased(m, &b64_encode(&bytes, 0));
    m.ret_u32(r);
}

fn data_b64_data(m: &mut Machine) {
    let (this, _sel, opts): (Id, Sel, u32) = m.args();
    let bytes = super::data::bytes_of(m, this);
    let r = super::data::new_data_autoreleased(m, b64_encode(&bytes, opts).as_bytes());
    m.ret_u32(r);
}

fn init_data_with(m: &mut Machine, this: Id, decoded: Option<Vec<u8>>) -> Id {
    match decoded {
        Some(b) => {
            let tmp = super::data::new_data_autoreleased(m, &b);
            msg(m, this, "initWithData:", &[tmp])
        }
        None => {
            objc::release(m, this);
            NIL
        }
    }
}

fn data_init_b64_string(m: &mut Machine) {
    let (this, _sel, s, opts): (Id, Sel, Id, u32) = m.args();
    let text = if s == NIL { String::new() } else { to_rust(m, s) };
    let d = b64_decode(text.as_bytes(), opts & 1 != 0);
    let r = init_data_with(m, this, d);
    m.ret_u32(r);
}

fn data_init_b64_encoding(m: &mut Machine) {
    let (this, _sel, s): (Id, Sel, Id) = m.args();
    let text = if s == NIL { String::new() } else { to_rust(m, s) };
    let d = b64_decode(text.as_bytes(), true);
    let r = init_data_with(m, this, d);
    m.ret_u32(r);
}

fn data_init_b64_data(m: &mut Machine) {
    let (this, _sel, data, opts): (Id, Sel, Id, u32) = m.args();
    let bytes = super::data::bytes_of(m, data);
    let d = b64_decode(&bytes, opts & 1 != 0);
    let r = init_data_with(m, this, d);
    m.ret_u32(r);
}

fn data_init_contents_options(m: &mut Machine) {
    let (this, _sel, path, _opts, err): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let r = msg(m, this, "initWithContentsOfFile:", &[path]);
    if r == NIL {
        set_error(m, err, 260, "The file couldn't be opened because there is no such file.");
    }
    m.ret_u32(r);
}

fn data_with_url_options(m: &mut Machine) {
    let (_cls, _sel, url, _opts, err): (Class, Sel, Id, u32, GuestPtr) = m.args();
    match crate::net::urlconn::contents_of_url(m, url) {
        crate::net::urlconn::Contents::Blocked => return,
        crate::net::urlconn::Contents::Done(Ok(b)) => {
            let r = super::data::new_data_autoreleased(m, &b);
            m.ret_u32(r);
            return;
        }
        crate::net::urlconn::Contents::Done(Err(f)) => {
            if err != 0 {
                let e = crate::net::urlconn::error_object(m, &f);
                m.mem_mut().write_u32(err, e);
            }
            m.ret_u32(NIL);
            return;
        }
        crate::net::urlconn::Contents::NotRemote => {}
    }
    let bytes = url_path_on_disk(m, url).and_then(|p| std::fs::read(p).ok());
    match bytes {
        Some(b) => {
            let r = super::data::new_data_autoreleased(m, &b);
            m.ret_u32(r);
        }
        None => {
            if err != 0 {
                let is_file = url != NIL && msg(m, url, "isFileURL", &[]) & 0xff != 0;
                let e = if is_file {
                    super::error::new_error(m, "NSCocoaErrorDomain", 260, "The file couldn\u{2019}t be opened because there is no such file.")
                } else {
                    super::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.")
                };
                m.mem_mut().write_u32(err, e);
            }
            m.ret_u32(NIL);
        }
    }
}

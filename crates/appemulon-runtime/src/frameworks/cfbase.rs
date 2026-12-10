use crate::foundation::number::NumberData;
use crate::foundation::string::get_or_constant;
use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::msg;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use crate::objc::msg_class;
use super::cfnumber::cell;
use crate::foundation::number::number_of;
use super::cfstring::null_allocator_value;

pub(crate) fn string_cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn show(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    let text = if o == NIL {
        "(null)".to_string()
    } else {
        let d = msg(m, o, "description", &[]);
        to_rust(m, d)
    };
    crate::libc::write_stderr(format!("{text}\n").as_bytes());
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFShow", show),
    ("_CFMakeCollectable", make_collectable),
    ("_CFEqual", cf_equal),
    ("_CFHash", cf_hash),
    ("_CFGetTypeID", get_type_id),
    ("_CGColorGetTypeID", cgcolor_type_id),
    ("_CGImageGetTypeID", cgimage_type_id),
    ("_CFBooleanGetTypeID", boolean_type_id),
    ("_CFDateFormatterGetTypeID", date_formatter_type_id),
    ("_CFDataGetTypeID", data_type_id),
    ("_CFNumberGetTypeID", number_type_id),
    ("_CFStringGetTypeID", string_type_id),
    ("_CFCopyDescription", copy_description),
    ("_CFDateGetTypeID", date_type_id),
    ("_CFErrorGetTypeID", error_type_id),
];

fn make_collectable(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    m.ret_u32(o);
}

fn k_null(m: &mut Machine) -> GuestPtr {
    let n = msg_class(m, "NSNull", "null", &[]);
    cell(m, "kCFNull", n)
}

fn k_cf_version(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    let v = crate::uikit::device::os_release(m).cf_number;
    m.mem_mut().write_f64(p, v);
    p
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFNull", k_null),
    ("_kCFCoreFoundationVersionNumber", k_cf_version),
    ("_kCFAllocatorNull", k_allocator_null),
];

const T_NULL: u32 = 16;

const T_SET: u32 = 17;

const T_DICTIONARY: u32 = 18;

const T_ARRAY: u32 = 19;

const T_DATA: u32 = 20;

const T_BOOLEAN: u32 = 21;

const T_NUMBER: u32 = 22;

const T_STRING: u32 = 7;

const T_URL: u32 = 29;

const T_UUID: u32 = 31;

const T_ERROR: u32 = 34;

const T_DATE: u32 = 42;

const T_TIMER: u32 = 47;

const T_HTTP_MESSAGE: u32 = 266;

const T_DATE_FORMATTER: u32 = 56;

const T_CGCOLOR: u32 = 270;

const T_CGIMAGE: u32 = 271;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) null_allocator: GuestPtr,
    pub(crate) constant_uuids: std::collections::HashMap<[u8; 16], Id>,
}

fn type_id_of(m: &mut Machine, o: Id) -> u32 {
    if o == NIL {
        m.crash("CFGetTypeID called with NULL");
    }
    if objc::is_kind_of(m, o, "NSNumber") {
        return match number_of(m, o) {
            Some(NumberData::Bool(_)) => T_BOOLEAN,
            _ => T_NUMBER,
        };
    }
    let table: &[(&str, u32)] = &[
        ("NSString", T_STRING),
        ("NSArray", T_ARRAY),
        ("NSDictionary", T_DICTIONARY),
        ("NSData", T_DATA),
        ("NSDate", T_DATE),
        ("NSURL", T_URL),
        ("NSNull", T_NULL),
        ("NSSet", T_SET),
        ("__CFCustomSet", T_SET),
        ("__NSCFUUID", T_UUID),
        ("NSError", T_ERROR),
        ("NSTimer", T_TIMER),
        ("__CFHTTPMessage", T_HTTP_MESSAGE),
        ("NSDateFormatter", T_DATE_FORMATTER),
        ("UIColor", T_CGCOLOR),
        ("CGImage", T_CGIMAGE),
    ];
    for (cls, id) in table {
        if objc::is_kind_of(m, o, cls) {
            return *id;
        }
    }
    let isa = objc::isa(m, o);
    let name = m.objc.class_name(isa).to_string();
    m.crash(&format!("CFGetTypeID on an instance of {name} is not implemented"))
}

fn get_type_id(m: &mut Machine) {
    let (o,): (Id,) = m.args();
    let r = type_id_of(m, o);
    m.ret_u32(r);
}

fn cgcolor_type_id(m: &mut Machine) {
    m.ret_u32(T_CGCOLOR);
}

fn cgimage_type_id(m: &mut Machine) {
    m.ret_u32(T_CGIMAGE);
}

fn boolean_type_id(m: &mut Machine) {
    m.ret_u32(T_BOOLEAN);
}

fn date_formatter_type_id(m: &mut Machine) {
    m.ret_u32(T_DATE_FORMATTER);
}

fn date_type_id(m: &mut Machine) {
    m.ret_u32(T_DATE);
}

fn data_type_id(m: &mut Machine) {
    m.ret_u32(T_DATA);
}

fn number_type_id(m: &mut Machine) {
    m.ret_u32(T_NUMBER);
}

fn string_type_id(m: &mut Machine) {
    m.ret_u32(T_STRING);
}

fn error_type_id(m: &mut Machine) {
    m.ret_u32(T_ERROR);
}

fn copy_description(m: &mut Machine) {
    let (cf,): (Id,) = m.args();
    if cf == NIL {
        m.crash("CFCopyDescription called with NULL");
    }
    let d = msg(m, cf, "description", &[]);
    let r = msg(m, d, "copy", &[]);
    m.ret_u32(r);
}

fn k_allocator_null(m: &mut Machine) -> GuestPtr {
    let v = null_allocator_value(m);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, v);
    c
}

pub(crate) fn zero_block(m: &mut Machine, size: u32) -> GuestPtr {
    let p = m.alloc_static(size);
    m.mem_mut().fill(p, 0, size);
    p
}

pub(crate) fn int_cell(m: &mut Machine, v: i32) -> GuestPtr {
    let p = m.alloc_static(4);
    m.mem_mut().write_u32(p, v as u32);
    p
}

fn cf_equal(m: &mut Machine) {
    let (a, b): (Id, Id) = m.args();
    if a == NIL || b == NIL {
        m.crash("CFEqual called with a NULL argument");
    }
    let r = a == b || msg(m, a, "isEqual:", &[b]) & 0xff != 0;
    m.ret_bool(r);
}

fn cf_hash(m: &mut Machine) {
    let (a,): (Id,) = m.args();
    if a == NIL {
        m.crash("CFHash called with NULL");
    }
    let r = msg(m, a, "hash", &[]);
    m.ret_u32(r);
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn data_word(b: &mut Bench, sym: &str) -> u32 {
        let p = crate::dyld::resolve_symbol(&mut b.m, sym).unwrap_or_else(|e| panic!("{sym}: {e}"));
        b.read_u32(p)
    }

    fn data_string(b: &mut Bench, sym: &str) -> String {
        let id = data_word(b, sym);
        b.to_string(id).unwrap_or_default()
    }

    #[test]
    fn constants_streams_and_run_loop_blocks() {
        let mut b = Bench::new();
        assert_eq!(data_string(&mut b, "_NSURLErrorFailingURLErrorKey"), "NSErrorFailingURLKey");
        assert_eq!(data_string(&mut b, "_NSStreamDataWrittenToMemoryStreamKey"), "kCFStreamPropertyDataWritten");
        assert_eq!(data_string(&mut b, "_NSStreamFileCurrentOffsetKey"), "kCFStreamPropertyFileCurrentOffset");
        let t = crate::dyld::resolve_symbol(&mut b.m, "_kCFAbsoluteTimeIntervalSince1970").expect("1970");
        let raw = b.read(t, 8);
        assert_eq!(f64::from_le_bytes(raw.try_into().expect("8 bytes")), 978_307_200.0);
        assert_eq!(data_word(&mut b, "__ZNSs4_Rep11_S_max_sizeE"), 0x3fff_fffc);
        assert_eq!(data_word(&mut b, "_UIAccessibilityTraitAllowsDirectInteraction"), 1 << 13);
        assert_eq!(data_string(&mut b, "_kUTTypeImage"), "public.image");
        assert_eq!(data_string(&mut b, "_MPMediaItemPropertyGenre"), "genre");
        let h = crate::dyld::resolve_symbol(&mut b.m, "_kCLHeadingFilterNone").expect("heading");
        let raw = b.read(h, 8);
        assert_eq!(f64::from_le_bytes(raw.try_into().expect("8 bytes")), -1.0);

        let out = b.class_msg("NSOutputStream", "outputStreamToMemory", &[]);
        b.msg(out, "open", &[]);
        let bytes = b.bytes(b"stream");
        assert_eq!(b.msg(out, "write:maxLength:", &[bytes, 6]), 6);
        let key = data_word(&mut b, "_NSStreamDataWrittenToMemoryStreamKey");
        let d = b.msg(out, "propertyForKey:", &[key]);
        assert_eq!(b.data_bytes(d).as_deref(), Some(&b"stream"[..]));
        let src = b.data(b"0123456789");
        let input = b.class_msg("NSInputStream", "inputStreamWithData:", &[src]);
        b.msg(input, "open", &[]);
        let buf = b.alloc(4);
        assert_eq!(b.msg(input, "read:maxLength:", &[buf, 4]), 4);
        let off_key = data_word(&mut b, "_NSStreamFileCurrentOffsetKey");
        let off = b.msg(input, "propertyForKey:", &[off_key]);
        assert_eq!(b.msg(off, "unsignedIntValue", &[]), 4);
        let seven = b.class_msg("NSNumber", "numberWithInt:", &[7]);
        assert_eq!(b.msg(input, "setProperty:forKey:", &[seven, off_key]) & 0xff, 1);
        assert_eq!(b.msg(input, "read:maxLength:", &[buf, 4]), 3);
        assert_eq!(b.read(buf, 3), b"789".to_vec());

        let srandom = crate::dyld::resolve_symbol(&mut b.m, "_srandom").expect("srandom");
        let block = b.alloc(20);
        let words = [0u32, 1 << 28, 0, srandom, 0];
        b.write(block, &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let rl = b.call_u32("_CFRunLoopGetMain", &[]);
        b.call_u32("_CFRunLoopPerformBlock", &[rl, 0, block]);
        crate::foundation::runloop::run_due(&mut b.m);
        let after_block = b.call_u32("_random", &[]);
        b.call_u32("_srandom", &[block]);
        assert_eq!(b.call_u32("_random", &[]), after_block);

        let (x, y) = (b.string("x"), b.string("y"));
        let arr = b.class_msg("NSMutableArray", "array", &[]);
        for v in [x, y, x] {
            b.msg(arr, "addObject:", &[v]);
        }
        let x2 = b.string("x");
        let z = b.string("z");
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[arr, 0, 3, x2]), 0);
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[arr, 1, 2, x2]), 2);
        assert_eq!(b.call_u32("_CFArrayGetLastIndexOfValue", &[arr, 0, 3, x2]), 2);
        assert_eq!(b.call_u32("_CFArrayGetCountOfValue", &[arr, 0, 3, x2]), 2);
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[arr, 0, 3, z]) as i32, -1);
        assert_eq!(b.call_u32("_CFArrayContainsValue", &[arr, 0, 3, y]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFArrayContainsValue", &[arr, 0, 1, y]) & 0xff, 0);
        let raw = b.call_u32("_CFArrayCreateMutable", &[0, 0, 0]);
        for v in [5, 6] {
            b.call_u32("_CFArrayAppendValue", &[raw, v]);
        }
        assert_eq!(b.call_u32("_CFArrayGetFirstIndexOfValue", &[raw, 0, 2, 6]), 1);
    }
}

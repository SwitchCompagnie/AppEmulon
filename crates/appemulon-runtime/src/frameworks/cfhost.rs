use crate::foundation::string::to_rust;
use crate::frameworks::DataFn;
use crate::objc;
use crate::objc::alloc_object;
use crate::objc::ClassTemplate;
use crate::objc::Id;
use crate::objc::NIL;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfbase::string_cell;

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct HostData {
    pub(crate) name: String,
    pub(crate) addresses: Id,
    pub(crate) resolved: bool,
}

fn host_create_with_name(m: &mut Machine) {
    let (_alloc, name): (GuestPtr, Id) = m.args();
    let n = to_rust(m, name);
    let cls = objc::class_named(m, "CFHost");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, HostData { name: n, addresses: NIL, resolved: false });
    m.ret_u32(o);
}

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        out[i] = p.parse().ok()?;
    }
    Some(out)
}

fn host_start_resolution(m: &mut Machine) {
    let (h, kind, err): (Id, u32, GuestPtr) = m.args();
    let Some(name) = m.objc.host::<HostData>(h).map(|d| d.name.clone()) else {
        m.ret_bool(false);
        return;
    };
    if kind != 0 {
        m.crash(&format!("CFHostStartInfoResolution with info type {kind} (only kCFHostAddresses is implemented)"));
    }
    let addr = if name == "localhost" { Some([127, 0, 0, 1]) } else { parse_ipv4(&name) };
    match addr {
        Some(a) => {
            let mut sa = vec![16u8, 2, 0, 0];
            sa.extend_from_slice(&a);
            sa.extend_from_slice(&[0; 8]);
            let d = crate::foundation::data::new_data_autoreleased(m, &sa);
            let arr = crate::foundation::array::new_array_autoreleased(m, &[d]);
            let arr = objc::retain(m, arr);
            let old = m.objc.host_mut::<HostData>(h).map(|x| {
                x.resolved = true;
                std::mem::replace(&mut x.addresses, arr)
            });
            if let Some(o) = old {
                objc::release(m, o);
            }
            m.ret_bool(true);
        }
        None => {
            if err != 0 {
                m.mem_mut().write_u32(err, 12);
                m.mem_mut().write_u32(err + 4, 8);
            }
            m.ret_bool(false);
        }
    }
}

fn host_get_addressing(m: &mut Machine) {
    let (h, resolved): (Id, GuestPtr) = m.args();
    let (addrs, ok) = m.objc.host::<HostData>(h).map(|d| (d.addresses, d.resolved)).unwrap_or((NIL, false));
    if resolved != 0 {
        m.mem_mut().write_u8(resolved, ok as u8);
    }
    m.ret_u32(if ok { addrs } else { NIL });
}

fn host_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, crate::objc::Sel) = m.args();
    if let Some(a) = m.objc.host::<HostData>(this).map(|d| d.addresses) {
        objc::release(m, a);
    }
    objc::free_object(m, this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFHostCreateWithName", host_create_with_name),
    ("_CFHostStartInfoResolution", host_start_resolution),
    ("_CFHostGetAddressing", host_get_addressing),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
    name: "CFHost",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[("dealloc", host_dealloc)],
}
];

fn s_addrinfo_failure(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFGetAddrInfoFailureKey")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCFGetAddrInfoFailureKey", s_addrinfo_failure),
];

pub fn host_name(m: &Machine, h: Id) -> Option<String> {
    m.objc.host::<HostData>(h).map(|d| d.name.clone())
}

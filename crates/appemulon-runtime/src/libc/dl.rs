use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

fn dlsym(m: &mut Machine) {
    let (_handle, name): (GuestPtr, GuestPtr) = m.args();
    let n = m.mem().cstr(name);
    let r = crate::dyld::lookup_existing(m, &format!("_{n}")).unwrap_or(0);
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_dlsym", dlsym),
    ("_dlopen", dlopen),
    ("_dlerror", dlerror),
    ("_dlclose", dlclose),
    ("_NSVersionOfLinkTimeLibrary", version_of_link_time_library),
    ("_NSVersionOfRunTimeLibrary", version_of_link_time_library),
    ("_getsectdatafromheader_64", getsectdatafromheader_64),
    ("_getsectbynamefromheader_64", getsectbynamefromheader_64),
    ("_swap_fat_header", swap_fat_header),
    ("_swap_fat_arch", swap_fat_arch),
    ("_swap_mach_header", swap_mach_header),
    ("_swap_load_command", swap_load_command),
    ("_swap_segment_command", swap_segment_command),
    ("_swap_section", swap_section),
    ("__NSGetExecutablePath", ns_get_executable_path),
    ("_getsectbynamefromheader", getsectbynamefromheader),
    ("_getsectdatafromheader", getsectdatafromheader),
    ("__dyld_get_image_vmaddr_slide", dyld_vmaddr_slide),
    ("_getsectiondata", getsectiondata),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub(crate) aio: HashMap<GuestPtr, (i32, i32)>,
    pub(crate) dl_handles: HashMap<String, GuestPtr>,
    pub(crate) dl_error: Option<String>,
    pub(crate) dl_error_buf: GuestPtr,
    pub(crate) rand48: u64,
    pub(crate) rand48_seeded: bool,
    pub(crate) inherit_sched: HashMap<GuestPtr, i32>,
    pub(crate) sched_params: HashMap<GuestPtr, (i32, i32)>,
    pub(crate) thread_names: HashMap<u32, String>,
    pub(crate) sig_mask: u32,
    pub(crate) alt_stack: [u32; 3],
    pub(crate) inet_buf: GuestPtr,
    pub(crate) arch_infos: HashMap<(u32, u32), GuestPtr>,
    pub(crate) signames: GuestPtr,
}

const USR_LIBS: &[&str] = &[
    "libSystem.dylib", "libSystem.B.dylib", "libc.dylib", "libm.dylib", "libdl.dylib", "libpthread.dylib", "libinfo.dylib", "libobjc.dylib", "libobjc.A.dylib", "libz.dylib", "libz.1.dylib",
    "libz.1.2.5.dylib", "libsqlite3.dylib", "libsqlite3.0.dylib", "libxml2.dylib", "libxml2.2.dylib", "libstdc++.dylib", "libstdc++.6.dylib", "libc++.dylib", "libc++.1.dylib", "libc++abi.dylib",
    "libiconv.dylib", "libiconv.2.dylib", "libbz2.dylib", "libbz2.1.0.dylib", "libresolv.dylib", "libresolv.9.dylib", "libicucore.dylib", "libicucore.A.dylib",
];

pub const SYSTEM_FRAMEWORKS: &[&str] = &[
    "Accounts", "AddressBook", "AddressBookUI", "AdSupport", "AssetsLibrary", "AudioToolbox", "AudioUnit", "AVFoundation", "CFNetwork", "CoreAudio", "CoreBluetooth", "CoreData", "CoreFoundation", "CoreGraphics",
    "CoreImage", "CoreLocation", "CoreMedia", "CoreMIDI", "CoreMotion", "CoreTelephony", "CoreText", "CoreVideo", "EventKit", "EventKitUI", "ExternalAccessory", "Foundation", "GameKit", "GLKit",
    "iAd", "ImageIO", "MapKit", "MediaPlayer", "MessageUI", "MobileCoreServices", "NewsstandKit", "OpenAL", "OpenGLES", "QuartzCore", "QuickLook", "Security", "StoreKit", "SystemConfiguration",
    "Twitter", "UIKit",
];

fn dlopen(m: &mut Machine) {
    let (path, _mode): (GuestPtr, i32) = m.args();
    if path == 0 {
        m.ret_u32(u32::MAX - 1);
        return;
    }
    let p = m.mem().cstr(path);
    let p = if p.contains('/') { p } else { format!("/usr/lib/{p}") };
    let file = p.rsplit('/').next().unwrap_or("").to_string();
    let embedded = m.dyld.libraries.iter().any(|l| p.ends_with(&format!("/{}", l.path)) || l.image.install_name.as_deref() == Some(p.as_str()));
    let linked = embedded || m.dyld.image.dylibs.iter().any(|d| d.name == p);
    let known = linked
        || (p.starts_with("/usr/lib/") && USR_LIBS.contains(&file.as_str()))
        || (p.starts_with("/System/Library/Frameworks/") && SYSTEM_FRAMEWORKS.contains(&file.as_str()));
    if !known {
        m.fw.libc.extra3.dl_error = Some(format!("dlopen({p}, 1): image not found"));
        m.ret_u32(0);
        return;
    }
    if let Some(h) = m.fw.libc.extra3.dl_handles.get(&p) {
        let h = *h;
        m.ret_u32(h);
        return;
    }
    let h = m.alloc_static(4);
    m.fw.libc.extra3.dl_handles.insert(p, h);
    m.ret_u32(h);
}

fn dlerror(m: &mut Machine) {
    let Some(e) = m.fw.libc.extra3.dl_error.take() else {
        m.ret_u32(0);
        return;
    };
    if m.fw.libc.extra3.dl_error_buf == 0 {
        m.fw.libc.extra3.dl_error_buf = m.alloc_static(512);
    }
    let b = m.fw.libc.extra3.dl_error_buf;
    let bytes = e.as_bytes();
    let n = bytes.len().min(511);
    m.mem_mut().write_bytes(b, &bytes[..n]);
    m.mem_mut().write_u8(b + n as u32, 0);
    m.ret_u32(b);
}

fn dlclose(m: &mut Machine) {
    let (_h,): (GuestPtr,) = m.args();
    m.ret_i32(0);
}

fn version_of_link_time_library(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    let n = m.mem().cstr(name);
    let r = m
        .dyld
        .image
        .dylibs
        .iter()
        .find(|d| {
            let base = d.name.rsplit('/').next().unwrap_or("");
            base == n || base.trim_end_matches(".dylib") == n || base.strip_prefix("lib").is_some_and(|b| b.trim_end_matches(".dylib").split('.').next() == Some(n.as_str()))
        })
        .map(|d| d.current_version as i32)
        .unwrap_or(-1);
    m.ret_i32(r);
}

fn ns_get_executable_path(m: &mut Machine) {
    let (buf, size_p): (GuestPtr, GuestPtr) = m.args();
    let p = m.fs.guest_executable_path();
    let need = p.len() as u32 + 1;
    let have = m.mem().read_u32(size_p);
    if have < need {
        m.mem_mut().write_u32(size_p, need);
        m.ret_i32(-1);
        return;
    }
    m.mem_mut().write_cstr(buf, p.as_bytes());
    m.ret_i32(0);
}

fn getsectbynamefromheader(m: &mut Machine) {
    let (mh, seg, sect): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let r = find_section(m, mh, seg, sect).unwrap_or(0);
    m.ret_u32(r);
}

fn getsectdatafromheader(m: &mut Machine) {
    let (mh, seg, sect, size): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    match find_section(m, mh, seg, sect) {
        Some(s) => {
            let addr = m.mem().read_u32(s + 32);
            let len = m.mem().read_u32(s + 36);
            if size != 0 {
                m.mem_mut().write_u32(size, len);
            }
            m.ret_u32(addr);
        }
        None => {
            if size != 0 {
                m.mem_mut().write_u32(size, 0);
            }
            m.ret_u32(0);
        }
    }
}

fn getsectdatafromheader_64(m: &mut Machine) {
    let (mh, seg, sect, size): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let found = find_section_64(m, mh, seg, sect);
    let (addr, len) = found.map(|s| (m.mem().read_u32(s + 32), m.mem().read_u32(s + 40))).unwrap_or((0, 0));
    if size != 0 {
        m.mem_mut().write_bytes(size, &(len as u64).to_le_bytes());
    }
    m.ret_u32(addr);
}

fn getsectbynamefromheader_64(m: &mut Machine) {
    let (mh, seg, sect): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let r = find_section_64(m, mh, seg, sect).unwrap_or(0);
    m.ret_u32(r);
}

fn swap_words(m: &mut Machine, p: GuestPtr, offsets: &[u32]) {
    for o in offsets {
        let v = m.mem().read_u32(p + o);
        m.mem_mut().write_u32(p + o, v.swap_bytes());
    }
}

fn swap_fat_header(m: &mut Machine) {
    let (p, _order): (GuestPtr, u32) = m.args();
    swap_words(m, p, &[0, 4]);
}

fn swap_fat_arch(m: &mut Machine) {
    let (p, n, _order): (GuestPtr, u32, u32) = m.args();
    for i in 0..n {
        swap_words(m, p + i * 20, &[0, 4, 8, 12, 16]);
    }
}

fn swap_mach_header(m: &mut Machine) {
    let (p, _order): (GuestPtr, u32) = m.args();
    swap_words(m, p, &[0, 4, 8, 12, 16, 20, 24]);
}

fn swap_load_command(m: &mut Machine) {
    let (p, _order): (GuestPtr, u32) = m.args();
    swap_words(m, p, &[0, 4]);
}

fn swap_segment_command(m: &mut Machine) {
    let (p, _order): (GuestPtr, u32) = m.args();
    swap_words(m, p, &[0, 4, 24, 28, 32, 36, 40, 44, 48, 52]);
}

fn swap_section(m: &mut Machine) {
    let (p, n, _order): (GuestPtr, u32, u32) = m.args();
    for i in 0..n {
        swap_words(m, p + i * 68, &[32, 36, 40, 44, 48, 52, 56, 60, 64]);
    }
}

fn find_section_64(m: &Machine, mh: GuestPtr, seg: GuestPtr, sect: GuestPtr) -> Option<GuestPtr> {
    if mh == 0 || m.mem().read_u32(mh) != 0xfeed_facf {
        return None;
    }
    let segname = m.mem().cstr(seg);
    let sectname = m.mem().cstr(sect);
    let name16 = |p: GuestPtr| -> String {
        let b = m.mem().bytes(p, 16);
        String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(16)]).into_owned()
    };
    let ncmds = m.mem().read_u32(mh + 16);
    let mut p = mh + 32;
    for _ in 0..ncmds {
        let cmd = m.mem().read_u32(p);
        let size = m.mem().read_u32(p + 4);
        if cmd == 0x19 {
            let nsects = m.mem().read_u32(p + 64);
            for i in 0..nsects {
                let s = p + 72 + i * 80;
                if name16(s) == sectname && name16(s + 16) == segname {
                    return Some(s);
                }
            }
        }
        if size == 0 {
            break;
        }
        p += size;
    }
    None
}

fn find_section(m: &Machine, mh: GuestPtr, seg: GuestPtr, sect: GuestPtr) -> Option<GuestPtr> {
    let segname = m.mem().cstr(seg);
    let sectname = m.mem().cstr(sect);
    let name16 = |m: &Machine, p: GuestPtr| -> String {
        let b = m.mem().bytes(p, 16);
        String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(16)]).into_owned()
    };
    let ncmds = m.mem().read_u32(mh + 16);
    let mut p = mh + 28;
    for _ in 0..ncmds {
        let cmd = m.mem().read_u32(p);
        let size = m.mem().read_u32(p + 4);
        if cmd == 1 {
            let nsects = m.mem().read_u32(p + 48);
            for i in 0..nsects {
                let s = p + 56 + i * 68;
                if name16(m, s) == sectname && name16(m, s + 16) == segname {
                    return Some(s);
                }
            }
        }
        if size == 0 {
            break;
        }
        p += size;
    }
    None
}

fn dyld_vmaddr_slide(m: &mut Machine) {
    let (i,): (u32,) = m.args();
    let r = crate::dyld::image_headers(m).get(i as usize).map(|h| h.1).unwrap_or(0);
    m.ret_u32(r);
}

fn getsectiondata(m: &mut Machine) {
    let (mh, seg, sect, size): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let slide = crate::dyld::image_slide_for_header(m, mh);
    match find_section(m, mh, seg, sect) {
        Some(s) => {
            let addr = m.mem().read_u32(s + 32).wrapping_add(slide);
            let len = m.mem().read_u32(s + 36);
            if size != 0 {
                m.mem_mut().write_u32(size, len);
            }
            m.ret_u32(addr);
        }
        None => {
            if size != 0 {
                m.mem_mut().write_u32(size, 0);
            }
            m.ret_u32(0);
        }
    }
}

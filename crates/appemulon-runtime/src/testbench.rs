use crate::bundle::Bundle;
use crate::foundation::{data, dictionary, string};
use crate::objc::{self, Id, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;
use appemulon_macho::{CpuKind, MachOImage};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());
static NEXT: AtomicU32 = AtomicU32::new(0);

pub struct Bench {
    pub m: Machine,
    dir: PathBuf,
    _serial: MutexGuard<'static, ()>,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl std::ops::Deref for Bench {
    type Target = Machine;
    fn deref(&self) -> &Machine {
        &self.m
    }
}

impl std::ops::DerefMut for Bench {
    fn deref_mut(&mut self) -> &mut Machine {
        &mut self.m
    }
}

pub fn empty_image() -> MachOImage {
    MachOImage {
        cpu: CpuKind::ArmV7,
        cputype: 12,
        cpusubtype: 9,
        filetype: 2,
        segments: Vec::new(),
        dylibs: Vec::new(),
        encryption: None,
        entry_pc: 0,
        is_64: false,
        slice_offset: 0,
        slice_data: Vec::new(),
        symbols: Vec::new(),
        dyld_info: None,
        binds: Vec::new(),
        lazy_binds: Vec::new(),
        weak_binds: Vec::new(),
        rebases: Vec::new(),
        sections: Vec::new(),
        indirect_syms: Vec::new(),
        ext_relocs: Vec::new(),
        rpaths: Vec::new(),
        install_name: None,
    }
}

impl Bench {
    pub fn new() -> Bench {
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("appemulon-bench-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleExecutable".into(), "Bench".into());
        info.insert("CFBundleIdentifier".into(), "com.appemulon.bench".into());
        info.insert("MinimumOSVersion".into(), "6.0".into());
        let bundle = Bundle { root: dir.join("Bench.app"), executable: dir.join("Bench.app").join("Bench"), info, sandbox: dir.join("sandbox") };
        let mut m = Machine::new(bundle, empty_image()).unwrap_or_else(|e| panic!("bench machine: {e}"));
        m.setup_main_stack();
        Bench { m, dir, _serial: serial }
    }

    pub fn call(&mut self, symbol: &str, args: &[u32]) -> (u32, u32) {
        let addr = crate::dyld::resolve_symbol(&mut self.m, symbol).unwrap_or_else(|e| panic!("{symbol}: {e}"));
        self.m.call_guest(addr, args)
    }

    pub fn call_u32(&mut self, symbol: &str, args: &[u32]) -> u32 {
        self.call(symbol, args).0
    }

    pub fn msg(&mut self, obj: Id, sel: &str, args: &[u32]) -> u32 {
        objc::msg(&mut self.m, obj, sel, args)
    }

    pub fn class_msg(&mut self, class: &str, sel: &str, args: &[u32]) -> u32 {
        objc::msg_class(&mut self.m, class, sel, args)
    }

    pub fn alloc(&mut self, size: u32) -> GuestPtr {
        self.m.heap.alloc(size)
    }

    pub fn write(&mut self, ptr: GuestPtr, bytes: &[u8]) {
        self.m.mem_mut().write_bytes(ptr, bytes);
    }

    pub fn read(&self, ptr: GuestPtr, len: u32) -> Vec<u8> {
        self.m.mem().bytes(ptr, len).to_vec()
    }

    pub fn read_u32(&self, ptr: GuestPtr) -> u32 {
        self.m.mem().read_u32(ptr)
    }

    pub fn bytes(&mut self, bytes: &[u8]) -> GuestPtr {
        let p = self.alloc(bytes.len() as u32);
        self.write(p, bytes);
        p
    }

    pub fn cstr(&mut self, s: &str) -> GuestPtr {
        let p = self.alloc(s.len() as u32 + 1);
        self.m.mem_mut().write_cstr(p, s.as_bytes());
        p
    }

    pub fn read_cstr(&self, ptr: GuestPtr) -> String {
        let mut out = Vec::new();
        let mut p = ptr;
        loop {
            let b = self.m.mem().bytes(p, 1)[0];
            if b == 0 {
                break;
            }
            out.push(b);
            p += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    pub fn string(&mut self, s: &str) -> Id {
        string::new_string(&mut self.m, s)
    }

    pub fn to_string(&mut self, id: Id) -> Option<String> {
        if id == NIL {
            None
        } else {
            Some(string::to_rust(&mut self.m, id))
        }
    }

    pub fn data(&mut self, bytes: &[u8]) -> Id {
        data::new_data(&mut self.m, bytes)
    }

    pub fn data_bytes(&mut self, id: Id) -> Option<Vec<u8>> {
        if id == NIL {
            None
        } else {
            Some(data::bytes_of(&mut self.m, id))
        }
    }

    pub fn dict(&mut self, pairs: &[(&str, &str)]) -> Id {
        let ids: Vec<(Id, Id)> = pairs.iter().map(|(k, v)| (string::new_autoreleased(&mut self.m, k), string::new_autoreleased(&mut self.m, v))).collect();
        dictionary::new_dict(&mut self.m, &ids)
    }

    pub fn dict_strings(&mut self, id: Id) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (k, v) in dictionary::entries(&mut self.m, id) {
            let v = if objc::is_kind_of(&self.m, v, "NSString") { v } else { self.msg(v, "description", &[]) };
            let key = string::to_rust(&mut self.m, k);
            out.insert(key, string::to_rust(&mut self.m, v));
        }
        out
    }
}

#[test]
fn bench_reaches_host_functions_messages_and_memory() {
    let mut b = Bench::new();
    let s = b.cstr("bench");
    assert_eq!(b.call_u32("_strlen", &[s]), 5);
    let dup = b.call_u32("_strdup", &[s]);
    assert_eq!(b.read_cstr(dup), "bench");
    let p = b.alloc(8);
    b.write(p, &[1, 0, 0, 0, 2, 0, 0, 0]);
    assert_eq!(b.read_u32(p + 4), 2);
    assert_eq!(b.read(p, 1), vec![1]);
    let ns = b.class_msg("NSString", "stringWithUTF8String:", &[s]);
    assert_eq!(b.to_string(ns).as_deref(), Some("bench"));
    let d = b.dict(&[("k", "v")]);
    let key = b.string("k");
    let v = b.msg(d, "objectForKey:", &[key]);
    assert_eq!(b.to_string(v).as_deref(), Some("v"));
    assert_eq!(b.dict_strings(d).get("k").map(String::as_str), Some("v"));
}
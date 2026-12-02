use crate::Machine;
use appemulon_cpu::GuestPtr;
use serde::de::{DeserializeOwned, Error as _};
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::any::{Any, TypeId};
use std::cell::Cell;
use std::time::{Duration, Instant};

thread_local! {
    static BASE: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn with_clock<R>(f: impl FnOnce() -> R) -> R {
    let prev = BASE.with(|b| b.replace(Some(Instant::now())));
    let r = f();
    BASE.with(|b| b.set(prev));
    r
}

fn base() -> Instant {
    BASE.with(|b| b.get()).unwrap_or_else(Instant::now)
}

fn offset(t: Instant) -> i64 {
    let b = base();
    if t >= b {
        (t - b).as_nanos().min(i64::MAX as u128) as i64
    } else {
        -((b - t).as_nanos().min(i64::MAX as u128) as i64)
    }
}

fn instant(n: i64) -> Instant {
    let b = base();
    if n >= 0 {
        b + Duration::from_nanos(n as u64)
    } else {
        b.checked_sub(Duration::from_nanos(n.unsigned_abs())).unwrap_or(b)
    }
}

pub mod moment {
    use super::*;

    pub fn serialize<S: Serializer>(t: &Instant, s: S) -> Result<S::Ok, S::Error> {
        offset(*t).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Instant, D::Error> {
        Ok(instant(i64::deserialize(d)?))
    }
}

pub mod opt_moment {
    use super::*;

    pub fn serialize<S: Serializer>(t: &Option<Instant>, s: S) -> Result<S::Ok, S::Error> {
        t.map(offset).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Instant>, D::Error> {
        Ok(Option::<i64>::deserialize(d)?.map(instant))
    }
}

#[inline(never)]
fn anchor() {}

fn anchor_addr() -> i64 {
    anchor as fn() as usize as i64
}

pub trait Code: Copy + 'static {
    fn addr(self) -> usize;
    unsafe fn at(addr: usize) -> Self;
}

impl Code for fn(&mut Machine) {
    fn addr(self) -> usize {
        self as usize
    }

    unsafe fn at(addr: usize) -> Self {
        unsafe { std::mem::transmute::<usize, Self>(addr) }
    }
}

impl Code for fn(&mut Machine) -> GuestPtr {
    fn addr(self) -> usize {
        self as usize
    }

    unsafe fn at(addr: usize) -> Self {
        unsafe { std::mem::transmute::<usize, Self>(addr) }
    }
}

impl Code for fn(&dyn Any) -> Result<Vec<u8>, String> {
    fn addr(self) -> usize {
        self as usize
    }

    unsafe fn at(addr: usize) -> Self {
        unsafe { std::mem::transmute::<usize, Self>(addr) }
    }
}

impl Code for fn(&[u8]) -> Result<Box<dyn Any>, String> {
    fn addr(self) -> usize {
        self as usize
    }

    unsafe fn at(addr: usize) -> Self {
        unsafe { std::mem::transmute::<usize, Self>(addr) }
    }
}

pub fn code_offset<T: Code>(f: T) -> i64 {
    f.addr() as i64 - anchor_addr()
}

pub fn code_at<T: Code>(o: i64) -> T {
    unsafe { T::at((anchor_addr() + o) as usize) }
}

pub mod code {
    use super::*;

    pub fn serialize<T: Code, S: Serializer>(f: &T, s: S) -> Result<S::Ok, S::Error> {
        code_offset(*f).serialize(s)
    }

    pub fn deserialize<'de, T: Code, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
        Ok(code_at(i64::deserialize(d)?))
    }
}

pub fn config() -> bincode::config::Configuration {
    bincode::config::standard()
}

pub fn encode<T: Serialize + ?Sized>(v: &T) -> Result<Vec<u8>, String> {
    bincode::serde::encode_to_vec(v, config()).map_err(|e| e.to_string())
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    bincode::serde::decode_from_slice(bytes, config()).map(|(v, _)| v).map_err(|e| e.to_string())
}

pub struct HostKind {
    save: fn(&dyn Any) -> Result<Vec<u8>, String>,
    load: fn(&[u8]) -> Result<Box<dyn Any>, String>,
}

fn save_any<T: Any + Serialize>(v: &dyn Any) -> Result<Vec<u8>, String> {
    match v.downcast_ref::<T>() {
        Some(t) => encode(t),
        None => Err(format!("host data is not a {}", std::any::type_name::<T>())),
    }
}

fn load_any<T: Any + DeserializeOwned>(b: &[u8]) -> Result<Box<dyn Any>, String> {
    Ok(Box::new(decode::<T>(b)?))
}

pub struct HostBox {
    value: Box<dyn Any>,
    kind: &'static HostKind,
}

impl HostBox {
    pub fn new<T: Any + Serialize + DeserializeOwned>(v: T) -> Self {
        HostBox { value: Box::new(v), kind: const { &HostKind { save: save_any::<T>, load: load_any::<T> } } }
    }

    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.value.downcast_ref::<T>()
    }

    pub fn downcast_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.value.downcast_mut::<T>()
    }

    pub fn take<T: 'static>(self) -> Result<T, Self> {
        let kind = self.kind;
        match self.value.downcast::<T>() {
            Ok(v) => Ok(*v),
            Err(value) => Err(HostBox { value, kind }),
        }
    }

    pub fn is<T: 'static>(&self) -> bool {
        self.value.is::<T>()
    }

    pub fn value_type(&self) -> TypeId {
        (*self.value).type_id()
    }
}

impl Serialize for HostBox {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let bytes = (self.kind.save)(&*self.value).map_err(S::Error::custom)?;
        (code_offset(self.kind.save), code_offset(self.kind.load), Bytes(bytes)).serialize(s)
    }
}

impl<'de> Deserialize<'de> for HostBox {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (so, lo, bytes): (i64, i64, Bytes) = Deserialize::deserialize(d)?;
        let kind = kind_of(so, lo);
        let value = (kind.load)(&bytes.0).map_err(D::Error::custom)?;
        Ok(HostBox { value, kind })
    }
}

thread_local! {
    static KINDS: std::cell::RefCell<std::collections::HashMap<(i64, i64), &'static HostKind>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn kind_of(so: i64, lo: i64) -> &'static HostKind {
    KINDS.with(|k| *k.borrow_mut().entry((so, lo)).or_insert_with(|| Box::leak(Box::new(HostKind { save: code_at(so), load: code_at(lo) }))))
}

#[derive(Default, Clone)]
pub struct Bytes(pub Vec<u8>);

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Bytes;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bytes")
            }

            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<Bytes, E> {
                Ok(Bytes(v.to_vec()))
            }

            fn visit_byte_buf<E: serde::de::Error>(self, v: Vec<u8>) -> Result<Bytes, E> {
                Ok(Bytes(v))
            }
        }
        d.deserialize_byte_buf(V)
    }
}

pub fn refuse<S: Serializer>(what: &str) -> Result<S::Ok, S::Error> {
    Err(S::Error::custom(what))
}

fn interned() -> &'static std::sync::Mutex<std::collections::HashSet<&'static str>> {
    static SET: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<&'static str>>> = std::sync::OnceLock::new();
    SET.get_or_init(Default::default)
}

pub fn intern(s: String) -> &'static str {
    let mut set = interned().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = set.get(s.as_str()) {
        return v;
    }
    let v: &'static str = Box::leak(s.into_boxed_str());
    set.insert(v);
    v
}

pub mod static_keys {
    use super::*;
    use std::collections::HashMap;

    pub fn serialize<V: Serialize, S: Serializer>(m: &HashMap<&'static str, V>, s: S) -> Result<S::Ok, S::Error> {
        m.serialize(s)
    }

    pub fn deserialize<'de, V: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<HashMap<&'static str, V>, D::Error> {
        let m: HashMap<String, V> = HashMap::deserialize(d)?;
        Ok(m.into_iter().map(|(k, v)| (intern(k), v)).collect())
    }
}

pub fn file_path(f: &std::fs::File) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        let handle = windows::Win32::Foundation::HANDLE(f.as_raw_handle());
        let mut buf = vec![0u16; 1024];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetFinalPathNameByHandleW(handle, &mut buf, windows::Win32::Storage::FileSystem::FILE_NAME_NORMALIZED) } as usize;
        if n == 0 || n >= buf.len() {
            return Err("the path of an open file could not be determined".to_string());
        }
        let s = String::from_utf16_lossy(&buf[..n]);
        Ok(s.strip_prefix(r"\\?\").map(|p| p.to_string()).unwrap_or(s))
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = f;
        Err("open files cannot be saved on this platform".to_string())
    }
}

#[derive(Serialize, Deserialize)]
struct OpenFile {
    path: String,
    pos: u64,
}

fn reopen(o: OpenFile) -> Result<std::fs::File, String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&o.path)
        .or_else(|_| std::fs::File::open(&o.path))
        .map_err(|e| format!("cannot reopen {}: {e}", o.path))?;
    f.seek(SeekFrom::Start(o.pos)).map_err(|e| e.to_string())?;
    Ok(f)
}

fn describe(f: &std::fs::File) -> Result<OpenFile, String> {
    use std::io::{Seek, SeekFrom};
    let path = file_path(f)?;
    let mut r = f;
    let pos = r.seek(SeekFrom::Current(0)).map_err(|e| e.to_string())?;
    Ok(OpenFile { path, pos })
}

pub mod file {
    use super::*;

    pub fn serialize<S: Serializer>(f: &std::fs::File, s: S) -> Result<S::Ok, S::Error> {
        describe(f).map_err(S::Error::custom)?.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<std::fs::File, D::Error> {
        reopen(OpenFile::deserialize(d)?).map_err(D::Error::custom)
    }
}

pub mod opt_file {
    use super::*;

    pub fn serialize<S: Serializer>(f: &Option<std::fs::File>, s: S) -> Result<S::Ok, S::Error> {
        match f {
            Some(f) => Some(describe(f).map_err(S::Error::custom)?).serialize(s),
            None => None::<OpenFile>.serialize(s),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<std::fs::File>, D::Error> {
        match Option::<OpenFile>::deserialize(d)? {
            Some(o) => reopen(o).map(Some).map_err(D::Error::custom),
            None => Ok(None),
        }
    }
}

pub mod mapped_file {
    use super::*;

    pub fn serialize<S: Serializer>(f: &Option<(std::fs::File, u64)>, s: S) -> Result<S::Ok, S::Error> {
        match f {
            Some((f, off)) => Some((describe(f).map_err(S::Error::custom)?, *off)).serialize(s),
            None => None::<(OpenFile, u64)>.serialize(s),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(std::fs::File, u64)>, D::Error> {
        match Option::<(OpenFile, u64)>::deserialize(d)? {
            Some((o, off)) => reopen(o).map(|f| Some((f, off))).map_err(D::Error::custom),
            None => Ok(None),
        }
    }
}

pub mod idle_digest {
    use super::*;
    use std::collections::HashMap;

    pub fn serialize<T, S: Serializer>(m: &HashMap<GuestPtr, T>, s: S) -> Result<S::Ok, S::Error> {
        if !m.is_empty() {
            return Err(S::Error::custom("a CommonCrypto digest computation is in progress"));
        }
        s.serialize_unit()
    }

    pub fn deserialize<'de, T, D: Deserializer<'de>>(d: D) -> Result<HashMap<GuestPtr, T>, D::Error> {
        <()>::deserialize(d)?;
        Ok(HashMap::new())
    }
}

pub mod typed_ext {
    use super::*;
    use std::collections::HashMap;

    pub fn serialize<S: Serializer>(m: &HashMap<(u32, TypeId), HostBox>, s: S) -> Result<S::Ok, S::Error> {
        let v: Vec<(u32, &HostBox)> = m.iter().map(|((id, _), b)| (*id, b)).collect();
        v.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<(u32, TypeId), HostBox>, D::Error> {
        let v: Vec<(u32, HostBox)> = Vec::deserialize(d)?;
        Ok(v.into_iter().map(|(id, b)| ((id, b.value_type()), b)).collect())
    }
}

fn plist_bytes(v: &plist::Value) -> Result<Bytes, String> {
    let mut out = Vec::new();
    plist::to_writer_binary(&mut out, v).map_err(|e| e.to_string())?;
    Ok(Bytes(out))
}

fn plist_value(b: &Bytes) -> Result<plist::Value, String> {
    plist::Value::from_reader(std::io::Cursor::new(&b.0)).map_err(|e| e.to_string())
}

pub mod plist_values {
    use super::*;

    pub fn serialize<S: Serializer>(v: &[plist::Value], s: S) -> Result<S::Ok, S::Error> {
        let b: Result<Vec<Bytes>, String> = v.iter().map(plist_bytes).collect();
        b.map_err(S::Error::custom)?.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<plist::Value>, D::Error> {
        let b: Vec<Bytes> = Vec::deserialize(d)?;
        b.iter().map(plist_value).collect::<Result<_, _>>().map_err(D::Error::custom)
    }
}

pub mod plist_dicts {
    use super::*;

    pub fn serialize<S: Serializer>(v: &[plist::Dictionary], s: S) -> Result<S::Ok, S::Error> {
        let b: Result<Vec<Bytes>, String> = v.iter().map(|d| plist_bytes(&plist::Value::Dictionary(d.clone()))).collect();
        b.map_err(S::Error::custom)?.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<plist::Dictionary>, D::Error> {
        let b: Vec<Bytes> = Vec::deserialize(d)?;
        b.iter().map(|x| plist_value(x).and_then(|v| v.into_dictionary().ok_or_else(|| "a saved dictionary is not a dictionary".to_string()))).collect::<Result<_, _>>().map_err(D::Error::custom)
    }
}

pub mod opt_plist_dicts {
    use super::*;

    pub fn serialize<S: Serializer>(v: &Option<Vec<plist::Dictionary>>, s: S) -> Result<S::Ok, S::Error> {
        let b: Option<Vec<Bytes>> = match v {
            Some(v) => Some(v.iter().map(|d| plist_bytes(&plist::Value::Dictionary(d.clone()))).collect::<Result<_, _>>().map_err(S::Error::custom)?),
            None => None,
        };
        b.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<plist::Dictionary>>, D::Error> {
        let b: Option<Vec<Bytes>> = Option::deserialize(d)?;
        match b {
            None => Ok(None),
            Some(b) => b
                .iter()
                .map(|x| plist_value(x).and_then(|v| v.into_dictionary().ok_or_else(|| "a saved dictionary is not a dictionary".to_string())))
                .collect::<Result<Vec<_>, _>>()
                .map(Some)
                .map_err(D::Error::custom),
        }
    }
}

pub mod regex_text {
    use super::*;

    pub fn serialize<S: Serializer>(r: &regex::Regex, s: S) -> Result<S::Ok, S::Error> {
        r.as_str().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<regex::Regex, D::Error> {
        regex::Regex::new(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}

pub mod regex_bytes {
    use super::*;

    pub fn serialize<S: Serializer>(r: &regex::bytes::Regex, s: S) -> Result<S::Ok, S::Error> {
        r.as_str().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<regex::bytes::Regex, D::Error> {
        regex::bytes::Regex::new(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}

pub mod regex_fancy {
    use super::*;

    pub fn serialize<S: Serializer>(r: &fancy_regex::Regex, s: S) -> Result<S::Ok, S::Error> {
        r.as_str().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<fancy_regex::Regex, D::Error> {
        fancy_regex::Regex::new(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}

pub mod time_zone {
    use super::*;

    pub fn serialize<S: Serializer>(z: &chrono_tz::Tz, s: S) -> Result<S::Ok, S::Error> {
        z.name().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<chrono_tz::Tz, D::Error> {
        String::deserialize(d)?.parse::<chrono_tz::Tz>().map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Sample {
        a: u32,
        b: String,
    }

    #[derive(Serialize, Deserialize)]
    struct Holder {
        boxed: HostBox,
        #[serde(with = "opt_moment")]
        when: Option<Instant>,
        #[serde(with = "code")]
        f: fn(&mut Machine),
    }

    fn marker(_m: &mut Machine) {}

    #[test]
    fn host_boxes_instants_and_code_round_trip() {
        let h = Holder { boxed: HostBox::new(Sample { a: 7, b: "x".into() }), when: Some(Instant::now() + Duration::from_secs(5)), f: marker };
        let bytes = with_clock(|| encode(&h)).unwrap();
        let back: Holder = with_clock(|| decode(&bytes)).unwrap();
        assert_eq!(back.boxed.downcast_ref::<Sample>(), Some(&Sample { a: 7, b: "x".into() }));
        let left = back.when.unwrap().saturating_duration_since(Instant::now());
        assert!(left > Duration::from_secs(4) && left <= Duration::from_secs(5));
        assert_eq!(back.f as usize, marker as fn(&mut Machine) as usize);
        let again = with_clock(|| encode(&back)).unwrap();
        let third: Holder = decode(&again).unwrap();
        assert_eq!(third.boxed.take::<Sample>().ok(), Some(Sample { a: 7, b: "x".into() }));
    }
}

#[macro_export]
macro_rules! unsaveable {
    ($t:ty, $why:expr) => {
        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, _s: S) -> Result<S::Ok, S::Error> {
                Err(<S::Error as serde::ser::Error>::custom($why))
            }
        }

        impl<'de> serde::Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(_d: D) -> Result<Self, D::Error> {
                Err(<D::Error as serde::de::Error>::custom($why))
            }
        }
    };
}

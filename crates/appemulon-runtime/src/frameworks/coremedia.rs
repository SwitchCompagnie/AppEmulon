use super::audiofile::Asbd;
use super::DataFn;
use crate::foundation::string::{get_or_constant, new_string};
use crate::objc::{self, alloc_object, Class, ClassTemplate, Id, Sel, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use super::cfbase::zero_block;

const MEDIA_VIDEO: u32 = u32::from_be_bytes(*b"vide");
const MEDIA_AUDIO: u32 = u32::from_be_bytes(*b"soun");
const BGRA: u32 = 0x4247_5241;
const ERR_REQUIRED_PARAMETER: i32 = -12731;
const ERR_ALREADY_HAS_DATA: i32 = -12732;
const ERR_INDEX_OUT_OF_RANGE: i32 = -12734;
const ERR_NO_TIMING: i32 = -12736;
const ERR_INVALID_MEDIA_TYPE: i32 = -12741;
const ERR_FORMAT_INVALID: i32 = -12710;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    attachments: HashMap<Id, Vec<(Id, Id, u32)>>,
    #[serde(default)]
    blocks: HashMap<Id, Id>,
    #[serde(default)]
    host_clock: Id,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Timing {
    pub duration: CmTime,
    pub pts: CmTime,
    pub dts: CmTime,
}

impl Timing {
    fn read(m: &Machine, p: GuestPtr) -> Timing {
        Timing { duration: CmTime::read(m, p), pts: CmTime::read(m, p + 24), dts: CmTime::read(m, p + 48) }
    }

    fn write(&self, m: &mut Machine, p: GuestPtr) {
        self.duration.write(m, p);
        self.pts.write(m, p + 24);
        self.dts.write(m, p + 48);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SampleBufferData {
    pub image: Id,
    pub format: Id,
    pub timing: Vec<Timing>,
    pub samples: u32,
    pub audio: Vec<Vec<u8>>,
    pub ready: bool,
    pub valid: bool,
    pub jpeg: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct FormatData {
    pub media: u32,
    pub subtype: u32,
    pub width: i32,
    pub height: i32,
    pub asbd: GuestPtr,
    pub layout: GuestPtr,
    pub layout_size: u32,
    #[serde(default)]
    pub extensions: Id,
    #[serde(default)]
    pub richest: GuestPtr,
}

pub const VALID: u32 = 1;
pub const POSITIVE_INFINITY: u32 = 4;
pub const NEGATIVE_INFINITY: u32 = 8;
pub const INDEFINITE: u32 = 16;
const MAX_TIMESCALE: i64 = 0x7fff_ffff;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CmTime {
    pub value: i64,
    pub timescale: i32,
    pub flags: u32,
    pub epoch: i64,
}

impl CmTime {
    pub const INVALID: CmTime = CmTime { value: 0, timescale: 0, flags: 0, epoch: 0 };

    pub fn new(value: i64, timescale: i32) -> CmTime {
        CmTime { value, timescale, flags: VALID, epoch: 0 }
    }

    pub fn from_words(w: &[u32]) -> CmTime {
        CmTime {
            value: (w[0] as u64 | ((w[1] as u64) << 32)) as i64,
            timescale: w[2] as i32,
            flags: w[3],
            epoch: (w[4] as u64 | ((w[5] as u64) << 32)) as i64,
        }
    }

    pub fn read(m: &Machine, p: GuestPtr) -> CmTime {
        let w: Vec<u32> = (0..6).map(|i| m.mem().read_u32(p + i * 4)).collect();
        CmTime::from_words(&w)
    }

    pub fn bytes(&self) -> [u8; 24] {
        let mut b = [0u8; 24];
        b[0..8].copy_from_slice(&self.value.to_le_bytes());
        b[8..12].copy_from_slice(&self.timescale.to_le_bytes());
        b[12..16].copy_from_slice(&self.flags.to_le_bytes());
        b[16..24].copy_from_slice(&self.epoch.to_le_bytes());
        b
    }

    pub fn write(&self, m: &mut Machine, p: GuestPtr) {
        let b = self.bytes();
        m.mem_mut().write_bytes(p, &b);
    }

    pub fn is_valid(&self) -> bool {
        self.flags & VALID != 0
    }

    pub fn is_numeric(&self) -> bool {
        self.flags & (VALID | POSITIVE_INFINITY | NEGATIVE_INFINITY | INDEFINITE) == VALID && self.timescale > 0
    }

    pub fn seconds(&self) -> f64 {
        if !self.is_valid() || self.flags & INDEFINITE != 0 {
            f64::NAN
        } else if self.flags & POSITIVE_INFINITY != 0 {
            f64::INFINITY
        } else if self.flags & NEGATIVE_INFINITY != 0 {
            f64::NEG_INFINITY
        } else if self.timescale <= 0 {
            f64::NAN
        } else {
            self.value as f64 / self.timescale as f64
        }
    }

    fn rank(&self) -> u8 {
        if !self.is_valid() {
            4
        } else if self.flags & INDEFINITE != 0 {
            3
        } else if self.flags & NEGATIVE_INFINITY != 0 {
            0
        } else if self.flags & POSITIVE_INFINITY != 0 {
            2
        } else {
            1
        }
    }

    pub fn compare(&self, other: &CmTime) -> std::cmp::Ordering {
        let (a, b) = (self.rank(), other.rank());
        if a != b || a != 1 {
            return a.cmp(&b);
        }
        (self.value as i128 * other.timescale as i128).cmp(&(other.value as i128 * self.timescale as i128))
    }

    pub fn multiply(&self, k: i32) -> CmTime {
        if !self.is_valid() || self.flags & INDEFINITE != 0 {
            return *self;
        }
        if self.flags & (POSITIVE_INFINITY | NEGATIVE_INFINITY) != 0 {
            let positive = (self.flags & POSITIVE_INFINITY != 0) == (k > 0);
            let flags = if k == 0 { INDEFINITE } else if positive { POSITIVE_INFINITY } else { NEGATIVE_INFINITY };
            return CmTime { value: 0, timescale: 0, flags: VALID | flags, epoch: self.epoch };
        }
        match self.value.checked_mul(k as i64) {
            Some(v) => CmTime { value: v, timescale: self.timescale, flags: VALID, epoch: self.epoch },
            None => {
                let positive = (self.value > 0) == (k > 0);
                CmTime { value: 0, timescale: 0, flags: VALID | if positive { POSITIVE_INFINITY } else { NEGATIVE_INFINITY }, epoch: self.epoch }
            }
        }
    }

    pub fn convert_scale(&self, timescale: i32, method: u32) -> CmTime {
        if !self.is_numeric() || timescale <= 0 {
            return *self;
        }
        let num = self.value as i128 * timescale as i128;
        let den = self.timescale as i128;
        let floor = num.div_euclid(den);
        let rem = num.rem_euclid(den);
        let toward_zero = floor + (rem != 0 && num < 0) as i128;
        let away_from_zero = floor + (rem != 0 && num >= 0) as i128;
        let v = match method {
            2 => toward_zero,
            3 => away_from_zero,
            4 if timescale < self.timescale => toward_zero,
            4 => away_from_zero,
            5 => floor,
            6 => floor + (rem != 0) as i128,
            _ => {
                if rem * 2 > den || (rem * 2 == den && num >= 0) {
                    floor + 1
                } else {
                    floor
                }
            }
        };
        CmTime { value: v as i64, timescale, flags: VALID, epoch: self.epoch }
    }
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.abs()
}

pub fn common_timescale(a: i32, b: i32) -> i32 {
    let (a, b) = (a as i64, b as i64);
    let l = a / gcd(a, b) * b;
    if l <= MAX_TIMESCALE {
        l as i32
    } else {
        a.max(b) as i32
    }
}

pub fn add(a: CmTime, b: CmTime, negate_b: bool) -> CmTime {
    if !a.is_valid() || !b.is_valid() {
        return CmTime::INVALID;
    }
    let b = if negate_b {
        let flags = match b.flags & (POSITIVE_INFINITY | NEGATIVE_INFINITY) {
            POSITIVE_INFINITY => (b.flags & !POSITIVE_INFINITY) | NEGATIVE_INFINITY,
            NEGATIVE_INFINITY => (b.flags & !NEGATIVE_INFINITY) | POSITIVE_INFINITY,
            _ => b.flags,
        };
        CmTime { value: -b.value, flags, ..b }
    } else {
        b
    };
    let indefinite = CmTime { value: 0, timescale: 0, flags: VALID | INDEFINITE, epoch: 0 };
    if a.flags & INDEFINITE != 0 || b.flags & INDEFINITE != 0 {
        return indefinite;
    }
    let inf = |t: &CmTime| t.flags & (POSITIVE_INFINITY | NEGATIVE_INFINITY);
    match (inf(&a), inf(&b)) {
        (0, 0) => {}
        (x, y) if x != 0 && y != 0 && x != y => return indefinite,
        (x, _) if x != 0 => return a,
        _ => return b,
    }
    if a.timescale <= 0 || b.timescale <= 0 {
        return CmTime::INVALID;
    }
    let ts = common_timescale(a.timescale, b.timescale);
    let x = a.convert_scale(ts, 0);
    let y = b.convert_scale(ts, 0);
    CmTime { value: x.value + y.value, timescale: ts, flags: VALID, epoch: a.epoch }
}

pub fn describe(t: &CmTime) -> String {
    if !t.is_valid() {
        "{INVALID}".to_string()
    } else if t.flags & INDEFINITE != 0 {
        "{INDEFINITE}".to_string()
    } else if t.flags & POSITIVE_INFINITY != 0 {
        "{+INFINITY}".to_string()
    } else if t.flags & NEGATIVE_INFINITY != 0 {
        "{-INFINITY}".to_string()
    } else {
        format!("{{{}/{} = {:.3}}}", t.value, t.timescale, t.seconds())
    }
}

fn words(m: &Machine, first: usize, n: usize) -> Vec<u32> {
    (0..n).map(|i| crate::arg::<u32>(m, (first + i) as u32)).collect()
}

fn time_add(m: &mut Machine) {
    let dest = crate::arg::<u32>(m, 0);
    let w = words(m, 1, 12);
    let r = add(CmTime::from_words(&w[0..6]), CmTime::from_words(&w[6..12]), false);
    r.write(m, dest);
}

fn time_subtract(m: &mut Machine) {
    let dest = crate::arg::<u32>(m, 0);
    let w = words(m, 1, 12);
    let r = add(CmTime::from_words(&w[0..6]), CmTime::from_words(&w[6..12]), true);
    r.write(m, dest);
}

fn time_multiply(m: &mut Machine) {
    let dest = crate::arg::<u32>(m, 0);
    let w = words(m, 1, 7);
    let r = CmTime::from_words(&w[0..6]).multiply(w[6] as i32);
    r.write(m, dest);
}

fn time_convert_scale(m: &mut Machine) {
    let dest = crate::arg::<u32>(m, 0);
    let w = words(m, 1, 8);
    let r = CmTime::from_words(&w[0..6]).convert_scale(w[6] as i32, w[7]);
    r.write(m, dest);
}

fn range_contains_time(m: &mut Machine) {
    let w = words(m, 0, 18);
    let start = CmTime::from_words(&w[0..6]);
    let duration = CmTime::from_words(&w[6..12]);
    let t = CmTime::from_words(&w[12..18]);
    let end = add(start, duration, false);
    let r = start.is_valid() && duration.is_valid() && t.is_valid() && start.compare(&t).is_le() && t.compare(&end).is_lt();
    m.ret_bool(r);
}

fn range_get_end(m: &mut Machine) {
    let dest = crate::arg::<u32>(m, 0);
    let w = words(m, 1, 12);
    let r = add(CmTime::from_words(&w[0..6]), CmTime::from_words(&w[6..12]), false);
    r.write(m, dest);
}

fn time_copy_description(m: &mut Machine) {
    let w = words(m, 1, 6);
    let s = describe(&CmTime::from_words(&w));
    let r = new_string(m, &s);
    m.ret_u32(r);
}

fn time_block(m: &mut Machine, t: CmTime) -> GuestPtr {
    let p = m.alloc_static(24);
    t.write(m, p);
    p
}

fn k_time_invalid(m: &mut Machine) -> GuestPtr {
    time_block(m, CmTime::INVALID)
}

fn k_time_indefinite(m: &mut Machine) -> GuestPtr {
    time_block(m, CmTime { value: 0, timescale: 0, flags: VALID | INDEFINITE, epoch: 0 })
}

fn k_time_positive_infinity(m: &mut Machine) -> GuestPtr {
    time_block(m, CmTime { value: 0, timescale: 0, flags: VALID | POSITIVE_INFINITY, epoch: 0 })
}

fn k_time_negative_infinity(m: &mut Machine) -> GuestPtr {
    time_block(m, CmTime { value: 0, timescale: 0, flags: VALID | NEGATIVE_INFINITY, epoch: 0 })
}

fn k_timing_info_invalid(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(72);
    m.mem_mut().fill(p, 0, 72);
    p
}

pub fn string_cell(m: &mut Machine, v: &str) -> GuestPtr {
    let o = get_or_constant(m, v);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

macro_rules! strings {
    ($($f:ident => $v:expr),* $(,)?) => {
        $(fn $f(m: &mut Machine) -> GuestPtr { string_cell(m, $v) })*
    };
}

strings! {
    s_cv_width => "Width",
    s_cv_height => "Height",
    s_cv_iosurface => "IOSurfaceProperties",
    s_cv_bitmap_compat => "CGBitmapContextCompatibility",
    s_cv_image_compat => "CGImageCompatibility",
    s_cv_bytes_per_row_alignment => "BytesPerRowAlignment",
    s_cv_opengles_compat => "OpenGLESCompatibility",
    s_cv_metal_compat => "MetalCompatibility",
}

pub fn host_time(m: &Machine) -> CmTime {
    CmTime::new((m.now_seconds() * 1e9) as i64, 1_000_000_000)
}

fn format_class(m: &Machine) -> objc::Class {
    objc::class_named(m, "CMFormatDescription")
}

fn new_video_format(m: &mut Machine, width: i32, height: i32) -> Id {
    new_video_format_of(m, BGRA, width, height)
}

pub fn new_video_format_of(m: &mut Machine, subtype: u32, width: i32, height: i32) -> Id {
    let f = alloc_object(m, format_class(m));
    m.objc.set_host(f, FormatData { media: MEDIA_VIDEO, subtype, width, height, asbd: 0, layout: 0, layout_size: 0, extensions: NIL, richest: 0 });
    f
}

pub fn new_audio_format_of(m: &mut Machine, asbd: Asbd) -> Id {
    let a = m.heap.alloc(40);
    asbd.write(m, a);
    let f = alloc_object(m, format_class(m));
    m.objc.set_host(f, FormatData { media: MEDIA_AUDIO, subtype: asbd.format, width: 0, height: 0, asbd: a, layout: 0, layout_size: 0, extensions: NIL, richest: 0 });
    f
}

pub fn format_data(m: &Machine, f: Id) -> Option<&FormatData> {
    m.objc.host::<FormatData>(f)
}

pub fn audio_format(m: &Machine, f: Id) -> Option<Asbd> {
    let d = format_data(m, f)?;
    (d.media == MEDIA_AUDIO && d.asbd != 0).then(|| Asbd::read(m, d.asbd))
}

pub fn video_size(m: &Machine, f: Id) -> Option<(i32, i32)> {
    let d = format_data(m, f)?;
    (d.media == MEDIA_VIDEO).then_some((d.width, d.height))
}

fn new_sample(m: &mut Machine, image: Id, format: Id, timing: Vec<Timing>, samples: u32, ready: bool) -> Id {
    let image = if image != NIL { objc::retain(m, image) } else { NIL };
    let format = if format != NIL { objc::retain(m, format) } else { NIL };
    let sb = alloc_object(m, objc::class_named(m, "CMSampleBuffer"));
    m.objc.set_host(sb, SampleBufferData { image, format, timing, samples, audio: Vec::new(), ready, valid: true, jpeg: false });
    sb
}

pub fn new_image_sample(m: &mut Machine, pb: Id, pts: CmTime) -> Id {
    let (_, w, h, _) = super::capture::pixel_buffer(m, pb);
    let format = new_video_format(m, w as i32, h as i32);
    let timing = vec![Timing { duration: CmTime::INVALID, pts, dts: CmTime::INVALID }];
    let sb = new_sample(m, pb, format, timing, 1, true);
    objc::release(m, format);
    sb
}

pub fn mark_jpeg(m: &mut Machine, sb: Id) {
    sample_mut(m, sb).jpeg = true;
}

pub fn is_jpeg(m: &Machine, sb: Id) -> bool {
    m.objc.host::<SampleBufferData>(sb).is_some_and(|d| d.jpeg)
}

pub fn sample(m: &Machine, sb: Id) -> &SampleBufferData {
    match m.objc.host::<SampleBufferData>(sb) {
        Some(d) => d,
        None => m.crash(&format!("CMSampleBuffer function called on {sb:#x}, which is not a sample buffer")),
    }
}

fn sample_mut(m: &mut Machine, sb: Id) -> &mut SampleBufferData {
    if m.objc.host::<SampleBufferData>(sb).is_none() {
        m.crash(&format!("CMSampleBuffer function called on {sb:#x}, which is not a sample buffer"));
    }
    m.objc.host_mut::<SampleBufferData>(sb).expect("sample buffer")
}

pub fn presentation_time(m: &Machine, sb: Id) -> CmTime {
    sample(m, sb).timing.first().map(|t| t.pts).unwrap_or(CmTime::INVALID)
}

pub fn sample_duration(m: &Machine, sb: Id) -> CmTime {
    let d = sample(m, sb);
    match d.timing.as_slice() {
        [] => CmTime::INVALID,
        [t] if t.duration.is_numeric() => CmTime { value: t.duration.value * d.samples as i64, ..t.duration },
        [t] => t.duration,
        all => all.iter().skip(1).fold(all[0].duration, |acc, t| add(acc, t.duration, false)),
    }
}

fn sample_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((image, format)) = m.objc.host::<SampleBufferData>(this).map(|d| (d.image, d.format)) {
        objc::release(m, image);
        objc::release(m, format);
    }
    if let Some(b) = m.fw.coremedia.blocks.remove(&this) {
        objc::release(m, b);
    }
    if let Some(p) = crate::uikit::ext_take::<PacketDescriptions>(m, this).filter(|p| p.guest != 0) {
        m.heap.free(p.guest);
    }
    crate::uikit::ext_take::<ReadyCallback>(m, this);
    drop_attachments(m, this);
    let arr = crate::uikit::ext_take::<SampleAttachments>(m, this).map(|a| a.array).unwrap_or(NIL);
    if arr != NIL {
        objc::release(m, arr);
    }
    objc::free_object(m, this);
}

fn format_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((asbd, layout, extensions, richest)) = format_data(m, this).map(|d| (d.asbd, d.layout, d.extensions, d.richest)) {
        for p in [asbd, layout, richest] {
            if p != 0 {
                m.heap.free(p);
            }
        }
        objc::release(m, extensions);
    }
    objc::free_object(m, this);
}

pub fn new_audio_sample(m: &mut Machine, asbd: Asbd, buffers: Vec<Vec<u8>>, frames: u32, pts: CmTime) -> Id {
    let a = m.heap.alloc(40);
    asbd.write(m, a);
    let format = alloc_object(m, format_class(m));
    m.objc.set_host(format, FormatData { media: MEDIA_AUDIO, subtype: asbd.format, width: 0, height: 0, asbd: a, layout: 0, layout_size: 0, extensions: NIL, richest: 0 });
    let rate = (asbd.rate.round() as i32).max(1);
    let timing = vec![Timing { duration: CmTime::new(1, rate), pts, dts: pts }];
    let sb = new_sample(m, NIL, format, timing, frames, true);
    objc::release(m, format);
    sample_mut(m, sb).audio = buffers;
    sb
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BlockData {
    pub data: GuestPtr,
    pub len: u32,
}

fn block_class(m: &Machine) -> objc::Class {
    objc::class_named(m, "CMBlockBuffer")
}

fn new_block(m: &mut Machine, bytes: &[u8]) -> Id {
    let data = m.heap.alloc((bytes.len() as u32).max(4));
    m.mem_mut().write_bytes(data, bytes);
    let b = alloc_object(m, block_class(m));
    m.objc.set_host(b, BlockData { data, len: bytes.len() as u32 });
    b
}

fn block(m: &Machine, b: Id) -> (GuestPtr, u32) {
    match m.objc.host::<BlockData>(b) {
        Some(d) => (d.data, d.len),
        None => m.crash(&format!("CMBlockBuffer function called on {b:#x}, which is not a block buffer")),
    }
}

fn sample_block(m: &mut Machine, sb: Id) -> Id {
    if let Some(b) = m.fw.coremedia.blocks.get(&sb).copied() {
        return b;
    }
    if sample(m, sb).audio.is_empty() {
        return NIL;
    }
    let bytes: Vec<u8> = sample(m, sb).audio.concat();
    let b = new_block(m, &bytes);
    m.fw.coremedia.blocks.insert(sb, b);
    b
}

fn block_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(p) = m.objc.host::<BlockData>(this).map(|d| d.data) {
        m.heap.free(p);
    }
    objc::free_object(m, this);
}

fn get_total_sample_size(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r: usize = sample(m, sb).audio.iter().map(|b| b.len()).sum();
    m.ret_u32(r as u32);
}

fn get_sample_size(m: &mut Machine) {
    let (sb, index): (Id, u32) = m.args();
    if let Some(p) = crate::uikit::ext_get::<PacketDescriptions>(m, sb) {
        let r = p.packets.get(index as usize).map(|k| k.2).unwrap_or(0);
        m.ret_u32(r);
        return;
    }
    let d = sample(m, sb);
    let total: usize = d.audio.iter().map(|b| b.len()).sum();
    let r = if d.audio.is_empty() || index >= d.samples { 0 } else { total as u32 / d.samples.max(1) };
    m.ret_u32(r);
}

fn get_data_buffer(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = sample_block(m, sb);
    m.ret_u32(r);
}

fn get_audio_buffer_list(m: &mut Machine) {
    let (sb, size_needed, list, list_size, _alloc, _mem_alloc, _flags, block_out): (Id, GuestPtr, GuestPtr, u32, u32, u32, u32, GuestPtr) = m.args();
    let format = sample(m, sb).format;
    let Some(f) = audio_format(m, format) else {
        m.ret_i32(ERR_INVALID_MEDIA_TYPE);
        return;
    };
    let sizes: Vec<u32> = sample(m, sb).audio.iter().map(|b| b.len() as u32).collect();
    let needed = 4 + 12 * sizes.len().max(1) as u32;
    if size_needed != 0 {
        m.mem_mut().write_u32(size_needed, needed);
    }
    if list == 0 && block_out == 0 {
        m.ret_i32(0);
        return;
    }
    if sizes.is_empty() {
        m.ret_i32(-12731);
        return;
    }
    if list != 0 && list_size < needed {
        m.ret_i32(-12737);
        return;
    }
    let b = sample_block(m, sb);
    let (base, _) = block(m, b);
    if list != 0 {
        let channels = if sizes.len() > 1 { 1 } else { f.channels };
        m.mem_mut().write_u32(list, sizes.len() as u32);
        let mut offset = 0;
        for (i, size) in sizes.iter().enumerate() {
            let e = list + 4 + i as u32 * 12;
            m.mem_mut().write_u32(e, channels);
            m.mem_mut().write_u32(e + 4, *size);
            m.mem_mut().write_u32(e + 8, base + offset);
            offset += size;
        }
    }
    if block_out != 0 {
        let b = objc::retain(m, b);
        m.mem_mut().write_u32(block_out, b);
    }
    m.ret_i32(0);
}

fn block_create_empty(m: &mut Machine) {
    let (_alloc, _capacity, _flags, out): (GuestPtr, u32, u32, GuestPtr) = m.args();
    if out == 0 {
        m.ret_i32(-12702);
        return;
    }
    let b = new_block(m, &[]);
    m.mem_mut().write_u32(out, b);
    m.ret_i32(0);
}

fn block_create_with_memory_block(m: &mut Machine) {
    let (_alloc, mem, block_len, allocator, _source, offset, data_len, _flags, out): (GuestPtr, GuestPtr, u32, GuestPtr, GuestPtr, u32, u32, u32, GuestPtr) = m.args();
    if out == 0 || offset.saturating_add(data_len) > block_len {
        m.ret_i32(-12702);
        return;
    }
    let b = new_block(m, &[]);
    m.mem_mut().write_u32(out, b);
    append_memory(m, b, mem, allocator, offset, data_len);
}

fn block_create_contiguous(m: &mut Machine) {
    let (_alloc, src, _block_alloc, _source, offset, data_len, _flags, out): (GuestPtr, Id, GuestPtr, GuestPtr, u32, u32, u32, GuestPtr) = m.args();
    if src == NIL || out == 0 {
        m.ret_i32(-12702);
        return;
    }
    let (data, len) = block(m, src);
    let end = if data_len == 0 { len } else { offset.saturating_add(data_len) };
    if offset > len || end > len {
        m.ret_i32(-12702);
        return;
    }
    let bytes = m.mem().bytes(data + offset, end - offset).to_vec();
    let b = new_block(m, &bytes);
    m.mem_mut().write_u32(out, b);
    m.ret_i32(0);
}

fn block_append_memory_block(m: &mut Machine) {
    let (b, mem, block_len, allocator, _source, offset, data_len, _flags): (Id, GuestPtr, u32, GuestPtr, GuestPtr, u32, u32, u32) = m.args();
    if b == NIL || offset.saturating_add(data_len) > block_len {
        m.ret_i32(-12702);
        return;
    }
    append_memory(m, b, mem, allocator, offset, data_len);
}

fn append_memory(m: &mut Machine, b: Id, mem: GuestPtr, allocator: GuestPtr, offset: u32, data_len: u32) {
    let added = if mem == 0 { vec![0u8; data_len as usize] } else { m.mem().bytes(mem + offset, data_len).to_vec() };
    let (old, len) = block(m, b);
    let mut bytes = m.mem().bytes(old, len).to_vec();
    bytes.extend_from_slice(&added);
    let data = m.heap.alloc((bytes.len() as u32).max(4));
    m.mem_mut().write_bytes(data, &bytes);
    m.heap.free(old);
    m.objc.set_host(b, BlockData { data, len: bytes.len() as u32 });
    let null_allocator = crate::dyld::lookup_existing(m, "_kCFAllocatorNull").map(|p| m.mem().read_u32(p)).unwrap_or(u32::MAX);
    if mem != 0 && allocator != null_allocator {
        crate::dyld::tail_call(m, "_free", &[mem]);
        return;
    }
    m.ret_i32(0);
}

#[derive(serde::Serialize, serde::Deserialize)]
struct TimebaseData {
    rate: f64,
    anchor_time: f64,
    anchor_clock: f64,
    #[serde(default)]
    timers: Vec<TimebaseTimer>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct TimebaseTimer {
    source: GuestPtr,
    fire: Option<f64>,
    armed: bool,
}

const ERR_TIMEBASE_MISSING_PARAMETER: i32 = -12748;
const ERR_TIMEBASE_INVALID_PARAMETER: i32 = -12749;

fn refresh_timebase_timers(m: &mut Machine, t: Id) {
    let Some(cur) = timebase_seconds(m, t) else { return };
    let Some((rate, timers)) = m.objc.host::<TimebaseData>(t).map(|d| (d.rate, d.timers.clone())) else { return };
    let now = crate::clock::now();
    let mut updated = Vec::with_capacity(timers.len());
    for mut timer in timers {
        if timer.armed && crate::libc::dispatch::timer_next_fire(m, timer.source).is_none() {
            timer.fire = None;
        }
        let deadline = match timer.fire {
            Some(f) if rate != 0.0 => Some(now + ((f - cur) / rate).max(0.0)).filter(|d| d.is_finite()),
            _ => None,
        };
        crate::libc::dispatch::set_one_shot_timer(m, timer.source, deadline);
        timer.armed = deadline.is_some();
        updated.push(timer);
    }
    if let Some(d) = m.objc.host_mut::<TimebaseData>(t) {
        d.timers = updated;
    }
}

fn timebase_add_timer_source(m: &mut Machine) {
    let (t, source): (Id, GuestPtr) = m.args();
    if t == NIL || source == 0 || m.objc.host::<TimebaseData>(t).is_none() {
        m.ret_i32(ERR_TIMEBASE_MISSING_PARAMETER);
        return;
    }
    if !crate::libc::dispatch::is_timer_source(m, source) {
        m.ret_i32(ERR_TIMEBASE_INVALID_PARAMETER);
        return;
    }
    let present = m.objc.host::<TimebaseData>(t).is_some_and(|d| d.timers.iter().any(|x| x.source == source));
    if !present {
        crate::libc::dispatch::retain_obj(m, source);
        crate::libc::dispatch::set_one_shot_timer(m, source, None);
        if let Some(d) = m.objc.host_mut::<TimebaseData>(t) {
            d.timers.push(TimebaseTimer { source, fire: None, armed: false });
        }
    }
    m.ret_i32(0);
}

fn timebase_remove_timer_source(m: &mut Machine) {
    let (t, source): (Id, GuestPtr) = m.args();
    if t == NIL || source == 0 || m.objc.host::<TimebaseData>(t).is_none() {
        m.ret_i32(ERR_TIMEBASE_MISSING_PARAMETER);
        return;
    }
    let removed = m.objc.host_mut::<TimebaseData>(t).map(|d| {
        let before = d.timers.len();
        d.timers.retain(|x| x.source != source);
        before != d.timers.len()
    });
    if removed == Some(true) {
        crate::libc::dispatch::set_one_shot_timer(m, source, None);
        crate::libc::dispatch::release_obj(m, source);
    }
    m.ret_i32(0);
}

fn timebase_set_timer_next_fire_time(m: &mut Machine) {
    let (t, source, value, timescale, flags, epoch, _options): (Id, GuestPtr, i64, i32, u32, i64, u32) = m.args();
    if t == NIL || source == 0 || m.objc.host::<TimebaseData>(t).is_none() {
        m.ret_i32(ERR_TIMEBASE_MISSING_PARAMETER);
        return;
    }
    let time = CmTime { value, timescale, flags, epoch };
    let fire = if time.flags & VALID == 0 {
        None
    } else if time.flags & POSITIVE_INFINITY != 0 {
        Some(f64::MAX)
    } else if time.flags & NEGATIVE_INFINITY != 0 {
        Some(f64::MIN)
    } else if time.is_numeric() {
        Some(time.seconds())
    } else {
        None
    };
    let Some(fire) = fire else {
        m.ret_i32(ERR_TIMEBASE_INVALID_PARAMETER);
        return;
    };
    let found = m.objc.host_mut::<TimebaseData>(t).and_then(|d| d.timers.iter_mut().find(|x| x.source == source)).map(|x| {
        x.fire = Some(fire);
        x.armed = false;
    });
    if found.is_none() {
        m.ret_i32(ERR_TIMEBASE_INVALID_PARAMETER);
        return;
    }
    refresh_timebase_timers(m, t);
    m.ret_i32(0);
}

fn timebase_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let timers = m.objc.host::<TimebaseData>(this).map(|d| d.timers.clone()).unwrap_or_default();
    for timer in timers {
        crate::libc::dispatch::set_one_shot_timer(m, timer.source, None);
        crate::libc::dispatch::release_obj(m, timer.source);
    }
    objc::free_object(m, this);
}

fn host_clock(m: &mut Machine) -> Id {
    if m.fw.coremedia.host_clock == NIL {
        let cls = objc::class_named(m, "CMClock");
        let c = alloc_object(m, cls);
        m.fw.coremedia.host_clock = c;
    }
    m.fw.coremedia.host_clock
}

fn clock_get_host_time_clock(m: &mut Machine) {
    let r = host_clock(m);
    m.ret_u32(r);
}

fn audio_clock_create(m: &mut Machine) {
    let (_alloc, out): (GuestPtr, GuestPtr) = m.args();
    if out == 0 {
        m.ret_i32(-12745);
        return;
    }
    let c = host_clock(m);
    let c = objc::retain(m, c);
    m.mem_mut().write_u32(out, c);
    m.ret_i32(0);
}

fn timebase_create_with_master_clock(m: &mut Machine) {
    let (_alloc, clock, out): (GuestPtr, Id, GuestPtr) = m.args();
    if clock == NIL || out == 0 {
        m.ret_i32(-12756);
        return;
    }
    let cls = objc::class_named(m, "CMTimebase");
    let t = alloc_object(m, cls);
    let now = crate::clock::now();
    m.objc.set_host(t, TimebaseData { rate: 0.0, anchor_time: 0.0, anchor_clock: now, timers: Vec::new() });
    m.mem_mut().write_u32(out, t);
    m.ret_i32(0);
}

fn timebase_seconds(m: &Machine, t: Id) -> Option<f64> {
    let d = m.objc.host::<TimebaseData>(t)?;
    Some(d.anchor_time + (crate::clock::now() - d.anchor_clock) * d.rate)
}

fn timebase_get_time(m: &mut Machine) {
    let (dest, (t,)): (GuestPtr, (Id,)) = m.args_stret();
    let time = match timebase_seconds(m, t) {
        Some(s) => CmTime::new((s * 1e9).round() as i64, 1_000_000_000),
        None => CmTime::INVALID,
    };
    time.write(m, dest);
}

fn timebase_set_time(m: &mut Machine) {
    let (t, value, timescale, flags, epoch): (Id, i64, i32, u32, i64) = m.args();
    let time = CmTime { value, timescale, flags, epoch };
    if !time.is_numeric() || m.objc.host::<TimebaseData>(t).is_none() {
        m.ret_i32(-12756);
        return;
    }
    let now = crate::clock::now();
    if let Some(d) = m.objc.host_mut::<TimebaseData>(t) {
        d.anchor_time = time.seconds();
        d.anchor_clock = now;
    }
    refresh_timebase_timers(m, t);
    m.ret_i32(0);
}

fn timebase_set_rate(m: &mut Machine) {
    let (t, rate): (Id, f64) = m.args();
    let Some(current) = timebase_seconds(m, t) else {
        m.ret_i32(-12756);
        return;
    };
    let now = crate::clock::now();
    if let Some(d) = m.objc.host_mut::<TimebaseData>(t) {
        d.rate = rate;
        d.anchor_time = current;
        d.anchor_clock = now;
    }
    refresh_timebase_timers(m, t);
    m.ret_i32(0);
}

fn timebase_get_rate(m: &mut Machine) {
    let (t,): (Id,) = m.args();
    let r = m.objc.host::<TimebaseData>(t).map(|d| d.rate).unwrap_or(0.0);
    m.ret_f64(r);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SampleAttachments {
    array: Id,
}

fn get_sample_attachments_array(m: &mut Machine) {
    let (sb, create): (Id, u32) = m.args();
    if sb == NIL {
        m.ret_u32(NIL);
        return;
    }
    let existing = crate::uikit::ext_get::<SampleAttachments>(m, sb).map(|a| a.array).unwrap_or(NIL);
    if existing != NIL || create & 0xff == 0 {
        m.ret_u32(existing);
        return;
    }
    let n = sample_mut(m, sb).timing.len().max(1);
    let dicts: Vec<Id> = (0..n).map(|_| objc::msg_class(m, "NSMutableDictionary", "new", &[])).collect();
    let a = crate::foundation::array::new_array(m, &dicts);
    for d in dicts {
        objc::release(m, d);
    }
    crate::uikit::ext::<SampleAttachments>(m, sb).array = a;
    m.ret_u32(a);
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PacketDescriptions {
    packets: Vec<(i64, u32, u32)>,
    guest: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ReadyCallback {
    callback: GuestPtr,
    refcon: GuestPtr,
}

const PACKET_DESCRIPTION_SIZE: u32 = 16;

fn read_packet_descriptions(m: &Machine, p: GuestPtr, count: u32) -> Vec<(i64, u32, u32)> {
    (0..count)
        .map(|i| {
            let e = p + i * PACKET_DESCRIPTION_SIZE;
            let mem = m.mem();
            ((mem.read_u32(e) as u64 | ((mem.read_u32(e + 4) as u64) << 32)) as i64, mem.read_u32(e + 8), mem.read_u32(e + 12))
        })
        .collect()
}

fn packet_descriptions_ptr(m: &mut Machine, sb: Id) -> (GuestPtr, u32) {
    let Some((packets, guest)) = crate::uikit::ext_get::<PacketDescriptions>(m, sb).map(|p| (p.packets.clone(), p.guest)) else {
        return (0, 0);
    };
    let size = packets.len() as u32 * PACKET_DESCRIPTION_SIZE;
    if guest != 0 || packets.is_empty() {
        return (guest, size);
    }
    let guest = m.heap.alloc(size);
    for (i, (start, frames, bytes)) in packets.iter().enumerate() {
        let e = guest + i as u32 * PACKET_DESCRIPTION_SIZE;
        let mem = m.mem_mut();
        mem.write_u32(e, *start as u64 as u32);
        mem.write_u32(e + 4, (*start as u64 >> 32) as u32);
        mem.write_u32(e + 8, *frames);
        mem.write_u32(e + 12, *bytes);
    }
    crate::uikit::ext::<PacketDescriptions>(m, sb).guest = guest;
    (guest, size)
}

fn get_audio_packet_descriptions_ptr(m: &mut Machine) {
    let (sb, out, size): (Id, GuestPtr, GuestPtr) = m.args();
    if sb == NIL {
        m.ret_i32(-12731);
        return;
    }
    let (ptr, len) = packet_descriptions_ptr(m, sb);
    if out != 0 {
        m.mem_mut().write_u32(out, ptr);
    }
    if size != 0 {
        m.mem_mut().write_u32(size, len);
    }
    m.ret_i32(0);
}

const NON_INTERLEAVED: u32 = 1 << 5;
const ERR_BUFFER_NOT_READY: i32 = -12733;

fn audio_sample_create_with_packets(m: &mut Machine) {
    let data: Id = crate::arg(m, 1);
    let ready: bool = crate::arg(m, 2);
    let callback: GuestPtr = crate::arg(m, 3);
    let refcon: GuestPtr = crate::arg(m, 4);
    let format: Id = crate::arg(m, 5);
    let samples: i32 = crate::arg(m, 6);
    let pts = CmTime::from_words(&(8..14).map(|i| crate::arg::<u32>(m, i)).collect::<Vec<u32>>());
    let packets: GuestPtr = crate::arg(m, 14);
    let out: GuestPtr = crate::arg(m, 15);
    if out == 0 || format == NIL || samples <= 0 || (ready && data == NIL) {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let Some(f) = audio_format(m, format) else {
        m.ret_i32(ERR_INVALID_MEDIA_TYPE);
        return;
    };
    let constant = f.bytes_per_packet != 0 && f.frames_per_packet != 0;
    if !constant && packets == 0 {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let descriptions = if packets == 0 { Vec::new() } else { read_packet_descriptions(m, packets, samples as u32) };
    let rate = (f.rate.round() as i32).max(1);
    let frames = if f.frames_per_packet != 0 { f.frames_per_packet } else { descriptions.first().map(|d| d.1).unwrap_or(0).max(1) };
    let timing = vec![Timing { duration: CmTime::new(frames as i64, rate), pts, dts: pts }];
    let sb = new_sample(m, NIL, format, timing, samples as u32, ready);
    if data != NIL {
        let (ptr, len) = block(m, data);
        let bytes = m.mem().bytes(ptr, len).to_vec();
        let channels = f.channels.max(1) as usize;
        sample_mut(m, sb).audio = if f.flags & NON_INTERLEAVED != 0 && channels > 1 { bytes.chunks(bytes.len().div_ceil(channels).max(1)).map(|c| c.to_vec()).collect() } else { vec![bytes] };
        let data = objc::retain(m, data);
        m.fw.coremedia.blocks.insert(sb, data);
    }
    if !descriptions.is_empty() {
        crate::uikit::ext::<PacketDescriptions>(m, sb).packets = descriptions;
    }
    if !ready && callback != 0 {
        *crate::uikit::ext::<ReadyCallback>(m, sb) = ReadyCallback { callback, refcon };
    }
    m.mem_mut().write_u32(out, sb);
    m.ret_i32(0);
}

fn make_data_ready(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    if sb == NIL {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    if sample(m, sb).ready {
        m.ret_i32(0);
        return;
    }
    let Some(cb) = crate::uikit::ext_get::<ReadyCallback>(m, sb).map(|c| (c.callback, c.refcon)) else {
        m.ret_i32(ERR_BUFFER_NOT_READY);
        return;
    };
    let status = m.call_guest(cb.0, &[sb, cb.1]).0 as i32;
    if status == 0 {
        sample_mut(m, sb).ready = true;
        crate::uikit::ext_take::<ReadyCallback>(m, sb);
    }
    m.ret_i32(status);
}

fn block_get_data_length(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let r = if b == NIL { 0 } else { block(m, b).1 };
    m.ret_u32(r);
}

fn block_is_empty(m: &mut Machine) {
    let (b,): (Id,) = m.args();
    let r = b == NIL || block(m, b).1 == 0;
    m.ret_bool(r);
}

fn block_copy_data_bytes(m: &mut Machine) {
    let (b, offset, length, dest): (Id, u32, u32, GuestPtr) = m.args();
    if b == NIL || dest == 0 {
        m.ret_i32(-12702);
        return;
    }
    let (data, len) = block(m, b);
    if offset.checked_add(length).is_none_or(|end| end > len) {
        m.ret_i32(-12706);
        return;
    }
    let bytes = m.mem().bytes(data + offset, length).to_vec();
    m.mem_mut().write_bytes(dest, &bytes);
    m.ret_i32(0);
}

fn block_get_data_pointer(m: &mut Machine) {
    let (b, offset, length_at_offset, total_length, pointer): (Id, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if b == NIL {
        m.ret_i32(-12702);
        return;
    }
    let (data, len) = block(m, b);
    if offset > len {
        m.ret_i32(-12706);
        return;
    }
    if length_at_offset != 0 {
        m.mem_mut().write_u32(length_at_offset, len - offset);
    }
    if total_length != 0 {
        m.mem_mut().write_u32(total_length, len);
    }
    if pointer != 0 {
        m.mem_mut().write_u32(pointer, data + offset);
    }
    m.ret_i32(0);
}

fn block_is_range_contiguous(m: &mut Machine) {
    let (b, offset, length): (Id, u32, u32) = m.args();
    let r = b != NIL && {
        let (_, len) = block(m, b);
        let length = if length == 0 { len.saturating_sub(offset) } else { length };
        offset < len && offset.checked_add(length).is_some_and(|end| end <= len)
    };
    m.ret_bool(r);
}

fn get_image_buffer(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = sample(m, sb).image;
    m.ret_u32(r);
}

fn get_presentation_time(m: &mut Machine) {
    let (dest, (sb,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = presentation_time(m, sb);
    t.write(m, dest);
}

fn get_decode_time(m: &mut Machine) {
    let (dest, (sb,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = sample(m, sb).timing.first().map(|t| t.dts).unwrap_or(CmTime::INVALID);
    t.write(m, dest);
}

fn get_duration(m: &mut Machine) {
    let (dest, (sb,)): (GuestPtr, (Id,)) = m.args_stret();
    let t = sample_duration(m, sb);
    t.write(m, dest);
}

fn get_num_samples(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = sample(m, sb).samples;
    m.ret_u32(r);
}

fn get_timing_info(m: &mut Machine) {
    let (sb, index, out): (Id, u32, GuestPtr) = m.args();
    let d = sample(m, sb);
    let r = match d.timing.as_slice() {
        [] => Err(ERR_NO_TIMING),
        [t] if index < d.samples.max(1) => {
            let mut x = *t;
            if index > 0 && t.duration.is_numeric() {
                let step = CmTime { value: t.duration.value * index as i64, ..t.duration };
                x.pts = add(t.pts, step, false);
                if t.dts.is_valid() {
                    x.dts = add(t.dts, step, false);
                }
            }
            Ok(x)
        }
        all if (index as usize) < all.len() && all.len() > 1 => Ok(all[index as usize]),
        _ => Err(ERR_INDEX_OUT_OF_RANGE),
    };
    match r {
        Ok(t) => {
            if out != 0 {
                t.write(m, out);
            }
            m.ret_i32(0);
        }
        Err(e) => m.ret_i32(e),
    }
}

fn get_timing_info_array(m: &mut Machine) {
    let (sb, count, out, needed): (Id, u32, GuestPtr, GuestPtr) = m.args();
    let timing = sample(m, sb).timing.clone();
    if timing.is_empty() {
        m.ret_i32(ERR_NO_TIMING);
        return;
    }
    if needed != 0 {
        m.mem_mut().write_u32(needed, timing.len() as u32);
    }
    if out != 0 {
        if (count as usize) < timing.len() {
            m.ret_i32(-12737);
            return;
        }
        for (i, t) in timing.iter().enumerate() {
            t.write(m, out + i as u32 * 72);
        }
    }
    m.ret_i32(0);
}

fn get_format_description(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = sample(m, sb).format;
    m.ret_u32(r);
}

fn is_valid(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = sample(m, sb).valid;
    m.ret_bool(r);
}

fn invalidate(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let d = sample_mut(m, sb);
    let was = std::mem::replace(&mut d.valid, false);
    m.ret_i32(if was { 0 } else { -12744 });
}

fn data_is_ready(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    let r = sample(m, sb).ready;
    m.ret_bool(r);
}

fn set_data_ready(m: &mut Machine) {
    let (sb,): (Id,) = m.args();
    sample_mut(m, sb).ready = true;
    m.ret_i32(0);
}

fn read_timings(m: &Machine, count: u32, array: GuestPtr) -> Vec<Timing> {
    if array == 0 {
        return Vec::new();
    }
    (0..count).map(|i| Timing::read(m, array + i * 72)).collect()
}

fn sample_create(m: &mut Machine) {
    let (_alloc, data, ready, callback, _refcon, format, samples, ntiming, timing, _nsizes, _sizes, out): (u32, Id, bool, GuestPtr, GuestPtr, Id, u32, u32, GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if data != NIL {
        m.crash("CMSampleBufferCreate with a CMBlockBuffer is not implemented yet");
    }
    if callback != 0 && !ready {
        m.crash("CMSampleBufferCreate with a make-data-ready callback is not implemented yet");
    }
    if out == 0 || (format == NIL && samples > 0) {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let timing = read_timings(m, ntiming, timing);
    let sb = new_sample(m, NIL, format, timing, samples, ready);
    m.mem_mut().write_u32(out, sb);
    m.ret_i32(0);
}

fn sample_create_for_image(m: &mut Machine) {
    let (_alloc, image, ready, callback, _refcon, format, timing, out): (u32, Id, bool, GuestPtr, GuestPtr, Id, GuestPtr, GuestPtr) = m.args();
    if callback != 0 && !ready {
        m.crash("CMSampleBufferCreateForImageBuffer with a make-data-ready callback is not implemented yet");
    }
    if image == NIL || format == NIL || timing == 0 || out == 0 {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let (_, w, h, _) = super::capture::pixel_buffer(m, image);
    if video_size(m, format) != Some((w as i32, h as i32)) {
        m.ret_i32(ERR_INVALID_MEDIA_TYPE);
        return;
    }
    let t = Timing::read(m, timing);
    let sb = new_sample(m, image, format, vec![t], 1, ready);
    m.mem_mut().write_u32(out, sb);
    m.ret_i32(0);
}

fn copy_sample(m: &mut Machine, sb: Id, timing: Option<Vec<Timing>>) -> Id {
    let (image, format, old_timing, samples, audio, ready, jpeg) = {
        let d = sample(m, sb);
        (d.image, d.format, d.timing.clone(), d.samples, d.audio.clone(), d.ready, d.jpeg)
    };
    let c = new_sample(m, image, format, timing.unwrap_or(old_timing), samples, ready);
    let d = sample_mut(m, c);
    d.audio = audio;
    d.jpeg = jpeg;
    c
}

fn sample_create_copy(m: &mut Machine) {
    let (_alloc, sb, out): (u32, Id, GuestPtr) = m.args();
    if sb == NIL || out == 0 {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let c = copy_sample(m, sb, None);
    m.mem_mut().write_u32(out, c);
    m.ret_i32(0);
}

fn sample_create_copy_new_timing(m: &mut Machine) {
    let (_alloc, sb, ntiming, timing, out): (u32, Id, u32, GuestPtr, GuestPtr) = m.args();
    if sb == NIL || out == 0 {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let t = read_timings(m, ntiming, timing);
    let c = copy_sample(m, sb, Some(t));
    m.mem_mut().write_u32(out, c);
    m.ret_i32(0);
}

fn set_data_from_abl(m: &mut Machine) {
    let (sb, _alloc, _block_alloc, _flags, abl): (Id, u32, u32, u32, GuestPtr) = m.args();
    if abl == 0 {
        m.ret_i32(ERR_REQUIRED_PARAMETER);
        return;
    }
    let format = sample(m, sb).format;
    let Some(f) = audio_format(m, format) else {
        m.ret_i32(ERR_INVALID_MEDIA_TYPE);
        return;
    };
    if !sample(m, sb).audio.is_empty() {
        m.ret_i32(ERR_ALREADY_HAS_DATA);
        return;
    }
    let n = m.mem().read_u32(abl);
    let mut buffers = Vec::with_capacity(n as usize);
    for i in 0..n {
        let b = abl + 4 + i * 12;
        let size = m.mem().read_u32(b + 4);
        let data = m.mem().read_u32(b + 8);
        buffers.push(if data == 0 { vec![0; size as usize] } else { m.mem().bytes(data, size).to_vec() });
    }
    let frames = buffers.first().map(|b| b.len() as u32).unwrap_or(0) / f.bytes_per_frame.max(1);
    let d = sample_mut(m, sb);
    if d.samples != frames && f.frames_per_packet == 1 {
        m.ret_i32(-12742);
        return;
    }
    d.audio = buffers;
    m.ret_i32(0);
}

fn audio_format_create(m: &mut Machine) {
    let (_alloc, asbd, layout_size, layout, cookie_size, _cookie, ext, out): (u32, GuestPtr, u32, GuestPtr, u32, GuestPtr, Id, GuestPtr) = m.args();
    if asbd == 0 || out == 0 {
        m.ret_i32(ERR_FORMAT_INVALID);
        return;
    }
    if cookie_size != 0 {
        m.crash("CMAudioFormatDescriptionCreate with a magic cookie is not implemented yet");
    }
    let f = Asbd::read(m, asbd);
    let a = m.heap.alloc(40);
    f.write(m, a);
    let (lp, ls) = if layout != 0 && layout_size > 0 {
        let p = m.heap.alloc(layout_size);
        let bytes = m.mem().bytes(layout, layout_size).to_vec();
        m.mem_mut().write_bytes(p, &bytes);
        (p, layout_size)
    } else {
        (0, 0)
    };
    let extensions = if ext == NIL { NIL } else { objc::msg(m, ext, "copy", &[]) };
    let d = alloc_object(m, format_class(m));
    m.objc.set_host(d, FormatData { media: MEDIA_AUDIO, subtype: f.format, width: 0, height: 0, asbd: a, layout: lp, layout_size: ls, extensions, richest: 0 });
    m.mem_mut().write_u32(out, d);
    m.ret_i32(0);
}

fn audio_format_get_asbd(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = format_data(m, d).filter(|x| x.media == MEDIA_AUDIO).map(|x| x.asbd).unwrap_or(0);
    m.ret_u32(r);
}

fn audio_format_get_layout(m: &mut Machine) {
    let (d, size_out): (Id, GuestPtr) = m.args();
    let (p, s) = format_data(m, d).filter(|x| x.media == MEDIA_AUDIO).map(|x| (x.layout, x.layout_size)).unwrap_or((0, 0));
    if size_out != 0 {
        m.mem_mut().write_u32(size_out, s);
    }
    m.ret_u32(p);
}

const LAYOUT_TAG_MONO: u32 = (100 << 16) | 1;
const LAYOUT_TAG_STEREO: u32 = (101 << 16) | 2;
const LAYOUT_TAG_UNKNOWN: u32 = 0xFFFF_0000;

pub fn default_layout_tag(channels: u32) -> u32 {
    match channels {
        1 => LAYOUT_TAG_MONO,
        2 => LAYOUT_TAG_STEREO,
        n => LAYOUT_TAG_UNKNOWN | n,
    }
}

fn audio_format_richest(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let Some((asbd, layout, layout_size, richest)) = format_data(m, d).filter(|x| x.media == MEDIA_AUDIO && x.asbd != 0).map(|x| (x.asbd, x.layout, x.layout_size, x.richest)) else {
        m.ret_u32(0);
        return;
    };
    if richest != 0 {
        m.ret_u32(richest);
        return;
    }
    let f = Asbd::read(m, asbd);
    let tag = if layout != 0 && layout_size >= 4 { m.mem().read_u32(layout) } else { default_layout_tag(f.channels) };
    let p = m.heap.alloc(44);
    f.write(m, p);
    m.mem_mut().write_u32(p + 40, tag);
    if let Some(x) = m.objc.host_mut::<FormatData>(d) {
        x.richest = p;
    }
    m.ret_u32(p);
}

fn format_media_type(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = format_data(m, d).map(|x| x.media).unwrap_or(0);
    m.ret_u32(r);
}

fn format_get_extension(m: &mut Machine) {
    let (d, key): (Id, Id) = m.args();
    let ext = format_data(m, d).map(|x| x.extensions).unwrap_or(NIL);
    let r = if ext == NIL || key == NIL { NIL } else { objc::msg(m, ext, "objectForKey:", &[key]) };
    m.ret_u32(r);
}

fn format_media_subtype(m: &mut Machine) {
    let (d,): (Id,) = m.args();
    let r = format_data(m, d).map(|x| x.subtype).unwrap_or(0);
    m.ret_u32(r);
}

fn video_format_create_for_image(m: &mut Machine) {
    let (_alloc, image, out): (u32, Id, GuestPtr) = m.args();
    if image == NIL || out == 0 {
        m.ret_i32(ERR_FORMAT_INVALID);
        return;
    }
    let (_, w, h, _) = super::capture::pixel_buffer(m, image);
    let f = new_video_format(m, w as i32, h as i32);
    m.mem_mut().write_u32(out, f);
    m.ret_i32(0);
}

const ERR_BRIDGE_INVALID_PARAMETER: i32 = -12712;

fn video_format_create_from_h264(m: &mut Machine) {
    let (_alloc, count, pointers, sizes, nal_length, out): (u32, u32, GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    if count < 2 || pointers == 0 || sizes == 0 || out == 0 || ![1, 2, 4].contains(&nal_length) {
        m.ret_i32(ERR_FORMAT_INVALID);
        return;
    }
    let mut sets = Vec::with_capacity(count as usize);
    for i in 0..count {
        let p = m.mem().read_u32(pointers + i * 4);
        let n = m.mem().read_u32(sizes + i * 4);
        if p == 0 || n == 0 {
            m.ret_i32(ERR_FORMAT_INVALID);
            return;
        }
        sets.push(m.mem().bytes(p, n).to_vec());
    }
    let of_type = |t: u8| sets.iter().filter(|s| super::h264::nal_type(s) == Some(t)).map(|s| s.as_slice()).collect::<Vec<_>>();
    let (sps, pps, ext) = (of_type(super::h264::NAL_SPS), of_type(super::h264::NAL_PPS), of_type(super::h264::NAL_SPS_EXT));
    if sps.is_empty() || pps.is_empty() || sps.len() + pps.len() + ext.len() != sets.len() {
        m.ret_i32(ERR_BRIDGE_INVALID_PARAMETER);
        return;
    }
    let (Some(info), Some(avcc)) = (super::h264::parse_sps(sps[0]), super::h264::avc_config(&sps, &pps, &ext, nal_length as u32)) else {
        m.ret_i32(ERR_BRIDGE_INVALID_PARAMETER);
        return;
    };
    let atoms_key = get_or_constant(m, "SampleDescriptionExtensionAtoms");
    let avcc_key = get_or_constant(m, "avcC");
    let avcc_data = crate::foundation::data::new_data(m, &avcc);
    let atoms = crate::foundation::dictionary::new_dict(m, &[(avcc_key, avcc_data)]);
    objc::release(m, avcc_data);
    let extensions = crate::foundation::dictionary::new_dict(m, &[(atoms_key, atoms)]);
    objc::release(m, atoms);
    let f = new_video_format_of(m, u32::from_be_bytes(*b"avc1"), info.width as i32, info.height as i32);
    if let Some(d) = m.objc.host_mut::<FormatData>(f) {
        d.extensions = extensions;
    }
    m.mem_mut().write_u32(out, f);
    m.ret_i32(0);
}

fn video_presentation_dimensions(m: &mut Machine) {
    let (dest, (d, _aspect, _aperture)): (GuestPtr, (Id, u32, u32)) = m.args_stret();
    let (w, h) = video_size(m, d).unwrap_or((0, 0));
    m.mem_mut().write_f32(dest, w as f32);
    m.mem_mut().write_f32(dest + 4, h as f32);
}

fn video_format_dimensions(m: &mut Machine) {
    let (dest, (d,)): (GuestPtr, (Id,)) = m.args_stret();
    let (w, h) = video_size(m, d).unwrap_or((0, 0));
    m.mem_mut().write_u32(dest, w as u32);
    m.mem_mut().write_u32(dest + 4, h as u32);
}

fn video_format_clean_aperture(m: &mut Machine) {
    let (dest, (d, _top_left)): (GuestPtr, (Id, bool)) = m.args_stret();
    let (w, h) = video_size(m, d).unwrap_or((0, 0));
    m.ret_struct(dest, crate::uikit::geometry::Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 });
}

pub fn drop_attachments(m: &mut Machine, target: Id) {
    if let Some(list) = m.fw.coremedia.attachments.remove(&target) {
        for (k, v, _) in list {
            objc::release(m, k);
            objc::release(m, v);
        }
    }
}

fn keys_equal(m: &mut Machine, a: Id, b: Id) -> bool {
    a == b || objc::msg(m, a, "isEqual:", &[b]) & 0xff != 0
}

fn find_attachment(m: &mut Machine, target: Id, key: Id) -> Option<usize> {
    let keys: Vec<Id> = m.fw.coremedia.attachments.get(&target)?.iter().map(|e| e.0).collect();
    keys.into_iter().position(|k| keys_equal(m, k, key))
}

fn set_attachment(m: &mut Machine) {
    let (target, key, value, mode): (Id, Id, Id, u32) = m.args();
    if target == NIL || key == NIL {
        return;
    }
    let key = objc::msg(m, key, "copy", &[]);
    let value = objc::retain(m, value);
    let old = match find_attachment(m, target, key) {
        Some(i) => {
            let e = &mut m.fw.coremedia.attachments.get_mut(&target).expect("attachments")[i];
            Some(std::mem::replace(e, (key, value, mode)))
        }
        None => {
            m.fw.coremedia.attachments.entry(target).or_default().push((key, value, mode));
            None
        }
    };
    if let Some((k, v, _)) = old {
        objc::release(m, k);
        objc::release(m, v);
    }
}

fn get_attachment(m: &mut Machine) {
    let (target, key, mode_out): (Id, Id, GuestPtr) = m.args();
    let found = if target == NIL || key == NIL { None } else { find_attachment(m, target, key) };
    let r = match found.and_then(|i| m.fw.coremedia.attachments.get(&target).map(|l| (l[i].1, l[i].2))) {
        Some((v, mode)) => {
            if mode_out != 0 {
                m.mem_mut().write_u32(mode_out, mode);
            }
            v
        }
        None => NIL,
    };
    m.ret_u32(r);
}

fn remove_attachment(m: &mut Machine) {
    let (target, key): (Id, Id) = m.args();
    if target == NIL || key == NIL {
        return;
    }
    if let Some(i) = find_attachment(m, target, key) {
        let (k, v, _) = m.fw.coremedia.attachments.get_mut(&target).expect("attachments").remove(i);
        objc::release(m, k);
        objc::release(m, v);
    }
}

fn remove_all_attachments(m: &mut Machine) {
    let (target,): (Id,) = m.args();
    drop_attachments(m, target);
}

fn copy_dictionary_of_attachments(m: &mut Machine) {
    let (_alloc, target, mode): (u32, Id, u32) = m.args();
    let pairs: Vec<(Id, Id)> = m.fw.coremedia.attachments.get(&target).map(|l| l.iter().filter(|e| e.2 == mode).map(|e| (e.0, e.1)).collect()).unwrap_or_default();
    let r = if pairs.is_empty() { NIL } else { crate::foundation::dictionary::new_dict(m, &pairs) };
    m.ret_u32(r);
}

fn pixel_buffer_create_with_bytes(m: &mut Machine) {
    let (_alloc, w, h, fmt, base, bpr, release, refcon, _attrs, out): (u32, u32, u32, u32, GuestPtr, u32, GuestPtr, GuestPtr, Id, GuestPtr) = m.args();
    if fmt != BGRA {
        m.crash(&format!("CVPixelBufferCreateWithBytes with pixel format '{}' is not implemented yet (only kCVPixelFormatType_32BGRA is)", String::from_utf8_lossy(&fmt.to_be_bytes())));
    }
    if base == 0 || out == 0 || w == 0 || h == 0 || bpr < w * 4 {
        m.ret_i32(-6661);
        return;
    }
    let pb = super::capture::wrap_pixel_buffer(m, base, w, h, bpr, (release, refcon));
    m.mem_mut().write_u32(out, pb);
    m.ret_i32(0);
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct PoolData {
    pub width: u32,
    pub height: u32,
}

pub fn new_pool(m: &mut Machine, width: u32, height: u32) -> Id {
    let p = alloc_object(m, objc::class_named(m, "CVPixelBufferPool"));
    m.objc.set_host(p, PoolData { width, height });
    p
}

fn pool_create(m: &mut Machine) {
    let (_alloc, _pool_attrs, attrs, out): (u32, Id, Id, GuestPtr) = m.args();
    if attrs == NIL || out == 0 {
        m.ret_i32(-6661);
        return;
    }
    let num = |m: &mut Machine, k: &str| {
        let v = crate::foundation::dictionary::get_str(m, attrs, k);
        if v == NIL {
            None
        } else {
            crate::foundation::number::number_of(m, v).map(|n| n.as_i64())
        }
    };
    let (Some(w), Some(h)) = (num(m, "Width"), num(m, "Height")) else {
        m.ret_i32(-6661);
        return;
    };
    if let Some(f) = num(m, "PixelFormatType") {
        if f as u32 != BGRA {
            m.crash(&format!("CVPixelBufferPoolCreate with pixel format '{}' is not implemented yet (only kCVPixelFormatType_32BGRA is)", String::from_utf8_lossy(&(f as u32).to_be_bytes())));
        }
    }
    let p = new_pool(m, w as u32, h as u32);
    m.mem_mut().write_u32(out, p);
    m.ret_i32(0);
}

fn pool_create_pixel_buffer(m: &mut Machine) {
    let (_alloc, pool, out): (u32, Id, GuestPtr) = m.args();
    let Some((w, h)) = m.objc.host::<PoolData>(pool).map(|p| (p.width, p.height)) else {
        m.ret_i32(-6661);
        return;
    };
    if out == 0 {
        m.ret_i32(-6661);
        return;
    }
    let data = vec![0u8; (w * h * 4) as usize];
    let pb = super::capture::new_pixel_buffer(m, &data, w, h);
    m.mem_mut().write_u32(out, pb);
    m.ret_i32(0);
}

fn pool_release(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    if p != NIL {
        objc::release(m, p);
    }
}

fn pool_retain(m: &mut Machine) {
    let (p,): (Id,) = m.args();
    if p != NIL {
        objc::retain(m, p);
    }
    m.ret_u32(p);
}

fn pool_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

const TIME_TYPE: &str = "{?=qiIq}";
const RANGE_TYPE: &str = "{?={?=qiIq}{?=qiIq}}";
const MAPPING_TYPE: &str = "{?={?={?=qiIq}{?=qiIq}}{?={?=qiIq}{?=qiIq}}}";

fn value_with_time_words(m: &mut Machine, words: usize, ty: &str) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let w = crate::foundation::value::struct_arg_words(m, words);
    let bytes: Vec<u8> = w.iter().flat_map(|x| x.to_le_bytes()).collect();
    let r = crate::foundation::value::new_value_bytes(m, bytes, ty);
    m.ret_u32(r);
}

fn value_with_cmtime(m: &mut Machine) {
    value_with_time_words(m, 6, TIME_TYPE);
}

fn value_with_cmtime_range(m: &mut Machine) {
    value_with_time_words(m, 12, RANGE_TYPE);
}

fn value_with_cmtime_mapping(m: &mut Machine) {
    value_with_time_words(m, 24, MAPPING_TYPE);
}

fn cmtime_mapping_value(m: &mut Machine) {
    let (dest, (this, _sel)): (GuestPtr, (Id, Sel)) = m.args_stret();
    let mut b = m.objc.host::<crate::foundation::value::ValueData>(this).map(|d| d.bytes.clone()).unwrap_or_default();
    b.resize(96, 0);
    m.mem_mut().write_bytes(dest, &b);
}

pub const CATEGORIES: &[objc::CategoryTemplate] = &[objc::CategoryTemplate {
    class: "NSValue",
    class_methods: &[("valueWithCMTime:", value_with_cmtime), ("valueWithCMTimeRange:", value_with_cmtime_range), ("valueWithCMTimeMapping:", value_with_cmtime_mapping)],
    instance_methods: &[("CMTimeMappingValue", cmtime_mapping_value)],
}];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "CVPixelBufferPool", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", pool_dealloc)] },
    ClassTemplate { name: "CMSampleBuffer", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", sample_dealloc)] },
    ClassTemplate { name: "CMBlockBuffer", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", block_dealloc)] },
    ClassTemplate { name: "CMClock", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "CMTimebase", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", timebase_dealloc)] },
    ClassTemplate { name: "CMFormatDescription", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[("dealloc", format_dealloc)] },
];

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CMSampleBufferGetImageBuffer", get_image_buffer),
    ("_CMSampleBufferGetTotalSampleSize", get_total_sample_size),
    ("_CMSampleBufferGetSampleSize", get_sample_size),
    ("_CMSampleBufferGetDataBuffer", get_data_buffer),
    ("_CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer", get_audio_buffer_list),
    ("_CMBlockBufferGetDataLength", block_get_data_length),
    ("_CMSampleBufferGetSampleAttachmentsArray", get_sample_attachments_array),
    ("_CMSampleBufferGetAudioStreamPacketDescriptionsPtr", get_audio_packet_descriptions_ptr),
    ("_CMBlockBufferCreateEmpty", block_create_empty),
    ("_CMBlockBufferAppendMemoryBlock", block_append_memory_block),
    ("_CMBlockBufferCreateWithMemoryBlock", block_create_with_memory_block),
    ("_CMBlockBufferCreateContiguous", block_create_contiguous),
    ("_CMClockGetHostTimeClock", clock_get_host_time_clock),
    ("_CMAudioClockCreate", audio_clock_create),
    ("_CMTimebaseCreateWithMasterClock", timebase_create_with_master_clock),
    ("_CMTimebaseGetTime", timebase_get_time),
    ("_CMTimebaseSetTime", timebase_set_time),
    ("_CMTimebaseSetRate", timebase_set_rate),
    ("_CMTimebaseGetRate", timebase_get_rate),
    ("_CMTimebaseAddTimerDispatchSource", timebase_add_timer_source),
    ("_CMTimebaseRemoveTimerDispatchSource", timebase_remove_timer_source),
    ("_CMTimebaseSetTimerDispatchSourceNextFireTime", timebase_set_timer_next_fire_time),
    ("_CMVideoFormatDescriptionCreateFromH264ParameterSets", video_format_create_from_h264),
    ("_CMBlockBufferIsEmpty", block_is_empty),
    ("_CMBlockBufferCopyDataBytes", block_copy_data_bytes),
    ("_CMBlockBufferGetDataPointer", block_get_data_pointer),
    ("_CMBlockBufferIsRangeContiguous", block_is_range_contiguous),
    ("_CMSampleBufferGetPresentationTimeStamp", get_presentation_time),
    ("_CMSampleBufferGetOutputPresentationTimeStamp", get_presentation_time),
    ("_CMSampleBufferGetDecodeTimeStamp", get_decode_time),
    ("_CMSampleBufferGetOutputDecodeTimeStamp", get_decode_time),
    ("_CMSampleBufferGetDuration", get_duration),
    ("_CMSampleBufferGetOutputDuration", get_duration),
    ("_CMSampleBufferGetNumSamples", get_num_samples),
    ("_CMSampleBufferGetSampleTimingInfo", get_timing_info),
    ("_CMSampleBufferGetSampleTimingInfoArray", get_timing_info_array),
    ("_CMSampleBufferGetFormatDescription", get_format_description),
    ("_CMSampleBufferIsValid", is_valid),
    ("_CMSampleBufferInvalidate", invalidate),
    ("_CMSampleBufferDataIsReady", data_is_ready),
    ("_CMSampleBufferSetDataReady", set_data_ready),
    ("_CMSampleBufferCreate", sample_create),
    ("_CMAudioSampleBufferCreateWithPacketDescriptions", audio_sample_create_with_packets),
    ("_CMSampleBufferMakeDataReady", make_data_ready),
    ("_CMSampleBufferCreateForImageBuffer", sample_create_for_image),
    ("_CMSampleBufferCreateCopy", sample_create_copy),
    ("_CMSampleBufferCreateCopyWithNewTiming", sample_create_copy_new_timing),
    ("_CMSampleBufferSetDataBufferFromAudioBufferList", set_data_from_abl),
    ("_CMAudioFormatDescriptionCreate", audio_format_create),
    ("_CMAudioFormatDescriptionGetStreamBasicDescription", audio_format_get_asbd),
    ("_CMAudioFormatDescriptionGetChannelLayout", audio_format_get_layout),
    ("_CMAudioFormatDescriptionGetRichestDecodableFormat", audio_format_richest),
    ("_CMFormatDescriptionGetMediaType", format_media_type),
    ("_CMFormatDescriptionGetMediaSubType", format_media_subtype),
    ("_CMFormatDescriptionGetExtension", format_get_extension),
    ("_CMVideoFormatDescriptionCreateForImageBuffer", video_format_create_for_image),
    ("_CMVideoFormatDescriptionGetDimensions", video_format_dimensions),
    ("_CMVideoFormatDescriptionGetPresentationDimensions", video_presentation_dimensions),
    ("_CMVideoFormatDescriptionGetCleanAperture", video_format_clean_aperture),
    ("_CMSetAttachment", set_attachment),
    ("_CMGetAttachment", get_attachment),
    ("_CMRemoveAttachment", remove_attachment),
    ("_CMRemoveAllAttachments", remove_all_attachments),
    ("_CMCopyDictionaryOfAttachments", copy_dictionary_of_attachments),
    ("_CVBufferSetAttachment", set_attachment),
    ("_CVBufferGetAttachment", get_attachment),
    ("_CVBufferRemoveAttachment", remove_attachment),
    ("_CVBufferRemoveAllAttachments", remove_all_attachments),
    ("_CVPixelBufferCreateWithBytes", pixel_buffer_create_with_bytes),
    ("_CVPixelBufferPoolCreate", pool_create),
    ("_CVPixelBufferPoolCreatePixelBuffer", pool_create_pixel_buffer),
    ("_CVPixelBufferPoolRelease", pool_release),
    ("_CVPixelBufferPoolRetain", pool_retain),
    ("_CMTimeAdd", time_add),
    ("_CMTimeSubtract", time_subtract),
    ("_CMTimeConvertScale", time_convert_scale),
    ("_CMTimeMultiply", time_multiply),
    ("_CMTimeRangeContainsTime", range_contains_time),
    ("_CMTimeRangeGetEnd", range_get_end),
    ("_CMTimeCopyDescription", time_copy_description),
    ("_CMTimeMake", cm_time_make),
    ("_CMTimeGetSeconds", cm_time_get_seconds),
];

pub const DATA: &[(&str, DataFn)] = &[
    ("_kCMTimeInvalid", k_time_invalid),
    ("_kCMTimeIndefinite", k_time_indefinite),
    ("_kCMTimePositiveInfinity", k_time_positive_infinity),
    ("_kCMTimeNegativeInfinity", k_time_negative_infinity),
    ("_kCMTimingInfoInvalid", k_timing_info_invalid),
    ("_kCVPixelBufferWidthKey", s_cv_width),
    ("_kCVPixelBufferHeightKey", s_cv_height),
    ("_kCVPixelBufferIOSurfacePropertiesKey", s_cv_iosurface),
    ("_kCVPixelBufferCGBitmapContextCompatibilityKey", s_cv_bitmap_compat),
    ("_kCVPixelBufferCGImageCompatibilityKey", s_cv_image_compat),
    ("_kCVPixelBufferBytesPerRowAlignmentKey", s_cv_bytes_per_row_alignment),
    ("_kCVPixelBufferOpenGLESCompatibilityKey", s_cv_opengles_compat),
    ("_kCVPixelBufferMetalCompatibilityKey", s_cv_metal_compat),
    ("_kCMTimeZero", cm_time_zero),
];

fn cm_time_zero(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 24);
    m.mem_mut().write_u32(p + 8, 1);
    m.mem_mut().write_u32(p + 12, 1);
    p
}

fn cm_time_make(m: &mut Machine) {
    let (dest, (value, timescale)): (GuestPtr, (i64, i32)) = m.args_stret();
    let mem = m.mem_mut();
    mem.write_u64(dest, value as u64);
    mem.write_u32(dest + 8, timescale as u32);
    mem.write_u32(dest + 12, 1);
    mem.write_u64(dest + 16, 0);
}

fn cm_time_get_seconds(m: &mut Machine) {
    let (value, timescale, flags, _epoch): (i64, i32, u32, i64) = m.args();
    let r = if flags & 1 == 0 {
        f64::NAN
    } else if flags & 0x1c != 0 {
        if flags & 4 != 0 {
            f64::INFINITY
        } else if flags & 8 != 0 {
            f64::NEG_INFINITY
        } else {
            f64::NAN
        }
    } else if timescale == 0 {
        f64::NAN
    } else {
        value as f64 / timescale as f64
    };
    m.ret_f64(r);
}

#[cfg(test)]
mod tests {
    #[test]
    fn block_buffer_append_and_timebase_time() {
        let mut b = crate::testbench::Bench::new();
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_CMBlockBufferCreateEmpty", &[0, 0, 0, out]), 0);
        let bb = b.read_u32(out);
        let src = b.alloc(4);
        b.write(src, &[1, 2, 3, 4]);
        let null = crate::dyld::lookup_existing(&mut b.m, "_kCFAllocatorNull").map(|p| b.m.mem().read_u32(p)).unwrap();
        assert_eq!(b.call_u32("_CMBlockBufferAppendMemoryBlock", &[bb, src, 4, null, 0, 1, 3, 0]), 0);
        assert_eq!(b.call_u32("_CMBlockBufferGetDataLength", &[bb]), 3);
        let copy = b.alloc(3);
        assert_eq!(b.call_u32("_CMBlockBufferCopyDataBytes", &[bb, 0, 3, copy]), 0);
        assert_eq!(b.read(copy, 3), vec![2, 3, 4]);
        assert_eq!(b.call_u32("_CMBlockBufferIsRangeContiguous", &[bb, 0, 0]) & 0xff, 1);
        assert_eq!(b.call_u32("_CMBlockBufferIsRangeContiguous", &[bb, 1, 2]) & 0xff, 1);
        assert_eq!(b.call_u32("_CMBlockBufferIsRangeContiguous", &[bb, 2, 2]) & 0xff, 0);
        assert_eq!(b.call_u32("_CMBlockBufferIsRangeContiguous", &[bb, 3, 0]) & 0xff, 0);
        assert_eq!(b.call_u32("_CMBlockBufferCreateContiguous", &[0, bb, 0, 0, 1, 0, 0, out]), 0);
        let tail = b.read_u32(out);
        assert_eq!(b.call_u32("_CMBlockBufferGetDataLength", &[tail]), 2);
        assert_eq!(b.call_u32("_CMBlockBufferCopyDataBytes", &[tail, 0, 2, copy]), 0);
        assert_eq!(b.read(copy, 2), vec![3, 4]);
        assert_eq!(b.call_u32("_CMBlockBufferCreateWithMemoryBlock", &[0, src, 4, null, 0, 2, 2, 0, out]), 0);
        let wrapped = b.read_u32(out);
        assert_eq!(b.call_u32("_CMBlockBufferCopyDataBytes", &[wrapped, 0, 2, copy]), 0);
        assert_eq!(b.read(copy, 2), vec![3, 4]);
        assert_ne!(b.call_u32("_CMBlockBufferCreateWithMemoryBlock", &[0, src, 4, null, 0, 3, 2, 0, out]), 0);
        let clock = b.call_u32("_CMClockGetHostTimeClock", &[]);
        assert_eq!(b.call_u32("_CMTimebaseCreateWithMasterClock", &[0, clock, out]), 0);
        let tb = b.read_u32(out);
        assert_eq!(b.call_u32("_CMTimebaseSetTime", &[tb, 5, 0, 1, 1, 0, 0]), 0);
        let dest = b.alloc(24);
        b.call("_CMTimebaseGetTime", &[dest, tb]);
        assert_eq!(b.read_u32(dest + 8), 1_000_000_000);
        let v = u64::from_le_bytes(b.read(dest, 8).try_into().unwrap());
        assert_eq!(v, 5_000_000_000);
    }

    use super::*;

    #[test]
    fn values_hold_times_and_ranges() {
        let mut b = crate::testbench::Bench::new();
        let t = CmTime { value: 1234, timescale: 600, flags: VALID, epoch: 7 };
        let words: Vec<u32> = t.bytes().chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        let v = b.class_msg("NSValue", "valueWithCMTime:", &words);
        let ty = b.msg(v, "objCType", &[]);
        assert_eq!(b.read_cstr(ty), "{?=qiIq}");
        let dest = b.alloc(24);
        let sel = objc::sel(&mut b.m, "CMTimeValue");
        objc::msg_send_stret(&mut b.m, dest, v, sel, &[]);
        assert_eq!(CmTime::read(&b.m, dest), t);
        let d = CmTime::new(30, 1);
        let mut range = words.clone();
        range.extend(d.bytes().chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())));
        let r = b.class_msg("NSValue", "valueWithCMTimeRange:", &range);
        let out = b.alloc(48);
        let sel = objc::sel(&mut b.m, "CMTimeRangeValue");
        objc::msg_send_stret(&mut b.m, out, r, sel, &[]);
        assert_eq!(CmTime::read(&b.m, out), t);
        assert_eq!(CmTime::read(&b.m, out + 24), d);
        let same = b.class_msg("NSValue", "valueWithCMTime:", &words);
        assert_eq!(b.msg(v, "isEqualToValue:", &[same]) & 0xff, 1);
    }

    #[test]
    fn timebase_drives_timer_dispatch_sources() {
        let mut b = crate::testbench::Bench::new();
        let out = b.alloc(4);
        let clock = b.call_u32("_CMClockGetHostTimeClock", &[]);
        assert_eq!(b.call_u32("_CMTimebaseCreateWithMasterClock", &[0, clock, out]), 0);
        let tb = b.read_u32(out);
        let timer_type = crate::dyld::lookup_existing(&mut b.m, "__dispatch_source_type_timer").unwrap();
        let src = b.call_u32("_dispatch_source_create", &[timer_type, 0, 0, 0]);
        assert_ne!(src, 0);
        assert_eq!(b.call_u32("_CMTimebaseAddTimerDispatchSource", &[tb, src]) as i32, 0);
        assert_eq!(b.call_u32("_CMTimebaseAddTimerDispatchSource", &[tb, 0]) as i32, ERR_TIMEBASE_MISSING_PARAMETER);
        assert_eq!(b.call_u32("_CMTimebaseSetTimerDispatchSourceNextFireTime", &[tb, src, 4, 0, 1, VALID, 0, 0, 0]) as i32, 0);
        assert_eq!(crate::libc::dispatch::timer_next_fire(&b.m, src), None);
        let rate = 2.0f64.to_bits();
        assert_eq!(b.call_u32("_CMTimebaseSetRate", &[tb, rate as u32, (rate >> 32) as u32]) as i32, 0);
        let due = crate::libc::dispatch::timer_next_fire(&b.m, src).unwrap() - crate::clock::now();
        assert!((1.9..=2.0).contains(&due), "{due}");
        assert_eq!(b.call_u32("_CMTimebaseSetTime", &[tb, 6, 0, 1, VALID, 0, 0]) as i32, 0);
        let due = crate::libc::dispatch::timer_next_fire(&b.m, src).unwrap() - crate::clock::now();
        assert!(due <= 0.0, "{due}");
        assert_eq!(b.call_u32("_CMTimebaseSetTimerDispatchSourceNextFireTime", &[tb, src, 0, 0, 0, 0, 0, 0, 0]) as i32, ERR_TIMEBASE_INVALID_PARAMETER);
        assert_eq!(b.call_u32("_CMTimebaseRemoveTimerDispatchSource", &[tb, src]) as i32, 0);
        assert_eq!(crate::libc::dispatch::timer_next_fire(&b.m, src), None);
        assert_eq!(b.call_u32("_CMTimebaseSetTimerDispatchSourceNextFireTime", &[tb, src, 4, 0, 1, VALID, 0, 0, 0]) as i32, ERR_TIMEBASE_INVALID_PARAMETER);
    }

    #[test]
    fn h264_parameter_sets_make_an_avc1_description() {
        let mut b = crate::testbench::Bench::new();
        let sps = [0x67u8, 0x42, 0xc0, 0x1e, 0xda, 0x02, 0x80, 0xf6, 0x40];
        let pps = [0x68u8, 0xce, 0x3c, 0x80];
        let s = b.alloc(sps.len() as u32);
        b.write(s, &sps);
        let p = b.alloc(pps.len() as u32);
        b.write(p, &pps);
        let ptrs = b.alloc(8);
        b.write(ptrs, &[s.to_le_bytes(), p.to_le_bytes()].concat());
        let sizes = b.alloc(8);
        b.write(sizes, &[(sps.len() as u32).to_le_bytes(), (pps.len() as u32).to_le_bytes()].concat());
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_CMVideoFormatDescriptionCreateFromH264ParameterSets", &[0, 2, ptrs, sizes, 3, out]) as i32, ERR_FORMAT_INVALID);
        assert_eq!(b.call_u32("_CMVideoFormatDescriptionCreateFromH264ParameterSets", &[0, 1, ptrs, sizes, 4, out]) as i32, ERR_FORMAT_INVALID);
        assert_eq!(b.call_u32("_CMVideoFormatDescriptionCreateFromH264ParameterSets", &[0, 2, ptrs, sizes, 4, out]), 0);
        let d = b.read_u32(out);
        assert_eq!(video_size(&b.m, d), Some((640, 480)));
        assert_eq!(b.call_u32("_CMFormatDescriptionGetMediaSubType", &[d]), u32::from_be_bytes(*b"avc1"));
        let key = get_or_constant(&mut b.m, "SampleDescriptionExtensionAtoms");
        let atoms = b.call_u32("_CMFormatDescriptionGetExtension", &[d, key]);
        assert_ne!(atoms, NIL);
        let avcc_key = get_or_constant(&mut b.m, "avcC");
        let avcc = objc::msg(&mut b.m, atoms, "objectForKey:", &[avcc_key]);
        assert_eq!(objc::msg(&mut b.m, avcc, "length", &[]), 24);
        b.write(ptrs, &[p.to_le_bytes(), p.to_le_bytes()].concat());
        assert_eq!(b.call_u32("_CMVideoFormatDescriptionCreateFromH264ParameterSets", &[0, 2, ptrs, sizes, 4, out]) as i32, ERR_BRIDGE_INVALID_PARAMETER);
    }

    #[test]
    fn richest_decodable_format_carries_the_layout_tag() {
        let mut b = crate::testbench::Bench::new();
        let asbd = b.alloc(40);
        let f = Asbd { rate: 44100.0, format: u32::from_be_bytes(*b"aac "), flags: 0, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels: 2, bits: 0 };
        f.write(&mut b.m, asbd);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_CMAudioFormatDescriptionCreate", &[0, asbd, 0, 0, 0, 0, 0, out]), 0);
        let d = b.read_u32(out);
        let item = b.call_u32("_CMAudioFormatDescriptionGetRichestDecodableFormat", &[d]);
        assert_ne!(item, 0);
        assert_eq!(b.read_u32(item + 8), u32::from_be_bytes(*b"aac "));
        assert_eq!(b.read_u32(item + 40), (101 << 16) | 2);
        assert_eq!(b.call_u32("_CMAudioFormatDescriptionGetRichestDecodableFormat", &[d]), item);
    }

    #[test]
    fn audio_sample_buffers_keep_their_packet_descriptions() {
        let mut b = crate::testbench::Bench::new();
        let asbd = b.alloc(40);
        let f = Asbd { rate: 44100.0, format: u32::from_be_bytes(*b"aac "), flags: 0, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels: 2, bits: 0 };
        f.write(&mut b.m, asbd);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_CMAudioFormatDescriptionCreate", &[0, asbd, 0, 0, 0, 0, 0, out]), 0);
        let format = b.read_u32(out);
        let src = b.bytes(&[1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(b.call_u32("_CMBlockBufferCreateEmpty", &[0, 0, 0, out]), 0);
        let data = b.read_u32(out);
        let null = crate::dyld::lookup_existing(&mut b.m, "_kCFAllocatorNull").map(|p| b.m.mem().read_u32(p)).expect("kCFAllocatorNull");
        assert_eq!(b.call_u32("_CMBlockBufferAppendMemoryBlock", &[data, src, 7, null, 0, 0, 7, 0]), 0);
        let packets = b.alloc(32);
        for (i, (start, size)) in [(0u32, 3u32), (3, 4)].iter().enumerate() {
            let e = packets + i as u32 * 16;
            b.write(e, &[start.to_le_bytes(), 0u32.to_le_bytes(), 0u32.to_le_bytes(), size.to_le_bytes()].concat());
        }
        let pts = CmTime::new(2048, 44100).bytes().chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<u32>>();
        let mut args = vec![0, data, 1, 0, 0, format, 2, 0];
        args.extend(&pts);
        args.extend([0, out]);
        assert_eq!(b.call_u32("_CMAudioSampleBufferCreateWithPacketDescriptions", &args) as i32, ERR_REQUIRED_PARAMETER);
        args[14] = packets;
        assert_eq!(b.call_u32("_CMAudioSampleBufferCreateWithPacketDescriptions", &args), 0);
        let sb = b.read_u32(out);
        assert_eq!(b.call_u32("_CMSampleBufferGetNumSamples", &[sb]), 2);
        assert_eq!(b.call_u32("_CMSampleBufferGetDataBuffer", &[sb]), data);
        assert_eq!(b.call_u32("_CMSampleBufferGetSampleSize", &[sb, 1]), 4);
        assert_eq!(b.call_u32("_CMSampleBufferGetTotalSampleSize", &[sb]), 7);
        let dest = b.alloc(24);
        b.call("_CMSampleBufferGetPresentationTimeStamp", &[dest, sb]);
        assert_eq!(CmTime::read(&b.m, dest), CmTime::new(2048, 44100));
        b.call("_CMSampleBufferGetDuration", &[dest, sb]);
        assert_eq!(CmTime::read(&b.m, dest).seconds(), 2048.0 / 44100.0);
        let (ptr, size) = (b.alloc(4), b.alloc(4));
        assert_eq!(b.call_u32("_CMSampleBufferGetAudioStreamPacketDescriptionsPtr", &[sb, ptr, size]), 0);
        assert_eq!(b.read_u32(size), 32);
        assert_eq!(b.read(b.read_u32(ptr) + 16, 16), b.read(packets + 16, 16));
        assert_eq!(b.call_u32("_CMSampleBufferMakeDataReady", &[sb]), 0);
    }

    #[test]
    fn add_uses_common_timescale() {
        let r = add(CmTime::new(1, 600), CmTime::new(1, 44100), false);
        assert_eq!(r.timescale, 88200);
        assert_eq!(r.value, 147 + 2);
    }

    #[test]
    fn subtract_and_infinities() {
        let r = add(CmTime::new(3, 2), CmTime::new(1, 2), true);
        assert_eq!((r.value, r.timescale), (2, 2));
        let inf = CmTime { value: 0, timescale: 0, flags: VALID | POSITIVE_INFINITY, epoch: 0 };
        assert_eq!(add(inf, inf, true).flags, VALID | INDEFINITE);
        assert_eq!(add(inf, CmTime::new(1, 1), false).flags, VALID | POSITIVE_INFINITY);
    }

    #[test]
    fn convert_scale_rounds_half_away() {
        assert_eq!(CmTime::new(1, 2).convert_scale(1, 0).value, 1);
        assert_eq!(CmTime::new(-1, 2).convert_scale(1, 0).value, -1);
        assert_eq!(CmTime::new(1, 3).convert_scale(1, 5).value, 0);
        assert_eq!(CmTime::new(-1, 3).convert_scale(1, 2).value, 0);
        assert_eq!(CmTime::new(-1, 3).convert_scale(1, 3).value, -1);
        assert_eq!(CmTime::new(1, 3).convert_scale(1, 6).value, 1);
    }

    #[test]
    fn multiply_through_the_guest_call() {
        let mut b = crate::testbench::Bench::new();
        let dest = b.alloc(24);
        b.call_u32("_CMTimeMultiply", &[dest, 7, 0, 600, VALID, 0, 0, (-3i32) as u32]);
        let t = CmTime::from_words(&(0..6).map(|i| b.read_u32(dest + i * 4)).collect::<Vec<_>>());
        assert_eq!(t, CmTime::new(-21, 600));
        let inf = CmTime { value: 0, timescale: 0, flags: VALID | POSITIVE_INFINITY, epoch: 0 };
        assert_eq!(inf.multiply(-2).flags, VALID | NEGATIVE_INFINITY);
        assert_eq!(inf.multiply(0).flags, VALID | INDEFINITE);
        assert_eq!(CmTime::new(i64::MAX, 1).multiply(2).flags, VALID | POSITIVE_INFINITY);
    }

    #[test]
    fn compare_orders_specials() {
        let neg = CmTime { value: 0, timescale: 0, flags: VALID | NEGATIVE_INFINITY, epoch: 0 };
        assert!(neg.compare(&CmTime::new(-100, 1)).is_lt());
        assert!(CmTime::new(1, 3).compare(&CmTime::new(1, 2)).is_lt());
    }
}

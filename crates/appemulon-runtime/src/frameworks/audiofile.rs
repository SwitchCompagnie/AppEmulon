use crate::objc::{msg, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

pub const LPCM: u32 = u32::from_be_bytes(*b"lpcm");
pub const MP3: u32 = u32::from_be_bytes(*b".mp3");
const FLAG_FLOAT: u32 = 1;
const FLAG_BIG_ENDIAN: u32 = 2;
const FLAG_SIGNED: u32 = 4;
const FLAG_PACKED: u32 = 8;

const ERR_TYPE: i32 = i32::from_be_bytes(*b"typ?");
const ERR_PROPERTY: i32 = i32::from_be_bytes(*b"pty?");
const ERR_BAD_PARAM: i32 = i32::from_be_bytes(*b"prm?");
const ERR_NOT_FOUND: i32 = -43;
const ERR_EOF: i32 = -39;

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Asbd {
    pub rate: f64,
    pub format: u32,
    pub flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels: u32,
    pub bits: u32,
}

impl Asbd {
    pub fn read(m: &Machine, p: GuestPtr) -> Asbd {
        let mem = m.mem();
        Asbd {
            rate: mem.read_f64(p),
            format: mem.read_u32(p + 8),
            flags: mem.read_u32(p + 12),
            bytes_per_packet: mem.read_u32(p + 16),
            frames_per_packet: mem.read_u32(p + 20),
            bytes_per_frame: mem.read_u32(p + 24),
            channels: mem.read_u32(p + 28),
            bits: mem.read_u32(p + 32),
        }
    }

    pub fn write(&self, m: &mut Machine, p: GuestPtr) {
        let bytes = self.to_bytes();
        m.mem_mut().write_bytes(p, &bytes);
    }

    pub fn to_bytes(&self) -> [u8; 40] {
        let mut out = [0u8; 40];
        out[..8].copy_from_slice(&self.rate.to_le_bytes());
        let words = [self.format, self.flags, self.bytes_per_packet, self.frames_per_packet, self.bytes_per_frame, self.channels, self.bits, 0];
        for (i, w) in words.iter().enumerate() {
            out[8 + i * 4..12 + i * 4].copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    pub fn lpcm(rate: u32, channels: u32, bits: u32, float: bool, big_endian: bool) -> Asbd {
        let mut flags = FLAG_PACKED;
        if float {
            flags |= FLAG_FLOAT;
        } else if bits > 8 {
            flags |= FLAG_SIGNED;
        }
        if big_endian {
            flags |= FLAG_BIG_ENDIAN;
        }
        let frame = channels * bits.div_ceil(8);
        Asbd { rate: rate as f64, format: LPCM, flags, bytes_per_packet: frame, frames_per_packet: 1, bytes_per_frame: frame, channels, bits }
    }
}

pub fn pcm_to_stereo(f: &Asbd, data: &[u8]) -> Vec<f32> {
    let width = f.bits.div_ceil(8).max(1) as usize;
    let ch = f.channels.max(1) as usize;
    let big = f.flags & FLAG_BIG_ENDIAN != 0;
    let float = f.flags & FLAG_FLOAT != 0;
    let signed = f.flags & FLAG_SIGNED != 0;
    let sample = |s: &[u8]| -> f32 {
        let mut b = [0u8; 4];
        for (k, v) in s.iter().enumerate() {
            b[if big { width - 1 - k } else { k }] = *v;
        }
        match (width, float) {
            (4, true) => f32::from_le_bytes(b),
            (1, _) if !signed => (b[0] as f32 - 128.0) / 128.0,
            (1, _) => b[0] as i8 as f32 / 128.0,
            (2, _) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
            (3, _) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8388608.0,
            _ => i32::from_le_bytes(b) as f32 / 2147483648.0,
        }
    };
    let mut out = Vec::with_capacity(data.len() / (width * ch) * 2);
    for frame in data.chunks_exact(width * ch) {
        let l = sample(&frame[..width]);
        let r = if ch > 1 { sample(&frame[width..width * 2]) } else { l };
        out.push(l);
        out.push(r);
    }
    out
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AudioFile {
    pub file_type: u32,
    pub format: Asbd,
    pub bytes: Vec<u8>,
    pub data_offset: usize,
    pub data_len: usize,
    pub packets: Vec<(usize, u32)>,
    pub max_packet: u32,
    pub frames: u64,
    pub cookie: Vec<u8>,
    pub packet_table: Option<(i64, i32, i32)>,
}

impl AudioFile {
    pub fn data(&self) -> &[u8] {
        &self.bytes[self.data_offset..self.data_offset + self.data_len]
    }

    fn packet_count(&self) -> u64 {
        if self.packets.is_empty() {
            (self.data_len as u64) / self.format.bytes_per_packet.max(1) as u64
        } else {
            self.packets.len() as u64
        }
    }

    fn duration(&self) -> f64 {
        self.frames as f64 / self.format.rate.max(1.0)
    }
}

fn le16(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]) as u32).unwrap_or(0)
}

fn le32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}

fn be16(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]) as u32).unwrap_or(0)
}

fn be32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}

fn be64(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])).unwrap_or(0)
}

fn extended80(b: &[u8]) -> f64 {
    if b.len() < 10 {
        return 0.0;
    }
    let exp = (((b[0] as i32) & 0x7f) << 8) | b[1] as i32;
    let mant = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if mant == 0 {
        return 0.0;
    }
    mant as f64 * 2f64.powi(exp - 16383 - 63)
}

pub fn wave_format(fmt: &[u8]) -> Result<Asbd, String> {
    let mut tag = le16(fmt, 0);
    let channels = le16(fmt, 2);
    let rate = le32(fmt, 4);
    let bits = le16(fmt, 14);
    if tag == 0xfffe {
        tag = le16(fmt, 24);
    }
    match tag {
        1 => Ok(Asbd::lpcm(rate, channels, bits, false, false)),
        3 => Ok(Asbd::lpcm(rate, channels, bits, true, false)),
        t => Err(format!("AudioFile: WAVE format tag {t:#x} is not implemented yet")),
    }
}

fn parse_wave(b: Vec<u8>) -> Result<AudioFile, String> {
    let mut o = 12usize;
    let mut fmt = None;
    let mut data = None;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let len = le32(&b, o + 4) as usize;
        let body = o + 8;
        if id == b"fmt " {
            fmt = Some(body);
        } else if id == b"data" {
            data = Some((body, len.min(b.len().saturating_sub(body))));
        }
        o = body + len + (len & 1);
    }
    let f = fmt.ok_or("WAVE file without fmt chunk")?;
    let (doff, dlen) = data.ok_or("WAVE file without data chunk")?;
    let format = wave_format(&b[f..])?;
    let frames = dlen as u64 / format.bytes_per_frame.max(1) as u64;
    Ok(AudioFile { file_type: u32::from_be_bytes(*b"WAVE"), format, bytes: b, data_offset: doff, data_len: dlen, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None })
}

pub const IMA4: u32 = u32::from_be_bytes(*b"ima4");

pub fn ima4_format(rate: f64, channels: u32) -> Asbd {
    let channels = channels.max(1);
    Asbd { rate, format: IMA4, flags: 0, bytes_per_packet: 34 * channels, frames_per_packet: 64, bytes_per_frame: 0, channels, bits: 0 }
}

pub fn aiff_format(comm: &[u8], compressed: bool) -> Result<Asbd, String> {
    let channels = be16(comm, 0);
    let bits = be16(comm, 6);
    let rate = extended80(comm.get(8..18).unwrap_or(&[])) as u32;
    let mut big = true;
    let mut float = false;
    if compressed {
        match comm.get(18..22) {
            Some(b"NONE") | Some(b"twos") => {}
            Some(b"sowt") => big = false,
            Some(b"fl32") | Some(b"FL32") => float = true,
            Some(b"ima4") => return Ok(ima4_format(rate as f64, channels)),
            Some(k) => return Err(format!("AudioFile: AIFC compression {} is not implemented yet", String::from_utf8_lossy(k))),
            None => return Err("AIFC file with truncated COMM chunk".into()),
        }
    }
    Ok(Asbd::lpcm(rate, channels, bits, float, big))
}

fn parse_aiff(b: Vec<u8>) -> Result<AudioFile, String> {
    let compressed = &b[8..12] == b"AIFC";
    let mut o = 12usize;
    let mut comm = None;
    let mut data = None;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let len = be32(&b, o + 4) as usize;
        let body = o + 8;
        if id == b"COMM" {
            comm = Some(body);
        } else if id == b"SSND" {
            let skip = be32(&b, body) as usize;
            let start = body + 8 + skip;
            data = Some((start, (len.saturating_sub(8 + skip)).min(b.len().saturating_sub(start))));
        }
        o = body + len + (len & 1);
    }
    let c = comm.ok_or("AIFF file without COMM chunk")?;
    let (doff, dlen) = data.ok_or("AIFF file without SSND chunk")?;
    let format = aiff_format(&b[c..], compressed)?;
    if format.format == IMA4 {
        let end = (doff + dlen).min(b.len());
        let pcm = decode_ima4(&b[doff..end], format.channels as usize);
        let format = Asbd::lpcm(format.rate as u32, format.channels, 16, false, false);
        let frames = pcm.len() as u64 / format.bytes_per_frame.max(1) as u64;
        let len = pcm.len();
        return Ok(AudioFile { file_type: u32::from_be_bytes(*b"AIFC"), format, bytes: pcm, data_offset: 0, data_len: len, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None });
    }
    let frames = dlen as u64 / format.bytes_per_frame.max(1) as u64;
    let file_type = u32::from_be_bytes(if compressed { *b"AIFC" } else { *b"AIFF" });
    Ok(AudioFile { file_type, format, bytes: b, data_offset: doff, data_len: dlen, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None })
}

pub fn caf_format(desc: &[u8]) -> Asbd {
    let rate = f64::from_bits(be64(desc, 0));
    let format = be32(desc, 8);
    let flags = be32(desc, 12);
    let bpp = be32(desc, 16);
    let fpp = be32(desc, 20);
    let channels = be32(desc, 24);
    let bits = be32(desc, 28);
    if format == LPCM {
        let little = flags & 2 != 0;
        let flags = (flags & !2) | if little { 0 } else { FLAG_BIG_ENDIAN } | FLAG_PACKED;
        return Asbd { rate, format, flags, bytes_per_packet: bpp, frames_per_packet: fpp.max(1), bytes_per_frame: bpp, channels, bits };
    }
    if format == IMA4 {
        return ima4_format(rate, channels);
    }
    let bpf = if fpp == 1 { bpp } else { 0 };
    Asbd { rate, format, flags, bytes_per_packet: bpp, frames_per_packet: fpp, bytes_per_frame: bpf, channels: channels.max(1), bits }
}

pub fn caf_packet_table(pakt: &[u8]) -> Result<(Vec<u32>, (i64, i32, i32)), String> {
    if pakt.len() < 24 {
        return Err("AudioFile: truncated CAF packet table".into());
    }
    let count = be64(pakt, 0) as usize;
    let valid = be64(pakt, 8) as i64;
    let priming = be32(pakt, 16) as i32;
    let remainder = be32(pakt, 20) as i32;
    let mut q = 24;
    let mut sizes = Vec::with_capacity(count.min(pakt.len()));
    for _ in 0..count {
        let mut n = 0u32;
        loop {
            let c = *pakt.get(q).ok_or("AudioFile: truncated CAF packet table")?;
            q += 1;
            n = (n << 7) | (c & 0x7f) as u32;
            if c & 0x80 == 0 {
                break;
            }
        }
        sizes.push(n);
    }
    Ok((sizes, (valid, priming, remainder)))
}

fn parse_caf(b: Vec<u8>) -> Result<AudioFile, String> {
    let mut o = 8usize;
    let mut desc = None;
    let mut data = None;
    let mut kuki = Vec::new();
    let mut pakt = None;
    while o + 12 <= b.len() {
        let id = &b[o..o + 4];
        let len = be64(&b, o + 4) as i64;
        let body = o + 12;
        let size = if len < 0 { b.len() - body } else { (len as usize).min(b.len() - body) };
        if id == b"desc" {
            desc = Some(body);
        } else if id == b"data" {
            data = Some((body + 4, size.saturating_sub(4)));
        } else if id == b"kuki" {
            kuki = b[body..body + size].to_vec();
        } else if id == b"pakt" {
            pakt = Some((body, size));
        }
        o = body + size;
    }
    let d = desc.ok_or("CAF file without desc chunk")?;
    let (doff, dlen) = data.ok_or("CAF file without data chunk")?;
    let desc = caf_format(&b[d..]);
    if desc.format == AAC {
        let (po, plen) = pakt.ok_or("AudioFile: AAC CAF file without a packet table (pakt chunk)")?;
        let (sizes, table) = caf_packet_table(&b[po..po + plen])?;
        let mut packets = Vec::with_capacity(sizes.len());
        let mut at = 0usize;
        for n in sizes {
            if at + n as usize > dlen {
                return Err("AudioFile: CAF packet table points past the audio data".into());
            }
            packets.push((at, n));
            at += n as usize;
        }
        let fpp = desc.frames_per_packet.max(1);
        let max_packet = packets.iter().map(|p| p.1).max().unwrap_or(0);
        let frames = packets.len() as u64 * fpp as u64;
        let format = Asbd { frames_per_packet: fpp, bytes_per_packet: 0, bytes_per_frame: 0, bits: 0, ..desc };
        return Ok(AudioFile { file_type: u32::from_be_bytes(*b"caff"), format, bytes: b, data_offset: doff, data_len: dlen, packets, max_packet, frames, cookie: kuki, packet_table: Some(table) });
    }
    if desc.format == IMA4 {
        let bpp = desc.bytes_per_packet.max(1) as usize;
        let len = dlen / bpp * bpp;
        let frames = (len / bpp) as u64 * desc.frames_per_packet as u64;
        return Ok(AudioFile { file_type: u32::from_be_bytes(*b"caff"), format: desc, bytes: b, data_offset: doff, data_len: len, packets: Vec::new(), max_packet: desc.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None });
    }
    if desc.format != LPCM {
        return Err(format!("AudioFile: CAF data format {} is not implemented yet", String::from_utf8_lossy(&desc.format.to_be_bytes())));
    }
    let frames = dlen as u64 / desc.bytes_per_packet.max(1) as u64;
    Ok(AudioFile { file_type: u32::from_be_bytes(*b"caff"), format: desc, bytes: b, data_offset: doff, data_len: dlen, packets: Vec::new(), max_packet: desc.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None })
}

const IMA_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371,
    408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845,
    8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const IMA_INDEX: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

fn ima_nibble(pred: &mut i32, idx: &mut i32, n: u8) -> i16 {
    let step = IMA_STEPS[*idx as usize];
    let mut diff = step >> 3;
    if n & 1 != 0 {
        diff += step >> 2;
    }
    if n & 2 != 0 {
        diff += step >> 1;
    }
    if n & 4 != 0 {
        diff += step;
    }
    if n & 8 != 0 {
        *pred -= diff;
    } else {
        *pred += diff;
    }
    *pred = (*pred).clamp(-32768, 32767);
    *idx = (*idx + IMA_INDEX[n as usize]).clamp(0, 88);
    *pred as i16
}

pub(crate) fn decode_ima4(data: &[u8], channels: usize) -> Vec<u8> {
    let block = 34 * channels;
    let mut out = Vec::with_capacity(data.len() / block * 64 * channels * 2);
    for packet in data.chunks_exact(block) {
        let mut samples = vec![[0i16; 64]; channels];
        for (ch, chunk) in packet.chunks_exact(34).enumerate() {
            let header = u16::from_be_bytes([chunk[0], chunk[1]]);
            let mut pred = (header & 0xff80) as i16 as i32;
            let mut idx = ((header & 0x7f) as i32).min(88);
            for (i, byte) in chunk[2..].iter().enumerate() {
                samples[ch][i * 2] = ima_nibble(&mut pred, &mut idx, byte & 0x0f);
                samples[ch][i * 2 + 1] = ima_nibble(&mut pred, &mut idx, byte >> 4);
            }
        }
        for i in 0..64 {
            for ch in samples.iter() {
                out.extend_from_slice(&ch[i].to_le_bytes());
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mp3Frame {
    pub rate: u32,
    pub channels: u32,
    pub samples: u32,
    pub len: usize,
    pub bitrate: u32,
    pub layer: u32,
    pub side_info: usize,
}

impl Mp3Frame {
    pub fn format_id(&self) -> u32 {
        match self.layer {
            1 => u32::from_be_bytes(*b".mp1"),
            2 => u32::from_be_bytes(*b".mp2"),
            _ => MP3,
        }
    }

    pub fn file_type(&self) -> u32 {
        match self.layer {
            1 => u32::from_be_bytes(*b"MPG1"),
            2 => u32::from_be_bytes(*b"MPG2"),
            _ => u32::from_be_bytes(*b"MPG3"),
        }
    }
}

pub const MP3_SYNC_MASK: u32 = 0xfffe_0c00;

pub fn mp3_frame(h: u32) -> Option<Mp3Frame> {
    if h >> 21 != 0x7ff {
        return None;
    }
    let version = (h >> 19) & 3;
    let layer = (h >> 17) & 3;
    let br_idx = (h >> 12) & 15;
    let sr_idx = (h >> 10) & 3;
    let pad = (h >> 9) & 1;
    let mode = (h >> 6) & 3;
    if version == 1 || layer == 0 || br_idx == 0 || br_idx == 15 || sr_idx == 3 {
        return None;
    }
    let mpeg1 = version == 3;
    let rates = [44100, 48000, 32000];
    let rate = rates[sr_idx as usize] >> match version {
        3 => 0,
        2 => 1,
        _ => 2,
    };
    const V1L1: [u32; 15] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448];
    const V1L2: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
    const V1L3: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const V2L1: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256];
    const V2L23: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let kbps = match (mpeg1, layer) {
        (true, 3) => V1L1,
        (true, 2) => V1L2,
        (true, _) => V1L3,
        (false, 3) => V2L1,
        _ => V2L23,
    }[br_idx as usize];
    let br = kbps * 1000;
    let (len, samples) = match layer {
        3 => (((12 * br / rate) + pad) * 4, 384),
        2 => (144 * br / rate + pad, 1152),
        _ => {
            if mpeg1 {
                (144 * br / rate + pad, 1152)
            } else {
                (72 * br / rate + pad, 576)
            }
        }
    };
    let channels = if mode == 3 { 1 } else { 2 };
    let side_info = match (mpeg1, channels) {
        (true, 1) => 17,
        (true, _) => 32,
        (false, 1) => 9,
        (false, _) => 17,
    };
    Some(Mp3Frame { rate, channels, samples, len: len as usize, bitrate: br, layer: 4 - layer, side_info })
}

pub fn mp3_upper_bound(h: u32) -> u32 {
    mp3_frame((h & !0xf000) | (14 << 12) | (1 << 9)).map(|f| f.len as u32).unwrap_or(0)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mp3Info {
    pub frames: Option<u32>,
    pub bytes: Option<u32>,
    pub toc: Vec<u8>,
    pub gapless: Option<(u32, u32)>,
}

pub fn mp3_info(frame: &[u8], f: &Mp3Frame) -> Option<Mp3Info> {
    if f.layer != 3 {
        return None;
    }
    let x = 4 + f.side_info;
    let tag = frame.get(x..x + 4)?;
    if tag == b"Xing" || tag == b"Info" {
        let flags = be32(frame, x + 4);
        let mut o = x + 8;
        let mut info = Mp3Info::default();
        if flags & 1 != 0 {
            info.frames = Some(be32(frame, o));
            o += 4;
        }
        if flags & 2 != 0 {
            info.bytes = Some(be32(frame, o));
            o += 4;
        }
        if flags & 4 != 0 {
            info.toc = frame.get(o..o + 100)?.to_vec();
            o += 100;
        }
        if flags & 8 != 0 {
            o += 4;
        }
        if frame.get(o..o + 4) == Some(b"LAME") {
            if let Some(g) = frame.get(o + 21..o + 24) {
                let delay = ((g[0] as u32) << 4) | (g[1] as u32 >> 4);
                let padding = (((g[1] & 0x0f) as u32) << 8) | g[2] as u32;
                info.gapless = Some((delay, padding));
            }
        }
        return Some(info);
    }
    let v = 4 + 32;
    if frame.get(v..v + 4) == Some(b"VBRI") {
        return Some(Mp3Info { frames: Some(be32(frame, v + 14)), bytes: Some(be32(frame, v + 10)), toc: Vec::new(), gapless: None });
    }
    None
}

pub fn id3_len(b: &[u8]) -> Option<usize> {
    if b.len() < 10 || !b.starts_with(b"ID3") {
        return None;
    }
    let size = ((b[6] as usize & 0x7f) << 21) | ((b[7] as usize & 0x7f) << 14) | ((b[8] as usize & 0x7f) << 7) | (b[9] as usize & 0x7f);
    Some(10 + size + if b[5] & 0x10 != 0 { 10 } else { 0 })
}

fn parse_mp3(b: Vec<u8>) -> Result<AudioFile, String> {
    let mut o = id3_len(&b).unwrap_or(0);
    let mut end = b.len();
    if end >= 128 && &b[end - 128..end - 125] == b"TAG" {
        end -= 128;
    }
    let mut packets = Vec::new();
    let mut first = None;
    while o + 4 <= end {
        let h = u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        match mp3_frame(h) {
            Some(f) if f.len > 4 && o + f.len <= end => {
                if first.is_none() {
                    first = Some((f.rate, f.channels, f.samples, o));
                }
                packets.push((o, f.len as u32));
                o += f.len;
            }
            _ => {
                if first.is_some() && o + 4 > end {
                    break;
                }
                o += 1;
            }
        }
    }
    let (rate, channels, samples, start) = first.ok_or("no MPEG audio frames")?;
    let packets: Vec<(usize, u32)> = packets.into_iter().map(|(p, l)| (p - start, l)).collect();
    let data_len = packets.last().map(|(p, l)| p + *l as usize).unwrap_or(0);
    let max_packet = packets.iter().map(|p| p.1).max().unwrap_or(0);
    let frames = packets.len() as u64 * samples as u64;
    let format = Asbd { rate: rate as f64, format: MP3, flags: 0, bytes_per_packet: 0, frames_per_packet: samples, bytes_per_frame: 0, channels, bits: 0 };
    Ok(AudioFile { file_type: u32::from_be_bytes(*b"MPG3"), format, bytes: b, data_offset: start, data_len, packets, max_packet, frames, cookie: Vec::new(), packet_table: None })
}

pub const AAC: u32 = u32::from_be_bytes(*b"aac ");

pub struct M4aAudio {
    pub format: Asbd,
    pub packets: Vec<(u64, u32)>,
    pub cookie: Vec<u8>,
    pub packet_table: (i64, i32, i32),
    pub frames: u64,
}

pub fn m4a_file_type(ftyp: &[u8]) -> u32 {
    if ftyp.get(8..12) == Some(b"M4A ") {
        u32::from_be_bytes(*b"m4af")
    } else {
        u32::from_be_bytes(*b"mp4f")
    }
}

pub fn m4a_audio(b: &[u8]) -> Result<M4aAudio, String> {
    let tracks = super::movie::parse(b).map_err(|e| format!("AudioFile: {e}"))?;
    let Some(t) = tracks.into_iter().find(|t| &t.handler == b"soun") else {
        return Err("AudioFile: MPEG-4 file has no sound track".into());
    };
    if &t.format != b"mp4a" {
        return Err(format!("AudioFile: MPEG-4 audio codec '{}' is not implemented yet", String::from_utf8_lossy(&t.format)));
    }
    let object = t.config.first().map(|c| (c >> 3) as u32).unwrap_or(2);
    let format = Asbd { rate: t.rate.max(1) as f64, format: AAC, flags: object, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels: t.channels.max(1), bits: 0 };
    let packets: Vec<(u64, u32)> = t.samples.iter().map(|s| (s.offset, s.size)).collect();
    let frames = packets.len() as u64 * 1024;
    let packet_table = t.edit.map(|(media_time, dur)| {
        let priming = media_time.clamp(0, frames as i64) as i32;
        let valid = ((dur as f64) * t.rate.max(1) as f64 / t.movie_timescale.max(1) as f64).round() as i64;
        let valid = valid.clamp(0, frames as i64 - priming as i64);
        (valid, priming, (frames as i64 - priming as i64 - valid) as i32)
    });
    let packet_table = packet_table.unwrap_or((frames as i64, 0, 0));
    Ok(M4aAudio { format, packets, cookie: t.esds, packet_table, frames })
}

fn parse_m4a(b: Vec<u8>) -> Result<AudioFile, String> {
    let a = m4a_audio(&b)?;
    let packets: Vec<(usize, u32)> = a.packets.iter().map(|&(o, n)| (o as usize, n)).collect();
    let max_packet = packets.iter().map(|p| p.1).max().unwrap_or(0);
    let file_type = m4a_file_type(&b);
    let len = b.len();
    Ok(AudioFile { file_type, format: a.format, bytes: b, data_offset: 0, data_len: len, packets, max_packet, frames: a.frames, cookie: a.cookie, packet_table: Some(a.packet_table) })
}

const AAC_RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];

pub fn aac_rate(index: u32) -> Option<u32> {
    AAC_RATES.get(index as usize).copied()
}

pub fn aac_config(object: u32, rate: u32, channels: u32) -> Option<Vec<u8>> {
    let object = if (1..31).contains(&object) { object } else { 2 };
    if channels == 0 || channels > 7 {
        return None;
    }
    match AAC_RATES.iter().position(|r| *r == rate) {
        Some(i) => {
            let v = (object << 11) | ((i as u32) << 7) | (channels << 3);
            Some((v as u16).to_be_bytes().to_vec())
        }
        None => {
            let v = ((object as u64) << 35) | (15u64 << 31) | ((rate as u64) << 7) | ((channels as u64) << 3);
            Some(v.to_be_bytes()[3..].to_vec())
        }
    }
}

pub fn aac_cookie(config: &[u8], bitrate: u32) -> Vec<u8> {
    let mut dsi = vec![5u8, config.len() as u8];
    dsi.extend_from_slice(config);
    let mut dcd = vec![4u8, (13 + dsi.len()) as u8, 0x40, 0x15, 0, 0x18, 0];
    dcd.extend_from_slice(&bitrate.to_be_bytes());
    dcd.extend_from_slice(&bitrate.to_be_bytes());
    dcd.extend_from_slice(&dsi);
    let mut es = vec![3u8, (3 + dcd.len() + 3) as u8, 0, 0, 0];
    es.extend_from_slice(&dcd);
    es.extend_from_slice(&[6, 1, 2]);
    es
}

pub fn parse(b: Vec<u8>) -> Result<Option<AudioFile>, String> {
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        return parse_wave(b).map(Some);
    }
    if b.len() >= 12 && &b[0..4] == b"FORM" && (&b[8..12] == b"AIFF" || &b[8..12] == b"AIFC") {
        return parse_aiff(b).map(Some);
    }
    if b.len() >= 8 && &b[0..4] == b"caff" {
        return parse_caf(b).map(Some);
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        return parse_m4a(b).map(Some);
    }
    if b.starts_with(b"ID3") || (b.len() >= 4 && mp3_frame(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).is_some()) {
        return parse_mp3(b).map(Some);
    }
    Ok(None)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub files: std::collections::HashMap<GuestPtr, AudioFile>,
    #[serde(default)]
    writers: std::collections::HashMap<GuestPtr, Writer>,
}

const ERR_FORMAT: i32 = i32::from_be_bytes(*b"fmt?");
const ERR_PACKET_OFFSET: i32 = i32::from_be_bytes(*b"pck?");
const ERR_SIZE: i32 = i32::from_be_bytes(*b"!siz");
const ERR_UNSPECIFIED: i32 = i32::from_be_bytes(*b"wht?");
const ERR_OPERATION: i32 = i32::from_be_bytes(*b"op??");
const ERR_PERMISSIONS: i32 = i32::from_be_bytes(*b"prm?");
const ERR_PARAM: i32 = -50;
const ERR_EXISTS: i32 = -48;
const FLAG_ERASE_FILE: u32 = 1;
const AIFC_VERSION: u32 = 0xA280_5140;
const LAYOUT_USE_DESCRIPTIONS: u32 = 0;
const LAYOUT_USE_BITMAP: u32 = 0x10000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
enum Container {
    Wave,
    Aiff,
    Aifc,
    Caf,
}

impl Container {
    fn of(type_id: u32) -> Option<Container> {
        match &type_id.to_be_bytes() {
            b"WAVE" => Some(Container::Wave),
            b"AIFF" => Some(Container::Aiff),
            b"AIFC" => Some(Container::Aifc),
            b"caff" => Some(Container::Caf),
            _ => None,
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Writer {
    host: std::path::PathBuf,
    container: Container,
    layout: Vec<u8>,
    packet_info: Option<(i64, i32, i32)>,
}

fn packed_lpcm(f: &Asbd) -> bool {
    let frame = f.channels * f.bits.div_ceil(8);
    f.format == LPCM && f.rate > 0.0 && f.channels > 0 && f.bits > 0 && f.frames_per_packet == 1 && f.bytes_per_frame == frame && f.bytes_per_packet == frame
}

fn aifc_compression(f: &Asbd) -> Option<(&'static [u8; 4], &'static str)> {
    if f.format == IMA4 {
        return (f.channels > 0 && f.bytes_per_packet == 34 * f.channels && f.frames_per_packet == 64).then_some((b"ima4", "IMA 4:1"));
    }
    if !packed_lpcm(f) {
        return None;
    }
    let float = f.flags & FLAG_FLOAT != 0;
    let big = f.flags & FLAG_BIG_ENDIAN != 0;
    let signed = f.flags & FLAG_SIGNED != 0;
    match (float, big, f.bits) {
        (true, true, 32) => Some((b"fl32", "32-bit floating point")),
        (true, true, 64) => Some((b"fl64", "64-bit floating point")),
        (false, true, 8 | 16 | 24 | 32) if signed => Some((b"NONE", "not compressed")),
        (false, false, 16) if signed => Some((b"sowt", "")),
        _ => None,
    }
}

fn format_supported(c: Container, f: &Asbd) -> bool {
    let float = f.flags & FLAG_FLOAT != 0;
    let big = f.flags & FLAG_BIG_ENDIAN != 0;
    let signed = f.flags & FLAG_SIGNED != 0;
    match c {
        Container::Wave => packed_lpcm(f) && !big && if float { matches!(f.bits, 32 | 64) } else if f.bits == 8 { !signed } else { signed && matches!(f.bits, 16 | 24 | 32) },
        Container::Aiff => packed_lpcm(f) && big && !float && signed && matches!(f.bits, 8 | 16 | 24 | 32),
        Container::Aifc => aifc_compression(f).is_some(),
        Container::Caf => {
            if f.format == LPCM {
                packed_lpcm(f) && (!float || matches!(f.bits, 32 | 64))
            } else {
                f.rate > 0.0 && f.channels > 0 && f.frames_per_packet > 0
            }
        }
    }
}

fn extended80_bytes(v: f64) -> [u8; 10] {
    let mut out = [0u8; 10];
    if v <= 0.0 || !v.is_normal() {
        return out;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32 - 1023 + 16383;
    let mant = ((bits & ((1u64 << 52) - 1)) | (1u64 << 52)) << 11;
    out[..2].copy_from_slice(&(exp as u16).to_be_bytes());
    out[2..].copy_from_slice(&mant.to_be_bytes());
    out
}

fn chunk_be32(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
}

fn caf_chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(body.len() as u64).to_be_bytes());
    out.extend_from_slice(body);
}

fn caf_flags(f: &Asbd) -> u32 {
    if f.format == LPCM {
        (f.flags & FLAG_FLOAT) | if f.flags & FLAG_BIG_ENDIAN != 0 { 0 } else { 2 }
    } else {
        f.flags
    }
}

fn layout_to_be(layout: &[u8]) -> Vec<u8> {
    layout.chunks_exact(4).flat_map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]).to_be_bytes()).collect()
}

fn layout_channels(layout: &[u8]) -> u32 {
    let tag = le32(layout, 0);
    match tag {
        LAYOUT_USE_DESCRIPTIONS => le32(layout, 8),
        LAYOUT_USE_BITMAP => le32(layout, 4).count_ones(),
        t => t & 0xffff,
    }
}

fn file_frames(c: Container, f: &AudioFile) -> u64 {
    match c {
        Container::Wave | Container::Aiff => f.data_len as u64 / f.format.bytes_per_frame.max(1) as u64,
        Container::Aifc | Container::Caf => f.frames,
    }
}

fn caf_packet_info(w: &Writer, f: &AudioFile) -> (i64, i32, i32) {
    w.packet_info.unwrap_or((f.frames as i64, 0, 0))
}

fn build_header(w: &Writer, f: &AudioFile, finished: bool) -> Vec<u8> {
    let fmt = &f.format;
    let pad = if finished { f.data_len & 1 } else { 0 };
    let mut out = Vec::new();
    match w.container {
        Container::Wave => {
            let tag: u16 = if fmt.flags & FLAG_FLOAT != 0 { 3 } else { 1 };
            let mut body = Vec::new();
            body.extend_from_slice(&tag.to_le_bytes());
            body.extend_from_slice(&(fmt.channels as u16).to_le_bytes());
            body.extend_from_slice(&(fmt.rate as u32).to_le_bytes());
            body.extend_from_slice(&((fmt.rate as u32) * fmt.bytes_per_frame).to_le_bytes());
            body.extend_from_slice(&(fmt.bytes_per_frame as u16).to_le_bytes());
            body.extend_from_slice(&(fmt.bits as u16).to_le_bytes());
            out.extend_from_slice(b"RIFF");
            out.extend_from_slice(&((4 + 8 + body.len() + 8 + f.data_len + pad) as u32).to_le_bytes());
            out.extend_from_slice(b"WAVE");
            out.extend_from_slice(b"fmt ");
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            out.extend_from_slice(b"data");
            out.extend_from_slice(&(f.data_len as u32).to_le_bytes());
        }
        Container::Aiff | Container::Aifc => {
            let mut chunks = Vec::new();
            if w.container == Container::Aifc {
                chunk_be32(&mut chunks, b"FVER", &AIFC_VERSION.to_be_bytes());
            }
            let mut comm = Vec::new();
            comm.extend_from_slice(&(fmt.channels as u16).to_be_bytes());
            comm.extend_from_slice(&(file_frames(w.container, f) as u32).to_be_bytes());
            let bits = if fmt.format == IMA4 { 16 } else { fmt.bits };
            comm.extend_from_slice(&(bits as u16).to_be_bytes());
            comm.extend_from_slice(&extended80_bytes(fmt.rate));
            if w.container == Container::Aifc {
                if let Some((kind, name)) = aifc_compression(fmt) {
                    comm.extend_from_slice(kind);
                    comm.push(name.len() as u8);
                    comm.extend_from_slice(name.as_bytes());
                    if (name.len() + 1) & 1 != 0 {
                        comm.push(0);
                    }
                }
            }
            chunk_be32(&mut chunks, b"COMM", &comm);
            chunks.extend_from_slice(b"SSND");
            chunks.extend_from_slice(&((8 + f.data_len) as u32).to_be_bytes());
            chunks.extend_from_slice(&[0u8; 8]);
            out.extend_from_slice(b"FORM");
            out.extend_from_slice(&((4 + chunks.len() + f.data_len + pad) as u32).to_be_bytes());
            out.extend_from_slice(if w.container == Container::Aifc { b"AIFC" } else { b"AIFF" });
            out.extend_from_slice(&chunks);
        }
        Container::Caf => {
            out.extend_from_slice(b"caff");
            out.extend_from_slice(&1u16.to_be_bytes());
            out.extend_from_slice(&0u16.to_be_bytes());
            let mut desc = Vec::new();
            desc.extend_from_slice(&fmt.rate.to_bits().to_be_bytes());
            for v in [fmt.format, caf_flags(fmt), fmt.bytes_per_packet, fmt.frames_per_packet, fmt.channels, fmt.bits] {
                desc.extend_from_slice(&v.to_be_bytes());
            }
            caf_chunk(&mut out, b"desc", &desc);
            if !w.layout.is_empty() {
                caf_chunk(&mut out, b"chan", &layout_to_be(&w.layout));
            }
            if !f.cookie.is_empty() {
                caf_chunk(&mut out, b"kuki", &f.cookie);
            }
            out.extend_from_slice(b"data");
            let size = if finished { (f.data_len + 4) as u64 } else { u64::MAX };
            out.extend_from_slice(&size.to_be_bytes());
            out.extend_from_slice(&0u32.to_be_bytes());
        }
    }
    out
}

fn build_trailer(w: &Writer, f: &AudioFile) -> Vec<u8> {
    match w.container {
        Container::Wave | Container::Aiff | Container::Aifc => vec![0u8; f.data_len & 1],
        Container::Caf if f.format.bytes_per_packet == 0 => {
            let (valid, priming, remainder) = caf_packet_info(w, f);
            let mut body = Vec::new();
            body.extend_from_slice(&(f.packets.len() as u64).to_be_bytes());
            body.extend_from_slice(&valid.to_be_bytes());
            body.extend_from_slice(&priming.to_be_bytes());
            body.extend_from_slice(&remainder.to_be_bytes());
            for &(_, size) in &f.packets {
                let mut groups = vec![(size & 0x7f) as u8];
                let mut v = size >> 7;
                while v != 0 {
                    groups.push((v & 0x7f) as u8 | 0x80);
                    v >>= 7;
                }
                body.extend(groups.iter().rev());
            }
            let mut out = Vec::new();
            caf_chunk(&mut out, b"pakt", &body);
            out
        }
        Container::Caf => Vec::new(),
    }
}

fn finished_image(w: &Writer, f: &AudioFile) -> Vec<u8> {
    let mut image = build_header(w, f, true);
    image.extend_from_slice(f.data());
    image.extend_from_slice(&build_trailer(w, f));
    image
}

fn sync_writer(m: &mut Machine, h: GuestPtr, from: usize) -> bool {
    use std::io::{Seek, SeekFrom, Write};
    let Some(w) = m.fw.audiofile.writers.get(&h).cloned() else { return false };
    let Some(f) = m.fw.audiofile.files.get_mut(&h) else { return false };
    if w.container == Container::Caf {
        f.packet_table = Some(caf_packet_info(&w, f));
    }
    let header = build_header(&w, f, false);
    if header.len() != f.data_offset {
        let data = f.data().to_vec();
        f.bytes = header;
        f.data_offset = f.bytes.len();
        f.bytes.extend_from_slice(&data);
        return std::fs::write(&w.host, &f.bytes).is_ok();
    }
    f.bytes[..header.len()].copy_from_slice(&header);
    let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(&w.host) else { return false };
    let start = f.data_offset + from.min(f.data_len);
    let end = f.data_offset + f.data_len;
    file.write_all(&header).is_ok() && file.seek(SeekFrom::Start(start as u64)).is_ok() && file.write_all(&f.bytes[start..end]).is_ok()
}

fn create_with_url(m: &mut Machine) {
    let (url, type_id, fmt_ptr, flags, out): (Id, u32, GuestPtr, u32, GuestPtr) = m.args();
    if url == NIL || fmt_ptr == 0 || out == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let path_obj = msg(m, url, "path", &[]);
    if path_obj == NIL {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let path = crate::foundation::string::to_rust(m, path_obj);
    let Some(resolved) = m.fs.resolve(&path) else {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    };
    if !resolved.writable {
        m.ret_i32(ERR_PERMISSIONS);
        return;
    }
    let Some(container) = Container::of(type_id) else {
        m.ret_i32(ERR_TYPE);
        return;
    };
    let format = Asbd::read(m, fmt_ptr);
    if container == Container::Caf && format.format != LPCM && format.bytes_per_packet == 0 && format.frames_per_packet == 0 {
        m.crash("AudioFileCreateWithURL: CAF files with a variable number of frames per packet are not implemented yet");
    }
    if !format_supported(container, &format) {
        m.ret_i32(ERR_FORMAT);
        return;
    }
    if resolved.host.exists() && flags & FLAG_ERASE_FILE == 0 {
        m.ret_i32(ERR_EXISTS);
        return;
    }
    let w = Writer { host: resolved.host, container, layout: Vec::new(), packet_info: None };
    let mut f = AudioFile { file_type: type_id, format, bytes: Vec::new(), data_offset: 0, data_len: 0, packets: Vec::new(), max_packet: format.bytes_per_packet, frames: 0, cookie: Vec::new(), packet_table: None };
    if container == Container::Caf {
        f.packet_table = Some(caf_packet_info(&w, &f));
    }
    f.bytes = build_header(&w, &f, false);
    f.data_offset = f.bytes.len();
    if std::fs::write(&w.host, &f.bytes).is_err() {
        m.ret_i32(if w.host.parent().is_some_and(|p| p.is_dir()) { ERR_UNSPECIFIED } else { ERR_NOT_FOUND });
        return;
    }
    let h = m.alloc_static(4);
    m.fw.audiofile.files.insert(h, f);
    m.fw.audiofile.writers.insert(h, w);
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

fn writable_property(c: Container, id: u32) -> bool {
    match &id.to_be_bytes() {
        b"dfmt" | b"cmap" => true,
        b"mgic" | b"pnfo" => c == Container::Caf,
        _ => false,
    }
}

fn set_property(m: &mut Machine) {
    let (h, id, size, data): (GuestPtr, u32, u32, GuestPtr) = m.args();
    if !m.fw.audiofile.files.contains_key(&h) {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    let Some(w) = m.fw.audiofile.writers.get(&h).cloned() else {
        m.ret_i32(ERR_PERMISSIONS);
        return;
    };
    if data == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let name = id.to_be_bytes();
    if !writable_property(w.container, id) {
        if known_property(id) {
            m.ret_i32(ERR_PROPERTY);
            return;
        }
        m.crash(&format!("AudioFileSetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&name)));
    }
    let Some(f) = m.fw.audiofile.files.get(&h) else { return };
    let channels = f.format.channels;
    let written = f.data_len > 0;
    match &name {
        b"dfmt" => {
            if size < 40 {
                m.ret_i32(ERR_SIZE);
                return;
            }
            if written {
                m.ret_i32(ERR_OPERATION);
                return;
            }
            let format = Asbd::read(m, data);
            if !format_supported(w.container, &format) {
                m.ret_i32(ERR_FORMAT);
                return;
            }
            if let Some(f) = m.fw.audiofile.files.get_mut(&h) {
                f.format = format;
                f.max_packet = format.bytes_per_packet;
            }
        }
        b"mgic" => {
            let cookie = m.mem().bytes(data, size).to_vec();
            if let Some(f) = m.fw.audiofile.files.get_mut(&h) {
                f.cookie = cookie;
            }
        }
        b"pnfo" => {
            if size < 16 {
                m.ret_i32(ERR_SIZE);
                return;
            }
            let info = (m.mem().read_u64(data) as i64, m.mem().read_i32(data + 8), m.mem().read_i32(data + 12));
            if let Some(w) = m.fw.audiofile.writers.get_mut(&h) {
                w.packet_info = Some(info);
            }
        }
        _ => {
            if size < 12 {
                m.ret_i32(ERR_SIZE);
                return;
            }
            let layout = m.mem().bytes(data, size).to_vec();
            if layout_channels(&layout) != channels {
                m.ret_i32(ERR_FORMAT);
                return;
            }
            if w.container == Container::Caf {
                if let Some(w) = m.fw.audiofile.writers.get_mut(&h) {
                    w.layout = layout;
                }
            } else if channels > 2 {
                m.crash("AudioFileSetProperty: channel layouts for WAVE/AIFF files with more than two channels are not implemented yet");
            }
        }
    }
    let len = m.fw.audiofile.files.get(&h).map(|f| f.data_len).unwrap_or(0);
    let ok = sync_writer(m, h, len);
    m.ret_i32(if ok { 0 } else { ERR_UNSPECIFIED });
}

fn write_packets(m: &mut Machine) {
    let (h, _cache, num_bytes, descs, start, io_packets, buf): (GuestPtr, u32, u32, GuestPtr, i64, GuestPtr, GuestPtr) = m.args();
    if !m.fw.audiofile.files.contains_key(&h) {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    if !m.fw.audiofile.writers.contains_key(&h) {
        m.ret_i32(ERR_PERMISSIONS);
        return;
    }
    if io_packets == 0 || buf == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let want = m.mem().read_u32(io_packets);
    let Some(f) = m.fw.audiofile.files.get(&h) else { return };
    let fmt = f.format;
    let data_len = f.data_len;
    let have_packets = f.packets.len();
    let (count, from, chunks): (u32, usize, Vec<(usize, Vec<u8>)>) = if fmt.bytes_per_packet > 0 {
        let bpp = fmt.bytes_per_packet;
        let count = want.min(num_bytes / bpp);
        let at = start.max(0) as u64 * bpp as u64;
        if start < 0 || at > data_len as u64 {
            m.ret_i32(ERR_PACKET_OFFSET);
            return;
        }
        let bytes = if count > 0 { m.mem().bytes(buf, count * bpp).to_vec() } else { Vec::new() };
        (count, at as usize, vec![(at as usize, bytes)])
    } else {
        if descs == 0 {
            m.ret_i32(ERR_PARAM);
            return;
        }
        if start < 0 || start as usize != have_packets {
            m.ret_i32(ERR_PACKET_OFFSET);
            return;
        }
        let mut chunks = Vec::new();
        let mut at = data_len;
        for i in 0..want {
            let d = descs + i * 16;
            let off = m.mem().read_u64(d);
            let size = m.mem().read_u32(d + 12);
            if off + size as u64 > num_bytes as u64 {
                m.ret_i32(ERR_PARAM);
                return;
            }
            let bytes = if size > 0 { m.mem().bytes(buf + off as u32, size).to_vec() } else { Vec::new() };
            chunks.push((at, bytes));
            at += size as usize;
        }
        (want, data_len, chunks)
    };
    let Some(f) = m.fw.audiofile.files.get_mut(&h) else { return };
    for (at, bytes) in chunks {
        let s = f.data_offset + at;
        let e = s + bytes.len();
        if f.bytes.len() < e {
            f.bytes.resize(e, 0);
        }
        f.bytes[s..e].copy_from_slice(&bytes);
        f.data_len = f.data_len.max(at + bytes.len());
        if fmt.bytes_per_packet == 0 {
            f.packets.push((at, bytes.len() as u32));
            f.max_packet = f.max_packet.max(bytes.len() as u32);
        }
    }
    f.frames = if fmt.bytes_per_packet > 0 {
        (f.data_len as u64 / fmt.bytes_per_packet as u64) * fmt.frames_per_packet as u64
    } else {
        f.packets.len() as u64 * fmt.frames_per_packet as u64
    };
    let ok = sync_writer(m, h, from);
    m.mem_mut().write_u32(io_packets, count);
    m.ret_i32(if ok { 0 } else { ERR_UNSPECIFIED });
}

fn finish_writer(m: &mut Machine, h: GuestPtr) -> bool {
    let Some(w) = m.fw.audiofile.writers.remove(&h) else { return true };
    let Some(f) = m.fw.audiofile.files.get(&h) else { return false };
    let image = finished_image(&w, f);
    std::fs::write(&w.host, image).is_ok()
}

pub fn url_host_path(m: &mut Machine, url: Id) -> Option<std::path::PathBuf> {
    if url == NIL {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    if p == NIL {
        return None;
    }
    let path = crate::foundation::string::to_rust(m, p);
    m.fs.resolve(&path).map(|h| h.host)
}

fn open_url(m: &mut Machine) {
    let (url, _perm, _hint, out): (Id, u32, u32, GuestPtr) = m.args();
    let Some(host) = url_host_path(m, url) else {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    };
    let Ok(bytes) = std::fs::read(&host) else {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    };
    match parse(bytes) {
        Ok(Some(f)) => {
            let h = m.alloc_static(4);
            m.fw.audiofile.files.insert(h, f);
            m.mem_mut().write_u32(out, h);
            m.ret_i32(0);
        }
        Ok(None) => m.ret_i32(ERR_TYPE),
        Err(e) => m.crash(&e),
    }
}

fn open_with_callbacks(m: &mut Machine) {
    let (client, read_fn, _write_fn, size_fn, _set_size_fn, _hint, out): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if read_fn == 0 || size_fn == 0 || out == 0 {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    let (lo, hi) = m.call_guest(size_fn, &[client]);
    let total = ((hi as u64) << 32 | lo as u64) as i64;
    if total < 0 {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    let chunk = 64 * 1024u32;
    let buf = m.heap.alloc(chunk + 4);
    let actual = buf + chunk;
    let mut bytes = Vec::with_capacity(total as usize);
    while (bytes.len() as i64) < total {
        let pos = bytes.len() as u64;
        let want = chunk.min((total as u64 - pos) as u32);
        m.mem_mut().write_u32(actual, 0);
        let (status, _) = m.call_guest(read_fn, &[client, pos as u32, (pos >> 32) as u32, want, buf, actual]);
        let got = m.mem().read_u32(actual).min(want);
        if got > 0 {
            bytes.extend_from_slice(m.mem().bytes(buf, got));
        }
        if status as i32 != 0 || got == 0 {
            break;
        }
    }
    m.heap.free(buf);
    match parse(bytes) {
        Ok(Some(f)) => {
            let h = m.alloc_static(4);
            m.fw.audiofile.files.insert(h, f);
            m.mem_mut().write_u32(out, h);
            m.ret_i32(0);
        }
        Ok(None) => m.ret_i32(ERR_TYPE),
        Err(e) => m.crash(&e),
    }
}

fn close(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    let written = finish_writer(m, h);
    let r = if m.fw.audiofile.files.remove(&h).is_none() {
        ERR_BAD_PARAM
    } else if written {
        0
    } else {
        ERR_UNSPECIFIED
    };
    m.ret_i32(r);
}

fn property_size(f: &AudioFile, id: u32) -> Option<u32> {
    Some(match &id.to_be_bytes() {
        b"dfmt" => 40,
        b"flst" => 48,
        b"ffmt" | b"psze" | b"pkub" | b"brat" | b"optm" => 4,
        b"bcnt" | b"pcnt" | b"doff" | b"edur" => 8,
        b"cmap" if f.format.channels <= 2 => 12,
        b"mgic" if !f.cookie.is_empty() => f.cookie.len() as u32,
        b"pnfo" if f.packet_table.is_some() => 16,
        b"frpk" | b"pkfr" => 20,
        _ => return None,
    })
}

fn known_property(id: u32) -> bool {
    matches!(&id.to_be_bytes(), b"dfmt" | b"flst" | b"ffmt" | b"psze" | b"pkub" | b"brat" | b"optm" | b"bcnt" | b"pcnt" | b"doff" | b"edur" | b"cmap" | b"mgic" | b"pnfo" | b"frpk" | b"pkfr")
}

fn get_property_info(m: &mut Machine) {
    let (h, id, size_out, writable): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let Some(f) = m.fw.audiofile.files.get(&h) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    if !known_property(id) {
        m.crash(&format!("AudioFileGetPropertyInfo: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes())));
    }
    let Some(size) = property_size(f, id) else {
        m.ret_i32(ERR_PROPERTY);
        return;
    };
    if size_out != 0 {
        m.mem_mut().write_u32(size_out, size);
    }
    let can_write = m.fw.audiofile.writers.get(&h).is_some_and(|w| writable_property(w.container, id));
    if writable != 0 {
        m.mem_mut().write_u32(writable, can_write as u32);
    }
    m.ret_i32(0);
}

fn get_property(m: &mut Machine) {
    let (h, id, io_size, out): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if !known_property(id) {
        m.crash(&format!("AudioFileGetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes())));
    }
    let Some(f) = m.fw.audiofile.files.get(&h) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    let Some(size) = property_size(f, id) else {
        m.ret_i32(ERR_PROPERTY);
        return;
    };
    let avail = m.mem().read_u32(io_size);
    if avail < size {
        m.ret_i32(i32::from_be_bytes(*b"!siz"));
        return;
    }
    let format = f.format;
    let words: Vec<u8> = match &id.to_be_bytes() {
        b"ffmt" => f.file_type.to_le_bytes().to_vec(),
        b"psze" | b"pkub" => f.max_packet.to_le_bytes().to_vec(),
        b"brat" => ((f.data_len as f64 * 8.0 / f.duration().max(1e-9)) as u32).to_le_bytes().to_vec(),
        b"optm" => 1u32.to_le_bytes().to_vec(),
        b"frpk" | b"pkfr" => {
            let fpp = f.format.frames_per_packet.max(1) as i64;
            let a = m.mem().read_u64(out) as i64;
            let b = m.mem().read_u64(out + 8) as i64;
            let off = m.mem().read_u32(out + 16) as i64;
            let (frame, packet, rem) = if &id.to_be_bytes() == b"frpk" { (a, a.div_euclid(fpp), a.rem_euclid(fpp)) } else { (b * fpp + off, b, off) };
            [frame.to_le_bytes().to_vec(), packet.to_le_bytes().to_vec(), (rem as u32).to_le_bytes().to_vec()].concat()
        }
        b"pnfo" => {
            let (v, p, r) = f.packet_table.unwrap_or((0, 0, 0));
            [v.to_le_bytes().to_vec(), p.to_le_bytes().to_vec(), r.to_le_bytes().to_vec()].concat()
        }
        b"bcnt" => (f.data_len as u64).to_le_bytes().to_vec(),
        b"pcnt" => f.packet_count().to_le_bytes().to_vec(),
        b"doff" => (f.data_offset as u64).to_le_bytes().to_vec(),
        b"edur" => f.duration().to_le_bytes().to_vec(),
        b"cmap" => {
            let tag: u32 = if format.channels == 1 { (100 << 16) | 1 } else { (101 << 16) | 2 };
            [tag.to_le_bytes(), 0u32.to_le_bytes(), 0u32.to_le_bytes()].concat()
        }
        _ => Vec::new(),
    };
    let cookie = if &id.to_be_bytes() == b"mgic" { f.cookie.clone() } else { Vec::new() };
    if &id.to_be_bytes() == b"mgic" {
        m.mem_mut().write_bytes(out, &cookie);
    } else if &id.to_be_bytes() == b"dfmt" {
        format.write(m, out);
    } else if &id.to_be_bytes() == b"flst" {
        format.write(m, out);
        let tag: u32 = if format.channels == 1 { (100 << 16) | 1 } else { (101 << 16) | 2 };
        m.mem_mut().write_u32(out + 40, tag);
    } else {
        m.mem_mut().write_bytes(out, &words);
    }
    m.mem_mut().write_u32(io_size, size);
    m.ret_i32(0);
}

fn read_bytes(m: &mut Machine) {
    let (h, _cache, start, io_num, out): (GuestPtr, u32, i64, GuestPtr, GuestPtr) = m.args();
    let want = m.mem().read_u32(io_num) as usize;
    let Some(f) = m.fw.audiofile.files.get(&h) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    let data = f.data();
    let s = (start.max(0) as usize).min(data.len());
    let n = want.min(data.len() - s);
    let chunk = data[s..s + n].to_vec();
    m.mem_mut().write_bytes(out, &chunk);
    m.mem_mut().write_u32(io_num, n as u32);
    m.ret_i32(if n < want { ERR_EOF } else { 0 });
}

fn read_packets_into(m: &mut Machine, h: GuestPtr, bytes_out: GuestPtr, descs: GuestPtr, start: i64, io_packets: GuestPtr, out: GuestPtr, capacity: Option<u32>) {
    let want = m.mem().read_u32(io_packets) as u64;
    let Some(f) = m.fw.audiofile.files.get(&h) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    let total = f.packet_count();
    let first = (start.max(0) as u64).min(total);
    let mut count = want.min(total - first);
    let mut blob = Vec::new();
    let mut list = Vec::new();
    if f.packets.is_empty() {
        let bpp = f.format.bytes_per_packet.max(1) as u64;
        if let Some(cap) = capacity {
            count = count.min(cap as u64 / bpp);
        }
        let s = (first * bpp) as usize;
        let e = ((first + count) * bpp) as usize;
        blob.extend_from_slice(&f.data()[s..e.min(f.data_len)]);
    } else {
        let mut taken = 0;
        for &(off, len) in f.packets.iter().skip(first as usize).take(count as usize) {
            if capacity.is_some_and(|c| blob.len() + len as usize > c as usize) {
                break;
            }
            list.push((blob.len() as u64, len));
            let at = f.data_offset + off;
            blob.extend_from_slice(&f.bytes[at..at + len as usize]);
            taken += 1;
        }
        count = taken;
    }
    m.mem_mut().write_bytes(out, &blob);
    if bytes_out != 0 {
        m.mem_mut().write_u32(bytes_out, blob.len() as u32);
    }
    if descs != 0 {
        for (i, (off, len)) in list.iter().enumerate() {
            let d = descs + i as u32 * 16;
            m.mem_mut().write_u64(d, *off);
            m.mem_mut().write_u32(d + 8, 0);
            m.mem_mut().write_u32(d + 12, *len);
        }
    }
    m.mem_mut().write_u32(io_packets, count as u32);
    m.ret_i32(0);
}

fn read_packets(m: &mut Machine) {
    let (h, _cache, bytes_out, descs, start, io_packets, out): (GuestPtr, u32, GuestPtr, GuestPtr, i64, GuestPtr, GuestPtr) = m.args();
    read_packets_into(m, h, bytes_out, descs, start, io_packets, out, None);
}

fn read_packet_data(m: &mut Machine) {
    let (h, _cache, io_bytes, descs, start, io_packets, out): (GuestPtr, u32, GuestPtr, GuestPtr, i64, GuestPtr, GuestPtr) = m.args();
    let cap = m.mem().read_u32(io_bytes);
    read_packets_into(m, h, io_bytes, descs, start, io_packets, out, Some(cap));
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_AudioFileOpenURL", open_url),
    ("_AudioFileOpenWithCallbacks", open_with_callbacks),
    ("_AudioFileClose", close),
    ("_AudioFileGetPropertyInfo", get_property_info),
    ("_AudioFileGetProperty", get_property),
    ("_AudioFormatGetProperty", format_get_property),
    ("_AudioFileReadBytes", read_bytes),
    ("_AudioFileReadPackets", read_packets),
    ("_AudioFileReadPacketData", read_packet_data),
    ("_AudioFileCreateWithURL", create_with_url),
    ("_AudioFileSetProperty", set_property),
    ("_AudioFileWritePackets", write_packets),
];

fn format_get_property(m: &mut Machine) {
    let (id, spec_size, spec, io_size, out): (u32, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    match &id.to_be_bytes() {
        b"fpfl" => {
            let playable = [LPCM, MP3, AAC, u32::from_be_bytes(*b"ima4")];
            let first = (0..spec_size / 48).find(|i| playable.contains(&m.mem().read_u32(spec + i * 48 + 8)));
            let Some(i) = first else {
                m.ret_i32(i32::from_be_bytes(*b"fmt?"));
                return;
            };
            if m.mem().read_u32(io_size) < 4 {
                m.ret_i32(i32::from_be_bytes(*b"!siz"));
                return;
            }
            m.mem_mut().write_u32(out, i);
            m.mem_mut().write_u32(io_size, 4);
            m.ret_i32(0);
        }
        _ => m.crash(&format!("AudioFormatGetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes()))),
    }
}

#[cfg(test)]
mod writer_tests {
    use super::*;

    fn writer(container: Container) -> Writer {
        Writer { host: std::path::PathBuf::new(), container, layout: Vec::new(), packet_info: None }
    }

    fn written(w: &Writer, format: Asbd, data: &[u8], packets: Vec<(usize, u32)>, frames: u64) -> AudioFile {
        let mut f = AudioFile { file_type: 0, format, bytes: Vec::new(), data_offset: 0, data_len: 0, packets, max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None };
        f.bytes = build_header(w, &f, false);
        f.data_offset = f.bytes.len();
        f.bytes.extend_from_slice(data);
        f.data_len = data.len();
        f
    }

    #[test]
    fn lpcm_files_round_trip_through_the_reader() {
        let samples: Vec<u8> = (0..400u32).map(|i| (i * 7) as u8).collect();
        let cases = [
            (Container::Wave, Asbd::lpcm(44100, 2, 16, false, false), *b"WAVE"),
            (Container::Aiff, Asbd::lpcm(22050, 1, 16, false, true), *b"AIFF"),
            (Container::Aifc, Asbd::lpcm(48000, 2, 16, false, false), *b"AIFC"),
            (Container::Caf, Asbd::lpcm(32000, 2, 32, true, false), *b"caff"),
        ];
        for (container, format, kind) in cases {
            assert!(format_supported(container, &format), "{container:?}");
            let w = writer(container);
            let frames = samples.len() as u64 / format.bytes_per_frame as u64;
            let mut f = written(&w, format, &samples, Vec::new(), frames);
            f.frames = frames;
            let back = parse(finished_image(&w, &f)).unwrap().unwrap();
            assert_eq!(back.file_type.to_be_bytes(), kind);
            assert_eq!(back.data(), &samples[..]);
            assert_eq!(back.format.rate, format.rate);
            assert_eq!(back.format.channels, format.channels);
            assert_eq!(back.format.bits, format.bits);
            assert_eq!(back.format.flags & FLAG_BIG_ENDIAN, format.flags & FLAG_BIG_ENDIAN);
            assert_eq!(back.frames, frames);
        }
        assert!(!format_supported(Container::Wave, &Asbd::lpcm(44100, 2, 16, false, true)));
        assert!(!format_supported(Container::Aiff, &Asbd::lpcm(44100, 2, 32, true, true)));
    }

    #[test]
    fn variable_packet_caf_gets_a_packet_table() {
        let format = Asbd { rate: 44100.0, format: AAC, flags: 2, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels: 2, bits: 0 };
        assert!(format_supported(Container::Caf, &format));
        let sizes = [300u32, 5, 200];
        let mut data = Vec::new();
        let mut packets = Vec::new();
        for (i, n) in sizes.iter().enumerate() {
            packets.push((data.len(), *n));
            data.extend(std::iter::repeat_n(i as u8 + 1, *n as usize));
        }
        let mut w = writer(Container::Caf);
        w.packet_info = Some((3000, 2112, 960));
        let mut f = written(&w, format, &data, packets, 3 * 1024);
        f.cookie = vec![3, 1, 2];
        let back = parse(finished_image(&w, &f)).unwrap().unwrap();
        assert_eq!(back.packets.iter().map(|p| p.1).collect::<Vec<_>>(), sizes.to_vec());
        assert_eq!(back.packet_table, Some((3000, 2112, 960)));
        assert_eq!(back.cookie, vec![3, 1, 2]);
        assert_eq!(back.frames, 3 * 1024);
        assert_eq!(back.data(), &data[..]);
    }

    #[test]
    fn extended_float_encodes_sample_rates() {
        for rate in [8000.0, 22050.0, 44100.0, 48000.0, 96000.0] {
            assert_eq!(extended80(&extended80_bytes(rate)), rate);
        }
    }
}

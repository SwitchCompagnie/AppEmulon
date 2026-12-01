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
        let mem = m.mem_mut();
        mem.write_f64(p, self.rate);
        mem.write_u32(p + 8, self.format);
        mem.write_u32(p + 12, self.flags);
        mem.write_u32(p + 16, self.bytes_per_packet);
        mem.write_u32(p + 20, self.frames_per_packet);
        mem.write_u32(p + 24, self.bytes_per_frame);
        mem.write_u32(p + 28, self.channels);
        mem.write_u32(p + 32, self.bits);
        mem.write_u32(p + 36, 0);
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
    let mut tag = le16(&b, f);
    let channels = le16(&b, f + 2);
    let rate = le32(&b, f + 4);
    let bits = le16(&b, f + 14);
    if tag == 0xfffe {
        tag = le16(&b, f + 24);
    }
    let format = match tag {
        1 => Asbd::lpcm(rate, channels, bits, false, false),
        3 => Asbd::lpcm(rate, channels, bits, true, false),
        t => return Err(format!("AudioFile: WAVE format tag {t:#x} is not implemented yet")),
    };
    let frames = dlen as u64 / format.bytes_per_frame.max(1) as u64;
    Ok(AudioFile { file_type: u32::from_be_bytes(*b"WAVE"), format, bytes: b, data_offset: doff, data_len: dlen, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None })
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
    let channels = be16(&b, c);
    let bits = be16(&b, c + 6);
    let rate = extended80(b.get(c + 8..c + 18).unwrap_or(&[])) as u32;
    let mut big = true;
    let mut float = false;
    if compressed {
        match b.get(c + 18..c + 22) {
            Some(b"NONE") | Some(b"twos") => {}
            Some(b"sowt") => big = false,
            Some(b"fl32") | Some(b"FL32") => float = true,
            Some(b"ima4") => {
                let ch = channels.max(1);
                let end = (doff + dlen).min(b.len());
                let pcm = decode_ima4(&b[doff..end], ch as usize);
                let format = Asbd::lpcm(rate, ch, 16, false, false);
                let frames = pcm.len() as u64 / format.bytes_per_frame.max(1) as u64;
                let len = pcm.len();
                return Ok(AudioFile { file_type: u32::from_be_bytes(*b"AIFC"), format, bytes: pcm, data_offset: 0, data_len: len, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None });
            }
            Some(k) => return Err(format!("AudioFile: AIFC compression {} is not implemented yet", String::from_utf8_lossy(k))),
            None => return Err("AIFC file with truncated COMM chunk".into()),
        }
    }
    let format = Asbd::lpcm(rate, channels, bits, float, big);
    let frames = dlen as u64 / format.bytes_per_frame.max(1) as u64;
    Ok(AudioFile { file_type: u32::from_be_bytes(*b"AIFF"), format, bytes: b, data_offset: doff, data_len: dlen, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None })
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
    let rate = f64::from_bits(be64(&b, d));
    let format_id = be32(&b, d + 8);
    let flags = be32(&b, d + 12);
    let bpp = be32(&b, d + 16);
    let fpp = be32(&b, d + 20);
    let channels = be32(&b, d + 24);
    let bits = be32(&b, d + 28);
    if format_id == AAC {
        let (po, plen) = pakt.ok_or("AudioFile: AAC CAF file without a packet table (pakt chunk)")?;
        if plen < 24 {
            return Err("AudioFile: truncated CAF packet table".into());
        }
        let count = be64(&b, po) as usize;
        let valid = be64(&b, po + 8) as i64;
        let priming = be32(&b, po + 16) as i32;
        let remainder = be32(&b, po + 20) as i32;
        let mut q = po + 24;
        let end = po + plen;
        let mut packets = Vec::with_capacity(count);
        let mut at = 0usize;
        for _ in 0..count {
            let mut n = 0u32;
            loop {
                let c = *b.get(q).filter(|_| q < end).ok_or("AudioFile: truncated CAF packet table")?;
                q += 1;
                n = (n << 7) | (c & 0x7f) as u32;
                if c & 0x80 == 0 {
                    break;
                }
            }
            if at + n as usize > dlen {
                return Err("AudioFile: CAF packet table points past the audio data".into());
            }
            packets.push((at, n));
            at += n as usize;
        }
        let fpp = fpp.max(1);
        let max_packet = packets.iter().map(|p| p.1).max().unwrap_or(0);
        let frames = packets.len() as u64 * fpp as u64;
        let format = Asbd { rate, format: AAC, flags, bytes_per_packet: 0, frames_per_packet: fpp, bytes_per_frame: 0, channels: channels.max(1), bits: 0 };
        return Ok(AudioFile { file_type: u32::from_be_bytes(*b"caff"), format, bytes: b, data_offset: doff, data_len: dlen, packets, max_packet, frames, cookie: kuki, packet_table: Some((valid, priming, remainder)) });
    }
    if format_id == u32::from_be_bytes(*b"ima4") {
        let channels = channels.max(1);
        let pcm = decode_ima4(&b[doff..doff + dlen], channels as usize);
        let format = Asbd::lpcm(rate as u32, channels, 16, false, false);
        let frames = pcm.len() as u64 / format.bytes_per_frame.max(1) as u64;
        let len = pcm.len();
        return Ok(AudioFile { file_type: u32::from_be_bytes(*b"caff"), format, bytes: pcm, data_offset: 0, data_len: len, packets: Vec::new(), max_packet: format.bytes_per_packet, frames, cookie: Vec::new(), packet_table: None });
    }
    if format_id != LPCM {
        return Err(format!("AudioFile: CAF data format {} is not implemented yet", String::from_utf8_lossy(&format_id.to_be_bytes())));
    }
    let little = flags & 2 != 0;
    let format = Asbd { rate, format: LPCM, flags: (flags & !2) | if little { 0 } else { FLAG_BIG_ENDIAN } | FLAG_PACKED, bytes_per_packet: bpp, frames_per_packet: fpp.max(1), bytes_per_frame: bpp, channels, bits };
    let frames = dlen as u64 / bpp.max(1) as u64;
    Ok(AudioFile { file_type: u32::from_be_bytes(*b"caff"), format, bytes: b, data_offset: doff, data_len: dlen, packets: Vec::new(), max_packet: bpp, frames, cookie: Vec::new(), packet_table: None })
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

fn decode_ima4(data: &[u8], channels: usize) -> Vec<u8> {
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

fn mp3_header(h: u32) -> Option<(u32, u32, u32, usize)> {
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
    Some((rate, channels, samples, len as usize))
}

fn parse_mp3(b: Vec<u8>) -> Result<AudioFile, String> {
    let mut o = 0usize;
    if b.starts_with(b"ID3") && b.len() >= 10 {
        let size = ((b[6] as usize & 0x7f) << 21) | ((b[7] as usize & 0x7f) << 14) | ((b[8] as usize & 0x7f) << 7) | (b[9] as usize & 0x7f);
        o = 10 + size + if b[5] & 0x10 != 0 { 10 } else { 0 };
    }
    let mut end = b.len();
    if end >= 128 && &b[end - 128..end - 125] == b"TAG" {
        end -= 128;
    }
    let mut packets = Vec::new();
    let mut first = None;
    while o + 4 <= end {
        let h = u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        match mp3_header(h) {
            Some((rate, channels, samples, len)) if len > 4 && o + len <= end => {
                if first.is_none() {
                    first = Some((rate, channels, samples, o));
                }
                packets.push((o, len as u32));
                o += len;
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

fn parse_m4a(b: Vec<u8>) -> Result<AudioFile, String> {
    let tracks = super::movie::parse(&b).map_err(|e| format!("AudioFile: {e}"))?;
    let Some(t) = tracks.into_iter().find(|t| &t.handler == b"soun") else {
        return Err("AudioFile: MPEG-4 file has no sound track".into());
    };
    if &t.format != b"mp4a" {
        return Err(format!("AudioFile: MPEG-4 audio codec '{}' is not implemented yet", String::from_utf8_lossy(&t.format)));
    }
    let object = t.config.first().map(|c| (c >> 3) as u32).unwrap_or(2);
    let format = Asbd { rate: t.rate.max(1) as f64, format: AAC, flags: object, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels: t.channels.max(1), bits: 0 };
    let packets: Vec<(usize, u32)> = t.samples.iter().map(|s| (s.offset as usize, s.size)).collect();
    let max_packet = packets.iter().map(|p| p.1).max().unwrap_or(0);
    let frames = packets.len() as u64 * 1024;
    let file_type = if b.get(8..12) == Some(b"M4A ") { u32::from_be_bytes(*b"m4af") } else { u32::from_be_bytes(*b"mp4f") };
    let len = b.len();
    let packet_table = t.edit.map(|(media_time, dur)| {
        let priming = media_time.clamp(0, frames as i64) as i32;
        let valid = ((dur as f64) * t.rate.max(1) as f64 / t.movie_timescale.max(1) as f64).round() as i64;
        let valid = valid.clamp(0, frames as i64 - priming as i64);
        (valid, priming, (frames as i64 - priming as i64 - valid) as i32)
    });
    let packet_table = packet_table.or(Some((frames as i64, 0, 0)));
    Ok(AudioFile { file_type, format, bytes: b, data_offset: 0, data_len: len, packets, max_packet, frames, cookie: t.esds, packet_table })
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
    if b.starts_with(b"ID3") || (b.len() >= 4 && mp3_header(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).is_some()) {
        return parse_mp3(b).map(Some);
    }
    Ok(None)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    pub files: std::collections::HashMap<GuestPtr, AudioFile>,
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
    let r = if m.fw.audiofile.files.remove(&h).is_some() { 0 } else { ERR_BAD_PARAM };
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
    if writable != 0 {
        m.mem_mut().write_u32(writable, 0);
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

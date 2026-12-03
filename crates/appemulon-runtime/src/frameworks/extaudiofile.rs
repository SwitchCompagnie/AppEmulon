use super::audiofile::{parse, url_host_path, Asbd, LPCM};
use crate::objc::Id;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const FILE_DATA_FORMAT: u32 = u32::from_be_bytes(*b"ffmt");
const CLIENT_DATA_FORMAT: u32 = u32::from_be_bytes(*b"cfmt");
const FILE_LENGTH_FRAMES: u32 = u32::from_be_bytes(*b"#frm");
const AUDIO_CONVERTER: u32 = u32::from_be_bytes(*b"acnv");
const ERR_NOT_FOUND: i32 = -43;
const ERR_UNSUPPORTED_TYPE: i32 = 0x7479703F;
const ERR_BAD_PROPERTY: i32 = 0x70726f70;
const ERR_PARAM: i32 = -50;
const FLAG_FLOAT: u32 = 1;
const FLAG_BIG_ENDIAN: u32 = 2;
const FLAG_SIGNED: u32 = 4;
const FLAG_NON_INTERLEAVED: u32 = 32;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ExtFile {
    file_format: Asbd,
    client: Option<Asbd>,
    frames: Vec<f32>,
    rate: f64,
    pos: usize,
    converter: GuestPtr,
    #[serde(default)]
    resampled: Option<Vec<f32>>,
}

impl ExtFile {
    fn client_frames(&self) -> &[f32] {
        self.resampled.as_deref().unwrap_or(&self.frames)
    }

    fn client_ratio(&self) -> f64 {
        match (&self.resampled, self.client) {
            (Some(_), Some(c)) if self.rate > 0.0 => c.rate / self.rate,
            _ => 1.0,
        }
    }
}

fn resample(frames: &[f32], from: f64, to: f64) -> Vec<f32> {
    let n = frames.len() / 2;
    if n == 0 || from <= 0.0 || to <= 0.0 {
        return Vec::new();
    }
    let out_len = ((n as f64) * to / from).round() as usize;
    let step = from / to;
    let mut out = Vec::with_capacity(out_len * 2);
    for k in 0..out_len {
        let pos = k as f64 * step;
        let i = (pos as usize).min(n - 1);
        let t = (pos - i as f64) as f32;
        let j = (i + 1).min(n - 1);
        for c in 0..2 {
            let a = frames[i * 2 + c];
            let b = frames[j * 2 + c];
            out.push(a + (b - a) * t);
        }
    }
    out
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    files: HashMap<GuestPtr, ExtFile>,
}

fn decode_file(bytes: Vec<u8>, ext: &str) -> Result<(Asbd, Vec<f32>, u32, f64), i32> {
    let parsed = parse(bytes.clone()).map_err(|_| ERR_UNSUPPORTED_TYPE)?;
    if let Some(f) = &parsed {
        if f.format.format == LPCM {
            let frames = super::audiofile::pcm_to_stereo(&f.format, f.data());
            return Ok((f.format, frames, f.format.channels.max(1), f.format.rate));
        }
        if f.format.format == super::audiofile::IMA4 {
            let channels = f.format.channels.max(1);
            let pcm = super::audiofile::decode_ima4(f.data(), channels as usize);
            let frames = super::audiofile::pcm_to_stereo(&Asbd::lpcm(f.format.rate as u32, channels, 16, false, false), &pcm);
            return Ok((f.format, frames, channels, f.format.rate));
        }
    }
    let sound = super::mixer::decode(bytes, ext).map_err(|_| ERR_UNSUPPORTED_TYPE)?;
    let channels = if sound.mono { 1 } else { 2 };
    let format = match parsed {
        Some(f) => f.format,
        None => Asbd::lpcm(sound.rate, channels, 16, false, false),
    };
    Ok((format, sound.frames, format.channels.max(1), sound.rate as f64))
}

fn open_url(m: &mut Machine) {
    let (url, out): (Id, GuestPtr) = m.args();
    let Some(host) = url_host_path(m, url) else {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    };
    let Ok(bytes) = std::fs::read(&host) else {
        m.ret_i32(ERR_NOT_FOUND);
        return;
    };
    let ext = host.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (file_format, frames, channels, rate) = match decode_file(bytes, &ext) {
        Ok(v) => v,
        Err(e) => {
            m.ret_i32(e);
            return;
        }
    };
    if channels > 2 {
        m.crash(&format!("ExtAudioFileOpenURL: files with {channels} channels are not implemented yet"));
    }
    let h = m.heap.alloc(16);
    m.fw.extaudiofile.files.insert(h, ExtFile { file_format, client: None, frames, rate, pos: 0, converter: 0, resampled: None });
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

fn type_extension(file_type: u32) -> &'static str {
    match &file_type.to_be_bytes() {
        b"WAVE" => "wav",
        b"AIFF" | b"AIFC" => "aif",
        b"caff" => "caf",
        b"MPG3" => "mp3",
        b"adts" => "aac",
        _ => "m4a",
    }
}

fn wrap_audio_file_id(m: &mut Machine) {
    let (id, for_writing, out): (GuestPtr, bool, GuestPtr) = m.args();
    if for_writing {
        m.crash("ExtAudioFileWrapAudioFileID for writing is not implemented yet");
    }
    let Some((format, file_type, bytes, lpcm)) = m.fw.audiofile.files.get(&id).map(|f| {
        let lpcm = (f.format.format == LPCM).then(|| super::audiofile::pcm_to_stereo(&f.format, f.data()));
        (f.format, f.file_type, f.bytes.clone(), lpcm)
    }) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let (file_format, frames, channels, rate) = match lpcm {
        Some(frames) => (format, frames, format.channels.max(1), format.rate),
        None => match decode_file(bytes, type_extension(file_type)) {
            Ok(v) => v,
            Err(e) => {
                m.ret_i32(e);
                return;
            }
        },
    };
    if channels > 2 {
        m.crash(&format!("ExtAudioFileWrapAudioFileID: files with {channels} channels are not implemented yet"));
    }
    let h = m.heap.alloc(16);
    m.fw.extaudiofile.files.insert(h, ExtFile { file_format, client: None, frames, rate, pos: 0, converter: 0, resampled: None });
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

fn dispose(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let Some(file) = m.fw.extaudiofile.files.remove(&f) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    if file.converter != 0 {
        super::audioconverter::dispose_internal(m, file.converter);
    }
    m.heap.free(f);
    m.ret_i32(0);
}

fn get_property(m: &mut Machine) {
    let (f, id, size_p, out): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let Some((file_format, client, total)) = m.fw.extaudiofile.files.get(&f).map(|x| (x.file_format, x.client, x.frames.len() / 2)) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    match id {
        FILE_DATA_FORMAT | CLIENT_DATA_FORMAT => {
            let fmt = if id == FILE_DATA_FORMAT { file_format } else { client.unwrap_or(file_format) };
            fmt.write(m, out);
            if size_p != 0 {
                m.mem_mut().write_u32(size_p, 40);
            }
        }
        FILE_LENGTH_FRAMES => {
            m.mem_mut().write_u64(out, total as u64);
            if size_p != 0 {
                m.mem_mut().write_u32(size_p, 8);
            }
        }
        AUDIO_CONVERTER => {
            let existing = m.fw.extaudiofile.files.get(&f).map(|x| x.converter).unwrap_or(0);
            let conv = if existing != 0 {
                existing
            } else {
                let c = super::audioconverter::new_internal(m, file_format, client.unwrap_or(file_format));
                if let Some(x) = m.fw.extaudiofile.files.get_mut(&f) {
                    x.converter = c;
                }
                c
            };
            m.mem_mut().write_u32(out, conv);
            if size_p != 0 {
                m.mem_mut().write_u32(size_p, 4);
            }
        }
        _ => m.crash(&format!("ExtAudioFileGetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes()))),
    }
    m.ret_i32(0);
}

fn set_property(m: &mut Machine) {
    let (f, id, _size, data): (GuestPtr, u32, u32, GuestPtr) = m.args();
    if !m.fw.extaudiofile.files.contains_key(&f) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    if id != CLIENT_DATA_FORMAT {
        m.crash(&format!("ExtAudioFileSetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes())));
    }
    let c = Asbd::read(m, data);
    if c.format != LPCM {
        m.ret_i32(ERR_BAD_PROPERTY);
        return;
    }
    if !(1..=2).contains(&c.channels) || ![8, 16, 32].contains(&c.bits) {
        m.crash(&format!("ExtAudioFileSetProperty: client format with {} channels of {} bits is not implemented yet", c.channels, c.bits));
    }
    if c.rate.is_nan() || c.rate <= 0.0 {
        m.ret_i32(ERR_BAD_PROPERTY);
        return;
    }
    if let Some(x) = m.fw.extaudiofile.files.get_mut(&f) {
        let ratio = x.client_ratio();
        let played = (x.pos as f64 / ratio).round() as usize;
        x.resampled = ((c.rate - x.rate).abs() > 0.5).then(|| resample(&x.frames, x.rate, c.rate));
        x.client = Some(c);
        let ratio = x.client_ratio();
        x.pos = ((played as f64 * ratio).round() as usize).min(x.client_frames().len() / 2);
    }
    m.ret_i32(0);
}

fn encode(v: f32, c: &Asbd) -> Vec<u8> {
    let v = v.clamp(-1.0, 1.0);
    let mut b = match (c.bits, c.flags & FLAG_FLOAT != 0) {
        (32, true) => v.to_le_bytes().to_vec(),
        (32, false) => ((v as f64 * 2147483647.0) as i32).to_le_bytes().to_vec(),
        (16, _) => ((v * 32767.0) as i16).to_le_bytes().to_vec(),
        _ if c.flags & FLAG_SIGNED != 0 => vec![(v * 127.0) as i8 as u8],
        _ => vec![((v * 127.0) as i32 + 128) as u8],
    };
    if c.flags & FLAG_BIG_ENDIAN != 0 {
        b.reverse();
    }
    b
}

fn read(m: &mut Machine) {
    let (f, frames_p, abl): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    let want = m.mem().read_u32(frames_p) as usize;
    let Some((client, pos, raw_total, conv, ratio)) = m.fw.extaudiofile.files.get(&f).map(|x| (x.client.unwrap_or(x.file_format), x.pos, x.client_frames().len() / 2, x.converter, x.client_ratio())) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let (lead, trail) = if conv != 0 { super::audioconverter::prime_of(m, conv) } else { (0, 0) };
    let lead = ((lead as f64 * ratio).round() as usize).min(raw_total);
    let trail = (trail as f64 * ratio).round() as usize;
    let total = raw_total.saturating_sub(lead).saturating_sub(trail);
    if client.format != LPCM {
        m.crash("ExtAudioFileRead on a compressed file without an LPCM client format is not implemented yet");
    }
    let n = want.min(total.saturating_sub(pos));
    let nbuf = m.mem().read_u32(abl);
    let non_interleaved = client.flags & FLAG_NON_INTERLEAVED != 0;
    let width = client.bits.div_ceil(8) as usize;
    let mut fit = n;
    for i in 0..nbuf {
        let b = abl + 4 + 12 * i;
        let cap = m.mem().read_u32(b + 4) as usize;
        let per_frame = if non_interleaved { width } else { width * client.channels as usize };
        fit = fit.min(cap / per_frame.max(1));
    }
    let samples: Vec<f32> = m.fw.extaudiofile.files.get(&f).map(|x| x.client_frames()[(lead + pos) * 2..(lead + pos + fit) * 2].to_vec()).unwrap_or_default();
    for i in 0..nbuf {
        let b = abl + 4 + 12 * i;
        let data = m.mem().read_u32(b + 8);
        let mut out = Vec::new();
        for fr in 0..fit {
            if non_interleaved {
                out.extend(encode(samples[fr * 2 + (i as usize).min(1)], &client));
            } else {
                for ch in 0..client.channels as usize {
                    out.extend(encode(samples[fr * 2 + ch.min(1)], &client));
                }
            }
        }
        m.mem_mut().write_bytes(data, &out);
        m.mem_mut().write_u32(b + 4, out.len() as u32);
    }
    if let Some(x) = m.fw.extaudiofile.files.get_mut(&f) {
        x.pos += fit;
    }
    m.mem_mut().write_u32(frames_p, fit as u32);
    m.ret_i32(0);
}

fn seek(m: &mut Machine) {
    let (f, frame): (GuestPtr, i64) = m.args();
    let Some(total) = m.fw.extaudiofile.files.get(&f).map(|x| x.client_frames().len() / 2) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    if frame < 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    if let Some(x) = m.fw.extaudiofile.files.get_mut(&f) {
        x.pos = (frame as usize).min(total);
    }
    m.ret_i32(0);
}

fn tell(m: &mut Machine) {
    let (f, out): (GuestPtr, GuestPtr) = m.args();
    let Some(pos) = m.fw.extaudiofile.files.get(&f).map(|x| x.pos) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    if out != 0 {
        m.mem_mut().write_u64(out, pos as u64);
    }
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_ExtAudioFileSeek", seek),
    ("_ExtAudioFileTell", tell),
    ("_ExtAudioFileOpenURL", open_url),
    ("_ExtAudioFileWrapAudioFileID", wrap_audio_file_id),
    ("_ExtAudioFileDispose", dispose),
    ("_ExtAudioFileGetProperty", get_property),
    ("_ExtAudioFileSetProperty", set_property),
    ("_ExtAudioFileRead", read),
];

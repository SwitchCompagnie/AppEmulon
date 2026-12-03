use super::audiofile::{Asbd, LPCM, MP3};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_MP3};
use symphonia::core::formats::Packet;

const AAC: u32 = u32::from_be_bytes(*b"aac ");
const FLAG_FLOAT: u32 = 1;
const FLAG_BIG_ENDIAN: u32 = 2;
const FLAG_SIGNED: u32 = 4;
const FLAG_NON_INTERLEAVED: u32 = 32;
const ERR_FORMAT_NOT_SUPPORTED: i32 = i32::from_be_bytes(*b"fmt?");
const ERR_BAD_PARAM: i32 = -50;
const PROP_DECOMPRESSION_COOKIE: u32 = u32::from_be_bytes(*b"dmgc");

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Converter {
    src: Asbd,
    dst: Asbd,
    pending: Vec<f32>,
    pos: f64,
    eof: bool,
    #[serde(skip)]
    decoder: Option<Box<dyn Decoder>>,
    cookie: Vec<u8>,
    prime: (u32, u32),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    converters: HashMap<GuestPtr, Converter>,
}

fn fraction_bits(f: &Asbd) -> u32 {
    (f.flags >> 7) & 0x3f
}

fn read_sample(b: &[u8], f: &Asbd) -> f32 {
    let w = b.len();
    let big = f.flags & FLAG_BIG_ENDIAN != 0;
    let mut v: u32 = 0;
    for i in 0..w {
        let byte = if big { b[i] } else { b[w - 1 - i] };
        v = (v << 8) | byte as u32;
    }
    if f.flags & FLAG_FLOAT != 0 {
        return if w == 4 { f32::from_bits(v) } else { 0.0 };
    }
    if w == 1 && f.flags & FLAG_SIGNED == 0 {
        return (v as f32 - 128.0) / 128.0;
    }
    let shift = 32 - 8 * w as u32;
    let s = ((v << shift) as i32) >> shift;
    let frac = fraction_bits(f);
    if frac > 0 {
        return s as f32 / (1u32 << frac) as f32;
    }
    s as f32 / (1i64 << (8 * w - 1)) as f32
}

fn write_sample(v: f32, f: &Asbd) -> Vec<u8> {
    let w = f.bits.div_ceil(8).max(1) as usize;
    let v = v.clamp(-1.0, 1.0);
    let raw: u32 = if f.flags & FLAG_FLOAT != 0 {
        v.to_bits()
    } else if w == 1 && f.flags & FLAG_SIGNED == 0 {
        ((v * 127.0) + 128.0) as u32
    } else {
        let frac = fraction_bits(f);
        let scaled = if frac > 0 { (v * (1u32 << frac) as f32) as i64 } else { (v * ((1i64 << (8 * w - 1)) - 1) as f32) as i64 };
        scaled as u32
    };
    let mut out = vec![0u8; w];
    for (i, slot) in out.iter_mut().enumerate() {
        let byte = (raw >> (8 * i)) as u8;
        *slot = byte;
    }
    if f.flags & FLAG_BIG_ENDIAN != 0 {
        out.reverse();
    }
    out
}

fn to_stereo(samples_by_channel: &[f32], channels: usize) -> (f32, f32) {
    match channels {
        0 => (0.0, 0.0),
        1 => (samples_by_channel[0], samples_by_channel[0]),
        _ => (samples_by_channel[0], samples_by_channel[1]),
    }
}

fn new(m: &mut Machine) {
    let (src, dst, out): (GuestPtr, GuestPtr, GuestPtr) = m.args();
    if src == 0 || dst == 0 || out == 0 {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    let s = Asbd::read(m, src);
    let d = Asbd::read(m, dst);
    if d.format != LPCM || !matches!(s.format, LPCM | MP3 | AAC) {
        m.ret_i32(ERR_FORMAT_NOT_SUPPORTED);
        return;
    }
    if d.channels > 2 || s.channels > 2 {
        m.crash(&format!("AudioConverter with {} source and {} destination channels is not implemented", s.channels, d.channels));
    }
    let h = m.heap.alloc(16);
    m.fw.audioconverter.converters.insert(h, Converter { src: s, dst: d, pending: Vec::new(), pos: 0.0, eof: false, decoder: None, cookie: Vec::new(), prime: (0, 0) });
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

pub fn new_internal(m: &mut Machine, src: Asbd, dst: Asbd) -> GuestPtr {
    let h = m.heap.alloc(16);
    m.fw.audioconverter.converters.insert(h, Converter { src, dst, pending: Vec::new(), pos: 0.0, eof: false, decoder: None, cookie: Vec::new(), prime: (0, 0) });
    h
}

pub fn prime_of(m: &Machine, h: GuestPtr) -> (u32, u32) {
    m.fw.audioconverter.converters.get(&h).map(|x| x.prime).unwrap_or((0, 0))
}

pub fn dispose_internal(m: &mut Machine, h: GuestPtr) {
    if m.fw.audioconverter.converters.remove(&h).is_some() {
        m.heap.free(h);
    }
}

const PROP_PRIME_INFO: u32 = u32::from_be_bytes(*b"prim");

fn get_property(m: &mut Machine) {
    let (c, id, size_p, out): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    if !m.fw.audioconverter.converters.contains_key(&c) {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    match id {
        PROP_PRIME_INFO => {
            let (lead, trail) = m.fw.audioconverter.converters.get(&c).map(|x| x.prime).unwrap_or((0, 0));
            if out != 0 {
                m.mem_mut().write_u32(out, lead);
                m.mem_mut().write_u32(out + 4, trail);
            }
            if size_p != 0 {
                m.mem_mut().write_u32(size_p, 8);
            }
        }
        _ => m.crash(&format!("AudioConverterGetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes()))),
    }
    m.ret_i32(0);
}

fn dispose(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    if m.fw.audioconverter.converters.remove(&c).is_some() {
        m.heap.free(c);
        m.ret_i32(0);
    } else {
        m.ret_i32(ERR_BAD_PARAM);
    }
}

fn reset(m: &mut Machine) {
    let (c,): (GuestPtr,) = m.args();
    match m.fw.audioconverter.converters.get_mut(&c) {
        Some(x) => {
            x.pending.clear();
            x.pos = 0.0;
            x.eof = false;
            x.decoder = None;
            m.ret_i32(0);
        }
        None => m.ret_i32(ERR_BAD_PARAM),
    }
}

fn set_property(m: &mut Machine) {
    let (c, id, size, data): (GuestPtr, u32, u32, GuestPtr) = m.args();
    let bytes = m.mem().bytes(data, size).to_vec();
    let Some(x) = m.fw.audioconverter.converters.get_mut(&c) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    match id {
        PROP_DECOMPRESSION_COOKIE => {
            x.cookie = bytes;
            m.ret_i32(0);
        }
        PROP_PRIME_INFO if bytes.len() >= 8 => {
            x.prime = (u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]), u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]));
            m.ret_i32(0);
        }
        other => m.crash(&format!("AudioConverterSetProperty: property '{}' is not implemented yet", String::from_utf8_lossy(&other.to_be_bytes()))),
    }
}

fn decode_packets(x: &mut Converter, packets: &[Vec<u8>]) -> Result<Vec<f32>, String> {
    if x.decoder.is_none() {
        let mut params = CodecParameters::new();
        if x.src.format == AAC {
            let config = super::movie::cookie_config(&x.cookie).ok_or("AAC AudioConverter without a magic cookie (kAudioConverterDecompressionMagicCookie)")?;
            params.for_codec(CODEC_TYPE_AAC).with_sample_rate(x.src.rate as u32).with_extra_data(config.into_boxed_slice());
        } else {
            params.for_codec(CODEC_TYPE_MP3).with_sample_rate(x.src.rate as u32);
        }
        x.decoder = Some(symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).map_err(|e| format!("AudioConverter decoder: {e}"))?);
    }
    let Some(dec) = x.decoder.as_mut() else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for p in packets {
        let packet = Packet::new_from_slice(0, 0, 0, p);
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("AudioConverter decode: {e}")),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for f in buf.samples().chunks(ch) {
            let (l, r) = to_stereo(f, ch);
            out.push(l);
            out.push(r);
        }
    }
    Ok(out)
}

fn pull_input(m: &mut Machine, c: GuestPtr, proc_: GuestPtr, user: GuestPtr) -> Result<i32, String> {
    let Some(src) = m.fw.audioconverter.converters.get(&c).map(|x| x.src) else { return Ok(ERR_BAD_PARAM) };
    let ask: u32 = if src.format == LPCM { 1024 } else { 1 };
    let scratch = m.heap.alloc(64);
    m.mem_mut().fill(scratch, 0, 64);
    let count = scratch;
    let descs = scratch + 4;
    let abl = scratch + 8;
    let nbuf = if src.format == LPCM && src.flags & FLAG_NON_INTERLEAVED != 0 { src.channels.max(1) } else { 1 };
    m.mem_mut().write_u32(count, ask);
    m.mem_mut().write_u32(abl, nbuf);
    for i in 0..nbuf {
        m.mem_mut().write_u32(abl + 4 + i * 12, if nbuf > 1 { 1 } else { src.channels.max(1) });
    }
    let status = m.call_guest(proc_, &[c, count, abl, descs, user]).0 as i32;
    let got = m.mem().read_u32(count);
    let mut fresh = Vec::new();
    if got > 0 {
        if src.format == LPCM {
            let w = src.bits.div_ceil(8).max(1) as usize;
            if nbuf > 1 {
                let bufs: Vec<Vec<u8>> = (0..nbuf).map(|i| {
                    let b = abl + 4 + i * 12;
                    let size = m.mem().read_u32(b + 4);
                    let data = m.mem().read_u32(b + 8);
                    if data == 0 { Vec::new() } else { m.mem().bytes(data, size).to_vec() }
                }).collect();
                let frames = bufs.iter().map(|b| b.len() / w).min().unwrap_or(0).min(got as usize);
                for fr in 0..frames {
                    let vals: Vec<f32> = bufs.iter().map(|b| read_sample(&b[fr * w..fr * w + w], &src)).collect();
                    let (l, r) = to_stereo(&vals, vals.len());
                    fresh.push(l);
                    fresh.push(r);
                }
            } else {
                let size = m.mem().read_u32(abl + 8);
                let data = m.mem().read_u32(abl + 12);
                let bytes = if data == 0 { Vec::new() } else { m.mem().bytes(data, size).to_vec() };
                fresh = interleaved_frames(&bytes, &src, got as usize);
            }
        } else {
            let size = m.mem().read_u32(abl + 8);
            let data = m.mem().read_u32(abl + 12);
            let bytes = if data == 0 { Vec::new() } else { m.mem().bytes(data, size).to_vec() };
            let dptr = m.mem().read_u32(descs);
            let packets: Vec<Vec<u8>> = if dptr != 0 {
                (0..got)
                    .filter_map(|i| {
                        let d = dptr + i * 16;
                        let start = m.mem().read_u64(d) as usize;
                        let len = m.mem().read_u32(d + 12) as usize;
                        bytes.get(start..start + len).map(|s| s.to_vec())
                    })
                    .collect()
            } else {
                vec![bytes]
            };
            let Some(x) = m.fw.audioconverter.converters.get_mut(&c) else { return Ok(ERR_BAD_PARAM) };
            fresh = decode_packets(x, &packets)?;
        }
    }
    m.heap.free(scratch);
    if let Some(x) = m.fw.audioconverter.converters.get_mut(&c) {
        x.pending.extend_from_slice(&fresh);
        if got == 0 || status != 0 {
            x.eof = true;
        }
    }
    Ok(status)
}

fn fill_complex(m: &mut Machine) {
    let (c, proc_, user, io_packets, out_abl, _out_descs): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some((src, dst)) = m.fw.audioconverter.converters.get(&c).map(|x| (x.src, x.dst)) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    let want = m.mem().read_u32(io_packets) as usize;
    let step = src.rate.max(1.0) / dst.rate.max(1.0);
    let mut out: Vec<f32> = Vec::with_capacity(want * 2);
    let mut last_status = 0;
    while out.len() / 2 < want {
        let (pos, have, eof) = {
            let x = &m.fw.audioconverter.converters[&c];
            (x.pos, x.pending.len() / 2, x.eof)
        };
        if pos as usize + 1 >= have && !eof {
            match pull_input(m, c, proc_, user) {
                Ok(s) => last_status = s,
                Err(e) => m.crash(&e),
            }
            continue;
        }
        if pos as usize >= have {
            break;
        }
        let x = m.fw.audioconverter.converters.get_mut(&c).expect("converter");
        let i = x.pos as usize;
        let t = (x.pos - x.pos.floor()) as f32;
        for ch in 0..2 {
            let a = x.pending[i * 2 + ch];
            let b = if i + 1 < have { x.pending[(i + 1) * 2 + ch] } else { a };
            out.push(a + (b - a) * t);
        }
        x.pos += step;
    }
    if let Some(x) = m.fw.audioconverter.converters.get_mut(&c) {
        let k = (x.pos as usize).min(x.pending.len() / 2);
        x.pending.drain(..k * 2);
        x.pos -= k as f64;
    }
    let frames = out.len() / 2;
    let nbuf = m.mem().read_u32(out_abl);
    let non_interleaved = dst.flags & FLAG_NON_INTERLEAVED != 0;
    for b in 0..nbuf {
        let entry = out_abl + 4 + b * 12;
        let data = m.mem().read_u32(entry + 8);
        if data == 0 {
            continue;
        }
        let bytes = encode_frames(&out, &dst, b, non_interleaved);
        let cap = m.mem().read_u32(entry + 4) as usize;
        let n = bytes.len().min(cap.max(bytes.len()));
        m.mem_mut().write_bytes(data, &bytes[..n]);
        m.mem_mut().write_u32(entry + 4, n as u32);
    }
    m.mem_mut().write_u32(io_packets, frames as u32);
    m.ret_i32(if frames == 0 { last_status } else { 0 });
}

fn interleaved_frames(bytes: &[u8], src: &Asbd, limit: usize) -> Vec<f32> {
    let w = src.bits.div_ceil(8).max(1) as usize;
    let ch = src.channels.max(1) as usize;
    let frame = w * ch;
    let frames = (bytes.len() / frame).min(limit);
    let mut out = Vec::with_capacity(frames * 2);
    for fr in 0..frames {
        let vals: Vec<f32> = (0..ch).map(|k| read_sample(&bytes[fr * frame + k * w..fr * frame + k * w + w], src)).collect();
        let (l, r) = to_stereo(&vals, ch);
        out.push(l);
        out.push(r);
    }
    out
}

fn encode_frames(out: &[f32], dst: &Asbd, b: u32, non_interleaved: bool) -> Vec<u8> {
    let frames = out.len() / 2;
    let w = dst.bits.div_ceil(8).max(1) as usize;
    let ch = dst.channels.max(1) as usize;
    let mut bytes = Vec::with_capacity(frames * w * ch);
    for fr in 0..frames {
        let (l, r) = (out[fr * 2], out[fr * 2 + 1]);
        if non_interleaved {
            bytes.extend(write_sample(if b == 0 { l } else { r }, dst));
        } else if ch == 1 {
            bytes.extend(write_sample((l + r) * 0.5, dst));
        } else {
            bytes.extend(write_sample(l, dst));
            bytes.extend(write_sample(r, dst));
        }
    }
    bytes
}

fn resample(input: &[f32], step: f64) -> Vec<f32> {
    let have = input.len() / 2;
    if have == 0 || step == 1.0 {
        return input.to_vec();
    }
    let n = (have as f64 / step).floor() as usize;
    let mut out = Vec::with_capacity(n * 2);
    for k in 0..n {
        let pos = k as f64 * step;
        let i = (pos as usize).min(have - 1);
        let t = (pos - pos.floor()) as f32;
        for ch in 0..2 {
            let a = input[i * 2 + ch];
            let b = if i + 1 < have { input[(i + 1) * 2 + ch] } else { a };
            out.push(a + (b - a) * t);
        }
    }
    out
}

fn convert_buffer(m: &mut Machine) {
    let (c, in_size, input, io_out_size, output): (GuestPtr, u32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some((src, dst)) = m.fw.audioconverter.converters.get(&c).map(|x| (x.src, x.dst)) else {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    };
    if io_out_size == 0 || (in_size > 0 && input == 0) || output == 0 {
        m.ret_i32(ERR_BAD_PARAM);
        return;
    }
    if src.format != LPCM || ((src.flags | dst.flags) & FLAG_NON_INTERLEAVED != 0 && (src.channels > 1 || dst.channels > 1)) {
        m.ret_i32(ERR_FORMAT_NOT_SUPPORTED);
        return;
    }
    let bytes = if in_size == 0 { Vec::new() } else { m.mem().bytes(input, in_size).to_vec() };
    let frames = interleaved_frames(&bytes, &src, usize::MAX);
    let out = resample(&frames, src.rate.max(1.0) / dst.rate.max(1.0));
    let encoded = encode_frames(&out, &dst, 0, false);
    let out_frame = (dst.bits.div_ceil(8).max(1) * dst.channels.max(1)) as usize;
    let cap = m.mem().read_u32(io_out_size) as usize;
    let n = encoded.len().min(cap / out_frame * out_frame);
    m.mem_mut().write_bytes(output, &encoded[..n]);
    m.mem_mut().write_u32(io_out_size, n as u32);
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_AudioConverterNew", new),
    ("_AudioConverterDispose", dispose),
    ("_AudioConverterReset", reset),
    ("_AudioConverterSetProperty", set_property),
    ("_AudioConverterGetProperty", get_property),
    ("_AudioConverterFillComplexBuffer", fill_complex),
    ("_AudioConverterConvertBuffer", convert_buffer),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn asbd(b: &mut Bench, rate: f64, flags: u32, channels: u32, bits: u32) -> u32 {
        let p = b.alloc(40);
        let frame = channels * bits / 8;
        let mut v = rate.to_le_bytes().to_vec();
        for x in [super::LPCM, flags, frame, 1, frame, channels, bits, 0] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        b.write(p, &v);
        p
    }

    #[test]
    fn convert_buffer_turns_stereo_float_into_mono_int16() {
        let mut b = Bench::new();
        let src = asbd(&mut b, 44100.0, super::FLAG_FLOAT, 2, 32);
        let dst = asbd(&mut b, 44100.0, super::FLAG_SIGNED, 1, 16);
        let out = b.alloc(4);
        assert_eq!(b.call_u32("_AudioConverterNew", &[src, dst, out]), 0);
        let c = b.read_u32(out);
        let samples: [f32; 8] = [0.5, 0.5, -0.5, -0.5, 1.0, 0.0, 0.0, 0.0];
        let bytes: Vec<u8> = samples.iter().flat_map(|x| x.to_le_bytes()).collect();
        let input = b.bytes(&bytes);
        let output = b.alloc(64);
        let size = b.alloc(4);
        b.write(size, &64u32.to_le_bytes());
        assert_eq!(b.call_u32("_AudioConverterConvertBuffer", &[c, bytes.len() as u32, input, size, output]), 0);
        assert_eq!(b.read_u32(size), 8);
        let got: Vec<i16> = b.read(output, 8).chunks(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect();
        assert_eq!(got, vec![16383, -16383, 16383, 0]);
        b.write(size, &4u32.to_le_bytes());
        assert_eq!(b.call_u32("_AudioConverterConvertBuffer", &[c, bytes.len() as u32, input, size, output]), 0);
        assert_eq!(b.read_u32(size), 4);
        assert_eq!(b.call_u32("_AudioConverterDispose", &[c]), 0);
    }
}

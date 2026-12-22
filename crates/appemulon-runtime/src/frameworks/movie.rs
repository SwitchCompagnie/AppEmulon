use openh264::decoder::{Decoder, DecoderConfig, Flush};
use openh264::OpenH264API;
use openh264::formats::YUVSource;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecParameters, DecoderOptions, CODEC_TYPE_AAC};
use symphonia::core::formats::Packet;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Sample {
    pub offset: u64,
    pub size: u32,
    pub dts: i64,
    pub cts: i64,
    pub sync: bool,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Track {
    pub handler: [u8; 4],
    pub format: [u8; 4],
    pub timescale: u32,
    pub samples: Vec<Sample>,
    pub config: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub rate: u32,
    pub esds: Vec<u8>,
    pub movie_timescale: u32,
    pub edit: Option<(i64, u64)>,
    pub sample_bits: u32,
}

#[derive(Default)]
struct Tables {
    stts: Vec<(u32, u32)>,
    ctts: Vec<(u32, i32)>,
    stss: Option<Vec<u32>>,
    stsc: Vec<(u32, u32)>,
    sizes: Vec<u32>,
    chunks: Vec<u64>,
}

fn be16(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
}

fn be32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn boxes(b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut o = 0usize;
    while o + 8 <= b.len() {
        let Some(size) = be32(b, o) else { break };
        let mut kind = [0u8; 4];
        kind.copy_from_slice(&b[o + 4..o + 8]);
        let (header, total) = match size {
            0 => (8usize, b.len() - o),
            1 => match be64(b, o + 8) {
                Some(s) => (16usize, s as usize),
                None => break,
            },
            s => (8usize, s as usize),
        };
        if total < header || o + total > b.len() {
            break;
        }
        out.push((kind, &b[o + header..o + total]));
        o += total;
    }
    out
}

fn child<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(b).into_iter().find(|(k, _)| k == kind).map(|(_, d)| d)
}

fn find_deep<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    for (k, d) in boxes(b) {
        if &k == kind {
            return Some(d);
        }
        if let Some(f) = find_deep(d, kind) {
            return Some(f);
        }
    }
    None
}

pub fn cookie_config(cookie: &[u8]) -> Option<Vec<u8>> {
    if cookie.first() == Some(&3) {
        let mut d = vec![0u8; 4];
        d.extend_from_slice(cookie);
        esds_config(&d)
    } else if cookie.len() >= 2 {
        Some(cookie.to_vec())
    } else {
        None
    }
}

fn esds_config(d: &[u8]) -> Option<Vec<u8>> {
    let mut o = 4usize;
    let read_len = |o: &mut usize| -> Option<usize> {
        let mut n = 0usize;
        for _ in 0..4 {
            let c = *d.get(*o)?;
            *o += 1;
            n = (n << 7) | (c & 0x7f) as usize;
            if c & 0x80 == 0 {
                break;
            }
        }
        Some(n)
    };
    while o < d.len() {
        let tag = d[o];
        o += 1;
        let len = read_len(&mut o)?;
        match tag {
            3 => {
                let flags = *d.get(o + 2)?;
                o += 3;
                if flags & 0x80 != 0 {
                    o += 2;
                }
                if flags & 0x40 != 0 {
                    o += 1 + *d.get(o)? as usize;
                }
                if flags & 0x20 != 0 {
                    o += 2;
                }
            }
            4 => o += 13,
            5 => return d.get(o..o + len).map(|s| s.to_vec()),
            _ => o += len,
        }
    }
    None
}

fn sample_entry(track: &mut Track, stsd: &[u8]) {
    let Some(entry) = boxes(stsd.get(8..).unwrap_or(&[])).into_iter().next() else {
        return;
    };
    track.format = entry.0;
    let e = entry.1;
    if &track.handler == b"vide" {
        track.width = be16(e, 24).unwrap_or(0) as u32;
        track.height = be16(e, 26).unwrap_or(0) as u32;
        if let Some(c) = e.get(78..).and_then(|rest| child(rest, b"avcC")) {
            track.config = c.to_vec();
        }
    } else if &track.handler == b"soun" {
        let version = be16(e, 8).unwrap_or(0);
        track.channels = be16(e, 16).unwrap_or(1) as u32;
        track.sample_bits = be16(e, 18).unwrap_or(16) as u32;
        track.rate = be32(e, 24).unwrap_or(0) >> 16;
        let skip = match version {
            1 => 28 + 16,
            2 => 28 + 36,
            _ => 28,
        };
        if version == 2 {
            if let Some(r) = be64(e, 32) {
                track.rate = f64::from_bits(r) as u32;
            }
            track.channels = be32(e, 40).unwrap_or(1);
        }
        if let Some(d) = e.get(skip..).and_then(|rest| find_deep(rest, b"esds")) {
            track.esds = d.get(4..).unwrap_or(&[]).to_vec();
            if let Some(c) = esds_config(d) {
                track.config = c;
            }
        }
    }
}

fn parse_tables(stbl: &[u8]) -> Tables {
    let mut t = Tables::default();
    for (k, d) in boxes(stbl) {
        let n = be32(d, 4).unwrap_or(0) as usize;
        match &k {
            b"stts" => t.stts = (0..n).filter_map(|i| Some((be32(d, 8 + i * 8)?, be32(d, 12 + i * 8)?))).collect(),
            b"ctts" => t.ctts = (0..n).filter_map(|i| Some((be32(d, 8 + i * 8)?, be32(d, 12 + i * 8)? as i32))).collect(),
            b"stss" => t.stss = Some((0..n).filter_map(|i| be32(d, 8 + i * 4)).collect()),
            b"stsc" => t.stsc = (0..n).filter_map(|i| Some((be32(d, 8 + i * 12)?, be32(d, 12 + i * 12)?))).collect(),
            b"stsz" => {
                let fixed = be32(d, 4).unwrap_or(0);
                let count = be32(d, 8).unwrap_or(0) as usize;
                t.sizes = if fixed != 0 { vec![fixed; count] } else { (0..count).filter_map(|i| be32(d, 12 + i * 4)).collect() };
            }
            b"stco" => t.chunks = (0..n).filter_map(|i| be32(d, 8 + i * 4).map(|v| v as u64)).collect(),
            b"co64" => t.chunks = (0..n).filter_map(|i| be64(d, 8 + i * 8)).collect(),
            _ => {}
        }
    }
    t
}

fn build_samples(t: &Tables) -> Vec<Sample> {
    let mut out = Vec::with_capacity(t.sizes.len());
    let mut index = 0usize;
    for (ci, &base) in t.chunks.iter().enumerate() {
        let chunk_no = ci as u32 + 1;
        let per = t.stsc.iter().rev().find(|(first, _)| *first <= chunk_no).map(|(_, n)| *n).unwrap_or(0);
        let mut off = base;
        for _ in 0..per {
            let Some(&size) = t.sizes.get(index) else { break };
            out.push(Sample { offset: off, size, dts: 0, cts: 0, sync: true });
            off += size as u64;
            index += 1;
        }
    }
    let mut dts = 0i64;
    let mut i = 0usize;
    for &(count, delta) in &t.stts {
        for _ in 0..count {
            if let Some(s) = out.get_mut(i) {
                s.dts = dts;
                s.cts = dts;
            }
            dts += delta as i64;
            i += 1;
        }
    }
    let mut i = 0usize;
    for &(count, off) in &t.ctts {
        for _ in 0..count {
            if let Some(s) = out.get_mut(i) {
                s.cts = s.dts + off as i64;
            }
            i += 1;
        }
    }
    if let Some(sync) = &t.stss {
        for s in out.iter_mut() {
            s.sync = false;
        }
        for &n in sync {
            if let Some(s) = out.get_mut(n as usize - 1) {
                s.sync = true;
            }
        }
    }
    out
}

pub fn parse(file: &[u8]) -> Result<Vec<Track>, String> {
    let moov = child(file, b"moov").ok_or("movie file has no moov atom")?;
    let movie_timescale = child(moov, b"mvhd").and_then(|h| if h.first() == Some(&1) { be32(h, 20) } else { be32(h, 12) }).unwrap_or(1).max(1);
    let mut tracks = Vec::new();
    for (k, trak) in boxes(moov) {
        if &k != b"trak" {
            continue;
        }
        let Some(mdia) = child(trak, b"mdia") else { continue };
        let mut track = Track { movie_timescale, ..Track::default() };
        if let Some(elst) = child(trak, b"edts").and_then(|e| child(e, b"elst")) {
            let v1 = elst.first() == Some(&1);
            let n = be32(elst, 4).unwrap_or(0) as usize;
            let mut o = 8usize;
            for _ in 0..n {
                let (dur, mt, step) = if v1 { (be64(elst, o).unwrap_or(0), be64(elst, o + 8).unwrap_or(0) as i64, 20) } else { (be32(elst, o).unwrap_or(0) as u64, be32(elst, o + 4).unwrap_or(0) as i32 as i64, 12) };
                o += step;
                if mt >= 0 {
                    track.edit = Some((mt, dur));
                    break;
                }
            }
        }
        if let Some(h) = child(mdia, b"hdlr") {
            track.handler.copy_from_slice(h.get(8..12).unwrap_or(b"    "));
        }
        if let Some(mdhd) = child(mdia, b"mdhd") {
            track.timescale = if mdhd.first() == Some(&1) { be32(mdhd, 20) } else { be32(mdhd, 12) }.unwrap_or(1).max(1);
        }
        let Some(stbl) = child(mdia, b"minf").and_then(|minf| child(minf, b"stbl")) else { continue };
        if let Some(stsd) = child(stbl, b"stsd") {
            sample_entry(&mut track, stsd);
        }
        track.samples = build_samples(&parse_tables(stbl));
        tracks.push(track);
    }
    Ok(tracks)
}

pub struct Video {
    decoder: Option<Decoder>,
    native: Option<super::nativevideo::NativeVideo>,
    header: Vec<u8>,
    length_size: usize,
    samples: Vec<Sample>,
    timescale: f64,
    pub next: usize,
    pub display: Vec<f64>,
    pub shown: usize,
    pub width: u32,
    pub height: u32,
    decoded: bool,
}

fn new_decoder() -> Result<Decoder, String> {
    let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
    Decoder::with_api_config(OpenH264API::from_source(), config).map_err(|e| format!("H.264 decoder: {e}"))
}

fn avcc_header(c: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let length_size = (*c.get(4).ok_or("bad avcC")? & 3) as usize + 1;
    let mut out = Vec::new();
    let mut o = 5usize;
    let sps = (*c.get(o).ok_or("bad avcC")? & 0x1f) as usize;
    o += 1;
    for _ in 0..sps {
        let n = be16(c, o).ok_or("bad avcC")? as usize;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(c.get(o + 2..o + 2 + n).ok_or("bad avcC")?);
        o += 2 + n;
    }
    let pps = *c.get(o).ok_or("bad avcC")? as usize;
    o += 1;
    for _ in 0..pps {
        let n = be16(c, o).ok_or("bad avcC")? as usize;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(c.get(o + 2..o + 2 + n).ok_or("bad avcC")?);
        o += 2 + n;
    }
    Ok((out, length_size))
}

fn annexb(length_size: usize, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut o = 0usize;
    while o + length_size <= data.len() {
        let mut n = 0usize;
        for k in 0..length_size {
            n = (n << 8) | data[o + k] as usize;
        }
        o += length_size;
        if o + n > data.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&data[o..o + n]);
        o += n;
    }
    out
}

impl Video {
    pub fn new(track: &Track, file: &[u8]) -> Result<Video, String> {
        let (decoder, native, header, length_size) = match &track.format {
            b"avc1" => {
                let (header, length_size) = avcc_header(&track.config)?;
                (Some(new_decoder()?), None, header, length_size)
            }
            b"mp4v" => (None, Some(super::nativevideo::NativeVideo::new(file)?), Vec::new(), 4),
            other => return Err(format!("unsupported video codec {}", String::from_utf8_lossy(other))),
        };
        let timescale = track.timescale as f64;
        let mut display: Vec<f64> = track.samples.iter().map(|s| s.cts as f64 / timescale).collect();
        display.sort_by(|a, b| a.total_cmp(b));
        let first = display.first().copied().unwrap_or(0.0);
        for d in display.iter_mut() {
            *d -= first;
        }
        let mut v = Video { decoder, native, header, length_size, samples: track.samples.clone(), timescale, next: 0, display, shown: 0, width: track.width, height: track.height, decoded: false };
        v.restart()?;
        Ok(v)
    }

    fn restart(&mut self) -> Result<(), String> {
        if let Some(n) = self.native.as_mut() {
            return n.seek(0.0);
        }
        let mut d = new_decoder()?;
        let h = self.header.clone();
        d.decode(&h).map_err(|e| format!("H.264 parameter sets: {e}"))?;
        self.decoder = Some(d);
        Ok(())
    }

    pub fn duration(&self) -> f64 {
        match (self.samples.iter().map(|s| s.cts).max(), self.samples.iter().map(|s| s.cts).min()) {
            (Some(hi), Some(lo)) => {
                let last = self.display.len().max(1) as f64;
                let span = (hi - lo) as f64 / self.timescale;
                span + span / (last - 1.0).max(1.0)
            }
            _ => 0.0,
        }
    }

    pub fn seek(&mut self, t: f64) -> Result<(), String> {
        let first = self.samples.iter().map(|s| s.cts).min().unwrap_or(0);
        let rel = |s: &Sample| (s.cts - first) as f64 / self.timescale;
        let start = self.samples.iter().enumerate().filter(|(_, s)| s.sync && rel(s) <= t + 1e-9).map(|(i, _)| i).next_back().unwrap_or(0);
        let key = self.samples.get(start).map(rel).unwrap_or(0.0);
        self.restart()?;
        if let Some(n) = self.native.as_mut() {
            n.seek(key)?;
        }
        self.next = start;
        self.shown = self.display.iter().position(|d| *d >= key - 1e-9).unwrap_or(0);
        Ok(())
    }

    pub fn frame_due(&self, t: f64) -> bool {
        self.display.get(self.shown).is_some_and(|d| *d <= t)
    }

    pub fn decode_next(&mut self, file: &[u8], rgba: &mut Vec<u8>) -> Result<bool, String> {
        if let Some(n) = self.native.as_mut() {
            if !n.next_frame(rgba)? {
                self.shown = self.display.len();
                return Ok(false);
            }
            self.width = n.width;
            self.height = n.height;
            self.next += 1;
            self.shown += 1;
            return Ok(true);
        }
        let Some(decoder) = self.decoder.as_mut() else {
            return Err("video decoder is missing".into());
        };
        loop {
            if self.next >= self.samples.len() {
                let frames = decoder.flush_remaining().map_err(|e| format!("H.264 flush: {e}"))?;
                let Some(f) = frames.into_iter().next() else {
                    self.shown = self.display.len();
                    return Ok(false);
                };
                let (w, h) = f.dimensions();
                rgba.resize(w * h * 4, 0);
                f.write_rgba8(rgba);
                self.width = w as u32;
                self.height = h as u32;
                self.shown += 1;
                return Ok(true);
            }
            let s = self.samples[self.next];
            self.next += 1;
            let start = s.offset as usize;
            let Some(data) = file.get(start..start + s.size as usize) else {
                return Err("movie sample lies outside the file".into());
            };
            let nal = annexb(self.length_size, data);
            let out = match decoder.decode(&nal) {
                Ok(out) => out,
                Err(_) if self.decoded => continue,
                Err(e) => return Err(format!("H.264 decode: {e}")),
            };
            if let Some(f) = out {
                self.decoded = true;
                let (w, h) = f.dimensions();
                rgba.resize(w * h * 4, 0);
                f.write_rgba8(rgba);
                self.width = w as u32;
                self.height = h as u32;
                self.shown += 1;
                return Ok(true);
            }
        }
    }
}

pub struct Still {
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn frame_at(track: &Track, file: &[u8], t: f64, exact: bool) -> Result<Option<Still>, String> {
    let mut v = Video::new(track, file)?;
    v.seek(t.max(0.0))?;
    let mut rgba = Vec::new();
    let mut shown = None;
    loop {
        let at = v.display.get(v.shown).copied();
        if shown.is_some() && (!exact || !v.frame_due(t)) {
            break;
        }
        if !v.decode_next(file, &mut rgba)? {
            break;
        }
        shown = Some(at.unwrap_or(t));
    }
    Ok(shown.map(|time| Still { time, width: v.width, height: v.height, rgba }))
}

pub fn still_of_tracks(tracks: &[Track], file: &[u8], t: f64, exact: bool) -> Result<Option<Still>, String> {
    match tracks.iter().find(|x| &x.handler == b"vide" && !x.samples.is_empty()) {
        Some(track) => frame_at(track, file, t, exact),
        None => Ok(None),
    }
}

pub fn fit_still(s: Still, max_w: u32, max_h: u32) -> Still {
    let (w, h) = fitted_size(s.width, s.height, max_w, max_h);
    if (w, h) == (s.width, s.height) {
        return s;
    }
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let sy = ((y as u64 * 2 + 1) * s.height as u64 / (h as u64 * 2)) as u32;
        for x in 0..w {
            let sx = ((x as u64 * 2 + 1) * s.width as u64 / (w as u64 * 2)) as u32;
            let from = ((sy * s.width + sx) * 4) as usize;
            let to = ((y * w + x) * 4) as usize;
            rgba[to..to + 4].copy_from_slice(&s.rgba[from..from + 4]);
        }
    }
    Still { time: s.time, width: w, height: h, rgba }
}

pub fn fitted_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (w, h);
    }
    let sx = if max_w == 0 { 1.0 } else { (max_w as f64 / w as f64).min(1.0) };
    let sy = if max_h == 0 { 1.0 } else { (max_h as f64 / h as f64).min(1.0) };
    let s = sx.min(sy);
    (((w as f64 * s).round() as u32).max(1), ((h as f64 * s).round() as u32).max(1))
}

fn decode_pcm(track: &Track, file: &[u8], little: bool) -> Result<super::mixer::Sound, String> {
    let bits = track.sample_bits;
    if bits != 8 && bits != 16 {
        return Err(format!("unsupported {}-bit PCM movie audio", bits));
    }
    let channels = track.channels.max(1) as usize;
    let bytes_per_frame = channels * bits as usize / 8;
    let mut frames = Vec::new();
    let mut prev: Option<(u64, u32, usize)> = None;
    for s in &track.samples {
        let start = match prev {
            Some((raw, size, actual)) if raw + size as u64 == s.offset => actual,
            _ => s.offset as usize,
        };
        let len = (s.size as usize).max(bytes_per_frame);
        let Some(data) = file.get(start..start + len) else {
            return Err("movie audio sample lies outside the file".into());
        };
        for f in data.chunks_exact(bytes_per_frame) {
            let value = |c: usize| -> f32 {
                if bits == 8 {
                    f[c] as i8 as f32 / 128.0
                } else {
                    let pair = [f[c * 2], f[c * 2 + 1]];
                    (if little { i16::from_le_bytes(pair) } else { i16::from_be_bytes(pair) }) as f32 / 32768.0
                }
            };
            let l = value(0);
            let r = if channels > 1 { value(1) } else { l };
            frames.push(l);
            frames.push(r);
        }
        prev = Some((s.offset, s.size, start + len));
    }
    Ok(super::mixer::Sound { frames, rate: track.rate.max(1), mono: channels == 1 })
}

fn decode_ima4(track: &Track, file: &[u8]) -> Result<super::mixer::Sound, String> {
    let channels = track.channels.max(1) as usize;
    let block = 34 * channels;
    let packets = track.samples.iter().all(|s| s.size as usize == block);
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for s in &track.samples {
        match runs.last_mut() {
            Some((start, len)) if *start + *len == s.offset => *len += s.size as u64,
            _ => runs.push((s.offset, s.size as u64)),
        }
    }
    let mut frames = Vec::new();
    for (start, len) in runs {
        let bytes = if packets { len } else { len.div_ceil(64) * block as u64 };
        let Some(data) = file.get(start as usize..(start + bytes) as usize) else {
            return Err("movie audio sample lies outside the file".into());
        };
        let pcm = super::audiofile::decode_ima4(data, channels);
        for f in pcm.chunks_exact(channels * 2) {
            let l = i16::from_le_bytes([f[0], f[1]]) as f32 / 32768.0;
            let r = if channels > 1 { i16::from_le_bytes([f[2], f[3]]) as f32 / 32768.0 } else { l };
            frames.push(l);
            frames.push(r);
        }
    }
    Ok(super::mixer::Sound { frames, rate: track.rate.max(1), mono: channels == 1 })
}

pub fn decode_audio(track: &Track, file: &[u8]) -> Result<super::mixer::Sound, String> {
    match &track.format {
        b"sowt" => return decode_pcm(track, file, true),
        b"twos" => return decode_pcm(track, file, false),
        b"ima4" => return decode_ima4(track, file),
        _ => {}
    }
    if &track.format != b"mp4a" {
        return Err(format!("unsupported movie audio codec {}", String::from_utf8_lossy(&track.format)));
    }
    let mut params = CodecParameters::new();
    params.for_codec(CODEC_TYPE_AAC).with_sample_rate(track.rate.max(1)).with_extra_data(track.config.clone().into_boxed_slice());
    let mut decoder = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).map_err(|e| format!("AAC decoder: {e}"))?;
    let mut frames = Vec::new();
    let mut rate = track.rate.max(1);
    for s in &track.samples {
        let start = s.offset as usize;
        let Some(data) = file.get(start..start + s.size as usize) else {
            return Err("movie audio sample lies outside the file".into());
        };
        let packet = Packet::new_from_slice(0, s.dts.max(0) as u64, 0, data);
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("AAC decode: {e}")),
        };
        let spec = *decoded.spec();
        rate = spec.rate;
        let ch = spec.channels.count().max(1);
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        for f in buf.samples().chunks(ch) {
            let l = f[0];
            let r = if ch > 1 { f[1] } else { f[0] };
            frames.push(l);
            frames.push(r);
        }
    }
    Ok(super::mixer::Sound { frames, rate, mono: track.channels == 1 })
}

crate::unsaveable!(Video, "a video is being decoded");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stills_shrink_to_the_maximum_size() {
        assert_eq!(fitted_size(1280, 720, 320, 320), (320, 180));
        assert_eq!(fitted_size(1280, 720, 0, 0), (1280, 720));
        assert_eq!(fitted_size(640, 480, 1920, 1080), (640, 480));
        assert_eq!(fitted_size(1280, 720, 0, 360), (640, 360));
        let s = Still { time: 0.0, width: 2, height: 2, rgba: vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4] };
        let small = fit_still(s, 1, 1);
        assert_eq!((small.width, small.height, small.rgba.len()), (1, 1, 4));
    }

    #[test]
    fn ima4_movie_audio_decodes_frame_and_packet_tables() {
        let mut file = vec![0u8; 8];
        let mut block = vec![0x40, 0x00];
        block.extend(std::iter::repeat_n(0x11, 32));
        file.extend_from_slice(&block);
        file.extend_from_slice(&block);
        let frame = |i: u64| Sample { offset: 8 + i, size: 1, dts: i as i64, cts: i as i64, sync: true };
        let mut t = Track { format: *b"ima4", channels: 1, rate: 22050, ..Track::default() };
        t.samples = (0..128).map(frame).collect();
        let s = decode_audio(&t, &file).unwrap();
        assert_eq!((s.frames.len(), s.rate, s.mono), (256, 22050, true));
        assert!(s.frames[0] > 0.0 && s.frames[0] == s.frames[1]);
        t.samples = vec![Sample { offset: 8, size: 34, dts: 0, cts: 0, sync: true }, Sample { offset: 42, size: 34, dts: 64, cts: 64, sync: true }];
        let p = decode_audio(&t, &file).unwrap();
        assert_eq!(p.frames, s.frames);
    }
}

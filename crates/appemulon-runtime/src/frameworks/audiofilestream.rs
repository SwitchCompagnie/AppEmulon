use super::audiofile::{self, Asbd, AAC, MP3_SYNC_MASK};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::HashMap;

const fn code(b: &[u8; 4]) -> i32 {
    i32::from_be_bytes(*b)
}

const fn prop(b: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*b)
}

pub const ERR_UNSUPPORTED_FILE_TYPE: i32 = code(b"typ?");
pub const ERR_UNSUPPORTED_PROPERTY: i32 = code(b"pty?");
pub const ERR_BAD_PROPERTY_SIZE: i32 = code(b"!siz");
pub const ERR_INVALID_PACKET_OFFSET: i32 = code(b"pck?");
pub const ERR_INVALID_FILE: i32 = code(b"dta?");
pub const ERR_VALUE_UNKNOWN: i32 = code(b"unk?");
pub const ERR_DISCONTINUITY: i32 = code(b"dsc!");
const ERR_PARAM: i32 = -50;

pub const PARSE_DISCONTINUITY: u32 = 1;
const SEEK_ESTIMATED: u32 = 1;
const DETECT_LIMIT: u64 = 1 << 16;

pub const READY: u32 = prop(b"redy");
pub const FILE_FORMAT: u32 = prop(b"ffmt");
pub const DATA_FORMAT: u32 = prop(b"dfmt");
pub const FORMAT_LIST: u32 = prop(b"flst");
pub const MAGIC_COOKIE: u32 = prop(b"mgic");
pub const BYTE_COUNT: u32 = prop(b"bcnt");
pub const PACKET_COUNT: u32 = prop(b"pcnt");
pub const MAX_PACKET: u32 = prop(b"psze");
pub const DATA_OFFSET: u32 = prop(b"doff");
pub const CHANNEL_LAYOUT: u32 = prop(b"cmap");
pub const PACKET_TO_FRAME: u32 = prop(b"pkfr");
pub const FRAME_TO_PACKET: u32 = prop(b"frpk");
pub const PACKET_TO_BYTE: u32 = prop(b"pkby");
pub const BYTE_TO_PACKET: u32 = prop(b"bypk");
pub const PACKET_TABLE: u32 = prop(b"pnfo");
pub const UPPER_BOUND: u32 = prop(b"pkub");
pub const AVERAGE_BYTES: u32 = prop(b"abpp");
pub const BIT_RATE: u32 = prop(b"brat");

const KNOWN: [u32; 18] = [
    READY,
    FILE_FORMAT,
    DATA_FORMAT,
    FORMAT_LIST,
    MAGIC_COOKIE,
    BYTE_COUNT,
    PACKET_COUNT,
    MAX_PACKET,
    DATA_OFFSET,
    CHANNEL_LAYOUT,
    PACKET_TO_FRAME,
    FRAME_TO_PACKET,
    PACKET_TO_BYTE,
    BYTE_TO_PACKET,
    PACKET_TABLE,
    UPPER_BOUND,
    AVERAGE_BYTES,
    BIT_RATE,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
enum Kind {
    Mp3,
    Adts,
    Wave,
    Aiff,
    Caf,
    Mp4,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
enum Stage {
    #[default]
    Detect,
    Header,
    Audio,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Property(u32),
    Packets { data: Vec<u8>, count: u32, descs: Option<Vec<(u64, u32)>> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Status(i32),
    Unimplemented(String),
}

fn file_error(e: String) -> Failure {
    if e.contains("not implemented") {
        Failure::Unimplemented(e)
    } else {
        Failure::Status(ERR_INVALID_FILE)
    }
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn be64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

fn le64(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map(|s| u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Adts {
    object: u32,
    rate: u32,
    channels: u32,
    len: usize,
    header: usize,
    blocks: u32,
    key: u32,
}

fn adts(b: &[u8]) -> Option<Adts> {
    if b.len() < 7 || b[0] != 0xff || b[1] & 0xf6 != 0xf0 {
        return None;
    }
    let rate = audiofile::aac_rate(((b[2] >> 2) & 0x0f) as u32)?;
    let channels = (((b[2] & 1) as u32) << 2) | (b[3] >> 6) as u32;
    let len = ((b[3] as usize & 3) << 11) | ((b[4] as usize) << 3) | (b[5] as usize >> 5);
    let header = if b[1] & 1 == 1 { 7 } else { 9 };
    if len <= header {
        return None;
    }
    let key = u32::from_be_bytes([b[0], b[1] & 0xfe, b[2] & 0xfd, b[3] & 0xc0]);
    Some(Adts { object: (b[2] >> 6) as u32 + 1, rate, channels, len, header, blocks: (b[6] & 3) as u32, key })
}

fn layout_tag(channels: u32) -> Option<u32> {
    match channels {
        1 => Some((100 << 16) | 1),
        2 => Some((101 << 16) | 2),
        _ => None,
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Parser {
    buf: Vec<u8>,
    base: u64,
    cur: u64,
    keep: Option<u64>,
    origin: u64,
    stage: Stage,
    kind: Option<Kind>,
    failed: Option<i32>,
    file_type: u32,
    format: Option<Asbd>,
    cookie: Vec<u8>,
    data_offset: Option<u64>,
    data_end: Option<u64>,
    byte_count: Option<u64>,
    packet_count: Option<u64>,
    packet_table: Option<(i64, i32, i32)>,
    upper_bound: u32,
    max_seen: u32,
    bitrate: Option<u32>,
    sync: u32,
    locked: bool,
    toc: Vec<u8>,
    table: Vec<(u64, u32)>,
    table_complete: bool,
    sizes: Vec<u32>,
    mdat: Option<(u64, Option<u64>)>,
    moov: bool,
    next_packet: u64,
    exact: bool,
    seeked: bool,
}

impl Parser {
    pub fn new() -> Parser {
        Parser { exact: true, ..Parser::default() }
    }

    fn end(&self) -> u64 {
        self.base + self.buf.len() as u64
    }

    fn get(&self, at: u64, n: u64) -> Option<&[u8]> {
        if at < self.base || at + n > self.end() {
            return None;
        }
        let s = (at - self.base) as usize;
        Some(&self.buf[s..s + n as usize])
    }

    fn keep_from(&self) -> u64 {
        self.keep.map_or(self.cur, |k| k.min(self.cur))
    }

    fn append(&mut self, data: &[u8]) {
        if self.stage == Stage::Done {
            return;
        }
        let keep = self.keep_from();
        let end = self.end();
        if keep >= end {
            self.buf.clear();
            let skip = (keep - end).min(data.len() as u64);
            self.base = end + skip;
            self.buf.extend_from_slice(&data[skip as usize..]);
        } else {
            self.buf.extend_from_slice(data);
        }
    }

    fn compact(&mut self) {
        let k = self.keep_from();
        if k > self.base {
            let n = ((k - self.base) as usize).min(self.buf.len());
            self.buf.drain(..n);
            self.base += n as u64;
        }
    }

    pub fn parse(&mut self, data: &[u8], flags: u32) -> (Vec<Event>, Result<(), Failure>) {
        let mut events = Vec::new();
        if let Some(e) = self.failed {
            return (events, Err(Failure::Status(e)));
        }
        if flags & PARSE_DISCONTINUITY != 0 && !self.seeked {
            if let Err(e) = self.discontinuity() {
                return (events, Err(e));
            }
        }
        self.seeked = false;
        self.append(data);
        let r = self.run(&mut events);
        self.compact();
        if let Err(Failure::Status(e)) = r {
            if e == ERR_UNSUPPORTED_FILE_TYPE || e == ERR_INVALID_FILE {
                self.failed = Some(e);
            }
        }
        (events, r)
    }

    fn discontinuity(&mut self) -> Result<(), Failure> {
        match self.stage {
            Stage::Audio => {
                self.buf.clear();
                self.base = self.cur;
                self.locked = false;
                if matches!(self.kind, Some(Kind::Mp3 | Kind::Adts)) {
                    self.exact = false;
                }
                Ok(())
            }
            Stage::Done => Ok(()),
            _ if self.end() == 0 => Ok(()),
            _ => Err(Failure::Status(ERR_DISCONTINUITY)),
        }
    }

    fn run(&mut self, ev: &mut Vec<Event>) -> Result<(), Failure> {
        loop {
            let progressed = match (self.stage, self.kind) {
                (Stage::Detect, _) => self.detect(ev)?,
                (Stage::Header, Some(Kind::Mp3)) => self.mp3_header(ev)?,
                (Stage::Header, Some(Kind::Adts)) => self.adts_header(ev)?,
                (Stage::Header, Some(Kind::Wave)) => self.chunk_header(ev, false)?,
                (Stage::Header, Some(Kind::Aiff)) => self.chunk_header(ev, true)?,
                (Stage::Header, Some(Kind::Caf)) => self.caf_header(ev)?,
                (Stage::Header, Some(Kind::Mp4)) => self.mp4_header(ev)?,
                (Stage::Audio, Some(Kind::Mp3 | Kind::Adts)) => self.audio_sync(ev)?,
                (Stage::Audio, _) if self.table_complete => self.audio_table(ev),
                (Stage::Audio, _) => self.audio_cbr(ev),
                _ => false,
            };
            if !progressed {
                return Ok(());
            }
        }
    }

    fn start(&mut self, kind: Kind, file_type: u32, at: u64, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        self.kind = Some(kind);
        self.file_type = file_type;
        self.cur = at;
        self.stage = Stage::Header;
        ev.push(Event::Property(FILE_FORMAT));
        Ok(true)
    }

    fn detect(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let cur = self.cur;
        let mut h = [0u8; 12];
        match self.get(cur, 12) {
            Some(s) => h.copy_from_slice(s),
            None => return Ok(false),
        }
        if h.starts_with(b"ID3") {
            let n = audiofile::id3_len(&h).unwrap_or(10) as u64;
            self.cur += n;
            self.origin = self.cur;
            return Ok(true);
        }
        match (&h[0..4], &h[8..12]) {
            (b"RIFF", b"WAVE") => self.start(Kind::Wave, prop(b"WAVE"), cur + 12, ev),
            (b"FORM", b"AIFF") => self.start(Kind::Aiff, prop(b"AIFF"), cur + 12, ev),
            (b"FORM", b"AIFC") => self.start(Kind::Aiff, prop(b"AIFC"), cur + 12, ev),
            (b"caff", _) => self.start(Kind::Caf, prop(b"caff"), cur + 8, ev),
            _ if &h[4..8] == b"ftyp" => {
                let t = audiofile::m4a_file_type(&h);
                self.start(Kind::Mp4, t, cur, ev)
            }
            (b"RIFF", _) | (b"FORM", _) => Err(Failure::Status(ERR_UNSUPPORTED_FILE_TYPE)),
            _ => self.sync_scan(ev),
        }
    }

    fn sync_scan(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let mut at = self.cur;
        loop {
            if at - self.origin > DETECT_LIMIT {
                return Err(Failure::Status(ERR_UNSUPPORTED_FILE_TYPE));
            }
            let Some(h) = self.get(at, 7) else {
                self.cur = at;
                return Ok(false);
            };
            let w = be32(h);
            if let Some(f) = audiofile::mp3_frame(w).filter(|f| f.len > 4) {
                let Some(n) = self.get(at + f.len as u64, 4) else {
                    self.cur = at;
                    return Ok(false);
                };
                let next = be32(n);
                if audiofile::mp3_frame(next).is_some() && next & MP3_SYNC_MASK == w & MP3_SYNC_MASK {
                    self.locked = true;
                    return self.start(Kind::Mp3, f.file_type(), at, ev);
                }
            } else if let Some(a) = adts(h) {
                let Some(n) = self.get(at + a.len as u64, 7) else {
                    self.cur = at;
                    return Ok(false);
                };
                if adts(n).is_some_and(|b| b.key == a.key) {
                    self.locked = true;
                    return self.start(Kind::Adts, prop(b"adts"), at, ev);
                }
            }
            at += 1;
        }
    }

    fn ready(&mut self, offset: u64, ev: &mut Vec<Event>) {
        self.data_offset = Some(offset);
        self.stage = Stage::Audio;
        self.exact = true;
        ev.push(Event::Property(DATA_OFFSET));
        if self.byte_count.is_some() {
            ev.push(Event::Property(BYTE_COUNT));
        }
        if self.packet_count.is_some() {
            ev.push(Event::Property(PACKET_COUNT));
        }
        ev.push(Event::Property(READY));
    }

    fn mp3_header(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let cur = self.cur;
        let Some(h) = self.get(cur, 4) else { return Ok(false) };
        let w = be32(h);
        let f = audiofile::mp3_frame(w).ok_or(Failure::Status(ERR_INVALID_FILE))?;
        let Some(frame) = self.get(cur, f.len as u64) else { return Ok(false) };
        let info = audiofile::mp3_info(frame, &f);
        self.sync = w & MP3_SYNC_MASK;
        self.upper_bound = audiofile::mp3_upper_bound(w);
        self.format = Some(Asbd { rate: f.rate as f64, format: f.format_id(), flags: 0, bytes_per_packet: 0, frames_per_packet: f.samples, bytes_per_frame: 0, channels: f.channels, bits: 0 });
        self.bitrate = Some(f.bitrate);
        let mut offset = cur;
        if let Some(i) = info {
            offset = cur + f.len as u64;
            self.packet_count = i.frames.map(|n| n as u64);
            self.byte_count = i.bytes.map(|b| (b as u64).saturating_sub(f.len as u64));
            self.toc = i.toc;
            if let (Some(n), Some(b)) = (self.packet_count, self.byte_count) {
                if n > 0 {
                    self.bitrate = Some((b as f64 * 8.0 * f.rate as f64 / (n as f64 * f.samples as f64)) as u32);
                }
            }
            if let (Some(n), Some((delay, padding))) = (self.packet_count, i.gapless) {
                let total = n as i64 * f.samples as i64;
                let priming = delay as i64 + 529;
                let remainder = (padding as i64 - 529).max(0);
                let valid = (total - priming - remainder).max(0);
                self.packet_table = Some((valid, priming as i32, remainder as i32));
            }
        }
        ev.push(Event::Property(DATA_FORMAT));
        self.cur = offset;
        self.locked = true;
        self.ready(offset, ev);
        Ok(true)
    }

    fn adts_header(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let Some(h) = self.get(self.cur, 7) else { return Ok(false) };
        let a = adts(h).ok_or(Failure::Status(ERR_INVALID_FILE))?;
        if a.channels == 0 {
            return Err(Failure::Unimplemented("AudioFileStream: ADTS streams whose channel layout is a program config element are not implemented yet".into()));
        }
        self.format = Some(Asbd { rate: a.rate as f64, format: AAC, flags: a.object, bytes_per_packet: 0, frames_per_packet: 1024, bytes_per_frame: 0, channels: a.channels, bits: 0 });
        let bitrate = (a.len as u64 * 8 * a.rate as u64 / 1024) as u32;
        self.bitrate = Some(bitrate);
        let config = audiofile::aac_config(a.object, a.rate, a.channels).ok_or(Failure::Status(ERR_INVALID_FILE))?;
        self.cookie = audiofile::aac_cookie(&config, bitrate);
        self.upper_bound = 768 * a.channels;
        self.sync = a.key;
        self.locked = true;
        ev.push(Event::Property(DATA_FORMAT));
        ev.push(Event::Property(MAGIC_COOKIE));
        let at = self.cur;
        self.ready(at, ev);
        Ok(true)
    }

    fn chunk_header(&mut self, ev: &mut Vec<Event>, aiff: bool) -> Result<bool, Failure> {
        let cur = self.cur;
        let Some(h) = self.get(cur, 8) else { return Ok(false) };
        let id: [u8; 4] = [h[0], h[1], h[2], h[3]];
        let len = if aiff { be32(&h[4..]) } else { le32(&h[4..]) } as u64;
        let next = cur + 8 + len + (len & 1);
        match (&id, aiff) {
            (b"fmt ", false) | (b"COMM", true) => {
                let Some(body) = self.get(cur + 8, len) else { return Ok(false) };
                let f = if aiff { audiofile::aiff_format(body, self.file_type == prop(b"AIFC")) } else { audiofile::wave_format(body) }.map_err(file_error)?;
                self.format = Some(f);
                self.upper_bound = f.bytes_per_packet;
                self.bitrate = Some((f.rate * f.bytes_per_packet as f64 * 8.0 / f.frames_per_packet.max(1) as f64) as u32);
                ev.push(Event::Property(DATA_FORMAT));
                self.cur = next;
                Ok(true)
            }
            (b"data", false) | (b"SSND", true) => {
                let f = self.format.ok_or(Failure::Status(ERR_INVALID_FILE))?;
                let (offset, size) = if aiff {
                    let Some(b) = self.get(cur + 8, 8) else { return Ok(false) };
                    let skip = be32(b) as u64;
                    (cur + 16 + skip, if len >= 8 + skip { Some(len - 8 - skip) } else { None })
                } else {
                    (cur + 8, if len == 0 || len == 0xffff_ffff { None } else { Some(len) })
                };
                if let Some(n) = size {
                    self.data_end = Some(offset + n);
                    self.byte_count = Some(n);
                    self.packet_count = Some(n / f.bytes_per_packet.max(1) as u64);
                }
                self.cur = offset;
                self.ready(offset, ev);
                Ok(true)
            }
            _ => {
                self.cur = next;
                Ok(true)
            }
        }
    }

    fn caf_header(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let cur = self.cur;
        let Some(h) = self.get(cur, 12) else { return Ok(false) };
        let id: [u8; 4] = [h[0], h[1], h[2], h[3]];
        let size = be64(&h[4..]) as i64;
        let body = cur + 12;
        if &id == b"data" {
            let f = self.format.ok_or(Failure::Status(ERR_INVALID_FILE))?;
            if self.get(body, 4).is_none() {
                return Ok(false);
            }
            let offset = body + 4;
            if size >= 4 {
                let n = size as u64 - 4;
                self.byte_count = Some(n);
                self.data_end = Some(offset + n);
            }
            if f.bytes_per_packet == 0 {
                if self.packet_table.is_none() {
                    return Err(Failure::Unimplemented("AudioFileStream: a variable bit rate CAF stream whose packet table follows its audio data is not implemented yet".into()));
                }
                let mut at = offset;
                self.table = std::mem::take(&mut self.sizes)
                    .into_iter()
                    .map(|n| {
                        let p = (at, n);
                        at += n as u64;
                        p
                    })
                    .collect();
                self.table_complete = true;
                let frames = self.table.len() as f64 * f.frames_per_packet.max(1) as f64;
                let total: u64 = self.table.iter().map(|p| p.1 as u64).sum();
                if frames > 0.0 {
                    self.bitrate = Some((total as f64 * 8.0 * f.rate / frames) as u32);
                }
            } else {
                self.packet_count = self.byte_count.map(|n| n / f.bytes_per_packet as u64);
                self.bitrate = Some((f.rate * f.bytes_per_packet as f64 * 8.0 / f.frames_per_packet.max(1) as f64) as u32);
            }
            self.cur = offset;
            self.ready(offset, ev);
            return Ok(true);
        }
        if size < 0 {
            return Err(Failure::Status(ERR_INVALID_FILE));
        }
        let size = size as u64;
        let next = body + size;
        match &id {
            b"desc" | b"kuki" | b"pakt" => {
                let Some(b) = self.get(body, size) else { return Ok(false) };
                match &id {
                    b"desc" => {
                        if b.len() < 32 {
                            return Err(Failure::Status(ERR_INVALID_FILE));
                        }
                        let f = audiofile::caf_format(b);
                        self.format = Some(f);
                        self.upper_bound = self.upper_bound.max(f.bytes_per_packet);
                        ev.push(Event::Property(DATA_FORMAT));
                    }
                    b"kuki" => {
                        self.cookie = b.to_vec();
                        ev.push(Event::Property(MAGIC_COOKIE));
                    }
                    _ => {
                        let (sizes, info) = audiofile::caf_packet_table(b).map_err(file_error)?;
                        self.upper_bound = self.upper_bound.max(sizes.iter().copied().max().unwrap_or(0));
                        self.packet_count = Some(sizes.len() as u64);
                        self.packet_table = Some(info);
                        self.sizes = sizes;
                    }
                }
            }
            _ => {}
        }
        self.cur = next;
        Ok(true)
    }

    fn mp4_header(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let cur = self.cur;
        let Some(h) = self.get(cur, 8) else { return Ok(false) };
        let typ: [u8; 4] = [h[4], h[5], h[6], h[7]];
        let (header, size) = match be32(h) {
            1 => {
                let Some(x) = self.get(cur + 8, 8) else { return Ok(false) };
                (16, Some(be64(x)))
            }
            0 => (8, None),
            n => (8, Some(n as u64)),
        };
        if size.is_some_and(|s| s < header) {
            return Err(Failure::Status(ERR_INVALID_FILE));
        }
        match &typ {
            b"moov" => {
                let size = size.ok_or(Failure::Status(ERR_INVALID_FILE))?;
                let Some(bytes) = self.get(cur, size) else { return Ok(false) };
                let a = audiofile::m4a_audio(bytes).map_err(file_error)?;
                let total: u64 = a.packets.iter().map(|p| p.1 as u64).sum();
                if a.frames > 0 {
                    self.bitrate = Some((total as f64 * 8.0 * a.format.rate / a.frames as f64) as u32);
                }
                self.format = Some(a.format);
                self.cookie = a.cookie;
                self.packet_table = Some(a.packet_table);
                self.packet_count = Some(a.packets.len() as u64);
                self.upper_bound = a.packets.iter().map(|p| p.1).max().unwrap_or(0);
                self.table = a.packets;
                self.table_complete = true;
                self.moov = true;
                ev.push(Event::Property(DATA_FORMAT));
                if !self.cookie.is_empty() {
                    ev.push(Event::Property(MAGIC_COOKIE));
                }
                self.cur = cur + size;
                if let Some((body, end)) = self.mdat {
                    self.begin_mp4(body, end, ev);
                }
                Ok(true)
            }
            b"mdat" => {
                let body = cur + header;
                let end = size.map(|s| cur + s);
                if self.moov {
                    self.begin_mp4(body, end, ev);
                    return Ok(true);
                }
                let Some(end) = end else {
                    return Err(Failure::Unimplemented("AudioFileStream: an MPEG-4 stream whose movie atom follows an unbounded media data atom is not implemented yet".into()));
                };
                self.mdat = Some((body, Some(end)));
                if self.keep.is_none() {
                    self.keep = Some(body);
                }
                self.cur = end;
                Ok(true)
            }
            _ => {
                let size = size.ok_or(Failure::Status(ERR_INVALID_FILE))?;
                self.cur = cur + size;
                Ok(true)
            }
        }
    }

    fn begin_mp4(&mut self, body: u64, end: Option<u64>, ev: &mut Vec<Event>) {
        self.byte_count = end.map(|e| e - body);
        self.data_end = end;
        self.keep = None;
        self.cur = self.table.first().map_or(body, |p| p.0);
        self.ready(body, ev);
    }

    fn record(&mut self, at: u64, len: u32, size: u32) {
        if self.exact && self.next_packet == self.table.len() as u64 {
            self.table.push((at, len));
        }
        self.next_packet += 1;
        self.max_seen = self.max_seen.max(size);
    }

    fn sync_frame(&self, at: u64) -> Option<Option<(u64, u64, u32)>> {
        if self.kind == Some(Kind::Mp3) {
            let w = be32(self.get(at, 4)?);
            return Some(audiofile::mp3_frame(w).filter(|f| f.len > 4 && w & MP3_SYNC_MASK == self.sync).map(|f| (f.len as u64, 0, 0)));
        }
        Some(adts(self.get(at, 7)?).filter(|a| a.key == self.sync).map(|a| (a.len as u64, a.header as u64, a.blocks)))
    }

    fn audio_sync(&mut self, ev: &mut Vec<Event>) -> Result<bool, Failure> {
        let mut data = Vec::new();
        let mut descs = Vec::new();
        loop {
            let at = self.cur;
            let Some(found) = self.sync_frame(at) else { break };
            let Some((len, header, blocks)) = found else {
                self.cur += 1;
                self.locked = false;
                continue;
            };
            if !self.locked {
                match self.sync_frame(at + len) {
                    None => break,
                    Some(None) => {
                        self.cur += 1;
                        continue;
                    }
                    Some(Some(_)) => {}
                }
            }
            let Some(frame) = self.get(at, len) else { break };
            if blocks > 0 {
                return Err(Failure::Unimplemented("AudioFileStream: ADTS frames carrying several raw data blocks are not implemented yet".into()));
            }
            let size = (len - header) as u32;
            descs.push((data.len() as u64, size));
            data.extend_from_slice(&frame[header as usize..]);
            self.record(at, len as u32, size);
            self.cur = at + len;
            self.locked = true;
        }
        Self::emit(ev, data, descs);
        Ok(false)
    }

    fn emit(ev: &mut Vec<Event>, data: Vec<u8>, descs: Vec<(u64, u32)>) {
        if !descs.is_empty() {
            ev.push(Event::Packets { data, count: descs.len() as u32, descs: Some(descs) });
        }
    }

    fn audio_table(&mut self, ev: &mut Vec<Event>) -> bool {
        let mut data = Vec::new();
        let mut descs = Vec::new();
        while let Some(&(off, size)) = self.table.get(self.next_packet as usize) {
            if off < self.base {
                self.next_packet += 1;
                continue;
            }
            let Some(p) = self.get(off, size as u64) else { break };
            descs.push((data.len() as u64, size));
            data.extend_from_slice(p);
            self.max_seen = self.max_seen.max(size);
            self.next_packet += 1;
        }
        match self.table.get(self.next_packet as usize) {
            Some(p) => self.cur = p.0,
            None => {
                self.cur = self.end();
                self.stage = Stage::Done;
            }
        }
        Self::emit(ev, data, descs);
        false
    }

    fn audio_cbr(&mut self, ev: &mut Vec<Event>) -> bool {
        let Some(f) = self.format else { return false };
        let bpp = f.bytes_per_packet.max(1) as u64;
        let limit = self.data_end.map_or(self.end(), |e| e.min(self.end()));
        if limit > self.cur {
            let n = (limit - self.cur) / bpp;
            if n > 0 {
                let data = self.get(self.cur, n * bpp).map(|d| d.to_vec()).unwrap_or_default();
                self.cur += n * bpp;
                self.next_packet += n;
                self.max_seen = f.bytes_per_packet;
                ev.push(Event::Packets { data, count: n as u32, descs: None });
            }
        }
        if self.data_end.is_some_and(|e| self.cur + bpp > e) {
            self.stage = Stage::Done;
        }
        false
    }

    fn is_ready(&self) -> bool {
        matches!(self.stage, Stage::Audio | Stage::Done)
    }

    fn average_packet(&self) -> Option<f64> {
        let f = self.format?;
        if f.bytes_per_packet > 0 {
            return Some(f.bytes_per_packet as f64);
        }
        if let (Some(b), Some(n)) = (self.byte_count, self.packet_count) {
            if n > 0 {
                return Some(b as f64 / n as f64);
            }
        }
        let (first, last) = (self.table.first()?, self.table.last()?);
        Some((last.0 + last.1 as u64 - first.0) as f64 / self.table.len() as f64)
    }

    fn packet_byte(&self, p: u64) -> Result<(u64, bool), i32> {
        let f = self.format.ok_or(ERR_VALUE_UNKNOWN)?;
        let doff = self.data_offset.ok_or(ERR_VALUE_UNKNOWN)?;
        if f.bytes_per_packet > 0 {
            return Ok((p * f.bytes_per_packet as u64, false));
        }
        if let Some(&(off, _)) = self.table.get(p as usize) {
            return Ok((off.saturating_sub(doff), false));
        }
        if self.table_complete {
            if p == self.table.len() as u64 {
                let end = self.table.last().map_or(doff, |l| l.0 + l.1 as u64);
                return Ok((end.saturating_sub(doff), false));
            }
            return Err(ERR_INVALID_PACKET_OFFSET);
        }
        if let (false, Some(n), Some(bytes)) = (self.toc.len() < 100, self.packet_count, self.byte_count) {
            if n > 0 {
                let pct = (p as f64 * 100.0 / n as f64).clamp(0.0, 100.0);
                let i = (pct.floor() as usize).min(99);
                let a = self.toc[i] as f64;
                let b = if i < 99 { self.toc[i + 1] as f64 } else { 256.0 };
                let x = a + (b - a) * (pct - i as f64);
                return Ok(((x / 256.0 * bytes as f64) as u64, true));
            }
        }
        let avg = self.average_packet().ok_or(ERR_VALUE_UNKNOWN)?;
        Ok(((p as f64 * avg) as u64, true))
    }

    fn byte_packet(&self, byte: u64) -> Result<(u64, u32, bool), i32> {
        let f = self.format.ok_or(ERR_VALUE_UNKNOWN)?;
        let doff = self.data_offset.ok_or(ERR_VALUE_UNKNOWN)?;
        if f.bytes_per_packet > 0 {
            let bpp = f.bytes_per_packet as u64;
            return Ok((byte / bpp, (byte % bpp) as u32, false));
        }
        let at = doff + byte;
        let i = self.table.partition_point(|p| p.0 <= at);
        if i > 0 {
            let (off, len) = self.table[i - 1];
            if at < off + len as u64 {
                return Ok(((i - 1) as u64, (at - off) as u32, false));
            }
        }
        let avg = self.average_packet().ok_or(ERR_VALUE_UNKNOWN)?;
        Ok(((byte as f64 / avg) as u64, 0, true))
    }

    pub fn seek(&mut self, packet: i64) -> Result<(u64, bool), i32> {
        if !self.is_ready() {
            return Err(ERR_VALUE_UNKNOWN);
        }
        if packet < 0 || self.packet_count.is_some_and(|n| packet as u64 > n) {
            return Err(ERR_INVALID_PACKET_OFFSET);
        }
        let p = packet as u64;
        let (rel, estimated) = self.packet_byte(p)?;
        let doff = self.data_offset.unwrap_or(0);
        self.buf.clear();
        self.base = doff + rel;
        self.cur = self.base;
        self.keep = None;
        self.next_packet = p;
        self.locked = false;
        self.exact = !estimated;
        self.stage = Stage::Audio;
        self.seeked = true;
        if self.data_end.is_some_and(|e| self.cur >= e) || (self.table_complete && p as usize >= self.table.len()) {
            self.stage = Stage::Done;
        }
        Ok((rel, estimated))
    }

    pub fn property(&self, id: u32, input: &[u8]) -> Result<Vec<u8>, i32> {
        let unknown = if self.is_ready() { ERR_UNSUPPORTED_PROPERTY } else { ERR_VALUE_UNKNOWN };
        let f = self.format;
        Ok(match id {
            READY => (self.is_ready() as u32).to_le_bytes().to_vec(),
            FILE_FORMAT => {
                if self.kind.is_none() {
                    return Err(ERR_VALUE_UNKNOWN);
                }
                self.file_type.to_le_bytes().to_vec()
            }
            DATA_FORMAT => f.ok_or(ERR_VALUE_UNKNOWN)?.to_bytes().to_vec(),
            FORMAT_LIST => {
                let f = f.ok_or(ERR_VALUE_UNKNOWN)?;
                let mut v = f.to_bytes().to_vec();
                v.extend_from_slice(&layout_tag(f.channels).unwrap_or((147 << 16) | f.channels).to_le_bytes());
                v
            }
            MAGIC_COOKIE => {
                if self.cookie.is_empty() {
                    return Err(unknown);
                }
                self.cookie.clone()
            }
            BYTE_COUNT => self.byte_count.ok_or(unknown)?.to_le_bytes().to_vec(),
            PACKET_COUNT => self.packet_count.ok_or(unknown)?.to_le_bytes().to_vec(),
            DATA_OFFSET => self.data_offset.ok_or(ERR_VALUE_UNKNOWN)?.to_le_bytes().to_vec(),
            MAX_PACKET => {
                let n = if self.max_seen > 0 { self.max_seen } else { self.upper_bound };
                if n == 0 {
                    return Err(ERR_VALUE_UNKNOWN);
                }
                n.to_le_bytes().to_vec()
            }
            UPPER_BOUND => {
                if self.upper_bound == 0 {
                    return Err(ERR_VALUE_UNKNOWN);
                }
                self.upper_bound.to_le_bytes().to_vec()
            }
            CHANNEL_LAYOUT => {
                let tag = layout_tag(f.ok_or(ERR_VALUE_UNKNOWN)?.channels).ok_or(ERR_UNSUPPORTED_PROPERTY)?;
                [tag.to_le_bytes(), [0; 4], [0; 4]].concat()
            }
            PACKET_TABLE => {
                let (v, p, r) = self.packet_table.ok_or(unknown)?;
                [v.to_le_bytes().to_vec(), p.to_le_bytes().to_vec(), r.to_le_bytes().to_vec()].concat()
            }
            BIT_RATE => self.bitrate.ok_or(ERR_VALUE_UNKNOWN)?.to_le_bytes().to_vec(),
            AVERAGE_BYTES => self.average_packet().ok_or(ERR_VALUE_UNKNOWN)?.to_le_bytes().to_vec(),
            PACKET_TO_FRAME | FRAME_TO_PACKET => {
                let fpp = f.ok_or(ERR_VALUE_UNKNOWN)?.frames_per_packet;
                if fpp == 0 {
                    return Err(ERR_UNSUPPORTED_PROPERTY);
                }
                let fpp = fpp as i64;
                let (frame, packet, rem) = if id == FRAME_TO_PACKET {
                    let frame = le64(input, 0) as i64;
                    (frame, frame.div_euclid(fpp), frame.rem_euclid(fpp))
                } else {
                    let packet = le64(input, 8) as i64;
                    (packet * fpp, packet, 0)
                };
                [frame.to_le_bytes().to_vec(), packet.to_le_bytes().to_vec(), (rem as u32).to_le_bytes().to_vec()].concat()
            }
            PACKET_TO_BYTE => {
                let packet = le64(input, 8);
                let (byte, estimated) = self.packet_byte(packet)?;
                [byte.to_le_bytes().to_vec(), packet.to_le_bytes().to_vec(), 0u32.to_le_bytes().to_vec(), (estimated as u32).to_le_bytes().to_vec()].concat()
            }
            BYTE_TO_PACKET => {
                let byte = le64(input, 0);
                let (packet, offset, estimated) = self.byte_packet(byte)?;
                [byte.to_le_bytes().to_vec(), packet.to_le_bytes().to_vec(), offset.to_le_bytes().to_vec(), (estimated as u32).to_le_bytes().to_vec()].concat()
            }
            _ => return Err(ERR_UNSUPPORTED_PROPERTY),
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Stream {
    client: GuestPtr,
    listener: GuestPtr,
    packets: GuestPtr,
    parser: Parser,
    generation: u64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    streams: HashMap<GuestPtr, Stream>,
}

fn open(m: &mut Machine) {
    let (client, listener, packets, _hint, out): (GuestPtr, GuestPtr, GuestPtr, u32, GuestPtr) = m.args();
    if listener == 0 || packets == 0 || out == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let h = m.heap.alloc(4);
    m.mem_mut().write_u32(h, 0);
    m.fw.audiofilestream.streams.insert(h, Stream { client, listener, packets, parser: Parser::new(), generation: 0 });
    m.mem_mut().write_u32(out, h);
    m.ret_i32(0);
}

fn parse_bytes(m: &mut Machine) {
    let (h, size, data, flags): (GuestPtr, u32, GuestPtr, u32) = m.args();
    if size > 0 && data == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let bytes = if size > 0 { m.mem().bytes(data, size).to_vec() } else { Vec::new() };
    let Some(s) = m.fw.audiofilestream.streams.get_mut(&h) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    let generation = s.generation;
    let (events, status) = s.parser.parse(&bytes, flags);
    dispatch(m, h, generation, events);
    match status {
        Ok(()) => m.ret_i32(0),
        Err(Failure::Status(c)) => m.ret_i32(c),
        Err(Failure::Unimplemented(e)) => m.crash(&e),
    }
}

fn dispatch(m: &mut Machine, h: GuestPtr, generation: u64, events: Vec<Event>) {
    if events.is_empty() {
        return;
    }
    let flags = m.heap.alloc(4);
    for e in events {
        let Some((client, listener, packets)) = m.fw.audiofilestream.streams.get(&h).filter(|s| s.generation == generation).map(|s| (s.client, s.listener, s.packets)) else {
            break;
        };
        match e {
            Event::Property(id) => {
                m.mem_mut().write_u32(flags, 0);
                m.call_guest(listener, &[client, h, id, flags]);
            }
            Event::Packets { data, count, descs } => {
                let buf = m.heap.alloc(data.len().max(1) as u32);
                m.mem_mut().write_bytes(buf, &data);
                let list = match descs {
                    Some(d) => {
                        let p = m.heap.alloc(d.len() as u32 * 16);
                        for (i, (start, len)) in d.iter().enumerate() {
                            let at = p + i as u32 * 16;
                            m.mem_mut().write_u64(at, *start);
                            m.mem_mut().write_u32(at + 8, 0);
                            m.mem_mut().write_u32(at + 12, *len);
                        }
                        p
                    }
                    None => 0,
                };
                m.call_guest(packets, &[client, data.len() as u32, count, buf, list]);
                m.heap.free(buf);
                if list != 0 {
                    m.heap.free(list);
                }
            }
        }
    }
    m.heap.free(flags);
}

fn check_property(m: &Machine, name: &str, id: u32) {
    if !KNOWN.contains(&id) {
        m.crash(&format!("{name}: property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes())));
    }
}

fn get_property_info(m: &mut Machine) {
    let (h, id, size_out, writable): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    check_property(m, "AudioFileStreamGetPropertyInfo", id);
    let Some(s) = m.fw.audiofilestream.streams.get(&h) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    match s.parser.property(id, &[0; 24]) {
        Ok(v) => {
            if size_out != 0 {
                m.mem_mut().write_u32(size_out, v.len() as u32);
            }
            if writable != 0 {
                m.mem_mut().write_u32(writable, 0);
            }
            m.ret_i32(0);
        }
        Err(c) => m.ret_i32(c),
    }
}

fn get_property(m: &mut Machine) {
    let (h, id, io_size, out): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    check_property(m, "AudioFileStreamGetProperty", id);
    if io_size == 0 || out == 0 {
        m.ret_i32(ERR_PARAM);
        return;
    }
    let avail = m.mem().read_u32(io_size);
    let input = m.mem().bytes(out, avail.min(24)).to_vec();
    let Some(s) = m.fw.audiofilestream.streams.get(&h) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    match s.parser.property(id, &input) {
        Ok(v) => {
            if (avail as usize) < v.len() {
                m.ret_i32(ERR_BAD_PROPERTY_SIZE);
                return;
            }
            m.mem_mut().write_bytes(out, &v);
            m.mem_mut().write_u32(io_size, v.len() as u32);
            m.ret_i32(0);
        }
        Err(c) => m.ret_i32(c),
    }
}

fn set_property(m: &mut Machine) {
    let (h, id, _size, _data): (GuestPtr, u32, u32, GuestPtr) = m.args();
    check_property(m, "AudioFileStreamSetProperty", id);
    if !m.fw.audiofilestream.streams.contains_key(&h) {
        m.ret_i32(ERR_PARAM);
        return;
    }
    m.crash(&format!("AudioFileStreamSetProperty: setting property '{}' is not implemented yet", String::from_utf8_lossy(&id.to_be_bytes())));
}

fn seek(m: &mut Machine) {
    let (h, packet, out, io_flags): (GuestPtr, i64, GuestPtr, GuestPtr) = m.args();
    let Some(s) = m.fw.audiofilestream.streams.get_mut(&h) else {
        m.ret_i32(ERR_PARAM);
        return;
    };
    match s.parser.seek(packet) {
        Ok((byte, estimated)) => {
            s.generation += 1;
            if out != 0 {
                m.mem_mut().write_u64(out, byte);
            }
            if io_flags != 0 {
                m.mem_mut().write_u32(io_flags, if estimated { SEEK_ESTIMATED } else { 0 });
            }
            m.ret_i32(0);
        }
        Err(c) => m.ret_i32(c),
    }
}

fn close(m: &mut Machine) {
    let (h,): (GuestPtr,) = m.args();
    if m.fw.audiofilestream.streams.remove(&h).is_none() {
        m.ret_i32(ERR_PARAM);
        return;
    }
    m.heap.free(h);
    m.ret_i32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_AudioFileStreamOpen", open),
    ("_AudioFileStreamParseBytes", parse_bytes),
    ("_AudioFileStreamGetPropertyInfo", get_property_info),
    ("_AudioFileStreamGetProperty", get_property),
    ("_AudioFileStreamSetProperty", set_property),
    ("_AudioFileStreamSeek", seek),
    ("_AudioFileStreamClose", close),
];

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }

        fn bytes(&mut self, n: usize) -> Vec<u8> {
            (0..n).map(|_| self.next() as u8).collect()
        }
    }

    type Collected = (Vec<u32>, Vec<Vec<u8>>, Parser);

    fn collect(bytes: &[u8], cuts: &[usize]) -> Collected {
        let mut p = Parser::new();
        let mut props = Vec::new();
        let mut packets = Vec::new();
        let mut last = 0;
        for &c in cuts.iter().chain(std::iter::once(&bytes.len())) {
            let (events, r) = p.parse(&bytes[last..c], 0);
            assert_eq!(r, Ok(()));
            gather(events, &mut props, &mut packets);
            last = c;
        }
        (props, packets, p)
    }

    fn gather(events: Vec<Event>, props: &mut Vec<u32>, packets: &mut Vec<Vec<u8>>) {
        for e in events {
            match e {
                Event::Property(id) => props.push(id),
                Event::Packets { data, count, descs: Some(d) } => {
                    assert_eq!(d.len(), count as usize);
                    for (o, n) in d {
                        packets.push(data[o as usize..o as usize + n as usize].to_vec());
                    }
                }
                Event::Packets { data, count, descs: None } => {
                    assert_eq!(data.len() % count as usize, 0);
                    packets.extend(data.chunks(data.len() / count as usize).map(|c| c.to_vec()));
                }
            }
        }
    }

    fn cuts(len: usize, rng: &mut Rng, max: u64) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = 0usize;
        loop {
            at += 1 + rng.below(max) as usize;
            if at >= len {
                return out;
            }
            out.push(at);
        }
    }

    fn check_incremental(bytes: &[u8], props: &[u32], packets: &[Vec<u8>]) -> Parser {
        let (p0, k0, parser) = collect(bytes, &[]);
        assert_eq!(p0, props);
        assert_eq!(k0.len(), packets.len());
        assert!(k0 == packets);
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for max in [1u64, 3, 7, 64, 333, 2000, 40000] {
            for _ in 0..4 {
                let c = cuts(bytes.len(), &mut rng, max);
                let (p, k, _) = collect(bytes, &c);
                assert_eq!(p, props, "properties differ with chunks up to {max}");
                assert!(k == packets, "packets differ with chunks up to {max}");
            }
        }
        parser
    }

    fn id3(rng: &mut Rng) -> Vec<u8> {
        let body = rng.bytes(300);
        let n = body.len();
        let mut v = b"ID3\x03\x00\x00".to_vec();
        v.extend_from_slice(&[(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]);
        v.extend_from_slice(&body);
        v
    }

    fn mp3_frame_bytes(rng: &mut Rng, index: u8, pad: bool) -> Vec<u8> {
        let h = [0xff, 0xfb, (index << 4) | if pad { 2 } else { 0 }, 0x00];
        let f = audiofile::mp3_frame(be32(&h)).unwrap();
        let mut v = h.to_vec();
        v.extend_from_slice(&rng.bytes(f.len - 4));
        v
    }

    fn mp3_stream(rng: &mut Rng, frames: usize) -> (Vec<u8>, Vec<Vec<u8>>, u32) {
        let mut packets = Vec::new();
        for i in 0..frames {
            let index = [9u8, 10, 11, 5, 14][i % 5];
            packets.push(mp3_frame_bytes(rng, index, i % 3 == 0));
        }
        let total: usize = packets.iter().map(|p| p.len()).sum();
        let xlen = audiofile::mp3_frame(0xfffb_9000).unwrap().len;
        let mut xing = vec![0xff, 0xfb, 0x90, 0x00];
        xing.extend_from_slice(&[0u8; 32]);
        xing.extend_from_slice(b"Xing");
        xing.extend_from_slice(&15u32.to_be_bytes());
        xing.extend_from_slice(&(frames as u32).to_be_bytes());
        xing.extend_from_slice(&((total + xlen) as u32).to_be_bytes());
        xing.extend((0..100).map(|i| (i * 256 / 100) as u8));
        xing.extend_from_slice(&[0, 0, 0, 50]);
        xing.extend_from_slice(b"LAME3.99r");
        xing.extend_from_slice(&[0u8; 12]);
        xing.extend_from_slice(&[0x24, 0x06, 0x00]);
        xing.resize(xlen, 0);
        let mut bytes = id3(rng);
        bytes.extend_from_slice(&xing);
        for p in &packets {
            bytes.extend_from_slice(p);
        }
        bytes.extend_from_slice(b"TAG");
        bytes.extend_from_slice(&[0u8; 125]);
        (bytes, packets, xlen as u32)
    }

    #[test]
    fn mp3_incremental_matches_one_shot() {
        let mut rng = Rng(7);
        let (bytes, packets, xlen) = mp3_stream(&mut rng, 40);
        let p = check_incremental(&bytes, &[FILE_FORMAT, DATA_FORMAT, DATA_OFFSET, BYTE_COUNT, PACKET_COUNT, READY], &packets);
        let total: u64 = packets.iter().map(|p| p.len() as u64).sum();
        assert_eq!(p.property(PACKET_COUNT, &[]), Ok(40u64.to_le_bytes().to_vec()));
        assert_eq!(p.property(BYTE_COUNT, &[]), Ok(total.to_le_bytes().to_vec()));
        assert_eq!(p.property(DATA_OFFSET, &[]), Ok((310 + xlen as u64).to_le_bytes().to_vec()));
        let f = p.format.unwrap();
        assert_eq!((f.format, f.rate, f.frames_per_packet, f.channels), (audiofile::MP3, 44100.0, 1152, 2));
        assert_eq!(p.property(FILE_FORMAT, &[]), Ok(prop(b"MPG3").to_le_bytes().to_vec()));
        assert_eq!(p.packet_table, Some((40 * 1152 - 1105 - 1007, 1105, 1007)));
        assert_eq!(p.property(MAX_PACKET, &[]), Ok(1045u32.to_le_bytes().to_vec()));
    }

    #[test]
    fn mp3_seek_and_discontinuity() {
        let mut rng = Rng(11);
        let (bytes, packets, _) = mp3_stream(&mut rng, 30);
        let (_, _, mut p) = collect(&bytes, &[]);
        let doff = p.data_offset.unwrap();
        let (rel, estimated) = p.seek(12).unwrap();
        assert!(!estimated);
        assert_eq!(rel, packets[..12].iter().map(|p| p.len() as u64).sum::<u64>());
        let at = (doff + rel) as usize;
        let mut got = Vec::new();
        let mut props = Vec::new();
        for (i, chunk) in bytes[at..].chunks(97).enumerate() {
            let (ev, r) = p.parse(chunk, if i == 0 { PARSE_DISCONTINUITY } else { 0 });
            assert_eq!(r, Ok(()));
            gather(ev, &mut props, &mut got);
        }
        assert!(props.is_empty());
        assert!(got == packets[12..]);
        assert_eq!(p.seek(35), Err(ERR_INVALID_PACKET_OFFSET));
        let mut fresh = Parser::new();
        let split = doff as usize + packets[..5].iter().map(|p| p.len()).sum::<usize>() + 3;
        let (ev, _) = fresh.parse(&bytes[..split], 0);
        let mut first = Vec::new();
        gather(ev, &mut props, &mut first);
        assert!(first == packets[..5]);
        let resume = split + packets[5].len() + 10;
        let (ev, r) = fresh.parse(&bytes[resume..], PARSE_DISCONTINUITY);
        assert_eq!(r, Ok(()));
        let mut rest = Vec::new();
        gather(ev, &mut props, &mut rest);
        assert!(rest == packets[7..]);
        let (rel, estimated) = fresh.seek(20).unwrap();
        assert!(estimated);
        assert!(rel > 0);
    }

    fn adts_frame(rng: &mut Rng, payload: usize, crc: bool) -> (Vec<u8>, Vec<u8>) {
        let header = if crc { 9 } else { 7 };
        let len = payload + header;
        let mut v = vec![0xff, if crc { 0xf0 } else { 0xf1 }, 0x50, 0x80 | (len >> 11) as u8, (len >> 3) as u8, ((len & 7) << 5) as u8 | 0x1f, 0xfc];
        if crc {
            v.extend_from_slice(&[0x12, 0x34]);
        }
        let body = rng.bytes(payload);
        v.extend_from_slice(&body);
        (v, body)
    }

    #[test]
    fn adts_incremental_matches_one_shot() {
        let mut rng = Rng(23);
        let mut bytes = id3(&mut rng);
        bytes.extend_from_slice(&[0u8; 17]);
        let mut packets = Vec::new();
        for i in 0..50 {
            let n = 100 + rng.below(400) as usize;
            let (frame, payload) = adts_frame(&mut rng, n, i % 7 == 3);
            bytes.extend_from_slice(&frame);
            packets.push(payload);
        }
        let p = check_incremental(&bytes, &[FILE_FORMAT, DATA_FORMAT, MAGIC_COOKIE, DATA_OFFSET, READY], &packets);
        let f = p.format.unwrap();
        assert_eq!((f.format, f.rate, f.flags, f.frames_per_packet, f.channels), (AAC, 44100.0, 2, 1024, 2));
        assert_eq!(p.property(FILE_FORMAT, &[]), Ok(prop(b"adts").to_le_bytes().to_vec()));
        assert_eq!(super::super::movie::cookie_config(&p.cookie), Some(vec![0x12, 0x10]));
        assert_eq!(p.property(DATA_OFFSET, &[]), Ok(327u64.to_le_bytes().to_vec()));
        assert_eq!(p.property(UPPER_BOUND, &[]), Ok(1536u32.to_le_bytes().to_vec()));
    }

    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&(body.len() as u64).to_be_bytes());
        v.extend_from_slice(body);
        v
    }

    fn caf_desc(format: &[u8; 4], flags: u32, bpp: u32, fpp: u32, channels: u32, bits: u32) -> Vec<u8> {
        let mut d = 44100f64.to_bits().to_be_bytes().to_vec();
        for w in [u32::from_be_bytes(*format), flags, bpp, fpp, channels, bits] {
            d.extend_from_slice(&w.to_be_bytes());
        }
        chunk(b"desc", &d)
    }

    #[test]
    fn caf_vbr_incremental_matches_one_shot() {
        let mut rng = Rng(31);
        let packets: Vec<Vec<u8>> = (0..60)
            .map(|_| {
                let n = 1 + rng.below(700) as usize;
                rng.bytes(n)
            })
            .collect();
        let mut pakt = Vec::new();
        pakt.extend_from_slice(&(packets.len() as u64).to_be_bytes());
        pakt.extend_from_slice(&(60i64 * 1024 - 2112 - 100).to_be_bytes());
        pakt.extend_from_slice(&2112u32.to_be_bytes());
        pakt.extend_from_slice(&100u32.to_be_bytes());
        for p in &packets {
            let n = p.len() as u32;
            if n >= 128 {
                pakt.push(0x80 | (n >> 7) as u8);
            }
            pakt.push((n & 0x7f) as u8);
        }
        let mut data = vec![0u8; 4];
        for p in &packets {
            data.extend_from_slice(p);
        }
        let mut bytes = b"caff\x00\x01\x00\x00".to_vec();
        bytes.extend(caf_desc(b"aac ", 2, 0, 1024, 2, 0));
        bytes.extend(chunk(b"kuki", &[3, 25, 0, 0, 0]));
        bytes.extend(chunk(b"free", &[0u8; 77]));
        bytes.extend(chunk(b"pakt", &pakt));
        bytes.extend(chunk(b"data", &data));
        let p = check_incremental(&bytes, &[FILE_FORMAT, DATA_FORMAT, MAGIC_COOKIE, DATA_OFFSET, BYTE_COUNT, PACKET_COUNT, READY], &packets);
        assert_eq!(p.packet_table, Some((60 * 1024 - 2212, 2112, 100)));
        let (_, _, mut p) = collect(&bytes, &[]);
        let doff = p.data_offset.unwrap() as usize;
        let (rel, estimated) = p.seek(33).unwrap();
        assert!(!estimated);
        let (ev, _) = p.parse(&bytes[doff + rel as usize..], PARSE_DISCONTINUITY);
        let mut got = Vec::new();
        gather(ev, &mut Vec::new(), &mut got);
        assert!(got == packets[33..]);
        assert_eq!(p.seek(61), Err(ERR_INVALID_PACKET_OFFSET));
    }

    #[test]
    fn caf_pcm_streaming_data_chunk() {
        let mut rng = Rng(41);
        let pcm = rng.bytes(4 * 3000);
        let mut bytes = b"caff\x00\x01\x00\x00".to_vec();
        bytes.extend(caf_desc(b"lpcm", 2 | 4, 4, 1, 2, 16));
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&u64::MAX.to_be_bytes());
        bytes.extend_from_slice(&[0u8; 4]);
        bytes.extend_from_slice(&pcm);
        let packets: Vec<Vec<u8>> = pcm.chunks(4).map(|c| c.to_vec()).collect();
        let p = check_incremental(&bytes, &[FILE_FORMAT, DATA_FORMAT, DATA_OFFSET, READY], &packets);
        assert_eq!(p.property(BYTE_COUNT, &[]), Err(ERR_UNSUPPORTED_PROPERTY));
    }

    #[test]
    fn wave_incremental_matches_one_shot() {
        let mut rng = Rng(43);
        let pcm = rng.bytes(2 * 5001);
        let mut bytes = b"RIFF\x00\x00\x00\x00WAVE".to_vec();
        bytes.extend_from_slice(b"fmt \x10\x00\x00\x00");
        bytes.extend_from_slice(&[1, 0, 1, 0, 0x22, 0x56, 0, 0, 0x44, 0xac, 0, 0, 2, 0, 16, 0]);
        bytes.extend_from_slice(b"LIST\x05\x00\x00\x00abcde\x00");
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&pcm);
        bytes.extend_from_slice(b"junk\x04\x00\x00\x00wxyz");
        let packets: Vec<Vec<u8>> = pcm.chunks(2).map(|c| c.to_vec()).collect();
        let p = check_incremental(&bytes, &[FILE_FORMAT, DATA_FORMAT, DATA_OFFSET, BYTE_COUNT, PACKET_COUNT, READY], &packets);
        assert_eq!(p.property(PACKET_COUNT, &[]), Ok(5001u64.to_le_bytes().to_vec()));
    }

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }

    fn be_words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    fn moov(sizes: &[u32], offset: u32) -> Vec<u8> {
        let config = audiofile::aac_config(2, 44100, 2).unwrap();
        let esds = bx(b"esds", &[vec![0u8; 4], audiofile::aac_cookie(&config, 128000)].concat());
        let mut entry = vec![0u8; 28];
        entry[7] = 1;
        entry[17] = 2;
        entry[19] = 16;
        entry[24..28].copy_from_slice(&(44100u32 << 16).to_be_bytes());
        entry.extend(esds);
        let n = sizes.len() as u32;
        let stsd = bx(b"stsd", &[be_words(&[0, 1]), bx(b"mp4a", &entry)].concat());
        let stts = bx(b"stts", &be_words(&[0, 1, n, 1024]));
        let stsc = bx(b"stsc", &be_words(&[0, 1, 1, n, 1]));
        let stsz = bx(b"stsz", &[be_words(&[0, 0, n]), be_words(sizes)].concat());
        let stco = bx(b"stco", &be_words(&[0, 1, offset]));
        let minf = bx(b"minf", &bx(b"stbl", &[stsd, stts, stsc, stsz, stco].concat()));
        let hdlr = bx(b"hdlr", &[vec![0u8; 8], b"soun".to_vec(), vec![0u8; 12]].concat());
        let mdhd = bx(b"mdhd", &be_words(&[0, 0, 0, 44100, n * 1024, 0]));
        let mdia = bx(b"mdia", &[mdhd, hdlr, minf].concat());
        let mvhd = bx(b"mvhd", &be_words(&[0, 0, 0, 44100, n * 1024]));
        bx(b"moov", &[mvhd, bx(b"trak", &mdia)].concat())
    }

    #[test]
    fn mp4_incremental_matches_one_shot() {
        let mut rng = Rng(53);
        let packets: Vec<Vec<u8>> = (0..45)
            .map(|_| {
                let n = 50 + rng.below(500) as usize;
                rng.bytes(n)
            })
            .collect();
        let sizes: Vec<u32> = packets.iter().map(|p| p.len() as u32).collect();
        let samples: Vec<u8> = packets.concat();
        let ftyp = bx(b"ftyp", b"M4A \x00\x00\x00\x00M4A mp42");
        let free = bx(b"free", &[0u8; 40]);
        let props = [FILE_FORMAT, DATA_FORMAT, MAGIC_COOKIE, DATA_OFFSET, BYTE_COUNT, PACKET_COUNT, READY];
        let head = ftyp.len() + moov(&sizes, 0).len() + free.len() + 8;
        let bytes = [ftyp.clone(), moov(&sizes, head as u32), free.clone(), bx(b"mdat", &samples)].concat();
        let p = check_incremental(&bytes, &props, &packets);
        assert_eq!(p.property(FILE_FORMAT, &[]), Ok(prop(b"m4af").to_le_bytes().to_vec()));
        assert_eq!(p.property(DATA_OFFSET, &[]), Ok((head as u64).to_le_bytes().to_vec()));
        assert_eq!(p.format.map(|f| (f.format, f.frames_per_packet, f.channels)), Some((AAC, 1024, 2)));
        let tail = ftyp.len() + 8;
        let bytes = [ftyp, bx(b"mdat", &samples), free, moov(&sizes, tail as u32)].concat();
        check_incremental(&bytes, &props, &packets);
    }

    #[test]
    fn unsupported_streams_fail_with_file_type_error() {
        let mut p = Parser::new();
        let (ev, r) = p.parse(b"RIFF\x10\x00\x00\x00AVI LIST", 0);
        assert!(ev.is_empty());
        assert_eq!(r, Err(Failure::Status(ERR_UNSUPPORTED_FILE_TYPE)));
        let mut p = Parser::new();
        let text = b"<html><body>not audio</body></html>\n".repeat(3000);
        let mut status = Ok(());
        for c in text.chunks(1000) {
            status = p.parse(c, 0).1;
            if status.is_err() {
                break;
            }
        }
        assert_eq!(status, Err(Failure::Status(ERR_UNSUPPORTED_FILE_TYPE)));
        assert_eq!(p.parse(b"more", 0).1, Err(Failure::Status(ERR_UNSUPPORTED_FILE_TYPE)));
    }
}

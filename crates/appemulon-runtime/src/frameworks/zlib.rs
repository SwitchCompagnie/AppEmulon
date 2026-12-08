use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use std::collections::HashMap;

const Z_OK: i32 = 0;
const Z_ERRNO: i32 = -1;
const Z_STREAM_END: i32 = 1;
const Z_STREAM_ERROR: i32 = -2;
const Z_DATA_ERROR: i32 = -3;
const Z_BUF_ERROR: i32 = -5;
const Z_FINISH: i32 = 4;

const NEXT_IN: u32 = 0;
const AVAIL_IN: u32 = 4;
const TOTAL_IN: u32 = 8;
const NEXT_OUT: u32 = 12;
const AVAIL_OUT: u32 = 16;
const TOTAL_OUT: u32 = 20;
const MSG: u32 = 24;
const STATE: u32 = 28;
const ADLER: u32 = 48;

#[derive(PartialEq, Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Wrap {
    Zlib,
    Raw,
    Gzip,
    Auto,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Gz {
    Header(Vec<u8>),
    Body,
    Trailer(Vec<u8>),
    Done,
}

struct Inflate {
    dec: Decompress,
    wrap: Wrap,
    window: u8,
    gz: Gz,
    crc: crc32fast::Hasher,
    pending: Vec<u8>,
    ended: bool,
    sync_have: u8,
}

struct Deflate {
    comp: Compress,
    wrap: Wrap,
    header_sent: bool,
    trailer: Vec<u8>,
    finished: bool,
    crc: crc32fast::Hasher,
    size: u32,
    adler: u32,
    level: i32,
    strategy: i32,
    window: u8,
}

const Z_HUFFMAN_ONLY: i32 = 2;
const Z_FIXED: i32 = 4;

fn zlib_header(window: u8, level: i32, strategy: i32) -> [u8; 2] {
    let flags = if strategy >= Z_HUFFMAN_ONLY || level < 2 {
        0
    } else if level < 6 {
        1
    } else if level == 6 {
        2
    } else {
        3
    };
    let mut h = (((window as u16 - 8) << 4 | 8) << 8) | (flags << 6);
    h += 31 - h % 31;
    h.to_be_bytes()
}

fn sync_search(mut got: u8, buf: &[u8]) -> (u8, usize) {
    let mut next = 0;
    while next < buf.len() && got < 4 {
        if buf[next] == if got < 2 { 0 } else { 0xff } {
            got += 1;
        } else if buf[next] != 0 {
            got = 0;
        } else {
            got = 4 - got;
        }
        next += 1;
    }
    (got, next)
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Z {
    In(Box<Inflate>),
    Out(Box<Deflate>),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    streams: HashMap<GuestPtr, Z>,
    crc_table: GuestPtr,
    gz_files: HashMap<GuestPtr, GzFile>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct GzFile {
    data: Vec<u8>,
    pos: usize,
    output: Option<GzOutput>,
    error: i32,
    message: GuestPtr,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct GzOutput {
    host: std::path::PathBuf,
    level: u32,
    append: bool,
}

fn adler32(mut a: u32, data: &[u8]) -> u32 {
    let mut s1 = a & 0xffff;
    let mut s2 = a >> 16;
    for chunk in data.chunks(5552) {
        for b in chunk {
            s1 += *b as u32;
            s2 += s1;
        }
        s1 %= 65521;
        s2 %= 65521;
    }
    a = (s2 << 16) | s1;
    a
}

fn wrap_for(bits: i32) -> (Wrap, u8) {
    if bits < 0 {
        (Wrap::Raw, (-bits).clamp(9, 15) as u8)
    } else if bits > 31 {
        (Wrap::Auto, (bits - 32).clamp(9, 15) as u8)
    } else if bits > 15 {
        (Wrap::Gzip, (bits - 16).clamp(9, 15) as u8)
    } else {
        (Wrap::Zlib, bits.clamp(9, 15) as u8)
    }
}

fn new_inflate(wrap: Wrap, window: u8) -> Inflate {
    let dec = match wrap {
        Wrap::Zlib => Decompress::new(true),
        _ => Decompress::new(false),
    };
    Inflate { dec, wrap, window, gz: Gz::Header(Vec::new()), crc: crc32fast::Hasher::new(), pending: Vec::new(), ended: false, sync_have: 0 }
}

fn inflate_init_with(m: &mut Machine, strm: GuestPtr, bits: i32) {
    let (wrap, window) = wrap_for(bits);
    m.fw.zlib.streams.insert(strm, Z::In(Box::new(new_inflate(wrap, window))));
    m.mem_mut().write_u32(strm + STATE, strm);
    m.mem_mut().write_u32(strm + MSG, 0);
    m.mem_mut().write_u32(strm + TOTAL_IN, 0);
    m.mem_mut().write_u32(strm + TOTAL_OUT, 0);
    m.mem_mut().write_u32(strm + ADLER, 1);
    m.ret_i32(Z_OK);
}

fn inflate_init(m: &mut Machine) {
    let (strm, _v, _size): (GuestPtr, GuestPtr, i32) = m.args();
    inflate_init_with(m, strm, 15);
}

fn inflate_init2(m: &mut Machine) {
    let (strm, bits, _v, _size): (GuestPtr, i32, GuestPtr, i32) = m.args();
    inflate_init_with(m, strm, bits);
}

fn gzip_header_len(h: &[u8]) -> Option<Result<usize, ()>> {
    if h.len() < 10 {
        return None;
    }
    if h[0] != 0x1f || h[1] != 0x8b || h[2] != 8 {
        return Some(Err(()));
    }
    let flags = h[3];
    let mut p = 10usize;
    if flags & 4 != 0 {
        if h.len() < p + 2 {
            return None;
        }
        p += 2 + (h[p] as usize | (h[p + 1] as usize) << 8);
    }
    for bit in [8u8, 16u8] {
        if flags & bit != 0 {
            let rest = h.get(p..)?;
            let z = rest.iter().position(|b| *b == 0)?;
            p += z + 1;
        }
    }
    if flags & 2 != 0 {
        p += 2;
    }
    if h.len() < p {
        return None;
    }
    Some(Ok(p))
}

fn inflate(m: &mut Machine) {
    let (strm, flush): (GuestPtr, i32) = m.args();
    let next_in = m.mem().read_u32(strm + NEXT_IN);
    let avail_in = m.mem().read_u32(strm + AVAIL_IN);
    let next_out = m.mem().read_u32(strm + NEXT_OUT);
    let avail_out = m.mem().read_u32(strm + AVAIL_OUT);
    let input = m.mem().bytes(next_in, avail_in).to_vec();
    let Some(Z::In(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    let mut consumed = 0usize;
    let mut out = vec![0u8; avail_out as usize];
    let mut produced = 0usize;
    let mut result = Z_OK;
    if st.wrap == Wrap::Auto {
        if input.is_empty() {
            m.ret_i32(Z_BUF_ERROR);
            return;
        }
        let gz = input[0] == 0x1f;
        st.wrap = if gz { Wrap::Gzip } else { Wrap::Zlib };
        st.dec = Decompress::new(!gz);
    }
    loop {
        match &mut st.gz {
            Gz::Header(buf) if st.wrap == Wrap::Gzip => {
                let need = input.len() - consumed;
                buf.extend_from_slice(&input[consumed..]);
                consumed += need;
                match gzip_header_len(buf) {
                    None => break,
                    Some(Err(())) => {
                        result = Z_DATA_ERROR;
                        break;
                    }
                    Some(Ok(n)) => {
                        let extra = buf.len() - n;
                        consumed -= extra;
                        st.gz = Gz::Body;
                    }
                }
            }
            Gz::Trailer(t) => {
                let take = (8 - t.len()).min(input.len() - consumed);
                t.extend_from_slice(&input[consumed..consumed + take]);
                consumed += take;
                if t.len() == 8 {
                    let crc = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
                    let ok = crc == st.crc.clone().finalize();
                    st.gz = Gz::Done;
                    result = if ok { Z_STREAM_END } else { Z_DATA_ERROR };
                }
                break;
            }
            Gz::Done => {
                result = Z_STREAM_END;
                break;
            }
            _ => {
                let take = st.pending.len().min(out.len() - produced);
                out[produced..produced + take].copy_from_slice(&st.pending[..take]);
                st.pending.drain(..take);
                let mut delivered = take;
                let mut used = 0usize;
                let mut made = 0usize;
                if !st.ended && st.pending.is_empty() {
                    let mut start = produced + take;
                    let mut status = Ok(Status::Ok);
                    while start < out.len() {
                        let from = consumed + used;
                        let remaining = input.len() - from;
                        let chunk = if remaining > 1 { (remaining - 1).min(256) } else { remaining };
                        let last = from + chunk == input.len();
                        let mode = if flush == Z_FINISH && last { FlushDecompress::Finish } else { FlushDecompress::None };
                        let before_in = st.dec.total_in();
                        let before_out = st.dec.total_out();
                        status = st.dec.decompress(&input[from..from + chunk], &mut out[start..], mode);
                        let u = (st.dec.total_in() - before_in) as usize;
                        let k = (st.dec.total_out() - before_out) as usize;
                        used += u;
                        made += k;
                        start += k;
                        if matches!(status, Ok(Status::StreamEnd) | Err(_)) || (u == 0 && k == 0) {
                            break;
                        }
                    }
                    delivered += made;
                    let mode = FlushDecompress::None;
                    if matches!(status, Ok(Status::Ok) | Ok(Status::BufError)) && start == out.len() {
                        let mut probe = [0u8; 64];
                        let before_out = st.dec.total_out();
                        let p = st.dec.decompress(&[], &mut probe, mode);
                        let extra = (st.dec.total_out() - before_out) as usize;
                        st.pending.extend_from_slice(&probe[..extra]);
                        if let Ok(Status::StreamEnd) = p {
                            status = Ok(Status::StreamEnd);
                        }
                    }
                    match status {
                        Ok(Status::StreamEnd) => st.ended = true,
                        Ok(Status::BufError) | Ok(Status::Ok) => {}
                        Err(_) => result = Z_DATA_ERROR,
                    }
                }
                if st.wrap == Wrap::Gzip {
                    st.crc.update(&out[produced..produced + delivered]);
                }
                consumed += used;
                produced += delivered;
                if result == Z_DATA_ERROR {
                    break;
                }
                if st.ended && st.pending.is_empty() {
                    if st.wrap == Wrap::Gzip {
                        st.gz = Gz::Trailer(Vec::new());
                        continue;
                    }
                    result = Z_STREAM_END;
                } else if used == 0 && made == 0 && delivered == 0 {
                    result = Z_BUF_ERROR;
                }
                break;
            }
        }
    }
    let out = out[..produced].to_vec();
    m.mem_mut().write_bytes(next_out, &out);
    let mem = m.mem_mut();
    mem.write_u32(strm + NEXT_IN, next_in + consumed as u32);
    mem.write_u32(strm + AVAIL_IN, avail_in - consumed as u32);
    mem.write_u32(strm + NEXT_OUT, next_out + produced as u32);
    mem.write_u32(strm + AVAIL_OUT, avail_out - produced as u32);
    let ti = mem.read_u32(strm + TOTAL_IN);
    let to = mem.read_u32(strm + TOTAL_OUT);
    mem.write_u32(strm + TOTAL_IN, ti + consumed as u32);
    mem.write_u32(strm + TOTAL_OUT, to + produced as u32);
    let ad = mem.read_u32(strm + ADLER);
    mem.write_u32(strm + ADLER, adler32(ad, &out));
    if result == Z_DATA_ERROR {
        let msg = m.alloc_static_cstr("invalid compressed data");
        m.mem_mut().write_u32(strm + MSG, msg);
    }
    m.ret_i32(result);
}

fn inflate_end(m: &mut Machine) {
    let (strm,): (GuestPtr,) = m.args();
    let r = if m.fw.zlib.streams.remove(&strm).is_some() { Z_OK } else { Z_STREAM_ERROR };
    m.mem_mut().write_u32(strm + STATE, 0);
    m.ret_i32(r);
}

fn inflate_reset(m: &mut Machine) {
    let (strm,): (GuestPtr,) = m.args();
    let Some(Z::In(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    let (wrap, window) = (st.wrap, st.window);
    **st = new_inflate(wrap, window);
    m.mem_mut().write_u32(strm + TOTAL_IN, 0);
    m.mem_mut().write_u32(strm + TOTAL_OUT, 0);
    m.mem_mut().write_u32(strm + ADLER, 1);
    m.ret_i32(Z_OK);
}

fn inflate_reset2(m: &mut Machine) {
    let (strm, bits): (GuestPtr, i32) = m.args();
    let Some(Z::In(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    let (wrap, window) = wrap_for(bits);
    **st = new_inflate(wrap, window);
    m.mem_mut().write_u32(strm + TOTAL_IN, 0);
    m.mem_mut().write_u32(strm + TOTAL_OUT, 0);
    m.mem_mut().write_u32(strm + ADLER, 1);
    m.ret_i32(Z_OK);
}

fn deflate_init_with(m: &mut Machine, strm: GuestPtr, level: i32, bits: i32, strategy: i32) {
    let (wrap, window) = wrap_for(bits);
    if wrap == Wrap::Auto {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    }
    let level = if level < 0 { 6 } else { level.clamp(0, 9) };
    let comp = Compress::new(Compression::new(level as u32), false);
    m.fw.zlib.streams.insert(
        strm,
        Z::Out(Box::new(Deflate {
            comp,
            wrap,
            header_sent: false,
            trailer: Vec::new(),
            finished: false,
            crc: crc32fast::Hasher::new(),
            size: 0,
            adler: 1,
            level,
            strategy: strategy.clamp(0, Z_FIXED),
            window,
        })),
    );
    let mem = m.mem_mut();
    mem.write_u32(strm + STATE, strm);
    mem.write_u32(strm + MSG, 0);
    mem.write_u32(strm + TOTAL_IN, 0);
    mem.write_u32(strm + TOTAL_OUT, 0);
    mem.write_u32(strm + ADLER, 1);
    m.ret_i32(Z_OK);
}

fn deflate_init(m: &mut Machine) {
    let (strm, level, _v, _size): (GuestPtr, i32, GuestPtr, i32) = m.args();
    deflate_init_with(m, strm, level, 15, 0);
}

fn deflate_init2(m: &mut Machine) {
    let (strm, level, _method, bits, _mem, strategy, _v, _size): (GuestPtr, i32, i32, i32, i32, i32, GuestPtr, i32) = m.args();
    deflate_init_with(m, strm, level, bits, strategy);
}

fn deflate(m: &mut Machine) {
    let (strm, flush): (GuestPtr, i32) = m.args();
    let r = deflate_run(m, strm, flush);
    m.ret_i32(r);
}

fn deflate_params(m: &mut Machine) {
    let (strm, level, strategy): (GuestPtr, i32, i32) = m.args();
    let level = if level == -1 { 6 } else { level };
    let total_in = m.mem().read_u32(strm + TOTAL_IN);
    let Some(Z::Out(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    if !(0..=9).contains(&level) || !(0..=Z_FIXED).contains(&strategy) {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    }
    if st.level == level && st.strategy == strategy {
        m.ret_i32(Z_OK);
        return;
    }
    if total_in != 0 && !st.finished {
        let r = deflate_run(m, strm, 1);
        if r == Z_STREAM_ERROR {
            m.ret_i32(r);
            return;
        }
        if m.mem().read_u32(strm + AVAIL_IN) != 0 || m.mem().read_u32(strm + AVAIL_OUT) == 0 {
            m.ret_i32(Z_BUF_ERROR);
            return;
        }
    }
    let Some(Z::Out(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    if !st.finished {
        st.comp = Compress::new(Compression::new(level as u32), false);
    }
    st.level = level;
    st.strategy = strategy;
    m.ret_i32(Z_OK);
}

fn deflate_run(m: &mut Machine, strm: GuestPtr, flush: i32) -> i32 {
    let next_in = m.mem().read_u32(strm + NEXT_IN);
    let avail_in = m.mem().read_u32(strm + AVAIL_IN);
    let next_out = m.mem().read_u32(strm + NEXT_OUT);
    let avail_out = m.mem().read_u32(strm + AVAIL_OUT);
    let input = m.mem().bytes(next_in, avail_in).to_vec();
    let Some(Z::Out(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        return Z_STREAM_ERROR;
    };
    let mut out = vec![0u8; avail_out as usize];
    let mut produced = 0usize;
    if !st.header_sent && st.wrap != Wrap::Raw {
        let h = if st.wrap == Wrap::Gzip { vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3] } else { zlib_header(st.window, st.level, st.strategy).to_vec() };
        if out.len() < h.len() {
            return Z_BUF_ERROR;
        }
        out[..h.len()].copy_from_slice(&h);
        produced = h.len();
        st.header_sent = true;
    }
    let mode = match flush {
        0 => FlushCompress::None,
        1 | 2 => FlushCompress::Sync,
        3 => FlushCompress::Full,
        _ => FlushCompress::Finish,
    };
    let mut consumed = 0usize;
    let mut result = Z_OK;
    if !st.finished {
        let bi = st.comp.total_in();
        let bo = st.comp.total_out();
        let status = st.comp.compress(&input, &mut out[produced..], mode);
        consumed = (st.comp.total_in() - bi) as usize;
        produced += (st.comp.total_out() - bo) as usize;
        st.crc.update(&input[..consumed]);
        st.adler = adler32(st.adler, &input[..consumed]);
        st.size = st.size.wrapping_add(consumed as u32);
        match status {
            Ok(Status::StreamEnd) => {
                st.finished = true;
                if st.wrap == Wrap::Gzip {
                    let crc = st.crc.clone().finalize();
                    st.trailer = [crc.to_le_bytes(), st.size.to_le_bytes()].concat();
                } else if st.wrap == Wrap::Zlib {
                    st.trailer = st.adler.to_be_bytes().to_vec();
                }
            }
            Ok(Status::BufError) => result = Z_BUF_ERROR,
            Ok(Status::Ok) => {}
            Err(_) => result = Z_STREAM_ERROR,
        }
    }
    if st.finished {
        let take = st.trailer.len().min(out.len() - produced);
        let part: Vec<u8> = st.trailer.drain(..take).collect();
        out[produced..produced + take].copy_from_slice(&part);
        produced += take;
        if st.trailer.is_empty() {
            result = Z_STREAM_END;
        }
    }
    let adler = if st.wrap == Wrap::Gzip { st.crc.clone().finalize() } else { st.adler };
    m.mem_mut().write_bytes(next_out, &out[..produced]);
    let mem = m.mem_mut();
    mem.write_u32(strm + NEXT_IN, next_in + consumed as u32);
    mem.write_u32(strm + AVAIL_IN, avail_in - consumed as u32);
    mem.write_u32(strm + NEXT_OUT, next_out + produced as u32);
    mem.write_u32(strm + AVAIL_OUT, avail_out - produced as u32);
    let ti = mem.read_u32(strm + TOTAL_IN);
    let to = mem.read_u32(strm + TOTAL_OUT);
    mem.write_u32(strm + TOTAL_IN, ti + consumed as u32);
    mem.write_u32(strm + TOTAL_OUT, to + produced as u32);
    mem.write_u32(strm + ADLER, adler);
    result
}

fn inflate_sync(m: &mut Machine) {
    let (strm,): (GuestPtr,) = m.args();
    let next_in = m.mem().read_u32(strm + NEXT_IN);
    let avail_in = m.mem().read_u32(strm + AVAIL_IN);
    if !matches!(m.fw.zlib.streams.get(&strm), Some(Z::In(_))) {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    }
    if avail_in == 0 {
        m.ret_i32(Z_BUF_ERROR);
        return;
    }
    let input = m.mem().bytes(next_in, avail_in).to_vec();
    let Some(Z::In(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    let (got, used) = sync_search(st.sync_have, &input);
    st.sync_have = got;
    let found = got == 4;
    if found {
        let window = st.window;
        **st = new_inflate(Wrap::Raw, window);
        st.gz = Gz::Body;
    }
    let mem = m.mem_mut();
    mem.write_u32(strm + NEXT_IN, next_in + used as u32);
    mem.write_u32(strm + AVAIL_IN, avail_in - used as u32);
    let ti = mem.read_u32(strm + TOTAL_IN);
    mem.write_u32(strm + TOTAL_IN, ti + used as u32);
    m.ret_i32(if found { Z_OK } else { Z_DATA_ERROR });
}

fn deflate_reset(m: &mut Machine) {
    let (strm,): (GuestPtr,) = m.args();
    let Some(Z::Out(st)) = m.fw.zlib.streams.get_mut(&strm) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    st.comp.reset();
    st.header_sent = false;
    st.trailer.clear();
    st.finished = false;
    st.crc = crc32fast::Hasher::new();
    st.size = 0;
    st.adler = 1;
    let mem = m.mem_mut();
    mem.write_u32(strm + TOTAL_IN, 0);
    mem.write_u32(strm + TOTAL_OUT, 0);
    mem.write_u32(strm + ADLER, 1);
    m.ret_i32(Z_OK);
}

fn deflate_end(m: &mut Machine) {
    let (strm,): (GuestPtr,) = m.args();
    let r = if m.fw.zlib.streams.remove(&strm).is_some() { Z_OK } else { Z_STREAM_ERROR };
    m.mem_mut().write_u32(strm + STATE, 0);
    m.ret_i32(r);
}

fn compress_level(m: &mut Machine, dest: GuestPtr, dest_len: GuestPtr, src: GuestPtr, src_len: u32, level: i32) {
    let input = m.mem().bytes(src, src_len).to_vec();
    let lvl = if level < 0 { Compression::default() } else { Compression::new(level.clamp(0, 9) as u32) };
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), lvl);
    use std::io::Write;
    let data = e.write_all(&input).and_then(|_| e.finish());
    let Ok(data) = data else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    let cap = m.mem().read_u32(dest_len) as usize;
    if data.len() > cap {
        m.ret_i32(Z_BUF_ERROR);
        return;
    }
    m.mem_mut().write_bytes(dest, &data);
    m.mem_mut().write_u32(dest_len, data.len() as u32);
    m.ret_i32(Z_OK);
}

fn compress(m: &mut Machine) {
    let (dest, dest_len, src, src_len): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    compress_level(m, dest, dest_len, src, src_len, -1);
}

fn compress2(m: &mut Machine) {
    let (dest, dest_len, src, src_len, level): (GuestPtr, GuestPtr, GuestPtr, u32, i32) = m.args();
    compress_level(m, dest, dest_len, src, src_len, level);
}

fn compress_bound(m: &mut Machine) {
    let (n,): (u32,) = m.args();
    m.ret_u32(n + (n >> 12) + (n >> 14) + (n >> 25) + 13);
}

fn uncompress(m: &mut Machine) {
    let (dest, dest_len, src, src_len): (GuestPtr, GuestPtr, GuestPtr, u32) = m.args();
    let input = m.mem().bytes(src, src_len).to_vec();
    let cap = m.mem().read_u32(dest_len) as usize;
    let mut d = Decompress::new(true);
    let mut out = vec![0u8; cap + 1];
    let status = d.decompress(&input, &mut out, FlushDecompress::Finish);
    let n = d.total_out() as usize;
    match status {
        Ok(Status::StreamEnd) if n <= cap => {
            m.mem_mut().write_bytes(dest, &out[..n]);
            m.mem_mut().write_u32(dest_len, n as u32);
            m.ret_i32(Z_OK);
        }
        Ok(_) if n > cap => m.ret_i32(Z_BUF_ERROR),
        Ok(_) => m.ret_i32(Z_DATA_ERROR),
        Err(_) => m.ret_i32(Z_DATA_ERROR),
    }
}

fn crc32(m: &mut Machine) {
    let (crc, buf, len): (u32, GuestPtr, u32) = m.args();
    if buf == 0 {
        m.ret_u32(0);
        return;
    }
    let data = m.mem().bytes(buf, len).to_vec();
    let mut h = crc32fast::Hasher::new_with_initial(crc);
    h.update(&data);
    m.ret_u32(h.finalize());
}

fn adler32_fn(m: &mut Machine) {
    let (a, buf, len): (u32, GuestPtr, u32) = m.args();
    if buf == 0 {
        m.ret_u32(1);
        return;
    }
    let data = m.mem().bytes(buf, len).to_vec();
    m.ret_u32(adler32(a, &data));
}

fn get_crc_table(m: &mut Machine) {
    if m.fw.zlib.crc_table == 0 {
        let p = m.alloc_static(1024);
        for n in 0..256u32 {
            let mut c = n;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            m.mem_mut().write_u32(p + n * 4, c);
        }
        m.fw.zlib.crc_table = p;
    }
    let r = m.fw.zlib.crc_table;
    m.ret_u32(r);
}

fn gz_decode(raw: Vec<u8>) -> Option<Vec<u8>> {
    if raw.len() < 2 || raw[0] != 0x1f || raw[1] != 0x8b {
        return Some(raw);
    }
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::MultiGzDecoder::new(&raw[..]), &mut out).ok()?;
    Some(out)
}

fn gzopen(m: &mut Machine) {
    let (path, mode): (GuestPtr, GuestPtr) = m.args();
    let mode = m.mem().cstr(mode);
    let p = m.mem().cstr(path);
    if mode.contains('+') {
        crate::libc::set_errno(m, 22);
        m.ret_u32(0);
        return;
    }
    let writing = mode.contains('w') || mode.contains('a');
    let output = if writing {
        let Some(h) = m.fs.resolve(&p) else {
            crate::libc::set_errno(m, 2);
            m.ret_u32(0);
            return;
        };
        if !h.writable {
            crate::libc::set_errno(m, 13);
            m.ret_u32(0);
            return;
        }
        let append = mode.contains('a');
        let created = if append { std::fs::OpenOptions::new().append(true).create(true).open(&h.host) } else { std::fs::File::create(&h.host) };
        if created.is_err() {
            crate::libc::set_errno(m, 2);
            m.ret_u32(0);
            return;
        }
        let level = mode.chars().find_map(|c| c.to_digit(10)).unwrap_or(6);
        Some(GzOutput { host: h.host, level, append })
    } else {
        None
    };
    let data = if writing { Some(Vec::new()) } else { m.fs.resolve(&p).and_then(|h| std::fs::read(h.host).ok()).and_then(gz_decode) };
    let Some(data) = data else {
        m.ret_u32(0);
        return;
    };
    let f = m.heap.alloc(16);
    m.mem_mut().fill(f, 0, 16);
    m.fw.zlib.gz_files.insert(f, GzFile { data, pos: 0, output, error: Z_OK, message: 0 });
    m.ret_u32(f);
}

fn gzwrite(m: &mut Machine) {
    let (f, buf, len): (GuestPtr, GuestPtr, u32) = m.args();
    let bytes = m.mem().bytes(buf, len).to_vec();
    let Some(g) = m.fw.zlib.gz_files.get_mut(&f) else {
        m.ret_i32(0);
        return;
    };
    if g.output.is_none() {
        g.error = Z_STREAM_ERROR;
        m.ret_i32(0);
        return;
    }
    g.data.extend_from_slice(&bytes);
    m.ret_i32(len as i32);
}

fn gzerror(m: &mut Machine) {
    let (f, errnum): (GuestPtr, GuestPtr) = m.args();
    let Some(err) = m.fw.zlib.gz_files.get(&f).map(|g| g.error) else {
        if errnum != 0 {
            m.mem_mut().write_u32(errnum, Z_STREAM_ERROR as u32);
        }
        m.ret_u32(0);
        return;
    };
    if errnum != 0 {
        m.mem_mut().write_u32(errnum, err as u32);
    }
    let text = match err {
        Z_OK => "",
        Z_STREAM_ERROR => "stream error",
        _ => "file error",
    };
    let cached = m.fw.zlib.gz_files.get(&f).map(|g| g.message).unwrap_or(0);
    let p = if cached != 0 {
        cached
    } else {
        let p = m.heap.alloc(32);
        if let Some(g) = m.fw.zlib.gz_files.get_mut(&f) {
            g.message = p;
        }
        p
    };
    m.mem_mut().write_bytes(p, text.as_bytes());
    m.mem_mut().write_u8(p + text.len() as u32, 0);
    m.ret_u32(p);
}

fn gzread(m: &mut Machine) {
    let (f, buf, len): (GuestPtr, GuestPtr, u32) = m.args();
    let Some(g) = m.fw.zlib.gz_files.get_mut(&f) else {
        m.ret_i32(-1);
        return;
    };
    let n = (len as usize).min(g.data.len() - g.pos);
    let chunk = g.data[g.pos..g.pos + n].to_vec();
    g.pos += n;
    m.mem_mut().write_bytes(buf, &chunk);
    m.ret_i32(n as i32);
}

fn gzclose(m: &mut Machine) {
    let (f,): (GuestPtr,) = m.args();
    let Some(g) = m.fw.zlib.gz_files.remove(&f) else {
        m.ret_i32(Z_STREAM_ERROR);
        return;
    };
    if g.message != 0 {
        m.heap.free(g.message);
    }
    m.heap.free(f);
    let mut r = Z_OK;
    if let Some(out) = g.output {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), Compression::new(out.level.min(9)));
        let packed = std::io::Write::write_all(&mut enc, &g.data).ok().and_then(|_| enc.finish().ok());
        let written = packed.and_then(|bytes| {
            let file = if out.append { std::fs::OpenOptions::new().append(true).create(true).open(&out.host) } else { std::fs::File::create(&out.host) };
            file.ok().and_then(|mut fh| std::io::Write::write_all(&mut fh, &bytes).ok())
        });
        if written.is_none() {
            r = Z_ERRNO;
        }
    }
    m.ret_i32(r);
}

fn zlib_version(m: &mut Machine) {
    let p = m.alloc_static_cstr("1.2.5");
    m.ret_u32(p);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_inflateInit_", inflate_init),
    ("_inflateInit2_", inflate_init2),
    ("_inflate", inflate),
    ("_inflateEnd", inflate_end),
    ("_inflateReset", inflate_reset),
    ("_inflateReset2", inflate_reset2),
    ("_deflateInit_", deflate_init),
    ("_deflateInit2_", deflate_init2),
    ("_deflate", deflate),
    ("_deflateReset", deflate_reset),
    ("_deflateParams", deflate_params),
    ("_inflateSync", inflate_sync),
    ("_deflateEnd", deflate_end),
    ("_compress", compress),
    ("_compress2", compress2),
    ("_compressBound", compress_bound),
    ("_uncompress", uncompress),
    ("_crc32", crc32),
    ("_adler32", adler32_fn),
    ("_get_crc_table", get_crc_table),
    ("_zlibVersion", zlib_version),
    ("_gzopen", gzopen),
    ("_gzread", gzread),
    ("_gzclose", gzclose),
    ("_gzwrite", gzwrite),
    ("_gzerror", gzerror),
];

crate::unsaveable!(Inflate, "a zlib inflate stream is open");
crate::unsaveable!(Deflate, "a zlib deflate stream is open");

#[cfg(test)]
mod uncompress_tests {
    use crate::testbench::Bench;

    #[test]
    fn uncompress_fills_an_exactly_sized_buffer() {
        let mut b = Bench::new();
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 251) as u8).collect();
        let src = b.bytes(&data);
        let bound = b.call_u32("_compressBound", &[data.len() as u32]);
        let packed = b.alloc(bound);
        let packed_len = b.alloc(4);
        b.write(packed_len, &bound.to_le_bytes());
        assert_eq!(b.call_u32("_compress", &[packed, packed_len, src, data.len() as u32]), 0);
        let plen = b.read_u32(packed_len);
        let out = b.alloc(data.len() as u32);
        let out_len = b.alloc(4);
        b.write(out_len, &(data.len() as u32).to_le_bytes());
        assert_eq!(b.call_u32("_uncompress", &[out, out_len, packed, plen]), 0);
        assert_eq!(b.read_u32(out_len), data.len() as u32);
        assert_eq!(b.read(out, data.len() as u32), data);
        b.write(out_len, &((data.len() - 1) as u32).to_le_bytes());
        assert_eq!(b.call_u32("_uncompress", &[out, out_len, packed, plen]) as i32, -5);
        b.write(out_len, &(data.len() as u32).to_le_bytes());
        assert_eq!(b.call_u32("_uncompress", &[out, out_len, packed, plen / 2]) as i32, -3);
    }

    fn stream(b: &mut Bench) -> u32 {
        let s = b.alloc(56);
        b.write(s, &[0u8; 56]);
        s
    }

    fn set(b: &mut Bench, s: u32, off: u32, v: u32) {
        b.write(s + off, &v.to_le_bytes());
    }

    fn sample() -> Vec<u8> {
        (0..20000u32).map(|i| ((i % 97) as u8) ^ ((i / 300) as u8)).collect()
    }

    fn pack_in_two(b: &mut Bench, data: &[u8], middle_flush: u32, new_level: Option<u32>) -> (Vec<u8>, u32) {
        let src = b.bytes(data);
        let out = b.alloc(60000);
        let s = stream(b);
        assert_eq!(b.call_u32("_deflateInit_", &[s, 1, 0, 56]), 0);
        set(b, s, 0, src);
        set(b, s, 4, 10000);
        set(b, s, 12, out);
        set(b, s, 16, 60000);
        assert_eq!(b.call_u32("_deflate", &[s, middle_flush]), 0);
        let first = b.read_u32(s + 20);
        if let Some(l) = new_level {
            assert_eq!(b.call_u32("_deflateParams", &[s, l, 0]), 0);
            assert_eq!(b.call_u32("_deflateParams", &[s, 12, 0]) as i32, -2);
        }
        set(b, s, 4, data.len() as u32 - 10000);
        assert_eq!(b.call_u32("_deflate", &[s, 4]), 1);
        let n = b.read_u32(s + 20);
        assert_eq!(b.read_u32(s + 8), data.len() as u32);
        assert_eq!(b.call_u32("_deflateEnd", &[s]), 0);
        (b.read(out, n), first)
    }

    #[test]
    fn deflate_params_keeps_one_valid_zlib_stream() {
        use std::io::Read;
        let mut b = Bench::new();
        let data = sample();
        let (packed, _) = pack_in_two(&mut b, &data, 0, Some(9));
        assert_eq!(&packed[..2], &[0x78, 0x01]);
        let mut back = Vec::new();
        flate2::read::ZlibDecoder::new(&packed[..]).read_to_end(&mut back).expect("valid zlib stream");
        assert_eq!(back, data);
    }

    #[test]
    fn inflate_sync_resumes_after_a_full_flush_point() {
        let mut b = Bench::new();
        let data = sample();
        let (packed, first) = pack_in_two(&mut b, &data, 3, None);
        assert_eq!(&packed[first as usize - 4..first as usize], &[0, 0, 0xff, 0xff]);
        let s = stream(&mut b);
        assert_eq!(b.call_u32("_inflateInit_", &[s, 0, 56]), 0);
        let junk = b.bytes(&[1, 2, 3]);
        set(&mut b, s, 0, junk);
        set(&mut b, s, 4, 3);
        assert_eq!(b.call_u32("_inflateSync", &[s]) as i32, -3);
        assert_eq!(b.read_u32(s + 4), 0);
        assert_eq!(b.call_u32("_inflateSync", &[s]) as i32, -5);
        let tail = b.bytes(&packed[first as usize - 6..]);
        set(&mut b, s, 0, tail);
        set(&mut b, s, 4, packed.len() as u32 - first + 6);
        assert_eq!(b.call_u32("_inflateSync", &[s]), 0);
        assert_eq!(b.read_u32(s + 4), packed.len() as u32 - first);
        let out = b.alloc(20000);
        set(&mut b, s, 12, out);
        set(&mut b, s, 16, 20000);
        assert_eq!(b.call_u32("_inflate", &[s, 4]), 1);
        let n = b.read_u32(s + 20);
        assert_eq!(b.read(out, n), data[10000..].to_vec());
        assert_eq!(b.call_u32("_inflateEnd", &[s]), 0);
    }
}

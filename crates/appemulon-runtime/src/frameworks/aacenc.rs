pub const FRAME: usize = 1024;
const WINDOW: usize = 2 * FRAME;
const MAX_QUANT: u32 = 8191;
const SF_OFFSET: i32 = 100;
const ESC_CODEBOOK: u32 = 11;
const ZERO_CODEBOOK: u32 = 0;
const MAX_CHANNEL_BITS: usize = 6144;

const SWB_48K: &[u16] = &[
    0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 72, 80, 88, 96, 108, 120, 132, 144, 160, 176, 196, 216, 240, 264, 292, 320, 352, 384, 416, 448, 480, 512, 544,
    576, 608, 640, 672, 704, 736, 768, 800, 832, 864, 896, 928, 1024,
];
const SWB_32K: &[u16] = &[
    0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 72, 80, 88, 96, 108, 120, 132, 144, 160, 176, 196, 216, 240, 264, 292, 320, 352, 384, 416, 448, 480, 512, 544,
    576, 608, 640, 672, 704, 736, 768, 800, 832, 864, 896, 928, 960, 992, 1024,
];
const SWB_24K: &[u16] = &[
    0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 52, 60, 68, 76, 84, 92, 100, 108, 116, 124, 136, 148, 160, 172, 188, 204, 220, 240, 260, 284, 308, 336, 364, 396, 432,
    468, 508, 552, 600, 652, 704, 768, 832, 896, 960, 1024,
];
const SWB_16K: &[u16] = &[
    0, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80, 88, 100, 112, 124, 136, 148, 160, 172, 184, 196, 212, 228, 244, 260, 280, 300, 320, 344, 368, 396, 424, 456, 492, 532, 572,
    616, 664, 716, 772, 832, 896, 960, 1024,
];
const SWB_8K: &[u16] = &[
    0, 12, 24, 36, 48, 60, 72, 84, 96, 108, 120, 132, 144, 156, 172, 188, 204, 220, 236, 252, 268, 288, 308, 328, 348, 372, 396, 420, 448, 476, 508, 544, 580, 620, 664,
    712, 764, 820, 880, 944, 1024,
];

#[rustfmt::skip]
const HCB11_LENS: [u8; 289] = [
     4,  5,  6,  7,  8,  8,  9, 10, 10, 10, 11, 11, 12, 11, 12, 12,
    10,  5,  4,  5,  6,  7,  7,  8,  8,  9,  9,  9, 10, 10, 10, 10,
    11,  8,  6,  5,  5,  6,  7,  7,  8,  8,  8,  9,  9,  9, 10, 10,
    10, 10,  8,  7,  6,  6,  6,  7,  7,  8,  8,  8,  9,  9,  9, 10,
    10, 10, 10,  8,  8,  7,  7,  7,  7,  8,  8,  8,  8,  9,  9,  9,
    10, 10, 10, 10,  8,  8,  7,  7,  7,  7,  8,  8,  8,  9,  9,  9,
     9, 10, 10, 10, 10,  8,  9,  8,  8,  8,  8,  8,  8,  8,  9,  9,
     9, 10, 10, 10, 10, 10,  8,  9,  8,  8,  8,  8,  8,  8,  9,  9,
     9, 10, 10, 10, 10, 10, 10,  8, 10,  9,  8,  8,  9,  9,  9,  9,
     9, 10, 10, 10, 10, 10, 10, 11,  8, 10,  9,  9,  9,  9,  9,  9,
     9, 10, 10, 10, 10, 10, 10, 11, 11,  8, 11,  9,  9,  9,  9,  9,
     9, 10, 10, 10, 10, 10, 11, 10, 11, 11,  8, 11, 10,  9,  9, 10,
     9, 10, 10, 10, 10, 10, 11, 11, 11, 11, 11,  8, 11, 10, 10, 10,
    10, 10, 10, 10, 10, 10, 10, 11, 11, 11, 11, 11,  9, 11, 10,  9,
     9, 10, 10, 10, 10, 10, 10, 11, 11, 11, 11, 11, 11,  9, 11, 10,
    10, 10, 10, 10, 10, 10, 10, 10, 11, 11, 11, 11, 11, 11,  9, 12,
    10, 10, 10, 10, 10, 10, 10, 11, 11, 11, 11, 11, 11, 12, 12,  9,
     9,  8,  8,  8,  8,  8,  8,  8,  8,  8,  8,  8,  8,  8,  8,  9,
     5,
];

#[rustfmt::skip]
const HCB11_CODES: [u16; 289] = [
    0x000, 0x006, 0x019, 0x03d, 0x09c, 0x0c6, 0x1a7, 0x390, 0x3c2, 0x3df, 0x7e6, 0x7f3, 0xffb, 0x7ec, 0xffa, 0xffe,
    0x38e, 0x005, 0x001, 0x008, 0x014, 0x037, 0x042, 0x092, 0x0af, 0x191, 0x1a5, 0x1b5, 0x39e, 0x3c0, 0x3a2, 0x3cd,
    0x7d6, 0x0ae, 0x017, 0x007, 0x009, 0x018, 0x039, 0x040, 0x08e, 0x0a3, 0x0b8, 0x199, 0x1ac, 0x1c1, 0x3b1, 0x396,
    0x3be, 0x3ca, 0x09d, 0x03c, 0x015, 0x016, 0x01a, 0x03b, 0x044, 0x091, 0x0a5, 0x0be, 0x196, 0x1ae, 0x1b9, 0x3a1,
    0x391, 0x3a5, 0x3d5, 0x094, 0x09a, 0x036, 0x038, 0x03a, 0x041, 0x08c, 0x09b, 0x0b0, 0x0c3, 0x19e, 0x1ab, 0x1bc,
    0x39f, 0x38f, 0x3a9, 0x3cf, 0x093, 0x0bf, 0x03e, 0x03f, 0x043, 0x045, 0x09e, 0x0a7, 0x0b9, 0x194, 0x1a2, 0x1ba,
    0x1c3, 0x3a6, 0x3a7, 0x3bb, 0x3d4, 0x09f, 0x1a0, 0x08f, 0x08d, 0x090, 0x098, 0x0a6, 0x0b6, 0x0c4, 0x19f, 0x1af,
    0x1bf, 0x399, 0x3bf, 0x3b4, 0x3c9, 0x3e7, 0x0a8, 0x1b6, 0x0ab, 0x0a4, 0x0aa, 0x0b2, 0x0c2, 0x0c5, 0x198, 0x1a4,
    0x1b8, 0x38c, 0x3a4, 0x3c4, 0x3c6, 0x3dd, 0x3e8, 0x0ad, 0x3af, 0x192, 0x0bd, 0x0bc, 0x18e, 0x197, 0x19a, 0x1a3,
    0x1b1, 0x38d, 0x398, 0x3b7, 0x3d3, 0x3d1, 0x3db, 0x7dd, 0x0b4, 0x3de, 0x1a9, 0x19b, 0x19c, 0x1a1, 0x1aa, 0x1ad,
    0x1b3, 0x38b, 0x3b2, 0x3b8, 0x3ce, 0x3e1, 0x3e0, 0x7d2, 0x7e5, 0x0b7, 0x7e3, 0x1bb, 0x1a8, 0x1a6, 0x1b0, 0x1b2,
    0x1b7, 0x39b, 0x39a, 0x3ba, 0x3b5, 0x3d6, 0x7d7, 0x3e4, 0x7d8, 0x7ea, 0x0ba, 0x7e8, 0x3a0, 0x1bd, 0x1b4, 0x38a,
    0x1c4, 0x392, 0x3aa, 0x3b0, 0x3bc, 0x3d7, 0x7d4, 0x7dc, 0x7db, 0x7d5, 0x7f0, 0x0c1, 0x7fb, 0x3c8, 0x3a3, 0x395,
    0x39d, 0x3ac, 0x3ae, 0x3c5, 0x3d8, 0x3e2, 0x3e6, 0x7e4, 0x7e7, 0x7e0, 0x7e9, 0x7f7, 0x190, 0x7f2, 0x393, 0x1be,
    0x1c0, 0x394, 0x397, 0x3ad, 0x3c3, 0x3c1, 0x3d2, 0x7da, 0x7d9, 0x7df, 0x7eb, 0x7f4, 0x7fa, 0x195, 0x7f8, 0x3bd,
    0x39c, 0x3ab, 0x3a8, 0x3b3, 0x3b9, 0x3d0, 0x3e3, 0x3e5, 0x7e2, 0x7de, 0x7ed, 0x7f1, 0x7f9, 0x7fc, 0x193, 0xffd,
    0x3dc, 0x3b6, 0x3c7, 0x3cc, 0x3cb, 0x3d9, 0x3da, 0x7d3, 0x7e1, 0x7ee, 0x7ef, 0x7f5, 0x7f6, 0xffc, 0xfff, 0x19d,
    0x1c2, 0x0b5, 0x0a1, 0x096, 0x097, 0x095, 0x099, 0x0a0, 0x0a2, 0x0ac, 0x0a9, 0x0b1, 0x0b3, 0x0bb, 0x0c0, 0x18f,
    0x004,
];

const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];

pub fn rate_index(rate: u32) -> Option<u32> {
    RATES.iter().position(|r| *r == rate).map(|i| i as u32)
}

pub fn supported(rate: u32, channels: u32) -> bool {
    (1..=2).contains(&channels) && bands_for(rate).is_some()
}

fn bands_for(rate: u32) -> Option<&'static [u16]> {
    match rate {
        48000 | 44100 => Some(SWB_48K),
        32000 => Some(SWB_32K),
        24000 | 22050 => Some(SWB_24K),
        16000 | 12000 | 11025 => Some(SWB_16K),
        8000 => Some(SWB_8K),
        _ => None,
    }
}

pub fn audio_specific_config(rate: u32, channels: u32) -> Vec<u8> {
    let mut w = BitWriter::default();
    w.put(2, 5);
    w.put(rate_index(rate).unwrap_or(4), 4);
    w.put(channels, 4);
    w.put(0, 3);
    w.finish()
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    acc: u64,
    used: u32,
    count: usize,
}

impl BitWriter {
    fn put(&mut self, value: u32, bits: u32) {
        if bits == 0 {
            return;
        }
        self.count += bits as usize;
        self.acc = (self.acc << bits) | (value as u64 & ((1u64 << bits) - 1));
        self.used += bits;
        while self.used >= 8 {
            self.used -= 8;
            self.bytes.push((self.acc >> self.used) as u8);
        }
    }

    fn align(&mut self) {
        let pad = (8 - self.used % 8) % 8;
        self.put(0, pad);
    }

    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.bytes
    }
}

#[derive(Clone, Copy)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    fn mul(self, o: Complex) -> Complex {
        Complex { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
}

struct Mdct {
    n: usize,
    twiddle: Vec<Complex>,
    roots: Vec<Complex>,
}

impl Mdct {
    fn new(n: usize) -> Mdct {
        let m = n / 2;
        let twiddle = (0..m / 2)
            .map(|k| {
                let a = -std::f64::consts::PI * (8 * k + 1) as f64 / (8 * m) as f64;
                Complex { re: a.cos() as f32, im: a.sin() as f32 }
            })
            .collect();
        let size = m / 2;
        let roots = (0..size / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / size as f64;
                Complex { re: a.cos() as f32, im: a.sin() as f32 }
            })
            .collect();
        Mdct { n, twiddle, roots }
    }

    fn fft(&self, data: &mut [Complex]) {
        let size = data.len();
        let mut j = 0;
        for i in 1..size {
            let mut bit = size >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                data.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= size {
            let step = size / len;
            for start in (0..size).step_by(len) {
                for k in 0..len / 2 {
                    let w = self.roots[k * step];
                    let a = data[start + k];
                    let b = data[start + k + len / 2].mul(w);
                    data[start + k] = Complex { re: a.re + b.re, im: a.im + b.im };
                    data[start + k + len / 2] = Complex { re: a.re - b.re, im: a.im - b.im };
                }
            }
            len <<= 1;
        }
    }

    fn forward(&self, input: &[f32], out: &mut [f32]) {
        let n = self.n;
        let m = n / 2;
        let q = n / 4;
        let mut v = vec![0f32; m];
        for i in 0..q {
            v[i] = -input[3 * q - 1 - i] - input[3 * q + i];
            v[q + i] = input[i] - input[m - 1 - i];
        }
        let mut z: Vec<Complex> = (0..m / 2).map(|k| Complex { re: v[2 * k], im: v[m - 1 - 2 * k] }.mul(self.twiddle[k])).collect();
        self.fft(&mut z);
        for k in 0..m / 2 {
            let d = z[k].mul(self.twiddle[k]);
            out[2 * k] = d.re;
            out[m - 1 - 2 * k] = -d.im;
        }
    }
}

fn quantize(x: f32, step: f32) -> u32 {
    ((x.abs() / step).powf(0.75) + 0.4054) as u32
}

fn escape(w: &mut BitWriter, v: u32) {
    let n = 31 - v.leading_zeros();
    w.put((1 << (n - 4)) - 1, n - 4);
    w.put(0, 1);
    w.put(v - (1 << n), n);
}

fn write_ics(w: &mut BitWriter, q: &[i32], bands: &[u16], max_sfb: usize, gain: u32) {
    let books: Vec<u32> = (0..max_sfb)
        .map(|b| if q[bands[b] as usize..bands[b + 1] as usize].iter().all(|v| *v == 0) { ZERO_CODEBOOK } else { ESC_CODEBOOK })
        .collect();
    w.put(gain, 8);
    w.put(0, 1);
    w.put(0, 2);
    w.put(0, 1);
    w.put(max_sfb as u32, 6);
    w.put(0, 1);
    let mut b = 0;
    while b < max_sfb {
        let book = books[b];
        let mut end = b;
        while end < max_sfb && books[end] == book {
            end += 1;
        }
        w.put(book, 4);
        let mut len = end - b;
        while len >= 31 {
            w.put(31, 5);
            len -= 31;
        }
        w.put(len as u32, 5);
        b = end;
    }
    for book in &books {
        if *book != ZERO_CODEBOOK {
            w.put(0, 1);
        }
    }
    w.put(0, 3);
    for (band, book) in books.iter().enumerate() {
        if *book == ZERO_CODEBOOK {
            continue;
        }
        for pair in q[bands[band] as usize..bands[band + 1] as usize].as_chunks::<2>().0.iter() {
            let (y, z) = (pair[0].unsigned_abs(), pair[1].unsigned_abs());
            let idx = (y.min(16) * 17 + z.min(16)) as usize;
            w.put(HCB11_CODES[idx] as u32, HCB11_LENS[idx] as u32);
            for v in pair {
                if *v != 0 {
                    w.put((*v < 0) as u32, 1);
                }
            }
            for v in [y, z] {
                if v >= 16 {
                    escape(w, v);
                }
            }
        }
    }
}

fn quantize_all(spec: &[f32], gain: u32, limit: usize) -> Option<Vec<i32>> {
    let step = 2f32.powf(0.25 * (gain as i32 - SF_OFFSET) as f32);
    let mut q = vec![0i32; FRAME];
    for (i, x) in spec.iter().enumerate().take(limit) {
        let v = quantize(*x, step);
        if v > MAX_QUANT {
            return None;
        }
        q[i] = if *x < 0.0 { -(v as i32) } else { v as i32 };
    }
    Some(q)
}

fn ics_bits(q: &[i32], bands: &[u16], max_sfb: usize, gain: u32) -> usize {
    let mut w = BitWriter::default();
    write_ics(&mut w, q, bands, max_sfb, gain);
    w.count
}

pub struct Encoder {
    rate: u32,
    channels: usize,
    bands: &'static [u16],
    max_sfb: usize,
    budget: usize,
    window: Vec<f32>,
    mdct: Mdct,
    history: Vec<Vec<f32>>,
    pending: Vec<Vec<f32>>,
}

impl Encoder {
    pub fn new(rate: u32, channels: u32, bitrate: u32) -> Result<Encoder, String> {
        let bands = bands_for(rate).ok_or_else(|| format!("AAC encoding at {rate} Hz is not supported"))?;
        if !(1..=2).contains(&channels) {
            return Err(format!("AAC encoding of {channels} channels is not supported"));
        }
        let per_channel = (bitrate.max(8000) / channels) as f32;
        let cutoff = (rate as f32 / 2.0).min(match per_channel as u32 {
            64000.. => 16000.0,
            48000.. => 14000.0,
            32000.. => 11000.0,
            _ => 8000.0,
        });
        let limit = (cutoff / (rate as f32 / 2.0) * FRAME as f32) as u16;
        let max_sfb = bands.iter().take_while(|b| **b < limit).count().clamp(1, bands.len() - 1);
        let frame_bits = (bitrate as u64 * FRAME as u64 / rate as u64) as usize;
        let budget = (frame_bits / channels as usize).clamp(256, MAX_CHANNEL_BITS - 64);
        let window = (0..WINDOW).map(|n| (std::f64::consts::PI * (n as f64 + 0.5) / WINDOW as f64).sin() as f32).collect();
        Ok(Encoder {
            rate,
            channels: channels as usize,
            bands,
            max_sfb,
            budget,
            window,
            mdct: Mdct::new(WINDOW),
            history: vec![vec![0.0; FRAME]; channels as usize],
            pending: vec![Vec::new(); channels as usize],
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> u32 {
        self.channels as u32
    }

    pub fn push(&mut self, interleaved: &[f32]) -> Vec<Vec<u8>> {
        for frame in interleaved.chunks_exact(self.channels) {
            for (c, s) in frame.iter().enumerate() {
                self.pending[c].push(*s);
            }
        }
        let mut out = Vec::new();
        while self.pending[0].len() >= FRAME {
            let block: Vec<Vec<f32>> = self.pending.iter_mut().map(|p| p.drain(..FRAME).collect()).collect();
            out.push(self.encode(&block));
        }
        out
    }

    pub fn finish(&mut self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if !self.pending[0].is_empty() {
            let block: Vec<Vec<f32>> = self
                .pending
                .iter_mut()
                .map(|p| {
                    let mut b = std::mem::take(p);
                    b.resize(FRAME, 0.0);
                    b
                })
                .collect();
            out.push(self.encode(&block));
        }
        let silence = vec![vec![0.0; FRAME]; self.channels];
        out.push(self.encode(&silence));
        out
    }

    fn channel_stream(&mut self, c: usize, block: &[f32], w: &mut BitWriter) {
        let mut buf = Vec::with_capacity(WINDOW);
        buf.extend_from_slice(&self.history[c]);
        buf.extend(block.iter().map(|s| s.clamp(-1.0, 1.0) * 32768.0));
        self.history[c] = buf[FRAME..].to_vec();
        for (s, wv) in buf.iter_mut().zip(&self.window) {
            *s *= wv * 2.0;
        }
        let mut spec = vec![0f32; FRAME];
        self.mdct.forward(&buf, &mut spec);
        let limit = self.bands[self.max_sfb] as usize;
        let peak = spec.iter().take(limit).fold(0f32, |a, x| a.max(x.abs()));
        if peak < 1.0 {
            let q = vec![0i32; FRAME];
            write_ics(w, &q, self.bands, 0, SF_OFFSET as u32);
            return;
        }
        let (mut lo, mut hi) = (0u32, 255u32);
        let mut best: Option<(u32, Vec<i32>)> = None;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            match quantize_all(&spec, mid, limit).filter(|q| ics_bits(q, self.bands, self.max_sfb, mid) <= self.budget) {
                Some(q) => {
                    best = Some((mid, q));
                    if mid == 0 {
                        break;
                    }
                    hi = mid - 1;
                }
                None => lo = mid + 1,
            }
        }
        let (gain, q) = best.unwrap_or_else(|| (255, quantize_all(&spec, 255, limit).unwrap_or_else(|| vec![0; FRAME])));
        write_ics(w, &q, self.bands, self.max_sfb, gain);
    }

    fn encode(&mut self, block: &[Vec<f32>]) -> Vec<u8> {
        let mut w = BitWriter::default();
        if self.channels == 1 {
            w.put(0, 3);
            w.put(0, 4);
            self.channel_stream(0, &block[0], &mut w);
        } else {
            w.put(1, 3);
            w.put(0, 4);
            w.put(0, 1);
            self.channel_stream(0, &block[0], &mut w);
            self.channel_stream(1, &block[1], &mut w);
        }
        w.put(7, 3);
        w.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{CodecParameters, DecoderOptions, CODEC_TYPE_AAC};
    use symphonia::core::formats::Packet;

    fn direct_mdct(x: &[f32]) -> Vec<f32> {
        let n = x.len();
        let m = n / 2;
        (0..m)
            .map(|k| {
                (0..n)
                    .map(|i| x[i] as f64 * (std::f64::consts::PI / m as f64 * (i as f64 + 0.5 + m as f64 / 2.0) * (k as f64 + 0.5)).cos())
                    .sum::<f64>() as f32
            })
            .collect()
    }

    #[test]
    fn fast_mdct_matches_the_definition() {
        for n in [32usize, 256, 2048] {
            let x: Vec<f32> = (0..n).map(|i| ((i * 37 % 101) as f32 - 50.0) / 13.0).collect();
            let mut fast = vec![0f32; n / 2];
            Mdct::new(n).forward(&x, &mut fast);
            let slow = direct_mdct(&x);
            for (a, b) in fast.iter().zip(&slow) {
                assert!((a - b).abs() < 1e-2 * (1.0 + b.abs()), "n={n}: {a} vs {b}");
            }
        }
    }

    #[test]
    fn config_describes_low_complexity_aac() {
        assert_eq!(audio_specific_config(44100, 2), vec![0x12, 0x10]);
        assert_eq!(audio_specific_config(48000, 1), vec![0x11, 0x88]);
    }

    fn roundtrip(rate: u32, channels: u32, freq: f32) -> (Vec<f32>, Vec<f32>) {
        let mut enc = Encoder::new(rate, channels, 128000).unwrap();
        let total = rate as usize / 2;
        let input: Vec<f32> = (0..total)
            .flat_map(|i| {
                let s = 0.5 * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin();
                std::iter::repeat_n(s, channels as usize)
            })
            .collect();
        let mut frames = enc.push(&input);
        frames.extend(enc.finish());
        let mut params = CodecParameters::new();
        params.for_codec(CODEC_TYPE_AAC).with_sample_rate(rate).with_extra_data(audio_specific_config(rate, channels).into_boxed_slice());
        let mut dec = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).unwrap();
        let mut out = Vec::new();
        for (i, f) in frames.iter().enumerate() {
            let pkt = Packet::new_from_slice(0, i as u64 * FRAME as u64, FRAME as u64, f);
            let decoded = dec.decode(&pkt).unwrap();
            let mut sb = SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec());
            sb.copy_interleaved_ref(decoded);
            out.extend_from_slice(sb.samples());
        }
        (input, out)
    }

    #[test]
    fn decodes_back_to_the_input_signal() {
        for (rate, channels) in [(44100, 2), (22050, 1), (48000, 1)] {
            let (input, out) = roundtrip(rate, channels, 440.0);
            let ch = channels as usize;
            let delay = FRAME * ch;
            assert!(out.len() >= input.len() + delay);
            let mut err = 0f64;
            let mut energy = 0f64;
            for i in (FRAME * ch)..(input.len() - FRAME * ch) {
                let d = out[i + delay] as f64 - input[i] as f64;
                err += d * d;
                energy += (input[i] as f64).powi(2);
            }
            let snr = 10.0 * (energy / err.max(1e-12)).log10();
            assert!(snr > 20.0, "{rate} Hz {channels} ch: snr {snr}");
        }
    }

    #[test]
    fn rejects_unsupported_formats() {
        assert!(Encoder::new(96000, 2, 128000).is_err());
        assert!(Encoder::new(44100, 6, 128000).is_err());
        assert!(supported(22050, 1));
        assert!(!supported(7350, 1));
    }
}

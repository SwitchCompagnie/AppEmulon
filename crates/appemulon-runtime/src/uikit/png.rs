use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::io::Read;

pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub has_alpha: bool,
    pub gray: bool,
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let pa = (p - a as i16).abs();
    let pb = (p - b as i16).abs();
    let pc = (p - c as i16).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn unfilter(data: &[u8], width: u32, height: u32, bpp: usize, row_bytes: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; row_bytes * height as usize];
    let mut pos = 0;
    for y in 0..height as usize {
        let ft = *data.get(pos)?;
        pos += 1;
        let src = data.get(pos..pos + row_bytes)?;
        pos += row_bytes;
        let (prev_rows, cur_rows) = out.split_at_mut(y * row_bytes);
        let prev = if y == 0 { None } else { Some(&prev_rows[(y - 1) * row_bytes..]) };
        let cur = &mut cur_rows[..row_bytes];
        for i in 0..row_bytes {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev.map(|p| p[i]).unwrap_or(0);
            let c = if i >= bpp { prev.map(|p| p[i - bpp]).unwrap_or(0) } else { 0 };
            cur[i] = match ft {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => src[i].wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
        }
    }
    let _ = width;
    Some(out)
}

struct Header {
    width: u32,
    height: u32,
    depth: u8,
    color: u8,
    interlace: u8,
}

fn channels(color: u8) -> usize {
    match color {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => 0,
    }
}

fn sample(row: &[u8], i: usize, depth: u8) -> u16 {
    match depth {
        8 => row[i] as u16,
        16 => u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]),
        d => {
            let per_byte = 8 / d as usize;
            let byte = row[i / per_byte];
            let shift = 8 - d as usize * (i % per_byte + 1);
            ((byte >> shift) & ((1u16 << d) - 1) as u8) as u16
        }
    }
}

fn to_rgba(
    h: &Header,
    pixels: &[u8],
    size: (u32, u32),
    plte: &[u8],
    trns: &[u8],
    out: &mut [u8],
    place: &dyn Fn(u32, u32) -> (u32, u32),
) {
    let (w, hh) = size;
    let ch = channels(h.color);
    let bits = ch * h.depth as usize;
    let row_bytes = (w as usize * bits).div_ceil(8);
    let maxv = (1u32 << h.depth) - 1;
    let scale = |v: u16| -> u8 {
        if h.depth == 16 {
            (v >> 8) as u8
        } else {
            ((v as u32 * 255) / maxv) as u8
        }
    };
    let trns_gray = if h.color == 0 && trns.len() >= 2 { Some(u16::from_be_bytes([trns[0], trns[1]])) } else { None };
    let trns_rgb = if h.color == 2 && trns.len() >= 6 {
        Some([
            u16::from_be_bytes([trns[0], trns[1]]),
            u16::from_be_bytes([trns[2], trns[3]]),
            u16::from_be_bytes([trns[4], trns[5]]),
        ])
    } else {
        None
    };
    for y in 0..hh {
        let row = &pixels[y as usize * row_bytes..(y as usize + 1) * row_bytes];
        for x in 0..w {
            let (ox, oy) = place(x, y);
            let o = ((oy * h.width + ox) * 4) as usize;
            let xi = x as usize;
            let px = match h.color {
                0 => {
                    let v = sample(row, xi, h.depth);
                    let g = scale(v);
                    [g, g, g, if trns_gray == Some(v) { 0 } else { 255 }]
                }
                2 => {
                    let r = sample(row, xi * 3, h.depth);
                    let g = sample(row, xi * 3 + 1, h.depth);
                    let b = sample(row, xi * 3 + 2, h.depth);
                    let a = if trns_rgb == Some([r, g, b]) { 0 } else { 255 };
                    [scale(r), scale(g), scale(b), a]
                }
                3 => {
                    let idx = sample(row, xi, h.depth) as usize;
                    let c = plte.get(idx * 3..idx * 3 + 3).unwrap_or(&[0, 0, 0]);
                    [c[0], c[1], c[2], trns.get(idx).copied().unwrap_or(255)]
                }
                4 => {
                    let g = scale(sample(row, xi * 2, h.depth));
                    [g, g, g, scale(sample(row, xi * 2 + 1, h.depth))]
                }
                _ => [
                    scale(sample(row, xi * 4, h.depth)),
                    scale(sample(row, xi * 4 + 1, h.depth)),
                    scale(sample(row, xi * 4 + 2, h.depth)),
                    scale(sample(row, xi * 4 + 3, h.depth)),
                ],
            };
            out[o..o + 4].copy_from_slice(&px);
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("not a PNG file".into());
    }
    let mut pos = 8;
    let mut cgbi = false;
    let mut header = None;
    let mut idat = Vec::new();
    let mut plte = Vec::new();
    let mut trns = Vec::new();
    while pos + 8 <= bytes.len() {
        let len = be32(&bytes[pos..]) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data = bytes.get(pos + 8..pos + 8 + len).ok_or("truncated PNG chunk")?;
        match kind {
            b"CgBI" => cgbi = true,
            b"IHDR" => {
                header = Some(Header {
                    width: be32(data),
                    height: be32(&data[4..]),
                    depth: data[8],
                    color: data[9],
                    interlace: data[12],
                })
            }
            b"PLTE" => plte = data.to_vec(),
            b"tRNS" => trns = data.to_vec(),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }
    let h = header.ok_or("PNG without IHDR")?;
    if channels(h.color) == 0 || !matches!(h.depth, 1 | 2 | 4 | 8 | 16) {
        return Err(format!("unsupported PNG color type {} depth {}", h.color, h.depth));
    }
    let mut raw = Vec::new();
    let ok = if cgbi {
        DeflateDecoder::new(&idat[..]).read_to_end(&mut raw).is_ok()
    } else {
        ZlibDecoder::new(&idat[..]).read_to_end(&mut raw).is_ok()
    };
    if !ok {
        return Err("PNG zlib stream is corrupt".into());
    }
    let ch = channels(h.color);
    let bpp = (ch * h.depth as usize).div_ceil(8).max(1);
    let mut rgba = vec![0u8; (h.width * h.height * 4) as usize];
    if h.interlace == 0 {
        let row_bytes = (h.width as usize * ch * h.depth as usize).div_ceil(8);
        let px = unfilter(&raw, h.width, h.height, bpp, row_bytes).ok_or("PNG filter data is corrupt")?;
        to_rgba(&h, &px, (h.width, h.height), &plte, &trns, &mut rgba, &|x, y| (x, y));
    } else {
        let passes = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];
        let mut off = 0;
        for (sx, sy, dx, dy) in passes {
            if h.width <= sx || h.height <= sy {
                continue;
            }
            let pw = (h.width - sx).div_ceil(dx);
            let ph = (h.height - sy).div_ceil(dy);
            let row_bytes = (pw as usize * ch * h.depth as usize).div_ceil(8);
            let len = (row_bytes + 1) * ph as usize;
            let part = raw.get(off..off + len).ok_or("PNG interlaced data is truncated")?;
            off += len;
            let px = unfilter(part, pw, ph, bpp, row_bytes).ok_or("PNG filter data is corrupt")?;
            to_rgba(&h, &px, (pw, ph), &plte, &trns, &mut rgba, &|x, y| (sx + x * dx, sy + y * dy));
        }
    }
    if cgbi {
        for p in rgba.as_chunks_mut::<4>().0.iter_mut() {
            p.swap(0, 2);
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
    let has_alpha = matches!(h.color, 4 | 6) || !trns.is_empty();
    let gray = matches!(h.color, 0 | 4);
    Ok(Decoded { width: h.width, height: h.height, rgba, has_alpha, gray })
}

pub fn has_content(rgba: &[u8]) -> bool {
    let px = || rgba.as_chunks::<4>().0.iter().step_by(2);
    let count = px().len();
    if count == 0 {
        return false;
    }
    let n = count as f64;
    let mut mean = [0f64; 3];
    for p in px() {
        for (c, m) in mean.iter_mut().enumerate() {
            *m += p[c] as f64;
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    let near = px().filter(|p| (0..3).all(|c| (p[c] as f64 - mean[c]).abs() <= 10.0)).count() as f64;
    near / n < 0.995
}

const DIFF_GRID: usize = 32;
const DIFF_THRESHOLD: f64 = 6.0;

pub fn cell_means(rgba: &[u8], width: u32, height: u32, grid: u32) -> Vec<[f64; 3]> {
    let (w, h, g) = (width as usize, height as usize, grid as usize);
    let mut sums = vec![[0f64; 4]; g * g];
    for y in 0..h {
        let cy = y * g / h.max(1);
        for x in 0..w {
            let cx = x * g / w.max(1);
            let Some(p) = rgba.get((y * w + x) * 4..(y * w + x) * 4 + 3) else {
                continue;
            };
            let s = &mut sums[cy * g + cx];
            s[0] += p[0] as f64;
            s[1] += p[1] as f64;
            s[2] += p[2] as f64;
            s[3] += 1.0;
        }
    }
    sums.iter()
        .map(|s| {
            let n = s[3].max(1.0);
            [s[0] / n, s[1] / n, s[2] / n]
        })
        .collect()
}

pub fn frames_differ(a: &[u8], b: &[u8], width: u32, height: u32) -> bool {
    let grid = (DIFF_GRID as u32).clamp(1, width.min(height).max(1));
    let (ma, mb) = (cell_means(a, width, height, grid), cell_means(b, width, height, grid));
    ma.iter().zip(&mb).any(|(x, y)| (0..3).any(|i| (x[i] - y[i]).abs() > DIFF_THRESHOLD))
}

pub fn encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    use flate2::write::ZlibEncoder;
    use std::io::Write;
    let mut raw = Vec::with_capacity((width * height * 4 + height) as usize);
    for y in 0..height as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * width as usize * 4..(y + 1) * width as usize * 4]);
    }
    let mut z = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(&raw);
    let compressed = z.finish().unwrap_or_default();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let chunk = |out: &mut Vec<u8>, kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &compressed);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for b in data {
        crc ^= *b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::{frames_differ, has_content};

    fn frame(f: impl Fn(usize) -> [u8; 3]) -> Vec<u8> {
        (0..64 * 64).flat_map(|i| {
            let [r, g, b] = f(i);
            [r, g, b, 255]
        }).collect()
    }

    #[test]
    fn a_uniform_frame_has_no_content() {
        assert!(!has_content(&frame(|_| [0, 0, 0])));
        assert!(!has_content(&frame(|_| [128, 40, 200])));
        assert!(!has_content(&frame(|i| [100 + (i % 5) as u8, 100, 100])));
        assert!(!has_content(&[]));
    }

    #[test]
    fn a_frame_with_a_drawn_shape_has_content() {
        assert!(has_content(&frame(|i| if i % 64 < 8 && i / 64 < 8 { [255, 255, 255] } else { [0, 0, 0] })));
    }

    #[test]
    fn frames_differ_only_when_a_region_changes_visibly() {
        let base = frame(|i| [(i % 64) as u8 * 2, 80, 160]);
        assert!(!frames_differ(&base, &base, 64, 64));
        let noise = frame(|i| [(i % 64) as u8 * 2 + (i % 3) as u8, 80, 160]);
        assert!(!frames_differ(&base, &noise, 64, 64));
        let moved = frame(|i| if i / 64 < 4 && i % 64 < 4 { [255, 255, 255] } else { [(i % 64) as u8 * 2, 80, 160] });
        assert!(frames_differ(&base, &moved, 64, 64));
    }
}

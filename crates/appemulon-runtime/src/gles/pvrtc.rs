#[derive(Clone, Copy, Default)]
struct Px {
    r: i32,
    g: i32,
    b: i32,
    a: i32,
}

fn color_a(c: u32) -> Px {
    if c & 0x8000 != 0 {
        Px {
            r: ((c & 0x7c00) >> 10) as i32,
            g: ((c & 0x3e0) >> 5) as i32,
            b: ((c & 0x1e) | ((c & 0x1e) >> 4)) as i32,
            a: 0xf,
        }
    } else {
        Px {
            r: (((c & 0xf00) >> 7) | ((c & 0xf00) >> 11)) as i32,
            g: (((c & 0xf0) >> 3) | ((c & 0xf0) >> 7)) as i32,
            b: (((c & 0xe) << 1) | ((c & 0xe) >> 2)) as i32,
            a: ((c & 0x7000) >> 11) as i32,
        }
    }
}

fn color_b(c: u32) -> Px {
    if c & 0x8000_0000 != 0 {
        Px {
            r: ((c & 0x7c00_0000) >> 26) as i32,
            g: ((c & 0x3e0_0000) >> 21) as i32,
            b: ((c & 0x1f_0000) >> 16) as i32,
            a: 0xf,
        }
    } else {
        Px {
            r: (((c & 0xf00_0000) >> 23) | ((c & 0xf00_0000) >> 27)) as i32,
            g: (((c & 0xf0_0000) >> 19) | ((c & 0xf0_0000) >> 23)) as i32,
            b: (((c & 0xf_0000) >> 15) | ((c & 0xf_0000) >> 19)) as i32,
            a: ((c & 0x7000_0000) >> 27) as i32,
        }
    }
}

fn interpolate(p: Px, q: Px, r: Px, s: Px, ww: i32, wh: i32, out: &mut [Px; 32]) {
    let two = ww == 8;
    for py in 0..wh {
        for px in 0..ww {
            let wp = (ww - px) * (wh - py);
            let wq = px * (wh - py);
            let wr = (ww - px) * py;
            let ws = px * py;
            let c = |f: fn(&Px) -> i32| wp * f(&p) + wq * f(&q) + wr * f(&r) + ws * f(&s);
            let (rr, gg, bb, aa) = (c(|x| x.r), c(|x| x.g), c(|x| x.b), c(|x| x.a));
            out[(py * ww + px) as usize] = if two {
                Px { r: (rr >> 7) + (rr >> 2), g: (gg >> 7) + (gg >> 2), b: (bb >> 7) + (bb >> 2), a: (aa >> 5) + (aa >> 1) }
            } else {
                Px { r: (rr >> 6) + (rr >> 1), g: (gg >> 6) + (gg >> 1), b: (bb >> 6) + (bb >> 1), a: (aa >> 4) + aa }
            };
        }
    }
}

const REP: [i32; 4] = [0, 3, 5, 8];

struct Modulation {
    values: [[i32; 16]; 8],
    modes: [[u32; 16]; 8],
}

impl Modulation {
    fn unpack(&mut self, mbits: u32, cdata: u32, ox: usize, oy: usize, two: bool) {
        let mut mode = cdata & 1;
        let mut bits = mbits;
        if two {
            if mode != 0 {
                if bits & 1 != 0 {
                    mode = if bits & (1 << 20) != 0 { 3 } else { 2 };
                    if bits & (1 << 21) != 0 {
                        bits |= 1 << 20;
                    } else {
                        bits &= !(1 << 20);
                    }
                }
                if bits & 2 != 0 {
                    bits |= 1;
                } else {
                    bits &= !1;
                }
                for y in 0..4 {
                    for x in 0..8 {
                        self.modes[oy + y][ox + x] = mode;
                        if (x ^ y) & 1 == 0 {
                            self.values[oy + y][ox + x] = (bits & 3) as i32;
                            bits >>= 2;
                        }
                    }
                }
            } else {
                for y in 0..4 {
                    for x in 0..8 {
                        self.modes[oy + y][ox + x] = 0;
                        self.values[oy + y][ox + x] = if bits & 1 != 0 { 3 } else { 0 };
                        bits >>= 1;
                    }
                }
            }
        } else {
            for y in 0..4 {
                for x in 0..4 {
                    let b = bits & 3;
                    self.values[oy + y][ox + x] = if mode != 0 { [0, 4, 14, 8][b as usize] } else { REP[b as usize] };
                    bits >>= 2;
                }
            }
        }
    }

    fn value(&self, x: usize, y: usize, two: bool) -> i32 {
        if !two {
            return self.values[y][x];
        }
        let v = |x: usize, y: usize| REP[self.values[y][x] as usize];
        let mode = self.modes[y][x];
        if mode == 0 || (x ^ y) & 1 == 0 {
            return v(x, y);
        }
        match mode {
            1 => (v(x, y - 1) + v(x, y + 1) + v(x - 1, y) + v(x + 1, y) + 2) / 4,
            2 => (v(x - 1, y) + v(x + 1, y) + 1) / 2,
            _ => (v(x, y - 1) + v(x, y + 1) + 1) / 2,
        }
    }
}

fn twiddle(num_x: u32, num_y: u32, x: u32, y: u32) -> u32 {
    let (min_dim, mut max_value) = if num_y < num_x { (num_y, x) } else { (num_x, y) };
    let mut out = 0u32;
    let mut src = 1u32;
    let mut dst = 1u32;
    let mut shift = 0;
    while src < min_dim {
        if y & src != 0 {
            out |= dst;
        }
        if x & src != 0 {
            out |= dst << 1;
        }
        src <<= 1;
        dst <<= 2;
        shift += 1;
    }
    max_value >>= shift;
    out | (max_value << (2 * shift))
}

pub fn decode(data: &[u8], width: u32, height: u32, two_bpp: bool) -> Option<Vec<u8>> {
    let (ww, wh) = if two_bpp { (8u32, 4u32) } else { (4u32, 4u32) };
    let w = width.max(ww * 2);
    let h = height.max(wh * 2);
    let nx = w / ww;
    let ny = h / wh;
    if data.len() < (nx * ny * 8) as usize {
        return None;
    }
    let word = |i: u32| -> (u32, u32) {
        let o = (i * 8) as usize;
        (
            u32::from_le_bytes(data[o..o + 4].try_into().unwrap()),
            u32::from_le_bytes(data[o + 4..o + 8].try_into().unwrap()),
        )
    };
    let mut out = vec![0u8; (w * h * 4) as usize];
    let mut md = Modulation { values: [[0; 16]; 8], modes: [[0; 16]; 8] };
    for by in 0..ny {
        for bx in 0..nx {
            let xs = [bx, (bx + 1) % nx];
            let ys = [by, (by + 1) % ny];
            let idx = [
                twiddle(nx, ny, xs[0], ys[0]),
                twiddle(nx, ny, xs[1], ys[0]),
                twiddle(nx, ny, xs[0], ys[1]),
                twiddle(nx, ny, xs[1], ys[1]),
            ];
            let words: Vec<(u32, u32)> = idx.iter().map(|i| word(*i)).collect();
            for (k, (mbits, cdata)) in words.iter().enumerate() {
                md.unpack(*mbits, *cdata, (k % 2) * ww as usize, (k / 2) * wh as usize, two_bpp);
            }
            let mut ca = [Px::default(); 32];
            let mut cb = [Px::default(); 32];
            let (iw, ih) = (ww as i32, wh as i32);
            interpolate(color_a(words[0].1), color_a(words[1].1), color_a(words[2].1), color_a(words[3].1), iw, ih, &mut ca);
            interpolate(color_b(words[0].1), color_b(words[1].1), color_b(words[2].1), color_b(words[3].1), iw, ih, &mut cb);
            for py in 0..wh as usize {
                for px in 0..ww as usize {
                    let mut mv = md.value(px + ww as usize / 2, py + wh as usize / 2, two_bpp);
                    let pt = mv > 10;
                    if pt {
                        mv -= 10;
                    }
                    let a = ca[py * ww as usize + px];
                    let b = cb[py * ww as usize + px];
                    let mix = |x: i32, y: i32| ((x * (8 - mv) + y * mv) / 8).clamp(0, 255) as u8;
                    let ox = (bx * ww + px as u32 + ww / 2) % w;
                    let oy = (by * wh + py as u32 + wh / 2) % h;
                    let o = ((oy * w + ox) * 4) as usize;
                    out[o] = mix(a.r, b.r);
                    out[o + 1] = mix(a.g, b.g);
                    out[o + 2] = mix(a.b, b.b);
                    out[o + 3] = if pt { 0 } else { mix(a.a, b.a) };
                }
            }
        }
    }
    if w == width && h == height {
        return Some(out);
    }
    let mut cropped = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let s = (y * w * 4) as usize;
        cropped.extend_from_slice(&out[s..s + (width * 4) as usize]);
    }
    Some(cropped)
}

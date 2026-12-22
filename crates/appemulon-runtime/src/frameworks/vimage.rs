use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const NO_ERROR: i32 = 0;
const ROI_LARGER_THAN_INPUT: i32 = -21766;
const INVALID_KERNEL_SIZE: i32 = -21767;
const INVALID_EDGE_STYLE: i32 = -21768;
const NULL_POINTER: i32 = -21772;
const BUFFER_SIZE_MISMATCH: i32 = -21774;
const GET_TEMP_BUFFER_SIZE: u32 = 128;
const COPY_IN_PLACE: u32 = 2;
const BACKGROUND_FILL: u32 = 4;
const EDGE_EXTEND: u32 = 8;
const TRUNCATE_KERNEL: u32 = 64;

struct Buffer {
    data: GuestPtr,
    height: u32,
    width: u32,
    row_bytes: u32,
}

fn buffer(m: &Machine, p: GuestPtr) -> Option<Buffer> {
    if p == 0 {
        return None;
    }
    let b = Buffer { data: m.mem().read_u32(p), height: m.mem().read_u32(p + 4), width: m.mem().read_u32(p + 8), row_bytes: m.mem().read_u32(p + 12) };
    (b.data != 0).then_some(b)
}

fn read_pixels(m: &Machine, b: &Buffer, bpp: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((b.width * b.height * bpp) as usize);
    for y in 0..b.height {
        out.extend_from_slice(m.mem().bytes(b.data + y * b.row_bytes, b.width * bpp));
    }
    out
}

fn write_rows(m: &mut Machine, b: &Buffer, bpp: u32, px: &[u8]) {
    let row = (b.width * bpp) as usize;
    for y in 0..b.height as usize {
        m.mem_mut().write_bytes(b.data + y as u32 * b.row_bytes, &px[y * row..(y + 1) * row]);
    }
}

fn convert_argb8888_to_rgb565(m: &mut Machine) {
    let (src, dest, _flags): (GuestPtr, GuestPtr, u32) = m.args();
    let (Some(s), Some(d)) = (buffer(m, src), buffer(m, dest)) else {
        m.ret_i32(NULL_POINTER);
        return;
    };
    if s.width != d.width || s.height != d.height {
        m.ret_i32(BUFFER_SIZE_MISMATCH);
        return;
    }
    let px = read_pixels(m, &s, 4);
    let scale = |v: u8, bits: u32| ((v as u32 * ((1 << bits) - 1) + 127) / 255) as u16;
    let mut out = Vec::with_capacity(px.len() / 2);
    for p in px.as_chunks::<4>().0.iter() {
        let v = (scale(p[1], 5) << 11) | (scale(p[2], 6) << 5) | scale(p[3], 5);
        out.extend_from_slice(&v.to_le_bytes());
    }
    write_rows(m, &d, 2, &out);
    m.ret_i32(NO_ERROR);
}

fn box_convolve_argb8888(m: &mut Machine) {
    let (src, dest, _temp, off_x, off_y, kh, kw, bg, flags): (GuestPtr, GuestPtr, GuestPtr, u32, u32, u32, u32, GuestPtr, u32) = m.args();
    if flags & GET_TEMP_BUFFER_SIZE != 0 {
        m.ret_i32(0);
        return;
    }
    if kh % 2 == 0 || kw % 2 == 0 {
        m.ret_i32(INVALID_KERNEL_SIZE);
        return;
    }
    let (Some(s), Some(d)) = (buffer(m, src), buffer(m, dest)) else {
        m.ret_i32(NULL_POINTER);
        return;
    };
    if off_x + d.width > s.width || off_y + d.height > s.height {
        m.ret_i32(ROI_LARGER_THAN_INPUT);
        return;
    }
    let edge = flags & (COPY_IN_PLACE | BACKGROUND_FILL | EDGE_EXTEND | TRUNCATE_KERNEL);
    if edge.count_ones() != 1 {
        m.ret_i32(INVALID_EDGE_STYLE);
        return;
    }
    let background = if bg != 0 { m.mem().bytes(bg, 4).to_vec() } else { vec![0; 4] };
    let px = read_pixels(m, &s, 4);
    let (sw, sh) = (s.width as i64, s.height as i64);
    let (rx, ry) = ((kw / 2) as i64, (kh / 2) as i64);
    let mut out = vec![0u8; (d.width * d.height * 4) as usize];
    for y in 0..d.height as i64 {
        for x in 0..d.width as i64 {
            let (cx, cy) = (x + off_x as i64, y + off_y as i64);
            let o = ((y * d.width as i64 + x) * 4) as usize;
            let inside = cx - rx >= 0 && cy - ry >= 0 && cx + rx < sw && cy + ry < sh;
            if !inside && edge == COPY_IN_PLACE {
                out[o..o + 4].copy_from_slice(&px[((cy * sw + cx) * 4) as usize..((cy * sw + cx) * 4 + 4) as usize]);
                continue;
            }
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for ky in -ry..=ry {
                for kx in -rx..=rx {
                    let (mut sx, mut sy) = (cx + kx, cy + ky);
                    let outside = sx < 0 || sy < 0 || sx >= sw || sy >= sh;
                    if outside {
                        match edge {
                            BACKGROUND_FILL => {
                                for c in 0..4 {
                                    sum[c] += background[c] as u32;
                                }
                                n += 1;
                                continue;
                            }
                            TRUNCATE_KERNEL => continue,
                            _ => {
                                sx = sx.clamp(0, sw - 1);
                                sy = sy.clamp(0, sh - 1);
                            }
                        }
                    }
                    let i = ((sy * sw + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += px[i + c] as u32;
                    }
                    n += 1;
                }
            }
            for c in 0..4 {
                out[o + c] = ((sum[c] + n / 2) / n.max(1)) as u8;
            }
        }
    }
    write_rows(m, &d, 4, &out);
    m.ret_i32(NO_ERROR);
}

fn matrix_multiply_argb8888(m: &mut Machine) {
    let (src, dest, matrix, divisor, pre, post, _flags): (GuestPtr, GuestPtr, GuestPtr, i32, GuestPtr, GuestPtr, u32) = m.args();
    let (Some(s), Some(d)) = (buffer(m, src), buffer(m, dest)) else {
        m.ret_i32(NULL_POINTER);
        return;
    };
    if matrix == 0 || divisor == 0 {
        m.ret_i32(NULL_POINTER);
        return;
    }
    if s.width != d.width || s.height != d.height {
        m.ret_i32(BUFFER_SIZE_MISMATCH);
        return;
    }
    let mat: Vec<i32> = (0..16).map(|i| m.mem().read_u16(matrix + i * 2) as i16 as i32).collect();
    let pre_bias: Vec<i32> = (0..4).map(|i| if pre == 0 { 0 } else { m.mem().read_u16(pre + i * 2) as i16 as i32 }).collect();
    let post_bias: Vec<i32> = (0..4).map(|i| if post == 0 { 0 } else { m.mem().read_i32(post + i * 4) }).collect();
    let mut px = read_pixels(m, &s, 4);
    for p in px.as_chunks_mut::<4>().0.iter_mut() {
        let input: Vec<i32> = (0..4).map(|r| p[r] as i32 + pre_bias[r]).collect();
        for c in 0..4 {
            let sum: i32 = (0..4).map(|r| input[r] * mat[r * 4 + c]).sum::<i32>() + post_bias[c];
            p[c] = (sum / divisor).clamp(0, 255) as u8;
        }
    }
    write_rows(m, &d, 4, &px);
    m.ret_i32(NO_ERROR);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_vImageConvert_ARGB8888toRGB565", convert_argb8888_to_rgb565),
    ("_vImageBoxConvolve_ARGB8888", box_convolve_argb8888),
    ("_vImageMatrixMultiply_ARGB8888", matrix_multiply_argb8888),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn image(b: &mut Bench, w: u32, h: u32, px: &[u8]) -> u32 {
        let data = b.alloc(w * h * 4);
        b.write(data, px);
        let buf = b.alloc(16);
        for (i, v) in [data, h, w, w * 4].iter().enumerate() {
            b.write(buf + i as u32 * 4, &v.to_le_bytes());
        }
        buf
    }

    #[test]
    fn box_blur_matrix_and_rgb565() {
        let mut b = Bench::new();
        let src = image(&mut b, 3, 1, &[255, 0, 0, 0, 255, 90, 0, 0, 255, 0, 0, 0]);
        let dst = image(&mut b, 3, 1, &[0; 12]);
        assert_eq!(b.call_u32("_vImageBoxConvolve_ARGB8888", &[src, dst, 0, 0, 0, 1, 3, 0, 8]), 0);
        let data = b.read_u32(dst);
        assert_eq!(b.read(data, 12), vec![255, 30, 0, 0, 255, 30, 0, 0, 255, 30, 0, 0]);
        let mat = b.alloc(32);
        for (i, v) in [256i16, 0, 0, 0, 0, 0, 256, 0, 0, 256, 0, 0, 0, 0, 0, 256].iter().enumerate() {
            b.write(mat + i as u32 * 2, &v.to_le_bytes());
        }
        assert_eq!(b.call_u32("_vImageMatrixMultiply_ARGB8888", &[src, dst, mat, 256, 0, 0, 0]), 0);
        assert_eq!(b.read(data + 4, 4), vec![255, 0, 90, 0]);
        let out = b.alloc(16);
        let px = b.alloc(6);
        for (i, v) in [px, 1, 3, 6].iter().enumerate() {
            b.write(out + i as u32 * 4, &v.to_le_bytes());
        }
        let white = image(&mut b, 3, 1, &[255; 12]);
        assert_eq!(b.call_u32("_vImageConvert_ARGB8888toRGB565", &[white, out, 0]), 0);
        assert_eq!(b.read(px, 2), vec![0xff, 0xff]);
    }
}

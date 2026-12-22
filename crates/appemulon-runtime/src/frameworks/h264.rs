pub const NAL_SPS: u8 = 7;
pub const NAL_PPS: u8 = 8;
pub const NAL_SPS_EXT: u8 = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sps {
    pub profile: u8,
    pub constraints: u8,
    pub level: u8,
    pub chroma_format: u32,
    pub bit_depth_luma: u32,
    pub bit_depth_chroma: u32,
    pub width: u32,
    pub height: u32,
    pub frame_mbs_only: bool,
}

pub fn nal_type(nal: &[u8]) -> Option<u8> {
    nal.first().map(|b| b & 0x1f)
}

pub fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.pos / 8)?;
        let v = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        Some(v as u32)
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }

    fn flag(&mut self) -> Option<bool> {
        self.bit().map(|b| b == 1)
    }

    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + self.bits(zeros)? as u64) as u32)
    }

    fn se(&mut self) -> Option<i32> {
        let k = self.ue()?;
        Some(if k % 2 == 1 { k.div_ceil(2) as i32 } else { -((k / 2) as i32) })
    }
}

fn skip_scaling_list(r: &mut Bits, size: u32) -> Option<()> {
    let mut last = 8i32;
    let mut next = 8i32;
    for _ in 0..size {
        if next != 0 {
            next = (last + r.se()?).rem_euclid(256);
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

const HIGH_PROFILES: [u8; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

pub fn parse_sps(nal: &[u8]) -> Option<Sps> {
    if nal_type(nal)? != NAL_SPS {
        return None;
    }
    let raw = unescape(nal);
    let mut r = Bits { data: &raw, pos: 8 };
    let profile = r.bits(8)? as u8;
    let constraints = r.bits(8)? as u8;
    let level = r.bits(8)? as u8;
    if r.ue()? > 31 {
        return None;
    }
    let mut chroma_format = 1;
    let mut separate_planes = false;
    let mut bit_depth_luma = 8;
    let mut bit_depth_chroma = 8;
    if HIGH_PROFILES.contains(&profile) {
        chroma_format = r.ue()?;
        if chroma_format > 3 {
            return None;
        }
        if chroma_format == 3 {
            separate_planes = r.flag()?;
        }
        bit_depth_luma = r.ue()? + 8;
        bit_depth_chroma = r.ue()? + 8;
        if bit_depth_luma > 14 || bit_depth_chroma > 14 {
            return None;
        }
        r.flag()?;
        if r.flag()? {
            let lists = if chroma_format != 3 { 8 } else { 12 };
            for i in 0..lists {
                if r.flag()? {
                    skip_scaling_list(&mut r, if i < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    if r.ue()? > 12 {
        return None;
    }
    match r.ue()? {
        0 => {
            if r.ue()? > 12 {
                return None;
            }
        }
        1 => {
            r.flag()?;
            r.se()?;
            r.se()?;
            let cycle = r.ue()?;
            if cycle > 255 {
                return None;
            }
            for _ in 0..cycle {
                r.se()?;
            }
        }
        2 => {}
        _ => return None,
    }
    r.ue()?;
    r.flag()?;
    let width_mbs = r.ue()? as u64 + 1;
    let height_units = r.ue()? as u64 + 1;
    let frame_mbs_only = r.flag()?;
    if !frame_mbs_only {
        r.flag()?;
    }
    r.flag()?;
    let (mut crop_l, mut crop_r, mut crop_t, mut crop_b) = (0u64, 0u64, 0u64, 0u64);
    if r.flag()? {
        crop_l = r.ue()? as u64;
        crop_r = r.ue()? as u64;
        crop_t = r.ue()? as u64;
        crop_b = r.ue()? as u64;
    }
    let field_factor = if frame_mbs_only { 1 } else { 2 };
    let chroma_array_type = if separate_planes { 0 } else { chroma_format };
    let (sub_w, sub_h) = match chroma_array_type {
        1 => (2, 2),
        2 => (2, 1),
        _ => (1, 1),
    };
    let (unit_x, unit_y) = if chroma_array_type == 0 { (1, field_factor) } else { (sub_w, sub_h * field_factor) };
    let full_w = width_mbs * 16;
    let full_h = height_units * 16 * field_factor;
    let crop_w = (crop_l + crop_r) * unit_x;
    let crop_h = (crop_t + crop_b) * unit_y;
    if crop_w >= full_w || crop_h >= full_h || full_w > u32::MAX as u64 || full_h > u32::MAX as u64 {
        return None;
    }
    Some(Sps {
        profile,
        constraints,
        level,
        chroma_format,
        bit_depth_luma,
        bit_depth_chroma,
        width: (full_w - crop_w) as u32,
        height: (full_h - crop_h) as u32,
        frame_mbs_only,
    })
}

pub fn avc_config(sps: &[&[u8]], pps: &[&[u8]], ext: &[&[u8]], nal_length: u32) -> Option<Vec<u8>> {
    let first = sps.first()?;
    let info = parse_sps(first)?;
    if sps.len() > 31 || pps.len() > 255 || !(1..=4).contains(&nal_length) || nal_length == 3 {
        return None;
    }
    let mut c = vec![1, info.profile, info.constraints, info.level, 0xfc | (nal_length - 1) as u8, 0xe0 | sps.len() as u8];
    for s in sps {
        c.extend_from_slice(&u16::try_from(s.len()).ok()?.to_be_bytes());
        c.extend_from_slice(s);
    }
    c.push(pps.len() as u8);
    for p in pps {
        c.extend_from_slice(&u16::try_from(p.len()).ok()?.to_be_bytes());
        c.extend_from_slice(p);
    }
    if [100, 110, 122, 144].contains(&info.profile) {
        c.push(0xfc | info.chroma_format as u8);
        c.push(0xf8 | (info.bit_depth_luma - 8) as u8);
        c.push(0xf8 | (info.bit_depth_chroma - 8) as u8);
        c.push(u8::try_from(ext.len()).ok()?);
        for e in ext {
            c.extend_from_slice(&u16::try_from(e.len()).ok()?.to_be_bytes());
            c.extend_from_slice(e);
        }
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASELINE_640X480: [u8; 9] = [0x67, 0x42, 0xc0, 0x1e, 0xda, 0x02, 0x80, 0xf6, 0x40];

    #[derive(Default)]
    struct Writer {
        bits: Vec<u8>,
    }

    impl Writer {
        fn put(&mut self, v: u32, n: u32) {
            for i in (0..n).rev() {
                self.bits.push(((v >> i) & 1) as u8);
            }
        }

        fn ue(&mut self, v: u32) {
            let code = v as u64 + 1;
            let len = 64 - code.leading_zeros();
            self.put(0, len - 1);
            self.put(code as u32, len);
        }

        fn se(&mut self, v: i32) {
            self.ue(if v > 0 { (2 * v - 1) as u32 } else { (-2 * v) as u32 });
        }

        fn nal(mut self, header: u8) -> Vec<u8> {
            self.bits.push(1);
            while !self.bits.len().is_multiple_of(8) {
                self.bits.push(0);
            }
            let raw: Vec<u8> = self.bits.chunks(8).map(|c| c.iter().fold(0, |a, b| (a << 1) | b)).collect();
            let mut out = vec![header];
            let mut zeros = 0;
            for b in raw {
                if zeros >= 2 && b <= 3 {
                    out.push(3);
                    zeros = 0;
                }
                zeros = if b == 0 { zeros + 1 } else { 0 };
                out.push(b);
            }
            out
        }
    }

    fn high_profile_1080p() -> Vec<u8> {
        let mut w = Writer::default();
        w.put(100, 8);
        w.put(0, 8);
        w.put(40, 8);
        w.ue(0);
        w.ue(1);
        w.ue(0);
        w.ue(0);
        w.put(0, 1);
        w.put(1, 1);
        w.put(1, 1);
        w.se(-8);
        w.put(0, 7);
        w.ue(0);
        w.ue(0);
        w.ue(2);
        w.ue(4);
        w.put(0, 1);
        w.ue(119);
        w.ue(67);
        w.put(1, 1);
        w.put(1, 1);
        w.put(1, 1);
        w.ue(0);
        w.ue(0);
        w.ue(0);
        w.ue(4);
        w.put(0, 1);
        w.nal(0x67)
    }

    #[test]
    fn baseline_sps_dimensions() {
        let s = parse_sps(&BASELINE_640X480).unwrap();
        assert_eq!((s.profile, s.level), (66, 30));
        assert_eq!((s.width, s.height), (640, 480));
        assert!(s.frame_mbs_only);
    }

    #[test]
    fn high_profile_sps_with_scaling_list_and_cropping() {
        let s = parse_sps(&high_profile_1080p()).unwrap();
        assert_eq!((s.profile, s.level), (100, 40));
        assert_eq!((s.chroma_format, s.bit_depth_luma), (1, 8));
        assert_eq!((s.width, s.height), (1920, 1080));
        assert!(parse_sps(&[0x68, 0xce]).is_none());
        assert!(parse_sps(&[0x67, 0x42]).is_none());
    }

    #[test]
    fn emulation_prevention_bytes_are_removed() {
        assert_eq!(unescape(&[0, 0, 3, 1, 0, 0, 3, 0, 3]), vec![0, 0, 1, 0, 0, 0, 3]);
    }

    #[test]
    fn exp_golomb_codes() {
        let data = [0b1010_0110, 0b0111_0000];
        let mut r = Bits { data: &data, pos: 0 };
        assert_eq!(r.ue(), Some(0));
        assert_eq!(r.ue(), Some(1));
        assert_eq!(r.ue(), Some(2));
        assert_eq!(r.se(), Some(-3));
    }

    #[test]
    fn avc_config_record() {
        let pps = [0x68u8, 0xce, 0x3c, 0x80];
        let c = avc_config(&[&BASELINE_640X480], &[&pps], &[], 4).unwrap();
        assert_eq!(&c[..8], &[1, 0x42, 0xc0, 0x1e, 0xff, 0xe1, 0, 9]);
        assert_eq!(&c[17..20], &[1, 0, 4]);
        assert_eq!(c.len(), 24);
        assert!(avc_config(&[&BASELINE_640X480], &[&pps], &[], 3).is_none());
        let sps = high_profile_1080p();
        let high = avc_config(&[&sps], &[&pps], &[], 2).unwrap();
        assert_eq!(high[4], 0xfd);
        assert_eq!(&high[high.len() - 4..], &[0xfd, 0xf8, 0xf8, 0]);
    }
}

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const MOVIE_TIMESCALE: u32 = 600;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    H264 { width: u32, height: u32, avcc: Vec<u8> },
    Jpeg { width: u32, height: u32 },
    Aac { channels: u32, rate: u32, esds: Vec<u8> },
    Pcm { channels: u32, rate: u32, bits: u32, big_endian: bool },
}

impl Kind {
    fn is_video(&self) -> bool {
        matches!(self, Kind::H264 { .. } | Kind::Jpeg { .. })
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    offset: u64,
    size: u32,
    duration: u32,
    cts: i32,
    sync: bool,
}

pub struct Track {
    kind: Kind,
    timescale: u32,
    samples: Vec<Sample>,
    matrix: [f64; 6],
    size: Option<(f64, f64)>,
}

pub struct Muxer {
    file: File,
    path: PathBuf,
    quicktime: bool,
    tracks: Vec<Track>,
    mdat_start: u64,
    pos: u64,
    movie_timescale: u32,
}

fn put_box(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
}

fn full_box(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(body.len() + 4);
    b.push(version);
    b.extend_from_slice(&flags.to_be_bytes()[1..]);
    b.extend_from_slice(body);
    let mut out = Vec::new();
    put_box(&mut out, kind, &b);
    out
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_box(&mut out, kind, body);
    out
}

fn matrix_bytes(m: &[f64; 6]) -> Vec<u8> {
    let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let mut b = Vec::with_capacity(36);
    b.extend_from_slice(&fixed(m[0]));
    b.extend_from_slice(&fixed(m[1]));
    b.extend_from_slice(&0i32.to_be_bytes());
    b.extend_from_slice(&fixed(m[2]));
    b.extend_from_slice(&fixed(m[3]));
    b.extend_from_slice(&0i32.to_be_bytes());
    b.extend_from_slice(&fixed(m[4]));
    b.extend_from_slice(&fixed(m[5]));
    b.extend_from_slice(&0x4000_0000i32.to_be_bytes());
    b
}

fn visual_entry(kind: &[u8; 4], width: u32, height: u32, extra: &[u8]) -> Vec<u8> {
    let mut b = vec![0u8; 6];
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&[0u8; 16]);
    b.extend_from_slice(&(width as u16).to_be_bytes());
    b.extend_from_slice(&(height as u16).to_be_bytes());
    b.extend_from_slice(&0x0048_0000u32.to_be_bytes());
    b.extend_from_slice(&0x0048_0000u32.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&[0u8; 32]);
    b.extend_from_slice(&0x0018u16.to_be_bytes());
    b.extend_from_slice(&0xffffu16.to_be_bytes());
    b.extend_from_slice(extra);
    boxed(kind, &b)
}

fn sound_entry(kind: &[u8; 4], channels: u32, bits: u32, rate: u32, extra: &[u8]) -> Vec<u8> {
    let mut b = vec![0u8; 6];
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&[0u8; 8]);
    b.extend_from_slice(&(channels as u16).to_be_bytes());
    b.extend_from_slice(&(bits as u16).to_be_bytes());
    b.extend_from_slice(&[0u8; 4]);
    b.extend_from_slice(&((rate.min(65535)) << 16).to_be_bytes());
    b.extend_from_slice(extra);
    boxed(kind, &b)
}

pub fn avcc_from_annexb(nals: &[&[u8]]) -> Option<Vec<u8>> {
    let sps = nals.iter().find(|n| n.first().is_some_and(|b| b & 0x1f == 7))?;
    let pps = nals.iter().find(|n| n.first().is_some_and(|b| b & 0x1f == 8))?;
    if sps.len() < 4 {
        return None;
    }
    let mut c = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    c.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    c.extend_from_slice(sps);
    c.push(1);
    c.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    c.extend_from_slice(pps);
    Some(c)
}

pub fn split_annexb(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let mut e = starts.get(k + 1).map(|n| n - 3).unwrap_or(data.len());
        while e > s && data[e - 1] == 0 {
            e -= 1;
        }
        if e > s {
            out.push(&data[s..e]);
        }
    }
    out
}

impl Muxer {
    pub fn create(path: &Path, quicktime: bool) -> std::io::Result<Muxer> {
        if quicktime {
            Muxer::with_brand(path, true, b"qt  ", 0x0000_0200, b"qt  ")
        } else {
            Muxer::with_brand(path, false, b"mp42", 1, b"isommp42")
        }
    }

    pub fn create_m4a(path: &Path) -> std::io::Result<Muxer> {
        Muxer::with_brand(path, false, b"M4A ", 0, b"M4A mp42isom")
    }

    fn with_brand(path: &Path, quicktime: bool, major: &[u8; 4], minor: u32, compatible: &[u8]) -> std::io::Result<Muxer> {
        let mut file = File::create(path)?;
        let mut b = major.to_vec();
        b.extend_from_slice(&minor.to_be_bytes());
        b.extend_from_slice(compatible);
        let ftyp = boxed(b"ftyp", &b);
        file.write_all(&ftyp)?;
        let mdat_start = ftyp.len() as u64;
        let mut header = 1u32.to_be_bytes().to_vec();
        header.extend_from_slice(b"mdat");
        header.extend_from_slice(&16u64.to_be_bytes());
        file.write_all(&header)?;
        Ok(Muxer { file, path: path.to_path_buf(), quicktime, tracks: Vec::new(), mdat_start, pos: mdat_start + 16, movie_timescale: MOVIE_TIMESCALE })
    }

    pub fn set_movie_timescale(&mut self, timescale: u32) {
        self.movie_timescale = timescale.max(1);
    }

    pub fn add_track(&mut self, kind: Kind, timescale: u32) -> usize {
        self.tracks.push(Track { kind, timescale: timescale.max(1), samples: Vec::new(), matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], size: None });
        self.tracks.len() - 1
    }

    pub fn set_matrix(&mut self, track: usize, m: [f64; 6]) {
        if let Some(t) = self.tracks.get_mut(track) {
            t.matrix = m;
        }
    }

    pub fn set_natural_size(&mut self, track: usize, w: f64, h: f64) {
        if let Some(t) = self.tracks.get_mut(track) {
            t.size = (w > 0.0 && h > 0.0).then_some((w, h));
        }
    }

    pub fn set_kind(&mut self, track: usize, kind: Kind) {
        if let Some(t) = self.tracks.get_mut(track) {
            t.kind = kind;
        }
    }

    pub fn kind(&self, track: usize) -> Option<&Kind> {
        self.tracks.get(track).map(|t| &t.kind)
    }

    pub fn write_sample(&mut self, track: usize, data: &[u8], duration: u32, cts: i32, sync: bool) -> std::io::Result<()> {
        self.file.write_all(data)?;
        let offset = self.pos;
        self.pos += data.len() as u64;
        if let Some(t) = self.tracks.get_mut(track) {
            t.samples.push(Sample { offset, size: data.len() as u32, duration, cts, sync });
        }
        Ok(())
    }

    pub fn write_frames(&mut self, track: usize, data: &[u8], frame_size: u32) -> std::io::Result<()> {
        self.file.write_all(data)?;
        let mut offset = self.pos;
        self.pos += data.len() as u64;
        let n = data.len() as u32 / frame_size.max(1);
        if let Some(t) = self.tracks.get_mut(track) {
            for _ in 0..n {
                t.samples.push(Sample { offset, size: frame_size, duration: 1, cts: 0, sync: true });
                offset += frame_size as u64;
            }
        }
        Ok(())
    }

    pub fn set_last_duration(&mut self, track: usize, duration: u32) {
        if let Some(s) = self.tracks.get_mut(track).and_then(|t| t.samples.last_mut()) {
            s.duration = duration;
        }
    }

    pub fn last_duration(&self, track: usize) -> Option<u32> {
        self.tracks.get(track).and_then(|t| t.samples.last()).map(|s| s.duration)
    }

    pub fn sample_count(&self, track: usize) -> usize {
        self.tracks.get(track).map(|t| t.samples.len()).unwrap_or(0)
    }

    fn track_duration(t: &Track) -> u64 {
        t.samples.iter().map(|s| s.duration as u64).sum()
    }

    fn stbl(&self, t: &Track, shift: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let entry = match &t.kind {
            Kind::H264 { width, height, avcc } => visual_entry(b"avc1", *width, *height, &boxed(b"avcC", avcc)),
            Kind::Jpeg { width, height } => visual_entry(b"jpeg", *width, *height, &[]),
            Kind::Aac { channels, rate, esds } => sound_entry(b"mp4a", *channels, 16, *rate, &full_box(b"esds", 0, 0, esds)),
            Kind::Pcm { channels, rate, bits, big_endian } => {
                let kind = if *bits == 8 { b"raw " } else if *big_endian { b"twos" } else { b"sowt" };
                sound_entry(kind, *channels, *bits, *rate, &[])
            }
        };
        let mut stsd = 1u32.to_be_bytes().to_vec();
        stsd.extend_from_slice(&entry);
        out.extend_from_slice(&full_box(b"stsd", 0, 0, &stsd));
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for s in &t.samples {
            match runs.last_mut() {
                Some((n, d)) if *d == s.duration => *n += 1,
                _ => runs.push((1, s.duration)),
            }
        }
        let mut stts = (runs.len() as u32).to_be_bytes().to_vec();
        for (n, d) in &runs {
            stts.extend_from_slice(&n.to_be_bytes());
            stts.extend_from_slice(&d.to_be_bytes());
        }
        out.extend_from_slice(&full_box(b"stts", 0, 0, &stts));
        if t.samples.iter().any(|s| s.cts != 0) {
            let mut runs: Vec<(u32, i32)> = Vec::new();
            for s in &t.samples {
                match runs.last_mut() {
                    Some((n, c)) if *c == s.cts => *n += 1,
                    _ => runs.push((1, s.cts)),
                }
            }
            let mut ctts = (runs.len() as u32).to_be_bytes().to_vec();
            for (n, c) in &runs {
                ctts.extend_from_slice(&n.to_be_bytes());
                ctts.extend_from_slice(&c.to_be_bytes());
            }
            out.extend_from_slice(&full_box(b"ctts", 1, 0, &ctts));
        }
        if t.kind.is_video() && t.samples.iter().any(|s| !s.sync) {
            let sync: Vec<u32> = t.samples.iter().enumerate().filter(|(_, s)| s.sync).map(|(i, _)| i as u32 + 1).collect();
            let mut stss = (sync.len() as u32).to_be_bytes().to_vec();
            for n in sync {
                stss.extend_from_slice(&n.to_be_bytes());
            }
            out.extend_from_slice(&full_box(b"stss", 0, 0, &stss));
        }
        let mut chunks: Vec<(u64, u32)> = Vec::new();
        let mut end = u64::MAX;
        for s in &t.samples {
            match chunks.last_mut() {
                Some((_, n)) if s.offset == end => *n += 1,
                _ => chunks.push((s.offset, 1)),
            }
            end = s.offset + s.size as u64;
        }
        let mut stsc_runs: Vec<(u32, u32)> = Vec::new();
        for (i, (_, n)) in chunks.iter().enumerate() {
            if stsc_runs.last().map(|r| r.1) != Some(*n) {
                stsc_runs.push((i as u32 + 1, *n));
            }
        }
        let mut stsc = (stsc_runs.len() as u32).to_be_bytes().to_vec();
        for (first, n) in &stsc_runs {
            stsc.extend_from_slice(&first.to_be_bytes());
            stsc.extend_from_slice(&n.to_be_bytes());
            stsc.extend_from_slice(&1u32.to_be_bytes());
        }
        out.extend_from_slice(&full_box(b"stsc", 0, 0, &stsc));
        let fixed = t.samples.first().map(|s| s.size).filter(|f| t.samples.iter().all(|s| s.size == *f)).unwrap_or(0);
        let mut stsz = fixed.to_be_bytes().to_vec();
        stsz.extend_from_slice(&(t.samples.len() as u32).to_be_bytes());
        if fixed == 0 {
            for s in &t.samples {
                stsz.extend_from_slice(&s.size.to_be_bytes());
            }
        }
        out.extend_from_slice(&full_box(b"stsz", 0, 0, &stsz));
        let large = chunks.iter().any(|(o, _)| o + shift > u32::MAX as u64);
        let mut co = (chunks.len() as u32).to_be_bytes().to_vec();
        for (o, _) in &chunks {
            if large {
                co.extend_from_slice(&(o + shift).to_be_bytes());
            } else {
                co.extend_from_slice(&((o + shift) as u32).to_be_bytes());
            }
        }
        out.extend_from_slice(&full_box(if large { b"co64" } else { b"stco" }, 0, 0, &co));
        boxed(b"stbl", &out)
    }

    fn moov(&self, shift: u64) -> Vec<u8> {
        let movie_duration = |t: &Track| Self::track_duration(t) * self.movie_timescale as u64 / t.timescale as u64;
        let duration = self.tracks.iter().map(movie_duration).max().unwrap_or(0);
        let mut body = Vec::new();
        let mut mvhd = Vec::new();
        mvhd.extend_from_slice(&[0u8; 8]);
        mvhd.extend_from_slice(&self.movie_timescale.to_be_bytes());
        mvhd.extend_from_slice(&(duration as u32).to_be_bytes());
        mvhd.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        mvhd.extend_from_slice(&0x0100u16.to_be_bytes());
        mvhd.extend_from_slice(&[0u8; 10]);
        mvhd.extend_from_slice(&matrix_bytes(&[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        mvhd.extend_from_slice(&[0u8; 24]);
        mvhd.extend_from_slice(&(self.tracks.len() as u32 + 1).to_be_bytes());
        body.extend_from_slice(&full_box(b"mvhd", 0, 0, &mvhd));
        for (i, t) in self.tracks.iter().enumerate() {
            let mut trak = Vec::new();
            let mut tkhd = Vec::new();
            tkhd.extend_from_slice(&[0u8; 8]);
            tkhd.extend_from_slice(&(i as u32 + 1).to_be_bytes());
            tkhd.extend_from_slice(&[0u8; 4]);
            tkhd.extend_from_slice(&(movie_duration(t) as u32).to_be_bytes());
            tkhd.extend_from_slice(&[0u8; 8]);
            tkhd.extend_from_slice(&0u16.to_be_bytes());
            tkhd.extend_from_slice(&0u16.to_be_bytes());
            tkhd.extend_from_slice(&(if t.kind.is_video() { 0u16 } else { 0x0100 }).to_be_bytes());
            tkhd.extend_from_slice(&[0u8; 2]);
            tkhd.extend_from_slice(&matrix_bytes(&t.matrix));
            let (w, h) = match (&t.kind, t.size) {
                (Kind::H264 { .. } | Kind::Jpeg { .. }, Some(size)) => size,
                (Kind::H264 { width, height, .. } | Kind::Jpeg { width, height }, None) => (*width as f64, *height as f64),
                _ => (0.0, 0.0),
            };
            tkhd.extend_from_slice(&((w * 65536.0).round() as u32).to_be_bytes());
            tkhd.extend_from_slice(&((h * 65536.0).round() as u32).to_be_bytes());
            trak.extend_from_slice(&full_box(b"tkhd", 0, 3, &tkhd));
            let mut mdia = Vec::new();
            let mut mdhd = Vec::new();
            mdhd.extend_from_slice(&[0u8; 8]);
            mdhd.extend_from_slice(&t.timescale.to_be_bytes());
            mdhd.extend_from_slice(&(Self::track_duration(t) as u32).to_be_bytes());
            mdhd.extend_from_slice(&0x55c4u16.to_be_bytes());
            mdhd.extend_from_slice(&0u16.to_be_bytes());
            mdia.extend_from_slice(&full_box(b"mdhd", 0, 0, &mdhd));
            let (handler, name): (&[u8; 4], &[u8]) = if t.kind.is_video() { (b"vide", b"Core Media Video\0") } else { (b"soun", b"Core Media Audio\0") };
            let mut hdlr = if self.quicktime { b"mhlr".to_vec() } else { vec![0u8; 4] };
            hdlr.extend_from_slice(handler);
            hdlr.extend_from_slice(&[0u8; 12]);
            hdlr.extend_from_slice(name);
            mdia.extend_from_slice(&full_box(b"hdlr", 0, 0, &hdlr));
            let mut minf = Vec::new();
            if t.kind.is_video() {
                minf.extend_from_slice(&full_box(b"vmhd", 0, 1, &[0u8; 8]));
            } else {
                minf.extend_from_slice(&full_box(b"smhd", 0, 0, &[0u8; 4]));
            }
            let mut dref = 1u32.to_be_bytes().to_vec();
            dref.extend_from_slice(&full_box(b"url ", 0, 1, &[]));
            minf.extend_from_slice(&boxed(b"dinf", &full_box(b"dref", 0, 0, &dref)));
            minf.extend_from_slice(&self.stbl(t, shift));
            mdia.extend_from_slice(&boxed(b"minf", &minf));
            trak.extend_from_slice(&boxed(b"mdia", &mdia));
            body.extend_from_slice(&boxed(b"trak", &trak));
        }
        boxed(b"moov", &body)
    }

    pub fn finish(mut self, fast_start: bool) -> std::io::Result<()> {
        let mdat_size = self.pos - self.mdat_start;
        self.file.seek(SeekFrom::Start(self.mdat_start + 8))?;
        self.file.write_all(&mdat_size.to_be_bytes())?;
        if !fast_start {
            self.file.seek(SeekFrom::Start(self.pos))?;
            let moov = self.moov(0);
            self.file.write_all(&moov)?;
            return self.file.flush();
        }
        let shift = self.moov(0).len() as u64;
        let moov = self.moov(shift);
        let shift = moov.len() as u64;
        let moov = self.moov(shift);
        drop(self.file);
        let mut original = Vec::new();
        File::open(&self.path)?.read_to_end(&mut original)?;
        let split = self.mdat_start as usize;
        let mut out = File::create(&self.path)?;
        out.write_all(&original[..split])?;
        out.write_all(&moov)?;
        out.write_all(&original[split..])?;
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("appemulon-mux-{}-{name}", std::process::id()))
    }

    #[test]
    fn written_movie_parses_back() {
        for fast in [false, true] {
            let path = temp(if fast { "fast.mp4" } else { "plain.mp4" });
            let mut mux = Muxer::create(&path, false).unwrap();
            let avcc = vec![1, 66, 0, 30, 0xff, 0xe1, 0, 4, 0x67, 66, 0, 30, 1, 0, 2, 0x68, 0xce];
            let v = mux.add_track(Kind::H264 { width: 64, height: 48, avcc: avcc.clone() }, 600);
            let a = mux.add_track(Kind::Pcm { channels: 2, rate: 44100, bits: 16, big_endian: false }, 44100);
            if fast {
                mux.set_natural_size(v, 32.0, 24.0);
            }
            mux.write_sample(v, &[0, 0, 0, 2, 0x65, 0x88], 20, 0, true).unwrap();
            mux.write_frames(a, &[0u8; 400], 4).unwrap();
            mux.write_sample(v, &[0, 0, 0, 2, 0x41, 0x9a], 20, 0, false).unwrap();
            mux.finish(fast).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            let tracks = crate::frameworks::movie::parse(&bytes).unwrap();
            assert_eq!(tracks.len(), 2);
            let t = &tracks[0];
            assert_eq!(&t.format, b"avc1");
            assert_eq!((t.width, t.height, t.timescale), (64, 48, 600));
            let k = bytes.windows(4).position(|w| w == b"tkhd").unwrap();
            let size = u32::from_be_bytes(bytes[k - 4..k].try_into().unwrap()) as usize;
            let end = k - 4 + size;
            let dims = [u32::from_be_bytes(bytes[end - 8..end - 4].try_into().unwrap()), u32::from_be_bytes(bytes[end - 4..end].try_into().unwrap())];
            assert_eq!(dims, if fast { [32 << 16, 24 << 16] } else { [64 << 16, 48 << 16] });
            assert_eq!(t.config, avcc);
            assert_eq!(t.samples.len(), 2);
            assert!(t.samples[0].sync && !t.samples[1].sync);
            assert_eq!(t.samples[1].dts, 20);
            let s = t.samples[1];
            assert_eq!(&bytes[s.offset as usize..s.offset as usize + s.size as usize], &[0, 0, 0, 2, 0x41, 0x9a]);
            let p = &tracks[1];
            assert_eq!(&p.format, b"sowt");
            assert_eq!((p.channels, p.rate, p.samples.len()), (2, 44100, 100));
        }
    }

    #[test]
    fn annexb_split_and_avcc() {
        let data = [0, 0, 0, 1, 0x67, 66, 0, 30, 9, 0, 0, 1, 0x68, 0xce, 0, 0, 0, 1, 0x65, 1, 2];
        let nals = split_annexb(&data);
        assert_eq!(nals, vec![&[0x67, 66, 0, 30, 9][..], &[0x68, 0xce][..], &[0x65, 1, 2][..]]);
        let c = avcc_from_annexb(&nals).unwrap();
        assert_eq!(c, vec![1, 66, 0, 30, 0xff, 0xe1, 0, 5, 0x67, 66, 0, 30, 9, 1, 0, 2, 0x68, 0xce]);
    }
}

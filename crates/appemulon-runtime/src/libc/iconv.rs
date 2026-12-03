use super::set_errno;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

const E2BIG: i32 = 7;

const EBADF: i32 = 9;

const EINVAL: i32 = 22;

const EILSEQ: i32 = 92;

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Enc {
    Utf8,
    Utf16 { big: bool, bom: bool },
    Utf32 { big: bool, bom: bool },
    Ucs2 { big: bool },
    Latin1,
    Ascii,
    Cp1252,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Conv {
    from: Enc,
    to: Enc,
    ignore: bool,
    translit: bool,
    wrote_bom: bool,
    read_bom: Option<bool>,
}

fn parse_enc(name: &str) -> Option<(Enc, bool, bool)> {
    let upper = name.to_ascii_uppercase();
    let (base, flags) = match upper.split_once("//") {
        Some((b, f)) => (b.to_string(), f.to_string()),
        None => (upper.clone(), String::new()),
    };
    let ignore = flags.contains("IGNORE");
    let translit = flags.contains("TRANSLIT");
    let enc = match base.as_str() {
        "UTF-8" | "UTF8" => Enc::Utf8,
        "UTF-16" | "UTF16" => Enc::Utf16 { big: true, bom: true },
        "UTF-16BE" | "UTF16BE" => Enc::Utf16 { big: true, bom: false },
        "UTF-16LE" | "UTF16LE" => Enc::Utf16 { big: false, bom: false },
        "UTF-32" | "UTF32" | "UCS-4" | "UCS4" => Enc::Utf32 { big: true, bom: true },
        "UTF-32BE" | "UTF32BE" | "UCS-4BE" => Enc::Utf32 { big: true, bom: false },
        "UTF-32LE" | "UTF32LE" | "UCS-4LE" | "WCHAR_T" | "UCS-4-INTERNAL" => Enc::Utf32 { big: false, bom: false },
        "UCS-2" | "UCS2" | "UCS-2BE" => Enc::Ucs2 { big: true },
        "UCS-2LE" | "UCS-2-INTERNAL" => Enc::Ucs2 { big: false },
        "ISO-8859-1" | "ISO8859-1" | "ISO_8859-1" | "LATIN1" | "L1" | "CP819" => Enc::Latin1,
        "ASCII" | "US-ASCII" | "ANSI_X3.4-1968" | "646" => Enc::Ascii,
        "CP1252" | "WINDOWS-1252" | "MS-ANSI" => Enc::Cp1252,
        _ => return None,
    };
    Some((enc, ignore, translit))
}

const CP1252_HIGH: [u32; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
    0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

enum Decoded {
    Char(u32, usize),
    Incomplete,
    Invalid,
    Bom(bool, usize),
}

fn decode(c: &Conv, b: &[u8]) -> Decoded {
    let rd16 = |i: usize, big: bool| if big { u16::from_be_bytes([b[i], b[i + 1]]) } else { u16::from_le_bytes([b[i], b[i + 1]]) } as u32;
    match c.from {
        Enc::Utf8 => {
            let n = match b[0] {
                0x00..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return Decoded::Invalid,
            };
            if b.len() < n {
                return Decoded::Incomplete;
            }
            match std::str::from_utf8(&b[..n]) {
                Ok(s) => Decoded::Char(s.chars().next().map(|ch| ch as u32).unwrap_or(0), n),
                Err(_) => Decoded::Invalid,
            }
        }
        Enc::Utf16 { big, bom } => {
            if b.len() < 2 {
                return Decoded::Incomplete;
            }
            let big = c.read_bom.unwrap_or(big);
            if bom && c.read_bom.is_none() {
                match (b[0], b[1]) {
                    (0xfe, 0xff) => return Decoded::Bom(true, 2),
                    (0xff, 0xfe) => return Decoded::Bom(false, 2),
                    _ => {}
                }
            }
            let u = rd16(0, big);
            if (0xd800..0xdc00).contains(&u) {
                if b.len() < 4 {
                    return Decoded::Incomplete;
                }
                let l = rd16(2, big);
                if !(0xdc00..0xe000).contains(&l) {
                    return Decoded::Invalid;
                }
                return Decoded::Char(0x10000 + ((u - 0xd800) << 10) + (l - 0xdc00), 4);
            }
            if (0xdc00..0xe000).contains(&u) {
                return Decoded::Invalid;
            }
            Decoded::Char(u, 2)
        }
        Enc::Utf32 { big, bom } => {
            if b.len() < 4 {
                return Decoded::Incomplete;
            }
            let big = c.read_bom.unwrap_or(big);
            let v = if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) };
            if bom && c.read_bom.is_none() {
                if v == 0xfeff {
                    return Decoded::Bom(big, 4);
                }
                if v == 0xfffe0000 {
                    return Decoded::Bom(!big, 4);
                }
            }
            if char::from_u32(v).is_none() {
                return Decoded::Invalid;
            }
            Decoded::Char(v, 4)
        }
        Enc::Ucs2 { big } => {
            if b.len() < 2 {
                return Decoded::Incomplete;
            }
            let u = rd16(0, big);
            if (0xd800..0xe000).contains(&u) {
                return Decoded::Invalid;
            }
            Decoded::Char(u, 2)
        }
        Enc::Latin1 => Decoded::Char(b[0] as u32, 1),
        Enc::Ascii => {
            if b[0] < 0x80 {
                Decoded::Char(b[0] as u32, 1)
            } else {
                Decoded::Invalid
            }
        }
        Enc::Cp1252 => match b[0] {
            0x80..=0x9f => match CP1252_HIGH[(b[0] - 0x80) as usize] {
                0 => Decoded::Invalid,
                v => Decoded::Char(v, 1),
            },
            x => Decoded::Char(x as u32, 1),
        },
    }
}

fn encode(enc: Enc, ch: u32, bom_needed: bool) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match enc {
        Enc::Utf8 => out.extend_from_slice(char::from_u32(ch)?.to_string().as_bytes()),
        Enc::Utf16 { big, .. } => {
            if bom_needed {
                out.extend_from_slice(&[0xfe, 0xff]);
            }
            let mut buf = [0u16; 2];
            for u in char::from_u32(ch)?.encode_utf16(&mut buf) {
                out.extend_from_slice(&if big { u.to_be_bytes() } else { u.to_le_bytes() });
            }
        }
        Enc::Utf32 { big, .. } => {
            if bom_needed {
                out.extend_from_slice(&0xfeffu32.to_be_bytes());
            }
            out.extend_from_slice(&if big { ch.to_be_bytes() } else { ch.to_le_bytes() });
        }
        Enc::Ucs2 { big } => {
            if ch > 0xffff {
                return None;
            }
            out.extend_from_slice(&if big { (ch as u16).to_be_bytes() } else { (ch as u16).to_le_bytes() });
        }
        Enc::Latin1 => out.push(u8::try_from(ch).ok()?),
        Enc::Ascii => out.push(u8::try_from(ch).ok().filter(|b| *b < 0x80)?),
        Enc::Cp1252 => {
            if ch < 0x80 || (0xa0..0x100).contains(&ch) {
                out.push(ch as u8);
            } else {
                let i = CP1252_HIGH.iter().position(|v| *v == ch && ch != 0)?;
                out.push(0x80 + i as u8);
            }
        }
    }
    Some(out)
}

fn iconv_open(m: &mut Machine) {
    let (to, from): (GuestPtr, GuestPtr) = m.args();
    let to_name = m.mem().cstr(to);
    let from_name = m.mem().cstr(from);
    let (Some((t, ignore, translit)), Some((f, _, _))) = (parse_enc(&to_name), parse_enc(&from_name)) else {
        set_errno(m, EINVAL);
        m.ret_u32(u32::MAX);
        return;
    };
    let h = m.heap.alloc(4);
    m.fw.libc.posix2.convs.insert(h, Conv { from: f, to: t, ignore, translit, wrote_bom: false, read_bom: None });
    m.ret_u32(h);
}

fn iconv_close(m: &mut Machine) {
    let (cd,): (GuestPtr,) = m.args();
    if m.fw.libc.posix2.convs.remove(&cd).is_some() {
        m.heap.free(cd);
        m.ret_i32(0);
    } else {
        set_errno(m, EBADF);
        m.ret_i32(-1);
    }
}

fn iconv(m: &mut Machine) {
    let (cd, inbuf, inleft, outbuf, outleft): (GuestPtr, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if !m.fw.libc.posix2.convs.contains_key(&cd) {
        set_errno(m, EBADF);
        m.ret_u32(u32::MAX);
        return;
    }
    if inbuf == 0 || m.mem().read_u32(inbuf) == 0 {
        let conv = m.fw.libc.posix2.convs.get_mut(&cd).expect("conv");
        conv.wrote_bom = false;
        conv.read_bom = None;
        m.ret_u32(0);
        return;
    }
    let mut inp = m.mem().read_u32(inbuf);
    let mut ileft = m.mem().read_u32(inleft);
    let mut outp = if outbuf == 0 { 0 } else { m.mem().read_u32(outbuf) };
    let mut oleft = if outleft == 0 { 0 } else { m.mem().read_u32(outleft) };
    let mut irreversible = 0u32;
    let mut error = 0;
    while ileft > 0 {
        let avail = m.mem().bytes(inp, ileft.min(8)).to_vec();
        let conv = m.fw.libc.posix2.convs.get_mut(&cd).expect("conv");
        let (ch, used) = match decode(conv, &avail) {
            Decoded::Bom(big, n) => {
                conv.read_bom = Some(big);
                inp += n as u32;
                ileft -= n as u32;
                continue;
            }
            Decoded::Char(ch, n) => (ch, n),
            Decoded::Incomplete => {
                error = EINVAL;
                break;
            }
            Decoded::Invalid => {
                if conv.ignore {
                    inp += 1;
                    ileft -= 1;
                    irreversible += 1;
                    continue;
                }
                error = EILSEQ;
                break;
            }
        };
        let bom_needed = matches!(conv.to, Enc::Utf16 { bom: true, .. } | Enc::Utf32 { bom: true, .. }) && !conv.wrote_bom;
        let bytes = match encode(conv.to, ch, bom_needed) {
            Some(b) => b,
            None if conv.translit => {
                irreversible += 1;
                encode(conv.to, '?' as u32, bom_needed).unwrap_or_default()
            }
            None if conv.ignore => {
                irreversible += 1;
                inp += used as u32;
                ileft -= used as u32;
                continue;
            }
            None => {
                error = EILSEQ;
                break;
            }
        };
        if bytes.len() as u32 > oleft {
            error = E2BIG;
            break;
        }
        if bom_needed {
            m.fw.libc.posix2.convs.get_mut(&cd).expect("conv").wrote_bom = true;
        }
        m.mem_mut().write_bytes(outp, &bytes);
        outp += bytes.len() as u32;
        oleft -= bytes.len() as u32;
        inp += used as u32;
        ileft -= used as u32;
    }
    m.mem_mut().write_u32(inbuf, inp);
    m.mem_mut().write_u32(inleft, ileft);
    if outbuf != 0 {
        m.mem_mut().write_u32(outbuf, outp);
    }
    if outleft != 0 {
        m.mem_mut().write_u32(outleft, oleft);
    }
    if error != 0 {
        set_errno(m, error);
        m.ret_u32(u32::MAX);
    } else {
        m.ret_u32(irreversible);
    }
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_iconv_open", iconv_open),
    ("_iconv", iconv),
    ("_iconv_close", iconv_close),
];

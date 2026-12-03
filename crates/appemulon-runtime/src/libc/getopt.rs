use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    cells: GuestPtr,
    place: u32,
    first_nonopt: i32,
    last_nonopt: i32,
}

const OPTARG: u32 = 0;
const OPTIND: u32 = 4;
const OPTERR: u32 = 8;
const OPTOPT: u32 = 12;
const OPTRESET: u32 = 16;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Posix,
    InOrder,
    Permute,
}

struct LongOpt {
    name: Vec<u8>,
    has_arg: u32,
    flag: GuestPtr,
    val: i32,
}

struct Call {
    argc: i32,
    argv: GuestPtr,
    spec: Vec<u8>,
    long: Option<(Vec<LongOpt>, GuestPtr)>,
}

fn cells(m: &mut Machine) -> GuestPtr {
    if m.fw.libc.getopt.cells == 0 {
        let c = m.alloc_static(20);
        let mem = m.mem_mut();
        mem.fill(c, 0, 20);
        mem.write_u32(c + OPTIND, 1);
        mem.write_u32(c + OPTERR, 1);
        m.fw.libc.getopt.cells = c;
        m.fw.libc.getopt.first_nonopt = 1;
        m.fw.libc.getopt.last_nonopt = 1;
    }
    m.fw.libc.getopt.cells
}

pub fn optarg_cell(m: &mut Machine) -> GuestPtr {
    cells(m) + OPTARG
}

pub fn optind_cell(m: &mut Machine) -> GuestPtr {
    cells(m) + OPTIND
}

pub fn opterr_cell(m: &mut Machine) -> GuestPtr {
    cells(m) + OPTERR
}

pub fn optopt_cell(m: &mut Machine) -> GuestPtr {
    cells(m) + OPTOPT
}

pub fn optreset_cell(m: &mut Machine) -> GuestPtr {
    cells(m) + OPTRESET
}

fn read_longopts(m: &Machine, mut p: GuestPtr) -> Vec<LongOpt> {
    let mut out = Vec::new();
    while p != 0 {
        let name = m.mem().read_u32(p);
        if name == 0 {
            break;
        }
        out.push(LongOpt {
            name: m.mem().cstr_bytes(name).to_vec(),
            has_arg: m.mem().read_u32(p + 4),
            flag: m.mem().read_u32(p + 8),
            val: m.mem().read_i32(p + 12),
        });
        p += 16;
    }
    out
}

fn arg(m: &Machine, argv: GuestPtr, i: i32) -> GuestPtr {
    m.mem().read_u32(argv + i as u32 * 4)
}

fn is_nonopt(m: &Machine, p: GuestPtr) -> bool {
    let b = m.mem().cstr_bytes(p);
    b.len() < 2 || b[0] != b'-'
}

fn exchange(m: &mut Machine, argv: GuestPtr, optind: i32) {
    let (first, last) = (m.fw.libc.getopt.first_nonopt, m.fw.libc.getopt.last_nonopt);
    let mut v: Vec<GuestPtr> = (first..optind).map(|i| arg(m, argv, i)).collect();
    v.rotate_left((last - first) as usize);
    for (k, p) in v.into_iter().enumerate() {
        m.mem_mut().write_u32(argv + (first as u32 + k as u32) * 4, p);
    }
    m.fw.libc.getopt.first_nonopt += optind - last;
    m.fw.libc.getopt.last_nonopt = optind;
}

fn settle_nonopts(m: &mut Machine, argv: GuestPtr, optind: i32) {
    let (first, last) = (m.fw.libc.getopt.first_nonopt, m.fw.libc.getopt.last_nonopt);
    if first != last && last != optind {
        exchange(m, argv, optind);
    } else if last != optind {
        m.fw.libc.getopt.first_nonopt = optind;
    }
}

fn complain(m: &mut Machine, argv: GuestPtr, text: String) {
    let name = m.mem().cstr(arg(m, argv, 0));
    let prog = name.rsplit('/').next().unwrap_or("").to_string();
    super::write_stderr(format!("{prog}: {text}\n").as_bytes());
}

fn next(m: &mut Machine, call: &Call) -> i32 {
    let c = cells(m);
    let (mode, spec) = match call.spec.first() {
        Some(b'+') => (Mode::Posix, &call.spec[1..]),
        Some(b'-') => (Mode::InOrder, &call.spec[1..]),
        _ if call.long.is_none() => (Mode::Posix, &call.spec[..]),
        _ => (Mode::Permute, &call.spec[..]),
    };
    let colon = spec.first() == Some(&b':');
    let report = m.mem().read_i32(c + OPTERR) != 0 && !colon;
    let missing = if colon { b':' as i32 } else { b'?' as i32 };
    let mut optind = m.mem().read_i32(c + OPTIND);
    if optind <= 0 || m.mem().read_i32(c + OPTRESET) != 0 {
        optind = optind.max(1);
        m.mem_mut().write_u32(c + OPTRESET, 0);
        let st = &mut m.fw.libc.getopt;
        st.place = 0;
        st.first_nonopt = optind;
        st.last_nonopt = optind;
    }
    m.mem_mut().write_u32(c + OPTARG, 0);
    let r = scan(m, call, mode, spec, report, missing, &mut optind);
    m.mem_mut().write_u32(c + OPTIND, optind as u32);
    r
}

fn scan(m: &mut Machine, call: &Call, mode: Mode, spec: &[u8], report: bool, missing: i32, optind: &mut i32) -> i32 {
    let c = cells(m);
    let (argc, argv) = (call.argc, call.argv);
    if m.fw.libc.getopt.place == 0 {
        if mode == Mode::Permute {
            let st = &mut m.fw.libc.getopt;
            st.last_nonopt = st.last_nonopt.min(*optind);
            st.first_nonopt = st.first_nonopt.min(*optind);
            settle_nonopts(m, argv, *optind);
            while *optind < argc && is_nonopt(m, arg(m, argv, *optind)) {
                *optind += 1;
            }
            m.fw.libc.getopt.last_nonopt = *optind;
        }
        if *optind < argc && m.mem().cstr_bytes(arg(m, argv, *optind)) == b"--" {
            *optind += 1;
            if mode != Mode::Permute {
                return -1;
            }
            settle_nonopts(m, argv, *optind);
            m.fw.libc.getopt.last_nonopt = argc;
            *optind = argc;
        }
        if *optind >= argc {
            let st = &m.fw.libc.getopt;
            if mode == Mode::Permute && st.first_nonopt != st.last_nonopt {
                *optind = st.first_nonopt;
            }
            return -1;
        }
        let cur = arg(m, argv, *optind);
        if is_nonopt(m, cur) {
            if mode == Mode::InOrder {
                m.mem_mut().write_u32(c + OPTARG, cur);
                *optind += 1;
                return 1;
            }
            return -1;
        }
        if let Some((long, index)) = &call.long {
            if m.mem().cstr_bytes(cur).starts_with(b"--") {
                return long_option(m, call, long, *index, report, missing, optind);
            }
        }
        m.fw.libc.getopt.place = 1;
    }
    let cur = arg(m, argv, *optind);
    let bytes = m.mem().cstr_bytes(cur).to_vec();
    let place = m.fw.libc.getopt.place;
    let ch = bytes[place as usize];
    let at_end = place as usize + 1 >= bytes.len();
    m.fw.libc.getopt.place = if at_end { 0 } else { place + 1 };
    let pos = if ch == b':' || ch == b'-' { None } else { spec.iter().position(|b| *b == ch) };
    let Some(pos) = pos else {
        m.mem_mut().write_u32(c + OPTOPT, ch as u32);
        if at_end {
            *optind += 1;
        }
        if report {
            complain(m, argv, format!("illegal option -- {}", ch as char));
        }
        return b'?' as i32;
    };
    let needs = spec.get(pos + 1) == Some(&b':');
    let optional = needs && spec.get(pos + 2) == Some(&b':');
    if !needs {
        if at_end {
            *optind += 1;
        }
        return ch as i32;
    }
    m.fw.libc.getopt.place = 0;
    *optind += 1;
    if !at_end {
        m.mem_mut().write_u32(c + OPTARG, cur + place + 1);
        return ch as i32;
    }
    if optional {
        return ch as i32;
    }
    if *optind < argc {
        let a = arg(m, argv, *optind);
        m.mem_mut().write_u32(c + OPTARG, a);
        *optind += 1;
        return ch as i32;
    }
    m.mem_mut().write_u32(c + OPTOPT, ch as u32);
    if report {
        complain(m, argv, format!("option requires an argument -- {}", ch as char));
    }
    missing
}

fn long_option(m: &mut Machine, call: &Call, long: &[LongOpt], index: GuestPtr, report: bool, missing: i32, optind: &mut i32) -> i32 {
    let c = cells(m);
    let cur = arg(m, call.argv, *optind);
    let body = m.mem().cstr_bytes(cur)[2..].to_vec();
    let (name, value) = match body.iter().position(|b| *b == b'=') {
        Some(e) => (&body[..e], Some(cur + 2 + e as u32 + 1)),
        None => (&body[..], None),
    };
    *optind += 1;
    let shown = String::from_utf8_lossy(name).into_owned();
    let exact = long.iter().position(|o| o.name == name);
    let prefixed: Vec<usize> = (0..long.len()).filter(|i| long[*i].name.starts_with(name)).collect();
    let found = exact.or(if prefixed.len() == 1 { Some(prefixed[0]) } else { None });
    let Some(i) = found else {
        m.mem_mut().write_u32(c + OPTOPT, 0);
        if report {
            let what = if prefixed.len() > 1 { "ambiguous" } else { "unrecognized" };
            complain(m, call.argv, format!("{what} option `--{shown}'"));
        }
        return b'?' as i32;
    };
    let o = &long[i];
    let optopt = if o.flag == 0 { o.val as u32 } else { 0 };
    match (o.has_arg, value) {
        (0, Some(_)) => {
            m.mem_mut().write_u32(c + OPTOPT, optopt);
            if report {
                complain(m, call.argv, format!("option doesn't take an argument -- {shown}"));
            }
            return b'?' as i32;
        }
        (_, Some(v)) => m.mem_mut().write_u32(c + OPTARG, v),
        (1, None) if *optind < call.argc => {
            let a = arg(m, call.argv, *optind);
            m.mem_mut().write_u32(c + OPTARG, a);
            *optind += 1;
        }
        (1, None) => {
            m.mem_mut().write_u32(c + OPTOPT, optopt);
            if report {
                complain(m, call.argv, format!("option requires an argument -- {shown}"));
            }
            return missing;
        }
        _ => {}
    }
    if index != 0 {
        m.mem_mut().write_u32(index, i as u32);
    }
    if o.flag != 0 {
        let (flag, val) = (o.flag, o.val);
        m.mem_mut().write_u32(flag, val as u32);
        return 0;
    }
    o.val
}

fn getopt(m: &mut Machine) {
    let (argc, argv, optstring): (i32, GuestPtr, GuestPtr) = m.args();
    let spec = m.mem().cstr_bytes(optstring).to_vec();
    let r = next(m, &Call { argc, argv, spec, long: None });
    m.ret_i32(r);
}

fn getopt_long(m: &mut Machine) {
    let (argc, argv, optstring, longopts, index): (i32, GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let spec = m.mem().cstr_bytes(optstring).to_vec();
    let long = read_longopts(m, longopts);
    let r = next(m, &Call { argc, argv, spec, long: Some((long, index)) });
    m.ret_i32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_getopt", getopt),
    ("_getopt_long", getopt_long),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;
    use appemulon_cpu::GuestPtr;

    fn argv(b: &mut Bench, args: &[&str]) -> GuestPtr {
        let ptrs: Vec<u32> = args.iter().map(|a| b.cstr(a)).collect();
        let bytes: Vec<u8> = ptrs.iter().chain(std::iter::once(&0)).flat_map(|p| p.to_le_bytes()).collect();
        b.bytes(&bytes)
    }

    #[test]
    fn getopt_long_parses_short_long_and_permutes_operands() {
        let mut b = Bench::new();
        let flag = b.bytes(&[0; 4]);
        let verbose = b.cstr("verbose");
        let output = b.cstr("output");
        let level = b.cstr("level");
        let mut table = Vec::new();
        for row in [[verbose, 0, flag, 7], [output, 1, 0, b'o' as u32], [level, 2, 0, b'l' as u32], [0, 0, 0, 0]] {
            for w in row {
                table.extend_from_slice(&w.to_le_bytes());
            }
        }
        let opts = b.bytes(&table);
        let spec = b.cstr("ab:o:");
        let av = argv(&mut b, &["/bin/tool", "file1", "-ab", "x", "--verbose", "--output=out.txt", "file2", "--lev", "--", "-z"]);
        let index = b.bytes(&[0; 4]);
        let optarg = super::optarg_cell(&mut b.m);
        let optind = super::optind_cell(&mut b.m);
        let mut seen = Vec::new();
        loop {
            let r = b.call_u32("_getopt_long", &[10, av, spec, opts, index]) as i32;
            if r == -1 {
                break;
            }
            let a = b.read_u32(optarg);
            seen.push((r, if a == 0 { String::new() } else { b.read_cstr(a) }));
        }
        assert_eq!(
            seen,
            vec![
                (b'a' as i32, String::new()),
                (b'b' as i32, "x".to_string()),
                (0, String::new()),
                (b'o' as i32, "out.txt".to_string()),
                (b'l' as i32, String::new()),
            ]
        );
        assert_eq!(b.read_u32(flag), 7);
        assert_eq!(b.read_u32(index), 2);
        let first = b.read_u32(optind);
        let rest: Vec<String> = (first..10)
            .map(|i| {
                let p = b.read_u32(av + i * 4);
                b.read_cstr(p)
            })
            .collect();
        assert_eq!(rest, vec!["file1", "file2", "-z"]);
    }

    #[test]
    fn getopt_reports_missing_argument_and_stops_at_operand() {
        let mut b = Bench::new();
        let spec = b.cstr(":n:v");
        let av = argv(&mut b, &["tool", "-v", "-n"]);
        let optopt = super::optopt_cell(&mut b.m);
        assert_eq!(b.call_u32("_getopt", &[3, av, spec]) as i32, b'v' as i32);
        assert_eq!(b.call_u32("_getopt", &[3, av, spec]) as i32, b':' as i32);
        assert_eq!(b.read_u32(optopt), b'n' as u32);
        assert_eq!(b.call_u32("_getopt", &[3, av, spec]) as i32, -1);
        let optreset = super::optreset_cell(&mut b.m);
        let optind = super::optind_cell(&mut b.m);
        b.m.mem_mut().write_u32(optreset, 1);
        b.m.mem_mut().write_u32(optind, 1);
        let av2 = argv(&mut b, &["tool", "operand", "-v"]);
        assert_eq!(b.call_u32("_getopt", &[3, av2, spec]) as i32, -1);
        assert_eq!(b.read_u32(optind), 1);
    }
}

use crate::HostFn;
use crate::Machine;

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn langinfo_text(item: i32) -> Option<String> {
    Some(match item {
        0 => "US-ASCII".into(),
        1 => "%a %b %e %H:%M:%S %Y".into(),
        2 => "%m/%d/%y".into(),
        3 => "%H:%M:%S".into(),
        4 => "%I:%M:%S %p".into(),
        5 => "AM".into(),
        6 => "PM".into(),
        7..=13 => DAYS[(item - 7) as usize].into(),
        14..=20 => DAYS[(item - 14) as usize][..3].into(),
        21..=32 => MONTHS[(item - 21) as usize].into(),
        33..=44 => MONTHS[(item - 33) as usize][..3].into(),
        45..=49 => String::new(),
        50 => ".".into(),
        51 => String::new(),
        52 => "^[yY]".into(),
        53 => "^[nN]".into(),
        54 => "yes".into(),
        55 => "no".into(),
        56 => String::new(),
        57 => "md".into(),
        _ => return None,
    })
}

fn nl_langinfo(m: &mut Machine) {
    let (item,): (i32,) = m.args();
    if let Some(p) = m.fw.libc.posix2.langinfo.get(&item) {
        let p = *p;
        m.ret_u32(p);
        return;
    }
    let text = langinfo_text(item).unwrap_or_default();
    let p = m.alloc_static_cstr(&text);
    m.fw.libc.posix2.langinfo.insert(item, p);
    m.ret_u32(p);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_nl_langinfo", nl_langinfo),
];

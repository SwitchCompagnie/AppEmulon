use crate::libc::ctype::{CTYPE_A, CTYPE_B, CTYPE_C, CTYPE_D, CTYPE_G, CTYPE_L, CTYPE_P, CTYPE_R, CTYPE_S, CTYPE_U, CTYPE_X};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const REGEX_WORD: u32 = 0x80;

pub fn class_mask(name: &str, icase: bool) -> u32 {
    let mask = match name.to_ascii_lowercase().as_str() {
        "alnum" => CTYPE_A | CTYPE_D,
        "alpha" => CTYPE_A,
        "blank" => CTYPE_B,
        "cntrl" => CTYPE_C,
        "d" | "digit" => CTYPE_D,
        "graph" => CTYPE_G,
        "lower" => CTYPE_L,
        "print" => CTYPE_R,
        "punct" => CTYPE_P,
        "s" | "space" => CTYPE_S,
        "upper" => CTYPE_U,
        "w" => REGEX_WORD | CTYPE_A | CTYPE_D,
        "xdigit" => CTYPE_X,
        _ => 0,
    };
    if icase && mask & (CTYPE_L | CTYPE_U) != 0 {
        mask | CTYPE_A
    } else {
        mask
    }
}

fn get_classname(m: &mut Machine) {
    let (name, icase): (GuestPtr, bool) = m.args();
    let s = m.mem().cstr(name);
    m.ret_u32(class_mask(&s, icase));
}

const COLLATE_NAMES: &[(&str, u8)] = &[
    ("ACK", 0x06), ("BEL", 0x07), ("BS", 0x08), ("CAN", 0x18), ("CR", 0x0d), ("DC1", 0x11), ("DC2", 0x12), ("DC3", 0x13), ("DC4", 0x14), ("DEL", 0x7f),
    ("DLE", 0x10), ("EM", 0x19), ("ENQ", 0x05), ("EOT", 0x04), ("ESC", 0x1b), ("ETB", 0x17), ("ETX", 0x03), ("FF", 0x0c), ("FS", 0x1c), ("GS", 0x1d),
    ("HT", 0x09), ("IS1", 0x1f), ("IS2", 0x1e), ("IS3", 0x1d), ("IS4", 0x1c), ("LF", 0x0a), ("NAK", 0x15), ("NUL", 0x00), ("RS", 0x1e), ("SI", 0x0f),
    ("SO", 0x0e), ("SOH", 0x01), ("STX", 0x02), ("SUB", 0x1a), ("SYN", 0x16), ("US", 0x1f), ("VT", 0x0b), ("alert", 0x07), ("ampersand", 0x26),
    ("apostrophe", 0x27), ("asterisk", 0x2a), ("backslash", 0x5c), ("backspace", 0x08), ("carriage-return", 0x0d), ("circumflex", 0x5e),
    ("circumflex-accent", 0x5e), ("colon", 0x3a), ("comma", 0x2c), ("commercial-at", 0x40), ("dollar-sign", 0x24), ("eight", 0x38), ("equals-sign", 0x3d),
    ("exclamation-mark", 0x21), ("five", 0x35), ("form-feed", 0x0c), ("four", 0x34), ("full-stop", 0x2e), ("grave-accent", 0x60), ("greater-than-sign", 0x3e),
    ("hyphen", 0x2d), ("hyphen-minus", 0x2d), ("left-brace", 0x7b), ("left-curly-bracket", 0x7b), ("left-parenthesis", 0x28), ("left-square-bracket", 0x5b),
    ("less-than-sign", 0x3c), ("low-line", 0x5f), ("newline", 0x0a), ("nine", 0x39), ("number-sign", 0x23), ("one", 0x31), ("percent-sign", 0x25),
    ("period", 0x2e), ("plus-sign", 0x2b), ("question-mark", 0x3f), ("quotation-mark", 0x22), ("reverse-solidus", 0x5c), ("right-brace", 0x7d),
    ("right-curly-bracket", 0x7d), ("right-parenthesis", 0x29), ("right-square-bracket", 0x5d), ("semicolon", 0x3b), ("seven", 0x37), ("six", 0x36),
    ("slash", 0x2f), ("solidus", 0x2f), ("space", 0x20), ("tab", 0x09), ("three", 0x33), ("tilde", 0x7e), ("two", 0x32), ("underscore", 0x5f),
    ("vertical-line", 0x7c), ("vertical-tab", 0x0b), ("zero", 0x30),
];

pub fn collation_name(name: &[u8]) -> Option<u8> {
    match name {
        [c] if c.is_ascii_alphabetic() => Some(*c),
        _ => COLLATE_NAMES.iter().find(|(n, _)| n.as_bytes() == name).map(|(_, c)| *c),
    }
}

fn get_collation_name(m: &mut Machine) {
    let (dest, name): (GuestPtr, GuestPtr) = m.args();
    let s = m.mem().cstr_bytes(name).to_vec();
    let out: Vec<u8> = collation_name(&s).into_iter().collect();
    super::libcxx::construct(m, dest, &out);
    m.ret_u32(dest);
}

const STATE_DO: u32 = 0;
const STATE_CURRENT: u32 = 8;
const STATE_LAST: u32 = 12;
const STATE_NODE: u32 = 40;
const ACCEPT_AND_CONSUME: i32 = -995;
const REJECT: i32 = -993;

fn match_any_but_newline(m: &mut Machine) {
    let (this, state): (GuestPtr, GuestPtr) = m.args();
    let current = m.mem().read_u32(state + STATE_CURRENT);
    let last = m.mem().read_u32(state + STATE_LAST);
    let c = if current != last { Some(m.mem().read_u8(current)) } else { None };
    let (action, next, node) = match c {
        Some(b'\r') | Some(b'\n') | None => (REJECT, current, 0),
        Some(_) => (ACCEPT_AND_CONSUME, current + 1, m.mem().read_u32(this + 4)),
    };
    let mem = m.mem_mut();
    mem.write_u32(state + STATE_DO, action as u32);
    mem.write_u32(state + STATE_CURRENT, next);
    mem.write_u32(state + STATE_NODE, node);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNSt3__115__get_classnameEPKcb", get_classname),
    ("__ZNSt3__120__get_collation_nameEPKc", get_collation_name),
    ("__ZNKSt3__123__match_any_but_newlineIcE6__execERNS_7__stateIcEE", match_any_but_newline),
];

#[cfg(test)]
mod tests {
    use super::class_mask;
    use crate::libc::ctype::{CTYPE_A, CTYPE_D, CTYPE_L};

    #[test]
    fn collating_element_names_follow_posix() {
        assert_eq!(super::collation_name(b"a"), Some(b'a'));
        assert_eq!(super::collation_name(b"NUL"), Some(0));
        assert_eq!(super::collation_name(b"left-square-bracket"), Some(b'['));
        assert_eq!(super::collation_name(b"tilde"), Some(b'~'));
        assert_eq!(super::collation_name(b"ab"), None);
    }

    #[test]
    fn any_but_newline_consumes_one_character() {
        let mut b = crate::testbench::Bench::new();
        let text = b.bytes(b"x\n");
        let node = b.alloc(8);
        b.write(node, &[0, 0, 0, 0, 0x34, 0x12, 0, 0]);
        let st = b.alloc(52);
        b.write(st, &[0; 52]);
        b.write(st + 4, &text.to_le_bytes());
        b.write(st + 8, &text.to_le_bytes());
        b.write(st + 12, &(text + 2).to_le_bytes());
        b.call("__ZNKSt3__123__match_any_but_newlineIcE6__execERNS_7__stateIcEE", &[node, st]);
        assert_eq!(b.read_u32(st) as i32, super::ACCEPT_AND_CONSUME);
        assert_eq!(b.read_u32(st + 8), text + 1);
        assert_eq!(b.read_u32(st + 40), 0x1234);
        b.call("__ZNKSt3__123__match_any_but_newlineIcE6__execERNS_7__stateIcEE", &[node, st]);
        assert_eq!(b.read_u32(st) as i32, super::REJECT);
        assert_eq!(b.read_u32(st + 40), 0);
    }

    #[test]
    fn regex_class_names_map_to_ctype_masks() {
        assert_eq!(class_mask("digit", false), CTYPE_D);
        assert_eq!(class_mask("alnum", false), CTYPE_A | CTYPE_D);
        assert_eq!(class_mask("lower", true), CTYPE_L | CTYPE_A);
        assert_eq!(class_mask("nope", false), 0);
    }
}

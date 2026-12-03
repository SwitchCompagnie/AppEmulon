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

pub const FUNCTIONS: &[(&str, HostFn)] = &[("__ZNSt3__115__get_classnameEPKcb", get_classname)];

#[cfg(test)]
mod tests {
    use super::class_mask;
    use crate::libc::ctype::{CTYPE_A, CTYPE_D, CTYPE_L};

    #[test]
    fn regex_class_names_map_to_ctype_masks() {
        assert_eq!(class_mask("digit", false), CTYPE_D);
        assert_eq!(class_mask("alnum", false), CTYPE_A | CTYPE_D);
        assert_eq!(class_mask("lower", true), CTYPE_L | CTYPE_A);
        assert_eq!(class_mask("nope", false), 0);
    }
}

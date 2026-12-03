use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::stdlib::rand48_next;

fn uuid_generate(m: &mut Machine) {
    let (out,): (GuestPtr,) = m.args();
    let mut b = [0u8; 16];
    for v in b.iter_mut() {
        *v = rand48_next(m) as u8 ^ ((m.now_seconds() * 1e9) as u64 >> 3) as u8;
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    m.mem_mut().write_bytes(out, &b);
}

fn uuid_unparse_lower(m: &mut Machine) {
    let (uu, out): (GuestPtr, GuestPtr) = m.args();
    let b = m.mem().bytes(uu, 16).to_vec();
    let s = format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    );
    m.mem_mut().write_bytes(out, s.as_bytes());
    m.mem_mut().write_u8(out + 36, 0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_uuid_generate", uuid_generate),
    ("_uuid_generate_random", uuid_generate),
    ("_uuid_unparse_lower", uuid_unparse_lower),
];

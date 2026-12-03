use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn divmodsi4(m: &mut Machine) {
    let (a, b, rem): (i32, i32, GuestPtr) = m.args();
    if b == 0 {
        m.crash("___divmodsi4: integer division by zero");
    }
    let q = a.wrapping_div(b);
    m.mem_mut().write_u32(rem, a.wrapping_rem(b) as u32);
    m.ret_i32(q);
}

fn udivmodsi4(m: &mut Machine) {
    let (a, b, rem): (u32, u32, GuestPtr) = m.args();
    if b == 0 {
        m.crash("___udivmodsi4: integer division by zero");
    }
    m.mem_mut().write_u32(rem, a % b);
    m.ret_u32(a / b);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("___divmodsi4", divmodsi4),
    ("___udivmodsi4", udivmodsi4),
    ("___cmpdi2", cmpdi2),
    ("___ucmpdi2", ucmpdi2),
];

fn cmpdi2(m: &mut Machine) {
    let (a, b): (i64, i64) = m.args();
    m.ret_i32(match a.cmp(&b) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Greater => 2,
    });
}

fn ucmpdi2(m: &mut Machine) {
    let (a, b): (u64, u64) = m.args();
    m.ret_i32(match a.cmp(&b) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Greater => 2,
    });
}

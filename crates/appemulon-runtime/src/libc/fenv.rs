use crate::frameworks::DataFn;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

const EXCEPT_MASK: u32 = 0x9f;
const ROUND_MASK: u32 = 0x00c0_0000;
const ENV_SIZE: u32 = 16;

fn write_env(m: &mut Machine, env: GuestPtr) {
    let v = m.cpu.fpscr();
    m.mem_mut().fill(env, 0, ENV_SIZE);
    m.mem_mut().write_u32(env, v);
}

fn fegetenv(m: &mut Machine) {
    let (env,): (GuestPtr,) = m.args();
    write_env(m, env);
    m.ret_i32(0);
}

fn fesetenv(m: &mut Machine) {
    let (env,): (GuestPtr,) = m.args();
    let v = m.mem().read_u32(env);
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn feholdexcept(m: &mut Machine) {
    let (env,): (GuestPtr,) = m.args();
    write_env(m, env);
    let v = m.cpu.fpscr() & !EXCEPT_MASK;
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn feupdateenv(m: &mut Machine) {
    let (env,): (GuestPtr,) = m.args();
    let raised = m.cpu.fpscr() & EXCEPT_MASK;
    let v = m.mem().read_u32(env) | raised;
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn fegetround(m: &mut Machine) {
    let r = m.cpu.fpscr() & ROUND_MASK;
    m.ret_u32(r);
}

fn fesetround(m: &mut Machine) {
    let (mode,): (u32,) = m.args();
    if mode & !ROUND_MASK != 0 {
        m.ret_i32(-1);
        return;
    }
    let v = (m.cpu.fpscr() & !ROUND_MASK) | mode;
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn feclearexcept(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let v = m.cpu.fpscr() & !(e & EXCEPT_MASK);
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn feraiseexcept(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let v = m.cpu.fpscr() | (e & EXCEPT_MASK);
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn fetestexcept(m: &mut Machine) {
    let (e,): (u32,) = m.args();
    let r = m.cpu.fpscr() & e & EXCEPT_MASK;
    m.ret_u32(r);
}

fn fegetexceptflag(m: &mut Machine) {
    let (flag, e): (GuestPtr, u32) = m.args();
    let v = m.cpu.fpscr() & e & EXCEPT_MASK;
    m.mem_mut().write_u16(flag, v as u16);
    m.ret_i32(0);
}

fn fesetexceptflag(m: &mut Machine) {
    let (flag, e): (GuestPtr, u32) = m.args();
    let mask = e & EXCEPT_MASK;
    let saved = m.mem().read_u16(flag) as u32 & mask;
    let v = (m.cpu.fpscr() & !mask) | saved;
    m.cpu.set_fpscr(v);
    m.ret_i32(0);
}

fn default_env(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(ENV_SIZE);
    m.mem_mut().fill(p, 0, ENV_SIZE);
    p
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_fegetenv", fegetenv),
    ("_fesetenv", fesetenv),
    ("_feholdexcept", feholdexcept),
    ("_feupdateenv", feupdateenv),
    ("_fegetround", fegetround),
    ("_fesetround", fesetround),
    ("_feclearexcept", feclearexcept),
    ("_feraiseexcept", feraiseexcept),
    ("_fetestexcept", fetestexcept),
    ("_fegetexceptflag", fegetexceptflag),
    ("_fesetexceptflag", fesetexceptflag),
];

pub const DATA: &[(&str, DataFn)] = &[("__FE_DFL_ENV", default_env)];

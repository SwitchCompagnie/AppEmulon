use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn hardware_concurrency(m: &mut Machine) {
    m.ret_u32(1);
}

fn this_thread_sleep_for(m: &mut Machine) {
    let (duration,): (GuestPtr,) = m.args();
    let nanos = m.mem().read_u64(duration) as i64;
    if nanos > 0 {
        crate::libc::time::sleep_for(m, std::time::Duration::from_nanos(nanos as u64));
    }
}

fn thread_local_data(m: &mut Machine) {
    if m.fw.cxx.thread_local_data == 0 {
        let Some(key) = crate::libc::pthread::new_key(m, 0) else {
            m.crash("std::__thread_local_data: no pthread key left");
        };
        let cell = m.alloc_static(4);
        m.mem_mut().write_u32(cell, key);
        m.fw.cxx.thread_local_data = cell;
    }
    let r = m.fw.cxx.thread_local_data;
    m.ret_u32(r);
}

fn thread_struct_ctor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let imp = m.heap.alloc(16);
    m.mem_mut().fill(imp, 0, 16);
    m.mem_mut().write_u32(this, imp);
    m.ret_u32(this);
}

fn thread_struct_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let imp = m.mem().read_u32(this);
    if imp != 0 {
        m.heap.free(imp);
        m.mem_mut().write_u32(this, 0);
    }
    m.ret_u32(this);
}

fn thread_join(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let h = m.mem().read_u32(this);
    m.mem_mut().write_u32(this, 0);
    crate::dyld::tail_call(m, "_pthread_join", &[h, 0]);
}

fn thread_detach(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    let h = m.mem().read_u32(this);
    m.mem_mut().write_u32(this, 0);
    crate::dyld::tail_call(m, "_pthread_detach", &[h]);
}

fn thread_dtor(m: &mut Machine) {
    let (this,): (GuestPtr,) = m.args();
    if m.mem().read_u32(this) != 0 {
        crate::dyld::tail_call(m, "__ZSt9terminatev", &[]);
        return;
    }
    m.ret_u32(this);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("__ZNSt3__16thread20hardware_concurrencyEv", hardware_concurrency),
    ("__ZNSt3__111this_thread9sleep_forERKNS_6chrono8durationIxNS_5ratioILx1ELx1000000000EEEEE", this_thread_sleep_for),
    ("__ZNSt3__119__thread_local_dataEv", thread_local_data),
    ("__ZNSt3__115__thread_structC1Ev", thread_struct_ctor),
    ("__ZNSt3__115__thread_structC2Ev", thread_struct_ctor),
    ("__ZNSt3__115__thread_structD1Ev", thread_struct_dtor),
    ("__ZNSt3__115__thread_structD2Ev", thread_struct_dtor),
    ("__ZNSt3__16thread4joinEv", thread_join),
    ("__ZNSt3__16thread6detachEv", thread_detach),
    ("__ZNSt3__16threadD1Ev", thread_dtor),
    ("__ZNSt3__16threadD2Ev", thread_dtor),
];

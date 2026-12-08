use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct DispatchData {
    pub bytes: GuestPtr,
    pub len: u32,
    pub refcount: u32,
}

fn destructor_cell(m: &mut Machine, key: &'static str) -> GuestPtr {
    if let Some(p) = m.fw.libc.dispatch.data_symbols.get(key) {
        return *p;
    }
    let p = m.alloc_static(4);
    m.fw.libc.dispatch.data_symbols.insert(key.to_string(), p);
    p
}

fn destructor_free(m: &mut Machine) -> GuestPtr {
    destructor_cell(m, "free")
}

fn destructor_munmap(m: &mut Machine) -> GuestPtr {
    destructor_cell(m, "munmap")
}

pub fn new_data(m: &mut Machine, bytes: &[u8]) -> GuestPtr {
    let d = m.alloc_static(16);
    m.mem_mut().fill(d, 0, 16);
    let Some(c) = m.objc.class_named("OS_dispatch_data") else {
        m.crash("dispatch object class OS_dispatch_data is not registered yet");
    };
    m.mem_mut().write_u32(d, c);
    let p = if bytes.is_empty() { 0 } else { m.heap.alloc(bytes.len() as u32) };
    if p != 0 {
        m.mem_mut().write_bytes(p, bytes);
    }
    m.fw.libc.dispatch.datas.insert(d, DispatchData { bytes: p, len: bytes.len() as u32, refcount: 1 });
    d
}

fn empty_data(m: &mut Machine) -> GuestPtr {
    let d = new_data(m, &[]);
    if let Some(x) = m.fw.libc.dispatch.datas.get_mut(&d) {
        x.refcount = u32::MAX / 2;
    }
    d
}

pub fn free_data(m: &mut Machine, d: GuestPtr) {
    if let Some(x) = m.fw.libc.dispatch.datas.remove(&d) {
        if x.bytes != 0 {
            m.heap.free(x.bytes);
        }
    }
}

fn dispatch_data_create(m: &mut Machine) {
    let (buf, size, queue, destructor): (GuestPtr, u32, GuestPtr, GuestPtr) = m.args();
    let bytes = if buf == 0 || size == 0 { Vec::new() } else { m.mem().bytes(buf, size).to_vec() };
    let d = new_data(m, &bytes);
    if destructor != 0 && buf != 0 {
        if destructor == destructor_free(m) {
            let free = crate::dyld::lookup_existing(m, "_free").unwrap_or(0);
            m.call_guest(free, &[buf]);
            m.ret_u32(d);
            return;
        }
        if destructor == destructor_munmap(m) {
            m.crash("dispatch_data_create with DISPATCH_DATA_DESTRUCTOR_MUNMAP is not implemented yet");
        }
        let b = crate::libc::blocks::copy_block(m, destructor);
        let q = if queue == 0 { m.fw.libc.dispatch.main_queue } else { queue };
        super::dispatch::enqueue_block(m, q, b);
    }
    m.ret_u32(d);
}

fn dispatch_data_get_size(m: &mut Machine) {
    let (d,): (GuestPtr,) = m.args();
    let r = m.fw.libc.dispatch.datas.get(&d).map(|x| x.len).unwrap_or(0);
    m.ret_u32(r);
}

fn dispatch_data_apply(m: &mut Machine) {
    let (d, applier): (GuestPtr, GuestPtr) = m.args();
    let Some((bytes, len)) = m.fw.libc.dispatch.datas.get(&d).map(|x| (x.bytes, x.len)) else {
        m.crash(&format!("dispatch_data_apply on {d:#x}, which is not a dispatch data object"));
    };
    if len == 0 {
        m.ret_bool(true);
        return;
    }
    let invoke = m.mem().read_u32(applier + 12);
    let r = m.call_guest(invoke, &[applier, d, 0, bytes, len]).0 & 0xff != 0;
    m.ret_bool(r);
}

fn io_handler_thunk(m: &mut Machine) {
    let (ctx,): (GuestPtr,) = m.args();
    let handler = m.mem().read_u32(ctx);
    let data = m.mem().read_u32(ctx + 4);
    let error = m.mem().read_u32(ctx + 8);
    m.heap.free(ctx);
    let invoke = m.mem().read_u32(handler + 12);
    m.call_guest(invoke, &[handler, data, error]);
    crate::libc::blocks::release_block(m, handler);
    if data != 0 {
        super::dispatch::release_obj(m, data);
    }
}

fn submit_io_handler(m: &mut Machine, queue: GuestPtr, handler: GuestPtr, data: GuestPtr, error: i32) {
    let b = crate::libc::blocks::copy_block(m, handler);
    let ctx = m.heap.alloc(12);
    m.mem_mut().write_u32(ctx, b);
    m.mem_mut().write_u32(ctx + 4, data);
    m.mem_mut().write_u32(ctx + 8, error as u32);
    let thunk = crate::dyld::host_fn_trampoline(m, "dispatch_io_handler", io_handler_thunk);
    let q = if queue == 0 { m.fw.libc.dispatch.main_queue } else { queue };
    super::dispatch::enqueue_function(m, q, thunk, ctx);
}

fn dispatch_read(m: &mut Machine) {
    let (fd, length, queue, handler): (i32, u32, GuestPtr, GuestPtr) = m.args();
    let mut out = Vec::new();
    let error = match m.fw.libc.fds.get_mut(&fd) {
        Some(super::posix::Fd::File(f)) => {
            use std::io::Read;
            let r = if length == u32::MAX { f.read_to_end(&mut out).map(|_| ()) } else { f.take(length as u64).read_to_end(&mut out).map(|_| ()) };
            if r.is_ok() { 0 } else { 5 }
        }
        Some(_) => m.crash("dispatch_read on a pipe, socket or kqueue is not implemented yet"),
        None => 9,
    };
    let data = new_data(m, &out);
    submit_io_handler(m, queue, handler, data, error);
}

fn dispatch_write(m: &mut Machine) {
    let (fd, data, queue, handler): (i32, GuestPtr, GuestPtr, GuestPtr) = m.args();
    let Some((bytes, len)) = m.fw.libc.dispatch.datas.get(&data).map(|x| (x.bytes, x.len)) else {
        m.crash(&format!("dispatch_write with {data:#x}, which is not a dispatch data object"));
    };
    let payload = if len == 0 { Vec::new() } else { m.mem().bytes(bytes, len).to_vec() };
    let written = if payload.is_empty() { 0 } else { super::posix::write_fd(m, fd, &payload) };
    let (rest, error) = if written < 0 {
        super::dispatch::retain_obj(m, data);
        (data, super::errno(m))
    } else if (written as u32) < len {
        (new_data(m, &payload[written as usize..]), 35)
    } else {
        (0, 0)
    };
    submit_io_handler(m, queue, handler, rest, error);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_dispatch_read", dispatch_read),
    ("_dispatch_write", dispatch_write),
    ("_dispatch_data_create", dispatch_data_create),
    ("_dispatch_data_get_size", dispatch_data_get_size),
    ("_dispatch_data_apply", dispatch_data_apply),
];

pub const DATA: &[(&str, crate::frameworks::DataFn)] = &[
    ("__dispatch_data_destructor_free", destructor_free),
    ("__dispatch_data_destructor_munmap", destructor_munmap),
    ("__dispatch_data_empty", empty_data),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn data_create_size_and_release() {
        let mut b = Bench::new();
        let src = b.alloc(6);
        b.write(src, b"abcdef");
        let d = b.call_u32("_dispatch_data_create", &[src, 6, 0, 0]);
        assert_eq!(b.call_u32("_dispatch_data_get_size", &[d]), 6);
        let bytes = b.m.fw.libc.dispatch.datas.get(&d).map(|x| x.bytes).unwrap();
        assert_eq!(b.read(bytes, 6), b"abcdef".to_vec());
        b.call("_dispatch_retain", &[d]);
        b.call("_dispatch_release", &[d]);
        assert!(b.m.fw.libc.dispatch.datas.contains_key(&d));
        b.call("_dispatch_release", &[d]);
        assert!(!b.m.fw.libc.dispatch.datas.contains_key(&d));
    }
}

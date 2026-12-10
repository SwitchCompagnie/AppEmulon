use super::blocks::{copy_block, new_block_descriptor, new_heap_block, release_block, BLOCK_HEADER_SIZE};
use super::dispatch;
use crate::dyld::host_fn_trampoline;
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;
use std::collections::BTreeMap;

const STATUS_OK: u32 = 0;
const STATUS_INVALID_NAME: u32 = 1;
const STATUS_INVALID_TOKEN: u32 = 2;
const STATUS_INVALID_REQUEST: u32 = 6;

const CAPTURED_HANDLER: u32 = BLOCK_HEADER_SIZE;
const CAPTURED_TOKEN: u32 = BLOCK_HEADER_SIZE + 4;

#[derive(serde::Serialize, serde::Deserialize)]
struct Registration {
    name: String,
    queue: GuestPtr,
    handler: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    last_token: i32,
    registrations: BTreeMap<i32, Registration>,
}

fn delivery_invoke(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let handler = m.mem().read_u32(b + CAPTURED_HANDLER);
    let token = m.mem().read_u32(b + CAPTURED_TOKEN);
    let invoke = m.mem().read_u32(handler + 12);
    m.cpu.set_reg(0, handler);
    m.cpu.set_reg(1, token);
    m.cpu.set_pc_with_thumb(invoke);
}

fn delivery_copy(m: &mut Machine) {
    let (dst, src): (GuestPtr, GuestPtr) = m.args();
    let handler = m.mem().read_u32(src + CAPTURED_HANDLER);
    let kept = copy_block(m, handler);
    m.mem_mut().write_u32(dst + CAPTURED_HANDLER, kept);
}

fn delivery_dispose(m: &mut Machine) {
    let (b,): (GuestPtr,) = m.args();
    let handler = m.mem().read_u32(b + CAPTURED_HANDLER);
    release_block(m, handler);
}

fn delivery_routines(m: &mut Machine) -> (GuestPtr, GuestPtr) {
    let cached = (m.fw.libc.native_routines.get("notify_delivery_invoke").copied(), m.fw.libc.native_routines.get("notify_delivery_descriptor").copied());
    if let (Some(invoke), Some(descriptor)) = cached {
        return (invoke, descriptor);
    }
    let invoke = host_fn_trampoline(m, "<notify delivery invoke>", delivery_invoke);
    let copy = host_fn_trampoline(m, "<notify delivery copy>", delivery_copy);
    let dispose = host_fn_trampoline(m, "<notify delivery dispose>", delivery_dispose);
    let descriptor = new_block_descriptor(m, CAPTURED_TOKEN + 4, copy, dispose);
    m.fw.libc.native_routines.insert("notify_delivery_invoke", invoke);
    m.fw.libc.native_routines.insert("notify_delivery_descriptor", descriptor);
    (invoke, descriptor)
}

fn deliver(m: &mut Machine, token: i32, queue: GuestPtr, handler: GuestPtr) {
    let (invoke, descriptor) = delivery_routines(m);
    let kept = copy_block(m, handler);
    let block = new_heap_block(m, invoke, descriptor, &[kept, token as u32]);
    dispatch::enqueue_block(m, queue, block);
}

pub fn post(m: &mut Machine, name: &str) {
    let targets: Vec<(i32, GuestPtr, GuestPtr)> = m.fw.libc.notify.registrations.iter().filter(|(_, r)| r.name == name).map(|(t, r)| (*t, r.queue, r.handler)).collect();
    for (token, queue, handler) in targets {
        deliver(m, token, queue, handler);
    }
}

fn notify_register_dispatch(m: &mut Machine) {
    let (name, out_token, queue, handler): (GuestPtr, GuestPtr, GuestPtr, GuestPtr) = m.args();
    if name == 0 {
        m.ret_u32(STATUS_INVALID_NAME);
        return;
    }
    if out_token == 0 || queue == 0 || handler == 0 {
        m.ret_u32(STATUS_INVALID_REQUEST);
        return;
    }
    let name = m.mem().cstr(name);
    let handler = copy_block(m, handler);
    dispatch::retain_obj(m, queue);
    let state = &mut m.fw.libc.notify;
    state.last_token += 1;
    let token = state.last_token;
    state.registrations.insert(token, Registration { name, queue, handler });
    m.mem_mut().write_u32(out_token, token as u32);
    m.ret_u32(STATUS_OK);
}

fn notify_cancel(m: &mut Machine) {
    let (token,): (i32,) = m.args();
    let Some(r) = m.fw.libc.notify.registrations.remove(&token) else {
        m.ret_u32(STATUS_INVALID_TOKEN);
        return;
    };
    release_block(m, r.handler);
    dispatch::release_obj(m, r.queue);
    m.ret_u32(STATUS_OK);
}

fn notify_post(m: &mut Machine) {
    let (name,): (GuestPtr,) = m.args();
    if name == 0 {
        m.ret_u32(STATUS_INVALID_NAME);
        return;
    }
    let name = m.mem().cstr(name);
    post(m, &name);
    m.ret_u32(STATUS_OK);
}

fn notify_is_valid_token(m: &mut Machine) {
    let (token,): (i32,) = m.args();
    let valid = m.fw.libc.notify.registrations.contains_key(&token);
    m.ret_bool(valid);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_notify_register_dispatch", notify_register_dispatch),
    ("_notify_cancel", notify_cancel),
    ("_notify_post", notify_post),
    ("_notify_is_valid_token", notify_is_valid_token),
];

#[cfg(test)]
mod tests {
    use crate::dyld::host_fn_trampoline;
    use crate::testbench::Bench;
    use crate::{thread, Machine};
    use std::cell::RefCell;

    thread_local! {
        static DELIVERED: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
    }

    fn record(m: &mut Machine) {
        let (block, token): (u32, u32) = m.args();
        DELIVERED.with(|d| d.borrow_mut().push((block, token)));
    }

    fn delivered() -> Vec<(u32, u32)> {
        DELIVERED.with(|d| std::mem::take(&mut *d.borrow_mut()))
    }

    fn handler_block(b: &mut Bench) -> u32 {
        let invoke = host_fn_trampoline(&mut b.m, "<test notify handler>", record);
        let descriptor = b.bytes(&[0u32, 20, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>());
        let isa = crate::objc::class_named(&b.m, "__NSMallocBlock__");
        b.bytes(&[isa, (1 << 24) | 2, 0, invoke, descriptor].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>())
    }

    fn refcount(b: &Bench, block: u32) -> u32 {
        (b.read_u32(block + 4) & 0xfffe) / 2
    }

    #[test]
    fn dispatch_registrations_receive_posts_on_their_queue_until_cancelled() {
        let mut b = Bench::new();
        delivered();
        let handler = handler_block(&mut b);
        let main = crate::libc::dispatch::main_queue(&mut b.m);
        let label = b.cstr("notify.test");
        let serial = b.call_u32("_dispatch_queue_create", &[label, 0]);
        let name = b.cstr("com.appemulon.test.changed");
        let other = b.cstr("com.appemulon.test.other");
        let out = b.alloc(8);
        assert_eq!(b.call_u32("_notify_register_dispatch", &[name, out, main, handler]), 0);
        assert_eq!(b.call_u32("_notify_register_dispatch", &[name, out + 4, serial, handler]), 0);
        let (first, second) = (b.read_u32(out), b.read_u32(out + 4));
        assert_ne!(first, second);
        assert_eq!(refcount(&b, handler), 3);
        assert_eq!(b.call_u32("_notify_is_valid_token", &[first]), 1);
        assert_eq!(b.call_u32("_notify_post", &[other]), 0);
        assert_eq!(b.call_u32("_notify_post", &[name]), 0);
        crate::foundation::runloop::run_due(&mut b.m);
        for _ in 0..100 {
            if DELIVERED.with(|d| d.borrow().len()) >= 2 {
                break;
            }
            thread::run_ready_threads(&mut b.m);
        }
        let mut got = delivered();
        got.sort();
        assert_eq!(got, vec![(handler, first), (handler, second)]);
        for _ in 0..100 {
            if b.m.threads.list.iter().all(|t| t.pooled || t.finished) {
                break;
            }
            thread::run_ready_threads(&mut b.m);
        }
        assert_eq!(refcount(&b, handler), 3);
        assert_eq!(b.call_u32("_notify_cancel", &[second]), 0);
        assert_eq!(b.call_u32("_notify_cancel", &[second]), 2);
        assert_eq!(b.call_u32("_notify_is_valid_token", &[second]), 0);
        assert_eq!(refcount(&b, handler), 2);
        b.call_u32("_notify_post", &[name]);
        crate::foundation::runloop::run_due(&mut b.m);
        assert_eq!(delivered(), vec![(handler, first)]);
        assert_eq!(b.call_u32("_notify_cancel", &[first]), 0);
        assert_eq!(refcount(&b, handler), 1);
        b.call_u32("_notify_post", &[name]);
        crate::foundation::runloop::run_due(&mut b.m);
        assert!(delivered().is_empty());
        assert_eq!(b.call_u32("_notify_register_dispatch", &[0, out, main, handler]), 1);
        assert_eq!(b.call_u32("_notify_register_dispatch", &[name, out, main, 0]), 6);
        assert_eq!(b.call_u32("_notify_post", &[0]), 1);
    }
}

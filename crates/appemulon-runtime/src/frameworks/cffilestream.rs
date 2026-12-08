use super::cfsocket;
use crate::objc::{self, msg, Id, NIL};
use crate::{HostFn, Machine};
use appemulon_cpu::GuestPtr;

fn is_foundation(m: &mut Machine, s: Id) -> bool {
    s != NIL && !super::cfstream::is_net(m, s) && cfsocket::stream(m, s).is_none() && objc::is_kind_of(m, s, "NSStream")
}

fn first_arg(m: &Machine) -> Id {
    m.cpu.reg(0)
}

fn unsupported_client(m: &mut Machine, what: &str) -> ! {
    m.crash(&format!("{what} on a file or memory stream is not implemented yet"))
}

fn open(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_open(m);
    }
    msg(m, s, "open", &[]);
    let st = msg(m, s, "streamStatus", &[]);
    m.ret_bool(st != 7);
}

fn close(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_close(m);
    }
    msg(m, s, "close", &[]);
}

fn status(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_status(m);
    }
    let r = msg(m, s, "streamStatus", &[]);
    m.ret_u32(r);
}

fn copy_error(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_copy_error(m);
    }
    let e = msg(m, s, "streamError", &[]);
    let r = if e == NIL { NIL } else { objc::retain(m, e) };
    m.ret_u32(r);
}

fn get_error(m: &mut Machine) {
    let (dest, s): (GuestPtr, Id) = m.args();
    if !is_foundation(m, s) {
        return cfsocket::stream_get_error(m);
    }
    let e = msg(m, s, "streamError", &[]);
    let code = if e == NIL { 0 } else { msg(m, e, "code", &[]) };
    m.mem_mut().write_u32(dest, if e == NIL { 0 } else { 1 });
    m.mem_mut().write_u32(dest + 4, code);
}

fn has_bytes(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return super::cfstream::stream_has_bytes(m);
    }
    let r = msg(m, s, "hasBytesAvailable", &[]) & 0xff != 0;
    m.ret_bool(r);
}

fn read(m: &mut Machine) {
    let (s, buf, len): (Id, GuestPtr, i32) = m.args();
    if !is_foundation(m, s) {
        return cfsocket::stream_read(m);
    }
    let r = msg(m, s, "read:maxLength:", &[buf, len.max(0) as u32]);
    m.ret_u32(r);
}

fn can_accept(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::write_stream_can_accept(m);
    }
    let r = msg(m, s, "hasSpaceAvailable", &[]) & 0xff != 0;
    m.ret_bool(r);
}

fn write(m: &mut Machine) {
    let (s, buf, len): (Id, GuestPtr, i32) = m.args();
    if !is_foundation(m, s) {
        return cfsocket::write_stream_write(m);
    }
    let r = msg(m, s, "write:maxLength:", &[buf, len.max(0) as u32]);
    m.ret_u32(r);
}

fn set_property(m: &mut Machine) {
    let (s, key, value): (Id, Id, Id) = m.args();
    if !is_foundation(m, s) {
        return cfsocket::stream_set_property(m);
    }
    let r = msg(m, s, "setProperty:forKey:", &[value, key]) & 0xff != 0;
    m.ret_bool(r);
}

fn copy_property(m: &mut Machine) {
    let (s, key): (Id, Id) = m.args();
    if !is_foundation(m, s) {
        return cfsocket::stream_copy_property(m);
    }
    let v = msg(m, s, "propertyForKey:", &[key]);
    let r = if v == NIL { NIL } else { objc::retain(m, v) };
    m.ret_u32(r);
}

fn set_client(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_set_client(m);
    }
    unsupported_client(m, "CFReadStreamSetClient / CFWriteStreamSetClient")
}

fn schedule(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_schedule(m);
    }
    unsupported_client(m, "scheduling a CF stream on a run loop")
}

fn unschedule(m: &mut Machine) {
    let s = first_arg(m);
    if !is_foundation(m, s) {
        return cfsocket::stream_unschedule(m);
    }
    unsupported_client(m, "unscheduling a CF stream from a run loop")
}

fn create_read_with_file(m: &mut Machine) {
    let (_alloc, url): (GuestPtr, Id) = m.args();
    if url == NIL {
        m.ret_u32(NIL);
        return;
    }
    let s = objc::msg_class(m, "NSInputStream", "alloc", &[]);
    let r = msg(m, s, "initWithURL:", &[url]);
    m.ret_u32(r);
}

fn create_read_with_bytes(m: &mut Machine) {
    let (_alloc, bytes, len, _dealloc): (GuestPtr, GuestPtr, i32, GuestPtr) = m.args();
    let data = if bytes == 0 || len <= 0 { Vec::new() } else { m.mem().bytes(bytes, len as u32).to_vec() };
    let d = crate::foundation::data::new_data(m, &data);
    let s = objc::msg_class(m, "NSInputStream", "alloc", &[]);
    let r = msg(m, s, "initWithData:", &[d]);
    objc::release(m, d);
    m.ret_u32(r);
}

fn create_write_with_file(m: &mut Machine) {
    let (_alloc, url): (GuestPtr, Id) = m.args();
    let path = if url == NIL { NIL } else { msg(m, url, "path", &[]) };
    if path == NIL {
        m.ret_u32(NIL);
        return;
    }
    let s = objc::msg_class(m, "NSOutputStream", "alloc", &[]);
    let r = msg(m, s, "initToFileAtPath:append:", &[path, 0]);
    m.ret_u32(r);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("_CFReadStreamCreateWithFile", create_read_with_file),
    ("_CFReadStreamCreateWithBytesNoCopy", create_read_with_bytes),
    ("_CFWriteStreamCreateWithFile", create_write_with_file),
    ("_CFReadStreamOpen", open),
    ("_CFWriteStreamOpen", open),
    ("_CFReadStreamClose", close),
    ("_CFWriteStreamClose", close),
    ("_CFReadStreamGetStatus", status),
    ("_CFWriteStreamGetStatus", status),
    ("_CFReadStreamCopyError", copy_error),
    ("_CFWriteStreamCopyError", copy_error),
    ("_CFReadStreamGetError", get_error),
    ("_CFWriteStreamGetError", get_error),
    ("_CFReadStreamHasBytesAvailable", has_bytes),
    ("_CFReadStreamRead", read),
    ("_CFWriteStreamCanAcceptBytes", can_accept),
    ("_CFWriteStreamWrite", write),
    ("_CFReadStreamSetProperty", set_property),
    ("_CFWriteStreamSetProperty", set_property),
    ("_CFReadStreamCopyProperty", copy_property),
    ("_CFWriteStreamCopyProperty", copy_property),
    ("_CFReadStreamSetClient", set_client),
    ("_CFWriteStreamSetClient", set_client),
    ("_CFReadStreamScheduleWithRunLoop", schedule),
    ("_CFWriteStreamScheduleWithRunLoop", schedule),
    ("_CFReadStreamUnscheduleFromRunLoop", unschedule),
    ("_CFWriteStreamUnscheduleFromRunLoop", unschedule),
];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn memory_read_stream_through_cf_calls() {
        let mut b = Bench::new();
        let src = b.alloc(5);
        b.write(src, b"hello");
        let s = b.call_u32("_CFReadStreamCreateWithBytesNoCopy", &[0, src, 5, 0]);
        assert_eq!(b.call_u32("_CFReadStreamGetStatus", &[s]), 0);
        assert_eq!(b.call_u32("_CFReadStreamOpen", &[s]) & 0xff, 1);
        assert_eq!(b.call_u32("_CFReadStreamHasBytesAvailable", &[s]) & 0xff, 1);
        let out = b.alloc(8);
        assert_eq!(b.call_u32("_CFReadStreamRead", &[s, out, 3]), 3);
        assert_eq!(b.read(out, 3), b"hel".to_vec());
        assert_eq!(b.call_u32("_CFReadStreamRead", &[s, out, 8]), 2);
        assert_eq!(b.call_u32("_CFReadStreamRead", &[s, out, 8]), 0);
        b.call("_CFReadStreamClose", &[s]);
        assert_eq!(b.call_u32("_CFReadStreamGetStatus", &[s]), 6);
    }
}

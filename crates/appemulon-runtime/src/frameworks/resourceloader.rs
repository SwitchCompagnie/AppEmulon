use crate::objc::{self, alloc_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const DELEGATE_SEL: &str = "resourceLoader:shouldWaitForLoadingOfRequestedResource:";
const WHOLE_RESOURCE: i32 = i32::MAX;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    ask_fn: GuestPtr,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
enum Phase {
    #[default]
    Idle,
    Loading,
    Finished(Result<Vec<u8>, String>),
    Consumed,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LoaderData {
    asset: Id,
    delegate: Id,
    queue: GuestPtr,
    request: Id,
    phase: Phase,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RequestData {
    loader: Id,
    url_request: Id,
    info: Id,
    data: Id,
    finished: bool,
    cancelled: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct InfoData {
    content_type: Id,
    length: i64,
    byte_range: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DataRequestData {
    offset: i64,
    length: i32,
    to_end: bool,
    bytes: Vec<u8>,
}

pub enum Fetch {
    Unhandled,
    Pending,
    Done(Result<Vec<u8>, String>),
}

pub fn new_loader(m: &mut Machine, asset: Id) -> Id {
    let cls = objc::class_named(m, "AVAssetResourceLoader");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, LoaderData { asset, delegate: NIL, queue: 0, request: NIL, phase: Phase::Idle });
    o
}

fn loader(m: &mut Machine, l: Id) -> &mut LoaderData {
    if m.objc.host::<LoaderData>(l).is_none() {
        m.crash("AVAssetResourceLoader method on an object that is not a resource loader");
    }
    m.objc.host_mut::<LoaderData>(l).expect("resource loader")
}

fn request(m: &mut Machine, r: Id) -> &mut RequestData {
    if m.objc.host::<RequestData>(r).is_none() {
        m.crash("AVAssetResourceLoadingRequest method on an object that is not a loading request");
    }
    m.objc.host_mut::<RequestData>(r).expect("loading request")
}

fn info(m: &mut Machine, i: Id) -> &mut InfoData {
    if m.objc.host::<InfoData>(i).is_none() {
        m.crash("AVAssetResourceLoadingContentInformationRequest method on an object that is not a content information request");
    }
    m.objc.host_mut::<InfoData>(i).expect("content information request")
}

fn data_request(m: &mut Machine, d: Id) -> &mut DataRequestData {
    if m.objc.host::<DataRequestData>(d).is_none() {
        m.crash("AVAssetResourceLoadingDataRequest method on an object that is not a data request");
    }
    m.objc.host_mut::<DataRequestData>(d).expect("data request")
}

pub fn handles_scheme(scheme: &str) -> bool {
    !matches!(scheme.to_ascii_lowercase().as_str(), "file" | "http" | "https")
}

pub fn fetch(m: &mut Machine, l: Id, url: Id) -> Fetch {
    let (delegate, queue) = {
        let d = loader(m, l);
        match std::mem::take(&mut d.phase) {
            Phase::Idle => (d.delegate, d.queue),
            Phase::Loading => {
                d.phase = Phase::Loading;
                return Fetch::Pending;
            }
            Phase::Finished(r) => {
                d.phase = Phase::Consumed;
                return Fetch::Done(r);
            }
            Phase::Consumed => {
                d.phase = Phase::Consumed;
                return Fetch::Unhandled;
            }
        }
    };
    if delegate == NIL || queue == 0 || !objc::responds_to(m, delegate, DELEGATE_SEL) {
        return Fetch::Unhandled;
    }
    let url_request = objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[url]);
    let url_request = objc::retain(m, url_request);
    let info_obj = alloc_object(m, objc::class_named(m, "AVAssetResourceLoadingContentInformationRequest"));
    m.objc.set_host(info_obj, InfoData { content_type: NIL, length: 0, byte_range: false });
    let data_obj = alloc_object(m, objc::class_named(m, "AVAssetResourceLoadingDataRequest"));
    m.objc.set_host(data_obj, DataRequestData { offset: 0, length: WHOLE_RESOURCE, to_end: true, bytes: Vec::new() });
    let r = alloc_object(m, objc::class_named(m, "AVAssetResourceLoadingRequest"));
    m.objc.set_host(r, RequestData { loader: l, url_request, info: info_obj, data: data_obj, finished: false, cancelled: false });
    let d = loader(m, l);
    d.request = r;
    d.phase = Phase::Loading;
    if m.fw.resourceloader.ask_fn == 0 {
        m.fw.resourceloader.ask_fn = crate::dyld::host_fn_trampoline(m, "<AVAssetResourceLoader delegate request>", ask_delegate);
    }
    let f = m.fw.resourceloader.ask_fn;
    objc::retain(m, r);
    crate::libc::dispatch::async_function(m, queue, f, r);
    Fetch::Pending
}

fn ask_delegate(m: &mut Machine) {
    let (r,): (Id,) = m.args();
    let (l, finished) = {
        let d = request(m, r);
        (d.loader, d.finished || d.cancelled)
    };
    let delegate = if l == NIL { NIL } else { loader(m, l).delegate };
    if !finished && delegate != NIL {
        let waits = msg(m, delegate, DELEGATE_SEL, &[l, r]) & 0xff != 0;
        if !waits && !request(m, r).finished {
            finish(m, r, Err("Cannot Open".into()));
        }
    }
    objc::release(m, r);
}

fn finish(m: &mut Machine, r: Id, result: Result<Vec<u8>, String>) {
    let l = {
        let d = request(m, r);
        d.finished = true;
        d.loader
    };
    if l == NIL {
        return;
    }
    let asset = {
        let d = loader(m, l);
        d.phase = Phase::Finished(result);
        d.asset
    };
    super::avplayback::resource_loaded(m, asset);
}

fn set_delegate(m: &mut Machine) {
    let (this, _sel, delegate, queue): (Id, Sel, Id, GuestPtr) = m.args();
    if delegate != NIL && queue == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "*** -[AVAssetResourceLoader setDelegate:queue:] delegate queue must not be NULL when a delegate is set");
    }
    if queue != 0 {
        crate::libc::dispatch::retain_obj(m, queue);
    }
    let d = loader(m, this);
    d.delegate = delegate;
    let old = std::mem::replace(&mut d.queue, queue);
    if old != 0 {
        crate::libc::dispatch::release_obj(m, old);
    }
}

fn delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = loader(m, this).delegate;
    m.ret_u32(r);
}

fn delegate_queue(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = loader(m, this).queue;
    m.ret_u32(r);
}

fn loader_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((queue, r)) = m.objc.host::<LoaderData>(this).map(|d| (d.queue, d.request)) {
        if queue != 0 {
            crate::libc::dispatch::release_obj(m, queue);
        }
        if let Some(d) = m.objc.host_mut::<RequestData>(r) {
            d.loader = NIL;
            d.cancelled = !d.finished;
        }
        objc::release(m, r);
    }
    objc::free_object(m, this);
}

fn request_url_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).url_request;
    m.ret_u32(r);
}

fn request_info(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).info;
    m.ret_u32(r);
}

fn request_data(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).data;
    m.ret_u32(r);
}

fn request_finished(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).finished;
    m.ret_bool(r);
}

fn request_cancelled(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = request(m, this).cancelled;
    m.ret_bool(r);
}

fn check_open(m: &mut Machine, r: Id, sel: &str) {
    if request(m, r).finished {
        objc::raise_exception(m, "NSInternalInconsistencyException", &format!("*** -[AVAssetResourceLoadingRequest {sel}] Cannot finish a request that has already finished"));
    }
}

fn request_finish(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    check_open(m, this, "finishLoading");
    let d = request(m, this).data;
    let bytes = std::mem::take(&mut data_request(m, d).bytes);
    finish(m, this, Ok(bytes));
}

fn request_finish_with_error(m: &mut Machine) {
    let (this, _sel, error): (Id, Sel, Id) = m.args();
    check_open(m, this, "finishLoadingWithError:");
    let desc = if error == NIL { NIL } else { msg(m, error, "localizedDescription", &[]) };
    let text = if desc == NIL { "Cannot Open".to_string() } else { crate::foundation::string::to_rust(m, desc) };
    finish(m, this, Err(text));
}

fn request_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<RequestData>(this).map(|d| [d.url_request, d.info, d.data]) {
        crate::foundation::util::release_all(m, &d);
    }
    objc::free_object(m, this);
}

fn info_content_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = info(m, this).content_type;
    m.ret_u32(r);
}

fn info_set_content_type(m: &mut Machine) {
    let (this, _sel, t): (Id, Sel, Id) = m.args();
    let t = if t == NIL { NIL } else { msg(m, t, "copy", &[]) };
    let old = std::mem::replace(&mut info(m, this).content_type, t);
    objc::release(m, old);
}

fn info_content_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = info(m, this).length;
    m.ret_u64(r as u64);
}

fn info_set_content_length(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, i64) = m.args();
    info(m, this).length = v;
}

fn info_byte_range(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = info(m, this).byte_range;
    m.ret_bool(r);
}

fn info_set_byte_range(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, bool) = m.args();
    info(m, this).byte_range = v;
}

fn info_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(t) = m.objc.host::<InfoData>(this).map(|d| d.content_type) {
        objc::release(m, t);
    }
    objc::free_object(m, this);
}

fn data_offset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data_request(m, this).offset;
    m.ret_u64(r as u64);
}

fn data_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data_request(m, this).length;
    m.ret_i32(r);
}

fn data_to_end(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = data_request(m, this).to_end;
    m.ret_bool(r);
}

fn data_current_offset(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let d = data_request(m, this);
    let r = d.offset + d.bytes.len() as i64;
    m.ret_u64(r as u64);
}

fn data_respond(m: &mut Machine) {
    let (this, _sel, data): (Id, Sel, Id) = m.args();
    if data == NIL {
        return;
    }
    let bytes = crate::foundation::data::bytes_of(m, data);
    data_request(m, this).bytes.extend_from_slice(&bytes);
}

fn data_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "AVAssetResourceLoader",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[("setDelegate:queue:", set_delegate), ("delegate", delegate), ("delegateQueue", delegate_queue), ("dealloc", loader_dealloc)],
    },
    ClassTemplate {
        name: "AVAssetResourceLoadingRequest",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("request", request_url_request),
            ("contentInformationRequest", request_info),
            ("dataRequest", request_data),
            ("isFinished", request_finished),
            ("isCancelled", request_cancelled),
            ("finishLoading", request_finish),
            ("finishLoadingWithError:", request_finish_with_error),
            ("dealloc", request_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetResourceLoadingContentInformationRequest",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("contentType", info_content_type),
            ("setContentType:", info_set_content_type),
            ("contentLength", info_content_length),
            ("setContentLength:", info_set_content_length),
            ("isByteRangeAccessSupported", info_byte_range),
            ("setByteRangeAccessSupported:", info_set_byte_range),
            ("dealloc", info_dealloc),
        ],
    },
    ClassTemplate {
        name: "AVAssetResourceLoadingDataRequest",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("requestedOffset", data_offset),
            ("requestedLength", data_length),
            ("requestsAllDataToEndOfResource", data_to_end),
            ("currentOffset", data_current_offset),
            ("respondWithData:", data_respond),
            ("dealloc", data_dealloc),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testbench::Bench;

    fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as i64).to_be_bytes());
        out.extend_from_slice(body);
    }

    fn caf() -> Vec<u8> {
        let mut file = b"caff".to_vec();
        file.extend_from_slice(&[0, 1, 0, 0]);
        let mut desc = 8000f64.to_be_bytes().to_vec();
        desc.extend_from_slice(b"lpcm");
        for v in [2u32, 4, 1, 2, 16] {
            desc.extend_from_slice(&v.to_be_bytes());
        }
        chunk(&mut file, b"desc", &desc);
        let mut data = vec![0, 0, 0, 0];
        for _ in 0..8000 {
            data.extend_from_slice(&[0, 0x10, 0, 0xf0]);
        }
        chunk(&mut file, b"data", &data);
        file
    }

    fn answer(m: &mut Machine) {
        let (_this, _sel, _loader, r): (Id, Sel, Id, Id) = m.args();
        let info = msg(m, r, "contentInformationRequest", &[]);
        msg(m, info, "setByteRangeAccessSupported:", &[1]);
        let data = msg(m, r, "dataRequest", &[]);
        assert_eq!(msg(m, data, "requestsAllDataToEndOfResource", &[]) & 0xff, 1);
        let bytes = caf();
        let (head, tail) = bytes.split_at(100);
        for part in [head, tail] {
            let d = crate::foundation::data::new_data(m, part);
            msg(m, data, "respondWithData:", &[d]);
            objc::release(m, d);
        }
        assert_eq!(msg(m, data, "currentOffset", &[]) as usize, bytes.len());
        msg(m, r, "finishLoading", &[]);
        m.ret_bool(true);
    }

    #[test]
    fn delegate_supplies_the_media_of_a_custom_scheme_asset() {
        let mut b = Bench::new();
        let base = b.cstr("NSObject");
        let base = b.call_u32("_objc_getClass", &[base]);
        let name = b.cstr("BenchLoaderDelegate");
        let cls = b.call_u32("_objc_allocateClassPair", &[base, name, 0]);
        let sel_name = b.cstr(DELEGATE_SEL);
        let sel = b.call_u32("_sel_registerName", &[sel_name]);
        let imp = crate::dyld::host_fn_trampoline(&mut b.m, "test.loader_answer", answer);
        let types = b.cstr("c16@0:4@8@12");
        b.call_u32("_class_addMethod", &[cls, sel, imp, types]);
        b.call_u32("_objc_registerClassPair", &[cls]);
        let delegate = b.msg(cls, "new", &[]);
        let s = b.string("custom-scheme://host/sound.caf");
        let url = b.class_msg("NSURL", "URLWithString:", &[s]);
        let asset = b.class_msg("AVURLAsset", "URLAssetWithURL:options:", &[url, NIL]);
        let loader = b.msg(asset, "resourceLoader", &[]);
        assert_eq!(b.msg(asset, "resourceLoader", &[]), loader);
        let q = crate::libc::dispatch::main_queue(&mut b.m);
        b.msg(loader, "setDelegate:queue:", &[delegate, q]);
        assert_eq!(b.msg(loader, "delegate", &[]), delegate);
        let key = b.string("duration");
        assert_eq!(b.msg(asset, "statusOfValueForKey:error:", &[key, 0]), 1);
        crate::foundation::runloop::run_due(&mut b.m);
        assert_eq!(b.msg(asset, "statusOfValueForKey:error:", &[key, 0]), 2);
        let tracks = b.msg(asset, "tracks", &[]);
        assert_eq!(b.msg(tracks, "count", &[]), 1);
    }

    #[test]
    fn standard_schemes_are_not_handed_to_the_delegate() {
        assert!(handles_scheme("custom-scheme"));
        assert!(!handles_scheme("HTTPS"));
        assert!(!handles_scheme("file"));
    }
}

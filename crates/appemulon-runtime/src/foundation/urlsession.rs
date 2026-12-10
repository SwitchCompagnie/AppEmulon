use crate::objc::{self, alloc_object, autorelease, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

pub(super) const STATE_RUNNING: u32 = 0;
pub(super) const STATE_SUSPENDED: u32 = 1;
pub(super) const STATE_CANCELING: u32 = 2;
pub(super) const STATE_COMPLETED: u32 = 3;
const KIND_DATA: u32 = 0;
const KIND_DOWNLOAD: u32 = 1;
const KIND_UPLOAD: u32 = 2;
pub(super) const KIND_STREAM: u32 = 3;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct ConfigData {
    identifier: Id,
    timeout_request: f64,
    timeout_resource: f64,
    headers: Id,
    cellular: bool,
    cache_policy: u32,
    max_conns: u32,
    cache: Id,
    cookies: Id,
    set_cookies: bool,
    cookie_policy: u32,
    pipelining: bool,
    discretionary: bool,
    protocols: Id,
    launch_events: bool,
    service_type: u32,
    container: Id,
    proxy: Id,
    #[serde(default)]
    credentials: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct SessionData {
    config: Id,
    pub(super) delegate: Id,
    pub(super) queue: Id,
    next_task: u32,
    invalidated: bool,
    tasks: Vec<Id>,
    #[serde(default)]
    description: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct TaskData {
    pub(super) session: Id,
    request: Id,
    handler: GuestPtr,
    id: u32,
    pub(super) state: u32,
    pub(super) error: Id,
    description: Id,
    scheduled: bool,
    response: Id,
    body: Vec<u8>,
    pub(super) received: u64,
    expected: i64,
    #[serde(default)]
    streamed: bool,
    #[serde(default)]
    prefix: Vec<u8>,
    #[serde(default)]
    pub(super) stream: Option<Box<super::urlstream::StreamState>>,
}

fn config(m: &Machine, this: Id) -> ConfigData {
    match m.objc.host::<ConfigData>(this) {
        Some(c) => *c,
        None => m.crash(&format!("{this:#x} is not an NSURLSessionConfiguration")),
    }
}

fn config_mut(m: &mut Machine, this: Id) -> &mut ConfigData {
    if m.objc.host::<ConfigData>(this).is_none() {
        m.crash(&format!("{this:#x} is not an NSURLSessionConfiguration"));
    }
    m.objc.host_mut::<ConfigData>(this).expect("configuration")
}

fn retain_config_objects(m: &mut Machine, c: &ConfigData) {
    for o in [c.identifier, c.headers, c.cache, c.cookies, c.protocols, c.container, c.proxy, c.credentials] {
        objc::retain(m, o);
    }
}

fn new_config(m: &mut Machine, cls: Class, identifier: Id, ephemeral: bool) -> Id {
    let cache = if ephemeral { NIL } else { objc::msg_class(m, "NSURLCache", "sharedURLCache", &[]) };
    let cookies = if ephemeral { NIL } else { objc::msg_class(m, "NSHTTPCookieStorage", "sharedHTTPCookieStorage", &[]) };
    let credentials = if ephemeral { NIL } else { objc::msg_class(m, "NSURLCredentialStorage", "sharedCredentialStorage", &[]) };
    let identifier = if identifier == NIL { NIL } else { msg(m, identifier, "copy", &[]) };
    let c = ConfigData {
        identifier,
        timeout_request: 60.0,
        timeout_resource: 604800.0,
        headers: NIL,
        cellular: true,
        cache_policy: 0,
        max_conns: 4,
        cache: objc::retain(m, cache),
        cookies: objc::retain(m, cookies),
        set_cookies: true,
        cookie_policy: 2,
        pipelining: false,
        discretionary: false,
        protocols: NIL,
        launch_events: true,
        service_type: 0,
        container: NIL,
        proxy: NIL,
        credentials: objc::retain(m, credentials),
    };
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    autorelease(m, o)
}

fn config_default(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = new_config(m, cls, NIL, false);
    m.ret_u32(r);
}

fn config_ephemeral(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    let r = new_config(m, cls, NIL, true);
    m.ret_u32(r);
}

fn config_background(m: &mut Machine) {
    let (cls, _sel, identifier): (Class, Sel, Id) = m.args();
    let r = new_config(m, cls, identifier, false);
    m.ret_u32(r);
}

fn config_copy(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, GuestPtr) = m.args();
    let c = config(m, this);
    retain_config_objects(m, &c);
    let cls = objc::isa(m, this);
    let o = alloc_object(m, cls);
    m.objc.set_host(o, c);
    m.ret_u32(o);
}

fn config_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = m.objc.host::<ConfigData>(this).copied() {
        for o in [c.identifier, c.headers, c.cache, c.cookies, c.protocols, c.container, c.proxy, c.credentials] {
            objc::release(m, o);
        }
    }
    free_object(m, this);
}

macro_rules! config_object {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = config(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
            let old = std::mem::replace(&mut config_mut(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

macro_rules! config_retained {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = config(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, Id) = m.args();
            objc::retain(m, v);
            let old = std::mem::replace(&mut config_mut(m, this).$field, v);
            objc::release(m, old);
        }
    };
}

macro_rules! config_f64 {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = config(m, this).$field;
            m.ret_f64(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, f64) = m.args();
            config_mut(m, this).$field = v;
        }
    };
}

macro_rules! config_u32 {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = config(m, this).$field;
            m.ret_u32(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, u32) = m.args();
            config_mut(m, this).$field = v;
        }
    };
}

macro_rules! config_bool {
    ($get:ident, $set:ident, $field:ident) => {
        fn $get(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = config(m, this).$field;
            m.ret_bool(r);
        }
        fn $set(m: &mut Machine) {
            let (this, _sel, v): (Id, Sel, bool) = m.args();
            config_mut(m, this).$field = v;
        }
    };
}

config_object!(config_headers, config_set_headers, headers);
config_object!(config_protocols, config_set_protocols, protocols);
config_retained!(config_cache, config_set_cache, cache);
config_retained!(config_cookies, config_set_cookies, cookies);
config_retained!(config_credentials, config_set_credentials, credentials);
config_f64!(config_timeout_request, config_set_timeout_request, timeout_request);
config_f64!(config_timeout_resource, config_set_timeout_resource, timeout_resource);
config_u32!(config_cache_policy, config_set_cache_policy, cache_policy);
config_u32!(config_max_conns, config_set_max_conns, max_conns);
config_u32!(config_cookie_policy, config_set_cookie_policy, cookie_policy);
config_bool!(config_cellular, config_set_cellular, cellular);
config_bool!(config_set_cookies_flag, config_set_set_cookies_flag, set_cookies);
config_bool!(config_pipelining, config_set_pipelining, pipelining);
config_bool!(config_discretionary, config_set_discretionary, discretionary);
config_bool!(config_launch_events, config_set_launch_events, launch_events);
config_u32!(config_service_type, config_set_service_type, service_type);
config_object!(config_container, config_set_container, container);
config_object!(config_proxy, config_set_proxy, proxy);

fn config_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = config(m, this).identifier;
    m.ret_u32(r);
}

pub(super) fn session(m: &Machine, this: Id) -> &SessionData {
    match m.objc.host::<SessionData>(this) {
        Some(s) => s,
        None => m.crash(&format!("{this:#x} is not an NSURLSession")),
    }
}

fn new_session(m: &mut Machine, cls: Class, cfg: Id, delegate: Id, queue: Id) -> Id {
    let cfg = if cfg == NIL { NIL } else { msg(m, cfg, "copy", &[]) };
    let delegate = objc::retain(m, delegate);
    let queue = if queue == NIL { private_queue(m) } else { objc::retain(m, queue) };
    let o = alloc_object(m, cls);
    m.objc.set_host(o, SessionData { config: cfg, delegate, queue, next_task: 1, invalidated: false, tasks: Vec::new(), description: NIL });
    o
}

fn private_queue(m: &mut Machine) -> Id {
    let q = objc::msg_class(m, "NSOperationQueue", "new", &[]);
    msg(m, q, "setMaxConcurrentOperationCount:", &[1]);
    q
}

fn session_shared(m: &mut Machine) {
    let (cls, _sel): (Class, Sel) = m.args();
    if m.fw.foundation.shared_url_session == NIL {
        let ccls = objc::class_named(m, "NSURLSessionConfiguration");
        let cfg = new_config(m, ccls, NIL, false);
        let o = new_session(m, cls, cfg, NIL, NIL);
        m.fw.foundation.shared_url_session = o;
    }
    let r = m.fw.foundation.shared_url_session;
    m.ret_u32(r);
}

fn session_with_config(m: &mut Machine) {
    let (cls, _sel, cfg): (Class, Sel, Id) = m.args();
    let o = new_session(m, cls, cfg, NIL, NIL);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn session_with_config_delegate(m: &mut Machine) {
    let (cls, _sel, cfg, delegate, queue): (Class, Sel, Id, Id, Id) = m.args();
    let o = new_session(m, cls, cfg, delegate, queue);
    let r = autorelease(m, o);
    m.ret_u32(r);
}

fn session_configuration(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let c = session(m, this).config;
    let r = if c == NIL { NIL } else { msg(m, c, "copy", &[]) };
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn session_delegate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).delegate;
    m.ret_u32(r);
}

fn session_queue(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).queue;
    m.ret_u32(r);
}

fn session_get_tasks(m: &mut Machine) {
    let (this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let (tasks, queue) = {
        let s = session(m, this);
        (s.tasks.clone(), s.queue)
    };
    let mut groups: [Vec<Id>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let upload = objc::class_named(m, "NSURLSessionUploadTask");
    let download = objc::class_named(m, "NSURLSessionDownloadTask");
    for t in tasks {
        if task(m, t).state == STATE_COMPLETED {
            continue;
        }
        let cls = objc::isa(m, t);
        let g = if m.objc.is_subclass(cls, upload) {
            1
        } else if m.objc.is_subclass(cls, download) {
            2
        } else {
            0
        };
        groups[g].push(t);
    }
    let mut arrays = Vec::new();
    for g in &groups {
        arrays.push(super::array::new_array_autoreleased(m, g));
    }
    super::ops::enqueue_block_call(m, queue, handler, &arrays, &arrays);
}

fn session_invalidate(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if this == m.fw.foundation.shared_url_session {
        return;
    }
    let delegate = match m.objc.host_mut::<SessionData>(this) {
        Some(s) if !s.invalidated => {
            s.invalidated = true;
            std::mem::replace(&mut s.delegate, NIL)
        }
        _ => return,
    };
    if delegate != NIL {
        if objc::responds_to(m, delegate, "URLSession:didBecomeInvalidWithError:") {
            msg(m, delegate, "URLSession:didBecomeInvalidWithError:", &[this, NIL]);
        }
        objc::release(m, delegate);
    }
}

fn session_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = session(m, this).description;
    m.ret_u32(r);
}

fn session_set_description(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    session(m, this);
    let copy = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = match m.objc.host_mut::<SessionData>(this) {
        Some(s) => std::mem::replace(&mut s.description, copy),
        None => NIL,
    };
    objc::release(m, old);
}

fn session_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((c, d, q, s)) = m.objc.host::<SessionData>(this).map(|s| (s.config, s.delegate, s.queue, s.description)) {
        objc::release(m, c);
        objc::release(m, d);
        objc::release(m, q);
        objc::release(m, s);
    }
    free_object(m, this);
}

pub(super) fn make_task(m: &mut Machine, sess: Id, request: Id, handler: GuestPtr, kind: u32) -> Id {
    if m.objc.host::<SessionData>(sess).is_some_and(|s| s.invalidated) {
        objc::raise_exception(m, "NSGenericException", "Task created in a session that has been invalidated");
    }
    let id = match m.objc.host_mut::<SessionData>(sess) {
        Some(s) => {
            s.next_task += 1;
            s.next_task - 1
        }
        None => m.crash(&format!("{sess:#x} is not an NSURLSession")),
    };
    let handler = if handler == 0 { 0 } else { crate::libc::blocks::copy_block(m, handler) };
    let cls_name = match kind {
        KIND_DOWNLOAD => "NSURLSessionDownloadTask",
        KIND_UPLOAD => "NSURLSessionUploadTask",
        KIND_STREAM => "NSURLSessionStreamTask",
        _ => "NSURLSessionDataTask",
    };
    let cls = objc::class_named(m, cls_name);
    let o = alloc_object(m, cls);
    let request = objc::retain(m, request);
    objc::retain(m, sess);
    if let Some(s) = m.objc.host_mut::<SessionData>(sess) {
        s.tasks.push(o);
    }
    m.objc.set_host(o, TaskData { session: sess, request, handler, id, state: STATE_SUSPENDED, error: NIL, description: NIL, scheduled: false, response: NIL, body: Vec::new(), received: 0, expected: -1, streamed: false, prefix: Vec::new(), stream: None });
    autorelease(m, o)
}

fn request_for_url(m: &mut Machine, url: Id) -> Id {
    objc::msg_class(m, "NSURLRequest", "requestWithURL:", &[url])
}

fn data_task_request(m: &mut Machine) {
    let (this, _sel, req): (Id, Sel, Id) = m.args();
    let r = make_task(m, this, req, 0, KIND_DATA);
    m.ret_u32(r);
}

fn data_task_request_handler(m: &mut Machine) {
    let (this, _sel, req, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let r = make_task(m, this, req, handler, KIND_DATA);
    m.ret_u32(r);
}

fn upload_request(m: &mut Machine, req: Id, body: Id) -> Id {
    let copy = objc::msg(m, req, "mutableCopy", &[]);
    objc::msg(m, copy, "setHTTPBody:", &[body]);
    autorelease(m, copy)
}

fn upload_task_request_data(m: &mut Machine) {
    let (this, _sel, req, body): (Id, Sel, Id, Id) = m.args();
    let req = upload_request(m, req, body);
    let r = make_task(m, this, req, 0, KIND_UPLOAD);
    m.ret_u32(r);
}

fn upload_task_request_data_handler(m: &mut Machine) {
    let (this, _sel, req, body, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let req = upload_request(m, req, body);
    let r = make_task(m, this, req, handler, KIND_UPLOAD);
    m.ret_u32(r);
}

fn file_body(m: &mut Machine, file: Id) -> Id {
    let d = if file == NIL { NIL } else { objc::msg_class(m, "NSData", "dataWithContentsOfURL:", &[file]) };
    if d == NIL { objc::msg_class(m, "NSData", "data", &[]) } else { d }
}

fn upload_task_request_file(m: &mut Machine) {
    let (this, _sel, req, file): (Id, Sel, Id, Id) = m.args();
    let body = file_body(m, file);
    let req = upload_request(m, req, body);
    let r = make_task(m, this, req, 0, KIND_UPLOAD);
    m.ret_u32(r);
}

fn upload_task_request_file_handler(m: &mut Machine) {
    let (this, _sel, req, file, handler): (Id, Sel, Id, Id, GuestPtr) = m.args();
    let body = file_body(m, file);
    let req = upload_request(m, req, body);
    let r = make_task(m, this, req, handler, KIND_UPLOAD);
    m.ret_u32(r);
}

fn data_task_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let req = request_for_url(m, url);
    let r = make_task(m, this, req, 0, KIND_DATA);
    m.ret_u32(r);
}

fn data_task_url_handler(m: &mut Machine) {
    let (this, _sel, url, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let req = request_for_url(m, url);
    let r = make_task(m, this, req, handler, KIND_DATA);
    m.ret_u32(r);
}

fn download_task_request(m: &mut Machine) {
    let (this, _sel, req): (Id, Sel, Id) = m.args();
    let r = make_task(m, this, req, 0, KIND_DOWNLOAD);
    m.ret_u32(r);
}

fn download_task_request_handler(m: &mut Machine) {
    let (this, _sel, req, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let r = make_task(m, this, req, handler, KIND_DOWNLOAD);
    m.ret_u32(r);
}

fn download_task_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    let req = request_for_url(m, url);
    let r = make_task(m, this, req, 0, KIND_DOWNLOAD);
    m.ret_u32(r);
}

fn download_task_url_handler(m: &mut Machine) {
    let (this, _sel, url, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let req = request_for_url(m, url);
    let r = make_task(m, this, req, handler, KIND_DOWNLOAD);
    m.ret_u32(r);
}

fn upload_streamed(m: &mut Machine) {
    let (this, _sel, req): (Id, Sel, Id) = m.args();
    let r = make_task(m, this, req, 0, KIND_UPLOAD);
    task_mut(m, r).streamed = true;
    m.ret_u32(r);
}

const RESUME_URL: &str = "NSURLSessionDownloadURL";
const RESUME_RECEIVED: &str = "NSURLSessionResumeBytesReceived";
const RESUME_TAG: &str = "NSURLSessionResumeEntityTag";
const RESUME_PATH: &str = "NSURLSessionResumeInfoLocalPath";
const RESUME_VERSION: &str = "NSURLSessionResumeInfoVersion";
const ERR_CANNOT_RESUME: i32 = -3003;

pub struct Resume {
    pub url: String,
    pub received: u64,
    pub tag: String,
    pub path: String,
}

pub fn resume_plist(r: &Resume) -> Vec<u8> {
    let mut d = plist::Dictionary::new();
    d.insert(RESUME_URL.into(), plist::Value::String(r.url.clone()));
    d.insert(RESUME_RECEIVED.into(), plist::Value::Integer((r.received as i64).into()));
    d.insert(RESUME_TAG.into(), plist::Value::String(r.tag.clone()));
    d.insert(RESUME_PATH.into(), plist::Value::String(r.path.clone()));
    d.insert(RESUME_VERSION.into(), plist::Value::Integer(1.into()));
    let mut out = Vec::new();
    let _ = plist::Value::Dictionary(d).to_writer_xml(&mut out);
    out
}

pub fn parse_resume(bytes: &[u8]) -> Option<Resume> {
    let v = plist::Value::from_reader(std::io::Cursor::new(bytes)).ok()?;
    let d = v.as_dictionary()?;
    let s = |k: &str| d.get(k).and_then(|v| v.as_string()).map(str::to_string);
    Some(Resume {
        url: s(RESUME_URL)?,
        received: d.get(RESUME_RECEIVED).and_then(|v| v.as_unsigned_integer())?,
        tag: s(RESUME_TAG).unwrap_or_default(),
        path: s(RESUME_PATH)?,
    })
}

fn validator(m: &mut Machine, resp: Id) -> Option<String> {
    if resp == NIL || !objc::responds_to(m, resp, "allHeaderFields") {
        return None;
    }
    if msg(m, resp, "statusCode", &[]) != 200 {
        return None;
    }
    let fields = msg(m, resp, "allHeaderFields", &[]);
    let entries = if fields == NIL { Vec::new() } else { super::dictionary::entries(m, fields) };
    let mut found = None;
    for want in ["etag", "last-modified"] {
        for (k, v) in &entries {
            if super::string::to_rust(m, *k).eq_ignore_ascii_case(want) {
                found = Some(super::string::to_rust(m, *v));
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    found
}

fn task_cancel_resume(m: &mut Machine) {
    let (this, _sel, handler): (Id, Sel, GuestPtr) = m.args();
    let (sess, req, resp, state, received) = {
        let t = task(m, this);
        (t.session, t.request, t.response, t.state, t.prefix.len() + t.body.len())
    };
    let method = if req == NIL { NIL } else { msg(m, req, "HTTPMethod", &[]) };
    let get = method == NIL || super::string::to_rust(m, method).eq_ignore_ascii_case("GET");
    let tag = if get && received > 0 && state != STATE_COMPLETED { validator(m, resp) } else { None };
    let data = match tag {
        Some(tag) => {
            let bytes = {
                let t = task(m, this);
                [t.prefix.as_slice(), t.body.as_slice()].concat()
            };
            m.fw.net.downloads += 1;
            let name = format!("CFNetworkDownload_{:06}.tmp", m.fw.net.downloads);
            let host = m.bundle.sandbox.join("tmp").join(&name);
            let url = msg(m, req, "URL", &[]);
            let abs = if url == NIL { NIL } else { msg(m, url, "absoluteString", &[]) };
            if abs == NIL || std::fs::write(&host, &bytes).is_err() {
                NIL
            } else {
                let path = format!("{}/tmp/{name}", m.fs.guest_home());
                let url = super::string::to_rust(m, abs);
                let plist = resume_plist(&Resume { url, received: bytes.len() as u64, tag, path });
                super::data::new_data_autoreleased(m, &plist)
            }
        }
        None => NIL,
    };
    msg(m, this, "cancel", &[]);
    if handler != 0 {
        let queue = session(m, sess).queue;
        let h = crate::libc::blocks::copy_block(m, handler);
        super::ops::enqueue_block_call(m, queue, h, &[data], &[data]);
        crate::libc::blocks::release_block(m, h);
    }
}

fn resumed_task(m: &mut Machine, this: Id, data: Id, handler: GuestPtr) -> Id {
    let bytes = if data == NIL { Vec::new() } else { super::data::bytes_of(m, data) };
    let parsed = parse_resume(&bytes).and_then(|r| {
        let host = m.fs.resolve(&r.path)?.host;
        let prefix = std::fs::read(host).ok()?;
        (prefix.len() as u64 == r.received).then_some((r, prefix))
    });
    let Some((r, prefix)) = parsed else {
        let url = super::string::new_autoreleased(m, "");
        let url = objc::msg_class(m, "NSURL", "URLWithString:", &[url]);
        let req = request_for_url(m, url);
        let t = make_task(m, this, req, handler, KIND_DOWNLOAD);
        let e = super::error::new_error(m, "NSURLErrorDomain", ERR_CANNOT_RESUME, "The operation couldn’t be completed. (NSURLErrorDomain error -3003.)");
        task_mut(m, t).error = objc::retain(m, e);
        return t;
    };
    let s = super::string::new_autoreleased(m, &r.url);
    let url = objc::msg_class(m, "NSURL", "URLWithString:", &[s]);
    let req = objc::msg_class(m, "NSMutableURLRequest", "requestWithURL:", &[url]);
    let range = super::string::new_autoreleased(m, &format!("bytes={}-", r.received));
    let k = super::string::new_autoreleased(m, "Range");
    msg(m, req, "setValue:forHTTPHeaderField:", &[range, k]);
    if !r.tag.is_empty() {
        let tag = super::string::new_autoreleased(m, &r.tag);
        let k = super::string::new_autoreleased(m, "If-Range");
        msg(m, req, "setValue:forHTTPHeaderField:", &[tag, k]);
    }
    let t = make_task(m, this, req, handler, KIND_DOWNLOAD);
    task_mut(m, t).prefix = prefix;
    t
}

fn download_task_resume_data(m: &mut Machine) {
    let (this, _sel, data): (Id, Sel, Id) = m.args();
    let r = resumed_task(m, this, data, 0);
    m.ret_u32(r);
}

fn download_task_resume_data_handler(m: &mut Machine) {
    let (this, _sel, data, handler): (Id, Sel, Id, GuestPtr) = m.args();
    let r = resumed_task(m, this, data, handler);
    m.ret_u32(r);
}

fn stream_invoke(m: &mut Machine) {
    let (block, stream): (GuestPtr, Id) = m.args();
    let t = m.mem().read_u32(block + 20);
    if m.objc.host::<TaskData>(t).is_none_or(|d| d.state != STATE_RUNNING) {
        return;
    }
    let req = task(m, t).request;
    let copy = msg(m, req, "mutableCopy", &[]);
    msg(m, copy, "setHTTPBodyStream:", &[stream]);
    let old = std::mem::replace(&mut task_mut(m, t).request, copy);
    objc::release(m, old);
    crate::net::urlconn::start_task(m, t, copy);
}

fn stream_block(m: &mut Machine, t: Id) -> GuestPtr {
    if m.fw.net.stream_provider == 0 {
        m.fw.net.stream_provider = crate::dyld::host_fn_trampoline(m, "<NSURLSession body stream provider>", stream_invoke);
    }
    let invoke = m.fw.net.stream_provider;
    let desc = m.heap.alloc(8);
    m.mem_mut().write_u32(desc, 0);
    m.mem_mut().write_u32(desc + 4, 24);
    let b = m.heap.alloc(24);
    let cls = objc::class_named(m, "__NSGlobalBlock__");
    let words = [cls, 1 << 28, 0, invoke, desc, t];
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(b + i as u32 * 4, *w);
    }
    m.fw.net.blocks.push(b);
    m.fw.net.blocks.push(desc);
    b
}

fn needs_body_stream(m: &mut Machine, this: Id) -> bool {
    let (streamed, req, sess) = {
        let t = task(m, this);
        (t.streamed, t.request, t.session)
    };
    if !streamed || req == NIL || msg(m, req, "HTTPBodyStream", &[]) != NIL {
        return false;
    }
    let delegate = session(m, sess).delegate;
    if delegate == NIL || !objc::responds_to(m, delegate, "URLSession:task:needNewBodyStream:") {
        return false;
    }
    let b = stream_block(m, this);
    msg(m, delegate, "URLSession:task:needNewBodyStream:", &[sess, this, b]);
    true
}

pub(super) fn task(m: &Machine, this: Id) -> &TaskData {
    match m.objc.host::<TaskData>(this) {
        Some(t) => t,
        None => m.crash(&format!("{this:#x} is not an NSURLSessionTask")),
    }
}

pub(super) fn task_mut(m: &mut Machine, this: Id) -> &mut TaskData {
    if m.objc.host::<TaskData>(this).is_none() {
        m.crash(&format!("{this:#x} is not an NSURLSessionTask"));
    }
    m.objc.host_mut::<TaskData>(this).expect("task")
}

fn schedule_completion(m: &mut Machine, this: Id) {
    if task(m, this).scheduled {
        return;
    }
    task_mut(m, this).scheduled = true;
    let s = objc::sel(m, "_appemulonCompleteTask:");
    crate::foundation::runloop::schedule_perform_on(m, 0, this, s, NIL, 0.0);
}

fn task_resume(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if task(m, this).state != STATE_SUSPENDED {
        return;
    }
    task_mut(m, this).state = STATE_RUNNING;
    if task(m, this).error != NIL {
        schedule_completion(m, this);
        return;
    }
    let req = task(m, this).request;
    if crate::net::loads(m, req) {
        if !crate::net::urlconn::is_active(m, this) {
            if needs_body_stream(m, this) {
                return;
            }
            crate::net::urlconn::start_task(m, this, req);
        }
        return;
    }
    schedule_completion(m, this);
}

fn task_suspend(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if task(m, this).state == STATE_RUNNING && !task(m, this).scheduled {
        task_mut(m, this).state = STATE_SUSPENDED;
    }
}

fn task_cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let st = task(m, this).state;
    if st == STATE_COMPLETED || st == STATE_CANCELING {
        return;
    }
    task_mut(m, this).state = STATE_CANCELING;
    crate::net::urlconn::cancel(m, this);
    schedule_completion(m, this);
}

fn task_complete(m: &mut Machine) {
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    let (sess, handler, cancelled, preset) = {
        let t = task(m, this);
        (t.session, t.handler, t.state == STATE_CANCELING, t.error)
    };
    let err = if preset != NIL {
        preset
    } else if cancelled {
        let e = super::error::new_error(m, "NSURLErrorDomain", -999, "cancelled");
        objc::retain(m, e)
    } else {
        let e = super::error::new_error(m, "NSURLErrorDomain", -1009, "The Internet connection appears to be offline.");
        objc::retain(m, e)
    };
    {
        let t = task_mut(m, this);
        t.state = STATE_COMPLETED;
        t.error = err;
    }
    let (delegate, queue) = {
        let s = session(m, sess);
        (s.delegate, s.queue)
    };
    if handler != 0 {
        super::ops::enqueue_block_call(m, queue, handler, &[NIL, NIL, err], &[err]);
    } else if delegate != NIL && objc::responds_to(m, delegate, "URLSession:task:didCompleteWithError:") {
        msg(m, delegate, "URLSession:task:didCompleteWithError:", &[sess, this, err]);
    }
}

fn task_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).state;
    m.ret_u32(r);
}

fn task_identifier(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).id;
    m.ret_u32(r);
}

fn task_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).request;
    m.ret_u32(r);
}

fn task_response(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).response;
    m.ret_u32(r);
}

fn task_received(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).received;
    m.ret_u64(r);
}

fn task_expected(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).expected;
    m.ret_u64(r as u64);
}

fn disposition_invoke(m: &mut Machine) {
    let (block, disposition): (GuestPtr, u32) = m.args();
    let t = m.mem().read_u32(block + 20);
    if disposition == 0 && m.objc.host::<TaskData>(t).is_some() {
        msg(m, t, "cancel", &[]);
    }
}

fn disposition_block(m: &mut Machine, t: Id) -> GuestPtr {
    if m.fw.net.disposition == 0 {
        m.fw.net.disposition = crate::dyld::host_fn_trampoline(m, "<NSURLSession response disposition>", disposition_invoke);
    }
    let invoke = m.fw.net.disposition;
    let desc = m.heap.alloc(8);
    m.mem_mut().write_u32(desc, 0);
    m.mem_mut().write_u32(desc + 4, 24);
    let b = m.heap.alloc(24);
    let cls = objc::class_named(m, "__NSGlobalBlock__");
    let words = [cls, 1 << 28, 0, invoke, desc, t];
    for (i, w) in words.iter().enumerate() {
        m.mem_mut().write_u32(b + i as u32 * 4, *w);
    }
    m.fw.net.blocks.push(b);
    m.fw.net.blocks.push(desc);
    b
}

fn download_location(m: &mut Machine, body: &[u8]) -> Id {
    m.fw.net.downloads += 1;
    let name = format!("CFNetworkDownload_{:06}.tmp", m.fw.net.downloads);
    let host = m.bundle.sandbox.join("tmp").join(&name);
    if std::fs::write(&host, body).is_err() {
        return NIL;
    }
    let guest = format!("{}/tmp/{name}", m.fs.guest_home());
    let p = super::string::new_autoreleased(m, &guest);
    objc::msg_class(m, "NSURL", "fileURLWithPath:", &[p])
}

fn task_net_events(m: &mut Machine) {
    use crate::net::http::Event;
    let (this, _sel, _arg): (Id, Sel, Id) = m.args();
    if !crate::net::urlconn::begin_delivery(m, this) {
        return;
    }
    objc::retain(m, this);
    let kind = if objc::is_kind_of(m, this, "NSURLSessionDownloadTask") { KIND_DOWNLOAD } else { KIND_DATA };
    loop {
        let (sess, handler, state) = {
            let t = task(m, this);
            (t.session, t.handler, t.state)
        };
        if state == STATE_CANCELING || state == STATE_COMPLETED {
            break;
        }
        let (delegate, queue) = {
            let s = session(m, sess);
            (s.delegate, s.queue)
        };
        let Some(ev) = crate::net::urlconn::next_event(m, this) else { break };
        match ev {
            Event::Redirect { head, .. } => crate::net::urlconn::store_cookies(m, &head),
            Event::Challenge(_) => {}
            Event::Response(head) => {
                crate::net::urlconn::store_cookies(m, &head);
                let resp = crate::net::urlconn::response_object(m, &head);
                let old = std::mem::replace(&mut task_mut(m, this).response, resp);
                objc::release(m, old);
                task_mut(m, this).expected = head.length;
                if head.status != 206 {
                    task_mut(m, this).prefix.clear();
                }
                if handler == 0 && kind == KIND_DATA && delegate != NIL && objc::responds_to(m, delegate, "URLSession:dataTask:didReceiveResponse:completionHandler:") {
                    let b = disposition_block(m, this);
                    msg(m, delegate, "URLSession:dataTask:didReceiveResponse:completionHandler:", &[sess, this, resp, b]);
                }
            }
            Event::Data(mut bytes) => {
                crate::net::urlconn::more_data(m, this, &mut bytes);
                task_mut(m, this).received += bytes.len() as u64;
                if handler != 0 || kind == KIND_DOWNLOAD {
                    task_mut(m, this).body.extend_from_slice(&bytes);
                    if handler == 0 && delegate != NIL && objc::responds_to(m, delegate, "URLSession:downloadTask:didWriteData:totalBytesWritten:totalBytesExpectedToWrite:") {
                        let total = task(m, this).received;
                        let expected = task(m, this).expected;
                        let n = bytes.len() as u64;
                        msg(m, delegate, "URLSession:downloadTask:didWriteData:totalBytesWritten:totalBytesExpectedToWrite:", &[sess, this, n as u32, (n >> 32) as u32, total as u32, (total >> 32) as u32, expected as u32, (expected >> 32) as u32]);
                    }
                } else if delegate != NIL && objc::responds_to(m, delegate, "URLSession:dataTask:didReceiveData:") {
                    let d = super::data::new_data_autoreleased(m, &bytes);
                    msg(m, delegate, "URLSession:dataTask:didReceiveData:", &[sess, this, d]);
                }
            }
            Event::Finished | Event::Failed(_) => {
                let err = match &ev {
                    Event::Failed(f) => crate::net::urlconn::error_object(m, f),
                    _ => NIL,
                };
                crate::net::urlconn::end_delivery(m, this);
                let err = objc::retain(m, err);
                let resp = {
                    let t = task_mut(m, this);
                    t.state = STATE_COMPLETED;
                    t.error = err;
                    t.response
                };
                let body = {
                    let t = task_mut(m, this);
                    let mut all = std::mem::take(&mut t.prefix);
                    all.append(&mut t.body);
                    all
                };
                if kind == KIND_DOWNLOAD {
                    let loc = if err == NIL { download_location(m, &body) } else { NIL };
                    if handler != 0 {
                        super::ops::enqueue_block_call(m, queue, handler, &[loc, resp, err], &[loc, resp, err]);
                    } else if delegate != NIL {
                        if loc != NIL && objc::responds_to(m, delegate, "URLSession:downloadTask:didFinishDownloadingToURL:") {
                            msg(m, delegate, "URLSession:downloadTask:didFinishDownloadingToURL:", &[sess, this, loc]);
                        }
                        if objc::responds_to(m, delegate, "URLSession:task:didCompleteWithError:") {
                            msg(m, delegate, "URLSession:task:didCompleteWithError:", &[sess, this, err]);
                        }
                    }
                } else if handler != 0 {
                    let d = if err == NIL { super::data::new_data_autoreleased(m, &body) } else { NIL };
                    super::ops::enqueue_block_call(m, queue, handler, &[d, resp, err], &[d, resp, err]);
                } else if delegate != NIL && objc::responds_to(m, delegate, "URLSession:task:didCompleteWithError:") {
                    msg(m, delegate, "URLSession:task:didCompleteWithError:", &[sess, this, err]);
                }
                break;
            }
        }
    }
    objc::release(m, this);
}

fn task_error(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).error;
    m.ret_u32(r);
}

fn task_zero_count(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    task(m, this);
    m.ret_u64(0);
}

fn task_description(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = task(m, this).description;
    m.ret_u32(r);
}

fn task_set_description(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, Id) = m.args();
    let v = if v == NIL { NIL } else { msg(m, v, "copy", &[]) };
    let old = std::mem::replace(&mut task_mut(m, this).description, v);
    objc::release(m, old);
}

fn task_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(s) = m.objc.host_mut::<TaskData>(this).and_then(|t| t.stream.take()) {
        super::urlstream::release_stream(m, *s);
    }
    if let Some((s, r, h, e, d, resp)) = m.objc.host::<TaskData>(this).map(|t| (t.session, t.request, t.handler, t.error, t.description, t.response)) {
        if let Some(sd) = m.objc.host_mut::<SessionData>(s) {
            sd.tasks.retain(|t| *t != this);
        }
        if h != 0 {
            crate::libc::blocks::release_block(m, h);
        }
        objc::release(m, resp);
        objc::release(m, r);
        objc::release(m, e);
        objc::release(m, d);
        objc::release(m, s);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSURLSessionConfiguration",
        superclass: Some("NSObject"),
        class_methods: &[
            ("defaultSessionConfiguration", config_default),
            ("ephemeralSessionConfiguration", config_ephemeral),
            ("backgroundSessionConfiguration:", config_background),
            ("backgroundSessionConfigurationWithIdentifier:", config_background),
        ],
        instance_methods: &[
            ("copyWithZone:", config_copy),
            ("identifier", config_identifier),
            ("HTTPAdditionalHeaders", config_headers),
            ("setHTTPAdditionalHeaders:", config_set_headers),
            ("protocolClasses", config_protocols),
            ("setProtocolClasses:", config_set_protocols),
            ("URLCache", config_cache),
            ("setURLCache:", config_set_cache),
            ("HTTPCookieStorage", config_cookies),
            ("setHTTPCookieStorage:", config_set_cookies),
            ("URLCredentialStorage", config_credentials),
            ("setURLCredentialStorage:", config_set_credentials),
            ("timeoutIntervalForRequest", config_timeout_request),
            ("setTimeoutIntervalForRequest:", config_set_timeout_request),
            ("timeoutIntervalForResource", config_timeout_resource),
            ("setTimeoutIntervalForResource:", config_set_timeout_resource),
            ("requestCachePolicy", config_cache_policy),
            ("setRequestCachePolicy:", config_set_cache_policy),
            ("HTTPMaximumConnectionsPerHost", config_max_conns),
            ("setHTTPMaximumConnectionsPerHost:", config_set_max_conns),
            ("HTTPCookieAcceptPolicy", config_cookie_policy),
            ("setHTTPCookieAcceptPolicy:", config_set_cookie_policy),
            ("allowsCellularAccess", config_cellular),
            ("setAllowsCellularAccess:", config_set_cellular),
            ("HTTPShouldSetCookies", config_set_cookies_flag),
            ("setHTTPShouldSetCookies:", config_set_set_cookies_flag),
            ("HTTPShouldUsePipelining", config_pipelining),
            ("setHTTPShouldUsePipelining:", config_set_pipelining),
            ("isDiscretionary", config_discretionary),
            ("setDiscretionary:", config_set_discretionary),
            ("sessionSendsLaunchEvents", config_launch_events),
            ("setSessionSendsLaunchEvents:", config_set_launch_events),
            ("networkServiceType", config_service_type),
            ("setNetworkServiceType:", config_set_service_type),
            ("sharedContainerIdentifier", config_container),
            ("setSharedContainerIdentifier:", config_set_container),
            ("connectionProxyDictionary", config_proxy),
            ("setConnectionProxyDictionary:", config_set_proxy),
            ("dealloc", config_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSURLSession",
        superclass: Some("NSObject"),
        class_methods: &[
            ("sharedSession", session_shared),
            ("sessionWithConfiguration:", session_with_config),
            ("sessionWithConfiguration:delegate:delegateQueue:", session_with_config_delegate),
        ],
        instance_methods: &[
            ("configuration", session_configuration),
            ("delegate", session_delegate),
            ("delegateQueue", session_queue),
            ("sessionDescription", session_description),
            ("setSessionDescription:", session_set_description),
            ("dataTaskWithRequest:", data_task_request),
            ("dataTaskWithRequest:completionHandler:", data_task_request_handler),
            ("dataTaskWithURL:", data_task_url),
            ("dataTaskWithURL:completionHandler:", data_task_url_handler),
            ("uploadTaskWithRequest:fromData:", upload_task_request_data),
            ("uploadTaskWithRequest:fromData:completionHandler:", upload_task_request_data_handler),
            ("uploadTaskWithRequest:fromFile:", upload_task_request_file),
            ("getTasksWithCompletionHandler:", session_get_tasks),
            ("uploadTaskWithRequest:fromFile:completionHandler:", upload_task_request_file_handler),
            ("downloadTaskWithRequest:", download_task_request),
            ("downloadTaskWithRequest:completionHandler:", download_task_request_handler),
            ("downloadTaskWithURL:", download_task_url),
            ("downloadTaskWithURL:completionHandler:", download_task_url_handler),
            ("downloadTaskWithResumeData:", download_task_resume_data),
            ("downloadTaskWithResumeData:completionHandler:", download_task_resume_data_handler),
            ("uploadTaskWithStreamedRequest:", upload_streamed),
            ("streamTaskWithHostName:port:", super::urlstream::stream_task_with_host),
            ("streamTaskWithNetService:", super::urlstream::stream_task_with_service),
            ("finishTasksAndInvalidate", session_invalidate),
            ("invalidateAndCancel", session_invalidate),
            ("dealloc", session_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSURLSessionTask",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("resume", task_resume),
            ("suspend", task_suspend),
            ("cancel", task_cancel),
            ("state", task_state),
            ("taskIdentifier", task_identifier),
            ("originalRequest", task_request),
            ("currentRequest", task_request),
            ("response", task_response),
            ("error", task_error),
            ("countOfBytesReceived", task_received),
            ("countOfBytesSent", task_zero_count),
            ("countOfBytesExpectedToSend", task_zero_count),
            ("countOfBytesExpectedToReceive", task_expected),
            ("taskDescription", task_description),
            ("setTaskDescription:", task_set_description),
            ("_appemulonCompleteTask:", task_complete),
            ("_appemulonNetEvents:", task_net_events),
            ("dealloc", task_dealloc),
        ],
    },
    ClassTemplate { name: "NSURLSessionDataTask", superclass: Some("NSURLSessionTask"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "NSURLSessionDownloadTask", superclass: Some("NSURLSessionTask"), class_methods: &[], instance_methods: &[("cancelByProducingResumeData:", task_cancel_resume)] },
    ClassTemplate { name: "NSURLSessionUploadTask", superclass: Some("NSURLSessionDataTask"), class_methods: &[], instance_methods: &[] },
];

#[cfg(test)]
mod tests {
    use super::{parse_resume, resume_plist, Resume};
    use crate::testbench::Bench;

    #[test]
    fn resume_data_round_trips_and_rejects_garbage() {
        let r = Resume { url: "http://example.com/f.bin".into(), received: 42, tag: "\"abc\"".into(), path: "/var/mobile/tmp/x.tmp".into() };
        let bytes = resume_plist(&r);
        let back = parse_resume(&bytes).expect("parses");
        assert_eq!(back.url, r.url);
        assert_eq!(back.received, 42);
        assert_eq!(back.tag, r.tag);
        assert_eq!(back.path, r.path);
        assert!(parse_resume(b"not a plist").is_none());
    }

    #[test]
    fn sessions_without_a_queue_get_their_own_serial_delegate_queue() {
        let mut b = Bench::new();
        let main = b.class_msg("NSOperationQueue", "mainQueue", &[]);
        let shared = b.class_msg("NSURLSession", "sharedSession", &[]);
        let q = b.msg(shared, "delegateQueue", &[]);
        assert_ne!(q, 0);
        assert_ne!(q, main);
        assert_eq!(b.msg(q, "maxConcurrentOperationCount", &[]), 1);
        let cfg = b.class_msg("NSURLSessionConfiguration", "defaultSessionConfiguration", &[]);
        let own = b.class_msg("NSURLSession", "sessionWithConfiguration:", &[cfg]);
        let q2 = b.msg(own, "delegateQueue", &[]);
        assert_ne!(q2, 0);
        assert_ne!(q2, q);
        let given = b.class_msg("NSURLSession", "sessionWithConfiguration:delegate:delegateQueue:", &[cfg, 0, main]);
        assert_eq!(b.msg(given, "delegateQueue", &[]), main);
    }

    #[test]
    fn invalid_resume_data_yields_a_download_task_that_cannot_resume() {
        let mut b = Bench::new();
        let session = b.class_msg("NSURLSession", "sharedSession", &[]);
        let junk = b.data(b"junk");
        let t = b.msg(session, "downloadTaskWithResumeData:", &[junk]);
        assert_ne!(t, 0);
        let err = b.msg(t, "error", &[]);
        assert_eq!(b.msg(err, "code", &[]) as i32, -3003);
    }
}

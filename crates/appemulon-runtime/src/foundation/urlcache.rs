use super::string::to_rust;
use crate::objc::{self, alloc_object, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct UrlCacheData {
    memory: u32,
    disk: u32,
    entries: Vec<(String, Id)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CachedResponseData {
    response: Id,
    data: Id,
    user_info: Id,
    policy: u32,
}

fn cache(m: &mut Machine, this: Id) -> &mut UrlCacheData {
    if m.objc.host::<UrlCacheData>(this).is_none() {
        m.objc.set_host(this, UrlCacheData { memory: 512 * 1024, disk: 10 * 1024 * 1024, entries: Vec::new() });
    }
    m.objc.host_mut::<UrlCacheData>(this).expect("url cache")
}

fn shared(m: &mut Machine) {
    if m.fw.foundation.url_cache == NIL {
        let cls = objc::class_named(m, "NSURLCache");
        let o = alloc_object(m, cls);
        cache(m, o);
        m.fw.foundation.url_cache = o;
    }
    let r = m.fw.foundation.url_cache;
    m.ret_u32(r);
}

fn set_shared(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Id) = m.args();
    let c = objc::retain(m, c);
    let old = std::mem::replace(&mut m.fw.foundation.url_cache, c);
    objc::release(m, old);
}

fn init_with_capacity(m: &mut Machine) {
    let (this, _sel, mem, disk, _path): (Id, Sel, u32, u32, Id) = m.args();
    m.objc.set_host(this, UrlCacheData { memory: mem, disk, entries: Vec::new() });
    m.ret_u32(this);
}

fn key_of(m: &mut Machine, request: Id) -> Option<String> {
    let url = msg(m, request, "URL", &[]);
    if url == NIL {
        return None;
    }
    let s = msg(m, url, "absoluteString", &[]);
    Some(to_rust(m, s))
}

fn usage(m: &mut Machine, this: Id) -> u32 {
    let ids: Vec<Id> = cache(m, this).entries.iter().map(|e| e.1).collect();
    ids.iter()
        .map(|c| {
            let d = m.objc.host::<CachedResponseData>(*c).map(|x| x.data).unwrap_or(NIL);
            if d == NIL { 0 } else { msg(m, d, "length", &[]) }
        })
        .sum()
}

fn cached_response(m: &mut Machine) {
    let (this, _sel, request): (Id, Sel, Id) = m.args();
    let r = match key_of(m, request) {
        Some(k) => cache(m, this).entries.iter().find(|e| e.0 == k).map(|e| e.1).unwrap_or(NIL),
        None => NIL,
    };
    m.ret_u32(r);
}

fn store(m: &mut Machine) {
    let (this, _sel, response, request): (Id, Sel, Id, Id) = m.args();
    let Some(k) = key_of(m, request) else {
        return;
    };
    let policy = m.objc.host::<CachedResponseData>(response).map(|d| d.policy).unwrap_or(0);
    if policy == 2 {
        return;
    }
    let response = objc::retain(m, response);
    let old: Vec<Id> = {
        let c = cache(m, this);
        let old = c.entries.iter().filter(|e| e.0 == k).map(|e| e.1).collect();
        c.entries.retain(|e| e.0 != k);
        c.entries.push((k, response));
        old
    };
    for o in old {
        objc::release(m, o);
    }
    let limit = cache(m, this).memory.max(cache(m, this).disk);
    while usage(m, this) > limit && cache(m, this).entries.len() > 1 {
        let (_, o) = cache(m, this).entries.remove(0);
        objc::release(m, o);
    }
}

fn remove_for_request(m: &mut Machine) {
    let (this, _sel, request): (Id, Sel, Id) = m.args();
    let Some(k) = key_of(m, request) else {
        return;
    };
    let old: Vec<Id> = {
        let c = cache(m, this);
        let old = c.entries.iter().filter(|e| e.0 == k).map(|e| e.1).collect();
        c.entries.retain(|e| e.0 != k);
        old
    };
    for o in old {
        objc::release(m, o);
    }
}

fn remove_all(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let old: Vec<Id> = std::mem::take(&mut cache(m, this).entries).into_iter().map(|e| e.1).collect();
    for o in old {
        objc::release(m, o);
    }
}

fn memory_capacity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cache(m, this).memory;
    m.ret_u32(r);
}

fn disk_capacity(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = cache(m, this).disk;
    m.ret_u32(r);
}

fn set_memory_capacity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    cache(m, this).memory = v;
}

fn set_disk_capacity(m: &mut Machine) {
    let (this, _sel, v): (Id, Sel, u32) = m.args();
    cache(m, this).disk = v;
}

fn current_usage(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = usage(m, this);
    m.ret_u32(r);
}

fn cache_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<UrlCacheData>(this) {
        let ids: Vec<Id> = d.entries.iter().map(|e| e.1).collect();
        super::util::release_all(m, &ids);
    }
    free_object(m, this);
}

fn response_init(m: &mut Machine, this: Id, response: Id, data: Id, info: Id, policy: u32) {
    let response = objc::retain(m, response);
    let data = if data == NIL { NIL } else { msg(m, data, "copy", &[]) };
    let user_info = objc::retain(m, info);
    m.objc.set_host(this, CachedResponseData { response, data, user_info, policy });
}

fn init_with_response(m: &mut Machine) {
    let (this, _sel, response, data): (Id, Sel, Id, Id) = m.args();
    response_init(m, this, response, data, NIL, 0);
    m.ret_u32(this);
}

fn init_with_response_full(m: &mut Machine) {
    let (this, _sel, response, data, info, policy): (Id, Sel, Id, Id, Id, u32) = m.args();
    response_init(m, this, response, data, info, policy);
    m.ret_u32(this);
}

macro_rules! getter {
    ($name:ident, $field:ident) => {
        fn $name(m: &mut Machine) {
            let (this, _sel): (Id, Sel) = m.args();
            let r = m.objc.host::<CachedResponseData>(this).map(|d| d.$field).unwrap_or(0);
            m.ret_u32(r);
        }
    };
}

getter!(response_response, response);
getter!(response_data, data);
getter!(response_user_info, user_info);
getter!(response_policy, policy);

fn response_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = m.objc.host::<CachedResponseData>(this) {
        let all = [d.response, d.data, d.user_info];
        super::util::release_all(m, &all);
    }
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSURLCache",
        superclass: Some("NSObject"),
        class_methods: &[("sharedURLCache", shared), ("setSharedURLCache:", set_shared)],
        instance_methods: &[
            ("initWithMemoryCapacity:diskCapacity:diskPath:", init_with_capacity),
            ("cachedResponseForRequest:", cached_response),
            ("storeCachedResponse:forRequest:", store),
            ("removeCachedResponseForRequest:", remove_for_request),
            ("removeAllCachedResponses", remove_all),
            ("memoryCapacity", memory_capacity),
            ("diskCapacity", disk_capacity),
            ("setMemoryCapacity:", set_memory_capacity),
            ("setDiskCapacity:", set_disk_capacity),
            ("currentMemoryUsage", current_usage),
            ("currentDiskUsage", current_usage),
            ("dealloc", cache_dealloc),
        ],
    },
    ClassTemplate {
        name: "NSCachedURLResponse",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("initWithResponse:data:", init_with_response),
            ("initWithResponse:data:userInfo:storagePolicy:", init_with_response_full),
            ("response", response_response),
            ("data", response_data),
            ("userInfo", response_user_info),
            ("storagePolicy", response_policy),
            ("dealloc", response_dealloc),
        ],
    },
];

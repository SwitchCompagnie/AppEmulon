use super::string::to_rust;
use super::url::ConnectionData;
use crate::objc::{self, alloc_object, free_object, msg, msg_send, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    classes: Vec<Class>,
    props: std::collections::HashMap<Id, Vec<(String, Id)>>,
    by_connection: std::collections::HashMap<Id, Id>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProtocolData {
    request: Id,
    cached: Id,
    client: Id,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ClientData {
    connection: Id,
}

fn c_register(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Class) = m.args();
    let base = objc::class_named(m, "NSURLProtocol");
    if !m.objc.is_subclass(c, base) {
        m.ret_bool(false);
        return;
    }
    let st = &mut m.fw.foundation.urlprotocol;
    st.classes.retain(|x| *x != c);
    st.classes.push(c);
    m.ret_bool(true);
}

fn c_unregister(m: &mut Machine) {
    let (_cls, _sel, c): (Class, Sel, Class) = m.args();
    m.fw.foundation.urlprotocol.classes.retain(|x| *x != c);
}

fn c_can_init(m: &mut Machine) {
    m.ret_bool(false);
}

fn c_canonical(m: &mut Machine) {
    let (_cls, _sel, req): (Class, Sel, Id) = m.args();
    m.ret_u32(req);
}

fn c_cache_equivalent(m: &mut Machine) {
    let (_cls, _sel, a, b): (Class, Sel, Id, Id) = m.args();
    let r = super::util::obj_equal(m, a, b);
    m.ret_bool(r);
}

fn c_property(m: &mut Machine) {
    let (_cls, _sel, key, req): (Class, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    let r = m.fw.foundation.urlprotocol.props.get(&req).and_then(|v| v.iter().find(|(x, _)| *x == k).map(|(_, v)| *v)).unwrap_or(NIL);
    m.ret_u32(r);
}

fn c_set_property(m: &mut Machine) {
    let (_cls, _sel, value, key, req): (Class, Sel, Id, Id, Id) = m.args();
    let k = to_rust(m, key);
    let value = objc::retain(m, value);
    let list = m.fw.foundation.urlprotocol.props.entry(req).or_default();
    let old = list.iter().position(|(x, _)| *x == k).map(|i| list.remove(i).1);
    list.push((k, value));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

fn c_remove_property(m: &mut Machine) {
    let (_cls, _sel, key, req): (Class, Sel, Id, Id) = m.args();
    let k = to_rust(m, key);
    let old = m.fw.foundation.urlprotocol.props.get_mut(&req).and_then(|list| list.iter().position(|(x, _)| *x == k).map(|i| list.remove(i).1));
    if let Some(o) = old {
        objc::release(m, o);
    }
}

pub fn copy_properties(m: &mut Machine, from: Id, to: Id) {
    let Some(list) = m.fw.foundation.urlprotocol.props.get(&from).cloned() else { return };
    for (_, v) in &list {
        objc::retain(m, *v);
    }
    m.fw.foundation.urlprotocol.props.insert(to, list);
}

pub fn forget_request(m: &mut Machine, req: Id) {
    if let Some(list) = m.fw.foundation.urlprotocol.props.remove(&req) {
        for (_, v) in list {
            objc::release(m, v);
        }
    }
}

pub fn protocol_for(m: &mut Machine, req: Id) -> Option<Class> {
    let classes = m.fw.foundation.urlprotocol.classes.clone();
    for c in classes.into_iter().rev() {
        if msg(m, c, "canInitWithRequest:", &[req]) & 0xff != 0 {
            return Some(c);
        }
    }
    None
}

pub fn start_with_protocol(m: &mut Machine, conn: Id, cls: Class, req: Id) {
    let canon = msg(m, cls, "canonicalRequestForRequest:", &[req]);
    let ccls = objc::class_named(m, "_NSURLConnectionProtocolClient");
    let client = alloc_object(m, ccls);
    m.objc.set_host(client, ClientData { connection: conn });
    let p = msg(m, cls, "alloc", &[]);
    let p = msg(m, p, "initWithRequest:cachedResponse:client:", &[canon, NIL, client]);
    objc::release(m, client);
    m.fw.foundation.urlprotocol.by_connection.insert(conn, p);
    let s = objc::sel(m, "startLoading");
    super::runloop::schedule_perform_current(m, p, s, NIL, 0.0);
}

pub fn cancel_connection(m: &mut Machine, conn: Id) {
    if let Some(p) = m.fw.foundation.urlprotocol.by_connection.get(&conn).copied() {
        msg(m, p, "stopLoading", &[]);
    }
}

pub fn forget_connection(m: &mut Machine, conn: Id) {
    if let Some(p) = m.fw.foundation.urlprotocol.by_connection.remove(&conn) {
        let client = m.objc.host::<ProtocolData>(p).map(|d| d.client).unwrap_or(NIL);
        if let Some(c) = m.objc.host_mut::<ClientData>(client) {
            c.connection = NIL;
        }
        objc::release(m, p);
    }
}

fn i_init(m: &mut Machine) {
    let (this, _sel, req, cached, client): (Id, Sel, Id, Id, Id) = m.args();
    let request = objc::retain(m, req);
    let cached = objc::retain(m, cached);
    let client = objc::retain(m, client);
    m.objc.set_host(this, ProtocolData { request, cached, client });
    m.ret_u32(this);
}

fn i_request(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProtocolData>(this).map(|d| d.request).unwrap_or(NIL);
    m.ret_u32(r);
}

fn i_cached(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProtocolData>(this).map(|d| d.cached).unwrap_or(NIL);
    m.ret_u32(r);
}

fn i_client(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<ProtocolData>(this).map(|d| d.client).unwrap_or(NIL);
    m.ret_u32(r);
}

fn i_abstract(m: &mut Machine) {
    let (this, sel): (Id, Sel) = m.args();
    let name = objc::sel_name(m, sel);
    let cls = m.objc.class_name(objc::isa(m, this)).to_string();
    m.crash(&format!("-[{cls} {name}]: NSURLProtocol subclasses must override this method"));
}

fn i_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some((a, b, c)) = m.objc.host::<ProtocolData>(this).map(|d| (d.request, d.cached, d.client)) {
        super::util::release_all(m, &[a, b, c]);
    }
    free_object(m, this);
}

fn connection_target(m: &mut Machine, client: Id) -> Option<(Id, Id)> {
    let conn = m.objc.host::<ClientData>(client)?.connection;
    let d = m.objc.host::<ConnectionData>(conn)?;
    if d.cancelled {
        return None;
    }
    Some((conn, d.delegate))
}

fn forward(m: &mut Machine, client: Id, sel: &str, extra: &[u32]) {
    let Some((conn, delegate)) = connection_target(m, client) else { return };
    if objc::responds_to(m, delegate, sel) {
        let s = objc::sel(m, sel);
        let mut args = vec![conn];
        args.extend_from_slice(extra);
        msg_send(m, delegate, s, &args);
    }
}

fn cl_response(m: &mut Machine) {
    let (this, _sel, _p, response, _policy): (Id, Sel, Id, Id, u32) = m.args();
    forward(m, this, "connection:didReceiveResponse:", &[response]);
}

fn cl_data(m: &mut Machine) {
    let (this, _sel, _p, data): (Id, Sel, Id, Id) = m.args();
    forward(m, this, "connection:didReceiveData:", &[data]);
}

fn cl_finished(m: &mut Machine) {
    let (this, _sel, _p): (Id, Sel, Id) = m.args();
    forward(m, this, "connectionDidFinishLoading:", &[]);
}

fn cl_failed(m: &mut Machine) {
    let (this, _sel, _p, err): (Id, Sel, Id, Id) = m.args();
    forward(m, this, "connection:didFailWithError:", &[err]);
}

fn cl_redirected(m: &mut Machine) {
    let (this, _sel, _p, req, response): (Id, Sel, Id, Id, Id) = m.args();
    forward(m, this, "connection:willSendRequest:redirectResponse:", &[req, response]);
}

fn cl_cached_valid(m: &mut Machine) {
    let (this, _sel, _p, cached): (Id, Sel, Id, Id) = m.args();
    let response = msg(m, cached, "response", &[]);
    let data = msg(m, cached, "data", &[]);
    forward(m, this, "connection:didReceiveResponse:", &[response]);
    forward(m, this, "connection:didReceiveData:", &[data]);
    forward(m, this, "connectionDidFinishLoading:", &[]);
}

fn cl_challenge(m: &mut Machine) {
    m.crash("NSURLProtocol client authentication challenges are not implemented");
}

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "NSURLProtocol",
        superclass: Some("NSObject"),
        class_methods: &[
            ("registerClass:", c_register),
            ("unregisterClass:", c_unregister),
            ("canInitWithRequest:", c_can_init),
            ("canonicalRequestForRequest:", c_canonical),
            ("requestIsCacheEquivalent:toRequest:", c_cache_equivalent),
            ("propertyForKey:inRequest:", c_property),
            ("setProperty:forKey:inRequest:", c_set_property),
            ("removePropertyForKey:inRequest:", c_remove_property),
        ],
        instance_methods: &[
            ("initWithRequest:cachedResponse:client:", i_init),
            ("request", i_request),
            ("cachedResponse", i_cached),
            ("client", i_client),
            ("startLoading", i_abstract),
            ("stopLoading", i_abstract),
            ("dealloc", i_dealloc),
        ],
    },
    ClassTemplate {
        name: "_NSURLConnectionProtocolClient",
        superclass: Some("NSObject"),
        class_methods: &[],
        instance_methods: &[
            ("URLProtocol:didReceiveResponse:cacheStoragePolicy:", cl_response),
            ("URLProtocol:didLoadData:", cl_data),
            ("URLProtocolDidFinishLoading:", cl_finished),
            ("URLProtocol:didFailWithError:", cl_failed),
            ("URLProtocol:wasRedirectedToRequest:redirectResponse:", cl_redirected),
            ("URLProtocol:cachedResponseIsValid:", cl_cached_valid),
            ("URLProtocol:didReceiveAuthenticationChallenge:", cl_challenge),
            ("URLProtocol:didCancelAuthenticationChallenge:", cl_challenge),
        ],
    },
];

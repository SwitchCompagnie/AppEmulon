use super::string::new_autoreleased;
use super::string::to_rust;
use crate::objc;
use crate::objc::autorelease;
use crate::objc::free_object;
use crate::objc::msg;
use crate::objc::CategoryTemplate;
use crate::objc::Class;
use crate::objc::Id;
use crate::objc::Sel;
use crate::objc::NIL;
use crate::Machine;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct ResponseData {
    pub url: Id,
    pub mime: Id,
    pub length: i64,
    pub encoding: Id,
    pub status: i32,
    pub headers: Id,
}

fn response(m: &mut Machine, this: Id) -> Option<&ResponseData> {
    m.objc.host::<ResponseData>(this)
}

fn response_init(m: &mut Machine) {
    let (this, _sel, url, mime, length, enc): (Id, Sel, Id, Id, i32, Id) = m.args();
    let url = objc::retain(m, url);
    let mime = if mime == NIL { NIL } else { msg(m, mime, "copy", &[]) };
    let enc = if enc == NIL { NIL } else { msg(m, enc, "copy", &[]) };
    m.objc.set_host(this, ResponseData { url, mime, length: length as i64, encoding: enc, status: 200, headers: NIL });
    m.ret_u32(this);
}

pub fn content_type_parts(value: &str) -> (Option<String>, Option<String>) {
    let mut parts = value.split(';');
    let mime = parts.next().map(|t| t.trim().to_ascii_lowercase()).filter(|t| !t.is_empty());
    let charset = parts.find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim().eq_ignore_ascii_case("charset").then(|| v.trim().trim_matches('"').to_string())
    });
    (mime, charset)
}

fn http_response_init(m: &mut Machine) {
    let (this, _sel, url, status, _version, fields): (Id, Sel, Id, i32, Id, Id) = m.args();
    let pairs = if fields == NIL { Vec::new() } else { super::dictionary::entries(m, fields) };
    let mut content_type = None;
    let mut length = -1i64;
    for (k, v) in pairs {
        let key = to_rust(m, k);
        if key.eq_ignore_ascii_case("Content-Type") {
            content_type = Some(to_rust(m, v));
        } else if key.eq_ignore_ascii_case("Content-Length") {
            length = to_rust(m, v).trim().parse().unwrap_or(-1);
        }
    }
    let (mime, charset) = content_type.as_deref().map(content_type_parts).unwrap_or((None, None));
    let url = objc::retain(m, url);
    let mime = mime.map(|t| super::string::new_string(m, &t)).unwrap_or(NIL);
    let encoding = charset.map(|t| super::string::new_string(m, &t)).unwrap_or(NIL);
    let headers = if fields == NIL { super::dictionary::new_dict(m, &[]) } else { msg(m, fields, "copy", &[]) };
    m.objc.set_host(this, ResponseData { url, mime, length, encoding, status, headers });
    m.ret_u32(this);
}

fn response_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.url).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_mime(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.mime).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_length(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.length).unwrap_or(-1);
    m.ret_u64(r as u64);
}

fn response_encoding(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.encoding).unwrap_or(NIL);
    m.ret_u32(r);
}

fn response_filename(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let url = response(m, this).map(|d| d.url).unwrap_or(NIL);
    let r = if url == NIL {
        new_autoreleased(m, "Unknown")
    } else {
        msg(m, url, "lastPathComponent", &[])
    };
    m.ret_u32(r);
}

fn http_status(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = response(m, this).map(|d| d.status).unwrap_or(0);
    m.ret_i32(r);
}

fn http_headers(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let h = response(m, this).map(|d| d.headers).unwrap_or(NIL);
    let r = if h == NIL { super::dictionary::new_dict(m, &[]) } else { objc::retain(m, h) };
    let r = autorelease(m, r);
    m.ret_u32(r);
}

fn status_text(code: i32) -> &'static str {
    match code {
        100 => "continue",
        101 => "switching protocols",
        200 => "no error",
        201 => "created",
        202 => "accepted",
        203 => "non-authoritative information",
        204 => "no content",
        205 => "reset content",
        206 => "partial content",
        300 => "multiple choices",
        301 => "moved permanently",
        302 => "found",
        303 => "see other",
        304 => "not modified",
        305 => "needs proxy",
        307 => "temporarily redirected",
        400 => "bad request",
        401 => "unauthorized",
        402 => "payment required",
        403 => "forbidden",
        404 => "not found",
        405 => "method not allowed",
        406 => "unacceptable",
        407 => "proxy authentication required",
        408 => "request timed out",
        409 => "conflict",
        410 => "no longer exists",
        411 => "length required",
        412 => "precondition failed",
        413 => "request too large",
        414 => "requested URL too long",
        415 => "unsupported media type",
        416 => "requested range not satisfiable",
        417 => "expectation failed",
        500 => "internal server error",
        501 => "unimplemented",
        502 => "bad gateway",
        503 => "service unavailable",
        504 => "gateway timed out",
        505 => "unsupported version",
        _ => "server error",
    }
}

fn localized_status(m: &mut Machine) {
    let (_cls, _sel, code): (Class, Sel, i32) = m.args();
    let r = new_autoreleased(m, status_text(code));
    m.ret_u32(r);
}

fn response_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(d) = response(m, this) {
        let all = [d.url, d.mime, d.encoding, d.headers];
        super::util::release_all(m, &all);
    }
    free_object(m, this);
}

fn set_all_headers(m: &mut Machine) {
    let (this, _sel, dict): (Id, Sel, Id) = m.args();
    let pairs = if dict == NIL { Vec::new() } else { super::dictionary::entries(m, dict) };
    let mut headers = Vec::new();
    for (k, v) in pairs {
        let ks = to_rust(m, k);
        let vs = to_rust(m, v);
        headers.push((ks, vs));
    }
    if let Some(d) = m.objc.host_mut::<super::url::RequestData>(this) {
        for (k, v) in headers {
            d.headers.retain(|(hk, _)| !hk.eq_ignore_ascii_case(&k));
            d.headers.push((k, v));
        }
    }
}

pub const CATEGORIES: &[CategoryTemplate] = &[
    CategoryTemplate {
        class: "NSURLResponse",
        class_methods: &[],
        instance_methods: &[
            ("initWithURL:MIMEType:expectedContentLength:textEncodingName:", response_init),
            ("URL", response_url),
            ("MIMEType", response_mime),
            ("expectedContentLength", response_length),
            ("textEncodingName", response_encoding),
            ("suggestedFilename", response_filename),
            ("dealloc", response_dealloc),
        ],
    },
    CategoryTemplate {
        class: "NSHTTPURLResponse",
        class_methods: &[("localizedStringForStatusCode:", localized_status)],
        instance_methods: &[
            ("statusCode", http_status),
            ("allHeaderFields", http_headers),
            ("initWithURL:statusCode:HTTPVersion:headerFields:", http_response_init),
        ],
    },
    CategoryTemplate { class: "NSMutableURLRequest", class_methods: &[], instance_methods: &[("setAllHTTPHeaderFields:", set_all_headers)] },
];

#[cfg(test)]
mod tests {
    use super::content_type_parts;

    #[test]
    fn splits_content_type() {
        assert_eq!(content_type_parts("Text/HTML; charset=\"UTF-8\""), (Some("text/html".into()), Some("UTF-8".into())));
        assert_eq!(content_type_parts("application/json"), (Some("application/json".into()), None));
    }
}

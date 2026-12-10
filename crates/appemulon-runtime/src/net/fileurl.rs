use super::http::{Event, Failure, Head, Job};
use crate::foundation::string::to_rust;
use crate::foundation::url::RequestData;
use crate::objc::{self, alloc_object, msg, Id, NIL};
use crate::Machine;

pub const ERR_FILE_DOES_NOT_EXIST: i32 = -1100;
pub const ERR_FILE_IS_DIRECTORY: i32 = -1101;
const CHUNK: usize = 64 * 1024;

pub fn is_file_url(url: &str) -> bool {
    url.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}

fn target(m: &mut Machine, req: Id) -> Option<(String, String)> {
    let url = m.objc.host::<RequestData>(req).map(|d| d.url).unwrap_or(NIL);
    if url == NIL {
        return None;
    }
    let s = crate::foundation::url::url_string(m, url);
    if !is_file_url(&s) {
        return None;
    }
    let p = msg(m, url, "path", &[]);
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    Some((s, path))
}

pub fn is_file_request(m: &mut Machine, req: Id) -> bool {
    target(m, req).is_some()
}

fn failure(code: i32, url: &str) -> Failure {
    let text = match code {
        ERR_FILE_IS_DIRECTORY => "The requested URL is a directory.",
        _ => "The requested URL was not found on this server.",
    };
    Failure { code, text: text.to_string(), url: url.to_string() }
}

pub fn events(m: &Machine, url: &str, path: &str) -> Vec<Event> {
    if m.fs.is_dir(path) {
        return vec![Event::Failed(failure(ERR_FILE_IS_DIRECTORY, url))];
    }
    let bytes = m.fs.resolve(path).and_then(|h| std::fs::read(h.host).ok());
    let Some(bytes) = bytes else {
        return vec![Event::Failed(failure(ERR_FILE_DOES_NOT_EXIST, url))];
    };
    let mut out = vec![Event::Response(Head { url: url.to_string(), status: 200, headers: Vec::new(), length: bytes.len() as i64 })];
    out.extend(bytes.chunks(CHUNK).map(|c| Event::Data(c.to_vec())));
    out.push(Event::Finished);
    out
}

pub fn job(m: &mut Machine, req: Id) -> Option<Job> {
    let (url, path) = target(m, req)?;
    super::trace(m, || format!("file {url}"));
    Some(Job::completed(events(m, &url, &path)))
}

pub fn response_object(m: &mut Machine, head: &Head) -> Id {
    let s = crate::foundation::string::new_autoreleased(m, &head.url);
    let url = objc::msg_class(m, "NSURL", "URLWithString:", &[s]);
    let url = objc::retain(m, url);
    let p = if url == NIL { NIL } else { msg(m, url, "path", &[]) };
    let path = if p == NIL { String::new() } else { to_rust(m, p) };
    let ext = path.rsplit('/').next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e).unwrap_or("");
    let mime = crate::frameworks::security::mime_for_extension(ext).unwrap_or("application/octet-stream");
    let mime = crate::foundation::string::new_string(m, mime);
    let cls = objc::class_named(m, "NSURLResponse");
    let o = alloc_object(m, cls);
    m.objc.set_host(o, crate::foundation::urlresponse::ResponseData { url, mime, length: head.length, encoding: NIL, status: 200, headers: NIL });
    o
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn fetch(b: &mut Bench, path: &str) -> (u32, u32, u32) {
        let p = b.string(path);
        let url = b.class_msg("NSURL", "fileURLWithPath:", &[p]);
        let req = b.class_msg("NSURLRequest", "requestWithURL:", &[url]);
        let out = b.alloc(8);
        b.write(out, &[0; 8]);
        let data = b.class_msg("NSURLConnection", "sendSynchronousRequest:returningResponse:error:", &[req, out, out + 4]);
        (data, b.read_u32(out), b.read_u32(out + 4))
    }

    #[test]
    fn file_urls_load_offline_with_a_plain_url_response() {
        let mut b = Bench::new();
        let home = b.call_u32("_NSHomeDirectory", &[]);
        let home = b.to_string(home).unwrap();
        let fm = b.class_msg("NSFileManager", "defaultManager", &[]);
        let dir = b.string(&format!("{home}/Documents"));
        b.msg(fm, "createDirectoryAtPath:withIntermediateDirectories:attributes:error:", &[dir, 1, 0, 0]);
        let path = format!("{home}/Documents/note.txt");
        let p = b.string(&path);
        let contents = b.data(b"hello");
        b.msg(fm, "createFileAtPath:contents:attributes:", &[p, contents, 0]);
        let (data, resp, err) = fetch(&mut b, &path);
        assert_eq!(err, 0);
        assert_eq!(b.data_bytes(data).as_deref(), Some(&b"hello"[..]));
        let http = b.class_msg("NSHTTPURLResponse", "class", &[]);
        let plain = b.class_msg("NSURLResponse", "class", &[]);
        assert_eq!(b.msg(resp, "isKindOfClass:", &[http]) & 0xff, 0);
        assert_eq!(b.msg(resp, "isKindOfClass:", &[plain]) & 0xff, 1);
        assert_eq!(b.msg(resp, "expectedContentLength", &[]), 5);
        let mime = b.msg(resp, "MIMEType", &[]);
        assert_eq!(b.to_string(mime).as_deref(), Some("text/plain"));
        let (data, resp, err) = fetch(&mut b, &format!("{home}/Documents/missing.bin"));
        assert_eq!((data, resp), (0, 0));
        assert_eq!(b.msg(err, "code", &[]) as i32, super::ERR_FILE_DOES_NOT_EXIST);
        let (data, _, err) = fetch(&mut b, &format!("{home}/Documents"));
        assert_eq!(data, 0);
        assert_eq!(b.msg(err, "code", &[]) as i32, super::ERR_FILE_IS_DIRECTORY);
    }
}

use crate::foundation::runloop::call_block_later_raw;
use crate::foundation::string::{new_string, to_rust};
use crate::objc::{self, msg, msg_class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

const STATE_NORMAL: u32 = 0;
const STATE_CLOSED: u32 = 1;
const SAVE_FOR_CREATING: u32 = 0;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct DocumentData {
    url: Id,
    state: u32,
    changes: i32,
}

fn doc(m: &mut Machine, this: Id) -> &mut DocumentData {
    if m.objc.host::<DocumentData>(this).is_none() {
        m.objc.set_host(this, DocumentData { url: NIL, state: STATE_CLOSED, changes: 0 });
    }
    m.objc.host_mut::<DocumentData>(this).expect("document")
}

fn init_with_file_url(m: &mut Machine) {
    let (this, _sel, url): (Id, Sel, Id) = m.args();
    if url == NIL {
        crate::objc::exceptions::raise_exception(m, "NSInvalidArgumentException", "-[UIDocument initWithFileURL:] must not be called with a nil URL");
    }
    let url = objc::retain(m, url);
    m.objc.set_host(this, DocumentData { url, state: STATE_CLOSED, changes: 0 });
    m.ret_u32(this);
}

fn file_url(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = doc(m, this).url;
    m.ret_u32(r);
}

fn url_path(m: &mut Machine, url: Id) -> String {
    let p = msg(m, url, "path", &[]);
    to_rust(m, p)
}

fn localized_name(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let url = doc(m, this).url;
    let path = url_path(m, url);
    let file = path.rsplit('/').next().unwrap_or("").to_string();
    let name = file.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(file);
    let s = new_string(m, &name);
    let s = objc::autorelease(m, s);
    m.ret_u32(s);
}

fn file_type(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let url = doc(m, this).url;
    let path = url_path(m, url);
    let ext = path.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e.to_string()).unwrap_or_default();
    let s = new_string(m, &ext);
    let s = objc::autorelease(m, s);
    m.ret_u32(s);
}

fn document_state(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = doc(m, this).state;
    m.ret_u32(r);
}

fn has_unsaved_changes(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = doc(m, this).changes != 0;
    m.ret_bool(r);
}

fn update_change_count(m: &mut Machine) {
    let (this, _sel, kind): (Id, Sel, u32) = m.args();
    let d = doc(m, this);
    d.changes = match kind {
        0 => d.changes + 1,
        1 => d.changes - 1,
        2 => 0,
        3 => d.changes + 1,
        _ => d.changes,
    };
}

fn complete(m: &mut Machine, block: GuestPtr, ok: bool) {
    call_block_later_raw(m, block, &[ok as u32], &[]);
}

fn load(m: &mut Machine, this: Id) -> bool {
    let url = doc(m, this).url;
    let data = msg_class(m, "NSData", "dataWithContentsOfURL:", &[url]);
    if data == NIL {
        return false;
    }
    let ty = msg(m, this, "fileType", &[]);
    let err = m.heap.alloc(4);
    m.mem_mut().write_u32(err, 0);
    let ok = msg(m, this, "loadFromContents:ofType:error:", &[data, ty, err]) & 0xff != 0;
    m.heap.free(err);
    ok
}

fn save(m: &mut Machine, this: Id, url: Id) -> bool {
    let ty = msg(m, this, "fileType", &[]);
    let err = m.heap.alloc(4);
    m.mem_mut().write_u32(err, 0);
    let contents = msg(m, this, "contentsForType:error:", &[ty, err]);
    m.heap.free(err);
    if contents == NIL {
        return false;
    }
    if !objc::is_kind_of(m, contents, "NSData") {
        m.crash("UIDocument saving NSFileWrapper contents is not implemented yet");
    }
    msg(m, contents, "writeToURL:atomically:", &[url, 1]) & 0xff != 0
}

fn open_with_completion(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let ok = load(m, this);
    if ok {
        doc(m, this).state = STATE_NORMAL;
    }
    complete(m, block, ok);
}

fn save_to_url(m: &mut Machine) {
    let (this, _sel, url, op, block): (Id, Sel, Id, u32, GuestPtr) = m.args();
    let ok = save(m, this, url);
    if ok {
        let old = {
            let d = doc(m, this);
            d.changes = 0;
            if op == SAVE_FOR_CREATING {
                d.state = STATE_NORMAL;
            }
            d.url
        };
        if url != old {
            let url = objc::retain(m, url);
            doc(m, this).url = url;
            objc::release(m, old);
        }
    }
    complete(m, block, ok);
}

fn autosave_with_completion(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let (url, dirty) = {
        let d = doc(m, this);
        (d.url, d.changes != 0)
    };
    let ok = !dirty || save(m, this, url);
    if ok {
        doc(m, this).changes = 0;
    }
    complete(m, block, ok);
}

fn close_with_completion(m: &mut Machine) {
    let (this, _sel, block): (Id, Sel, GuestPtr) = m.args();
    let (url, dirty) = {
        let d = doc(m, this);
        (d.url, d.changes != 0)
    };
    let ok = !dirty || save(m, this, url);
    {
        let d = doc(m, this);
        d.state = STATE_CLOSED;
        if ok {
            d.changes = 0;
        }
    }
    complete(m, block, ok);
}

fn base_load_from_contents(m: &mut Machine) {
    let (_this, _sel, _contents, _ty, _err): (Id, Sel, Id, Id, GuestPtr) = m.args();
    m.ret_bool(true);
}

fn base_contents_for_type(m: &mut Machine) {
    let (_this, _sel, _ty, err): (Id, Sel, Id, GuestPtr) = m.args();
    if err != 0 {
        let e = crate::foundation::error::new_error(m, "NSCocoaErrorDomain", 3328, "The document subclass does not provide its contents.");
        m.mem_mut().write_u32(err, e);
    }
    m.ret_u32(NIL);
}

fn document_dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(url) = m.objc.host::<DocumentData>(this).map(|d| d.url) {
        objc::release(m, url);
    }
    crate::objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "UIDocument",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("initWithFileURL:", init_with_file_url),
        ("fileURL", file_url),
        ("localizedName", localized_name),
        ("fileType", file_type),
        ("documentState", document_state),
        ("hasUnsavedChanges", has_unsaved_changes),
        ("updateChangeCount:", update_change_count),
        ("openWithCompletionHandler:", open_with_completion),
        ("saveToURL:forSaveOperation:completionHandler:", save_to_url),
        ("autosaveWithCompletionHandler:", autosave_with_completion),
        ("closeWithCompletionHandler:", close_with_completion),
        ("loadFromContents:ofType:error:", base_load_from_contents),
        ("contentsForType:error:", base_contents_for_type),
        ("dealloc", document_dealloc),
    ],
}];

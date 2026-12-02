use crate::objc::{self, free_object, msg, ClassTemplate, Class, Id, Sel, NIL};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Coordinator {
    presenter: Id,
    cancelled: bool,
}

fn presenter_of(m: &Machine, this: Id) -> Id {
    m.objc.host::<Coordinator>(this).map(|c| c.presenter).unwrap_or(NIL)
}

fn add_presenter(m: &mut Machine) {
    let (_cls, _sel, presenter): (Class, Sel, Id) = m.args();
    if presenter != NIL && !m.fw.foundation.file_presenters.contains(&presenter) {
        m.fw.foundation.file_presenters.push(presenter);
    }
}

fn remove_presenter(m: &mut Machine) {
    let (_cls, _sel, presenter): (Class, Sel, Id) = m.args();
    m.fw.foundation.file_presenters.retain(|p| *p != presenter);
}

fn file_presenters(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let items = m.fw.foundation.file_presenters.clone();
    let r = super::array::new_array_autoreleased(m, &items);
    m.ret_u32(r);
}

fn init(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    m.objc.set_host(this, Coordinator::default());
    m.ret_u32(this);
}

fn init_with_presenter(m: &mut Machine) {
    let (this, _sel, presenter): (Id, Sel, Id) = m.args();
    m.objc.set_host(this, Coordinator { presenter, cancelled: false });
    m.ret_u32(this);
}

fn standardized_path(m: &mut Machine, url: Id) -> Option<String> {
    if url == NIL {
        return None;
    }
    let std = msg(m, url, "URLByStandardizingPath", &[]);
    let p = msg(m, if std == NIL { url } else { std }, "path", &[]);
    if p == NIL {
        None
    } else {
        Some(super::string::to_rust(m, p).trim_end_matches('/').to_string())
    }
}

fn check_presenters(m: &mut Machine, this: Id, urls: &[Id]) {
    let own = presenter_of(m, this);
    let presenters = m.fw.foundation.file_presenters.clone();
    if presenters.iter().all(|p| *p == own) {
        return;
    }
    let mut targets = Vec::new();
    for &u in urls {
        if let Some(p) = standardized_path(m, u) {
            targets.push(p);
        }
    }
    for p in presenters {
        if p == own {
            continue;
        }
        let url = msg(m, p, "presentedItemURL", &[]);
        let Some(item) = standardized_path(m, url) else { continue };
        let related = targets.iter().any(|t| *t == item || t.starts_with(&format!("{item}/")) || item.starts_with(&format!("{t}/")));
        if related {
            m.crash(&format!("NSFileCoordinator: notifying the other file presenter {p:#x} of {item} is not implemented yet"));
        }
    }
}

fn run_accessor(m: &mut Machine, block: GuestPtr, args: &[Id]) {
    if block == 0 {
        objc::raise_exception(m, "NSInvalidArgumentException", "NSFileCoordinator: the accessor block is nil");
    }
    let invoke = m.mem().read_u32(block + 12);
    let mut all = vec![block];
    all.extend_from_slice(args);
    m.call_guest(invoke, &all);
}

fn cancelled(m: &mut Machine, this: Id, err: GuestPtr) -> bool {
    if !m.objc.host::<Coordinator>(this).is_some_and(|c| c.cancelled) {
        return false;
    }
    if err != 0 {
        let e = super::error::new_error(m, "NSCocoaErrorDomain", 3072, "The operation was cancelled.");
        m.mem_mut().write_u32(err, e);
    }
    true
}

fn coordinate_one(m: &mut Machine) {
    let (this, _sel, url, _options, err, block): (Id, Sel, Id, u32, GuestPtr, GuestPtr) = m.args();
    if cancelled(m, this, err) {
        return;
    }
    check_presenters(m, this, &[url]);
    run_accessor(m, block, &[url]);
}

fn coordinate_two(m: &mut Machine) {
    let (this, _sel, url1, _options1, url2, _options2, err, block): (Id, Sel, Id, u32, Id, u32, GuestPtr, GuestPtr) = m.args();
    if cancelled(m, this, err) {
        return;
    }
    check_presenters(m, this, &[url1, url2]);
    run_accessor(m, block, &[url1, url2]);
}

fn item_did_move(m: &mut Machine) {
    let (this, _sel, old, new): (Id, Sel, Id, Id) = m.args();
    check_presenters(m, this, &[old, new]);
}

fn cancel(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if m.objc.host::<Coordinator>(this).is_none() {
        m.objc.set_host(this, Coordinator::default());
    }
    if let Some(c) = m.objc.host_mut::<Coordinator>(this) {
        c.cancelled = true;
    }
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSFileCoordinator",
    superclass: Some("NSObject"),
    class_methods: &[("addFilePresenter:", add_presenter), ("removeFilePresenter:", remove_presenter), ("filePresenters", file_presenters)],
    instance_methods: &[
        ("init", init),
        ("initWithFilePresenter:", init_with_presenter),
        ("coordinateReadingItemAtURL:options:error:byAccessor:", coordinate_one),
        ("coordinateWritingItemAtURL:options:error:byAccessor:", coordinate_one),
        ("coordinateReadingItemAtURL:options:writingItemAtURL:options:error:byAccessor:", coordinate_two),
        ("coordinateWritingItemAtURL:options:writingItemAtURL:options:error:byAccessor:", coordinate_two),
        ("itemAtURL:didMoveToURL:", item_did_move),
        ("cancel", cancel),
        ("dealloc", dealloc),
    ],
}];

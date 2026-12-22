use crate::objc::{self, ClassTemplate, Id, Sel, NIL};
use crate::uikit::{ext, ext_take};
use crate::Machine;
use appemulon_cpu::GuestPtr;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Context {
    items: Id,
}

fn items_of(m: &mut Machine, this: Id) -> Id {
    if ext::<Context>(m, this).items == NIL {
        let a = crate::foundation::array::new_array(m, &[]);
        ext::<Context>(m, this).items = a;
    }
    ext::<Context>(m, this).items
}

fn input_items(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = items_of(m, this);
    m.ret_u32(r);
}

fn complete_request(m: &mut Machine) {
    let (_this, _sel, _items, completion): (Id, Sel, Id, GuestPtr) = m.args();
    crate::foundation::runloop::call_block_later_raw(m, completion, &[0], &[]);
}

fn cancel_request(m: &mut Machine) {
    let (_this, _sel, error): (Id, Sel, Id) = m.args();
    if error == NIL {
        objc::raise_exception(m, "NSInvalidArgumentException", "-[NSExtensionContext cancelRequestWithError:]: error must not be nil");
    }
}

fn open_url(m: &mut Machine) {
    let (_this, _sel, url, completion): (Id, Sel, Id, GuestPtr) = m.args();
    let app = objc::msg_class(m, "UIApplication", "sharedApplication", &[]);
    let opened = url != NIL && app != NIL && objc::msg(m, app, "openURL:", &[url]) & 0xff != 0;
    crate::foundation::runloop::call_block_later_raw(m, completion, &[opened as u32], &[]);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(c) = ext_take::<Context>(m, this) {
        objc::release(m, c.items);
    }
    objc::free_object(m, this);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "NSExtensionContext",
    superclass: Some("NSObject"),
    class_methods: &[],
    instance_methods: &[
        ("inputItems", input_items),
        ("completeRequestReturningItems:completionHandler:", complete_request),
        ("cancelRequestWithError:", cancel_request),
        ("openURL:completionHandler:", open_url),
        ("dealloc", dealloc),
    ],
}];

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    #[test]
    fn extension_context_has_no_input_and_opens_urls_through_the_application() {
        let mut b = Bench::new();
        let c = b.class_msg("NSExtensionContext", "new", &[]);
        let items = b.msg(c, "inputItems", &[]);
        assert_eq!(b.msg(items, "count", &[]), 0);
        let text = b.string("http://example.com/");
        let url = b.class_msg("NSURL", "URLWithString:", &[text]);
        b.msg(c, "openURL:completionHandler:", &[url, 0]);
        b.msg(c, "completeRequestReturningItems:completionHandler:", &[0, 0]);
        b.msg(c, "release", &[]);
    }
}

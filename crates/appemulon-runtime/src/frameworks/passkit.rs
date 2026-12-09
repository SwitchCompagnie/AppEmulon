use crate::objc::{Class, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

fn library_available(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = crate::uikit::device() == crate::uikit::Device::IPhone4S || crate::dyld::minimum_os_major(m) >= 8;
    m.ret_bool(r);
}

fn library_passes(m: &mut Machine) {
    let (_this, _sel): (Id, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn library_passes_of_type(m: &mut Machine) {
    let (_this, _sel, _kind): (Id, Sel, u32) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn library_contains(m: &mut Machine) {
    let (_this, _sel, _pass): (Id, Sel, Id) = m.args();
    m.ret_bool(false);
}

fn library_pass_with_id(m: &mut Machine) {
    let (_this, _sel, _kind, _serial): (Id, Sel, Id, Id) = m.args();
    m.ret_u32(NIL);
}

pub const CLASSES: &[ClassTemplate] = &[ClassTemplate {
    name: "PKPassLibrary",
    superclass: Some("NSObject"),
    class_methods: &[("isPassLibraryAvailable", library_available)],
    instance_methods: &[
        ("passes", library_passes),
        ("passesOfType:", library_passes_of_type),
        ("containsPass:", library_contains),
        ("passWithPassTypeIdentifier:serialNumber:", library_pass_with_id),
    ],
}];

use crate::frameworks::DataFn;
use crate::objc::{ClassTemplate, Class, Sel};
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn controllers(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    let r = crate::foundation::array::new_array_autoreleased(m, &[]);
    m.ret_u32(r);
}

fn start_discovery(m: &mut Machine) {
    let (_cls, _sel, handler): (Class, Sel, GuestPtr) = m.args();
    if handler != 0 {
        crate::foundation::runloop::call_block_later(m, handler, &[]);
    }
}

fn stop_discovery(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
}

fn voip_allowed(m: &mut Machine) {
    let (_cls, _sel): (Class, Sel) = m.args();
    m.ret_bool(true);
}

fn cell(m: &mut Machine, s: &str) -> GuestPtr {
    let o = crate::foundation::string::get_or_constant(m, s);
    let c = m.alloc_static(4);
    m.mem_mut().write_u32(c, o);
    c
}

fn did_connect(m: &mut Machine) -> GuestPtr {
    cell(m, "GCControllerDidConnectNotification")
}

fn did_disconnect(m: &mut Machine) -> GuestPtr {
    cell(m, "GCControllerDidDisconnectNotification")
}

pub const DATA: &[(&str, DataFn)] = &[("_GCControllerDidConnectNotification", did_connect), ("_GCControllerDidDisconnectNotification", did_disconnect)];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate {
        name: "GCController",
        superclass: Some("NSObject"),
        class_methods: &[
            ("controllers", controllers),
            ("startWirelessControllerDiscoveryWithCompletionHandler:", start_discovery),
            ("stopWirelessControllerDiscovery", stop_discovery),
        ],
        instance_methods: &[],
    },
    ClassTemplate { name: "GKVoiceChat", superclass: Some("NSObject"), class_methods: &[("isVoIPAllowed", voip_allowed)], instance_methods: &[] },
];

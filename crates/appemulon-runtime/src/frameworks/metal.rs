use crate::{HostFn, Machine};

fn create_system_default_device(m: &mut Machine) {
    m.ret_u32(0);
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[("_MTLCreateSystemDefaultDevice", create_system_default_device)];

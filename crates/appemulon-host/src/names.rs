use crate::gl;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT_TEXTURE: AtomicU32 = AtomicU32::new(0x4000_0000);

pub fn reserved_texture(g: &gl::Gles2) -> u32 {
    let name = NEXT_TEXTURE.fetch_add(1, Ordering::Relaxed);
    let mut bound = 0i32;
    unsafe {
        g.GetIntegerv(gl::TEXTURE_BINDING_2D, &mut bound);
        g.BindTexture(gl::TEXTURE_2D, name);
        g.BindTexture(gl::TEXTURE_2D, bound as u32);
    }
    name
}

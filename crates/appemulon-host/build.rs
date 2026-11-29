use gl_generator::{Api, Fallbacks, Profile, Registry, StructGenerator};
use std::env;
use std::fs::File;
use std::path::Path;

fn main() {
    let dest = env::var("OUT_DIR").expect("OUT_DIR");
    let mut file = File::create(Path::new(&dest).join("gles_bindings.rs")).expect("bindings file");
    Registry::new(
        Api::Gles2,
        (3, 0),
        Profile::Core,
        Fallbacks::All,
        ["GL_EXT_texture_format_BGRA8888", "GL_OES_rgb8_rgba8"],
    )
    .write_bindings(StructGenerator, &mut file)
    .expect("write bindings");
    println!("cargo:rerun-if-changed=build.rs");
}

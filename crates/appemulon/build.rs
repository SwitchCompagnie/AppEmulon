fn main() {
    println!("cargo:rerun-if-changed=assets/appemulon.rc");
    println!("cargo:rerun-if-changed=assets/appemulon.ico");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            embed_resource::compile("assets/appemulon.rc", embed_resource::NONE).manifest_optional().expect("compile the icon resource");
        }
        Ok("macos") => println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path"),
        _ => {}
    }
}

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=icons");
    embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().unwrap();
    // GNU uses normal imports, as in topbar. Delay loading requires the MSVC linker.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") { return; }
    for dll in ["d2d1", "dwrite"] {
        println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg=delayimp.lib");
}

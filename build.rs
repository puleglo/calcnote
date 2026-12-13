fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "windows" {
        if env == "msvc" {
            println!("cargo:rustc-link-arg=/STACK:16777216");
        } else {
            println!("cargo:rustc-link-arg=-Wl,--stack,16777216");
        }
        #[cfg(windows)]
        {
            println!("cargo:rerun-if-changed=assets/icons/calcnote.rc");
            println!("cargo:rerun-if-changed=assets/icons/calcnote_app.ico");
            println!("cargo:rerun-if-changed=assets/icons/calcnote_file.ico");
            let _ = embed_resource::compile("assets/icons/calcnote.rc", embed_resource::NONE);
        }
    }
}

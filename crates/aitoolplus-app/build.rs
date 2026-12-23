fn main() {
    println!("cargo:rerun-if-changed=../../assets/aitoolplus_icon.ico");
    println!("cargo:rerun-if-env-changed=PROFILE");

    let profile = std::env::var("PROFILE").unwrap_or_default();
    if profile == "release" || profile == "runner" {
        if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
            println!("cargo:rustc-link-arg-bins=/OPT:REF");
        } else if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            println!("cargo:rustc-link-arg-bins=-Wl,--gc-sections");
        } else if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            println!("cargo:rustc-link-arg-bins=-Wl,-dead_strip");
        }
    }

    #[cfg(windows)]
    {
        if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
            let icon_path =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/aitoolplus_icon.ico");
            let mut res = winresource::WindowsResource::new();
            res.set_icon(
                icon_path
                    .to_str()
                    .expect("icon path must be valid UTF-8"),
            );
            res.set("ProductName", "AI ToolPlus");
            res.set("FileDescription", "AI ToolPlus - AI Coding Assistant Workbench");
            res.set("LegalCopyright", "GPL-3.0-or-later");
            res.compile()
                .expect("embed AI ToolPlus Windows icon resource");
        }
    }
}

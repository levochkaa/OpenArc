//! Compiles the WebKit layer (shim/openarc_webkit_mac.m) on macOS.

fn main() {
    println!("cargo:rerun-if-changed=shim");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // WebKit's completion handlers and delegate blocks take parameters the shim often has no use for.
        cc::Build::new()
            .file("shim/openarc_webkit_mac.m")
            .flag("-fobjc-arc")
            .flag("-Wno-unused-parameter")
            .compile("openarc_webkit_shim");
        println!("cargo:rustc-link-lib=framework=Cocoa");
        println!("cargo:rustc-link-lib=framework=WebKit");
    }
}

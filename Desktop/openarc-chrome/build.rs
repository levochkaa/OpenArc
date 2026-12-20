//! Compiles the layer over the Chrome engine's contract (Sources/Browser/ChromeEngine/BrowserChromeEngine.h).
//! The framework itself is loaded at run time, as the Mac app loads it.

fn main() {
    println!("cargo:rerun-if-changed=shim");
    println!("cargo:rerun-if-changed=../../Sources/Browser/BrowserPageHistory.h");
    println!("cargo:rerun-if-changed=../../Sources/Browser/ChromeEngine/BrowserChromeEngine.h");
    println!("cargo:rerun-if-changed=../../Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h");
    for file in ["BrowserMediaMessages.h", "BrowserProtectedMedia.h", "BrowserProtectedMedia.cc"] {
        println!("cargo:rerun-if-changed=../../Sources/Shared/{file}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .cpp(true)
            .std("c++20")
            .file("shim/openarc_chrome_mac.mm")
            .file("../../Sources/Shared/BrowserProtectedMedia.cc")
            .include("../../Sources")
            .flag("-fobjc-arc")
            .compile("openarc_chrome_shim");
        println!("cargo:rustc-link-lib=framework=Cocoa");
    }
}

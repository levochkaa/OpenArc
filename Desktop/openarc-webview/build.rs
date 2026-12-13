//! Compiles the WebKitGTK layer (shim/openarc_webview_gtk.c) on Linux against WebKitGTK 4.1's headers, which only the
//! build host needs: the layer loads the library with dlopen. Without the headers the crate builds without it, and
//! the shell offers no system web view.

fn main() {
    println!("cargo:rerun-if-changed=shim");
    println!("cargo::rustc-check-cfg=cfg(openarc_webview_gtk)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let Ok(output) = std::process::Command::new("pkg-config").args(["--cflags", "webkit2gtk-4.1"]).output() else {
        println!("cargo:warning=pkg-config is missing: the shell builds without WebKitGTK");
        return;
    };
    if !output.status.success() {
        println!(
            "cargo:warning=WebKitGTK 4.1's headers are missing (libwebkit2gtk-4.1-dev): the shell builds without it"
        );
        return;
    }
    let mut build = cc::Build::new();
    build.file("shim/openarc_webview_gtk.c").flag("-Wno-unused-parameter").flag("-Wno-deprecated-declarations");
    for flag in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        if let Some(path) = flag.strip_prefix("-I") {
            build.include(path);
        } else {
            build.flag(flag);
        }
    }
    build.compile("openarc_webview_gtk");
    println!("cargo:rustc-cfg=openarc_webview_gtk");
    println!("cargo:rustc-link-lib=dylib=X11");
    println!("cargo:rustc-link-lib=dylib=dl");
}

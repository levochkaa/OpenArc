//! Compiles the platform layer in shim/: Objective-C on macOS.

fn main() {
    println!("cargo:rerun-if-changed=shim");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        cc::Build::new().file("shim/openarc_native_x11.c").compile("openarc_native_x11");
        println!("cargo:rustc-link-lib=dylib=X11");
        println!("cargo:rustc-link-lib=dylib=Xext");
        println!("cargo:rustc-link-lib=dylib=X11-xcb");
        println!("cargo:rustc-link-lib=dylib=xcb");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("shim/openarc_native_mac.m")
            .file("shim/openarc_native_alert_mac.m")
            .file("shim/openarc_native_page_tools_mac.m")
            .file("shim/openarc_native_pip_mac.m")
            .file("shim/openarc_native_windows_mac.m")
            .file("shim/openarc_native_agent_mac.m")
            .file("shim/openarc_native_web_app_mac.m")
            .file("shim/openarc_native_bookmarks_mac.m")
            .file("shim/openarc_native_commands_mac.m")
            .file("shim/openarc_native_writing_tools_mac.m")
            .file("shim/openarc_native_intelligence_mac.m")
            .file("shim/openarc_native_updates_mac.m")
            .file("shim/openarc_native_devtools_mac.m")
            .file("shim/openarc_native_chat_mac.m")
            .file("shim/openarc_native_max_mac.m")
            .file("shim/openarc_native_screen_share_mac.m")
            .flag("-fobjc-arc")
            .compile("openarc_native_shim");
        // Settings, About and the welcome window.
        cc::Build::new()
            .file("shim/openarc_native_settings_mac.m")
            .flag("-fobjc-arc")
            .compile("openarc_native_settings");
        if std::env::var_os("CARGO_FEATURE_UI_CHECK").is_some() {
            cc::Build::new()
                .file("shim/openarc_native_ui_check_mac.m")
                .flag("-fobjc-arc")
                .compile("openarc_native_ui_check");
        }
        println!("cargo:rustc-link-lib=framework=Cocoa");
        println!("cargo:rustc-link-lib=framework=CoreServices");
        println!("cargo:rustc-link-lib=framework=ImageIO");
        println!("cargo:rustc-link-lib=framework=Quartz");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
        println!("cargo:rustc-link-lib=framework=SecurityInterface");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=ServiceManagement");
        println!("cargo:rustc-link-lib=framework=QuickLookThumbnailing");
        println!("cargo:rustc-link-lib=framework=UniformTypeIdentifiers");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
    }
}

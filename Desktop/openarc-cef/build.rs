//! Builds the C++ layer over CEF (shim/) and CEF's C++ wrapper library against the CEF binary
//! distribution: `OPENARC_CEF_DIR`, by default the repository's ThirdParty/cef/export.
//!
//! The wrapper is built with CMake once per distribution into Cargo's output folder, as a Release
//! library; the layer compiles with the same NDEBUG so the two agree on CEF's inline code.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repository = manifest_dir.join("../..").canonicalize().unwrap();
    let cef_dir =
        env::var_os("OPENARC_CEF_DIR").map(PathBuf::from).unwrap_or_else(|| repository.join("ThirdParty/cef/export"));
    let cef_dir = cef_dir.canonicalize().unwrap_or_else(|_| {
        panic!("no CEF distribution at {}: set OPENARC_CEF_DIR (docs/gpui-shell.md)", cef_dir.display())
    });
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();

    println!("cargo:rerun-if-env-changed=OPENARC_CEF_DIR");
    println!("cargo:rerun-if-changed=shim");
    println!("cargo:rerun-if-changed={}", cef_dir.join("include/cef_version.h").display());

    // Windows builds the wrapper from its sources with the same compiler as the layer (clang-cl under
    // cargo-xwin, or MSVC), so both agree on the C runtime; elsewhere CEF's CMake files build it.
    // A Mac build on another host (the Linux build host's cross-build) has no Darwin CMake toolchain, so `cc` builds
    // the wrapper there too.
    let cross_mac = target_os == "macos" && env::var("HOST").is_ok_and(|host| !host.contains("apple-darwin"));
    let wrapper = if target_os == "windows" {
        build_wrapper_with_cc(&cef_dir)
    } else if cross_mac {
        build_mac_wrapper_with_cc(&cef_dir)
    } else {
        build_wrapper(&cef_dir, &target_os)
    };

    let shared_sources = repository.join("Sources");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++20")
        .include(&cef_dir)
        .include(&shared_sources)
        .include(manifest_dir.join("shim"))
        .define("NDEBUG", None)
        .file(manifest_dir.join("shim/openarc_cef.cc"))
        .file(shared_sources.join("Shared/BrowserSchemes.cc"))
        .warnings(false);
    match target_os.as_str() {
        "macos" => {
            build
                .file(manifest_dir.join("shim/openarc_cef_mac.mm"))
                .flag("-fobjc-arc")
                .flag("-fno-exceptions")
                .flag("-fno-rtti");
        }
        "windows" => {
            build
                .file(manifest_dir.join("shim/openarc_cef_win.cc"))
                .define("NOMINMAX", None)
                .define("WIN32_LEAN_AND_MEAN", None)
                .define("UNICODE", None)
                .define("_UNICODE", None);
        }
        _ => {
            build.file(manifest_dir.join("shim/openarc_cef_linux.cc")).define("CEF_X11", None).flag("-fno-rtti");
        }
    }
    build.compile("openarc_cef_shim");

    if let Some(wrapper) = wrapper {
        println!("cargo:rustc-link-search=native={}", wrapper.parent().unwrap().display());
        println!("cargo:rustc-link-lib=static=cef_dll_wrapper");
    }
    match target_os.as_str() {
        // The framework is loaded at run time by CefScopedLibraryLoader.
        "macos" => {
            println!("cargo:rustc-link-lib=framework=Cocoa");
            println!("cargo:rustc-link-lib=c++");
        }
        "windows" => {
            println!("cargo:rustc-link-search=native={}", cef_dir.join("Release").display());
            println!("cargo:rustc-link-lib=dylib=libcef");
            for library in ["user32", "gdi32", "shell32", "ole32", "comdlg32", "advapi32"] {
                println!("cargo:rustc-link-lib=dylib={library}");
            }
        }
        _ => {
            println!("cargo:rustc-link-search=native={}", cef_dir.join("Release").display());
            println!("cargo:rustc-link-lib=dylib=cef");
            println!("cargo:rustc-link-lib=dylib=X11");
            println!("cargo:rustc-link-lib=stdc++");
        }
    }
    println!("cargo:rustc-env=OPENARC_CEF_DISTRIBUTION={}", cef_dir.display());
}

/// Builds `libcef_dll_wrapper` from its sources with `cc` (Windows). `cc` links it itself.
fn build_wrapper_with_cc(cef_dir: &Path) -> Option<PathBuf> {
    let mut sources = Vec::new();
    collect_sources(&cef_dir.join("libcef_dll"), &mut sources);
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include(cef_dir)
        .define("WRAPPING_CEF_SHARED", None)
        .define("NOMINMAX", None)
        .define("WIN32_LEAN_AND_MEAN", None)
        .define("UNICODE", None)
        .define("_UNICODE", None)
        .define("NDEBUG", None)
        .warnings(false)
        .files(sources)
        .compile("cef_dll_wrapper");
    None
}

/// Builds `libcef_dll_wrapper` from its sources with `cc` for a Mac target on another host. `cc` links it itself.
fn build_mac_wrapper_with_cc(cef_dir: &Path) -> Option<PathBuf> {
    let mut sources = Vec::new();
    collect_sources(&cef_dir.join("libcef_dll"), &mut sources);
    sources.retain(|path| !path.to_string_lossy().ends_with("_win.cc"));
    // The shell starts no sandbox, as the CMake build's USE_SANDBOX=OFF.
    sources.push(cef_dir.join("libcef_dll/wrapper/cef_scoped_library_loader_mac.mm"));
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include(cef_dir)
        .define("WRAPPING_CEF_SHARED", None)
        .define("NDEBUG", None)
        .flag("-fno-exceptions")
        .flag("-fno-rtti")
        .warnings(false)
        .files(sources)
        .compile("cef_dll_wrapper");
    None
}

fn collect_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_sources(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "cc")
            // Code signing checks for CEF's sandbox bootstrap, which the shell does not use.
            && !path.ends_with("cef_certificate_util_win.cc")
        {
            sources.push(path);
        }
    }
}

/// Builds `libcef_dll_wrapper` with CEF's own CMake files, once per CEF version.
fn build_wrapper(cef_dir: &Path, target_os: &str) -> Option<PathBuf> {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let build_dir = out_dir.join("cef-wrapper");
    let library_name = if target_os == "windows" { "libcef_dll_wrapper.lib" } else { "libcef_dll_wrapper.a" };
    let version = std::fs::read_to_string(cef_dir.join("include/cef_version.h")).unwrap();
    let stamp = build_dir.join("openarc-cef-version.h");
    let library = find_file(&build_dir, library_name);
    if let Some(library) = &library
        && std::fs::read_to_string(&stamp).is_ok_and(|built| built == version)
    {
        return Some(link_name(library, target_os));
    }

    // CEF's CMake files ask for Doxygen only to document; a stub keeps them from failing without it.
    let mut configure = Command::new("cmake");
    configure
        .arg("-S")
        .arg(cef_dir)
        .arg("-B")
        .arg(&build_dir)
        .arg("-G")
        .arg("Ninja")
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .arg("-DUSE_SANDBOX=OFF");
    if target_os == "macos" {
        configure.arg("-DPROJECT_ARCH=arm64");
    }
    if target_os == "windows" {
        configure.arg("-DCEF_RUNTIME_LIBRARY_FLAG=/MT");
    }
    run(&mut configure);
    run(Command::new("cmake")
        .arg("--build")
        .arg(&build_dir)
        .arg("--config")
        .arg("Release")
        .arg("--target")
        .arg("libcef_dll_wrapper"));
    std::fs::write(&stamp, version).unwrap();
    let library = find_file(&build_dir, library_name).expect("CMake built no libcef_dll_wrapper");
    Some(link_name(&library, target_os))
}

/// Cargo links `cef_dll_wrapper` by its usual name, so the library is copied to one.
fn link_name(library: &Path, target_os: &str) -> PathBuf {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let name = if target_os == "windows" { "cef_dll_wrapper.lib" } else { "libcef_dll_wrapper.a" };
    let destination = out_dir.join("lib").join(name);
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::copy(library, &destination).unwrap();
    destination
}

fn find_file(directory: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(directory).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|file| file == name) {
            return Some(path);
        }
    }
    None
}

fn run(command: &mut Command) {
    let status =
        command.status().unwrap_or_else(|error| panic!("cannot run {command:?}: {error} (CMake and Ninja are needed)"));
    assert!(status.success(), "{command:?} failed with {status}");
}

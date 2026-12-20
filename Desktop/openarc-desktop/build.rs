//! On Windows the executable carries the app's icon (the window's too: GPUI loads icon 1) and its version, from
//! `project.yml` unless `OPENARC_MARKETING_VERSION` and `OPENARC_BUILD_NUMBER` replace them, compiled with `llvm-rc`
//! (`RC` names another).

use std::path::Path;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resources();
    }
}

fn setting(name: &str, variable: &str, fallback: &str) -> String {
    println!("cargo:rerun-if-env-changed={variable}");
    if let Ok(value) = std::env::var(variable)
        && !value.is_empty()
    {
        return value;
    }
    // Cargo runs build scripts in the package folder. Keep its dependency relative so a
    // build cache moved between checkouts cannot keep watching the previous project.
    let project = Path::new("../../project.yml");
    println!("cargo:rerun-if-changed={}", project.display());
    std::fs::read_to_string(project)
        .unwrap_or_default()
        .lines()
        .find_map(|line| Some(line.trim().strip_prefix(name)?.strip_prefix(':')?.trim().trim_matches('"').to_owned()))
        .unwrap_or_else(|| fallback.to_owned())
}

fn windows_resources() {
    let manifest = std::env::current_dir().expect("package directory");
    let icon = manifest.join("windows/openarc.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-env-changed=RC");
    let version = setting("MARKETING_VERSION", "OPENARC_MARKETING_VERSION", "0.0.0");
    let build = setting("CURRENT_PROJECT_VERSION", "OPENARC_BUILD_NUMBER", "0");
    let mut numbers: Vec<u16> = version.split('.').map(|part| part.parse().unwrap_or(0)).collect();
    numbers.resize(3, 0);
    numbers.push(build.parse().unwrap_or(0));
    let numeric = numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let text = format!("{version} ({build})");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let script = out.join("openarc.rc");
    let resource = out.join("openarc.res");
    let icon_path = icon.display().to_string().replace('\\', "/");
    std::fs::write(
        &script,
        format!(
            r#"#pragma code_page(65001)
1 ICON "{icon_path}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "OpenArc"
      VALUE "FileDescription", "OpenArc"
      VALUE "FileVersion", "{text}"
      VALUE "InternalName", "openarc"
      VALUE "OriginalFilename", "openarc.exe"
      VALUE "ProductName", "OpenArc"
      VALUE "ProductVersion", "{text}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
        ),
    )
    .expect("write the resource script");
    let compiler = std::env::var("RC").unwrap_or_else(|_| "llvm-rc".to_owned());
    // By name, from their folder: llvm-rc reads a path that starts with `/U` or `/D` (a checkout under /Users) as
    // one of its options.
    let status = std::process::Command::new(&compiler)
        .current_dir(&out)
        .args(["/nologo", "/fo", "openarc.res", "openarc.rc"])
        .status()
        .unwrap_or_else(|error| panic!("cannot run {compiler} for the icon and version: {error}"));
    assert!(status.success(), "{compiler} failed on {}", script.display());
    println!("cargo:rustc-link-arg-bins={}", resource.display());
}

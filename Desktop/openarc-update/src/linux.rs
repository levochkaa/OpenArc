//! Linux: the AppImage replaces itself; an install a package manager owns only hears of an update, and a build run from
//! where it was built has no updater. The packages write which they are to `install-kind` beside the program
//! (`script/release_linux.sh`, `Packaging`).

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use anyhow::{Context, Result, ensure};

use crate::Staged;

/// The AppImage this process runs from, as its runtime says in `$APPIMAGE`.
fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|path| path.is_absolute() && path.is_file())
}

/// What `install-kind` beside the program says: `deb`, `rpm`, `appimage`, `pacman`, `nix` or `flatpak`.
fn install_kind() -> Option<String> {
    let kind = crate::edition::app_directory()?.join("install-kind");
    std::fs::read_to_string(kind).ok().map(|kind| kind.trim().to_owned())
}

/// Whether a release's package or AppImage put this build in place; a build run where it was built (or a check's) is
/// not.
pub fn installed() -> bool {
    appimage().is_some() || install_kind().is_some()
}

pub fn asset_kinds() -> &'static [&'static str] {
    if appimage().is_some() {
        return &["appimage"];
    }
    asset_kinds_of(install_kind().as_deref())
}

fn asset_kinds_of(install_kind: Option<&str>) -> &'static [&'static str] {
    match install_kind {
        // The last three are made from the release's .deb.
        Some("deb" | "pacman" | "nix" | "flatpak") => &["deb"],
        Some("rpm") => &["rpm"],
        // An AppImage unpacked and run from its folder, or a build run where it was built.
        _ => &[],
    }
}

/// Whether another package manager's recipe made this install from the default edition's .deb (Packaging/).
pub(crate) fn single_edition() -> bool {
    appimage().is_none() && single_edition_of(install_kind().as_deref())
}

fn single_edition_of(install_kind: Option<&str>) -> bool {
    matches!(install_kind, Some("pacman" | "nix" | "flatpak"))
}

/// Only an AppImage in a folder this user can write replaces itself.
pub fn can_install_in_place() -> bool {
    appimage().and_then(|image| image.parent().map(Path::to_path_buf)).is_some_and(|folder| writable(&folder))
}

fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".openarc-update-{}", std::process::id()));
    let made = std::fs::File::create(&probe).is_ok();
    std::fs::remove_file(&probe).ok();
    made
}

static ARGUMENTS: OnceLock<Vec<String>> = OnceLock::new();

/// The launch's command line, the program first. The Chrome engine rewrites its process's own (its title), so the
/// shell hands over the one it kept; without it the process's arguments count.
pub fn set_arguments(arguments: Vec<String>) {
    ARGUMENTS.set(arguments).ok();
}

/// The switches a relaunch keeps: a check's copy stays the same copy.
fn relaunch_arguments() -> Vec<String> {
    let arguments = ARGUMENTS.get().cloned().unwrap_or_else(|| std::env::args().collect());
    arguments
        .into_iter()
        .skip(1)
        .filter(|argument| {
            argument.starts_with("--runtime-suffix=")
                || argument.starts_with("--openarc-shell-log")
                || argument == "--no-activate"
                || argument == "--use-mock-keychain"
        })
        .collect()
}

/// Puts the staged AppImage in place of the running one: a copy beside it, then a rename over it, so the image is
/// whole at every moment and the running process keeps reading the old one, which stays open until it ends. With
/// `relaunch`, the new image starts once this process has ended (a launch before would hand itself to this one),
/// as the launch after an update ([`crate::RELAUNCH_SWITCH`]), without the variables named in `without`.
pub fn install(staged: &Staged, relaunch: bool, without: &[&str]) -> Result<()> {
    ensure!(staged.asset.kind == "appimage", "a {} update installs through the package manager", staged.asset.kind);
    let image = appimage().context("not running from an AppImage")?;
    staged.verify()?;
    let folder = image.parent().context("the AppImage has no folder")?;
    let name = image.file_name().context("the AppImage has no name")?.to_string_lossy().into_owned();
    let partial = folder.join(format!(".{name}.update"));
    std::fs::copy(&staged.path, &partial)
        .with_context(|| format!("cannot copy the update to {}", partial.display()))?;
    replace(&partial, &image)?;
    log::info!("installed update {} ({}) at {}", staged.version, staged.build, image.display());
    std::fs::remove_file(&staged.path).ok();
    if relaunch {
        relaunch_after_exit(&image, without)?;
    }
    Ok(())
}

/// Makes `partial` executable and renames it over `image`.
fn replace(partial: &Path, image: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let result = std::fs::set_permissions(partial, std::fs::Permissions::from_mode(0o755))
        .and_then(|()| std::fs::rename(partial, image));
    if let Err(error) = result {
        std::fs::remove_file(partial).ok();
        return Err(error).with_context(|| format!("cannot replace {}", image.display()));
    }
    Ok(())
}

/// A shell that waits for this process to end, then starts `image` with the relaunch's switches, in a session of its
/// own so the quit does not take it along.
fn relaunch_after_exit(image: &Path, without: &[&str]) -> Result<()> {
    use std::os::unix::process::CommandExt as _;
    let script = "while kill -0 \"$0\" 2>/dev/null; do sleep 0.2; done; exec \"$@\"";
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(script)
        .arg(std::process::id().to_string())
        .arg(image)
        // The person may have started the new image themselves meanwhile.
        .arg(crate::RELAUNCH_SWITCH)
        .args(relaunch_arguments())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for name in without {
        command.env_remove(name);
    }
    // SAFETY: setsid is async-signal-safe and touches only the child.
    unsafe {
        command.pre_exec(|| {
            unsafe extern "C" {
                fn setsid() -> i32;
            }
            setsid();
            Ok(())
        });
    }
    command.spawn().context("cannot start the updated AppImage")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_keeps_the_old_image_readable_and_leaves_no_partial() {
        let folder = std::env::temp_dir().join(format!("openarc-update-linux-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let image = folder.join("OpenArc.AppImage");
        std::fs::write(&image, b"old").unwrap();
        let open = std::fs::File::open(&image).unwrap();
        let partial = folder.join(".OpenArc.AppImage.update");
        std::fs::write(&partial, b"new").unwrap();
        replace(&partial, &image).unwrap();
        assert_eq!(std::fs::read(&image).unwrap(), b"new");
        assert!(!partial.exists());
        // The running image's open file still reads the old bytes.
        let mut old = String::new();
        std::io::Read::read_to_string(&mut &open, &mut old).unwrap();
        assert_eq!(old, "old");
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&image).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(writable(&folder));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn every_package_manager_hears_of_an_update() {
        for kind in ["deb", "pacman", "nix", "flatpak"] {
            assert_eq!(asset_kinds_of(Some(kind)), ["deb"], "{kind}");
        }
        assert!(["pacman", "nix", "flatpak"].into_iter().all(|kind| single_edition_of(Some(kind))));
        assert!([Some("deb"), Some("rpm"), Some("appimage"), None].into_iter().all(|kind| !single_edition_of(kind)));
        assert_eq!(asset_kinds_of(Some("rpm")), ["rpm"]);
        assert!(asset_kinds_of(Some("appimage")).is_empty());
        assert!(asset_kinds_of(None).is_empty());
    }

    #[test]
    fn a_relaunch_keeps_only_the_copys_switches() {
        set_arguments(
            ["openarc", "https://example.com", "--runtime-suffix=check", "--no-activate", "--incognito"]
                .map(str::to_owned)
                .to_vec(),
        );
        assert_eq!(relaunch_arguments(), ["--runtime-suffix=check", "--no-activate"]);
    }
}

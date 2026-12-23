//! Linux: whether AppArmor lets Chrome's sandbox start for a copy of the app from Nix, and what a person runs when it
//! does not. Ubuntu 23.10 and later let only programs with an AppArmor profile make the user namespaces that sandbox
//! needs. The .deb and .rpm install a profile and an AppImage's AppRun does without the sandbox; Nix cannot write to
//! `/etc`, and Chrome would end at start with "No usable sandbox!" in its log. The package brings the profile
//! (`Packaging/nix/apparmor-openarc`).

use std::path::Path;

const RESTRICTION: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";
const PROFILES: &str = "/etc/apparmor.d";
const STORE: &str = "/nix/store/";
/// The profile's name in the package, beside the program.
const PROFILE: &str = "apparmor-openarc";

/// The command that lets Chrome's sandbox start for the engine `executable`, where the system stops it.
pub(crate) fn missing_profile_command(executable: &Path) -> Option<String> {
    // Chrome runs without a sandbox, or with a setuid helper of the person's own.
    if std::env::var_os("OPENARC_CHROME_NO_SANDBOX").is_some_and(|value| value == "1")
        || std::env::var_os("CHROME_DEVEL_SANDBOX").is_some_and(|path| Path::new(&path).is_file())
    {
        return None;
    }
    command_for(executable, Path::new(RESTRICTION), Path::new(PROFILES))
}

fn command_for(executable: &Path, restriction: &Path, profiles: &Path) -> Option<String> {
    if !executable.starts_with(STORE) || std::fs::read_to_string(restriction).ok()?.trim() != "1" {
        return None;
    }
    let allowed = std::fs::read_dir(profiles)
        .ok()?
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .any(|text| allows_engine(&text));
    let profile = executable.parent()?.parent()?.join(PROFILE);
    (!allowed).then(|| {
        format!(
            "sudo install -m 644 {} {PROFILES}/openarc-nix && sudo apparmor_parser -r {PROFILES}/openarc-nix",
            profile.display()
        )
    })
}

/// Whether a profile file names the engine of a Nix package, or everything in the store.
fn allows_engine(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .any(|line| line.contains(STORE) && (line.contains("chrome-engine/chrome") || line.contains("/nix/store/** ")))
}

/// What the terminal and the journal say.
pub(crate) fn explanation(command: &str) -> String {
    format!(
        "OpenArc cannot start its Chrome engine yet. This system lets only programs with an AppArmor profile isolate \
         web pages in a sandbox, and Nix cannot install one. Run this once, then start OpenArc again:\n\n  {command}\n\n\
         More: https://github.com/levochkaa/OpenArc/blob/main/docs/nix.md"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGINE: &str = "/nix/store/abc-openarc-1.0-1/opt/openarc/chrome-engine/chrome";

    #[test]
    fn the_command_shows_only_where_the_sandbox_cannot_start() {
        let folder = std::env::temp_dir().join(format!("openarc-sandbox-{}", std::process::id()));
        let profiles = folder.join("apparmor.d");
        std::fs::create_dir_all(profiles.join("abstractions")).unwrap();
        let restriction = folder.join("restriction");
        let ask = |executable: &str| command_for(Path::new(executable), &restriction, &profiles);
        // No such setting in the kernel, as on Fedora or NixOS, then one turned off.
        assert_eq!(ask(ENGINE), None);
        std::fs::write(&restriction, "0\n").unwrap();
        assert_eq!(ask(ENGINE), None);

        std::fs::write(&restriction, "1\n").unwrap();
        // The .deb's profile names the .deb's engine alone.
        let packaged = include_str!("../../../script/release_linux/apparmor-openarc");
        std::fs::write(profiles.join("openarc"), packaged).unwrap();
        assert_eq!(
            ask(ENGINE).as_deref(),
            Some(
                "sudo install -m 644 /nix/store/abc-openarc-1.0-1/opt/openarc/apparmor-openarc \
                 /etc/apparmor.d/openarc-nix && sudo apparmor_parser -r /etc/apparmor.d/openarc-nix"
            )
        );
        assert_eq!(ask("/opt/openarc/chrome-engine/chrome"), None);

        let ours = include_str!("../../../Packaging/nix/apparmor-openarc");
        std::fs::write(profiles.join("openarc-nix"), ours).unwrap();
        assert_eq!(ask(ENGINE), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_profile_for_another_program_or_in_a_comment_does_not_count() {
        assert!(!allows_engine("profile other /nix/store/*-other-*/bin/other flags=(unconfined) {"));
        assert!(!allows_engine("# profile openarc-nix /nix/store/*-openarc-*/opt/openarc/chrome-engine/chrome {"));
        assert!(allows_engine("profile store /nix/store/** flags=(unconfined) {"));
    }
}

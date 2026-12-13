//! The Linux host installs seccomp itself. Probe the bundled executable without a plugin first.
//! The real launch repeats the setup and confirms confinement on fd 3 before QuickJS starts.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{CorePluginError, CorePluginLaunchRequest, PluginSandbox, inside_path, invalid};

pub(super) struct LinuxSandbox;

fn sibling(executable: &Path) -> Option<PathBuf> {
    let mut directory = executable.parent()?;
    if executable.file_name()? == "chrome" && directory.ends_with("chrome-engine") {
        directory = directory.parent()?;
    }
    Some(directory.join("openarc-plugin-host"))
}

/// Only the packaged helper, never a PATH lookup or a plugin-supplied executable.
pub fn linux_host() -> Option<PathBuf> {
    let host = sibling(&std::env::current_exe().ok()?)?;
    host.symlink_metadata().ok()?.is_file().then_some(host)
}

fn arguments(request: &CorePluginLaunchRequest) -> Result<Vec<String>, CorePluginError> {
    if !request.plugin_folder.starts_with('/') || !inside_path(&request.main) || !request.main.ends_with(".js") {
        return Err(invalid("Linux plugins need an absolute folder and a .js entry inside it"));
    }
    Ok(vec![
        request.host.clone(),
        "--linux-folder".into(),
        request.plugin_folder.clone(),
        "--linux-entry".into(),
        request.main.clone(),
        "--memory-mb".into(),
        request.memory_mb.clamp(16, 1024).to_string(),
    ])
}

impl PluginSandbox for LinuxSandbox {
    fn unavailable_reason(&self) -> Option<String> {
        let Some(host) = linux_host() else {
            return Some("The Linux plugin host is missing from this build.".into());
        };
        let supported = Command::new(host)
            .arg("--probe-linux-v1")
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        (!supported).then(|| "The Linux plugin host could not enable its seccomp sandbox.".to_owned())
    }

    fn command(&self, request: &CorePluginLaunchRequest) -> Result<Vec<String>, CorePluginError> {
        if let Some(reason) = self.unavailable_reason() {
            return Err(invalid(reason));
        }
        if linux_host().as_deref() != Some(Path::new(&request.host)) {
            return Err(invalid("Only the bundled Linux plugin host can run plugins."));
        }
        arguments(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_bundled_helper_can_be_probed_or_started() {
        let request = CorePluginLaunchRequest {
            host: "/not-the-bundled-host".into(),
            plugin_folder: "/config/plugins/example".into(),
            main: "main.js".into(),
            memory_mb: 128,
        };
        assert!(LinuxSandbox.command(&request).is_err());
    }

    #[test]
    fn both_linux_launchers_use_the_same_packaged_host() {
        for program in ["/app/openarc", "/app/chrome-engine/chrome"] {
            assert_eq!(sibling(Path::new(program)).unwrap(), Path::new("/app/openarc-plugin-host"));
        }
    }

    #[test]
    fn linux_argv_never_starts_an_older_host_with_main() {
        let mut request = CorePluginLaunchRequest {
            host: "/app/openarc-plugin-host".into(),
            plugin_folder: "/config/plugins/example".into(),
            main: "src/main.js".into(),
            memory_mb: 8192,
        };
        let argv = arguments(&request).unwrap();
        assert_eq!(
            &argv[1..],
            ["--linux-folder", "/config/plugins/example", "--linux-entry", "src/main.js", "--memory-mb", "1024"]
        );
        for name in ["/main.js", "src/../main.js", "main", ".hidden/main.js"] {
            request.main = name.into();
            assert!(arguments(&request).is_err());
        }
        request.main = "main.js".into();
        request.plugin_folder = "relative".into();
        assert!(arguments(&request).is_err());
    }
}

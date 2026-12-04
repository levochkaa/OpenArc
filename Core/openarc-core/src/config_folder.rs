//! The config folder: files a person writes by hand or keeps in a dotfiles repository (themes, plugins,
//! userscripts). The same place on every platform's terms, so a theme or a plugin carries between machines.
//!
//! - `OPENARC_CONFIG_DIR` wins when set (tests, isolated copies).
//! - macOS and Linux: `$XDG_CONFIG_HOME/openarc`, else `~/.config/openarc`.
//! - Windows: `%APPDATA%\OpenArc\config`.
//!
//! A copy started with `--runtime-suffix=NAME` keeps its own folder, `openarc-NAME` (`config-NAME` on Windows),
//! so a check never reads or writes the person's own files.

/// The platform the folder is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreConfigPlatform {
    Unix,
    Windows,
}

/// What the folder follows: the environment as the process sees it, and the copy's runtime suffix.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreConfigEnvironment {
    pub platform: CoreConfigPlatform,
    pub home: String,
    pub xdg_config_home: Option<String>,
    pub app_data: Option<String>,
    pub override_directory: Option<String>,
    pub runtime_suffix: Option<String>,
}

fn present(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

/// The config folder's path. Nothing is created.
#[uniffi::export(name = "core_config_directory")]
pub fn config_directory(environment: CoreConfigEnvironment) -> String {
    if let Some(directory) = present(&environment.override_directory) {
        return directory.trim_end_matches(['/', '\\']).to_owned();
    }
    let suffix = present(&environment.runtime_suffix);
    match environment.platform {
        CoreConfigPlatform::Unix => {
            let base = present(&environment.xdg_config_home)
                .filter(|path| path.starts_with('/'))
                .map(|path| path.trim_end_matches('/').to_owned())
                .unwrap_or_else(|| format!("{}/.config", environment.home.trim_end_matches('/')));
            match suffix {
                Some(suffix) => format!("{base}/openarc-{suffix}"),
                None => format!("{base}/openarc"),
            }
        }
        CoreConfigPlatform::Windows => {
            let base = present(&environment.app_data)
                .map(|path| path.trim_end_matches('\\').to_owned())
                .unwrap_or_else(|| format!("{}\\AppData\\Roaming", environment.home.trim_end_matches('\\')));
            match suffix {
                Some(suffix) => format!("{base}\\OpenArc\\config-{suffix}"),
                None => format!("{base}\\OpenArc\\config"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix() -> CoreConfigEnvironment {
        CoreConfigEnvironment {
            platform: CoreConfigPlatform::Unix,
            home: "/Users/me".into(),
            xdg_config_home: None,
            app_data: None,
            override_directory: None,
            runtime_suffix: None,
        }
    }

    #[test]
    fn follows_the_platform() {
        assert_eq!(config_directory(unix()), "/Users/me/.config/openarc");
        let xdg = CoreConfigEnvironment { xdg_config_home: Some("/x/conf/".into()), ..unix() };
        assert_eq!(config_directory(xdg), "/x/conf/openarc");
        let relative = CoreConfigEnvironment { xdg_config_home: Some("conf".into()), ..unix() };
        assert_eq!(config_directory(relative), "/Users/me/.config/openarc");
        let copy = CoreConfigEnvironment { runtime_suffix: Some("smoke".into()), ..unix() };
        assert_eq!(config_directory(copy), "/Users/me/.config/openarc-smoke");
        let chosen = CoreConfigEnvironment { override_directory: Some("/tmp/c/".into()), ..unix() };
        assert_eq!(config_directory(chosen), "/tmp/c");
        let windows = CoreConfigEnvironment {
            platform: CoreConfigPlatform::Windows,
            home: "C:\\Users\\me".into(),
            app_data: Some("C:\\Users\\me\\AppData\\Roaming".into()),
            ..unix()
        };
        assert_eq!(config_directory(windows), "C:\\Users\\me\\AppData\\Roaming\\OpenArc\\config");
    }
}

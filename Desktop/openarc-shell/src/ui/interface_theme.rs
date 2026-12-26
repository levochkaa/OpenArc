//! The interface theme picked in Settings ▸ Appearance ▸ Theme, `openarc themes use` or `config.json` (docs/plugins.md):
//! `<config>/themes/<name>.json`, or a theme a plugin that is on offers (`plugin:<plugin>/<id>`), which the core reads
//! and checks. Its colors go over the chrome's for each
//! appearance (`Theme::for_window`); a color role the shell does not draw is skipped. The choice and the file are
//! read again at most once a second as windows draw, and at once after Settings changes them.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, SystemTime},
};

use openarc_core::chrome_theme::{CoreChromeTheme, config_theme_name, parse};

use crate::clock::Instant;

const RECHECK: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Cached {
    checked: Option<Instant>,
    /// What the theme was read from: `config.json`'s and the theme file's change times.
    source: Option<(Option<SystemTime>, Option<SystemTime>)>,
    /// The theme's file: a plugin's goes when the plugin turns off.
    file: Option<std::path::PathBuf>,
    theme: Option<Rc<CoreChromeTheme>>,
}

thread_local! {
    static CACHED: RefCell<Cached> = RefCell::new(Cached::default());
    /// Counts the themes put in effect, so each window takes a new one's sidebar width once.
    static GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times a theme was put in effect; a window that saw another count takes the theme's sidebar width.
pub fn generation() -> u64 {
    GENERATION.with(std::cell::Cell::get)
}

/// What a theme put in effect changes besides the look, as the Mac app's `onActivate`: where the address shows.
/// The sidebar's width each window takes as it draws (`generation`).
fn activate(theme: &CoreChromeTheme) {
    if let Some(place) = &theme.address_field {
        crate::ui::settings::prefs::set_flag(crate::ui::window::SITE_TOOLBAR_KEY, place == "toolbar");
    }
    GENERATION.with(|generation| generation.set(generation.get() + 1));
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
}

/// The file of the theme called `name`: the folder's, or a plugin's while the plugin is on.
pub fn theme_file(name: &str) -> Option<std::path::PathBuf> {
    if name.starts_with("plugin:") {
        crate::plugins::theme_file(name)
    } else {
        Some(crate::userscripts::config_folder().join("themes").join(format!("{name}.json")))
    }
}

/// The themes to pick from: the folder's, by name, then those of the plugins that are on.
pub fn available() -> Vec<String> {
    let folder = crate::userscripts::config_folder().join("themes");
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.extend(crate::plugins::theme_names());
    names
}

/// The theme in effect, if one is picked and its file reads.
pub fn current() -> Option<Rc<CoreChromeTheme>> {
    CACHED.with(|cached| {
        let mut cached = cached.borrow_mut();
        if cached.checked.is_some_and(|checked| checked.elapsed() < RECHECK) {
            return cached.theme.clone();
        }
        cached.checked = Some(Instant::now());
        let folder = crate::userscripts::config_folder();
        let config = folder.join("config.json");
        let config_time = modified(&config);
        let name = std::fs::read_to_string(&config).ok().and_then(config_theme_name);
        // A plugin's theme counts only while the plugin is on.
        let file = name.as_deref().and_then(theme_file).map(|path| {
            #[cfg(windows)]
            if name.as_deref().is_some_and(|key| key.starts_with("plugin:")) {
                let time =
                    openarc_native::plugin_sandbox::open_file(&path).and_then(|file| file.metadata()?.modified()).ok();
                return (time, path);
            }
            (modified(&path), path)
        });
        let source = (config_time, file.as_ref().and_then(|(time, _)| *time));
        if cached.source == Some(source) && cached.file == file.as_ref().map(|(_, path)| path.clone()) {
            return cached.theme.clone();
        }
        cached.source = Some(source);
        cached.file = file.as_ref().map(|(_, path)| path.clone());
        cached.theme = name.zip(file).and_then(|(name, (_, path))| {
            #[cfg(windows)]
            let json = if name.starts_with("plugin:") {
                crate::plugins::read_plugin_file(&path, 1 << 20).ok()?
            } else {
                std::fs::read_to_string(&path).ok()?
            };
            #[cfg(not(windows))]
            let json = std::fs::read_to_string(&path).ok()?;
            match parse(name.clone(), json) {
                Ok(theme) => {
                    for problem in &theme.problems {
                        log::warn!("theme {name}: {problem}");
                    }
                    activate(&theme);
                    Some(Rc::new(theme))
                }
                Err(error) => {
                    log::warn!("theme {name}: {error}");
                    None
                }
            }
        });
        cached.theme.clone()
    })
}

/// Reads the choice again at the next draw, as after Settings changed it.
pub fn reload() {
    CACHED.with(|cached| cached.borrow_mut().checked = None);
}

//! The interface theme picked in Settings ▸ General ▸ Theme, `openarc themes use` or `config.json` (docs/plugins.md):
//! `<config>/themes/<name>.json`, which the core reads and checks. Its colors go over the chrome's for each
//! appearance (`Theme::for_window`); a color role the shell does not draw is skipped. The choice and the file are
//! read again at most once a second as windows draw, and at once after Settings changes them.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

use openarc_core::chrome_theme::{CoreChromeTheme, config_theme_name, parse};

const RECHECK: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Cached {
    checked: Option<Instant>,
    /// What the theme was read from: `config.json`'s and the theme file's change times.
    source: Option<(Option<SystemTime>, Option<SystemTime>)>,
    theme: Option<Rc<CoreChromeTheme>>,
}

thread_local! {
    static CACHED: RefCell<Cached> = RefCell::new(Cached::default());
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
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
        // Themes plugins offer (`plugin:<plugin>/<id>`) need the plugins, which the shell does not run.
        let file = name.as_ref().filter(|name| !name.starts_with("plugin:")).map(|name| {
            let path = folder.join("themes").join(format!("{name}.json"));
            (modified(&path), path)
        });
        let source = (config_time, file.as_ref().and_then(|(time, _)| *time));
        if cached.source == Some(source) {
            return cached.theme.clone();
        }
        cached.source = Some(source);
        cached.theme = name.zip(file).and_then(|(name, (_, path))| {
            let json = std::fs::read_to_string(&path).ok()?;
            match parse(name.clone(), json) {
                Ok(theme) => {
                    for problem in &theme.problems {
                        log::warn!("theme {name}: {problem}");
                    }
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

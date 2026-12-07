//! `openarc scripts`, `openarc themes` and `openarc plugins` against the config folder (docs/plugins.md), as the
//! AppKit interface's `BrowserAgentService+Customize` answers them; plugins run in their hosts (`crate::plugins`).

use std::path::Path;

use openarc_core::{chrome_theme, userscripts as core_scripts};
use serde_json::{Map, Value, json};

use super::{Answer, Params, find, open, required, run, text, windows};
use crate::userscripts;

// MARK: - Userscripts

pub(super) async fn scripts(cx: &gpui::AsyncApp, method: &str, params: &Params) -> Answer {
    let folder = userscripts::folder();
    match method {
        "scripts.list" => {
            let read = userscripts::read_with_problems(&folder, 0);
            Ok(json!({
                "folder": folder.to_string_lossy(),
                "scripts": read.scripts.iter().map(describe).collect::<Vec<_>>(),
                "problems": read.problems.iter()
                    .map(|problem| json!({"file": problem.file_name, "message": problem.message}))
                    .collect::<Vec<_>>(),
                "status": status(cx, &folder),
            }))
        }
        "scripts.install" => {
            let source = required(params, "source")?;
            let install = core_scripts::prepare_install(source.to_owned(), text(params, "name").map(str::to_owned))
                .map_err(|error| error.to_string())?;
            let path = folder.join(&install.file_name);
            std::fs::create_dir_all(&folder)
                .and_then(|()| std::fs::write(&path, source))
                .map_err(|error| format!("The script could not be written to {}: {error}.", path.display()))?;
            Ok(json!({
                "name": install.name,
                "slug": install.slug,
                "path": path.to_string_lossy(),
                "warnings": install.warnings,
                "status": status(cx, &folder),
            }))
        }
        "scripts.uninstall" => {
            let name = required(params, "name")?;
            let read = userscripts::read_with_problems(&folder, 0);
            let file = core_scripts::file_for(read.scripts, name.to_owned())
                .ok_or_else(|| format!("No installed script is called {name}. openarc scripts list shows them."))?;
            let path = folder.join(file);
            std::fs::remove_file(&path)
                .map_err(|error| format!("{} could not be removed: {error}.", path.display()))?;
            Ok(json!({"path": path.to_string_lossy(), "status": status(cx, &folder)}))
        }
        "scripts.test" => test_script(cx, params).await,
        _ => Err(format!("Unknown command {method}. Run `openarc scripts help`.")),
    }
}

fn describe(script: &core_scripts::CoreUserScript) -> Value {
    json!({
        "slug": script.slug,
        "name": script.name,
        "version": script.version,
        "file": script.file_name,
        "runAt": script.run_at,
        "world": if script.isolated_world { "isolated" } else { "page" },
        "patterns": script.patterns,
        "warnings": script.warnings,
    })
}

/// How loading the scripts went, by profile. The Chrome engine's pages take them as each document starts, with
/// nothing to load, so it reports nothing, as in the AppKit interface; the shell's other engines run none.
fn status(cx: &gpui::AsyncApp, folder: &Path) -> Value {
    let any = !userscripts::read_with_problems(folder, 0).scripts.is_empty();
    let engine = cx.update(|cx| windows::engine(cx).map(|(engine, _)| engine.name()));
    match engine {
        Some(name) if any && name != "chrome" => {
            json!({"Default": format!("error: the shell's {name} pages run no userscripts")})
        }
        _ => json!({}),
    }
}

/// Opens the address in a background tab, runs the script's code once there and closes the tab again.
async fn test_script(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let source = required(params, "source")?;
    let address = text(params, "url")
        .map(str::to_owned)
        .or_else(|| core_scripts::test_url(source.to_owned()))
        .ok_or("The script's @match has wildcards in its host; pass --url <address> to try it on.")?;
    let warnings = core_scripts::prepare_install(source.to_owned(), None).map_err(|error| error.to_string())?.warnings;
    let mut open_params = Map::new();
    open_params.insert("url".into(), address.clone().into());
    open_params.insert("background".into(), true.into());
    if let Some(profile) = params.get("profile") {
        open_params.insert("profile".into(), profile.clone());
    }
    let opened = open(cx, &open_params).await?;
    let tab = opened.get("tab").and_then(Value::as_str).ok_or("The test tab didn't open.")?.to_owned();
    let found = cx.update(|cx| find(&tab, cx));
    let answer = match found.as_ref().and_then(|found| found.tab.page) {
        Some(page) => run(cx, page, &core_scripts::test_harness(source.to_owned())).await.ok(),
        None => None,
    };
    let url = cx.update(|cx| find(&tab, cx)).map_or(address, |found| found.tab.url);
    if let Some(found) = found {
        cx.update(|cx| found.window.update(cx, |view, window, cx| view.agent_close(&tab, window, cx)).ok());
    }
    let strings = |name: &str| answer.as_ref().and_then(|answer| answer.get(name)).cloned().unwrap_or(json!([]));
    Ok(json!({
        "url": url,
        "ran": answer.as_ref().is_some_and(Value::is_object),
        "matches": core_scripts::runs_on(source.to_owned(), url.clone()),
        "logs": strings("logs"),
        "errors": strings("errors"),
        "warnings": warnings,
    }))
}

// MARK: - Themes

/// `<config>/themes`, the theme files' names without `.json`, and `config.json`.
fn themes_folder() -> (std::path::PathBuf, Vec<String>, std::path::PathBuf) {
    let config = userscripts::config_folder();
    let folder = config.join("themes");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_file())
                .filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    (folder, names, config.join("config.json"))
}

pub(super) fn themes(cx: &gpui::AsyncApp, method: &str, params: &Params) -> Answer {
    let (folder, available, config_file) = themes_folder();
    match method {
        "themes.list" => {}
        "themes.use" => {
            let name = text(params, "name").map(str::to_owned);
            if let Some(name) = name.as_ref().filter(|name| !available.contains(name)) {
                return Err(format!("No theme is called {name}. Themes live in {}.", folder.display()));
            }
            let config = std::fs::read_to_string(&config_file).unwrap_or_default();
            let written = chrome_theme::config_with_theme(config, name).map_err(|error| error.to_string())?;
            if let Some(parent) = config_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&config_file, written)
                .map_err(|error| format!("{} could not be written: {error}.", config_file.display()))?;
            // The windows take it at once, as after Settings.
            crate::ui::interface_theme::reload();
            cx.update(crate::ui::window::windows::redraw_all);
        }
        _ => return Err(format!("Unknown command {method}. Run `openarc themes help`.")),
    }
    let chosen = std::fs::read_to_string(&config_file).ok().and_then(chrome_theme::config_theme_name);
    let mut problems = Vec::new();
    let active = chosen.as_ref().and_then(|name| {
        let path = folder.join(format!("{name}.json"));
        let Ok(json) = std::fs::read_to_string(&path) else {
            problems.push(format!("config.json picks the theme {name}, and themes/{name}.json doesn't exist"));
            return None;
        };
        match chrome_theme::parse(name.clone(), json) {
            Ok(theme) => {
                problems.extend(theme.problems.iter().cloned());
                Some(theme)
            }
            Err(error) => {
                problems.push(error.to_string());
                None
            }
        }
    });
    // What the sidebar draws with now, so a check can see the theme took: the shell takes a theme's colors, and its
    // sizes and parts stay its own.
    let applied = json!({
        "rowHeight": points(crate::ui::theme::ROW_HEIGHT),
        "rowRadius": points(crate::ui::theme::ROW_RADIUS),
        "rowFontSize": points(crate::ui::theme::ROW_FONT_SIZE),
        "hidden": Vec::<String>::new(),
    });
    Ok(json!({
        "folder": folder.to_string_lossy(),
        "themes": available,
        "active": active.as_ref().map(|theme| theme.name.clone()),
        "chosen": chosen,
        "problems": problems,
        "applied": applied,
    }))
}

/// A size in points, whole ones without a fraction, as the AppKit interface writes them.
fn points(size: gpui::Pixels) -> Value {
    let points = f64::from(f32::from(size));
    if points.fract() == 0. { (points as i64).into() } else { points.into() }
}

// MARK: - Plugins

/// `openarc plugins`, as the Mac app's `BrowserAgentService.plugins` answers it (`crate::plugins`): `enable` shows
/// the consent panel and waits for the person.
pub(super) async fn plugins(cx: &gpui::AsyncApp, method: &str, params: &Params) -> Answer {
    let name = || params.get("name").and_then(Value::as_str).filter(|name| !name.is_empty());
    match method {
        "plugins.list" => Ok(cx.update(crate::plugins::list)),
        "plugins.enable" => {
            let name = name().ok_or("Name the plugin: `openarc plugins enable <name>`.")?;
            crate::plugins::enable(name, cx).await?;
            let running = cx.update(|cx| crate::plugins::is_running(name, cx));
            Ok(json!({ "enabled": name, "running": running }))
        }
        "plugins.disable" => {
            let name = name().ok_or("Name the plugin: `openarc plugins disable <name>`.")?;
            cx.update(|cx| crate::plugins::disable(name, cx));
            Ok(json!({ "disabled": name }))
        }
        "plugins.run" => {
            let name = name().ok_or("Name the plugin: `openarc plugins run <name> <command>`.")?;
            let command = params
                .get("command")
                .and_then(Value::as_str)
                .ok_or("Name the command: `openarc plugins run <name> <command>`.")?;
            Ok(json!({ "result": crate::plugins::run(name, command, cx).await? }))
        }
        _ => Err(format!("Unknown command {method}. Run `openarc plugins help`.")),
    }
}

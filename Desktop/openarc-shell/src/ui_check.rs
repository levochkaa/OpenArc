//! The windowless check: plays a file of `openarc ui` commands in the shell's real browser window, which is on no
//! screen, over pages that need no engine ([`crate::stand_in_pages`]). `script/ui_journeys.py --windowless` starts one process of it
//! for each regression journey, so what one leaves behind never reaches another.
//!
//! GPUI's test platform holds the windows and its clock, which moves only here, together with the interface's own
//! ([`crate::clock`]): a wait takes no time and every run is the same. The commands go through the code that serves
//! the `openarc` tool, so a file does here what it does in the app. What only the system or an engine draws or
//! decides is out of sight: a page over a control, a system menu, real keys, the page itself.

mod wander;

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::ExitCode,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{App, HeadlessAppContext};
use openarc_agent_cli::CoreAgentCliCommand;
use openarc_core::web_apps::WebAppConfiguration;
use serde_json::{Map, Value, json};

use crate::{
    agent,
    session::{ProfileStorage, Session, SessionStorage as _},
    stand_in_pages::Pages,
    ui,
};

/// How far the clock moves at once, and the longest a command may take on it.
const TICK: Duration = Duration::from_millis(5);
/// How long the session and the preferences may take to be written, as before a person quits.
const SAVE_TIME: Duration = Duration::from_secs(3);
const COMMAND_LIMIT: Duration = Duration::from_secs(60);

const USAGE: &str = "ui_check --pages FOLDER [--pictures FOLDER] [--failure PICTURE] [--again STEPS] \
    [--updated-from VERSION] [--web-app URL] \
    [--ui-press-protected] [--show-onboarding] FILE
ui_check --pages FOLDER --wander SEED --steps COUNT [--failure PICTURE] [FILE]";

struct Options {
    /// The files the check's site serves.
    pages: PathBuf,
    /// Where a picture of the window goes after each command.
    pictures: Option<PathBuf>,
    /// The picture of the window a command failed in; what it held goes into a text file beside it.
    failure: Option<PathBuf>,
    /// Whether OpenArc starts as for someone new, with the welcome in front.
    welcome: bool,
    /// The version run before this one, when OpenArc starts as after an update.
    updated_from: Option<String>,
    /// The address whose installed app starts instead of the browser.
    web_app: Option<String>,
    /// The steps played before OpenArc was quit and started again, when this is such a start.
    again: Option<usize>,
    /// After the file, if there is one: the seed of a walk through whatever shows, and its steps ([`wander`]).
    wander: Option<(u64, usize)>,
    file: String,
}

impl Options {
    fn parse(mut arguments: impl Iterator<Item = String>) -> Option<Self> {
        let (mut pages, mut pictures, mut failure, mut again, mut file) = (None, None, None, None, None);
        let (mut welcome, mut updated_from, mut web_app) = (false, None, None);
        let (mut seed, mut steps) = (None, 200);
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--pages" => pages = Some(arguments.next()?.into()),
                "--pictures" => pictures = Some(arguments.next()?.into()),
                "--failure" => failure = Some(arguments.next()?.into()),
                "--again" => again = Some(arguments.next()?.parse().ok()?),
                "--show-onboarding" => welcome = true,
                "--updated-from" => updated_from = Some(arguments.next()?),
                "--web-app" => web_app = Some(arguments.next()?),
                "--wander" => seed = Some(arguments.next()?.parse().ok()?),
                "--steps" => steps = arguments.next()?.parse().ok()?,
                // Read where it counts, `agent::service::ui::tests_protected`.
                "--ui-press-protected" => {}
                // AppKit's own arguments, such as `-AppleLanguages (en)`.
                _ if argument.starts_with('-') => _ = arguments.next()?,
                _ => file = Some(argument),
            }
        }
        let wander = seed.map(|seed| (seed, steps));
        let file = if wander.is_some() { file.unwrap_or_default() } else { file? };
        Some(Self { pages: pages?, pictures, failure, welcome, updated_from, web_app, again, wander, file })
    }
}

/// Plays the file the arguments name. Prints `step N, <command>: <what went wrong>`, or how many steps passed.
pub fn main() -> ExitCode {
    let Some(options) = Options::parse(std::env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let data = crate::launch::data_directory();
    openarc_native::settings::keep_apart_from_the_person(&data);
    let folders = [data.join("Chrome"), data.join("Session")];
    if let Err(error) = std::fs::create_dir_all(folders[0].join("Default")).and(std::fs::create_dir_all(&folders[1])) {
        eprintln!("{}: {error}", data.display());
        return ExitCode::from(2);
    }
    crate::launch::set_folders(&folders[0], Some(&folders[1]));
    match play(&options) {
        Ok(steps) => {
            println!("{steps} steps");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            println!("{problem}");
            ExitCode::FAILURE
        }
    }
}

fn play(options: &Options) -> Result<usize, String> {
    let written = if options.file.is_empty() { Vec::new() } else { steps_of(&options.file)? };
    let mut check = Check::open(options)?;
    let played = options.again.unwrap_or_default();
    for (index, step) in written.iter().enumerate() {
        let line = step["line"].as_str().unwrap_or_default().to_owned();
        let failure = check.run(step).err();
        if let Some(folder) = &options.pictures {
            check.picture(&folder.join(format!("{:03}.png", played + index + 1)))?;
        }
        if let Some(failure) = failure {
            if let Some(path) = &options.failure {
                check.keep_failure(path)?;
            }
            return Err(format!("step {}, {line}: {failure}", played + index + 1));
        }
    }
    if let Some((seed, steps)) = options.wander {
        return wander::walk(&mut check, seed, steps).map_err(|problem| {
            if let Some(path) = &options.failure {
                check.keep_failure(path).ok();
            }
            problem
        });
    }
    check.wait(SAVE_TIME);
    Ok(written.len())
}

/// The commands of a file, as `openarc ui run` sends them.
fn steps_of(file: &str) -> Result<Vec<Value>, String> {
    let steps = match openarc_agent_cli::command(vec!["ui".into(), "run".into(), file.to_owned()]) {
        CoreAgentCliCommand::Request { params, .. } => {
            serde_json::from_str::<Value>(&params).map_err(|error| error.to_string())?["steps"].take()
        }
        CoreAgentCliCommand::Failure { message } => return Err(message),
        other => return Err(format!("not a file of commands: {other:?}")),
    };
    Ok(steps.as_array().cloned().unwrap_or_default())
}

struct Check {
    cx: HeadlessAppContext,
}

impl Check {
    fn open(options: &Options) -> Result<Self, String> {
        let folder = crate::launch::data_directory().join("Session");
        let storage = ProfileStorage::open(&folder).map_err(|error| format!("No session: {error:#}."))?;
        let snapshot = storage.load().map_err(|error| format!("The session did not load: {error:#}."))?;
        let mut cx = HeadlessAppContext::with_platform(
            gpui_platform::current_text_system(),
            Arc::new(ui::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        let (sender, events) = async_channel::unbounded();
        let engine = Rc::new(Pages::new(
            options.pages.clone(),
            || ui::downloads::folder_of(crate::profiles::WINDOW_PROFILE).0,
            sender,
        ));
        if let Some(url) = &options.web_app {
            cx.update(|cx| {
                install(cx);
                ui::window::windows::open_web_app(web_app(url), engine, events, true, cx);
            });
            let check = Self { cx };
            check.tick();
            return Ok(check);
        }
        let window = cx
            .update(|cx| {
                install(cx);
                if let Some(version) = &options.updated_from {
                    ui::whats_new::record_launch_after(version);
                }
                let session = Session::new(snapshot);
                let window = ui::window::windows::open_for_check(
                    session,
                    Rc::new(storage),
                    engine,
                    events,
                    options.welcome,
                    cx,
                )?;
                if options.welcome {
                    ui::onboarding::open_welcome(cx);
                }
                anyhow::Ok(window)
            })
            .map_err(|error| format!("The window did not open: {error:#}."))?;
        if !options.welcome {
            cx.update_window(window.into(), |_, window, _| window.activate_window()).ok();
        }
        let mut check = Self { cx };
        check.tick();
        // A new profile starts with the command bar up; a journey starts without.
        if options.again.is_none() && !options.welcome {
            check.request("ui.press", json!({"key": "Escape"}))?;
        }
        Ok(check)
    }

    fn tick(&self) {
        self.cx.run_until_parked();
        crate::clock::advance(TICK);
        self.cx.advance_clock(TICK);
        self.cx.run_until_parked();
    }

    fn wait(&self, time: Duration) {
        for _ in 0..time.as_millis() / TICK.as_millis() {
            self.tick();
        }
    }

    /// Runs one command of a batch; what went wrong.
    fn run(&mut self, step: &Value) -> Result<(), String> {
        let answer = self.request("ui.run", json!({"steps": [step]}))?;
        if let Some(error) = answer[0]["error"].as_str() {
            return Err(error.to_owned());
        }
        let result = &answer[0]["result"];
        if result["unnamed"].as_u64().is_some_and(|count| count > 0) {
            return Err(format!("no role or name: {}", result["list"]));
        }
        Ok(())
    }

    /// Serves a request as from the `openarc` tool, moving the clock until it is answered.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let answer = Rc::new(RefCell::new(None));
        let slot = answer.clone();
        let params = params.as_object().cloned().unwrap_or_else(Map::new);
        let method = method.to_owned();
        self.cx.update(|cx| {
            cx.spawn(async move |cx| {
                let done = agent::service::handle(cx, method, params, None).await;
                *slot.borrow_mut() = Some(done);
            })
            .detach();
        });
        let mut left = COMMAND_LIMIT.as_millis() / TICK.as_millis();
        while answer.borrow().is_none() {
            if left == 0 {
                return Err(format!("no answer in {} seconds", COMMAND_LIMIT.as_secs()));
            }
            left -= 1;
            self.tick();
        }
        answer.take().unwrap_or_else(|| Err("no answer".into()))
    }

    /// The window as it is now, and what it holds in a text file beside the picture.
    fn keep_failure(&mut self, path: &Path) -> Result<(), String> {
        self.picture(path)?;
        std::fs::write(path.with_extension("txt"), self.outline()?).map_err(|error| error.to_string())
    }

    /// Every control in every window, a line each.
    fn outline(&mut self) -> Result<String, String> {
        let shown = self.request("ui.snapshot", json!({"ids": true, "full": true}))?;
        Ok(shown["snapshot"].as_str().unwrap_or_default().to_owned())
    }

    fn picture(&mut self, path: &Path) -> Result<(), String> {
        self.request("ui.screenshot", json!({"path": path.to_string_lossy()})).map(|_| ())
    }
}

/// What [`ui::install`] sets up for the browser window itself: no socket, hot key, network or system menu.
/// The app of the page at `url`, as installing it writes one.
fn web_app(url: &str) -> WebAppConfiguration {
    WebAppConfiguration {
        identifier: "app.openarc.check".into(),
        name: "Check App".into(),
        start_url: url.into(),
        scope_url: url.rsplit_once('/').map_or(url, |(folder, _)| folder).to_owned() + "/",
        profile_directory_name: crate::profiles::WINDOW_PROFILE.into(),
        profile_name: crate::profiles::WINDOW_PROFILE.into(),
        host_bundle_path: String::new(),
        bundle_path: String::new(),
        manifest_url: None,
        application_id_url: None,
        app_description: None,
        display_mode: None,
        theme_color: None,
        background_color: None,
        icon_url: None,
    }
}

fn install(cx: &mut App) {
    ui::theme::choose_ui_font(cx);
    ui::bind_keys(cx);
    ui::install_window_actions(cx);
    ui::window::favorite_numbers::install(cx);
    ui::settings::install(cx);
    ui::dialogs::install(cx);
    ui::about::install(cx);
    ui::task_manager::install(cx);
    ui::onboarding::install(cx);
    crate::chat::install(cx);
    cx.set_global(agent::Agents::default());
    ui::window::menu_commands::install(cx);
}

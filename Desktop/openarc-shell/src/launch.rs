//! The process: the engine owns it and runs the UI message loop; GPUI is attached to that loop and draws
//! the whole interface, the way an engine's own UI would.

use std::{path::PathBuf, rc::Rc};

#[cfg(feature = "cef")]
use crate::engine::CefEngine;
use crate::{
    engine::{EngineKind, PageEngine, PageEngines, PageEvent, switching::EngineSetup},
    session::{ProfileStorage, Session, SessionStorage},
    ui,
};

/// The engine a launch runs on.
#[derive(Clone, Debug, Default)]
pub enum EngineChoice {
    #[default]
    Cef,
    /// OpenArc's Chrome engine. macOS: Chrome's framework binary and the arguments `ChromeMain` gets. Windows and
    /// Linux: Chrome's executable, which then loads the shell's library (`arguments` go to it too).
    Chrome { framework_binary: String, arguments: Vec<String> },
}

/// Where CEF finds itself and keeps the profile.
#[derive(Clone, Debug, Default)]
pub struct CefSettings {
    /// macOS: Chromium Embedded Framework.framework.
    pub framework_dir: Option<String>,
    /// macOS: the app bundle whose Frameworks folder holds the helpers.
    pub main_bundle: Option<String>,
    /// Windows and Linux: the executable that runs CEF's other processes.
    pub browser_subprocess: Option<String>,
    pub root_cache: String,
    pub cache: String,
    pub locale: Option<String>,
}

#[cfg(feature = "cef")]
impl From<&CefSettings> for openarc_cef::Settings {
    fn from(settings: &CefSettings) -> Self {
        Self {
            framework_dir: settings.framework_dir.clone(),
            main_bundle: settings.main_bundle.clone(),
            browser_subprocess: settings.browser_subprocess.clone(),
            root_cache: settings.root_cache.clone(),
            cache: settings.cache.clone(),
            locale: settings.locale.clone(),
        }
    }
}

/// OpenArc's data folder on Windows and Linux: `%LOCALAPPDATA%\OpenArc` on Windows, `$XDG_DATA_HOME/openarc`
/// elsewhere. `OPENARC_DATA_DIR` replaces it, as an isolated copy for checks does; a Windows build compiled with
/// `OPENARC_APP_ID` (a test install beside a real one) uses that name instead of `OpenArc`.
/// Windows and Linux: the Chromium engine Settings ▸ General ▸ Engine picked (`BrowserChromiumEngine`, "chrome" for
/// the Chrome engine), read from the preferences in `data` before anything starts, so `openarc-desktop` launches on
/// it without `--openarc-engine=`. (macOS reads its own defaults.)
pub fn saved_chromium_engine(data: &std::path::Path) -> Option<String> {
    openarc_native::settings::set_preferences_file(data.join("Preferences"));
    crate::ui::settings::prefs::text(crate::ui::settings::prefs::key::CHROMIUM_ENGINE)
}

/// The process's command line, as `std::env::args()` would give it: in Chrome's process on Windows and Linux the one
/// Chrome handed over, which survives Chrome's rewrite of its process title (`openarc_chrome::process_args`).
pub fn args() -> Vec<String> {
    openarc_chrome::process_args()
}

pub fn data_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("OPENARC_DATA_DIR") {
        return PathBuf::from(directory);
    }
    if cfg!(windows)
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        return PathBuf::from(local).join(option_env!("OPENARC_APP_ID").unwrap_or("OpenArc"));
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(data).join("openarc");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".local/share/openarc")
}

/// Where the shell finds its engine and the profile.
#[derive(Clone, Debug, Default)]
pub struct LaunchOptions {
    /// The process's arguments, the program's path first.
    pub args: Vec<String>,
    pub engine: EngineChoice,
    pub cef: CefSettings,
    /// The folder of the profile's session database; `None` keeps the session in memory.
    pub session_directory: Option<PathBuf>,
}

/// What the window needs once the engine is up.
struct Startup {
    /// An installed site's app the launch is for (`--web-app-bundle=`): its window alone, its session in memory.
    web_app: Option<openarc_core::web_apps::WebAppConfiguration>,
    storage: Option<Rc<dyn SessionStorage>>,
    snapshot: Option<openarc_core::sync::model::CoreSessionSnapshot>,
    activate: bool,
    /// The engines the bundle carries and where Ladybird keeps its profile.
    engines: EngineSetup,
}

impl Startup {
    fn new(options: &LaunchOptions) -> Self {
        // The engine's profile: CEF's root cache, or the Chrome engine's own folder elsewhere.
        let user_data = if options.cef.root_cache.is_empty() {
            data_directory().join("Chrome")
        } else {
            PathBuf::from(&options.cef.root_cache)
        };
        ui::favicons::set_profile(user_data.join("Default"));
        crate::profiles::set_root(user_data.clone());
        if let Some(session) = &options.session_directory {
            // Windows and Linux keep the preferences beside the session; macOS keeps them in the app's defaults.
            if let Some(data) = session.parent() {
                openarc_native::settings::set_preferences_file(data.join("Preferences"));
            }
            ui::window::media::set_captures(session.join("Captures"));
            crate::easels::set_directory(session.join("Easels"));
            ui::window::windows::set_records_file(session.join("windows.json"));
        }
        let web_app = openarc_core::web_apps::web_app_bundle_configuration(&options.args);
        let storage: Option<Rc<dyn SessionStorage>> =
            if web_app.is_some() { None } else { options.session_directory.as_deref() }.and_then(|directory| {
                ProfileStorage::open(directory)
                    .map(|storage| Rc::new(storage) as Rc<dyn SessionStorage>)
                    .map_err(|error| log::error!("the session stays in memory: {error:#}"))
                    .ok()
            });
        let snapshot = storage.as_ref().and_then(|storage| {
            storage.load().map_err(|error| log::error!("cannot read the session: {error:#}")).ok().flatten()
        });
        // Automated checks start the app in the background; it must never take the front.
        let activate = !options.args.iter().any(|arg| arg == "--no-activate");
        if !activate && cfg!(target_os = "macos") {
            // Such a window stands for one a person looks at, though others cover it (`send_to_back`): its frames
            // come from the display's link, which keeps ticking while it is covered (ThirdParty/gpui/patches).
            // SAFETY: read only by GPUI on this thread when it opens a window; nothing else reads it.
            unsafe { std::env::set_var("GPUI_MACOS_DISPLAY_LINK", "cv") };
        }
        let engines =
            EngineSetup::for_bundle(options.cef.main_bundle.as_deref(), &options.cef.root_cache, &options.args);
        Self { web_app, storage, snapshot, activate, engines }
    }

    /// The process's engines: `launch`, of `kind`, whose events go to `sender`, as those of the engines that start
    /// beside it will ([`PageEngines`]); new pages open on the engine the launch or the settings pick.
    fn engines(
        &self,
        launch: Rc<dyn PageEngine>,
        kind: EngineKind,
        sender: async_channel::Sender<PageEvent>,
    ) -> Rc<dyn PageEngine> {
        let engines = PageEngines::install(launch, kind, self.engines.clone(), sender);
        engines.activate_initial();
        engines
    }

    /// Opens the window on `application`, which runs on the engine's loop from here on.
    fn open(
        self,
        application: gpui::Application,
        launch: (Rc<dyn PageEngine>, EngineKind),
        sender: async_channel::Sender<PageEvent>,
        events: async_channel::Receiver<PageEvent>,
    ) -> gpui::ApplicationHandle {
        application.with_assets(ui::assets::Assets).run_embedded(move |cx| {
            ui::install(cx);
            let engine = self.engines(launch.0, launch.1, sender);
            if let Some(configuration) = self.web_app {
                ui::open_web_app(configuration, engine, events, self.activate, cx);
                return;
            }
            ui::updates::start(cx);
            let session = Session::new(self.snapshot);
            if let Err(error) = ui::open_window(session, self.storage, engine, events, self.activate, cx) {
                log::error!("cannot open a window: {error:#}");
                cx.quit();
            }
        })
    }
}

/// Runs the shell until it quits and returns the process's exit code.
pub fn run(options: LaunchOptions) -> i32 {
    // Pages move between holder views and pop-ups close while AppKit's Touch Bar finder watches them.
    openarc_native::guard_touch_bar_finder();
    // Windows and Linux start CEF's other processes from this executable.
    #[cfg(feature = "cef")]
    if matches!(options.engine, EngineChoice::Cef)
        && let Some(code) = openarc_cef::execute_process(&options.args)
    {
        return code;
    }
    init_logging();
    // Linux: a second launch on the profile hands its links to the shell already running and ends.
    if crate::instance::forward(&options.args) {
        return 0;
    }
    // The link that starts the app comes as it finishes launching, before the shell's first window.
    openarc_native::page_tools::capture_launch_links();
    if options.args.iter().any(|arg| arg == "--openarc-shell-ui-only") {
        // The window on GPUI's own loop, without an engine: a check of the interface alone.
        let (sender, receiver) = async_channel::unbounded();
        let startup = Startup::new(&options);
        let application = gpui_platform::application().with_assets(ui::assets::Assets);
        application.run(move |cx| {
            ui::install(cx);
            let session = Session::new(startup.snapshot);
            let engine = PageEngines::install(
                Rc::new(crate::engine::NoEngine),
                EngineKind::None,
                EngineSetup::default(),
                sender,
            );
            if let Err(error) = ui::open_window(session, None, engine, receiver, startup.activate, cx) {
                log::error!("cannot open a window: {error:#}");
            }
        });
        return 0;
    }
    #[cfg(target_os = "macos")]
    if options.args.iter().any(|arg| arg == "--openarc-engine=webkit") {
        return run_on_webkit(options);
    }
    log::info!("starting the GPUI shell on {:?}", options.engine);
    match options.engine.clone() {
        #[cfg(feature = "cef")]
        EngineChoice::Cef => run_on_cef(options),
        #[cfg(not(feature = "cef"))]
        EngineChoice::Cef => {
            log::error!("this build of the shell has no CEF");
            1
        }
        EngineChoice::Chrome { framework_binary, arguments } => run_on_chrome(options, &framework_binary, &arguments),
    }
}

#[cfg(feature = "cef")]
fn run_on_cef(options: LaunchOptions) -> i32 {
    if !openarc_cef::load_library() {
        log::error!("cannot load the Chromium Embedded Framework");
        return 1;
    }
    #[cfg(target_os = "macos")]
    let application = gpui_platform::attached_macos_application(|| {
        crate::engine::switching::quit_side_engines();
        openarc_cef::quit();
    });
    #[cfg(target_os = "windows")]
    let application = match gpui_platform::attached_windows_application(openarc_cef::quit) {
        Ok(application) => application,
        Err(error) => {
            log::error!("GPUI did not start: {error:#}");
            return 1;
        }
    };
    #[cfg(target_os = "linux")]
    let application = gpui_platform::attached_linux_application(|| {
        log::debug!("closing CEF's pages to quit");
        openarc_cef::quit();
    });
    #[cfg(target_os = "macos")]
    if !openarc_cef::prepare_application() {
        log::error!("cannot make NSApp GPUI's application class");
        return 1;
    }

    let (sender, receiver) = async_channel::unbounded();
    let engine_sender = sender.clone();
    let initialized = openarc_cef::initialize(&options.args, &(&options.cef).into(), move |event| {
        // The window reads the channel on the main thread, outside CEF's callback.
        sender.try_send(CefEngine::event(event)).ok();
    });
    if !initialized {
        log::error!("CEF did not start");
        return 1;
    }
    let handle =
        Startup::new(&options).open(application, (Rc::new(CefEngine), EngineKind::Cef), engine_sender, receiver);
    // GPUI's event loop runs on CEF's: a task when its descriptor turns readable, and a short tick for work it
    // queued without one.
    #[cfg(target_os = "linux")]
    match gpui_platform::attached_event_loop_fd() {
        Some(fd) => openarc_cef::watch_fd(fd, 16, || {
            gpui_platform::dispatch_attached();
        }),
        None => log::error!("GPUI's event loop is not running"),
    }
    openarc_cef::run_message_loop();
    openarc_cef::shutdown();
    // GPUI's windows are gone with the process; tearing the app down after CEF adds nothing.
    std::mem::forget(handle);
    0
}

#[cfg(target_os = "macos")]
fn run_on_chrome(options: LaunchOptions, framework_binary: &str, arguments: &[String]) -> i32 {
    use crate::engine::ChromeEngine;

    if !openarc_chrome::load(framework_binary) {
        log::error!("cannot load the Chrome engine from {framework_binary}");
        return 1;
    }
    let startup = Startup::new(&options);
    let (sender, receiver) = async_channel::unbounded();
    let engine_sender = sender.clone();
    // The built-in blocker, which the engine takes before it starts.
    crate::content_blocking::reload_settings();
    openarc_chrome::set_request_filter(crate::content_blocking::should_block);
    // The app's openarc:// pages: an Easel's or a note's empty page, which the window draws over.
    openarc_chrome::set_scheme_pages(|host| {
        use openarc_core::web::internal_pages::{app_scheme_page_html, app_scheme_page_status};
        openarc_chrome::SchemePage::Html(app_scheme_page_status(host.to_owned()), app_scheme_page_html(host.to_owned()))
    });
    openarc_chrome::run(
        arguments,
        move |event| {
            sender.try_send(ChromeEngine::event(event)).ok();
        },
        move || {
            // NSApp is Chrome's own application class, which its message pump needs; GPUI keeps to its delegate.
            let application = gpui_platform::attached_macos_application(|| {
                crate::engine::switching::quit_side_engines();
                openarc_chrome::quit();
            });
            let handle =
                startup.open(application, (Rc::new(ChromeEngine), EngineKind::Chrome), engine_sender, receiver);
            std::mem::forget(handle);
        },
    )
}

/// Chrome's features the shell turns off for its process. Outside a desktop session (a bare X server, no
/// XDG_CURRENT_DESKTOP) the desktop portal can be on the bus with no desktop to show its print dialog on: Chrome asks it
/// and the page waits for the answer forever. Chrome's own (GTK) print dialog shows there instead.
#[cfg(not(target_os = "macos"))]
fn chrome_feature_switches() -> Vec<String> {
    let bare_x_server = cfg!(target_os = "linux")
        && std::env::var_os("XDG_CURRENT_DESKTOP").is_none_or(|desktop| desktop.is_empty());
    let mut switches =
        if bare_x_server { vec!["--disable-features=LinuxXdgPrintPortal".to_owned()] } else { Vec::new() };
    // An AppImage cannot carry Chrome's setuid sandbox helper; its AppRun sets this where the system forbids the
    // user namespaces Chrome's own sandbox needs, which would stop Chrome at start (script/release_linux/AppRun).
    if cfg!(target_os = "linux") && std::env::var_os("OPENARC_CHROME_NO_SANDBOX").is_some_and(|value| value == "1") {
        log::warn!("no user namespaces for Chrome's sandbox: its pages run unsandboxed");
        switches.push("--no-sandbox".to_owned());
    }
    switches
}

/// Windows and Linux: Chrome owns the process, so the shell hands it over: Chrome's executable starts with the
/// shell's library (`--openarc-shell`), which it loads once its browser runs ([`attach_to_chrome`]).
#[cfg(not(target_os = "macos"))]
fn run_on_chrome(options: LaunchOptions, executable: &str, arguments: &[String]) -> i32 {
    let directory = std::path::Path::new(executable).parent().map(PathBuf::from).unwrap_or_default();
    let library = directory.join(if cfg!(windows) { "openarc_chrome_shell.dll" } else { "libopenarc_chrome_shell.so" });
    let data = data_directory();
    let mut command = std::process::Command::new(executable);
    command
        .arg(format!("--openarc-shell={}", library.display()))
        .arg(format!("--user-data-dir={}", data.join("Chrome").display()))
        .args(["--no-startup-window", "--no-first-run", "--no-default-browser-check"])
        .args(chrome_feature_switches())
        .args(crate::instance::chrome_switches(&options.args))
        .args(arguments)
        // The shell's own switches (logging, --no-activate, a copy's --runtime-suffix, which keeps its sign-ins
        // apart) reach it through Chrome's command line, and so do unpacked extensions to load and a check's silent
        // output (pages play into a stand-in stream, which still measures their sound).
        .args(options.args.iter().skip(1).filter(|arg| {
            arg.starts_with("--openarc-shell-")
                || *arg == "--no-activate"
                || arg.starts_with("--runtime-suffix=")
                || arg.starts_with("--load-extension=")
                || *arg == "--disable-audio-output"
        }));
    log::info!("handing the process to Chrome: {command:?}");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = command.exec();
        log::error!("cannot start Chrome's engine {executable}: {error}");
        1
    }
    #[cfg(windows)]
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            log::error!("cannot start Chrome's engine {executable}: {error}");
            1
        }
    }
}

/// Windows and Linux: the shell in Chrome's process, which loaded its library and calls this on its UI thread once
/// the browser has started. The engine's table is installed (`openarc_chrome::embed::install`). Returns 0 when the
/// window is open; Chrome's loop runs it from here on.
#[cfg(not(target_os = "macos"))]
pub fn attach_to_chrome(args: Vec<String>) -> i32 {
    use crate::engine::EmbeddedChromeEngine;

    init_logging();
    let data = data_directory();
    let options = LaunchOptions {
        args,
        engine: EngineChoice::Chrome { framework_binary: String::new(), arguments: Vec::new() },
        cef: CefSettings::default(),
        session_directory: Some(data.join("Session")),
    };
    log::info!("starting the GPUI shell in Chrome's process");
    let quit = || openarc_chrome::embed::quit();
    #[cfg(target_os = "windows")]
    let application = match gpui_platform::attached_windows_application(quit) {
        Ok(application) => application,
        Err(error) => {
            log::error!("GPUI did not start: {error:#}");
            return 1;
        }
    };
    #[cfg(target_os = "linux")]
    let application = gpui_platform::attached_linux_application(quit);
    let (sender, receiver) = async_channel::unbounded();
    let engine_sender = sender.clone();
    openarc_chrome::embed::set_events(move |event| {
        sender.try_send(EmbeddedChromeEngine::event(event)).ok();
    });
    // The built-in blocker, as on the Mac, and an app's link, which opens its app instead of loading in the page.
    crate::content_blocking::reload_settings();
    openarc_chrome::embed::set_request_filter(crate::content_blocking::should_block);
    openarc_chrome::embed::set_hands_over(|page, url, _main_frame| crate::app_links::hand_over(page, url));
    let handle = Startup::new(&options).open(
        application,
        (Rc::new(EmbeddedChromeEngine), EngineKind::Chrome),
        engine_sender,
        receiver,
    );
    follow_download_folder();
    #[cfg(target_os = "linux")]
    match gpui_platform::attached_event_loop_fd() {
        Some(fd) => openarc_chrome::embed::watch_fd(fd, 16, || {
            gpui_platform::dispatch_attached();
        }),
        None => log::error!("GPUI's event loop is not running"),
    }
    // GPUI's app lives for the rest of the process, which Chrome ends.
    std::mem::forget(handle);
    0
}

/// Windows and Linux: Chrome saves downloads into the folder Settings chose, also after it changes, as the Mac app
/// tells its engine.
#[cfg(not(target_os = "macos"))]
fn follow_download_folder() {
    let apply = || {
        let (folder, _) = ui::downloads::folder();
        openarc_chrome::embed::set_download_directory(&folder.to_string_lossy());
    };
    apply();
    openarc_native::settings::observe_defaults(apply);
}

/// macOS: WebKit pages on GPUI's own loop; no Chromium is loaded.
#[cfg(target_os = "macos")]
fn run_on_webkit(options: LaunchOptions) -> i32 {
    use crate::engine::WebKitEngine;

    log::info!("starting the GPUI shell on WebKit");
    let startup = Startup::new(&options);
    let (sender, receiver) = async_channel::unbounded();
    gpui_platform::application().with_assets(ui::assets::Assets).run(move |cx| {
        ui::install(cx);
        let webkit = WebKitEngine::start(0, startup.engines.cache_root.clone(), sender.clone());
        // Ladybird starts beside WebKit on GPUI's loop when the settings pick it; Chromium needs a relaunch.
        let engine = startup.engines(Rc::new(webkit), EngineKind::WebKit, sender);
        let session = Session::new(startup.snapshot);
        if let Err(error) = ui::open_window(session, startup.storage, engine, receiver, startup.activate, cx) {
            log::error!("cannot open a window: {error:#}");
            cx.quit();
        }
    });
    0
}

/// Writes the shell's log to stderr, or to the file `--openarc-shell-log-file=PATH` names (Windows and Linux
/// checks start the shell without a terminal).
struct ShellLogger {
    file: Option<std::sync::Mutex<std::fs::File>>,
    /// `--openarc-shell-log=all` logs every library's records too, at debug.
    everything: bool,
}

impl log::Log for ShellLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record) {
        // The shell's own records at the chosen level; GPUI's and the rest only when they warn.
        let ours = record.target().starts_with("openarc");
        if !self.enabled(record.metadata()) || (!ours && !self.everything && record.level() > log::Level::Warn) {
            return;
        }
        let line = format!("[openarc-shell {} {}] {}\n", record.level(), record.target(), record.args());
        match &self.file {
            Some(file) => {
                if let Ok(mut file) = file.lock() {
                    use std::io::Write as _;
                    let _ = file.write_all(line.as_bytes());
                }
            }
            None => eprint!("{line}"),
        }
    }

    fn flush(&self) {}
}

fn argument_value(name: &str) -> Option<String> {
    args().into_iter().find_map(|arg| arg.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')).map(str::to_owned))
}

fn init_logging() {
    let file = argument_value("--openarc-shell-log-file")
        .and_then(|path| std::fs::OpenOptions::new().create(true).append(true).open(path).ok());
    let everything = argument_value("--openarc-shell-log").as_deref() == Some("all");
    let logger: &'static ShellLogger =
        Box::leak(Box::new(ShellLogger { file: file.map(std::sync::Mutex::new), everything }));
    if log::set_logger(logger).is_ok() {
        // OPENARC_SHELL_LOG=debug logs input and page events too.
        let debug = std::env::var("OPENARC_SHELL_LOG").is_ok_and(|level| level == "debug")
            || args().into_iter().any(|arg| arg == "--openarc-shell-log=debug" || arg == "--openarc-shell-log=all");
        log::set_max_level(if debug { log::LevelFilter::Debug } else { log::LevelFilter::Info });
    }
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}\n{}", std::backtrace::Backtrace::force_capture());
    }));
}

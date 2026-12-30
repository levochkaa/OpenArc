//! The process: the engine owns it and runs the UI message loop; GPUI is attached to that loop and draws
//! the whole interface, the way an engine's own UI would.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use crate::{
    engine::{EngineKind, PageEngine, PageEngines, PageEvent, switching::EngineSetup},
    session::{ProfileStorage, Session, SessionStorage},
    ui,
};

/// The engine a launch runs on.
#[derive(Clone, Debug, Default)]
pub enum EngineChoice {
    /// OpenArc's Chrome engine. macOS: Chrome's framework binary and the arguments `ChromeMain` gets. Windows and
    /// Linux: Chrome's executable, which then loads the shell's library (`arguments` go to it too).
    Chrome { framework_binary: String, arguments: Vec<String> },
    /// No Chromium: WebKit on the Mac, the system's web view (WebView2, WebKitGTK) on Windows and Linux, on GPUI's own
    /// loop. A bundle without Chrome or a launch with a secondary engine selected.
    #[default]
    WebKit,
}

/// Where the app's bundle is and where the Chromium engine keeps its profile.
#[derive(Clone, Debug, Default)]
pub struct ProfilePaths {
    /// macOS: the app bundle whose Frameworks folder holds the engines.
    pub main_bundle: Option<String>,
    /// macOS: the Chrome engine's data folder (`…/OpenArc/CEF` or `CEF-<suffix>`, a name kept from earlier builds so
    /// profiles stay in place). Empty on Windows and Linux, where it is `Chrome` in [`data_directory`].
    pub root_cache: String,
}

/// Windows and Linux, before anything starts: profiles of builds that also carried CEF move to the Chrome engine,
/// the only Chromium engine now. The Chromium engine setting (`BrowserChromiumEngine`) becomes "chrome", and CEF's
/// profile folder (`CEF` in `data`) becomes the Chrome engine's (`Chrome`) where the Chrome engine has none yet: one
/// Chromium opens the other's profile, so sign-ins, history and extensions stay. (The Mac app migrates its own
/// defaults; its Chrome engine already keeps its profile in `CEF`.)
#[cfg(not(target_os = "macos"))]
fn migrate_from_cef(data: &std::path::Path) {
    use crate::ui::settings::prefs::{self, key};
    openarc_native::settings::set_preferences_file(data.join("Preferences"));
    if prefs::text(key::CHROMIUM_ENGINE).as_deref() != Some("chrome") {
        prefs::set_text(key::CHROMIUM_ENGINE, Some("chrome"));
    }
    let (cef, chrome) = (data.join("CEF"), data.join("Chrome"));
    if cef.is_dir() && !chrome.exists() {
        match std::fs::rename(&cef, &chrome) {
            Ok(()) => log::info!("moved CEF's profile to the Chrome engine's, {}", chrome.display()),
            Err(error) => log::error!("cannot move CEF's profile to {}: {error}", chrome.display()),
        }
    }
}

/// The process's command line, as `std::env::args()` would give it: in Chrome's process on Windows and Linux the one
/// Chrome handed over, which survives Chrome's rewrite of its process title (`openarc_chrome::process_args`).
pub fn args() -> Vec<String> {
    openarc_chrome::process_args()
}

/// An isolated shell may update its own preferences, never the desktop's shared handlers.
pub(crate) fn may_change_system_handlers() -> bool {
    !crate::WINDOWLESS && allows_system_handlers(&args())
}

fn allows_system_handlers(args: &[String]) -> bool {
    !args.iter().any(|arg| arg == "--no-activate" || arg.starts_with("--runtime-suffix="))
}

#[test]
fn isolated_launches_leave_system_handlers_alone() {
    assert!(allows_system_handlers(&["openarc".into(), "file:///tmp/a.html".into()]));
    for option in ["--no-activate", "--runtime-suffix=check"] {
        assert!(!allows_system_handlers(&["openarc".into(), option.into()]));
    }
}

/// OpenArc's data folder on Windows and Linux: `%LOCALAPPDATA%\OpenArc` on Windows, `$XDG_DATA_HOME/openarc`
/// elsewhere. `OPENARC_DATA_DIR` replaces it, as an isolated copy for checks does; a Windows build compiled with
/// `OPENARC_APP_ID` (a test install beside a real one) uses that name instead of `OpenArc`, and the Microsoft Store's
/// package keeps its data in its own folder.
pub fn data_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("OPENARC_DATA_DIR") {
        return PathBuf::from(directory);
    }
    if let Some(directory) = openarc_native::store_package::data_directory() {
        return directory;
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
    pub profile: ProfilePaths,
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
    ladybird_clear_failed: bool,
}

/// Names the folders the shell keeps its data in, before anything reads them.
pub(crate) fn set_folders(user_data: &Path, session: Option<&Path>) {
    ui::favicons::set_profile(user_data.join("Default"));
    crate::profiles::set_root(user_data.to_owned(), session.map(Path::to_owned));
    if let Some(session) = session {
        // Windows and Linux keep the preferences beside the session; macOS keeps them in the app's defaults.
        if let Some(data) = session.parent() {
            openarc_native::settings::set_preferences_file(data.join("Preferences"));
        }
        ui::window::media::set_captures(session.join("Captures"));
        crate::easels::set_directory(session.join("Easels"));
        ui::window::windows::set_records_file(session.join("windows.json"));
    }
}

impl Startup {
    fn new(options: &LaunchOptions) -> Self {
        // The Chromium engine's profile: the Mac app's folder for it, or the Chrome engine's own elsewhere.
        let user_data = if options.profile.root_cache.is_empty() {
            data_directory().join("Chrome")
        } else {
            PathBuf::from(&options.profile.root_cache)
        };
        set_folders(&user_data, options.session_directory.as_deref());
        ui::settings::prefs::publish_download_directory();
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
        // Ladybird's profile and WebKit's store sit beside the Chromium engine's.
        let engines = EngineSetup::for_bundle(
            options.profile.main_bundle.as_deref(),
            &user_data.to_string_lossy(),
            &options.args,
        );
        let ladybird_clear_failed = web_app.is_none()
            && crate::engine::switching::ladybird_store::on_start(&user_data, &options.args)
                .map_err(|error| log::error!("cannot clear Ladybird site data: {error:#}"))
                .is_err();
        Self { web_app, storage, snapshot, activate, engines, ladybird_clear_failed }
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
            self.open_first_window(engine, events, cx);
            #[cfg(target_os = "macos")]
            if launch.1 == EngineKind::Chrome {
                ui::window::windows::follow_battery(cx);
            }
        })
    }

    fn open_first_window(
        self,
        engine: Rc<dyn PageEngine>,
        events: async_channel::Receiver<PageEvent>,
        cx: &mut gpui::App,
    ) {
        if let Some(configuration) = self.web_app {
            ui::open_web_app(configuration, engine, events, self.activate, cx);
            return;
        }
        ui::updates::start(cx);
        let session = Session::new(self.snapshot);
        if let Err(error) = ui::open_window(session, self.storage, engine, events, self.activate, cx) {
            log::error!("cannot open a window: {error:#}");
            cx.quit();
        } else if self.ladybird_clear_failed {
            cx.defer(ui::settings::advanced::clear_ladybird_failed);
        }
    }
}

/// Runs the shell until it quits and returns the process's exit code.
pub fn run(options: LaunchOptions) -> i32 {
    // Pages move between holder views and pop-ups close while AppKit's Touch Bar finder watches them.
    openarc_native::guard_touch_bar_finder();
    init_logging(options.session_directory.as_deref());
    // Windows and Linux: a second launch on the profile hands its links to the shell already running and ends.
    if crate::instance::forward(&options.args) {
        return 0;
    }
    // A link from a shell without DISPLAY can still reach an existing browser above.
    // With neither display server available GPUI
    // otherwise starts a headless loop and keeps the agent socket alive without a window.
    #[cfg(target_os = "linux")]
    if !crate::platform::is_wayland() && std::env::var_os("DISPLAY").is_none_or(|display| display.is_empty()) {
        log::error!("OpenArc needs a Wayland or X11 display. Use 'openarc serve' for headless use.");
        return 1;
    }
    // Initialize before GPUI or GTK opens the display. The standalone Chromium
    // executable initializes its own process before attaching the shell.
    #[cfg(target_os = "linux")]
    if !crate::platform::is_wayland() && !openarc_native::init_x11_threads() {
        log::error!("could not initialize Xlib threading");
        return 1;
    }
    // Windows: an installer is replacing the program's files, so this launch would run a program half old and half
    // new. The installer starts the app with the launch's arguments when it is done.
    #[cfg(windows)]
    if openarc_update::launch_after_install(&options.args) {
        log::info!("an installer is replacing the app and starts it when done");
        return 0;
    }
    #[cfg(not(target_os = "macos"))]
    migrate_from_cef(&data_directory());
    #[cfg(target_os = "linux")]
    take_app_language();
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
    #[cfg(not(target_os = "macos"))]
    if matches!(options.engine, EngineChoice::Chrome { .. }) {
        use crate::engine::switching::{EnginePrefs, use_system_loop};
        let available = EngineSetup::for_bundle(None, "", &options.args).available;
        if use_system_loop(&options.args, &EnginePrefs::read(), available) {
            return run_on_gpui_loop(options);
        }
    }
    log::info!("starting the GPUI shell on {:?}", options.engine);
    match options.engine.clone() {
        EngineChoice::Chrome { framework_binary, arguments } => run_on_chrome(options, &framework_binary, &arguments),
        EngineChoice::WebKit => run_on_gpui_loop(options),
    }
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
    openarc_chrome::set_fairplay(crate::engine::site_engines::ProtectedVideo::current().fairplay());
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

/// Chrome's features the shell turns on and off for its process.
///
/// Bookmarks stay in the profile's plain `Bookmarks` file, which the core reads and writes itself: from Chromium 160
/// Chrome keeps an encrypted copy, trusts it over the file at launch, and wrote it back over every change made since
/// (on the Mac, BrowserEngineChoice.disabledFeatures).
///
/// Outside a desktop session (a bare X server, no XDG_CURRENT_DESKTOP) the desktop portal can be on the bus with no
/// desktop to show its print dialog on: Chrome asks it and the page waits for the answer forever. Chrome's own (GTK)
/// print dialog shows there instead.
#[cfg(not(target_os = "macos"))]
fn chrome_feature_switches() -> Vec<String> {
    let bare_x_server =
        cfg!(target_os = "linux") && std::env::var_os("XDG_CURRENT_DESKTOP").is_none_or(|desktop| desktop.is_empty());
    // Chromium reads one --disable-features only.
    let disabled = if bare_x_server { "EncryptBookmarks,LinuxXdgPrintPortal" } else { "EncryptBookmarks" };
    let mut switches = vec![format!("--disable-features={disabled}")];
    // A WebGL page in a background tab gives back its canvases' antialiasing and depth buffers, a worker's canvas too,
    // and gets them again when it shows (on the Mac, BrowserEngineChoice.enabledChromeFeatures).
    switches.push("--enable-features=WebGLDeleteBuffersInBackground,OffscreenCanvasPropagateVisibility".to_owned());
    // Only GPUI connects to the Wayland compositor. Each Chromium page renders
    // offscreen instead of trying to parent a window across Wayland connections.
    #[cfg(target_os = "linux")]
    if crate::platform::is_wayland() {
        switches.push("--ozone-platform=headless".to_owned());
        // Ozone headless otherwise gives menus only a 1×1 screen to fit into.
        let (width, height, scale) = crate::platform::wayland::screen_size().unwrap_or((1920, 1080, 1.0));
        switches.push(format!("--screen-info={{{width}x{height} devicePixelRatio={scale}}}"));
        switches.push(format!("--ozone-override-screen-size={width},{height}"));
        switches.push("--disable-backgrounding-occluded-windows".to_owned());
    } else {
        switches.push("--ozone-platform=x11".to_owned());
    }
    // An AppImage cannot carry Chrome's setuid sandbox helper; its AppRun sets this where the system forbids the
    // user namespaces Chrome's own sandbox needs, which would stop Chrome at start (script/release_linux/AppRun).
    if cfg!(target_os = "linux") && std::env::var_os("OPENARC_CHROME_NO_SANDBOX").is_some_and(|value| value == "1") {
        log::warn!("no user namespaces for Chrome's sandbox: its pages run unsandboxed");
        switches.push("--no-sandbox".to_owned());
    }
    switches
}

#[cfg(all(test, not(target_os = "macos")))]
#[test]
fn chrome_keeps_bookmarks_in_the_file_the_core_writes() {
    let switches = chrome_feature_switches();
    let lists: Vec<_> = switches.iter().filter_map(|arg| arg.strip_prefix("--disable-features=")).collect();
    assert_eq!(lists.len(), 1);
    assert!(lists[0].split(',').any(|feature| feature == "EncryptBookmarks"));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn chromium_uses_the_same_window_system_as_the_page_holder() {
    let switches = chrome_feature_switches();
    let backends: Vec<_> = switches.iter().filter_map(|arg| arg.strip_prefix("--ozone-platform=")).collect();
    assert_eq!(backends, [if crate::platform::is_wayland() { "headless" } else { "x11" }]);
}

#[cfg(any(test, not(target_os = "macos")))]
fn chrome_shell_argument(arg: &str) -> bool {
    (arg.starts_with("--openarc-shell-")
        && !arg.starts_with("--openarc-shell-open=")
        && !arg.starts_with("--openarc-shell-task="))
        || arg.starts_with("--openarc-engine=")
        || arg.starts_with("--ladybird-")
        || arg == "--no-activate"
        || arg == "--show-onboarding"
        || arg.starts_with("--runtime-suffix=")
        || arg.starts_with("--agent-socket=")
        || arg.starts_with("--web-app-bundle=")
        || arg.starts_with("--load-extension=")
        // A check's stand-in for the Chrome Web Store. A page there may install extensions, so no shipped build takes it.
        || (cfg!(debug_assertions) && arg.starts_with("--apps-gallery-url="))
        || arg == "--disable-audio-output"
        // A check's own name for its server (script/gpui_shell/checks.py).
        || arg.starts_with("--host-resolver-rules=")
}

/// App Language (Settings ▸ General) as Chromium names it; `None` follows the system's.
#[cfg(any(test, not(target_os = "macos")))]
fn page_language(app_language: &str) -> Option<&str> {
    match app_language {
        "" => None,
        "zh-Hans" => Some("zh-CN"),
        "zh-Hant" => Some("zh-TW"),
        code => Some(code),
    }
}

#[test]
fn pages_open_in_the_app_language() {
    assert_eq!(page_language(""), None);
    assert_eq!(page_language("ru"), Some("ru"));
    assert_eq!(page_language("pt-BR"), Some("pt-BR"));
    assert_eq!(page_language("zh-Hans"), Some("zh-CN"));
    assert_eq!(page_language("zh-Hant"), Some("zh-TW"));
}

/// Linux: Chrome, WebKitGTK and GTK's dialogs take their language from the environment, and Chrome ignores `--lang`
/// there. App Language goes into `LANGUAGE` for this process and the engine's; the system's own value stays beside
/// it, for System in Settings, for programs outside the browser and for the next launch.
#[cfg(target_os = "linux")]
fn take_app_language() {
    use openarc_native::page_tools::{SYSTEM_LANGUAGE, system_language_variable};
    let chosen = ui::settings::prefs::text(ui::settings::strings::PREFERENCE);
    let chosen = chosen.as_deref().and_then(page_language);
    if chosen.is_none() && std::env::var_os(SYSTEM_LANGUAGE).is_none() {
        return;
    }
    let system = system_language_variable();
    // SAFETY: the launch, before GPUI, GTK or an engine starts a thread.
    unsafe {
        match chosen {
            Some(_) => std::env::set_var(SYSTEM_LANGUAGE, system.as_deref().unwrap_or_default()),
            None => std::env::remove_var(SYSTEM_LANGUAGE),
        }
        match chosen.map(|code| code.replace('-', "_")).or(system) {
            Some(language) => std::env::set_var("LANGUAGE", language),
            None => std::env::remove_var("LANGUAGE"),
        }
    }
}

#[test]
fn chrome_keeps_the_explicit_agent_socket_alongside_the_runtime_suffix() {
    assert!(chrome_shell_argument("--agent-socket=C:\\test profile\\agent.sock"));
    assert!(chrome_shell_argument("--runtime-suffix=test"));
    assert!(!chrome_shell_argument("--openarc-shell-open=https://example.test/"));
    assert!(!chrome_shell_argument("--openarc-shell-task=new-window"));
}

/// Windows and Linux: Chrome owns the process, so the shell hands it over: Chrome's executable starts with the
/// shell's library (`--openarc-shell`), which it loads once its browser runs ([`attach_to_chrome`]).
#[cfg(not(target_os = "macos"))]
fn run_on_chrome(options: LaunchOptions, executable: &str, arguments: &[String]) -> i32 {
    #[cfg(target_os = "linux")]
    if let Some(command) = crate::sandbox::missing_profile_command(std::path::Path::new(executable)) {
        eprintln!("{}", crate::sandbox::explanation(&command));
        if !options.args.iter().any(|arg| arg == crate::headless::SWITCH) {
            // The language and the appearance chosen in Settings.
            openarc_native::settings::set_preferences_file(data_directory().join("Preferences"));
            ui::sandbox_notice::run(command);
        }
        return 1;
    }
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
        // apart, the engine pages open on) reach it through Chrome's command line, and so do unpacked extensions to
        // load, a check's store page and its silent output (pages play into a stand-in stream, which still measures
        // their sound).
        .args(options.args.iter().skip(1).filter(|arg| chrome_shell_argument(arg)));
    // On Linux the environment says it (`take_app_language`).
    #[cfg(windows)]
    if let Some(language) =
        ui::settings::prefs::text(ui::settings::strings::PREFERENCE).as_deref().and_then(page_language)
    {
        command.arg(format!("--lang={language}"));
    }
    // Chrome on Linux keeps its crash reports beside its default profile (~/.config/chromium), whatever
    // --user-data-dir says; they stay in the engine's profile instead, as the Mac engine keeps them.
    #[cfg(target_os = "linux")]
    command.arg(format!("--breakpad-dump-location={}", data.join("Chrome").join("Crash Reports").display()));
    // A development or check build keeps Chrome's key in its profile: on the build host's session bus Chrome would
    // ask the person's keyring, whose unlock prompt shows on their screen. Installed builds use the keyring.
    // The headless browser too: no keyring is unlocked where nobody signs in to a desktop.
    #[cfg(target_os = "linux")]
    if !openarc_update::installed() || options.args.iter().any(|arg| arg == crate::headless::SWITCH) {
        command.arg("--password-store=basic");
    }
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

    let data = data_directory();
    init_logging(Some(&data.join("Session")));
    let options = LaunchOptions {
        args,
        engine: EngineChoice::Chrome { framework_binary: String::new(), arguments: Vec::new() },
        profile: ProfilePaths::default(),
        session_directory: Some(data.join("Session")),
    };
    log::info!("starting the GPUI shell in Chrome's process");
    let quit = || {
        crate::engine::switching::quit_side_engines();
        openarc_chrome::embed::quit();
    };
    // The windows take OpenArc's icon from the program beside the engine's folder, not Chrome's from its executable,
    // and a window pinned to the taskbar starts that program rather than the bare engine.
    #[cfg(target_os = "windows")]
    if let Some(program) = std::env::current_exe()
        .ok()
        .and_then(|chrome| Some(chrome.parent()?.parent()?.join("openarc.exe")))
        .filter(|program| program.exists())
    {
        // An installed site's app relaunches as itself, with its icon (`crate::ui::web_app::taskbar_identity`).
        let app = openarc_core::web_apps::web_app_bundle_configuration(&options.args);
        let command = match &app {
            Some(app) => format!(
                "\"{}\" \"{}\"",
                program.display(),
                openarc_native::web_app_launcher::bundle_argument(std::path::Path::new(&app.bundle_path))
            ),
            None => format!("\"{}\"", program.display()),
        };
        let icon = app
            .map(|app| std::path::Path::new(&app.bundle_path).join("Contents/icon.ico"))
            .filter(|icon| icon.is_file())
            .unwrap_or_else(|| program.clone());
        // SAFETY: read only by GPUI on this thread, as it starts and as it opens windows.
        unsafe {
            std::env::set_var("GPUI_RELAUNCH_COMMAND", command);
            std::env::set_var("GPUI_ICON_MODULE", icon);
        }
    }
    #[cfg(target_os = "windows")]
    let application = match gpui_platform::attached_windows_application(quit) {
        Ok(application) => application,
        Err(error) => {
            log::error!("GPUI did not start: {error:#}");
            return 1;
        }
    };
    #[cfg(target_os = "linux")]
    if crate::platform::is_wayland() && !openarc_chrome::embed::supports_frames() {
        log::error!("Native Wayland requires OpenArc Chromium embedding API 18 or newer");
        return 1;
    }
    #[cfg(target_os = "linux")]
    let application = gpui_platform::attached_linux_application(quit);
    let (sender, receiver) = async_channel::unbounded();
    let engine_sender = sender.clone();
    // The engine process does not inherit the launcher's in-memory preferences.
    // Open the store before installing any callback that reads profile settings.
    let startup = Startup::new(&options);
    openarc_chrome::embed::set_download_directory_resolver(|profile| ui::downloads::folder_of(profile).0);
    openarc_chrome::embed::set_events(move |event| {
        sender.try_send(EmbeddedChromeEngine::event(event)).ok();
    });
    // The built-in blocker, as on the Mac, and an app's link, which opens its app instead of loading in the page.
    crate::content_blocking::reload_settings();
    openarc_chrome::embed::set_request_filter(crate::content_blocking::should_block);
    openarc_chrome::embed::set_hands_over(|page, url, _main_frame| crate::app_links::hand_over(page, url));
    let handle =
        startup.open(application, (Rc::new(EmbeddedChromeEngine), EngineKind::Chrome), engine_sender, receiver);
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
    use ui::settings::prefs::{key, text};
    let previous = std::cell::RefCell::new(None);
    let apply = move || {
        let current = (text(key::PROFILE_SETTINGS), text(key::DOWNLOAD_DIRECTORY), text(key::ACTIVE_PROFILE));
        if previous.borrow().as_ref() == Some(&current) {
            return;
        }
        previous.replace(Some(current));
        // A legacy engine still needs the active folder. Current engines query the resolver for each manager.
        let (folder, _) = ui::downloads::folder();
        openarc_chrome::embed::set_download_directory(&folder.to_string_lossy());
    };
    apply();
    openarc_native::settings::observe_defaults(apply);
}

/// GPUI's own loop, without starting Chromium. A standalone Ladybird host needs no system web view.
fn run_on_gpui_loop(options: LaunchOptions) -> i32 {
    use crate::engine::WebKitEngine;

    let startup = Startup::new(&options);
    let (sender, receiver) = async_channel::unbounded();
    let exit = Rc::new(std::cell::Cell::new(0));
    let exit_code = exit.clone();
    gpui_platform::application().with_assets(ui::assets::Assets).run(move |cx| {
        ui::install(cx);
        let webkit = WebKitEngine::try_start(0, startup.engines.cache_root.clone(), sender.clone());
        let launch = webkit.map(|webkit| (Rc::new(webkit) as Rc<dyn PageEngine>, EngineKind::WebKit));
        #[cfg(any(target_os = "linux", windows))]
        let launch = launch
            .or_else(|| startup.engines.start_ladybird_host(sender.clone()).map(|host| (host, EngineKind::Ladybird)));
        let Some((launch, kind)) = launch else {
            log::error!("neither {} nor Ladybird could start", crate::engine::webkit::display_name());
            exit_code.set(1);
            cx.quit();
            return;
        };
        log::info!("starting the GPUI shell on {}", launch.name());
        #[cfg(target_os = "linux")]
        if kind == EngineKind::WebKit {
            crate::engine::webkit::pump_on_gpui_loop(cx);
        }
        let engine = startup.engines(launch, kind, sender);
        // This loop has no Chrome host to pause Ladybird's downloads on exit.
        cx.on_app_quit(|_| {
            crate::engine::switching::quit_side_engines();
            std::future::ready(())
        })
        .detach();
        startup.open_first_window(engine, receiver, cx);
    });
    exit.get()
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

/// The file in the profile's session folder that keeps the shell's panics: the Mac app's stderr goes nowhere, and a
/// panic aborts the process, so the crash report alone has no message.
const PANIC_LOG: &str = "Shell Panics.log";

/// Appends a panic to [`PANIC_LOG`], starting the file over past 1 MB.
fn record_panic(directory: &std::path::Path, text: &str) {
    use std::io::Write as _;
    let path = directory.join(PANIC_LOG);
    let too_long = std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > 1 << 20);
    let _ = std::fs::create_dir_all(directory);
    let file = std::fs::OpenOptions::new().create(true).write(true).append(!too_long).truncate(too_long).open(&path);
    if let Ok(mut file) = file {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let _ = writeln!(file, "unix time {time}, process {}: {text}", std::process::id());
    }
}

fn init_logging(session_directory: Option<&std::path::Path>) {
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
    let panic_directory = session_directory.map(std::path::Path::to_path_buf);
    std::panic::set_hook(Box::new(move |info| {
        let text = format!("panic: {info}\n{}", std::backtrace::Backtrace::force_capture());
        log::error!("{text}");
        if let Some(directory) = &panic_directory {
            record_panic(directory, &text);
        }
    }));
}

//! Plugins (docs/plugins.md): `<config>/plugins/<name>/plugin.json` and a JavaScript main, as the Mac app's
//! `BrowserPlugins` runs them. A plugin starts only after the person approved what its manifest asks for, and again
//! after any change to that; its main runs in `openarc-plugin-host`, confined by the platform sandbox
//! (Seatbelt on macOS, seccomp on Linux, LPAC on Windows), and
//! the core checks every request against the manifest before the shell does anything. The registry (`plugins.json`:
//! on, approved, values) and each plugin's `storage.json` are the Mac app's, beside the engine's profiles, so a
//! person's approvals carry between the interfaces.
//!
//! The channel uses descriptor 3 on Unix or private pipes on Windows, newline-delimited JSON both ways (`BrowserPluginHost`): the host's
//! requests and logs come to the main thread, answers to the shell's calls are matched on the reading thread.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use gpui::{App, AsyncApp, BorrowAppContext as _, EntityId, Global};
use openarc_core::plugins::{
    self, CorePluginDecision, CorePluginManifest, CorePluginNode, CorePluginPlatform, CorePluginSetting,
};
use serde_json::{Map, Value, json};

use crate::ui::window::{BrowserWindow, windows};

/// How much memory a plugin's main may use.
#[cfg(not(windows))]
const MEMORY_MB: u32 = 128;
/// At most this many plugins are read.
const MAX_PLUGINS: usize = 64;
#[cfg(windows)]
const MISSING_HOST: &str = "No trusted JavaScript host in this build.";

/// A plugin's storage holds at most this much.
const MAX_STORAGE: usize = 2 << 20;
/// An answer `net.fetch` hands back is at most this large.
const MAX_FETCH: usize = 8 << 20;
/// How often the folder is looked at for changes, and the tabs for the events plugins asked for.
const WATCH_INTERVAL: Duration = Duration::from_millis(500);
/// How long a toast shows.
const TOAST_DURATION: Duration = Duration::from_secs(3);
/// How long each plugin with a decide hook may take to answer.
const DECIDE_TIMEOUT: Duration = Duration::from_millis(250);
/// At most this many plugin commands join the command bar's rows.
const MAX_COMMAND_ROWS: usize = 6;
/// The symbol of a command that names none.
const COMMAND_SYMBOL: &str = "puzzlepiece";

/// A command of a plugin that is on: a command bar row, a toolbar button's or a tab menu item's.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub plugin: String,
    pub plugin_title: String,
    pub name: String,
    pub title: String,
    pub symbol: String,
}

/// A toolbar button of a plugin that is on, which runs one of its commands.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarButton {
    pub plugin: String,
    pub id: String,
    pub title: String,
    pub symbol: String,
    pub command: String,
}

/// A plugin's short message over a browser window, as `BrowserPluginToast` shows it.
#[derive(Clone)]
struct Toast {
    window: EntityId,
    text: String,
    shown: Instant,
}

thread_local! {
    /// The running hosts of plugins with decide hooks, in the folder's order, for the hooks asked without the app at
    /// hand (`Session::open_tab`).
    static DECIDERS: RefCell<Vec<(String, Vec<String>, Rc<host::Host>)>> = const { RefCell::new(Vec::new()) };
    /// The themes of the plugins that are on, as `plugin:<plugin>/<id>`, and their files.
    static THEMES: RefCell<Vec<(String, PathBuf)>> = const { RefCell::new(Vec::new()) };
    /// The commands of the plugins that are on, for the command bar, which lists rows without the app at hand.
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
}

/// A folder of `<config>/plugins`, read.
#[derive(Clone)]
struct Entry {
    name: String,
    folder: PathBuf,
    manifest: Option<CorePluginManifest>,
    /// Why the plugin can't run: its manifest broke a rule, or its host couldn't start or stopped.
    problem: Option<String>,
}

/// What `plugins.json` keeps for a plugin.
#[derive(Clone, Default, PartialEq)]
struct Record {
    enabled: bool,
    /// An explicit Windows activation is provisional until this exact attempt reaches ready.
    /// Neither a concurrent registry save nor an older waiter can commit it.
    #[cfg(any(windows, test))]
    activating: Option<Rc<()>>,
    /// The manifest's approval key when the person approved it.
    approved: Option<String>,
    values: BTreeMap<String, String>,
    toggles: BTreeMap<String, bool>,
}

impl Record {
    fn wants_host(&self) -> bool {
        #[cfg(any(windows, test))]
        if self.activating.is_some() {
            return true;
        }
        self.enabled
    }

    #[cfg(any(windows, test))]
    fn begin_activation(&mut self, attempt: &Rc<()>) {
        self.enabled = false;
        self.activating = Some(attempt.clone());
    }

    #[cfg(any(windows, test))]
    fn finish_activation(&mut self, attempt: &Rc<()>, ready: bool) -> bool {
        if !self.activating.as_ref().is_some_and(|current| Rc::ptr_eq(current, attempt)) {
            return false;
        }
        self.activating = None;
        self.enabled = ready;
        ready
    }

    fn disable(&mut self) {
        self.enabled = false;
        #[cfg(any(windows, test))]
        {
            self.activating = None;
        }
    }
}

/// The person's plugins and the hosts that run them.
#[derive(Default)]
pub struct Plugins {
    entries: Vec<Entry>,
    registry: BTreeMap<String, Record>,
    hosts: HashMap<String, Rc<host::Host>>,
    last_toast: HashMap<String, String>,
    logs: HashMap<String, Vec<String>>,
    /// The topics each plugin listens to.
    subscriptions: HashMap<String, HashSet<String>>,
    /// Each tab's address and the tab list as the plugins last heard of them.
    last_urls: HashMap<String, String>,
    last_tabs: Option<Value>,
    /// The folder's plugins and their manifests' change times, read again when they change.
    signature: Vec<(String, Option<SystemTime>)>,
    started: bool,
    toast: Option<Toast>,
    /// The plugins Settings is turning on, while the person answers the consent panel.
    enabling: HashSet<String>,
    /// The plugins that were on when the windows last took what they add.
    shown: Vec<CorePluginManifest>,
}

impl Global for Plugins {}

/// The config folder's `plugins`.
pub fn folder() -> PathBuf {
    crate::userscripts::config_folder().join("plugins")
}

/// Where the shell keeps what plugins hold: `Plugins` beside the engine's profiles, `Plugins-<suffix>` for a copy.
fn data_folder() -> PathBuf {
    let name = match crate::session::runtime_suffix(crate::launch::args()) {
        Some(suffix) => format!("Plugins-{suffix}"),
        None => "Plugins".to_owned(),
    };
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join("Library/Application Support/OpenArc").join(name)
    } else {
        crate::data_directory().join(name)
    }
}

/// `openarc-plugin-host`, beside the app's other tools (`Contents/Resources/bin` on the Mac).
#[cfg(target_os = "linux")]
fn host_binary() -> Option<PathBuf> {
    plugins::linux_host()
}

#[cfg(windows)]
fn host_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let root = if dir.file_name()?.eq_ignore_ascii_case("chrome-engine") { dir.parent()? } else { dir };
    let file = root.join("openarc-plugin-host.exe");
    openarc_native::plugin_sandbox::open_host(&file, openarc_native::store_package::packaged()).ok()?;
    Some(file)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn host_binary() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    let name = "openarc-plugin-host";
    [directory.join("../Resources/bin").join(name), directory.join(name), directory.join("bin").join(name)]
        .into_iter()
        .find(|path| path.is_file())
        .and_then(|path| path.canonicalize().ok())
}

// Imported Mac approvals and records from builds without LPAC never grant Windows access.
fn approval_key(manifest: &CorePluginManifest, platform: CorePluginPlatform) -> String {
    match platform {
        CorePluginPlatform::Windows => format!("lpac-v1:{}", manifest.approval_key),
        _ => manifest.approval_key.clone(),
    }
}

#[cfg(windows)]
pub(crate) fn read_plugin_file(path: &std::path::Path, limit: usize) -> std::io::Result<String> {
    use std::io::Read;
    let file = openarc_native::plugin_sandbox::open_file(path)?;
    let mut text = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut text)?;
    if text.is_empty() || text.len() > limit {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

fn platform() -> CorePluginPlatform {
    if cfg!(target_os = "macos") {
        CorePluginPlatform::Mac
    } else if cfg!(windows) {
        CorePluginPlatform::Windows
    } else {
        CorePluginPlatform::Linux
    }
}

/// A keychain service name as the Mac app's `BrowserRuntimeIdentity.keychainService` makes it: a copy with a
/// runtime suffix keeps its own items.
#[cfg(any(target_os = "macos", test))]
fn keychain_service(service: &str) -> String {
    match crate::session::runtime_suffix(crate::launch::args()) {
        Some(suffix) => format!("{service}.runtime-{suffix}"),
        None => service.to_owned(),
    }
}

/// `plugins.json` as the Mac app's `JSONEncoder` writes it: `{"plugins": {name: {enabled, approved?, values,
/// toggles}}}`.
fn parse_registry(value: &Value) -> BTreeMap<String, Record> {
    let Some(plugins) = value.get("plugins").and_then(Value::as_object) else { return BTreeMap::new() };
    plugins
        .iter()
        .map(|(name, record)| {
            let values = record.get("values").and_then(Value::as_object).map_or_else(BTreeMap::new, |values| {
                values.iter().filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned()))).collect()
            });
            let toggles = record.get("toggles").and_then(Value::as_object).map_or_else(BTreeMap::new, |values| {
                values.iter().filter_map(|(key, value)| Some((key.clone(), value.as_bool()?))).collect()
            });
            let record = Record {
                #[cfg(any(windows, test))]
                activating: None,
                enabled: record.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                approved: record.get("approved").and_then(Value::as_str).map(str::to_owned),
                values,
                toggles,
            };
            (name.clone(), record)
        })
        .collect()
}

fn registry_json(registry: &BTreeMap<String, Record>) -> Value {
    let plugins: Map<String, Value> = registry
        .iter()
        .map(|(name, record)| {
            let mut object = json!({ "enabled": record.enabled, "values": record.values, "toggles": record.toggles });
            if let Some(approved) = &record.approved {
                object["approved"] = approved.clone().into();
            }
            (name.clone(), object)
        })
        .collect();
    json!({ "plugins": plugins })
}

impl Plugins {
    fn registry_path() -> PathBuf {
        data_folder().join("plugins.json")
    }

    fn load_registry(&mut self) {
        if let Some(value) =
            std::fs::read(Self::registry_path()).ok().and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        {
            self.registry = parse_registry(&value);
        }
    }

    fn save_registry(&self) {
        let _ = std::fs::create_dir_all(data_folder());
        if let Ok(text) = serde_json::to_string_pretty(&registry_json(&self.registry)) {
            let path = Self::registry_path();
            let temporary = path.with_extension("json.tmp");
            if std::fs::write(&temporary, text).is_ok() {
                let _ = std::fs::rename(temporary, path);
            }
        }
    }

    fn should_run(&self, entry: &Entry) -> bool {
        self.should_run_on(entry, platform())
    }

    fn should_run_on(&self, entry: &Entry, platform: CorePluginPlatform) -> bool {
        self.can_start(entry, platform)
            && match platform {
                CorePluginPlatform::Mac => true,
                CorePluginPlatform::Linux => {
                    entry.manifest.as_ref().is_some_and(|manifest| manifest.main.is_none())
                        || self.hosts.get(&entry.name).is_some_and(|host| host.is_running())
                }
                CorePluginPlatform::Windows => self.hosts.get(&entry.name).is_some_and(|host| host.is_ready()),
            }
    }

    fn can_start(&self, entry: &Entry, platform: CorePluginPlatform) -> bool {
        let (Some(manifest), Some(record)) = (&entry.manifest, self.registry.get(&entry.name)) else { return false };
        record.wants_host()
            && record.approved.as_ref() == Some(&approval_key(manifest, platform))
            && match platform {
                CorePluginPlatform::Linux => cfg!(target_os = "linux") && entry.problem.is_none(),
                CorePluginPlatform::Windows => cfg!(windows) && entry.problem.is_none(),
                CorePluginPlatform::Mac => plugins::sandbox(platform).unavailable_reason().is_none(),
            }
    }

    /// The plugins whose additions show: on and approved.
    fn active(&self) -> Vec<CorePluginManifest> {
        self.entries.iter().filter(|entry| self.should_run(entry)).filter_map(|entry| entry.manifest.clone()).collect()
    }

    fn log(&mut self, name: &str, line: String) {
        let lines = self.logs.entry(name.to_owned()).or_default();
        lines.push(line);
        if lines.len() > 200 {
            lines.drain(..lines.len() - 200);
        }
    }

    fn set_problem(&mut self, name: &str, problem: Option<String>) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.name == name && entry.manifest.is_some()) {
            entry.problem = problem;
        }
    }

    fn folder_signature() -> Vec<(String, Option<SystemTime>)> {
        let folder = folder();
        let mut names: Vec<(String, Option<SystemTime>)> = std::fs::read_dir(&folder)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                    .filter(|name| !name.starts_with('.'))
                    .map(|name| {
                        let path = folder.join(&name).join("plugin.json");
                        #[cfg(windows)]
                        let metadata =
                            openarc_native::plugin_sandbox::open_file(&path).and_then(|file| file.metadata());
                        #[cfg(not(windows))]
                        let metadata = std::fs::metadata(path);
                        let modified = metadata.and_then(|metadata| metadata.modified()).ok();
                        (name, modified)
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn read_folder() -> Vec<Entry> {
        let folder = folder();
        let sandbox_problem = std::cell::OnceCell::new();
        Self::folder_signature()
            .into_iter()
            .take(MAX_PLUGINS)
            .filter(|(name, _)| {
                let dir = folder.join(name);
                #[cfg(windows)]
                {
                    dir.symlink_metadata().is_ok_and(|m| m.is_dir())
                }
                #[cfg(not(windows))]
                {
                    dir.is_dir()
                }
            })
            .map(|(name, _)| {
                let path = folder.join(&name);
                let manifest_path = path.join("plugin.json");
                #[cfg(windows)]
                let read = read_plugin_file(&manifest_path, 1 << 20)
                    .map_err(|_| "Invalid or inaccessible plugin.json".to_owned());
                #[cfg(not(windows))]
                let read = match std::fs::metadata(&manifest_path) {
                    Ok(metadata) if metadata.is_file() && metadata.len() <= 1 << 20 => {
                        std::fs::read_to_string(&manifest_path).map_err(|_| "plugin.json is missing".to_owned())
                    }
                    _ => Err("plugin.json is missing".to_owned()),
                };
                let read =
                    read.and_then(|json| plugins::read_manifest(name.clone(), json).map_err(|error| error.to_string()));
                match read {
                    Ok(manifest) => Entry {
                        name,
                        folder: path,
                        manifest: Some(manifest),
                        problem: sandbox_problem
                            .get_or_init(|| {
                                #[cfg(windows)]
                                {
                                    host_binary().is_none().then(|| MISSING_HOST.into())
                                }
                                #[cfg(not(windows))]
                                {
                                    plugins::sandbox(platform()).unavailable_reason()
                                }
                            })
                            .clone(),
                    },
                    Err(problem) => Entry { name, folder: path, manifest: None, problem: Some(problem) },
                }
            })
            .collect()
    }
}

/// Reads the folder and starts the plugins that are on and approved; then follows the folder and, for the plugins
/// that asked, the tabs. Once for the app.
pub fn start(cx: &mut App) {
    if cx.try_global::<Plugins>().is_some_and(|plugins| plugins.started) {
        return;
    }
    let mut plugins = Plugins { started: true, ..Plugins::default() };
    #[cfg(windows)]
    cx.on_app_quit(|_| host::shutdown()).detach();
    plugins.load_registry();
    cx.set_global(plugins);
    crate::session::set_tab_opening_hook(Some(Box::new(|url| match decide("tab.opening", url) {
        Some(decision) if decision.kind == "cancel" => crate::session::TabOpening::Cancel,
        Some(CorePluginDecision { url: Some(url), .. }) => crate::session::TabOpening::Redirect(url),
        _ => crate::session::TabOpening::Open,
    })));
    reload(cx);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(WATCH_INTERVAL).await;
            cx.update(|cx| {
                if Plugins::folder_signature() != cx.global::<Plugins>().signature {
                    reload(cx);
                }
                send_tab_events(cx);
            });
        }
    })
    .detach();
}

/// Reads the folder again: hosts start for plugins turned on, stop for those turned off or whose manifest changed.
pub fn reload(cx: &mut App) {
    if cx.try_global::<Plugins>().is_none() {
        cx.set_global(Plugins::default());
    }
    let read = Plugins::read_folder();
    let signature = Plugins::folder_signature();
    let (to_stop, to_start) = cx.update_global::<Plugins, _>(|plugins, _| {
        let previous = std::mem::replace(&mut plugins.entries, read);
        plugins.signature = signature;
        let mut to_stop = Vec::new();
        let mut to_start = Vec::new();
        for entry in plugins.entries.clone() {
            let was = previous.iter().find(|old| old.name == entry.name).and_then(|old| old.manifest.clone());
            let running = plugins.hosts.contains_key(&entry.name);
            let can_start = plugins.can_start(&entry, platform());
            if running && (was != entry.manifest || !can_start) {
                to_stop.push(entry.name.clone());
            }
            if can_start && (!running || was != entry.manifest) {
                to_start.push(entry.name.clone());
            }
            // A problem a host left stays until it starts again.
            if let Some(old) = previous.iter().find(|old| old.name == entry.name)
                && entry.manifest.is_some()
                && entry.problem.is_none()
                && old.manifest.is_some()
                && !to_start.contains(&entry.name)
                && let Some(found) = plugins.entries.iter_mut().find(|found| found.name == entry.name)
            {
                #[cfg(windows)]
                if old.problem.as_deref() == Some(MISSING_HOST) {
                    // The fresh folder read has already found the helper again.
                    continue;
                }
                found.problem = old.problem.clone();
            }
        }
        to_stop.extend(
            plugins.hosts.keys().filter(|name| !plugins.entries.iter().any(|entry| &entry.name == *name)).cloned(),
        );
        (to_stop, to_start)
    });
    for name in to_stop {
        stop_host(&name, cx);
    }
    for name in to_start {
        start_host(&name, cx);
    }
    refresh_additions(cx);
    #[cfg(any(windows, target_os = "linux"))]
    crate::ui::settings::refresh(cx);
}

fn refresh_additions(cx: &mut App) {
    let active = cx.global::<Plugins>().active();
    if active != cx.global::<Plugins>().shown {
        cx.update_global::<Plugins, _>(|plugins, _| plugins.shown = active);
        additions_changed(cx);
    }
}

/// What the plugins that are on add came or went: the windows draw their buttons, menus and themes again, and an
/// off plugin's views close.
fn additions_changed(cx: &mut App) {
    let plugins = cx.global::<Plugins>();
    let active: HashSet<String> = plugins.active().into_iter().map(|manifest| manifest.name).collect();
    let themes: Vec<(String, PathBuf)> = plugins
        .entries
        .iter()
        .filter(|entry| active.contains(&entry.name))
        .flat_map(|entry| {
            #[cfg(windows)]
            let folder = entry.folder.clone();
            #[cfg(not(windows))]
            let folder = entry.folder.canonicalize().unwrap_or_else(|_| entry.folder.clone());
            entry.manifest.iter().flat_map(|manifest| manifest.themes.clone()).filter_map(move |theme| {
                // A theme's file stays inside its plugin's folder.
                #[cfg(windows)]
                let file = folder.join(&theme.file);
                #[cfg(windows)]
                openarc_native::plugin_sandbox::open_file(&file).ok()?;
                #[cfg(not(windows))]
                let file = folder.join(&theme.file).canonicalize().ok().filter(|file| file.starts_with(&folder))?;
                Some((format!("plugin:{}/{}", entry.name, theme.id), file))
            })
        })
        .collect();
    THEMES.with(|current| *current.borrow_mut() = themes);
    let commands = commands(cx);
    COMMANDS.with(|current| *current.borrow_mut() = commands);
    sync_deciders(cx);
    let closed: Vec<String> =
        crate::ui::plugin_view::open_plugins(cx).into_iter().filter(|n| !active.contains(n)).collect();
    for name in closed {
        crate::ui::plugin_view::close(&name, cx);
    }
    crate::ui::interface_theme::reload();
    crate::ui::window::windows::redraw_all(cx);
}

/// Keeps the hosts decide hooks are asked of in step with the running plugins.
fn sync_deciders(cx: &App) {
    let plugins = cx.global::<Plugins>();
    let deciders = plugins
        .active()
        .into_iter()
        .filter(|manifest| !manifest.hooks.is_empty())
        .filter_map(|manifest| {
            Some((manifest.name.clone(), manifest.hooks, plugins.hosts.get(&manifest.name)?.clone()))
        })
        .collect();
    DECIDERS.with(|current| *current.borrow_mut() = deciders);
}

fn stop_host(name: &str, cx: &mut App) {
    cx.update_global::<Plugins, _>(|plugins, _| {
        if let Some(host) = plugins.hosts.remove(name) {
            host.stop();
        }
        plugins.subscriptions.remove(name);
    });
    sync_deciders(cx);
}

fn start_host(name: &str, cx: &mut App) {
    let Some(entry) = cx.global::<Plugins>().entries.iter().find(|entry| entry.name == name).cloned() else { return };
    #[cfg(windows)]
    let started = (|| {
        let binary = host_binary().ok_or(MISSING_HOST)?;
        let launch = match entry.manifest.as_ref().ok_or("Invalid manifest")?.main.as_ref() {
            Some(main) => host::Launch::Plugin(entry.folder.join(main)),
            None => host::Launch::Probe,
        };
        host::Host::spawn_windows(name, binary, launch)
    })();
    #[cfg(not(windows))]
    let Some(main) = entry.manifest.as_ref().and_then(|manifest| manifest.main.clone()) else { return };
    #[cfg(not(windows))]
    let started = (|| {
        let host = host_binary().ok_or_else(|| "openarc-plugin-host isn't in this build".to_owned())?;
        // Linux opens the folder itself with O_NOFOLLOW. Do not resolve an untrusted symlink here.
        #[cfg(target_os = "linux")]
        let folder = std::path::absolute(&entry.folder).map_err(|error| error.to_string())?;
        #[cfg(not(target_os = "linux"))]
        let folder = entry.folder.canonicalize().unwrap_or_else(|_| entry.folder.clone());
        let request = plugins::CorePluginLaunchRequest {
            host: host.to_string_lossy().into_owned(),
            plugin_folder: folder.to_string_lossy().into_owned(),
            main,
            memory_mb: MEMORY_MB,
        };
        let argv = plugins::sandbox(platform()).command(&request).map_err(|error| error.to_string())?;
        host::Host::spawn(name, &argv)
    })();
    match started {
        Ok((host, events)) => {
            let host = Rc::new(host);
            cx.update_global::<Plugins, _>(|plugins, _| {
                plugins.hosts.insert(name.to_owned(), host.clone());
                plugins.set_problem(name, None);
            });
            sync_deciders(cx);
            let name = name.to_owned();
            cx.spawn(async move |cx| {
                while let Ok(event) = events.recv().await {
                    let name = name.clone();
                    let host = host.clone();
                    cx.update(|cx| host_event(&name, &host, event, cx));
                }
            })
            .detach();
        }
        Err(problem) => {
            log::info!("plugin {name} doesn't start: {problem}");
            cx.update_global::<Plugins, _>(|plugins, _| plugins.set_problem(name, Some(problem)));
        }
    }
}

fn current_host(name: &str, host: &Rc<host::Host>, cx: &App) -> bool {
    cx.global::<Plugins>().hosts.get(name).is_some_and(|running| Rc::ptr_eq(running, host))
}

fn host_event(name: &str, host: &Rc<host::Host>, event: host::Event, cx: &mut App) {
    if !current_host(name, host, cx) {
        return;
    }
    match event {
        #[cfg(any(windows, target_os = "linux"))]
        host::Event::Confined => {
            refresh_additions(cx);
            crate::ui::settings::refresh(cx);
        }
        host::Event::Log { level, text } => {
            cx.update_global::<Plugins, _>(|plugins, _| plugins.log(name, format!("{level}: {text}")));
        }
        host::Event::Exit(status) => {
            cx.update_global::<Plugins, _>(|plugins, _| {
                plugins.hosts.remove(name);
                plugins.subscriptions.remove(name);
                plugins.set_problem(name, Some(format!("its host stopped (status {status})")));
            });
            sync_deciders(cx);
            #[cfg(any(windows, target_os = "linux"))]
            {
                refresh_additions(cx);
                crate::ui::settings::refresh(cx);
            }
        }
        host::Event::Request { id, method, params } => {
            if host.is_running() {
                answer(name, host.clone(), id, method, params, cx);
            }
        }
    }
}

// MARK: - What the agent and Settings ask

/// Whether the plugin is on and approved.
pub fn is_enabled(name: &str, cx: &App) -> bool {
    cx.try_global::<Plugins>()
        .and_then(|plugins| {
            plugins.entries.iter().find(|entry| entry.name == name).map(|entry| plugins.should_run(entry))
        })
        .unwrap_or(false)
}

pub fn is_running(name: &str, cx: &App) -> bool {
    cx.try_global::<Plugins>().and_then(|plugins| plugins.hosts.get(name)).is_some_and(|host| host.is_running())
}

/// The plugins as `openarc plugins list` and Settings show them: name, manifest and problem.
pub fn listed(cx: &App) -> Vec<(String, Option<CorePluginManifest>, Option<String>)> {
    cx.try_global::<Plugins>()
        .map(|plugins| {
            plugins
                .entries
                .iter()
                .map(|entry| (entry.name.clone(), entry.manifest.clone(), entry.problem.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// `openarc plugins list`, as the Mac app answers it.
pub fn list(cx: &mut App) -> Value {
    reload(cx);
    let plugins = cx.global::<Plugins>();
    let listed: Vec<Value> = plugins
        .entries
        .iter()
        .map(|entry| {
            let manifest = entry.manifest.as_ref();
            json!({
                "name": entry.name,
                "title": manifest.map_or(entry.name.clone(), |manifest| manifest.title.clone()),
                "version": manifest.map_or(String::new(), |manifest| manifest.version.clone()),
                "enabled": plugins.should_run(entry),
                "running": plugins.hosts.get(&entry.name).is_some_and(|host| host.is_running()),
                "problem": entry.problem,
                "commands": manifest.map_or(Vec::new(), |m| m.commands.iter().map(|c| c.name.clone()).collect()),
                "toolbar": manifest.map_or(Vec::new(), |m| m.toolbar.iter().map(|item| item.id.clone()).collect()),
                "hooks": manifest.map_or(Vec::new(), |manifest| manifest.hooks.clone()),
                "consent": manifest.cloned().map_or(Vec::new(), plugins::consent_lines),
                "lastToast": plugins.last_toast.get(&entry.name),
                "log": plugins.logs.get(&entry.name).map_or(Vec::new(), |lines| {
                    lines[lines.len().saturating_sub(20)..].to_vec()
                }),
            })
        })
        .collect();
    json!({ "folder": folder().to_string_lossy(), "plugins": listed })
}

/// Turns a plugin on. The person approves its reach first in the consent panel, unless they approved this manifest
/// already; waits for its main to run.
pub async fn enable(name: &str, cx: &AsyncApp) -> Result<(), String> {
    #[cfg(not(windows))]
    if let Some(reason) = plugins::sandbox(platform()).unavailable_reason() {
        return Err(reason);
    }
    cx.update(reload);
    let entry = cx
        .update(|cx| cx.global::<Plugins>().entries.iter().find(|entry| entry.name == name).cloned())
        .ok_or_else(|| format!("No plugin is called {name}. Plugins live in {}.", folder().display()))?;
    let Some(manifest) = entry.manifest.clone() else {
        return Err(format!(
            "{name} can't run: {}.",
            entry.problem.unwrap_or_else(|| "its manifest is unreadable".into())
        ));
    };
    let approved = cx.update(|cx| cx.global::<Plugins>().registry.get(name).and_then(|record| record.approved.clone()));
    let key = approval_key(&manifest, platform());
    if approved.as_ref() != Some(&key) {
        if !ask_consent(&manifest, cx).await {
            return Err(format!("{} wasn't approved.", manifest.title));
        }
        cx.update_global::<Plugins, _>(|plugins, _| {
            plugins.registry.entry(name.to_owned()).or_default().approved = Some(key);
        });
    }
    #[cfg(windows)]
    let attempt = Rc::new(());
    cx.update(|cx| {
        cx.update_global::<Plugins, _>(|plugins, _| {
            let record = plugins.registry.entry(name.to_owned()).or_default();
            #[cfg(windows)]
            record.begin_activation(&attempt);
            #[cfg(not(windows))]
            {
                record.enabled = true;
            }
            plugins.save_registry();
        });
        reload(cx);
    });
    if let Some(host) = cx.update(|cx| cx.global::<Plugins>().hosts.get(name).cloned()) {
        let ready = host.wait_until_ready(Duration::from_secs(5), cx).await;
        if cfg!(windows) && !ready {
            host.stop();
        }
    }
    #[cfg(windows)]
    let enabled = cx.update(|cx| {
        let ready = is_enabled(name, cx);
        cx.update_global::<Plugins, _>(|plugins, _| {
            let enabled =
                plugins.registry.get_mut(name).is_some_and(|record| record.finish_activation(&attempt, ready));
            if enabled {
                plugins.save_registry();
            }
            enabled
        })
    });
    #[cfg(target_os = "linux")]
    let enabled = cx.update(|cx| is_enabled(name, cx));
    #[cfg(any(windows, target_os = "linux"))]
    if !enabled {
        return Err(format!("{name} could not start in the system sandbox."));
    }
    Ok(())
}

/// Turns a plugin off: everything it added goes at once.
pub fn disable(name: &str, cx: &mut App) {
    cx.update_global::<Plugins, _>(|plugins, _| {
        plugins.registry.entry(name.to_owned()).or_default().disable();
        plugins.save_registry();
    });
    reload(cx);
}

#[cfg(any(windows, target_os = "linux", test))]
const PLUGIN_CONSENT: openarc_native::settings::AlertActions =
    openarc_native::settings::AlertActions { cancel: 0, destructive: None };

/// Asks the person in the consent panel, over the front window.
async fn ask_consent(manifest: &CorePluginManifest, cx: &AsyncApp) -> bool {
    let (sender, answer) = async_channel::bounded::<bool>(1);
    let title = crate::ui::settings::tf("browser.plugins.consent.title", &[&manifest.title]);
    let lines = plugins::consent_lines(manifest.clone());
    let shown = cx.update(|cx| {
        #[cfg(target_os = "macos")]
        {
            let view = windows::agent_windows(cx)
                .first()
                .and_then(|handle| handle.update(cx, |_, window, _| crate::platform::native_view(window)).ok())
                .flatten()
                .unwrap_or(std::ptr::null_mut());
            let allow = crate::ui::settings::t("browser.plugins.consent.allow");
            let leave = crate::ui::settings::t("browser.plugins.consent.cancel");
            // SAFETY: the window's own view or none, on the main thread.
            unsafe {
                openarc_native::plugins::consent(view, &title, &lines, &allow, &leave, move |approved| {
                    sender.try_send(approved).ok();
                })
            };
            true
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            use crate::ui::settings::t;
            // Dismissal, no window and the default button all leave the plugin off.
            crate::ui::dialogs::person_alert_then(
                cx,
                &title,
                &lines.join("\n"),
                &[&t("browser.plugins.consent.cancel"), &t("browser.plugins.consent.allow")],
                PLUGIN_CONSENT,
                move |choice, _| {
                    sender.try_send(choice == 1).ok();
                },
            );
            true
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = (cx, &title, &lines, sender);
            false
        }
    });
    if !shown {
        return false;
    }
    answer.recv().await.unwrap_or(false)
}

/// Runs a plugin's command, as `openarc plugins run` asks. A command with a view shows it and answers with what it
/// holds.
pub async fn run(name: &str, command_name: &str, cx: &AsyncApp) -> Result<Value, String> {
    run_for_tab(name, command_name, None, cx).await
}

/// Runs a plugin's command from the window: a command bar row, a toolbar button or a tab's menu item, which hands the
/// command its tab. What goes wrong goes to the log, as the Mac app's `try?` drops it.
pub fn run_from_window(name: &str, command: &str, tab: Option<String>, cx: &mut App) {
    let (name, command) = (name.to_owned(), command.to_owned());
    cx.spawn(async move |cx| {
        if let Err(problem) = run_for_tab(&name, &command, tab, cx).await {
            log::info!("plugin {name}'s {command}: {problem}");
        }
    })
    .detach();
}

/// Turns a plugin on or off from Settings' switch, from what it is now rather than what the switch last showed: a
/// window in the background may not have drawn the last change. A press while the consent panel waits does nothing.
pub fn toggle_from_settings(name: &str, cx: &mut App) {
    if cx.global::<Plugins>().enabling.contains(name) {
        return;
    }
    if is_enabled(name, cx) {
        disable(name, cx);
        crate::ui::settings::refresh(cx);
        return;
    }
    cx.update_global::<Plugins, _>(|plugins, _| plugins.enabling.insert(name.to_owned()));
    crate::ui::settings::refresh(cx);
    let name = name.to_owned();
    cx.spawn(async move |cx| {
        if let Err(problem) = enable(&name, cx).await {
            log::info!("plugin {name} stays off: {problem}");
        }
        cx.update(|cx| {
            cx.update_global::<Plugins, _>(|plugins, _| plugins.enabling.remove(&name));
            crate::ui::settings::refresh(cx);
        });
    })
    .detach();
}

/// Whether Settings is turning the plugin on: its switch shows on while the person answers.
pub fn is_enabling(name: &str, cx: &App) -> bool {
    cx.try_global::<Plugins>().is_some_and(|plugins| plugins.enabling.contains(name))
}

async fn run_for_tab(name: &str, command_name: &str, tab: Option<String>, cx: &AsyncApp) -> Result<Value, String> {
    let found = cx.update(|cx| {
        let plugins = cx.global::<Plugins>();
        let manifest = plugins.active().into_iter().find(|manifest| manifest.name == name)?;
        let command = manifest.commands.iter().find(|command| command.name == command_name)?.clone();
        Some((manifest, command, plugins.hosts.get(name).cloned()))
    });
    let Some((manifest, command, host)) = found else {
        return Err(format!("{name} has no command {command_name}, or it is off."));
    };
    let host = host.ok_or_else(|| format!("{} isn't running.", manifest.title))?;
    host.wait_until_ready(Duration::from_secs(5), cx).await;
    let mut context = json!({});
    if let Some(tab) = tab.and_then(|tab| cx.update(|cx| tab_info(&tab, cx))) {
        context["tab"] = tab;
    }
    if let Some(view) = command.view {
        let node = render(name, &view, None, None, context, cx).await?;
        fn count(node: &CorePluginNode) -> usize {
            1 + node.children.iter().map(count).sum::<usize>()
        }
        let answer = json!({ "view": view, "kind": node.kind, "nodes": count(&node) });
        let title = command.title.clone();
        cx.update(|cx| crate::ui::plugin_view::show(name, &view, &title, node, cx));
        return Ok(answer);
    }
    host.call(json!({ "command": command_name, "context": context }), Duration::from_secs(30), cx).await
}

/// Asks the plugin for its view's tree, after running `handler` with `args` when one of its actions was used.
pub async fn render(
    name: &str,
    view: &str,
    handler: Option<String>,
    args: Option<Value>,
    context: Value,
    cx: &AsyncApp,
) -> Result<CorePluginNode, String> {
    let host = cx
        .update(|cx| cx.global::<Plugins>().hosts.get(name).cloned())
        .ok_or_else(|| format!("{name} isn't running."))?;
    let mut payload = json!({ "view": view, "context": context });
    if let Some(handler) = handler {
        payload["handler"] = handler.into();
    }
    if let Some(args) = args {
        payload["args"] = args;
    }
    let answer: Value = host.call(payload, Duration::from_secs(30), cx).await?;
    plugins::read_view(answer.to_string()).map_err(|error| error.to_string())
}

/// Asks every running plugin with this decide hook, in order, at most 250 ms each; the first decision wins.
pub fn decide(event: &str, url: &str) -> Option<CorePluginDecision> {
    let deciders = DECIDERS.with(|deciders| deciders.borrow().clone());
    for (name, hooks, host) in deciders {
        if !hooks.iter().any(|hook| hook == event) || !host.is_running() {
            continue;
        }
        let Some(answer) = host.call_now(json!({ "decide": event, "event": { "url": url } }), DECIDE_TIMEOUT) else {
            continue;
        };
        let decision = plugins::decision(answer.to_string());
        if decision.kind != "none" {
            log::info!("plugin {name} decided {} for {event}", decision.kind);
            return Some(decision);
        }
    }
    None
}

// MARK: - What the window shows of plugins

/// The commands of the plugins that are on, in the folder's order.
pub fn commands(cx: &App) -> Vec<Command> {
    let Some(plugins) = cx.try_global::<Plugins>() else { return Vec::new() };
    plugins
        .active()
        .into_iter()
        .flat_map(|manifest| {
            let commands = manifest.commands.clone();
            commands.into_iter().map(move |command| Command {
                plugin: manifest.name.clone(),
                plugin_title: manifest.title.clone(),
                name: command.name,
                title: command.title,
                symbol: command.icon.unwrap_or_else(|| COMMAND_SYMBOL.to_owned()),
            })
        })
        .collect()
}

/// The command bar's rows for plugin commands whose title holds the typed text, at most six.
pub fn command_rows(query: &str) -> Vec<Command> {
    let wanted = query.trim().to_lowercase();
    COMMANDS
        .with(|commands| commands.borrow().clone())
        .into_iter()
        .filter(|command| wanted.is_empty() || command.title.to_lowercase().contains(&wanted))
        .take(MAX_COMMAND_ROWS)
        .collect()
}

/// The address a command bar row carries for a plugin's command, as the Mac app's `commandURLPrefix` makes it.
pub fn command_url(command: &Command) -> String {
    format!("openarc-plugin-command:{}/{}", command.plugin, command.name)
}

/// The toolbar buttons of the plugins that are on, which stand after the pinned extensions.
pub fn toolbar_buttons(cx: &App) -> Vec<ToolbarButton> {
    let Some(plugins) = cx.try_global::<Plugins>() else { return Vec::new() };
    plugins
        .active()
        .into_iter()
        .flat_map(|manifest| {
            let plugin = manifest.name.clone();
            manifest.toolbar.into_iter().map(move |item| ToolbarButton {
                plugin: plugin.clone(),
                id: item.id,
                title: item.title,
                symbol: item.icon,
                command: item.command,
            })
        })
        .collect()
}

/// The commands the plugins that are on add to a tab's menu.
pub fn tab_menu_commands(cx: &App) -> Vec<Command> {
    let Some(plugins) = cx.try_global::<Plugins>() else { return Vec::new() };
    let all = commands(cx);
    plugins
        .active()
        .into_iter()
        .flat_map(|manifest| {
            let all = &all;
            manifest.tab_menu.into_iter().filter_map(move |name| {
                all.iter().find(|command| command.plugin == manifest.name && command.name == name).cloned()
            })
        })
        .collect()
}

/// The themes the plugins that are on offer, as `plugin:<plugin>/<id>`.
pub fn theme_names() -> Vec<String> {
    THEMES.with(|themes| themes.borrow().iter().map(|(name, _)| name.clone()).collect())
}

/// The file of a theme a plugin that is on offers, by its `plugin:<plugin>/<id>` name.
pub fn theme_file(name: &str) -> Option<PathBuf> {
    THEMES.with(|themes| themes.borrow().iter().find(|(theme, _)| theme == name).map(|(_, file)| file.clone()))
}

/// The toast over the browser window `window`, "Plugin: text", while it shows.
pub fn toast(window: EntityId, cx: &App) -> Option<String> {
    let toast = cx.try_global::<Plugins>()?.toast.as_ref()?;
    (toast.window == window && toast.shown.elapsed() < TOAST_DURATION).then(|| toast.text.clone())
}

/// Shows a plugin's toast over the front browser window for three seconds; a new one replaces it.
fn show_toast(title: &str, text: &str, cx: &mut App) {
    let Some(handle) = windows::agent_windows(cx).into_iter().next() else { return };
    let Ok(window) = handle.update(cx, |_, _, cx| {
        cx.notify();
        cx.entity_id()
    }) else {
        return;
    };
    let previous = cx.global::<Plugins>().toast.as_ref().map(|toast| toast.window);
    let shown = Instant::now();
    cx.update_global::<Plugins, _>(|plugins, _| {
        plugins.toast = Some(Toast { window, text: format!("{title}: {text}"), shown });
    });
    if previous.is_some_and(|previous| previous != window) {
        crate::ui::window::windows::redraw_all(cx);
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(TOAST_DURATION).await;
        cx.update(|cx| {
            if cx.global::<Plugins>().toast.as_ref().is_some_and(|toast| toast.shown == shown) {
                cx.update_global::<Plugins, _>(|plugins, _| plugins.toast = None);
                handle.update(cx, |_, _, cx| cx.notify()).ok();
            }
        });
    })
    .detach();
}

/// A tab as plugins see it, by its id.
fn tab_info(id: &str, cx: &App) -> Option<Value> {
    all_tabs(cx).as_array()?.iter().find(|tab| tab["id"].as_str() == Some(id)).cloned()
}

pub(crate) mod secrets;

/// A setting's value: what the person set in Settings ▸ Plugins, else the manifest's default.
pub fn setting_value(name: &str, setting: &CorePluginSetting, cx: &App) -> Value {
    let record = cx.try_global::<Plugins>().and_then(|plugins| plugins.registry.get(name));
    match setting.kind.as_str() {
        "toggle" => {
            record.and_then(|record| record.toggles.get(&setting.key).copied()).unwrap_or(setting.default_on).into()
        }
        // Secret settings are read asynchronously and never enter plugins.json.
        "secret" => Value::Null,
        _ => record
            .and_then(|record| record.values.get(&setting.key).cloned())
            .or_else(|| setting.default_text.clone())
            .unwrap_or_default()
            .into(),
    }
}

pub fn set_setting_value(name: &str, setting: &CorePluginSetting, value: Value, cx: &mut App) {
    if setting.kind == "secret" {
        return;
    }
    cx.update_global::<Plugins, _>(|plugins, _| {
        let record = plugins.registry.entry(name.to_owned()).or_default();
        if setting.kind == "toggle" {
            record.toggles.insert(setting.key.clone(), value.as_bool().unwrap_or(false));
        } else {
            record.values.insert(setting.key.clone(), value.as_str().unwrap_or_default().to_owned());
        }
        plugins.save_registry();
    });
}

// MARK: - Requests

/// Answers a request of the plugin's main, after the core held it to the manifest.
fn answer(name: &str, host: Rc<host::Host>, id: Value, method: String, params: String, cx: &mut App) {
    // A main may request a setting during initialization, before its contributions become visible.
    let plugins = cx.global::<Plugins>();
    let Some(manifest) = plugins
        .entries
        .iter()
        .find(|entry| entry.name == name && plugins.can_start(entry, platform()))
        .and_then(|entry| entry.manifest.clone())
    else {
        return;
    };
    let verdict = plugins::check_request(manifest.clone(), method.clone(), params.clone());
    if !verdict.allowed {
        cx.update_global::<Plugins, _>(|plugins, _| plugins.log(name, format!("refused {method}: {}", verdict.reason)));
        host.send(&json!({ "id": id, "error": format!("refused: {}", verdict.reason) }));
        return;
    }
    let params: Map<String, Value> = serde_json::from_str(&params).unwrap_or_default();
    if secrets::answer(name, &host, &manifest, &id, &method, &params, cx) {
        return;
    }
    if method == "net.fetch" {
        let name = name.to_owned();
        cx.spawn(async move |cx| {
            // A reload may replace the host while this request waits for the foreground executor.
            if !cx.update(|cx| current_host(&name, &host, cx)) || !host.is_running() {
                return;
            }
            let Some(id) = id.as_u64() else { return };
            let live = host.request_guard();
            let answer = cx
                .background_executor()
                .spawn(async move {
                    let result = fetch(&params, &manifest, live)?;
                    encode_fetch_reply(id, result, MAX_FETCH)
                })
                .await;
            if !cx.update(|cx| current_host(&name, &host, cx)) || !host.is_running() {
                return;
            }
            match answer {
                Ok(line) => host.send_line(line),
                Err(error) => {
                    cx.update_global::<Plugins, _>(|plugins, _| plugins.log(&name, format!("net.fetch: {error}")));
                    host.send(&json!({ "id": id, "error": error }));
                }
            }
        })
        .detach();
        return;
    }
    let reply = match perform(name, &manifest, &method, &params, cx) {
        Ok(result) => json!({ "id": id, "result": result }),
        Err(error) => json!({ "id": id, "error": error }),
    };
    host.send(&reply);
}

fn perform(
    name: &str,
    manifest: &CorePluginManifest,
    method: &str,
    params: &Map<String, Value>,
    cx: &mut App,
) -> Result<Value, String> {
    let key = params.get("key").and_then(Value::as_str).unwrap_or_default().to_owned();
    let ids = || -> Vec<String> {
        params
            .get("tabs")
            .and_then(Value::as_array)
            .map(|tabs| tabs.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    match method {
        "ui.toast" => {
            let text: String =
                params.get("text").and_then(Value::as_str).unwrap_or_default().chars().take(500).collect();
            cx.update_global::<Plugins, _>(|plugins, _| {
                plugins.log(name, format!("toast: {text}"));
                plugins.last_toast.insert(name.to_owned(), text.clone());
            });
            show_toast(&manifest.title, &text, cx);
            Ok(json!({ "ok": true }))
        }
        "ui.refresh" => {
            let view = params.get("view").and_then(Value::as_str).unwrap_or_default();
            crate::ui::plugin_view::refresh(name, view, cx);
            Ok(json!({ "ok": true }))
        }
        "log" => Ok(json!({ "ok": true })),
        "settings.get" => {
            let setting = manifest
                .settings
                .iter()
                .find(|setting| setting.key == key)
                .ok_or_else(|| format!("No setting is called {key}."))?;
            Ok(json!({ "value": setting_value(name, setting, cx) }))
        }
        "tabs.list" => Ok(all_tabs(cx)),
        "tabs.open" => {
            let urls: Vec<String> = params
                .get("urls")
                .and_then(Value::as_array)
                .map(|urls| urls.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default();
            let window = windows::agent_windows(cx).into_iter().next().ok_or("No window is open.")?;
            let opened = window
                .update(cx, |view, window, cx| {
                    urls.iter().map(|url| view.agent_open(url, true, window, cx)).collect::<Vec<_>>()
                })
                .map_err(|_| "No window is open.".to_owned())?;
            Ok(json!({ "tabs": opened }))
        }
        "tabs.group" | "tabs.move" => {
            let ids = ids();
            let window = windows::agent_windows(cx)
                .into_iter()
                .find(|window| {
                    window.read(cx).is_ok_and(|view| {
                        let tabs = view.agent_tabs();
                        !ids.is_empty() && ids.iter().all(|id| tabs.iter().any(|tab| &tab.id == id))
                    })
                })
                .ok_or("Those tabs aren't in one window.")?;
            if method == "tabs.group" {
                let group = window
                    .update(cx, |view, _, cx| view.plugin_group(&ids, cx))
                    .ok()
                    .flatten()
                    .ok_or("Those tabs can't make a folder.")?;
                Ok(json!({ "group": group }))
            } else {
                let index = params.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                window.update(cx, |view, _, cx| view.plugin_move(&ids, index, cx)).ok();
                Ok(json!({ "ok": true }))
            }
        }
        "state.subscribe" => {
            let topics: HashSet<String> = params
                .get("topics")
                .and_then(Value::as_array)
                .map(|topics| topics.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default();
            cx.update_global::<Plugins, _>(|plugins, _| {
                plugins.subscriptions.insert(name.to_owned(), topics);
                plugins.last_tabs = None;
            });
            Ok(json!({ "ok": true }))
        }
        "storage.get" => Ok(json!({ "value": storage(name).remove(&key).unwrap_or(Value::Null) })),
        "storage.set" | "storage.delete" => {
            let mut all = storage(name);
            if method == "storage.set" {
                all.insert(key, params.get("value").cloned().unwrap_or(Value::Null));
            } else {
                all.remove(&key);
            }
            save_storage(name, &all)?;
            Ok(json!({ "ok": true }))
        }
        _ => Err(format!("{method} isn't available.")),
    }
}

/// Every browser window's tabs as plugins see them.
fn all_tabs(cx: &App) -> Value {
    let tabs: Vec<Value> = windows::agent_windows(cx)
        .into_iter()
        .enumerate()
        .flat_map(|(index, window)| {
            window.read(cx).map(BrowserWindow::agent_tabs).unwrap_or_default().into_iter().map(move |tab| {
                json!({
                    "id": tab.id,
                    "window": index,
                    "title": tab.title,
                    "url": tab.url,
                    "pinned": tab.pinned,
                    "active": tab.selected,
                })
            })
        })
        .collect();
    tabs.into()
}

/// Sends the tab list after a change, and each tab's new address, to the plugins that asked for them.
fn send_tab_events(cx: &mut App) {
    if cx.global::<Plugins>().subscriptions.is_empty() {
        return;
    }
    let tabs = all_tabs(cx);
    let changed = cx.global::<Plugins>().last_tabs.as_ref() != Some(&tabs);
    if !changed {
        return;
    }
    cx.update_global::<Plugins, _>(|plugins, _| {
        let mut navigations = Vec::new();
        for tab in tabs.as_array().into_iter().flatten() {
            let (Some(id), Some(url)) = (tab["id"].as_str(), tab["url"].as_str()) else { continue };
            match plugins.last_urls.insert(id.to_owned(), url.to_owned()) {
                Some(previous) if previous != url => {
                    navigations.push(json!({ "tabId": id, "url": url, "title": tab["title"] }));
                }
                _ => {}
            }
        }
        for (name, topics) in &plugins.subscriptions {
            let Some(host) = plugins.hosts.get(name) else { continue };
            if topics.contains("tabs") {
                host.send(&json!({ "event": "tabs", "data": { "tabs": tabs } }));
            }
            if topics.contains("navigation") {
                for navigation in &navigations {
                    host.send(&json!({ "event": "navigation", "data": navigation }));
                }
            }
        }
        plugins.last_tabs = Some(tabs);
    });
}

fn storage_path(name: &str) -> PathBuf {
    data_folder().join(name).join("storage.json")
}

fn storage(name: &str) -> Map<String, Value> {
    std::fs::read(storage_path(name)).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default()
}

fn save_storage(name: &str, values: &Map<String, Value>) -> Result<(), String> {
    let text = serde_json::to_string(values).map_err(|error| error.to_string())?;
    if text.len() > MAX_STORAGE {
        return Err("A plugin's storage holds at most 2 MB.".into());
    }
    let path = storage_path(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, text).map_err(|error| error.to_string())
}

#[cfg(any(target_os = "macos", test))]
fn allows_fetch(manifest: &CorePluginManifest, url: &str) -> bool {
    plugins::check_request(manifest.clone(), "net.fetch".into(), json!({ "url": url }).to_string()).allowed
}

/// Count the actual wire bytes, including JSON escapes, response headers, the id and LF.
/// Serialize once, off the UI thread. A large reply rejects only the corresponding promise.
fn encode_fetch_reply(id: u64, result: Value, limit: usize) -> Result<Vec<u8>, String> {
    let mut line = serde_json::to_vec(&json!({ "id": id, "result": result })).map_err(|error| error.to_string())?;
    if line.len() >= limit {
        return Err("The encoded answer is over 8 MB.".into());
    }
    line.push(b'\n');
    Ok(line)
}

/// `net.fetch`, off the main thread: the answer's status, headers and body, refused when a redirect took it off the
/// manifest's hosts.
fn fetch(
    params: &Map<String, Value>,
    manifest: &CorePluginManifest,
    live: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<Value, String> {
    let url = params.get("url").and_then(Value::as_str).ok_or("Bad address.")?;
    let method = params.get("method").and_then(Value::as_str).unwrap_or("GET").to_ascii_uppercase();
    let headers: Vec<(String, String)> = params
        .get("headers")
        .and_then(Value::as_object)
        .map(|headers| headers.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect())
        .unwrap_or_default();
    let body = params.get("body").and_then(Value::as_str).map(str::as_bytes);
    #[cfg(target_os = "macos")]
    {
        use openarc_native::plugins::RequestError;
        let policy = manifest.clone();
        let answer = openarc_native::plugins::request(&method, url, &headers, body, move |target| {
            live() && allows_fetch(&policy, target)
        })
        .map_err(|error| match error {
            RequestError::Refused => "refused: outside permissions.network".to_owned(),
            RequestError::NoAnswer => format!("{url} didn't answer."),
        })?;
        if answer.body.len() > MAX_FETCH {
            return Err("The answer is over 8 MB.".into());
        }
        if !allows_fetch(manifest, &answer.final_url) {
            return Err("refused: outside permissions.network".to_owned());
        }
        let headers: Map<String, Value> =
            answer.headers.into_iter().map(|(name, value)| (name, value.into())).collect();
        Ok(json!({
            "status": answer.status,
            "headers": headers,
            "body": String::from_utf8_lossy(&answer.body),
        }))
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        let (status, fields, data) = plugins::fetch::request(
            &manifest.permissions.network,
            url,
            &method,
            headers,
            body,
            |method, url, fields, data| {
                if !live() {
                    return None;
                }
                openarc_native::plugin_request(method, url, fields, data, MAX_FETCH)
            },
        )?;
        let headers: Map<String, Value> = fields.into_iter().map(|(name, value)| (name, value.into())).collect();
        Ok(json!({ "status": status, "headers": headers, "body": String::from_utf8_lossy(&data) }))
    }
}

// MARK: - The agent's REPL

/// What the agent's interpreter asks of the browser while its code runs.
pub(crate) struct ReplRequest {
    pub id: Value,
    pub method: String,
    /// The arguments, as JSON.
    pub params: String,
}

/// Why a command's code gave no result: the code's own error, or a host that stopped or took too long.
pub(crate) enum ReplError {
    Code(String),
    Host,
}

/// The agent's interpreter (`openarc repl`, docs/agent-access.md): the plugin host with no plugin loaded
/// (`--agent-repl`). Seatbelt confines it at launch, Linux before the host answers its handshake.
pub(crate) struct ReplHost(Rc<host::Host>);

impl ReplHost {
    /// Starts an interpreter; what it asks for comes on the channel, which closes when it exits.
    pub(crate) fn start() -> Result<(Self, async_channel::Receiver<ReplRequest>), String> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            let binary = host_binary().ok_or("This build has no JavaScript host.")?;
            #[cfg(target_os = "linux")]
            let argv = vec![binary.to_str().ok_or("Invalid host path.")?.to_owned(), "--agent-repl".to_owned()];
            #[cfg(target_os = "macos")]
            let argv = plugins::agent_repl_launch_command(binary.to_string_lossy().into_owned());
            #[cfg(windows)]
            let (host, events) = host::Host::spawn_windows("agent", binary, host::Launch::Repl)?;
            #[cfg(not(windows))]
            let (host, events) = host::Host::spawn("agent", &argv)?;
            let (sender, requests) = async_channel::bounded(8);
            // The host's reading thread sends its events; another hands the requests on.
            std::thread::spawn(move || {
                while let Ok(event) = events.recv_blocking() {
                    match event {
                        host::Event::Request { id, method, params } => {
                            if sender.send_blocking(ReplRequest { id, method, params }).is_err() {
                                break;
                            }
                        }
                        #[cfg(any(windows, target_os = "linux"))]
                        host::Event::Confined => {}
                        host::Event::Exit(_) => break,
                        host::Event::Log { .. } => {}
                    }
                }
            });
            Ok((Self(Rc::new(host)), requests))
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        Err("This platform has no isolated JavaScript host.".into())
    }

    /// Runs `code` and waits for its result, a minute and a half at most.
    pub(crate) async fn run(&self, code: &str, cx: &AsyncApp) -> Result<Value, ReplError> {
        if !self.0.wait_until_ready(Duration::from_secs(5), cx).await || !self.0.is_running() {
            return Err(ReplError::Host);
        }
        match self.0.call(json!({ "code": code }), Duration::from_secs(90), cx).await {
            Ok(value) => Ok(value),
            // The host's own words for a timeout and for a host that is gone (`Host::call`).
            Err(message)
                if message == "The plugin didn't answer in time." || message == "The plugin isn't running." =>
            {
                Err(ReplError::Host)
            }
            Err(message) => Err(ReplError::Code(message)),
        }
    }

    pub(crate) fn answer(&self, message: &Value) {
        self.0.send(message);
    }

    pub(crate) fn is_running(&self) -> bool {
        self.0.is_running()
    }

    pub(crate) fn stop(&self) {
        self.0.stop();
    }
}

// MARK: - The host

mod host {
    use super::*;

    #[cfg(any(windows, test))]
    mod lpac;
    #[cfg(windows)]
    pub(super) use lpac::{Launch, shutdown};

    /// What a host tells the main thread.
    pub(super) enum Event {
        #[cfg(any(windows, target_os = "linux"))]
        Confined,
        Request {
            id: Value,
            method: String,
            params: String,
        },
        Log {
            level: String,
            text: String,
        },
        Exit(i32),
    }

    #[derive(Default)]
    struct Shared {
        next_call: u64,
        waiting: HashMap<u64, async_channel::Sender<Result<Value, String>>>,
        #[cfg(any(windows, target_os = "linux"))]
        confined: bool,
        ready: bool,
        closed: bool,
        ready_waiters: Vec<async_channel::Sender<bool>>,
    }

    /// One plugin's running main, with its channel.
    pub(super) struct Host {
        shared: Arc<Mutex<Shared>>,
        #[cfg(unix)]
        writer: Mutex<std::os::unix::net::UnixStream>,
        #[cfg(unix)]
        pid: u32,
        #[cfg(windows)]
        connection: lpac::Connection,
    }

    #[cfg(any(target_os = "linux", test))]
    fn linux_handshake(reader: &mut impl std::io::Read) -> bool {
        const EXPECTED: &[u8] = b"openarc-seccomp-v1\n";
        let mut greeting = [0; EXPECTED.len()];
        reader.read_exact(&mut greeting).is_ok() && greeting == EXPECTED
    }

    /// Stop at the first full frame or the size limit, even if the peer never sends a newline.
    fn read_reply(reader: &mut impl std::io::BufRead, line: &mut Vec<u8>) -> bool {
        use std::io::{BufRead as _, Read as _};
        line.clear();
        // Keep Vec's geometric growth within the limit even with fragmented socket reads.
        let half = MAX_FETCH / 2;
        if reader.take(half as u64).read_until(b'\n', line).is_err() {
            return false;
        }
        if line.len() == half && !line.ends_with(b"\n") {
            line.reserve_exact(MAX_FETCH - half);
            if reader.take(half as u64).read_until(b'\n', line).is_err() {
                return false;
            }
        }
        line.ends_with(b"\n")
    }

    #[test]
    fn reply_limit_includes_the_delimiter_and_does_not_drain_unbounded_input() {
        let mut bytes = vec![b' '; MAX_FETCH - 1];
        bytes.extend_from_slice(b"\n{}\n");
        let mut input = bytes.as_slice();
        let mut line = Vec::new();
        assert!(read_reply(&mut input, &mut line));
        assert_eq!(line.len(), MAX_FETCH);
        assert!(read_reply(&mut input, &mut line));
        assert_eq!(line, b"{}\n");
        assert!(!read_reply(&mut input, &mut line));
        assert!(!read_reply(&mut b"{}".as_slice(), &mut line));
        bytes[MAX_FETCH - 1] = b' ';
        let mut input = bytes.as_slice();
        assert!(!read_reply(&mut input, &mut line));
        assert_eq!(input, b"{}\n");
        let mut fragmented = std::io::BufReader::with_capacity(3001, bytes.as_slice());
        let mut line = Vec::new();
        assert!(!read_reply(&mut fragmented, &mut line));
        assert_eq!(line.len(), MAX_FETCH);
        assert!(line.capacity() <= MAX_FETCH);
    }

    #[test]
    fn linux_rejects_a_missing_partial_or_old_handshake() {
        for input in ["", "openarc-seccomp-v1", "openarc-seccomp-v0\n", r#"{"ready":true}"#] {
            assert!(!linux_handshake(&mut input.as_bytes()));
        }
        let mut messages = b"openarc-seccomp-v1\n{}\n".as_slice();
        assert!(linux_handshake(&mut messages));
        assert_eq!(messages, b"{}\n");
    }

    impl Host {
        /// Starts the host from `argv` (its executable first), the channel as its descriptor 3.
        #[cfg(unix)]
        pub(super) fn spawn(name: &str, argv: &[String]) -> Result<(Self, async_channel::Receiver<Event>), String> {
            use std::{
                io::BufReader,
                os::{fd::AsRawFd as _, unix::process::CommandExt as _},
                process::{Command, Stdio},
            };
            unsafe extern "C" {
                fn dup(fd: i32) -> i32;
                fn dup2(from: i32, to: i32) -> i32;
                fn close(fd: i32) -> i32;
            }
            let (mine, theirs) = std::os::unix::net::UnixStream::pair()
                .map_err(|error| format!("Can't make the plugin's channel: {error}."))?;
            let channel = theirs.as_raw_fd();
            let mut command = Command::new(argv.first().ok_or("No host to start.")?);
            command.args(&argv[1..]).env_clear().env("LANG", "en_US.UTF-8").stdin(Stdio::null());
            #[cfg(target_os = "linux")]
            command.current_dir("/").stdout(Stdio::null()).stderr(Stdio::null());
            // SAFETY: only async-signal-safe calls between fork and exec. The copy `dup` makes carries no
            // close-on-exec flag, so descriptor 3 reaches the host; every other descriptor of ours closes on exec.
            unsafe {
                command.pre_exec(move || {
                    let copy = dup(channel);
                    if copy < 0 || dup2(copy, 3) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if copy != 3 {
                        close(copy);
                    }
                    Ok(())
                });
            }
            let mut child = command.spawn().map_err(|error| format!("Can't start the plugin's host: {error}."))?;
            drop(theirs);
            let pid = child.id();
            let reader = mine.try_clone().map_err(|error| error.to_string())?;
            let shared = Arc::new(Mutex::new(Shared { next_call: 1, ..Shared::default() }));
            let (events, receiver) = async_channel::unbounded();
            let thread_shared = shared.clone();
            std::thread::Builder::new()
                .name(format!("OpenArc plugin {name}"))
                .spawn(move || {
                    let mut lines = BufReader::new(reader);
                    let mut line = Vec::new();
                    #[cfg(target_os = "linux")]
                    let connected = lines.get_ref().set_read_timeout(Some(Duration::from_secs(5))).is_ok()
                        && linux_handshake(&mut lines)
                        && lines.get_ref().set_read_timeout(None).is_ok();
                    #[cfg(target_os = "linux")]
                    if connected {
                        thread_shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).confined = true;
                        events.try_send(Event::Confined).ok();
                    }
                    loop {
                        #[cfg(target_os = "linux")]
                        if !connected {
                            break;
                        }
                        if !read_reply(&mut lines, &mut line) {
                            break;
                        }
                        let Ok(message) = serde_json::from_slice::<Value>(&line) else { continue };
                        handle(&thread_shared, &events, message);
                    }
                    mark_closed(&thread_shared);
                    let _ = unsafe_kill(pid);
                    let status = child.wait().ok().and_then(|status| status.code()).unwrap_or(-1);
                    events.try_send(Event::Exit(status)).ok();
                })
                .map_err(|error| error.to_string())?;
            Ok((Self { shared, writer: Mutex::new(mine), pid }, receiver))
        }

        #[cfg(not(any(unix, windows)))]
        pub(super) fn spawn(_name: &str, _argv: &[String]) -> Result<(Self, async_channel::Receiver<Event>), String> {
            Err("Plugins don't run on this system yet.".into())
        }

        pub(super) fn is_ready(&self) -> bool {
            let shared = self.lock();
            shared.ready && !shared.closed
        }

        pub(super) fn is_running(&self) -> bool {
            let shared = self.lock();
            #[cfg(windows)]
            if self.connection.probe {
                return false;
            }
            #[cfg(any(windows, target_os = "linux"))]
            if !shared.confined {
                return false;
            }
            !shared.closed
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
            self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        pub(super) fn request_guard(&self) -> impl Fn() -> bool + Send + Sync + 'static + use<> {
            let shared = self.shared.clone();
            let start = Instant::now();
            move || {
                start.elapsed() < Duration::from_secs(30) && !shared.lock().unwrap_or_else(|p| p.into_inner()).closed
            }
        }

        pub(super) fn send(&self, message: &Value) {
            let mut line = message.to_string().into_bytes();
            line.push(b'\n');
            self.send_line(line);
        }

        pub(super) fn send_line(&self, line: Vec<u8>) {
            if self.lock().closed {
                return;
            }
            #[cfg(unix)]
            {
                use std::io::Write as _;
                if let Ok(mut writer) = self.writer.lock() {
                    let _ = writer.write_all(&line);
                }
            }
            #[cfg(windows)]
            if !self.connection.send(line) {
                self.stop();
            }
            #[cfg(not(any(unix, windows)))]
            let _ = line;
        }

        /// Waits until the plugin's main has run, or `timeout` passes.
        pub(super) async fn wait_until_ready(&self, timeout: Duration, cx: &AsyncApp) -> bool {
            let (sender, receiver) = async_channel::bounded(2);
            {
                let mut shared = self.lock();
                if shared.ready || shared.closed {
                    return shared.ready && !shared.closed;
                }
                shared.ready_waiters.push(sender.clone());
            }
            cx.background_executor()
                .spawn({
                    let timer = cx.background_executor().timer(timeout);
                    async move {
                        timer.await;
                        sender.try_send(false).ok();
                    }
                })
                .detach();
            receiver.recv().await.unwrap_or(false)
        }

        /// Asks the plugin (a command, a view) and waits for its answer, at most `timeout`.
        pub(super) async fn call(&self, mut payload: Value, timeout: Duration, cx: &AsyncApp) -> Result<Value, String> {
            let (sender, receiver) = async_channel::bounded(2);
            let id = {
                let mut shared = self.lock();
                if shared.closed {
                    return Err("The plugin isn't running.".into());
                }
                let id = shared.next_call;
                shared.next_call += 1;
                shared.waiting.insert(id, sender.clone());
                id
            };
            payload["call"] = id.into();
            self.send(&payload);
            let shared = self.shared.clone();
            let timer = cx.background_executor().timer(timeout);
            #[cfg(windows)]
            let control = Arc::downgrade(&self.connection.control);
            cx.background_executor()
                .spawn(async move {
                    timer.await;
                    if shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).waiting.remove(&id).is_some() {
                        #[cfg(windows)]
                        if let Some(control) = control.upgrade() {
                            control.stop();
                        }
                        sender.try_send(Err("The plugin didn't answer in time.".into())).ok();
                    }
                })
                .detach();
            receiver.recv().await.unwrap_or_else(|_| Err("The plugin isn't running.".into()))
        }

        /// Asks the plugin and waits on this thread for its answer, at most `timeout`: the reading thread matches it,
        /// so the main thread may wait. A decide hook's question.
        pub(super) fn call_now(&self, mut payload: Value, timeout: Duration) -> Option<Value> {
            let (sender, receiver) = async_channel::bounded(2);
            let id = {
                let mut shared = self.lock();
                if shared.closed || !shared.ready {
                    return None;
                }
                let id = shared.next_call;
                shared.next_call += 1;
                shared.waiting.insert(id, sender);
                id
            };
            payload["call"] = id.into();
            self.send(&payload);
            let deadline = Instant::now() + timeout;
            loop {
                match receiver.try_recv() {
                    Ok(answer) => return answer.ok(),
                    Err(async_channel::TryRecvError::Closed) => return None,
                    Err(async_channel::TryRecvError::Empty) if Instant::now() >= deadline => {
                        self.lock().waiting.remove(&id);
                        #[cfg(windows)]
                        self.stop();
                        return None;
                    }
                    Err(async_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(1)),
                }
            }
        }

        pub(super) fn stop(&self) {
            if !mark_closed(&self.shared) {
                return;
            }
            #[cfg(unix)]
            if let Ok(writer) = self.writer.lock() {
                let _ = writer.shutdown(std::net::Shutdown::Both);
            }
            #[cfg(unix)]
            let _ = unsafe_kill(self.pid);
            #[cfg(windows)]
            self.connection.stop();
        }
    }

    fn mark_closed(shared: &Mutex<Shared>) -> bool {
        let (waiting, ready_waiters) = {
            let mut shared = shared.lock().unwrap_or_else(|p| p.into_inner());
            if shared.closed {
                return false;
            }
            shared.closed = true;
            (std::mem::take(&mut shared.waiting), std::mem::take(&mut shared.ready_waiters))
        };
        for (_, waiter) in waiting {
            waiter.try_send(Err("The plugin isn't running.".into())).ok();
        }
        for waiter in ready_waiters {
            waiter.try_send(false).ok();
        }
        true
    }

    impl Drop for Host {
        fn drop(&mut self) {
            self.stop();
        }
    }

    /// Ends the host's process.
    #[cfg(unix)]
    fn unsafe_kill(pid: u32) -> bool {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // SAFETY: a plain system call on the host's process id.
        unsafe { kill(pid as i32, 9) == 0 }
    }

    fn mark_ready(shared: &Mutex<Shared>) {
        let waiters = {
            let mut shared = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if shared.closed {
                return;
            }
            shared.ready = true;
            std::mem::take(&mut shared.ready_waiters)
        };
        for waiter in waiters {
            waiter.try_send(true).ok();
        }
    }

    #[test]
    fn disconnect_rejects_pending_calls_and_cannot_be_undone_by_a_late_ready() {
        let (call, response) = async_channel::bounded(1);
        let (ready, status) = async_channel::bounded(1);
        let shared = Mutex::new(Shared {
            waiting: HashMap::from([(7, call)]),
            ready_waiters: vec![ready],
            ..Default::default()
        });
        assert!(mark_closed(&shared));
        assert!(!mark_closed(&shared));
        mark_ready(&shared);
        assert!(!status.try_recv().unwrap());
        assert!(response.try_recv().unwrap().is_err());
        assert!(!shared.lock().unwrap().ready);
    }

    /// A line from the host: an answer to a call, the main having run, a log line or a request.
    fn handle(shared: &Arc<Mutex<Shared>>, events: &async_channel::Sender<Event>, message: Value) {
        if let Some(reply) = message.get("reply").and_then(Value::as_u64) {
            let waiter = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).waiting.remove(&reply);
            if let Some(waiter) = waiter {
                let answer = match message.get("error").and_then(Value::as_str) {
                    Some(error) => Err(error.to_owned()),
                    None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                };
                waiter.try_send(answer).ok();
            }
        } else if message.get("ready").and_then(Value::as_bool) == Some(true) {
            mark_ready(shared);
        } else if let Some(text) = message.get("log").and_then(Value::as_str) {
            let level = message.get("level").and_then(Value::as_str).unwrap_or("log").to_owned();
            events.try_send(Event::Log { level, text: text.to_owned() }).ok();
        } else if let (Some(id), Some(method)) = (message.get("id"), message.get("method").and_then(Value::as_str)) {
            let params = message.get("params").map_or_else(|| "{}".to_owned(), Value::to_string);
            events.try_send(Event::Request { id: id.clone(), method: method.to_owned(), params }).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_turn_on_grants_plugin_consent() {
        assert_eq!(PLUGIN_CONSENT.cancel, 0, "Escape leaves the plugin off");
        assert_eq!(PLUGIN_CONSENT.resolve(None, 2), 0, "no window or no answer");
        assert_eq!(PLUGIN_CONSENT.resolve(Some(0), 2), 0, "Return");
        assert_eq!(PLUGIN_CONSENT.resolve(Some(2), 2), 0, "unknown answer");
        assert_eq!(PLUGIN_CONSENT.resolve(Some(1), 2), 1, "Turn On");
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn plugin_transport_returns_one_hop_and_caps_the_body() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        fn exchange(method: &str, reply: &'static str) -> Option<plugins::fetch::Response> {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let url = format!("http://{}/fixture", listener.local_addr().unwrap());
            listener.set_nonblocking(true).unwrap();
            let server = std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    if let Ok((stream, _)) = listener.accept() {
                        break stream;
                    }
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(10));
                };
                // Windows hands the listener's mode down to it.
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                    line.clear();
                }
                stream.write_all(reply.as_bytes()).unwrap();
            });
            let result = openarc_native::plugin_request(method, &url, &[], None, 4);
            server.join().unwrap();
            result
        }
        let (status, headers, _) =
            exchange("GET", "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n").unwrap();
        assert_eq!(status, 302);
        assert!(headers.contains(&("location".into(), "/next".into())));
        assert!(exchange("HEAD", "HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n").unwrap().2.is_empty());
        assert_eq!(exchange("GET", "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ntest").unwrap().2, b"test");
        assert!(exchange("GET", "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\ntests").is_none());
    }

    #[test]
    fn encoded_fetch_result_must_fit_one_complete_line() {
        let data = json!({"body": "\n".repeat(15), "headers":{"x":"test"}});
        let line = encode_fetch_reply(23, data.clone(), 512).unwrap();
        assert!(line.ends_with(b"\n"));
        assert!(encode_fetch_reply(23, data.clone(), line.len()).is_ok());
        assert!(encode_fetch_reply(23, data, line.len() - 1).is_err());
    }

    #[test]
    fn fetch_checks_each_address_against_the_same_network_permission() {
        let manifest = plugins::read_manifest(
            "sample".into(),
            r#"{"manifest":1,"name":"sample","title":"Sample","version":"1","main":"main.js",
                "permissions":{"network":["api.example.test","*.cdn.example.test"]}}"#
                .into(),
        )
        .unwrap();
        assert!(allows_fetch(&manifest, "https://api.example.test/index"));
        assert!(allows_fetch(&manifest, "https://img.cdn.example.test/picture"));
        assert!(!allows_fetch(&manifest, "https://other.example.test/data"));
        assert!(!allows_fetch(&manifest, ""));
    }

    #[test]
    fn failed_or_superseded_activation_cannot_restart_on_list_or_relaunch() {
        let mut registry = BTreeMap::from([("sample".to_owned(), Record::default())]);
        let first = Rc::new(());
        registry.get_mut("sample").unwrap().begin_activation(&first);
        assert!(registry["sample"].wants_host());
        assert!(!parse_registry(&registry_json(&registry))["sample"].wants_host());
        let record = registry.get_mut("sample").unwrap();
        assert!(!record.finish_activation(&first, false));
        assert!(!record.wants_host());
        let second = Rc::new(());
        record.begin_activation(&second);
        assert!(!record.finish_activation(&first, true));
        assert!(!record.enabled);
        record.disable();
        assert!(!record.finish_activation(&second, true));
        assert!(!record.wants_host());
        let third = Rc::new(());
        record.begin_activation(&third);
        assert!(record.finish_activation(&third, true));
        assert!(parse_registry(&registry_json(&registry))["sample"].enabled);
    }

    #[test]
    fn imported_approval_requires_a_supported_sandbox() {
        let name = "sample".to_owned();
        let manifest = plugins::read_manifest(
            name.clone(),
            r#"{"manifest":1,"name":"sample","title":"Sample","version":"1","main":"main.js"}"#.into(),
        )
        .unwrap();
        let mut plugins = Plugins::default();
        let approval = manifest.approval_key.clone();
        let entry = Entry { name: name.clone(), folder: PathBuf::new(), manifest: Some(manifest), problem: None };
        assert!(!plugins.should_run_on(&entry, CorePluginPlatform::Mac));
        plugins
            .registry
            .insert(name.clone(), Record { enabled: true, approved: Some(approval.clone()), ..Default::default() });
        for platform in [CorePluginPlatform::Linux, CorePluginPlatform::Windows] {
            assert!(!plugins.should_run_on(&entry, platform));
        }
        assert!(plugins.should_run_on(&entry, CorePluginPlatform::Mac));
        // Even a theme without a main stays off after a failed probe.
        let mut theme = entry.clone();
        theme.manifest.as_mut().unwrap().main = None;
        theme.problem = Some("sandbox unavailable".into());
        assert!(!plugins.should_run_on(&theme, CorePluginPlatform::Linux));
        assert!(!plugins.should_run_on(&theme, CorePluginPlatform::Windows));
        theme.problem = None;
        assert!(!plugins.can_start(&theme, CorePluginPlatform::Windows));
        assert_ne!(approval_key(theme.manifest.as_ref().unwrap(), CorePluginPlatform::Windows), approval);
        // Reading the same record on another platform leaves the approval intact.
        assert_eq!(plugins.registry[&name].approved.as_ref(), Some(&approval));
        plugins.registry.get_mut(&name).unwrap().approved = Some("previous".into());
        assert!(!plugins.should_run_on(&entry, CorePluginPlatform::Mac));
    }

    #[test]
    fn the_registry_reads_what_the_mac_app_writes_and_writes_it_back() {
        let written = r#"{
          "plugins" : {
            "example" : { "approved" : "abc", "enabled" : true, "toggles" : { "t" : true }, "values" : { "greeting" : "Hi" } },
            "off" : { "enabled" : false, "toggles" : {}, "values" : {} }
          }
        }"#;
        let registry = parse_registry(&serde_json::from_str(written).unwrap());
        assert_eq!(registry["example"].approved.as_deref(), Some("abc"));
        assert!(registry["example"].enabled && registry["example"].toggles["t"]);
        assert_eq!(registry["example"].values["greeting"], "Hi");
        assert!(!registry["off"].enabled && registry["off"].approved.is_none());
        let again = registry_json(&registry);
        assert!(again["plugins"]["off"].get("approved").is_none(), "no approval is left out, as Swift leaves nil out");
        assert!(parse_registry(&again) == registry);
    }

    #[test]
    fn a_copy_keeps_its_own_keychain_items_and_folder() {
        assert_eq!(keychain_service("OpenArc plugin x"), "OpenArc plugin x");
        assert!(data_folder().ends_with("Plugins"));
    }
}

//! Several engines in one process, and switching the engine pages open on while the app runs
//! (docs/engine-switching.md). The process keeps the engine it launched on (the Chrome engine, or WebKit on GPUI's own
//! loop) for its whole life; WebKit (the system's web view on Windows and Linux) and Ladybird start beside
//! it when pages first need them.
//! [`PageEngines`] is the one [`PageEngine`] the windows hold: each page belongs to the engine that made it, and every
//! call about a page goes to that engine. New pages open on the active engine.

use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    path::Path,
    rc::Rc,
};

#[cfg(not(target_os = "macos"))]
use openarc_webview as openarc_webkit;

use super::{MediaAction, PageCommand, PageEngine, PageEvent, PageId};

pub(crate) mod ladybird_store;

/// The ids of WebKit's pages when WebKit is not the engine the process launched on: its layer numbers them from 1,
/// as the launch engine does. Ladybird's carry [`super::ladybird::PAGE_TAG`], set by its layer or its host. Ids stay
/// below 2^53, so they keep their value in JSON.
pub const WEBKIT_PAGE_TAG: PageId = 1 << 40;
const LADYBIRD_PAGE_TAG: PageId = 2 << 40;
const PAGE_TAGS: PageId = WEBKIT_PAGE_TAG | LADYBIRD_PAGE_TAG;

/// An engine pages can open on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Chrome,
    WebKit,
    Ladybird,
    /// No engine: checks of the window alone.
    None,
}

impl EngineKind {
    /// `BrowserEngine.key`, and the engine's [`PageEngine::name`].
    pub fn key(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::WebKit => "webkit",
            Self::Ladybird => "ladybird",
            Self::None => "none",
        }
    }

    /// "cef", the engine of earlier builds, is the Chrome engine now.
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "chrome" | "cef" => Self::Chrome,
            "webkit" => Self::WebKit,
            "ladybird" => Self::Ladybird,
            _ => return None,
        })
    }

    /// Ladybird's one persistent store belongs to Default, even when a different profile owns the window.
    pub(crate) fn supports_window_profile(&self, directory: &str) -> bool {
        *self != Self::Ladybird || directory == crate::profiles::WINDOW_PROFILE
    }

    pub fn is_chromium(self) -> bool {
        self == Self::Chrome
    }
}

/// Whether this build carries Ladybird's process and a display for its pages (Linux and Windows).
#[cfg(not(target_os = "macos"))]
fn ladybird_host_available() -> bool {
    super::ladybird_host::available()
}

/// The engines this build of the app carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    pub chrome: bool,
    pub webkit: bool,
    pub ladybird: bool,
}

/// The engine settings, as `BrowserEngineChoice` keeps them: the WebKit and Ladybird toggles; with both off, pages
/// open on the Chrome engine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnginePrefs {
    pub webkit: bool,
    pub ladybird: bool,
}

impl EnginePrefs {
    pub fn read() -> Self {
        use crate::ui::settings::prefs::{self, key};
        Self { webkit: prefs::flag(key::WEBKIT_ENGINE, false), ladybird: prefs::flag(key::LADYBIRD_ENGINE, false) }
    }
}

/// The engine the settings pick in this build, as `BrowserEngineChoice.preferredAvailableEngine`: Ladybird or WebKit
/// while its toggle is on, else the Chrome engine; one the build lacks falls back as `launchEngine` does.
pub fn preferred_engine(prefs: &EnginePrefs, available: Availability) -> EngineKind {
    let mut engine = if prefs.ladybird {
        EngineKind::Ladybird
    } else if prefs.webkit {
        EngineKind::WebKit
    } else {
        EngineKind::Chrome
    };
    if engine == EngineKind::Ladybird && !available.ladybird {
        engine = EngineKind::Chrome;
    }
    if engine == EngineKind::WebKit && !available.webkit {
        engine = EngineKind::Chrome;
    }
    if engine == EngineKind::Chrome && !available.chrome {
        engine = if available.ladybird {
            EngineKind::Ladybird
        } else if available.webkit {
            EngineKind::WebKit
        } else {
            EngineKind::Chrome
        };
    }
    engine
}

/// Whether a process launched on `launch` opens pages on `target` without a relaunch: WebKit and Ladybird start in
/// any process; the Chrome engine only at launch.
pub fn runs_live(launch: EngineKind, target: EngineKind, available: Availability) -> bool {
    match target {
        _ if target == launch => true,
        EngineKind::WebKit => available.webkit,
        EngineKind::Ladybird => available.ladybird && launch != EngineKind::None,
        _ => false,
    }
}

fn system_site_rules(
    launch: EngineKind,
    active: EngineKind,
    available: Availability,
    private: bool,
    failed: bool,
) -> bool {
    launch == EngineKind::Chrome && active == EngineKind::Chrome && available.webkit && !private && !failed
}

/// Recorded when Chrome actually creates a tab. A delayed switch must not infer its origin from
/// the tab's current Space, which may have moved in the meantime.
enum ChromeStore {
    Profile(Option<String>),
    Private,
}

fn can_copy_cookies(
    from: EngineKind,
    to: EngineKind,
    source: Option<&ChromeStore>,
    destination: Option<&str>,
    private: bool,
) -> bool {
    if from != EngineKind::Chrome || to != EngineKind::WebKit {
        return false;
    }
    match source {
        Some(ChromeStore::Profile(path)) => !private && path.as_deref() == destination,
        // Preserve private-to-private transfers on the Mac. Other platforms never copy private cookies.
        Some(ChromeStore::Private) => cfg!(target_os = "macos") && private,
        None => false,
    }
}

/// The last engine argument takes precedence over the stored choice for this launch only.
fn argument_engine(args: &[String]) -> Option<EngineKind> {
    args.iter().rev().find_map(|arg| arg.strip_prefix("--openarc-engine=")).and_then(EngineKind::from_key)
}

fn initial_engine(args: &[String], preferred: EngineKind) -> EngineKind {
    argument_engine(args).unwrap_or(preferred)
}

/// Windows and Linux can run either secondary engine on GPUI's own loop. Decide before
/// starting Chrome, once the profile's preferences are open. Keep a working Chrome fallback
/// for an unavailable choice. Installed apps have their own Chrome profile.
#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn use_system_loop(args: &[String], prefs: &EnginePrefs, available: Availability) -> bool {
    if args.iter().any(|arg| arg.starts_with("--web-app-bundle=")) {
        return false;
    }
    match initial_engine(args, preferred_engine(prefs, available)) {
        EngineKind::WebKit => available.webkit,
        EngineKind::Ladybird => available.ladybird,
        _ => false,
    }
}

/// Where Ladybird's profile is kept beside Chromium's data folder `cache_root` (the Mac's `…/CEF` or
/// `…/CEF-<suffix>`, `…/Chrome` on Windows and Linux): `…/Ladybird` or `…/Ladybird-<suffix>`, as
/// `BrowserEngineChoice.ladybirdDataPath`.
pub fn ladybird_data_path(cache_root: &Path) -> std::path::PathBuf {
    let name = cache_root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let suffix = match name.strip_prefix("CEF").or_else(|| (name == "Chrome").then_some("")) {
        Some(suffix) => suffix.to_owned(),
        None => format!("-{name}"),
    };
    cache_root.parent().unwrap_or(Path::new("")).join(format!("Ladybird{suffix}"))
}

/// Ladybird's own switches from the launch's (`--ladybird-x` becomes `--x`), after the program's name, as
/// `LadybirdArguments` hands them over.
#[cfg_attr(windows, allow(dead_code))]
fn ladybird_arguments(args: &[String]) -> Vec<String> {
    let mut kept = vec![args.first().cloned().unwrap_or_else(|| "OpenArc".to_owned())];
    kept.extend(args.iter().skip(1).filter_map(|arg| arg.strip_prefix("--ladybird-")).map(|rest| format!("--{rest}")));
    kept
}

/// What a launch tells the engines about the bundle and the profile.
#[derive(Clone, Debug, Default)]
pub struct EngineSetup {
    pub available: Availability,
    /// `OpenArc Ladybird.framework`'s binary in the bundle.
    pub ladybird_framework: Option<String>,
    /// Chromium's data folder, beside which Ladybird keeps its profile.
    pub cache_root: Option<String>,
    pub args: Vec<String>,
}

impl EngineSetup {
    /// The standalone host can also own all pages on GPUI's loop when there is no system web view.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) fn start_ladybird_host(&self, events: async_channel::Sender<PageEvent>) -> Option<Rc<dyn PageEngine>> {
        let data = match &self.cache_root {
            Some(cache_root) => ladybird_data_path(Path::new(cache_root)),
            None => crate::launch::data_directory().join("Ladybird"),
        };
        if !self.available.ladybird || !super::ladybird_host::start(&data, &ladybird_arguments(&self.args), events) {
            return None;
        }
        super::ladybird::started();
        Some(Rc::new(super::ladybird_host::LadybirdHostEngine))
    }

    /// The engines `bundle` (the app, `…/OpenArc.app`) carries; WebKit is the system's. On Windows and Linux the
    /// engines are files beside the program ([`Self::beside_program`]).
    pub fn for_bundle(bundle: Option<&str>, cache_root: &str, args: &[String]) -> Self {
        #[cfg(not(target_os = "macos"))]
        {
            let _ = bundle;
            Self::beside_program(cache_root, args)
        }
        #[cfg(target_os = "macos")]
        Self::in_bundle(bundle, cache_root, args)
    }

    /// Windows and Linux: the Chrome engine in `chrome-engine` beside the program (or the program itself, when the
    /// shell runs in Chrome's process), and the system's web view where it is installed.
    #[cfg(not(target_os = "macos"))]
    fn beside_program(cache_root: &str, args: &[String]) -> Self {
        let program = std::env::current_exe().unwrap_or_default();
        // The program's folder, and the one above it for Chrome's process.
        let folders: Vec<&Path> = program.ancestors().skip(1).take(2).collect();
        let has = |relative: &str| folders.iter().any(|folder| folder.join(relative).exists());
        let chrome = if cfg!(windows) {
            has("chrome-engine/chrome.exe") || has("chrome.exe")
        } else {
            has("chrome-engine/chrome") || has("chrome")
        };
        Self {
            available: Availability {
                chrome,
                webkit: openarc_webkit::installed(),
                ladybird: ladybird_host_available(),
            },
            ladybird_framework: None,
            cache_root: (!cache_root.is_empty()).then(|| cache_root.to_owned()),
            args: args.to_vec(),
        }
    }

    #[cfg(target_os = "macos")]
    fn in_bundle(bundle: Option<&str>, cache_root: &str, args: &[String]) -> Self {
        let frameworks = bundle.map(|bundle| Path::new(bundle).join("Contents/Frameworks"));
        let binary = |framework: &str, name: &str| {
            frameworks.as_ref().map(|frameworks| frameworks.join(framework).join(name)).filter(|path| path.exists())
        };
        // An engine built for a newer macOS than this one is left out, as when the bundle lacks it.
        let ladybird =
            binary("OpenArc Ladybird.framework", "OpenArc Ladybird").filter(|path| crate::platform::can_load(path));
        let chrome = frameworks.as_ref().is_some_and(|frameworks| {
            std::fs::read_dir(frameworks.join("OpenArc Framework.framework/Versions")).is_ok_and(|mut versions| {
                versions.any(|version| {
                    version.is_ok_and(|version| {
                        let binary = version.path().join("OpenArc Framework");
                        binary.exists() && crate::platform::can_load(&binary)
                    })
                })
            })
        });
        Self {
            available: Availability {
                chrome,
                webkit: cfg!(target_os = "macos"),
                ladybird: cfg!(target_os = "macos") && ladybird.is_some(),
            },
            ladybird_framework: ladybird.map(|path| path.to_string_lossy().into_owned()),
            cache_root: (!cache_root.is_empty()).then(|| cache_root.to_owned()),
            args: args.to_vec(),
        }
    }
}

/// Every engine of the process, and the one new pages open on.
pub struct PageEngines {
    launch: Rc<dyn PageEngine>,
    launch_kind: EngineKind,
    webkit: RefCell<Option<Rc<dyn PageEngine>>>,
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    ladybird: RefCell<Option<Rc<dyn PageEngine>>>,
    /// The keys the windows keep from pages, for the engines that start later.
    reserved_keys: RefCell<Vec<(gpui::Keystroke, u32)>>,
    unhandled_keys: RefCell<Vec<(gpui::Keystroke, u32)>>,
    active: Cell<EngineKind>,
    setup: EngineSetup,
    /// Avoid retrying a failed system view on every address event from the fallback page.
    site_webview_failed: Cell<bool>,
    /// Only Chrome tabs created here have a known cookie source. Popups may inherit a different profile.
    chrome_profiles: RefCell<std::collections::HashMap<PageId, ChromeStore>>,
    /// What each frame's new document runs (a site's Boost), for every engine that runs such scripts.
    document_scripts: RefCell<Option<Rc<dyn Fn(&str) -> Vec<String>>>>,
    /// Pages the app loaded an address into (typed, a bookmark, the agent), until their address changes: such a
    /// navigation moves its tab to the engine its site opens on either way; one the page starts moves only to WebKit.
    app_loads: RefCell<std::collections::HashMap<PageId, String>>,
    /// Where every engine's events go: the windows' channel.
    events: async_channel::Sender<PageEvent>,
}

thread_local! {
    static ENGINES: RefCell<Option<Rc<PageEngines>>> = const { RefCell::new(None) };
}

/// The process's engines, once the launch made them.
pub fn engines() -> Option<Rc<PageEngines>> {
    ENGINES.with(|engines| engines.borrow().clone())
}

impl PageEngines {
    /// The launch engine `launch`, whose events go to `events`, as every engine's will; new pages open on the engine
    /// `--openarc-engine=` or the settings pick, where this process runs it. Kept for [`engines`].
    pub fn install(
        launch: Rc<dyn PageEngine>,
        launch_kind: EngineKind,
        setup: EngineSetup,
        events: async_channel::Sender<PageEvent>,
    ) -> Rc<Self> {
        let engines = Rc::new(Self {
            launch,
            launch_kind,
            webkit: RefCell::new(None),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            ladybird: RefCell::new(None),
            reserved_keys: RefCell::new(Vec::new()),
            unhandled_keys: RefCell::new(Vec::new()),
            active: Cell::new(launch_kind),
            setup,
            site_webview_failed: Cell::new(false),
            chrome_profiles: RefCell::default(),
            document_scripts: RefCell::new(None),
            app_loads: RefCell::default(),
            events,
        });
        ENGINES.with(|slot| *slot.borrow_mut() = Some(engines.clone()));
        engines
    }

    /// At launch, before the first window: the engine the launch's argument or the settings pick, when this process
    /// runs it; else the launch engine.
    pub fn activate_initial(&self) {
        let wanted = initial_engine(&self.setup.args, preferred_engine(&EnginePrefs::read(), self.setup.available));
        if wanted != self.launch_kind && runs_live(self.launch_kind, wanted, self.setup.available) {
            self.activate(wanted);
        }
    }

    pub fn launch_kind(&self) -> EngineKind {
        self.launch_kind
    }

    /// The engine new pages open on.
    pub fn active(&self) -> EngineKind {
        self.active.get()
    }

    pub fn available(&self) -> Availability {
        self.setup.available
    }

    /// The engine `page` belongs to.
    pub fn kind_of(&self, page: PageId) -> EngineKind {
        if page & LADYBIRD_PAGE_TAG != 0 {
            EngineKind::Ladybird
        } else if page & WEBKIT_PAGE_TAG != 0 {
            EngineKind::WebKit
        } else {
            self.launch_kind
        }
    }

    /// The engine a new page of a private window (`private`) or another opens on now: a private page where the active
    /// engine keeps none opens on the launch engine.
    pub fn kind_for_new_page(&self, private: bool) -> EngineKind {
        let active = self.active();
        if private && !self.engine(active).is_some_and(|engine| engine.has_private_pages()) {
            return self.launch_kind;
        }
        active
    }

    /// The system view can only replace Chrome in a Chrome process. Never write a private site's address to disk.
    pub(crate) fn supports_site_rules(&self, private: bool) -> bool {
        if cfg!(target_os = "macos") {
            return self.setup.available.webkit && self.active() != EngineKind::WebKit;
        }
        cfg!(all(target_arch = "x86_64", any(windows, target_os = "linux")))
            && system_site_rules(
                self.launch_kind,
                self.active(),
                self.setup.available,
                private,
                self.site_webview_failed.get(),
            )
    }

    /// The engine a tab's page at `url` opens on, in a private window or another: the engine pages open on, or WebKit
    /// for a site the person's rules or the streaming settings send there (`site_engines`), as the Mac app's
    /// `engineForURLString` picks it. While WebKit is the active engine every page is WebKit's.
    pub fn kind_for_url(&self, url: &str, private: bool) -> EngineKind {
        let active = self.kind_for_new_page(private);
        if active == EngineKind::WebKit
            || self.site_webview_failed.get()
            || !runs_live(self.launch_kind, EngineKind::WebKit, self.setup.available)
        {
            return active;
        }
        if super::site_engines::opens_in_webkit(
            url,
            self.supports_site_rules(private),
            private,
            active == EngineKind::Chrome,
        ) {
            EngineKind::WebKit
        } else {
            active
        }
    }

    /// A tab's page at `url` on the engine its site opens on ([`Self::kind_for_url`]), keeping no data in a private
    /// window, else the data of the profile at `profile_path`.
    ///
    /// # Safety
    ///
    /// As [`PageEngine::create_page`].
    pub unsafe fn create_tab_page(
        &self,
        parent: *mut c_void,
        size: (i32, i32),
        url: &str,
        hidden: bool,
        profile_path: Option<&str>,
        private: bool,
    ) -> Option<PageId> {
        let kind = self.kind_for_url(url, private);
        let create = |kind| {
            if !self.start(kind) {
                return None;
            }
            let engine = self.engine(kind)?;
            // SAFETY: the caller vouches for `parent`. A failed creation leaves the holder empty.
            let page = unsafe {
                if private {
                    engine.create_private_page(parent, url, hidden)
                } else {
                    engine.create_page_in_profile(parent, size, url, hidden, profile_path)
                }
            }?;
            if kind == EngineKind::Chrome {
                let store =
                    if private { ChromeStore::Private } else { ChromeStore::Profile(profile_path.map(str::to_owned)) };
                self.chrome_profiles.borrow_mut().insert(page, store);
            }
            Some(self.outer(kind, page))
        };
        let page = create(kind);
        if !cfg!(target_os = "macos") && page.is_none() && kind == EngineKind::WebKit && self.fallback_to_chrome() {
            return create(EngineKind::Chrome);
        }
        page
    }

    /// A failed site override can return to the running Chrome engine. Keep the stored choice for the next run.
    pub(crate) fn fallback_to_chrome(&self) -> bool {
        if self.launch_kind != EngineKind::Chrome || self.active() != EngineKind::Chrome {
            return false;
        }
        self.site_webview_failed.set(true);
        log::warn!("site web view unavailable, staying on Chrome for this run");
        true
    }

    /// Start the system view before transferring any cookies or replacing a working page.
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn prepare_site_webview(&self) -> bool {
        if self.site_webview_failed.get() || !self.setup.available.webkit {
            return false;
        }
        if self.start(EngineKind::WebKit) {
            return true;
        }
        self.fallback_to_chrome();
        false
    }

    /// Carries the site's sign-in from a Chromium page to WebKit before its tab moves there, as the Mac app's
    /// `switchTabWithID:toEngine:` does: the profile's cookies on the page's registrable domain, the domains its site
    /// signs in on and those of sign-in pages in `from`'s history (the core's `transfer_domains`) go into the WebKit
    /// store of the profile at `profile_path` (or of private pages), keeping those it has. `done` runs once they are
    /// in, or at once where `from`'s engine can't give them.
    pub fn copy_cookies_to_webkit(
        self: &Rc<Self>,
        from: PageId,
        target_url: &str,
        profile_path: Option<&str>,
        private: bool,
        done: Box<dyn FnOnce()>,
    ) {
        // The page can close, or the engine or site rule change, before DevTools replies.
        let owner = Rc::downgrade(self);
        let url = target_url.to_owned();
        let path = profile_path.map(str::to_owned);
        let still_allowed = move || {
            owner.upgrade().is_some_and(|engines| {
                can_copy_cookies(
                    engines.kind_of(from),
                    engines.kind_for_url(&url, private),
                    engines.chrome_profiles.borrow().get(&from),
                    path.as_deref(),
                    private,
                )
            })
        };
        if !still_allowed() {
            done();
            return;
        }
        #[cfg(not(target_os = "macos"))]
        if !self.prepare_site_webview() {
            done();
            return;
        }
        {
            let target_site = openarc_core::page_engine::site(target_url.to_owned());
            let (engine, page) = self.route(from);
            let profile = self.webkit_profile(profile_path);
            let cookies_engine = engine.clone();
            engine.devtools(
                page,
                "Page.getNavigationHistory",
                "{}",
                Box::new(move |history| {
                    let (page_url, urls) = history_urls(history.as_deref());
                    // Navigation can move on while DevTools is reading the source page.
                    if !cfg!(target_os = "macos")
                        && (target_site.is_none() || openarc_core::page_engine::site(page_url.clone()) != target_site)
                    {
                        done();
                        return;
                    }
                    let domains = openarc_core::engine_cookies::transfer_domains(page_url, urls.clone());
                    if domains.is_empty() || !still_allowed() {
                        done();
                        return;
                    }
                    let may_retry = still_allowed.clone();
                    let carry = move |answer: Option<String>, done: Box<dyn FnOnce()>| {
                        let cookies = site_cookies(answer.as_deref(), &domains);
                        if cookies.is_empty() || !still_allowed() {
                            done();
                            return;
                        }
                        log::info!("carrying {} cookies to WebKit", cookies.len());
                        let json = serde_json::Value::Array(cookies).to_string();
                        openarc_webkit::add_cookies(profile.as_deref(), private, &json, done);
                    };
                    let fallback_engine = cookies_engine.clone();
                    cookies_engine.devtools(
                        page,
                        "Network.getAllCookies",
                        "{}",
                        Box::new(move |answer| {
                            if answer.is_some() {
                                carry(answer, done);
                                return;
                            }
                            if !may_retry() {
                                done();
                                return;
                            }
                            // An engine without the profile's whole jar gives those its history's addresses get.
                            let params = serde_json::json!({ "urls": urls }).to_string();
                            fallback_engine.devtools(
                                page,
                                "Network.getCookies",
                                &params,
                                Box::new(move |answer| carry(answer, done)),
                            );
                        }),
                    );
                }),
            );
        }
    }

    /// The data folder whose WebKit store and extensions the pages of the profile at `profile_path` use: that
    /// folder, or the window profile's (`…/CEF-<suffix>/Default`, as the Mac app keys it) for `None`.
    pub fn webkit_profile(&self, profile_path: Option<&str>) -> Option<String> {
        let window = self.setup.cache_root.as_deref().map(super::webkit::window_profile_folder);
        profile_path.map(str::to_owned).or(window)
    }

    /// Whether the app loaded the page's current navigation itself ([`PageEngine::load`]); asked once per change of
    /// its address.
    pub fn take_app_load(&self, page: PageId, url: &str) -> bool {
        // A cancelled or redundant load must not turn a later link into an app navigation.
        self.app_loads.borrow_mut().remove(&page).is_some_and(|target| {
            cfg!(target_os = "macos")
                || target == url
                || openarc_core::page_engine::site(target)
                    .is_some_and(|site| openarc_core::page_engine::site(url.to_owned()).as_ref() == Some(&site))
        })
    }

    pub(crate) fn forget_page(&self, page: PageId) {
        self.chrome_profiles.borrow_mut().remove(&page);
        self.app_loads.borrow_mut().remove(&page);
    }

    /// Makes `kind` the engine new pages open on, starting it first where it is not running. False when this process
    /// cannot run it.
    pub fn activate(&self, kind: EngineKind) -> bool {
        if !runs_live(self.launch_kind, kind, self.setup.available) || !self.start(kind) {
            return false;
        }
        if self.active.replace(kind) != kind {
            log::info!("pages open on {} now", kind.key());
        }
        true
    }

    /// The running engine of `kind`.
    fn engine(&self, kind: EngineKind) -> Option<Rc<dyn PageEngine>> {
        if kind == self.launch_kind {
            return Some(self.launch.clone());
        }
        match kind {
            EngineKind::WebKit => self.webkit.borrow().clone(),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            EngineKind::Ladybird => self.ladybird.borrow().clone(),
            _ => None,
        }
    }

    /// Starts the engine of `kind` beside the launch engine where it does not run yet.
    fn start(&self, kind: EngineKind) -> bool {
        if self.engine(kind).is_some() {
            return true;
        }
        // WebKit on the Mac; the system's web view on Windows and Linux (WebView2, WebKitGTK).
        if kind == EngineKind::WebKit {
            let Some(webkit) =
                super::WebKitEngine::try_start(WEBKIT_PAGE_TAG, self.setup.cache_root.clone(), self.events.clone())
            else {
                return false;
            };
            #[cfg(target_os = "linux")]
            if !super::webkit::attach_loop(self.launch_kind) {
                return false;
            }
            let webkit: Rc<dyn PageEngine> = Rc::new(webkit);
            if let Some(provider) = self.document_scripts.borrow().clone() {
                webkit.set_document_scripts(Box::new(move |url| provider(url)));
            }
            self.replay_reserved_keys(&*webkit);
            *self.webkit.borrow_mut() = Some(webkit);
            log::info!("{} runs beside {}", super::webkit::display_name(), self.launch_kind.key());
            return true;
        }
        // Linux and Windows: Ladybird in a process of its own, its pages in windows inside the shell's holders.
        #[cfg(any(target_os = "linux", windows))]
        if kind == EngineKind::Ladybird {
            let Some(ladybird) = self.setup.start_ladybird_host(self.events.clone()) else { return false };
            if let Some(provider) = self.document_scripts.borrow().clone() {
                ladybird.set_document_scripts(Box::new(move |url| provider(url)));
            }
            self.replay_reserved_keys(&*ladybird);
            *self.ladybird.borrow_mut() = Some(ladybird);
            return true;
        }
        #[cfg(target_os = "macos")]
        match kind {
            EngineKind::Ladybird => {
                let (Some(framework), Some(cache_root)) = (&self.setup.ladybird_framework, &self.setup.cache_root)
                else {
                    log::error!("this bundle has no Ladybird engine");
                    return false;
                };
                let data = ladybird_data_path(Path::new(cache_root));
                let started = std::time::Instant::now();
                if !openarc_chrome::start_ladybird(
                    framework,
                    &data.to_string_lossy(),
                    &ladybird_arguments(&self.setup.args),
                ) {
                    log::error!("Ladybird did not start");
                    return false;
                }
                // Ladybird's pages report through the Chrome engine's layer, whose sink the Chrome engine set at
                // launch; elsewhere it gets one now.
                if self.launch_kind != EngineKind::Chrome {
                    let events = self.events.clone();
                    openarc_chrome::set_events(move |event| {
                        events.try_send(super::ChromeEngine::event(event)).ok();
                    });
                }
                let ladybird: Rc<dyn PageEngine> = Rc::new(super::LadybirdEngine);
                if let Some(provider) = self.document_scripts.borrow().clone() {
                    ladybird.set_document_scripts(Box::new(move |url| provider(url)));
                }
                *self.ladybird.borrow_mut() = Some(ladybird);
                super::ladybird::started();
                log::info!("Ladybird runs beside {} ({:?} to start)", self.launch_kind.key(), started.elapsed());
                return true;
            }
            _ => {}
        }
        false
    }

    /// The engine of `page` and the id it knows the page by.
    fn route(&self, page: PageId) -> (Rc<dyn PageEngine>, PageId) {
        let kind = self.kind_of(page);
        match self.engine(kind) {
            // WebKit's layer numbers its pages without the tag when it is not the launch engine.
            Some(engine) if kind == EngineKind::WebKit && kind != self.launch_kind => (engine, page & !PAGE_TAGS),
            Some(engine) => (engine, page),
            None => (self.launch.clone(), page),
        }
    }

    /// The id the windows know a page of `kind` by.
    fn outer(&self, kind: EngineKind, page: PageId) -> PageId {
        if kind == EngineKind::WebKit && kind != self.launch_kind { page | WEBKIT_PAGE_TAG } else { page }
    }

    /// Hands a side engine that just started the keys the windows keep from pages.
    fn replay_reserved_keys(&self, engine: &dyn PageEngine) {
        engine.replace_page_shortcuts(&self.reserved_keys.borrow(), &self.unhandled_keys.borrow());
    }

    /// Closes Ladybird's pages and pauses its downloads as the app quits; the launch engine ends the loop.
    pub fn quit_side_engines(&self) {
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        if let Some(ladybird) = self.ladybird.borrow().clone() {
            ladybird.quit();
        }
    }
}

/// Writes `kind` as the engine setting, as `BrowserEngineChoice`'s setters do: the Chrome engine with both toggles
/// off, or the WebKit or Ladybird toggle on and the other off.
pub fn set_preferred_engine(kind: EngineKind) {
    use crate::ui::settings::prefs::{self, key};
    match kind {
        EngineKind::Chrome => {
            prefs::set_text(key::CHROMIUM_ENGINE, Some("chrome"));
            prefs::set_flag(key::WEBKIT_ENGINE, false);
            prefs::set_flag(key::LADYBIRD_ENGINE, false);
        }
        EngineKind::WebKit => {
            prefs::set_flag(key::WEBKIT_ENGINE, true);
            prefs::set_flag(key::LADYBIRD_ENGINE, false);
        }
        EngineKind::Ladybird => {
            prefs::set_flag(key::LADYBIRD_ENGINE, true);
            prefs::set_flag(key::WEBKIT_ENGINE, false);
        }
        EngineKind::None => {}
    }
}

/// Whether Peek cards and small windows open now: they need the Chrome engine as the active one, as the Mac app's do;
/// on WebKit and Ladybird their links open as tabs.
pub fn opens_small_windows() -> bool {
    engines().is_none_or(|engines| engines.active().is_chromium())
}

/// The id the windows know a page of WebKit's layer by: tagged while WebKit runs beside the launch engine.
pub fn webkit_page_id(page: PageId) -> PageId {
    engines().map_or(page, |engines| engines.outer(EngineKind::WebKit, page))
}

/// At quit, from the launch engine's quit: Ladybird pauses its downloads.
pub fn quit_side_engines() {
    if let Some(engines) = engines() {
        if engines.launch_kind == EngineKind::Ladybird {
            engines.launch.quit();
        } else {
            engines.quit_side_engines();
        }
    }
}

impl PageEngine for PageEngines {
    /// The engine new pages open on.
    fn name(&self) -> &'static str {
        self.active().key()
    }

    fn page_engine_name(&self, page: PageId) -> &'static str {
        self.kind_of(page).key()
    }

    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { self.create_page_in_profile(parent, size, url, hidden, None) }
    }

    unsafe fn create_page_in_profile(
        &self,
        parent: *mut c_void,
        size: (i32, i32),
        url: &str,
        hidden: bool,
        profile_path: Option<&str>,
    ) -> Option<PageId> {
        let kind = self.kind_for_new_page(false);
        let engine = self.engine(kind)?;
        // SAFETY: the caller vouches for `parent`.
        let page = unsafe { engine.create_page_in_profile(parent, size, url, hidden, profile_path) }?;
        Some(self.outer(kind, page))
    }

    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        let kind = self.kind_for_new_page(true);
        let engine = self.engine(kind)?;
        // SAFETY: the caller vouches for `parent`.
        let page = unsafe { engine.create_private_page(parent, url, hidden) }?;
        Some(self.outer(kind, page))
    }

    fn has_private_pages(&self) -> bool {
        self.engine(self.kind_for_new_page(true)).is_some_and(|engine| engine.has_private_pages())
    }

    fn load(&self, page: PageId, url: &str) {
        self.app_loads.borrow_mut().insert(page, url.to_owned());
        let (engine, page) = self.route(page);
        engine.load(page, url);
    }

    fn command(&self, page: PageId, command: PageCommand) {
        let (engine, page) = self.route(page);
        engine.command(page, command);
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        let (engine, page) = self.route(page);
        engine.set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        let (engine, page) = self.route(page);
        engine.set_focus(page, focus);
    }

    #[cfg(target_os = "linux")]
    fn set_device_scale(&self, page: PageId, scale: f32) {
        let (engine, page) = self.route(page);
        engine.set_device_scale(page, scale);
    }
    #[cfg(target_os = "linux")]
    fn request_frame(&self, page: PageId, done: openarc_chrome::embed::FrameDone) {
        let (engine, page) = self.route(page);
        engine.request_frame(page, done);
    }
    #[cfg(target_os = "linux")]
    fn set_occluded(&self, page: PageId, occluded: bool) {
        let (engine, page) = self.route(page);
        engine.set_occluded(page, occluded);
    }
    #[cfg(target_os = "linux")]
    fn frame_serial(&self, page: PageId) -> u64 {
        let (engine, page) = self.route(page);
        engine.frame_serial(page)
    }
    #[cfg(target_os = "linux")]
    fn page_input(&self, page: PageId, input: &openarc_chrome::embed::PageInput) {
        let (engine, page) = self.route(page);
        engine.page_input(page, input);
    }

    fn set_bounds(&self, page: PageId, bounds: (i32, i32, i32, i32)) {
        let (engine, page) = self.route(page);
        engine.set_bounds(page, bounds);
    }

    #[cfg(not(target_os = "macos"))]
    fn set_frame(&self, page: PageId, frame: (i32, i32, i32, i32)) -> bool {
        let (engine, page) = self.route(page);
        engine.set_frame(page, frame)
    }

    fn close(&self, page: PageId) {
        self.forget_page(page);
        let (engine, page) = self.route(page);
        engine.close(page);
    }

    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        let (engine, page) = self.route(page);
        // SAFETY: the caller vouches for `parent`.
        unsafe { engine.attach_page(page, parent) }
    }

    /// Update every running engine and the list sent to a side engine when it starts. On Windows the native
    /// hook consumes keys it handles, so Chrome only receives keys the hook left for the page.
    fn replace_page_shortcuts(&self, reserved: &[(gpui::Keystroke, u32)], unhandled: &[(gpui::Keystroke, u32)]) {
        self.reserved_keys.replace(reserved.to_vec());
        self.unhandled_keys.replace(unhandled.to_vec());
        self.launch.replace_page_shortcuts(reserved, unhandled);
        #[cfg_attr(not(any(target_os = "macos", target_os = "linux", windows)), allow(unused_mut))]
        let mut sides = vec![self.webkit.borrow().clone()];
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        sides.push(self.ladybird.borrow().clone());
        for side in sides.into_iter().flatten() {
            if !Rc::ptr_eq(&side, &self.launch) {
                side.replace_page_shortcuts(reserved, unhandled);
            }
        }
    }

    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        let (engine, page) = self.route(page);
        engine.find(page, text, forward, find_next);
    }

    fn stop_finding(&self, page: PageId) {
        let (engine, page) = self.route(page);
        engine.stop_finding(page);
    }

    fn import_profile_cookies(
        &self,
        profile_path: Option<&str>,
        cookies: &[openarc_core::import::CoreImportedCookie],
    ) -> Option<usize> {
        self.engine(self.active())?.import_profile_cookies(profile_path, cookies)
    }

    /// Extensions are Chromium's: the launch engine's.
    fn installed_extensions(&self, profile_path: &str) -> Option<String> {
        self.launch.installed_extensions(profile_path)
    }

    fn remove_extension(&self, profile_path: &str, extension_id: &str) -> bool {
        self.launch.remove_extension(profile_path, extension_id)
    }

    fn set_extension_enabled(&self, profile_path: &str, extension_id: &str, enabled: bool) -> bool {
        self.launch.set_extension_enabled(profile_path, extension_id, enabled)
    }

    fn run_extension_action(&self, profile_path: &str, extension_id: &str) -> Option<String> {
        self.launch.run_extension_action(profile_path, extension_id)
    }

    fn run_extension_command(&self, profile_path: &str, extension_id: &str, command: &str) -> bool {
        self.launch.run_extension_command(profile_path, extension_id, command)
    }

    /// A site's Boost runs in every engine's pages, also in WebKit's and Ladybird's once they start later.
    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        let provider: Rc<dyn Fn(&str) -> Vec<String>> = Rc::from(provider);
        *self.document_scripts.borrow_mut() = Some(provider.clone());
        #[cfg_attr(not(any(target_os = "macos", target_os = "linux", windows)), allow(unused_mut))]
        let mut sides = vec![self.webkit.borrow().clone()];
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        sides.push(self.ladybird.borrow().clone());
        for side in sides.into_iter().flatten() {
            if !Rc::ptr_eq(&side, &self.launch) {
                let provider = provider.clone();
                side.set_document_scripts(Box::new(move |url| provider(url)));
            }
        }
        self.launch.set_document_scripts(Box::new(move |url| provider(url)));
    }

    fn set_document_dark_mode(&self, page: PageId, on: bool) -> bool {
        let (engine, page) = self.route(page);
        engine.set_document_dark_mode(page, on)
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let (engine, page) = self.route(page);
        engine.evaluate(page, script, done);
    }

    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        let (engine, page) = self.route(page);
        engine.renderer_process_id(page)
    }

    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let (engine, page) = self.route(page);
        engine.capture_preview(page, pixel_width, done);
    }

    fn download_image(&self, page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let (engine, page) = self.route(page);
        engine.download_image(page, url, done);
    }

    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        let (engine, page) = self.route(page);
        engine.capture_region(page, fraction, done);
    }

    fn set_muted(&self, page: PageId, muted: bool) {
        let (engine, page) = self.route(page);
        engine.set_muted(page, muted);
    }

    fn translate(&self, page: PageId, language: &str) -> i32 {
        let (engine, page) = self.route(page);
        engine.translate(page, language)
    }

    fn revert_translation(&self, page: PageId) {
        let (engine, page) = self.route(page);
        engine.revert_translation(page);
    }

    fn translation_state(&self, page: PageId) -> i32 {
        let (engine, page) = self.route(page);
        engine.translation_state(page)
    }

    fn control_media(&self, page: PageId, action: MediaAction) {
        let (engine, page) = self.route(page);
        engine.control_media(page, action);
    }

    fn set_media_volume(&self, page: PageId, volume: f64) {
        let (engine, page) = self.route(page);
        engine.set_media_volume(page, volume);
    }

    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        let (engine, page) = self.route(page);
        engine.set_picture_in_picture(page, active);
    }

    fn toggle_picture_in_picture(&self, page: PageId, currently_open: bool) {
        let (engine, page) = self.route(page);
        engine.toggle_picture_in_picture(page, currently_open);
    }

    fn answer_display_media(&self, page: PageId, request: u64, source: Option<crate::engine::DisplaySource>) {
        let kind = self.kind_of(page);
        let (engine, inner) = self.route(page);
        let source = match source {
            // A tab of another engine cannot be shared by this one.
            Some(crate::engine::DisplaySource::Tab(tab)) if self.kind_of(tab) != kind => None,
            Some(crate::engine::DisplaySource::Tab(tab)) => Some(crate::engine::DisplaySource::Tab(self.route(tab).1)),
            source => source,
        };
        engine.answer_display_media(inner, request, source);
    }

    fn share_tab_instead(&self, page: PageId, tab: PageId) -> bool {
        if self.kind_of(page) != self.kind_of(tab) {
            return false;
        }
        let (engine, page) = self.route(page);
        engine.share_tab_instead(page, self.route(tab).1)
    }

    fn exit_fullscreen(&self, page: PageId) {
        let (engine, page) = self.route(page);
        engine.exit_fullscreen(page);
    }

    fn context_command(&self, page: PageId, command: &str, argument: &str, point: (i32, i32)) {
        let (engine, page) = self.route(page);
        engine.context_command(page, command, argument, point);
    }

    /// Ladybird's dialogs carry its pages' tag, the system web view's its prompts'; the rest are the launch engine's.
    fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
        if dialog & LADYBIRD_PAGE_TAG != 0
            && let Some(ladybird) = self.engine(EngineKind::Ladybird)
        {
            ladybird.answer_dialog(dialog, accepted, text);
            return;
        }
        #[cfg(not(target_os = "macos"))]
        if dialog & openarc_webkit::PROMPT_TAG != 0
            && let Some(webkit) = self.engine(EngineKind::WebKit)
        {
            webkit.answer_dialog(dialog, accepted, text);
            return;
        }
        self.launch.answer_dialog(dialog, accepted, text);
    }

    /// Only the launch engine (Chromium) asks with HTTP sign-in prompts.
    fn answer_sign_in(&self, dialog: u64, credentials: Option<(String, String)>) {
        self.launch.answer_sign_in(dialog, credentials);
    }

    fn permission_matches(&self, page: PageId, prompt: u64, profile: &str) -> bool {
        let (engine, page) = self.route(page);
        engine.permission_matches(page, prompt, profile)
    }

    /// Ladybird's prompts carry its pages' tag, WebKit's its own.
    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        if prompt & openarc_webkit::PROMPT_TAG != 0
            && let Some(webkit) = self.engine(EngineKind::WebKit)
        {
            webkit.answer_permission(prompt, allowed);
            return;
        }
        let (engine, _) = self.route(prompt & LADYBIRD_PAGE_TAG);
        engine.answer_permission(prompt, allowed);
    }

    /// Ladybird's and WebKit's downloads carry their tags; the rest are the launch engine's.
    fn cancel_download(&self, id: u32) {
        if id & openarc_webkit::DOWNLOAD_TAG != 0
            && let Some(webkit) = self.engine(EngineKind::WebKit)
        {
            webkit.cancel_download(id);
            return;
        }
        #[cfg(target_os = "macos")]
        let ladybird_download = id & openarc_chrome::LADYBIRD_DOWNLOAD_TAG != 0;
        #[cfg(any(target_os = "linux", windows))]
        let ladybird_download = id & super::ladybird_host::DOWNLOAD_TAG != 0;
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        if ladybird_download && let Some(ladybird) = self.engine(EngineKind::Ladybird) {
            ladybird.cancel_download(id);
            return;
        }
        self.launch.cancel_download(id);
    }

    /// Only Chrome holds a download, and it is always the launch engine.
    fn accept_insecure_download(&self, id: u32) {
        self.launch.accept_insecure_download(id);
    }

    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        let (engine, page) = self.route(page);
        engine.fill_password(page, frame, url_prefix, username, password);
    }

    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        let (engine, page) = self.route(page);
        engine.devtools(page, method, params, done);
    }

    fn close_asking(&self, page: PageId) -> bool {
        let (engine, page) = self.route(page);
        engine.close_asking(page)
    }

    fn content_setting(&self, page: PageId, url: &str, kind: &str) -> Option<i32> {
        let (engine, page) = self.route(page);
        engine.content_setting(page, url, kind)
    }

    fn set_content_setting(&self, page: PageId, url: &str, kind: &str, value: i32) {
        let (engine, page) = self.route(page);
        engine.set_content_setting(page, url, kind, value);
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        let (engine, page) = self.route(page);
        engine.reload_ignoring_cache(page);
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        let (engine, page) = self.route(page);
        engine.zoom_level(page)
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        let (engine, page) = self.route(page);
        engine.set_zoom_level(page, level);
    }

    fn print(&self, page: PageId) {
        let (engine, page) = self.route(page);
        engine.print(page);
    }

    fn cast(&self, page: PageId) {
        let (engine, page) = self.route(page);
        engine.cast(page);
    }

    fn certificate_chain(&self, page: PageId) -> Vec<Vec<u8>> {
        let (engine, page) = self.route(page);
        engine.certificate_chain(page)
    }

    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        let (engine, page) = self.route(page);
        engine.show_devtools(page, panel);
    }

    fn send_action(&self, page: PageId, selector: &str) -> bool {
        let (engine, page) = self.route(page);
        engine.send_action(page, selector)
    }

    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        let (engine, page) = self.route(page);
        engine.save_page(page, path, format)
    }

    fn quit(&self) {
        self.quit_side_engines();
        self.launch.quit();
    }
}

/// Moves every tab to the engine the settings now pick (`BrowserChromiumEngine`, `BrowserWebKitEngine`,
/// `BrowserLadybirdEngine`, as `BrowserEngineChoice.applyPreferredEngine` reads them). Returns true when the process
/// runs that engine now, already or after the switch; false when only a relaunch can: a Chromium engine this process
/// did not launch with. Settings calls it after each engine change and offers the relaunch on false.
///
/// Each tab's page on another engine closes and opens anew on this one at the tab's address, shown or in the
/// background as it was; its scroll position, typed input and history stay behind. Pages of small windows and Peek
/// cards stay where they are until they close.
pub fn apply_preferred_engine(cx: &mut gpui::App) -> bool {
    let Some(engines) = engines() else { return false };
    let target = preferred_engine(&EnginePrefs::read(), engines.available());
    if !engines.activate(target) {
        log::info!("{} needs a relaunch from {}", target.key(), engines.launch_kind().key());
        return false;
    }
    crate::ui::window::windows::move_pages_to_active_engine(None, cx);
    true
}

/// The page's address and its web history's, from DevTools' `Page.getNavigationHistory` answer.
fn history_urls(answer: Option<&str>) -> (String, Vec<String>) {
    let history = answer.and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok()).unwrap_or_default();
    let entries = history.get("entries").and_then(|entries| entries.as_array()).cloned().unwrap_or_default();
    let url_of = |entry: &serde_json::Value| entry.get("url").and_then(|url| url.as_str()).map(str::to_owned);
    let current = history.get("currentIndex").and_then(serde_json::Value::as_u64).map(|index| index as usize);
    let page = current.and_then(|index| entries.get(index)).or(entries.last()).and_then(url_of).unwrap_or_default();
    let urls = entries
        .iter()
        .filter_map(url_of)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .collect();
    (page, urls)
}

/// The cookies of a DevTools `cookies` answer on one of `domains` or their subdomains.
fn site_cookies(answer: Option<&str>, domains: &[String]) -> Vec<serde_json::Value> {
    let cookies = answer
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|answer| answer.get("cookies").and_then(|cookies| cookies.as_array()).cloned())
        .unwrap_or_default();
    let cookie_domains = cookies
        .iter()
        .map(|cookie| cookie.get("domain").and_then(|domain| domain.as_str()).unwrap_or_default().to_owned())
        .collect();
    openarc_core::engine_cookies::cookie_domains_matching(cookie_domains, domains.to_vec())
        .into_iter()
        .map(|index| cookies[index as usize].clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Availability = Availability { chrome: true, webkit: true, ladybird: true };

    fn prefs(webkit: bool, ladybird: bool) -> EnginePrefs {
        EnginePrefs { webkit, ladybird }
    }

    #[test]
    fn a_tab_carries_the_cookies_of_its_site_and_sign_in_pages() {
        let history = r#"{"currentIndex":1,"entries":[{"url":"https://accounts.example.org/signin"},
            {"url":"https://www.site.com/watch"},{"url":"about:blank"}]}"#;
        let (page, urls) = history_urls(Some(history));
        assert_eq!(page, "https://www.site.com/watch");
        assert_eq!(urls.len(), 2);
        let domains = openarc_core::engine_cookies::transfer_domains(page, urls);
        assert_eq!(domains, ["site.com", "example.org"]);
        let answer = r#"{"cookies":[{"name":"a","domain":".site.com"},{"name":"b","domain":"auth.site.com"},
            {"name":"c","domain":"accounts.example.org"},{"name":"d","domain":"other.net"}]}"#;
        let names: Vec<_> = site_cookies(Some(answer), &domains)
            .iter()
            .map(|cookie| cookie["name"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert!(site_cookies(None, &domains).is_empty());
    }

    #[test]
    fn toggles_pick_the_engine_as_the_mac_app_does() {
        assert_eq!(preferred_engine(&prefs(false, false), ALL), EngineKind::Chrome);
        assert_eq!(preferred_engine(&prefs(true, false), ALL), EngineKind::WebKit);
        assert_eq!(preferred_engine(&prefs(true, true), ALL), EngineKind::Ladybird);
    }

    #[test]
    fn a_stored_cef_is_the_chrome_engine() {
        assert_eq!(EngineKind::from_key("cef"), Some(EngineKind::Chrome));
        assert_eq!(EngineKind::from_key("chrome"), Some(EngineKind::Chrome));
    }

    #[test]
    fn a_missing_engine_falls_back() {
        let no_ladybird = Availability { ladybird: false, ..ALL };
        assert_eq!(preferred_engine(&prefs(false, true), no_ladybird), EngineKind::Chrome);
        // The ladybird edition opens pages on Ladybird, the webkit edition on the system's web view.
        let no_chrome = Availability { chrome: false, ..ALL };
        assert_eq!(preferred_engine(&prefs(false, false), no_chrome), EngineKind::Ladybird);
        assert_eq!(preferred_engine(&prefs(true, false), no_chrome), EngineKind::WebKit);
        let webkit_only = Availability { chrome: false, webkit: true, ladybird: false };
        assert_eq!(preferred_engine(&prefs(false, false), webkit_only), EngineKind::WebKit);
        let ladybird_only = Availability { chrome: false, webkit: false, ladybird: true };
        assert_eq!(preferred_engine(&prefs(false, false), ladybird_only), EngineKind::Ladybird);
        let elsewhere = Availability { chrome: true, webkit: false, ladybird: false };
        assert_eq!(preferred_engine(&prefs(true, false), elsewhere), EngineKind::Chrome);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_cancelled_app_load_does_not_claim_a_later_link() {
        let (sender, _receiver) = async_channel::unbounded();
        let engines = PageEngines::install(
            Rc::new(crate::engine::NoEngine),
            EngineKind::Chrome,
            EngineSetup { available: ALL, ..EngineSetup::default() },
            sender,
        );
        let page = WEBKIT_PAGE_TAG | 1;
        engines.app_loads.borrow_mut().insert(page, "https://a.example/".into());
        assert!(!engines.take_app_load(page, "https://b.example/"));
        assert!(!engines.take_app_load(page, "https://a.example/"));
        engines.app_loads.borrow_mut().insert(page, "https://b.example/".into());
        assert!(engines.take_app_load(page, "https://b.example/"));
        assert!(!engines.take_app_load(page, "https://b.example/"));
    }

    #[test]
    fn cookies_stay_with_the_known_regular_source_profile() {
        use EngineKind::{Chrome, Ladybird, WebKit};
        let default = ChromeStore::Profile(None);
        let work = ChromeStore::Profile(Some("Work".into()));
        let copy = |source, to, private| can_copy_cookies(Chrome, WebKit, source, to, private);
        assert!(copy(Some(&default), None, false));
        assert!(copy(Some(&work), Some("Work"), false));
        assert!(!copy(Some(&work), None, false));
        assert!(!copy(Some(&default), Some("Work"), false));
        assert!(!copy(Some(&work), Some("Other"), false));
        assert!(!copy(Some(&default), None, true));
        assert!(!copy(Some(&ChromeStore::Private), None, false));
        assert_eq!(copy(Some(&ChromeStore::Private), None, true), cfg!(target_os = "macos"));
        assert!(!copy(None, None, false));
        assert!(!copy(None, None, true));
        for (from, to) in [(Chrome, Ladybird), (Ladybird, WebKit), (WebKit, Ladybird), (Ladybird, Chrome)] {
            assert!(!can_copy_cookies(from, to, Some(&default), None, false));
            assert!(!can_copy_cookies(from, to, Some(&ChromeStore::Private), None, true));
        }
    }

    #[test]
    fn only_default_can_use_the_process_wide_ladybird_store() {
        for engine in [EngineKind::Chrome, EngineKind::WebKit, EngineKind::Ladybird] {
            assert!(engine.supports_window_profile("Default"));
            assert_eq!(engine.supports_window_profile("Profile 1"), engine != EngineKind::Ladybird);
        }
    }

    #[test]
    fn system_site_rules_need_a_regular_chrome_window_and_an_available_view() {
        use EngineKind::*;
        assert!(system_site_rules(Chrome, Chrome, ALL, false, false));
        assert!(!system_site_rules(Chrome, Chrome, Availability { webkit: false, ..ALL }, false, false));
        assert!(!system_site_rules(Chrome, Chrome, ALL, true, false));
        assert!(!system_site_rules(Chrome, Chrome, ALL, false, true));
        assert!(!system_site_rules(WebKit, Chrome, ALL, false, false));
        assert!(!system_site_rules(Chrome, WebKit, ALL, false, false));
        assert!(!system_site_rules(Chrome, Ladybird, ALL, false, false));
        assert!(!system_site_rules(None, None, ALL, false, false));
    }

    #[test]
    fn only_the_chrome_engine_needs_a_relaunch() {
        use EngineKind::*;
        assert!(runs_live(Chrome, Chrome, ALL));
        assert!(runs_live(Chrome, WebKit, ALL));
        assert!(runs_live(Chrome, Ladybird, ALL));
        assert!(runs_live(WebKit, Ladybird, ALL));
        assert!(!runs_live(WebKit, Chrome, ALL));
        assert!(!runs_live(Chrome, Ladybird, Availability { ladybird: false, ..ALL }));
    }

    #[test]
    fn ladybird_keeps_its_profile_beside_chromiums() {
        for (root, expected) in [
            ("/data/OpenArc/CEF", "/data/OpenArc/Ladybird"),
            ("/data/OpenArc/CEF-gpui-shell", "/data/OpenArc/Ladybird-gpui-shell"),
            ("/data/openarc/Chrome", "/data/openarc/Ladybird"),
            ("/data/OpenArc/Other", "/data/OpenArc/Ladybird-Other"),
        ] {
            assert_eq!(ladybird_data_path(Path::new(root)), Path::new(expected));
        }
    }

    #[test]
    fn explicit_engine_overrides_the_saved_engine_on_either_loop() {
        use EngineKind::{Chrome, Ladybird, WebKit};
        for (key, expected) in [("chrome", Chrome), ("cef", Chrome), ("webkit", WebKit), ("ladybird", Ladybird)] {
            let args = ["--openarc-engine=webkit".into(), format!("--openarc-engine={key}")];
            for stored in [Chrome, WebKit, Ladybird] {
                assert_eq!(initial_engine(&args, stored), expected);
            }
        }
        assert_eq!(initial_engine(&[], Ladybird), Ladybird);
        assert_eq!(initial_engine(&["--openarc-engine=invalid".into()], WebKit), WebKit);
    }

    #[test]
    fn secondary_engine_launch_does_not_require_a_chrome_process() {
        let chrome = EnginePrefs::default();
        let webkit = EnginePrefs { webkit: true, ladybird: false };
        let ladybird = EnginePrefs { webkit: false, ladybird: true };
        let force = ["--openarc-engine=webkit".to_owned()];
        assert!(!use_system_loop(&[], &chrome, ALL));
        assert!(use_system_loop(&force, &chrome, ALL));
        assert!(use_system_loop(&[], &webkit, ALL));
        assert!(use_system_loop(&[], &ladybird, ALL));
        assert!(!use_system_loop(&["--openarc-engine=chrome".into()], &webkit, ALL));
        assert!(!use_system_loop(&["--web-app-bundle=app".into()], &webkit, ALL));
        assert!(!use_system_loop(&force, &chrome, Availability { webkit: false, ..ALL }));
        assert!(!use_system_loop(&[], &ladybird, Availability { ladybird: false, ..ALL }));
        let standalone = Availability { webkit: false, ..ALL };
        let explicit = ["--openarc-engine=ladybird".to_owned()];
        assert!(use_system_loop(&explicit, &chrome, standalone));
        assert!(use_system_loop(&[], &ladybird, standalone));
        assert!(use_system_loop(&[], &chrome, Availability { chrome: false, ..standalone }));
        assert!(!use_system_loop(&["--web-app-bundle=app".into()], &ladybird, standalone));
    }

    #[test]
    fn launch_arguments_pick_the_engine_and_ladybirds_switches() {
        let args: Vec<String> =
            ["app", "--openarc-engine=webkit", "--ladybird-devtools=9222", "--openarc-engine=ladybird"]
                .map(str::to_owned)
                .to_vec();
        assert_eq!(argument_engine(&args), Some(EngineKind::Ladybird));
        assert_eq!(ladybird_arguments(&args), vec!["app".to_owned(), "--devtools=9222".to_owned()]);
        assert_eq!(argument_engine(&["app".to_owned()]), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ladybird_pages_carry_the_layers_tag() {
        assert_eq!(LADYBIRD_PAGE_TAG, openarc_chrome::LADYBIRD_PAGE_TAG);
    }

    #[test]
    fn casting_follows_the_visible_page_even_after_switching_the_default() {
        let (sender, _receiver) = async_channel::unbounded();
        let engines =
            PageEngines::install(Rc::new(crate::engine::NoEngine), EngineKind::Chrome, EngineSetup::default(), sender);
        engines.active.set(EngineKind::WebKit);
        assert!(engines.can_cast(42));
        engines.active.set(EngineKind::Chrome);
        assert!(!engines.can_cast(WEBKIT_PAGE_TAG | 42));
        assert!(!engines.can_cast(LADYBIRD_PAGE_TAG | 42));
    }

    #[test]
    fn capture_image_uses_the_owning_engine_even_after_switching() {
        struct Fixture;
        impl PageEngine for Fixture {
            fn name(&self) -> &'static str {
                "chrome"
            }
            unsafe fn create_page(&self, _: *mut c_void, _: (i32, i32), _: &str, _: bool) -> Option<PageId> {
                None
            }
            fn load(&self, _: PageId, _: &str) {}
            fn command(&self, _: PageId, _: PageCommand) {}
            fn set_hidden(&self, _: PageId, _: bool) {}
            fn set_focus(&self, _: PageId, _: bool) {}
            fn set_bounds(&self, _: PageId, _: (i32, i32, i32, i32)) {}
            fn close(&self, _: PageId) {}
            fn quit(&self) {}
            fn download_image(&self, page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
                assert_eq!(page, 42);
                assert_eq!(url, "https://image.test/a.png");
                done(Some(vec![1]));
            }
        }
        let (sender, _receiver) = async_channel::unbounded();
        let engines = PageEngines::install(Rc::new(Fixture), EngineKind::Chrome, EngineSetup::default(), sender);
        engines.active.set(EngineKind::WebKit);
        let (tx, rx) = std::sync::mpsc::channel();
        engines.download_image(42, "https://image.test/a.png", Box::new(move |png| tx.send(png).unwrap()));
        assert_eq!(rx.try_recv().unwrap(), Some(vec![1]));
    }

    #[test]
    fn a_side_engine_starting_after_a_rebind_gets_only_the_current_keys() {
        let (sender, _receiver) = async_channel::unbounded();
        let engines =
            PageEngines::install(Rc::new(crate::engine::NoEngine), EngineKind::None, EngineSetup::default(), sender);
        engines.replace_page_shortcuts(
            &[(gpui::Keystroke::parse("ctrl-j").unwrap(), 1)],
            &[(gpui::Keystroke::parse("ctrl-,").unwrap(), 3)],
        );
        assert_eq!(engines.unhandled_keys.borrow().len(), 1);
        let moved = [(gpui::Keystroke::parse("ctrl-k").unwrap(), 2)];
        engines.replace_page_shortcuts(&moved, &[]);
        assert_eq!(engines.reserved_keys.borrow().as_slice(), &moved);
        assert!(engines.unhandled_keys.borrow().is_empty());
        engines.replace_page_shortcuts(&[], &[]);
        assert!(engines.reserved_keys.borrow().is_empty());
    }

    #[test]
    fn fallback_keeps_the_process_engine_and_stops_retrying_the_site() {
        let (sender, _receiver) = async_channel::unbounded();
        let engines = PageEngines::install(
            Rc::new(crate::engine::NoEngine),
            EngineKind::Chrome,
            EngineSetup { available: ALL, ..EngineSetup::default() },
            sender,
        );
        assert!(engines.fallback_to_chrome());
        assert_eq!(engines.kind_for_url("https://www.netflix.com/", false), EngineKind::Chrome);
        assert_eq!(engines.active(), EngineKind::Chrome);
        assert!(engines.site_webview_failed.get());
        engines.active.set(EngineKind::WebKit);
        assert!(!engines.fallback_to_chrome());
    }

    #[test]
    fn webkit_pages_are_told_apart_by_their_tag() {
        let (sender, _receiver) = async_channel::unbounded();
        let engines = PageEngines::install(
            Rc::new(crate::engine::NoEngine),
            EngineKind::Chrome,
            EngineSetup { available: ALL, ..EngineSetup::default() },
            sender,
        );
        assert_eq!(engines.kind_of(7), EngineKind::Chrome);
        assert_eq!(engines.kind_of(7 | WEBKIT_PAGE_TAG), EngineKind::WebKit);
        assert_eq!(engines.kind_of(7 | LADYBIRD_PAGE_TAG), EngineKind::Ladybird);
        assert_eq!(engines.outer(EngineKind::WebKit, 7), 7 | WEBKIT_PAGE_TAG);
        assert_eq!(engines.outer(EngineKind::Chrome, 7), 7);
        let moved = PageEvent::Opened { opener: 3, page: 4, url: String::new(), foreground: true }
            .map_pages(|page| page | WEBKIT_PAGE_TAG);
        assert_eq!(
            moved,
            PageEvent::Opened {
                opener: 3 | WEBKIT_PAGE_TAG,
                page: 4 | WEBKIT_PAGE_TAG,
                url: String::new(),
                foreground: true
            }
        );
    }
}

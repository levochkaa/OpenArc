//! Updates. On the Mac, Sparkle and the AppKit interface's policy in the app the shell runs in
//! (`openarc_native::updates`) report the toast every window draws above its dock (`window/update_toast.rs`) and
//! answer OpenArc ▸ Check for Updates…. On Windows and Linux the shell runs the updater itself (`openarc_update`):
//! it reads the platform's release feed at launch and every six hours while Automatic Updates is on, downloads and
//! checks the update, shows the same toast, and installs on quit (Restart and Update quits and starts the new build).
//! Both also install a downloaded update while the computer is idle (the screen saver runs or the screen is locked)
//! and no tab plays media, as the core's `idle_install` decides: the Mac's Sparkle in the app, which hears from the
//! shell whether media plays; here by quitting without asking and starting the new build.
//! A build that was not installed (run from where it was built) has no updater; one that cannot replace itself (a
//! system package) only offers the download. The Microsoft Store updates its own package, so Check for Updates… opens
//! OpenArc's page there.
//! Settings ▸ General ▸ Edition picks the engines an update brings; a change of edition installs from the release the
//! app already has.

use gpui::{App, Global, actions};

pub use openarc_native::updates::Toast;

actions!(openarc, [CheckForUpdates]);

#[derive(Default)]
struct Updates {
    toast: Option<Toast>,
}

impl Global for Updates {}

#[cfg(target_os = "macos")]
pub(crate) fn report_activity(cx: &mut App) {
    openarc_native::updates::set_media_active(crate::ui::window::windows::media_active(cx));
    openarc_native::updates::set_downloading(crate::ui::window::windows::downloads_active(cx));
}

/// Starts the updater, as the Mac app does once its first window shows.
pub fn start(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        let (sender, receiver) = async_channel::unbounded();
        if !openarc_native::updates::start(move |toast| {
            sender.try_send(toast).ok();
        }) {
            cx.on_action(|_: &CheckForUpdates, cx| unavailable(cx));
            return;
        }
        cx.on_action(|_: &CheckForUpdates, _| openarc_native::updates::check());
        cx.set_global(Updates::default());
        cx.spawn(async move |cx| {
            while let Ok(toast) = receiver.recv().await {
                cx.update(|cx| set_toast(toast, cx));
            }
        })
        .detach();
        // Events publish changes immediately. Also refresh after a window or an unloaded page went away
        // without a final event.
        cx.spawn(async move |cx| {
            loop {
                cx.update(report_activity);
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
            }
        })
        .detach();
    }
    #[cfg(not(target_os = "macos"))]
    desktop::start(cx);
}

fn unavailable(cx: &mut App) {
    use crate::ui::settings::strings::t;
    crate::ui::dialogs::alert_then(
        cx,
        &t("browser.updates.unavailable"),
        &t("browser.updates.unavailable_detail"),
        &[crate::ui::settings::ts("browser.js_dialog.ok")],
        |_, _| {},
    );
}

fn set_toast(toast: Option<Toast>, cx: &mut App) {
    if cx.try_global::<Updates>().is_none() {
        cx.set_global(Updates::default());
    }
    cx.global_mut::<Updates>().toast = toast;
    crate::ui::window::windows::redraw_all(cx);
}

/// The toast to show, if an update is ready or failed.
pub fn toast(cx: &App) -> Option<Toast> {
    cx.try_global::<Updates>().and_then(|updates| updates.toast.clone())
}

/// The toast's button: restart into the downloaded update, or open its download.
pub fn perform_toast_action(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::updates::perform_toast_action();
    }
    #[cfg(not(target_os = "macos"))]
    desktop::perform_toast_action(cx);
}

/// The toast's Automatic Updates checkbox and Settings' switch, once the preference holds the new value.
pub fn set_automatic(enabled: bool, cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::updates::set_automatic(enabled);
    }
    #[cfg(not(target_os = "macos"))]
    if enabled {
        desktop::check(false, cx);
    }
}

/// Checks only (the control file's `idle`): the computer counts as idle, as with the screen saver running, without
/// locking the machine the check runs on. Windows and Linux; the Mac app takes a distributed notification instead
/// (`BrowserIdleMonitor`).
pub fn set_simulated_idle(idle: bool) {
    #[cfg(not(target_os = "macos"))]
    desktop::SIMULATED_IDLE.store(idle, std::sync::atomic::Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    let _ = idle;
}

/// Whether this build updates itself: Settings shows the update rows only then.
pub fn available() -> bool {
    #[cfg(target_os = "macos")]
    return true;
    #[cfg(not(target_os = "macos"))]
    !openarc_update::asset_kinds().is_empty()
}

#[cfg(not(target_os = "macos"))]
pub(crate) use desktop::{chosen_edition, edition_changed, mark_relaunch};

#[cfg(not(target_os = "macos"))]
mod desktop {
    use crate::clock::Instant;
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use anyhow::{Context as _, Result, bail};
    use gpui::{App, Global};
    use openarc_update::{Feed, Staged, Transport, Updater};

    use super::{CheckForUpdates, Toast, set_toast};
    use crate::ui::settings::{prefs, strings::t};

    /// Between automatic checks.
    const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
    /// After launch, before the first: the windows and pages come first.
    const FIRST_CHECK: Duration = Duration::from_secs(15);

    /// The shell's own HTTP: WinHTTP on Windows, the system's libcurl on Linux.
    struct NativeHttp;

    impl Transport for NativeHttp {
        fn get(&self, url: &str) -> Result<Vec<u8>> {
            match openarc_native::request("GET", url, &[("Accept", "application/json")], None) {
                Some((status, body)) if (200..300).contains(&status) => Ok(body),
                Some((status, _)) => bail!("the server answered {status}"),
                None => bail!("the server cannot be reached"),
            }
        }

        fn download(&self, url: &str, destination: &Path) -> Result<()> {
            match openarc_native::download(url, destination, &mut |_| true) {
                Ok(status) if (200..300).contains(&status) => Ok(()),
                Ok(status) => bail!("the server answered {status}"),
                Err(error) => bail!("{error}"),
            }
        }
    }

    enum State {
        Idle,
        Checking {
            manual: bool,
        },
        /// Downloaded and checked: installs on quit.
        Ready(Staged),
        /// This install cannot replace itself: the toast opens the release's page.
        Notice(String),
        /// The last check or download failed; the toast's button tries again.
        Failed,
    }

    struct Desktop {
        updater: Arc<Updater<NativeHttp>>,
        state: State,
        /// Restart and Update: the quit starts the new build.
        relaunch: bool,
    }

    impl Global for Desktop {}

    pub(super) fn start(cx: &mut App) {
        if openarc_update::asset_kinds().is_empty() {
            cx.on_action(|_: &CheckForUpdates, cx| {
                if openarc_native::store_package::packaged() {
                    cx.open_url(openarc_native::store_package::STORE_PAGE);
                } else {
                    super::unavailable(cx);
                }
            });
            log::info!("no updater: this build was not installed by its installer");
            return;
        }
        let updater = Updater::new(NativeHttp, crate::launch::data_directory().join("Updates"));
        let state = match updater.staged().filter(brings_chosen_edition) {
            Some(staged) => State::Ready(staged),
            None => {
                // The installer of the update now running, or a download of an older build or another edition.
                updater.clear_staged();
                State::Idle
            }
        };
        log::info!("updates: version {} ({}), feed {}", openarc_update::VERSION, openarc_update::BUILD, feed_url());
        cx.set_global(Desktop { updater: Arc::new(updater), state, relaunch: false });
        show(cx);
        cx.on_action(|_: &CheckForUpdates, cx| check(true, cx));
        cx.on_app_quit(|cx| {
            install_on_quit(cx);
            async {}
        })
        .detach();
        cx.spawn(async move |cx| watch_idle(cx).await).detach();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(FIRST_CHECK).await;
            loop {
                cx.update(|cx| {
                    if prefs::flag(prefs::key::AUTOMATIC_UPDATES, true) {
                        check(false, cx);
                    }
                });
                cx.background_executor().timer(INTERVAL).await;
            }
        })
        .detach();
    }

    fn feed_url() -> String {
        openarc_update::feed_url(openarc_update::OS, &channel())
    }

    fn channel() -> String {
        prefs::text(prefs::key::UPDATE_CHANNEL).filter(|channel| channel == "beta").unwrap_or_else(|| "stable".into())
    }

    /// The edition updates install: Settings' choice, else the installed one.
    pub(crate) fn chosen_edition() -> &'static str {
        let stored = prefs::text(prefs::key::UPDATE_EDITION);
        openarc_update::resolve_edition(stored.as_deref(), openarc_update::installed_edition())
    }

    /// Whether a downloaded update still brings the chosen edition; a file from before editions names none and does.
    fn brings_chosen_edition(staged: &Staged) -> bool {
        staged.asset.edition.as_deref().is_none_or(|edition| edition == chosen_edition())
    }

    /// Settings ▸ General ▸ Edition changed: an update waiting with other engines goes, and the chosen edition comes
    /// right away, whether or not automatic updates are on: the person just asked for it.
    pub(crate) fn edition_changed(cx: &mut App) {
        if !cx.has_global::<Desktop>() {
            return;
        }
        let desktop = cx.global_mut::<Desktop>();
        if matches!(&desktop.state, State::Ready(staged) if !brings_chosen_edition(staged)) {
            desktop.updater.clear_staged();
            desktop.state = State::Idle;
            show(cx);
        }
        check(false, cx);
    }

    /// The toast for the state.
    fn show(cx: &mut App) {
        let toast = cx.try_global::<Desktop>().and_then(|desktop| match &desktop.state {
            State::Ready(_) => {
                Some(Toast { title: t("browser.updates.ready.title"), action: t("browser.updates.restart_action") })
            }
            State::Notice(_) => {
                Some(Toast { title: t("browser.updates.ready.title"), action: t("browser.updates.download_action") })
            }
            State::Failed => {
                Some(Toast { title: t("browser.updates.failed.title"), action: t("browser.updates.download_action") })
            }
            State::Idle | State::Checking { .. } => None,
        });
        set_toast(toast, cx);
    }

    fn show_progress(cx: &mut App) {
        crate::ui::window::windows::show_update_progress(t("browser.updates.checking"), cx);
    }

    /// Reads the feed and, with a newer build, downloads it; `manual` (Check for Updates…) also says when there is
    /// none or the check failed.
    pub(super) fn check(manual: bool, cx: &mut App) {
        if !cx.has_global::<Desktop>() {
            return;
        }
        let desktop = cx.global_mut::<Desktop>();
        match &mut desktop.state {
            State::Checking { manual: requested } => {
                *requested |= manual;
                if manual {
                    show_progress(cx);
                }
                return;
            }
            State::Ready(_) => {
                if manual {
                    crate::ui::dialogs::alert_then(
                        cx,
                        &t("browser.updates.ready.title"),
                        &t("browser.updates.ready_detail"),
                        &[crate::ui::settings::ts("browser.js_dialog.ok")],
                        |_, _| {},
                    );
                }
                return;
            }
            _ => {}
        }
        let previous = std::mem::replace(&mut desktop.state, State::Checking { manual });
        let updater = desktop.updater.clone();
        if manual {
            show_progress(cx);
        }
        let channel = channel();
        let edition = chosen_edition();
        let work = cx.background_executor().spawn(async move { find_and_download(&updater, &channel, edition) });
        cx.spawn(async move |cx| {
            let outcome = work.await;
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                let desktop = cx.global_mut::<Desktop>();
                let manual = matches!(desktop.state, State::Checking { manual: true });
                desktop.state = match outcome {
                    Ok(Found::Staged(staged)) => {
                        log::info!("update {} ({}) downloaded and checked", staged.version, staged.build);
                        State::Ready(staged)
                    }
                    Ok(Found::Notice(page)) => State::Notice(page),
                    Ok(Found::Nothing) => State::Idle,
                    Err(error) => {
                        log::warn!("update check failed: {error:#}");
                        // As Sparkle: a check of its own fails quietly (offline, the server down) and keeps what
                        // the app had; only Check for Updates… says it failed.
                        match previous {
                            State::Notice(page) if !manual => State::Notice(page),
                            _ if manual => State::Failed,
                            _ => State::Idle,
                        }
                    }
                };
                // The choice changed while this one was on its way.
                if edition != chosen_edition() {
                    return edition_changed(cx);
                }
                let up_to_date = matches!(desktop.state, State::Idle);
                show(cx);
                if manual && up_to_date {
                    let message = crate::ui::settings::tf(
                        "browser.updates.up_to_date.message",
                        &[openarc_update::VERSION, &openarc_update::BUILD.to_string()],
                    );
                    crate::ui::dialogs::alert_then(
                        cx,
                        &crate::ui::settings::t("browser.updates.up_to_date.title"),
                        &message,
                        &[crate::ui::settings::ts("browser.js_dialog.ok")],
                        |_, _| {},
                    );
                }
            });
        })
        .detach();
    }

    enum Found {
        Nothing,
        Staged(Staged),
        Notice(String),
    }

    fn find_and_download(updater: &Updater<NativeHttp>, channel: &str, edition: &str) -> Result<Found> {
        let Some(feed) = updater.check(channel, edition)? else { return Ok(Found::Nothing) };
        let asset = feed.asset(openarc_update::asset_kinds(), openarc_update::ARCH, edition);
        if !openarc_update::can_install_in_place() {
            // The page and the package manager keep the installed edition: another one downloads itself.
            let switching = edition != openarc_update::installed_edition();
            let page = asset
                .filter(|_| switching)
                .map(|asset| asset.url.clone())
                .or_else(|| page(&feed, asset))
                .context("the release has no page to download it from")?;
            return Ok(Found::Notice(page));
        }
        let asset = asset.with_context(|| format!("release {} has no file for this platform", feed.build))?;
        Ok(Found::Staged(updater.download(&feed, asset)?))
    }

    fn page(feed: &Feed, asset: Option<&openarc_update::Asset>) -> Option<String> {
        feed.download_page(asset).map(str::to_owned)
    }

    pub(crate) fn mark_relaunch(cx: &mut App) {
        cx.global_mut::<Desktop>().relaunch = true;
    }

    pub(super) fn perform_toast_action(cx: &mut App) {
        if !cx.has_global::<Desktop>() {
            return;
        }
        let desktop = cx.global_mut::<Desktop>();
        match &desktop.state {
            State::Ready(_) => {
                // Carry Restart through the quit prompts. Only the accepted request may set relaunch.
                cx.defer(|cx| {
                    crate::ui::window::windows::request_quit(crate::ui::window::QuitIntent::InstallUpdate, cx)
                });
            }
            State::Notice(page) => {
                let page = page.clone();
                cx.defer(move |cx| crate::ui::settings::open_url(&page, cx));
            }
            State::Failed => check(true, cx),
            State::Idle | State::Checking { .. } => {}
        }
    }

    /// Checks only: the computer counts as idle (`super::set_simulated_idle`).
    pub(super) static SIMULATED_IDLE: AtomicBool = AtomicBool::new(false);

    /// While an update waits, asks every few seconds whether the computer is idle (on a background thread: Linux asks
    /// the desktop over D-Bus) and whether a tab plays media; once the core says the update is due, quits without
    /// asking and starts the new build, as Restart and Update does.
    async fn watch_idle(cx: &mut gpui::AsyncApp) {
        let interval = Duration::from_secs_f64(openarc_core::idle_install::IDLE_INSTALL_CHECK_SECONDS);
        let mut idle_since: Option<Instant> = None;
        loop {
            cx.background_executor().timer(interval).await;
            let ready = cx.update(|cx| {
                cx.try_global::<Desktop>().is_some_and(|desktop| matches!(desktop.state, State::Ready(_)))
            });
            if !ready {
                idle_since = None;
                continue;
            }
            let idle = SIMULATED_IDLE.load(Ordering::Relaxed)
                || cx.background_executor().spawn(async { openarc_native::idle::computer_idle() }).await;
            idle_since = if idle { idle_since.or_else(|| Some(Instant::now())) } else { None };
            let installed = cx.update(|cx| {
                let state = openarc_core::idle_install::CoreIdleInstallState {
                    // A manual check can replace the staged update during the background idle query.
                    update_ready: cx
                        .try_global::<Desktop>()
                        .is_some_and(|desktop| matches!(desktop.state, State::Ready(_))),
                    idle_seconds: idle_since.map(|since| since.elapsed().as_secs_f64()),
                    media_active: crate::ui::window::windows::media_active(cx),
                    downloads_active: crate::ui::window::windows::downloads_active(cx),
                };
                if !openarc_core::idle_install::idle_install_due(state) {
                    return false;
                }
                // The relaunch would lose a session that cannot be saved, and nobody is there to be asked.
                if crate::ui::window::windows::unsaved(cx) {
                    return false;
                }
                log::info!("installing the downloaded update while the computer is idle");
                mark_relaunch(cx);
                crate::ui::window::windows::quit_for_update(cx);
                true
            });
            if installed {
                return;
            }
        }
    }

    /// The app quits with a downloaded update: its installer replaces the app once the process is gone.
    fn install_on_quit(cx: &mut App) {
        let Some(desktop) = cx.try_global::<Desktop>() else { return };
        let State::Ready(staged) = &desktop.state else { return };
        // Headless, the supervisor's service starts the browser again; a launch from here would have no display.
        let relaunch = desktop.relaunch && !crate::headless::enabled();
        if let Err(error) = openarc_update::install(staged, relaunch, crate::platform::stray_display_variables()) {
            log::error!("cannot install update {}: {error:#}", staged.build);
        }
    }
}

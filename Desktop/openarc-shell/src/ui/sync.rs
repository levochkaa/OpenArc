//! Sync's timers and worker on GPUI's loop, as the Mac app's `BrowserSyncService` keeps them: a pull at sign-in and
//! every 15 s while the app is in use, a push 0.75 s after a save, a retry after a failure that waits twice as long
//! each time up to 64 s, and one worker that runs the core's jobs one at a time. A job's server exchanges run off the
//! main thread; what a step asked of the interface (`crate::sync::HostEvent`) is done once it pauses: the account's
//! session shows in every window of the profile, synced Boosts replace the app's, and Accounts shows when sync last
//! reached the server. Boost edits go up as the Mac app's `BrowserBoostSyncBridge` sends them.

use std::{
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use gpui::{App, AsyncApp, Global};
use openarc_core::{
    boosts::{
        CoreBoost, CoreBoostSyncEdits, boost_local_sync_entries, boost_sync_edits, boost_sync_merged,
        boost_sync_operations,
    },
    store::CoreSessionStore,
    sync::{
        model::CoreSyncMobileTabEntry,
        service::{CoreSyncEffect, CoreSyncEffectResult, CoreSyncJob, CoreSyncPhase, CoreSyncService},
    },
};

use crate::{
    account::{self, AccountError, AuthSession, CoreSyncBinding, SyncBinding},
    session::SessionStorage,
    sync::{self as transport, HostEvent, HostInputs, SyncCommand, SyncHost, TransportError},
};

const PUSH_DEBOUNCE: Duration = Duration::from_millis(750);
const POLL_INTERVAL: Duration = Duration::from_secs(15);
const RETRY_DELAY: Duration = Duration::from_secs(2);
/// The Boost editor saves while the person types: edits go up after this pause, removals at once.
const BOOST_DEBOUNCE: Duration = Duration::from_secs(2);
const EXPIRY_SWEEP_INTERVAL: f64 = 60.;
const EXPIRY_ACTIVITY_REFRESH_INTERVAL: f64 = 300.;
/// A server answer is stored once no input came for this long, at most after `INPUT_PAUSE_LIMIT`.
const INPUT_PAUSE: f64 = 0.3;
const INPUT_PAUSE_LIMIT: Duration = Duration::from_secs(2);

/// The Boost edits waiting to go up (`BrowserBoostSyncBridge`).
#[derive(Default)]
struct BoostEdits {
    edits: CoreBoostSyncEdits,
    flush_generation: u64,
}

/// The profile's sync: the core's service and what runs it.
pub(crate) struct SyncRuntime {
    service: Arc<CoreSyncService>,
    host: Arc<SyncHost>,
    store: Arc<CoreSessionStore>,
    binding: Rc<RuntimeBinding>,
    /// Each timer runs while its generation is the current one; a new one or a cancel moves it on.
    push_generation: u64,
    poll_generation: u64,
    polling: bool,
    retry_generation: u64,
    retrying: bool,
    retry_attempt: u32,
    processing: bool,
    /// The last transport error of the running step, for its report.
    transport_error: Option<TransportError>,
    failures: SyncFailures,
    last_sync: Option<SystemTime>,
    boosts: BoostEdits,
}

impl Global for SyncRuntime {}

/// Announce a failure once. A successful pull must not rearm a still-failing push.
#[derive(Default)]
struct SyncFailures(Vec<CoreSyncPhase>);

impl SyncFailures {
    fn failed(&mut self, phase: CoreSyncPhase) -> bool {
        let first = self.0.is_empty();
        if !self.0.contains(&phase) {
            self.0.push(phase);
        }
        first
    }

    fn succeeded(&mut self, phase: CoreSyncPhase) {
        self.0.retain(|failed| *failed != phase);
    }
}

/// The profile's binding, which also starts and stops the runtime's timers with the session.
pub(crate) struct RuntimeBinding(CoreSyncBinding);

impl RuntimeBinding {
    fn session_changed(signed_in: bool) {
        transport::send(SyncCommand::SessionChanged { signed_in });
    }
}

impl SyncBinding for RuntimeBinding {
    fn requires_sign_in(&self) -> bool {
        self.0.requires_sign_in()
    }

    fn binding_state(
        &self,
        session: &AuthSession,
    ) -> Result<openarc_core::sync::service::CoreSyncBindingState, AccountError> {
        self.0.binding_state(session)
    }

    fn complete_authentication(&self, session: &AuthSession) -> Result<(), AccountError> {
        self.0.complete_authentication(session)
    }

    fn enable(&self, session: &AuthSession) -> Result<(), AccountError> {
        self.0.enable(session)
    }

    fn resume(&self, session: &AuthSession) -> Result<(), AccountError> {
        self.0.resume(session)
    }

    fn suspend(&self) -> Result<(), AccountError> {
        Self::session_changed(false);
        self.0.suspend()
    }

    fn sign_out(&self) -> Result<(), AccountError> {
        Self::session_changed(false);
        self.0.sign_out()
    }

    fn session_did_change(&self, session: Option<&AuthSession>) {
        self.0.session_did_change(session);
        Self::session_changed(session.is_some());
    }

    fn forget_account(&self, remove_credentials: &dyn Fn() -> bool) -> Result<(), AccountError> {
        Self::session_changed(false);
        self.0.forget_account(remove_credentials)
    }
}

/// The profile's binding, when this build syncs and the profile keeps its session in a database.
pub(crate) fn binding(cx: &App) -> Option<Rc<dyn SyncBinding>> {
    cx.try_global::<SyncRuntime>().map(|runtime| runtime.binding.clone() as Rc<dyn SyncBinding>)
}

/// When sync last reached the server: a pull or a push that went through.
pub(crate) fn last_sync(cx: &App) -> Option<SystemTime> {
    cx.try_global::<SyncRuntime>().and_then(|runtime| runtime.last_sync)
}

/// A copy started with `--no-activate` stands in for a person using it, so it syncs in the background too.
fn runs_in_background() -> bool {
    crate::launch::args().into_iter().any(|argument| argument == "--no-activate")
}

fn runtime_active(cx: &mut App) -> bool {
    if runs_in_background() || cx.active_window().is_some() {
        return true;
    }
    // X11 clears GPUI's keyboard focus when the page takes it. The containing
    // window stays active until focus leaves the application.
    #[cfg(target_os = "linux")]
    {
        cx.windows()
            .into_iter()
            .any(|handle| handle.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false))
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Starts sync for the profile's storage, once its first window is up. The account panel's model reads the saved
/// session and hands it to the service (`BrowserAccountStore.init`).
pub(crate) fn start(storage: Option<&Rc<dyn SessionStorage>>, cx: &mut App) {
    if cx.has_global::<SyncRuntime>() {
        return;
    }
    let (Some(base_url), Some(store)) = (account::base_url(), storage.and_then(|storage| storage.core_store())) else {
        return;
    };
    let Some(commands) = transport::commands() else { return };
    let host = SyncHost::new(base_url);
    let active = runtime_active(cx);
    let service = CoreSyncService::new(
        store.clone(),
        host.clone(),
        active,
        EXPIRY_SWEEP_INTERVAL,
        EXPIRY_ACTIVITY_REFRESH_INTERVAL,
    );
    let binding = Rc::new(RuntimeBinding(CoreSyncBinding::new(service.clone(), store.clone())));
    cx.set_global(SyncRuntime {
        service,
        host,
        store,
        binding,
        push_generation: 0,
        poll_generation: 0,
        polling: false,
        retry_generation: 0,
        retrying: false,
        retry_attempt: 0,
        processing: false,
        transport_error: None,
        failures: Default::default(),
        last_sync: None,
        boosts: BoostEdits::default(),
    });
    cx.spawn(async move |cx| {
        while let Ok(command) = commands.recv().await {
            cx.update(|cx| handle(command, cx));
        }
    })
    .detach();
    reconcile_boosts(cx);
    reload_mobile_tabs(cx);
    let Some(key) = account::credential_key() else {
        crate::ui::settings::accounts::load_account(cx);
        return;
    };
    // Elsewhere the session is in the system's credential store, which answers later; sync waits for it.
    account::set_persistence(|data| transport::send(SyncCommand::PersistSession(data)));
    let read = crate::credentials::read(&key, cx);
    cx.spawn(async move |cx| {
        let data = read.await.unwrap_or_else(|error| {
            log::error!("cannot read the account's session: {error:#}");
            None
        });
        account::restore_session(data.as_ref().map(|(_, data)| data.as_slice()));
        cx.update(crate::ui::settings::accounts::load_account);
    })
    .detach();
}

/// Outside macOS: keeps the session in the system's credential store, or removes it.
fn persist_session(data: Option<Vec<u8>>, cx: &mut App) {
    let Some(key) = account::credential_key() else { return };
    let written = match data {
        Some(data) => crate::credentials::write(&key, "auth-session", &data, cx),
        None => crate::credentials::delete(&key, cx),
    };
    cx.spawn(async move |_| {
        if let Err(error) = written.await {
            log::error!("cannot keep the account's session: {error:#}");
        }
    })
    .detach();
}

thread_local! {
    /// The tabs of the account's phones and tablets, as a computer lists them under From iPhone
    /// (`BrowserMobileTabsFeed`): the latest used first. A computer only reads them.
    static MOBILE_TABS: std::cell::RefCell<Vec<CoreSyncMobileTabEntry>> = std::cell::RefCell::default();
}

/// The account's mobile tabs, the latest used first; none while the profile does not sync them.
pub(crate) fn mobile_tabs(profile: &str) -> Vec<CoreSyncMobileTabEntry> {
    if profile != crate::profiles::WINDOW_PROFILE {
        return Vec::new();
    }
    MOBILE_TABS.with(|tabs| tabs.borrow().clone())
}

pub(crate) fn mobile_groups(profile: &str) -> Vec<openarc_core::sync::mobile_tabs::devices::CoreMobileTabGroup> {
    openarc_core::sync::mobile_tabs::devices::groups(mobile_tabs(profile))
}

/// Reads the mobile tabs again after sync changed them; the windows and menus show them.
fn reload_mobile_tabs(cx: &mut App) {
    let Some(runtime) = cx.try_global::<SyncRuntime>() else { return };
    let tabs = match runtime.store.load_sync_mobile_tab_state() {
        Ok(state) => state.map(openarc_core::sync::mobile_tabs::devices::feed).unwrap_or_default(),
        Err(error) => {
            log::error!("cannot read the mobile tabs: {error:#}");
            return;
        }
    };
    if MOBILE_TABS.with(|known| *known.borrow() == tabs) {
        return;
    }
    MOBILE_TABS.with(|known| *known.borrow_mut() = tabs);
    super::window::windows::redraw_all(cx);
}

fn sync_runtime(cx: &mut App) -> Option<&mut SyncRuntime> {
    cx.try_global::<SyncRuntime>()?;
    Some(cx.global_mut::<SyncRuntime>())
}

fn handle(command: SyncCommand, cx: &mut App) {
    match command {
        SyncCommand::SessionChanged { signed_in } => {
            cancel_pending_work(cx);
            if let Some(runtime) = sync_runtime(cx) {
                runtime.last_sync = None;
                runtime.failures = Default::default();
            }
            if signed_in {
                schedule_pull(cx);
                start_polling(cx);
            }
        }
        SyncCommand::LocalSaved => schedule_push(cx),
        SyncCommand::BoostsEdited { previous, current } => boosts_edited(previous, current, cx),
        SyncCommand::PersistSession(data) => persist_session(data, cx),
    }
}

/// Whether the app is in use changed: sync moves only while it is (`setRuntimeActive`).
pub(crate) fn activation_changed(cx: &mut App) {
    cx.defer(|cx| {
        let active = runtime_active(cx);
        let Some(runtime) = sync_runtime(cx) else { return };
        if !runtime.service.set_runtime_active(active) {
            return;
        }
        cancel_pending_work(cx);
        if active {
            schedule_pull(cx);
            start_polling(cx);
        }
    });
}

/// The automatic archival setting changed: the next step sweeps expired tabs at once (`requestExpirySweep`).
pub(crate) fn request_expiry_sweep(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    runtime.service.request_expiry_sweep();
    schedule_pull(cx);
}

/// The core has dropped the generation's work: its timers stop too. A running worker finishes its step.
fn cancel_pending_work(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    runtime.push_generation += 1;
    runtime.poll_generation += 1;
    runtime.polling = false;
    clear_retry(runtime);
}

fn clear_retry(runtime: &mut SyncRuntime) {
    runtime.retry_generation += 1;
    runtime.retrying = false;
    runtime.retry_attempt = 0;
}

/// A window saved the session, with its changes queued in the same write: they go up after a pause.
fn schedule_push(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    if !runtime.service.has_supported_push_versions() {
        schedule_pull(cx);
        return;
    }
    runtime.push_generation += 1;
    let generation = runtime.push_generation;
    let Some(context) = runtime.service.current_context() else { return };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(PUSH_DEBOUNCE).await;
        cx.update(|cx| {
            let Some(runtime) = sync_runtime(cx) else { return };
            if runtime.push_generation != generation || !runtime.service.is_current(context.clone()) {
                return;
            }
            runtime.service.request_push(context);
            start_processing(cx);
        });
    })
    .detach();
}

fn schedule_pull(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    let Some(context) = runtime.service.current_context() else { return };
    runtime.service.request_pull(context);
    start_processing(cx);
}

fn start_polling(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    if runtime.polling {
        return;
    }
    let Some(context) = runtime.service.current_context() else { return };
    runtime.polling = true;
    runtime.poll_generation += 1;
    let generation = runtime.poll_generation;
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL_INTERVAL).await;
            let polling = cx.update(|cx| {
                let Some(runtime) = sync_runtime(cx) else { return false };
                if runtime.poll_generation != generation || !runtime.service.is_current(context.clone()) {
                    return false;
                }
                if !runtime.retrying {
                    schedule_pull(cx);
                }
                true
            });
            if !polling {
                return;
            }
        }
    })
    .detach();
}

fn schedule_retry(context: openarc_core::sync::service::CoreSyncContext, cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    if runtime.retrying || !runtime.service.is_current(context.clone()) {
        return;
    }
    let delay = RETRY_DELAY * (1 << runtime.retry_attempt.min(5));
    runtime.retry_attempt = (runtime.retry_attempt + 1).min(5);
    runtime.retrying = true;
    runtime.retry_generation += 1;
    let generation = runtime.retry_generation;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|cx| {
            let Some(runtime) = sync_runtime(cx) else { return };
            if runtime.retry_generation != generation {
                return;
            }
            runtime.retrying = false;
            if runtime.service.is_current(context) {
                schedule_pull(cx);
            }
        });
    })
    .detach();
}

/// One worker runs the core's jobs, a pull before a push, until none is left for its generation.
fn start_processing(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    if runtime.processing {
        return;
    }
    runtime.processing = true;
    let generation = runtime.service.generation();
    cx.spawn(async move |cx| {
        loop {
            let job = cx.update(|cx| sync_runtime(cx).and_then(|runtime| runtime.service.clone().next_job(generation)));
            let Some(job) = job else { break };
            run(job, cx).await;
        }
        cx.update(|cx| {
            let Some(runtime) = sync_runtime(cx) else { return };
            runtime.processing = false;
            if runtime.service.has_pending_work() {
                start_processing(cx);
            }
        });
    })
    .detach();
}

/// Runs one step: performs each effect the core asks for and answers it.
async fn run(job: Arc<CoreSyncJob>, cx: &mut AsyncApp) {
    let Some((host, store)) = cx.update(|cx| {
        let runtime = sync_runtime(cx)?;
        runtime.transport_error = None;
        Some((runtime.host.clone(), runtime.store.clone()))
    }) else {
        return;
    };
    let mut result = CoreSyncEffectResult::Start;
    loop {
        let effect = cx.update(|cx| {
            prepare(&host, cx);
            let effect = job.resume(result);
            for event in host.take_events() {
                perform(event, cx);
            }
            effect
        });
        result = match effect {
            CoreSyncEffect::Pull { cursor, protocol_version, session } => {
                let base_url = host.base_url().to_owned();
                let answer = cx
                    .background_executor()
                    .spawn(async move { transport::pull(&base_url, &session, cursor, protocol_version) })
                    .await;
                match answer {
                    Ok(response) => CoreSyncEffectResult::Pulled { response },
                    Err(error) => {
                        let bootstrap_version = match error {
                            TransportError::Bootstrap(version) => Some(version),
                            _ => None,
                        };
                        remember(error, cx);
                        CoreSyncEffectResult::PullFailed { bootstrap_version }
                    }
                }
            }
            CoreSyncEffect::Push { mutation, session } => {
                let base_url = host.base_url().to_owned();
                let answer = cx
                    .background_executor()
                    .spawn(async move { transport::push(&base_url, &session, &mutation) })
                    .await;
                match answer {
                    Ok(response) => CoreSyncEffectResult::Pushed { response },
                    Err(error) => {
                        // The core knows whether the row is one it rewrote; any other row fails as a push does.
                        let conflicted = matches!(error, TransportError::Conflict);
                        remember(error, cx);
                        if conflicted { CoreSyncEffectResult::PushConflicted } else { CoreSyncEffectResult::PushFailed }
                    }
                }
            }
            CoreSyncEffect::WaitForInputPause => {
                let deadline = Instant::now() + INPUT_PAUSE_LIMIT;
                while openarc_native::seconds_since_input() < INPUT_PAUSE && Instant::now() < deadline {
                    cx.background_executor().timer(Duration::from_millis(50)).await;
                }
                CoreSyncEffectResult::InputPaused
            }
            CoreSyncEffect::ExpiryCandidates {
                owner,
                state,
                now,
                ignoring_mutation_id,
                after,
                excluding,
                validating_entity_ids,
            } => {
                let store = store.clone();
                let batch = cx
                    .background_executor()
                    .spawn(async move {
                        store.sync_expiry_candidates(
                            owner,
                            state,
                            now,
                            ignoring_mutation_id,
                            after,
                            excluding,
                            validating_entity_ids,
                        )
                    })
                    .await;
                match batch {
                    Ok(batch) => CoreSyncEffectResult::Candidates { batch },
                    Err(error) => CoreSyncEffectResult::CandidatesFailed { error },
                }
            }
            CoreSyncEffect::Finished => return,
        };
    }
}

fn remember(error: TransportError, cx: &mut AsyncApp) {
    cx.update(|cx| {
        if let Some(runtime) = sync_runtime(cx) {
            runtime.transport_error = Some(error);
        }
    });
}

/// Before a step goes on: the windows' changes are saved, so a stored answer cannot overwrite them, and the host
/// knows this device's Boosts.
fn prepare(host: &SyncHost, cx: &mut App) {
    super::window::windows::save_pending(cx);
    // Boosts waiting for their synced script to be turned on here came from sync, so they are left out.
    let boosts = boost_local_sync_entries(crate::boosts::shared().borrow().boosts().to_vec());
    // When Today tabs expire and which never do, from the profile's windows and the synced setting.
    let expiry = super::window::expiry_scheduling_state(cx);
    host.set_inputs(HostInputs { boosts, expiry });
}

fn perform(event: HostEvent, cx: &mut App) {
    match event {
        HostEvent::Snapshot(snapshot) => super::window::windows::apply_synced_session(snapshot, cx),
        HostEvent::SpacesRenamed(renames) => {
            super::window::windows::spaces_renamed(&renames, cx);
            crate::ui::settings::links::spaces_renamed(&renames);
            crate::ui::settings::shortcuts::spaces_renamed(&renames, cx);
        }
        HostEvent::ArchiveChanged => super::window::windows::archive_did_change(cx),
        HostEvent::MobileTabsChanged => reload_mobile_tabs(cx),
        HostEvent::BoostsChanged => apply_synced_boosts(cx),
        HostEvent::Succeeded(phase) => {
            if let Some(runtime) = sync_runtime(cx) {
                runtime.failures.succeeded(phase);
                runtime.last_sync = Some(SystemTime::now());
            }
            crate::ui::settings::refresh(cx);
        }
        HostEvent::Failed(phase, failure) => {
            if sync_runtime(cx).is_some_and(|runtime| runtime.failures.failed(phase)) {
                super::window::windows::note_sync_issue(cx);
            }
            let error = sync_runtime(cx).and_then(|runtime| runtime.transport_error.take());
            let name = if phase == CoreSyncPhase::Push { "push" } else { "pull" };
            match error {
                Some(error) => log::error!("sync {name} failed: {error}"),
                None => log::error!("sync {name} failed: {failure:?}"),
            }
        }
        HostEvent::ScheduleRetry(context) => schedule_retry(context, cx),
        HostEvent::ClearRetry => {
            if let Some(runtime) = sync_runtime(cx) {
                clear_retry(runtime);
            }
        }
    }
}

// MARK: - Boosts

/// The app's Boosts changed here: a removal goes up at once, so quitting cannot bring it back; edits after a pause.
fn boosts_edited(previous: Vec<CoreBoost>, current: Vec<CoreBoost>, cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    let edits = &mut runtime.boosts;
    edits.edits = boost_sync_edits(previous, current, std::mem::take(&mut edits.edits));
    if !edits.edits.removed.is_empty() {
        flush_boosts(cx);
    } else if !edits.edits.changed_ids.is_empty() {
        edits.flush_generation += 1;
        let generation = edits.flush_generation;
        cx.spawn(async move |cx| {
            cx.background_executor().timer(BOOST_DEBOUNCE).await;
            cx.update(|cx| {
                if sync_runtime(cx).is_some_and(|runtime| runtime.boosts.flush_generation == generation) {
                    flush_boosts(cx);
                }
            });
        })
        .detach();
    }
}

/// Queues the Boost edits still waiting for their pause.
fn flush_boosts(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    let edits = &mut runtime.boosts;
    edits.flush_generation += 1;
    if edits.edits == CoreBoostSyncEdits::default() {
        return;
    }
    let CoreBoostSyncEdits { changed_ids: changed, removed } = std::mem::take(&mut edits.edits);
    // Before boost sync starts, its first upload takes every local Boost.
    let state = match runtime.store.load_sync_boost_state() {
        Ok(Some(state)) => state,
        Ok(None) => return,
        Err(error) => {
            log::error!("boost sync read failed: {error}");
            return;
        }
    };
    let local = crate::boosts::shared().borrow().boosts().to_vec();
    queue_boosts(boost_sync_operations(changed, removed, local, state), cx);
}

fn queue_boosts(operations: Vec<openarc_core::sync::model::CoreSyncBoostOperation>, cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    if operations.is_empty() {
        return;
    }
    match runtime.store.enqueue_sync_boosts(operations) {
        Ok(true) => schedule_push(cx),
        Ok(false) => {}
        Err(error) => log::error!("boost sync write failed: {error}"),
    }
}

/// At launch: Boosts made while this profile could not queue them go up, and Boosts changed elsewhere come down.
fn reconcile_boosts(cx: &mut App) {
    let Some(runtime) = sync_runtime(cx) else { return };
    let state = match runtime.store.load_sync_boost_state() {
        Ok(Some(state)) => state,
        Ok(None) => return,
        Err(error) => {
            log::error!("boost sync read failed: {error}");
            return;
        }
    };
    let local = crate::boosts::shared().borrow().boosts().to_vec();
    let unknown: Vec<String> =
        local.iter().filter(|boost| !state.knows(&boost.sync_id)).map(|boost| boost.sync_id.clone()).collect();
    queue_boosts(boost_sync_operations(unknown, Vec::new(), local, state), cx);
    apply_synced_boosts(cx);
}

/// Sync's Boosts changed: each site's synced Boost shows in this device's order, then those new here.
fn apply_synced_boosts(cx: &mut App) {
    flush_boosts(cx);
    let Some(runtime) = sync_runtime(cx) else { return };
    let state = match runtime.store.load_sync_boost_state() {
        Ok(Some(state)) => state,
        Ok(None) => return,
        Err(error) => {
            log::error!("boost sync read failed: {error}");
            return;
        }
    };
    let local = crate::boosts::shared().borrow().boosts().to_vec();
    let merged = boost_sync_merged(local.clone(), state);
    if merged != local {
        super::window::BrowserWindow::set_synced_boosts(merged, cx);
    }
}

#[cfg(test)]
mod tests {
    use openarc_core::sync::model::CoreSyncMobileTabRecord;

    use super::*;

    fn tab(id: &str, created_at: f64, last_activity_at: Option<f64>) -> CoreSyncMobileTabEntry {
        CoreSyncMobileTabEntry {
            id: id.to_owned(),
            record: CoreSyncMobileTabRecord {
                url_string: format!("https://{id}.example/"),
                title: None,
                created_at,
                last_activity_at,
            },
        }
    }

    #[test]
    fn retries_report_only_one_issue_until_both_directions_recover() {
        use CoreSyncPhase::{Pull, Push};
        let mut failures = SyncFailures::default();
        assert!(failures.failed(Push));
        assert!(!failures.failed(Push));
        assert!(!failures.failed(Pull));
        failures.succeeded(Pull);
        assert!(!failures.failed(Push));
        failures.succeeded(Push);
        assert!(failures.failed(Pull));
    }

    #[test]
    fn mobile_tabs_list_the_latest_used_first() {
        let live = [tab("a", 10., None), tab("c", 1., Some(30.)), tab("b", 10., None)]
            .into_iter()
            .map(|tab| (tab.id, tab.record))
            .collect();
        let tabs =
            openarc_core::sync::mobile_tabs::devices::feed(openarc_core::sync::mobile_tabs::CoreSyncMobileTabState {
                live,
                deleted: vec![],
            });
        let ids: Vec<&str> = tabs.iter().map(|tab| tab.id.as_str()).collect();
        assert_eq!(ids, ["c", "a", "b"]);
    }
}

//! Sync with the OpenArc account, as the Mac app's `BrowserSyncService` and `BrowserRemoteSyncClient` run it: the
//! core's service (`openarc_core::sync::service`) holds the account state and runs each pull and push as a job; this
//! gives it the transport over HTTP and a host that records what a step asked of the interface, which the interface
//! (`ui::sync`) takes once the step pauses. No GPUI here.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use openarc_core::{
    boosts::{CoreBoost, CoreBoostSyncEdits, boost_sync_merged, boost_sync_operations},
    bytes::Bytes,
    store::{
        CoreSessionStore,
        records::{CoreSyncExpirySchedulingState, CoreSyncSpaceRename},
    },
    sync::{
        boosts::CoreSyncBoostState,
        codec::{CoreSyncPullResponse, CoreSyncPushResponse},
        model::{
            CoreQueuedMutation, CoreSessionSnapshot, CoreSyncBoostEntry, CoreSyncBoostOperation, CoreSyncMobileTabEntry,
        },
        service::{
            CoreAuthSession, CoreSyncContext, CoreSyncEffect, CoreSyncEffectResult, CoreSyncFailure, CoreSyncHost,
            CoreSyncPhase, validate_receipt,
        },
        wire,
    },
};

/// A pull asks for at most this many events a page.
const PULL_LIMIT: i64 = 500;

/// Why an exchange with the server failed.
#[derive(Clone, Debug, PartialEq)]
pub enum TransportError {
    /// No answer came.
    Unreachable,
    /// The session is another server's.
    ServerChanged,
    /// A pull version the transport does not speak.
    UnsupportedProtocol,
    /// The server asks for the version's bootstrap from cursor zero (409).
    Bootstrap(i64),
    /// The server already has a receipt for the pushed row's identity with other content (409).
    Conflict,
    Status(u16),
    Unreadable(String),
    InvalidReceipt,
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable => write!(formatter, "the server did not answer"),
            Self::ServerChanged => write!(formatter, "the session belongs to another server"),
            Self::UnsupportedProtocol => write!(formatter, "unsupported sync protocol"),
            Self::Bootstrap(version) => write!(formatter, "protocol {version} needs a bootstrap from cursor 0"),
            Self::Conflict => write!(formatter, "the change's identity was already used for other content"),
            Self::Status(status) => write!(formatter, "the server answered {status}"),
            Self::Unreadable(reason) => write!(formatter, "unreadable answer: {reason}"),
            Self::InvalidReceipt => write!(formatter, "the receipt does not fit the queued change"),
        }
    }
}

/// `BrowserAuthSession.belongs(to:)`: the session came from the server at `base_url`.
fn belongs(session: &CoreAuthSession, base_url: &str) -> bool {
    session.server_url.as_deref().is_some_and(|server| openarc_core::web::owner::same_server(server, base_url))
}

/// `POST` of a sync body with the session's token; the answer's body when it succeeded.
fn exchange(
    base_url: &str,
    path: &str,
    body: wire::CoreSyncRequestBody,
    token: &str,
) -> Result<Vec<u8>, TransportError> {
    let url = format!("{}{path}", base_url.trim_end_matches('/'));
    let authorization = format!("Bearer {token}");
    let mut headers = vec![("Content-Type", "application/json"), ("Authorization", authorization.as_str())];
    if body.gzipped {
        headers.push(("Content-Encoding", "gzip"));
    }
    let (status, answer) =
        openarc_native::request("POST", &url, &headers, Some(&body.body.0)).ok_or(TransportError::Unreachable)?;
    if (200..300).contains(&status) {
        return Ok(answer);
    }
    if status == 409 && path == "/v1/sync/pull" {
        if let Some(version) = wire::sync_bootstrap_version(Bytes(answer)) {
            return Err(TransportError::Bootstrap(version));
        }
    } else if status == 409 && path == "/v1/sync/push" && wire::sync_push_conflict(Bytes(answer)) {
        return Err(TransportError::Conflict);
    }
    Err(TransportError::Status(status))
}

/// A page of the account's events from `cursor`, read at `version`.
pub fn pull(
    base_url: &str,
    session: &CoreAuthSession,
    cursor: i64,
    version: i64,
) -> Result<CoreSyncPullResponse, TransportError> {
    if !belongs(session, base_url) {
        return Err(TransportError::ServerChanged);
    }
    if ![2, 4, 5, 6, 7].contains(&version) {
        return Err(TransportError::UnsupportedProtocol);
    }
    let body = wire::sync_pull_body(session.device_id.clone(), cursor, PULL_LIMIT, version);
    let answer = exchange(base_url, "/v1/sync/pull", body, &session.access_token)?;
    wire::sync_decode_pull_response(Bytes(answer)).map_err(|error| TransportError::Unreadable(error.to_string()))
}

/// Sends a queued row and checks the receipt against it; a legacy receipt is left to the service, which checks it.
pub fn push(
    base_url: &str,
    session: &CoreAuthSession,
    mutation: &CoreQueuedMutation,
) -> Result<CoreSyncPushResponse, TransportError> {
    if !belongs(session, base_url) {
        return Err(TransportError::ServerChanged);
    }
    let body = wire::sync_push_body(mutation.clone(), session.device_id.clone())
        .map_err(|error| TransportError::Unreadable(error.to_string()))?;
    let answer = exchange(base_url, "/v1/sync/push", body, &session.access_token)?;
    let response = wire::sync_decode_push_response(mutation.protocol_version(), Bytes(answer))
        .map_err(|error| TransportError::Unreadable(error.to_string()))?;
    if mutation.protocol_version() != 2 {
        validate_receipt(mutation, &response).map_err(|_| TransportError::InvalidReceipt)?;
    }
    Ok(response)
}

/// What an effect of a step comes to when it needs nothing of the interface: the server exchange of a pull or a push,
/// or the store's scan for tabs that may expire. The answer for the core and, when the exchange failed, why. `None`
/// for the effects the interface answers itself (the pause in input, the end). It waits for the server: call it off
/// the main thread.
pub fn answer(
    effect: CoreSyncEffect,
    base_url: &str,
    store: &CoreSessionStore,
) -> Option<(CoreSyncEffectResult, Option<TransportError>)> {
    Some(match effect {
        CoreSyncEffect::Pull { cursor, protocol_version, session } => {
            match pull(base_url, &session, cursor, protocol_version) {
                Ok(response) => (CoreSyncEffectResult::Pulled { response }, None),
                Err(error) => {
                    let bootstrap_version = match error {
                        TransportError::Bootstrap(version) => Some(version),
                        _ => None,
                    };
                    (CoreSyncEffectResult::PullFailed { bootstrap_version }, Some(error))
                }
            }
        }
        CoreSyncEffect::Push { mutation, session } => match push(base_url, &session, &mutation) {
            Ok(response) => (CoreSyncEffectResult::Pushed { response }, None),
            // The core knows whether the row is one it rewrote; any other row fails as a push does.
            Err(TransportError::Conflict) => (CoreSyncEffectResult::PushConflicted, Some(TransportError::Conflict)),
            Err(error) => (CoreSyncEffectResult::PushFailed, Some(error)),
        },
        CoreSyncEffect::ExpiryCandidates {
            owner,
            state,
            now,
            ignoring_mutation_id,
            after,
            excluding,
            validating_entity_ids,
        } => {
            let batch = store.sync_expiry_candidates(
                owner,
                state,
                now,
                ignoring_mutation_id,
                after,
                excluding,
                validating_entity_ids,
            );
            match batch {
                Ok(batch) => (CoreSyncEffectResult::Candidates { batch }, None),
                Err(error) => (CoreSyncEffectResult::CandidatesFailed { error }, None),
            }
        }
        CoreSyncEffect::WaitForInputPause | CoreSyncEffect::Finished => return None,
    })
}

/// What the interface tells sync between its steps, from code without GPUI: `ui::sync` takes them on the main thread.
#[derive(Debug)]
pub enum SyncCommand {
    /// A session to sync with now, or none after a sign-out or a pause.
    SessionChanged { signed_in: bool },
    /// A window saved the session, with its changes queued in the same write.
    LocalSaved,
    /// A window could not save its session (`true`), or saved it again: sync stops meanwhile, since an answer
    /// stored then would replace what the window still has to save (`setLocalPersistenceBlocked`).
    PersistenceBlocked(bool),
    /// The app's Boosts changed here.
    BoostsEdited { previous: Vec<CoreBoost>, current: Vec<CoreBoost> },
    /// Outside macOS: the session to keep in the system's credential store, or none to remove it.
    PersistSession(Option<Vec<u8>>),
}

/// Whether a window's last save of its session failed, and what sync is told as that changes.
#[derive(Default)]
pub struct SaveWatch {
    failed: bool,
    /// A save of this window ended before.
    noted: bool,
}

impl SaveWatch {
    /// A save ended. Sync stops at the first failure; once a save takes again it goes on, and what was saved goes
    /// up. A window's first save that takes lets sync go on too: the window that saved before it may have closed
    /// while its saves failed.
    pub fn note(&mut self, saved: bool) -> Vec<SyncCommand> {
        let first = !std::mem::replace(&mut self.noted, true);
        match (std::mem::replace(&mut self.failed, !saved), saved) {
            (false, true) if first => vec![SyncCommand::PersistenceBlocked(false), SyncCommand::LocalSaved],
            (false, true) => vec![SyncCommand::LocalSaved],
            (true, true) => vec![SyncCommand::PersistenceBlocked(false), SyncCommand::LocalSaved],
            (false, false) => vec![SyncCommand::PersistenceBlocked(true)],
            (true, false) => Vec::new(),
        }
    }

    /// The session in the window is not the stored one: the save is tried again.
    pub fn failed(&self) -> bool {
        self.failed
    }
}

static COMMANDS: OnceLock<async_channel::Sender<SyncCommand>> = OnceLock::new();

/// Hands sync a command; nothing happens while sync does not run.
pub fn send(command: SyncCommand) {
    if let Some(commands) = COMMANDS.get() {
        commands.try_send(command).ok();
    }
}

/// The commands, for the one runtime that takes them; `None` once taken.
pub fn commands() -> Option<async_channel::Receiver<SyncCommand>> {
    let (sender, receiver) = async_channel::unbounded();
    COMMANDS.set(sender).ok()?;
    Some(receiver)
}

/// What a step asked of the interface, in order.
#[derive(Debug)]
pub enum HostEvent {
    /// The session as the account has it now, to show in every window.
    Snapshot(CoreSessionSnapshot),
    /// Spaces took new identities as the device joined its account; the session that has them follows.
    SpacesRenamed(Vec<CoreSyncSpaceRename>),
    ArchiveChanged,
    BoostsChanged,
    MobileTabsChanged,
    Succeeded(CoreSyncPhase),
    Failed(CoreSyncPhase, CoreSyncFailure),
    ScheduleRetry(CoreSyncContext),
    ClearRetry,
}

/// What the interface knows before a step resumes, which the service may ask for while it runs.
#[derive(Clone, Debug, Default)]
pub struct HostInputs {
    /// This device's Boosts, for boost sync's first upload.
    pub boosts: Vec<CoreSyncBoostEntry>,
    /// When temporary tabs may expire, and which tabs are shown; `None` while nothing may expire.
    pub expiry: Option<CoreSyncExpirySchedulingState>,
}

/// The core's `CoreSyncHost`: answers from what the interface handed it, and records the rest as [`HostEvent`]s.
pub struct SyncHost {
    base_url: String,
    /// The session of a host that is not the app's own (a test's second device); the app's is the saved one.
    session: Option<CoreAuthSession>,
    inputs: Mutex<HostInputs>,
    events: Mutex<Vec<HostEvent>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl SyncHost {
    pub fn new(base_url: String) -> Arc<Self> {
        Arc::new(Self { base_url, session: None, inputs: Mutex::default(), events: Mutex::default() })
    }

    /// A host with a session of its own, where one process holds several devices.
    #[cfg(test)]
    pub fn for_session(base_url: String, session: CoreAuthSession) -> Arc<Self> {
        Arc::new(Self { base_url, session: Some(session), inputs: Mutex::default(), events: Mutex::default() })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn set_inputs(&self, inputs: HostInputs) {
        *locked(&self.inputs) = inputs;
    }

    /// The events recorded since the last call.
    pub fn take_events(&self) -> Vec<HostEvent> {
        std::mem::take(&mut *locked(&self.events))
    }

    fn record(&self, event: HostEvent) {
        locked(&self.events).push(event);
    }
}

impl CoreSyncHost for SyncHost {
    fn base_url(&self) -> String {
        self.base_url.clone()
    }

    fn load_session(&self) -> Option<CoreAuthSession> {
        self.session.clone().or_else(|| crate::account::load_session().map(|session| session.core()))
    }

    fn now(&self) -> f64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(f64::NAN, |now| now.as_secs_f64())
    }

    fn apply_snapshot(&self, snapshot: CoreSessionSnapshot) {
        self.record(HostEvent::Snapshot(snapshot));
    }

    fn spaces_did_rename(&self, renames: Vec<CoreSyncSpaceRename>) {
        self.record(HostEvent::SpacesRenamed(renames));
    }

    fn archive_did_change(&self) {
        self.record(HostEvent::ArchiveChanged);
    }

    fn boosts_did_change(&self) {
        self.record(HostEvent::BoostsChanged);
    }

    fn mobile_tabs_did_change(&self) {
        self.record(HostEvent::MobileTabsChanged);
    }

    fn local_boosts(&self) -> Vec<CoreSyncBoostEntry> {
        locked(&self.inputs).boosts.clone()
    }

    /// A desktop keeps no tab list of a phone's own.
    fn local_mobile_tabs(&self) -> Vec<CoreSyncMobileTabEntry> {
        Vec::new()
    }

    fn expiry_scheduling_state(&self) -> Option<CoreSyncExpirySchedulingState> {
        locked(&self.inputs).expiry.clone()
    }

    /// The windows saved what they show before the step resumed.
    fn refresh_expiry_activity(&self) -> bool {
        locked(&self.inputs).expiry.is_some()
    }

    fn operation_did_succeed(&self, phase: CoreSyncPhase) {
        self.record(HostEvent::Succeeded(phase));
    }

    fn report_failure(&self, phase: CoreSyncPhase, failure: CoreSyncFailure) {
        self.record(HostEvent::Failed(phase, failure));
    }

    fn schedule_retry(&self, context: CoreSyncContext) {
        self.record(HostEvent::ScheduleRetry(context));
    }

    fn clear_retry(&self) {
        self.record(HostEvent::ClearRetry);
    }
}

// MARK: - Boosts

/// What boost sync holds for the profile; none before it starts, and when the store cannot be read.
fn boost_state(store: &CoreSessionStore) -> Option<CoreSyncBoostState> {
    store.load_sync_boost_state().unwrap_or_else(|error| {
        log::error!("boost sync read failed: {error}");
        None
    })
}

/// Queues `operations`; whether there is something to send.
fn queue_boosts(store: &CoreSessionStore, operations: Vec<CoreSyncBoostOperation>) -> bool {
    if operations.is_empty() {
        return false;
    }
    store.enqueue_sync_boosts(operations).unwrap_or_else(|error| {
        log::error!("boost sync write failed: {error}");
        false
    })
}

/// Queues the Boost edits made here, `local` being the app's Boosts now; whether there is something to send.
/// Before boost sync starts nothing is queued: its first upload takes every local Boost.
pub fn queue_boost_edits(store: &CoreSessionStore, edits: CoreBoostSyncEdits, local: Vec<CoreBoost>) -> bool {
    let Some(state) = boost_state(store) else { return false };
    queue_boosts(store, boost_sync_operations(edits.changed_ids, edits.removed, local, state))
}

/// Queues the Boosts sync has never seen, made while the profile could not queue them; whether there is something
/// to send.
pub fn queue_unknown_boosts(store: &CoreSessionStore, local: Vec<CoreBoost>) -> bool {
    let Some(state) = boost_state(store) else { return false };
    let unknown = local.iter().filter(|boost| !state.knows(&boost.sync_id)).map(|boost| boost.sync_id.clone());
    queue_boosts(store, boost_sync_operations(unknown.collect(), Vec::new(), local, state))
}

/// The Boosts to show now that sync's changed: each synced Boost in this device's order, then those new here.
/// None when they are the ones shown, and before boost sync starts.
pub fn synced_boosts(store: &CoreSessionStore, local: Vec<CoreBoost>) -> Option<Vec<CoreBoost>> {
    let merged = boost_sync_merged(local.clone(), boost_state(store)?);
    (merged != local).then_some(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(server: Option<&str>) -> CoreAuthSession {
        CoreAuthSession {
            access_token: "token".into(),
            user_id: "user".into(),
            user_email: None,
            device_id: "device".into(),
            server_url: server.map(str::to_owned),
        }
    }

    #[test]
    fn public_server_rename_preserves_only_the_official_session() {
        let current = "https://api.openarcbrowser.app";
        let stored = session(Some("https://api.openarc.su/"));
        assert!(belongs(&stored, current));
        assert!(!belongs(&stored, "https://api.openarcbrowser.app/custom"));
        assert!(!belongs(&stored, "http://api.openarcbrowser.app"));
        assert!(!belongs(&stored, "https://api.openarcbrowser.app:8080"));
    }

    #[test]
    fn a_session_of_another_server_sends_nothing() {
        assert_eq!(
            pull("http://127.0.0.1:1", &session(Some("https://elsewhere.test")), 0, 7).unwrap_err(),
            TransportError::ServerChanged
        );
        assert_eq!(pull("http://127.0.0.1:1", &session(None), 0, 7).unwrap_err(), TransportError::ServerChanged);
        assert_eq!(
            pull("http://127.0.0.1:1", &session(Some("http://127.0.0.1:1/")), 0, 3).unwrap_err(),
            TransportError::UnsupportedProtocol
        );
    }

    #[test]
    fn a_failed_save_stops_sync_once_and_the_next_good_one_lets_it_go_on() {
        let mut watch = SaveWatch::default();
        // The window before this one may have closed while its saves failed.
        assert!(matches!(
            watch.note(true).as_slice(),
            [SyncCommand::PersistenceBlocked(false), SyncCommand::LocalSaved]
        ));
        assert!(matches!(watch.note(true).as_slice(), [SyncCommand::LocalSaved]));
        assert!(matches!(watch.note(false).as_slice(), [SyncCommand::PersistenceBlocked(true)]));
        assert!(watch.failed() && watch.note(false).is_empty());
        assert!(matches!(
            watch.note(true).as_slice(),
            [SyncCommand::PersistenceBlocked(false), SyncCommand::LocalSaved]
        ));
        assert!(!watch.failed());
    }

    #[test]
    fn the_host_hands_over_what_a_step_asked_in_order() {
        let host = SyncHost::new("http://127.0.0.1:1".into());
        host.boosts_did_change();
        host.operation_did_succeed(CoreSyncPhase::Pull);
        host.clear_retry();
        let events = host.take_events();
        assert!(matches!(
            events.as_slice(),
            [HostEvent::BoostsChanged, HostEvent::Succeeded(CoreSyncPhase::Pull), HostEvent::ClearRetry]
        ));
        assert!(host.take_events().is_empty());
        assert!(!host.refresh_expiry_activity());
    }
}

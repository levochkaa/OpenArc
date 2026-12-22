//! The sync service: which account a request belongs to, when it is still current, and the steps of a
//! pull and of a push, with the protocol's version negotiation, bootstraps, receipts and automatic expiry.
//!
//! The platform keeps the transport, the timers and the work queue. A step runs as a `CoreSyncJob`: the
//! platform resumes it with the answer to its last effect (an HTTP exchange, a pause in user input, a
//! background read) until it finishes. Everything else a step needs (the store, the signed-in session,
//! the UI's appliers) it calls directly, on the thread that resumes it.

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use openarc_sync_protocol as protocol;

use super::codec::{CoreSyncOutcomeStatus, CoreSyncPullResponse, CoreSyncPushResponse};
use super::expiry::MAX_SAFE_INTEGER;
use super::model::*;
use super::text::same;
use super::{expiry, folders, uuid};
use crate::store::records::*;
use crate::store::{CoreSessionStore, CoreStoreError};
use crate::web::owner::normalized_base_url;

// MARK: - Records

/// A signed-in session: the bearer token, the account, this device's registration and the server that
/// issued it. Legacy sessions have no server and need a new sign-in.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreAuthSession {
    pub access_token: String,
    pub user_id: String,
    pub user_email: Option<String>,
    pub device_id: String,
    pub server_url: Option<String>,
}

impl CoreAuthSession {
    /// The same signed-in device, whatever its tokens and email (`BrowserAuthSession.isSameSession(as:)`): a
    /// renewed access token keeps the session, and a request made with the old one stays current.
    fn same(&self, other: &Self) -> bool {
        same(&self.user_id, &other.user_id)
            && same(&self.device_id, &other.device_id)
            && match (&self.server_url, &other.server_url) {
                (Some(a), Some(b)) => crate::web::owner::same_server(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// The account and generation a request was made for. A response is applied only while it is current.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncContext {
    pub session: CoreAuthSession,
    pub owner: CoreSyncOwner,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncBindingState {
    NeedsConsent,
    Enabled,
    Paused,
    DifferentAccount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncPhase {
    Push,
    Pull,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreSyncServiceError {
    #[error("the session belongs to another server")]
    ServerChanged,
    #[error("the profile belongs to another account")]
    DifferentAccount,
    #[error("the session is not the saved one")]
    Unavailable,
    #[error("sync needs a new sign-in")]
    SignInRequired,
    #[error("local persistence is blocked")]
    LocalPersistenceBlocked,
    #[error("the server does not offer this sync protocol")]
    UnsupportedSyncProtocol,
    #[error("store: {error}")]
    Store { error: CoreStoreError },
}

impl From<CoreStoreError> for CoreSyncServiceError {
    fn from(error: CoreStoreError) -> Self {
        Self::Store { error }
    }
}

/// Why a step failed, for the platform's error report.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncFailure {
    /// The transport's last error, which the platform holds.
    Transport,
    InvalidMutationReceipt,
    UnsupportedSyncProtocol,
    InvalidPullCursor,
    Store {
        error: CoreStoreError,
    },
}

impl From<CoreStoreError> for CoreSyncFailure {
    fn from(error: CoreStoreError) -> Self {
        Self::Store { error }
    }
}

/// What a step waits for.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreSyncEffect {
    Pull {
        cursor: i64,
        protocol_version: i64,
        session: CoreAuthSession,
    },
    Push {
        mutation: CoreQueuedMutation,
        session: CoreAuthSession,
    },
    /// Storing an answer takes the main thread for a moment: wait until the user pauses.
    WaitForInputPause,
    /// The baseline scan for expiry candidates, run away from the main thread.
    ExpiryCandidates {
        owner: CoreSyncOwner,
        state: CoreSyncExpirySchedulingState,
        now: f64,
        ignoring_mutation_id: Option<String>,
        after: Option<CoreSyncExpiryCandidateCursor>,
        excluding: Vec<CoreSyncExpiryCandidateCursor>,
        validating_entity_ids: Option<Vec<String>>,
    },
    Finished,
}

/// The answer to an effect.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreSyncEffectResult {
    Start,
    Pulled {
        response: CoreSyncPullResponse,
    },
    /// The pull failed; `bootstrap_version` names the version whose bootstrap the server asked for.
    PullFailed {
        bootstrap_version: Option<i64>,
    },
    Pushed {
        response: CoreSyncPushResponse,
    },
    PushFailed,
    /// The server refused the row: its identity already has a receipt for other content (the 409 whose body
    /// `core_sync_push_conflict` knows).
    PushConflicted,
    InputPaused,
    Candidates {
        batch: CoreSyncExpiryCandidateBatch,
    },
    CandidatesFailed {
        error: CoreStoreError,
    },
}

/// What the platform gives the service. Called on the thread that resumes a job or calls the service.
#[uniffi::export(with_foreign)]
pub trait CoreSyncHost: Send + Sync {
    /// The server's address as the transport has it now.
    fn base_url(&self) -> String;
    /// The session saved in the keychain.
    fn load_session(&self) -> Option<CoreAuthSession>;
    /// Seconds since 1970.
    fn now(&self) -> f64;
    fn apply_snapshot(&self, snapshot: CoreSessionSnapshot);
    /// Spaces of this device took new identities as it joined its account. Called before the joined session
    /// is shown: the app moves what it keeps by Space (the shown Space, link rules, shortcuts) to the new ones.
    fn spaces_did_rename(&self, renames: Vec<CoreSyncSpaceRename>);
    fn archive_did_change(&self);
    fn boosts_did_change(&self);
    fn mobile_tabs_did_change(&self);
    /// This device's boosts, for the first upload when boost sync starts.
    fn local_boosts(&self) -> Vec<CoreSyncBoostEntry>;
    /// This device's mobile tabs, for the first upload when mobile tab sync starts.
    fn local_mobile_tabs(&self) -> Vec<CoreSyncMobileTabEntry>;
    /// `None` without an expiry scheduler or when it allows nothing now.
    fn expiry_scheduling_state(&self) -> Option<CoreSyncExpirySchedulingState>;
    /// True includes a successful no-op; false blocks this pass.
    fn refresh_expiry_activity(&self) -> bool;
    fn operation_did_succeed(&self, phase: CoreSyncPhase);
    fn report_failure(&self, phase: CoreSyncPhase, failure: CoreSyncFailure);
    fn schedule_retry(&self, context: CoreSyncContext);
    fn clear_retry(&self);
}

// MARK: - Receipts

/// Whether a push receipt belongs to the row and carries only what it may: the protocol's checks, done
/// at both the transport and the service so an injected transport cannot consume an unrelated row.
pub fn validate_receipt(mutation: &CoreQueuedMutation, response: &CoreSyncPushResponse) -> Result<(), CoreSyncFailure> {
    let invalid = Err(CoreSyncFailure::InvalidMutationReceipt);
    let version = mutation.protocol_version();
    let id = mutation.id();
    let header = response.protocol_version == Some(version)
        && response.mutation_id.as_deref().is_some_and(|mutation_id| same(mutation_id, id))
        && response.cursor >= 0;
    if !header {
        return invalid;
    }
    let operation_count = match mutation {
        CoreQueuedMutation::Legacy { .. } => return Ok(()),
        CoreQueuedMutation::Semantic { operations, .. } => operations.len(),
        CoreQueuedMutation::Folders { operations, .. } => operations.len(),
        CoreQueuedMutation::Expiry { operations, .. } => operations.len(),
        CoreQueuedMutation::Boosts { operations, .. } => operations.len(),
        CoreQueuedMutation::MobileTabs { operations, .. } => operations.len(),
    };
    let indices: BTreeSet<i64> = response.outcomes.iter().map(|outcome| outcome.operation_index).collect();
    if response.outcomes.len() != operation_count || indices != (0..operation_count as i64).collect() {
        return invalid;
    }
    match mutation {
        CoreQueuedMutation::Expiry { id, operations } => validate_expiry_receipt(id, operations, response),
        CoreQueuedMutation::Boosts { operations, .. } => {
            let ids: Vec<&str> = operations.iter().map(CoreSyncBoostOperation::entity_id).collect();
            validate_events(response, BOOST_ENTITY_TYPE, &ids)
        }
        CoreQueuedMutation::MobileTabs { operations, .. } => {
            let ids: Vec<&str> = operations.iter().map(CoreSyncMobileTabOperation::entity_id).collect();
            validate_events(response, MOBILE_TAB_ENTITY_TYPE, &ids)
        }
        _ => Ok(()),
    }
}

/// Whether a folder is open outlives an event that names no state: a server from before folder state wrote
/// such an event, and never took the state back. When a pull keeps only the newer of two events of a folder,
/// the newer one takes the state of the older if it has none.
fn carry_folder_state(older: &CoreSyncEvent, newer: &mut CoreSyncEvent) {
    if let (CoreSyncEventData::Folder { data: older }, CoreSyncEventData::Folder { data: newer }) =
        (&older.data, &mut newer.data)
        && newer.is_expanded.is_none()
    {
        newer.is_expanded = older.is_expanded;
    }
}

fn validate_events(response: &CoreSyncPushResponse, entity_type: &str, ids: &[&str]) -> Result<(), CoreSyncFailure> {
    let valid = response.events.iter().all(|event| {
        event.entity_type == entity_type
            && ids.iter().any(|id| same(id, &event.entity_id))
            && event.server_seq > 0
            && event.server_seq <= response.cursor
    });
    if valid { Ok(()) } else { Err(CoreSyncFailure::InvalidMutationReceipt) }
}

fn validate_expiry_receipt(
    id: &str,
    operations: &[CoreSyncExpiryOperation],
    response: &CoreSyncPushResponse,
) -> Result<(), CoreSyncFailure> {
    let invalid = Err(CoreSyncFailure::InvalidMutationReceipt);
    if response.cursor > MAX_SAFE_INTEGER {
        return invalid;
    }
    let mut canonical: Vec<&CoreSyncEvent> = Vec::new();
    for event in &response.events {
        let requested = operations.iter().any(|operation| same(&operation.entity_id, &event.entity_id));
        let duplicate = canonical.iter().any(|known| same(&known.entity_id, &event.entity_id));
        if event.entity_type != "tab"
            || !requested
            || event.server_seq <= 0
            || event.server_seq > response.cursor
            || duplicate
        {
            return invalid;
        }
        canonical.push(event);
    }
    for outcome in &response.outcomes {
        let operation = &operations[outcome.operation_index as usize];
        let event = canonical.iter().find(|event| same(&event.entity_id, &operation.entity_id));
        match outcome.status {
            CoreSyncOutcomeStatus::Applied | CoreSyncOutcomeStatus::Deleted => {
                let Some(event) = event else { return invalid };
                let CoreSyncEventData::Deleted { id: deleted, auto_archive } = &event.data else { return invalid };
                if outcome.reason.is_some() || event.op != "delete" || !same(deleted, &operation.entity_id) {
                    return invalid;
                }
                if outcome.status == CoreSyncOutcomeStatus::Applied {
                    let Some(recovery) = auto_archive else { return invalid };
                    if recovery.source_server_seq != operation.expected_server_seq {
                        return invalid;
                    }
                    expiry::archive_entry(recovery, event, id)
                        .map_err(|_| CoreSyncFailure::Store { error: CoreStoreError::InvalidEvent })?;
                }
            }
            CoreSyncOutcomeStatus::Rejected => {
                let Some(reason) = &outcome.reason else { return invalid };
                if reason == "response_limit" {
                    if event.is_some() {
                        return invalid;
                    }
                } else if let Some(event) = event {
                    let matches =
                        matches!(&event.data, CoreSyncEventData::Tab { data } if same(&data.id, &operation.entity_id));
                    if event.op != "upsert" || !matches {
                        return invalid;
                    }
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncReceiptCheck {
    Valid,
    InvalidReceipt,
    /// The receipt's recovery copy of an expired tab is unreadable.
    InvalidEvent,
}

/// Whether a push receipt fits its queued row.
#[uniffi::export(name = "core_sync_receipt_check")]
pub fn sync_receipt_check(mutation: CoreQueuedMutation, response: CoreSyncPushResponse) -> CoreSyncReceiptCheck {
    match validate_receipt(&mutation, &response) {
        Ok(()) => CoreSyncReceiptCheck::Valid,
        Err(CoreSyncFailure::Store { .. }) => CoreSyncReceiptCheck::InvalidEvent,
        Err(_) => CoreSyncReceiptCheck::InvalidReceipt,
    }
}

// MARK: - Jobs

struct Channel {
    effect: Option<CoreSyncEffect>,
    result: Option<CoreSyncEffectResult>,
}

/// Waits for the platform's answer to one effect.
struct Await {
    channel: Arc<Mutex<Channel>>,
    effect: Option<CoreSyncEffect>,
}

impl Future for Await {
    type Output = CoreSyncEffectResult;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        let effect = self.effect.take();
        let mut channel = self.channel.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(effect) = effect {
            channel.result = None;
            channel.effect = Some(effect);
            return Poll::Pending;
        }
        match channel.result.take() {
            Some(result) => Poll::Ready(result),
            None => Poll::Pending,
        }
    }
}

type JobFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// One pull or push. Resume it with `Start`, then with the answer to each effect, until `Finished`.
#[derive(uniffi::Object)]
pub struct CoreSyncJob {
    channel: Arc<Mutex<Channel>>,
    future: Mutex<Option<JobFuture>>,
    phase: CoreSyncPhase,
}

#[uniffi::export]
impl CoreSyncJob {
    pub fn phase(&self) -> CoreSyncPhase {
        self.phase
    }

    pub fn resume(&self, result: CoreSyncEffectResult) -> CoreSyncEffect {
        self.channel.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).result = Some(result);
        let mut future = self.future.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(running) = future.as_mut() else { return CoreSyncEffect::Finished };
        let mut context = Context::from_waker(Waker::noop());
        match running.as_mut().poll(&mut context) {
            Poll::Ready(()) => {
                *future = None;
                CoreSyncEffect::Finished
            }
            Poll::Pending => self
                .channel
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .effect
                .take()
                .unwrap_or(CoreSyncEffect::Finished),
        }
    }
}

struct Effects {
    channel: Arc<Mutex<Channel>>,
}

impl Effects {
    fn perform(&self, effect: CoreSyncEffect) -> Await {
        Await { channel: self.channel.clone(), effect: Some(effect) }
    }
}

// MARK: - Service

#[derive(Clone, Copy, Debug)]
struct ResponseLimit {
    failures: u32,
    recorded_at: f64,
    retry_at: f64,
}

impl ResponseLimit {
    fn delay(&self) -> f64 {
        (60.0 * 2_f64.powi(self.failures as i32 - 1)).min(3600.0)
    }
}

#[derive(Default)]
struct State {
    active_session: Option<CoreAuthSession>,
    runtime_active: bool,
    persistence_blocked: bool,
    generation: u64,
    supported_push_versions: BTreeSet<i64>,
    /// Whether the last completed pull's server carries folder state; rows that write it go to no other.
    folder_state: bool,
    pending_push: Option<CoreSyncContext>,
    pending_pull: Option<CoreSyncContext>,
    last_expiry_sweep: Option<f64>,
    last_expiry_activity_refresh: Option<f64>,
    expiry_cursor: Option<CoreSyncExpiryCandidateCursor>,
    response_limits: HashMap<CoreSyncExpiryCandidateCursor, ResponseLimit>,
}

impl State {
    fn reset_expiry(&mut self) {
        self.last_expiry_sweep = None;
        self.last_expiry_activity_refresh = None;
        self.expiry_cursor = None;
        self.response_limits.clear();
    }
}

/// The sync service of one profile: its account state and the steps that keep it in sync.
#[derive(uniffi::Object)]
pub struct CoreSyncService {
    store: Arc<CoreSessionStore>,
    host: Arc<dyn CoreSyncHost>,
    expiry_sweep_interval: f64,
    expiry_activity_refresh_interval: f64,
    state: Mutex<State>,
}

fn known_push_versions() -> BTreeSet<i64> {
    protocol::SUPPORTED_PUSH_VERSIONS.iter().map(|&version| i64::from(version)).collect()
}

impl CoreSyncService {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The transport's server, spelled as owners spell it.
    fn base_url(&self) -> String {
        let base_url = self.host.base_url();
        normalized_base_url(&base_url).unwrap_or(base_url)
    }

    fn owner(&self, session: &CoreAuthSession) -> CoreSyncOwner {
        CoreSyncOwner { base_url: self.base_url(), user_id: session.user_id.clone() }
    }

    /// `BrowserAuthSession.belongs(to:)`: the session's server is the transport's.
    fn belongs(&self, session: &CoreAuthSession) -> bool {
        session.server_url.as_deref().and_then(normalized_base_url).is_some_and(|server| server == self.base_url())
    }

    fn is_saved(&self, session: &CoreAuthSession) -> bool {
        self.host.load_session().is_some_and(|saved| saved.same(session))
    }

    fn binding(&self, session: &CoreAuthSession) -> Result<CoreSyncBindingState, CoreSyncServiceError> {
        if !self.belongs(session) {
            return Err(CoreSyncServiceError::ServerChanged);
        }
        let owner = self.owner(session);
        let Some(stored) = self.store.sync_owner()? else { return Ok(CoreSyncBindingState::NeedsConsent) };
        if stored.base_url != owner.base_url || !same(&stored.user_id, &owner.user_id) {
            return Ok(CoreSyncBindingState::DifferentAccount);
        }
        Ok(if self.store.is_sync_paused(owner)? { CoreSyncBindingState::Paused } else { CoreSyncBindingState::Enabled })
    }

    /// The desktop can show its signed-in account's tabs even while the polling timer is inactive.
    pub fn visible_mobile_tabs(&self) -> Result<Vec<CoreSyncMobileTabEntry>, CoreStoreError> {
        let (session, generation) = {
            let state = self.state();
            let Some(session) = state.active_session.clone() else { return Ok(Vec::new()) };
            (session, state.generation)
        };
        if !self.belongs(&session) || !self.is_saved(&session) {
            return Ok(Vec::new());
        }
        let tabs = self.store.mobile_tab_state(Some(&self.owner(&session)))?;
        if self.state().generation != generation {
            return Ok(Vec::new());
        }
        Ok(tabs.map(super::mobile_tabs::devices::feed).unwrap_or_default())
    }

    fn context(&self) -> Option<CoreSyncContext> {
        let (session, generation) = {
            let state = self.state();
            if !state.runtime_active || state.persistence_blocked {
                return None;
            }
            (state.active_session.clone()?, state.generation)
        };
        if !self.is_saved(&session) {
            return None;
        }
        match (self.store.requires_sync_sign_in(), self.binding(&session)) {
            (Ok(false), Ok(CoreSyncBindingState::Enabled)) => {
                let owner = self.owner(&session);
                Some(CoreSyncContext { session, owner, generation })
            }
            _ => None,
        }
    }

    fn current(&self, context: &CoreSyncContext) -> bool {
        self.context().is_some_and(|current| {
            current.generation == context.generation
                && current.session.same(&context.session)
                && current.owner == context.owner
        })
    }

    fn invalidate(&self) {
        let mut state = self.state();
        state.generation = state.generation.wrapping_add(1);
        state.pending_push = None;
        state.pending_pull = None;
        state.supported_push_versions.clear();
        state.folder_state = false;
        state.reset_expiry();
    }

    fn fail(&self, context: &CoreSyncContext, phase: CoreSyncPhase, failure: CoreSyncFailure) {
        if !self.current(context) {
            return;
        }
        // The failed row and its payload stay on disk; a wake queued during I/O must not loop at once.
        self.state().pending_push = None;
        self.host.report_failure(phase, failure);
        self.host.schedule_retry(context.clone());
    }

    fn revisions(&self, owner: &CoreSyncOwner) -> Result<(i64, i64, i64), CoreStoreError> {
        Ok((
            self.store.sync_archive_revision(owner.clone())?,
            self.store.sync_boost_revision(owner.clone())?,
            self.store.sync_mobile_tab_revision(owner.clone())?,
        ))
    }

    /// Shows a stored answer and tells the appliers what changed. False when the request went stale.
    fn present(
        &self,
        context: &CoreSyncContext,
        previous: Option<CoreSessionSnapshot>,
        projected: CoreSessionSnapshot,
        before: (i64, i64, i64),
    ) -> Result<bool, CoreStoreError> {
        let owner = &context.owner;
        let unchanged = previous
            .as_ref()
            .is_some_and(|previous| crate::store::session_rows::is_unchanged_by_projection(previous, &projected));
        if !unchanged {
            self.host.apply_snapshot(projected);
        }
        if !self.current(context) {
            return Ok(false);
        }
        if before.0 != self.store.sync_archive_revision(owner.clone())? {
            self.host.archive_did_change();
        }
        if !self.current(context) {
            return Ok(false);
        }
        if before.1 != self.store.sync_boost_revision(owner.clone())? {
            self.host.boosts_did_change();
        }
        if !self.current(context) {
            return Ok(false);
        }
        if before.2 != self.store.sync_mobile_tab_revision(owner.clone())? {
            self.host.mobile_tabs_did_change();
        }
        Ok(self.current(context))
    }

    fn record_response_limits(&self, response: &CoreSyncPushResponse, operations: &[CoreSyncExpiryOperation]) {
        let now = self.host.now();
        if !now.is_finite() {
            return;
        }
        let mut state = self.state();
        for outcome in &response.outcomes {
            let operation = &operations[outcome.operation_index as usize];
            let key = CoreSyncExpiryCandidateCursor {
                server_seq: operation.expected_server_seq,
                entity_id: operation.entity_id.clone(),
            };
            if outcome.reason.as_deref() != Some("response_limit") {
                state.response_limits.remove(&key);
                continue;
            }
            let failures = (state.response_limits.get(&key).map_or(0, |limit| limit.failures) + 1).min(7);
            let mut limit = ResponseLimit { failures, recorded_at: now, retry_at: now };
            limit.retry_at = now + limit.delay();
            state.response_limits.insert(key, limit);
        }
        // A runtime optimization, not durable suppression: account or generation changes clear it.
        if state.response_limits.len() > 1000 {
            let mut oldest: Vec<(CoreSyncExpiryCandidateCursor, ResponseLimit)> =
                state.response_limits.iter().map(|(key, limit)| (key.clone(), *limit)).collect();
            oldest.sort_by(|left, right| {
                left.1
                    .recorded_at
                    .total_cmp(&right.1.recorded_at)
                    .then(left.0.server_seq.cmp(&right.0.server_seq))
                    .then_with(|| super::text::order(&left.0.entity_id, &right.0.entity_id))
            });
            let excess = oldest.len() - 1000;
            for (key, _) in oldest.into_iter().take(excess) {
                state.response_limits.remove(&key);
            }
        }
    }

    fn excluded_candidates(&self, now: f64) -> Vec<CoreSyncExpiryCandidateCursor> {
        let mut state = self.state();
        let mut excluded = Vec::new();
        for (key, limit) in state.response_limits.iter_mut() {
            if now < limit.recorded_at {
                // A clock rollback must not cause a retry storm or postpone a candidate to a distant past.
                limit.recorded_at = now;
                limit.retry_at = now + limit.delay();
            }
            if now < limit.retry_at {
                excluded.push(key.clone());
            }
        }
        excluded
    }

    async fn push(self: Arc<Self>, context: CoreSyncContext, effects: Effects) {
        if !self.current(&context) || self.state().supported_push_versions.is_empty() {
            return;
        }
        match self.clone().push_rows(&context, &effects).await {
            Ok(()) => {}
            Err(failure) => self.fail(&context, CoreSyncPhase::Push, failure),
        }
    }

    async fn push_rows(self: Arc<Self>, context: &CoreSyncContext, effects: &Effects) -> Result<(), CoreSyncFailure> {
        let owner = &context.owner;
        let mut acknowledged = false;
        loop {
            if !self.current(context) {
                return Ok(());
            }
            let Some(mutation) = self.store.pending_sync_queue(owner.clone(), 1)?.into_iter().next() else { break };
            if self.store.sync_row_awaits_pull(owner.clone(), mutation.id().to_owned())? {
                // The server applied this row already; the pull that brings what it did also drops it.
                self.state().pending_pull = Some(context.clone());
                return Ok(());
            }
            if !self.state().supported_push_versions.contains(&mutation.protocol_version()) {
                // Never rewrite or bypass an immutable row after a server downgrade.
                return Err(CoreSyncFailure::UnsupportedSyncProtocol);
            }
            if let CoreQueuedMutation::Folders { id, operations } = &mutation
                && folders::carries_state(operations)
                && !self.state().folder_state
            {
                // A server that does not carry folder state refuses the field, and a row left at the head
                // would hold up every row behind it. It goes without the state; the state goes up later.
                self.store.withhold_sync_folder_state(owner.clone(), id.clone())?;
                continue;
            }
            if let CoreQueuedMutation::Expiry { id, operations } = &mutation {
                if self.store.automatic_expiry_needs_validation(id.clone(), owner.clone())? {
                    let mut baseline = None;
                    if let Some(state) =
                        self.host.expiry_scheduling_state().filter(|state| state.inactive_for_seconds.is_some())
                    {
                        let result = effects
                            .perform(CoreSyncEffect::ExpiryCandidates {
                                owner: owner.clone(),
                                state: state.clone(),
                                now: self.host.now(),
                                ignoring_mutation_id: Some(id.clone()),
                                after: None,
                                excluding: Vec::new(),
                                validating_entity_ids: Some(
                                    operations.iter().map(|operation| operation.entity_id.clone()).collect(),
                                ),
                            })
                            .await;
                        let candidates = match result {
                            CoreSyncEffectResult::Candidates { batch } => batch,
                            CoreSyncEffectResult::CandidatesFailed { error } => return Err(error.into()),
                            _ => return Ok(()),
                        };
                        if !self.current(context) {
                            return Ok(());
                        }
                        if let Some(current) = self.host.expiry_scheduling_state()
                            && current.inactive_for_seconds == state.inactive_for_seconds
                            && operations.iter().all(|operation| {
                                candidates.operations.contains(operation)
                                    && !current.protected_tab_ids.iter().any(|id| same(id, &operation.entity_id))
                            })
                        {
                            baseline = Some(candidates.baseline);
                        }
                    }
                    if !self.current(context) {
                        return Ok(());
                    }
                    if !self.store.prepare_automatic_expiry(id.clone(), baseline, owner.clone())? {
                        // No network attempt happened; later ordinary rows may now drain.
                        continue;
                    }
                }
                if self.store.sync_pull_protocol_version(owner.clone())? < 5 {
                    return Err(CoreSyncFailure::UnsupportedSyncProtocol);
                }
            }
            let response = match effects
                .perform(CoreSyncEffect::Push { mutation: mutation.clone(), session: context.session.clone() })
                .await
            {
                CoreSyncEffectResult::Pushed { response } => response,
                CoreSyncEffectResult::PushFailed => return Err(CoreSyncFailure::Transport),
                CoreSyncEffectResult::PushConflicted => {
                    if !self.current(context) {
                        return Ok(());
                    }
                    // A row rewritten without folder state that the server had applied as it was: it must
                    // not run again. Any other row with a used identity fails as before.
                    if self.store.note_sync_row_conflict(owner.clone(), mutation.id().to_owned())? {
                        self.state().pending_pull = Some(context.clone());
                        return Ok(());
                    }
                    return Err(CoreSyncFailure::Transport);
                }
                _ => return Ok(()),
            };
            if !self.current(context) {
                return Ok(());
            }
            validate_receipt(&mutation, &response)?;
            if !self.current(context) {
                return Ok(());
            }
            effects.perform(CoreSyncEffect::WaitForInputPause).await;
            if !self.current(context) {
                return Ok(());
            }
            let previous = self.store.load_snapshot_for_sync(owner.clone())?;
            let before = self.revisions(owner)?;
            let projected = self.store.acknowledge_sync_mutation(
                mutation.id().to_owned(),
                mutation.protocol_version(),
                response.events.clone(),
                owner.clone(),
            )?;
            if let CoreQueuedMutation::Expiry { operations, .. } = &mutation {
                self.record_response_limits(&response, operations);
            }
            // The acknowledged change is usually this device's own, already shown.
            if !self.present(context, previous, projected, before)? {
                return Ok(());
            }
            acknowledged = true;
            let mut state = self.state();
            if state.pending_pull.is_some() {
                state.pending_push = Some(context.clone());
                break;
            }
        }
        if !self.current(context) {
            return Ok(());
        }
        self.host.clear_retry();
        if acknowledged {
            self.host.operation_did_succeed(CoreSyncPhase::Push);
            if !self.current(context) {
                return Ok(());
            }
            self.state().pending_pull = Some(context.clone());
        }
        Ok(())
    }

    async fn pull(self: Arc<Self>, context: CoreSyncContext, effects: Effects) {
        if !self.current(&context) {
            return;
        }
        self.state().supported_push_versions.clear();
        match self.clone().pull_pages(&context, &effects).await {
            Ok(()) => {}
            Err(failure) => self.fail(&context, CoreSyncPhase::Pull, failure),
        }
    }

    async fn pull_pages(self: Arc<Self>, context: &CoreSyncContext, effects: &Effects) -> Result<(), CoreSyncFailure> {
        let owner = &context.owner;
        let known = known_push_versions();
        let mut version = self.store.sync_pull_protocol_version(owner.clone())?;
        let mut bootstrap = false;
        let mut cursor = self.store.sync_cursor(owner.clone())?;
        let start = cursor;
        let mut latest: HashMap<(String, String), CoreSyncEvent> = HashMap::new();
        let mut advertised: Option<BTreeSet<i64>> = None;
        // Whether every page of the read that commits said its server carries folder state.
        let mut folder_state: Option<bool> = None;
        loop {
            let result = effects
                .perform(CoreSyncEffect::Pull { cursor, protocol_version: version, session: context.session.clone() })
                .await;
            let response = match result {
                CoreSyncEffectResult::Pulled { response } => response,
                CoreSyncEffectResult::PullFailed { bootstrap_version: Some(requested) }
                    if !bootstrap && requested == version && (4..=7).contains(&version) =>
                {
                    // A freshly registered device has no read fence yet, even when this profile
                    // already has an adopted baseline.
                    if !self.current(context) {
                        return Ok(());
                    }
                    cursor = 0;
                    bootstrap = true;
                    latest.clear();
                    advertised = None;
                    folder_state = None;
                    continue;
                }
                CoreSyncEffectResult::PullFailed { .. } => return Err(CoreSyncFailure::Transport),
                _ => return Ok(()),
            };
            if !self.current(context) {
                return Ok(());
            }
            if response.protocol_version != Some(version) {
                return Err(CoreSyncFailure::UnsupportedSyncProtocol);
            }
            let page: BTreeSet<i64> = response
                .supported_push_versions
                .clone()
                .unwrap_or_else(|| vec![2])
                .into_iter()
                .filter(|version| known.contains(version))
                .collect();
            let carries_spaces = page.contains(&4) && page.contains(&5);
            if version == 7 && !page.contains(&7) && carries_spaces {
                // The server stopped carrying mobile tabs: the rest keeps syncing at v6 from the same
                // cursor, and mobile tabs start again from zero once the server offers v7 again.
                self.store.suspend_mobile_tab_sync(owner.clone())?;
                if !self.current(context) {
                    return Ok(());
                }
                // The next page may fail. Its revision check starts after this write.
                self.host.mobile_tabs_did_change();
                if !self.current(context) {
                    return Ok(());
                }
                version = 6;
                cursor = if bootstrap { 0 } else { start };
                latest.clear();
                advertised = None;
                folder_state = None;
                continue;
            }
            if version == 6 && !page.contains(&6) && carries_spaces {
                // The server stopped carrying boosts; queued boost rows stay in order.
                self.store.suspend_boost_sync(owner.clone())?;
                if !self.current(context) {
                    return Ok(());
                }
                version = 5;
                cursor = if bootstrap { 0 } else { start };
                latest.clear();
                advertised = None;
                folder_state = None;
                continue;
            }
            if !((version == 2 || page.contains(&4))
                && (version < 5 || page.contains(&5))
                && (version < 6 || page.contains(&6))
                && (version != 7 || page.contains(&7)))
            {
                return Err(CoreSyncFailure::UnsupportedSyncProtocol);
            }
            advertised = Some(match advertised {
                Some(advertised) => advertised.intersection(&page).copied().collect(),
                None => page,
            });
            let carries_state = response
                .capabilities
                .as_ref()
                .is_some_and(|capabilities| capabilities.iter().any(|name| name == protocol::FOLDER_STATE_CAPABILITY));
            folder_state = Some(folder_state.unwrap_or(true) && carries_state);
            if response.cursor < cursor || (!response.events.is_empty() && response.cursor <= cursor) {
                return Err(CoreSyncFailure::InvalidPullCursor);
            }
            let full_page = response.events.len() >= protocol::DEFAULT_PULL_LIMIT;
            // Only the newest state of each identity is needed: memory follows entities, not the log.
            for mut event in response.events {
                let key = (event.entity_type.clone(), event.entity_id.clone());
                match latest.get_mut(&key) {
                    Some(known) if event.server_seq > known.server_seq => {
                        carry_folder_state(known, &mut event);
                        *known = event;
                    }
                    Some(known) => carry_folder_state(&event, known),
                    None => {
                        latest.insert(key, event);
                    }
                }
            }
            cursor = response.cursor;
            if !full_page {
                let offers = |candidate: i64| advertised.as_ref().is_some_and(|versions| versions.contains(&candidate));
                // Drain every legacy row before adoption. A local edit that arrives while the v4 pull runs
                // makes the store refuse the upgrade, and the next cycle drains that row first.
                let mut target = version;
                if version == 2 && offers(4) && self.store.pending_sync_queue(owner.clone(), 1)?.is_empty() {
                    target = 4;
                }
                // An upgrade replays the history from zero and only its read commits, so the newest
                // version the server offers without a gap is read at once, not each one on the way to it.
                while (4..=6).contains(&target) && offers(target + 1) {
                    target += 1;
                }
                if target != version {
                    version = target;
                    bootstrap = true;
                    cursor = 0;
                    latest.clear();
                    advertised = None;
                    folder_state = None;
                    continue;
                }
                break;
            }
        }
        let versions = advertised.unwrap_or_default();
        let folder_state = folder_state.unwrap_or(false);
        // Most polls bring nothing. Then there is nothing to store, to show or to wait for a pause in input with.
        let settled = !bootstrap
            && latest.is_empty()
            && self.store.empty_pull_is_settled(owner.clone(), cursor, versions.contains(&3), folder_state)?;
        if !settled {
            effects.perform(CoreSyncEffect::WaitForInputPause).await;
            if !self.current(context) {
                return Ok(());
            }
            let previous = self.store.load_snapshot_for_sync(owner.clone())?;
            let mut events: Vec<CoreSyncEvent> = latest.into_values().collect();
            events.sort_by_key(|event| event.server_seq);
            let before = self.revisions(owner)?;
            self.store.set_sync_folder_state_offered(owner.clone(), folder_state)?;
            // The first account state a profile stores joins the device's own session to the account. The copy kept
            // before it is a second line behind the join's own rule: a profile that cannot keep one (a full disk)
            // joins without it rather than never syncing again.
            let _ = self.store.keep_sync_join_restore_point(owner.clone(), self.host.now());
            let projected = if bootstrap {
                let boosts = if version >= 6 { self.host.local_boosts() } else { Vec::new() };
                let tabs = if version >= 7 { self.host.local_mobile_tabs() } else { Vec::new() };
                self.store.complete_sync_bootstrap(events, cursor, owner.clone(), version, boosts, tabs)?
            } else {
                self.store.apply_remote_sync_events(events, cursor, owner.clone(), versions.contains(&3))?
            };
            let renames = self.store.take_sync_space_renames();
            if !renames.is_empty() {
                self.host.spaces_did_rename(renames);
            }
            if !self.present(context, previous, projected, before)? {
                return Ok(());
            }
        }
        {
            let mut state = self.state();
            if state.generation != context.generation {
                return Ok(());
            }
            state.supported_push_versions = versions;
            state.folder_state = folder_state;
        }
        if self.store.pending_sync_queue(owner.clone(), 1)?.is_empty() {
            self.host.clear_retry();
        } else {
            self.state().pending_push = Some(context.clone());
        }
        self.host.operation_did_succeed(CoreSyncPhase::Pull);
        if !self.current(context) {
            return Ok(());
        }
        self.schedule_automatic_expiry(context, effects).await
    }

    async fn schedule_automatic_expiry(
        &self,
        context: &CoreSyncContext,
        effects: &Effects,
    ) -> Result<(), CoreSyncFailure> {
        let owner = &context.owner;
        let supported = {
            let state = self.state();
            state.supported_push_versions.contains(&4) && state.supported_push_versions.contains(&5)
        };
        if !self.current(context)
            || !supported
            || self.store.sync_pull_protocol_version(owner.clone())? < 5
            || self.host.expiry_scheduling_state().is_none()
        {
            return Ok(());
        }
        let now = self.host.now();
        if !now.is_finite() {
            return Ok(());
        }
        // Refresh active pages even when this device's automatic archival is off: another device may use
        // a shorter timing. Persist before capturing expiry.
        let refresh = self
            .state()
            .last_expiry_activity_refresh
            .is_none_or(|last| now - last >= self.expiry_activity_refresh_interval || now < last);
        if refresh {
            if !self.host.refresh_expiry_activity() || !self.current(context) {
                return Ok(());
            }
            self.state().last_expiry_activity_refresh = Some(now);
        }
        if !self.store.pending_sync_queue(owner.clone(), 1)?.is_empty() {
            self.state().pending_push = Some(context.clone());
            return Ok(());
        }
        let Some(state) = self.host.expiry_scheduling_state().filter(|state| state.inactive_for_seconds.is_some())
        else {
            return Ok(());
        };
        let due =
            self.state().last_expiry_sweep.is_none_or(|last| now - last >= self.expiry_sweep_interval || now < last);
        if !due {
            return Ok(());
        }
        self.state().last_expiry_sweep = Some(now);
        let excluded = self.excluded_candidates(now);
        let after = self.state().expiry_cursor.clone();
        let result = effects
            .perform(CoreSyncEffect::ExpiryCandidates {
                owner: owner.clone(),
                state: state.clone(),
                now,
                ignoring_mutation_id: None,
                after,
                excluding: excluded,
                validating_entity_ids: None,
            })
            .await;
        let batch = match result {
            CoreSyncEffectResult::Candidates { batch } => batch,
            CoreSyncEffectResult::CandidatesFailed { error } => return Err(error.into()),
            _ => return Ok(()),
        };
        if !self.current(context) {
            return Ok(());
        }
        let Some(current) = self
            .host
            .expiry_scheduling_state()
            .filter(|current| current.inactive_for_seconds == state.inactive_for_seconds)
        else {
            return Ok(());
        };
        let operations: Vec<CoreSyncExpiryOperation> = batch
            .operations
            .into_iter()
            .filter(|operation| !current.protected_tab_ids.iter().any(|id| same(id, &operation.entity_id)))
            .collect();
        let Some(last) = operations.last().cloned() else { return Ok(()) };
        match self.store.enqueue_sync_expiry(uuid::random(), operations, owner.clone(), Some(batch.baseline)) {
            Ok(()) => {
                let mut state = self.state();
                state.expiry_cursor = Some(CoreSyncExpiryCandidateCursor {
                    server_seq: last.expected_server_seq,
                    entity_id: last.entity_id,
                });
                state.pending_push = Some(context.clone());
                Ok(())
            }
            // Local edits arrived during the background scan; their send or the next poll establishes a
            // new baseline first.
            Err(CoreStoreError::CandidatesChanged) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[uniffi::export]
impl CoreSyncService {
    #[uniffi::constructor]
    pub fn new(
        store: Arc<CoreSessionStore>,
        host: Arc<dyn CoreSyncHost>,
        runtime_active: bool,
        expiry_sweep_interval: f64,
        expiry_activity_refresh_interval: f64,
    ) -> Arc<Self> {
        Arc::new(Self {
            store,
            host,
            expiry_sweep_interval: expiry_sweep_interval.max(0.0),
            expiry_activity_refresh_interval: expiry_activity_refresh_interval.max(0.0),
            state: Mutex::new(State { runtime_active, ..State::default() }),
        })
    }

    pub fn requires_sign_in(&self) -> Result<bool, CoreStoreError> {
        self.store.requires_sync_sign_in()
    }

    pub fn binding_state(&self, session: CoreAuthSession) -> Result<CoreSyncBindingState, CoreSyncServiceError> {
        self.binding(&session)
    }

    /// Binds the profile to the session's account and resumes sync. First adoption seeds the stored
    /// session into the outbox, so a failed local write must recover before the session gets an owner.
    pub fn enable_sync(&self, session: CoreAuthSession) -> Result<(), CoreSyncServiceError> {
        if self.store.requires_sync_sign_in()? {
            return Err(CoreSyncServiceError::SignInRequired);
        }
        if !self.is_saved(&session) {
            return Err(CoreSyncServiceError::Unavailable);
        }
        let state = self.binding(&session)?;
        if state == CoreSyncBindingState::DifferentAccount {
            return Err(CoreSyncServiceError::DifferentAccount);
        }
        if state == CoreSyncBindingState::NeedsConsent && self.state().persistence_blocked {
            return Err(CoreSyncServiceError::LocalPersistenceBlocked);
        }
        let owner = self.owner(&session);
        self.store.bind_sync_owner(owner.clone())?;
        self.store.resume_sync(owner)?;
        Ok(())
    }

    pub fn resume_sync(&self, session: CoreAuthSession) -> Result<(), CoreSyncServiceError> {
        if self.store.requires_sync_sign_in()? {
            return Err(CoreSyncServiceError::SignInRequired);
        }
        if !self.belongs(&session) || !self.is_saved(&session) {
            return Err(CoreSyncServiceError::ServerChanged);
        }
        Ok(self.store.resume_sync(self.owner(&session))?)
    }

    pub fn complete_authentication(&self, session: CoreAuthSession) -> Result<(), CoreSyncServiceError> {
        if !self.belongs(&session) || !self.is_saved(&session) {
            return Err(CoreSyncServiceError::ServerChanged);
        }
        if self.binding(&session)? == CoreSyncBindingState::DifferentAccount {
            return Err(CoreSyncServiceError::DifferentAccount);
        }
        Ok(self.store.complete_sync_authentication(self.owner(&session))?)
    }

    /// A new session, or none after sign-out. Pending work of the old one is dropped.
    pub fn account_session_did_change(&self, session: Option<CoreAuthSession>) {
        self.state().active_session = session;
        self.invalidate();
    }

    /// Returns whether the state changed; pending work is dropped then.
    pub fn set_runtime_active(&self, active: bool) -> bool {
        {
            let mut state = self.state();
            if state.runtime_active == active {
                return false;
            }
            state.runtime_active = active;
        }
        self.invalidate();
        true
    }

    /// Returns whether the state changed. A response from before a failed write stays stale even if the
    /// write recovers before it arrives.
    pub fn set_local_persistence_blocked(&self, blocked: bool) -> bool {
        {
            let mut state = self.state();
            if state.persistence_blocked == blocked {
                return false;
            }
            state.persistence_blocked = blocked;
        }
        self.invalidate();
        true
    }

    pub fn current_context(&self) -> Option<CoreSyncContext> {
        self.context()
    }

    pub fn is_current(&self, context: CoreSyncContext) -> bool {
        self.current(&context)
    }

    pub fn generation(&self) -> u64 {
        self.state().generation
    }

    /// Capabilities come from the current session's last completed pull.
    pub fn has_supported_push_versions(&self) -> bool {
        !self.state().supported_push_versions.is_empty()
    }

    pub fn request_pull(&self, context: CoreSyncContext) {
        self.state().pending_pull = Some(context);
    }

    pub fn request_push(&self, context: CoreSyncContext) {
        self.state().pending_push = Some(context);
    }

    pub fn has_pending_work(&self) -> bool {
        let state = self.state();
        state.pending_pull.is_some() || state.pending_push.is_some()
    }

    /// The next step for a worker of `generation`: a pull first, then a push. `None` when there is none or
    /// the worker is stale.
    pub fn next_job(self: Arc<Self>, generation: u64) -> Option<Arc<CoreSyncJob>> {
        let (phase, context) = {
            let mut state = self.state();
            if state.generation != generation {
                return None;
            }
            if let Some(context) = state.pending_pull.take() {
                (CoreSyncPhase::Pull, context)
            } else {
                (CoreSyncPhase::Push, state.pending_push.take()?)
            }
        };
        let channel = Arc::new(Mutex::new(Channel { effect: None, result: None }));
        let effects = Effects { channel: channel.clone() };
        let future: JobFuture = match phase {
            CoreSyncPhase::Pull => Box::pin(self.pull(context, effects)),
            CoreSyncPhase::Push => Box::pin(self.push(context, effects)),
        };
        Some(Arc::new(CoreSyncJob { channel, future: Mutex::new(Some(future)), phase }))
    }

    /// Queues an expiry request for the current session. Capabilities come from the session's completed
    /// pull. Returns the row's identity, or `None` for no operations.
    pub fn enqueue_expiry(
        &self,
        operations: Vec<CoreSyncExpiryOperation>,
    ) -> Result<Option<String>, CoreSyncServiceError> {
        if operations.is_empty() {
            return Ok(None);
        }
        let supported = {
            let state = self.state();
            state.supported_push_versions.contains(&4) && state.supported_push_versions.contains(&5)
        };
        let context = self.context().filter(|_| supported).ok_or(CoreSyncServiceError::UnsupportedSyncProtocol)?;
        if self.store.sync_pull_protocol_version(context.owner.clone())? < 5 {
            return Err(CoreSyncServiceError::UnsupportedSyncProtocol);
        }
        let id = uuid::random();
        self.store.enqueue_sync_expiry(id.clone(), operations, context.owner.clone(), None)?;
        self.state().pending_push = Some(context);
        Ok(Some(id))
    }

    /// A scheduler appeared or went: expiry timing starts over.
    pub fn reset_expiry_schedule(&self) {
        self.state().reset_expiry();
    }

    /// An explicit settings or lifecycle wake. Polling does not reset the cadence, so a terminal rejection
    /// cannot loop.
    pub fn request_expiry_sweep(&self) {
        self.state().last_expiry_sweep = None;
    }
}

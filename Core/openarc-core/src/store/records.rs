//! The store's records the apps pass in and get back.

use crate::bytes::Bytes;
use crate::sync::model::*;

/// The account a profile's synced data belongs to: the server address as `BrowserSyncOwner` spells it,
/// and the user.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSyncOwner {
    pub base_url: String,
    pub user_id: String,
}

/// A Space whose identity changed when this device joined its account: the app moves what it keeps by Space
/// (the shown Space, link rules, shortcuts) from `from` to `to`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSyncSpaceRename {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreSessionWriteOrigin {
    /// An edit on this device; a move names the roots acted on, in their final order.
    Local { sync_move: Option<Vec<CoreSyncEntityRef>> },
    /// The sync projection, which never becomes a local mutation.
    RemoteProjection,
}

#[allow(clippy::large_enum_variant, reason = "UniFFI enums carry their records inline")]
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreTabArchiveAction {
    Insert { entry: CoreTabArchiveEntry },
    Restore { archive_id: String, tab_id: String },
}

/// One ordered persistence action.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSessionWrite {
    pub snapshot: CoreSessionSnapshot,
    pub origin: CoreSessionWriteOrigin,
    pub archive_action: Option<CoreTabArchiveAction>,
    /// Normalizes an unfinished engine projection before the archive checks its preimage.
    pub archive_projection_snapshot: Option<CoreSessionSnapshot>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTabArchiveCursor {
    pub archived_at: f64,
    pub id: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabArchivePage {
    pub entries: Vec<CoreTabArchiveEntry>,
    pub next_cursor: Option<CoreTabArchiveCursor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CoreSyncExpiryCandidateCursor {
    pub server_seq: i64,
    pub entity_id: String,
}

/// What automatic expiry may do now: the inactivity interval, if any, and the tabs it must leave be.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncExpirySchedulingState {
    pub inactive_for_seconds: Option<i64>,
    pub protected_tab_ids: Vec<String>,
}

/// Expiry candidates and the baseline bytes they were read from.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncExpiryCandidateBatch {
    pub baseline: Bytes,
    pub operations: Vec<CoreSyncExpiryOperation>,
}

/// A note; dates are seconds since 1970.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreNote {
    pub id: String,
    pub title: String,
    pub markdown: String,
    pub created_at: f64,
    pub updated_at: f64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreAutomaticArchivalSettings {
    pub enabled: bool,
    /// The stored lifetime's raw value; `None` when none is stored.
    pub lifetime: Option<String>,
}

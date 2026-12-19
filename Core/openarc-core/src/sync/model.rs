//! The session and the sync protocol's records, as the projections read and write them. The apps keep
//! their own types for storage and the wire and convert at the boundary. Equality is Swift's: strings by
//! canonical equivalence (`text::same`), numbers by value.

use std::collections::HashMap;

use super::text::{same, same_option};

/// The Space every tab without a Space belongs to.
pub const DEFAULT_SPACE_ID: &str = "default-space";
/// The icon of that Space.
pub const DEFAULT_SPACE_ICON: &str = "square.grid.2x2";

#[uniffi::export(name = "core_default_space_id")]
pub fn default_space_id() -> String {
    DEFAULT_SPACE_ID.to_owned()
}

#[uniffi::export(name = "core_default_space_icon")]
pub fn default_space_icon() -> String {
    DEFAULT_SPACE_ICON.to_owned()
}

// MARK: - The session

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreTabPlacement {
    Temporary,
    SpacePinned,
    App,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSpaceSnapshot {
    pub id: String,
    pub title: String,
    pub system_image_name: String,
    pub is_pinned_section_collapsed: bool,
    pub selected_tab_index: Option<i64>,
    /// Local, like the tab's page title: never synced.
    pub color_name: Option<String>,
    pub profile_directory: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreFolderSnapshot {
    pub id: String,
    pub space_id: String,
    pub parent_folder_id: Option<String>,
    pub title: String,
    pub system_image_name: Option<String>,
    pub is_expanded: bool,
    pub pinned_sibling_rank: Option<f64>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabSnapshot {
    pub id: Option<String>,
    pub url_string: String,
    pub pinned_url_string: Option<String>,
    pub user_title_override: Option<String>,
    pub placement: CoreTabPlacement,
    pub space_id: Option<String>,
    pub pinned_folder_id: Option<String>,
    pub pinned_sibling_rank: Option<f64>,
    pub last_activity_timestamp: Option<f64>,
    /// Local display data: never synced.
    pub page_title: Option<String>,
    pub system_image_name: Option<String>,
}

/// A window's Spaces, pinned folders, tabs and Split View groups. `split_groups` is `None` when the writer
/// does not own split state, so the store keeps its groups; sync never reads it.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CoreSessionSnapshot {
    pub spaces: Option<Vec<CoreSpaceSnapshot>>,
    pub pinned_tab_folders: Option<Vec<CoreFolderSnapshot>>,
    pub tabs: Vec<CoreTabSnapshot>,
    pub split_groups: Option<Vec<CoreTabSplitGroup>>,
}

// MARK: - Canonical entities

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSyncEntityType {
    Space,
    Tab,
    Folder,
}

impl CoreSyncEntityType {
    pub fn raw(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::Tab => "tab",
            Self::Folder => "folder",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        match raw {
            "space" => Some(Self::Space),
            "tab" => Some(Self::Tab),
            "folder" => Some(Self::Folder),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSyncOp {
    Upsert,
    Delete,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncSpacePayload {
    pub title: String,
    pub system_image_name: String,
    pub rank: f64,
    pub is_pinned_section_collapsed: bool,
    pub selected_tab_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncTabPayload {
    pub space_id: String,
    pub placement: CoreTabPlacement,
    pub rank: f64,
    pub url_string: String,
    pub pinned_url_string: Option<String>,
    pub title: Option<String>,
    pub user_title_override: Option<String>,
    pub favicon_url_string: Option<String>,
    pub last_activity_at: Option<String>,
    pub pinned_folder_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncFolderPayload {
    pub space_id: String,
    pub parent_folder_id: Option<String>,
    pub title: String,
    pub system_image_name: Option<String>,
    pub rank: f64,
    /// Whether the folder is open; `None` while the account has no state for it (`docs/sync-folders.md`).
    pub is_expanded: Option<bool>,
}

/// One entity's state: an upsert with its payload, or a delete.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncChange {
    pub entity_type: CoreSyncEntityType,
    pub entity_id: String,
    pub op: CoreSyncOp,
    pub space_data: Option<CoreSyncSpacePayload>,
    pub tab_data: Option<CoreSyncTabPayload>,
    pub folder_data: Option<CoreSyncFolderPayload>,
}

impl CoreSyncChange {
    pub fn space(id: &str, data: CoreSyncSpacePayload) -> Self {
        Self {
            entity_type: CoreSyncEntityType::Space,
            entity_id: id.to_owned(),
            op: CoreSyncOp::Upsert,
            space_data: Some(data),
            tab_data: None,
            folder_data: None,
        }
    }

    pub fn tab(id: &str, data: CoreSyncTabPayload) -> Self {
        Self {
            entity_type: CoreSyncEntityType::Tab,
            entity_id: id.to_owned(),
            op: CoreSyncOp::Upsert,
            space_data: None,
            tab_data: Some(data),
            folder_data: None,
        }
    }

    pub fn folder(id: &str, data: CoreSyncFolderPayload) -> Self {
        Self {
            entity_type: CoreSyncEntityType::Folder,
            entity_id: id.to_owned(),
            op: CoreSyncOp::Upsert,
            space_data: None,
            tab_data: None,
            folder_data: Some(data),
        }
    }

    pub fn deleted(entity_type: CoreSyncEntityType, id: &str) -> Self {
        Self {
            entity_type,
            entity_id: id.to_owned(),
            op: CoreSyncOp::Delete,
            space_data: None,
            tab_data: None,
            folder_data: None,
        }
    }

    /// The entity's sibling rank. Folders rank 0 here, as in the v3 lists that do not hold them.
    pub fn space_or_tab_rank(&self) -> Option<f64> {
        self.space_data.as_ref().map(|data| data.rank).or(self.tab_data.as_ref().map(|data| data.rank))
    }
}

/// The key of an entity in a map of changes: `type:id`.
pub fn key(entity_type: CoreSyncEntityType, id: &str) -> String {
    format!("{}:{id}", entity_type.raw())
}

pub fn key_of(change: &CoreSyncChange) -> String {
    key(change.entity_type, &change.entity_id)
}

#[uniffi::export(name = "core_sync_key")]
pub fn sync_key(entity_type: CoreSyncEntityType, id: String) -> String {
    key(entity_type, &id)
}

/// Canonical values with queued operations applied, and the keys hidden so far.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CoreSyncReplayState {
    pub values: HashMap<String, CoreSyncChange>,
    pub deleted: Vec<String>,
}

// MARK: - Operations

/// A patch field: left out, set, or cleared with an explicit null.
#[derive(Clone, Debug, Default, uniffi::Enum)]
pub enum CorePatch {
    #[default]
    Unchanged,
    Set {
        value: String,
    },
    Clear,
}

impl CorePatch {
    pub fn from(previous: Option<&str>, next: Option<&str>) -> Self {
        if same_option(previous, next) {
            Self::Unchanged
        } else {
            next.map_or(Self::Clear, |value| Self::Set { value: value.to_owned() })
        }
    }

    pub fn applied(&self, value: Option<&str>) -> Option<String> {
        match self {
            Self::Unchanged => value.map(str::to_owned),
            Self::Set { value } => Some(value.clone()),
            Self::Clear => None,
        }
    }

    pub fn is_unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncSpaceCreate {
    pub title: String,
    pub system_image_name: String,
    pub is_pinned_section_collapsed: bool,
    pub selected_tab_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncTabCreate {
    pub space_id: String,
    pub placement: CoreTabPlacement,
    pub url_string: String,
    pub pinned_url_string: Option<String>,
    pub title: Option<String>,
    pub user_title_override: Option<String>,
    pub favicon_url_string: Option<String>,
    pub last_activity_at: Option<String>,
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CoreSyncSpacePatch {
    pub title: Option<String>,
    pub system_image_name: Option<String>,
    pub is_pinned_section_collapsed: Option<bool>,
    pub selected_tab_id: CorePatch,
}

impl CoreSyncSpacePatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.system_image_name.is_none()
            && self.is_pinned_section_collapsed.is_none()
            && self.selected_tab_id.is_unchanged()
    }
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CoreSyncTabPatch {
    pub url_string: Option<String>,
    pub pinned_url_string: CorePatch,
    pub title: CorePatch,
    pub user_title_override: CorePatch,
    pub favicon_url_string: CorePatch,
    pub last_activity_at: CorePatch,
}

impl CoreSyncTabPatch {
    pub fn is_empty(&self) -> bool {
        self.url_string.is_none()
            && self.pinned_url_string.is_unchanged()
            && self.title.is_unchanged()
            && self.user_title_override.is_unchanged()
            && self.favicon_url_string.is_unchanged()
            && self.last_activity_at.is_unchanged()
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncTabDestination {
    pub space_id: String,
    pub placement: CoreTabPlacement,
}

/// A protocol version 3 operation.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreSemanticOperation {
    CreateSpace {
        id: String,
        data: CoreSyncSpaceCreate,
        before_id: Option<String>,
        after_id: Option<String>,
    },
    CreateTab {
        id: String,
        data: CoreSyncTabCreate,
        before_id: Option<String>,
        after_id: Option<String>,
    },
    PatchSpace {
        id: String,
        fields: CoreSyncSpacePatch,
    },
    PatchTab {
        id: String,
        fields: CoreSyncTabPatch,
    },
    MoveSpaces {
        ids: Vec<String>,
        before_id: Option<String>,
        after_id: Option<String>,
    },
    MoveTabs {
        ids: Vec<String>,
        destination: CoreSyncTabDestination,
        before_id: Option<String>,
        after_id: Option<String>,
    },
    DeleteSpace {
        id: String,
    },
    DeleteTab {
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CoreSyncEntityRef {
    pub entity_type: CoreSyncEntityType,
    pub entity_id: String,
}

impl CoreSyncEntityRef {
    pub fn new(entity_type: CoreSyncEntityType, id: &str) -> Self {
        Self { entity_type, entity_id: id.to_owned() }
    }

    pub fn of(change: &CoreSyncChange) -> Self {
        Self::new(change.entity_type, &change.entity_id)
    }

    pub fn key(&self) -> String {
        key(self.entity_type, &self.entity_id)
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncFolderTabCreate {
    pub base: CoreSyncTabCreate,
    pub pinned_folder_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncFolderCreate {
    pub space_id: String,
    pub parent_folder_id: Option<String>,
    pub title: String,
    pub system_image_name: Option<String>,
    /// Sent only to a server that carries folder state.
    pub is_expanded: Option<bool>,
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CoreSyncFolderPatch {
    pub title: Option<String>,
    pub system_image_name: CorePatch,
    /// Opens or closes the folder. Sent only to a server that carries folder state.
    pub is_expanded: Option<bool>,
    /// The state for a folder the account has none for; a folder that has one keeps it. This is how a device
    /// gives the account its own state without overriding what another device said.
    pub is_expanded_if_unset: Option<bool>,
}

impl CoreSyncFolderPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.system_image_name.is_unchanged()
            && self.is_expanded.is_none()
            && self.is_expanded_if_unset.is_none()
    }
}

/// Where a version 4 move puts its items: the Space list, or one tab list.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSyncFolderDestination {
    Spaces,
    Tabs { space_id: String, placement: CoreTabPlacement, pinned_folder_id: Option<String> },
}

/// A protocol version 4 operation.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreFolderOperation {
    CreateSpace {
        id: String,
        data: CoreSyncSpaceCreate,
        before: Option<CoreSyncEntityRef>,
        after: Option<CoreSyncEntityRef>,
    },
    CreateTab {
        id: String,
        data: CoreSyncFolderTabCreate,
        before: Option<CoreSyncEntityRef>,
        after: Option<CoreSyncEntityRef>,
    },
    CreateFolder {
        id: String,
        data: CoreSyncFolderCreate,
        before: Option<CoreSyncEntityRef>,
        after: Option<CoreSyncEntityRef>,
    },
    PatchSpace {
        id: String,
        fields: CoreSyncSpacePatch,
    },
    PatchTab {
        id: String,
        fields: CoreSyncTabPatch,
    },
    PatchFolder {
        id: String,
        fields: CoreSyncFolderPatch,
    },
    Move {
        items: Vec<CoreSyncEntityRef>,
        destination: CoreSyncFolderDestination,
        before: Option<CoreSyncEntityRef>,
        after: Option<CoreSyncEntityRef>,
    },
    DeleteSpace {
        id: String,
    },
    DeleteTab {
        id: String,
    },
    DeleteFolder {
        id: String,
    },
}

/// A queued push row. Expiry, boost and mobile tab rows leave the Spaces alone.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreQueuedMutation {
    /// Version 2: full records.
    Legacy { id: String, changes: Vec<CoreSyncChange> },
    /// Version 3.
    Semantic { id: String, operations: Vec<CoreSemanticOperation> },
    /// Version 4.
    Folders { id: String, operations: Vec<CoreFolderOperation> },
    /// Version 5.
    Expiry { id: String, operations: Vec<CoreSyncExpiryOperation> },
    /// Version 6.
    Boosts { id: String, operations: Vec<CoreSyncBoostOperation> },
    /// Version 7.
    MobileTabs { id: String, operations: Vec<CoreSyncMobileTabOperation> },
}

impl CoreQueuedMutation {
    pub fn id(&self) -> &str {
        match self {
            Self::Legacy { id, .. }
            | Self::Semantic { id, .. }
            | Self::Folders { id, .. }
            | Self::Expiry { id, .. }
            | Self::Boosts { id, .. }
            | Self::MobileTabs { id, .. } => id,
        }
    }

    pub fn protocol_version(&self) -> i64 {
        match self {
            Self::Legacy { .. } => 2,
            Self::Semantic { .. } => 3,
            Self::Folders { .. } => 4,
            Self::Expiry { .. } => 5,
            Self::Boosts { .. } => 6,
            Self::MobileTabs { .. } => 7,
        }
    }
}

// MARK: - Server events

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncEventSpaceData {
    pub id: String,
    pub title: Option<String>,
    pub system_image_name: Option<String>,
    pub rank: Option<f64>,
    pub is_pinned_section_collapsed: Option<bool>,
    pub selected_tab_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncEventTabData {
    pub id: String,
    pub space_id: Option<String>,
    pub placement: Option<CoreTabPlacement>,
    pub rank: Option<f64>,
    pub url_string: Option<String>,
    pub pinned_url_string: Option<String>,
    pub title: Option<String>,
    pub user_title_override: Option<String>,
    pub favicon_url_string: Option<String>,
    pub last_activity_at: Option<String>,
    pub pinned_folder_id: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncEventFolderData {
    pub id: String,
    pub space_id: Option<String>,
    pub parent_folder_id: Option<String>,
    pub title: Option<String>,
    pub system_image_name: Option<String>,
    pub rank: Option<f64>,
    pub is_expanded: Option<bool>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncEventBoostData {
    pub id: String,
    pub host: Option<String>,
    pub is_enabled: Option<bool>,
    pub css: Option<String>,
    pub java_script: Option<String>,
    pub zapped_selectors: Option<Vec<String>>,
    pub title: Option<String>,
    pub style: Option<CoreSyncBoostStyle>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncEventMobileTabData {
    pub id: String,
    pub url_string: Option<String>,
    pub title: Option<String>,
    pub created_at: Option<String>,
    pub last_activity_at: Option<String>,
}

/// The server's copy of a tab it expired, kept apart from the deleted identity.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncAutoArchive {
    pub archived_at: String,
    pub source_server_seq: i64,
    pub tab: CoreSyncEventTabData,
}

/// The payload an event's envelope names; a delete carries only the identity.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum CoreSyncEventData {
    Space { data: CoreSyncEventSpaceData },
    Tab { data: CoreSyncEventTabData },
    Folder { data: CoreSyncEventFolderData },
    Boost { data: CoreSyncEventBoostData },
    MobileTab { data: CoreSyncEventMobileTabData },
    Deleted { id: String, auto_archive: Option<CoreSyncAutoArchive> },
    Unknown,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncEvent {
    pub server_seq: i64,
    pub device_id: Option<String>,
    pub entity_type: String,
    pub entity_id: String,
    pub op: String,
    pub data: CoreSyncEventData,
    pub created_at: String,
}

impl CoreSyncEvent {
    /// Spaces, tabs and folders; boosts and mobile tabs keep baselines of their own.
    pub fn belongs_to_spaces(&self) -> bool {
        self.entity_type != BOOST_ENTITY_TYPE && self.entity_type != MOBILE_TAB_ENTITY_TYPE
    }
}

pub const BOOST_ENTITY_TYPE: &str = "boost";
pub const MOBILE_TAB_ENTITY_TYPE: &str = "mobileTab";

// MARK: - Expiry

/// A conditional request to expire one temporary tab: never a client cutoff or archive content.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSyncExpiryOperation {
    pub entity_id: String,
    pub expected_server_seq: i64,
    pub inactive_for_seconds: i64,
}

// MARK: - Boosts

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreBoostTint {
    pub hue: f64,
    pub saturation: f64,
    pub secondary_hue_offset: f64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreBoostColors {
    pub tint: Option<CoreBoostTint>,
    pub inverts_lightness: bool,
    pub contrast: f64,
    pub brightness: f64,
    pub original_saturation: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreBoostTextCase {
    Capitalize,
    Uppercase,
    Lowercase,
}

impl CoreBoostTextCase {
    pub fn raw(self) -> &'static str {
        match self {
            Self::Capitalize => "capitalize",
            Self::Uppercase => "uppercase",
            Self::Lowercase => "lowercase",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        match raw {
            "capitalize" => Some(Self::Capitalize),
            "uppercase" => Some(Self::Uppercase),
            "lowercase" => Some(Self::Lowercase),
            _ => None,
        }
    }
}

/// Colors, a font, a text case and a size.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CoreSyncBoostStyle {
    pub colors: Option<CoreBoostColors>,
    pub font_family: Option<String>,
    pub text_case: Option<CoreBoostTextCase>,
    pub text_zoom: Option<f64>,
}

/// A site boost as sync carries it. Identity lives beside it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncBoostRecord {
    pub host: String,
    pub is_enabled: bool,
    pub css: String,
    pub java_script: String,
    pub zapped_selectors: Vec<String>,
    pub title: Option<String>,
    pub style: Option<CoreSyncBoostStyle>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSyncBoostEntry {
    pub id: String,
    pub record: CoreSyncBoostRecord,
}

/// An upsert replaces the whole boost; a delete is permanent.
#[allow(clippy::large_enum_variant, reason = "UniFFI enums carry their records inline")]
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreSyncBoostOperation {
    Upsert { id: String, record: CoreSyncBoostRecord },
    Delete { id: String },
}

impl CoreSyncBoostOperation {
    pub fn entity_id(&self) -> &str {
        match self {
            Self::Upsert { id, .. } | Self::Delete { id } => id,
        }
    }
}

// MARK: - Mobile tabs

/// A tab of the account's phones and tablets. Dates are seconds since 2001, as `Date` keeps them.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncMobileTabRecord {
    pub url_string: String,
    pub title: Option<String>,
    pub created_at: f64,
    pub last_activity_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSyncMobileTabEntry {
    pub id: String,
    pub record: CoreSyncMobileTabRecord,
}

/// An upsert replaces the whole tab, except that activity only moves forward. A delete is permanent.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreSyncMobileTabOperation {
    Upsert { id: String, record: CoreSyncMobileTabRecord },
    Delete { id: String },
}

impl CoreSyncMobileTabOperation {
    pub fn entity_id(&self) -> &str {
        match self {
            Self::Upsert { id, .. } | Self::Delete { id } => id,
        }
    }
}

// MARK: - Archive and split groups

/// A profile-local recovery record of a closed tab, or of a deleted Space or folder with what it held.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabArchiveEntry {
    pub id: String,
    /// The closed tab; for a deleted Space or folder, its first tab as a Today tab, which the Archive's search and
    /// icon read.
    pub tab: CoreTabSnapshot,
    pub archived_at: f64,
    pub title: Option<String>,
    /// How it came to the Archive; `None` in entries kept before this was recorded, which read as closed by hand.
    #[uniffi(default = None)]
    pub closed_by: Option<CoreTabArchiveCloseKind>,
    /// A deleted Space's or folder's contents, which come back together.
    #[uniffi(default = None)]
    pub group: Option<CoreTabArchiveGroup>,
}

/// How an Archive entry's tabs closed: the Archive filters by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreTabArchiveCloseKind {
    Manual,
    Automatic,
    DeletedContainer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreTabArchiveGroupKind {
    Space,
    Folder,
}

/// A deleted Space or folder as the session had it. Its folders and tabs keep their ids and ranks; a restore gives
/// them new ones (`core_tab_archive_group_restore`).
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabArchiveGroup {
    pub kind: CoreTabArchiveGroupKind,
    pub title: String,
    pub system_image_name: Option<String>,
    /// The deleted Space and its place among the Spaces.
    pub space: Option<CoreSpaceSnapshot>,
    pub space_index: Option<u32>,
    /// The deleted folder first, then the folders inside it; a Space's folders.
    pub folders: Vec<CoreFolderSnapshot>,
    /// Its tabs in session order: pinned ones with their folders and ranks, and a Space's Today tabs.
    pub tabs: Vec<CoreTabSnapshot>,
    /// Local Split Views wholly inside the deleted container. Absent in older entries.
    #[uniffi(default = None)]
    pub split_groups: Option<Vec<CoreTabSplitGroup>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreTabSplitOrientation {
    Horizontal,
    Vertical,
}

/// One Split View in pane order; members are tab IDs.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabSplitGroup {
    pub id: String,
    pub tab_ids: Vec<String>,
    pub orientation: CoreTabSplitOrientation,
    pub fractions: Option<Vec<f64>>,
    pub focused_tab_id: Option<String>,
    pub title: Option<String>,
    pub system_image_name: Option<String>,
}

// MARK: - Swift equality

impl PartialEq for CoreSyncSpacePayload {
    fn eq(&self, other: &Self) -> bool {
        same(&self.title, &other.title)
            && same(&self.system_image_name, &other.system_image_name)
            && self.rank == other.rank
            && self.is_pinned_section_collapsed == other.is_pinned_section_collapsed
            && same_option(self.selected_tab_id.as_deref(), other.selected_tab_id.as_deref())
    }
}

impl PartialEq for CoreSyncTabPayload {
    fn eq(&self, other: &Self) -> bool {
        same(&self.space_id, &other.space_id)
            && self.placement == other.placement
            && self.rank == other.rank
            && same(&self.url_string, &other.url_string)
            && same_option(self.pinned_url_string.as_deref(), other.pinned_url_string.as_deref())
            && same_option(self.title.as_deref(), other.title.as_deref())
            && same_option(self.user_title_override.as_deref(), other.user_title_override.as_deref())
            && same_option(self.favicon_url_string.as_deref(), other.favicon_url_string.as_deref())
            && same_option(self.last_activity_at.as_deref(), other.last_activity_at.as_deref())
            && same_option(self.pinned_folder_id.as_deref(), other.pinned_folder_id.as_deref())
    }
}

impl PartialEq for CoreSyncFolderPayload {
    fn eq(&self, other: &Self) -> bool {
        same(&self.space_id, &other.space_id)
            && same_option(self.parent_folder_id.as_deref(), other.parent_folder_id.as_deref())
            && same(&self.title, &other.title)
            && same_option(self.system_image_name.as_deref(), other.system_image_name.as_deref())
            && self.rank == other.rank
            && self.is_expanded == other.is_expanded
    }
}

impl PartialEq for CoreSyncChange {
    fn eq(&self, other: &Self) -> bool {
        self.entity_type == other.entity_type
            && same(&self.entity_id, &other.entity_id)
            && self.op == other.op
            && self.space_data == other.space_data
            && self.tab_data == other.tab_data
            && self.folder_data == other.folder_data
    }
}

impl PartialEq for CoreSyncBoostStyle {
    fn eq(&self, other: &Self) -> bool {
        self.colors == other.colors
            && same_option(self.font_family.as_deref(), other.font_family.as_deref())
            && self.text_case == other.text_case
            && self.text_zoom == other.text_zoom
    }
}

impl PartialEq for CoreSyncBoostRecord {
    fn eq(&self, other: &Self) -> bool {
        same(&self.host, &other.host)
            && self.is_enabled == other.is_enabled
            && same(&self.css, &other.css)
            && same(&self.java_script, &other.java_script)
            && self.zapped_selectors.len() == other.zapped_selectors.len()
            && self.zapped_selectors.iter().zip(&other.zapped_selectors).all(|(left, right)| same(left, right))
            && same_option(self.title.as_deref(), other.title.as_deref())
            && self.style == other.style
    }
}

impl PartialEq for CoreSyncMobileTabRecord {
    fn eq(&self, other: &Self) -> bool {
        same(&self.url_string, &other.url_string)
            && same_option(self.title.as_deref(), other.title.as_deref())
            && self.created_at == other.created_at
            && self.last_activity_at == other.last_activity_at
    }
}

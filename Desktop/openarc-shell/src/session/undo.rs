//! Undo and Redo of what the person does to tabs, as the Mac app's `BrowserTabUndoManager` and its arrangement
//! undo: a tab opened closes again, a closed tab comes back where it was, and an edit that rearranged the sidebar
//! (moving rows or Spaces, pinning, renaming, Split View) is put back. An edit records the arrangement before and
//! after it; Undo and Redo touch only what that edit changed (the core picks the rows,
//! `openarc_core::arrangement`) and move rows back through the ordinary drop path, leaving later edits alone.
//!
//! The session keeps the steps; the window performs a step that closes or reopens a tab, as the pages and the
//! Archive are its own.

use std::collections::{BTreeMap, HashMap};

use openarc_core::{
    arrangement::{CoreArrangedContainer, moved_items, restored_split_groups},
    sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection, CoreSidebarTab, sidebar_move_plan},
    sync::model::{
        CoreTabArchiveGroup, CoreTabArchiveGroupKind, CoreTabPlacement, CoreTabSnapshot, CoreTabSplitGroup,
        CoreTabSplitOrientation,
    },
};

use super::{Session, Tab, TabId};

/// Steps kept each way, beyond which the oldest go.
const LIMIT: usize = 100;

/// The names of the steps, as the Mac app's `BrowserStrings` give them (keys of `Localizable.strings`).
pub const NEW_TAB: &str = "browser.menu.new_tab";
pub const ARCHIVE_TAB: &str = "browser.tab.archive_action";
pub const CLEAR: &str = "browser.sidebar.clear_temporary_tabs";
pub const NEW_SPACE: &str = "browser.space.new_action";
pub const MOVE: &str = "browser.undo.move_action";
pub const RENAME: &str = "browser.undo.rename_action";
pub const PIN_TAB: &str = "browser.menu.pin_tab";
pub const UNPIN_TAB: &str = "browser.menu.unpin_tab";
pub const NEW_FOLDER: &str = "browser.pinned_tab_folder.new_action";
pub const SPLIT_VIEW: &str = "browser.split.button";
pub const SEPARATE_ALL: &str = "browser.split.separate_all_tabs";
pub const SEPARATE_TAB: &str = "browser.split.separate_tab";
pub const PEEK_CLOSE: &str = "browser.peek.close";
pub const DELETE_SPACE: &str = "browser.delete_space.undo";
pub const DELETE_FOLDER: &str = "browser.delete_folder.undo";

/// The sidebar as an edit leaves it: what each container holds in order, the titles the person gave, the Spaces'
/// order and the Split Views.
#[derive(Clone, Debug)]
pub struct Arrangement {
    containers: Vec<CoreArrangedContainer>,
    // Only for recognizing a later selection during Undo. Selecting a tab is not itself an arrangement edit.
    shown: HashMap<String, TabId>,
    tab_titles: BTreeMap<TabId, Option<String>>,
    folder_titles: BTreeMap<String, String>,
    space_titles: BTreeMap<String, String>,
    space_order: Vec<String>,
    split_groups: Vec<CoreTabSplitGroup>,
}

impl PartialEq for Arrangement {
    fn eq(&self, other: &Self) -> bool {
        let same_group = |left: &CoreTabSplitGroup, right: &CoreTabSplitGroup| {
            left.id == right.id
                && left.tab_ids == right.tab_ids
                && left.orientation == right.orientation
                && left.fractions == right.fractions
                && left.focused_tab_id == right.focused_tab_id
                && left.title == right.title
                && left.system_image_name == right.system_image_name
        };
        self.containers == other.containers
            && self.tab_titles == other.tab_titles
            && self.folder_titles == other.folder_titles
            && self.space_titles == other.space_titles
            && self.space_order == other.space_order
            && self.split_groups.len() == other.split_groups.len()
            && self.split_groups.iter().zip(&other.split_groups).all(|(left, right)| same_group(left, right))
    }
}

/// Where a closed tab was: its container, the row after it, and whether its Space showed it.
#[derive(Clone, Debug)]
pub struct Place {
    container: CoreSidebarContainer,
    before: Option<CoreSidebarItem>,
    shown: bool,
}

/// A tab closed by the person, which Undo brings back: as it was, where it was, and its Archive entry, which the
/// restore takes back out of the Archive.
#[derive(Clone, Debug)]
pub struct ClosedTab {
    pub record: CoreTabSnapshot,
    place: Place,
    pub archive_id: Option<String>,
}

#[derive(Clone, Debug)]
pub enum UndoStep {
    /// Creation can only be undone while the Space is empty. Moving a tab to it has its own Undo.
    RemoveEmptySpace { space: String, previous: String },
    /// Closes the tab again: one that was opened, or brought back by an Undo. `archives` puts it in the Archive.
    Close { tab: TabId, archives: bool },
    /// Brings a closed tab back.
    Reopen(ClosedTab),
    /// Puts back what an edit changed from `target` to `changed`.
    Arrange { target: Box<Arrangement>, changed: Box<Arrangement> },
    /// The steps of one command, as Clear's closes: Undo takes them back last first.
    Steps(Vec<UndoStep>),
    /// Opens a closed Peek card on its page again, as the Mac app's `registerPeekReopenUndo`.
    ReopenPeek { tab: TabId, directory: Option<String>, url: String },
    /// A panel was never a tab. Keep the exact archive id, not another copy of its address.
    ReopenSmallWindow { archive_id: String, profile: String },
    /// Brings a deleted Space or folder back and takes its Archive entry out, as the Mac app's
    /// `restoreDeletedContainerAction`.
    RestoreGroup { group: Box<CoreTabArchiveGroup>, archive_id: Option<String> },
    /// Deletes the Space or folder `id` again, into the Archive.
    DeleteGroup { kind: CoreTabArchiveGroupKind, id: String },
}

impl UndoStep {
    /// Reopening an archived row gives it a new sync ID. Earlier siblings in the same
    /// batch can still name the old ID as the row they should be inserted before.
    pub fn perform_batch(steps: Vec<Self>, mut perform: impl FnMut(Self) -> Option<Self>) -> Option<Self> {
        let mut restored = HashMap::<TabId, TabId>::new();
        let mut inverses = Vec::with_capacity(steps.len());
        for mut step in steps.into_iter().rev() {
            let old_id = if let Self::Reopen(closed) = &mut step {
                if let Some(CoreSidebarItem::Tab { id }) = &mut closed.place.before
                    && let Some(new_id) = restored.get(id)
                {
                    id.clone_from(new_id);
                }
                closed.record.id.clone()
            } else {
                None
            };
            if let Some(inverse) = perform(step) {
                if let (Some(old), Self::Close { tab, .. }) = (old_id, &inverse) {
                    restored.insert(old, tab.clone());
                }
                inverses.push(inverse);
            }
        }
        // These are recorded in execution order. Redo will walk them in reverse.
        (!inverses.is_empty()).then_some(Self::Steps(inverses))
    }
}

#[derive(Clone, Debug)]
pub struct UndoEntry {
    /// A `Localizable.strings` key: Edit's item reads "Undo <name>".
    pub name: &'static str,
    pub step: UndoStep,
    batch: Option<u64>,
}

#[derive(Clone, Default)]
pub struct UndoStack {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    /// Nesting of recorded edits: only the outermost records.
    depth: u32,
    /// While Undo or Redo runs, nothing it does records.
    applying: bool,
    /// The command whose closes go into one step.
    batch: Option<(u64, &'static str)>,
    next_batch: u64,
    /// A tab the window closed while a step ran, with its Archive entry, for the step's inverse.
    closed_while_applying: Option<ClosedTab>,
    /// When a step was last recorded or performed: typing in a page after it undoes the page's typing first.
    changed_at: Option<crate::clock::Instant>,
    /// Identifies the precise stack revision offered by the window's Undo button.
    revision: u64,
}

impl UndoStack {
    fn push(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        // A new step drops the steps Redo had, as `NSUndoManager` does.
        self.redo.clear();
        self.changed();
    }

    fn changed(&mut self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
        // Replacing the window's session on a profile switch must invalidate old buttons too.
        self.revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
        self.changed_at = Some(crate::clock::Instant::now());
    }

    fn records(&self) -> bool {
        self.depth == 0 && !self.applying
    }
}

impl Session {
    pub fn record_space_created(&mut self, space: &str, previous: &str) {
        if self.undo.records() {
            let step = UndoStep::RemoveEmptySpace { space: space.to_owned(), previous: previous.to_owned() };
            self.undo.push(UndoEntry { name: NEW_SPACE, step, batch: None });
        }
    }

    /// Never discard rows that appeared outside the Undo stack, for example through sync.
    pub fn undo_space_creation(&mut self, space: &str, previous: &str) -> bool {
        let selected = self.selected_space().id == space;
        if !self.space_tabs(space).is_empty()
            || self.folders.iter().any(|folder| folder.space_id == space)
            || !self.delete_space(space)
        {
            return false;
        }
        if selected {
            self.select_space(previous);
        }
        true
    }

    /// Runs a person's edit of the sidebar and records its Undo, named `name`, when it changed the arrangement.
    /// Edits inside it belong to it.
    pub(crate) fn recording<T>(&mut self, name: &'static str, edit: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.undo.records().then(|| self.arrangement());
        self.undo.depth += 1;
        let result = edit(self);
        self.undo.depth -= 1;
        if let Some(before) = before {
            let after = self.arrangement();
            if after != before {
                let step = UndoStep::Arrange { target: Box::new(before), changed: Box::new(after) };
                self.undo.push(UndoEntry { name, step, batch: None });
            }
        }
        result
    }

    /// Runs what opens a tab and records its Undo, which closes it, when it opened one; a move inside it belongs to
    /// it.
    pub(crate) fn creating(
        &mut self,
        name: &'static str,
        open: impl FnOnce(&mut Self) -> Option<TabId>,
    ) -> Option<TabId> {
        let records = self.undo.records();
        self.undo.depth += 1;
        let opened = open(self);
        self.undo.depth -= 1;
        if records && let Some(tab) = opened.as_ref().filter(|tab| self.tab(tab).is_some()) {
            self.undo.push(UndoEntry {
                name,
                step: UndoStep::Close { tab: tab.clone(), archives: false },
                batch: None,
            });
        }
        opened
    }

    /// Logical removal has Undo but no Archive entry. Capture the original placement before removing the row.
    pub fn remove_tab_with_undo(&mut self, id: &str) -> bool {
        let Some(record) = self.tab_record(id) else { return false };
        let Some(place) = self.place_of(id) else { return false };
        if !self.remove_tab(id) {
            return false;
        }
        self.record_closed(record, place, None);
        true
    }

    /// Where a tab is, before it closes.
    pub fn place_of(&self, id: &str) -> Option<Place> {
        let tab = self.tab(id)?;
        let tree = self.tree();
        let item = CoreSidebarItem::Tab { id: id.to_owned() };
        let container = tree.container(item.clone())?;
        let siblings = tree.items(container.clone());
        let before =
            siblings.iter().position(|sibling| *sibling == item).and_then(|index| siblings.get(index + 1)).cloned();
        let shown = self.shown.get(tab.space_id()).is_some_and(|shown| shown == id);
        Some(Place { container, before, shown })
    }

    /// The person closed a tab: Undo brings it back. Closes while a command batches them go into its one step.
    pub fn record_closed(&mut self, record: CoreTabSnapshot, place: Place, archive_id: Option<String>) {
        let closed = ClosedTab { record, place, archive_id };
        if self.undo.applying {
            self.undo.closed_while_applying = Some(closed);
            return;
        }
        if self.undo.depth > 0 {
            return;
        }
        let step = UndoStep::Reopen(closed);
        match self.undo.batch {
            Some((batch, name)) => match self.undo.undo.last_mut() {
                Some(top) if top.batch == Some(batch) => {
                    let parts = match std::mem::replace(&mut top.step, UndoStep::Steps(Vec::new())) {
                        UndoStep::Steps(mut parts) => {
                            parts.push(step);
                            parts
                        }
                        other => vec![other, step],
                    };
                    top.step = UndoStep::Steps(parts);
                    self.undo.changed();
                }
                _ => self.undo.push(UndoEntry { name, step, batch: Some(batch) }),
            },
            None => self.undo.push(UndoEntry { name: ARCHIVE_TAB, step, batch: None }),
        }
    }

    /// The person deleted a Space or folder: Undo brings it back from `group`, and its Archive entry out.
    pub fn record_deleted_group(&mut self, group: CoreTabArchiveGroup, archive_id: Option<String>) {
        if !self.undo.records() {
            return;
        }
        let name = if group.kind == CoreTabArchiveGroupKind::Space { DELETE_SPACE } else { DELETE_FOLDER };
        let step = UndoStep::RestoreGroup { group: Box::new(group), archive_id };
        self.undo.push(UndoEntry { name, step, batch: None });
    }

    /// The person closed a Peek card on `url`: Undo, or Restore Last Closed Tab, opens it again.
    pub fn record_peek_closed(&mut self, tab: &str, url: &str) {
        if self.undo.records() && !url.is_empty() && url != "about:blank" {
            let Some(owner) = self.tab(tab) else { return };
            let step =
                UndoStep::ReopenPeek { tab: tab.to_owned(), directory: self.tab_profile(owner), url: url.to_owned() };
            self.undo.push(UndoEntry { name: PEEK_CLOSE, step, batch: None });
        }
    }

    pub fn record_small_window_closed(&mut self, archive_id: String, profile: String) {
        if self.undo.records() {
            let step = UndoStep::ReopenSmallWindow { archive_id, profile };
            self.undo.push(UndoEntry { name: PEEK_CLOSE, step, batch: None });
        }
    }

    pub fn small_window_closed_last(&self) -> bool {
        self.closed_panel().is_some()
    }

    pub fn closed_panel(&self) -> Option<(&str, &str)> {
        let UndoStep::ReopenSmallWindow { archive_id, profile } = &self.undo.undo.last()?.step else { return None };
        Some((archive_id, profile))
    }

    /// The closes until `end_undo_batch` are one step named `name`, as Clear's.
    pub fn begin_undo_batch(&mut self, name: &'static str) {
        self.undo.next_batch += 1;
        self.undo.batch = Some((self.undo.next_batch, name));
    }

    pub fn end_undo_batch(&mut self) {
        self.undo.batch = None;
    }

    /// The step Undo (or Redo) takes next, by name.
    pub fn undo_name(&self, redo: bool) -> Option<&'static str> {
        let stack = if redo { &self.undo.redo } else { &self.undo.undo };
        stack.last().map(|entry| entry.name)
    }

    pub fn archive_undo_token(&self) -> Option<u64> {
        (!self.undo.applying
            && matches!(self.undo_name(false), Some(ARCHIVE_TAB | CLEAR | DELETE_FOLDER | DELETE_SPACE)))
        .then_some(self.undo.revision)
    }

    /// When a step was last recorded or performed.
    pub fn undo_changed_at(&self) -> Option<crate::clock::Instant> {
        self.undo.changed_at
    }

    /// Takes the next Undo (or Redo) step to perform; nothing done until `finish_undo` records.
    pub fn take_undo(&mut self, redo: bool) -> Option<UndoEntry> {
        let entry = if redo { self.undo.redo.pop() } else { self.undo.undo.pop() }?;
        self.undo.applying = true;
        self.undo.closed_while_applying = None;
        Some(entry)
    }

    /// The tab the window closed while the step ran, with its Archive entry.
    pub fn take_closed_while_applying(&mut self) -> Option<ClosedTab> {
        self.undo.closed_while_applying.take()
    }

    /// Storage failed before changing the live rows. Leave the command available for retry.
    pub fn retry_container_undo(&mut self, redo: bool, entry: UndoEntry) {
        self.undo.applying = false;
        let stack = if redo { &mut self.undo.redo } else { &mut self.undo.undo };
        stack.push(entry);
    }

    /// The step ran: its inverse goes onto the other stack, as Redo (or Undo again).
    pub fn finish_undo(&mut self, redo: bool, entry: &UndoEntry, inverse: Option<UndoStep>) {
        self.undo.applying = false;
        if let Some(step) = inverse {
            let entry = UndoEntry { name: entry.name, step, batch: None };
            if redo {
                self.undo.undo.push(entry);
            } else {
                self.undo.redo.push(entry);
            }
        }
        self.undo.changed();
    }

    /// Clear's background rows, in sidebar order. Keep each next sibling as the Undo anchor, including
    /// rows we also close. Undo restores them in reverse order and remaps their ids as it goes.
    pub fn archive_background_tabs(
        &mut self,
        store: &openarc_core::store::CoreSessionStore,
        space: &str,
        closing: &[TabId],
    ) -> bool {
        use openarc_core::sync::model::{CoreTabArchiveCloseKind, CoreTabArchiveEntry};

        let mut rows = self
            .tabs
            .iter()
            .filter(|tab| tab.record.placement == CoreTabPlacement::Temporary && tab.space_id() == space)
            .peekable();
        let mut entries = Vec::with_capacity(closing.len());
        let mut places = Vec::with_capacity(closing.len());
        while let Some(tab) = rows.next() {
            if closing.get(entries.len()).map(String::as_str) != Some(tab.id()) {
                continue;
            }
            if self.shown.get(space).is_some_and(|shown| shown == tab.id()) || self.split_group_of(tab.id()).is_some() {
                return false;
            }
            places.push(Place {
                container: CoreSidebarContainer {
                    section: CoreSidebarSection::Temporary,
                    space_id: Some(space.to_owned()),
                    folder_id: None,
                },
                before: rows.peek().map(|next| CoreSidebarItem::Tab { id: next.id().to_owned() }),
                shown: false,
            });
            entries.push(CoreTabArchiveEntry {
                id: super::new_id(),
                tab: tab.record.clone(),
                archived_at: super::now(),
                title: Some(tab.display_title()),
                closed_by: Some(CoreTabArchiveCloseKind::Manual),
                group: None,
            });
        }
        if entries.len() != closing.len() || entries.is_empty() {
            return false;
        }
        if self
            .commit_container_edit(|next| {
                next.remove_container_tabs(closing);
                next.prune_today_groups();
                // A reader can briefly block COMMIT. The write has rolled back in full, so retry
                // the same receipts once without changing the busy timeout for the whole profile.
                let archive = || store.archive_temporary_tabs(next.snapshot(), &entries);
                let result = match archive() {
                    Err(openarc_core::store::CoreStoreError::Database { code: 5, .. }) => archive(),
                    other => other,
                };
                result.inspect_err(|error| log::error!("archiving the tabs failed: {error}")).ok()
            })
            .is_none()
        {
            return false;
        }
        self.begin_undo_batch(CLEAR);
        for (entry, place) in entries.into_iter().zip(places) {
            self.record_closed(entry.tab, place, Some(entry.id));
        }
        self.end_undo_batch();
        true
    }

    /// A Today tab the window just closed goes to the Archive (`BrowserWindow::close_tab_id_with`): the session
    /// without it and the Archive's entry are stored in one write, and Undo brings it back out of the Archive when
    /// the person closed it (`by_person`; a tab that expired has no Undo). When the write fails the tab goes back
    /// where it was, so the window never shows a session the store does not have; its page is gone and loads again
    /// once it is shown. A tab whose `place` is not known has no Undo and stays closed either way. Returns the
    /// entry's id.
    pub fn archive_closed(
        &mut self,
        storage: &dyn super::SessionStorage,
        record: CoreTabSnapshot,
        title: String,
        place: Option<Place>,
        by_person: bool,
    ) -> anyhow::Result<String> {
        use openarc_core::sync::model::{CoreTabArchiveCloseKind, CoreTabArchiveEntry};
        self.prune_today_groups();
        let entry = CoreTabArchiveEntry {
            id: super::new_id(),
            tab: record.clone(),
            archived_at: super::now(),
            title: Some(title),
            // Only the Archive's own clean-up closes a tab without Undo.
            closed_by: Some(if by_person {
                CoreTabArchiveCloseKind::Manual
            } else {
                CoreTabArchiveCloseKind::Automatic
            }),
            group: None,
        };
        let archive_id = entry.id.clone();
        match storage.archive(self.snapshot(), entry) {
            Ok(()) => {
                if let Some(place) = place.filter(|_| by_person) {
                    self.record_closed(record, place, Some(archive_id.clone()));
                }
                Ok(archive_id)
            }
            Err(error) => {
                if let Some(place) = place {
                    let id = record.id.clone().unwrap_or_default();
                    self.reopen(&ClosedTab { record, place, archive_id: None });
                    // Putting it back is no move of the person's.
                    self.sync_moves.retain(|moved| moved.entity_id != id);
                }
                Err(error)
            }
        }
    }

    /// Undo of a closed tab: out of the Archive when it went there, and under a new identity either way, since
    /// the account already has the old one as deleted. Returns the tab's id; `None` when its Space is gone or
    /// another window took the Archive's entry.
    pub fn reopen_closed(
        &mut self,
        storage: Option<&dyn super::SessionStorage>,
        closed: &ClosedTab,
    ) -> anyhow::Result<Option<TabId>> {
        match (&closed.archive_id, storage) {
            (Some(_), Some(storage)) => self.reopen_archived(storage, closed),
            (Some(_), None) => Ok(None),
            (None, _) => {
                // A removed tab was deleted for the account when the removal was saved: a session saved with its
                // old identity would lose it again, at the next save with an account.
                let mut restored = closed.clone();
                restored.record.id = Some(super::new_id());
                Ok(self.reopen(&restored))
            }
        }
    }

    /// An archived tab cannot reuse the deleted sync ID, even when restored by Undo.
    pub fn reopen_archived(
        &mut self,
        storage: &dyn super::SessionStorage,
        closed: &ClosedTab,
    ) -> anyhow::Result<Option<TabId>> {
        let Some(archive) = closed.archive_id.as_deref() else { return Ok(None) };
        let mut restored = closed.clone();
        restored.record.id = Some(super::new_id());
        self.restore_persisted(storage, archive, |draft| draft.reopen(&restored))
    }

    /// Brings a closed tab back as it was, under its own ID, before the row it was before (last in its container
    /// when that row is gone), shown when its Space showed it. `None` when its Space is gone.
    pub fn reopen(&mut self, closed: &ClosedTab) -> Option<TabId> {
        let record = closed.record.clone();
        let id = record.id.clone()?;
        if self.tab(&id).is_some() {
            return Some(id);
        }
        let space = record.space_id.clone().filter(|space| self.spaces.iter().any(|known| known.id == *space))?;
        let placement = record.placement;
        let folder =
            record.pinned_folder_id.clone().filter(|folder| self.folders.iter().any(|known| known.id == *folder));
        let mut record = record;
        record.pinned_folder_id = folder.clone();
        self.tabs.push(Tab { record, loading: false, can_go_back: false, can_go_forward: false });
        let mut container = closed.place.container.clone();
        if container.folder_id.is_some() && folder.is_none() {
            container.folder_id = None;
        }
        let before = closed.place.before.clone().filter(|item| self.tree().items(container.clone()).contains(item));
        self.drop_tab(&id, container, before, space.clone(), placement, folder);
        if closed.place.shown {
            if self.selected_space != space {
                self.select_space(&space);
            }
            self.select_tab(&id);
        }
        Some(id)
    }

    pub fn arrangement(&self) -> Arrangement {
        let mut containers: Vec<CoreArrangedContainer> = self
            .tree()
            .children()
            .into_iter()
            .filter(|children| !children.items.is_empty())
            .map(|children| CoreArrangedContainer { container: children.container, items: children.items })
            .collect();
        containers.sort_by(|left, right| container_key(&left.container).cmp(&container_key(&right.container)));
        Arrangement {
            containers,
            shown: self.shown.clone(),
            tab_titles: self
                .tabs
                .iter()
                .map(|tab| (tab.id().to_owned(), tab.record.user_title_override.clone()))
                .collect(),
            folder_titles: self.folders.iter().map(|folder| (folder.id.clone(), folder.title.clone())).collect(),
            space_titles: self.spaces.iter().map(|space| (space.id.clone(), space.title.clone())).collect(),
            space_order: self.spaces.iter().map(|space| space.id.clone()).collect(),
            split_groups: self.split_groups.clone().unwrap_or_default(),
        }
    }

    pub(crate) fn apply_arrangement_and_invert(
        &mut self,
        mut target: Box<Arrangement>,
        changed: Box<Arrangement>,
    ) -> UndoStep {
        self.apply_arrangement(&target, &changed);
        // The fallback shown after this step is the baseline for detecting a later user selection.
        target.shown.clone_from(&self.shown);
        UndoStep::Arrange { target: changed, changed: target }
    }

    /// Puts back what differs between `changed` and `target`, leaving later, unrelated edits alone.
    pub fn apply_arrangement(&mut self, target: &Arrangement, changed: &Arrangement) {
        // The Spaces' order.
        if target.space_order != changed.space_order {
            let order: Vec<String> = target
                .space_order
                .iter()
                .filter(|id| self.spaces.iter().any(|space| space.id == **id))
                .cloned()
                .collect();
            for (index, id) in order.iter().enumerate() {
                if self.spaces.iter().position(|space| space.id == *id) != Some(index) {
                    self.move_space(id, index);
                }
            }
        }
        // The rows the edit moved, each before the row that follows it in `target`, last first, so every anchor is
        // in place already.
        let moved: std::collections::HashSet<CoreSidebarItem> = moved_items(&target.containers, &changed.containers)
            .into_iter()
            .chain(moved_items(&changed.containers, &target.containers))
            .collect();
        if !moved.is_empty() {
            for arranged in &target.containers {
                for (index, item) in arranged.items.iter().enumerate().rev() {
                    if moved.contains(item) {
                        self.restore_position(item, &arranged.container, &arranged.items[index + 1..]);
                    }
                }
            }
            self.reconcile_shown_tabs(changed);
        }
        for (id, title) in &target.tab_titles {
            if changed.tab_titles.get(id) != Some(title)
                && let Some(tab) = self.tab_mut(id)
            {
                tab.record.user_title_override = title.clone();
            }
        }
        for (id, title) in &target.folder_titles {
            if changed.folder_titles.get(id).is_some_and(|changed| changed != title)
                && let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == *id)
            {
                folder.title = title.clone();
            }
        }
        for (id, title) in &target.space_titles {
            if changed.space_titles.get(id).is_some_and(|changed| changed != title)
                && let Some(space) = self.spaces.iter_mut().find(|space| space.id == *id)
            {
                space.title = title.clone();
            }
        }
        let current = self.split_groups.clone().unwrap_or_default();
        if let Some(groups) = restored_split_groups(&target.split_groups, &changed.split_groups, &current) {
            let present: std::collections::HashSet<&str> = self.tabs.iter().map(Tab::id).collect();
            let groups: Vec<CoreTabSplitGroup> = groups
                .into_iter()
                .filter(|group| group.tab_ids.iter().all(|id| present.contains(id.as_str())))
                .collect();
            self.split_groups = Some(groups);
        }
    }

    /// Undo and Redo move rows directly. A Space must not keep showing a page that moved to another profile.
    fn reconcile_shown_tabs(&mut self, changed: &Arrangement) {
        let moved: Vec<_> = self
            .shown
            .iter()
            .filter_map(|(space, id)| {
                let tab = self.tab(id)?;
                (!tab.is_favorite() && tab.space_id() != space)
                    .then(|| (space.clone(), tab.space_id().to_owned(), id.clone()))
            })
            .collect();
        if moved.is_empty() {
            return;
        }
        let tabs = self.tab_list();
        let unloaded: Vec<_> = self.unloaded.iter().cloned().collect();
        for (space, _, _) in &moved {
            self.shown.remove(space);
            if let Some(next) = tabs.space_shown_tab(space.clone(), None, unloaded.clone()) {
                self.shown.insert(space.clone(), next);
            }
        }
        for (_, destination, id) in moved {
            if self.unloaded.contains(&id) {
                continue;
            }
            // Undo Move returns a Split View to its focused pane unless the person has since selected
            // another tab there. Updating the Space's saved choice does not switch windows or Spaces.
            if self.shown.get(&destination) == changed.shown.get(&destination) && self.split_group_of(&id).is_some() {
                self.shown.insert(destination, id);
            } else {
                self.shown.entry(destination).or_insert(id);
            }
        }
    }

    /// Moves a row back into `container`, before the first of `following` still there.
    fn restore_position(
        &mut self,
        item: &CoreSidebarItem,
        container: &CoreSidebarContainer,
        following: &[CoreSidebarItem],
    ) {
        if container.space_id.as_ref().is_some_and(|space| !self.spaces.iter().any(|known| known.id == *space))
            || container.folder_id.as_ref().is_some_and(|folder| !self.folders.iter().any(|known| known.id == *folder))
        {
            return;
        }
        let tree = self.tree();
        let siblings = tree.items(container.clone());
        let anchor = following.iter().find(|candidate| *candidate != item && siblings.contains(candidate)).cloned();
        if let Some(position) = siblings.iter().position(|sibling| sibling == item)
            && siblings.get(position + 1) == anchor.as_ref()
        {
            return;
        }
        match item {
            CoreSidebarItem::Tab { id } => {
                let Some(tab) = self.tab(id) else { return };
                let placement = match container.section {
                    CoreSidebarSection::App => CoreTabPlacement::App,
                    CoreSidebarSection::SpacePinned => CoreTabPlacement::SpacePinned,
                    CoreSidebarSection::Temporary => CoreTabPlacement::Temporary,
                };
                let space = container.space_id.clone().unwrap_or_else(|| tab.space_id().to_owned());
                self.drop_tab(id, container.clone(), anchor, space, placement, container.folder_id.clone());
            }
            CoreSidebarItem::Folder { id } => self.drop_folder(id, container, anchor),
        }
    }

    /// Moves a folder, with everything in it, into `container` before `before`, as the core plans the drop.
    fn drop_folder(&mut self, folder_id: &str, container: &CoreSidebarContainer, before: Option<CoreSidebarItem>) {
        let drop = openarc_core::sidebar::CoreSidebarDrop {
            primary: CoreSidebarItem::Folder { id: folder_id.to_owned() },
            tab_ids: self.folder_tabs(folder_id),
            container: container.clone(),
            before_item: before,
        };
        let Some(plan) = sidebar_move_plan(self.layout(), drop, None, false) else { return };
        self.note_sync_move(openarc_core::sync::model::CoreSyncEntityType::Folder, folder_id);
        let planned: HashMap<String, CoreSidebarTab> = plan.tabs.into_iter().map(|tab| (tab.id.clone(), tab)).collect();
        for tab in &mut self.tabs {
            if let Some(planned) = planned.get(tab.id()) {
                tab.record.space_id = Some(planned.space_id.clone());
                tab.record.placement = planned.placement;
                tab.record.pinned_folder_id = planned.pinned_folder_id.clone();
                tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        for planned in plan.folders {
            if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == planned.id) {
                folder.space_id = planned.space_id;
                folder.parent_folder_id = planned.parent_folder_id;
                folder.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
    }
}

/// The person's edits, each recorded for Undo under the Mac app's name for it.
impl Session {
    pub fn open_tab(&mut self, url: &str) -> TabId {
        let mut id = String::new();
        self.creating(NEW_TAB, |session| {
            id = session.open_tab_now(url);
            Some(id.clone())
        });
        id
    }

    pub fn open_tab_at_top(&mut self, url: &str) -> TabId {
        let mut id = String::new();
        self.creating(NEW_TAB, |session| {
            id = session.open_tab_at_top_now(url);
            Some(id.clone())
        });
        id
    }

    pub fn open_pinned_tab_last(&mut self, url: &str) -> TabId {
        let mut id = String::new();
        self.creating(NEW_TAB, |session| {
            id = session.open_pinned_tab_last_now(url);
            Some(id.clone())
        });
        id
    }

    pub fn open_background_tab(&mut self, url: &str) -> TabId {
        let mut id = String::new();
        self.creating(NEW_TAB, |session| {
            id = session.open_background_tab_now(url);
            Some(id.clone())
        });
        id
    }

    pub fn duplicate_tab(&mut self, id: &str) -> Option<TabId> {
        self.creating(NEW_TAB, |session| session.duplicate_tab_now(id))
    }

    pub fn set_space_title(&mut self, space_id: &str, title: &str) -> bool {
        self.recording(RENAME, |session| session.set_space_title_now(space_id, title))
    }

    pub fn set_folder_title(&mut self, folder_id: &str, title: &str) -> bool {
        self.recording(RENAME, |session| session.set_folder_title_now(folder_id, title))
    }

    pub fn set_user_title(&mut self, id: &str, title: &str) -> bool {
        self.recording(RENAME, |session| session.set_user_title_now(id, title))
    }

    pub fn move_space(&mut self, id: &str, index: usize) -> bool {
        self.recording(MOVE, |session| session.move_space_now(id, index))
    }

    pub fn move_folder_to_space(&mut self, folder_id: &str, space_id: &str) -> bool {
        self.recording(MOVE, |session| session.move_folder_to_space_now(folder_id, space_id))
    }

    pub fn move_tab_before(&mut self, dragged: &str, target: &str) -> bool {
        self.recording(MOVE, |session| session.move_tab_before_now(dragged, target))
    }

    pub fn drop_tab_into(
        &mut self,
        dragged: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        self.recording(MOVE, |session| session.drop_tab_into_now(dragged, container, before))
    }

    pub fn drop_folder_into(
        &mut self,
        folder: &str,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        self.recording(MOVE, |session| session.drop_folder_into_now(folder, container, before))
    }

    pub fn move_tab_to_space(&mut self, id: &str, space_id: &str) -> bool {
        self.recording(MOVE, |session| session.move_tab_to_space_now(id, space_id))
    }

    pub fn move_tab_to_top(&mut self, id: &str, container: CoreSidebarContainer) -> bool {
        self.recording(MOVE, |session| session.move_tab_to_top_now(id, container))
    }

    pub fn pin(&mut self, id: &str) -> bool {
        self.recording(PIN_TAB, |session| session.pin_now(id))
    }

    pub fn unpin(&mut self, id: &str) -> bool {
        self.recording(UNPIN_TAB, |session| session.unpin_now(id))
    }

    pub fn create_folder(&mut self, tab_ids: &[TabId]) -> Option<String> {
        self.recording(NEW_FOLDER, |session| session.create_folder_now(tab_ids))
    }

    pub fn open_in_split_at(
        &mut self,
        tab_id: &str,
        anchor_id: &str,
        insertion: super::SplitInsertion,
        orientation: CoreTabSplitOrientation,
    ) -> Option<TabId> {
        self.recording(SPLIT_VIEW, |session| session.open_in_split_at_now(tab_id, anchor_id, insertion, orientation))
    }

    pub fn replace_split_pane(&mut self, anchor_id: &str, tab_id: &str) -> bool {
        self.recording(SPLIT_VIEW, |session| session.replace_split_pane_now(anchor_id, tab_id))
    }

    pub fn separate_tab(&mut self, tab_id: &str) -> bool {
        self.recording(SEPARATE_TAB, |session| session.separate_tab_now(tab_id))
    }

    pub fn separate_group(&mut self, group_id: &str) -> bool {
        self.recording(SEPARATE_ALL, |session| session.separate_group_now(group_id))
    }

    pub fn set_split_orientation(&mut self, group_id: &str, orientation: CoreTabSplitOrientation) -> bool {
        self.recording(SPLIT_VIEW, |session| session.set_split_orientation_now(group_id, orientation))
    }

    pub fn set_split_title(&mut self, group_id: &str, title: Option<&str>) -> bool {
        self.recording(RENAME, |session| session.set_split_title_now(group_id, title))
    }

    pub fn move_split_to_space(&mut self, tab_id: &str, space_id: &str) -> bool {
        self.recording(MOVE, |session| session.move_split_to_space_now(tab_id, space_id))
    }
}

/// An order for containers, so two arrangements compare alike.
pub(super) fn container_key(container: &CoreSidebarContainer) -> (u8, String, String) {
    let section = match container.section {
        CoreSidebarSection::App => 0,
        CoreSidebarSection::SpacePinned => 1,
        CoreSidebarSection::Temporary => 2,
    };
    (section, container.space_id.clone().unwrap_or_default(), container.folder_id.clone().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut session = Session::new(None);
        for url in ["https://a.example/", "https://b.example/", "https://c.example/"] {
            session.open_page_tab(url, true);
        }
        session
    }

    fn order(session: &Session) -> Vec<String> {
        session.selected_rows().temporary.iter().map(|id| session.tab(id).unwrap().url().to_owned()).collect()
    }

    use openarc_core::sync::model::CoreSessionSnapshot;

    /// A store that refuses to archive, or takes everything and counts.
    struct Store {
        refuses: bool,
        archived: std::cell::Cell<usize>,
    }

    impl crate::session::SessionStorage for Store {
        fn load(&self) -> anyhow::Result<Option<CoreSessionSnapshot>> {
            Ok(None)
        }

        fn save(&self, _: CoreSessionSnapshot) -> anyhow::Result<()> {
            Ok(())
        }

        fn archive(
            &self,
            _: CoreSessionSnapshot,
            _: openarc_core::sync::model::CoreTabArchiveEntry,
        ) -> anyhow::Result<()> {
            if self.refuses {
                anyhow::bail!("the store refuses");
            }
            self.archived.set(self.archived.get() + 1);
            Ok(())
        }
    }

    fn close(session: &mut Session, store: &Store, by_person: bool) -> (TabId, anyhow::Result<String>) {
        let id = session.selected_rows().temporary[1].clone();
        let (record, place) = (session.tab_record(&id).unwrap(), session.place_of(&id));
        assert!(place.is_some());
        assert!(session.close_tab(&id));
        (id.clone(), session.archive_closed(store, record, "B".to_owned(), place, by_person))
    }

    #[test]
    fn a_close_the_store_refuses_puts_the_tab_back_in_its_row_without_undo() {
        let mut session = session();
        let before = order(&session);
        let store = Store { refuses: true, archived: Default::default() };
        let (id, archived) = close(&mut session, &store, true);
        assert!(archived.is_err());
        assert!(session.tab(&id).is_some());
        assert_eq!(order(&session), before);
        assert!(session.undo_name(false).is_none());
        // Putting it back is no move of the person's to tell sync about.
        assert!(session.sync_moves().is_none());
    }

    #[test]
    fn a_closed_tab_has_undo_only_when_the_person_closed_it() {
        for by_person in [true, false] {
            let mut session = session();
            let store = Store { refuses: false, archived: Default::default() };
            let (id, archived) = close(&mut session, &store, by_person);
            assert!(archived.is_ok() && store.archived.get() == 1);
            assert!(session.tab(&id).is_none());
            assert_eq!(session.undo_name(false).is_some(), by_person);
        }
    }

    #[test]
    fn undoing_a_removed_tab_brings_it_back_in_place_under_a_new_identity() {
        let mut session = session();
        let before = order(&session);
        let id = session.selected_rows().temporary[1].clone();
        assert!(session.remove_tab_with_undo(&id));
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Reopen(closed) = entry.step.clone() else { panic!("{:?}", entry.step) };
        let restored = session.reopen_closed(None, &closed).unwrap().unwrap();
        assert_ne!(restored, id);
        assert!(session.tab(&id).is_none());
        assert_eq!(order(&session), before);
    }

    #[test]
    fn redoing_a_split_move_distinguishes_fallback_from_a_later_choice() {
        for reselect in [false, true] {
            let mut session = super::super::tests::sample();
            session.select_tab("d");
            let other = session.open_page_tab("https://other.example/", true);
            session.select_tab("b");
            session.open_in_split("c", "b").unwrap();
            session.select_tab("c");
            assert!(session.move_split_to_space("b", "home"));
            session.select_space("home");
            assert_eq!(session.shown_tab().unwrap().id(), "c");

            let undo = session.take_undo(false).unwrap();
            let UndoStep::Arrange { target, changed } = undo.step.clone() else { panic!() };
            let inverse = session.apply_arrangement_and_invert(target, changed);
            session.finish_undo(false, &undo, Some(inverse));
            assert_eq!(session.shown_tab().unwrap().id(), "d");
            if reselect {
                session.select_tab(&other);
            }
            session.select_space("work");
            let redo = session.take_undo(true).unwrap();
            let UndoStep::Arrange { target, changed } = redo.step.clone() else { panic!() };
            let inverse = session.apply_arrangement_and_invert(target, changed);
            session.finish_undo(true, &redo, Some(inverse));
            assert_eq!(session.selected_space().id, "work");
            assert_eq!(session.split_group_of("b").unwrap().focused_tab_id.as_deref(), Some("c"));
            session.select_space("home");
            let expected = if reselect { other.as_str() } else { "c" };
            assert_eq!(session.shown_tab().unwrap().id(), expected, "reselect={reselect}");
        }
    }

    #[test]
    fn undo_moves_the_tab_back_before_removing_the_new_space() {
        let mut session = session();
        let previous = session.selected_space().id.clone();
        let tab = session.selected_rows().temporary[0].clone();
        let space = session.create_space("Work", None, None).unwrap();
        session.record_space_created(&space, &previous);
        assert!(session.move_tab_to_space(&tab, &space));
        assert_eq!(session.undo_name(false), Some(MOVE));
        assert!(!session.undo_space_creation(&space, &previous));
        assert_eq!(session.tab(&tab).unwrap().space_id(), space);
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = &entry.step else { panic!("expected tab move") };
        session.apply_arrangement(target, changed);
        session.finish_undo(false, &entry, None);
        assert_eq!(session.tab(&tab).unwrap().space_id(), previous);
        assert!(session.shown_tab().is_none());
        assert_eq!(session.undo_name(false), Some(NEW_SPACE));
        let entry = session.take_undo(false).unwrap();
        let UndoStep::RemoveEmptySpace { space, previous } = &entry.step else { panic!("expected new space") };
        assert!(session.undo_space_creation(space, previous));
        assert_eq!(&session.selected_space().id, previous);
        assert!(!session.spaces.iter().any(|candidate| candidate.id == *space));
        session.finish_undo(false, &entry, None);
    }

    #[test]
    fn undo_move_to_new_profile_leaves_no_page_in_the_empty_space() {
        let mut session = Session::new(None);
        let original = session.selected_space().id.clone();
        let tab = session.open_page_tab("https://a.example/", true);
        let space = session.create_space("Work", None, None).unwrap();
        session.set_space_profile(&space, "Other");
        session.record_space_created(&space, &original);
        assert!(session.move_tab_to_space(&tab, &space));
        assert_eq!(session.shown_tab().unwrap().id(), tab);
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = entry.step.clone() else { panic!() };
        session.apply_arrangement(&target, &changed);
        assert!(session.shown_tab().is_none());
        assert_eq!(session.shown_page_profile(), "Other");
        session.finish_undo(false, &entry, Some(UndoStep::Arrange { target: changed, changed: target }));
        session.select_space(&original);
        assert_eq!(session.shown_tab().unwrap().id(), tab);
        let redo = session.take_undo(true).unwrap();
        let UndoStep::Arrange { target, changed } = &redo.step else { panic!() };
        session.apply_arrangement(target, changed);
        session.finish_undo(true, &redo, None);
        assert!(session.shown_tab().is_none());
        session.select_space(&space);
        assert_eq!(session.shown_tab().unwrap().id(), tab);
    }

    #[test]
    fn undo_new_space_keeps_a_folder_created_outside_undo() {
        let mut session = session();
        let previous = session.selected_space().id.clone();
        let space = session.create_space("Work", None, None).unwrap();
        let folder = session.create_empty_folder(&space);
        assert!(!session.undo_space_creation(&space, &previous));
        assert_eq!(session.selected_space().id, space);
        assert!(session.folders.iter().any(|item| item.id == folder));
    }

    #[test]
    fn a_move_undoes_and_redoes() {
        let mut session = session();
        let rows = session.selected_rows().temporary;
        assert!(session.move_tab_before(&rows[2], &rows[0]));
        assert_eq!(session.undo_name(false), Some(MOVE));
        assert_eq!(order(&session), ["https://c.example/", "https://a.example/", "https://b.example/"]);

        let entry = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = entry.step.clone() else { panic!("not an arrangement") };
        session.apply_arrangement(&target, &changed);
        session.finish_undo(false, &entry, Some(UndoStep::Arrange { target: changed, changed: target }));
        assert_eq!(order(&session), ["https://a.example/", "https://b.example/", "https://c.example/"]);
        assert_eq!(session.undo_name(true), Some(MOVE));
        assert_eq!(session.undo_name(false), None);

        let entry = session.take_undo(true).unwrap();
        let UndoStep::Arrange { target, changed } = entry.step.clone() else { panic!("not an arrangement") };
        session.apply_arrangement(&target, &changed);
        session.finish_undo(true, &entry, None);
        assert_eq!(order(&session), ["https://c.example/", "https://a.example/", "https://b.example/"]);
    }

    #[test]
    fn a_rename_and_a_pin_put_back_only_their_own_change() {
        let mut session = session();
        let rows = session.selected_rows().temporary;
        assert!(session.set_user_title(&rows[0], "Mine"));
        assert_eq!(session.undo_name(false), Some(RENAME));
        assert!(session.pin(&rows[1]));
        assert_eq!(session.undo_name(false), Some(PIN_TAB));

        // Undo the rename, after the pin: the pin stays.
        let pin = session.take_undo(false).unwrap();
        let rename = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = rename.step.clone() else { panic!() };
        session.apply_arrangement(&target, &changed);
        assert_eq!(session.tab(&rows[0]).unwrap().record.user_title_override, None);
        assert!(session.tab(&rows[1]).unwrap().is_pinned());
        let UndoStep::Arrange { target, changed } = pin.step.clone() else { panic!() };
        session.apply_arrangement(&target, &changed);
        assert!(!session.tab(&rows[1]).unwrap().is_pinned());
        assert_eq!(order(&session), ["https://a.example/", "https://b.example/", "https://c.example/"]);
    }

    #[test]
    fn undo_reopens_the_panel_once_before_an_older_close_without_creating_a_tab() {
        let mut session = session();
        let tab = session.selected_rows().temporary[0].clone();
        let record = session.tab_record(&tab).unwrap();
        let place = session.place_of(&tab).unwrap();
        session.close_tab(&tab);
        session.record_closed(record, place, Some("older".into()));
        let original = order(&session);
        assert!(!session.small_window_closed_last());
        session.record_small_window_closed("panel".into(), "Profile 1".into());
        assert!(session.small_window_closed_last());
        assert_eq!(session.undo_name(false), Some(PEEK_CLOSE));
        let entry = session.take_undo(false).unwrap();
        assert!(matches!(&entry.step, UndoStep::ReopenSmallWindow { archive_id, profile }
            if archive_id == "panel" && profile == "Profile 1"));
        session.finish_undo(false, &entry, None);
        assert_eq!(order(&session), original);
        assert_eq!(session.undo_name(false), Some(ARCHIVE_TAB));
        assert!(!session.small_window_closed_last());
        assert_eq!(session.undo_name(true), None);
    }

    #[test]
    fn a_new_tab_closes_again_and_a_closed_tab_comes_back_in_its_place() {
        let mut session = session();
        let tab = session.creating(NEW_TAB, |session| Some(session.open_tab("https://d.example/"))).unwrap();
        assert_eq!(session.undo_name(false), Some(NEW_TAB));
        let entry = session.take_undo(false).unwrap();
        assert!(matches!(&entry.step, UndoStep::Close { tab: closed, archives: false } if *closed == tab));
        session.finish_undo(false, &entry, None);

        let rows = session.selected_rows().temporary;
        let middle = rows[1].clone();
        let record = session.tab_record(&middle).unwrap();
        let place = session.place_of(&middle).unwrap();
        session.close_tab(&middle);
        session.record_closed(record, place, Some("archived".into()));
        assert_eq!(session.undo_name(false), Some(ARCHIVE_TAB));
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Reopen(closed) = entry.step.clone() else { panic!() };
        assert_eq!(closed.archive_id.as_deref(), Some("archived"));
        assert_eq!(session.reopen(&closed).as_deref(), Some(middle.as_str()));
        assert_eq!(session.selected_rows().temporary, rows);
    }

    #[test]
    fn archive_button_expires_after_another_close_or_profile_change() {
        let mut first = session();
        let ids = first.selected_rows().temporary;
        assert!(first.remove_tab_with_undo(&ids[0]));
        let token = first.archive_undo_token().unwrap();
        assert!(first.remove_tab_with_undo(&ids[1]));
        assert_ne!(token, first.archive_undo_token().unwrap());
        let step = first.take_undo(false).unwrap();
        assert_eq!(first.archive_undo_token(), None);
        first.finish_undo(false, &step, None);
        assert_ne!(token, first.archive_undo_token().unwrap());

        let mut other = session();
        let id = other.selected_rows().temporary[0].clone();
        assert!(other.remove_tab_with_undo(&id));
        assert_ne!(token, other.archive_undo_token().unwrap());
    }

    #[test]
    fn clearing_and_restoring_tabs_preserves_order_with_new_ids() {
        let mut session = session();
        let original = order(&session);
        let selected = session.shown_tab().unwrap().id().to_owned();
        session.begin_undo_batch(CLEAR);
        for id in session.selected_rows().temporary {
            if id == selected {
                continue;
            }
            let record = session.tab_record(&id).unwrap();
            let place = session.place_of(&id).unwrap();
            session.close_tab(&id);
            session.record_closed(record, place, Some(id));
        }
        session.end_undo_batch();
        let mut step = session.take_undo(false).unwrap().step;
        for redo in [false, true, false] {
            let UndoStep::Steps(steps) = step else { panic!() };
            step = UndoStep::perform_batch(steps, |step| match step {
                UndoStep::Reopen(mut closed) => {
                    closed.record.id = Some(super::super::new_id());
                    let tab = session.reopen(&closed)?;
                    Some(UndoStep::Close { tab, archives: true })
                }
                UndoStep::Close { tab, .. } => {
                    let record = session.tab_record(&tab)?;
                    let place = session.place_of(&tab)?;
                    session.close_tab(&tab);
                    Some(UndoStep::Reopen(ClosedTab { record, place, archive_id: Some(tab) }))
                }
                _ => panic!(),
            })
            .unwrap();
            assert_eq!(session.shown_tab().unwrap().id(), selected);
            if redo {
                assert_eq!(order(&session).len(), 1);
            } else {
                assert_eq!(order(&session), original);
            }
        }
    }

    #[test]
    fn closes_in_a_batch_are_one_step() {
        let mut session = session();
        session.begin_undo_batch(CLEAR);
        for id in session.selected_rows().temporary {
            let record = session.tab_record(&id).unwrap();
            let place = session.place_of(&id).unwrap();
            session.close_tab(&id);
            session.record_closed(record, place, None);
        }
        session.end_undo_batch();
        assert_eq!(session.undo_name(false), Some(CLEAR));
        let entry = session.take_undo(false).unwrap();
        assert!(matches!(&entry.step, UndoStep::Steps(parts) if parts.len() == 3));
        assert_eq!(session.undo_name(false), None);
    }
}

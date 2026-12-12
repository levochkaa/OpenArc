//! The local tab archive's records: an entry's rules and the digest its receipt keeps, and the rules of
//! Split View groups.

use std::collections::HashSet;

use sha2::{Digest, Sha256};

use super::codec;
use super::json::Format;
use super::model::*;
use super::text::same;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidEntry;

pub fn validate(entry: &CoreTabArchiveEntry) -> Result<(), InvalidEntry> {
    let tab_id = entry.tab.id.as_deref().unwrap_or_default();
    if entry.id.is_empty()
        || tab_id.is_empty()
        || entry.tab.placement != CoreTabPlacement::Temporary
        || entry.tab.url_string.is_empty()
        || !entry.archived_at.is_finite()
    {
        return Err(InvalidEntry);
    }
    Ok(())
}

/// SHA-256 of the entry as `JSONEncoder` with `[.sortedKeys, .withoutEscapingSlashes]` writes it. Stored
/// receipts hold these digests, so the bytes must stay Swift's.
pub fn fingerprint(entry: &CoreTabArchiveEntry) -> Result<[u8; 32], InvalidEntry> {
    let bytes = codec::archive_entry(entry).write(Format::SORTED_UNESCAPED).map_err(|_| InvalidEntry)?;
    Ok(Sha256::digest(bytes).into())
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Pane fractions must name every pane, be finite and positive, and sum to 1.
pub fn valid_fractions(fractions: Option<Vec<f64>>, count: usize) -> Option<Vec<f64>> {
    let fractions = fractions?;
    if fractions.len() != count
        || count <= 1
        || !fractions.iter().all(|fraction| fraction.is_finite() && *fraction > 0.0)
    {
        return None;
    }
    let total: f64 = fractions.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    Some(fractions.iter().map(|fraction| fraction / total).collect())
}

/// A group as its initializer keeps it: valid fractions, and a focused tab that is a member.
pub fn normalized_group(group: CoreTabSplitGroup) -> CoreTabSplitGroup {
    let fractions = valid_fractions(group.fractions, group.tab_ids.len());
    let focused_tab_id = group.focused_tab_id.filter(|focused| group.tab_ids.iter().any(|id| same(id, focused)));
    CoreTabSplitGroup { fractions, focused_tab_id, ..group }
}

/// The group with only members still present, or `None` below two panes.
pub fn keeping(group: &CoreTabSplitGroup, existing: &HashSet<String>) -> Option<CoreTabSplitGroup> {
    let mut seen = HashSet::new();
    let members: Vec<String> =
        group.tab_ids.iter().filter(|id| existing.contains(*id) && seen.insert((*id).clone())).cloned().collect();
    if members.len() < 2 {
        return None;
    }
    if members == group.tab_ids {
        return Some(group.clone());
    }
    Some(normalized_group(CoreTabSplitGroup {
        id: group.id.clone(),
        tab_ids: members,
        orientation: group.orientation,
        fractions: None,
        focused_tab_id: group.focused_tab_id.clone(),
        title: group.title.clone(),
        system_image_name: group.system_image_name.clone(),
    }))
}

/// The Archive entry for a small window's page as the window closes: a Today tab of `space_id` with the page's address
/// and title, as if it had been one. `None` for a page with nothing to bring back (blank, an internal page, a sign-in
/// left half done is the caller's to leave out).
#[uniffi::export(name = "core_small_window_archive_entry")]
pub fn small_window_archive_entry(
    entry_id: String,
    tab_id: String,
    url: String,
    title: Option<String>,
    space_id: Option<String>,
    archived_at: f64,
) -> Option<CoreTabArchiveEntry> {
    let lowered = url.to_ascii_lowercase();
    if url.trim().is_empty() || !(lowered.starts_with("http://") || lowered.starts_with("https://")) {
        return None;
    }
    let title = title.map(|title| title.trim().to_owned()).filter(|title| !title.is_empty());
    let entry = CoreTabArchiveEntry {
        id: entry_id,
        tab: CoreTabSnapshot {
            id: Some(tab_id),
            url_string: url,
            pinned_url_string: None,
            user_title_override: None,
            placement: CoreTabPlacement::Temporary,
            space_id,
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(archived_at),
            page_title: title.clone(),
            system_image_name: None,
        },
        archived_at,
        title,
    };
    validate(&entry).is_ok().then_some(entry)
}

#[uniffi::export(name = "core_tab_archive_entry_is_valid")]
pub fn tab_archive_entry_is_valid(entry: CoreTabArchiveEntry) -> bool {
    validate(&entry).is_ok()
}

/// Valid pane fractions, scaled to sum to 1, or `None`.
#[uniffi::export(name = "core_tab_split_valid_fractions")]
pub fn tab_split_valid_fractions(fractions: Option<Vec<f64>>, count: u32) -> Option<Vec<f64>> {
    valid_fractions(fractions, count as usize)
}

/// Foundation's case- and diacritic-insensitive folding of archive search text.
#[uniffi::export(name = "core_fold_search")]
pub fn core_fold_search(text: String) -> String {
    super::text::fold_search(&text)
}

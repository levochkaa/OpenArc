//! How a window takes in the session another device or window wrote: which of its tabs close, which tabs it
//! still creates and which it creates now, and the order its tabs end in. The platform closes, creates and
//! navigates engine tabs as the plan says and applies each remote tab's fields.

use std::collections::{HashMap, HashSet};

use crate::sync::model::CoreTabPlacement;

/// A tab of the remote session.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreProjectionRemoteTab {
    pub sync_id: Option<String>,
    pub placement: CoreTabPlacement,
    pub url_string: String,
}

/// A tab of this window.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreProjectionLocalTab {
    pub sync_id: String,
    pub placement: CoreTabPlacement,
    /// A pinned or app tab whose page this window closed: it reopens when its placement changes.
    pub closed_page: bool,
}

/// An engine tab this window is creating for an earlier remote tab.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreProjectionPending {
    pub engine_id: String,
    pub sync_id: Option<String>,
    pub url_string: String,
}

/// What becomes of a pending creation.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreProjectionPendingUpdate {
    pub engine_id: String,
    /// The remote tab it now stands for; `None` closes it, as the remote session no longer has it.
    pub replacement: Option<u32>,
    /// The remote tab moved to another page.
    pub navigates: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreProjectionPlan {
    /// The remote tabs that count, in order: those with an identity, each identity once.
    pub remote: Vec<u32>,
    pub pending: Vec<CoreProjectionPendingUpdate>,
    /// This window's tabs to close, as positions in its list.
    pub close: Vec<u32>,
    /// The remote tabs to create now, which this window neither keeps nor is creating. A tab that does not
    /// close stays, and the platform leaves out the remote tab it stands for.
    pub create: Vec<u32>,
}

/// The first remote tab of each identity, in order.
fn identified(remote: &[CoreProjectionRemoteTab]) -> Vec<u32> {
    let mut seen = HashSet::new();
    (0..remote.len() as u32)
        .filter(|&index| remote[index as usize].sync_id.as_deref().is_some_and(|id| !id.is_empty() && seen.insert(id)))
        .collect()
}

/// The closes, the creations and the pending creations' fate for a remote session.
#[uniffi::export(name = "core_remote_projection_plan")]
pub fn remote_projection_plan(
    remote: Vec<CoreProjectionRemoteTab>,
    local: Vec<CoreProjectionLocalTab>,
    pending: Vec<CoreProjectionPending>,
) -> CoreProjectionPlan {
    let kept = identified(&remote);
    let by_id: HashMap<&str, u32> =
        kept.iter().filter_map(|&index| Some((remote[index as usize].sync_id.as_deref()?, index))).collect();
    let pending: Vec<CoreProjectionPendingUpdate> = pending
        .into_iter()
        .map(|binding| {
            let replacement = by_id.get(binding.sync_id.as_deref().unwrap_or_default()).copied();
            let navigates = replacement.is_some_and(|index| remote[index as usize].url_string != binding.url_string);
            CoreProjectionPendingUpdate { engine_id: binding.engine_id, replacement, navigates }
        })
        .collect();
    let close: Vec<u32> = (0..local.len() as u32)
        .filter(|&position| {
            let tab = &local[position as usize];
            match by_id.get(tab.sync_id.as_str()) {
                None => true,
                Some(&index) => tab.closed_page && remote[index as usize].placement != tab.placement,
            }
        })
        .collect::<Vec<u32>>();
    let mut closing = close.iter().peekable();
    let mut taken: HashSet<&str> = HashSet::new();
    for (position, tab) in local.iter().enumerate() {
        if closing.next_if_eq(&&(position as u32)).is_none() {
            taken.insert(tab.sync_id.as_str());
        }
    }
    taken.extend(pending.iter().filter_map(|update| remote[update.replacement? as usize].sync_id.as_deref()));
    let create = kept
        .iter()
        .copied()
        .filter(|&index| !taken.contains(remote[index as usize].sync_id.as_deref().unwrap_or_default()))
        .collect();
    CoreProjectionPlan { remote: kept, pending, close, create }
}

/// This window's tabs in the remote session's order; tabs it lacks keep their order after the rest. Returns
/// positions into `local`.
#[uniffi::export(name = "core_remote_projection_order")]
pub fn remote_projection_order(remote: Vec<Option<String>>, local: Vec<String>) -> Vec<u32> {
    let mut order = HashMap::new();
    for (index, id) in remote.iter().enumerate() {
        if let Some(id) = id {
            order.entry(id.as_str()).or_insert(index);
        }
    }
    let mut positions: Vec<u32> = (0..local.len() as u32).collect();
    positions.sort_by_key(|&position| {
        order.get(local[position as usize].as_str()).copied().unwrap_or(remote.len() + position as usize)
    });
    positions
}

/// Where pending creations go in the session this window writes: each before its next remote sibling the
/// session has, else last. Returns `(pending index, insertion position)` pairs, applied in order.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreProjectionInsertion {
    pub pending: u32,
    pub position: u32,
}

#[uniffi::export(name = "core_remote_projection_insertions")]
pub fn remote_projection_insertions(
    current: Vec<Option<String>>,
    remote: Vec<Option<String>>,
    pending: Vec<String>,
) -> Vec<CoreProjectionInsertion> {
    let pending_index: HashMap<&str, u32> =
        pending.iter().enumerate().map(|(index, id)| (id.as_str(), index as u32)).collect();
    let mut merged: Vec<Option<&str>> = current.iter().map(Option::as_deref).collect();
    let mut insertions = Vec::new();
    for index in (0..remote.len()).rev() {
        let Some(id) = remote[index].as_deref() else { continue };
        let Some(&pending) = pending_index.get(id) else { continue };
        let position = remote[index + 1..]
            .iter()
            .flatten()
            .find_map(|next| merged.iter().position(|tab| *tab == Some(next.as_str())))
            .unwrap_or(merged.len());
        merged.insert(position, Some(id));
        insertions.push(CoreProjectionInsertion { pending, position: position as u32 });
    }
    insertions
}

#[cfg(test)]
mod fixture_tests;

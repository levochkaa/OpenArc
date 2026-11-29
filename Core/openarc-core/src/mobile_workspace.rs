//! The order a phone window's switcher lists its tabs in.

use std::cmp::Ordering;
use std::collections::HashMap;

/// A tab the switcher may list.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSwitcherTab {
    pub id: String,
    /// Not pinned and not an app tab.
    pub temporary: bool,
    /// A saved tab this window has not loaded.
    pub unloaded: bool,
    /// Seconds since 1970 the tab was last used, 0 when the profile has no record.
    pub activity: f64,
}

/// The switcher's tabs, the oldest first, as positions in `tabs`: the ones this window showed, by last
/// selection, after them the rest by activity and then by their order. Pinned and app tabs come only when this
/// window showed and loaded them. `recent` lists the shown tabs, the latest first.
#[uniffi::export(name = "core_mobile_switcher_order")]
pub fn mobile_switcher_order(tabs: Vec<CoreSwitcherTab>, recent: Vec<String>) -> Vec<u32> {
    let mut rank = HashMap::new();
    for (index, id) in recent.iter().enumerate() {
        rank.entry(id.as_str()).or_insert(index);
    }
    let mut order = HashMap::new();
    for (index, tab) in tabs.iter().enumerate() {
        order.entry(tab.id.as_str()).or_insert(index);
    }
    let mut listed: Vec<u32> = (0..tabs.len() as u32)
        .filter(|&index| {
            let tab = &tabs[index as usize];
            tab.temporary || (rank.contains_key(tab.id.as_str()) && !tab.unloaded)
        })
        .collect();
    listed.sort_by(|&lhs, &rhs| {
        let (lhs, rhs) = (&tabs[lhs as usize], &tabs[rhs as usize]);
        match (rank.get(lhs.id.as_str()), rank.get(rhs.id.as_str())) {
            (Some(left), Some(right)) => right.cmp(left),
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (None, None) => {
                if lhs.activity == rhs.activity {
                    order[lhs.id.as_str()].cmp(&order[rhs.id.as_str()])
                } else {
                    lhs.activity.partial_cmp(&rhs.activity).unwrap_or(Ordering::Equal)
                }
            }
        }
    });
    listed
}

#[cfg(test)]
mod fixture_tests;

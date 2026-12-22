//! Each installation publishes a read-only view of its local list. The v7 entity ID carries
//! the installation UUID and model, so every client can group a cached baseline without a
//! device directory. Local IDs stay unchanged (including scene selections after an upgrade).

use super::*;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreMobileTabDevice {
    pub id: String,
    pub model: String,
}

impl CoreMobileTabDevice {
    fn prefix(&self) -> String {
        format!("m1:{}:{}:", self.id, self.model)
    }
}

fn device(id: &str) -> Option<CoreMobileTabDevice> {
    let mut parts = id.strip_prefix("m1:")?.splitn(3, ':');
    let id = parts.next()?;
    let model = parts.next()?;
    if !uuid::is_valid(id) || model.is_empty() || model.len() > 32 || parts.next()?.is_empty() {
        return None;
    }
    Some(CoreMobileTabDevice { id: id.to_owned(), model: model.to_owned() })
}

/// Older versions could have imported another installation's published rows into the local list.
#[uniffi::export(name = "core_mobile_local_tabs")]
pub fn local_tabs(mut tabs: Vec<CoreSyncMobileTabEntry>) -> Vec<CoreSyncMobileTabEntry> {
    tabs.retain(|tab| device(&tab.id).is_none());
    tabs
}

#[derive(uniffi::Record)]
pub struct CoreMobileTabPublication {
    pub entries: Vec<CoreSyncMobileTabEntry>,
    pub operations: Vec<CoreSyncMobileTabOperation>,
}

/// Compare against the baseline *including* queued writes. This also catches a change saved
/// just before termination, a close while sync was suspended, and the first upgrade on v7.
#[uniffi::export(name = "core_mobile_tab_publication")]
pub fn publication(
    device: CoreMobileTabDevice,
    tabs: Vec<CoreSyncMobileTabEntry>,
    state: Option<CoreSyncMobileTabState>,
) -> CoreMobileTabPublication {
    let prefix = device.prefix();
    let mut state = state.unwrap_or_default();
    let deleted: HashSet<_> = state.deleted.into_iter().collect();
    let mut entries = Vec::new();
    let mut operations = Vec::new();
    for mut tab in tabs.into_iter().filter(|tab| record_is_syncable(&tab.record)) {
        // Bound the wire ID even for a long legacy ID. A permanent tombstone (e.g. from
        // an old client) requires a fresh identity, never a resurrection.
        let key = crate::base64::encode_url_safe(&Sha256::digest(tab.id.as_bytes()));
        tab.id = format!("{prefix}{key}");
        let mut generation = 0;
        while deleted.contains(&tab.id) {
            generation += 1;
            tab.id = format!("{prefix}{key}:{generation}");
        }
        let remote = state.live.remove(&tab.id);
        if let Some(record) = &remote {
            tab.record.last_activity_at = latest(record.last_activity_at, tab.record.last_activity_at);
        }
        if remote.as_ref() != Some(&tab.record) {
            operations.push(CoreSyncMobileTabOperation::Upsert { id: tab.id.clone(), record: tab.record.clone() });
        }
        entries.push(tab);
    }
    let mut closed: Vec<_> = state.live.into_keys().filter(|id| id.starts_with(&prefix)).collect();
    closed.sort();
    operations.extend(closed.into_iter().map(|id| CoreSyncMobileTabOperation::Delete { id }));
    CoreMobileTabPublication { entries, operations }
}

/// Keep the legacy list available until the account has published a per-device list.
/// Count tombstones too, so closing the last tab cannot bring back the old shared list.
#[uniffi::export(name = "core_mobile_tab_feed")]
pub fn feed(state: CoreSyncMobileTabState) -> Vec<CoreSyncMobileTabEntry> {
    let scoped = state.live.keys().chain(&state.deleted).any(|id| device(id).is_some());
    let mut tabs: Vec<_> = state
        .live
        .into_iter()
        .filter(|(id, _)| !scoped || device(id).is_some())
        .map(|(id, record)| CoreSyncMobileTabEntry { id, record })
        .collect();
    let used = |tab: &CoreSyncMobileTabEntry| tab.record.last_activity_at.unwrap_or(tab.record.created_at);
    tabs.sort_by(|left, right| used(right).total_cmp(&used(left)).then_with(|| left.id.cmp(&right.id)));
    tabs
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMobileTabGroup {
    pub id: String,
    pub name: Option<String>,
    pub tabs: Vec<CoreSyncMobileTabEntry>,
}

/// Groups and rows both follow last use. Number identical models in stable UUID order.
#[uniffi::export(name = "core_mobile_tab_groups")]
pub fn groups(tabs: Vec<CoreSyncMobileTabEntry>) -> Vec<CoreMobileTabGroup> {
    let mut groups: Vec<CoreMobileTabGroup> = Vec::new();
    let mut models: HashMap<String, Vec<String>> = HashMap::new();
    for tab in tabs {
        let (id, name) = match device(&tab.id) {
            Some(device) => (device.id, Some(model_name(&device.model))),
            None => (String::new(), None),
        };
        if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
            group.tabs.push(tab);
        } else {
            if let Some(name) = &name {
                models.entry(name.clone()).or_default().push(id.clone());
            }
            groups.push(CoreMobileTabGroup { id, name, tabs: vec![tab] });
        }
    }
    for ids in models.values_mut() {
        ids.sort();
    }
    for group in &mut groups {
        if let Some(name) = &group.name {
            let ids = &models[name];
            if ids.len() > 1
                && let Ok(index) = ids.binary_search(&group.id)
            {
                group.name = Some(format!("{name} ({})", index + 1));
            }
        }
    }
    groups
}

/// Android devices publish the name their maker gave them.
fn model_name(model: &str) -> String {
    let name = match model {
        "iPad11,3" | "iPad11,4" | "iPad13,1" | "iPad13,16" | "iPad13,17" | "iPad13,2" => "iPad Air",
        "iPad14,8" | "iPad14,9" | "iPad15,3" | "iPad15,4" | "iPad16,8" | "iPad16,9" => "iPad Air 11″",
        "iPad14,10" | "iPad14,11" | "iPad15,5" | "iPad15,6" | "iPad16,10" | "iPad16,11" => "iPad Air 13″",
        "iPad5,3" | "iPad5,4" => "iPad Air 2",
        "iPad13,10" | "iPad13,11" | "iPad13,4" | "iPad13,5" | "iPad13,6" | "iPad13,7" | "iPad13,8" | "iPad13,9"
        | "iPad14,3" | "iPad14,4" | "iPad14,5" | "iPad14,6" | "iPad6,3" | "iPad6,4" | "iPad6,7" | "iPad6,8"
        | "iPad7,1" | "iPad7,2" | "iPad7,3" | "iPad7,4" | "iPad8,1" | "iPad8,10" | "iPad8,11" | "iPad8,12"
        | "iPad8,2" | "iPad8,3" | "iPad8,4" | "iPad8,5" | "iPad8,6" | "iPad8,7" | "iPad8,8" | "iPad8,9" => "iPad Pro",
        "iPad16,3" | "iPad16,4" | "iPad17,1" | "iPad17,2" => "iPad Pro 11″",
        "iPad16,5" | "iPad16,6" | "iPad17,3" | "iPad17,4" => "iPad Pro 13″",
        "iPad11,1" | "iPad11,2" | "iPad14,1" | "iPad14,2" | "iPad16,1" | "iPad16,2" | "iPad19,1" | "iPad19,2" => {
            "iPad mini"
        }
        "iPad5,1" | "iPad5,2" => "iPad mini 4",
        "iPhone12,5" => "iPhone 11 Pro Max",
        "iPhone12,3" => "iPhone 11 Pro",
        "iPhone12,1" => "iPhone 11",
        "iPhone13,4" => "iPhone 12 Pro Max",
        "iPhone13,3" => "iPhone 12 Pro",
        "iPhone13,1" => "iPhone 12 mini",
        "iPhone13,2" => "iPhone 12",
        "iPhone14,3" => "iPhone 13 Pro Max",
        "iPhone14,2" => "iPhone 13 Pro",
        "iPhone14,4" => "iPhone 13 mini",
        "iPhone14,5" => "iPhone 13",
        "iPhone14,8" => "iPhone 14 Plus",
        "iPhone15,3" => "iPhone 14 Pro Max",
        "iPhone15,2" => "iPhone 14 Pro",
        "iPhone14,7" => "iPhone 14",
        "iPhone15,5" => "iPhone 15 Plus",
        "iPhone16,2" => "iPhone 15 Pro Max",
        "iPhone16,1" => "iPhone 15 Pro",
        "iPhone15,4" => "iPhone 15",
        "iPhone17,4" => "iPhone 16 Plus",
        "iPhone17,2" => "iPhone 16 Pro Max",
        "iPhone17,1" => "iPhone 16 Pro",
        "iPhone17,3" => "iPhone 16",
        "iPhone17,5" => "iPhone 16e",
        "iPhone18,2" => "iPhone 17 Pro Max",
        "iPhone18,1" => "iPhone 17 Pro",
        "iPhone18,3" => "iPhone 17",
        "iPhone18,5" => "iPhone 17e",
        "iPhone19,3" | "iPhone19,7" => "iPhone 18 Pro Max",
        "iPhone19,2" => "iPhone 18 Pro",
        "iPhone18,4" => "iPhone Air",
        "iPhone19,4" => "iPhone Duo",
        "iPhone12,8" => "iPhone SE (2nd generation)",
        "iPhone14,6" => "iPhone SE (3rd generation)",
        _ if model.starts_with("iPad") => "iPad",
        _ if model.starts_with("iPhone") => "iPhone",
        _ => model,
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> CoreSyncMobileTabEntry {
        CoreSyncMobileTabEntry {
            id: "legacy".into(),
            record: CoreSyncMobileTabRecord {
                url_string: "https://example.org".into(),
                title: None,
                created_at: 10.,
                last_activity_at: None,
            },
        }
    }

    #[test]
    fn installations_publish_and_close_independently() {
        let phone = CoreMobileTabDevice { id: uuid::random(), model: "iPhone19,4".into() };
        let tablet = CoreMobileTabDevice { id: uuid::random(), model: "iPad17,4".into() };
        let mut state = CoreSyncMobileTabState::default();
        state.live.insert(tab().id, tab().record);
        assert_eq!(feed(state.clone()), vec![tab()]);
        let first = publication(phone.clone(), vec![tab()], Some(state.clone()));
        let id = first.entries[0].id.clone();
        state.live.insert(id.clone(), tab().record);
        assert!(publication(phone.clone(), vec![tab()], Some(state.clone())).operations.is_empty());
        let second = publication(tablet.clone(), vec![tab()], Some(state.clone()));
        let other = second.entries[0].id.clone();
        assert_ne!(id, other);
        state.live.insert(other.clone(), CoreSyncMobileTabRecord { last_activity_at: Some(15.), ..tab().record });
        let devices = groups(feed(state.clone()));
        assert_eq!(
            devices.iter().map(|g| g.name.as_deref()).collect::<Vec<_>>(),
            [Some("iPad Pro 13″"), Some("iPhone Duo")]
        );
        assert!(local_tabs(feed(state.clone())).is_empty());
        assert_eq!(
            publication(phone.clone(), vec![], Some(state.clone())).operations,
            [CoreSyncMobileTabOperation::Delete { id: id.clone() }]
        );
        state.live.remove(&id);
        state.live.remove(&other);
        state.deleted = vec![id.clone(), other];
        assert!(feed(state.clone()).is_empty());
        assert_ne!(publication(phone, vec![tab()], Some(state)).entries[0].id, id);
    }

    #[test]
    fn a_device_shows_its_name() {
        assert_eq!(model_name("iPhone99,1"), "iPhone");
        assert_eq!(model_name("Pixel 10 Pro Fold"), "Pixel 10 Pro Fold");
    }

    #[test]
    fn identical_models_keep_their_numbers_when_activity_changes() {
        let mut tabs: Vec<_> = (0..2)
            .map(|_| {
                let phone = CoreMobileTabDevice { id: uuid::random(), model: "iPhone19,2".into() };
                publication(phone, vec![tab()], None).entries.remove(0)
            })
            .collect();
        let before = groups(tabs.clone());
        tabs.reverse();
        let after = groups(tabs);
        assert_ne!(before[0].name, before[1].name);
        assert_eq!(before[0], after[1]);
    }
}

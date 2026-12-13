//! Arc's archived tabs, from `StorableArchiveItems.json`: an ordered dictionary kept as alternating identities
//! and items, each with the date it was archived (seconds since 2001) and the sidebar item it held. Tabs come
//! over as entries of OpenArc's archive, newest first; archived Easels and items without an address are left out.

use serde_json::Value;

use crate::import::foundation::{self as f};
use crate::import::sidebar::{identifier, string};
use crate::sync::model::{CoreTabArchiveEntry, CoreTabPlacement, CoreTabSnapshot};

/// Seconds from 1970 to 2001.
const SINCE_2001: f64 = 978_307_200.0;

/// The archive entries of a `StorableArchiveItems.json`, at most `limit`, newest first. An entry keeps the
/// browser's identity, so importing again finds the entries brought before.
pub fn read(data: &[u8], limit: usize) -> Option<Vec<CoreTabArchiveEntry>> {
    let root = f::parse_json(data)?;
    let mut entries: Vec<CoreTabArchiveEntry> = f::list(root.get("items"))
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|item| {
            let archived_at = f::double(item.get("archivedAt"))? + SINCE_2001;
            let sidebar_item = f::object(item.get("sidebarItem"))?;
            let id = identifier(sidebar_item.get("id"))?;
            let tab = f::object(f::object(sidebar_item.get("data"))?.get("tab"))?;
            let url = string(tab.get("savedURL"))?;
            f::url_scheme(&url)?;
            let page_title = string(tab.get("savedTitle"));
            let last_active = f::double(tab.get("timeLastActiveAt")).map(|time| time + SINCE_2001);
            Some(CoreTabArchiveEntry {
                id: format!("IMPORTED-{id}"),
                tab: CoreTabSnapshot {
                    id: Some(id),
                    url_string: url,
                    pinned_url_string: None,
                    user_title_override: string(sidebar_item.get("title")),
                    placement: CoreTabPlacement::Temporary,
                    space_id: None,
                    pinned_folder_id: None,
                    pinned_sibling_rank: None,
                    last_activity_timestamp: last_active,
                    page_title: page_title.clone(),
                    system_image_name: None,
                },
                archived_at,
                title: page_title,
                closed_by: None,
                group: None,
            })
        })
        .collect();
    entries.sort_by(|left, right| right.archived_at.total_cmp(&left.archived_at));
    entries.truncate(limit);
    Some(entries)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn archived_tabs_come_over_newest_first() {
        let tab = |id: &str, url: Value, at: f64| {
            json!({"archivedAt": at, "reason": "manual", "source": {"space": {"_0": "S"}}, "sidebarItem": {
                "id": id, "title": null, "parentID": null, "childrenIds": [], "isUnread": false, "createdAt": 1.0,
                "data": {"tab": {"savedURL": url, "savedTitle": "Page", "savedMuteStatus": "allowAudio",
                                  "timeLastActiveAt": 10.0}}}})
        };
        let file = json!({"version": 1, "items": [
            "a", tab("a", json!("https://one.example/"), 100.0),
            "b", tab("b", json!("https://two.example/"), 200.0),
            "c", tab("c", Value::Null, 300.0),
            "d", {"archivedAt": 400.0, "source": {"littleArc": {}}, "reason": "auto",
                  "sidebarItem": {"id": "d", "data": {"easel": {"easelID": "E"}}, "childrenIds": []}},
        ]});
        let entries = read(file.to_string().as_bytes(), 10).expect("entries");
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.group.is_none() && entry.closed_by.is_none()));
        assert_eq!(entries[0].id, "IMPORTED-B");
        assert_eq!(entries[0].tab.url_string, "https://two.example/");
        assert_eq!(entries[0].archived_at, 200.0 + SINCE_2001);
        assert_eq!(entries[0].title.as_deref(), Some("Page"));
        assert!(crate::sync::archive::validate(&entries[0]).is_ok());
        assert_eq!(read(file.to_string().as_bytes(), 1).map(|entries| entries.len()), Some(1));
    }
}

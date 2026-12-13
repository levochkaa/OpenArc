//! Sharing a Split View. Local tab IDs identify the panes we take a snapshot of.
//! Only the publication request names the group. Import uses fresh local IDs.

use crate::split_view::MAXIMUM_PANES;
use crate::sync::archive::valid_fractions;
use crate::sync::model::{CoreTabSplitGroup, CoreTabSplitOrientation};
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreShareSplitTab {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSharedPane {
    pub url: String,
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSharedSplit {
    pub title: String,
    pub orientation: CoreTabSplitOrientation,
    pub focused_index: u32,
    pub fractions: Vec<f64>,
    pub panes: Vec<CoreSharedPane>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id == id.trim() && id.encode_utf16().count() <= 200 && !id.chars().any(char::is_control)
}

fn valid_ids(group: &str, tabs: &[String]) -> bool {
    (2..=MAXIMUM_PANES).contains(&tabs.len())
        && valid_id(group)
        && tabs.iter().enumerate().all(|(i, id)| valid_id(id) && id != group && !tabs[..i].contains(id))
}

fn title(text: &str) -> Option<String> {
    (!text.trim().is_empty() && text.encode_utf16().count() <= 300 && !text.chars().any(char::is_control))
        .then(|| text.trim().to_owned())
}

fn web_url(raw: &str) -> Option<String> {
    // Reject ambiguous spellings first. Parsing can silently drop empty credentials
    // and controls, or treat backslashes as path separators.
    if raw.encode_utf16().count() > 8192 || raw.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\') {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty()
        || authority.contains('@')
        || !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (url.has_host() && url.username().is_empty() && url.password().is_none() && url.as_str().len() <= 8192)
        .then(|| url.into())
}

impl CoreSharedSplit {
    fn validated(mut self) -> Option<Self> {
        let count = self.panes.len();
        if !(2..=MAXIMUM_PANES).contains(&count) || self.focused_index as usize >= count {
            return None;
        }
        self.title = title(&self.title)?;
        self.fractions = valid_fractions(Some(self.fractions), count)?;
        // A small, positive value can round to zero during normalization.
        if self.fractions.contains(&0.) {
            return None;
        }
        for pane in &mut self.panes {
            pane.url = web_url(&pane.url)?;
            if let Some(name) = &pane.title {
                pane.title = Some(title(name)?);
            }
        }
        Some(self)
    }
}

fn equal_fractions(count: usize) -> Vec<f64> {
    vec![1.0 / count as f64; count]
}

/// Resolve by ID, even for an unselected group. A missing member invalidates the whole snapshot.
#[uniffi::export(name = "core_share_split_snapshot")]
pub fn split_snapshot(
    group: CoreTabSplitGroup,
    tabs: Vec<CoreShareSplitTab>,
    fallback_title: String,
) -> Option<CoreSharedSplit> {
    let ids = &group.tab_ids;
    if ids.len() != tabs.len() || !valid_ids(&group.id, ids) {
        return None;
    }
    let focused_index = match &group.focused_tab_id {
        Some(id) => ids.iter().position(|member| member == id)? as u32,
        None => 0,
    };
    let panes = ids
        .iter()
        .map(|id| {
            let tab = tabs.iter().find(|tab| &tab.id == id)?;
            Some(CoreSharedPane { url: tab.url.clone(), title: tab.title.clone().filter(|s| !s.trim().is_empty()) })
        })
        .collect::<Option<Vec<_>>>()?;
    CoreSharedSplit {
        title: group.title.filter(|s| !s.trim().is_empty()).unwrap_or(fallback_title),
        orientation: group.orientation,
        focused_index,
        fractions: group.fractions.unwrap_or_else(|| equal_fractions(ids.len())),
        panes,
    }
    .validated()
}

/// Build the wire payload from an allowlist, never from a serialized session.
#[uniffi::export(name = "core_share_split_request")]
pub fn split_request(source_id: String, split: CoreSharedSplit) -> Option<String> {
    if !valid_id(&source_id) {
        return None;
    }
    let split = split.validated()?;
    let orientation = match split.orientation {
        CoreTabSplitOrientation::Horizontal => "horizontal",
        CoreTabSplitOrientation::Vertical => "vertical",
    };
    let panes: Vec<_> = split
        .panes
        .into_iter()
        .map(|pane| {
            let mut value = json!({"url":pane.url});
            if let Some(name) = pane.title {
                value["title"] = Value::String(name);
            }
            value
        })
        .collect();
    Some(
        json!({
            "kind":"split", "sourceID":source_id, "title":split.title, "orientation":orientation,
            "focusedIndex":split.focused_index,"fractions":split.fractions,"panes":panes
        })
        .to_string(),
    )
}

/// Read the public response. Server envelope metadata is never used to reconstruct the group.
#[uniffi::export(name = "core_share_read_split")]
pub fn read_split(json: String) -> Option<CoreSharedSplit> {
    let data: Value = serde_json::from_str(&json).ok()?;
    if data["kind"] != "split" {
        return None;
    }
    let orientation = match data["orientation"].as_str()? {
        "horizontal" => CoreTabSplitOrientation::Horizontal,
        "vertical" => CoreTabSplitOrientation::Vertical,
        _ => return None,
    };
    let members = data["panes"].as_array()?;
    if !(2..=MAXIMUM_PANES).contains(&members.len()) {
        return None;
    }
    let panes = members
        .iter()
        .map(|p| {
            if p.as_object()?.keys().any(|key| !matches!(key.as_str(), "title" | "url")) {
                return None;
            }
            Some(CoreSharedPane {
                url: p["url"].as_str()?.to_owned(),
                title: match p.get("title") {
                    Some(value) => Some(value.as_str()?.to_owned()),
                    None => None,
                },
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let fractions = match data.get("fractions") {
        Some(values) => values.as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()?,
        None => equal_fractions(panes.len()),
    };
    CoreSharedSplit {
        title: data["title"].as_str()?.to_owned(),
        orientation,
        focused_index: u32::try_from(data["focusedIndex"].as_u64()?).ok()?,
        fractions,
        panes,
    }
    .validated()
}

#[uniffi::export(name = "core_share_import_split")]
pub fn import_split(split: CoreSharedSplit, group_id: String, tab_ids: Vec<String>) -> Option<CoreTabSplitGroup> {
    if tab_ids.len() != split.panes.len() || !valid_ids(&group_id, &tab_ids) {
        return None;
    }
    let split = split.validated()?;
    Some(CoreTabSplitGroup {
        id: group_id,
        focused_tab_id: Some(tab_ids[split.focused_index as usize].clone()),
        tab_ids,
        fractions: Some(split.fractions),
        orientation: split.orientation,
        title: Some(split.title),
        system_image_name: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(count: usize) -> (CoreTabSplitGroup, Vec<CoreShareSplitTab>) {
        let tabs: Vec<_> = (0..count)
            .map(|i| CoreShareSplitTab {
                id: format!("private-tab-{i}"),
                title: (i != 0).then(|| format!("Pane {}", i + 1)),
                url: format!("https://EXAMPLE.org/{}?one=a@b#link", i % 2),
            })
            .collect();
        let group = CoreTabSplitGroup {
            id: "source-group".into(),
            tab_ids: tabs.iter().map(|t| t.id.clone()).collect(),
            orientation: CoreTabSplitOrientation::Vertical,
            fractions: Some((1..=count).map(|i| i as f64).collect()),
            focused_tab_id: tabs.last().map(|t| t.id.clone()),
            title: Some("   Pair  ".into()),
            system_image_name: Some("private-icon".into()),
        };
        (group, tabs)
    }

    fn snapshot(count: usize) -> CoreSharedSplit {
        let (group, tabs) = source(count);
        split_snapshot(group, tabs, String::new()).unwrap()
    }

    fn payload() -> Value {
        serde_json::from_str(&split_request("my-group".into(), snapshot(2)).unwrap()).unwrap()
    }

    #[test]
    fn every_pane_survives_publication_and_import_in_group_order() {
        for count in 2..=4 {
            let (group, mut tabs) = source(count);
            tabs.reverse();
            let shared = split_snapshot(group.clone(), tabs, "Name".into()).unwrap();
            assert_eq!(shared, snapshot(count));
            let request = split_request(group.id.clone(), shared.clone()).unwrap();
            assert!(!request.contains("private-"));
            let mut data: Value = serde_json::from_str(&request).unwrap();
            assert_eq!(data.as_object().unwrap().len(), 7);
            assert_eq!(data.as_object_mut().unwrap().remove("sourceID").unwrap(), group.id);
            assert_eq!(data["panes"][0], json!({"url":"https://example.org/0?one=a@b#link"}));
            assert_eq!(data["panes"][1]["title"], "Pane 2");
            if count > 2 {
                assert_eq!(data["panes"][0]["url"], data["panes"][2]["url"]);
            }
            data["id"] = json!("server-id");
            let loaded = read_split(data.to_string()).unwrap();
            let ids: Vec<_> = (0..count).map(|i| format!("fresh-{i}")).collect();
            let imported = import_split(loaded, "new-group".into(), ids.clone()).unwrap();
            assert_eq!(imported.id, "new-group");
            assert_eq!(imported.title.as_deref(), Some("Pair"));
            assert_eq!(imported.tab_ids, ids);
            assert_eq!(imported.focused_tab_id, ids.last().cloned());
            assert_eq!(imported.orientation, CoreTabSplitOrientation::Vertical);
            assert_eq!(imported.fractions, Some(shared.fractions));
            assert!(imported.system_image_name.is_none());
        }
    }

    #[test]
    fn uncustomized_pair_defaults_to_first_pane_and_equal_width() {
        let (mut group, mut tabs) = source(2);
        group.title = None;
        group.fractions = None;
        group.focused_tab_id = None;
        group.orientation = CoreTabSplitOrientation::Horizontal;
        tabs[0].url = "http://[::1]:8080".into();
        tabs[1].url = "https://bücher.example/путь".into();
        let shared = split_snapshot(group, tabs, "Split".into()).unwrap();
        assert_eq!(shared.title, "Split");
        assert_eq!(shared.panes[0].url, "http://[::1]:8080/");
        assert!(shared.panes[1].url.starts_with("https://xn--bcher-kva.example/%"));
        assert_eq!(shared.focused_index, 0);
        let mut data: Value = serde_json::from_str(&split_request("s".into(), shared.clone()).unwrap()).unwrap();
        data.as_object_mut().unwrap().remove("fractions");
        assert_eq!(read_split(data.to_string()), Some(shared));
    }

    #[test]
    fn invalid_or_missing_members_never_publish_part_of_a_group() {
        for n in [0, 1, 5] {
            let (group, tabs) = source(n);
            assert!(split_snapshot(group, tabs, "A".into()).is_none());
        }
        let (mut group, mut tabs) = source(3);
        group.focused_tab_id = Some("gone".into());
        assert!(split_snapshot(group.clone(), tabs.clone(), "A".into()).is_none());
        group.focused_tab_id = None;
        tabs[2] = tabs[1].clone();
        assert!(split_snapshot(group.clone(), tabs.clone(), "A".into()).is_none());
        group.tab_ids[2] = group.tab_ids[1].clone();
        assert!(split_snapshot(group, tabs, "A".into()).is_none());
        for ids in [vec!["a"], vec!["a", "a"], vec!["g", "a"], vec!["a", "b", "c"]] {
            assert!(import_split(snapshot(2), "g".into(), ids.into_iter().map(str::to_owned).collect()).is_none());
        }
        for id in ["", " g", "id\n", &"g".repeat(201)] {
            assert!(split_request(id.into(), snapshot(2)).is_none());
        }
    }

    #[test]
    fn both_directions_reject_unsafe_urls_in_any_pane() {
        for bad in [
            "openarc://share/1234567890",
            "file:///tmp/a",
            "data:text/html,a",
            "https:///a",
            "javascript:alert(1)",
            "https://user:pass@host.test/",
            "http://@host.test",
            "http://h\\a",
            "https://exa mple.org",
            "https://x.test/\n",
            "https://:8000",
            "https://example.org:80000",
            "https://a%40b.test/",
            &format!("https://x.test/{}", "ß".repeat(2000)),
        ] {
            let mut body = payload();
            body["panes"][1]["url"] = json!(bad);
            assert!(read_split(body.to_string()).is_none(), "{bad}");
            let mut split = snapshot(2);
            split.panes[0].url = bad.into();
            assert!(split_request("s".into(), split).is_none(), "{bad}");
            let (group, mut tabs) = source(2);
            tabs[1].url = bad.into();
            assert!(split_snapshot(group, tabs, String::new()).is_none(), "{bad}");
        }
    }

    #[test]
    fn malformed_public_response_never_opens_a_group() {
        for (key, value) in [
            ("kind", json!("space")),
            ("orientation", json!("diagonal")),
            ("title", json!("a\nb")),
            ("title", json!("😀".repeat(151))),
            ("focusedIndex", json!(-1)),
            ("focusedIndex", json!(2)),
            ("focusedIndex", json!(0.5)),
            ("focusedIndex", json!(1_u64 << 32)),
            ("panes", json!([])),
            ("fractions", json!([0, 1])),
            ("fractions", json!([1])),
            ("fractions", json!([1e308, 1e308])),
            ("fractions", json!([1e-300, 1e300])),
            ("fractions", Value::Null),
        ] {
            let mut body = payload();
            body[key] = value;
            assert!(read_split(body.to_string()).is_none(), "{key}");
        }
        let mut body = payload();
        body["panes"][0]["command"] = json!("open");
        assert!(read_split(body.to_string()).is_none());
        let mut split = snapshot(2);
        split.fractions[0] = f64::NAN;
        assert!(split_request("s".into(), split).is_none());
    }
}

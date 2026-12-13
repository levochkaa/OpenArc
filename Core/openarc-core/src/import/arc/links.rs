//! Arc's link rules, from `StorableLinkRouting.json`: each rule matches a link's address (`contains` or
//! `matches` some text) and sends it to a Space or the small window. A rule for a named Space comes over for the
//! Space of that name; one for "the most recent Space" has no place in OpenArc's rules and is skipped, as is the
//! default destination, which OpenArc does not keep.

use std::collections::HashMap;

use serde_json::Value;

use crate::import::foundation::{self as f};
use crate::import::sidebar::identifier;
use crate::link_routing::CoreLinkRouteMatch;

/// Where an imported rule sends links.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreImportedLinkDestination {
    /// The imported Space of this title, in the profile the browser kept it in (`None` for its first).
    Space {
        title: String,
        profile_directory: Option<String>,
    },
    LittleWindow,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedLinkRule {
    pub kind: CoreLinkRouteMatch,
    pub pattern: String,
    pub destination: CoreImportedLinkDestination,
}

/// Rules read from the browser, and how many had no place in OpenArc's.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreImportedLinkRules {
    pub rules: Vec<CoreImportedLinkRule>,
    pub skipped: u32,
}

/// A Space's title and profile folder by its identity.
pub type SpacePlaces = HashMap<String, (Option<String>, Option<String>)>;

/// The rules of a `StorableLinkRouting.json`, Spaces named from `spaces`.
pub fn read(data: &[u8], spaces: &SpacePlaces) -> Option<CoreImportedLinkRules> {
    let root = f::parse_json(data)?;
    let mut imported = CoreImportedLinkRules::default();
    for rule in rules(root.get("rules")) {
        let Some(rule) = rule.as_object() else { continue };
        let destination = destination(rule.get("destination"), spaces);
        let components: Vec<(CoreLinkRouteMatch, String)> =
            f::list(rule.get("sourceComponents")).iter().filter_map(component).collect();
        match destination {
            Some(destination) if !components.is_empty() => {
                // OpenArc's rules have one condition each; more conditions make more rules.
                for (kind, pattern) in components {
                    imported.rules.push(CoreImportedLinkRule { kind, pattern, destination: destination.clone() });
                }
            }
            _ => imported.skipped += 1,
        }
    }
    Some(imported)
}

/// The rules, as an array or as an identified collection's alternating identities and rules.
fn rules(value: Option<&Value>) -> Vec<&Value> {
    f::list(value).iter().filter(|item| item.is_object()).collect()
}

/// `{"componentType": {"urlMatch": {"_0": {"contains": {}}, "_1": "text"}}}`.
fn component(value: &Value) -> Option<(CoreLinkRouteMatch, String)> {
    let url_match = f::object(f::object(value.as_object()?.get("componentType"))?.get("urlMatch"))?;
    let pattern = f::string(url_match.get("_1")).and_then(f::trimmed)?;
    let style = url_match.get("_0");
    let style = f::string(style).map(str::to_owned).or_else(|| f::object(style)?.keys().next().cloned())?;
    let kind = match style.as_str() {
        "contains" => CoreLinkRouteMatch::Contains,
        "matches" => CoreLinkRouteMatch::Site,
        _ => return None,
    };
    Some((kind, pattern))
}

/// `{"space": {"_0": {"space": {"_0": "<id>"}}}}` or `{"littleArc": {"_0": …}}`; a Space destination needs a
/// Space this import knows by name.
fn destination(value: Option<&Value>, spaces: &SpacePlaces) -> Option<CoreImportedLinkDestination> {
    let destination = f::object(value)?;
    if destination.contains_key("littleArc") {
        return Some(CoreImportedLinkDestination::LittleWindow);
    }
    let target = f::object(f::object(destination.get("space"))?.get("_0"))?;
    let space = target.get("space")?;
    let id =
        identifier(f::object(Some(space)).and_then(|space| space.get("_0"))).or_else(|| identifier(Some(space)))?;
    let (title, profile_directory) = spaces.get(&id)?;
    Some(CoreImportedLinkDestination::Space {
        title: title.clone().filter(|title| !title.trim().is_empty())?,
        profile_directory: profile_directory.clone(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn rules_for_named_spaces_and_the_small_window_come_over() {
        let mut spaces = SpacePlaces::new();
        spaces.insert("SPACE-1".to_owned(), (Some("Work".to_owned()), Some("Profile 1".to_owned())));
        let file = json!({
            "rules": [
                {"id": "r1", "sourceComponents": [
                    {"id": "c1", "componentType": {"urlMatch": {"_0": {"contains": {}}, "_1": "figma.com"}}},
                    {"id": "c2", "componentType": {"urlMatch": {"_0": {"matches": {}}, "_1": " linear.app "}}}
                ], "destination": {"space": {"_0": {"space": {"_0": "space-1"}}}}},
                {"id": "r2", "sourceComponents": [
                    {"id": "c3", "componentType": {"urlMatch": {"_0": {"contains": {}}, "_1": "zoom.us"}}}
                ], "destination": {"littleArc": {"_0": {"mostRecent": {}}}}},
                {"id": "r3", "sourceComponents": [
                    {"id": "c4", "componentType": {"urlMatch": {"_0": {"contains": {}}, "_1": "x.com"}}}
                ], "destination": {"space": {"_0": {"mostRecent": {}}}}},
                {"id": "r4", "sourceComponents": [
                    {"id": "c5", "componentType": {"urlMatch": {"_0": {"contains": {}}, "_1": "y.com"}}}
                ], "destination": {"space": {"_0": {"space": {"_0": "UNKNOWN"}}}}}
            ],
            "defaultDestination": {"space": {"_0": {"mostRecent": {}}}},
            "version": 1
        });
        let imported = read(file.to_string().as_bytes(), &spaces).expect("rules");
        let work = CoreImportedLinkDestination::Space {
            title: "Work".to_owned(),
            profile_directory: Some("Profile 1".to_owned()),
        };
        assert_eq!(
            imported.rules,
            vec![
                CoreImportedLinkRule {
                    kind: CoreLinkRouteMatch::Contains,
                    pattern: "figma.com".to_owned(),
                    destination: work.clone()
                },
                CoreImportedLinkRule {
                    kind: CoreLinkRouteMatch::Site,
                    pattern: "linear.app".to_owned(),
                    destination: work
                },
                CoreImportedLinkRule {
                    kind: CoreLinkRouteMatch::Contains,
                    pattern: "zoom.us".to_owned(),
                    destination: CoreImportedLinkDestination::LittleWindow
                },
            ]
        );
        assert_eq!(imported.skipped, 2);
        assert_eq!(read(b"not json", &spaces), None);
    }
}

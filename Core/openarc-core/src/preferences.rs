//! Settings the app keeps as JSON in its preferences, as `JSONEncoder` wrote them and `JSONDecoder` reads them:
//! link routes, site searches, remembered permission answers, sites in Developer Mode and Max's features. A list
//! with one unreadable entry reads as none, as the app's `try?` decoding did. The platform stores the bytes.

use serde_json::Value;

use crate::bytes::Bytes;
use crate::site_permissions::{CoreSitePermissionDecision, CoreSitePermissionKind};
use crate::site_search::CoreSiteSearch;
use crate::sync::json::{self as wire, Decoded, Format, Json, Keyed, Object};

/// Where a link route sends links.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreLinkRouteDestination {
    /// A profile's Space; Space IDs repeat across profiles, so both are kept.
    Space {
        profile_id: String,
        space_id: String,
    },
    LittleWindow,
}

/// A rule that sends links from other apps to a Space or to the small window.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreLinkRoute {
    /// A UUID in its uppercase form.
    pub id: String,
    /// `site` or `contains`.
    pub site_match: bool,
    pub pattern: String,
    pub destination: CoreLinkRouteDestination,
    /// The Space's title when the rule was set.
    pub space_title: Option<String>,
}

/// Sites in Developer Mode, and the local servers turned out of it.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreDeveloperModeHosts {
    pub enabled: Vec<String>,
    pub disabled_defaults: Vec<String>,
}

/// Which Max features are on, whether new ones turn on by themselves, and every feature offered so far.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreMaxSettings {
    pub enabled_features: Vec<String>,
    pub enables_future_features: bool,
    pub known_features: Vec<String>,
}

// MARK: - Reading

fn parse(data: &[u8]) -> Decoded<Value> {
    crate::foundation_json::parse(data, true).ok_or_else(|| wire::DecodeError("not JSON".into()))
}

/// `UUID(uuidString:)`: five groups of 8, 4, 4, 4 and 12 hex digits, in uppercase.
fn uuid(value: &Value) -> Decoded<String> {
    let text = wire::string(value)?;
    let groups: Vec<&str> = text.split('-').collect();
    let valid = groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, length)| group.len() == length && group.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if valid { Ok(text.to_ascii_uppercase()) } else { wire::error("expected a UUID") }
}

/// An array whose every element reads; one that does not fails the whole array.
fn list<T>(data: &[u8], read: impl FnMut(&Value) -> Decoded<T>) -> Vec<T> {
    parse(data).and_then(|value| wire::array(&value, read)).unwrap_or_default()
}

fn destination(value: &Value) -> Decoded<CoreLinkRouteDestination> {
    let Value::Object(cases) = value else { return wire::error("expected an object") };
    if cases.len() != 1 {
        return wire::error("expected one case");
    }
    let (case, fields) = cases.iter().next().ok_or_else(|| wire::DecodeError("no case".into()))?;
    let fields = Keyed::of(fields)?;
    match case.as_str() {
        "space" => Ok(CoreLinkRouteDestination::Space {
            profile_id: fields.decode("profileID", wire::string)?,
            space_id: fields.decode("spaceID", wire::string)?,
        }),
        "littleWindow" => Ok(CoreLinkRouteDestination::LittleWindow),
        _ => wire::error("unknown case"),
    }
}

/// The stored link routes.
#[uniffi::export(name = "core_link_routes_read")]
pub fn link_routes_read(data: Bytes) -> Vec<CoreLinkRoute> {
    list(&data, |value| {
        let fields = Keyed::of(value)?;
        Ok(CoreLinkRoute {
            id: fields.decode("id", uuid)?,
            site_match: match fields.decode("match", wire::string)?.as_str() {
                "site" => true,
                "contains" => false,
                _ => return wire::error("unknown match"),
            },
            pattern: fields.decode("pattern", wire::string)?,
            destination: fields.decode("destination", destination)?,
            space_title: fields.decode_if_present("spaceTitle", wire::string)?,
        })
    })
}

/// The stored site searches, before the default colors are brought up to date.
#[uniffi::export(name = "core_site_searches_read")]
pub fn site_searches_read(data: Bytes) -> Option<Vec<CoreSiteSearch>> {
    parse(&data)
        .and_then(|value| {
            wire::array(&value, |value| {
                let fields = Keyed::of(value)?;
                Ok(CoreSiteSearch {
                    id: fields.decode("id", uuid)?,
                    name: fields.decode("name", wire::string)?,
                    keyword: fields.decode("keyword", wire::string)?,
                    url_template: fields.decode("urlTemplate", wire::string)?,
                    color_hex: fields.decode_if_present("colorHex", wire::string)?,
                })
            })
        })
        .ok()
}

fn permission_kind(value: &Value) -> Decoded<CoreSitePermissionKind> {
    Ok(match wire::string(value)?.as_str() {
        "camera" => CoreSitePermissionKind::Camera,
        "microphone" => CoreSitePermissionKind::Microphone,
        "location" => CoreSitePermissionKind::Location,
        "notifications" => CoreSitePermissionKind::Notifications,
        "clipboard" => CoreSitePermissionKind::Clipboard,
        "midi" => CoreSitePermissionKind::Midi,
        "windowManagement" => CoreSitePermissionKind::WindowManagement,
        "localFonts" => CoreSitePermissionKind::LocalFonts,
        "idleDetection" => CoreSitePermissionKind::IdleDetection,
        "storageAccess" => CoreSitePermissionKind::StorageAccess,
        "multipleDownloads" => CoreSitePermissionKind::MultipleDownloads,
        "other" => CoreSitePermissionKind::Other,
        _ => return wire::error("unknown permission"),
    })
}

fn permission_kind_name(kind: &CoreSitePermissionKind) -> &'static str {
    match kind {
        CoreSitePermissionKind::Camera => "camera",
        CoreSitePermissionKind::Microphone => "microphone",
        CoreSitePermissionKind::Location => "location",
        CoreSitePermissionKind::Notifications => "notifications",
        CoreSitePermissionKind::Clipboard => "clipboard",
        CoreSitePermissionKind::Midi => "midi",
        CoreSitePermissionKind::WindowManagement => "windowManagement",
        CoreSitePermissionKind::LocalFonts => "localFonts",
        CoreSitePermissionKind::IdleDetection => "idleDetection",
        CoreSitePermissionKind::StorageAccess => "storageAccess",
        CoreSitePermissionKind::MultipleDownloads => "multipleDownloads",
        CoreSitePermissionKind::Other => "other",
    }
}

/// The remembered permission answers.
#[uniffi::export(name = "core_site_permission_decisions_read")]
pub fn site_permission_decisions_read(data: Bytes) -> Vec<CoreSitePermissionDecision> {
    list(&data, |value| {
        let fields = Keyed::of(value)?;
        Ok(CoreSitePermissionDecision {
            profile_id: fields.decode("profileID", wire::string)?,
            origin: fields.decode("origin", wire::string)?,
            kind: fields.decode("kind", permission_kind)?,
            allowed: fields.decode("allowed", wire::boolean)?,
        })
    })
}

/// A `Set<String>`, each element once in the order read.
fn string_set(value: &Value) -> Decoded<Vec<String>> {
    let mut seen = std::collections::HashSet::new();
    Ok(wire::strings(value)?
        .into_iter()
        .filter(|item| seen.insert(crate::sync::text::canonical(item).into_owned()))
        .collect())
}

/// The sites in Developer Mode; none when the data does not read.
#[uniffi::export(name = "core_developer_mode_hosts_read")]
pub fn developer_mode_hosts_read(data: Bytes) -> Option<CoreDeveloperModeHosts> {
    let value = parse(&data).ok()?;
    let fields = Keyed::of(&value).ok()?;
    Some(CoreDeveloperModeHosts {
        enabled: fields.decode("enabled", string_set).ok()?,
        disabled_defaults: fields.decode("disabledDefaults", string_set).ok()?,
    })
}

/// Max's settings, with features this version adds taken in (on when the person asked for future features to turn
/// on), or `None` when the data does not read. `features` lists every feature this version has.
#[uniffi::export(name = "core_max_settings_read")]
pub fn max_settings_read(data: Bytes, features: Vec<String>) -> Option<CoreMaxSettings> {
    let value = parse(&data).ok()?;
    let fields = Keyed::of(&value).ok()?;
    let enabled = fields.decode_if_present("enabledFeatures", wire::strings).ok()?.unwrap_or_default();
    let enables_future_features =
        fields.decode_if_present("enablesFutureFeatures", wire::boolean).ok()?.unwrap_or(false);
    let known = fields.decode_if_present("knownFeatures", wire::strings).ok()?.unwrap_or_default();
    // Unknown names come from a newer version and are dropped.
    let mut settings = CoreMaxSettings {
        enabled_features: string_set(&Value::from(enabled))
            .ok()?
            .into_iter()
            .filter(|name| features.contains(name))
            .collect(),
        enables_future_features,
        known_features: string_set(&Value::from(known)).ok()?,
    };
    for feature in &features {
        if !settings.known_features.contains(feature) {
            settings.known_features.push(feature.clone());
            if enables_future_features && !settings.enabled_features.contains(feature) {
                settings.enabled_features.push(feature.clone());
            }
        }
    }
    Some(settings)
}

// MARK: - Writing

fn write(json: Json) -> Bytes {
    json.write(Format::DEFAULT).unwrap_or_default().into()
}

#[uniffi::export(name = "core_link_routes_write")]
pub fn link_routes_write(routes: Vec<CoreLinkRoute>) -> Bytes {
    write(Json::Array(
        routes
            .iter()
            .map(|route| {
                let destination = match &route.destination {
                    CoreLinkRouteDestination::Space { profile_id, space_id } => Object::new().put(
                        "space",
                        Object::new()
                            .put("profileID", Json::string(profile_id))
                            .put("spaceID", Json::string(space_id))
                            .build(),
                    ),
                    CoreLinkRouteDestination::LittleWindow => Object::new().put("littleWindow", Object::new().build()),
                };
                Object::new()
                    .put("id", Json::string(&route.id))
                    .put("match", Json::string(if route.site_match { "site" } else { "contains" }))
                    .put("pattern", Json::string(&route.pattern))
                    .put("destination", destination.build())
                    .put_some("spaceTitle", route.space_title.as_deref().map(Json::string))
                    .build()
            })
            .collect(),
    ))
}

#[uniffi::export(name = "core_site_searches_write")]
pub fn site_searches_write(searches: Vec<CoreSiteSearch>) -> Bytes {
    write(Json::Array(
        searches
            .iter()
            .map(|search| {
                Object::new()
                    .put("id", Json::string(&search.id))
                    .put("name", Json::string(&search.name))
                    .put("keyword", Json::string(&search.keyword))
                    .put("urlTemplate", Json::string(&search.url_template))
                    .put_some("colorHex", search.color_hex.as_deref().map(Json::string))
                    .build()
            })
            .collect(),
    ))
}

#[uniffi::export(name = "core_site_permission_decisions_write")]
pub fn site_permission_decisions_write(decisions: Vec<CoreSitePermissionDecision>) -> Bytes {
    write(Json::Array(
        decisions
            .iter()
            .map(|decision| {
                Object::new()
                    .put("profileID", Json::string(&decision.profile_id))
                    .put("origin", Json::string(&decision.origin))
                    .put("kind", Json::string(permission_kind_name(&decision.kind)))
                    .put("allowed", Json::Bool(decision.allowed))
                    .build()
            })
            .collect(),
    ))
}

#[uniffi::export(name = "core_developer_mode_hosts_write")]
pub fn developer_mode_hosts_write(hosts: CoreDeveloperModeHosts) -> Bytes {
    write(
        Object::new()
            .put("enabled", Json::strings(&hosts.enabled))
            .put("disabledDefaults", Json::strings(&hosts.disabled_defaults))
            .build(),
    )
}

/// Max's settings, features in sorted order (their names are ASCII, so bytes sort them as Swift does).
#[uniffi::export(name = "core_max_settings_write")]
pub fn max_settings_write(settings: CoreMaxSettings) -> Bytes {
    let sorted = |names: &[String]| {
        let mut names = names.to_vec();
        names.sort();
        names
    };
    write(
        Object::new()
            .put("enabledFeatures", Json::strings(&sorted(&settings.enabled_features)))
            .put("enablesFutureFeatures", Json::Bool(settings.enables_future_features))
            .put("knownFeatures", Json::strings(&sorted(&settings.known_features)))
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::json;

    use super::*;

    const FEATURES: [&str; 7] = [
        "tidyTabs",
        "instantLinks",
        "fiveSecondPreviews",
        "askOnPage",
        "tidyTabTitles",
        "tidyDownloads",
        "commandBarAnswers",
    ];

    fn written(bytes: Bytes) -> Value {
        serde_json::from_slice(&bytes).unwrap()
    }

    /// What the app's `JSONDecoder` read and its `JSONEncoder` wrote back (`tests/fixtures/preference-cases.json.gz`);
    /// `OPENARC_PREFERENCE_FIXTURE` names a larger file.
    #[test]
    fn settings_match_the_swift_codable() {
        let path = std::env::var("OPENARC_PREFERENCE_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/preference-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let bytes = |name: &str| -> Bytes { case[name].as_str().unwrap().as_bytes().to_vec().into() };
            let features: Vec<String> = FEATURES.iter().map(|name| (*name).to_owned()).collect();
            let hosts = developer_mode_hosts_read(bytes("hosts")).map(|hosts| {
                let mut enabled = hosts.enabled.clone();
                let mut disabled = hosts.disabled_defaults.clone();
                // Swift sorts strings by their canonical form.
                let canonical = |text: &String| crate::sync::text::canonical(text).into_owned();
                enabled.sort_by_key(canonical);
                disabled.sort_by_key(canonical);
                json!({"enabled": enabled, "disabledDefaults": disabled})
            });
            let got = json!({
                "routes": written(link_routes_write(link_routes_read(bytes("routes")))),
                "searches": site_searches_read(bytes("searches")).map(|searches| written(site_searches_write(searches))),
                "decisions": written(site_permission_decisions_write(site_permission_decisions_read(bytes("decisions")))),
                "hosts": hosts,
                "max": max_settings_read(bytes("max"), features).map(|settings| written(max_settings_write(settings))),
            });
            for field in ["routes", "searches", "decisions", "hosts", "max"] {
                if got[field] != want[field] {
                    failures.push(format!("{field}: {}\n  got  {}\n  want {}", case[field], got[field], want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }
}

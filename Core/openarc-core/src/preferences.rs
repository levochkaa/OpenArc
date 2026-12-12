//! Settings the app keeps as JSON in its preferences, as `JSONEncoder` wrote them and `JSONDecoder` reads them:
//! link routes, site searches, remembered permission answers, sites in Developer Mode, Max's features, the
//! content blocker's settings and Boosts. A list with one unreadable entry reads as none, as the app's `try?`
//! decoding did. The platform stores the bytes.

use serde_json::Value;

use crate::boosts::CoreBoost;
use crate::bytes::Bytes;
use crate::content_blocking::blocker::{CoreAllowedSites, CoreContentBlockingSettings};
use crate::site_permissions::{CoreSitePermissionDecision, CoreSitePermissionKind};
use crate::site_search::CoreSiteSearch;
use crate::sync::json::{self as wire, Decoded, Format, Json, Keyed, Object};
use crate::sync::model::{CoreBoostColors, CoreBoostTextCase, CoreBoostTint};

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

/// The stored Boosts, and whether they need saving again: a Boost saved before sync got its identity while being
/// read.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreStoredBoosts {
    pub boosts: Vec<CoreBoost>,
    pub needs_save: bool,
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

/// The content blocker's settings: each list on unless turned off, and the sites allowed; `None` when the data does
/// not read.
#[uniffi::export(name = "core_content_blocking_settings_read")]
pub fn content_blocking_settings_read(data: Bytes) -> Option<CoreContentBlockingSettings> {
    let value = parse(&data).ok()?;
    let fields = Keyed::of(&value).ok()?;
    let by_kind = match fields.present("allowedSitesByKind") {
        None => Vec::new(),
        Some(Value::Object(kinds)) => kinds
            .iter()
            .map(|(kind, sites)| Some(CoreAllowedSites { kind: kind.clone(), sites: wire::strings(sites).ok()? }))
            .collect::<Option<Vec<_>>>()?,
        Some(_) => return None,
    };
    Some(CoreContentBlockingSettings {
        blocks_ads: fields.decode_if_present("blocksAds", wire::boolean).ok()?.unwrap_or(true),
        blocks_trackers: fields.decode_if_present("blocksTrackers", wire::boolean).ok()?.unwrap_or(true),
        blocks_cookie_banners: fields.decode_if_present("blocksCookieBanners", wire::boolean).ok()?.unwrap_or(true),
        allowed_sites: fields.decode_if_present("allowedSites", wire::strings).ok()?.unwrap_or_default(),
        allowed_sites_by_kind: by_kind,
    })
}

fn tint(value: &Value) -> Decoded<CoreBoostTint> {
    let fields = Keyed::of(value)?;
    Ok(CoreBoostTint {
        hue: fields.decode("hue", wire::double)?,
        saturation: fields.decode("saturation", wire::double)?,
        secondary_hue_offset: fields.decode("secondaryHueOffset", wire::double)?,
    })
}

/// A Boost's colors; each field that does not read takes its default.
fn colors(value: &Value) -> Decoded<CoreBoostColors> {
    let fields = Keyed::of(value)?;
    Ok(CoreBoostColors {
        tint: fields.lenient("tint", tint),
        inverts_lightness: fields.lenient("invertsLightness", wire::boolean).unwrap_or(false),
        contrast: fields.lenient("contrast", wire::double).unwrap_or(1.0),
        brightness: fields.lenient("brightness", wire::double).unwrap_or(1.0),
        original_saturation: fields.lenient("originalSaturation", wire::double).unwrap_or(0.0),
    })
}

fn text_case(name: &str) -> Option<CoreBoostTextCase> {
    match name {
        "capitalize" => Some(CoreBoostTextCase::Capitalize),
        "uppercase" => Some(CoreBoostTextCase::Uppercase),
        "lowercase" => Some(CoreBoostTextCase::Lowercase),
        _ => None,
    }
}

/// A new identity, as `UUID().uuidString` makes one.
fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).unwrap_or_default();
    bytes[6] = bytes[6] & 0x0F | 0x40;
    bytes[8] = bytes[8] & 0x3F | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// The stored Boosts. Fields a later version may shape differently read leniently; a Boost saved before sync gets
/// an identity, and the list needs saving again when an entry lacked the key.
#[uniffi::export(name = "core_boosts_read")]
pub fn boosts_read(data: Bytes) -> CoreStoredBoosts {
    let value = parse(&data);
    let boosts = value
        .as_ref()
        .ok()
        .and_then(|value| {
            wire::array(value, |value| {
                let fields = Keyed::of(value)?;
                Ok(CoreBoost {
                    sync_id: fields.decode_if_present("syncID", wire::string)?.unwrap_or_else(new_uuid),
                    host: fields.decode("host", wire::string)?,
                    is_enabled: fields.decode_if_present("isEnabled", wire::boolean)?.unwrap_or(true),
                    css: fields.decode_if_present("css", wire::string)?.unwrap_or_default(),
                    java_script: fields.decode_if_present("javaScript", wire::string)?.unwrap_or_default(),
                    zapped_selectors: fields.decode_if_present("zappedSelectors", wire::strings)?.unwrap_or_default(),
                    title: fields.lenient("title", wire::string),
                    colors: fields.lenient("colors", colors),
                    font_family: fields.lenient("fontFamily", wire::string),
                    text_case: fields.lenient("textCase", wire::string).and_then(|name| text_case(&name)),
                    text_zoom: fields.lenient("textZoom", wire::double),
                    script_held: fields.lenient("scriptHeld", wire::boolean).unwrap_or(false),
                })
            })
            .ok()
        })
        .unwrap_or_default();
    // `JSONSerialization`'s reading: every entry an object, one without the key; a null counts as present.
    let lacks_identity = value.ok().is_some_and(|value| match value {
        Value::Array(entries) => {
            entries.iter().all(Value::is_object) && entries.iter().any(|entry| entry.get("syncID").is_none())
        }
        _ => false,
    });
    let needs_save = !boosts.is_empty() && lacks_identity;
    CoreStoredBoosts { boosts, needs_save }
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

#[uniffi::export(name = "core_content_blocking_settings_write")]
pub fn content_blocking_settings_write(settings: CoreContentBlockingSettings) -> Bytes {
    let mut by_kind = Object::new();
    for item in &settings.allowed_sites_by_kind {
        by_kind.set(&item.kind, Json::strings(&item.sites));
    }
    write(
        Object::new()
            .put("blocksAds", Json::Bool(settings.blocks_ads))
            .put("blocksTrackers", Json::Bool(settings.blocks_trackers))
            .put("blocksCookieBanners", Json::Bool(settings.blocks_cookie_banners))
            .put("allowedSites", Json::strings(&settings.allowed_sites))
            .put("allowedSitesByKind", by_kind.build())
            .build(),
    )
}

fn colors_json(colors: &CoreBoostColors) -> Json {
    Object::new()
        .put_some(
            "tint",
            colors.tint.as_ref().map(|tint| {
                Object::new()
                    .put("hue", Json::Double(tint.hue))
                    .put("saturation", Json::Double(tint.saturation))
                    .put("secondaryHueOffset", Json::Double(tint.secondary_hue_offset))
                    .build()
            }),
        )
        .put("invertsLightness", Json::Bool(colors.inverts_lightness))
        .put("contrast", Json::Double(colors.contrast))
        .put("brightness", Json::Double(colors.brightness))
        .put("originalSaturation", Json::Double(colors.original_saturation))
        .build()
}

/// The Boosts as `JSONEncoder` wrote them, or `None` when a number is not finite, as it throws.
#[uniffi::export(name = "core_boosts_write")]
pub fn boosts_write(boosts: Vec<CoreBoost>) -> Option<Bytes> {
    let json = Json::Array(
        boosts
            .iter()
            .map(|boost| {
                Object::new()
                    .put("syncID", Json::string(&boost.sync_id))
                    .put("host", Json::string(&boost.host))
                    .put("isEnabled", Json::Bool(boost.is_enabled))
                    .put("css", Json::string(&boost.css))
                    .put("javaScript", Json::string(&boost.java_script))
                    .put("zappedSelectors", Json::strings(&boost.zapped_selectors))
                    .put_some("title", boost.title.as_deref().map(Json::string))
                    .put_some("colors", boost.colors.as_ref().map(colors_json))
                    .put_some("fontFamily", boost.font_family.as_deref().map(Json::string))
                    .put_some(
                        "textCase",
                        boost.text_case.map(|text_case| {
                            Json::string(match text_case {
                                CoreBoostTextCase::Capitalize => "capitalize",
                                CoreBoostTextCase::Uppercase => "uppercase",
                                CoreBoostTextCase::Lowercase => "lowercase",
                            })
                        }),
                    )
                    .put_some("textZoom", boost.text_zoom.map(Json::Double))
                    .put_some("scriptHeld", boost.holds_script().then_some(Json::Bool(true)))
                    .build()
            })
            .collect(),
    );
    json.write(Format::DEFAULT).ok().map(Into::into)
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

    /// The content blocker's settings and Boosts as the app read and wrote them
    /// (`tests/fixtures/preference-blocking-boost-cases.json.gz`); `OPENARC_PREFERENCE_BOOST_FIXTURE` names a larger
    /// file. An identity made while reading shows as `<generated>`.
    #[test]
    fn blocking_and_boosts_match_the_swift_codable() {
        let path = std::env::var("OPENARC_PREFERENCE_BOOST_FIXTURE").map_or_else(
            |_| crate::manifest_dir().join("tests/fixtures/preference-blocking-boost-cases.json.gz"),
            Into::into,
        );
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let text = |name: &str| case[name].as_str().unwrap().to_owned();
            let blocking = content_blocking_settings_read(text("blocking").into_bytes().into())
                .map(|settings| written(content_blocking_settings_write(settings)));
            let input: Option<Value> = crate::foundation_json::parse(text("boosts").as_bytes(), true);
            let mut stored = boosts_read(text("boosts").into_bytes().into());
            for (index, boost) in stored.boosts.iter_mut().enumerate() {
                let given = input.as_ref().and_then(|input| input.get(index)).and_then(|entry| entry.get("syncID"));
                if !given.is_some_and(Value::is_string) {
                    boost.sync_id = "<generated>".into();
                }
            }
            let got = json!({
                "blocking": blocking,
                "boosts": boosts_write(stored.boosts).map(written),
                "needsSave": stored.needs_save,
            });
            for field in ["blocking", "boosts", "needsSave"] {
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

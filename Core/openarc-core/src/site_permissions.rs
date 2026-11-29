//! What a site may use: the origin a permission is kept under, and the camera and microphone answers a
//! profile remembers for an origin. Other kinds are asked each time; the platform asks the system for its own
//! permission.

use crate::import::foundation::lowercased;
use crate::sync::text::{has_prefix, same};
use crate::web::components::UrlComponents;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreSitePermissionKind {
    Camera,
    Microphone,
    Location,
    Notifications,
    Clipboard,
    Midi,
    WindowManagement,
    LocalFonts,
    IdleDetection,
    StorageAccess,
    MultipleDownloads,
    Other,
}

impl CoreSitePermissionKind {
    fn is_media_capture(self) -> bool {
        matches!(self, Self::Camera | Self::Microphone)
    }
}

/// A profile's answer for an origin and a kind.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSitePermissionDecision {
    pub profile_id: String,
    pub origin: String,
    pub kind: CoreSitePermissionKind,
    pub allowed: bool,
}

/// The origin a page's permissions are kept under: lowercased scheme and host, and the port unless it is
/// the scheme's own.
#[uniffi::export(name = "core_site_permission_origin")]
pub fn origin(url: String) -> Option<String> {
    let components = UrlComponents::parse(&url)?;
    let scheme = lowercased(&components.scheme()?);
    let host = lowercased(&components.host()?);
    if host.is_empty() {
        return None;
    }
    let default_port = match scheme.as_str() {
        "https" => Some(443),
        "http" => Some(80),
        _ => None,
    };
    let port = components.port().filter(|port| Some(*port) != default_port);
    Some(format!("{scheme}://{host}{}", port.map(|port| format!(":{port}")).unwrap_or_default()))
}

/// An origin as a prompt shows it: its host, and its port when it has one.
#[uniffi::export(name = "core_site_permission_display_origin")]
pub fn display_origin(origin: String) -> String {
    let Some(components) = UrlComponents::parse(&origin) else {
        return origin;
    };
    let Some(host) = components.host() else {
        return origin;
    };
    components.port().map_or(host.clone(), |port| format!("{host}:{port}"))
}

const PEEK_TAB_ID_PREFIX: &str = "peek:";

/// `Int(text)`: an optional sign, then decimal digits that fit.
fn int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The Peek a request's tab ID names, as `peek:<session>`.
#[uniffi::export(name = "core_site_permission_peek_session")]
pub fn peek_session(tab_id: String) -> Option<i64> {
    if !has_prefix(&tab_id, PEEK_TAB_ID_PREFIX) {
        return None;
    }
    int(&crate::import::foundation::characters(&tab_id)[PEEK_TAB_ID_PREFIX.len()..].concat())
}

/// The profile's remembered answer for every kind a request asks for: false when one kind was refused, true
/// when every kind was allowed, `None` while one kind has no answer.
#[uniffi::export(name = "core_site_permission_remembered")]
pub fn remembered(
    request_origin: String,
    kinds: Vec<CoreSitePermissionKind>,
    profile_id: String,
    decisions: Vec<CoreSitePermissionDecision>,
) -> Option<bool> {
    let origin = origin(request_origin)?;
    let mut complete = true;
    for kind in kinds {
        let decision = decisions.iter().rev().find(|decision| {
            same(&decision.profile_id, &profile_id) && same(&decision.origin, &origin) && decision.kind == kind
        });
        match decision {
            Some(decision) if !decision.allowed => return Some(false),
            Some(_) => {}
            None => complete = false,
        }
    }
    complete.then_some(true)
}

/// The decisions with the request's camera and microphone answer replacing the profile's earlier ones for
/// the origin.
#[uniffi::export(name = "core_site_permission_recording")]
pub fn recording(
    allowed: bool,
    request_origin: String,
    kinds: Vec<CoreSitePermissionKind>,
    profile_id: String,
    decisions: Vec<CoreSitePermissionDecision>,
) -> Vec<CoreSitePermissionDecision> {
    let Some(origin) = origin(request_origin) else {
        return decisions;
    };
    let media: Vec<CoreSitePermissionKind> = kinds.into_iter().filter(|kind| kind.is_media_capture()).collect();
    let mut result: Vec<CoreSitePermissionDecision> = decisions
        .into_iter()
        .filter(|decision| {
            !(same(&decision.profile_id, &profile_id)
                && same(&decision.origin, &origin)
                && media.contains(&decision.kind))
        })
        .collect();
    result.extend(media.into_iter().map(|kind| CoreSitePermissionDecision {
        profile_id: profile_id.clone(),
        origin: origin.clone(),
        kind,
        allowed,
    }));
    result
}

/// The decisions without the profile's answers for the origin.
#[uniffi::export(name = "core_site_permission_forgetting")]
pub fn forgetting(
    decisions: Vec<CoreSitePermissionDecision>,
    profile_id: String,
    origin: String,
) -> Vec<CoreSitePermissionDecision> {
    decisions
        .into_iter()
        .filter(|decision| !(same(&decision.profile_id, &profile_id) && same(&decision.origin, &origin)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn kind(name: &str) -> CoreSitePermissionKind {
        match name {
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
            _ => CoreSitePermissionKind::Other,
        }
    }

    fn name(kind: CoreSitePermissionKind) -> &'static str {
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

    fn values(decisions: &[CoreSitePermissionDecision]) -> Value {
        json!(decisions.iter().map(|decision| json!({"profile": decision.profile_id, "origin": decision.origin, "kind": name(decision.kind), "allowed": decision.allowed})).collect::<Vec<_>>())
    }

    /// The Swift permissions' answers for made-up requests and decisions
    /// (`tests/fixtures/site-permission-cases.json.gz`).
    #[test]
    fn permissions_match_the_swift_ones() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site-permission-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            let kinds: Vec<CoreSitePermissionKind> =
                case["kinds"].as_array().unwrap().iter().map(|value| kind(value.as_str().unwrap())).collect();
            let decisions: Vec<CoreSitePermissionDecision> = case["decisions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| CoreSitePermissionDecision {
                    profile_id: text(&value["profile"]),
                    origin: text(&value["origin"]),
                    kind: kind(value["kind"].as_str().unwrap()),
                    allowed: value["allowed"].as_bool().unwrap(),
                })
                .collect();
            let request_origin = text(&case["origin"]);
            let profile = text(&case["profile"]);
            let got = json!({
                "origin": origin(request_origin.clone()),
                "display": display_origin(request_origin.clone()),
                "peek": peek_session(text(&case["tab"])),
                "remembered": remembered(request_origin.clone(), kinds.clone(), profile.clone(), decisions.clone()),
                "recordedAllow": values(&recording(true, request_origin.clone(), kinds.clone(), profile.clone(), decisions.clone())),
                "recordedBlock": values(&recording(false, request_origin.clone(), kinds.clone(), profile.clone(), decisions.clone())),
                "forgotten": values(&forgetting(decisions.clone(), profile.clone(), text(&case["forget"]))),
            });
            for (field, value) in got.as_object().unwrap() {
                if *value != want[field] {
                    failures.push(format!("case {number} {field} ({}): {value} != {}", case["origin"], want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(12)].join("\n")
        );
    }
}

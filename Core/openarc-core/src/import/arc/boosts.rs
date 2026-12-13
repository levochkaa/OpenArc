//! Arc's Boosts. Arc keeps them on its server and in the server client's local cache beside its folder
//! (`firestore/<app>/<project>/main`, a LevelDB folder): one `boosts/<id>` document per Boost with its
//! `hostPattern`, `title`, `isActive` and `data`, a JSON string of its CSS, JavaScript, zapped selectors, font,
//! text case and size, and color wheel. Each becomes an OpenArc Boost; one with JavaScript comes over turned off
//! until the person turns it on.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::firestore;
use crate::boosts::{TEXT_ZOOM_MAXIMUM, TEXT_ZOOM_MINIMUM, normalized_host};
use crate::import::foundation::{self as f};
use crate::sync::model::{CoreBoostColors, CoreBoostTextCase, CoreBoostTint};

/// The page sizes the Boost editor offers, smallest first; Arc stores a size as one of five steps.
const TEXT_ZOOM_STEPS: [f64; 5] = [0.9, 1.0, 1.1, 1.25, 1.5];
const DEFAULT_SECONDARY_HUE_OFFSET: f64 = 30.0;

/// Boosts read from the browser, ready for the store.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedBoosts {
    pub boosts: Vec<crate::boosts::CoreBoost>,
    /// How many came over turned off because they run JavaScript.
    pub scripts_turned_off: u32,
}

/// Only the cache namespace for this browser. Other apps use the same Firestore root.
pub fn cache_folders(arc_folder: &Path) -> Vec<PathBuf> {
    let (Some(parent), Some(app)) = (arc_folder.parent(), arc_folder.file_name()) else { return Vec::new() };
    let root = parent.join("firestore");
    let namespace = root.join(app);
    if root.is_symlink() || namespace.is_symlink() {
        return Vec::new();
    }
    let mut folders: Vec<PathBuf> = f::subdirectories(&namespace)
        .into_iter()
        .filter(|project| !project.is_symlink())
        .map(|project| project.join("main"))
        .filter(|main| !main.is_symlink() && main.is_dir())
        .collect();
    folders.sort();
    folders
}

/// Every Boost in the caches beside `arc_folder`.
pub fn read(arc_folder: &Path) -> CoreImportedBoosts {
    let mut imported = CoreImportedBoosts { boosts: Vec::new(), scripts_turned_off: 0 };
    for folder in cache_folders(arc_folder) {
        for document in firestore::documents(&folder, "boosts") {
            let Some(boost) = boost(&document.id, &document.fields) else { continue };
            if imported.boosts.iter().any(|known| known.sync_id == boost.sync_id) {
                continue;
            }
            if !boost.java_script.trim().is_empty() {
                imported.scripts_turned_off += 1;
            }
            imported.boosts.push(boost);
        }
    }
    imported
}

/// A Boost document as an OpenArc Boost; `None` without a site or anything to add to its pages.
pub fn boost(id: &str, fields: &serde_json::Map<String, Value>) -> Option<crate::boosts::CoreBoost> {
    let host = host(f::string(fields.get("hostPattern"))?)?;
    // `data` is a JSON string; some writers keep it as a map.
    let data = match fields.get("data") {
        Some(Value::String(text)) => f::parse_json(text.as_bytes()),
        Some(value @ Value::Object(_)) => Some(value.clone()),
        _ => None,
    };
    let data = data.as_ref().and_then(Value::as_object);
    let text = |key: &str| data.and_then(|data| f::string(data.get(key))).unwrap_or_default().to_owned();
    let css = text("css");
    let java_script = text("js");
    let zapped_selectors: Vec<String> = data
        .map(|data| f::list(data.get("zaps")).iter().filter_map(Value::as_str))
        .into_iter()
        .flatten()
        .filter(|selector| !selector.trim().is_empty())
        .map(str::to_owned)
        .collect();
    let font_family = data
        .and_then(|data| f::object(data.get("font")))
        .and_then(|font| f::string(font.get("family")))
        .and_then(f::trimmed);
    let text_case = data.and_then(|data| f::string(data.get("textTransform"))).and_then(|raw| match raw {
        "capitalize" => Some(CoreBoostTextCase::Capitalize),
        "uppercase" => Some(CoreBoostTextCase::Uppercase),
        "lowercase" => Some(CoreBoostTextCase::Lowercase),
        _ => None,
    });
    let text_zoom = data
        .and_then(|data| f::object(data.get("textZoom")))
        .and_then(|zoom| f::double(zoom.get("level")))
        .and_then(text_zoom);
    let colors = data.and_then(|data| colors(data.get("colorScheme")));
    let title = f::string(fields.get("title")).and_then(f::trimmed);
    let has_content = !css.trim().is_empty()
        || !java_script.trim().is_empty()
        || !zapped_selectors.is_empty()
        || font_family.is_some()
        || text_case.is_some()
        || text_zoom.is_some()
        || colors.is_some();
    if !has_content {
        return None;
    }
    // Kept as a boolean or as the text "true" / "false".
    let is_active = match fields.get("isActive") {
        Some(Value::String(text)) => text.trim() != "false",
        value => f::boolean(value).unwrap_or(true),
    };
    let script_held = !java_script.trim().is_empty();
    Some(crate::boosts::CoreBoost {
        sync_id: sync_id(id),
        host,
        // A script from another browser runs only once the person turns it on here.
        is_enabled: is_active && !script_held,
        script_held,
        css,
        java_script,
        zapped_selectors,
        title,
        colors,
        font_family,
        text_case,
        text_zoom,
    })
}

/// The site a host pattern names: no scheme, path or `*.` wildcard.
fn host(pattern: &str) -> Option<String> {
    let mut host = pattern.trim();
    if let Some((_, rest)) = host.split_once("://") {
        host = rest;
    }
    host = host.split(['/', '?', '#']).next().unwrap_or_default();
    host = host.trim_start_matches("*.").trim_start_matches('.');
    if host.is_empty() || host.contains('*') || host.contains(char::is_whitespace) {
        return None;
    }
    normalized_host(host.to_owned())
}

/// The Boost's identity: the browser's own, in the upper case OpenArc's identities use, so a second import of
/// the same Boost finds the first.
fn sync_id(id: &str) -> String {
    f::uppercased(id.trim())
}

/// A size step (0 to 4) or a percentage, as the page size; `None` for the site's own size.
fn text_zoom(level: f64) -> Option<f64> {
    let zoom = if (0.0..=4.0).contains(&level) && level.fract() == 0.0 {
        TEXT_ZOOM_STEPS[level as usize]
    } else if level >= 50.0 {
        level / 100.0
    } else {
        return None;
    };
    let zoom = zoom.clamp(TEXT_ZOOM_MINIMUM, TEXT_ZOOM_MAXIMUM);
    (zoom != 1.0).then_some(zoom)
}

/// The color wheel's hue, saturation and second color, inverted lightness and kept saturation;
/// `None` for the site's own colors.
fn colors(scheme: Option<&Value>) -> Option<CoreBoostColors> {
    let wheel = f::object(f::object(scheme)?.get("colorWheelDriven"))?;
    // Swift writes an enum's payload under `_0`.
    let wheel = f::object(wheel.get("_0")).unwrap_or(wheel);
    let hue = f::double(wheel.get("primaryHueDegrees"))?;
    let mut saturation = f::double(wheel.get("primarySaturation")).unwrap_or(0.0);
    if saturation > 1.0 {
        saturation /= 100.0;
    }
    let offset = f::double(wheel.get("secondaryHueOffset")).unwrap_or(DEFAULT_SECONDARY_HUE_OFFSET);
    let advanced = f::object(wheel.get("advancedSettings"));
    // Settings kept per appearance take the light one.
    let advanced = advanced.and_then(|settings| f::object(settings.get("light"))).or(advanced);
    let mut original = advanced.and_then(|settings| f::double(settings.get("preservedSaturation"))).unwrap_or(0.0);
    if original > 1.0 {
        original /= 100.0;
    }
    Some(CoreBoostColors {
        tint: (saturation > 0.0).then(|| CoreBoostTint {
            hue: crate::boosts::normalized_hue(hue),
            saturation: saturation.clamp(0.0, 1.0),
            secondary_hue_offset: offset,
        }),
        inverts_lightness: f::boolean(wheel.get("invertLightness")).unwrap_or(false),
        contrast: 1.0,
        brightness: 1.0,
        original_saturation: original.clamp(0.0, 1.0),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_the_imported_browsers_cache_is_read() {
        let home = std::env::temp_dir().join(format!("openarc-boost-import-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let other = home.join("firestore/OtherApp/project/main");
        let own = home.join("firestore/Arc/project/main");
        std::fs::create_dir_all(&other).unwrap();
        assert!(cache_folders(&home.join("Arc")).is_empty());
        std::fs::create_dir_all(&own).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&other, home.join("firestore/Arc/linked")).unwrap();
        assert_eq!(cache_folders(&home.join("Arc")), [own]);
        std::fs::remove_dir_all(home).unwrap();
    }

    fn fields(value: Value) -> serde_json::Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn a_boost_keeps_its_rules_and_a_script_comes_over_off() {
        let data = json!({
            "css": "body { margin: 0 }",
            "js": "console.log(1)",
            "zaps": [".ad", " "],
            "font": {"family": "Georgia"},
            "textTransform": "uppercase",
            "textZoom": {"level": 3},
            "colorScheme": {"colorWheelDriven": {"_0": {
                "primaryHueDegrees": 400.0, "primarySaturation": 0.6, "secondaryHueOffset": 20.0,
                "invertLightness": true, "advancedSettings": {"preservedSaturation": 0.25}
            }}}
        });
        let boost = boost(
            "0d4c-aa",
            &fields(json!({
                "hostPattern": "https://www.Example.com/path",
                "title": " Reader ",
                "isActive": true,
                "data": data.to_string(),
            })),
        )
        .expect("a boost");
        assert_eq!(boost.sync_id, "0D4C-AA");
        assert_eq!(boost.host, "example.com");
        assert!(!boost.is_enabled);
        assert_eq!(boost.zapped_selectors, vec![".ad"]);
        assert_eq!(boost.title.as_deref(), Some("Reader"));
        assert_eq!(boost.font_family.as_deref(), Some("Georgia"));
        assert_eq!(boost.text_case, Some(CoreBoostTextCase::Uppercase));
        assert_eq!(boost.text_zoom, Some(1.25));
        let colors = boost.colors.expect("colors");
        assert!(colors.inverts_lightness);
        assert_eq!(colors.original_saturation, 0.25);
        let tint = colors.tint.expect("a tint");
        assert_eq!((tint.hue, tint.saturation, tint.secondary_hue_offset), (40.0, 0.6, 20.0));
    }

    #[test]
    fn sync_cannot_enable_an_imported_script_before_local_approval() {
        use crate::boosts::{boost_sync_merged, boost_sync_record};
        use crate::sync::boosts::{CoreSyncBoostLive, CoreSyncBoostState};

        let imported = boost("a", &fields(json!({"hostPattern": "x.org", "data": {"js": "alert(1)"}}))).unwrap();
        let mut record = boost_sync_record(imported.clone());
        record.is_enabled = true;
        let mut state = CoreSyncBoostState::default();
        state.live.insert(imported.sync_id.clone(), CoreSyncBoostLive { rank: 0, record });
        let merged = boost_sync_merged(vec![imported], state);
        assert!(merged[0].holds_script());
    }

    #[test]
    fn a_style_only_boost_stays_on_unless_it_was_off() {
        let on = boost("a", &fields(json!({"hostPattern": "*.news.site", "data": "{\"zaps\":[\"#x\"]}"}))).unwrap();
        assert!(on.is_enabled && !on.script_held);
        assert_eq!(on.host, "news.site");
        let off = boost("b", &fields(json!({"hostPattern": "x.org", "isActive": false, "data": {"css": "a{}"}})));
        assert!(!off.unwrap().is_enabled);
        let off = boost("b", &fields(json!({"hostPattern": "x.org", "isActive": "false", "data": {"css": "a{}"}})));
        assert!(!off.unwrap().is_enabled);
        assert_eq!(boost("c", &fields(json!({"hostPattern": "x.org", "data": "{}"}))), None);
        assert_eq!(boost("d", &fields(json!({"data": "{\"css\":\"a{}\"}"}))), None);
    }

    #[test]
    fn sizes_read_as_steps_or_percentages() {
        assert_eq!(text_zoom(0.0), Some(0.9));
        assert_eq!(text_zoom(1.0), None);
        assert_eq!(text_zoom(4.0), Some(1.5));
        assert_eq!(text_zoom(110.0), Some(1.1));
        assert_eq!(text_zoom(300.0), Some(1.5));
        assert_eq!(text_zoom(-2.0), None);
    }
}

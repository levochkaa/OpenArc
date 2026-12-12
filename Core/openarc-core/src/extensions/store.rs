//! Web extensions from the Chrome Web Store and Firefox Add-ons: which store page names which extension, the
//! addresses a package and its updates come from, the answers of Google's update service and Mozilla's API,
//! version order, and when to check for updates. The platform downloads, verifies and loads packages.

use crate::bytes::Bytes;
use std::cmp::Ordering;

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use serde_json::Value;

use super::xml;
use crate::import::foundation as f;
use crate::web::components::{UrlComponents, percent_decode};

/// The Chromium version WebKit pages name to Google's update service, which serves only packages that run on it.
pub const CHROMIUM_VERSION: &str = "160.0.8195.19";

/// Updates are checked on launch, about once a day: a little under a day, so a check on each morning's launch
/// still runs.
pub const UPDATE_INTERVAL: f64 = 23.0 * 60.0 * 60.0;

/// Where an extension came from, which decides how it installs and updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreWebExtensionSource {
    ChromeWebStore,
    FirefoxAddons,
    /// Installed by Chromium in the Mac profile; WebKit pages load it read-only.
    ChromiumProfile,
}

/// An extension's page in a store: the Chrome Web Store's ID, or an AMO slug, numeric ID or GUID.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreWebExtensionStoreItem {
    pub source: CoreWebExtensionSource,
    pub identifier: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreWebExtensionVersion {
    pub id: String,
    pub version: String,
}

/// A newer version Google's update service offers.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreChromeExtensionUpdate {
    pub id: String,
    pub version: String,
    pub codebase: String,
    pub sha256: Option<String>,
}

/// The parts of an AMO add-on record an install needs.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAmoAddon {
    pub guid: String,
    pub slug: String,
    pub version: String,
    pub file_url: String,
    pub file_hash: String,
    pub file_size: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreAmoAddonError {
    #[error("the add-on record cannot be read")]
    Unreadable,
}

/// `URL.pathComponents` without the root: the path split at its slashes, then each part percent-decoded, so an
/// encoded slash stays inside its part.
fn path_components(components: &UrlComponents) -> Vec<String> {
    components
        .percent_encoded_path()
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| percent_decode(part, &[]).unwrap_or_else(|| part.to_owned()))
        .collect()
}

/// The lowercased host of an `https` address, as `URL.host()` spells it.
fn https_host(components: &UrlComponents) -> Option<String> {
    if f::lowercased(&components.scheme()?) != "https" {
        return None;
    }
    Some(f::lowercased(&components.percent_encoded_host()?))
}

pub fn is_chrome_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|byte| (b'a'..=b'p').contains(&byte))
}

/// `CharacterSet.alphanumerics`: letters, marks and numbers.
fn is_alphanumeric(character: char) -> bool {
    if character.is_ascii() {
        return character.is_ascii_alphanumeric();
    }
    use GeneralCategory::*;
    matches!(
        CodePointMapData::<GeneralCategory>::new().get(character),
        UppercaseLetter
            | LowercaseLetter
            | TitlecaseLetter
            | ModifierLetter
            | OtherLetter
            | NonspacingMark
            | SpacingMark
            | EnclosingMark
            | DecimalNumber
            | LetterNumber
            | OtherNumber
    )
}

/// AMO slugs are letters, digits, `-` and `_`; numeric IDs and GUIDs (`name@domain` or `{uuid}`) name the same
/// add-ons.
pub fn is_addon_slug(text: &str) -> bool {
    !text.is_empty()
        && f::character_count(text) <= 256
        && text.chars().all(|character| is_alphanumeric(character) || "-_.@{}+".contains(character))
}

/// `addingPercentEncoding(withAllowedCharacters:)` with letters, digits and `extra` allowed: Foundation
/// encodes every character outside ASCII, whatever the set allows.
fn encoded(text: &str, extra: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii_alphanumeric() || extra.contains(character) {
            output.push(character);
        } else {
            let mut bytes = [0; 4];
            for byte in character.encode_utf8(&mut bytes).bytes() {
                output.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    output
}

/// The item a store page shows; `None` for other pages.
pub fn store_item(page_url: &str) -> Option<CoreWebExtensionStoreItem> {
    let components = UrlComponents::parse(page_url)?;
    let host = https_host(&components)?;
    let parts = path_components(&components);
    let item = |source, identifier: &str| Some(CoreWebExtensionStoreItem { source, identifier: identifier.to_owned() });
    match host.as_str() {
        "chromewebstore.google.com" => {
            if parts.first().map(String::as_str) != Some("detail") {
                return None;
            }
            let id = parts[1..].iter().rev().find(|part| is_chrome_id(part))?;
            item(CoreWebExtensionSource::ChromeWebStore, id)
        }
        "chrome.google.com" => {
            if parts.len() < 2 || parts[0] != "webstore" || parts[1] != "detail" {
                return None;
            }
            let id = parts[2..].iter().rev().find(|part| is_chrome_id(part))?;
            item(CoreWebExtensionSource::ChromeWebStore, id)
        }
        "addons.mozilla.org" => {
            let addon = parts.iter().position(|part| part == "addon")?;
            if addon == 0 || !matches!(parts[addon - 1].as_str(), "firefox" | "android") || addon + 1 >= parts.len() {
                return None;
            }
            let slug = &parts[addon + 1];
            is_addon_slug(slug).then(|| CoreWebExtensionStoreItem {
                source: CoreWebExtensionSource::FirefoxAddons,
                identifier: slug.clone(),
            })
        }
        _ => None,
    }
}

pub fn chrome_download_url(id: &str) -> Option<String> {
    if !is_chrome_id(id) {
        return None;
    }
    f::url_string(&format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={CHROMIUM_VERSION}&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
    ))
}

/// One request asks about every installed Chrome Web Store extension. Each `x` carries its own query, whose
/// `=` and `&` stay encoded.
pub fn chrome_update_check_url(versions: &[CoreWebExtensionVersion]) -> Option<String> {
    let mut query = format!("response=updatecheck&prodversion={CHROMIUM_VERSION}&acceptformat=crx3");
    for entry in versions.iter().filter(|entry| is_chrome_id(&entry.id)) {
        query += &format!("&x=id%3D{}%26v%3D{}%26uc", entry.id, encoded(&entry.version, "."));
    }
    f::url_string(&format!("https://clients2.google.com/service/update2/crx?{query}"))
}

pub fn amo_addon_url(identifier: &str) -> Option<String> {
    if !is_addon_slug(identifier) {
        return None;
    }
    f::url_string(&format!("https://addons.mozilla.org/api/v5/addons/addon/{}/", encoded(identifier, "-_.")))
}

/// The package's address: Google's update service for the Chrome Web Store, the add-on's API record for AMO.
pub fn metadata_url(item: &CoreWebExtensionStoreItem) -> Option<String> {
    match item.source {
        CoreWebExtensionSource::ChromeWebStore => chrome_download_url(&item.identifier),
        CoreWebExtensionSource::FirefoxAddons => amo_addon_url(&item.identifier),
        CoreWebExtensionSource::ChromiumProfile => None,
    }
}

/// Whether a download may come from this address: HTTPS on Google's or Mozilla's hosts.
pub fn is_trusted_download(url: &str, source: CoreWebExtensionSource) -> bool {
    let Some(host) = UrlComponents::parse(url).and_then(|components| https_host(&components)) else { return false };
    let suffixes: &[&str] = match source {
        CoreWebExtensionSource::ChromeWebStore => &["google.com", "googleusercontent.com", "gvt1.com"],
        CoreWebExtensionSource::FirefoxAddons => &["mozilla.org", "mozilla.net"],
        CoreWebExtensionSource::ChromiumProfile => &[],
    };
    suffixes.iter().any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

/// Google's update service answer: per extension, a newer version and its package address, or nothing. A
/// document that stops being well-formed keeps the updates before the fault, as `XMLParser` reports them.
pub fn chrome_updates(data: &[u8]) -> Vec<CoreChromeExtensionUpdate> {
    let mut updates = Vec::new();
    let mut app_id: Option<String> = None;
    xml::parse(data, |event| match event {
        xml::Event::Start { name, attributes } => match name {
            "app" => app_id = xml::attribute(&attributes, "appid").map(str::to_owned),
            "updatecheck" => {
                let (Some(id), Some("ok"), Some(version), Some(codebase)) = (
                    app_id.as_ref(),
                    xml::attribute(&attributes, "status"),
                    xml::attribute(&attributes, "version"),
                    xml::attribute(&attributes, "codebase").and_then(f::url_string),
                ) else {
                    return;
                };
                updates.push(CoreChromeExtensionUpdate {
                    id: id.clone(),
                    version: version.to_owned(),
                    codebase,
                    sha256: xml::attribute(&attributes, "hash_sha256").map(str::to_owned),
                });
            }
            _ => {}
        },
        xml::Event::End { name } => {
            if name == "app" {
                app_id = None;
            }
        }
        xml::Event::Text(_) => {}
    });
    updates
}

/// `JSONDecoder`'s `String`: only a JSON string.
fn string(value: Option<&Value>) -> Result<String, CoreAmoAddonError> {
    value.and_then(Value::as_str).map(str::to_owned).ok_or(CoreAmoAddonError::Unreadable)
}

/// `JSONDecoder`'s `Int?`: absent or null is `nil`; a number must be whole and fit.
fn optional_int(value: Option<&Value>) -> Result<Option<i64>, CoreAmoAddonError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            if let Some(whole) = number.as_i64() {
                return Ok(Some(whole));
            }
            let double = number.as_f64().ok_or(CoreAmoAddonError::Unreadable)?;
            let whole = double as i64;
            if double.fract() == 0.0 && (whole as f64) == double && double.abs() < 9.223_372_036_854_776e18 {
                Ok(Some(whole))
            } else {
                Err(CoreAmoAddonError::Unreadable)
            }
        }
        Some(_) => Err(CoreAmoAddonError::Unreadable),
    }
}

/// An AMO add-on record, as `JSONDecoder` reads `guid`, `slug` and `current_version`.
pub fn amo_addon(data: &[u8]) -> Result<CoreAmoAddon, CoreAmoAddonError> {
    let root = crate::foundation_json::parse(data, true).ok_or(CoreAmoAddonError::Unreadable)?;
    let object = root.as_object().ok_or(CoreAmoAddonError::Unreadable)?;
    let version = object.get("current_version").and_then(Value::as_object).ok_or(CoreAmoAddonError::Unreadable)?;
    let file = version.get("file").and_then(Value::as_object).ok_or(CoreAmoAddonError::Unreadable)?;
    let file_url = f::url_string(&string(file.get("url"))?).ok_or(CoreAmoAddonError::Unreadable)?;
    Ok(CoreAmoAddon {
        guid: string(object.get("guid"))?,
        slug: string(object.get("slug"))?,
        version: string(version.get("version"))?,
        file_url,
        file_hash: string(file.get("hash"))?,
        file_size: optional_int(file.get("size"))?,
    })
}

/// The value of a decimal digit of any script: Unicode keeps each script's digits as one run from zero to nine.
fn digit_value(character: char) -> Option<u32> {
    if character.is_ascii_digit() {
        return Some(u32::from(character) - u32::from('0'));
    }
    let categories = CodePointMapData::<GeneralCategory>::new();
    if categories.get(character) != GeneralCategory::DecimalNumber {
        return None;
    }
    let mut start = u32::from(character);
    while start > 0
        && char::from_u32(start - 1).is_some_and(|previous| categories.get(previous) == GeneralCategory::DecimalNumber)
    {
        start -= 1;
    }
    Some((u32::from(character) - start) % 10)
}

/// The text's scalars with each one's digit value: a digit that a mark or joiner extends into a longer
/// character counts as a plain character.
fn numeric_scalars(text: &str) -> Vec<(char, Option<u32>)> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut scalars = Vec::with_capacity(text.len());
    for character in text.graphemes(true) {
        let mut chars = character.chars();
        match (chars.next(), chars.next()) {
            (Some(only), None) => scalars.push((only, digit_value(only))),
            _ => scalars.extend(character.chars().map(|scalar| (scalar, None))),
        }
    }
    scalars
}

/// `compare(_:options: .numeric)`: canonically equivalent text is equal, runs of digits compare by value and
/// everything else by code point. Unlike Foundation, Roman, circled, superscript and Han numerals compare as
/// characters, not by their values.
pub fn numeric_order(left: &str, right: &str) -> Ordering {
    let (left, right) = (crate::sync::text::canonical(left), crate::sync::text::canonical(right));
    let (left, right) = (numeric_scalars(&left), numeric_scalars(&right));
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if left[i].1.is_some() && right[j].1.is_some() {
            let run = |text: &[(char, Option<u32>)], mut index: usize| {
                let mut digits = Vec::new();
                while let Some(value) = text.get(index).and_then(|scalar| scalar.1) {
                    if !(digits.is_empty() && value == 0) {
                        digits.push(value);
                    }
                    index += 1;
                }
                (digits, index)
            };
            let ((left_digits, next_i), (right_digits, next_j)) = (run(&left, i), run(&right, j));
            let order = left_digits.len().cmp(&right_digits.len()).then_with(|| left_digits.cmp(&right_digits));
            if order != Ordering::Equal {
                return order;
            }
            (i, j) = (next_i, next_j);
            continue;
        }
        let order = left[i].0.cmp(&right[j].0);
        if order != Ordering::Equal {
            return order;
        }
        i += 1;
        j += 1;
    }
    match (i < left.len(), j < right.len()) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => Ordering::Equal,
    }
}

/// Dotted versions compare part by part, numbers as numbers: `4.9.135` is newer than `4.9.99`.
pub fn is_newer(candidate: &str, installed: &str) -> bool {
    numeric_order(candidate, installed) == Ordering::Greater
}

/// Due when never checked, a day has passed, or the clock went back. Times are seconds on one clock.
pub fn update_is_due(last_check: Option<f64>, now: f64, interval: f64) -> bool {
    let Some(last_check) = last_check else { return true };
    let elapsed = now - last_check;
    elapsed >= interval || elapsed < 0.0
}

/// When the next check is due.
pub fn next_update_check(last_check: Option<f64>, now: f64, interval: f64) -> f64 {
    match last_check {
        Some(last_check) if !update_is_due(Some(last_check), now, interval) => last_check + interval,
        _ => now,
    }
}

#[uniffi::export(name = "core_web_extension_chromium_version")]
pub fn web_extension_chromium_version() -> String {
    CHROMIUM_VERSION.to_owned()
}

#[uniffi::export(name = "core_web_extension_store_item")]
pub fn web_extension_store_item(page_url: String) -> Option<CoreWebExtensionStoreItem> {
    store_item(&page_url)
}

#[uniffi::export(name = "core_web_extension_is_chrome_id")]
pub fn web_extension_is_chrome_id(text: String) -> bool {
    is_chrome_id(&text)
}

#[uniffi::export(name = "core_web_extension_is_addon_slug")]
pub fn web_extension_is_addon_slug(text: String) -> bool {
    is_addon_slug(&text)
}

#[uniffi::export(name = "core_web_extension_chrome_download_url")]
pub fn web_extension_chrome_download_url(id: String) -> Option<String> {
    chrome_download_url(&id)
}

#[uniffi::export(name = "core_web_extension_chrome_update_check_url")]
pub fn web_extension_chrome_update_check_url(versions: Vec<CoreWebExtensionVersion>) -> Option<String> {
    chrome_update_check_url(&versions)
}

#[uniffi::export(name = "core_web_extension_amo_addon_url")]
pub fn web_extension_amo_addon_url(identifier: String) -> Option<String> {
    amo_addon_url(&identifier)
}

#[uniffi::export(name = "core_web_extension_metadata_url")]
pub fn web_extension_metadata_url(item: CoreWebExtensionStoreItem) -> Option<String> {
    metadata_url(&item)
}

#[uniffi::export(name = "core_web_extension_is_trusted_download")]
pub fn web_extension_is_trusted_download(url: String, source: CoreWebExtensionSource) -> bool {
    is_trusted_download(&url, source)
}

#[uniffi::export(name = "core_web_extension_chrome_updates")]
pub fn web_extension_chrome_updates(data: Bytes) -> Vec<CoreChromeExtensionUpdate> {
    chrome_updates(&data)
}

#[uniffi::export(name = "core_web_extension_amo_addon")]
pub fn web_extension_amo_addon(data: Bytes) -> Result<CoreAmoAddon, CoreAmoAddonError> {
    amo_addon(&data)
}

#[uniffi::export(name = "core_web_extension_is_newer")]
pub fn web_extension_is_newer(candidate: String, installed: String) -> bool {
    is_newer(&candidate, &installed)
}

#[uniffi::export(name = "core_web_extension_update_interval")]
pub fn web_extension_update_interval() -> f64 {
    UPDATE_INTERVAL
}

#[uniffi::export(name = "core_web_extension_update_is_due")]
pub fn web_extension_update_is_due(last_check: Option<f64>, now: f64, interval: f64) -> bool {
    update_is_due(last_check, now, interval)
}

#[uniffi::export(name = "core_web_extension_next_update_check")]
pub fn web_extension_next_update_check(last_check: Option<f64>, now: f64, interval: f64) -> f64 {
    next_update_check(last_check, now, interval)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_foundation_numeric_compare() {
        assert!(is_newer("4.9.135", "4.9.99"));
        assert!(is_newer("1.10", "1.9.9"));
        assert!(!is_newer("1.0", "1.0"));
        assert!(!is_newer("1.0", "1.0.1"));
        assert_eq!(numeric_order("1.01", "1.1"), Ordering::Equal);
        assert_eq!(numeric_order("\u{661}", "1"), Ordering::Equal);
        assert_eq!(numeric_order("\u{E9}", "e\u{301}"), Ordering::Equal);
        assert_eq!(numeric_order("x", "x\u{0}"), Ordering::Less);
        // A digit with a mark is a character: "1\u{301}" follows "10" and precedes "9".
        assert_eq!(numeric_order("1\u{301}", "10"), Ordering::Greater);
        assert_eq!(numeric_order("1\u{301}", "9"), Ordering::Less);
    }

    /// The answers of the Swift store code for made-up pages, identifiers, update answers, add-on records and
    /// versions (`tests/fixtures/web-extension-store-cases.json.gz`).
    #[test]
    fn answers_match_the_swift_store() {
        use std::io::Read;

        use serde_json::json;

        let path = crate::manifest_dir().join("tests/fixtures/web-extension-store-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        // The store's addresses name the engine's Chromium version, which moves with each engine update: the
        // recorded answers are read with this build's.
        let text = with_chromium_version(&text);
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let (cases, expected) = (&fixture["cases"], &fixture["expected"]);
        let strings = |key: &str| -> Vec<String> {
            cases[key].as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
        };
        let source = |name: &str| match name {
            "chromeWebStore" => CoreWebExtensionSource::ChromeWebStore,
            "firefoxAddons" => CoreWebExtensionSource::FirefoxAddons,
            _ => CoreWebExtensionSource::ChromiumProfile,
        };
        let source_name = |source: CoreWebExtensionSource| match source {
            CoreWebExtensionSource::ChromeWebStore => "chromeWebStore",
            CoreWebExtensionSource::FirefoxAddons => "firefoxAddons",
            CoreWebExtensionSource::ChromiumProfile => "chromiumProfile",
        };
        let mut got = serde_json::Map::new();
        got.insert(
            "pages".into(),
            strings("pages")
                .iter()
                .map(|page| {
                    if f::url_string(page).is_none() {
                        return json!("<no url>");
                    }
                    store_item(page).map_or(Value::Null, |item| {
                        json!({"source": source_name(item.source), "id": item.identifier, "metadata": metadata_url(&item)})
                    })
                })
                .collect(),
        );
        let texts = strings("texts");
        got.insert("chromeIDs".into(), texts.iter().map(|text| json!(is_chrome_id(text))).collect());
        got.insert("slugs".into(), texts.iter().map(|text| json!(is_addon_slug(text))).collect());
        got.insert("downloads".into(), texts.iter().map(|text| json!(chrome_download_url(text))).collect());
        got.insert("amo".into(), texts.iter().map(|text| json!(amo_addon_url(text))).collect());
        got.insert(
            "checks".into(),
            cases["checks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|list| {
                    let versions: Vec<CoreWebExtensionVersion> = list
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|pair| CoreWebExtensionVersion {
                            id: pair[0].as_str().unwrap().to_owned(),
                            version: pair[1].as_str().unwrap().to_owned(),
                        })
                        .collect();
                    json!(chrome_update_check_url(&versions))
                })
                .collect(),
        );
        got.insert(
            "trusted".into(),
            cases["trusted"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| json!(is_trusted_download(pair[0].as_str().unwrap(), source(pair[1].as_str().unwrap()))))
                .collect(),
        );
        got.insert(
            "xml".into(),
            strings("xml")
                .iter()
                .map(|document| {
                    Value::Array(
                        chrome_updates(document.as_bytes())
                            .iter()
                            .map(|update| {
                                json!({"id": update.id, "version": update.version, "codebase": update.codebase, "sha256": update.sha256})
                            })
                            .collect(),
                    )
                })
                .collect(),
        );
        got.insert(
            "json".into(),
            strings("json")
                .iter()
                .map(|document| {
                    amo_addon(document.as_bytes()).map_or(Value::Null, |addon| {
                        json!({"guid": addon.guid, "slug": addon.slug, "version": addon.version, "url": addon.file_url,
                            "hash": addon.file_hash, "size": addon.file_size})
                    })
                })
                .collect(),
        );
        got.insert(
            "versions".into(),
            cases["versions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| json!(is_newer(pair[0].as_str().unwrap(), pair[1].as_str().unwrap())))
                .collect(),
        );
        got.insert(
            "schedule".into(),
            cases["schedule"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| {
                    let (last, now) = (pair[0].as_f64(), pair[1].as_f64().unwrap());
                    json!({"due": update_is_due(last, now, UPDATE_INTERVAL), "next": next_update_check(last, now, UPDATE_INTERVAL)})
                })
                .collect(),
        );
        let mut failures = Vec::new();
        for (key, answers) in expected.as_object().unwrap() {
            let got = got[key].as_array().unwrap();
            assert_eq!(got.len(), answers.as_array().unwrap().len(), "{key}");
            for (index, (left, right)) in got.iter().zip(answers.as_array().unwrap()).enumerate() {
                let same = match (left.as_f64(), right.as_f64()) {
                    (Some(left), Some(right)) => left == right,
                    _ => left == right,
                };
                if !same && !(left.is_object() && right.is_object() && numbers_equal(left, right)) {
                    failures.push(format!("{key} {index}: {left} != {right}"));
                }
            }
        }
        assert!(failures.is_empty(), "{} differences:\n{}", failures.len(), failures.join("\n"));
    }

    /// `text` with every `prodversion=` naming this build's Chromium version.
    fn with_chromium_version(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find("prodversion=") {
            let (before, after) = rest.split_at(at + "prodversion=".len());
            out.push_str(before);
            out.push_str(CHROMIUM_VERSION);
            rest = after.trim_start_matches(|character: char| character.is_ascii_digit() || character == '.');
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn recorded_addresses_take_this_builds_chromium_version() {
        assert_eq!(
            with_chromium_version("a?prodversion=158.0.8127.108&b prodversion=1.2"),
            format!("a?prodversion={CHROMIUM_VERSION}&b prodversion={CHROMIUM_VERSION}")
        );
    }

    /// Objects equal with numbers compared by value.
    fn numbers_equal(left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len()
                    && left.iter().all(|(key, value)| right.get(key).is_some_and(|other| numbers_equal(value, other)))
            }
            (Value::Number(left), Value::Number(right)) => match (left.as_f64(), right.as_f64()) {
                (Some(left), Some(right)) => crate::fixture_numbers_agree(left, right),
                (left, right) => left == right,
            },
            _ => left == right,
        }
    }
}

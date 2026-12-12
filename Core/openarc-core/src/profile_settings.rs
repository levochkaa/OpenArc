//! Settings each profile keeps for itself: the search engine and whether it suggests, the folder downloads go to and
//! the app new documents start in. The platform stores them as one JSON object, by profile folder:
//! `{"Default": {"searchEngine": "google", "searchSuggestions": true, "downloadDirectory": "", "newDocumentsApp":
//! "googleDocs"}}`. A profile without a value of its own takes the app-wide one these settings had before profiles
//! kept their own, so after the update every profile starts from what was set.

use serde_json::{Map, Value, json};

const SEARCH_ENGINE: &str = "searchEngine";
const SEARCH_SUGGESTIONS: &str = "searchSuggestions";
const DOWNLOAD_DIRECTORY: &str = "downloadDirectory";
const NEW_DOCUMENTS_APP: &str = "newDocumentsApp";

/// One profile's settings, with the values the platform stores (`BrowserSearchEngine`'s and
/// `BrowserNewDocumentsApp`'s raw values).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProfileSettings {
    pub search_engine: String,
    pub search_suggestions: bool,
    /// The folder downloads go to; empty for the system's Downloads folder.
    pub download_directory: String,
    pub new_documents_app: String,
}

fn object(stored: Option<&str>) -> Map<String, Value> {
    stored
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

/// The settings of `profile`: its own values where it has them, else `fallback`'s (the app-wide values).
#[uniffi::export(name = "core_profile_settings_read")]
pub fn read(stored: Option<String>, profile: String, fallback: CoreProfileSettings) -> CoreProfileSettings {
    let all = object(stored.as_deref());
    let Some(own) = all.get(&profile).and_then(Value::as_object) else { return fallback };
    let text = |key: &str, fallback: String| own.get(key).and_then(Value::as_str).map_or(fallback, str::to_owned);
    CoreProfileSettings {
        search_engine: text(SEARCH_ENGINE, fallback.search_engine),
        search_suggestions: own.get(SEARCH_SUGGESTIONS).and_then(Value::as_bool).unwrap_or(fallback.search_suggestions),
        download_directory: text(DOWNLOAD_DIRECTORY, fallback.download_directory),
        new_documents_app: text(NEW_DOCUMENTS_APP, fallback.new_documents_app),
    }
}

/// The stored object with `profile`'s settings set to `settings`, the other profiles' kept.
#[uniffi::export(name = "core_profile_settings_write")]
pub fn write(stored: Option<String>, profile: String, settings: CoreProfileSettings) -> String {
    let mut all = object(stored.as_deref());
    all.insert(
        profile,
        json!({
            SEARCH_ENGINE: settings.search_engine,
            SEARCH_SUGGESTIONS: settings.search_suggestions,
            DOWNLOAD_DIRECTORY: settings.download_directory,
            NEW_DOCUMENTS_APP: settings.new_documents_app,
        }),
    );
    Value::Object(all).to_string()
}

/// The stored object without a deleted profile's settings.
#[uniffi::export(name = "core_profile_settings_remove")]
pub fn remove(stored: Option<String>, profile: String) -> String {
    let mut all = object(stored.as_deref());
    all.remove(&profile);
    Value::Object(all).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_wide() -> CoreProfileSettings {
        CoreProfileSettings {
            search_engine: "duckDuckGo".into(),
            search_suggestions: false,
            download_directory: "/Users/a/Desktop".into(),
            new_documents_app: "notion".into(),
        }
    }

    #[test]
    fn a_profile_without_its_own_settings_takes_the_app_wide_ones() {
        assert_eq!(read(None, "Default".into(), app_wide()), app_wide());
        assert_eq!(read(Some("not json".into()), "Profile 2".into(), app_wide()), app_wide());
    }

    #[test]
    fn each_profile_keeps_its_own() {
        let work = CoreProfileSettings {
            search_engine: "google".into(),
            search_suggestions: true,
            download_directory: String::new(),
            new_documents_app: "word".into(),
        };
        let stored = write(None, "Profile 2".into(), work.clone());
        assert_eq!(read(Some(stored.clone()), "Profile 2".into(), app_wide()), work);
        assert_eq!(read(Some(stored.clone()), "Default".into(), app_wide()), app_wide());
        let stored = write(Some(stored), "Default".into(), app_wide());
        assert_eq!(read(Some(stored.clone()), "Profile 2".into(), app_wide()), work);
        let stored = remove(Some(stored), "Profile 2".into());
        assert_eq!(read(Some(stored), "Profile 2".into(), app_wide()), app_wide());
    }

    #[test]
    fn a_missing_value_falls_back_alone() {
        let stored = r#"{"Default": {"searchEngine": "brave"}}"#.to_owned();
        let settings = read(Some(stored), "Default".into(), app_wide());
        assert_eq!(settings.search_engine, "brave");
        assert_eq!(settings.new_documents_app, "notion");
        assert!(!settings.search_suggestions);
    }
}

//! The profile's extensions, as the engine lists them for the Mac app (`BrowserChromiumExtensionManager`), and the
//! ones pinned beside Copy Link (`browser.extensions.pinnedExtensionIDs`, the Mac app's setting).

use std::sync::Arc;

// Apple's native messaging helper accepts only browsers approved by macOS. A passkey
// entitlement does not extend this list. Keep the installation intact until the helper is supported.
#[cfg(any(target_os = "macos", test))]
pub(crate) const ICLOUD_PASSWORDS: [&str; 2] = ["pejdijmoenmkgeppbflobdenhhabjlaj", "mfbcdcnpokpoajjciilocoachedjkima"];

#[cfg(target_os = "macos")]
pub(crate) const ICLOUD_HELPER_SUPPORTED: bool = false;

#[cfg(any(target_os = "macos", test))]
fn change_for_helper(supported: bool, enabled: bool, suspended: bool) -> Option<bool> {
    match (supported, enabled, suspended) {
        (false, true, _) => Some(false),
        (true, false, true) => Some(true),
        _ => None,
    }
}

/// Record only extensions disabled by the browser. A user's prior choice stays off.
/// Match the installed version on restore so an update never silently grants new permissions.
#[cfg(target_os = "macos")]
pub(crate) fn installed_on_mac(profile: &str) -> Option<String> {
    use crate::ui::settings::prefs;
    let json = openarc_chrome::installed_extensions(profile)?;
    let mut items = serde_json::from_str::<Vec<serde_json::Value>>(&json).ok()?;
    let mut changed = false;
    for id in ICLOUD_PASSWORDS {
        let key = format!("browser.extensions.suspended.{profile}.{id}");
        let suspended = prefs::text(&key);
        let Some(item) = items.iter_mut().find(|item| item["id"] == id) else {
            if suspended.is_some() {
                prefs::set_text(&key, None);
            }
            continue;
        };
        let Some(enabled) = item["isEnabled"].as_bool() else { continue };
        let version = item["version"].as_str();
        let was_suspended = version.is_some() && version == suspended.as_deref();
        if let Some(enable) = change_for_helper(ICLOUD_HELPER_SUPPORTED, enabled, was_suspended) {
            if openarc_chrome::set_extension_enabled(profile, id, enable) {
                prefs::set_text(&key, if enable { None } else { version });
                item["isEnabled"] = enable.into();
                changed = true;
            }
        } else if ICLOUD_HELPER_SUPPORTED && suspended.is_some() {
            prefs::set_text(&key, None);
        }
    }
    if changed { serde_json::to_string(&items).ok() } else { Some(json) }
}

#[cfg(target_os = "macos")]
pub(crate) fn prepare_profile(profile_path: Option<&str>) {
    use std::{cell::RefCell, collections::HashSet};
    thread_local! { static READY: RefCell<HashSet<String>> = RefCell::default(); }
    let Some(profile) =
        profile_path.map(str::to_owned).or_else(|| crate::profiles::directory(crate::profiles::WINDOW_PROFILE))
    else {
        return;
    };
    if READY.with_borrow_mut(|seen| seen.insert(profile.clone())) && installed_on_mac(&profile).is_none() {
        READY.with_borrow_mut(|seen| seen.remove(&profile));
    }
}

/// An installed extension.
#[derive(Clone, Debug, PartialEq)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Its toolbar icon.
    pub icon: Option<Arc<gpui::RenderImage>>,
    /// Its side panel's page (`side_panel.default_path`), if it has one.
    pub side_panel_url: Option<String>,
    /// Its named commands (`commands` in its manifest), by name and description, which the command bar runs; an
    /// engine from before that lists none.
    pub commands: Vec<(String, String)>,
}

/// What an extension's toolbar action did.
#[derive(Clone, Debug, PartialEq)]
pub enum ActionResult {
    Popup(String),
    SidePanel,
    Handled,
    Failed,
}

const PINNED: &str = "browser.extensions.pinnedExtensionIDs";

/// The extensions the engine's JSON lists; an icon comes inline or from its file.
pub fn parse(json: &str) -> Vec<Extension> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let text = |key: &str| item.get(key).and_then(serde_json::Value::as_str).filter(|value| !value.is_empty());
            let icon = text("iconBase64")
                .and_then(openarc_core::base64::decode)
                .or_else(|| text("iconPath").and_then(|path| std::fs::read(path).ok()))
                .and_then(|data| crate::ui::favicons::decode(&data));
            Some(Extension {
                id: text("id")?.to_owned(),
                name: text("name").unwrap_or_default().to_owned(),
                enabled: item.get("isEnabled").and_then(serde_json::Value::as_bool).unwrap_or(true),
                icon,
                side_panel_url: text("sidePanelURLString").map(str::to_owned),
                commands: item
                    .get("commands")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|command| {
                        let field = |key: &str| command.get(key).and_then(serde_json::Value::as_str);
                        Some((field("name")?.to_owned(), field("description").unwrap_or_default().to_owned()))
                    })
                    .collect(),
            })
        })
        .collect()
}

/// What the engine's JSON says an action did.
pub fn action_result(json: Option<&str>) -> ActionResult {
    let Some(value) = json.and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok()) else {
        return ActionResult::Failed;
    };
    match value.get("kind").and_then(serde_json::Value::as_str) {
        Some("popup") => value
            .get("urlString")
            .and_then(serde_json::Value::as_str)
            .filter(|url| !url.is_empty())
            .map_or(ActionResult::Failed, |url| ActionResult::Popup(url.to_owned())),
        Some("sidePanel") => ActionResult::SidePanel,
        Some("handled") => ActionResult::Handled,
        _ => ActionResult::Failed,
    }
}

/// The pinned extensions, in their order: enabled ones the profile has.
pub fn pinned(installed: &[Extension]) -> Vec<Extension> {
    openarc_native::defaults_strings(PINNED)
        .iter()
        .filter_map(|id| installed.iter().find(|extension| extension.id == *id && extension.enabled).cloned())
        .collect()
}

/// Pin or Unpin from the extension's menu.
pub fn set_pinned(id: &str, pinned: bool) {
    let mut ids = openarc_native::defaults_strings(PINNED);
    ids.retain(|known| known != id);
    if pinned {
        ids.push(id.to_owned());
    }
    openarc_native::set_defaults_strings(PINNED, &ids);
}

/// `chrome.tabs.query` finds no tab from a popup page, which leaves an extension with no site to act on: an
/// active-tab query answers with the page shown instead (`BrowserExtensionPopupPage.script`).
pub fn active_tab_script(url: &str, title: &str) -> String {
    let tab = serde_json::json!({
        "id": 1, "index": 0, "windowId": 1, "url": url, "title": title, "active": true,
        "highlighted": true, "selected": true, "pinned": false, "incognito": false,
        "status": "complete", "discarded": false, "autoDiscardable": true,
    });
    format!(
        r#"(() => {{
  const tab = {tab};
  const api = globalThis.chrome && chrome.tabs;
  if (!api) return;
  const query = api.query.bind(api);
  const get = api.get.bind(api);
  api.query = (info, callback) => {{
    const answer = query(info).then((tabs) =>
      tabs.length === 0 && (info.active || info.currentWindow || info.lastFocusedWindow) ? [tab] : tabs);
    if (callback) {{ answer.then(callback); return; }}
    return answer;
  }};
  api.get = (id, callback) => {{
    const answer = id === tab.id ? Promise.resolve(tab) : get(id);
    if (callback) {{ answer.then(callback); return; }}
    return answer;
  }};
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::{ActionResult, ICLOUD_PASSWORDS, action_result, change_for_helper, parse};

    #[test]
    fn unsupported_helper_only_restores_extensions_we_suspended() {
        assert_eq!(change_for_helper(false, true, false), Some(false));
        assert_eq!(change_for_helper(false, false, true), None);
        assert_eq!(change_for_helper(true, false, false), None);
        assert_eq!(change_for_helper(true, false, true), Some(true));
        assert_eq!(change_for_helper(true, true, true), None);
        assert!(!ICLOUD_PASSWORDS.contains(&"unrelated"));
    }

    #[test]
    fn commands_are_optional_and_belong_to_their_extension() {
        let listed = parse(
            r#"[{"id":"old"},{"id":"notes","commands":[{"name":"save","description":"Save note"},{"description":"invalid"}]}]"#,
        );
        assert!(listed[0].commands.is_empty());
        assert_eq!(listed[1].commands, [("save".into(), "Save note".into())]);
    }

    #[test]
    fn the_engine_lists_extensions_and_says_what_an_action_did() {
        let listed = parse(
            r#"[{"id":"abc","name":"Notes","version":"1","isEnabled":true,"iconBase64":"iVBORw=="},
               {"id":"off","name":"Off","version":"2","isEnabled":false}]"#,
        );
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "Notes");
        assert!(!listed[1].enabled);
        assert_eq!(
            action_result(Some(r#"{"kind":"popup","urlString":"chrome-extension://abc/popup.html"}"#)),
            ActionResult::Popup("chrome-extension://abc/popup.html".into())
        );
        assert_eq!(action_result(Some(r#"{"kind":"handled"}"#)), ActionResult::Handled);
        assert_eq!(action_result(None), ActionResult::Failed);
    }
}

//! What both web views share: the site answers of permission prompts, the window's reserved keys, the pages'
//! script messages, download names, and the DevTools answers built from scripts.

use std::{cell::RefCell, collections::HashMap};

use crate::{PageEvent, PageId, emit};

/// Only regular profiles remember answers. A private page always asks for itself.
type PermissionKey = (String, String, String);

thread_local! {
    // Pending requests only. Keep no media answer here, even for a regular page.
    static MEDIA_PAGES: RefCell<HashMap<u64, PageId>> = RefCell::default();
    static SITE_ANSWERS: RefCell<HashMap<PermissionKey, bool>> = RefCell::default();
    static PROMPTS: RefCell<HashMap<u64, Vec<PermissionKey>>> = RefCell::default();
    /// The window's shortcuts kept from pages: (Windows virtual-key code, modifiers) to the shell's id.
    static RESERVED_KEYS: RefCell<HashMap<(i32, u32), u32>> = RefCell::default();
}

pub(crate) mod permissions {
    use super::*;

    /// A page asks for `kinds` at `origin` with `prompt`: the site's answer where it has one for every kind (the
    /// caller answers at once), else `None` and the shell's prompt asks.
    pub fn ask(page: PageId, prompt: u64, profile: Option<&str>, origin: &str, kinds: Vec<String>) -> Option<bool> {
        // The shell rechecks Site Control Center on every capture request, including mixed requests.
        // Its answer can change or be forgotten between two calls in the same process.
        if kinds.iter().any(|kind| matches!(kind.as_str(), "camera" | "microphone")) {
            if profile.is_some() {
                MEDIA_PAGES.with_borrow_mut(|requests| requests.insert(prompt, page));
            }
        } else if let Some(profile) = profile {
            let keys: Vec<_> = kinds.iter().map(|kind| (profile.to_owned(), origin.to_owned(), kind.clone())).collect();
            let known = SITE_ANSWERS.with(|answers| {
                let answers = answers.borrow();
                keys.iter().map(|key| answers.get(key).copied()).collect::<Option<Vec<bool>>>()
            });
            if let Some(known) = known.filter(|known| !known.is_empty()) {
                return Some(known.iter().all(|allowed| *allowed));
            }
            PROMPTS.with(|prompts| prompts.borrow_mut().insert(prompt, keys));
        }
        emit(PageEvent::PermissionRequested { page, prompt, origin: origin.to_owned(), kinds });
        None
    }

    pub fn pending_media(page: PageId, prompt: u64) -> bool {
        MEDIA_PAGES.with_borrow(|requests| requests.get(&prompt) == Some(&page))
    }

    /// Only a non-media answer stays the site's answer for the run.
    pub fn answered(prompt: u64, allowed: Option<bool>) {
        MEDIA_PAGES.with_borrow_mut(|requests| requests.remove(&prompt));
        let Some(keys) = PROMPTS.with(|prompts| prompts.borrow_mut().remove(&prompt)) else { return };
        if let Some(allowed) = allowed {
            SITE_ANSWERS.with(|answers| {
                let mut answers = answers.borrow_mut();
                for key in keys {
                    answers.insert(key, allowed);
                }
            });
        }
    }

    /// The web view withdrew the prompt.
    pub fn withdraw(page: PageId, prompt: u64) {
        answered(prompt, None);
        emit(PageEvent::PermissionWithdrawn { page, prompt });
    }
}

/// Keeps the key with Windows virtual-key code `code` and `modifiers` (shift 1, control 2, alt 4, super 8) from
/// every page: pressing it reports [`PageEvent::ReservedKey`] with `id`.
pub fn reserve_key(code: i32, modifiers: u32, id: u32) {
    RESERVED_KEYS.with(|keys| keys.borrow_mut().insert((code, modifiers), id));
}

pub fn clear_reserved_keys() {
    RESERVED_KEYS.with(|keys| keys.borrow_mut().clear());
}

/// The id of a reserved key, if the window keeps it.
pub(crate) fn reserved_key(code: i32, modifiers: u32) -> Option<u32> {
    RESERVED_KEYS.with(|keys| keys.borrow().get(&(code, modifiers)).copied())
}

/// A message from the page's scripts (`{kind, value}` as JSON): media reports, Picture in Picture, `window.print()`.
pub(crate) fn script_message(page: PageId, json: &str, print: impl FnOnce(PageId)) {
    let Ok(message) = serde_json::from_str::<serde_json::Value>(json) else { return };
    let value = &message["value"];
    match message["kind"].as_str() {
        Some("media") => {
            let flag = |index: usize| value.get(index).and_then(serde_json::Value::as_bool).unwrap_or(false);
            emit(PageEvent::MediaChanged {
                page,
                audible: flag(0),
                playing: flag(1),
                paused: flag(2),
                video: flag(3),
                title: value.get(4).and_then(|title| title.as_str()).unwrap_or_default().to_owned(),
            });
        }
        Some("pictureInPicture") => {
            emit(PageEvent::PictureInPictureChanged { page, active: value.as_bool().unwrap_or(false) })
        }
        Some("print") => print(page),
        _ => {}
    }
}

/// What a context menu was asked over, as the Chrome engine's table reports it (`ContextMenuParams::from_json`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn context_menu_json(
    (x, y): (i32, i32),
    link: &str,
    link_text: &str,
    source: &str,
    media_type: &str,
    selection: &str,
    editable: bool,
    page_url: &str,
) -> String {
    let can_edit = editable;
    let has_selection = !selection.is_empty();
    serde_json::json!({
        "x": x,
        "y": y,
        "link_url": link,
        "link_text": link_text,
        "src_url": source,
        "has_image_contents": media_type == "image",
        "media_type": media_type,
        "selection_text": selection,
        "is_editable": editable,
        "is_password_field": false,
        "spellcheck_enabled": false,
        "edit_flags": {
            "can_undo": can_edit,
            "can_redo": can_edit,
            "can_cut": can_edit && has_selection,
            "can_copy": has_selection,
            "can_paste": can_edit,
            "can_delete": can_edit && has_selection,
            "can_select_all": true,
            "can_edit_richly": false,
        },
        "frame_url": page_url,
        "page_url": page_url,
    })
    .to_string()
}

/// A subresource can come from a frame on a different site. WebView2 exposes its Origin or,
/// for requests that omit it, a Referer. Keep only the origin and leave opaque sources unknown.
#[cfg(any(windows, test))]
pub(crate) fn request_source(origin: String, referer: impl FnOnce() -> String) -> Option<String> {
    let mut source = if origin.is_empty() { referer() } else { origin };
    let (scheme, rest) = source.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() || host.contains('@') {
        return None;
    }
    source.truncate(scheme.len() + 3 + host.len());
    Some(source)
}

/// FNV-1a, the same on every launch.
pub(crate) fn digest(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// A path in the download folder for `suggested` that no file has yet: `name (1).ext` and on, as the Mac's layer
/// names them.
pub(crate) fn unique_download_path(folder: &std::path::Path, suggested: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(folder).ok();
    let name = std::path::Path::new(suggested)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty() && name != "." && name != "..")
        .unwrap_or_else(|| "download".to_owned());
    let path = folder.join(&name);
    if !path.exists() {
        return path;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_owned(), format!(".{extension}")),
        _ => (name.clone(), String::new()),
    };
    (1..).map(|index| folder.join(format!("{stem} ({index}){extension}"))).find(|path| !path.exists()).unwrap_or(path)
}

/// A script's value (JSON) as text, as the Mac's layer gives it: a string itself, a number or boolean written out,
/// `None` for null, else the JSON.
pub(crate) fn value_text(json: &str) -> Option<String> {
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(serde_json::Value::Null) | Err(_) => None,
        Ok(serde_json::Value::String(text)) => Some(text),
        Ok(serde_json::Value::Bool(flag)) => Some(if flag { "1" } else { "0" }.to_owned()),
        Ok(serde_json::Value::Number(number)) => Some(number.to_string()),
        Ok(value) => Some(value.to_string()),
    }
}

/// DevTools' `Runtime.evaluate` answer for a value (JSON).
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn runtime_result(json: &str) -> serde_json::Value {
    let value: serde_json::Value = serde_json::from_str(json).unwrap_or(serde_json::Value::Null);
    let kind = match &value {
        serde_json::Value::String(_) => "string",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::Bool(_) => "boolean",
        _ => "object",
    };
    serde_json::json!({ "result": { "type": kind, "value": value } })
}

/// DevTools' `Page.getNavigationHistory` answer.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn history_json(entries: &[(String, String)], current: usize) -> serde_json::Value {
    serde_json::json!({
        "currentIndex": current,
        "entries": entries.iter().enumerate().map(|(index, (url, title))| serde_json::json!({
            "id": index,
            "url": url,
            "userTypedURL": url,
            "title": title,
            "transitionType": "link",
        })).collect::<Vec<_>>(),
    })
}

/// A rectangle of the viewport in CSS pixels (`[x, y, width, height]`) as fractions of a viewport of `size`, cut
/// to what shows; `None` when nothing does.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn clip_fraction(rect: [f64; 4], (width, height): (f64, f64)) -> Option<[f64; 4]> {
    if width <= 0. || height <= 0. {
        return None;
    }
    let left = rect[0].max(0.);
    let top = rect[1].max(0.);
    let right = (rect[0] + rect[2]).min(width);
    let bottom = (rect[1] + rect[3]).min(height);
    (right > left && bottom > top)
        .then(|| [left / width, top / height, (right - left) / width, (bottom - top) / height])
}

/// DevTools' `Page.getLayoutMetrics` from the page's script.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn layout_metrics(page: PageId, answer: Box<dyn FnOnce(Option<serde_json::Value>)>) {
    crate::evaluate(
        page,
        "JSON.stringify([innerWidth, innerHeight, scrollX, scrollY, document.documentElement.scrollWidth, \
         document.documentElement.scrollHeight])",
        move |text| {
            let numbers: Vec<f64> = text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
            let [width, height, x, y, content_width, content_height] = numbers[..] else {
                answer(None);
                return;
            };
            let viewport = serde_json::json!({ "pageX": x, "pageY": y, "clientWidth": width, "clientHeight": height });
            let content = serde_json::json!({ "x": 0, "y": 0, "width": content_width, "height": content_height });
            answer(Some(serde_json::json!({
                "layoutViewport": viewport,
                "cssLayoutViewport": viewport,
                "contentSize": content,
                "cssContentSize": content,
            })));
        },
    );
}

/// DevTools' input methods where the web view takes no synthetic input: text goes into the focused field and keys
/// act on it from a script; mouse events answer `None`, so the agent clicks with its own script.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn input_by_script(
    page: PageId,
    method: &str,
    params: &serde_json::Value,
    answer: Box<dyn FnOnce(Option<serde_json::Value>)>,
) {
    let script = match method {
        "Input.insertText" => {
            let text = params.get("text").and_then(|text| text.as_str()).unwrap_or_default();
            format!(
                "(() => {{ const text = {}; const target = document.activeElement || document.body; \
                 if (!document.execCommand('insertText', false, text) && 'value' in target) {{ \
                 target.value += text; target.dispatchEvent(new InputEvent('input', {{ bubbles: true, data: text }})); }} \
                 return true; }})()",
                crate::scripts::serde_json_string(text)
            )
        }
        "Input.dispatchKeyEvent" => {
            let kind = params.get("type").and_then(|kind| kind.as_str()).unwrap_or_default();
            if kind == "keyUp" {
                answer(Some(serde_json::json!({})));
                return;
            }
            let key = params.get("key").and_then(|key| key.as_str()).unwrap_or_default();
            let text = params.get("text").and_then(|text| text.as_str()).unwrap_or_default();
            format!(
                "(() => {{ const key = {key}, text = {text}; const target = document.activeElement || document.body; \
                 const options = {{ key, bubbles: true, cancelable: true }}; \
                 const allowed = target.dispatchEvent(new KeyboardEvent('keydown', options)); \
                 target.dispatchEvent(new KeyboardEvent('keyup', options)); if (!allowed) return true; \
                 if (key === 'Enter') {{ const form = target.form; if (form && form.requestSubmit) form.requestSubmit(); \
                 else if (target.click && target.tagName !== 'INPUT') target.click(); }} \
                 else if (key === 'Backspace') document.execCommand('delete'); \
                 else if (key === 'Delete') document.execCommand('forwardDelete'); \
                 else if (text) document.execCommand('insertText', false, text); \
                 return true; }})()",
                key = crate::scripts::serde_json_string(key),
                text = crate::scripts::serde_json_string(text),
            )
        }
        _ => {
            answer(None);
            return;
        }
    };
    crate::evaluate(page, &script, move |value| answer(value.map(|_| serde_json::json!({}))));
}

/// Standard base64's bytes; `None` for text that is not base64.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |byte: u8| -> Option<u32> {
        Some(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = text.bytes().filter(|byte| !byte.is_ascii_whitespace() && *byte != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut buffer = 0u32;
        for (index, byte) in chunk.iter().enumerate() {
            buffer |= value(*byte)? << (18 - index * 6);
        }
        out.push((buffer >> 16) as u8);
        if chunk.len() > 2 {
            out.push((buffer >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(buffer as u8);
        }
    }
    Some(out)
}

/// Standard base64 with padding.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let value = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(ALPHABET[(value >> (18 - index * 6)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_keeps_its_frames_origin_but_not_the_referrer_path() {
        let origin = "https://frame.example:8443";
        assert_eq!(request_source(origin.into(), || unreachable!()).as_deref(), Some(origin));
        assert_eq!(request_source(String::new(), || format!("{origin}/page?q=1")).as_deref(), Some(origin));
        assert!(request_source("null".into(), || unreachable!()).is_none());
        assert!(request_source(String::new(), String::new).is_none());
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64_decode("Zm9vYg==").as_deref(), Some(&b"foob"[..]));
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }

    #[test]
    fn values_read_as_the_macs_layer_gives_them() {
        assert_eq!(value_text("\"a\""), Some("a".into()));
        assert_eq!(value_text("null"), None);
        assert_eq!(value_text("3"), Some("3".into()));
        assert_eq!(value_text("[1]"), Some("[1]".into()));
    }

    #[test]
    fn clips_are_cut_to_the_viewport() {
        assert_eq!(clip_fraction([0., 0., 50., 50.], (100., 100.)), Some([0., 0., 0.5, 0.5]));
        assert_eq!(clip_fraction([200., 0., 50., 50.], (100., 100.)), None);
    }

    #[test]
    fn replacing_one_document_invalidates_its_prompt_even_if_the_page_and_profile_stay() {
        const PROFILE: &str = "cache/Profile 9";
        for page in [51, 52] {
            crate::downloads::register(page, Some(PROFILE), false);
            permissions::ask(page, page + 10, Some(PROFILE), "https://media.test", vec!["camera".into()]);
            assert!(crate::permission_matches(page, page + 10, PROFILE));
        }
        permissions::withdraw(51, 61);
        assert!(!crate::permission_matches(51, 61, PROFILE));
        assert!(crate::permission_matches(52, 62, PROFILE));
        permissions::withdraw(52, 62);
        crate::downloads::forget(51);
        crate::downloads::forget(52);
    }

    #[test]
    fn media_requests_always_recheck_the_site_setting_after_answers_and_dismissal() {
        let ask = |prompt, kinds: &[&str]| {
            permissions::ask(
                31,
                prompt,
                Some("Profile 7"),
                "https://media.test",
                kinds.iter().map(|s| s.to_string()).collect(),
            )
        };
        for kinds in [&["camera"][..], &["microphone"], &["camera", "microphone"], &["camera", "location"]] {
            for answer in [Some(true), Some(false), None] {
                assert_eq!(ask(101, kinds), None);
                assert!(permissions::pending_media(31, 101));
                assert!(!permissions::pending_media(32, 101));
                permissions::answered(101, answer);
                assert!(!permissions::pending_media(31, 101));
                assert_eq!(ask(102, kinds), None);
                permissions::withdraw(31, 102);
                assert!(!permissions::pending_media(31, 102));
            }
        }
    }

    #[test]
    fn only_the_same_regular_profile_keeps_a_non_media_answer() {
        assert_eq!(permissions::ask(1, 7, Some("Default"), "https://a.test", vec!["location".into()]), None);
        permissions::answered(7, Some(true));
        assert_eq!(permissions::ask(2, 10, Some("Work"), "https://a.test", vec!["location".into()]), None);
        permissions::answered(10, Some(false));
        assert_eq!(permissions::ask(3, 11, None, "https://a.test", vec!["location".into()]), None);
        permissions::answered(11, Some(false));
        assert_eq!(permissions::ask(3, 12, None, "https://a.test", vec!["location".into()]), None);
        assert_eq!(permissions::ask(2, 13, Some("Work"), "https://a.test", vec!["location".into()]), Some(false));
        assert_eq!(permissions::ask(1, 8, Some("Default"), "https://a.test", vec!["location".into()]), Some(true));
        assert_eq!(
            permissions::ask(1, 9, Some("Default"), "https://a.test", vec!["location".into(), "clipboard".into()]),
            None
        );
    }
}

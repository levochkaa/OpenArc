//! Dictation in the chat's message field on Windows and Linux (docs/chat.md › Dictation), as the Mac app's
//! `BrowserDictation` with OpenAI Whisper: the microphone records (`openarc_native::microphone`), and the recording
//! goes to `/v1/audio/transcriptions` with `whisper-1` and the person's API key, which the system's credential store
//! keeps (Credential Manager, the Secret Service). Dictation Language is Automatic or a language the person picked.

use gpui::{App, AsyncApp, BorrowAppContext as _};
use serde_json::Value;

use crate::ui::settings::{
    prefs,
    strings::{t, tf},
};

const TRANSCRIPTIONS_URL: &str = "https://api.openai.com/v1/audio/transcriptions";
pub const LANGUAGE_KEY: &str = "browser.settings.dictationLanguage";

/// Where the credential store keeps the key: this copy's own beside a runtime suffix.
fn key_url() -> String {
    // The command line as launched: Chrome rewrites its process title over what `std::env::args()` reads.
    let suffix = crate::session::runtime_suffix(crate::launch::args()).unwrap_or_else(|| "default".to_owned());
    format!("openarc-dictation://{suffix}/openai")
}

/// The transcription endpoint: OpenAI's, or `OPENARC_CHAT_WHISPER_URL` for a check against a stand-in.
fn transcriptions_url() -> String {
    std::env::var("OPENARC_CHAT_WHISPER_URL").ok().filter(|url| !url.is_empty()).unwrap_or(TRANSCRIPTIONS_URL.into())
}

/// Reads the key from the credential store, once at launch.
pub fn load_key(cx: &mut App) {
    let read = crate::credentials::read(&key_url(), cx);
    cx.spawn(async move |cx| {
        let key = read.await.ok().flatten().and_then(|(_, data)| String::from_utf8(data).ok());
        cx.update(|cx| {
            if cx.has_global::<super::Chats>() {
                cx.update_global::<super::Chats, _>(|chats, _| chats.dictation_key = key);
            }
        });
    })
    .detach();
}

/// The key as Settings shows it.
pub fn key(cx: &App) -> String {
    cx.try_global::<super::Chats>().and_then(|chats| chats.dictation_key.clone()).unwrap_or_default()
}

/// Keeps the key, or removes it when empty.
pub fn set_key(text: &str, cx: &mut App) {
    let text = text.trim().to_owned();
    if cx.has_global::<super::Chats>() {
        cx.update_global::<super::Chats, _>(|chats, _| {
            chats.dictation_key = (!text.is_empty()).then(|| text.clone());
        });
    }
    let task = if text.is_empty() {
        crate::credentials::delete(&key_url(), cx)
    } else {
        crate::credentials::write(&key_url(), "openai", text.as_bytes(), cx)
    };
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = task.await {
                log::error!("keeping the dictation key failed: {error:#}");
            }
        })
        .detach();
}

/// Dictation Language's choices: Automatic, then the system's language and the one chosen before, each as its
/// identifier (empty for Automatic) and its title.
pub fn languages() -> Vec<(String, String)> {
    let mut identifiers = vec![String::new()];
    let system = std::env::var("LANG")
        .ok()
        .or_else(openarc_native::page_tools::system_language_variable)
        .and_then(|lang| lang.split(['.', '_', ':', '-']).next().map(str::to_owned))
        .filter(|lang| lang.len() == 2 && lang != "C");
    for identifier in system.into_iter().chain(prefs::text(LANGUAGE_KEY)) {
        if !identifier.is_empty() && !identifiers.contains(&identifier) {
            identifiers.push(identifier);
        }
    }
    identifiers
        .into_iter()
        .map(|identifier| {
            let title = if identifier.is_empty() {
                t("browser.settings.chat.dictation_language_automatic")
            } else {
                language_name(&identifier)
            };
            (identifier, title)
        })
        .collect()
}

/// A language by its own name, which reads the same whatever the app's language is.
fn language_name(code: &str) -> String {
    match code {
        "en" => "English",
        "ru" => "Русский",
        "de" => "Deutsch",
        "fr" => "Français",
        "es" => "Español",
        "it" => "Italiano",
        "pt" => "Português",
        "uk" => "Українська",
        "ja" => "日本語",
        "zh" => "中文",
        "ko" => "한국어",
        "nl" => "Nederlands",
        "pl" => "Polski",
        "tr" => "Türkçe",
        _ => return code.to_owned(),
    }
    .to_owned()
}

/// A multipart form with the model, the language when chosen, and the recording.
fn form(wav: &[u8], language: Option<&str>, boundary: &str) -> Vec<u8> {
    let mut body = Vec::new();
    let mut field = |name: &str, value: &str| {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    };
    field("model", "whisper-1");
    field("response_format", "json");
    if let Some(language) = language.filter(|language| !language.is_empty()) {
        field("language", language);
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dictation.wav\"\r\nContent-Type: \
             audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// The words of a recording, or what went wrong, in the person's terms.
pub async fn transcribe(samples: Vec<i16>, cx: &AsyncApp) -> Result<String, String> {
    if samples.len() < (openarc_native::microphone::SAMPLE_RATE / 4) as usize {
        return Err(t("browser.chat.dictation_nothing_heard"));
    }
    let key = cx.update(|cx| key(cx));
    if key.is_empty() {
        return Err(t("browser.chat.dictation_missing_key"));
    }
    let language = prefs::text(LANGUAGE_KEY);
    let answer = cx
        .background_executor()
        .spawn(async move {
            let boundary = format!("openarc-{}", openarc_core::chat::files::uuid());
            let body = form(&openarc_native::microphone::wav(&samples), language.as_deref(), &boundary);
            let authorization = format!("Bearer {key}");
            let content_type = format!("multipart/form-data; boundary={boundary}");
            openarc_native::request(
                "POST",
                &transcriptions_url(),
                &[("Authorization", authorization.as_str()), ("Content-Type", content_type.as_str())],
                Some(&body),
            )
        })
        .await;
    let Some((status, body)) = answer else {
        return Err(tf("browser.chat.dictation_service_failed", &["0", &t("browser.max.chatgpt.unreachable")]));
    };
    let json: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let message = json
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| String::from_utf8_lossy(&body[..body.len().min(200)]).into_owned());
        return Err(tf("browser.chat.dictation_service_failed", &[&status.to_string(), &message]));
    }
    let text = json.get("text").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    if text.is_empty() { Err(t("browser.chat.dictation_nothing_heard")) } else { Ok(text) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_form_names_the_model_and_carries_the_recording() {
        let body = super::form(b"RIFFdata", Some("ru"), "b");
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with("--b\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-1\r\n"));
        assert!(text.contains("name=\"language\"\r\n\r\nru\r\n"));
        assert!(text.contains("filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n--b--\r\n"));
        assert!(!String::from_utf8_lossy(&super::form(b"x", Some(""), "b")).contains("language"));
    }
}

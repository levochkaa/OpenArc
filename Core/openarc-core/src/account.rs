//! Signing in to an OpenArc account: the provider's sign-in page with a PKCE challenge (RFC 7636), the code
//! the browser comes back with, the email and code a person types, and what the Sync switch does. The
//! platform runs the sign-in page, native Sign in with Apple and the keychain.

use sha2::{Digest, Sha256};
use unicode_segmentation::UnicodeSegmentation;

use crate::import::foundation as f;
use crate::sync::service::CoreSyncBindingState;
use crate::web::components::{QueryItem, UrlComponents, percent_decode};

/// The server OpenArc runs, whose sign-in pages start at `OFFICIAL_SIGN_IN_HOST`.
pub const OFFICIAL_API_HOST: &str = "api.openarcbrowser.app";
pub const OFFICIAL_SIGN_IN_HOST: &str = "openarcbrowser.app";

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error, thiserror::Error)]
pub enum CoreWebSignInCallbackError {
    /// The person refused on the provider's page, which ends the sign-in like closing it.
    #[error("cancelled")]
    Cancelled,
    #[error("the sign-in expired")]
    Expired,
    #[error("the provider failed")]
    ProviderFailed,
}

/// What the Sync switch does in a binding state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncSwitchAction {
    Enable,
    Resume,
    Pause,
    Nothing,
}

/// The challenge for a verifier: base64url SHA-256 without padding.
pub fn challenge(verifier: &str) -> String {
    crate::base64::encode_url_safe(&Sha256::digest(verifier.as_bytes()))
}

/// A new verifier: 32 random bytes, which encode to 43 characters.
pub fn random_verifier() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("random bytes for a sign-in challenge");
    crate::base64::encode_url_safe(&bytes)
}

/// The page that starts a web sign-in with a provider (`apple`, `google`, `github`). The system asks before
/// opening a sign-in page and names its host, so OpenArc's own server starts at openarcbrowser.app, which sends it
/// on to the API; any other server starts at `v1/auth/web/<provider>/start`.
pub fn web_sign_in_url(base_url: &str, provider: &str, verifier: &str) -> Option<String> {
    web_start_url(base_url, provider, &[("code_challenge", Some(&challenge(verifier)))])
}

/// The page that adds a provider to the account this app is signed in to. The code it ends with goes to
/// `v1/account/identities` with the session's token, and signs no one in.
pub fn web_link_url(base_url: &str, provider: &str, verifier: &str) -> Option<String> {
    web_start_url(base_url, provider, &[("code_challenge", Some(&challenge(verifier))), ("link", Some("1"))])
}

fn web_start_url(base_url: &str, provider: &str, query: &[(&str, Option<&str>)]) -> Option<String> {
    let base = UrlComponents::parse(base_url)?;
    let mut start = if matches!(base.url_host().as_deref(), Some(OFFICIAL_API_HOST | "api.openarc.su")) {
        UrlComponents::parse(&format!("https://{OFFICIAL_SIGN_IN_HOST}/signin/{provider}"))?
    } else {
        // `URL.appending(path:)`: one slash between the path and the addition.
        let mut start = base;
        let mut path = start.percent_encoded_path();
        if !path.ends_with('/') {
            path.push('/');
        }
        path.push_str(&format!("v1/auth/web/{provider}/start"));
        start.set_percent_encoded_path(&path);
        start
    };
    start.set_query_items(query);
    start.string()
}

/// `URLComponents.queryItems`, percent-decoded; text that does not decode stays as it is.
fn query_items(components: &UrlComponents) -> Vec<(String, Option<String>)> {
    let decoded = |text: String| percent_decode(&text, &[]).unwrap_or(text);
    components
        .percent_encoded_query_items()
        .unwrap_or_default()
        .into_iter()
        .map(|QueryItem { name, value }| (decoded(name), value.map(decoded)))
        .collect()
}

/// The one-time code from `openarc-auth://callback?code=…`.
pub fn web_sign_in_code(callback_url: &str) -> Result<String, CoreWebSignInCallbackError> {
    let items = UrlComponents::parse(callback_url).map(|components| query_items(&components)).unwrap_or_default();
    let value = |wanted: &str| items.iter().find(|(name, _)| name == wanted).and_then(|(_, value)| value.clone());
    if let Some(code) = value("code").filter(|code| !code.is_empty()) {
        return Ok(code);
    }
    match value("error").as_deref() {
        Some("access_denied") => Err(CoreWebSignInCallbackError::Cancelled),
        Some("expired") => Err(CoreWebSignInCallbackError::Expired),
        _ => Err(CoreWebSignInCallbackError::ProviderFailed),
    }
}

/// The email to send a code to, trimmed; `None` without an `@` character.
pub fn sign_in_email(email: &str) -> Option<String> {
    let email = f::trim(email);
    email.graphemes(true).any(|character| character == "@").then(|| email.to_owned())
}

/// The address a person leaves for a reply to a report, trimmed; `None` when the server would refuse it.
pub fn reply_email(email: &str) -> Option<String> {
    let email = f::trim(email);
    (email.len() <= openarc_sync_protocol::EMAIL_LIMIT && openarc_sync_protocol::is_email(email))
        .then(|| email.to_owned())
}

/// The six digits of an emailed code; codes pasted from the email may carry spaces. A digit with a mark on it
/// is not ASCII, as Swift's `Character.isASCII` reads it.
pub fn sign_in_code(code: &str) -> Option<String> {
    let digits: String = code
        .graphemes(true)
        .filter(|character| character.len() == 1 && character.as_bytes()[0].is_ascii_digit())
        .collect();
    (digits.len() == 6).then_some(digits)
}

/// The Sync switch: on adopts or resumes the profile, off pauses it.
pub fn sync_switch_action(enabled: bool, state: Option<CoreSyncBindingState>) -> CoreSyncSwitchAction {
    match (enabled, state) {
        (true, Some(CoreSyncBindingState::NeedsConsent)) => CoreSyncSwitchAction::Enable,
        (true, Some(CoreSyncBindingState::Paused)) => CoreSyncSwitchAction::Resume,
        (false, Some(CoreSyncBindingState::Enabled)) => CoreSyncSwitchAction::Pause,
        _ => CoreSyncSwitchAction::Nothing,
    }
}

#[uniffi::export(name = "core_account_challenge")]
pub fn account_challenge(verifier: String) -> String {
    challenge(&verifier)
}

#[uniffi::export(name = "core_account_random_verifier")]
pub fn account_random_verifier() -> String {
    random_verifier()
}

#[uniffi::export(name = "core_account_web_sign_in_url")]
pub fn account_web_sign_in_url(base_url: String, provider: String, verifier: String) -> Option<String> {
    web_sign_in_url(&base_url, &provider, &verifier)
}

#[uniffi::export(name = "core_account_web_link_url")]
pub fn account_web_link_url(base_url: String, provider: String, verifier: String) -> Option<String> {
    web_link_url(&base_url, &provider, &verifier)
}

#[uniffi::export(name = "core_account_web_sign_in_code")]
pub fn account_web_sign_in_code(callback_url: String) -> Result<String, CoreWebSignInCallbackError> {
    web_sign_in_code(&callback_url)
}

#[uniffi::export(name = "core_account_sign_in_email")]
pub fn account_sign_in_email(email: String) -> Option<String> {
    sign_in_email(&email)
}

#[uniffi::export(name = "core_account_reply_email")]
pub fn account_reply_email(email: String) -> Option<String> {
    reply_email(&email)
}

#[uniffi::export(name = "core_account_sign_in_code")]
pub fn account_sign_in_code(code: String) -> Option<String> {
    sign_in_code(&code)
}

#[uniffi::export(name = "core_account_sync_switch_action")]
pub fn account_sync_switch_action(enabled: bool, state: Option<CoreSyncBindingState>) -> CoreSyncSwitchAction {
    sync_switch_action(enabled, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenges_follow_rfc_7636() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(random_verifier().len(), 43);
    }

    #[test]
    fn linking_starts_at_the_sign_in_page_with_its_flag() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        for base in ["https://api.openarcbrowser.app", "http://127.0.0.1:3000/"] {
            let sign_in = web_sign_in_url(base, "google", verifier).unwrap();
            assert_eq!(web_link_url(base, "google", verifier), Some(format!("{sign_in}&link=1")));
        }
    }

    #[test]
    fn callbacks_give_the_code_or_why_not() {
        assert_eq!(web_sign_in_code("openarc-auth://callback?code=abc%20d"), Ok("abc d".to_owned()));
        assert_eq!(
            web_sign_in_code("openarc-auth://callback?error=access_denied"),
            Err(CoreWebSignInCallbackError::Cancelled)
        );
        assert_eq!(
            web_sign_in_code("openarc-auth://callback?code=&error=expired"),
            Err(CoreWebSignInCallbackError::Expired)
        );
        assert_eq!(web_sign_in_code("openarc-auth://callback"), Err(CoreWebSignInCallbackError::ProviderFailed));
    }

    /// The answers of the Swift account store for made-up addresses, callbacks, emails and codes
    /// (`tests/fixtures/account-cases.json.gz`).
    #[test]
    fn answers_match_the_swift_store() {
        use std::io::Read;

        use serde_json::{Value, json};

        let path = crate::manifest_dir().join("tests/fixtures/account-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let (cases, expected) = (&fixture["cases"], &fixture["expected"]);
        let strings = |value: &Value| -> Vec<String> {
            value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
        };
        let mut got = serde_json::Map::new();
        got.insert(
            "urls".into(),
            cases["urls"]
                .as_array()
                .unwrap()
                .iter()
                .map(|case| {
                    json!(web_sign_in_url(
                        case["base"].as_str().unwrap(),
                        case["provider"].as_str().unwrap(),
                        case["verifier"].as_str().unwrap()
                    ))
                })
                .collect(),
        );
        got.insert(
            "callbacks".into(),
            strings(&cases["callbacks"])
                .iter()
                .map(|url| match web_sign_in_code(url) {
                    Ok(code) => json!({"code": code}),
                    Err(CoreWebSignInCallbackError::Cancelled) => json!("cancelled"),
                    Err(CoreWebSignInCallbackError::Expired) => json!("expired"),
                    Err(CoreWebSignInCallbackError::ProviderFailed) => json!("failed"),
                })
                .collect(),
        );
        got.insert(
            "emails".into(),
            strings(&cases["emails"]).iter().map(|email| json!(sign_in_email(email))).collect(),
        );
        got.insert("codes".into(), strings(&cases["codes"]).iter().map(|code| json!(sign_in_code(code))).collect());
        got.insert(
            "challenges".into(),
            strings(&cases["verifiers"]).iter().map(|verifier| json!(challenge(verifier))).collect(),
        );
        let mut switches = Vec::new();
        for enabled in [true, false] {
            for (state, name) in [
                (None, Value::Null),
                (Some(CoreSyncBindingState::NeedsConsent), json!("needsConsent")),
                (Some(CoreSyncBindingState::Enabled), json!("enabled")),
                (Some(CoreSyncBindingState::Paused), json!("paused")),
                (Some(CoreSyncBindingState::DifferentAccount), json!("differentAccount")),
            ] {
                let action = match sync_switch_action(enabled, state) {
                    CoreSyncSwitchAction::Enable => "enable",
                    CoreSyncSwitchAction::Resume => "resume",
                    CoreSyncSwitchAction::Pause => "pause",
                    CoreSyncSwitchAction::Nothing => "nothing",
                };
                switches.push(json!({"enabled": enabled, "state": name, "action": action}));
            }
        }
        got.insert("switches".into(), Value::Array(switches));
        for (key, value) in expected.as_object().unwrap() {
            let got = &got[key];
            for (index, (left, right)) in got.as_array().unwrap().iter().zip(value.as_array().unwrap()).enumerate() {
                assert_eq!(left, right, "{key} {index}");
            }
            assert_eq!(got.as_array().unwrap().len(), value.as_array().unwrap().len(), "{key}");
        }
    }
}

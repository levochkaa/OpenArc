//! Sign in with ChatGPT for agents (docs/chat.md): a public client with no secret, registered anew by every sign-in,
//! whose token goes straight to `api.openai.com`. The person signs in on OpenAI's page in a tab, which sends the
//! browser back to a loopback address the app listens on. As `BrowserChatGPTAuthorization`.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const AUTHORIZE_URL: &str = "https://auth.openai.com/api/accounts/authorize";
pub const TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";
pub const RESOURCE: &str = "https://api.openai.com/v1";
pub const CALLBACK_PORT: u16 = 1455;
pub const CALLBACK_PATH: &str = "/auth/callback";
pub const REDIRECT_URI: &str = "http://127.0.0.1:1455/auth/callback";
pub const DIRECT_TOKEN_SCOPE: &str = "chatgpt.tokens.use.direct";
pub const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Every sign-in registers a client under this ID; the callback names the ID OpenAI issued.
pub const DYNAMIC_CLIENT_ID: &str = "dynamic_agent_client";
/// The name OpenAI's page shows for what the person connects.
pub const AGENT_NAME: &str = "OpenArc";
/// A token is renewed this long before it expires, so no request starts with one about to.
pub const EXPIRY_MARGIN: f64 = 180.;

/// The page to send the person to, and what the callback and the token request need of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub url: String,
    pub state: String,
    pub verifier: String,
}

/// The code and issued client in the address OpenAI sent the browser back to.
#[derive(Clone, Debug, PartialEq)]
pub struct Callback {
    pub code: String,
    pub client_id: String,
}

/// Why a sign-in failed; the interface words each.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The person or OpenAI refused, with OpenAI's reason.
    Denied(String),
    InvalidCallback(String),
    InvalidTokenResponse(String),
    TokenRequest {
        status: u16,
        body: String,
    },
    /// Another sign-in, such as the Codex app's, holds the callback port.
    PortInUse,
    /// No answer from OpenAI at all.
    Unreachable,
}

/// The page to send the person to. `device_id` names this installation to OpenAI.
pub fn request(device_id: &str) -> Request {
    request_with(device_id, &random_value(), &random_value(), &random_value())
}

fn request_with(device_id: &str, verifier: &str, state: &str, nonce: &str) -> Request {
    let host = format!("urn:uuid:{}", device_id.to_lowercase());
    let challenge = challenge(verifier);
    let items: [(&str, &str); 11] = [
        ("client_id", DYNAMIC_CLIENT_ID),
        ("agent_name_hint", AGENT_NAME),
        ("ext_agent_host_id", &host),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT_URI),
        ("resource", RESOURCE),
        ("scope", SCOPE),
        ("state", state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("nonce", nonce),
    ];
    let query: Vec<String> = items.iter().map(|(name, value)| format!("{name}={}", query_encoded(value))).collect();
    Request {
        url: format!("{AUTHORIZE_URL}?{}", query.join("&")),
        state: state.to_owned(),
        verifier: verifier.to_owned(),
    }
}

/// The PKCE challenge of a verifier (S256).
pub fn challenge(verifier: &str) -> String {
    crate::base64::encode_url_safe(&Sha256::digest(verifier.as_bytes()))
}

fn random_value() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("random bytes for a sign-in");
    crate::base64::encode_url_safe(&bytes)
}

/// A query value as `URLComponents` writes it, with `+`, `&` and `=` escaped too.
pub fn query_encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'$'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b','
            | b';'
            | b':'
            | b'@'
            | b'/'
            | b'?' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A form field as `application/x-www-form-urlencoded` sends it: only unreserved characters stay.
fn form_encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A query's names and values, decoded (`+` stays a plus, as `URLComponents` reads it).
pub fn query_items(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|item| !item.is_empty())
        .map(|item| {
            let (name, value) = item.split_once('=').unwrap_or((item, ""));
            let decode =
                |text: &str| crate::web::components::percent_decode(text, &[]).unwrap_or_else(|| text.to_owned());
            (decode(name), decode(value))
        })
        .collect()
}

/// The code and issued client in the callback's address or request target (`/auth/callback?code=…`).
pub fn callback(target: &str, state: &str) -> Result<Callback, Failure> {
    let query = target.split_once('?').map_or("", |(_, query)| query);
    let query = query.split_once('#').map_or(query, |(query, _)| query);
    let items = query_items(query);
    let value = |name: &str| items.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
    if let Some(error) = value("error") {
        return Err(Failure::Denied(value("error_description").unwrap_or(error)));
    }
    let code = value("code").filter(|code| !code.is_empty());
    let Some(code) = code else { return Err(Failure::InvalidCallback("No authorization code".into())) };
    if value("state").as_deref() != Some(state) {
        return Err(Failure::InvalidCallback("The sign-in does not match this request".into()));
    }
    let client_id = value("client_id").map(|id| id.trim().to_owned()).filter(|id| !id.is_empty());
    let Some(client_id) = client_id else {
        return Err(Failure::InvalidCallback("OpenAI did not name the client it registered".into()));
    };
    Ok(Callback { code, client_id })
}

/// The form that trades the code for tokens.
pub fn token_request_body(callback: &Callback, verifier: &str) -> String {
    [
        ("grant_type", "authorization_code"),
        ("client_id", callback.client_id.as_str()),
        ("code", callback.code.as_str()),
        ("code_verifier", verifier),
        ("redirect_uri", REDIRECT_URI),
        ("resource", RESOURCE),
    ]
    .iter()
    .map(|(name, value)| format!("{name}={}", form_encoded(value)))
    .collect::<Vec<_>>()
    .join("&")
}

/// The form that renews an expired access token with the refresh token, as the agent renews it
/// (`refreshAccessToken`); its answer becomes the stored sign-in through [`credential`].
pub fn refresh_request_body(refresh: &str, client_id: &str) -> String {
    [("grant_type", "refresh_token"), ("client_id", client_id), ("refresh_token", refresh), ("resource", RESOURCE)]
        .iter()
        .map(|(name, value)| format!("{name}={}", form_encoded(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The sign-in as the agent stores an `openai` one in its `auth.json`: `type`, `access`, `refresh`, `expires` (ms
/// since 1970, a few minutes early), `clientId` and `scopes`. `now` is seconds since 1970.
pub fn credential(token_response: &str, client_id: &str, now: f64) -> Result<Value, Failure> {
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(token_response) else {
        return Err(Failure::InvalidTokenResponse("OpenAI's answer is not a JSON object".into()));
    };
    let string = |key: &str| object.get(key).and_then(Value::as_str).filter(|value| !value.is_empty());
    let (Some(access), Some(refresh), Some(scope)) = (string("access_token"), string("refresh_token"), string("scope"))
    else {
        return Err(Failure::InvalidTokenResponse("OpenAI's answer has no tokens".into()));
    };
    let expires_in = object.get("expires_in").and_then(Value::as_f64).filter(|seconds| *seconds > 0.);
    let Some(expires_in) = expires_in else {
        return Err(Failure::InvalidTokenResponse("OpenAI's answer has no expiry".into()));
    };
    let scopes: Vec<&str> = scope.split_whitespace().collect();
    if !scopes.contains(&DIRECT_TOKEN_SCOPE) {
        return Err(Failure::InvalidTokenResponse(format!("OpenAI did not grant {DIRECT_TOKEN_SCOPE}")));
    }
    let expires = ((now + expires_in - EXPIRY_MARGIN) * 1000.).round() as i64;
    Ok(json!({
        "type": "oauth",
        "access": access,
        "refresh": refresh,
        "expires": expires,
        "clientId": client_id,
        "scopes": scopes,
    }))
}

/// The account's email address, read from the ID token's claims, to show who is signed in.
pub fn email(token_response: &str) -> Option<String> {
    let response: Value = serde_json::from_str(token_response).ok()?;
    let token = response.get("id_token")?.as_str()?;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut payload = parts[1].replace('-', "+").replace('_', "/");
    payload.push_str(&"=".repeat((4 - payload.len() % 4) % 4));
    let claims: Value = serde_json::from_slice(&crate::base64::decode(&payload)?).ok()?;
    claims.get("email")?.as_str().map(str::to_owned)
}

/// The target of an HTTP request's first line ("GET /auth/callback?code=… HTTP/1.1"), when it is the callback.
pub fn callback_target(request: &str) -> Option<&str> {
    let line = request.split("\r\n").next()?;
    let target = line.split(' ').nth(1)?;
    target.starts_with(CALLBACK_PATH).then_some(target)
}

/// The short page the callback listener answers with.
pub fn callback_page(message: &str) -> Vec<u8> {
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>OpenArc</title>\n<body style=\"font: 15px -apple-system, \
         system-ui, sans-serif; display: grid; place-items: center; height: 90vh; color: #333\">{}</body>",
        escape_html(message)
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    )
    .into_bytes()
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_names_the_client_the_device_and_the_challenge() {
        let request = request_with("ABC-1", "verifier", "state1", "nonce1");
        let url = &request.url;
        assert!(url.starts_with("https://auth.openai.com/api/accounts/authorize?client_id=dynamic_agent_client&"));
        assert!(url.contains("ext_agent_host_id=urn:uuid:abc-1&"), "{url}");
        assert!(url.contains("redirect_uri=http://127.0.0.1:1455/auth/callback&"), "{url}");
        assert!(url.contains("scope=openid%20profile%20email"), "{url}");
        assert!(url.contains(&format!("code_challenge={}&", challenge("verifier"))), "{url}");
        assert!(url.contains("state=state1&") && url.ends_with("nonce=nonce1"), "{url}");
        // RFC 7636's example.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_ne!(super::request("x").state, super::request("x").state);
    }

    #[test]
    fn the_callback_gives_the_code_and_client() {
        assert_eq!(
            callback("/auth/callback?code=c%2B1&state=s&client_id=%20cl%20", "s"),
            Ok(Callback { code: "c+1".into(), client_id: "cl".into() })
        );
        assert_eq!(
            callback("/auth/callback?error=access_denied&error_description=No%20thanks", "s"),
            Err(Failure::Denied("No thanks".into()))
        );
        assert!(matches!(callback("/auth/callback?code=c&state=t&client_id=x", "s"), Err(Failure::InvalidCallback(_))));
        assert!(matches!(callback("/auth/callback?code=c&state=s", "s"), Err(Failure::InvalidCallback(_))));
        assert_eq!(
            callback_target("GET /auth/callback?code=1 HTTP/1.1\r\nHost: x\r\n\r\n"),
            Some("/auth/callback?code=1")
        );
        assert_eq!(callback_target("GET /favicon.ico HTTP/1.1\r\n"), None);
    }

    #[test]
    fn the_token_answer_becomes_the_agents_sign_in() {
        let body = token_request_body(&Callback { code: "a b".into(), client_id: "cl".into() }, "v");
        assert_eq!(
            body,
            "grant_type=authorization_code&client_id=cl&code=a%20b&code_verifier=v&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback&resource=https%3A%2F%2Fapi.openai.com%2Fv1"
        );
        let answer =
            r#"{"access_token":"A","refresh_token":"R","scope":"openid chatgpt.tokens.use.direct","expires_in":3600}"#;
        let stored = credential(answer, "cl", 1000.).unwrap();
        assert_eq!(stored["expires"], json!((1000 + 3600 - 180) * 1000));
        assert_eq!(stored["clientId"], "cl");
        assert_eq!(stored["scopes"], json!(["openid", "chatgpt.tokens.use.direct"]));
        let narrow = r#"{"access_token":"A","refresh_token":"R","scope":"openid","expires_in":3600}"#;
        assert!(matches!(credential(narrow, "cl", 0.), Err(Failure::InvalidTokenResponse(_))));
    }

    #[test]
    fn a_refresh_names_the_client_and_the_resource() {
        assert_eq!(
            refresh_request_body("r/1", "cl"),
            "grant_type=refresh_token&client_id=cl&refresh_token=r%2F1&resource=https%3A%2F%2Fapi.openai.com%2Fv1"
        );
    }

    #[test]
    fn the_email_comes_from_the_id_token() {
        let payload = crate::base64::encode_url_safe(br#"{"email":"me@example.com"}"#);
        let answer = format!(r#"{{"id_token":"h.{payload}.s"}}"#);
        assert_eq!(email(&answer).as_deref(), Some("me@example.com"));
        assert_eq!(email("{}"), None);
    }
}

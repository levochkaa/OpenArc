//! Websites as handlers of links of a scheme, as `navigator.registerProtocolHandler` makes them: a webmail for
//! `mailto:`, a calendar for `webcal:`. OpenArc keeps the handlers itself, on every engine: a page script takes the
//! page's call (`SCRIPT`) and hands it to the shell through an `openarc://protocol-handler` address, the shell asks the
//! person, and links of the scheme from pages or other apps then open the handler's page.
//!
//! The rules are the HTML standard's: a scheme of its safelist or `web+` and letters; a handler address that holds
//! `%s`, is `http` or `https`, and has the page's origin; a page in a secure context.

use serde_json::{Value, json};

use crate::web::components::{UrlComponents, percent_decode};

/// The schemes a site may handle, as the HTML standard lists them, besides `web+` ones.
const SAFELIST: [&str; 22] = [
    "bitcoin",
    "ftp",
    "ftps",
    "geo",
    "im",
    "irc",
    "ircs",
    "magnet",
    "mailto",
    "matrix",
    "mms",
    "news",
    "nntp",
    "openpgp4fpr",
    "sftp",
    "sip",
    "sms",
    "smsto",
    "ssh",
    "tel",
    "webcal",
    "xmpp",
];

/// The address the page script loads in a hidden frame to hand a call over; its query has `scheme` and `url`.
pub const HANDOFF_HOST: &str = "protocol-handler";

/// Runs in each page's main world before its scripts: `navigator.registerProtocolHandler` hands the call to OpenArc
/// instead of the engine, which on some engines has no such call, and `unregisterProtocolHandler` does nothing.
pub const SCRIPT: &str = r#"(() => {
  if (window.__openArcProtocolHandlers || !window.navigator) return;
  window.__openArcProtocolHandlers = true;
  const register = function registerProtocolHandler(scheme, url) {
    const frame = document.createElement('iframe');
    frame.style.display = 'none';
    frame.src = 'openarc://protocol-handler?scheme=' + encodeURIComponent(String(scheme)) +
      '&url=' + encodeURIComponent(new URL(String(url), document.baseURI).href) +
      '&page=' + encodeURIComponent(location.href);
    (document.body || document.documentElement).appendChild(frame);
    setTimeout(() => frame.remove(), 1000);
  };
  const unregister = function unregisterProtocolHandler() {};
  for (const [name, value] of [['registerProtocolHandler', register], ['unregisterProtocolHandler', unregister]]) {
    try {
      Object.defineProperty(Navigator.prototype, name, { value, configurable: true, writable: true });
    } catch (error) {}
  }
})();"#;

/// A site that opens links of a scheme: `url` holds `%s` where the link goes.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProtocolHandler {
    pub scheme: String,
    pub url: String,
    /// The site's host, as the prompt and Settings name it.
    pub host: String,
}

/// The scheme in lower case when a site may handle it.
fn allowed_scheme(scheme: &str) -> Option<String> {
    let scheme = scheme.trim().to_ascii_lowercase();
    let web = scheme
        .strip_prefix("web+")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase()));
    (web || SAFELIST.contains(&scheme.as_str())).then_some(scheme)
}

/// Scheme, host and port of an `http` or `https` address, which two addresses share when they have one origin.
fn origin(url: &str) -> Option<(String, String, Option<i64>)> {
    let components = UrlComponents::parse(url)?;
    let scheme = components.scheme()?.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = components.host()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let port = components.port().filter(|port| *port != if scheme == "https" { 443 } else { 80 });
    Some((scheme, host, port))
}

/// A page whose calls count: `https`, or `http` on this computer, as browsers treat a secure context.
fn secure(page: &(String, String, Option<i64>)) -> bool {
    page.0 == "https"
        || matches!(page.1.as_str(), "localhost" | "127.0.0.1" | "[::1]")
        || page.1.ends_with(".localhost")
}

/// The handler a page's `registerProtocolHandler(scheme, url)` asks for, or `None` when the standard refuses it.
/// `url` comes resolved against the page by the page script.
#[uniffi::export(name = "core_protocol_handler_request")]
pub fn protocol_handler_request(scheme: String, url: String, page_url: String) -> Option<CoreProtocolHandler> {
    let scheme = allowed_scheme(&scheme)?;
    let page = origin(&page_url)?;
    if !secure(&page) || !url.contains("%s") || origin(&url)? != page {
        return None;
    }
    Some(CoreProtocolHandler { scheme, url, host: page.1 })
}

/// Reads the handlers kept in the preferences: a JSON list of `{scheme, url, host}`, the default for each scheme
/// first. Anything unreadable reads as none.
#[uniffi::export(name = "core_protocol_handlers_decode")]
pub fn protocol_handlers_decode(json: String) -> Vec<CoreProtocolHandler> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&json) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let field = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
            let handler = CoreProtocolHandler { scheme: field("scheme")?, url: field("url")?, host: field("host")? };
            allowed_scheme(&handler.scheme).is_some().then_some(handler)
        })
        .collect()
}

#[uniffi::export(name = "core_protocol_handlers_encode")]
pub fn protocol_handlers_encode(handlers: Vec<CoreProtocolHandler>) -> String {
    let items: Vec<Value> = handlers
        .iter()
        .map(|handler| json!({"host": handler.host, "scheme": handler.scheme, "url": handler.url}))
        .collect();
    Value::Array(items).to_string()
}

/// The handlers once the person allowed `handler`: it becomes its scheme's default, and an earlier copy of it goes.
#[uniffi::export(name = "core_protocol_handlers_adding")]
pub fn protocol_handlers_adding(
    handlers: Vec<CoreProtocolHandler>,
    handler: CoreProtocolHandler,
) -> Vec<CoreProtocolHandler> {
    std::iter::once(handler.clone()).chain(handlers.into_iter().filter(|kept| *kept != handler)).collect()
}

/// The handlers without `handler`, which Settings removes.
#[uniffi::export(name = "core_protocol_handlers_removing")]
pub fn protocol_handlers_removing(
    handlers: Vec<CoreProtocolHandler>,
    handler: CoreProtocolHandler,
) -> Vec<CoreProtocolHandler> {
    handlers.into_iter().filter(|kept| *kept != handler).collect()
}

/// Whether a page already has the handler, so its call asks nothing again.
#[uniffi::export(name = "core_protocol_handlers_contains")]
pub fn protocol_handlers_contains(handlers: Vec<CoreProtocolHandler>, handler: CoreProtocolHandler) -> bool {
    handlers.contains(&handler)
}

/// The page that opens `link` (`mailto:someone@example.com`): its scheme's default handler with `%s` replaced by
/// the link, percent-encoded as `encodeURIComponent` does. `None` without a handler for the scheme.
#[uniffi::export(name = "core_protocol_handler_target")]
pub fn protocol_handler_target(handlers: Vec<CoreProtocolHandler>, link: String) -> Option<String> {
    let scheme = link.split_once(':')?.0.to_ascii_lowercase();
    let handler = handlers.iter().find(|handler| handler.scheme == scheme)?;
    let mut encoded = String::new();
    for byte in link.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(handler.url.replacen("%s", &encoded, 1))
}

/// What links of a scheme are, for the prompt and Settings: "email" for `mailto`, else the scheme.
#[uniffi::export(name = "core_protocol_handler_kind")]
pub fn protocol_handler_kind(scheme: String) -> String {
    match scheme.as_str() {
        "mailto" => "email",
        "webcal" => "calendar",
        "tel" | "sip" => "phone",
        "sms" | "smsto" => "text message",
        "magnet" => "torrent",
        "irc" | "ircs" | "xmpp" | "im" | "matrix" => "chat",
        "geo" => "map",
        "news" | "nntp" => "news",
        "bitcoin" => "bitcoin",
        other => other.strip_prefix("web+").unwrap_or(other),
    }
    .to_owned()
}

/// The prompt's question: "mail.example.com wants to open email links".
#[uniffi::export(name = "core_protocol_handler_prompt")]
pub fn protocol_handler_prompt(handler: CoreProtocolHandler) -> String {
    format!("{} wants to open {} links", handler.host, protocol_handler_kind(handler.scheme))
}

/// The call a page script handed over: the `scheme`, `url` and `page` of an `openarc://protocol-handler` address, or
/// `None` for any other address.
#[uniffi::export(name = "core_protocol_handler_handoff")]
pub fn protocol_handler_handoff(address: String) -> Option<CoreProtocolHandlerCall> {
    let components = UrlComponents::parse(&address)?;
    if components.scheme()?.to_ascii_lowercase() != "openarc" || components.host()?.to_ascii_lowercase() != HANDOFF_HOST
    {
        return None;
    }
    let items = components.percent_encoded_query_items()?;
    let value = |name: &str| {
        items
            .iter()
            .find(|item| item.name == name)
            .and_then(|item| item.value.as_deref())
            .and_then(|value| percent_decode(value, &[]))
    };
    Some(CoreProtocolHandlerCall { scheme: value("scheme")?, url: value("url")?, page: value("page")? })
}

/// A page's `registerProtocolHandler` call, as the page script hands it over.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProtocolHandlerCall {
    pub scheme: String,
    pub url: String,
    /// The page that called, by its own word: the rules check the handler against it, and the prompt names the
    /// handler's own host, so a page that lies gains nothing.
    pub page: String,
}

#[uniffi::export(name = "core_protocol_handler_script")]
pub fn protocol_handler_script() -> String {
    SCRIPT.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handler(scheme: &str, url: &str, host: &str) -> CoreProtocolHandler {
        CoreProtocolHandler { scheme: scheme.into(), url: url.into(), host: host.into() }
    }

    #[test]
    fn the_standards_rules_decide_which_calls_count() {
        let page = "https://mail.example.com/inbox";
        let mail =
            protocol_handler_request("MailTo".into(), "https://mail.example.com/compose?to=%s".into(), page.into());
        assert_eq!(mail, Some(handler("mailto", "https://mail.example.com/compose?to=%s", "mail.example.com")));
        assert!(
            protocol_handler_request("web+notes".into(), "https://mail.example.com/n?u=%s".into(), page.into())
                .is_some()
        );
        // Not on the safelist, no %s, another origin, an insecure page.
        assert!(protocol_handler_request("http".into(), "https://mail.example.com/?%s".into(), page.into()).is_none());
        assert!(protocol_handler_request("web+".into(), "https://mail.example.com/?%s".into(), page.into()).is_none());
        assert!(
            protocol_handler_request("mailto".into(), "https://mail.example.com/compose".into(), page.into()).is_none()
        );
        assert!(protocol_handler_request("mailto".into(), "https://evil.example/?%s".into(), page.into()).is_none());
        assert!(
            protocol_handler_request(
                "mailto".into(),
                "http://mail.example.com/?%s".into(),
                "http://mail.example.com/".into()
            )
            .is_none()
        );
        assert!(
            protocol_handler_request(
                "mailto".into(),
                "http://127.0.0.1:8000/c?%s".into(),
                "http://127.0.0.1:8000/".into()
            )
            .is_some()
        );
    }

    #[test]
    fn a_link_opens_its_schemes_default_with_the_link_encoded() {
        let handlers = protocol_handlers_adding(
            vec![handler("mailto", "https://old.example/?to=%s", "old.example")],
            handler("mailto", "https://mail.example.com/compose?to=%s", "mail.example.com"),
        );
        assert_eq!(
            protocol_handler_target(handlers.clone(), "mailto:a@b.example?subject=Hi there".into()).as_deref(),
            Some("https://mail.example.com/compose?to=mailto%3Aa%40b.example%3Fsubject%3DHi%20there")
        );
        assert_eq!(protocol_handler_target(handlers.clone(), "webcal:x".into()), None);
        let kept = protocol_handlers_decode(protocol_handlers_encode(handlers.clone()));
        assert_eq!(kept, handlers);
        let removed = protocol_handlers_removing(kept, handlers[0].clone());
        assert_eq!(removed, vec![handler("mailto", "https://old.example/?to=%s", "old.example")]);
        assert!(protocol_handlers_decode("not json".into()).is_empty());
    }

    #[test]
    fn the_page_script_hands_its_call_over_in_an_address() {
        let call = protocol_handler_handoff(
            "openarc://protocol-handler?scheme=mailto&url=https%3A%2F%2Fmail.example.com%2Fc%3Fto%3D%25s\
             &page=https%3A%2F%2Fmail.example.com%2F"
                .into(),
        );
        assert_eq!(
            call,
            Some(CoreProtocolHandlerCall {
                scheme: "mailto".into(),
                url: "https://mail.example.com/c?to=%s".into(),
                page: "https://mail.example.com/".into(),
            })
        );
        assert_eq!(protocol_handler_handoff("openarc://share?x=1".into()), None);
        assert_eq!(
            protocol_handler_prompt(handler("mailto", "", "mail.example.com")),
            "mail.example.com wants to open email links"
        );
    }
}

//! The person's own data for agents, as the AppKit interface's `BrowserAgentService` serves it: visited pages, notes
//! and downloads to read, a download with the page's cookies, and the saved sign-ins: their names, and a sign-in
//! the browser fills itself after the person allows it, so the agent never sees the password.

use serde_json::{Map, Value, json};

use super::{Agents, Answer, Params, devtools, front, loaded_target, required, run, text};
use crate::profiles::WINDOW_PROFILE;
use crate::saved_logins::SavedLogin;
use crate::ui::{
    password_prompt,
    settings::strings::{t, tf},
    window::BrowserWindow,
};

/// How many entries a list holds when the agent asks for no number, and at most.
fn limit(params: &Params, fallback: usize) -> usize {
    params.get("limit").and_then(Value::as_f64).map_or(fallback, |value| value as usize).clamp(1, 200)
}

/// Seconds since 1970 as an ISO 8601 time in UTC, as `ISO8601DateFormatter` writes it.
pub(super) fn date(seconds: f64) -> String {
    let seconds = seconds.max(0.) as i64;
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days to a civil date (Howard Hinnant's algorithm).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", time / 3_600, time % 3_600 / 60, time % 60)
}

/// Visited pages: the best matches of a query, or the latest.
pub(super) async fn history(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    cx.update(|cx| front(params, cx))?;
    let (query, maximum) = (text(params, "query").unwrap_or_default().to_owned(), limit(params, 20) as u32);
    let pages =
        cx.background_executor().spawn(async move { crate::ui::favicons::history_pages(&query, maximum) }).await;
    Ok(pages
        .into_iter()
        .map(|page| {
            let mut entry = Map::new();
            entry.insert("title".into(), page.title.into());
            entry.insert("url".into(), page.url_string.into());
            entry.insert("visits".into(), page.visit_count.into());
            if page.last_visit > 0. {
                entry.insert("lastVisit".into(), date(page.last_visit).into());
            }
            Value::Object(entry)
        })
        .collect::<Vec<_>>()
        .into())
}

/// The person's notes: those matching a query, or the latest edited. Read-only.
pub(super) fn notes(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let query = text(params, "query").unwrap_or_default();
    let found = cx.update(|cx| {
        let window = front(params, cx)?;
        Ok::<_, String>(window.read(cx).map(|view| view.agent_notes(query, limit(params, 20))).unwrap_or_default())
    })?;
    Ok(found
        .into_iter()
        .map(|note| json!({"id": note.id, "title": note.title, "updated": date(note.updated), "snippet": note.snippet}))
        .collect::<Vec<_>>()
        .into())
}

pub(super) fn note(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let id = required(params, "id")?;
    let found = cx.update(|cx| {
        let window = front(params, cx)?;
        Ok::<_, String>(window.read(cx).ok().and_then(|view| view.agent_note(id)))
    })?;
    let note = found.ok_or_else(|| format!("No note {id}. See `openarc notes`."))?;
    Ok(json!({
        "id": note.id,
        "title": note.title,
        "created": date(note.created),
        "updated": date(note.updated),
        "markdown": note.markdown,
    }))
}

/// The window's downloads, running ones included, newest first.
pub(super) fn downloads(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let items = cx.update(|cx| {
        let window = front(params, cx)?;
        Ok::<_, String>(window.read(cx).map(BrowserWindow::agent_downloads).unwrap_or_default())
    })?;
    Ok(items
        .into_iter()
        .take(limit(params, 20))
        .map(|(item, started, engine)| {
            let state = match item.state {
                crate::engine::DownloadState::InProgress => "inProgress",
                crate::engine::DownloadState::Complete => "completed",
                crate::engine::DownloadState::Canceled => "canceled",
                crate::engine::DownloadState::Interrupted => "interrupted",
            };
            let mut entry = Map::new();
            entry.insert("id".into(), format!("{engine}-{}", item.id).into());
            entry.insert("file".into(), item.file_name.into());
            entry.insert("url".into(), item.url.into());
            entry.insert("state".into(), state.into());
            entry.insert("receivedBytes".into(), item.received_bytes.into());
            entry.insert("totalBytes".into(), item.total_bytes.into());
            if let Some(started) = started {
                entry.insert("started".into(), date(started).into());
            }
            if !item.path.is_empty() {
                entry.insert("path".into(), item.path.into());
            }
            Value::Object(entry)
        })
        .collect::<Vec<_>>()
        .into())
}

/// An address against the page's own: absolute, or resolved from the page's.
fn absolute(text: &str, base: &str) -> Option<String> {
    let text = text.trim();
    if let Some((scheme, _)) = text.split_once("://") {
        return ["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()).then(|| text.to_owned());
    }
    let (scheme, rest) = base.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if let Some(path) = text.strip_prefix("//") {
        return Some(format!("{scheme}://{path}"));
    }
    if text.starts_with('/') {
        return Some(format!("{scheme}://{authority}{text}"));
    }
    let path = &rest[authority.len()..];
    let directory = path.split(['?', '#']).next().unwrap_or_default();
    let directory = directory.rsplit_once('/').map_or("", |(directory, _)| directory);
    Some(format!("{scheme}://{authority}{directory}/{text}"))
}

fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    Some(authority.split(':').next().unwrap_or(authority))
}

/// Fetches an address with the cookies the page's profile has for it, and saves the answer.
pub(super) async fn download(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let wanted = required(params, "url")?;
    let url = absolute(wanted, &target.tab.url)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
        .ok_or_else(|| format!("{wanted} is not a web address."))?;
    let cookies = devtools(cx, page, "Network.getCookies", json!({"urls": [url]})).await?;
    let cookie = cookies
        .get("cookies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|cookie| Some(format!("{}={}", cookie.get("name")?.as_str()?, cookie.get("value")?.as_str()?)))
        .collect::<Vec<_>>()
        .join("; ");
    let user_agent =
        run(cx, page, "navigator.userAgent").await.ok().and_then(|value| value.as_str().map(str::to_owned));
    let referer = if host(&target.tab.url) == host(&url) { target.tab.url.clone() } else { String::new() };
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.subsec_nanos());
    let partial = std::env::temp_dir().join(format!("openarc-{:08x}.download", nanos ^ std::process::id()));
    let fetched = {
        let (url, partial) = (url.clone(), partial.to_string_lossy().into_owned());
        cx.background_executor()
            .spawn(async move {
                openarc_native::agent::download(
                    &url,
                    &cookie,
                    user_agent.as_deref().unwrap_or_default(),
                    &referer,
                    &partial,
                )
            })
            .await
    };
    let mut answer = match serde_json::from_str::<Value>(&fetched) {
        Ok(Value::Object(answer)) => answer,
        _ => Map::new(),
    };
    if let Some(error) = answer.remove("error") {
        let _ = std::fs::remove_file(&partial);
        return Err(error.as_str().unwrap_or("The download failed.").to_owned());
    }
    let file = answer.get("file").and_then(Value::as_str).filter(|file| !file.is_empty()).unwrap_or("download");
    let path = text(params, "path").map(str::to_owned).unwrap_or_else(|| {
        std::env::temp_dir()
            .join(format!("openarc-{:08x}-{file}", nanos.rotate_left(13) ^ std::process::id()))
            .to_string_lossy()
            .into_owned()
    });
    if std::fs::rename(&partial, &path).is_err() {
        let copied = std::fs::copy(&partial, &path);
        let _ = std::fs::remove_file(&partial);
        copied.map_err(|error| format!("The file could not be written to {path}: {error}."))?;
    }
    answer.insert("path".into(), path.into());
    answer.insert("url".into(), url.into());
    Ok(Value::Object(answer))
}

// MARK: - Passwords

/// The saved sign-ins: each one's site and username, never a password.
async fn saved_logins(cx: &gpui::AsyncApp) -> Vec<SavedLogin> {
    cx.update(|cx| crate::saved_logins::list(WINDOW_PROFILE, cx)).await
}

/// Headless: the saved sign-ins from the profile's file, with the key each is kept under; `None` elsewhere.
fn kept_logins() -> Option<Vec<crate::saved_logins::SavedLogin>> {
    let prefix = password_prompt::credential_prefix(WINDOW_PROFILE);
    crate::credentials::file_store().map(|store| crate::saved_logins::logins_from_keys(&prefix, store.names(&prefix)))
}

const HEADLESS_LOGINS_ONLY: &str = "This OpenArc has a window: it keeps a sign-in when you sign in on the page, and \
                                    Settings > Passwords edits them.";

/// `openarc logins add`: keeps a sign-in the person typed at the command line, where no page prompt can offer to.
/// Headless only. The password comes over the socket once and is never sent back.
pub(super) async fn add_login(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    #[cfg(target_os = "linux")]
    {
        if crate::credentials::file_store().is_none() {
            return Err(HEADLESS_LOGINS_ONLY.into());
        }
        let address = required(params, "url")?;
        let address = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
        let origin = openarc_core::import::password_origin(&address)
            .ok_or("A sign-in belongs to a site: give its http or https address.")?;
        let (username, password) = (required(params, "username")?.to_owned(), required(params, "password")?);
        if password.is_empty() {
            return Err("The password is empty.".into());
        }
        let login = openarc_core::import::CoreImportedLogin {
            origin: origin.clone(),
            username: username.clone(),
            password: password.to_owned(),
        };
        let kept = cx.update(|cx| crate::saved_logins::import(WINDOW_PROFILE, vec![login], cx)).await;
        if kept == 1 {
            Ok(json!({"origin": origin, "username": username}))
        } else {
            Err("The sign-in could not be kept.".into())
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (cx, params);
        Err(HEADLESS_LOGINS_ONLY.into())
    }
}

/// `openarc logins remove`: forgets a kept sign-in. Headless only.
pub(super) async fn remove_login(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let Some(kept) = kept_logins() else { return Err(HEADLESS_LOGINS_ONLY.into()) };
    let address = required(params, "url")?;
    let address = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
    let origin = password_prompt::origin_of(&address).ok_or("Give the site's address.")?;
    let username = text(params, "username");
    let matching: Vec<_> = kept
        .into_iter()
        .filter(|login| login.origin == origin && username.is_none_or(|name| login.username == name))
        .collect();
    match matching.as_slice() {
        [] => Err(format!("No saved sign-in for {origin}. See `openarc logins`.")),
        [login] => {
            cx.update(|cx| crate::saved_logins::delete(login, WINDOW_PROFILE, cx)).await;
            Ok(json!({"removed": {"origin": login.origin, "username": login.username}}))
        }
        several => Err(format!(
            "Several sign-ins for {origin}: {}. Name one.",
            several.iter().map(|login| login.username.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Names only: the saved sign-ins for a site, never their passwords.
pub(super) async fn logins(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let host = text(params, "host").map(str::to_lowercase);
    Ok(saved_logins(cx)
        .await
        .into_iter()
        .filter(|login| host.as_ref().is_none_or(|host| login.host().to_lowercase().contains(host)))
        .map(|login| json!({"origin": login.origin, "username": login.username}))
        .collect::<Vec<_>>()
        .into())
}

/// Keep the store's original key, including the per-account suffix for a site's additional sign-ins.
fn select_login(saved: Vec<SavedLogin>, origin: &str, wanted: Option<&str>) -> Result<SavedLogin, String> {
    let mut matching =
        saved.into_iter().filter(|login| login.origin == origin && wanted.is_none_or(|name| login.username == name));
    let Some(login) = matching.next() else {
        return Err(format!("No saved sign-in for {origin}. See `openarc logins`."));
    };
    if matching.next().is_some() {
        return Err(format!("Several sign-ins for {origin}. Pass one as username."));
    }
    Ok(login)
}

#[cfg(any(test, not(target_os = "macos")))]
fn sign_in_approved(choice: Option<usize>) -> bool {
    choice == Some(1)
}

/// Each desktop sign-in needs a separate decision, including when the agent itself has standing approval.
async fn approve(cx: &gpui::AsyncApp, target: &super::Target, login: &SavedLogin) -> bool {
    if crate::headless::enabled() {
        return crate::headless::agents_allowed() && crate::credentials::file_store().is_some();
    }
    let title = tf("browser.agent.signin_prompt", &[&login.username, &login.origin]);
    let detail = t("browser.agent.signin_detail");
    let (answered, answer) = async_channel::bounded(1);
    #[cfg(not(target_os = "macos"))]
    super::ask_in_window(
        Some(target.window),
        &title,
        &detail,
        &[&t("browser.agent.signin_deny"), &t("browser.agent.signin_allow")],
        cx,
        move |choice| {
            answered.try_send(sign_in_approved(choice)).ok();
        },
    );
    #[cfg(target_os = "macos")]
    {
        let _ = target;
        let activate = cx.update(|cx| super::windows::engine(cx).is_some_and(|(_, activate)| activate));
        openarc_native::agent::ask(
            &title,
            &detail,
            None,
            [&t("browser.agent.signin_allow"), "", &t("browser.agent.signin_deny")],
            super::ANSWER_TIMEOUT,
            activate,
            move |choice| {
                answered.try_send(choice == openarc_native::agent::Answer::Always).ok();
            },
        );
    }
    answer.recv().await == Ok(true)
}

// Only check whether the main frame offers an editable sign-in field. No input values cross the bridge.
const SIGN_IN_DOCUMENT: &str = r#"(() => {
    const field = document.querySelector('input[type=password]');
    if (!field || !field.matches(':enabled') || field.readOnly) return null;
    return field.autocomplete.toLowerCase().split(/\s+/).includes('new-password') ? null : performance.timeOrigin;
})()"#;

fn sign_in_document(value: Value) -> Result<serde_json::Number, String> {
    match value {
        Value::Number(document) => Ok(document),
        _ => Err("This page has no editable password field in its main frame.".into()),
    }
}

/// The browser fills the password into the main frame after approval. The agent can no longer run scripts
/// on the filled document.
pub(super) async fn sign_in(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    let (target, page) = loaded_target(cx, params).await?;
    let origin = password_prompt::origin_of(&target.tab.url).ok_or("Passwords are not available on this page.")?;
    let scope = |cx: &gpui::App| {
        let service = &cx.global::<Agents>().service;
        (service.signin_epoch, service.owner_of_tab(&target.tab.id))
    };
    let initial = cx.update(|cx| scope(cx));
    let still_current = || {
        cx.update(|cx| {
            scope(cx) == initial
                && super::find(&target.tab.id, cx).is_some_and(|live| {
                    live.window.window_id() == target.window.window_id()
                        && live.tab.page == Some(page)
                        && live.tab.url == target.tab.url
                })
                && target.window.read(cx).is_ok_and(|view| view.agent_can_sign_in(page))
        })
    };
    if !still_current() {
        return Err("Passwords are not available on this page.".into());
    }
    let document = sign_in_document(run(cx, page, SIGN_IN_DOCUMENT).await?)?;
    let login = select_login(saved_logins(cx).await, &origin, text(params, "username"))?;
    let changed = "The page changed while waiting for sign-in approval.";
    if !still_current() {
        return Err(changed.into());
    }
    if !approve(cx, &target, &login).await {
        return Err("The person declined this sign-in.".into());
    }
    // The prompt and the system store can both yield while the page navigates or the tab is handed off.
    let same_document = async || {
        still_current()
            && matches!(run(cx, page, SIGN_IN_DOCUMENT).await, Ok(Value::Number(now)) if now == document)
            && still_current()
    };
    if !same_document().await {
        return Err(changed.into());
    }
    let password = cx
        .update(|cx| crate::saved_logins::password(&login, WINDOW_PROFILE, cx))
        .await
        .ok_or("The password could not be read.")?;
    if !same_document().await {
        return Err(changed.into());
    }
    let username = login.username;
    let filled = cx.update(|cx| {
        target.window.read(cx).is_ok_and(|view| view.agent_fill_password(page, &origin, &username, &password))
    });
    if !filled {
        return Err("This page has no frame to sign in on.".into());
    }
    // The value now sits in the page, so scripts can't read it back from here.
    cx.update_global::<Agents, _>(|agents, _| {
        agents.service.sealed.entry(target.tab.id).or_default().insert(document.to_string())
    });
    Ok(json!({"fillRequestedFor": username, "origin": origin}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_form_means_no_sign_in_prompt() {
        assert!(sign_in_document(Value::Null).is_err());
        assert!(sign_in_document(json!(false)).is_err());
        assert_eq!(sign_in_document(json!(42)).unwrap().as_u64(), Some(42));
    }

    #[test]
    fn desktop_sign_in_needs_an_explicit_allow() {
        assert!(sign_in_approved(Some(1)));
        for answer in [None, Some(0), Some(2), Some(usize::MAX)] {
            assert!(!sign_in_approved(answer));
        }
    }

    #[test]
    fn sign_in_needs_the_approved_origin_and_profile() {
        let origin = "https://example.test";
        let logins = crate::saved_logins::logins_from_keys(
            "demo:",
            vec![(format!("demo:{origin}"), "demo-user".into()), (format!("other:{origin}"), "other".into())],
        );
        for site in [
            "http://example.test",
            "https://example.test:8443",
            "https://sub.example.test",
            "https://example.test.invalid",
        ] {
            assert!(select_login(logins.clone(), site, Some("demo-user")).is_err());
        }
        assert!(select_login(logins.clone(), origin, Some("other")).is_err());
        assert_eq!(select_login(logins, origin, None).unwrap().username, "demo-user");
    }

    #[test]
    fn sign_in_keeps_the_selected_secondary_account_key() {
        let origin = "https://example.test:8443";
        let secondary = (format!("demo:{origin}#second"), "second".to_owned());
        let expected = crate::saved_logins::logins_from_keys("demo:", vec![secondary.clone()]).remove(0);
        let logins =
            crate::saved_logins::logins_from_keys("demo:", vec![(format!("demo:{origin}"), "first".into()), secondary]);
        assert!(select_login(logins.clone(), origin, None).is_err());
        assert!(select_login(logins.clone(), origin, Some("missing")).is_err());
        assert_eq!(select_login(logins, origin, Some("second")).unwrap(), expected);
    }

    #[test]
    fn writes_times_as_utc() {
        assert_eq!(date(0.), "1970-01-01T00:00:00Z");
        assert_eq!(date(1_765_097_045.), "2025-12-07T08:44:05Z");
        assert_eq!(date(951_825_600.), "2000-02-29T12:00:00Z");
    }

    #[test]
    fn resolves_addresses_from_the_page() {
        let page = "https://example.com/files/list?page=2";
        assert_eq!(absolute("report.pdf", page).as_deref(), Some("https://example.com/files/report.pdf"));
        assert_eq!(absolute("/report.pdf", page).as_deref(), Some("https://example.com/report.pdf"));
        assert_eq!(absolute("//cdn.example.com/a", page).as_deref(), Some("https://cdn.example.com/a"));
        assert_eq!(absolute("http://other.test/a", page).as_deref(), Some("http://other.test/a"));
        assert_eq!(absolute("ftp://other.test/a", page), None);
        assert_eq!(host("https://user@example.com:8080/a"), Some("example.com"));
    }
}

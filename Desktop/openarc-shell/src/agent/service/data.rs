//! The person's own data for agents, as the AppKit interface's `BrowserAgentService` serves it: visited pages, notes
//! and downloads to read, a download with the page's cookies, and the saved sign-ins: their names, and a sign-in
//! the browser fills itself after the person allows it, so the agent never sees the password.

use serde_json::{Map, Value, json};

use super::{Agents, Answer, Params, devtools, front, loaded_target, required, run, text, windows};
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
fn saved_logins() -> Vec<(String, String)> {
    let prefix = password_prompt::credential_prefix(crate::profiles::WINDOW_PROFILE);
    // Headless: the sign-ins the profile's own file keeps (`crate::credentials`).
    if let Some(kept) = kept_logins() {
        return kept.into_iter().map(|login| (login.origin, login.username)).collect();
    }
    let mut logins: Vec<(String, String)> = openarc_native::agent::keychain_accounts(&prefix)
        .into_iter()
        .filter_map(|(server, account)| Some((server.strip_prefix(&prefix)?.to_owned(), account)))
        .collect();
    logins.sort_by(|left, right| {
        (password_prompt::host_of(&left.0), &left.1).cmp(&(password_prompt::host_of(&right.0), &right.1))
    });
    logins
}

/// Headless: the saved sign-ins from the profile's file, with the key each is kept under; `None` elsewhere.
fn kept_logins() -> Option<Vec<crate::saved_logins::SavedLogin>> {
    let prefix = password_prompt::credential_prefix(crate::profiles::WINDOW_PROFILE);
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
        let kept = cx.update(|cx| crate::saved_logins::import(crate::profiles::WINDOW_PROFILE, vec![login], cx)).await;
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
            cx.update(|cx| crate::saved_logins::delete(login, crate::profiles::WINDOW_PROFILE, cx)).await;
            Ok(json!({"removed": {"origin": login.origin, "username": login.username}}))
        }
        several => Err(format!(
            "Several sign-ins for {origin}: {}. Name one.",
            several.iter().map(|login| login.username.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// A desktop without an agent approval flow cannot offer saved sign-ins. Report this
/// separately from a supported store that has no matching entries.
fn require_sign_in_support() -> Result<(), String> {
    if cfg!(target_os = "macos") || crate::credentials::file_store().is_some() {
        Ok(())
    } else {
        Err("Agent access to saved sign-ins is unavailable in this desktop build. Sign in in the browser.".into())
    }
}

/// Names only: the saved sign-ins for a site, never their passwords.
pub(super) fn logins(params: &Params) -> Answer {
    require_sign_in_support()?;
    let host = text(params, "host").map(str::to_lowercase);
    Ok(saved_logins()
        .into_iter()
        .filter(|(origin, _)| {
            host.as_ref().is_none_or(|host| password_prompt::host_of(origin).to_lowercase().contains(host))
        })
        .map(|(origin, username)| json!({"origin": origin, "username": username}))
        .collect::<Vec<_>>()
        .into())
}

/// Asks the person before a sign-in, as the AppKit interface does, in an alert over every app.
async fn approve(cx: &gpui::AsyncApp, username: &str, host: &str) -> bool {
    // Headless with `--allow-agents`: the person allowed saved sign-ins when they started it, and cannot be asked.
    if crate::headless::agents_allowed() {
        return true;
    }
    let activate = cx.update(|cx| windows::engine(cx).is_some_and(|(_, activate)| activate));
    let (answered, answer) = async_channel::bounded(1);
    openarc_native::agent::ask(
        &tf("browser.agent.signin_prompt", &[username, host]),
        &t("browser.agent.signin_detail"),
        None,
        [&t("browser.agent.signin_allow"), "", &t("browser.agent.signin_deny")],
        super::ANSWER_TIMEOUT,
        activate,
        move |choice| {
            answered.try_send(choice).ok();
        },
    );
    answer.recv().await == Ok(openarc_native::agent::Answer::Always)
}

/// Signs in on the page with its site's saved sign-in once the person allows it; the browser fills the password into
/// the main frame, and scripts stay off on the page until it navigates.
pub(super) async fn sign_in(cx: &gpui::AsyncApp, params: &Params) -> Answer {
    require_sign_in_support()?;
    let (target, page) = loaded_target(cx, params).await?;
    if !cx.update(|cx| target.window.read(cx).is_ok_and(|view| view.agent_can_sign_in(page))) {
        return Err("Passwords are not available on this page.".into());
    }
    let origin = password_prompt::origin_of(&target.tab.url)
        .filter(|origin| origin.starts_with("http"))
        .ok_or("Passwords are not available on this page.")?;
    let saved: Vec<String> =
        saved_logins().into_iter().filter(|(site, _)| *site == origin).map(|(_, username)| username).collect();
    let wanted = text(params, "username");
    let username = match wanted {
        Some(name) => saved.iter().find(|saved| saved.as_str() == name),
        None => saved.first(),
    }
    .cloned()
    .ok_or_else(|| format!("No saved sign-in for {origin}. See `openarc logins`."))?;
    if saved.len() > 1 && wanted.is_none() {
        return Err(format!("Several sign-ins for {origin}: {}. Pass one as username.", saved.join(", ")));
    }
    let owned = || cx.update(|cx| cx.global::<Agents>().service.sessions.is_agent_tab(&target.tab.id));
    let initially_owned = owned();
    let Value::Number(document) = run(cx, page, "performance.timeOrigin").await? else {
        return Err("Could not verify the document for sign-in.".into());
    };
    if !approve(cx, &username, &password_prompt::host_of(&origin)).await {
        return Err("The person declined this sign-in.".into());
    }
    if initially_owned != owned() {
        return Err("The tab was handed off while waiting for sign-in approval.".into());
    }
    // The site's first sign-in is kept under the site's key; headless knows each one's own key.
    let key = kept_logins()
        .and_then(|kept| kept.into_iter().find(|login| login.origin == origin && login.username == username))
        .map(|login| login.key().to_owned())
        .unwrap_or_else(|| password_prompt::credential_key(crate::profiles::WINDOW_PROFILE, &origin));
    let read = cx.update(|cx| crate::credentials::read(&key, cx));
    let password = match read.await {
        Ok(Some((account, secret))) if account == username => String::from_utf8_lossy(&secret).into_owned(),
        _ => return Err("The password could not be read.".into()),
    };
    if !matches!(run(cx, page, "performance.timeOrigin").await, Ok(Value::Number(now)) if now == document)
        || initially_owned != owned()
        || !cx.update(|cx| super::find(&target.tab.id, cx).is_some_and(|live| live.tab.url == target.tab.url))
    {
        return Err("The page changed while waiting for sign-in approval.".into());
    }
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
    Ok(json!({"signedInAs": username, "origin": origin}))
}

#[cfg(test)]
mod tests {
    use super::*;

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

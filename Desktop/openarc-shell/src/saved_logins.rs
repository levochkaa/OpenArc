//! The saved sign-ins Settings ▸ Passwords lists, copies, edits and deletes.
//!
//! macOS: the AppKit interface's keychain items (`BrowserKeychainPasswordStore`), one generic item per origin and
//! username in a service per profile, so both interfaces show the same sign-ins.
//!
//! Windows and Linux: the sign-ins the shell's password prompt keeps in the system's credential store
//! (`ui/password_prompt.rs`), separate for each profile: a site's first under its key, each further one under the key
//! and its username. Windows lists them through CredEnumerateW by their names' prefix (GPUI names a credential
//! `zed:url=<key>`). The Secret Service only matches attributes whole, and the items carry their key and username
//! alone, so Linux lists the default collection's items and keeps those whose `url` starts with the prefix. Listing
//! reads names and usernames only, never a password, and asks nothing: the keyring stays locked if it is.

use gpui::{App, Task};

/// A saved sign-in, without its password.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SavedLogin {
    pub origin: String,
    pub username: String,
    /// The original keychain service on macOS, or the credential store key on Windows and Linux.
    key: String,
}

impl SavedLogin {
    /// A stale Settings row cannot address a different profile, even for the same site and username.
    pub(crate) fn belongs_to(&self, profile: &str) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.key == keychain_service(profile)
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.key.starts_with(&crate::ui::password_prompt::credential_prefix(profile))
        }
    }

    /// The credential store's key the sign-in is kept under.
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// The site as the rows name it: the origin's host (`BrowserSavedLogin.host`).
    pub fn host(&self) -> String {
        host(&self.origin)
    }
}

/// An origin's host, without its scheme, port or path.
pub fn host(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or(rest);
    match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or(bracketed),
        None => authority.split(':').next().unwrap_or(authority),
    }
    .to_owned()
}

/// Sorted by host, then username, as `BrowserKeychainPasswordStore.allLogins` sorts them.
fn sorted(mut logins: Vec<SavedLogin>) -> Vec<SavedLogin> {
    logins.sort_by(|left, right| (left.host(), &left.username).cmp(&(right.host(), &right.username)));
    logins
}

#[cfg(target_os = "macos")]
fn keychain_service(profile: &str) -> String {
    let service = format!("com.levochkaa.OpenArc.passwords.{profile}");
    match crate::session::runtime_suffix(crate::launch::args()) {
        Some(suffix) => format!("{service}.runtime-{suffix}"),
        None => service,
    }
}

/// macOS: the keychain item's account, the origin and username a line each.
#[cfg(target_os = "macos")]
fn account(login: &SavedLogin) -> String {
    format!("{}\n{}", login.origin, login.username)
}

/// macOS: a site's sign-ins in the profile with their passwords, for the shell's save and fill prompts, which keep
/// them where Settings ▸ Passwords and the AppKit interface read them.
#[cfg(target_os = "macos")]
pub fn site_sign_ins(origin: &str, profile: &str) -> Vec<(String, Vec<u8>)> {
    let service = keychain_service(profile);
    let mut usernames: Vec<String> = openarc_native::settings::keychain_accounts(&service)
        .into_iter()
        .filter_map(|account| {
            let (site, username) = account.split_once('\n')?;
            (site == origin).then(|| username.to_owned())
        })
        .collect();
    usernames.sort();
    usernames
        .into_iter()
        .filter_map(|username| {
            let secret = openarc_native::settings::keychain_data(&service, &format!("{origin}\n{username}"))?;
            Some((username, secret))
        })
        .collect()
}

/// macOS: keeps a sign-in in the profile as the AppKit interface does (`BrowserKeychainPasswordStore.save`).
#[cfg(target_os = "macos")]
pub fn keep(origin: &str, username: &str, password: &str, profile: &str) -> bool {
    let login = SavedLogin { origin: origin.to_owned(), username: username.to_owned(), key: keychain_service(profile) };
    let label = format!("OpenArc: {}", login.host());
    openarc_native::settings::set_keychain_data(&login.key, &account(&login), &label, Some(password.as_bytes()))
}

/// The sign-ins kept under `prefix` from the credential store's names and usernames: a site's first is
/// `<prefix><origin>` with its username in the item, a further one `<prefix><origin>#<username>`. A username kept
/// under both shows once, under the site's key.
pub(crate) fn logins_from_keys(prefix: &str, items: Vec<(String, String)>) -> Vec<SavedLogin> {
    let mut logins: Vec<SavedLogin> = Vec::new();
    // The site's keys first, so a further key that repeats one of them is the one left out.
    let mut items: Vec<(String, String)> = items.into_iter().filter(|(key, _)| key.starts_with(prefix)).collect();
    items.sort_by_key(|(key, _)| key[prefix.len()..].contains('#'));
    for (key, username) in items {
        let rest = &key[prefix.len()..];
        let (origin, username) = match rest.split_once('#') {
            Some((origin, further)) => (origin, further.to_owned()),
            None => (rest, username),
        };
        if origin.is_empty() || logins.iter().any(|kept| kept.origin == origin && kept.username == username) {
            continue;
        }
        logins.push(SavedLogin { origin: origin.to_owned(), username, key });
    }
    sorted(logins)
}

/// GPUI's name for a credential of this key in Windows' Credential Manager (`windows_credentials_target_name`).
#[cfg(windows)]
const WINDOWS_TARGET_PREFIX: &str = "zed:url=";

/// The profile's saved sign-ins, without their passwords.
pub fn list(profile: &str, cx: &App) -> Task<Vec<SavedLogin>> {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        let service = keychain_service(profile);
        let logins = openarc_native::settings::keychain_accounts(&service)
            .into_iter()
            .filter_map(|account| {
                let (origin, username) = account.split_once('\n')?;
                Some(SavedLogin { origin: origin.to_owned(), username: username.to_owned(), key: service.clone() })
            })
            .collect();
        Task::ready(sorted(logins))
    }
    #[cfg(windows)]
    {
        let prefix = crate::ui::password_prompt::credential_prefix(profile);
        cx.background_executor().spawn(async move {
            let items = openarc_native::settings::credential_accounts(&format!("{WINDOWS_TARGET_PREFIX}{prefix}"))
                .into_iter()
                .filter_map(|(target, username)| {
                    Some((target.strip_prefix(WINDOWS_TARGET_PREFIX)?.to_owned(), username))
                })
                .collect();
            logins_from_keys(&prefix, items)
        })
    }
    #[cfg(target_os = "linux")]
    {
        let prefix = crate::ui::password_prompt::credential_prefix(profile);
        // Headless: the profile's own file keeps them (`crate::credentials`).
        if let Some(store) = crate::credentials::file_store() {
            return Task::ready(logins_from_keys(&prefix, store.names(&prefix)));
        }
        cx.background_executor().spawn(async move {
            match secret_service_items(&prefix).await {
                Ok(items) => logins_from_keys(&prefix, items),
                Err(error) => {
                    log::warn!("cannot list the saved sign-ins: {error:#}");
                    Vec::new()
                }
            }
        })
    }
}

/// Linux: the `url` and `username` of the default collection's items whose `url` starts with `prefix`.
#[cfg(target_os = "linux")]
async fn secret_service_items(prefix: &str) -> anyhow::Result<Vec<(String, String)>> {
    let keyring = oo7::Keyring::new().await?;
    let mut found = Vec::new();
    for item in keyring.items().await? {
        let Ok(attributes) = item.attributes().await else { continue };
        if let (Some(url), Some(username)) = (attributes.get("url"), attributes.get("username"))
            && url.starts_with(prefix)
        {
            found.push((url.clone(), username.clone()));
        }
    }
    Ok(found)
}

/// The sign-in's password; `None` when it is gone or the store refused.
pub fn password(login: &SavedLogin, profile: &str, cx: &App) -> Task<Option<String>> {
    if !login.belongs_to(profile) {
        return Task::ready(None);
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        Task::ready(
            openarc_native::settings::keychain_data(&keychain_service(profile), &account(login))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        let username = login.username.clone();
        let read = crate::credentials::read(&login.key, cx);
        cx.background_executor().spawn(async move {
            match read.await {
                Ok(Some((account, secret))) if account == username => {
                    Some(String::from_utf8_lossy(&secret).into_owned())
                }
                Ok(_) => None,
                Err(error) => {
                    log::warn!("cannot read a saved sign-in: {error:#}");
                    None
                }
            }
        })
    }
}

/// Deletes the sign-in.
pub fn delete(login: &SavedLogin, profile: &str, cx: &App) -> Task<()> {
    if !login.belongs_to(profile) {
        return Task::ready(());
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        openarc_native::settings::set_keychain_data(&keychain_service(profile), &account(login), "", None);
        Task::ready(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let further = login.key != crate::ui::password_prompt::credential_key(profile, &login.origin);
        let (profile, login) = (profile.to_owned(), login.clone());
        let deleted = remove(&login, cx);
        cx.spawn(async move |_| {
            if let Err(error) = deleted.await {
                log::warn!("cannot delete a saved sign-in: {error:#}");
            } else if further {
                crate::ui::password_prompt::remove_further_account(&profile, &login.origin, &login.username);
            }
        })
    }
}

/// Publish a further username only after the credential store accepted its password.
#[cfg(not(target_os = "macos"))]
pub(crate) fn write(
    profile: &str,
    origin: &str,
    username: &str,
    password: &str,
    key: &str,
    cx: &App,
) -> Task<anyhow::Result<()>> {
    use crate::ui::password_prompt;
    let further = key != password_prompt::credential_key(profile, origin);
    if further && key != password_prompt::account_key(profile, origin, username) {
        return Task::ready(Err(anyhow::anyhow!("mismatched sign-in profile")));
    }
    let write = crate::credentials::write(key, username, password.as_bytes(), cx);
    let (profile, origin, username) = (profile.to_owned(), origin.to_owned(), username.to_owned());
    cx.spawn(async move |_| {
        write.await?;
        if further {
            password_prompt::add_further_account(&profile, &origin, &username);
        }
        Ok(())
    })
}

/// Windows and Linux: takes the sign-in's item out of the credential store. On Linux by its key and username both:
/// a site's key held another username's item a moment ago when its first sign-in was renamed.
#[cfg(not(target_os = "macos"))]
fn remove(login: &SavedLogin, cx: &App) -> Task<anyhow::Result<()>> {
    #[cfg(target_os = "linux")]
    {
        // Headless: the file keeps one item a key.
        if crate::credentials::file_store().is_some() {
            return crate::credentials::delete(&login.key, cx);
        }
        let (key, username) = (login.key.clone(), login.username.clone());
        cx.background_executor().spawn(async move {
            let keyring = oo7::Keyring::new().await?;
            keyring.unlock().await?;
            keyring.delete(&[("url", key.as_str()), ("username", username.as_str())]).await?;
            Ok(())
        })
    }
    #[cfg(windows)]
    cx.delete_credentials(&login.key)
}

/// Windows and Linux: keeps sign-ins another browser saved, as the password prompt keeps them: a site's first under
/// its key, another username beside it under its own, and a username the site already has replaced in place.
/// Answers how many were kept.
#[cfg(not(target_os = "macos"))]
pub fn import(profile: &str, logins: Vec<openarc_core::import::CoreImportedLogin>, cx: &App) -> Task<usize> {
    use crate::ui::password_prompt;
    let existing = list(profile, cx);
    let profile = profile.to_owned();
    // A username two profiles saved for one site is kept once, the later profile's.
    let mut unique: Vec<openarc_core::import::CoreImportedLogin> = Vec::new();
    for login in logins {
        match unique.iter().position(|kept| kept.origin == login.origin && kept.username == login.username) {
            Some(index) => unique[index] = login,
            None => unique.push(login),
        }
    }
    cx.spawn(async move |cx| {
        let mut known = existing.await;
        let mut writes = Vec::new();
        for login in unique {
            let key = if let Some(same) =
                known.iter().find(|kept| kept.origin == login.origin && kept.username == login.username)
            {
                same.key.clone()
            } else if !known.iter().any(|kept| kept.origin == login.origin) {
                password_prompt::credential_key(&profile, &login.origin)
            } else {
                password_prompt::account_key(&profile, &login.origin, &login.username)
            };
            if !known.iter().any(|kept| kept.key == key && kept.username == login.username) {
                known.push(SavedLogin {
                    origin: login.origin.clone(),
                    username: login.username.clone(),
                    key: key.clone(),
                });
            }
            writes.push(cx.update(|cx| write(&profile, &login.origin, &login.username, &login.password, &key, cx)));
        }
        let mut kept = 0;
        for write in writes {
            match write.await {
                Ok(()) => kept += 1,
                Err(error) => log::warn!("cannot keep an imported sign-in: {error:#}"),
            }
        }
        kept
    })
}

/// Saves an edited sign-in, as `BrowserPasswordStoring.update` does: an empty password, or a new username another of
/// the site's sign-ins (in `logins`) already has, saves nothing and answers `None`. A new username moves the password
/// to the new sign-in and removes the old one. Answers the sign-in as saved.
pub fn update(
    login: &SavedLogin,
    username: &str,
    password: &str,
    logins: &[SavedLogin],
    profile: &str,
    cx: &App,
) -> Task<Option<SavedLogin>> {
    if password.is_empty() || !login.belongs_to(profile) {
        return Task::ready(None);
    }
    let renamed = username != login.username;
    if renamed && logins.iter().any(|other| other.origin == login.origin && other.username == username) {
        return Task::ready(None);
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        let service = keychain_service(profile);
        let edited = SavedLogin { origin: login.origin.clone(), username: username.to_owned(), key: service.clone() };
        let label = format!("OpenArc: {}", edited.host());
        if !openarc_native::settings::set_keychain_data(&service, &account(&edited), &label, Some(password.as_bytes()))
        {
            return Task::ready(None);
        }
        if renamed {
            openarc_native::settings::set_keychain_data(&service, &account(login), "", None);
        }
        Task::ready(Some(edited))
    }
    #[cfg(not(target_os = "macos"))]
    {
        use crate::ui::password_prompt;
        // The site's first sign-in keeps the site's key with the username in the item; a further one moves to the
        // key of its new username, and the list of the site's further usernames follows.
        let site_key = password_prompt::credential_key(profile, &login.origin);
        let key = if login.key == site_key || !renamed {
            login.key.clone()
        } else {
            password_prompt::account_key(profile, &login.origin, username)
        };
        let edited = SavedLogin { origin: login.origin.clone(), username: username.to_owned(), key: key.clone() };
        let write = crate::credentials::write(&key, username, password.as_bytes(), cx);
        // Windows' credential of a key holds one username, which the write replaced; the Secret Service keeps an item
        // per key and username, so a renamed one leaves its old item behind.
        let one_item_a_key = cfg!(windows) || crate::credentials::file_store().is_some();
        let replaced = key == login.key && (one_item_a_key || !renamed);
        let old = (!replaced).then(|| login.clone());
        let profile = profile.to_owned();
        cx.spawn(async move |cx| {
            if let Err(error) = write.await {
                log::warn!("cannot save an edited sign-in: {error:#}");
                return None;
            }
            if let Some(old) = old {
                if old.key != edited.key {
                    password_prompt::replace_further_account(&profile, &old.origin, &old.username, &edited.username);
                }
                if let Err(error) = cx.update(|cx| remove(&old, cx)).await {
                    log::warn!("cannot remove a renamed sign-in's old item: {error:#}");
                }
            }
            Some(edited)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(origin: &str, username: &str, key: &str) -> SavedLogin {
        SavedLogin { origin: origin.to_owned(), username: username.to_owned(), key: key.to_owned() }
    }

    #[test]
    fn an_identical_site_and_username_cannot_retarget_a_stale_row() {
        let origin = "https://same.example";
        #[cfg(target_os = "macos")]
        let service = keychain_service("Profile 1");
        #[cfg(not(target_os = "macos"))]
        let service = crate::ui::password_prompt::credential_key("Profile 1", origin);
        let row = login(origin, "same", &service);
        assert!(row.belongs_to("Profile 1"));
        assert!(!row.belongs_to("Default"));
        assert!(!row.belongs_to("Profile 10"));
    }

    #[test]
    fn enumeration_never_combines_profiles_even_with_the_same_login_names() {
        use crate::ui::password_prompt::{account_key, credential_key, credential_prefix};
        let origin = "https://same.example";
        let owners = ["Default", "Profile 1", "Profile 10"];
        let mut records = Vec::new();
        for owner in owners {
            records.push((credential_key(owner, origin), "first".into()));
            records.push((account_key(owner, origin, "second"), "second".into()));
        }
        for owner in owners {
            assert_eq!(
                logins_from_keys(&credential_prefix(owner), records.clone()),
                [
                    login(origin, "first", &credential_key(owner, origin)),
                    login(origin, "second", &account_key(owner, origin, "second")),
                ]
            );
        }
    }

    #[test]
    fn keys_read_as_sites_and_usernames_sorted_by_host() {
        let prefix = "openarc-password.runtime-check:";
        let items = vec![
            (format!("{prefix}https://b.example"), "bee".to_owned()),
            (format!("{prefix}https://a.example:8443"), "first".to_owned()),
            (format!("{prefix}https://a.example:8443#second"), "second".to_owned()),
            // Another copy's, and the person's own, stay out.
            ("openarc-password:https://a.example".to_owned(), "theirs".to_owned()),
            ("openarc-password.runtime-other:https://a.example".to_owned(), "other".to_owned()),
        ];
        assert_eq!(
            logins_from_keys(prefix, items),
            vec![
                login("https://a.example:8443", "first", &format!("{prefix}https://a.example:8443")),
                login("https://a.example:8443", "second", &format!("{prefix}https://a.example:8443#second")),
                login("https://b.example", "bee", &format!("{prefix}https://b.example")),
            ]
        );
    }

    #[test]
    fn a_username_kept_twice_shows_once_under_the_sites_key() {
        let prefix = "openarc-password:";
        let items = vec![
            (format!("{prefix}https://a.example#same"), "same".to_owned()),
            (format!("{prefix}https://a.example"), "same".to_owned()),
        ];
        assert_eq!(
            logins_from_keys(prefix, items),
            vec![login("https://a.example", "same", &format!("{prefix}https://a.example"))]
        );
    }

    #[test]
    fn hosts_drop_scheme_port_and_brackets() {
        assert_eq!(host("http://openarc-parity.localhost:47731"), "openarc-parity.localhost");
        assert_eq!(host("https://[::1]:8080"), "::1");
        assert_eq!(host("example.com"), "example.com");
    }
}

//! View ▸ Add Add-on to WebKit Pages and Add-ons in WebKit Pages, as the Mac app's `addAddonToWebKitPages` and
//! `removeWebKitAddon` run them (docs/extensions-webkit.md): a Firefox add-on an AMO page shows installs for the
//! selected Space's profile after a prompt listing what it can do, and runs in that profile's WebKit pages; one
//! listed there goes after asking. The files and records are the Mac app's (the core's `webkit_pages`), so both
//! interfaces share them. Once a launch, as a profile's WebKit pages first run its extensions, its add-ons are checked
//! on AMO when their daily check is due and a newer version replaces the one installed, as the Mac app's
//! `checkForUpdates` does.

use gpui::{Context, Window};

use super::BrowserWindow;

// View ▸ Add Add-on to WebKit Pages.
gpui::actions!(openarc, [AddAddonToWebKitPages]);

/// View ▸ Add-ons in WebKit Pages ▸ an add-on: removes it after asking.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct RemoveWebKitAddon(pub String);

impl BrowserWindow {
    /// The AMO slug of the add-on the shown page shows, in a normal window.
    pub(super) fn webkit_addon_slug(&self) -> Option<String> {
        if self.windows.incognito || !crate::platform::supports_webkit_addons() {
            return None;
        }
        let item = openarc_core::extensions::store::store_item(self.session.shown_tab()?.url())?;
        (item.source == openarc_core::extensions::store::CoreWebExtensionSource::FirefoxAddons)
            .then_some(item.identifier)
    }

    /// The data folder of the selected Space's profile, whose WebKit pages the add-ons are for.
    pub(super) fn webkit_addon_profile(&self) -> Option<String> {
        let profile = self.session.space_profile(&self.session.selected_space().id);
        crate::engine::engines()?.webkit_profile(crate::profiles::path(profile.as_deref()).as_deref())
    }

    /// The profile's add-ons for the menu: ID and "name version".
    pub(super) fn webkit_addon_items(&self) -> Vec<(String, String)> {
        let Some(profile) = self.webkit_addon_profile() else { return Vec::new() };
        openarc_core::extensions::webkit_pages::addons(std::path::Path::new(&profile))
            .into_iter()
            .map(|addon| (addon.id, format!("{} {}", addon.name, addon.version).trim_end().to_owned()))
            .collect()
    }

    pub(super) fn add_addon_to_webkit_pages(
        &mut self,
        _: &AddAddonToWebKitPages,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        {
            let (Some(slug), Some(profile)) = (self.webkit_addon_slug(), self.webkit_addon_profile()) else { return };
            let background = cx.background_executor().clone();
            cx.spawn_in(window, async move |this, cx| {
                let task_profile = profile.clone();
                let staged = background.spawn(async move { download_addon(&task_profile, &slug) }).await;
                let staged = match staged {
                    Ok(staged) => staged,
                    Err(error) => {
                        this.update_in(cx, |_, window, cx| show_failure(&error, window, cx)).ok();
                        return;
                    }
                };
                // WebKit reads the add-on before the prompt, as the Mac app's install does.
                let (sender, checked) = async_channel::bounded(1);
                let directory = staged.staging.to_string_lossy().into_owned();
                openarc_webkit::check_extension(&directory, move |error| {
                    sender.try_send(error).ok();
                });
                if let Ok(Some(error)) = checked.recv().await {
                    openarc_core::extensions::webkit_pages::discard_addon(&staged);
                    let error = openarc_core::extensions::webkit_pages::AddonError::Unreadable(error).to_string();
                    this.update_in(cx, |_, window, cx| show_failure(&error, window, cx)).ok();
                    return;
                }
                let Ok(answer) = this.update_in(cx, |_, window, cx| ask_to_add(&staged, window, cx)) else {
                    openarc_core::extensions::webkit_pages::discard_addon(&staged);
                    return;
                };
                if !answer.await {
                    openarc_core::extensions::webkit_pages::discard_addon(&staged);
                    return;
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_secs() as i64);
                match openarc_core::extensions::webkit_pages::commit_addon(std::path::Path::new(&profile), &staged, now)
                {
                    Ok(()) => {
                        log::info!("{} runs in WebKit pages", staged.id);
                        crate::engine::webkit::sync_extensions(&profile, true);
                    }
                    Err(error) => {
                        openarc_core::extensions::webkit_pages::discard_addon(&staged);
                        let error = error.to_string();
                        this.update_in(cx, |_, window, cx| show_failure(&error, window, cx)).ok();
                    }
                }
            })
            .detach();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (window, cx);
    }

    pub(super) fn remove_webkit_addon(
        &mut self,
        action: &RemoveWebKitAddon,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.webkit_addon_profile() else { return };
        let Some(addon) = openarc_core::extensions::webkit_pages::addons(std::path::Path::new(&profile))
            .into_iter()
            .find(|addon| addon.id == action.0)
        else {
            return;
        };
        use crate::ui::settings::strings::{t, tf};
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &tf("browser.webkit_addon.remove.title", &[&addon.name]),
            None,
            &[
                gpui::PromptButton::ok(t("browser.webkit_addon.remove")),
                gpui::PromptButton::cancel(t("browser.action.cancel")),
            ],
            cx,
        );
        cx.spawn(async move |_, _| {
            if answer.await != Ok(0) {
                return;
            }
            if openarc_core::extensions::webkit_pages::remove_addon(std::path::Path::new(&profile), &addon.id) {
                #[cfg(target_os = "macos")]
                {
                    crate::engine::webkit::sync_extensions(&profile, true);
                    openarc_webkit::remove_extension_data(&profile, &addon.id);
                }
            }
        })
        .detach();
    }
}

/// A file from AMO's hosts, refused from anywhere else.
#[cfg(target_os = "macos")]
fn fetch_from_amo(url: &str) -> Result<Vec<u8>, String> {
    use openarc_core::extensions::store::{self, CoreWebExtensionSource};
    let failed = |status: u16| crate::ui::settings::tf("browser.webkit_addon.error.download", &[&status.to_string()]);
    if !store::is_trusted_download(url, CoreWebExtensionSource::FirefoxAddons) {
        return Err(crate::ui::settings::t("browser.webkit_addon.error.not_from_store"));
    }
    match openarc_native::request("GET", url, &[], None) {
        Some((200, data)) => Ok(data),
        Some((status, _)) => Err(failed(status)),
        None => Err(failed(0)),
    }
}

/// AMO's record of the add-on `slug`: its current version and file.
#[cfg(target_os = "macos")]
fn amo_record(slug: &str) -> Result<openarc_core::extensions::store::CoreAmoAddon, String> {
    use openarc_core::extensions::store;
    let record_url = store::amo_addon_url(slug)
        .ok_or_else(|| crate::ui::settings::t("browser.webkit_addon.error.not_addon_page"))?;
    store::amo_addon(&fetch_from_amo(&record_url)?).map_err(|error| error.to_string())
}

/// The add-on's `.xpi` from Mozilla's hosts, checked against AMO's checksum.
#[cfg(target_os = "macos")]
fn download_archive(addon: &openarc_core::extensions::store::CoreAmoAddon) -> Result<Vec<u8>, String> {
    let archive = fetch_from_amo(&addon.file_url)?;
    openarc_core::extensions::webkit_pages::check_addon_archive(&archive, &addon.file_hash)?;
    Ok(archive)
}

/// Looks the add-on up on AMO, downloads its `.xpi` from Mozilla's hosts, checks AMO's checksum and unpacks it into
/// the library's staging folder, as the Mac app's `prepareInstall` does.
#[cfg(target_os = "macos")]
fn download_addon(profile: &str, slug: &str) -> Result<openarc_core::extensions::webkit_pages::StagedAddon, String> {
    let addon = amo_record(slug)?;
    let archive = download_archive(&addon)?;
    openarc_core::extensions::webkit_pages::stage_addon(std::path::Path::new(profile), &archive, &addon.guid, slug)
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
thread_local! {
    /// Where profiles go for their add-ons' update check, once the updater runs.
    static UPDATES: std::cell::RefCell<Option<async_channel::Sender<String>>> = const { std::cell::RefCell::new(None) };
}

/// Runs the add-on updater for the app: each profile [`check_addon_updates`] names is checked in turn.
#[cfg(target_os = "macos")]
pub(crate) fn start_addon_updates(cx: &mut gpui::App) {
    if !crate::platform::supports_webkit_addons() {
        return;
    }
    let (sender, receiver) = async_channel::unbounded::<String>();
    UPDATES.with(|updates| *updates.borrow_mut() = Some(sender));
    cx.spawn(async move |cx| {
        while let Ok(profile) = receiver.recv().await {
            update_addons(&profile, cx).await;
        }
    })
    .detach();
}

/// Checks the profile's add-ons for updates, as a profile's WebKit pages first run them this launch.
#[cfg(target_os = "macos")]
pub(crate) fn check_addon_updates(profile: &str) {
    UPDATES.with(|updates| {
        if let Some(updates) = updates.borrow().as_ref() {
            updates.try_send(profile.to_owned()).ok();
        }
    });
}

/// The Mac app's `checkForUpdates` for one profile's add-ons: those due are looked up on AMO, a newer version is
/// downloaded, checked, read by WebKit and takes the old one's place (its grants kept), and every one looked up is
/// noted as checked. The profile's pages then load the new files.
#[cfg(target_os = "macos")]
async fn update_addons(profile: &str, cx: &mut gpui::AsyncApp) {
    use openarc_core::extensions::{store, webkit_pages};
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64());
    let path = std::path::PathBuf::from(profile);
    let due = webkit_pages::addons_due_for_update(&path, now, store::web_extension_update_interval());
    if due.is_empty() {
        return;
    }
    let background = cx.background_executor().clone();
    let mut replaced = Vec::new();
    for addon in &due {
        let (task_path, slug, id, installed) =
            (path.clone(), addon.slug.clone(), addon.id.clone(), addon.version.clone());
        let staged = background
            .spawn(async move {
                let record = amo_record(&slug)?;
                if !store::is_newer(&record.version, &installed) {
                    return Ok(None);
                }
                let archive = download_archive(&record)?;
                let staged = webkit_pages::stage_addon_update(&task_path, &archive, &record.guid, &slug, &id)
                    .map_err(|error| error.to_string())?;
                // A version under another ID is not this add-on's update.
                if staged.id != id {
                    webkit_pages::discard_addon(&staged);
                    return Ok(None);
                }
                Ok::<_, String>(Some(staged))
            })
            .await;
        let staged = match staged {
            Ok(Some(staged)) => staged,
            Ok(None) => continue,
            Err(error) => {
                log::warn!("update of {} failed: {error}", addon.id);
                continue;
            }
        };
        let (sender, checked) = async_channel::bounded(1);
        let directory = staged.staging.to_string_lossy().into_owned();
        cx.update(|_| {
            openarc_webkit::check_extension(&directory, move |error| {
                sender.try_send(error).ok();
            })
        });
        if let Ok(Some(error)) = checked.recv().await {
            log::warn!("update of {} failed: {error}", addon.id);
            webkit_pages::discard_addon(&staged);
            continue;
        }
        match webkit_pages::commit_addon_update(&path, &staged, now as i64) {
            Ok(old) => {
                log::info!("updated {} to {}", staged.name, staged.version);
                replaced.extend(old);
            }
            Err(error) => {
                log::warn!("update of {} failed: {error}", addon.id);
                webkit_pages::discard_addon(&staged);
            }
        }
    }
    let ids: Vec<String> = due.iter().map(|addon| addon.id.clone()).collect();
    if let Err(error) = webkit_pages::mark_addons_checked(&path, &ids, now as i64) {
        log::warn!("add-on update checks not noted: {error}");
    }
    if !replaced.is_empty() {
        // The pages take the new folders, and let go of the old ones before they go.
        cx.update(|_| crate::engine::webkit::sync_extensions(profile, true));
        for folder in replaced {
            std::fs::remove_dir_all(folder).ok();
        }
    }
}

/// The Mac app's prompt: what the add-on can do, what will not work here, Add or Cancel.
#[cfg(target_os = "macos")]
fn ask_to_add(
    staged: &openarc_core::extensions::webkit_pages::StagedAddon,
    window: &mut Window,
    cx: &mut gpui::App,
) -> impl std::future::Future<Output = bool> + use<> {
    use crate::ui::settings::strings::{t, tf};
    let mut lines = vec![t("browser.webkit_addon.partially_compatible")];
    lines.extend(staged.permission_lines.iter().map(|line| format!("• {line}")));
    if !staged.unsupported_features.is_empty() {
        lines.push(String::new());
        lines.push(t("browser.webkit_addon.unsupported"));
        lines.extend(staged.unsupported_features.iter().map(|line| format!("• {line}")));
    }
    // The add-on's own icon, as the Mac app's prompt shows it.
    let icon = addon_icon(&staged.staging);
    // Adding an extension is the person's to approve.
    let answer = crate::ui::dialogs::for_person(|| {
        window.prompt_with_icon(
            gpui::PromptLevel::Info,
            &tf("browser.webkit_addon.prompt.title", &[&staged.name]),
            Some(&lines.join("\n")),
            &[
                gpui::PromptButton::cancel(t("browser.action.cancel")),
                gpui::PromptButton::ok(t("browser.webkit_addon.add")),
            ],
            icon.as_deref(),
            cx,
        )
    });
    async move { answer.await == Ok(1) }
}

/// The add-on's icon for a 64 pt prompt icon, as `WKWebExtension.icon(for:)` picks it: from the manifest's `icons`,
/// else its action's `default_icon`, the smallest at least 64 pixels wide, else the largest.
#[cfg(target_os = "macos")]
fn addon_icon(folder: &std::path::Path) -> Option<Vec<u8>> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.join("manifest.json")).ok()?).ok()?;
    let sizes = ["icons"]
        .iter()
        .filter_map(|key| manifest.get(key))
        .chain(["action", "browser_action"].iter().filter_map(|key| manifest.get(key)?.get("default_icon")))
        .find_map(|icons| {
            let icons: Vec<(u32, String)> = icons
                .as_object()?
                .iter()
                .filter_map(|(size, path)| Some((size.parse().ok()?, path.as_str()?.to_owned())))
                .collect();
            (!icons.is_empty()).then_some(icons)
        })?;
    let (_, path) = sizes
        .iter()
        .filter(|(size, _)| *size >= 64)
        .min_by_key(|(size, _)| *size)
        .or_else(|| sizes.iter().max_by_key(|(size, _)| *size))?;
    // Only a file inside the add-on.
    if path.split('/').any(|part| part == "..") {
        return None;
    }
    std::fs::read(folder.join(path.trim_start_matches('/'))).ok()
}

#[cfg(target_os = "macos")]
fn show_failure(error: &str, window: &mut Window, cx: &mut gpui::App) {
    let answer = window.prompt(
        gpui::PromptLevel::Critical,
        &crate::ui::settings::strings::t("browser.webkit_addon.failed"),
        Some(error),
        &[crate::ui::settings::ts("browser.js_dialog.ok")],
        cx,
    );
    cx.spawn(async move |_| answer.await.ok()).detach();
}

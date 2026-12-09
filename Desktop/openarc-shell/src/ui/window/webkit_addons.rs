//! View ▸ Add Add-on to WebKit Pages and Add-ons in WebKit Pages, as the Mac app's `addAddonToWebKitPages` and
//! `removeWebKitAddon` run them (docs/extensions-webkit.md): a Firefox add-on an AMO page shows installs for the
//! selected Space's profile after a prompt listing what it can do, and runs in that profile's WebKit pages; one
//! listed there goes after asking. The files and records are the Mac app's (the core's `webkit_pages`), so both
//! interfaces share them.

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
        if self.windows.incognito {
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
                match openarc_core::extensions::webkit_pages::commit_addon(std::path::Path::new(&profile), &staged, now) {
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

    pub(super) fn remove_webkit_addon(&mut self, action: &RemoveWebKitAddon, window: &mut Window, cx: &mut Context<Self>) {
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
            &[t("browser.webkit_addon.remove").as_str(), t("browser.action.cancel").as_str()],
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

/// Looks the add-on up on AMO, downloads its `.xpi` from Mozilla's hosts, checks AMO's checksum and unpacks it into
/// the library's staging folder, as the Mac app's `prepareInstall` does.
#[cfg(target_os = "macos")]
fn download_addon(
    profile: &str,
    slug: &str,
) -> Result<openarc_core::extensions::webkit_pages::StagedAddon, String> {
    use openarc_core::extensions::store::{self, CoreWebExtensionSource};
    let failed = |status: u16| format!("The extension could not be downloaded (HTTP {status}).");
    let fetch = |url: &str| -> Result<Vec<u8>, String> {
        if !store::is_trusted_download(url, CoreWebExtensionSource::FirefoxAddons) {
            return Err("The download did not come from the store.".to_owned());
        }
        match openarc_native::request("GET", url, &[], None) {
            Some((200, data)) => Ok(data),
            Some((status, _)) => Err(failed(status)),
            None => Err(failed(0)),
        }
    };
    let record_url = store::amo_addon_url(slug).ok_or("Not an add-on page.")?;
    let addon = store::amo_addon(&fetch(&record_url)?).map_err(|error| error.to_string())?;
    let archive = fetch(&addon.file_url)?;
    openarc_core::extensions::webkit_pages::check_addon_archive(&archive, &addon.file_hash)?;
    openarc_core::extensions::webkit_pages::stage_addon(std::path::Path::new(profile), &archive, &addon.guid, slug)
        .map_err(|error| error.to_string())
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
    let answer = window.prompt(
        gpui::PromptLevel::Info,
        &tf("browser.webkit_addon.prompt.title", &[&staged.name]),
        Some(&lines.join("\n")),
        &[t("browser.webkit_addon.add").as_str(), t("browser.action.cancel").as_str()],
        cx,
    );
    async move { answer.await == Ok(0) }
}

#[cfg(target_os = "macos")]
fn show_failure(error: &str, window: &mut Window, cx: &mut gpui::App) {
    let answer = window.prompt(
        gpui::PromptLevel::Critical,
        &crate::ui::settings::strings::t("browser.webkit_addon.failed"),
        Some(error),
        &["OK"],
        cx,
    );
    cx.spawn(async move |_| answer.await.ok()).detach();
}

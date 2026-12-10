//! File ▸ Install Current Site as App, as the Mac app's `presentWebAppInstallationPrompt`: once a website's page has
//! loaded, the core's script reads its web app manifest; a page with one offers the item, which asks for the app's
//! name in a sheet, makes its icon from the manifest's (or the page's favicon), installs the app in
//! `~/Applications/OpenArc Apps` (`openarc_core::web_apps::install`) and opens it.

use std::collections::HashMap;

use gpui::{Context, Window, actions};
use openarc_core::web_apps::{self, CoreWebAppInstallMetadata, install};

use super::{BrowserWindow, page_tools::is_web};
#[cfg(target_os = "macos")]
use crate::ui::{favicons, settings::strings::t};
use crate::{engine::PageId, session::TabId};

actions!(openarc, [InstallCurrentSiteAsApp]);

/// What each tab's page offers for installing, once read.
#[derive(Default)]
pub(super) struct WebAppInstallState {
    metadata: HashMap<TabId, CoreWebAppInstallMetadata>,
}

impl BrowserWindow {
    /// A page finished loading: its manifest is read again, off the page's own script.
    pub(super) fn web_app_install_page_loaded(
        &mut self,
        tab: &TabId,
        page: PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.web_app_install.metadata.remove(tab);
        // Only the Mac installs apps; an incognito window offers none.
        if !cfg!(target_os = "macos") || self.windows.incognito {
            return;
        }
        let Some(url) = self.session.tab(tab).map(|tab| tab.url().to_owned()).filter(|url| is_web(url)) else {
            return;
        };
        let params = serde_json::json!({
            "expression": install::MANIFEST_SCRIPT,
            "awaitPromise": true,
            "returnByValue": true,
        })
        .to_string();
        let (sender, answer) = async_channel::bounded::<Option<String>>(1);
        self.engine.devtools(
            page,
            "Runtime.evaluate",
            &params,
            Box::new(move |value| {
                sender.try_send(value).ok();
            }),
        );
        let tab = tab.clone();
        cx.spawn_in(window, async move |this, cx| {
            let payload = answer
                .recv()
                .await
                .ok()
                .flatten()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|value| value.pointer("/result/value").and_then(|value| value.as_str()).map(str::to_owned));
            let metadata = web_apps::install_metadata(payload, url.clone(), None);
            if metadata.manifest_url.is_none() {
                return;
            }
            this.update(cx, |this, cx| {
                if this.session.tab(&tab).is_some_and(|tab| tab.url() == url) {
                    this.web_app_install.metadata.insert(tab, metadata);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// What the shown page offers for installing: a website with a manifest, read for the address it shows now.
    fn shown_web_app_metadata(&self) -> Option<&CoreWebAppInstallMetadata> {
        let tab = self.session.shown_tab().filter(|tab| !tab.loading)?;
        self.web_app_install.metadata.get(tab.id()).filter(|metadata| metadata.source_page_url == tab.url())
    }

    /// Whether File ▸ Install Current Site as App shows.
    pub(super) fn can_install_site(&self) -> bool {
        !self.windows.incognito && self.shown_web_app_metadata().is_some()
    }

    /// Asks for the app's name, then installs it.
    pub(super) fn install_current_site(
        &mut self,
        _: &InstallCurrentSiteAsApp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        self.prompt_and_install(window, cx);
        #[cfg(not(target_os = "macos"))]
        let _ = (window, cx);
    }

    #[cfg(target_os = "macos")]
    fn prompt_and_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_install_site() {
            return;
        }
        let Some(metadata) = self.shown_web_app_metadata().cloned() else { return };
        let Some(tab) = self.session.shown_tab() else { return };
        let title = tab.display_title();
        let name = preferred_name(&metadata, &title);
        let Some(view) = crate::platform::native_view(window) else { return };
        let (answers, answered) = async_channel::bounded::<Option<String>>(1);
        let prompt = openarc_native::web_app::InstallPrompt {
            title: &t("browser.web_app.install_prompt.title"),
            message: &t("browser.web_app.install_prompt.message"),
            install: &t("browser.web_app.install_prompt.install"),
            cancel: &t("browser.action.cancel"),
            name: &name,
            placeholder: &title,
        };
        // SAFETY: the window's own live view, on the main thread.
        unsafe {
            openarc_native::web_app::install_prompt(view, &prompt, move |name| {
                answers.try_send(name).ok();
            });
        }
        let space = self.session.selected_space().id.clone();
        let profile = self.session.space_profile(&space).unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned());
        let profile_name = crate::profiles::profiles()
            .iter()
            .find(|candidate| candidate.directory_name == profile)
            .map(crate::profiles::name)
            .unwrap_or_else(|| openarc_core::profiles::display_name(&profile, ""));
        let page_url = metadata.source_page_url.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(name)) = answered.recv().await else { return };
            let executor = cx.background_executor().clone();
            // The manifest's icon, else the page's favicon, drawn as an app icon.
            let mut icon = None;
            if let Some(url) = metadata.icon_url.clone() {
                icon = favicons::fetch(url, executor.clone())
                    .await
                    .and_then(|data| openarc_native::web_app::icon_png(&data));
            }
            if icon.is_none() {
                icon = favicons::icon_data(&page_url).and_then(|data| openarc_native::web_app::icon_png(&data));
            }
            let request = install::InstallRequest {
                name,
                metadata,
                profile_directory_name: profile,
                profile_name,
                icon_icns: icon.map(|png| install::icns_from_png(&png)),
            };
            let result = executor.spawn(async move { install_app(&request) }).await;
            this.update_in(cx, |_, window, _| match result {
                Ok(installed) => {
                    let activate = !crate::launch::args().into_iter().any(|arg| arg == "--no-activate");
                    openarc_native::web_app::installed(&installed.bundle_path, activate);
                }
                Err(error) => {
                    log::error!("the app was not installed: {error}");
                    if let Some(view) = crate::platform::native_view(window) {
                        // SAFETY: the window's own live view, on the main thread.
                        unsafe {
                            openarc_native::web_app::info_sheet(
                                view,
                                &t("browser.web_app.operation_failed.title"),
                                &error_message(&error),
                                "OK",
                            )
                        };
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

/// The name the prompt starts with, as the Mac app's `preferredName(fallbackTitle:)`: the manifest's name, its short
/// name, then one made from the page's title.
#[cfg(target_os = "macos")]
fn preferred_name(metadata: &CoreWebAppInstallMetadata, title: &str) -> String {
    metadata
        .name
        .clone()
        .or_else(|| metadata.short_name.clone())
        .or_else(|| web_apps::suggested_name(title.to_owned(), metadata.source_page_url.clone()))
        .unwrap_or_else(|| "OpenArc".to_owned())
}

/// The failure as the Mac app's alert words it.
#[cfg(target_os = "macos")]
fn error_message(error: &install::InstallError) -> String {
    use install::InstallError as Error;
    match error {
        Error::UnsupportedUrl => t("browser.web_app.error.unsupported_url"),
        Error::InvalidName => t("browser.web_app.error.invalid_name"),
        Error::InvalidHostBundle => t("browser.web_app.error.invalid_host_bundle"),
        Error::MissingHostExecutable => t("browser.web_app.error.missing_host_executable"),
        Error::MissingLauncherExecutable => t("browser.web_app.error.missing_launcher_executable"),
        Error::Signing(message) => {
            crate::ui::settings::strings::tf("browser.web_app.error.bundle_signing_failed", &[message])
        }
        Error::Files(_) => error.to_string(),
    }
}

/// Installs into `~/Applications/OpenArc Apps` from this app's bundle, signing ad hoc as the Mac app does.
#[cfg(target_os = "macos")]
fn install_app(request: &install::InstallRequest) -> Result<web_apps::WebAppConfiguration, install::InstallError> {
    let home =
        std::env::var_os("HOME").map(std::path::PathBuf::from).ok_or(install::InstallError::InvalidHostBundle)?;
    let applications = home.join("Applications").join(install::INSTALLED_APPS_DIRECTORY_NAME);
    // The running executable is <bundle>/Contents/MacOS/<name>.
    let host = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.ancestors().nth(3).map(std::path::Path::to_path_buf))
        .ok_or(install::InstallError::InvalidHostBundle)?;
    install::install(request, &host, &applications, |bundle, identifier| {
        let output = std::process::Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-", "--identifier", identifier, "--timestamp=none"])
            .arg(bundle)
            .output()
            .map_err(|error| error.to_string())?;
        if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()) }
    })
}

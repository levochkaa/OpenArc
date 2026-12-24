//! File ▸ Install Current Site as App, as the Mac app's `presentWebAppInstallationPrompt`: once a website's page has
//! loaded, the core's script reads its web app manifest; a page with one offers the item, which asks for the app's
//! name in a sheet, makes its icon from the manifest's (or the page's favicon), installs the app in
//! `~/Applications/OpenArc Apps` (`openarc_core::web_apps::install`) and opens it. On Windows and Linux the app is a
//! folder in the data folder's `Web Apps` (`install::install_folder`) with a launcher the system lists: a Start menu
//! shortcut in `OpenArc Apps` with the app's own AppUserModelID, or a desktop entry (`openarc_native::web_app_launcher`).

use std::collections::HashMap;

use gpui::{Context, Window, actions};
use openarc_core::web_apps::{self, CoreWebAppInstallMetadata, install};

use super::{BrowserWindow, page_tools::is_web};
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
        // An incognito window offers none.
        if self.windows.incognito {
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
        self.prompt_and_install_elsewhere(window, cx);
    }

    /// Windows and Linux: the name in the shell's own dialog, then the app's folder, icons and launcher, then the app.
    #[cfg(not(target_os = "macos"))]
    fn prompt_and_install_elsewhere(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_install_site() {
            return;
        }
        let Some(metadata) = self.shown_web_app_metadata().cloned() else { return };
        let Some(tab) = self.session.shown_tab() else { return };
        let title = tab.display_title();
        let name = preferred_name(&metadata, &title);
        let space = self.session.selected_space().id.clone();
        let profile = self.session.space_profile(&space).unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned());
        let profile_name = crate::profiles::profiles()
            .iter()
            .find(|candidate| candidate.directory_name == profile)
            .map(crate::profiles::name)
            .unwrap_or_else(|| openarc_core::profiles::display_name(&profile, ""));
        let page_url = metadata.source_page_url.clone();
        cx.spawn_in(window, async move |_, cx| {
            let chosen = crate::ui::dialogs::name_prompt_explained(
                cx,
                &t("browser.web_app.install_prompt.title"),
                &t("browser.web_app.install_prompt.message"),
                &name,
                &title,
                &t("browser.web_app.install_prompt.install"),
            )
            .await;
            let Some(name) = chosen.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()) else {
                return;
            };
            let executor = cx.background_executor().clone();
            // The manifest's icon, else the page's favicon.
            let mut icon = None;
            if let Some(url) = metadata.icon_url.clone() {
                icon = favicons::fetch(url, executor.clone()).await.and_then(|data| app_icons(&data));
            }
            if icon.is_none() {
                icon = favicons::icon_data(&page_url).and_then(|data| app_icons(&data));
            }
            let request = install::InstallRequest {
                name,
                metadata,
                profile_directory_name: profile,
                profile_name,
                icon_icns: None,
            };
            let result = executor.spawn(async move { install_folder(&request, icon) }).await;
            match result {
                Ok(installed) => {
                    if let Err(error) = open_installed(&installed) {
                        log::error!("the installed app did not open: {error}");
                    }
                }
                Err(error) => {
                    log::error!("the app was not installed: {error}");
                    let message = error_message(&error);
                    crate::ui::dialogs::alert(cx, &t("browser.web_app.operation_failed.title"), &message, &[]).await;
                }
            }
        })
        .detach();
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
                                crate::ui::settings::ts("browser.js_dialog.ok"),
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
fn preferred_name(metadata: &CoreWebAppInstallMetadata, title: &str) -> String {
    metadata
        .name
        .clone()
        .or_else(|| metadata.short_name.clone())
        .or_else(|| web_apps::suggested_name(title.to_owned(), metadata.source_page_url.clone()))
        .unwrap_or_else(|| "OpenArc".to_owned())
}

/// The failure as the Mac app's alert words it.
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

/// Windows and Linux: the app's icon from a picture, as a 256-pixel PNG for Linux's desktop entry and an ICO of its
/// sizes for Windows' shortcut.
#[cfg(not(target_os = "macos"))]
fn app_icons(encoded: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    use image::{ImageEncoder as _, codecs::ico::IcoFrame};
    let picture = image::load_from_memory(encoded).ok()?;
    let square = |side: u32| picture.resize_exact(side, side, image::imageops::FilterType::Lanczos3).into_rgba8();
    let mut png = Vec::new();
    let large = square(256);
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(large.as_raw(), 256, 256, image::ExtendedColorType::Rgba8)
        .ok()?;
    let frames: Vec<IcoFrame> = [16, 24, 32, 48, 64, 256]
        .into_iter()
        .filter_map(|side| {
            let pixels = square(side);
            IcoFrame::as_png(pixels.as_raw(), side, side, image::ExtendedColorType::Rgba8).ok()
        })
        .collect();
    let mut ico = Vec::new();
    image::codecs::ico::IcoEncoder::new(&mut ico).encode_images(&frames).ok()?;
    Some((png, ico))
}

/// Windows and Linux: the browser's own program, which a launcher starts: the AppImage itself when it runs from
/// one, the Microsoft Store's package's alias, else `openarc` beside the Chrome engine's folder (the shell runs in Chrome's process), else this program.
#[cfg(not(target_os = "macos"))]
pub(crate) fn browser_program() -> Option<std::path::PathBuf> {
    if let Some(image) = std::env::var_os("APPIMAGE").filter(|image| !image.is_empty()) {
        return Some(image.into());
    }
    if let Some(program) = openarc_native::store_package::program() {
        return Some(program);
    }
    let executable = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "openarc.exe" } else { "openarc" };
    let beside_engine = executable.parent()?.parent()?.join(name);
    if beside_engine.is_file() {
        return Some(beside_engine);
    }
    let beside = executable.parent()?.join(name);
    if beside.is_file() { Some(beside) } else { Some(executable) }
}

/// Windows and Linux: installs the app's folder in the data folder's `Web Apps` and makes its launcher.
#[cfg(not(target_os = "macos"))]
fn install_folder(
    request: &install::InstallRequest,
    icons: Option<(Vec<u8>, Vec<u8>)>,
) -> Result<web_apps::WebAppConfiguration, install::InstallError> {
    let program = browser_program().ok_or(install::InstallError::MissingHostExecutable)?;
    let apps = crate::launch::data_directory().join("Web Apps");
    let icons = icons.as_ref().map(|(png, ico)| (png.as_slice(), ico.as_slice()));
    let installed = install::install_folder(request, &program, &apps, icons)?;
    let folder = std::path::PathBuf::from(&installed.bundle_path);
    let contents = folder.join("Contents");
    let (png, ico) = (contents.join(install::APP_FOLDER_ICON_PNG), contents.join(install::APP_FOLDER_ICON_ICO));
    let launcher = openarc_native::web_app_launcher::Launcher {
        identifier: &installed.identifier,
        name: &installed.name,
        description: installed.app_description.as_deref(),
        program: &program,
        folder: &folder,
        icon_png: png.is_file().then_some(png.as_path()),
        icon_ico: ico.is_file().then_some(ico.as_path()),
    };
    openarc_native::web_app_launcher::create(&launcher).map_err(install::InstallError::Files)?;
    Ok(installed)
}

/// Windows and Linux: opens the installed app as its launcher does, apart from this browser's process.
#[cfg(not(target_os = "macos"))]
fn open_installed(installed: &web_apps::WebAppConfiguration) -> std::io::Result<()> {
    let mut command = crate::platform::own_command(&installed.host_bundle_path);
    command.arg(openarc_native::web_app_launcher::bundle_argument(std::path::Path::new(&installed.bundle_path)));
    // A check's copy opens its app behind the person's windows too.
    if crate::launch::args().iter().any(|argument| argument == "--no-activate") {
        command.arg("--no-activate");
    }
    command.spawn().map(|_| ())
}

/// Windows and Linux: the apps installed in the data folder's `Web Apps`, as their folders read.
#[cfg(not(target_os = "macos"))]
pub(crate) fn installed_apps() -> Vec<web_apps::WebAppConfiguration> {
    let apps = crate::launch::data_directory().join("Web Apps");
    let mut folders: Vec<std::path::PathBuf> = std::fs::read_dir(apps)
        .map(|entries| entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect())
        .unwrap_or_default();
    folders.sort();
    folders
        .into_iter()
        .filter(|folder| folder.extension().is_some_and(|extension| extension == install::APP_FOLDER_EXTENSION))
        .filter_map(|folder| {
            let argument = openarc_native::web_app_launcher::bundle_argument(&folder);
            web_apps::web_app_bundle_configuration(&[argument])
        })
        .collect()
}

/// Windows and Linux: removes an installed app's folder and launcher for good (the control file's `web-app-remove`;
/// the app's own Uninstall moves its folder to the Trash).
#[cfg(not(target_os = "macos"))]
pub(crate) fn remove_installed(identifier: &str) -> bool {
    let Some(app) = installed_apps().into_iter().find(|app| app.identifier == identifier) else { return false };
    openarc_native::web_app_launcher::remove(&app.identifier, &app.name);
    std::fs::remove_dir_all(&app.bundle_path).is_ok()
}

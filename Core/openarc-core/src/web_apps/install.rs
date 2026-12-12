//! Installing a site as an app (the Mac app's `BrowserWebAppBundleInstaller`): a small bundle in
//! `~/Applications/OpenArc Apps` whose launcher starts the browser for the app, its `Info.plist` recording what the
//! install took from the page, and its icon. The platform reads the page (`MANIFEST_SCRIPT`), draws the icon's
//! picture and signs the bundle; the core names, lays out and writes it.

use std::path::{Path, PathBuf};

use super::{CoreWebAppDisplayMode, CoreWebAppInstallMetadata, WebAppConfiguration, scope_url, stable_identifier};
use crate::import::foundation::characters;

/// The folder in the user's Applications that holds installed apps.
pub const INSTALLED_APPS_DIRECTORY_NAME: &str = "OpenArc Apps";
/// The launcher in the browser's `Contents/Resources` that each app's bundle carries as its executable.
pub const LAUNCHER_EXECUTABLE_NAME: &str = "OpenArc Web App Launcher";

/// What a page's script answers for the install: the document's address, its link icons, its manifest's address
/// and the manifest. The same script runs in the Mac app's tabs and the GPUI shell's pages.
pub const MANIFEST_SCRIPT: &str = include_str!("manifest.js");

/// The page script that reads a page's web app manifest, for the Mac app's tabs.
#[uniffi::export(name = "core_web_app_manifest_script")]
pub fn manifest_script() -> String {
    MANIFEST_SCRIPT.to_owned()
}

/// What installing takes: the name the person chose, the page's metadata, the profile it opens in and the icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallRequest {
    pub name: String,
    pub metadata: CoreWebAppInstallMetadata,
    pub profile_directory_name: String,
    pub profile_name: String,
    /// The bundle's icon as an `.icns` file, none for the launcher's own.
    pub icon_icns: Option<Vec<u8>>,
}

/// Why an install failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallError {
    /// The page's address can't make an app.
    UnsupportedUrl,
    /// The name is empty once cleaned.
    InvalidName,
    /// The browser's bundle has no readable `Info.plist` or executable name.
    InvalidHostBundle,
    MissingHostExecutable,
    MissingLauncherExecutable,
    /// A file could not be written or moved.
    Files(String),
    /// The platform could not sign the bundle.
    Signing(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedUrl => write!(formatter, "This page can't be installed as an app."),
            Self::InvalidName => write!(formatter, "Enter a name for the app."),
            Self::InvalidHostBundle => write!(formatter, "OpenArc's app bundle could not be read."),
            Self::MissingHostExecutable => write!(formatter, "OpenArc's executable is missing."),
            Self::MissingLauncherExecutable => write!(formatter, "OpenArc's web app launcher is missing."),
            Self::Files(message) => write!(formatter, "The app could not be written: {message}"),
            Self::Signing(message) => write!(formatter, "The app could not be signed: {message}"),
        }
    }
}

impl std::error::Error for InstallError {}

/// The app's name as its bundle takes it: `/` and `:` become `-`, runs of white space one space, at most 64
/// characters, without leading or trailing dots and spaces.
pub fn sanitized_app_name(raw: &str) -> String {
    let joined: String = raw.chars().map(|c| if c == '/' || c == ':' { '-' } else { c }).collect();
    let collapsed = joined.split(char::is_whitespace).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    let prefix: String = characters(&collapsed).into_iter().take(64).collect();
    prefix.trim_matches(['.', ' ']).to_owned()
}

/// The bundle executable's name: letters, digits and `-_. ` kept, anything else `-`.
pub fn sanitized_executable_name(app_name: &str) -> String {
    let name: String =
        app_name.chars().map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '-' }).collect();
    let name = name.trim();
    if name.is_empty() { "OpenArc Web App".to_owned() } else { name.to_owned() }
}

/// The installed app's bundle identifier.
pub fn bundle_identifier(identifier: &str) -> String {
    format!("com.levochkaa.OpenArc.webapp.{identifier}")
}

/// An `.icns` file holding one 512-point PNG picture (`ic09`), as the Mac app writes an app's icon.
pub fn icns_from_png(png: &[u8]) -> Vec<u8> {
    fn header(kind: &[u8; 4], payload: usize) -> Vec<u8> {
        let mut data = kind.to_vec();
        data.extend_from_slice(&((payload + 8) as u32).to_be_bytes());
        data
    }
    let mut image = header(b"ic09", png.len());
    image.extend_from_slice(png);
    let entry = header(b"ic09", png.len());
    let mut contents = header(b"TOC ", entry.len());
    contents.extend_from_slice(&entry);
    let mut data = b"icns".to_vec();
    data.extend_from_slice(&((8 + contents.len() + image.len()) as u32).to_be_bytes());
    data.extend(contents);
    data.extend(image);
    data
}

fn display_mode_name(mode: CoreWebAppDisplayMode) -> &'static str {
    match mode {
        CoreWebAppDisplayMode::Browser => "browser",
        CoreWebAppDisplayMode::Fullscreen => "fullscreen",
        CoreWebAppDisplayMode::MinimalUi => "minimal-ui",
        CoreWebAppDisplayMode::Standalone => "standalone",
        CoreWebAppDisplayMode::WindowControlsOverlay => "window-controls-overlay",
    }
}

/// The browser's `Info.plist` values an app's bundle takes over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HostInfo {
    executable: String,
    development_region: Option<String>,
    short_version: Option<String>,
    version: Option<String>,
    minimum_system_version: Option<String>,
}

fn host_info(host_bundle: &Path) -> Result<HostInfo, InstallError> {
    let data = std::fs::read(host_bundle.join("Contents/Info.plist")).map_err(|_| InstallError::InvalidHostBundle)?;
    let value = plist::Value::from_reader(std::io::Cursor::new(data)).map_err(|_| InstallError::InvalidHostBundle)?;
    let dictionary = value.as_dictionary().ok_or(InstallError::InvalidHostBundle)?;
    let text = |key: &str| dictionary.get(key).and_then(plist::Value::as_string).map(str::to_owned);
    let executable =
        text("CFBundleExecutable").filter(|name| !name.is_empty()).ok_or(InstallError::InvalidHostBundle)?;
    Ok(HostInfo {
        executable,
        development_region: text("CFBundleDevelopmentRegion"),
        short_version: text("CFBundleShortVersionString"),
        version: text("CFBundleVersion"),
        minimum_system_version: text("LSMinimumSystemVersion"),
    })
}

/// The app's `Info.plist`, as the Mac app's `makeInfoDictionary` fills it.
#[allow(clippy::too_many_arguments)]
fn info_dictionary(
    app_name: &str,
    executable_name: &str,
    identifier: &str,
    request: &InstallRequest,
    host: &HostInfo,
    host_bundle: &Path,
) -> plist::Dictionary {
    let mut info = plist::Dictionary::new();
    let mut put = |key: &str, value: plist::Value| {
        info.insert(key.to_owned(), value);
    };
    let text = |value: &str| plist::Value::String(value.to_owned());
    put("CFBundleDevelopmentRegion", text(host.development_region.as_deref().unwrap_or("en")));
    put("CFBundleDisplayName", text(app_name));
    put("CFBundleExecutable", text(executable_name));
    put("CFBundleIdentifier", text(&bundle_identifier(identifier)));
    put("CFBundleInfoDictionaryVersion", text("6.0"));
    put("CFBundleName", text(app_name));
    put("CFBundlePackageType", text("APPL"));
    put("CFBundleShortVersionString", text(host.short_version.as_deref().unwrap_or("0")));
    put("CFBundleVersion", text(host.version.as_deref().unwrap_or("0")));
    let mut environment = plist::Dictionary::new();
    environment.insert("MallocNanoZone".to_owned(), text("0"));
    put("LSEnvironment", plist::Value::Dictionary(environment));
    put("LSMinimumSystemVersion", text(host.minimum_system_version.as_deref().unwrap_or("26.0")));
    put("NSHighResolutionCapable", plist::Value::Boolean(true));
    put("NSPrincipalClass", text("NSApplication"));
    if request.icon_icns.is_some() {
        put("CFBundleIconFile", text("app.icns"));
    }
    info.extend(openarc_keys(app_name, identifier, request, host_bundle));
    info
}

/// The bundle already installed for one of `identifiers`, so installing again replaces it.
fn existing_bundle(applications: &Path, identifiers: &[String]) -> Option<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(applications)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')))
        .collect();
    entries.sort();
    entries.into_iter().find(|path| {
        let Ok(data) = std::fs::read(path.join("Contents/Info.plist")) else { return false };
        let Ok(value) = plist::Value::from_reader(std::io::Cursor::new(data)) else { return false };
        value
            .as_dictionary()
            .and_then(|info| info.get("OpenArcWebAppIdentifier"))
            .and_then(plist::Value::as_string)
            .is_some_and(|identifier| identifiers.iter().any(|known| known == identifier))
    })
}

/// `<name>.app`, or `<name> 2.app` and on while the name is taken.
fn available_bundle(applications: &Path, name: &str) -> PathBuf {
    let preferred = applications.join(format!("{name}.app"));
    if !preferred.exists() {
        return preferred;
    }
    (2..).map(|index| applications.join(format!("{name} {index}.app"))).find(|path| !path.exists()).unwrap_or(preferred)
}

fn files(error: std::io::Error) -> InstallError {
    InstallError::Files(error.to_string())
}

/// Installs the app into `applications` (`~/Applications/OpenArc Apps`), its bundle staged beside the others and
/// moved into place once `sign` (bundle, bundle identifier) has signed it. Installing a site again replaces its app.
/// Returns the installed app as its `Info.plist` reads.
pub fn install(
    request: &InstallRequest,
    host_bundle: &Path,
    applications: &Path,
    sign: impl FnOnce(&Path, &str) -> Result<(), String>,
) -> Result<WebAppConfiguration, InstallError> {
    let metadata = &request.metadata;
    if scope_url(metadata.start_url.clone()).is_none() {
        return Err(InstallError::UnsupportedUrl);
    }
    let identifier = stable_identifier(
        metadata.source_page_url.clone(),
        request.profile_directory_name.clone(),
        Some(metadata.application_id_url.clone()),
    )
    .ok_or(InstallError::UnsupportedUrl)?;
    let legacy = stable_identifier(metadata.source_page_url.clone(), request.profile_directory_name.clone(), None);
    let app_name = sanitized_app_name(&request.name);
    if app_name.is_empty() {
        return Err(InstallError::InvalidName);
    }
    let host = host_info(host_bundle)?;
    if !is_executable(&host_bundle.join("Contents/MacOS").join(&host.executable)) {
        return Err(InstallError::MissingHostExecutable);
    }
    let launcher = host_bundle.join("Contents/Resources").join(LAUNCHER_EXECUTABLE_NAME);
    if !is_executable(&launcher) {
        return Err(InstallError::MissingLauncherExecutable);
    }
    std::fs::create_dir_all(applications).map_err(files)?;
    let identifiers: Vec<String> = [Some(identifier.clone()), legacy].into_iter().flatten().collect();
    let destination =
        existing_bundle(applications, &identifiers).unwrap_or_else(|| available_bundle(applications, &app_name));
    let staging = applications.join(format!(".installing-{}.app", unique_suffix()));
    let staged = (|| {
        let contents = staging.join("Contents");
        let macos = contents.join("MacOS");
        std::fs::create_dir_all(&macos).map_err(files)?;
        let executable_name = sanitized_executable_name(&app_name);
        std::fs::copy(&launcher, macos.join(&executable_name)).map_err(files)?;
        if let Some(icon) = &request.icon_icns {
            let resources = contents.join("Resources");
            std::fs::create_dir_all(&resources).map_err(files)?;
            std::fs::write(resources.join("app.icns"), icon).map_err(files)?;
        }
        let info = info_dictionary(&app_name, &executable_name, &identifier, request, &host, host_bundle);
        plist::Value::Dictionary(info)
            .to_file_binary(contents.join("Info.plist"))
            .map_err(|error| InstallError::Files(error.to_string()))?;
        sign(&staging, &bundle_identifier(&identifier)).map_err(InstallError::Signing)?;
        if destination.exists() {
            std::fs::remove_dir_all(&destination).map_err(files)?;
        }
        std::fs::rename(&staging, &destination).map_err(files)
    })();
    if let Err(error) = staged {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(WebAppConfiguration {
        identifier,
        name: app_name,
        start_url: metadata.start_url.clone(),
        scope_url: metadata.scope_url.clone(),
        profile_directory_name: request.profile_directory_name.clone(),
        profile_name: request.profile_name.clone(),
        host_bundle_path: host_bundle.to_string_lossy().into_owned(),
        bundle_path: destination.to_string_lossy().into_owned(),
        manifest_url: metadata.manifest_url.clone(),
        application_id_url: Some(metadata.application_id_url.clone()),
        app_description: metadata.app_description.clone(),
        display_mode: metadata.display_mode,
        theme_color: metadata.theme_color.clone(),
        background_color: metadata.background_color.clone(),
        icon_url: metadata.icon_url.clone(),
    })
}

/// Windows and Linux: the extension of an installed app's folder, which carries what a Mac app's bundle does (its
/// `Contents/Info.plist` and icons) for the launcher the platform makes (a Start menu shortcut, a desktop entry).
pub const APP_FOLDER_EXTENSION: &str = "webapp";
/// The icon in an app's `Contents` folder: a PNG (Linux's desktop entry names it) and its `.ico` (Windows').
pub const APP_FOLDER_ICON_PNG: &str = "icon.png";
pub const APP_FOLDER_ICON_ICO: &str = "icon.ico";

/// Windows and Linux: installs the app as a folder in `apps` (`<name>.webapp`) holding its `Contents/Info.plist`
/// with the keys a Mac app's bundle records (`program` the browser's own program, which the launcher starts with
/// `--web-app-bundle=<folder>`) and its icons, PNG and ICO. Installing a site again replaces its folder. Returns the
/// installed app as its `Info.plist` reads.
pub fn install_folder(
    request: &InstallRequest,
    program: &Path,
    apps: &Path,
    icons: Option<(&[u8], &[u8])>,
) -> Result<WebAppConfiguration, InstallError> {
    let metadata = &request.metadata;
    if scope_url(metadata.start_url.clone()).is_none() {
        return Err(InstallError::UnsupportedUrl);
    }
    let identifier = stable_identifier(
        metadata.source_page_url.clone(),
        request.profile_directory_name.clone(),
        Some(metadata.application_id_url.clone()),
    )
    .ok_or(InstallError::UnsupportedUrl)?;
    let legacy = stable_identifier(metadata.source_page_url.clone(), request.profile_directory_name.clone(), None);
    let app_name = sanitized_app_name(&request.name);
    if app_name.is_empty() {
        return Err(InstallError::InvalidName);
    }
    if !program.is_file() {
        return Err(InstallError::MissingHostExecutable);
    }
    std::fs::create_dir_all(apps).map_err(files)?;
    let identifiers: Vec<String> = [Some(identifier.clone()), legacy].into_iter().flatten().collect();
    let destination = existing_bundle(apps, &identifiers).unwrap_or_else(|| {
        let preferred = apps.join(format!("{app_name}.{APP_FOLDER_EXTENSION}"));
        (2..)
            .map(|index| apps.join(format!("{app_name} {index}.{APP_FOLDER_EXTENSION}")))
            .find(|path| !path.exists())
            .filter(|_| preferred.exists())
            .unwrap_or(preferred)
    });
    let staging = apps.join(format!(".installing-{}.{APP_FOLDER_EXTENSION}", unique_suffix()));
    let staged = (|| {
        let contents = staging.join("Contents");
        std::fs::create_dir_all(&contents).map_err(files)?;
        if let Some((png, ico)) = icons {
            std::fs::write(contents.join(APP_FOLDER_ICON_PNG), png).map_err(files)?;
            std::fs::write(contents.join(APP_FOLDER_ICON_ICO), ico).map_err(files)?;
        }
        let mut info = plist::Dictionary::new();
        let text = |value: &str| plist::Value::String(value.to_owned());
        info.insert("CFBundleName".to_owned(), text(&app_name));
        info.insert("CFBundleIdentifier".to_owned(), text(&bundle_identifier(&identifier)));
        info.extend(openarc_keys(&app_name, &identifier, request, program));
        plist::Value::Dictionary(info)
            .to_file_xml(contents.join("Info.plist"))
            .map_err(|error| InstallError::Files(error.to_string()))?;
        if destination.exists() {
            std::fs::remove_dir_all(&destination).map_err(files)?;
        }
        std::fs::rename(&staging, &destination).map_err(files)
    })();
    if let Err(error) = staged {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(WebAppConfiguration {
        identifier,
        name: app_name,
        start_url: metadata.start_url.clone(),
        scope_url: metadata.scope_url.clone(),
        profile_directory_name: request.profile_directory_name.clone(),
        profile_name: request.profile_name.clone(),
        host_bundle_path: program.to_string_lossy().into_owned(),
        bundle_path: destination.to_string_lossy().into_owned(),
        manifest_url: metadata.manifest_url.clone(),
        application_id_url: Some(metadata.application_id_url.clone()),
        app_description: metadata.app_description.clone(),
        display_mode: metadata.display_mode,
        theme_color: metadata.theme_color.clone(),
        background_color: metadata.background_color.clone(),
        icon_url: metadata.icon_url.clone(),
    })
}

/// The `OpenArc…` keys of an app's `Info.plist`, which the browser reads back (`web_app_configuration`).
fn openarc_keys(app_name: &str, identifier: &str, request: &InstallRequest, host: &Path) -> plist::Dictionary {
    let mut info = plist::Dictionary::new();
    let mut put = |key: &str, value: &str| {
        info.insert(key.to_owned(), plist::Value::String(value.to_owned()));
    };
    put("OpenArcHostBundlePath", &host.to_string_lossy());
    put("OpenArcWebAppIdentifier", identifier);
    put("OpenArcWebAppName", app_name);
    put("OpenArcWebAppProfileDirectoryName", &request.profile_directory_name);
    put("OpenArcWebAppProfileName", &request.profile_name);
    put("OpenArcWebAppScopeURL", &request.metadata.scope_url);
    put("OpenArcWebAppStartURL", &request.metadata.start_url);
    let metadata = &request.metadata;
    let optional = [
        ("OpenArcWebAppManifestURL", metadata.manifest_url.clone()),
        ("OpenArcWebAppApplicationIDURL", Some(metadata.application_id_url.clone())),
        ("OpenArcWebAppDescription", metadata.app_description.clone()),
        ("OpenArcWebAppDisplayMode", metadata.display_mode.map(|mode| display_mode_name(mode).to_owned())),
        ("OpenArcWebAppThemeColor", metadata.theme_color.clone()),
        ("OpenArcWebAppBackgroundColor", metadata.background_color.clone()),
        ("OpenArcWebAppIconURL", metadata.icon_url.clone()),
    ];
    for (key, value) in optional {
        if let Some(value) = value {
            put(key, &value);
        }
    }
    info
}

fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    format!("{}-{nanos:x}", std::process::id())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(page: &str) -> CoreWebAppInstallMetadata {
        super::super::install_metadata(None, page.to_owned(), None)
    }

    fn fake_host(root: &Path) -> PathBuf {
        let host = root.join("OpenArc.app");
        std::fs::create_dir_all(host.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(host.join("Contents/Resources")).unwrap();
        for path in
            [host.join("Contents/MacOS/OpenArc"), host.join("Contents/Resources").join(LAUNCHER_EXECUTABLE_NAME)]
        {
            std::fs::write(&path, "#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let mut info = plist::Dictionary::new();
        for (key, value) in [
            ("CFBundleDevelopmentRegion", "en"),
            ("CFBundleExecutable", "OpenArc"),
            ("CFBundleIdentifier", "com.levochkaa.OpenArc"),
            ("CFBundleShortVersionString", "1.0"),
            ("CFBundleVersion", "1"),
            ("LSMinimumSystemVersion", "26.0"),
        ] {
            info.insert(key.to_owned(), plist::Value::String(value.to_owned()));
        }
        plist::Value::Dictionary(info).to_file_binary(host.join("Contents/Info.plist")).unwrap();
        host
    }

    fn temporary() -> PathBuf {
        let root = std::env::temp_dir().join(format!("openarc-web-app-install-{}", unique_suffix()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn names_are_cleaned_as_the_mac_app_cleans_them() {
        assert_eq!(sanitized_app_name("  Sound:Cloud /  Discover\n"), "Sound-Cloud - Discover");
        assert_eq!(sanitized_app_name(". Name ."), "Name");
        assert_eq!(characters(&sanitized_app_name(&"x".repeat(80))).len(), 64);
        assert_eq!(sanitized_executable_name("Café & Co"), "Café - Co");
        assert_eq!(sanitized_executable_name("***"), "---");
        assert_eq!(sanitized_executable_name("   "), "OpenArc Web App");
        assert_eq!(bundle_identifier("app-1"), "com.levochkaa.OpenArc.webapp.app-1");
    }

    #[test]
    fn icns_holds_one_png_with_its_table() {
        let icns = icns_from_png(b"png!");
        assert_eq!(&icns[..4], b"icns");
        assert_eq!(u32::from_be_bytes(icns[4..8].try_into().unwrap()) as usize, icns.len());
        assert_eq!(&icns[8..12], b"TOC ");
        assert_eq!(&icns[16..20], b"ic09");
        assert_eq!(&icns[24..28], b"ic09");
        assert_eq!(&icns[icns.len() - 4..], b"png!");
    }

    #[test]
    fn installs_a_folder_the_app_reads_back_on_windows_and_linux() {
        let root = temporary();
        let program = root.join("openarc");
        std::fs::write(&program, "program").unwrap();
        let apps = root.join("Web Apps");
        let request = InstallRequest {
            name: "Sound/Cloud".to_owned(),
            metadata: metadata("https://soundcloud.com/discover"),
            profile_directory_name: "Default".to_owned(),
            profile_name: "Personal".to_owned(),
            icon_icns: None,
        };
        let installed = install_folder(&request, &program, &apps, Some((b"png", b"ico"))).unwrap();
        let folder = apps.join("Sound-Cloud.webapp");
        assert_eq!(installed.bundle_path, folder.to_string_lossy());
        assert_eq!(std::fs::read(folder.join("Contents").join(APP_FOLDER_ICON_PNG)).unwrap(), b"png");
        assert_eq!(std::fs::read(folder.join("Contents").join(APP_FOLDER_ICON_ICO)).unwrap(), b"ico");
        let argument = format!("{}{}", super::super::BUNDLE_ARGUMENT_PREFIX, folder.display());
        let read = super::super::web_app_bundle_configuration(&[argument]).unwrap();
        assert_eq!(read, installed);
        assert_eq!(read.host_bundle_path, program.to_string_lossy());
        // Installing the site again replaces its folder, under its first name.
        let again = InstallRequest { name: "Other".to_owned(), ..request.clone() };
        let replaced = install_folder(&again, &program, &apps, None).unwrap();
        assert_eq!(replaced.bundle_path, folder.to_string_lossy());
        assert!(!folder.join("Contents").join(APP_FOLDER_ICON_PNG).exists());
        assert!(matches!(
            install_folder(&request, &root.join("missing"), &apps, None),
            Err(InstallError::MissingHostExecutable)
        ));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn installs_a_bundle_the_app_reads_back() {
        let root = temporary();
        let host = fake_host(&root);
        let applications = root.join("Applications");
        let request = InstallRequest {
            name: "SoundCloud".to_owned(),
            metadata: metadata("https://soundcloud.com/discover"),
            profile_directory_name: "Default".to_owned(),
            profile_name: "Personal".to_owned(),
            icon_icns: Some(b"test-icns".to_vec()),
        };
        let mut signed = None;
        let installed = install(&request, &host, &applications, |bundle, identifier| {
            signed = Some((bundle.to_path_buf(), identifier.to_owned()));
            Ok(())
        })
        .unwrap();
        let bundle = applications.join("SoundCloud.app");
        assert_eq!(installed.bundle_path, bundle.to_string_lossy());
        assert_eq!(std::fs::read(bundle.join("Contents/MacOS/SoundCloud")).unwrap(), b"#!/bin/sh\n");
        assert_eq!(std::fs::read(bundle.join("Contents/Resources/app.icns")).unwrap(), b"test-icns");
        assert!(!bundle.join("Contents/Frameworks").exists());
        let (staged, identifier) = signed.unwrap();
        assert!(staged.file_name().unwrap().to_string_lossy().starts_with(".installing-"));
        assert_eq!(identifier, bundle_identifier(&installed.identifier));
        let info = std::fs::read(bundle.join("Contents/Info.plist")).unwrap();
        let read = super::super::web_app_configuration(&info, &installed.bundle_path).unwrap();
        assert_eq!(read, installed);
        let value = plist::Value::from_reader(std::io::Cursor::new(info)).unwrap();
        let dictionary = value.as_dictionary().unwrap();
        assert_eq!(dictionary.get("CFBundleIconFile").and_then(plist::Value::as_string), Some("app.icns"));
        assert_eq!(dictionary.get("CFBundleDisplayName").and_then(plist::Value::as_string), Some("SoundCloud"));

        // Installing the site again replaces its app, under its first name.
        let again = InstallRequest { name: "Other".to_owned(), icon_icns: None, ..request.clone() };
        let replaced = install(&again, &host, &applications, |_, _| Ok(())).unwrap();
        assert_eq!(replaced.bundle_path, installed.bundle_path);
        assert!(!bundle.join("Contents/Resources/app.icns").exists());

        // Another site with a taken name gets the next free one; a failed signature leaves nothing.
        let other = InstallRequest { metadata: metadata("https://example.com/"), name: "SoundCloud".into(), ..request };
        let second = install(&other, &host, &applications, |_, _| Ok(())).unwrap();
        assert!(second.bundle_path.ends_with("SoundCloud 2.app"));
        let failed = install(&other, &host, &applications.join("x"), |_, _| Err("no".to_owned()));
        assert_eq!(failed, Err(InstallError::Signing("no".to_owned())));
        assert_eq!(std::fs::read_dir(applications.join("x")).unwrap().count(), 0);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn refuses_what_the_mac_app_refuses() {
        let root = temporary();
        let host = fake_host(&root);
        let applications = root.join("Applications");
        let mut request = InstallRequest {
            name: " .. ".to_owned(),
            metadata: metadata("https://example.com/"),
            profile_directory_name: "Default".to_owned(),
            profile_name: "Personal".to_owned(),
            icon_icns: None,
        };
        assert_eq!(install(&request, &host, &applications, |_, _| Ok(())), Err(InstallError::InvalidName));
        request.name = "Example".to_owned();
        request.metadata = metadata("file:///tmp/page.html");
        assert_eq!(install(&request, &host, &applications, |_, _| Ok(())), Err(InstallError::UnsupportedUrl));
        request.metadata = metadata("https://example.com/");
        std::fs::remove_file(host.join("Contents/Resources").join(LAUNCHER_EXECUTABLE_NAME)).unwrap();
        assert_eq!(
            install(&request, &host, &applications, |_, _| Ok(())),
            Err(InstallError::MissingLauncherExecutable)
        );
        std::fs::remove_dir_all(root).ok();
    }
}

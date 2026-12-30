//! The browsers OpenArc imports from: where each keeps its data, what it can hand over, and its profiles.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::foundation::{self as f};
use super::*;

/// The systems whose browsers keep their data in different places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportPlatform {
    Mac,
    Windows,
    Linux,
}

impl ImportPlatform {
    /// The system this build runs on; every other one reads as the Mac's layout.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "linux") {
        Self::Linux
    } else {
        Self::Mac
    };

    /// The system whose layout the importers read: this one, or in tests the one a fixture was recorded on.
    pub fn current() -> Self {
        #[cfg(test)]
        if let Some(platform) = TEST_PLATFORM.with(std::cell::Cell::get) {
            return platform;
        }
        Self::CURRENT
    }

    /// Runs `body` with the importers reading `platform`'s layout on this thread, as the Swift readers did on the
    /// Mac for the fixtures.
    #[cfg(test)]
    pub fn reading_as<T>(platform: Self, body: impl FnOnce() -> T) -> T {
        let previous = TEST_PLATFORM.with(|current| current.replace(Some(platform)));
        let answer = body();
        TEST_PLATFORM.with(|current| current.set(previous));
        answer
    }
}

#[cfg(test)]
thread_local! {
    static TEST_PLATFORM: std::cell::Cell<Option<ImportPlatform>> = const { std::cell::Cell::new(None) };
}

/// A folder a browser keeps its data in, and the package format whose own folder it is in (`Flatpak`, `snap`,
/// `Microsoft Store`), or `RC` for Orion's release candidates; `None` for the browser's usual folder.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DataFolder {
    path: PathBuf,
    package: Option<&'static str>,
}

impl DataFolder {
    fn usual(path: PathBuf) -> Self {
        Self { path, package: None }
    }

    fn flatpak(path: PathBuf) -> Self {
        Self { path, package: Some("Flatpak") }
    }

    fn snap(path: PathBuf) -> Self {
        Self { path, package: Some("snap") }
    }
}

/// The folder of a browser from the Firefox family on Linux: since Firefox 147 a new install keeps its profiles in the
/// config folder, and one that has the hidden folder in the home stays there.
fn linux_firefox_directory(old: PathBuf, new: PathBuf) -> PathBuf {
    let holds_profiles = |folder: &Path| f::exists(&folder.join("profiles.ini"));
    if !holds_profiles(&old) && holds_profiles(&new) { new } else { old }
}

/// The Microsoft Store package of `family` (`Name_publisherhash`) under `local`'s `Packages`; the first found.
fn windows_package(local: &Path, family: &str) -> Option<PathBuf> {
    f::subdirectories(&local.join("Packages"))
        .into_iter()
        .find(|folder| folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with(family)))
}

/// Chromium's placeholder names for an unnamed first profile, which read as its folder.
const PLACEHOLDER_PROFILE_NAMES: [&str; 2] = ["Your Chromium", "Your OpenArc"];
/// The profile Dia signs a team in with, which holds nothing of the person's.
const DIA_SIGN_IN_PROFILE: &str = "Embedded_SSO_Temp";

impl CoreImportSource {
    pub const ALL: [CoreImportSource; 24] = [
        Self::Arc,
        Self::Dia,
        Self::Chrome,
        Self::Brave,
        Self::Edge,
        Self::Opera,
        Self::OperaGx,
        Self::Vivaldi,
        Self::Yandex,
        Self::Helium,
        Self::Comet,
        Self::Atlas,
        Self::Ardia,
        Self::Aside,
        Self::Cra,
        Self::Crest,
        Self::Chromium,
        Self::Firefox,
        Self::Zen,
        Self::Librewolf,
        Self::Floorp,
        Self::Waterfox,
        Self::Safari,
        Self::Orion,
    ];

    /// The identifier the apps store and compare.
    pub fn id(self) -> &'static str {
        match self {
            Self::Arc => "arc",
            Self::Dia => "dia",
            Self::Chrome => "chrome",
            Self::Brave => "brave",
            Self::Edge => "edge",
            Self::Opera => "opera",
            Self::OperaGx => "opera-gx",
            Self::Vivaldi => "vivaldi",
            Self::Yandex => "yandex",
            Self::Helium => "helium",
            Self::Comet => "comet",
            Self::Atlas => "atlas",
            Self::Ardia => "ardia",
            Self::Aside => "aside",
            Self::Cra => "cra",
            Self::Crest => "crest",
            Self::Chromium => "chromium",
            Self::Firefox => "firefox",
            Self::Zen => "zen",
            Self::Librewolf => "librewolf",
            Self::Floorp => "floorp",
            Self::Waterfox => "waterfox",
            Self::Safari => "safari",
            Self::Orion => "orion",
        }
    }

    /// The product name, as the import lists show it.
    pub fn browser_name(self) -> &'static str {
        match self {
            Self::Arc => "Arc",
            Self::Dia => "Dia",
            Self::Chrome => "Google Chrome",
            Self::Brave => "Brave",
            Self::Edge => "Microsoft Edge",
            Self::Opera => "Opera",
            Self::OperaGx => "Opera GX",
            Self::Vivaldi => "Vivaldi",
            Self::Yandex => "Yandex Browser",
            Self::Helium => "Helium",
            Self::Comet => "Comet",
            Self::Atlas => "ChatGPT Atlas",
            Self::Ardia => "Ardia",
            Self::Aside => "Aside",
            Self::Cra => "Cra",
            Self::Crest => "Crest",
            Self::Chromium => "Chromium",
            Self::Firefox => "Firefox",
            Self::Zen => "Zen",
            Self::Librewolf => "LibreWolf",
            Self::Floorp => "Floorp",
            Self::Waterfox => "Waterfox",
            Self::Safari => "Safari",
            Self::Orion => "Orion",
        }
    }

    pub fn engine(self) -> CoreImportEngine {
        match self {
            Self::Arc
            | Self::Ardia
            | Self::Aside
            | Self::Atlas
            | Self::Brave
            | Self::Chrome
            | Self::Chromium
            | Self::Comet
            | Self::Cra
            | Self::Crest
            | Self::Dia
            | Self::Edge
            | Self::Helium
            | Self::Opera
            | Self::OperaGx
            | Self::Vivaldi
            | Self::Yandex => CoreImportEngine::Chromium,
            Self::Firefox | Self::Floorp | Self::Librewolf | Self::Waterfox | Self::Zen => CoreImportEngine::Firefox,
            Self::Safari => CoreImportEngine::Safari,
            Self::Orion => CoreImportEngine::Orion,
        }
    }

    /// The app's macOS bundle identifiers, the usual one first.
    pub fn bundle_identifiers(self) -> &'static [&'static str] {
        match self {
            Self::Arc => &["company.thebrowser.Browser"],
            Self::Dia => &["company.thebrowser.dia"],
            Self::Chrome => &["com.google.Chrome"],
            Self::Brave => &["com.brave.Browser"],
            Self::Edge => &["com.microsoft.edgemac"],
            Self::Opera => &["com.operasoftware.Opera"],
            Self::OperaGx => &["com.operasoftware.OperaGX"],
            Self::Vivaldi => &["com.vivaldi.Vivaldi"],
            Self::Yandex => &["ru.yandex.desktop.yandex-browser"],
            Self::Helium => &["net.imput.helium"],
            Self::Comet => &["ai.perplexity.comet"],
            Self::Atlas => &["com.openai.atlas"],
            Self::Ardia => &["com.ardia.browser"],
            Self::Aside => &["at.studio.AsideBrowser"],
            Self::Cra => &["dk.kildahl.cra"],
            Self::Crest => &["com.pauldavis.crest"],
            Self::Chromium => &["org.chromium.Chromium"],
            Self::Firefox => &["org.mozilla.firefox", "org.mozilla.firefoxdeveloperedition", "org.mozilla.nightly"],
            Self::Zen => &["app.zen-browser.zen"],
            Self::Librewolf => {
                &["net.librewolf.librewolf", "io.gitlab.librewolf-community.librewolf", "org.mozilla.librewolf"]
            }
            Self::Floorp => &["app.floorp.Floorp", "one.ablaze.floorp"],
            Self::Waterfox => &["net.waterfox.waterfox", "org.waterfoxproject.waterfox"],
            Self::Safari => &["com.apple.Safari"],
            Self::Orion => &["com.kagi.kagimacOS", "com.kagi.kagimacOS.RC"],
        }
    }

    /// The Microsoft Store package of the browser, `Name_` before its publisher's hash; `None` where it has none.
    pub fn windows_package(self) -> Option<&'static str> {
        Some(match self {
            Self::Arc => "TheBrowserCompany.Arc_",
            Self::Dia => "TheBrowserCompany.Dia_",
            Self::Firefox => "Mozilla.Firefox_",
            Self::Librewolf => "31856maltejur.LibreWolf_",
            _ => return None,
        })
    }

    /// The names of the browser's desktop entries on Linux: its own package's, Flatpak's and snap's.
    pub fn linux_desktop_entries(self) -> &'static [&'static str] {
        match self {
            Self::Chrome => &["google-chrome", "com.google.Chrome"],
            Self::Brave => &["brave-browser", "com.brave.Browser", "brave_brave"],
            Self::Edge => &["microsoft-edge", "com.microsoft.Edge"],
            Self::Opera => &["opera", "com.opera.Opera", "opera_opera"],
            // Its .deb names the entry as Opera's does.
            Self::OperaGx => &["opera-gx", "com.opera.opera-gx", "opera-gx_opera-gx", "opera"],
            Self::Vivaldi => &["vivaldi-stable", "com.vivaldi.Vivaldi", "vivaldi_vivaldi-stable"],
            Self::Yandex => &["yandex-browser", "ru.yandex.desktop.browser", "ru.yandex.Browser"],
            Self::Helium => &["helium", "net.imput.helium"],
            Self::Ardia => &["ardia", "dev.ardia.Ardia"],
            Self::Chromium => &[
                "chromium",
                "chromium-browser",
                "org.chromium.Chromium",
                "io.github.ungoogled_software.ungoogled_chromium",
                "chromium_chromium",
            ],
            Self::Firefox => &["firefox", "firefox-esr", "org.mozilla.firefox", "firefox_firefox"],
            Self::Zen => &["zen", "zen-browser", "app.zen_browser.zen"],
            Self::Librewolf => &["librewolf", "io.gitlab.librewolf-community"],
            Self::Floorp => &["floorp", "one.ablaze.floorp"],
            Self::Waterfox => &["waterfox", "net.waterfox.waterfox"],
            Self::Arc
            | Self::Dia
            | Self::Comet
            | Self::Atlas
            | Self::Aside
            | Self::Cra
            | Self::Crest
            | Self::Safari
            | Self::Orion => &[],
        }
    }

    /// The folders a Firefox browser last ran from, as its profiles note them: a copy unpacked from an archive leaves no
    /// other trace of where it is.
    pub fn program_folders(self, locations: &CoreImportLocations) -> Vec<PathBuf> {
        if self.engine() != CoreImportEngine::Firefox {
            return Vec::new();
        }
        self.data_folders(ImportPlatform::current(), locations)
            .iter()
            .flat_map(|folder| super::firefox::profiles(&folder.path))
            .filter_map(|profile| {
                let notes = std::fs::read_to_string(Path::new(&profile.directory).join("compatibility.ini")).ok()?;
                notes.lines().find_map(|line| line.strip_prefix("LastPlatformDir=")).map(PathBuf::from)
            })
            .collect()
    }

    /// The keychain entry that seals a Chromium browser's passwords and cookies; `None` where none is known.
    pub fn keychain_service(self) -> Option<&'static str> {
        Some(match self {
            Self::Arc => "Arc Safe Storage",
            Self::Dia => "Dia Safe Storage",
            Self::Chrome => "Chrome Safe Storage",
            Self::Brave => "Brave Safe Storage",
            Self::Edge => "Microsoft Edge Safe Storage",
            Self::Opera | Self::OperaGx => "Opera Safe Storage",
            Self::Vivaldi => "Vivaldi Safe Storage",
            Self::Yandex => "Yandex Safe Storage",
            Self::Helium => "Helium Storage Key",
            Self::Comet => "Comet Safe Storage",
            Self::Ardia => "Ardia Safe Storage",
            Self::Aside => "Aside Safe Storage",
            Self::Cra => "Cra Safe Storage",
            Self::Crest => "Crest Safe Storage",
            Self::Chromium => "Chromium Safe Storage",
            Self::Atlas
            | Self::Firefox
            | Self::Floorp
            | Self::Librewolf
            | Self::Orion
            | Self::Safari
            | Self::Waterfox
            | Self::Zen => return None,
        })
    }

    /// Whether the browser keeps Spaces in files of its own that can be read.
    pub fn keeps_sidebar_files(self) -> bool {
        matches!(self, Self::Arc | Self::Ardia | Self::Cra | Self::Crest | Self::Zen)
    }

    /// What can come across, in `CoreImportItem` order. Firefox passwords require a profile without a Primary Password.
    pub fn supported_items(self) -> Vec<CoreImportItem> {
        use CoreImportItem::*;
        let mut items = match self.engine() {
            CoreImportEngine::Chromium => {
                let mut items = vec![Bookmarks, History, SiteSearches, Extensions, Spaces];
                if self.keychain_service().is_some() {
                    items.extend([Passwords, SignIns]);
                }
                // Arc keeps these in its own files beside the sidebar's.
                if self == Self::Arc {
                    items.extend([Boosts, LinkRules, Shortcuts, Archive, DeveloperSites, Captures]);
                }
                items
            }
            CoreImportEngine::Firefox => vec![Bookmarks, History, SiteSearches, Passwords, SignIns, Spaces],
            CoreImportEngine::Safari => vec![Bookmarks, History, Passwords],
            CoreImportEngine::Orion => vec![Bookmarks, History, SignIns, Extensions, Spaces],
        };
        items.sort_by_key(|item| *item as u8);
        items
    }

    /// The browser's data folder on this system; `None` where it keeps none (Safari, and browsers this system does
    /// not run).
    pub fn data_directory(self, locations: &CoreImportLocations) -> Option<PathBuf> {
        self.data_directory_on(ImportPlatform::current(), locations)
    }

    /// The browser's data folder on `platform`: the first of its folders that is there, or its usual one.
    pub fn data_directory_on(self, platform: ImportPlatform, locations: &CoreImportLocations) -> Option<PathBuf> {
        let mut folders = self.data_folders(platform, locations);
        let found = folders.iter().position(|folder| f::exists(&folder.path)).unwrap_or(0);
        (!folders.is_empty()).then(|| folders.swap_remove(found).path)
    }

    /// Every folder the browser may keep its data in on `platform`, the usual one first, from that system's
    /// [`CoreImportLocations`]: on macOS under Application Support; on Windows under `%LOCALAPPDATA%`, or `%APPDATA%`
    /// beside it for the browsers that roam, and in a Microsoft Store package's own folder; on Linux under
    /// `$XDG_CONFIG_HOME`, or a hidden folder in the home for the Firefox family, and in the folders Flatpak
    /// (`~/.var/app`) and snap (`~/snap`) give each app. OpenArc's own Flatpak manifest (`Packaging/flatpak`) lists the
    /// Linux folders too: its sandbox shows no others.
    fn data_folders(self, platform: ImportPlatform, locations: &CoreImportLocations) -> Vec<DataFolder> {
        match platform {
            ImportPlatform::Mac => {
                let usual = self.mac_data_directory(locations).map(DataFolder::usual);
                // Orion's release candidates are an app of their own beside it.
                let candidate = (self == Self::Orion).then(|| DataFolder {
                    path: Path::new(&locations.application_support).join(super::orion::CANDIDATE_FOLDER),
                    package: Some("RC"),
                });
                usual.into_iter().chain(candidate).collect()
            }
            ImportPlatform::Windows => self.windows_data_folders(locations),
            ImportPlatform::Linux => self.linux_data_folders(locations),
        }
    }

    fn mac_data_directory(self, locations: &CoreImportLocations) -> Option<PathBuf> {
        let path = match self {
            Self::Arc => "Arc/User Data",
            Self::Dia => "Dia/User Data",
            Self::Chrome => "Google/Chrome",
            Self::Brave => "BraveSoftware/Brave-Browser",
            Self::Edge => "Microsoft Edge",
            Self::Opera => "com.operasoftware.Opera",
            Self::OperaGx => "com.operasoftware.OperaGX",
            Self::Vivaldi => "Vivaldi",
            Self::Yandex => "Yandex/YandexBrowser",
            Self::Helium => "net.imput.helium",
            Self::Comet => "Comet",
            Self::Atlas => "com.openai.atlas/browser-data",
            Self::Ardia => "com.ardia.browser/Chromium",
            Self::Aside => "Aside",
            Self::Cra => "Cra/Chromium",
            Self::Crest => "Crest/Chromium",
            Self::Chromium => "Chromium",
            Self::Firefox => "Firefox",
            Self::Zen => "zen",
            Self::Librewolf => "librewolf",
            Self::Floorp => "Floorp",
            Self::Waterfox => "Waterfox",
            Self::Orion => "Orion",
            Self::Safari => return None,
        };
        Some(Path::new(&locations.application_support).join(path))
    }

    fn windows_data_folders(self, locations: &CoreImportLocations) -> Vec<DataFolder> {
        let local = Path::new(&locations.application_support);
        // `AppData\Local` and `AppData\Roaming` sit side by side.
        let roaming = local.parent().map_or_else(|| local.join("..").join("Roaming"), |data| data.join("Roaming"));
        let store = |path: &str| {
            windows_package(local, self.windows_package()?).map(|package| DataFolder {
                path: package.join("LocalCache").join(path),
                package: Some("Microsoft Store"),
            })
        };
        let usual = match self {
            Self::Arc => return store("Local/Arc/User Data").into_iter().collect(),
            Self::Dia => local.join("Dia/User Data"),
            Self::Chrome => local.join("Google/Chrome/User Data"),
            Self::Brave => local.join("BraveSoftware/Brave-Browser/User Data"),
            Self::Edge => local.join("Microsoft/Edge/User Data"),
            Self::Opera => roaming.join("Opera Software/Opera Stable"),
            Self::OperaGx => roaming.join("Opera Software/Opera GX Stable"),
            Self::Vivaldi => local.join("Vivaldi/User Data"),
            Self::Yandex => local.join("Yandex/YandexBrowser/User Data"),
            Self::Helium => local.join("imput/Helium/User Data"),
            Self::Comet => local.join("Perplexity/Comet/User Data"),
            Self::Ardia => local.join("Ardia/User Data"),
            Self::Chromium => local.join("Chromium/User Data"),
            Self::Firefox => roaming.join("Mozilla/Firefox"),
            Self::Zen => roaming.join("zen"),
            Self::Librewolf => roaming.join("librewolf"),
            Self::Floorp => roaming.join("Floorp"),
            Self::Waterfox => roaming.join("Waterfox"),
            Self::Atlas | Self::Aside | Self::Cra | Self::Crest | Self::Safari | Self::Orion => return Vec::new(),
        };
        let packaged = match self {
            Self::Dia => store("Local/Dia/User Data"),
            Self::Firefox => store("Roaming/Mozilla/Firefox"),
            Self::Librewolf => store("Roaming/librewolf"),
            _ => None,
        };
        std::iter::once(DataFolder::usual(usual)).chain(packaged).collect()
    }

    fn linux_data_folders(self, locations: &CoreImportLocations) -> Vec<DataFolder> {
        let config = Path::new(&locations.application_support);
        let home = Path::new(&locations.home);
        let app = |id: &str| home.join(".var/app").join(id);
        let snap = |path: &str| DataFolder::snap(home.join("snap").join(path));
        // A Chromium browser's folder under the config folder, and in the config folder each Flatpak has.
        let chromium = |name: &str, flatpaks: &[&str]| -> Vec<DataFolder> {
            std::iter::once(DataFolder::usual(config.join(name)))
                .chain(flatpaks.iter().map(|id| DataFolder::flatpak(app(id).join("config").join(name))))
                .collect()
        };
        let firefox = |old: &str, new: &str, flatpak: &str| {
            let flatpak = app(flatpak);
            vec![
                DataFolder::usual(linux_firefox_directory(home.join(old), config.join(new))),
                DataFolder::flatpak(linux_firefox_directory(flatpak.join(old), flatpak.join("config").join(new))),
            ]
        };
        let (mut folders, snaps) = match self {
            Self::Chrome => (chromium("google-chrome", &["com.google.Chrome"]), None),
            Self::Brave => (
                chromium("BraveSoftware/Brave-Browser", &["com.brave.Browser"]),
                Some(snap("brave/current/.config/BraveSoftware/Brave-Browser")),
            ),
            Self::Edge => (chromium("microsoft-edge", &["com.microsoft.Edge"]), None),
            Self::Opera => (chromium("opera", &["com.opera.Opera"]), Some(snap("opera/current/.config/opera"))),
            Self::OperaGx => {
                (chromium("opera-gx", &["com.opera.opera-gx"]), Some(snap("opera-gx/current/.config/opera-gx")))
            }
            Self::Vivaldi => {
                (chromium("vivaldi", &["com.vivaldi.Vivaldi"]), Some(snap("vivaldi/current/.config/vivaldi")))
            }
            Self::Yandex => (chromium("yandex-browser", &["ru.yandex.Browser"]), None),
            Self::Helium => (chromium("net.imput.helium", &[]), None),
            Self::Chromium => (
                chromium("chromium", &["org.chromium.Chromium", "io.github.ungoogled_software.ungoogled_chromium"]),
                Some(snap("chromium/common/chromium")),
            ),
            // Its first Linux builds kept the profiles in the config folder, and an install that has them stays there.
            Self::Ardia => {
                let old = config.join("ardia");
                let new = home.join(".local/share/ardia-gpui/Chromium");
                let usual = if f::exists(&old.join("Local State")) { old } else { new };
                let flatpak = app("dev.ardia.Ardia").join("data/ardia-gpui/Chromium");
                (vec![DataFolder::usual(usual), DataFolder::flatpak(flatpak)], None)
            }
            Self::Firefox => (
                firefox(".mozilla/firefox", "mozilla/firefox", "org.mozilla.firefox"),
                Some(snap("firefox/common/.mozilla/firefox")),
            ),
            Self::Zen => (firefox(".zen", "zen", "app.zen_browser.zen"), None),
            Self::Librewolf => (firefox(".librewolf", "librewolf/librewolf", "io.gitlab.librewolf-community"), None),
            Self::Floorp => (firefox(".floorp", "floorp", "one.ablaze.floorp"), None),
            Self::Waterfox => (firefox(".waterfox", "waterfox", "net.waterfox.waterfox"), None),
            Self::Arc
            | Self::Dia
            | Self::Comet
            | Self::Atlas
            | Self::Aside
            | Self::Cra
            | Self::Crest
            | Self::Safari
            | Self::Orion => return Vec::new(),
        };
        folders.extend(snaps);
        folders
    }

    /// The folder that holds the browser's sidebar files next to its Chromium data (Arc's `StorableSidebar.json`,
    /// Ardia's `session.json`, Cra's `sidebar.json`, Crest's `ControlPlane`): the data folder's parent.
    pub fn sidebar_directory(self, locations: &CoreImportLocations) -> Option<PathBuf> {
        self.data_directory(locations)?.parent().map(Path::to_path_buf)
    }

    /// Folders holding `Local State`. Most browsers keep one at each of their data folders; Atlas keeps them up to two
    /// levels below it.
    pub fn chromium_user_data_directories(self, locations: &CoreImportLocations) -> Vec<PathBuf> {
        if self.engine() != CoreImportEngine::Chromium {
            return Vec::new();
        }
        let folders = self.data_folders(ImportPlatform::current(), locations);
        let mut level: Vec<PathBuf> = folders.into_iter().map(|folder| folder.path).collect();
        if self != Self::Atlas {
            return level;
        }
        let mut result = Vec::new();
        for _ in 0..3 {
            result.extend(level.iter().filter(|folder| f::exists(&folder.join("Local State"))).cloned());
            level = level.iter().flat_map(|folder| f::subdirectories(folder)).collect();
        }
        result
    }

    /// Every Chromium profile folder (`Default`, `Profile N`, Crest's `Crest-<id>`) with data. Opera keeps
    /// its only profile in the data folder itself.
    pub fn chromium_profile_directories(self, locations: &CoreImportLocations) -> Vec<PathBuf> {
        self.chromium_user_data_directories(locations)
            .into_iter()
            .flat_map(|root| {
                let mut named: Vec<(String, PathBuf)> = f::subdirectories(&root)
                    .into_iter()
                    .filter_map(|folder| {
                        let name = folder.file_name()?.to_string_lossy().into_owned();
                        // Crest's `Default` serves only private windows; each of its Spaces has a profile.
                        (name == "Default" && self != Self::Crest
                            || name.starts_with("Profile ")
                            // Ardia's on Windows.
                            || (self == Self::Ardia && name.starts_with("Ardia "))
                            || name.starts_with("Crest-"))
                        .then_some((name, folder))
                    })
                    .collect();
                named.sort_by(|left, right| crate::sync::text::order(&left.0, &right.0));
                std::iter::once(root)
                    .chain(named.into_iter().map(|(_, folder)| folder))
                    .filter(|folder| holds_chromium_profile(folder))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// A file of each Chromium profile of the browser that has it; other engines have none.
    pub fn chromium_profile_files(self, name: &str, locations: &CoreImportLocations) -> Vec<PathBuf> {
        self.chromium_profile_directories(locations)
            .into_iter()
            .map(|folder| folder.join(name))
            .filter(|file| f::exists(file))
            .collect()
    }

    /// Profiles that hold data, newest first. When the browser is here both on its own and as a package, a packaged one's
    /// profiles name the package.
    pub fn import_profiles(self, locations: &CoreImportLocations) -> Vec<CoreImportProfile> {
        let folders = self.data_folders(ImportPlatform::current(), locations);
        let mut profiles = match self.engine() {
            CoreImportEngine::Chromium => self.chromium_profiles(locations),
            CoreImportEngine::Firefox => {
                folders.iter().flat_map(|folder| super::firefox::profiles(&folder.path)).collect()
            }
            CoreImportEngine::Safari => Vec::new(),
            CoreImportEngine::Orion => folders.iter().flat_map(|folder| super::orion::profiles(&folder.path)).collect(),
        };
        let package = |profile: &CoreImportProfile| {
            folders
                .iter()
                .find(|folder| Path::new(&profile.directory).starts_with(&folder.path))
                .and_then(|at| at.package)
        };
        let packages: Vec<_> = profiles.iter().map(package).collect();
        if packages.iter().any(|package| *package != packages[0]) {
            for (profile, package) in profiles.iter_mut().zip(packages) {
                if let Some(package) = package {
                    profile.name = format!("{} ({package})", profile.name);
                }
            }
        }
        profiles
            .sort_by(|left, right| right.last_used.unwrap_or(f64::MIN).total_cmp(&left.last_used.unwrap_or(f64::MIN)));
        profiles
    }

    /// Names and activity times from `Local State`, the profile picker's own list.
    fn chromium_profiles(self, locations: &CoreImportLocations) -> Vec<CoreImportProfile> {
        let roots = self.chromium_user_data_directories(locations);
        let mut info_by_directory: HashMap<String, (Option<String>, Option<f64>)> = HashMap::new();
        for root in &roots {
            let Some(state) = f::contents(&root.join("Local State")).as_deref().and_then(f::parse_json) else {
                continue;
            };
            let Some(cache) = f::object(f::object(state.get("profile")).and_then(|profile| profile.get("info_cache")))
            else {
                continue;
            };
            // Folders that differ only in Unicode normalization keep the last entry in key order.
            let mut entries: Vec<(&String, &serde_json::Value)> = cache.iter().collect();
            entries.sort_by(|left, right| left.0.cmp(right.0));
            for (directory, value) in entries {
                let Some(info) = value.as_object() else { continue };
                let path = f::standardized(&root.join(directory));
                info_by_directory
                    .insert(path, (f::string(info.get("name")).map(str::to_owned), f::double(info.get("active_time"))));
            }
        }
        let root_paths: HashSet<String> = roots.iter().map(|root| f::standardized(root)).collect();
        // Cra names its profiles, and Ardia's and Crest's are named for their Spaces, in their own files.
        let sidebar_names = if matches!(self, Self::Ardia | Self::Cra | Self::Crest) {
            super::sidebar::load(self, locations).map(|sidebar| sidebar.profile_names).unwrap_or_default()
        } else {
            HashMap::new()
        };
        self.chromium_profile_directories(locations)
            .into_iter()
            .filter(|directory| {
                let info = info_by_directory.get(&f::standardized(directory));
                self != Self::Dia || info.and_then(|info| info.0.as_deref()) != Some(DIA_SIGN_IN_PROFILE)
            })
            .map(|directory| {
                let path = f::standardized(&directory);
                let info = info_by_directory.get(&path);
                let activity = ["History", "Bookmarks"]
                    .iter()
                    .filter_map(|name| f::modification_date(&directory.join(name)))
                    .chain(info.and_then(|info| info.1))
                    .reduce(f64::max);
                let last_used = activity.or_else(|| f::modification_date(&directory.join("Preferences")));
                let folder = directory.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                let fallback = if root_paths.contains(&path) { self.browser_name().to_owned() } else { folder.clone() };
                let name = sidebar_names
                    .get(&folder)
                    .cloned()
                    .or_else(|| {
                        info.and_then(|info| info.0.clone()).filter(|name| {
                            !name.is_empty()
                                && !PLACEHOLDER_PROFILE_NAMES
                                    .iter()
                                    .any(|placeholder| crate::sync::text::same(name, placeholder))
                        })
                    })
                    .unwrap_or(fallback);
                CoreImportProfile { name, directory: directory.to_string_lossy().into_owned(), last_used }
            })
            .collect()
    }
}

fn holds_chromium_profile(directory: &Path) -> bool {
    ["Preferences", "Bookmarks", "History"].iter().any(|name| f::exists(&directory.join(name)))
}

// MARK: - Exports

#[uniffi::export(name = "core_import_sources")]
pub fn import_sources() -> Vec<CoreImportSource> {
    CoreImportSource::ALL.to_vec()
}

#[uniffi::export(name = "core_import_source_named")]
pub fn import_source_named(id: String) -> Option<CoreImportSource> {
    CoreImportSource::ALL.into_iter().find(|source| source.id() == id)
}

#[uniffi::export(name = "core_import_source_id")]
pub fn import_source_id(source: CoreImportSource) -> String {
    source.id().to_owned()
}

#[uniffi::export(name = "core_import_source_browser_name")]
pub fn import_source_browser_name(source: CoreImportSource) -> String {
    source.browser_name().to_owned()
}

#[uniffi::export(name = "core_import_source_engine")]
pub fn import_source_engine(source: CoreImportSource) -> CoreImportEngine {
    source.engine()
}

#[uniffi::export(name = "core_import_source_bundle_identifiers")]
pub fn import_source_bundle_identifiers(source: CoreImportSource) -> Vec<String> {
    source.bundle_identifiers().iter().map(|id| (*id).to_owned()).collect()
}

#[uniffi::export(name = "core_import_source_keychain_service")]
pub fn import_source_keychain_service(source: CoreImportSource) -> Option<String> {
    source.keychain_service().map(str::to_owned)
}

#[uniffi::export(name = "core_import_source_supported_items")]
pub fn import_source_supported_items(source: CoreImportSource) -> Vec<CoreImportItem> {
    source.supported_items()
}

#[uniffi::export(name = "core_import_source_keeps_sidebar_files")]
pub fn import_source_keeps_sidebar_files(source: CoreImportSource) -> bool {
    source.keeps_sidebar_files()
}

#[uniffi::export(name = "core_import_source_data_directory")]
pub fn import_source_data_directory(source: CoreImportSource, locations: CoreImportLocations) -> Option<String> {
    source.data_directory(&locations).map(|path| path.to_string_lossy().into_owned())
}

#[uniffi::export(name = "core_import_chromium_user_data_directories")]
pub fn import_chromium_user_data_directories(source: CoreImportSource, locations: CoreImportLocations) -> Vec<String> {
    paths(source.chromium_user_data_directories(&locations))
}

#[uniffi::export(name = "core_import_chromium_profile_directories")]
pub fn import_chromium_profile_directories(source: CoreImportSource, locations: CoreImportLocations) -> Vec<String> {
    paths(source.chromium_profile_directories(&locations))
}

#[uniffi::export(name = "core_import_chromium_profile_files")]
pub fn import_chromium_profile_files(
    source: CoreImportSource,
    name: String,
    locations: CoreImportLocations,
) -> Vec<String> {
    paths(source.chromium_profile_files(&name, &locations))
}

#[uniffi::export(name = "core_import_profiles")]
pub fn import_profiles(source: CoreImportSource, locations: CoreImportLocations) -> Vec<CoreImportProfile> {
    source.import_profiles(&locations)
}

fn paths(paths: Vec<PathBuf>) -> Vec<String> {
    paths.into_iter().map(|path| path.to_string_lossy().into_owned()).collect()
}

/// A browser found on this device, on its newest profile.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreDetectedImport {
    pub source: CoreImportSource,
    /// The chosen profile's folder; the browser's data folder, or the home, when it has no profile.
    pub profile_directory: String,
    pub profile_name: String,
    /// The chosen profile's latest activity, in seconds since 1970.
    pub last_used: Option<f64>,
    /// Every profile found, newest first.
    pub profiles: Vec<CoreImportProfile>,
}

/// Every supported browser that is installed or has a profile on this device, most recently used first.
/// `installed` names the browsers whose app the platform found.
pub fn detect(locations: &CoreImportLocations, installed: &[CoreImportSource]) -> Vec<CoreDetectedImport> {
    let mut found: Vec<(usize, CoreDetectedImport)> = CoreImportSource::ALL
        .iter()
        .enumerate()
        .filter_map(|(index, source)| {
            let profiles = source.import_profiles(locations);
            if !installed.contains(source) && profiles.is_empty() {
                return None;
            }
            let detected = match profiles.first() {
                Some(newest) => CoreDetectedImport {
                    source: *source,
                    profile_directory: newest.directory.clone(),
                    profile_name: newest.name.clone(),
                    last_used: newest.last_used,
                    profiles: profiles.clone(),
                },
                None => CoreDetectedImport {
                    source: *source,
                    profile_directory: source
                        .data_directory(locations)
                        .map_or_else(|| locations.home.clone(), |path| path.to_string_lossy().into_owned()),
                    profile_name: String::new(),
                    last_used: (*source == CoreImportSource::Safari)
                        .then(|| f::modification_date(&Path::new(&locations.home).join("Library/Safari/History.db")))
                        .flatten(),
                    profiles,
                },
            };
            Some((index, detected))
        })
        .collect();
    found.sort_by(|(left_index, left), (right_index, right)| match (left.last_used, right.last_used) {
        (Some(left_used), Some(right_used)) if left_used != right_used => right_used.total_cmp(&left_used),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => left_index.cmp(right_index),
    });
    found.into_iter().map(|(_, detected)| detected).collect()
}

#[uniffi::export(name = "core_import_detect")]
pub fn import_detect(locations: CoreImportLocations, installed: Vec<CoreImportSource>) -> Vec<CoreDetectedImport> {
    detect(&locations, &installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locations(home: &Path, support: &Path) -> CoreImportLocations {
        CoreImportLocations {
            home: home.to_string_lossy().into_owned(),
            application_support: support.to_string_lossy().into_owned(),
        }
    }

    fn folder(name: &str) -> PathBuf {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("openarc-import-{name}-{nanos}"));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn windows_browsers_keep_their_data_under_local_or_roaming_app_data() {
        let home = Path::new("C:/Users/me");
        let at = locations(home, &home.join("AppData/Local"));
        let on = |source: CoreImportSource| source.data_directory_on(ImportPlatform::Windows, &at);
        assert_eq!(on(CoreImportSource::Chrome), Some(home.join("AppData/Local/Google/Chrome/User Data")));
        assert_eq!(on(CoreImportSource::Edge), Some(home.join("AppData/Local/Microsoft/Edge/User Data")));
        assert_eq!(on(CoreImportSource::Opera), Some(home.join("AppData/Roaming/Opera Software/Opera Stable")));
        assert_eq!(on(CoreImportSource::Firefox), Some(home.join("AppData/Roaming/Mozilla/Firefox")));
        assert_eq!(on(CoreImportSource::Safari), None);
        assert_eq!(on(CoreImportSource::Dia), Some(home.join("AppData/Local/Dia/User Data")));
        assert_eq!(on(CoreImportSource::Ardia), Some(home.join("AppData/Local/Ardia/User Data")));
    }

    #[test]
    fn linux_browsers_keep_their_data_under_the_config_folder_or_the_home() {
        let home = Path::new("/home/me");
        let at = locations(home, &home.join(".config"));
        let on = |source: CoreImportSource| source.data_directory_on(ImportPlatform::Linux, &at);
        assert_eq!(on(CoreImportSource::Chrome), Some(home.join(".config/google-chrome")));
        assert_eq!(on(CoreImportSource::Brave), Some(home.join(".config/BraveSoftware/Brave-Browser")));
        assert_eq!(on(CoreImportSource::Firefox), Some(home.join(".mozilla/firefox")));
        assert_eq!(on(CoreImportSource::Zen), Some(home.join(".zen")));
        assert_eq!(on(CoreImportSource::Arc), None);
    }

    #[test]
    fn a_new_firefox_on_linux_is_found_in_the_config_folder() {
        let home = folder("firefox-linux");
        let at = locations(&home, &home.join(".config"));
        let on = |source: CoreImportSource| source.data_directory_on(ImportPlatform::Linux, &at).unwrap();
        for (source, old, new) in [
            (CoreImportSource::Firefox, ".mozilla/firefox", ".config/mozilla/firefox"),
            (CoreImportSource::Librewolf, ".librewolf", ".config/librewolf/librewolf"),
            (CoreImportSource::Zen, ".zen", ".config/zen"),
            (CoreImportSource::Floorp, ".floorp", ".config/floorp"),
        ] {
            let (old, new) = (home.join(old), home.join(new));
            assert_eq!(on(source), old);
            // An empty old folder, which other programs still make, does not hide the profiles.
            std::fs::create_dir_all(&old).unwrap();
            std::fs::create_dir_all(&new).unwrap();
            std::fs::write(new.join("profiles.ini"), "").unwrap();
            assert_eq!(on(source), new);
            // The browser itself keeps to an old folder that has profiles.
            std::fs::write(old.join("profiles.ini"), "").unwrap();
            assert_eq!(on(source), old);
        }
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn the_mac_layout_stays_under_application_support() {
        let home = Path::new("/Users/me");
        let support = home.join("Library/Application Support");
        let at = locations(home, &support);
        assert_eq!(
            CoreImportSource::Chrome.data_directory_on(ImportPlatform::Mac, &at),
            Some(support.join("Google/Chrome"))
        );
        // Arc's sidebar file sits beside its `User Data`.
        assert_eq!(
            CoreImportSource::Arc.data_directory_on(ImportPlatform::Mac, &at),
            Some(support.join("Arc/User Data"))
        );
    }

    #[test]
    fn arc_on_windows_is_found_in_its_store_package() {
        let home = folder("arc-windows");
        let local = home.join("AppData/Local");
        let package = local.join("Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4");
        std::fs::create_dir_all(package.join("LocalCache/Local/Arc/User Data")).unwrap();
        std::fs::create_dir_all(local.join("Packages/Other.App_123")).unwrap();
        let at = locations(&home, &local);
        assert_eq!(
            CoreImportSource::Arc.data_directory_on(ImportPlatform::Windows, &at),
            Some(package.join("LocalCache/Local/Arc/User Data"))
        );
        // These come both from the Store and from an installer of their own.
        for (source, folder) in [
            (CoreImportSource::Dia, "TheBrowserCompany.Dia_ttt1ap7aakyb4/LocalCache/Local/Dia/User Data"),
            (CoreImportSource::Firefox, "Mozilla.Firefox_n80bbvh6b1yt2/LocalCache/Roaming/Mozilla/Firefox"),
            (CoreImportSource::Librewolf, "31856maltejur.LibreWolf_ssmwz6s360tct/LocalCache/Roaming/librewolf"),
        ] {
            let packaged = local.join("Packages").join(folder);
            assert_ne!(source.data_directory_on(ImportPlatform::Windows, &at), Some(packaged.clone()));
            std::fs::create_dir_all(&packaged).unwrap();
            assert_eq!(source.data_directory_on(ImportPlatform::Windows, &at), Some(packaged));
        }
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn orions_release_candidate_is_found_beside_it() {
        let home = folder("orion-rc");
        let support = home.join("Library/Application Support");
        let at = locations(&home, &support);
        let names = || {
            let mut found: Vec<String> = ImportPlatform::reading_as(ImportPlatform::Mac, || {
                CoreImportSource::Orion.import_profiles(&at).into_iter().map(|profile| profile.name).collect()
            });
            found.sort();
            found
        };
        let profile = |root: &str| {
            std::fs::create_dir_all(support.join(root).join("Defaults")).unwrap();
            std::fs::write(support.join(root).join("Defaults/history"), "").unwrap();
        };
        profile("Orion RC");
        assert_eq!(names(), ["Default"]);
        profile("Orion");
        assert_eq!(names(), ["Default", "Default (RC)"]);
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn linux_packages_are_found_beside_the_usual_folder() {
        let home = folder("linux-packages");
        let at = locations(&home, &home.join(".config"));
        let profiles = |source: CoreImportSource| {
            // Paths, not strings: the same folder may be written with either slash on Windows.
            let mut found: Vec<(String, PathBuf)> = ImportPlatform::reading_as(ImportPlatform::Linux, || {
                source.import_profiles(&at).into_iter().map(|found| (found.name, found.directory.into())).collect()
            });
            found.sort();
            found
        };
        let chromium = |folder: &str| {
            let profile = home.join(folder).join("Default");
            std::fs::create_dir_all(&profile).unwrap();
            std::fs::write(profile.join("Bookmarks"), "{}").unwrap();
            profile
        };
        // Alone, a package's profile keeps its name.
        let snap = chromium("snap/brave/current/.config/BraveSoftware/Brave-Browser");
        assert_eq!(profiles(CoreImportSource::Brave), [("Default".to_owned(), snap.clone())]);
        let usual = chromium(".config/BraveSoftware/Brave-Browser");
        let flatpak = chromium(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser");
        assert_eq!(
            profiles(CoreImportSource::Brave),
            [
                ("Default".to_owned(), usual),
                ("Default (Flatpak)".to_owned(), flatpak),
                ("Default (snap)".to_owned(), snap)
            ]
        );
        // The Firefox family's old and new folders are the Flatpak's own too.
        let zen = home.join(".var/app/app.zen_browser.zen/config/zen");
        std::fs::create_dir_all(zen.join("a.default")).unwrap();
        std::fs::write(zen.join("a.default/places.sqlite"), "").unwrap();
        std::fs::write(zen.join("profiles.ini"), "[Profile0]\nName=Default\nIsRelative=1\nPath=a.default\n").unwrap();
        assert_eq!(profiles(CoreImportSource::Zen).len(), 1);
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_firefox_profile_names_the_folder_of_its_program() {
        let home = folder("program");
        let support = match ImportPlatform::CURRENT {
            ImportPlatform::Windows => home.join("AppData/Local"),
            ImportPlatform::Linux => home.join(".config"),
            ImportPlatform::Mac => home.join("Library/Application Support"),
        };
        let at = locations(&home, &support);
        let root = CoreImportSource::Zen.data_directory(&at).unwrap();
        std::fs::create_dir_all(root.join("Profiles/a.default")).unwrap();
        std::fs::write(root.join("Profiles/a.default/places.sqlite"), "").unwrap();
        assert!(CoreImportSource::Zen.program_folders(&at).is_empty());
        let notes = "[Compatibility]\nLastVersion=153.9.0\nLastPlatformDir=/opt/zen\nLastAppDir=/opt/zen/browser\n";
        std::fs::write(root.join("Profiles/a.default/compatibility.ini"), notes).unwrap();
        assert_eq!(CoreImportSource::Zen.program_folders(&at), [PathBuf::from("/opt/zen")]);
        assert!(CoreImportSource::Chrome.program_folders(&at).is_empty());
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_chromium_profile_on_this_system_is_listed() {
        let home = folder("profiles");
        let support = match ImportPlatform::CURRENT {
            ImportPlatform::Windows => home.join("AppData/Local"),
            ImportPlatform::Linux => home.join(".config"),
            ImportPlatform::Mac => home.join("Library/Application Support"),
        };
        let at = locations(&home, &support);
        let root = CoreImportSource::Brave.data_directory(&at).unwrap();
        std::fs::create_dir_all(root.join("Default")).unwrap();
        std::fs::write(root.join("Default/Bookmarks"), "{}").unwrap();
        std::fs::write(root.join("Local State"), "{}").unwrap();
        let profiles = CoreImportSource::Brave.import_profiles(&at);
        assert_eq!(profiles.len(), 1);
        assert!(profiles[0].directory.ends_with("Default"));
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn the_profile_dia_signs_a_team_in_with_stays_out() {
        let support = folder("dia-profiles");
        // Dia has no Linux version, so nothing to read there.
        let Some(root) = CoreImportSource::Dia.data_directory(&locations(&support, &support)) else {
            assert_eq!(ImportPlatform::CURRENT, ImportPlatform::Linux);
            return;
        };
        for profile in ["Default", "Profile 1"] {
            std::fs::create_dir_all(root.join(profile)).unwrap();
            std::fs::write(root.join(profile).join("Preferences"), "{}").unwrap();
        }
        let state =
            r#"{"profile":{"info_cache":{"Default":{"name":"Mine"},"Profile 1":{"name":"Embedded_SSO_Temp"}}}}"#;
        std::fs::write(root.join("Local State"), state).unwrap();
        let profiles = CoreImportSource::Dia.import_profiles(&locations(&support, &support));
        assert_eq!(profiles.iter().map(|profile| profile.name.as_str()).collect::<Vec<_>>(), ["Mine"]);
        std::fs::remove_dir_all(support).unwrap();
    }
}

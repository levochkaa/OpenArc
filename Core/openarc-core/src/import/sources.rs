//! The browsers OpenArc imports from: where each keeps its data, what it can hand over, and its profiles.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::foundation::{self as f};
use super::*;

/// Chromium's placeholder names for an unnamed first profile, which read as its folder.
const PLACEHOLDER_PROFILE_NAMES: [&str; 2] = ["Your Chromium", "Your OpenArc"];

impl CoreImportSource {
    pub const ALL: [CoreImportSource; 24] = [
        Self::Arc,
        Self::Dia,
        Self::Chrome,
        Self::Brave,
        Self::Edge,
        Self::Opera,
        Self::Vivaldi,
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
        Self::Yab,
        Self::Vane,
        Self::Search,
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
            Self::Vivaldi => "vivaldi",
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
            Self::Yab => "yab",
            Self::Vane => "vane",
            Self::Search => "search",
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
            Self::Vivaldi => "Vivaldi",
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
            Self::Yab => "Yab",
            Self::Vane => "Vane",
            Self::Search => "Search",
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
            | Self::Vivaldi => CoreImportEngine::Chromium,
            Self::Firefox | Self::Floorp | Self::Librewolf | Self::Waterfox | Self::Zen => CoreImportEngine::Firefox,
            Self::Safari => CoreImportEngine::Safari,
            Self::Search | Self::Vane | Self::Yab => CoreImportEngine::WebkitApp,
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
            Self::Vivaldi => &["com.vivaldi.Vivaldi"],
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
            Self::Librewolf => &["io.gitlab.librewolf-community.librewolf", "org.mozilla.librewolf"],
            Self::Floorp => &["one.ablaze.floorp"],
            Self::Waterfox => &["net.waterfox.waterfox", "org.waterfoxproject.waterfox"],
            Self::Safari => &["com.apple.Safari"],
            Self::Yab => &["dev.serafim.fast"],
            Self::Vane => &["io.github.notnaki.vane"],
            Self::Search => &["com.officecommun.search"],
        }
    }

    /// The keychain entry that seals a Chromium browser's passwords and cookies; `None` where none is known.
    pub fn keychain_service(self) -> Option<&'static str> {
        Some(match self {
            Self::Arc => "Arc Safe Storage",
            Self::Dia => "Dia Safe Storage",
            Self::Chrome => "Chrome Safe Storage",
            Self::Brave => "Brave Safe Storage",
            Self::Edge => "Microsoft Edge Safe Storage",
            Self::Opera => "Opera Safe Storage",
            Self::Vivaldi => "Vivaldi Safe Storage",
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
            | Self::Safari
            | Self::Search
            | Self::Vane
            | Self::Waterfox
            | Self::Yab
            | Self::Zen => return None,
        })
    }

    /// Whether the browser keeps Spaces in files of its own that can be read.
    pub fn keeps_sidebar_files(self) -> bool {
        matches!(self, Self::Arc | Self::Cra | Self::Crest | Self::Search | Self::Vane | Self::Yab)
    }

    /// What can come across, in `CoreImportItem` order. Firefox seals passwords with NSS, which is not read
    /// here; Safari's come from its exported ZIP.
    pub fn supported_items(self) -> Vec<CoreImportItem> {
        use CoreImportItem::*;
        let mut items = match self.engine() {
            CoreImportEngine::Chromium => {
                let mut items = vec![Bookmarks, History, SiteSearches, Extensions];
                if self.keychain_service().is_some() {
                    items.extend([Passwords, SignIns]);
                }
                if self.keeps_sidebar_files() {
                    items.push(Spaces);
                }
                items
            }
            CoreImportEngine::Firefox => vec![Bookmarks, History, SignIns],
            CoreImportEngine::Safari => vec![Bookmarks, History, Passwords],
            CoreImportEngine::WebkitApp => vec![Spaces, Bookmarks, History],
        };
        items.sort_by_key(|item| *item as u8);
        items
    }

    /// Vane is sandboxed. Its container is only looked at from outside here: reading inside another app's
    /// container can bring up a privacy prompt, which only an import the person started may cause.
    pub fn vane_container(locations: &CoreImportLocations) -> PathBuf {
        Path::new(&locations.home).join("Library/Containers/io.github.notnaki.vane")
    }

    /// The browser's folder in Application Support; `None` for Safari.
    pub fn data_directory(self, locations: &CoreImportLocations) -> Option<PathBuf> {
        let path = match self {
            Self::Arc => "Arc/User Data",
            Self::Dia => "Dia/User Data",
            Self::Chrome => "Google/Chrome",
            Self::Brave => "BraveSoftware/Brave-Browser",
            Self::Edge => "Microsoft Edge",
            Self::Opera => "com.operasoftware.Opera",
            Self::Vivaldi => "Vivaldi",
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
            Self::Yab => "Yab",
            Self::Search => "Search",
            Self::Vane => {
                return Some(Self::vane_container(locations).join("Data/Library/Application Support/Vane"));
            }
            Self::Safari => return None,
        };
        Some(Path::new(&locations.application_support).join(path))
    }

    /// The folder a WebKit app keeps its files in: Yab's earlier versions used `Fast`.
    pub fn web_kit_app_directory(self, locations: &CoreImportLocations) -> Option<PathBuf> {
        if self != Self::Yab {
            return self.data_directory(locations);
        }
        let support = Path::new(&locations.application_support);
        let current = support.join("Yab");
        let earlier = support.join("Fast");
        let spaces = |folder: &Path| f::exists(&folder.join("spaces.json"));
        Some(if spaces(&current) || !spaces(&earlier) { current } else { earlier })
    }

    /// Folders holding `Local State`. Most browsers keep one at their data folder; Atlas keeps them up to two
    /// levels below it.
    pub fn chromium_user_data_directories(self, locations: &CoreImportLocations) -> Vec<PathBuf> {
        let Some(root) = self.data_directory(locations).filter(|_| self.engine() == CoreImportEngine::Chromium) else {
            return Vec::new();
        };
        if self != Self::Atlas {
            return vec![root];
        }
        let mut result = Vec::new();
        let mut level = vec![root];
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

    /// Profiles that hold data, newest first.
    pub fn import_profiles(self, locations: &CoreImportLocations) -> Vec<CoreImportProfile> {
        let mut profiles = match self.engine() {
            CoreImportEngine::Chromium => self.chromium_profiles(locations),
            CoreImportEngine::Firefox => {
                self.data_directory(locations).map(|root| super::firefox::profiles(&root)).unwrap_or_default()
            }
            CoreImportEngine::Safari => Vec::new(),
            CoreImportEngine::WebkitApp => self.web_kit_app_profiles(locations),
        };
        profiles
            .sort_by(|left, right| right.last_used.unwrap_or(f64::MIN).total_cmp(&left.last_used.unwrap_or(f64::MIN)));
        profiles
    }

    /// A WebKit app has one set of files, shown as one profile named for the app.
    fn web_kit_app_profiles(self, locations: &CoreImportLocations) -> Vec<CoreImportProfile> {
        let Some(directory) = self.web_kit_app_directory(locations) else { return Vec::new() };
        let name = self.browser_name().to_owned();
        let directory_text = directory.to_string_lossy().into_owned();
        if self == Self::Vane {
            if !f::exists(&Self::vane_container(locations)) {
                return Vec::new();
            }
            return vec![CoreImportProfile { name, directory: directory_text, last_used: None }];
        }
        let files: Vec<String> =
            f::names(&directory).unwrap_or_default().into_iter().filter(|name| name.ends_with(".json")).collect();
        if files.is_empty() {
            return Vec::new();
        }
        let last_used = files.iter().filter_map(|file| f::modification_date(&directory.join(file))).reduce(f64::max);
        vec![CoreImportProfile { name, directory: directory_text, last_used }]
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
        // Cra names its profiles, and Crest's are named for their Spaces, in their own files.
        let sidebar_names = if matches!(self, Self::Cra | Self::Crest) {
            super::sidebar::load(self, locations).map(|sidebar| sidebar.profile_names).unwrap_or_default()
        } else {
            HashMap::new()
        };
        self.chromium_profile_directories(locations)
            .into_iter()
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

#[uniffi::export(name = "core_import_source_web_kit_app_directory")]
pub fn import_source_web_kit_app_directory(source: CoreImportSource, locations: CoreImportLocations) -> Option<String> {
    source.web_kit_app_directory(&locations).map(|path| path.to_string_lossy().into_owned())
}

#[uniffi::export(name = "core_import_vane_container")]
pub fn import_vane_container(locations: CoreImportLocations) -> String {
    CoreImportSource::vane_container(&locations).to_string_lossy().into_owned()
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

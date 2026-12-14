//! Arc's Spaces, pinned tabs, folders and Favorites as read from its `StorableSidebar.json`. Today tabs, notes
//! and easels are skipped; a Split View contributes its tabs. Arc stores ordered dictionaries as flat arrays
//! that alternate keys and values.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::foundation::{self as f};
use super::sidebar::*;
use super::{CoreImportLocations, CoreImportSource};

pub mod archive;
pub mod boosts;
pub mod captures;
pub mod developer;
pub mod easels;
pub mod firestore;
pub mod leveldb;
pub mod links;
pub mod shortcuts;

/// The most archived tabs one import brings.
pub const ARCHIVE_LIMIT: usize = 5_000;

/// Arc's sidebar icon names, as the closest symbols. Its skull and its GitHub, Linear and Figma logos have no
/// symbol and fall back to the default icon.
pub const ICON_SYMBOLS: &[(&str, &str)] = &[
    ("star", "star.fill"),
    ("bookmark", "bookmark.fill"),
    ("heart", "heart.fill"),
    ("flag", "flag.fill"),
    ("flash", "bolt.fill"),
    ("triangle", "triangle.fill"),
    ("medical", "cross.case.fill"),
    ("notifications", "bell.fill"),
    ("bulb", "lightbulb.fill"),
    ("shapes", "square.on.circle.fill"),
    ("grid", "square.grid.2x2.fill"),
    ("apps", "square.grid.3x3.fill"),
    ("layers", "square.3.layers.3d"),
    ("server", "server.rack"),
    ("albums", "rectangle.stack.fill"),
    ("copy", "doc.on.doc.fill"),
    ("folder", "folder.fill"),
    ("fileTrayFull", "tray.full.fill"),
    ("calendar", "calendar"),
    ("mail", "envelope.fill"),
    ("checkbox", "checkmark.square.fill"),
    ("document", "doc.fill"),
    ("book", "book.fill"),
    ("chatBubbleEllipses", "ellipsis.bubble.fill"),
    ("people", "person.2.fill"),
    ("terminal", "terminal.fill"),
    ("construction", "hammer.fill"),
    ("square", "square.fill"),
    ("egg", "oval.portrait.fill"),
    ("ellipse", "circle.fill"),
    ("moon", "moon.fill"),
    ("sunny", "sun.max.fill"),
    ("planet", "globe.americas.fill"),
    ("leaf", "leaf.fill"),
    ("cloud", "cloud.fill"),
    ("paw", "pawprint.fill"),
    ("bag", "bag.fill"),
    ("gift", "gift.fill"),
    ("bed", "bed.double.fill"),
    ("restaurant", "fork.knife"),
    ("barbell", "dumbbell.fill"),
    ("airplane", "airplane"),
    ("musicalNote", "music.note"),
    ("colorPallete", "paintpalette.fill"),
    ("video", "video.fill"),
    ("bandage", "bandage.fill"),
    ("code", "chevron.left.forwardslash.chevron.right"),
    ("baseball", "baseball.fill"),
    ("cloudOutline", "cloud"),
    ("map", "map.fill"),
    ("bonfire", "flame.fill"),
    ("pizza", "takeoutbag.and.cup.and.straw.fill"),
    ("receipt", "receipt.fill"),
    ("thumbsUp", "hand.thumbsup.fill"),
    ("train", "tram.fill"),
    ("rss", "dot.radiowaves.up.forward"),
    ("search", "magnifyingglass"),
];

const TEXTURES: [&str; 4] = ["grain", "sand", "denim", "tweed"];

/// Key and value pairs of a flat array; a last key without a value is dropped.
fn pairs(array: &[Value]) -> Vec<(&Value, &Value)> {
    array.as_chunks::<2>().0.iter().map(|[key, value]| (key, value)).collect()
}

/// `value as? [String]`: every element must be a string, or the whole list is empty.
fn strings(value: Option<&Value>) -> Vec<String> {
    let Some(list) = f::array(value) else { return Vec::new() };
    list.iter().map(|item| item.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>().unwrap_or_default()
}

pub fn sidebar(data: &[u8], symbols: &dyn CoreImportSymbols) -> SidebarResult {
    let root = f::parse_json(data).ok_or(CoreSidebarImportError::Unreadable)?;
    let container = spaces_container(&root).ok_or(CoreSidebarImportError::Unreadable)?;

    let mut items: HashMap<String, &Map<String, Value>> = HashMap::new();
    for (key, value) in pairs(f::list(container.get("items"))) {
        if let (Some(id), Some(item)) = (key.as_str(), value.as_object()) {
            items.insert(id.to_owned(), item);
        }
    }
    let children = |id: &str| {
        let mut visited = Vec::new();
        children_in_graph(
            &items,
            id,
            0,
            &mut visited,
            &|item| strings(item.get("childrenIds")),
            &mut |_, child, data| {
                if let Some(tab) = f::object(data.get("tab")) {
                    return tab_node(tab.get("savedURL"), child.get("title"), tab.get("savedTitle"));
                }
                if let Some(list) = data.get("list") {
                    return GraphNode::Folder {
                        title: string(child.get("title")),
                        icon: icon_in(f::object(Some(list)).and_then(|list| list.get("customInfo")), symbols),
                    };
                }
                if data.contains_key("splitView") {
                    return GraphNode::Flatten;
                }
                GraphNode::Skip
            },
        )
    };
    let spaces = pairs(f::list(container.get("spaces")))
        .into_iter()
        .filter_map(|(_, value)| {
            let space = value.as_object()?;
            let pinned_id = pairs(f::list(space.get("containerIDs")))
                .into_iter()
                .find(|(key, _)| key.as_str() == Some("pinned"))
                .and_then(|(_, value)| value.as_str());
            Some(CoreImportedSpace {
                title: string(space.get("title")),
                icon: icon_in(space.get("customInfo"), symbols),
                pinned: pinned_id.map(children).unwrap_or_default(),
                theme: theme_in(space.get("customInfo")),
                profile_directory: profile_directory(space.get("profile")),
            })
        })
        .collect();
    let favorites_id = pairs(f::list(container.get("topAppsContainerIDs")))
        .into_iter()
        .find(|(key, _)| f::boolean(f::object(Some(key)).and_then(|key| key.get("default"))) == Some(true))
        .and_then(|(_, value)| value.as_str());
    let favorites = favorites_id.map(|id| flatten_tabs(children(id))).unwrap_or_default();
    Ok(CoreImportedSidebar { spaces, favorites, profile_names: HashMap::new() })
}

/// The container of a `StorableSidebar.json` that holds the Spaces.
fn spaces_container(root: &Value) -> Option<&Map<String, Value>> {
    f::object(root.get("sidebar")).and_then(|sidebar| f::array(sidebar.get("containers"))).and_then(|containers| {
        containers.iter().filter_map(Value::as_object).find(|container| container.contains_key("spaces"))
    })
}

/// Each Space's title and profile folder by its identity, for rules that name a Space.
pub fn space_places(data: &[u8]) -> links::SpacePlaces {
    let Some(root) = f::parse_json(data) else { return HashMap::new() };
    let Some(container) = spaces_container(&root) else { return HashMap::new() };
    pairs(f::list(container.get("spaces")))
        .into_iter()
        .filter_map(|(key, value)| {
            let space = value.as_object()?;
            let id = identifier(Some(key)).or_else(|| identifier(space.get("id")))?;
            Some((id, (string(space.get("title")), profile_directory(space.get("profile")))))
        })
        .collect()
}

fn tab_node(url: Option<&Value>, title: Option<&Value>, saved_title: Option<&Value>) -> GraphNode {
    tab(url, title, saved_title).map_or(GraphNode::Skip, GraphNode::Node)
}

/// A Space on a profile other than Arc's first names its folder:
/// `{"custom": {"_0": {"directoryBasename": "Profile 2"}}}`.
fn profile_directory(profile: Option<&Value>) -> Option<String> {
    let custom = f::object(f::object(f::object(profile)?.get("custom"))?.get("_0"))?;
    string(custom.get("directoryBasename"))
}

/// Arc's own icon names, as the closest symbols; emoji come over as they are.
fn icon_in(custom_info: Option<&Value>, symbols: &dyn CoreImportSymbols) -> Option<String> {
    let icon_type = f::object(f::object(custom_info)?.get("iconType"))?;
    if let Some(emoji) = f::string(icon_type.get("emoji_v2")) {
        return Some(emoji_icon(emoji));
    }
    let name = f::string(icon_type.get("icon"))?;
    if let Some((_, symbol)) = ICON_SYMBOLS.iter().find(|(icon, _)| crate::sync::text::same(icon, name)) {
        return Some((*symbol).to_owned());
    }
    // A name that is already a symbol comes over; anything else gets the default icon.
    symbols.symbol_exists(name.to_owned()).then(|| name.to_owned())
}

/// A Space's colors, intensity and texture, for themes in either stored form.
fn theme_in(custom_info: Option<&Value>) -> Option<CoreImportedTheme> {
    let window_theme = f::object(f::object(custom_info)?.get("windowTheme"))?;
    let background = f::object(window_theme.get("background"))?;
    let single = f::object(f::object(background.get("single")).and_then(|single| single.get("_0")));
    let dark = f::object(f::object(background.get("appearanceBased")).and_then(|based| based.get("dark")));
    let source = single.or(dark)?;
    let style = f::object(f::object(source.get("style"))?.get("color"))?;
    let color_type = f::object(style.get("_0"))?;
    let color = |value: &Value| -> Option<CoreThemeColor> {
        let value = value.as_object()?;
        if f::double(value.get("alpha")) == Some(0.0) {
            return None;
        }
        Some(CoreThemeColor {
            red: f::double(value.get("red"))?,
            green: f::double(value.get("green"))?,
            blue: f::double(value.get("blue"))?,
        })
    };
    let payload = |key: &str| f::object(f::object(color_type.get(key)).and_then(|value| value.get("_0")));
    let (details, colors): (&Map<String, Value>, Vec<CoreThemeColor>) =
        if let Some(gradient) = payload("blendedGradient") {
            let base = f::list(gradient.get("baseColors")).iter().filter_map(color);
            let overlay = f::list(gradient.get("overlayColors")).iter().filter_map(color);
            (gradient, base.chain(overlay).take(MAXIMUM_THEME_COLORS).collect())
        } else {
            let flat = payload("blendedSingleColor").or_else(|| payload("basicColor"))?;
            (flat, flat.get("color").and_then(color).into_iter().collect())
        };
    if colors.is_empty() {
        return None;
    }
    let modifiers = f::object(details.get("modifiers"));
    let texture = f::string(modifiers.and_then(|modifiers| modifiers.get("overlay")))
        .filter(|texture| TEXTURES.contains(texture))
        .unwrap_or("grain");
    Some(CoreImportedTheme {
        colors,
        light_backdrop: f::boolean(source.get("isVibrant")) == Some(true)
            && f::string(details.get("translucencyStyle")) == Some("light"),
        mode: match f::string(single.and_then(|style| style.get("contentOverBackgroundAppearance"))) {
            Some("dark") => Some(crate::space_theme::CoreThemeMode::Dark),
            Some("light") => Some(crate::space_theme::CoreThemeMode::Light),
            _ => None,
        },
        analogous: f::object(details.get("wheel")).is_some_and(|wheel| wheel.contains_key("analogous")),
        intensity: Some(f::double(modifiers.and_then(|modifiers| modifiers.get("intensityFactor"))).unwrap_or(1.0)),
        noise: Some(f::double(modifiers.and_then(|modifiers| modifiers.get("noiseFactor"))).unwrap_or(0.0)),
        texture: Some(texture.to_owned()),
    })
}

/// Arc's icon names and the symbols they read as.
#[uniffi::export(name = "core_import_arc_icon_symbols")]
pub fn import_arc_icon_symbols() -> HashMap<String, String> {
    ICON_SYMBOLS.iter().map(|(icon, symbol)| ((*icon).to_owned(), (*symbol).to_owned())).collect()
}

// MARK: - The rest of the folder

/// The folder beside the browser's Chromium data that holds its own files.
fn folder(locations: &CoreImportLocations) -> Option<PathBuf> {
    CoreImportSource::Arc.sidebar_directory(locations)
}

fn file(locations: &CoreImportLocations, name: &str) -> Option<Vec<u8>> {
    f::contents(&folder(locations)?.join(name))
}

/// Boosts from the server client's cache beside the browser's folder; those that run JavaScript come over off.
#[uniffi::export(name = "core_import_arc_boosts")]
pub fn import_arc_boosts(locations: CoreImportLocations) -> boosts::CoreImportedBoosts {
    folder(&locations).map_or(boosts::CoreImportedBoosts { boosts: Vec::new(), scripts_turned_off: 0 }, |folder| {
        boosts::read(&folder)
    })
}

/// Link rules, their Spaces named from the sidebar file; `None` when the browser keeps none.
#[uniffi::export(name = "core_import_arc_link_rules")]
pub fn import_arc_link_rules(locations: CoreImportLocations) -> Option<links::CoreImportedLinkRules> {
    let rules = file(&locations, "StorableLinkRouting.json")?;
    let spaces = file(&locations, "StorableSidebar.json").map(|data| space_places(&data)).unwrap_or_default();
    links::read(&rules, &spaces)
}

/// Keyboard shortcuts the person set, as OpenArc commands' shortcuts; `None` when the browser keeps none.
#[uniffi::export(name = "core_import_arc_shortcuts")]
pub fn import_arc_shortcuts(locations: CoreImportLocations) -> Option<shortcuts::CoreImportedShortcuts> {
    shortcuts::read(&file(&locations, "StorableKeyBindings.json")?)
}

/// Archived tabs, newest first, at most [`ARCHIVE_LIMIT`].
#[uniffi::export(name = "core_import_arc_archive")]
pub fn import_arc_archive(locations: CoreImportLocations) -> Vec<crate::sync::model::CoreTabArchiveEntry> {
    file(&locations, "StorableArchiveItems.json")
        .and_then(|data| archive::read(&data, ARCHIVE_LIMIT))
        .unwrap_or_default()
}

/// Sites in Developer Mode; `None` when the browser keeps none.
#[uniffi::export(name = "core_import_arc_developer_hosts")]
pub fn import_arc_developer_hosts(
    locations: CoreImportLocations,
) -> Option<crate::preferences::CoreDeveloperModeHosts> {
    developer::read(&file(&locations, "StorableDeveloperModeState.json")?)
}

/// Captures whose pictures are on disk.
#[uniffi::export(name = "core_import_arc_captures")]
pub fn import_arc_captures(locations: CoreImportLocations) -> Vec<captures::CoreImportedCapture> {
    folder(&locations).map(|folder| captures::read(&folder)).unwrap_or_default()
}

/// The Easels of an export (a folder or a ZIP), with new upper-case identities; `now` is in seconds since 2001.
#[uniffi::export(name = "core_import_arc_easels")]
pub fn import_arc_easels(
    path: String,
    now: f64,
) -> Result<Vec<easels::CoreImportedEasel>, easels::CoreEaselImportError> {
    easels::read(Path::new(&path), now, &mut || f::uppercased(&crate::chat::files::uuid()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::sources::ImportPlatform;

    #[test]
    fn light_material_survives_import_storage_and_drawing_over_solid_black() {
        use crate::space_theme::{self, CoreThemeMode};
        use serde_json::json;

        let black = json!({"red":0, "green":0, "blue":0, "alpha":1});
        let clear = json!({"red":0, "green":0, "blue":0, "alpha":0});
        for (kind, mut details, count, top, bottom) in [
            ("blendedGradient", json!({"baseColors":[black,black], "overlayColors":[clear,black]}), 3, 43., 11.),
            ("blendedSingleColor", json!({"color":black}), 1, 62., 62.),
        ] {
            details["translucencyStyle"] = json!("light");
            let source = json!({
                "isVibrant":true, "contentOverBackgroundAppearance":"dark",
                "style":{"color":{"_0":{(kind):{"_0":details}}}}
            });
            let info = json!({"windowTheme":{"background":{"single":{"_0":source}}}});
            let theme = space_theme::imported(theme_in(Some(&info)).unwrap()).unwrap();
            assert_eq!(theme.colors.len(), count);
            assert_eq!(theme.mode, CoreThemeMode::Dark);
            assert!(theme.light_backdrop);
            let stored = space_theme::stored(theme.clone()).unwrap();
            let restored = space_theme::from_stored(stored).unwrap();
            assert_eq!(restored, theme);
            let image = space_theme::pixels(restored, 1., true, 64).unwrap();
            for (row, expected) in [(0, top), (63, bottom)] {
                let offset = row * 64 * 16;
                let value = f32::from_le_bytes(image.values[offset..offset + 4].try_into().unwrap());
                assert!((value * 255. - expected).abs() < 1.);
            }
        }
    }

    /// A made-up profile folder shaped like the browser's own (`tests/fixtures/arc-profile`).
    fn fixture() -> CoreImportLocations {
        let home = crate::manifest_dir().join("tests/fixtures/arc-profile");
        CoreImportLocations {
            application_support: home.join("Library/Application Support").to_string_lossy().into_owned(),
            home: home.to_string_lossy().into_owned(),
        }
    }

    #[test]
    fn the_fixture_profile_brings_every_kind() {
        ImportPlatform::reading_as(ImportPlatform::Mac, || {
            let locations = fixture();
            let boosts = import_arc_boosts(locations.clone());
            assert_eq!(boosts.boosts.len(), 2);
            assert_eq!(boosts.scripts_turned_off, 1);
            let reader = &boosts.boosts[0];
            assert_eq!((reader.host.as_str(), reader.is_enabled), ("reader.example", true));
            assert_eq!(reader.zapped_selectors, vec![".promo-banner"]);
            assert_eq!(reader.text_zoom, Some(1.1));
            assert!(reader.colors.as_ref().is_some_and(|colors| colors.tint.is_some()));
            assert!(!boosts.boosts[1].is_enabled);

            let rules = import_arc_link_rules(locations.clone()).expect("link rules");
            assert_eq!(rules.rules.len(), 2);
            assert_eq!(rules.skipped, 1);
            assert_eq!(
                rules.rules[0].destination,
                links::CoreImportedLinkDestination::Space { title: "Work".to_owned(), profile_directory: None }
            );

            let shortcuts = import_arc_shortcuts(locations.clone()).expect("shortcuts");
            let commands: Vec<&str> = shortcuts.shortcuts.iter().map(|item| item.command.as_str()).collect();
            assert_eq!(commands, vec!["copyLinkAsMarkdown", "toggleDeveloperMode"]);
            assert_eq!(shortcuts.unmapped, vec!["Join Meeting", "Peek Email…"]);

            let archive = import_arc_archive(locations.clone());
            assert_eq!(archive.len(), 3);
            assert_eq!(archive[0].tab.url_string, "https://archive.example/page-3");

            let hosts = import_arc_developer_hosts(locations.clone()).expect("hosts");
            assert_eq!(hosts.enabled, vec!["dev.example.test"]);
            assert_eq!(import_arc_captures(locations).len(), 1);
        });
    }

    #[test]
    fn the_fixture_cookie_opens_with_the_stand_in_keychain_entry() {
        let home = crate::manifest_dir().join("tests/fixtures/arc-profile");
        let password = std::fs::read(home.join(".openarc-test-keychain/Arc Safe Storage")).unwrap();
        let key = crate::import::import_chromium_key(password);
        let profile = home.join("Library/Application Support/Arc/User Data/Default");
        let cookies = crate::import::chromium::cookies(&profile, &key, 1_800_000_000.0);
        assert_eq!(cookies.len(), 1);
        assert_eq!((cookies[0].name.as_str(), cookies[0].value.as_str()), ("session", "fixture-session-token"));
    }

    #[test]
    fn a_second_import_keeps_the_archive_and_respects_a_clear() {
        let home = std::env::temp_dir().join(format!("openarc-archive-import-{}", crate::sync::uuid::random()));
        let file = home.join("archive.sqlite");
        let store = crate::store::CoreSessionStore::new(file.to_string_lossy().into_owned(), "Space".into()).unwrap();
        let entries = ImportPlatform::reading_as(ImportPlatform::Mac, || import_arc_archive(fixture()));
        assert_eq!(store.import_archive_entries(entries.clone()).unwrap(), 3);
        assert_eq!(store.import_archive_entries(entries.clone()).unwrap(), 0);
        let boundary = store.archive_clear_boundary().unwrap();
        assert_eq!(store.clear_archive(boundary).unwrap(), 3);
        assert_eq!(store.import_archive_entries(entries).unwrap(), 0);
        drop(store);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn spaces_are_named_by_their_identities() {
        let data = std::fs::read(Path::new(&fixture().application_support).join("Arc/StorableSidebar.json")).unwrap();
        let places = space_places(&data);
        assert_eq!(places.len(), 2);
        assert_eq!(
            places.get("8F3C1A52-7D0B-4E6A-9B21-3C5D7E9F1A2B").and_then(|(title, _)| title.as_deref()),
            Some("Work")
        );
    }
}

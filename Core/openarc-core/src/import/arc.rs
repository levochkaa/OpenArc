//! Arc's Spaces, pinned tabs, folders and Favorites as read from its `StorableSidebar.json`. Today tabs, notes
//! and easels are skipped; a Split View contributes its tabs. Arc stores ordered dictionaries as flat arrays
//! that alternate keys and values.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::foundation::{self as f};
use super::sidebar::*;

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
    let container = f::object(root.get("sidebar"))
        .and_then(|sidebar| f::array(sidebar.get("containers")))
        .and_then(|containers| {
            containers.iter().filter_map(Value::as_object).find(|container| container.contains_key("spaces"))
        })
        .ok_or(CoreSidebarImportError::Unreadable)?;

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

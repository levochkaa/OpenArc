//! Sharing a Space, a folder or a quote by link: the sidebar tree as the list a link shares, a shared list
//! back as the tree OpenArc adds, `openarc://share/<id>` links, and the icons and colors a shared page
//! draws. The platform publishes and reads links on the server, and draws icons as PNGs.

pub mod split;
pub use split::{
    CoreShareSplitTab, CoreSharedPane, CoreSharedSplit, import_split, read_split, split_request, split_snapshot,
};

use crate::bytes::Bytes;
use unicode_segmentation::UnicodeSegmentation;

use crate::import::foundation as f;
use crate::import::sidebar::{CoreImportedSidebarNode, CoreImportedSpace, hex_theme};
use crate::sync::text::has_prefix;
use crate::web::components::{UrlComponents, percent_decode};

/// Folders inside folders the server keeps; deeper ones give their tabs to the deepest kept folder.
pub const MAXIMUM_FOLDER_DEPTH: usize = 8;
pub const MAXIMUM_ITEMS: usize = 1000;
/// A favicon or icon PNG larger than this is left out.
pub const MAXIMUM_IMAGE_BYTES: usize = 12 * 1024;

const LINK_SCHEME: &str = "openarc";
const LINK_HOST: &str = "share";
const ID_LENGTH: usize = 10;
const PNG_PREFIX: &str = "data:image/png;base64,";
const EMOJI_PREFIX: &str = "emoji:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreShareItemKind {
    Tab,
    Folder,
}

/// A tab or a folder of a shared Space or folder. `parent` is the index of an earlier folder in the same
/// list; items without one sit at the top level.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreShareItem {
    pub kind: CoreShareItemKind,
    pub title: Option<String>,
    pub url_string: Option<String>,
    /// The tab, counted depth first among the shared tree's tabs, whose favicon the item keeps. The platform
    /// holds the images, so they never cross into the core.
    pub favicon_tab: Option<u32>,
    pub icon: Option<String>,
    pub parent: Option<u32>,
}

/// A pinned tab or folder about to be shared, with its children in sidebar order.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreShareNode {
    /// `favicon_bytes` is the size of the tab's favicon PNG, if it has one.
    Tab {
        title: Option<String>,
        url_string: String,
        favicon_bytes: Option<u32>,
    },
    Folder {
        title: Option<String>,
        icon: Option<String>,
        children: Vec<CoreShareNode>,
    },
}

fn trimmed(text: Option<&str>) -> Option<String> {
    f::trimmed(text?)
}

/// An `http` or `https` address with a host.
pub fn is_web_address(url: &str) -> bool {
    if url.is_empty() {
        return false;
    }
    let Some(components) = UrlComponents::parse(url) else { return false };
    let Some(scheme) = components.scheme() else { return false };
    matches!(f::lowercased(&scheme).as_str(), "http" | "https")
        && components.url_host().is_some_and(|host| !host.is_empty())
}

/// A symbol name the server accepts: lowercase words and digits joined by dots.
pub fn symbol_name(name: &str) -> Option<String> {
    let valid = f::character_count(name) <= 64
        && name.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        });
    valid.then(|| name.to_owned())
}

/// The emoji of an `emoji:` icon name.
fn emoji(name: &str) -> Option<String> {
    has_prefix(name, EMOJI_PREFIX).then(|| name.graphemes(true).skip(EMOJI_PREFIX.len()).collect())
}

/// What a Space's icon name shares: its emoji, or its symbol name.
pub fn shared_icon(system_image_name: &str) -> Option<String> {
    emoji(system_image_name).or_else(|| symbol_name(system_image_name))
}

/// An emoji comes back as an emoji icon name; a symbol as itself.
fn sidebar_icon(icon: &str) -> Option<String> {
    if icon.is_ascii() { symbol_name(icon) } else { Some(format!("{EMOJI_PREFIX}{icon}")) }
}

/// The tree depth first, each item naming its folder by index. Tabs that are not web pages stay out.
pub fn items(nodes: &[CoreShareNode]) -> Vec<CoreShareItem> {
    struct Walk {
        items: Vec<CoreShareItem>,
        tabs: u32,
    }
    fn add(nodes: &[CoreShareNode], parent: Option<u32>, depth: usize, walk: &mut Walk) {
        for node in nodes {
            if walk.items.len() >= MAXIMUM_ITEMS {
                break;
            }
            match node {
                CoreShareNode::Tab { title, url_string, favicon_bytes } => {
                    let tab = walk.tabs;
                    walk.tabs += 1;
                    if !is_web_address(url_string) {
                        continue;
                    }
                    walk.items.push(CoreShareItem {
                        kind: CoreShareItemKind::Tab,
                        title: trimmed(title.as_deref()),
                        url_string: Some(url_string.clone()),
                        favicon_tab: favicon_bytes.filter(|bytes| *bytes as usize <= MAXIMUM_IMAGE_BYTES).map(|_| tab),
                        icon: None,
                        parent,
                    });
                }
                CoreShareNode::Folder { title, icon, children } => {
                    if depth > MAXIMUM_FOLDER_DEPTH {
                        add(children, parent, depth, walk);
                        continue;
                    }
                    walk.items.push(CoreShareItem {
                        kind: CoreShareItemKind::Folder,
                        title: trimmed(title.as_deref()),
                        url_string: None,
                        favicon_tab: None,
                        icon: icon.as_deref().and_then(symbol_name),
                        parent,
                    });
                    let index = (walk.items.len() - 1) as u32;
                    add(children, Some(index), depth + 1, walk);
                }
            }
        }
    }
    let mut walk = Walk { items: Vec::new(), tabs: 0 };
    add(nodes, None, 0, &mut walk);
    walk.items
}

/// The tree a shared list describes, for adding it.
pub fn imported_nodes(items: &[CoreShareItem]) -> Vec<CoreImportedSidebarNode> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); items.len()];
    let mut roots = Vec::new();
    for (index, item) in items.iter().enumerate() {
        match item.parent.map(|parent| parent as usize) {
            Some(parent) if parent < index && items[parent].kind == CoreShareItemKind::Folder => {
                children[parent].push(index);
            }
            _ => roots.push(index),
        }
    }
    fn nodes(indices: &[usize], items: &[CoreShareItem], children: &[Vec<usize>]) -> Vec<CoreImportedSidebarNode> {
        indices
            .iter()
            .filter_map(|&index| {
                let item = &items[index];
                match item.kind {
                    CoreShareItemKind::Tab => {
                        let url_string = item.url_string.clone().filter(|url| is_web_address(url))?;
                        Some(CoreImportedSidebarNode::Tab {
                            title: None,
                            saved_title: trimmed(item.title.as_deref()),
                            url_string,
                        })
                    }
                    CoreShareItemKind::Folder => Some(CoreImportedSidebarNode::Folder {
                        title: trimmed(item.title.as_deref()),
                        icon: item.icon.clone(),
                        children: nodes(&children[index], items, children),
                    }),
                }
            })
            .collect()
    }
    nodes(&roots, items, &children)
}

/// A shared Space as another browser's Space, for the sidebar import.
pub fn imported_space(
    title: Option<&str>,
    icon: Option<&str>,
    colors: &[String],
    items: &[CoreShareItem],
) -> CoreImportedSpace {
    let colors: Vec<serde_json::Value> = colors.iter().cloned().map(serde_json::Value::String).collect();
    CoreImportedSpace {
        title: trimmed(title),
        icon: icon.and_then(sidebar_icon),
        pinned: imported_nodes(items),
        theme: hex_theme(&colors, None, None),
        profile_directory: None,
    }
}

/// A shared folder as one folder holding its tree.
pub fn imported_folder(title: Option<&str>, icon: Option<&str>, items: &[CoreShareItem]) -> CoreImportedSidebarNode {
    CoreImportedSidebarNode::Folder {
        title: trimmed(title),
        icon: icon.map(str::to_owned),
        children: imported_nodes(items),
    }
}

/// `#RRGGBB` for a theme color.
pub fn hex(red: f64, green: f64, blue: f64) -> String {
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as i64;
    format!("#{:02X}{:02X}{:02X}", byte(red), byte(green), byte(blue))
}

/// `UInt32(text, radix: 16)`: an optional sign, then hex digits.
fn hex_number(text: &str) -> Option<u32> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'+') => (false, &text[1..]),
        Some(b'-') => (true, &text[1..]),
        _ => (false, text),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    (!negative || value == 0).then_some(value)
}

/// Relative luminance of `#RRGGBB`.
pub fn luminance(hex: &str) -> Option<f64> {
    if f::character_count(hex) != 7 || !has_prefix(hex, "#") {
        return None;
    }
    let value = hex_number(&hex[1..])?;
    let channel = |shift: u32| {
        let component = f64::from((value >> shift) & 0xFF) / 255.0;
        if component <= 0.039_28 { component / 12.92 } else { ((component + 0.055) / 1.055).powf(2.4) }
    };
    Some(0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0))
}

/// Ten ASCII letters or digits.
pub fn is_share_id(id: &str) -> bool {
    id.len() == ID_LENGTH && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// The identifier `openarc://share/<id>` names; `None` for any other address.
pub fn link_id(url: &str) -> Option<String> {
    let components = UrlComponents::parse(url)?;
    if f::lowercased(&components.scheme()?) != LINK_SCHEME || f::lowercased(&components.url_host()?) != LINK_HOST {
        return None;
    }
    let path = percent_decode(&components.percent_encoded_path(), &[])?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [id] if is_share_id(id) => Some((*id).to_owned()),
        _ => None,
    }
}

pub fn link_url(id: &str) -> Option<String> {
    is_share_id(id).then(|| format!("{LINK_SCHEME}://{LINK_HOST}/{id}"))
}

pub fn png_data_url(png: &[u8]) -> String {
    format!("{PNG_PREFIX}{}", crate::base64::encode(png))
}

pub fn png_from_data_url(data_url: &str) -> Option<Vec<u8>> {
    if !has_prefix(data_url, PNG_PREFIX) {
        return None;
    }
    crate::base64::decode(&data_url[PNG_PREFIX.len()..])
}

/// What the server keeps: folder depth, items, and image bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreShareLimits {
    pub maximum_folder_depth: u32,
    pub maximum_items: u32,
    pub maximum_image_bytes: u32,
}

#[uniffi::export(name = "core_share_limits")]
pub fn share_limits() -> CoreShareLimits {
    CoreShareLimits {
        maximum_folder_depth: MAXIMUM_FOLDER_DEPTH as u32,
        maximum_items: MAXIMUM_ITEMS as u32,
        maximum_image_bytes: MAXIMUM_IMAGE_BYTES as u32,
    }
}

#[uniffi::export(name = "core_share_items")]
pub fn share_items(nodes: Vec<CoreShareNode>) -> Vec<CoreShareItem> {
    items(&nodes)
}

#[uniffi::export(name = "core_share_imported_nodes")]
pub fn share_imported_nodes(items: Vec<CoreShareItem>) -> Vec<CoreImportedSidebarNode> {
    imported_nodes(&items)
}

#[uniffi::export(name = "core_share_imported_space")]
pub fn share_imported_space(
    title: Option<String>,
    icon: Option<String>,
    colors: Vec<String>,
    items: Vec<CoreShareItem>,
) -> CoreImportedSpace {
    imported_space(title.as_deref(), icon.as_deref(), &colors, &items)
}

#[uniffi::export(name = "core_share_imported_folder")]
pub fn share_imported_folder(
    title: Option<String>,
    icon: Option<String>,
    items: Vec<CoreShareItem>,
) -> CoreImportedSidebarNode {
    imported_folder(title.as_deref(), icon.as_deref(), &items)
}

#[uniffi::export(name = "core_share_hex")]
pub fn share_hex(red: f64, green: f64, blue: f64) -> String {
    hex(red, green, blue)
}

#[uniffi::export(name = "core_share_luminance")]
pub fn share_luminance(hex: String) -> Option<f64> {
    luminance(&hex)
}

#[uniffi::export(name = "core_share_is_web_address")]
pub fn share_is_web_address(url: String) -> bool {
    is_web_address(&url)
}

#[uniffi::export(name = "core_share_shared_icon")]
pub fn share_shared_icon(system_image_name: String) -> Option<String> {
    shared_icon(&system_image_name)
}

#[uniffi::export(name = "core_share_is_id")]
pub fn share_is_id(id: String) -> bool {
    is_share_id(&id)
}

#[uniffi::export(name = "core_share_link_id")]
pub fn share_link_id(url: String) -> Option<String> {
    link_id(&url)
}

#[uniffi::export(name = "core_share_link_url")]
pub fn share_link_url(id: String) -> Option<String> {
    link_url(&id)
}

#[uniffi::export(name = "core_share_png_data_url")]
pub fn share_png_data_url(png: Bytes) -> String {
    png_data_url(&png)
}

#[uniffi::export(name = "core_share_png_from_data_url")]
pub fn share_png_from_data_url(data_url: String) -> Option<Bytes> {
    png_from_data_url(&data_url).map(Bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    /// The favicons of a tree's tabs, depth first.
    fn favicons(nodes: &[Value], into: &mut Vec<Value>) {
        for node in nodes {
            if node["kind"] == "tab" {
                into.push(node["png"].clone());
            } else {
                favicons(node["children"].as_array().unwrap(), into);
            }
        }
    }

    fn node(value: &Value) -> CoreShareNode {
        let title = value["title"].as_str().map(str::to_owned);
        if value["kind"] == "tab" {
            CoreShareNode::Tab {
                title,
                url_string: value["url"].as_str().unwrap().to_owned(),
                favicon_bytes: value["png"].as_str().map(|png| png.len() as u32),
            }
        } else {
            CoreShareNode::Folder {
                title,
                icon: value["icon"].as_str().map(str::to_owned),
                children: value["children"].as_array().unwrap().iter().map(node).collect(),
            }
        }
    }

    fn item(value: &Value) -> CoreShareItem {
        CoreShareItem {
            kind: if value["kind"] == "tab" { CoreShareItemKind::Tab } else { CoreShareItemKind::Folder },
            title: value["title"].as_str().map(str::to_owned),
            url_string: value["url"].as_str().map(str::to_owned),
            favicon_tab: None,
            icon: value["icon"].as_str().map(str::to_owned),
            parent: value["parent"].as_u64().map(|parent| parent as u32),
        }
    }

    fn item_value(item: &CoreShareItem, favicons: &[Value]) -> Value {
        json!({
            "kind": if item.kind == CoreShareItemKind::Tab { "tab" } else { "folder" },
            "title": item.title, "url": item.url_string, "icon": item.icon, "parent": item.parent,
            "png": item.favicon_tab.map_or(Value::Null, |tab| favicons[tab as usize].clone()),
        })
    }

    fn node_value(node: &CoreImportedSidebarNode) -> Value {
        match node {
            CoreImportedSidebarNode::Tab { title, saved_title, url_string } => {
                json!({"tab": [title, saved_title, url_string]})
            }
            CoreImportedSidebarNode::Folder { title, icon, children } => {
                json!({"folder": [title, icon, children.iter().map(node_value).collect::<Vec<_>>()]})
            }
        }
    }

    fn strings(value: &Value) -> Vec<&str> {
        value.as_array().unwrap().iter().map(|item| item.as_str().unwrap()).collect()
    }

    /// The answers of the Swift share code for made-up trees, lists, colors, links and data URLs
    /// (`tests/fixtures/share-cases.json.gz`).
    #[test]
    fn answers_match_the_swift_conversion() {
        let path = crate::manifest_dir().join("tests/fixtures/share-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let (cases, expected) = (&fixture["cases"], &fixture["expected"]);
        let mut got = serde_json::Map::new();
        got.insert(
            "trees".into(),
            cases["trees"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tree| {
                    let nodes: Vec<CoreShareNode> = tree.as_array().unwrap().iter().map(node).collect();
                    let mut tree_favicons = Vec::new();
                    favicons(tree.as_array().unwrap(), &mut tree_favicons);
                    Value::Array(items(&nodes).iter().map(|item| item_value(item, &tree_favicons)).collect())
                })
                .collect(),
        );
        got.insert(
            "lists".into(),
            cases["lists"]
                .as_array()
                .unwrap()
                .iter()
                .map(|case| {
                    let list: Vec<CoreShareItem> = case["items"].as_array().unwrap().iter().map(item).collect();
                    let (title, icon) = (case["title"].as_str(), case["icon"].as_str());
                    let space = imported_space(title, icon, &[], &list);
                    json!({
                        "nodes": imported_nodes(&list).iter().map(node_value).collect::<Vec<_>>(),
                        "space": [space.title, space.icon, space.pinned.iter().map(node_value).collect::<Vec<_>>()],
                        "folder": node_value(&imported_folder(title, icon, &list)),
                    })
                })
                .collect(),
        );
        got.insert(
            "hex".into(),
            cases["colors"]
                .as_array()
                .unwrap()
                .iter()
                .map(|color| {
                    let channel = |index: usize| color[index].as_f64().unwrap();
                    json!(hex(channel(0), channel(1), channel(2)))
                })
                .collect(),
        );
        got.insert("luminance".into(), strings(&cases["hexes"]).iter().map(|text| json!(luminance(text))).collect());
        got.insert("web".into(), strings(&cases["urls"]).iter().map(|url| json!(is_web_address(url))).collect());
        got.insert("icons".into(), strings(&cases["icons"]).iter().map(|icon| json!(shared_icon(icon))).collect());
        got.insert("ids".into(), strings(&cases["ids"]).iter().map(|id| json!(is_share_id(id))).collect());
        got.insert("linkURLs".into(), strings(&cases["ids"]).iter().map(|id| json!(link_url(id))).collect());
        got.insert("links".into(), strings(&cases["links"]).iter().map(|url| json!(link_id(url))).collect());
        got.insert(
            "dataURLs".into(),
            strings(&cases["pngs"]).iter().map(|png| json!(png_data_url(png.as_bytes()))).collect(),
        );
        got.insert(
            "pngs".into(),
            strings(&cases["dataURLs"])
                .iter()
                .map(|url| json!(png_from_data_url(url).map(|bytes| crate::base64::encode(&bytes))))
                .collect(),
        );
        let mut failures = Vec::new();
        for (key, answers) in expected.as_object().unwrap() {
            let got = got[key].as_array().unwrap();
            assert_eq!(got.len(), answers.as_array().unwrap().len(), "{key}");
            for (index, (left, right)) in got.iter().zip(answers.as_array().unwrap()).enumerate() {
                let same = match (left.as_f64(), right.as_f64()) {
                    (Some(left), Some(right)) => left == right,
                    _ => left == right,
                };
                if !same {
                    failures.push(format!("{key} {index}: {left} != {right}"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} differences:\n{}",
            failures.len(),
            failures.iter().take(15).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}

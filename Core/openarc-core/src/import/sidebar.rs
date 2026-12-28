//! Another browser's Spaces, pinned tabs, folders and Favorites, read from its own files. Each browser's
//! reader fills the same shape.

use crate::bytes::Bytes;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use super::foundation::{self as f};
use super::sources::ImportPlatform;
use super::*;

/// The most colors a Space theme keeps.
pub const MAXIMUM_THEME_COLORS: usize = 3;

/// Folders deeper than this are left out.
const MAXIMUM_DEPTH: usize = 32;

const EMOJI_PREFIX: &str = "emoji:";

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreThemeColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

/// A Space's colors as another browser keeps them. The platform starts from its default theme for the first
/// color and sets what is given.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedTheme {
    pub colors: Vec<CoreThemeColor>,
    pub analogous: bool,
    pub light_backdrop: bool,
    pub mode: Option<crate::space_theme::CoreThemeMode>,
    pub intensity: Option<f64>,
    pub noise: Option<f64>,
    /// `grain`, `sand`, `denim` or `tweed`.
    pub texture: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreImportedSidebarNode {
    /// `title` is the name the user gave the tab; `saved_title` the page's own.
    Tab {
        title: Option<String>,
        saved_title: Option<String>,
        url_string: String,
    },
    Folder {
        title: Option<String>,
        icon: Option<String>,
        children: Vec<CoreImportedSidebarNode>,
    },
}

impl CoreImportedSidebarNode {
    /// Every tab in this node, depth first.
    pub fn tabs(&self) -> Vec<CoreImportedSidebarNode> {
        match self {
            Self::Tab { .. } => vec![self.clone()],
            Self::Folder { children, .. } => children.iter().flat_map(Self::tabs).collect(),
        }
    }
}

fn tabs(nodes: Vec<CoreImportedSidebarNode>) -> Vec<CoreImportedSidebarNode> {
    nodes.iter().flat_map(CoreImportedSidebarNode::tabs).collect()
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedSpace {
    pub title: Option<String>,
    pub icon: Option<String>,
    pub pinned: Vec<CoreImportedSidebarNode>,
    pub theme: Option<CoreImportedTheme>,
    /// The browser's Chromium profile folder for the Space, such as `Profile 2`; `None` for `Default`, or
    /// where the browser keeps no Chromium profiles.
    pub profile_directory: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreImportedSidebar {
    pub spaces: Vec<CoreImportedSpace>,
    pub favorites: Vec<CoreImportedSidebarNode>,
    /// Names the browser gives its Chromium profile folders, where its own files name them better than
    /// Chromium's `Local State` does.
    pub profile_names: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreSidebarImportError {
    #[error("the browser keeps no sidebar files here")]
    Missing,
    #[error("the sidebar files cannot be read")]
    Unreadable,
}

pub type SidebarResult = Result<CoreImportedSidebar, CoreSidebarImportError>;

/// Asks the platform whether it draws a symbol of this name.
#[uniffi::export(with_foreign)]
pub trait CoreImportSymbols: Send + Sync {
    fn symbol_exists(&self, name: String) -> bool;
}

/// Symbols for a reader that only wants names, such as a profile list.
pub struct NoSymbols;

impl CoreImportSymbols for NoSymbols {
    fn symbol_exists(&self, _name: String) -> bool {
        false
    }
}

// MARK: - Shared reading

/// Sidebar formats keep Swift `UUID`s in upper case; some write lower case. Some wrap typed identifiers:
/// `{"rawValue": "…"}`.
pub fn identifier(value: Option<&Value>) -> Option<String> {
    if let Some(text) = f::string(value) {
        return f::trimmed(text).map(|text| f::uppercased(&text));
    }
    f::string(f::object(value).and_then(|object| object.get("rawValue")))
        .and_then(f::trimmed)
        .map(|text| f::uppercased(&text))
}

/// A string value, trimmed, or `None` when empty.
pub fn string(value: Option<&Value>) -> Option<String> {
    f::string(value).and_then(f::trimmed)
}

pub fn emoji_icon(emoji: &str) -> String {
    format!("{EMOJI_PREFIX}{emoji}")
}

/// An emoji comes over as an emoji icon; a plain name as a symbol, which the import checks before using.
pub fn icon(value: Option<&Value>) -> Option<String> {
    let value = string(value)?;
    Some(if f::is_ascii(&value) { value } else { emoji_icon(&value) })
}

/// A tab for a page address the sidebar can open; `None` for anything else.
pub fn tab(url: Option<&Value>, title: Option<&Value>, saved_title: Option<&Value>) -> Option<CoreImportedSidebarNode> {
    let url = string(url)?;
    f::url_scheme(&url)?;
    Some(CoreImportedSidebarNode::Tab { title: string(title), saved_title: string(saved_title), url_string: url })
}

/// `UInt32(text, radix: 16)`: an optional sign, then hex digits; a negative value is refused.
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

/// A theme from colors written as `#RRGGBB`, the first one leading.
pub fn hex_theme(hex_colors: &[Value], intensity: Option<&Value>, noise: Option<&Value>) -> Option<CoreImportedTheme> {
    let colors: Vec<CoreThemeColor> = hex_colors
        .iter()
        .filter_map(|value| {
            let mut hex = string(Some(value))?;
            if hex.starts_with('#') {
                hex.remove(0);
            }
            let count = hex.chars().count();
            if count != 6 && count != 8 {
                return None;
            }
            let prefix: String = hex.chars().take(6).collect();
            let number = hex_number(&prefix)?;
            Some(CoreThemeColor {
                red: f64::from((number >> 16) & 0xFF) / 255.0,
                green: f64::from((number >> 8) & 0xFF) / 255.0,
                blue: f64::from(number & 0xFF) / 255.0,
            })
        })
        .collect();
    if colors.is_empty() {
        return None;
    }
    Some(CoreImportedTheme {
        colors: colors.into_iter().take(MAXIMUM_THEME_COLORS).collect(),
        analogous: false,
        light_backdrop: false,
        mode: None,
        intensity: f::double(intensity).map(|value| value.clamp(0.0, 1.0)),
        noise: f::double(noise).map(|value| value.clamp(0.0, 1.0)),
        texture: None,
    })
}

// MARK: - Folder paths

/// A folder a tab names on its path from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct PathFolder {
    pub id: String,
    pub title: Option<String>,
    pub icon: Option<String>,
}

enum Entry {
    Tab(CoreImportedSidebarNode),
    Folder(String),
}

/// Builds a pinned tree from tabs that each name the folders they sit in, from the top down. A folder takes
/// the place where it first appears.
#[derive(Default)]
pub struct SidebarTree {
    root: Vec<Entry>,
    folders: HashMap<String, (PathFolder, Vec<Entry>)>,
}

impl SidebarTree {
    /// Adds the folders of `path` that are not there yet, keeping empty ones.
    pub fn add_folders(&mut self, path: &[PathFolder]) {
        let mut parent: Option<String> = None;
        for folder in path.iter().take(MAXIMUM_DEPTH) {
            if !self.folders.contains_key(&folder.id) {
                self.folders.insert(folder.id.clone(), (folder.clone(), Vec::new()));
                self.append(Entry::Folder(folder.id.clone()), parent.as_deref());
            }
            parent = Some(folder.id.clone());
        }
    }

    pub fn add(&mut self, tab: CoreImportedSidebarNode, path: &[PathFolder]) {
        let path = &path[..path.len().min(MAXIMUM_DEPTH)];
        self.add_folders(path);
        self.append(Entry::Tab(tab), path.last().map(|folder| folder.id.as_str()));
    }

    fn append(&mut self, entry: Entry, parent: Option<&str>) {
        match parent {
            Some(parent) => {
                if let Some(folder) = self.folders.get_mut(parent) {
                    folder.1.push(entry);
                }
            }
            None => self.root.push(entry),
        }
    }

    pub fn nodes(&self) -> Vec<CoreImportedSidebarNode> {
        self.nodes_of(&self.root, 0)
    }

    fn nodes_of(&self, entries: &[Entry], depth: usize) -> Vec<CoreImportedSidebarNode> {
        if depth >= MAXIMUM_DEPTH {
            return Vec::new();
        }
        entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Tab(node) => Some(node.clone()),
                Entry::Folder(id) => {
                    let (folder, children) = self.folders.get(id)?;
                    Some(CoreImportedSidebarNode::Folder {
                        title: folder.title.clone(),
                        icon: folder.icon.clone(),
                        children: self.nodes_of(children, depth + 1),
                    })
                }
            })
            .collect()
    }
}

/// Walks `parent` links up from a folder, at most `limit` folders, stopping at a cycle or an unknown folder.
pub fn folder_path(
    id: Option<String>,
    limit: usize,
    mut lookup: impl FnMut(&str) -> Option<(PathFolder, Option<String>)>,
) -> Vec<PathFolder> {
    let mut path = Vec::new();
    let mut next = id;
    let mut seen = std::collections::HashSet::new();
    while let Some(id) = next {
        let Some((folder, parent)) = lookup(&id) else { break };
        if !seen.insert(id) || seen.len() > limit {
            break;
        }
        path.insert(0, folder);
        next = parent;
    }
    path
}

// MARK: - Children by item graph

/// Reads nodes from a graph of items that name their children, ignoring cycles and very deep trees.
pub fn children_in_graph(
    items: &HashMap<String, &serde_json::Map<String, Value>>,
    id: &str,
    depth: usize,
    visited: &mut Vec<String>,
    children_of: &dyn Fn(&serde_json::Map<String, Value>) -> Vec<String>,
    node: &mut GraphReader,
) -> Vec<CoreImportedSidebarNode> {
    if depth >= MAXIMUM_DEPTH || visited.iter().any(|seen| seen == id) {
        return Vec::new();
    }
    let Some(item) = items.get(id) else { return Vec::new() };
    visited.push(id.to_owned());
    let mut result = Vec::new();
    for child_id in children_of(item) {
        let Some(child) = items.get(&child_id) else { continue };
        let Some(data) = f::object(child.get("data")) else { continue };
        match node(&child_id, child, data) {
            GraphNode::Skip => {}
            GraphNode::Node(node) => result.push(node),
            GraphNode::Folder { title, icon } => {
                let children = children_in_graph(items, &child_id, depth + 1, visited, children_of, node);
                result.push(CoreImportedSidebarNode::Folder { title, icon, children });
            }
            GraphNode::Flatten => {
                let children = children_in_graph(items, &child_id, depth + 1, visited, children_of, node);
                result.extend(tabs(children));
            }
        }
    }
    visited.pop();
    result
}

/// Reads one child of an item graph: its identity, the item, and the item's `data`.
pub type GraphReader<'a> =
    dyn FnMut(&str, &serde_json::Map<String, Value>, &serde_json::Map<String, Value>) -> GraphNode + 'a;

pub enum GraphNode {
    Skip,
    Node(CoreImportedSidebarNode),
    Folder {
        title: Option<String>,
        icon: Option<String>,
    },
    /// A Split View: its tabs, without its folders.
    Flatten,
}

pub fn flatten_tabs(nodes: Vec<CoreImportedSidebarNode>) -> Vec<CoreImportedSidebarNode> {
    tabs(nodes)
}

// MARK: - Loading

/// The sidebar `source` keeps on this device.
pub fn load(source: CoreImportSource, locations: &CoreImportLocations) -> SidebarResult {
    load_with(source, locations, &NoSymbols)
}

pub fn load_with(
    source: CoreImportSource,
    locations: &CoreImportLocations,
    symbols: &dyn CoreImportSymbols,
) -> SidebarResult {
    if source == CoreImportSource::Zen {
        return super::zen::sidebar(locations, symbols);
    }
    let Some(folder) = source.sidebar_directory(locations) else { return Err(CoreSidebarImportError::Missing) };
    match source {
        CoreImportSource::Arc => super::arc::sidebar(&read(&folder.join("StorableSidebar.json"))?, symbols),
        CoreImportSource::Ardia => {
            let file = folder.join("session.json");
            // The first Linux builds kept only the Chromium data in the config folder.
            let later = Path::new(&locations.home).join(".local/share/ardia-gpui/session.json");
            let file = if f::exists(&file) { file } else { later };
            super::ardia::session(&read(&file)?, ImportPlatform::current() == ImportPlatform::Windows)
        }
        CoreImportSource::Cra => super::cra::cra_sidebar(&read(&folder.join("sidebar.json"))?),
        CoreImportSource::Crest => super::cra::crest_session(&folder.join("ControlPlane/session.sqlite")),
        _ => Err(CoreSidebarImportError::Missing),
    }
}

fn read(path: &Path) -> Result<Vec<u8>, CoreSidebarImportError> {
    f::contents(path).ok_or(CoreSidebarImportError::Missing)
}

// MARK: - Exports

#[uniffi::export(name = "core_import_sidebar")]
pub fn import_sidebar(
    source: CoreImportSource,
    locations: CoreImportLocations,
    symbols: Arc<dyn CoreImportSymbols>,
) -> SidebarResult {
    load_with(source, &locations, symbols.as_ref())
}

#[uniffi::export(name = "core_import_arc_sidebar")]
pub fn import_arc_sidebar(data: Bytes, symbols: Arc<dyn CoreImportSymbols>) -> SidebarResult {
    super::arc::sidebar(&data, symbols.as_ref())
}

#[uniffi::export(name = "core_import_cra_sidebar")]
pub fn import_cra_sidebar(data: Bytes) -> SidebarResult {
    super::cra::cra_sidebar(&data)
}

#[uniffi::export(name = "core_import_crest_session")]
pub fn import_crest_session(path: String) -> SidebarResult {
    super::cra::crest_session(Path::new(&path))
}

#[uniffi::export(name = "core_import_crest_checkpoint")]
pub fn import_crest_checkpoint(data: Bytes) -> SidebarResult {
    super::cra::crest_checkpoint(&data)
}

#[uniffi::export(name = "core_import_zen_session")]
pub fn import_zen_session(data: Bytes, symbols: Arc<dyn CoreImportSymbols>) -> SidebarResult {
    super::zen::zen_session(&data, None, symbols.as_ref())
}

/// A theme from `#RRGGBB` colors, for shared Spaces.
#[uniffi::export(name = "core_import_hex_theme")]
pub fn import_hex_theme(hex_colors: Vec<String>) -> Option<CoreImportedTheme> {
    let values: Vec<Value> = hex_colors.into_iter().map(Value::String).collect();
    hex_theme(&values, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_read_as_uint32_reads_them() {
        let theme =
            hex_theme(&[Value::from("#FF8000"), Value::from("00ff00aa"), Value::from("#12")], None, None).unwrap();
        assert_eq!(theme.colors.len(), 2);
        assert_eq!(theme.colors[0], CoreThemeColor { red: 1.0, green: 128.0 / 255.0, blue: 0.0 });
        assert_eq!(hex_number("+12345"), Some(0x12345));
        assert_eq!(hex_number("-1"), None);
    }

    #[test]
    fn a_tree_places_folders_where_they_first_appear() {
        let folder = |id: &str| PathFolder { id: id.to_owned(), title: Some(id.to_owned()), icon: None };
        let tab =
            |url: &str| CoreImportedSidebarNode::Tab { title: None, saved_title: None, url_string: url.to_owned() };
        let mut tree = SidebarTree::default();
        tree.add(tab("https://a"), &[folder("A")]);
        tree.add(tab("https://b"), &[]);
        tree.add(tab("https://c"), &[folder("A"), folder("B")]);
        let nodes = tree.nodes();
        assert_eq!(nodes.len(), 2);
        let CoreImportedSidebarNode::Folder { children, .. } = &nodes[0] else { panic!() };
        assert_eq!(children.len(), 2);
    }
}

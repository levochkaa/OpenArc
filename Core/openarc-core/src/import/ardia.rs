//! Ardia's Spaces, pinned tabs, folders and Favorites from `session.json` beside its Chromium data.
//!
//! Ardia calls a Space a profile. Several may share one Chromium profile: `dataId` then names the one whose folder they
//! use. Rows (tabs, groups) are a list, or a table by identity in later versions. The reader goes by what the file
//! holds, not by its `version`: a newer file that keeps these parts still reads.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::foundation as f;
use super::sidebar::*;
use crate::space_theme::CoreThemeMode;

/// The Space every Ardia has; its Chromium folder is `Default`.
const FIRST_PROFILE: &str = "default";
/// Folders deeper than this are left out.
const MAXIMUM_DEPTH: usize = 16;

type Object = Map<String, Value>;

/// `windows`: the file is from Ardia for Windows, which names its Chromium folders its own way.
pub fn session(data: &[u8], windows: bool) -> SidebarResult {
    let root = f::parse_json(data).ok_or(CoreSidebarImportError::Unreadable)?;
    let root = root.as_object().ok_or(CoreSidebarImportError::Unreadable)?;
    let profiles = f::object(root.get("profiles")).ok_or(CoreSidebarImportError::Unreadable)?;
    let tabs = in_window_order(rows(root.get("tabs")), &rows(root.get("windows")));
    let groups = rows(root.get("groups"));
    let parked = f::object(root.get("parkedPins"));

    let mut order: Vec<&str> = f::list(root.get("profileOrder")).iter().filter_map(Value::as_str).collect();
    let mut unlisted: Vec<&str> = profiles.keys().map(String::as_str).filter(|id| !order.contains(id)).collect();
    unlisted.sort_unstable();
    order.extend(unlisted);
    let mut seen = HashSet::new();
    order.retain(|id| !id.starts_with("incognito:") && seen.insert(*id));

    let mut sidebar = CoreImportedSidebar::default();
    let mut titles: HashMap<String, Vec<String>> = HashMap::new();
    for id in order {
        let Some(profile) = f::object(profiles.get(id)) else { continue };
        let folder = chromium_folder(f::string(profile.get("dataId")).unwrap_or(id), windows);
        let title = string(profile.get("name"));
        if let Some(title) = &title {
            titles.entry(folder.clone()).or_default().push(title.clone());
        }
        let own = |row: &&Object| f::string(row.get("profileId")) == Some(id);
        let mut pins = Pins::new(groups.iter().copied().filter(own).filter(|group| is_set(group, "pinned")));
        for tab in tabs.iter().copied().filter(own) {
            pins.add(tab, None);
        }
        // Pins of a Space no window shows wait apart from the open tabs.
        if let Some(parked) = f::object(parked.and_then(|parked| parked.get(id))) {
            let groups = rows(parked.get("groups"));
            pins.add_folders(groups.into_iter());
            for tab in rows(parked.get("tabs")) {
                pins.add(tab, f::string(tab.get("groupId")));
            }
        }
        let (pinned, favorites) = pins.finish();
        sidebar.favorites.extend(favorites);
        sidebar.spaces.push(CoreImportedSpace {
            title,
            icon: icon(profile.get("icon")),
            pinned,
            theme: theme(profile.get("theme")),
            profile_directory: Some(folder),
        });
    }
    sidebar.profile_names = titles.into_iter().map(|(folder, titles)| (folder, titles.join(", "))).collect();
    Ok(sidebar)
}

/// The Chromium folder of a Space's data: `Default`, or `Profile <id>`; on Windows `Ardia <id>`, where bytes other than
/// lower case letters, digits and `-` are written in hex.
fn chromium_folder(data: &str, windows: bool) -> String {
    if matches!(data, FIRST_PROFILE | "Default" | "") {
        return "Default".to_owned();
    }
    let name = data.strip_prefix("Profile ").unwrap_or(data);
    if !windows {
        return format!("Profile {name}");
    }
    let escaped = name.bytes().map(|byte| match byte {
        b'a'..=b'z' | b'0'..=b'9' | b'-' => char::from(byte).to_string(),
        byte => format!("_{byte:02x}"),
    });
    format!("Ardia {}", escaped.collect::<String>())
}

/// Rows of a list, or of a table by identity.
fn rows(value: Option<&Value>) -> Vec<&Object> {
    match value {
        Some(Value::Array(rows)) => rows.iter().filter_map(Value::as_object).collect(),
        Some(Value::Object(table)) => table.values().filter_map(Value::as_object).collect(),
        _ => Vec::new(),
    }
}

/// Tabs as the windows' sidebars show them; the list itself is in the order they were made.
fn in_window_order<'a>(mut tabs: Vec<&'a Object>, windows: &[&Object]) -> Vec<&'a Object> {
    let mut place: HashMap<&str, usize> = HashMap::new();
    for id in windows.iter().flat_map(|window| f::list(window.get("tabIds"))).filter_map(Value::as_str) {
        let next = place.len();
        place.entry(id).or_insert(next);
    }
    tabs.sort_by_key(|tab| f::string(tab.get("id")).and_then(|id| place.get(id).copied()).unwrap_or(usize::MAX));
    tabs
}

fn is_set(row: &Object, key: &str) -> bool {
    f::boolean(row.get(key)) == Some(true)
}

/// `symbol:house.fill` names a symbol; anything else is an emoji.
fn icon(value: Option<&Value>) -> Option<String> {
    let text = string(value)?;
    match text.strip_prefix("symbol:") {
        Some(symbol) => Some(symbol.to_owned()),
        None => super::sidebar::icon(value),
    }
}

fn theme(value: Option<&Value>) -> Option<CoreImportedTheme> {
    let theme = f::object(value)?;
    let channel = |color: &Object, key: &str| f::double(color.get(key)).map(|value| value.clamp(0.0, 1.0));
    let colors: Vec<CoreThemeColor> = f::list(theme.get("stops"))
        .iter()
        .filter_map(|stop| {
            let color = f::object(f::object(Some(stop))?.get("color"))?;
            Some(CoreThemeColor { red: channel(color, "r")?, green: channel(color, "g")?, blue: channel(color, "b")? })
        })
        .take(MAXIMUM_THEME_COLORS)
        .collect();
    if colors.is_empty() {
        return None;
    }
    let amount = |key| f::double(theme.get(key)).map(|value| value.clamp(0.0, 1.0));
    Some(CoreImportedTheme {
        colors,
        analogous: false,
        light_backdrop: false,
        mode: match f::string(theme.get("mode")) {
            Some("light") => Some(CoreThemeMode::Light),
            Some("dark") => Some(CoreThemeMode::Dark),
            Some("auto") => Some(CoreThemeMode::Automatic),
            _ => None,
        },
        intensity: amount("intensity"),
        noise: amount("grain"),
        texture: string(theme.get("texture")),
    })
}

/// One Space's pins: rows and the tabs of pinned folders go to the pinned list, tiles to the Favorites.
struct Pins<'a> {
    folders: HashMap<&'a str, &'a Object>,
    folder_order: Vec<&'a str>,
    /// The folder each tab is in; folders name their tabs.
    folder_of: HashMap<&'a str, &'a str>,
    seen: HashSet<String>,
    tree: SidebarTree,
    favorites: Vec<CoreImportedSidebarNode>,
}

impl<'a> Pins<'a> {
    fn new(folders: impl Iterator<Item = &'a Object>) -> Self {
        let mut pins = Self {
            folders: HashMap::new(),
            folder_order: Vec::new(),
            folder_of: HashMap::new(),
            seen: HashSet::new(),
            tree: SidebarTree::default(),
            favorites: Vec::new(),
        };
        pins.add_folders(folders);
        pins
    }

    fn add_folders(&mut self, folders: impl Iterator<Item = &'a Object>) {
        for folder in folders {
            let Some(id) = f::string(folder.get("id")) else { continue };
            if self.folders.insert(id, folder).is_none() {
                self.folder_order.push(id);
            }
            for tab in f::list(folder.get("tabIds")).iter().filter_map(Value::as_str) {
                self.folder_of.insert(tab, id);
            }
        }
    }

    fn path(&self, folder: Option<&str>) -> Vec<PathFolder> {
        folder_path(folder.map(str::to_owned), MAXIMUM_DEPTH, |id| {
            let folder = self.folders.get(id)?;
            Some((
                PathFolder { id: id.to_owned(), title: string(folder.get("name")), icon: icon(folder.get("icon")) },
                f::string(folder.get("parentId")).map(str::to_owned),
            ))
        })
    }

    /// `folder` names a parked tab's folder, which only the tab does.
    fn add(&mut self, tab: &'a Object, folder: Option<&'a str>) {
        let kind = f::object(tab.get("pin")).and_then(|pin| f::string(pin.get("as")));
        let folder = folder
            .or_else(|| self.folder_of.get(f::string(tab.get("id"))?).copied())
            .filter(|folder| self.folders.contains_key(folder));
        if folder.is_none() && !matches!(kind, Some("row" | "tile")) {
            return;
        }
        // A pinned tab returns to its pinned page; `url` is where it was last.
        let pinned_url = tab.get("pinnedUrl").filter(|url| string(Some(url)).is_some());
        let Some(node) = super::sidebar::tab(pinned_url.or(tab.get("url")), tab.get("customTitle"), tab.get("title"))
        else {
            return;
        };
        let CoreImportedSidebarNode::Tab { url_string, .. } = &node else { return };
        if !url_string.starts_with("http://") && !url_string.starts_with("https://") {
            return;
        }
        // Each window that shares its pins with the others has a copy of them.
        let identity = f::string(tab.get("pinKey"))
            .map_or_else(|| format!("{} {url_string}", folder.unwrap_or_default()), str::to_owned);
        if !self.seen.insert(identity) {
            return;
        }
        if kind == Some("tile") && folder.is_none() {
            self.favorites.push(node);
        } else {
            let path = self.path(folder);
            self.tree.add(node, &path);
        }
    }

    fn finish(mut self) -> (Vec<CoreImportedSidebarNode>, Vec<CoreImportedSidebarNode>) {
        for folder in std::mem::take(&mut self.folder_order) {
            let path = self.path(Some(folder));
            self.tree.add_folders(&path);
        }
        (self.tree.nodes(), self.favorites)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(nodes: &[CoreImportedSidebarNode]) -> Vec<String> {
        nodes
            .iter()
            .map(|node| match node {
                CoreImportedSidebarNode::Tab { title, saved_title, url_string } => {
                    format!("{}={url_string}", title.as_deref().or(saved_title.as_deref()).unwrap_or("?"))
                }
                CoreImportedSidebarNode::Folder { title, icon, children } => format!(
                    "{}({})[{}]",
                    title.as_deref().unwrap_or("?"),
                    icon.as_deref().unwrap_or(""),
                    outline(children).join(",")
                ),
            })
            .collect()
    }

    const SESSION: &str = r#"{"version": 11,
        "profiles": {
            "p-2": {"id": "p-2", "name": "Work", "icon": "symbol:briefcase.fill", "dataId": "default"},
            "default": {"id": "default", "name": "Home", "icon": "🏠", "theme": {"mode": "dark", "intensity": 0.5,
                "grain": 0.25, "texture": "sand", "stops": [{"color": {"r": 1, "g": 0.5, "b": 0, "a": 1}, "x": 0.5}]}},
            "p-3": {"id": "p-3", "name": "Side"},
            "incognito:p-3": {"id": "incognito:p-3", "name": "Private"}},
        "profileOrder": ["default", "p-2", "p-3"],
        "windows": [{"id": "w", "tabIds": ["t3", "t1", "t2", "t4", "t5", "t6", "t7"]}],
        "tabs": [
            {"id": "t1", "profileId": "default", "url": "https://a.example/deep", "pinnedUrl": "https://a.example/",
                "title": "A", "pin": {"as": "row"}},
            {"id": "t2", "profileId": "default", "url": "https://b.example/", "title": "B", "customTitle": "Mine",
                "pin": null},
            {"id": "t3", "profileId": "default", "url": "https://c.example/", "title": "C", "pin": {"as": "tile"}},
            {"id": "t4", "profileId": "default", "url": "https://open.example/", "title": "Open", "pin": null},
            {"id": "t5", "profileId": "p-2", "url": "https://d.example/", "title": "D", "pin": {"as": "row"},
                "pinKey": "k"},
            {"id": "t6", "profileId": "p-2", "url": "https://d.example/", "title": "D", "pin": {"as": "row"},
                "pinKey": "k"},
            {"id": "t7", "profileId": "p-2", "url": "ardia://settings", "title": "Settings", "pin": {"as": "row"}}],
        "groups": [
            {"id": "g1", "profileId": "default", "name": "Outer", "icon": "🎨", "pinned": true, "tabIds": []},
            {"id": "g2", "profileId": "default", "name": "Inner", "parentId": "g1", "pinned": true, "tabIds": ["t2"]},
            {"id": "g3", "profileId": "default", "name": "Loose", "pinned": false, "tabIds": ["t4"]}],
        "parkedPins": {"p-3": {"tabs": [{"id": "x", "groupId": "pg", "url": "https://e.example/", "title": "E"}],
            "groups": [{"id": "pg", "name": "Parked"}]}}}"#;

    #[test]
    fn spaces_bring_their_pins_folders_and_theme() {
        let sidebar = session(SESSION.as_bytes(), false).unwrap();
        let spaces: Vec<_> = sidebar
            .spaces
            .iter()
            .map(|space| {
                (space.title.as_deref().unwrap(), space.icon.as_deref(), space.profile_directory.as_deref().unwrap())
            })
            .collect();
        assert_eq!(
            spaces,
            [
                ("Home", Some("emoji:🏠"), "Default"),
                ("Work", Some("briefcase.fill"), "Default"),
                ("Side", None, "Profile p-3"),
            ]
        );
        assert_eq!(
            outline(&sidebar.spaces[0].pinned),
            ["A=https://a.example/", "Outer(emoji:🎨)[Inner()[Mine=https://b.example/]]"]
        );
        assert_eq!(outline(&sidebar.spaces[1].pinned), ["D=https://d.example/"]);
        assert_eq!(outline(&sidebar.spaces[2].pinned), ["Parked()[E=https://e.example/]"]);
        assert_eq!(outline(&sidebar.favorites), ["C=https://c.example/"]);
        let theme = sidebar.spaces[0].theme.clone().unwrap();
        assert_eq!(theme.colors, [CoreThemeColor { red: 1.0, green: 0.5, blue: 0.0 }]);
        assert_eq!((theme.mode, theme.intensity, theme.noise), (Some(CoreThemeMode::Dark), Some(0.5), Some(0.25)));
        assert_eq!(theme.texture.as_deref(), Some("sand"));
        assert_eq!(sidebar.profile_names["Default"], "Home, Work");
    }

    /// Later versions may write rows as tables by identity.
    #[test]
    fn rows_kept_as_tables_read_the_same() {
        let mut root: Value = serde_json::from_str(SESSION).unwrap();
        for key in ["tabs", "groups", "windows"] {
            let Value::Array(rows) = root[key].take() else { panic!() };
            root[key] =
                Value::Object(rows.into_iter().map(|row| (row["id"].as_str().unwrap().to_owned(), row)).collect());
        }
        root["version"] = 13.into();
        let table = session(root.to_string().as_bytes(), false).unwrap();
        assert_eq!(table, session(SESSION.as_bytes(), false).unwrap());
    }

    #[test]
    fn chromium_folders_are_named_as_each_system_does() {
        for (data, elsewhere, windows) in [
            ("default", "Default", "Default"),
            ("p-3", "Profile p-3", "Ardia p-3"),
            ("Work", "Profile Work", "Ardia _57ork"),
        ] {
            assert_eq!((chromium_folder(data, false), chromium_folder(data, true)), (elsewhere.into(), windows.into()));
        }
    }

    #[test]
    fn a_file_without_spaces_says_so() {
        for data in ["", "[]", "{}", r#"{"profiles": []}"#] {
            assert_eq!(session(data.as_bytes(), false), Err(CoreSidebarImportError::Unreadable), "{data}");
        }
    }
}

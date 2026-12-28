//! Pinned tabs of browsers without Spaces, and the workspaces of those that have them (Vivaldi, Opera, Floorp), from the
//! windows a profile had open; for Dia, from its own database ([`super::dia`]), and for
//! Orion, from its tab groups ([`super::orion`]).
//!
//! A tab in a workspace comes with it, pinned or not: the browser keeps it there until the person closes it. Of the
//! other open tabs only pinned ones do.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::Value;

use super::chromium_session::{self, Dialect, VIVALDI_EXTRA};
use super::foundation as f;
use super::sealed::ChromiumKeys;
use super::sidebar::*;
use super::{CoreImportEngine, CoreImportSource};

/// What one profile's windows hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileTabs {
    pub spaces: Vec<CoreImportedSpace>,
    /// Pinned tabs outside any workspace.
    pub pinned: Vec<CoreImportedSidebarNode>,
    pub favorites: Vec<CoreImportedSidebarNode>,
}

impl ProfileTabs {
    pub fn is_empty(&self) -> bool {
        self.spaces.is_empty() && self.pinned.is_empty() && self.favorites.is_empty()
    }
}

/// The workspaces and pinned tabs of the profile in `directory`. Spaces name no profile folder.
pub fn profile_tabs(source: CoreImportSource, directory: &Path, keys: Option<&ChromiumKeys>) -> ProfileTabs {
    let (workspaces, tabs) = match source.engine() {
        _ if source == CoreImportSource::Dia => return super::dia::profile_tabs(directory, keys),
        CoreImportEngine::Chromium => chromium_tabs(source, directory, keys),
        CoreImportEngine::Firefox => firefox_tabs(source, directory),
        CoreImportEngine::Orion => return super::orion::profile_tabs(directory),
        CoreImportEngine::Safari => return ProfileTabs::default(),
    };
    let mut strips: HashMap<&str, Strip> = HashMap::new();
    let mut pinned = Strip::default();
    let tabs: Vec<(Option<&Workspace>, OpenTab)> = tabs
        .into_iter()
        .map(|tab| {
            let id = tab.workspace.as_deref();
            (id.and_then(|id| workspaces.iter().find(|workspace| workspace.id == id)), tab)
        })
        .filter(|(workspace, tab)| (workspace.is_some() || tab.pinned) && is_page(&tab.url))
        .collect();
    let untitled = tabs.iter().filter(|(_, tab)| tab.page_title.is_empty()).map(|(_, tab)| tab.url.as_str()).collect();
    let titles = history_titles(source, directory, untitled);
    for (workspace, mut tab) in tabs {
        if let Some(title) = titles.get(&tab.url) {
            tab.page_title.clone_from(title);
        }
        match workspace {
            Some(workspace) => strips.entry(&workspace.id).or_default(),
            None => &mut pinned,
        }
        .add(tab);
    }
    let spaces = workspaces
        .iter()
        .filter_map(|workspace| {
            Some(CoreImportedSpace {
                title: workspace.title.clone(),
                icon: workspace.icon.clone(),
                pinned: strips.remove(workspace.id.as_str())?.tree.nodes(),
                theme: None,
                profile_directory: None,
            })
        })
        .collect();
    ProfileTabs { spaces, pinned: pinned.tree.nodes(), favorites: Vec::new() }
}

/// One sidebar of several profiles' tabs, each with its profile's name and folder key, and apart from it the pinned rows
/// of the `main` profile, which has no workspace for them. Another profile's get a Space of the profile's name, its
/// favorites first: the Favorites of a window are the main profile's.
pub fn joined(
    profiles: Vec<(String, String, ProfileTabs)>,
    main: &str,
) -> (CoreImportedSidebar, Vec<CoreImportedSidebarNode>) {
    let mut sidebar = CoreImportedSidebar::default();
    let mut rows = Vec::new();
    for (name, folder, tabs) in profiles {
        let of_profile =
            |space: CoreImportedSpace| CoreImportedSpace { profile_directory: Some(folder.clone()), ..space };
        if folder == main {
            rows.extend(tabs.pinned);
            sidebar.favorites.extend(tabs.favorites);
        } else {
            let pinned: Vec<_> = tabs.favorites.into_iter().chain(tabs.pinned).collect();
            if !pinned.is_empty() {
                let space =
                    CoreImportedSpace { title: Some(name), icon: None, pinned, theme: None, profile_directory: None };
                sidebar.spaces.push(of_profile(space));
            }
        }
        sidebar.spaces.extend(tabs.spaces.into_iter().map(of_profile));
    }
    (sidebar, rows)
}

/// Whether the profile's windows read only with the browser's key.
pub fn need_key(source: CoreImportSource, directory: &Path) -> bool {
    match source {
        CoreImportSource::Dia => super::dia::needs_key(directory),
        _ => source.engine() == CoreImportEngine::Chromium && chromium_session::needs_key(directory),
    }
}

fn is_page(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Titles the profile's history has for `urls`: a session file may hold a page from before its title came.
fn history_titles(source: CoreImportSource, directory: &Path, urls: Vec<&str>) -> HashMap<String, String> {
    if urls.is_empty() {
        return HashMap::new();
    }
    let (file, query) = match source.engine() {
        CoreImportEngine::Firefox => ("places.sqlite", "SELECT title FROM moz_places WHERE url = ?1"),
        _ => ("History", "SELECT title FROM urls WHERE url = ?1"),
    };
    f::read_copy(&directory.join(file), |db| {
        let mut statement = db.prepare(query)?;
        let mut titles = HashMap::new();
        for url in urls {
            if let Ok(Some(title)) = statement.query_row([url], |row| row.get::<_, Option<String>>(0)) {
                titles.insert(url.to_owned(), title);
            }
        }
        Ok(titles)
    })
    .unwrap_or_default()
}

/// Tabs in the order of their strip, each address once; a tab of a named group is in a folder of that name.
#[derive(Default)]
struct Strip {
    tree: SidebarTree,
    seen: HashSet<String>,
}

impl Strip {
    fn add(&mut self, tab: OpenTab) {
        if !self.seen.insert(tab.url.clone()) {
            return;
        }
        let folder = tab
            .group
            .and_then(|(id, title)| Some(PathFolder { id, title: Some(f::trimmed(&title)?), icon: None }))
            .map_or_else(Vec::new, |folder| vec![folder]);
        let saved_title = f::trimmed(&tab.page_title);
        self.tree.add(CoreImportedSidebarNode::Tab { title: tab.title, saved_title, url_string: tab.url }, &folder);
    }
}

#[derive(Default)]
struct OpenTab {
    url: String,
    /// The name the person gave the tab.
    title: Option<String>,
    page_title: String,
    pinned: bool,
    workspace: Option<String>,
    /// The identity and title of the tab's group.
    group: Option<(String, String)>,
}

struct Workspace {
    id: String,
    title: Option<String>,
    icon: Option<String>,
}

// MARK: - Chromium

fn chromium_tabs(
    source: CoreImportSource,
    directory: &Path,
    keys: Option<&ChromiumKeys>,
) -> (Vec<Workspace>, Vec<OpenTab>) {
    let preferences = f::contents(&directory.join("Preferences")).as_deref().and_then(f::parse_json);
    let preferences = preferences.as_ref();
    let session = chromium_session::session(directory, Dialect::of(source), keys).unwrap_or_default();
    if session.tabs.is_empty() {
        // With no window left open, Chromium keeps the pinned tabs apart.
        let tabs = f::list(preferences.and_then(|preferences| preferences.get("pinned_tabs")))
            .iter()
            .filter_map(|tab| Some(OpenTab { url: string(tab.get("url"))?, pinned: true, ..OpenTab::default() }))
            .collect();
        return (Vec::new(), tabs);
    }
    let vivaldi = source == CoreImportSource::Vivaldi;
    let opera = matches!(source, CoreImportSource::Opera | CoreImportSource::OperaGx);
    let workspaces = match source {
        _ if vivaldi => vivaldi_workspaces(preferences),
        _ if opera => opera_workspaces(preferences),
        _ => Vec::new(),
    };
    // Vivaldi's own data of each tab; any tab of a stack may name it.
    let extras: Vec<Option<Value>> = session
        .tabs
        .iter()
        .map(|tab| tab.extra.get(VIVALDI_EXTRA).and_then(|text| f::parse_json(text.as_bytes())))
        .collect();
    let value = |extra: &Option<Value>, key: &str| string(extra.as_ref().and_then(|extra| extra.get(key)));
    let stacks: HashMap<String, String> =
        extras.iter().filter_map(|extra| Some((value(extra, "group")?, value(extra, "fixedGroupTitle")?))).collect();
    let tabs = session
        .tabs
        .into_iter()
        .zip(&extras)
        .map(|(mut tab, extra)| OpenTab {
            title: value(extra, "fixedTitle"),
            workspace: if vivaldi {
                number_id(extra.as_ref().and_then(|extra| extra.get("workspaceId")))
            } else {
                tab.extra.remove("workspaces_state").filter(|_| opera)
            },
            group: match (value(extra, "group"), tab.group) {
                (Some(stack), _) => stacks.get(&stack).map(|title| (stack, title.clone())),
                (None, Some(group)) => {
                    session.groups.get(&group).map(|title| (format!("{:x}-{:x}", group.0, group.1), title.clone()))
                }
                (None, None) => None,
            },
            url: tab.url,
            page_title: tab.title,
            pinned: tab.pinned,
        })
        .collect();
    (workspaces, tabs)
}

/// Vivaldi writes a workspace's number whole in its settings and as `1.79847979125e+12` in a tab.
fn number_id(value: Option<&Value>) -> Option<String> {
    let number = f::double(value)?;
    (number > 0.0).then(|| format!("{number:.0}"))
}

fn vivaldi_workspaces(preferences: Option<&Value>) -> Vec<Workspace> {
    let list = preferences.and_then(|preferences| preferences.pointer("/vivaldi/workspaces/list"));
    f::list(list)
        .iter()
        .filter_map(|space| {
            // Its icons are drawings of its own; an emoji comes over.
            let icon = string(space.get("emoji")).map(|emoji| emoji_icon(&emoji));
            Some(Workspace { id: number_id(space.get("id"))?, title: string(space.get("name")), icon })
        })
        .collect()
}

/// Opera's workspaces without the first, where every tab is until the person makes others: its tabs come as any
/// browser's do, unless it was given a name of its own.
fn opera_workspaces(preferences: Option<&Value>) -> Vec<Workspace> {
    let Some(config) = preferences.and_then(|preferences| preferences.pointer("/ui/workspaces/config")) else {
        return Vec::new();
    };
    let names = f::object(config.get("names"));
    let mut order: Vec<String> = f::list(config.get("order")).iter().filter_map(|id| string(Some(id))).collect();
    let mut unlisted: Vec<String> = names
        .into_iter()
        .chain(f::object(config.get("id")))
        .flat_map(|table| table.keys().cloned())
        .filter(|id| !order.contains(id))
        .collect();
    unlisted.sort_by_key(|id| (id.parse::<u32>().unwrap_or(u32::MAX), id.clone()));
    unlisted.dedup();
    order.extend(unlisted);
    order
        .into_iter()
        .filter_map(|id| {
            let title = string(names.and_then(|names| names.get(&id)));
            if id == "0" && title.as_ref().is_none_or(|title| title.contains('1')) {
                return None;
            }
            let emoji = string(config.pointer(&format!("/emoji_icons/{id}"))).and_then(|code| emoji_of_codes(&code));
            let icon = emoji.map(|emoji| emoji_icon(&emoji)).or_else(|| {
                let name = string(config.pointer(&format!("/icons/{id}")))?;
                opera_symbol(name.trim_end_matches("-icon")).map(str::to_owned)
            });
            Some(Workspace { id, title, icon })
        })
        .collect()
}

/// `1f468-200d-1f4bb` as the emoji it names.
fn emoji_of_codes(codes: &str) -> Option<String> {
    let characters: Option<String> =
        codes.split('-').map(|code| u32::from_str_radix(code, 16).ok().and_then(char::from_u32)).collect();
    characters.filter(|text| !text.is_empty() && !text.is_ascii())
}

fn opera_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "bike" => "bicycle",
        "car" => "car.fill",
        "crown" => "crown.fill",
        "day" => "sun.max.fill",
        "doc" => "doc.fill",
        "food" => "fork.knife",
        "gaming" => "gamecontroller.fill",
        "gift" => "gift.fill",
        "heart" => "heart.fill",
        "home" => "house.fill",
        "hourglass" => "hourglass",
        "leaf" => "leaf.fill",
        "list" => "list.bullet",
        "music" => "music.note",
        "night" => "moon.fill",
        "reading" => "book.fill",
        "shopping" => "cart.fill",
        "star" => "star.fill",
        "travel" => "airplane",
        "work" => "briefcase.fill",
        _ => return None,
    })
}

// MARK: - Firefox

/// The windows Firefox and its forks save: whole after quitting, and every few seconds while running.
const FIREFOX_SESSIONS: [&str; 4] = [
    "sessionstore.jsonlz4",
    "sessionstore-backups/recovery.jsonlz4",
    "sessionstore-backups/recovery.baklz4",
    "sessionstore-backups/previous.jsonlz4",
];

fn firefox_tabs(source: CoreImportSource, directory: &Path) -> (Vec<Workspace>, Vec<OpenTab>) {
    let mut files: Vec<_> = FIREFOX_SESSIONS
        .iter()
        .filter_map(|name| {
            let file = directory.join(name);
            Some((f::modification_date(&file)?, file))
        })
        .collect();
    files.sort_by(|left, right| right.0.total_cmp(&left.0));
    let session = files.into_iter().find_map(|(_, file)| {
        let data = super::zen::decompress_mozlz4(&f::contents(&file)?)?;
        f::parse_json(&data).filter(|session| session.get("windows").is_some_and(Value::is_array))
    });
    let mut tabs = Vec::new();
    for window in f::list(session.as_ref().and_then(|session| session.get("windows"))) {
        let groups: HashMap<&str, &str> = f::list(window.get("groups"))
            .iter()
            .filter_map(|group| Some((f::string(group.get("id"))?, f::string(group.get("name"))?)))
            .collect();
        for tab in f::list(window.get("tabs")) {
            let entries = f::list(tab.get("entries"));
            let shown = f::int(tab.get("index")).and_then(|index| usize::try_from(index - 1).ok());
            let Some(entry) = shown.and_then(|index| entries.get(index)).or_else(|| entries.last()) else { continue };
            tabs.push(OpenTab {
                url: string(entry.get("url")).unwrap_or_default(),
                title: None,
                page_title: string(entry.get("title")).unwrap_or_default(),
                pinned: f::boolean(tab.get("pinned")) == Some(true),
                workspace: string(tab.get("floorpWorkspaceId")),
                group: string(tab.get("groupId")).and_then(|id| {
                    let title = (*groups.get(id.as_str())?).to_owned();
                    Some((id, title))
                }),
            });
        }
    }
    (if source == CoreImportSource::Floorp { floorp_workspaces(directory) } else { Vec::new() }, tabs)
}

/// Floorp's workspaces without the first, where every tab is until the person makes others: its tabs come as any
/// browser's do, unless it was given a name of its own.
fn floorp_workspaces(directory: &Path) -> Vec<Workspace> {
    let preferences = f::contents(&directory.join("prefs.js")).unwrap_or_default();
    let preferences = String::from_utf8_lossy(&preferences);
    let store = preferences.lines().find_map(|line| {
        let value = line.strip_prefix("user_pref(\"floorp.workspaces.v4.store\", ")?.strip_suffix(");")?;
        f::parse_json(serde_json::from_str::<String>(value).ok()?.as_bytes())
    });
    let Some(store) = store else { return Vec::new() };
    let first = string(store.get("defaultID"));
    let mut spaces: Vec<Workspace> = f::list(store.get("data"))
        .iter()
        .filter_map(|entry| {
            let entry = entry.as_array()?;
            let (id, space) = (string(entry.first())?, entry.get(1)?);
            let title = string(space.get("name"));
            if first.as_ref() == Some(&id) && title.as_ref().is_none_or(|title| title.contains("(0)")) {
                return None;
            }
            let icon = f::string(space.get("icon")).and_then(floorp_symbol).map(str::to_owned);
            Some(Workspace { id, title, icon })
        })
        .collect();
    let order: Vec<&str> = f::list(store.get("order")).iter().filter_map(Value::as_str).collect();
    spaces.sort_by_key(|space| order.iter().position(|id| *id == space.id).unwrap_or(usize::MAX));
    spaces
}

fn floorp_symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "article" | "notes" => "doc.text.fill",
        "book" => "book.fill",
        "briefcase" => "briefcase.fill",
        "cart" => "cart.fill",
        "chat" => "bubble.left.fill",
        "circle" => "circle.fill",
        "code" => "chevron.left.forwardslash.chevron.right",
        "compass" => "safari.fill",
        "dollar" => "dollarsign.circle.fill",
        "food" => "fork.knife",
        "game" => "gamecontroller.fill",
        "gear" => "gearshape.fill",
        "gift" => "gift.fill",
        "key" => "key.fill",
        "lightning" => "bolt.fill",
        "love" => "heart.fill",
        "moon" => "moon.fill",
        "music" => "music.note",
        "network" => "network",
        "paint" => "paintpalette.fill",
        "pet" => "pawprint.fill",
        "photo" => "photo.fill",
        "pin" => "pin.fill",
        "smartphone" => "iphone",
        "star" => "star.fill",
        "tree" => "tree.fill",
        "user" => "person.fill",
        "vacation" => "airplane",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::chromium_session::fixture::{Folder, SessionFile, text};
    use super::*;

    fn outline(nodes: &[CoreImportedSidebarNode]) -> Vec<String> {
        nodes
            .iter()
            .map(|node| match node {
                CoreImportedSidebarNode::Tab { title, saved_title, url_string } => {
                    format!("{}={url_string}", title.as_deref().or(saved_title.as_deref()).unwrap_or("?"))
                }
                CoreImportedSidebarNode::Folder { title, children, .. } => {
                    format!("{}[{}]", title.as_deref().unwrap_or("?"), outline(children).join(","))
                }
            })
            .collect()
    }

    fn spaces(tabs: &ProfileTabs) -> Vec<(Option<&str>, Option<&str>, Vec<String>)> {
        tabs.spaces
            .iter()
            .map(|space| (space.title.as_deref(), space.icon.as_deref(), outline(&space.pinned)))
            .collect()
    }

    #[test]
    fn a_browser_without_workspaces_brings_its_pinned_tabs() {
        let home = Folder::new("tabs-chrome");
        let file = SessionFile::new()
            .tab(1, 0, "https://a.example/", "A")
            .tab(2, 1, "https://b.example/", "")
            .tab(3, 2, "https://open.example/", "Open")
            .tab(4, 3, "chrome://settings/", "Settings")
            .tab(5, 4, "https://a.example/", "A again")
            .ints(12, &[1, 1])
            .ints(12, &[2, 1])
            .ints(12, &[4, 1])
            .ints(12, &[5, 1])
            .ints(255, &[]);
        home.write("Sessions/Session_13442000000000001", file.data(None));
        let history = rusqlite::Connection::open(home.0.join("History")).unwrap();
        history
            .execute_batch(
                "CREATE TABLE urls (url TEXT, title TEXT);
                 INSERT INTO urls VALUES ('https://b.example/', 'B from history');",
            )
            .unwrap();
        drop(history);
        let tabs = profile_tabs(CoreImportSource::Chrome, &home.0, None);
        assert_eq!(outline(&tabs.pinned), ["A=https://a.example/", "B from history=https://b.example/"]);
        assert!(tabs.spaces.is_empty());
    }

    #[test]
    fn pinned_tabs_kept_apart_come_when_no_window_is_open() {
        let home = Folder::new("tabs-closed");
        home.write("Preferences", r#"{"pinned_tabs": [{"url": "https://a.example/"}, {"app_id": "x"}]}"#);
        let tabs = profile_tabs(CoreImportSource::Brave, &home.0, None);
        assert_eq!(outline(&tabs.pinned), ["?=https://a.example/"]);
    }

    #[test]
    fn vivaldi_workspaces_bring_every_tab_and_named_stack() {
        let home = Folder::new("tabs-vivaldi");
        home.write(
            "Preferences",
            r#"{"vivaldi": {"workspaces": {"list": [
                {"id": 1798479791250, "name": "Work", "emoji": "💼", "icon": "<svg/>"},
                {"id": 1798479791251, "name": "Empty"}]}}}"#,
        );
        let work = |rest: &str| vec![text(&format!(r#"{{"workspaceId": 1.79847979125e+12{rest}}}"#))];
        let file = SessionFile::new()
            .tab(1, 0, "https://pin.example/", "Pin")
            .tab(2, 1, "https://open.example/", "Open")
            .tab(3, 2, "https://a.example/", "A")
            .tab(4, 3, "https://b.example/", "B")
            .tab(5, 4, "https://c.example/", "C")
            .ints(12, &[1, 1])
            .pickle(21, 3, &work(r#", "fixedTitle": "Mine""#))
            .pickle(21, 4, &work(r#", "group": "g", "fixedGroupTitle": "Stack""#))
            .pickle(21, 5, &work(r#", "group": "g""#))
            .ints(255, &[]);
        home.write("Sessions/Session_13442000000000001", file.data(None));
        let tabs = profile_tabs(CoreImportSource::Vivaldi, &home.0, None);
        let rows =
            vec!["Mine=https://a.example/".to_owned(), "Stack[B=https://b.example/,C=https://c.example/]".into()];
        assert_eq!(spaces(&tabs), [(Some("Work"), Some("emoji:💼"), rows)]);
        assert_eq!(outline(&tabs.pinned), ["Pin=https://pin.example/"]);
    }

    #[test]
    fn opera_workspaces_come_and_the_first_one_only_when_named() {
        let home = Folder::new("tabs-opera");
        let config = |first: &str| {
            format!(
                r#"{{"ui": {{"workspaces": {{"config": {{"order": ["2", "0"],
                    "names": {{"0": "{first}", "1": "Work", "2": "Reading"}},
                    "icons": {{"0": "home-icon", "1": "work-icon"}},
                    "emoji_icons": {{"0": null, "1": "", "2": "1f4da"}}}}}}}}}}"#
            )
        };
        let place = |id: &str| vec![text("workspaces_state"), text(id)];
        let file = SessionFile::new()
            .tab(1, 0, "https://pin.example/", "Pin")
            .tab(2, 1, "https://open.example/", "Open")
            .tab(3, 2, "https://a.example/", "A")
            .tab(4, 3, "https://b.example/", "B")
            .ints(12, &[1, 1])
            .pickle(255, 1, &place("0"))
            .pickle(255, 2, &place("0"))
            .pickle(255, 3, &place("1"))
            .pickle(255, 4, &place("2"))
            .ints(252, &[]);
        home.write("Sessions/Session_13442000000000001", file.data(None));
        home.write("Preferences", config("Workspace 1"));
        let tabs = profile_tabs(CoreImportSource::Opera, &home.0, None);
        assert_eq!(
            spaces(&tabs),
            [
                (Some("Reading"), Some("emoji:📚"), vec!["B=https://b.example/".to_owned()]),
                (Some("Work"), Some("briefcase.fill"), vec!["A=https://a.example/".to_owned()]),
            ]
        );
        assert_eq!(outline(&tabs.pinned), ["Pin=https://pin.example/"]);
        home.write("Preferences", config("Home"));
        let tabs = profile_tabs(CoreImportSource::OperaGx, &home.0, None);
        assert_eq!(spaces(&tabs)[1].0, Some("Home"));
        assert_eq!(spaces(&tabs)[1].2, ["Pin=https://pin.example/", "Open=https://open.example/"]);
        assert!(tabs.pinned.is_empty());
    }

    #[test]
    fn firefox_brings_pinned_tabs_and_floorp_its_workspaces() {
        let home = Folder::new("tabs-floorp");
        let session = r#"{"windows": [{"groups": [{"id": "g", "name": "Inner"}], "tabs": [
            {"pinned": true, "index": 2, "floorpWorkspaceId": "one", "entries": [
                {"url": "https://old.example/"}, {"url": "https://a.example/", "title": "A"}]},
            {"index": 1, "floorpWorkspaceId": "one", "entries": [{"url": "https://open.example/", "title": "Open"}]},
            {"index": 1, "floorpWorkspaceId": "two", "groupId": "g", "entries": [
                {"url": "https://b.example/", "title": "B"}]},
            {"index": 1, "floorpWorkspaceId": "two", "entries": [{"url": "about:home"}]}]}]}"#;
        home.write("sessionstore.jsonlz4", super::super::zen::encode_mozlz4_uncompressed(session.as_bytes()));
        let store = r#"{"defaultID": "one", "order": ["one", "two"], "data": [
            ["one", {"name": "New Workspace (0)", "icon": null}], ["two", {"name": "Work", "icon": "briefcase"}]]}"#;
        let line = serde_json::to_string(store).unwrap();
        home.write("prefs.js", format!("// Settings\nuser_pref(\"floorp.workspaces.v4.store\", {line});\n"));
        let tabs = profile_tabs(CoreImportSource::Floorp, &home.0, None);
        let rows = vec!["Inner[B=https://b.example/]".to_owned()];
        assert_eq!(spaces(&tabs), [(Some("Work"), Some("briefcase.fill"), rows)]);
        assert_eq!(outline(&tabs.pinned), ["A=https://a.example/"]);
        // Firefox itself has no workspaces.
        let tabs = profile_tabs(CoreImportSource::Firefox, &home.0, None);
        assert_eq!((tabs.spaces.len(), outline(&tabs.pinned)), (0, vec!["A=https://a.example/".to_owned()]));
    }

    #[test]
    fn several_profiles_make_one_sidebar() {
        let tab = |url: &str| CoreImportedSidebarNode::Tab { title: None, saved_title: None, url_string: url.into() };
        let work = CoreImportedSpace {
            title: Some("Work".into()),
            icon: None,
            pinned: vec![tab("https://work.example/")],
            theme: None,
            profile_directory: None,
        };
        let tabs = |name: &str| ProfileTabs {
            spaces: vec![work.clone()],
            pinned: vec![tab(&format!("https://{name}.example/pin"))],
            favorites: vec![tab(&format!("https://{name}.example/favorite"))],
        };
        let empty = ("Empty".to_owned(), "Profile 2".to_owned(), ProfileTabs::default());
        let profiles = vec![
            ("Me".into(), "Default".into(), tabs("me")),
            ("Client".into(), "Profile 1".into(), tabs("client")),
            empty,
        ];
        let (sidebar, rows) = joined(profiles, "Default");
        assert_eq!(rows, [tab("https://me.example/pin")]);
        assert_eq!(sidebar.favorites, [tab("https://me.example/favorite")]);
        let spaces: Vec<_> = sidebar
            .spaces
            .iter()
            .map(|space| (space.title.as_deref().unwrap(), space.profile_directory.as_deref().unwrap()))
            .collect();
        assert_eq!(spaces, [("Work", "Default"), ("Client", "Profile 1"), ("Work", "Profile 1")]);
        assert_eq!(
            sidebar.spaces[1].pinned,
            [tab("https://client.example/favorite"), tab("https://client.example/pin")]
        );
    }
}

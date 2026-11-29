//! Moving tabs to a row index of a section: the index APIs (Move Tab, scripting, drops given as an index)
//! address the flat rows of a section. The window's tabs run Favorites first, then each Space's pinned rows
//! and temporary tabs in Space order, then tabs of unknown Spaces. A tab that moves within its own section
//! counts its old row; several tabs move only into pinned rows, together, in window order.

use crate::fasthash::FastMap;
use crate::pinned_url::pinned_url_after_move;
use crate::session_restore::CoreFolderPlace;
use crate::sync::model::CoreTabPlacement;
use crate::sync::text::{canonical, same};
use crate::tab_selection::Listed;

/// What a move reads of the window besides its tabs.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabMoveContext {
    /// Spaces in window order.
    pub space_ids: Vec<String>,
    pub folders: Vec<CoreFolderPlace>,
    pub selected_space_id: Option<String>,
    /// The window shows Favorites.
    pub supports_app_tabs: bool,
    pub app_tab_capacity: u32,
}

/// Where tabs go.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabMoveRequest {
    pub tab_ids: Vec<String>,
    pub placement: CoreTabPlacement,
    /// The row index in the section, or among the folder's tabs.
    pub section_index: i64,
    pub target_space_id: Option<String>,
    pub target_folder_id: Option<String>,
}

/// A moved tab's new place.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMovedTab {
    /// Its place in the list.
    pub position: u32,
    /// Its places in the new order: one, or more when the window lists a Space twice. A tab of an unknown
    /// Space also keeps its old row there.
    pub slots: Vec<u32>,
    pub placement: CoreTabPlacement,
    pub space_id: String,
    pub pinned_url: Option<String>,
    pub pinned_folder_id: Option<String>,
}

/// The window's tabs after a move.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTabMove {
    /// The list's places in their new order.
    pub order: Vec<u32>,
    pub moved: Vec<CoreMovedTab>,
    /// The tabs differ from before, in order or in a moved tab.
    pub changed: bool,
}

/// Rows at or above this stand for the moved tabs, by their index in the moved list.
const MOVED: usize = usize::MAX / 2;

struct Window<'a> {
    tabs: &'a [Listed],
    context: &'a CoreTabMoveContext,
}

impl Window<'_> {
    fn is_app_allowed(&self, placement: CoreTabPlacement) -> bool {
        self.context.supports_app_tabs || placement != CoreTabPlacement::App
    }

    fn app_tabs(&self) -> Vec<usize> {
        if !self.context.supports_app_tabs {
            return Vec::new();
        }
        (0..self.tabs.len()).filter(|&at| self.tabs[at].tab.placement == CoreTabPlacement::App).collect()
    }

    /// A section's rows: Favorites wherever they are, else the Space's tabs of that placement.
    fn section(&self, placement: CoreTabPlacement, space: Option<&str>) -> Vec<usize> {
        if placement == CoreTabPlacement::App {
            return self.app_tabs();
        }
        (0..self.tabs.len())
            .filter(|&at| {
                let tab = &self.tabs[at].tab;
                tab.placement == placement && space.is_some_and(|space| same(&tab.space_id, space))
            })
            .collect()
    }

    fn has_space(&self, id: &str) -> bool {
        self.context.space_ids.iter().any(|space| same(space, id))
    }

    fn can_move(&self, at: usize, placement: CoreTabPlacement) -> bool {
        can_move_tab(
            self.tabs[at].tab.placement,
            placement,
            self.context.supports_app_tabs,
            u32::try_from(self.app_tabs().len()).unwrap_or(u32::MAX),
            self.context.app_tab_capacity,
        )
    }

    /// Each Space's rows of `placement`, without the moving tabs.
    fn by_space(&self, placement: CoreTabPlacement, moving: &dyn Fn(usize) -> bool) -> FastMap<String, Vec<usize>> {
        let mut result = FastMap::default();
        for space in &self.context.space_ids {
            let rows = self.section(placement, Some(space)).into_iter().filter(|&at| !moving(at)).collect();
            result.insert(canonical(space).into_owned(), rows);
        }
        result
    }

    fn target_folder(&self, id: Option<&str>) -> Option<Option<&CoreFolderPlace>> {
        match id {
            None => Some(None),
            Some(id) => self.context.folders.iter().find(|folder| same(&folder.id, id)).map(Some),
        }
    }

    /// Favorites, each Space's pinned rows and temporary tabs, then tabs of unknown Spaces.
    fn assemble(
        &self,
        app: Vec<usize>,
        pinned: &FastMap<String, Vec<usize>>,
        temporary: &FastMap<String, Vec<usize>>,
    ) -> Vec<usize> {
        let mut order = app;
        for space in &self.context.space_ids {
            let key = canonical(space);
            order.extend(pinned.get(key.as_ref()).into_iter().flatten());
            order.extend(temporary.get(key.as_ref()).into_iter().flatten());
        }
        order.extend((0..self.tabs.len()).filter(|&at| {
            let tab = &self.tabs[at].tab;
            !self.has_space(&tab.space_id) && tab.placement != CoreTabPlacement::App
        }));
        order
    }

    fn moved(&self, at: usize, placement: CoreTabPlacement, space: &str, folder: Option<&str>) -> CoreMovedTab {
        let listed = &self.tabs[at];
        CoreMovedTab {
            position: place(at),
            slots: Vec::new(),
            placement,
            space_id: if placement == CoreTabPlacement::App { listed.tab.space_id.clone() } else { space.to_owned() },
            pinned_url: pinned_url_after_move(
                listed.tab.placement,
                listed.pinned_url.clone(),
                listed.url.clone(),
                placement,
            ),
            pinned_folder_id: folder.map(str::to_owned),
        }
    }

    fn result(&self, order: Vec<usize>, mut moved: Vec<CoreMovedTab>) -> CoreTabMove {
        let mut places = Vec::with_capacity(order.len());
        for (slot, row) in order.into_iter().enumerate() {
            if row >= MOVED {
                let tab = &mut moved[row - MOVED];
                tab.slots.push(place(slot));
                places.push(tab.position);
            } else {
                places.push(place(row));
            }
        }
        let reordered =
            places.len() != self.tabs.len() || places.iter().enumerate().any(|(index, &row)| index != row as usize);
        // A moved tab bound for a Space the window does not list never lands.
        let edited = moved.iter().filter(|tab| !tab.slots.is_empty()).any(|tab| {
            let old = &self.tabs[tab.position as usize];
            old.tab.placement != tab.placement
                || !same(&old.tab.space_id, &tab.space_id)
                || !crate::sync::text::same_option(old.pinned_url.as_deref(), tab.pinned_url.as_deref())
                || !crate::sync::text::same_option(old.tab.pinned_folder_id.as_deref(), tab.pinned_folder_id.as_deref())
        });
        CoreTabMove { order: places, moved, changed: reordered || edited }
    }
}

fn place(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// Whether a tab may go to `to`: Favorites only where the window shows them, and a new Favorite only while
/// fewer than `capacity` are there.
#[uniffi::export(name = "core_can_move_tab")]
pub fn can_move_tab(
    from: CoreTabPlacement,
    to: CoreTabPlacement,
    supports_app_tabs: bool,
    app_tab_count: u32,
    capacity: u32,
) -> bool {
    if !supports_app_tabs && to == CoreTabPlacement::App {
        return false;
    }
    to != CoreTabPlacement::App || from == CoreTabPlacement::App || app_tab_count < capacity
}

/// The row a section index names, after the moving tab's old row when it moves within the section.
fn adjusted_index(requested: i64, within: bool, source: Option<usize>, count: usize) -> usize {
    let mut index = requested.max(0);
    if within && source.is_some_and(|source| (source as i64) < index) {
        index -= 1;
    }
    usize::try_from(index.max(0)).unwrap_or(usize::MAX).min(count)
}

/// The row of the folder's `requested`-th tab among pinned rows, or after its last tab; the section's end
/// when the folder holds none.
fn folder_child_index(requested: i64, rows: &[usize], tabs: &[Listed], folder: &str) -> usize {
    let children: Vec<usize> = (0..rows.len())
        .filter(|&index| tabs[rows[index]].tab.pinned_folder_id.as_deref().is_some_and(|id| same(id, folder)))
        .collect();
    let Some(&last) = children.last() else {
        return rows.len();
    };
    let child = usize::try_from(requested.max(0)).unwrap_or(usize::MAX).min(children.len());
    children.get(child).copied().unwrap_or(last + 1)
}

fn move_one(window: &Window, request: &CoreTabMoveRequest) -> Option<CoreTabMove> {
    let placement = request.placement;
    if !window.is_app_allowed(placement) {
        return None;
    }
    let id = request.tab_ids.first()?;
    let at = window.tabs.iter().position(|listed| same(&listed.tab.id, id))?;
    let tab = &window.tabs[at].tab;
    let selected = window.context.selected_space_id.as_deref();
    if request.target_space_id.is_none()
        && tab.placement != CoreTabPlacement::App
        && !selected.is_some_and(|selected| same(&tab.space_id, selected))
    {
        return None;
    }
    let folder = window.target_folder(request.target_folder_id.as_deref())?;
    let resolved = folder
        .map(|folder| folder.space_id.as_str())
        .or(request.target_space_id.as_deref())
        .or(selected)
        .unwrap_or(&tab.space_id)
        .to_owned();
    if !(placement == CoreTabPlacement::App || window.has_space(&resolved))
        || (folder.is_some() && placement != CoreTabPlacement::SpacePinned)
        || !window.can_move(at, placement)
    {
        return None;
    }
    let within = tab.placement == placement && (placement == CoreTabPlacement::App || same(&tab.space_id, &resolved));
    let source_section =
        window.section(tab.placement, (tab.placement != CoreTabPlacement::App).then_some(tab.space_id.as_str()));
    let source = source_section.iter().position(|&row| same(&window.tabs[row].tab.id, id));
    let moving = |row: usize| same(&window.tabs[row].tab.id, id);
    let mut app: Vec<usize> = window.app_tabs().into_iter().filter(|&row| !moving(row)).collect();
    let mut pinned = window.by_space(CoreTabPlacement::SpacePinned, &moving);
    let mut temporary = window.by_space(CoreTabPlacement::Temporary, &moving);
    let folder_id =
        (placement == CoreTabPlacement::SpacePinned).then_some(request.target_folder_id.as_deref()).flatten();
    let moved = window.moved(at, placement, &resolved, folder_id);
    let key = canonical(&resolved).into_owned();
    match placement {
        CoreTabPlacement::App => {
            let index = adjusted_index(request.section_index, within, source, app.len());
            app.insert(index, MOVED);
        }
        CoreTabPlacement::SpacePinned => {
            let mut rows = pinned.remove(&key).unwrap_or_default();
            let index = match request.target_folder_id.as_deref() {
                Some(folder) => folder_child_index(request.section_index, &rows, window.tabs, folder),
                None => adjusted_index(request.section_index, within, source, rows.len()),
            };
            rows.insert(index, MOVED);
            pinned.insert(key, rows);
        }
        CoreTabPlacement::Temporary => {
            let mut rows = temporary.remove(&key).unwrap_or_default();
            let index = adjusted_index(request.section_index, within, source, rows.len());
            rows.insert(index, MOVED);
            temporary.insert(key, rows);
        }
    }
    Some(window.result(window.assemble(app, &pinned, &temporary), vec![moved]))
}

fn move_several(window: &Window, request: &CoreTabMoveRequest) -> Option<CoreTabMove> {
    if request.placement != CoreTabPlacement::SpacePinned {
        return None;
    }
    let ids: Vec<String> = {
        let mut unique: Vec<String> = Vec::new();
        for id in &request.tab_ids {
            if !unique.iter().any(|known| same(known, id)) {
                unique.push(id.clone());
            }
        }
        unique
    };
    let moving = |row: usize| ids.iter().any(|id| same(id, &window.tabs[row].tab.id));
    let moving_rows: Vec<usize> = (0..window.tabs.len()).filter(|&row| moving(row)).collect();
    if moving_rows.len() != ids.len() || moving_rows.len() <= 1 {
        return None;
    }
    let selected = window.context.selected_space_id.as_deref();
    if request.target_space_id.is_none()
        && moving_rows.iter().any(|&row| {
            let tab = &window.tabs[row].tab;
            tab.placement != CoreTabPlacement::App && !selected.is_some_and(|selected| same(&tab.space_id, selected))
        })
    {
        return None;
    }
    let folder = window.target_folder(request.target_folder_id.as_deref())?;
    let resolved = folder
        .map(|folder| folder.space_id.as_str())
        .or(request.target_space_id.as_deref())
        .or(selected)
        .unwrap_or(&window.tabs[moving_rows[0]].tab.space_id)
        .to_owned();
    if !window.has_space(&resolved)
        || !moving_rows.iter().all(|&row| window.can_move(row, CoreTabPlacement::SpacePinned))
    {
        return None;
    }
    let within = moving_rows.iter().all(|&row| {
        let tab = &window.tabs[row].tab;
        tab.placement == CoreTabPlacement::SpacePinned && same(&tab.space_id, &resolved)
    });
    let removed_before = if within {
        window
            .section(CoreTabPlacement::SpacePinned, Some(&resolved))
            .iter()
            .enumerate()
            .filter(|&(index, &row)| moving(row) && (index as i64) < request.section_index)
            .count()
    } else {
        0
    };
    let mut pinned = window.by_space(CoreTabPlacement::SpacePinned, &moving);
    let key = canonical(&resolved).into_owned();
    let mut rows = pinned.remove(&key).unwrap_or_default();
    let index = match request.target_folder_id.as_deref() {
        Some(folder) => folder_child_index(request.section_index, &rows, window.tabs, folder),
        None => usize::try_from((request.section_index - removed_before as i64).max(0))
            .unwrap_or(usize::MAX)
            .min(rows.len()),
    };
    let moved: Vec<CoreMovedTab> = moving_rows
        .iter()
        .map(|&row| window.moved(row, CoreTabPlacement::SpacePinned, &resolved, request.target_folder_id.as_deref()))
        .collect();
    rows.splice(index..index, (0..moving_rows.len()).map(|index| MOVED + index));
    pinned.insert(key, rows);
    let temporary = window.by_space(CoreTabPlacement::Temporary, &moving);
    let app: Vec<usize> = window.app_tabs().into_iter().filter(|&row| !moving(row)).collect();
    Some(window.result(window.assemble(app, &pinned, &temporary), moved))
}

/// The tabs after the selected Space's `tab_ids` move into the new folder `folder_id` among its pinned rows:
/// they go, pinned rows first, where the first of them was pinned, or after the pinned rows. `None` without a
/// selected Space or when none of them is in it.
pub(crate) fn grouping_into_folder(
    tabs: &[Listed],
    context: &CoreTabMoveContext,
    tab_ids: &[String],
    folder_id: &str,
) -> Option<CoreTabMove> {
    let window = Window { tabs, context };
    let space = context.selected_space_id.as_deref()?;
    let selected = |row: usize| tab_ids.iter().any(|id| same(id, &tabs[row].tab.id));
    let pinned_rows = window.section(CoreTabPlacement::SpacePinned, Some(space));
    let ordered: Vec<usize> = pinned_rows
        .iter()
        .chain(&window.section(CoreTabPlacement::Temporary, Some(space)))
        .copied()
        .filter(|&row| selected(row))
        .collect();
    if ordered.is_empty() {
        return None;
    }
    let mut rows: Vec<usize> = pinned_rows.iter().copied().filter(|&row| !selected(row)).collect();
    let first = pinned_rows.iter().position(|&row| selected(row)).unwrap_or(rows.len());
    let moved: Vec<CoreMovedTab> = ordered
        .iter()
        .map(|&row| {
            let listed = &tabs[row];
            CoreMovedTab {
                position: place(row),
                slots: Vec::new(),
                placement: CoreTabPlacement::SpacePinned,
                space_id: space.to_owned(),
                pinned_url: crate::pinned_url::effective_pinned_url(
                    CoreTabPlacement::SpacePinned,
                    listed.pinned_url.clone(),
                    listed.url.clone(),
                ),
                pinned_folder_id: Some(folder_id.to_owned()),
            }
        })
        .collect();
    let at = first.min(rows.len());
    rows.splice(at..at, (0..ordered.len()).map(|index| MOVED + index));
    // Other Spaces keep every pinned row; temporary tabs of that ID leave every Space.
    let mut pinned = window.by_space(CoreTabPlacement::SpacePinned, &|_| false);
    pinned.insert(canonical(space).into_owned(), rows);
    let temporary = window.by_space(CoreTabPlacement::Temporary, &selected);
    Some(window.result(window.assemble(window.app_tabs(), &pinned, &temporary), moved))
}

/// The tabs after moving `request.tab_ids` to a row index; `None` when the move is not allowed. One tab
/// moves to any section; several move only into pinned rows.
pub(crate) fn tab_move(
    tabs: &[Listed],
    context: &CoreTabMoveContext,
    request: &CoreTabMoveRequest,
) -> Option<CoreTabMove> {
    let window = Window { tabs, context };
    if request.tab_ids.len() == 1 { move_one(&window, request) } else { move_several(&window, request) }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;
    use crate::split_view::CoreSplitTab;
    use crate::tab_selection::CoreListedTab;

    fn text(value: &Value) -> String {
        value.as_str().unwrap().to_owned()
    }

    fn placement(name: &str) -> CoreTabPlacement {
        match name {
            "app" => CoreTabPlacement::App,
            "spacePinned" => CoreTabPlacement::SpacePinned,
            _ => CoreTabPlacement::Temporary,
        }
    }

    fn placement_name(placement: CoreTabPlacement) -> &'static str {
        match placement {
            CoreTabPlacement::App => "app",
            CoreTabPlacement::SpacePinned => "spacePinned",
            CoreTabPlacement::Temporary => "temporary",
        }
    }

    /// The Swift model's tabs after index moves in made-up windows (`tests/fixtures/tab-move-cases.json.gz`).
    #[test]
    fn moves_match_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab-move-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let tabs: Vec<Listed> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| {
                    Box::new(CoreListedTab {
                        tab: CoreSplitTab {
                            id: text(&tab["id"]),
                            sync_id: text(&tab["id"]),
                            space_id: text(&tab["space"]),
                            placement: placement(tab["placement"].as_str().unwrap()),
                            pinned_folder_id: tab["folder"].as_str().map(str::to_owned),
                        },
                        ready: true,
                        last_activity: 0.0,
                        url: text(&tab["url"]),
                        pinned_url: tab["pinned"].as_str().map(str::to_owned),
                    })
                })
                .collect();
            let context = CoreTabMoveContext {
                space_ids: case["spaces"].as_array().unwrap().iter().map(text).collect(),
                folders: case["folders"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|folder| CoreFolderPlace {
                        id: text(&folder["id"]),
                        space_id: text(&folder["space"]),
                        parent_folder_id: None,
                    })
                    .collect(),
                selected_space_id: case["selectedSpace"].as_str().map(str::to_owned),
                supports_app_tabs: case["supportsApp"].as_bool().unwrap(),
                app_tab_capacity: 8,
            };
            for (index, (request, answer)) in
                case["requests"].as_array().unwrap().iter().zip(want.as_array().unwrap()).enumerate()
            {
                let ids: Vec<String> = answer["ids"].as_array().unwrap().iter().map(text).collect();
                if !tabs.iter().any(|listed| ids.iter().any(|id| same(id, &listed.tab.id))) {
                    continue;
                }
                let request = CoreTabMoveRequest {
                    tab_ids: ids,
                    placement: placement(request["placement"].as_str().unwrap()),
                    section_index: request["index"].as_i64().unwrap(),
                    target_space_id: request["space"].as_str().map(str::to_owned),
                    target_folder_id: request["folder"].as_str().map(str::to_owned),
                };
                let got = tab_move(&tabs, &context, &request).map(|result| {
                    let mut rows: Vec<Value> = result
                        .order
                        .iter()
                        .map(|&at| {
                            let listed = &tabs[at as usize];
                            json!({
                                "id": listed.tab.id, "space": listed.tab.space_id, "url": listed.url,
                                "pinned": listed.pinned_url, "placement": placement_name(listed.tab.placement),
                                "folder": listed.tab.pinned_folder_id,
                            })
                        })
                        .collect();
                    for moved in &result.moved {
                        for &slot in &moved.slots {
                            let row = &mut rows[slot as usize];
                            row["space"] = json!(moved.space_id);
                            row["pinned"] = json!(moved.pinned_url);
                            row["placement"] = json!(placement_name(moved.placement));
                            row["folder"] = json!(moved.pinned_folder_id);
                        }
                    }
                    json!({"tabs": rows, "changed": result.changed})
                });
                let got = got.unwrap_or(Value::Null);
                if got != answer["result"] {
                    failures.push(format!("case {number} request {index}: {got} != {}", answer["result"]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(10)].join("\n")
        );
    }

    /// The Swift model's tabs and pinned root rows after New Folder from tabs
    /// (`tests/fixtures/folder-grouping-cases.json.gz`).
    #[test]
    fn folder_groupings_match_the_swift_model() {
        use crate::sidebar::{CoreSidebarItem, roots_with_new_folder};
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/folder-grouping-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let tabs: Vec<Listed> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| {
                    Box::new(CoreListedTab {
                        tab: CoreSplitTab {
                            id: text(&tab["id"]),
                            sync_id: text(&tab["id"]),
                            space_id: text(&tab["space"]),
                            placement: placement(tab["placement"].as_str().unwrap()),
                            pinned_folder_id: tab["folder"].as_str().map(str::to_owned),
                        },
                        ready: true,
                        last_activity: 0.0,
                        url: text(&tab["url"]),
                        pinned_url: tab["pinned"].as_str().map(str::to_owned),
                    })
                })
                .collect();
            let context = CoreTabMoveContext {
                space_ids: case["spaces"].as_array().unwrap().iter().map(text).collect(),
                folders: Vec::new(),
                selected_space_id: case["selectedSpace"].as_str().map(str::to_owned),
                supports_app_tabs: case["supportsApp"].as_bool().unwrap(),
                app_tab_capacity: 8,
            };
            let selected: Vec<String> = want["selected"].as_array().unwrap().iter().map(text).collect();
            let grouped = grouping_into_folder(&tabs, &context, &selected, "NEW").map_or(Value::Null, |result| {
                let mut rows: Vec<Value> = result
                    .order
                    .iter()
                    .map(|&at| {
                        let listed = &tabs[at as usize];
                        json!({
                            "id": listed.tab.id, "space": listed.tab.space_id, "url": listed.url,
                            "pinned": listed.pinned_url, "placement": placement_name(listed.tab.placement),
                            "folder": listed.tab.pinned_folder_id,
                        })
                    })
                    .collect();
                for moved in &result.moved {
                    for &slot in &moved.slots {
                        let row = &mut rows[slot as usize];
                        row["space"] = json!(moved.space_id);
                        row["pinned"] = json!(moved.pinned_url);
                        row["placement"] = json!(placement_name(moved.placement));
                        row["folder"] = json!(moved.pinned_folder_id);
                    }
                }
                json!({"tabs": rows, "changed": result.changed})
            });
            if grouped != want["grouped"] {
                failures.push(format!("case {number} grouped: {grouped} != {}", want["grouped"]));
            }
            let roots: Vec<CoreSidebarItem> = case["roots"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| match item["tab"].as_str() {
                    Some(id) => CoreSidebarItem::Tab { id: id.to_owned() },
                    None => CoreSidebarItem::Folder { id: text(&item["folder"]) },
                })
                .collect();
            let new_roots: Vec<Value> = roots_with_new_folder(&roots, &selected, "NEW".to_owned(), |folder| {
                case["folderTabs"][folder].as_array().map(|ids| ids.iter().map(text).collect()).unwrap_or_default()
            })
            .into_iter()
            .map(|item| match item {
                CoreSidebarItem::Tab { id } => json!({"tab": id}),
                CoreSidebarItem::Folder { id } => json!({"folder": id}),
            })
            .collect();
            if Value::from(new_roots.clone()) != want["roots"] {
                failures.push(format!("case {number} roots: {} != {}", Value::from(new_roots), want["roots"]));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(10)].join("\n")
        );
    }

    /// The Swift model's answer for every placement pair, Favorites count and window kind
    /// (`tests/fixtures/can-move-tab-cases.json.gz`).
    #[test]
    fn can_move_matches_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/can-move-tab-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let cases: Value = serde_json::from_str(&compressed).unwrap();
        for case in cases.as_array().unwrap() {
            let got = can_move_tab(
                placement(case["from"].as_str().unwrap()),
                placement(case["to"].as_str().unwrap()),
                case["supports"].as_bool().unwrap(),
                u32::try_from(case["count"].as_u64().unwrap()).unwrap(),
                8,
            );
            assert_eq!(got, case["result"].as_bool().unwrap(), "{case}");
        }
    }
}

//! Zen Browser Spaces, pinned tabs, folders and Essentials from `zen-sessions.jsonlz4` (and legacy
//! `zen_workspaces` / `zen_pins` tables in `places.sqlite`).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::{Map, Value};

use super::foundation::{self as f};
use super::sidebar::*;
use super::*;

const MOZLZ4_MAGIC: &[u8; 8] = b"mozLz40\0";
const MAX_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;

/// Reads Spaces, pinned tabs, folders and Essentials across every Zen profile in `locations`.
pub fn sidebar(locations: &CoreImportLocations, symbols: &dyn CoreImportSymbols) -> SidebarResult {
    let profiles = CoreImportSource::Zen.import_profiles(locations);
    if profiles.is_empty() {
        return Err(CoreSidebarImportError::Missing);
    }

    let mut combined = CoreImportedSidebar::default();
    let mut seen_favorites = HashSet::new();
    let mut found_any = false;
    let mut had_unreadable = false;

    for profile in profiles {
        let dir = Path::new(&profile.directory);
        let folder_name = dir.file_name().map(|name| name.to_string_lossy().into_owned());
        let session_file = dir.join("zen-sessions.jsonlz4");

        let parsed = if f::exists(&session_file) {
            match f::contents(&session_file) {
                Some(bytes) => zen_session(&bytes, folder_name.as_deref(), symbols),
                None => Err(CoreSidebarImportError::Unreadable),
            }
        } else {
            legacy_places_sidebar(dir, folder_name.as_deref(), symbols)
        };

        match parsed {
            Ok(part) => {
                found_any = true;
                combined.spaces.extend(part.spaces);
                for favorite in part.favorites {
                    if let CoreImportedSidebarNode::Tab { ref url_string, .. } = favorite
                        && !seen_favorites.insert(url_string.clone())
                    {
                        continue;
                    }
                    combined.favorites.push(favorite);
                }
            }
            Err(CoreSidebarImportError::Missing) => {}
            Err(CoreSidebarImportError::Unreadable) => had_unreadable = true,
        }
    }

    if found_any {
        Ok(combined)
    } else if had_unreadable {
        Err(CoreSidebarImportError::Unreadable)
    } else {
        Err(CoreSidebarImportError::Missing)
    }
}

/// Parses one `zen-sessions.jsonlz4` file (or its uncompressed JSON bytes).
pub fn zen_session(data: &[u8], profile_directory: Option<&str>, symbols: &dyn CoreImportSymbols) -> SidebarResult {
    let json_bytes = if data.starts_with(MOZLZ4_MAGIC) {
        decompress_mozlz4(data).ok_or(CoreSidebarImportError::Unreadable)?
    } else {
        data.to_vec()
    };
    let root = f::parse_json(&json_bytes).ok_or(CoreSidebarImportError::Unreadable)?;
    let root = root.as_object().ok_or(CoreSidebarImportError::Unreadable)?;

    let raw_spaces = f::list(root.get("spaces"));
    let raw_folders = f::list(root.get("folders"));
    let raw_tabs = f::list(root.get("tabs"));

    struct SpaceState {
        title: Option<String>,
        icon: Option<String>,
        theme: Option<CoreImportedTheme>,
        tree: SidebarTree,
    }

    let mut spaces = Vec::new();
    let mut space_index: HashMap<String, usize> = HashMap::new();
    for value in raw_spaces {
        let Some(obj) = value.as_object() else { continue };
        let Some(uuid) = string(obj.get("uuid")) else { continue };
        let index = spaces.len();
        space_index.insert(uuid, index);
        spaces.push(SpaceState {
            title: string(obj.get("name")),
            icon: zen_icon(obj.get("icon"), symbols),
            theme: zen_theme(obj.get("theme")),
            tree: SidebarTree::default(),
        });
    }

    struct FolderInfo {
        id: String,
        title: Option<String>,
        icon: Option<String>,
        parent_id: Option<String>,
        workspace_id: Option<String>,
        is_split: bool,
    }

    let mut folders: HashMap<String, FolderInfo> = HashMap::new();
    let mut folder_order = Vec::new();
    for value in raw_folders {
        let Some(obj) = value.as_object() else { continue };
        let Some(id) = string(obj.get("id")) else { continue };
        let is_split = f::boolean(obj.get("splitViewGroup")).unwrap_or(false);
        folder_order.push(id.clone());
        folders.insert(
            id.clone(),
            FolderInfo {
                id,
                title: string(obj.get("name")),
                icon: zen_icon(obj.get("userIcon"), symbols),
                parent_id: string(obj.get("parentId")),
                workspace_id: string(obj.get("workspaceId")),
                is_split,
            },
        );
    }

    let resolve_folder_path = |group_id: Option<String>| -> (Vec<PathFolder>, Option<String>) {
        let mut path = Vec::new();
        let mut workspace_hint = None;
        let mut next = group_id;
        let mut seen = HashSet::new();
        while let Some(id) = next {
            if !seen.insert(id.clone()) || seen.len() > 32 {
                break;
            }
            let Some(info) = folders.get(&id) else { break };
            if workspace_hint.is_none() {
                workspace_hint = info.workspace_id.clone();
            }
            if !info.is_split {
                path.insert(0, PathFolder { id: info.id.clone(), title: info.title.clone(), icon: info.icon.clone() });
            }
            next = info.parent_id.clone();
        }
        (path, workspace_hint)
    };

    // Keep empty pinned folders in their Space too.
    for id in &folder_order {
        let Some(info) = folders.get(id) else { continue };
        if info.is_split {
            continue;
        }
        let (path, workspace_hint) = resolve_folder_path(Some(id.clone()));
        if path.is_empty() {
            continue;
        }
        if let Some(target) = workspace_hint.as_deref().and_then(|uuid| space_index.get(uuid)).copied() {
            spaces[target].tree.add_folders(&path);
        }
    }

    let mut favorites = Vec::new();
    let mut seen_favorites = HashSet::new();

    for value in raw_tabs {
        let Some(obj) = value.as_object() else { continue };
        if f::boolean(obj.get("zenIsEmpty")).unwrap_or(false) {
            continue;
        }
        let is_essential = f::boolean(obj.get("zenEssential")).unwrap_or(false);
        let is_pinned = f::boolean(obj.get("pinned")).unwrap_or(false);
        if !is_essential && !is_pinned {
            continue;
        }
        let Some(node) = zen_tab(obj) else { continue };
        if is_essential {
            if let CoreImportedSidebarNode::Tab { ref url_string, .. } = node
                && seen_favorites.insert(url_string.clone())
            {
                favorites.push(node);
            }
            continue;
        }

        let group_id = string(obj.get("groupId"));
        let (path, folder_workspace) = resolve_folder_path(group_id);
        let target = string(obj.get("zenWorkspace"))
            .or(folder_workspace)
            .and_then(|uuid| space_index.get(&uuid).copied())
            .or_else(|| (!spaces.is_empty()).then_some(0));
        if let Some(target) = target {
            spaces[target].tree.add(node, &path);
        }
    }

    let imported_spaces = spaces
        .into_iter()
        .map(|space| CoreImportedSpace {
            title: space.title,
            icon: space.icon,
            pinned: space.tree.nodes(),
            theme: space.theme,
            profile_directory: profile_directory.map(str::to_owned),
        })
        .collect();

    Ok(CoreImportedSidebar { spaces: imported_spaces, favorites, profile_names: HashMap::new() })
}

/// Fallback for older Zen profiles that stored workspaces and pins in `places.sqlite`.
fn legacy_places_sidebar(
    profile_directory: &Path,
    profile_folder: Option<&str>,
    symbols: &dyn CoreImportSymbols,
) -> SidebarResult {
    let places = profile_directory.join("places.sqlite");
    if !f::exists(&places) {
        return Err(CoreSidebarImportError::Missing);
    }
    let result = f::read_copy(&places, |db| {
        if !f::table_exists(db, "zen_workspaces")? {
            return Ok(None);
        }
        let ws_cols: HashSet<String> = f::columns(db, "zen_workspaces")?.into_iter().collect();
        let has_position = ws_cols.contains("position");
        let order = if has_position { "ORDER BY position ASC" } else { "" };
        let icon_col = if ws_cols.contains("icon") { "icon" } else { "NULL AS icon" };
        let mut statement = db.prepare(&format!("SELECT uuid, name, {icon_col} FROM zen_workspaces {order}"))?;
        let mut rows = statement.query([])?;

        struct LegacySpace {
            title: Option<String>,
            icon: Option<String>,
            tree: SidebarTree,
        }

        let mut spaces = Vec::new();
        let mut space_index = HashMap::new();
        while let Some(row) = rows.next()? {
            let Some(uuid) = f::text(row, "uuid").and_then(|s| f::trimmed(&s)) else { continue };
            let index = spaces.len();
            space_index.insert(uuid, index);
            let icon = f::text(row, "icon").and_then(|s| zen_icon_str(&s, symbols));
            spaces.push(LegacySpace {
                title: f::text(row, "name").and_then(|s| f::trimmed(&s)),
                icon,
                tree: SidebarTree::default(),
            });
        }

        let mut favorites = Vec::new();
        let mut seen_favorites = HashSet::new();
        if f::table_exists(db, "zen_pins")? {
            let pin_cols: HashSet<String> = f::columns(db, "zen_pins")?.into_iter().collect();
            let pin_order = if pin_cols.contains("position") { "ORDER BY position ASC" } else { "" };
            let is_essential = if pin_cols.contains("is_essential") { "is_essential" } else { "0 AS is_essential" };
            let is_group = if pin_cols.contains("is_group") { "is_group" } else { "0 AS is_group" };
            let parent_uuid = if pin_cols.contains("parent_uuid") { "parent_uuid" } else { "NULL AS parent_uuid" };
            let folder_icon = if pin_cols.contains("folder_icon") { "folder_icon" } else { "NULL AS folder_icon" };
            let mut stmt = db.prepare(&format!(
                "SELECT uuid, title, url, workspace_uuid, {is_essential}, {is_group}, {parent_uuid}, {folder_icon}
                 FROM zen_pins {pin_order}"
            ))?;
            let mut pin_rows = stmt.query([])?;
            struct PinRow {
                uuid: String,
                title: Option<String>,
                url: Option<String>,
                workspace_uuid: Option<String>,
                is_essential: bool,
                is_group: bool,
                parent_uuid: Option<String>,
            }
            let mut pins = Vec::new();
            let mut groups: HashMap<String, (PathFolder, Option<String>)> = HashMap::new();
            while let Some(row) = pin_rows.next()? {
                let uuid = f::text(row, "uuid").and_then(|s| f::trimmed(&s)).unwrap_or_default();
                let title = f::text(row, "title").and_then(|s| f::trimmed(&s));
                let url = f::text(row, "url").and_then(|s| f::trimmed(&s));
                let workspace_uuid = f::text(row, "workspace_uuid").and_then(|s| f::trimmed(&s));
                let is_essential = f::flag(row, "is_essential").unwrap_or(false);
                let is_group = f::flag(row, "is_group").unwrap_or(false);
                let parent_uuid = f::text(row, "parent_uuid").and_then(|s| f::trimmed(&s));
                let folder_icon = f::text(row, "folder_icon").and_then(|s| zen_icon_str(&s, symbols));
                if is_group && !uuid.is_empty() {
                    groups.insert(
                        uuid.clone(),
                        (PathFolder { id: uuid.clone(), title: title.clone(), icon: folder_icon }, parent_uuid.clone()),
                    );
                }
                pins.push(PinRow { uuid, title, url, workspace_uuid, is_essential, is_group, parent_uuid });
            }

            for pin in pins {
                if pin.is_group {
                    let path = folder_path(Some(pin.uuid), 32, |id| groups.get(id).cloned());
                    if let Some(target) = pin.workspace_uuid.as_deref().and_then(|u| space_index.get(u)).copied() {
                        spaces[target].tree.add_folders(&path);
                    }
                    continue;
                }
                let Some(url) = pin.url.filter(|u| is_web_url(u)) else { continue };
                let node =
                    CoreImportedSidebarNode::Tab { title: None, saved_title: pin.title, url_string: url.clone() };
                if pin.is_essential {
                    if seen_favorites.insert(url) {
                        favorites.push(node);
                    }
                    continue;
                }
                let path = folder_path(pin.parent_uuid, 32, |id| groups.get(id).cloned());
                let target = pin
                    .workspace_uuid
                    .as_deref()
                    .and_then(|u| space_index.get(u))
                    .copied()
                    .or_else(|| (!spaces.is_empty()).then_some(0));
                if let Some(target) = target {
                    spaces[target].tree.add(node, &path);
                }
            }
        }

        let imported_spaces = spaces
            .into_iter()
            .map(|space| CoreImportedSpace {
                title: space.title,
                icon: space.icon,
                pinned: space.tree.nodes(),
                theme: None,
                profile_directory: profile_folder.map(str::to_owned),
            })
            .collect();
        Ok(Some(CoreImportedSidebar { spaces: imported_spaces, favorites, profile_names: HashMap::new() }))
    });

    match result {
        Some(Some(sidebar)) => Ok(sidebar),
        _ => Err(CoreSidebarImportError::Missing),
    }
}

fn zen_tab(obj: &Map<String, Value>) -> Option<CoreImportedSidebarNode> {
    let initial = f::object(obj.get("_zenPinnedInitialState")).and_then(|state| f::object(state.get("entry")));
    let entries = f::list(obj.get("entries"));
    let active_entry = if entries.is_empty() {
        None
    } else {
        let index = f::int(obj.get("index")).and_then(|i| usize::try_from(i.saturating_sub(1)).ok());
        index.and_then(|i| entries.get(i)).or_else(|| entries.last()).and_then(Value::as_object)
    };

    let url = initial
        .and_then(|entry| string(entry.get("url")))
        .filter(|u| is_web_url(u))
        .or_else(|| active_entry.and_then(|entry| string(entry.get("url"))).filter(|u| is_web_url(u)))?;

    let saved_title = initial
        .and_then(|entry| string(entry.get("title")))
        .or_else(|| active_entry.and_then(|entry| string(entry.get("title"))));

    let custom_title = f::object(obj.get("attributes"))
        .and_then(|attrs| string(attrs.get("zen-pinned-title")).or_else(|| string(attrs.get("label"))));

    Some(CoreImportedSidebarNode::Tab { title: custom_title, saved_title, url_string: url })
}

fn is_web_url(url: &str) -> bool {
    let Some(scheme) = f::url_scheme(url) else { return false };
    matches!(f::lowercased(&scheme).as_str(), "http" | "https" | "file")
}

fn zen_icon(value: Option<&Value>, symbols: &dyn CoreImportSymbols) -> Option<String> {
    zen_icon_str(&string(value)?, symbols)
}

fn zen_icon_str(text: &str, symbols: &dyn CoreImportSymbols) -> Option<String> {
    let text = f::trimmed(text)?;
    if text.contains("://") || text.starts_with("data:") {
        return None;
    }
    if f::is_ascii(&text) { symbols.symbol_exists(text.clone()).then_some(text) } else { Some(emoji_icon(&text)) }
}

fn zen_theme(value: Option<&Value>) -> Option<CoreImportedTheme> {
    let obj = f::object(value)?;
    let gradient = f::list(obj.get("gradientColors"));
    let mut parsed: Vec<(bool, CoreThemeColor)> = Vec::new();
    for entry in gradient {
        let Some(item) = entry.as_object() else { continue };
        let Some(rgb) = f::array(item.get("c")) else { continue };
        if rgb.len() < 3 {
            continue;
        }
        let (Some(r), Some(g), Some(b)) = (f::double(rgb.first()), f::double(rgb.get(1)), f::double(rgb.get(2))) else {
            continue;
        };
        let is_custom = f::boolean(item.get("isCustom")).unwrap_or(false);
        let is_default_bw = string(item.get("type")).as_deref() == Some("explicit-black-white")
            && !is_custom
            && ((r == 0.0 && g == 0.0 && b == 0.0) || (r == 255.0 && g == 255.0 && b == 255.0));
        if is_default_bw {
            continue;
        }
        let is_primary = f::boolean(item.get("isPrimary")).unwrap_or(false);
        parsed.push((
            is_primary,
            CoreThemeColor {
                red: (r / 255.0).clamp(0.0, 1.0),
                green: (g / 255.0).clamp(0.0, 1.0),
                blue: (b / 255.0).clamp(0.0, 1.0),
            },
        ));
    }
    if parsed.is_empty() {
        return None;
    }
    // Primary color leads, keeping relative order for the rest.
    parsed.sort_by_key(|(is_primary, _)| !*is_primary);
    let colors = parsed.into_iter().take(MAXIMUM_THEME_COLORS).map(|(_, color)| color).collect();
    let intensity = f::double(obj.get("opacity")).map(|v| v.clamp(0.0, 1.0));
    let noise = f::double(obj.get("texture")).filter(|v| *v > 0.0).map(|v| v.clamp(0.0, 1.0));
    Some(CoreImportedTheme {
        colors,
        analogous: false,
        light_backdrop: false,
        mode: None,
        intensity,
        noise,
        texture: None,
    })
}

/// Decompresses Mozilla's `mozLz40\0` format (8-byte magic, 4-byte LE output size, raw LZ4 block).
pub fn decompress_mozlz4(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 12 || &data[..8] != MOZLZ4_MAGIC {
        return None;
    }
    let expected_len = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
    if expected_len > MAX_UNCOMPRESSED_BYTES {
        return None;
    }
    let src = &data[12..];
    let mut out = Vec::with_capacity(expected_len);
    let mut i = 0;

    while i < src.len() {
        let token = src[i];
        i += 1;

        let mut lit_len = usize::from(token >> 4);
        if lit_len == 15 {
            loop {
                let extra = *src.get(i)?;
                i += 1;
                lit_len = lit_len.checked_add(usize::from(extra))?;
                if extra != 255 {
                    break;
                }
            }
        }
        let lit_end = i.checked_add(lit_len)?;
        if lit_end > src.len() || out.len().checked_add(lit_len)? > expected_len {
            return None;
        }
        out.extend_from_slice(&src[i..lit_end]);
        i = lit_end;

        if i >= src.len() {
            break;
        }

        let offset_lo = *src.get(i)?;
        let offset_hi = *src.get(i + 1)?;
        i += 2;
        let offset = usize::from(u16::from_le_bytes([offset_lo, offset_hi]));
        if offset == 0 || offset > out.len() {
            return None;
        }

        let mut match_len = usize::from(token & 0x0F) + 4;
        if (token & 0x0F) == 15 {
            loop {
                let extra = *src.get(i)?;
                i += 1;
                match_len = match_len.checked_add(usize::from(extra))?;
                if extra != 255 {
                    break;
                }
            }
        }
        if out.len().checked_add(match_len)? > expected_len {
            return None;
        }
        let start = out.len() - offset;
        for k in 0..match_len {
            let byte = out[start + k];
            out.push(byte);
        }
    }

    (out.len() == expected_len).then_some(out)
}

/// Packs `payload` as Mozilla's `mozLz40\0` files do, without compressing it.
#[cfg(test)]
pub fn encode_mozlz4_uncompressed(payload: &[u8]) -> Vec<u8> {
    // Valid LZ4 block containing a single literal sequence.
    let mut out = Vec::new();
    out.extend_from_slice(MOZLZ4_MAGIC);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    if payload.len() < 15 {
        out.push((payload.len() as u8) << 4);
    } else {
        out.push(0xF0);
        let mut rem = payload.len() - 15;
        while rem >= 255 {
            out.push(255);
            rem -= 255;
        }
        out.push(rem as u8);
    }
    out.extend_from_slice(payload);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decompresses_mozlz4_and_rejects_bad_headers() {
        let payload = br#"{"spaces":[],"folders":[],"tabs":[]}"#;
        let encoded = encode_mozlz4_uncompressed(payload);
        assert_eq!(decompress_mozlz4(&encoded).as_deref(), Some(payload.as_slice()));
        assert_eq!(decompress_mozlz4(b"bad"), None);

        // RLE match test: "aaaaaa" = literal "a" (1) + match offset=1, len=5 (1+4).
        let mut rle = Vec::new();
        rle.extend_from_slice(MOZLZ4_MAGIC);
        rle.extend_from_slice(&6u32.to_le_bytes());
        rle.push((1 << 4) | 1);
        rle.push(b'a');
        rle.extend_from_slice(&1u16.to_le_bytes());
        assert_eq!(decompress_mozlz4(&rle).as_deref(), Some(b"aaaaaa".as_slice()));
    }

    #[test]
    fn parses_zen_session_spaces_folders_splits_and_essentials() {
        let json = br#"{
          "spaces": [
            {
              "uuid": "{s1}",
              "name": "Work",
              "icon": "\ud83d\ude80",
              "theme": {
                "type": "gradient",
                "gradientColors": [
                  {"c": [51, 102, 153], "isPrimary": true, "isCustom": true},
                  {"c": [255, 128, 0], "isPrimary": false, "isCustom": true}
                ],
                "opacity": 0.8,
                "texture": 0.25
              }
            },
            {
              "uuid": "{s2}",
              "name": "Personal",
              "theme": {
                "gradientColors": [{"c": [0, 0, 0], "isCustom": false, "type": "explicit-black-white"}],
                "opacity": 0.9,
                "texture": 0
              }
            }
          ],
          "folders": [
            {"id": "f1", "name": "Docs", "parentId": null, "workspaceId": "{s1}", "pinned": true, "splitViewGroup": false, "userIcon": "\ud83d\udcda"},
            {"id": "f2", "name": "API", "parentId": "f1", "workspaceId": "{s1}", "pinned": true, "splitViewGroup": false},
            {"id": "sp1", "name": "", "parentId": "f1", "workspaceId": "{s1}", "pinned": true, "splitViewGroup": true},
            {"id": "empty", "name": "Later", "parentId": null, "workspaceId": "{s2}", "pinned": true, "splitViewGroup": false}
          ],
          "tabs": [
            {"pinned": true, "zenEssential": true, "zenWorkspace": "{s1}", "entries": [{"url": "https://mail.example/", "title": "Mail"}], "index": 1},
            {"pinned": true, "zenEssential": false, "zenWorkspace": "{s1}", "groupId": "f2", "zenIsEmpty": false,
             "entries": [{"url": "https://docs.example/current", "title": "Current"}], "index": 1,
             "_zenPinnedInitialState": {"entry": {"url": "https://docs.example/", "title": "Docs Home"}}},
            {"pinned": true, "zenEssential": false, "zenWorkspace": "{s1}", "groupId": "sp1", "zenIsEmpty": false,
             "entries": [{"url": "https://split.example/", "title": "Split"}], "index": 1},
            {"pinned": true, "zenEssential": false, "zenWorkspace": "{s1}", "groupId": "f1", "zenIsEmpty": true,
             "entries": [{"url": "about:blank", "title": ""}], "index": 1},
            {"pinned": false, "zenEssential": false, "zenWorkspace": "{s1}", "entries": [{"url": "https://temp.example/", "title": "Temp"}], "index": 1},
            {"pinned": true, "zenEssential": false, "zenWorkspace": "{s2}", "entries": [{"url": "https://home.example/", "title": "Home"}], "index": 1}
          ]
        }"#;

        let encoded = encode_mozlz4_uncompressed(json);
        let sidebar = zen_session(&encoded, Some("abc.Default"), &NoSymbols).unwrap();
        assert_eq!(sidebar.spaces.len(), 2);
        assert_eq!(sidebar.spaces[0].title.as_deref(), Some("Work"));
        assert_eq!(sidebar.spaces[0].icon.as_deref(), Some("emoji:\u{1F680}"));
        assert_eq!(sidebar.spaces[0].profile_directory.as_deref(), Some("abc.Default"));
        let theme = sidebar.spaces[0].theme.as_ref().unwrap();
        assert_eq!(theme.colors.len(), 2);
        assert_eq!(theme.intensity, Some(0.8));
        assert_eq!(theme.noise, Some(0.25));

        // Second space has only default explicit-black-white theme -> None.
        assert_eq!(sidebar.spaces[1].theme, None);
        assert_eq!(sidebar.spaces[1].pinned.len(), 2); // Empty folder + Home tab

        // Work space has Docs folder containing API subfolder (with Docs Home using saved URL) + flattened split tab.
        assert_eq!(sidebar.spaces[0].pinned.len(), 1);
        let CoreImportedSidebarNode::Folder { title, icon, children } = &sidebar.spaces[0].pinned[0] else {
            panic!("expected Docs folder");
        };
        assert_eq!(title.as_deref(), Some("Docs"));
        assert_eq!(icon.as_deref(), Some("emoji:\u{1F4DA}"));
        assert_eq!(children.len(), 2);
        let CoreImportedSidebarNode::Folder { title: sub_title, children: sub_children, .. } = &children[0] else {
            panic!("expected API subfolder");
        };
        assert_eq!(sub_title.as_deref(), Some("API"));
        assert_eq!(
            sub_children,
            &vec![CoreImportedSidebarNode::Tab {
                title: None,
                saved_title: Some("Docs Home".into()),
                url_string: "https://docs.example/".into()
            }]
        );
        assert_eq!(
            children[1],
            CoreImportedSidebarNode::Tab {
                title: None,
                saved_title: Some("Split".into()),
                url_string: "https://split.example/".into()
            }
        );

        // Essentials become favorites.
        assert_eq!(
            sidebar.favorites,
            vec![CoreImportedSidebarNode::Tab {
                title: None,
                saved_title: Some("Mail".into()),
                url_string: "https://mail.example/".into()
            }]
        );
    }
}

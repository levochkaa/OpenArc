//! Where a tab dragged in the sidebar lands, from the rows the list laid out, as the AppKit interface's
//! `BrowserSidebarDragGeometry` finds it: the upper half of a row puts it before that row and the lower half after it,
//! with an insertion line in the gap; a folder's row takes it in at the top of the folder, highlighted, but for an
//! edge at its top, and the gap after a folder follows the folder's open rows. A drop names the container and the
//! next sibling, never a row's index. Hit frames are in the list's own coordinates (its content, scrolled).

use openarc_core::sidebar::{CoreSidebarContainer, CoreSidebarItem};

/// With no Today row to target, the list below New Tab accepts the first drop.
pub fn empty_today_top(measured: &[(String, f32, f32)], empty: bool) -> Option<f32> {
    if !empty {
        return None;
    }
    measured.iter().find(|(key, ..)| key == "new-tab").map(|(_, top, height)| top + height)
}

pub fn empty_today_drop(space: &str, top: Option<f32>, y: f32, spacing: f32) -> Option<DropProposal> {
    let top = top.filter(|top| y >= *top)?;
    Some(DropProposal {
        container: CoreSidebarContainer {
            section: openarc_core::sidebar::CoreSidebarSection::Temporary,
            space_id: Some(space.to_owned()),
            folder_id: None,
        },
        before: None,
        feedback: DropFeedback::Line { y: top + spacing / 2., indent: 0. },
    })
}

/// A row of the list the drop can find.
#[derive(Clone, Debug, PartialEq)]
pub struct DropRow {
    pub item: CoreSidebarItem,
    pub container: CoreSidebarContainer,
    /// Its top and height in the list, and how far its contents are indented.
    pub top: f32,
    pub height: f32,
    pub indent: f32,
}

/// What shows where the tab would land.
#[derive(Clone, Debug, PartialEq)]
pub enum DropFeedback {
    /// The insertion line in the gap at this height in the list, from this indent.
    Line { y: f32, indent: f32 },
    /// The folder's row lit: the tab goes in at its top.
    Folder(String),
}

/// A place the tab can land: the container, the sibling it goes before (`None` last), and what shows.
#[derive(Clone, Debug, PartialEq)]
pub struct DropProposal {
    pub container: CoreSidebarContainer,
    pub before: Option<CoreSidebarItem>,
    pub feedback: DropFeedback,
}

#[derive(Clone, Debug)]
struct Slot {
    proposal: DropProposal,
    top: f32,
    bottom: f32,
    focus: f32,
    priority: u8,
}

/// How far from a gap the pointer may be, past the rows, and still land in it: 0.62 of a row's height.
fn snap_distance() -> f32 {
    f32::from(crate::ui::theme::row_height()) * 0.62
}
/// The top edge of a folder's row that puts the tab before the folder rather than in it.
const FOLDER_EDGE: f32 = 8.;

/// The drop places of a list's `rows` (top to bottom), `spacing` apart. `items` gives a container's rows in order and
/// `inside` a folder with the folders in it at any depth.
pub fn slots(
    rows: &[DropRow],
    spacing: f32,
    items: impl Fn(&CoreSidebarContainer) -> Vec<CoreSidebarItem>,
    inside: impl Fn(&str) -> Vec<String>,
) -> Vec<DropSlots> {
    let shown: std::collections::HashSet<&CoreSidebarItem> = rows.iter().map(|row| &row.item).collect();
    // The next shown sibling of each shown row, which "after" goes before.
    let mut successors: std::collections::HashMap<CoreSidebarItem, CoreSidebarItem> = Default::default();
    let mut containers: Vec<&CoreSidebarContainer> = Vec::new();
    for row in rows {
        if !containers.contains(&&row.container) {
            containers.push(&row.container);
        }
    }
    for container in containers {
        let siblings: Vec<CoreSidebarItem> = items(container).into_iter().filter(|item| shown.contains(item)).collect();
        for pair in siblings.windows(2) {
            successors.insert(pair[0].clone(), pair[1].clone());
        }
    }
    let after = |row: &DropRow| DropProposal {
        container: row.container.clone(),
        before: successors.get(&row.item).cloned(),
        feedback: DropFeedback::Line { y: 0., indent: row.indent },
    };
    let mut slots = Vec::new();
    let mut push =
        |mut proposal: DropProposal, top: f32, bottom: f32, focus: f32, priority: u8, line_y: Option<f32>| {
            if let (DropFeedback::Line { y, .. }, Some(line_y)) = (&mut proposal.feedback, line_y) {
                *y = line_y;
            }
            slots.push(Slot { proposal, top, bottom, focus, priority });
        };
    for row in rows {
        let (top, bottom) = (row.top, row.top + row.height);
        let above = top - spacing / 2.;
        let below = bottom + spacing / 2.;
        let before = DropProposal {
            container: row.container.clone(),
            before: Some(row.item.clone()),
            feedback: DropFeedback::Line { y: above, indent: row.indent },
        };
        match &row.item {
            CoreSidebarItem::Tab { .. } => {
                // Over the first row of an open folder, the folder lights instead of a line under its row.
                let mut before = before;
                if let Some(parent) = &row.container.folder_id
                    && items(&row.container).first() == Some(&row.item)
                    && shown.contains(&CoreSidebarItem::Folder { id: parent.clone() })
                {
                    before.feedback = DropFeedback::Folder(parent.clone());
                }
                push(before, top, top + row.height / 2., above, 2, None);
                push(after(row), top + row.height / 2., bottom, below, 2, Some(below));
            }
            CoreSidebarItem::Folder { id } => {
                let edge = FOLDER_EDGE.min(row.height / 4.);
                push(before, top, top + edge, above, 1, None);
                let container = CoreSidebarContainer {
                    section: row.container.section,
                    space_id: row.container.space_id.clone(),
                    folder_id: Some(id.clone()),
                };
                let first = items(&container).first().cloned();
                push(
                    DropProposal { container, before: first, feedback: DropFeedback::Folder(id.clone()) },
                    top + edge,
                    bottom,
                    top + row.height / 2.,
                    0,
                    None,
                );
                // The gap after the folder lies under its open rows.
                let folders = inside(id);
                let block_bottom = rows
                    .iter()
                    .filter(|candidate| {
                        candidate.item == row.item
                            || candidate.container.folder_id.as_ref().is_some_and(|folder| folders.contains(folder))
                    })
                    .map(|candidate| candidate.top + candidate.height)
                    .fold(bottom, f32::max);
                let gap = block_bottom + spacing / 2.;
                push(after(row), block_bottom, block_bottom + spacing, gap, 1, Some(gap));
            }
        }
    }
    slots.into_iter().map(DropSlots).collect()
}

/// One drop place and where the pointer finds it.
#[derive(Clone, Debug)]
pub struct DropSlots(Slot);

/// The web and file addresses links dragged in bring the sidebar, or else their text as an address or a search (the
/// core's `sidebar_drop_addresses`).
pub fn link_urls(links: &gpui::ExternalLinks) -> Vec<String> {
    openarc_core::sidebar_drop::sidebar_drop_addresses(
        links.urls.clone(),
        links.text.clone(),
        crate::ui::settings::prefs::search_engine(),
    )
}

/// Where the pointer, `y` down the list, lets the tab land: a place it is over, else the nearest gap within reach
/// unless it is over a row with none; the place it showed before stays while the pointer is within 3 pt of it.
pub fn proposal(
    slots: &[DropSlots],
    rows: &[DropRow],
    y: f32,
    previous: Option<&DropProposal>,
) -> Option<DropProposal> {
    let slots: Vec<&Slot> = slots.iter().map(|slot| &slot.0).collect();
    if let Some(previous) = previous
        && let Some(kept) = slots.iter().find(|slot| {
            slot.proposal.container == previous.container
                && slot.proposal.before == previous.before
                && slot.top - 3. <= y
                && y < slot.bottom + 3.
        })
    {
        return Some(kept.proposal.clone());
    }
    let direct: Vec<&&Slot> = slots.iter().filter(|slot| slot.top <= y && y < slot.bottom).collect();
    if direct.is_empty() && rows.iter().any(|row| row.top <= y && y < row.top + row.height) {
        return None;
    }
    let candidates: Vec<&&Slot> = if direct.is_empty() {
        slots.iter().filter(|slot| (y - slot.focus).abs() <= snap_distance()).collect()
    } else {
        direct
    };
    candidates
        .into_iter()
        .min_by(|a, b| {
            let (da, db) = ((y - a.focus).abs(), (y - b.focus).abs());
            if (da - db).abs() > 0.25 { da.total_cmp(&db) } else { a.priority.cmp(&b.priority) }
        })
        .map(|slot| slot.proposal.clone())
}

#[cfg(test)]
mod tests {
    use openarc_core::sidebar::CoreSidebarSection;

    use super::*;

    fn container(section: CoreSidebarSection, folder: Option<&str>) -> CoreSidebarContainer {
        CoreSidebarContainer { section, space_id: Some("s".into()), folder_id: folder.map(str::to_owned) }
    }

    fn tab(id: &str) -> CoreSidebarItem {
        CoreSidebarItem::Tab { id: id.into() }
    }

    /// Pinned: tab a, folder f holding b (open); Today: c, d. Rows 34 pt tall, 2 pt apart.
    fn rows() -> Vec<DropRow> {
        let pinned = container(CoreSidebarSection::SpacePinned, None);
        let folder = container(CoreSidebarSection::SpacePinned, Some("f"));
        let today = container(CoreSidebarSection::Temporary, None);
        let row = |item: CoreSidebarItem, container: &CoreSidebarContainer, index: usize, indent: f32| DropRow {
            item,
            container: container.clone(),
            top: index as f32 * 36.,
            height: 34.,
            indent,
        };
        vec![
            row(tab("a"), &pinned, 0, 0.),
            row(CoreSidebarItem::Folder { id: "f".into() }, &pinned, 1, 0.),
            row(tab("b"), &folder, 2, 16.),
            // The divider and New Tab take rows 3 and 4.
            row(tab("c"), &today, 5, 0.),
            row(tab("d"), &today, 6, 0.),
        ]
    }

    fn items(container: &CoreSidebarContainer) -> Vec<CoreSidebarItem> {
        match (container.section, container.folder_id.as_deref()) {
            (CoreSidebarSection::SpacePinned, None) => vec![tab("a"), CoreSidebarItem::Folder { id: "f".into() }],
            (CoreSidebarSection::SpacePinned, Some("f")) => vec![tab("b")],
            (CoreSidebarSection::Temporary, _) => vec![tab("c"), tab("d")],
            _ => Vec::new(),
        }
    }

    fn at(y: f32) -> Option<DropProposal> {
        let rows = rows();
        let slots = slots(&rows, 2., items, |id| vec![id.to_owned()]);
        proposal(&slots, &rows, y, None)
    }

    #[test]
    fn empty_today_accepts_the_first_drop_anywhere_below_new_tab() {
        for row_top in [0., 56., 208.] {
            let measured = [("new-tab".to_owned(), row_top, 36.)];
            let top = empty_today_top(&measured, true);
            let end = row_top + 36.;
            assert_eq!(empty_today_drop("s", top, end - 1., 4.), None);
            for y in [end, end + 400.] {
                assert_eq!(
                    empty_today_drop("s", top, y, 4.),
                    Some(DropProposal {
                        container: container(CoreSidebarSection::Temporary, None),
                        before: None,
                        feedback: DropFeedback::Line { y: end + 2., indent: 0. },
                    })
                );
            }
            assert_eq!(empty_today_top(&measured, false), None);
        }
    }

    #[test]
    fn the_halves_of_a_row_put_the_tab_before_or_after_it() {
        let upper = at(5.).expect("before a");
        assert_eq!((upper.before, upper.feedback), (Some(tab("a")), DropFeedback::Line { y: -1., indent: 0. }));
        let lower = at(30.).expect("after a");
        assert_eq!(lower.before, Some(CoreSidebarItem::Folder { id: "f".into() }));
        assert_eq!(lower.feedback, DropFeedback::Line { y: 35., indent: 0. });
        let last = at(6. * 36. + 30.).expect("after d");
        assert_eq!((last.container.section, last.before), (CoreSidebarSection::Temporary, None));
    }

    #[test]
    fn a_folder_takes_the_tab_in_at_its_top_but_for_its_upper_edge() {
        let into = at(36. + 20.).expect("into f");
        assert_eq!(into.container.folder_id.as_deref(), Some("f"));
        assert_eq!((into.before, into.feedback), (Some(tab("b")), DropFeedback::Folder("f".into())));
        let before = at(36. + 3.).expect("before f");
        assert_eq!(
            (before.container.folder_id, before.before),
            (None, Some(CoreSidebarItem::Folder { id: "f".into() }))
        );
        // The upper half of the folder's first row lights the folder too.
        assert_eq!(at(72. + 5.).map(|drop| drop.feedback), Some(DropFeedback::Folder("f".into())));
        // Under the folder's open rows: after the folder, last in the pinned rows.
        let after = at(72. + 34. + 1.).expect("after f");
        assert_eq!((after.container.folder_id, after.before), (None, None));
    }

    #[test]
    fn rows_without_a_drop_reach_the_nearest_gap_and_rows_with_one_keep_theirs() {
        // The divider's middle: the end of the pinned rows, rather than of the folder above it.
        let divider = at(3. * 36. + 17.).expect("the end of the pinned rows");
        assert_eq!(
            (divider.container.section, divider.container.folder_id, divider.before),
            (CoreSidebarSection::SpacePinned, None, None)
        );
        // New Tab's middle: before the first of the other tabs.
        assert_eq!(at(4. * 36. + 17.).map(|drop| drop.before), Some(Some(tab("c"))));
        // Past the last row, within reach of its lower gap.
        assert_eq!(at(7. * 36. + 10.).map(|drop| drop.before), Some(None));
        assert_eq!(at(7. * 36. + 40.), None);
    }
}

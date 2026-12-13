//! A select element's list where the engine leaves it to the shell (Ladybird on Linux and Windows): its options in the shell's
//! menu, at the element, the chosen one back to the engine.

use gpui::{App, Context, Window, point, px};
use openarc_native::MenuItem;

use super::BrowserWindow;
use crate::engine::PageId;

/// One row of a select element's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SelectRow {
    pub label: String,
    /// The option's id; `None` for a group's heading or a separator.
    pub id: Option<u32>,
    pub selected: bool,
    pub disabled: bool,
    /// An option inside a group, shown under its heading.
    pub indent: bool,
    pub separator: bool,
}

/// The menu's items for `rows`: the selected option checked, a group's heading as a section header.
fn items(rows: &[SelectRow]) -> Vec<MenuItem> {
    rows.iter()
        .map(|row| {
            if row.separator {
                return MenuItem::separator();
            }
            let title = if row.indent { format!("    {}", row.label) } else { row.label.clone() };
            let mut item = MenuItem::new(title, row.id.is_some() && !row.disabled);
            item.checked = row.selected;
            item.header = row.id.is_none();
            item
        })
        .collect()
}

/// Shows `rows` for `page` in the browser window that shows it, at (`x`, `y`) points from the page's top left; `done`
/// gets the chosen option's id, `None` when the menu closed without one or no window shows the page.
pub(crate) fn show(
    page: PageId,
    x: f32,
    y: f32,
    rows: Vec<SelectRow>,
    done: Box<dyn FnOnce(Option<u32>)>,
    cx: &mut App,
) {
    let windows = super::windows::browser_windows(cx);
    let handle =
        windows.into_iter().find(|handle| handle.read(cx).is_ok_and(|view| view.tabs_by_page.contains_key(&page)));
    let Some(handle) = handle else {
        done(None);
        return;
    };
    let mut done = Some(done);
    handle
        .update(cx, |view, window, cx| {
            if let Some(done) = done.take() {
                view.show_page_select(page, x, y, rows, done, window, cx);
            }
        })
        .ok();
    if let Some(done) = done {
        done(None);
    }
}

impl BrowserWindow {
    #[allow(clippy::too_many_arguments)]
    fn show_page_select(
        &mut self,
        page: PageId,
        x: f32,
        y: f32,
        rows: Vec<SelectRow>,
        done: Box<dyn FnOnce(Option<u32>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let origin = self
            .tabs_by_page
            .get(&page)
            .and_then(|tab| self.pages.get(tab))
            .and_then(|live| live.surface.laid_out())
            .map(|bounds| bounds.origin);
        let (Some(origin), Some(anchor)) = (origin, crate::platform::MenuAnchor::of(window)) else {
            done(None);
            return;
        };
        let position = origin + point(px(x), px(y));
        let menu = items(&rows);
        cx.spawn_in(window, async move |_, cx| {
            let chosen = anchor.show(cx, position, &menu).await;
            done(chosen.and_then(|index| rows.get(index)).and_then(|row| row.id));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_checks_its_selection_and_heads_its_groups() {
        let rows = vec![
            SelectRow { label: "One".into(), id: Some(1), ..SelectRow::default() },
            SelectRow { label: "Fruit".into(), ..SelectRow::default() },
            SelectRow { label: "Pear".into(), id: Some(2), selected: true, indent: true, ..SelectRow::default() },
            SelectRow { separator: true, ..SelectRow::default() },
        ];
        let menu = items(&rows);
        assert_eq!(menu[0].title.as_deref(), Some("One"));
        assert!(menu[1].header && !menu[1].enabled);
        assert_eq!(menu[2].title.as_deref(), Some("    Pear"));
        assert!(menu[2].checked);
        assert!(menu[3].title.is_none());
    }
}

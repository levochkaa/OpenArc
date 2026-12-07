//! What plugins (`crate::plugins`) do to the window's tabs, as the Mac app's `BrowserPlugins` asks its models:
//! `tabs.group` makes a Today folder of them, `tabs.move` moves them within their section; and their toast over the
//! window, as `BrowserPluginToast` shows it.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, point, px,
};

use super::BrowserWindow;
use crate::{session::TabId, ui::theme};

/// The toast's height, widest width, text inset and distance from the window's bottom.
const TOAST_HEIGHT: f32 = 36.;
const TOAST_MAX_WIDTH: f32 = 520.;
const TOAST_INSET: f32 = 14.;
const TOAST_BOTTOM: f32 = 40.;

impl BrowserWindow {
    /// `tabs.group`: a Today folder of the tabs in their Space, its id.
    pub(crate) fn plugin_group(&mut self, tabs: &[TabId], cx: &mut Context<Self>) -> Option<String> {
        let folder = self.session.create_today_folder(tabs)?;
        self.schedule_save(cx);
        cx.notify();
        Some(folder)
    }

    /// `tabs.move`: the tabs go to `index` among the other tabs of the first one's section (its Space's unpinned
    /// tabs), in their order.
    pub(crate) fn plugin_move(&mut self, tabs: &[TabId], index: usize, cx: &mut Context<Self>) -> bool {
        let Some(space) = tabs.first().and_then(|tab| self.session.tab(tab)).map(|tab| tab.space_id().to_owned())
        else {
            return false;
        };
        let others: Vec<TabId> =
            self.session.rows(&space).temporary.into_iter().filter(|tab| !tabs.contains(tab)).collect();
        let Some(target) = others.get(index).cloned() else { return false };
        let mut moved = false;
        for tab in tabs {
            moved |= self.session.move_tab_before(tab, &target);
        }
        if moved {
            self.schedule_save(cx);
            cx.notify();
        }
        moved
    }

    /// A plugin's toast: its title and text on the HUD material, centered 40 pt above the window's bottom, for three
    /// seconds (`crate::plugins::toast`).
    pub(super) fn render_plugin_toast(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = SharedString::from(crate::plugins::toast(cx.entity_id(), cx)?);
        let run = gpui::TextRun {
            len: text.len(),
            font: gpui::font(theme::ui_font_family()),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text_width = window.text_system().shape_line(text.clone(), px(13.), &[run], None).width;
        let width = (text_width.ceil() + px(TOAST_INSET * 2.)).min(px(TOAST_MAX_WIDTH));
        let viewport = window.viewport_size();
        let x = ((viewport.width - width) / 2.).round();
        let y = viewport.height - px(TOAST_BOTTOM + TOAST_HEIGHT);
        let toast = div()
            .id("browser.plugin.toast")
            .role(Role::Label)
            .accessibility_id("browser.plugin.toast")
            .aria_label(text.clone())
            .w(width)
            .h(px(TOAST_HEIGHT))
            .rounded(px(10.))
            // `NSVisualEffectView`'s HUD material within the window darkens what lies under it about this much.
            .bg(gpui::Rgba { r: 0., g: 0., b: 0., a: 0.3 })
            .flex()
            .items_center()
            .px(px(TOAST_INSET))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .font_family(theme::ui_font_family())
            .text_size(px(13.))
            .text_color(gpui::white())
            .child(text);
        // Over the page, which GPUI draws under whatever it paints later.
        Some(gpui::deferred(gpui::anchored().position(point(x, y)).child(toast)).with_priority(1).into_any_element())
    }
}

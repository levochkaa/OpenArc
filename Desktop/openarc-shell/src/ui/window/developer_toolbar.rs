//! Developer Mode belongs to a site. Each visible tab keeps its own bar when focus moves between panes.

use super::{BrowserWindow, menu_commands, site_controls::developer_mode_on};
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button},
    easel_editor::MONO_FAMILY,
    settings::strings::t,
    space_theme,
    theme::{self, Theme},
};
use gpui::{AnyElement, Context, FontWeight, Pixels, Role, SharedString, Window, canvas, div, point, prelude::*, px};

pub(super) const HEIGHT: f32 = 40.;
const BUTTON: f32 = 28.;
const GAP: f32 = 17.;

#[derive(Clone, Copy)]
enum Tool {
    Copy,
    Portrait,
    Capture,
    Console,
    Network,
    Inspect,
    Extensions,
    Split,
    Close,
}

impl Tool {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Copy => ("link", "browser.tab.copy_url_action"),
            Self::Portrait => ("photo.artframe", "browser.capture.portrait"),
            Self::Capture => ("camera", "browser.menu.capture_area"),
            Self::Console => ("apple.terminal", "browser.menu.javascript_console"),
            Self::Network => ("globe", "browser.menu.network_inspector"),
            Self::Inspect => ("scope", "browser.menu.inspect_elements"),
            Self::Extensions => ("puzzlepiece.extension", "browser.menu.open_extensions"),
            Self::Split => ("rectangle.split.2x1", "browser.menu.add_split_view"),
            Self::Close => ("xmark", "browser.menu.close_split_pane"),
        }
    }
}

const GROUPS: &[&[Tool]] = &[
    &[Tool::Copy],
    &[Tool::Portrait, Tool::Capture],
    &[Tool::Console, Tool::Network, Tool::Inspect],
    &[Tool::Extensions, Tool::Split],
];

/// Leave at least 50 pt of address text, plus the site control and margins.
fn visible_groups(width: f32) -> usize {
    let mut remaining = width - 96.;
    for (index, group) in GROUPS.iter().enumerate() {
        remaining -= group.len() as f32 * BUTTON + if index == 0 { 0. } else { GAP };
        if remaining < 0. {
            return index;
        }
    }
    GROUPS.len()
}

impl BrowserWindow {
    pub(super) fn pane_bar_height(&self, tab: &str) -> f32 {
        if self.session.tab(tab).is_some_and(|tab| developer_mode_on(tab.url()) == Some(true)) {
            HEIGHT
        } else {
            super::split::PANE_BAR
        }
    }

    fn developer_action(
        &mut self,
        tab: &str,
        tool: Tool,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(tool, Tool::Close) && self.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
            if !self.live_split().is_some_and(|group| group.tab_ids.iter().any(|id| id == tab)) {
                return;
            }
            self.focus_split_pane(tab, window, cx);
            if self.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
                return;
            }
        }
        match tool {
            Tool::Copy => self.copy_shown_link(cx),
            Tool::Portrait => self.capture_in_portrait_mode(&super::CaptureInPortraitMode, window, cx),
            Tool::Capture => self.capture_area(&super::CaptureArea, window, cx),
            Tool::Console => window.dispatch_action(Box::new(menu_commands::ShowJavaScriptConsole), cx),
            Tool::Network => window.dispatch_action(Box::new(menu_commands::ShowNetworkInspector), cx),
            Tool::Inspect => window.dispatch_action(Box::new(menu_commands::InspectElements), cx),
            Tool::Extensions => self.open_extensions(&super::OpenExtensions, window, cx),
            Tool::Split => self.show_toolbar_split_menu(position, window, cx),
            Tool::Close => self.close_tab_asking(tab, window, cx),
        }
    }

    pub(super) fn render_developer_bar(
        &self,
        tab: &str,
        frame: gpui::Bounds<Pixels>,
        pane_inset: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // In Split View the background spans the pane, including the window buttons.
        // Only the site control, address and tool groups share the narrower remaining width.
        let pane = pane_inset.is_some();
        let leading = f32::from(pane_inset.unwrap_or_default());
        let theme = Theme::dark();
        let tint = self.shown_space_theme().as_ref().map_or_else(|| gpui::rgb(0x4d4d4d), space_theme::accent_fill);
        let url = self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default();
        let id = if pane { format!("browser.developer-toolbar.{tab}") } else { "browser.developer-toolbar".into() };
        let mut bar = div()
            .id(SharedString::from(id.clone()))
            .role(Role::Toolbar)
            .accessibility_id(id.clone())
            .absolute()
            .left(frame.origin.x)
            .top(frame.origin.y)
            .w(frame.size.width)
            .h(frame.size.height)
            .rounded_t(theme::CONTENT_RADIUS)
            .overflow_hidden()
            .bg(tint)
            .child(
                canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        let mut x = -HEIGHT;
                        let at = |x, y| bounds.origin + point(px(x), px(y));
                        let mut path = gpui::PathBuilder::fill();
                        while x < f32::from(bounds.size.width) {
                            path.move_to(at(x, HEIGHT));
                            path.line_to(at(x + HEIGHT, 0.));
                            path.line_to(at(x + HEIGHT + 26., 0.));
                            path.line_to(at(x + 26., HEIGHT));
                            path.close();
                            x += 52.;
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, gpui::rgba(0xffffff08));
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        let button = |tool: Tool, x: f32, window: &mut Window, cx: &mut Context<Self>| {
            let (symbol, key) = tool.label();
            let name = if matches!(tool, Tool::Close) {
                format!("browser.split.pane-bar.close.{tab}")
            } else {
                format!("{id}.{symbol}")
            };
            let target = tab.to_owned();
            let position = frame.origin + point(px(x), px(HEIGHT));
            chrome_button(
                name.clone(),
                symbol,
                ButtonStyle::chrome(&theme),
                PressEffect::Compress,
                true,
                &theme,
                window,
                cx,
            )
            .role(Role::Button)
            .accessibility_id(name)
            .aria_label(t(key))
            .absolute()
            .left(px(x))
            .top(px(6.))
            .on_click(
                cx.listener(move |this, _, window, cx| this.developer_action(&target, tool, position, window, cx)),
            )
        };
        let mut x = f32::from(frame.size.width) - if pane { BUTTON + 4. } else { 8. };
        if pane {
            bar = bar.child(button(Tool::Close, x, window, cx));
            x -= 8.;
        }
        if x - leading < 9. + BUTTON {
            return bar.into_any_element();
        }
        for (index, group) in GROUPS[..visible_groups(x - leading)].iter().enumerate().rev() {
            for &tool in group.iter().rev() {
                x -= BUTTON;
                bar = bar.child(button(tool, x, window, cx));
            }
            if index > 0 {
                bar = bar.child(
                    div().absolute().left(px(x - 8.)).top(px(12.)).w(px(1.)).h(px(16.)).bg(gpui::rgba(0xffffff33)),
                );
                x -= GAP;
            }
        }
        use openarc_core::web::security::CorePageSecurity;
        let security = self.tab_security(tab);
        let (site_symbol, site_label) = match security {
            CorePageSecurity::Secure => ("lock.fill", "browser.site_control.secure"),
            CorePageSecurity::Dangerous => ("lock.slash.fill", "browser.site_control.not_secure"),
            CorePageSecurity::NotSecure => ("info.circle", "browser.site_control.not_secure"),
            CorePageSecurity::None => ("info.circle", "browser.site_control_center.action"),
        };
        let mut site_style = ButtonStyle::chrome(&theme);
        if security == CorePageSecurity::Dangerous {
            site_style.foreground = theme::system_red(true);
        }
        let target = tab.to_owned();
        bar.child(
            chrome_button(
                format!("{id}.site"),
                site_symbol,
                site_style,
                PressEffect::Compress,
                true,
                &theme,
                window,
                cx,
            )
            .role(Role::Button)
            .accessibility_id(format!("{id}.site"))
            .aria_label(t(site_label))
            .absolute()
            .left(px(leading + 9.))
            .top(px(6.))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.developer_action(&target, Tool::Extensions, frame.origin, window, cx)
            })),
        )
        .child(
            div()
                .absolute()
                .left(px(leading + 38.))
                .top(px(0.))
                .w(px((x - leading - 46.).max(0.)))
                .h(px(HEIGHT))
                .flex()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .font_family(MONO_FAMILY)
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(13.))
                        .text_color(gpui::white())
                        .truncate()
                        .child(url),
                ),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_group_leaves_space_for_the_site_and_address_at_one_pixel_per_point() {
        for width in 156..=1200 {
            for inset in [8., BUTTON + 12.] {
                let right = width as f32 - inset;
                let groups = &GROUPS[..visible_groups(right)];
                let buttons = groups.iter().map(|group| group.len()).sum::<usize>();
                let left = right - buttons as f32 * BUTTON - groups.len().saturating_sub(1) as f32 * GAP;
                assert!(left - 46. >= 50., "width {width}, inset {inset}");
            }
        }
    }

    #[test]
    fn narrow_panes_keep_copy_and_make_room_for_close() {
        assert_eq!(visible_groups(220. - 40.), 1);
        assert_eq!(visible_groups(496. - 40.), 4);
        assert_eq!(visible_groups(123.), 0);
        assert_eq!(visible_groups(124.), 1);
    }
}

//! The sidebar header: window controls, the sidebar toggle, Back, Forward and Reload in one row, the address row
//! under it. The AppKit interface's `BrowserNativeSidebarHeaderNSView` and `BrowserSiteControlsNSView`, point for
//! point.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, InteractiveElement as _, Rgba, Role, Window, WindowControlArea, div, linear_color_stop,
    linear_gradient, prelude::*, px, svg,
};

use super::{
    BrowserWindow, GoBack, GoForward, OpenLocation, Reload, ToggleSidebar,
    window_drag::{self, BarPress},
};
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
    motion::Curve,
    symbols::{Weight, symbol},
    theme::{self, Theme},
    tooltip::{self, TooltipContent},
    window_controls,
};

/// Stop replaces Reload once a page has loaded this long.
pub(super) const STOP_DELAY: Duration = Duration::from_millis(500);

/// `top` over `bottom`, as the eye sees a translucent fill on the window.
fn over(top: Rgba, bottom: Rgba) -> Rgba {
    let alpha = top.a + bottom.a * (1. - top.a);
    let mix = |t: f32, b: f32| (t * top.a + b * bottom.a * (1. - top.a)) / alpha.max(f32::EPSILON);
    Rgba { r: mix(top.r, bottom.r), g: mix(top.g, bottom.g), b: mix(top.b, bottom.b), a: alpha }
}

impl BrowserWindow {
    pub(super) fn shows_stop(&self) -> bool {
        self.session
            .shown_tab()
            .and_then(|tab| self.loading_since.get(tab.id()))
            .is_some_and(|since| since.elapsed() >= STOP_DELAY)
    }

    pub(super) fn render_header(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.session.shown_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let has_tab = tab.is_some();
        let shows_stop = self.shows_stop();
        let style = ButtonStyle::sidebar_navigation(theme);
        let step = theme::SIDEBAR_CHROME_BUTTON_SIZE + theme::SIDEBAR_CHROME_BUTTON_SPACING;
        let controls = window_controls::window_controls(window, cx);
        let controls_width = if controls.is_some() { window_controls::width() } else { px(0.) };
        let toggle_x = if controls.is_some() {
            theme::SIDEBAR_WINDOW_CONTROLS_LEADING + controls_width + theme::SIDEBAR_WINDOW_CONTROLS_TOGGLE_GAP
        } else {
            px(0.)
        };
        let button_y = theme::SIDEBAR_HEADER_BUTTON_Y;
        let reload_right = -theme::SIDEBAR_HEADER_TRAILING_OVERHANG;
        // A sidebar on the right mirrors the row, as AppKit's header does: the window controls and the toggle at
        // the right edge, Back, Forward and Reload at the left.
        let mirrored = self.sidebar_on_right;
        let toolbar = self.shows_site_toolbar();

        let toggle_tip = self.button_tooltip(
            "browser.sidebar.toggle",
            TooltipContent {
                keys: vec!["⌘".into(), "S".into()],
                ..TooltipContent::new(if self.sidebar_visible { "Hide sidebar" } else { "Show sidebar" })
            },
            cx,
        );
        let toggle = chrome_button_hovered(
            "browser.sidebar.toggle",
            if mirrored { "sidebar.right" } else { "sidebar.left" },
            style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            toggle_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.toggle".into()))
        .role(Role::Button)
        .accessibility_id("browser.sidebar.toggle")
        .aria_label(crate::ui::settings::strings::t(if self.sidebar_visible {
            "browser.sidebar.hide"
        } else {
            "browser.sidebar.show"
        }))
        .absolute()
        .map(|button| if mirrored { button.right(toggle_x) } else { button.left(toggle_x) })
        .top(button_y)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_sidebar(&ToggleSidebar, window, cx)));
        let back_tip = self.button_tooltip(
            "browser.site.back",
            TooltipContent { keys: vec!["⌘".into(), "[".into()], ..TooltipContent::new("Go back") },
            cx,
        );
        let back = chrome_button_hovered(
            "browser.site.back",
            "arrow.backward",
            style,
            PressEffect::Left,
            can_go_back,
            theme,
            window,
            cx,
            back_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.site.back".into()))
        .role(Role::Button)
        .accessibility_id("browser.site.back")
        .aria_label(crate::ui::settings::strings::t("browser.navigation.back"))
        .absolute()
        .map(|button| if mirrored { button.left(reload_right) } else { button.right(reload_right + step * 2.) })
        .top(button_y)
        .when(can_go_back, |button| {
            button.on_click(cx.listener(|this, _, window, cx| this.go_back(&GoBack, window, cx)))
        });
        let forward_tip = self.button_tooltip(
            "browser.site.forward",
            TooltipContent { keys: vec!["⌘".into(), "]".into()], ..TooltipContent::new("Go forward") },
            cx,
        );
        let forward = chrome_button_hovered(
            "browser.site.forward",
            "arrow.forward",
            style,
            PressEffect::Right,
            can_go_forward,
            theme,
            window,
            cx,
            forward_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.site.forward".into()))
        .role(Role::Button)
        .accessibility_id("browser.site.forward")
        .aria_label(crate::ui::settings::strings::t("browser.navigation.forward"))
        .absolute()
        .map(|button| if mirrored { button.left(reload_right + step) } else { button.right(reload_right + step) })
        .top(button_y)
        .when(can_go_forward, |button| {
            button.on_click(cx.listener(|this, _, window, cx| this.go_forward(&GoForward, window, cx)))
        });
        let reload_tip = self.button_tooltip(
            "browser.site.reload",
            if shows_stop {
                TooltipContent::new("Stop Loading")
            } else {
                TooltipContent { keys: vec!["⌘".into(), "R".into()], ..TooltipContent::new("Reload this page") }
            },
            cx,
        );
        let reload = chrome_button_hovered(
            "browser.site.reload",
            if shows_stop { "xmark" } else { "arrow.clockwise" },
            style,
            if shows_stop { PressEffect::Compress } else { PressEffect::RotateClockwise },
            has_tab,
            theme,
            window,
            cx,
            reload_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.site.reload".into()))
        .role(Role::Button)
        .accessibility_id("browser.site.reload")
        // The Mac app's button keeps its title while it shows Stop.
        .aria_label(crate::ui::settings::strings::t("browser.navigation.refresh"))
        .absolute()
        .map(|button| if mirrored { button.left(reload_right + step * 2.) } else { button.right(reload_right) })
        .top(button_y)
        .when(has_tab, |button| button.on_click(cx.listener(|this, _, window, cx| this.reload(&Reload, window, cx))));

        let buttons = div()
            .relative()
            .w_full()
            .h(theme::CHROME_BUTTON_SIZE)
            .flex_none()
            .window_control_area(WindowControlArea::Drag)
            .child(window_drag::area(BarPress::DragOrDoubleClick))
            .when_some(controls, |row, controls| {
                row.child(
                    div()
                        .absolute()
                        .map(|controls| {
                            if mirrored {
                                controls.right(theme::SIDEBAR_WINDOW_CONTROLS_LEADING)
                            } else {
                                controls.left(theme::SIDEBAR_WINDOW_CONTROLS_LEADING)
                            }
                        })
                        .top(px(0.))
                        .h(theme::SIDEBAR_CHROME_BUTTON_SIZE)
                        .flex()
                        .items_center()
                        .child(controls),
                )
            })
            .child(toggle)
            // With the site toolbar the navigation buttons and the address row are the toolbar's.
            .when(!toolbar, |row| row.child(back).child(forward).child(reload));

        // Its empty places move the window, and a double click there zooms it, as AppKit's header does.
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(theme::SIDEBAR_SECTION_SPACING)
            .child(window_drag::area(BarPress::DragOrDoubleClick))
            .child(buttons)
            // A Space being set up takes the address row away, as AppKit's header does.
            .when(self.space_draft.is_none() && !toolbar, |header| {
                header.child(self.render_address_row(theme, window, cx))
            })
            .into_any_element()
    }

    /// The current page's address, or the search prompt with no page; a click opens the command bar on it. While the
    /// pointer is over the sidebar of the key window, Copy Link and the site's controls fade in at its end (0.15 s),
    /// as the AppKit row's `BrowserSiteControlsNSView` shows them, and the address fades out before them.
    fn render_address_row(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // A tab whose page another window took shows the search prompt, as one without a tab does.
        let shown = self.session.shown_tab().filter(|_| !self.shows_moved_page());
        let has_page = shown.is_some();
        // They stay while the site control center shows, which may have the keys (AppKit's `extensionPopovers
        // .isPresented`).
        let shows_actions =
            ((self.sidebar_hovered && window.is_window_active()) || self.site_controls.is_open()) && has_page;
        self.address_actions.set(if shows_actions { 1. } else { 0. }, Curve::APPEARANCE);
        let actions_opacity = self.address_actions.value();
        if self.address_actions.is_running() {
            window.request_animation_frame();
        }
        // The address makes room for the actions at once and takes it back once they have faded out.
        let action_size = px(28.);
        // The pinned extensions' buttons stand before Copy Link, one action's width each, then the toolbar buttons of
        // the plugins that are on.
        let pinned = self.pinned_extensions.clone();
        let plugin_buttons = crate::plugins::toolbar_buttons(cx);
        // The Chat button after the site controls, for a window with chats and a person who turned it on
        // (`BrowserSiteControlsNSView.showsChatButton`).
        #[cfg(target_os = "macos")]
        let shows_chat = self.shows_chat_button(cx);
        #[cfg(not(target_os = "macos"))]
        let shows_chat = false;
        let chat_slot = if shows_chat { 1 } else { 0 };
        let actions_width = action_size * (2 + chat_slot + pinned.len() + plugin_buttons.len()) as f32 + px(5.);
        let masked = if shows_actions || actions_opacity > 0. { actions_width } else { px(3.) };
        // An Easel or a note is named by its title, not by its address's id.
        let url = shown
            .map(|tab| {
                if crate::easels::easel_id(tab.url()).is_some() || crate::notes::note_id(tab.url()).is_some() {
                    tab.display_title()
                } else {
                    tab.display_url()
                }
            })
            .unwrap_or_default();
        let placeholder = url.is_empty();
        // The search prompt and its magnifier slide in from where the address started, and the address slides back
        // from where the prompt was, the magnifier leaving past the row's edge; a row that was not showing takes
        // the change at once.
        if self.address_placeholder_before.is_some_and(|before| before != placeholder) {
            self.address_slide.jump(0.);
            self.address_slide.set(1., Curve::ADDRESS_PLACEHOLDER);
        }
        self.address_placeholder = Some(placeholder);
        let slide = self.address_slide.value();
        if self.address_slide.is_running() {
            window.request_animation_frame();
        }
        let shift = px(32.) - theme::CURRENT_URL_TEXT_LEADING;
        let (text_offset, magnifier_offset, magnifier_opacity) = if placeholder {
            (-shift * (1. - slide), -shift * (1. - slide), slide)
        } else {
            (shift * (1. - slide), -shift * slide, 1. - slide)
        };
        // The fade at the row's end covers the address with what lies behind it: the row's fill over the window's
        // background there.
        let behind = self.background_at(
            self.in_sidebar(
                theme::SIDEBAR_OUTER_PADDING + self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 3.,
                window,
            ),
            theme::SIDEBAR_OUTER_PADDING
                + theme::CHROME_BUTTON_SIZE
                + theme::SIDEBAR_SECTION_SPACING
                + theme::ROW_HEIGHT / 2.,
            window,
        );
        let background = over(theme.current_url_row, behind);
        let hovered_background = over(theme.current_url_row_hover, behind);
        // A label draws its text 2 pt inside its frame.
        let leading = if placeholder { px(32.) } else { theme::CURRENT_URL_TEXT_LEADING } + px(2.);
        let magnifier = symbol("magnifyingglass", 12.5, Weight::Regular);
        let fade = |color: Rgba| {
            // The address fades out over 16 pt before the masked end of the row: 3 pt, or the actions' width.
            let width = theme::CURRENT_URL_FADE_WIDTH + masked;
            let start = f32::from(theme::CURRENT_URL_FADE_WIDTH) / f32::from(width);
            div().absolute().top(px(0.)).bottom(px(0.)).right(px(0.)).w(width).rounded_r(theme::ROW_RADIUS).bg(
                linear_gradient(90., linear_color_stop(Rgba { a: 0., ..color }, 0.), linear_color_stop(color, start)),
            )
        };
        let action = |id: &'static str,
                      symbol_name: &str,
                      x: gpui::Pixels,
                      this: &Self,
                      window: &mut Window,
                      cx: &mut Context<Self>,
                      tip| {
            chrome_button_hovered(
                id,
                symbol_name,
                ButtonStyle::current_url(theme),
                PressEffect::Compress,
                true,
                theme,
                window,
                cx,
                tip,
            )
            .child(tooltip::anchor(&this.tooltips.anchors, id.into()))
            .role(Role::Button)
            .accessibility_id(id)
            .absolute()
            .right(x)
            .top((theme::ROW_HEIGHT - action_size) / 2.)
            .opacity(actions_opacity)
            // Over the row: its press is the button's, not the row's.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let copy_tip =
            self.button_tooltip("browser.site.copy-url", TooltipContent::new("Copy Link").keys(&["⇧", "⌘", "C"]), cx);
        let site_tip = self.button_tooltip("browser.site.controls", TooltipContent::new("Site Control Center"), cx);
        let copy_symbol = if self.link_copied.is_some() { "checkmark" } else { "link" };
        let copy = action(
            "browser.site.copy-url",
            copy_symbol,
            px(5.) + action_size * (1 + chat_slot) as f32,
            self,
            window,
            cx,
            copy_tip,
        )
        .aria_label("Copy Link")
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            // The link turns into a check, held 1.2 s, then back.
            this.copy_shown_link(cx);
        }));
        let count = pinned.len() + plugin_buttons.len();
        let plugin_count = plugin_buttons.len();
        let plugin_buttons: Vec<gpui::AnyElement> = plugin_buttons
            .into_iter()
            .enumerate()
            .map(|(index, button)| {
                let id: gpui::SharedString = format!("browser.plugin.toolbar.{}.{}", button.plugin, button.id).into();
                let tip = self.button_tooltip(id.clone(), TooltipContent::new(button.title.clone()), cx);
                chrome_button_hovered(
                    id.clone(),
                    &button.symbol,
                    ButtonStyle::current_url(theme),
                    PressEffect::Compress,
                    true,
                    theme,
                    window,
                    cx,
                    tip,
                )
                .child(tooltip::anchor(&self.tooltips.anchors, id.clone()))
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(button.title.clone())
                .absolute()
                .right(px(5.) + action_size * (1 + chat_slot + plugin_count - index) as f32)
                .top((theme::ROW_HEIGHT - action_size) / 2.)
                .opacity(actions_opacity)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    crate::plugins::run_from_window(&button.plugin, &button.command, None, cx);
                })
                .into_any_element()
            })
            .collect();
        let extension_buttons: Vec<gpui::AnyElement> = pinned
            .into_iter()
            .enumerate()
            .map(|(index, extension)| {
                let id: gpui::SharedString = format!("browser.extensions.pinned.{}", extension.id).into();
                let tip = self.button_tooltip(id.clone(), TooltipContent::new(extension.name.clone()), cx);
                let open = extension.id.clone();
                let icon: gpui::AnyElement = match extension.icon.clone() {
                    Some(image) => gpui::img(image).size(px(16.)).into_any_element(),
                    None => {
                        let glyph = symbol("puzzlepiece.extension", 14., Weight::Regular);
                        gpui::svg()
                            .path(glyph.path)
                            .w(glyph.size.width)
                            .h(glyph.size.height)
                            .text_color(theme.current_url_text)
                            .into_any_element()
                    }
                };
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id.clone())
                    .aria_label(extension.name.clone())
                    .absolute()
                    .right(px(5.) + action_size * (1 + chat_slot + count - index) as f32)
                    .top((theme::ROW_HEIGHT - action_size) / 2.)
                    .size(action_size)
                    .rounded(px(9.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(actions_opacity)
                    .hover(|button| button.bg(theme.current_url_button_hover))
                    .child(icon)
                    .child(tooltip::anchor(&self.tooltips.anchors, id))
                    .on_hover(move |hovered, window, cx| tip(hovered, window, cx))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(gpui::MouseButton::Right, {
                        let menu = open.clone();
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_extension_menu(&menu, event.position, window, cx);
                        })
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_extension(&open, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let chat = if shows_chat {
            let id = "browser.site.chat";
            let chat_tip = self.button_tooltip(id, TooltipContent::new("Show Chat").keys(&["⌘", "B"]), cx);
            #[cfg(target_os = "macos")]
            let style = self.chat_button_style(ButtonStyle::current_url(theme), theme);
            #[cfg(not(target_os = "macos"))]
            let style = ButtonStyle::current_url(theme);
            Some(
                chrome_button_hovered(
                    id,
                    "text.bubble",
                    style,
                    PressEffect::Compress,
                    true,
                    theme,
                    window,
                    cx,
                    chat_tip,
                )
                .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label("Show Chat")
                .absolute()
                .right(px(5.))
                .top((theme::ROW_HEIGHT - action_size) / 2.)
                .opacity(actions_opacity)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    #[cfg(target_os = "macos")]
                    this.toggle_chat(window, cx);
                    #[cfg(not(target_os = "macos"))]
                    let _ = (this, window);
                })),
            )
        } else {
            None
        };
        let site = action(
            "browser.site.controls",
            "drawn.site-controls",
            px(5.) + action_size * chat_slot as f32,
            self,
            window,
            cx,
            site_tip,
        )
        .aria_label("Site Control Center")
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.toggle_site_controls(window, cx);
        }));
        div()
            .id("browser.sidebar.url")
            .role(Role::Button)
            .accessibility_id("browser.sidebar.url")
            .aria_label(if placeholder { "Search or Enter URL..." } else { url.as_str() }.to_owned())
            .group("address-row")
            .relative()
            .flex_none()
            .h(theme::ROW_HEIGHT)
            .w_full()
            .rounded(theme::ROW_RADIUS)
            .overflow_hidden()
            .bg(theme.current_url_row)
            .hover(|style| style.bg(theme.current_url_row_hover))
            .map(|row| Self::page_link_drag(row, cx))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenLocation), cx))
            .when(magnifier_opacity > 0., |row| {
                row.child(
                    svg()
                        .path(magnifier.path.clone())
                        .absolute()
                        .left(px(18.) - magnifier.size.width / 2. + magnifier_offset)
                        .opacity(magnifier_opacity)
                        .top((theme::ROW_HEIGHT - magnifier.size.height) / 2.)
                        .w(magnifier.size.width)
                        .h(magnifier.size.height)
                        .text_color(theme.sidebar_dim_text),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(leading + text_offset)
                    .right(px(0.))
                    .top((theme::ROW_HEIGHT - px(17.)) / 2.)
                    .h(px(17.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(13.))
                    .line_height(px(17.))
                    .text_color(if placeholder { theme.command_bar_placeholder } else { theme.current_url_text })
                    .child(if placeholder { "Search or Enter URL...".to_owned() } else { url }),
            )
            .when(!placeholder, |row| {
                row.child(fade(background).group_hover("address-row", move |style| {
                    style.bg(linear_gradient(
                        90.,
                        linear_color_stop(Rgba { a: 0., ..hovered_background }, 0.),
                        linear_color_stop(
                            hovered_background,
                            f32::from(theme::CURRENT_URL_FADE_WIDTH)
                                / f32::from(theme::CURRENT_URL_FADE_WIDTH + masked),
                        ),
                    ))
                }))
            })
            .when(has_page && (shows_actions || actions_opacity > 0.), |row| {
                row.children(extension_buttons).children(plugin_buttons).child(copy).child(site).children(chat)
            })
            .into_any_element()
    }

    /// Notes when the shown tab started loading, and redraws once Stop is due.
    pub(super) fn note_loading(&mut self, tab: &str, loading: bool, cx: &mut Context<Self>) {
        if !loading {
            self.loading_since.remove(tab);
            return;
        }
        if self.loading_since.contains_key(tab) {
            return;
        }
        self.loading_since.insert(tab.to_owned(), Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STOP_DELAY).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }
}

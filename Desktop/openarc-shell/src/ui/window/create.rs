//! The footer's + and what it makes: the floating menu the AppKit interface's `BrowserNativeSidebarFooterNSView`
//! shows over it (New Space, New Folder, New Easel, New Boost, New Note, New Split, New Tab), and the page after
//! the last Space where a new one is set up (`BrowserSpaceCreationView`): a picture, a name with its icon, the
//! profile, the theme, Create Space and Cancel.

use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, Pixels, RenderImage, Role, Window, canvas, div, point,
    prelude::*, px, svg,
};
use openarc_core::space_theme::CoreSpaceTheme;

use super::BrowserWindow;
use crate::ui::{
    floating_menu::{self, FloatingMenu, FloatingMenuEvent, FloatingMenuItem},
    motion::Curve,
    symbols::{Weight, symbol},
    text_input::{TextInput, TextInputEvent},
    theme::{self, Theme},
};

/// The theme editor's and icon picker's target while a Space is being set up, before it has an id.
pub const DRAFT_SPACE: &str = "draft:new-space";

/// A Space being set up in the sidebar, before it exists.
pub struct SpaceDraft {
    pub name: Entity<TextInput>,
    pub icon: Option<String>,
    pub theme: Option<CoreSpaceTheme>,
}

/// The picture over the page, drawn once by the system on the Mac.
fn hero() -> Option<Arc<RenderImage>> {
    static HERO: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    HERO.get_or_init(|| {
        let png = openarc_native::space_creation_hero_png(2.)?;
        let image = image::load_from_memory(&png).ok()?.into_rgba8();
        // GPUI takes BGRA.
        let mut bgra = image;
        for pixel in bgra.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(bgra)])))
    })
    .clone()
}

impl BrowserWindow {
    /// The + over the dock: its menu, or closed when it shows.
    pub(super) fn toggle_create_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.create_menu.take().is_some_and(|handle| {
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            true
        }) {
            self.create_glyph.set(0., Curve::CLOSE_GLYPH);
            cx.notify();
            return;
        }
        let Some(button) = self.tooltips.anchors.borrow().get("browser.sidebar.create-space").copied() else { return };
        // New Split is Add Split View: a shown tab with room for another pane.
        let can_split = self.session.shown_tab().is_some_and(|tab| {
            self.session.split_panes(tab.id()).len() < openarc_core::split_view::MAXIMUM_PANES
        });
        let items = vec![
            FloatingMenuItem::Action {
                symbol: "rectangle.stack.badge.plus",
                title: "New Space",
                keys: None,
                enabled: true,
                id: "browser.sidebar.create-menu.space",
            },
            FloatingMenuItem::Action {
                symbol: "folder",
                title: "New Folder",
                keys: None,
                enabled: true,
                id: "browser.sidebar.create-menu.folder",
            },
            FloatingMenuItem::Action {
                symbol: "scribble.variable",
                title: "New Easel",
                keys: Some("⌃⇧E"),
                enabled: false,
                id: "browser.sidebar.create-menu.easel",
            },
            FloatingMenuItem::Action {
                symbol: "paintbrush.pointed",
                title: "New Boost",
                keys: None,
                enabled: false,
                id: "browser.sidebar.create-menu.boost",
            },
            FloatingMenuItem::Action {
                symbol: "note.text",
                title: "New Note",
                keys: Some("⌃⇧N"),
                enabled: false,
                id: "browser.sidebar.create-menu.note",
            },
            FloatingMenuItem::Separator,
            FloatingMenuItem::Action {
                symbol: "rectangle.split.2x1",
                title: "New Split",
                keys: Some("⌃⇧="),
                enabled: can_split,
                id: "browser.sidebar.create-menu.split",
            },
            FloatingMenuItem::Action {
                symbol: "plus.square",
                title: "New Tab",
                keys: Some("⌘T"),
                enabled: true,
                id: "browser.sidebar.create-menu.tab",
            },
        ];
        let size = floating_menu::size(&items);
        // The tail points at the button's center and the body stays in the window.
        let origin = window.bounds().origin;
        let x = (button.center().x - size.width + px(30.)).max(px(4.));
        let tail = f32::from(button.center().x - x);
        let y = button.top() - px(1.) - size.height;
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(origin + point(x, y), size))),
            titlebar: None,
            kind: gpui::WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let browser = cx.entity().downgrade();
        let opened = cx.open_window(options, move |popup, cx| {
            crate::platform::make_popover_window(popup);
            let menu = cx.new(|cx| FloatingMenu::new(items, tail, cx));
            popup.focus(&menu.focus_handle(cx), cx);
            let for_events = browser.clone();
            cx.subscribe(&menu, move |_, event: &FloatingMenuEvent, cx| {
                let event = event.clone();
                if let Some(browser) = for_events.upgrade() {
                    let window = browser.read(cx).window_handle;
                    if let Some(window) = window {
                        window
                            .update(cx, |_, window, cx| {
                                browser.update(cx, |this, cx| this.create_menu_chosen(event, window, cx));
                            })
                            .ok();
                    }
                }
            })
            .detach();
            let for_focus = browser.clone();
            menu.update(cx, |_, cx| {
                let was_active = std::cell::Cell::new(false);
                cx.observe_window_activation(popup, move |_, popup, cx| {
                    if popup.is_window_active() {
                        was_active.set(true);
                    } else if was_active.get() {
                        for_focus.update(cx, |this, cx| this.close_create_menu(cx)).ok();
                    }
                })
                .detach();
            });
            menu
        });
        match opened {
            Ok(handle) => {
                self.window_handle = Some(window.window_handle());
                self.create_menu = Some(handle);
                self.create_glyph.set(1., Curve::CLOSE_GLYPH);
                cx.notify();
            }
            Err(error) => log::error!("cannot open the create menu: {error:#}"),
        }
    }

    pub(super) fn close_create_menu(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.create_menu.take() else { return };
        self.create_glyph.set(0., Curve::CLOSE_GLYPH);
        if let Some(browser) = self.window_handle {
            browser.update(cx, |_, window, _| window.activate_window()).ok();
        }
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(70)).await;
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        })
        .detach();
        cx.notify();
    }

    fn create_menu_chosen(&mut self, event: FloatingMenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.close_create_menu(cx);
        let FloatingMenuEvent::Chosen(id) = event else { return };
        match id {
            "browser.sidebar.create-menu.space" => self.begin_creating_space(window, cx),
            "browser.sidebar.create-menu.folder" => {
                let space = self.session.selected_space().id.clone();
                self.new_empty_folder(&space, window, cx);
            }
            "browser.sidebar.create-menu.split" => {
                window.dispatch_action(Box::new(super::AddSplitView), cx);
            }
            "browser.sidebar.create-menu.tab" => {
                window.dispatch_action(Box::new(super::NewTab), cx);
            }
            _ => {}
        }
    }

    /// New Space: the page after the last Space slides in, its name field ready.
    pub(super) fn begin_creating_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.space_draft.is_some() {
            return;
        }
        let theme = Theme::for_window(window);
        let name = cx.new(|cx| {
            let mut input = TextInput::new("Space name…", cx);
            input.text_color = theme.sidebar_row_text.into();
            input.placeholder_color = theme.current_url_text.into();
            input
        });
        cx.subscribe(&name, |this, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Confirmed => this.pending_space_commit = true,
            _ => cx.notify(),
        })
        .detach();
        window.focus(&name.focus_handle(cx), cx);
        self.space_draft = Some(SpaceDraft { name, icon: None, theme: None });
        self.space_pager.set(self.session.spaces.len() as f32, Curve::SPACE_SELECT);
        cx.notify();
    }

    pub(super) fn cancel_creating_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.space_draft.take().is_none() {
            return;
        }
        let index = self.session.spaces.iter().position(|space| space.id == self.session.selected_space().id);
        self.space_pager.set(index.unwrap_or(0) as f32, Curve::SPACE_SELECT);
        self.focus_page(window, cx);
        cx.notify();
    }

    /// Create Space: the Space from the page's choices, shown where the page was.
    pub(super) fn commit_creating_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &self.space_draft else { return };
        let title = draft.name.read(cx).text().to_owned();
        let (icon, theme) = (draft.icon.clone(), draft.theme.clone());
        let previous = self.session.selected_space().id.clone();
        if self.session.create_space(&title, icon.as_deref(), theme.as_ref()).is_none() {
            return;
        }
        self.space_draft = None;
        self.space_selected(previous, window, cx);
        cx.notify();
    }

    /// The page that sets up a Space, as wide as a Space's page and as tall as the pager.
    pub(super) fn render_creation_page(
        &mut self,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if std::mem::take(&mut self.pending_space_commit) {
            self.commit_creating_space(window, cx);
        }
        let Some(draft) = &self.space_draft else { return div().into_any_element() };
        let line = |size: f32| px(size * 1.193);
        let inner = width - px(28.);
        let title_empty = draft.name.read(cx).text().trim().is_empty();
        let icon = draft.icon.clone();
        let name = draft.name.clone();
        let row = |id: &'static str| {
            div().id(id).absolute().left(px(14.)).w(inner).h(px(36.)).rounded(px(8.)).bg(theme.current_url_row)
        };
        let icon_button = div()
            .id("browser.sidebar.create-space-icon")
            .role(Role::Button)
            .accessibility_id("browser.sidebar.create-space-icon")
            .aria_label("Change Space Icon")
            .absolute()
            .left(px(8.))
            .top(px(7.))
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .map(|button| match &icon {
                Some(name) => {
                    button.child(crate::ui::icon_picker::icon(name, 14., Weight::Regular, theme.sidebar_row_text))
                }
                None => {
                    // A dashed square with a plus.
                    let color = theme.sidebar_dim_text;
                    button.child(
                        canvas(
                            |_, _, _| {},
                            move |bounds: gpui::Bounds<Pixels>, _, window, _| {
                                let box_bounds = gpui::Bounds::new(
                                    bounds.origin + point(px(2.5), px(2.5)),
                                    gpui::size(px(17.), px(17.)),
                                );
                                window.paint_quad(
                                    gpui::outline(box_bounds, color, gpui::BorderStyle::Dashed).corner_radii(px(3.)),
                                );
                                let center = bounds.center();
                                for (from, to) in [
                                    (point(center.x - px(4.), center.y), point(center.x + px(4.), center.y)),
                                    (point(center.x, center.y - px(4.)), point(center.x, center.y + px(4.))),
                                ] {
                                    let mut path = gpui::PathBuilder::stroke(px(1.));
                                    path.move_to(from);
                                    path.line_to(to);
                                    if let Ok(path) = path.build() {
                                        window.paint_path(path, color);
                                    }
                                }
                            },
                        )
                        .size_full(),
                    )
                }
            })
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                this.open_space_draft_icon_picker(event.position(), window, cx)
            }));
        let brush = symbol("paintbrush.pointed.fill", 12., Weight::Regular);
        div()
            .id("browser.sidebar.create-space-page")
            .accessibility_id("browser.sidebar.create-space-page")
            .relative()
            .w(width)
            .h_full()
            .font_family(theme::ui_font_family())
            .children(hero().map(|image| {
                gpui::img(image).absolute().left((width - px(80.)) / 2.).top(px(40.)).w(px(80.)).h(px(52.))
            }))
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(96.))
                    .w(width)
                    .h(px(20.))
                    .flex()
                    .justify_center()
                    .text_size(px(16.))
                    .line_height(line(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.sidebar_row_text)
                    .child("Create a Space"),
            )
            .child(
                div()
                    .absolute()
                    .left(px(14.))
                    .top(px(124.))
                    .w(inner)
                    .h(px(36.))
                    .text_size(px(13.))
                    .line_height(line(13.))
                    .text_center()
                    .text_color(theme.sidebar_row_text)
                    .child("Separate your tabs for life, work, projects, and more."),
            )
            .child(
                row("browser.sidebar.create-space-name-row").top(px(190.)).child(icon_button).child(
                    div()
                        .id("browser.sidebar.create-space-name")
                        .accessibility_id("browser.sidebar.create-space-name")
                        .absolute()
                        .left(px(34.))
                        .top(px(7.5))
                        .w(inner - px(42.))
                        .h(px(18.))
                        .text_size(px(14.))
                        .child(name),
                ),
            )
            .child(
                row("browser.sidebar.create-space-profile")
                    .top(px(234.))
                    .child(
                        div()
                            .absolute()
                            .left(px(12.))
                            .top(px(10.))
                            .text_size(px(13.))
                            .line_height(line(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.sidebar_row_text)
                            .child("Profile"),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(72.5))
                            .top(px(10.5))
                            .text_size(px(12.))
                            .line_height(line(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.sidebar_row_text)
                            .child("Default"),
                    )
                    .child({
                        // The pop-up's arrows at its end.
                        let arrows = symbol("chevron.up.chevron.down", 9., Weight::Semibold);
                        div().absolute().right(px(10.)).top(px(0.)).h(px(36.)).flex().items_center().child(
                            svg()
                                .path(arrows.path)
                                .w(arrows.size.width)
                                .h(arrows.size.height)
                                .text_color(theme.sidebar_row_text),
                        )
                    }),
            )
            .child(
                row("browser.sidebar.create-space-theme")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.create-space-theme")
                    .aria_label("Choose a Theme")
                    .top(px(278.))
                    .child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .w(px(38.))
                            .h(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(brush.path)
                                    .w(brush.size.width)
                                    .h(brush.size.height)
                                    .text_color(theme.sidebar_chrome_foreground),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(34.))
                            .h(px(36.))
                            .flex()
                            .items_center()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.sidebar_row_text)
                            .child("Choose a Theme"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_theme_editor(DRAFT_SPACE, window, cx);
                    })),
            )
            .child(
                div()
                    .id("browser.sidebar.create-space-confirm")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.create-space-confirm")
                    .aria_label("Create Space")
                    .absolute()
                    .left(px(14.))
                    .bottom(px(46.))
                    .w(inner)
                    .h(px(36.))
                    .rounded(px(8.))
                    .bg({
                        let mut accent: gpui::Rgba = theme::accent_color().into();
                        accent.a = if title_empty { 0.45 } else { 1. };
                        accent
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(gpui::hsla(0., 0., 1., if title_empty { 0.6 } else { 1. }))
                    .child("Create Space")
                    .when(!title_empty, |button| {
                        button.on_click(cx.listener(|this, _, window, cx| this.commit_creating_space(window, cx)))
                    }),
            )
            .child(
                div()
                    .id("browser.sidebar.create-space-cancel")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.create-space-cancel")
                    .aria_label("Cancel")
                    .absolute()
                    .left(px(14.))
                    .bottom(px(12.))
                    .w(inner)
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.sidebar_dim_text)
                    .child("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_creating_space(window, cx))),
            )
            .into_any_element()
    }
}

/// Whether a theme or icon target is the Space being set up.
pub fn is_draft(target: &str) -> bool {
    target == DRAFT_SPACE
}

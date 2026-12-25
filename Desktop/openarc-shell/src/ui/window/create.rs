//! The footer's + and what it makes: the floating menu the AppKit interface's `BrowserNativeSidebarFooterNSView`
//! shows over it (New Space, New Folder, New Easel, New Boost, New Note, New Split, New Tab), and the page after
//! the last Space where a new one is set up (`BrowserSpaceCreationView`): a picture, a name with its icon, the
//! profile, the theme, Create Space and Cancel.

use super::boosts::BoostsHost as _;
use std::{
    sync::{Arc, OnceLock},
    time::Instant,
};

use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, LineCap, PathBuilder, PathStyle, Pixels, RenderImage, Rgba,
    Role, SharedString, StrokeOptions, Window, canvas, div, point, prelude::*, px, svg,
};
use openarc_core::space_theme::CoreSpaceTheme;

use super::BrowserWindow;
use crate::ui::settings::{t, ts};
use crate::ui::{
    floating_menu::{self, FloatingMenu, FloatingMenuEvent, FloatingMenuItem},
    motion::{Animated, Curve},
    symbols::{Weight, symbol},
    text_input::{TextInput, TextInputEvent},
    theme::{self, Theme},
};

/// The theme editor's and icon picker's target while a Space is being set up, before it has an id.
pub const DRAFT_SPACE: &str = "draft:new-space";

/// Resolve the original row again when the draft is committed.
pub(super) enum SpaceMove {
    Tab(String),
    Split(String),
}

/// A Space being set up in the sidebar, before it exists.
pub struct SpaceDraft {
    pub name: Entity<TextInput>,
    pub icon: Option<String>,
    pub theme: Option<CoreSpaceTheme>,
    /// The profile it takes, by folder (`None` the window's), or a new one named after it.
    pub profile: Option<String>,
    pub creates_profile: bool,
    moving: Option<SpaceMove>,
}

/// A swipe past the last Space pulls in a new one: how far, in swipe points, until it is ready.
pub const PULL_DISTANCE: f32 = 150.;
/// The pull resists less than the bounce at the ends, so the circle has room.
pub const PULL_RESISTANCE: f32 = 110.;
/// The circle's width.
const PULL_DIAMETER: f32 = 30.;

/// The circle with a plus past the last Space (`BrowserSpaceCreationPullIndicator`). Its ring fills as the swipe
/// goes on, and the whole circle fills once letting go makes a new Space; it stays where the swipe left it and
/// fades as the pages slide on to the new Space or back.
pub struct SpacePull {
    /// How far the swipe has pulled, 0 to 1, and the circle's middle across the pager.
    progress: f32,
    center: Pixels,
    opacity: Animated,
    ready: bool,
    disc: Animated,
    /// When the circle last popped (1 → 1.14 → 1 over 0.24 s) as it became ready.
    popped: Option<Instant>,
    /// While the swipe pulls, the circle stands in the middle of the pager's height; let go, it keeps its distance
    /// from the pager's top, which rises as the new Space's page hides the Favorites and the address row.
    following: bool,
    top: std::rc::Rc<std::cell::Cell<Option<Pixels>>>,
}

impl Default for SpacePull {
    fn default() -> Self {
        Self {
            progress: 0.,
            center: px(0.),
            opacity: Animated::new(0.),
            ready: false,
            disc: Animated::new(0.),
            popped: None,
            following: false,
            top: Default::default(),
        }
    }
}

impl SpacePull {
    /// Follows the swipe: `gap` is how far the last Space's page has moved off the pager's end, its pages `page`
    /// wide inside `inset`. The circle sits in the middle of that gap.
    pub fn follow(&mut self, progress: f32, gap: f32, page: Pixels, inset: Pixels) {
        let gap_start = inset + page - px(gap);
        let gap_end = page + inset * 2.;
        self.center = (gap_start + gap_end) / 2.;
        self.following = true;
        self.progress = progress.clamp(0., 1.);
        self.opacity.jump((gap / PULL_DIAMETER).min(1.));
        let ready = progress >= 1.;
        if ready == self.ready {
            return;
        }
        self.ready = ready;
        self.disc.set(if ready { 1. } else { 0. }, Curve::SPACE_PULL_READY);
        if ready {
            // The trackpad taps, unless the person turned that off in Settings.
            if openarc_native::defaults_bool("browser.settings.hapticFeedbackEnabled", true) {
                openarc_native::haptic_level_change();
            }
            self.popped = (!crate::ui::motion::reduce_motion()).then(Instant::now);
        }
    }

    /// The swipe let go: the circle fades where it is.
    pub fn release(&mut self) {
        self.following = false;
        self.opacity.set(0., Curve::SPACE_PULL_FADE);
    }

    /// The pop's scale now.
    fn scale(&self) -> f32 {
        let Some(popped) = self.popped else { return 1. };
        let elapsed = popped.elapsed().as_secs_f64() / 0.24;
        if elapsed >= 1. {
            return 1.;
        }
        if elapsed < 0.4 {
            1. + 0.14 * Curve::EaseOut(1.).value(elapsed / 0.4) as f32
        } else {
            1.14 - 0.14 * Curve::EaseInOut(1.).value((elapsed - 0.4) / 0.6) as f32
        }
    }

    /// The circle over the pager, in the middle of its height, while it shows.
    pub fn render(&mut self, theme: &Theme, window: &mut Window) -> Option<AnyElement> {
        let opacity = self.opacity.value();
        if self.opacity.is_running() || self.disc.is_running() || self.scale() != 1. {
            window.request_animation_frame();
        }
        if opacity <= 0. {
            self.popped = None;
            return None;
        }
        let (progress, disc, scale) = (self.progress, self.disc.value(), self.scale());
        let foreground = theme.sidebar_row_text;
        let track = Rgba { a: theme.sidebar_dim_text.a * 0.25, ..theme.sidebar_dim_text };
        // A ready circle is filled, and the plus shows cut into it.
        let plus_color = if self.ready { theme.solid_background } else { foreground };
        let (following, top, center_x) = (self.following, self.top.clone(), self.center);
        Some(
            // A canvas draws without its own opacity, so the circle's fade is its wrapper's.
            div()
                .absolute()
                .inset_0()
                .opacity(opacity)
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds: gpui::Bounds<Pixels>, _, window, _| {
                            let y = match top.get() {
                                Some(y) if !following => y,
                                _ => bounds.size.height / 2.,
                            };
                            top.set(Some(y));
                            let center = bounds.origin + point(center_x, y);
                            let line = 2. * scale;
                            let radius = (PULL_DIAMETER / 2. - 1.) * scale;
                            let stroke = || {
                                PathBuilder::stroke(px(line)).with_style(PathStyle::Stroke(StrokeOptions {
                                    line_width: line,
                                    line_cap: LineCap::Round,
                                    ..StrokeOptions::default()
                                }))
                            };
                            let at = |angle: f32| center + point(px(radius * angle.cos()), px(radius * angle.sin()));
                            // The ring starts at the top and runs clockwise.
                            let arc = |to: f32| {
                                let start = -std::f32::consts::FRAC_PI_2;
                                let end = start + std::f32::consts::TAU * to;
                                let steps = ((to * 64.).ceil() as usize).max(2);
                                let mut path = stroke();
                                path.move_to(at(start));
                                for step in 1..=steps {
                                    path.line_to(at(start + (end - start) * step as f32 / steps as f32));
                                }
                                path.build().ok()
                            };
                            if let Some(path) = arc(1.) {
                                window.paint_path(path, track);
                            }
                            if disc > 0. {
                                let side = px(radius * 2.);
                                window.paint_quad(
                                    gpui::fill(
                                        gpui::Bounds::new(center - point(side / 2., side / 2.), gpui::size(side, side)),
                                        Rgba { a: foreground.a * disc, ..foreground },
                                    )
                                    .corner_radii(side / 2.),
                                );
                            }
                            if progress > 0.
                                && let Some(path) = arc(progress)
                            {
                                window.paint_path(path, foreground);
                            }
                            let arm = px(6. * scale);
                            let mut plus = stroke();
                            plus.move_to(center - point(arm, px(0.)));
                            plus.line_to(center + point(arm, px(0.)));
                            plus.move_to(center - point(px(0.), arm));
                            plus.line_to(center + point(px(0.), arm));
                            if let Ok(path) = plus.build() {
                                window.paint_path(path, plus_color);
                            }
                        },
                    )
                    .size_full(),
                )
                .into_any_element(),
        )
    }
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
        // Shown, it closes as a choice closes it, shrinking and fading; so it does when the button's press already
        // closed it as a click outside it.
        if self.create_menu_dismissed.take() || self.create_menu.is_some() {
            self.close_create_menu(cx);
            return;
        }
        let Some(button) = self.tooltips.anchors.borrow().get("browser.sidebar.create-space").copied() else { return };
        // New Split is Add Split View: a shown tab with room for another pane.
        let can_split = self
            .session
            .shown_tab()
            .is_some_and(|tab| self.session.split_panes(tab.id()).len() < openarc_core::split_view::MAXIMUM_PANES);
        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut items = vec![
            FloatingMenuItem::Action {
                symbol: "rectangle.stack.badge.plus",
                title: ts("browser.space.new_action"),
                keys: None,
                enabled: true,
                id: "browser.sidebar.create-menu.space",
            },
            FloatingMenuItem::Action {
                symbol: "folder",
                title: ts("browser.pinned_tab_folder.new_action"),
                keys: None,
                enabled: true,
                id: "browser.sidebar.create-menu.folder",
            },
            FloatingMenuItem::Action {
                symbol: "scribble.variable",
                title: ts("browser.menu.new_easel"),
                keys: Some("⌃⇧E"),
                enabled: true,
                id: "browser.sidebar.create-menu.easel",
            },
            FloatingMenuItem::Action {
                symbol: "paintbrush.pointed",
                title: ts("browser.site_control.new_boost"),
                keys: None,
                enabled: self.current_boost_host().is_some(),
                id: "browser.sidebar.create-menu.boost",
            },
            FloatingMenuItem::Action {
                symbol: "note.text",
                title: ts("browser.menu.new_note"),
                keys: Some("⌃⇧N"),
                enabled: true,
                id: "browser.sidebar.create-menu.note",
            },
            FloatingMenuItem::Separator,
            FloatingMenuItem::Action {
                symbol: "rectangle.split.2x1",
                title: ts("browser.dock_menu.new_split"),
                keys: Some("⌃⇧="),
                enabled: can_split,
                id: "browser.sidebar.create-menu.split",
            },
            FloatingMenuItem::Action {
                symbol: "plus.square",
                title: ts("browser.tab.new"),
                keys: Some("⌘T"),
                enabled: true,
                id: "browser.sidebar.create-menu.tab",
            },
        ];
        // New Chat after New Note, where the window has the chat.
        if let Some(separator) = items.iter().position(|item| matches!(item, FloatingMenuItem::Separator)) {
            items.insert(
                separator,
                FloatingMenuItem::Action {
                    symbol: "bubble.left.and.text.bubble.right",
                    title: ts("browser.menu.new_chat"),
                    keys: Some("⇧⌘O"),
                    enabled: self.supports_chats(cx),
                    id: "browser.sidebar.create-menu.chat",
                },
            );
        }
        let size = floating_menu::size(&items, window);
        // The tail points at the button's center and the body stays in the window.
        let origin = window.bounds().origin;
        let x = (button.center().x - size.width + px(30.)).max(px(4.));
        let tail = f32::from(button.center().x - x);
        let y = button.top() - px(1.) - size.height;
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(origin + point(x, y), size))),
            titlebar: None,
            kind: crate::ui::popup_kind(window, button.center(), point(x, y), None),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let browser = cx.entity().downgrade();
        // Over its window, at its level: covered where the window is, as AppKit's are.
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        let opened = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::attach_child_window(parent, popup);
            crate::platform::make_popover_window(popup);
            crate::platform::clear_popup_frame(popup);
            // It rises a little from its tail while fading in, as AppKit's floating menu does.
            crate::platform::menu_appear(popup, floating_menu::scale_anchor(size));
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
                        for_focus
                            .update(cx, |this, cx| {
                                if this.create_menu.is_some() {
                                    this.create_menu_dismissed.note();
                                }
                                this.close_create_menu(cx)
                            })
                            .ok();
                    }
                })
                .detach();
            });
            menu
        });
        match opened {
            Ok(handle) => {
                self.window_handle = Some(window.window_handle());
                crate::ui::transient::opened(window, handle, cx, move |this, pressed, cx| {
                    if this.create_menu == Some(handle) {
                        if pressed {
                            this.create_menu_dismissed.note();
                        }
                        this.close_create_menu(cx);
                    }
                });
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
            super::activate_after_update(browser, cx);
        }
        let by_agent = crate::agent::ui_acting();
        // It shrinks a little toward its tail while fading out, then goes.
        cx.spawn(async move |_, cx| {
            handle
                .update(cx, |_, popup, _| {
                    crate::platform::menu_disappear(popup, floating_menu::scale_anchor(popup.bounds().size))
                })
                .ok();
            // An agent reads the interface right after its press, so its menu goes at once.
            if !by_agent {
                let gone = crate::platform::MENU_CLOSE_DURATION + std::time::Duration::from_millis(20);
                cx.background_executor().timer(gone).await;
            }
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
            "browser.sidebar.create-menu.note" => self.new_note(&super::NewNote, window, cx),
            "browser.sidebar.create-menu.easel" => self.new_easel(&super::NewEasel, window, cx),
            "browser.sidebar.create-menu.boost" => self.edit_current_site_boost(&super::EditBoost, window, cx),
            "browser.sidebar.create-menu.chat" => self.show_chat(true, None, window, cx),
            _ => {}
        }
    }

    /// New Space: the page after the last Space slides in, its name field ready.
    pub(super) fn begin_creating_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_space_draft(None, window, cx);
    }

    pub(super) fn begin_space_draft(&mut self, moving: Option<SpaceMove>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() || self.space_draft.is_some() {
            return;
        }
        let name = cx.new(|cx| TextInput::new(ts("browser.space.creation.name_placeholder"), cx));
        cx.subscribe(&name, |this, _, event: &TextInputEvent, cx| match event {
            TextInputEvent::Confirmed => this.pending_space_commit = true,
            _ => cx.notify(),
        })
        .detach();
        window.focus(&name.focus_handle(cx), cx);
        let from = self.shown_space_theme();
        self.space_draft = Some(SpaceDraft {
            name,
            icon: None,
            theme: Some(openarc_core::space_theme::fallback(self.session.spaces.len() as i64)),
            profile: None,
            creates_profile: false,
            moving,
        });
        self.fade_theme_from(from, std::time::Duration::ZERO);
        self.space_pager.set(self.session.spaces.len() as f32, Curve::SPACE_SELECT);
        cx.notify();
    }

    pub(super) fn cancel_creating_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.shown_space_theme();
        if self.space_draft.take().is_none() {
            return;
        }
        self.fade_theme_from(from, std::time::Duration::ZERO);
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
        let (profile, creates_profile) = (draft.profile.clone(), draft.creates_profile);
        if (creates_profile || profile.as_deref().is_some_and(|id| id != crate::profiles::WINDOW_PROFILE))
            && crate::engine::engines().is_some_and(|engines| engines.active() == crate::engine::EngineKind::Ladybird)
        {
            return;
        }
        let previous = self.session.selected_space().id.clone();
        let Some(space) = self.session.create_space(&title, icon.as_deref(), theme.as_ref()) else { return };
        // A new profile named after the Space, or the one chosen, as the Mac app's `commitCreatingSpace`.
        let profile = if creates_profile { crate::profiles::create(&title) } else { profile };
        if let Some(directory) = profile.filter(|directory| directory != self.session.window_profile()) {
            self.session.set_space_profile(&space, &directory);
        }
        let moving = match &draft.moving {
            Some(SpaceMove::Split(group)) => self.session.split_anchor(group),
            Some(SpaceMove::Tab(tab)) if self.session.split_group_of(tab).is_none() => Some(tab.clone()),
            _ => None,
        };
        self.space_draft = None;
        self.session.record_space_created(&space, &previous);
        self.space_selected(previous, window, cx);
        if let Some(tab) = moving {
            self.request_row_move(&tab, &space, window, cx);
        }
        // The window already shows the new Space's theme.
        self.theme_from = None;
        self.theme_fade.jump(1.);
        cx.notify();
    }

    /// The Profile pop-up: the profiles, the chosen one checked, then New Profile, which makes one named after the
    /// Space as it is created, as AppKit's `BrowserSpaceCreationView` offers them.
    fn choose_draft_profile(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let Some(draft) = &self.space_draft else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        crate::profiles::refresh();
        let profiles = crate::profiles::profiles();
        let chosen = draft.profile.clone().unwrap_or_else(|| self.session.window_profile().to_owned());
        let mut items: Vec<MenuItem> = profiles
            .iter()
            .map(|profile| {
                let mut item = MenuItem::new(crate::profiles::name(profile), true);
                item.checked = !draft.creates_profile && profile.directory_name == chosen;
                item
            })
            .collect();
        items.push(MenuItem::separator());
        let mut new_profile = MenuItem::new(ts("browser.menu.new_profile"), true).symbol("plus");
        new_profile.checked = draft.creates_profile;
        items.push(new_profile);
        let directories: Vec<String> = profiles.into_iter().map(|profile| profile.directory_name).collect();
        cx.spawn_in(window, async move |this, cx| {
            let Some(index) = anchor.show(cx, position, &items).await else { return };
            this.update(cx, |this, cx| {
                let Some(draft) = &mut this.space_draft else { return };
                if let Some(directory) = directories.get(index) {
                    draft.profile = Some(directory.clone());
                    draft.creates_profile = false;
                } else if index == directories.len() + 1 {
                    draft.creates_profile = true;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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
        self.sync_sidebar_input(
            &name,
            theme.space_input_colors(),
            (theme.sidebar_row_text, theme.current_url_text),
            cx,
        );
        // The profile choice, hidden where there are no profiles to choose from, as AppKit's pop-up.
        let profiles = crate::profiles::profiles();
        let profile_title: SharedString = if draft.creates_profile {
            t("browser.menu.new_profile").into()
        } else {
            let chosen = draft.profile.as_deref().unwrap_or(self.session.window_profile());
            profiles
                .iter()
                .find(|profile| profile.directory_name == chosen)
                .map_or_else(|| chosen.to_owned(), crate::profiles::name)
                .into()
        };
        let row = |id: &'static str| {
            div().id(id).absolute().left(px(14.)).w(inner).h(px(36.)).rounded(px(8.)).bg(theme.current_url_row)
        };
        let icon_button = div()
            .id("browser.sidebar.create-space-icon")
            .role(Role::Button)
            .accessibility_id("browser.sidebar.create-space-icon")
            .aria_label(crate::ui::settings::strings::t("browser.space.change_icon_action"))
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
                    .child(crate::ui::settings::strings::t("browser.space.creation.title")),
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
                    .child(crate::ui::settings::strings::t("browser.space.creation.detail")),
            )
            .child(
                row("browser.sidebar.create-space-name-row").top(px(190.)).child(icon_button).child(
                    div()
                        .id("browser.sidebar.create-space-name")
                        .role(Role::TextInput)
                        .accessibility_id("browser.sidebar.create-space-name")
                        .aria_label(crate::ui::settings::strings::t("browser.space.creation.name_placeholder"))
                        .aria_value(name.read(cx).text().to_owned())
                        .absolute()
                        .left(px(34.))
                        .top(px(7.5))
                        .w(inner - px(42.))
                        .h(px(18.))
                        .text_size(px(14.))
                        .child(name),
                ),
            )
            .when(!profiles.is_empty(), |page| {
                page.child(
                    row("browser.sidebar.create-space-profile")
                        .role(Role::ComboBox)
                        .accessibility_id("browser.sidebar.create-space-profile")
                        .aria_label(crate::ui::settings::strings::t("browser.small_window.profile"))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                            this.choose_draft_profile(event.position(), window, cx);
                        }))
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
                                .child(crate::ui::settings::strings::t("browser.small_window.profile")),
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
                                .child(profile_title),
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
            })
            .child(
                row("browser.sidebar.create-space-theme")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.create-space-theme")
                    .aria_label(crate::ui::settings::strings::t("browser.space.creation.theme"))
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
                            .child(crate::ui::settings::strings::t("browser.space.creation.theme")),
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
                    .aria_label(crate::ui::settings::strings::t("browser.space.creation.create"))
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
                    .child(crate::ui::settings::strings::t("browser.space.creation.create"))
                    .when(!title_empty, |button| {
                        button.on_click(cx.listener(|this, _, window, cx| this.commit_creating_space(window, cx)))
                    }),
            )
            .child(
                div()
                    .id("browser.sidebar.create-space-cancel")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.create-space-cancel")
                    .aria_label(crate::ui::settings::strings::t("browser.chat.sign_in_cancel"))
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
                    .child(crate::ui::settings::strings::t("browser.chat.sign_in_cancel"))
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_creating_space(window, cx))),
            )
            .into_any_element()
    }
}

/// Whether a theme or icon target is the Space being set up.
pub fn is_draft(target: &str) -> bool {
    target == DRAFT_SPACE
}

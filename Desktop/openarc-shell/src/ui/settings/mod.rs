//! Settings: the AppKit interface's Settings window (`BrowserSettingsViewController` in a `SettingsWindowController`
//! with toolbar items), pane for pane. The window is 684 pt wide, its title and a row of panes on top and the pane's
//! sections under it; it opens centered over the browser window and stays with it. On Wayland the shell draws its own
//! title and close button even when the compositor leaves floating windows undecorated.
//!
//! Every setting reads and writes the AppKit interface's key in the app's defaults (`prefs`), so a change in either
//! interface shows in the other. What the shell does not act on yet still shows and is kept, as
//! docs/gpui-parity.md lists.

pub(crate) mod accounts;
pub(crate) mod advanced;
pub(crate) use advanced::{date_time, medium_date, short_date};
pub mod controls;
mod engines;
mod general;
mod icon;
#[cfg(windows)]
pub(crate) use icon::{
    apply_to_system as apply_app_icon_to_system, apply_to_windows as apply_app_icon,
    chosen_differs_from_program as app_icon_chosen,
};
pub(crate) use icon::{choose as choose_app_icon, chosen as chosen_app_icon};
pub mod import;
mod import_access;
#[cfg(not(target_os = "macos"))]
pub(crate) mod import_fixture;
mod import_secrets;
mod language;
pub(crate) mod links;
mod max;
mod max_pictures;
pub(crate) mod passwords;
pub use max::{feature_enabled as max_feature_enabled, set_features as set_max_features};
pub mod prefs;
pub(crate) mod profiles;
pub(crate) mod registry;
pub(crate) mod shortcut_catalog;
pub(crate) mod shortcuts;
pub mod strings;

use std::{collections::HashMap, sync::Arc};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle, FontWeight, Global, Role,
    ScrollHandle, SharedString, Subscription, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions,
    actions, div, point, prelude::*, px, size, svg,
};

use crate::ui::{
    symbols::{self, Weight},
    text_input::{TextInput, TextInputEvent},
    theme,
    window::{CloseTab, CloseWindow},
};
pub(crate) use advanced::import_locations;
use controls::Colors;
pub(crate) use general::relative_time;
pub(crate) use profiles::{import_site_searches_from, site_searches};
pub use strings::{t, tf, ts};

actions!(openarc, [OpenSettings]);

/// The panes, in the toolbar's order (`BrowserSettingsPane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Accounts,
    General,
    Profiles,
    Passwords,
    Max,
    Chat,
    Links,
    Shortcuts,
    Icon,
    Advanced,
}

impl Pane {
    pub const ALL: [Pane; 10] = [
        Pane::Accounts,
        Pane::General,
        Pane::Profiles,
        Pane::Passwords,
        Pane::Max,
        Pane::Chat,
        Pane::Links,
        Pane::Shortcuts,
        Pane::Icon,
        Pane::Advanced,
    ];

    /// The panes this build shows: Accounts only with the hosted service.
    pub fn available() -> Vec<Pane> {
        Self::ALL.into_iter().filter(|pane| *pane != Pane::Accounts || accounts::hosted_service_enabled()).collect()
    }

    pub fn id(self) -> &'static str {
        match self {
            Pane::Accounts => "accounts",
            Pane::General => "general",
            Pane::Profiles => "profiles",
            Pane::Passwords => "passwords",
            Pane::Max => "max",
            Pane::Chat => "chat",
            Pane::Links => "links",
            Pane::Shortcuts => "shortcuts",
            Pane::Icon => "icon",
            Pane::Advanced => "advanced",
        }
    }

    pub fn title(self) -> String {
        t(match self {
            Pane::Accounts => "browser.settings.accounts",
            Pane::General => "browser.settings.general",
            Pane::Profiles => "browser.settings.profiles",
            Pane::Passwords => "browser.settings.passwords",
            Pane::Max => "browser.max.title",
            Pane::Chat => "browser.settings.chat.section",
            Pane::Links => "browser.settings.links_tab",
            Pane::Shortcuts => "browser.settings.shortcuts",
            Pane::Icon => "browser.settings.icon_tab",
            Pane::Advanced => "browser.settings.advanced",
        })
    }

    fn symbol(self) -> &'static str {
        match self {
            Pane::Accounts => "person.crop.circle",
            Pane::General => "gearshape",
            Pane::Profiles => "person.2",
            Pane::Passwords => "key",
            Pane::Max => "sparkles",
            Pane::Chat => "text.bubble",
            Pane::Links => "link",
            Pane::Shortcuts => "keyboard",
            Pane::Icon => "app.badge",
            Pane::Advanced => "gearshape.2",
        }
    }
}

/// The open Settings window, so a second ⌘, brings it forward.
#[derive(Default)]
struct OpenWindow(Option<WindowHandle<SettingsWindow>>);

impl Global for OpenWindow {}

/// Draws the open Settings window again, for what changed outside it (the chats' account and agent).
pub fn redraw(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0) {
        handle.update(cx, |_, _, cx| cx.notify()).ok();
    }
}

fn window(cx: &App) -> Option<WindowHandle<SettingsWindow>> {
    cx.try_global::<OpenWindow>().and_then(|open| open.0)
}

/// Opens Settings on the pane with this id ("max"), for the checks; false for no such pane.
pub fn open_named(id: &str, cx: &mut App) -> bool {
    let Some(pane) = Pane::available().into_iter().find(|pane| pane.id() == id) else {
        return false;
    };
    open(Some(pane), cx);
    true
}

/// Settings ▸ Passwords' rows as the control file reads them, `host username` each: `None` while Settings is closed,
/// on another tab, or the store has not answered.
pub fn password_rows(cx: &App) -> Option<Vec<String>> {
    let handle = cx.try_global::<OpenWindow>().and_then(|open| open.0)?;
    let view = handle.read(cx).ok()?;
    let logins = view.passwords.as_ref().filter(|_| view.pane == Pane::Passwords)?;
    Some(logins.iter().map(|login| format!("{} {}", login.host(), login.username)).collect())
}

/// Presses Copy or Edit (`copy`, `edit`) on Settings ▸ Passwords' row at `index`, for the checks; false without one.
pub fn press_password_row(action: &str, index: usize, cx: &mut App) -> bool {
    let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0) else { return false };
    handle.update(cx, |view, window, cx| passwords::press_row(view, action, index, window, cx)).unwrap_or(false)
}

/// The clipboard's text, or what a check's copy keeps instead of it (`OPENARC_PARITY_CLIPBOARD=off`).
pub fn clipboard_text(cx: &mut App) -> Option<String> {
    passwords::clipboard_text(cx)
}

/// Closes the open Settings window, for the checks.
pub fn close(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0) {
        handle.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Binds ⌘, and the action that opens Settings.
pub fn install(cx: &mut App) {
    cx.on_action(|_: &OpenSettings, cx| cx.defer(|cx| open(None, cx)));
    // Other parts of the shell change settings too (the site controls, the welcome): the open window shows it. A
    // change from another process shows when the window next comes forward.
    let (sender, receiver) = async_channel::unbounded::<()>();
    openarc_native::settings::observe_defaults(move || {
        sender.try_send(()).ok();
    });
    cx.spawn(async move |cx| {
        while receiver.recv().await.is_ok() {
            while receiver.try_recv().is_ok() {}
            let handle = cx.update(|cx| cx.try_global::<OpenWindow>().and_then(|open| open.0));
            if let Some(handle) = handle {
                handle.update(cx, |view, _, cx| view.stored_changed(cx)).ok();
            }
        }
    })
    .detach();
}

/// The front browser window, which Settings opens over.
pub(super) fn front_browser_window(cx: &App) -> Option<gpui::AnyWindowHandle> {
    cx.window_stack()
        .unwrap_or_else(|| cx.windows())
        .into_iter()
        .find(|handle| handle.downcast::<crate::ui::window::BrowserWindow>().is_some())
}

/// Opens Settings on `pane` (the last one shown, or the first), or brings the open window forward.
pub fn open(pane: Option<Pane>, cx: &mut App) {
    let window_profile = super::window::windows::front_profile(cx);
    let owner_window = super::window::windows::onboarding_window(cx);
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0) {
        if handle
            .update(cx, |view, window, cx| {
                if view.window_profile != window_profile || view.owner_window != owner_window {
                    // Pending requests and password unlocks belong to the previous Settings entity.
                    window.remove_window();
                    return false;
                }
                cx.notify();
                if let Some(pane) = pane {
                    view.show(pane, window, cx);
                }
                window.activate_window();
                true
            })
            .unwrap_or(false)
        {
            return;
        }
        cx.set_global(OpenWindow(None));
    }
    let width = controls::WINDOW_WIDTH;
    let height = controls::toolbar_height() + controls::CONTENT_HEIGHT;
    let parent = front_browser_window(cx);
    let parent_frame = parent.and_then(|parent| {
        parent.update(cx, |_, window, cx| (window.bounds(), window.display(cx).map(|display| display.id()))).ok()
    });
    let (parent_bounds, display_id) = (parent_frame.map(|(bounds, _)| bounds), parent_frame.and_then(|(_, id)| id));
    let origin = match parent_bounds {
        Some(bounds) => point(
            bounds.origin.x + (bounds.size.width - px(width)) / 2.,
            bounds.origin.y + (bounds.size.height - px(height)) / 2.,
        ),
        None => point(px(200.), px(120.)),
    };
    let pane = pane.unwrap_or_else(|| Pane::available()[0]);
    let pane = pane_for_profile(pane, &window_profile);
    let active_profile = super::window::windows::front_page_profile(cx);
    let options = WindowOptions {
        // Over the browser window, on its display: its bounds count from that display.
        display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(width), px(height))))),
        // A transient toplevel keeps its own keyboard focus and floats over the browser on Wayland.
        kind: if super::wayland_popups() { gpui::WindowKind::Floating } else { gpui::WindowKind::Normal },
        window_decorations: super::wayland_popups().then_some(gpui::WindowDecorations::Client),
        titlebar: (!super::wayland_popups()).then_some(TitlebarOptions {
            title: Some(pane.title().into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(9.), px(9.))),
        }),
        is_resizable: false,
        is_minimizable: false,
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    };
    let opened = cx.open_window_sync(options, |window, cx| {
        cx.new(|cx| SettingsWindow::new(pane, window_profile, owner_window, active_profile, window, cx))
    });
    let handle = match opened {
        Ok(handle) => handle,
        Err(error) => {
            log::error!("cannot open Settings: {error:#}");
            return;
        }
    };
    cx.set_global(OpenWindow(Some(handle)));
    if let Some(parent) = parent {
        let parent_view =
            parent.update(cx, |_, window, _| crate::platform::native_view(window)).ok().flatten().unwrap_or_default();
        handle.update(cx, |_, window, _| crate::platform::attach_child_window(parent_view, window)).ok();
    }
}

pub struct SettingsWindow {
    focus: FocusHandle,
    pub(crate) pane: Pane,
    scrolls: HashMap<Pane, ScrollHandle>,
    language: language::Popover,
    /// Text fields by their place, kept across renders so typing survives a refresh.
    fields: HashMap<String, Entity<TextInput>>,
    plugin_secrets: HashMap<String, general::SecretField>,
    /// Pictures by name (app icons), drawn once.
    pictures: HashMap<String, Option<Arc<gpui::Image>>>,
    /// The command whose shortcut is being recorded, and what the last recording said.
    pub(crate) recording: Option<String>,
    pub(crate) shortcut_message: Option<String>,
    window_profile: String,
    owner_window: Option<gpui::WindowHandle<super::window::BrowserWindow>>,
    pub(crate) profile_message: Option<String>,
    /// Read once per visit for presentation only. Deletion always reads the sessions again.
    saved_space_profiles: Option<Vec<String>>,
    /// The profile whose sign-ins Passwords lists, by folder; the window's at first.
    passwords_profile: Option<String>,
    /// The profile whose search engine, new-documents app and download folder Profiles shows, by folder; the active
    /// one at first.
    settings_profile: Option<String>,
    /// The person proved it is them in this visit to Passwords (Touch ID or the Mac's password, Windows Hello).
    passwords_unlocked: bool,
    /// The sign-ins Passwords lists, once the store answered.
    passwords: Option<Vec<crate::saved_logins::SavedLogin>>,
    /// Takes the keys while a shortcut is being recorded.
    recording_focus: Option<FocusHandle>,
    _subscriptions: Vec<Subscription>,
}

fn pane_for_profile(pane: Pane, directory: &str) -> Pane {
    // The current sync client signs in the primary profile only.
    if pane == Pane::Accounts && directory != crate::profiles::WINDOW_PROFILE { Pane::General } else { pane }
}

impl SettingsWindow {
    fn new(
        pane: Pane,
        window_profile: String,
        owner_window: Option<gpui::WindowHandle<super::window::BrowserWindow>>,
        active_profile: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        window.set_window_title(&pane.title());
        let subscriptions = vec![
            cx.observe_window_activation(window, |view, window, cx| {
                if window.is_window_active() {
                    view.saved_space_profiles = None;
                }
                // Sign-ins kept in a browser window meanwhile show as Settings comes forward.
                if view.pane == Pane::Passwords && window.is_window_active() {
                    passwords::refresh(view, cx);
                }
                cx.notify();
            }),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
        ];
        let id = window.window_handle().window_id();
        window.on_window_should_close(cx, move |_, cx| {
            if cx.try_global::<OpenWindow>().and_then(|open| open.0).is_some_and(|current| current.window_id() == id) {
                cx.set_global(OpenWindow(None));
            }
            true
        });
        let mut view = Self::unshown(pane, window_profile, owner_window, active_profile, cx);
        view._subscriptions = subscriptions;
        // Give the root a dispatch path even before any field is clicked.
        window.focus(&view.focus, cx);
        if pane == Pane::Passwords {
            passwords::refresh(&mut view, cx);
        }
        view
    }

    /// A view without a window of its own, which [`registry`] reads the panes with.
    fn unshown(
        pane: Pane,
        window_profile: String,
        owner_window: Option<gpui::WindowHandle<super::window::BrowserWindow>>,
        active_profile: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle(),
            pane,
            scrolls: HashMap::new(),
            language: Default::default(),
            fields: HashMap::new(),
            plugin_secrets: HashMap::new(),
            pictures: HashMap::new(),
            recording: None,
            shortcut_message: None,
            window_profile,
            owner_window,
            profile_message: None,
            saved_space_profiles: None,
            passwords_profile: None,
            settings_profile: active_profile,
            passwords_unlocked: false,
            passwords: None,
            recording_focus: None,
            _subscriptions: Vec::new(),
        }
    }

    fn show(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let pane = pane_for_profile(pane, &self.window_profile);
        if pane == Pane::Profiles {
            self.saved_space_profiles = None;
            cx.notify();
        }
        if self.pane == pane {
            // Passwords shown again reads its sign-ins again.
            if pane == Pane::Passwords {
                passwords::refresh(self, cx);
            }
            return;
        }
        self.pane = pane;
        window.focus(&self.focus, cx);
        self.language.close(cx);
        self.recording = None;
        self.plugin_secrets.clear();
        self.drop_fields_except("plugin-secret:", &[]);
        // Leaving the tab locks the passwords again.
        self.passwords_unlocked = false;
        if pane == Pane::Passwords {
            passwords::refresh(self, cx);
        }
        window.set_window_title(&pane.title());
        cx.notify();
    }

    /// A stored setting changed, here or in another process.
    fn stored_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// Closes the window as its close button does, or hands the key on to the shortcut being recorded.
    fn close_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            cx.propagate();
            return;
        }
        crate::platform::perform_close(window, cx);
    }

    /// The text field kept under `key`, made with `text` the first time.
    pub(crate) fn field(
        &mut self,
        key: &str,
        text: &str,
        placeholder: &str,
        colors: &Colors,
        // The subscription already holds this SettingsWindow. Its callbacks can notify it directly.
        changed: impl Fn(&str, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(field) = self.fields.get(key) {
            let colors = *colors;
            field.update(cx, |field, _| {
                field.set_placeholder(placeholder.to_owned());
                style_field(field, &colors);
            });
            return field.clone();
        }
        let placeholder = placeholder.to_owned();
        let initial = text.to_owned();
        let field = cx.new(|cx| {
            let mut field = TextInput::new(placeholder, cx);
            // The panes name these themselves, by the row's title.
            if !["email", "code", "plugin-", "dictation-key"].iter().any(|named| key.starts_with(named)) {
                field.name(format!("browser.settings.{key}"), "");
            }
            field.set_text(initial, false, cx);
            field
        });
        field.update(cx, |field, _| style_field(field, colors));
        let subscription = cx.subscribe(&field, move |_, field, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed { .. }) {
                let text = field.read(cx).text().to_owned();
                changed(&text, cx);
            }
        });
        self._subscriptions.push(subscription);
        self.fields.insert(key.to_owned(), field.clone());
        field
    }

    /// Forgets the fields under `prefix` but those in `keep`, as rows that went away leave them.
    pub(crate) fn drop_fields_except(&mut self, prefix: &str, keep: &[String]) {
        self.fields.retain(|key, _| !key.starts_with(prefix) || keep.contains(key));
    }

    /// The focus a shortcut being recorded takes.
    pub(crate) fn recording_focus(&mut self, cx: &mut Context<Self>) -> FocusHandle {
        self.recording_focus.get_or_insert_with(|| cx.focus_handle()).clone()
    }

    /// A picture made once by `make` and kept under `name`.
    pub(crate) fn picture(&mut self, name: &str, make: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<gpui::Image>> {
        self.pictures
            .entry(name.to_owned())
            .or_insert_with(|| make().map(|png| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png))))
            .clone()
    }

    fn sections(
        &mut self,
        pane: Pane,
        colors: &Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match pane {
            Pane::Accounts => accounts::render(self, colors, window, cx),
            Pane::General => general::render(self, colors, window, cx),
            Pane::Profiles => profiles::render(self, colors, window, cx),
            Pane::Passwords => passwords::render(self, colors, window, cx),
            Pane::Max => max::render(self, colors, window, cx),
            Pane::Chat => advanced::render_chat(self, colors, window, cx),
            Pane::Links => links::render(self, colors, window, cx),
            Pane::Shortcuts => shortcuts::render(self, colors, window, cx),
            Pane::Icon => icon::render(self, colors, window, cx),
            Pane::Advanced => advanced::render(self, colors, window, cx),
        }
    }

    fn toolbar(&self, colors: &Colors, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let panes: Vec<_> = Pane::available()
            .into_iter()
            .filter(|pane| pane_for_profile(*pane, &self.window_profile) == *pane)
            .collect();
        let mut items = div().flex().flex_row().justify_center().gap(px(1.));
        for pane in panes {
            let title = pane.title();
            let label_width = f32::from(controls::text_width(&title, 11., FontWeight::NORMAL, window));
            let selected = pane == self.pane;
            // A toolbar item draws its symbol at the system font's 20 pt and the medium scale, its picture centered
            // 16 pt under the item's top.
            let glyph = symbols::symbol(&format!("toolbar:{}", pane.symbol()), 20., Weight::Regular);
            // The item takes whole points: its title's width rounded up and 12 pt, 55 pt at least.
            let width = (label_width.ceil() + 12.).max(55.);
            let glyph_top = px(16.) - glyph.size.height / 2.;
            // A window in the background dims its toolbar: the symbols to the secondary color, the titles a step
            // further.
            let (symbol_tint, title_tint) = match (selected, colors.active) {
                (true, true) => (colors.label, colors.label),
                (false, true) => (colors.secondary, colors.secondary),
                (true, false) => (colors.secondary, colors.secondary),
                (false, false) => (colors.secondary, colors.tertiary),
            };
            items = items.child(
                div()
                    .id(SharedString::from(format!("browser.settings.pane.{}", pane.id())))
                    .role(Role::Button)
                    .accessibility_id(SharedString::from(format!("browser.settings.pane.{}", pane.id())))
                    .aria_label(SharedString::from(title.clone()))
                    .when(selected, |item| item.aria_selected(true))
                    .w(px(width))
                    .h(px(48.))
                    .rounded(px(8.))
                    .when(selected, |item| item.bg(colors.toolbar_selection))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div().h(px(30.)).flex().items_start().justify_center().child(
                            svg()
                                .path(glyph.path)
                                .mt(glyph_top)
                                .w(glyph.size.width)
                                .h(glyph.size.height)
                                .flex_none()
                                .text_color(symbol_tint),
                        ),
                    )
                    // The title sits right under the symbol's 29 pt slot, as the toolbar item's label does.
                    .child(div().mt(px(-1.)).child(controls::text(title, 11., FontWeight::NORMAL, title_tint)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.show(pane, window, cx))),
            );
        }
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(controls::toolbar_height()))
            .bg(colors.toolbar)
            .border_b_1()
            .border_color(colors.toolbar_separator)
            // The window's title, where the system's title bar does not show it.
            .when(cfg!(target_os = "macos") || super::wayland_popups(), |toolbar| {
                toolbar.child(div().absolute().top(px(7.)).w_full().flex().justify_center().child(controls::text(
                    self.pane.title(),
                    13.,
                    FontWeight::BOLD,
                    if colors.active { colors.label } else { colors.window_title_inactive },
                )))
            })
            .when(super::wayland_popups(), |toolbar| {
                let cross = symbols::symbol("xmark", 12., Weight::Semibold);
                let hover = colors.toolbar_selection;
                toolbar
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            // A move grab takes the mouse-up away from the close button.
                            .right(px(36.))
                            .h(px(32.))
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.start_window_move()),
                    )
                    .child(
                        div()
                            .id("browser.settings.close")
                            .role(Role::Button)
                            .accessibility_id("browser.settings.close")
                            .aria_label(SharedString::from(t("browser.command_bar.close")))
                            .absolute()
                            .top(px(2.))
                            .right(px(6.))
                            .size(px(28.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |button| button.bg(hover))
                            .child(
                                svg()
                                    .path(cross.path)
                                    .w(cross.size.width)
                                    .h(cross.size.height)
                                    .text_color(colors.label),
                            )
                            .on_click(|_, window, cx| crate::platform::perform_close(window, cx)),
                    )
            })
            .child(
                div()
                    .absolute()
                    .top(px(controls::toolbar_height() - controls::TOOLBAR_ROW_HEIGHT))
                    .w_full()
                    .child(items),
            )
            .into_any_element()
    }
}

fn style_field(field: &mut TextInput, colors: &Colors) {
    field.text_color = colors.label.into();
    field.placeholder_color = colors.tertiary.into();
    field.cursor_color = theme::accent_color();
    field.truncates = true;
}

/// Whether a window is a popover of Settings, which has the keyboard while it is open.
pub(crate) fn is_popover(handle: &gpui::AnyWindowHandle) -> bool {
    handle.downcast::<language::Panel>().is_some()
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::new(window);
        let pane = self.pane;
        let sections = self.sections(pane, &colors, window, cx);
        let scroll = self.scrolls.entry(pane).or_default().clone();
        div()
            .id("browser.settings")
            .track_focus(&self.focus)
            .when(crate::ui::wayland_popups(), crate::ui::menu_owner)
            // Close Tab's and Close Window's keys close Settings, but while a shortcut is being recorded, which
            // takes the keys itself.
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_by_key(window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close_by_key(window, cx)))
            .size_full()
            .bg(colors.window)
            .font_family(theme::ui_font_family())
            .text_color(colors.label)
            .child(
                div()
                    .id(SharedString::from(format!("browser.settings.{}", pane.id())))
                    .role(Role::ScrollView)
                    // A scroll area, as the pane's `NSScrollView` reads.
                    .aria_role_description("scroll area")
                    .accessibility_id(SharedString::from(format!("browser.settings.{}", pane.id())))
                    .absolute()
                    .top(px(controls::toolbar_height()))
                    .left_0()
                    .w_full()
                    .bottom_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(
                        div()
                            .w_full()
                            .p(px(controls::CONTENT_PADDING))
                            .flex()
                            .flex_col()
                            .gap(px(controls::CONTENT_SPACING))
                            .children(sections),
                    ),
            )
            .child(self.toolbar(&colors, window, cx))
    }
}

/// A switch row for a stored flag: `BrowserSettingsViewController.toggle`. The browser windows read many of these
/// as they lay out (the bookmarks bar, the toolbar's full address), so each change draws them again.
pub(crate) fn toggle(
    id: &str,
    title_key: &str,
    detail_key: Option<&str>,
    key: &'static str,
    default: bool,
    colors: &Colors,
    after: impl Fn(bool, &mut App) + 'static,
) -> AnyElement {
    let title = t(title_key);
    let on = prefs::flag(key, default);
    let control =
        controls::switch(format!("browser.settings.{id}"), title.clone(), on, true, colors, move |value, _, cx| {
            prefs::set_flag(key, value);
            after(value, cx);
            crate::ui::window::windows::redraw_all(cx);
            refresh(cx);
        });
    controls::setting_row(Some(id), title, detail_key.map(t), control, colors).into_any_element()
}

/// A pop-up row for a stored choice: `BrowserSettingsViewController.picker`, its options by stored value and title.
#[allow(clippy::too_many_arguments)]
pub(crate) fn picker(
    id: &str,
    title_key: &str,
    detail_key: Option<&str>,
    options: Vec<(String, String)>,
    selected: Option<usize>,
    enabled: bool,
    colors: &Colors,
    window: &Window,
    choose: impl Fn(&str, &mut App) + 'static,
) -> AnyElement {
    let title = t(title_key);
    let titles: Vec<String> = options.iter().map(|(_, title)| title.clone()).collect();
    let values: Vec<String> = options.into_iter().map(|(value, _)| value).collect();
    let stored = values.clone();
    let popup = controls::popup(
        format!("browser.settings.{id}"),
        title.clone(),
        titles,
        selected,
        enabled,
        colors,
        window,
        move |index, _, cx| {
            if let Some(value) = values.get(index) {
                choose(value, cx);
                refresh(cx);
            }
        },
    );
    registry::note_values(id, &stored);
    controls::setting_row(Some(id), title, detail_key.map(t), controls::picker_column(popup), colors).into_any_element()
}

/// A pop-up row for a stored string among options of stored value and title key, `default` when none is stored.
#[allow(clippy::too_many_arguments)]
pub(crate) fn string_picker(
    id: &str,
    title_key: &str,
    detail_key: Option<&str>,
    key: &'static str,
    options: &[(&str, &str)],
    default: &str,
    colors: &Colors,
    window: &Window,
) -> AnyElement {
    let values: Vec<&str> = options.iter().map(|(value, _)| *value).collect();
    let current = prefs::choice(key, &values, default);
    let selected = values.iter().position(|value| *value == current);
    picker(
        id,
        title_key,
        detail_key,
        options.iter().map(|(value, title)| ((*value).to_owned(), t(title))).collect(),
        selected,
        true,
        colors,
        window,
        move |value, cx| {
            prefs::set_text(key, Some(value));
            // The browser windows read some of these as they lay out, such as the sidebar's side.
            crate::ui::window::windows::redraw_all(cx);
        },
    )
}

/// Redraws the open Settings window after a change it made.
pub(crate) fn refresh(cx: &mut App) {
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|open| open.0) {
        // GPUI takes a window out of the app while a control or a sheet reply updates it.
        // Notify the original window once it is back, even if another window now has focus.
        cx.defer(move |cx| {
            handle.update(cx, |_, _, cx| cx.notify()).ok();
        });
    }
}

/// Opens an address in a new tab of the front browser window, as Settings' links to the engine's own pages do.
pub(crate) fn open_url(url: &str, cx: &mut App) {
    crate::ui::window::windows::open_url_as_tab(url, cx);
}

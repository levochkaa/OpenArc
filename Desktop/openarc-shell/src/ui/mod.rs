//! The shell's views. Each holds only what it shows; the session and its rules live in
//! [`crate::session`] and the Rust core.

pub mod about;
pub mod app_menu;
pub mod assets;
pub mod boost_editor;
pub(crate) mod caption;
pub mod chat;
pub mod chrome_button;
pub mod code_editor;
pub mod command_bar;
pub mod default_browser_prompt;
pub mod dialogs;
pub mod downloads;
pub mod easel_editor;
pub(crate) mod easel_export;
pub mod fade;
pub mod favicons;
pub mod file_viewer;
pub mod find_bar;
pub mod floating_menu;
pub mod folder_icon;
#[cfg(target_os = "macos")]
pub(crate) mod forms;
pub mod icon_picker;
pub(crate) mod interface_theme;
pub mod library_glyph;
pub mod loading_indicator;
pub mod motion;
pub mod note_editor;
pub mod onboarding;
mod page_link;
#[cfg(not(target_os = "macos"))]
pub(crate) mod page_sheets;
mod page_shortcuts;
mod panel_actions;
pub mod password_prompt;
pub mod peek;
pub mod permission_prompt;
mod pictures;
pub mod pip;
pub mod plugin_view;
pub(crate) mod popup_menu;
#[cfg(target_os = "linux")]
pub(crate) mod sandbox_notice;
pub(crate) mod search_clear;
pub mod settings;
pub(crate) mod shortcut_overrides;
pub(crate) mod shortcut_text;
pub(crate) mod site_notifications;
pub mod small_window;
mod small_window_source;
pub mod space_theme;
pub(crate) mod standard_keys;
pub mod symbols;
pub(crate) mod sync;
pub mod tab_switcher;
pub mod task_manager;
pub mod text_edit;
pub mod text_input;
pub mod text_services;
pub mod theme;
pub mod theme_editor;
pub mod tooltip;
#[cfg(target_os = "macos")]
mod trace;
mod transient;
pub mod updates;
pub(crate) mod usage_mark;
pub mod web_app;
pub mod whats_new;
pub mod window;
pub mod window_controls;
pub mod zoom;

use std::rc::Rc;

use gpui::App;

use crate::{
    engine::{PageEngine, PageEvent},
    session::{Session, SessionStorage},
};
use window::Quit;

/// "cmd" on macOS, "ctrl" elsewhere.
pub fn primary_modifier() -> &'static str {
    if cfg!(target_os = "macos") { "cmd" } else { "ctrl" }
}

/// A key binding's keystrokes, made once at launch for the life of the app.
pub(crate) fn keys(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The windows' application id: their X11 class on Linux, which the desktop file's `StartupWMClass` names.
pub(crate) const APP_ID: &str = "openarc";

fn wayland_popups() -> bool {
    #[cfg(target_os = "linux")]
    return crate::platform::is_wayland();
    #[cfg(not(target_os = "linux"))]
    false
}

/// A popup whose origin is in its immediate parent's coordinates. Wayland lets
/// the compositor slide it back on screen, since clients have no global origin.
fn popup_kind(
    window: &gpui::Window,
    at: gpui::Point<gpui::Pixels>,
    origin: gpui::Point<gpui::Pixels>,
    parent_width: Option<gpui::Pixels>,
) -> gpui::WindowKind {
    if !wayland_popups() {
        return gpui::WindowKind::PopUp;
    }
    gpui::WindowKind::AnchoredPopup(wayland_popup(window.window_handle(), at, origin, parent_width))
}

/// macOS: a menu or question an agent opens while another app is in front stays under that app's windows, as a
/// pop-up's level would lift it over them.
fn under_other_apps(kind: gpui::WindowKind, cx: &App) -> gpui::WindowKind {
    if cfg!(target_os = "macos") && cx.active_window().is_none() { gpui::WindowKind::Normal } else { kind }
}

/// A borderless panel whose top left is relative to its owner. The anchor
/// must lie inside the parent even if a shadow or the panel extends beyond it.
fn panel_kind(window: &gpui::Window, origin: gpui::Point<gpui::Pixels>) -> gpui::WindowKind {
    popup_kind(window, window.viewport_size().center(), origin, None)
}

/// Independent windows that need their own keyboard focus. A regular PopUp
/// would become a tiled toplevel on Wayland.
fn floating_kind() -> gpui::WindowKind {
    if wayland_popups() { gpui::WindowKind::Floating } else { gpui::WindowKind::PopUp }
}

fn wayland_popup(
    parent: gpui::AnyWindowHandle,
    at: gpui::Point<gpui::Pixels>,
    origin: gpui::Point<gpui::Pixels>,
    parent_width: Option<gpui::Pixels>,
) -> gpui::popup::PopupOptions {
    use gpui::popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions};
    use gpui::{Bounds, px, size};

    let mut anchor_rect = Bounds::new(at, size(px(1.), px(1.)));
    let mut anchor = PopupAnchor::TopLeft;
    let mut constraint_adjustment = PopupConstraintAdjustment::SLIDE_X | PopupConstraintAdjustment::SLIDE_Y;
    if let Some(width) = parent_width {
        // Flip a submenu across the full width of its parent at the right screen edge.
        anchor_rect.origin.x -= width;
        anchor_rect.size.width = width;
        anchor = PopupAnchor::TopRight;
        constraint_adjustment |= PopupConstraintAdjustment::FLIP_X;
    }
    PopupOptions {
        parent,
        anchor_rect,
        anchor,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment,
        offset: origin - at,
        // These windows can open after mouse-up, when a grab is no longer valid.
        grab: false,
    }
}

#[test]
fn wayland_places_popups_relative_to_the_control_and_flips_only_submenus() {
    use gpui::{
        WindowHandle, WindowId, point,
        popup::{PopupAnchor, PopupConstraintAdjustment},
        px,
    };
    let parent = WindowHandle::<window::BrowserWindow>::new(WindowId::from(1_u64)).into();
    let at = point(px(200.), px(50.));
    let origin = point(px(180.), px(-5.));
    let picker = wayland_popup(parent, at, origin, None);
    assert_eq!(picker.parent, parent);
    assert_eq!(picker.anchor_rect.origin + picker.offset, origin);
    assert!(!picker.grab);
    assert!(!picker.constraint_adjustment.contains(PopupConstraintAdjustment::FLIP_X));
    let submenu = wayland_popup(parent, at, at, Some(px(192.)));
    assert_eq!(submenu.anchor, PopupAnchor::TopRight);
    assert_eq!(submenu.anchor_rect.left(), px(8.));
    assert_eq!(submenu.anchor_rect.right(), at.x);
    assert!(submenu.constraint_adjustment.contains(PopupConstraintAdjustment::FLIP_X));
}

fn menu_owner<T: gpui::InteractiveElement>(element: T) -> T {
    #[cfg(target_os = "linux")]
    let element = element.capture_any_mouse_down(|_, window, cx| {
        popup_menu::dismiss_menu(cx);
        transient::dismiss(window.window_handle().window_id(), true, cx);
    });
    // The system closes its own menus; one an agent opened is the shell's.
    #[cfg(target_os = "macos")]
    let element = element.capture_any_mouse_down(|_, _, cx| popup_menu::dismiss_shown(cx));
    element
}

/// Some Linux window managers substitute "Unnamed Window" for an empty title.
fn window_title(title: &str) -> &str {
    if cfg!(target_os = "linux") && title.trim().is_empty() { "OpenArc" } else { title }
}

/// Binds the shell's keys and sets its menus.
pub fn install(cx: &mut App) {
    if wayland_popups() {
        #[cfg(target_os = "linux")]
        crate::platform::wayland::install_clipboard(cx);
        transient::install(cx);
    }
    // Windows: the process and its windows take OpenArc's AppUserModelID before any window opens, so the taskbar
    // groups them with the installer's shortcuts and notifications carry the app's name and, from the release's
    // PNG beside the program, its icon (GPUI registers the AppUserModelID with both).
    #[cfg(windows)]
    {
        if let Some(icon) = about::packaged_file(about::PACKAGED_ICON) {
            // SAFETY: Windows' environment is safe to change while other threads run.
            unsafe { std::env::set_var("GPUI_NOTIFICATION_ICON", icon) };
        }
        match web_app::taskbar_identity() {
            Some((identifier, name)) => cx.set_app_identity(&identifier, &name),
            None => cx.set_app_identity(openarc_native::app_id(), openarc_native::app_id()),
        }
        // What the system draws of the app besides its windows' own icons (the taskbar's buttons, the Start menu's
        // entry) shows the icon chosen in Settings ▸ Appearance: a shortcut a new install wrote takes it again here.
        settings::apply_app_icon_to_system(false);
        // The windows start with the program's icon. One chosen in Settings ▸ Appearance goes on as a browser window
        // opens, and on its class, which every later window takes its icon from.
        if settings::app_icon_chosen() {
            cx.observe_new(|_: &mut window::BrowserWindow, _, cx| cx.defer(|_| settings::apply_app_icon())).detach();
        }
    }
    // Linux: notifications carry the app's name, and its icon and desktop entry by the id the packages install them
    // under.
    #[cfg(target_os = "linux")]
    cx.set_app_identity(APP_ID, "OpenArc");
    theme::choose_ui_font(cx);
    // Settings ▸ Appearance, as the Mac app applies it; windows follow through their appearance.
    openarc_native::follow_appearance_preference();
    bind_keys(cx);
    easel_editor::load_fonts(cx);
    install_window_actions(cx);
    // The same from any app, on the Mac, while Settings ▸ Links' switch is on: the launcher takes the typing over
    // the app in front.
    #[cfg(target_os = "macos")]
    {
        let (pressed, presses) = async_channel::unbounded::<()>();
        openarc_native::on_small_window_hot_key(move || {
            pressed.try_send(()).ok();
        });
        cx.spawn(async move |cx| {
            while presses.recv().await.is_ok() {
                cx.update(small_window::launch);
            }
        })
        .detach();
    }
    cx.on_action(|_: &app_menu::DockNewTab, cx| cx.defer(window::windows::new_tab_from_elsewhere));
    cx.on_action(|_: &app_menu::DockNewWindow, cx| cx.defer(window::windows::new_window));
    app_menu::set_dock_menu(cx);
    window::favorite_numbers::install(cx);
    #[cfg(windows)]
    app_menu::set_jump_list();
    settings::install(cx);
    dialogs::install(cx);
    // The native chat host opens its private socket when it starts.
    crate::agent::install(cx);
    // The chats, their agent and its sign-in, which every window's panel shows.
    chat::available(cx);
    about::install(cx);
    #[cfg(target_os = "macos")]
    trace::install(cx);
    crate::content_blocking::schedule_updates(cx);
    onboarding::install(cx);
    window::menu_commands::install(cx);
    text_services::install(cx);
    window::menu_commands::note_launch();
    task_manager::install(cx);
    window::install_max(cx);
    cx.on_action(|_: &Quit, cx| {
        // A Settings or small window may have the keyboard while a browser window downloads a file.
        cx.defer(|cx| {
            if window::windows::handles(cx).is_empty() {
                cx.quit();
            } else {
                window::windows::quit_on_request(cx);
            }
        });
    });
    let app = cx.to_async();
    openarc_native::on_quit_event(move || {
        app.spawn(async move |cx| cx.update(window::windows::quit_on_request)).detach();
    });
    cx.on_action(|_: &window::HideApp, cx| cx.hide());
    cx.on_action(|_: &window::HideOtherApps, cx| cx.hide_other_apps());
    cx.on_action(|_: &window::ShowAllApps, cx| cx.unhide_other_apps());
    cx.on_action(|_: &window::BringAllToFront, cx| cx.activate(true));
    // The link that starts the app comes before the first window: it waits for it.
    openarc_native::page_tools::capture_links();
    cx.set_global(theme::ThemeFonts::default());
    #[cfg(target_os = "macos")]
    window::start_addon_updates(cx);
    app_menu::set(&app_menu::MenuState { sidebar_visible: true, ..Default::default() }, cx);
    pip::start(cx);
    window::watch_unrequested_devtools(cx);
    // Preferences another thread changes reach their observers here, on the main thread (Windows, Linux).
    let (sender, receiver) = async_channel::unbounded::<Box<dyn FnOnce() + Send>>();
    openarc_native::settings::set_main_thread_dispatch(move |work| {
        sender.try_send(work).ok();
    });
    cx.spawn(async move |_| {
        while let Ok(work) = receiver.recv().await {
            work();
        }
    })
    .detach();
    // The app's own appearance from the start (the Mac's shim sets it as the app launches).
    #[cfg(not(target_os = "macos"))]
    crate::platform::set_app_appearance(
        settings::prefs::choice(settings::prefs::key::APPEARANCE, &["system", "light", "dark"], "system"),
        cx,
    );
}

/// What the app does with its windows wherever the keyboard is.
pub(crate) fn install_window_actions(cx: &mut App) {
    cx.on_action(|_: &small_window::NewSmallWindow, cx| cx.defer(small_window::launch));
    cx.on_action(|_: &small_window::ShowSmallWindows, cx| cx.defer(small_window::show_all));
    cx.on_action(|_: &small_window::CloseSmallWindows, cx| cx.defer(small_window::close_all));
    cx.on_action(|_: &window::windows::NewIncognitoWindow, cx| cx.defer(window::windows::new_incognito_window));
    cx.on_action(|_: &window::windows::NewBlankWindow, cx| cx.defer(window::windows::new_blank_window));
    cx.on_action(|action: &app_menu::OpenMobileTab, cx| {
        let url = action.0.clone();
        cx.defer(move |cx| window::windows::open_mobile_tab(&url, cx));
    });
    cx.on_action(|_: &app_menu::ToggleSidebarPosition, cx| {
        settings::prefs::set_sidebar_on_right(!settings::prefs::sidebar_on_right());
        window::windows::redraw_all(cx);
        settings::refresh(cx);
    });
    // After the window the action came through is done with it.
    cx.on_action(|_: &window::windows::NewWindow, cx| cx.defer(window::windows::new_window));
}

/// The shell's keys, then the shortcuts the person recorded over them (Settings ▸ Shortcuts).
pub(crate) fn bind_keys(cx: &mut App) {
    use standard_keys::Keep;

    let primary = primary_modifier();
    // Windows and Linux: the browser keys people know from other browsers, which take the keys they share with the
    // shell's other bindings.
    let standard = standard_keys::bindings(&settings::shortcuts::overridden_commands(), cx);
    let leave = |bindings: Vec<gpui::KeyBinding>| -> Vec<gpui::KeyBinding> {
        bindings.into_iter().filter(|binding| !standard_keys::replaces(binding, &standard)).collect()
    };
    let mut page = Vec::new();
    let window_keys = leave(window::key_bindings(primary));
    page.extend(window_keys.iter().cloned().map(|binding| (binding, Keep::Reserved)));
    standard_keys::bind_shell_keys(cx, window_keys);
    cx.bind_keys(window::folder_preview_key_bindings());
    cx.bind_keys(text_input::key_bindings(primary));
    cx.bind_keys(code_editor::key_bindings(primary));
    cx.bind_keys(window::chat_view_key_bindings(primary));
    cx.bind_keys(boost_editor::key_bindings());
    cx.bind_keys(command_bar::key_bindings());
    cx.bind_keys(find_bar::key_bindings());
    cx.bind_keys(icon_picker::key_bindings());
    cx.bind_keys(theme_editor::key_bindings());
    cx.bind_keys(floating_menu::key_bindings());
    let switcher = tab_switcher::key_bindings();
    page.extend(switcher.iter().cloned().map(|binding| (binding, Keep::Reserved)));
    cx.bind_keys(switcher);
    cx.bind_keys(leave(small_window::key_bindings(primary)));
    cx.bind_keys(peek::key_bindings(primary));
    cx.bind_keys(file_viewer::key_bindings(primary));
    cx.bind_keys(web_app::key_bindings(primary));
    let menu = leave(app_menu::key_bindings(primary));
    for binding in &menu {
        if page_shortcuts::return_unhandled_menu_key(binding) {
            page.push((binding.clone(), Keep::Unhandled));
        }
    }
    standard_keys::bind_shell_keys(cx, menu);
    page.extend(standard.iter().map(|key| (key.binding.clone(), key.keep)));
    cx.bind_keys(
        standard.iter().filter(|key| key.keep != Keep::PageOnly).map(|key| key.binding.clone()).collect::<Vec<_>>(),
    );
    // After the menus' keys: a binding of no context ranks with the deepest context's, the later one first, so ⌘B,
    // which shows the chat elsewhere, sets bold in a note and an Easel's text as Format ▸ Bold does in the Mac app's.
    cx.bind_keys(note_editor::key_bindings(primary));
    cx.bind_keys(easel_editor::key_bindings(primary));
    let overrides = shortcut_overrides::bindings(cx);
    // Explicit assignments also work in engines without callbacks for unhandled keys.
    page.extend(overrides.iter().cloned().map(|binding| (binding, Keep::Reserved)));
    if cfg!(any(target_os = "windows", target_os = "linux")) {
        let keys = cx.default_global::<page_shortcuts::PageShortcuts>();
        keys.replace(page);
        keys.add_panels(primary, &overrides);
    }
    standard_keys::bind_shell_keys(cx, overrides);
}

/// Opens the app's first browser window on `session`, and the windows besides it the last run left open; the app
/// quits when its last window closes. With `activate` false the app stays in the background and the windows open
/// behind other apps' windows.
pub fn open_window(
    session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    engine: Rc<dyn PageEngine>,
    events: async_channel::Receiver<PageEvent>,
    activate: bool,
    cx: &mut App,
) -> anyhow::Result<()> {
    // After an update the sidebar offers the new version's notes; asked before the welcome marks a new profile done.
    whats_new::record_launch();
    // The welcome, for someone new: a session of a tab at most.
    let (private, requests) = crate::instance::initial_requests(session.tabs().is_empty());
    let welcome = !private && onboarding::should_open_at_launch(session.tabs().len() <= 1);
    if let Some(keys) = cx.try_global::<page_shortcuts::PageShortcuts>() {
        keys.install(engine.as_ref());
    }
    let first = if private {
        window::windows::FirstWindow::Incognito
    } else {
        window::windows::FirstWindow::Profile { welcome }
    };
    window::windows::open_first(session, storage, engine, events, activate, first, cx)?;
    crate::instance::listen(requests, cx);
    // The plugins that are on start with the browser's windows.
    crate::plugins::start(cx);
    if welcome {
        onboarding::open_welcome(cx);
    }
    if !private && activate && crate::launch::may_change_system_handlers() {
        default_browser_prompt::start(cx);
    }
    Ok(())
}

/// Opens an installed site's app instead of the browser's windows; the app quits when its window closes.
pub fn open_web_app(
    configuration: openarc_core::web_apps::WebAppConfiguration,
    engine: Rc<dyn PageEngine>,
    events: async_channel::Receiver<PageEvent>,
    activate: bool,
    cx: &mut App,
) {
    if cx.has_global::<page_shortcuts::PageShortcuts>() {
        let overrides = shortcut_overrides::bindings(cx);
        let keys = cx.global_mut::<page_shortcuts::PageShortcuts>();
        keys.restrict_to_web_app(primary_modifier(), &overrides);
        keys.install(engine.as_ref());
    }
    window::windows::open_web_app(configuration, engine, events, activate, cx);
}

/// The display of the app's window in front, where AppKit opens a new window or panel (`NSScreen.main`, the key
/// window's screen); the main display without a window.
/// A parity run's copy (`--parity-background`) opens its first window on the run's own display
/// (`OPENARC_PARITY_DISPLAY`, docs/gpui-parity.md).
pub(crate) fn front_display(cx: &mut gpui::App) -> Option<std::rc::Rc<dyn gpui::PlatformDisplay>> {
    let front = cx.active_window().or_else(|| cx.window_stack().and_then(|stack| stack.first().copied()));
    front
        .and_then(|window| window.update(cx, |_, window, cx| window.display(cx)).ok().flatten())
        .or_else(|| parity_display(cx))
        .or_else(|| cx.primary_display())
}

/// A picture GPUI rendered off screen, which it hands over as BGRA, as the `image` crate's RGBA picture.
pub(crate) fn rgba_picture(picture: gpui::BgraImage) -> Option<image::RgbaImage> {
    let size = picture.size();
    let mut pixels = picture.into_bytes();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    image::RgbaImage::from_raw(u32::try_from(size.width.0).ok()?, u32::try_from(size.height.0).ok()?, pixels)
}

/// A parity run's own display, where its copy's windows open; none outside a run.
pub(crate) fn parity_display(cx: &gpui::App) -> Option<std::rc::Rc<dyn gpui::PlatformDisplay>> {
    if !crate::launch::args().into_iter().any(|argument| argument == "--parity-background") {
        return None;
    }
    let id: u64 = std::env::var("OPENARC_PARITY_DISPLAY").ok()?.parse().ok()?;
    cx.displays().into_iter().find(|display| u64::from(display.id()) == id)
}

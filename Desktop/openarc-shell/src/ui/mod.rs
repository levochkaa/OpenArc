//! The shell's views. Each holds only what it shows; the session and its rules live in
//! [`crate::session`] and the Rust core.

pub mod app_menu;
pub mod assets;
pub mod boost_editor;
pub mod chrome_button;
pub mod code_editor;
pub mod command_bar;
pub mod downloads;
pub mod easel_editor;
pub mod favicons;
pub mod find_bar;
pub mod floating_menu;
pub mod folder_icon;
pub mod icon_picker;
pub mod library_glyph;
pub mod loading_indicator;
pub mod motion;
pub mod note_editor;
pub mod password_prompt;
pub mod permission_prompt;
pub mod space_theme;
pub mod symbols;
pub mod tab_switcher;
pub mod text_input;
pub mod theme;
pub mod theme_editor;
pub mod tooltip;
pub mod window;
pub mod window_controls;

use std::rc::Rc;

use gpui::{App, AppContext as _, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, px, size};

use crate::{
    engine::{PageEngine, PageEvent},
    session::{Session, SessionStorage},
};
use window::{BrowserWindow, Quit};

/// "cmd" on macOS, "ctrl" elsewhere.
pub fn primary_modifier() -> &'static str {
    if cfg!(target_os = "macos") { "cmd" } else { "ctrl" }
}

/// A key binding's keystrokes, made once at launch for the life of the app.
pub(crate) fn keys(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// Binds the shell's keys and sets its menus.
pub fn install(cx: &mut App) {
    theme::choose_ui_font(cx);
    let primary = primary_modifier();
    cx.bind_keys(window::key_bindings(primary));
    cx.bind_keys(text_input::key_bindings(primary));
    cx.bind_keys(code_editor::key_bindings(primary));
    cx.bind_keys(boost_editor::key_bindings());
    cx.bind_keys(note_editor::key_bindings(primary));
    cx.bind_keys(easel_editor::key_bindings(primary));
    easel_editor::load_fonts(cx);
    cx.bind_keys(command_bar::key_bindings());
    cx.bind_keys(find_bar::key_bindings());
    cx.bind_keys(icon_picker::key_bindings());
    cx.bind_keys(theme_editor::key_bindings());
    cx.bind_keys(floating_menu::key_bindings());
    cx.bind_keys(tab_switcher::key_bindings());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys(app_menu::key_bindings(primary));
    cx.on_action(|_: &window::HideApp, cx| cx.hide());
    cx.on_action(|_: &window::HideOtherApps, cx| cx.hide_other_apps());
    cx.on_action(|_: &window::ShowAllApps, cx| cx.unhide_other_apps());
    cx.on_action(|_: &window::BringAllToFront, cx| cx.activate(true));
    app_menu::set(&app_menu::MenuState { sidebar_visible: true, ..Default::default() }, cx);
}

/// Opens a browser window on `session`; the app quits when its last window closes. With `activate`
/// false the app stays in the background and the window opens behind other apps' windows.
pub fn open_window(
    session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    engine: Rc<dyn PageEngine>,
    events: async_channel::Receiver<PageEvent>,
    activate: bool,
    cx: &mut App,
) -> anyhow::Result<()> {
    let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // macOS draws its window controls over the sidebar; elsewhere the system's title bar stays.
        titlebar: Some(TitlebarOptions {
            title: Some("OpenArc".into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_min_size: Some(size(px(470.), px(382.))),
        // A window in the background keeps its motion at the display's rate, as the AppKit window does.
        inactive_frame_interval: None,
        ..WindowOptions::default()
    };
    let window = cx.open_window(options, |window, cx| {
        cx.new(|cx| BrowserWindow::new(session, storage, engine, events, window, cx))
    })?;
    // The session is saved when the window goes, as when the app quits.
    window.update(cx, |_, window, cx| {
        let view = cx.entity();
        window.on_window_should_close(cx, move |_, cx| {
            view.update(cx, |view, cx| {
                view.save_notes(cx);
                view.save_easels(cx);
                view.save_now();
                view.release_pages();
            });
            true
        });
        // The window draws its own controls in the sidebar.
        crate::platform::hide_system_window_buttons(window);
        if !activate {
            crate::platform::send_to_back(window);
        }
    })?;
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    cx.on_app_quit(move |cx| {
        window
            .update(cx, |view, _, cx| {
                view.save_notes(cx);
                view.save_easels(cx);
                view.save_now();
                view.release_pages();
            })
            .ok();
        async {}
    })
    .detach();
    if activate {
        cx.activate(true);
    }
    Ok(())
}

//! The shell's views. Each holds only what it shows; the session and its rules live in
//! [`crate::session`] and the Rust core.

pub mod assets;
pub mod chrome_button;
pub mod command_bar;
pub mod favicons;
pub mod find_bar;
pub mod folder_icon;
pub mod icon_picker;
pub mod loading_indicator;
pub mod motion;
pub mod space_theme;
pub mod symbols;
pub mod text_input;
pub mod theme;
pub mod tooltip;
pub mod window;
pub mod window_controls;

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Bounds, Menu, MenuItem, OsAction, TitlebarOptions, WindowBounds, WindowOptions, point, px,
    size,
};

use crate::{
    engine::{PageEngine, PageEvent},
    session::{Session, SessionStorage},
};
use window::{
    BrowserWindow, CloseTab, FindInPage, GoBack, GoForward, NewTab, NextSpace, OpenLocation, PreviousSpace, Quit,
    Reload, ToggleSidebar,
};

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
    cx.bind_keys(command_bar::key_bindings());
    cx.bind_keys(find_bar::key_bindings());
    cx.bind_keys(icon_picker::key_bindings());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus(vec![
        Menu::new("OpenArc").items([MenuItem::action("Quit OpenArc", Quit)]),
        Menu::new("File").items([
            MenuItem::action("New Tab", NewTab),
            MenuItem::action("Open Location…", OpenLocation),
            MenuItem::separator(),
            MenuItem::action("Close Tab", CloseTab),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", text_input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", text_input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", text_input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", text_input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Find…", FindInPage),
        ]),
        Menu::new("View")
            .items([MenuItem::action("Reload Page", Reload), MenuItem::action("Toggle Sidebar", ToggleSidebar)]),
        Menu::new("History").items([MenuItem::action("Back", GoBack), MenuItem::action("Forward", GoForward)]),
        Menu::new("Spaces")
            .items([MenuItem::action("Next Space", NextSpace), MenuItem::action("Previous Space", PreviousSpace)]),
    ]);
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
            view.update(cx, |view, _| {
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
            .update(cx, |view, _, _| {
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

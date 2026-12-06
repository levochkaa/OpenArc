//! An installed site's own window, as the AppKit interface's `BrowserWebAppRootView`: the site's page in a rounded
//! frame 8 pt inside the window, under a toolbar with the window controls, Back and Reload at its leading end, the
//! page's title in its middle and Extensions and More at its trailing end. The app's launcher starts the browser
//! with `--web-app-bundle=<the app's bundle>`; the app's pages keep their data apart from the browser's (its own
//! runtime suffix) and its session in memory, as AppKit's ephemeral one. A page the site opens shows in the window
//! over the one that opened it, and closing the last page closes the window.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Bounds, Context, FocusHandle, Focusable, InteractiveElement as _, KeyBinding, Menu, MenuItem,
    OsAction, Pixels, Role, SharedString, Task, TitlebarOptions, Window, WindowBounds, WindowControlArea,
    WindowOptions, actions, div, point, prelude::*, px, size,
};
use openarc_core::web_apps::WebAppConfiguration;

use crate::{
    engine::{PageCommand, PageEngine, PageEvent, PageId},
    platform::PageSurface,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        settings::strings::{t, tf},
        text_input,
        theme::{self, Theme},
        window::{CloseTab, CloseWindow, CopyUrl, FindInPage, GoBack, GoForward, Quit, Reload, StopLoading},
        window_controls,
    },
};

actions!(
    openarc,
    [
        ShowWebAppInfo,
        OpenWebAppInBrowser,
        UninstallWebApp,
        ToggleWebAppToolbarInFullScreen,
        ToggleWebAppFullUrls,
        ForceReloadWebApp
    ]
);

const KEY_CONTEXT: &str = "WebApp";
/// The page's frame and the toolbar sit this far inside the window.
const EDGE: Pixels = px(8.);
const TOOLBAR_HEIGHT: Pixels = px(28.);
/// The toolbar's buttons from its ends, and between them.
const TOOLBAR_PADDING: Pixels = px(6.);
const BUTTON_SPACING: Pixels = px(6.);
/// The title: at most this wide, and this far clear of the buttons on its widest side.
const TITLE_MAX_WIDTH: Pixels = px(420.);
const TITLE_PADDING: Pixels = px(24.);
const TITLE_HEIGHT: Pixels = px(17.);
const WINDOW_SIZE: (f32, f32) = (1120., 760.);
const MIN_SIZE: (f32, f32) = (720., 480.);
/// The Dock icon's canvas, as an application icon's.
#[cfg(target_os = "macos")]
const APPLICATION_ICON_SIZE: f64 = 512.;
/// Stop replaces Reload once a page has loaded this long.
const STOP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    vec![KeyBinding::new(crate::ui::keys(format!("{primary}-shift-r")), ForceReloadWebApp, Some(KEY_CONTEXT))]
}

/// The app's two settings, kept per app in the defaults as AppKit keeps them (`BrowserWebAppPreferences`).
fn toolbar_in_full_screen_key(identifier: &str) -> String {
    format!("browser.webApp.{identifier}.alwaysShowsToolbarInFullscreen")
}

fn full_urls_key(identifier: &str) -> String {
    format!("browser.webApp.{identifier}.alwaysShowsFullURLs")
}

/// Opens the app's window on its start page, centered, and quits once it closes. With `activate` false the app
/// stays in the background and the window opens behind other apps'.
pub fn open(configuration: WebAppConfiguration, engine: Rc<dyn PageEngine>, activate: bool, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(configuration.name.clone().into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        inactive_frame_interval: None,
        ..WindowOptions::default()
    };
    #[cfg(target_os = "macos")]
    openarc_native::web_app::set_application_icon(&configuration.bundle_path, APPLICATION_ICON_SIZE);
    set_menus(&configuration, cx);
    let (sender, receiver) = async_channel::unbounded();
    let opened =
        cx.open_window(options, |window, cx| cx.new(|cx| WebApp::new(configuration, engine, receiver, window, cx)));
    let handle = match opened {
        Ok(handle) => handle,
        Err(error) => {
            log::error!("cannot open the app's window: {error:#}");
            cx.quit();
            return;
        }
    };
    handle
        .update(cx, |view, window, cx| {
            let entity = cx.entity().downgrade();
            let id = entity.entity_id();
            crate::ui::window::windows::add_page_owner(
                id,
                move |page, cx| entity.upgrade().is_some_and(|view| view.read(cx).owns_page(page)),
                sender,
                cx,
            );
            let entity = cx.entity();
            window.on_window_should_close(cx, move |_, cx| {
                entity.update(cx, |view, cx| view.close_pages(cx));
                true
            });
            crate::platform::hide_system_window_buttons(window);
            if !activate {
                crate::platform::send_to_back(window);
            }
            view.focus_page(window, cx);
        })
        .ok();
    if activate {
        cx.activate(true);
    }
}

/// The app's menus, as AppKit's `installWebAppMainMenu`: the app's own name, no tabs, Spaces or sidebar.
fn set_menus(configuration: &WebAppConfiguration, cx: &mut App) {
    let toolbar = openarc_native::defaults_bool(&toolbar_in_full_screen_key(&configuration.identifier), false);
    let full_urls = openarc_native::defaults_bool(&full_urls_key(&configuration.identifier), false);
    let name = configuration.name.clone();
    cx.set_menus(vec![
        Menu::new(name.clone()).items([
            MenuItem::action(t("browser.web_app.info_action"), ShowWebAppInfo),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", gpui::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(format!("Hide {name}"), crate::ui::window::HideApp),
            MenuItem::action("Hide Others", crate::ui::window::HideOtherApps),
            MenuItem::action("Show All", crate::ui::window::ShowAllApps),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {name}"), Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action(t("browser.web_app.open_in_browser_action"), OpenWebAppInBrowser),
            MenuItem::separator(),
            // Printing goes through the engine's print preview, which the shell cannot show yet.
            MenuItem::action("Print", crate::ui::app_menu::Unavailable("Print")).disabled(true),
            MenuItem::separator(),
            MenuItem::action(t("browser.web_app.close_window_action"), CloseTab),
        ]),
        Menu::new("Edit").items([
            // A page undoes its own typing: its view takes ⌘Z before the menu.
            MenuItem::action("Undo", crate::ui::app_menu::Unavailable("Undo")).disabled(true),
            MenuItem::action("Redo", crate::ui::app_menu::Unavailable("Redo")).disabled(true),
            MenuItem::separator(),
            MenuItem::os_action("Cut", text_input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", text_input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", text_input::Paste, OsAction::Paste),
            MenuItem::action("Paste and Match Style", crate::ui::app_menu::Unavailable("Paste and Match Style"))
                .disabled(true),
            MenuItem::separator(),
            MenuItem::os_action("Select All", text_input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Find").items([
                MenuItem::action("Find…", FindInPage),
                MenuItem::action("Find Next", crate::ui::app_menu::Unavailable("Find Next")).disabled(true),
                MenuItem::action("Find Previous", crate::ui::app_menu::Unavailable("Find Previous")).disabled(true),
            ])),
        ]),
        Menu::new("View").items([
            MenuItem::action("Refresh the Page", Reload),
            MenuItem::action("Force Refresh the Page", ForceReloadWebApp),
            MenuItem::separator(),
            MenuItem::action(t("browser.web_app.always_show_toolbar_in_fullscreen"), ToggleWebAppToolbarInFullScreen)
                .checked(toolbar),
            MenuItem::action(t("browser.web_app.always_show_full_urls"), ToggleWebAppFullUrls).checked(full_urls),
        ]),
        Menu::new("View History")
            .items([MenuItem::action("Go Back", GoBack), MenuItem::action("Go Forward", GoForward)]),
        Menu::new("Window").items([
            // AppKit adds Minimize All and Zoom All as their Option alternates.
            MenuItem::os_action("Minimize Window", crate::ui::window::MinimizeWindow, OsAction::Minimize),
            MenuItem::os_action("Zoom", crate::ui::window::ZoomWindow, OsAction::Zoom),
            MenuItem::separator(),
            MenuItem::os_action("Bring All to Front", crate::ui::window::BringAllToFront, OsAction::BringAllToFront),
        ]),
    ]);
}

/// One page of the app: the site's, or one it opened over it.
struct Page {
    id: PageId,
    surface: PageSurface,
    url: String,
    title: String,
    can_go_back: bool,
    loading_since: Option<std::time::Instant>,
}

pub struct WebApp {
    configuration: WebAppConfiguration,
    engine: Rc<dyn PageEngine>,
    /// The pages, the one shown last.
    pages: Vec<Page>,
    focus_handle: FocusHandle,
    /// Redraws once a load has gone on long enough for Stop.
    stop_timer: Option<Task<()>>,
    _events: Task<()>,
}

impl WebApp {
    fn new(
        configuration: WebAppConfiguration,
        engine: Rc<dyn PageEngine>,
        events: async_channel::Receiver<PageEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update_in(cx, |this, window, cx| this.page_event(event, window, cx)).is_err() {
                    break;
                }
            }
        });
        let start = configuration.start_url.clone();
        let mut this = Self {
            configuration,
            engine,
            pages: Vec::new(),
            focus_handle: cx.focus_handle(),
            stop_timer: None,
            _events: events,
        };
        this.create_page(&start, window, cx);
        this
    }

    fn create_page(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(surface) = self.surface(window, cx) else { return };
        let size = window.viewport_size();
        // SAFETY: the surface's handle is live while the surface is.
        let page = unsafe {
            self.engine.create_page_in_profile(
                surface.parent(),
                (f32::from(size.width) as i32, f32::from(size.height) as i32),
                url,
                false,
                None,
            )
        };
        if let Some(page) = page {
            surface.set_page(page, self.engine.clone());
            self.push(page, surface, url);
        }
    }

    fn surface(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<PageSurface> {
        match PageSurface::new(window, cx, reserve_shortcuts) {
            Ok(surface) => {
                surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
                Some(surface)
            }
            Err(error) => {
                log::error!("no page surface: {error:#}");
                None
            }
        }
    }

    fn push(&mut self, id: PageId, surface: PageSurface, url: &str) {
        if let Some(shown) = self.pages.last() {
            self.engine.set_hidden(shown.id, true);
        }
        self.pages.push(Page {
            id,
            surface,
            url: url.to_owned(),
            title: String::new(),
            can_go_back: false,
            loading_since: None,
        });
    }

    /// Whether an engine event about `page` is this window's.
    pub fn owns_page(&self, page: PageId) -> bool {
        self.pages.iter().any(|own| own.id == page)
    }

    fn page_mut(&mut self, page: PageId) -> Option<&mut Page> {
        self.pages.iter_mut().find(|own| own.id == page)
    }

    fn page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PageEvent::AddressChanged(page, url) => {
                if let Some(page) = self.page_mut(page) {
                    page.url = url;
                }
            }
            PageEvent::TitleChanged(page, title) => {
                if let Some(page) = self.page_mut(page) {
                    page.title = title;
                }
            }
            PageEvent::LoadingChanged { page, loading, can_go_back, .. } => {
                if let Some(page) = self.page_mut(page) {
                    page.can_go_back = can_go_back;
                    page.loading_since = loading.then(|| page.loading_since.unwrap_or_else(std::time::Instant::now));
                }
                if loading {
                    self.stop_timer = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(STOP_DELAY).await;
                        this.update(cx, |_, cx| cx.notify()).ok();
                    }));
                }
            }
            PageEvent::Created(page) => {
                if let Some(own) = self.pages.iter().find(|own| own.id == page) {
                    own.surface.page_created();
                }
            }
            PageEvent::OpenRequested { url, .. } => self.create_page(&url, window, cx),
            PageEvent::Opened { page, url, .. } => match self.surface(window, cx) {
                // SAFETY: the surface's handle is live while the surface is.
                Some(surface) if unsafe { self.engine.attach_page(page, surface.parent()) } => {
                    surface.set_page(page, self.engine.clone());
                    self.engine.set_hidden(page, false);
                    self.push(page, surface, &url);
                }
                _ => self.engine.close(page),
            },
            PageEvent::Closed(page) => {
                if let Some(index) = self.pages.iter().position(|own| own.id == page) {
                    let gone = self.pages.remove(index);
                    gone.surface.release();
                    match self.pages.last() {
                        Some(shown) => self.engine.set_hidden(shown.id, false),
                        // AppKit's window closes with its last tab.
                        None => crate::platform::perform_close(window, cx),
                    }
                }
            }
            _ => {}
        }
        if let Some(shown) = self.pages.last() {
            let title =
                if shown.title.trim().is_empty() { self.configuration.name.clone() } else { shown.title.clone() };
            window.set_window_title(&title);
        }
        cx.notify();
    }

    fn shown(&self) -> Option<&Page> {
        self.pages.last()
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.shown().map_or_else(|| self.focus_handle.clone(), |page| page.surface.focus_handle(cx));
        window.focus(&focus, cx);
    }

    fn shows_stop(&self) -> bool {
        self.shown().and_then(|page| page.loading_since).is_some_and(|since| since.elapsed() >= STOP_DELAY)
    }

    fn command(&self, command: PageCommand) {
        if let Some(page) = self.shown() {
            self.engine.command(page.id, command);
        }
    }

    fn reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        if self.shows_stop() { self.command(PageCommand::Stop) } else { self.command(PageCommand::Reload) }
    }

    /// The window is closing: its pages go with it.
    fn close_pages(&mut self, cx: &mut Context<Self>) {
        for page in self.pages.drain(..) {
            page.surface.release();
            self.engine.close(page.id);
        }
        crate::ui::window::windows::remove_page_owner(cx.entity_id(), cx);
    }

    /// The page shown, or the start page before one has an address.
    fn current_url(&self) -> String {
        self.shown()
            .map(|page| page.url.clone())
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| self.configuration.start_url.clone())
    }

    fn show_info(&mut self, _: &ShowWebAppInfo, window: &mut Window, _: &mut Context<Self>) {
        let message =
            [self.current_url(), self.configuration.scope_url.clone(), t("browser.web_app.info.installed_with")]
                .join("\n\n");
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            // SAFETY: the window's own live view, on the main thread.
            unsafe {
                openarc_native::web_app::info_sheet(
                    view,
                    &self.configuration.name,
                    &message,
                    &t("browser.web_app.info.done_action"),
                );
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (window, message);
    }

    fn open_in_browser(&mut self, _: &OpenWebAppInBrowser, _: &mut Window, _: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        openarc_native::web_app::open_url_with_application(&self.current_url(), &self.configuration.host_bundle_path);
    }

    /// Uninstall: once the person agrees, the app's bundle goes to the Trash and the app quits; its browsing data
    /// stays, as AppKit's prompt says.
    fn uninstall(&mut self, _: &UninstallWebApp, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = crate::platform::native_view(window) else { return };
        let message = tf("browser.web_app.uninstall_prompt.message", &[&self.configuration.name]);
        let title = t("browser.web_app.uninstall_prompt.title");
        let confirm = t("browser.web_app.uninstall_prompt.uninstall");
        let cancel = t("browser.action.cancel");
        let bundle = self.configuration.bundle_path.clone();
        let (answers, answered) = async_channel::bounded::<bool>(1);
        // SAFETY: the window's own live view, on the main thread.
        unsafe {
            openarc_native::confirm_sheet(
                view,
                &openarc_native::Confirmation {
                    title: &title,
                    message: &message,
                    confirm: &confirm,
                    cancel: &cancel,
                    suppression: None,
                },
                move |confirmed, _| {
                    answers.try_send(confirmed).ok();
                },
            );
        }
        cx.spawn(async move |_, cx| {
            if answered.recv().await == Ok(true) && openarc_native::move_to_trash(&bundle) {
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }

    fn toggle_setting(&mut self, key: String, cx: &mut Context<Self>) {
        let value = !openarc_native::defaults_bool(&key, false);
        openarc_native::set_defaults_bool(&key, value);
        set_menus(&self.configuration, cx);
        cx.notify();
    }

    fn copy_url(&mut self, _: &CopyUrl, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.shown().filter(|page| !page.url.is_empty()) {
            let link = openarc_core::web::tracking::remove_tracking_parameters(page.url.clone());
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
        }
    }

    /// More: AppKit's menu of the app's commands, under the button.
    fn show_more(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let has_page = self.shown().is_some();
        let item = |title: String, enabled: bool| openarc_native::MenuItem::new(title, enabled);
        let items = vec![
            item(t("browser.web_app.info_action"), true),
            item(t("browser.web_app.copy_url_action"), has_page),
            item(t("browser.web_app.open_in_browser_action"), has_page),
            openarc_native::MenuItem::separator(),
            item(tf("browser.web_app.uninstall_action", &[&self.configuration.name]), true),
            openarc_native::MenuItem::separator(),
            // The engine's zoom and print preview, casting and the Edit menu's commands for the page are not the
            // shell's yet.
            item(tf("browser.web_app.zoom_menu", &["100"]), true),
            item(t("browser.web_app.zoom_out_action"), false).nested(1),
            item(t("browser.web_app.zoom_reset_action"), false).nested(1),
            item(t("browser.web_app.zoom_in_action"), false).nested(1),
            item("Print…".to_owned(), false),
            item("Find…".to_owned(), false),
            item(t("browser.web_app.edit_menu"), true),
            item("Cut".to_owned(), true).nested(1),
            item("Copy".to_owned(), true).nested(1),
            item("Paste".to_owned(), true).nested(1),
            item("Select All".to_owned(), true).nested(1),
            item(t("browser.web_app.cast_action"), false),
        ];
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(position, &items) else { return };
            this.update_in(cx, |this, window, cx| match chosen {
                0 => this.show_info(&ShowWebAppInfo, window, cx),
                1 => this.copy_url(&CopyUrl, window, cx),
                2 => this.open_in_browser(&OpenWebAppInBrowser, window, cx),
                4 => this.uninstall(&UninstallWebApp, window, cx),
                // Edit's commands go to what has the keyboard, the page's view, as the system's menu sends them.
                #[cfg(target_os = "macos")]
                13..=16 => openarc_native::web_app::send_action(["cut:", "copy:", "paste:", "selectAll:"][chosen - 13]),
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    /// Whether the toolbar shows: always outside full screen, in it when the person asked for it.
    fn shows_toolbar(&self, window: &Window) -> bool {
        !window.is_fullscreen()
            || openarc_native::defaults_bool(&toolbar_in_full_screen_key(&self.configuration.identifier), false)
    }

    /// The toolbar's middle: the page's title, or its whole address when the person asked for addresses.
    fn heading(&self) -> String {
        let full_urls = openarc_native::defaults_bool(&full_urls_key(&self.configuration.identifier), false);
        let Some(page) = self.shown() else { return self.configuration.name.clone() };
        if full_urls {
            return openarc_core::web::display::url_full_display_string(page.url.clone())
                .unwrap_or_else(|| "New Tab".to_owned());
        }
        let title = page.title.trim();
        if !title.is_empty() {
            return title.to_owned();
        }
        host(&page.url).map(openarc_core::web::display::host_display_string).unwrap_or_default()
    }

    fn render_toolbar(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let full_screen = window.is_fullscreen();
        let controls = if full_screen { None } else { window_controls::window_controls(window, cx) };
        let controls_width = if controls.is_some() { window_controls::width() } else { px(0.) };
        let style = ButtonStyle::chrome(theme);
        let button = theme::CHROME_BUTTON_SIZE;
        let can_go_back = self.shown().is_some_and(|page| page.can_go_back);
        let shows_stop = self.shows_stop();
        let has_page = self.shown().is_some();
        let back_x = TOOLBAR_PADDING + if controls.is_some() { controls_width + BUTTON_SPACING } else { px(0.) };
        let back = chrome_button(
            "browser.webapp.back",
            "arrow.backward",
            style,
            PressEffect::Left,
            can_go_back,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.webapp.back")
        .aria_label("Back")
        .absolute()
        .left(back_x)
        .top(px(0.))
        .when(can_go_back, |button| button.on_click(cx.listener(|this, _, _, _| this.command(PageCommand::Back))));
        let reload = chrome_button(
            "browser.webapp.reload",
            if shows_stop { "xmark" } else { "arrow.clockwise" },
            style,
            if shows_stop { PressEffect::Compress } else { PressEffect::RotateClockwise },
            has_page,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.webapp.reload")
        .aria_label(if shows_stop { "Stop Loading" } else { "Reload" })
        .absolute()
        .left(back_x + button + BUTTON_SPACING)
        .top(px(0.))
        .when(has_page, |button| button.on_click(cx.listener(|this, _, window, cx| this.reload(&Reload, window, cx))));
        let more =
            chrome_button("browser.webapp.more", "ellipsis", style, PressEffect::Compress, true, theme, window, cx)
                .role(Role::Button)
                .accessibility_id("browser.webapp.more")
                .aria_label(t("browser.web_app.more_action"))
                .absolute()
                .right(TOOLBAR_PADDING)
                .top(px(0.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // Under the button's leading edge, from the window's top left.
                    let width = window.viewport_size().width;
                    let x = width - EDGE - TOOLBAR_PADDING - button;
                    this.show_more(point(x, EDGE + button), window, cx);
                }));
        // The extensions' control center is the browser window's; an app's window lists none yet.
        let extensions = chrome_button(
            "browser.webapp.extensions",
            "puzzlepiece.extension",
            style,
            PressEffect::Compress,
            false,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.webapp.extensions")
        .aria_label("Extensions")
        .absolute()
        .right(TOOLBAR_PADDING + button + BUTTON_SPACING)
        .top(px(0.));
        // The title, centered in the toolbar and clear of the buttons on its widest side.
        let leading = back_x + button * 2. + BUTTON_SPACING;
        let trailing = TOOLBAR_PADDING + button * 2. + BUTTON_SPACING;
        let reserve = leading.max(trailing) + TITLE_PADDING;
        let toolbar_width = window.viewport_size().width - if full_screen { px(0.) } else { EDGE * 2. };
        let title_room = (toolbar_width - reserve * 2.).max(px(0.)).min(TITLE_MAX_WIDTH);
        let full_urls = openarc_native::defaults_bool(&full_urls_key(&self.configuration.identifier), false);
        let heading = div()
            .id("browser.webapp.title")
            .accessibility_id("browser.webapp.title")
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .top((TOOLBAR_HEIGHT - TITLE_HEIGHT) / 2.)
            .h(TITLE_HEIGHT)
            .flex()
            .justify_center()
            .child(
                div()
                    .max_w(title_room)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .map(|text| if full_urls { text.text_ellipsis_start() } else { text.text_ellipsis() })
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.primary_text)
                    .child(SharedString::from(self.heading())),
            );
        div()
            .id("browser.webapp.toolbar")
            .absolute()
            .left(if full_screen { px(0.) } else { EDGE })
            .right(if full_screen { px(0.) } else { EDGE })
            .top(EDGE)
            .h(TOOLBAR_HEIGHT)
            .window_control_area(WindowControlArea::Drag)
            .child(heading)
            .children(controls.map(|controls| {
                div()
                    .absolute()
                    .left(TOOLBAR_PADDING)
                    .top(px(0.))
                    .h(TOOLBAR_HEIGHT)
                    .w(controls_width)
                    .flex()
                    .items_center()
                    .child(controls)
            }))
            .child(back)
            .child(reload)
            .child(extensions)
            .child(more)
            .into_any_element()
    }
}

/// Keeps the app's shortcuts from its pages.
fn reserve_shortcuts(view: &gpui::NativeView) {
    view.reserve_action::<CloseTab>();
    view.reserve_action::<CloseWindow>();
    view.reserve_action::<Reload>();
    view.reserve_action::<GoBack>();
    view.reserve_action::<GoForward>();
    view.reserve_action::<Quit>();
    view.reserve_action::<CopyUrl>();
    view.reserve_action::<ForceReloadWebApp>();
}

impl Focusable for WebApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WebApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let full_screen = window.is_fullscreen();
        let shows_toolbar = self.shows_toolbar(window);
        let inset = if full_screen { px(0.) } else { EDGE };
        let top = if shows_toolbar { EDGE + TOOLBAR_HEIGHT + EDGE } else { inset };
        let toolbar = shows_toolbar.then(|| self.render_toolbar(&theme, window, cx));
        let background = theme.solid_background;
        let page = self.shown().map(|page| page.surface.element());
        let has_page = page.is_some();
        div()
            .id("browser.webapp.window")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(background)
            .font_family(theme::ui_font_family())
            .text_color(theme.primary_text)
            .on_action(cx.listener(|this, _: &GoBack, _, _| this.command(PageCommand::Back)))
            .on_action(cx.listener(|this, _: &GoForward, _, _| this.command(PageCommand::Forward)))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(|this, _: &StopLoading, _, _| this.command(PageCommand::Stop)))
            .on_action(cx.listener(|this, _: &ForceReloadWebApp, _, _| {
                if let Some(page) = this.shown() {
                    this.engine.reload_ignoring_cache(page.id);
                }
            }))
            .on_action(cx.listener(|_, _: &CloseTab, window, cx| crate::platform::perform_close(window, cx)))
            .on_action(cx.listener(|_, _: &CloseWindow, window, cx| crate::platform::perform_close(window, cx)))
            .on_action(cx.listener(Self::copy_url))
            .on_action(cx.listener(Self::show_info))
            .on_action(cx.listener(Self::open_in_browser))
            .on_action(cx.listener(Self::uninstall))
            .on_action(cx.listener(|this, _: &ToggleWebAppToolbarInFullScreen, _, cx| {
                this.toggle_setting(toolbar_in_full_screen_key(&this.configuration.identifier), cx)
            }))
            .on_action(cx.listener(|this, _: &ToggleWebAppFullUrls, _, cx| {
                this.toggle_setting(full_urls_key(&this.configuration.identifier), cx)
            }))
            .on_action(cx.listener(|_, _: &crate::ui::window::MinimizeWindow, window, _| window.minimize_window()))
            .on_action(cx.listener(|_, _: &crate::ui::window::ZoomWindow, window, _| window.zoom_window()))
            .child(
                div().id("content").absolute().left(inset).right(inset).top(top).bottom(inset).child(
                    div()
                        .relative()
                        .size_full()
                        .when(!full_screen, |frame| frame.rounded(theme::CONTENT_RADIUS))
                        .when(!has_page, |frame| frame.overflow_hidden())
                        .bg(theme.content_background)
                        // The page's shadow, as the browser window's.
                        .shadow(vec![gpui::BoxShadow {
                            color: gpui::hsla(0., 0., 0., 0.25),
                            offset: point(px(0.), px(-1.)),
                            blur_radius: px(3.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .children(page)
                        .when(has_page && !full_screen, |frame| {
                            frame.child(crate::ui::window::rounded_corners([background; 4]))
                        }),
                ),
            )
            .children(toolbar)
    }
}

/// The host of an address with one, without its port.
fn host(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.split(':').next()?;
    (!host.is_empty()).then(|| host.to_owned())
}

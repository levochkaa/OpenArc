//! An installed site's own window, as the AppKit interface's `BrowserWebAppRootView`: the site's page in a rounded
//! frame 8 pt inside the window, under a toolbar with the window controls, Back and Reload at its leading end, the
//! page's title in its middle and Extensions and More at its trailing end. The app's launcher starts the browser
//! with `--web-app-bundle=<the app's bundle>`; the app's pages keep their data apart from the browser's (its own
//! runtime suffix) and its session in memory, as AppKit's ephemeral one. A page the site opens shows in the window
//! over the one that opened it, and closing the last page closes the window.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, KeyBinding, Menu,
    MenuItem, OsAction, Pixels, Role, SharedString, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowControlArea, WindowOptions, actions, anchored, deferred, div, point, prelude::*, px, size,
};
use openarc_core::web_apps::WebAppConfiguration;

mod site_controls;

use crate::ui::settings::ts;
use crate::{
    engine::{PageCommand, PageEngine, PageEvent, PageId},
    platform::PageSurface,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        find_bar, page_link,
        settings::{
            controls::text_width,
            strings::{t, tf},
        },
        text_input,
        theme::{self, Theme},
        window::{
            CloseTab, CloseWindow, CopyUrl, FindInPage, GoBack, GoForward, Quit, Reload, StopLoading,
            boosts::BoostsHost as _, page_tools::PageToolsHost as _, site_controls::SiteControlsHost as _,
        },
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
        ForceReloadWebApp,
        PrintWebAppPage,
        FindNextInWebApp,
        FindPreviousInWebApp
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
const TITLE_SIZE: f32 = 12.5;
const WINDOW_SIZE: (f32, f32) = (1120., 760.);
const MIN_SIZE: (f32, f32) = (720., 480.);
/// The Dock icon's canvas, as an application icon's.
#[cfg(target_os = "macos")]
const APPLICATION_ICON_SIZE: f64 = 512.;
/// Stop replaces Reload once a page has loaded this long.
const STOP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(crate::ui::keys(format!("{primary}-shift-r")), ForceReloadWebApp, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-p")), PrintWebAppPage, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-g")), FindNextInWebApp, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-shift-g")), FindPreviousInWebApp, Some(KEY_CONTEXT)),
    ]
}

/// The zoom steps the More menu goes through, in percent, as the browser's.
const ZOOM_PERCENTAGES: [i64; 17] = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];

/// The step nearest a zoom level (0 is 100 %, each step of 1 a factor of 1.2).
fn zoom_percent(level: f64) -> i64 {
    let exact = 100. * 1.2_f64.powf(level);
    ZOOM_PERCENTAGES
        .into_iter()
        .min_by(|left, right| (*left as f64 - exact).abs().total_cmp(&(*right as f64 - exact).abs()))
        .unwrap_or(100)
}

fn zoom_level(percent: i64) -> f64 {
    (percent as f64 / 100.).ln() / 1.2_f64.ln()
}

/// The app's two settings, kept per app in the defaults as AppKit keeps them (`BrowserWebAppPreferences`).
fn toolbar_in_full_screen_key(identifier: &str) -> String {
    format!("browser.webApp.{identifier}.alwaysShowsToolbarInFullscreen")
}

fn full_urls_key(identifier: &str) -> String {
    format!("browser.webApp.{identifier}.alwaysShowsFullURLs")
}

/// Windows: the AppUserModelID and name of an installed site's app this process runs, which its shortcut carries,
/// so the taskbar shows the app's windows as the app's own.
#[cfg(windows)]
pub(crate) fn taskbar_identity() -> Option<(String, String)> {
    let app = openarc_core::web_apps::web_app_bundle_configuration(&crate::launch::args())?;
    Some((openarc_native::web_app_launcher::app_user_model_id(&app.identifier), app.name))
}

/// Opens the app's window on its start page, centered, and quits once it closes. With `activate` false the app
/// stays in the background and the window opens behind other apps'.
pub fn open(configuration: WebAppConfiguration, engine: Rc<dyn PageEngine>, activate: bool, cx: &mut App) {
    let display_id = crate::ui::front_display(cx).map(|display| display.id());
    let bounds =
        crate::ui::window::windows::system_centered(size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), display_id, cx);
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(configuration.name.clone().into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        inactive_frame_interval: None,
        // Linux: the app's own window class, which its desktop entry's `StartupWMClass` names.
        #[cfg(not(target_os = "macos"))]
        app_id: Some(openarc_native::web_app_launcher::window_class(&configuration.identifier)),
        ..WindowOptions::default()
    };
    #[cfg(target_os = "macos")]
    openarc_native::web_app::set_application_icon(&configuration.bundle_path, APPLICATION_ICON_SIZE);
    set_menus(&configuration, cx);
    let (sender, receiver) = async_channel::unbounded();
    let opened = cx
        .open_window_sync(options, |window, cx| cx.new(|cx| WebApp::new(configuration, engine, receiver, window, cx)));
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
            // A programmatic close or an external destroy can bypass should_close.
            // GPUI still holds the root view while it notifies the close observers.
            let owner = cx.entity().downgrade();
            let id = window.window_handle().window_id();
            cx.on_window_closed(move |cx, closed| {
                if closed == id {
                    owner.update(cx, |view, cx| view.close_pages(cx)).ok();
                    cx.defer(|cx| cx.quit());
                }
            })
            .detach();
            cx.on_app_quit(|view, cx| {
                view.close_pages(cx);
                std::future::ready(())
            })
            .detach();
            crate::platform::hide_system_window_buttons(window);
            crate::platform::allow_full_screen(window);
            crate::platform::exclude_from_windows_menu(window);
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
            MenuItem::os_submenu(ts("browser.menu.services"), gpui::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(tf("browser.menu.hide", &[&name]), crate::ui::window::HideApp),
            MenuItem::action(ts("browser.menu.hide_others"), crate::ui::window::HideOtherApps),
            MenuItem::action(ts("browser.menu.show_all"), crate::ui::window::ShowAllApps),
            MenuItem::separator(),
            MenuItem::action(tf("browser.menu.quit", &[&name]), Quit),
        ]),
        Menu::new(ts("browser.menu.file")).items([
            MenuItem::action(t("browser.web_app.open_in_browser_action"), OpenWebAppInBrowser),
            MenuItem::separator(),
            MenuItem::action(ts("browser.menu.print"), PrintWebAppPage),
            MenuItem::separator(),
            MenuItem::action(t("browser.web_app.close_window_action"), CloseTab),
        ]),
        Menu::new(ts("browser.menu.edit")).items([
            // A page undoes its own typing: the items go to the view with the keyboard, with their keys.
            MenuItem::os_action(ts("browser.menu.undo"), crate::ui::text_services::Undo, OsAction::Responder("undo:")),
            MenuItem::os_action(ts("browser.menu.redo"), crate::ui::text_services::Redo, OsAction::Responder("redo:")),
            MenuItem::separator(),
            MenuItem::os_action(ts("browser.menu.cut"), text_input::Cut, OsAction::Cut),
            MenuItem::os_action(ts("browser.menu.copy"), text_input::Copy, OsAction::Copy),
            MenuItem::os_action(ts("browser.menu.paste"), text_input::Paste, OsAction::Paste),
            crate::ui::text_services::paste_and_match_style(),
            MenuItem::separator(),
            MenuItem::os_action(ts("browser.menu.select_all"), text_input::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new(ts("browser.menu.find.title")).items([
                MenuItem::action(ts("browser.menu.find"), FindInPage),
                MenuItem::action(ts("browser.menu.find_next"), FindNextInWebApp),
                MenuItem::action(ts("browser.menu.find_previous"), FindPreviousInWebApp),
            ])),
        ]),
        Menu::new(ts("browser.menu.view")).items([
            MenuItem::action(ts("browser.menu.refresh_page"), Reload),
            MenuItem::action(ts("browser.menu.force_refresh"), ForceReloadWebApp),
            MenuItem::separator(),
            MenuItem::action(t("browser.web_app.always_show_toolbar_in_fullscreen"), ToggleWebAppToolbarInFullScreen)
                .checked(toolbar),
            MenuItem::action(t("browser.web_app.always_show_full_urls"), ToggleWebAppFullUrls).checked(full_urls),
        ]),
        Menu::new(ts("browser.menu.history")).items([
            MenuItem::action(ts("browser.menu.go_back"), GoBack),
            MenuItem::action(ts("browser.menu.go_forward"), GoForward),
        ]),
        Menu::new(ts("browser.menu.window")).items([
            // AppKit adds Minimize All and Zoom All as their Option alternates.
            MenuItem::os_action(ts("browser.menu.minimize"), crate::ui::window::MinimizeWindow, OsAction::Minimize),
            MenuItem::os_action(ts("browser.menu.zoom"), crate::ui::window::ZoomWindow, OsAction::Zoom),
            // In Window, after the system's Fill and Center (`keep_full_screen_after_center`), as the AppKit
            // interface's installed site has it.
            MenuItem::os_action(
                ts("browser.menu.enter_full_screen"),
                crate::ui::window::EnterFullScreen,
                OsAction::ToggleFullScreen,
            ),
            MenuItem::separator(),
            MenuItem::os_action(
                ts("browser.menu.bring_all_to_front"),
                crate::ui::window::BringAllToFront,
                OsAction::BringAllToFront,
            ),
        ]),
    ]);
    openarc_native::leave_writing_tools();
    #[cfg(target_os = "macos")]
    openarc_native::keep_full_screen_after_center();
}

/// One page of the app: the site's, or one it opened over it.
struct Page {
    id: PageId,
    surface: PageSurface,
    url: String,
    title: String,
    can_go_back: bool,
    security_level: Option<i32>,
    loading_since: Option<crate::clock::Instant>,
}

pub struct WebApp {
    configuration: WebAppConfiguration,
    permissions: crate::ui::permission_prompt::Permissions,
    engine: Rc<dyn PageEngine>,
    /// The pages, the one shown last.
    pages: Vec<Page>,
    closing: bool,
    focus_handle: FocusHandle,
    /// Redraws once a load has gone on long enough for Stop.
    stop_timer: Option<Task<()>>,
    /// Find in page, over the page's top trailing corner while it is open.
    find_bar: Option<(Entity<find_bar::FindBar>, Subscription)>,
    /// The Extensions button's control center.
    site_controls: site_controls::WebAppSiteControls,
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
        let events =
            crate::ui::window::windows::listen(events, engine.clone(), window, cx, Self::owns_page, Self::page_event);
        // Open pages turn dark or light with the appearance, as Adaptive Dark Mode and a site's exception decide.
        cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_site_dark_mode(window);
            cx.notify();
        })
        .detach();
        // The Boost editor keeps its place on the window's trailing edge.
        cx.observe_window_bounds(window, |this, window, cx| this.place_boost_editor(window, cx)).detach();
        // Pages run their site's Boosts as each document starts, as the browser window's do.
        let store = crate::boosts::shared();
        engine.set_document_scripts(Box::new(move |url| {
            store.try_borrow().map(|store| store.document_scripts(url)).unwrap_or_default()
        }));
        let start = configuration.start_url.clone();
        let mut this = Self {
            configuration,
            permissions: crate::ui::permission_prompt::Permissions::new(cx, |owner| &mut owner.permissions),
            engine,
            pages: Vec::new(),
            closing: false,
            focus_handle: cx.focus_handle(),
            stop_timer: None,
            find_bar: None,
            site_controls: Default::default(),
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
            shown.surface.yield_focus();
            self.engine.set_hidden(shown.id, true);
        }
        self.pages.push(Page {
            id,
            surface,
            url: url.to_owned(),
            title: String::new(),
            can_go_back: false,
            security_level: None,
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
        let site = match &event {
            PageEvent::PermissionRequested { page, .. } => {
                self.pages.iter().find(|p| p.id == *page).map(|own| (crate::profiles::WINDOW_PROFILE, own.url.as_str()))
            }
            _ => None,
        };
        self.permissions.event(&event, &self.engine, site);
        match event {
            PageEvent::AddressChanged(page, url) => {
                if let Some(page) = self.page_mut(page) {
                    page.url = url;
                    page.security_level = None;
                }
                self.refresh_site_panel(window, cx);
                // The editor of another site's Boost goes.
                self.sync_boost_editor(window, cx);
            }
            PageEvent::SecurityChanged { page, url, level } => {
                if let Some(page) = self.page_mut(page).filter(|page| page.url == url) {
                    page.security_level = level;
                    self.refresh_site_panel(window, cx);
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
                    page.loading_since = loading.then(|| page.loading_since.unwrap_or_else(crate::clock::Instant::now));
                }
                if loading {
                    self.stop_timer = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(STOP_DELAY).await;
                        this.update(cx, |_, cx| cx.notify()).ok();
                    }));
                } else {
                    self.site_page_loaded(page, window, cx);
                }
            }
            PageEvent::Created(page) => {
                if let Some(own) = self.pages.iter().find(|own| own.id == page) {
                    own.surface.page_created();
                }
            }
            PageEvent::FindResult { page, matches, active, .. } => {
                if self.shown().is_some_and(|shown| shown.id == page)
                    && let Some((bar, _)) = &self.find_bar
                {
                    bar.update(cx, |bar, cx| bar.set_matches(matches, active, cx));
                }
            }
            PageEvent::ReservedKey(page, id) if self.shown().is_some_and(|shown| shown.id == page) => {
                super::window::dispatch_reserved_key(id, window, cx);
                return;
            }
            PageEvent::OpenRequested { url, .. } => self.create_page(&url, window, cx),
            PageEvent::Opened { page, url, .. } => match self.surface(window, cx) {
                // SAFETY: the surface's handle is live while the surface is.
                Some(surface) if unsafe { self.engine.attach_page(page, surface.parent()) } => {
                    surface.set_page(page, self.engine.clone());
                    self.engine.set_hidden(page, false);
                    #[cfg(target_os = "linux")]
                    surface.inherit_occlusion();
                    self.push(page, surface, &url);
                }
                _ => self.engine.close(page),
            },
            PageEvent::Closed(page) => {
                if let Some(index) = self.pages.iter().position(|own| own.id == page) {
                    let gone = self.pages.remove(index);
                    gone.surface.release();
                    match self.pages.last() {
                        Some(shown) => {
                            self.engine.set_hidden(shown.id, false);
                            #[cfg(target_os = "linux")]
                            shown.surface.inherit_occlusion();
                        }
                        // AppKit's window closes with its last tab.
                        None => crate::platform::perform_close(window, cx),
                    }
                }
            }
            _ => {}
        }
        let shown = self.shown().map(|page| page.id);
        let inset = if window.is_fullscreen() { px(0.) } else { EDGE };
        let top = if self.shows_toolbar(window) { EDGE + TOOLBAR_HEIGHT + EDGE } else { inset };
        let origin = point(inset, top);
        self.permissions.sync(shown, origin, window, cx, |owner| &mut owner.permissions);
        if let Some(shown) = self.pages.last() {
            let title =
                if shown.title.trim().is_empty() { self.configuration.name.clone() } else { shown.title.clone() };
            window.set_window_title(&title);
            // GPUI lists a window in the Window menu again as it names it.
            crate::platform::exclude_from_windows_menu(window);
        }
        cx.notify();
    }

    fn shown(&self) -> Option<&Page> {
        self.pages.last()
    }

    /// Where the page shows in the window, below the toolbar and inside the window's edge.
    pub(crate) fn page_frame(&self, window: &Window) -> Bounds<Pixels> {
        let inset = if window.is_fullscreen() { px(0.) } else { EDGE };
        let top = if self.shows_toolbar(window) { EDGE + TOOLBAR_HEIGHT + EDGE } else { inset };
        let viewport = window.viewport_size();
        Bounds::new(
            point(inset, top),
            size((viewport.width - inset * 2.).max(px(0.)), (viewport.height - top - inset).max(px(0.))),
        )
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

    /// Shows the find bar over the page, or gives it the keyboard again, as the browser window's.
    fn find_in_page(&mut self, _: &FindInPage, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown() else { return };
        page.surface.yield_focus();
        if let Some((bar, _)) = &self.find_bar {
            bar.update(cx, |bar, cx| bar.select_text(cx));
            crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
            return;
        }
        let bar = cx.new(|cx| find_bar::FindBar::new(Theme::for_window(window), cx));
        let subscription = cx.subscribe_in(&bar, window, |this, _, event: &find_bar::FindEvent, window, cx| {
            let Some(page) = this.shown().map(|page| page.id) else { return };
            match event {
                find_bar::FindEvent::Find { text, forward, next } => {
                    if text.is_empty() {
                        this.engine.stop_finding(page);
                    } else {
                        this.engine.find(page, text, *forward, *next);
                    }
                }
                // No Ask on Page here: Command-Return finds the next match.
                find_bar::FindEvent::Ask(text) => {
                    if !text.is_empty() {
                        this.engine.find(page, text, true, true);
                    }
                }
                find_bar::FindEvent::Dismissed => {
                    this.engine.stop_finding(page);
                    this.find_bar = None;
                    this.focus_page(window, cx);
                    cx.notify();
                }
            }
        });
        crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
        self.find_bar = Some((bar, subscription));
        cx.notify();
    }

    /// Find Next and Find Previous: the find bar's text again, from the match after or before the current one.
    fn find_again(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown().map(|page| page.id) else { return };
        let text = self.find_bar.as_ref().map(|(bar, _)| bar.read(cx).text(cx)).unwrap_or_default();
        if text.is_empty() {
            self.find_in_page(&FindInPage, window, cx);
        } else {
            self.engine.find(page, &text, forward, true);
        }
    }

    /// The shown page's zoom as the More menu names it, in percent.
    fn zoom_percent(&self) -> i64 {
        self.shown().map_or(100, |page| zoom_percent(self.engine.zoom_level(page.id)))
    }

    fn set_zoom_percent(&mut self, percent: i64) {
        if let Some(page) = self.shown() {
            self.engine.set_zoom_level(page.id, zoom_level(percent));
        }
    }

    fn print(&mut self, _: &PrintWebAppPage, _: &mut Window, _: &mut Context<Self>) {
        if let Some(page) = self.shown() {
            self.engine.print(page.id);
        }
    }

    /// The window is closing: its pages go with it, and the panels it opened beside it.
    fn close_pages(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closing, true) {
            return;
        }
        self.permissions.clear(cx);
        self.close_site_panels(cx);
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

    fn show_info(&mut self, _: &ShowWebAppInfo, window: &mut Window, cx: &mut Context<Self>) {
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
        #[cfg(target_os = "macos")]
        let _ = cx;
        // Windows and Linux: the shell's own dialog over the window.
        #[cfg(not(target_os = "macos"))]
        {
            let (title, done) = (self.configuration.name.clone(), t("browser.web_app.info.done_action"));
            cx.spawn_in(window, async move |_, cx| {
                crate::ui::dialogs::alert(cx, &title, &message, &[&done]).await;
            })
            .detach();
        }
    }

    fn open_in_browser(&mut self, _: &OpenWebAppInBrowser, _: &mut Window, _: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        openarc_native::web_app::open_url_with_application(&self.current_url(), &self.configuration.host_bundle_path);
        // Windows and Linux: the browser's program with the address, on the browser's own data folder (the app's is
        // `<data>/Web App Data/<app>`), which hands it to the running browser.
        #[cfg(not(target_os = "macos"))]
        {
            let app_data = crate::launch::data_directory();
            let mut command = crate::platform::own_command(&self.configuration.host_bundle_path);
            command.arg(self.current_url());
            if let Some(browser_data) = app_data.parent().and_then(std::path::Path::parent) {
                command.env("OPENARC_DATA_DIR", browser_data);
            }
            if let Err(error) = command.spawn() {
                log::error!("cannot open the page in the browser: {error}");
            }
        }
    }

    /// Uninstall: once the person agrees, the app's bundle goes to the Trash and the app quits; its browsing data
    /// stays, as AppKit's prompt says.
    fn uninstall(&mut self, _: &UninstallWebApp, window: &mut Window, cx: &mut Context<Self>) {
        let message = tf("browser.web_app.uninstall_prompt.message", &[&self.configuration.name]);
        let title = t("browser.web_app.uninstall_prompt.title");
        let confirm = t("browser.web_app.uninstall_prompt.uninstall");
        let cancel = t("browser.action.cancel");
        let bundle = self.configuration.bundle_path.clone();
        let (identifier, name) = (self.configuration.identifier.clone(), self.configuration.name.clone());
        cx.spawn_in(window, async move |_, cx| {
            let question = openarc_native::Confirmation {
                title: &title,
                message: &message,
                confirm: &confirm,
                cancel: &cancel,
                suppression: None,
            };
            if crate::ui::dialogs::confirm_removal(cx, &question, "trash").await.0
                && openarc_native::move_to_trash(&bundle)
            {
                // Windows and Linux: its Start menu shortcut or desktop entry goes with it.
                #[cfg(not(target_os = "macos"))]
                openarc_native::web_app_launcher::remove(&identifier, &name);
                #[cfg(target_os = "macos")]
                let _ = (&identifier, &name);
                cx.update(|_, cx| cx.quit()).ok();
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
        let zoom = self.zoom_percent();
        let item = |title: String, enabled: bool| openarc_native::MenuItem::new(title, enabled);
        let items = vec![
            item(t("browser.web_app.info_action"), true),
            item(t("browser.web_app.copy_url_action"), has_page),
            item(t("browser.web_app.open_in_browser_action"), has_page),
            openarc_native::MenuItem::separator(),
            item(tf("browser.web_app.uninstall_action", &[&self.configuration.name]), true),
            openarc_native::MenuItem::separator(),
            item(tf("browser.web_app.zoom_menu", &[&zoom.to_string()]), true),
            item(t("browser.web_app.zoom_out_action"), has_page && Some(&zoom) != ZOOM_PERCENTAGES.first()).nested(1),
            item(t("browser.web_app.zoom_reset_action"), has_page && zoom != 100).nested(1),
            item(t("browser.web_app.zoom_in_action"), has_page && Some(&zoom) != ZOOM_PERCENTAGES.last()).nested(1),
            item(crate::ui::settings::t("browser.menu.print"), has_page),
            item(crate::ui::settings::t("browser.menu.find"), has_page),
            item(t("browser.web_app.edit_menu"), true),
            item(crate::ui::settings::t("browser.menu.cut"), true).nested(1),
            item(crate::ui::settings::t("browser.menu.copy"), true).nested(1),
            item(crate::ui::settings::t("browser.menu.paste"), true).nested(1),
            item(crate::ui::settings::t("browser.menu.select_all"), true).nested(1),
            item(t("browser.web_app.cast_action"), self.shown().is_some_and(|page| self.engine.can_cast(page.id))),
        ];
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            this.update_in(cx, |this, window, cx| match chosen {
                0 => this.show_info(&ShowWebAppInfo, window, cx),
                1 => this.copy_url(&CopyUrl, window, cx),
                2 => this.open_in_browser(&OpenWebAppInBrowser, window, cx),
                4 => this.uninstall(&UninstallWebApp, window, cx),
                7 => {
                    if let Some(&step) = ZOOM_PERCENTAGES.iter().rev().find(|step| **step < zoom) {
                        this.set_zoom_percent(step);
                    }
                }
                8 => this.set_zoom_percent(100),
                9 => {
                    if let Some(&step) = ZOOM_PERCENTAGES.iter().find(|step| **step > zoom) {
                        this.set_zoom_percent(step);
                    }
                }
                10 => this.print(&PrintWebAppPage, window, cx),
                11 => this.find_in_page(&FindInPage, window, cx),
                17 => {
                    if let Some(page) = this.shown().filter(|page| this.engine.can_cast(page.id)) {
                        this.engine.cast(page.id);
                    }
                }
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
                .unwrap_or_else(|| crate::ui::settings::t("browser.tab.new"));
        }
        let title = page.title.trim();
        if !title.is_empty() {
            return title.to_owned();
        }
        openarc_core::web::display::url_host(&page.url)
            .map(openarc_core::web::display::host_display_string)
            .unwrap_or_default()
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
        .aria_label(crate::ui::settings::strings::t("browser.boost_description.back"))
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
        .aria_label(if shows_stop { ts("browser.navigation.stop_loading") } else { ts("browser.context.reload") })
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
        // The site control center, as the browser window's site button shows it; the button shows itself selected
        // while the panel is open.
        let extensions_style =
            if self.site_controls.is_open() { ButtonStyle { foreground: theme.primary_text, ..style } } else { style };
        let extensions = chrome_button(
            "browser.webapp.extensions",
            "puzzlepiece.extension",
            extensions_style,
            PressEffect::Compress,
            has_page,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.webapp.extensions")
        .aria_label(crate::ui::settings::strings::t("browser.menu.extensions"))
        .absolute()
        .right(TOOLBAR_PADDING + button + BUTTON_SPACING)
        .top(px(0.))
        .when(has_page, |button| {
            button.on_click(cx.listener(|this, _, window, cx| this.toggle_site_controls(window, cx)))
        });
        // The title, centered in the toolbar and clear of the buttons on its widest side.
        let leading = back_x + button * 2. + BUTTON_SPACING;
        let trailing = TOOLBAR_PADDING + button * 2. + BUTTON_SPACING;
        let reserve = leading.max(trailing) + TITLE_PADDING;
        let toolbar_width = window.viewport_size().width - if full_screen { px(0.) } else { EDGE * 2. };
        let title_room = (toolbar_width - reserve * 2.).max(px(0.)).min(TITLE_MAX_WIDTH);
        let full_urls = openarc_native::defaults_bool(&full_urls_key(&self.configuration.identifier), false);
        let title = SharedString::from(self.heading());
        let label = match self.shown().filter(|_| full_urls) {
            Some(page) => page_link::fit_address(&page.url, title.to_string(), |text| {
                text_width(text, TITLE_SIZE, gpui::FontWeight::MEDIUM, window) <= title_room
            })
            .label(),
            None => div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title.clone()),
        };
        let heading = div()
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .top((TOOLBAR_HEIGHT - TITLE_HEIGHT) / 2.)
            .h(TITLE_HEIGHT)
            .flex()
            .justify_center()
            .child(
                div()
                    .id("browser.webapp.title")
                    .role(Role::Label)
                    .accessibility_id("browser.webapp.title")
                    .aria_value(title)
                    .max_w(title_room)
                    .overflow_hidden()
                    .text_size(px(TITLE_SIZE))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.primary_text)
                    .child(label),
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

/// The global subset of the installed site's shortcuts. Its four contextual bindings
/// are applied separately because they can replace an unrelated browser command.
pub(super) fn handles_page_key(action: &dyn gpui::Action) -> bool {
    let action = action.as_any();
    action.is::<CloseTab>()
        || action.is::<CloseWindow>()
        || action.is::<Reload>()
        || action.is::<GoBack>()
        || action.is::<GoForward>()
        || action.is::<Quit>()
        || action.is::<CopyUrl>()
        || action.is::<FindInPage>()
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
    view.reserve_action::<FindInPage>();
    view.reserve_action::<PrintWebAppPage>();
    view.reserve_action::<FindNextInWebApp>();
    view.reserve_action::<FindPreviousInWebApp>();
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
        #[cfg(target_os = "linux")]
        if let Some(page) = self.shown() {
            page.surface
                .pass_input(self.find_bar.as_ref().is_some_and(|(bar, _)| bar.focus_handle(cx).is_focused(window)));
        }
        let page = self.shown().map(|page| page.surface.element());
        let has_page = page.is_some();
        div()
            .id("browser.webapp.window")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .child(crate::platform::over_pages::frame_start())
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
            .on_action(cx.listener(Self::find_in_page))
            .on_action(cx.listener(|this, _: &FindNextInWebApp, window, cx| this.find_again(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindPreviousInWebApp, window, cx| this.find_again(false, window, cx)))
            .on_action(cx.listener(Self::print))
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
            .children(self.permissions.overlay(inset, top))
            .children(self.site_controls.tool_note.as_ref().and_then(|(id, text, _)| {
                (self.shown()?.id == *id).then(|| {
                    div()
                        .absolute()
                        .top(top + px(8.))
                        .right(inset + px(8.))
                        .max_w((window.viewport_size().width - (inset + px(8.)) * 2.).max(px(0.)))
                        .rounded(px(12.))
                        .shadow_lg()
                        .bg(background)
                        .child(crate::platform::over_pages::marker_rounded(px(12.)))
                        .child(
                            div()
                                .px(px(14.))
                                .py(px(11.))
                                .text_size(px(14.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(*text),
                        )
                })
            }))
            .children(self.find_bar.as_ref().map(|(bar, _)| {
                // 10 pt inside the page's top trailing corner, as in the browser window.
                let x = window.viewport_size().width - inset - find_bar::INSET - find_bar::WIDTH;
                deferred(anchored().position(point(x, top + find_bar::INSET)).child(find_bar::panel(bar)))
                    .with_priority(1)
            }))
    }
}

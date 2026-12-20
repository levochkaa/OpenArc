//! The Extensions button of an installed site's window: the browser window's site control center, its arrow under
//! the button, as AppKit's `BrowserWebAppToolbarNSView` shows `BrowserNativeExtensionPopoverPresenter`'s. The panel
//! lists the app profile's extensions, whose popups open in their panel beside the window, the site's Boosts and
//! settings, and the connection. New Boost and a Boost's arrow open the Boost editor beside the window, Capture
//! outlines part of the page, and Reader, Dark Mode for This Site, Summarize, the video viewer and Notify Me work on
//! the app's pages, as on the browser window's tabs (`BoostsHost`, `AreaCaptureHost`, `PageToolsHost`) and as the
//! Mac app's web-app windows run the same model's tools; Manage Boosts needs the browser window's Library. An
//! address the panel links to opens in the window over the page, as a page the site opens does, so it reads the
//! app's own profile.

use std::rc::Rc;

use gpui::{Context, Pixels, Point, Window, point, px};

use super::{EDGE, TOOLBAR_PADDING, WebApp};
use crate::ui::settings::ts;
use crate::{
    boosts,
    engine::{PageEngine, PageId},
    extensions::Extension,
    ui::{
        theme::{self, Theme},
        window::{
            area_capture::{AreaCaptureHost, AreaCaptureState},
            boosts::{BoostsHost, BoostsState},
            extensions as popups,
            page_tools::{self, PageToolsHost, PageToolsState},
            site_controls::{
                self as panel, BoostRow, Key, SiteControlsEvent, SiteControlsHost, SiteControlsState, Snapshot, Tile,
            },
        },
    },
};

/// The card's width (`BrowserChromeLayout`'s popover), and where the arrow's tip sits from the button's bottom edge.
const CARD_WIDTH: f32 = 236.;
const TIP_FROM_BUTTON_BOTTOM: f32 = -1.;

/// The window's control center, the extensions it lists and the popup an extension opened.
#[derive(Default)]
pub(super) struct WebAppSiteControls {
    state: SiteControlsState,
    extensions: Vec<Extension>,
    popup: Option<gpui::AnyWindowHandle>,
    /// Which pages show Reader, the video viewer or dark mode.
    page_tools: PageToolsState<PageId>,
    pub(super) tool_note: Option<(PageId, &'static str, gpui::Task<()>)>,
    /// Capture…'s overlay and card.
    area_capture: AreaCaptureState,
    /// The Boost editor and zapping.
    boosts: BoostsState,
}

impl WebAppSiteControls {
    /// Whether the control center shows, so its button looks selected.
    pub(super) fn is_open(&self) -> bool {
        self.state.is_open()
    }
}

impl WebApp {
    /// The Extensions button: the control center opens under it, or goes when it shows.
    pub(super) fn toggle_site_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.site_controls.state.take_dismissed_by_click() || self.site_controls.state.is_open() {
            self.close_site_panel(cx);
            return;
        }
        if self.site_url().is_none() {
            return;
        }
        self.site_controls.extensions = popups::installed(self.engine.as_ref());
        self.open_site_panel(window, cx);
    }

    /// Notify Me: its sheet over the window for the shown page.
    fn watch_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown().filter(|page| page_tools::is_web(&page.url)) else { return };
        let (url, title) = (page.url.clone(), page.title.clone());
        crate::ui::window::page_extras::show_watch_sheet(url, title, window, cx);
    }

    /// The control center, an extension's popup, the Boost editor and Capture go with the window.
    pub(super) fn close_site_panels(&mut self, cx: &mut Context<Self>) {
        self.close_site_panel(cx);
        self.close_extension_popup(cx);
        self.close_boost_editor_with_window(cx);
        self.cancel_area_capture(cx);
        self.close_capture_card(cx);
    }

    /// A page that finished loading gets its site's dark mode again.
    pub(super) fn site_page_loaded(&mut self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        self.page_tools_page_loaded(&page, window, cx);
    }

    fn close_extension_popup(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.site_controls.popup.take() {
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
    }

    fn open_extension(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_extension_popup(cx);
        if !self.site_controls.extensions.iter().any(|extension| extension.id == id && extension.enabled) {
            return;
        }
        let active = self.shown().map(|page| (page.url.clone(), page.title.clone()));
        let app = cx.entity().downgrade();
        self.site_controls.popup = popups::open_popup(self.engine.clone(), id, active, window, cx, move |cx| {
            app.update(cx, |app, cx| app.close_extension_popup(cx)).ok();
        })
        .ok();
    }

    fn show_extension_menu(&mut self, id: &str, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(extension) = self.site_controls.extensions.iter().find(|extension| extension.id == id).cloned() else {
            return;
        };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let pinned = crate::extensions::pinned(&self.site_controls.extensions).iter().any(|pinned| pinned.id == id);
        let url = self.site_url();
        let items = popups::menu_items(&extension, pinned, url.as_deref());
        let id = id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let Some(choice) = popups::show_menu(&anchor, cx, position, &items).await else { return };
            this.update_in(cx, |this, window, cx| match choice {
                popups::MenuChoice::Store => this.open_site_link(&popups::store_url(&id), window, cx),
                popups::MenuChoice::Details => this.open_site_link(&popups::details_url(&id), window, cx),
                popups::MenuChoice::Remove => {
                    popups::remove(this.engine.as_ref(), &id);
                    this.site_controls.extensions = popups::installed(this.engine.as_ref());
                    this.refresh_site_panel(window, cx);
                }
                popups::MenuChoice::TogglePinned => {
                    crate::extensions::set_pinned(&id, !pinned);
                    this.refresh_site_panel(window, cx);
                }
                popups::MenuChoice::None => {}
            })
            .ok();
        })
        .detach();
    }

    /// A Boost row's switch: the Boost goes on or off, and the page restyles or loads again.
    fn toggle_boost(&mut self, id: &str) {
        let Some((page, url)) = self.site_page().zip(self.site_url()) else { return };
        let store = boosts::shared();
        let Some(target) = store.borrow().boost(id).map(boosts::BoostTarget::of) else { return };
        let refreshes = store.borrow_mut().update(&target, &[url], |boost| boost.is_enabled = !boost.is_enabled);
        for refresh in refreshes {
            match refresh {
                openarc_core::boosts::CoreBoostRefresh::None => {}
                openarc_core::boosts::CoreBoostRefresh::Restyle { script } => {
                    self.engine.evaluate(page, &script, Box::new(|_| {}))
                }
                openarc_core::boosts::CoreBoostRefresh::Reload => {
                    self.engine.evaluate(page, "location.reload(); undefined", Box::new(|_| {}))
                }
            }
        }
    }

    /// The "…" menu, with the browser window's items; those only the browser window does are off.
    fn show_site_more_menu(
        &mut self,
        url: String,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        #[derive(Clone, Copy)]
        enum Choice {
            ClearCache,
            ClearCookies,
            DeveloperMode,
            Manage,
            Add,
            AllSettings,
            VideoViewer,
            NewBoost,
            DescribeBoost,
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let has_page = self.site_page().is_some();
        let can_edit_boost = self.current_boost_host().is_some() && page_tools::is_web(&url);
        let mut items = vec![
            (MenuItem::new(ts("browser.site_control.clear_cache"), has_page), Choice::ClearCache),
            (MenuItem::new(ts("browser.site_control.clear_cookies"), has_page), Choice::ClearCookies),
            (MenuItem::separator(), Choice::None),
        ];
        if let Some(on) = panel::developer_mode_on(&url) {
            let title = if on { ts("browser.menu.developer_mode_off") } else { ts("browser.menu.developer_mode_on") };
            items.push((MenuItem::new(title, true), Choice::DeveloperMode));
        }
        items.extend([
            // The Boosts' list is the browser window's Library.
            (MenuItem::new(ts("browser.site_control.manage_boosts"), false), Choice::None),
            (MenuItem::new(ts("browser.site_control.new_boost_menu"), can_edit_boost), Choice::NewBoost),
            (MenuItem::new(ts("browser.menu.describe_boost"), can_edit_boost), Choice::DescribeBoost),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new(ts("browser.menu.toggle_video_viewer"), self.can_use_page_tools()), Choice::VideoViewer),
            (MenuItem::new(ts("browser.extensions.manage"), true), Choice::Manage),
            (MenuItem::new(ts("browser.extensions.add"), true), Choice::Add),
            (MenuItem::separator(), Choice::None),
            (
                MenuItem::new(
                    ts("browser.site_control.all_site_settings"),
                    openarc_core::site_permissions::origin(url.clone())
                        .is_some_and(|origin| origin.starts_with("http")),
                ),
                Choice::AllSettings,
            ),
        ]);
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            this.update_in(cx, |this, window, cx| {
                if matches!(choice, Choice::DeveloperMode) {
                    panel::toggle_developer_mode(&url, None);
                    this.refresh_site_panel(window, cx);
                    return;
                }
                this.close_site_panel(cx);
                match choice {
                    Choice::ClearCache | Choice::ClearCookies => {
                        if let Some(page) = this.site_page() {
                            panel::clear_site_data(
                                this.engine.clone(),
                                page,
                                &url,
                                matches!(choice, Choice::ClearCookies),
                            );
                        }
                    }
                    Choice::Manage => this.open_site_link("openarc://extensions/", window, cx),
                    Choice::Add => this.open_site_link("https://chromewebstore.google.com/", window, cx),
                    Choice::AllSettings => this.open_all_site_settings(&url, window, cx),
                    Choice::VideoViewer => this.toggle_video_viewer_tool(window, cx),
                    Choice::NewBoost => this.new_current_site_boost(window, cx),
                    Choice::DescribeBoost => {
                        if let Some(host) = this.current_boost_host() {
                            crate::ui::window::page_extras::show_boost_description_sheet(&host, false, window, cx);
                        }
                    }
                    Choice::DeveloperMode | Choice::None => {}
                }
            })
            .ok();
        })
        .detach();
    }
}

impl PageToolsHost for WebApp {
    type Key = PageId;

    fn page_tools(&mut self) -> &mut PageToolsState<PageId> {
        &mut self.site_controls.page_tools
    }

    fn page_tools_ref(&self) -> &PageToolsState<PageId> {
        &self.site_controls.page_tools
    }

    fn tool_note(&mut self, text: &'static str, cx: &mut Context<Self>) {
        let Some(page) = self.shown().map(|page| page.id) else { return };
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
            this.update(cx, |this, cx| {
                this.site_controls.tool_note = None;
                cx.notify();
            })
            .ok();
        });
        self.site_controls.tool_note = Some((page, text, timer));
        cx.notify();
    }

    fn tools_engine(&self) -> Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn shown_tool_page(&self) -> Option<(PageId, PageId, String)> {
        self.shown().map(|page| (page.id, page.id, page.url.clone()))
    }

    fn tool_pages(&self) -> Vec<(PageId, PageId, String)> {
        self.pages.iter().map(|page| (page.id, page.id, page.url.clone())).collect()
    }
}

impl AreaCaptureHost for WebApp {
    fn area_capture(&mut self) -> &mut AreaCaptureState {
        &mut self.site_controls.area_capture
    }

    fn capture_engine(&self) -> Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn capture_shown(&self) -> Option<(String, PageId)> {
        self.shown().map(|page| (page.id.to_string(), page.id))
    }

    fn capture_page_frame(&self, _: &str, window: &Window) -> gpui::Bounds<Pixels> {
        self.page_frame(window)
    }

    fn capture_shown_page_info(&self, tab: &str) -> Option<(String, String)> {
        let page = self.shown().filter(|page| page.id.to_string() == tab)?;
        Some((page.url.clone(), page.title.clone()))
    }

    /// Captures go to the Library's Media; an installed site's window has no Easels.
    fn capture_card_offers(&self) -> (bool, bool) {
        (crate::ui::window::media::captures_directory().is_some(), false)
    }
}

impl BoostsHost for WebApp {
    fn boosts_state(&mut self) -> &mut BoostsState {
        &mut self.site_controls.boosts
    }

    fn boosts_state_ref(&self) -> &BoostsState {
        &self.site_controls.boosts
    }

    fn boosts_store(&self) -> Rc<std::cell::RefCell<boosts::BoostStore>> {
        boosts::shared()
    }

    fn boosts_engine(&self) -> Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn boost_shown(&self) -> Option<(String, PageId, String)> {
        self.shown().map(|page| (page.id.to_string(), page.id, page.url.clone()))
    }

    fn boost_page(&self, tab: &str) -> Option<PageId> {
        self.pages.iter().find(|page| page.id.to_string() == tab).map(|page| page.id)
    }

    fn boost_pages(&self) -> (Vec<PageId>, Vec<String>) {
        self.pages.iter().map(|page| (page.id, page.url.clone())).unzip()
    }
}

impl SiteControlsHost for WebApp {
    fn site_controls_state(&mut self) -> &mut SiteControlsState {
        &mut self.site_controls.state
    }

    fn site_engine(&self) -> Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn site_url(&self) -> Option<String> {
        self.shown().map(|page| page.url.clone()).filter(|url| !url.is_empty())
    }

    fn site_page(&self) -> Option<PageId> {
        self.shown().map(|page| page.id)
    }

    fn site_profile(&self) -> Option<String> {
        // The installed app opens its pages in its own data directory's default store.
        Some(crate::profiles::WINDOW_PROFILE.to_owned())
    }

    fn site_snapshot(&self, window: &Window) -> Snapshot {
        let url = self.site_url().unwrap_or_default();
        let web = url.starts_with("http://") || url.starts_with("https://");
        let tools = self.can_use_page_tools();
        let mut enabled = vec![Key::Share];
        if web && self.current_boost_host().is_some() {
            enabled.push(Key::NewBoost);
        }
        if self.can_capture_area() {
            enabled.push(Key::Capture);
        }
        if self.site_page().is_some() {
            enabled.push(Key::CaptureFullPage);
        }
        if tools {
            enabled.extend([Key::Reader, Key::DarkMode, Key::Summarize]);
            if web {
                enabled.push(Key::NotifyMe);
            }
        }
        let mut lit = Vec::new();
        if self.is_reader_shown() {
            lit.push(Key::Reader);
        }
        if self.is_site_dark_mode_on() {
            lit.push(Key::DarkMode);
        }
        if web && crate::page_watches::watch_for(&url).is_some() {
            lit.push(Key::NotifyMe);
        }
        let tiles = self
            .site_controls
            .extensions
            .iter()
            .map(|extension| Tile {
                id: extension.id.clone(),
                name: extension.name.clone(),
                icon: extension.icon.clone(),
                enabled: extension.enabled,
            })
            .collect();
        let boosts = boosts::shared()
            .borrow()
            .matching(&url)
            .into_iter()
            .map(|boost| BoostRow {
                id: boost.sync_id.clone(),
                title: boosts::display_title(boost),
                enabled: boost.is_enabled,
            })
            .collect();
        let level = self.shown().and_then(|page| page.security_level);
        Snapshot {
            enabled,
            lit,
            tiles,
            boosts,
            settings: panel::site_setting_rows(self, &url),
            security: openarc_core::web::security::page_security(url, level),
            can_open_more: self.site_page().is_some(),
            dark: Theme::for_window(window).dark,
        }
    }

    /// The card centered under the Extensions button, its arrow's tip at the button's bottom edge. As a popover, it
    /// may reach past the window's edge.
    fn site_controls_place(&self, height: f32, window: &Window, _cx: &gpui::App) -> (Point<Pixels>, f32) {
        let viewport = window.viewport_size();
        let edge = if window.is_fullscreen() { px(0.) } else { EDGE };
        let button = theme::CHROME_BUTTON_SIZE;
        let button_center = viewport.width - edge - TOOLBAR_PADDING - button - super::BUTTON_SPACING - button / 2.;
        let left = button_center - px(CARD_WIDTH / 2.);
        let top = (EDGE + button + px(TIP_FROM_BUTTON_BOTTOM)).min(viewport.height - px(height)).max(px(0.));
        (point(left, top), CARD_WIDTH / 2.)
    }

    fn site_controls_event(&mut self, event: SiteControlsEvent, window: &mut Window, cx: &mut Context<Self>) {
        let origin = self.site_controls.state.origin();
        let url = self.site_url().unwrap_or_default();
        match event {
            SiteControlsEvent::Key(Key::Share, bounds) => {
                crate::platform::share(window, gpui::Bounds::new(origin + bounds.origin, bounds.size), &url);
            }
            // Reader and Dark Mode switch the page in place: the popover stays, its key lit or not.
            SiteControlsEvent::Key(Key::Reader, _) => {
                self.toggle_reader_tool(window, cx);
                self.refresh_site_panel(window, cx);
            }
            SiteControlsEvent::Key(Key::DarkMode, _) => {
                self.toggle_site_dark_mode_tool(window, cx);
                self.refresh_site_panel(window, cx);
            }
            SiteControlsEvent::Key(key, _) => {
                self.close_site_panel(cx);
                match key {
                    Key::CaptureFullPage => self.capture_full_page(window, cx),
                    Key::Reader => self.toggle_reader_tool(window, cx),
                    Key::DarkMode => self.toggle_site_dark_mode_tool(window, cx),
                    Key::Summarize => self.summarize_page_tool(window, cx),
                    Key::NotifyMe => self.watch_page(window, cx),
                    Key::Capture => self.begin_area_capture(window, cx),
                    Key::NewBoost => {
                        if let Some(target) = self.current_site_boost_target() {
                            self.open_boost_editor(target, window, cx);
                        }
                    }
                    Key::Share => {}
                }
            }
            SiteControlsEvent::Extension(id) => {
                self.close_site_panel(cx);
                self.open_extension(&id, window, cx);
            }
            SiteControlsEvent::ExtensionMenu(id, position) => {
                self.show_extension_menu(&id, origin + position, window, cx)
            }
            SiteControlsEvent::AddExtension => {
                self.close_site_panel(cx);
                self.open_site_link("https://chromewebstore.google.com/", window, cx);
            }
            SiteControlsEvent::ManageExtensions => {
                self.close_site_panel(cx);
                self.open_site_link("openarc://extensions/", window, cx);
            }
            SiteControlsEvent::ToggleBoost(id) => {
                self.toggle_boost(&id);
                self.refresh_site_panel(window, cx);
            }
            SiteControlsEvent::EditBoost(id) => {
                self.close_site_panel(cx);
                let target = boosts::shared().borrow().boost(&id).map(boosts::BoostTarget::of);
                if let Some(target) = target {
                    self.open_boost_editor(target, window, cx);
                }
            }
            SiteControlsEvent::Setting(kind, value, position) => {
                self.show_site_setting_menu(kind, value, url, origin + position, window, cx)
            }
            SiteControlsEvent::Certificate => {
                self.close_site_panel(cx);
                if let Some(page) = self.site_page() {
                    crate::platform::show_certificates(window, &self.engine.certificate_chain(page));
                }
            }
            SiteControlsEvent::More(position) => self.show_site_more_menu(url, origin + position, window, cx),
            SiteControlsEvent::Dismiss => self.close_site_panel(cx),
        }
        cx.notify();
    }

    fn open_site_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.create_page(url, window, cx);
        self.focus_page(window, cx);
        cx.notify();
    }
}

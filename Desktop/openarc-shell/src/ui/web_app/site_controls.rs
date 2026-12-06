//! The Extensions button of an installed site's window: the browser window's site control center, its arrow under
//! the button, as AppKit's `BrowserWebAppToolbarNSView` shows `BrowserNativeExtensionPopoverPresenter`'s. The panel
//! lists the app profile's extensions, whose popups open in their panel beside the window, the site's Boosts and
//! settings, and the connection. What only the browser window does (a new Boost, Capture, Reader, Dark Mode,
//! Summarize, Notify Me, the video viewer) stays off here; an address the panel links to opens in the window over
//! the page, as a page the site opens does, so it reads the app's own profile.

use gpui::{Context, Pixels, Point, Window, point, px};

use super::{EDGE, TOOLBAR_PADDING, WebApp};
use crate::{
    boosts,
    engine::{PageEngine, PageId},
    extensions::Extension,
    ui::{
        theme::{self, Theme},
        window::{
            extensions as popups,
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
}

impl WebApp {
    /// The Extensions button: the control center opens under it, or goes when it shows.
    pub(super) fn toggle_site_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.site_controls.state.is_open() {
            self.close_site_panel(cx);
            return;
        }
        if self.site_url().is_none() {
            return;
        }
        self.site_controls.extensions = popups::installed(self.engine.as_ref());
        self.open_site_panel(window, cx);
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
        });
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
            let Some(choice) = popups::show_menu(&anchor, position, &items) else { return };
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
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let has_page = self.site_page().is_some();
        let mut items = vec![
            (MenuItem::new("Clear Cache", has_page), Choice::ClearCache),
            (MenuItem::new("Clear Cookies", has_page), Choice::ClearCookies),
            (MenuItem::separator(), Choice::None),
        ];
        if let Some(on) = panel::developer_mode_on(&url) {
            let title =
                if on { "Turn off Developer Mode for this site" } else { "Turn on Developer Mode for this site" };
            items.push((MenuItem::new(title, true), Choice::DeveloperMode));
        }
        items.extend([
            (MenuItem::new("Manage Boosts…", false), Choice::None),
            (MenuItem::new("New Boost…", false), Choice::None),
            (MenuItem::new("New Boost from Description…", false), Choice::None),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new("Show Video Viewer", false), Choice::None),
            (MenuItem::new("Manage", true), Choice::Manage),
            (MenuItem::new("Add Extension…", true), Choice::Add),
            (MenuItem::separator(), Choice::None),
            (
                MenuItem::new(
                    "All Site Settings…",
                    openarc_core::site_permissions::origin(url.clone())
                        .is_some_and(|origin| origin.starts_with("http")),
                ),
                Choice::AllSettings,
            ),
        ]);
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(position, &menu) else { return };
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
                    Choice::DeveloperMode | Choice::None => {}
                }
            })
            .ok();
        })
        .detach();
    }
}

impl SiteControlsHost for WebApp {
    fn site_controls_state(&mut self) -> &mut SiteControlsState {
        &mut self.site_controls.state
    }

    fn site_engine(&self) -> std::rc::Rc<dyn PageEngine> {
        self.engine.clone()
    }

    fn site_url(&self) -> Option<String> {
        self.shown().map(|page| page.url.clone()).filter(|url| !url.is_empty())
    }

    fn site_page(&self) -> Option<PageId> {
        self.shown().map(|page| page.id)
    }

    fn site_snapshot(&self, window: &Window) -> Snapshot {
        let url = self.site_url().unwrap_or_default();
        let web = url.starts_with("http://") || url.starts_with("https://");
        let mut enabled = vec![Key::Share];
        if self.site_page().is_some() {
            enabled.push(Key::CaptureFullPage);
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
        let scheme = url.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
        Snapshot {
            enabled,
            lit: Vec::new(),
            tiles,
            boosts,
            settings: panel::site_setting_rows(self.engine.as_ref(), self.site_page(), &url),
            secure: web.then(|| scheme.as_deref() == Some("https")),
            can_open_more: self.site_page().is_some(),
            dark: Theme::for_window(window).dark,
        }
    }

    /// The card centered under the Extensions button, its arrow's tip at the button's bottom edge. As a popover, it
    /// may reach past the window's edge.
    fn site_controls_place(&self, height: f32, window: &Window) -> (Point<Pixels>, f32) {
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
            SiteControlsEvent::Key(key, _) => {
                self.close_site_panel(cx);
                if key == Key::CaptureFullPage {
                    self.capture_full_page(window, cx);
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
            // The Boost editor is the browser window's.
            SiteControlsEvent::EditBoost(_) => {}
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

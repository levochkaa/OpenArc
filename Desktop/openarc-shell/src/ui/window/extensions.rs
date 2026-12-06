//! Extension buttons beside Copy Link, as the Mac app's `BrowserSiteControlsNSView` shows the pinned ones, and the
//! panel an action opens (`BrowserNativeExtensionPopoverPresenter`): a small titled window near the browser window's
//! corner, its page the extension's popup, sized to the page's content.

use gpui::{AppContext as _, Context, Window, WindowBounds, WindowOptions, point, prelude::*, px, size};

use super::BrowserWindow;
use crate::extensions::{self, ActionResult};

/// The panel: 320 by 200 points until the page says its size, under the system's title bar, 40 pt in from the browser
/// window's leading edge and 10 pt below its top (`actionWindowOffset`).
const POPUP_WIDTH: f32 = 320.;
const POPUP_HEIGHT: f32 = 200.;
const POPUP_OFFSET: (f32, f32) = (40., 10.);

impl BrowserWindow {
    /// The window profile's extensions, and which are pinned.
    pub(super) fn refresh_extensions(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = crate::profiles::directory(crate::profiles::WINDOW_PROFILE) else { return };
        let installed =
            self.engine.installed_extensions(&profile).map(|json| extensions::parse(&json)).unwrap_or_default();
        let pinned = extensions::pinned(&installed);
        if installed != self.extensions || pinned != self.pinned_extensions {
            self.extensions = installed;
            self.pinned_extensions = pinned;
            cx.notify();
        }
    }

    /// A pinned extension's button: its action runs; a popup opens in its panel.
    pub(super) fn open_extension(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_extension_popup(cx);
        let Some(profile) = crate::profiles::directory(crate::profiles::WINDOW_PROFILE) else { return };
        if !self.extensions.iter().any(|extension| extension.id == id && extension.enabled) {
            return;
        }
        let ActionResult::Popup(url) =
            extensions::action_result(self.engine.run_extension_action(&profile, id).as_deref())
        else {
            return;
        };
        let active = self.session.shown_tab().map(|tab| (tab.url().to_owned(), tab.display_title()));
        let origin = window.bounds().origin + point(px(POPUP_OFFSET.0), px(POPUP_OFFSET.1));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
                origin,
                size(px(POPUP_WIDTH), px(POPUP_HEIGHT)),
            ))),
            titlebar: Some(gpui::TitlebarOptions {
                title: None,
                appears_transparent: false,
                traffic_light_position: None,
            }),
            kind: gpui::WindowKind::Floating,
            focus: true,
            show: true,
            is_resizable: false,
            is_minimizable: false,
            ..WindowOptions::default()
        };
        let engine = self.engine.clone();
        let browser = cx.entity().downgrade();
        match cx.open_window(options, move |popup, cx| {
            cx.new(|cx| ExtensionPopup::new(engine, url, active, browser, popup, cx))
        }) {
            Ok(handle) => self.extension_popup = Some(handle.into()),
            Err(error) => log::error!("no window for the extension's popup: {error:#}"),
        }
    }

    /// A pinned extension's menu, item for item as the Mac app's `BrowserNativeExtensionMenus.menu`; Site Access
    /// shows its choices, as the Mac app's does, without acting on them.
    pub(super) fn show_extension_menu(
        &mut self,
        id: &str,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(extension) = self.extensions.iter().find(|extension| extension.id == id).cloned() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let pinned = self.pinned_extensions.iter().any(|pinned| pinned.id == id);
        let host = self
            .session
            .shown_tab()
            .and_then(|tab| openarc_core::web::display::url_display_string(tab.url().to_owned()))
            .and_then(|display| display.split('/').next().map(str::to_owned))
            .filter(|host| !host.is_empty());
        #[derive(Clone)]
        enum Choice {
            Store,
            Details,
            Remove,
            TogglePinned,
            None,
        }
        let mut items = vec![
            (MenuItem::new(extension.name.clone(), true), Choice::Store),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new("This Can Read and Change Site Data", true), Choice::None),
            (MenuItem::new("When You Click the Extension", true).nested(1), Choice::None),
        ];
        if let Some(host) = host {
            items.push((MenuItem::new(format!("On {host}"), true).nested(1), Choice::None));
        }
        let mut all_sites = MenuItem::new("On All Sites", true).nested(1);
        all_sites.symbol = Some("checkmark".to_owned());
        items.extend([
            (all_sites, Choice::None),
            (MenuItem::separator().nested(1), Choice::None),
            (MenuItem::new("Learn More About Site Access", true).nested(1), Choice::None),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new("Remove from OpenArc", true), Choice::Remove),
            (MenuItem::new(if pinned { "Unpin" } else { "Pin" }, true), Choice::TogglePinned),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new("Manage Extension", true), Choice::Details),
            (MenuItem::new("View Web Permissions", true), Choice::Details),
            (MenuItem::separator(), Choice::None),
            (MenuItem::new("Inspect Popup", false), Choice::None),
        ]);
        let id = id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(position, &menu) else { return };
            let choice = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| {
                match choice {
                    Choice::Store => {
                        this.open_url_in_new_tab(&format!("https://chromewebstore.google.com/detail/{id}"), window, cx)
                    }
                    Choice::Details => this.open_url_in_new_tab(&format!("openarc://extensions/?id={id}"), window, cx),
                    Choice::Remove => {
                        if let Some(profile) = crate::profiles::directory(crate::profiles::WINDOW_PROFILE) {
                            this.engine.remove_extension(&profile, &id);
                        }
                        this.refresh_extensions(cx);
                    }
                    Choice::TogglePinned => {
                        extensions::set_pinned(&id, !pinned);
                        this.refresh_extensions(cx);
                    }
                    Choice::None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_url_in_new_tab(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_extension_popup(cx);
        self.session.open_tab(url);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    pub(super) fn close_extension_popup(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.extension_popup.take() {
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
    }
}

/// The action's panel: the popup page, the active tab answered to `chrome.tabs`, the panel sized to the page.
struct ExtensionPopup {
    surface: crate::platform::PageSurface,
    page: Option<crate::engine::PageId>,
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    _poll: Option<gpui::Task<()>>,
}

impl ExtensionPopup {
    fn new(
        engine: std::rc::Rc<dyn crate::engine::PageEngine>,
        url: String,
        active: Option<(String, String)>,
        browser: gpui::WeakEntity<BrowserWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = crate::platform::PageSurface::new(window, cx, |_| {}).expect("a surface for the popup page");
        // SAFETY: the surface's handle is live while the surface is, which this panel keeps.
        let page =
            unsafe { engine.create_page(surface.parent(), (POPUP_WIDTH as i32, POPUP_HEIGHT as i32), &url, false) };
        if let Some(page) = page {
            surface.set_page(page, engine.clone());
        }
        // Clicking back in the browser window closes the panel, as a click anywhere else in the app does.
        cx.observe_window_activation(window, move |_, popup, cx| {
            if !popup.is_window_active() {
                browser.update(cx, |browser, cx| browser.close_extension_popup(cx)).ok();
            }
        })
        .detach();
        let poll = page.map(|page| {
            let engine = engine.clone();
            let script = active.map(|(url, title)| extensions::active_tab_script(&url, &title));
            cx.spawn_in(window, async move |_, cx| {
                // The page answers chrome.tabs as soon as it runs, then says how big its content is, a few times
                // while it settles.
                let mut last = None;
                for round in 0..10 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(if round == 0 { 150 } else { 300 }))
                        .await;
                    if let Some(script) = &script {
                        engine.evaluate(page, script, Box::new(|_| {}));
                    }
                    let (sender, receiver) = async_channel::bounded(1);
                    engine.evaluate(
                        page,
                        "JSON.stringify([document.body ? document.body.scrollWidth : 0, document.body ? document.body.scrollHeight : 0])",
                        Box::new(move |value| {
                            sender.try_send(value).ok();
                        }),
                    );
                    let Some(value) = receiver.recv().await.ok().flatten() else { continue };
                    let Ok(serde_json::Value::Array(sides)) = serde_json::from_str::<serde_json::Value>(&value) else {
                        continue;
                    };
                    let side = |index: usize, low: f64, high: f64| {
                        sides.get(index).and_then(serde_json::Value::as_f64).unwrap_or(low).clamp(low, high) as f32
                    };
                    // Chrome's limits for an action popup: 25 to 800 points wide, 25 to 600 tall.
                    let wanted = (side(0, 25., 800.), side(1, 25., 600.));
                    if last != Some(wanted) {
                        last = Some(wanted);
                        cx.update(|window, _| window.resize(size(px(wanted.0), px(wanted.1)))).ok();
                    }
                }
            })
        });
        Self { surface, page, engine, _poll: poll }
    }
}

impl Drop for ExtensionPopup {
    fn drop(&mut self) {
        if let Some(page) = self.page.take() {
            self.engine.close(page);
        }
    }
}

impl gpui::Render for ExtensionPopup {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        // The system's title bar sits above the content: the page fills the rest.
        gpui::div()
            .size_full()
            .child(gpui::div().id("browser.extensions.action-popup").size_full().child(self.surface.element()))
    }
}

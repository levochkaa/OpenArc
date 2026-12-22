//! Extension buttons beside Copy Link, as the Mac app's `BrowserSiteControlsNSView` shows the pinned ones, and the
//! panel an action opens (`BrowserNativeExtensionPopoverPresenter`): a small titled window near the browser window's
//! corner, its page the extension's popup, sized to the page's content.

use gpui::{App, AppContext as _, Context, Window, WindowBounds, WindowOptions, point, prelude::*, px, size};

use super::BrowserWindow;
use crate::extensions::{self, ActionResult};
use crate::ui::settings::ts;

/// The panel: 320 by 200 points until the page says its size, under the system's title bar, 40 pt in from the browser
/// window's leading edge and 10 pt below its top (`actionWindowOffset`).
const POPUP_WIDTH: f32 = 320.;
const POPUP_HEIGHT: f32 = 200.;
const POPUP_OFFSET: (f32, f32) = (40., 10.);

// The body's scroll box excludes borders and margins. In particular the first and last
// child's vertical margins can collapse through the body. The root's laid-out height
// includes those margins, unlike its scrollHeight which is at least the initial viewport.
const POPUP_SIZE: &str = r#"(() => {
    const body = document.body;
    if (!body) return null;
    const root = document.documentElement;
    const style = getComputedStyle(body);
    const px = name => parseFloat(style[name]) || 0;
    // In quirks mode the body's scroll box is the viewport. Adding the
    // margins to it on each pass would keep growing the panel.
    if (document.scrollingElement === body) {
        return JSON.stringify([
            Math.ceil(body.offsetWidth + px("marginLeft") + px("marginRight")),
            Math.ceil(body.offsetTop + body.offsetHeight + px("marginBottom"))
        ]);
    }
    const width = body.scrollWidth + px("borderLeftWidth") + px("borderRightWidth")
        + px("marginLeft") + px("marginRight");
    const height = Math.max(root.getBoundingClientRect().height,
        body.offsetTop + body.scrollHeight + px("borderTopWidth") + px("borderBottomWidth") + px("marginBottom"));
    return JSON.stringify([Math.ceil(width), Math.ceil(height)]);
})()"#;

/// Only a toolbar press may run the action and grant activeTab. A request from
/// chrome.action.openPopup already carries the popup URL resolved by Chromium.
#[derive(Clone, Copy)]
pub(crate) enum PopupSource<'a> {
    Toolbar(&'a str),
    #[cfg(target_os = "macos")]
    Programmatic(&'a str),
}

#[cfg(target_os = "macos")]
fn popup_owner(url: &str, page: u64, shown: Option<u64>, active: bool, occupied: bool) -> Option<&str> {
    if !active || occupied || shown != Some(page) {
        return None;
    }
    extension_owner(url)
}

pub(super) fn extension_owner(url: &str) -> Option<&str> {
    let (id, _) = url.strip_prefix("chrome-extension://")?.split_once('/')?;
    (id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))).then_some(id)
}

impl BrowserWindow {
    /// The window profile's extensions, and which are pinned.
    pub(super) fn refresh_extensions(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = crate::profiles::directory(&self.session.shown_page_profile()) else { return };
        let installed =
            self.engine.installed_extensions(&profile).map(|json| extensions::parse(&json)).unwrap_or_default();
        let pinned = extensions::pinned(&installed);
        if installed != self.extensions || pinned != self.pinned_extensions {
            // WebKit pages keep Chromium's extensions on or off in step.
            #[cfg(target_os = "macos")]
            if installed != self.extensions {
                crate::engine::webkit::chromium_extensions_changed();
            }
            self.extensions = installed;
            self.pinned_extensions = pinned;
            cx.notify();
        }
    }

    /// A pinned extension's button: its action runs; a popup opens in its panel.
    pub(super) fn open_extension(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.close_extension_popup(cx);
        self.present_extension(id, PopupSource::Toolbar(id), window, cx)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn requested_popup(
        &mut self,
        page: u64,
        url: &str,
        request: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Delivery is asynchronous. Re-check the original page and window before
        // opening a panel in the current profile. Never replace an existing panel.
        let owner =
            popup_owner(url, page, self.shown_page(), window.is_window_active(), self.extension_popup.is_some());
        let shown = openarc_chrome::popup_pending(request)
            && !self.is_incognito()
            && owner.is_some_and(|id| self.present_extension(id, PopupSource::Programmatic(url), window, cx));
        openarc_chrome::popup_reply(request, shown);
    }

    fn present_extension(
        &mut self,
        id: &str,
        source: PopupSource<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The engine's list as it is now, as the Mac app reads it when its Extensions menu opens: one just loaded
        // has no row yet.
        self.refresh_extensions(cx);
        if !self.extensions.iter().any(|extension| extension.id == id && extension.enabled) {
            return false;
        }
        let active = self.session.shown_tab().map(|tab| (tab.url().to_owned(), tab.display_title()));
        let browser = cx.entity().downgrade();
        match open_popup_in_profile(
            self.engine.clone(),
            &self.session.shown_page_profile(),
            source,
            active,
            window,
            cx,
            move |reason, cx| {
                browser
                    .update(cx, |browser, cx| match reason {
                        PopupDismissal::PageClosed => browser.close_extension_popup(cx),
                        PopupDismissal::LostFocus => browser.dismiss_extension_on_press(cx),
                        PopupDismissal::Escape => {
                            browser.extension_popup_escaped = browser.extension_popup.is_some();
                            browser.close_extension_popup(cx);
                        }
                    })
                    .ok();
            },
        ) {
            Ok(popup) => {
                self.extension_popup_escaped = false;
                self.extension_popup = Some((id.to_owned(), popup));
                true
            }
            // The side panel the action asked for; one that ran by itself or failed opens the extension's side
            // panel too, if it has one (`BrowserChromeModel.openExtension`).
            Err(result @ (ActionResult::SidePanel | ActionResult::Handled | ActionResult::Failed)) => {
                if matches!(source, PopupSource::Toolbar(_)) {
                    self.open_extension_side_panel(id, None, None, window, cx);
                    // A service worker may open the panel in a later event.
                    return matches!(result, ActionResult::Handled);
                }
                false
            }
            Err(ActionResult::Popup(_)) => false,
        }
    }

    /// A pinned extension's button: its action, or nothing more when the button's press already closed that
    /// extension's panel as a click outside it.
    pub(super) fn extension_button_clicked(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_popup_dismissed.take().is_some_and(|(dismissed, mut press)| dismissed == id && press.take()) {
            return;
        }
        self.open_extension(id, window, cx);
    }

    /// A pinned extension's menu, item for item as the Mac app's `BrowserNativeExtensionMenus.menu`.
    pub(super) fn show_extension_menu(
        &mut self,
        id: &str,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(extension) = self.extensions.iter().find(|extension| extension.id == id).cloned() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let pinned = self.pinned_extensions.iter().any(|pinned| pinned.id == id);
        let items = menu_items(&extension, pinned, self.session.shown_tab().map(|tab| tab.url()));
        let id = id.to_owned();
        let directory = self.session.shown_page_profile();
        cx.spawn_in(window, async move |this, cx| {
            let Some(choice) = show_menu(&anchor, cx, position, &items).await else { return };
            this.update_in(cx, |this, window, cx| {
                if this.session.shown_page_profile() != directory {
                    return;
                }
                match choice {
                    MenuChoice::Store => this.open_url_in_new_tab(&store_url(&id), window, cx),
                    MenuChoice::Details => this.open_url_in_new_tab(&details_url(&id), window, cx),
                    MenuChoice::Remove => {
                        if let Some(profile) = crate::profiles::directory(&this.session.shown_page_profile()) {
                            this.engine.remove_extension(&profile, &id);
                        }
                        this.refresh_extensions(cx);
                    }
                    MenuChoice::TogglePinned => {
                        extensions::set_pinned(&id, !pinned);
                        this.refresh_extensions(cx);
                    }
                    MenuChoice::None => {}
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

    pub(super) fn extension_mouse_down(&mut self, event: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        self.dismiss_extension_on_press(cx);
        // The same button is rendered in either the toolbar or the sidebar. A click anywhere
        // else closes the panel but must leave that button ready for the very next press.
        if let Some((id, _)) = &self.extension_popup_dismissed {
            let anchor = format!("browser.extensions.pinned.{id}");
            let bounds = self.tooltips.anchors.borrow().get(anchor.as_str()).copied();
            if !pressed_popup_button(bounds, event.button, event.position) {
                self.extension_popup_dismissed = None;
            }
        }
    }

    fn dismiss_extension_on_press(&mut self, cx: &mut Context<Self>) {
        if let Some((id, _)) = &self.extension_popup {
            let mut press = super::site_controls::PressDismissal::default();
            press.note();
            self.extension_popup_dismissed = Some((id.clone(), press));
            self.close_extension_popup(cx);
        }
    }

    pub(super) fn close_extension_popup(&mut self, cx: &mut gpui::App) {
        if let Some((_, handle)) = self.extension_popup.take() {
            close_popup(handle, cx);
        }
    }
}

/// Detach the page before removing the native parent, whichever type of window opened it.
pub(crate) fn close_popup(handle: gpui::AnyWindowHandle, cx: &mut App) {
    if let Some(handle) = handle.downcast::<ExtensionPopup>() {
        handle
            .update(cx, |view, popup, _| {
                view.close_page();
                popup.remove_window();
            })
            .ok();
    }
}

/// The window profile's extensions as the engine lists them.
pub(crate) fn installed(engine: &dyn crate::engine::PageEngine) -> Vec<extensions::Extension> {
    crate::profiles::directory(crate::profiles::WINDOW_PROFILE)
        .and_then(|profile| engine.installed_extensions(&profile))
        .map(|json| extensions::parse(&json))
        .unwrap_or_default()
}

/// Runs the extension's action for the page in use (`active`: its address and title); a popup opens in its panel
/// near `window`'s leading corner, and `dismiss` runs once the person clicks back in the app's other windows. An
/// action that opened no popup gives what it did instead.
pub(crate) fn open_popup(
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    id: &str,
    active: Option<(String, String)>,
    window: &Window,
    cx: &mut App,
    dismiss: impl Fn(&mut App) + 'static,
) -> Result<gpui::AnyWindowHandle, ActionResult> {
    open_popup_in_profile(
        engine,
        crate::profiles::WINDOW_PROFILE,
        PopupSource::Toolbar(id),
        active,
        window,
        cx,
        move |_, cx| dismiss(cx),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PopupDismissal {
    LostFocus,
    PageClosed,
    Escape,
}

/// A small window can change profiles. Both the action and its popup must use the page's profile.
pub(crate) fn open_popup_in_profile(
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    directory: &str,
    source: PopupSource<'_>,
    active: Option<(String, String)>,
    window: &Window,
    cx: &mut App,
    dismiss: impl Fn(PopupDismissal, &mut App) + 'static,
) -> Result<gpui::AnyWindowHandle, ActionResult> {
    let profile = crate::profiles::directory(directory).ok_or(ActionResult::Failed)?;
    let popup_profile = (directory != crate::profiles::WINDOW_PROFILE).then_some(profile.as_str());
    let (url, active) = match source {
        PopupSource::Toolbar(id) => {
            match extensions::action_result(engine.run_extension_action(&profile, id).as_deref()) {
                ActionResult::Popup(url) => (url, active),
                other => return Err(other),
            }
        }
        #[cfg(target_os = "macos")]
        // Do not inject the toolbar's URL/title fallback into a popup opened
        // without a user gesture. Chromium controls which tab details it sees.
        PopupSource::Programmatic(url) => (url.to_owned(), None),
    };
    let origin = window.bounds().origin + point(px(POPUP_OFFSET.0), px(POPUP_OFFSET.1));
    let options = WindowOptions {
        // On the browser window's display: GPUI places a window on the main one otherwise.
        display_id: window.display(cx).map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(origin, size(px(POPUP_WIDTH), px(POPUP_HEIGHT))))),
        titlebar: Some(gpui::TitlebarOptions { title: None, appears_transparent: false, traffic_light_position: None }),
        kind: gpui::WindowKind::Floating,
        focus: true,
        show: true,
        is_resizable: false,
        is_minimizable: false,
        ..WindowOptions::default()
    };
    // Over its window, at its level: covered where the window is.
    let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
    let owner = window.window_handle().window_id();
    match cx.open_window_sync(options, move |popup, cx| {
        crate::platform::attach_child_window(parent, popup);
        let view = cx.new(|cx| ExtensionPopup::new(engine, popup_profile, url, active, dismiss, owner, popup, cx));
        #[cfg(target_os = "linux")]
        {
            let weak = view.downgrade();
            popup.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |view, _| view.close_page()).ok();
                true
            });
        }
        view
    }) {
        Ok(handle) if handle.read(cx).is_ok_and(|view| view.page.is_some()) => Ok(handle.into()),
        Ok(handle) => {
            close_popup(handle.into(), cx);
            Err(ActionResult::Failed)
        }
        Err(error) => {
            log::error!("no window for the extension's popup: {error:#}");
            Err(ActionResult::Failed)
        }
    }
}

/// What an extension's menu item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuChoice {
    Store,
    Details,
    Remove,
    TogglePinned,
    None,
}

/// An extension's menu, item for item as the Mac app's `BrowserNativeExtensionMenus.menu`, for the page at `url`;
/// Site Access shows its choices, as the Mac app's does, without acting on them.
pub(crate) fn menu_items(
    extension: &extensions::Extension,
    pinned: bool,
    url: Option<&str>,
) -> Vec<(openarc_native::MenuItem, MenuChoice)> {
    use openarc_native::MenuItem;
    let host = url
        .and_then(|url| openarc_core::web::display::url_display_string(url.to_owned()))
        .and_then(|display| display.split('/').next().map(str::to_owned))
        .filter(|host| !host.is_empty());
    let mut items = vec![
        (MenuItem::new(extension.name.clone(), true), MenuChoice::Store),
        (MenuItem::separator(), MenuChoice::None),
        (MenuItem::new(ts("browser.extensions.site_access.menu"), true), MenuChoice::None),
        (MenuItem::new(ts("browser.extensions.site_access.on_click"), true).nested(1), MenuChoice::None),
    ];
    if let Some(host) = host {
        items.push((
            MenuItem::new(crate::ui::settings::tf("browser.extensions.site_access.current_site", &[&host]), true)
                .nested(1),
            MenuChoice::None,
        ));
    }
    let mut all_sites = MenuItem::new(ts("browser.extensions.site_access.all_sites"), true).nested(1);
    all_sites.symbol = Some("checkmark".to_owned());
    items.extend([
        (all_sites, MenuChoice::None),
        (MenuItem::separator().nested(1), MenuChoice::None),
        (MenuItem::new(ts("browser.extensions.site_access.learn_more"), true).nested(1), MenuChoice::None),
        (MenuItem::separator(), MenuChoice::None),
        (MenuItem::new(ts("browser.extensions.remove_from_openarc"), true), MenuChoice::Remove),
        (
            MenuItem::new(if pinned { ts("browser.extensions.unpin") } else { ts("browser.extensions.pin") }, true),
            MenuChoice::TogglePinned,
        ),
        (MenuItem::separator(), MenuChoice::None),
        (MenuItem::new(ts("browser.extensions.manage_extension"), true), MenuChoice::Details),
        (MenuItem::new(ts("browser.extensions.view_web_permissions"), true), MenuChoice::Details),
        (MenuItem::separator(), MenuChoice::None),
        (MenuItem::new(ts("browser.extensions.inspect_popup"), false), MenuChoice::None),
    ]);
    items
}

/// Shows the menu at `position` and answers what its chosen item does.
pub(crate) async fn show_menu(
    anchor: &crate::platform::MenuAnchor,
    cx: &gpui::AsyncApp,
    position: gpui::Point<gpui::Pixels>,
    items: &[(openarc_native::MenuItem, MenuChoice)],
) -> Option<MenuChoice> {
    let menu: Vec<openarc_native::MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
    anchor.show(cx, position, &menu).await.map(|chosen| items[chosen].1)
}

/// The extension's page in the Web Store.
pub(crate) fn store_url(id: &str) -> String {
    format!("https://chromewebstore.google.com/detail/{id}")
}

/// The extension's details in the engine's extensions page.
pub(crate) fn details_url(id: &str) -> String {
    format!("openarc://extensions/?id={id}")
}

/// Removes the extension from the window profile.
pub(crate) fn remove(engine: &dyn crate::engine::PageEngine, id: &str) {
    if let Some(profile) = crate::profiles::directory(crate::profiles::WINDOW_PROFILE) {
        engine.remove_extension(&profile, id);
    }
}

/// The action's panel: the popup page, the active tab answered to `chrome.tabs`, the panel sized to the page.
struct ExtensionPopup {
    surface: crate::platform::PageSurface,
    page: Option<crate::engine::PageId>,
    engine: std::rc::Rc<dyn crate::engine::PageEngine>,
    #[cfg(target_os = "linux")]
    clipped_size: Option<(gpui::Size<gpui::Pixels>, f32)>,
    _poll: Option<gpui::Task<()>>,
    _escape: gpui::Subscription,
    dismiss: async_channel::Sender<PopupDismissal>,
}

/// A popup can close its own WebContents after completing an action. Its native window
/// still belongs to the shell, including when the owner is a small window or installed app.
pub(super) fn popup_page_closed(page: crate::engine::PageId, cx: &App) {
    for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<ExtensionPopup>()) {
        if let Ok(popup) = handle.read(cx)
            && popup.page == Some(page)
        {
            popup.dismiss.try_send(PopupDismissal::PageClosed).ok();
            return;
        }
    }
}

/// With keyboard focus inside Chromium, the native child sends a page shortcut instead of
/// a GPUI keystroke. Only the popup that owns this page may take it, even with multiple windows.
pub(super) fn handle_page_escape(page: crate::engine::PageId, id: u32, cx: &App) -> bool {
    if !cx.try_global::<crate::ui::page_shortcuts::PageShortcuts>().is_some_and(|keys| keys.is_plain_escape(id)) {
        return false;
    }
    for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<ExtensionPopup>()) {
        if let Ok(popup) = handle.read(cx)
            && popup.page == Some(page)
        {
            popup.dismiss.try_send(PopupDismissal::Escape).ok();
            return true;
        }
    }
    false
}

impl ExtensionPopup {
    fn new(
        engine: std::rc::Rc<dyn crate::engine::PageEngine>,
        profile: Option<&str>,
        url: String,
        active: Option<(String, String)>,
        dismiss: impl Fn(PopupDismissal, &mut App) + 'static,
        owner: gpui::WindowId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = crate::platform::PageSurface::new(window, cx, |_| {}).expect("a surface for the popup page");
        // SAFETY: the surface's handle is live while the surface is, which this panel keeps.
        let page = unsafe {
            engine.create_page_in_profile(
                surface.parent(),
                (POPUP_WIDTH as i32, POPUP_HEIGHT as i32),
                &url,
                false,
                profile,
            )
        };
        if let Some(page) = page {
            surface.set_page(page, engine.clone());
        }
        // A window handling its own keystroke cannot be removed through its handle yet.
        // Queue just the first dismissal and ignore it if the owner already replaced the panel.
        let (sender, receiver) = async_channel::bounded(1);
        cx.spawn(async move |popup, cx| {
            if let Ok(reason) = receiver.recv().await {
                cx.update(|cx| {
                    if popup.upgrade().is_some() {
                        dismiss(reason, cx);
                    }
                });
            }
        })
        .detach();
        // When the native page has the keys, Escape never reaches GPUI.
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            let sender = sender.clone();
            // SAFETY: this is the popup's own view on the main thread.
            unsafe {
                openarc_native::watch_page_escape(view, openarc_native::EscapeScope::ExtensionPopup, move |_| {
                    sender.try_send(PopupDismissal::Escape).is_ok()
                })
            };
        }
        let popup_id = window.window_handle().window_id();
        let escape = cx.intercept_keystrokes({
            let sender = sender.clone();
            move |event, target, cx| {
                if super::popup_escape(&event.keystroke, target.window_handle().window_id(), owner, popup_id) {
                    cx.stop_propagation();
                    sender.try_send(PopupDismissal::Escape).ok();
                }
            }
        });
        let dismiss = sender.clone();
        cx.observe_window_activation(window, move |_, popup, _| {
            if !popup.is_window_active() {
                sender.try_send(PopupDismissal::LostFocus).ok();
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
                        POPUP_SIZE,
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
        Self {
            surface,
            page,
            engine,
            #[cfg(target_os = "linux")]
            clipped_size: None,
            _poll: poll,
            _escape: escape,
            dismiss,
        }
    }
}

impl ExtensionPopup {
    fn close_page(&mut self) {
        if let Some(page) = self.page.take() {
            self.surface.release();
            self.engine.close(page);
        }
    }
}

impl Drop for ExtensionPopup {
    fn drop(&mut self) {
        self.close_page();
    }
}

impl gpui::Render for ExtensionPopup {
    fn render(&mut self, _window: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        #[cfg(target_os = "linux")]
        {
            // Bare X11 shows the parent in black behind the rounded native page, including after auto-sizing.
            let size = (_window.viewport_size(), _window.scale_factor());
            if self.clipped_size != Some(size) {
                crate::platform::x11_shape::clip_popup(
                    _window,
                    gpui::Bounds::new(gpui::Point::default(), size.0),
                    [crate::ui::theme::CONTENT_RADIUS; 4],
                );
                self.clipped_size = Some(size);
            }
        }
        // The system's title bar sits above the content: the page fills the rest.
        gpui::div()
            .size_full()
            .child(gpui::div().id("browser.extensions.action-popup").size_full().child(self.surface.element()))
    }
}

fn pressed_popup_button(
    bounds: Option<gpui::Bounds<gpui::Pixels>>,
    button: gpui::MouseButton,
    position: gpui::Point<gpui::Pixels>,
) -> bool {
    button == gpui::MouseButton::Left && bounds.is_some_and(|rect| rect.contains(&position))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::MouseButton::{Left, Right};

    #[test]
    fn only_the_pressed_popup_button_should_ignore_the_click_after_dismissal() {
        let button = Some(gpui::Bounds::new(point(px(100.), px(8.)), size(px(24.), px(24.))));
        let inside = point(px(111.), px(20.));
        assert!(pressed_popup_button(button, Left, inside));
        assert!(!pressed_popup_button(button, Left, point(px(51.), px(20.))));
        assert!(!pressed_popup_button(button, Right, inside));
        assert!(!pressed_popup_button(None, Left, inside));
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn programmatic_popup_requires_the_same_visible_page_and_an_unoccupied_window() {
    let id = "abcdefghijklmnopabcdefghijklmnop";
    let url = format!("chrome-extension://{id}/popup.html");
    assert_eq!(popup_owner(&url, 4, Some(4), true, false), Some(id));
    assert_eq!(popup_owner(&url, 4, Some(9), true, false), None);
    assert_eq!(popup_owner(&url, 4, None, true, false), None);
    assert_eq!(popup_owner(&url, 4, Some(4), false, false), None);
    assert_eq!(popup_owner(&url, 4, Some(4), true, true), None);
    for bad in ["https://example.test/", "chrome-extension:///x", "chrome-extension://malformed/x"] {
        assert_eq!(popup_owner(bad, 4, Some(4), true, false), None);
    }
}

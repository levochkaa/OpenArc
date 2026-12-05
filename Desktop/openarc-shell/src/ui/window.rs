//! A browser window: the sidebar with the Space's tabs, the shown page, and the command bar over it.

use std::{collections::HashMap, rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, Entity, FocusHandle, Focusable, InteractiveElement as _,
    KeyBinding, MouseButton, MouseMoveEvent, NativeView, Pixels, Role, SharedString, Subscription, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowHandle, WindowKind, WindowOptions, actions,
    anchored, deferred, div, point, prelude::*, px, size, svg,
};

use crate::{
    engine::{PageCommand, PageEngine, PageEvent, PageId},
    platform::PageSurface,
    session::{Session, SessionStorage, SidebarRow, TabId},
    ui::{
        assets::icon,
        command_bar::{CommandBar, CommandBarEvent, CommandBarMode, Suggestion},
        theme::{self, Theme},
    },
};

actions!(
    openarc,
    [NewTab, OpenLocation, CloseTab, Reload, GoBack, GoForward, NextSpace, PreviousSpace, ToggleSidebar, Quit,]
);

const SAVE_DELAY: Duration = Duration::from_millis(800);
const MAX_TAB_SUGGESTIONS: usize = 6;
/// The command bar's top edge in the window.
const COMMAND_BAR_TOP: Pixels = px(72.);

/// The window's shortcuts; `primary` is "cmd" on macOS and "ctrl" elsewhere.
pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    let alt = "alt";
    vec![
        KeyBinding::new(crate::ui::keys(format!("{primary}-t")), NewTab, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-l")), OpenLocation, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-w")), CloseTab, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-r")), Reload, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-[")), GoBack, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-]")), GoForward, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-{alt}-right")), NextSpace, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-{alt}-left")), PreviousSpace, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-s")), ToggleSidebar, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-q")), Quit, None),
    ]
}

/// Keeps the window's shortcuts from the page: a page can't swallow them.
fn reserve_shortcuts(view: &NativeView) {
    view.reserve_action::<NewTab>();
    view.reserve_action::<OpenLocation>();
    view.reserve_action::<CloseTab>();
    view.reserve_action::<Reload>();
    view.reserve_action::<GoBack>();
    view.reserve_action::<GoForward>();
    view.reserve_action::<NextSpace>();
    view.reserve_action::<PreviousSpace>();
    view.reserve_action::<ToggleSidebar>();
    view.reserve_action::<Quit>();
}

/// Keeps the window's shortcuts from pages through the engine, where the page's own window takes the keyboard
/// and no native view of GPUI's sees the keys first (Linux). Returns each kept shortcut's action, by id.
fn reserve_engine_shortcuts(engine: &dyn PageEngine) -> Vec<Box<dyn gpui::Action>> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    static RESERVED: std::sync::Once = std::sync::Once::new();
    let bindings = key_bindings(crate::ui::primary_modifier());
    RESERVED.call_once(|| {
        for (id, binding) in bindings.iter().enumerate() {
            if let [keystroke] = binding.keystrokes()
                && !engine.reserve_key(keystroke.inner(), id as u32)
            {
                log::warn!("{} cannot keep {:?} from pages", engine.name(), keystroke.inner().key);
            }
        }
    });
    bindings.iter().map(|binding| binding.action().boxed_clone()).collect()
}

struct LivePage {
    page: PageId,
    surface: PageSurface,
    /// Linux: gives the page the keyboard when the window focuses its slot. A native view does that itself
    /// on macOS and Windows.
    _focus: Option<Subscription>,
}

impl LivePage {
    fn new(page: PageId, surface: PageSurface, window: &mut Window, cx: &mut Context<BrowserWindow>) -> Self {
        let focus = cfg!(target_os = "linux").then(|| {
            cx.on_focus(&surface.focus_handle(cx), window, move |this, window, _| {
                // After the frame that shows the page's window, which takes no focus before; and only while the
                // window is active, since a page taking focus can activate its window.
                let engine = this.engine.clone();
                window.on_next_frame(move |window, _| {
                    if window.is_window_active() {
                        engine.set_focus(page, true);
                    }
                });
            })
        });
        Self { page, surface, _focus: focus }
    }
}

/// The command bar while it is open, and where it shows.
struct OpenCommandBar {
    bar: Entity<CommandBar>,
    focus_before: Option<FocusHandle>,
    /// The pop-up window that holds it where pages cover the browser window's own drawing.
    popup: Option<WindowHandle<CommandBar>>,
    _subscriptions: Vec<Subscription>,
}

/// The tab being dragged in the sidebar.
#[derive(Clone)]
struct DraggedTab {
    tab: TabId,
    title: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        div()
            .px(theme::ROW_PADDING)
            .h(theme::ROW_HEIGHT)
            .w(px(200.))
            .flex()
            .items_center()
            .rounded(theme::ROW_RADIUS)
            .bg(theme.command_bar_background)
            .shadow_lg()
            .text_size(theme::ROW_FONT_SIZE)
            .text_color(theme.row_text)
            .child(self.title.clone())
    }
}

pub struct BrowserWindow {
    session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    engine: Rc<dyn PageEngine>,
    pages: HashMap<TabId, LivePage>,
    tabs_by_page: HashMap<PageId, TabId>,
    /// Surfaces of closed tabs, kept until their pages finish closing.
    closing: HashMap<PageId, PageSurface>,
    shown_page: Option<PageId>,
    command_bar: Option<OpenCommandBar>,
    sidebar_visible: bool,
    sidebar_width: Pixels,
    resizing_sidebar: bool,
    focus_handle: FocusHandle,
    save_task: Option<Task<()>>,
    renders: u64,
    /// The actions of the shortcuts the engine keeps from pages, by the id it reports them with.
    reserved_actions: Vec<Box<dyn gpui::Action>>,
    _events: Task<()>,
}

impl BrowserWindow {
    pub fn new(
        session: Session,
        storage: Option<Rc<dyn SessionStorage>>,
        engine: Rc<dyn PageEngine>,
        events: async_channel::Receiver<PageEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update_in(cx, |this, window, cx| this.handle_page_event(event, window, cx)).is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            session,
            storage,
            engine,
            pages: HashMap::new(),
            tabs_by_page: HashMap::new(),
            closing: HashMap::new(),
            shown_page: None,
            command_bar: None,
            sidebar_visible: true,
            sidebar_width: theme::SIDEBAR_WIDTH,
            resizing_sidebar: false,
            focus_handle: cx.focus_handle(),
            save_task: None,
            renders: 0,
            reserved_actions: Vec::new(),
            _events: events,
        };
        this.reserved_actions = reserve_engine_shortcuts(this.engine.as_ref());
        this.show_current_tab(window, cx);
        if this.session.shown_tab().is_none() {
            this.open_command_bar(CommandBarMode::NewTab, window, cx);
        }
        this
    }

    /// Keeps the pages' own windows alive past this window's, for their engine to close (quit, window closed).
    pub fn release_pages(&self) {
        log::debug!("releasing {} pages from the window", self.pages.len());
        for live in self.pages.values() {
            live.surface.release();
        }
    }

    /// The session as it stands, for a save at quit.
    pub fn save_now(&mut self) {
        self.save_task = None;
        if let Some(storage) = &self.storage
            && let Err(error) = storage.save(self.session.snapshot())
        {
            log::error!("saving the session failed: {error:#}");
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.storage.is_none() {
            return;
        }
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, _| this.save_now()).ok();
        }));
    }

    // MARK: Pages

    /// Shows the selected tab's page, creating it the first time, and hides the one shown before.
    fn show_current_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().cloned() else {
            if let Some(previous) = self.shown_page.take() {
                self.engine.set_hidden(previous, true);
            }
            cx.notify();
            return;
        };
        let tab_id = tab.id().to_owned();
        if !self.pages.contains_key(&tab_id) {
            match PageSurface::new(window, cx, reserve_shortcuts) {
                Ok(surface) => {
                    surface.set_background(Theme::for_window(window).content_background_hsla(), cx);
                    let size = window.viewport_size();
                    let url = if tab.url().is_empty() { "about:blank" } else { tab.url() };
                    // SAFETY: the surface's handle is live while the surface is.
                    let page = unsafe {
                        self.engine.create_page(
                            surface.parent(),
                            (f32::from(size.width) as i32, f32::from(size.height) as i32),
                            url,
                            false,
                        )
                    };
                    if let Some(page) = page {
                        surface.set_page(page, self.engine.clone());
                        self.tabs_by_page.insert(page, tab_id.clone());
                        self.pages.insert(tab_id.clone(), LivePage::new(page, surface, window, cx));
                    }
                }
                Err(error) => log::error!("no page surface: {error:#}"),
            }
        }
        let page = self.pages.get(&tab_id).map(|live| live.page);
        if self.shown_page != page {
            if let Some(previous) = self.shown_page {
                self.engine.set_hidden(previous, true);
                if let Some(live) = self.pages.values().find(|live| live.page == previous) {
                    live.surface.hide();
                }
            }
            if let Some(page) = page {
                self.engine.set_hidden(page, false);
            }
            self.shown_page = page;
        }
        if self.command_bar.is_none() {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self
            .session
            .shown_tab()
            .and_then(|tab| self.pages.get(tab.id()))
            .map(|live| live.surface.focus_handle(cx))
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&focus, cx);
    }

    fn shown_page(&self) -> Option<PageId> {
        self.session.shown_tab().and_then(|tab| self.pages.get(tab.id())).map(|live| live.page)
    }

    fn handle_page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("page event {event:?}");
        let tab_of = |page: &PageId| self.tabs_by_page.get(page).cloned();
        match event {
            PageEvent::AddressChanged(page, url) => {
                if let Some(tab) = tab_of(&page) {
                    self.session.set_url(&tab, &url);
                    self.schedule_save(cx);
                }
            }
            PageEvent::TitleChanged(page, title) => {
                if let Some(tab) = tab_of(&page) {
                    self.session.set_title(&tab, &title);
                    self.schedule_save(cx);
                }
            }
            PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                if let Some(tab) = tab_of(&page) {
                    self.session.set_loading(&tab, loading, can_go_back, can_go_forward);
                }
            }
            PageEvent::OpenRequested { url, foreground, .. } => {
                if foreground {
                    self.session.open_tab(&url);
                } else {
                    self.session.open_background_tab(&url);
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            PageEvent::Opened { page, url, foreground, .. } => {
                let tab = if foreground { self.session.open_tab(&url) } else { self.session.open_background_tab(&url) };
                match PageSurface::new(window, cx, reserve_shortcuts) {
                    // SAFETY: the surface's handle is live while the surface is.
                    Ok(surface) if unsafe { self.engine.attach_page(page, surface.parent()) } => {
                        surface.set_page(page, self.engine.clone());
                        surface.set_background(Theme::for_window(window).content_background_hsla(), cx);
                        self.engine.set_hidden(page, !foreground);
                        self.tabs_by_page.insert(page, tab.clone());
                        self.pages.insert(tab, LivePage::new(page, surface, window, cx));
                    }
                    _ => self.engine.close(page),
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            PageEvent::Closed(page) => {
                self.closing.remove(&page);
                if let Some(tab) = self.tabs_by_page.remove(&page) {
                    self.pages.remove(&tab);
                }
            }
            PageEvent::Created(page) => {
                if let Some(live) = self.pages.values().find(|live| live.page == page) {
                    live.surface.page_created();
                }
            }
            PageEvent::ReservedKey(_, id) => {
                if let Some(action) = self.reserved_actions.get(id as usize) {
                    window.dispatch_action(action.boxed_clone(), cx);
                }
            }
            PageEvent::FaviconChanged(..) | PageEvent::Focused(_) | PageEvent::AllClosed => {}
        }
        cx.notify();
    }

    // MARK: Actions

    fn select_tab(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.session.select_tab(tab);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    fn close_tab_id(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(live) = self.pages.remove(tab) {
            live.surface.yield_focus();
            self.engine.close(live.page);
            if self.shown_page == Some(live.page) {
                self.shown_page = None;
            }
            self.closing.insert(live.page, live.surface);
        }
        if self.session.close_tab(tab) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_command_bar(CommandBarMode::NewTab, window, cx);
    }

    fn open_location(&mut self, _: &OpenLocation, window: &mut Window, cx: &mut Context<Self>) {
        match self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            Some(tab) => self.open_command_bar(CommandBarMode::Location(tab), window, cx),
            None => self.open_command_bar(CommandBarMode::NewTab, window, cx),
        }
    }

    fn close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_bar.is_some() {
            self.dismiss_command_bar(window, cx);
            return;
        }
        if let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            self.close_tab_id(&tab, window, cx);
        }
    }

    fn page_command(&mut self, command: PageCommand) {
        if let Some(page) = self.shown_page() {
            self.engine.command(page, command);
        }
    }

    fn reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        let loading = self.session.shown_tab().is_some_and(|tab| tab.loading);
        self.page_command(if loading { PageCommand::Stop } else { PageCommand::Reload });
    }

    fn go_back(&mut self, _: &GoBack, _: &mut Window, _: &mut Context<Self>) {
        self.page_command(PageCommand::Back);
    }

    fn go_forward(&mut self, _: &GoForward, _: &mut Window, _: &mut Context<Self>) {
        self.page_command(PageCommand::Forward);
    }

    fn next_space(&mut self, _: &NextSpace, window: &mut Window, cx: &mut Context<Self>) {
        self.session.select_space_offset(1);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    fn previous_space(&mut self, _: &PreviousSpace, window: &mut Window, cx: &mut Context<Self>) {
        self.session.select_space_offset(-1);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        cx.notify();
    }

    fn quit(&mut self, _: &Quit, _: &mut Window, cx: &mut Context<Self>) {
        self.save_now();
        cx.quit();
    }

    // MARK: Command bar

    fn open_command_bar(&mut self, mode: CommandBarMode, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("opening the command bar for {mode:?}");
        if let Some(open) = &self.command_bar {
            let focus = open.bar.focus_handle(cx);
            match open.popup {
                Some(popup) => {
                    popup.update(cx, |_, popup, cx| popup.focus(&focus, cx)).ok();
                }
                None => window.focus(&focus, cx),
            }
            return;
        }
        let theme = Theme::for_window(window);
        let text = match &mode {
            CommandBarMode::Location(tab) => self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default(),
            CommandBarMode::NewTab => String::new(),
        };
        let bar = cx.new(|cx| CommandBar::new(mode, text, theme, cx));
        let (_, width) = self.command_bar_frame(window);
        bar.update(cx, |bar, _| bar.width = width);
        let events = cx.subscribe_in(&bar, window, |this, bar, event: &CommandBarEvent, window, cx| match event {
            CommandBarEvent::QueryChanged(query) => {
                let mode = bar.read(cx).mode.clone();
                let suggestions = this.suggestions(&mode, query);
                bar.update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
                this.fit_command_bar_popup(cx);
            }
            CommandBarEvent::Confirmed(suggestion) => this.confirm_suggestion(suggestion.clone(), window, cx),
            CommandBarEvent::Dismissed => this.dismiss_command_bar(window, cx),
        });
        let focus_before = window.focused(cx);
        let popup = if crate::platform::PAGES_COVER_THE_WINDOW {
            self.open_command_bar_popup(&bar, window, cx)
        } else {
            window.focus(&bar.focus_handle(cx), cx);
            None
        };
        let query = bar.read(cx).query(cx);
        let mode = bar.read(cx).mode.clone();
        let suggestions = self.suggestions(&mode, &query);
        bar.update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
        self.command_bar = Some(OpenCommandBar { bar, focus_before, popup, _subscriptions: vec![events] });
        self.fit_command_bar_popup(cx);
        cx.notify();
    }

    /// Where the command bar goes in the window: its left edge and width over the page area.
    fn command_bar_frame(&self, window: &Window) -> (Pixels, Pixels) {
        let left_edge = if self.sidebar_visible { self.sidebar_width } else { px(0.) };
        let content_width = window.viewport_size().width - left_edge;
        let width = theme::COMMAND_BAR_WIDTH.min(content_width - px(24.));
        (left_edge + ((content_width - width) / 2.).max(px(12.)), width)
    }

    /// Opens the command bar in a pop-up window the browser window owns, over the page.
    fn open_command_bar_popup(
        &self,
        bar: &Entity<CommandBar>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<WindowHandle<CommandBar>> {
        let (x, width) = self.command_bar_frame(window);
        bar.update(cx, |bar, _| bar.in_popup = true);
        let height = bar.read(cx).height();
        let bounds = Bounds::new(window.bounds().origin + point(x, COMMAND_BAR_TOP), size(width, height));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Opaque,
            ..WindowOptions::default()
        };
        let owner = crate::platform::native_window(window);
        let root = bar.clone();
        let popup = cx
            .open_window(options, move |popup, cx| {
                crate::platform::own_popup(popup, owner, x, COMMAND_BAR_TOP);
                popup.focus(&root.focus_handle(cx), cx);
                // Leaving the pop-up, as by clicking elsewhere, dismisses it. A pop-up that never became active
                // (an app in the background cannot take the front) stays until it is used or dismissed.
                root.update(cx, |_, cx| {
                    let was_active = std::cell::Cell::new(false);
                    cx.observe_window_activation(popup, move |_, popup, cx| {
                        if popup.is_window_active() {
                            was_active.set(true);
                        } else if was_active.get() {
                            cx.emit(CommandBarEvent::Dismissed);
                        }
                    })
                    .detach();
                });
                root
            })
            .map_err(|error| log::error!("cannot open the command bar: {error:#}"))
            .ok()?;
        Some(popup)
    }

    /// Fits the pop-up window to the command bar's suggestions.
    fn fit_command_bar_popup(&self, cx: &mut Context<Self>) {
        let Some(open) = &self.command_bar else {
            return;
        };
        let Some(popup) = open.popup else {
            return;
        };
        let bar = open.bar.read(cx);
        let size = size(bar.width, bar.height());
        popup.update(cx, |_, popup, _| popup.resize(size)).ok();
    }

    /// What typed text would open: its address or a search, then open tabs that match it.
    fn suggestions(&self, mode: &CommandBarMode, query: &str) -> Vec<Suggestion> {
        let mut suggestions = Vec::new();
        if let Some(resolution) = self.session.resolve(query) {
            let search = resolution.kind == openarc_core::web::navigation::CoreNavigationKind::Search;
            suggestions.push(Suggestion::Open {
                title: if search {
                    format!("Search for “{}”", resolution.display_text)
                } else {
                    resolution.display_text.clone()
                },
                url: resolution.resolved_url,
                search,
            });
        }
        let needle = query.to_lowercase();
        if !needle.is_empty() {
            let current = match mode {
                CommandBarMode::Location(tab) => Some(tab.as_str()),
                CommandBarMode::NewTab => None,
            };
            suggestions.extend(
                self.session
                    .tabs()
                    .iter()
                    .filter(|tab| current != Some(tab.id()))
                    .filter(|tab| {
                        tab.display_title().to_lowercase().contains(&needle)
                            || tab.url().to_lowercase().contains(&needle)
                    })
                    .take(MAX_TAB_SUGGESTIONS)
                    .map(|tab| Suggestion::SwitchToTab {
                        tab: tab.id().to_owned(),
                        title: tab.display_title(),
                        url: tab.display_url(),
                    }),
            );
        }
        suggestions
    }

    fn close_command_bar(&mut self, cx: &mut Context<Self>) -> Option<OpenCommandBar> {
        let open = self.command_bar.take()?;
        if let Some(popup) = open.popup {
            popup.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
        cx.notify();
        Some(open)
    }

    fn confirm_suggestion(&mut self, suggestion: Suggestion, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("confirming {suggestion:?}");
        let Some(open) = self.close_command_bar(cx) else {
            return;
        };
        let mode = open.bar.read(cx).mode.clone();
        match suggestion {
            Suggestion::Open { url, .. } => match mode {
                CommandBarMode::Location(tab) => {
                    self.session.set_url(&tab, &url);
                    if let Some(live) = self.pages.get(&tab) {
                        self.engine.load(live.page, &url);
                    }
                    self.show_current_tab(window, cx);
                }
                CommandBarMode::NewTab => {
                    self.session.open_tab(&url);
                    self.show_current_tab(window, cx);
                }
            },
            Suggestion::SwitchToTab { tab, .. } => self.select_tab(&tab, window, cx),
        }
        self.focus_page(window, cx);
        self.schedule_save(cx);
    }

    fn dismiss_command_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.close_command_bar(cx) {
            match open.focus_before {
                Some(focus) if open.popup.is_none() => window.focus(&focus, cx),
                _ => self.focus_page(window, cx),
            }
        }
    }

    // MARK: Rendering

    /// `id` is also the button's accessibility id, which matches the AppKit interface's (docs/gpui-parity.md).
    fn render_chrome_button(
        &self,
        id: &'static str,
        name: &str,
        enabled: bool,
        theme: &Theme,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .role(Role::Button)
            .accessibility_id(id)
            .size(theme::CHROME_BUTTON_SIZE)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.))
            .when(enabled, |button| {
                button
                    .hover(|style| style.bg(theme.chrome_hover))
                    .active(|style| style.bg(theme.chrome_pressed))
                    .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
            })
            .child(svg().path(icon(name)).size(px(16.)).text_color(if enabled {
                theme.chrome_foreground
            } else {
                theme.chrome_disabled
            }))
    }

    fn render_toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.session.shown_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let loading = tab.is_some_and(|tab| tab.loading);
        div()
            .h(theme::TOOLBAR_HEIGHT)
            .flex()
            .items_center()
            .justify_end()
            .gap(px(2.))
            // macOS draws the window controls at the left of this strip.
            .when(cfg!(target_os = "macos"), |toolbar| toolbar.pl(px(64.)))
            .window_control_area(WindowControlArea::Drag)
            .child(self.render_chrome_button(
                "browser.sidebar.toggle",
                "sidebar",
                true,
                theme,
                |this, window, cx| this.toggle_sidebar(&ToggleSidebar, window, cx),
                cx,
            ))
            .child(div().flex_1())
            .child(self.render_chrome_button(
                "browser.site.back",
                "back",
                can_go_back,
                theme,
                |this, window, cx| this.go_back(&GoBack, window, cx),
                cx,
            ))
            .child(self.render_chrome_button(
                "browser.site.forward",
                "forward",
                can_go_forward,
                theme,
                |this, window, cx| this.go_forward(&GoForward, window, cx),
                cx,
            ))
            .child(self.render_chrome_button(
                "browser.site.reload",
                if loading { "stop" } else { "reload" },
                tab.is_some(),
                theme,
                |this, window, cx| this.reload(&Reload, window, cx),
                cx,
            ))
    }

    fn render_address_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let url = self.session.shown_tab().map(|tab| tab.display_url()).unwrap_or_default();
        let empty = url.is_empty();
        div()
            .id("address")
            .role(Role::Button)
            .accessibility_id("browser.sidebar.url")
            .h(theme::ROW_HEIGHT)
            .px(px(11.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(theme::ROW_RADIUS)
            .bg(theme.current_url_row)
            .hover(|style| style.bg(theme.current_url_row_hover))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.open_location(&OpenLocation, window, cx)))
            .child(svg().path(icon("search")).size(px(13.)).flex_none().text_color(theme.current_url_text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(theme::ROW_FONT_SIZE)
                    .text_color(if empty { theme.dim_text } else { theme.current_url_text })
                    .child(if empty { "Search or Enter URL…".to_owned() } else { url }),
            )
    }

    fn render_tab_row(&self, tab_id: &str, depth: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(tab) = self.session.tab(tab_id) else {
            return div().into_any_element();
        };
        let selected = self.session.shown_tab().is_some_and(|shown| shown.id() == tab_id);
        let title: SharedString = tab.display_title().into();
        let select_id = tab_id.to_owned();
        let close_id = tab_id.to_owned();
        let drop_id = tab_id.to_owned();
        let group = SharedString::from(format!("tab-{tab_id}"));
        let dragged = DraggedTab { tab: tab_id.to_owned(), title: title.clone() };
        div()
            .id(SharedString::from(format!("tab-row-{tab_id}")))
            .role(Role::Button)
            .accessibility_id(format!("browser.sidebar.tab.{tab_id}"))
            .aria_label(title.clone())
            .group(group.clone())
            .h(theme::ROW_HEIGHT)
            .pl(theme::ROW_PADDING + theme::FOLDER_INDENT * depth as f32)
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(theme::ROW_RADIUS)
            .when(selected, |row| row.bg(theme.row_selected))
            .when(!selected, |row| row.hover(|style| style.bg(theme.row_hover)))
            .on_click(cx.listener(move |this, _, window, cx| this.select_tab(&select_id, window, cx)))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<DraggedTab>({
                let accent = theme.accent;
                move |style, _, _, _| style.border_t_2().border_color(accent)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                this.move_tab_before(&dragged.tab, &drop_id, window, cx);
            }))
            .child(favicon(tab.url(), theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(theme::ROW_FONT_SIZE)
                    .text_color(theme.row_text)
                    .child(title),
            )
            .child(
                div()
                    .id(SharedString::from(format!("close-{tab_id}")))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.sidebar.close-tab.{tab_id}"))
                    .size(theme::CLOSE_BUTTON_SIZE)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .invisible()
                    .group_hover(group, |style| style.visible())
                    .hover(|style| style.bg(theme.chrome_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab_id(&close_id, window, cx);
                    }))
                    .child(svg().path(icon("close")).size(px(11.)).text_color(theme.chrome_foreground)),
            )
            .into_any_element()
    }

    fn move_tab_before(&mut self, dragged: &str, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.move_tab_before(dragged, target) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    fn render_folder_row(
        &self,
        id: &str,
        title: &str,
        depth: usize,
        expanded: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = id.to_owned();
        div()
            .id(SharedString::from(format!("folder-{id}")))
            .role(Role::Button)
            .accessibility_id(format!("browser.sidebar.folder.{id}"))
            .aria_label(title.to_owned())
            .h(theme::ROW_HEIGHT)
            .pl(theme::ROW_PADDING + theme::FOLDER_INDENT * depth as f32)
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(theme::ROW_RADIUS)
            .hover(|style| style.bg(theme.row_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.session.toggle_folder(&folder);
                this.schedule_save(cx);
                cx.notify();
            }))
            .child(svg().path(icon("folder")).size(theme::FAVICON_SIZE).text_color(theme.chrome_foreground))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(theme::ROW_FONT_SIZE)
                    .text_color(theme.row_text)
                    .child(title.to_owned()),
            )
            .child(svg().path(icon("chevron")).size(px(10.)).mr(px(10.)).text_color(theme.dim_text).when(
                expanded,
                |chevron| {
                    chevron
                        .with_transformation(gpui::Transformation::rotate(gpui::radians(std::f32::consts::FRAC_PI_2)))
                },
            ))
            .into_any_element()
    }

    fn render_sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.session.selected_rows();
        let space = self.session.selected_space().clone();
        let favorites = self.session.favorites();
        let mut list = div().id("sidebar-list").flex().flex_col().gap(px(2.)).flex_1().min_h_0().overflow_y_scroll();
        if !favorites.is_empty() {
            list = list.child(div().flex().flex_wrap().gap(px(8.)).pb(px(8.)).children(favorites.iter().map(|tab| {
                let select = tab.clone();
                let selected = self.session.shown_tab().is_some_and(|shown| shown.id() == tab);
                let url = self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default();
                div()
                    .id(SharedString::from(format!("favorite-{tab}")))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.sidebar.tab.{tab}"))
                    .h(px(44.))
                    .w(px(66.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .bg(if selected { theme.row_selected } else { theme.current_url_row })
                    .hover(|style| style.bg(theme.row_hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.select_tab(&select, window, cx)))
                    .child(favicon(&url, theme))
            })));
        }
        list = list.child(
            div()
                .h(px(30.))
                .px(px(5.))
                .flex()
                .items_center()
                .text_size(theme::SPACE_FONT_SIZE)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.dim_text)
                .child(space.title.clone()),
        );
        for row in &rows.pinned {
            list = list.child(match row {
                SidebarRow::Tab { id, depth } => self.render_tab_row(id, *depth, theme, cx),
                SidebarRow::Folder { id, title, depth, expanded } => {
                    self.render_folder_row(id, title, *depth, *expanded, theme, cx)
                }
            });
        }
        if !rows.pinned.is_empty() {
            list = list.child(div().mx(px(10.)).my(px(6.)).h(px(0.5)).bg(theme.divider));
        }
        list = list.child(
            div()
                .id("new-tab")
                .role(Role::Button)
                .accessibility_id("browser.sidebar.new-tab")
                .h(theme::ROW_HEIGHT)
                .px(theme::ROW_PADDING)
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(theme::ROW_RADIUS)
                .hover(|style| style.bg(theme.row_hover))
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx)))
                .child(svg().path(icon("plus")).size(px(15.)).text_color(theme.chrome_foreground))
                .child(div().text_size(theme::ROW_FONT_SIZE).text_color(theme.chrome_foreground).child("New Tab")),
        );
        for tab in &rows.temporary {
            list = list.child(self.render_tab_row(tab, 0, theme, cx));
        }

        div()
            .w(self.sidebar_width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .px(theme::OUTER_PADDING)
            .pb(theme::OUTER_PADDING)
            .gap(px(8.))
            .child(self.render_toolbar(theme, cx))
            .child(self.render_address_row(theme, cx))
            .child(list)
            .child(self.render_space_switcher(theme, cx))
    }

    fn render_space_switcher(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.session.selected_space().id.clone();
        div().h(px(32.)).flex().items_center().justify_center().gap(px(4.)).children(self.session.spaces.iter().map(
            |space| {
                let id = space.id.clone();
                let is_selected = id == selected;
                div()
                    .id(SharedString::from(format!("space-{id}")))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.sidebar.select-space.{id}"))
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .hover(|style| style.bg(theme.chrome_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.session.select_space(&id);
                        this.show_current_tab(window, cx);
                        this.schedule_save(cx);
                    }))
                    .child(
                        svg()
                            .path(icon("space"))
                            .size(if is_selected { px(12.) } else { px(8.) })
                            .text_color(if is_selected { theme.row_text } else { theme.dim_text }),
                    )
            },
        ))
    }

    fn render_content(&self, theme: &Theme) -> impl IntoElement {
        let page = self.session.shown_tab().and_then(|tab| self.pages.get(tab.id())).map(|live| live.surface.element());
        div()
            .id("content")
            .flex_1()
            .min_w_0()
            .h_full()
            .py(theme::OUTER_PADDING)
            .pr(theme::OUTER_PADDING)
            .when(!self.sidebar_visible, |content| content.pl(theme::OUTER_PADDING))
            .child(
                div()
                    .size_full()
                    .rounded(theme::CONTENT_RADIUS)
                    .overflow_hidden()
                    .bg(theme.content_background)
                    .shadow_sm()
                    .map(|frame| match page {
                        Some(page) => frame.relative().child(page).child(rounded_corners(theme.window_background)),
                        None => frame.child(
                            div().size_full().flex().items_center().justify_center().text_color(theme.dim_text).child(
                                if cfg!(target_os = "macos") {
                                    "Press ⌘T to open a page"
                                } else {
                                    "Press Ctrl+T to open a page"
                                },
                            ),
                        ),
                    }),
            )
    }

    /// The command bar over the page, where the window draws it itself (macOS).
    fn render_command_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.command_bar.as_ref().filter(|open| open.popup.is_none())?;
        let (x, width) = self.command_bar_frame(window);
        open.bar.update(cx, |bar, _| bar.width = width);
        Some(
            deferred(anchored().position(point(x, COMMAND_BAR_TOP)).child(open.bar.clone()))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

impl Focusable for BrowserWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BrowserWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        if self.renders % 100 == 1 {
            log::debug!("rendering the window ({} times)", self.renders);
        }
        let theme = Theme::for_window(window);
        let command_bar = self.render_command_bar(window, cx);
        div()
            .id("browser-window")
            .key_context("BrowserWindow")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .bg(theme.window_background)
            .font_family(theme::ui_font_family())
            .text_color(theme.primary_text)
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::open_location))
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::next_space))
            .on_action(cx.listener(Self::previous_space))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::quit))
            .on_drag_move(cx.listener(|_, _: &DragMoveEvent<DraggedTab>, _, cx| cx.notify()))
            .capture_any_mouse_down(|event, _, _| log::debug!("mouse down at {:?}", event.position))
            .capture_any_mouse_up(|event, _, _| log::debug!("mouse up at {:?}", event.position))
            .capture_key_down(|event, _, _| log::debug!("key down {:?}", event.keystroke))
            .when(self.sidebar_visible, |root| {
                root.child(self.render_sidebar(&theme, cx)).child(
                    // The edge that resizes the sidebar.
                    div()
                        .id("sidebar-edge")
                        .role(Role::Splitter)
                        .accessibility_id("browser.sidebar.resize")
                        .w(px(4.))
                        .ml(px(-4.))
                        .h_full()
                        .flex_none()
                        .cursor_col_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resizing_sidebar = true;
                                cx.notify();
                            }),
                        ),
                )
            })
            .child(self.render_content(&theme))
            .children(command_bar)
            // The page takes the mouse wherever it shows, so a resize follows the pointer with an
            // element in front of it.
            .when(self.resizing_sidebar, |root| {
                root.child(
                    div()
                        .id("sidebar-resize")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_col_resize()
                        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                            this.sidebar_width = event.position.x.clamp(px(180.), px(480.));
                            cx.notify();
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resizing_sidebar = false;
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}

/// A page's icon: the first letter of its site on a tinted square, until the shell loads site icons.
fn favicon(url: &str, theme: &Theme) -> impl IntoElement {
    let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let letter =
        host.chars().find(|character| character.is_alphanumeric()).map(|character| character.to_ascii_uppercase());
    match letter {
        Some(letter) => div()
            .size(theme::FAVICON_SIZE)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .bg(theme.accent)
            .text_size(px(10.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::white())
            .child(letter.to_string())
            .into_any_element(),
        None => svg()
            .path(icon("globe"))
            .size(theme::FAVICON_SIZE)
            .flex_none()
            .text_color(theme.chrome_foreground)
            .into_any_element(),
    }
}

/// Covers the corners of the page area with the window's background, so the page, which the platform
/// composites as a plain rectangle, shows with rounded corners. GPUI paints it after the page, over it.
fn rounded_corners(background: gpui::Rgba) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let radius = theme::CONTENT_RADIUS;
            // A cubic curve this far along the tangents draws a quarter circle closely.
            let handle = radius * 0.4477;
            let corners = [
                (bounds.origin, (1., 1.)),
                (point(bounds.right(), bounds.top()), (-1., 1.)),
                (point(bounds.right(), bounds.bottom()), (-1., -1.)),
                (point(bounds.left(), bounds.bottom()), (1., -1.)),
            ];
            for (corner, direction) in corners {
                let along = |x: Pixels, y: Pixels| point(corner.x + x * direction.0, corner.y + y * direction.1);
                let mut path = gpui::PathBuilder::fill();
                path.move_to(corner);
                path.line_to(along(radius, px(0.)));
                path.cubic_bezier_to(along(px(0.), radius), along(handle, px(0.)), along(px(0.), handle));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, background);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

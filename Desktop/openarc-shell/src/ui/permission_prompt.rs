//! A page's permission request, as the AppKit interface's `BrowserSitePermissionPromptView` shows it over the top of
//! the asking page: "<site> wants to", a row for each thing it asks for, and Block or Allow.

use std::{rc::Rc, time::Duration};

use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FontWeight, Pixels, Point, Role, SharedString, Subscription, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px,
    size, svg,
};

use crate::clock::Instant;
use crate::engine::{PageEngine, PageEvent, PageId};
use crate::ui::settings::{prefs, ts};
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button},
    symbols::{Weight, symbol},
    theme::{self, Theme},
};
use openarc_core::site_permissions::{CoreSitePermissionDecision, MediaRequest};

pub const WIDTH: Pixels = px(320.);
/// From the page's top leading corner.
pub const INSET: Pixels = px(12.);
const PADDING: f32 = 16.;
const CORNER: f32 = 12.;
const BUTTON_HEIGHT: f32 = 30.;
const BUTTON_MIN_WIDTH: f32 = 72.;
/// Chrome ignores input this soon after a prompt appears, so a double click on one prompt's Allow cannot answer the
/// next one.
const INPUT_DELAY: Duration = Duration::from_millis(500);

/// Keep both buttons inside the content area even if the last pane is narrower than the prompt.
pub(super) fn page_origin(page: Point<Pixels>, left: Pixels, width: Pixels) -> Point<Pixels> {
    let last = left + (width - WIDTH - INSET * 2.).max(px(0.));
    point(page.x.min(last), page.y)
}

/// Allow, Block, or closed without an answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PermissionAnswer(pub Option<bool>);

/// The actual engine store and the shell's page owner must agree. No fallback to the window's
/// profile for unknown pages, and no use of the selected tab to answer another split pane.
#[derive(Clone)]
struct Media {
    request: MediaRequest,
    path: String,
}

impl Media {
    fn for_page(
        site: Option<(&str, &str)>,
        origin: &str,
        kinds: &[String],
        matches: impl FnOnce(&str) -> bool,
    ) -> Option<Self> {
        let (profile, url) = site?;
        // WebKitGTK only reports webkit_web_view_get_uri, not the requesting frame.
        let request = MediaRequest::new(profile, url, origin, kinds, !cfg!(target_os = "linux"))?;
        let path = crate::profiles::directory(profile)?;
        if !matches(&path) || (profile != crate::profiles::WINDOW_PROFILE && !crate::profiles::registered(profile)) {
            return None;
        }
        Some(Self { request, path })
    }

    /// A stored answer is never written back. In particular, a grant revoked while the OS
    /// was asking for consent must not be restored or used.
    fn finish(
        &self,
        answer: bool,
        saved: bool,
        decisions: Vec<CoreSitePermissionDecision>,
        write: impl FnOnce(Vec<CoreSitePermissionDecision>),
    ) -> Option<bool> {
        let current = self.request.remembered(decisions.clone());
        if saved {
            return current.filter(|value| *value == answer);
        }
        if answer && current == Some(false) {
            return Some(false);
        }
        if let Some(next) = self.request.recording(Some(answer), decisions) {
            write(next);
        }
        Some(answer)
    }
}

/// The oldest pending request of the page on screen owns the prompt. An engine withdrawal is final;
/// losing the window or failing to show its pop-up dismisses the request without storing a site decision.
struct Request {
    page: PageId,
    prompt: u64,
    origin: String,
    kinds: Vec<String>,
    media: Option<Media>,
    answer: Option<Box<dyn FnOnce(Option<bool>, bool)>>,
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            answer(None, false);
        }
    }
}

#[derive(Default)]
pub(crate) struct Permissions {
    pending: Vec<Request>,
    pub(crate) open: Option<OpenPrompt>,
}

pub(crate) struct OpenPrompt {
    pub(crate) view: Entity<PermissionPrompt>,
    pub(crate) popup: Option<WindowHandle<PermissionPrompt>>,
    page: PageId,
    pub(super) origin: Point<Pixels>,
    _subscription: Subscription,
}

impl Permissions {
    pub(crate) fn new<T: 'static>(cx: &mut Context<T>, get: fn(&mut T) -> &mut Self) -> Self {
        cx.on_release(move |owner, cx| get(owner).clear(cx)).detach();
        Self::default()
    }

    pub(crate) fn clear(&mut self, cx: &mut App) {
        self.hide(cx);
        self.pending.clear();
    }

    fn hide(&mut self, cx: &mut App) {
        if let Some(open) = self.open.take()
            && let Some(popup) = open.popup
        {
            popup.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
    }

    pub(crate) fn event(&mut self, event: &PageEvent, engine: &Rc<dyn PageEngine>, site: Option<(&str, &str)>) {
        match event {
            PageEvent::PermissionRequested { page, prompt, origin, kinds } => {
                if self.pending.iter().any(|request| request.page == *page && request.prompt == *prompt) {
                    return;
                }
                let (engine, page, prompt) = (engine.clone(), *page, *prompt);
                let media = Media::for_page(site, origin, kinds, |path| engine.permission_matches(page, prompt, path));
                #[cfg(target_os = "macos")]
                let system = kinds
                    .iter()
                    .any(|kind| matches!(kind.as_str(), "camera" | "microphone" | "location" | "notifications"))
                    .then(|| (kinds.clone(), display_origin(origin)));
                self.pending.push(Request {
                    page,
                    prompt,
                    media: media.clone(),
                    origin: origin.clone(),
                    kinds: kinds.clone(),
                    answer: Some(Box::new(move |answer, saved| {
                        let finish = move |answer| {
                            let answer = match (&media, answer) {
                                (Some(media), Some(allow)) if engine.permission_matches(page, prompt, &media.path) => {
                                    media.finish(allow, saved, prefs::site_permissions(), prefs::set_site_permissions)
                                }
                                (Some(_), _) => None,
                                (None, answer) => answer,
                            };
                            engine.answer_permission(prompt, answer);
                        };
                        #[cfg(target_os = "macos")]
                        if answer == Some(true)
                            && !crate::WINDOWLESS
                            && let Some((kinds, site)) = system
                        {
                            use crate::ui::settings::{t, tf};
                            let messages = [
                                tf("browser.site_permission.notifications_off.title", &["OpenArc"]),
                                tf("browser.site_permission.notifications_off.message", &[&site, "OpenArc"]),
                                t("browser.site_permission.notifications_off.open_settings"),
                                t("browser.site_permission.notifications_off.not_now"),
                            ];
                            openarc_native::page_tools::authorize_site(&kinds, messages, move |allowed| {
                                finish(allowed.then_some(true))
                            });
                            return;
                        }
                        finish(answer);
                    })),
                });
            }
            PageEvent::PermissionWithdrawn { page, prompt } => self.withdraw(*page, *prompt),
            PageEvent::Closed(page) | PageEvent::RenderProcessGone { page, .. } => {
                self.pending.retain(|request| request.page != *page)
            }
            _ => {}
        }
    }

    fn withdraw(&mut self, page: PageId, prompt: u64) {
        if let Some(index) = self.pending.iter().position(|r| r.page == page && r.prompt == prompt) {
            self.pending.remove(index).answer.take();
        }
    }

    pub(super) fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Keep request order across all visible panes, regardless of which pane has focus.
    pub(super) fn prompt_page(&self, selected: Option<PageId>, panes: &[PageId]) -> Option<PageId> {
        self.pending.iter().map(|request| request.page).find(|page| Some(*page) == selected || panes.contains(page))
    }

    fn wanted(&self, shown: Option<PageId>) -> Option<&Request> {
        self.pending.iter().find(|request| Some(request.page) == shown)
    }

    pub(super) fn showing(&self, cx: &App) -> Option<(PageId, u64)> {
        self.open.as_ref().map(|open| (open.page, open.view.read(cx).prompt))
    }

    /// Escape cancels this one request without recording a site decision.
    pub(super) fn dismiss(&mut self, page: PageId, prompt: u64) {
        self.answer(Some(page), prompt, None);
    }

    fn answer(&mut self, shown: Option<PageId>, prompt: u64, answer: Option<bool>) {
        if let Some(index) = self.pending.iter().position(|request| Some(request.page) == shown)
            && self.pending[index].prompt == prompt
            && let Some(finish) = self.pending.remove(index).answer.take()
        {
            finish(answer, false);
        }
    }

    fn answer_remembered(&mut self, shown: Option<PageId>, read: impl Fn() -> Vec<CoreSitePermissionDecision>) -> bool {
        let Some(index) = self.pending.iter().position(|request| Some(request.page) == shown) else {
            return false;
        };
        let Some(allowed) = self.pending[index].media.as_ref().and_then(|media| media.request.remembered(read()))
        else {
            return false;
        };
        if let Some(finish) = self.pending.remove(index).answer.take() {
            finish(Some(allowed), true);
        }
        true
    }

    /// Only a visible, still-pending prompt can answer. Changing pages hides the old prompt and keeps its
    /// request queued until that page is shown again or the engine withdraws it.
    pub(crate) fn sync<T: 'static>(
        &mut self,
        shown: Option<PageId>,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<T>,
        get: fn(&mut T) -> &mut Self,
    ) {
        self.sync_with(shown, origin, window, cx, get, move |owner, window, cx| {
            get(owner).sync(shown, origin, window, cx, get);
        });
    }

    /// A browser window can have more than one visible page. Resolve its next request and
    /// position again after an answer instead of assuming it belongs to the same pane.
    pub(super) fn sync_with<T: 'static>(
        &mut self,
        shown: Option<PageId>,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<T>,
        get: fn(&mut T) -> &mut Self,
        refresh: impl Fn(&mut T, &mut Window, &mut Context<T>) + Copy + 'static,
    ) {
        while self.answer_remembered(shown, prefs::site_permissions) {
            // A different split pane may now own the next visible prompt.
            cx.notify();
        }
        let showing = self.showing(cx);
        let moved = self.open.as_ref().is_some_and(|open| open.popup.is_some() && open.origin != origin);
        if !moved && showing == self.wanted(shown).map(|request| (request.page, request.prompt)) {
            if let Some(open) = &mut self.open {
                open.origin = origin;
            }
            return;
        }
        self.hide(cx);
        cx.notify();
        while let Some(request) = self.wanted(shown) {
            let page = request.page;
            let prompt = request.prompt;
            let view = cx.new(|_| {
                PermissionPrompt::new(prompt, &request.origin, request.kinds.clone(), Theme::for_window(window))
            });
            let popup = if crate::platform::pages_cover_the_window() {
                let (x, y) = (origin.x + INSET, origin.y + INSET);
                let options = WindowOptions {
                    display_id: window.display(cx).map(|display| display.id()),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        window.bounds().origin + point(x, y),
                        size(WIDTH, view.read(cx).height()),
                    ))),
                    titlebar: None,
                    kind: WindowKind::PopUp,
                    focus: false,
                    show: true,
                    is_movable: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Opaque,
                    ..WindowOptions::default()
                };
                let owner = crate::platform::native_window(window);
                let root = view.clone();
                match cx.open_window_sync(options, move |popup, cx| {
                    crate::platform::own_popup(popup, owner, x, y);
                    let weak = root.downgrade();
                    popup.on_window_should_close(cx, move |_, cx| {
                        weak.update(cx, |_, cx| cx.emit(PermissionAnswer(None))).ok();
                        true
                    });
                    root
                }) {
                    Ok(popup) => Some(popup),
                    Err(error) => {
                        log::error!("cannot open the permission prompt: {error:#}");
                        self.answer(shown, prompt, None);
                        continue;
                    }
                }
            } else {
                None
            };
            let subscription =
                cx.subscribe_in(&view, window, move |owner, view, answer: &PermissionAnswer, window, cx| {
                    // Focus or an overlay may have changed since the previous frame.
                    refresh(owner, window, cx);
                    let state = get(owner);
                    if state.open.as_ref().is_some_and(|open| open.view == *view) {
                        state.answer(shown, prompt, answer.0);
                        refresh(owner, window, cx);
                    }
                });
            self.open = Some(OpenPrompt { page, view, popup, origin, _subscription: subscription });
            break;
        }
    }

    /// Mac pages sit under the window's content. Other platforms already have an owned pop-up above the page.
    pub(crate) fn overlay(&self, left: Pixels, top: Pixels) -> Option<gpui::Div> {
        self.open
            .as_ref()
            .filter(|open| open.popup.is_none())
            .map(|open| div().absolute().left(left + INSET).top(top + INSET).child(open.view.clone()))
    }
}

/// What one kind of request asks, as the AppKit interface's `BrowserSitePermissionKind` says it, and its symbol.
fn kind(name: &str) -> (&'static str, &'static str) {
    // The three that name the Mac have their own words for Windows and Linux (`strings::t`).
    let (symbol, key) = match name {
        "camera" => ("video", "browser.site_permission.camera"),
        "microphone" => ("mic", "browser.site_permission.microphone"),
        "location" => ("location", "browser.site_permission.location"),
        "notifications" => ("bell", "browser.site_permission.notifications"),
        "clipboard" => ("doc.on.clipboard", "browser.site_permission.clipboard"),
        "midi" => ("pianokeys", "browser.site_permission.midi"),
        "windowManagement" => ("macwindow.on.rectangle", "browser.site_permission.window_management"),
        "localFonts" => ("textformat", "browser.site_permission.local_fonts"),
        "idleDetection" => ("moon.zzz", "browser.site_permission.idle_detection"),
        "storageAccess" => ("externaldrive", "browser.site_permission.storage_access"),
        "multipleDownloads" => ("square.and.arrow.down.on.square", "browser.site_permission.multiple_downloads"),
        _ => ("hand.raised", "browser.site_permission.other"),
    };
    (symbol, ts(key))
}

/// The site as the prompt names it: its host, or the whole origin when it has none.
pub fn display_origin(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if host.is_empty() { origin.to_owned() } else { host.to_owned() }
}

pub struct PermissionPrompt {
    pub prompt: u64,
    title: SharedString,
    kinds: Vec<String>,
    theme: Theme,
    shown_at: Instant,
}

impl EventEmitter<PermissionAnswer> for PermissionPrompt {}

impl PermissionPrompt {
    pub fn new(prompt: u64, origin: &str, kinds: Vec<String>, theme: Theme) -> Self {
        Self {
            prompt,
            title: crate::ui::settings::tf("browser.site_permission.title", &[&display_origin(origin)]).into(),
            kinds,
            theme,
            shown_at: Instant::now(),
        }
    }

    /// The prompt's height for its rows.
    pub fn height(&self) -> Pixels {
        px(PADDING * 2. + 20. + 12. + self.kinds.len() as f32 * 24. + 12. + BUTTON_HEIGHT)
    }

    /// "<site> wants to: <kind>, <kind>", for checks.
    pub fn describe(&self) -> String {
        format!("{}: {}", self.title, self.kinds.join(", "))
    }

    /// Whether it has shown long enough to be read before a press answers it.
    pub fn takes_answer(&self) -> bool {
        self.shown_at.elapsed() >= INPUT_DELAY
    }

    fn answer(&mut self, answer: Option<bool>, cx: &mut Context<Self>) {
        if !self.takes_answer() {
            return;
        }
        cx.emit(PermissionAnswer(answer));
    }
}

impl Render for PermissionPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let button = |id: &'static str, label: &'static str, primary: bool, answer: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(label)
                .h(px(BUTTON_HEIGHT))
                .min_w(px(BUTTON_MIN_WIDTH))
                .px(px(12.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .map(|button| {
                    if primary {
                        button.bg(theme::accent_color()).text_color(gpui::white())
                    } else {
                        button
                            .bg(theme.button_background)
                            .hover(|style| style.bg(theme.button_hover_background))
                            .text_color(theme.primary_text)
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| this.answer(Some(answer), cx)))
                .child(label)
        };
        let close_style = ButtonStyle { size: px(16.), symbol_size: 10., ..ButtonStyle::sidebar_close(&theme) };
        let close = chrome_button(
            "browser.site-permission.dismiss",
            "xmark",
            close_style,
            PressEffect::None,
            true,
            &theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.site-permission.dismiss")
        .aria_label(crate::ui::settings::strings::t("browser.reader.close"))
        .absolute()
        .right(px(PADDING))
        .top(px(PADDING + 2.))
        .on_click(cx.listener(|this, _, _, cx| this.answer(None, cx)));
        let rows =
            self.kinds.iter().map(|name| {
                let (symbol_name, title) = kind(name);
                let icon = symbol(symbol_name, 13., Weight::Medium);
                div()
                    .id(SharedString::from(format!("browser.site-permission.kind.{name}")))
                    .accessibility_id(format!("browser.site-permission.kind.{name}"))
                    .h(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(18.)).flex().justify_center().child(
                        svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(theme.primary_text),
                    ))
                    .child(div().text_size(px(13.)).text_color(theme.primary_text).truncate().child(title))
            });
        div()
            .id("browser.site-permission")
            .person_only()
            .role(Role::Group)
            .accessibility_id("browser.site-permission")
            .aria_label(format!(
                "{} {}",
                self.title,
                self.kinds.iter().map(|name| kind(name).1).collect::<Vec<_>>().join(", ")
            ))
            .occlude()
            .relative()
            .w(WIDTH)
            .h(self.height())
            .rounded(crate::platform::popup_card_corner(px(CORNER)))
            .bg(theme.find_bar_fill)
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: gpui::point(px(0.), px(3.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .p(px(PADDING))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("browser.site-permission.title")
                    .accessibility_id("browser.site-permission.title")
                    .h(px(20.))
                    .pr(px(24.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.primary_text)
                    .truncate()
                    .child(self.title.clone()),
            )
            .child(div().mt(px(12.)).flex().flex_col().gap(px(8.)).children(rows))
            .child(
                div()
                    .mt(px(20.))
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(button(
                        "browser.site-permission.block",
                        ts("browser.site_permission.block"),
                        false,
                        false,
                        cx,
                    ))
                    .child(button(
                        "browser.site-permission.allow",
                        ts("browser.site_permission.allow"),
                        true,
                        true,
                        cx,
                    )),
            )
            .child(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture() -> Media {
        let origin = "https://meeting.test";
        Media {
            request: MediaRequest::new("Profile 7", origin, origin, &["camera".into()], true).unwrap(),
            path: "cache/Profile 7".into(),
        }
    }

    #[test]
    fn only_a_matching_visible_request_uses_the_sites_saved_answer() {
        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut state = Permissions::default();
        let media = capture();
        let origin = "https://meeting.test";
        let kinds = vec!["camera".into()];
        // An incognito or unidentified owner must not even consult the engine store.
        assert!(Media::for_page(None, origin, &kinds, |_| unreachable!()).is_none());
        assert!(Media::for_page(Some(("Default", origin)), origin, &kinds, |_| false).is_none());
        for (page, binding) in [(17, None), (19, Some(media.clone()))] {
            let seen = seen.clone();
            state.pending.push(Request {
                page,
                prompt: page,
                origin: origin.into(),
                kinds: kinds.clone(),
                media: binding,
                answer: Some(Box::new(move |choice, saved| seen.borrow_mut().push((page, choice, saved)))),
            });
        }
        assert!(!state.answer_remembered(None, || unreachable!()));
        assert!(!state.answer_remembered(Some(17), || unreachable!()));
        assert!(!state.answer_remembered(Some(19), Vec::new));
        let blocked = media.request.recording(Some(false), Vec::new()).unwrap();
        assert!(state.answer_remembered(Some(19), || blocked.clone()));
        assert_eq!(*seen.borrow(), [(19, Some(false), true)]);
        assert_eq!(state.prompt_page(Some(17), &[19]), Some(17));
    }

    #[test]
    fn a_revoked_or_forgotten_grant_cannot_be_replayed_after_system_consent() {
        let media = capture();
        let mut decisions = Vec::new();
        assert_eq!(media.finish(true, false, vec![], |next| decisions = next), Some(true));
        assert_eq!(media.finish(true, true, decisions.clone(), |_| unreachable!()), Some(true));
        assert_eq!(media.finish(true, true, vec![], |_| unreachable!()), None);
        let blocked = media.request.recording(Some(false), decisions).unwrap();
        assert_eq!(media.finish(true, true, blocked.clone(), |_| unreachable!()), None);
        assert_eq!(media.finish(true, false, blocked, |_| unreachable!()), Some(false));
    }

    #[test]
    fn a_camera_prompt_stays_below_the_asking_panes_bar() {
        let left = px(228.);
        let width = px(448.);
        for top in [10., 270.] {
            for bar in [32., 40.] {
                let page = point(left + px(228.), px(top + bar));
                let origin = page_origin(page, left, width);
                assert_eq!(origin.y + INSET, px(top + bar + 12.));
                assert_eq!(origin.x + INSET + WIDTH, left + width - INSET);
                assert_eq!(page_origin(page, left, px(900.)), page);
            }
        }
    }

    #[test]
    fn a_visible_split_pane_keeps_its_permission_prompt_when_focus_moves() {
        let mut state = Permissions::default();
        for (page, prompt) in [(11, 1), (17, 2), (19, 3)] {
            state.pending.push(Request {
                page,
                prompt,
                origin: "https://example.test".into(),
                kinds: vec!["camera".into()],
                media: None,
                answer: None,
            });
        }
        assert_eq!(state.prompt_page(Some(17), &[19]), Some(17));
        assert_eq!(state.prompt_page(Some(19), &[17]), Some(17));
        assert_eq!(state.prompt_page(Some(19), &[]), Some(19));
        assert_eq!(state.prompt_page(None, &[]), None);
        state.withdraw(17, 2);
        assert_eq!(state.prompt_page(Some(17), &[19]), Some(19));
    }

    #[test]
    fn escape_dismisses_only_the_current_permission_without_blocking_the_site() {
        let answers = Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut state = Permissions::default();
        for (page, prompt) in [(17, 1), (19, 2), (17, 3)] {
            let answers = answers.clone();
            state.pending.push(Request {
                page,
                prompt,
                origin: "https://example.test".into(),
                kinds: vec!["notifications".into()],
                media: None,
                answer: Some(Box::new(move |choice, _| answers.borrow_mut().push((prompt, choice)))),
            });
        }
        state.dismiss(19, 1);
        state.dismiss(17, 1);
        state.dismiss(17, 1);
        assert_eq!(*answers.borrow(), [(1, None)]);
        assert_eq!(state.prompt_page(Some(17), &[19]), Some(19));
        assert_eq!(state.wanted(Some(17)).unwrap().prompt, 3);
    }

    #[test]
    fn only_the_shown_pages_first_permission_can_be_answered() {
        let answers = Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut state = Permissions::default();
        for (page, prompt) in [(17, 1), (19, 2), (17, 3), (17, 4)] {
            let answers = answers.clone();
            state.pending.push(Request {
                page,
                prompt,
                origin: "https://example.test".into(),
                kinds: vec!["camera".into()],
                media: None,
                answer: Some(Box::new(move |choice, _| answers.borrow_mut().push((prompt, choice)))),
            });
        }
        assert!(state.wanted(None).is_none());
        assert_eq!(state.wanted(Some(19)).unwrap().prompt, 2);
        state.answer(Some(17), 2, Some(true));
        state.answer(Some(17), 3, Some(true));
        state.withdraw(19, 1);
        assert_eq!(state.wanted(Some(17)).unwrap().prompt, 1);
        state.withdraw(17, 1);
        state.answer(Some(17), 1, Some(true));
        assert!(answers.borrow().is_empty());
        state.answer(Some(17), 3, Some(false));
        state.answer(Some(17), 3, Some(true));
        assert_eq!(*answers.borrow(), [(3, Some(false))]);
        drop(state);
        assert_eq!(*answers.borrow(), [(3, Some(false)), (2, None), (4, None)]);
    }

    #[test]
    fn names_the_site_by_its_host() {
        assert_eq!(display_origin("https://maps.example.com/"), "maps.example.com");
        assert_eq!(display_origin("http://localhost:47740/"), "localhost:47740");
        assert_eq!(display_origin("file:///"), "file:///");
    }
}

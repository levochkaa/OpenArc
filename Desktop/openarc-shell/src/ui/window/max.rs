//! Max: the features of the window, as the Mac app's `BrowserMaxCoordinator` runs them: Tidy Tabs (the divider's Tidy
//! and its wave, Tidy Today Tabs), Instant Links (Shift-Return on a search), 5-Second Previews, Ask on Page (under
//! Find), Tidy Tab Titles and Tidy Downloads. Each runs while its switch in Settings ▸ Max is on, the window is not
//! incognito and the model Max uses can answer (`crate::intelligence`: Apple Intelligence on this Mac, or the person's
//! ChatGPT plan, which Windows and Linux use); without it none runs and Settings says why. Each task sends what the
//! Mac app's sends; a preview fetches the linked page without the person's cookies.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

use gpui::{
    AnyElement, App, Bounds, Context, MouseButton, Pixels, Point, Role, SharedString, Task, Window, anchored, canvas,
    deferred, div, point, prelude::*, px, svg,
};
use openarc_core::sync::model::CoreTabPlacement;

use super::BrowserWindow;
use crate::clock::Instant;
use crate::{
    engine::{Download, DownloadState, PageId},
    intelligence::{self, InputEvent, InstantLinksLayout, InstantLinksPlan, LinkSummary, StreamEvent},
    session::TabId,
    ui::{
        command_bar::Suggestion,
        motion::{Animated, Curve},
        settings::{max_feature_enabled, strings::current_language, strings::t, strings::tf},
        symbols::{Weight, symbol},
        theme::{self, Theme},
    },
};

/// Today tabs a Space needs before Tidy shows (`tidyTabsMinimumCount`).
pub(super) const TIDY_MINIMUM: usize = 6;
/// How long the rename card stays, and the rename hint under a row.
const RENAME_CARD: Duration = Duration::from_secs(8);
const RENAME_HINT: Duration = Duration::from_secs(3);
/// The light band crossing a renamed row's title.
const SWEEP: Duration = Duration::from_millis(500);
/// The pointer rests this long on a link before its preview: with Shift, and on sites that preview on a rest.
const PREVIEW_SHIFT_DELAY: Duration = Duration::from_millis(300);
const PREVIEW_REST_DELAY: Duration = Duration::from_millis(500);
/// A preview leaves this long after the pointer left the link and the card.
const PREVIEW_LEAVE_DELAY: Duration = Duration::from_millis(400);
const PREVIEW_CACHE: usize = 40;
const PREVIEW_WIDTH: f32 = 348.;
/// The 5-Second Preview card's corners.
const PREVIEW_RADIUS: Pixels = px(12.);
/// The 5-Second Preview card's padding.
const PREVIEW_INSET: Pixels = px(14.);
const RENAME_CARD_HEIGHT: f32 = 70.;
/// Ask on Page's row and answer under Find.
const ASK_ROW_HEIGHT: f32 = 34.;
const ANSWER_TOP: f32 = 32.;
const ANSWER_BOTTOM: f32 = 14.;
/// Instant Links asks each search's tab for its results until it lists some, for this long.
const RESULTS_WAIT: Duration = Duration::from_secs(12);
/// The tab where Instant Links shows the first search's results while the model plans.
const BLANK: &str = "about:blank";

/// A finished download Tidy Downloads renamed, offered for Undo until the card goes.
#[derive(Clone, Debug, PartialEq)]
struct DownloadRename {
    id: u32,
    old_path: String,
    new_path: String,
    old_name: String,
    new_name: String,
}

#[derive(Clone, Debug, PartialEq)]
enum PreviewPhase {
    Loading,
    Ready(LinkSummary),
    Failed,
}

/// A 5-Second Preview: the link and how far its summary is.
#[derive(Clone, Debug, PartialEq)]
struct LinkPreview {
    url: String,
    title: Option<String>,
    phase: PreviewPhase,
}

impl LinkPreview {
    fn share_text(&self) -> Option<String> {
        let PreviewPhase::Ready(summary) = &self.phase else { return None };
        Some(openarc_core::max_text::link_summary_share_text(
            self.url.clone(),
            self.title.clone(),
            openarc_core::max_text::CoreMaxLinkSummary {
                headline: summary.headline.clone(),
                points: summary.points.clone(),
            },
        ))
    }
}

/// The page can be a native child window, so GPUI may have missed the last pointer move.
fn preview_pointer(window: &Window) -> Point<Pixels> {
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        let (x, y) = openarc_native::pip::mouse_location();
        point(px(x as f32), px(y as f32))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let scale = window.scale_factor();
        openarc_native::overlay::pointer().map_or_else(
            || window.bounds().origin + window.mouse_position(),
            |(x, y)| point(px(x as f32 / scale), px(y as f32 / scale)),
        )
    }
}

/// Ask on Page's answer to a question about the page shown.
#[derive(Clone, Debug, Default, PartialEq)]
struct PageAnswer {
    question: String,
    text: String,
    finished: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(crate) struct MaxState {
    /// Spaces whose Today tabs are being sorted, and since when (the wave's phase).
    tidying: HashMap<String, Instant>,
    tidy_tasks: HashMap<String, Task<()>>,
    /// How far the divider's Tidy has faded in, and whether the pointer is on it.
    pub(super) tidy_visible: Animated,
    pub(super) tidy_hovered: bool,
    /// How far Tidy stands aside for Clear (`tidy_place`).
    pub(super) tidy_place: f32,
    /// Where each tab was at the last change the person made, to see a tab leave Today.
    placements: Option<HashMap<TabId, CoreTabPlacement>>,
    title_tasks: HashMap<TabId, Task<()>>,
    /// Pinned tabs Tidy Tab Titles just renamed, since when: their rows sweep and say how to rename.
    rename_hints: HashMap<TabId, Instant>,
    renamed_downloads: HashSet<u32>,
    /// Paths Tidy Downloads moved, by download, which later reports from the engine keep.
    moved_downloads: HashMap<u32, (String, String)>,
    download_rename: Option<DownloadRename>,
    /// The card's rename, kept while it fades out.
    rename_shown: Option<DownloadRename>,
    rename_card: Option<Animated>,
    rename_dismiss: Option<Task<()>>,
    page_answer: Option<PageAnswer>,
    answer_task: Option<Task<()>>,
    answer_stream: Option<intelligence::Stream>,
    hovered_link: Option<String>,
    shift_down: bool,
    preview_held: bool,
    preview_menu_open: bool,
    preview_work: Option<Task<()>>,
    preview_task: Option<Task<()>>,
    preview: Option<LinkPreview>,
    /// When the shown preview began: its loading bars pulse from then.
    preview_since: Option<Instant>,
    /// Where the pointer was in the window when the shown preview began, and where its card is.
    preview_anchor: Option<Point<Pixels>>,
    preview_bounds: Option<Bounds<Pixels>>,
    preview_fade: Option<Animated>,
    /// By address and the app's language, which the summaries come in.
    preview_cache: VecDeque<((String, &'static str), Option<String>, LinkSummary)>,
    instant_links: Option<Task<()>>,
}

thread_local! {
    /// The windows (by number) showing a preview, whose Escape closes it instead of reaching the page.
    static PREVIEW_WINDOWS: RefCell<HashSet<i64>> = RefCell::new(HashSet::new());
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}

/// Watches Shift and the keys, scrolls and clicks that close a preview, in every window of the app, as the Mac app's
/// local event monitors do. Once per app.
pub(crate) fn install(cx: &mut App) {
    if WATCHING.with(Cell::get) {
        return;
    }
    WATCHING.with(|watching| watching.set(true));
    let (sender, receiver) = async_channel::unbounded::<(InputEvent, i64)>();
    intelligence::watch_input(move |event, window| {
        let escape = matches!(event, InputEvent::Key { escape: true });
        let swallowed = escape && PREVIEW_WINDOWS.with(|windows| windows.borrow().contains(&window));
        let watched = PREVIEW_WINDOWS.with(|windows| !windows.borrow().is_empty())
            || matches!(event, InputEvent::Modifiers { .. });
        if watched {
            let _ = sender.try_send((event, window));
        }
        swallowed
    });
    cx.spawn(async move |cx| {
        while let Ok((event, number)) = receiver.recv().await {
            let _ = cx.update(|cx| {
                for handle in super::windows::browser_windows(cx) {
                    handle
                        .update(cx, |view, window, cx| {
                            let mine = window_number(window) == Some(number);
                            view.max_input(event, mine, window, cx);
                        })
                        .ok();
                }
            });
        }
    })
    .detach();
}

fn preview_delay(page: &str, shift: bool) -> Option<Duration> {
    if shift { Some(PREVIEW_SHIFT_DELAY) } else { previews_on_rest(page).then_some(PREVIEW_REST_DELAY) }
}

/// Sites whose links preview on a rest, without Shift: search results and link lists (`previewsOnRest`).
fn previews_on_rest(page_url: &str) -> bool {
    let Some((_, rest)) = page_url.split_once("://") else { return false };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| (&rest[..at], &rest[at..]));
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.split(':').next().unwrap_or_default().to_lowercase();
    if host == "news.ycombinator.com" {
        return true;
    }
    if host.starts_with("www.google.") || host.starts_with("google.") {
        return path == "/search";
    }
    matches!(host.as_str(), "duckduckgo.com" | "html.duckduckgo.com" | "www.bing.com")
}

/// Find offers Ask for text that reads as a question: three words or more, or a question mark (`offersAskOnPage`).
fn reads_as_question(query: &str) -> bool {
    let trimmed = query.trim();
    trimmed.split_whitespace().count() >= 3 || (trimmed.ends_with('?') && trimmed.chars().count() > 3)
}

/// Gives the file at `old_path` the name `new_name` in its folder, numbered when the name is taken; where it went.
fn rename_on_disk(old_path: &str, new_name: &str) -> Option<String> {
    let old = std::path::Path::new(old_path);
    let new = available_path(&old.parent()?.join(new_name));
    (new != old && std::fs::rename(old, &new).is_ok()).then(|| new.to_string_lossy().into_owned())
}

/// The name, or the name with " (1)", " (2)"… when a file already has it.
fn available_path(path: &std::path::Path) -> std::path::PathBuf {
    if !path.exists() {
        return path.to_owned();
    }
    let folder = path.parent().map(std::path::Path::to_owned).unwrap_or_default();
    let base = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|extension| extension.to_string_lossy().into_owned());
    for number in 1..=99 {
        let name = match &extension {
            Some(extension) => format!("{base} ({number}).{extension}"),
            None => format!("{base} ({number})"),
        };
        let candidate = folder.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    path.to_owned()
}

/// A 5-Second Preview's content: the site's icon and host with `share` (the share button) and the sparkles, the title,
/// and the summary, the loading bars (which pulse from `since`) or the failure; and its words for accessibility.
fn preview_body(preview: &LinkPreview, since: Option<Instant>, share: Option<AnyElement>) -> (gpui::Div, String) {
    let black = |alpha: f32| gpui::Rgba { r: 0., g: 0., b: 0., a: alpha };
    let inner = px(PREVIEW_WIDTH) - PREVIEW_INSET * 2.;
    let mut body = div().flex().flex_col().w(inner);
    // The site's icon and host, and the sparkles, on a line of their own.
    let icon = crate::ui::favicons::page_or_site_icon(&preview.url);
    let sparkles = symbol("sparkles", 10., Weight::Semibold);
    body = body.child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(14.))
            .mb(px(8.))
            .child(div().size(px(14.)).flex_none().flex().items_center().justify_center().map(|slot| match icon {
                Some(icon) => slot.child(gpui::img(icon).size_full()),
                // A site without an icon shows the globe, as the Mac app's favicon view does.
                None => {
                    let globe = symbol("globe", 11., Weight::Regular);
                    slot.child(svg().path(globe.path).w(globe.size.width).h(globe.size.height).text_color(black(0.45)))
                }
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(6.))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(black(0.5))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(host_display(&preview.url)),
            )
            .children(share)
            .child(
                svg()
                    .flex_none()
                    .path(sparkles.path)
                    .w(sparkles.size.width)
                    .h(sparkles.size.height)
                    .text_color(black(0.35)),
            ),
    );
    if let Some(title) = &preview.title {
        body = body.child(
            div()
                .mb(px(6.))
                .text_size(px(14.))
                .line_height(px(17.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(gpui::black())
                .line_clamp(2)
                .child(title.clone()),
        );
    }
    let label = match &preview.phase {
        PreviewPhase::Loading => {
            let phase = since.map_or(0., |since| since.elapsed().as_secs_f64());
            for (index, fraction) in [1., 0.92, 0.6].into_iter().enumerate() {
                let wave = (((phase - index as f64 * 0.18) * std::f64::consts::PI * 1.4).sin() + 1.) / 2.;
                body = body.child(
                    div()
                        .w(inner * fraction)
                        .h(px(10.))
                        .mb(px(8.))
                        .rounded(px(4.))
                        .bg(black(0.05 + 0.06 * wave as f32)),
                );
            }
            t("browser.max.preview.loading")
        }
        PreviewPhase::Ready(summary) => {
            body = body.child(
                div()
                    .mb(px(8.))
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .text_color(black(0.85))
                    .line_clamp(4)
                    .child(summary.headline.clone()),
            );
            for item in &summary.points {
                body = body.child(
                    div()
                        .mb(px(4.))
                        .flex()
                        .flex_row()
                        .text_size(px(12.))
                        .line_height(px(15.))
                        .text_color(black(0.72))
                        .child(div().w(px(12.)).flex_none().child("•"))
                        .child(div().flex_1().min_w_0().line_clamp(3).child(item.clone())),
                );
            }
            std::iter::once(preview.title.clone().unwrap_or_default())
                .chain(std::iter::once(summary.headline.clone()))
                .chain(summary.points.iter().cloned())
                .collect::<Vec<_>>()
                .join(". ")
        }
        PreviewPhase::Failed => {
            body = body.child(
                div()
                    .mb(px(4.))
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .text_color(black(0.5))
                    .line_clamp(4)
                    .child(t("browser.max.preview.failed")),
            );
            t("browser.max.preview.failed")
        }
    };
    (body, label)
}

fn host_display(url: &str) -> String {
    crate::boosts::host_of_url(url).map(openarc_core::web::display::host_display_string).unwrap_or_default()
}

impl BrowserWindow {
    /// On in Settings and runnable in this window now (`isActive`).
    pub(super) fn max_active(&self, feature: &str) -> bool {
        !self.is_incognito() && max_feature_enabled(feature) && intelligence::is_available()
    }

    // MARK: Tidy Tabs

    /// Tidy shows for the Space: Tidy Tabs is on and Today has six tabs or more (`canTidyTabs`).
    pub(super) fn can_tidy_tabs(&self, space_id: &str) -> bool {
        self.max_active("tidyTabs") && self.session.rows(space_id).temporary.len() >= TIDY_MINIMUM
    }

    /// Since when the Space's Today tabs are being sorted.
    pub(super) fn tidying_since(&self, space_id: &str) -> Option<Instant> {
        self.max.tidying.get(space_id).copied()
    }

    /// Sorts the Space's Today tabs under headings by topic; tabs in Today folders stay where they are. A second
    /// press while it sorts does nothing.
    pub(super) fn tidy_tabs(&mut self, space_id: &str, cx: &mut Context<Self>) {
        if self.max.tidying.contains_key(space_id) {
            return;
        }
        let ids = self.session.tidy_candidates(space_id);
        if ids.len() < 2 {
            return;
        }
        let entries: Vec<(String, String)> = ids
            .iter()
            .filter_map(|id| self.session.tab(id))
            .map(|tab| (tab.display_title(), host_display(tab.url())))
            .collect();
        let space = space_id.to_owned();
        self.max.tidying.insert(space.clone(), Instant::now());
        let task = cx.spawn(async move |this, cx| {
            let answer = intelligence::tidy_tabs(&entries).await;
            this.update(cx, |this, cx| {
                this.max.tidying.remove(&space);
                this.max.tidy_tasks.remove(&space);
                let groups: Vec<(String, Vec<TabId>)> = match answer {
                    Ok(groups) if groups.is_empty() => {
                        if this.session.selected_space().id == space {
                            this.show_page_tool_note(t("browser.toast.no_tab_groups"), cx);
                        }
                        Vec::new()
                    }
                    Ok(groups) => groups
                        .into_iter()
                        .map(|(name, tabs)| (name, tabs.into_iter().filter_map(|tab| ids.get(tab).cloned()).collect()))
                        .collect(),
                    Err(error) => {
                        openarc_native::commands::beep();
                        log::info!("Tidy Tabs: no groups: {error:?}");
                        Vec::new()
                    }
                };
                if !groups.is_empty() && this.session.apply_tidy_groups(&space, groups) {
                    this.schedule_save(cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.max.tidy_tasks.insert(space_id.to_owned(), task);
        cx.notify();
    }

    /// Tidy Today Tabs: Tidy Tabs for the shown Space, from the command bar or a shortcut.
    pub(super) fn tidy_shown_space(&mut self, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        if self.can_tidy_tabs(&space) {
            self.tidy_tabs(&space, cx);
        }
    }

    /// The divider's line turned into a sine wave one period wider than its room, sliding left a period every
    /// 0.45 s, while the tabs are sorted (`layoutWave`).
    pub(super) fn render_tidy_wave(
        &self,
        since: Instant,
        left: Pixels,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
    ) -> AnyElement {
        window.request_animation_frame();
        const PERIOD: f32 = 10.;
        const AMPLITUDE: f32 = 2.2;
        let phase = (since.elapsed().as_secs_f32() / 0.45).fract() * PERIOD;
        let color: gpui::Hsla = gpui::Rgba { a: theme.secondary_text.a * 0.6, ..theme.secondary_text }.into();
        div()
            .absolute()
            .left(left)
            .top(px(0.))
            .w(width)
            .h(theme::DIVIDER_HEIGHT)
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let mid = bounds.origin.y + bounds.size.height / 2.;
                        let wide = f32::from(bounds.size.width) + PERIOD;
                        let mut path = gpui::PathBuilder::stroke(px(1.5));
                        let at = |x: f32| {
                            point(
                                bounds.origin.x + px(x - phase),
                                mid + px((x / PERIOD * std::f32::consts::TAU).sin() * AMPLITUDE),
                            )
                        };
                        path.move_to(at(0.));
                        let mut x = 0.;
                        while x <= wide {
                            x += 1.;
                            path.line_to(at(x));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    // MARK: Tidy Tab Titles

    /// The person changed the sidebar: a tab that went from Today to the pinned tabs or the Favorites gets a shorter
    /// title, unless it has one of the person's (`tabsDidChange`). Changes from another window or another device
    /// only move the mark.
    pub(super) fn max_tabs_changed(&mut self, from_person: bool, cx: &mut Context<Self>) {
        let now: HashMap<TabId, CoreTabPlacement> =
            self.session.tabs().iter().map(|tab| (tab.id().to_owned(), tab.record.placement)).collect();
        let before = self.max.placements.replace(now.clone());
        let (Some(before), true) = (before, from_person) else { return };
        if !self.max_active("tidyTabTitles") {
            return;
        }
        for (id, placement) in now {
            if !matches!(placement, CoreTabPlacement::SpacePinned | CoreTabPlacement::App)
                || before.get(&id) != Some(&CoreTabPlacement::Temporary)
                || self.max.title_tasks.contains_key(&id)
                || self.session.tab(&id).is_none_or(|tab| tab.record.user_title_override.is_some())
            {
                continue;
            }
            self.tidy_title(&id, cx);
        }
    }

    /// Takes where the tabs are now as the mark, without acting: at launch and after another window's change.
    pub(super) fn max_note_placements(&mut self) {
        self.max.placements =
            Some(self.session.tabs().iter().map(|tab| (tab.id().to_owned(), tab.record.placement)).collect());
    }

    fn tidy_title(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.session.tab(tab_id) else { return };
        let title = tab.record.page_title.clone().unwrap_or_default();
        let url = tab.url().to_owned();
        let id = tab_id.to_owned();
        let task = cx.spawn(async move |this, cx| {
            let answer = intelligence::tidy_title(&title, &url).await;
            this.update(cx, |this, cx| {
                this.max.title_tasks.remove(&id);
                let short = match answer {
                    Ok(Some(short)) => short,
                    Ok(None) => return,
                    Err(error) => {
                        log::info!("Tidy Tab Titles: no title: {error:?}");
                        return;
                    }
                };
                // Still pinned, and still without a name of the person's.
                let pinned = this.session.tab(&id).is_some_and(|tab| {
                    tab.record.placement != CoreTabPlacement::Temporary && tab.record.user_title_override.is_none()
                });
                if !pinned || !this.session.set_user_title(&id, &short) {
                    return;
                }
                this.max.rename_hints.insert(id.clone(), Instant::now());
                this.schedule_save(cx);
                cx.notify();
                let hinted = id.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(RENAME_HINT).await;
                    this.update(cx, |this, cx| {
                        this.max.rename_hints.remove(&hinted);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            })
            .ok();
        });
        self.max.title_tasks.insert(tab_id.to_owned(), task);
    }

    /// A row Tidy Tab Titles just renamed: "Double-click to rename" under its title for 3 s, and how far the light
    /// band has crossed the title (0 to 1) while it does.
    pub(super) fn rename_hint(&self, tab_id: &str, window: &mut Window) -> Option<(SharedString, Option<f32>)> {
        let since = self.max.rename_hints.get(tab_id)?;
        let elapsed = since.elapsed();
        let sweep = (elapsed < SWEEP).then(|| {
            window.request_animation_frame();
            crate::ui::motion::Curve::EaseInOut(SWEEP.as_secs_f64()).value(elapsed.as_secs_f64()) as f32
        });
        Some((t("browser.max.rename_hint").into(), sweep))
    }

    /// The light band that crosses a renamed title once: 55 % white at its middle, over the title's frame.
    pub(super) fn render_sweep(progress: f32, left: Pixels, right: Pixels) -> AnyElement {
        let clear = gpui::hsla(0., 0., 1., 0.);
        let light = gpui::hsla(0., 0., 1., 0.55);
        // The band's three stops move from -0.3, -0.15, 0 to 1, 1.15, 1.3 of the title's width.
        let middle = -0.15 + 1.3 * progress;
        div()
            .absolute()
            .left(left - px(4.))
            .right(right - px(4.))
            .top((theme::row_height() - px(17.)) / 2. - px(2.))
            .h(px(21.))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .bottom(px(0.))
                    .left(gpui::relative(middle - 0.15))
                    .w(gpui::relative(0.3))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(clear, 0.),
                        gpui::linear_color_stop(light, 0.5),
                    ))
                    .child(
                        div()
                            .absolute()
                            .top(px(0.))
                            .bottom(px(0.))
                            .left(gpui::relative(0.5))
                            .w(gpui::relative(0.5))
                            .bg(gpui::linear_gradient(
                                90.,
                                gpui::linear_color_stop(light, 0.),
                                gpui::linear_color_stop(clear, 1.),
                            )),
                    ),
            )
            .into_any_element()
    }

    // MARK: Tidy Downloads

    /// The engine reported a download: a finished one gets a clearer name on disk, with a card offering Undo; a
    /// renamed one keeps its new path.
    pub(super) fn max_download_updated(&mut self, download: &mut Download, cx: &mut Context<Self>) {
        if let Some((old, new)) = self.max.moved_downloads.get(&download.id)
            && download.path == *old
        {
            download.path.clone_from(new);
            download.file_name = file_name(new);
        }
        if download.state != DownloadState::Complete
            || download.path.is_empty()
            || self.max.renamed_downloads.contains(&download.id)
            || !self.max_active("tidyDownloads")
        {
            return;
        }
        self.max.renamed_downloads.insert(download.id);
        let (id, path, url) = (download.id, download.path.clone(), download.url.clone());
        let page_title = self
            .tabs_by_page
            .get(&download.page)
            .and_then(|tab| self.session.tab(tab))
            .and_then(|tab| tab.record.page_title.clone());
        let task = cx.spawn(async move |this, cx| {
            let name = file_name(&path);
            let answer = intelligence::tidy_download_name(&name, &url, page_title.as_deref()).await;
            match answer {
                Ok(Some(new_name)) => {
                    // On disk off the main thread: macOS may hold the download folder while it asks for access.
                    let old_path = path.clone();
                    let renamed =
                        cx.background_executor().spawn(async move { rename_on_disk(&old_path, &new_name) }).await;
                    if let Some(new_path) = renamed {
                        this.update(cx, |this, cx| this.download_renamed(id, &path, &new_path, cx)).ok();
                    }
                }
                Ok(None) => {}
                Err(error) => log::info!("Tidy Downloads: no name for a download: {error:?}"),
            }
        });
        task.detach();
    }

    fn download_renamed(&mut self, id: u32, old_path: &str, new_path: &str, cx: &mut Context<Self>) {
        let new_path = new_path.to_owned();
        self.set_download_path(id, old_path, &new_path, cx);
        self.max.download_rename = Some(DownloadRename {
            id,
            old_path: old_path.to_owned(),
            new_path: new_path.clone(),
            old_name: file_name(old_path),
            new_name: file_name(&new_path),
        });
        let mut fade = Animated::new(0.);
        fade.set(1., Curve::EaseInOut(0.2));
        self.max.rename_card = Some(fade);
        self.schedule_rename_dismissal(cx);
        cx.notify();
    }

    fn set_download_path(&mut self, id: u32, from: &str, to: &str, cx: &mut Context<Self>) {
        self.max.moved_downloads.insert(id, (from.to_owned(), to.to_owned()));
        self.rename_download(id, from, to, cx);
    }

    fn undo_download_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = self.max.download_rename.take() else { return };
        self.max.rename_dismiss = None;
        self.hide_rename_card(cx);
        let (old_path, new_path) = (rename.old_path.clone(), rename.new_path.clone());
        let moved = cx.background_executor().spawn(async move {
            !std::path::Path::new(&old_path).exists() && std::fs::rename(&new_path, &old_path).is_ok()
        });
        cx.spawn(async move |this, cx| {
            if moved.await {
                this.update(cx, |this, cx| {
                    this.set_download_path(rename.id, &rename.new_path, &rename.old_path, cx);
                    this.max.moved_downloads.remove(&rename.id);
                    this.show_page_tool_note(crate::ui::settings::t("browser.toast.download_reverted"), cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn dismiss_download_rename(&mut self, cx: &mut Context<Self>) {
        self.max.rename_dismiss = None;
        self.max.download_rename = None;
        self.hide_rename_card(cx);
    }

    fn hide_rename_card(&mut self, cx: &mut Context<Self>) {
        if let Some(fade) = &mut self.max.rename_card {
            fade.set(0., Curve::EaseInOut(0.15));
        }
        cx.notify();
    }

    fn schedule_rename_dismissal(&mut self, cx: &mut Context<Self>) {
        self.max.rename_dismiss = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RENAME_CARD).await;
            this.update(cx, |this, cx| {
                this.max.download_rename = None;
                this.hide_rename_card(cx);
            })
            .ok();
        }));
    }

    /// The pointer on the card keeps it; leaving starts its 8 s again.
    fn hold_download_rename(&mut self, held: bool, cx: &mut Context<Self>) {
        self.max.rename_dismiss = None;
        if !held && self.max.download_rename.is_some() {
            self.schedule_rename_dismissal(cx);
        }
    }

    // MARK: 5-Second Previews

    /// A covered or deselected page can no longer offer a link preview.
    pub(super) fn clear_link_status(&mut self, cx: &mut Context<Self>) {
        self.link_status = Default::default();
        if self.max.hovered_link.take().is_some() {
            self.schedule_preview(cx);
        }
    }

    /// The pointer is on a link of the shown page now, or on none.
    pub(super) fn max_link_status(&mut self, page: PageId, url: &str, cx: &mut Context<Self>) {
        let shown = self.shown_page == Some(page) || self.pane_pages.contains(&page);
        if !shown {
            return;
        }
        let link = (url.starts_with("http://") || url.starts_with("https://")).then(|| url.to_owned());
        if self.max.hovered_link == link {
            return;
        }
        // A child page may receive the key-up itself. Read Shift afresh on each new link.
        if crate::platform::pages_cover_the_window() {
            self.max.shift_down = false;
        }
        self.max.hovered_link = link;
        self.schedule_preview(cx);
    }

    pub(super) fn preview_key_down(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.max.preview.is_some() && !self.max.preview_menu_open {
            self.dismiss_link_preview_card(window, cx);
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
            }
        }
    }

    /// An event of the app's windows: Shift, or a key, scroll or click that closes a preview of this window.
    pub(super) fn max_input(&mut self, event: InputEvent, mine: bool, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Modifiers { shift } => {
                if self.max.shift_down != shift {
                    self.max.shift_down = shift;
                    if shift {
                        self.schedule_preview(cx);
                    }
                }
            }
            _ if !mine || self.max.preview.is_none() || self.max.preview_menu_open => {}
            InputEvent::Key { .. } | InputEvent::Scroll => self.dismiss_link_preview_card(window, cx),
            InputEvent::Click { x, y } => {
                let inside =
                    self.max.preview_bounds.is_some_and(|bounds| bounds.contains(&point(px(x as f32), px(y as f32))));
                if !inside {
                    self.dismiss_link_preview_card(window, cx);
                }
            }
        }
    }

    /// Waits for the pointer to rest: 0.3 s with Shift, 0.5 s on sites that preview on a rest. A preview on screen
    /// leaves 0.4 s after the pointer leaves the link and the card (`schedulePreview`).
    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        self.max.preview_work = None;
        if !self.max_active("fiveSecondPreviews") {
            if self.max.preview.is_some() {
                self.clear_link_preview(cx);
            }
            return;
        }
        if self.max.preview_held || self.max.preview_menu_open {
            return;
        }
        let shift = self.max.hovered_link.is_some() && (self.max.shift_down || intelligence::shift_down());
        let page_url = self.session.shown_tab().map(|tab| tab.url().to_owned()).unwrap_or_default();
        let link = self.max.hovered_link.clone().filter(|link| *link != page_url);
        let Some((link, delay)) = link.and_then(|link| preview_delay(&page_url, shift).map(|delay| (link, delay)))
        else {
            if self.max.preview.is_none() {
                return;
            }
            self.max.preview_work = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PREVIEW_LEAVE_DELAY).await;
                this.update(cx, |this, cx| {
                    let shown = this.max.preview.as_ref().map(|preview| preview.url.clone());
                    if !this.max.preview_held && this.max.hovered_link != shown {
                        this.clear_link_preview(cx);
                    }
                })
                .ok();
            }));
            return;
        };
        if self.max.preview.as_ref().is_some_and(|preview| preview.url == link) {
            return;
        }
        self.max.preview_work = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                if this.max.hovered_link.as_deref() == Some(link.as_str()) {
                    this.start_preview(link, cx);
                }
            })
            .ok();
        }));
    }

    fn start_preview(&mut self, url: String, cx: &mut Context<Self>) {
        self.max.preview_task = None;
        self.max.preview_anchor = None;
        self.max.preview_since = Some(Instant::now());
        if self.max.preview_fade.is_none() {
            let mut fade = Animated::new(0.);
            fade.set(1., Curve::EaseInOut(0.16));
            self.max.preview_fade = Some(fade);
        }
        let key = (url.clone(), current_language().0);
        if let Some((_, title, summary)) = self.max.preview_cache.iter().find(|(cached, ..)| *cached == key) {
            self.max.preview =
                Some(LinkPreview { url, title: title.clone(), phase: PreviewPhase::Ready(summary.clone()) });
            cx.notify();
            return;
        }
        self.max.preview = Some(LinkPreview { url: url.clone(), title: None, phase: PreviewPhase::Loading });
        cx.notify();
        self.max.preview_task = Some(cx.spawn(async move |this, cx| {
            let fetched = url.clone();
            let html = cx
                .background_executor()
                .spawn(async move {
                    openarc_native::fetch_page(
                        &fetched,
                        LINK_FETCH_USER_AGENT,
                        "text/html,application/xhtml+xml",
                        "html",
                        2_000_000,
                    )
                })
                .await
                .map(|body| String::from_utf8_lossy(&body).into_owned());
            // The page's title shows while the model writes, as the Mac app reads it off the page first.
            if let Some(title) = html.as_deref().and_then(html_title) {
                let shown = url.clone();
                this.update(cx, |this, cx| {
                    if let Some(preview) = this.max.preview.as_mut().filter(|preview| preview.url == shown) {
                        preview.title = Some(title);
                        cx.notify();
                    }
                })
                .ok();
            }
            let summary = match html {
                Some(html) => intelligence::link_summary(&url, &html).await.ok(),
                None => None,
            };
            this.update(cx, |this, cx| this.finish_preview(&url, summary, cx)).ok();
        }));
    }

    fn finish_preview(&mut self, url: &str, summary: Option<LinkSummary>, cx: &mut Context<Self>) {
        let summary = summary.filter(|summary| !summary.headline.is_empty());
        if let Some(summary) = &summary {
            let key = (url.to_owned(), current_language().0);
            self.max.preview_cache.retain(|(cached, ..)| *cached != key);
            self.max.preview_cache.push_back((key, summary.title.clone(), summary.clone()));
            if self.max.preview_cache.len() > PREVIEW_CACHE {
                self.max.preview_cache.pop_front();
            }
        }
        let Some(preview) = self.max.preview.as_mut().filter(|preview| preview.url == url) else { return };
        if let Some(summary) = &summary {
            preview.title = summary.title.clone().or(preview.title.take());
        }
        preview.phase = summary.map_or(PreviewPhase::Failed, PreviewPhase::Ready);
        cx.notify();
    }

    fn hold_link_preview(&mut self, held: bool, cx: &mut Context<Self>) {
        self.max.preview_held = held;
        if held {
            self.max.preview_work = None;
        } else {
            self.schedule_preview(cx);
        }
    }

    fn dismiss_link_preview_card(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.clear_link_preview(cx);
    }

    fn clear_link_preview(&mut self, cx: &mut Context<Self>) {
        self.max.preview_work = None;
        self.max.preview_task = None;
        self.max.preview = None;
        self.max.preview_held = false;
        self.max.preview_anchor = None;
        self.max.preview_bounds = None;
        self.max.preview_fade = None;
        self.max.preview_since = None;
        cx.notify();
    }

    /// The share button's menu: the summary as text with its link, or the card as a picture
    /// (`BrowserMaxOverlays.showShareMenu`). The preview stays while the menu is open.
    fn show_preview_share_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        if self.max.preview_menu_open {
            return;
        }
        let Some(preview) = self.max.preview.as_ref() else { return };
        let Some(text) = preview.share_text() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let png = self
            .max
            .preview_bounds
            .and_then(|bounds| Self::preview_picture_png(preview, bounds.size.height, window, cx));
        let items = [
            MenuItem::new(&t("browser.max.preview.copy_summary"), true),
            MenuItem::new(&t("browser.max.preview.copy_image"), png.is_some()),
        ];
        self.max.preview_menu_open = true;
        self.max.preview_work = None;
        cx.spawn_in(window, async move |this, cx| {
            let chosen = anchor.show(cx, position, &items).await;
            this.update_in(cx, |this, window, cx| {
                match chosen {
                    Some(0) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)),
                    Some(1) => {
                        if let Some(png) = png {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
                                gpui::ImageFormat::PNG,
                                png,
                            )));
                        }
                    }
                    _ => {}
                }
                this.max.preview_menu_open = false;
                let pointer = preview_pointer(window) - window.bounds().origin;
                let hovered = this.max.preview_bounds.is_some_and(|bounds| bounds.contains(&pointer));
                this.hold_link_preview(hovered, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The card as a PNG at twice its size, without its share button: what Copy as Image copies.
    fn preview_picture_png(
        preview: &LinkPreview,
        height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<u8>> {
        let (body, _) = preview_body(preview, None, None);
        let image = window
            .render_element_to_image(gpui::size(px(PREVIEW_WIDTH), height), 2., cx, move |_, _| {
                div()
                    .size_full()
                    .p(PREVIEW_INSET)
                    .pb(PREVIEW_INSET - px(4.))
                    .rounded(px(12.))
                    .bg(gpui::white())
                    .border_1()
                    .border_color(gpui::Rgba { r: 0., g: 0., b: 0., a: 0.08 })
                    .font_family(theme::ui_font_family())
                    .child(body)
                    .into_any_element()
            })
            .inspect_err(|error| log::warn!("could not draw the preview into a picture: {error:#}"))
            .ok()?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(crate::ui::rgba_picture(image)?)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        Some(png)
    }

    /// A click on the card opens the page in a new tab at the top of Today.
    fn open_link_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.max.preview.as_ref().map(|preview| preview.url.clone()) else { return };
        self.clear_link_preview(cx);
        self.session.open_tab_at_top(&url);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    // MARK: Ask on Page

    /// Find offers "Ask about this page" for its text.
    pub(super) fn offers_ask_on_page(&self, query: &str) -> bool {
        self.max_active("askOnPage") && reads_as_question(query)
    }

    /// Find's text changed or Find closed: the answer goes.
    pub(super) fn clear_page_answer(&mut self) {
        self.max.answer_task = None;
        self.max.answer_stream = None;
        self.max.page_answer = None;
    }

    /// Reads the shown page's text and streams the model's answer to `question` under Find (`askOnPage`).
    pub(super) fn ask_on_page(&mut self, question: &str, window: &mut Window, cx: &mut Context<Self>) {
        let question = question.trim().to_owned();
        let Some(page) = self.shown_page else { return };
        if question.is_empty() || !self.max_active("askOnPage") {
            return;
        }
        self.clear_page_answer();
        self.max.page_answer = Some(PageAnswer { question: question.clone(), ..Default::default() });
        let title = self.session.shown_tab().and_then(|tab| tab.record.page_title.clone());
        let asked = question.clone();
        let done = super::page_tools::answer_to(window, cx, move |this: &mut Self, text, window, cx| {
            if this.max.page_answer.as_ref().is_none_or(|answer| answer.question != asked) {
                return;
            }
            let text = text.unwrap_or_default();
            if text.trim().is_empty() {
                if let Some(answer) = &mut this.max.page_answer {
                    answer.finished = true;
                    answer.error = Some(t("browser.max.ask_on_page.no_text"));
                }
                cx.notify();
                return;
            }
            this.stream_page_answer(asked, title, text, window, cx);
        });
        self.engine.evaluate(page, "(document.body && document.body.innerText) || ''", done);
        cx.notify();
    }

    fn stream_page_answer(
        &mut self,
        question: String,
        title: Option<String>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (sender, receiver) = async_channel::unbounded::<StreamEvent>();
        let stream = intelligence::stream_page_answer(
            &question,
            title.as_deref(),
            &text,
            move |event| {
                let _ = sender.try_send(event);
            },
            cx,
        );
        let Some(stream) = stream else {
            if let Some(answer) = &mut self.max.page_answer {
                answer.finished = true;
                answer.error = Some(intelligence::failure_message());
            }
            cx.notify();
            return;
        };
        self.max.answer_stream = Some(stream);
        self.max.answer_task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = receiver.recv().await {
                let finished = matches!(event, StreamEvent::Finished(_));
                let going = this
                    .update(cx, |this, cx| {
                        let Some(answer) = this.max.page_answer.as_mut().filter(|answer| answer.question == question)
                        else {
                            return false;
                        };
                        match event {
                            StreamEvent::Partial(text) => answer.text = text,
                            StreamEvent::Finished(error) => {
                                answer.finished = true;
                                answer.error = error;
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if finished || !going {
                    break;
                }
            }
        }));
    }

    // MARK: Instant Links

    /// Shift-Return on a search in the command bar: a blank tab opens at once at the top of Today and goes to the
    /// top result; a request for several pages opens each in a tab, side by side or in a folder when asked. False
    /// leaves the search a plain one (`openInstantLinks`).
    pub(super) fn open_instant_links(
        &mut self,
        suggestion: &Suggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Suggestion::Open { kind, title, .. } = suggestion else { return false };
        if !kind.is_search() {
            return false;
        }
        let query = title.trim().to_owned();
        if query.is_empty() || !self.max_active("instantLinks") {
            return false;
        }
        let first = self.session.open_tab_at_top(BLANK);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        self.max.instant_links = Some(cx.spawn_in(window, async move |this, cx| {
            let plan = match intelligence::instant_links_plan(&query).await {
                Ok(plan) => plan,
                Err(error) => {
                    log::info!("Instant Links: no plan, one search: {error:?}");
                    InstantLinksPlan::single(&query)
                }
            };
            let Ok(Some(searches)) =
                this.update_in(cx, |this, window, cx| this.open_instant_searches(&first, &plan, window, cx))
            else {
                return;
            };
            let script = openarc_core::web::instant_links::results_script(crate::ui::settings::prefs::search_engine());
            let script = script.as_str();
            let mut results: HashMap<TabId, Vec<String>> = HashMap::new();
            cx.background_executor().timer(Duration::from_millis(700)).await;
            let deadline = Instant::now() + RESULTS_WAIT;
            while results.len() < searches.len() && Instant::now() < deadline {
                for tab in &searches {
                    if results.contains_key(tab) {
                        continue;
                    }
                    let (sender, receiver) = async_channel::bounded::<Option<String>>(1);
                    let asked = this
                        .update(cx, |this, _| {
                            let page = this.pages.get(tab).map(|live| live.page)?;
                            this.engine.evaluate(
                                page,
                                script,
                                Box::new(move |value| {
                                    let _ = sender.try_send(value);
                                }),
                            );
                            Some(())
                        })
                        .ok()
                        .flatten();
                    if asked.is_none() {
                        if this.update(cx, |this, _| this.session.tab(tab).is_none()).unwrap_or(true) {
                            results.insert(tab.clone(), Vec::new());
                        }
                        continue;
                    }
                    let value = receiver.recv().await.ok().flatten();
                    let urls = openarc_core::web::instant_links::result_urls(value);
                    if !urls.is_empty() {
                        results.insert(tab.clone(), urls);
                    }
                }
                cx.background_executor().timer(Duration::from_millis(400)).await;
            }
            this.update_in(cx, |this, window, cx| {
                this.open_instant_results(&query, &plan, &searches, &results, window, cx)
            })
            .ok();
        }));
        true
    }

    /// Each search in a tab of its own, the first in the blank tab, each next one right below the one before.
    fn open_instant_searches(
        &mut self,
        first: &str,
        plan: &InstantLinksPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<TabId>> {
        self.session.tab(first)?;
        let engine = crate::ui::settings::prefs::search_engine();
        let mut tabs: Vec<TabId> = Vec::new();
        for (index, search) in plan.searches.iter().enumerate() {
            let address = openarc_core::web::search_engine::search_url(engine, search.clone());
            if index == 0 {
                self.navigate_tab_to(first, &address);
                tabs.push(first.to_owned());
            } else {
                let tab = self.session.open_background_tab(&address);
                self.session.place_today_tab_after(&tab, tabs.last().map_or(first, String::as_str));
                self.load_page(&tab, true, window, cx);
                tabs.push(tab);
            }
        }
        self.schedule_save(cx);
        cx.notify();
        Some(tabs)
    }

    /// Each search's tab goes to its first result and the next ones open below it; a search with none stays on
    /// its results page. Then the layout the plan asked for.
    fn open_instant_results(
        &mut self,
        query: &str,
        plan: &InstantLinksPlan,
        searches: &[TabId],
        results: &HashMap<TabId, Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut opened: Vec<TabId> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let present: Vec<TabId> = searches.iter().filter(|tab| self.session.tab(tab).is_some()).cloned().collect();
        for tab in &present {
            let urls: Vec<String> = results
                .get(tab)
                .into_iter()
                .flatten()
                .filter(|url| seen.insert((*url).clone()))
                .take(plan.results_per_search)
                .cloned()
                .collect();
            opened.push(tab.clone());
            let Some(first) = urls.first() else { continue };
            self.navigate_tab_to(tab, first);
            let mut previous = tab.clone();
            for url in urls.iter().skip(1) {
                let extra = self.session.open_background_tab(url);
                self.session.place_today_tab_after(&extra, &previous);
                self.load_page(&extra, true, window, cx);
                opened.push(extra.clone());
                previous = extra;
            }
        }
        match plan.layout {
            InstantLinksLayout::Split if opened.len() > 1 => {
                for (anchor, tab) in opened.iter().zip(opened.iter().skip(1).take(3)) {
                    self.session.open_in_split(tab, anchor);
                }
                self.show_current_tab(window, cx);
            }
            InstantLinksLayout::Folder => {
                let title = if plan.folder_name.is_empty() { query } else { plan.folder_name.as_str() };
                let title: String = title.chars().take(40).collect();
                self.session.create_named_today_folder(&opened, &title);
            }
            _ => {}
        }
        self.schedule_save(cx);
        cx.notify();
    }

    /// Loads an address in a tab, its page or the one it gets when shown.
    fn navigate_tab_to(&mut self, tab: &str, url: &str) {
        self.session.set_url(tab, url);
        if let Some(live) = self.pages.get(tab) {
            self.engine.load(live.page, url);
        }
    }

    // MARK: Over the window

    /// The cards over the window: Tidy Downloads' note above the sidebar's footer, the preview by the pointer, and
    /// Ask on Page's row and answer under Find.
    pub(super) fn render_max_overlays(
        &mut self,
        content_left: Pixels,
        content_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.max.placements.is_none() {
            self.max_note_placements();
        }
        let theme = Theme::for_window(window);
        let mut overlays = Vec::new();
        overlays.extend(self.render_rename_card(content_left, content_width, window, cx));
        overlays.extend(self.render_preview_card(content_left, content_width, window, cx));
        overlays.extend(self.render_ask(content_left, content_width, &theme, window, cx));
        if let Some(number) = window_number(window) {
            let shows = self.max.preview.is_some();
            PREVIEW_WINDOWS.with(|windows| {
                let mut windows = windows.borrow_mut();
                if shows {
                    windows.insert(number);
                } else {
                    windows.remove(&number);
                }
            });
        }
        overlays
    }

    fn render_rename_card(
        &mut self,
        content_left: Pixels,
        content_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let fade = self.max.rename_card.as_ref()?;
        let opacity = fade.value();
        if fade.is_running() {
            window.request_animation_frame();
        } else if opacity == 0. {
            self.max.rename_card = None;
            self.max.rename_shown = None;
            return None;
        }
        let rename = self.max.download_rename.clone().or_else(|| self.max.rename_shown.clone())?;
        if !self.downloads.iter().any(|row| row.id == rename.id) {
            return None;
        }
        self.max.rename_shown = Some(rename.clone());
        let viewport = window.viewport_size();
        let height = px(RENAME_CARD_HEIGHT);
        let (x, y, width) = if self.sidebar_visible {
            let sidebar = self.effective_sidebar_width();
            let sidebar_x = if self.sidebar_on_right { viewport.width - sidebar } else { px(0.) };
            (sidebar_x + px(8.), viewport.height - height - px(52.), (sidebar - px(16.)).max(px(180.)))
        } else {
            let width = px(260.);
            let x = if self.sidebar_on_right {
                content_left + content_width - width - px(12.)
            } else {
                content_left + px(12.)
            };
            (x, viewport.height - theme::CONTENT_EDGE_INSET - height - px(12.), width)
        };
        let black = |alpha: f32| gpui::Rgba { r: 0., g: 0., b: 0., a: alpha };
        let button = |id: &'static str, glyph: &'static str, label: &str| {
            let glyph = symbol(glyph, 10., Weight::Bold);
            div()
                .id(id)
                .role(Role::Button)
                .accessibility_id(id)
                .aria_label(SharedString::from(label.to_owned()))
                .size(px(20.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|style| style.bg(black(0.07)))
                .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(black(0.5)))
        };
        let card = div()
            .id("browser.max.download-rename")
            .role(Role::Group)
            .accessibility_id("browser.max.download-rename")
            .aria_label(SharedString::from(format!("{} {}", t("browser.max.download_renamed"), rename.new_name)))
            .occlude()
            .relative()
            .w(width)
            .h(height)
            .opacity(opacity)
            .rounded(px(10.))
            .bg(gpui::white())
            .border_1()
            .border_color(black(0.08))
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.22),
                offset: point(px(0.), px(3.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hold_download_rename(*hovered, cx)))
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .top(px(9.))
                    .right(px(12. + 20. * 2. + 2.))
                    .h(px(15.))
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(gpui::Rgba { r: 0.27, g: 0.32, b: 0.9, a: 1. })
                    .whitespace_nowrap()
                    .child(t("browser.max.download_renamed")),
            )
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .right(px(12.))
                    .top(px(27.))
                    .h(px(18.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(gpui::black())
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(rename.new_name.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .right(px(12.))
                    .top(px(46.))
                    .h(px(15.))
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .text_color(black(0.45))
                    .line_through()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(rename.old_name.clone()),
            )
            .child(
                div().absolute().top(px(7.)).right(px(12. - 4. + 20. + 2.)).child(
                    button(
                        "browser.max.download-rename.undo",
                        "arrow.uturn.backward",
                        &t("browser.max.download_renamed.undo"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.undo_download_rename(cx))),
                ),
            )
            .child(
                div().absolute().top(px(7.)).right(px(12. - 4.)).child(
                    button("browser.max.download-rename.close", "xmark", &t("browser.max.download_renamed.dismiss"))
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_download_rename(cx))),
                ),
            );
        Some(deferred(anchored().position(point(x, y)).child(card)).with_priority(2).into_any_element())
    }

    fn render_preview_card(
        &mut self,
        content_left: Pixels,
        content_width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let preview = self.max.preview.clone()?;
        let anchor = *self.max.preview_anchor.get_or_insert_with(|| preview_pointer(window)) - window.bounds().origin;
        let opacity = match &self.max.preview_fade {
            Some(fade) => {
                if fade.is_running() {
                    window.request_animation_frame();
                }
                fade.value()
            }
            None => 1.,
        };
        let black = |alpha: f32| gpui::Rgba { r: 0., g: 0., b: 0., a: alpha };
        let inset = PREVIEW_INSET;
        if matches!(preview.phase, PreviewPhase::Loading) {
            window.request_animation_frame();
        }
        let share = matches!(preview.phase, PreviewPhase::Ready(_)).then(|| {
            let glyph = symbol("square.and.arrow.up", 10., Weight::Bold);
            let label = t("browser.max.preview.share");
            div()
                .id("browser.max.link-preview.share")
                .role(Role::Button)
                .accessibility_id("browser.max.link-preview.share")
                .aria_label(SharedString::from(label))
                .flex_none()
                .size(px(20.))
                .mr(px(6.))
                .my(px(-3.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|style| style.bg(black(0.07)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_preview_share_menu(event.position(), window, cx);
                }))
                .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(black(0.5)))
                .into_any_element()
        });
        let (body, label) = preview_body(&preview, self.max.preview_since, share);
        // Below and right of the pointer, flipped above or left where the page ends, and kept on the page.
        let page = Bounds::new(
            point(content_left + px(8.), self.page_top() + px(8.)),
            gpui::size(content_width - px(16.), window.viewport_size().height - self.page_top() - px(16.)),
        );
        let height = self.max.preview_bounds.map_or(px(140.), |bounds| bounds.size.height);
        let width = px(PREVIEW_WIDTH);
        let mut origin = point(anchor.x + px(12.), anchor.y + px(18.));
        if origin.x + width > page.right() {
            origin.x = (anchor.x - width - px(12.)).max(page.left());
        }
        if origin.y + height > page.bottom() {
            origin.y = (anchor.y - height - px(10.)).max(page.top());
        }
        origin.x = origin.x.clamp(page.left(), (page.right() - width).max(page.left()));
        origin.y = origin.y.clamp(page.top(), (page.bottom() - height).max(page.top()));
        let measured = cx.entity().downgrade();
        let card = div()
            .id("browser.max.link-preview")
            .role(Role::Group)
            .accessibility_id("browser.max.link-preview")
            .aria_label(SharedString::from(label))
            .occlude()
            .w(width)
            .p(inset)
            .pb(inset - px(4.))
            .opacity(opacity)
            .rounded(PREVIEW_RADIUS)
            .bg(gpui::white())
            .border_1()
            .border_color(black(0.08))
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: point(px(0.), px(6.)),
                blur_radius: px(9.),
                spread_radius: px(0.),
                inset: false,
            }])
            .font_family(theme::ui_font_family())
            .cursor_pointer()
            .when(!cfg!(target_os = "macos"), |card| {
                card.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    if !this.max.preview_menu_open {
                        this.clear_link_preview(cx);
                    }
                }))
                .on_scroll(cx.listener(|this, _, window, cx| this.max_input(InputEvent::Scroll, true, window, cx)))
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.hold_link_preview(*hovered, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.open_link_preview(window, cx)))
            .child(body)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        measured
                            .update(cx, |this, cx| {
                                let card = Bounds::new(bounds.origin, gpui::size(width, bounds.size.height));
                                if this.max.preview_bounds != Some(card) {
                                    this.max.preview_bounds = Some(card);
                                    cx.notify();
                                }
                            })
                            .ok();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .size_full(),
            )
            // Rounded as the card: a square hole would show the page's frame in its corners.
            .child(crate::platform::over_pages::marker_rounded(PREVIEW_RADIUS));
        Some(deferred(anchored().position(origin).child(card)).with_priority(2).into_any_element())
    }

    /// Under Find, for text that reads as a question: "Ask about this page" with ⌘↩; once asked, the answer as it is
    /// written (`BrowserFindAskRow`, `BrowserFindAnswerCard`).
    fn render_ask(
        &mut self,
        content_left: Pixels,
        content_width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (bar, ..) = self.find_bar.as_ref()?;
        let query = bar.read(cx).text(cx);
        let answer = self.max.page_answer.clone();
        let offered = self.offers_ask_on_page(&query);
        if answer.is_none() && !offered {
            return None;
        }
        let width = crate::ui::find_bar::WIDTH;
        let x = content_left + content_width - crate::ui::find_bar::INSET - width;
        let y = self.page_top() + crate::ui::find_bar::INSET + crate::ui::find_bar::HEIGHT + px(6.);
        let shadow = vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.2),
            offset: point(px(0.), px(3.)),
            blur_radius: px(4.),
            spread_radius: px(0.),
            inset: false,
        }];
        let content = match answer {
            None => {
                let sparkles = symbol("sparkles", 12., Weight::Semibold);
                let text = tf("browser.max.ask_on_page.row", &[query.trim()]);
                div()
                    .id("browser.find.ask")
                    .role(Role::Button)
                    .accessibility_id("browser.find.ask")
                    .aria_label(SharedString::from(text.clone()))
                    .relative()
                    .w(width)
                    .h(px(ASK_ROW_HEIGHT))
                    .rounded(theme::FIND_BAR_RADIUS)
                    .bg(theme.find_bar_fill)
                    .hover({
                        let hovered = mix(theme.find_bar_fill, theme.primary_text, 0.08);
                        move |style| style.bg(hovered)
                    })
                    .shadow(shadow)
                    .font_family(theme::ui_font_family())
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let query = this.find_bar.as_ref().map(|(bar, ..)| bar.read(cx).text(cx)).unwrap_or_default();
                        this.ask_on_page(&query, window, cx);
                    }))
                    .child(
                        svg()
                            .path(sparkles.path)
                            .absolute()
                            .left(px(12.) + (px(16.) - sparkles.size.width) / 2.)
                            .top((px(ASK_ROW_HEIGHT) - sparkles.size.height) / 2.)
                            .w(sparkles.size.width)
                            .h(sparkles.size.height)
                            .text_color(theme.find_bar_symbol),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(36.))
                            // The shortcut's room: "⌘↩" on the Mac, "Ctrl+Enter" elsewhere.
                            .right(px(12. + if cfg!(target_os = "macos") { 26. } else { 60. } + 8.))
                            .top((px(ASK_ROW_HEIGHT) - px(17.)) / 2.)
                            .h(px(17.))
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.find_bar_control)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(text),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(12.))
                            .top((px(ASK_ROW_HEIGHT) - px(15.)) / 2.)
                            .h(px(15.))
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.find_bar_symbol)
                            .child(crate::ui::shortcut_text::from_mac("⌘↩")),
                    )
                    .into_any_element()
            }
            Some(answer) => {
                let (body, color) = match (&answer.error, answer.text.is_empty()) {
                    (Some(error), _) => (error.clone(), theme.secondary_text),
                    (None, true) => (t("browser.max.answer.thinking"), theme.secondary_text),
                    (None, false) => (answer.text.clone(), theme.primary_text),
                };
                let caption = intelligence::text(if answer.finished {
                    "browser.max.answer.caption"
                } else {
                    "browser.max.answer.writing"
                });
                let sparkles = symbol("sparkles", 10., Weight::Semibold);
                let _ = window;
                div()
                    .id("browser.find.answer")
                    .role(Role::Group)
                    .accessibility_id("browser.find.answer")
                    .aria_label(SharedString::from(answer.text.clone()))
                    .relative()
                    .w(width)
                    .min_h(px(60.))
                    .max_h(px(280.))
                    .pt(px(ANSWER_TOP))
                    // The text view's last line has no line spacing after it.
                    .pb(px(ANSWER_BOTTOM - 3.))
                    .px(px(12.))
                    .rounded(theme::FIND_BAR_RADIUS)
                    .bg(theme.find_bar_fill)
                    .shadow(shadow)
                    .font_family(theme::ui_font_family())
                    .occlude()
                    .child(
                        svg()
                            .path(sparkles.path)
                            .absolute()
                            .left(px(12.))
                            .top(px(12.))
                            .w(sparkles.size.width)
                            .h(sparkles.size.height)
                            .text_color(theme.secondary_text),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(28.))
                            .right(px(12.))
                            .top(px(10.))
                            .h(px(15.))
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme.secondary_text)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(caption),
                    )
                    .child(
                        div()
                            .id("browser.find.answer.text")
                            .max_h(px(280. - ANSWER_TOP - ANSWER_BOTTOM))
                            .overflow_y_scroll()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(color)
                            .child(body),
                    )
                    .into_any_element()
            }
        };
        Some(deferred(anchored().position(point(x, y)).child(content)).with_priority(1).into_any_element())
    }
}

fn mix(from: gpui::Rgba, to: gpui::Rgba, amount: f32) -> gpui::Rgba {
    gpui::Rgba {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: from.a + (to.a - from.a) * amount,
    }
}

/// A page's `<title>`, its spaces collapsed and the common entities read.
fn html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = open + lower[open..].find('>')? + 1;
    let end = start + lower[start..].find("</title")?;
    let title = html[start..end]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—");
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// The window's number among the app's windows (macOS), as the event monitor names it.
fn window_number(window: &Window) -> Option<i64> {
    #[cfg(target_os = "macos")]
    return crate::platform::native_view(window)
        // SAFETY: the view belongs to this live window, on the main thread.
        .map(|view| unsafe { openarc_native::window_number(view) });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What a preview's fetch says it is, as a plain Safari (`BrowserLinkFetch.userAgent`).
const LINK_FETCH_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_completed_previews_share_the_shown_title_and_link() {
        let mut preview = LinkPreview {
            url: "https://example.test/a#section".into(),
            title: Some("Notes".into()),
            phase: PreviewPhase::Loading,
        };
        assert_eq!(preview.share_text(), None);
        preview.phase = PreviewPhase::Ready(LinkSummary {
            title: None,
            headline: "New release".into(),
            points: vec!["Small".into(), "Fast".into()],
        });
        assert_eq!(
            preview.share_text().as_deref(),
            Some("Notes\nNew release\n\n• Small\n• Fast\n\nhttps://example.test/a#section")
        );
        preview.phase = PreviewPhase::Failed;
        assert_eq!(preview.share_text(), None);
    }

    #[test]
    fn holding_shift_previews_any_link_and_shortens_the_wait_on_search_results() {
        let page = "https://example.test/";
        let results = "https://www.google.com/search?q=rust";
        assert_eq!(preview_delay(page, false), None);
        assert_eq!(preview_delay(page, true), Some(Duration::from_millis(300)));
        assert_eq!(preview_delay(results, false), Some(Duration::from_millis(500)));
        assert_eq!(preview_delay(results, true), Some(Duration::from_millis(300)));
    }

    #[test]
    fn previews_rest_on_search_results_and_link_lists() {
        assert!(previews_on_rest("https://www.google.com/search?q=rust"));
        assert!(!previews_on_rest("https://www.google.com/maps"));
        assert!(previews_on_rest("https://news.ycombinator.com/"));
        assert!(previews_on_rest("https://duckduckgo.com/?q=rust"));
        assert!(!previews_on_rest("https://example.com/"));
    }

    #[test]
    fn find_offers_ask_for_questions() {
        assert!(reads_as_question("what is this about"));
        assert!(reads_as_question("price?"));
        assert!(!reads_as_question("lorem"));
        assert!(!reads_as_question("ok?"));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let folder = std::env::temp_dir().join(format!("openarc-max-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let taken = folder.join("Report.pdf");
        std::fs::write(&taken, b"x").unwrap();
        assert_eq!(available_path(&taken), folder.join("Report (1).pdf"));
        assert_eq!(available_path(&folder.join("Free.pdf")), folder.join("Free.pdf"));
        std::fs::remove_dir_all(&folder).ok();
    }
}

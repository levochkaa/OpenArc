//! The bookmarks bar over the page (View ▸ Show Bookmarks Bar, ⇧⌘B), as the Mac app's `BrowserBookmarksBarNSView`:
//! the profile's bar of bookmarks and folders, each its icon and title (at most 220 pt), what does not fit behind
//! the » button, and the star that bookmarks the shown page at the bar's end. A folder opens its panel under it
//! (`BrowserBookmarkFolderPanel`: 280 pt wide, 28 pt rows, a folder's own beside its row), and moving along the bar
//! with one open switches folders, as a menu bar does. Bookmarks and folders drag along the bar and its panels:
//! between two items, or into a folder's middle half, which opens after 0.45 s. Each item has the menu of
//! `BrowserBookmarkInteractions` (open, edit in the bookmark editor, cut, copy, paste, delete, add a page or a
//! folder, manage, hide the bar), the bar and a panel's empty places theirs.

use std::time::{Duration, SystemTime};

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement as _, Pixels, Point, Render, Role, Task, Window, WindowControlArea,
    anchored, deferred, div, point, prelude::*, px, size, svg,
};
use openarc_core::bookmarks::{CoreBookmarkDrop, CoreBookmarkItem, CoreBookmarkSpan, bookmark_drop};

use super::{
    BrowserWindow,
    site_toolbar::BAR_HEIGHT,
    window_drag::{self, BarPress},
};
use crate::clock::Instant;
use crate::{
    bookmarks::{self, display_title},
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
        settings::strings::{t, tf},
        symbols::{Weight, symbol},
        theme::{self, Theme},
        tooltip::{self, TooltipContent},
    },
};

/// The bar's metrics (`BrowserChromeLayout.bookmarksBar…`).
const PADDING: f32 = 6.;
const ITEM_SPACING: f32 = 2.;
const CONTROL_SPACING: f32 = 4.;
const LABEL_SPACING: f32 = 6.;
const ITEM_MAXIMUM_WIDTH: f32 = 220.;
const ITEM_PADDING: f32 = 8.;
const ITEM_RADIUS: f32 = 7.;
const ICON_SIZE: f32 = 13.;
const LABEL_SIZE: f32 = 12.5;
/// A folder's panel (`BrowserBookmarkFolderPanelLayout`).
const PANEL_WIDTH: f32 = 280.;
const PANEL_ROW: f32 = 28.;
const PANEL_PADDING: f32 = 6.;
const PANEL_MAXIMUM_HEIGHT: f32 = 520.;
const PANEL_RADIUS: f32 = 10.;
/// How long a drag rests on a folder before it opens, and the pointer on a panel row before it acts.
const SPRING_DELAY: Duration = Duration::from_millis(450);
const ROW_HOVER_DELAY: Duration = Duration::from_millis(160);
/// How often the bar looks at the bookmarks file for changes made elsewhere.
const CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// An open folder panel: the folder (none for the bar's overflow), the place in it of its first item, its level in
/// the stack and its top left in the window.
pub(super) struct FolderPanel {
    folder: Option<String>,
    base_index: usize,
    level: usize,
    origin: Point<Pixels>,
}

/// The bar's bookmarks as last read, and what the bar and its panels are doing.
#[derive(Default)]
pub(super) struct BookmarksBarState {
    profile: String,
    items: Vec<CoreBookmarkItem>,
    read: Option<Option<SystemTime>>,
    checked: Option<Instant>,
    /// The shown page's address and whether it is bookmarked, read with the file's time.
    bookmarked: Option<(String, Option<SystemTime>, bool)>,
    pub(super) panels: Vec<FolderPanel>,
    /// Where each panel is in the window, as last drawn, and the bar's items.
    panel_bounds: Vec<Bounds<Pixels>>,
    laid_out: Vec<(String, Bounds<Pixels>)>,
    first_overflow: Option<usize>,
    /// Where a dragged bookmark would land now: its drop and the place of the line that shows it.
    drop: Option<(CoreBookmarkDrop, Bounds<Pixels>)>,
    spring: Option<(String, Task<()>)>,
    hover: Option<Task<()>>,
    /// Whether a panel is open, for the window's Escape watch, once it watches.
    escape: Option<std::rc::Rc<std::cell::Cell<bool>>>,
    /// The watch of the keys the window has itself.
    escape_keys: Option<gpui::Subscription>,
}

impl BookmarksBarState {
    /// Reads the bar again at the next look.
    pub(super) fn invalidate(&mut self) {
        self.read = None;
        self.checked = None;
        self.bookmarked = None;
    }

    /// Reads the bookmarks file again when it changed, at most every half second.
    fn refresh(&mut self, profile: &str) {
        if self.profile != profile {
            *self = Self { profile: profile.to_owned(), ..Self::default() };
        }
        if self.checked.is_some_and(|checked| checked.elapsed() < CHECK_INTERVAL) {
            return;
        }
        self.checked = Some(Instant::now());
        let modified = bookmarks::modified(profile);
        if self.read != Some(modified) {
            self.read = Some(modified);
            self.items = bookmarks::bar_items(profile);
        }
    }

    /// Whether `url` is bookmarked anywhere, asked of the file once for each address and change.
    pub(super) fn bookmarked(&mut self, profile: &str, url: &str) -> bool {
        self.refresh(profile);
        let modified = self.read.flatten();
        if let Some((known, at, answer)) = &self.bookmarked
            && known == url
            && *at == modified
        {
            return *answer;
        }
        let answer = bookmarks::store(profile).is_some_and(|store| store.contains_bookmark(url.to_owned()));
        self.bookmarked = Some((url.to_owned(), modified, answer));
        answer
    }

    /// A panel's items: a folder's children, or the bar's overflow.
    fn panel_items(&self, panel: &FolderPanel) -> Option<Vec<CoreBookmarkItem>> {
        match &panel.folder {
            Some(folder) => Some(bookmarks::find(&self.items, folder)?.children.clone()),
            None => Some(self.items.get(self.first_overflow?..)?.to_vec()),
        }
    }
}

/// Numeric ids and the private clipboard tree only make sense within their original profile.
#[derive(Clone)]
struct BookmarkSource {
    profile: String,
    incognito: bool,
}

impl BookmarkSource {
    fn matches(&self, profile: &str, incognito: bool) -> bool {
        self.profile == profile && self.incognito == incognito
    }
}

/// A bookmark or folder being dragged.
#[derive(Clone)]
pub(super) struct DraggedBookmark {
    source: BookmarkSource,
    id: String,
    title: String,
    url: Option<String>,
    width: Pixels,
}

impl Render for DraggedBookmark {
    /// The item as it showed, as AppKit's drag image of the button.
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let _icons = crate::ui::favicons::private_scope(self.source.incognito);
        let theme = Theme::for_window(window);
        item_content(self.url.as_deref(), &self.title, false, &theme)
            .w(self.width)
            .h(BAR_HEIGHT)
            .rounded(px(ITEM_RADIUS))
            .bg(theme.row_hover)
            .opacity(0.8)
    }
}

/// A bookmark's icon and title, and a folder's disclosure in a panel (`BrowserNativeBookmarkButton`).
fn item_content(url: Option<&str>, title: &str, disclosure: bool, theme: &Theme) -> gpui::Div {
    // A bookmark shows its page's own recorded icon, an internal page its symbol, and anything else the globe
    // (`BrowserFaviconNSView`'s globe fallback).
    let own = url.and_then(crate::ui::favicons::icon);
    let icon: AnyElement = match (url, own) {
        (Some(_), Some(image)) => gpui::img(image).size(px(ICON_SIZE)).into_any_element(),
        (Some(url), None) if url.to_ascii_lowercase().starts_with("openarc:") => {
            div().size(px(ICON_SIZE)).child(super::sidebar::page_icon(url, theme)).into_any_element()
        }
        (Some(_), None) => {
            let glyph = symbol("globe", ICON_SIZE, Weight::Regular);
            let scale = (ICON_SIZE / f32::from(glyph.size.width)).min(ICON_SIZE / f32::from(glyph.size.height)).min(1.);
            div()
                .size(px(ICON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(glyph.path)
                        .w(glyph.size.width * scale)
                        .h(glyph.size.height * scale)
                        .text_color(theme.secondary_text),
                )
                .into_any_element()
        }
        (None, _) => {
            let glyph = symbol("folder", ICON_SIZE, Weight::Semibold);
            let scale = (ICON_SIZE / f32::from(glyph.size.width)).min(ICON_SIZE / f32::from(glyph.size.height));
            div()
                .size(px(ICON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(glyph.path)
                        .w(glyph.size.width * scale)
                        .h(glyph.size.height * scale)
                        .text_color(theme.secondary_text),
                )
                .into_any_element()
        }
    };
    let chevron = disclosure.then(|| {
        let glyph = symbol("chevron.right", 10., Weight::Semibold);
        div()
            .absolute()
            .right(px(ITEM_PADDING))
            .top(px(0.))
            .bottom(px(0.))
            .w(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(theme.secondary_text))
    });
    div()
        .relative()
        .child(div().absolute().left(px(ITEM_PADDING)).top((BAR_HEIGHT - px(ICON_SIZE)) / 2.).child(icon))
        .child(
            div()
                .absolute()
                // A label draws its text 2 pt inside its frame.
                .left(px(ITEM_PADDING + ICON_SIZE + LABEL_SPACING + 2.))
                .right(px(ITEM_PADDING + if disclosure { 14. } else { 0. } + 2.))
                .top((BAR_HEIGHT - px(17.)) / 2.)
                .h(px(17.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(LABEL_SIZE))
                .line_height(px(17.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.primary_text)
                .child(title.to_owned()),
        )
        .children(chevron)
}

/// An item's width on the bar: its title, icon and padding, at most 220 pt (`preferredWidth`).
fn preferred_width(title: &str, window: &mut Window) -> f32 {
    let font = gpui::Font { weight: gpui::FontWeight::MEDIUM, ..gpui::font(theme::ui_font_family()) };
    let run = gpui::TextRun {
        len: title.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = f32::from(window.text_system().shape_line(title.to_owned().into(), px(LABEL_SIZE), &[run], None).width);
    (text.ceil() + 6. + ICON_SIZE + LABEL_SPACING + ITEM_PADDING * 2.).min(ITEM_MAXIMUM_WIDTH)
}

/// A copied bookmark or folder, as the Mac app's pasteboard keeps its tree.
#[derive(Clone, Debug)]
struct CopiedBookmark {
    title: String,
    url: Option<String>,
    children: Vec<CopiedBookmark>,
}

impl CopiedBookmark {
    fn of(item: &CoreBookmarkItem) -> Self {
        Self {
            title: item.title.clone(),
            url: item.url_string.clone(),
            children: item.children.iter().map(Self::of).collect(),
        }
    }
}

thread_local! {
    /// The bookmark copied last, with the text it put on the clipboard, so a paste of that text brings its tree.
    static COPIED: std::cell::RefCell<Option<(BookmarkSource, CopiedBookmark, String)>> = const { std::cell::RefCell::new(None) };
}

/// What a paste would bring: the copied tree while the clipboard still holds its text, else a web address there.
fn clipboard_bookmark(cx: &gpui::App, profile: &str, incognito: bool) -> Option<CopiedBookmark> {
    let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
    let cached = COPIED.with(|copied| {
        let value = copied.borrow();
        let (source, tree, written) = value.as_ref()?;
        (source.matches(profile, incognito) && written == &text).then(|| tree.clone())
    });
    if cached.is_some() {
        return cached;
    }
    let text = text.trim();
    let scheme = text.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase()).unwrap_or_default();
    (["http", "https", "file", "openarc"].contains(&scheme.as_str()) && !text.contains(char::is_whitespace))
        .then(|| CopiedBookmark { title: String::new(), url: Some(text.to_owned()), children: Vec::new() })
}

/// Puts a copy of `copied` into a folder at `index` (or its end), folders with their contents.
fn insert_copy(
    store: &openarc_core::bookmarks::CoreBookmarkStore,
    copied: &CopiedBookmark,
    folder: Option<String>,
    index: Option<i64>,
) -> bool {
    match &copied.url {
        Some(url) => store.insert_bookmark(copied.title.clone(), url.clone(), folder, index).is_some(),
        None => {
            let Some(id) = store.insert_folder(copied.title.clone(), folder, index) else { return false };
            copied.children.iter().all(|child| insert_copy(store, child, Some(id.clone()), None))
        }
    }
}

#[derive(Clone, Copy)]
enum MenuChoice {
    OpenAll,
    OpenNewTab,
    OpenSmallWindow,
    OpenSplitView,
    OpenIncognito,
    Edit,
    Cut,
    Copy,
    Paste,
    Delete,
    AddPage,
    AddFolder,
    Manage,
    HideBar,
    None,
}

impl BrowserWindow {
    pub(crate) fn bookmark_profile(&self) -> &str {
        self.session.window_profile()
    }

    fn bookmark_source(&self) -> BookmarkSource {
        BookmarkSource { profile: self.session.window_profile().to_owned(), incognito: self.is_incognito() }
    }

    /// The bar along `left`..`left + width` under the toolbar, or nothing once it has faded out.
    pub(super) fn render_bookmarks_bar(
        &mut self,
        left: Pixels,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.shows_bookmarks_bar();
        let opacity = self.bookmarks_bar_opacity(shown, window);
        if !shown && opacity == 0. {
            self.bars.bookmarks_bar.panels.clear();
            return None;
        }
        self.bars.bookmarks_bar.refresh(self.session.window_profile());
        let top = self.bookmarks_bar_top();
        let control = f32::from(theme::CHROME_BUTTON_SIZE);
        let star_x = (f32::from(width) - PADDING - control).max(0.);
        let available = (star_x - CONTROL_SPACING * 2.).max(0.);
        let items = self.bars.bookmarks_bar.items.clone();
        let titles: Vec<String> = items.iter().map(display_title).collect();
        let widths: Vec<f32> = titles.iter().map(|title| preferred_width(title, window)).collect();
        let total = PADDING * 2. + widths.iter().sum::<f32>() + ITEM_SPACING * widths.len().saturating_sub(1) as f32;
        let overflows = total > available;
        let chevron_x = (star_x - CONTROL_SPACING - control).max(0.);
        let bar_width = if overflows { (chevron_x - CONTROL_SPACING).max(0.) } else { available };
        let mut x = PADDING;
        let mut first_overflow = None;
        let mut laid_out = Vec::new();
        for (index, item) in items.iter().enumerate() {
            if first_overflow.is_none() && overflows && x + widths[index] > bar_width - PADDING {
                first_overflow = Some(index);
            }
            if first_overflow.is_some() {
                continue;
            }
            laid_out
                .push((item.id.clone(), Bounds::new(point(left + px(x), top), size(px(widths[index]), BAR_HEIGHT))));
            x += widths[index] + ITEM_SPACING;
        }
        self.bars.bookmarks_bar.first_overflow = first_overflow;
        self.bars.bookmarks_bar.laid_out = laid_out.clone();
        let open_folder = self.bars.bookmarks_bar.panels.first().map(|panel| panel.folder.clone());
        let buttons: Vec<AnyElement> = laid_out
            .iter()
            .zip(&items)
            .map(|((id, bounds), item)| {
                let title = display_title(item);
                let selected = open_folder.as_ref() == Some(&Some(id.clone()));
                self.bookmark_item(item, title, bounds.origin.x - left, bounds.size.width, selected, None, theme, cx)
            })
            .collect();
        let style =
            ButtonStyle { corner_radius: px(ITEM_RADIUS), symbol_size: ICON_SIZE, ..ButtonStyle::chrome(theme) };
        let page = self.session.shown_tab().map(|tab| tab.url().to_owned()).filter(|url| !url.is_empty());
        let bookmarked =
            page.as_deref().is_some_and(|url| self.bars.bookmarks_bar.bookmarked(self.session.window_profile(), url));
        let star_title =
            t(if bookmarked { "browser.bookmarks.remove_current_page" } else { "browser.bookmarks.add_current_page" });
        let star_tip =
            self.button_tooltip("browser.bookmarks.toggle-current", TooltipContent::new(star_title.clone()), cx);
        let star = chrome_button_hovered(
            "browser.bookmarks.toggle-current",
            if bookmarked { "star.fill" } else { "star" },
            if bookmarked { ButtonStyle { foreground: theme.primary_text, ..style } } else { style },
            PressEffect::Compress,
            page.is_some(),
            theme,
            window,
            cx,
            star_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.bookmarks.toggle-current".into()))
        .role(Role::Button)
        .accessibility_id("browser.bookmarks.toggle-current")
        .aria_label(star_title)
        .absolute()
        .left(px(star_x))
        .top(px(0.))
        .opacity(if page.is_some() { 1. } else { 0.42 })
        .when(page.is_some(), |star| {
            star.on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.toggle_bookmark(&super::site_toolbar::ToggleBookmark, window, cx);
            }))
        });
        let more = overflows.then(|| {
            let title = t("browser.bookmarks.more_items");
            let tip = self.button_tooltip("browser.bookmarks.more", TooltipContent::new(title.clone()), cx);
            chrome_button_hovered(
                "browser.bookmarks.more",
                "chevron.right.2",
                style,
                PressEffect::Compress,
                true,
                theme,
                window,
                cx,
                tip,
            )
            .child(tooltip::anchor(&self.tooltips.anchors, "browser.bookmarks.more".into()))
            .role(Role::Button)
            .accessibility_id("browser.bookmarks.more")
            .aria_label(title)
            .absolute()
            .left(px(chevron_x))
            .top(px(0.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_overflow(left + px(chevron_x), top, cx);
            }))
        });
        let indicator = self.bars.bookmarks_bar.drop.as_ref().and_then(|(drop, line)| match drop {
            CoreBookmarkDrop::Between { folder_id: None, .. } if line.size.height > line.size.width => Some(
                div()
                    .absolute()
                    .left(line.origin.x - left)
                    .top(line.origin.y - top)
                    .w(line.size.width)
                    .h(line.size.height)
                    .bg(theme.sidebar_drop_indicator),
            ),
            _ => None,
        });
        let spans: Vec<CoreBookmarkSpan> = laid_out
            .iter()
            .zip(&items)
            .map(|((_, bounds), item)| CoreBookmarkSpan {
                id: item.id.clone(),
                is_folder: item.is_folder,
                start: f32::from(bounds.origin.x) as f64,
                end: f32::from(bounds.right()) as f64,
            })
            .collect();
        let bar_bounds = Bounds::new(point(left, top), size(px(bar_width), BAR_HEIGHT));
        Some(
            div()
                .id("browser.bookmarks.bar")
                .accessibility_id("browser.bookmarks.bar")
                .role(Role::Group)
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(BAR_HEIGHT)
                .overflow_hidden()
                .opacity(opacity)
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.show_bookmark_menu(None, None, None, event.position, window, cx);
                    }),
                )
                // Windows would open its own menu for the window here.
                .on_mouse_up(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedBookmark>, _, cx| {
                    let position = event.event.position;
                    if !bar_bounds.contains(&position) {
                        if this.bars.bookmarks_bar.drop.as_ref().is_some_and(|(drop, _)| bar_drop(drop)) {
                            this.bars.bookmarks_bar.drop = None;
                            this.bars.bookmarks_bar.spring = None;
                            cx.notify();
                        }
                        return;
                    }
                    let drag = event.drag(cx);
                    if !this.accepts_bookmark_drag(drag) {
                        return;
                    }
                    let dragged = drag.id.clone();
                    let drop = bookmark_drop(f32::from(position.x) as f64, spans.clone(), None, 0);
                    this.update_bookmark_drop(&dragged, drop, None, cx);
                }))
                .on_drop(cx.listener(|this, dragged: &DraggedBookmark, window, cx| {
                    cx.stop_propagation();
                    this.perform_bookmark_drop(dragged, window, cx);
                }))
                // The bar's empty places move the window, as AppKit's bar view does.
                .child(window_drag::area(BarPress::Drag))
                .children(buttons)
                .children(more)
                .child(star)
                .children(indicator)
                .into_any_element(),
        )
    }

    /// One item of the bar or of a panel: a press opens its page or its folder, the pointer resting on it with a
    /// panel open opens its folder, it drags, and it has its menu.
    #[allow(clippy::too_many_arguments)]
    fn bookmark_item(
        &self,
        item: &CoreBookmarkItem,
        title: String,
        x: Pixels,
        width: Pixels,
        selected: bool,
        panel: Option<(usize, Pixels)>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = item.id.clone();
        let url = item.url_string.clone();
        let folder = item.is_folder;
        let dragged = DraggedBookmark {
            source: self.bookmark_source(),
            id: id.clone(),
            title: title.clone(),
            url: url.clone(),
            width,
        };
        let caption = url
            .as_deref()
            .and_then(openarc_core::import::foundation::url_host)
            .map(|host| openarc_core::web::display::host_display_string(host));
        let tip_id: gpui::SharedString = format!("browser.bookmarks.item.{id}").into();
        let tip = self.button_tooltip(
            tip_id.clone(),
            TooltipContent { caption: caption.map(Into::into), ..TooltipContent::new(title.clone()) },
            cx,
        );
        let (top, level) = match panel {
            Some((level, y)) => (y, Some(level)),
            None => (px(0.), None),
        };
        let hover_item = item.clone();
        let click_item = item.clone();
        let menu_item = item.clone();
        item_content(url.as_deref(), &title, folder && level.is_some(), theme)
            .id(tip_id.clone())
            .role(Role::Button)
            .accessibility_id(tip_id.clone())
            .aria_label(title.clone())
            .absolute()
            .left(x)
            .top(top)
            .w(width)
            .h(px(PANEL_ROW))
            .rounded(px(ITEM_RADIUS))
            .when(selected, |item| item.bg(theme.row_hover))
            .hover(|item| item.bg(theme.row_hover))
            .child(tooltip::anchor(&self.tooltips.anchors, tip_id))
            .on_hover({
                // The tooltip updates the window itself: it runs outside the window's own update.
                let browser = cx.entity().downgrade();
                move |hovered: &bool, window, cx| {
                    tip(hovered, window, cx);
                    browser.update(cx, |this, cx| this.hover_bookmark_item(&hover_item, *hovered, level, cx)).ok();
                }
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.press_bookmark_item(&click_item, level, event.modifiers(), window, cx);
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_bookmark_menu(Some(menu_item.clone()), None, None, event.position, window, cx);
                }),
            )
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .into_any_element()
    }

    fn press_bookmark_item(
        &mut self,
        item: &CoreBookmarkItem,
        level: Option<usize>,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item.is_folder {
            match level {
                None if self
                    .bars
                    .bookmarks_bar
                    .panels
                    .first()
                    .is_some_and(|panel| panel.folder.as_deref() == Some(&item.id)) =>
                {
                    self.close_bookmark_panels(0, cx)
                }
                None => self.open_bar_folder(&item.id, cx),
                Some(level) => self.open_nested_folder(&item.id, level, cx),
            }
            return;
        }
        let Some(url) = item.url_string.clone() else { return };
        self.close_bookmark_panels(0, cx);
        self.open_bookmark(&url, modifiers, window, cx);
    }

    /// A bookmark's page: with ⌘ (Ctrl on Windows and Linux) in a new tab (shown with ⇧ too), else in the shown tab, or a new one without one
    /// (`openBookmark(urlString:modifiers:)`).
    fn open_bookmark(&mut self, url: &str, modifiers: gpui::Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if modifiers.secondary(cx) {
            if modifiers.shift {
                self.session.open_tab(url);
            } else {
                let tab = self.session.open_background_tab(url);
                self.load_page(&tab, true, window, cx);
            }
        } else if let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            self.session.set_url(&tab, url);
            if let Some(live) = self.pages.get(&tab) {
                self.engine.load(live.page, url);
            }
        } else {
            self.session.open_tab(url);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    fn hover_bookmark_item(
        &mut self,
        item: &CoreBookmarkItem,
        hovered: bool,
        level: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        match level {
            // Moving along the bar with a folder open switches folders, as a menu bar does.
            None => {
                if hovered && item.is_folder && !self.bars.bookmarks_bar.panels.is_empty() {
                    self.open_bar_folder(&item.id, cx);
                }
            }
            // A row the pointer rests on opens its folder, or closes the panels after its own.
            Some(level) => {
                self.bars.bookmarks_bar.hover = None;
                if !hovered {
                    return;
                }
                let item = item.clone();
                self.bars.bookmarks_bar.hover = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(ROW_HOVER_DELAY).await;
                    this.update(cx, |this, cx| {
                        if item.is_folder {
                            this.open_nested_folder(&item.id, level, cx);
                        } else {
                            this.close_bookmark_panels(level + 1, cx);
                        }
                    })
                    .ok();
                }));
            }
        }
    }

    /// A folder of the bar opens its panel under its button.
    fn open_bar_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let state = &mut self.bars.bookmarks_bar;
        if state.panels.first().is_some_and(|panel| panel.folder.as_deref() == Some(id)) {
            return;
        }
        let Some((_, anchor)) = state.laid_out.iter().find(|(item, _)| item == id).cloned() else { return };
        state.panels.clear();
        state.panels.push(FolderPanel {
            folder: Some(id.to_owned()),
            base_index: 0,
            level: 0,
            origin: point(anchor.origin.x, anchor.bottom() + px(4.)),
        });
        cx.notify();
    }

    /// The » button: what does not fit, in a panel under it.
    fn toggle_overflow(&mut self, x: Pixels, top: Pixels, cx: &mut Context<Self>) {
        let state = &mut self.bars.bookmarks_bar;
        if !state.panels.is_empty() {
            state.panels.clear();
            cx.notify();
            return;
        }
        let Some(first) = state.first_overflow else { return };
        state.panels.push(FolderPanel {
            folder: None,
            base_index: first,
            level: 0,
            origin: point(x, top + BAR_HEIGHT + px(4.)),
        });
        cx.notify();
    }

    /// A folder in a panel opens its own beside its row, on the side there is room.
    fn open_nested_folder(&mut self, id: &str, level: usize, cx: &mut Context<Self>) {
        let state = &mut self.bars.bookmarks_bar;
        if state.panels.get(level + 1).is_some_and(|panel| panel.folder.as_deref() == Some(id)) {
            return;
        }
        let Some(panel) = state.panels.get(level) else { return };
        let Some(items) = state.panel_items(panel) else { return };
        let Some(row) = items.iter().position(|item| item.id == id) else { return };
        let row_top = panel.origin.y + px(PANEL_PADDING + row as f32 * PANEL_ROW);
        let row_right = panel.origin.x + px(PANEL_WIDTH - PANEL_PADDING);
        state.panels.truncate(level + 1);
        state.panels.push(FolderPanel {
            folder: Some(id.to_owned()),
            base_index: 0,
            level: level + 1,
            origin: point(row_right + px(4.), row_top - px(6.)),
        });
        cx.notify();
    }

    /// Escape closes the last panel, on the Mac also while the page has the keys, as AppKit's panels watch the app's
    /// keys (`startDismissMonitors`); elsewhere the page passes its Escape on to Exit (`window/exit.rs`). The window
    /// watches them once, and this keeps whether a panel is open up to date.
    fn watch_panel_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = !self.bars.bookmarks_bar.panels.is_empty();
        if let Some(watched) = &self.bars.bookmarks_bar.escape {
            watched.set(open);
            return;
        }
        let watched = std::rc::Rc::new(std::cell::Cell::new(open));
        self.bars.bookmarks_bar.escape = Some(watched.clone());
        let (own, bar, open) = (window.window_handle().window_id(), cx.entity().downgrade(), watched.clone());
        self.bars.bookmarks_bar.escape_keys = Some(cx.intercept_keystrokes(move |event, target, cx| {
            let target = target.window_handle().window_id();
            if open.get() && super::popup_escape(&event.keystroke, target, own, own) {
                bar.update(cx, |this, cx| this.close_last_bookmark_panel(cx)).ok();
                cx.stop_propagation();
            }
        }));
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(window) {
            let (sender, receiver) = async_channel::unbounded::<()>();
            // SAFETY: the window's own view, on the main thread.
            unsafe {
                openarc_native::bookmarks::watch_escape(view, move || {
                    let open = watched.get();
                    if open {
                        sender.try_send(()).ok();
                    }
                    open
                })
            };
            cx.spawn_in(window, async move |this, cx| {
                while receiver.recv().await.is_ok() {
                    let closed = this.update(cx, |this, cx| this.close_last_bookmark_panel(cx));
                    if closed.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = watched;
    }

    /// Closes the panel opened last; false when none shows.
    pub(super) fn close_last_bookmark_panel(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(last) = self.bars.bookmarks_bar.panels.len().checked_sub(1) else { return false };
        self.close_bookmark_panels(last, cx);
        true
    }

    pub(super) fn shows_bookmark_panel(&self) -> bool {
        !self.bars.bookmarks_bar.panels.is_empty()
    }

    pub(super) fn close_bookmark_panels(&mut self, from: usize, cx: &mut Context<Self>) {
        let state = &mut self.bars.bookmarks_bar;
        if state.panels.len() > from {
            state.panels.truncate(from);
            state.hover = None;
            cx.notify();
        }
    }

    /// The open folder panels over the page, each where it opened, kept inside the window.
    pub(super) fn render_bookmark_panels(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.watch_panel_escape(window, cx);
        if self.bars.bookmarks_bar.panels.is_empty() {
            self.bars.bookmarks_bar.panel_bounds.clear();
            return None;
        }
        let viewport = window.viewport_size();
        let mut cards = Vec::new();
        let mut bounds_list = Vec::new();
        let mut gone = None;
        for index in 0..self.bars.bookmarks_bar.panels.len() {
            let panel = &self.bars.bookmarks_bar.panels[index];
            let Some(items) = self.bars.bookmarks_bar.panel_items(panel) else {
                gone = Some(index);
                break;
            };
            let (folder, base_index, level, origin) =
                (panel.folder.clone(), panel.base_index, panel.level, panel.origin);
            let content = PANEL_PADDING * 2. + items.len().max(1) as f32 * PANEL_ROW;
            let height = content.min(PANEL_MAXIMUM_HEIGHT);
            // Kept 8 pt inside the window; a nested panel that does not fit on the right goes to the left of its row.
            let mut x = origin.x;
            if level > 0 && x + px(PANEL_WIDTH) > viewport.width {
                x = origin.x - px(PANEL_WIDTH * 2. + 4.);
            }
            let x = x.min(viewport.width - px(PANEL_WIDTH + 8.)).max(px(8.));
            let y = origin.y.min(viewport.height - px(height + 8.)).max(px(8.));
            let bounds = Bounds::new(point(x, y), size(px(PANEL_WIDTH), px(height)));
            bounds_list.push(bounds);
            let open_child = self.bars.bookmarks_bar.panels.get(index + 1).and_then(|panel| panel.folder.clone());
            let rows: Vec<AnyElement> = items
                .iter()
                .enumerate()
                .map(|(row, item)| {
                    let selected = open_child.as_deref() == Some(&item.id);
                    self.bookmark_item(
                        item,
                        display_title(item),
                        px(PANEL_PADDING),
                        px(PANEL_WIDTH - PANEL_PADDING * 2.),
                        selected,
                        Some((level, px(PANEL_PADDING + row as f32 * PANEL_ROW))),
                        theme,
                        cx,
                    )
                })
                .collect();
            let empty = items.is_empty().then(|| {
                div()
                    .absolute()
                    .left(px(PANEL_PADDING + 12.))
                    .top(px(PANEL_PADDING + 5.))
                    .text_size(px(LABEL_SIZE))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.secondary_text)
                    .child(t("browser.bookmarks.empty_folder"))
            });
            let indicator = self.bars.bookmarks_bar.drop.as_ref().and_then(|(drop, line)| match drop {
                CoreBookmarkDrop::Between { folder_id, .. }
                    if *folder_id == folder && line.size.width > line.size.height =>
                {
                    Some(
                        div()
                            .absolute()
                            .left(line.origin.x - x)
                            .top(line.origin.y - y)
                            .w(line.size.width)
                            .h(px(2.))
                            .bg(theme.sidebar_drop_indicator),
                    )
                }
                _ => None,
            });
            let spans: Vec<CoreBookmarkSpan> = items
                .iter()
                .enumerate()
                .map(|(row, item)| CoreBookmarkSpan {
                    id: item.id.clone(),
                    is_folder: item.is_folder,
                    start: f32::from(y + px(PANEL_PADDING + row as f32 * PANEL_ROW)) as f64,
                    end: f32::from(y + px(PANEL_PADDING + (row + 1) as f32 * PANEL_ROW)) as f64,
                })
                .collect();
            let drop_folder = folder.clone();
            let menu_folder = folder.clone();
            let menu_index = (base_index + items.len()) as i64;
            cards.push(
                div()
                    .id(gpui::SharedString::from(format!("browser.bookmarks.panel.{level}")))
                    .occlude()
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(px(PANEL_WIDTH))
                    .h(px(height))
                    .rounded(px(PANEL_RADIUS))
                    .bg(theme.command_bar_panel_tint)
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.3),
                        offset: point(px(0.), px(8.)),
                        blur_radius: px(14.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .overflow_y_scroll()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_bookmark_menu(
                                None,
                                menu_folder.clone(),
                                Some(menu_index),
                                event.position,
                                window,
                                cx,
                            );
                        }),
                    )
                    .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedBookmark>, _, cx| {
                        let position = event.event.position;
                        if !bounds.contains(&position) {
                            return;
                        }
                        let drag = event.drag(cx);
                        if !this.accepts_bookmark_drag(drag) {
                            return;
                        }
                        let dragged = drag.id.clone();
                        let drop = bookmark_drop(
                            f32::from(position.y) as f64,
                            spans.clone(),
                            drop_folder.clone(),
                            base_index as i64,
                        );
                        this.update_bookmark_drop(&dragged, drop, Some((level, bounds)), cx);
                    }))
                    .on_drop(cx.listener(|this, dragged: &DraggedBookmark, window, cx| {
                        cx.stop_propagation();
                        this.perform_bookmark_drop(dragged, window, cx);
                    }))
                    .child(div().relative().w_full().h(px(content)).children(rows).children(empty).children(indicator))
                    .child(crate::platform::over_pages::marker_rounded(px(PANEL_RADIUS)))
                    .into_any_element(),
            );
        }
        if let Some(gone) = gone {
            self.bars.bookmarks_bar.panels.truncate(gone);
        }
        self.bars.bookmarks_bar.panel_bounds = bounds_list.clone();
        // A press anywhere but on a panel or the bar's items closes them, as the Mac app's event monitors do.
        let bar_items: Vec<Bounds<Pixels>> =
            self.bars.bookmarks_bar.laid_out.iter().map(|(_, bounds)| *bounds).collect();
        let browser = cx.entity().downgrade();
        let watch = gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let browser = browser.clone();
                let panels = bounds_list.clone();
                let bar_items = bar_items.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, _, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let inside = panels.iter().chain(&bar_items).any(|bounds| bounds.contains(&event.position));
                    if !inside {
                        browser.update(cx, |this, cx| this.close_bookmark_panels(0, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full();
        Some(
            deferred(
                anchored()
                    .position(point(px(0.), px(0.)))
                    .child(div().w(viewport.width).h(viewport.height).child(watch).children(cards)),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// Notes where a dragged bookmark would land, and opens a folder it rests on in its middle for 0.45 s.
    fn update_bookmark_drop(
        &mut self,
        dragged: &str,
        drop: CoreBookmarkDrop,
        panel: Option<(usize, Bounds<Pixels>)>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.bars.bookmarks_bar;
        // A folder can't go into itself or its own folders.
        let moving = bookmarks::find(&state.items, dragged).cloned();
        let into_self = |folder: &str| {
            moving.as_ref().is_some_and(|moving| bookmarks::find(std::slice::from_ref(moving), folder).is_some())
        };
        let allowed = match &drop {
            CoreBookmarkDrop::Into { folder_id } => !into_self(folder_id),
            CoreBookmarkDrop::Between { folder_id, .. } => folder_id.as_deref().is_none_or(|folder| !into_self(folder)),
        };
        if !allowed {
            if state.drop.take().is_some() {
                state.spring = None;
                cx.notify();
            }
            return;
        }
        let line = match (&drop, panel) {
            (CoreBookmarkDrop::Between { index, .. }, None) => {
                let visible = &state.laid_out;
                let index = *index as usize;
                let edge = match visible.get(index) {
                    Some((_, bounds)) => bounds.origin.x - px(1.),
                    None => visible.last().map_or(px(PADDING), |(_, bounds)| bounds.right() + px(1.)),
                };
                let top = visible.first().map_or(px(0.), |(_, bounds)| bounds.origin.y);
                Bounds::new(point(edge - px(1.), top + px(5.)), size(px(2.), BAR_HEIGHT - px(10.)))
            }
            (CoreBookmarkDrop::Between { index, .. }, Some((level, bounds))) => {
                let base = state.panels.get(level).map_or(0, |panel| panel.base_index) as i64;
                let y = bounds.origin.y + px(PANEL_PADDING + (*index - base) as f32 * PANEL_ROW - 1.);
                Bounds::new(
                    point(bounds.origin.x + px(PANEL_PADDING + 4.), y),
                    size(px(PANEL_WIDTH - PANEL_PADDING * 2. - 8.), px(2.)),
                )
            }
            (CoreBookmarkDrop::Into { .. }, _) => Bounds::default(),
        };
        let springing = match &drop {
            CoreBookmarkDrop::Into { folder_id } => Some(folder_id.clone()),
            CoreBookmarkDrop::Between { .. } => None,
        };
        if state.spring.as_ref().map(|(folder, _)| folder) != springing.as_ref() {
            state.spring = springing.map(|folder| {
                let opening = folder.clone();
                let level = panel.map(|(level, _)| level);
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SPRING_DELAY).await;
                    this.update(cx, |this, cx| match level {
                        None => this.open_bar_folder(&opening, cx),
                        Some(level) => this.open_nested_folder(&opening, level, cx),
                    })
                    .ok();
                });
                (folder, task)
            });
        }
        if state.drop.as_ref().map(|(known, line)| (known, *line)) != Some((&drop, line)) {
            state.drop = Some((drop, line));
            cx.notify();
        }
    }

    // Numeric bookmark ids are local to a profile. A drop in another window must not move an unrelated row.
    fn accepts_bookmark_drag(&self, dragged: &DraggedBookmark) -> bool {
        dragged.source.matches(self.session.window_profile(), self.is_incognito())
    }

    /// A dragged bookmark let go: it moves to where the line showed, or into the folder.
    fn perform_bookmark_drop(&mut self, dragged: &DraggedBookmark, _: &mut Window, cx: &mut Context<Self>) {
        let allowed = self.accepts_bookmark_drag(dragged);
        let state = &mut self.bars.bookmarks_bar;
        state.spring = None;
        if !allowed {
            state.drop = None;
            return;
        }
        let Some((drop, _)) = state.drop.take() else { return };
        let (folder, index) = match drop {
            CoreBookmarkDrop::Between { folder_id, index } => (folder_id, index),
            CoreBookmarkDrop::Into { folder_id } => {
                let count = bookmarks::find(&state.items, &folder_id).map_or(0, |folder| folder.children.len());
                (Some(folder_id), count as i64)
            }
        };
        if let Some(store) = bookmarks::store(self.session.window_profile()) {
            store.move_bookmark_to(dragged.id.clone(), folder, index);
        }
        state.invalidate();
        cx.notify();
    }

    /// An item's menu, or the bar's or a panel's (`itemMenu`, `containerMenu`), item for item as the Mac app's.
    fn show_bookmark_menu(
        &mut self,
        item: Option<CoreBookmarkItem>,
        folder: Option<String>,
        index: Option<i64>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::{MenuItem, modifiers};
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let tree = self.bars.bookmarks_bar.items.clone();
        let can_paste = clipboard_bookmark(cx, self.session.window_profile(), self.is_incognito()).is_some();
        let mut items: Vec<(MenuItem, MenuChoice)> = Vec::new();
        // Where a paste and an added page go: inside a folder, or right after a bookmark.
        let (place_folder, place_index) = match &item {
            Some(item) if item.is_folder => (Some(item.id.clone()), None),
            Some(item) => match bookmarks::parent_folder(&tree, &item.id) {
                Some(parent) => {
                    let siblings = match &parent {
                        Some(parent) => {
                            bookmarks::find(&tree, parent).map(|folder| folder.children.clone()).unwrap_or_default()
                        }
                        None => tree.clone(),
                    };
                    let index = siblings.iter().position(|sibling| sibling.id == item.id).map(|index| index as i64 + 1);
                    (parent, index)
                }
                None => (None, None),
            },
            None => (folder, index),
        };
        if let Some(item) = &item {
            if item.is_folder {
                let count = bookmarks::addresses(item).len();
                items.push((
                    MenuItem::new(tf("browser.bookmarks.open_all_action", &[&count.to_string()]), count > 0),
                    MenuChoice::OpenAll,
                ));
            } else {
                items.extend([
                    (MenuItem::new(t("browser.bookmarks.open_new_tab"), true), MenuChoice::OpenNewTab),
                    (MenuItem::new(t("browser.bookmarks.open_little_window"), true), MenuChoice::OpenSmallWindow),
                    (MenuItem::new(t("browser.bookmarks.open_split_view"), true), MenuChoice::OpenSplitView),
                    (MenuItem::new(t("browser.bookmarks.open_incognito"), true), MenuChoice::OpenIncognito),
                ]);
            }
            items.push((MenuItem::separator(), MenuChoice::None));
            items.push((
                MenuItem::new(
                    t(if item.is_folder { "browser.bookmarks.rename_action" } else { "browser.bookmarks.edit_action" }),
                    true,
                ),
                MenuChoice::Edit,
            ));
            items.push((MenuItem::separator(), MenuChoice::None));
            items.push((MenuItem::new(t("browser.bookmarks.cut"), true), MenuChoice::Cut));
            items.push((MenuItem::new(t("browser.bookmarks.copy"), true), MenuChoice::Copy));
            items.push((MenuItem::new(t("browser.bookmarks.paste"), can_paste), MenuChoice::Paste));
            items.push((MenuItem::new(t("browser.bookmarks.delete_action"), true), MenuChoice::Delete));
        } else {
            items.push((MenuItem::new(t("browser.bookmarks.paste"), can_paste), MenuChoice::Paste));
        }
        items.push((MenuItem::separator(), MenuChoice::None));
        items.push((MenuItem::new(t("browser.bookmarks.add_page_action"), true), MenuChoice::AddPage));
        items.push((MenuItem::new(t("browser.bookmarks.add_folder_action"), true), MenuChoice::AddFolder));
        items.push((MenuItem::separator(), MenuChoice::None));
        items.push((MenuItem::new(t("browser.bookmarks.manage_action"), true), MenuChoice::Manage));
        items.push((
            MenuItem::new(t("browser.bookmarks.hide_bar_action"), true)
                .shortcut("b", modifiers::COMMAND | modifiers::SHIFT),
            MenuChoice::HideBar,
        ));
        let page = self.session.shown_tab().map(|tab| (tab.display_title(), tab.url().to_owned())).unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            let edited = match (choice, &item) {
                (MenuChoice::Edit, Some(item)) => {
                    let parent = bookmarks::parent_folder(&tree, &item.id).flatten();
                    edit_bookmark(
                        cx,
                        &tree,
                        t(if item.is_folder {
                            "browser.bookmarks.rename_folder_title"
                        } else {
                            "browser.bookmarks.edit_title"
                        }),
                        &display_title(item),
                        item.url_string.as_deref(),
                        parent.as_deref(),
                        item.is_folder.then_some(item.id.as_str()),
                    )
                    .await
                }
                (MenuChoice::AddPage, _) => {
                    edit_bookmark(
                        cx,
                        &tree,
                        t("browser.bookmarks.add_page_title"),
                        &page.0,
                        Some(&page.1),
                        place_folder.as_deref(),
                        None,
                    )
                    .await
                }
                (MenuChoice::AddFolder, _) => {
                    edit_bookmark(
                        cx,
                        &tree,
                        t("browser.bookmarks.new_folder_prompt.title"),
                        &t("browser.bookmarks.untitled_folder"),
                        None,
                        place_folder.as_deref(),
                        None,
                    )
                    .await
                }
                _ => None,
            };
            this.update_in(cx, |this, window, cx| {
                this.apply_bookmark_choice(choice, item.as_ref(), place_folder, place_index, edited, window, cx);
            })
            .ok();
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_bookmark_choice(
        &mut self,
        choice: MenuChoice,
        item: Option<&CoreBookmarkItem>,
        place_folder: Option<String>,
        place_index: Option<i64>,
        edited: Option<(String, String, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = bookmarks::store(self.session.window_profile()) else { return };
        let url = item.and_then(|item| item.url_string.clone());
        match choice {
            MenuChoice::OpenAll => {
                self.close_bookmark_panels(0, cx);
                for url in item.map(bookmarks::addresses).unwrap_or_default() {
                    self.session.open_tab(&url);
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            MenuChoice::OpenNewTab => {
                self.close_bookmark_panels(0, cx);
                if let Some(url) = url {
                    self.session.open_tab(&url);
                    self.show_current_tab(window, cx);
                    self.schedule_save(cx);
                }
            }
            MenuChoice::OpenSmallWindow => {
                self.close_bookmark_panels(0, cx);
                crate::ui::small_window::open_from(url, self.small_window_source(cx.entity_id()), cx);
            }
            MenuChoice::OpenSplitView => {
                self.close_bookmark_panels(0, cx);
                if let (Some(url), Some(anchor)) = (url, self.session.shown_tab().map(|tab| tab.id().to_owned())) {
                    let opened = self.session.open_tab(&url);
                    self.session.open_in_split(&opened, &anchor);
                    self.show_current_tab(window, cx);
                    self.schedule_save(cx);
                }
            }
            MenuChoice::OpenIncognito => {
                self.close_bookmark_panels(0, cx);
                if let Some(url) = url {
                    super::windows::new_incognito_window_at(&url, cx);
                }
            }
            MenuChoice::Edit => {
                let (Some(item), Some((name, address, folder))) = (item, edited) else { return };
                let parent = bookmarks::parent_folder(&self.bars.bookmarks_bar.items, &item.id).flatten();
                if !name.is_empty() && name != display_title(item) {
                    store.rename_bookmark(item.id.clone(), name);
                }
                if item.url_string.is_some()
                    && let Some(address) = normalized_address(&address)
                    && Some(&address) != item.url_string.as_ref()
                {
                    store.update_bookmark_address(item.id.clone(), address);
                }
                if folder != parent {
                    store.move_bookmark(item.id.clone(), folder);
                }
            }
            MenuChoice::Cut | MenuChoice::Copy => {
                let Some(item) = item else { return };
                let copied = CopiedBookmark::of(item);
                let text = item.url_string.clone().unwrap_or_else(|| display_title(item));
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                COPIED.with(|slot| *slot.borrow_mut() = Some((self.bookmark_source(), copied, text)));
                if matches!(choice, MenuChoice::Cut)
                    && store.delete_bookmark(item.id.clone())
                    && item.url_string.is_some()
                {
                    self.show_page_tool_note(t("browser.toast.bookmark_removed"), cx);
                }
            }
            MenuChoice::Paste => {
                if let Some(copied) = clipboard_bookmark(cx, self.session.window_profile(), self.is_incognito()) {
                    insert_copy(&store, &copied, place_folder, place_index);
                }
            }
            MenuChoice::Delete => {
                if let Some(item) = item
                    && store.delete_bookmark(item.id.clone())
                    && item.url_string.is_some()
                {
                    self.show_page_tool_note(t("browser.toast.bookmark_removed"), cx);
                }
            }
            MenuChoice::AddPage => {
                let Some((name, address, folder)) = edited else { return };
                let Some(address) = normalized_address(&address) else { return };
                let index = if folder == place_folder { place_index } else { None };
                if store.insert_bookmark(name, address, folder, index).is_some() {
                    self.show_page_tool_note(t("browser.toast.bookmark_added"), cx);
                }
            }
            MenuChoice::AddFolder => {
                let Some((name, _, folder)) = edited else { return };
                let name = if name.is_empty() { t("browser.bookmarks.untitled_folder") } else { name };
                let index = if folder == place_folder { place_index } else { None };
                store.insert_folder(name, folder, index);
            }
            MenuChoice::Manage => {
                self.close_bookmark_panels(0, cx);
                self.session.open_tab_at_top("openarc://bookmarks/");
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            MenuChoice::HideBar => {
                crate::ui::settings::prefs::set_flag(crate::ui::settings::prefs::key::BOOKMARKS_BAR, false);
                super::windows::redraw_all(cx);
            }
            MenuChoice::None => {}
        }
        self.bars.bookmarks_bar.invalidate();
        cx.notify();
    }
}

/// Whether a drop is the bar's own, not a panel's.
fn bar_drop(drop: &CoreBookmarkDrop) -> bool {
    matches!(drop, CoreBookmarkDrop::Between { folder_id: None, .. })
}

/// A typed address with `https://` before it when it has no scheme (`BrowserBookmarkEditor.normalizedAddress`).
fn normalized_address(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let has_scheme = trimmed.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    if has_scheme && !trimmed.contains(' ') {
        return Some(trimmed.to_owned());
    }
    let with_scheme = format!("https://{trimmed}");
    openarc_core::import::foundation::url_host(&with_scheme).filter(|host| !host.is_empty()).map(|_| with_scheme)
}

/// Asks in the bookmark editor: the name, the address when there is one, and the folder (`None` for the bar).
async fn edit_bookmark(
    cx: &mut gpui::AsyncWindowContext,
    tree: &[CoreBookmarkItem],
    title: String,
    name: &str,
    url: Option<&str>,
    folder: Option<&str>,
    excluded: Option<&str>,
) -> Option<(String, String, Option<String>)> {
    let shown: Vec<CoreBookmarkItem> = tree.iter().filter(|item| Some(item.id.as_str()) != excluded).cloned().collect();
    let destinations = bookmarks::folder_destinations(&shown, excluded);
    let selected =
        folder.and_then(|folder| destinations.iter().position(|(id, _)| id == folder)).map_or(0, |index| index + 1);
    let titles: Vec<String> = destinations.iter().map(|(_, title)| title.clone()).collect();
    let labels = [
        t("browser.bookmarks.name_field"),
        t("browser.bookmarks.url_field"),
        t("browser.bookmarks.folder_field"),
        t("browser.bookmarks.bar_destination"),
        t("browser.bookmarks.save"),
        t("browser.bookmarks.cancel"),
    ];
    let edited = crate::ui::dialogs::bookmark_editor(
        cx,
        &openarc_native::bookmarks::Editor {
            title: &title,
            name,
            url,
            folders: &titles,
            selected,
            labels: [&labels[0], &labels[1], &labels[2], &labels[3], &labels[4], &labels[5]],
        },
    )
    .await?;
    let folder = edited.folder.checked_sub(1).and_then(|index| destinations.get(index)).map(|(id, _)| id.clone());
    Some((edited.name, edited.url, folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_ids_and_copied_trees_stay_in_the_original_window_profile() {
        let source = BookmarkSource { profile: "Profile 1".into(), incognito: false };
        assert!(source.matches("Profile 1", false));
        assert!(!source.matches("Profile 1", true));
        assert!(!source.matches("Default", false));
        assert!(!source.matches("Profile 2", false));
    }

    #[test]
    fn a_typed_address_gets_a_scheme_and_a_word_does_not() {
        assert_eq!(normalized_address("example.com/a").as_deref(), Some("https://example.com/a"));
        assert_eq!(normalized_address("https://example.com").as_deref(), Some("https://example.com"));
        assert_eq!(normalized_address("  "), None);
    }

    #[test]
    fn a_folder_lists_its_addresses_and_its_place() {
        let bookmark = |id: &str, url: &str| CoreBookmarkItem {
            id: id.into(),
            is_folder: false,
            title: id.into(),
            url_string: Some(url.into()),
            children: Vec::new(),
        };
        let folder = CoreBookmarkItem {
            id: "f".into(),
            is_folder: true,
            title: "F".into(),
            url_string: None,
            children: vec![bookmark("a", "https://a"), bookmark("b", "https://b")],
        };
        let tree = vec![bookmark("x", "https://x"), folder.clone()];
        assert_eq!(bookmarks::addresses(&folder), vec!["https://a", "https://b"]);
        assert_eq!(bookmarks::parent_folder(&tree, "b"), Some(Some("f".to_owned())));
        assert_eq!(bookmarks::parent_folder(&tree, "x"), Some(None));
        assert_eq!(bookmarks::parent_folder(&tree, "nope"), None);
        assert_eq!(bookmarks::folder_destinations(&tree, None), vec![("f".to_owned(), "F".to_owned())]);
    }
}

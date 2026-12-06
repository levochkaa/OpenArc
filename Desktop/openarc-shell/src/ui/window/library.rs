//! The Library, as the AppKit interface's `BrowserLibraryNSView`: it takes the sidebar's place (sliding in on
//! a critically damped 0.2 s spring while the sidebar fades), with a column of sections, Exit Library, a search
//! field and, for Downloads and Archived Tabs, a filter; the section's rows grouped by day; and for Spaces a card
//! per Space drawn like its sidebar. Sections the shell has nothing for yet show the Library's empty state.

use std::{collections::HashMap, time::SystemTime};

use gpui::{
    AnyElement, Context, Entity, FontWeight, MouseButton, Pixels, Role, SharedString, Window, div, prelude::*, px, svg,
};

use super::BrowserWindow;
use openarc_core::sync::model::CoreTabArchiveEntry;

use crate::{
    engine::{Download, DownloadState},
    session::SidebarRow,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        downloads::{byte_string, detail},
        motion::Curve,
        space_theme,
        symbols::{Weight, symbol},
        text_input::{TextInput, TextInputEvent},
        theme::{self, Theme},
        window_controls,
    },
};

pub const WIDTH: f32 = 417.;
const COLUMN_WIDTH: f32 = 105.;
const SECTION_SIZE: (f32, f32) = (97., 80.);
const SECTION_STRIDE: f32 = 100.;
const SEARCH_X: f32 = 120.;
const SEARCH_HEIGHT: f32 = 36.;
const FILTER_WIDTH: f32 = 73.;
const SPACE_CARD_WIDTH: f32 = 240.;
const ROW_HEIGHT: f32 = 42.;
const HEADER_HEIGHT: f32 = 30.;
/// The page keeps at least this much room beside the Spaces cards, or they cover it.
const MINIMUM_PAGE: f32 = 320.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LibrarySection {
    Media,
    Downloads,
    Easels,
    Spaces,
    Boosts,
    Archive,
    Mobile,
}

impl LibrarySection {
    pub const ALL: [LibrarySection; 7] = [
        LibrarySection::Media,
        LibrarySection::Downloads,
        LibrarySection::Easels,
        LibrarySection::Spaces,
        LibrarySection::Boosts,
        LibrarySection::Archive,
        LibrarySection::Mobile,
    ];

    pub fn title(self) -> &'static str {
        match self {
            LibrarySection::Media => "Media",
            LibrarySection::Downloads => "Downloads",
            LibrarySection::Easels => "Easels",
            LibrarySection::Spaces => "Spaces",
            LibrarySection::Boosts => "Boosts",
            LibrarySection::Archive => "Archived Tabs",
            LibrarySection::Mobile => "Mobile",
        }
    }

    fn key(self) -> &'static str {
        match self {
            LibrarySection::Media => "media",
            LibrarySection::Downloads => "downloads",
            LibrarySection::Easels => "easels",
            LibrarySection::Spaces => "spaces",
            LibrarySection::Boosts => "boosts",
            LibrarySection::Archive => "archive",
            LibrarySection::Mobile => "mobile",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            LibrarySection::Media => "photo.on.rectangle",
            LibrarySection::Downloads => "arrow.down.circle",
            LibrarySection::Easels => "scribble.variable",
            LibrarySection::Spaces => "square.on.square",
            LibrarySection::Boosts => "paintbrush.pointed",
            LibrarySection::Archive => "archivebox",
            LibrarySection::Mobile => "iphone",
        }
    }

    fn empty_detail(self) -> &'static str {
        match self {
            LibrarySection::Media => {
                "Save pictures to your Documents, Desktop and Downloads folders to see them here, alongside your captures."
            }
            LibrarySection::Boosts => {
                "Nothing Boosted yet! Open the site control center on any site and press New Boost."
            }
            LibrarySection::Easels => "No Easels yet. Press + at the bottom of the sidebar and choose New Easel.",
            LibrarySection::Mobile => "Tabs you open on iPhone and iPad with this account show up here.",
            _ => "Come back after you've found some cool stuff to save.",
        }
    }

    fn filters(self) -> &'static [(&'static str, Option<&'static str>)] {
        match self {
            LibrarySection::Downloads => &[
                ("All", None),
                ("Images", Some("image")),
                ("Documents", Some("document")),
                ("Archives", Some("archive")),
            ],
            _ => &[],
        }
    }
}

/// The Library's state in a window.
pub struct LibraryState {
    /// The section shown, or `None` while closed; closed, it keeps the last one, which opens next.
    pub section: Option<LibrarySection>,
    pub last: LibrarySection,
    /// 0 with the sidebar in place, 1 with the Library.
    pub shown: crate::ui::motion::Animated,
    search: Option<Entity<TextInput>>,
    /// The filter's value: a file kind for Downloads, a Space for Archived Tabs.
    filter: Option<String>,
    /// Bumped by every archive and restore, so the archived rows read again.
    pub archive_revision: u64,
    /// The archived tabs last read, for the query and revision they were read for.
    archived: Option<(String, u64, Vec<CoreTabArchiveEntry>)>,
    /// When each download was first seen, for its day.
    pub seen: HashMap<u32, SystemTime>,
    /// A Space card held down: which, where the pointer was, how far it has gone, and whether it moved enough to
    /// be a drag rather than a click.
    card_drag: Option<(String, f32, f32, bool)>,
    /// The click that ends a drag opens nothing.
    card_dragged: bool,
    /// Media's pictures as made small for their tiles.
    thumbnails: super::media::Thumbnails,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            section: None,
            last: LibrarySection::Archive,
            shown: crate::ui::motion::Animated::new(0.),
            search: None,
            filter: None,
            archive_revision: 0,
            archived: None,
            seen: HashMap::new(),
            card_drag: None,
            card_dragged: false,
            thumbnails: Default::default(),
        }
    }
}

/// The line an AppKit label of this size takes: the system font's ascent and descent, so text sits at the top of
/// its frame as an `NSTextField`'s does.
fn line(size: f32) -> Pixels {
    px(size * 1.193)
}

/// "Today", "Yesterday" or the date, over the rows of that day.
fn day_header(time: SystemTime) -> String {
    let days = |time: SystemTime| {
        time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| {
            let offset = local_offset_seconds();
            (since.as_secs() as i64 + offset).div_euclid(86_400)
        })
    };
    let (day, today) = (days(time), days(SystemTime::now()));
    match today - day {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ => {
            let (year, month, date) = civil_from_days(day);
            const MONTHS: [&str; 12] =
                ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            format!("{} {date}, {year}", MONTHS[(month - 1) as usize])
        }
    }
}

/// The local time zone's offset from UTC now, in seconds.
fn local_offset_seconds() -> i64 {
    openarc_native::utc_offset_seconds()
}

/// Year, month and day of a day count since 1970 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// Whether a file's name says it is of the filter's kind.
fn matches_kind(file_name: &str, kind: &str) -> bool {
    let extension = file_name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    let is = |list: &[&str]| list.contains(&extension.as_str());
    match kind {
        "image" => is(&["png", "jpg", "jpeg", "gif", "heic", "webp", "tiff", "tif", "bmp", "svg", "ico", "avif"]),
        "document" => {
            is(&["pdf", "txt", "md", "rtf", "html", "csv", "key", "pages", "numbers", "ppt", "pptx", "xls", "xlsx"])
        }
        "archive" => is(&["zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "tar"]),
        _ => true,
    }
}

/// A finished download's line under its name: the site it came from.
fn download_detail(download: &Download) -> String {
    if download.state != DownloadState::Complete {
        return detail(download);
    }
    let host = download
        .url
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    if host.is_empty() { byte_string(download.received_bytes) } else { host.to_owned() }
}

/// A row of a list section: a day's header, or an item.
enum Row {
    Header(String),
    /// Two of Media's pictures, or one at the end.
    Pictures(Vec<std::path::PathBuf>),
    Download(Download),
    Archived(CoreTabArchiveEntry),
}

/// The archived page's address without `https://` and `www.`, its path and query kept; other schemes stay whole.
fn archive_detail(url: &str) -> String {
    let mut text = url.to_owned();
    for prefix in ["https://", "http://"] {
        if text.to_lowercase().starts_with(prefix) {
            text = text[prefix.len()..].to_owned();
            if text.to_lowercase().starts_with("www.") {
                text = text[4..].to_owned();
            }
        }
    }
    if text.ends_with('/') && text.trim_end_matches('/').chars().any(|character| character != '/') {
        text.pop();
    }
    text
}

impl BrowserWindow {
    pub(super) fn library_width(&self, window_width: Pixels) -> Pixels {
        let section = self.library.section.unwrap_or(self.library.last);
        if section != LibrarySection::Spaces {
            return px(WIDTH);
        }
        let count = self.session.spaces.len() as f32;
        let spaces = COLUMN_WIDTH + 20. + count * (SPACE_CARD_WIDTH + 20.) + 4. + 28. + 28.;
        px(spaces).min(window_width)
    }

    /// The room the page leaves the Library: all of it, unless Spaces leave the page too little and cover it.
    pub(super) fn library_reserved_width(&self, window_width: Pixels) -> Pixels {
        let width = self.library_width(window_width);
        if window_width - width >= px(MINIMUM_PAGE) { width } else { px(WIDTH) }
    }

    pub(super) fn open_library(&mut self, section: LibrarySection, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.section != Some(section) {
            self.library.search = None;
            self.library.filter = None;
        }
        self.library.section = Some(section);
        self.library.last = section;
        self.library.shown.set(1., Curve::LIBRARY);
        self.close_downloads(cx);
        self.ensure_library_search(window, cx);
        cx.notify();
    }

    pub(super) fn close_library(&mut self, cx: &mut Context<Self>) {
        if self.library.section.take().is_some() {
            self.library.shown.set(0., Curve::LIBRARY);
            cx.notify();
        }
    }

    /// View Library: opens on the section used last, or closes.
    pub(super) fn toggle_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.section.is_some() {
            self.close_library(cx);
        } else {
            self.open_library(self.library.last, window, cx);
        }
    }

    /// The Library button: Downloads while one runs, else the Library as View Library opens it.
    pub(super) fn library_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.downloads.iter().any(|download| download.state == DownloadState::InProgress) {
            self.open_library(LibrarySection::Downloads, window, cx);
        } else {
            self.toggle_library(window, cx);
        }
    }

    fn ensure_library_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.search.is_some() {
            return;
        }
        let section = self.library.section.unwrap_or(self.library.last);
        let theme = Theme::for_window(window);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(format!("Search {}…", section.title()), cx);
            input.text_color = theme.primary_text.into();
            input.placeholder_color = theme.current_url_text.into();
            input
        });
        cx.subscribe(&input, |_, _, event: &TextInputEvent, cx| {
            if *event == TextInputEvent::Changed {
                cx.notify();
            }
        })
        .detach();
        self.library.search = Some(input);
    }

    fn library_query(&self, cx: &Context<Self>) -> String {
        self.library.search.as_ref().map(|search| search.read(cx).text().trim().to_lowercase()).unwrap_or_default()
    }

    /// The archived tabs for the query, read again after an archive or restore.
    fn archived_entries(&mut self, query: &str) -> Vec<CoreTabArchiveEntry> {
        let revision = self.library.archive_revision;
        if let Some((cached, cached_revision, entries)) = &self.library.archived
            && cached == query
            && *cached_revision == revision
        {
            return entries.clone();
        }
        let entries = self.storage.as_ref().map(|storage| storage.archived(query, 500)).unwrap_or_default();
        self.library.archived = Some((query.to_owned(), revision, entries.clone()));
        entries
    }

    fn library_rows(&mut self, section: LibrarySection, cx: &Context<Self>) -> Vec<Row> {
        let query = self.library_query(cx);
        let mut rows = Vec::new();
        if section == LibrarySection::Archive {
            let mut last: Option<String> = None;
            for entry in self.archived_entries(&query) {
                if let Some(space) = &self.library.filter
                    && entry.tab.space_id.as_deref() != Some(space.as_str())
                {
                    continue;
                }
                let day =
                    day_header(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs_f64(entry.archived_at.max(0.)));
                if last.as_ref() != Some(&day) {
                    rows.push(Row::Header(day.clone()));
                    last = Some(day);
                }
                rows.push(Row::Archived(entry));
            }
        }
        if section == LibrarySection::Media {
            let found = super::media::files(&super::media::folders(), &query);
            rows.extend(found.chunks(2).map(|pair| Row::Pictures(pair.to_vec())));
        }
        if section == LibrarySection::Downloads {
            let mut last: Option<String> = None;
            // A canceled download left nothing behind to list.
            for download in self.downloads.iter().filter(|download| download.state != DownloadState::Canceled) {
                if !query.is_empty() && !download.file_name.to_lowercase().contains(&query) {
                    continue;
                }
                if let Some(kind) = &self.library.filter
                    && !matches_kind(&download.file_name, kind)
                {
                    continue;
                }
                let day = day_header(self.library.seen.get(&download.id).copied().unwrap_or_else(SystemTime::now));
                if last.as_ref() != Some(&day) {
                    rows.push(Row::Header(day.clone()));
                    last = Some(day);
                }
                rows.push(Row::Download(download.clone()));
            }
        }
        rows
    }

    /// The Library, `width` wide, for a window `height` tall.
    pub(super) fn render_library(
        &mut self,
        width: Pixels,
        height: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let section = self.library.section.unwrap_or(self.library.last);
        let height_value = f32::from(height);
        let sections = LibrarySection::ALL;
        // A short window packs the column closer, down to the buttons' own height.
        let stride = SECTION_STRIDE.min((SECTION_SIZE.1 + 2.).max((height_value - 100.) / sections.len() as f32));
        let mut y = (height_value - sections.len() as f32 * stride) / 2.;
        let mut root = div()
            .id("browser.library")
            .role(Role::Group)
            .accessibility_id("browser.library")
            .relative()
            .w(width)
            .h(height)
            .child(
                div()
                    .absolute()
                    .left(px(COLUMN_WIDTH))
                    .top(px(0.))
                    .w((width - px(COLUMN_WIDTH)).max(px(0.)))
                    .h(height)
                    .bg(if section == LibrarySection::Spaces {
                        theme.solid_background
                    } else {
                        gpui::Rgba { r: 0., g: 0., b: 0., a: 0.15 }
                    }),
            );
        for candidate in sections {
            root =
                root.child(self.render_library_section_button(candidate, candidate == section, y, theme, window, cx));
            y += stride;
        }
        if let Some(controls) = window_controls::window_controls(window, cx) {
            root = root.child(div().absolute().left(px(16.)).top(px(21.)).child(controls));
        }
        let back = chrome_button(
            "browser.library.back",
            "arrow.left",
            ButtonStyle::sidebar_navigation(theme),
            PressEffect::Left,
            true,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.library.back")
        .aria_label("Exit Library")
        .absolute()
        .left(px(8.))
        .top(height - px(40.))
        .on_click(cx.listener(|this, _, _, cx| this.close_library(cx)));
        root = root.child(back);
        if section == LibrarySection::Spaces {
            return root.child(self.render_library_spaces(width, height, theme, window, cx)).into_any_element();
        }
        let shows_filter = !section.filters().is_empty() || section == LibrarySection::Archive;
        let trailing = WIDTH - 8.;
        let search_width = trailing - SEARCH_X - if shows_filter { FILTER_WIDTH + 3. } else { 0. };
        let magnifier = symbol("magnifyingglass", 14., Weight::Regular);
        root = root.child(
            div()
                .absolute()
                .left(px(SEARCH_X))
                .top(px(10.))
                .w(px(search_width))
                .h(px(SEARCH_HEIGHT))
                .rounded(px(12.))
                .bg(theme.current_url_row)
                .child(
                    div()
                        .absolute()
                        .left(px(14.))
                        .top(px((SEARCH_HEIGHT - 15.) / 2.))
                        .size(px(15.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(magnifier.path)
                                .w(magnifier.size.width)
                                .h(magnifier.size.height)
                                .text_color(theme.current_url_text),
                        ),
                )
                .children(self.library.search.clone().map(|search| {
                    div()
                        .id("browser.library.search")
                        .accessibility_id("browser.library.search")
                        .absolute()
                        .left(px(44.))
                        .top(px((SEARCH_HEIGHT - 18.) / 2.))
                        .w(px((search_width - 44. - 10.).max(0.)))
                        .h(px(18.))
                        .text_size(px(14.))
                        .child(search)
                    // SEARCH_FIELD_MARK
                })),
        );
        if shows_filter {
            let icon = symbol("line.3.horizontal.decrease.circle", 13., Weight::Medium);
            root = root.child(
                div()
                    .id("browser.library.filter")
                    .role(Role::Button)
                    .accessibility_id("browser.library.filter")
                    .aria_label("Filter")
                    .absolute()
                    .left(px(trailing - FILTER_WIDTH))
                    .top(px(10.))
                    .w(px(FILTER_WIDTH))
                    .h(px(SEARCH_HEIGHT))
                    .rounded(px(12.))
                    .bg(theme.current_url_row)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .line_height(line(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.current_url_text)
                    .child(
                        svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(theme.current_url_text),
                    )
                    .child("Filter")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            this.show_library_filter(section, event.position, window, cx)
                        }),
                    ),
            );
        }
        let rows = self.library_rows(section, cx);
        let list_width = WIDTH - COLUMN_WIDTH;
        if rows.is_empty() {
            return root.child(render_empty_state(section, list_width, height, theme)).into_any_element();
        }
        let mut list = div()
            .id("browser.library.list")
            .absolute()
            .left(px(COLUMN_WIDTH))
            .top(px(52.))
            .w(px(list_width))
            .h((height - px(52.)).max(px(0.)))
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for row in rows {
            list = list.child(match row {
                Row::Header(title) => div()
                    .flex_none()
                    .relative()
                    .w(px(list_width))
                    .h(px(HEADER_HEIGHT))
                    .child(
                        div()
                            .absolute()
                            .left(px(12.))
                            .top(px(10.))
                            .w(px(list_width - 24.))
                            .h(px(14.))
                            .text_size(px(11.))
                            .line_height(line(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.sidebar_dim_text)
                            .child(title),
                    )
                    .into_any_element(),
                Row::Pictures(pair) => self.render_media_row(&pair, list_width, theme, cx),
                Row::Download(download) => self.render_download_row(&download, list_width, theme, window, cx),
                Row::Archived(entry) => self.render_archived_row(entry, list_width, theme, window, cx),
            });
        }
        root.child(list).into_any_element()
    }

    /// A row of Media's tiles: the picture fitted inside the card, framed in white; a click opens it, its menu shows
    /// it in Finder.
    fn render_media_row(
        &mut self,
        pair: &[std::path::PathBuf],
        list_width: f32,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use super::media::{TILE_GAP, TILE_SIZE};
        let side = TILE_SIZE.min((list_width - 25. - TILE_GAP) / 2.);
        let fill = if theme.dark { gpui::hsla(0., 0., 1., 0.055) } else { gpui::hsla(0., 0., 0., 0.05) };
        let mut row = div().flex_none().relative().w(px(list_width)).h(px(side + TILE_GAP));
        for (column, path) in pair.iter().enumerate() {
            let thumbnail = match self.library.thumbnails.get(path) {
                Some(made) => made.clone(),
                None => {
                    // Made off the main thread, once, then the list draws again.
                    self.library.thumbnails.insert(path.clone(), None);
                    let made_for = path.clone();
                    cx.spawn(async move |this, cx| {
                        let source = made_for.clone();
                        let image =
                            cx.background_executor().spawn(async move { super::media::thumbnail(&source) }).await;
                        this.update(cx, |this, cx| {
                            this.library.thumbnails.insert(made_for, image);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                    None
                }
            };
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let open = path.clone();
            let reveal = path.clone();
            let area = side - 16.;
            let picture = thumbnail.map(|image| {
                let size = image.size(0);
                let (w, h) = (size.width.0 as f32, size.height.0 as f32);
                let scale = (area / w.max(1.)).min((side - 2. - 16.) / h.max(1.));
                let (fw, fh) = ((w * scale).round(), (h * scale).round());
                div()
                    .absolute()
                    .left(px(8. + (area - fw) / 2.))
                    .top(px(8. + (side - 2. - 16. - fh) / 2.))
                    .w(px(fw))
                    .h(px(fh))
                    .border(px(2.))
                    .border_color(gpui::white())
                    .child(gpui::img(image).size_full())
            });
            row = row.child(
                div()
                    .id(SharedString::from(format!("browser.library.media.{}", path.display())))
                    .role(Role::Button)
                    .aria_label(name)
                    .absolute()
                    .left(px(12. + column as f32 * (side + TILE_GAP)))
                    .top(px(5.5))
                    .w(px(side))
                    .h(px(side - 2.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(fill)
                    .children(picture)
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&open)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
                            let reveal = reveal.clone();
                            let position = event.position;
                            cx.spawn_in(window, async move |_, cx| {
                                let label = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Folder" };
                                let menu = [openarc_native::MenuItem::new(label, true)];
                                if anchor.show(position, &menu) == Some(0) {
                                    cx.update(|_, cx| cx.reveal_path(&reveal)).ok();
                                }
                            })
                            .detach();
                        }),
                    ),
            );
        }
        row.into_any_element()
    }

    fn render_library_section_button(
        &mut self,
        section: LibrarySection,
        selected: bool,
        y: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: SharedString = format!("browser.library.section.{}", section.key()).into();
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && window.is_window_active();
        let tint = if selected { theme.sidebar_row_text } else { theme.sidebar_dim_text };
        let icon = symbol(section.symbol(), 18., Weight::Regular);
        let hover_id = id.clone();
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(section.title())
            .absolute()
            .left(px(4.))
            .top(px(y))
            .w(px(SECTION_SIZE.0))
            .h(px(SECTION_SIZE.1))
            .rounded(px(12.))
            .when(selected || hovered, |button| button.bg(if selected { theme.row_selected } else { theme.row_hover }))
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .w(px(SECTION_SIZE.0))
                    .top(px(20.))
                    .flex()
                    .justify_center()
                    .child(svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(tint)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .w(px(SECTION_SIZE.0))
                    .top(px(48.))
                    .flex()
                    .justify_center()
                    .text_size(px(11.))
                    .line_height(line(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tint)
                    .child(section.title()),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
            .on_click(cx.listener(move |this, _, window, cx| this.open_library(section, window, cx)))
            .into_any_element()
    }

    fn render_download_row(
        &mut self,
        download: &Download,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: SharedString = format!("browser.library.download.{}", download.id).into();
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && window.is_window_active();
        let progress = (download.state == DownloadState::InProgress && download.total_bytes > 0)
            .then(|| (download.received_bytes as f32 / download.total_bytes as f32).clamp(0., 1.));
        let icon = symbol("doc", 16., Weight::Regular);
        let path = download.path.clone();
        let complete = download.state == DownloadState::Complete && !path.is_empty();
        let hover_id = id.clone();
        let row_width = width - 8.;
        // A download row keeps room for its "…" button, which shows while the pointer is over it.
        let trailing = 8. + 26. + 4.;
        let menu_download = download.clone();
        let more_download = download.clone();
        let more = symbol("ellipsis", 13., Weight::Semibold);
        div()
            .flex_none()
            .relative()
            .w(px(width))
            .h(px(ROW_HEIGHT))
            .child(
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id)
                    .aria_label(download.file_name.clone())
                    .absolute()
                    .left(px(4.))
                    .w(px(row_width))
                    .h(px(ROW_HEIGHT))
                    .rounded(px(10.))
                    .when(hovered, |row| row.bg(theme.row_hover))
                    .child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .top(px(11.))
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(icon.path)
                                    .w(icon.size.width)
                                    .h(icon.size.height)
                                    .text_color(theme.sidebar_dim_text),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(38.))
                            .top(px(6.))
                            .w(px((row_width - 38. - trailing).max(0.)))
                            .h(px(16.))
                            .text_size(px(13.))
                            .line_height(line(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.sidebar_row_text)
                            .truncate()
                            .child(download.file_name.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(38.))
                            .top(px(22.))
                            .w(px((row_width - 38. - trailing).max(0.)))
                            .h(px(14.))
                            .text_size(px(11.))
                            .line_height(line(11.))
                            .text_color(theme.sidebar_dim_text)
                            .truncate()
                            .child(download_detail(download)),
                    )
                    .when_some(progress, |row, progress| {
                        let track = row_width - 46.;
                        row.child(
                            div()
                                .absolute()
                                .left(px(38.))
                                .top(px(ROW_HEIGHT - 4.))
                                .w(px(track))
                                .h(px(2.))
                                .bg(theme.row_hover)
                                .child(div().h_full().w(px(track * progress)).bg(theme::accent_color())),
                        )
                    })
                    .on_hover(
                        cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)),
                    )
                    .when(hovered, |row| {
                        row.child(
                            div()
                                .id(SharedString::from(format!("browser.library.download-more.{}", more_download.id)))
                                .role(Role::Button)
                                .accessibility_id(format!("browser.library.download-more.{}", more_download.id))
                                .aria_label("More")
                                .absolute()
                                .left(px(row_width - 26. - 8.))
                                .top(px((ROW_HEIGHT - 26.) / 2.))
                                .size(px(26.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|button| button.bg(theme.row_hover))
                                .child(
                                    svg()
                                        .path(more.path)
                                        .w(more.size.width)
                                        .h(more.size.height)
                                        .text_color(theme.sidebar_row_text),
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.show_download_menu(more_download.clone(), event.position(), window, cx);
                                })),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_download_menu(menu_download.clone(), event.position, window, cx);
                        }),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if complete {
                            cx.open_with_system(std::path::Path::new(&path));
                        }
                    })),
            )
            .into_any_element()
    }

    fn render_archived_row(
        &mut self,
        entry: CoreTabArchiveEntry,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: SharedString = format!("browser.library.archived.{}", entry.id).into();
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && window.is_window_active();
        let url = entry.tab.url_string.clone();
        let detail = archive_detail(&url);
        let host = url
            .split_once("://")
            .map(|(_, rest)| {
                rest.split(['/', '?', '#']).next().unwrap_or_default().trim_start_matches("www.").to_owned()
            })
            .filter(|host| !host.is_empty());
        let title = entry.title.clone().filter(|title| !title.is_empty()).or(host).unwrap_or_else(|| url.clone());
        let hover_id = id.clone();
        let row_width = width - 8.;
        let restored = entry.clone();
        let menu_entry = entry.clone();
        div()
            .flex_none()
            .relative()
            .w(px(width))
            .h(px(ROW_HEIGHT))
            .child(
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id)
                    .aria_label(title.clone())
                    .absolute()
                    .left(px(4.))
                    .w(px(row_width))
                    .h(px(ROW_HEIGHT))
                    .rounded(px(10.))
                    .when(hovered, |row| row.bg(theme.row_hover))
                    .child(
                        div()
                            .absolute()
                            .left(px(12.))
                            .top(px(13.))
                            .size(px(16.))
                            .child(super::sidebar::page_icon(&url, theme)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(38.))
                            .top(px(6.))
                            .w(px((row_width - 38. - 8.).max(0.)))
                            .h(px(16.))
                            .text_size(px(13.))
                            .line_height(line(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.sidebar_row_text)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(38.))
                            .top(px(22.))
                            .w(px((row_width - 38. - 8.).max(0.)))
                            .h(px(14.))
                            .text_size(px(11.))
                            .line_height(line(11.))
                            .text_color(theme.sidebar_dim_text)
                            .truncate()
                            .child(detail),
                    )
                    .on_hover(
                        cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_archived_menu(menu_entry.clone(), event.position, window, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.restore_archived(&restored, window, cx);
                        this.close_library(cx);
                    })),
            )
            .into_any_element()
    }

    /// Restore: the page comes back as a new tab, shown, and leaves the Archive in the same write.
    fn restore_archived(&mut self, entry: &CoreTabArchiveEntry, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.session.selected_space().id.clone();
        let Some(tab) = self.session.restore_archived_tab(&entry.tab) else { return };
        if let Some(storage) = &self.storage
            && let Err(error) = storage.restore_archived(self.session.snapshot(), &entry.id, &tab)
        {
            log::error!("restoring the archived tab failed: {error:#}");
        }
        self.library.archive_revision += 1;
        self.space_selected(previous, window, cx);
        cx.notify();
    }

    /// An archived tab's menu: Restore and Delete, as the AppKit Library's.
    fn show_archived_menu(
        &mut self,
        entry: CoreTabArchiveEntry,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let menu = vec![MenuItem::new("Restore", true), MenuItem::new("Delete", true)];
            let Some(chosen) = anchor.show(position, &menu) else { return };
            this.update_in(cx, |this, window, cx| {
                if chosen == 0 {
                    this.restore_archived(&entry, window, cx);
                } else if this.storage.as_ref().is_some_and(|storage| storage.remove_archived(&entry.id)) {
                    this.library.archive_revision += 1;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A download's menu, as the AppKit Library's: a finished file's Open, Copy, Show in Finder, Remove from List
    /// and Move to Trash; a running one's Cancel Download and Show in Finder; else Remove from List.
    fn show_download_menu(
        &mut self,
        download: Download,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        #[derive(Clone, Copy)]
        enum Choice {
            Open,
            Copy,
            Reveal,
            Remove,
            Trash,
            Cancel,
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let path = download.path.clone();
        let exists = !path.is_empty() && std::path::Path::new(&path).exists();
        let image = matches_kind(&download.file_name, "image");
        let reveal = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Folder" };
        let items: Vec<(MenuItem, Choice)> = match download.state {
            DownloadState::Complete if exists => vec![
                (MenuItem::new(if image { "Open Image" } else { "Open" }, true), Choice::Open),
                (
                    MenuItem::new(if image { "Copy Image" } else { "Copy File" }, cfg!(target_os = "macos")),
                    Choice::Copy,
                ),
                (MenuItem::new(reveal, true), Choice::Reveal),
                (MenuItem::separator(), Choice::None),
                (MenuItem::new("Remove from List", true), Choice::Remove),
                (MenuItem::new("Move to Trash", cfg!(target_os = "macos")), Choice::Trash),
            ],
            DownloadState::InProgress => {
                let mut items = vec![(MenuItem::new("Cancel Download", true), Choice::Cancel)];
                if !path.is_empty() {
                    items.push((MenuItem::new(reveal, true), Choice::Reveal));
                }
                items
            }
            _ => vec![(MenuItem::new("Remove from List", true), Choice::Remove)],
        };
        let id = download.id;
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(position, &menu) else { return };
            let choice = items[chosen].1;
            this.update(cx, |this, cx| {
                let file = std::path::Path::new(&path);
                match choice {
                    Choice::Open => cx.open_with_system(file),
                    Choice::Copy => {
                        openarc_native::copy_file(&path);
                    }
                    Choice::Reveal => cx.reveal_path(file),
                    Choice::Remove => this.downloads.retain(|download| download.id != id),
                    Choice::Trash => {
                        if openarc_native::move_to_trash(&path) {
                            this.downloads.retain(|download| download.id != id);
                        }
                    }
                    Choice::Cancel => this.engine.cancel_download(id),
                    Choice::None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn show_library_filter(
        &mut self,
        section: LibrarySection,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let mut options: Vec<(String, Option<String>)> =
            section.filters().iter().map(|(title, value)| ((*title).to_owned(), value.map(str::to_owned))).collect();
        if section == LibrarySection::Archive {
            options = std::iter::once(("All".to_owned(), None))
                .chain(self.session.spaces.iter().map(|space| (space.title.clone(), Some(space.id.clone()))))
                .collect();
        }
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = options.iter().map(|(title, _)| MenuItem::new(title.clone(), true)).collect();
            let Some(chosen) = anchor.show(position, &menu) else { return };
            let value = options[chosen].1.clone();
            this.update(cx, |this, cx| {
                this.library.filter = value;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A card per Space, in dock order, each like its sidebar on its own theme; then a button for a new one.
    fn render_library_spaces(
        &mut self,
        width: Pixels,
        height: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card_height = (f32::from(height) - 100.).max(0.);
        let mut strip = div()
            .id("browser.library.spaces")
            .absolute()
            .left(px(COLUMN_WIDTH))
            .top(px(0.))
            .w((width - px(COLUMN_WIDTH)).max(px(0.)))
            .h(height)
            .overflow_x_scroll()
            .flex()
            .flex_row();
        let selected = self.session.selected_space().id.clone();
        for space in self.session.spaces.clone() {
            strip = strip.child(div().flex_none().w(px(20.)));
            strip = strip.child(self.render_space_card(&space, space.id == selected, card_height, theme, window, cx));
        }
        let plus = symbol("plus", 13., Weight::Semibold);
        strip = strip.child(div().flex_none().w(px(24.))).child(
            div().flex_none().relative().w(px(28.)).h(height).child(
                div()
                    .id("browser.library.new-space")
                    .role(Role::Button)
                    .accessibility_id("browser.library.new-space")
                    .aria_label("New Space")
                    .absolute()
                    .top((height - px(28.)) / 2.)
                    .size(px(28.))
                    .rounded_full()
                    .bg(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.92 })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path(plus.path).w(plus.size.width).h(plus.size.height).text_color(gpui::black())),
            ),
        );
        // A held card follows the pointer anywhere in the window until it is let go.
        let browser = cx.entity().downgrade();
        let dragging = self.library.card_drag.is_some();
        strip
            .child(div().flex_none().w(px(28.)))
            .when(dragging, |strip| {
                strip.child(
                    gpui::canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let moved = browser.clone();
                            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                if phase == gpui::DispatchPhase::Bubble {
                                    moved
                                        .update(cx, |this, cx| {
                                            this.card_pointer(f32::from(event.position.x), false, cx)
                                        })
                                        .ok();
                                }
                            });
                            let up = browser.clone();
                            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                                if phase == gpui::DispatchPhase::Bubble && event.button == MouseButton::Left {
                                    up.update(cx, |this, cx| this.card_pointer(f32::from(event.position.x), true, cx))
                                        .ok();
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .into_any_element()
    }

    fn render_space_card(
        &mut self,
        space: &openarc_core::sync::model::CoreSpaceSnapshot,
        selected: bool,
        height: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let space_theme = space_theme::theme(space);
        let card_theme = space_theme.as_ref().map_or(*theme, space_theme::sidebar_theme);
        let text = space_theme
            .as_ref()
            .map(|theme| {
                let palette = openarc_core::space_theme::palette(theme.colors[0].clone());
                gpui::Rgba {
                    r: palette.title.red as f32,
                    g: palette.title.green as f32,
                    b: palette.title.blue as f32,
                    a: 1.,
                }
            })
            .unwrap_or(theme.sidebar_row_text);
        let background = space_theme.as_ref().and_then(|space_theme| {
            let dark = space_theme::draws_dark(space_theme, theme.dark);
            space_theme::gradient(space_theme, SPACE_CARD_WIDTH / height.max(1.), dark).map(|(image, _, _)| image)
        });
        let id: SharedString = format!("browser.library.space.{}", space.id).into();
        let space_id = space.id.clone();
        let (theme_space, more_space, menu_space) = (space.id.clone(), space.id.clone(), space.id.clone());
        let rows = self.session.rows(&space.id);
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut y = 44.;
        let row_line = |title: String, icon: AnyElement, folder: bool, y: f32| {
            div()
                .absolute()
                .left(px(14.))
                .top(px(y))
                .w(px(SPACE_CARD_WIDTH - 28.))
                .h(px(17.))
                .child(div().absolute().left(px(0.)).top(px(0.5)).size(px(16.)).child(icon))
                .child(
                    div()
                        .absolute()
                        .left(px(26.))
                        .w(px(SPACE_CARD_WIDTH - 28. - 26.))
                        .h(px(17.))
                        .text_size(px(14.))
                        .line_height(line(14.))
                        .when(folder, |label| label.font_weight(FontWeight::SEMIBOLD))
                        .text_color(text)
                        .truncate()
                        .child(title),
                )
                .into_any_element()
        };
        let fits = |y: f32, h: f32| y + h <= height - 44.;
        // A page without its icon shows a globe on a card, as `BrowserFaviconNSView` draws it.
        let card_icon = |url: &str| match crate::ui::favicons::icon(url) {
            Some(image) => gpui::img(image).size_full().into_any_element(),
            None => {
                let globe = symbol("globe", 15., Weight::Regular);
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg()
                            .path(globe.path)
                            .w(globe.size.width)
                            .h(globe.size.height)
                            .text_color(card_theme.sidebar_dim_text),
                    )
                    .into_any_element()
            }
        };
        for row in &rows.pinned {
            match row {
                SidebarRow::Tab { id, depth: 0 } => {
                    let Some(tab) = self.session.tab(id) else { continue };
                    if fits(y, 17.) {
                        lines.push(row_line(tab.display_title(), card_icon(tab.url()), false, y));
                    }
                    y += 31.;
                }
                SidebarRow::Folder { title, depth: 0, .. } => {
                    let folder = symbol("folder", 13., Weight::Regular);
                    let icon = svg().path(folder.path).w(folder.size.width).h(folder.size.height).text_color(text);
                    if fits(y, 17.) {
                        lines.push(row_line(title.clone(), icon.into_any_element(), true, y));
                    }
                    y += 31.;
                }
                _ => {}
            }
        }
        if !rows.pinned.is_empty() && !rows.temporary.is_empty() {
            if fits(y + 6., 1.) {
                lines.push(
                    div()
                        .absolute()
                        .left(px(14.))
                        .top(px(y + 6.))
                        .w(px(SPACE_CARD_WIDTH - 28.))
                        .h(px(1.))
                        .bg(card_theme.sidebar_divider)
                        .into_any_element(),
                );
            }
            y += 14.;
        }
        for tab_id in &rows.temporary {
            let Some(tab) = self.session.tab(tab_id) else { continue };
            if fits(y, 17.) {
                lines.push(row_line(tab.display_title(), card_icon(tab.url()), false, y));
            }
            y += 31.;
        }
        let space_icon =
            crate::ui::icon_picker::icon(&space.system_image_name, 13., Weight::Regular, card_theme.sidebar_dim_text);
        let handle = symbol("arrow.up.and.down.and.arrow.left.and.right", 11., Weight::Medium);
        let _ = window;
        // A card dragged sideways follows the pointer over the others.
        let dragged = self
            .library
            .card_drag
            .as_ref()
            .filter(|(id, _, _, moved)| *id == space.id && *moved)
            .map(|(_, _, dx, _)| *dx);
        let press_space = space.id.clone();
        let card = div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(if space.title.is_empty() { "Space".to_owned() } else { space.title.clone() })
            .absolute()
            .top(px(50.))
            .w(px(SPACE_CARD_WIDTH))
            .h(px(height))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(gpui::black())
            .children(background.map(|image| gpui::img(image).absolute().size_full()))
            .child(div().absolute().left(px(14.)).top(px(15.)).size(px(16.)).child(space_icon))
            .child(
                div()
                    .absolute()
                    .left(px(36.))
                    .top(px(14.))
                    .w(px(SPACE_CARD_WIDTH - 36. - 40.))
                    .h(px(18.))
                    .text_size(px(13.))
                    .line_height(line(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(card_theme.sidebar_dim_text)
                    .truncate()
                    .child(space.title.clone()),
            )
            .children(lines)
            .child(
                div()
                    .absolute()
                    .left(px(14.))
                    .top(px(height - 30.))
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg()
                            .path(handle.path)
                            .w(handle.size.width)
                            .h(handle.size.height)
                            .text_color(card_theme.sidebar_dim_text),
                    ),
            )
            .child(
                card_button(
                    &format!("browser.library.space.{}.theme", space.id),
                    "pencil",
                    "Edit Theme Color…",
                    SPACE_CARD_WIDTH - 34.,
                    9.,
                    &card_theme,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_theme_editor(&theme_space, window, cx);
                })),
            )
            .child(
                card_button(
                    &format!("browser.library.space.{}.more", space.id),
                    "ellipsis",
                    "More",
                    SPACE_CARD_WIDTH - 34.,
                    height - 34.,
                    &card_theme,
                )
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_space_menu_from(&more_space, true, event.position(), window, cx);
                })),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_space_menu_from(&menu_space, true, event.position, window, cx);
                }),
            )
            // The edge over the theme's picture.
            .child(div().absolute().size_full().rounded(px(12.)).border(px(1.)).border_color(if selected {
                theme::accent_color().into()
            } else {
                theme.sidebar_divider
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                    this.library.card_dragged = false;
                    this.library.card_drag = Some((press_space.clone(), f32::from(event.position.x), 0., false));
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                // A press that dragged the card, whichever of its ends comes first, opens nothing.
                let dragging = this.library.card_drag.as_ref().is_some_and(|(_, _, _, moved)| *moved);
                if std::mem::take(&mut this.library.card_dragged) || dragging {
                    return;
                }
                this.select_space(&space_id, window, cx);
                this.close_library(cx);
            }));
        div()
            .flex_none()
            .relative()
            .w(px(SPACE_CARD_WIDTH))
            .h(px(50. + height + 50.))
            .map(|slot| match dragged {
                Some(dx) => {
                    slot.child(gpui::deferred(div().absolute().left(px(dx)).size_full().child(card)).with_priority(1))
                }
                None => slot.child(card),
            })
            .into_any_element()
    }

    /// The pointer moving or let go while a card is held: it follows sideways, and takes the place it is dropped at
    /// (one card and its gap, 260 pt, a place), as AppKit's cards do.
    fn card_pointer(&mut self, x: f32, released: bool, cx: &mut Context<Self>) {
        let Some((space, start, _, moved)) = self.library.card_drag.clone() else { return };
        let dx = x - start;
        let moved = moved || dx.abs() > 3.;
        if !released {
            self.library.card_drag = Some((space, start, dx, moved));
            if moved {
                cx.notify();
            }
            return;
        }
        self.library.card_drag = None;
        if !moved {
            return;
        }
        self.library.card_dragged = true;
        if let Some(index) = self.session.spaces.iter().position(|candidate| candidate.id == space) {
            let step = SPACE_CARD_WIDTH + 20.;
            let target = (index as f32 + dx / step).round().max(0.) as usize;
            if self.session.move_space(&space, target) {
                self.schedule_save(cx);
            }
        }
        cx.notify();
    }
}

/// A card's glyph button, 24 pt, as AppKit's `.chrome` style draws it there.
fn card_button(
    id: &str,
    symbol_name: &str,
    label: &'static str,
    x: f32,
    y: f32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let glyph = symbol(symbol_name, 13.5, Weight::Semibold);
    let id = SharedString::from(id.to_owned());
    div()
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(label)
        .absolute()
        .left(px(x))
        .top(px(y))
        .size(px(24.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .justify_center()
        .hover(|button| button.bg(theme.row_hover))
        .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(theme.secondary_text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// What a section without rows shows: its symbol, "Nothing here yet!" and a line on how to fill it.
fn render_empty_state(section: LibrarySection, width: f32, height: Pixels, theme: &Theme) -> AnyElement {
    let mid = f32::from(height) / 2.;
    let icon = symbol(section.symbol(), 36., Weight::Regular);
    div()
        .absolute()
        .left(px(COLUMN_WIDTH))
        .top(px(0.))
        .w(px(width))
        .h(height)
        .child(
            div()
                .absolute()
                .left(px(width / 2. - 24.))
                .top(px(mid - 76.))
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .child(svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(theme.sidebar_dim_text)),
        )
        .child(
            div()
                .absolute()
                .left(px(12.))
                .top(px(mid - 18.))
                .w(px(width - 24.))
                .h(px(20.))
                .flex()
                .justify_center()
                .text_size(px(15.))
                .line_height(line(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.sidebar_row_text)
                .child("Nothing here yet!"),
        )
        .child(
            div()
                .absolute()
                .left(px(24.))
                .top(px(mid + 6.))
                .w(px(width - 48.))
                .h(px(48.))
                .text_size(px(12.))
                .line_height(line(12.))
                .text_color(theme.sidebar_dim_text)
                .text_center()
                .child(section.empty_detail()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_addresses_drop_their_scheme_and_www() {
        assert_eq!(archive_detail("https://www.example.com/"), "example.com");
        assert_eq!(archive_detail("https://example.com/a/b?c=1"), "example.com/a/b?c=1");
        assert_eq!(archive_detail("file:///tmp/x"), "file:///tmp/x");
    }

    #[test]
    fn days_and_kinds_read_as_the_mac_shows_them() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_428), (2025, 12, 6));
        assert_eq!(day_header(SystemTime::now()), "Today");
        assert!(matches_kind("photo.JPG", "image"));
        assert!(matches_kind("paper.pdf", "document"));
        assert!(!matches_kind("paper.pdf", "archive"));
        assert!(matches_kind("anything", "all"));
    }
}

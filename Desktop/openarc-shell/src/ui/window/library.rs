//! The Library, as the AppKit interface's `BrowserLibraryNSView`: it takes the sidebar's place (sliding in on
//! a critically damped 0.2 s spring while the sidebar fades), with a column of sections, Exit Library, a search
//! field and, for Mobile, Downloads and Archived Tabs, a filter; rows grouped by device or date; and for Spaces a card
//! per Space drawn like its sidebar; Boosts lists each Boost on its site's tile with its switch. Sections the shell
//! has nothing for yet show the Library's empty state.

mod download;
mod space_drag;

use std::{collections::HashMap, time::SystemTime};

use gpui::{
    AnyElement, Context, Entity, FontWeight, MouseButton, Pixels, Role, SharedString, Window, div, prelude::*, px, svg,
};

use super::{BrowserWindow, sidebar::SpaceMenuSource};
use openarc_core::sync::model::CoreTabArchiveEntry;

use crate::ui::settings::ts;
use crate::{
    engine::{Download, DownloadState},
    session::SidebarRow,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        downloads::detail,
        motion::Curve,
        settings::strings::t,
        space_theme,
        symbols::{Weight, symbol},
        text_input::{TextInput, TextInputEvent},
        theme::{self, Theme},
        window_controls,
    },
};

pub const WIDTH: f32 = 417.;

/// A download's way to the Trash, as the platform's file manager names it (Explorer's Delete sends a file to the
/// Recycle Bin).
pub(crate) fn trash_title() -> String {
    t("browser.downloads.move_to_trash")
}

const COLUMN_WIDTH: f32 = 112.;
const SECTION_X: f32 = 8.;
/// The column of sections starts this much darker than the window at the window's edge.
const COLUMN_SHADE: gpui::Rgba = gpui::Rgba { r: 0., g: 0., b: 0., a: 0.15 };
const SECTION_SIZE: (f32, f32) = (97., 80.);
const SECTION_STRIDE: f32 = 100.;
const SEARCH_X: f32 = 120.;
const SEARCH_HEIGHT: f32 = 36.;
const FILTER_WIDTH: f32 = 73.;
const SPACE_CARD_WIDTH: f32 = 240.;
/// Space cards start this far after the column, this far apart, and this far from the top and bottom; the new
/// Space button follows the last one.
const SPACE_CARD_LEADING: f32 = 28.;
const SPACE_CARD_GAP: f32 = 24.;
const SPACE_CARD_INSET: f32 = 48.;
const NEW_SPACE_SIZE: f32 = 32.;
const NEW_SPACE_LEADING: f32 = 31.5;
const NEW_SPACE_TRAILING: f32 = 36.5;
const ROW_HEIGHT: f32 = 56.;
const HEADER_HEIGHT: f32 = 27.;
/// The lists start under the search field.
const LIST_TOP: f32 = 56.;
/// A download row's "…" button.
const MORE_SIZE: f32 = 26.;
/// The page keeps at least this much room beside the Spaces cards, or they take the whole window and it leaves.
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
    pub(super) fn available(spaceless: bool) -> &'static [Self] {
        if spaceless { &[Self::Media, Self::Downloads] } else { &Self::ALL }
    }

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

    pub(super) fn key(self) -> &'static str {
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

    fn localized_title(self) -> String {
        t(&format!("browser.library.{}", self.key()))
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

    fn empty_detail(self) -> String {
        t(match self {
            LibrarySection::Media => "browser.library.empty_media",
            LibrarySection::Boosts => "browser.library.empty_boosts",
            LibrarySection::Easels => "browser.library.empty_easels",
            LibrarySection::Mobile => "browser.library.empty_mobile",
            _ => "browser.library.empty_detail",
        })
    }

    fn filters(self) -> &'static [(&'static str, Option<&'static str>)] {
        match self {
            LibrarySection::Downloads => &[
                ("browser.library.filter_all", None),
                ("browser.library.filter_images", Some("image")),
                ("browser.library.filter_documents", Some("document")),
                ("browser.library.filter_archives", Some("archive")),
            ],
            _ => &[],
        }
    }
}

/// A two-finger swipe over the open Library back to the sidebar, which the Library follows (`libraryScrollObserver`).
struct CloseSwipe {
    /// The fingers' distance at half their speed, never to the right of where the Library stands all the way in.
    translation: f32,
    started: crate::clock::Instant,
    /// The swipe stopped sending events and counted as let go, with the fingers still down as far as their events
    /// told: the Library went on its way, and what the gesture still moves is swallowed.
    released: bool,
    /// Ends the swipe as a release when no event came for a while (`scheduleScrollEndFallback`).
    fallback: Option<gpui::Task<()>>,
}

/// Where the Library stands for a swipe this far back, 1 in place.
fn close_swipe_progress(translation: f32) -> f32 {
    1. - (-translation / WIDTH).clamp(0., 1.)
}

/// Whether a swipe let go this far back after this long closes the Library: a quick one does, a slow one past half.
fn close_swipe_closes(translation: f32, elapsed: f32) -> bool {
    translation < 0. && (elapsed < 0.5 || -translation >= WIDTH / 2.)
}

/// The Library's state in a window.
pub struct LibraryState {
    /// The section shown, or `None` while closed; closed, it keeps the last one, which opens next.
    pub section: Option<LibrarySection>,
    pub last: LibrarySection,
    /// 0 with the sidebar in place, 1 with the Library.
    pub shown: crate::ui::motion::Animated,
    /// 1 while Spaces show: they are wider than the other sections, and moving to or from them springs the width.
    pub spaces: crate::ui::motion::Animated,
    search: Option<Entity<TextInput>>,
    /// The filter's value: a file kind for Downloads, a Space or close kind for Archived Tabs, a device for Mobile.
    filter: Option<String>,
    /// Bumped by every archive and restore, so the archived rows read again.
    pub archive_revision: u64,
    /// The archived tabs last read, for the query and revision they were read for.
    archived: Option<(String, Option<String>, u64, Vec<CoreTabArchiveEntry>)>,
    /// Starts of the visible downloads, so progress never replays the launch animation.
    pub seen: HashMap<u32, SystemTime>,
    flight: Option<download::Flight>,
    reveal_download: bool,
    download_scroll: gpui::ScrollHandle,
    /// A Space card held to reorder the Spaces, and the cards moving for it (`library/space_drag.rs`).
    cards: space_drag::SpaceDrag,
    /// Media's pictures as made small for their tiles.
    thumbnails: super::media::Thumbnails,
    /// Media's pictures as last read off the main thread, for their query, while a read runs.
    media: super::media::MediaList,
    /// Spaces' cards, scrolled sideways: a swipe that can still scroll them is theirs.
    spaces_scroll: gpui::ScrollHandle,
    /// A trackpad gesture's axis over the open Library, and the swipe back to the sidebar it began.
    swipe_axis: super::scroll_gestures::AxisLock,
    close_swipe: Option<CloseSwipe>,
    /// Where a scroll reaches the Library in the frame drawn last, and whether the gesture under the fingers began
    /// there: the Library moves away from under a pointer that stays where it is.
    swipe_hitbox: std::rc::Rc<std::cell::RefCell<Option<gpui::Hitbox>>>,
    swipe_over: bool,
    /// The section whose icon plays its motion, from the first frame that draws it (`None` until then), as a layer's
    /// animation starts when the change that adds it is drawn.
    icon_motion: Option<(LibrarySection, Option<crate::clock::Instant>)>,
    /// System icons by extension, point size and display scale. A pending or missing icon uses the document symbol.
    file_icons: HashMap<(String, u32, u32), Option<std::sync::Arc<gpui::RenderImage>>>,
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            section: None,
            last: LibrarySection::Archive,
            shown: crate::ui::motion::Animated::new(0.),
            spaces: crate::ui::motion::Animated::new(0.),
            search: None,
            filter: None,
            archive_revision: 0,
            archived: None,
            seen: HashMap::new(),
            flight: None,
            reveal_download: false,
            download_scroll: gpui::ScrollHandle::new(),
            cards: Default::default(),
            thumbnails: Default::default(),
            media: Default::default(),
            spaces_scroll: gpui::ScrollHandle::new(),
            swipe_axis: Default::default(),
            close_swipe: None,
            swipe_hitbox: Default::default(),
            swipe_over: false,
            icon_motion: None,
            file_icons: HashMap::new(),
        }
    }
}

impl LibraryState {
    /// The swipe back to the sidebar, for a check: `fingers` while it follows them, `released` once it counted as
    /// let go with the gesture still under way.
    pub(super) fn swipe_state(&self) -> Option<&'static str> {
        self.close_swipe.as_ref().map(|swipe| if swipe.released { "released" } else { "fingers" })
    }
}

/// The line an AppKit label of this size takes: the system font's ascent and descent, so text sits at the top of
/// its frame as an `NSTextField`'s does.
fn line(size: f32) -> Pixels {
    px(size * 1.193)
}

/// Use the offset at each instant so days with a clock change still count as one local day.
fn local_day(time: SystemTime) -> i64 {
    time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| {
        let seconds = since.as_secs() as i64;
        (seconds + openarc_native::utc_offset_seconds_at(seconds)).div_euclid(86_400)
    })
}

fn day_header(day: i64, today: i64) -> String {
    use crate::ui::settings::t;
    match today - day {
        0 => t("browser.library.today"),
        1 => t("browser.library.yesterday"),
        days => {
            if let Some(weeks) = openarc_core::library::weeks_ago(days) {
                return if weeks == 1 {
                    t("browser.library.one_week_ago")
                } else {
                    t("browser.library.weeks_ago").replace("%ld", &weeks.to_string())
                };
            }
            let (year, month, date) = civil_from_days(day);
            crate::ui::settings::medium_date(year, month, date)
        }
    }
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

fn append_mobile_rows(
    rows: &mut Vec<Row>,
    group: openarc_core::sync::mobile_tabs::devices::CoreMobileTabGroup,
    query: &str,
) {
    let mut heading = group.name;
    for tab in group.tabs {
        let record = &tab.record;
        if !query.is_empty()
            && !record.title.as_deref().is_some_and(|title| title.to_lowercase().contains(query))
            && !record.url_string.to_lowercase().contains(query)
        {
            continue;
        }
        if let Some(name) = heading.take() {
            rows.push(Row::Header(name));
        }
        rows.push(Row::Mobile(tab));
    }
}

/// Whether a file's name says it is of the filter's kind.
fn matches_kind(file_name: &str, kind: &str) -> bool {
    let extension = file_name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    let is = |list: &[&str]| list.contains(&extension.as_str());
    match kind {
        "image" => super::media::picture_extension(&extension),
        "document" => {
            is(&["pdf", "txt", "md", "rtf", "html", "csv", "key", "pages", "numbers", "ppt", "pptx", "xls", "xlsx"])
        }
        "archive" => is(&["zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "tar"]),
        _ => true,
    }
}

/// A short kind for a downloaded file by its name's extension; anything else is a "Download".
fn download_kind(file_name: &str) -> &'static str {
    let extension = file_name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    let is = |list: &[&str]| list.contains(&extension.as_str());
    if is(&["zip"]) {
        ts("browser.library.download_kind.zip_archive")
    } else if is(&["dmg", "iso", "img", "sparseimage", "sparsebundle", "toast", "cdr"]) {
        ts("browser.library.download_kind.disk_image")
    } else if is(&[
        "gz", "tgz", "bz2", "tbz", "xz", "txz", "7z", "rar", "tar", "zst", "lz", "lzma", "cpio", "xar", "jar",
    ]) {
        ts("browser.library.download_kind.archive")
    } else if is(&["pdf"]) {
        "PDF"
    } else if super::media::picture_extension(&extension) {
        ts("browser.library.download_kind.image")
    } else if is(&["mov", "mp4", "m4v", "avi", "mkv", "webm", "mpg", "mpeg", "3gp", "wmv"]) {
        ts("browser.library.download_kind.movie")
    } else if is(&["mp3", "m4a", "wav", "aiff", "aif", "flac", "aac", "ogg", "oga", "opus", "caf", "wma"]) {
        ts("browser.library.download_kind.audio")
    } else {
        ts("browser.library.download_kind.download")
    }
}

/// A finished download's kind and the site it came from, such as "Zip Archive from github.com" for a file from
/// codeload.github.com; a running one's progress.
fn download_detail(download: &Download) -> String {
    if download.state != DownloadState::Complete {
        return detail(download);
    }
    let kind = download_kind(&download.file_name);
    let Some(host) = openarc_core::web::display::url_host(&download.url) else {
        return kind.to_owned();
    };
    let site = openarc_core::web::domain::parse_host(host.clone())
        .and_then(|parsed| parsed.registrable_domain)
        .unwrap_or_else(|| openarc_core::web::display::host_display_string(host));
    format!("{kind} from {site}")
}

/// A date or week heading, or an item.
enum Row {
    Header(String),
    /// Two of Media's pictures, or one at the end.
    Pictures(Vec<std::path::PathBuf>),
    Download(Download),
    Archived(CoreTabArchiveEntry),
    /// Two Easels' cards, or one at the end: each one's id and title.
    Easels(Vec<(String, String)>),
    Boost(openarc_core::boosts::CoreBoost),
    /// A tab open on the account's phone or tablet.
    Mobile(openarc_core::sync::model::CoreSyncMobileTabEntry),
}

/// The Archive's filters by how the tabs closed: a title's key and the filter's value. Space filters are Space ids.
const ARCHIVE_CLOSE_FILTERS: [(&str, &str); 3] = [
    ("browser.archive.filter.manual", "closed:manual"),
    ("browser.archive.filter.automatic", "closed:automatic"),
    ("browser.archive.filter.deleted_container", "closed:deletedContainer"),
];

/// Whether an Archive entry passes the filter: a Space's id, or one of [`ARCHIVE_CLOSE_FILTERS`].
fn archive_entry_matches(entry: &CoreTabArchiveEntry, filter: &str) -> bool {
    use openarc_core::sync::model::CoreTabArchiveCloseKind;
    let Some(kind) = filter.strip_prefix("closed:") else {
        return entry.tab.space_id.as_deref() == filter.strip_prefix("space:");
    };
    let closed = match openarc_core::sync::archive::tab_archive_entry_close_kind(entry.clone()) {
        CoreTabArchiveCloseKind::Manual => "manual",
        CoreTabArchiveCloseKind::Automatic => "automatic",
        CoreTabArchiveCloseKind::DeletedContainer => "deletedContainer",
    };
    closed == kind
}

/// A deleted Space's or folder's Archive row's second line, as the Mac app's `archiveGroupDetail`.
pub(super) fn archive_group_detail(group: &openarc_core::sync::model::CoreTabArchiveGroup) -> String {
    let kind = if group.kind == openarc_core::sync::model::CoreTabArchiveGroupKind::Space {
        crate::ui::settings::t("browser.archive.group.space")
    } else {
        crate::ui::settings::t("browser.archive.group.folder")
    };
    let count = if group.tabs.len() == 1 {
        crate::ui::settings::t("browser.archive.group.one_tab")
    } else {
        crate::ui::settings::t("browser.archive.group.tabs").replace("%ld", &group.tabs.len().to_string())
    };
    format!("{kind} · {count}")
}

/// Imported screenshots can refer to non-web addresses. Never launch those from the Library.
fn capture_url(url: Option<&str>) -> Option<&str> {
    let url = url?;
    let (scheme, _) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    openarc_core::web::display::url_host(url).map(|_| url)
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

/// Where an open Library showing Spaces `spaces_width` wide puts the page: its leading edge, and the edge it takes
/// its width from. Spaces that would leave the page less than `MINIMUM_PAGE` take the whole window, and the page
/// stands past the window's far edge at the width it has `beside_sidebar` (`libraryTakesWindow`).
fn spaces_page_edges(window_width: f32, spaces_width: f32, beside_sidebar: f32) -> (f32, f32) {
    if window_width - spaces_width < MINIMUM_PAGE {
        (window_width, beside_sidebar)
    } else {
        (spaces_width, spaces_width)
    }
}

/// How much of the sidebar shows in its place under the Library `shown` of its way in: gone by the middle.
pub(super) fn sidebar_opacity_under_library(shown: f32) -> f32 {
    (1. - shown * 2.).clamp(0., 1.)
}

/// How far a press draws an Easel's card in (`BrowserLibraryEaselTile.pressedScale`).
const EASEL_CARD_PRESSED_SCALE: f32 = 0.97;

impl BrowserWindow {
    /// Spaces show only as wide as their cards and the new Space button, up to the window.
    fn spaces_width(&self, window_width: Pixels) -> Pixels {
        let count = self.session.spaces.len() as f32;
        let spaces = COLUMN_WIDTH + SPACE_CARD_LEADING + count * (SPACE_CARD_WIDTH + SPACE_CARD_GAP) - SPACE_CARD_GAP
            + NEW_SPACE_LEADING
            + NEW_SPACE_SIZE
            + NEW_SPACE_TRAILING;
        px(spaces).min(window_width)
    }

    /// The Library's width: Spaces are wider than the other sections, and the width springs between the two.
    pub(super) fn library_width(&self, window_width: Pixels) -> Pixels {
        let spaces = self.library.spaces.value();
        px(WIDTH) + (self.spaces_width(window_width) - px(WIDTH)) * spaces
    }

    /// Where the open Library puts the page's leading edge and the edge the page takes its width from, in a
    /// window whose page starts at `beside_sidebar` without it. A page that Spaces move off the window keeps its
    /// width, so it is not laid out anew on its way out or back.
    pub(super) fn library_page_edges(&self, window_width: Pixels, beside_sidebar: Pixels) -> (Pixels, Pixels) {
        let (leading, width_edge) = spaces_page_edges(
            f32::from(window_width),
            f32::from(self.spaces_width(window_width)),
            f32::from(beside_sidebar),
        );
        let spaces = self.library.spaces.value();
        (px(WIDTH) + (px(leading) - px(WIDTH)) * spaces, px(WIDTH) + (px(width_edge) - px(WIDTH)) * spaces)
    }

    /// How far Spaces that take the window have moved the page and the panels beside it off it.
    pub(super) fn library_page_away(&self, window_width: Pixels, beside_sidebar: Pixels, shown: f32) -> Pixels {
        let (leading, width_edge) = self.library_page_edges(window_width, beside_sidebar);
        (leading - width_edge).max(px(0.)) * shown
    }

    pub(super) fn open_library(&mut self, section: LibrarySection, _window: &mut Window, cx: &mut Context<Self>) {
        if !LibrarySection::available(self.is_spaceless()).contains(&section) {
            return;
        }
        // The sidebar's rows go under the Library: a tooltip one of them shows, or is about to, goes with them.
        crate::ui::tooltip::dismiss(self, cx);
        if self.library.section != Some(section) {
            self.library.search = None;
            self.library.filter = None;
            // A Space card held as the section changes lies back in its place.
            self.library.cards.settle();
        }
        // Moving to or from Spaces in the open Library widens or narrows it with the Library's spring.
        let spaces = if section == LibrarySection::Spaces { 1. } else { 0. };
        if self.library.section.is_some() {
            self.library.spaces.set(spaces, Curve::LIBRARY);
        } else {
            self.library.spaces.jump(spaces);
        }
        // A section that becomes the shown one plays its icon's motion as it fills in.
        if section != self.library.last && !crate::ui::motion::reduce_motion() {
            self.library.icon_motion = Some((section, None));
        }
        // Opened again, Media reads its folders again for pictures saved since.
        if self.library.section != Some(section) {
            self.library.media.forget();
        }
        self.library.section = Some(section);
        self.library.last = section;
        self.library.shown.set(1., Curve::LIBRARY);
        self.close_downloads(cx);
        self.ensure_library_search(cx);
        cx.notify();
    }

    /// Where a scroll reaches the open Library, for the window's swipes (`swipes.rs`): a sideways swipe that begins
    /// there is the Library's before its lists take it, and the Library follows one to the left and closes when it is
    /// let go far or quickly enough, as AppKit's `libraryScrollObserver` does. Spaces' cards keep a swipe while they
    /// can scroll its way. It lies under the Library's controls, so they keep the pointer.
    fn library_swipe_area(&self) -> AnyElement {
        let kept = self.library.swipe_hitbox.clone();
        gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, _, _| *kept.borrow_mut() = Some(hitbox),
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// The Library is not in the frame being built: no scroll reaches it.
    pub(super) fn forget_library_swipe_area(&self) {
        self.library.swipe_hitbox.borrow_mut().take();
    }

    /// Whether a scroll at the pointer reaches the Library as drawn last.
    fn library_takes_scroll(&self, window: &Window) -> bool {
        self.library.swipe_hitbox.borrow().as_ref().is_some_and(|hitbox| hitbox.should_handle_scroll(window))
    }

    /// The fingers came down: over the Library or not, for the whole gesture.
    pub(super) fn begin_library_swipe(&mut self, window: &Window) {
        self.library.swipe_axis = Default::default();
        self.library.close_swipe = None;
        self.library.swipe_over = self.library_takes_scroll(window);
    }

    /// The fingers moved by this much, or a device without phases scrolled (`loose`): whether the swipe back to
    /// the sidebar takes the move.
    pub(super) fn library_swipe_moved(
        &mut self,
        dx: f32,
        dy: f32,
        loose: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(swipe) = &mut self.library.close_swipe {
            if swipe.released {
                return true;
            }
            swipe.translation = (swipe.translation + dx * 0.5).min(0.);
            let progress = close_swipe_progress(swipe.translation);
            self.library.shown.jump(progress);
            self.schedule_library_swipe_end(cx);
            cx.notify();
            return true;
        }
        if self.library.section.is_none() {
            return false;
        }
        // Moves without phases have no start to be judged at: each is, until one begins a swipe, and only a move
        // to the left begins one.
        let sideways = if loose {
            dx < 0. && dx.abs() >= dy.abs() * 0.8 && self.library_takes_scroll(window)
        } else {
            self.library.swipe_over && self.library.swipe_axis.sideways(gpui::TouchPhase::Moved, dx, dy) == Some(true)
        };
        if !sideways {
            return false;
        }
        if self.library_spaces_can_scroll(dx) {
            self.library.swipe_axis.yield_gesture();
            return false;
        }
        // From where the Library stands: the fingers may catch it still on its way in.
        let from = -(1. - self.library.shown.value()) * WIDTH;
        let translation = (from + dx * 0.5).min(0.);
        self.library.close_swipe =
            Some(CloseSwipe { translation, started: crate::clock::Instant::now(), released: false, fallback: None });
        self.library.shown.jump(close_swipe_progress(translation));
        self.schedule_library_swipe_end(cx);
        cx.notify();
        true
    }

    /// The fingers lifted, or the gesture was taken away: whether the swipe back to the sidebar had taken it.
    pub(super) fn end_library_swipe(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(swipe) = self.library.close_swipe.take() else { return false };
        if !swipe.released {
            self.release_library_swipe(&swipe, cx);
        }
        true
    }

    /// Whether Spaces' cards can still scroll the way a sideways swipe with this delta goes (`canScrollSpaces`).
    fn library_spaces_can_scroll(&self, dx: f32) -> bool {
        if self.library.section != Some(LibrarySection::Spaces) {
            return false;
        }
        let offset = f32::from(self.library.spaces_scroll.offset().x);
        let max = f32::from(self.library.spaces_scroll.max_offset().x);
        if dx < 0. { offset > -max + 0.5 } else { offset < -0.5 }
    }

    /// A swipe that stops sending events counts as let go (`scheduleScrollEndFallback`): the only end a device
    /// without phases gives, and the end of a gesture the system took away without telling. With the fingers still
    /// down as far as their events told, the swipe stays, released, until they lift or come down again, so what the
    /// gesture still moves starts no other.
    fn schedule_library_swipe_end(&mut self, cx: &mut Context<Self>) {
        let Some(swipe) = &mut self.library.close_swipe else { return };
        swipe.fallback = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            this.update(cx, |this, cx| {
                let fingers = this.touch.fingers();
                let Some(swipe) = this.library.close_swipe.as_mut().filter(|swipe| !swipe.released) else { return };
                let closes = close_swipe_closes(swipe.translation, swipe.started.elapsed().as_secs_f32());
                if fingers {
                    swipe.released = true;
                } else if let Some(task) = this.library.close_swipe.take().and_then(|swipe| swipe.fallback) {
                    // The swipe is over. This task is the one it kept: it runs to its end by itself.
                    task.detach();
                }
                this.settle_library_swipe(closes, cx);
            })
            .ok();
        }));
    }

    /// The fingers lifted: the Library closes after a quick swipe or one past half its width, else goes back.
    fn release_library_swipe(&mut self, swipe: &CloseSwipe, cx: &mut Context<Self>) {
        self.settle_library_swipe(close_swipe_closes(swipe.translation, swipe.started.elapsed().as_secs_f32()), cx);
    }

    fn settle_library_swipe(&mut self, closes: bool, cx: &mut Context<Self>) {
        if closes {
            self.close_library(cx);
        } else {
            self.library.shown.set(1., Curve::LIBRARY);
            cx.notify();
        }
    }

    pub(super) fn close_library(&mut self, cx: &mut Context<Self>) {
        if self.library.section.take().is_some() {
            self.library.cards.settle();
            self.library.prepare_downloads();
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

    pub(super) fn ensure_library_search(&mut self, cx: &mut Context<Self>) {
        if self.library.search.is_some() {
            return;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.name("browser.library.search", "");
            input
        });
        cx.subscribe(&input, |_, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed { .. }) {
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
        if let Some((cached, filter, cached_revision, entries)) = &self.library.archived
            && cached == query
            && *filter == self.library.filter
            && *cached_revision == revision
        {
            return entries.clone();
        }
        let filter = self.library.filter.clone();
        let entries = self
            .storage
            .as_ref()
            .map(|storage| {
                storage.archived_matching(query, 500, &|entry| {
                    filter.as_deref().is_none_or(|value| archive_entry_matches(entry, value))
                })
            })
            .unwrap_or_default();
        self.library.archived = Some((query.to_owned(), filter, revision, entries.clone()));
        entries
    }

    fn library_rows(&mut self, section: LibrarySection, cx: &Context<Self>) -> Vec<Row> {
        let query = self.library_query(cx);
        let mut rows = Vec::new();
        let today = local_day(SystemTime::now());
        if section == LibrarySection::Archive {
            let mut last: Option<String> = None;
            for entry in self.archived_entries(&query) {
                let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs_f64(entry.archived_at.max(0.));
                let day = day_header(local_day(time), today);
                if last.as_ref() != Some(&day) {
                    rows.push(Row::Header(day.clone()));
                    last = Some(day);
                }
                rows.push(Row::Archived(entry));
            }
        }
        if section == LibrarySection::Mobile {
            let groups = crate::ui::sync::mobile_groups(self.session.window_profile(), self.is_incognito());
            if !groups.iter().any(|group| Some(&group.id) == self.library.filter.as_ref()) {
                self.library.filter = None;
            }
            for group in groups {
                if self.library.filter.as_ref().is_some_and(|id| id != &group.id) {
                    continue;
                }
                append_mobile_rows(&mut rows, group, &query);
            }
        }
        if section == LibrarySection::Media {
            // The folders are read off the main thread: macOS holds a read of Documents, Desktop or Downloads while
            // it asks the person for access to them. The pictures read last show until the read ends.
            if let Some(read) = self.library.media.read(&query) {
                let task = cx.background_executor().spawn(read);
                cx.spawn(async move |this, cx| {
                    let (query, found) = task.await;
                    this.update(cx, |this, cx| {
                        this.library.media.finish(query, found);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            let found = self.library.media.files();
            rows.extend(found.chunks(2).map(|pair| Row::Pictures(pair.to_vec())));
        }
        if section == LibrarySection::Easels {
            rows.extend(self.library_easels(&query).chunks(2).map(|pair| Row::Easels(pair.to_vec())));
        }
        if section == LibrarySection::Boosts {
            rows.extend(self.library_boosts(&query).into_iter().map(Row::Boost));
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
                let day = day_header(local_day(download.date), today);
                if last.as_ref() != Some(&day) {
                    rows.push(Row::Header(day.clone()));
                    last = Some(day);
                }
                rows.push(Row::Download(download.download.clone()));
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
        let sections = LibrarySection::available(self.is_spaceless());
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
            .child(self.library_swipe_area())
            // Every section lies on the window's own background: the Library has no backdrop of its own.
            // The column of sections lightens toward its edge and ends in a thin light line, so it stands over the
            // list beside it.
            .child(div().absolute().left(px(0.)).top(px(0.)).w(px(COLUMN_WIDTH)).h(height).bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(COLUMN_SHADE, 0.),
                gpui::linear_color_stop(theme.library_column_light, 1.),
            )))
            .child(
                div().absolute().left(px(COLUMN_WIDTH)).top(px(0.)).w(px(1.)).h(height).bg(theme.library_column_edge),
            );
        for &candidate in sections {
            root =
                root.child(self.render_library_section_button(candidate, candidate == section, y, theme, window, cx));
            y += stride;
        }
        if let Some(controls) = window_controls::window_controls(window, cx).filter(|_| !self.tabs_on_top()) {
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
        .aria_label(crate::ui::settings::strings::t("browser.library.back"))
        .absolute()
        .left(px(8.))
        .top(height - px(40.))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(cx.listener(|this, _, _, cx| this.close_library(cx)));
        root = root.child(back);
        if section == LibrarySection::Spaces {
            return root.child(self.render_library_spaces(width, height, theme, window, cx)).into_any_element();
        }
        let shows_filter = !section.filters().is_empty()
            || section == LibrarySection::Archive
            || (section == LibrarySection::Mobile
                && crate::ui::sync::mobile_groups(self.session.window_profile(), self.is_incognito()).len() > 1);
        let trailing = WIDTH - 8.;
        let filter = shows_filter.then(|| {
            let label =
                t(if section == LibrarySection::Mobile { "browser.library.device" } else { "browser.library.filter" });
            let text = crate::ui::settings::controls::text_width(&label, 14., FontWeight::MEDIUM, window);
            (label, (f32::from(text).ceil() + 34.).max(FILTER_WIDTH))
        });
        let search_width = trailing - SEARCH_X - filter.as_ref().map_or(0., |(_, width)| width + 3.);
        let magnifier = symbol("magnifyingglass", 17., Weight::Medium);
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
                        .left(px(13.5))
                        .top(px((SEARCH_HEIGHT - 17.) / 2.))
                        .size(px(17.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(magnifier.path)
                                .w(magnifier.size.width)
                                .h(magnifier.size.height)
                                .text_color(theme.library_search_icon),
                        ),
                )
                .children(self.library.search.clone().map(|search| {
                    let empty = search.read(cx).text().is_empty();
                    let clear = if empty { 0. } else { crate::ui::search_clear::SIDE + 4. };
                    let prompt = t("browser.library.search_format").replace("%@", &section.localized_title());
                    let width = crate::ui::settings::controls::text_width(&prompt, 14., FontWeight::MEDIUM, window);
                    let prompt = if width > px(search_width - 57.) { t("browser.settings.search") } else { prompt };
                    search.update(cx, |input, _| input.set_placeholder(prompt));
                    self.sync_sidebar_input(
                        &search,
                        theme.space_library_input_colors(),
                        (theme.primary_text, theme.library_search_prompt),
                        cx,
                    );
                    div()
                        .id("browser.library.search")
                        .accessibility_id("browser.library.search")
                        .absolute()
                        .left(px(43.))
                        .top(px((SEARCH_HEIGHT - 18.) / 2.))
                        .w(px((search_width - 43. - 10. - clear).max(0.)))
                        .h(px(18.))
                        .text_size(px(14.))
                        .line_height(line(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(search)
                    // SEARCH_FIELD_MARK
                }))
                .children(self.library.search.as_ref().and_then(|search| {
                    let clear = crate::ui::search_clear::button(
                        "browser.library.search-clear",
                        search,
                        theme.library_search_icon,
                        theme.primary_text,
                        cx,
                    )?;
                    let top = (SEARCH_HEIGHT - crate::ui::search_clear::SIDE) / 2.;
                    Some(div().absolute().right(px(10.)).top(px(top)).child(clear))
                })),
        );
        if let Some((label, filter_width)) = filter {
            let icon = symbol("line.3.horizontal.decrease.circle", 15., Weight::Regular);
            root = root.child(
                div()
                    .id("browser.library.filter")
                    .role(Role::Button)
                    .accessibility_id("browser.library.filter")
                    .aria_label(label.clone())
                    .absolute()
                    .left(px(trailing - filter_width))
                    .top(px(10.))
                    .w(px(filter_width))
                    .h(px(SEARCH_HEIGHT))
                    .rounded(px(12.))
                    .bg(theme.current_url_row)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(4.))
                    // The pop-up cell pads its leading side: the content sits 2.5 pt left of the pill's middle.
                    .pr(px(5.))
                    .text_size(px(14.))
                    .line_height(line(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.current_url_text)
                    .child(
                        svg().path(icon.path).w(icon.size.width).h(icon.size.height).text_color(theme.current_url_text),
                    )
                    .child(label)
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
            .top(px(LIST_TOP))
            .w(px(list_width))
            .h((height - px(LIST_TOP)).max(px(0.)))
            .overflow_y_scroll()
            .when(section == LibrarySection::Downloads, |list| list.track_scroll(&self.library.download_scroll))
            .flex()
            .flex_col();
        for row in rows {
            list = list.child(match row {
                Row::Header(title) => div()
                    .flex_none()
                    .relative()
                    .w(px(list_width))
                    .h(px(HEADER_HEIGHT))
                    // The date or week above its rows.
                    .child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .top(px(8.))
                            .w(px(list_width - 24.))
                            .h(px(15.))
                            .text_size(px(12.))
                            .line_height(line(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.library_section_text)
                            .child(title),
                    )
                    .into_any_element(),
                Row::Pictures(pair) => self.render_media_row(&pair, list_width, theme, cx),
                Row::Easels(pair) => self.render_easel_row(&pair, list_width, theme, window, cx),
                Row::Download(download) => self.render_download_row(&download, list_width, theme, window, cx),
                Row::Archived(entry) => self.render_archived_row(entry, list_width, theme, window, cx),
                Row::Boost(boost) => self.render_boost_row(&boost, list_width, theme, window, cx),
                Row::Mobile(tab) => self.render_mobile_row(tab, list_width, theme, window, cx),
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
        let fill = theme.library_card_fill;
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
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_media_menu(reveal.clone(), event.position, window, cx);
                        }),
                    ),
            );
        }
        row.into_any_element()
    }

    /// Only the capture store owns its pictures. Other folders offer Reveal alone.
    fn show_media_menu(
        &mut self,
        path: std::path::PathBuf,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let file = path.to_string_lossy();
            let capture = super::media::captures_directory().and_then(|directory| {
                let store = openarc_core::captures::CoreCaptureStore::new(directory.to_string_lossy().into_owned());
                store.capture_for_file(file.to_string()).map(|capture| (store, capture))
            });
            let url = capture.as_ref().and_then(|(_, item)| capture_url(item.page_url.as_deref()));
            let mut menu = vec![];
            let mut delete_index = None;
            if capture.is_some() {
                menu.push(MenuItem::new(ts("browser.library.capture.copy_url"), url.is_some()));
                menu.push(MenuItem::new(ts("browser.library.capture.open_url"), url.is_some()));
                for (service, title) in openarc_native::file_share_services(&file).into_iter().rev() {
                    menu.push(MenuItem { share_file: Some((file.to_string(), service)), ..MenuItem::new(title, true) });
                }
                delete_index = Some(menu.len());
                menu.push(MenuItem::new(ts("browser.library.capture.delete"), true));
                menu.push(MenuItem::separator());
            }
            let reveal_index = menu.len();
            menu.push(MenuItem::new(ts("browser.downloads.reveal"), true));
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            if chosen == reveal_index {
                cx.update(|_, cx| cx.reveal_path(&path)).ok();
            } else if Some(chosen) == delete_index {
                let Some((store, item)) = capture else { return };
                let question = openarc_native::Confirmation {
                    title: ts("browser.library.capture.delete_title"),
                    message: ts("browser.library.capture.delete_detail"),
                    confirm: ts("browser.menu.delete"),
                    cancel: ts("browser.action.cancel"),
                    suppression: None,
                };
                if crate::ui::dialogs::confirm_removal(cx, &question, "trash").await.0
                    && store.capture_for_file(file.to_string()).as_ref() == Some(&item)
                {
                    store.delete(item);
                    this.update(cx, |this, cx| {
                        this.library.thumbnails.remove(&path);
                        this.library.media.forget();
                        cx.notify();
                    })
                    .ok();
                }
            } else if let Some(url) = url {
                this.update_in(cx, |this, window, cx| match chosen {
                    0 => {
                        this.copy_tab_link(url, None, cx);
                    }
                    1 => this.open_library_url(url, window, cx),
                    _ => {}
                })
                .ok();
            }
        })
        .detach();
    }

    /// A row of Easel cards: a framed panel with the Easel mark over its name; a click opens it, its menu opens or
    /// deletes it.
    fn render_easel_row(
        &mut self,
        pair: &[(String, String)],
        list_width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use super::media::{TILE_GAP, TILE_SIZE};
        let side = TILE_SIZE.min((list_width - 25. - TILE_GAP) / 2.);
        let mut row = div().flex_none().relative().w(px(list_width)).h(px(side + TILE_GAP));
        for (column, (easel_id, title)) in pair.iter().enumerate() {
            let id: SharedString = format!("browser.library.easel.{easel_id}").into();
            let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
            let hover_id = id.clone();
            let (open, menu) = (easel_id.clone(), easel_id.clone());
            // A press draws the card in to 0.97 about its middle, as the Mac app's pressable tiles do.
            let press = window.use_keyed_state(SharedString::from(format!("{id}.press")), cx, |_, _| {
                crate::ui::motion::Animated::new(0.)
            });
            let scale = {
                let press = press.read(cx);
                if press.is_running() {
                    window.request_animation_frame();
                }
                1. - (1. - EASEL_CARD_PRESSED_SCALE) * press.value()
            };
            let mark = symbol("scribble.variable", 18., Weight::Bold);
            // The panel inside the card, 8 pt in; the name sits on its bottom left, the mark just above it.
            let panel = side - 16.;
            let text_width = panel - 17.;
            let lines = theme::text_lines(title, 14., FontWeight::BOLD, text_width, window).clamp(1, 3);
            let text_height = (line(14.) * lines as f32).ceil();
            let title_top = 8. + panel - 10. - f32::from(text_height);
            let (press_down, press_up, press_out) = (press.clone(), press.clone(), press);
            row = row.child(
                div()
                    .scale_content(scale)
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id.clone())
                    .aria_label(SharedString::from(title.clone()))
                    .absolute()
                    .left(px(12. + column as f32 * (side + TILE_GAP)))
                    .top(px(5.5))
                    .size(px(side))
                    .child(div().absolute().inset_0().rounded(px(12.)).bg(theme.library_card_fill))
                    .child(
                        div()
                            .absolute()
                            .left(px(8.))
                            .top(px(8.))
                            .size(px(panel))
                            .rounded(px(8.))
                            .bg(theme.library_easel_panel)
                            .border_1()
                            .border_color(theme.library_easel_panel_edge)
                            .when(hovered, |panel| {
                                panel.child(div().absolute().inset_0().rounded(px(8.)).bg(theme.library_row_hover))
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(16.5))
                            .top(px(title_top - 19.))
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(mark.path.clone())
                                    .w(mark.size.width)
                                    .h(mark.size.height)
                                    .text_color(theme.library_easel_mark),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(16.5))
                            .top(px(title_top))
                            .w(px(text_width))
                            .h(text_height)
                            .overflow_hidden()
                            .text_size(px(14.))
                            .line_height(line(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.library_easel_title)
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(title.clone()),
                    )
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if !*hovered {
                            press_out.update(cx, |press, cx| {
                                press.set(0., Curve::PRESS);
                                cx.notify();
                            });
                        }
                        this.set_hovered_row(&hover_id, *hovered, cx)
                    }))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        press_down.update(cx, |press, cx| {
                            press.set(1., Curve::PRESS);
                            cx.notify();
                        });
                    })
                    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                        press_up.update(cx, |press, cx| {
                            press.set(0., Curve::PRESS);
                            cx.notify();
                        });
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_easel_menu(menu.clone(), event.position, window, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.open_easel(&open, window, cx))),
            );
        }
        row.into_any_element()
    }

    fn show_easel_menu(
        &mut self,
        easel_id: String,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let menu = vec![
                MenuItem::new(ts("browser.easel.open_menu"), true),
                MenuItem::separator(),
                MenuItem::new(t("browser.easel.export_page"), true),
                MenuItem::new(t("browser.easel.export_all"), true),
                MenuItem::separator(),
                MenuItem::new(ts("browser.easel.delete_menu"), true),
            ];
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| match chosen {
                0 => this.open_easel(&easel_id, window, cx),
                2 => {
                    let title =
                        this.easels.borrow_mut().document(&easel_id).map(|document| crate::easels::title(&document));
                    crate::ui::easel_export::export_page(easel_id.clone(), &title.unwrap_or_default(), window, cx);
                }
                3 => {
                    let ids =
                        this.easels.borrow_mut().all_documents().into_iter().map(|document| document.id).collect();
                    crate::ui::easel_export::export_all(ids, window, cx);
                }
                5 => this.confirm_delete_easel(&easel_id, window, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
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
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
        let tint = if selected { theme.library_section_selected_text } else { theme.library_section_text };
        let colors = super::library_icon::Colors {
            outline: if selected { theme.library_section_selected_icon } else { theme.library_section_text },
            fill: theme.library_section_selected_icon_fill,
        };
        if selected
            && let Some((playing, start @ None)) = &mut self.library.icon_motion
            && *playing == section
        {
            *start = Some(crate::clock::Instant::now());
        }
        let picture = self
            .library
            .icon_motion
            .filter(|(playing, _)| selected && *playing == section)
            .and_then(|(_, start)| start)
            .and_then(|start| super::library_icon::picture_at(section, start.elapsed().as_secs_f32()));
        if picture.is_some() {
            window.request_animation_frame();
        } else if self.library.icon_motion.is_some_and(|(playing, _)| playing == section) {
            self.library.icon_motion = None;
        }
        let icon = super::library_icon::image(section, selected, colors, window.scale_factor(), picture);
        let hover_id = id.clone();
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(section.localized_title())
            .aria_selected(selected)
            .absolute()
            .left(px(SECTION_X))
            .top(px(y))
            .w(px(SECTION_SIZE.0))
            .h(px(SECTION_SIZE.1))
            .rounded(px(12.))
            .when(selected || hovered, |button| {
                button.bg(if selected { theme.library_section_selected } else { theme.library_section_hover })
            })
            .children(icon.map(|icon| {
                // The icon's middle sits 30.5 pt below the button's top.
                let canvas = super::library_icon::CANVAS;
                gpui::img(icon)
                    .absolute()
                    .left(px((SECTION_SIZE.0 - canvas) / 2.))
                    .top(px(30.5 - canvas / 2.))
                    .size(px(canvas))
            }))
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
                    .font_weight(FontWeight::BOLD)
                    .text_color(tint)
                    .text_center()
                    .child(section.localized_title()),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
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
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
        let progress = (download.state == DownloadState::InProgress && download.total_bytes > 0)
            .then(|| (download.received_bytes as f32 / download.total_bytes as f32).clamp(0., 1.));
        let path = download.path.clone();
        let complete = download.state == DownloadState::Complete && !path.is_empty();
        // A finished download shows the file itself: the picture, or its QuickLook thumbnail, made off the main
        // thread; a file gone from the folder makes none and keeps the icon.
        let thumbnail =
            complete.then(|| self.download_thumbnail(std::path::Path::new(&path), 24., window, cx)).flatten();
        let icon = thumbnail.unwrap_or_else(|| self.file_icon(&download.file_name, 24., window, theme, cx));
        let hover_id = id.clone();
        let row_width = width - 17.;
        // A download row keeps room for its "…" button, which shows while the pointer is over it.
        let trailing = 33. + MORE_SIZE + 4.;
        let menu_download = download.clone();
        let more_download = download.clone();
        let space_file = complete.then(|| path.clone());
        let more = symbol("ellipsis", 13., Weight::Semibold);
        let row = library_row(
            id,
            download.file_name.clone(),
            download_detail(download),
            div().absolute().left(px(10.)).top(px(16.)).size(px(24.)).child(icon).into_any_element(),
            row_width,
            trailing,
            42.,
            hovered,
            theme,
        )
        .when_some(progress, |row, progress| {
            let track = row_width - 52.;
            row.child(
                div()
                    .absolute()
                    .left(px(44.))
                    .top(px(ROW_HEIGHT - 6.))
                    .w(px(track))
                    .h(px(2.))
                    .bg(theme.row_hover)
                    .child(div().h_full().w(px(track * progress)).bg(theme::accent_color())),
            )
        })
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.set_hovered_row(&hover_id, *hovered, cx);
            // Space previews a finished file while the pointer rests on it.
            if let Some(file) = space_file.as_deref() {
                let files = this.library_viewer_files();
                this.hover_download(std::path::Path::new(file), &files, *hovered);
            }
        }))
        .when(hovered, |row| {
            row.child(
                div()
                    .id(SharedString::from(format!("browser.library.download-more.{}", more_download.id)))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.library.download-more.{}", more_download.id))
                    .aria_label(crate::ui::settings::strings::t("browser.library.more_actions"))
                    .absolute()
                    // Its dots center 28 pt in from the row's end.
                    .left(px(row_width - MORE_SIZE / 2. - 28.25))
                    .top(px((ROW_HEIGHT - MORE_SIZE) / 2.))
                    .size(px(MORE_SIZE))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|button| button.bg(theme.row_hover))
                    .child(
                        svg().path(more.path).w(more.size.width).h(more.size.height).text_color(theme.library_row_more),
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
        // A finished download dragged out of its row leaves a copy wherever it lands, as from the tray.
        .when(complete, |row| {
            let dragged = std::path::PathBuf::from(&path);
            row.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                    this.library_tray.drag_from = Some((dragged.clone(), event.position));
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.library_tray.drag_from = None))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, _| {
                this.drag_file_out(event, window);
            }))
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            if complete {
                let files = this.library_viewer_files();
                this.open_download(std::path::Path::new(&path), &files, window, cx);
            }
        }));
        div().flex_none().relative().w(px(width)).h(px(ROW_HEIGHT)).child(row).into_any_element()
    }

    /// The Library's finished downloads, in its order, as the file viewer goes through them.
    pub(super) fn library_viewer_files(&self) -> Vec<crate::ui::file_viewer::ViewerFile> {
        self.downloads
            .iter()
            .filter(|download| download.state == DownloadState::Complete && !download.path.is_empty())
            .map(|download| crate::ui::file_viewer::ViewerFile {
                path: std::path::PathBuf::from(&download.path),
                title: download.file_name.clone(),
                date: download.date,
            })
            .collect()
    }

    /// The Library, tray and download animation share icon requests, including misses.
    pub(super) fn file_icon(
        &mut self,
        file_name: &str,
        side: f32,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let extension =
            file_name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
        let scale = window.scale_factor();
        let key = (extension.clone(), side.to_bits(), scale.to_bits());
        let image = self
            .library
            .file_icons
            .entry(key.clone())
            .or_insert_with(|| {
                let load = move || {
                    openarc_native::file_icon_png(&extension, f64::from(side), f64::from(scale))
                        .and_then(|png| crate::ui::favicons::decode(&png))
                };
                if cfg!(target_os = "macos") {
                    // The AppKit shim draws through NSGraphicsContext on the main thread.
                    return load();
                }
                cx.spawn(async move |this, cx| {
                    let image = cx.background_executor().spawn(async move { load() }).await;
                    this.update(cx, |this, cx| {
                        this.library.file_icons.insert(key, image);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
                None
            })
            .clone();
        match image {
            Some(image) => gpui::img(image).size_full().into_any_element(),
            None => {
                let icon = symbol("doc", 18., Weight::Regular);
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        svg()
                            .path(icon.path)
                            .w(icon.size.width)
                            .h(icon.size.height)
                            .text_color(theme.library_row_detail),
                    )
                    .into_any_element()
            }
        }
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
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
        let url = entry.tab.url_string.clone();
        // A deleted Space or folder is one row, with its own icon and how many tabs it held.
        let detail = entry.group.as_ref().map_or_else(|| archive_detail(&url), archive_group_detail);
        let host = url
            .split_once("://")
            .map(|(_, rest)| {
                rest.split(['/', '?', '#']).next().unwrap_or_default().trim_start_matches("www.").to_owned()
            })
            .filter(|host| !host.is_empty());
        let title = entry.title.clone().filter(|title| !title.is_empty()).or(host).unwrap_or_else(|| url.clone());
        let hover_id = id.clone();
        let row_width = width - 17.;
        let restored = entry.clone();
        let menu_entry = entry.clone();
        let glyph = entry.group.as_ref().map(|group| {
            let fallback = if group.kind == openarc_core::sync::model::CoreTabArchiveGroupKind::Space {
                "square.grid.2x2"
            } else {
                "folder"
            };
            let name = group
                .system_image_name
                .clone()
                .filter(|name| !name.starts_with("emoji:") && crate::ui::symbols::exists(name))
                .unwrap_or_else(|| fallback.to_owned());
            let glyph = crate::ui::symbols::symbol(&name, 13., crate::ui::symbols::Weight::Regular);
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    gpui::svg()
                        .path(glyph.path)
                        .w(glyph.size.width)
                        .h(glyph.size.height)
                        .text_color(theme.secondary_text),
                )
                .into_any_element()
        });
        let icon = div()
            .absolute()
            .left(px(14.))
            .top(px((ROW_HEIGHT - 16.) / 2.))
            .size(px(16.))
            .child(glyph.unwrap_or_else(|| recorded_icon(&url, theme)))
            .into_any_element();
        let row = library_row(id, title, detail, icon, row_width, 33., 42., hovered, theme)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_archived_menu(menu_entry.clone(), event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.restore_archived(&restored, window, cx) {
                    this.close_library(cx);
                }
            }));
        div().flex_none().relative().w(px(width)).h(px(ROW_HEIGHT)).child(row).into_any_element()
    }

    /// A phone's or tablet's tab (`mobileTabRows`): a click opens it here as an ordinary tab, the phone keeping its
    /// own; its menu opens it or copies its address.
    fn render_mobile_row(
        &mut self,
        tab: openarc_core::sync::model::CoreSyncMobileTabEntry,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id: SharedString = format!("browser.library.mobile.{}", tab.id).into();
        let hovered = self.hovered_row.as_deref() == Some(id.as_ref()) && crate::agent::shows_hover(window);
        let url = tab.record.url_string.clone();
        let detail = archive_detail(&url);
        let title = tab.record.title.clone().unwrap_or_else(|| detail.clone());
        let hover_id = id.clone();
        let icon = div()
            .absolute()
            .left(px(14.))
            .top(px((ROW_HEIGHT - 16.) / 2.))
            .size(px(16.))
            .child(recorded_icon(&url, theme))
            .into_any_element();
        let (open_url, menu_url) = (url.clone(), url);
        let row = library_row(id, title, detail, icon, width - 17., 33., 42., hovered, theme)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_mobile_tab_menu(menu_url.clone(), event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_library_url(&open_url, window, cx)));
        div().flex_none().relative().w(px(width)).h(px(ROW_HEIGHT)).child(row).into_any_element()
    }

    /// Opens a phone's tab here as a new tab, shown, and closes the Library.
    fn open_library_url(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.session.open_tab(url);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        self.close_library(cx);
        cx.notify();
    }

    fn show_mobile_tab_menu(
        &mut self,
        url: String,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let menu = vec![
                MenuItem::new(crate::ui::settings::t("browser.bookmarks.open_new_tab"), true),
                MenuItem::new(crate::ui::settings::t("browser.library.capture.copy_url"), true),
            ];
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| {
                if chosen == 0 {
                    this.open_library_url(&url, window, cx);
                } else {
                    this.copy_tab_link(&url, None, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Restore: the page comes back as a new tab, shown, and leaves the Archive in the same write.
    pub(super) fn restore_archived(
        &mut self,
        entry: &CoreTabArchiveEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.session.selected_space().id.clone();
        if let Some(group) = &entry.group {
            let restored = self.restore_container(group, Some(&entry.id), window, cx).is_some();
            if !restored {
                super::windows::archive_edited(cx);
            }
            return restored;
        }
        let Some(storage) = self.storage.as_deref() else { return false };
        let result = self.session.restore_persisted(storage, &entry.id, |draft| draft.restore_archived_tab(&entry.tab));
        super::windows::archive_edited(cx);
        let tab = match result {
            Ok(Some(tab)) => tab,
            Ok(None) => return false,
            Err(error) => {
                log::error!("restoring the archived tab failed: {error:#}");
                return false;
            }
        };
        self.space_selected(previous, window, cx);
        self.note_restored_tab(tab, cx);
        cx.notify();
        true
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
            let menu = vec![
                MenuItem::new(ts("browser.archive.restore"), true),
                MenuItem::new(ts("browser.menu.delete"), true),
            ];
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            this.update_in(cx, |this, window, cx| {
                if chosen == 0 {
                    this.restore_archived(&entry, window, cx);
                } else if this.storage.as_ref().is_some_and(|storage| storage.remove_archived(&entry.id)) {
                    super::windows::archive_edited(cx);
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
        let reveal = ts("browser.downloads.reveal");
        let items: Vec<(MenuItem, Choice)> = match download.state {
            DownloadState::Complete if exists => vec![
                (
                    MenuItem::new(
                        if image { ts("browser.downloads.open_image") } else { ts("browser.downloads.open") },
                        true,
                    ),
                    Choice::Open,
                ),
                (
                    MenuItem::new(
                        if image { ts("browser.downloads.copy_image") } else { ts("browser.downloads.copy_file") },
                        crate::platform::can_copy_file(image),
                    ),
                    Choice::Copy,
                ),
                (MenuItem::new(reveal, true), Choice::Reveal),
                (MenuItem::separator(), Choice::None),
                (MenuItem::new(ts("browser.downloads.remove_from_list"), true), Choice::Remove),
                (MenuItem::new(trash_title(), true), Choice::Trash),
            ],
            DownloadState::InProgress => {
                let mut items = vec![(MenuItem::new(ts("browser.downloads.cancel"), true), Choice::Cancel)];
                if !path.is_empty() {
                    items.push((MenuItem::new(reveal, true), Choice::Reveal));
                }
                items
            }
            _ => vec![(MenuItem::new(ts("browser.downloads.remove_from_list"), true), Choice::Remove)],
        };
        let id = download.id;
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            this.update(cx, |this, cx| {
                let file = std::path::Path::new(&path);
                match choice {
                    Choice::Open => crate::ui::downloads::open_with_system(file, cx),
                    Choice::Copy => {
                        this.copy_download(file, image, cx);
                    }
                    Choice::Reveal => cx.reveal_path(file),
                    Choice::Remove => this.remove_downloads(Some(id), cx),
                    Choice::Trash => {
                        if openarc_native::move_to_trash(&path) {
                            this.remove_downloads(Some(id), cx);
                        }
                    }
                    Choice::Cancel => this.cancel_download(id, cx),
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
            section.filters().iter().map(|(title, value)| (t(title), value.map(str::to_owned))).collect();
        if section == LibrarySection::Mobile {
            options.push((t("browser.library.filter_all"), None));
            options.extend(
                crate::ui::sync::mobile_groups(self.session.window_profile(), self.is_incognito())
                    .into_iter()
                    .filter_map(|group| Some((group.name?, Some(group.id)))),
            );
        }
        if section == LibrarySection::Archive {
            // The Spaces, then how the tabs closed, apart from them.
            options = std::iter::once((crate::ui::settings::t("browser.library.filter_all"), None))
                .chain(
                    self.session.spaces.iter().map(|space| (space.title.clone(), Some(format!("space:{}", space.id)))),
                )
                .chain(std::iter::once((String::new(), None)))
                .chain(
                    ARCHIVE_CLOSE_FILTERS
                        .iter()
                        .map(|(key, value)| (crate::ui::settings::t(key), Some((*value).to_owned()))),
                )
                .collect();
        }
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = options
                .iter()
                .map(
                    |(title, _)| {
                        if title.is_empty() { MenuItem::separator() } else { MenuItem::new(title.clone(), true) }
                    },
                )
                .collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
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
        let card_height = (f32::from(height) - SPACE_CARD_INSET * 2.).max(0.);
        let order: Vec<String> = self.session.spaces.iter().map(|space| space.id.clone()).collect();
        self.library.cards.check_order(&order);
        self.library.cards.prune();
        if self.library.cards.is_animating() {
            window.request_animation_frame();
        }
        // The place a held card would take, outlined in the insertion line's color under the cards.
        let marker = self.library.cards.marker().map(|x| {
            let color = theme.sidebar_drop_indicator;
            div()
                .absolute()
                .left(px(SPACE_CARD_LEADING + x))
                .top(px(SPACE_CARD_INSET))
                .w(px(SPACE_CARD_WIDTH))
                .h(px(card_height))
                .rounded(px(12.))
                .border(px(2.))
                .border_color(color)
                .bg(gpui::Rgba { a: color.a * 0.08, ..color })
        });
        let mut strip = div()
            .id("browser.library.spaces")
            .absolute()
            .left(px(COLUMN_WIDTH))
            .top(px(0.))
            .w((width - px(COLUMN_WIDTH)).max(px(0.)))
            .h(height)
            .overflow_x_scroll()
            .track_scroll(&self.library.spaces_scroll)
            .flex()
            .flex_row();
        let selected = self.session.selected_space().id.clone();
        // Before the cards, so they are drawn over it; it takes no room in the row.
        strip = strip.child(div().flex_none().relative().w(px(0.)).h(height).children(marker));
        let view = space_drag::StripView {
            scroll: -f32::from(self.library.spaces_scroll.offset().x),
            width: f32::from(width - px(COLUMN_WIDTH)).max(0.),
            height: f32::from(height),
        };
        for (index, space) in self.session.spaces.clone().into_iter().enumerate() {
            let place = self.library.cards.card_place(&space.id, index, view);
            strip = strip.child(div().flex_none().w(px(if index == 0 { SPACE_CARD_LEADING } else { SPACE_CARD_GAP })));
            strip = strip.child(self.render_space_card(
                &space,
                space.id == selected,
                card_height,
                place,
                theme,
                window,
                cx,
            ));
        }
        let plus = symbol("plus", 13., Weight::Semibold);
        strip = strip.child(div().flex_none().w(px(NEW_SPACE_LEADING))).child(
            div().flex_none().relative().w(px(NEW_SPACE_SIZE)).h(height).child(
                div()
                    .id("browser.library.new-space")
                    .role(Role::Button)
                    .accessibility_id("browser.library.new-space")
                    .aria_label(crate::ui::settings::strings::t("browser.dock_menu.new_space"))
                    .absolute()
                    .top((height - px(NEW_SPACE_SIZE)) / 2.)
                    .size(px(NEW_SPACE_SIZE))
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
        let dragging = self.library.cards.is_pressed();
        strip
            .child(div().flex_none().w(px(NEW_SPACE_TRAILING)))
            .when(dragging, |strip| {
                strip.child(
                    gpui::canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let moved = browser.clone();
                            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                if phase == gpui::DispatchPhase::Bubble {
                                    moved.update(cx, |this, cx| this.card_pointer(event.position, false, cx)).ok();
                                }
                            });
                            let up = browser.clone();
                            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                                if phase == gpui::DispatchPhase::Bubble && event.button == MouseButton::Left {
                                    up.update(cx, |this, cx| this.card_pointer(event.position, true, cx)).ok();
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

    #[allow(clippy::too_many_arguments)]
    fn render_space_card(
        &mut self,
        space: &openarc_core::sync::model::CoreSpaceSnapshot,
        selected: bool,
        height: f32,
        place: space_drag::CardPlace,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const ROW_STEP: f32 = 41.;
        /// The header line's middle, and the first row's, below the card's top.
        const HEADER_CENTER: f32 = 33.;
        const FIRST_ROW_CENTER: f32 = 72.;
        let space_theme = space_theme::theme(space);
        let card_theme = space_theme.as_ref().map_or(*theme, |space| space_theme::sidebar_theme(space, theme.dark));
        let text = card_theme.sidebar_row_text;
        let background = space_theme.as_ref().and_then(|space_theme| {
            let dark = space_theme::draws_dark(space_theme, theme.dark);
            space_theme::gradient(space_theme, SPACE_CARD_WIDTH / height.max(1.), dark).map(|(image, _, _)| image)
        });
        let id: SharedString = format!("browser.library.space.{}", space.id).into();
        let space_id = space.id.clone();
        let (theme_space, more_space, menu_space) = (space.id.clone(), space.id.clone(), space.id.clone());
        let rows = self.session.rows(&space.id);
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut y = FIRST_ROW_CENTER - 10.;
        let row_line = |title: String, icon: AnyElement, folder: bool, y: f32| {
            div()
                .absolute()
                .left(px(16.))
                .top(px(y))
                .w(px(SPACE_CARD_WIDTH - 32.))
                .h(px(20.))
                .child(div().absolute().left(px(0.)).top(px(2.)).size(px(16.)).child(icon))
                .child(
                    div()
                        .absolute()
                        .left(px(28.))
                        .top(px(1.))
                        .w(px(SPACE_CARD_WIDTH - 32. - 28.))
                        .h(px(18.))
                        .text_size(px(14.))
                        .line_height(line(14.))
                        .when(folder, |label| label.font_weight(FontWeight::MEDIUM))
                        .text_color(text)
                        .truncate()
                        .child(title),
                )
                .into_any_element()
        };
        let fits = |top: f32, h: f32| top + h <= height - 44.;
        // A tab's icon by what its page did (its own, its site's recorded one, or the icon service's), or a globe
        // without one, as `BrowserFaviconNSView` draws a tab's `faviconURL` on a card.
        let card_icon = |url: &str, tab: &str| match crate::ui::favicons::tab_icon(url, Some(tab)) {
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
                    if fits(y, 20.) {
                        lines.push(row_line(tab.display_title(), card_icon(tab.url(), tab.id()), false, y));
                    }
                    y += ROW_STEP;
                }
                SidebarRow::Folder { title, depth: 0, .. } => {
                    let folder = symbol("folder", 13., Weight::Regular);
                    let icon = div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path(folder.path).w(folder.size.width).h(folder.size.height).text_color(text));
                    if fits(y, 20.) {
                        lines.push(row_line(title.clone(), icon.into_any_element(), true, y));
                    }
                    y += ROW_STEP;
                }
                _ => {}
            }
        }
        if !rows.pinned.is_empty() && !rows.temporary.is_empty() {
            if fits(y + 6., 1.) {
                lines.push(
                    div()
                        .absolute()
                        .left(px(16.))
                        .top(px(y + 6.))
                        .w(px(SPACE_CARD_WIDTH - 32.))
                        .h(px(1.))
                        .bg(card_theme.sidebar_divider)
                        .into_any_element(),
                );
            }
            y += 14.;
        }
        for tab_id in &rows.temporary {
            let Some(tab) = self.session.tab(tab_id) else { continue };
            if fits(y, 20.) {
                lines.push(row_line(tab.display_title(), card_icon(tab.url(), tab.id()), false, y));
            }
            y += ROW_STEP;
        }
        let space_icon =
            crate::ui::icon_picker::icon(&space.system_image_name, 13., Weight::Regular, card_theme.sidebar_dim_text);
        let handle = symbol("arrow.up.and.down.and.arrow.left.and.right", 11., Weight::Medium);
        // The name takes what it needs; the window's profile follows it in a chip 10 pt on, and goes when the name
        // would be left too little room.
        let profile = crate::profiles::profiles()
            .iter()
            .find(|profile| profile.directory_name == self.session.window_profile())
            .map_or_else(|| self.session.window_profile().to_owned(), crate::profiles::name);
        let title_x = 44.;
        let edit_x = SPACE_CARD_WIDTH - 39.25;
        let available = (edit_x - 6. - title_x).max(0.);
        let title_width = (text_width(&space.title, 13., FontWeight::SEMIBOLD, window).ceil() + 4.).min(available);
        let chip_width = 24. + text_width(&profile, 11., FontWeight::SEMIBOLD, window).ceil() + 8.;
        let shows_chip = available - chip_width - 10. >= 40.;
        let shown_title_width = if shows_chip { title_width.min(available - chip_width - 10.) } else { available };
        let chip = shows_chip.then(|| {
            profile_chip(profile, title_x + shown_title_width + 10., HEADER_CENTER - 9., chip_width, &card_theme)
        });
        let press_space = space.id.clone();
        let card = div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(if space.title.is_empty() {
                crate::ui::settings::t("browser.share.kind.space")
            } else {
                space.title.clone()
            })
            .absolute()
            .top(px(SPACE_CARD_INSET))
            .w(px(SPACE_CARD_WIDTH))
            .h(px(height))
            .rounded(px(12.))
            .overflow_hidden()
            // A Space without a color is a faint card over the list; a colored one shows its theme.
            .bg(if background.is_some() { gpui::black().into() } else { theme.library_card_fill })
            .children(background.map(|image| {
                gpui::img(image).absolute().size_full().object_fit(gpui::ObjectFit::Fill).rounded(px(12.))
            }))
            .child(div().absolute().left(px(16.)).top(px(HEADER_CENTER - 8.)).size(px(16.)).child(space_icon))
            .child(
                div()
                    .absolute()
                    .left(px(title_x))
                    .top(px(HEADER_CENTER - 9.))
                    .w(px(shown_title_width))
                    .h(px(18.))
                    .text_size(px(13.))
                    .line_height(line(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(card_theme.sidebar_dim_text)
                    .truncate()
                    .child(space.title.clone()),
            )
            .children(chip)
            .children(lines)
            .child(
                div()
                    .absolute()
                    .left(px(13.5))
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
                    symbol("paintbrush.pointed.fill", 13., Weight::Regular),
                    ts("browser.space.edit_theme_action"),
                    (edit_x, HEADER_CENTER - 12.),
                    6.,
                    card_theme.library_space_card_control,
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
                    symbol("ellipsis", 13.5, Weight::Semibold),
                    ts("browser.library.more_actions"),
                    (SPACE_CARD_WIDTH - 34.5, height - 34.),
                    9.,
                    card_theme.secondary_text,
                    &card_theme,
                )
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_space_menu_from(&more_space, SpaceMenuSource::Library, event.position(), window, cx);
                })),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_space_menu_from(&menu_space, SpaceMenuSource::Library, event.position, window, cx);
                }),
            )
            // The selected Space's card has an accent edge over its picture.
            .when(selected, |card| {
                card.child(
                    div().absolute().size_full().rounded(px(12.)).border(px(1.)).border_color(theme::accent_color()),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| {
                    this.card_pressed(&press_space, event.position);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                // A press that dragged the card, whichever of its ends comes first, opens nothing.
                if this.library.cards.take_dragged() {
                    return;
                }
                this.select_space(&space_id, window, cx);
                this.close_library(cx);
            }));
        div()
            .flex_none()
            .relative()
            .w(px(SPACE_CARD_WIDTH))
            .h(px(SPACE_CARD_INSET * 2. + height))
            .map(|slot| {
                let moved = div().absolute().left(px(place.offset.0)).top(px(place.offset.1)).size_full();
                match place.lifted {
                    // A held card follows the pointer over the others, on the strip's own color so they do not
                    // show through, with the shadow that lifts it; let go, it comes down as it lands.
                    Some((lift, opacity)) => slot.child(
                        gpui::deferred(
                            moved
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(SPACE_CARD_INSET))
                                        .w(px(SPACE_CARD_WIDTH))
                                        .h(px(height))
                                        .rounded(px(12.))
                                        .bg(theme.solid_background)
                                        .shadow(vec![gpui::BoxShadow {
                                            color: gpui::hsla(0., 0., 0., 0.32),
                                            offset: gpui::point(px(0.), px(8.)),
                                            blur_radius: px(14.),
                                            spread_radius: px(0.),
                                            inset: false,
                                        }])
                                        .opacity(lift),
                                )
                                .child(div().absolute().size_full().opacity(opacity).child(card)),
                        )
                        .with_priority(1),
                    ),
                    None => slot.child(moved.child(card)),
                }
            })
            .into_any_element()
    }
}

/// A list row, 8 pt in from the list's edge: its icon, a 14 pt name over a 12 pt detail, and a 12 pt hover fill
/// that brightens the name. Text stops `trailing` short of the row's end, where its controls sit.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
/// A row's site icon as `BrowserLibraryRow` shows it: the page's or its site's recorded icon; a web page without one
/// shows the sidebar's plain square without asking the icon service, and another page its own symbol.
pub(super) fn recorded_icon(url: &str, theme: &Theme) -> AnyElement {
    match crate::ui::favicons::page_or_site_icon(url) {
        Some(image) => gpui::img(image).size_full().into_any_element(),
        None if openarc_core::share::is_web_address(url) => super::sidebar::fallback_icon(theme),
        None => super::sidebar::page_icon(url, theme),
    }
}

pub(super) fn library_row(
    id: SharedString,
    title: String,
    detail: String,
    icon: AnyElement,
    width: f32,
    trailing: f32,
    text_x: f32,
    hovered: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let text_width = (width - text_x - trailing).max(0.);
    div()
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(title.clone())
        .when(!detail.is_empty(), |row| row.aria_value(detail.clone()))
        .absolute()
        .left(px(8.))
        .w(px(width))
        .h(px(ROW_HEIGHT))
        .rounded(px(12.))
        .when(hovered, |row| row.bg(theme.library_row_hover))
        .child(icon)
        .child(
            div()
                .absolute()
                .left(px(text_x))
                .top(px(10.75))
                .w(px(text_width))
                .h(px(17.))
                .text_size(px(14.))
                .line_height(line(14.))
                .text_color(if hovered { theme.library_row_title_hover } else { theme.library_row_title })
                .truncate()
                .child(title),
        )
        .child(
            div()
                .absolute()
                .left(px(text_x))
                .top(px(29.75))
                .w(px(text_width))
                .h(px(15.))
                .text_size(px(12.))
                .line_height(line(12.))
                .text_color(theme.library_row_detail)
                .truncate()
                .child(detail),
        )
}

/// A card's glyph button, 24 pt, with a hover fill.
fn card_button(
    id: &str,
    glyph: crate::ui::symbols::Symbol,
    label: &'static str,
    (x, y): (f32, f32),
    radius: f32,
    color: gpui::Rgba,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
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
        .rounded(px(radius))
        .flex()
        .items_center()
        .justify_center()
        .hover(|button| button.bg(theme.row_hover))
        .child(svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(color))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The width of a line of the interface font.
fn text_width(text: &str, size: f32, weight: FontWeight, window: &mut Window) -> f32 {
    let text: SharedString = text.to_owned().into();
    let font = gpui::Font { weight, ..gpui::font(theme::ui_font_family()) };
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(text, px(size), &[run], None).width)
}

/// A sunken capsule with a smiling avatar and the window profile's name, after a Space card's name.
fn profile_chip(name: String, x: f32, y: f32, width: f32, theme: &Theme) -> AnyElement {
    let (avatar, face) = (theme.library_space_avatar, theme.library_space_avatar_face);
    let face_canvas = gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let origin = bounds.origin;
            let at = |x: f32, y: f32| origin + gpui::point(px(x), px(y));
            // Two eyes and a smile in a 14 pt circle.
            for eye in [7. - 2.4, 7. + 2.4] {
                window.paint_quad(
                    gpui::fill(gpui::Bounds::new(at(eye - 0.7, 3.6), gpui::size(px(1.4), px(2.6))), face)
                        .corner_radii(px(0.7)),
                );
            }
            let mut smile = gpui::PathBuilder::stroke(px(1.2));
            let (cx, cy, radius) = (7., 7.2, 3.6f32);
            let point = |degrees: f32| {
                let angle = degrees.to_radians();
                at(cx + radius * angle.cos(), cy + radius * angle.sin())
            };
            smile.move_to(point(30.));
            for step in 1..=12 {
                smile.line_to(point(30. + 120. * step as f32 / 12.));
            }
            if let Ok(path) = smile.build() {
                window.paint_path(path, face);
            }
        },
    )
    .absolute()
    .left(px(6.))
    .top(px(2.))
    .size(px(14.));
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width))
        .h(px(18.))
        .rounded_full()
        .bg(theme.library_space_chip)
        .child(div().absolute().left(px(6.)).top(px(2.)).size(px(14.)).rounded_full().bg(avatar))
        .child(face_canvas)
        .child(
            div()
                .absolute()
                .left(px(24.))
                .top(px((18. - 13.) / 2.))
                .w(px(width - 30.))
                .text_size(px(11.))
                .line_height(line(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.library_space_card_control)
                .truncate()
                .child(name),
        )
        .into_any_element()
}

/// What a section without rows shows: its symbol, "Nothing here yet!" and a line on how to fill it.
fn render_empty_state(section: LibrarySection, width: f32, height: Pixels, theme: &Theme) -> AnyElement {
    let mid = f32::from(height) / 2.;
    let icon = symbol(section.symbol(), 36., Weight::Light);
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
                .child(crate::ui::settings::strings::t("browser.library.empty_title")),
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
    fn only_media_and_downloads_are_available_outside_spaces() {
        assert_eq!(LibrarySection::available(true), &[LibrarySection::Media, LibrarySection::Downloads]);
        assert_eq!(LibrarySection::available(false), &LibrarySection::ALL);
    }

    #[test]
    fn spaces_that_leave_the_page_too_little_room_move_it_off_the_window_at_its_width() {
        // Room for the page beside the cards: it starts where they end and takes the rest.
        assert_eq!(spaces_page_edges(1400., 744., 240.), (744., 744.));
        assert_eq!(spaces_page_edges(744. + MINIMUM_PAGE, 744., 240.), (744., 744.));
        // Less than that: the page stands past the window's far edge, as wide as beside the sidebar.
        assert_eq!(spaces_page_edges(1400., 1272., 240.), (1400., 240.));
        assert_eq!(spaces_page_edges(1000., 1000., 8.), (1000., 8.));
    }

    #[test]
    fn the_sidebar_is_gone_by_the_middle_of_the_librarys_way_in() {
        assert_eq!(sidebar_opacity_under_library(0.), 1.);
        assert_eq!(sidebar_opacity_under_library(0.125), 0.75);
        assert_eq!(sidebar_opacity_under_library(0.5), 0.);
        assert_eq!(sidebar_opacity_under_library(1.), 0.);
    }

    #[test]
    fn a_swipe_back_closes_the_library_when_quick_or_past_half() {
        assert_eq!(close_swipe_progress(0.), 1.);
        assert_eq!(close_swipe_progress(-WIDTH / 2.), 0.5);
        assert_eq!(close_swipe_progress(-WIDTH * 2.), 0.);
        // A quick swipe closes however short; a slow one only past half the Library's width.
        assert!(close_swipe_closes(-20., 0.2));
        assert!(!close_swipe_closes(-20., 0.8));
        assert!(close_swipe_closes(-WIDTH / 2., 0.8));
        // One that went back to where it began leaves the Library open.
        assert!(!close_swipe_closes(0., 0.1));
    }

    #[test]
    fn mobile_groups_have_one_heading_across_dates_and_none_for_empty_search_results() {
        use openarc_core::sync::{
            mobile_tabs::devices::CoreMobileTabGroup,
            model::{CoreSyncMobileTabEntry, CoreSyncMobileTabRecord},
        };
        let tab = |id: &str, created_at| CoreSyncMobileTabEntry {
            id: id.into(),
            record: CoreSyncMobileTabRecord {
                url_string: format!("https://example.org/{id}"),
                title: None,
                created_at,
                last_activity_at: None,
            },
        };
        let group = CoreMobileTabGroup {
            id: "phone".into(),
            name: Some("iPhone Duo".into()),
            tabs: vec![tab("recent", 86400.), tab("old", 0.)],
        };
        let mut rows = Vec::new();
        append_mobile_rows(&mut rows, group.clone(), "missing");
        assert!(rows.is_empty());
        append_mobile_rows(&mut rows, group, "");
        assert!(matches!(&rows[..], [Row::Header(name), Row::Mobile(a), Row::Mobile(b)]
            if name == "iPhone Duo" && a.id == "recent" && b.id == "old"));
    }

    #[test]
    fn archive_filters_match_close_kind_and_distinguish_space_ids() {
        use openarc_core::sync::model::{CoreTabArchiveCloseKind, CoreTabPlacement, CoreTabSnapshot};
        let mut entry = CoreTabArchiveEntry {
            id: "legacy".into(),
            archived_at: 1.,
            title: None,
            closed_by: None,
            group: None,
            tab: CoreTabSnapshot {
                id: Some("t".into()),
                url_string: "https://example.org/".into(),
                placement: CoreTabPlacement::Temporary,
                space_id: Some("closed:automatic".into()),
                pinned_url_string: None,
                user_title_override: None,
                pinned_folder_id: None,
                pinned_sibling_rank: None,
                last_activity_timestamp: None,
                page_title: None,
                system_image_name: None,
            },
        };
        assert!(archive_entry_matches(&entry, "space:closed:automatic"));
        assert!(archive_entry_matches(&entry, ARCHIVE_CLOSE_FILTERS[0].1));
        assert!(!archive_entry_matches(&entry, ARCHIVE_CLOSE_FILTERS[1].1));
        entry.closed_by = Some(CoreTabArchiveCloseKind::Automatic);
        assert!(archive_entry_matches(&entry, ARCHIVE_CLOSE_FILTERS[1].1));
        assert!(!archive_entry_matches(&entry, ARCHIVE_CLOSE_FILTERS[2].1));
    }

    #[test]
    fn capture_links_are_only_available_for_web_pages() {
        for value in [None, Some(""), Some("file:///tmp/image"), Some("javascript:alert(1)"), Some("https://")] {
            assert_eq!(super::capture_url(value), None);
        }
        for value in ["https://example.org/photo?id=5", "HTTP://example.org/path"] {
            assert_eq!(super::capture_url(Some(value)), Some(value));
        }
    }

    #[test]
    fn archived_addresses_drop_their_scheme_and_www() {
        assert_eq!(archive_detail("https://www.example.com/"), "example.com");
        assert_eq!(archive_detail("https://example.com/a/b?c=1"), "example.com/a/b?c=1");
        assert_eq!(archive_detail("file:///tmp/x"), "file:///tmp/x");
    }

    #[test]
    fn finished_downloads_name_their_kind_and_site() {
        let download = |file_name: &str, url: &str| Download {
            profile_path: None,
            page: Default::default(),
            id: 1,
            file_name: file_name.to_owned(),
            url: url.to_owned(),
            path: String::new(),
            received_bytes: 0,
            total_bytes: 0,
            bytes_per_second: 0,
            state: DownloadState::Complete,
            insecure: false,
            harmful: false,
        };
        assert_eq!(
            download_detail(&download("main.zip", "https://codeload.github.com/a/b/zip/main")),
            "Zip Archive from github.com"
        );
        assert_eq!(
            download_detail(&download("Setup.dmg", "https://www.example.co.uk/x")),
            "Disk Image from example.co.uk"
        );
        assert_eq!(download_detail(&download("notes.txt", "http://[::1]:47731/notes")), "Download from ::1");
        assert_eq!(download_detail(&download("notes.txt", "")), "Download");
        assert_eq!(download_kind("clip.MOV"), "Movie");
    }

    #[test]
    fn archive_and_downloads_group_weeks() {
        let today = 20_428; // Dec 6, 2025
        let heading = |age| day_header(today - age, today);
        assert_eq!(heading(1), "Yesterday");
        assert_eq!(heading(6), "Nov 30, 2025");
        assert_eq!(heading(7), "1 week ago");
        assert_eq!(heading(13), heading(7));
        assert_eq!(heading(14), "2 weeks ago");
        assert_eq!(heading(21), "3 weeks ago");
        assert_eq!(heading(34), "4 weeks ago");
        assert_eq!(heading(35), "Nov 1, 2025");
    }

    #[test]
    fn days_and_kinds_read_as_the_mac_shows_them() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_428), (2025, 12, 6));
        let today = local_day(SystemTime::now());
        assert_eq!(day_header(today, today), "Today");
        assert!(matches_kind("photo.JPG", "image"));
        assert!(matches_kind("paper.pdf", "document"));
        assert!(!matches_kind("paper.pdf", "archive"));
        assert!(matches_kind("anything", "all"));
    }
}

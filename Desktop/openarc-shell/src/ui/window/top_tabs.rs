//! Tabs along the window's top (Settings ▸ Appearance ▸ Tabs ▸ On Top), in place of the docked sidebar. Favorites and
//! pinned tabs stand first as icons, then the Space's other tabs share what is left: they get narrower until only
//! their icons fit, or keep a readable width and scroll. The sidebar stays a click or the window's edge away: it
//! floats out over the page with the Library, the folders and the Spaces.
//!
//! The bar comes in three looks ([`TabsLook`]): tabs that float over the toolbar as the sidebar's rows do, a shown tab
//! joined to the toolbar in the page's color, and one line whose shown tab holds the address. On Windows and Linux the
//! bar lies in the window's own strip (`title_strip.rs`).

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, Context, InteractiveElement as _, MouseButton, PathBuilder, Pixels, Role, SharedString, Window, canvas,
    div, point, prelude::*, px,
};
use openarc_core::sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection};

use super::{
    BrowserWindow, CommandBarAnchor, DraggedTab, NewTab,
    sidebar::{folder_glyph, row_press, set_press, tab_page_icon},
    sidebar_drop::{DropFeedback, DropProposal},
    window_drag::{self, BarPress},
};
use crate::{
    session::{AGENTS_HEADING, SidebarRow, TodayRow},
    ui::{
        chrome_button::{ButtonIcon, ButtonStyle, PressEffect, chrome_button_hovered, chrome_button_with_icon},
        fade::fade_between,
        motion::{Animated, Curve},
        settings::{prefs, t, ts},
        symbols::{Weight, symbol},
        theme::{self, Theme},
        tooltip::{self, TooltipContent},
        window_controls,
    },
};

/// The bar's height where the window has no strip of its own to hold it.
pub(super) const HEIGHT: Pixels = px(42.);
const TAB_HEIGHT: f32 = 32.;
const BUTTON: Pixels = theme::SIDEBAR_CHROME_BUTTON_SIZE;
/// Between two tabs, and around the line that parts the pinned ones from the rest.
const TAB_GAP: f32 = 2.;
const DIVIDER_ROOM: f32 = 13.;
/// A tab of just an icon: a pinned one, or one with no room left for its title.
const ICON_TAB: f32 = 36.;
/// Narrower than this a tab shows only its icon, in its middle.
const TITLED_TAB: f32 = 64.;
const ICON_LEADING: f32 = 10.;
const TITLE_GAP: f32 = 8.;
const CLOSE: f32 = 20.;
/// A joined tab's feet, which round it into the toolbar.
const FOOT: f32 = 8.;
const JOINED_RADIUS: f32 = 10.;
/// Tabs that scroll fade over this width at the bar's ends.
const EDGE_FADE: f32 = 28.;
/// Pinned tabs take at most this share of the bar, and scroll past it.
const PINNED_SHARE: f32 = 0.45;

/// The bar's three looks (`browser.settings.topTabsLook`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabsLook {
    /// Tabs as the sidebar's rows, over the toolbar and the page.
    Floating,
    /// The shown tab grows out of the toolbar, in the page's color.
    Joined,
    /// No toolbar: the shown tab holds the address, with the page's buttons beside the tabs.
    OneLine,
}

impl TabsLook {
    pub(crate) fn stored() -> Self {
        let looks = [Self::Floating, Self::Joined, Self::OneLine];
        let stored = prefs::choice(prefs::key::TOP_TABS_LOOK, &looks.map(Self::value), "floating");
        looks.into_iter().find(|look| look.value() == stored).unwrap_or(Self::Floating)
    }

    pub(crate) fn value(self) -> &'static str {
        match self {
            Self::Floating => "floating",
            Self::Joined => "joined",
            Self::OneLine => "one-line",
        }
    }

    /// The look Settings asks for, `None` with the tabs in the sidebar.
    fn wanted() -> Option<Self> {
        prefs::tabs_on_top().then(Self::stored)
    }
}

/// How wide the tabs may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Limits {
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) shown_min: f32,
    /// The shown tab's own width, whatever the others get (the one that holds the address).
    pub(super) shown_width: Option<f32>,
}

impl Limits {
    fn of(look: TabsLook, scrolls: bool, available: f32) -> Self {
        Self {
            min: if scrolls { 132. } else { ICON_TAB },
            max: 208.,
            shown_min: if scrolls { 132. } else { 112. },
            shown_width: (look == TabsLook::OneLine).then(|| (available * 0.36).clamp(180., 380.)),
        }
    }
}

/// What a place in the bar asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Room {
    Fixed(f32),
    Tab { shown: bool },
}

/// The widths of the places along `available`: the tabs share it evenly within `limits`, the shown one first. Past
/// the least widths they run over the end, and the bar scrolls.
pub(super) fn widths(rooms: &[Room], available: f32, limits: &Limits) -> Vec<f32> {
    let gaps = TAB_GAP * rooms.len().saturating_sub(1) as f32;
    let fixed: f32 = rooms.iter().map(|room| if let Room::Fixed(width) = room { *width } else { 0. }).sum();
    let tabs = rooms.iter().filter(|room| matches!(room, Room::Tab { .. })).count();
    let has_shown = rooms.contains(&Room::Tab { shown: true });
    // Whole half points, so neighbors land on the same pixels as the window's width changes.
    let share = |room: f32, count: usize| (room / count.max(1) as f32 * 2.).floor() / 2.;
    let free = (available - gaps - fixed).max(0.);
    let even = share(free, tabs).clamp(limits.min, limits.max.max(limits.min));
    let shown = limits.shown_width.unwrap_or_else(|| even.max(limits.shown_min));
    let other = if has_shown {
        share(free - shown, tabs - 1).clamp(limits.min, limits.max.max(limits.min))
    } else {
        even
    };
    rooms
        .iter()
        .map(|room| match *room {
            Room::Fixed(width) => width,
            Room::Tab { shown: true } => shown,
            Room::Tab { shown: false } => other,
        })
        .collect()
}

/// Where the places start, one after another.
pub(super) fn starts(widths: &[f32]) -> Vec<f32> {
    let mut x = 0.;
    widths
        .iter()
        .map(|width| {
            let start = x;
            x += width + TAB_GAP;
            start
        })
        .collect()
}

/// The offset that shows `start`..`start + width` whole, `margin` in from the ends, from `offset` in a view `room`
/// wide that can scroll by `reach`.
pub(super) fn revealing(offset: f32, start: f32, width: f32, room: f32, reach: f32, margin: f32) -> f32 {
    let margin = margin.min(((room - width) / 2.).max(0.));
    let low = start + width + margin - room;
    let high = start - margin;
    (if offset < low {
        low
    } else if offset > high {
        high
    } else {
        offset
    })
    .clamp(0., reach.max(0.))
}

/// How many of the other places go before a carried tab that spans `left`..`right`: it takes a neighbor's place once
/// its edge is past the neighbor's middle. `slot` is the place it has now, if it has one there.
pub(super) fn slot_at(
    left: f32,
    right: f32,
    slot: Option<usize>,
    places: impl IntoIterator<Item = (f32, f32)>,
) -> usize {
    let passed = |index: usize| match slot {
        Some(slot) if index < slot => left,
        Some(_) => right,
        None => (left + right) / 2.,
    };
    places.into_iter().enumerate().filter(|(index, (start, width))| start + width / 2. < passed(*index)).count()
}

thread_local! {
    /// A held tab moves in a window's bar, which stands for its drag preview.
    static CARRIES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn carries_tab() -> bool {
    CARRIES.get()
}

/// The bar's two parts: the pinned tabs, which keep their place, and the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Pinned,
    Today,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A tab, or a Split View by its panes.
    Tab { id: String, panes: Vec<String> },
    Folder { id: String, title: String, expanded: bool, dots: bool },
    /// A Tidy Tabs heading.
    Heading { title: String },
}

/// A place in the bar.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    key: String,
    kind: Kind,
    /// The folder or heading it belongs to, whose places share a tray.
    group: Option<String>,
    /// Where a tab let go before it lands; `None` for what takes no drop beside it.
    lands: Option<(CoreSidebarContainer, CoreSidebarItem)>,
}

impl Place {
    fn holds(&self, tab: &str) -> bool {
        matches!(&self.kind, Kind::Tab { id, panes } if id == tab || panes.iter().any(|pane| pane == tab))
    }
}

struct Moving {
    x: Animated,
    width: Animated,
}

/// A carried tab's place: the part, how many of its other places go before it, and the drop there,
/// none where it already is.
#[derive(Clone, Debug, PartialEq)]
struct Carried {
    tab: String,
    part: Part,
    slot: usize,
    drop: Option<DropProposal>,
}

#[derive(Default)]
struct View {
    left: f32,
    room: f32,
    reach: f32,
    offset: Animated,
}

/// The bar's state in a window.
pub(super) struct TopTabs {
    /// The look in this frame, `None` with the tabs in the sidebar.
    look: Option<TabsLook>,
    scrolls: bool,
    places: HashMap<String, Moving>,
    /// The Space and width the places were laid out for: in another one they stand at once.
    laid_out: Option<(String, f32, TabsLook, bool)>,
    pinned: View,
    today: View,
    /// The tab last scrolled to.
    revealed: Option<String>,
    /// The other tabs' width when one was closed: they keep it while the pointer stays, so the next close button
    /// comes under it.
    held_width: Option<f32>,
    other_width: f32,
    carried: Option<Carried>,
    /// Where in the tab it was taken, from the tab's start.
    grab: Option<f32>,
    /// The tab that was only an icon when it was pressed. It grows under the pointer, so it has no close button until
    /// the pointer leaves it: a second press would close it.
    pressed_icon: Option<String>,
    /// The shown tab's middle in the window.
    shown_center: Option<Pixels>,
    /// The floating sidebar was asked for, and the pointer has not come to it yet.
    sidebar_held: bool,
}

impl Default for TopTabs {
    fn default() -> Self {
        Self {
            look: TabsLook::wanted(),
            scrolls: false,
            places: HashMap::new(),
            laid_out: None,
            pinned: View::default(),
            today: View::default(),
            revealed: None,
            held_width: None,
            other_width: 0.,
            carried: None,
            grab: None,
            pressed_icon: None,
            shown_center: None,
            sidebar_held: false,
        }
    }
}

impl TopTabs {
    fn view(&mut self, part: Part) -> &mut View {
        match part {
            Part::Pinned => &mut self.pinned,
            Part::Today => &mut self.today,
        }
    }
}

fn text_width(text: &str, size: Pixels, weight: gpui::FontWeight, window: &Window) -> f32 {
    let line = text.split(['\n', '\r']).next().unwrap_or_default().to_owned();
    let run = gpui::TextRun {
        len: line.len(),
        font: gpui::Font { family: theme::ui_font_family().into(), weight, ..window.text_style().font() },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(line.into(), size, &[run], None).width.into()
}

/// The joined tab: round at its top, its feet curving out into the toolbar under it.
fn joined_shape(width: f32, height: f32, color: gpui::Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (left, top) = (bounds.left() + px(FOOT), bounds.top());
            let (right, bottom) = (left + px(width), top + px(height));
            let (foot, round) = (px(FOOT), px(JOINED_RADIUS.min(width / 2.)));
            let (small, large) = (point(foot, foot), point(round, round));
            let mut path = PathBuilder::fill();
            path.move_to(point(left - foot, bottom));
            path.arc_to(small, px(0.), false, false, point(left, bottom - foot));
            path.line_to(point(left, top + round));
            path.arc_to(large, px(0.), false, true, point(left + round, top));
            path.line_to(point(right - round, top));
            path.arc_to(large, px(0.), false, true, point(right, top + round));
            path.line_to(point(right, bottom - foot));
            path.arc_to(small, px(0.), false, false, point(right + foot, bottom));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .left(px(-FOOT))
    .top_0()
    .w(px(width + 2. * FOOT))
    .h(px(height))
}

impl BrowserWindow {
    /// Reads, for this frame, where Settings puts the tabs. The docked sidebar slides away for a bar and comes back
    /// after it.
    pub(super) fn track_top_tabs(&mut self, cx: &mut Context<Self>) {
        let look = TabsLook::wanted();
        self.top_tabs.scrolls = prefs::top_tabs_scroll();
        if self.top_tabs.look != look {
            if self.top_tabs.look.is_none() || look.is_none() {
                tooltip::dismiss(self, cx);
                self.sidebar_pin = None;
                self.drop_hover_sidebar();
            }
            self.top_tabs.look = look;
        }
        let hidden = if look.is_some() || !self.sidebar_visible { 1. } else { 0. };
        if self.sidebar_hidden.target() != hidden {
            self.sidebar_hidden.set(hidden, Curve::SIDEBAR);
        }
        // What is typed in the sidebar (a name, a new Space) needs it on screen.
        if self.tabs_on_top()
            && (self.space_draft.is_some() || self.renaming_row().is_some())
            && self.hover_sidebar.target() == 0.
        {
            self.hover_sidebar.set(1., Curve::FLOATING_SIDEBAR);
        }
    }

    /// The window shows its tabs along the top. A page in fullscreen covers them.
    pub(super) fn tabs_on_top(&self) -> bool {
        self.top_tabs.look.is_some() && !self.is_page_fullscreen()
    }

    /// The bar's look, whether or not a page covers it.
    pub(super) fn tabs_look(&self) -> Option<TabsLook> {
        self.top_tabs.look
    }

    /// The shown tab stands on the toolbar in its color.
    pub(super) fn joined_tab(&self) -> bool {
        self.top_tabs.look == Some(TabsLook::Joined) && self.shows_site_toolbar() && self.page_toolbar()
    }

    /// The toolbar in the page's color comes right under the tabs, before the bookmarks bar.
    pub(super) fn toolbar_leads(&self) -> bool {
        self.tabs_on_top() && self.shows_site_toolbar() && self.page_toolbar()
    }

    /// Where the loading bar goes: over a joined tab, under any other.
    pub(super) fn loading_place(&self, height: f32) -> Option<(Option<Pixels>, Pixels)> {
        self.tabs_on_top().then(|| {
            let top = if self.joined_tab() { px(2.) } else { self.strip_height() - px(height + 0.5) };
            (self.top_tabs.shown_center, top)
        })
    }

    /// The sidebar stands beside the page or, with a bar, floats out over it.
    pub(super) fn sidebar_shows(&self) -> bool {
        if self.top_tabs.look.is_some() { self.hover_sidebar.target() == 1. } else { self.sidebar_visible }
    }

    /// A floating sidebar asked for by its button or shortcut waits for the pointer to come to it (`inside`) before
    /// the pointer elsewhere may send it away.
    pub(super) fn holds_floating_sidebar(&mut self, inside: bool) -> bool {
        self.top_tabs.sidebar_held &= !inside;
        self.top_tabs.sidebar_held
    }

    /// Shows the sidebar over the page, or sends it away: a bar leaves no place to dock it.
    pub(super) fn toggle_floating_sidebar(&mut self, cx: &mut Context<Self>) {
        self.hover_sidebar_task = None;
        let shown = self.hover_sidebar.target() == 1.;
        self.hover_sidebar.set(if shown { 0. } else { 1. }, Curve::FLOATING_SIDEBAR);
        self.top_tabs.sidebar_held = !shown;
        tooltip::dismiss(self, cx);
        cx.notify();
    }

    /// The bar's element for a tab: its own, or its Split View's.
    pub(super) fn top_tab_id(&self, tab: &str) -> String {
        let panes = self.split_row_members(tab);
        format!("browser.top-tabs.tab.{}", panes.as_ref().map_or(tab, |panes| panes[0].as_str()))
    }

    fn pinned_container(&self, folder_id: Option<String>) -> CoreSidebarContainer {
        CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(self.session.selected_space().id.clone()),
            folder_id,
        }
    }

    fn today_container(&self) -> CoreSidebarContainer {
        CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(self.session.selected_space().id.clone()),
            folder_id: None,
        }
    }

    /// The Favorites and the Space's pinned rows, as the sidebar lists them.
    fn pinned_places(&self) -> Vec<Place> {
        let app = CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
        let mut places: Vec<Place> = self
            .session
            .favorites()
            .into_iter()
            .map(|id| Place {
                key: format!("tab:{id}"),
                lands: Some((app.clone(), CoreSidebarItem::Tab { id: id.clone() })),
                kind: Kind::Tab { panes: vec![id.clone()], id },
                group: None,
            })
            .collect();
        let mut splits = HashSet::new();
        let mut group = None;
        for row in self.session.visible_rows(self.session.selected_space()).0.pinned {
            match row {
                SidebarRow::Folder { id, title, depth, expanded, shows_open_tabs } => {
                    if depth == 0 {
                        group = Some(id.clone());
                    }
                    let parent = self.session.folders.iter().find(|folder| folder.id == id);
                    let parent = parent.and_then(|folder| folder.parent_folder_id.clone());
                    places.push(Place {
                        key: format!("folder:{id}"),
                        group: group.clone(),
                        lands: Some((self.pinned_container(parent), CoreSidebarItem::Folder { id: id.clone() })),
                        kind: Kind::Folder { id, title, expanded, dots: shows_open_tabs && !expanded },
                    });
                }
                SidebarRow::Tab { id, depth } => {
                    if depth == 0 {
                        group = None;
                    }
                    let folder = self.session.tab(&id).and_then(|tab| tab.record.pinned_folder_id.clone());
                    let container = self.pinned_container(folder);
                    places.extend(self.tab_place(id, group.clone(), container, &mut splits));
                }
            }
        }
        places
    }

    /// The Space's other tabs, with their folders and headings.
    fn today_places(&self, cx: &gpui::App) -> Vec<Place> {
        let space = self.session.selected_space().id.clone();
        let agents = crate::agent::owned_tabs(cx);
        let mut splits = HashSet::new();
        let mut group: Option<String> = None;
        let mut places = Vec::new();
        for row in self.session.today_rows_with_agents(&space, &agents, &t("browser.settings.agents_section")) {
            match row {
                TodayRow::Folder { id, title, expanded } => {
                    group = Some(id.clone());
                    places.push(Place {
                        key: format!("folder:{id}"),
                        group: group.clone(),
                        lands: None,
                        kind: Kind::Folder { id, title, expanded, dots: false },
                    });
                }
                TodayRow::Heading { id, title, run } => {
                    group = Some(format!("{id}:{run}"));
                    places.push(Place {
                        key: format!("heading:{id}:{run}"),
                        group: group.clone(),
                        lands: None,
                        kind: Kind::Heading { title },
                    });
                }
                TodayRow::Tab { id, .. } => {
                    let of_agents = group.as_deref() == Some(&format!("{AGENTS_HEADING}:0"));
                    if !of_agents && self.session.today_group_of(&id).is_none() {
                        group = None;
                    }
                    let container = self.today_container();
                    places.extend(self.tab_place(id, group.clone(), container, &mut splits));
                }
            }
        }
        places
    }

    /// A tab's place, or its split's; `None` for a pane whose split already has one.
    fn tab_place(
        &self,
        id: String,
        group: Option<String>,
        container: CoreSidebarContainer,
        splits: &mut HashSet<Vec<String>>,
    ) -> Option<Place> {
        let panes = self.split_row_members(&id);
        if panes.as_ref().is_some_and(|panes| !splits.insert(panes.clone())) {
            return None;
        }
        let first = panes.as_ref().map_or(&id, |panes| &panes[0]).clone();
        Some(Place {
            key: format!("tab:{first}"),
            lands: Some((container, CoreSidebarItem::Tab { id: first })),
            kind: Kind::Tab { panes: panes.unwrap_or_else(|| vec![id.clone()]), id },
            group,
        })
    }

    /// Where a tab let go after `slot` of a part's `places` (the carried one left out) lands.
    fn landing(&self, part: Part, places: &[Place], slot: usize) -> DropProposal {
        let feedback = DropFeedback::Line { y: 0., indent: 0. };
        if part == Part::Today {
            let before = places.iter().skip(slot).find_map(|place| place.lands.clone()).map(|(_, item)| item);
            return DropProposal { container: self.today_container(), before, feedback };
        }
        if let Some((container, item)) = places.get(slot).and_then(|place| place.lands.clone()) {
            return DropProposal { container, before: Some(item), feedback };
        }
        let last = slot.checked_sub(1).and_then(|last| places.get(last)).and_then(|place| place.lands.clone());
        let container = last.map_or_else(|| self.pinned_container(None), |(container, _)| container);
        DropProposal { container, before: None, feedback }
    }

    /// Both parts as this frame shows them, a carried tab in the place it would land.
    fn shown_places(&self, cx: &gpui::App) -> (Vec<Place>, Vec<Place>) {
        let (mut pinned, mut today) = (self.pinned_places(), self.today_places(cx));
        if let Some(carried) = &self.top_tabs.carried {
            let mut taken = None;
            for places in [&mut pinned, &mut today] {
                if let Some(index) = places.iter().position(|place| place.holds(&carried.tab)) {
                    taken = Some(places.remove(index));
                }
            }
            let place = taken.unwrap_or_else(|| Place {
                key: format!("tab:{}", carried.tab),
                kind: Kind::Tab { id: carried.tab.clone(), panes: vec![carried.tab.clone()] },
                group: None,
                lands: None,
            });
            let places = if carried.part == Part::Pinned { &mut pinned } else { &mut today };
            // Between two places of one folder it stands on that folder's tray.
            let slot = carried.slot.min(places.len());
            let around = |index: Option<usize>| index.and_then(|index| places.get(index)?.group.clone());
            let (before, after) = (around(slot.checked_sub(1)), around(Some(slot)));
            let group = before.filter(|group| after.as_ref() == Some(group));
            places.insert(slot, Place { group, ..place });
        }
        (pinned, today)
    }

    /// The tab carried over the bar finds its place there; past the bar it has none.
    fn carry_over_bar(
        &mut self,
        dragged: &DraggedTab,
        position: gpui::Point<Pixels>,
        over: bool,
        cx: &mut Context<Self>,
    ) {
        let carried = over
            .then(|| {
                let today = &self.top_tabs.today;
                let part =
                    if f32::from(position.x) < today.left - DIVIDER_ROOM / 2. { Part::Pinned } else { Part::Today };
                let mut places = if part == Part::Pinned { self.pinned_places() } else { self.today_places(cx) };
                let own = places.iter().position(|place| place.holds(&dragged.tab));
                let carried = self.top_tabs.carried.as_ref().filter(|carried| carried.tab == dragged.tab);
                let current = carried.map_or(own, |carried| (carried.part == part).then_some(carried.slot));
                places.retain(|place| !place.holds(&dragged.tab));
                let view = if part == Part::Pinned { &self.top_tabs.pinned } else { today };
                let width = match part {
                    Part::Pinned => ICON_TAB,
                    Part::Today => self.top_tabs.other_width.max(ICON_TAB),
                };
                let left = self.carried_x(f32::from(position.x) - view.left, width, view.room) + view.offset.value();
                let frames = places.iter().map(|place| {
                    let moving = self.top_tabs.places.get(&place.key);
                    moving.map_or((f32::MAX, 0.), |moving| (moving.x.target(), moving.width.target()))
                });
                let slot = slot_at(left, left + width, current, frames);
                let drop = self.landing(part, &places, slot);
                let moves = self.session.can_drop_tabs_into(
                    &dragged.tab,
                    &dragged.tabs,
                    drop.container.clone(),
                    drop.before.clone(),
                );
                let tab = dragged.tab.clone();
                if moves {
                    return Some(Carried { tab, part, slot, drop: Some(drop) });
                }
                own.map(|slot| Carried { tab, part, slot, drop: None })
            })
            .flatten();
        CARRIES.set(carried.is_some());
        if self.top_tabs.carried != carried {
            self.top_tabs.carried = carried;
            cx.notify();
        }
    }

    /// Where a carried tab `width` wide starts in its part, with the pointer at `x` there.
    fn carried_x(&self, x: f32, width: f32, room: f32) -> f32 {
        let grab = self.top_tabs.grab.unwrap_or(24.).min(width - 10.);
        (x - grab).clamp(0., (room - width).max(0.))
    }

    fn scroll_part(&mut self, part: Part, event: &gpui::ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(40.));
        // A plain wheel turns up and down only.
        let moved = if delta.x.abs() > delta.y.abs() { delta.x } else { delta.y };
        let view = self.top_tabs.view(part);
        if view.reach <= 0. {
            return;
        }
        cx.stop_propagation();
        let offset = (view.offset.value() - f32::from(moved)).clamp(0., view.reach);
        view.offset.jump(offset);
        cx.notify();
    }

    fn part_reach(&self) -> bool {
        self.top_tabs.pinned.reach > 0. || self.top_tabs.today.reach > 0.
    }

    /// The bar over the window's top: the window's buttons, the sidebar's and the Space's, in one line with the page's
    /// buttons, then the tabs.
    pub(super) fn render_top_tabs(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let look = self.top_tabs.look.filter(|_| self.tabs_on_top())?;
        let height = self.strip_height();
        let window_width = f32::from(window.viewport_size().width);
        let button_top = (height - BUTTON) / 2.;
        let step = f32::from(BUTTON) + f32::from(theme::SIDEBAR_CHROME_BUTTON_SPACING);
        let style = ButtonStyle { symbol_weight: Weight::Semibold, ..ButtonStyle::sidebar_navigation(theme) };
        let mut parts: Vec<AnyElement> = Vec::new();
        // The window's own strip has the app's button, the toggle and the window's buttons already.
        let (mut x, end) = if self.has_strip() {
            let (left, width) = self.strip_span(px(0.), window);
            (f32::from(left) - 6., f32::from(left + width))
        } else {
            let mut x = 8.;
            if let Some(controls) = window_controls::window_controls(window, cx) {
                x = 13.;
                let top = (height - theme::WINDOW_CONTROL_SIZE) / 2.;
                parts.push(div().absolute().left(px(x)).top(top).child(controls).into_any_element());
                x += f32::from(window_controls::width()) + 2.;
            }
            // On the side the sidebar comes from.
            let toggle = self.sidebar_toggle(style, theme, window, cx).absolute().top(button_top);
            if self.sidebar_on_right {
                parts.push(toggle.right(px(8.)).into_any_element());
                (x, window_width - 8. - step)
            } else {
                parts.push(toggle.left(px(x)).into_any_element());
                (x + step, window_width - 8.)
            }
        };
        if !self.is_spaceless() && self.session.spaces().len() > 1 {
            let button = self.space_button(style, theme, window, cx);
            parts.push(button.absolute().left(px(x)).top(button_top).into_any_element());
            x += step;
        }
        if look == TabsLook::OneLine {
            for item in ["back", "forward", "reload"] {
                if let Some(button) = self.toolbar_button(item, theme, window, cx) {
                    let side = theme::CHROME_BUTTON_SIZE;
                    parts.push(button.absolute().left(px(x)).top((height - side) / 2.).into_any_element());
                    x += f32::from(side) + 2.;
                }
            }
        }
        x += 6.;
        let mut right = end;
        if look == TabsLook::OneLine {
            let side = theme::CHROME_BUTTON_SIZE;
            for button in self.one_line_buttons(theme, window, cx) {
                right -= f32::from(side);
                parts.push(button.absolute().left(px(right)).top((height - side) / 2.).into_any_element());
                right -= 2.;
            }
        }
        // The list of every tab, once some are out of sight.
        if self.part_reach() {
            right -= f32::from(BUTTON);
            let button = self.all_tabs_button(style, theme, window, cx);
            parts.push(button.absolute().left(px(right)).top(button_top).into_any_element());
        }
        let tabs = self.lay_out_tabs(look, x, right, theme, window, cx);
        Some(
            div()
                .id("browser.top-tabs")
                .role(Role::Group)
                .accessibility_id("browser.top-tabs")
                .aria_label(t("browser.menu.tabs"))
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(height)
                .when(!self.has_strip(), |bar| bar.child(window_drag::area(BarPress::DragOrDoubleClick)))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered && this.top_tabs.held_width.take().is_some() {
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        if !this.is_spaceless() {
                            cx.stop_propagation();
                            let space = this.session.selected_space().id.clone();
                            this.show_space_menu(&space, event.position, window, cx);
                        }
                    }),
                )
                .on_drag_move(cx.listener(|this, event: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                    let dragged = event.drag(cx).clone();
                    let over = event.bounds.contains(&event.event.position);
                    this.carry_over_bar(&dragged, event.event.position, over, cx);
                }))
                .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                    CARRIES.set(false);
                    let Some(carried) = this.top_tabs.carried.take() else { return };
                    let Some(drop) = carried.drop else { return cx.notify() };
                    if this.drop_with_extras(dragged, Some(drop.clone()), window, cx) {
                        return;
                    }
                    this.sidebar_drop = Some(drop);
                    this.drop_in_list(dragged, window, cx);
                }))
                .children(parts)
                .children(tabs)
                .into_any_element(),
        )
    }

    /// The tabs between `left` and `right`, and New Tab after the last one.
    fn lay_out_tabs(
        &mut self,
        look: TabsLook,
        left: f32,
        right: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !cx.has_active_drag() {
            CARRIES.set(false);
            self.top_tabs.carried = None;
            self.top_tabs.grab = None;
        }
        let shown_tab = self.session.shown_tab().map(|tab| tab.id().to_owned()).filter(|_| !self.opens_new_tab());
        let is_shown = |place: &Place| shown_tab.as_ref().is_some_and(|shown| place.holds(shown));
        let (pinned, today) = self.shown_places(cx);
        let plus = f32::from(BUTTON) + 4.;
        // The pinned part: icons, as wide as they need up to their share of the bar.
        let pinned_rooms: Vec<Room> = pinned.iter().map(|place| Room::Fixed(self.pinned_width(place))).collect();
        let pinned_widths = widths(&pinned_rooms, 0., &Limits::of(look, false, 0.));
        let pinned_length = length(&pinned_widths);
        let pinned_room = pinned_length.min(((right - left) * PINNED_SHARE).floor());
        let today_left = left + pinned_room + if pinned.is_empty() { 0. } else { DIVIDER_ROOM };
        let today_room = (right - today_left - plus).max(0.);
        let mut limits = Limits::of(look, self.top_tabs.scrolls, today_room);
        if let Some(held) = self.top_tabs.held_width {
            limits.max = limits.max.min(held.max(limits.min));
        }
        let rooms: Vec<Room> = today
            .iter()
            .map(|place| match &place.kind {
                Kind::Tab { .. } => Room::Tab { shown: is_shown(place) },
                Kind::Folder { title, .. } => {
                    Room::Fixed(33. + text_width(title, px(13.), gpui::FontWeight::SEMIBOLD, window).min(96.) + 10.)
                }
                Kind::Heading { title } => {
                    Room::Fixed(text_width(title, px(11.), gpui::FontWeight::SEMIBOLD, window).min(96.) + 18.)
                }
            })
            .collect();
        let today_widths = widths(&rooms, today_room, &limits);
        if let Some(width) = rooms.iter().zip(&today_widths).find_map(|(room, width)| {
            (*room == Room::Tab { shown: false }).then_some(*width)
        }) {
            self.top_tabs.other_width = width;
        }
        let today_length = length(&today_widths);

        // In another Space, look or width the places stand at once; otherwise they move there.
        let laid_out =
            (self.session.selected_space().id.clone(), right - left, look, self.top_tabs.scrolls);
        let at_once = self.top_tabs.laid_out.as_ref() != Some(&laid_out);
        self.top_tabs.laid_out = Some(laid_out);
        let curve = self.row_curve();
        let mut known = HashSet::new();
        let mut running = false;
        for (places, widths) in [(&pinned, &pinned_widths), (&today, &today_widths)] {
            for ((place, width), start) in places.iter().zip(widths).zip(starts(widths)) {
                known.insert(place.key.clone());
                let moving = self.top_tabs.places.entry(place.key.clone()).or_insert_with(|| Moving {
                    x: Animated::new(start),
                    width: Animated::new(if at_once { *width } else { 0. }),
                });
                if at_once {
                    moving.x.jump(start);
                    moving.width.jump(*width);
                } else {
                    moving.x.set(start, curve);
                    moving.width.set(*width, curve);
                }
                running |= moving.x.is_running() || moving.width.is_running();
            }
        }
        self.top_tabs.places.retain(|key, _| known.contains(key));
        running |= self.move_carried(&pinned, &today, window);

        // Each part scrolls to the shown tab as it comes on screen or its place changes.
        let shown_key = pinned.iter().chain(&today).find(|place| is_shown(place)).map(|place| place.key.clone());
        let reveal = self.top_tabs.revealed != shown_key || at_once;
        self.top_tabs.revealed = shown_key;
        for (part, places, widths, part_left, room, length) in [
            (Part::Pinned, &pinned, &pinned_widths, left, pinned_room, pinned_length),
            (Part::Today, &today, &today_widths, today_left, today_room, today_length),
        ] {
            let target = places
                .iter()
                .zip(widths)
                .zip(starts(widths))
                .find(|((place, _), _)| is_shown(place))
                .map(|((_, width), start)| (start, *width));
            let view = self.top_tabs.view(part);
            (view.left, view.room, view.reach) = (part_left, room, (length - room).max(0.));
            if view.reach < 0.5 {
                view.reach = 0.;
            }
            let offset = view.offset.target().clamp(0., view.reach);
            let offset = match target.filter(|_| reveal) {
                Some((start, width)) => revealing(offset, start, width, room, view.reach, EDGE_FADE + 8.),
                None => offset,
            };
            if at_once {
                view.offset.jump(offset);
            } else if offset != view.offset.target() {
                view.offset.set(offset, Curve::ROW_LIST);
            }
            running |= view.offset.is_running();
        }
        if running {
            window.request_animation_frame();
        }

        self.top_tabs.shown_center = None;
        let mut parts = vec![
            self.render_part(Part::Pinned, &pinned, shown_tab.as_deref(), look, theme, window, cx),
            self.render_part(Part::Today, &today, shown_tab.as_deref(), look, theme, window, cx),
        ];
        let height = f32::from(self.strip_height());
        if !pinned.is_empty() {
            let line = div()
                .absolute()
                .left(px(today_left - (DIVIDER_ROOM + 1.) / 2.))
                .top(px((height - 18.) / 2.))
                .w(px(1.))
                .h(px(18.))
                .bg(theme.row_selected);
            parts.push(line.into_any_element());
        }
        let last = today.last().and_then(|place| self.top_tabs.places.get(&place.key));
        let end = last.map_or(0., |last| last.x.value() + last.width.value() + 4.).min(today_room + 4.);
        parts.push(self.plus_button(theme, window, cx).absolute().left(px(today_left + end)).into_any_element());
        parts
    }

    /// Keeps a carried tab under the pointer, and brings the tabs past the bar's end to it; whether they still move.
    fn move_carried(&mut self, pinned: &[Place], today: &[Place], window: &Window) -> bool {
        let Some(carried) = &self.top_tabs.carried else { return false };
        let places = if carried.part == Part::Pinned { pinned } else { today };
        let Some(key) = places.iter().find(|place| place.holds(&carried.tab)).map(|place| place.key.clone()) else {
            return false;
        };
        let view = if carried.part == Part::Pinned { &self.top_tabs.pinned } else { &self.top_tabs.today };
        let (part, room, reach, offset) = (carried.part, view.room, view.reach, view.offset.value());
        let pointer = f32::from(window.mouse_position().x) - view.left;
        let width = self.top_tabs.places[&key].width.value();
        let x = self.carried_x(pointer, width, room);
        let step = if x < 1. { -8. } else if x > room - width - 1. { 8. } else { 0. };
        let scrolled = (offset + step).clamp(0., reach);
        if scrolled != offset {
            self.top_tabs.view(part).offset.jump(scrolled);
        }
        if let Some(moving) = self.top_tabs.places.get_mut(&key) {
            moving.x.jump(x + scrolled);
        }
        scrolled != offset
    }

    fn pinned_width(&self, place: &Place) -> f32 {
        match &place.kind {
            Kind::Tab { panes, .. } => ICON_TAB + 18. * (panes.len().saturating_sub(1)) as f32,
            _ => ICON_TAB,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_part(
        &mut self,
        part: Part,
        places: &[Place],
        shown: Option<&str>,
        look: TabsLook,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height = f32::from(self.strip_height());
        let view = self.top_tabs.view(part);
        let (left, room, reach, offset) = (view.left, view.room, view.reach, view.offset.value());
        let frames: Vec<(f32, f32)> = places
            .iter()
            .map(|place| {
                let moving = &self.top_tabs.places[&place.key];
                (moving.x.value() - offset, moving.width.value())
            })
            .collect();
        let is_shown = |place: &Place| shown.is_some_and(|shown| place.holds(shown));
        let tab_top = (height - TAB_HEIGHT) / 2.;
        let mut under: Vec<AnyElement> = Vec::new();
        // The tray of an open folder or a heading, from its first place to its last.
        let mut index = 0;
        while index < places.len() {
            let run = places[index..].iter().take_while(|place| place.group == places[index].group).count();
            if places[index].group.is_some() && run > 1 {
                let (start, _) = frames[index];
                let (last, width) = frames[index + run - 1];
                under.push(
                    div()
                        .absolute()
                        .left(px(FOOT + start))
                        .top(px(tab_top))
                        .w(px((last + width - start).max(0.)))
                        .h(px(TAB_HEIGHT))
                        .rounded(theme::row_radius())
                        .bg(theme.current_url_row)
                        .into_any_element(),
                );
            }
            index += run.max(1);
        }
        // A hairline between two titled tabs that neither show nor have the pointer, clear of the fading ends.
        let quiet = |place: &Place, this: &Self| {
            matches!(place.kind, Kind::Tab { .. })
                && place.group.is_none()
                && !is_shown(place)
                && !this.row_hovered(&place_id(place), window)
        };
        if part == Part::Today {
            for (pair, frame) in places.windows(2).zip(&frames) {
                let end = frame.0 + frame.1;
                let fades = reach > 0. && (end < EDGE_FADE || end > room - EDGE_FADE);
                if frame.1 >= TITLED_TAB && !fades && quiet(&pair[0], self) && quiet(&pair[1], self) {
                    under.push(
                        div()
                            .absolute()
                            .left(px(FOOT + end + (TAB_GAP - 1.) / 2.))
                            .top(px((height - 14.) / 2.))
                            .w(px(1.))
                            .h(px(14.))
                            .bg(theme.row_selected)
                            .into_any_element(),
                    );
                }
            }
        }
        let mut tabs: Vec<AnyElement> = Vec::new();
        let mut over: Option<AnyElement> = None;
        for (place, &(start, width)) in places.iter().zip(&frames) {
            if start + width < -FOOT || start > room + FOOT || width < 1. {
                continue;
            }
            let shown_here = is_shown(place);
            if shown_here {
                let middle = (start + width / 2.).clamp(0., room);
                self.top_tabs.shown_center = Some(px(left + middle));
            }
            let content = match &place.kind {
                Kind::Tab { id, panes } => {
                    self.render_tab(place, id, panes, part, shown_here, start, width, look, theme, window, cx)
                }
                Kind::Folder { id, title, expanded, dots } => self.render_folder(
                    place,
                    (id, title, *expanded, *dots),
                    part == Part::Pinned,
                    width,
                    theme,
                    window,
                    cx,
                ),
                Kind::Heading { title } => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .pl(px(10.))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.sidebar_dim_text)
                    .child(div().truncate().child(title.clone()))
                    .into_any_element(),
            };
            let placed = div()
                .absolute()
                .left(px(FOOT + start))
                .top_0()
                .w(px(width))
                .h(px(height))
                .child(div().absolute().left_0().w_full().top(px(tab_top)).h(px(TAB_HEIGHT)).child(content));
            // What scrolls fades at the end it runs past.
            let fade = |x: f32| point(px(left + x), px(0.));
            let placed = if reach > 0. && offset > 0.5 && start < EDGE_FADE {
                fade_between(fade(EDGE_FADE), fade(0.), placed).into_any_element()
            } else if reach > 0. && offset < reach - 0.5 && start + width > room - EDGE_FADE {
                fade_between(fade(room - EDGE_FADE), fade(room), placed).into_any_element()
            } else {
                placed.into_any_element()
            };
            let held = self.top_tabs.carried.as_ref().is_some_and(|carried| place.holds(&carried.tab));
            if held || (shown_here && over.is_none()) {
                tabs.extend(over.replace(placed));
            } else {
                tabs.push(placed);
            }
        }
        div()
            .id(match part {
                Part::Pinned => "browser.top-tabs.pinned",
                Part::Today => "browser.top-tabs.others",
            })
            .absolute()
            .left(px(left - FOOT))
            .top_0()
            .w(px(room + 2. * FOOT))
            .h(px(height))
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| this.scroll_part(part, event, cx)))
            .children(under)
            .children(tabs)
            .children(over)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tab(
        &mut self,
        place: &Place,
        tab_id: &str,
        panes: &[String],
        part: Part,
        shown: bool,
        start: f32,
        width: f32,
        look: TabsLook,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A split acts through its focused pane while it shows, else through its first.
        let focused = self.session.shown_tab().map(|tab| tab.id().to_owned()).filter(|_| shown);
        let tab_id = focused.filter(|focused| panes.contains(focused)).unwrap_or_else(|| tab_id.to_owned());
        let Some(tab) = self.session.tab(&tab_id) else { return div().into_any_element() };
        let id = place_id(place);
        let hovered = self.row_hovered(&id, window);
        let joined = shown && self.joined_tab();
        // Not while the tab is still growing into its place.
        let one_line = shown && look == TabsLook::OneLine && part == Part::Today && width >= 120.;
        let page_theme = self.page_bar_theme();
        let ink = if joined { &page_theme } else { theme };
        let split = panes.len() > 1;
        let title: SharedString = if split {
            let titles = panes.iter().filter_map(|pane| self.session.tab(pane)).map(|tab| tab.display_title());
            titles.collect::<Vec<_>>().join(" · ").into()
        } else {
            tab.display_title().into()
        };
        let url = tab.url().to_owned();
        let icon_only = part == Part::Pinned || width < TITLED_TAB;
        let picked = !shown && self.is_picked(&tab_id);
        let held = cx.has_active_drag() && self.top_tabs.carried.as_ref().is_some_and(|carried| place.holds(&carried.tab));
        let audible = panes.iter().any(|pane| self.audible.contains(pane));
        let muted = panes.iter().all(|pane| self.muted.contains(pane));
        let unread = self.unread_mail(&tab_id) > 0;
        let (motion, scale) = row_press(&id, window, cx);

        let icon_side = f32::from(theme::FAVICON_SIZE);
        let icons: Vec<AnyElement> = panes
            .iter()
            .filter_map(|pane| self.session.tab(pane))
            .map(|tab| match tab.record.system_image_name.as_deref() {
                Some(name) => crate::ui::icon_picker::icon(name, 14., Weight::Semibold, ink.primary_text),
                None => tab_page_icon(tab.url(), Some(tab.id()), ink),
            })
            .map(|icon| {
                div()
                    .flex_none()
                    .size(px(icon_side))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon)
                    .into_any_element()
            })
            .collect();
        let icons_width = icon_side * icons.len() as f32 + 2. * icons.len().saturating_sub(1) as f32;
        let icon_x = if icon_only { ((width - icons_width) / 2.).max(0.) } else { ICON_LEADING };

        // The close button at the tab's end; one of just an icon shows it in the icon's place, on the shown tab only,
        // so a press meant to show a tab never closes it.
        let grew = self.top_tabs.pressed_icon.as_ref() == Some(&tab_id);
        let closes = hovered && part == Part::Today && !held && (!icon_only || shown) && !one_line && !grew;
        let mut trailing = if closes && !icon_only { CLOSE + 10. } else { ICON_LEADING };
        let close = closes.then(|| {
            let close_id: SharedString = format!("browser.top-tabs.close.{tab_id}").into();
            let mut tip = TooltipContent::new(t("browser.tab.archive_tooltip"));
            if shown {
                tip.keys = vec!["⌘".into(), "W".into()];
            }
            let tip = self.button_tooltip(close_id.clone(), tip, cx);
            let closed = tab_id.clone();
            chrome_button_hovered(
                close_id.clone(),
                "drawn.xmark",
                ButtonStyle {
                    size: px(CLOSE),
                    symbol_size: 10.,
                    swallows_press: true,
                    ..ButtonStyle::sidebar_close(ink)
                },
                PressEffect::None,
                true,
                ink,
                window,
                cx,
                tip,
            )
            .role(Role::Button)
            .accessibility_id(close_id.clone())
            .aria_label(t("browser.tab.close_action"))
            .child(tooltip::anchor(&self.tooltips.anchors, close_id))
            .absolute()
            .top(px((TAB_HEIGHT - CLOSE) / 2.))
            .map(|button| {
                if icon_only { button.left(px((width - CLOSE) / 2.)) } else { button.right(px(6.)) }
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.top_tabs.held_width = Some(this.top_tabs.other_width);
                this.close_tab_asking(&closed, window, cx);
            }))
        });
        let mut title_x = icon_x + icons_width + TITLE_GAP;
        // A tab with sound has a speaker after its icon that mutes it, and one of just an icon a badge that says so.
        let speaker = (audible || muted).then(|| {
            let symbol_name = if muted { "speaker.slash.fill" } else { "speaker.wave.2.fill" };
            if icon_only {
                let glyph = symbol(symbol_name, 7.5, Weight::Bold);
                return div()
                    .absolute()
                    .left(px(icon_x + icons_width - 5.))
                    .top(px(TAB_HEIGHT / 2. + 1.))
                    .size(px(12.))
                    .rounded_full()
                    .bg(ink.solid_background)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui::svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).text_color(ink.primary_text),
                    )
                    .into_any_element();
            }
            let speaker_id: SharedString =
                format!("browser.top-tabs.{}.{tab_id}", if muted { "unmute" } else { "mute" }).into();
            let label = t(if muted { "browser.tab.unmute_action" } else { "browser.tab.mute_action" });
            let tip = self.button_tooltip(speaker_id.clone(), TooltipContent::new(label.clone()), cx);
            let panes = panes.to_vec();
            let left = title_x - 5.;
            title_x += CLOSE;
            chrome_button_hovered(
                speaker_id.clone(),
                symbol_name,
                ButtonStyle { size: px(22.), swallows_press: true, ..ButtonStyle::sidebar_close(ink) },
                PressEffect::None,
                true,
                ink,
                window,
                cx,
                tip,
            )
            .role(Role::Button)
            .accessibility_id(speaker_id.clone())
            .aria_label(label)
            .child(tooltip::anchor(&self.tooltips.anchors, speaker_id))
            .absolute()
            .left(px(left))
            .top(px((TAB_HEIGHT - 22.) / 2.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                for pane in &panes {
                    this.set_tab_muted(pane, !muted, cx);
                }
            }))
            .into_any_element()
        });
        // The tab that holds the address ends with the page's own buttons.
        let mut address_buttons: Vec<AnyElement> = Vec::new();
        if one_line {
            let mut right = 2.;
            for item in ["siteControls", "copyLink"] {
                if item == "copyLink" && !hovered {
                    continue;
                }
                let Some(button) = self.toolbar_button(item, theme, window, cx) else { continue };
                let side = f32::from(theme::CHROME_BUTTON_SIZE);
                if item == "siteControls" {
                    let x = self.top_tabs.view(part).left + start + width - right - side;
                    let top = (f32::from(self.strip_height()) - side) / 2.;
                    let bounds = gpui::Bounds::new(point(px(x), px(top)), gpui::size(px(side), px(side)));
                    self.bars.laid_out = vec![(item.to_owned(), bounds)];
                }
                address_buttons.push(
                    button
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .absolute()
                        .right(px(right))
                        .top(px((TAB_HEIGHT - side) / 2.))
                        .into_any_element(),
                );
                right += side;
            }
            trailing = right + 4.;
        }
        let dangerous =
            one_line && self.tab_security(&tab_id) == openarc_core::web::security::CorePageSecurity::Dangerous;
        let lock = dangerous.then(|| {
            let glyph = symbol("lock.slash.fill", 11., Weight::Semibold);
            let lock = gpui::svg()
                .path(glyph.path)
                .absolute()
                .left(px(title_x))
                .top((px(TAB_HEIGHT) - glyph.size.height) / 2.)
                .w(glyph.size.width)
                .h(glyph.size.height)
                .text_color(theme::system_red(theme.dark));
            title_x += f32::from(glyph.size.width) + 5.;
            lock
        });
        let label: SharedString = if one_line { self.toolbar_title().into() } else { title.clone() };
        let title_width = width - title_x - trailing;
        let text = (!icon_only && title_width > 6.).then(|| {
            div()
                .absolute()
                .left(px(title_x))
                .top(px((TAB_HEIGHT - 17.) / 2.))
                .w(px(title_width))
                .h(px(17.))
                .text_size(px(13.))
                .whitespace_nowrap()
                .when_some(theme::row_font_family(cx), |title, family| title.font_family(family))
                .when(shown, |title| title.font_weight(gpui::FontWeight::MEDIUM))
                .text_color(if joined || one_line { ink.current_url_text } else { ink.sidebar_row_text })
                .child(super::row_title::row_title(label, px(title_width), px(17.)))
        });

        let fill = if joined {
            None
        } else if shown {
            Some(theme.row_selected)
        } else if picked {
            let a = theme.row_selected.a * super::sidebar_pick::PICKED_FILL_SCALE;
            Some(gpui::Rgba { a, ..theme.row_selected })
        } else if held {
            Some(theme.row_hover)
        } else {
            hovered.then_some(theme.row_hover)
        };
        // The window's color under a carried tab.
        let ground = if held {
            let middle = self.top_tabs.view(part).left + start + width / 2.;
            let tints = self.theme_tints_at(theme, window.viewport_size(), point(px(middle), HEIGHT / 2.));
            tints.into_iter().fold(theme.solid_background, |ground, tint| crate::ui::space_theme::over(tint, ground))
        } else {
            theme.solid_background
        };
        let bar_height = f32::from(self.strip_height());
        let shape_top = (bar_height - TAB_HEIGHT) / 2.;
        let shape = joined.then(|| {
            div()
                .absolute()
                .left_0()
                .top_0()
                .w_full()
                .h(px(bar_height - shape_top))
                .child(joined_shape(width, bar_height - shape_top, self.toolbar_color()))
        });
        let carried_tabs = self.drag_tabs_of(&tab_id);
        let dragged = DraggedTab {
            incognito: self.is_incognito(),
            tab: tab_id.clone(),
            tabs: if split { panes.to_vec() } else { carried_tabs.tab_ids },
            source: cx.entity_id(),
            title: title.clone(),
            url,
            width: px(width.max(120.)),
            tile: icon_only.then(|| gpui::size(px(ICON_TAB), px(TAB_HEIGHT))),
        };
        let mut tip = TooltipContent::new(title.clone());
        if !one_line && self.session.tab(&tab_id).is_some_and(|tab| !tab.display_url().is_empty()) {
            tip.caption = self.session.tab(&tab_id).map(|tab| tab.display_url().into());
        }
        let tip = self.button_tooltip(id.clone(), tip, cx);
        let (hover_id, hover_tab) = (id.clone(), tab_id.clone());
        let (press_id, click_id, menu_id, middle_id) =
            (tab_id.clone(), tab_id.clone(), tab_id.clone(), tab_id.clone());
        let menu_panes = panes.to_vec();
        let hides_icon = closes && icon_only;
        div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id.clone())
            .aria_label(title)
            .when(shown || picked, |tab| tab.aria_selected(true))
            .relative()
            .size_full()
            .children(shape)
            .child(
                div()
                    .scale_content(scale)
                    .absolute()
                    .inset_0()
                    .when_some(fill, |tab, fill| {
                        // A carried tab covers the ones it passes.
                        let card = |fill| div().absolute().inset_0().rounded(theme::row_radius()).bg(fill);
                        tab.when(held, |tab| {
                            let shadow = gpui::BoxShadow {
                                color: gpui::hsla(0., 0., 0., 0.18),
                                offset: point(px(0.), px(2.)),
                                blur_radius: px(8.),
                                spread_radius: px(0.),
                                inset: false,
                            };
                            tab.child(card(ground).shadow(vec![shadow]))
                        })
                        .child(card(fill))
                    })
                    .when(!hides_icon, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left(px(icon_x))
                                .top(px((TAB_HEIGHT - icon_side) / 2.))
                                .flex()
                                .gap(px(2.))
                                .children(icons),
                        )
                    })
                    .children(lock)
                    .children(text)
                    // Unread mail: the sidebar's red dot, at the icon's corner.
                    .when(unread, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left(px(icon_x + icon_side - 4.))
                                .top(px((TAB_HEIGHT - icon_side) / 2. - 2.))
                                .size(px(7.))
                                .rounded_full()
                                .bg(theme::system_red(theme.dark)),
                        )
                    }),
            )
            .children(speaker.filter(|_| !hides_icon))
            .children(close)
            .children(address_buttons)
            .child(tooltip::anchor(&self.tooltips.anchors, id))
            .when(one_line, |tab| {
                tab.child(tooltip::anchor(&self.tooltips.anchors, "browser.site-toolbar.url".into()))
            })
            .on_hover({
                let browser = cx.entity().downgrade();
                move |hovered, window, cx| {
                    browser
                        .update(cx, |this, cx| {
                            if !*hovered && this.top_tabs.pressed_icon.as_ref() == Some(&hover_tab) {
                                this.top_tabs.pressed_icon = None;
                            }
                            this.set_hovered_row(&hover_id, *hovered, cx);
                        })
                        .ok();
                    tip(hovered, window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, {
                let motion = motion.clone();
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if icon_only && !shown {
                        this.top_tabs.pressed_icon = Some(press_id.clone());
                    }
                    set_press(&motion, true, cx);
                    tooltip::dismiss(this, cx);
                    this.select_on_press(&press_id, event, window, cx);
                })
            })
            .on_mouse_up(MouseButton::Left, {
                let motion = motion.clone();
                move |_, _, cx| set_press(&motion, false, cx)
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| set_press(&motion, false, cx))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if this.selected_on_press.take().as_deref() == Some(click_id.as_str())
                    || this.pick_on_click(&click_id, &event.modifiers(), cx)
                {
                    return;
                }
                let shown = !this.opens_new_tab() && this.session.shown_tab().is_some_and(|tab| tab.id() == click_id);
                if !shown {
                    this.select_tab(&click_id, window, cx);
                } else if one_line {
                    this.open_location_from_address(CommandBarAnchor::Toolbar, window, cx);
                }
            }))
            // The middle button closes a tab, a pinned one only its page.
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.top_tabs.held_width = Some(this.top_tabs.other_width);
                    this.close_tab_asking(&middle_id, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if menu_panes.len() > 1 {
                        this.show_split_menu(&menu_panes, event.position, window, cx);
                    } else {
                        this.show_tab_menu(&menu_id, event.position, window, cx);
                    }
                }),
            )
            .on_drag(dragged, {
                let browser = cx.entity().downgrade();
                let keeps_pick = carried_tabs.keeps_pick;
                move |dragged, taken, window, cx| {
                    browser
                        .update(cx, |this, cx| {
                            this.top_tabs.grab = Some(taken.x.into());
                            // It starts over the bar: no preview until it leaves.
                            CARRIES.set(true);
                            this.tab_drag_began(&dragged.tab, keeps_pick, window, cx);
                        })
                        .ok();
                    cx.new(|_| dragged.clone())
                }
            })
            .into_any_element()
    }

    /// A folder: its icon, with its title among the Space's other tabs; a press opens it into the bar.
    #[allow(clippy::too_many_arguments)]
    fn render_folder(
        &mut self,
        place: &Place,
        (id, title, expanded, dots): (&str, &str, bool, bool),
        icon_only: bool,
        width: f32,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row_id = place_id(place);
        let hovered = self.row_hovered(&row_id, window);
        let open = self.folder_openness(id, expanded, window);
        let own_icon = self.session.folders.iter().find(|folder| folder.id == id);
        let own_icon = own_icon.and_then(|folder| folder.system_image_name.clone());
        let (motion, scale) = row_press(&row_id, window, cx);
        let tip = self.button_tooltip(row_id.clone(), TooltipContent::new(title.to_owned()), cx);
        let hover_id = row_id.clone();
        let (folder, menu_folder) = (id.to_owned(), id.to_owned());
        let icon_x = if icon_only { (width - 21.) / 2. } else { 7. };
        div()
            .id(row_id.clone())
            .role(Role::Button)
            .accessibility_id(row_id.clone())
            .aria_label(title.to_owned())
            .aria_expanded(expanded)
            .relative()
            .size_full()
            .child(
                div()
                    .scale_content(scale)
                    .absolute()
                    .inset_0()
                    .when(hovered, |tab| {
                        tab.child(div().absolute().inset_0().rounded(theme::row_radius()).bg(theme.row_hover))
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(icon_x))
                            .top(px((TAB_HEIGHT - 21.) / 2.))
                            .size(px(21.))
                            .child(folder_glyph(open, dots, own_icon.as_deref(), theme, cx)),
                    )
                    .when(!icon_only, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left(px(33.))
                                .right(px(8.))
                                .top(px((TAB_HEIGHT - 17.) / 2.))
                                .h(px(17.))
                                .line_height(px(17.))
                                .text_size(px(13.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.sidebar_row_text)
                                .truncate()
                                .child(title.to_owned()),
                        )
                    }),
            )
            .child(tooltip::anchor(&self.tooltips.anchors, row_id))
            .on_hover({
                let browser = cx.entity().downgrade();
                move |hovered, window, cx| {
                    browser.update(cx, |this, cx| this.set_hovered_row(&hover_id, *hovered, cx)).ok();
                    tip(hovered, window, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, {
                let motion = motion.clone();
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    set_press(&motion, true, cx);
                    tooltip::dismiss(this, cx);
                })
            })
            .on_mouse_up(MouseButton::Left, {
                let motion = motion.clone();
                move |_, _, cx| set_press(&motion, false, cx)
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| set_press(&motion, false, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_any_folder_menu(&menu_folder, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_folder(&folder, expanded, cx)))
            .into_any_element()
    }

    fn plus_button(&self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let id = "browser.top-tabs.new-tab";
        let tip = TooltipContent::new(ts("browser.sidebar.new_tab")).keys(&["⌘", "T"]);
        let tip = self.button_tooltip(id, tip, cx);
        let mut style = ButtonStyle::sidebar_navigation(theme);
        if self.opens_new_tab() {
            style.resting_background = Some(theme.row_selected);
        }
        chrome_button_hovered(id, "plus", style, PressEffect::Compress, true, theme, window, cx, tip)
            .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(t("browser.dock_menu.new_tab"))
            .top((self.strip_height() - BUTTON) / 2.)
            .on_mouse_down(MouseButton::Right, {
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_recently_closed_menu(event.position, window, cx);
                })
            })
            .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx)))
    }

    /// The Space shown, by its icon; a press lists the others.
    fn space_button(
        &self,
        style: ButtonStyle,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = "browser.top-tabs.space";
        let space = self.session.selected_space();
        let title = space.title.clone();
        let default_icon = openarc_core::sync::model::default_space_icon();
        let icon =
            if space.system_image_name == default_icon { "space.dot" } else { space.system_image_name.as_str() };
        let icon = crate::ui::icon_picker::icon(icon, theme::SPACE_SYMBOL_SIZE, Weight::Semibold, style.foreground);
        let tip = self.button_tooltip(id, TooltipContent::new(title.clone()), cx);
        chrome_button_with_icon(
            id,
            ButtonIcon::Custom(icon),
            style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(title)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(cx.listener(move |this, _, window, cx| {
            let selected = this.session.selected_space().id.clone();
            let spaces: Vec<_> = this
                .session
                .spaces()
                .iter()
                .map(|space| {
                    let icon = Some(space.system_image_name.clone()).filter(|icon| *icon != default_icon);
                    (space.id.clone(), space.title.clone(), icon, space.id == selected)
                })
                .collect();
            this.pick_from_list("browser.top-tabs.space", spaces, Self::select_space, window, cx);
        }))
    }

    /// Every tab of the bar in a list, for those out of sight.
    fn all_tabs_button(
        &self,
        style: ButtonStyle,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = "browser.top-tabs.all";
        let tip = self.button_tooltip(id, TooltipContent::new(ts("browser.top_tabs.all")), cx);
        chrome_button_hovered(id, "chevron.down", style, PressEffect::Compress, true, theme, window, cx, tip)
            .child(tooltip::anchor(&self.tooltips.anchors, id.into()))
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(t("browser.top_tabs.all"))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, window, cx| {
                let shown = this.session.shown_tab().map(|tab| tab.id().to_owned());
                let places = this.pinned_places().into_iter().chain(this.today_places(cx));
                let tabs = places
                    .filter_map(|place| match place.kind {
                        Kind::Tab { id, .. } => {
                            let title = this.session.tab(&id)?.display_title();
                            let checked = shown.as_ref() == Some(&id);
                            Some((id, title, None, checked))
                        }
                        _ => None,
                    })
                    .collect();
                this.pick_from_list("browser.top-tabs.all", tabs, Self::select_tab, window, cx);
            }))
    }

    /// A menu under the button `id` with one row for each of `rows` (id, title, symbol, checked), and what a pick does.
    fn pick_from_list(
        &mut self,
        id: &'static str,
        rows: Vec<(String, String, Option<String>, bool)>,
        pick: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let Some(button) = self.tooltips.anchors.borrow().get(id).copied() else { return };
        tooltip::dismiss(self, cx);
        cx.spawn_in(window, async move |this, cx| {
            let items: Vec<openarc_native::MenuItem> = rows
                .iter()
                .map(|(_, title, symbol, checked)| {
                    let mut item = openarc_native::MenuItem::new(title.clone(), true);
                    item.checked = *checked;
                    match symbol {
                        Some(symbol) => item.symbol(symbol),
                        None => item,
                    }
                })
                .collect();
            let position = button.bottom_left() + point(px(0.), px(4.));
            let Some(row) = anchor.show(cx, position, &items).await.and_then(|index| rows.get(index)) else { return };
            this.update_in(cx, |this, window, cx| pick(this, &row.0, window, cx)).ok();
        })
        .detach();
    }

    /// The buttons a toolbar would hold past the address, from the bar's end: Chat, then the pinned extensions.
    fn one_line_buttons(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Stateful<gpui::Div>> {
        let mut buttons = Vec::new();
        if self.shows_chat_button(cx) {
            buttons.push(self.toolbar_chat_button(ButtonStyle::toolbar(theme, false), theme, window, cx));
        }
        for extension in self.pinned_extensions.clone().into_iter().rev() {
            buttons.push(self.toolbar_extension_button(extension, theme, window, cx));
        }
        buttons
    }
}

fn length(widths: &[f32]) -> f32 {
    widths.iter().sum::<f32>() + TAB_GAP * widths.len().saturating_sub(1) as f32
}

/// A place's element id: `browser.top-tabs.tab.<tab>`, `browser.top-tabs.folder.<folder>`.
fn place_id(place: &Place) -> SharedString {
    format!("browser.top-tabs.{}", place.key.replacen(':', ".", 1)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHRINKS: Limits = Limits { min: 36., max: 208., shown_min: 112., shown_width: None };
    const SCROLLS: Limits = Limits { min: 132., max: 208., shown_min: 132., shown_width: None };

    fn tabs(count: usize) -> Vec<Room> {
        (0..count).map(|index| Room::Tab { shown: index == 0 }).collect()
    }

    #[test]
    fn a_few_tabs_keep_their_full_width() {
        assert_eq!(widths(&tabs(3), 1000., &SHRINKS), [208., 208., 208.]);
    }

    #[test]
    fn more_tabs_share_the_bar_evenly_and_end_inside_it() {
        let shared = widths(&tabs(8), 1000., &SHRINKS);
        assert!(shared.iter().all(|width| *width == shared[0]));
        let length = length(&shared);
        assert!(length <= 1000. && length > 1000. - 8., "{length}");
    }

    #[test]
    fn the_shown_tab_keeps_room_for_its_title_as_the_others_shrink_to_icons() {
        let shared = widths(&tabs(12), 600., &SHRINKS);
        assert_eq!(shared[0], 112.);
        assert!(shared[1] < 64. && shared[1] >= 36., "{shared:?}");
        assert!(length(&shared) <= 600.);
        // With no room even for the icons they stay whole, and the bar scrolls.
        assert_eq!(widths(&tabs(30), 600., &SHRINKS)[29], 36.);
    }

    #[test]
    fn tabs_that_scroll_stay_readable() {
        let shared = widths(&tabs(20), 900., &SCROLLS);
        assert!(shared.iter().all(|width| *width == 132.));
        assert!(length(&shared) > 900.);
    }

    #[test]
    fn folders_keep_their_width_and_the_tab_with_the_address_its_own() {
        let rooms = [Room::Fixed(90.), Room::Tab { shown: true }, Room::Tab { shown: false }];
        assert_eq!(widths(&rooms, 700., &Limits { shown_width: Some(300.), ..SHRINKS }), [90., 300., 208.]);
        assert_eq!(starts(&[90., 300., 208.]), [0., 92., 394.]);
    }

    #[test]
    fn a_tab_out_of_sight_scrolls_in_with_a_margin_and_one_in_sight_moves_nothing() {
        assert_eq!(revealing(0., 1000., 132., 600., 900., 30.), 562.);
        assert_eq!(revealing(700., 200., 132., 600., 900., 30.), 170.);
        assert_eq!(revealing(100., 300., 132., 600., 900., 30.), 100.);
        // The first and last tabs stop at the ends.
        assert_eq!(revealing(50., 0., 132., 600., 900., 30.), 0.);
        assert_eq!(revealing(0., 1368., 132., 600., 900., 30.), 900.);
    }

    #[test]
    fn a_carried_tab_takes_a_neighbors_place_past_its_middle() {
        // Second of three, with its own gap at 102: it stays until an edge is past a neighbor's middle.
        let places = [(0., 100.), (204., 100.)];
        assert_eq!(slot_at(102., 202., Some(1), places), 1);
        assert_eq!(slot_at(152., 252., Some(1), places), 1);
        assert_eq!(slot_at(156., 256., Some(1), places), 2);
        // The neighbor then stands before it, and a small move back leaves the two so.
        assert_eq!(slot_at(153., 253., Some(2), [(0., 100.), (102., 100.)]), 2);
        assert_eq!(slot_at(48., 148., Some(1), places), 0);
        // One that comes from elsewhere goes by its own middle.
        assert_eq!(slot_at(40., 140., None, places), 1);
        assert_eq!(slot_at(400., 500., None, places), 2);
    }
}

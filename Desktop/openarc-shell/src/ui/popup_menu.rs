//! Context menus on Windows and Linux, where macOS shows the system's `NSMenu` ([`crate::platform::MenuAnchor`]) except
//! for a menu an agent opens (`openarc ui`), which is one of these there too: the system's takes no input from the app.
//! A page is a child window there that covers whatever GPUI draws under it, so each menu (and each submenu) is a
//! pop-up window of its own over the browser window, drawn as the platform draws its menus: Windows 11's menus
//! (8 pt corners, 32 pt rows with 4 pt rounded highlights, Segoe UI 14 pt) and GNOME's popover menus (12 pt corners,
//! 30 pt rows with 6 pt rounded highlights). The arrows, Home, End, Return, Space, Escape and a row's first letter
//! choose with the keyboard, as both systems' menus do; a click elsewhere, or the window going to the background,
//! closes the menu with no choice.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, FocusHandle, Font, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels, Point, Render, Rgba,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, TextRun, Toggled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions, div, point, px, size,
};
use openarc_native::MenuItem;

use super::{symbols::Weight, theme};
use crate::clock::Instant;

/// One row of a menu, with the items nested under it (its submenu).
#[derive(Clone)]
struct Entry {
    /// The item's index in the list the caller gave.
    index: usize,
    item: MenuItem,
    children: Rc<Vec<Entry>>,
    /// The item shown in its place while Alt is held ([`MenuItem::alternate`]).
    alternate: Option<Rc<Entry>>,
    /// The item's own picture ([`MenuItem::image`]), decoded once.
    picture: Option<std::sync::Arc<gpui::RenderImage>>,
}

impl Entry {
    fn is_separator(&self) -> bool {
        self.item.title.is_none()
    }

    /// Whether the keyboard and the pointer can land on it.
    fn selectable(&self) -> bool {
        !self.is_separator() && !self.item.header && self.item.enabled
    }
}

/// The items as a tree: an item `depth` levels deep goes under the last item one level up, as the Mac's menu
/// nests them. Sharing services, which only the Mac has, are left out, and separators that end up doubled or at
/// an end with them.
fn tree(items: &[MenuItem]) -> Vec<Entry> {
    fn parse(items: &[MenuItem], next: &mut usize, depth: i32) -> Vec<Entry> {
        let mut entries: Vec<Entry> = Vec::new();
        while let Some(item) = items.get(*next) {
            if item.depth < depth {
                break;
            }
            if item.depth > depth {
                let children = parse(items, next, item.depth);
                if let Some(last) = entries.last_mut() {
                    let mut all = (*last.children).clone();
                    all.extend(children);
                    last.children = Rc::new(all);
                }
                continue;
            }
            *next += 1;
            if item.share.is_some() || item.share_file.is_some() {
                continue;
            }
            let picture = item.image.as_deref().and_then(super::favicons::decode);
            let entry =
                Entry { index: *next - 1, item: item.clone(), children: Rc::default(), alternate: None, picture };
            if item.alternate {
                if let Some(last) = entries.last_mut().filter(|last| !last.is_separator()) {
                    last.alternate = Some(Rc::new(entry));
                }
                continue;
            }
            entries.push(entry);
        }
        tidy(entries)
    }
    fn tidy(entries: Vec<Entry>) -> Vec<Entry> {
        let mut kept: Vec<Entry> = Vec::new();
        for entry in entries {
            let entry = Entry { children: Rc::new(tidy((*entry.children).clone())), ..entry };
            if entry.is_separator() && kept.last().is_none_or(Entry::is_separator) {
                continue;
            }
            kept.push(entry);
        }
        while kept.last().is_some_and(Entry::is_separator) {
            kept.pop();
        }
        kept
    }
    parse(items, &mut 0, items.first().map_or(0, |item| item.depth))
}

/// How the platform draws its menus.
#[derive(Clone, Copy)]
struct Style {
    font_size: f32,
    shortcut_size: f32,
    row_height: f32,
    header_height: f32,
    separator_height: f32,
    /// Between the card's edge and the rows.
    padding: f32,
    /// Between the card's edge and a row's highlight.
    highlight_inset: f32,
    radius: f32,
    row_radius: f32,
    /// The text's inset in a row, with or without a column for checkmarks.
    text_inset: f32,
    check_column: f32,
    trailing: f32,
    shortcut_gap: f32,
    min_width: f32,
    background: Rgba,
    border: Rgba,
    text: Rgba,
    disabled: Rgba,
    secondary: Rgba,
    highlight: Rgba,
    separator: Rgba,
}

fn rgba(red: u8, green: u8, blue: u8, alpha: f32) -> Rgba {
    Rgba { r: red as f32 / 255., g: green as f32 / 255., b: blue as f32 / 255., a: alpha }
}

impl Style {
    fn new(dark: bool) -> Self {
        if cfg!(target_os = "windows") {
            Self {
                font_size: 14.,
                shortcut_size: 12.,
                row_height: 32.,
                header_height: 28.,
                separator_height: 9.,
                padding: 4.,
                highlight_inset: 4.,
                radius: 8.,
                row_radius: 4.,
                text_inset: 12.,
                check_column: 32.,
                trailing: 12.,
                shortcut_gap: 32.,
                min_width: 200.,
                background: if dark { rgba(0x2c, 0x2c, 0x2c, 1.) } else { rgba(0xf9, 0xf9, 0xf9, 1.) },
                border: if dark { rgba(0x00, 0x00, 0x00, 0.4) } else { rgba(0x00, 0x00, 0x00, 0.1) },
                text: if dark { rgba(0xff, 0xff, 0xff, 1.) } else { rgba(0x00, 0x00, 0x00, 0.9) },
                disabled: if dark { rgba(0xff, 0xff, 0xff, 0.36) } else { rgba(0x00, 0x00, 0x00, 0.36) },
                secondary: if dark { rgba(0xff, 0xff, 0xff, 0.6) } else { rgba(0x00, 0x00, 0x00, 0.55) },
                highlight: if dark { rgba(0xff, 0xff, 0xff, 0.06) } else { rgba(0x00, 0x00, 0x00, 0.04) },
                separator: if dark { rgba(0xff, 0xff, 0xff, 0.08) } else { rgba(0x00, 0x00, 0x00, 0.08) },
            }
        } else {
            Self {
                font_size: 14.,
                shortcut_size: 14.,
                row_height: 30.,
                header_height: 28.,
                separator_height: 13.,
                padding: 6.,
                highlight_inset: 6.,
                radius: 12.,
                row_radius: 6.,
                text_inset: 12.,
                check_column: 34.,
                trailing: 12.,
                shortcut_gap: 36.,
                min_width: 180.,
                background: if dark { rgba(0x38, 0x38, 0x38, 1.) } else { rgba(0xff, 0xff, 0xff, 1.) },
                border: if dark { rgba(0x00, 0x00, 0x00, 0.5) } else { rgba(0x00, 0x00, 0x00, 0.14) },
                text: if dark { rgba(0xff, 0xff, 0xff, 1.) } else { rgba(0x00, 0x00, 0x00, 0.8) },
                disabled: if dark { rgba(0xff, 0xff, 0xff, 0.5) } else { rgba(0x00, 0x00, 0x00, 0.4) },
                secondary: if dark { rgba(0xff, 0xff, 0xff, 0.55) } else { rgba(0x00, 0x00, 0x00, 0.55) },
                highlight: if dark { rgba(0xff, 0xff, 0xff, 0.1) } else { rgba(0x00, 0x00, 0x00, 0.07) },
                separator: if dark { rgba(0xff, 0xff, 0xff, 0.15) } else { rgba(0x00, 0x00, 0x00, 0.15) },
            }
        }
    }

    fn height_of(&self, entry: &Entry) -> f32 {
        if entry.is_separator() {
            self.separator_height
        } else if entry.item.header {
            self.header_height
        } else {
            self.row_height
        }
    }
}

/// A menu item's shortcut as the platform writes it ("Ctrl+Shift+C").
fn shortcut_label(item: &MenuItem) -> Option<String> {
    let (key, flags) = item.shortcut.as_ref()?;
    let write = if item.own_shortcut { super::shortcut_text::from_own_flags } else { super::shortcut_text::from_flags };
    Some(write(key, *flags)).filter(|label| !label.is_empty())
}

/// Between the card's edge and the titles: room for the checkmarks and the pictures where a row has one.
fn title_inset(entries: &[Entry], style: &Style) -> f32 {
    let marked = |entry: &Entry| entry.item.checked || entry.item.symbol.is_some();
    if pictured(entries) {
        style.check_column + PICTURE_COLUMN
    } else if entries.iter().any(marked) {
        style.check_column
    } else {
        style.text_inset
    }
}

/// The rows' pictures and symbols take a column of their own after the checkmarks, so a checked row shows both.
fn pictured(entries: &[Entry]) -> bool {
    entries.iter().any(|entry| entry.picture.is_some() || (entry.item.checked && entry.item.symbol.is_some()))
}

/// A picture's side in a menu, and the column it takes.
const PICTURE_SIZE: f32 = 16.;
const PICTURE_COLUMN: f32 = 24.;

/// A symbol or an emoji in a row, level with the letters, which stand low in their line.
fn row_symbol(name: &str, color: Rgba) -> impl IntoElement {
    div().mt(px(1.)).child(super::icon_picker::icon(name, SYMBOL_SIZE, Weight::Regular, color))
}

/// How large a row's picture is.
const SYMBOL_SIZE: f32 = 15.;

fn text_width(text: &str, font_size: f32, weight: FontWeight, window: &mut Window) -> f32 {
    let text: SharedString = text.to_owned().into();
    let run = TextRun {
        len: text.len(),
        font: Font { weight, ..gpui::font(theme::ui_font_family()) },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(text, px(font_size), &[run], None).width)
}

thread_local! {
    #[cfg(target_os = "linux")]
    static WAYLAND_MENU: RefCell<std::rc::Weak<MenuRoot>> = const { RefCell::new(std::rc::Weak::new()) };
    /// The menu shown, to close it from elsewhere.
    static CURRENT: RefCell<std::rc::Weak<MenuRoot>> = const { RefCell::new(std::rc::Weak::new()) };
    /// The top level of the menu shown, by title, for the control file's `state`.
    static SHOWN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    /// How many menus have opened: the latest one's number.
    static OPENED: Cell<u64> = const { Cell::new(0) };
    /// The latest menu as a click outside it closes it: its place and when it lost the keyboard.
    static LEFT: Cell<Option<(MenuPlace, Instant)>> = const { Cell::new(None) };
}

/// An ungrabbed Wayland popup keeps mouse presses outside the menu in its owner.
#[cfg(target_os = "linux")]
pub(super) fn dismiss_menu(cx: &mut App) {
    if let Some(root) = WAYLAND_MENU.take().upgrade() {
        if root.answer.borrow().is_none() {
            return;
        }
        LEFT.set(Some((root.place, Instant::now())));
        root.finish(None, cx);
    }
}

pub(crate) fn is_open() -> bool {
    SHOWN.with(|shown| shown.borrow().is_some())
}

/// Closes the menu shown with no choice, as a click elsewhere does.
pub(crate) fn dismiss_shown(cx: &mut App) {
    if let Some(root) = CURRENT.take().upgrade() {
        root.finish(None, cx);
    }
}

/// The titles of the menu shown (separators as "-"), if one is.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn shown() -> Option<Vec<String>> {
    SHOWN.with(|shown| shown.borrow().clone())
}

/// What every window of one menu shares: where the choice goes and the windows to close with it.
/// Where a menu opened: its window and the point in it.
type MenuPlace = (gpui::WindowId, Point<Pixels>);

/// How long after the press that closed a menu its release still counts as the same click.
const CLOSING_CLICK: Duration = Duration::from_millis(600);

/// Whether a menu asked for at `place` is the one the press of this click just closed: a button that shows a menu
/// closes it when clicked again, as a click outside the menu, and its release must not show it again. Asking
/// clears it.
fn closed_by_this_click(place: MenuPlace) -> bool {
    LEFT.take().is_some_and(|(left, at)| left == place && at.elapsed() < CLOSING_CLICK)
}

/// Whether a click elsewhere, or another app, closed the latest menu just now, rather than a choice or Escape.
#[cfg(not(target_os = "macos"))]
pub(super) fn just_left() -> bool {
    LEFT.get().is_some_and(|(_, at)| at.elapsed() < CLOSING_CLICK)
}

struct MenuRoot {
    /// The menu's number among those opened, and where it opened.
    number: u64,
    place: MenuPlace,
    selected: Option<usize>,
    answer: RefCell<Option<async_channel::Sender<Option<usize>>>>,
    windows: RefCell<Vec<AnyWindowHandle>>,
    /// The browser window's own handle (HWND on Windows), which owns every window of the menu.
    owner: *mut std::ffi::c_void,
    owner_origin: Point<Pixels>,
    dark: bool,
    /// Whether only the person chooses from it ([`crate::platform::MenuAnchor::person_only`]).
    person_only: bool,
    /// Whether one of the menu's windows took the keyboard yet: losing it before means nothing.
    was_active: Cell<bool>,
}

impl MenuRoot {
    /// Gives the choice and closes every window of the menu once the update that chose has ended.
    fn finish(self: &Rc<Self>, choice: Option<usize>, cx: &mut App) {
        if self.number == OPENED.get() {
            SHOWN.with(|shown| shown.borrow_mut().take());
        }
        if let Some(answer) = self.answer.borrow_mut().take() {
            answer.try_send(choice).ok();
        }
        let windows = std::mem::take(&mut *self.windows.borrow_mut());
        cx.defer(move |cx| {
            for handle in windows.into_iter().rev() {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            }
        });
    }

    /// Closes the menu when none of its windows has the keyboard any more, as a click elsewhere or another app
    /// taking the front leaves it. Activation moves between the menu's own windows as submenus open, so it looks
    /// a moment later.
    fn check_still_active(self: &Rc<Self>, cx: &mut App) {
        let root = self.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(40)).await;
            cx.update(|cx| {
                if root.answer.borrow().is_none() {
                    return;
                }
                let windows = root.windows.borrow().clone();
                let active = windows
                    .iter()
                    .any(|handle| handle.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false));
                if !active {
                    root.finish(None, cx);
                } else if LEFT.get().is_some_and(|(left, _)| left == root.place) {
                    // The keyboard only moved to a submenu.
                    LEFT.set(None);
                }
            });
        })
        .detach();
    }
}

/// One window of a menu: the top level or a submenu.
pub(crate) struct MenuPanel {
    entries: Rc<Vec<Entry>>,
    style: Style,
    width: f32,
    /// The entry under the pointer or the keyboard's choice.
    highlighted: Option<usize>,
    /// The submenu shown: the entry it belongs to and its window.
    child: Option<(usize, WindowHandle<MenuPanel>)>,
    parent: Option<WindowHandle<MenuPanel>>,
    root: Rc<MenuRoot>,
    focus: FocusHandle,
    scroll: gpui::ScrollHandle,
    /// The row a button went down on, which its release chooses.
    pressed: Option<usize>,
    opened: Instant,
    /// The window's top left on the screen.
    origin: Point<Pixels>,
    /// Whether Alt is held, which shows each row's alternate in its place.
    alt_held: bool,
}

impl MenuPanel {
    /// The row at `position` as it shows now: its alternate while Alt is held.
    fn shown(&self, position: usize) -> Option<&Entry> {
        let entry = self.entries.get(position)?;
        Some(entry.alternate.as_deref().filter(|_| self.alt_held).unwrap_or(entry))
    }

    /// The entry's top within the window.
    fn top_of(&self, position: usize) -> f32 {
        1. + self.style.padding + self.entries[..position].iter().map(|entry| self.style.height_of(entry)).sum::<f32>()
    }

    fn move_highlight(&mut self, forward: bool) {
        let count = self.entries.len();
        if count == 0 {
            return;
        }
        let mut position = self.highlighted.unwrap_or(if forward { count - 1 } else { 0 });
        for _ in 0..count {
            position = if forward { (position + 1) % count } else { (position + count - 1) % count };
            if self.entries[position].selectable() {
                self.highlighted = Some(position);
                return;
            }
        }
    }

    fn close_child(&mut self, cx: &mut App) {
        if let Some((_, handle)) = self.child.take() {
            let any: AnyWindowHandle = handle.into();
            self.root.windows.borrow_mut().retain(|window| *window != any);
            cx.defer(move |cx| {
                handle
                    .update(cx, |panel, window, cx| {
                        panel.close_child(cx);
                        window.remove_window();
                    })
                    .ok();
            });
        }
    }

    /// Opens the entry's submenu beside its row; `focus` gives it the keyboard, with its first row chosen.
    fn open_child(&mut self, position: usize, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.child.as_ref().is_some_and(|(open, _)| *open == position) {
            if focus && let Some((_, handle)) = &self.child {
                handle
                    .update(cx, |panel, window, cx| {
                        panel.highlighted = None;
                        panel.move_highlight(true);
                        window.focus(&panel.focus, cx);
                        if !super::wayland_popups() {
                            window.activate_window();
                        }
                        cx.notify();
                    })
                    .ok();
            }
            return;
        }
        self.close_child(cx);
        let entry = &self.entries[position];
        if entry.children.is_empty() || !entry.item.enabled {
            return;
        }
        let children = entry.children.clone();
        let row = point(self.origin.x + px(self.width - self.style.padding), self.origin.y + px(self.top_of(position)));
        let opened = open_panel(
            children,
            self.root.clone(),
            window.window_handle().downcast::<MenuPanel>(),
            row,
            Some(px(self.width - self.style.padding * 2.)),
            focus,
            window,
            cx,
        );
        if let Some(handle) = opened {
            self.child = Some((position, handle));
        }
    }

    fn choose(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.shown(position) else { return };
        if !entry.selectable() {
            return;
        }
        let (index, has_children) = (entry.index, !entry.children.is_empty());
        if has_children {
            self.open_child(position, true, window, cx);
            return;
        }
        self.root.finish(Some(index), cx);
    }

    /// Closes this submenu and gives its parent the keyboard back.
    fn back_to_parent(&mut self, cx: &mut Context<Self>) {
        let Some(parent) = self.parent else { return };
        parent
            .update(cx, |panel, window, cx| {
                panel.close_child(cx);
                window.focus(&panel.focus, cx);
                if !super::wayland_popups() {
                    window.activate_window();
                }
                cx.notify();
            })
            .ok();
    }

    fn key_down(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        match keystroke.key.as_str() {
            "down" => self.move_highlight(true),
            "up" => self.move_highlight(false),
            "home" => {
                self.highlighted = None;
                self.move_highlight(true);
            }
            "end" => {
                self.highlighted = None;
                self.move_highlight(false);
            }
            "right" => {
                if let Some(position) = self.highlighted {
                    self.open_child(position, true, window, cx);
                }
            }
            "left" => self.back_to_parent(cx),
            "escape" => {
                if self.child.is_some() {
                    // Opened by the pointer: the keyboard is still here.
                    self.close_child(cx);
                } else if self.parent.is_some() {
                    self.back_to_parent(cx);
                } else {
                    self.root.finish(None, cx);
                }
            }
            "enter" | "space" => {
                if let Some(position) = self.highlighted {
                    self.choose(position, window, cx);
                }
            }
            _ => {
                // A row's first letter, as the platforms' menus take one: the next row starting with it.
                // The key's character, or its name where it is one (a key press with no text of its own, as Windows
                // posts a bare key).
                let named = Some(keystroke.key.as_str()).filter(|key| key.chars().count() == 1);
                let Some(typed) = keystroke.key_char.as_deref().or(named).and_then(|typed| typed.chars().next()) else {
                    return;
                };
                if keystroke.modifiers.control || keystroke.modifiers.alt || typed.is_control() {
                    return;
                }
                let typed = typed.to_lowercase().to_string();
                let count = self.entries.len();
                let start = self.highlighted.map_or(0, |position| position + 1);
                let found = (0..count).map(|offset| (start + offset) % count).find(|position| {
                    let entry = &self.entries[*position];
                    entry.selectable()
                        && entry.item.title.as_ref().is_some_and(|title| title.to_lowercase().starts_with(&typed))
                });
                if let Some(position) = found {
                    self.highlighted = Some(position);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn hovered(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.entries[position];
        if !entry.selectable() {
            return;
        }
        let leaf = entry.children.is_empty();
        if self.highlighted != Some(position) {
            // The pointer back in a menu whose submenu has the keyboard: the keyboard comes back with it, so closing
            // the submenu leaves the menu active, not the window under it.
            if self.child.is_some() && !super::wayland_popups() && !window.is_window_active() {
                window.activate_window();
                window.focus(&self.focus, cx);
            }
            self.highlighted = Some(position);
            if leaf {
                self.close_child(cx);
            } else {
                self.open_child(position, false, window, cx);
            }
            cx.notify();
        }
    }
}

impl Render for MenuPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        let leading = title_inset(&self.entries, &style);
        let pictured = pictured(&self.entries);
        let mark_width = if pictured { leading - PICTURE_COLUMN } else { leading };
        let rows = (0..self.entries.len()).filter_map(|position| self.shown(position).map(|entry| (position, entry)));
        let rows = rows.map(|(position, entry)| {
            let height = px(style.height_of(entry));
            if entry.is_separator() {
                return div()
                    .h(height)
                    .flex()
                    .items_center()
                    .px(px(style.highlight_inset))
                    .child(div().h(px(1.)).w_full().bg(style.separator))
                    .into_any_element();
            }
            let title = entry.item.title.clone().unwrap_or_default();
            if entry.item.header {
                return div()
                    .h(height)
                    .flex()
                    .items_center()
                    .pl(px(leading))
                    .text_size(px(style.shortcut_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(style.secondary)
                    .child(title)
                    .into_any_element();
            }
            let enabled = entry.item.enabled;
            let color = if enabled { style.text } else { style.disabled };
            let highlighted = self.highlighted == Some(position) && enabled;
            let trailing = if !entry.children.is_empty() {
                Some(div().text_size(px(style.font_size)).text_color(color).child("›").into_any_element())
            } else {
                shortcut_label(&entry.item).map(|shortcut| {
                    div()
                        .text_size(px(style.shortcut_size))
                        .text_color(if enabled { style.secondary } else { style.disabled })
                        .child(shortcut)
                        .into_any_element()
                })
            };
            let submenu = !entry.children.is_empty();
            let expanded = self.child.is_some_and(|(open, _)| open == position);
            div()
                .id(("menu-row", position))
                .role(Role::MenuItem)
                .aria_label(title.clone())
                .aria_disabled(!enabled)
                .when(entry.item.checked, |row| row.aria_toggled(Toggled::True))
                .when(submenu, |row| row.aria_expanded(expanded))
                .h(height)
                .px(px(style.highlight_inset))
                .child(
                    div()
                        .size_full()
                        .rounded(px(style.row_radius))
                        .when(highlighted, |row| row.bg(style.highlight))
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(
                            div()
                                .w(px(mark_width - style.highlight_inset))
                                .flex()
                                .justify_center()
                                .text_size(px(style.font_size))
                                .text_color(color)
                                .map(|mark| match &entry.item.symbol {
                                    _ if entry.item.checked => mark.child("✓"),
                                    Some(name) if !pictured => mark.items_center().child(row_symbol(name, color)),
                                    _ => mark,
                                }),
                        )
                        .when(pictured, |row| {
                            let picture = entry.picture.clone();
                            let symbol = entry.item.symbol.as_deref().filter(|_| picture.is_none());
                            row.child(
                                div()
                                    .flex_none()
                                    .w(px(PICTURE_COLUMN))
                                    .flex()
                                    .items_center()
                                    .children(picture.map(|picture| gpui::img(picture).size(px(PICTURE_SIZE))))
                                    .children(symbol.map(|name| row_symbol(name, color))),
                            )
                        })
                        .child(div().flex_1().text_size(px(style.font_size)).text_color(color).truncate().child(title))
                        .children(trailing.map(|trailing| {
                            div()
                                .pl(px(style.shortcut_gap))
                                .pr(px(style.trailing - style.highlight_inset))
                                .child(trailing)
                        })),
                )
                .on_mouse_move(cx.listener(move |this, _, window, cx| this.hovered(position, window, cx)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, _| this.pressed = Some(position)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, _| this.pressed = Some(position)))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        if this.pressed.take() == Some(position) {
                            this.choose(position, window, cx);
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        // The release of the press that opened the menu lands here when the menu opened under the
                        // pointer; only a press made in the menu chooses.
                        if this.pressed.take() == Some(position) && this.opened.elapsed() > Duration::from_millis(150) {
                            this.choose(position, window, cx);
                        }
                    }),
                )
                .into_any_element()
        });
        div()
            .id("menu")
            .role(Role::Menu)
            .when(self.root.person_only, |menu| menu.person_only())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.key_down(&event.keystroke, window, cx);
            }))
            .on_modifiers_changed(cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, cx| {
                if this.alt_held != event.modifiers.alt {
                    this.alt_held = event.modifiers.alt;
                    cx.notify();
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(style.background)
            .border_1()
            .border_color(style.border)
            .rounded(crate::platform::popup_card_corner(px(style.radius)))
            .py(px(style.padding))
            .font_family(theme::ui_font_family())
            .children(rows)
    }
}

/// Opens one window of a menu: its top left at `at` (on the screen), or, for a submenu beside its row, flipped to
/// the row's other side `parent_width` away where the screen ends.
#[allow(clippy::too_many_arguments)]
fn open_panel(
    entries: Rc<Vec<Entry>>,
    root: Rc<MenuRoot>,
    parent: Option<WindowHandle<MenuPanel>>,
    at: Point<Pixels>,
    parent_width: Option<Pixels>,
    focus: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<WindowHandle<MenuPanel>> {
    let style = Style::new(root.dark);
    let leading = title_inset(&entries, &style);
    let mut widest = 0f32;
    let alternates = entries.iter().filter_map(|entry| entry.alternate.as_deref());
    for entry in entries.iter().chain(alternates).filter(|entry| !entry.is_separator()) {
        let title = entry.item.title.as_deref().unwrap_or_default();
        let (size, weight) = if entry.item.header {
            (style.shortcut_size, FontWeight::SEMIBOLD)
        } else {
            (style.font_size, FontWeight::NORMAL)
        };
        let mut width = text_width(title, size, weight, window);
        if !entry.children.is_empty() {
            width += style.shortcut_gap + text_width("›", style.font_size, FontWeight::NORMAL, window);
        } else if let Some(shortcut) = shortcut_label(&entry.item) {
            width += style.shortcut_gap + text_width(&shortcut, style.shortcut_size, weight, window);
        }
        widest = widest.max(width);
    }
    let width = (leading + widest.ceil() + style.trailing + 2.).max(style.min_width).min(480.);
    let content: f32 = entries.iter().map(|entry| style.height_of(entry)).sum();
    let mut height = content + style.padding * 2. + 2.;
    let display = window.display(cx);
    let screen = display.as_ref().map(|display| display.visible_bounds());
    let selected = root.selected.filter(|&i| parent.is_none() && i < entries.len());
    let mut origin = match selected {
        Some(index) => at - point(px(1. + leading), px(1. + style.padding + (index as f32 + 0.5) * style.row_height)),
        None => at,
    };
    if let Some(screen) = screen {
        height = height.min(f32::from(screen.size.height) - 16.);
    }
    if let Some(screen) = screen.filter(|_| !super::wayland_popups()) {
        if selected.is_some() {
            origin.x = origin.x.min(screen.right() - px(width));
            origin.y = origin.y.min(screen.bottom() - px(height));
        }
        if origin.x + px(width) > screen.right() {
            origin.x = match parent_width {
                Some(parent_width) => at.x - parent_width - px(width),
                None => at.x - px(width),
            };
        }
        origin.x = origin.x.max(screen.left());
        if origin.y + px(height) > screen.bottom() {
            origin.y = match parent_width {
                Some(_) => screen.bottom() - px(height),
                None => at.y - px(height),
            };
        }
        origin.y = origin.y.max(screen.top());
    }
    if parent.is_some() {
        // A submenu's first row lines up with the row it came from.
        origin.y -= px(style.padding + 1.);
    }
    // On the Mac an agent's menu takes the keyboard only from OpenArc itself, never from the app in front.
    let takes_keyboard = focus && (!cfg!(target_os = "macos") || window.is_window_active());
    let options = WindowOptions {
        display_id: display.map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(width), px(height))))),
        titlebar: None,
        kind: super::under_other_apps(super::popup_kind(window, at, origin, parent_width), cx),
        focus: takes_keyboard,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        // Windows' menus stand on acrylic: the window clears to nothing and the system draws the backdrop.
        window_background: if cfg!(target_os = "windows") {
            WindowBackgroundAppearance::MicaBackdrop
        } else if super::wayland_popups() {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        ..WindowOptions::default()
    };
    let owner = root.owner;
    let listed = root.clone();
    let alt_held = window.modifiers().alt;
    let relative = origin - root.owner_origin;
    let opened = cx.open_window_sync(options, move |popup, cx| {
        crate::platform::own_popup(popup, owner, relative.x, relative.y);
        let mut style = style;
        if cfg!(target_os = "windows") {
            if crate::platform::acrylic_popup(popup) {
                // The acrylic shows through the menu's tint, as in Windows' own menus.
                style.background.a = 0.6;
            } else {
                popup.set_background_appearance(WindowBackgroundAppearance::Opaque);
            }
        }
        let focus_handle = cx.focus_handle();
        if focus {
            popup.focus(&focus_handle, cx);
        }
        let root_for_activation = root.clone();
        cx.new(|cx| {
            cx.observe_window_activation(popup, move |_, popup, cx| {
                if popup.is_window_active() {
                    root_for_activation.was_active.set(true);
                } else if root_for_activation.was_active.get() {
                    // A menu that gave its choice, or one replaced by a menu shown since (a right click elsewhere), is
                    // not closing by a click outside it.
                    if OPENED.get() == root_for_activation.number && root_for_activation.answer.borrow().is_some() {
                        LEFT.set(Some((root_for_activation.place, Instant::now())));
                    }
                    root_for_activation.check_still_active(cx);
                }
            })
            .detach();
            let scroll = gpui::ScrollHandle::new();
            if let Some(index) = selected {
                scroll.scroll_to_item(index);
            }
            let mut panel = MenuPanel {
                scroll,
                entries,
                style,
                width,
                highlighted: selected,
                child: None,
                parent,
                root,
                focus: focus_handle,
                pressed: None,
                opened: Instant::now(),
                origin: if super::wayland_popups() { Point::default() } else { origin },
                alt_held,
            };
            if focus && parent.is_some() {
                panel.move_highlight(true);
            }
            panel
        })
    });
    match opened {
        Ok(handle) => {
            listed.windows.borrow_mut().push(handle.into());
            #[cfg(target_os = "linux")]
            if parent.is_none() && super::wayland_popups() {
                WAYLAND_MENU.set(Rc::downgrade(&listed));
                handle
                    .update(cx, |_, _, cx| {
                        cx.observe_window_activation(window, |panel, owner, cx| {
                            if !owner.is_window_active() {
                                panel.root.finish(None, cx);
                            }
                        })
                        .detach();
                        cx.on_release(|panel, cx| {
                            if panel.root.answer.borrow().is_some() {
                                panel.root.finish(None, cx);
                            }
                        })
                        .detach();
                    })
                    .ok();
            }
            if takes_keyboard && !super::wayland_popups() {
                // The page a right click opened the menu from may take the keyboard back as it handles the click's
                // release (Windows): the menu takes it again once that is done.
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                    handle
                        .update(cx, |panel, window, cx| {
                            if !window.is_window_active() || !panel.focus.is_focused(window) {
                                window.activate_window();
                                window.focus(&panel.focus, cx);
                            }
                        })
                        .ok();
                })
                .detach();
            }
            Some(handle)
        }
        Err(error) => {
            log::error!("cannot open a menu: {error:#}");
            None
        }
    }
}

/// Shows a context menu at `position` (points from the top left of `owner`'s content) and waits for the choice:
/// the chosen item's index, as [`openarc_native::popup_menu`] gives it on the Mac.
pub(crate) async fn show(
    owner: AnyWindowHandle,
    cx: &AsyncApp,
    position: Point<Pixels>,
    items: &[MenuItem],
    selected: Option<usize>,
    person_only: bool,
) -> Option<usize> {
    let entries = Rc::new(tree(items));
    if entries.is_empty() {
        return None;
    }
    let place = (owner.window_id(), position);
    if closed_by_this_click(place) {
        return None;
    }
    #[cfg(target_os = "linux")]
    if let Some(previous) = WAYLAND_MENU.take().upgrade() {
        cx.update(|cx| previous.finish(None, cx));
    }
    let number = OPENED.get() + 1;
    OPENED.set(number);
    let (sender, receiver) = async_channel::bounded(1);
    let titles = entries.iter().map(|entry| entry.item.title.clone().unwrap_or_else(|| "-".to_owned())).collect();
    SHOWN.with(|shown| *shown.borrow_mut() = Some(titles));
    let opened = cx.update(|cx| {
        owner
            .update(cx, |_, window, cx| {
                let dark =
                    matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
                let origin = if super::wayland_popups() { Point::default() } else { window.bounds().origin };
                let root = Rc::new(MenuRoot {
                    number,
                    place,
                    selected,
                    answer: RefCell::new(Some(sender)),
                    windows: RefCell::default(),
                    owner: crate::platform::native_window(window),
                    owner_origin: origin,
                    dark,
                    person_only,
                    was_active: Cell::new(false),
                });
                CURRENT.set(Rc::downgrade(&root));
                open_panel(entries, root, None, origin + position, None, true, window, cx).is_some()
            })
            .unwrap_or(false)
    });
    if !opened {
        SHOWN.with(|shown| shown.borrow_mut().take());
        return None;
    }
    // Wayland keeps keyboard focus on the owner for popups opened after a click.
    // Route its keys to the innermost panel for the lifetime of this menu only.
    #[cfg(target_os = "linux")]
    let _keys = super::wayland_popups().then(|| {
        cx.update(|cx| {
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() != owner || OPENED.get() != number {
                    return;
                }
                let Some(root) = WAYLAND_MENU.with_borrow(std::rc::Weak::upgrade) else { return };
                let panel = root.windows.borrow().last().and_then(|handle| handle.downcast::<MenuPanel>());
                if let Some(panel) = panel {
                    panel.update(cx, |panel, window, cx| panel.key_down(&event.keystroke, window, cx)).ok();
                    cx.stop_propagation();
                }
            })
        })
    });
    receiver.recv().await.ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use openarc_native::modifiers;

    fn titles(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(|entry| entry.item.title.clone().unwrap_or_else(|| "-".to_owned())).collect()
    }

    #[test]
    fn nests_items_under_the_item_one_level_up() {
        let items = vec![
            MenuItem::new("Copy", true),
            MenuItem::new("Move to", true),
            MenuItem::new("Work", true).nested(1),
            MenuItem::new("Home", true).nested(1),
            MenuItem::separator(),
            MenuItem::new("Close", true),
        ];
        let entries = tree(&items);
        assert_eq!(titles(&entries), ["Copy", "Move to", "-", "Close"]);
        assert_eq!(titles(&entries[1].children), ["Work", "Home"]);
        assert_eq!(entries[1].children[1].index, 3);
        assert_eq!(entries[3].index, 5);
    }

    #[test]
    fn an_alternate_rides_on_the_item_before_it() {
        let items = vec![
            MenuItem::new("Copy All Links", true),
            MenuItem::new("Copy All Links as Markdown", true).alternate(),
            MenuItem::new("Share Folder…", true),
        ];
        let entries = tree(&items);
        assert_eq!(titles(&entries), ["Copy All Links", "Share Folder…"]);
        let alternate = entries[0].alternate.as_ref().expect("the alternate");
        assert_eq!(alternate.item.title.as_deref(), Some("Copy All Links as Markdown"));
        assert_eq!(alternate.index, 1);
    }

    #[test]
    fn leaves_out_sharing_and_the_separators_it_leaves() {
        let mut share = MenuItem::new("Share", true);
        share.share = Some(("https://example.com".to_owned(), "Example".to_owned()));
        let items = vec![
            share,
            MenuItem::separator(),
            MenuItem::new("Rename", true),
            MenuItem::separator(),
            MenuItem::separator(),
        ];
        let entries = tree(&items);
        assert_eq!(titles(&entries), ["Rename"]);
        assert_eq!(entries[0].index, 2);
    }

    #[test]
    fn writes_shortcuts_as_the_platform_does() {
        let item = |key: &str| MenuItem::new("", true).shortcut(key, modifiers::COMMAND | modifiers::SHIFT);
        let label = |key: &str| shortcut_label(&item(key)).unwrap();
        if cfg!(target_os = "macos") {
            assert_eq!(label("t"), "⇧⌘T");
            return;
        }
        assert_eq!(label("t"), "Ctrl+Shift+T");
        // Ctrl+Shift+C belongs to Inspect Element. Copy Link moves to Alt+Shift+C.
        assert_eq!(label("c"), "Alt+Shift+C");
        // A shortcut that is this platform's already stays as it is.
        assert_eq!(shortcut_label(&MenuItem { own_shortcut: true, ..item("c") }).unwrap(), "Ctrl+Shift+C");
    }
}

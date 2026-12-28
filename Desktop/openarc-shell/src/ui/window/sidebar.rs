//! The sidebar under the header: the selected Space's page (its title row, pinned rows, the divider, New Tab and
//! the other tabs) and the footer's dock. Geometry, colors and motion follow the AppKit interface's
//! `BrowserNativeSidebarNSView`, `BrowserNativeSidebarRowNSView` and `BrowserNativeSidebarFooterNSView`.

use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, InteractiveElement as _, KeyBinding, MouseButton, Pixels, Role,
    SharedString, Subscription, Window, actions, div, prelude::*, px, svg,
};

use openarc_core::sidebar::{CoreSidebarContainer, CoreSidebarItem, CoreSidebarSection};

use super::{
    BrowserWindow, DraggedFolder, DraggedTab, NewTab,
    favorites_drag::{self, COLUMNS, ROWS},
    folder_preview::PreviewSource,
    scroll_gestures::rubber_band,
    sidebar_drop::{self, DropFeedback, DropProposal, DropRow},
    window_drag::{self, BarPress},
};
use crate::ui::settings::ts;
use crate::{
    session::{AGENTS_HEADING, SidebarRow, TODAY_FOLDER_PREFIX, TodayRow},
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button, chrome_button_hovered},
        fade::{FadeEdge, fade_toward},
        favicons, folder_icon,
        motion::{self, Animated, Curve},
        settings::t,
        symbols::{Weight, symbol},
        text_input::{TextInput, TextInputEvent},
        theme::{self, Theme},
        tooltip::{self, TooltipContent, TooltipTarget},
    },
};

actions!(sidebar, [CancelRename]);

/// The close button of a pane's chip in a split's row.
const CHIP_CLOSE_SIZE: Pixels = px(20.);

const RENAME_CONTEXT: &str = "SidebarRename";
/// The speaker of a tab with sound.
const MUTE_BUTTON_SIZE: Pixels = px(26.);
/// The Peek badge of a tab with a Peek card: a circle 20 pt across, centered where the close button's middle is.
const PEEK_BADGE_SIZE: Pixels = px(20.);
/// From the close button's leading edge to the badge's: half the close button less half the badge.
const PEEK_BADGE_INSET: Pixels = px(2.);
/// A pinned calendar's Join button: a rounded pill at the row's end, in the accent color.
const JOIN_WIDTH: Pixels = px(38.);
const JOIN_HEIGHT: Pixels = px(20.);
/// How long after a folder closes or opens, or a drop, the rows move on its curve.
const FOLDER_ROW_CURVE_SPAN: std::time::Duration = std::time::Duration::from_millis(300);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("escape", CancelRename, Some(RENAME_CONTEXT))]
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RenameKind {
    Tab,
    Space,
    Folder,
}

/// A tab's title being renamed in its row, as the AppKit row's `BrowserSidebarRenameNSTextField` edits it.
pub struct Renaming {
    /// The tab's id, or the Space's or folder's by `kind`.
    tab: String,
    kind: RenameKind,
    input: Entity<TextInput>,
    /// The title it started with: Return without a change renames nothing.
    initial: String,
    _subscriptions: [Subscription; 2],
}

/// Where a row sits in its Space's list, moving to a new place as rows come and go, and how far it has faded in or
/// out.
pub struct RowPlace {
    y: Animated,
    opacity: Animated,
    /// A tab row as it showed last, drawn while it fades out once its tab is gone.
    ghost: Option<RowGhost>,
    leaving: bool,
}

/// What a closed tab's row showed, for its fade-out.
#[derive(Clone)]
struct RowGhost {
    title: SharedString,
    url: String,
    icon: Option<String>,
    depth: usize,
}

impl RowPlace {
    /// A row already in place at `y`.
    fn resting(y: f32) -> Self {
        Self { y: Animated::new(y), opacity: Animated::new(1.), ghost: None, leaving: false }
    }

    /// A row that arrives at `y`: it appears there, fading in on `curve`.
    fn arriving(y: f32, curve: Curve) -> Self {
        let mut opacity = Animated::new(0.);
        opacity.set(1., curve);
        Self { y: Animated::new(y), opacity, ghost: None, leaving: false }
    }
}

/// A row's press: it shrinks a little and bounces back.
pub struct RowMotion {
    press: Animated,
}

/// The row's press scale now, asking for frames while it moves.
fn row_press(id: &SharedString, window: &mut Window, cx: &mut App) -> (Entity<RowMotion>, f32) {
    let motion = window
        .use_keyed_state(SharedString::from(format!("press-{id}")), cx, |_, _| RowMotion { press: Animated::new(0.) });
    let (press, running) = {
        let motion = motion.read(cx);
        (motion.press.value(), motion.press.is_running())
    };
    if running {
        window.request_animation_frame();
    }
    (motion, 1. - (1. - theme::ROW_PRESSED_SCALE) * press)
}

fn set_press(motion: &Entity<RowMotion>, pressed: bool, cx: &mut App) {
    motion.update(cx, |motion, cx| {
        motion.press.set(if pressed { 1. } else { 0. }, Curve::ROW_PRESS);
        cx.notify();
    });
}

/// What a row shows; its layout is the same for every kind.
struct RowLook {
    id: SharedString,
    title: SharedString,
    title_size: Pixels,
    semibold: bool,
    title_color: gpui::Rgba,
    /// The title's start: `row_title_x` plus the 2 pt a label draws its text inside its frame.
    title_x: Pixels,
    icon: Option<AnyElement>,
    icon_size: gpui::Size<Pixels>,
    fill: Option<gpui::Rgba>,
    indent: Pixels,
    trailing: Pixels,
    /// A pinned tab away from its pinned page: a slash after its icon.
    slash: Option<gpui::Rgba>,
    /// The field that renames the row, in its title's place.
    title_field: Option<AnyElement>,
    /// A pinned tab away from its page, over its icon: that column's hover fill, reaching under the title's start
    /// on the tab shown; and where the row's own fill starts (after the icon over the title of a tab not shown).
    icon_fill: Option<(gpui::Rgba, bool)>,
    fill_left: Option<Pixels>,
    /// Under the title, as far as it has come (0 to 1): the title rises 7.5 pt to make room.
    caption: Option<(SharedString, f32)>,
    caption_color: gpui::Rgba,
}

/// The selected developer tab's dashed edge, inset by one point so both strokes stay inside the row.
fn developer_border(width: Pixels, indent: Pixels) -> impl IntoElement {
    let height = theme::row_height();
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            use gpui::{PathBuilder, point};
            let left = bounds.left() + px(1.);
            let right = bounds.right() - px(1.);
            let top = bounds.top() + px(1.);
            let bottom = bounds.bottom() - px(1.);
            let radius = theme::row_radius().min((right - left) / 2.).min((bottom - top) / 2.);
            if left >= right || top >= bottom {
                return;
            }
            for (color, dashed) in [(0x31290e, false), (0xf7ce46, true)] {
                let mut border = PathBuilder::stroke(px(2.));
                if dashed {
                    border = border.dash_array(&[px(6.); 2]);
                }
                let r = point(radius, radius);
                border.move_to(point(right - radius, bottom));
                border.line_to(point(left + radius, bottom));
                border.arc_to(r, px(0.), false, true, point(left, bottom - radius));
                border.line_to(point(left, top + radius));
                border.arc_to(r, px(0.), false, true, point(left + radius, top));
                border.line_to(point(right - radius, top));
                border.arc_to(r, px(0.), false, true, point(right, top + radius));
                border.line_to(point(right, bottom - radius));
                border.arc_to(r, px(0.), false, true, point(right - radius, bottom));
                border.close();
                if let Ok(path) = border.build() {
                    window.paint_path(path, gpui::rgb(color));
                }
            }
        },
    )
    .absolute()
    .left(indent)
    .top_0()
    .w((width - indent).max(px(0.)))
    .h(height)
}

/// Lays out one row, scaled by `scale` about its middle as a press scales the AppKit row's layer.
fn row_frame(look: RowLook, scale: f32, width: Pixels, cx: &App) -> gpui::Stateful<gpui::Div> {
    // Keep the resting layout and hit targets. Scale all painted children together,
    // including controls appended by the caller, so glyphs keep their rasterisation.
    let height = theme::row_height();
    let icon_x = look.indent + (theme::row_leading_column() - look.icon_size.width) / 2.;
    let surface_left = look.fill_left.unwrap_or(look.indent);
    let caption_progress = look.caption.as_ref().map_or(0., |(_, progress)| *progress);
    let title_left = look.title_x;
    let title_right = width - look.trailing;
    // The title's width at rest, where it is cut: to `trailing`, less the 2 pt a label keeps inside its frame's end
    // as at its start.
    let title_width = look.trailing - look.title_x - px(2.);
    let content = div()
        .absolute()
        .inset_0()
        .when_some(look.fill, |row, fill| {
            row.child(
                div().absolute().left(surface_left).right_0().top_0().bottom_0().rounded(theme::row_radius()).bg(fill),
            )
        })
        .when_some(look.icon_fill, |row, (fill, reaches_title)| {
            // The icon's column, 36 pt; on the tab shown it reaches on under the title.
            // One shape: the second half of a column reaching on has square corners, as AppKit's path.
            let column = theme::row_height();
            let radius = theme::row_radius();
            row.child(
                div()
                    .absolute()
                    .left(look.indent)
                    .w(column)
                    .top_0()
                    .bottom_0()
                    .map(|shape| if reaches_title { shape.rounded_l(radius) } else { shape.rounded(radius) })
                    .bg(fill),
            )
        })
        .when_some(look.icon, |row, icon| {
            let icon_width = look.icon_size.width;
            let icon_height = look.icon_size.height;
            row.child(
                div().absolute().left(icon_x).top((height - icon_height) / 2.).w(icon_width).h(icon_height).child(icon),
            )
        })
        .when_some(look.slash, |row, color| {
            // The slash sits 6 pt after the icon.
            let slash = symbol("drawn.slash", 15., Weight::Regular);
            let x = icon_x + look.icon_size.width + px(6.) - px(2.);
            row.child(
                svg()
                    .path(slash.path)
                    .absolute()
                    .left(x)
                    .top((height - px(15.)) / 2.)
                    .w(px(4.))
                    .h(px(15.))
                    .text_color(color),
            )
        })
        .when_some(look.caption, |row, (caption, progress)| {
            row.child(
                div()
                    .absolute()
                    .left(title_left)
                    .right(title_right)
                    .top((height - px(17.)) / 2. - px(7.5) * progress + px(17.) + px(13.) * (1. - progress))
                    .h(px(13.))
                    .opacity(progress)
                    .whitespace_nowrap()
                    .text_size(px(10.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(look.caption_color)
                    .child(super::row_title::row_title(caption, title_width, px(13.))),
            )
        })
        .child(
            div()
                .absolute()
                .left(title_left)
                .right(title_right)
                .top((height - px(17.)) / 2. - px(7.5) * caption_progress)
                .h(px(17.))
                .whitespace_nowrap()
                .when_some(theme::row_font_family(cx), |title, family| title.font_family(family))
                .when(look.semibold, |title| title.font_weight(gpui::FontWeight::SEMIBOLD))
                .text_color(look.title_color)
                .map(|title| match look.title_field {
                    Some(field) => title
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(look.title_size)
                        .line_height(px(17.))
                        .child(field),
                    // Cut where it is cut at rest and drawn smaller with the row, as the row's layer scales it.
                    None => title.text_size(look.title_size).child(super::row_title::row_title(
                        look.title,
                        title_width,
                        px(17.),
                    )),
                }),
        );
    div().scale_content(scale).id(look.id).relative().flex_none().w_full().h(height).child(content)
}

/// A closed tab's row as it showed, without its controls, while it fades out.
fn ghost_row(ghost: &RowGhost, key: &str, width: Pixels, theme: &Theme, cx: &App) -> AnyElement {
    let indent = theme::FOLDER_INDENT * ghost.depth as f32;
    row_frame(
        RowLook {
            id: SharedString::from(format!("ghost/{key}")),
            title: ghost.title.clone(),
            title_size: theme::row_font_size(),
            semibold: false,
            title_color: theme.sidebar_row_text,
            title_x: indent + theme::row_title_x() + px(2.),
            icon: Some(match ghost.icon.as_deref() {
                Some(name) => crate::ui::icon_picker::icon(
                    name,
                    f32::from(theme::FAVICON_SIZE),
                    Weight::Semibold,
                    theme.primary_text,
                ),
                None => page_icon(&ghost.url, theme),
            }),
            icon_size: gpui::size(theme::FAVICON_SIZE, theme::FAVICON_SIZE),
            fill: None,
            indent,
            trailing: width - theme::ROW_TRAILING_PADDING,
            slash: None,
            title_field: None,
            icon_fill: None,
            fill_left: None,
            caption: None,
            caption_color: theme.secondary_text,
        },
        1.,
        width,
        cx,
    )
    .into_any_element()
}

/// A page's icon (its own, its site's, or the icon service's once it arrives), or the sidebar's plain rounded square.
pub(super) fn page_icon(url: &str, theme: &Theme) -> AnyElement {
    tab_page_icon(url, None, theme)
}

/// A tab's icon (`favicons::tab_icon`): by what the tab's own page did, or by address without one.
pub(super) fn tab_page_icon(url: &str, tab: Option<&str>, theme: &Theme) -> AnyElement {
    // An Easel shows the Easel symbol as a tab's chosen icon shows: drawn at the icon's size, fitted to its square.
    if crate::easels::easel_id(url).is_some() {
        let side = f32::from(theme::FAVICON_SIZE);
        let glyph = crate::ui::symbols::symbol(
            &theme::themed_symbol("scribble.variable"),
            side,
            crate::ui::symbols::Weight::Semibold,
        );
        let scale = (side / f32::from(glyph.size.width)).min(side / f32::from(glyph.size.height));
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                gpui::svg()
                    .path(glyph.path)
                    .w(glyph.size.width * scale)
                    .h(glyph.size.height * scale)
                    .text_color(theme.primary_text),
            )
            .into_any_element();
    }
    // A note shows the note symbol in the internal pages' blue, fitted to the icon's square.
    if crate::notes::note_id(url).is_some() {
        let glyph =
            crate::ui::symbols::symbol(&theme::themed_symbol("note.text"), 13., crate::ui::symbols::Weight::Semibold);
        let side = f32::from(theme::FAVICON_SIZE);
        let scale = (side / f32::from(glyph.size.width)).min(side / f32::from(glyph.size.height));
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                gpui::svg()
                    .path(glyph.path)
                    .w(glyph.size.width * scale)
                    .h(glyph.size.height * scale)
                    .text_color(theme.internal_page_icon),
            )
            .into_any_element();
    }
    // Chromium's own pages show their symbol in the internal pages' blue (a clock for History, a gear for Settings),
    // or Chromium's page icon, by address on every engine, as the Mac app's `BrowserFaviconFallbackStyle`.
    if let Some(host) = openarc_core::web::internal_urls::internal_url_host(url.to_owned()) {
        let symbol = match host.as_str() {
            "history" => Some("clock.arrow.circlepath"),
            "settings" => Some("gearshape.fill"),
            "downloads" => Some("arrow.down.to.line"),
            "bookmarks" => Some("star.fill"),
            _ => None,
        };
        if let Some(symbol) = symbol {
            let glyph =
                crate::ui::symbols::symbol(&theme::themed_symbol(symbol), 13., crate::ui::symbols::Weight::Semibold);
            let side = f32::from(theme::FAVICON_SIZE);
            let scale = (side / f32::from(glyph.size.width)).min(side / f32::from(glyph.size.height));
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    gpui::svg()
                        .path(glyph.path)
                        .w(glyph.size.width * scale)
                        .h(glyph.size.height * scale)
                        .text_color(theme.internal_page_icon),
                )
                .into_any_element();
        }
        if let Some(image) = favicons::web_ui_icon() {
            return gpui::img(image).size_full().into_any_element();
        }
    }
    match favicons::tab_icon(url, tab) {
        Some(image) => gpui::img(image).size_full().into_any_element(),
        None => fallback_icon(theme),
    }
}

/// What a page without an icon shows in the sidebar: a plain rounded square.
pub(super) fn fallback_icon(theme: &Theme) -> AnyElement {
    let tint = if theme.dark {
        gpui::Rgba { r: 1., g: 1., b: 1., a: 0.13 }
    } else {
        gpui::Rgba { r: 0., g: 0., b: 0., a: 0.13 }
    };
    div().size_full().p(px(1.)).child(div().size_full().rounded(px(3.)).bg(tint)).into_any_element()
}

/// The host, with its port, a tab's row shows under its title while its site is in Developer Mode.
fn developer_caption(url: &str) -> Option<String> {
    let host = openarc_core::site_controls::developer_mode_host(url)?;
    if super::site_controls::developer_mode_on(url) != Some(true) {
        return None;
    }
    // The port the address names, after the authority's last colon outside an IPv6 address's brackets.
    let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, rest)| rest);
    let port = authority
        .rsplit_once(':')
        .map(|(_, port)| port)
        .filter(|port| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()));
    Some(port.map_or_else(|| host.clone(), |port| format!("{host}:{port}")))
}

impl BrowserWindow {
    // The Space's palette can change while the field keeps its focus and composition.
    pub(super) fn sync_sidebar_input(
        &self,
        input: &Entity<TextInput>,
        themed: (gpui::Rgba, gpui::Rgba),
        defaults: (gpui::Rgba, gpui::Rgba),
        cx: &mut Context<Self>,
    ) {
        let (text, prompt) = if self.shown_space_theme().is_some() { themed } else { defaults };
        let (text, prompt) = (gpui::Hsla::from(text), gpui::Hsla::from(prompt));
        let field = input.read(cx);
        if field.text_color != text || field.cursor_color != text || field.placeholder_color != prompt {
            input.update(cx, |field, cx| {
                field.text_color = text;
                field.cursor_color = text;
                field.placeholder_color = prompt;
                cx.notify();
            });
        }
    }

    pub(super) fn render_sidebar(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.sidebar_mode == super::SidebarMode::Rail {
            return self.render_rail_sidebar(theme, window, cx);
        }
        if let Some(rename) = &self.renaming {
            self.sync_sidebar_input(
                &rename.input,
                theme.space_input_colors(),
                (theme.primary_text, theme.current_url_text),
                cx,
            );
        }
        // Tabs picked together stay picked only while the selected Space lists them.
        self.keep_pick();
        let header = self.render_header(theme, window, cx);
        // A Space being set up hides the Favorites, as AppKit's sidebar does.
        let favorites = if self.space_draft.is_some() { None } else { self.render_favorites(theme, window, cx) };
        let pager = self.render_pager(theme, window, cx);
        let footer = self.render_footer(theme, window, cx);
        // The new Space's page hides the address row and the Favorites at once; the pages' top follows on the rows'
        // curve (0.12 s), up as the page comes and down as it goes.
        let creating = self.space_draft.is_some();
        if self.pager_was_creating.is_some_and(|was| was != creating) {
            let hidden = hidden_on_space_creation(self.shows_site_toolbar(), self.favorites_height());
            self.pager_drop.jump(f32::from(if creating { hidden } else { -hidden }));
            self.pager_drop.set(0., Curve::ROW_LIST);
        }
        self.pager_was_creating = Some(creating);
        let pager_drop = px(self.pager_drop.value());
        if self.pager_drop.is_running() {
            window.request_animation_frame();
        }
        // The downloads tray over the list's bottom while the Library button is hovered, the list fading out above
        // it: the list itself turns transparent, as AppKit's mask over it does, so the sidebar shows through.
        let list_fade = self.library_tray_list_fade(window);
        let list_width = self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        let tray = self.render_library_tray(list_width, theme, window, cx);
        // The mini players stand over the dock and the list ends above their collapsed rows; the tray covers them,
        // and they fade with the list behind it.
        let players = self.mini_player_items();
        let reserved = Self::mini_players_reserved(&players);
        let players_opacity = 1. - self.library_tray_fade().map_or(0., |(strength, _)| strength);
        let players = self.render_mini_players(players, list_width, players_opacity, theme, window, cx);
        // A mouse's sideways scrolling anywhere over the sidebar goes through the Spaces before its lists see it.
        let browser = cx.entity().downgrade();
        let sideways_wheel = gpui::canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, _| {
                let browser = browser.clone();
                window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture || !bounds.contains(&event.position) {
                        return;
                    }
                    let taken =
                        browser.update(cx, |this, cx| this.sidebar_scrolled(event, window, cx)).unwrap_or(false);
                    if taken {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        div()
            .id("browser.sidebar")
            // Handle the same release as the window's history buttons, before it bubbles to the window.
            .when(cfg!(any(target_os = "windows", target_os = "linux")), |sidebar| {
                sidebar
                    .on_mouse_up(
                        MouseButton::Navigate(gpui::NavigationDirection::Back),
                        cx.listener(|this, _, window, cx| this.mouse_space(-1, window, cx)),
                    )
                    .on_mouse_up(
                        MouseButton::Navigate(gpui::NavigationDirection::Forward),
                        cx.listener(|this, _, window, cx| this.mouse_space(1, window, cx)),
                    )
            })
            .child(sideways_wheel)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                // GPUI takes hover away for a drag; AppKit's sidebar keeps it while its tab is carried over it.
                if !*hovered && cx.has_active_drag() {
                    return;
                }
                this.sidebar_hovered = *hovered;
                cx.notify();
            }))
            .on_drag_move(cx.listener(|this, event: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                let over = event.bounds.contains(&event.event.position);
                if this.sidebar_hovered != over {
                    this.sidebar_hovered = over;
                    cx.notify();
                }
            }))
            .on_drag_move(cx.listener(|this, event: &gpui::DragMoveEvent<DraggedFolder>, _, cx| {
                let over = event.bounds.contains(&event.event.position);
                if this.sidebar_hovered != over {
                    this.sidebar_hovered = over;
                    cx.notify();
                }
            }))
            .w(self.sidebar_width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .p(theme::SIDEBAR_OUTER_PADDING)
            // Its empty places move the window, as AppKit's sidebar view does.
            .relative()
            .child(window_drag::area(BarPress::Drag))
            .child(super::sidebar_drag::sidebar_bounds_watch())
            .child(header)
            .children(favorites)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .flex_col()
                    .child({
                        let list = div()
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .top(pager_drop)
                            .pt(theme::SIDEBAR_LIST_TOP_SPACING)
                            .child(pager);
                        // Gone from the tray's top, which stands the tray's height above the bottom of the list's
                        // column, below it the players' room.
                        match list_fade {
                            Some((remains, tray_height, band)) => {
                                fade_toward(FadeEdge::Bottom, tray_height - reserved + pager_drop, band, list)
                                    .remaining(remains)
                                    .into_any_element()
                            }
                            None => list.into_any_element(),
                        }
                    })
                    .child(div().flex_none().h(reserved))
                    .children(players)
                    .children(tray),
            )
            .child(footer)
            .into_any_element()
    }

    /// The collapsed 60px icon-only rail: centered Favorites, tabs, folders (click opens preview), New Tab `+`,
    /// and a vertical footer with Library, Space switcher, and New Space.
    fn render_rail_sidebar(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rail_width = theme::SIDEBAR_RAIL_WIDTH;
        let inner = rail_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        let tile_h = px(36.);
        let tile_radius = px(10.);
        let controls = crate::ui::window_controls::window_controls(window, cx);
        let top_header: AnyElement = if let Some(controls) = controls {
            let style = ButtonStyle { symbol_weight: Weight::Semibold, ..ButtonStyle::sidebar_navigation(theme) };
            let toggle = self.sidebar_toggle(style, theme, window, cx);
            div()
                .flex_none()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .pb(px(6.))
                .child(div().w_full().flex().justify_center().child(controls))
                .child(toggle)
                .into_any_element()
        } else if self.toggle_in_strip() {
            div()
                .flex_none()
                .h((self.strip_height() - theme::SIDEBAR_OUTER_PADDING).max(px(0.)))
                .into_any_element()
        } else {
            let style = ButtonStyle { symbol_weight: Weight::Semibold, ..ButtonStyle::sidebar_navigation(theme) };
            div()
                .flex_none()
                .w_full()
                .flex()
                .justify_center()
                .pb(px(6.))
                .child(self.sidebar_toggle(style, theme, window, cx))
                .into_any_element()
        };

        let make_tab_tile = |tab_id: String, this: &Self, window: &mut Window, cx: &mut Context<Self>| -> Option<AnyElement> {
            let tab = this.session.tab(&tab_id)?;
            let id: SharedString = format!("browser.sidebar.rail.tab.{tab_id}").into();
            let selected = !this.opens_new_tab() && this.session.shown_tab().is_some_and(|shown| shown.id() == tab_id);
            let hovered = this.row_hovered(&id, window);
            let title: SharedString = tab.display_title().into();
            let tip_id = id.clone();
            let tip_content = TooltipContent::new(title.clone());
            let icon = match tab.record.system_image_name.as_deref() {
                Some(name) => crate::ui::icon_picker::icon(
                    name,
                    f32::from(theme::FAVICON_SIZE),
                    Weight::Semibold,
                    theme.primary_text,
                ),
                None => tab_page_icon(tab.url(), Some(tab.id()), theme),
            };
            let hover_id = id.clone();
            let select_id = tab_id.clone();
            let close_id = tab_id.clone();
            let menu_id = tab_id.clone();
            let unread = this.unread_mail(&tab_id) > 0;
            Some(
                div()
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(format!("browser.sidebar.tab.{tab_id}"))
                    .aria_label(title)
                    .when(selected, |tile| tile.aria_selected(true))
                    .relative()
                    .flex_none()
                    .w(inner)
                    .h(tile_h)
                    .rounded(tile_radius)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(selected, |tile| tile.bg(theme.row_selected))
                    .when(!selected && hovered, |tile| tile.bg(theme.row_hover))
                    .child(tooltip::anchor(&this.tooltips.anchors, tip_id.clone()))
                    .child(div().flex().items_center().justify_center().size(px(18.)).child(icon))
                    .when(unread, |tile| {
                        tile.child(
                            div().absolute().right(px(6.)).bottom(px(6.)).size(px(7.)).rounded_full().bg(
                                if theme.dark { gpui::rgb(0xFF453A) } else { gpui::rgb(0xFF3B30) },
                            ),
                        )
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        this.set_hovered_row(&hover_id, *hovered, cx);
                        tooltip::hover(
                            this,
                            tip_id.clone(),
                            TooltipTarget::Button,
                            tip_content.clone(),
                            *hovered,
                            window,
                            cx,
                        );
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.show_tab_menu(&menu_id, event.position, window, cx);
                    }))
                    .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            cx.stop_propagation();
                            this.close_tab_asking(&close_id, window, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tab(&select_id, window, cx);
                    }))
                    .into_any_element(),
            )
        };

        let favorites: Vec<AnyElement> = self
            .session
            .favorites()
            .into_iter()
            .take(COLUMNS * ROWS)
            .filter_map(|id| make_tab_tile(id, self, window, cx))
            .collect();

        let space = self.session.selected_space().clone();
        let (rows, _) = self.session.visible_rows(&space);
        let mut items: Vec<AnyElement> = Vec::new();
        for row in rows.pinned {
            match row {
                SidebarRow::Tab { id, .. } => {
                    if let Some(tile) = make_tab_tile(id, self, window, cx) {
                        items.push(tile);
                    }
                }
                SidebarRow::Folder { id, title, shows_open_tabs, expanded, .. } => {
                    let row_id: SharedString = format!("browser.sidebar.rail.folder.{id}").into();
                    let hovered = self.row_hovered(&row_id, window);
                    let tip_id = row_id.clone();
                    let tip_content = TooltipContent::new(title.clone());
                    let open = if expanded { 1. } else { 0. };
                    let dots = shows_open_tabs && !expanded;
                    let folder_icon: gpui::ImageSource = match folder_icon::image(
                        open,
                        dots,
                        theme.sidebar_folder_stroke,
                        theme.sidebar_folder_back,
                        theme.sidebar_folder_fill,
                        cx,
                    ) {
                        Some(image) => image.into(),
                        None => folder_icon::icon(
                            open,
                            dots,
                            theme.sidebar_folder_stroke,
                            theme.sidebar_folder_back,
                            theme.sidebar_folder_fill,
                        )
                        .into(),
                    };
                    let hover_id = row_id.clone();
                    let preview_id = id.clone();
                    let preview_anchor = row_id.clone();
                    let menu_id = id.clone();
                    items.push(
                        div()
                            .id(row_id.clone())
                            .role(Role::Button)
                            .accessibility_id(format!("browser.sidebar.folder.{id}"))
                            .aria_label(title)
                            .relative()
                            .flex_none()
                            .w(inner)
                            .h(tile_h)
                            .rounded(tile_radius)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(hovered, |tile| tile.bg(theme.row_hover))
                            .child(tooltip::anchor(&self.tooltips.anchors, row_id))
                            .child(gpui::img(folder_icon).size(px(21. + 2. * folder_icon::MARGIN)))
                            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                                this.set_hovered_row(&hover_id, *hovered, cx);
                                tooltip::hover(
                                    this,
                                    tip_id.clone(),
                                    TooltipTarget::Button,
                                    tip_content.clone(),
                                    *hovered,
                                    window,
                                    cx,
                                );
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    if menu_id.starts_with(TODAY_FOLDER_PREFIX) {
                                        this.show_today_folder_menu(&menu_id, event.position, window, cx);
                                    } else {
                                        this.show_folder_menu(&menu_id, event.position, window, cx);
                                    }
                                }),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_link_preview(
                                    PreviewSource::Folder(preview_id.clone()),
                                    &preview_anchor,
                                    window,
                                    cx,
                                );
                            }))
                            .into_any_element(),
                    );
                }
            }
        }

        if !favorites.is_empty() && !items.is_empty() {
            items.insert(0, div().flex_none().w(px(24.)).h(px(1.)).my(px(2.)).bg(theme.sidebar_divider).into_any_element());
        }

        let new_tab_selected = self.opens_new_tab();
        let new_tab_id: SharedString = "browser.sidebar.new-tab".into();
        let new_tab_hovered = self.row_hovered(&new_tab_id, window);
        let new_tab_tip_id = new_tab_id.clone();
        let new_tab_tip = TooltipContent::new(t("browser.sidebar.new_tab")).keys(&["⌘", "T"]);
        let plus = symbol(&theme::themed_symbol("plus"), theme::NEW_TAB_SYMBOL_SIZE, Weight::Regular);
        items.push(
            div()
                .id(new_tab_id.clone())
                .role(Role::Button)
                .accessibility_id("browser.sidebar.new-tab")
                .aria_label(t("browser.dock_menu.new_tab"))
                .when(new_tab_selected, |tile| tile.aria_selected(true))
                .flex_none()
                .w(inner)
                .h(tile_h)
                .rounded(tile_radius)
                .flex()
                .items_center()
                .justify_center()
                .when(new_tab_selected, |tile| tile.bg(theme.row_selected))
                .when(!new_tab_selected && new_tab_hovered, |tile| tile.bg(theme.row_hover))
                .child(tooltip::anchor(&self.tooltips.anchors, new_tab_id.clone()))
                .child(svg().path(plus.path).w(plus.size.width).h(plus.size.height).text_color(theme.sidebar_dim_text))
                .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                    this.set_hovered_row(&new_tab_id, *hovered, cx);
                    tooltip::hover(
                        this,
                        new_tab_tip_id.clone(),
                        TooltipTarget::Button,
                        new_tab_tip.clone(),
                        *hovered,
                        window,
                        cx,
                    );
                }))
                .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx)))
                .into_any_element(),
        );

        for id in rows.temporary {
            if let Some(tile) = make_tab_tile(id, self, window, cx) {
                items.push(tile);
            }
        }

        let action = ButtonStyle::sidebar_dock_action(theme);
        let downloading = self.has_active_downloads();
        let library_tip = self.button_tooltip(
            "browser.sidebar.library",
            TooltipContent::new(if downloading {
                ts("browser.library.downloads")
            } else {
                ts("browser.menu.view_library")
            }),
            cx,
        );
        let browser = cx.entity().downgrade();
        let library_hovered = move |hovered: &bool, window: &mut Window, cx: &mut App| {
            library_tip(hovered, window, cx);
            browser
                .update(cx, |this, cx| {
                    this.library_glyph.set_hovered(*hovered);
                    cx.notify();
                })
                .ok();
        };
        let library = chrome_button_hovered(
            "browser.sidebar.library",
            if downloading { "arrow.down.circle.fill" } else { "drawn.blank" },
            action,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            library_hovered,
        );
        let glyph = (!downloading)
            .then(|| {
                self.library_glyph.image(
                    theme.sidebar_chrome_foreground,
                    theme.sidebar_chrome_pressed_foreground,
                    window,
                )
            })
            .flatten();
        let side = crate::ui::library_glyph::SIDE;
        let library = library
            .children(glyph.map(|image| {
                gpui::img(image)
                    .absolute()
                    .left((theme::SIDEBAR_CHROME_BUTTON_SIZE - px(side)) / 2.)
                    .top((theme::SIDEBAR_CHROME_BUTTON_SIZE - px(side)) / 2.)
                    .size(px(side))
            }))
            .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.library".into()))
            .role(Role::Button)
            .accessibility_id("browser.sidebar.library")
            .aria_label(t("browser.menu.view_library"))
            .on_click(cx.listener(|this, _, window, cx| this.library_button(window, cx)))
            .when(downloading, |button| {
                button.child(
                    div()
                        .absolute()
                        .left(theme::SIDEBAR_CHROME_BUTTON_SIZE - px(11.))
                        .top(px(6.))
                        .size(px(5.))
                        .rounded_full()
                        .bg(theme.primary_text),
                )
            });

        let space_button = (!self.is_spaceless()).then(|| {
            let default_icon = openarc_core::sync::model::default_space_icon();
            let icon = if space.system_image_name == default_icon {
                "space.dot".to_owned()
            } else {
                space.system_image_name.clone()
            };
            let title = if space.title.is_empty() { t("browser.share.kind.space") } else { space.title.clone() };
            let tip_id: SharedString = "browser.sidebar.rail.space".into();
            let tip = self.button_tooltip(tip_id.clone(), TooltipContent::new(title.clone()), cx);
            let mut style = ButtonStyle::sidebar_dock_space(theme);
            style.foreground = theme.primary_text;
            let space_id = space.id.clone();
            chrome_button_hovered(tip_id.clone(), &icon, style, PressEffect::Compress, true, theme, window, cx, tip)
                .child(tooltip::anchor(&self.tooltips.anchors, tip_id))
                .role(Role::Button)
                .accessibility_id("browser.sidebar.rail.space")
                .aria_label(title)
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_space_menu_from(&space_id, SpaceMenuSource::Dock, event.position, window, cx);
                }))
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.show_rail_space_menu(event.position(), window, cx);
                }))
        });

        let create_tip = self.button_tooltip(
            "browser.sidebar.create-space",
            TooltipContent::new(ts("browser.space.new_action")),
            cx,
        );
        let create = chrome_button_hovered(
            "browser.sidebar.create-space",
            if self.create_menu.is_some() { "drawn.xmark" } else { "drawn.plus" },
            action,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            create_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.create-space".into()))
        .role(Role::Button)
        .accessibility_id("browser.sidebar.create-space")
        .aria_label(t("browser.dock_menu.new_space"))
        .on_click(cx.listener(|this, _, window, cx| this.toggle_create_menu(window, cx)));

        let footer = div()
            .flex_none()
            .pt(px(8.))
            .pb(px(2.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .when(!theme::hides("library"), |footer| footer.child(library))
            .when(!theme::hides("spaces"), |footer| footer.children(space_button))
            .when(!theme::hides("library"), |footer| footer.child(create));

        div()
            .id("browser.sidebar")
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.sidebar_hovered = *hovered;
                cx.notify();
            }))
            .w(rail_width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .p(theme::SIDEBAR_OUTER_PADDING)
            .relative()
            .child(window_drag::area(BarPress::Drag))
            .child(super::sidebar_drag::sidebar_bounds_watch())
            .child(top_header)
            .when(!favorites.is_empty(), |rail| {
                rail.child(div().flex_none().flex().flex_col().items_center().gap(px(4.)).pb(px(6.)).children(favorites))
            })
            .child(
                div()
                    .id("browser.sidebar.rail-list")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .children(items),
            )
            .child(footer)
            .into_any_element()
    }

    fn show_rail_space_menu(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let selected = self.session.selected_space().id.clone();
        let spaces: Vec<(String, String, bool)> = self
            .session
            .spaces
            .iter()
            .enumerate()
            .map(|(index, space)| {
                let title = if space.title.is_empty() {
                    crate::ui::settings::tf("browser.space.default_title", &[&(index + 1).to_string()])
                } else {
                    space.title.clone()
                };
                (space.id.clone(), title, space.id == selected)
            })
            .collect();
        let items: Vec<MenuItem> = spaces
            .iter()
            .map(|(_, title, checked)| {
                let mut item = MenuItem::new(title.clone(), true);
                item.checked = *checked;
                item
            })
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            let Some(index) = anchor.show(cx, position, &items).await else { return };
            let Some((id, _, _)) = spaces.get(index) else { return };
            let id = id.clone();
            this.update_in(cx, |this, window, cx| this.select_space(&id, window, cx)).ok();
        })
        .detach();
    }
    /// The Favorites' height, when there are any: their rows of square tiles and the gaps between.
    fn favorites_height(&self) -> Option<Pixels> {
        let count = self.session.favorites().len().min(COLUMNS * ROWS);
        if count == 0 {
            return None;
        }
        let width = self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        Some(px(favorites_drag::grid_height(count, f32::from(width))))
    }

    /// Favorites: tiles above the Spaces' pages, as AppKit's `BrowserSidebarAppTabGridLayout` lays them out: up to
    /// four in a row and two rows, square tiles a quarter of the width less the gaps, and a shorter row's tiles
    /// sharing its width. A tile shows its page's icon on the field fill; the one shown looks no different. A tab
    /// dragged over them makes room for itself where it would land (`window/favorites_drag.rs`).
    fn render_favorites(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let favorites: Vec<String> = self.session.favorites().into_iter().take(COLUMNS * ROWS).collect();
        let width = self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        let dragging = cx.has_active_drag();
        if !dragging {
            self.favorites_motion.projection = None;
        }
        // While a tab is over them, the Favorites take the order the drop would give them.
        let order = match &self.favorites_motion.projection {
            Some((tab, slot)) => favorites_drag::projected_order(&favorites, tab, slot.slot),
            None => favorites.clone(),
        };
        // With none, a tab carried up shows the guide under the header, and over it the grid opens with its tile.
        let empty = favorites.is_empty();
        if empty {
            self.favorites_motion.open_from_guide(&order, f32::from(width));
        }
        self.favorites_motion.place_at_once(&order, f32::from(width));
        let grid = self.favorites_motion.layout(&order, f32::from(width), dragging, self.row_curve());
        if grid.running {
            window.request_animation_frame();
        }
        let room = if empty {
            let room = self.favorites_motion.empty_room(grid.height, dragging, self.row_curve());
            if room.running {
                window.request_animation_frame();
            }
            if room.height <= 0. && grid.tiles.is_empty() && !dragging {
                return None;
            }
            Some(room)
        } else {
            self.favorites_motion.end_empty_room();
            None
        };
        if room.is_none() && order.is_empty() && grid.tiles.is_empty() && grid.height <= 0. {
            return None;
        }
        // A tab landing on the Favorites: its tile waits, hidden, for the preview to arrive.
        let landing = self
            .drag_extras
            .landing
            .as_ref()
            .filter(|landing| landing.is_landing())
            .map(|landing| (landing.tab.clone(), landing.to.clone()));
        let mut tiles = Vec::new();
        for (tab_id, frame, opacity) in grid.tiles {
            let Some(tab) = self.session.tab(&tab_id) else { continue };
            let (tile_width, side) = (frame.size.width, frame.size.height);
            let id: SharedString = format!("browser.sidebar.tab.{tab_id}").into();
            let shown = !self.opens_new_tab() && self.session.shown_tab().is_some_and(|shown| shown.id() == tab_id);
            let hovered = self.row_hovered(&id, window);
            let title: SharedString = tab.display_title().into();
            let icon_size = px(18.);
            let icon = match tab.record.system_image_name.as_deref() {
                Some(name) => crate::ui::icon_picker::icon(name, 18. * 0.8, Weight::Semibold, theme.primary_text),
                None => tab_page_icon(tab.url(), Some(tab.id()), theme),
            };
            let (motion, scale) = row_press(&id, window, cx);
            let hover_id = id.clone();
            let select_id = tab_id.clone();
            let click_id = tab_id.clone();
            let preview_tab = tab_id.clone();
            let meeting = self.calendar_next_of(&tab_id);
            let mut tip = TooltipContent::new(title.clone());
            let mut label = title.clone();
            let caption = meeting.as_ref().map(|next| {
                let name = super::calendar::meeting_title(&next.event);
                let when = Self::calendar_caption(next);
                label = format!("{title}, {name}, {when}").into();
                tip.caption = Some(name.into());
                let size = if tile_width < px(56.) && !next.joinable { 9. } else { 10.5 };
                div()
                    .text_size(px(size))
                    .line_height(px(13.))
                    .text_color(theme.secondary_text)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .child(when)
            });
            let control = match meeting.filter(|next| next.joinable).and_then(|next| next.event.join_url) {
                Some(url) => Self::calendar_join_button(&tab_id, url, cx).into_any_element(),
                None => div().flex().items_center().justify_center().size(icon_size).child(icon).into_any_element(),
            };
            let dragged = DraggedTab {
                incognito: self.is_incognito(),
                tab: tab_id.clone(),
                tabs: vec![tab_id.clone()],
                source: cx.entity_id(),
                title: title.clone(),
                url: tab.url().to_owned(),
                width,
                tile: Some(frame.size),
            };
            let landing_here = landing.as_ref().filter(|(tab, _)| *tab == tab_id).map(|(_, to)| to.clone());
            // Command held: the number ⌘1–⌘8 takes to it, on the icon's trailing bottom corner.
            let number = favorites
                .iter()
                .position(|favorite| *favorite == tab_id)
                .filter(|index| self.favorite_numbers && *index < 8)
                .map(|index| {
                    let (dark, light) = (theme.dark, gpui::Rgba { r: 1., g: 1., b: 1., a: 1. });
                    div()
                        .absolute()
                        .left((tile_width + icon_size) / 2. - px(8.))
                        .top((side + icon_size) / 2. - px(8.))
                        .size(px(14.))
                        .rounded(px(4.))
                        .bg(if dark { gpui::rgba(0xffffffbf) } else { gpui::rgba(0x000000bf) })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if dark { gpui::black().into() } else { light })
                        .child((index + 1).to_string())
                });
            tiles.push(
                div()
                    .scale_content(scale)
                    .id(id.clone())
                    .role(Role::Button)
                    .accessibility_id(id.clone())
                    .aria_label(label)
                    .when(shown, |tile| tile.aria_selected(true))
                    .absolute()
                    .left(frame.origin.x)
                    .top(frame.origin.y)
                    .w(tile_width)
                    .h(side)
                    .opacity(if landing_here.is_some() { 0. } else { opacity })
                    .children(landing_here.map(|to| {
                        gpui::canvas(move |bounds, _, _| to.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0()
                    }))
                    // A press shrinks the tile about its middle, as it scales the AppKit row's layer.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(theme::row_radius())
                            .bg(if hovered { theme.current_url_row_hover } else { theme.current_url_row })
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_col()
                            .gap(px(2.))
                            .children(caption)
                            .child(control),
                    )
                    .children(number)
                    .child(tooltip::anchor(&self.tooltips.anchors, hover_id.clone()))
                    .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                        this.set_hovered_row(&hover_id, *hovered, cx);
                        tooltip::hover(this, hover_id.clone(), TooltipTarget::Row, tip.clone(), *hovered, window, cx);
                        if this.has_recent_pages_preview(&preview_tab) {
                            this.link_preview_hover(
                                PreviewSource::RecentPages(preview_tab.clone()),
                                hover_id.clone(),
                                *hovered,
                                window,
                                cx,
                            );
                        }
                    }))
                    // A press shows its page at once, as AppKit's tile selects on the press.
                    .on_mouse_down(MouseButton::Left, {
                        let motion = motion.clone();
                        cx.listener(move |this, _, window, cx| {
                            set_press(&motion, true, cx);
                            tooltip::dismiss(this, cx);
                            this.finish_rename(true, window, cx);
                            this.clear_pick();
                            window.prevent_default();
                            this.select_tab(&select_id, window, cx);
                        })
                    })
                    .on_mouse_up(MouseButton::Left, {
                        let motion = motion.clone();
                        move |_, _, cx| set_press(&motion, false, cx)
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| set_press(&motion, false, cx))
                    .on_mouse_down(MouseButton::Right, {
                        let menu_tab = tab_id.clone();
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_tab_menu(&menu_tab, event.position, window, cx);
                        })
                    })
                    // An accessibility press, or a press the mouse down did not already show.
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.session.shown_tab().is_none_or(|shown| shown.id() != click_id) {
                            this.select_tab(&click_id, window, cx);
                        }
                    }))
                    // Dragged, a tile goes where the sidebar's rows take it, its preview a tile.
                    .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                    .into_any_element(),
            );
        }
        if let Some(room) = room {
            return Some(self.render_empty_favorites(room, grid.height, tiles, width, theme, cx));
        }
        Some(
            div()
                .id("browser.sidebar.favorites")
                .role(Role::Group)
                .accessibility_id("browser.sidebar.favorites")
                .aria_label(t("browser.onboarding.top_sites_favorites"))
                .relative()
                .flex_none()
                .mt(theme::SIDEBAR_LIST_TOP_SPACING)
                .w(width)
                .h(px(grid.height))
                .child(window_drag::area(BarPress::Drag))
                .children(tiles)
                // A tab over the grid finds its slot among the others, which make room for it.
                .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                    let dragged = event.drag(cx);
                    let (tab, tabs) = (dragged.tab.clone(), dragged.tabs.clone());
                    let at = event.event.position - event.bounds.origin;
                    let favorites: Vec<String> = this.session.favorites().into_iter().take(COLUMNS * ROWS).collect();
                    let remaining: Vec<String> = favorites.iter().filter(|id| **id != tab).cloned().collect();
                    let previous = this.favorites_motion.projection.as_ref().map(|(_, slot)| slot);
                    let slot = favorites_drag::grid_slot(
                        at,
                        &remaining,
                        favorites.len(),
                        f32::from(event.bounds.size.width),
                        f32::from(event.bounds.size.height),
                        previous,
                    )
                    .filter(|slot| {
                        let container =
                            CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
                        let before = slot.before.clone().map(|id| CoreSidebarItem::Tab { id });
                        this.session.can_drop_tabs_into(&tab, &tabs, container, before)
                    });
                    let projection = slot.map(|slot| (tab, slot));
                    if this.favorites_motion.projection != projection {
                        this.favorites_motion.projection = projection;
                        cx.notify();
                    }
                }))
                // Let go there, the tab lands in its slot, turning into a tile.
                .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                    let Some(before) = this.favorites_motion.drop_before() else { return };
                    this.favorites_motion.projection = None;
                    this.begin_landing(dragged, true, window);
                    this.drop_in_favorites(dragged, before, window, cx);
                }))
                .into_any_element(),
        )
    }

    /// No Favorites yet, as AppKit's sidebar shows them during a drag: a single tab held above the bottom of the
    /// guide's place shows the guide, 14 pt tall under the header's 8 pt gap, the list moving down for it; carried into
    /// that place (or the grid it opens) the grid opens with the tab's tile, and let go there the tab lands as the first
    /// Favorite.
    fn render_empty_favorites(
        &mut self,
        room: favorites_drag::EmptyRoom,
        grid_height: f32,
        tiles: Vec<AnyElement>,
        width: Pixels,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let guide = room.guide.then(|| {
            div()
                .absolute()
                .top(px(favorites_drag::GUIDE_GAP))
                .left(px(0.))
                .w(width)
                .h(px(favorites_drag::GUIDE_HEIGHT))
                .rounded(px(8.))
                .bg(theme.row_hover)
                .border_1()
                .border_color(theme.sidebar_overlay_border)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(
                    div()
                        .px(px(7.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(theme.sidebar_dim_text)
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(crate::ui::settings::strings::t("browser.sidebar.drag_to_add_favorites")),
                )
        });
        let grid = (!tiles.is_empty() || grid_height > 0.).then(|| {
            div()
                .id("browser.sidebar.favorites")
                .role(Role::Group)
                .accessibility_id("browser.sidebar.favorites")
                .aria_label(t("browser.onboarding.top_sites_favorites"))
                .absolute()
                .top(px(favorites_drag::GUIDE_GAP))
                .left(px(0.))
                .w(width)
                .h(px(grid_height))
                .child(window_drag::area(BarPress::Drag))
                .children(tiles)
        });
        let padding = theme::SIDEBAR_OUTER_PADDING;
        let entry = div()
            .id("browser.sidebar.favorites-entry")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .w(width)
            .h(px(room.height.max(favorites_drag::ENTRY_HEIGHT)))
            .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                let dragged = event.drag(cx);
                let single = dragged.tabs.len() == 1;
                let position = event.event.position;
                let at = position - event.bounds.origin;
                // Held above the list's top, as AppKit's `showsEmptyAppGuide` asks only of the pointer's height: past
                // the window's leading edge too, though not over the page.
                let toward_page = if this.sidebar_on_right { -at.x } else { at.x - event.bounds.size.width };
                let reached = single && at.y < px(favorites_drag::ENTRY_HEIGHT) && toward_page <= padding;
                let inside = single && event.bounds.contains(&position);
                let container =
                    CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
                let projection = (inside
                    && this.session.can_drop_tabs_into(&dragged.tab, &dragged.tabs, container, None))
                .then(|| (dragged.tab.clone(), favorites_drag::GridSlot { before: None, slot: 0 }));
                if this.favorites_motion.projection != projection || this.favorites_motion.guide_reached != reached {
                    this.favorites_motion.projection = projection;
                    this.favorites_motion.guide_reached = reached;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                let Some(before) = this.favorites_motion.drop_before() else { return };
                this.favorites_motion.projection = None;
                this.begin_landing(dragged, true, window);
                this.drop_in_favorites(dragged, before, window, cx);
            }));
        div()
            .relative()
            .flex_none()
            .w(width)
            .h(px(room.height))
            .children(guide)
            .children(grid)
            .child(entry)
            .into_any_element()
    }

    /// The Spaces' pages side by side, one sidebar width apart, sliding to the selected one. They slide across the
    /// sidebar's padding, clipped only by its edges. A two-finger swipe sideways pulls them along.
    fn render_pager(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let inset = theme::SIDEBAR_OUTER_PADDING;
        let width = self.sidebar_width - inset * 2.;
        let stride = width + inset * 2.;
        // At rest the pages stand on the selected Space, wherever a reordering of the Spaces put it.
        if self.space_draft.is_none() && self.pager_swipe.is_none() && !self.space_pager.is_running() {
            let index = self.selected_space_index() as f32;
            if self.space_pager.target() != index {
                self.space_pager.jump(index);
            }
        }
        let dragged = self.pager_swipe.as_ref().map_or(0., |swipe| swipe.shown);
        let position = self.space_pager.value() - dragged / f32::from(stride);
        if self.space_pager.is_running() {
            window.request_animation_frame();
        }
        let spaces = self.session.spaces.clone();
        let mut pager = div().relative().h_full().mx(-inset).overflow_hidden();
        // Past the last Space a swipe pulls the circle with a plus into the gap it opens.
        match self.pager_swipe.as_ref().and_then(|swipe| swipe.pull.map(|pull| (pull, swipe.shown))) {
            Some((pull, shown)) => self.space_pull.follow(pull, (-shown).max(0.), width, inset),
            None => self.space_pull.release(),
        }
        // A Space being set up is a page after the last one.
        let draft_distance = spaces.len() as f32 - position;
        // The name field already has focus. Keep it in the tree even on the first frames of a
        // slide across several Spaces, or the window hands its keyboard focus back to the page.
        if self.space_draft.is_some() {
            let page = self.render_creation_page(width, theme, window, cx);
            // AppKit's pager ends at the line over the footer, half a section's spacing and the line above the dock:
            // the page's buttons stand from there.
            let above_footer = theme::SIDEBAR_SECTION_SPACING / 2. + px(1.);
            pager = pager.child(
                div()
                    .absolute()
                    .top(px(0.))
                    .bottom(above_footer)
                    .left(inset + stride * draft_distance)
                    .w(width)
                    .child(page),
            );
        }
        // Pages out of sight are left out, unless assistive technology reads the window: AppKit keeps every Space's
        // page laid out beside the shown one, so their rows stay in its accessibility tree. The sidebar's edges clip
        // them from sight and from the pointer.
        // During creation only the draft is usable. Keep the outgoing page for the slide, then retire its rows.
        let lays_out_all = self.space_draft.is_none() && window.is_a11y_active();
        for (index, space) in spaces.into_iter().enumerate() {
            let distance = index as f32 - position;
            if distance.abs() >= 1. && !lays_out_all {
                continue;
            }
            let page = if distance.abs() >= 1. {
                crate::ui::favicons::out_of_sight(|| self.render_space_page(space, theme, window, cx))
            } else {
                self.render_space_page(space, theme, window, cx)
            };
            pager = pager.child(
                div().absolute().top(px(0.)).bottom(px(0.)).left(inset + stride * distance).w(width).child(page),
            );
        }
        if let Some(circle) = self.space_pull.render(theme, window) {
            pager = pager.child(circle);
        }
        // Where the pages are, for the window's swipes (`swipes.rs`): a sideways swipe that begins over them is the
        // pager's, before the lists under them take it as a scroll.
        let frame = self.pager_frame.clone();
        let stride_points = f32::from(stride);
        pager = pager.child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds: gpui::Bounds<Pixels>, _, _, _| frame.set(Some((bounds, stride_points))),
            )
            .absolute()
            .size_full(),
        );
        pager.into_any_element()
    }

    /// The fingers came down at `position`: over the pages they may swipe them. A gesture gets its axis from its
    /// first point that moves, leaning sideways (`BrowserSwipeAxisLock`); the pages follow at half the fingers'
    /// distance, held back past the first and last Space; a quick swipe turns the page, a slow one has to pass the
    /// middle. On the first Space a swipe to the right pulls the Library in instead, as AppKit's sidebar does; past
    /// the last one a swipe to the left pulls in a new Space, whose page comes after the last one.
    pub(super) fn begin_pager_swipe(&mut self, position: gpui::Point<Pixels>) {
        // A swipe back from the new Space's page returns to the last Space.
        self.pager_swipe = self
            .pager_frame
            .get()
            .filter(|(bounds, _)| {
                bounds.contains(&position) && !self.resizing_sidebar && self.library.section.is_none()
            })
            .map(|(_, stride)| PagerSwipe { stride, ..Default::default() });
    }

    /// The fingers moved: whether the pager takes the move.
    pub(super) fn pager_swipe_moved(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) -> bool {
        // The page that sets up a new Space comes after the last one.
        let creating = self.space_draft.is_some();
        let index = if creating { self.session.spaces.len() } else { self.selected_space_index() };
        let count = self.session.spaces.len() + usize::from(creating);
        let Some(swipe) = &mut self.pager_swipe else { return false };
        if swipe.sideways.is_none() && (dx != 0. || dy != 0.) {
            swipe.sideways = Some(dx.abs() >= dy.abs() * 0.8);
        }
        if swipe.sideways != Some(true) {
            return false;
        }
        swipe.started.get_or_insert_with(crate::clock::Instant::now);
        swipe.raw += dx * 0.5;
        let raw = swipe.raw;
        let pulls_library = index == 0 && raw > 0.;
        // The Library follows from where it stands: a pull may catch it still on its way out.
        let begins_pull = pulls_library && swipe.library.is_none();
        if begins_pull {
            swipe.library = Some(self.library.shown.value());
        }
        (swipe.shown, swipe.pull) =
            if pulls_library { (0., None) } else { pager_translation(raw, index, count, creating, swipe.stride) };
        if let Some(from) = swipe.library {
            self.library.shown.jump(library_pull_progress(from, raw));
        }
        if begins_pull {
            // The Library comes in with its search field, as it opens with one.
            self.ensure_library_search(cx);
        }
        cx.notify();
        true
    }

    /// The fingers lifted (`released`), or the gesture was taken away: whether the pager had taken it.
    pub(super) fn end_pager_swipe(&mut self, released: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(swipe) = self.pager_swipe.take() else { return false };
        if swipe.sideways != Some(true) {
            return false;
        }
        self.finish_pager_swipe(swipe, released, window, cx);
        true
    }

    fn selected_space_index(&self) -> usize {
        let selected = &self.session.selected_space().id;
        self.session.spaces.iter().position(|space| space.id == *selected).unwrap_or(0)
    }

    fn finish_pager_swipe(&mut self, swipe: PagerSwipe, released: bool, window: &mut Window, cx: &mut Context<Self>) {
        let raw = swipe.raw;
        let stride = swipe.stride;
        let quick = swipe.started.is_some_and(|started| started.elapsed().as_secs_f64() < 0.5);
        if let Some(from) = swipe.library {
            // Still pulled in: a quick pull or one past the middle opens the Library, any other lets it go back.
            if raw > 0. {
                if released && (quick || library_pull_progress(from, raw) >= 0.5) {
                    self.open_library(self.library.last, window, cx);
                }
                // Let go too early, or in a window whose Library lacks the section used last.
                if self.library.section.is_none() {
                    self.library.shown.set(0., Curve::LIBRARY);
                }
                cx.notify();
                return;
            }
            // Pulled in and pushed back out past where it began: the Library is away, and the pages moved on.
            self.library.shown.set(0., Curve::LIBRARY);
        }
        let index = self.selected_space_index();
        let count = self.session.spaces.len();
        let creating = self.space_draft.is_some();
        // The pages go on from where the fingers left them.
        self.space_pager.jump(if creating { count } else { index } as f32 - swipe.shown / stride);
        // A pull past the last Space that filled the circle slides on to the new Space's page; one let go before
        // that springs back.
        if let Some(pull) = swipe.pull {
            if pull >= 1. {
                self.begin_creating_space(window, cx);
            } else {
                self.space_pager.set(index as f32, Curve::SPACE_SELECT);
            }
            cx.notify();
            return;
        }
        let turns = released && raw != 0. && (quick || raw.abs() >= stride / 2.);
        // Back from the new Space's page to the last Space leaves the new one unmade.
        if creating {
            if turns && raw > 0. {
                self.cancel_creating_space(window, cx);
            } else {
                self.space_pager.set(count as f32, Curve::SPACE_SELECT);
            }
            cx.notify();
            return;
        }
        let projected = if turns { if raw < 0. { -stride } else { stride } } else { 0. };
        let threshold = (stride * 0.28).min(140.).max(48.);
        let target = if projected <= -threshold {
            Some(index + 1)
        } else if projected >= threshold {
            index.checked_sub(1)
        } else {
            None
        }
        .filter(|target| *target < self.session.spaces.len());
        match target.and_then(|target| self.session.spaces.get(target)).map(|space| space.id.clone()) {
            Some(space) => {
                let previous = self.session.selected_space().id.clone();
                self.session.select_space(&space);
                self.space_selected(previous, window, cx);
            }
            None => self.space_pager.set(index as f32, Curve::SPACE_SELECT),
        }
        cx.notify();
    }

    /// A Space: its title row, then its rows in a list that scrolls.
    fn render_space_page(
        &mut self,
        space: openarc_core::sync::model::CoreSpaceSnapshot,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        let (rows, has_pinned) = self.session.visible_rows(&space);
        let space_id: SharedString = format!("browser.sidebar.space-header.{}", space.id).into();
        let hovered_space = self.row_hovered(&space_id, window);
        let collapsed = space.is_pinned_section_collapsed && has_pinned;
        // The chevron turns down as the pinned rows open (spring 0.3 s / 0.6), as AppKit's header does.
        let renaming_space = self
            .renaming
            .as_ref()
            .is_some_and(|renaming| renaming.kind == RenameKind::Space && renaming.tab == space.id);
        let (disclosure, reveal) = self
            .pinned_disclosure
            .entry(space.id.clone())
            .or_insert_with(|| (motion::Animated::new(if collapsed { 0. } else { 1. }), motion::Animated::new(0.)));
        disclosure.set(if collapsed { 0. } else { 1. }, Curve::DISCLOSURE);
        let turn = disclosure.value();
        let iconless = space.system_image_name == openarc_core::sync::model::default_space_icon();
        let hovered = hovered_space && has_pinned && !renaming_space;
        if iconless && has_pinned && !renaming_space {
            reveal.set(if hovered { 1. } else { 0. }, Curve::EaseInOut(0.1));
        } else {
            reveal.jump(0.);
        }
        let progress = if iconless { reveal.value() } else { 1. };
        if disclosure.is_running() || reveal.is_running() {
            window.request_animation_frame();
        }
        let title_x = theme::SIDEBAR_SPACE_TITLE_X + (theme::row_title_x() - theme::SIDEBAR_SPACE_TITLE_X) * progress;
        let icon_right = (theme::row_leading_column() + px(theme::SPACE_SYMBOL_SIZE + 4.)) / 2.;
        let opacity = ((progress - 0.35) / 0.65).clamp(0., 1.);
        let shows_chevron = if iconless { opacity > 0. } else { hovered };
        let space_icon = if shows_chevron {
            Some(symbol(&theme::themed_symbol("chevron.right"), theme::SPACE_SYMBOL_SIZE, Weight::Regular))
        } else {
            (!iconless).then(|| {
                symbol(&theme::themed_symbol(&space.system_image_name), theme::SPACE_SYMBOL_SIZE, Weight::Regular)
            })
        };
        let space_field = self
            .renaming
            .as_ref()
            .filter(|renaming| renaming.kind == RenameKind::Space && renaming.tab == space.id)
            .map(|renaming| {
                div()
                    .id(SharedString::from(format!("browser.sidebar.rename-space.{}", space.id)))
                    .accessibility_id(format!("browser.sidebar.rename-space.{}", space.id))
                    .role(Role::TextInput)
                    .aria_label(renaming.initial.clone())
                    .aria_value(renaming.input.read(cx).text().to_owned())
                    .key_context(RENAME_CONTEXT)
                    .size_full()
                    .on_action(cx.listener(|this, _: &CancelRename, window, cx| {
                        this.finish_rename(false, window, cx);
                        this.focus_page(window, cx);
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(renaming.input.clone())
                    .into_any_element()
            });
        let title_row = row_frame(
            RowLook {
                id: space_id.clone(),
                title: space.title.clone().into(),
                title_size: theme::space_font_size(),
                semibold: true,
                title_color: theme.sidebar_dim_text,
                // A Space without its own icon shows only its name.
                title_x: title_x + px(2.),
                icon: space_icon.as_ref().map(|glyph| {
                    div()
                        .relative()
                        .left((title_x - icon_right - px(1.)).min(px(0.)))
                        .opacity(opacity)
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(glyph.path.clone())
                                .w(glyph.size.width)
                                .h(glyph.size.height)
                                .when(shows_chevron, |chevron| {
                                    chevron.with_transformation(gpui::Transformation::rotate(gpui::radians(
                                        std::f32::consts::FRAC_PI_2 * turn,
                                    )))
                                })
                                .text_color(if shows_chevron { theme.secondary_text } else { theme.primary_text }),
                        )
                        .into_any_element()
                }),
                icon_size: if space_icon.is_some() {
                    gpui::size(px(theme::SPACE_SYMBOL_SIZE + 4.), px(theme::SPACE_SYMBOL_SIZE + 4.))
                } else {
                    gpui::size(px(0.), px(0.))
                },
                fill: if self.space_drop_lit == Some(space.id.clone()) {
                    Some(theme.row_selected)
                } else {
                    hovered_space.then_some(theme.row_hover)
                },
                indent: px(0.),
                trailing: width - theme::ROW_TRAILING_PADDING,
                slash: None,
                title_field: space_field,
                icon_fill: None,
                fill_left: None,
                caption: None,
                caption_color: theme.secondary_text,
            },
            1.,
            width,
            cx,
        )
        .role(Role::Button)
        .accessibility_id(space_id.clone())
        .aria_label(space.title.clone())
        .when(has_pinned, |row| row.aria_expanded(!collapsed))
        .on_hover({
            let space_id = space_id.clone();
            cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&space_id, *hovered, cx))
        })
        .on_mouse_down(MouseButton::Right, {
            let menu_space = space.id.clone();
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.show_space_menu(&menu_space, event.position, window, cx);
            })
        })
        // A tab let go on the Space's title goes first among its pinned rows, the title lit while it is over it.
        .on_drag_move({
            let lit = space.id.clone();
            cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                let over = event.bounds.contains(&event.event.position);
                if over && this.space_drop_lit.as_ref() != Some(&lit) {
                    this.space_drop_lit = Some(lit.clone());
                    cx.notify();
                } else if !over && this.space_drop_lit.as_ref() == Some(&lit) {
                    this.space_drop_lit = None;
                    cx.notify();
                }
            })
        })
        .on_drop({
            let target = space.id.clone();
            cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                this.space_drop_lit = None;
                this.drop_on_space_title(dragged, &target, window, cx);
            })
        })
        // So does a folder.
        .on_drag_move({
            let lit = space.id.clone();
            cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedFolder>, _, cx| {
                let over = event.bounds.contains(&event.event.position);
                if over && this.space_drop_lit.as_ref() != Some(&lit) {
                    this.space_drop_lit = Some(lit.clone());
                    cx.notify();
                } else if !over && this.space_drop_lit.as_ref() == Some(&lit) {
                    this.space_drop_lit = None;
                    cx.notify();
                }
            })
        })
        .on_drop({
            let target = space.id.clone();
            cx.listener(move |this, dragged: &DraggedFolder, window, cx| {
                this.space_drop_lit = None;
                let container = CoreSidebarContainer {
                    section: CoreSidebarSection::SpacePinned,
                    space_id: Some(target.clone()),
                    folder_id: None,
                };
                let first = this.session.sidebar_items(container.clone()).into_iter().next();
                this.drop_folder(dragged, container, first, window, cx);
            })
        })
        .on_click({
            let toggled = space.id.clone();
            cx.listener(move |this, _, window, cx| {
                // With pinned rows a press shows or hides them; without, it renames the Space, as AppKit's row.
                if has_pinned {
                    this.session.toggle_pinned_section(&toggled);
                    this.schedule_save(cx);
                    cx.notify();
                } else {
                    this.begin_rename_space(&toggled, window, cx);
                }
            })
        });

        // The rows in order with their heights; each sits at its own place, which moves when rows come or go
        // (0.12 s), and a row that comes fades in.
        let mut entries: Vec<(String, Pixels, AnyElement)> = Vec::new();
        // A Split View is one row, at the place of whichever of its panes comes first in the sidebar; its other
        // panes show in it.
        let mut placed_splits = std::collections::HashSet::new();
        // An incognito or Blank Window has no Spaces: its tabs go under a heading of their own.
        if self.is_spaceless() {
            let title = if self.is_incognito() {
                ts("browser.incognito.tabs.title")
            } else {
                ts("browser.sidebar.blank_window_tabs")
            };
            entries.push(("incognito".into(), INCOGNITO_HEADING_HEIGHT, incognito_heading(title, theme)));
        }
        for row in &rows.pinned {
            entries.push(match row {
                SidebarRow::Tab { id, depth } => match self.split_row_members(id) {
                    Some(members) if !placed_splits.insert(members.clone()) => continue,
                    Some(members) => (
                        format!("split:{}", members[0]),
                        theme::row_height(),
                        self.render_split_row(&members, *depth, width, theme, window, cx),
                    ),
                    None => (
                        format!("tab:{id}"),
                        theme::row_height(),
                        self.render_tab_row(id, *depth, width, theme, window, cx),
                    ),
                },
                SidebarRow::Folder { id, title, depth, expanded, shows_open_tabs } => (
                    format!("folder:{id}"),
                    theme::row_height(),
                    self.render_folder_row(id, title, *depth, *expanded, *shows_open_tabs, width, theme, window, cx),
                ),
            });
        }
        if has_pinned {
            // The divider between the pinned rows and the others, with Clear at its end while the pointer is over the
            // sidebar of the Space shown.
            let divider = self.render_divider(&space.id, &rows.temporary, width, theme, window, cx);
            entries.push(("divider".into(), theme::DIVIDER_HEIGHT, divider));
        }
        entries.push((
            "new-tab".into(),
            theme::row_height(),
            self.render_new_tab_row(&space.id, width, theme, window, cx),
        ));
        // Today, with its groups' headings and folders (`session/today.rs`), and the tabs agents' sessions own last
        // under Agents.
        let agents = crate::agent::owned_tabs(cx);
        let agents_title = t("browser.settings.agents_section");
        for row in self.session.today_rows_with_agents(&space.id, &agents, &agents_title) {
            entries.push(match row {
                TodayRow::Tab { id, indent } => match self.split_row_members(&id) {
                    Some(members) if !placed_splits.insert(members.clone()) => continue,
                    Some(members) => (
                        format!("split:{}", members[0]),
                        theme::row_height(),
                        self.render_split_row(&members, indent, width, theme, window, cx),
                    ),
                    None => (
                        format!("tab:{id}"),
                        theme::row_height(),
                        self.render_tab_row(&id, indent, width, theme, window, cx),
                    ),
                },
                TodayRow::Folder { id, title, expanded } => (
                    format!("folder:{id}"),
                    theme::row_height(),
                    self.render_folder_row(&id, &title, 0, expanded, false, width, theme, window, cx),
                ),
                TodayRow::Heading { id, title, run } => (
                    format!("heading:{id}:{run}"),
                    TODAY_HEADING_HEIGHT,
                    self.render_today_heading(&id, &title, width, theme, cx),
                ),
            });
        }
        // A split shared with a regular tab already has its row above the heading.
        if entries.last().is_some_and(|(id, ..)| id == "heading:agent:0") {
            entries.pop();
        }
        // A Space's first layout places its rows at once; later changes move them, on a folder's own curve right
        // after it collapses or expands.
        let first_layout = self.laid_out_spaces.insert(space.id.clone());
        let curve = self.row_curve();
        // A drop moves the rows on its own curve; rows appearing and leaving fade on the list's.
        let fade = if curve == Curve::ROW_MOVE { Curve::ROW_LIST } else { curve };
        let mut y = theme::SIDEBAR_LIST_END_INSET;
        let mut placed = Vec::new();
        let mut running = false;
        let mut present = std::collections::HashSet::new();
        // Reveal Tab in Sidebar's row, or its Split View's, which shows on the row of its first pane.
        let reveal_keys: Vec<String> = self
            .reveal_tab
            .as_ref()
            .filter(|_| space.id == self.session.selected_space().id)
            .map(|tab| {
                let members = self.split_row_members(tab).unwrap_or_else(|| vec![tab.clone()]);
                vec![format!("tab:{tab}"), format!("split:{}", members[0])]
            })
            .unwrap_or_default();
        let mut reveal_at = None;
        // Where each row lies, for a drag's drop.
        let mut measured: Vec<(String, f32, f32)> = Vec::new();
        // A tab landing from a drop: its row waits, in place, for the preview to arrive. A tab gone into a closed
        // folder lands on the nearest folder row that shows, one in a closed pinned section on the Space's title, as
        // AppKit's `restingFrame(for:)` finds them; those rows stay.
        let mut header_landing = None;
        let landing = self.drag_extras.landing.as_ref().filter(|landing| landing.is_landing()).and_then(|landing| {
            let has = |key: &str| entries.iter().any(|(entry, ..)| entry == key);
            let own = format!("{}:{}", if landing.folder { "folder" } else { "tab" }, landing.tab);
            if has(&own) {
                landing.stand_in.set(false);
                return Some((format!("{}/{own}", space.id), landing.to.clone(), true));
            }
            let mut folder = if landing.folder {
                let folder = self.session.folders.iter().find(|folder| folder.id == landing.tab)?;
                (folder.space_id == space.id).then(|| folder.parent_folder_id.clone())?
            } else {
                let tab = self.session.tab(&landing.tab)?;
                (tab.is_pinned() && tab.space_id() == space.id).then(|| tab.record.pinned_folder_id.clone())?
            };
            landing.stand_in.set(true);
            while let Some(id) = folder {
                let key = format!("folder:{id}");
                if has(&key) {
                    return Some((format!("{}/{key}", space.id), landing.to.clone(), false));
                }
                folder = self.session.folders.iter().find(|candidate| candidate.id == id)?.parent_folder_id.clone();
            }
            if collapsed {
                header_landing = Some(landing.to.clone());
            }
            None
        });
        for (key, height, element) in entries {
            if reveal_keys.contains(&key) {
                reveal_at = Some((y, height));
            }
            measured.push((key.clone(), f32::from(y), f32::from(height)));
            let ghost = key.strip_prefix("tab:").and_then(|id| {
                let tab = self.session.tab(id)?;
                let depth = rows.pinned.iter().find_map(|row| match row {
                    SidebarRow::Tab { id: pinned, depth } if pinned == id => Some(*depth),
                    _ => None,
                });
                Some(RowGhost {
                    title: tab.display_title().into(),
                    url: tab.url().to_owned(),
                    icon: tab.record.system_image_name.clone(),
                    depth: depth.unwrap_or(0),
                })
            });
            let key = format!("{}/{key}", space.id);
            present.insert(key.clone());
            let target = f32::from(y);
            let place = self.row_places.entry(key.clone()).or_insert_with(|| {
                if first_layout { RowPlace::resting(target) } else { RowPlace::arriving(target, fade) }
            });
            if place.leaving {
                // Back before it faded out (an undo): it fades in again.
                place.leaving = false;
                place.opacity.set(1., fade);
            }
            place.ghost = ghost;
            let landing_here = landing.as_ref().filter(|(landing, ..)| *landing == key);
            // Its own row hides until the preview arrives; a row standing in for it shows on.
            let hidden = landing_here.is_some_and(|(.., own)| *own);
            if hidden {
                place.y.jump(target);
            } else {
                motion::move_on(&mut place.y, target, curve);
            }
            running |= place.y.is_running() || place.opacity.is_running();
            placed.push(
                div()
                    .absolute()
                    .left(px(0.))
                    .w(width)
                    .top(px(place.y.value()))
                    .h(height)
                    .opacity(if hidden { 0. } else { place.opacity.value() })
                    .children(landing_here.map(|(_, to, _)| {
                        let to = to.clone();
                        gpui::canvas(move |bounds, _, _| to.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0()
                    }))
                    .child(element),
            );
            y += height + theme::sidebar_list_spacing();
        }
        // A closed tab's row fades out where it was while the rows below close up (0.12 s), as AppKit's does.
        let prefix = format!("{}/", space.id);
        let mut gone = Vec::new();
        for (key, place) in self.row_places.iter_mut() {
            if !key.starts_with(&prefix) || present.contains(key) {
                continue;
            }
            let Some(ghost) = place.ghost.clone() else {
                gone.push(key.clone());
                continue;
            };
            if !place.leaving {
                place.leaving = true;
                place.opacity.set(0., fade);
            }
            if !place.opacity.is_running() && place.opacity.value() <= 0. {
                gone.push(key.clone());
                continue;
            }
            running = true;
            placed.push(
                div()
                    .absolute()
                    .left(px(0.))
                    .w(width)
                    .top(px(place.y.value()))
                    .h(theme::row_height())
                    .opacity(place.opacity.value())
                    .child(ghost_row(&ghost, key, width, theme, cx)),
            );
        }
        for key in gone {
            self.row_places.remove(&key);
        }
        if running {
            window.request_animation_frame();
        }
        let total = y - theme::sidebar_list_spacing() + theme::SIDEBAR_LIST_END_INSET;
        let scroll = self.sidebar_scroll.entry(space.id.clone()).or_default().clone();
        if let Some((top, height)) = reveal_at {
            // Scrolled the least that shows the whole row, as AppKit's `ensureDestinationVisible`, once the list has
            // been laid out.
            let visible = scroll.bounds().size.height;
            if visible > px(0.) {
                self.reveal_tab = None;
                let scrolled = -scroll.offset().y;
                let to = if top < scrolled {
                    Some(top)
                } else if top + height > scrolled + visible {
                    Some(top + height - visible)
                } else {
                    None
                };
                if let Some(to) = to {
                    scroll.set_offset(gpui::point(px(0.), -to.max(px(0.))));
                }
            }
            window.request_animation_frame();
        }
        // A drag finds where it would land in the selected Space's rows; the line or the lit folder shows it.
        let selected = space.id == self.session.selected_space().id;
        if !cx.has_active_drag() {
            self.sidebar_drop = None;
            self.space_drop_lit = None;
            self.dock_drop = None;
            self.end_sidebar_drag_extras();
        }
        let (drop_band, drop_line) = if selected {
            self.drop_rows = self.drop_rows_of(&space.id, &measured);
            self.empty_today_top = sidebar_drop::empty_today_top(&measured, rows.temporary.is_empty());
            self.render_drop_marks(&measured, width, theme)
        } else {
            (None, None)
        };
        let list_scroll = scroll.clone();
        let folder_scroll = scroll.clone();
        let files_scroll = scroll.clone();
        let links_scroll = scroll.clone();
        // Past its top or bottom the list follows the fingers held back, and springs back (`scroll_gestures`).
        let now = crate::clock::Instant::now();
        let elastic = self.sidebar_elastic.entry(space.id.clone()).or_default();
        let stretch = elastic.stretch(now);
        if elastic.is_moving(now) {
            window.request_animation_frame();
        }
        let list = div()
            .id(SharedString::from(format!("sidebar-list-{}", space.id)))
            .relative()
            .top(px(stretch))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .when(selected, |list| {
                list.on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedTab>, window, cx| {
                    let position = event.event.position;
                    // Near the edges it scrolls, in the margins it changes Spaces, on a row's middle it offers a
                    // split, which takes the place of the line.
                    let tab = event.drag(cx).tab.clone();
                    let single = event.drag(cx).tabs.len() == 1;
                    if this.sidebar_drag_moved(&tab, single, position, event.bounds, &list_scroll, window, cx) {
                        if this.sidebar_drop.take().is_some() {
                            cx.notify();
                        }
                        return;
                    }
                    let proposal = event.bounds.contains(&position).then(|| {
                        let y = position.y - event.bounds.origin.y - list_scroll.offset().y;
                        let dragged = event.drag(cx);
                        this.drop_proposal(&dragged.tab, &dragged.tabs, f32::from(y))
                    });
                    let proposal = proposal.flatten();
                    if this.sidebar_drop != proposal {
                        this.sidebar_drop = proposal;
                        cx.notify();
                    }
                }))
                // A folder finds the pinned rows' lines and folders.
                .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedFolder>, window, cx| {
                    let position = event.event.position;
                    let folder = event.drag(cx).folder.clone();
                    this.sidebar_drag_moved(&folder, false, position, event.bounds, &folder_scroll, window, cx);
                    let proposal = event.bounds.contains(&position).then(|| {
                        let y = position.y - event.bounds.origin.y - folder_scroll.offset().y;
                        this.folder_drop_proposal(&folder, f32::from(y))
                    });
                    let proposal = proposal.flatten();
                    if this.sidebar_drop != proposal {
                        this.sidebar_drop = proposal;
                        cx.notify();
                    }
                }))
                .on_drop(cx.listener(|this, dragged: &DraggedFolder, window, cx| {
                    this.end_sidebar_drag_extras();
                    let Some(proposal) = this.sidebar_drop.take() else { return };
                    this.begin_folder_landing(dragged, window);
                    this.drop_folder(dragged, proposal.container, proposal.before, window, cx);
                }))
                // Files from other apps find the line as a tab does, and open there.
                .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, cx| {
                    let position = event.event.position;
                    let proposal = event.bounds.contains(&position).then(|| {
                        let y = position.y - event.bounds.origin.y - files_scroll.offset().y;
                        this.link_drop_proposal(f32::from(y))
                    });
                    let proposal = proposal.flatten();
                    if this.sidebar_drop != proposal {
                        this.sidebar_drop = proposal;
                        cx.notify();
                    }
                }))
                .on_drop(
                    cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| this.drop_files(paths, window, cx)),
                )
                // So do links from pages and other apps.
                .on_drag_move(cx.listener(move |this, event: &gpui::DragMoveEvent<gpui::ExternalLinks>, _, cx| {
                    let position = event.event.position;
                    let links = event.drag(cx);
                    let carries = !sidebar_drop::link_urls(links).is_empty();
                    let proposal = (carries && event.bounds.contains(&position)).then(|| {
                        let y = position.y - event.bounds.origin.y - links_scroll.offset().y;
                        this.link_drop_proposal(f32::from(y))
                    });
                    let proposal = proposal.flatten();
                    if this.sidebar_drop != proposal {
                        this.sidebar_drop = proposal;
                        cx.notify();
                    }
                }))
                .on_drop(
                    cx.listener(|this, links: &gpui::ExternalLinks, window, cx| this.drop_links(links, window, cx)),
                )
                .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                    if this.drop_with_extras(dragged, this.sidebar_drop.clone(), window, cx) {
                        this.sidebar_drop = None;
                        return;
                    }
                    if this.sidebar_drop.is_some() {
                        this.begin_landing(dragged, false, window);
                    }
                    this.drop_in_list(dragged, window, cx);
                }))
            })
            // The list's empty places move the window: a layer under its rows, over all of them and at least the
            // list's height, so it never makes the rows taller than they are.
            .child(
                div()
                    .id(SharedString::from(format!("browser.sidebar.space-background.{}", space.id)))
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .w_full()
                    .h(total)
                    .min_h_full()
                    // A double click there opens a new tab, as New Tab does; the first press still moves the window.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                            // Both clicks belong to the empty place. The second of two quick ones on close buttons
                            // may come through the gap a closed row leaves while the others move up.
                            let first = this.empty_place_pressed.take();
                            if event.click_count == 1 {
                                this.empty_place_pressed = this.hovered_row.is_none().then(crate::clock::Instant::now);
                            } else if event.click_count == 2
                                && first.is_some_and(|pressed| pressed.elapsed() < std::time::Duration::from_secs(1))
                                && this.command_bar.is_none()
                            {
                                cx.stop_propagation();
                                this.new_tab(&NewTab, window, cx);
                            }
                        }),
                    )
                    // A right click there opens the Space's menu, as on its title row.
                    .on_mouse_down(MouseButton::Right, {
                        let menu_space = space.id.clone();
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.show_space_menu(&menu_space, event.position, window, cx);
                        })
                    })
                    .child(window_drag::area(BarPress::DragNotDoubleClick)),
            )
            .child(div().relative().w(width).h(total).children(drop_band).children(placed).children(drop_line))
            .children(self.render_landing(theme, window));
        let list = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .child(self.sidebar_list_gestures(&space.id, &scroll, cx))
            .child(list);
        // An incognito window shows no Space's title above its tabs.
        // Hide Space Header leaves it out too, but for the Space being renamed.
        let shows_title = !self.is_spaceless() && (super::shows_space_header() || renaming_space);
        let title_row =
            shows_title.then_some(title_row.children(header_landing.map(|to| {
                gpui::canvas(move |bounds, _, _| to.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0()
            })));
        div().size_full().flex().flex_col().children(title_row).child(list).into_any_element()
    }

    /// Takes a trackpad's up and down scrolls over a Space's list before the list does, for its elastic edges; a
    /// sideways gesture goes on to the Space pager. It lies under the list, so the rows keep the pointer.
    fn sidebar_list_gestures(&self, space_id: &str, scroll: &gpui::ScrollHandle, cx: &mut Context<Self>) -> AnyElement {
        let browser = cx.entity().downgrade();
        let space_id = space_id.to_owned();
        let scroll = scroll.clone();
        gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let gpui::ScrollDelta::Pixels(delta) = event.delta else { return };
                    let taken = browser
                        .update(cx, |this, cx| {
                            // The Library over the sidebar has its own lists and swipe.
                            if this.library.section.is_some() {
                                return false;
                            }
                            let elastic = this.sidebar_elastic.entry(space_id.clone()).or_default();
                            let offset = scroll.offset();
                            let now = crate::clock::Instant::now();
                            let to = elastic.scroll(
                                event.touch_phase,
                                f32::from(delta.x),
                                f32::from(delta.y),
                                f32::from(offset.y),
                                f32::from(scroll.max_offset().y),
                                now,
                            );
                            if let Some(to) = to {
                                scroll.set_offset(gpui::point(offset.x, px(to)));
                            }
                            if to.is_some() || elastic.is_moving(now) {
                                cx.notify();
                            }
                            to.is_some()
                        })
                        .unwrap_or(false);
                    if taken {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// A plain press on a tab not shown shows it at once, as the AppKit row's `selectOnPress` does; a press on the
    /// tab shown still renames it on release, and a picked row waits for the release, as a drag from it carries the
    /// pick.
    fn select_on_press(
        &mut self,
        tab: &str,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_on_press = None;
        let modifiers = event.modifiers;
        if event.click_count != 1 || modifiers.platform || modifiers.shift || modifiers.control || modifiers.alt {
            return;
        }
        let renaming =
            self.renaming.as_ref().is_some_and(|renaming| renaming.kind == RenameKind::Tab && renaming.tab == tab);
        let shown = !self.opens_new_tab() && self.session.shown_tab().is_some_and(|shown| shown.id() == tab);
        if renaming || shown || self.is_picked(tab) || self.pick_on_click(tab, &modifiers, cx) {
            return;
        }
        self.finish_rename(true, window, cx);
        self.shown_before_press = self.session.shown_tab().map(|shown| shown.id().to_owned());
        // Keep the tab's keyboard focus when this press reaches the window root's track_focus listener.
        window.prevent_default();
        self.select_tab(tab, window, cx);
        self.selected_on_press = Some(tab.to_owned());
    }

    /// Whether the row with this id shows the pointer over it: only in the key window, as the AppKit rows track the
    /// pointer (`activeInKeyWindow`), and not after a drag until the pointer moves, as AppKit's tracking areas see
    /// nothing until then once its dragging session ends.
    fn row_hovered(&self, id: &str, window: &Window) -> bool {
        self.controlled_hover.as_deref() == Some(id)
            || ((crate::agent::shows_hover(window) || self.previews_row(id))
                && self.hover_rest.is_none()
                && self.hovered_row.as_deref() == Some(id))
    }

    /// Takes the pointer's place without counting it as movement.
    fn note_pointer_at(&mut self, position: gpui::Point<Pixels>) {
        if let Some((at, when)) = &mut self.pointer_moved {
            *at = position;
            let _ = when;
        } else {
            self.pointer_moved = Some((position, crate::clock::Instant::now() - std::time::Duration::from_secs(1)));
        }
    }

    /// Notes where and when the pointer last moved or scrolled, for rows that come in under it.
    pub(super) fn pointer_watch(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moved = this.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    moved
                        .update(cx, |this, _| {
                            if this.pointer_moved.is_none_or(|(at, _)| at != event.position) {
                                this.pointer_moving = !std::mem::take(&mut this.pointer_after_activation);
                                this.pointer_moved = Some((event.position, crate::clock::Instant::now()));
                            }
                        })
                        .ok();
                });
                // A press or release where the pointer already is (a click posted to the app, a menu's) moves
                // nothing: the next move from there is the movement.
                let pressed = this.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        pressed.update(cx, |this, _| this.note_pointer_at(event.position)).ok();
                    }
                });
                let released = this.clone();
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        released.update(cx, |this, _| this.note_pointer_at(event.position)).ok();
                    }
                });
                let scrolled = this.clone();
                window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, _, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let _ = event;
                    scrolled.update(cx, |this, _| this.pointer_scrolled = Some(crate::clock::Instant::now())).ok();
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    /// While the hover rests after a drag, watches the pointer: the first move from where the drag ended gives the
    /// rows their hover back and asks again for the preview the row under it wanted.
    pub(super) fn hover_rest_watch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rest = self.hover_rest?;
        let this = cx.entity().downgrade();
        Some(
            gpui::canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                        if phase != gpui::DispatchPhase::Bubble || event.position == rest {
                            return;
                        }
                        this.update(cx, |this, cx| this.end_hover_rest(window, cx)).ok();
                    });
                },
            )
            .absolute()
            .size_0()
            .into_any_element(),
        )
    }

    fn end_hover_rest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hover_rest.take().is_none() {
            return;
        }
        if let Some((source, anchor)) = self.rested_preview.take()
            && self.hovered_row.as_deref() == Some(anchor.as_ref())
        {
            self.link_preview_hover(source, anchor, true, window, cx);
        }
        cx.notify();
    }

    pub(super) fn set_hovered_row(&mut self, id: &str, hovered: bool, cx: &mut Context<Self>) {
        // A drag keeps the hover it started with, the carried tab's row showing its close button, as AppKit's rows
        // track nothing during a dragging session.
        if cx.has_active_drag() {
            return;
        }
        if hovered {
            // A row that came in under a resting pointer (a folder added, a sheet closed over the list) takes the
            // hover only once the pointer moves, as an AppKit row's tracking area reports only movement; until then
            // the rows rest as after a drag, and its preview waits. A move hovers the row in the move's own dispatch;
            // a row laid out under the pointer is hovered a frame later, unless the list just scrolled under it.
            let by_move = self.pointer_moving
                && self.pointer_moved.is_some_and(|(_, at)| at.elapsed() < std::time::Duration::from_millis(5));
            let by_scroll =
                self.pointer_scrolled.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(250));
            let by_close =
                self.closed_under_pointer.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(1000));
            if !by_move && !by_scroll && !by_close && self.hover_rest.is_none() {
                self.hover_rest = self.pointer_moved.map(|(at, _)| at);
            }
            self.hovered_row = Some(id.to_owned());
        } else if self.hovered_row.as_deref() == Some(id) {
            self.hovered_row = None;
        }
        cx.notify();
    }

    fn calendar_join_button(tab_id: &str, url: String, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let tab_id = tab_id.to_owned();
        let join_id = format!("browser.sidebar.calendar-join.{tab_id}");
        div()
            .id(SharedString::from(join_id.clone()))
            .role(Role::Button)
            .accessibility_id(join_id)
            .aria_label(t("browser.calendar.join"))
            .w(JOIN_WIDTH)
            .h(JOIN_HEIGHT)
            .rounded(px(6.))
            .bg(theme::accent_color())
            .flex()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .text_size(px(11.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(gpui::white())
            .child(t("browser.calendar.join"))
            // Its press is the button's, not the row's.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if this
                    .calendar_next_of(&tab_id)
                    .is_some_and(|next| next.joinable && next.event.join_url.as_ref() == Some(&url))
                {
                    this.open_meeting(&url, window, cx);
                }
            }))
    }

    fn render_tab_row(
        &mut self,
        tab_id: &str,
        depth: usize,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(tab) = self.session.tab(tab_id) else {
            return div().into_any_element();
        };
        let id: SharedString = format!("browser.sidebar.tab.{tab_id}").into();
        // While the command bar opens a new tab, New Tab shows as selected instead of the tab on screen.
        let selected = !self.opens_new_tab() && self.session.shown_tab().is_some_and(|shown| shown.id() == tab_id);
        let hovered = self.row_hovered(&id, window);
        let title: SharedString = tab.display_title().into();
        // A pinned calendar shows its meeting on or next in its title, and when under it (`calendarNext`).
        let meeting = if tab.is_pinned() { self.calendar_next_of(tab_id) } else { None };
        let shown_title: SharedString =
            meeting.as_ref().map_or_else(|| title.clone(), |next| super::calendar::meeting_title(&next.event).into());
        let meeting_caption = meeting.as_ref().map(BrowserWindow::calendar_caption);
        let indent = theme::FOLDER_INDENT * depth as f32;
        let away = tab.is_away_from_pinned();
        let join_x = width - theme::ROW_TRAILING_PADDING - JOIN_WIDTH;
        let close_x = if meeting.as_ref().is_some_and(|next| next.joinable) {
            join_x - px(4.) - theme::CLOSE_BUTTON_SIZE
        } else {
            width - theme::CLOSE_BUTTON_TRAILING_PADDING - theme::CLOSE_BUTTON_SIZE
        };
        let (motion, scale) = row_press(&id, window, cx);
        // A pinned tab away from its page splits its hover in two: over its icon, "Back to Pinned URL" and a press
        // that goes back there; over its title, the row. The slash between them goes while hovered, except over the
        // title of the tab shown.
        let icon_hovered = away && hovered && self.pinned_icon_hovered.as_deref() == Some(tab_id);
        let slash_visible = away && !(hovered && (!selected || icon_hovered));
        // A site in Developer Mode shows its host (and port) under the title, as AppKit's row does.
        let developer_host = developer_caption(tab.url());
        // A pinned row Tidy Tab Titles just renamed says how to rename it, as its title sweeps once.
        let (rename_hint, sweep) = match self.rename_hint(tab_id, window) {
            Some((hint, sweep)) if !tab.is_favorite() => (Some(hint), sweep),
            _ => (None, None),
        };
        let caption = self
            .row_captions
            .entry(tab_id.to_owned())
            .or_insert_with(|| Animated::new(if developer_host.is_some() || meeting.is_some() { 1. } else { 0. }));
        let captioned = icon_hovered || developer_host.is_some() || rename_hint.is_some() || meeting_caption.is_some();
        caption.set(if captioned { 1. } else { 0. }, Curve::CAPTION);
        let caption_progress = caption.value();
        if caption.is_running() {
            window.request_animation_frame();
        }
        let close_tip_id: SharedString = format!("browser.sidebar.close-tab.{tab_id}").into();
        // A row being renamed shows no close button, as AppKit's.
        let renaming_this =
            self.renaming.as_ref().is_some_and(|renaming| renaming.kind == RenameKind::Tab && renaming.tab == tab_id);
        let close = (hovered && !renaming_this).then(|| {
            let close_id = tab_id.to_owned();
            let remove_pin = self.session.sidebar_removes_pin(tab_id);
            let mut tip = TooltipContent::new(t(if tab.is_pinned() {
                "browser.tab.close_action"
            } else {
                "browser.tab.archive_tooltip"
            }));
            if selected {
                tip.keys = vec!["⌘".into(), "W".into()];
            }
            let tip = self.button_tooltip(close_tip_id.clone(), tip, cx);
            chrome_button_hovered(
                SharedString::from(format!("browser.sidebar.close-tab.{tab_id}")),
                if tab.is_pinned() && !remove_pin { "drawn.minus" } else { "drawn.xmark" },
                ButtonStyle { swallows_press: true, ..ButtonStyle::sidebar_close(theme) },
                PressEffect::None,
                true,
                theme,
                window,
                cx,
                tip,
            )
            .role(Role::Button)
            .accessibility_id(format!("browser.sidebar.close-tab.{tab_id}"))
            .aria_label(t("browser.tab.close_action"))
            .child(tooltip::anchor(&self.tooltips.anchors, close_tip_id.clone()))
            .absolute()
            .left(close_x)
            .top((theme::row_height() - theme::CLOSE_BUTTON_SIZE) / 2.)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.closed_under_pointer = Some(crate::clock::Instant::now());
                // A selection change between painting and clicking must never turn a minus into a removal.
                if remove_pin && this.session.sidebar_removes_pin(&close_id) {
                    this.remove_tab_with_undo(&close_id, window, cx);
                } else {
                    this.close_tab_asking(&close_id, window, cx);
                }
            }))
        });
        // Keep Join still when Close appears beside it on hover.
        let join = meeting
            .as_ref()
            .filter(|next| next.joinable && !renaming_this)
            .and_then(|next| next.event.join_url.clone());
        // While another tab is shared in a call, the row offers to be shared in its place: where the close button
        // goes, and before it while the row is hovered, as AppKit's row (`window/tab_share.rs`).
        let share_x = if close.is_some() { close_x - theme::CLOSE_BUTTON_SIZE - px(2.) } else { close_x };
        let share = (!renaming_this && self.share_recipient_page(tab_id).is_some()).then(|| {
            let share_tab = tab_id.to_owned();
            let share_tip_id: SharedString = format!("browser.sidebar.share-tab-instead.{tab_id}").into();
            let label = crate::ui::settings::strings::t("browser.screen_share.share_tab_instead");
            let tip = self.button_tooltip(share_tip_id.clone(), TooltipContent::new(label.clone()), cx);
            chrome_button_hovered(
                share_tip_id.clone(),
                "rectangle.on.rectangle",
                ButtonStyle { swallows_press: true, ..ButtonStyle::sidebar_close(theme) },
                PressEffect::None,
                true,
                theme,
                window,
                cx,
                tip,
            )
            .role(Role::Button)
            .accessibility_id(format!("browser.sidebar.share-tab-instead.{tab_id}"))
            .aria_label(label)
            .child(tooltip::anchor(&self.tooltips.anchors, share_tip_id))
            .absolute()
            .left(share_x)
            .top((theme::row_height() - theme::CLOSE_BUTTON_SIZE) / 2.)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.share_tab_instead(&share_tab, window, cx);
            }))
        });
        // A tab with a Peek card, shown or put away, shows the card's site in a badge where its close button goes,
        // while that does not show.
        let peek_badge = (close.is_none() && share.is_none() && join.is_none() && !renaming_this)
            .then(|| self.peek_page(tab_id).map(str::to_owned))
            .flatten();
        // The title ends at Share This Tab Instead, the close button, 4 pt before the badge, or at the row's padding.
        let trailing = if share.is_some() {
            share_x
        } else if close.is_some() {
            close_x
        } else if join.is_some() {
            join_x - px(4.)
        } else if peek_badge.is_some() {
            close_x + PEEK_BADGE_INSET - px(4.)
        } else {
            width - theme::ROW_TRAILING_PADDING
        };
        let title_field =
            self.renaming.as_ref().filter(|renaming| renaming.kind == RenameKind::Tab && renaming.tab == tab_id).map(
                |renaming| {
                    div()
                        .id(SharedString::from(format!("browser.sidebar.rename-tab.{tab_id}")))
                        .accessibility_id(format!("browser.sidebar.rename-tab.{tab_id}"))
                        .role(Role::TextInput)
                        .aria_label(renaming.initial.clone())
                        .aria_value(renaming.input.read(cx).text().to_owned())
                        .key_context(RENAME_CONTEXT)
                        .size_full()
                        .on_action(cx.listener(|this, _: &CancelRename, window, cx| {
                            this.finish_rename(false, window, cx);
                            this.focus_page(window, cx);
                        }))
                        // A press in the field places the caret; it is no press on the row.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(renaming.input.clone())
                        .into_any_element()
                },
            );
        // Away from its pinned page, the title moves past the slash: 10 pt after the icon.
        let label_x = if away {
            indent + (theme::row_leading_column() + theme::FAVICON_SIZE) / 2. + px(10.)
        } else {
            indent + theme::row_title_x()
        };
        // A tab with sound shows a speaker between its icon and its title that mutes it; a muted one a crossed-out
        // one that plays it again.
        let muted = self.muted.contains(tab_id);
        let renaming_here =
            self.renaming.as_ref().is_some_and(|renaming| renaming.kind == RenameKind::Tab && renaming.tab == tab_id);
        let speaker = ((muted || self.audible.contains(tab_id)) && !renaming_here).then(|| {
            let speaker_id = tab_id.to_owned();
            let name = if muted { "unmute" } else { "mute" };
            chrome_button(
                SharedString::from(format!("browser.sidebar.{name}-tab.{tab_id}")),
                if muted { "speaker.slash.fill" } else { "speaker.wave.2.fill" },
                ButtonStyle { size: MUTE_BUTTON_SIZE, swallows_press: true, ..ButtonStyle::sidebar_close(theme) },
                PressEffect::None,
                true,
                theme,
                window,
                cx,
            )
            .role(Role::Button)
            .accessibility_id(format!("browser.sidebar.{name}-tab.{tab_id}"))
            .aria_label(if muted { ts("browser.tab.unmute_action") } else { ts("browser.tab.mute_action") })
            .absolute()
            .left(label_x - px(1.))
            .top((theme::row_height() - MUTE_BUTTON_SIZE) / 2.)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_tab_muted(&speaker_id, !muted, cx);
            }))
        });
        let select_id = tab_id.to_owned();
        let title_for_tip = title.clone();
        let hover_id = id.clone();
        // A row picked with Command or Shift shows the selection's fill a little fainter, unless it is the one shown;
        // a drag from it carries every picked tab.
        let picked = !selected && self.is_picked(tab_id);
        let carried = self.drag_tabs_of(tab_id);
        let dragged = DraggedTab {
            incognito: self.is_incognito(),
            tab: tab_id.to_owned(),
            tabs: carried.tab_ids,
            source: cx.entity_id(),
            title: title.clone(),
            url: tab.url().to_owned(),
            width,
            tile: None,
        };
        row_frame(
            RowLook {
                id: id.clone(),
                title: shown_title,
                title_size: theme::row_font_size(),
                semibold: false,
                title_color: theme.sidebar_row_text,
                // Away from its pinned page, the title moves past the slash: 10 pt after the icon.
                title_x: label_x + px(2.) + if speaker.is_some() { MUTE_BUTTON_SIZE - px(1.) } else { px(0.) },
                // Change Icon's symbol or emoji in place of the site's icon, as the AppKit row shows it.
                icon: Some(match tab.record.system_image_name.as_deref() {
                    Some(name) => crate::ui::icon_picker::icon(
                        name,
                        f32::from(theme::FAVICON_SIZE),
                        Weight::Semibold,
                        theme.primary_text,
                    ),
                    None => tab_page_icon(tab.url(), Some(tab.id()), theme),
                }),
                icon_size: gpui::size(theme::FAVICON_SIZE, theme::FAVICON_SIZE),
                fill: if selected {
                    Some(theme.row_selected)
                } else if picked {
                    Some(gpui::Rgba {
                        a: theme.row_selected.a * super::sidebar_pick::PICKED_FILL_SCALE,
                        ..theme.row_selected
                    })
                } else {
                    (hovered && !icon_hovered).then_some(theme.row_hover)
                },
                indent,
                trailing,
                slash: slash_visible.then_some(theme.sidebar_pinned_slash),
                title_field,
                icon_fill: icon_hovered.then_some((theme.row_hover, selected)),
                fill_left: (away && hovered && !selected && !picked && !icon_hovered)
                    .then(|| indent + theme::row_height() - px(4.)),
                // Command held over the icon: a press separates the page instead, as the caption says.
                caption: (caption_progress > 0.).then(|| {
                    let separates = icon_hovered && window.modifiers().secondary(cx);
                    let text: SharedString = if separates {
                        t("browser.pinned_tab.separate").into()
                    } else if icon_hovered {
                        t("browser.pinned_tab.back_to_pinned_url").into()
                    } else if let Some(host) = &developer_host {
                        host.clone().into()
                    } else if let Some(hint) = &rename_hint {
                        hint.clone().into()
                    } else if let Some(caption) = &meeting_caption {
                        caption.clone().into()
                    } else {
                        t("browser.pinned_tab.back_to_pinned_url").into()
                    };
                    (text, caption_progress)
                }),
                caption_color: theme.secondary_text,
            },
            scale,
            width,
            cx,
        )
        .role(Role::Button)
        .accessibility_id(id)
        .aria_label(title)
        .when(selected || picked, |row| row.aria_selected(true))
        .when(selected && developer_host.is_some(), |row| row.child(developer_border(width, indent)))
        .children(sweep.map(|progress| {
            let title_left = label_x + px(2.) + if speaker.is_some() { MUTE_BUTTON_SIZE - px(1.) } else { px(0.) };
            Self::render_sweep(progress, title_left, width - trailing)
        }))
        .children(peek_badge.map(|url| {
            // The card page's own icon, or a globe in the secondary text's color, as AppKit's badge falls back: not
            // another page's of its site.
            let icon = match favicons::icon(&url) {
                Some(image) => gpui::img(image).size_full().into_any_element(),
                None => {
                    let side = f32::from(PEEK_BADGE_SIZE - px(6.));
                    let glyph = symbol(&theme::themed_symbol("globe"), side, Weight::Regular);
                    let scale = (side / f32::from(glyph.size.width)).min(side / f32::from(glyph.size.height));
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            gpui::svg()
                                .path(glyph.path)
                                .w(glyph.size.width * scale)
                                .h(glyph.size.height * scale)
                                .text_color(theme.secondary_text),
                        )
                        .into_any_element()
                }
            };
            div()
                .absolute()
                .left(close_x + PEEK_BADGE_INSET)
                .top((theme::row_height() - PEEK_BADGE_SIZE) / 2.)
                .size(PEEK_BADGE_SIZE)
                .rounded(PEEK_BADGE_SIZE / 2.)
                .bg(theme.row_hover)
                .child(div().absolute().left(px(3.)).top(px(3.)).size(PEEK_BADGE_SIZE - px(6.)).child(icon))
        }))
        // A drag resting on the row's middle offers a split: the half the tab will take shows.
        .children(self.split_drop_halves(tab_id, indent, width, theme))
        // Unread mail on a Gmail tab: a red dot 8 pt across, 4 pt in from the row's trailing and bottom edges.
        .when(self.unread_mail(tab_id) > 0, |row| {
            let dot = px(8.);
            let inset = px(4.);
            let bottom = px(4.);
            row.child(div().absolute().right(inset).bottom(bottom).size(dot).rounded(dot / 2.).bg(if theme.dark {
                gpui::rgb(0xFF453A)
            } else {
                gpui::rgb(0xFF3B30)
            }))
        })
        .when(away, |row| {
            let zone_tab = tab_id.to_owned();
            let back_tab = tab_id.to_owned();
            row.child(
                div()
                    .id(SharedString::from(format!("browser.sidebar.pinned-icon.{tab_id}")))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.sidebar.pinned-icon.{tab_id}"))
                    .aria_label(t("browser.pinned_tab.back_to_pinned_url"))
                    .absolute()
                    .left(indent)
                    .top(px(0.))
                    .w(theme::row_height())
                    .h(theme::row_height())
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.pinned_icon_hovered = Some(zone_tab.clone());
                        } else if this.pinned_icon_hovered.as_deref() == Some(zone_tab.as_str()) {
                            this.pinned_icon_hovered = None;
                        }
                        cx.notify();
                    }))
                    // The caption follows Command while the pointer is over the icon.
                    .on_modifiers_changed(cx.listener(|_, _: &gpui::ModifiersChangedEvent, _, cx| cx.notify()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        let modifiers = event.modifiers();
                        // Shift picks the row, as on its title; Command separates the page.
                        if modifiers.shift {
                            this.pick_on_click(&back_tab, &modifiers, cx);
                        } else if modifiers.secondary(cx) {
                            this.separate_from_pinned_tab(&back_tab, window, cx);
                        } else {
                            this.back_to_pinned_page(&back_tab, window, cx);
                        }
                    })),
            )
        })
        .children(speaker)
        .children(share)
        .children(close)
        .children(join.map(|url| {
            Self::calendar_join_button(tab_id, url, cx)
                .absolute()
                .left(join_x)
                .top((theme::row_height() - JOIN_HEIGHT) / 2.)
        }))
        .child(tooltip::anchor(&self.tooltips.anchors, hover_id.clone()))
        .on_hover(cx.listener({
            let tip = {
                let mut content = TooltipContent::new(title_for_tip.clone());
                // The tab shown renames on a click: its tooltip says how.
                if selected {
                    content.caption = Some(t("browser.tab.rename_tooltip_caption").into());
                }
                content
            };
            let preview_tab = tab_id.to_owned();
            move |this, hovered: &bool, window, cx| {
                this.set_hovered_row(&hover_id, *hovered, cx);
                tooltip::hover(this, hover_id.clone(), TooltipTarget::Row, tip.clone(), *hovered, window, cx);
                if this.has_recent_pages_preview(&preview_tab) {
                    this.link_preview_hover(
                        PreviewSource::RecentPages(preview_tab.clone()),
                        hover_id.clone(),
                        *hovered,
                        window,
                        cx,
                    );
                }
            }
        }))
        .on_mouse_down(MouseButton::Left, {
            let motion = motion.clone();
            let press_id = tab_id.to_owned();
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                // A double click renames the tab: the list's empty place under the row would open a new one.
                if event.click_count > 1 {
                    cx.stop_propagation();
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
        // A click on the tab shown renames it, as a double click does; on any other it shows that tab (at the
        // press, `select_on_press`). With Command or Shift held it picks the row instead.
        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
            if this.selected_on_press.take().as_deref() == Some(select_id.as_str()) {
                return;
            }
            if this
                .renaming
                .as_ref()
                .is_some_and(|renaming| renaming.kind == RenameKind::Tab && renaming.tab == select_id)
            {
                return;
            }
            if this.pick_on_click(&select_id, &event.modifiers(), cx) {
                return;
            }
            let shown = !this.opens_new_tab() && this.session.shown_tab().is_some_and(|shown| shown.id() == select_id);
            if shown {
                this.begin_rename(&select_id, window, cx);
            } else {
                this.finish_rename(true, window, cx);
                this.select_tab(&select_id, window, cx);
            }
        }))
        .on_mouse_down(MouseButton::Right, {
            let menu_tab = tab_id.to_owned();
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.show_tab_menu(&menu_tab, event.position, window, cx);
            })
        })
        // Starting to drag a tab shows it, as AppKit's drag does whatever keys are held (an Option drag that copies
        // the tab too); a cancelled drop leaves it shown.
        // Picked tabs travel together and leave the page shown; a tab outside the pick drops it.
        .on_drag(dragged, {
            let browser = cx.entity().downgrade();
            let keeps_pick = carried.keeps_pick;
            move |dragged, _, window, cx| {
                let tab = dragged.tab.clone();
                browser
                    .update(cx, |this, cx| {
                        if !keeps_pick {
                            this.clear_pick();
                        }
                        if !keeps_pick && this.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
                            // The page shown before comes back while the tab is held past the sidebar.
                            this.tab_before_drag = this.session.shown_tab().map(|shown| shown.id().to_owned());
                            this.select_tab(&tab, window, cx);
                        } else if !keeps_pick && this.selected_on_press.as_deref() == Some(tab.as_str()) {
                            // The press already showed the tab: the page before it is the one to come back, as
                            // AppKit's `activateSingleDraggedTab` keeps it.
                            this.tab_before_drag = this.shown_before_press.clone().filter(|previous| *previous != tab);
                        }
                    })
                    .ok();
                cx.new(|_| dragged.clone())
            }
        })
        .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_folder_row(
        &mut self,
        id: &str,
        title: &str,
        depth: usize,
        expanded: bool,
        shows_open_tabs: bool,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row_id: SharedString = format!("browser.sidebar.folder.{id}").into();
        let hovered = self.row_hovered(&row_id, window);
        let indent = theme::FOLDER_INDENT * depth as f32;
        let folder = id.to_owned();
        let hover_id = row_id.clone();
        // The icon opens with the folder over 0.25 s, and while a tab carried over the row would go in.
        let open_target = expanded || self.folder_drop_lit(id);
        let openness = self
            .folder_openness
            .entry(id.to_owned())
            .or_insert_with(|| Animated::new(if open_target { 1. } else { 0. }));
        openness.set(if open_target { 1. } else { 0. }, Curve::STANDARD);
        // Three dots on its front while it is closed with some of its tabs shown under it.
        let dots = shows_open_tabs && !expanded;
        let (open, opening) = (openness.value(), openness.is_running());
        if opening {
            window.request_animation_frame();
        }
        let folder_icon: gpui::ImageSource = match folder_icon::image(
            open,
            dots,
            theme.sidebar_folder_stroke,
            theme.sidebar_folder_back,
            theme.sidebar_folder_fill,
            cx,
        ) {
            Some(image) => image.into(),
            None => folder_icon::icon(
                open,
                dots,
                theme.sidebar_folder_stroke,
                theme.sidebar_folder_back,
                theme.sidebar_folder_fill,
            )
            .into(),
        };
        // A folder with an icon of its own shows it on the folder's front panel, which it swings open with, in the
        // folder's line color, and gives its place to the dots (`BrowserFolderIconView.setIcon`).
        let own_icon = self
            .session
            .folders
            .iter()
            .find(|record| record.id == id)
            .and_then(|record| record.system_image_name.clone());
        let folder_field =
            self.renaming.as_ref().filter(|renaming| renaming.kind == RenameKind::Folder && renaming.tab == id).map(
                |renaming| {
                    div()
                        .id(SharedString::from(format!("browser.sidebar.rename-folder.{id}")))
                        .accessibility_id(format!("browser.sidebar.rename-folder.{id}"))
                        .role(Role::TextInput)
                        .aria_label(renaming.initial.clone())
                        .aria_value(renaming.input.read(cx).text().to_owned())
                        .key_context(RENAME_CONTEXT)
                        .size_full()
                        .on_action(cx.listener(|this, _: &CancelRename, window, cx| {
                            this.finish_rename(false, window, cx);
                            this.focus_page(window, cx);
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(renaming.input.clone())
                        .into_any_element()
                },
            );
        row_frame(
            RowLook {
                id: row_id.clone(),
                title: title.to_owned().into(),
                title_size: theme::row_font_size(),
                semibold: true,
                title_color: theme.sidebar_row_text,
                title_x: indent + theme::row_title_x() + px(2.),
                icon: Some({
                    let square = (21. - folder_icon::SIDE) / 2.;
                    let front_icon = own_icon.as_deref().filter(|_| !dots).map(|name| {
                        let (x, y, box_width, box_height) = folder_icon::own_icon_box(open);
                        let placed = div()
                            .absolute()
                            .left(px(square + x))
                            .top(px(square + y))
                            .w(px(box_width))
                            .h(px(box_height))
                            .flex()
                            .items_center()
                            .justify_center();
                        if openarc_core::icon_catalog::emoji_of(name.to_owned()).is_some() {
                            placed.child(crate::ui::icon_picker::icon(
                                name,
                                box_height - 2.,
                                Weight::Bold,
                                theme.sidebar_folder_stroke,
                            ))
                        } else {
                            // Drawn large and scaled into the panel, as AppKit draws it at 24 points.
                            let drawn = symbol(&theme::themed_symbol(name), 24., Weight::Bold);
                            let scale = (box_width / f32::from(drawn.size.width))
                                .min(box_height / f32::from(drawn.size.height));
                            placed.child(
                                gpui::svg()
                                    .path(drawn.path)
                                    .w(drawn.size.width * scale)
                                    .h(drawn.size.height * scale)
                                    .text_color(theme.sidebar_folder_stroke),
                            )
                        }
                    });
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .relative()
                        // The open panels reach past the icon's square, as AppKit's layers do.
                        .child(
                            gpui::img(folder_icon)
                                .absolute()
                                .left(px(square - folder_icon::MARGIN))
                                .top(px(square - folder_icon::MARGIN))
                                .size(px(folder_icon::SIDE + 2. * folder_icon::MARGIN)),
                        )
                        .children(front_icon)
                        .into_any_element()
                }),
                icon_size: gpui::size(px(21.), px(21.)),
                // A tab dragged over it lights it as the row shown, as it would go in at its top.
                fill: if self.folder_drop_lit(id) {
                    Some(theme.row_selected)
                } else {
                    hovered.then_some(theme.row_hover)
                },
                indent,
                trailing: width - theme::ROW_TRAILING_PADDING,
                slash: None,
                title_field: folder_field,
                icon_fill: None,
                fill_left: None,
                caption: None,
                caption_color: theme.secondary_text,
            },
            1.,
            width,
            cx,
        )
        // A double click belongs to the folder. During a drag the list behind it must stay
        // hovered, since GPUI dispatches the drop to that list on mouse up.
        .when(!cx.has_active_drag(), |row| row.block_mouse_except_scroll())
        .role(Role::Button)
        .accessibility_id(row_id)
        .aria_label(title.to_owned())
        .aria_expanded(expanded)
        .child(tooltip::anchor(&self.tooltips.anchors, hover_id.clone()))
        .on_hover(cx.listener({
            let preview_folder = id.to_owned();
            move |this, hovered: &bool, window, cx| {
                this.set_hovered_row(&hover_id, *hovered, cx);
                // A collapsed folder lists its tabs; an open one shows them already.
                let collapsed =
                    this.session.folders.iter().any(|folder| folder.id == preview_folder && !folder.is_expanded);
                this.link_preview_hover(
                    PreviewSource::Folder(preview_folder.clone()),
                    hover_id.clone(),
                    *hovered && collapsed,
                    window,
                    cx,
                );
            }
        }))
        .on_mouse_down(MouseButton::Right, {
            let menu_folder = id.to_owned();
            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if menu_folder.starts_with(TODAY_FOLDER_PREFIX) {
                    this.show_today_folder_menu(&menu_folder, event.position, window, cx);
                } else {
                    this.show_folder_menu(&menu_folder, event.position, window, cx);
                }
            })
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            if this
                .renaming
                .as_ref()
                .is_some_and(|renaming| renaming.kind == RenameKind::Folder && renaming.tab == folder)
            {
                return;
            }
            this.toggle_folder(&folder, expanded, cx);
        }))
        // A pinned folder drags with everything in it, the page shown staying. Today's folders are Tidy Tabs' own.
        .when(!id.starts_with(TODAY_FOLDER_PREFIX), |row| {
            let dragged = DraggedFolder { folder: id.to_owned(), title: title.to_owned().into(), width };
            let browser = cx.entity().downgrade();
            row.on_drag(dragged, move |dragged, _, _, cx| {
                browser.update(cx, |this, cx| this.dismiss_link_preview(cx)).ok();
                cx.new(|_| dragged.clone())
            })
        })
        .into_any_element()
    }

    fn render_new_tab_row(
        &self,
        space_id: &str,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Each Space's page has its own New Tab row, under the same accessibility id.
        let id: SharedString = "browser.sidebar.new-tab".into();
        let key: SharedString = format!("{space_id}/new-tab").into();
        let hovered = self.row_hovered(&key, window);
        let glyph = symbol(&theme::themed_symbol("plus"), theme::NEW_TAB_SYMBOL_SIZE, Weight::Regular);
        let (motion, scale) = row_press(&key, window, cx);
        let hover_id = key.clone();
        let selected = self.opens_new_tab();
        // Where the row of the Space shown is, for the checks that press it with the pointer.
        let shown = space_id == self.session.selected_space().id;
        let place = shown.then(|| tooltip::anchor(&self.tooltips.anchors, id.clone()));
        row_frame(
            RowLook {
                id: key.clone(),
                title: crate::ui::settings::strings::t("browser.sidebar.new_tab").into(),
                title_size: theme::row_font_size(),
                semibold: false,
                title_color: theme.new_tab_text(selected),
                title_x: theme::row_title_x() + px(2.),
                icon: Some(svg().path(glyph.path).size_full().text_color(theme.sidebar_dim_text).into_any_element()),
                icon_size: glyph.size,
                fill: if selected { Some(theme.row_selected) } else { hovered.then_some(theme.row_hover) },
                indent: px(0.),
                trailing: width - theme::ROW_TRAILING_PADDING,
                slash: None,
                title_field: None,
                icon_fill: None,
                fill_left: None,
                caption: None,
                caption_color: theme.secondary_text,
            },
            scale,
            width,
            cx,
        )
        .children(place)
        .role(Role::Button)
        .when(selected, |row| row.aria_selected(true))
        .accessibility_id(id)
        .aria_label(crate::ui::settings::strings::t("browser.dock_menu.new_tab"))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
        .on_mouse_down(MouseButton::Left, {
            let motion = motion.clone();
            move |_, _, cx| set_press(&motion, true, cx)
        })
        .on_mouse_up(MouseButton::Left, {
            let motion = motion.clone();
            move |_, _, cx| set_press(&motion, false, cx)
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| set_press(&motion, false, cx))
        // Its menu, and a long press on it, list the recently closed tabs.
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.show_recently_closed_menu(event.position, window, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| this.hold_new_tab(event.position, window, cx)),
        )
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.release_new_tab()))
        // Only the shown Space's row: a release on it is outside the rows of the other Spaces' pages, and they hear of
        // it first.
        .when(shown, |row| {
            row.on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let pressed_here = this.new_tab_closes_bar();
                    this.release_new_tab();
                    if pressed_here {
                        this.dismiss_command_bar(window, cx);
                    }
                }),
            )
        })
        .on_click(cx.listener(|this, _, window, cx| {
            if !this.take_new_tab_long_press() {
                this.new_tab(&NewTab, window, cx);
            }
        }))
        .into_any_element()
    }

    /// The dock under the list: Library, the Spaces' icons, then New Space.
    fn render_footer(&mut self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let action = ButtonStyle::sidebar_dock_action(theme);
        // While a download runs, the button shows it with a dot and opens the downloads, as AppKit's does.
        let downloading = self.has_active_downloads();
        let library_tip = self.button_tooltip(
            "browser.sidebar.library",
            if downloading {
                TooltipContent::new(ts("browser.library.downloads")).keys(&["⇧", "⌘", "J"])
            } else {
                TooltipContent::new(ts("browser.menu.view_library")).keys(&["⇧", "⌘", "L"])
            }
            .placed(tooltip::Placement::TrailingCapsule),
            cx,
        );
        // The button keeps its fill and press; the Library's box is a picture of its own over it, whose star stands
        // up while the pointer is on the button. While a download runs the button shows its arrow instead.
        let browser = cx.entity().downgrade();
        let library_hovered = move |hovered: &bool, window: &mut Window, cx: &mut gpui::App| {
            library_tip(hovered, window, cx);
            browser
                .update(cx, |this, cx| {
                    this.library_glyph.set_hovered(*hovered);
                    this.library_button_hovered(*hovered, cx);
                    cx.notify();
                })
                .ok();
        };
        let library = chrome_button_hovered(
            "browser.sidebar.library",
            if downloading { "arrow.down.circle.fill" } else { "drawn.blank" },
            action,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            library_hovered,
        );
        let glyph = (!downloading)
            .then(|| {
                self.library_glyph.image(
                    theme.sidebar_chrome_foreground,
                    theme.sidebar_chrome_pressed_foreground,
                    window,
                )
            })
            .flatten();
        let side = crate::ui::library_glyph::SIDE;
        let library = library
            .children(glyph.map(|image| {
                gpui::img(image)
                    .absolute()
                    .left((theme::SIDEBAR_CHROME_BUTTON_SIZE - px(side)) / 2.)
                    .top((theme::SIDEBAR_CHROME_BUTTON_SIZE - px(side)) / 2.)
                    .size(px(side))
            }))
            .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.library".into()))
            .role(Role::Button)
            .accessibility_id("browser.sidebar.library")
            .aria_label(crate::ui::settings::strings::t("browser.menu.view_library"))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, window, cx| this.library_button(window, cx)))
            .when(downloading, |button| {
                button.child(
                    div()
                        .absolute()
                        .left(theme::SIDEBAR_CHROME_BUTTON_SIZE - px(11.))
                        .top(px(6.))
                        .size(px(5.))
                        .rounded_full()
                        .bg(theme.primary_text),
                )
            });
        let create_tip = self.button_tooltip(
            "browser.sidebar.create-space",
            TooltipContent::new(ts("browser.space.new_action")).placed(tooltip::Placement::AboveCapsule),
            cx,
        );
        // The plus turns into a cross while its menu shows.
        let create = chrome_button_hovered(
            "browser.sidebar.create-space",
            if self.create_menu.is_some() { "drawn.xmark" } else { "drawn.plus" },
            action,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            create_tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, "browser.sidebar.create-space".into()))
        .role(Role::Button)
        .accessibility_id("browser.sidebar.create-space")
        .aria_label(crate::ui::settings::strings::t("browser.dock_menu.new_space"))
        .on_click(cx.listener(|this, _, window, cx| this.toggle_create_menu(window, cx)));
        let selected = self.session.selected_space().id.clone();
        let default_icon = openarc_core::sync::model::default_space_icon();
        // A Space without its own icon shows as a dot.
        // An incognito window has no Spaces to pick.
        let spaces: Vec<(String, bool, String, String)> = self
            .session
            .spaces
            .iter()
            .filter(|_| !self.is_spaceless())
            .map(|space| {
                let icon = if space.system_image_name == default_icon {
                    "space.dot".to_owned()
                } else {
                    space.system_image_name.clone()
                };
                (space.id.clone(), space.id == selected, icon, space.title.clone())
            })
            .collect();
        let count = spaces.len();
        // A Space's icon held and moved sideways: the others make room at the slot it is over, and it follows the
        // pointer (`BrowserSpaceDockNSView`).
        let held = self.space_drag.as_ref().filter(|drag| drag.dragging).cloned();
        let held_target = held.as_ref().and_then(|drag| self.held_space_target(count, drag));
        let held_left = self.held_space_left(count);
        let order = super::mouse_buttons::display_order(
            count,
            held.as_ref().zip(held_target).map(|(drag, target)| (drag.index, target)),
        );
        let mut slots: Vec<Option<AnyElement>> = (0..count).map(|_| None).collect();
        let mut dragged_icon = None;
        let dock_hover = theme.row_hover;
        let space_keys = crate::ui::settings::shortcuts::space_shortcuts();
        for (index, (id, is_selected, icon, title)) in spaces.into_iter().enumerate() {
            let tip_id: SharedString = format!("browser.sidebar.select-space.{id}").into();
            // Each Space's Go to Space shortcut (⌃1 to ⌃4 for the first four by default), as the Mac app's dock.
            // The button's accessibility label is its Space's title, as the Mac app's.
            let label = SharedString::from(title.clone());
            let mut tip = TooltipContent::new(title).placed(tooltip::Placement::AboveCapsule);
            if let Some((_, shortcut)) =
                space_keys.iter().find(|(space, shortcut)| *space == id && !shortcut.key_equivalent.is_empty())
            {
                tip.keys = crate::ui::settings::shortcuts::key_caps(shortcut).into_iter().map(Into::into).collect();
            }
            let tip = self.button_tooltip(tip_id.clone(), tip, cx);
            let mut style = ButtonStyle::sidebar_dock_space(theme);
            if is_selected {
                style.foreground = theme.primary_text;
            }
            let select = id.clone();
            let press = id.clone();
            let is_held = held.as_ref().is_some_and(|drag| drag.index == index);
            let slot = div()
                .flex_none()
                .w(theme::SIDEBAR_DOCK_ITEM_WIDTH)
                .h_full()
                .flex()
                .justify_center()
                // The left button on an icon may start a drag that moves its Space.
                .capture_any_mouse_down(cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if event.button == MouseButton::Left {
                        this.space_drag_released = false;
                        this.press_space_icon(&press, index, event.position.x);
                        cx.notify();
                    } else if event.button == MouseButton::Right {
                        cx.stop_propagation();
                        this.show_space_menu_from(&press, SpaceMenuSource::Dock, event.position, window, cx);
                    }
                }))
                .child(
                    chrome_button_hovered(
                        tip_id.clone(),
                        &icon,
                        style,
                        PressEffect::Compress,
                        true,
                        theme,
                        window,
                        cx,
                        tip,
                    )
                    .child(tooltip::anchor(&self.tooltips.anchors, tip_id))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.sidebar.select-space.{id}"))
                    .aria_label(label)
                    .when(is_selected, |icon| icon.aria_selected(true))
                    // A scrolled-out icon's center can be over Library or New Space.
                    .on_a11y_action(gpui::accesskit::Action::Click, {
                        let entity = cx.entity().downgrade();
                        let target = id.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| this.select_space(&target, window, cx)).ok();
                        }
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if std::mem::take(&mut this.space_drag_released) {
                            return;
                        }
                        this.select_space(&select, window, cx);
                    }))
                    // A dragged tab: the icon under it shows its hover background, resting 0.1 s on another Space's
                    // switches to it, and letting go there moves the tab to the top of its section in that Space, as
                    // Move to does (`acceptSidebarDockDrop`).
                    .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(dock_hover))
                    .on_drag_move({
                        let over_space = id.clone();
                        cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedTab>, window, cx| {
                            let over = event.bounds.contains(&event.event.position)
                                && this.dock_scroll.bounds().contains(&event.event.position);
                            this.dock_drag_over(&over_space, over, window, cx);
                        })
                    })
                    .on_drop({
                        let target = id.clone();
                        cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                            this.dock_drop = None;
                            if this.session.move_tabs_to_space(&dragged.tabs, &target) {
                                this.show_current_tab(window, cx);
                                this.schedule_save(cx);
                            }
                            cx.notify();
                        })
                    })
                    // A folder moves there with everything in it.
                    .drag_over::<DraggedFolder>(move |style, _, _, _| style.bg(dock_hover))
                    .on_drag_move({
                        let over_space = id.clone();
                        cx.listener(move |this, event: &gpui::DragMoveEvent<DraggedFolder>, window, cx| {
                            let over = event.bounds.contains(&event.event.position)
                                && this.dock_scroll.bounds().contains(&event.event.position);
                            this.dock_drag_over(&over_space, over, window, cx);
                        })
                    })
                    .on_drop({
                        let target = id.clone();
                        cx.listener(move |this, dragged: &DraggedFolder, window, cx| {
                            this.dock_drop = None;
                            if this.session.move_folder_to_space(&dragged.folder, &target) {
                                this.show_current_tab(window, cx);
                                this.schedule_save(cx);
                            }
                            cx.notify();
                        })
                    }),
                );
            if is_held {
                dragged_icon = Some(slot.into_any_element());
            } else {
                slots[index] = Some(slot.into_any_element());
            }
        }
        // Only the Spaces scroll. Library and New Space keep their full hit areas on both sides of the window.
        let reserve =
            theme::SIDEBAR_OUTER_PADDING + theme::SIDEBAR_CHROME_BUTTON_SIZE + theme::SIDEBAR_CHROME_BUTTON_SPACING;
        let room = (self.sidebar_width - reserve * 2.).max(px(0.));
        let active = self.session.spaces.iter().position(|space| space.id == selected).unwrap_or(0);
        let layout = (active, count, room);
        if self.dock_layout != Some(layout) && held.is_none() {
            self.dock_layout = Some(layout);
            if active < count {
                self.dock_scroll.scroll_to_item(active);
            }
        }
        let mut dock = div()
            .id("browser.sidebar.space-dock")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .overflow_x_scroll()
            .track_scroll(&self.dock_scroll)
            // The scroll hitbox covers the sidebar's drag area. Keep the empty space
            // draggable behind the Space buttons, which take their own presses.
            .child(window_drag::area(BarPress::Drag))
            .when(theme::SIDEBAR_DOCK_ITEM_WIDTH * count as f32 <= room, |dock| dock.justify_center());
        for index in order {
            dock = match slots.get_mut(index).and_then(Option::take) {
                Some(slot) => dock.child(slot),
                // The held icon's slot stays empty while it follows the pointer.
                None => dock.child(div().flex_none().w(theme::SIDEBAR_DOCK_ITEM_WIDTH).h_full()),
            };
        }
        if let (Some(icon), Some(left)) = (dragged_icon, held_left) {
            dock = dock.child(div().absolute().top_0().h_full().left(left).child(icon));
        }
        // While an icon is held, the pointer's moves and the release reach the dock wherever they happen.
        if self.space_drag.is_some() {
            let browser = cx.entity().downgrade();
            dock = dock.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moved = browser.clone();
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                let held = event.pressed_button == Some(MouseButton::Left);
                                moved
                                    .update(cx, |this, cx| this.space_icon_moved(event.position.x, held, count, cx))
                                    .ok();
                            }
                        });
                        let released = browser.clone();
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture && event.button == MouseButton::Left {
                                released.update(cx, |this, cx| this.release_space_icon(count, cx)).ok();
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            );
        }
        let hides_library = theme::hides("library");
        // The update toast stands over the dock, the list making room for it.
        let list_width = self.sidebar_width - theme::SIDEBAR_OUTER_PADDING * 2.;
        let toast = self.render_update_toast(list_width, theme, window, cx);
        let over_toast = self.update_toast.takes_room();
        let whats_new = self.render_whats_new_card(list_width, over_toast, theme, window, cx);
        div()
            .flex_none()
            .children(whats_new)
            .children(toast)
            .child(
                div().pt(theme::SIDEBAR_DOCK_TOP_INSET).pb(theme::SIDEBAR_DOCK_BOTTOM_INSET).child(
                    div()
                        .h(theme::SIDEBAR_CHROME_BUTTON_SIZE)
                        .flex()
                        .gap(theme::SIDEBAR_CHROME_BUTTON_SPACING)
                        // An interface theme may hide the Library's buttons or the Spaces; their places stay.
                        .child(div().flex_none().when(hides_library, |slot| slot.invisible()).child(library))
                        .child(dock.when(theme::hides("spaces"), |dock| dock.invisible()))
                        .child(div().flex_none().when(hides_library, |slot| slot.invisible()).child(create)),
                ),
            )
            .into_any_element()
    }
}

/// What a tab's menu item does.
#[derive(Clone, Debug)]
enum TabMenuAction {
    CustomizePage,
    MoveToNewSpace,
    CopyLink,
    #[cfg(not(target_os = "macos"))]
    SwitchEngine(String, bool),
    /// Show Hover Preview for this pinned tab or Favorite.
    SetSidebarPreview(bool),
    CopyMarkdown,
    Share,
    NewFolder(Vec<String>),
    NewTodayFolder(Vec<String>),
    AddSplitView,
    OpenInSplitView(String),
    MoveToTodayFolder(String),
    RemoveFromTodayGroup,
    Rename,
    SetMuted(bool),
    ChangeIcon,
    SiteIcon,
    ReplacePinnedUrl,
    /// Edit Pinned URL…, which asks for the address in an alert, and the address it gave (`None` when cancelled).
    EditPinnedUrl,
    SetPinnedUrl(Option<String>),
    /// Rename… on a Favorite, whose tile has no field: the title the alert gave (`None` when cancelled).
    RenameFavorite(Option<String>),
    Pin,
    RemovePin,
    RemoveFavorite,
    Duplicate,
    MoveTo(String),
    Archive,
    ArchiveOthers,
    ArchiveBelow,
    ArchiveAbove,
    /// An Easel's row: the tab goes, the Easel stays in the Library.
    RemoveEasel,
    DeleteEasel(String),
    /// A plugin's command, which gets the tab: the plugin and the command.
    Plugin(String, String),
    /// A calendar tab's private address: asked for, or forgotten.
    SetCalendarFeed,
    RemoveCalendarFeed,
    /// A separator, a submenu, a sharing service the menu handles itself, or what AppKit shows that the shell does
    /// not do yet.
    None,
}

fn share_item(tab: &crate::session::Tab) -> openarc_native::MenuItem {
    let mut item =
        openarc_native::MenuItem::new(ts("browser.tab.share_action"), crate::platform::SHARES && !tab.url().is_empty());
    // macOS builds a submenu of services. Windows opens its picker when the item is chosen.
    if cfg!(target_os = "macos") {
        item.share = Some((tab.url().to_owned(), tab.display_title()));
    }
    item
}

impl BrowserWindow {
    fn archive_items(&self, tab_id: &str) -> [(openarc_native::MenuItem, TabMenuAction); 3] {
        use openarc_native::MenuItem;
        let (above, below) = self.session.temporary_neighbors(tab_id);
        [
            (
                MenuItem::new(ts("browser.tab.archive_other_tabs_action"), !above.is_empty() || !below.is_empty()),
                TabMenuAction::ArchiveOthers,
            ),
            (
                MenuItem::new(ts("browser.tab.archive_tabs_below_action"), !below.is_empty()),
                TabMenuAction::ArchiveBelow,
            ),
            (
                MenuItem::new(ts("browser.tab.archive_tabs_above_action"), !above.is_empty()),
                TabMenuAction::ArchiveAbove,
            ),
        ]
    }

    /// The tab's menu, as the AppKit interface's sidebar builds it (`tabMenu`), at the pointer.
    fn show_tab_menu(
        &mut self,
        tab_id: &str,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::{MenuItem, modifiers};
        let Some(tab) = self.session.tab(tab_id).cloned() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let shown = self.session.shown_tab().map(|shown| shown.id().to_owned());
        // The row of the tab the window shows offers its shortcuts, unless the command bar covers it.
        let selected = shown.as_deref() == Some(tab_id) && self.command_bar.is_none();
        let mut items: Vec<(MenuItem, TabMenuAction)> = Vec::new();
        if let Some(easel) = self.easel_of_tab(tab_id) {
            self.show_easel_tab_menu(tab_id, &easel, position, anchor, window, cx);
            return;
        }
        let mut copy = MenuItem::new(ts("browser.tab.copy_link_action"), true);
        if selected {
            copy = copy.shortcut("c", modifiers::COMMAND | modifiers::SHIFT);
        }
        items.push((copy, TabMenuAction::CopyLink));
        items.push((share_item(&tab), TabMenuAction::Share));
        // GPUI stores the app menu on Windows and Linux but does not display a menu bar there.
        #[cfg(not(target_os = "macos"))]
        if selected && let Some(on_webkit) = self.page_engine_switch() {
            let title = crate::ui::app_menu::page_engine_title(on_webkit);
            items.push((MenuItem::new(title, true), TabMenuAction::SwitchEngine(tab.url().to_owned(), on_webkit)));
        }
        // Commands the plugins that are on add to a tab's menu; each gets the tab.
        let plugin_commands = crate::plugins::tab_menu_commands(cx);
        if !plugin_commands.is_empty() {
            items.push((MenuItem::separator(), TabMenuAction::None));
            for command in plugin_commands {
                items.push((MenuItem::new(command.title, true), TabMenuAction::Plugin(command.plugin, command.name)));
            }
        }
        items.push((MenuItem::separator(), TabMenuAction::None));
        items.push((MenuItem::new(ts("browser.tab.change_icon_action"), true), TabMenuAction::ChangeIcon));
        if tab.record.system_image_name.is_some() {
            items.push((MenuItem::new(ts("browser.tab.site_icon_action"), true), TabMenuAction::SiteIcon));
        }
        let in_today = tab.record.placement == openarc_core::sync::model::CoreTabPlacement::Temporary;
        let folder_tabs = self.picked_folder_tabs(tab_id);
        if !folder_tabs.is_empty() && in_today {
            // Today tabs get a folder in Today, in the order they are listed.
            let ordered: Vec<String> =
                self.session.rows(tab.space_id()).temporary.into_iter().filter(|id| folder_tabs.contains(id)).collect();
            items.push((
                MenuItem::new(ts("browser.pinned_tab_folder.new_action"), true),
                TabMenuAction::NewTodayFolder(ordered),
            ));
        } else if !folder_tabs.is_empty() {
            items.push((
                MenuItem::new(ts("browser.pinned_tab_folder.new_action"), true),
                TabMenuAction::NewFolder(folder_tabs),
            ));
        }
        if in_today {
            let current = self.session.today_group_of(tab_id).cloned();
            let folders: Vec<_> = self
                .session
                .today_folders(tab.space_id())
                .into_iter()
                .filter(|(id, _)| current.as_ref().is_none_or(|current| current.id != *id))
                .collect();
            if !folders.is_empty() {
                items.push((MenuItem::new(ts("browser.today_folder.move_to"), true), TabMenuAction::None));
                for (id, title) in folders {
                    items.push((MenuItem::new(title, true).nested(1), TabMenuAction::MoveToTodayFolder(id)));
                }
            }
            if let Some(current) = current {
                let title = if current.is_folder == Some(true) {
                    ts("browser.today_folder.remove_tab")
                } else {
                    ts("browser.today_folder.remove_from_group")
                };
                items.push((MenuItem::new(title, true), TabMenuAction::RemoveFromTodayGroup));
            }
        }
        items.push((MenuItem::new(ts("browser.tab.rename_action"), true), TabMenuAction::Rename));
        if !self.is_incognito() {
            let enabled = self.boosts.borrow().editable_host(tab.url()).is_some();
            let title = crate::ui::settings::strings::t("browser.tab.customize_page_action");
            items.push((MenuItem::new(title, enabled), TabMenuAction::CustomizePage));
        }
        // Only a tab that plays sound, or one already silenced, has anything to mute.
        let muted = self.muted.contains(tab_id);
        items.push((
            MenuItem::new(
                if muted { ts("browser.tab.menu_unmute_action") } else { ts("browser.tab.menu_mute_action") },
                muted || self.audible.contains(tab_id),
            ),
            TabMenuAction::SetMuted(!muted),
        ));
        if tab.is_pinned() || tab.is_favorite() {
            items.push((MenuItem::new(ts("browser.pinned_tab.edit_page"), true), TabMenuAction::None));
            items.push((
                MenuItem::new(ts("browser.pinned_tab.replace_url_with_current_action"), true).nested(1),
                TabMenuAction::ReplacePinnedUrl,
            ));
            items.push((
                MenuItem::new(ts("browser.pinned_tab.edit_url_action"), true).nested(1),
                TabMenuAction::EditPinnedUrl,
            ));
        }
        // A tab can override the site default without changing another tab on the same site.
        let address = tab.record.pinned_url_string.as_deref().unwrap_or(tab.url());
        if (tab.is_pinned() || tab.is_favorite()) && openarc_core::sidebar_previews::kind(address.to_owned()).is_some()
        {
            let shows = crate::ui::settings::prefs::sidebar_preview_shows(address, Some(tab_id));
            items.push((
                MenuItem {
                    checked: shows,
                    ..MenuItem::new(crate::ui::settings::t("browser.tab.show_hover_preview"), true)
                },
                TabMenuAction::SetSidebarPreview(!shows),
            ));
        }
        // A pinned calendar shows its meetings from the private address pasted for it.
        if self.is_calendar_tab(tab_id) {
            items.push((MenuItem::new(t("browser.calendar.set_feed"), true), TabMenuAction::SetCalendarFeed));
            if self.calendar_feed(tab_id).is_some() {
                items.push((MenuItem::new(t("browser.calendar.remove_feed"), true), TabMenuAction::RemoveCalendarFeed));
            }
        }
        // Split View: the shown tab asks for a page beside it; another tab opens beside the shown one.
        let split_item = match shown.as_deref() {
            Some(shown) if shown == tab_id => {
                let room = self.session.split_panes(tab_id).len() < openarc_core::split_view::MAXIMUM_PANES;
                Some((MenuItem::new(ts("browser.menu.add_split_view"), room), TabMenuAction::AddSplitView))
            }
            Some(shown) => Some((
                MenuItem::new(ts("browser.split.open_in_split_view"), self.session.can_open_in_split(tab_id, shown)),
                TabMenuAction::OpenInSplitView(shown.to_owned()),
            )),
            None => None,
        };
        if let Some(item) = split_item.clone() {
            items.push((MenuItem::separator(), TabMenuAction::None));
            items.push(item);
        }
        self.add_arrange_items(tab_id, split_item.is_none(), &mut items);
        items.push((MenuItem::separator(), TabMenuAction::None));
        if tab.is_pinned() {
            items.push((MenuItem::new(ts("browser.tab.remove_pin"), true), TabMenuAction::RemovePin));
        } else if tab.is_favorite() {
            // A Favorite's page closes and its tile stays.
            let mut close = MenuItem::new(ts("browser.tab.close_action"), true);
            if selected {
                close = close.shortcut("w", modifiers::COMMAND);
            }
            items.push((close, TabMenuAction::Archive));
            items.push((
                MenuItem::new(ts("browser.app_tab.remove_favorite_action"), true),
                TabMenuAction::RemoveFavorite,
            ));
        } else {
            // An incognito or blank window's tabs go with it: there is nothing to pin them to.
            if !self.is_spaceless() {
                let mut pin = MenuItem::new(ts("browser.menu.pin_tab"), true);
                if selected {
                    pin.shortcut = crate::ui::settings::shortcuts::menu_shortcut("togglePinTab");
                    pin.own_shortcut = true;
                }
                items.push((pin, TabMenuAction::Pin));
            }
            let mut archive = MenuItem::new(ts("browser.tab.archive_action"), true);
            if selected {
                archive = archive.shortcut("w", modifiers::COMMAND);
            }
            items.push((archive, TabMenuAction::Archive));
            items.extend(self.archive_items(tab_id));
        }
        let tab_id = tab_id.to_owned();
        let pinned_url = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
        let favorite_title =
            tab.is_favorite().then(|| tab.record.user_title_override.clone().unwrap_or_else(|| tab.display_title()));
        // The menu runs its own event loop, so it shows outside this update, as the alerts its items ask in do.
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let action = match (items[chosen].1.clone(), favorite_title) {
                (TabMenuAction::EditPinnedUrl, _) => TabMenuAction::SetPinnedUrl(
                    crate::ui::dialogs::prompt(cx, ts("browser.pinned_tab.edit_url_prompt.title"), &pinned_url).await,
                ),
                (TabMenuAction::Rename, Some(title)) => TabMenuAction::RenameFavorite(
                    crate::ui::dialogs::prompt(cx, ts("browser.tab.rename_prompt.title"), &title).await,
                ),
                (action, _) => action,
            };
            this.update_in(cx, |this, window, cx| {
                if matches!(action, TabMenuAction::ChangeIcon) {
                    this.open_icon_picker(&tab_id, position, window, cx);
                } else {
                    this.apply_tab_menu(&tab_id, action, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// An Easel's row, as the AppKit sidebar's `easelMenu`: its icon, rename, split and move, then remove or delete.
    fn show_easel_tab_menu(
        &mut self,
        tab_id: &str,
        easel: &str,
        position: gpui::Point<Pixels>,
        anchor: crate::platform::MenuAnchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(tab) = self.session.tab(tab_id).cloned() else { return };
        let shown = self.session.shown_tab().map(|shown| shown.id().to_owned());
        let mut items: Vec<(MenuItem, TabMenuAction)> =
            vec![(MenuItem::new(ts("browser.tab.change_icon_action"), true), TabMenuAction::ChangeIcon)];
        if tab.record.system_image_name.is_some() {
            items.push((MenuItem::new(ts("browser.tab.site_icon_action"), true), TabMenuAction::SiteIcon));
        }
        items.push((MenuItem::new(ts("browser.tab.rename_action"), true), TabMenuAction::Rename));
        let split_item = match shown.as_deref() {
            Some(shown) if shown == tab_id => {
                let room = self.session.split_panes(tab_id).len() < openarc_core::split_view::MAXIMUM_PANES;
                Some((MenuItem::new(ts("browser.menu.add_split_view"), room), TabMenuAction::AddSplitView))
            }
            Some(shown) => Some((
                MenuItem::new(ts("browser.split.open_in_split_view"), self.session.can_open_in_split(tab_id, shown)),
                TabMenuAction::OpenInSplitView(shown.to_owned()),
            )),
            None => None,
        };
        if let Some(item) = split_item.clone() {
            items.push((MenuItem::separator(), TabMenuAction::None));
            items.push(item);
        }
        self.add_arrange_items(tab_id, split_item.is_none(), &mut items);
        items.push((MenuItem::separator(), TabMenuAction::None));
        items.push((MenuItem::new(ts("browser.easel.remove_from_sidebar"), true), TabMenuAction::RemoveEasel));
        items
            .push((MenuItem::new(ts("browser.easel.delete_menu"), true), TabMenuAction::DeleteEasel(easel.to_owned())));
        let tab_id = tab_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let action = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| {
                if matches!(action, TabMenuAction::ChangeIcon) {
                    this.open_icon_picker(&tab_id, position, window, cx);
                } else {
                    this.apply_tab_menu(&tab_id, action, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn add_arrange_items(
        &self,
        tab_id: &str,
        starts_group: bool,
        items: &mut Vec<(openarc_native::MenuItem, TabMenuAction)>,
    ) {
        use crate::ui::settings::strings::t;
        use openarc_native::MenuItem;
        let Some(tab) = self.session.tab(tab_id) else { return };
        let can_move = !tab.is_favorite() && !self.is_spaceless();
        let can_duplicate = self.session.can_duplicate(tab_id);
        if starts_group && (can_duplicate || can_move) {
            items.push((MenuItem::separator(), TabMenuAction::None));
        }
        if can_duplicate {
            items.push((MenuItem::new(t("browser.tab.duplicate_action"), true), TabMenuAction::Duplicate));
        }
        if !can_move {
            return;
        }
        items.push((MenuItem::new(t("browser.tab.move_to_space_action"), true), TabMenuAction::None));
        for space in &self.session.spaces {
            let title = if space.title.is_empty() { t("browser.share.kind.space") } else { space.title.clone() };
            let mut item = MenuItem::new(title, true).nested(1).symbol(&space.system_image_name);
            item.checked = space.id == tab.space_id();
            items.push((item, TabMenuAction::MoveTo(space.id.clone())));
        }
        items.push((MenuItem::separator().nested(1), TabMenuAction::None));
        let title = t("browser.menu.new_space_ellipsis");
        items.push((MenuItem::new(title, true).nested(1), TabMenuAction::MoveToNewSpace));
    }

    /// A page cannot change its data store in place. Ask before moving a row across profiles
    /// and discard the old pages before showing the destination.
    pub(super) fn request_row_move(&mut self, tab_id: &str, space: &str, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::settings::strings::{t, tf};
        let Some(tab) = self.session.tab(tab_id) else { return };
        let Some(destination) = self.session.spaces.iter().find(|s| s.id == space) else { return };
        if tab.is_favorite() || tab.space_id() == space {
            return;
        }
        let members = self.session.split_panes(tab_id);
        let source = tab.space_id().to_owned();
        let target = space.to_owned();
        let profile = self.session.space_profile(space);
        let source_profile = self.session.space_profile(&source);
        let reload = source_profile != profile;
        let split = members.len() > 1;
        let apply = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let first = &members[0];
            if this.session.tab(first).is_none_or(|tab| tab.space_id() != source)
                || this.session.split_panes(first) != members
                || this.session.space_profile(&source) != source_profile
                || this.session.space_profile(&target) != profile
            {
                return;
            }
            let before = reload.then(|| this.session.tab_profiles());
            let moved = if split {
                this.session.move_split_to_space(first, &target)
            } else {
                this.session.move_tab_to_space(first, &target)
            };
            if !moved {
                return;
            }
            if let Some(before) = before {
                this.unload_changed_profiles(&before);
            }
            this.show_current_tab(window, cx);
            this.schedule_save(cx);
            if this.session.selected_space().id != target {
                // Go to Space must not override the destination's selected pane with the first pane in the row.
                let shown = this.session.shown_tab_in(&target).map(|tab| tab.id()).unwrap_or(first).to_owned();
                this.note_moved_to_space(&shown, &target, cx);
            }
            cx.notify();
        };
        if !reload || !openarc_native::defaults_bool(super::CONFIRMS_PROFILE_MOVES, true) {
            apply(self, window, cx);
            return;
        }
        let name = if destination.title.is_empty() { ts("browser.share.kind.space") } else { &destination.title };
        let prefix = if split { "browser.profile_move.tabs" } else { "browser.profile_move.tab" };
        let title = tf(&format!("{prefix}_title"), &[name]);
        let message = tf(&format!("{prefix}_message"), &[name]);
        cx.spawn_in(window, async move |this, cx| {
            let question = openarc_native::Confirmation {
                title: &title,
                message: &message,
                confirm: &t("browser.profile_move.tabs_confirm"),
                cancel: &t("browser.profile_move.cancel"),
                suppression: Some(&t("browser.profile_move.dont_ask")),
            };
            let (confirmed, suppressed) = crate::ui::dialogs::confirm(cx, &question).await;
            if confirmed {
                if suppressed {
                    openarc_native::set_defaults_bool(super::CONFIRMS_PROFILE_MOVES, false);
                }
                this.update_in(cx, apply).ok();
            }
        })
        .detach();
    }

    fn apply_tab_menu(&mut self, tab_id: &str, action: TabMenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.tab(tab_id).cloned() else { return };
        let closing: Vec<String> = match action {
            TabMenuAction::SetCalendarFeed => {
                self.ask_for_calendar_feed(tab_id, window, cx);
                return;
            }
            TabMenuAction::RemoveCalendarFeed => {
                self.set_calendar_feed(tab_id, None, window, cx);
                return;
            }
            TabMenuAction::SetSidebarPreview(shows) => {
                let address = tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned());
                crate::ui::settings::prefs::set_sidebar_preview(&address, Some(tab_id), Some(shows));
                self.refresh_mail_previews(window, cx);
                cx.notify();
                return;
            }
            #[cfg(not(target_os = "macos"))]
            TabMenuAction::SwitchEngine(url, on_webkit) => {
                if self.session.shown_tab().is_some_and(|shown| shown.id() == tab_id && shown.url() == url)
                    && self.page_engine_switch() == Some(on_webkit)
                {
                    self.open_page_in_other_engine(&super::OpenPageInOtherEngine, window, cx);
                }
                return;
            }
            TabMenuAction::CopyLink | TabMenuAction::CopyMarkdown => {
                let title = matches!(action, TabMenuAction::CopyMarkdown).then(|| tab.display_title());
                self.copy_tab_link(tab.url(), title.as_deref(), cx);
                return;
            }
            TabMenuAction::Share => {
                if !tab.url().is_empty() {
                    crate::platform::share(window, gpui::Bounds::default(), tab.url());
                }
                return;
            }
            TabMenuAction::NewFolder(ids) => {
                self.clear_pick();
                let folder = self.session.create_folder(&ids);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
                // Its name turns into a field at once, as a folder's made any other way does.
                if let Some(folder) = folder {
                    self.begin_rename_folder(&folder, window, cx);
                }
                return;
            }
            TabMenuAction::AddSplitView => {
                self.pending_split_anchor = Some(tab_id.to_owned());
                window.dispatch_action(Box::new(super::NewTab), cx);
                return;
            }
            TabMenuAction::OpenInSplitView(anchor) => {
                if self.session.open_in_split(tab_id, &anchor).is_some() {
                    self.show_current_tab(window, cx);
                    self.schedule_save(cx);
                }
                return;
            }
            TabMenuAction::NewTodayFolder(ids) => {
                self.clear_pick();
                // The new folder's name turns into a field at once, as AppKit's does.
                if let Some(folder) = self.session.create_today_folder(&ids) {
                    self.schedule_save(cx);
                    self.begin_rename_folder(&folder, window, cx);
                }
                cx.notify();
                return;
            }
            TabMenuAction::MoveToTodayFolder(folder) => {
                if self.session.move_tab_to_today_folder(tab_id, &folder) {
                    self.schedule_save(cx);
                    cx.notify();
                }
                return;
            }
            TabMenuAction::RemoveFromTodayGroup => {
                if self.session.remove_tab_from_today_group(tab_id) {
                    self.schedule_save(cx);
                    cx.notify();
                }
                return;
            }
            TabMenuAction::ReplacePinnedUrl => {
                self.session.replace_pinned_url_with_current(tab_id);
                self.schedule_save(cx);
                return;
            }
            TabMenuAction::SetPinnedUrl(url) => {
                if self.session.set_pinned_url(tab_id, url.as_deref()) {
                    self.schedule_save(cx);
                    cx.notify();
                }
                return;
            }
            TabMenuAction::RenameFavorite(title) => {
                if let Some(title) = title
                    && self.session.set_user_title(tab_id, &title)
                {
                    self.schedule_save(cx);
                    cx.notify();
                }
                return;
            }
            TabMenuAction::EditPinnedUrl => return,
            TabMenuAction::SiteIcon => {
                if self.session.set_tab_icon(tab_id, None) {
                    self.schedule_save(cx);
                    cx.notify();
                }
                return;
            }
            TabMenuAction::ChangeIcon => return,
            TabMenuAction::SetMuted(muted) => {
                self.set_tab_muted(tab_id, muted, cx);
                return;
            }
            TabMenuAction::Rename => {
                self.begin_rename(tab_id, window, cx);
                return;
            }
            TabMenuAction::Pin => {
                if !tab.is_pinned() {
                    self.agent_toggle_pin(tab_id, window, cx);
                }
                return;
            }
            TabMenuAction::RemovePin => {
                let previous = self.pin_location(tab_id);
                if self.session.unpin(tab_id) {
                    self.note_pin_change(tab_id, previous, cx);
                    self.show_current_tab(window, cx);
                    self.schedule_save(cx);
                }
                return;
            }
            TabMenuAction::RemoveFavorite => {
                self.session.remove_favorite(tab_id);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
                return;
            }
            TabMenuAction::Duplicate => {
                self.session.duplicate_tab(tab_id);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
                return;
            }
            TabMenuAction::CustomizePage => {
                if self.is_incognito() || self.boosts.borrow().editable_host(tab.url()).is_none() {
                    return;
                }
                self.select_tab(tab_id, window, cx);
                self.edit_current_site_boost(&super::EditBoost, window, cx);
                return;
            }
            TabMenuAction::MoveToNewSpace => {
                self.begin_space_draft(Some(super::create::SpaceMove::Tab(tab_id.to_owned())), window, cx);
                return;
            }
            TabMenuAction::MoveTo(space) => {
                self.request_row_move(tab_id, &space, window, cx);
                return;
            }
            TabMenuAction::Archive => return self.close_tab_asking(tab_id, window, cx),
            TabMenuAction::ArchiveOthers => {
                let (mut above, below) = self.session.temporary_neighbors(tab_id);
                above.extend(below);
                above
            }
            TabMenuAction::ArchiveBelow => self.session.temporary_neighbors(tab_id).1,
            TabMenuAction::ArchiveAbove => self.session.temporary_neighbors(tab_id).0,
            TabMenuAction::RemoveEasel => {
                self.remove_easel_tab(tab_id, window, cx);
                return;
            }
            TabMenuAction::DeleteEasel(easel) => {
                self.confirm_delete_easel(&easel, window, cx);
                return;
            }
            TabMenuAction::Plugin(plugin, command) => {
                crate::plugins::run_from_window(&plugin, &command, Some(tab_id.to_owned()), cx);
                return;
            }
            TabMenuAction::None => return,
        };
        self.archive_batch(crate::session::ARCHIVE_TAB, closing, window, cx);
    }
}

impl BrowserWindow {
    /// Turns the tab row's title into a field holding the title, selected, as the AppKit row does: Return keeps a
    /// changed title, Escape keeps the old one, and leaving the field keeps a changed one.
    pub(super) fn begin_rename(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.tab(tab_id) else { return };
        let initial = tab.record.user_title_override.clone().unwrap_or_else(|| tab.display_title());
        self.begin_renaming(tab_id, RenameKind::Tab, initial, window, cx);
    }

    /// Rename Space: the Space's title row turns into a field, as a tab's does.
    pub(super) fn begin_rename_space(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.session.spaces.iter().find(|space| space.id == space_id) else { return };
        let initial = space.title.clone();
        self.begin_renaming(space_id, RenameKind::Space, initial, window, cx);
    }

    /// Rename a folder in its row.
    pub(super) fn begin_rename_folder(&mut self, folder_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let initial = if folder_id.starts_with(TODAY_FOLDER_PREFIX) {
            let Some(title) = self.session.today_group_title(folder_id) else { return };
            title
        } else {
            let Some(folder) = self.session.folders.iter().find(|folder| folder.id == folder_id) else { return };
            folder.title.clone()
        };
        self.begin_renaming(folder_id, RenameKind::Folder, initial, window, cx);
    }

    fn begin_renaming(
        &mut self,
        id: &str,
        kind: RenameKind,
        initial: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.renaming.as_ref().is_some_and(|renaming| renaming.tab == id && renaming.kind == kind) {
            return;
        }
        self.finish_rename(true, window, cx);
        let tab_id = id;
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text(initial.clone(), true, cx);
            input
        });
        let confirmed = cx.subscribe_in(&input, window, |this, _, event: &TextInputEvent, window, cx| {
            if *event == TextInputEvent::Confirmed {
                this.finish_rename(true, window, cx);
                this.focus_page(window, cx);
            }
        });
        let focus = input.focus_handle(cx);
        let left = cx.on_blur(&focus, window, |this, window, cx| this.finish_rename(true, window, cx));
        window.focus(&focus, cx);
        self.renaming =
            Some(Renaming { tab: tab_id.to_owned(), kind, input, initial, _subscriptions: [confirmed, left] });
        cx.notify();
    }

    /// The row whose title is a field, for the checks: a tab's by its title, a Space's or folder's by its id.
    pub(super) fn renaming_row(&self) -> Option<String> {
        let renaming = self.renaming.as_ref()?;
        Some(self.session.tab(&renaming.tab).map_or_else(|| renaming.tab.clone(), |tab| tab.display_title()))
    }

    /// Ends renaming, keeping a changed title when `keep` is set.
    pub(super) fn finish_rename(&mut self, keep: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else { return };
        let text = renaming.input.read(cx).text().to_owned();
        let changed = keep
            && text.trim() != renaming.initial.trim()
            && match renaming.kind {
                RenameKind::Space => self.session.set_space_title(&renaming.tab, &text),
                RenameKind::Folder if renaming.tab.starts_with(TODAY_FOLDER_PREFIX) => {
                    self.session.rename_today_group(&renaming.tab, &text)
                }
                RenameKind::Folder => self.session.set_folder_title(&renaming.tab, &text),
                RenameKind::Tab => self.session.set_user_title(&renaming.tab, &text),
            };
        if changed {
            self.schedule_save(cx);
        }
        cx.notify();
    }
}

impl BrowserWindow {
    /// Change Icon: the picker opens under the pointer, where the menu was, as the AppKit interface's popover does;
    /// an icon picked goes in place of the tab's site icon, and the picker closes.
    fn open_icon_picker(
        &mut self,
        tab_id: &str,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_icon_picker_for(IconTarget::Tab(tab_id.to_owned()), position, window, cx);
    }

    /// The icon of the Space being set up.
    pub(super) fn open_space_draft_icon_picker(
        &mut self,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_icon_picker_for(IconTarget::Draft, position, window, cx);
    }

    /// Change Icon or Change Space Icon: the picker under the pointer; the icon picked goes to the tab or Space.
    fn open_icon_picker_for(
        &mut self,
        target: IconTarget,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = match &target {
            IconTarget::Tab(id) | IconTarget::Space(id) | IconTarget::Folder(id) | IconTarget::Split(id) => id.clone(),
            IconTarget::Draft => super::create::DRAFT_SPACE.to_owned(),
        };
        use crate::ui::icon_picker::{ARROW, IconPicker, IconPickerEvent, SIZE, arrow};
        self.close_icon_picker(cx);
        self.window_handle = Some(window.window_handle());
        // The arrow's tip at the pointer, the picker centered under it (where the arrow would end, without one).
        let origin = window.bounds().origin + gpui::point(position.x - SIZE / 2., position.y + ARROW - arrow());
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                origin,
                gpui::size(SIZE, SIZE + arrow()),
            ))),
            titlebar: None,
            kind: crate::ui::popup_kind(window, position, origin - window.bounds().origin, None),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: crate::platform::popover_background(),
            ..gpui::WindowOptions::default()
        };
        let browser = cx.entity().downgrade();
        let tab = tab_id.to_owned();
        // Over its window, at its level: covered where the window is, as AppKit's are.
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        let opened = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::attach_child_window(parent, popup);
            // NSPopover's dark material behind the picker, in its outline with the arrow at the pointer.
            crate::platform::make_popover_window(popup);
            // Without the system's acrylic the window is clear around the card and its arrow.
            if !crate::platform::popover_acrylic() {
                crate::platform::clear_popup_frame(popup);
            }
            crate::platform::popover_material(popup, Some(f32::from(SIZE) / 2.), f32::from(arrow()), Some(true));
            let picker = cx.new(IconPicker::new);
            popup.focus(&picker.focus_handle(cx), cx);
            let picked_for = tab.clone();
            let target_for_events = target.clone();
            let browser_for_events = browser.clone();
            cx.subscribe(&picker, move |_, event: &IconPickerEvent, cx| {
                let event = event.clone();
                let tab = picked_for.clone();
                let target_for_events = target_for_events.clone();
                browser_for_events
                    .update(cx, |this, cx| {
                        if let IconPickerEvent::Picked(name) = event {
                            let changed = match &target_for_events {
                                IconTarget::Tab(_) => this.session.set_tab_icon(&tab, Some(name)),
                                IconTarget::Space(space) => this.session.set_space_icon(space, &name),
                                IconTarget::Folder(folder) => this.session.set_folder_icon(folder, Some(name)),
                                IconTarget::Split(group) => this.session.set_split_icon(group, Some(name)),
                                IconTarget::Draft => {
                                    if let Some(draft) = &mut this.space_draft {
                                        draft.icon = Some(name);
                                    }
                                    false
                                }
                            };
                            if changed {
                                this.schedule_save(cx);
                            }
                        }
                        this.close_icon_picker(cx);
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
            // A click elsewhere dismisses it, as a transient popover goes.
            let browser_for_focus = browser.clone();
            picker.update(cx, |_, cx| {
                let was_active = std::cell::Cell::new(false);
                cx.observe_window_activation(popup, move |_, popup, cx| {
                    if popup.is_window_active() {
                        was_active.set(true);
                    } else if was_active.get() {
                        browser_for_focus.update(cx, |this, cx| this.close_icon_picker(cx)).ok();
                    }
                })
                .detach();
            });
            picker
        });
        match opened {
            Ok(handle) => {
                crate::ui::transient::opened(window, handle, cx, move |this, _, cx| {
                    if this.icon_picker.as_ref().is_some_and(|(current, _)| *current == handle) {
                        this.close_icon_picker(cx);
                    }
                });
                self.icon_picker = Some((handle, tab_id.to_owned()));
            }
            Err(error) => log::error!("cannot open the icon picker: {error:#}"),
        }
    }

    /// Edit Theme Color: the editor beside the sidebar, its card 14 pt past the sidebar's edge and centered on the
    /// Space's title as the AppKit interface's popover is, kept on screen with room for its shadow. The Space is
    /// selected first, so edits show on the window at once; each change applies, and the end of a gesture saves.
    pub(super) fn open_theme_editor(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::theme_editor::{ANCHOR_Y, GAP, HEIGHT, MARGIN, ThemeEditor, ThemeEditorEvent, WIDTH};
        self.close_theme_editor(cx);
        self.close_icon_picker(cx);
        let theme = if super::create::is_draft(space_id) {
            self.space_draft.as_ref().and_then(|draft| draft.theme.clone())
        } else {
            if self.session.selected_space().id != space_id {
                self.select_space(space_id, window, cx);
            }
            let Some(space) = self.session.spaces.iter().find(|space| space.id == space_id) else { return };
            crate::ui::space_theme::theme(space)
        };
        self.window_handle = Some(window.window_handle());
        let bounds = window.bounds();
        let sidebar = if self.sidebar_visible { self.effective_sidebar_width() } else { px(0.) };
        let x = self.from_sidebar_edge(sidebar + px(GAP), WIDTH, bounds.size.width);
        let mut origin = bounds.origin + gpui::point(x, px(ANCHOR_Y) - HEIGHT / 2.);
        if let Some(display) = window.display(cx) {
            let visible = display.visible_bounds();
            let margin = px(MARGIN);
            origin.y = origin.y.min(visible.bottom() - margin - HEIGHT).max(visible.top() + margin);
            origin.x = origin.x.min(visible.right() - margin - WIDTH).max(visible.left() + margin);
        }
        let options = gpui::WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(origin, gpui::size(WIDTH, HEIGHT)))),
            titlebar: None,
            kind: crate::ui::panel_kind(window, origin - bounds.origin),
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let browser = cx.entity().downgrade();
        let space = space_id.to_owned();
        // Over its window, at its level: covered where the window is, as AppKit's are.
        let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
        let opened = cx.open_window_sync(options, move |popup, cx| {
            crate::platform::attach_child_window(parent, popup);
            crate::platform::make_popover_window(popup);
            // NSPopover's dark material behind the editor's card, its anchor hidden as AppKit's popover hides it.
            crate::platform::popover_material(popup, None, 0., Some(true));
            let editor = cx.new(|cx| ThemeEditor::new(theme, cx));
            popup.focus(&editor.focus_handle(cx), cx);
            let for_events = browser.clone();
            let edited = space.clone();
            cx.subscribe(&editor, move |_, event: &ThemeEditorEvent, cx| {
                let event = event.clone();
                let edited = edited.clone();
                for_events
                    .update(cx, |this, cx| match event {
                        ThemeEditorEvent::Changed { theme, .. } if super::create::is_draft(&edited) => {
                            if let Some(draft) = &mut this.space_draft {
                                draft.theme = (!theme.colors.is_empty()).then_some(theme);
                            }
                            cx.notify();
                        }
                        ThemeEditorEvent::Changed { theme, commit } => {
                            if this.session.set_space_theme(&edited, &theme) || commit {
                                if commit {
                                    this.schedule_save(cx);
                                }
                                cx.notify();
                            }
                        }
                        ThemeEditorEvent::Dismissed => this.close_theme_editor(cx),
                    })
                    .ok();
            })
            .detach();
            // A click elsewhere dismisses it, as a transient popover goes.
            let for_focus = browser.clone();
            editor.update(cx, |_, cx| {
                let was_active = std::cell::Cell::new(false);
                cx.observe_window_activation(popup, move |_, popup, cx| {
                    if popup.is_window_active() {
                        was_active.set(true);
                    } else if was_active.get() {
                        for_focus.update(cx, |this, cx| this.close_theme_editor(cx)).ok();
                    }
                })
                .detach();
            });
            editor
        });
        match opened {
            Ok(handle) => {
                crate::ui::transient::opened(window, handle, cx, move |this, _, cx| {
                    if this.theme_editor.as_ref().is_some_and(|(current, _)| *current == handle) {
                        this.close_theme_editor(cx);
                    }
                });
                self.theme_editor = Some((handle, space_id.to_owned()));
            }
            Err(error) => log::error!("cannot open the theme editor: {error:#}"),
        }
    }

    /// The editor goes, and the theme it leaves is saved, as the AppKit editor commits when it disappears.
    pub(super) fn close_theme_editor(&mut self, cx: &mut Context<Self>) {
        let Some((handle, _)) = self.theme_editor.take() else { return };
        self.schedule_save(cx);
        if let Some(browser) = self.window_handle {
            super::activate_after_update(browser, cx);
        }
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            handle.update(cx, |_, popup, _| popup.remove_window()).ok();
        })
        .detach();
    }

    fn close_icon_picker(&mut self, cx: &mut Context<Self>) {
        if let Some((handle, _)) = self.icon_picker.take() {
            // The browser window takes the keys back first, and the picker goes a moment later: AppKit keeps
            // walking the key window's responders for the Touch Bar until its display cycle ends, and a key window
            // closed under it throws.
            if let Some(browser) = self.window_handle {
                super::activate_after_update(browser, cx);
            }
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            })
            .detach();
        }
    }
}

/// A second Clear may take the shown tab only while no other row has appeared. An Undo,
/// a newly opened background tab or a failed close makes the next Clear keep it again.
pub(super) struct KeptAfterClear {
    shown: String,
    agents: std::collections::HashSet<String>,
}

fn clear_includes_shown(kept: Option<&KeptAfterClear>, temporary: &[String], shown: Option<&String>) -> bool {
    temporary.len() == 1
        || kept.is_some_and(|kept| {
            shown == Some(&kept.shown) && temporary.iter().all(|id| id == &kept.shown || kept.agents.contains(id))
        })
}

#[cfg(test)]
mod clear_tests {
    use super::{KeptAfterClear, clear_includes_shown};

    #[test]
    fn undo_or_a_new_row_cancels_the_second_clear() {
        let kept = KeptAfterClear { shown: "shown".into(), agents: ["agent".to_owned()].into() };
        let rows = ["shown".to_owned(), "agent".to_owned(), "restored".to_owned()];
        assert!(clear_includes_shown(None, &rows[..1], Some(&rows[0])));
        assert!(!clear_includes_shown(None, &rows[..2], Some(&rows[0])));
        assert!(clear_includes_shown(Some(&kept), &rows[..2], Some(&rows[0])));
        assert!(!clear_includes_shown(Some(&kept), &rows[..2], Some(&rows[1])));
        assert!(!clear_includes_shown(Some(&kept), &rows, Some(&rows[0])));
    }
}

impl BrowserWindow {
    /// The divider, and Clear at its end as AppKit's `BrowserNativeSidebarClearDivider` shows it: the line stops short
    /// of it as it fades in; the first Clear archives the other tabs and keeps the one shown, and an arrow then drops
    /// in before the word for the second, which archives that one too.
    fn render_divider(
        &mut self,
        space_id: &str,
        temporary: &[String],
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shows = self.sidebar_hovered
            && crate::agent::shows_hover(window)
            && !temporary.is_empty()
            && self.session.selected_space().id == space_id;
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned()).filter(|id| temporary.contains(id));
        let includes_active = clear_includes_shown(self.clear_kept.as_ref(), temporary, shown.as_ref());
        let is_selected_space = self.session.selected_space().id == space_id;
        if is_selected_space {
            self.clear_shown.set(if shows { 1. } else { 0. }, Curve::HOVER);
            self.clear_arrow.set(
                if includes_active { 1. } else { 0. },
                if includes_active { Curve::CLEAR_ARROW_DROP } else { Curve::SIDEBAR },
            );
        }
        let progress = if is_selected_space { self.clear_shown.value() } else { 0. };
        let arrow = if is_selected_space { self.clear_arrow.value() } else { 0. };
        let hover = self.clear_hover.value();
        if self.clear_shown.is_running() || self.clear_arrow.is_running() || self.clear_hover.is_running() {
            window.request_animation_frame();
        }
        // The button is as wide as its word in the app's language, as AppKit measures its label.
        let clear_title = crate::ui::settings::strings::t("browser.sidebar.clear_temporary_tabs");
        let font = gpui::Font { weight: gpui::FontWeight::BOLD, ..gpui::font(theme::ui_font_family()) };
        let run = gpui::TextRun {
            len: clear_title.len(),
            font,
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text_width =
            f32::from(window.text_system().shape_line(clear_title.clone().into(), px(10.), &[run], None).width).ceil()
                + 4.;
        let arrow_width = 10. * arrow;
        let padding = 8.;
        let button_width = text_width + arrow_width + padding * 2.;
        let button_x = f32::from(width) - button_width;
        // The line stops 10 pt short of the word (or its arrow), not of the button's padding.
        let full_end = f32::from(width - theme::DIVIDER_INSET);
        let clear_end = button_x + padding - 10.;
        let mut line_end = full_end - (full_end - clear_end) * progress;
        // Tidy Tabs: the brush and "Tidy" before Clear, a bar between them, while the pointer is over the sidebar
        // and the Space has enough Today tabs, and while its tabs are sorted (`updateTidy`).
        let tidying = self.tidying_since(space_id);
        let tidy_target = tidying.is_some()
            || (self.sidebar_hovered
                && crate::agent::shows_hover(window)
                && is_selected_space
                && self.can_tidy_tabs(space_id));
        let tidy_progress = if is_selected_space || tidying.is_some() {
            let visible = &mut self.max.tidy_visible;
            visible.set(if tidy_target { 1. } else { 0. }, Curve::HOVER);
            if visible.is_running() {
                window.request_animation_frame();
            }
            visible.value()
        } else {
            0.
        };
        let tidy_title = crate::ui::settings::strings::t("browser.max.sidebar.tidy");
        let tidy_run = gpui::TextRun {
            len: tidy_title.len(),
            font: gpui::Font { weight: gpui::FontWeight::BOLD, ..gpui::font(theme::ui_font_family()) },
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let tidy_text_width =
            f32::from(window.text_system().shape_line(tidy_title.clone().into(), px(10.), &[tidy_run], None).width)
                .ceil()
                + 4.;
        let tidy_width = 12. + 3. + tidy_text_width + padding * 2.;
        if is_selected_space || tidying.is_some() {
            self.max.tidy_place = tidy_place(self.max.tidy_place, tidy_target, tidy_progress, shows, progress);
        }
        let tidy_end = button_x + padding * (1. - self.max.tidy_place);
        let tidy_x = tidy_end - 1. - tidy_width;
        if tidy_target || tidy_progress > 0. {
            line_end = line_end.min(tidy_x + padding - 10.);
        }
        let mix = |from: gpui::Rgba, to: gpui::Rgba, t: f32| gpui::Rgba {
            r: from.r + (to.r - from.r) * t,
            g: from.g + (to.g - from.g) * t,
            b: from.b + (to.b - from.b) * t,
            a: from.a + (to.a - from.a) * t,
        };
        let color = mix(theme.sidebar_clear_button_foreground, theme.secondary_text, hover);
        // GPUI rounds both edges separately. A half-point line can vanish at 1x.
        let thickness = theme::DIVIDER_THICKNESS.max(px(1. / window.scale_factor()));
        let line = div()
            .absolute()
            .left(theme::DIVIDER_INSET)
            .top((theme::DIVIDER_HEIGHT - thickness) / 2.)
            .w(px((line_end - f32::from(theme::DIVIDER_INSET)).max(0.)))
            .h(thickness)
            .bg(theme.sidebar_divider);
        let mut divider = div().relative().size_full();
        divider = match tidying {
            Some(since) => divider.child(self.render_tidy_wave(
                since,
                theme::DIVIDER_INSET,
                px((line_end - f32::from(theme::DIVIDER_INSET)).max(0.)),
                theme,
                window,
            )),
            None => divider.child(line),
        };
        if tidy_progress > 0. {
            let space = space_id.to_owned();
            let hovered = self.max.tidy_hovered && tidying.is_none();
            let tidy_color = if hovered { theme.secondary_text } else { theme.sidebar_clear_button_foreground };
            let brush = symbol("paintbrush.pointed.fill", 9., Weight::Bold);
            if progress > 0. {
                divider = divider.child(
                    div()
                        .absolute()
                        .left(px(tidy_end - 1.))
                        .top((theme::DIVIDER_HEIGHT - px(10.)) / 2.)
                        .w(px(1.))
                        .h(px(10.))
                        .opacity(tidy_progress)
                        .bg(theme.sidebar_divider),
                );
            }
            divider = divider.child(
                div()
                    .id("browser.sidebar.tidy-tabs")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.tidy-tabs")
                    .aria_label(crate::ui::settings::strings::t("browser.max.sidebar.tidy.help"))
                    .absolute()
                    .left(px(tidy_x))
                    .top(px(0.))
                    .w(px(tidy_width))
                    .h(theme::DIVIDER_HEIGHT)
                    .opacity(tidy_progress)
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.max.tidy_hovered = *hovered;
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| this.tidy_tabs(&space, cx)))
                    .child(
                        svg()
                            .path(brush.path.clone())
                            .absolute()
                            .left(px(padding) + (px(12.) - brush.size.width) / 2.)
                            .top((theme::DIVIDER_HEIGHT - brush.size.height) / 2. - px(0.5))
                            .w(brush.size.width)
                            .h(brush.size.height)
                            .text_color(tidy_color),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(padding + 12. + 3. + 2.))
                            .top((theme::DIVIDER_HEIGHT - px(16.)) / 2.)
                            .h(px(16.))
                            .whitespace_nowrap()
                            .text_size(px(10.))
                            .line_height(px(16.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(tidy_color)
                            .child(tidy_title),
                    ),
            );
        }
        if progress > 0. {
            let space = space_id.to_owned();
            let drop = 8. * (1. - arrow);
            let arrow_symbol = symbol("arrow.down", 10., Weight::Heavy);
            divider = divider.child(
                div()
                    .id("browser.sidebar.clear-temporary")
                    .role(Role::Button)
                    .accessibility_id("browser.sidebar.clear-temporary")
                    .aria_label(clear_title.clone())
                    .absolute()
                    .left(px(button_x))
                    .top(px(0.))
                    .w(px(button_width))
                    .h(theme::DIVIDER_HEIGHT)
                    .opacity(progress)
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.clear_hover.set(if *hovered { 1. } else { 0. }, Curve::CLEAR_HOVER);
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.clear_temporary_tabs(&space, window, cx)))
                    .when(arrow > 0., |button| {
                        button.child(
                            svg()
                                .path(arrow_symbol.path.clone())
                                .absolute()
                                .left(px(padding - 0.5 - 10. * (1. - arrow)))
                                .top((theme::DIVIDER_HEIGHT - arrow_symbol.size.height) / 2. - px(2.) - px(drop))
                                .w(arrow_symbol.size.width)
                                .h(arrow_symbol.size.height)
                                .opacity(arrow)
                                .text_color(color),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(padding + arrow_width + 2.))
                            .top((theme::DIVIDER_HEIGHT - px(16.)) / 2.)
                            .h(px(16.))
                            .whitespace_nowrap()
                            .text_size(px(10.))
                            .line_height(px(16.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(color)
                            .child(clear_title),
                    ),
            );
        }
        divider.into_any_element()
    }

    /// Clear: archives the Space's other tabs, keeping the one shown until a second Clear, as AppKit's does.
    pub(super) fn clear_temporary_tabs(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let temporary = self.session.rows(space_id).temporary;
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned()).filter(|id| temporary.contains(id));
        let includes_active = clear_includes_shown(self.clear_kept.as_ref(), &temporary, shown.as_ref());
        // One Undo brings them all back.
        let agents = crate::agent::owned_tabs(cx);
        let closing: Vec<_> = temporary
            .into_iter()
            .filter(|id| !agents.contains(id) && (includes_active || Some(id) != shown.as_ref()))
            .collect();
        // Other windows own their part of the snapshot. A selected tab or split pane also needs
        // the ordinary close path to choose and display its successor.
        if closing.len() > 1
            && !includes_active
            && !self.is_spaceless()
            && !self.windows.additional
            && super::windows::peers(cx.entity_id(), cx).is_empty()
            && let Some(store) = self.storage.as_ref().and_then(|storage| storage.core_store())
            && self.session.shown_tab_in(space_id).is_none_or(|tab| !closing.iter().any(|id| id == tab.id()))
            && closing.iter().all(|id| {
                !crate::ui::settings::accounts::is_sign_in_tab(id, cx)
                    && !self.is_empty_note_tab(id)
                    && self.session.split_group_of(id).is_none()
            })
        {
            let token = self.session.archive_undo_token();
            if (self.save_task.is_some() || self.save_watch.failed()) && !self.save_for_closure(cx) {
                return;
            }
            if !self.session.archive_background_tabs(&store, space_id, &closing) {
                self.show_page_tool_note(t("browser.archive.action_failed"), cx);
                return;
            }
            for tab in &closing {
                self.note_event(super::issue::Event::TabClosed, None);
                self.remove_peek(tab, cx);
                self.unload_page(tab);
                self.muted.remove(tab);
            }
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
            super::windows::archive_edited(cx);
            self.note_archive_edit(token, "browser.toast.cleared_tabs", cx);
        } else {
            self.archive_batch(crate::session::CLEAR, &closing, window, cx);
        }
        self.clear_kept = shown.filter(|_| !includes_active).map(|shown| KeptAfterClear { shown, agents });
        cx.notify();
    }
}

impl BrowserWindow {
    /// Back to Pinned URL: the pinned tab shows and goes back to its pinned page.
    /// Reset all tabs in this Space: every pinned tab back to its pinned page. The shown one loads it there; the
    /// others unload, so they open there next time, as the Mac app's `resetSpaceTabs`.
    pub(super) fn reset_space_tabs(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        for tab_id in self.session.resettable_tabs(space_id) {
            if shown.as_deref() == Some(tab_id.as_str()) {
                self.back_to_pinned_page(&tab_id, window, cx);
                continue;
            }
            let Some(pinned) = self.session.tab(&tab_id).and_then(|tab| tab.record.pinned_url_string.clone()) else {
                continue;
            };
            self.unload_page(&tab_id);
            self.session.set_url(&tab_id, &pinned);
        }
        self.schedule_save(cx);
        cx.notify();
    }

    pub(super) fn back_to_pinned_page(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pinned) = self.session.tab(tab_id).and_then(|tab| tab.record.pinned_url_string.clone()) else {
            return;
        };
        self.select_tab(tab_id, window, cx);
        if let Some(live) = self.pages.get(tab_id) {
            self.engine.load(live.page, &pinned);
        }
        self.session.set_url(tab_id, &pinned);
        self.schedule_save(cx);
        cx.notify();
    }

    /// A press on a folder's row closes or opens it; for 0.3 s after, the rows move on the folder's own curve (0.2 s
    /// closing, 0.25 s opening), as AppKit's `animateRows(with:)` sets it.
    pub(super) fn toggle_folder(&mut self, folder: &str, expanded: bool, cx: &mut Context<Self>) {
        self.dismiss_link_preview(cx);
        if folder.starts_with(TODAY_FOLDER_PREFIX) {
            self.session.toggle_today_folder(folder);
        } else {
            self.session.toggle_folder(folder);
        }
        let curve = if expanded { Curve::FOLDER_COLLAPSE } else { Curve::STANDARD };
        self.row_curve = Some((curve, crate::clock::Instant::now()));
        self.schedule_save(cx);
        cx.notify();
    }

    /// The selected Space's rows a drag can find, from where the list laid them (`measured`: each row's key, top and
    /// height): tabs and Split Views by their first pane, and the pinned folders, each in its container and indented
    /// by its nesting. The divider, New Tab and Today's headings and folders take no drop.
    fn drop_rows_of(&self, space: &str, measured: &[(String, f32, f32)]) -> Vec<DropRow> {
        let folder_depth = |mut folder: Option<String>| {
            let mut depth = 0.;
            while let Some(id) = folder {
                depth += 1.;
                folder = self
                    .session
                    .folders
                    .iter()
                    .find(|candidate| candidate.id == id)
                    .and_then(|f| f.parent_folder_id.clone());
            }
            depth
        };
        let pinned = |folder: Option<String>| CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.to_owned()),
            folder_id: folder,
        };
        measured
            .iter()
            .filter_map(|(key, top, height)| {
                let (item, container, indent) = if let Some(id) =
                    key.strip_prefix("tab:").or_else(|| key.strip_prefix("split:"))
                {
                    let tab = self.session.tab(id)?;
                    let item = CoreSidebarItem::Tab { id: id.to_owned() };
                    if tab.is_pinned() {
                        let folder = tab.record.pinned_folder_id.clone();
                        (item, pinned(folder.clone()), folder_depth(folder))
                    } else if tab.is_favorite() {
                        return None;
                    } else {
                        let today = CoreSidebarContainer {
                            section: CoreSidebarSection::Temporary,
                            space_id: Some(space.to_owned()),
                            folder_id: None,
                        };
                        (item, today, 0.)
                    }
                } else {
                    let id = key.strip_prefix("folder:").filter(|id| !id.starts_with(TODAY_FOLDER_PREFIX))?;
                    let parent = self.session.folders.iter().find(|folder| folder.id == id)?.parent_folder_id.clone();
                    (CoreSidebarItem::Folder { id: id.to_owned() }, pinned(parent.clone()), folder_depth(parent))
                };
                Some(DropRow {
                    item,
                    container,
                    top: *top,
                    height: *height,
                    indent: f32::from(theme::FOLDER_INDENT) * indent,
                })
            })
            .collect()
    }

    /// Where a tab dragged `y` down the selected Space's list, with the picked `tabs` it carries, would land, when
    /// the core plans a change there.
    fn drop_proposal(&self, tab: &str, tabs: &[String], y: f32) -> Option<DropProposal> {
        let proposal = self.list_drop_proposal(y)?;
        self.session
            .can_drop_tabs_into(tab, tabs, proposal.container.clone(), proposal.before.clone())
            .then_some(proposal)
    }

    /// Where a folder dragged `y` down the selected Space's list would land, when the core plans a change there.
    fn folder_drop_proposal(&self, folder: &str, y: f32) -> Option<DropProposal> {
        let proposal = self.list_drop_proposal(y)?;
        self.session
            .can_drop_folder_into(folder, proposal.container.clone(), proposal.before.clone())
            .then_some(proposal)
    }

    /// A folder let go goes into `container` before `before` or last, with everything in it.
    fn drop_folder(
        &mut self,
        dragged: &DraggedFolder,
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rows_follow_drop();
        if self.session.drop_folder_into(&dragged.folder, container, before) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// The marks of where a drag would land: a folder's band behind the rows, and the insertion line over them with
    /// its hollow ring in the row's margin, as AppKit's `BrowserSidebarInsertionIndicator` draws it (2 pt, the ring
    /// three times as wide), from the row's indent to 6 pt short of its end.
    fn render_drop_marks(
        &self,
        measured: &[(String, f32, f32)],
        width: Pixels,
        theme: &Theme,
    ) -> (Option<AnyElement>, Option<AnyElement>) {
        let Some(proposal) = &self.sidebar_drop else { return (None, None) };
        let color = theme.sidebar_drop_indicator;
        match &proposal.feedback {
            DropFeedback::Folder(id) => {
                let key = format!("folder:{id}");
                let band = measured.iter().find(|(row, ..)| *row == key).map(|(_, top, height)| {
                    div()
                        .absolute()
                        .left(-theme::SIDEBAR_OUTER_PADDING)
                        .w(width + theme::SIDEBAR_OUTER_PADDING * 2.)
                        .top(px(*top))
                        .h(px(*height))
                        .bg(theme.sidebar_drop_target_band)
                        .into_any_element()
                });
                (band, None)
            }
            DropFeedback::Line { y, indent } => {
                const THICKNESS: f32 = 2.;
                const RING: f32 = THICKNESS * 3.;
                const RING_LINE: f32 = THICKNESS * 0.75;
                let line_left = indent + 6.;
                let ring_left = line_left - 12.;
                let stroke_left = ring_left + RING - RING_LINE / 2.;
                let line = div()
                    .absolute()
                    .left(px(0.))
                    .top(px(y - RING / 2.))
                    .w(width)
                    .h(px(RING))
                    .child(
                        div()
                            .absolute()
                            .left(px(ring_left + RING_LINE / 2.))
                            .top(px(RING_LINE / 2.))
                            .size(px(RING - RING_LINE))
                            .rounded_full()
                            .border(px(RING_LINE))
                            .border_color(color),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(stroke_left))
                            .top(px((RING - THICKNESS) / 2.))
                            .w((width - px(6. + stroke_left)).max(px(0.)))
                            .h(px(THICKNESS))
                            .rounded(px(THICKNESS / 2.))
                            .bg(color),
                    )
                    .into_any_element();
                (None, Some(line))
            }
        }
    }

    /// Whether a drag over the list would let its tab go into this folder, which lights.
    fn folder_drop_lit(&self, id: &str) -> bool {
        matches!(&self.sidebar_drop, Some(DropProposal { feedback: DropFeedback::Folder(folder), .. }) if folder == id)
    }

    /// The tab let go over the list lands where the line or the lit folder showed.
    fn drop_in_list(&mut self, dragged: &DraggedTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(proposal) = self.sidebar_drop.take() else { return };
        // The folder that takes the tab shows its icon at rest at once, where AppKit's row lies flat on the drop.
        if let DropFeedback::Folder(folder) = &proposal.feedback {
            self.folder_openness.remove(folder);
        }
        self.rows_follow_drop();
        let previous = self.pin_location(&dragged.tab);
        if self.session.drop_tabs_into(&dragged.tab, &dragged.tabs, proposal.container, proposal.before) {
            self.note_pin_change(&dragged.tab, previous, cx);
            // Tabs from another window of the profile show their first here, in the order the list gives them, as
            // the Mac app's `acceptTabs` shows it; the page comes along.
            if dragged.source != cx.entity_id() {
                let rows = self.pick_visible_rows();
                if let Some(first) = rows.iter().find(|row| dragged.tabs.contains(row)).cloned() {
                    self.select_tab(&first, window, cx);
                }
            }
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// A tab let go on a Space's title goes first among its pinned rows.
    fn drop_on_space_title(&mut self, dragged: &DraggedTab, space: &str, window: &mut Window, cx: &mut Context<Self>) {
        let container = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.to_owned()),
            folder_id: None,
        };
        let first = self.session.sidebar_items(container.clone()).into_iter().next();
        self.rows_follow_drop();
        let previous = self.pin_location(&dragged.tab);
        if self.session.drop_tabs_into(&dragged.tab, &dragged.tabs, container, first) {
            self.note_pin_change(&dragged.tab, previous, cx);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// A tab let go on the Favorites goes before the tile it was over, or last.
    fn drop_in_favorites(
        &mut self,
        dragged: &DraggedTab,
        before: Option<CoreSidebarItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let container = CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
        self.rows_follow_drop();
        if self.session.drop_tabs_into(&dragged.tab, &dragged.tabs, container, before) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// A dragged tab over a dock icon (`over`) or off it: resting 0.1 s on another Space's icon shows that Space.
    fn dock_drag_over(&mut self, space: &str, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.dock_drop.as_ref().is_some_and(|(id, _)| id == space);
        if over && !current {
            let target = space.to_owned();
            let task = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                this.update_in(cx, |this, window, cx| {
                    if this.session.selected_space().id != target {
                        this.select_space(&target, window, cx);
                    }
                })
                .ok();
            });
            self.dock_drop = Some((space.to_owned(), task));
        } else if !over && current {
            self.dock_drop = None;
        }
    }

    /// For 0.3 s after a drop the rows, the Favorites' tiles and their grid move on the drop's curve (0.12 s, easing
    /// out), as AppKit's `onWillCommitDrop` sets it.
    pub(super) fn rows_follow_drop(&mut self) {
        self.row_curve = Some((Curve::ROW_MOVE, crate::clock::Instant::now()));
    }

    /// The curve rows move on now: a folder's for 0.3 s after it closed or opened, the drop's after a drop, else the
    /// list's.
    pub(super) fn row_curve(&self) -> Curve {
        match self.row_curve {
            Some((curve, since)) if since.elapsed() < FOLDER_ROW_CURVE_SPAN => curve,
            _ => Curve::ROW_LIST,
        }
    }

    /// Separate From Pinned Tab: the page a pinned tab has gone to opens as a tab of its own at the top of the other
    /// tabs, shown, and the pinned tab goes back to its pinned page.
    fn separate_from_pinned_tab(&mut self, tab_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pinned) = self.session.tab(tab_id).and_then(|tab| tab.record.pinned_url_string.clone()) else {
            return;
        };
        if self.session.separate_from_pinned_tab(tab_id).is_none() {
            return;
        }
        if let Some(live) = self.pages.get(tab_id) {
            self.engine.load(live.page, &pinned);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
    }
}

impl BrowserWindow {
    /// The panes of the Split View a sidebar tab is in, when it has more than one.
    fn split_row_members(&self, tab_id: &str) -> Option<Vec<String>> {
        self.session.split_group_of(tab_id).map(|group| group.tab_ids).filter(|members| members.len() > 1)
    }

    /// A Split View's row: a chip a pane, in pane order, the focused one lit while the split shows, as the AppKit
    /// row's `update(split:)` lays them out: 4 pt in and apart, 28 pt tall, sharing the row's width.
    fn render_split_row(
        &mut self,
        members: &[String],
        depth: usize,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let selected = shown.as_ref().is_some_and(|shown| members.contains(shown));
        // Any of its panes picked shows the row picked.
        let picked = !selected && members.iter().any(|member| self.is_picked(member));
        let indent = theme::FOLDER_INDENT * depth as f32;
        let count = members.len() as f32;
        // A named split shows its icon and name, its panes as square chips of their icons at the end, as AppKit's
        // `layoutSplitChips` lays a named row out.
        let group = self.session.split_group_of(&members[0]);
        let name = group.as_ref().and_then(|group| group.title.clone());
        let chip_side = px(28.);
        let available = (width - indent - px(8.) - px(4.) * (count - 1.)).max(px(0.));
        let chip_width = if name.is_some() { chip_side } else { (available / count).floor() };
        let row_id: SharedString = format!("browser.sidebar.split.{}", members[0]).into();
        let hovered = self.row_hovered(&row_id, window);
        let hover_id = row_id.clone();
        let label = name.clone().unwrap_or_else(|| {
            members
                .iter()
                .filter_map(|id| self.session.tab(id))
                .map(|tab| tab.display_title())
                .collect::<Vec<_>>()
                .join(", ")
        });
        let mut row = div()
            .id(row_id.clone())
            .role(Role::Group)
            .accessibility_id(row_id)
            .aria_label(format!("{}: {label}", t("browser.split.button")))
            .relative()
            .w(width)
            .h(theme::row_height())
            .rounded(theme::row_radius())
            .when(selected, |row| row.bg(theme.row_selected))
            .when(picked, |row| {
                row.bg(gpui::Rgba {
                    a: theme.row_selected.a * super::sidebar_pick::PICKED_FILL_SCALE,
                    ..theme.row_selected
                })
            })
            .when(hovered && !selected && !picked, |row| row.bg(theme.row_hover))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.set_hovered_row(&hover_id, *hovered, cx)))
            .on_mouse_down(MouseButton::Right, {
                let members = members.to_vec();
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_split_menu(&members, event.position, window, cx);
                })
            });
        let mut x = indent + px(4.);
        if let Some(name) = &name {
            let icon_name = group.as_ref().and_then(|group| group.system_image_name.clone());
            let glyph = symbol(icon_name.as_deref().unwrap_or("rectangle.split.2x1"), 12., Weight::Regular);
            row = row
                .child(
                    div()
                        .absolute()
                        .left(indent + (theme::row_leading_column() - glyph.size.width) / 2.)
                        .top((theme::row_height() - glyph.size.height) / 2.)
                        .child(
                            svg()
                                .path(glyph.path)
                                .w(glyph.size.width)
                                .h(glyph.size.height)
                                .text_color(theme.sidebar_dim_text),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .left(indent + theme::row_title_x() + px(2.))
                        .right(px(4.) + (chip_side + px(4.)) * count + px(2.))
                        .top((theme::row_height() - px(17.)) / 2.)
                        .h(px(17.))
                        .text_size(theme::row_font_size())
                        .text_color(theme.primary_text)
                        .truncate()
                        .child(name.clone()),
                );
            x = width - px(4.) - chip_side * count - px(4.) * (count - 1.);
        }
        for member in members {
            let Some(tab) = self.session.tab(member).cloned() else { continue };
            let focused = selected && shown.as_deref() == Some(member.as_str());
            let chip_id: SharedString = format!("browser.sidebar.split-member.{member}").into();
            let pane = member.clone();
            let chip_hovered = hovered && self.hovered_chip.as_ref() == Some(&chip_id);
            // A named split's chips are only icons: its panes close from the row's menu.
            let close = (chip_hovered && name.is_none()).then(|| {
                let close_id: SharedString = format!("browser.sidebar.split-member.close.{member}").into();
                let closed = member.clone();
                chrome_button(
                    close_id.clone(),
                    "drawn.xmark",
                    ButtonStyle { size: CHIP_CLOSE_SIZE, swallows_press: true, ..ButtonStyle::sidebar_close(theme) },
                    PressEffect::None,
                    true,
                    theme,
                    window,
                    cx,
                )
                .role(Role::Button)
                .accessibility_id(close_id)
                .aria_label(t("browser.tab.close_action"))
                .absolute()
                .right(px(4.))
                .top((px(28.) - CHIP_CLOSE_SIZE) / 2.)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.closed_under_pointer = Some(crate::clock::Instant::now());
                    this.close_tab_asking(&closed, window, cx);
                }))
            });
            let title_right = if close.is_some() { CHIP_CLOSE_SIZE + px(6.) } else { px(7.) };
            let hover_chip = chip_id.clone();
            row = row.child(
                div()
                    .id(chip_id.clone())
                    .role(Role::Button)
                    .accessibility_id(chip_id)
                    .when(focused, |chip| chip.aria_selected(true))
                    .aria_label(tab.display_title())
                    .on_a11y_action(gpui::accesskit::Action::Click, {
                        let entity = cx.entity().downgrade();
                        let target = member.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| this.focus_split_pane(&target, window, cx)).ok();
                        }
                    })
                    .absolute()
                    .left(x)
                    .top((theme::row_height() - px(28.)) / 2.)
                    .w(chip_width)
                    .h(px(28.))
                    .rounded(px(8.))
                    .bg(if focused { theme.split_chip_focused } else { theme.split_chip })
                    .when(chip_hovered && !focused, |chip| {
                        chip.child(div().absolute().inset_0().rounded(px(8.)).bg(theme.row_hover))
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered_chip = Some(hover_chip.clone());
                        } else if this.hovered_chip.as_ref() == Some(&hover_chip) {
                            this.hovered_chip = None;
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(if name.is_some() { px(6.) } else { px(7.) })
                            .top(px(6.))
                            .size(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(match tab.record.system_image_name.as_deref() {
                                Some(icon) => {
                                    crate::ui::icon_picker::icon(icon, 12., Weight::Regular, theme.primary_text)
                                }
                                None => tab_page_icon(tab.url(), Some(tab.id()), theme),
                            }),
                    )
                    .when(name.is_none(), |chip| {
                        chip.child(
                            div()
                                .absolute()
                                .left(px(7. + 16. + 6.))
                                .right(title_right)
                                .top(px(5.5))
                                .h(px(17.))
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(theme.primary_text)
                                .truncate()
                                .child(tab.display_title()),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            this.focus_split_pane(&pane, window, cx);
                        }),
                    )
                    .children(close),
            );
            x += chip_width + px(4.);
        }
        row.into_any_element()
    }
}

/// A two-finger swipe over the Spaces' pages.
#[derive(Default)]
pub(super) struct PagerSwipe {
    /// Whether the gesture is sideways, once its first moving point says.
    sideways: Option<bool>,
    /// The fingers' distance at the pager's gain, and how far the pages show moved.
    raw: f32,
    shown: f32,
    started: Option<crate::clock::Instant>,
    /// Past the last Space: how far the swipe has pulled a new one in, 0 to 1 (ready).
    pull: Option<f32>,
    /// On the first Space the swipe pulled the Library in: how far in the Library stood when the pull began.
    library: Option<f32>,
    /// The pages' distance from one to the next, as laid out when the swipe began: the sidebar may leave the window
    /// under the fingers, once the Library is all the way in.
    stride: f32,
}

impl PagerSwipe {
    /// Whether the swipe has the Library follow the fingers.
    pub(super) fn pulls_library(&self) -> bool {
        self.library.is_some()
    }
}

/// How far in a pull of `raw` has the Library that stood `from` in when the pull began.
fn library_pull_progress(from: f32, raw: f32) -> f32 {
    (from + raw / super::library::WIDTH).clamp(0., 1.)
}

/// Only rows actually present in the sidebar change the top of the pager.
fn hidden_on_space_creation(toolbar: bool, favorites: Option<Pixels>) -> Pixels {
    let address = if toolbar { px(0.) } else { theme::SIDEBAR_SECTION_SPACING + theme::row_height() };
    address + favorites.map_or(px(0.), |height| theme::SIDEBAR_LIST_TOP_SPACING + height)
}

/// How far the pages show moved for a swipe of `translation`: freely to a neighbor, then held back by a rubber band
/// past the first or last Space (`constrainedSpacePagerTranslation`).
fn constrained_translation(translation: f32, index: usize, count: usize, page: f32) -> f32 {
    if page <= 0. || translation == 0. {
        return 0.;
    }
    let direction = translation.signum();
    let magnitude = translation.abs();
    let can_move = if direction > 0. { index > 0 } else { index + 1 < count };
    let limit = if can_move { page } else { 0. };
    if magnitude <= limit {
        return translation;
    }
    direction * (limit + rubber_band(magnitude - limit, 255., 0.15))
}

/// How far the pages show moved for a swipe of `translation` from page `index` of `count`, and past the last Space
/// how far it has pulled a new one in, 0 to 1 (ready). The page that sets up a new Space, while `creating`, is the
/// last; from there no pull starts.
fn pager_translation(translation: f32, index: usize, count: usize, creating: bool, page: f32) -> (f32, Option<f32>) {
    if !creating && index + 1 == count && translation < 0. {
        let shown = -rubber_band(-translation, super::create::PULL_RESISTANCE, 1.);
        (shown, Some((-translation / super::create::PULL_DISTANCE).min(1.)))
    } else {
        (constrained_translation(translation, index, count, page), None)
    }
}

/// What Change Icon's picker picks for.
#[derive(Clone, Debug)]
enum IconTarget {
    Tab(String),
    Space(String),
    Folder(String),
    /// A Split View, by its group.
    Split(String),
    /// The Space being set up.
    Draft,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SpaceMenuSource {
    Header,
    Dock,
    Library,
}

/// What a Space menu item does.
#[derive(Clone, Debug)]
enum SpaceMenuAction {
    ChangeIcon,
    Rename,
    EditTheme,
    ToggleHeader,
    NewFolder,
    ExportInto(String),
    SetProfile(String),
    NewProfile,
    GitHubLiveFolder,
    Share,
    Manage,
    Reset,
    Delete,
    None,
}

impl BrowserWindow {
    /// Show or Hide Space Header for every window, as the Mac app's `setShowsSpaceHeader`: hidden, the title row can
    /// no longer fold a Space's pinned tabs away, so folded sections open.
    fn set_shows_space_header(&mut self, shows: bool, cx: &mut Context<Self>) {
        if !shows && self.session.spaces.iter().any(|space| space.is_pinned_section_collapsed) {
            for space in &mut self.session.spaces {
                space.is_pinned_section_collapsed = false;
            }
            self.schedule_save(cx);
        }
        openarc_native::set_defaults_bool(super::SHOWS_SPACE_HEADER, shows);
        super::windows::redraw_all(cx);
    }

    /// The Space's menu, item for item as the AppKit interface's (`BrowserNativeMenus.space`), at the pointer.
    pub(super) fn show_space_menu(
        &mut self,
        space_id: &str,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_space_menu_from(space_id, SpaceMenuSource::Header, position, window, cx);
    }

    /// The actions depend on where the menu was opened, including for a Space that isn't selected.
    pub(super) fn show_space_menu_from(
        &mut self,
        space_id: &str,
        source: SpaceMenuSource,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(space) = self.session.spaces.iter().find(|space| space.id == space_id).cloned() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let others: Vec<_> = self.session.spaces.iter().filter(|other| other.id != space_id).cloned().collect();
        let title = if space.title.is_empty() { t("browser.share.kind.space") } else { space.title.clone() };
        let mut items: Vec<(MenuItem, SpaceMenuAction)> = vec![
            (MenuItem::new(ts("browser.space.change_icon_action"), true), SpaceMenuAction::ChangeIcon),
            (MenuItem::new(ts("browser.space.rename_action"), true), SpaceMenuAction::Rename),
            (MenuItem::new(ts("browser.space.edit_theme_action"), true), SpaceMenuAction::EditTheme),
        ];
        // Show or Hide Space Header, beside the sidebar only, as the Mac app's Library card leaves it out.
        if source != SpaceMenuSource::Library {
            let title = if super::shows_space_header() {
                ts("browser.space.hide_header_action")
            } else {
                ts("browser.space.show_header_action")
            };
            items.push((MenuItem::new(title, true), SpaceMenuAction::ToggleHeader));
        }
        // Set Profile lists the profiles, the Space's own checked, as the Mac app's `updateSpaceProfileMenu`.
        crate::profiles::refresh();
        let profiles = crate::profiles::profiles();
        items
            .push((MenuItem::new(ts("browser.space.set_profile_action"), !profiles.is_empty()), SpaceMenuAction::None));
        let current = self.session.space_profile(space_id);
        let current = current.as_deref().unwrap_or(crate::profiles::WINDOW_PROFILE);
        for profile in &profiles {
            let mut item = MenuItem::new(crate::profiles::name(profile), true).nested(1);
            item.checked = profile.directory_name == current;
            items.push((item, SpaceMenuAction::SetProfile(profile.directory_name.clone())));
        }
        if !profiles.is_empty() {
            items.push((MenuItem::separator().nested(1), SpaceMenuAction::None));
            items.push((
                MenuItem::new(ts("browser.space.menu_new_profile"), true).nested(1),
                SpaceMenuAction::NewProfile,
            ));
        }
        items.push((MenuItem::separator(), SpaceMenuAction::None));
        if source == SpaceMenuSource::Header {
            items.push((MenuItem::new(ts("browser.pinned_tab_folder.new_action"), true), SpaceMenuAction::NewFolder));
            items.push((MenuItem::new(ts("browser.live_folders.menu"), true), SpaceMenuAction::None));
            items.push((MenuItem::new("GitHub", true).nested(1), SpaceMenuAction::GitHubLiveFolder));
        }
        items.push((MenuItem::new(ts("browser.share.space"), true), SpaceMenuAction::Share));
        if source != SpaceMenuSource::Dock && !others.is_empty() {
            items.push((MenuItem::separator(), SpaceMenuAction::None));
            items.push((
                MenuItem::new(crate::ui::settings::tf("browser.space.export_into_folder", &[&title]), true),
                SpaceMenuAction::None,
            ));
            for other in &others {
                let name = if other.title.is_empty() { t("browser.share.kind.space") } else { other.title.clone() };
                items.push((
                    MenuItem::new(name, true).nested(1).symbol(&other.system_image_name),
                    SpaceMenuAction::ExportInto(other.id.clone()),
                ));
            }
        }
        if source != SpaceMenuSource::Library {
            items.extend([
                (MenuItem::separator(), SpaceMenuAction::None),
                (MenuItem::new(ts("browser.menu.manage_spaces"), true), SpaceMenuAction::Manage),
            ]);
        }
        let resettable = !self.session.resettable_tabs(space_id).is_empty();
        items.extend([
            (MenuItem::separator(), SpaceMenuAction::None),
            (MenuItem::new(ts("browser.menu.reset_space_tabs"), resettable), SpaceMenuAction::Reset),
            (MenuItem::separator(), SpaceMenuAction::None),
            (MenuItem::new(ts("browser.space.delete_action"), self.session.spaces.len() > 1), SpaceMenuAction::Delete),
        ]);
        let space_id = space_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let action = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| match action {
                SpaceMenuAction::ChangeIcon => {
                    this.open_icon_picker_for(IconTarget::Space(space_id.clone()), position, window, cx)
                }
                SpaceMenuAction::Rename => this.begin_rename_space(&space_id, window, cx),
                SpaceMenuAction::EditTheme => this.open_theme_editor(&space_id, window, cx),
                SpaceMenuAction::ToggleHeader => this.set_shows_space_header(!super::shows_space_header(), cx),
                SpaceMenuAction::NewFolder => this.new_empty_folder(&space_id, window, cx),
                SpaceMenuAction::ExportInto(target) => {
                    let previous = this.session.selected_space().id.clone();
                    if this.session.export_space_into_folder(&space_id, &target) {
                        this.space_selected(previous, window, cx);
                        this.schedule_save(cx);
                    }
                    cx.notify();
                }
                SpaceMenuAction::GitHubLiveFolder => this.create_github_live_folder(&space_id, window, cx),
                SpaceMenuAction::Share => this.share(crate::share::ShareKind::Space, &space_id, window, cx),
                SpaceMenuAction::NewProfile => this.move_space_to_new_profile(&space_id, window, cx),
                SpaceMenuAction::SetProfile(directory) => this.request_space_profile(&space_id, &directory, window, cx),
                SpaceMenuAction::Manage => this.open_library(super::library::LibrarySection::Spaces, window, cx),
                SpaceMenuAction::Reset => this.reset_space_tabs(&space_id, window, cx),
                SpaceMenuAction::Delete => this.request_delete_container(
                    openarc_core::sync::model::CoreTabArchiveGroupKind::Space,
                    &space_id,
                    window,
                    cx,
                ),
                SpaceMenuAction::None => {}
            })
            .ok();
        })
        .detach();
    }
}

/// The height of a Tidy Tabs heading in Today (`BrowserSidebarTodayGroupHeader`).
const TODAY_HEADING_HEIGHT: Pixels = px(34.);

impl BrowserWindow {
    /// A Tidy Tabs group's heading in Today: its name in the secondary text color, 13 pt semibold, with Ungroup
    /// and Archive Tabs in Group in its menu. The heading over agents' tabs (`AGENTS_HEADING`) looks the same.
    fn render_today_heading(
        &mut self,
        group_id: &str,
        title: &str,
        width: Pixels,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inset = px(10. + 2.);
        // AppKit's label draws its text 2 pt in from its frame, on a 17 pt line.
        let text_inset = px(2.);
        let group = group_id.to_owned();
        // The heading over agents' tabs is no group of the session's: it has no menu.
        let has_menu = group_id != AGENTS_HEADING;
        div()
            .id(SharedString::from(format!("browser.sidebar.today-group.{group_id}")))
            .role(Role::Heading)
            .accessibility_id("browser.sidebar.today-group")
            .aria_label(title.to_owned())
            .relative()
            .w(width)
            .h(TODAY_HEADING_HEIGHT)
            .child(
                div()
                    .absolute()
                    .left(inset + text_inset)
                    .w((width - (inset + text_inset) * 2.).max(px(0.)))
                    .top(TODAY_HEADING_HEIGHT - px(24.))
                    .h(px(17.))
                    .line_height(px(17.))
                    .text_size(px(13.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.secondary_text)
                    .truncate()
                    .child(title.to_owned()),
            )
            .when(has_menu, |heading| {
                heading.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.show_today_group_menu(&group, false, event.position, window, cx);
                    }),
                )
            })
            .into_any_element()
    }

    /// A Today folder's menu, as the AppKit interface's: Rename…, then Remove Folder and Archive Tabs in Folder.
    fn show_today_folder_menu(
        &mut self,
        folder_id: &str,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_today_group_menu(folder_id, true, position, window, cx);
    }

    /// The menu of a Today folder or heading; it runs outside this update, as the other menus do.
    fn show_today_group_menu(
        &mut self,
        group_id: &str,
        folder: bool,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        #[derive(Clone, Copy)]
        enum Choice {
            Rename,
            Ungroup,
            Archive,
            None,
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let items: Vec<(MenuItem, Choice)> = if folder {
            vec![
                (MenuItem::new(ts("browser.tab.rename_action"), true), Choice::Rename),
                (MenuItem::separator(), Choice::None),
                (MenuItem::new(ts("browser.today_folder.remove"), true), Choice::Ungroup),
                (MenuItem::new(ts("browser.today_folder.archive"), true), Choice::Archive),
            ]
        } else {
            vec![
                (MenuItem::new(ts("browser.max.sidebar.ungroup"), true), Choice::Ungroup),
                (MenuItem::new(ts("browser.max.sidebar.archive_group"), true), Choice::Archive),
            ]
        };
        let group = group_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let choice = items[chosen].1;
            this.update_in(cx, |this, window, cx| match choice {
                Choice::Rename => this.begin_rename_folder(&group, window, cx),
                Choice::Ungroup => {
                    if this.session.ungroup_today_group(&group) {
                        this.schedule_save(cx);
                        cx.notify();
                    }
                }
                Choice::Archive => {
                    for id in this.session.today_group_tabs(&group) {
                        this.close_tab_id(&id, window, cx);
                    }
                }
                Choice::None => {}
            })
            .ok();
        })
        .detach();
    }
}

/// What a folder menu item does.
#[derive(Clone, Debug)]
enum FolderMenuAction {
    NewNested,
    TurnIntoSpace,
    Duplicate,
    MoveTo(String),
    CopyAllLinks,
    CopyAllLinksAsMarkdown,
    ChangeIcon,
    FolderIcon,
    Rename,
    Share,
    Delete,
    None,
}

impl BrowserWindow {
    /// A folder's menu, item for item as AppKit's (`BrowserNativeMenus.folder`), at the pointer.
    fn show_folder_menu(
        &mut self,
        folder_id: &str,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::MenuItem;
        let Some(folder) = self.session.folders.iter().find(|folder| folder.id == folder_id).cloned() else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let moves = self.session.spaces.iter().any(|space| space.id != folder.space_id);
        let mut items: Vec<(MenuItem, FolderMenuAction)> = vec![
            (MenuItem::new(ts("browser.pinned_tab_folder.new_nested"), true), FolderMenuAction::NewNested),
            (
                MenuItem::new(
                    crate::ui::settings::tf("browser.pinned_tab_folder.turn_into_space", &[&folder.title]),
                    true,
                ),
                FolderMenuAction::TurnIntoSpace,
            ),
            (MenuItem::new(ts("browser.pinned_tab_folder.copy_all_links"), true), FolderMenuAction::CopyAllLinks),
            // With Option (Alt) held: the same links as a Markdown list.
            (
                MenuItem::new(ts("browser.pinned_tab_folder.copy_all_links_markdown"), true).alternate(),
                FolderMenuAction::CopyAllLinksAsMarkdown,
            ),
            (MenuItem::new(ts("browser.share.folder"), true), FolderMenuAction::Share),
            (MenuItem::separator(), FolderMenuAction::None),
            (MenuItem::new(ts("browser.tab.change_icon_action"), true), FolderMenuAction::ChangeIcon),
        ];
        if folder.system_image_name.is_some() {
            items.push((
                MenuItem::new(ts("browser.pinned_tab_folder.no_icon_action"), true),
                FolderMenuAction::FolderIcon,
            ));
        }
        items.push((MenuItem::new(ts("browser.tab.rename_action"), true), FolderMenuAction::Rename));
        items.push((MenuItem::separator(), FolderMenuAction::None));
        items.push((MenuItem::new(ts("browser.tab.duplicate_action"), true), FolderMenuAction::Duplicate));
        if moves {
            items.push((MenuItem::new(ts("browser.tab.move_to_space_action"), true), FolderMenuAction::None));
            for space in self.session.spaces.iter().filter(|space| space.id != folder.space_id) {
                let title = if space.title.is_empty() { t("browser.share.kind.space") } else { space.title.clone() };
                items.push((
                    MenuItem::new(title, true).nested(1).symbol(&space.system_image_name),
                    FolderMenuAction::MoveTo(space.id.clone()),
                ));
            }
        }
        items.push((MenuItem::separator(), FolderMenuAction::None));
        items.push((MenuItem::new(ts("browser.menu.delete"), true), FolderMenuAction::Delete));
        let folder_id = folder_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let action = items[chosen].1.clone();
            this.update_in(cx, |this, window, cx| {
                match action {
                    FolderMenuAction::NewNested => {
                        if let Some(nested) = this.session.create_nested_folder(&folder_id) {
                            this.begin_rename_folder(&nested, window, cx);
                        }
                    }
                    action @ (FolderMenuAction::CopyAllLinks | FolderMenuAction::CopyAllLinksAsMarkdown) => {
                        let markdown = matches!(action, FolderMenuAction::CopyAllLinksAsMarkdown);
                        let ids = this.session.folder_tabs(&folder_id);
                        let links = ids.iter().filter_map(|id| this.session.tab(id)).map(|tab| {
                            openarc_core::web::links::CoreTitledLink {
                                title: tab.display_title(),
                                url_string: tab.url().to_owned(),
                            }
                        });
                        if let Some((text, cleaned)) = crate::ui::page_link::link_list(links, markdown) {
                            use crate::ui::settings::t;
                            let key =
                                if cleaned { "browser.toast.copied_clean_urls" } else { "browser.toast.copied_urls" };
                            #[cfg(any(target_os = "macos", windows))]
                            this.show_action_note(
                                t(key),
                                t("browser.tab.share_action"),
                                super::page_note::NoteAction::ShareLinks(text.clone()),
                                cx,
                            );
                            #[cfg(target_os = "linux")]
                            this.show_page_tool_note(t(key), cx);
                            crate::ui::page_link::copy_plain(text, cx);
                        }
                    }
                    FolderMenuAction::ChangeIcon => {
                        this.open_icon_picker_for(IconTarget::Folder(folder_id.clone()), position, window, cx)
                    }
                    FolderMenuAction::FolderIcon => {
                        this.session.set_folder_icon(&folder_id, None);
                    }
                    FolderMenuAction::Rename => this.begin_rename_folder(&folder_id, window, cx),
                    FolderMenuAction::Share => this.share(crate::share::ShareKind::Folder, &folder_id, window, cx),
                    FolderMenuAction::Duplicate => {
                        this.session.duplicate_folder(&folder_id);
                    }
                    FolderMenuAction::TurnIntoSpace => {
                        let previous = this.session.selected_space().id.clone();
                        if this.session.turn_folder_into_space(&folder_id).is_some() {
                            this.space_selected(previous, window, cx);
                        }
                    }
                    FolderMenuAction::MoveTo(space) => {
                        this.session.move_folder_to_space(&folder_id, &space);
                        this.show_current_tab(window, cx);
                    }
                    FolderMenuAction::Delete => this.request_delete_container(
                        openarc_core::sync::model::CoreTabArchiveGroupKind::Folder,
                        &folder_id,
                        window,
                        cx,
                    ),
                    FolderMenuAction::None => {}
                }
                this.schedule_save(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod pager_tests {
    use super::{constrained_translation, hidden_on_space_creation, pager_translation, px, theme};

    #[test]
    fn creating_a_space_only_moves_the_pager_for_rows_it_hides() {
        let address = theme::SIDEBAR_SECTION_SPACING + theme::row_height();
        let favorites = theme::SIDEBAR_LIST_TOP_SPACING + px(54.);
        assert_eq!(hidden_on_space_creation(true, None), px(0.));
        assert_eq!(hidden_on_space_creation(false, None), address);
        assert_eq!(hidden_on_space_creation(true, Some(px(54.))), favorites);
        assert_eq!(hidden_on_space_creation(false, Some(px(54.))), address + favorites);
    }

    #[test]
    fn a_pull_brings_the_library_in_from_where_it_stood() {
        use super::{super::library::WIDTH, library_pull_progress};
        assert_eq!(library_pull_progress(0., 0.), 0.);
        assert_eq!(library_pull_progress(0., WIDTH / 2.), 0.5);
        assert_eq!(library_pull_progress(0., WIDTH * 3.), 1.);
        // Caught a quarter in on its way out, the Library goes on from there, and back out with the fingers.
        assert_eq!(library_pull_progress(0.25, WIDTH / 4.), 0.5);
        assert_eq!(library_pull_progress(0.25, -WIDTH), 0.);
    }

    #[test]
    fn the_pages_follow_to_a_neighbor_and_resist_past_the_ends() {
        // Toward a neighbor the pages follow the fingers a whole page.
        assert_eq!(constrained_translation(-120., 0, 3, 228.), -120.);
        assert_eq!(constrained_translation(200., 1, 3, 228.), 200.);
        // Past the first Space, a rubber band: less than the fingers went, and never past its limit.
        let pulled = constrained_translation(100., 0, 3, 228.);
        assert!(pulled > 0. && pulled < 100., "{pulled}");
        assert!(constrained_translation(100_000., 0, 3, 228.) < 255.);
        // Past a neighbor, the band starts there.
        let beyond = constrained_translation(-400., 1, 3, 228.);
        assert!(beyond < -228. && beyond > -400., "{beyond}");
    }

    #[test]
    fn a_swipe_past_the_last_space_pulls_a_new_one_against_less_resistance() {
        // On the second of two Spaces: the page gives way, resisting, and the ring fills over 150 points.
        let (shown, pull) = pager_translation(-100., 1, 2, false, 240.);
        assert!(shown < 0. && shown > -100.);
        assert!((pull.unwrap() - 100. / 150.).abs() < 0.001);
        assert_eq!(pager_translation(-160., 1, 2, false, 240.).1, Some(1.));
        // A Space before the last turns the page as before.
        assert_eq!(pager_translation(-100., 0, 2, false, 240.), (-100., None));
    }

    #[test]
    fn the_new_space_page_swipes_back_and_pulls_nothing() {
        // The new Space's page is the third of three: back toward the last Space moves freely, on past it resists.
        assert_eq!(pager_translation(130., 2, 3, true, 240.), (130., None));
        let (shown, pull) = pager_translation(-100., 2, 3, true, 240.);
        assert!(shown < 0. && shown > -100. * 0.15);
        assert_eq!(pull, None);
    }
}

/// What a Split View row's menu item does.
#[derive(Clone, Debug)]
enum SplitMenuAction {
    Share,
    SeparateAll,
    AddSplitView,
    ToggleOrientation,
    Duplicate,
    MoveTo(String),
    NewSpace,
    Rename,
    ChangeIcon,
    NoIcon,
    Archive,
    SeparateTab(String),
    Tab(String, TabMenuAction),
    None,
}

impl BrowserWindow {
    /// The row owns arrangement and bulk archive actions. Each submenu targets a specific pane.
    fn show_split_menu(
        &mut self,
        members: &[String],
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::settings::strings::t;
        use openarc_native::MenuItem;
        let Some(first) = members.first().cloned() else { return };
        let Some(group) = self.session.split_group_of(&first) else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let vertical = group.orientation == openarc_core::sync::model::CoreTabSplitOrientation::Vertical;
        let mut items: Vec<(MenuItem, SplitMenuAction)> = Vec::new();
        if !self.is_spaceless() {
            items.push((MenuItem::new(t("browser.share.split.menu"), true), SplitMenuAction::Share));
            items.push((MenuItem::separator(), SplitMenuAction::None));
        }
        items.extend([
            (MenuItem::new(t("browser.split.separate_all_tabs"), true), SplitMenuAction::SeparateAll),
            (
                MenuItem::new(t("browser.split.add_tab"), members.len() < openarc_core::split_view::MAXIMUM_PANES),
                SplitMenuAction::AddSplitView,
            ),
            (
                MenuItem::new(
                    t(if vertical {
                        "browser.split.convert_to_horizontal"
                    } else {
                        "browser.split.convert_to_vertical"
                    }),
                    true,
                ),
                SplitMenuAction::ToggleOrientation,
            ),
        ]);
        items.push((MenuItem::separator(), SplitMenuAction::None));
        items.push((MenuItem::new(t("browser.split.tab_options"), false), SplitMenuAction::None));
        for member in members {
            let Some(tab) = self.session.tab(member) else { continue };
            let muted = self.muted.contains(member);
            let pane = |action| SplitMenuAction::Tab(member.clone(), action);
            items.extend([
                (MenuItem::new(tab.display_title(), true), SplitMenuAction::None),
                (
                    MenuItem::new(t("browser.split.separate_pane"), true).nested(1),
                    SplitMenuAction::SeparateTab(member.clone()),
                ),
                (MenuItem::separator().nested(1), SplitMenuAction::None),
                (share_item(tab).nested(1), pane(TabMenuAction::Share)),
                (
                    MenuItem::new(
                        t(if muted { "browser.tab.menu_unmute_action" } else { "browser.tab.menu_mute_action" }),
                        muted || self.audible.contains(member),
                    )
                    .nested(1),
                    pane(TabMenuAction::SetMuted(!muted)),
                ),
                (
                    MenuItem::new(t("browser.tab.copy_link_action"), !tab.url().is_empty()).nested(1),
                    pane(TabMenuAction::CopyLink),
                ),
                (
                    MenuItem::new(t("browser.split.copy_markdown"), !tab.url().is_empty()).nested(1),
                    pane(TabMenuAction::CopyMarkdown),
                ),
                (MenuItem::separator().nested(1), SplitMenuAction::None),
                (MenuItem::new(t("browser.split.archive_action"), true).nested(1), pane(TabMenuAction::Archive)),
            ]);
        }
        items.push((MenuItem::separator(), SplitMenuAction::None));
        items.push((MenuItem::new(t("browser.split.change_icon_action"), true), SplitMenuAction::ChangeIcon));
        if group.system_image_name.is_some() {
            items.push((MenuItem::new(t("browser.pinned_tab_folder.no_icon_action"), true), SplitMenuAction::NoIcon));
        }
        items.push((MenuItem::new(t("browser.tab.rename_action"), true), SplitMenuAction::Rename));
        items.push((MenuItem::separator(), SplitMenuAction::None));
        items.push((
            MenuItem::new(t("browser.tab.duplicate_action"), self.session.can_duplicate(&first)),
            SplitMenuAction::Duplicate,
        ));
        let Some(tab) = self.session.tab(&first) else { return };
        if !self.is_spaceless() {
            items.push((MenuItem::new(t("browser.tab.move_to_space_action"), true), SplitMenuAction::None));
            for space in &self.session.spaces {
                let title = if space.title.is_empty() { t("browser.share.kind.space") } else { space.title.clone() };
                let mut item = MenuItem::new(title, true).nested(1).symbol(&space.system_image_name);
                item.checked = space.id == tab.space_id();
                items.push((item, SplitMenuAction::MoveTo(space.id.clone())));
            }
            items.push((MenuItem::separator().nested(1), SplitMenuAction::None));
            items
                .push((MenuItem::new(t("browser.menu.new_space_ellipsis"), true).nested(1), SplitMenuAction::NewSpace));
        }
        items.push((MenuItem::separator(), SplitMenuAction::None));
        items.push((MenuItem::new(t("browser.split.archive_action"), true), SplitMenuAction::Archive));
        if !tab.is_pinned() {
            items.extend(
                self.archive_items(&first).map(|(item, action)| (item, SplitMenuAction::Tab(first.clone(), action))),
            );
        }
        let group_id = group.id.clone();
        let title = group.title.clone().unwrap_or_default();
        let members = members.to_vec();
        cx.spawn_in(window, async move |this, cx| {
            let menu: Vec<MenuItem> = items.iter().map(|(item, _)| item.clone()).collect();
            let Some(chosen) = anchor.show(cx, position, &menu).await else { return };
            let action = items[chosen].1.clone();
            // Rename asks in a modal alert of its own, outside any update, as the menu runs.
            let renamed = if matches!(action, SplitMenuAction::Rename) {
                Some(crate::ui::dialogs::prompt(cx, "Rename Split View…", &title).await)
            } else {
                None
            };
            this.update_in(cx, |this, window, cx| {
                this.apply_split_menu(&group_id, &members, action, renamed, position, window, cx);
            })
            .ok();
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_split_menu(
        &mut self,
        group_id: &str,
        members: &[String],
        action: SplitMenuAction,
        renamed: Option<Option<String>>,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(first) = members.first() else { return };
        // A native menu runs a nested event loop. Ignore a choice if the row has changed under it.
        let Some(group) = self.session.split_group_of(first) else { return };
        if group.id != group_id || group.tab_ids != members {
            return;
        }
        let changed = match action {
            SplitMenuAction::Share => {
                self.share(crate::share::ShareKind::Split, group_id, window, cx);
                return;
            }
            SplitMenuAction::SeparateAll => self.session.separate_group(group_id),
            SplitMenuAction::AddSplitView => {
                // The split comes forward on its focused pane first, then the command bar asks for the page.
                if !members.iter().any(|id| self.session.shown_tab().is_some_and(|tab| tab.id() == id)) {
                    let focused =
                        group.focused_tab_id.filter(|id| members.contains(id)).unwrap_or_else(|| first.clone());
                    self.session.select_tab(&focused);
                    self.show_current_tab(window, cx);
                }
                window.dispatch_action(Box::new(super::AddSplitView), cx);
                false
            }
            SplitMenuAction::ToggleOrientation => {
                let vertical = group.orientation == openarc_core::sync::model::CoreTabSplitOrientation::Vertical;
                self.session.set_split_orientation(
                    group_id,
                    if vertical {
                        openarc_core::sync::model::CoreTabSplitOrientation::Horizontal
                    } else {
                        openarc_core::sync::model::CoreTabSplitOrientation::Vertical
                    },
                )
            }
            SplitMenuAction::Duplicate => self.session.duplicate_split(first),
            SplitMenuAction::MoveTo(space) => {
                self.request_row_move(first, &space, window, cx);
                false
            }
            SplitMenuAction::NewSpace => {
                self.begin_space_draft(Some(super::create::SpaceMove::Split(group_id.to_owned())), window, cx);
                false
            }
            SplitMenuAction::Rename => match renamed {
                // OK with a name renames; OK left empty restores the chips; Cancel leaves it.
                Some(title) => self.session.set_split_title(group_id, title.as_deref()),
                None => false,
            },
            SplitMenuAction::ChangeIcon => {
                self.open_icon_picker_for(IconTarget::Split(group_id.to_owned()), position, window, cx);
                false
            }
            SplitMenuAction::NoIcon => self.session.set_split_icon(group_id, None),
            SplitMenuAction::Archive => {
                // Temporary panes archive, pinned ones unload and keep their rows, as Close Tab does on each.
                self.archive_batch(crate::session::ARCHIVE_TAB, members, window, cx);
                false
            }
            SplitMenuAction::SeparateTab(tab) => self.session.separate_tab(&tab),
            SplitMenuAction::Tab(tab, action) => {
                self.apply_tab_menu(&tab, action, window, cx);
                false
            }
            SplitMenuAction::None => false,
        };
        if changed {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }
}

/// The heading over an incognito window's tabs, in place of a Space's title.
const INCOGNITO_HEADING_HEIGHT: Pixels = px(18.);

fn incognito_heading(title: &'static str, theme: &Theme) -> AnyElement {
    div()
        .id("browser.sidebar.incognito-heading")
        .role(gpui::Role::Label)
        .accessibility_id("browser.sidebar.incognito-heading")
        .aria_label(title)
        .size_full()
        .px(theme::ROW_PADDING)
        // A label's text sits a little above its frame's middle.
        .pb(px(2.5))
        .flex()
        .items_center()
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.secondary_text)
        .child(title)
        .into_any_element()
}

/// How far Tidy stands aside for Clear, from 0 (in Clear's place) to 1 (left of it, past a bar): it fades in and out
/// in place, beside a Clear that is there or coming, and only moves while it is shown and Clear comes or goes.
fn tidy_place(previous: f32, tidy_target: bool, tidy_progress: f32, clear_target: bool, clear_progress: f32) -> f32 {
    if !tidy_target {
        previous
    } else if tidy_progress < 1. {
        if clear_target { 1. } else { 0. }
    } else {
        clear_progress
    }
}

#[cfg(test)]
mod tidy_place_tests {
    use super::tidy_place;

    #[test]
    fn tidy_fades_in_and_out_where_it_stands_beside_clear() {
        // The pointer comes: Tidy and Clear fade in together, Tidy already left of Clear.
        assert_eq!(tidy_place(0., true, 0., true, 0.), 1.);
        assert_eq!(tidy_place(1., true, 0.4, true, 0.4), 1.);
        assert_eq!(tidy_place(1., true, 1., true, 1.), 1.);
        // The pointer goes: both fade out, Tidy where it was.
        assert_eq!(tidy_place(1., false, 0.6, false, 0.6), 1.);
        assert_eq!(tidy_place(1., false, 0., false, 0.), 1.);
        // Without Clear it fades in at Clear's place.
        assert_eq!(tidy_place(1., true, 0.2, false, 0.), 0.);
    }

    #[test]
    fn a_shown_tidy_moves_aside_as_clear_comes_and_back_as_it_goes() {
        // Sorting with the pointer away, Clear comes and goes while Tidy stays.
        assert_eq!(tidy_place(0., true, 1., true, 0.5), 0.5);
        assert_eq!(tidy_place(1., true, 1., false, 0.25), 0.25);
    }
}

#[cfg(test)]
mod developer_caption_tests {
    #[test]
    fn a_site_in_developer_mode_shows_its_host_and_port() {
        assert_eq!(super::developer_caption("http://localhost:3000/app").as_deref(), Some("localhost:3000"));
        assert_eq!(super::developer_caption("http://LocalHost/").as_deref(), Some("localhost"));
        assert_eq!(super::developer_caption("https://example.com/"), None);
        assert_eq!(super::developer_caption("about:blank"), None);
    }
}

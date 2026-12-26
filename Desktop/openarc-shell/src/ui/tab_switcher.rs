//! The tab switcher: Control-Tab shows the latest tabs as cards over the page, Tab moves through them while Control
//! is held, Shift (or Control-`) goes back, letting go of Control shows the chosen tab and Escape leaves it. The Mac app's
//! `BrowserTabSwitcherNSView` and its model's `advanceTabSwitcher`.

use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, KeyBinding, Pixels, RenderImage, Rgba, SharedString, Size, actions, div, img, prelude::*,
    px,
};

use super::theme::{self, Theme};
use crate::session::TabId;

actions!(tab_switcher, [ShowNextTab, ShowPreviousTab, CancelTabSwitcher]);

/// The key context the window takes while the switcher is open, for its Escape.
pub const KEY_CONTEXT: &str = "TabSwitcher";
/// The most cards it shows.
pub const MAXIMUM_CARDS: usize = 5;
/// How long after Control-Tab the cards show: a quick press and release switches without them.
pub const PRESENTATION_DELAY: std::time::Duration = std::time::Duration::from_millis(50);
/// The widest picture of a page it asks for, in pixels: twice the widest preview.
pub const PREVIEW_PIXEL_WIDTH: f64 = 480.;

const CARD_WIDTH: Pixels = px(180.);
const CARD_HEIGHT: Pixels = px(156.);
const CARD_SPACING: Pixels = px(2.);
const PANEL_PADDING: Pixels = px(16.);
pub(crate) const PANEL_RADIUS: Pixels = px(18.);
const CARD_RADIUS: Pixels = px(8.);
const PREVIEW_WIDTH: Pixels = px(158.);
const PREVIEW_HEIGHT: Pixels = px(104.);
const PREVIEW_TOP: Pixels = px(12.);
const PREVIEW_RADIUS: Pixels = px(7.);
const PANE_GAP: Pixels = px(4.);
/// A card's site icon, a side.
pub const ICON_SIZE: Pixels = px(14.);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-tab", ShowNextTab, None),
        KeyBinding::new("ctrl-shift-tab", ShowPreviousTab, None),
        // Control-` steps back too.
        KeyBinding::new("ctrl-`", ShowPreviousTab, None),
        KeyBinding::new("escape", CancelTabSwitcher, Some(KEY_CONTEXT)),
    ]
}

/// The switcher while Control is held: its cards, each a tab with the panes of its Split View, and the one chosen.
pub struct TabSwitcher {
    pub cards: Vec<(TabId, Vec<TabId>)>,
    pub selected: TabId,
    /// Whether the cards show yet: they wait [`PRESENTATION_DELAY`].
    pub visible: bool,
    /// How far the cards are scrolled, when the window is too narrow for all of them.
    pub scroll: Pixels,
}

impl TabSwitcher {
    /// The switcher Control-Tab opens on `cards`: the next card chosen, or the last going back. `None` with fewer
    /// than two.
    pub fn open(cards: Vec<(TabId, Vec<TabId>)>, reverse: bool) -> Option<Self> {
        if cards.len() < 2 {
            return None;
        }
        let selected = cards[if reverse { cards.len() - 1 } else { 1 }].0.clone();
        Some(Self { cards, selected, visible: false, scroll: px(0.) })
    }

    /// Moves the choice to the next card, or the previous one, wrapping around.
    pub fn advance(&mut self, reverse: bool) {
        let count = self.cards.len();
        if count == 0 {
            return;
        }
        let index = self.cards.iter().position(|(id, _)| *id == self.selected).unwrap_or(0);
        let next = if reverse { (index + count - 1) % count } else { (index + 1) % count };
        self.selected = self.cards[next].0.clone();
    }

    /// A tab that went leaves the cards; the choice moves to the first card if it was the one.
    pub fn remove_tab(&mut self, tab: &str) {
        self.cards.retain(|(id, _)| id != tab);
        if !self.cards.iter().any(|(id, _)| *id == self.selected)
            && let Some((first, _)) = self.cards.first()
        {
            self.selected = first.clone();
        }
    }

    /// Keeps the chosen card in view, scrolling as little as it takes, as `scrollToVisible` does.
    fn scroll_to_selected(&mut self, visible_width: Pixels) {
        let Some(index) = self.cards.iter().position(|(id, _)| *id == self.selected) else { return };
        let left = (CARD_WIDTH + CARD_SPACING) * index as f32;
        let right = left + CARD_WIDTH;
        if left < self.scroll {
            self.scroll = left;
        } else if right > self.scroll + visible_width {
            self.scroll = right - visible_width;
        }
        let content = content_width(self.cards.len());
        self.scroll = self.scroll.min((content - visible_width).max(px(0.))).max(px(0.));
    }
}

/// The cards side by side.
fn content_width(count: usize) -> Pixels {
    ((CARD_WIDTH + CARD_SPACING) * count as f32 - CARD_SPACING).max(px(0.))
}

/// The panel: sized to its cards, at most 16 pt inside the window's sides on each side.
pub fn panel_size(window: Size<Pixels>, count: usize) -> Size<Pixels> {
    let width = (content_width(count) + PANEL_PADDING * 2.).min((window.width - px(32.)).max(px(0.)));
    Size { width, height: CARD_HEIGHT + PANEL_PADDING * 2. }
}

/// How wide a card's picture of each pane is: the whole picture alone, its share of it in a Split View of `panes`.
pub fn preview_width(panes: usize) -> Pixels {
    if panes > 1 { (PREVIEW_WIDTH - PANE_GAP * (panes as f32 - 1.)) / panes as f32 } else { PREVIEW_WIDTH }
}

/// A page's picture (BGRA) cut to fill a preview `width` wide around its middle, as AppKit's aspect fill shows it,
/// so its corners round with the frame.
pub fn filled_preview(picture: &image::RgbaImage, width: Pixels) -> Arc<RenderImage> {
    let (picture_width, picture_height) = (picture.width() as f32, picture.height() as f32);
    let aspect = f32::from(width) / f32::from(PREVIEW_HEIGHT);
    let (crop_width, crop_height) = if picture_width / picture_height > aspect {
        ((picture_height * aspect).round().max(1.), picture_height)
    } else {
        (picture_width, (picture_width / aspect).round().max(1.))
    };
    let x = ((picture_width - crop_width) / 2.).max(0.) as u32;
    let y = ((picture_height - crop_height) / 2.).max(0.) as u32;
    let cropped = image::imageops::crop_imm(picture, x, y, crop_width as u32, crop_height as u32).to_image();
    Arc::new(RenderImage::new(vec![image::Frame::new(cropped)]))
}

/// What one card shows of a tab.
pub struct CardTab {
    pub title: SharedString,
    pub url: String,
    pub preview: Option<Arc<RenderImage>>,
}

/// The panel of cards, centered in a window of `window` size. `cards` follows the switcher's, each card's tab first,
/// then its panes. `tint` is the chosen card's fill, from the Space's color.
pub fn render(
    switcher: &mut TabSwitcher,
    cards: Vec<(CardTab, Vec<CardTab>)>,
    window: Size<Pixels>,
    tint: Option<Rgba>,
    theme: &Theme,
    icon: impl Fn(&str, &Theme) -> AnyElement,
) -> AnyElement {
    let panel = panel_size(window, cards.len());
    switcher.scroll_to_selected((panel.width - PANEL_PADDING * 2.).max(px(0.)));
    let selected = switcher.selected.clone();
    let cards = switcher.cards.iter().zip(cards).enumerate().map(|(index, ((id, _), (tab, panes)))| {
        let is_selected = *id == selected;
        render_card(id, tab, panes, is_selected, tint, theme, &icon)
            .absolute()
            .left((CARD_WIDTH + CARD_SPACING) * index as f32 - switcher.scroll)
            .top(px(0.))
            .into_any_element()
    });
    div()
        .id("browser.tab-switcher")
        .accessibility_id("browser.tab-switcher")
        .w(panel.width)
        .h(panel.height)
        .rounded(PANEL_RADIUS)
        .bg(theme.command_bar_panel_tint)
        .font_family(theme::ui_font_family())
        .child(
            div()
                .absolute()
                .left(PANEL_PADDING)
                .top(PANEL_PADDING)
                .w((panel.width - PANEL_PADDING * 2.).max(px(0.)))
                .h(CARD_HEIGHT)
                .overflow_hidden()
                .children(cards),
        )
        .child(ring(PANEL_RADIUS, px(1.), theme.command_bar_panel_border))
        .into_any_element()
}

fn render_card(
    id: &str,
    tab: CardTab,
    panes: Vec<CardTab>,
    selected: bool,
    tint: Option<Rgba>,
    theme: &Theme,
    icon: &impl Fn(&str, &Theme) -> AnyElement,
) -> gpui::Stateful<gpui::Div> {
    let preview_left = (CARD_WIDTH - PREVIEW_WIDTH) / 2.;
    let row_top = PREVIEW_TOP + PREVIEW_HEIGHT + (CARD_HEIGHT - PREVIEW_TOP - PREVIEW_HEIGHT - px(16.)) / 2.;
    let icon_at = |url: &str, left: Pixels| {
        div().absolute().left(left).top(row_top + px(1.)).w(ICON_SIZE).h(ICON_SIZE).child(icon(url, theme))
    };
    let mut card = div()
        .id(SharedString::from(format!("browser.tab-switcher.card.{id}")))
        .accessibility_id(format!("browser.tab-switcher.card.{id}"))
        .role(gpui::Role::Button)
        .aria_label(tab.title.clone())
        .aria_selected(selected)
        .w(CARD_WIDTH)
        .h(CARD_HEIGHT)
        .rounded(CARD_RADIUS);
    if selected {
        card = card.bg(tint.unwrap_or(theme.row_selected));
    }
    let ring_color = (selected && tint.is_none()).then_some(Rgba { a: 0.38, ..theme.primary_text });
    let card = if panes.is_empty() {
        let title_left = preview_left + ICON_SIZE + px(6.);
        card.child(preview(&tab, PREVIEW_WIDTH, theme).absolute().left(preview_left).top(PREVIEW_TOP))
            .child(icon_at(&tab.url, preview_left))
            .child(
                div()
                    .absolute()
                    .left(title_left)
                    .top(row_top)
                    .w((preview_left + PREVIEW_WIDTH - title_left).max(px(0.)))
                    .h(px(16.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.primary_text)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(tab.title),
            )
    } else {
        // A Split View's panes side by side, each with its icon under it.
        let width = preview_width(panes.len());
        for (index, pane) in panes.iter().enumerate() {
            let left = preview_left + (width + PANE_GAP) * index as f32;
            card = card
                .child(preview(pane, width, theme).absolute().left(left).top(PREVIEW_TOP))
                .child(icon_at(&pane.url, left + (width - ICON_SIZE) / 2.));
        }
        card
    };
    card.children(ring_color.map(|color| ring(CARD_RADIUS, px(1.), color)))
}

/// A line around a rounded frame, drawn over what it holds: a border of the frame itself would move its content in.
fn ring(radius: Pixels, width: Pixels, color: Rgba) -> gpui::Div {
    div().absolute().inset_0().rounded(radius).border(width).border_color(color)
}

/// A page's picture, filling its frame; without one, the outline of a page and its title.
fn preview(tab: &CardTab, width: Pixels, theme: &Theme) -> gpui::Div {
    let frame = div().w(width).h(PREVIEW_HEIGHT).rounded(PREVIEW_RADIUS).overflow_hidden().bg(theme.content_background);
    let frame = match &tab.preview {
        Some(image) => frame.child(
            img(image.clone()).absolute().left(px(0.)).top(px(0.)).w(width).h(PREVIEW_HEIGHT).rounded(PREVIEW_RADIUS),
        ),
        None => {
            let bar = |left: f32, top: f32, length: f32, color: Rgba| {
                div().absolute().left(px(left)).top(px(top)).w(px(length)).h(px(8.)).rounded(px(4.)).bg(color)
            };
            frame
                .child(bar(12., 12., 58., theme.command_bar_field_tint))
                .children(
                    [122., 96., 142., 76.]
                        .into_iter()
                        .enumerate()
                        .map(|(index, length)| bar(12., 28. + index as f32 * 16., length, theme.row_hover)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(12.))
                        .top(PREVIEW_HEIGHT - px(24.))
                        .w((width - px(24.)).max(px(0.)))
                        .h(px(14.))
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.secondary_text)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(tab.title.clone()),
                )
        }
    };
    // A half-point line around it, over the picture.
    frame.child(ring(PREVIEW_RADIUS, px(0.5), theme.command_bar_panel_border))
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn cards(ids: &[&str]) -> Vec<(TabId, Vec<TabId>)> {
        ids.iter().map(|id| ((*id).to_owned(), Vec::new())).collect()
    }

    #[test]
    fn control_tab_chooses_the_next_card_and_shift_the_last() {
        assert!(TabSwitcher::open(cards(&["a"]), false).is_none());
        let mut switcher = TabSwitcher::open(cards(&["a", "b", "c"]), false).expect("three cards");
        assert_eq!(switcher.selected, "b");
        switcher.advance(false);
        switcher.advance(false);
        assert_eq!(switcher.selected, "a");
        switcher.advance(true);
        assert_eq!(switcher.selected, "c");
        assert_eq!(TabSwitcher::open(cards(&["a", "b", "c"]), true).expect("three cards").selected, "c");
        switcher.remove_tab("c");
        assert_eq!(switcher.selected, "a");
    }

    #[test]
    fn a_picture_is_cut_around_its_middle_to_its_frame() {
        let picture = image::RgbaImage::new(480, 300);
        let filled = filled_preview(&picture, PREVIEW_WIDTH);
        let size = filled.size(0);
        assert_eq!((size.width.0, size.height.0), (456, 300));
        let pane = filled_preview(&picture, preview_width(2));
        assert_eq!(pane.size(0).width.0, 222);
        assert_eq!(preview_width(1), PREVIEW_WIDTH);
    }

    #[test]
    fn the_panel_fits_its_cards_and_the_window_and_keeps_the_choice_in_view() {
        assert_eq!(panel_size(size(px(1280.), px(820.)), 5), size(px(940.), px(188.)));
        assert_eq!(panel_size(size(px(600.), px(820.)), 5).width, px(568.));
        let mut switcher = TabSwitcher::open(cards(&["a", "b", "c", "d", "e"]), true).expect("five cards");
        switcher.scroll_to_selected(px(536.));
        assert_eq!(switcher.scroll, px(908. - 536.));
        switcher.advance(false);
        switcher.scroll_to_selected(px(536.));
        assert_eq!(switcher.scroll, px(0.));
    }
}

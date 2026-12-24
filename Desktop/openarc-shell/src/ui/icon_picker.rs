//! Change Icon: the picker the AppKit interface shows in a popover (`BrowserIconPickerViewController`), 272 pt
//! square: an Emoji tab with a search field, a grid and a bar of categories, and an Icon tab of symbols. The icons
//! come from the Rust core's `icon_catalog`, as the AppKit picker's do.

use std::ops::Range;

use crate::ui::settings::ts;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, Pixels, Rgba, Role, ScrollStrategy,
    Subscription, UniformListScrollHandle, Window, div, prelude::*, px, svg, uniform_list,
};
use openarc_core::icon_catalog;

gpui::actions!(icon_picker, [DismissPicker]);

const KEY_CONTEXT: &str = "IconPicker";

pub fn key_bindings() -> Vec<gpui::KeyBinding> {
    vec![gpui::KeyBinding::new("escape", DismissPicker, Some(KEY_CONTEXT))]
}

use crate::ui::{
    symbols::{Weight, symbol},
    text_input::{TextInput, TextInputEvent},
    theme,
};

pub const SIZE: Pixels = px(272.);
/// The popover's arrow above the picker, pointing at where the menu was.
pub const ARROW: Pixels = px(13.);

/// The arrow the window draws above the picker: none on Windows' acrylic, whose flyouts have none; the picker keeps
/// its place below the point.
pub fn arrow() -> Pixels {
    if crate::platform::popover_acrylic() { px(0.) } else { ARROW }
}
const ARROW_HALF_WIDTH: f32 = 13.;
const COLUMNS: usize = 8;
const ROW_HEIGHT: Pixels = px(31.);
const COLUMN_WIDTH: Pixels = px(31.);
const LEADING: Pixels = px(12.5);
const CELL: Pixels = px(30.);
const SEARCH_TOP: Pixels = px(76.);
const CATEGORY_BAR: Pixels = px(36.);
const TABS_TOP: Pixels = px(44.);
/// The skin tone the Emoji tab shows its people and hands in, as the Mac app's picker keeps it.
const SKIN_TONE_KEY: &str = "browser.settings.emojiSkinTone";
/// The Skin Tone button beside the search field, and the field's width beside it.
const TONE_BUTTON: Pixels = px(26.);
const SEARCH_WIDTH: Pixels = px(272. - 16. - 30.);

fn stored_skin_tone() -> u8 {
    let stored = openarc_native::settings::defaults_double(SKIN_TONE_KEY, 0.);
    (stored.max(0.) as u8).min(icon_catalog::SKIN_TONE_COUNT - 1)
}

/// An icon name for a tab, folder or Space: a symbol, or an emoji with `icon_catalog::EMOJI_PREFIX`.
pub fn icon(name: &str, point_size: f32, weight: Weight, color: Rgba) -> AnyElement {
    if let Some(emoji) = icon_catalog::emoji_of(name.to_owned()) {
        // An emoji draws as text of the icon's size, as the AppKit interface draws it into an image.
        return div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(point_size + 4.))
            // Monochrome fallback fonts use the foreground, including on the dark picker.
            .text_color(color)
            .text_size(px(point_size))
            .line_height(px(point_size + 4.))
            .child(div().relative().top(px(emoji_baseline_shift(point_size))).child(emoji))
            .into_any_element();
    }
    let symbol = symbol(name, point_size, weight);
    svg().path(symbol.path).w(symbol.size.width).h(symbol.size.height).text_color(color).into_any_element()
}

/// How far an emoji's text sits from where the AppKit interface draws it. AppKit draws the emoji into an image of
/// its line's height, rounded up, with the baseline at the system font's ascender rounded, and centers the image;
/// GPUI centers the line's ascender and descender. With the system font's metrics on the Mac (ascender 0.9668 and
/// descender 0.2109 of the size), the 22 pt emoji of the picker sat 0.3 pt lower. Other systems' fonts differ.
fn emoji_baseline_shift(point_size: f32) -> f32 {
    if !cfg!(target_os = "macos") {
        return 0.;
    }
    let ascender = 0.966_797 * point_size;
    let descender = 0.210_937_5 * point_size;
    (ascender.round() - (ascender + descender).ceil() / 2.) - (ascender - descender) / 2.
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconPickerEvent {
    Picked(String),
    Dismissed,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Emoji,
    Icon,
}

pub struct IconPicker {
    tab: Tab,
    search: Entity<TextInput>,
    /// The icon names the grid shows, and the first item of each category.
    items: Vec<String>,
    category_starts: Vec<usize>,
    categories: Vec<String>,
    hovered: Option<usize>,
    scroll: UniformListScrollHandle,
    /// The skin tone (0 none, 1 to 5 light to dark) and its choices; `choosing_tone` shows them over the search field.
    skin_tone: u8,
    tone_choices: Vec<String>,
    choosing_tone: bool,
    _subscription: Subscription,
}

impl EventEmitter<IconPickerEvent> for IconPicker {}

impl IconPicker {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new(ts("browser.icon_picker.search"), cx);
            input.name("browser.icon-picker.search", "");
            input.text_color = gpui::hsla(0., 0., 1., 0.85).into();
            // The dark search field's placeholder, as bright as its magnifier.
            input.placeholder_color = gpui::hsla(0., 0., 1., 0.55);
            input
        });
        let subscription = cx.subscribe(&search, |this, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed { .. }) {
                this.reload(cx);
            }
        });
        let categories = icon_catalog::emoji_categories().into_iter().map(|category| category.symbol).collect();
        let mut picker = Self {
            tab: Tab::Emoji,
            search,
            items: Vec::new(),
            category_starts: Vec::new(),
            categories,
            hovered: None,
            scroll: UniformListScrollHandle::new(),
            skin_tone: stored_skin_tone(),
            tone_choices: icon_catalog::skin_tone_choices(),
            choosing_tone: false,
            _subscription: subscription,
        };
        picker.reload(cx);
        picker
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.hovered = None;
        self.category_starts.clear();
        self.items = match self.tab {
            Tab::Icon => icon_catalog::system_image_names(),
            Tab::Emoji => {
                let query = self.search.read(cx).text().to_owned();
                let mut items = Vec::new();
                for category in icon_catalog::emoji_matching(query) {
                    self.category_starts.push(items.len());
                    items.extend(category.emoji.into_iter().map(|emoji| {
                        icon_catalog::emoji_name(icon_catalog::emoji_with_skin_tone(emoji, self.skin_tone))
                    }));
                }
                items
            }
        };
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn select_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.choosing_tone = false;
        self.reload(cx);
        if tab == Tab::Emoji {
            window.focus(&self.search.focus_handle(cx), cx);
        }
    }

    fn choose_tone(&mut self, tone: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.skin_tone = tone;
        self.choosing_tone = false;
        openarc_native::settings::set_defaults_double(SKIN_TONE_KEY, f64::from(tone));
        self.reload(cx);
        window.focus(&self.search.focus_handle(cx), cx);
    }

    /// Skin Tone: the hand in the chosen tone beside the search field, or the six tones over the field while choosing.
    fn render_tone(&self, cx: &mut Context<Self>) -> AnyElement {
        let emoji_text =
            |emoji: String| div().text_color(gpui::white()).text_size(px(16.)).line_height(px(20.)).child(emoji);
        if !self.choosing_tone {
            let hand = self.tone_choices.get(usize::from(self.skin_tone)).cloned().unwrap_or_default();
            return div()
                .id("browser.icon-picker.skin-tone")
                .role(Role::Button)
                .accessibility_id("browser.icon-picker.skin-tone")
                .aria_label(hand.clone())
                .absolute()
                .left(SIZE - px(34.))
                .top(px(46.))
                .size(TONE_BUTTON)
                .rounded(px(6.))
                .hover(|button| button.bg(Hsla::from(gpui::hsla(0., 0., 1., 0.11))))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.choosing_tone = true;
                    cx.notify();
                }))
                .child(emoji_text(hand))
                .into_any_element();
        }
        let width = (SIZE - px(16.)) / self.tone_choices.len().max(1) as f32;
        let mut strip = div()
            .id("browser.icon-picker.skin-tones")
            .absolute()
            .left(px(8.))
            .top(px(46.))
            .w(SIZE - px(16.))
            .h(px(26.))
            .rounded(px(13.))
            .bg(gpui::rgb(0x1b1b1b));
        for (index, emoji) in self.tone_choices.iter().enumerate() {
            let tone = index as u8;
            strip = strip.child(
                div()
                    .id(("icon-picker-tone", index))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.icon-picker.skin-tone.{index}"))
                    .aria_label(emoji.clone())
                    .when(tone == self.skin_tone, |cell| cell.aria_selected(true))
                    .absolute()
                    .left(width * index as f32)
                    .top(px(0.))
                    .w(width)
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, window, cx| this.choose_tone(tone, window, cx)))
                    .child(
                        div()
                            .size_full()
                            .mx(px(3.))
                            .my(px(2.))
                            .rounded(px(6.))
                            .when(tone == self.skin_tone, |cell| cell.bg(Hsla::from(gpui::hsla(0., 0., 1., 0.11))))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(emoji_text(emoji.clone())),
                    ),
            );
        }
        strip.into_any_element()
    }

    fn row(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let start = row * COLUMNS;
        let end = (start + COLUMNS).min(self.items.len());
        let mut cells = div().relative().w(SIZE).h(ROW_HEIGHT);
        for index in start..end {
            let name = self.items[index].clone();
            let is_emoji = icon_catalog::emoji_of(name.clone()).is_some();
            let column = index % COLUMNS;
            let hovered = self.hovered == Some(index);
            let picked = name.clone();
            cells = cells.child(
                div()
                    .id(("icon-picker-item", index))
                    .role(Role::Button)
                    .accessibility_id(format!("browser.icon-picker.item.{name}"))
                    // An emoji is spoken by its name in the person's language, a symbol by its own.
                    .aria_label(icon_catalog::emoji_of(name.clone()).unwrap_or_else(|| name.clone()))
                    .absolute()
                    .left(LEADING + COLUMN_WIDTH * column as f32)
                    .top(px(4.))
                    .size(CELL)
                    .rounded(px(4.))
                    .when(hovered, |cell| cell.bg(Hsla::from(gpui::hsla(0., 0., 1., 0.11))))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(index);
                        } else if this.hovered == Some(index) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(IconPickerEvent::Picked(picked.clone()))))
                    .child(icon(&name, if is_emoji { 22. } else { 14. }, Weight::Regular, gpui::white().into())),
            );
        }
        cells.into_any_element()
    }
}

impl Focusable for IconPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl Render for IconPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let emoji = self.tab == Tab::Emoji;
        // On the Mac the popover's own material shows through from behind the window, on Windows its acrylic under a
        // dark tint; elsewhere a dark fill without the blur of what lies behind it.
        let acrylic = crate::platform::popover_acrylic();
        let fill = if crate::platform::POPOVER_MATERIAL {
            gpui::hsla(0., 0., 0., 0.)
        } else if acrylic {
            gpui::hsla(0., 0., 0.13, 0.5)
        } else {
            gpui::hsla(0., 0., 0.13, 0.94)
        };
        let search_focused = self.search.focus_handle(cx).is_focused(window);
        let rows = self.items.len().div_ceil(COLUMNS);
        let grid_top = if emoji { SEARCH_TOP } else { TABS_TOP };
        let grid_height = SIZE - grid_top - if emoji { CATEGORY_BAR } else { px(0.) };
        let tab_cell = |title: &'static str, tab: Tab, selected: bool, cx: &mut Context<Self>| {
            div()
                .id(title)
                .role(Role::Tab)
                .accessibility_id(match tab {
                    Tab::Emoji => "browser.icon-picker.tab.emoji",
                    Tab::Icon => "browser.icon-picker.tab.icon",
                })
                .aria_label(title)
                .when(selected, |cell| cell.aria_selected(true))
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .when(selected, |cell| cell.bg(theme::accent_color()))
                .text_size(px(13.))
                .text_color(gpui::hsla(0., 0., 1., if selected { 1. } else { 0.85 }))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| this.select_tab(tab, window, cx)),
                )
                .child(title)
        };
        let mut root = div()
            .id("browser.icon-picker.body")
            .absolute()
            .left(px(0.))
            .top(arrow())
            .size(SIZE)
            .bg(fill)
            // On acrylic the system rounds the window, and the picker fills it.
            .rounded(px(if acrylic { 0. } else { 10. }))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left(px(83.))
                    .top(px(14.))
                    .w(px(106.))
                    .h(px(24.))
                    .flex()
                    .rounded(px(6.))
                    .bg(gpui::hsla(0., 0., 1., 0.11))
                    .child(tab_cell(ts("browser.icon_picker.emoji"), Tab::Emoji, emoji, cx))
                    .child(tab_cell(ts("browser.icon_picker.icon"), Tab::Icon, !emoji, cx)),
            )
            .child(
                uniform_list(
                    "browser.icon-picker.grid",
                    rows,
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        range.map(|row| this.row(row, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .absolute()
                .left(px(0.))
                .top(grid_top)
                .w(SIZE)
                .h(grid_height),
            );
        if emoji {
            // `NSSearchField`'s magnifier, a point wider than a 12 pt symbol.
            let magnifier = symbol("magnifyingglass", 13., Weight::Regular);
            // The search field stays laid out while the tones cover it, so it keeps its text and focus.
            root = root.child(
                div()
                    .id("browser.icon-picker.search")
                    .absolute()
                    .left(px(8.))
                    .top(px(46.))
                    .w(SEARCH_WIDTH)
                    .h(px(26.))
                    // The dark search field's capsule, filled solid.
                    .rounded(px(13.))
                    .bg(gpui::rgb(0x1b1b1b))
                    // The focus ring AppKit draws around the field the picker opens in: 3.5 pt, from 2 pt outside
                    // the field's edge.
                    .when(search_focused, |field| {
                        field.child(
                            div()
                                .absolute()
                                .left(px(-2.))
                                .top(px(-2.))
                                .right(px(-2.))
                                .bottom(px(-2.))
                                .rounded(px(15.))
                                .border(px(3.5))
                                .border_color(gpui::rgb(0x1b638d)),
                        )
                    })
                    .flex()
                    .items_center()
                    .gap(px(1.))
                    .pl(px(6.))
                    .pr(px(7.))
                    .text_size(px(13.))
                    // The caret's height, as the field editor's.
                    .line_height(px(14.5))
                    .child(
                        svg()
                            .path(magnifier.path)
                            .w(magnifier.size.width)
                            .h(magnifier.size.height)
                            .text_color(gpui::hsla(0., 0., 1., 0.55)),
                    )
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .children(crate::ui::search_clear::button(
                        "browser.icon-picker.search-clear",
                        &self.search,
                        gpui::hsla(0., 0., 1., 0.55),
                        gpui::white(),
                        cx,
                    ))
                    .when(self.choosing_tone, |field| field.invisible()),
            );
            root = root.child(self.render_tone(cx));
            let mut bar = div().absolute().left(px(8.)).top(SIZE - CATEGORY_BAR).w(SIZE - px(16.)).h(CATEGORY_BAR);
            let width = (SIZE - px(16.)) / COLUMNS as f32;
            for (index, name) in self.categories.clone().into_iter().enumerate() {
                let start = self.category_starts.get(index).copied().unwrap_or(0);
                let button = symbol(&name, 13., Weight::Regular);
                bar = bar.child(
                    div()
                        .id(("icon-picker-category", index))
                        .role(Role::Button)
                        .accessibility_id(format!("browser.icon-picker.category.{name}"))
                        // Its first emoji names it.
                        .aria_label(
                            self.items
                                .get(start)
                                .and_then(|item| icon_catalog::emoji_of(item.clone()))
                                .unwrap_or_else(|| name.clone()),
                        )
                        .absolute()
                        .left(width * index as f32)
                        .top(px(4.))
                        .w(px(31.))
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.scroll.scroll_to_item(start / COLUMNS, ScrollStrategy::Top);
                            cx.notify();
                        }))
                        .child(
                            svg()
                                .path(button.path)
                                .w(button.size.width)
                                .h(button.size.height)
                                .text_color(gpui::hsla(0., 0., 1., 0.7)),
                        ),
                );
            }
            root = root.child(bar);
        }
        let arrow_path = gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let middle = bounds.origin.x + SIZE / 2.;
                let mut path = gpui::PathBuilder::fill();
                path.move_to(gpui::point(middle - px(ARROW_HALF_WIDTH), bounds.origin.y + ARROW + px(1.)));
                path.line_to(gpui::point(middle, bounds.origin.y));
                path.line_to(gpui::point(middle + px(ARROW_HALF_WIDTH), bounds.origin.y + ARROW + px(1.)));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, fill);
                }
            },
        )
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .w(SIZE)
        .h(ARROW + px(1.));
        div()
            .id("browser.icon-picker")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|_, _: &DismissPicker, _, cx| cx.emit(IconPickerEvent::Dismissed)))
            .relative()
            .w(SIZE)
            .h(SIZE + arrow())
            .font_family(theme::ui_font_family())
            .when(!crate::platform::POPOVER_MATERIAL && !acrylic, |picker| picker.child(arrow_path))
            .child(root)
    }
}

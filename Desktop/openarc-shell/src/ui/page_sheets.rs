//! Notify Me's and New Boost from Description's sheets on Windows and Linux, where macOS shows AppKit's
//! (`openarc_native::page_tools`): the same fields, steps and answers as the Mac app's `BrowserPageWatchSheet` and
//! `BrowserBoostDescriptionSheet`, drawn in the platform's dialog look ([`dialogs::Style`]) in a pop-up window over
//! the browser window, since a page there is a child window that covers anything drawn in the window itself. Each
//! sheet follows its content's height, as the Mac's sheet window follows its stack; Escape cancels and Return
//! chooses the default button.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, Pixels,
    Rgba, SharedString, Subscription, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    canvas, div, point, prelude::*, px, size, svg,
};
use openarc_native::{MenuItem, page_tools::WatchSheetAnswer};

use crate::ui::{
    dialogs::{self, Style},
    settings::strings::t,
    symbols::{Weight, symbol},
    text_input::{TextInput, TextInputEvent},
    theme,
};

thread_local! {
    /// The sheets shown, latest last: their titles and how a button of each is pressed by its label, for the control
    /// file.
    static OPEN: RefCell<Vec<(String, Rc<dyn Fn(&str, &mut App) -> bool>)>> = const { RefCell::new(Vec::new()) };
}

/// Chooses the button titled `label` of the sheet shown last, as its click does; false when no sheet shows one.
pub(crate) fn press(label: &str, cx: &mut App) -> bool {
    let Some(press) = OPEN.with_borrow(|open| open.last().map(|(_, press)| press.clone())) else { return false };
    press(label, cx)
}

/// The sheet's insets, as the Mac's stacks (22 points at the sides and top, 18 at the bottom).
const INSET: f32 = 22.;
const BOTTOM_INSET: f32 = 18.;

/// A sheet's window over `window`, `width` wide, centered over it; `build` makes its view. The window grows or
/// shrinks to what the view lays out ([`fit_height`]).
fn open<V: Render + Focusable>(
    window: &mut Window,
    title: &str,
    width: f32,
    press: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) -> bool + 'static,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> bool {
    let bounds = window.bounds();
    // A first guess; the view's first frame sets the height.
    let card = size(px(width), px(320.));
    let origin = point(
        bounds.origin.x + (bounds.size.width - card.width) / 2.,
        bounds.origin.y + ((bounds.size.height - card.height) / 3.).max(px(0.)),
    );
    let relative = origin - bounds.origin;
    let options = WindowOptions {
        display_id: window.display(cx).map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, card))),
        titlebar: None,
        kind: if crate::ui::wayland_popups() { WindowKind::Dialog } else { WindowKind::PopUp },
        focus: true,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..WindowOptions::default()
    };
    let owner = crate::platform::native_window(window);
    let title = title.to_owned();
    let named = title.clone();
    let opened = cx.open_window_sync(options, move |popup, cx| {
        crate::platform::own_popup(popup, owner, relative.x, relative.y);
        // Named as it asks, though it draws no title bar: a check finds the sheet's window by it.
        popup.set_window_title(&named);
        crate::platform::take_keyboard(crate::platform::native_window(popup) as usize);
        build(popup, cx)
    });
    let Ok(handle) = opened.map_err(|error| log::error!("cannot open a sheet: {error:#}")) else { return false };
    dialogs::note_shown(&title, true);
    let press = Rc::new(press);
    OPEN.with_borrow_mut(|open| {
        open.push((
            title,
            Rc::new(move |label: &str, cx: &mut App| {
                let press = press.clone();
                handle.update(cx, |view, window, cx| press(view, label, window, cx)).unwrap_or(false)
            }),
        ))
    });
    true
}

/// Takes the sheet titled `title` off the lists of shown sheets, as it closes.
fn forget(title: &str) {
    dialogs::note_shown(title, false);
    OPEN.with_borrow_mut(|open| {
        if let Some(index) = open.iter().rposition(|(kept, _)| kept == title) {
            open.remove(index);
        }
    });
}

/// A layer under the sheet's content that measures its height and sizes the window to it (and the border).
fn fit_height(width: f32) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let wanted = bounds.size.height + px(2.);
            if (wanted - window.viewport_size().height).abs() > px(0.5) {
                let handle = window.window_handle();
                cx.defer(move |cx| {
                    handle.update(cx, |_, window, _| window.resize(size(px(width), wanted))).ok();
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn is_dark(window: &Window) -> bool {
    matches!(window.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark)
}

fn faded(color: Rgba, alpha: f32) -> Rgba {
    Rgba { a: color.a * alpha, ..color }
}

/// A text field in the dialogs' look, its colors the style's.
fn new_field(style: Style, id: &'static str, placeholder: String, text: String, cx: &mut App) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut field = TextInput::new(placeholder, cx);
        field.name(id, "");
        field.set_text(text, true, cx);
        field.text_color = style.text.into();
        field.placeholder_color = style.secondary.into();
        field.cursor_color = style.text.into();
        field.selection_color = faded(style.accent, 0.35).into();
        field
    })
}

fn boxed_field(style: Style, field: &Entity<TextInput>) -> gpui::Div {
    div()
        .w_full()
        .h(px(style.field_height))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(style.field_radius))
        .bg(style.field)
        .border_1()
        .border_color(style.field_border)
        .text_size(px(style.text_size))
        .child(field.clone())
}

/// A label of the sheet: `size` points, wrapping to the sheet's width.
fn label(text: impl Into<SharedString>, size: f32, weight: FontWeight, color: Rgba) -> gpui::Div {
    div().w_full().text_size(px(size)).font_weight(weight).text_color(color).child(text.into())
}

fn symbol_view(name: &str, point_size: f32, weight: Weight, color: Rgba) -> impl IntoElement {
    let glyph = symbol(name, point_size, weight);
    svg().path(glyph.path).w(glyph.size.width).h(glyph.size.height).flex_none().text_color(color)
}

/// A push button of the sheet: the default one in the accent color; off ones dimmed and deaf.
fn button<V: 'static>(
    style: Style,
    id: &'static str,
    title: String,
    default: bool,
    enabled: bool,
    on_click: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let (fill, color) = if default { (style.accent, style.accent_text) } else { (style.button, style.text) };
    div()
        .id(id)
        .h(px(style.button_height))
        .min_w(px(80.))
        .px(px(14.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(style.button_radius))
        .bg(fill)
        .when(!default, |button| button.border_1().border_color(style.button_border))
        .text_size(px(style.text_size))
        .font_weight(if cfg!(target_os = "linux") { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
        .text_color(color)
        .child(title)
        .when(!enabled, |button| button.opacity(0.4))
        .when(enabled, |button| {
            button
                .hover(move |hovered| hovered.bg(faded(fill, 0.9)))
                .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
        })
}

/// The row of buttons at the sheet's foot: `extra` at the start, then Cancel and the default button in the
/// platform's order (Windows puts the default one first, GNOME last); on Windows in the dialogs' footer band.
fn footer(style: Style, extra: Vec<AnyElement>, cancel: AnyElement, default: AnyElement) -> impl IntoElement {
    let (first, second) = if cfg!(target_os = "windows") { (default, cancel) } else { (cancel, default) };
    let row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(style.button_gap.min(8.)))
        .children(extra)
        .child(div().flex_1())
        .child(first)
        .child(second);
    match style.footer {
        Some(band) => div().w_full().px(px(INSET)).py(px(BOTTOM_INSET)).bg(band).child(row),
        None => div().w_full().px(px(INSET)).pb(px(BOTTOM_INSET)).child(row),
    }
}

/// The sheet's card: the dialogs' fill, border and corners.
fn card(style: Style, id: &'static str, focus: &FocusHandle) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .track_focus(focus)
        .size_full()
        .flex()
        .flex_col()
        .items_start()
        .bg(style.background)
        .border_1()
        .border_color(style.border)
        .rounded(crate::platform::popup_card_corner(px(style.radius)))
        .overflow_hidden()
        .font_family(theme::ui_font_family())
}

// MARK: - Notify Me

/// Notify Me's sheet (`BrowserPageWatchSheet`): what to look for on the page and how often, or the page's watch
/// with Stop Notifying.
struct WatchSheet {
    style: Style,
    field: Entity<TextInput>,
    /// Hourly, every 6 hours or daily, as `page_watches::Frequency::ALL` lists them.
    frequency: usize,
    /// The minute of the day a daily check runs at.
    minute: i32,
    existing: bool,
    /// The model judges each change; without it the sheet says that any change is told.
    intelligence: bool,
    focus: FocusHandle,
    time_focus: FocusHandle,
    /// The time field's part the keys change: 0 the hours, 1 the minutes; and the digits typed into it so far.
    segment: usize,
    typed: Option<i32>,
    frequency_bounds: Rc<Cell<Bounds<Pixels>>>,
    done: Option<Box<dyn FnOnce(WatchSheetAnswer, &mut App)>>,
    _subscriptions: Vec<Subscription>,
}

impl WatchSheet {
    fn condition(&self, cx: &App) -> String {
        self.field.read(cx).text().trim().to_owned()
    }

    fn finish(&mut self, choice: WatchSheetAnswer, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(choice, WatchSheetAnswer::Save { .. }) && self.condition(cx).is_empty() {
            return;
        }
        forget(&t("browser.page_watch.title"));
        if let Some(done) = self.done.take() {
            done(choice, cx);
        }
        window.remove_window();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer =
            WatchSheetAnswer::Save { condition: self.condition(cx), frequency: self.frequency, minute: self.minute };
        self.finish(answer, window, cx);
    }

    /// The labels of the buttons, as `press` takes them.
    fn press(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if label == t("browser.page_watch.done") {
            if self.condition(cx).is_empty() {
                return false;
            }
            self.save(window, cx);
        } else if label == t("browser.page_watch.cancel") {
            self.finish(WatchSheetAnswer::Cancel, window, cx);
        } else if label == t("browser.page_watch.stop") && self.existing {
            self.finish(WatchSheetAnswer::Stop, window, cx);
        } else if let Some(index) = frequency_titles().iter().position(|title| title == label) {
            self.frequency = index;
            cx.notify();
        } else {
            return false;
        }
        true
    }

    fn schedule(&self) -> String {
        match self.frequency {
            0 => t("browser.page_watch.checks_hourly"),
            1 => t("browser.page_watch.checks_every_six_hours"),
            _ => {
                t("browser.page_watch.checks_daily").replace("%@", &openarc_native::page_tools::short_time(self.minute))
            }
        }
    }

    fn show_frequency_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<MenuItem> = frequency_titles()
            .into_iter()
            .enumerate()
            .map(|(index, title)| MenuItem { checked: index == self.frequency, ..MenuItem::new(title, true) })
            .collect();
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let bounds = self.frequency_bounds.get();
        let position = point(bounds.left(), bounds.bottom() + px(4.));
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            this.update(cx, |this, cx| {
                this.frequency = chosen.min(2);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Up or down a step in the time field's part.
    fn step_time(&mut self, by: i32, cx: &mut Context<Self>) {
        let (hour, minute) = (self.minute / 60, self.minute % 60);
        self.minute = if self.segment == 0 {
            (hour + by).rem_euclid(24) * 60 + minute
        } else {
            hour * 60 + (minute + by).rem_euclid(60)
        };
        self.typed = None;
        cx.notify();
    }

    /// A digit typed into the time field's part: two make the part, as `NSDatePicker` takes them.
    fn type_digit(&mut self, digit: i32, cx: &mut Context<Self>) {
        let (hour, minute) = (self.minute / 60, self.minute % 60);
        let value = self.typed.map_or(digit, |typed| typed * 10 + digit);
        let limit = if self.segment == 0 { 23 } else { 59 };
        let value = if value > limit { digit } else { value };
        self.minute = if self.segment == 0 { value * 60 + minute } else { hour * 60 + value };
        if value >= 10 || value * 10 > limit {
            self.typed = None;
            self.segment = (self.segment + 1).min(1);
        } else {
            self.typed = Some(value);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let in_time = self.time_focus.is_focused(window);
        match key {
            "escape" => self.finish(WatchSheetAnswer::Cancel, window, cx),
            "enter" if in_time => self.save(window, cx),
            "tab" => {
                let daily = self.frequency == 2;
                if in_time && !event.keystroke.modifiers.shift && self.segment == 0 {
                    self.segment = 1;
                    self.typed = None;
                    cx.notify();
                } else if in_time && event.keystroke.modifiers.shift && self.segment == 1 {
                    self.segment = 0;
                    self.typed = None;
                    cx.notify();
                } else if in_time || !daily {
                    window.focus(&self.field.read(cx).focus_handle(cx), cx);
                } else {
                    self.segment = if event.keystroke.modifiers.shift { 1 } else { 0 };
                    self.typed = None;
                    window.focus(&self.time_focus, cx);
                    cx.notify();
                }
            }
            "up" if in_time => self.step_time(1, cx),
            "down" if in_time => self.step_time(-1, cx),
            "left" if in_time => {
                self.segment = 0;
                self.typed = None;
                cx.notify();
            }
            "right" if in_time => {
                self.segment = 1;
                self.typed = None;
                cx.notify();
            }
            digit if in_time && digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
                self.type_digit(i32::from(digit.as_bytes()[0] - b'0'), cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The time field (`NSDatePicker`'s text field and stepper): the hours and minutes, the part the keys change
    /// marked while it has them, and up and down arrows.
    fn time_field(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        let focused = self.time_focus.is_focused(window);
        let part = |index: usize, text: String, cx: &mut Context<Self>| {
            let marked = focused && self.segment == index;
            div()
                .id(("browser.page-watch.time", index))
                .px(px(2.))
                .rounded(px(3.))
                .when(marked, |part| part.bg(style.accent).text_color(style.accent_text))
                .child(text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.segment = index;
                        this.typed = None;
                        window.focus(&this.time_focus, cx);
                        cx.notify();
                        cx.stop_propagation();
                    }),
                )
        };
        let arrow = |id: &'static str, name: &'static str, by: i32, cx: &mut Context<Self>| {
            div()
                .id(id)
                .w(px(18.))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .hover(|arrow| arrow.bg(style.button))
                .child(symbol_view(name, 8., Weight::Semibold, style.secondary))
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.time_focus, cx);
                    this.step_time(by, cx);
                }))
        };
        div()
            .id("browser.page-watch.time-field")
            .track_focus(&self.time_focus)
            .h(px(style.field_height))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(style.field_radius))
            .bg(style.field)
            .border_1()
            .border_color(if focused { style.accent } else { style.field_border })
            .text_size(px(style.text_size))
            .text_color(style.text)
            .child(
                div()
                    .pl(px(8.))
                    .pr(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(part(0, format!("{:02}", self.minute / 60), cx))
                    .child(":")
                    .child(part(1, format!("{:02}", self.minute % 60), cx)),
            )
            .child(
                div()
                    .h_full()
                    .flex()
                    .flex_col()
                    .border_l_1()
                    .border_color(style.field_border)
                    .child(arrow("browser.page-watch.time-up", "chevron.up", 1, cx))
                    .child(arrow("browser.page-watch.time-down", "chevron.down", -1, cx)),
            )
    }
}

fn frequency_titles() -> Vec<String> {
    ["browser.page_watch.hourly", "browser.page_watch.every_six_hours", "browser.page_watch.daily"]
        .into_iter()
        .map(t)
        .collect()
}

impl Focusable for WatchSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WatchSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        let small = style.text_size - 2.;
        let width = style_width(WATCH_WIDTH);
        let row = |title: String, control: AnyElement| {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(div().text_size(px(style.text_size)).text_color(style.text).child(title))
                .child(div().flex_1())
                .child(control)
        };
        let bounds = self.frequency_bounds.clone();
        let frequency = div()
            .id("browser.page-watch.frequency")
            .h(px(style.button_height))
            .min_w(px(150.))
            .pl(px(10.))
            .pr(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .rounded(px(style.button_radius))
            .bg(style.button)
            .border_1()
            .border_color(style.button_border)
            .text_size(px(style.text_size))
            .text_color(style.text)
            .hover(|button| button.bg(faded(style.button, 0.8)))
            .child(div().flex_1().child(frequency_titles()[self.frequency.min(2)].clone()))
            .child(symbol_view("chevron.down", 10., Weight::Semibold, style.secondary))
            .child(canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {}).absolute().size_full())
            .on_click(cx.listener(|this, _, window, cx| this.show_frequency_menu(window, cx)));
        let condition = !self.condition(cx).is_empty();
        let mut extra = Vec::new();
        if self.existing {
            extra.push(
                button(
                    style,
                    "browser.page-watch.stop",
                    t("browser.page_watch.stop"),
                    false,
                    true,
                    |this: &mut Self, window, cx| this.finish(WatchSheetAnswer::Stop, window, cx),
                    cx,
                )
                .into_any_element(),
            );
        }
        let cancel = button(
            style,
            "browser.page-watch.cancel",
            t("browser.page_watch.cancel"),
            false,
            true,
            |this: &mut Self, window, cx| this.finish(WatchSheetAnswer::Cancel, window, cx),
            cx,
        )
        .into_any_element();
        let done = button(
            style,
            "browser.page-watch.done",
            t("browser.page_watch.done"),
            true,
            condition,
            |this: &mut Self, window, cx| this.save(window, cx),
            cx,
        )
        .into_any_element();
        let content = div()
            .relative()
            .w_full()
            .flex()
            .flex_none()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(INSET))
                    .pt(px(INSET))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .child(symbol_view("bell.badge", 30., Weight::Regular, style.accent))
                    .child(
                        label(t("browser.page_watch.title"), style.title_size, style.title_weight, style.text)
                            .mt(px(10.)),
                    )
                    .child(
                        label(t("browser.page_watch.intro"), style.text_size, FontWeight::NORMAL, style.secondary)
                            .mt(px(4.)),
                    )
                    .child(
                        label(t("browser.page_watch.question"), style.text_size, FontWeight::SEMIBOLD, style.text)
                            .mt(px(16.)),
                    )
                    .child(boxed_field(style, &self.field).mt(px(6.)))
                    .child(row(t("browser.page_watch.frequency"), frequency.into_any_element()).mt(px(10.)))
                    .when(self.frequency == 2, |content| {
                        content.child(
                            row(t("browser.page_watch.time"), self.time_field(window, cx).into_any_element())
                                .mt(px(10.)),
                        )
                    })
                    .child(label(self.schedule(), small, FontWeight::NORMAL, style.secondary).mt(px(10.)))
                    .when(!self.intelligence, |content| {
                        content.child(
                            label(
                                crate::intelligence::text("browser.page_watch.without_intelligence"),
                                small,
                                FontWeight::NORMAL,
                                style.secondary,
                            )
                            .mt(px(16.)),
                        )
                    }),
            )
            .child(footer(style, extra, cancel, done))
            .child(fit_height(width));
        card(style, "browser.page-watch", &self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .w(px(width))
            .child(content)
    }
}

/// The sheets' widths: the Mac's, a little wider where the platform's text is larger.
const WATCH_WIDTH: f32 = 380.;
const BOOST_WIDTH: f32 = 400.;

fn style_width(mac: f32) -> f32 {
    mac + 40.
}

/// Notify Me's sheet over `window`, filled with a watch's `condition`, `frequency` (its place in the menu) and
/// `minute` (of the day); `existing` adds Stop Notifying, and without `intelligence` it says that any change is told.
/// `done` gets the answer once; nothing when the sheet could not open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn watch_sheet(
    window: &mut Window,
    condition: String,
    frequency: usize,
    minute: i32,
    existing: bool,
    intelligence: bool,
    done: impl FnOnce(WatchSheetAnswer, &mut App) + 'static,
    cx: &mut App,
) {
    let style = Style::new(is_dark(window));
    let width = style_width(WATCH_WIDTH);
    open(window, &t("browser.page_watch.title"), width, WatchSheet::press, cx, move |popup, cx| {
        let field =
            new_field(style, "browser.page-watch.condition", t("browser.page_watch.placeholder"), condition, cx);
        popup.focus(&field.read(cx).focus_handle(cx), cx);
        cx.new(|cx| {
            let subscriptions =
                vec![cx.subscribe_in(&field, popup, |this: &mut WatchSheet, _, event, window, cx| match event {
                    TextInputEvent::Confirmed => this.save(window, cx),
                    TextInputEvent::Changed { .. } => cx.notify(),
                })];
            // The window closing another way answers Cancel.
            cx.on_release(|this: &mut WatchSheet, cx| {
                if let Some(done) = this.done.take() {
                    forget(&t("browser.page_watch.title"));
                    done(WatchSheetAnswer::Cancel, cx);
                }
            })
            .detach();
            WatchSheet {
                style,
                field,
                frequency: frequency.min(2),
                minute: minute.rem_euclid(24 * 60),
                existing,
                intelligence,
                focus: cx.focus_handle(),
                time_focus: cx.focus_handle(),
                segment: 0,
                typed: None,
                frequency_bounds: Rc::default(),
                done: Some(Box::new(done)),
                _subscriptions: subscriptions,
            }
        })
    });
}

// MARK: - New Boost from Description

/// A kind of Boost to start from: its symbol, name, what it is for and its examples, by their strings' keys.
struct Idea {
    symbol: &'static str,
    title: &'static str,
    detail: &'static str,
    examples: [&'static str; 3],
}

/// The Mac app's `BrowserBoostIdea.all`.
const IDEAS: [Idea; 4] = [
    Idea {
        symbol: "gearshape.2",
        title: "browser.boost_idea.productivity",
        detail: "browser.boost_idea.productivity_detail",
        examples: [
            "browser.boost_example.reading_time",
            "browser.boost_example.citation",
            "browser.boost_example.word_count",
        ],
    },
    Idea {
        symbol: "scope",
        title: "browser.boost_idea.focus",
        detail: "browser.boost_idea.focus_detail",
        examples: [
            "browser.boost_example.hide_comments",
            "browser.boost_example.hide_sidebars",
            "browser.boost_example.grayscale",
        ],
    },
    Idea {
        symbol: "paintpalette",
        title: "browser.boost_idea.creative",
        detail: "browser.boost_idea.creative_detail",
        examples: [
            "browser.boost_example.rounded_images",
            "browser.boost_example.serif_text",
            "browser.boost_example.pastel",
        ],
    },
    Idea {
        symbol: "hammer",
        title: "browser.boost_idea.develop",
        detail: "browser.boost_idea.develop_detail",
        examples: [
            "browser.boost_example.outline_elements",
            "browser.boost_example.show_image_sizes",
            "browser.boost_example.show_headings",
        ],
    },
];

/// A Create of New Boost from Description's sheet, which the sheet waits on, as the Mac's
/// `openarc_native::page_tools::BoostSheetRequest`.
pub(crate) struct BoostSheetRequest {
    answer: Option<async_channel::Sender<Option<String>>>,
    open: Rc<Cell<bool>>,
}

impl BoostSheetRequest {
    /// Answers it: `None` closes the sheet, an error shows there. False when the person closed the sheet meanwhile,
    /// so the Boost is no longer wanted.
    pub(crate) fn finish(mut self, error: Option<&str>) -> bool {
        let open = self.open.get();
        if let Some(answer) = self.answer.take() {
            answer.try_send(error.map(str::to_owned)).ok();
        }
        open
    }
}

impl Drop for BoostSheetRequest {
    fn drop(&mut self) {
        // A request dropped unanswered leaves the sheet as the person left it.
        if let Some(answer) = self.answer.take() {
            answer.try_send(Some(String::new())).ok();
        }
    }
}

type Create = Rc<dyn Fn(String, BoostSheetRequest)>;

/// New Boost from Description's sheet (`BrowserBoostDescriptionSheet`): kinds of Boosts to start from, then examples
/// and a field for the request; Create hands the request to the shell while the sheet shows it working.
struct BoostSheet {
    style: Style,
    host: String,
    /// Why the model cannot write the Boost, which leaves Create off.
    unavailable: Option<String>,
    field: Entity<TextInput>,
    /// The kind of Boost shown, or the list of kinds.
    idea: Option<usize>,
    status: Option<String>,
    /// Since when Create waits for the Boost.
    working: Option<Instant>,
    open: Rc<Cell<bool>>,
    create: Create,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl BoostSheet {
    fn show_ideas(&mut self, cx: &mut Context<Self>) {
        self.idea = None;
        self.status = self.unavailable.clone();
        cx.notify();
    }

    fn show_idea(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.idea = Some(index);
        self.status = None;
        window.focus(&self.field.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window) {
        if !self.open.replace(false) {
            return;
        }
        forget(&t("browser.boost_description.title"));
        window.remove_window();
    }

    fn create_boost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = self.field.read(cx).text().trim().to_owned();
        if request.is_empty() || self.working.is_some() || self.unavailable.is_some() {
            window.focus(&self.field.read(cx).focus_handle(cx), cx);
            return;
        }
        self.working = Some(Instant::now());
        self.status = Some(t("browser.boost_description.working"));
        cx.notify();
        let (sender, receiver) = async_channel::bounded::<Option<String>>(1);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(error) = receiver.recv().await else { return };
            this.update_in(cx, |this, window, cx| {
                this.working = None;
                match error {
                    None => this.close(window),
                    Some(error) => {
                        this.status = (!error.is_empty()).then_some(error);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
        (self.create)(request, BoostSheetRequest { answer: Some(sender), open: self.open.clone() });
    }

    /// The labels of the buttons and the kinds' and examples' titles, as `press` takes them.
    fn press(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if label == t("browser.boost_description.create") {
            if self.unavailable.is_some() || self.working.is_some() {
                return false;
            }
            self.create_boost(window, cx);
        } else if label == t("browser.page_watch.cancel") {
            self.close(window);
        } else if label == t("browser.boost_description.back") && self.idea.is_some() {
            self.show_ideas(cx);
        } else if let (None, Some(index)) = (self.idea, IDEAS.iter().position(|idea| t(idea.title) == label)) {
            self.show_idea(index, window, cx);
        } else if let Some(example) =
            self.idea.and_then(|index| IDEAS[index].examples.iter().map(|key| t(key)).find(|text| text == label))
        {
            self.field.update(cx, |field, cx| field.set_text(example, false, cx));
        } else {
            return false;
        }
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close(window),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn header(&self, symbol_name: &str, title: String, detail: String) -> impl IntoElement {
        let style = self.style;
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(symbol_view(symbol_name, 26., Weight::Regular, style.accent))
            .child(label(title, style.title_size, style.title_weight, style.text).mt(px(10.)))
            .child(label(detail, style.text_size, FontWeight::NORMAL, style.secondary).mt(px(4.)))
    }

    /// A kind of Boost: its symbol, name and what it is for, with an arrow; lit while the pointer is on it.
    fn idea_row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        let idea = &IDEAS[index];
        // The Mac's quaternary label color, faint at rest and fuller under the pointer.
        let (rest, lit) = (faded(style.text, 0.05), faded(style.text, 0.1));
        div()
            .id(("browser.boost-description.idea", index))
            .w_full()
            .px(px(10.))
            .py(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .rounded(px(10.))
            .bg(rest)
            .hover(move |row| row.bg(lit))
            .child(div().w(px(24.)).flex().justify_center().child(symbol_view(
                idea.symbol,
                18.,
                Weight::Medium,
                style.accent,
            )))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(label(t(idea.title), style.text_size, FontWeight::SEMIBOLD, style.text))
                    .child(label(t(idea.detail), style.text_size - 2., FontWeight::NORMAL, style.secondary)),
            )
            .child(symbol_view("chevron.right", 12., Weight::Semibold, faded(style.secondary, 0.6)))
            .on_click(cx.listener(move |this, _, window, cx| this.show_idea(index, window, cx)))
    }

    /// An example of the kind shown: a click puts it in the field.
    fn example_button(&self, index: usize, key: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        div()
            .id(("browser.boost-description.example", index))
            .w_full()
            .min_h(px(style.button_height))
            .px(px(12.))
            .py(px(6.))
            .flex()
            .items_center()
            .rounded(px(style.button_radius))
            .bg(style.button)
            .border_1()
            .border_color(style.button_border)
            .hover(|example| example.bg(faded(style.button, 0.7)))
            .text_size(px(style.text_size))
            .text_color(style.text)
            .child(t(key))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.field.update(cx, |field, cx| field.set_text(t(key), false, cx));
                window.focus(&this.field.read(cx).focus_handle(cx), cx);
            }))
    }

    /// While Create waits: an arc turning once a second, as the platform's progress ring.
    fn spinner(&self, window: &mut Window) -> Option<AnyElement> {
        let since = self.working?;
        window.request_animation_frame();
        let color = self.style.accent;
        let turn = since.elapsed().as_secs_f32() * std::f32::consts::TAU;
        Some(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let radius = f32::from(bounds.size.width.min(bounds.size.height)) / 2. - 1.5;
                    let mut path = gpui::PathBuilder::stroke(px(2.));
                    let steps = 24;
                    for step in 0..=steps {
                        let angle = turn + step as f32 / steps as f32 * std::f32::consts::PI * 1.4;
                        let at = center + point(px(radius * angle.cos()), px(radius * angle.sin()));
                        if step == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                },
            )
            .size(px(16.))
            .flex_none()
            .into_any_element(),
        )
    }
}

impl Focusable for BoostSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for BoostSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        let width = style_width(BOOST_WIDTH);
        let body: Vec<AnyElement> = match self.idea {
            None => {
                let intro = crate::intelligence::text("browser.boost_description.intro").replace("%@", &self.host);
                let mut body =
                    vec![self.header("wand.and.stars", t("browser.boost_description.title"), intro).into_any_element()];
                body.extend((0..IDEAS.len()).map(|index| self.idea_row(index, cx).into_any_element()));
                body
            }
            Some(index) => {
                let idea = &IDEAS[index];
                let mut body = vec![self.header(idea.symbol, t(idea.title), t(idea.detail)).into_any_element()];
                body.extend(
                    idea.examples
                        .iter()
                        .enumerate()
                        .map(|(position, key)| self.example_button(position, key, cx).into_any_element()),
                );
                body
            }
        };
        let mut extra = Vec::new();
        if self.idea.is_some() {
            extra.push(
                button(
                    style,
                    "browser.boost-description.back",
                    t("browser.boost_description.back"),
                    false,
                    true,
                    |this: &mut Self, _, cx| this.show_ideas(cx),
                    cx,
                )
                .into_any_element(),
            );
        }
        extra.extend(self.spinner(window));
        let cancel = button(
            style,
            "browser.boost-description.cancel",
            t("browser.page_watch.cancel"),
            false,
            true,
            |this: &mut Self, window, _| this.close(window),
            cx,
        )
        .into_any_element();
        let create = button(
            style,
            "browser.boost-description.create",
            t("browser.boost_description.create"),
            true,
            self.unavailable.is_none(),
            |this: &mut Self, window, cx| this.create_boost(window, cx),
            cx,
        )
        .into_any_element();
        let content = div()
            .relative()
            .w_full()
            .flex()
            .flex_none()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(INSET))
                    .pt(px(INSET))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .children(body)
                    .child(boxed_field(style, &self.field))
                    .children(
                        self.status
                            .clone()
                            .map(|status| label(status, style.text_size - 1., FontWeight::NORMAL, style.secondary)),
                    ),
            )
            .child(footer(style, extra, cancel, create))
            .child(fit_height(width));
        card(style, "browser.boost-description", &self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .w(px(width))
            .child(content)
    }
}

/// New Boost from Description's sheet for `host` over `window`. `unavailable` says why the model cannot write the
/// Boost, which leaves Create off; otherwise Create hands `create` the request, and the sheet shows it working until
/// the request is answered.
pub(crate) fn boost_description_sheet(
    window: &mut Window,
    host: &str,
    unavailable: Option<String>,
    create: impl Fn(String, BoostSheetRequest) + 'static,
    cx: &mut App,
) {
    let style = Style::new(is_dark(window));
    let width = style_width(BOOST_WIDTH);
    let host = host.to_owned();
    let create: Create = Rc::new(create);
    open(window, &t("browser.boost_description.title"), width, BoostSheet::press, cx, move |popup, cx| {
        let field = new_field(
            style,
            "browser.boost.description",
            t("browser.boost_description.placeholder"),
            String::new(),
            cx,
        );
        popup.focus(&field.read(cx).focus_handle(cx), cx);
        cx.new(|cx| {
            let subscriptions = vec![cx.subscribe_in(&field, popup, |this: &mut BoostSheet, _, event, window, cx| {
                if *event == TextInputEvent::Confirmed {
                    this.create_boost(window, cx);
                }
            })];
            let open = Rc::new(Cell::new(true));
            let closed = open.clone();
            cx.on_release(move |_: &mut BoostSheet, _| {
                if closed.replace(false) {
                    forget(&t("browser.boost_description.title"));
                }
            })
            .detach();
            BoostSheet {
                style,
                host,
                status: unavailable.clone(),
                unavailable,
                field,
                idea: None,
                working: None,
                open,
                create,
                focus: cx.focus_handle(),
                _subscriptions: subscriptions,
            }
        })
    });
}

// MARK: - Screen share

use crate::ui::window::tab_share::PickerSource;

/// The screen share picker on Windows and Linux. No source is selected until the user chooses one.
struct ScreenShareSheet {
    style: Style,
    host: String,
    sources: Vec<PickerSource>,
    scroll: gpui::ScrollHandle,
    chosen: Option<usize>,
    focus: FocusHandle,
    done: Option<Box<dyn FnOnce(Option<crate::engine::DisplaySource>, &mut App)>>,
}

const SCREEN_SHARE_WIDTH: f32 = 460.;

impl ScreenShareSheet {
    fn title(&self) -> String {
        t("browser.screen_share.title").replace("%@", &self.host)
    }

    fn finish(&mut self, share: bool, window: &mut Window, cx: &mut Context<Self>) {
        let source = match (share, self.chosen) {
            (false, _) => None,
            (true, None) => return,
            (true, Some(index)) => self.sources.get(index).map(PickerSource::choice),
        };
        forget(&self.title());
        if let Some(done) = self.done.take() {
            done(source, cx);
        }
        window.remove_window();
    }

    /// Share, Cancel, or a row by the start of its title, as `press` takes them.
    fn press(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if label == t("browser.screen_share.share") {
            self.finish(true, window, cx);
        } else if label == t("browser.screen_share.cancel") {
            self.finish(false, window, cx);
        } else {
            let mut matches = self.sources.iter().enumerate().filter(|(_, row)| row.title().starts_with(label));
            let Some((index, _)) = matches.next() else { return false };
            if matches.next().is_some() {
                return false;
            }
            self.select(index, cx);
        }
        true
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.chosen = Some(index);
        self.scroll.scroll_to_item(index);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.finish(false, window, cx),
            "enter" => self.finish(true, window, cx),
            "down" => self.select(self.chosen.map_or(0, |row| (row + 1).min(self.sources.len() - 1)), cx),
            "up" => self.select(self.chosen.unwrap_or(0).saturating_sub(1), cx),
            _ => {}
        }
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let style = self.style;
        let chosen = Some(index) == self.chosen;
        let row = &self.sources[index];
        let title = row.title().to_owned();
        let (detail, icon): (Option<String>, AnyElement) = match row {
            PickerSource::Screen { .. } => (
                Some(t("browser.screen_share.screens")),
                symbol_view("display", 18., Weight::Regular, style.secondary).into_any_element(),
            ),
            PickerSource::Window { .. } => (
                Some(t("browser.menu.window")),
                symbol_view("rectangle", 18., Weight::Regular, style.secondary).into_any_element(),
            ),
            PickerSource::Tab(tab) => {
                let host =
                    openarc_core::web::display::url_host(&tab.url).map(openarc_core::web::display::host_display_string);
                let _icons = crate::ui::favicons::private_scope(tab.incognito);
                let icon = match crate::ui::favicons::icon(&tab.url) {
                    Some(image) => gpui::img(image).size(px(18.)).into_any_element(),
                    None => symbol_view("globe", 16., Weight::Regular, style.secondary).into_any_element(),
                };
                (host, icon)
            }
        };
        let detail = detail.filter(|text| !text.is_empty() && text.to_lowercase() != title.to_lowercase());
        let (fill, text, secondary) = if chosen {
            (style.accent, style.accent_text, faded(style.accent_text, 0.75))
        } else {
            (Rgba { a: 0., ..style.background }, style.text, style.secondary)
        };
        div()
            .id(SharedString::from(format!("browser.screen-share.row.{index}")))
            .w_full()
            .h(px(40.))
            .flex_none()
            .px(px(10.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .rounded(px(style.button_radius))
            .bg(fill)
            .when(!chosen, |row| row.hover(move |hovered| hovered.bg(faded(style.button, 0.6))))
            .child(div().w(px(20.)).flex().flex_none().justify_center().child(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(style.text_size))
                            .text_color(text)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .children(detail.map(|detail| {
                        div().text_size(px(style.text_size - 2.)).text_color(secondary).truncate().child(detail)
                    })),
            )
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                this.chosen = Some(index);
                if event.click_count() >= 2 {
                    this.finish(true, window, cx);
                } else {
                    cx.notify();
                }
            }))
            .into_any_element()
    }
}

impl Focusable for ScreenShareSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ScreenShareSheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.style;
        let rows: Vec<AnyElement> = (0..self.sources.len()).map(|index| self.row(index, cx)).collect();
        let cancel = button(
            style,
            "browser.screen-share.cancel",
            t("browser.screen_share.cancel"),
            false,
            true,
            |this: &mut Self, window, cx| this.finish(false, window, cx),
            cx,
        )
        .into_any_element();
        let share = button(
            style,
            "browser.screen-share.share",
            t("browser.screen_share.share"),
            true,
            self.chosen.is_some(),
            |this: &mut Self, window, cx| this.finish(true, window, cx),
            cx,
        )
        .into_any_element();
        let content = div()
            .relative()
            .w_full()
            .flex()
            .flex_none()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(INSET))
                    .pt(px(INSET))
                    .pb(px(14.))
                    .flex()
                    .flex_col()
                    .child(label(self.title(), style.title_size, style.title_weight, style.text))
                    .child(
                        div()
                            .id("browser.screen-share.sources")
                            .mt(px(12.))
                            .w_full()
                            .max_h(px(320.))
                            .track_scroll(&self.scroll)
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(rows),
                    ),
            )
            .child(footer(style, Vec::new(), cancel, share))
            .child(fit_height(SCREEN_SHARE_WIDTH));
        card(style, "browser.screen-share", &self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .w(px(SCREEN_SHARE_WIDTH))
            .child(content)
    }
}

/// The screen share picker over `window` for a page of `host`, with the available `sources`; `done` gets the
/// choice, `None` for Cancel or a sheet that could not open, once.
pub(crate) fn screen_share_sheet(
    window: &mut Window,
    host: String,
    sources: Vec<PickerSource>,
    done: impl FnOnce(Option<crate::engine::DisplaySource>, &mut App) + 'static,
    cx: &mut App,
) {
    let style = Style::new(is_dark(window));
    let title = t("browser.screen_share.title").replace("%@", &host);
    let done: Rc<RefCell<Option<Box<dyn FnOnce(Option<crate::engine::DisplaySource>, &mut App)>>>> =
        Rc::new(RefCell::new(Some(Box::new(done))));
    let kept = done.clone();
    let opened = open(window, &title, SCREEN_SHARE_WIDTH, ScreenShareSheet::press, cx, move |popup, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            popup.focus(&focus, cx);
            // The window closing another way answers Cancel.
            cx.on_release(|this: &mut ScreenShareSheet, cx| {
                if let Some(done) = this.done.take() {
                    forget(&this.title());
                    done(None, cx);
                }
            })
            .detach();
            ScreenShareSheet {
                style,
                host,
                sources,
                scroll: gpui::ScrollHandle::new(),
                chosen: None,
                focus,
                done: kept.borrow_mut().take(),
            }
        })
    });
    if !opened && let Some(done) = done.borrow_mut().take() {
        done(None, cx);
    }
}
